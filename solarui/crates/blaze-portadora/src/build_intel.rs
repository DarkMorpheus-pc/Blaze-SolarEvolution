//! Portadora Build Intelligence Engine (Blaze SolarEvolution 5.12.6):
//! - CPU & RAM cgroup v2 aware smart parallelism (never starves the live SolarUI desktop).
//! - Private, owner-only (`0700`) bounded `ccache` / `sccache` compiler cache integration.
//! - Content-addressed `BuildArtifactCache` keyed strictly by `BuildFingerprint::fingerprint_sha256`
//!   with `O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK`, `0700`/`0600` permission enforcement, and full
//!   on-disk SHA-256 verification before any cache hit is accepted.

use crate::cil::PortadoraPaths;
use crate::ir::{validate_pkg_name, BuildFingerprint, BuildSystem};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use solar_common::sha256::Sha256;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::os::unix::io::AsRawFd;
use std::path::{Component, Path, PathBuf};

const MAX_CACHE_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_CACHED_RPM_BYTES: u64 = 1024 * 1024 * 1024; // 1 GiB cap
const MAX_CACHED_SPEC_BYTES: u64 = 4 * 1024 * 1024; // 4 MiB cap

fn current_euid() -> u32 {
    // SAFETY: `libc::geteuid()` is a thread-safe, side-effect-free POSIX syscall wrapper.
    unsafe { libc::geteuid() }
}

/// Computes SHA-256 directly from an ALREADY-OPEN `File` handle with a hard byte limit
/// (zero path re-open -> zero TOCTOU symlink/FIFO/size swap window).
pub(crate) fn sha256_open_file_bounded(
    file: &mut fs::File,
    max_bytes: u64,
    label: &Path,
) -> Result<String> {
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > max_bytes {
            bail!(
                "File '{}' exceeded {max_bytes}-byte bounded SHA-256 read cap",
                label.display()
            );
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize_hex())
}

/// CPU/RAM/cgroup-aware build concurrency and OCI container resource budget.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BuildResourceBudget {
    pub host_cpus: usize,
    pub cgroup_cpu_quota_cores: Option<usize>,
    pub effective_avail_mem_mib: u64,
    pub concurrent_builds: usize,
    pub parallel_jobs: usize,
    pub oci_cpus: usize,
    pub oci_memory_mb: u64,
}

impl BuildResourceBudget {
    /// Detects current host/cgroup v2 CPU & memory limits (walking the process's actual
    /// `/proc/self/cgroup` hierarchy up to `/sys/fs/cgroup`) and computes a desktop-safe budget.
    pub fn detect(concurrent_builds: usize) -> Self {
        let host_cpus = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2);
        let cgroup_dirs = resolve_self_cgroup_v2_dirs(
            Path::new("/proc/self/cgroup"),
            Path::new("/sys/fs/cgroup"),
        );
        let cgroup_cpu_quota_cores = detect_tightest_cgroup_v2_cpu_quota(&cgroup_dirs);
        let host_avail_mib = read_proc_mem_available_mib(Path::new("/proc/meminfo")).unwrap_or(4096);
        let cgroup_avail_mib = detect_tightest_cgroup_v2_avail_mem_mib(&cgroup_dirs);
        let effective_avail_mem_mib = match cgroup_avail_mib {
            Some(cg) => host_avail_mib.min(cg),
            None => host_avail_mib,
        };
        Self::compute(
            host_cpus,
            cgroup_cpu_quota_cores,
            effective_avail_mem_mib,
            concurrent_builds,
        )
    }

    /// Pure deterministic budget computation preserving desktop headroom (>=1 core when >=4 cores,
    /// >=2048 MiB RAM reserve when host has >=4096 MiB available).
    pub fn compute(
        host_cpus: usize,
        cgroup_cpu_quota_cores: Option<usize>,
        effective_avail_mem_mib: u64,
        concurrent_builds: usize,
    ) -> Self {
        let host_cpus = host_cpus.max(1);
        let concurrent = concurrent_builds.max(1);

        let usable_cpus = match cgroup_cpu_quota_cores {
            Some(q) => host_cpus.min(q.max(1)),
            None => host_cpus,
        };
        // Reserve 1 core for SolarUI/Niri compositor on 4+ core systems so builds never lock the desktop.
        let desktop_safe_cpus = if usable_cpus >= 4 {
            usable_cpus - 1
        } else {
            usable_cpus
        };

        // Reserve 2048 MiB for live desktop when system has >= 4096 MiB free, else cap to half free RAM.
        let build_mem_budget_mib = if effective_avail_mem_mib >= 4096 {
            effective_avail_mem_mib - 2048
        } else {
            (effective_avail_mem_mib / 2).max(512)
        };
        let per_build_mem_mib = (build_mem_budget_mib / (concurrent as u64)).clamp(512, 8192);
        // Each parallel compiler job budgets ~768 MiB to prevent OOM thrashing on Rust/C++ templates.
        let mem_bound_jobs = ((per_build_mem_mib / 768) as usize).max(1);
        let cpu_bound_jobs = (desktop_safe_cpus / concurrent).max(1);
        let parallel_jobs = cpu_bound_jobs.min(mem_bound_jobs).clamp(1, 16);

        let oci_cpus = parallel_jobs.clamp(1, desktop_safe_cpus.max(1));
        let oci_memory_mb = per_build_mem_mib.clamp(1024, 6144);

        Self {
            host_cpus,
            cgroup_cpu_quota_cores,
            effective_avail_mem_mib,
            concurrent_builds: concurrent,
            parallel_jobs,
            oci_cpus,
            oci_memory_mb,
        }
    }

    pub fn makeflags(&self) -> String {
        format!("-j{}", self.parallel_jobs)
    }
}

/// Parses Linux cgroup v2 `cpu.max` (`"<quota_us> <period_us>"` or `"max <period_us>"`).
pub fn parse_cgroup_v2_cpu_max(raw: &str) -> Option<usize> {
    let mut parts = raw.split_whitespace();
    let quota_tok = parts.next()?;
    if quota_tok == "max" {
        return None;
    }
    let period_tok = parts.next()?;
    let quota: u64 = quota_tok.parse().ok()?;
    let period: u64 = period_tok.parse().ok()?;
    if quota == 0 || period == 0 {
        return None;
    }
    let cores = (quota / period) as usize;
    Some(cores.max(1))
}

/// Resolves the process's unified cgroup v2 directory hierarchy from `/proc/self/cgroup`
/// (`0::<rel_path>`) walking upward to `cgroup_root`.
pub fn resolve_self_cgroup_v2_dirs(proc_self_cgroup: &Path, cgroup_root: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(raw) = fs::read_to_string(proc_self_cgroup) {
        for line in raw.lines() {
            if let Some(rel) = line.strip_prefix("0::") {
                let rel_trimmed = rel.trim().trim_start_matches('/');
                if !rel_trimmed.is_empty() && !rel_trimmed.contains("..") {
                    let mut cur = cgroup_root.join(rel_trimmed);
                    loop {
                        dirs.push(cur.clone());
                        if cur == cgroup_root {
                            break;
                        }
                        match cur.parent() {
                            Some(p) if p.starts_with(cgroup_root) => cur = p.to_path_buf(),
                            _ => break,
                        }
                    }
                    return dirs;
                }
            }
        }
    }
    dirs.push(cgroup_root.to_path_buf());
    dirs
}

pub fn detect_tightest_cgroup_v2_cpu_quota(cgroup_dirs: &[PathBuf]) -> Option<usize> {
    cgroup_dirs
        .iter()
        .filter_map(|d| read_cgroup_v2_cpu_quota_cores(&d.join("cpu.max")))
        .min()
}

pub fn detect_tightest_cgroup_v2_avail_mem_mib(cgroup_dirs: &[PathBuf]) -> Option<u64> {
    cgroup_dirs
        .iter()
        .filter_map(|d| {
            read_cgroup_v2_avail_mem_mib(&d.join("memory.max"), &d.join("memory.current"))
        })
        .min()
}

fn read_cgroup_v2_cpu_quota_cores(path: &Path) -> Option<usize> {
    let raw = fs::read_to_string(path).ok()?;
    parse_cgroup_v2_cpu_max(&raw)
}

fn read_cgroup_v2_avail_mem_mib(max_path: &Path, cur_path: &Path) -> Option<u64> {
    let max_raw = fs::read_to_string(max_path).ok()?;
    let trimmed = max_raw.trim();
    if trimmed == "max" {
        return None;
    }
    let max_bytes: u64 = trimmed.parse().ok()?;
    let cur_bytes: u64 = fs::read_to_string(cur_path)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    Some(max_bytes.saturating_sub(cur_bytes) / (1024 * 1024))
}

fn read_proc_mem_available_mib(path: &Path) -> Option<u64> {
    let txt = fs::read_to_string(path).ok()?;
    for line in txt.lines() {
        if let Some(rest) = line.strip_prefix("MemAvailable:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kb / 1024);
        }
    }
    None
}

/// Host/container compiler cache discovery (`ccache` for C/C++, `sccache` for Rust/Cargo).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CompilerCacheStatus {
    pub enabled: bool,
    pub ccache_available: bool,
    pub sccache_available: bool,
    pub ccache_dir: Option<String>,
    pub sccache_dir: Option<String>,
    pub max_size_spec: String,
}

impl CompilerCacheStatus {
    pub fn detect(paths: &PortadoraPaths, allow_cache: bool) -> Self {
        let ccache_available = Path::new("/usr/bin/ccache").is_file();
        let sccache_available = Path::new("/usr/bin/sccache").is_file();
        if !allow_cache {
            return Self {
                enabled: false,
                ccache_available,
                sccache_available,
                ccache_dir: None,
                sccache_dir: None,
                max_size_spec: "2G".to_string(),
            };
        }
        let ccache_dir = ensure_private_cache_dir(&paths.cache_dir.join("compiler/ccache"))
            .ok()
            .map(|p| p.display().to_string());
        let sccache_dir = ensure_private_cache_dir(&paths.cache_dir.join("compiler/sccache"))
            .ok()
            .map(|p| p.display().to_string());
        Self {
            enabled: true,
            ccache_available,
            sccache_available,
            ccache_dir,
            sccache_dir,
            max_size_spec: "2G".to_string(),
        }
    }

    /// Returns whether this build system benefits from compiler cache mounts (`ccache`/`sccache`).
    pub fn relevant_for_build_system(bs: BuildSystem) -> (&'static str, bool) {
        match bs {
            BuildSystem::Cargo => ("sccache", true),
            BuildSystem::CMake | BuildSystem::Meson | BuildSystem::MakeAutotools => ("ccache", true),
            _ => ("none", false),
        }
    }
}

/// Validates and creates an owner-only `0700` non-symlink directory without any creation-time
/// mode race (`DirBuilder::mode(0o700)`). Fails closed on ANY symlink ancestor, symlink leaf,
/// foreign owner, or pre-existing broad-mode (`mode & 0o077 != 0`) target directory.
pub fn ensure_private_cache_dir(dir: &Path) -> Result<PathBuf> {
    let mut cur = PathBuf::new();
    let comps: Vec<Component<'_>> = dir.components().collect();
    if comps.is_empty() {
        bail!("Empty cache directory path");
    }
    for (idx, comp) in comps.iter().enumerate() {
        let is_leaf = idx + 1 == comps.len();
        match comp {
            Component::RootDir => {
                cur.push(comp.as_os_str());
                continue;
            }
            Component::CurDir => continue,
            Component::ParentDir => {
                bail!("Refusing parent-traversal component in cache path '{}'", dir.display());
            }
            Component::Prefix(_) | Component::Normal(_) => {
                cur.push(comp.as_os_str());
            }
        }
        match fs::symlink_metadata(&cur) {
            Ok(m) => {
                if m.file_type().is_symlink() || !m.is_dir() {
                    bail!(
                        "Refusing symlink or non-directory component '{}' in cache path '{}'",
                        cur.display(),
                        dir.display()
                    );
                }
                if is_leaf {
                    if m.uid() != current_euid() || (m.mode() & 0o077) != 0 {
                        bail!(
                            "Refusing unsafe pre-existing cache directory '{}' (uid={} mode={:o}; expected uid={} mode 0700)",
                            cur.display(),
                            m.uid(),
                            m.mode() & 0o777,
                            current_euid()
                        );
                    }
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                DirBuilder::new()
                    .mode(0o700)
                    .create(&cur)
                    .with_context(|| format!("Failed creating 0700 cache dir '{}'", cur.display()))?;
                let created = fs::symlink_metadata(&cur)?;
                if created.file_type().is_symlink()
                    || !created.is_dir()
                    || created.uid() != current_euid()
                    || (created.mode() & 0o077) != 0
                {
                    bail!(
                        "Newly created cache directory '{}' failed strict 0700 non-symlink ownership check",
                        cur.display()
                    );
                }
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(dir.to_path_buf())
}

fn validate_sha256_hex(s: &str) -> Result<&str> {
    if s.len() != 64 || !s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        bail!("Invalid lowercase 64-hex SHA-256 fingerprint: '{s}'");
    }
    Ok(s)
}

fn validate_single_leaf_name<'a>(name: &'a str, expected_suffix: &str) -> Result<&'a str> {
    if name.is_empty()
        || name.len() > 200
        || name.starts_with('.')
        || name.starts_with('-')
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.contains('\0')
        || !name.ends_with(expected_suffix)
    {
        bail!("Unsafe cached artifact filename: '{name}'");
    }
    Ok(name)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedRpmManifest {
    pub pkgname: String,
    pub fingerprint: BuildFingerprint,
    pub rpm_filename: String,
    pub rpm_sha256: String,
    pub spec_filename: String,
    pub spec_sha256: String,
    pub srpm_filename: Option<String>,
    pub srpm_sha256: Option<String>,
    pub build_backend: String,
    pub clean_chroot: bool,
    pub source_date_epoch: i64,
}

#[derive(Debug, Clone)]
pub struct CachedRpmHit {
    pub manifest: CachedRpmManifest,
    pub rpm_path: PathBuf,
    pub spec_path: PathBuf,
    pub srpm_path: Option<PathBuf>,
}

/// Content-addressed local build artifact store keyed by `BuildFingerprint::fingerprint_sha256`.
/// Any change to source commit, PKGBUILD, .SRCINFO, .install hooks, checksums, dependencies,
/// compiler/toolchain version, build flags, or optimization profile produces a new key (instant miss).
pub struct BuildArtifactCache {
    root_dir: PathBuf,
}

impl BuildArtifactCache {
    pub fn from_paths(paths: &PortadoraPaths) -> Self {
        Self {
            root_dir: paths.cache_dir.join("artifacts"),
        }
    }

    pub fn new(root_dir: PathBuf) -> Self {
        Self { root_dir }
    }

    fn verify_existing_private_dir(dir: &Path) -> Result<bool> {
        match fs::symlink_metadata(dir) {
            Ok(m) => {
                if m.file_type().is_symlink()
                    || !m.is_dir()
                    || m.uid() != current_euid()
                    || (m.mode() & 0o077) != 0
                {
                    bail!(
                        "Refusing unsafe artifact cache directory '{}' (must be 0700 non-symlink owned by uid {})",
                        dir.display(),
                        current_euid()
                    );
                }
                Ok(true)
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    /// Copies a regular file into `dst_dir/leaf` atomically with `0600` mode while computing its
    /// exact SHA-256 in-flight from the single `O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK` file handle
    /// (zero second open, zero TOCTOU window).
    fn copy_regular_0600_atomic(
        src: &Path,
        dst_dir: &Path,
        leaf: &str,
        max_bytes: u64,
    ) -> Result<(PathBuf, String)> {
        let mut in_f = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
            .open(src)
            .with_context(|| format!("Failed opening artifact source '{}'", src.display()))?;
        let meta = in_f.metadata()?;
        if !meta.is_file() || meta.len() > max_bytes {
            bail!(
                "Refusing non-regular or oversized artifact '{}' ({} bytes)",
                src.display(),
                meta.len()
            );
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp_path = dst_dir.join(format!(".{leaf}.tmp.{}.{nanos}", std::process::id()));
        let final_path = dst_dir.join(leaf);
        let mut out_f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .mode(0o600)
            .open(&tmp_path)?;
        let copy_res: Result<String> = (|| {
            let rc = unsafe { libc::fchmod(out_f.as_raw_fd(), 0o600) };
            if rc != 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            let mut hasher = Sha256::new();
            let mut buf = [0u8; 64 * 1024];
            let mut total: u64 = 0;
            loop {
                let n = in_f.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                total = total.saturating_add(n as u64);
                if total > max_bytes {
                    bail!("Artifact '{}' exceeded {max_bytes}-byte cache limit", src.display());
                }
                hasher.update(&buf[..n]);
                out_f.write_all(&buf[..n])?;
            }
            out_f.sync_all()?;
            Ok(hasher.finalize_hex())
        })();
        drop(out_f);
        let digest = match copy_res {
            Ok(d) => d,
            Err(e) => {
                let _ = fs::remove_file(&tmp_path);
                return Err(e);
            }
        };
        if let Err(e) = fs::rename(&tmp_path, &final_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(e.into());
        }
        Ok((final_path, digest))
    }

    fn verify_cached_file(path: &Path, expected_sha256: &str, max_bytes: u64) -> Result<()> {
        let mut f = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
            .open(path)
            .with_context(|| format!("Cached artifact unreadable or symlink: {}", path.display()))?;
        let m = f.metadata()?;
        if !m.is_file()
            || m.len() > max_bytes
            || m.uid() != current_euid()
            || (m.mode() & 0o077) != 0
        {
            bail!(
                "Cached artifact '{}' failed strict 0600 regular-file ownership check",
                path.display()
            );
        }
        let actual = sha256_open_file_bounded(&mut f, max_bytes, path)?;
        if actual != expected_sha256 {
            bail!(
                "BUILD_CACHE_TAMPERED: '{}' digest {actual} != expected {expected_sha256}",
                path.display()
            );
        }
        Ok(())
    }

    /// Stores verified RPM + spec (+ optional SRPM) under `artifacts/<fingerprint_sha256>/`.
    pub fn store_rpm(
        &self,
        pkgname: &str,
        fingerprint: &BuildFingerprint,
        rpm_src: &Path,
        spec_src: &Path,
        srpm_src: Option<&Path>,
        build_backend: &str,
        clean_chroot: bool,
        source_date_epoch: i64,
    ) -> Result<PathBuf> {
        let pkg = validate_pkg_name(pkgname).map_err(|e| anyhow::anyhow!(e))?;
        let mut norm_fp = fingerprint.clone();
        norm_fp.recompute_digest();
        let fp_hex = validate_sha256_hex(&norm_fp.fingerprint_sha256)?;

        ensure_private_cache_dir(&self.root_dir)?;
        let entry_dir = ensure_private_cache_dir(&self.root_dir.join(fp_hex))?;

        let rpm_leaf = rpm_src
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| anyhow::anyhow!("Invalid RPM filename"))?;
        validate_single_leaf_name(rpm_leaf, ".rpm")?;
        let spec_leaf = format!("portadora-{pkg}.spec");
        validate_single_leaf_name(&spec_leaf, ".spec")?;

        let (_cached_rpm, rpm_sha256) =
            Self::copy_regular_0600_atomic(rpm_src, &entry_dir, rpm_leaf, MAX_CACHED_RPM_BYTES)?;
        let (_cached_spec, spec_sha256) =
            Self::copy_regular_0600_atomic(spec_src, &entry_dir, &spec_leaf, MAX_CACHED_SPEC_BYTES)?;

        let (srpm_filename, srpm_sha256) = if let Some(sp) = srpm_src {
            let srpm_leaf = sp
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| anyhow::anyhow!("Invalid SRPM filename"))?;
            validate_single_leaf_name(srpm_leaf, ".src.rpm")?;
            let (_cached_srpm, sha) =
                Self::copy_regular_0600_atomic(sp, &entry_dir, srpm_leaf, MAX_CACHED_RPM_BYTES)?;
            (Some(srpm_leaf.to_string()), Some(sha))
        } else {
            (None, None)
        };

        let manifest = CachedRpmManifest {
            pkgname: pkg.to_string(),
            fingerprint: norm_fp,
            rpm_filename: rpm_leaf.to_string(),
            rpm_sha256,
            spec_filename: spec_leaf,
            spec_sha256,
            srpm_filename,
            srpm_sha256,
            build_backend: build_backend.to_string(),
            clean_chroot,
            source_date_epoch,
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp_m = entry_dir.join(format!(".manifest.tmp.{}.{nanos}", std::process::id()));
        let final_m = entry_dir.join("manifest.json");
        let mut mf = OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .mode(0o600)
            .open(&tmp_m)?;
        let wr: Result<()> = (|| {
            let rc = unsafe { libc::fchmod(mf.as_raw_fd(), 0o600) };
            if rc != 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            mf.write_all(&manifest_bytes)?;
            mf.sync_all()?;
            Ok(())
        })();
        drop(mf);
        if let Err(e) = wr {
            let _ = fs::remove_file(&tmp_m);
            return Err(e);
        }
        if let Err(e) = fs::rename(&tmp_m, &final_m) {
            let _ = fs::remove_file(&tmp_m);
            return Err(e.into());
        }
        Ok(entry_dir)
    }

    /// Looks up a content-addressed cached RPM for `(pkgname, fingerprint, expected_spec_sha256)`.
    /// Returns `Ok(None)` on cache miss (including spec-generator change), `Err(...)` if the cache
    /// directory or files are tampered/symlinked/broad-mode.
    pub fn lookup_rpm(
        &self,
        pkgname: &str,
        fingerprint: &BuildFingerprint,
        expected_spec_sha256: &str,
    ) -> Result<Option<CachedRpmHit>> {
        let pkg = validate_pkg_name(pkgname).map_err(|e| anyhow::anyhow!(e))?;
        let mut norm_fp = fingerprint.clone();
        norm_fp.recompute_digest();
        let fp_hex = validate_sha256_hex(&norm_fp.fingerprint_sha256)?;
        validate_sha256_hex(expected_spec_sha256)?;

        if !Self::verify_existing_private_dir(&self.root_dir)? {
            return Ok(None);
        }
        let entry_dir = self.root_dir.join(fp_hex);
        if !Self::verify_existing_private_dir(&entry_dir)? {
            return Ok(None);
        }

        let manifest_path = entry_dir.join("manifest.json");
        let mut mf = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
            .open(&manifest_path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let meta = mf.metadata()?;
        if !meta.is_file()
            || meta.len() > MAX_CACHE_MANIFEST_BYTES
            || meta.uid() != current_euid()
            || (meta.mode() & 0o077) != 0
        {
            bail!(
                "Refusing invalid or broad-mode build cache manifest '{}'",
                manifest_path.display()
            );
        }
        let mut raw = String::new();
        Read::by_ref(&mut mf)
            .take(MAX_CACHE_MANIFEST_BYTES + 1)
            .read_to_string(&mut raw)?;
        if (raw.len() as u64) > MAX_CACHE_MANIFEST_BYTES {
            bail!("Build cache manifest exceeds {} bytes", MAX_CACHE_MANIFEST_BYTES);
        }
        let parsed: CachedRpmManifest = serde_json::from_str(&raw)
            .with_context(|| format!("BUILD_CACHE_CORRUPT: '{}'", manifest_path.display()))?;
        let mut check_fp = parsed.fingerprint.clone();
        check_fp.recompute_digest();
        if parsed.pkgname != pkg
            || check_fp.fingerprint_sha256 != fp_hex
            || parsed.fingerprint.fingerprint_sha256 != fp_hex
        {
            bail!("BUILD_CACHE_TAMPERED: manifest fingerprint mismatch for '{pkg}'");
        }
        if parsed.spec_sha256 != expected_spec_sha256 {
            return Ok(None);
        }

        validate_single_leaf_name(&parsed.rpm_filename, ".rpm")?;
        validate_single_leaf_name(&parsed.spec_filename, ".spec")?;
        let rpm_path = entry_dir.join(&parsed.rpm_filename);
        let spec_path = entry_dir.join(&parsed.spec_filename);
        Self::verify_cached_file(&rpm_path, &parsed.rpm_sha256, MAX_CACHED_RPM_BYTES)?;
        Self::verify_cached_file(&spec_path, expected_spec_sha256, MAX_CACHED_SPEC_BYTES)?;

        let srpm_path = match (&parsed.srpm_filename, &parsed.srpm_sha256) {
            (Some(name), Some(sha)) => {
                validate_single_leaf_name(name, ".src.rpm")?;
                let sp = entry_dir.join(name);
                Self::verify_cached_file(&sp, sha, MAX_CACHED_RPM_BYTES)?;
                Some(sp)
            }
            (None, None) => None,
            _ => bail!("BUILD_CACHE_CORRUPT: inconsistent SRPM fields in manifest"),
        };

        Ok(Some(CachedRpmHit {
            manifest: parsed,
            rpm_path,
            spec_path,
            srpm_path,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::OptimizationProfile;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use tempfile::TempDir;

    #[test]
    fn cgroup_v2_parser_and_desktop_safe_resource_budget_prevent_starvation() {
        assert_eq!(parse_cgroup_v2_cpu_max("max 100000"), None);
        assert_eq!(parse_cgroup_v2_cpu_max("200000 100000"), Some(2));
        assert_eq!(parse_cgroup_v2_cpu_max("50000 100000"), Some(1));
        assert_eq!(parse_cgroup_v2_cpu_max("0 100000"), None);

        // 8-core host with 16 GiB free -> leaves 1 core for SolarUI desktop (<=7 jobs)
        let b1 = BuildResourceBudget::compute(8, None, 16384, 1);
        assert_eq!(b1.parallel_jobs, 7);
        assert_eq!(b1.makeflags(), "-j7");
        assert!(b1.oci_memory_mb <= 6144);

        // Constrained cgroup quota (2 cores) caps parallelism even on 16-core host
        let b_cg = BuildResourceBudget::compute(16, Some(2), 16384, 1);
        assert_eq!(b_cg.parallel_jobs, 2);

        // Low RAM (2048 MiB free) caps jobs to 1 to prevent OOM desktop freeze
        let b_low = BuildResourceBudget::compute(8, None, 2048, 1);
        assert_eq!(b_low.parallel_jobs, 1);

        // Two concurrent builds split budget safely
        let b_conc = BuildResourceBudget::compute(8, None, 16384, 2);
        assert_eq!(b_conc.parallel_jobs, 3);

        // Nested systemd desktop slice `/proc/self/cgroup` traversal picks tightest ancestor cap
        let tmp = TempDir::new().unwrap();
        let cg_root = tmp.path().join("cgroup");
        let slice_dir = cg_root.join("user.slice/user-1000.slice/session-1.scope");
        fs::create_dir_all(&slice_dir).unwrap();
        fs::write(cg_root.join("user.slice/cpu.max"), "400000 100000\n").unwrap();
        fs::write(
            cg_root.join("user.slice/user-1000.slice/cpu.max"),
            "200000 100000\n",
        )
        .unwrap();
        fs::write(
            cg_root.join("user.slice/user-1000.slice/memory.max"),
            format!("{}\n", 3072u64 * 1024 * 1024),
        )
        .unwrap();
        fs::write(
            cg_root.join("user.slice/user-1000.slice/memory.current"),
            format!("{}\n", 1024u64 * 1024 * 1024),
        )
        .unwrap();
        let proc_cg = tmp.path().join("proc_self_cgroup");
        fs::write(&proc_cg, "0::/user.slice/user-1000.slice/session-1.scope\n").unwrap();
        let dirs = resolve_self_cgroup_v2_dirs(&proc_cg, &cg_root);
        assert_eq!(dirs.len(), 4);
        assert_eq!(detect_tightest_cgroup_v2_cpu_quota(&dirs), Some(2));
        assert_eq!(detect_tightest_cgroup_v2_avail_mem_mib(&dirs), Some(2048));
    }

    #[test]
    fn compiler_cache_status_and_private_dir_fail_closed_on_broad_mode_and_symlinks() {
        let tmp = TempDir::new().unwrap();
        let paths = PortadoraPaths::from_roots(
            tmp.path().join("portadora"),
            tmp.path().join("bin"),
            tmp.path().join("apps"),
        );

        let disabled = CompilerCacheStatus::detect(&paths, false);
        assert!(!disabled.enabled);
        assert!(disabled.ccache_dir.is_none());
        assert!(disabled.sccache_dir.is_none());

        let enabled = CompilerCacheStatus::detect(&paths, true);
        assert!(enabled.enabled);
        let cc_dir = PathBuf::from(enabled.ccache_dir.as_ref().unwrap());
        let sc_dir = PathBuf::from(enabled.sccache_dir.as_ref().unwrap());
        assert_eq!(fs::symlink_metadata(&cc_dir).unwrap().mode() & 0o777, 0o700);
        assert_eq!(fs::symlink_metadata(&sc_dir).unwrap().mode() & 0o777, 0o700);
        assert_eq!(
            CompilerCacheStatus::relevant_for_build_system(BuildSystem::Cargo),
            ("sccache", true)
        );
        assert_eq!(
            CompilerCacheStatus::relevant_for_build_system(BuildSystem::CMake),
            ("ccache", true)
        );
        assert_eq!(
            CompilerCacheStatus::relevant_for_build_system(BuildSystem::PrebuiltBinary),
            ("none", false)
        );

        // Pre-existing broad-mode (0755) cache dir MUST fail closed (never silently chmod!)
        let broad = tmp.path().join("broad-cache");
        fs::create_dir(&broad).unwrap();
        fs::set_permissions(&broad, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(ensure_private_cache_dir(&broad).is_err());

        // Symlink ancestor MUST fail closed!
        let real_anc = tmp.path().join("real-anc");
        fs::create_dir(&real_anc).unwrap();
        fs::set_permissions(&real_anc, fs::Permissions::from_mode(0o700)).unwrap();
        let sym_anc = tmp.path().join("sym-anc");
        symlink(&real_anc, &sym_anc).unwrap();
        assert!(ensure_private_cache_dir(&sym_anc.join("child")).is_err());
    }

    #[test]
    fn content_addressed_build_cache_hits_invalidates_and_blocks_tampering_and_symlinks() {
        let tmp = TempDir::new().unwrap();
        let cache = BuildArtifactCache::new(tmp.path().join("artifacts"));

        let src_dir = tmp.path().join("src");
        fs::create_dir_all(&src_dir).unwrap();
        let rpm_src = src_dir.join("portadora-demo-1.0.0-1.fc45.x86_64.rpm");
        let spec_src = src_dir.join("portadora-demo.spec");
        fs::write(&rpm_src, b"FAKE_RPM_BYTES_V1").unwrap();
        fs::write(&spec_src, b"Name: portadora-demo\n").unwrap();
        let spec_sha = solar_common::sha256::sha256_bytes(b"Name: portadora-demo\n");
        let other_spec_sha = solar_common::sha256::sha256_bytes(b"Name: portadora-demo-v2\n");

        let mut fp = BuildFingerprint {
            source_commit: Some("aaaa1111".into()),
            pkgbuild_sha256: "b".repeat(64),
            srcinfo_sha256: "c".repeat(64),
            install_hooks_sha256: String::new(),
            compiler_version: Some("rpmbuild 6.1.0".into()),
            target_arch: "x86_64".into(),
            optimization_profile: OptimizationProfile::Generic,
            ..Default::default()
        };
        fp.recompute_digest();

        // 1. Initial miss
        assert!(cache.lookup_rpm("demo", &fp, &spec_sha).unwrap().is_none());

        // 2. Store & hit
        let entry_dir = cache
            .store_rpm("demo", &fp, &rpm_src, &spec_src, None, "rpmbuild", false, 1767225600)
            .unwrap();
        assert_eq!(fs::symlink_metadata(&entry_dir).unwrap().mode() & 0o777, 0o700);
        let hit = cache
            .lookup_rpm("demo", &fp, &spec_sha)
            .unwrap()
            .expect("expected cache hit");
        assert_eq!(hit.manifest.rpm_filename, "portadora-demo-1.0.0-1.fc45.x86_64.rpm");
        assert_eq!(fs::symlink_metadata(&hit.rpm_path).unwrap().mode() & 0o777, 0o600);

        // 2b. Changed generated spec digest -> immediate cache miss (never returns stale spec!)
        assert!(cache.lookup_rpm("demo", &fp, &other_spec_sha).unwrap().is_none());

        // 3. Changing ANY fingerprint input (e.g. build_flags or compiler_version) -> instant cache miss!
        let mut fp2 = fp.clone();
        fp2.build_flags.push("clean_chroot=true".into());
        fp2.recompute_digest();
        assert_ne!(fp.fingerprint_sha256, fp2.fingerprint_sha256);
        assert!(cache.lookup_rpm("demo", &fp2, &spec_sha).unwrap().is_none());

        // 4. Tampering with cached RPM bytes MUST fail closed with BUILD_CACHE_TAMPERED!
        fs::write(&hit.rpm_path, b"EVIL_TAMPERED_RPM").unwrap();
        fs::set_permissions(&hit.rpm_path, fs::Permissions::from_mode(0o600)).unwrap();
        let err = cache.lookup_rpm("demo", &fp, &spec_sha).unwrap_err();
        assert!(err.to_string().contains("BUILD_CACHE_TAMPERED"), "err={err}");

        // 5. Broad-mode (0644) cached RPM MUST be rejected!
        fs::write(&hit.rpm_path, b"FAKE_RPM_BYTES_V1").unwrap();
        fs::set_permissions(&hit.rpm_path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(cache.lookup_rpm("demo", &fp, &spec_sha).is_err());

        // 6. Symlinked artifact cache root MUST be rejected!
        let ext = tmp.path().join("ext_cache");
        fs::create_dir_all(&ext).unwrap();
        fs::set_permissions(&ext, fs::Permissions::from_mode(0o700)).unwrap();
        let sym_cache_root = tmp.path().join("sym_artifacts");
        symlink(&ext, &sym_cache_root).unwrap();
        let sym_cache = BuildArtifactCache::new(sym_cache_root);
        assert!(sym_cache.lookup_rpm("demo", &fp, &spec_sha).is_err());
    }
}
