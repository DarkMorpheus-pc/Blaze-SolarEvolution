//! Automated macOS Tahoe provisioning state machine for BSM (Portadora macOS).
//!
//! Legal boundary: Never bundles or redistributes macOS or OpenCore. The user explicitly
//! triggers provisioning, which invokes `reims-ctl` to fetch directly from Apple (`swscan.apple.com`)
//! or accepts a user-supplied offline installer image (`--installer-img`).

use crate::guest_scripts::OFFLINE_SETUP_SH;
use crate::runtime_host::RuntimeHost;
use crate::toolchain::inspect_toolchain;
use crate::{BsmConfig, BsmPaths};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use solar_common::persistence::atomic_write;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProvState {
    Idle,
    Preparing,
    CreatingRuntime,
    Installing,
    FirstBoot,
    Ready,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProvSnapshot {
    pub state: ProvState,
    pub percent: f64,
    pub title: String,
    pub detail: String,
    pub error: Option<String>,
    pub updated_at: String,
}

impl Default for ProvSnapshot {
    fn default() -> Self {
        Self {
            state: ProvState::Idle,
            percent: 0.0,
            title: "Hazir / Idle".to_string(),
            detail: String::new(),
            error: None,
            updated_at: chrono::Utc::now().to_rfc3339(),
        }
    }
}

impl ProvSnapshot {
    pub fn load(paths: &BsmPaths) -> Self {
        if paths.runtime_ready_file().is_file() {
            return Self {
                state: ProvState::Ready,
                percent: 100.0,
                title: "macOS runtime hazir".to_string(),
                detail: String::new(),
                error: None,
                updated_at: chrono::Utc::now().to_rfc3339(),
            };
        }
        fs::read_to_string(&paths.setup_state_file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, paths: &BsmPaths) -> Result<()> {
        let mut copy = self.clone();
        copy.updated_at = chrono::Utc::now().to_rfc3339();
        let bytes = serde_json::to_vec_pretty(&copy)?;
        atomic_write(&paths.setup_state_file, &bytes)?;
        Ok(())
    }
}

/// Colour-coded Recovery Terminal verdict matching WSM's `kColourFns`
/// (`42` green = ok, `41` red = fail, magenta = garbled keystrokes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryVerdict {
    None,
    Green,
    Red,
    Garbled,
}

/// Classifies an RGB24 screendump frame from macOS Recovery Terminal.
pub fn classify_recovery_verdict(width: u32, height: u32, rgb: &[u8]) -> RecoveryVerdict {
    let expected = (width as usize).saturating_mul(height as usize).saturating_mul(3);
    if width < 16 || height < 16 || rgb.len() < expected {
        return RecoveryVerdict::None;
    }
    let mut green = 0usize;
    let mut red = 0usize;
    let mut magenta = 0usize;
    let mut total = 0usize;
    // Sample central 60% of the screen on a coarse stride for speed.
    let x0 = (width / 5) as usize;
    let x1 = (width * 4 / 5) as usize;
    let y0 = (height / 5) as usize;
    let y1 = (height * 4 / 5) as usize;
    for y in (y0..y1).step_by(4) {
        for x in (x0..x1).step_by(4) {
            let off = (y * width as usize + x) * 3;
            let (r, g, b) = (rgb[off] as i32, rgb[off + 1] as i32, rgb[off + 2] as i32);
            total += 1;
            if g > 120 && g > r + 40 && g > b + 40 {
                green += 1;
            } else if r > 120 && r > g + 40 && r > b + 40 {
                red += 1;
            } else if r > 110 && b > 110 && g < 90 {
                magenta += 1;
            }
        }
    }
    if total == 0 {
        return RecoveryVerdict::None;
    }
    let threshold = total * 45 / 100;
    if green >= threshold {
        RecoveryVerdict::Green
    } else if red >= threshold {
        RecoveryVerdict::Red
    } else if magenta >= threshold {
        RecoveryVerdict::Garbled
    } else {
        RecoveryVerdict::None
    }
}

/// Generates a CSPRNG alphanumeric password (`0600`) without ever logging its value.
pub fn ensure_runtime_password(paths: &BsmPaths) -> Result<String> {
    if let Ok(existing) = fs::read_to_string(&paths.password_path) {
        let trimmed = existing.trim();
        if trimmed.len() >= 12 {
            return Ok(trimmed.to_string());
        }
    }
    paths.ensure_dirs()?;
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut raw = [0u8; 24];
    fs::File::open("/dev/urandom")?.read_exact(&mut raw)?;
    let pw: String = raw
        .iter()
        .map(|b| ALPHABET[(*b as usize) % ALPHABET.len()] as char)
        .collect();
    write_secret_0600(&paths.password_path, pw.as_bytes())?;
    Ok(pw)
}

/// Sets a new runtime password locally (must be updated in guest via SSH when running).
pub fn save_runtime_password(paths: &BsmPaths, new_pw: &str) -> Result<()> {
    let trimmed = new_pw.trim();
    if trimmed.len() < 6 || trimmed.contains(['\n', '\r', '\0']) {
        bail!("Password must be at least 6 characters without control newlines.");
    }
    paths.ensure_dirs()?;
    write_secret_0600(&paths.password_path, trimmed.as_bytes())
}

fn write_secret_0600(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    f.set_permissions(fs::Permissions::from_mode(0o600))?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}

/// Encodes a macOS login password in Apple's `/etc/kcpassword` XOR-obfuscated format
/// (11-byte repeating cipher key, padded to a multiple of 12 bytes with a trailing NUL).
pub fn encode_kcpassword(password: &str) -> Vec<u8> {
    const KEY: [u8; 11] = [
        0x7D, 0x89, 0x52, 0x23, 0xD2, 0xBC, 0xDD, 0xEA, 0xA3, 0xB9, 0x1F,
    ];
    let pw = password.as_bytes();
    let padded_len = ((pw.len() + 1) + 11) / 12 * 12;
    let mut out = vec![0u8; padded_len];
    out[..pw.len()].copy_from_slice(pw);
    for (i, b) in out.iter_mut().enumerate() {
        *b ^= KEY[i % KEY.len()];
    }
    out
}

/// Ensures a per-VM Ed25519 SSH keypair exists (`0600`).
pub fn ensure_ssh_keypair(paths: &BsmPaths) -> Result<PathBuf> {
    if paths.ssh_key_path.is_file() {
        return Ok(paths.ssh_key_path.clone());
    }
    paths.ensure_dirs()?;
    let status = Command::new("ssh-keygen")
        .args(["-t", "ed25519", "-N", "", "-C", "bsm-runtime", "-f"])
        .arg(&paths.ssh_key_path)
        .status()
        .context("failed to run ssh-keygen")?;
    if !status.success() {
        bail!("ssh-keygen failed (exit {status})");
    }
    Ok(paths.ssh_key_path.clone())
}

/// Stages the VVFAT payload directory (`BSMPAYLOAD`) used inside macOS Recovery.
pub fn stage_recovery_payload(paths: &BsmPaths) -> Result<PathBuf> {
    let key = ensure_ssh_keypair(paths)?;
    let pub_key = fs::read_to_string(key.with_extension("pub"))
        .context("missing generated SSH public key")?;
    let pw = ensure_runtime_password(paths)?;
    let payload_dir = paths.state_dir.join("recovery-payload");
    fs::create_dir_all(&payload_dir)?;
    fs::write(payload_dir.join("wsm-offline-setup.sh"), OFFLINE_SETUP_SH)?;
    write_secret_0600(&payload_dir.join("authorized_keys"), pub_key.as_bytes())?;
    write_secret_0600(&payload_dir.join("password"), pw.as_bytes())?;
    write_secret_0600(&payload_dir.join("kcpassword"), &encode_kcpassword(&pw))?;
    Ok(payload_dir)
}

#[derive(Debug, Clone, Default)]
pub struct SetupOptions {
    pub macos_version: Option<String>,
    pub offline_installer_img: Option<PathBuf>,
    pub storage_dir: Option<PathBuf>,
}

/// Executes BSM setup preparation and invokes `reims-ctl create` for the VM.
pub fn start_setup(
    paths: &BsmPaths,
    cfg: &mut BsmConfig,
    opts: &SetupOptions,
) -> Result<ProvSnapshot> {
    crate::require_non_root().map_err(|e| anyhow::anyhow!(e))?;
    paths.ensure_dirs()?;

    if let Some(ref storage) = opts.storage_dir {
        if !storage.is_absolute() {
            bail!("Storage directory must be an absolute path: {}", storage.display());
        }
        fs::create_dir_all(storage)?;
        atomic_write(
            &paths.state_dir.join("storage-path.txt"),
            storage.to_string_lossy().as_bytes(),
        )?;
        cfg.storage_root = Some(storage.clone());
        cfg.save(paths)?;
    }

    if Path::new("/run/initramfs/live").exists() && opts.storage_dir.is_none() {
        bail!("Live ISO detected: pass --storage-dir pointing to a persistent disk with >= 45 GiB free.");
    }

    let tc = inspect_toolchain(paths);
    let Some(reims_ctl) = tc.reims_ctl else {
        let snap = ProvSnapshot {
            state: ProvState::Failed,
            percent: 0.0,
            title: "Arac zinciri eksik".to_string(),
            detail: "Once `bsm toolchain install` calistirin.".to_string(),
            error: Some("reims-ctl not found".to_string()),
            updated_at: chrono::Utc::now().to_rfc3339(),
        };
        let _ = snap.save(paths);
        bail!("reims-ctl not installed. Run `bsm toolchain install` first.");
    };

    let mut snap = ProvSnapshot {
        state: ProvState::Preparing,
        percent: 10.0,
        title: "SSH anahtari ve Recovery yukleri hazirlaniyor".to_string(),
        detail: "Kullaniciya ozel Ed25519 anahtar ve parola olusturuluyor".to_string(),
        error: None,
        updated_at: chrono::Utc::now().to_rfc3339(),
    };
    snap.save(paths)?;
    let _payload_dir = stage_recovery_payload(paths)?;

    snap.state = ProvState::CreatingRuntime;
    snap.percent = 30.0;
    snap.title = "reims-ctl ile macOS VM olusturuluyor".to_string();
    snap.detail = opts
        .offline_installer_img
        .as_ref()
        .map(|p| format!("Cevrimdisi imaj: {}", p.display()))
        .unwrap_or_else(|| "Apple sunucusundan macOS Tahoe hazirlaniyor".to_string());
    snap.save(paths)?;

    let mut cmd = Command::new(&reims_ctl);
    cmd.args(["create", &cfg.vm_name])
        .args(["--cpus", &cfg.cpus.to_string()])
        .args(["--memory", &format!("{}M", cfg.memory_mib)])
        .args(["--resolution", &cfg.display_resolution])
        .args(["--graphics", cfg.graphics_mode.as_reims_str()])
        .args(["--ssh-port", &cfg.ssh_port.to_string()])
        .env("REIMS_CTL_CONFIG_DIR", paths.config_dir.join("reims-ctl"))
        .env("XDG_DATA_HOME", paths.reims_data_home())
        .env("XDG_CACHE_HOME", paths.reims_cache_home());
    if let Some(ld) = crate::toolchain::compat_ld_library_path(paths) {
        cmd.env("LD_LIBRARY_PATH", ld);
    }

    if let Some(ref img) = opts.offline_installer_img {
        if !img.is_file() {
            bail!("Offline installer image not found: {}", img.display());
        }
        cmd.args(["--installer"]).arg(img);
    } else {
        let ver = opts.macos_version.as_deref().unwrap_or("tahoe");
        cmd.args(["--macos", ver]);
    }

    let out = cmd.output().context("failed to run reims-ctl create")?;
    if !out.status.success() {
        let err_txt = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let fail_snap = ProvSnapshot {
            state: ProvState::Failed,
            percent: 30.0,
            title: "VM olusturulamadi".to_string(),
            detail: err_txt.chars().take(400).collect(),
            error: Some(err_txt),
            updated_at: chrono::Utc::now().to_rfc3339(),
        };
        let _ = fail_snap.save(paths);
        bail!("reims-ctl create failed (exit {:?})", out.status.code());
    }

    let host = RuntimeHost::new(paths.clone(), &cfg.vm_name);
    let _ = host.apply_profile(cfg);

    let done = ProvSnapshot {
        state: ProvState::Installing,
        percent: 55.0,
        title: "VM hazir — ilk acilis ve macOS kurulumu bekleniyor".to_string(),
        detail: "VM'i baslatin (`bsm start`) ve Recovery kurulumunu tamamlayin.".to_string(),
        error: None,
        updated_at: chrono::Utc::now().to_rfc3339(),
    };
    done.save(paths)?;
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_verdict_classifies_green_red_magenta() {
        let (w, h) = (40u32, 40u32);
        let mut green = vec![0u8; (w * h * 3) as usize];
        for px in green.chunks_exact_mut(3) {
            px[0] = 10;
            px[1] = 220;
            px[2] = 10;
        }
        assert_eq!(classify_recovery_verdict(w, h, &green), RecoveryVerdict::Green);

        let mut red = vec![0u8; (w * h * 3) as usize];
        for px in red.chunks_exact_mut(3) {
            px[0] = 220;
            px[1] = 10;
            px[2] = 10;
        }
        assert_eq!(classify_recovery_verdict(w, h, &red), RecoveryVerdict::Red);

        let mut mag = vec![0u8; (w * h * 3) as usize];
        for px in mag.chunks_exact_mut(3) {
            px[0] = 200;
            px[1] = 10;
            px[2] = 200;
        }
        assert_eq!(classify_recovery_verdict(w, h, &mag), RecoveryVerdict::Garbled);
    }

    #[test]
    fn runtime_password_is_created_with_0600_mode() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = BsmPaths::from_roots(
            tmp.path().join("data"),
            tmp.path().join("cache"),
            tmp.path().join("config"),
            tmp.path().join("run"),
        );
        let pw = ensure_runtime_password(&paths).unwrap();
        assert_eq!(pw.len(), 24);
        assert_eq!(ensure_runtime_password(&paths).unwrap(), pw);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&paths.password_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        // Verify pre-existing broad permissions are tightened to 0600 and kcpassword roundtrips.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&paths.password_path, fs::Permissions::from_mode(0o644)).unwrap();
            write_secret_0600(&paths.password_path, b"tightened").unwrap();
            let mode = fs::metadata(&paths.password_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let kc = encode_kcpassword("testpass");
        assert_eq!(kc.len(), 12);
        const KEY: [u8; 11] = [0x7D, 0x89, 0x52, 0x23, 0xD2, 0xBC, 0xDD, 0xEA, 0xA3, 0xB9, 0x1F];
        let decoded: Vec<u8> = kc.iter().enumerate().map(|(i, b)| b ^ KEY[i % KEY.len()]).collect();
        assert_eq!(&decoded[..9], b"testpass\0");
    }
}
