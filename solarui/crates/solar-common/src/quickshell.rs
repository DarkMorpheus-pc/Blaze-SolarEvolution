use std::fs::File;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const ELF_MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const NEGATIVE_CACHE_TTL: Duration = Duration::from_secs(5);

const DEFAULT_CANDIDATES: &[&str] = &[
    "/usr/bin/quickshell",
    "/usr/bin/qs",
    "/usr/bin/quickshell-fedora",
];

const ABI_SENTINEL_PATHS: &[&str] = &[
    "/usr/bin/quickshell",
    "/usr/bin/qs",
    "/usr/bin/quickshell-fedora",
    "/usr/bin/quickshell.bin",
    "/usr/lib64/libQt6Core.so.6",
    "/usr/lib64/libQt6Qml.so.6",
];

extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileFingerprint {
    exists: bool,
    dev: u64,
    ino: u64,
    size: u64,
    mtime_sec: i64,
    mtime_nsec: i64,
}

impl FileFingerprint {
    fn capture(path: &Path) -> Self {
        match std::fs::metadata(path) {
            Ok(meta) => Self {
                exists: true,
                dev: meta.dev(),
                ino: meta.ino(),
                size: meta.size(),
                mtime_sec: meta.mtime(),
                mtime_nsec: meta.mtime_nsec(),
            },
            Err(_) => Self {
                exists: false,
                dev: 0,
                ino: 0,
                size: 0,
                mtime_sec: 0,
                mtime_nsec: 0,
            },
        }
    }

    fn encode(&self) -> String {
        format!(
            "{}:{}:{}:{}:{}:{}",
            u8::from(self.exists),
            self.dev,
            self.ino,
            self.size,
            self.mtime_sec,
            self.mtime_nsec
        )
    }
}

fn encode_fingerprints(fps: &[FileFingerprint]) -> String {
    fps.iter()
        .map(FileFingerprint::encode)
        .collect::<Vec<_>>()
        .join("|")
}

fn disk_cache_path() -> Option<PathBuf> {
    let rt = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(rt).join("solar/quickshell-abi.cache"))
}

#[cfg(target_arch = "aarch64")]
const O_NOFOLLOW: i32 = 0o100000;
#[cfg(not(target_arch = "aarch64"))]
const O_NOFOLLOW: i32 = 0o400000;

fn read_disk_cache(cache_path: &Path, expected_fp: &str) -> Option<PathBuf> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW)
        .open(cache_path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    let mut lines = text.lines();
    let version = lines.next()?;
    if version != "v1" {
        return None;
    }
    let stored_fp = lines.next()?;
    if stored_fp != expected_fp {
        return None;
    }
    let path_str = lines.next()?.trim();
    if path_str.is_empty() {
        return None;
    }
    let candidate = PathBuf::from(path_str);
    let bin_meta = std::fs::metadata(&candidate).ok()?;
    if !bin_meta.is_file() || (bin_meta.mode() & 0o111) == 0 {
        return None;
    }
    Some(candidate)
}

fn write_disk_cache(cache_path: &Path, fp: &str, resolved: &Path) {
    if let Some(parent) = cache_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let payload = format!("v1\n{fp}\n{}\n", resolved.display());
    let _ = crate::persistence::atomic_write(cache_path, payload.as_bytes());
}

struct CachedResolution {
    fingerprints: Vec<FileFingerprint>,
    resolved: Option<PathBuf>,
    checked_at: Instant,
}

static QUICKSHELL_CACHE: OnceLock<Mutex<Option<CachedResolution>>> = OnceLock::new();

fn capture_system_fingerprints() -> Vec<FileFingerprint> {
    ABI_SENTINEL_PATHS
        .iter()
        .map(|p| FileFingerprint::capture(Path::new(p)))
        .collect()
}

/// Returns `true` when `path` (following symlinks) is a regular ELF binary.
/// Checks `metadata.is_file()` before opening so special files (e.g. FIFOs) never block.
pub fn is_elf_binary(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic).is_ok() && magic == ELF_MAGIC
}

fn terminate_process_group(child: &mut std::process::Child) {
    let pgid = child.id() as i32;
    if pgid > 1 {
        unsafe {
            // SIGKILL = 9; negative PID targets the child's isolated process group.
            kill(-pgid, 9);
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Probes whether a Quickshell binary starts cleanly against the host's Qt6 ABI
/// by running `<path> --version` inside an isolated process group with legacy Qt
/// override variables stripped and a bounded timeout.
pub fn probe_quickshell_binary_with_timeout(path: &Path, timeout: Duration) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || (meta.mode() & 0o111) == 0 {
        return false;
    }

    let mut cmd = Command::new(path);
    cmd.arg("--version")
        .env_remove("LD_LIBRARY_PATH")
        .env_remove("QT_PLUGIN_PATH")
        .env_remove("QT_QPA_PLATFORM_PLUGIN_PATH")
        .env_remove("QML2_IMPORT_PATH")
        .env_remove("QML_IMPORT_PATH")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);

    let Ok(mut child) = cmd.spawn() else {
        return false;
    };

    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if Instant::now() >= deadline {
                    terminate_process_group(&mut child);
                    return false;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => {
                terminate_process_group(&mut child);
                return false;
            }
        }
    }
}

pub fn probe_quickshell_binary(path: &Path) -> bool {
    probe_quickshell_binary_with_timeout(path, PROBE_TIMEOUT)
}

/// Pure resolver choosing the first ABI-healthy native ELF Quickshell binary,
/// falling back to a healthy wrapper script only if no native ELF candidate passes.
pub fn resolve_quickshell_binary_from<F>(
    candidates: &[PathBuf],
    probe: F,
) -> Option<PathBuf>
where
    F: Fn(&Path) -> bool,
{
    for candidate in candidates {
        if candidate.is_file() && is_elf_binary(candidate) && probe(candidate) {
            return Some(candidate.clone());
        }
    }
    for candidate in candidates {
        if candidate.is_file() && !is_elf_binary(candidate) && probe(candidate) {
            return Some(candidate.clone());
        }
    }
    None
}

/// Resolves a verified, Qt6-ABI-compatible Quickshell binary on this system.
///
/// Priority:
/// 1. Native RPM-managed `/usr/bin/quickshell` (and `/usr/bin/qs`) when ELF and `--version` passes.
/// 2. Legacy `/usr/bin/quickshell-fedora` only when `/usr/bin/quickshell` is still a shell wrapper
///    or unavailable AND `/usr/bin/quickshell-fedora` actually matches the active Qt6 ABI.
/// 3. Working wrapper script fallback if no native ELF candidate passed.
///
/// Results are cached by file stat fingerprint (`quickshell`, `qs`, `quickshell-fedora`,
/// `quickshell.bin`, `libQt6Core.so.6`, `libQt6Qml.so.6`), so DNF upgrades immediately
/// invalidate the cache without requiring daemon restarts.
pub fn resolve_quickshell_binary_checked() -> Option<PathBuf> {
    if let Some(override_bin) = std::env::var_os("SOLARUI_QUICKSHELL_BIN")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        return probe_quickshell_binary(&override_bin).then_some(override_bin);
    }

    let current_fp = capture_system_fingerprints();
    let cache = QUICKSHELL_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some(entry) = guard.as_ref() {
            if entry.fingerprints == current_fp
                && (entry.resolved.is_some() || entry.checked_at.elapsed() < NEGATIVE_CACHE_TTL)
            {
                return entry.resolved.clone();
            }
        }
    }

    let fp_encoded = encode_fingerprints(&current_fp);
    let runtime_cache = disk_cache_path();
    if let Some(ref cpath) = runtime_cache {
        if let Some(cached_bin) = read_disk_cache(cpath, &fp_encoded) {
            if let Ok(mut guard) = cache.lock() {
                *guard = Some(CachedResolution {
                    fingerprints: current_fp,
                    resolved: Some(cached_bin.clone()),
                    checked_at: Instant::now(),
                });
            }
            return Some(cached_bin);
        }
    }

    let candidates: Vec<PathBuf> = DEFAULT_CANDIDATES.iter().map(PathBuf::from).collect();
    let resolved = resolve_quickshell_binary_from(&candidates, probe_quickshell_binary);

    if let (Some(ref cpath), Some(ref bin)) = (&runtime_cache, &resolved) {
        write_disk_cache(cpath, &fp_encoded, bin);
    }

    if let Ok(mut guard) = cache.lock() {
        *guard = Some(CachedResolution {
            fingerprints: current_fp,
            resolved: resolved.clone(),
            checked_at: Instant::now(),
        });
    }
    resolved
}

/// Resolves the best available Quickshell binary, defaulting to Fedora's RPM-managed
/// `/usr/bin/quickshell` if probing could not verify any candidate.
pub fn resolve_quickshell_binary() -> PathBuf {
    resolve_quickshell_binary_checked().unwrap_or_else(|| PathBuf::from("/usr/bin/quickshell"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    fn write_file_mode(path: &Path, content: &[u8], mode: u32) {
        let mut f = File::create(path).expect("create file");
        f.write_all(content).expect("write content");
        drop(f);
        let mut perms = std::fs::metadata(path).unwrap().permissions();
        perms.set_mode(mode);
        std::fs::set_permissions(path, perms).unwrap();
    }

    fn write_exec(path: &Path, content: &[u8]) {
        write_file_mode(path, content, 0o755);
    }

    #[test]
    fn skips_abi_broken_quickshell_fedora_and_selects_working_quickshell() {
        let tmp = tempfile::tempdir().unwrap();
        let qs_rpm = tmp.path().join("quickshell");
        let qs_legacy = tmp.path().join("quickshell-fedora");

        write_exec(&qs_rpm, b"\x7fELFworking-qt612");
        write_exec(&qs_legacy, b"\x7fELFbroken-qt611");

        let candidates = vec![qs_rpm.clone(), qs_legacy.clone()];
        let picked = resolve_quickshell_binary_from(&candidates, |p| p == qs_rpm);
        assert_eq!(picked, Some(qs_rpm));
    }

    #[test]
    fn prefers_working_legacy_elf_when_usr_bin_quickshell_is_shell_wrapper() {
        let tmp = tempfile::tempdir().unwrap();
        let wrapper = tmp.path().join("quickshell");
        let legacy_elf = tmp.path().join("quickshell-fedora");

        write_exec(&wrapper, b"#!/bin/sh\necho wrapper\n");
        write_exec(&legacy_elf, b"\x7fELFworking-qt611");

        let candidates = vec![wrapper.clone(), legacy_elf.clone()];
        let picked = resolve_quickshell_binary_from(&candidates, |_| true);
        assert_eq!(picked, Some(legacy_elf));
    }

    #[test]
    fn follows_symlink_to_elf_and_rejects_non_executable() {
        let tmp = tempfile::tempdir().unwrap();
        let target_elf = tmp.path().join("quickshell");
        let qs_link = tmp.path().join("qs");
        let non_exec = tmp.path().join("not-exec");

        write_exec(&target_elf, b"\x7fELFlinked");
        std::os::unix::fs::symlink(&target_elf, &qs_link).unwrap();
        write_file_mode(&non_exec, b"#!/bin/sh\nexit 0\n", 0o644);

        assert!(is_elf_binary(&qs_link));
        assert!(!probe_quickshell_binary(&non_exec));
        let picked = resolve_quickshell_binary_from(&[qs_link.clone()], |_| true);
        assert_eq!(picked, Some(qs_link));
    }

    #[test]
    fn returns_none_when_every_candidate_fails_abi_probe() {
        let tmp = tempfile::tempdir().unwrap();
        let bad = tmp.path().join("quickshell-fedora");
        write_exec(&bad, b"#!/bin/sh\nexit 127\n");

        let candidates = vec![bad.clone()];
        let picked = resolve_quickshell_binary_from(&candidates, probe_quickshell_binary);
        assert_eq!(picked, None);
    }

    #[test]
    fn real_probe_accepts_passing_script_and_rejects_failing_and_hanging_scripts() {
        let tmp = tempfile::tempdir().unwrap();
        let failing = tmp.path().join("broken-qs");
        let passing = tmp.path().join("good-qs");
        let hanging = tmp.path().join("hang-qs");

        write_exec(&failing, b"#!/bin/sh\necho 'Qt_6.11_PRIVATE_API not found' >&2\nexit 127\n");
        write_exec(&passing, b"#!/bin/sh\necho 'quickshell 0.2.1'\nexit 0\n");
        write_exec(&hanging, b"#!/bin/sh\nsleep 30\n");

        assert!(!probe_quickshell_binary(&failing));
        assert!(probe_quickshell_binary(&passing));

        let started = Instant::now();
        assert!(!probe_quickshell_binary_with_timeout(
            &hanging,
            Duration::from_millis(120)
        ));
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "Hanging probe must be terminated and reaped quickly"
        );

        let picked =
            resolve_quickshell_binary_from(&[failing, passing.clone()], probe_quickshell_binary);
        assert_eq!(picked, Some(passing));
    }

    #[test]
    fn env_override_honors_probe_success_and_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let good = tmp.path().join("override-good");
        let bad = tmp.path().join("override-bad");
        write_exec(&good, b"#!/bin/sh\nexit 0\n");
        write_exec(&bad, b"#!/bin/sh\nexit 127\n");

        let prev = std::env::var_os("SOLARUI_QUICKSHELL_BIN");
        std::env::set_var("SOLARUI_QUICKSHELL_BIN", &good);
        assert_eq!(resolve_quickshell_binary_checked(), Some(good));
        std::env::set_var("SOLARUI_QUICKSHELL_BIN", &bad);
        assert_eq!(resolve_quickshell_binary_checked(), None);
        match prev {
            Some(v) => std::env::set_var("SOLARUI_QUICKSHELL_BIN", v),
            None => std::env::remove_var("SOLARUI_QUICKSHELL_BIN"),
        }
    }

    #[test]
    fn disk_cache_roundtrips_and_invalidates_on_fingerprint_or_symlink() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("quickshell");
        write_exec(&bin, b"\x7fELFgood");
        let cache_file = tmp.path().join("solar/quickshell-abi.cache");

        let fp1 = encode_fingerprints(&[FileFingerprint::capture(&bin)]);
        write_disk_cache(&cache_file, &fp1, &bin);
        assert_eq!(read_disk_cache(&cache_file, &fp1), Some(bin.clone()));

        // Fingerprint mismatch (e.g. DNF upgraded Qt6/quickshell) immediately invalidates.
        assert_eq!(read_disk_cache(&cache_file, "different-fp"), None);

        // Symlink cache path is refused.
        let link = tmp.path().join("solar/link.cache");
        std::os::unix::fs::symlink(&cache_file, &link).unwrap();
        assert_eq!(read_disk_cache(&link, &fp1), None);
    }
}
