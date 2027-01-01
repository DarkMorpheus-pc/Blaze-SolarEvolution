//! macOS application registry, pure-Rust `.icns -> .png` extractor, XDG `.desktop`
//! synchronization, and `.dmg` / `.pkg` / `.zip` guest installer.

use crate::guest_scripts::{guest_shell_quote, INSTALL_SH};
use crate::BsmPaths;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use solar_common::persistence::atomic_write;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const DESKTOP_PREFIX: &str = "bsm-app-";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MacAppEntry {
    pub bundle_id: String,
    pub name: String,
    pub path: String,
    pub is_system: bool,
    pub icon_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AppRegistry {
    pub installed: Vec<MacAppEntry>,
}

impl AppRegistry {
    pub fn load(paths: &BsmPaths) -> Self {
        let Ok(raw) = fs::read_to_string(&paths.apps_file) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self, paths: &BsmPaths) -> Result<()> {
        let json = serde_json::to_vec_pretty(self)?;
        atomic_write(&paths.apps_file, &json)?;
        Ok(())
    }

    pub fn upsert(&mut self, entry: MacAppEntry) {
        if let Some(existing) = self
            .installed
            .iter_mut()
            .find(|a| a.bundle_id == entry.bundle_id)
        {
            *existing = entry;
        } else {
            self.installed.push(entry);
        }
    }

    pub fn remove(&mut self, bundle_id: &str) -> bool {
        let before = self.installed.len();
        self.installed.retain(|a| a.bundle_id != bundle_id);
        self.installed.len() != before
    }

    /// Returns installed apps combined with built-in macOS system apps (deduplicated by `bundle_id`).
    pub fn merged_catalog(&self) -> Vec<MacAppEntry> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for a in &self.installed {
            if seen.insert(a.bundle_id.clone()) {
                out.push(a.clone());
            }
        }
        for s in system_apps_catalog() {
            if seen.insert(s.bundle_id.clone()) {
                out.push(s);
            }
        }
        out
    }
}

/// Core built-in macOS applications exposed immediately once the runtime is ready.
pub fn system_apps_catalog() -> Vec<MacAppEntry> {
    let items = [
        ("com.apple.finder", "Finder", "/System/Library/CoreServices/Finder.app"),
        ("com.apple.Safari", "Safari", "/Applications/Safari.app"),
        ("com.apple.Terminal", "Terminal", "/System/Applications/Utilities/Terminal.app"),
        ("com.apple.systempreferences", "System Settings", "/System/Applications/System Settings.app"),
        ("com.apple.ActivityMonitor", "Activity Monitor", "/System/Applications/Utilities/Activity Monitor.app"),
        ("com.apple.Console", "Console", "/System/Applications/Utilities/Console.app"),
        ("com.apple.DiskUtility", "Disk Utility", "/System/Applications/Utilities/Disk Utility.app"),
        ("com.apple.calculator", "Calculator", "/System/Applications/Calculator.app"),
        ("com.apple.Notes", "Notes", "/System/Applications/Notes.app"),
        ("com.apple.Preview", "Preview", "/System/Applications/Preview.app"),
        ("com.apple.TextEdit", "TextEdit", "/System/Applications/TextEdit.app"),
        ("com.apple.dt.Xcode", "Xcode", "/Applications/Xcode.app"),
        ("com.apple.iphonesimulator", "iOS Simulator", "/Applications/Xcode.app/Contents/Developer/Applications/Simulator.app"),
        ("com.apple.AppStore", "App Store", "/System/Applications/App Store.app"),
        ("com.apple.garageband10", "GarageBand", "/Applications/GarageBand.app"),
    ];
    items
        .into_iter()
        .map(|(bundle_id, name, path)| MacAppEntry {
            bundle_id: bundle_id.to_string(),
            name: name.to_string(),
            path: path.to_string(),
            is_system: true,
            icon_path: None,
        })
        .collect()
}

/// Pure-Rust `.icns` parser extracting the highest-priority PNG chunk
/// (`ic08` 256px > `ic09` 512px > `ic07` 128px > `ic10` 1024px).
pub fn extract_icns_best_png(icns_bytes: &[u8]) -> Option<Vec<u8>> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if icns_bytes.len() < 8 || &icns_bytes[0..4] != b"icns" {
        return None;
    }
    let mut pos = 8usize;
    let mut best_rank = -1i32;
    let mut best_png: Option<Vec<u8>> = None;

    while pos + 8 <= icns_bytes.len() {
        let tag = &icns_bytes[pos..pos + 4];
        let len = u32::from_be_bytes([
            icns_bytes[pos + 4],
            icns_bytes[pos + 5],
            icns_bytes[pos + 6],
            icns_bytes[pos + 7],
        ]) as usize;
        if len < 8 || pos.saturating_add(len) > icns_bytes.len() {
            break;
        }
        let payload = &icns_bytes[pos + 8..pos + len];
        if payload.len() > 8 && &payload[0..8] == PNG_SIG {
            let rank = match tag {
                b"ic08" => 4,
                b"ic09" => 3,
                b"ic07" => 2,
                b"ic10" => 1,
                _ => 0,
            };
            if rank > best_rank {
                best_rank = rank;
                best_png = Some(payload.to_vec());
            }
        }
        pos += len;
    }
    best_png
}

/// Produces a filesystem- and `app_id`-safe slug for a macOS bundle identifier.
pub fn app_slug(bundle_id: &str) -> String {
    let mut s = String::with_capacity(bundle_id.len());
    for ch in bundle_id.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            s.push(ch.to_ascii_lowercase());
        } else {
            s.push('_');
        }
    }
    if s.is_empty() {
        "macos_app".to_string()
    } else {
        s
    }
}

/// Writes `~/.local/share/applications/bsm-app-<slug>.desktop` entries for all supplied apps
/// and prunes stale `bsm-app-*.desktop` files without ever touching non-BSM desktop entries.
pub fn sync_desktop_entries(
    apps_dir: &Path,
    icons_dir: &Path,
    launcher_bin: &str,
    apps: &[MacAppEntry],
) -> Result<(usize, usize)> {
    fs::create_dir_all(apps_dir)?;
    let mut active_files = BTreeSet::new();
    let mut written = 0usize;

    for app in apps {
        let slug = app_slug(&app.bundle_id);
        let filename = format!("{DESKTOP_PREFIX}{slug}.desktop");
        let file_path = apps_dir.join(&filename);
        let icon_line = app
            .icon_path
            .as_ref()
            .filter(|p| p.is_file())
            .cloned()
            .or_else(|| {
                let cand = icons_dir.join(format!("{slug}.png"));
                cand.is_file().then_some(cand)
            })
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "blaze-bsm".to_string());

        let safe_name = app.name.replace(['\n', '\r'], " ");
        let safe_launcher = launcher_bin.replace(['\n', '\r'], "");
        let safe_icon = icon_line.replace(['\n', '\r'], "");
        let safe_bundle_id: String = app
            .bundle_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            .collect();
        if safe_bundle_id.is_empty() {
            continue;
        }
        let content = format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name={safe_name} (macOS)\n\
             Comment=macOS application via BSM (Portadora macOS)\n\
             Exec={safe_launcher} {safe_bundle_id} %U\n\
             Icon={safe_icon}\n\
             Terminal=false\n\
             Categories=BSM;macOS;\n\
             StartupWMClass=bsm-win-{slug}\n\
             X-BSM-BundleId={safe_bundle_id}\n",
        );
        atomic_write(&file_path, content.as_bytes())?;
        active_files.insert(filename);
        written += 1;
    }

    let mut pruned = 0usize;
    if let Ok(rd) = fs::read_dir(apps_dir) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(DESKTOP_PREFIX)
                && name.ends_with(".desktop")
                && !active_files.contains(&name)
            {
                if fs::remove_file(entry.path()).is_ok() {
                    pruned += 1;
                }
            }
        }
    }
    Ok((written, pruned))
}

/// Sanitizes an installer filename for remote SSH/SCP staging.
pub fn safe_remote_filename(path: &Path) -> String {
    let raw = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "package.dmg".to_string());
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() || cleaned.starts_with('.') {
        "package.dmg".to_string()
    } else {
        cleaned
    }
}

/// Copies a local `.dmg`, `.pkg`, `.mpkg`, `.zip`, or `.tgz` file into the running macOS guest
/// over SSH/SCP and executes the embedded `wsm-install.sh` helper.
pub fn install_package_file(
    paths: &BsmPaths,
    ssh_port: u16,
    local_file: &Path,
) -> Result<String> {
    crate::require_non_root().map_err(|e| anyhow::anyhow!(e))?;
    if !local_file.is_file() {
        bail!("Installer file not found: {}", local_file.display());
    }
    if !paths.ssh_key_path.is_file() {
        bail!("Runtime SSH key missing; complete macOS setup first.");
    }
    let remote_name = safe_remote_filename(local_file);
    let remote_dest = format!("~/Library/Caches/WSM/inbox/{remote_name}");

    let ssh_opts = [
        "-i",
        paths.ssh_key_path.to_str().context("non-UTF8 key path")?,
        "-o",
        "IdentitiesOnly=yes",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=no",
        "-o",
        "UserKnownHostsFile=/dev/null",
        "-o",
        "ConnectTimeout=10",
    ];
    let port_str = ssh_port.to_string();

    // Ensure staging dir & upload installer script.
    let init = Command::new("ssh")
        .args(ssh_opts)
        .args(["-p", &port_str, "wsm@127.0.0.1"])
        .arg("mkdir -p ~/Library/Caches/WSM/inbox && cat > ~/Library/Caches/WSM/wsm-install.sh && chmod +x ~/Library/Caches/WSM/wsm-install.sh")
        .stdin(std::process::Stdio::piped())
        .spawn()
        .context("failed to spawn ssh")?;
    let mut init = init;
    if let Some(mut stdin) = init.stdin.take() {
        use std::io::Write;
        stdin.write_all(INSTALL_SH.as_bytes())?;
    }
    if !init.wait()?.success() {
        bail!("failed to stage wsm-install.sh inside macOS guest");
    }

    let scp_status = Command::new("scp")
        .args(["-q", "-P", &port_str])
        .args(ssh_opts)
        .arg("--")
        .arg(local_file)
        .arg(format!("wsm@127.0.0.1:{remote_dest}"))
        .status()
        .context("failed to run scp")?;
    if !scp_status.success() {
        bail!("scp failed uploading installer (exit {scp_status})");
    }

    let run = Command::new("ssh")
        .args(ssh_opts)
        .args(["-p", &port_str, "wsm@127.0.0.1"])
        .arg(format!(
            "zsh \"$HOME/Library/Caches/WSM/wsm-install.sh\" \"$HOME/Library/Caches/WSM/inbox/\"{}",
            guest_shell_quote(&remote_name)
        ))
        .output()
        .context("failed to run guest installer")?;
    let stdout = String::from_utf8_lossy(&run.stdout).to_string();
    let stderr = String::from_utf8_lossy(&run.stderr).to_string();
    if !run.status.success() {
        bail!("guest installation failed: {stderr}\n{stdout}");
    }
    // Register any newly installed apps reported as `APP\t<bundle_id>\t<name>\t<path>`.
    let mut reg = AppRegistry::load(paths);
    let mut changed = false;
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("APP\t") {
            let cols: Vec<&str> = rest.split('\t').collect();
            if cols.len() >= 3 && !cols[0].is_empty() {
                reg.upsert(MacAppEntry {
                    bundle_id: cols[0].trim().to_string(),
                    name: cols[1].trim().to_string(),
                    path: cols[2].trim().to_string(),
                    is_system: false,
                    icon_path: None,
                });
                changed = true;
            }
        }
    }
    if changed {
        let _ = reg.save(paths);
    }
    Ok(stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_preferred_ic08_png_from_icns() {
        let mut icns = Vec::new();
        icns.extend_from_slice(b"icns");
        icns.extend_from_slice(&0u32.to_be_bytes()); // total len patched below

        let png128 = b"\x89PNG\r\n\x1a\n128DATA";
        icns.extend_from_slice(b"ic07");
        icns.extend_from_slice(&(8u32 + png128.len() as u32).to_be_bytes());
        icns.extend_from_slice(png128);

        let png256 = b"\x89PNG\r\n\x1a\n256DATA";
        icns.extend_from_slice(b"ic08");
        icns.extend_from_slice(&(8u32 + png256.len() as u32).to_be_bytes());
        icns.extend_from_slice(png256);

        let total = icns.len() as u32;
        icns[4..8].copy_from_slice(&total.to_be_bytes());

        assert_eq!(extract_icns_best_png(&icns).as_deref(), Some(png256.as_slice()));
        assert!(extract_icns_best_png(b"not-icns").is_none());
    }

    #[test]
    fn sync_desktop_entries_writes_and_prunes_only_bsm_files() {
        let tmp = tempfile::tempdir().unwrap();
        let apps_dir = tmp.path().join("applications");
        let icons_dir = tmp.path().join("icons");
        fs::create_dir_all(&apps_dir).unwrap();
        fs::create_dir_all(&icons_dir).unwrap();

        // Non-BSM file must survive.
        fs::write(apps_dir.join("firefox.desktop"), "[Desktop Entry]\nName=Firefox\n").unwrap();
        // Stale BSM file must be pruned.
        fs::write(apps_dir.join("bsm-app-com.old.app.desktop"), "stale").unwrap();

        let apps = vec![
            MacAppEntry {
                bundle_id: "com.apple.Safari".into(),
                name: "Safari".into(),
                path: "/Applications/Safari.app".into(),
                is_system: true,
                icon_path: None,
            },
            MacAppEntry {
                bundle_id: "com.evil.App\nExec=/bin/sh".into(),
                name: "Sanitized".into(),
                path: "/Applications/Sanitized.app".into(),
                is_system: false,
                icon_path: None,
            },
        ];
        let (written, pruned) =
            sync_desktop_entries(&apps_dir, &icons_dir, "/usr/bin/bsmlaunch", &apps).unwrap();
        assert_eq!((written, pruned), (2, 1));
        assert!(apps_dir.join("firefox.desktop").is_file());
        assert!(!apps_dir.join("bsm-app-com.old.app.desktop").exists());
        let txt = fs::read_to_string(apps_dir.join("bsm-app-com.apple.safari.desktop")).unwrap();
        assert!(txt.contains("Exec=/usr/bin/bsmlaunch com.apple.Safari %U"));
        assert!(txt.contains("StartupWMClass=bsm-win-com.apple.safari"));
        let evil_txt = fs::read_to_string(
            apps_dir.join("bsm-app-com.evil.app_exec__bin_sh.desktop"),
        )
        .unwrap();
        assert_eq!(evil_txt.matches("\nExec=").count(), 1);
    }
}
