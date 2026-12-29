//! Bootloader-agnostic boot state representation, `boot-state.json`, and 1024-byte `grubenv` adapter.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::error::BootStateError;

/// Exact byte length required for every GRUB Environment Block (`grubenv`).
pub const GRUBENV_SIZE: usize = 1024;
/// Exact GRUB Environment Block magic header.
pub const GRUBENV_HEADER: &[u8] = b"# GRUB Environment Block\n";
const BOOT_STATE_FILE: &str = "boot-state.json";
const DEFAULT_GRUB2_EDITENV: &str = "/usr/bin/grub2-editenv";
const DEFAULT_GRUB2_MKCONFIG: &str = "/usr/bin/grub2-mkconfig";
const DEFAULT_GRUB2_SCRIPT_CHECK: &str = "/usr/bin/grub2-script-check";
const DEFAULT_SHA256SUM_BIN: &str = "/usr/bin/sha256sum";

/// Persistent transaction progress flag written to `/boot` (`grubenv` + `boot-state.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BootTxnFlag {
    #[default]
    Idle,
    Pending,
    Done,
}

impl BootTxnFlag {
    /// Returns the string stored in `grubenv` under `blaze_txn`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Pending => "pending",
            Self::Done => "done",
        }
    }

    /// Parses `blaze_txn` from `grubenv`.
    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim() {
            "idle" => Some(Self::Idle),
            "pending" => Some(Self::Pending),
            "done" => Some(Self::Done),
            _ => None,
        }
    }
}

/// Supported bootloader adapter backends (`03-acilis-durum-makinesi.md` Section 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BootloaderKind {
    Grub,
    LimineDegraded,
    SystemdBootStub,
    FileOnly,
}

/// Persistent bootloader-independent state synchronized across `/boot/blaze-generations/boot-state.json`
/// and `/boot/grub2/grubenv`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootAdapterState {
    pub schema_version: u32,
    pub blaze_txn: BootTxnFlag,
    pub boot_tries: u32,
    pub blaze_active_gen: Option<String>,
    #[serde(default)]
    pub blaze_active_entry: Option<String>,
    pub blaze_fallback_gen: Option<String>,
    pub blaze_fallback_entry: Option<String>,
    #[serde(default)]
    pub blaze_fallback_kernel: Option<String>,
    #[serde(default)]
    pub blaze_boot_mode: Option<String>,
    pub boot_counter: u32,
    pub boot_success: u32,
    pub bere_escalation: bool,
    pub post_rollback_guard_gen: Option<String>,
    pub updated_at: String,
}

impl Default for BootAdapterState {
    fn default() -> Self {
        Self {
            schema_version: 1,
            blaze_txn: BootTxnFlag::Idle,
            boot_tries: 0,
            blaze_active_gen: None,
            blaze_active_entry: None,
            blaze_fallback_gen: None,
            blaze_fallback_entry: None,
            blaze_fallback_kernel: None,
            blaze_boot_mode: None,
            boot_counter: 0,
            boot_success: 1,
            bere_escalation: false,
            post_rollback_guard_gen: None,
            updated_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        }
    }
}

impl BootAdapterState {
    /// Validates invariants on deserialized `BootAdapterState`.
    pub fn validate(&self) -> Result<(), BootStateError> {
        if self.schema_version != 1 {
            return Err(BootStateError::Validation(format!(
                "unsupported boot-state schema_version {} (expected 1)",
                self.schema_version
            )));
        }
        for (name, val) in [
            ("blaze_active_gen", &self.blaze_active_gen),
            ("blaze_active_entry", &self.blaze_active_entry),
            ("blaze_fallback_gen", &self.blaze_fallback_gen),
            ("blaze_fallback_entry", &self.blaze_fallback_entry),
            ("blaze_fallback_kernel", &self.blaze_fallback_kernel),
            ("blaze_boot_mode", &self.blaze_boot_mode),
            ("post_rollback_guard_gen", &self.post_rollback_guard_gen),
        ] {
            if let Some(v) = val {
                validate_env_value(name, v)?;
            }
        }
        for (field, val) in [
            ("blaze_fallback_gen", &self.blaze_fallback_gen),
            ("blaze_fallback_kernel", &self.blaze_fallback_kernel),
        ] {
            if let Some(ref v) = val {
                if v.is_empty()
                    || v.contains('/')
                    || v.contains("..")
                    || v.chars().any(char::is_whitespace)
                {
                    return Err(BootStateError::Validation(format!(
                        "invalid {field} '{v}'"
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Abstract bootloader adapter trait implemented by GRUB, Limine, and systemd-boot adapters.
pub trait BootloaderAdapter {
    /// Identifies the active bootloader adapter backend.
    fn kind(&self) -> BootloaderKind;
    /// Reads persisted boot state from the adapter backend.
    fn load_state(&self) -> Result<BootAdapterState, BootStateError>;
    /// Persists boot state atomically to the adapter backend.
    fn save_state(&self, state: &BootAdapterState) -> Result<(), BootStateError>;
}

fn validate_env_key(key: &str) -> Result<(), BootStateError> {
    if key.is_empty()
        || key.contains('=')
        || key.contains('\n')
        || key.contains('\r')
        || key.contains('\0')
        || key.starts_with('#')
    {
        return Err(BootStateError::Validation(format!(
            "invalid grubenv variable key '{key}'"
        )));
    }
    Ok(())
}

fn validate_env_value(key: &str, val: &str) -> Result<(), BootStateError> {
    if val.contains('\n') || val.contains('\r') || val.contains('\0') {
        return Err(BootStateError::Validation(format!(
            "grubenv value for '{key}' contains forbidden control characters"
        )));
    }
    Ok(())
}

fn sync_dir(dir: &Path) -> Result<(), BootStateError> {
    let f = File::open(dir)?;
    f.sync_all()?;
    Ok(())
}

fn quarantine_corrupt_file(path: &Path, reason: &str) -> BootStateError {
    let stamp = Utc::now().format("%Y%m%dT%H%M%S%6fZ");
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("boot-state.json");
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let mut dst = parent.join(format!("{fname}.corrupt-{stamp}"));
    if dst.exists() {
        dst = parent.join(format!("{fname}.corrupt-{stamp}.bak"));
    }
    let _ = fs::rename(path, &dst);
    let _ = sync_dir(parent);
    BootStateError::IntegrityOrCompat(format!(
        "corrupt state file {} quarantined to {}: {reason}",
        path.display(),
        dst.display()
    ))
}

pub(crate) fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), BootStateError> {
    let parent = path.parent().ok_or_else(|| {
        BootStateError::Validation(format!("path has no parent directory: {}", path.display()))
    })?;
    fs::create_dir_all(parent)?;
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| BootStateError::Validation(format!("serialize JSON: {e}")))?;

    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(&bytes)?;
    tmp.write_all(b"\n")?;
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o644))?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| BootStateError::Io(e.error))?;
    sync_dir(parent)?;
    Ok(())
}

/// Parses a raw 1024-byte GRUB Environment Block (`grubenv`).
pub fn parse_grubenv_block(bytes: &[u8]) -> Result<BTreeMap<String, String>, BootStateError> {
    if bytes.len() != GRUBENV_SIZE {
        return Err(BootStateError::IntegrityOrCompat(format!(
            "invalid grubenv length {} bytes (expected {})",
            bytes.len(),
            GRUBENV_SIZE
        )));
    }
    if !bytes.starts_with(GRUBENV_HEADER) {
        return Err(BootStateError::IntegrityOrCompat(
            "invalid grubenv header (expected '# GRUB Environment Block\\n')".into(),
        ));
    }

    let body = &bytes[GRUBENV_HEADER.len()..];
    let text = String::from_utf8_lossy(body);
    let mut map = BTreeMap::new();
    for raw_line in text.split('\n') {
        let trimmed = raw_line.trim_end_matches('#');
        if trimmed.is_empty() || raw_line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = raw_line.split_once('=') {
            if !k.is_empty() {
                map.insert(k.to_owned(), v.to_owned());
            }
        }
    }
    Ok(map)
}

/// Encodes variables into an exact 1024-byte `#`-padded GRUB Environment Block.
pub fn encode_grubenv_block(vars: &BTreeMap<String, String>) -> Result<[u8; GRUBENV_SIZE], BootStateError> {
    let mut out = [b'#'; GRUBENV_SIZE];
    let mut pos = 0usize;
    out[..GRUBENV_HEADER.len()].copy_from_slice(GRUBENV_HEADER);
    pos += GRUBENV_HEADER.len();

    for (k, v) in vars {
        validate_env_key(k)?;
        validate_env_value(k, v)?;
        let line = format!("{k}={v}\n");
        let line_bytes = line.as_bytes();
        if pos + line_bytes.len() > GRUBENV_SIZE {
            return Err(BootStateError::Validation(format!(
                "grubenv capacity (1024 bytes) exceeded while encoding key '{k}'"
            )));
        }
        out[pos..pos + line_bytes.len()].copy_from_slice(line_bytes);
        pos += line_bytes.len();
    }
    Ok(out)
}

fn write_grubenv_inplace(path: &Path, block: &[u8; GRUBENV_SIZE]) -> Result<(), BootStateError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(path)?;
    file.seek(SeekFrom::Start(0))?;
    file.set_len(GRUBENV_SIZE as u64)?;
    file.write_all(block)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o644))?;
    file.sync_all()?;
    if let Some(parent) = path.parent() {
        sync_dir(parent)?;
    }
    Ok(())
}

/// Canonical JSON state adapter under `<boot_root>/blaze-generations/boot-state.json`.
#[derive(Debug, Clone)]
pub struct FileBootAdapter {
    path: PathBuf,
}

impl FileBootAdapter {
    /// Creates an adapter storing state at `<boot_root>/blaze-generations/boot-state.json`.
    pub fn from_boot_root(boot_root: &Path) -> Self {
        Self {
            path: boot_root.join("blaze-generations").join(BOOT_STATE_FILE),
        }
    }

    /// Returns the JSON file path backing this adapter.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl BootloaderAdapter for FileBootAdapter {
    fn kind(&self) -> BootloaderKind {
        BootloaderKind::FileOnly
    }

    fn load_state(&self) -> Result<BootAdapterState, BootStateError> {
        if !self.path.is_file() {
            return Ok(BootAdapterState::default());
        }
        let raw = fs::read(&self.path)?;
        let state: BootAdapterState = match serde_json::from_slice(&raw) {
            Ok(parsed) => parsed,
            Err(err) => return Err(quarantine_corrupt_file(&self.path, &err.to_string())),
        };
        if let Err(err) = state.validate() {
            return Err(quarantine_corrupt_file(&self.path, &err.to_string()));
        }
        Ok(state)
    }

    fn save_state(&self, state: &BootAdapterState) -> Result<(), BootStateError> {
        state.validate()?;
        atomic_write_json(&self.path, state)
    }
}

/// GRUB adapter reading and writing `<boot_root>/grub2/grubenv`.
#[derive(Debug, Clone)]
pub struct GrubenvAdapter {
    grubenv_path: PathBuf,
    editenv_bin: PathBuf,
}

impl GrubenvAdapter {
    /// Creates a GRUB `grubenv` adapter respecting `BLAZE_GRUB2_EDITENV_BIN` override.
    pub fn new(grubenv_path: PathBuf) -> Self {
        let editenv_bin = std::env::var_os("BLAZE_GRUB2_EDITENV_BIN")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_GRUB2_EDITENV));
        Self {
            grubenv_path,
            editenv_bin,
        }
    }

    /// Returns the `<boot_root>/grub2/grubenv` path.
    pub fn path(&self) -> &Path {
        &self.grubenv_path
    }

    /// Reads raw variables stored in `grubenv` (returns empty map if absent).
    pub fn read_vars(&self) -> Result<BTreeMap<String, String>, BootStateError> {
        if !self.grubenv_path.is_file() {
            return Ok(BTreeMap::new());
        }
        let bytes = fs::read(&self.grubenv_path)?;
        parse_grubenv_block(&bytes)
    }

    /// Applies key updates cleanly via `grub2-editenv` (preserving blocks) or pure-Rust 1024-byte writer.
    pub fn apply_patch(
        &self,
        sets: &[(&str, &str)],
        unsets: &[&str],
    ) -> Result<BTreeMap<String, String>, BootStateError> {
        let mut vars = if self.grubenv_path.is_file() {
            self.read_vars()?
        } else {
            let empty = encode_grubenv_block(&BTreeMap::new())?;
            write_grubenv_inplace(&self.grubenv_path, &empty)?;
            BTreeMap::new()
        };

        let existing_unsets: Vec<&str> = unsets
            .iter()
            .copied()
            .filter(|k| vars.contains_key(*k))
            .collect();
        for k in unsets {
            vars.remove(*k);
        }
        for (k, v) in sets {
            validate_env_key(k)?;
            validate_env_value(k, v)?;
            vars.insert((*k).to_owned(), (*v).to_owned());
        }

        // Validate final 1024-byte grubenv capacity before invoking grub2-editenv.
        let block = encode_grubenv_block(&vars)?;

        if self.editenv_bin.is_file() {
            // Unset stale keys BEFORE setting new keys so bytes are reclaimed first and
            // long kernelopts cannot trigger a transient 1024-byte overflow during transitions.
            if !existing_unsets.is_empty() {
                let mut cmd = Command::new(&self.editenv_bin);
                cmd.arg(&self.grubenv_path).arg("unset");
                for k in &existing_unsets {
                    cmd.arg(k);
                }
                let out = cmd.output().map_err(|e| BootStateError::CommandFailed {
                    cmd: self.editenv_bin.display().to_string(),
                    reason: e.to_string(),
                })?;
                if !out.status.success() {
                    return Err(BootStateError::CommandFailed {
                        cmd: format!("{} unset", self.editenv_bin.display()),
                        reason: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
                    });
                }
            }
            if !sets.is_empty() {
                let mut cmd = Command::new(&self.editenv_bin);
                cmd.arg(&self.grubenv_path).arg("set");
                for (k, v) in sets {
                    cmd.arg(format!("{k}={v}"));
                }
                let out = cmd.output().map_err(|e| BootStateError::CommandFailed {
                    cmd: self.editenv_bin.display().to_string(),
                    reason: e.to_string(),
                })?;
                if !out.status.success() {
                    return Err(BootStateError::CommandFailed {
                        cmd: format!("{} set", self.editenv_bin.display()),
                        reason: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
                    });
                }
            }
            return self.read_vars();
        }

        write_grubenv_inplace(&self.grubenv_path, &block)?;
        Ok(vars)
    }

    /// Reads `BootAdapterState` fields present in `grubenv`.
    pub fn apply_vars_to_state(
        vars: &BTreeMap<String, String>,
        state: &mut BootAdapterState,
    ) {
        if let Some(txn) = vars.get("blaze_txn").and_then(|v| BootTxnFlag::parse_str(v)) {
            state.blaze_txn = txn;
        }
        if let Some(tries) = vars.get("boot_tries").and_then(|v| v.trim().parse::<u32>().ok()) {
            state.boot_tries = tries;
        }
        if vars.contains_key("blaze_active_gen") {
            state.blaze_active_gen = vars
                .get("blaze_active_gen")
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
        }
        if vars.contains_key("blaze_active_entry") {
            state.blaze_active_entry = vars
                .get("blaze_active_entry")
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
        }
        if vars.contains_key("blaze_fallback_gen") {
            state.blaze_fallback_gen = vars
                .get("blaze_fallback_gen")
                .map(|s| s.trim().to_owned())
                .filter(|s| {
                    !s.is_empty()
                        && !s.contains('/')
                        && !s.contains("..")
                        && !s.chars().any(char::is_whitespace)
                });
        }
        if vars.contains_key("blaze_fallback_entry") {
            state.blaze_fallback_entry = vars
                .get("blaze_fallback_entry")
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
        }
        if vars.contains_key("blaze_fallback_kernel") {
            state.blaze_fallback_kernel = vars
                .get("blaze_fallback_kernel")
                .map(|s| s.trim().to_owned())
                .filter(|s| {
                    !s.is_empty()
                        && !s.contains('/')
                        && !s.contains("..")
                        && !s.chars().any(char::is_whitespace)
                });
        }
        if vars.contains_key("blaze_boot_mode") {
            state.blaze_boot_mode = vars
                .get("blaze_boot_mode")
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
        }
        if let Some(raw_cnt) = vars.get("boot_counter") {
            let trimmed = raw_cnt.trim();
            if trimmed == "-1" {
                // Normalize stale Fedora 08_fallback_counting sentinel to active fault count.
                state.boot_counter = 1;
            } else if let Ok(cnt) = trimmed.parse::<u32>() {
                state.boot_counter = cnt;
            }
        }
        if let Some(succ) = vars
            .get("boot_success")
            .and_then(|v| v.trim().parse::<u32>().ok())
        {
            state.boot_success = succ;
        }
        state.bere_escalation = vars
            .get("blaze_recovery")
            .is_some_and(|rec| matches!(rec.trim(), "alert" | "1"));
    }

    /// Reads GRUB's `saved_entry` variable if present and non-empty.
    pub fn read_saved_entry(&self) -> Result<Option<String>, BootStateError> {
        let vars = self.read_vars()?;
        Ok(vars
            .get("saved_entry")
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()))
    }

    /// Atomically updates `saved_entry` inside `grubenv`.
    pub fn set_saved_entry(&self, entry_id: &str) -> Result<(), BootStateError> {
        let trimmed = entry_id.trim();
        if trimmed.is_empty() {
            return Err(BootStateError::Validation(
                "saved_entry cannot be empty".into(),
            ));
        }
        self.apply_patch(&[("saved_entry", trimmed)], &[])?;
        Ok(())
    }
}

impl BootloaderAdapter for GrubenvAdapter {
    fn kind(&self) -> BootloaderKind {
        BootloaderKind::Grub
    }

    fn load_state(&self) -> Result<BootAdapterState, BootStateError> {
        let mut st = BootAdapterState::default();
        let vars = self.read_vars()?;
        Self::apply_vars_to_state(&vars, &mut st);
        Ok(st)
    }

    fn save_state(&self, state: &BootAdapterState) -> Result<(), BootStateError> {
        state.validate()?;
        let tries_s = state.boot_tries.to_string();
        let counter_s = state.boot_counter.to_string();
        let success_s = state.boot_success.to_string();

        let mut sets: Vec<(&str, &str)> = vec![
            ("blaze_txn", state.blaze_txn.as_str()),
            ("boot_tries", &tries_s),
            ("boot_counter", &counter_s),
            ("boot_success", &success_s),
        ];
        let mut unsets: Vec<&str> = Vec::new();

        if let Some(ref g) = state.blaze_active_gen {
            sets.push(("blaze_active_gen", g.as_str()));
        } else {
            unsets.push("blaze_active_gen");
        }
        if let Some(ref e) = state.blaze_active_entry {
            sets.push(("blaze_active_entry", e.as_str()));
        } else {
            unsets.push("blaze_active_entry");
        }
        if let Some(ref g) = state.blaze_fallback_gen {
            sets.push(("blaze_fallback_gen", g.as_str()));
        } else {
            unsets.push("blaze_fallback_gen");
        }
        if let Some(ref e) = state.blaze_fallback_entry {
            sets.push(("blaze_fallback_entry", e.as_str()));
        } else {
            unsets.push("blaze_fallback_entry");
        }
        if let Some(ref k) = state.blaze_fallback_kernel {
            sets.push(("blaze_fallback_kernel", k.as_str()));
        } else {
            unsets.push("blaze_fallback_kernel");
        }
        if let Some(ref m) = state.blaze_boot_mode {
            sets.push(("blaze_boot_mode", m.as_str()));
        } else {
            unsets.push("blaze_boot_mode");
        }
        if state.bere_escalation {
            sets.push(("blaze_recovery", "alert"));
        } else {
            unsets.push("blaze_recovery");
        }

        self.apply_patch(&sets, &unsets)?;
        Ok(())
    }
}

/// Detects the active bootloader adapter (`Grub`, `LimineDegraded`, or `FileOnly`) from explicit
/// overrides, `BLAZE_BOOTLOADER`, `/etc/blazeos-bootloader-choice`, and on-disk ESP markers.
pub fn detect_active_bootloader(
    target_root: &Path,
    boot_root: &Path,
    esp_root: &Path,
    explicit_grubenv: bool,
    grub_path: &Path,
    bootloader_override: Option<BootloaderKind>,
) -> BootloaderKind {
    if let Some(kind) = bootloader_override {
        return kind;
    }
    if let Some(raw_env) = std::env::var_os("BLAZE_BOOTLOADER").filter(|v| !v.is_empty()) {
        match raw_env.to_string_lossy().trim().to_ascii_lowercase().as_str() {
            "limine" | "limine_degraded" | "limine-degraded" => {
                return BootloaderKind::LimineDegraded
            }
            "grub" | "grub2" => return BootloaderKind::Grub,
            "file" | "file_only" | "file-only" => return BootloaderKind::FileOnly,
            _ => {}
        }
    }

    let choice_path = target_root.join("etc/blazeos-bootloader-choice");
    let choice = fs::read_to_string(&choice_path)
        .ok()
        .map(|s| s.trim().to_ascii_lowercase());
    let has_limine_bin = esp_root.join("EFI/limine/BOOTX64.EFI").is_file()
        || esp_root.join("EFI/limine/BOOTAA64.EFI").is_file()
        || esp_root.join("EFI/limine/limine.conf").is_file()
        || boot_root.join("limine-bios.sys").is_file()
        || boot_root.join("limine/limine-bios.sys").is_file();
    let has_limine_fallback_marker = esp_root.join("EFI/limine/limine.conf").is_file()
        && (esp_root.join("EFI/BOOT/BOOTX64.EFI.grub-backup").is_file()
            || esp_root.join("EFI/BOOT/BOOTAA64.EFI.grub-backup").is_file());

    let grub_present =
        explicit_grubenv || grub_path.is_file() || grub_path.parent().is_some_and(Path::is_dir);

    match choice.as_deref() {
        Some("limine") if has_limine_bin || has_limine_fallback_marker => {
            BootloaderKind::LimineDegraded
        }
        Some("grub") | Some("grub2") if grub_present => BootloaderKind::Grub,
        _ if has_limine_fallback_marker => BootloaderKind::LimineDegraded,
        _ if grub_present => BootloaderKind::Grub,
        _ => BootloaderKind::FileOnly,
    }
}

/// Composite adapter keeping `<boot_root>/blaze-generations/boot-state.json`,
/// `<boot_root>/grub2/grubenv`, and Limine ESP configuration synchronized.
#[derive(Debug, Clone)]
pub struct CompositeBootAdapter {
    file: FileBootAdapter,
    grub: GrubenvAdapter,
    explicit_grubenv: bool,
    detected_kind: BootloaderKind,
}

impl CompositeBootAdapter {
    /// Constructs a composite adapter from `boot_root` and optional `grubenv` override.
    pub fn new(boot_root: &Path, grubenv_override: Option<&Path>) -> Self {
        let inferred_target = boot_root
            .parent()
            .filter(|_| boot_root.file_name().and_then(|n| n.to_str()) == Some("boot"))
            .unwrap_or_else(|| Path::new("/"));
        let inferred_esp = boot_root.join("efi");
        Self::from_options(
            inferred_target,
            boot_root,
            &inferred_esp,
            grubenv_override,
            None,
        )
    }

    /// Constructs a composite adapter with explicit `target_root`, `boot_root`, `esp_root`,
    /// optional `grubenv` path, and optional bootloader kind override.
    pub fn from_options(
        target_root: &Path,
        boot_root: &Path,
        esp_root: &Path,
        grubenv_override: Option<&Path>,
        bootloader_override: Option<BootloaderKind>,
    ) -> Self {
        let env_override = std::env::var_os("BLAZE_GRUBENV_PATH")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let explicit = grubenv_override.is_some() || env_override.is_some();
        let grub_path = grubenv_override
            .map(Path::to_path_buf)
            .or(env_override)
            .unwrap_or_else(|| boot_root.join("grub2/grubenv"));
        let detected_kind = detect_active_bootloader(
            target_root,
            boot_root,
            esp_root,
            explicit,
            &grub_path,
            bootloader_override,
        );
        Self {
            file: FileBootAdapter::from_boot_root(boot_root),
            grub: GrubenvAdapter::new(grub_path),
            explicit_grubenv: explicit,
            detected_kind,
        }
    }

    fn grub_present(&self) -> bool {
        self.explicit_grubenv
            || self.grub.path().is_file()
            || self.grub.path().parent().is_some_and(Path::is_dir)
    }

    /// Returns reference to inner `GrubenvAdapter`.
    pub fn grub_adapter(&self) -> &GrubenvAdapter {
        &self.grub
    }

    /// Returns reference to inner `FileBootAdapter`.
    pub fn file_adapter(&self) -> &FileBootAdapter {
        &self.file
    }

    /// Reads GRUB's `saved_entry` when GRUB is active or mirrored.
    pub fn read_saved_entry(&self) -> Result<Option<String>, BootStateError> {
        if !self.grub.path().is_file() {
            return Ok(None);
        }
        self.grub.read_saved_entry()
    }

    /// Sets GRUB's `saved_entry` when the GRUB environment file/directory is present.
    pub fn set_saved_entry(&self, entry_id: &str) -> Result<(), BootStateError> {
        if (self.detected_kind == BootloaderKind::Grub || self.grub_present())
            && !entry_id.trim().is_empty()
        {
            self.grub.set_saved_entry(entry_id)?;
        }
        Ok(())
    }
}

impl BootloaderAdapter for CompositeBootAdapter {
    fn kind(&self) -> BootloaderKind {
        self.detected_kind
    }

    fn load_state(&self) -> Result<BootAdapterState, BootStateError> {
        let mut st = self.file.load_state()?;
        if self.detected_kind == BootloaderKind::Grub && self.grub.path().is_file() {
            let vars = self.grub.read_vars()?;
            GrubenvAdapter::apply_vars_to_state(&vars, &mut st);
        }
        Ok(st)
    }

    fn save_state(&self, state: &BootAdapterState) -> Result<(), BootStateError> {
        let mut stamped = state.clone();
        stamped.updated_at = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
        self.file.save_state(&stamped)?;
        if self.detected_kind == BootloaderKind::Grub || self.grub_present() {
            self.grub.save_state(&stamped)?;
        }
        Ok(())
    }
}

/// Host `/boot` filesystem and GRUB2 readiness diagnostics (`03-acilis-durum-makinesi.md` Section 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrubSupportInfo {
    pub boot_fstype: String,
    pub grub_save_env_supported: bool,
    pub grub_cfg_present: bool,
    pub grubenv_present: bool,
    pub fallback_counting_neutralized: bool,
    pub saved_entry: Option<String>,
    pub warnings: Vec<String>,
}

fn detect_fstype_statfs(path: &Path) -> Option<String> {
    let target = if path.exists() {
        path
    } else {
        path.parent()?
    };
    let cpath = std::ffi::CString::new(target.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statfs(cpath.as_ptr(), &mut st) };
    if rc != 0 {
        return None;
    }
    let ftype = st.f_type as u64;
    let name = match ftype {
        0xEF53 => "ext4",
        0x4D44 => "vfat",
        0x9123_683E => "btrfs",
        0x5846_5342 => "xfs",
        0x0102_1994 => "tmpfs",
        _ => return None,
    };
    Some(name.to_owned())
}

pub(crate) fn detect_boot_fstype(boot_root: &Path) -> String {
    if let Some(fs_name) = detect_fstype_statfs(boot_root) {
        return fs_name;
    }
    if let Ok(out) = Command::new("/usr/bin/findmnt")
        .args(["-n", "-o", "FSTYPE", "--target"])
        .arg(boot_root)
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !s.is_empty() {
                return s;
            }
        }
    }
    "unknown".to_owned()
}

/// Inspects whether `<boot_root>` supports GRUB `save_env`, checks `grub.cfg`/`grubenv` presence,
/// and reports whether Fedora's OSTree-style `/etc/grub.d/08_fallback_counting` is neutralized.
pub fn inspect_grub_support(
    target_root: &Path,
    boot_root: &Path,
    grubenv_override: Option<&Path>,
) -> Result<GrubSupportInfo, BootStateError> {
    let boot_fstype = detect_boot_fstype(boot_root);
    let grub_save_env_supported = matches!(
        boot_fstype.as_str(),
        "ext2" | "ext3" | "ext4" | "vfat" | "fat" | "msdos"
    );
    let grub_cfg_present = boot_root.join("grub2/grub.cfg").is_file();
    let grub_adapter = GrubenvAdapter::new(
        grubenv_override
            .map(Path::to_path_buf)
            .unwrap_or_else(|| boot_root.join("grub2/grubenv")),
    );
    let grubenv_present = grub_adapter.path().is_file();
    let saved_entry = if grubenv_present {
        grub_adapter.read_saved_entry().ok().flatten()
    } else {
        None
    };

    let fb_hook = target_root.join("etc/grub.d/08_fallback_counting");
    let fallback_counting_neutralized = match fs::metadata(&fb_hook) {
        Ok(m) => (m.permissions().mode() & 0o111) == 0,
        Err(_) => true,
    };

    let mut warnings = Vec::new();
    if !grub_save_env_supported {
        warnings.push(format!(
            "/boot filesystem '{boot_fstype}' does not support GRUB save_env pre-boot counters (ext2/ext3/ext4 or vfat required)"
        ));
    }
    if !fallback_counting_neutralized {
        warnings.push(format!(
            "{} is executable and may clobber boot_counter / default=1; run blaze-bootctl grub-sync",
            fb_hook.display()
        ));
    }

    Ok(GrubSupportInfo {
        boot_fstype,
        grub_save_env_supported,
        grub_cfg_present,
        grubenv_present,
        fallback_counting_neutralized,
        saved_entry,
        warnings,
    })
}

/// Clears executable bits (`0o644`) on `<target_root>/etc/grub.d/08_fallback_counting` if present
/// so OSTree `default=1` / `boot_counter=-1` fallback logic never overrides `09_berp`.
pub fn neutralize_ostree_fallback_counting(target_root: &Path) -> Result<bool, BootStateError> {
    let fb_hook = target_root.join("etc/grub.d/08_fallback_counting");
    if !fb_hook.is_file() {
        return Ok(false);
    }
    let mode = fs::metadata(&fb_hook)?.permissions().mode();
    if (mode & 0o111) == 0 {
        return Ok(false);
    }
    fs::set_permissions(&fb_hook, fs::Permissions::from_mode(0o644))?;
    Ok(true)
}

/// Computes hex-encoded SHA-256 of arbitrary bytes using `/usr/bin/sha256sum`
/// (or `BLAZE_SHA256SUM_BIN`).
pub(crate) fn sha256_bytes(payload: &[u8]) -> Result<String, BootStateError> {
    let bin = std::env::var_os("BLAZE_SHA256SUM_BIN")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_SHA256SUM_BIN));

    let mut child = Command::new(&bin)
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| BootStateError::CommandFailed {
            cmd: bin.display().to_string(),
            reason: e.to_string(),
        })?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(payload)?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err(BootStateError::CommandFailed {
            cmd: bin.display().to_string(),
            reason: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        });
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let digest = stdout.split_whitespace().next().unwrap_or("").to_owned();
    if digest.len() != 64 {
        return Err(BootStateError::CommandFailed {
            cmd: bin.display().to_string(),
            reason: format!("unexpected sha256sum output '{stdout}'"),
        });
    }
    Ok(digest)
}

/// Computes a deterministic SHA-256 hex digest over `<target_root>/etc/default/grub` and all
/// executable scripts under `<target_root>/etc/grub.d/`.
pub fn compute_grub_scripts_sha256(target_root: &Path) -> Result<String, BootStateError> {
    let mut files: Vec<PathBuf> = Vec::new();
    let default_grub = target_root.join("etc/default/grub");
    if default_grub.is_file() {
        files.push(default_grub);
    }
    let grub_d = target_root.join("etc/grub.d");
    if grub_d.is_dir() {
        let mut scripts: Vec<PathBuf> = fs::read_dir(&grub_d)?
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if !p.is_file() {
                    return None;
                }
                let mode = fs::metadata(&p).ok()?.permissions().mode();
                ((mode & 0o111) != 0).then_some(p)
            })
            .collect();
        scripts.sort();
        files.extend(scripts);
    }

    let mut payload = Vec::new();
    for path in files {
        let rel = path.strip_prefix(target_root).unwrap_or(&path);
        payload.extend_from_slice(rel.as_os_str().as_bytes());
        payload.push(0);
        let content = fs::read(&path)?;
        payload.extend_from_slice(&(content.len() as u64).to_le_bytes());
        payload.extend_from_slice(&content);
        payload.push(b'\n');
    }

    sha256_bytes(&payload)
}

fn find_first_executable(env_var: &str, candidates: &[&str]) -> Option<PathBuf> {
    if let Some(v) = std::env::var_os(env_var).filter(|v| !v.is_empty()) {
        let p = PathBuf::from(v);
        if p.is_file() {
            return Some(p);
        }
        return None;
    }
    candidates.iter().map(PathBuf::from).find(|p| p.is_file())
}

/// Regenerates `<boot_root>/grub2/grub.cfg` atomically via a staging file + `grub2-script-check`.
pub fn run_atomic_grub_mkconfig(
    target_root: &Path,
    boot_root: &Path,
) -> Result<bool, BootStateError> {
    let grub2_dir = boot_root.join("grub2");
    if !grub2_dir.is_dir() {
        return Ok(false);
    }

    let mkconfig_env = std::env::var_os("BLAZE_GRUB2_MKCONFIG_BIN").filter(|v| !v.is_empty());
    let use_chroot = mkconfig_env.is_none()
        && target_root != Path::new("/")
        && target_root.join("usr/bin/grub2-mkconfig").is_file()
        && target_root.join("usr/share/grub/grub-mkconfig_lib").is_file()
        && boot_root.starts_with(target_root);

    let staged_name = format!(".grub.cfg.blaze-stage.{}", std::process::id());
    let staged_host = grub2_dir.join(&staged_name);
    let final_cfg = grub2_dir.join("grub.cfg");

    let run_res = if use_chroot {
        let staged_in_target = Path::new("/").join(
            staged_host
                .strip_prefix(target_root)
                .map_err(|_| BootStateError::Validation("grub staging path outside target_root".into()))?,
        );
        Command::new("/usr/bin/chroot")
            .arg(target_root)
            .arg("/usr/bin/grub2-mkconfig")
            .arg("-o")
            .arg(&staged_in_target)
            .env("GRUB_DISABLE_OS_PROBER", "true")
            .output()
    } else {
        let Some(mkconfig_bin) = find_first_executable(
            "BLAZE_GRUB2_MKCONFIG_BIN",
            &[DEFAULT_GRUB2_MKCONFIG, "/usr/sbin/grub2-mkconfig"],
        ) else {
            return Ok(false);
        };
        Command::new(&mkconfig_bin)
            .arg("-o")
            .arg(&staged_host)
            .env("GRUB_DISABLE_OS_PROBER", "true")
            .output()
    };

    let out = run_res.map_err(|e| {
        let _ = fs::remove_file(&staged_host);
        BootStateError::CommandFailed {
            cmd: "grub2-mkconfig".into(),
            reason: e.to_string(),
        }
    })?;
    if !out.status.success() {
        let _ = fs::remove_file(&staged_host);
        return Err(BootStateError::CommandFailed {
            cmd: "grub2-mkconfig".into(),
            reason: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        });
    }

    let staged_len = fs::metadata(&staged_host).map(|m| m.len()).unwrap_or(0);
    if staged_len < 128 {
        let _ = fs::remove_file(&staged_host);
        return Err(BootStateError::CommandFailed {
            cmd: "grub2-mkconfig".into(),
            reason: format!("generated grub.cfg too small ({staged_len} bytes)"),
        });
    }

    if let Some(check_bin) = find_first_executable(
        "BLAZE_GRUB2_SCRIPT_CHECK_BIN",
        &[DEFAULT_GRUB2_SCRIPT_CHECK, "/usr/sbin/grub2-script-check"],
    ) {
        let chk = Command::new(&check_bin)
            .arg(&staged_host)
            .output()
            .map_err(|e| {
                let _ = fs::remove_file(&staged_host);
                BootStateError::CommandFailed {
                    cmd: check_bin.display().to_string(),
                    reason: e.to_string(),
                }
            })?;
        if !chk.status.success() {
            let _ = fs::remove_file(&staged_host);
            return Err(BootStateError::CommandFailed {
                cmd: check_bin.display().to_string(),
                reason: String::from_utf8_lossy(&chk.stderr).trim().to_owned(),
            });
        }
    }

    fs::set_permissions(&staged_host, fs::Permissions::from_mode(0o600))?;
    File::open(&staged_host)?.sync_all()?;
    fs::rename(&staged_host, &final_cfg)?;
    sync_dir(&grub2_dir)?;
    Ok(true)
}
