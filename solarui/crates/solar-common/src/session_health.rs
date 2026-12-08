//! Tier 2 Session Health validation, `~/.local/state/blazeos/last_good_config/` protection,
//! broken config quarantine, and one-click session configuration recovery.

use std::fs;
use std::io;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::config::SolarConfig;
use crate::paths::{
    get_blaze_user_state_dir, get_broken_config_dir, get_last_good_config_dir,
    get_session_recovery_state_path, get_solar_config_dir,
};
use crate::persistence::atomic_write;

const MAX_BROKEN_BACKUPS_PER_FILE: usize = 10;
const DEFAULT_SYSTEM_NIRI_PATHS: &[&str] = &[
    "/etc/solarui/niri.kdl",
    "/usr/share/solarui/defaults/niri.kdl",
    "/usr/share/solarui/niri.kdl",
];

/// Emergency minimal valid Niri configuration used only when both `last_good_config`
/// and `/etc/solarui/niri.kdl` are unavailable or corrupt.
pub const EMERGENCY_NIRI_KDL: &str = r#"hotkey-overlay {
    skip-at-startup
}

binds {
    Mod+Return { spawn "alacritty"; }
    Mod+Shift+E { quit; }
}
"#;

/// Reason Tier 2 Session Health intervened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionRecoveryReason {
    PrelaunchValidationFailed,
    EarlyCompositorCrash,
    ManualRestore,
}

/// Source used to restore the user's broken session config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FallbackConfigSource {
    LastGood,
    SystemDefault,
    EmergencyMinimal,
}

impl FallbackConfigSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LastGood => "last_good",
            Self::SystemDefault => "system_default",
            Self::EmergencyMinimal => "emergency_minimal",
        }
    }
}

/// Cryptographic digest and timestamp metadata for promoted `last_good_config/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastGoodMetadata {
    pub schema_version: u32,
    pub promoted_at: String,
    pub niri_kdl_sha256: String,
    pub config_toml_sha256: Option<String>,
}

/// Persisted Tier 2 recovery record under `${XDG_STATE_HOME:-$HOME/.local/state}/blazeos/session-recovery.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRecoveryRecord {
    pub schema_version: u32,
    pub pending_notice: bool,
    pub occurred_at: String,
    pub reason: SessionRecoveryReason,
    pub repaired_files: Vec<String>,
    pub broken_backups: Vec<String>,
    pub fallback_source: FallbackConfigSource,
    pub validation_error: String,
    pub root_rollback_triggered: bool,
}

/// Result of pre-launch session configuration validation and automatic fallback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreparedSessionConfig {
    pub niri_config_path: PathBuf,
    pub used_fallback: bool,
    pub fallback_source: Option<FallbackConfigSource>,
    pub recovery_record: Option<SessionRecoveryRecord>,
}

/// Paths and binaries used by Tier 2 Session Health operations.
#[derive(Debug, Clone)]
pub struct SessionHealthPaths {
    pub user_solar_dir: PathBuf,
    pub user_niri_dir: PathBuf,
    pub state_dir: PathBuf,
    pub last_good_dir: PathBuf,
    pub broken_dir: PathBuf,
    pub recovery_state_path: PathBuf,
    pub system_niri_paths: Vec<PathBuf>,
    pub niri_bin: PathBuf,
}

impl Default for SessionHealthPaths {
    fn default() -> Self {
        Self::from_env()
    }
}

impl SessionHealthPaths {
    /// Resolves user XDG paths dynamically from the runtime environment.
    pub fn from_env() -> Self {
        let user_solar_dir = get_solar_config_dir();
        let config_root = user_solar_dir
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        let user_niri_dir = config_root.join("niri");
        let state_dir = get_blaze_user_state_dir();
        let niri_bin = resolve_binary_in_path("niri").unwrap_or_else(|| PathBuf::from("/usr/bin/niri"));
        Self {
            user_solar_dir,
            user_niri_dir,
            last_good_dir: get_last_good_config_dir(),
            broken_dir: get_broken_config_dir(),
            recovery_state_path: get_session_recovery_state_path(),
            state_dir,
            system_niri_paths: DEFAULT_SYSTEM_NIRI_PATHS
                .iter()
                .map(PathBuf::from)
                .collect(),
            niri_bin,
        }
    }

    pub fn user_niri_kdl(&self) -> PathBuf {
        self.user_solar_dir.join("niri.kdl")
    }

    pub fn legacy_niri_kdl(&self) -> PathBuf {
        self.user_niri_dir.join("config.kdl")
    }

    pub fn user_config_toml(&self) -> PathBuf {
        self.user_solar_dir.join("config.toml")
    }

    pub fn last_good_niri_kdl(&self) -> PathBuf {
        self.last_good_dir.join("niri.kdl")
    }

    pub fn last_good_config_toml(&self) -> PathBuf {
        self.last_good_dir.join("config.toml")
    }

    pub fn last_good_metadata_path(&self) -> PathBuf {
        self.last_good_dir.join("metadata.json")
    }
}

fn resolve_binary_in_path(name: &str) -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let cand = parent.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    for loc in ["/usr/local/bin", "/usr/bin"] {
        let cand = Path::new(loc).join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Pure-Rust FIPS 180-4 SHA-256 hex digest helper (no extra crate required in `solar-common`).
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        let next = [a, b, c, d, e, f, g, hh];
        for (slot, delta) in h.iter_mut().zip(next) {
            *slot = slot.wrapping_add(delta);
        }
    }

    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

/// Runs `niri validate -c <config_path>`, returning stderr/stdout detail on syntax failure.
pub fn validate_niri_config(niri_bin: &Path, config_path: &Path) -> Result<(), String> {
    if !config_path.is_file() {
        return Err(format!("missing config file: {}", config_path.display()));
    }
    if !niri_bin.is_file() {
        return Err(format!("missing niri binary: {}", niri_bin.display()));
    }
    let output = Command::new(niri_bin)
        .args(["validate", "-c"])
        .arg(config_path)
        .output()
        .map_err(|e| format!("failed to run {} validate: {e}", niri_bin.display()))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let detail = if !stderr.is_empty() {
        stderr
    } else if !stdout.is_empty() {
        stdout
    } else {
        format!("exit status {:?}", output.status.code())
    };
    let clipped: String = detail.chars().take(1200).collect();
    Err(clipped)
}

fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

fn atomic_write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    atomic_write(path, bytes)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

fn ensure_legacy_niri_symlink(paths: &SessionHealthPaths) {
    let legacy = paths.legacy_niri_kdl();
    let user_kdl = paths.user_niri_kdl();
    if !user_kdl.is_file() {
        return;
    }
    let _ = fs::create_dir_all(&paths.user_niri_dir);
    let need_relink = match fs::symlink_metadata(&legacy) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                fs::read_link(&legacy).ok().as_deref() != Some(Path::new("../solarui/niri.kdl"))
            } else {
                true
            }
        }
        Err(_) => true,
    };
    if need_relink {
        let _ = fs::remove_file(&legacy);
        let _ = symlink("../solarui/niri.kdl", &legacy);
    }
}

fn prune_broken_backups(broken_dir: &Path, base_name: &str) {
    let prefix = format!("{base_name}.");
    let Ok(rd) = fs::read_dir(broken_dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&prefix))
        })
        .collect();
    entries.sort();
    while entries.len() > MAX_BROKEN_BACKUPS_PER_FILE {
        let oldest = entries.remove(0);
        let _ = fs::remove_file(oldest);
    }
}

/// Copies a broken regular config file into `broken_config/` (`0700` dir, `0600` file),
/// capping history at 10 files per basename. Refuses symlinks and non-regular files.
pub fn quarantine_broken_file(paths: &SessionHealthPaths, broken_src: &Path) -> io::Result<PathBuf> {
    let meta = fs::symlink_metadata(broken_src)?;
    if !meta.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "refusing to quarantine non-regular file or symlink: {}",
                broken_src.display()
            ),
        ));
    }
    let bytes = fs::read(broken_src)?;
    quarantine_broken_bytes(
        paths,
        broken_src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("config"),
        &bytes,
    )
}

fn quarantine_broken_bytes(
    paths: &SessionHealthPaths,
    base_name: &str,
    bytes: &[u8],
) -> io::Result<PathBuf> {
    ensure_private_dir(&paths.state_dir)?;
    ensure_private_dir(&paths.broken_dir)?;
    let stamp = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let mut dest = paths.broken_dir.join(format!("{base_name}.{stamp}"));
    if dest.exists() {
        for n in 1..=999 {
            let cand = paths.broken_dir.join(format!("{base_name}.{stamp}-{n}"));
            if !cand.exists() {
                dest = cand;
                break;
            }
        }
    }
    atomic_write_private(&dest, bytes)?;
    prune_broken_backups(&paths.broken_dir, base_name);
    Ok(dest)
}

fn seed_or_reconcile_user_niri(
    paths: &SessionHealthPaths,
    quarantined_out: &mut Vec<String>,
) -> Option<String> {
    let user_kdl = paths.user_niri_kdl();
    let legacy_kdl = paths.legacy_niri_kdl();
    let _ = fs::create_dir_all(&paths.user_solar_dir);

    if fs::symlink_metadata(&user_kdl).is_err() {
        if let Ok(meta) = fs::symlink_metadata(&legacy_kdl) {
            if !meta.file_type().is_symlink() && meta.file_type().is_file() {
                if let Ok(bytes) = fs::read(&legacy_kdl) {
                    let _ = atomic_write(&user_kdl, &bytes);
                }
            }
        }
        if fs::symlink_metadata(&user_kdl).is_err() {
            for sys_p in &paths.system_niri_paths {
                if sys_p.is_file() {
                    if let Ok(bytes) = fs::read(sys_p) {
                        if atomic_write(&user_kdl, &bytes).is_ok() {
                            break;
                        }
                    }
                }
            }
        }
    }

    // Reconcile regular-file ~/.config/niri/config.kdl safely without poisoning valid solarui/niri.kdl.
    let mut sync_err: Option<String> = None;
    if let Ok(meta) = fs::symlink_metadata(&legacy_kdl) {
        if !meta.file_type().is_symlink() && legacy_kdl.is_file() {
            let legacy_mtime = meta.modified().ok();
            let solar_mtime = fs::symlink_metadata(&user_kdl).ok().and_then(|m| m.modified().ok());
            let newer = match (legacy_mtime, solar_mtime) {
                (Some(l), Some(s)) => l > s,
                (Some(_), None) => true,
                _ => false,
            };
            if newer {
                match validate_niri_config(&paths.niri_bin, &legacy_kdl) {
                    Ok(()) => {
                        if let Ok(bytes) = fs::read(&legacy_kdl) {
                            let _ = atomic_write(&user_kdl, &bytes);
                        }
                    }
                    Err(e) => {
                        if let Ok(bak) = quarantine_broken_file(paths, &legacy_kdl) {
                            quarantined_out.push(bak.display().to_string());
                        }
                        sync_err = Some(format!(
                            "{}: {e}",
                            legacy_kdl.display()
                        ));
                    }
                }
            }
            ensure_legacy_niri_symlink(paths);
        }
    } else if user_kdl.is_file() {
        ensure_legacy_niri_symlink(paths);
    }

    sync_err
}

fn select_valid_niri_fallback(
    paths: &SessionHealthPaths,
    prefer_last_good: bool,
) -> (FallbackConfigSource, Vec<u8>) {
    if prefer_last_good {
        let lg = paths.last_good_niri_kdl();
        if lg.is_file() && validate_niri_config(&paths.niri_bin, &lg).is_ok() {
            if let Ok(bytes) = fs::read(&lg) {
                return (FallbackConfigSource::LastGood, bytes);
            }
        }
    }
    for sys_p in &paths.system_niri_paths {
        if sys_p.is_file() && validate_niri_config(&paths.niri_bin, sys_p).is_ok() {
            if let Ok(bytes) = fs::read(sys_p) {
                return (FallbackConfigSource::SystemDefault, bytes);
            }
        }
    }
    (
        FallbackConfigSource::EmergencyMinimal,
        EMERGENCY_NIRI_KDL.as_bytes().to_vec(),
    )
}

fn select_valid_toml_fallback(
    paths: &SessionHealthPaths,
    prefer_last_good: bool,
) -> (FallbackConfigSource, Vec<u8>) {
    if prefer_last_good {
        let lg = paths.last_good_config_toml();
        if lg.is_file() && SolarConfig::try_load_from(&lg).is_ok() {
            if let Ok(bytes) = fs::read(&lg) {
                return (FallbackConfigSource::LastGood, bytes);
            }
        }
    }
    let body = crate::layered::serialize_user_delta(&toml::Value::Table(Default::default()))
        .unwrap_or_else(|_| crate::layered::LAYERED_SCHEMA_HEADER.to_string() + "\n");
    (FallbackConfigSource::SystemDefault, body.into_bytes())
}

fn first_system_niri_bytes(paths: &SessionHealthPaths) -> Option<Vec<u8>> {
    for sys_p in &paths.system_niri_paths {
        if sys_p.is_file() && validate_niri_config(&paths.niri_bin, sys_p).is_ok() {
            if let Ok(b) = fs::read(sys_p) {
                return Some(b);
            }
        }
    }
    None
}

/// Validates user `config.toml` and `niri.kdl` prior to starting Niri, quarantining corrupt files
/// and restoring from `last_good_config` -> `/etc/solarui/niri.kdl` -> `EMERGENCY_NIRI_KDL`.
/// Never touches bootloader state (`/boot` or `/var/lib/blaze`).
pub fn reconcile_and_validate_session_configs(paths: &SessionHealthPaths) -> PreparedSessionConfig {
    let mut repaired_files = Vec::new();
    let mut broken_backups = Vec::new();
    let mut errors = Vec::new();
    let mut fallback_source: Option<FallbackConfigSource> = None;

    // 1. Validate user ~/.config/solarui/config.toml if present (including dangling symlinks).
    let toml_path = paths.user_config_toml();
    if let Ok(meta) = fs::symlink_metadata(&toml_path) {
        let valid = if meta.file_type().is_file() {
            SolarConfig::try_load_from(&toml_path)
                .map(|_| ())
                .map_err(|e| format!("config.toml: {e}"))
        } else {
            Err(format!(
                "config.toml: unexpected non-regular entry at {}",
                toml_path.display()
            ))
        };
        if let Err(err) = valid {
            if meta.file_type().is_file() {
                if let Ok(bak) = quarantine_broken_file(paths, &toml_path) {
                    broken_backups.push(bak.display().to_string());
                }
            }
            let (src, bytes) = select_valid_toml_fallback(paths, true);
            if atomic_write(&toml_path, &bytes).is_ok() {
                repaired_files.push(toml_path.display().to_string());
                fallback_source = Some(src);
            }
            errors.push(err);
        }
    }

    // 2. Reconcile legacy ~/.config/niri/config.kdl & validate ~/.config/solarui/niri.kdl.
    if let Some(legacy_err) = seed_or_reconcile_user_niri(paths, &mut broken_backups) {
        errors.push(legacy_err);
    }

    let user_kdl = paths.user_niri_kdl();
    let mut active_kdl_path = user_kdl.clone();

    let user_kdl_meta = fs::symlink_metadata(&user_kdl).ok();
    let user_kdl_res = match &user_kdl_meta {
        Some(meta) if meta.file_type().is_file() => validate_niri_config(&paths.niri_bin, &user_kdl),
        Some(_) => Err(format!(
            "unexpected non-regular entry at {}",
            user_kdl.display()
        )),
        None => Err(format!("missing config file: {}", user_kdl.display())),
    };

    match user_kdl_res {
        Ok(()) => {
            ensure_legacy_niri_symlink(paths);
        }
        Err(err) => {
            if user_kdl_meta
                .as_ref()
                .is_some_and(|m| m.file_type().is_file())
            {
                if let Ok(bak) = quarantine_broken_file(paths, &user_kdl) {
                    broken_backups.push(bak.display().to_string());
                }
            }
            let (src, bytes) = select_valid_niri_fallback(paths, true);
            if atomic_write(&user_kdl, &bytes).is_ok() {
                repaired_files.push(user_kdl.display().to_string());
                ensure_legacy_niri_symlink(paths);
                active_kdl_path = user_kdl;
            } else if let Some(sys_p) = paths
                .system_niri_paths
                .iter()
                .find(|p| p.is_file())
            {
                active_kdl_path = sys_p.clone();
            }
            fallback_source.get_or_insert(src);
            errors.push(format!("niri.kdl: {err}"));
        }
    }

    let record = if !repaired_files.is_empty() || !broken_backups.is_empty() {
        let rec = SessionRecoveryRecord {
            schema_version: 1,
            pending_notice: true,
            occurred_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            reason: SessionRecoveryReason::PrelaunchValidationFailed,
            repaired_files,
            broken_backups,
            fallback_source: fallback_source.unwrap_or(FallbackConfigSource::SystemDefault),
            validation_error: errors.join("\n"),
            root_rollback_triggered: false,
        };
        let _ = save_recovery_state(paths, &rec);
        Some(rec)
    } else {
        None
    };

    PreparedSessionConfig {
        niri_config_path: active_kdl_path,
        used_fallback: record.is_some(),
        fallback_source: record.as_ref().map(|r| r.fallback_source),
        recovery_record: record,
    }
}

/// Handles a compositor non-zero crash within the 3-second startup window.
/// Returns `Some(PreparedSessionConfig)` if user config differed from fallback and was swapped
/// for an in-session retry, or `None` if already running stock/fallback defaults (so display
/// renderer fallback such as `WLR_RENDERER=pixman` can proceed without false config quarantine).
pub fn handle_early_compositor_crash(
    paths: &SessionHealthPaths,
    prepared: &PreparedSessionConfig,
    exit_desc: &str,
) -> Option<PreparedSessionConfig> {
    if prepared.used_fallback {
        // Already fell back once before launching; avoid masking GPU/display errors.
        return None;
    }

    let (src, fallback_niri_bytes) = select_valid_niri_fallback(paths, true);
    let current_niri_bytes = fs::read(&prepared.niri_config_path).ok()?;
    let fallback_hash = sha256_hex(&fallback_niri_bytes);
    let current_hash = sha256_hex(&current_niri_bytes);

    let sys_hash = first_system_niri_bytes(paths).map(|b| sha256_hex(&b));
    let niri_differs_from_fallback = current_hash != fallback_hash
        && sys_hash.as_deref() != Some(current_hash.as_str());

    let toml_path = paths.user_config_toml();
    let lg_toml_path = paths.last_good_config_toml();
    let def_t = toml::to_string_pretty(&SolarConfig::default())
        .ok()
        .map(|s| sha256_hex(s.as_bytes()));
    let toml_differs_from_fallback = if toml_path.is_file() {
        let is_empty_delta = fs::read_to_string(&toml_path)
            .ok()
            .and_then(|s| toml::from_str::<toml::Value>(&s).ok())
            .and_then(|v| v.as_table().map(|t| t.is_empty()))
            .unwrap_or(false);
        if is_empty_delta && !lg_toml_path.is_file() {
            false
        } else {
            let cur_t = fs::read(&toml_path).ok().map(|b| sha256_hex(&b));
            let lg_t = if lg_toml_path.is_file() {
                fs::read(&lg_toml_path).ok().map(|b| sha256_hex(&b))
            } else {
                def_t.clone()
            };
            cur_t.is_some() && cur_t != lg_t && cur_t != def_t
        }
    } else {
        false
    };

    if !niri_differs_from_fallback && !toml_differs_from_fallback {
        return None;
    }

    let mut repaired_files = Vec::new();
    let mut broken_backups = Vec::new();
    let user_kdl = paths.user_niri_kdl();

    if niri_differs_from_fallback {
        if let Ok(bak) = quarantine_broken_bytes(paths, "niri.kdl", &current_niri_bytes) {
            broken_backups.push(bak.display().to_string());
        }
        if atomic_write(&user_kdl, &fallback_niri_bytes).is_ok() {
            repaired_files.push(user_kdl.display().to_string());
            ensure_legacy_niri_symlink(paths);
        }
    }

    let mut eff_src = src;
    if toml_differs_from_fallback {
        if let Ok(bak) = quarantine_broken_file(paths, &toml_path) {
            broken_backups.push(bak.display().to_string());
        }
        let (tsrc, tbytes) = select_valid_toml_fallback(paths, true);
        if atomic_write(&toml_path, &tbytes).is_ok() {
            repaired_files.push(toml_path.display().to_string());
            if !niri_differs_from_fallback {
                eff_src = tsrc;
            }
        }
    }

    if repaired_files.is_empty() {
        return None;
    }

    let rec = SessionRecoveryRecord {
        schema_version: 1,
        pending_notice: true,
        occurred_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        reason: SessionRecoveryReason::EarlyCompositorCrash,
        repaired_files,
        broken_backups,
        fallback_source: eff_src,
        validation_error: format!("early compositor exit within crash window ({exit_desc})"),
        root_rollback_triggered: false,
    };
    let _ = save_recovery_state(paths, &rec);

    Some(PreparedSessionConfig {
        niri_config_path: user_kdl,
        used_fallback: true,
        fallback_source: Some(eff_src),
        recovery_record: Some(rec),
    })
}

/// Promotes the active validated session configuration (`niri.kdl` + optional `config.toml`)
/// into `${XDG_STATE_HOME:-$HOME/.local/state}/blazeos/last_good_config/` (`0700` dir, `0600` files)
/// after surviving the 3-second stability window.
pub fn promote_to_last_good(paths: &SessionHealthPaths) -> io::Result<bool> {
    let user_kdl = paths.user_niri_kdl();
    if !user_kdl.is_file() {
        return Ok(false);
    }
    if let Err(err) = validate_niri_config(&paths.niri_bin, &user_kdl) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, err));
    }

    let niri_bytes = fs::read(&user_kdl)?;
    let niri_sha = sha256_hex(&niri_bytes);

    let toml_path = paths.user_config_toml();
    let (toml_bytes_opt, toml_sha_opt) = if toml_path.is_file() {
        SolarConfig::try_load_from(&toml_path)?;
        let bytes = fs::read(&toml_path)?;
        let sha = sha256_hex(&bytes);
        (Some(bytes), Some(sha))
    } else {
        (None, None)
    };

    if let Ok(meta_bytes) = fs::read(paths.last_good_metadata_path()) {
        if let Ok(prev) = serde_json::from_slice::<LastGoodMetadata>(&meta_bytes) {
            let toml_present_matches = match &toml_sha_opt {
                Some(_) => paths.last_good_config_toml().is_file(),
                None => !paths.last_good_config_toml().exists(),
            };
            if prev.niri_kdl_sha256 == niri_sha
                && prev.config_toml_sha256 == toml_sha_opt
                && paths.last_good_niri_kdl().is_file()
                && toml_present_matches
            {
                return Ok(false);
            }
        }
    }

    ensure_private_dir(&paths.state_dir)?;
    ensure_private_dir(&paths.last_good_dir)?;
    atomic_write_private(&paths.last_good_niri_kdl(), &niri_bytes)?;
    match toml_bytes_opt {
        Some(bytes) => atomic_write_private(&paths.last_good_config_toml(), &bytes)?,
        None => {
            let _ = fs::remove_file(paths.last_good_config_toml());
        }
    }

    let meta = LastGoodMetadata {
        schema_version: 1,
        promoted_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        niri_kdl_sha256: niri_sha,
        config_toml_sha256: toml_sha_opt,
    };
    let mut meta_json = serde_json::to_vec_pretty(&meta).map_err(io::Error::other)?;
    meta_json.push(b'\n');
    atomic_write_private(&paths.last_good_metadata_path(), &meta_json)?;
    Ok(true)
}

/// Persists `SessionRecoveryRecord` atomically (`0700` dir, `0600` file).
pub fn save_recovery_state(
    paths: &SessionHealthPaths,
    record: &SessionRecoveryRecord,
) -> io::Result<()> {
    ensure_private_dir(&paths.state_dir)?;
    let mut bytes = serde_json::to_vec_pretty(record).map_err(io::Error::other)?;
    bytes.push(b'\n');
    atomic_write_private(&paths.recovery_state_path, &bytes)
}

/// Loads `SessionRecoveryRecord` if present and valid.
pub fn load_recovery_state(paths: &SessionHealthPaths) -> io::Result<Option<SessionRecoveryRecord>> {
    match fs::read(&paths.recovery_state_path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Returns `true` when there is an unacknowledged Tier 2 session recovery notice for the active user.
pub fn has_pending_recovery_notice() -> bool {
    let paths = SessionHealthPaths::from_env();
    matches!(load_recovery_state(&paths), Ok(Some(rec)) if rec.pending_notice)
}

/// Dismisses any pending recovery notice without altering current configuration files.
pub fn dismiss_recovery_notice(paths: &SessionHealthPaths) -> io::Result<bool> {
    let Some(mut rec) = load_recovery_state(paths)? else {
        return Ok(false);
    };
    if !rec.pending_notice {
        return Ok(false);
    }
    rec.pending_notice = false;
    save_recovery_state(paths, &rec)?;
    Ok(true)
}

/// Explicitly restores `last_good_config/` back into `~/.config/solarui/` and clears pending notice.
pub fn restore_from_last_good(paths: &SessionHealthPaths) -> io::Result<SessionRecoveryRecord> {
    let lg_niri = paths.last_good_niri_kdl();
    if !lg_niri.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("no saved last_good_config at {}", lg_niri.display()),
        ));
    }
    if let Err(err) = validate_niri_config(&paths.niri_bin, &lg_niri) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, err));
    }
    let niri_bytes = fs::read(&lg_niri)?;
    let _ = fs::create_dir_all(&paths.user_solar_dir);
    atomic_write(&paths.user_niri_kdl(), &niri_bytes)?;
    ensure_legacy_niri_symlink(paths);

    let mut restored = vec![paths.user_niri_kdl().display().to_string()];
    let lg_toml = paths.last_good_config_toml();
    if lg_toml.is_file() {
        SolarConfig::try_load_from(&lg_toml)?;
        let toml_bytes = fs::read(&lg_toml)?;
        atomic_write(&paths.user_config_toml(), &toml_bytes)?;
        restored.push(paths.user_config_toml().display().to_string());
    }

    let mut rec = load_recovery_state(paths)?.unwrap_or(SessionRecoveryRecord {
        schema_version: 1,
        pending_notice: false,
        occurred_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        reason: SessionRecoveryReason::ManualRestore,
        repaired_files: Vec::new(),
        broken_backups: Vec::new(),
        fallback_source: FallbackConfigSource::LastGood,
        validation_error: String::new(),
        root_rollback_triggered: false,
    });
    rec.pending_notice = false;
    rec.occurred_at = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
    rec.reason = SessionRecoveryReason::ManualRestore;
    rec.repaired_files = restored;
    rec.fallback_source = FallbackConfigSource::LastGood;
    save_recovery_state(paths, &rec)?;
    Ok(rec)
}

/// Resets `~/.config/solarui/{niri.kdl,config.toml}` to validated system defaults and clears pending notice.
pub fn reset_to_system_default(paths: &SessionHealthPaths) -> io::Result<SessionRecoveryRecord> {
    let (src, niri_bytes) = select_valid_niri_fallback(paths, false);
    let (_, toml_bytes) = select_valid_toml_fallback(paths, false);

    let _ = fs::create_dir_all(&paths.user_solar_dir);
    atomic_write(&paths.user_niri_kdl(), &niri_bytes)?;
    ensure_legacy_niri_symlink(paths);
    atomic_write(&paths.user_config_toml(), &toml_bytes)?;

    let mut rec = load_recovery_state(paths)?.unwrap_or(SessionRecoveryRecord {
        schema_version: 1,
        pending_notice: false,
        occurred_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        reason: SessionRecoveryReason::ManualRestore,
        repaired_files: Vec::new(),
        broken_backups: Vec::new(),
        fallback_source: src,
        validation_error: String::new(),
        root_rollback_triggered: false,
    });
    rec.pending_notice = false;
    rec.occurred_at = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
    rec.reason = SessionRecoveryReason::ManualRestore;
    rec.repaired_files = vec![
        paths.user_niri_kdl().display().to_string(),
        paths.user_config_toml().display().to_string(),
    ];
    rec.fallback_source = src;
    save_recovery_state(paths, &rec)?;
    Ok(rec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn make_mock_niri(dir: &Path) -> PathBuf {
        let bin = dir.join("mock-niri");
        let script = r#"#!/bin/sh
if [ "$1" = "validate" ] && [ "$2" = "-c" ]; then
    cfg="$3"
    if [ -f "$cfg" ] && ! grep -q "BROKEN_SYNTAX" "$cfg"; then
        exit 0
    fi
    echo "mock niri error parsing KDL in $cfg" >&2
    exit 1
fi
exit 0
"#;
        fs::write(&bin, script).unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        bin
    }

    fn make_test_paths(tmp: &TempDir) -> SessionHealthPaths {
        let root = tmp.path();
        let sys_niri = root.join("etc/solarui/niri.kdl");
        fs::create_dir_all(sys_niri.parent().unwrap()).unwrap();
        fs::write(&sys_niri, "hotkey-overlay {\n    skip-at-startup\n}\n").unwrap();
        let bin = make_mock_niri(root);

        SessionHealthPaths {
            user_solar_dir: root.join("home/.config/solarui"),
            user_niri_dir: root.join("home/.config/niri"),
            state_dir: root.join("home/.local/state/blazeos"),
            last_good_dir: root.join("home/.local/state/blazeos/last_good_config"),
            broken_dir: root.join("home/.local/state/blazeos/broken_config"),
            recovery_state_path: root.join("home/.local/state/blazeos/session-recovery.json"),
            system_niri_paths: vec![sys_niri],
            niri_bin: bin,
        }
    }

    #[test]
    fn corrupt_user_configs_quarantine_and_restore_last_good_with_symlink_and_cap() {
        let tmp = TempDir::new().unwrap();
        let paths = make_test_paths(&tmp);

        // 1. Seed valid user config and promote to last_good_config.
        fs::create_dir_all(&paths.user_solar_dir).unwrap();
        fs::write(paths.user_niri_kdl(), "// custom good\nhotkey-overlay { skip-at-startup; }\n").unwrap();
        fs::write(paths.user_config_toml(), "[taskbar]\nenabled = true\n").unwrap();

        let prep_ok = reconcile_and_validate_session_configs(&paths);
        assert!(!prep_ok.used_fallback);
        assert!(promote_to_last_good(&paths).unwrap());
        // Second call with identical contents is a no-op (no churn).
        assert!(!promote_to_last_good(&paths).unwrap());

        // 2. Break both user niri.kdl and config.toml AND poison legacy ~/.config/niri/config.kdl.
        fs::write(paths.user_niri_kdl(), "BROKEN_SYNTAX !!!").unwrap();
        fs::write(paths.user_config_toml(), "[broken\n====").unwrap();
        fs::remove_file(paths.legacy_niri_kdl()).unwrap();
        fs::write(paths.legacy_niri_kdl(), "BROKEN_SYNTAX legacy regular poison").unwrap();

        let prep_rep = reconcile_and_validate_session_configs(&paths);
        assert!(prep_rep.used_fallback);
        assert_eq!(prep_rep.fallback_source, Some(FallbackConfigSource::LastGood));
        let rec = prep_rep.recovery_record.unwrap();
        assert!(rec.pending_notice);
        assert!(!rec.root_rollback_triggered);
        assert_eq!(rec.reason, SessionRecoveryReason::PrelaunchValidationFailed);
        assert!(fs::read_to_string(paths.user_niri_kdl()).unwrap().contains("custom good"));
        assert!(fs::read_to_string(paths.user_config_toml()).unwrap().contains("enabled = true"));
        assert!(fs::symlink_metadata(paths.legacy_niri_kdl())
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(
            fs::metadata(&paths.broken_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );

        // 3. Quarantine retention cap keeps <= 10 backups per filename.
        for i in 0..14 {
            quarantine_broken_bytes(&paths, "niri.kdl", format!("BROKEN_{i}").as_bytes()).unwrap();
        }
        let niri_baks: Vec<_> = fs::read_dir(&paths.broken_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("niri.kdl."))
            .collect();
        assert_eq!(niri_baks.len(), MAX_BROKEN_BACKUPS_PER_FILE);

        // 4. Dismiss -> reset to system default -> restore from last_good.
        assert!(dismiss_recovery_notice(&paths).unwrap());
        assert!(!dismiss_recovery_notice(&paths).unwrap());
        let reset_rec = reset_to_system_default(&paths).unwrap();
        assert_eq!(reset_rec.fallback_source, FallbackConfigSource::SystemDefault);
        assert!(!fs::read_to_string(paths.user_niri_kdl()).unwrap().contains("custom good"));

        let restored_rec = restore_from_last_good(&paths).unwrap();
        assert_eq!(restored_rec.fallback_source, FallbackConfigSource::LastGood);
        assert!(fs::read_to_string(paths.user_niri_kdl()).unwrap().contains("custom good"));

        // 5. Symlinked user_niri_kdl must NOT be followed/copied into broken_config and gets replaced cleanly.
        let outside_secret = tmp.path().join("outside-secret-broken");
        fs::write(&outside_secret, "SECRET_TOKEN_BROKEN_SYNTAX\n").unwrap();
        fs::remove_file(paths.user_niri_kdl()).unwrap();
        symlink(&outside_secret, paths.user_niri_kdl()).unwrap();
        let sym_rep = reconcile_and_validate_session_configs(&paths);
        assert!(sym_rep.used_fallback);
        assert!(!fs::symlink_metadata(paths.user_niri_kdl())
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(
            fs::read_to_string(&outside_secret).unwrap(),
            "SECRET_TOKEN_BROKEN_SYNTAX\n"
        );
        for entry in fs::read_dir(&paths.broken_dir).unwrap().flatten() {
            let content = fs::read_to_string(entry.path()).unwrap_or_default();
            assert!(!content.contains("SECRET_TOKEN_BROKEN_SYNTAX"));
        }
    }

    #[test]
    fn early_crash_quarantines_custom_config_but_passes_through_identical_system_default() {
        let tmp = TempDir::new().unwrap();
        let paths = make_test_paths(&tmp);

        // 1. User running stock /etc/solarui/niri.kdl with zero customization -> returns None
        //    so solar-session-wrapper can trigger pixman software rendering fallback.
        let prep_stock = reconcile_and_validate_session_configs(&paths);
        assert!(!prep_stock.used_fallback);
        assert!(handle_early_compositor_crash(&paths, &prep_stock, "exit 1").is_none());

        // 2. User edits niri.kdl (valid syntax, e.g. broken GPU/output rule causing early crash) ->
        //    early crash swaps back to SystemDefault (or LastGood) and records EarlyCompositorCrash.
        fs::write(paths.user_niri_kdl(), "output \"DP-99\" { off; }\n").unwrap();
        let prep_custom = reconcile_and_validate_session_configs(&paths);
        assert!(!prep_custom.used_fallback);
        let recovered = handle_early_compositor_crash(&paths, &prep_custom, "exit 1").unwrap();
        assert!(recovered.used_fallback);
        let rec = recovered.recovery_record.unwrap();
        assert_eq!(rec.reason, SessionRecoveryReason::EarlyCompositorCrash);
        assert!(rec.pending_notice);
        assert!(!rec.root_rollback_triggered);
        assert_eq!(rec.broken_backups.len(), 1);
    }
}
