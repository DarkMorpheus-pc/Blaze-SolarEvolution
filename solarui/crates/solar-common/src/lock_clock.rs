//! Shared lock screen clock style config, safe local font import, and live JSON mirror.
//!
//! Mirror path: `${XDG_STATE_HOME:-$HOME/.local/state}/solar/lock_clock.json`
//! Watched live by `blaze-lock`, `ii-p3drovfx`, `end4-pC`, and `Caelestia` without restarting shells.

use crate::config::SolarConfig;
use serde::{Deserialize, Serialize};
use std::ffi::CString;
use std::fs::File;
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::io::FromRawFd;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

pub const VALID_LOCK_CLOCK_STYLES: &[&str] =
    &["classic", "dynamic", "small", "overlap", "inflate", "puff", "liquid", "frosted"];

pub const MAX_CLOCK_FONT_BYTES: u64 = 16 * 1024 * 1024;

const SYSTEM_FONT_ROOTS: &[&str] = &["/usr/share/fonts", "/usr/local/share/fonts"];

#[cfg(target_arch = "aarch64")]
const O_DIRECTORY_LINUX: i32 = 0o40000;
#[cfg(not(target_arch = "aarch64"))]
const O_DIRECTORY_LINUX: i32 = 0o200000;

#[cfg(target_arch = "aarch64")]
const O_NOFOLLOW_LINUX: i32 = 0o100000;
#[cfg(not(target_arch = "aarch64"))]
const O_NOFOLLOW_LINUX: i32 = 0o400000;

const O_CLOEXEC_LINUX: i32 = 0o2000000;
const O_NONBLOCK_LINUX: i32 = 0o4000;
const O_RDONLY_LINUX: i32 = 0;

extern "C" {
    fn open(pathname: *const std::ffi::c_char, flags: i32, ...) -> i32;
    fn openat(dirfd: i32, pathname: *const std::ffi::c_char, flags: i32, ...) -> i32;
    fn close(fd: i32) -> i32;
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LockClockStateMirror {
    pub style: String,
    #[serde(rename = "use24h")]
    pub use_24h: bool,
    pub custom_font: String,
}

pub fn normalize_clock_style(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "dynamic" => "dynamic",
        "small" => "small",
        "overlap" => "overlap",
        "inflate" => "inflate",
        "puff" => "puff",
        "liquid" => "liquid",
        "frosted" => "frosted",
        _ => "classic",
    }
}

pub fn solar_user_state_dir() -> PathBuf {
    if let Ok(state_home) = std::env::var("XDG_STATE_HOME") {
        if !state_home.trim().is_empty() {
            return PathBuf::from(state_home).join("solar");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            return PathBuf::from(home).join(".local/state/solar");
        }
    }
    crate::paths::get_solar_runtime_dir()
}

pub fn lock_clock_state_path() -> PathBuf {
    solar_user_state_dir().join("lock_clock.json")
}

pub fn read_system_clock_use_24h() -> bool {
    let Ok(out) = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "clock-format"])
        .output()
    else {
        return true;
    };
    if !out.status.success() {
        return true;
    }
    let val = String::from_utf8_lossy(&out.stdout)
        .trim()
        .trim_matches('\'')
        .trim_matches('"')
        .to_ascii_lowercase();
    val != "12h"
}

fn open_nofollow_under_root(root: &Path, rel: &Path) -> io::Result<File> {
    let root_parts: Vec<CString> = root
        .components()
        .filter_map(|c| match c {
            Component::Normal(os) => Some(CString::new(os.as_bytes())),
            _ => None,
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL byte in root path"))?;

    let rel_parts: Vec<CString> = rel
        .components()
        .map(|c| match c {
            Component::Normal(os) => CString::new(os.as_bytes())
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL byte in font path")),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid relative component in font path",
            )),
        })
        .collect::<io::Result<Vec<_>>>()?;

    if rel_parts.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "font path must point to a file",
        ));
    }

    let slash = CString::new("/").unwrap();
    let mut cur_fd = unsafe { open(slash.as_ptr(), O_RDONLY_LINUX | O_DIRECTORY_LINUX | O_CLOEXEC_LINUX) };
    if cur_fd < 0 {
        return Err(io::Error::last_os_error());
    }

    let dir_flags = O_RDONLY_LINUX | O_DIRECTORY_LINUX | O_NOFOLLOW_LINUX | O_CLOEXEC_LINUX;
    let file_flags = O_RDONLY_LINUX | O_NOFOLLOW_LINUX | O_NONBLOCK_LINUX | O_CLOEXEC_LINUX;

    for part in &root_parts {
        let nxt = unsafe { openat(cur_fd, part.as_ptr(), dir_flags) };
        if nxt < 0 {
            let err = io::Error::last_os_error();
            unsafe { close(cur_fd) };
            return Err(err);
        }
        unsafe { close(cur_fd) };
        cur_fd = nxt;
    }

    for (idx, part) in rel_parts.iter().enumerate() {
        let is_last = idx + 1 == rel_parts.len();
        let nxt = unsafe { openat(cur_fd, part.as_ptr(), if is_last { file_flags } else { dir_flags }) };
        if nxt < 0 {
            let err = io::Error::last_os_error();
            unsafe { close(cur_fd) };
            return Err(err);
        }
        unsafe { close(cur_fd) };
        cur_fd = nxt;
    }

    Ok(unsafe { File::from_raw_fd(cur_fd) })
}

fn font_content_tag(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{:08x}", (hash >> 32) ^ (hash & 0xffff_ffff))
}

fn prune_managed_clock_fonts(state_dir: &Path, keep_name: Option<&str>) -> io::Result<()> {
    let rd = match std::fs::read_dir(state_dir) {
        Ok(r) => r,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for entry in rd.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !name_str.starts_with("custom-clock-font") {
            continue;
        }
        if keep_name.is_some_and(|k| k == name_str) {
            continue;
        }
        let _ = std::fs::remove_file(entry.path());
    }
    Ok(())
}

fn detect_font_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 4 {
        return None;
    }
    match &bytes[..4] {
        b"\x00\x01\x00\x00" | b"true" | b"ttcf" => Some("ttf"),
        b"OTTO" => Some("otf"),
        _ => None,
    }
}

pub fn validate_and_install_user_clock_font(
    src: &Path,
    state_dir: &Path,
    home_dir: &Path,
) -> io::Result<PathBuf> {
    if !src.is_absolute()
        || src
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Font path must be clean and absolute",
        ));
    }

    let mut allowed_roots = vec![home_dir.to_path_buf()];
    for sys in SYSTEM_FONT_ROOTS {
        allowed_roots.push(PathBuf::from(sys));
    }

    let matched = allowed_roots.iter().find_map(|root| {
        src.strip_prefix(root)
            .ok()
            .filter(|rel| !rel.as_os_str().is_empty())
            .map(|rel| (root.as_path(), rel))
    });

    let (chosen_root, rel) = matched.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Font must reside inside user home directory or system fonts",
        )
    })?;

    let file = open_nofollow_under_root(chosen_root, rel)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Font path is not a regular file",
        ));
    }
    if meta.len() == 0 || meta.len() > MAX_CLOCK_FONT_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Font file size must be between 1 byte and 16 MiB",
        ));
    }

    let mut data = Vec::with_capacity(meta.len().min(MAX_CLOCK_FONT_BYTES) as usize);
    file.take(MAX_CLOCK_FONT_BYTES + 1).read_to_end(&mut data)?;
    if data.is_empty() || (data.len() as u64) > MAX_CLOCK_FONT_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Font file exceeds 16 MiB limit",
        ));
    }

    let ext = detect_font_extension(&data).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "Unsupported font format (only valid .ttf or .otf fonts are supported)",
        )
    })?;

    std::fs::create_dir_all(state_dir)?;
    let tag = font_content_tag(&data);
    let dest_name = format!("custom-clock-font-{tag}.{ext}");
    let dest = state_dir.join(&dest_name);
    crate::persistence::atomic_write(&dest, &data)?;
    prune_managed_clock_fonts(state_dir, Some(&dest_name))?;
    Ok(dest)
}

pub fn remove_user_clock_font(state_dir: &Path) -> io::Result<()> {
    prune_managed_clock_fonts(state_dir, None)
}

pub fn write_lock_clock_state_to_path(
    path: &Path,
    style: &str,
    use_24h: bool,
    custom_font: &str,
) -> io::Result<()> {
    let payload = LockClockStateMirror {
        style: normalize_clock_style(style).to_string(),
        use_24h,
        custom_font: custom_font.trim().to_string(),
    };
    let json = serde_json::to_string_pretty(&payload).map_err(io::Error::other)?;
    crate::persistence::atomic_write(path, format!("{json}\n").as_bytes())
}

pub fn write_lock_clock_state(
    cfg: &SolarConfig,
    use_24h_override: Option<bool>,
) -> io::Result<PathBuf> {
    let path = lock_clock_state_path();
    let use_24h = use_24h_override.unwrap_or_else(read_system_clock_use_24h);
    write_lock_clock_state_to_path(&path, &cfg.lock.clock_style, use_24h, &cfg.lock.clock_custom_font)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn normalize_clock_style_maps_all_six_and_falls_back_to_classic() {
        assert_eq!(normalize_clock_style("classic"), "classic");
        assert_eq!(normalize_clock_style("DYNAMIC"), "dynamic");
        assert_eq!(normalize_clock_style("  Small "), "small");
        assert_eq!(normalize_clock_style("overlap"), "overlap");
        assert_eq!(normalize_clock_style("Inflate"), "inflate");
        assert_eq!(normalize_clock_style("puff"), "puff");
        assert_eq!(normalize_clock_style("Liquid"), "liquid");
        assert_eq!(normalize_clock_style("FROSTED"), "frosted");
        assert_eq!(normalize_clock_style("unknown"), "classic");
        assert_eq!(normalize_clock_style(""), "classic");
    }

    #[test]
    fn validate_and_install_user_clock_font_accepts_ttf_and_otf_and_replaces_stale() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let state = tmp.path().join("state");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&state).unwrap();

        let ttf = home.join("Custom.ttf");
        let mut ttf_bytes = vec![0x00u8, 0x01, 0x00, 0x00];
        ttf_bytes.extend_from_slice(&[0u8; 512]);
        std::fs::write(&ttf, &ttf_bytes).unwrap();

        let installed_ttf = validate_and_install_user_clock_font(&ttf, &state, &home).unwrap();
        assert!(installed_ttf.file_name().unwrap().to_string_lossy().starts_with("custom-clock-font-"));
        assert_eq!(installed_ttf.extension().and_then(|e| e.to_str()), Some("ttf"));
        assert_eq!(std::fs::read(&installed_ttf).unwrap(), ttf_bytes);

        // Replacing with a DIFFERENT .ttf must produce a new path so long-lived Quickshell FontLoader reloads
        let ttf2 = home.join("Custom2.ttf");
        let mut ttf2_bytes = vec![0x00u8, 0x01, 0x00, 0x00];
        ttf2_bytes.extend_from_slice(&[0xABu8; 512]);
        std::fs::write(&ttf2, &ttf2_bytes).unwrap();
        let installed_ttf2 = validate_and_install_user_clock_font(&ttf2, &state, &home).unwrap();
        assert_ne!(installed_ttf2, installed_ttf, "new .ttf bytes must produce distinct managed filename");
        assert!(!installed_ttf.exists(), "previous managed .ttf should be pruned");

        let otf = home.join("Custom.otf");
        let mut otf_bytes = b"OTTO".to_vec();
        otf_bytes.extend_from_slice(&[0u8; 512]);
        std::fs::write(&otf, &otf_bytes).unwrap();

        let installed_otf = validate_and_install_user_clock_font(&otf, &state, &home).unwrap();
        assert_eq!(installed_otf.extension().and_then(|e| e.to_str()), Some("otf"));
        assert!(!installed_ttf2.exists(), "stale .ttf should be removed");

        remove_user_clock_font(&state).unwrap();
        assert!(!installed_otf.exists());
    }

    #[test]
    fn validate_and_install_user_clock_font_rejects_symlinks_bad_magic_outside_and_oversize() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let state = tmp.path().join("state");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&state).unwrap();

        let valid = home.join("real.ttf");
        std::fs::write(&valid, [0x00u8, 0x01, 0x00, 0x00, 0x10, 0x20]).unwrap();

        // 1. Direct symlink rejected
        let link = home.join("link.ttf");
        symlink(&valid, &link).unwrap();
        assert!(validate_and_install_user_clock_font(&link, &state, &home).is_err());

        // 2. Parent directory symlink rejected
        let real_sub = home.join("real_sub");
        std::fs::create_dir_all(&real_sub).unwrap();
        std::fs::write(real_sub.join("inside.ttf"), [0x00u8, 0x01, 0x00, 0x00, 1, 2]).unwrap();
        let link_dir = home.join("link_sub");
        symlink(&real_sub, &link_dir).unwrap();
        assert!(validate_and_install_user_clock_font(&link_dir.join("inside.ttf"), &state, &home).is_err());

        // 3. Invalid magic bytes rejected
        let png = home.join("not_a_font.ttf");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\nfake").unwrap();
        assert!(validate_and_install_user_clock_font(&png, &state, &home).is_err());

        // 4. Outside home rejected
        let outside = tmp.path().join("outside.ttf");
        std::fs::write(&outside, [0x00u8, 0x01, 0x00, 0x00, 1, 2]).unwrap();
        assert!(validate_and_install_user_clock_font(&outside, &state, &home).is_err());

        // 5. Empty rejected
        let empty = home.join("empty.ttf");
        std::fs::write(&empty, b"").unwrap();
        assert!(validate_and_install_user_clock_font(&empty, &state, &home).is_err());

        // 6. Oversize (> 16 MiB) rejected
        let big = home.join("big.ttf");
        let big_file = std::fs::File::create(&big).unwrap();
        use std::io::Write;
        (&big_file).write_all(&[0x00u8, 0x01, 0x00, 0x00]).unwrap();
        big_file.set_len(MAX_CLOCK_FONT_BYTES + 1024).unwrap();
        assert!(validate_and_install_user_clock_font(&big, &state, &home).is_err());

        // 7. FIFO rejected immediately without blocking (O_NONBLOCK)
        let fifo = home.join("trap.ttf");
        let status = std::process::Command::new("mkfifo").arg(&fifo).status().unwrap();
        assert!(status.success());
        assert!(validate_and_install_user_clock_font(&fifo, &state, &home).is_err());
    }

    #[test]
    fn write_lock_clock_state_writes_expected_camel_case_json_and_legacy_lock_toml_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        let json_path = tmp.path().join("lock_clock.json");
        write_lock_clock_state_to_path(&json_path, "INFLATE", false, "/tmp/custom.ttf").unwrap();
        let raw = std::fs::read_to_string(&json_path).unwrap();
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["style"], "inflate");
        assert_eq!(v["use24h"], false);
        assert_eq!(v["customFont"], "/tmp/custom.ttf");

        let legacy_toml = "[lock]\nstyle = \"auto\"\nblur_wallpaper = true\n";
        let cfg: SolarConfig = toml::from_str(legacy_toml).unwrap();
        assert_eq!(cfg.lock.clock_style, "classic");
        assert_eq!(cfg.lock.clock_custom_font, "");
    }
}
