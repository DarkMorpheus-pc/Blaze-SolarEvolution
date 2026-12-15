//! Pure-Rust streaming USTAR/PAX tar & GNU `ar` (`.deb`) safe extractor for Portadora.
//!
//! Security guarantees:
//! - Fixed 64 KiB streaming I/O buffer (ZERO full-archive RAM buffering).
//! - Multi-dimensional archive bomb limits (`ArchiveLimits`):
//!   - Absolute uncompressed byte cap (`16 MiB` AUR snapshots, `1 GiB` verified payloads)
//!   - Single-file byte cap (`8 MiB` snapshots, `512 MiB` verified payloads)
//!   - Entry count cap (`512` snapshots, `16,384` verified payloads)
//!   - Extended metadata byte cap (`256 KiB` snapshots, `2 MiB` verified payloads for PAX/GNU headers)
//!   - Compression ratio guard (`64:1` above floor)
//!   - `statvfs` destination free-space pre-check + bounded real written-byte counter
//!   - Operation-specific wall-clock deadlines (`poll`-backed so stalled streams abort cleanly)
//! - TOCTOU-proof `dirfd` (`openat` / `mkdirat` / `fstatat` / `unlinkat` with `O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC`)
//!   ensuring zero traversal through pre-existing or concurrently swapped symlinks.
//! - Unconditionally strips SUID/SGID/sticky/group-other write bits (`0o644` or `0o755`).
//! - Unconditionally rejects absolute paths, `..` traversal, NUL bytes, hardlinks (`'1'`),
//!   char/block devices (`'3'`, `'4'`), and FIFOs (`'6'`).
//! - AUR snapshots reject ALL symlinks (`'2'`); verified binary payloads permit ONLY strictly
//!   archive-root-confined relative symlinks created in Phase 2 AFTER all files/directories exist.

use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::ffi::{CString, OsStr};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::io::{AsRawFd, FromRawFd, RawFd};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_SNAPSHOT_ENTRIES: usize = 512;
pub const STREAM_BUF_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveLimits {
    pub max_total_uncompressed_bytes: u64,
    pub max_single_file_bytes: u64,
    pub max_entries: usize,
    pub max_metadata_bytes: u64,
    pub max_compression_ratio: u64,
    pub ratio_floor_bytes: u64,
    pub min_free_disk_bytes: u64,
    pub deadline_secs: u64,
    pub allow_safe_internal_symlinks: bool,
    pub preserve_exec_bit: bool,
}

impl ArchiveLimits {
    /// Strict limits for untrusted AUR metadata snapshots (`PKGBUILD` + `.SRCINFO`).
    pub const fn aur_snapshot() -> Self {
        Self {
            max_total_uncompressed_bytes: 16 * 1024 * 1024,
            max_single_file_bytes: 8 * 1024 * 1024,
            max_entries: 512,
            max_metadata_bytes: 256 * 1024,
            max_compression_ratio: 64,
            ratio_floor_bytes: 2 * 1024 * 1024,
            min_free_disk_bytes: 32 * 1024 * 1024,
            deadline_secs: 30,
            allow_safe_internal_symlinks: false,
            preserve_exec_bit: false,
        }
    }

    /// Streaming limits for checksum-verified upstream binary packages (`.tar.{gz,xz,zst}`, `.deb`).
    pub const fn verified_payload() -> Self {
        Self {
            max_total_uncompressed_bytes: 1024 * 1024 * 1024, // 1 GiB
            max_single_file_bytes: 512 * 1024 * 1024,         // 512 MiB
            max_entries: 16_384,
            max_metadata_bytes: 2 * 1024 * 1024,              // 2 MiB
            max_compression_ratio: 64,
            ratio_floor_bytes: 16 * 1024 * 1024,              // 16 MiB
            min_free_disk_bytes: 256 * 1024 * 1024,           // 256 MiB reserve
            deadline_secs: 300,                               // 5 min for HDD/QEMU Electron archives
            allow_safe_internal_symlinks: true,
            preserve_exec_bit: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractionReport {
    pub files_extracted: Vec<PathBuf>,
    pub symlinks_created: usize,
    pub dirs_created: usize,
    pub total_stream_bytes: u64,
    pub total_written_bytes: u64,
    pub entries_processed: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafeTarEntry {
    pub rel_path: PathBuf,
    pub is_dir: bool,
    pub contents: Vec<u8>,
}

/// Linux `openat2(2)` `struct open_how` layout for kernel-enforced confined path resolution.
#[repr(C)]
struct OpenHow {
    flags: u64,
    mode: u64,
    resolve: u64,
}

const RESOLVE_NO_MAGICLINKS: u64 = 0x02;
const RESOLVE_NO_SYMLINKS: u64 = 0x04;
const RESOLVE_BENEATH: u64 = 0x08;
const RESOLVE_CONFINED: u64 = RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_SYMLINKS;

/// Opens a single child path strictly beneath `dirfd` using Linux `openat2(2)` with
/// `RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_SYMLINKS` (falling back to
/// `openat(..., O_NOFOLLOW)` only if the kernel/sandbox returns `ENOSYS`).
fn openat2_confined(dirfd: RawFd, c_seg: &CString, flags: libc::c_int, mode: u32) -> RawFd {
    let how = OpenHow {
        flags: (flags | libc::O_NOFOLLOW | libc::O_CLOEXEC) as u32 as u64,
        mode: if (flags & libc::O_CREAT) != 0 {
            mode as u64
        } else {
            0
        },
        resolve: RESOLVE_CONFINED,
    };
    // SAFETY: `c_seg` is NUL-terminated and `OpenHow` matches the kernel ABI (`sizeof == 24`).
    let fd = unsafe {
        libc::syscall(
            libc::SYS_openat2,
            dirfd as libc::c_long,
            c_seg.as_ptr(),
            &how as *const OpenHow,
            std::mem::size_of::<OpenHow>(),
        ) as RawFd
    };
    if fd < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ENOSYS) {
        return unsafe {
            libc::openat(
                dirfd,
                c_seg.as_ptr(),
                flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                mode as libc::c_uint,
            )
        };
    }
    fd
}

/// RAII wrapper around a directory file descriptor opened with `O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC`.
struct DirFd {
    fd: RawFd,
}

impl DirFd {
    fn open_root(path: &Path) -> Result<Self> {
        let c_path = CString::new(path.as_os_str().as_bytes())
            .context("Destination directory path contains interior NUL")?;
        // SAFETY: `c_path` is NUL-terminated; flags prevent symlink following and FD leaks across exec.
        let fd = unsafe {
            libc::open(
                c_path.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error())
                .with_context(|| format!("failed to open confined root dir {}", path.display()));
        }
        Ok(Self { fd })
    }

    fn open_subdir(&self, seg: &OsStr) -> Result<Self> {
        let c_seg = CString::new(seg.as_bytes()).context("Path segment contains interior NUL")?;
        // SAFETY: `self.fd` is a valid open directory FD and `c_seg` is a single non-NUL segment.
        let mk = unsafe { libc::mkdirat(self.fd, c_seg.as_ptr(), 0o755) };
        if mk < 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() != Some(libc::EEXIST) {
                return Err(err).with_context(|| {
                    format!("mkdirat failed for segment '{}'", seg.to_string_lossy())
                });
            }
        }
        // Kernel-enforced `openat2(RESOLVE_BENEATH|RESOLVE_NO_MAGICLINKS|RESOLVE_NO_SYMLINKS)` atomically rejects escapes/symlinks.
        let child = openat2_confined(
            self.fd,
            &c_seg,
            libc::O_RDONLY | libc::O_DIRECTORY,
            0,
        );
        if child < 0 {
            let err = io::Error::last_os_error();
            if matches!(
                err.raw_os_error(),
                Some(libc::ELOOP) | Some(libc::ENOTDIR) | Some(libc::EXDEV)
            ) {
                bail!(
                    "Refusing to traverse symlink or non-directory component '{}' during extraction (openat2 TOCTOU guard)",
                    seg.to_string_lossy()
                );
            }
            return Err(err).with_context(|| {
                format!("openat2 failed for directory segment '{}'", seg.to_string_lossy())
            });
        }
        Ok(Self { fd: child })
    }

    fn create_regular_file(&self, name: &OsStr, mode: u32) -> Result<File> {
        let c_name = CString::new(name.as_bytes()).context("Filename contains interior NUL")?;
        // Check pre-existing entry atomically via `fstatat(..., AT_SYMLINK_NOFOLLOW)`
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        let rc = unsafe {
            libc::fstatat(
                self.fd,
                c_name.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if rc == 0 {
            let ftype = st.st_mode & libc::S_IFMT;
            if ftype == libc::S_IFLNK {
                bail!(
                    "Refusing to overwrite pre-existing symlink '{}' during extraction",
                    name.to_string_lossy()
                );
            }
            if ftype != libc::S_IFREG {
                bail!(
                    "Refusing to overwrite non-regular path '{}' during extraction",
                    name.to_string_lossy()
                );
            }
            let ul = unsafe { libc::unlinkat(self.fd, c_name.as_ptr(), 0) };
            if ul < 0 {
                return Err(io::Error::last_os_error()).with_context(|| {
                    format!("unlinkat failed for existing file '{}'", name.to_string_lossy())
                });
            }
        }

        // Strict permission sanitization: strip SUID/SGID/sticky and group/other write unconditionally
        let safe_mode = if mode & 0o100 != 0 { 0o755 } else { 0o644 };
        // Kernel-enforced `openat2(O_CREAT|O_EXCL|RESOLVE_BENEATH|RESOLVE_NO_SYMLINKS)` guarantees brand-new confined file.
        let fd = openat2_confined(
            self.fd,
            &c_name,
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
            safe_mode,
        );
        if fd < 0 {
            return Err(io::Error::last_os_error()).with_context(|| {
                format!(
                    "openat2(O_CREAT|O_EXCL|RESOLVE_BENEATH|RESOLVE_NO_SYMLINKS) failed for '{}'",
                    name.to_string_lossy()
                )
            });
        }
        // Explicitly apply sanitized permissions regardless of umask
        let _ = unsafe { libc::fchmod(fd, safe_mode as libc::mode_t) };
        // SAFETY: `fd` was just opened exclusively by us and is now owned by `File`.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    fn create_confined_symlink(&self, name: &OsStr, target: &str) -> Result<()> {
        let c_name = CString::new(name.as_bytes()).context("Symlink name contains interior NUL")?;
        let c_target = CString::new(target.as_bytes()).context("Symlink target contains NUL")?;
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        let rc = unsafe {
            libc::fstatat(
                self.fd,
                c_name.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if rc == 0 {
            let ftype = st.st_mode & libc::S_IFMT;
            if ftype == libc::S_IFLNK {
                let _ = unsafe { libc::unlinkat(self.fd, c_name.as_ptr(), 0) };
            } else {
                bail!(
                    "Refusing symlink collision with existing non-symlink '{}'",
                    name.to_string_lossy()
                );
            }
        }
        let s_rc = unsafe { libc::symlinkat(c_target.as_ptr(), self.fd, c_name.as_ptr()) };
        if s_rc < 0 {
            return Err(io::Error::last_os_error()).with_context(|| {
                format!(
                    "symlinkat failed for '{}' -> '{}'",
                    name.to_string_lossy(),
                    target
                )
            });
        }
        Ok(())
    }
}

impl Drop for DirFd {
    fn drop(&mut self) {
        if self.fd >= 0 {
            unsafe {
                libc::close(self.fd);
            }
        }
    }
}

fn ensure_confined_dir_fd(root_fd: &DirFd, rel_dir: &Path) -> Result<DirFd> {
    let mut iter = rel_dir.components();
    let Some(first) = iter.next() else {
        // Dup root_fd cleanly so caller owns an independent DirFd
        let dup_fd = unsafe { libc::fcntl(root_fd.fd, libc::F_DUPFD_CLOEXEC, 0) };
        if dup_fd < 0 {
            return Err(io::Error::last_os_error()).context("fcntl(F_DUPFD_CLOEXEC) failed");
        }
        return Ok(DirFd { fd: dup_fd });
    };
    let Component::Normal(first_seg) = first else {
        bail!("Invalid component in confined directory path: {}", rel_dir.display());
    };
    let mut cur = root_fd.open_subdir(first_seg)?;
    for comp in iter {
        let Component::Normal(seg) = comp else {
            bail!("Invalid component in confined directory path: {}", rel_dir.display());
        };
        cur = cur.open_subdir(seg)?;
    }
    Ok(cur)
}

/// Checks free disk space on `dest_dir` via POSIX `statvfs` before streaming extraction starts.
pub fn check_available_disk_space(dest_dir: &Path, min_required_bytes: u64) -> Result<u64> {
    if min_required_bytes == 0 {
        return Ok(u64::MAX);
    }
    let c_path = CString::new(dest_dir.as_os_str().as_bytes())
        .context("Destination path contains interior NUL")?;
    let mut vfs: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut vfs) };
    if rc != 0 {
        return Err(io::Error::last_os_error())
            .with_context(|| format!("statvfs failed for {}", dest_dir.display()));
    }
    let block_size = if vfs.f_frsize > 0 {
        vfs.f_frsize as u64
    } else {
        vfs.f_bsize as u64
    };
    let avail = (vfs.f_bavail as u64).saturating_mul(block_size);
    if avail < min_required_bytes {
        bail!(
            "Insufficient free disk space on {}: {} MiB available, require at least {} MiB reserve",
            dest_dir.display(),
            avail / (1024 * 1024),
            min_required_bytes / (1024 * 1024)
        );
    }
    Ok(avail)
}

/// Runs a decompressor tool (`/usr/bin/gzip`, `/usr/bin/xz`, `/usr/bin/zstd`) with a hard Rust output cap.
/// Kept for small bounded AUR metadata snapshots (`MAX_SNAPSHOT_BYTES = 16 MiB`).
pub fn decompress_bounded(
    tool: &str,
    args: &[&str],
    compressed_bytes: &[u8],
    max_uncompressed: usize,
) -> Result<Vec<u8>> {
    let mut child = Command::new(tool)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("failed to spawn {tool}"))?;

    let mut stdin = child.stdin.take().context("missing decompressor stdin")?;
    let input = compressed_bytes.to_vec();
    let writer = std::thread::spawn(move || -> io::Result<()> {
        stdin.write_all(&input)?;
        Ok(())
    });

    let mut stdout = child.stdout.take().context("missing decompressor stdout")?;
    let mut out = Vec::new();
    let mut buf = [0u8; 32768];
    let ratio_floor = 2 * 1024 * 1024usize;
    let max_ratio = 64usize;
    let compressed_len = compressed_bytes.len().max(1);
    loop {
        let n = Read::read(&mut stdout, &mut buf)?;
        if n == 0 {
            break;
        }
        let next_len = out.len().saturating_add(n);
        if next_len > max_uncompressed {
            let _ = child.kill();
            let _ = child.wait();
            let _ = writer.join();
            bail!(
                "Decompressed archive exceeded safety cap of {} bytes (possible decompression bomb)",
                max_uncompressed
            );
        }
        if next_len > ratio_floor && next_len > compressed_len.saturating_mul(max_ratio) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = writer.join();
            bail!(
                "Decompressed archive exceeded {}:1 compression ratio cap ({} -> {} bytes)",
                max_ratio,
                compressed_len,
                next_len
            );
        }
        out.extend_from_slice(&buf[..n]);
    }

    let _ = writer.join();
    let status = child.wait()?;
    if !status.success() {
        bail!("{tool} decompression failed with status {status}");
    }
    Ok(out)
}

/// Decompresses a `.tar.gz` byte buffer using `/usr/bin/gzip -dc` with a hard Rust output cap.
pub fn gunzip_bounded(gz_bytes: &[u8], max_uncompressed: usize) -> Result<Vec<u8>> {
    decompress_bounded("/usr/bin/gzip", &["-dc"], gz_bytes, max_uncompressed)
}

pub fn unxz_bounded(xz_bytes: &[u8], max_uncompressed: usize) -> Result<Vec<u8>> {
    decompress_bounded("/usr/bin/xz", &["-dc"], xz_bytes, max_uncompressed)
}

pub fn unzstd_bounded(zst_bytes: &[u8], max_uncompressed: usize) -> Result<Vec<u8>> {
    decompress_bounded("/usr/bin/zstd", &["-dc"], zst_bytes, max_uncompressed)
}

/// Parses either standard USTAR octal numeric fields or GNU base-256 big-endian non-negative size fields.
fn parse_tar_numeric_field(field: &[u8]) -> Result<u64> {
    if let Some(&first) = field.first() {
        if first & 0x80 != 0 {
            // GNU base-256: bit 7 set means binary big-endian; bit 6 set would mean negative (reject!)
            if first & 0x40 != 0 {
                bail!("Rejected negative GNU base-256 numeric tar field");
            }
            let mut val: u64 = (first & 0x7f) as u64;
            for &b in &field[1..] {
                val = val
                    .checked_mul(256)
                    .ok_or_else(|| anyhow::anyhow!("GNU base-256 numeric tar field overflow"))?
                    | (b as u64);
            }
            return Ok(val);
        }
    }
    let s = std::str::from_utf8(field)
        .context("Non-UTF-8 numeric field in tar header")?
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if s.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(s, 8).with_context(|| format!("Invalid octal tar field '{s}'"))
}

fn parse_cstr_field(field: &[u8]) -> Result<String> {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    let s = std::str::from_utf8(&field[..end]).context("Non-UTF-8 filename in tar header")?;
    Ok(s.to_string())
}

fn verify_header_checksum(hdr: &[u8; 512]) -> Result<()> {
    let expected = parse_tar_numeric_field(&hdr[148..156])?;
    let mut unsigned_sum: u64 = 0;
    let mut signed_sum: i64 = 0;
    for (idx, &b) in hdr.iter().enumerate() {
        let val = if (148..156).contains(&idx) { b' ' } else { b };
        unsigned_sum += val as u64;
        signed_sum += (val as i8) as i64;
    }
    if expected != unsigned_sum && expected as i64 != signed_sum {
        bail!("Corrupt tar header checksum (expected {expected}, got {unsigned_sum})");
    }
    Ok(())
}

fn parse_pax_records(data: &[u8]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut idx = 0usize;
    while idx < data.len() {
        let Some(sp_rel) = data[idx..].iter().position(|&b| b == b' ') else {
            break;
        };
        let len_str = match std::str::from_utf8(&data[idx..idx + sp_rel]) {
            Ok(s) => s,
            Err(_) => break,
        };
        let Ok(rec_len) = len_str.parse::<usize>() else {
            break;
        };
        let Some(end) = idx.checked_add(rec_len) else {
            break;
        };
        let Some(body_start) = idx.checked_add(sp_rel).and_then(|v| v.checked_add(1)) else {
            break;
        };
        if rec_len == 0 || end > data.len() || body_start > end {
            break;
        }
        let body = &data[body_start..end];
        if let Ok(line) = std::str::from_utf8(body) {
            let trimmed = line.trim_end_matches('\n');
            if let Some((k, v)) = trimmed.split_once('=') {
                map.insert(k.to_string(), v.to_string());
            }
        }
        idx = end;
    }
    map
}

fn is_root_dot_dir_entry(raw: &str) -> bool {
    let trimmed = raw.trim_end_matches('/');
    trimmed == "."
}

pub fn sanitize_tar_rel_path(raw: &str) -> Result<PathBuf> {
    if raw.is_empty() || raw.contains('\0') {
        bail!("Empty or NUL-containing tar entry path");
    }
    if raw.starts_with('/') || raw.starts_with('\\') {
        bail!("Rejected absolute tar entry path: '{raw}'");
    }
    let mut clean = PathBuf::new();
    for comp in Path::new(raw).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.is_empty() || s.contains('\0') || s.contains('\\') {
                    bail!("Unsafe path component in tar entry: '{raw}'");
                }
                clean.push(seg);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("Rejected path traversal in tar entry: '{raw}'");
            }
        }
    }
    if clean.as_os_str().is_empty() {
        bail!("Tar entry normalized to empty path: '{raw}'");
    }
    Ok(clean)
}

/// Verifies that a relative symlink `target` placed at `link_rel_path` stays strictly inside the archive root.
/// Also forbids `..` after any normal path segment so chained directory-symlink traversals cannot hide escapes.
pub fn validate_confined_symlink_target(link_rel_path: &Path, target: &str) -> Result<()> {
    if target.is_empty() || target.contains('\0') {
        bail!("Rejected empty or NUL-containing symlink target");
    }
    if target.starts_with('/') || target.starts_with('\\') {
        bail!("Rejected absolute symlink target '{target}' in archive");
    }
    let mut depth: Vec<String> = Vec::new();
    if let Some(parent) = link_rel_path.parent() {
        for comp in parent.components() {
            if let Component::Normal(seg) = comp {
                depth.push(seg.to_string_lossy().to_string());
            }
        }
    }
    let mut seen_normal = false;
    for comp in Path::new(target).components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.contains('\\') || s.contains('\0') {
                    bail!("Rejected unsafe symlink target component '{target}'");
                }
                seen_normal = true;
                depth.push(s.to_string());
            }
            Component::ParentDir => {
                if seen_normal {
                    bail!(
                        "Rejected non-canonical symlink target '{}' -> '{}' ('..' after normal segment)",
                        link_rel_path.display(),
                        target
                    );
                }
                if depth.pop().is_none() {
                    bail!(
                        "Rejected escaping symlink '{}' -> '{}' (escapes archive root)",
                        link_rel_path.display(),
                        target
                    );
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                bail!("Rejected absolute/prefixed symlink target '{target}'");
            }
        }
    }
    Ok(())
}

/// Real on-disk symlink-chain confinement verifier run after Phase 2 materialization.
/// Follows every intermediate and terminal symlink step-by-step (up to `max_hops`) without
/// requiring the final target to exist, catching chained symlink escapes and symlink loops.
fn verify_symlink_chain_confined(
    canonical_dest: &Path,
    start_rel: &Path,
    max_hops: usize,
) -> Result<()> {
    let mut cur_parts: Vec<std::ffi::OsString> = Vec::new();
    let mut pending: std::collections::VecDeque<std::ffi::OsString> = start_rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(seg) => Some(seg.to_os_string()),
            _ => None,
        })
        .collect();
    let mut hops = 0usize;

    while let Some(seg) = pending.pop_front() {
        if seg == "." {
            continue;
        }
        if seg == ".." {
            if cur_parts.pop().is_none() {
                bail!(
                    "Symlink chain starting at '{}' escaped archive root",
                    start_rel.display()
                );
            }
            continue;
        }
        cur_parts.push(seg);
        let mut cur_path = canonical_dest.to_path_buf();
        for p in &cur_parts {
            cur_path.push(p);
        }
        if let Ok(meta) = fs::symlink_metadata(&cur_path) {
            if meta.file_type().is_symlink() {
                hops += 1;
                if hops > max_hops {
                    bail!(
                        "Symlink chain starting at '{}' exceeded max resolution hops ({max_hops})",
                        start_rel.display()
                    );
                }
                let link_target = fs::read_link(&cur_path)?;
                if link_target.is_absolute() {
                    bail!(
                        "Symlink '{}' resolved to absolute target '{}'",
                        cur_path.display(),
                        link_target.display()
                    );
                }
                // Pop the symlink filename itself so target resolves relative to its parent directory
                cur_parts.pop();
                let mut target_segs: Vec<std::ffi::OsString> = Vec::new();
                for comp in link_target.components() {
                    match comp {
                        Component::Normal(s) => target_segs.push(s.to_os_string()),
                        Component::ParentDir => target_segs.push(std::ffi::OsString::from("..")),
                        Component::CurDir => {}
                        Component::RootDir | Component::Prefix(_) => {
                            bail!(
                                "Symlink '{}' resolved to absolute/prefixed target",
                                cur_path.display()
                            );
                        }
                    }
                }
                for seg_t in target_segs.into_iter().rev() {
                    pending.push_front(seg_t);
                }
            }
        }
    }
    Ok(())
}

/// Poll-backed reader wrapper that guarantees wall-clock deadline enforcement even if a child pipe stalls.
struct DeadlineFdReader<R: Read + AsRawFd> {
    inner: R,
    deadline: Instant,
}

impl<R: Read + AsRawFd> DeadlineFdReader<R> {
    fn new(inner: R, deadline_secs: u64) -> Self {
        Self {
            inner,
            deadline: Instant::now() + Duration::from_secs(deadline_secs.max(1)),
        }
    }
}

impl<R: Read + AsRawFd> Read for DeadlineFdReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let now = Instant::now();
            if now >= self.deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Archive extraction exceeded stage deadline",
                ));
            }
            let rem_ms = self
                .deadline
                .saturating_duration_since(now)
                .as_millis()
                .min(500) as i32;
            let mut pfd = libc::pollfd {
                fd: self.inner.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let rc = unsafe { libc::poll(&mut pfd, 1, rem_ms.max(1)) };
            if rc < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err);
            }
            if rc == 0 {
                continue;
            }
            return self.inner.read(buf);
        }
    }
}

/// Bounded streaming wrapper tracking uncompressed bytes read, compression ratio, and stage deadline.
struct BoundedTarReader<R: Read> {
    inner: R,
    limits: ArchiveLimits,
    compressed_size: u64,
    total_read: u64,
    deadline: Instant,
}

impl<R: Read> BoundedTarReader<R> {
    fn new(inner: R, limits: ArchiveLimits, compressed_size: u64) -> Self {
        Self {
            inner,
            limits,
            compressed_size,
            total_read: 0,
            deadline: Instant::now() + Duration::from_secs(limits.deadline_secs.max(1)),
        }
    }

    fn check_limits(&self) -> Result<()> {
        if Instant::now() >= self.deadline {
            bail!(
                "Archive extraction exceeded deadline of {} seconds",
                self.limits.deadline_secs
            );
        }
        if self.total_read > self.limits.max_total_uncompressed_bytes {
            bail!(
                "Archive stream exceeded uncompressed byte cap ({} > {} bytes)",
                self.total_read,
                self.limits.max_total_uncompressed_bytes
            );
        }
        if self.compressed_size > 0
            && self.total_read > self.limits.ratio_floor_bytes
            && self.total_read
                > self
                    .compressed_size
                    .saturating_mul(self.limits.max_compression_ratio)
        {
            bail!(
                "Archive exceeded {}:1 compression ratio cap (compressed={} bytes, expanded={} bytes)",
                self.limits.max_compression_ratio,
                self.compressed_size,
                self.total_read
            );
        }
        Ok(())
    }

    fn read_exact_or_eof(&mut self, buf: &mut [u8]) -> Result<bool> {
        let mut filled = 0usize;
        while filled < buf.len() {
            self.check_limits()?;
            let n = self.inner.read(&mut buf[filled..])?;
            if n == 0 {
                if filled == 0 {
                    return Ok(false);
                }
                bail!("Truncated tar stream (expected {} bytes, got {})", buf.len(), filled);
            }
            self.total_read = self.total_read.saturating_add(n as u64);
            filled += n;
            self.check_limits()?;
        }
        Ok(true)
    }

    fn read_exact_checked(&mut self, buf: &mut [u8]) -> Result<()> {
        if !self.read_exact_or_eof(buf)? {
            bail!("Unexpected EOF in tar stream (expected {} bytes)", buf.len());
        }
        Ok(())
    }

    fn discard_exact(&mut self, mut count: u64, scratch: &mut [u8]) -> Result<()> {
        while count > 0 {
            let chunk = (count as usize).min(scratch.len());
            self.read_exact_checked(&mut scratch[..chunk])?;
            count -= chunk as u64;
        }
        Ok(())
    }

    /// Drains trailing tar EOF zero-padding through the same byte/ratio/deadline caps so
    /// external decompressors (`gzip`/`xz`/`zstd`) verify their stream CRC footer and exit 0
    /// instead of hitting `EPIPE` / `SIGPIPE`.
    fn drain_to_eof(&mut self, scratch: &mut [u8]) -> Result<()> {
        loop {
            self.check_limits()?;
            let n = self.inner.read(scratch)?;
            if n == 0 {
                return Ok(());
            }
            self.total_read = self.total_read.saturating_add(n as u64);
            self.check_limits()?;
        }
    }
}

/// Streams a tar archive directly to `dest_dir` using a fixed 64 KiB buffer and TOCTOU-proof `dirfd` ops.
pub fn extract_tar_stream_to_dir<R: Read>(
    reader: R,
    dest_dir: &Path,
    limits: ArchiveLimits,
    compressed_size: u64,
) -> Result<ExtractionReport> {
    fs::create_dir_all(dest_dir)?;
    let canonical_dest = fs::canonicalize(dest_dir)?;
    check_available_disk_space(&canonical_dest, limits.min_free_disk_bytes)?;
    let root_fd = DirFd::open_root(&canonical_dest)?;

    let mut stream = BoundedTarReader::new(reader, limits, compressed_size);
    let mut scratch = vec![0u8; STREAM_BUF_BYTES];

    let mut files_extracted = Vec::new();
    let mut deferred_symlinks: Vec<(PathBuf, String)> = Vec::new();
    let mut dirs_created: usize = 0;
    let mut entries_processed: usize = 0;
    let mut total_written_bytes: u64 = 0;
    let mut total_metadata_bytes: u64 = 0;

    let mut next_pax_path: Option<String> = None;
    let mut next_pax_linkpath: Option<String> = None;
    let mut next_pax_size: Option<u64> = None;
    let mut next_gnu_longname: Option<String> = None;
    let mut next_gnu_longlink: Option<String> = None;

    let mut hdr = [0u8; 512];
    while stream.read_exact_or_eof(&mut hdr)? {
        if hdr.iter().all(|&b| b == 0) {
            stream.drain_to_eof(&mut scratch)?;
            break;
        }
        verify_header_checksum(&hdr)?;

        let hdr_mode = parse_tar_numeric_field(&hdr[100..108])? as u32;
        let hdr_size = parse_tar_numeric_field(&hdr[124..136])?;
        let typeflag = hdr[156];
        let is_meta = matches!(typeflag, b'x' | b'g' | b'L' | b'K');
        let size = if is_meta {
            hdr_size
        } else {
            next_pax_size.take().unwrap_or(hdr_size)
        };

        if is_meta {
            total_metadata_bytes = total_metadata_bytes.saturating_add(size);
            if total_metadata_bytes > limits.max_metadata_bytes {
                bail!(
                    "Archive metadata exceeded safety cap ({} > {} bytes)",
                    total_metadata_bytes,
                    limits.max_metadata_bytes
                );
            }
            let mut meta_buf = vec![0u8; usize::try_from(size).context("metadata size overflow")?];
            stream.read_exact_checked(&mut meta_buf)?;
            let pad = (512 - (size % 512)) % 512;
            stream.discard_exact(pad, &mut scratch)?;

            match typeflag {
                b'x' => {
                    let pax = parse_pax_records(&meta_buf);
                    if let Some(p) = pax.get("path") {
                        next_pax_path = Some(p.clone());
                    }
                    if let Some(lp) = pax.get("linkpath") {
                        next_pax_linkpath = Some(lp.clone());
                    }
                    if let Some(sz_str) = pax.get("size") {
                        let parsed_sz = sz_str
                            .parse::<u64>()
                            .with_context(|| format!("Invalid PAX size override '{sz_str}'"))?;
                        if parsed_sz > limits.max_single_file_bytes
                            || parsed_sz > limits.max_total_uncompressed_bytes
                        {
                            bail!(
                                "PAX size override ({parsed_sz}) exceeds single-file/archive safety cap"
                            );
                        }
                        next_pax_size = Some(parsed_sz);
                    }
                }
                b'g' => {}
                b'L' => {
                    next_gnu_longname = Some(parse_cstr_field(&meta_buf)?);
                }
                b'K' => {
                    next_gnu_longlink = Some(parse_cstr_field(&meta_buf)?);
                }
                _ => {}
            }
            continue;
        }

        if size > limits.max_single_file_bytes {
            bail!(
                "Archive entry size ({size} bytes) exceeds single-file cap ({} bytes)",
                limits.max_single_file_bytes
            );
        }
        if size > limits.max_total_uncompressed_bytes {
            bail!(
                "Archive entry size ({size} bytes) exceeds total uncompressed cap ({} bytes)",
                limits.max_total_uncompressed_bytes
            );
        }

        match typeflag {
            b'0' | 0 | b'5' => {
                entries_processed += 1;
                if entries_processed > limits.max_entries {
                    bail!(
                        "Archive exceeded max entry count cap ({})",
                        limits.max_entries
                    );
                }
                let raw_name = if let Some(p) = next_pax_path.take() {
                    next_gnu_longname.take();
                    p
                } else if let Some(p) = next_gnu_longname.take() {
                    p
                } else {
                    let name = parse_cstr_field(&hdr[0..100])?;
                    let prefix = parse_cstr_field(&hdr[345..500])?;
                    if prefix.is_empty() {
                        name
                    } else {
                        format!("{prefix}/{name}")
                    }
                };
                next_pax_linkpath.take();
                next_gnu_longlink.take();

                let is_dir = typeflag == b'5' || raw_name.ends_with('/');
                if is_dir && is_root_dot_dir_entry(&raw_name) {
                    let pad = (512 - (size % 512)) % 512;
                    stream.discard_exact(size + pad, &mut scratch)?;
                    continue;
                }
                let rel_path = sanitize_tar_rel_path(&raw_name)?;

                if is_dir {
                    let _ = ensure_confined_dir_fd(&root_fd, &rel_path)?;
                    dirs_created += 1;
                    let pad = (512 - (size % 512)) % 512;
                    stream.discard_exact(size + pad, &mut scratch)?;
                    continue;
                }

                let parent_fd = if let Some(parent_rel) = rel_path.parent() {
                    if !parent_rel.as_os_str().is_empty() {
                        ensure_confined_dir_fd(&root_fd, parent_rel)?
                    } else {
                        ensure_confined_dir_fd(&root_fd, Path::new(""))?
                    }
                } else {
                    ensure_confined_dir_fd(&root_fd, Path::new(""))?
                };
                let fname = rel_path
                    .file_name()
                    .ok_or_else(|| anyhow::anyhow!("Missing filename in tar entry"))?;
                let effective_mode = if limits.preserve_exec_bit {
                    hdr_mode
                } else {
                    0o644
                };
                let mut out_file = parent_fd.create_regular_file(fname, effective_mode)?;

                let mut remaining = size;
                while remaining > 0 {
                    let chunk = (remaining as usize).min(scratch.len());
                    stream.read_exact_checked(&mut scratch[..chunk])?;
                    total_written_bytes = total_written_bytes.saturating_add(chunk as u64);
                    if total_written_bytes > limits.max_total_uncompressed_bytes {
                        bail!(
                            "Bounded writer exceeded total disk output cap ({} > {} bytes)",
                            total_written_bytes,
                            limits.max_total_uncompressed_bytes
                        );
                    }
                    out_file.write_all(&scratch[..chunk])?;
                    remaining -= chunk as u64;
                }
                let pad = (512 - (size % 512)) % 512;
                stream.discard_exact(pad, &mut scratch)?;
                files_extracted.push(canonical_dest.join(&rel_path));
            }
            b'2' => {
                if !limits.allow_safe_internal_symlinks {
                    bail!("Rejected symlink entry in untrusted archive");
                }
                entries_processed += 1;
                if entries_processed > limits.max_entries {
                    bail!(
                        "Archive exceeded max entry count cap ({})",
                        limits.max_entries
                    );
                }
                let raw_name = if let Some(p) = next_pax_path.take() {
                    next_gnu_longname.take();
                    p
                } else if let Some(p) = next_gnu_longname.take() {
                    p
                } else {
                    let name = parse_cstr_field(&hdr[0..100])?;
                    let prefix = parse_cstr_field(&hdr[345..500])?;
                    if prefix.is_empty() {
                        name
                    } else {
                        format!("{prefix}/{name}")
                    }
                };
                let raw_target = if let Some(lp) = next_pax_linkpath.take() {
                    next_gnu_longlink.take();
                    lp
                } else if let Some(lp) = next_gnu_longlink.take() {
                    lp
                } else {
                    parse_cstr_field(&hdr[157..257])?
                };
                let rel_path = sanitize_tar_rel_path(&raw_name)?;
                validate_confined_symlink_target(&rel_path, &raw_target)?;
                deferred_symlinks.push((rel_path, raw_target));
                let pad = (512 - (size % 512)) % 512;
                stream.discard_exact(size + pad, &mut scratch)?;
            }
            b'1' => bail!("Rejected hardlink entry in untrusted archive"),
            b'3' | b'4' | b'6' => {
                bail!("Rejected device/FIFO special node (type '{typeflag}') in untrusted archive")
            }
            other => bail!("Rejected unsupported tar entry typeflag 0x{other:02x}"),
        }
    }

    // Phase 2: materialize validated confined relative symlinks AFTER all regular files/dirs are written,
    // rolling back ALL created symlinks on any mid-loop creation or post-creation chain verification failure.
    let mut created_symlink_paths: Vec<PathBuf> = Vec::with_capacity(deferred_symlinks.len());
    let phase2_res: Result<()> = (|| {
        for (rel_path, target) in &deferred_symlinks {
            let parent_fd = if let Some(parent_rel) = rel_path.parent() {
                if !parent_rel.as_os_str().is_empty() {
                    ensure_confined_dir_fd(&root_fd, parent_rel)?
                } else {
                    ensure_confined_dir_fd(&root_fd, Path::new(""))?
                }
            } else {
                ensure_confined_dir_fd(&root_fd, Path::new(""))?
            };
            let fname = rel_path
                .file_name()
                .ok_or_else(|| anyhow::anyhow!("Missing symlink filename"))?;
            parent_fd.create_confined_symlink(fname, target)?;
            created_symlink_paths.push(canonical_dest.join(rel_path));
        }
        for (rel_path, _) in &deferred_symlinks {
            verify_symlink_chain_confined(&canonical_dest, rel_path, 16)?;
        }
        Ok(())
    })();
    if let Err(err) = phase2_res {
        for p in &created_symlink_paths {
            let _ = fs::remove_file(p);
        }
        return Err(err);
    }
    let symlinks_created = created_symlink_paths.len();

    Ok(ExtractionReport {
        files_extracted,
        symlinks_created,
        dirs_created,
        total_stream_bytes: stream.total_read,
        total_written_bytes,
        entries_processed,
    })
}

/// Streams a compressed or plain `.tar` file from disk directly into `dest_dir` with 64 KiB RAM footprint.
pub fn extract_tar_file_streaming(
    archive_path: &Path,
    dest_dir: &Path,
    limits: ArchiveLimits,
) -> Result<ExtractionReport> {
    let fname = archive_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let compressed_size = fs::metadata(archive_path)
        .with_context(|| format!("failed to stat archive {}", archive_path.display()))?
        .len();

    let decompressor: Option<(&str, &[&str])> = if fname.ends_with(".tar.gz") || fname.ends_with(".tgz") {
        Some(("/usr/bin/gzip", &["-dc"]))
    } else if fname.ends_with(".tar.xz") || fname.ends_with(".txz") {
        Some(("/usr/bin/xz", &["-dc"]))
    } else if fname.ends_with(".tar.zst") || fname.ends_with(".tzst") {
        Some(("/usr/bin/zstd", &["-dc"]))
    } else if fname.ends_with(".tar") {
        None
    } else {
        bail!("Unsupported tar archive suffix: '{fname}'");
    };

    let file = File::open(archive_path)
        .with_context(|| format!("failed to open archive {}", archive_path.display()))?;

    let Some((tool, args)) = decompressor else {
        return extract_tar_stream_to_dir(file, dest_dir, limits, 0);
    };

    let mut child = Command::new(tool)
        .args(args)
        .stdin(Stdio::from(file))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("failed to spawn {tool}"))?;

    let stdout = child.stdout.take().context("missing decompressor stdout")?;
    let deadline_reader = DeadlineFdReader::new(stdout, limits.deadline_secs);
    let res = extract_tar_stream_to_dir(deadline_reader, dest_dir, limits, compressed_size);

    match res {
        Ok(report) => {
            let status = child.wait()?;
            if !status.success() {
                bail!("{tool} decompression failed with status {status}");
            }
            Ok(report)
        }
        Err(err) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(err)
        }
    }
}

/// Pure-Rust streaming GNU `ar` (`.deb`) extractor: verifies `!<arch>\n` + `debian-binary`
/// and streams `data.tar.{gz,xz,zst,tar}` directly through `extract_tar_stream_to_dir`.
pub fn extract_deb_file_streaming(
    deb_path: &Path,
    dest_dir: &Path,
    limits: ArchiveLimits,
) -> Result<ExtractionReport> {
    let mut file = File::open(deb_path)
        .with_context(|| format!("failed to open .deb archive {}", deb_path.display()))?;
    let mut magic = [0u8; 8];
    file.read_exact(&mut magic)
        .context("Truncated .deb archive (missing !<arch> magic)")?;
    if &magic != b"!<arch>\n" {
        bail!("Invalid .deb archive magic (expected GNU ar '!<arch>\\n')");
    }

    let mut saw_debian_binary = false;
    let mut data_member: Option<(String, u64, u64)> = None; // (name, data_offset, size)
    let mut offset: u64 = 8;
    let file_len = file.metadata()?.len();

    for _member_idx in 0..32 {
        if offset >= file_len {
            break;
        }
        let mut hdr = [0u8; 60];
        if offset + 60 > file_len {
            bail!("Truncated GNU ar member header in .deb");
        }
        file.read_exact(&mut hdr)?;
        if &hdr[58..60] != b"`\n" {
            bail!("Corrupt GNU ar member header trailer in .deb");
        }
        let raw_name = std::str::from_utf8(&hdr[0..16])
            .context("Non-UTF-8 ar member name")?
            .trim()
            .trim_end_matches('/')
            .to_string();
        let size_str = std::str::from_utf8(&hdr[48..58])
            .context("Non-UTF-8 ar member size")?
            .trim();
        let member_size: u64 = size_str
            .parse()
            .with_context(|| format!("Invalid ar member size '{size_str}'"))?;
        let data_start = offset + 60;
        let data_end = data_start
            .checked_add(member_size)
            .ok_or_else(|| anyhow::anyhow!("ar member offset overflow"))?;
        if data_end > file_len {
            bail!("Truncated .deb ar member '{raw_name}' (size={member_size})");
        }
        let padded_end = data_end
            .checked_add(member_size % 2)
            .ok_or_else(|| anyhow::anyhow!("ar member padding overflow"))?;

        if raw_name == "debian-binary" {
            if member_size > 64 {
                bail!("Unexpectedly large debian-binary member ({member_size} bytes)");
            }
            let mut buf = vec![0u8; member_size as usize];
            file.read_exact(&mut buf)?;
            let ver = std::str::from_utf8(&buf).unwrap_or("").trim();
            if !ver.starts_with("2.") {
                bail!("Unsupported .deb format version '{ver}'");
            }
            saw_debian_binary = true;
            if member_size % 2 == 1 && data_start + member_size < file_len {
                let mut pad = [0u8; 1];
                let _ = file.read_exact(&mut pad);
            }
        } else if raw_name.starts_with("data.tar") {
            data_member = Some((raw_name, data_start, member_size));
            break;
        } else {
            // Skip control.tar.* or other metadata member cleanly
            io::Seek::seek(&mut file, io::SeekFrom::Start(padded_end.min(file_len)))?;
        }
        offset = padded_end;
    }

    if !saw_debian_binary {
        bail!("Invalid .deb archive: missing debian-binary member");
    }
    let Some((member_name, data_offset, member_size)) = data_member else {
        bail!("Invalid .deb archive: missing data.tar.* member");
    };

    let lower = member_name.to_ascii_lowercase();
    let decompressor: Option<(&str, &[&str])> = if lower == "data.tar.gz" {
        Some(("/usr/bin/gzip", &["-dc"]))
    } else if lower == "data.tar.xz" {
        Some(("/usr/bin/xz", &["-dc"]))
    } else if lower == "data.tar.zst" {
        Some(("/usr/bin/zstd", &["-dc"]))
    } else if lower == "data.tar" {
        None
    } else {
        bail!("Unsupported .deb data payload compression '{member_name}'");
    };

    io::Seek::seek(&mut file, io::SeekFrom::Start(data_offset))?;

    let Some((tool, args)) = decompressor else {
        let limited = file.take(member_size);
        return extract_tar_stream_to_dir(limited, dest_dir, limits, 0);
    };

    let mut child = Command::new(tool)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("failed to spawn {tool} for .deb member {member_name}"))?;

    let mut child_stdin = child.stdin.take().context("missing decompressor stdin")?;
    // Reuse the already-opened, already-seeked `file` handle directly (zero TOCTOU path reopen)
    let feeder = std::thread::spawn(move || -> io::Result<()> {
        let mut limited = file.take(member_size);
        let mut buf = [0u8; STREAM_BUF_BYTES];
        loop {
            let n = limited.read(&mut buf)?;
            if n == 0 {
                break;
            }
            if child_stdin.write_all(&buf[..n]).is_err() {
                break;
            }
        }
        Ok(())
    });

    let stdout = child.stdout.take().context("missing decompressor stdout")?;
    let deadline_reader = DeadlineFdReader::new(stdout, limits.deadline_secs);
    let res = extract_tar_stream_to_dir(deadline_reader, dest_dir, limits, member_size);

    match res {
        Ok(report) => {
            let _ = feeder.join();
            let status = child.wait()?;
            if !status.success() {
                bail!("{tool} decompression of .deb '{member_name}' failed with status {status}");
            }
            Ok(report)
        }
        Err(err) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = feeder.join();
            Err(err)
        }
    }
}

/// Parses an uncompressed USTAR/PAX tar stream purely in Rust with configurable byte/entry caps.
/// Used for small bounded AUR metadata snapshots (`MAX_SNAPSHOT_BYTES = 16 MiB`).
pub fn parse_safe_tar_with_limit(
    tar_bytes: &[u8],
    max_total_bytes: usize,
    max_entries: usize,
) -> Result<Vec<SafeTarEntry>> {
    if tar_bytes.len() > max_total_bytes {
        bail!(
            "Tar payload exceeds safety limit ({} > {} bytes)",
            tar_bytes.len(),
            max_total_bytes
        );
    }

    let mut entries = Vec::new();
    let mut offset = 0usize;
    let mut next_pax_path: Option<String> = None;
    let mut next_pax_size: Option<usize> = None;
    let mut next_gnu_longname: Option<String> = None;

    while offset + 512 <= tar_bytes.len() {
        let hdr: &[u8; 512] = tar_bytes[offset..offset + 512].try_into().unwrap();
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        verify_header_checksum(hdr)?;

        let hdr_size = usize::try_from(parse_tar_numeric_field(&hdr[124..136])?)
            .context("Tar entry size exceeds platform usize")?;
        let typeflag = hdr[156];
        let size = if matches!(typeflag, b'x' | b'g' | b'L') {
            hdr_size
        } else {
            next_pax_size.take().unwrap_or(hdr_size)
        };
        if size > max_total_bytes {
            bail!("Tar entry size ({size}) exceeds safety cap ({max_total_bytes})");
        }
        offset += 512;

        let padded_size = size
            .checked_add(511)
            .map(|v| (v / 512) * 512)
            .context("Tar entry size overflow")?;
        if offset
            .checked_add(padded_size)
            .map_or(true, |end| end > tar_bytes.len())
        {
            bail!("Truncated tar entry payload (size={size})");
        }
        let payload = &tar_bytes[offset..offset + size];
        offset += padded_size;

        match typeflag {
            b'x' => {
                let pax = parse_pax_records(payload);
                if let Some(p) = pax.get("path") {
                    next_pax_path = Some(p.clone());
                }
                if let Some(sz_str) = pax.get("size") {
                    let parsed_sz = sz_str
                        .parse::<usize>()
                        .with_context(|| format!("Invalid PAX size override '{sz_str}'"))?;
                    if parsed_sz > max_total_bytes {
                        bail!("PAX size override ({parsed_sz}) exceeds safety cap ({max_total_bytes})");
                    }
                    next_pax_size = Some(parsed_sz);
                }
                continue;
            }
            b'g' => continue,
            b'L' => {
                let s = parse_cstr_field(payload)?;
                next_gnu_longname = Some(s);
                continue;
            }
            b'0' | 0 | b'5' => {
                if entries.len() >= max_entries {
                    bail!("Tar archive exceeded max entry cap ({max_entries})");
                }
                let raw_name = if let Some(p) = next_pax_path.take() {
                    next_gnu_longname.take();
                    p
                } else if let Some(p) = next_gnu_longname.take() {
                    p
                } else {
                    let name = parse_cstr_field(&hdr[0..100])?;
                    let prefix = parse_cstr_field(&hdr[345..500])?;
                    if prefix.is_empty() {
                        name
                    } else {
                        format!("{prefix}/{name}")
                    }
                };
                let is_dir = typeflag == b'5' || raw_name.ends_with('/');
                if is_dir && is_root_dot_dir_entry(&raw_name) {
                    continue;
                }
                let rel_path = sanitize_tar_rel_path(&raw_name)?;
                entries.push(SafeTarEntry {
                    rel_path,
                    is_dir,
                    contents: if is_dir { Vec::new() } else { payload.to_vec() },
                });
            }
            b'1' => bail!("Rejected hardlink entry in untrusted archive"),
            b'2' => bail!("Rejected symlink entry in untrusted archive"),
            b'3' | b'4' | b'6' => {
                bail!("Rejected device/FIFO special node (type '{typeflag}') in untrusted archive")
            }
            other => bail!("Rejected unsupported tar entry typeflag 0x{other:02x}"),
        }
    }

    Ok(entries)
}

/// Parses an AUR snapshot tar stream with default strict snapshot limits (16 MiB, 512 entries).
pub fn parse_safe_tar(tar_bytes: &[u8]) -> Result<Vec<SafeTarEntry>> {
    parse_safe_tar_with_limit(tar_bytes, MAX_SNAPSHOT_BYTES, MAX_SNAPSHOT_ENTRIES)
}

/// Safely extracts parsed entries into `dest_dir` using TOCTOU-proof `dirfd` (`O_DIRECTORY | O_NOFOLLOW`),
/// `0o755` dirs, and `0o644` regular files.
pub fn extract_safe_tar_entries(entries: &[SafeTarEntry], dest_dir: &Path) -> Result<Vec<PathBuf>> {
    fs::create_dir_all(dest_dir)?;
    let canonical_dest = fs::canonicalize(dest_dir)?;
    let root_fd = DirFd::open_root(&canonical_dest)?;
    let mut written = Vec::new();

    for entry in entries {
        if entry.is_dir {
            let _ = ensure_confined_dir_fd(&root_fd, &entry.rel_path)?;
            continue;
        }
        let parent_fd = if let Some(parent_rel) = entry.rel_path.parent() {
            if !parent_rel.as_os_str().is_empty() {
                ensure_confined_dir_fd(&root_fd, parent_rel)?
            } else {
                ensure_confined_dir_fd(&root_fd, Path::new(""))?
            }
        } else {
            ensure_confined_dir_fd(&root_fd, Path::new(""))?
        };
        let fname = entry
            .rel_path
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("Missing filename in tar entry"))?;
        let mut f = parent_fd.create_regular_file(fname, 0o644)?;
        f.write_all(&entry.contents)?;
        written.push(canonical_dest.join(&entry.rel_path));
    }

    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn build_ustar_entry_full(name: &str, typeflag: u8, mode: u32, linkname: &str, data: &[u8]) -> Vec<u8> {
        let mut hdr = [0u8; 512];
        let name_bytes = name.as_bytes();
        hdr[..name_bytes.len().min(100)].copy_from_slice(&name_bytes[..name_bytes.len().min(100)]);
        let mode_oct = format!("{:07o}\0", mode);
        hdr[100..108].copy_from_slice(mode_oct.as_bytes());
        hdr[108..116].copy_from_slice(b"0001000\0");
        hdr[116..124].copy_from_slice(b"0001000\0");
        let size_oct = format!("{:011o}\0", data.len());
        hdr[124..136].copy_from_slice(size_oct.as_bytes());
        hdr[136..148].copy_from_slice(b"00000000000\0");
        for b in &mut hdr[148..156] {
            *b = b' ';
        }
        hdr[156] = typeflag;
        let ln_bytes = linkname.as_bytes();
        hdr[157..157 + ln_bytes.len().min(100)].copy_from_slice(&ln_bytes[..ln_bytes.len().min(100)]);
        hdr[257..263].copy_from_slice(b"ustar\0");
        hdr[263..265].copy_from_slice(b"00");
        let csum: u32 = hdr.iter().map(|&b| b as u32).sum();
        let csum_str = format!("{:06o}\0 ", csum);
        hdr[148..156].copy_from_slice(csum_str.as_bytes());

        let mut out = hdr.to_vec();
        out.extend_from_slice(data);
        let rem = data.len() % 512;
        if rem != 0 {
            out.resize(out.len() + (512 - rem), 0);
        }
        out
    }

    fn build_ustar_entry(name: &str, typeflag: u8, data: &[u8]) -> Vec<u8> {
        build_ustar_entry_full(name, typeflag, 0o644, "", data)
    }

    fn finish_tar(mut raw: Vec<u8>) -> Vec<u8> {
        raw.extend_from_slice(&[0u8; 1024]);
        raw
    }

    fn build_gnu_ar_member(name: &str, payload: &[u8]) -> Vec<u8> {
        let mut hdr = [b' '; 60];
        let nb = name.as_bytes();
        hdr[..nb.len().min(16)].copy_from_slice(&nb[..nb.len().min(16)]);
        let sz = format!("{}", payload.len());
        hdr[48..48 + sz.len()].copy_from_slice(sz.as_bytes());
        hdr[58] = b'`';
        hdr[59] = b'\n';
        let mut out = hdr.to_vec();
        out.extend_from_slice(payload);
        if payload.len() % 2 == 1 {
            out.push(b'\n');
        }
        out
    }

    #[test]
    fn parses_and_extracts_clean_aur_snapshot() {
        let mut tar = Vec::new();
        tar.extend_from_slice(&build_ustar_entry("demo-pkg/", b'5', b""));
        tar.extend_from_slice(&build_ustar_entry("demo-pkg/PKGBUILD", b'0', b"pkgname=demo-pkg\n"));
        tar.extend_from_slice(&build_ustar_entry("demo-pkg/.SRCINFO", b'0', b"pkgbase = demo-pkg\n"));
        let entries = parse_safe_tar(&finish_tar(tar)).unwrap();
        assert_eq!(entries.len(), 3);

        let dir = tempfile::TempDir::new().unwrap();
        let files = extract_safe_tar_entries(&entries, dir.path()).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(
            fs::read_to_string(dir.path().join("demo-pkg/PKGBUILD")).unwrap(),
            "pkgname=demo-pkg\n"
        );
    }

    #[test]
    fn honors_pax_size_override_and_blocks_preexisting_symlink_dir_escape() {
        let pax_rec = "11 size=11\n";
        let mut tar = Vec::new();
        tar.extend_from_slice(&build_ustar_entry("PaxHeader/x", b'x', pax_rec.as_bytes()));
        let mut file_hdr = build_ustar_entry("demo/hi.txt", b'0', b"");
        let mut data_blk = vec![0u8; 512];
        data_blk[..11].copy_from_slice(b"hello world");
        file_hdr.extend_from_slice(&data_blk);
        tar.extend_from_slice(&file_hdr);
        let entries = parse_safe_tar(&finish_tar(tar)).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].contents, b"hello world");

        // Pre-existing symlink directory inside dest_dir must be rejected atomically via dirfd O_NOFOLLOW
        let dir = tempfile::TempDir::new().unwrap();
        let outside = tempfile::TempDir::new().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("demo")).unwrap();
        assert!(extract_safe_tar_entries(&entries, dir.path()).is_err());
        assert!(!outside.path().join("hi.txt").exists());
    }

    #[test]
    fn rejects_path_traversal_absolute_symlink_hardlink_and_fifo() {
        let traversal = finish_tar(build_ustar_entry("../evil.sh", b'0', b"pwn"));
        assert!(parse_safe_tar(&traversal).is_err());

        let abs = finish_tar(build_ustar_entry("/etc/shadow", b'0', b"pwn"));
        assert!(parse_safe_tar(&abs).is_err());

        let symlink = finish_tar(build_ustar_entry("demo/link", b'2', b""));
        assert!(parse_safe_tar(&symlink).is_err());

        let hardlink = finish_tar(build_ustar_entry("demo/hard", b'1', b""));
        assert!(parse_safe_tar(&hardlink).is_err());

        let fifo = finish_tar(build_ustar_entry("demo/pipe", b'6', b""));
        assert!(parse_safe_tar(&fifo).is_err());
    }

    #[test]
    fn streaming_extractor_strips_suid_and_materializes_only_confined_phase2_symlinks() {
        let mut tar = Vec::new();
        tar.extend_from_slice(&build_ustar_entry("./", b'5', b""));
        tar.extend_from_slice(&build_ustar_entry("usr/bin/", b'5', b""));
        tar.extend_from_slice(&build_ustar_entry_full(
            "usr/share/app/run",
            b'0',
            0o4777, // SUID + world-writable -> MUST strip to 0o755!
            "",
            b"#!/bin/sh\necho ok\n",
        ));
        tar.extend_from_slice(&build_ustar_entry_full(
            "usr/bin/app",
            b'2',
            0o777,
            "../share/app/run",
            b"",
        ));
        let payload = finish_tar(tar);

        let dir = tempfile::TempDir::new().unwrap();
        let mut lim = ArchiveLimits::verified_payload();
        lim.min_free_disk_bytes = 0;
        let rep = extract_tar_stream_to_dir(&payload[..], dir.path(), lim, 0).unwrap();
        assert_eq!(rep.files_extracted.len(), 1);
        assert_eq!(rep.symlinks_created, 1);

        let mode = fs::metadata(dir.path().join("usr/share/app/run"))
            .unwrap()
            .permissions()
            .mode()
            & 0o7777;
        assert_eq!(mode, 0o755, "SUID and world-write bits must be stripped");
        assert_eq!(
            fs::read_link(dir.path().join("usr/bin/app")).unwrap(),
            PathBuf::from("../share/app/run")
        );
    }

    #[test]
    fn streaming_extractor_blocks_escaping_and_absolute_symlinks_even_in_verified_payload() {
        let mut lim = ArchiveLimits::verified_payload();
        lim.min_free_disk_bytes = 0;

        let mut esc_tar = Vec::new();
        esc_tar.extend_from_slice(&build_ustar_entry_full(
            "usr/bin/bad",
            b'2',
            0o777,
            "../../../etc/passwd",
            b"",
        ));
        let esc_bytes = finish_tar(esc_tar);
        let d1 = tempfile::TempDir::new().unwrap();
        assert!(extract_tar_stream_to_dir(&esc_bytes[..], d1.path(), lim, 0).is_err());

        let mut abs_tar = Vec::new();
        abs_tar.extend_from_slice(&build_ustar_entry_full(
            "usr/bin/abs",
            b'2',
            0o777,
            "/etc/shadow",
            b"",
        ));
        let abs_bytes = finish_tar(abs_tar);
        let d2 = tempfile::TempDir::new().unwrap();
        assert!(extract_tar_stream_to_dir(&abs_bytes[..], d2.path(), lim, 0).is_err());
    }

    #[test]
    fn streaming_extractor_enforces_compression_ratio_entry_count_and_single_file_bombs() {
        let dir = tempfile::TempDir::new().unwrap();
        let big_file = finish_tar(build_ustar_entry("bin/huge", b'0', &vec![b'A'; 65536]));

        // 1. Single-file cap
        let mut lim_file = ArchiveLimits::verified_payload();
        lim_file.min_free_disk_bytes = 0;
        lim_file.max_single_file_bytes = 8192;
        let err = extract_tar_stream_to_dir(&big_file[..], dir.path(), lim_file, 0).unwrap_err();
        assert!(err.to_string().contains("single-file cap"), "err={err}");

        // 2. Compression ratio bomb (e.g. 100 bytes compressed expanding > 64:1 past floor)
        let mut lim_ratio = ArchiveLimits::verified_payload();
        lim_ratio.min_free_disk_bytes = 0;
        lim_ratio.ratio_floor_bytes = 4096;
        lim_ratio.max_compression_ratio = 64;
        let d2 = tempfile::TempDir::new().unwrap();
        let err_r = extract_tar_stream_to_dir(&big_file[..], d2.path(), lim_ratio, 100).unwrap_err();
        assert!(err_r.to_string().contains("compression ratio cap"), "err={err_r}");

        // 3. Entry count bomb
        let mut many = Vec::new();
        for i in 0..10 {
            many.extend_from_slice(&build_ustar_entry(&format!("f{i}.txt"), b'0', b"x"));
        }
        let many_tar = finish_tar(many);
        let mut lim_entries = ArchiveLimits::verified_payload();
        lim_entries.min_free_disk_bytes = 0;
        lim_entries.max_entries = 5;
        let d3 = tempfile::TempDir::new().unwrap();
        let err_e = extract_tar_stream_to_dir(&many_tar[..], d3.path(), lim_entries, 0).unwrap_err();
        assert!(err_e.to_string().contains("max entry count cap"), "err={err_e}");
    }

    #[test]
    fn streaming_deb_extractor_unpacks_pure_rust_ar_and_data_tar_gz() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut inner_tar = Vec::new();
        inner_tar.extend_from_slice(&build_ustar_entry("./", b'5', b""));
        inner_tar.extend_from_slice(&build_ustar_entry("./usr/", b'5', b""));
        inner_tar.extend_from_slice(&build_ustar_entry("./usr/bin/", b'5', b""));
        inner_tar.extend_from_slice(&build_ustar_entry_full(
            "./usr/bin/deb-demo",
            b'0',
            0o755,
            "",
            b"#!/bin/sh\necho deb-ok\n",
        ));
        let tar_raw = finish_tar(inner_tar);

        // Compress with /usr/bin/gzip into data.tar.gz
        let mut gz_child = Command::new("/usr/bin/gzip")
            .arg("-c")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        gz_child.stdin.take().unwrap().write_all(&tar_raw).unwrap();
        let gz_out = gz_child.wait_with_output().unwrap();
        assert!(gz_out.status.success());

        let mut deb_bytes = b"!<arch>\n".to_vec();
        deb_bytes.extend_from_slice(&build_gnu_ar_member("debian-binary", b"2.0\n"));
        deb_bytes.extend_from_slice(&build_gnu_ar_member("control.tar.gz", b"ignored"));
        deb_bytes.extend_from_slice(&build_gnu_ar_member("data.tar.gz", &gz_out.stdout));

        let deb_path = tmp.path().join("demo.deb");
        fs::write(&deb_path, &deb_bytes).unwrap();
        let out_dir = tmp.path().join("out");

        let mut lim = ArchiveLimits::verified_payload();
        lim.min_free_disk_bytes = 0;
        let rep = extract_deb_file_streaming(&deb_path, &out_dir, lim).unwrap();
        assert_eq!(rep.files_extracted.len(), 1);
        assert_eq!(
            fs::read_to_string(out_dir.join("usr/bin/deb-demo")).unwrap(),
            "#!/bin/sh\necho deb-ok\n"
        );
    }
}
