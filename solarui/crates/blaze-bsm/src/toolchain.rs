//! Pinned `reims-vgpu` + `qemu-reims-vgpu` + `reims-ctl` Linux toolchain manager.
//!
//! Never runs automatically during tests or OS boot; strictly user-triggered.
//! Bundles the 4 Linux-applicable WSM patches via `include_str!` for optional source builds.

use crate::BsmPaths;
use anyhow::{bail, Result};
#[cfg(target_arch = "x86_64")]
use anyhow::Context;
use serde::{Deserialize, Serialize};
#[cfg(target_arch = "x86_64")]
use solar_common::sha256::sha256_file;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Component, Path, PathBuf};
#[cfg(target_arch = "x86_64")]
use std::process::Command;

/// Pinned upstream release tag from `steelbrain/reims-vgpu`.
pub const REIMS_VGPU_RELEASE_TAG: &str = "2026-12-14.9260837";

/// Prebuilt Linux x86_64 release archive URL.
pub const REIMS_VGPU_LINUX_X86_64_URL: &str =
    "https://github.com/steelbrain/reims-vgpu/releases/download/2026-12-14.9260837/reims-vgpu-2026-12-14.9260837-linux-x86_64.tar.gz";

/// Verified SHA-256 digest from upstream `SHA256SUMS`.
pub const REIMS_VGPU_LINUX_X86_64_SHA256: &str =
    "d0ef3be8351bebc5f0cbc8c19289409cf3cb21d3288d8d588042bcc65a5d2e0c";

/// Bundled Linux-applicable WSM patches (Apache-2.0 / GPL-2.0-or-later upstream).
pub const PATCH_QEMU_VNC_LATENCY: &str =
    include_str!("../data/patches/qemu-vnc-and-display-latency.patch");
pub const PATCH_QEMU_USB_KBD_1MS: &str = include_str!("../data/patches/qemu-usb-kbd-1ms.patch");
pub const PATCH_REIMS_HEADLESS_MODE: &str =
    include_str!("../data/patches/reims-vgpu-headless-mode.patch");
pub const PATCH_METAL2VULKAN_VK_INCOMPLETE: &str =
    include_str!("../data/patches/metal2vulkan-vk-incomplete.patch");

/// Bundled third-party attribution notices.
pub const THIRD_PARTY_NOTICES: &str = include_str!("../data/notices/THIRD_PARTY_NOTICES.md");
pub const WSM_NOTICE: &str = include_str!("../data/notices/WSM-NOTICE.txt");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolchainStatus {
    pub complete: bool,
    pub source: String,
    pub release_tag: String,
    pub reims_ctl: Option<PathBuf>,
    pub reims_util: Option<PathBuf>,
    pub qemu_system_x86_64: Option<PathBuf>,
    pub qemu_img: Option<PathBuf>,
}

fn find_first_existing(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find(|p| p.is_file()).cloned()
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let pv = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&pv) {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn find_file_recursive(root: &Path, filename: &str, max_depth: usize) -> Option<PathBuf> {
    if !root.is_dir() {
        return None;
    }
    for entry in walkdir::WalkDir::new(root)
        .max_depth(max_depth)
        .into_iter()
        .flatten()
    {
        if entry.file_type().is_file() && entry.file_name() == filename {
            return Some(entry.into_path());
        }
    }
    None
}

/// Discovers `reims-ctl`, `reims-util`, `qemu-system-x86_64`, and `qemu-img` in BSM's isolated
/// toolchain directory first, falling back to standard user locations and `$PATH`.
pub fn inspect_toolchain(paths: &BsmPaths) -> ToolchainStatus {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let tc_bin = paths.toolchain_dir.join("bin");
    let tc_cur = paths.toolchain_dir.join("current");

    let mut ctl_cands = vec![tc_bin.join("reims-ctl"), tc_cur.join("bin/reims-ctl")];
    let mut util_cands = vec![tc_bin.join("reims-util"), tc_cur.join("bin/reims-util")];
    let mut qemu_cands = vec![
        tc_bin.join("qemu-system-x86_64"),
        tc_cur.join("qemu/bin/qemu-system-x86_64"),
        tc_cur.join("bin/qemu-system-x86_64"),
    ];
    let mut img_cands = vec![
        tc_bin.join("qemu-img"),
        tc_cur.join("qemu/bin/qemu-img"),
        tc_cur.join("bin/qemu-img"),
    ];

    if let Some(ref h) = home {
        ctl_cands.push(h.join(".cargo/bin/reims-ctl"));
        util_cands.push(h.join(".cargo/bin/reims-util"));
        qemu_cands.push(h.join(".local/share/reims-ctl/qemu/current/bin/qemu-system-x86_64"));
        img_cands.push(h.join(".local/share/reims-ctl/qemu/current/bin/qemu-img"));
    }

    let reims_ctl = find_first_existing(&ctl_cands)
        .or_else(|| find_file_recursive(&tc_cur, "reims-ctl", 4))
        .or_else(|| find_in_path("reims-ctl"));
    let reims_util = find_first_existing(&util_cands)
        .or_else(|| find_file_recursive(&tc_cur, "reims-util", 4))
        .or_else(|| find_in_path("reims-util"));
    let qemu_system_x86_64 = find_first_existing(&qemu_cands)
        .or_else(|| find_file_recursive(&tc_cur, "qemu-system-x86_64", 5))
        .or_else(|| find_in_path("qemu-system-x86_64"));
    let qemu_img = find_first_existing(&img_cands)
        .or_else(|| find_file_recursive(&tc_cur, "qemu-img", 5))
        .or_else(|| find_in_path("qemu-img"));

    let complete = reims_ctl.is_some() && qemu_system_x86_64.is_some() && qemu_img.is_some();
    let source = if reims_ctl
        .as_ref()
        .is_some_and(|p| p.starts_with(&paths.toolchain_dir))
    {
        format!("bsm-toolchain ({REIMS_VGPU_RELEASE_TAG})")
    } else if complete {
        "system/user-installed".to_string()
    } else {
        "not-installed".to_string()
    };

    ToolchainStatus {
        complete,
        source,
        release_tag: REIMS_VGPU_RELEASE_TAG.to_string(),
        reims_ctl,
        reims_util,
        qemu_system_x86_64,
        qemu_img,
    }
}

/// Validates a `tar -tvzf` verbose listing to block absolute paths, `..` traversal,
/// device nodes/FIFOs, and symlinks/hardlinks with absolute or `..` targets.
pub fn verify_tar_entries_safe(listing: &str) -> Result<()> {
    fn check_rel_path(label: &str, p: &str, raw: &str) -> Result<()> {
        if p.is_empty() {
            bail!("Refusing archive with empty {label} in entry: '{raw}'");
        }
        if p.starts_with('/') {
            bail!("Refusing archive with absolute {label}: '{p}'");
        }
        for comp in Path::new(p).components() {
            match comp {
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    bail!("Refusing archive with unsafe {label}: '{p}'");
                }
                _ => {}
            }
        }
        Ok(())
    }

    for raw in listing.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        // GNU `tar -tvzf` lines begin with a file-type char + 9 permission chars (e.g. `-rwxr-xr-x`).
        let first = line.as_bytes()[0];
        let is_verbose = line.len() >= 10
            && matches!(first, b'-' | b'd' | b'l' | b'h' | b'b' | b'c' | b'p' | b's')
            && line.as_bytes()[1..10]
                .iter()
                .all(|b| matches!(b, b'r' | b'w' | b'x' | b's' | b'S' | b't' | b'T' | b'-'));

        if is_verbose {
            if matches!(first, b'b' | b'c' | b'p' | b's') {
                bail!("Refusing archive with special device/FIFO/socket entry: '{line}'");
            }
            // Verbose format: <perms> <owner/group> <size> <YYYY-MM-DD> <HH:MM[:SS]> <path>[ -> <target>| link to <target>]
            let mut payload = line;
            for _ in 0..5 {
                payload = payload.trim_start();
                let Some(ws) = payload.find(char::is_whitespace) else {
                    bail!("Refusing archive with malformed verbose tar entry: '{line}'");
                };
                payload = &payload[ws..];
            }
            let payload = payload.trim_start();
            if first == b'l' {
                let Some((entry_path, target)) = payload.split_once(" -> ") else {
                    bail!("Refusing archive with malformed symlink entry: '{line}'");
                };
                check_rel_path("symlink path", entry_path.trim(), line)?;
                check_rel_path("symlink target", target.trim(), line)?;
            } else if first == b'h' {
                let Some((entry_path, target)) = payload.split_once(" link to ") else {
                    bail!("Refusing archive with malformed hardlink entry: '{line}'");
                };
                check_rel_path("hardlink path", entry_path.trim(), line)?;
                check_rel_path("hardlink target", target.trim(), line)?;
            } else {
                check_rel_path("path entry", payload, line)?;
            }
        } else {
            // Fallback for plain `tar -tzf` style entries.
            check_rel_path("path entry", line, line)?;
        }
    }
    Ok(())
}

/// Ensures the host architecture supports x86_64 KVM macOS virtualization (`reims-vgpu`).
pub fn ensure_x86_64_host_arch(arch: &str) -> Result<()> {
    if arch == "x86_64" {
        Ok(())
    } else {
        bail!(
            "UNSUPPORTED_HOST_ARCH_FOR_KVM_MACOS: Portadora macOS (BSM / reims-vgpu) requires an x86_64 KVM host (current arch: {arch})"
        )
    }
}

/// Downloads, SHA-256 verifies, safely extracts, and promotes the pinned `reims-vgpu` Linux archive.
pub fn install_prebuilt_toolchain<F>(paths: &BsmPaths, mut on_progress: F) -> Result<ToolchainStatus>
where
    F: FnMut(&str),
{
    ensure_x86_64_host_arch(std::env::consts::ARCH)?;
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (paths, &mut on_progress);
        unreachable!("ensure_x86_64_host_arch blocks non-x86_64 hosts")
    }

    #[cfg(target_arch = "x86_64")]
    {
    crate::require_non_root().map_err(|e| anyhow::anyhow!(e))?;
    paths.ensure_dirs()?;

    let dl_dir = paths.cache_dir.join("downloads");
    fs::create_dir_all(&dl_dir)?;
    let archive = dl_dir.join(format!("reims-vgpu-{REIMS_VGPU_RELEASE_TAG}-linux-x86_64.tar.gz"));

    on_progress("Downloading pinned reims-vgpu Linux x86_64 archive...");
    let status = Command::new("curl")
        .args([
            "--fail",
            "--location",
            "--retry",
            "3",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--output",
        ])
        .arg(&archive)
        .arg(REIMS_VGPU_LINUX_X86_64_URL)
        .status()
        .context("failed to run curl")?;
    if !status.success() {
        let _ = fs::remove_file(&archive);
        bail!("curl failed downloading reims-vgpu archive (exit {status})");
    }

    on_progress("Verifying SHA-256 checksum...");
    let actual_hex = sha256_file(&archive).context("failed to hash downloaded archive")?;
    if !actual_hex.eq_ignore_ascii_case(REIMS_VGPU_LINUX_X86_64_SHA256) {
        let _ = fs::remove_file(&archive);
        bail!(
            "SHA-256 mismatch for reims-vgpu archive: expected {REIMS_VGPU_LINUX_X86_64_SHA256}, got {actual_hex}"
        );
    }

    on_progress("Checking archive entries for path safety...");
    let list_out = Command::new("tar")
        .args(["-tvzf"])
        .arg(&archive)
        .output()
        .context("failed to list tar archive")?;
    if !list_out.status.success() {
        bail!("tar failed listing archive contents");
    }
    verify_tar_entries_safe(&String::from_utf8_lossy(&list_out.stdout))?;

    let stage_dir = paths.toolchain_dir.join("stage");
    if stage_dir.exists() {
        fs::remove_dir_all(&stage_dir)?;
    }
    fs::create_dir_all(&stage_dir)?;

    on_progress("Extracting archive into isolated BSM toolchain...");
    let ex_status = Command::new("tar")
        .args(["-xzf"])
        .arg(&archive)
        .arg("-C")
        .arg(&stage_dir)
        .arg("--no-same-owner")
        .arg("--no-same-permissions")
        .status()
        .context("failed to extract tar archive")?;
    if !ex_status.success() {
        let _ = fs::remove_dir_all(&stage_dir);
        bail!("tar extraction failed (exit {ex_status})");
    }

    let current_dir = paths.toolchain_dir.join("current");
    let prev_dir = paths.toolchain_dir.join("previous");
    if prev_dir.exists() {
        let _ = fs::remove_dir_all(&prev_dir);
    }
    if current_dir.exists() {
        fs::rename(&current_dir, &prev_dir)?;
    }
    fs::rename(&stage_dir, &current_dir)?;

    let bin_dir = paths.toolchain_dir.join("bin");
    fs::create_dir_all(&bin_dir)?;
    for bin_name in ["reims-ctl", "reims-util", "qemu-system-x86_64", "qemu-img"] {
        if let Some(found) = find_file_recursive(&current_dir, bin_name, 5) {
            let link = bin_dir.join(bin_name);
            let _ = fs::remove_file(&link);
            symlink(&found, &link)?;
        }
    }

    // If the archive ships a `qemu/` tree, expose it at reims-ctl's expected path inside BSM's
    // isolated XDG_DATA_HOME so `reims-ctl` finds our pinned QEMU without touching ~/.local/share/reims-ctl.
    let qemu_tree = current_dir.join("qemu");
    if qemu_tree.is_dir() {
        let expected_parent = paths.reims_data_home().join("reims-ctl/qemu");
        fs::create_dir_all(&expected_parent)?;
        let expected_link = expected_parent.join("current");
        let _ = fs::remove_file(&expected_link);
        symlink(&qemu_tree, &expected_link)?;
    }

    // Write bundled notices alongside installed toolchain for GPL/Apache compliance.
    let notice_dir = paths.toolchain_dir.join("licenses");
    fs::create_dir_all(&notice_dir)?;
    fs::write(notice_dir.join("THIRD_PARTY_NOTICES.md"), THIRD_PARTY_NOTICES)?;
    fs::write(notice_dir.join("WSM-NOTICE.txt"), WSM_NOTICE)?;

    let _ = ensure_compat_lib_dir(paths);

    on_progress("Toolchain installation complete.");
    Ok(inspect_toolchain(paths))
    }
}

/// Creates a user-scoped `compat-lib` directory under `paths.toolchain_dir` bridging Debian/Ubuntu
/// SONAME differences on Fedora (e.g. `libbz2.so.1.0 -> /usr/lib64/libbz2.so.1`) without touching
/// any system directory or requiring root privileges.
pub fn ensure_compat_lib_dir(paths: &BsmPaths) -> Option<PathBuf> {
    let dir = paths.toolchain_dir.join("compat-lib");
    fs::create_dir_all(&dir).ok()?;
    let target_soname = dir.join("libbz2.so.1.0");
    let sys_missing = !Path::new("/usr/lib64/libbz2.so.1.0").exists();
    let sys_fedora = Path::new("/usr/lib64/libbz2.so.1");
    if sys_missing && sys_fedora.exists() && !target_soname.exists() {
        let _ = fs::remove_file(&target_soname);
        let _ = symlink(sys_fedora, &target_soname);
    }
    if dir.is_dir() {
        Some(dir)
    } else {
        None
    }
}

/// Prepends BSM's user-scoped `compat-lib` directory to `LD_LIBRARY_PATH` when available.
pub fn compat_ld_library_path(paths: &BsmPaths) -> Option<std::ffi::OsString> {
    let dir = ensure_compat_lib_dir(paths)?;
    let mut entries = vec![dir];
    if let Some(existing) = std::env::var_os("LD_LIBRARY_PATH") {
        entries.extend(std::env::split_paths(&existing));
    }
    std::env::join_paths(entries).ok()
}

/// Exports the 4 bundled Linux-applicable WSM patches into `paths.toolchain_dir/patches`
/// and prints/returns the deterministic build script path for building patched `reims-vgpu` from source.
pub fn stage_patched_source_build(paths: &BsmPaths) -> Result<PathBuf> {
    ensure_x86_64_host_arch(std::env::consts::ARCH)?;
    paths.ensure_dirs()?;
    let patch_dir = paths.toolchain_dir.join("patches");
    fs::create_dir_all(&patch_dir)?;
    fs::write(
        patch_dir.join("qemu-vnc-and-display-latency.patch"),
        PATCH_QEMU_VNC_LATENCY,
    )?;
    fs::write(
        patch_dir.join("qemu-usb-kbd-1ms.patch"),
        PATCH_QEMU_USB_KBD_1MS,
    )?;
    fs::write(
        patch_dir.join("reims-vgpu-headless-mode.patch"),
        PATCH_REIMS_HEADLESS_MODE,
    )?;
    fs::write(
        patch_dir.join("metal2vulkan-vk-incomplete.patch"),
        PATCH_METAL2VULKAN_VK_INCOMPLETE,
    )?;

    let script_path = paths.toolchain_dir.join("build-patched-reims.sh");
    let script = r#"#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")" && pwd)"
SRC="$ROOT/src/reims-vgpu"
mkdir -p "$ROOT/src"
if [ ! -d "$SRC/.git" ]; then
  git clone --depth 1 https://github.com/steelbrain/reims-vgpu.git "$SRC"
fi
if [ -d "$SRC/crates/reims-vgpu" ]; then
  (cd "$SRC" && git apply --check "$ROOT/patches/reims-vgpu-headless-mode.patch" && git apply "$ROOT/patches/reims-vgpu-headless-mode.patch") || true
fi
XDG_DATA_HOME="$ROOT/data" XDG_CACHE_HOME="$ROOT/cache" CARGO_INSTALL_ROOT="$ROOT" \
  bash "$SRC/scripts/install-ctl.sh" --yes
"#;
    fs::write(&script_path, script)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script_path, fs::Permissions::from_mode(0o755))?;
    }
    Ok(script_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tar_traversal_guard_blocks_unsafe_entries() {
        assert!(verify_tar_entries_safe("reims-ctl\nbin/qemu-img\n./lib/foo.so\n").is_ok());
        assert!(verify_tar_entries_safe("../escape\n").is_err());
        assert!(verify_tar_entries_safe("bin/../../etc/passwd\n").is_err());
        assert!(verify_tar_entries_safe("/usr/bin/evil\n").is_err());
    }

    #[test]
    fn tar_traversal_guard_blocks_malicious_links_and_devices() {
        let safe_verbose = "\
drwxr-xr-x root/root     0 2026-12-14 10:00 pkg/\n\
-rwxr-xr-x root/root 12345 2026-12-14 10:00 pkg/bin/reims-ctl\n\
lrwxrwxrwx root/root     0 2026-12-14 10:00 pkg/lib/libfoo.so -> libfoo.so.1\n\
hrw-r--r-- root/root     0 2026-12-14 10:00 pkg/share/a link to pkg/share/b\n";
        assert!(verify_tar_entries_safe(safe_verbose).is_ok());

        let bad_sym_abs = "lrwxrwxrwx root/root 0 2026-12-14 10:00 pkg/evil -> /etc/passwd\n";
        assert!(verify_tar_entries_safe(bad_sym_abs).is_err());

        let bad_sym_rel = "lrwxrwxrwx root/root 0 2026-12-14 10:00 pkg/evil -> ../../.ssh/id_rsa\n";
        assert!(verify_tar_entries_safe(bad_sym_rel).is_err());

        let bad_hard_abs = "hrw-r--r-- root/root 0 2026-12-14 10:00 pkg/evil link to /etc/shadow\n";
        assert!(verify_tar_entries_safe(bad_hard_abs).is_err());

        let bad_hard_rel = "hrw-r--r-- root/root 0 2026-12-14 10:00 pkg/evil link to ../outside\n";
        assert!(verify_tar_entries_safe(bad_hard_rel).is_err());

        let bad_dev = "crw-rw-rw- root/root 1,3 2026-12-14 10:00 pkg/null\n";
        assert!(verify_tar_entries_safe(bad_dev).is_err());
    }

    #[test]
    fn stage_patched_build_writes_all_patches() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = BsmPaths::from_roots(
            tmp.path().join("data"),
            tmp.path().join("cache"),
            tmp.path().join("config"),
            tmp.path().join("run"),
        );
        #[cfg(target_arch = "x86_64")]
        {
            let script = stage_patched_source_build(&paths).unwrap();
            assert!(script.is_file());
            assert!(paths
                .toolchain_dir
                .join("patches/qemu-vnc-and-display-latency.patch")
                .is_file());
            assert!(paths
                .toolchain_dir
                .join("patches/reims-vgpu-headless-mode.patch")
                .is_file());
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            let err = stage_patched_source_build(&paths).unwrap_err();
            assert!(err.to_string().contains("UNSUPPORTED_HOST_ARCH_FOR_KVM_MACOS"));
        }
    }

    #[test]
    fn ensure_x86_64_host_arch_allows_x86_64_and_blocks_aarch64() {
        assert!(ensure_x86_64_host_arch("x86_64").is_ok());
        let err = ensure_x86_64_host_arch("aarch64").unwrap_err();
        assert!(
            err.to_string()
                .contains("UNSUPPORTED_HOST_ARCH_FOR_KVM_MACOS"),
            "unexpected err: {err}"
        );
    }
}
