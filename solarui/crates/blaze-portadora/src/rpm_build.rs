//! Real Fedora 45 RPM build (`rpmbuild` / `mock`) and verification (`rpm -qp` + `rpmlint`) engine.
//!
//! Upholds Portadora Principle #1 (No Silent Fallback), #6 (Deterministic Security),
//! and #7 (Honest Verification: `SpecGenerated != RpmBuilt != RpmVerified != RpmLifecycleTested`).

use crate::cil::{
    stage_and_discover_native_payload, verify_audit_integrity_lock, PortadoraPaths,
};
use crate::ir::{
    require_non_root, validate_pkg_name, AuditVerdict, PortabilityReport, RpmVerificationReport,
    RpmVerificationStage, ThreatProfilePreset,
};
use crate::rpm_spec::{generate_buildable_native_rpm_spec, validate_rpm_name_token};
use anyhow::{bail, Context, Result};
use solar_common::sha256::{sha256_bytes, sha256_file};
use std::collections::HashMap;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

const MAX_RPM_ARTIFACT_BYTES: u64 = 1024 * 1024 * 1024; // 1 GiB cap
const MAX_SPEC_ARTIFACT_BYTES: u64 = 4 * 1024 * 1024; // 4 MiB cap
const MAX_SYMLINK_HOPS: usize = 16;

#[derive(Debug, Clone, Default)]
pub struct RpmBuildOptions {
    pub allow_needs_review: bool,
    /// Optional threat profile matching a preceding `portadora audit --profile ...` invocation.
    pub requested_profile: Option<ThreatProfilePreset>,
    /// Optional explicit 64-hex `AuditFingerprint` digest binding this RPM build to an inspected audit revision.
    pub expected_audit_fingerprint: Option<String>,
    pub use_clean_chroot: bool,
    pub out_dir: Option<PathBuf>,
    pub local_snapshot_dir: Option<PathBuf>,
    pub quiet_stdout: bool,
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Walks every path component from `/` ensuring no ancestor or target component is a symlink,
/// creating missing tail components with `DirBuilder::new().mode(mode)` (without following symlinks).
fn ensure_dir_ancestors_no_symlink(dir: &Path, mode: u32) -> Result<PathBuf> {
    let abs = if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        std::env::current_dir()
            .context("failed to resolve current working directory")?
            .join(dir)
    };
    let mut cur = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::RootDir => {
                cur.push("/");
            }
            Component::CurDir => {}
            Component::ParentDir => {
                bail!(
                    "Refusing unnormalized parent traversal ('..') in directory path: {}",
                    dir.display()
                );
            }
            Component::Prefix(_) => {
                bail!("Unsupported path prefix in {}", dir.display());
            }
            Component::Normal(seg) => {
                cur.push(seg);
                match fs::symlink_metadata(&cur) {
                    Ok(meta) => {
                        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                            bail!(
                                "Refusing symlink or non-directory ancestor/target: {}",
                                cur.display()
                            );
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        match DirBuilder::new().mode(mode).create(&cur) {
                            Ok(()) => {
                                let meta = fs::symlink_metadata(&cur)?;
                                if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                                    bail!("Directory raced into symlink during creation: {}", cur.display());
                                }
                                fs::set_permissions(&cur, fs::Permissions::from_mode(mode))?;
                            }
                            Err(ce) if ce.kind() == std::io::ErrorKind::AlreadyExists => {
                                let meta = fs::symlink_metadata(&cur)?;
                                if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                                    bail!(
                                        "Refusing symlink or non-directory created concurrently: {}",
                                        cur.display()
                                    );
                                }
                            }
                            Err(ce) => {
                                return Err(ce).with_context(|| {
                                    format!("failed to create directory {}", cur.display())
                                });
                            }
                        }
                    }
                    Err(e) => {
                        return Err(e)
                            .with_context(|| format!("failed to inspect {}", cur.display()));
                    }
                }
            }
        }
    }
    Ok(cur)
}

/// Creates or validates a private `0700` directory owned strictly by `geteuid()` with zero
/// group/other permissions and zero symlinked ancestors (defends `/tmp/portadora-*` pre-creation attacks).
fn ensure_private_owned_dir_0700(dir: &Path) -> Result<PathBuf> {
    let abs = ensure_dir_ancestors_no_symlink(dir, 0o700)?;
    let my_uid = unsafe { libc::geteuid() };
    let meta = fs::symlink_metadata(&abs)?;
    if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
        bail!("Private directory is not a real directory: {}", abs.display());
    }
    if meta.uid() != my_uid {
        bail!(
            "Refusing private working directory owned by uid {} (expected {}): {}",
            meta.uid(),
            my_uid,
            abs.display()
        );
    }
    let perm = meta.mode() & 0o7777;
    if perm & 0o077 != 0 {
        bail!(
            "Refusing private working directory with group/other permissions 0{perm:o}: {}",
            abs.display()
        );
    }
    if perm != 0o700 {
        fs::set_permissions(&abs, fs::Permissions::from_mode(0o700))?;
    }
    Ok(abs)
}

/// Exclusively creates a fresh `0700` working directory BEFORE attaching `TempDirGuard`
/// so `Drop` can never remove a pre-existing directory.
fn create_exclusive_private_workdir(base: &Path, prefix: &str) -> Result<TempDirGuard> {
    let safe_base = ensure_private_owned_dir_0700(base)?;
    let pid = std::process::id();
    for attempt in 0u32..32 {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let cand = safe_base.join(format!("{prefix}-{pid}-{nonce}-{attempt}"));
        match DirBuilder::new().mode(0o700).create(&cand) {
            Ok(()) => return Ok(TempDirGuard(cand)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(e).with_context(|| {
                    format!(
                        "failed to create exclusive private workdir {}",
                        cand.display()
                    )
                });
            }
        }
    }
    bail!(
        "Failed to create exclusive private workdir under {}",
        safe_base.display()
    );
}

fn is_rpmbuild_safe_path(p: &Path) -> bool {
    let Some(s) = p.to_str() else {
        return false;
    };
    !s.is_empty()
        && s.starts_with('/')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-' | b'+'))
}

/// Selects a private `0700` base directory for `rpmbuild --define "_topdir ..."` guaranteed free of
/// `%`, quotes, whitespace, and shell metacharacters, and owned strictly by the current UID.
fn select_safe_rpmbuild_work_base(paths: &PortadoraPaths) -> Result<PathBuf> {
    let preferred = paths.cache_dir.join("rpmbuild");
    if is_rpmbuild_safe_path(&preferred) {
        return ensure_private_owned_dir_0700(&preferred);
    }
    let uid = unsafe { libc::geteuid() };
    let fallback = std::env::temp_dir().join(format!("portadora-rpmbuild-{uid}"));
    if !is_rpmbuild_safe_path(&fallback) {
        bail!("Unable to establish safe rpmbuild working directory free of macro/shell chars");
    }
    ensure_private_owned_dir_0700(&fallback)
}

/// Opens a regular non-symlink file with `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, verifies size cap,
/// copies it into `dest_in_private_dir` (exclusively created `0600`), and returns its SHA-256 hex digest.
fn snapshot_regular_file_hashed(
    src: &Path,
    dest_in_private_dir: &Path,
    max_bytes: u64,
    label: &str,
) -> Result<String> {
    let mut reader = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(src)
        .with_context(|| {
            format!(
                "Failed to open {label} without following symlinks: {}",
                src.display()
            )
        })?;
    let meta = reader.metadata()?;
    if !meta.file_type().is_file() {
        bail!("Refusing non-regular {label} file: {}", src.display());
    }
    if meta.len() > max_bytes {
        bail!(
            "{label} file exceeds size cap ({} > {} bytes): {}",
            meta.len(),
            max_bytes,
            src.display()
        );
    }

    let mut writer = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(dest_in_private_dir)
        .with_context(|| format!("Failed to stage private {label} copy"))?;

    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > max_bytes {
            bail!("{label} stream exceeded size cap ({max_bytes} bytes)");
        }
        writer.write_all(&buf[..n])?;
    }
    writer.sync_all()?;
    drop(writer);
    Ok(sha256_file(dest_in_private_dir)?)
}

/// Atomically publishes a regular file into `out_dir` without ever following any symlinked
/// ancestor directory or destination symlink.
fn atomic_publish_no_symlink(src: &Path, out_dir: &Path, filename: &str) -> Result<PathBuf> {
    let safe_out = ensure_dir_ancestors_no_symlink(out_dir, 0o755)?;
    if filename.is_empty() || filename.contains('/') || filename.contains("..") {
        bail!("Invalid publish filename: '{filename}'");
    }
    let dest = safe_out.join(filename);
    if let Ok(meta) = fs::symlink_metadata(&dest) {
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            bail!(
                "Refusing to overwrite symlink or non-regular destination: {}",
                dest.display()
            );
        }
    }

    let pid = std::process::id();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_dest = safe_out.join(format!(".{filename}.{pid}.{nonce}.tmp"));
    let mut reader = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(src)
        .with_context(|| format!("Failed to open staged artifact {}", src.display()))?;
    let mut writer = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(&tmp_dest)
        .with_context(|| format!("Failed to create atomic temp file {}", tmp_dest.display()))?;
    if let Err(e) = std::io::copy(&mut reader, &mut writer).and_then(|_| writer.sync_all()) {
        let _ = fs::remove_file(&tmp_dest);
        return Err(e.into());
    }
    drop(writer);
    if let Err(e) = fs::rename(&tmp_dest, &dest) {
        let _ = fs::remove_file(&tmp_dest);
        return Err(e.into());
    }
    Ok(dest)
}

fn run_cmd_captured(cmd: &mut Command) -> Result<(bool, String, String)> {
    let out = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .context("failed to spawn external command")?;
    Ok((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    ))
}

fn find_first_matching_file(
    root: &Path,
    suffix: &str,
    exclude_suffix: Option<&str>,
) -> Option<PathBuf> {
    let mut matches: Vec<PathBuf> = walkdir::WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter(|e| {
            let name = e.file_name().to_string_lossy();
            name.ends_with(suffix) && exclude_suffix.map_or(true, |ex| !name.ends_with(ex))
        })
        .map(|e| e.into_path())
        .collect();
    matches.sort();
    matches.into_iter().next()
}

/// Verifies that every packaged file path in a Portadora-generated RPM is strictly canonical
/// (no `.` or `..` traversal components, no control chars) and confined to `/usr/lib/portadora-rpm/<pkg>`,
/// `/usr/lib/portadora-rpm`, `/usr/bin/portadora-rpm-<pkg>`, or optional `/usr/lib/.build-id`.
pub fn find_rpm_path_confinement_violations(rpm_name: &str, files: &[String]) -> Vec<String> {
    let Some(pkg) = rpm_name.strip_prefix("portadora-") else {
        return vec![format!(
            "RPM name '{rpm_name}' does not carry required 'portadora-' isolation prefix"
        )];
    };
    if validate_pkg_name(pkg).is_err() || validate_rpm_name_token(pkg).is_err() {
        return vec![format!("RPM package suffix '{pkg}' failed validation")];
    }
    let allowed_root = format!("/usr/lib/portadora-rpm/{pkg}");
    let allowed_prefix = format!("{allowed_root}/");
    let allowed_bin = format!("/usr/bin/portadora-rpm-{pkg}");
    let mut violations = Vec::new();
    for f in files {
        if f.is_empty() || f == "(contains no files)" {
            continue;
        }
        if f.chars().any(|c| c.is_control()) {
            violations.push(format!("control character in RPM filename: {f:?}"));
            continue;
        }
        let path = Path::new(f);
        let mut saw_root = false;
        let mut clean_components = true;
        for (idx, comp) in path.components().enumerate() {
            match comp {
                Component::RootDir if idx == 0 => saw_root = true,
                Component::Normal(_) => {}
                _ => {
                    clean_components = false;
                    break;
                }
            }
        }
        if !saw_root
            || !clean_components
            || (f.len() > 1 && f.ends_with('/'))
            || f.contains("//")
            || f.contains("/../")
            || f.ends_with("/..")
            || f.contains("/./")
            || f.ends_with("/.")
        {
            violations.push(f.to_string());
            continue;
        }
        let ok = f == "/usr/lib/portadora-rpm"
            || f.as_str() == allowed_root
            || f.starts_with(&allowed_prefix)
            || f.as_str() == allowed_bin
            || f == "/usr/lib/.build-id"
            || f.starts_with("/usr/lib/.build-id/");
        if !ok {
            violations.push(f.to_string());
        }
    }
    violations
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpmFileEntry {
    pub mode_octal: String,
    pub path: String,
    pub linkto: String,
}

/// Parses raw stdout emitted by `rpm -qp --qf '[%{FILEMODES:octal},%{FILENAMES:json},%{FILELINKTOS:json}\n]'`.
/// Fails closed on any malformed JSON record so embedded `\n`, `\t`, `\r`, commas, or `\0` in filenames can never spoof fields.
pub fn parse_rpm_json_file_entries(raw_stdout: &str) -> Result<Vec<RpmFileEntry>> {
    let mut out = Vec::new();
    for line in raw_stdout.lines() {
        if line.is_empty() {
            continue;
        }
        let (mode_octal, rest) = line
            .split_once(',')
            .ok_or_else(|| anyhow::anyhow!("Malformed RPM JSON file record: {line:?}"))?;
        let (path, linkto): (String, String) = serde_json::from_str(&format!("[{rest}]"))
            .with_context(|| format!("Malformed RPM JSON file record: {line:?}"))?;
        out.push(RpmFileEntry {
            mode_octal: mode_octal.to_string(),
            path,
            linkto,
        });
    }
    Ok(out)
}

fn is_within_rpm_root(resolved: &str, root_prefix: &str) -> bool {
    resolved == root_prefix || resolved.starts_with(&format!("{root_prefix}/"))
}

fn resolve_single_symlink_step(base_dir: &Path, linkto: &str) -> Result<String, String> {
    if linkto.is_empty() {
        return Err("empty symlink target".to_string());
    }
    if linkto.chars().any(|c| c.is_control()) {
        return Err(format!("control character in symlink target {linkto:?}"));
    }
    if linkto.starts_with('/') {
        return Err(format!("absolute symlink target '{linkto}'"));
    }
    // Forbid `..` after any Normal component (prevents intermediate-symlink lexical escape tricks)
    let mut saw_normal = false;
    for raw_seg in linkto.split('/') {
        if raw_seg == ".." {
            if saw_normal {
                return Err(format!(
                    "parent traversal '..' after normal segment in symlink target '{linkto}'"
                ));
            }
        } else if !raw_seg.is_empty() && raw_seg != "." {
            saw_normal = true;
        }
    }

    let mut stack: Vec<String> = Vec::new();
    for comp in base_dir.components() {
        match comp {
            Component::RootDir => stack.clear(),
            Component::Normal(seg) => stack.push(seg.to_string_lossy().to_string()),
            _ => return Err(format!("non-canonical base dir '{}'", base_dir.display())),
        }
    }
    for raw_seg in linkto.split('/') {
        match raw_seg {
            "" | "." => {}
            ".." => {
                if stack.pop().is_none() {
                    return Err(format!("symlink target '{linkto}' escapes filesystem root"));
                }
            }
            seg => stack.push(seg.to_string()),
        }
    }
    Ok(format!("/{}", stack.join("/")))
}

/// Audits parsed JSON RPM file entries for:
/// - valid `portadora-<pkg>` package suffix,
/// - zero control characters in filenames and symlink targets,
/// - parseable octal modes (fail closed),
/// - allowed `S_IFMT` types ONLY (`S_IFREG`, `S_IFDIR`, `S_IFLNK` — rejects devices/FIFOs/sockets),
/// - zero SUID/SGID mode bits (`0o6000`),
/// - confined relative symlinks (forbidding absolute targets, `..` after normal segments, and multi-hop chains escaping `/usr/lib/portadora-rpm/<pkg>`).
pub fn audit_rpm_modes_and_symlinks(rpm_name: &str, entries: &[RpmFileEntry]) -> Vec<String> {
    let Some(pkg) = rpm_name.strip_prefix("portadora-") else {
        return vec![format!("Invalid RPM name prefix: '{rpm_name}'")];
    };
    if validate_pkg_name(pkg).is_err() || validate_rpm_name_token(pkg).is_err() {
        return vec![format!("RPM package suffix '{pkg}' failed validation")];
    }
    let root_prefix = format!("/usr/lib/portadora-rpm/{pkg}");
    let mut violations = Vec::new();

    // Index all symlinks for ancestor-path rejection and component-by-component multi-hop verification
    let mut symlink_map: HashMap<&str, &str> = HashMap::new();
    for entry in entries {
        let mode_is_lnk = u32::from_str_radix(entry.mode_octal.trim(), 8)
            .ok()
            .is_some_and(|m| (m & 0o170000) == 0o120000);
        if mode_is_lnk || !entry.linkto.is_empty() {
            symlink_map.insert(entry.path.trim_end_matches('/'), entry.linkto.as_str());
        }
    }

    for entry in entries {
        if entry.path.chars().any(|c| c.is_control()) {
            violations.push(format!("Control character forbidden in filename {:?}", entry.path));
            continue;
        }
        if (entry.path.len() > 1 && entry.path.ends_with('/'))
            || !entry.path.starts_with('/')
            || entry.path.contains("//")
            || entry.path.contains("/../")
            || entry.path.ends_with("/..")
            || entry.path.contains("/./")
            || entry.path.ends_with("/.")
        {
            violations.push(format!(
                "Non-canonical or trailing-slash packaged RPM filename forbidden: {:?}",
                entry.path
            ));
            continue;
        }
        if entry.linkto.chars().any(|c| c.is_control()) {
            violations.push(format!(
                "Control character forbidden in symlink target for {:?}",
                entry.path
            ));
            continue;
        }
        // Reject ANY packaged entry whose proper ancestor directory is a packaged symlink
        {
            let mut anc = PathBuf::new();
            let comps: Vec<_> = Path::new(&entry.path).components().collect();
            for comp in comps.iter().take(comps.len().saturating_sub(1)) {
                anc.push(comp);
                let anc_str = anc.to_string_lossy();
                if symlink_map.contains_key(anc_str.as_ref()) {
                    violations.push(format!(
                        "Packaged entry '{}' lies beneath packaged symlink ancestor '{}'",
                        entry.path, anc_str
                    ));
                    break;
                }
            }
        }
        let Ok(mode) = u32::from_str_radix(entry.mode_octal.trim(), 8) else {
            violations.push(format!(
                "Unparseable octal file mode {:?} on '{}'",
                entry.mode_octal, entry.path
            ));
            continue;
        };
        let ftype = mode & 0o170000;
        let is_reg = ftype == 0o100000;
        let is_dir = ftype == 0o040000;
        let is_lnk = ftype == 0o120000;
        if !(is_reg || is_dir || is_lnk) {
            violations.push(format!(
                "Disallowed file type mode 0{mode:o} on '{}' (only regular/dir/symlink permitted)",
                entry.path
            ));
            continue;
        }
        if mode & 0o6000 != 0 {
            violations.push(format!("SUID/SGID mode 0{mode:o} forbidden on '{}'", entry.path));
        }

        if is_lnk || !entry.linkto.is_empty() {
            if !is_lnk {
                violations.push(format!(
                    "Non-symlink mode 0{mode:o} carries symlink target '{}' on '{}'",
                    entry.linkto, entry.path
                ));
                continue;
            }
            let init_parent = Path::new(&entry.path)
                .parent()
                .unwrap_or_else(|| Path::new("/"));
            let mut resolved = match resolve_single_symlink_step(init_parent, &entry.linkto) {
                Ok(r) => r,
                Err(reason) => {
                    violations.push(format!(
                        "Disallowed symlink '{}' -> '{}': {reason}",
                        entry.path, entry.linkto
                    ));
                    continue;
                }
            };
            if !is_within_rpm_root(&resolved, &root_prefix) {
                violations.push(format!(
                    "Symlink escapes Portadora RPM root: '{}' -> '{}' (resolved '{}')",
                    entry.path, entry.linkto, resolved
                ));
                continue;
            }

            // Component-by-component left-to-right symlink expansion with splice & cycle limit
            let mut hops = 1usize;
            loop {
                let normal_segs: Vec<String> = Path::new(&resolved)
                    .components()
                    .filter_map(|c| match c {
                        Component::Normal(s) => Some(s.to_string_lossy().to_string()),
                        _ => None,
                    })
                    .collect();

                let mut matched: Option<(String, &str, Vec<String>)> = None;
                let mut prefix = String::new();
                for (idx, seg) in normal_segs.iter().enumerate() {
                    prefix.push('/');
                    prefix.push_str(seg);
                    if let Some(&next_target) = symlink_map.get(prefix.as_str()) {
                        let remaining = normal_segs[idx + 1..].to_vec();
                        matched = Some((prefix.clone(), next_target, remaining));
                        break;
                    }
                }

                let Some((anc_path, anc_target, remaining)) = matched else {
                    break;
                };

                hops += 1;
                if hops > MAX_SYMLINK_HOPS {
                    violations.push(format!(
                        "Symlink chain exceeded {MAX_SYMLINK_HOPS} hops (cycle or deep chain) starting at '{}'",
                        entry.path
                    ));
                    break;
                }

                let anc_parent = Path::new(&anc_path)
                    .parent()
                    .unwrap_or_else(|| Path::new("/"));
                let anc_res = match resolve_single_symlink_step(anc_parent, anc_target) {
                    Ok(r) => r,
                    Err(reason) => {
                        violations.push(format!(
                            "Multi-hop symlink violation on '{}' via '{}' -> '{}': {reason}",
                            entry.path, anc_path, anc_target
                        ));
                        break;
                    }
                };
                if !is_within_rpm_root(&anc_res, &root_prefix) {
                    violations.push(format!(
                        "Multi-hop symlink escapes Portadora RPM root: '{}' via '{}' -> '{}' (resolved '{}')",
                        entry.path, anc_path, anc_target, anc_res
                    ));
                    break;
                }
                resolved = if remaining.is_empty() {
                    anc_res
                } else {
                    format!("{}/{}", anc_res.trim_end_matches('/'), remaining.join("/"))
                };
                if !is_within_rpm_root(&resolved, &root_prefix) {
                    violations.push(format!(
                        "Multi-hop spliced symlink escapes Portadora RPM root: '{}' (resolved '{}')",
                        entry.path, resolved
                    ));
                    break;
                }
            }
        }
    }
    violations
}

/// Strictly parses the anchored summary line emitted by rpmlint 1.x / 2.x on stdout:
/// `<N> packages and <M> specfiles checked; <E> errors, <W> warnings...`
/// Requires `N >= 1` package actually checked. Returns `None` if unparseable (NEVER guesses `0`).
pub fn parse_rpmlint_counts(stdout_only: &str) -> Option<(usize, usize)> {
    for line in stdout_only.lines().rev() {
        let lower = line.trim().to_ascii_lowercase();
        let Some((lhs, rhs)) = lower.split_once("checked;") else {
            continue;
        };
        if !lhs.contains("package") || !lhs.contains("specfile") {
            continue;
        }
        let lhs_tokens: Vec<&str> = lhs
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|t| !t.is_empty())
            .collect();
        let mut pkg_count: Option<usize> = None;
        for win in lhs_tokens.windows(2) {
            if let Ok(n) = win[0].parse::<usize>() {
                if win[1] == "package" || win[1] == "packages" {
                    pkg_count = Some(n);
                }
            }
        }
        if pkg_count.unwrap_or(0) < 1 {
            continue;
        }

        let mut errors: Option<usize> = None;
        let mut warnings: Option<usize> = None;
        let tokens: Vec<&str> = rhs
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|t| !t.is_empty())
            .collect();
        for win in tokens.windows(2) {
            if let Ok(n) = win[0].parse::<usize>() {
                if win[1] == "error" || win[1] == "errors" {
                    errors = Some(n);
                } else if win[1] == "warning" || win[1] == "warnings" {
                    warnings = Some(n);
                }
            }
        }
        if let (Some(e), Some(w)) = (errors, warnings) {
            return Some((e, w));
        }
    }
    None
}

/// Evaluates whether an RPM inspection + rpmlint execution honestly qualifies for `RpmVerified`.
pub(crate) fn evaluate_rpm_verified(
    inspection_ok: bool,
    rpm_scripts_empty: bool,
    rpmlint_executed: bool,
    rpmlint_exit_ok: bool,
    rpmlint_errors: Option<usize>,
) -> bool {
    inspection_ok
        && rpm_scripts_empty
        && rpmlint_executed
        && rpmlint_exit_ok
        && rpmlint_errors == Some(0)
}

fn query_rpm_raw_stdout(rpm_path: &Path, extra_args: &[&str]) -> Result<String> {
    let out = Command::new("/usr/bin/rpm")
        .env("LC_ALL", "C")
        .arg("-qp")
        .args(extra_args)
        .arg("--")
        .arg(rpm_path)
        .output()
        .context("failed to execute /usr/bin/rpm")?;
    if !out.status.success() {
        bail!(
            "/usr/bin/rpm -qp {} failed: {}",
            extra_args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn query_rpm_lines(rpm_path: &Path, extra_args: &[&str]) -> Result<Vec<String>> {
    let raw = query_rpm_raw_stdout(rpm_path, extra_args)?;
    Ok(raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(ToString::to_string)
        .collect())
}

fn inspect_rpm_signature(rpm_path: &Path) -> String {
    let Ok(out) = Command::new("/usr/bin/rpm")
        .env("LC_ALL", "C")
        .args([
            "-qp",
            "--qf",
            "%{OPENPGP:pgpsig}|%{SIGPGP:pgpsig}|%{RSAHEADER:pgpsig}",
        ])
        .arg("--")
        .arg(rpm_path)
        .output()
    else {
        return "not_checked".to_string();
    };
    if !out.status.success() {
        return "not_checked".to_string();
    }
    let sig_hdr = String::from_utf8_lossy(&out.stdout);
    let has_sig = sig_hdr
        .split('|')
        .any(|part| !part.is_empty() && part != "(none)");
    if !has_sig {
        return "unsigned".to_string();
    }
    match Command::new("/usr/bin/rpm")
        .env("LC_ALL", "C")
        .arg("-K")
        .arg("--")
        .arg(rpm_path)
        .output()
    {
        Ok(k) if k.status.success() => "signed_verified".to_string(),
        Ok(_) => "signature_failed".to_string(),
        Err(_) => "not_checked".to_string(),
    }
}

fn verify_built_rpm_file_internal(
    rpm_path: &Path,
    spec_path: Option<&Path>,
    expected_pkg: Option<&str>,
    spec_sha256: Option<String>,
    srpm_path: Option<&Path>,
    build_backend: &str,
    clean_chroot: bool,
) -> Result<(RpmVerificationReport, bool)> {
    require_non_root().map_err(|e| anyhow::anyhow!(e))?;

    let uid = unsafe { libc::geteuid() };
    let verify_base = std::env::temp_dir().join(format!("portadora-rpmverify-{uid}"));
    let guard = create_exclusive_private_workdir(&verify_base, "verify")?;

    let rpm_file_name = rpm_path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && !n.contains('/') && n.ends_with(".rpm"))
        .unwrap_or("artifact.rpm");
    let immutable_rpm = guard.0.join(rpm_file_name);
    let rpm_sha = snapshot_regular_file_hashed(
        rpm_path,
        &immutable_rpm,
        MAX_RPM_ARTIFACT_BYTES,
        "RPM artifact",
    )?;

    let (immutable_spec, computed_spec_sha) = if let Some(sp) = spec_path {
        let spec_file_name = sp
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty() && !n.contains('/') && n.ends_with(".spec"))
            .unwrap_or("artifact.spec");
        let dst = guard.0.join(spec_file_name);
        let sha = snapshot_regular_file_hashed(sp, &dst, MAX_SPEC_ARTIFACT_BYTES, "RPM spec")?;
        (Some(dst), spec_sha256.unwrap_or(sha))
    } else {
        (None, spec_sha256.unwrap_or_default())
    };

    let rpm_name = query_rpm_lines(&immutable_rpm, &["--qf", "%{NAME}\n"])?
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("RPM header missing Name tag"))?;

    let package = expected_pkg.map(ToString::to_string).unwrap_or_else(|| {
        rpm_name
            .strip_prefix("portadora-")
            .unwrap_or(&rpm_name)
            .to_string()
    });

    if let Some(exp) = expected_pkg {
        let exp_rpm = format!("portadora-{exp}");
        if rpm_name != exp_rpm {
            bail!("Built RPM name mismatch: expected '{exp_rpm}', got '{rpm_name}'");
        }
    }

    let rpm_requires = query_rpm_lines(&immutable_rpm, &["--requires"])?;
    let rpm_provides = query_rpm_lines(&immutable_rpm, &["--provides"])?;
    let rpm_scripts = query_rpm_lines(&immutable_rpm, &["--scripts"])?;
    let rpm_triggers = query_rpm_lines(&immutable_rpm, &["--triggers"])?;
    let rpm_filetriggers = query_rpm_lines(&immutable_rpm, &["--filetriggers"])?;
    let rpm_scripts_empty =
        rpm_scripts.is_empty() && rpm_triggers.is_empty() && rpm_filetriggers.is_empty();

    // Query unspoofable JSON-encoded `mode_octal,filename_json,linkto_json` records with LC_ALL=C
    let raw_entries = query_rpm_raw_stdout(
        &immutable_rpm,
        &[
            "--qf",
            r#"[%{FILEMODES:octal},%{FILENAMES:json},%{FILELINKTOS:json}\n]"#,
        ],
    )?;
    let parsed_entries = parse_rpm_json_file_entries(&raw_entries)?;
    let rpm_files: Vec<String> = parsed_entries.iter().map(|e| e.path.clone()).collect();
    let rpm_signature_status = inspect_rpm_signature(&immutable_rpm);

    let violations = find_rpm_path_confinement_violations(&rpm_name, &rpm_files);
    let mode_link_violations = audit_rpm_modes_and_symlinks(&rpm_name, &parsed_entries);
    let mut notes = Vec::new();
    let mut inspection_ok = true;

    if !violations.is_empty() {
        inspection_ok = false;
        notes.push(format!(
            "Path confinement violation(s) in RPM payload: {}",
            violations.join(", ")
        ));
    }
    if !mode_link_violations.is_empty() {
        inspection_ok = false;
        notes.push(format!(
            "RPM mode/symlink security violation(s): {}",
            mode_link_violations.join("; ")
        ));
    }
    if !rpm_scripts_empty {
        inspection_ok = false;
        notes.push(format!(
            "RPM contains non-empty scriptlets/triggers (scripts={}, triggers={}, filetriggers={}); Portadora native RPMs must be strictly declarative.",
            rpm_scripts.len(),
            rpm_triggers.len(),
            rpm_filetriggers.len()
        ));
    }
    if rpm_files.is_empty() {
        inspection_ok = false;
        notes.push("RPM payload contains zero files.".to_string());
    }

    let (rpmlint_executed, rpmlint_exit_ok, rpmlint_errors, rpmlint_warnings, rpmlint_output) =
        if Path::new("/usr/bin/rpmlint").is_file() {
            let mut cmd = Command::new("/usr/bin/rpmlint");
            cmd.env("LC_ALL", "C").arg("--").arg(&immutable_rpm);
            if let Some(ref sp) = immutable_spec {
                cmd.arg(sp);
            }
            match cmd.output() {
                Ok(out) => {
                    let stdout_s = String::from_utf8_lossy(&out.stdout).to_string();
                    let stderr_s = String::from_utf8_lossy(&out.stderr).to_string();
                    let combined = if stderr_s.trim().is_empty() {
                        stdout_s.clone()
                    } else {
                        format!("{stdout_s}\n{stderr_s}")
                    };
                    let lines: Vec<String> = combined
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .take(80)
                        .map(ToString::to_string)
                        .collect();
                    let counts = parse_rpmlint_counts(&stdout_s);
                    let (errs, warns) = match counts {
                        Some((e, w)) => (Some(e), Some(w)),
                        None => {
                            notes.push(
                                "rpmlint output lacked an anchored summary line; refusing to infer 0 errors (stage stays RpmBuilt)."
                                    .to_string(),
                            );
                            (None, None)
                        }
                    };
                    if !out.status.success() || errs != Some(0) {
                        notes.push(format!(
                            "rpmlint did not pass cleanly (exit_ok={}, errors={:?}, warnings={:?}); stage remains RpmBuilt.",
                            out.status.success(),
                            errs,
                            warns
                        ));
                    }
                    (true, out.status.success(), errs, warns, lines)
                }
                Err(e) => {
                    notes.push(format!("rpmlint execution failed: {e}"));
                    (false, false, None, None, Vec::new())
                }
            }
        } else {
            notes.push(
                "/usr/bin/rpmlint is not installed on this host; stage honestly remains RpmBuilt (install `rpmlint` to reach RpmVerified)."
                    .to_string(),
            );
            (false, false, None, None, Vec::new())
        };

    let hard_security_ok = inspection_ok && rpm_scripts_empty;
    let rpm_verified = evaluate_rpm_verified(
        inspection_ok,
        rpm_scripts_empty,
        rpmlint_executed,
        rpmlint_exit_ok,
        rpmlint_errors,
    );
    let stage = if rpm_verified {
        RpmVerificationStage::RpmVerified
    } else {
        RpmVerificationStage::RpmBuilt
    };

    if rpm_verified {
        notes.push(format!(
            "RPM verified cleanly via TOCTOU-free rpm -qp (JSON paths/S_IFMT/SUID/symlinks/scripts/triggers) + rpmlint (0 errors, {} warnings).",
            rpmlint_warnings.unwrap_or(0)
        ));
    }
    notes.push(
        "Install/upgrade/remove lifecycle has NOT yet been run in a clean VM (rpm_lifecycle_tested=false)."
            .to_string(),
    );

    let report = RpmVerificationReport {
        package,
        rpm_name,
        stage,
        spec_generated: !computed_spec_sha.is_empty(),
        rpm_built: true,
        rpm_verified,
        rpm_lifecycle_tested: false,
        spec_sha256: computed_spec_sha,
        rpm_path: Some(rpm_path.display().to_string()),
        srpm_path: srpm_path.map(|p| p.display().to_string()),
        rpm_sha256: Some(rpm_sha),
        build_backend: build_backend.to_string(),
        clean_chroot,
        rpmlint_executed,
        rpmlint_errors,
        rpmlint_warnings,
        rpmlint_output,
        rpm_requires,
        rpm_provides,
        rpm_files,
        rpm_scripts_empty,
        rpm_signature_status,
        lifecycle_install_ok: None,
        lifecycle_run_ok: None,
        lifecycle_upgrade_ok: None,
        lifecycle_remove_ok: None,
        lifecycle_residue: Vec::new(),
        notes,
    };

    Ok((report, hard_security_ok))
}

/// Independently audits an existing `.rpm` binary package via TOCTOU-free `O_NOFOLLOW` snapshot,
/// real JSON-delimited `rpm -qp` (path confinement, `S_IFMT`, SUID/SGID, multi-hop symlink escape,
/// scripts + triggers + filetriggers), signature query, and anchored `rpmlint` verification.
pub fn verify_built_rpm_file(
    rpm_path: &Path,
    spec_path: Option<&Path>,
    expected_pkg: Option<&str>,
    spec_sha256: Option<String>,
    srpm_path: Option<&Path>,
    build_backend: &str,
    clean_chroot: bool,
) -> Result<RpmVerificationReport> {
    let (report, _hard_ok) = verify_built_rpm_file_internal(
        rpm_path,
        spec_path,
        expected_pkg,
        spec_sha256,
        srpm_path,
        build_backend,
        clean_chroot,
    )?;
    Ok(report)
}

/// Builds a real, collision-free Fedora 45 `.rpm` (and `.src.rpm`) from an audited declarative
/// Native Port recipe, verifies hard security invariants inside a private `0700` workdir FIRST
/// (refusing to publish on any security violation), and then atomically publishes into `out_dir`.
pub fn build_and_verify_fedora_rpm(
    paths: &PortadoraPaths,
    report: &PortabilityReport,
    snapshot_dir: &Path,
    opts: &RpmBuildOptions,
) -> Result<RpmVerificationReport> {
    require_non_root().map_err(|e| anyhow::anyhow!(e))?;

    let ir = &report.ir;
    let pkg = validate_pkg_name(&ir.pkgname).map_err(|e| anyhow::anyhow!(e))?;
    let _rpm_pkg_ok = validate_rpm_name_token(pkg)?;
    let ver = ir
        .validate_version_fields()
        .map_err(|e| anyhow::anyhow!(e))?;

    if report.verdict == AuditVerdict::Rejected || report.security.has_critical_veto {
        bail!(
            "RPM build blocked by deterministic Security Engine: '{}' has verdict Rejected ({} critical finding(s))",
            pkg,
            report.security.critical_count
        );
    }
    let effective_profile = opts.requested_profile.unwrap_or(report.recommended_profile);
    let _verified_fp = verify_audit_integrity_lock(
        paths,
        report,
        effective_profile,
        opts.expected_audit_fingerprint.as_deref(),
        opts.allow_needs_review,
    )?;
    if !ir.build_system.is_declarative_native_candidate() {
        bail!(
            "Direct RPM build only supports declarative prebuilt binaries/AppImages ({:?} requires manual `.spec` review via `portadora emit-spec` or `--strategy arch-oci`)",
            ir.build_system
        );
    }

    if !Path::new("/usr/bin/rpmbuild").is_file() {
        bail!(
            "/usr/bin/rpmbuild is not installed (install `rpm-build` to build Fedora 45 RPM packages; Principle #1: No Silent Fallback)"
        );
    }
    if opts.use_clean_chroot && !Path::new("/usr/bin/mock").is_file() {
        bail!(
            "--clean-chroot requested, but /usr/bin/mock is not installed (Principle #1: No Silent Fallback)"
        );
    }

    paths.ensure_dirs()?;
    let work_base = select_safe_rpmbuild_work_base(paths)?;
    let guard = create_exclusive_private_workdir(&work_base, pkg)?;
    let work_dir = guard.0.clone();

    let stage_dir = work_dir.join("stage");
    let staged = stage_and_discover_native_payload(paths, report, snapshot_dir, &stage_dir)?;
    let primary_rel_str = staged
        .primary_rel_exec
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("Primary executable path is not valid UTF-8"))?;

    let topdir = work_dir.join("topdir");
    if !is_rpmbuild_safe_path(&topdir) {
        bail!(
            "Resolved rpmbuild _topdir path is unsafe: {}",
            topdir.display()
        );
    }
    for sub in ["BUILD", "BUILDROOT", "RPMS", "SOURCES", "SPECS", "SRPMS"] {
        fs::create_dir_all(topdir.join(sub))?;
    }

    let safe_ver_slug: String = ver
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let payload_tar_name = format!("portadora-{pkg}-{safe_ver_slug}-payload.tar");
    let payload_tar_path = topdir.join("SOURCES").join(&payload_tar_name);

    let (tar_ok, _tar_out, tar_err) = run_cmd_captured(
        Command::new("/usr/bin/tar")
            .env("LC_ALL", "C")
            .args([
                "--sort=name",
                "--owner=0",
                "--group=0",
                "--numeric-owner",
                "-cf",
            ])
            .arg(&payload_tar_path)
            .arg("-C")
            .arg(&staged.unpack_dir)
            .arg("."),
    )?;
    if !tar_ok {
        bail!(
            "Failed to pack verified payload tarball for RPM build: {}",
            tar_err.trim()
        );
    }

    let spec_text = generate_buildable_native_rpm_spec(
        ir,
        &report.dependencies,
        &payload_tar_name,
        primary_rel_str,
    )?;
    let spec_sha256 = sha256_bytes(spec_text.as_bytes());
    let spec_path = topdir.join("SPECS").join(format!("portadora-{pkg}.spec"));
    fs::write(&spec_path, spec_text.as_bytes())?;

    let (built_rpm_src, built_srpm_src, build_backend, clean_chroot) = if opts.use_clean_chroot {
        let mut srpm_cmd = Command::new("/usr/bin/rpmbuild");
        srpm_cmd
            .env("LC_ALL", "C")
            .arg("-bs")
            .arg("--define")
            .arg(format!("_topdir {}", topdir.display()))
            .arg("--define")
            .arg("dist .fc45")
            .arg("--")
            .arg(&spec_path);
        let (ok, _o, err) = run_cmd_captured(&mut srpm_cmd)?;
        if !ok {
            bail!(
                "rpmbuild -bs failed while preparing SRPM for Mock: {}",
                err.trim()
            );
        }
        let srpm = find_first_matching_file(&topdir.join("SRPMS"), ".src.rpm", None)
            .ok_or_else(|| anyhow::anyhow!("rpmbuild -bs did not produce an .src.rpm"))?;
        let mock_res = work_dir.join("mock-result");
        fs::create_dir_all(&mock_res)?;
        let mut mock_cmd = Command::new("/usr/bin/mock");
        mock_cmd
            .env("LC_ALL", "C")
            .args(["-r", "fedora-45-x86_64", "--rebuild"])
            .arg(&srpm)
            .arg("--resultdir")
            .arg(&mock_res);
        let (mok, mout, merr) = run_cmd_captured(&mut mock_cmd)?;
        if !opts.quiet_stdout && !merr.trim().is_empty() {
            eprintln!("{merr}");
        }
        if !mok {
            bail!(
                "Mock clean chroot build failed for '{pkg}': {}",
                if merr.trim().is_empty() {
                    mout.trim()
                } else {
                    merr.trim()
                }
            );
        }
        let rpm = find_first_matching_file(&mock_res, ".rpm", Some(".src.rpm"))
            .ok_or_else(|| anyhow::anyhow!("Mock succeeded but produced zero binary .rpm files"))?;
        (rpm, Some(srpm), "mock-fedora-45", true)
    } else {
        let mut rb_cmd = Command::new("/usr/bin/rpmbuild");
        rb_cmd
            .env("LC_ALL", "C")
            .arg("-ba")
            .arg("--define")
            .arg(format!("_topdir {}", topdir.display()))
            .arg("--define")
            .arg("dist .fc45")
            .arg("--")
            .arg(&spec_path);
        let (ok, rout, rerr) = run_cmd_captured(&mut rb_cmd)?;
        if !opts.quiet_stdout && !rerr.trim().is_empty() {
            eprintln!("{rerr}");
        }
        if !ok {
            bail!(
                "rpmbuild -ba failed for '{pkg}': {}",
                if rerr.trim().is_empty() {
                    rout.trim()
                } else {
                    rerr.trim()
                }
            );
        }
        let rpm = find_first_matching_file(&topdir.join("RPMS"), ".rpm", Some(".src.rpm"))
            .ok_or_else(|| {
                anyhow::anyhow!("rpmbuild -ba succeeded but produced zero binary .rpm files")
            })?;
        let srpm = find_first_matching_file(&topdir.join("SRPMS"), ".src.rpm", None);
        (rpm, srpm, "rpmbuild", false)
    };

    // Verify INSIDE private 0700 workdir BEFORE publishing any artifact into `out_dir`.
    let (mut verification, hard_security_ok) = verify_built_rpm_file_internal(
        &built_rpm_src,
        Some(&spec_path),
        Some(pkg),
        Some(spec_sha256),
        built_srpm_src.as_deref(),
        build_backend,
        clean_chroot,
    )?;

    // Hard security gate: NEVER publish an RPM that violates path confinement, SUID/SGID,
    // symlink safety, disallowed S_IFMT, or empty-scriptlet/trigger invariants.
    if !hard_security_ok {
        bail!(
            "Refusing to publish built RPM for '{pkg}' due to hard security inspection failure: {}",
            verification.notes.join(" | ")
        );
    }

    // Surface unmapped Arch runtime dependencies honestly (since __requires_exclude_from disables auto-ELF requires).
    let unmapped_runtime: Vec<String> = report
        .dependencies
        .iter()
        .filter(|d| d.role == "runtime" && d.source == "unmapped")
        .map(|d| d.arch_name.clone())
        .collect();
    if !unmapped_runtime.is_empty() {
        verification.notes.push(format!(
            "Unmapped Arch runtime dependencies omitted from RPM Requires (manual Fedora review advised): {}",
            unmapped_runtime.join(", ")
        ));
    }

    let out_dir = opts
        .out_dir
        .clone()
        .unwrap_or_else(|| paths.root_dir.join("rpms"));
    let rpm_fname = built_rpm_src
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow::anyhow!("Invalid built RPM filename"))?;
    let dest_rpm = atomic_publish_no_symlink(&built_rpm_src, &out_dir, rpm_fname)?;
    let _dest_spec =
        atomic_publish_no_symlink(&spec_path, &out_dir, &format!("portadora-{pkg}.spec"))?;
    let dest_srpm = if let Some(ref srpm_src) = built_srpm_src {
        if let Some(fname) = srpm_src.file_name().and_then(|n| n.to_str()) {
            Some(atomic_publish_no_symlink(srpm_src, &out_dir, fname)?)
        } else {
            None
        }
    } else {
        None
    };

    verification.rpm_path = Some(dest_rpm.display().to_string());
    verification.srpm_path = dest_srpm.map(|p| p.display().to_string());
    Ok(verification)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit_snapshot_dir;
    use crate::ir::AiMode;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    #[test]
    fn confinement_and_json_mode_symlink_auditor_block_spoofing_suid_devices_and_multihop_escapes() {
        let good = vec![
            "/usr/lib/portadora-rpm".to_string(),
            "/usr/lib/portadora-rpm/gojq-bin".to_string(),
            "/usr/lib/portadora-rpm/gojq-bin/gojq".to_string(),
            "/usr/bin/portadora-rpm-gojq-bin".to_string(),
        ];
        assert!(find_rpm_path_confinement_violations("portadora-gojq-bin", &good).is_empty());

        let bad = vec![
            "/usr/lib/portadora-rpm/gojq-bin/gojq".to_string(),
            "/usr/lib/portadora-rpm/gojq-bin/../../../../etc/cron.d/evil".to_string(),
            "/usr/lib/.build-id/../../../etc/shadow".to_string(),
            "/usr/lib/portadora-rpm/gojq-bin/./gojq".to_string(),
            "/usr/lib/portadora-rpm/gojq-bin/tab\t100755\t".to_string(),
            "/usr/bin/gojq".to_string(),
        ];
        let v = find_rpm_path_confinement_violations("portadora-gojq-bin", &bad);
        assert_eq!(v.len(), 5, "all traversal, control-char, and host paths must be flagged: {v:?}");

        // JSON record parsing blocks malformed lines and preserves control chars for rejection
        let raw_json = "104755,\"/usr/lib/portadora-rpm/gojq-bin/suid\",\"\"\n\
                        020666,\"/usr/lib/portadora-rpm/gojq-bin/chardev\",\"\"\n\
                        notoctal,\"/usr/lib/portadora-rpm/gojq-bin/badmode\",\"\"\n\
                        100755,\"/usr/lib/portadora-rpm/gojq-bin/x\\t100755\",\"\"\n\
                        120777,\"/usr/lib/portadora-rpm/gojq-bin/abslink\",\"/etc/passwd\"\n\
                        120777,\"/usr/lib/portadora-rpm/gojq-bin/normdotdot\",\"a/b/c/../../../../etc/shadow\"\n\
                        120777,\"/usr/lib/portadora-rpm/gojq-bin/a/b/up\",\"../../../..\"\n\
                        120777,\"/usr/lib/portadora-rpm/gojq-bin/esc\",\"a/b/up\"\n\
                        120777,\"/usr/lib/portadora-rpm/gojq-bin/oklink\",\"gojq\"\n";
        let entries = parse_rpm_json_file_entries(raw_json).unwrap();
        let mv = audit_rpm_modes_and_symlinks("portadora-gojq-bin", &entries);
        // Every hostile entry except oklink (8 entries) must trigger violations!
        assert!(mv.len() >= 8, "expected >=8 security violations, got {}: {mv:?}", mv.len());

        // Malformed JSON line fails closed
        assert!(parse_rpm_json_file_entries("not-json-line\n").is_err());

        // Trailing slash rejected in confinement check
        let trailing = vec!["/usr/lib/portadora-rpm/gojq-bin/".to_string()];
        assert_eq!(
            find_rpm_path_confinement_violations("portadora-gojq-bin", &trailing).len(),
            1
        );

        // Packaged entry beneath a packaged symlink MUST be rejected (Round-3 Blocker A)
        let under_symlink = parse_rpm_json_file_entries(
            "120777,\"/usr/lib/portadora-rpm/gojq-bin/a/b/c/alias\",\"../../..\"\n\
             120777,\"/usr/lib/portadora-rpm/gojq-bin/a/b/c/alias/escape\",\"../../../../etc/passwd\"\n",
        )
        .unwrap();
        let us_v = audit_rpm_modes_and_symlinks("portadora-gojq-bin", &under_symlink);
        assert!(
            us_v.iter().any(|m| m.contains("beneath packaged symlink ancestor")),
            "expected packaged-entry-beneath-symlink rejection, got: {us_v:?}"
        );

        // Directory-symlink cycle MUST hit MAX_SYMLINK_HOPS via component splicing (Round-3 Blocker B)
        let cycle_entries = parse_rpm_json_file_entries(
            "120777,\"/usr/lib/portadora-rpm/gojq-bin/a\",\"b\"\n\
             120777,\"/usr/lib/portadora-rpm/gojq-bin/b/c\",\"../a/c\"\n",
        )
        .unwrap();
        let cyc_v = audit_rpm_modes_and_symlinks("portadora-gojq-bin", &cycle_entries);
        assert!(
            cyc_v.iter().any(|m| m.contains("exceeded") && m.contains("hops")),
            "expected symlink cycle hop limit violation, got: {cyc_v:?}"
        );

        // Multi-hop directory symlink chain escaping RPM root MUST be caught
        let dir_escape = parse_rpm_json_file_entries(
            "120777,\"/usr/lib/portadora-rpm/gojq-bin/d1\",\"d2\"\n\
             120777,\"/usr/lib/portadora-rpm/gojq-bin/d2\",\"../..\"\n\
             120777,\"/usr/lib/portadora-rpm/gojq-bin/link\",\"d1/sub\"\n",
        )
        .unwrap();
        let de_v = audit_rpm_modes_and_symlinks("portadora-gojq-bin", &dir_escape);
        assert!(
            de_v.iter().any(|m| m.contains("escapes Portadora RPM root")),
            "expected multi-hop directory escape violation, got: {de_v:?}"
        );
    }

    #[test]
    fn parses_anchored_rpmlint_summary_requiring_nonzero_packages_checked() {
        assert_eq!(
            parse_rpmlint_counts("1 packages and 0 specfiles checked; 0 errors, 2 warnings."),
            Some((0, 2))
        );
        assert_eq!(
            parse_rpmlint_counts(
                "portadora-demo.x86_64: E: unstripped-binary\n 1 packages and 1 specfiles checked; 3 errors, 1 warnings, 0 badness."
            ),
            Some((3, 1))
        );
        assert_eq!(
            parse_rpmlint_counts("0 packages and 0 specfiles checked; 0 errors, 0 warnings."),
            None
        );
        assert_eq!(
            parse_rpmlint_counts("fake payload output: 0 errors, 0 warnings"),
            None
        );
        assert!(!evaluate_rpm_verified(true, true, true, true, None));
        assert!(!evaluate_rpm_verified(true, true, true, false, Some(0)));
        assert!(!evaluate_rpm_verified(true, true, true, true, Some(1)));
        assert!(!evaluate_rpm_verified(true, false, true, true, Some(0)));
        assert!(evaluate_rpm_verified(true, true, true, true, Some(0)));
    }

    #[test]
    fn private_dir_and_ancestor_guards_reject_broad_mode_and_symlink_ancestors() {
        let tmp = TempDir::new().unwrap();
        let broad = tmp.path().join("broad");
        fs::create_dir(&broad).unwrap();
        fs::set_permissions(&broad, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(ensure_private_owned_dir_0700(&broad).is_err());

        let real_dir = tmp.path().join("real");
        fs::create_dir(&real_dir).unwrap();
        let link_ancestor = tmp.path().join("link_anc");
        symlink(&real_dir, &link_ancestor).unwrap();
        let nested = link_ancestor.join("sub_out");
        assert!(
            ensure_dir_ancestors_no_symlink(&nested, 0o755).is_err(),
            "symlinked ancestor must be refused even when nested child does not exist yet"
        );

        assert!(is_rpmbuild_safe_path(Path::new("/tmp/portadora-memtest86+-bin")));
        assert!(!is_rpmbuild_safe_path(Path::new("/tmp/bad %dir")));
    }

    #[test]
    fn verify_built_rpm_file_rejects_symlinks() {
        let tmp = TempDir::new().unwrap();
        let real_file = tmp.path().join("real.rpm");
        fs::write(&real_file, b"not-an-rpm").unwrap();
        let link_file = tmp.path().join("link.rpm");
        symlink(&real_file, &link_file).unwrap();
        let err = verify_built_rpm_file(&link_file, None, None, None, None, "external", false)
            .unwrap_err()
            .to_string();
        assert!(
            err.to_ascii_lowercase().contains("symlink")
                || err.contains("Too many levels of symbolic links"),
            "got: {err}"
        );
    }

    #[test]
    fn enforces_rejected_needs_review_and_non_declarative_cargo_vetoes() {
        let tmp = TempDir::new().unwrap();
        let paths = PortadoraPaths::from_roots(
            tmp.path().join("root"),
            tmp.path().join("bin"),
            tmp.path().join("desktop"),
        );

        let snap_rej = tmp.path().join("snap_rej");
        fs::create_dir_all(&snap_rej).unwrap();
        let bin_bytes = b"#!/bin/sh\necho hi\n";
        let hash = sha256_bytes(bin_bytes);
        fs::write(snap_rej.join("demo-bin"), bin_bytes).unwrap();
        fs::write(
            snap_rej.join(".SRCINFO"),
            format!(
                "pkgbase = demo-bin\n\tpkgver = 1.0.0\n\tpkgrel = 1\n\tarch = x86_64\n\tsource = demo-bin\n\tsha256sums = {hash}\npkgname = demo-bin\n"
            ),
        )
        .unwrap();
        fs::write(
            snap_rej.join("PKGBUILD"),
            "pkgname=demo-bin\npkgver=1.0.0\npkgrel=1\narch=(x86_64)\nsource=('http://insecure.example/demo-bin')\nsha256sums=('SKIP')\n",
        )
        .unwrap();
        let rep_rej = audit_snapshot_dir(&snap_rej, false, AiMode::Off).unwrap();
        assert_eq!(rep_rej.verdict, AuditVerdict::Rejected);
        assert!(
            build_and_verify_fedora_rpm(&paths, &rep_rej, &snap_rej, &RpmBuildOptions::default())
                .unwrap_err()
                .to_string()
                .contains("Rejected")
        );

        let snap_nr = tmp.path().join("snap_nr");
        fs::create_dir_all(&snap_nr).unwrap();
        fs::write(snap_nr.join("nr-bin"), bin_bytes).unwrap();
        fs::write(snap_nr.join("nr.install"), "post_install() { echo ok; }\n").unwrap();
        fs::write(
            snap_nr.join(".SRCINFO"),
            format!(
                "pkgbase = nr-bin\n\tpkgver = 1.0.0\n\tpkgrel = 1\n\tarch = x86_64\n\tinstall = nr.install\n\tsource = nr-bin\n\tsha256sums = {hash}\npkgname = nr-bin\n"
            ),
        )
        .unwrap();
        fs::write(
            snap_nr.join("PKGBUILD"),
            format!(
                "pkgname=nr-bin\npkgver=1.0.0\npkgrel=1\narch=(x86_64)\ninstall=nr.install\nsource=('nr-bin')\nsha256sums=('{hash}')\npackage() {{ install -Dm755 nr-bin \"$pkgdir/usr/bin/nr\"; }}\n"
            ),
        )
        .unwrap();
        let rep_nr = audit_snapshot_dir(&snap_nr, false, AiMode::Off).unwrap();
        assert_eq!(rep_nr.verdict, AuditVerdict::NeedsReview);
        assert!(
            build_and_verify_fedora_rpm(&paths, &rep_nr, &snap_nr, &RpmBuildOptions::default())
                .unwrap_err()
                .to_string()
                .contains("NeedsReview")
        );

        let snap_cargo = tmp.path().join("snap_cargo");
        fs::create_dir_all(&snap_cargo).unwrap();
        fs::write(snap_cargo.join("src.tar.gz"), bin_bytes).unwrap();
        fs::write(
            snap_cargo.join(".SRCINFO"),
            format!(
                "pkgbase = demo-cargo\n\tpkgver = 1.0.0\n\tpkgrel = 1\n\tarch = x86_64\n\tmakedepends = rust\n\tsource = src.tar.gz\n\tsha256sums = {hash}\npkgname = demo-cargo\n"
            ),
        )
        .unwrap();
        fs::write(
            snap_cargo.join("PKGBUILD"),
            format!(
                "pkgname=demo-cargo\npkgver=1.0.0\npkgrel=1\narch=(x86_64)\nmakedepends=(rust)\nsource=('src.tar.gz')\nsha256sums=('{hash}')\nbuild() {{ cargo build --release; }}\n"
            ),
        )
        .unwrap();
        let rep_cargo = audit_snapshot_dir(&snap_cargo, false, AiMode::Off).unwrap();
        assert!(
            build_and_verify_fedora_rpm(
                &paths,
                &rep_cargo,
                &snap_cargo,
                &RpmBuildOptions {
                    allow_needs_review: true,
                    expected_audit_fingerprint: Some(
                        rep_cargo.audit_fingerprint.fingerprint_sha256.clone()
                    ),
                    ..Default::default()
                },
            )
            .unwrap_err()
            .to_string()
            .contains("Direct RPM build only supports declarative")
        );
    }

    #[test]
    fn builds_and_verifies_real_fedora45_rpm_and_blocks_symlink_out_dir_ancestors() {
        if !Path::new("/usr/bin/rpmbuild").is_file() {
            return;
        }
        let tmp = TempDir::new().unwrap();
        let snap = tmp.path().join("snap");
        fs::create_dir_all(&snap).unwrap();
        let script = b"#!/bin/sh\necho PORTADORA_RPM_OK_5103\n";
        let hash = sha256_bytes(script);
        fs::write(snap.join("hello-tool"), script).unwrap();
        fs::write(
            snap.join(".SRCINFO"),
            format!(
                "pkgbase = hello-tool-bin\n\tpkgdesc = Real Fedora 45 RPM test tool\n\tpkgver = 1.2.3\n\tpkgrel = 1\n\turl = https://example.org/hello-tool\n\tarch = x86_64\n\tlicense = MIT\n\tsource = hello-tool\n\tsha256sums = {hash}\npkgname = hello-tool-bin\n"
            ),
        )
        .unwrap();
        fs::write(
            snap.join("PKGBUILD"),
            format!(
                "pkgname=hello-tool-bin\npkgdesc='Real Fedora 45 RPM test tool'\npkgver=1.2.3\npkgrel=1\nurl='https://example.org/hello-tool'\narch=(x86_64)\nlicense=('MIT')\nsource=('hello-tool')\nsha256sums=('{hash}')\npackage() {{\n  install -Dm755 hello-tool \"$pkgdir/usr/bin/hello-tool\"\n}}\n"
            ),
        )
        .unwrap();

        let paths = PortadoraPaths::from_roots(
            tmp.path().join("root"),
            tmp.path().join("bin"),
            tmp.path().join("desktop"),
        );
        let rep = audit_snapshot_dir(&snap, false, AiMode::Off).unwrap();
        assert_eq!(rep.verdict, AuditVerdict::Portable);

        let rpm_rep = build_and_verify_fedora_rpm(
            &paths,
            &rep,
            &snap,
            &RpmBuildOptions {
                allow_needs_review: false,
                requested_profile: None,
                expected_audit_fingerprint: None,
                use_clean_chroot: false,
                out_dir: Some(tmp.path().join("out")),
                local_snapshot_dir: Some(snap.clone()),
                quiet_stdout: true,
            },
        )
        .expect("real rpmbuild must succeed");

        assert!(rpm_rep.rpm_built);
        assert!(!rpm_rep.rpm_lifecycle_tested);
        assert_eq!(rpm_rep.rpm_name, "portadora-hello-tool-bin");
        assert!(rpm_rep.rpm_scripts_empty);
        assert!(rpm_rep.rpm_sha256.as_deref().is_some_and(|h| h.len() == 64));
        assert!(rpm_rep
            .rpm_files
            .iter()
            .any(|f| f == "/usr/bin/portadora-rpm-hello-tool-bin"));
        assert!(rpm_rep
            .rpm_files
            .iter()
            .any(|f| f == "/usr/lib/portadora-rpm/hello-tool-bin/bin/hello-tool"));
        if Path::new("/usr/bin/rpmlint").is_file() {
            assert!(rpm_rep.rpmlint_executed);
        } else {
            assert!(!rpm_rep.rpmlint_executed);
            assert_eq!(rpm_rep.stage, RpmVerificationStage::RpmBuilt);
            assert!(!rpm_rep.rpm_verified);
        }

        // Refuse symlinked ancestor out_dir even when nested child does not exist yet
        let real_out = tmp.path().join("real_out");
        fs::create_dir_all(&real_out).unwrap();
        let link_out = tmp.path().join("link_out");
        symlink(&real_out, &link_out).unwrap();
        let link_err = build_and_verify_fedora_rpm(
            &paths,
            &rep,
            &snap,
            &RpmBuildOptions {
                out_dir: Some(link_out.join("nested")),
                local_snapshot_dir: Some(snap.clone()),
                quiet_stdout: true,
                ..Default::default()
            },
        )
        .unwrap_err()
        .to_string();
        assert!(link_err.contains("symlink"), "got: {link_err}");

        if !Path::new("/usr/bin/mock").is_file() {
            let err = build_and_verify_fedora_rpm(
                &paths,
                &rep,
                &snap,
                &RpmBuildOptions {
                    use_clean_chroot: true,
                    ..Default::default()
                },
            )
            .unwrap_err()
            .to_string();
            assert!(err.contains("mock"), "got: {err}");
        }
    }
}
