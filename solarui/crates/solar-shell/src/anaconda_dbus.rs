// ==============================================================================
// BlazeOS Native Fedora 45 Anaconda D-Bus Client & Installer Configuration Bridge
// - Speaks directly to Fedora Anaconda modular D-Bus daemon (/run/anaconda/bus.address)
// - Preserves 100% Blivet storage safety (Btrfs layout_version / LUKS2 / Dual-Boot)
// - Persists BlazeOS desktop/bootloader/profile/BERE Vault choices into
//   /run/anaconda/choices/ (owned by installer user, safe under fs.protected_regular=1)
// ==============================================================================

use anyhow::{anyhow, Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, Proxy};

pub const ANACONDA_BUS_ADDR_FILE: &str = "/run/anaconda/bus.address";
pub const ANACONDA_BACKEND_READY_FLAG: &str = "/run/anaconda/backend_ready";
pub const ANACONDA_CHOICES_DIR: &str = "/run/anaconda/choices";

pub const BUS_BOSS: &str = "org.fedoraproject.Anaconda.Boss";
pub const PATH_BOSS: &str = "/org/fedoraproject/Anaconda/Boss";

pub const BUS_STORAGE: &str = "org.fedoraproject.Anaconda.Modules.Storage";
pub const PATH_STORAGE: &str = "/org/fedoraproject/Anaconda/Modules/Storage";
pub const PATH_DISK_SELECTION: &str = "/org/fedoraproject/Anaconda/Modules/Storage/DiskSelection";
pub const IFACE_DISK_SELECTION: &str = "org.fedoraproject.Anaconda.Modules.Storage.DiskSelection";
pub const PATH_DISK_INIT: &str = "/org/fedoraproject/Anaconda/Modules/Storage/DiskInitialization";
pub const IFACE_DISK_INIT: &str = "org.fedoraproject.Anaconda.Modules.Storage.DiskInitialization";
pub const PATH_DEVICE_TREE: &str = "/org/fedoraproject/Anaconda/Modules/Storage/DeviceTree";
pub const IFACE_DEVICE_TREE_VIEWER: &str =
    "org.fedoraproject.Anaconda.Modules.Storage.DeviceTree.Viewer";
pub const PATH_BOOTLOADER: &str = "/org/fedoraproject/Anaconda/Modules/Storage/Bootloader";
pub const IFACE_BOOTLOADER: &str = "org.fedoraproject.Anaconda.Modules.Storage.Bootloader";
pub const IFACE_PARTITIONING: &str = "org.fedoraproject.Anaconda.Modules.Storage.Partitioning";
pub const IFACE_AUTO_PARTITIONING: &str =
    "org.fedoraproject.Anaconda.Modules.Storage.Partitioning.Automatic";

pub const BUS_LOCALIZATION: &str = "org.fedoraproject.Anaconda.Modules.Localization";
pub const PATH_LOCALIZATION: &str = "/org/fedoraproject/Anaconda/Modules/Localization";

pub const BUS_TIMEZONE: &str = "org.fedoraproject.Anaconda.Modules.Timezone";
pub const PATH_TIMEZONE: &str = "/org/fedoraproject/Anaconda/Modules/Timezone";

pub const BUS_USERS: &str = "org.fedoraproject.Anaconda.Modules.Users";
pub const PATH_USERS: &str = "/org/fedoraproject/Anaconda/Modules/Users";

pub const BUS_NETWORK: &str = "org.fedoraproject.Anaconda.Modules.Network";
pub const PATH_NETWORK: &str = "/org/fedoraproject/Anaconda/Modules/Network";

pub const BUS_RUNTIME: &str = "org.fedoraproject.Anaconda.Modules.Runtime";
pub const PATH_RUNTIME: &str = "/org/fedoraproject/Anaconda/Modules/Runtime";

pub const IFACE_TASK: &str = "org.fedoraproject.Anaconda.Task";

/// Automatic storage partitioning scheme mapped to Anaconda's `PartitioningRequest`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StorageScheme {
    Btrfs,
    Ext4,
}

impl StorageScheme {
    pub fn as_anaconda_scheme(self) -> i32 {
        match self {
            StorageScheme::Btrfs => 1,
            StorageScheme::Ext4 => 0,
        }
    }

    pub fn as_anaconda_fs_type(self) -> &'static str {
        match self {
            StorageScheme::Btrfs => "",
            StorageScheme::Ext4 => "ext4",
        }
    }
}

/// Disk initialization policy mapped to Anaconda's `InitializationMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiskClearMode {
    ClearAll,
    KeepExistingUseFreeSpace,
}

impl DiskClearMode {
    pub fn as_anaconda_init_mode(self) -> i32 {
        match self {
            DiskClearMode::ClearAll => 1,                  // CLEAR_PARTITIONS_ALL
            DiskClearMode::KeepExistingUseFreeSpace => 0, // CLEAR_PARTITIONS_NONE
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InstallConfig {
    pub locale: String,
    pub x_layout: String,
    pub vc_keymap: String,
    pub timezone: String,
    pub ntp_enabled: bool,
    pub selected_disk_id: String,
    pub selected_disk_path: String,
    pub storage_scheme: StorageScheme,
    pub clear_mode: DiskClearMode,
    pub encrypt_disk: bool,
    pub luks_passphrase: String,
    pub allow_removable: bool,
    pub desktop_choice: String,
    pub desktop_profile: String,
    pub usage_profile: String,
    pub remove_solarui: bool,
    pub bootloader_choice: String,
    pub bere_vault_mode: String,
    pub full_name: String,
    pub username: String,
    pub hostname: String,
    pub password: String,
}

impl Default for InstallConfig {
    fn default() -> Self {
        Self {
            locale: "tr_TR.UTF-8".to_string(),
            x_layout: "tr".to_string(),
            vc_keymap: "trq".to_string(),
            timezone: "Europe/Istanbul".to_string(),
            ntp_enabled: true,
            selected_disk_id: String::new(),
            selected_disk_path: String::new(),
            storage_scheme: StorageScheme::Btrfs,
            clear_mode: DiskClearMode::ClearAll,
            encrypt_disk: false,
            luks_passphrase: String::new(),
            allow_removable: false,
            desktop_choice: "solarui".to_string(),
            desktop_profile: "minimal".to_string(),
            usage_profile: "standard".to_string(),
            remove_solarui: false,
            bootloader_choice: "grub2".to_string(),
            bere_vault_mode: "full".to_string(),
            full_name: "Blaze Kullanıcısı".to_string(),
            username: "blaze".to_string(),
            hostname: "blazeos".to_string(),
            password: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AnacondaDiskInfo {
    pub device_id: String,
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub free_bytes: u64,
    pub reclaimable_bytes: u64,
    pub model: String,
    pub bus: String,
    pub removable: bool,
    pub protected: bool,
    pub description: String,
    pub existing_os_names: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AnacondaProbeSnapshot {
    pub backend_connected: bool,
    pub is_efi: bool,
    pub windows_detected: bool,
    pub current_locale: String,
    pub current_layouts: Vec<String>,
    pub current_timezone: String,
    pub current_hostname: String,
    pub disks: Vec<AnacondaDiskInfo>,
    pub existing_systems: Vec<(String, Vec<String>)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StoragePlanAction {
    pub action_type: String,
    pub object_type: String,
    pub device_name: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StorageValidationReport {
    pub error_messages: Vec<String>,
    pub warning_messages: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct StoragePlanReport {
    pub partitioning_path: OwnedObjectPath,
    pub validation: StorageValidationReport,
    pub actions: Vec<StoragePlanAction>,
}

#[derive(Clone, Debug)]
pub struct InstallProgressEvent {
    pub fraction: f64,
    pub stage_title: String,
    pub log_line: String,
    pub finished: bool,
    pub error: Option<String>,
}

/// Validates a Linux POSIX username (excluding reserved live/system accounts).
pub fn validate_username(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return Err("Kullanıcı adı 1-32 karakter arasında olmalı".to_string());
    }
    let bytes = trimmed.as_bytes();
    let first = bytes[0];
    if !(first.is_ascii_lowercase() || first == b'_') {
        return Err("Kullanıcı adı küçük harf veya '_' ile başlamalı".to_string());
    }
    if !bytes
        .iter()
        .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    {
        return Err(
            "Kullanıcı adı yalnızca küçük İngilizce harf, rakam, '-' ve '_' içerebilir"
                .to_string(),
        );
    }
    if matches!(
        trimmed,
        "root" | "liveuser" | "bin" | "daemon" | "adm" | "wheel" | "nobody" | "akrep" | "sddm"
    ) {
        return Err(format!("'{}' sistem hesabı olarak ayrılmıştır", trimmed));
    }
    Ok(())
}

/// Validates an RFC-1123 host label (`1..=63` ASCII alphanumerics or internal `-`).
pub fn validate_hostname(hostname: &str) -> Result<(), String> {
    let trimmed = hostname.trim();
    if trimmed.is_empty() || trimmed.len() > 63 {
        return Err("Bilgisayar adı 1-63 karakter arasında olmalı".to_string());
    }
    if trimmed.starts_with('-') || trimmed.ends_with('-') {
        return Err("Bilgisayar adı '-' ile başlayamaz veya bitemez".to_string());
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(
            "Bilgisayar adı yalnızca küçük ASCII harf, rakam ve '-' içerebilir".to_string(),
        );
    }
    Ok(())
}

/// Validates full installation parameters before dispatching to Anaconda D-Bus.
pub fn validate_install_config(cfg: &InstallConfig, is_efi: bool) -> Result<(), String> {
    if cfg.selected_disk_id.trim().is_empty() {
        return Err("Hedef disk seçilmedi".to_string());
    }
    validate_username(&cfg.username)?;
    validate_hostname(&cfg.hostname)?;
    if cfg.password.len() < 6 {
        return Err("Yönetici parolası en az 6 karakter olmalı".to_string());
    }
    if cfg.encrypt_disk && cfg.luks_passphrase.len() < 8 {
        return Err("LUKS2 disk şifreleme parolası en az 8 karakter olmalı".to_string());
    }
    if cfg.bootloader_choice == "limine" && !is_efi {
        return Err("Limine önyükleyici yalnızca UEFI sistemlerde desteklenir".to_string());
    }
    if !matches!(
        cfg.bootloader_choice.as_str(),
        "grub2" | "grub" | "limine"
    ) {
        return Err(format!("Geçersiz önyükleyici: {}", cfg.bootloader_choice));
    }
    if !matches!(
        cfg.bere_vault_mode.as_str(),
        "full" | "minimal" | "none"
    ) {
        return Err(format!("Geçersiz BERE kasa modu: {}", cfg.bere_vault_mode));
    }
    if !matches!(cfg.desktop_profile.as_str(), "minimal" | "full") {
        return Err(format!("Geçersiz masaüstü profili: {}", cfg.desktop_profile));
    }
    if !matches!(
        cfg.usage_profile.as_str(),
        "light" | "daily" | "office" | "gaming" | "standard" | "developer"
    ) {
        return Err(format!("Geçersiz kullanım profili: {}", cfg.usage_profile));
    }
    Ok(())
}

/// Resolves the Fedora `vc_keymap` corresponding to the selected XKB layout.
pub fn vc_keymap_for_layout(x_layout: &str) -> &'static str {
    match x_layout.trim() {
        "tr" => "trq",
        "de" => "de",
        "fr" => "fr",
        _ => "us",
    }
}

fn owned_str(s: &str) -> OwnedValue {
    OwnedValue::try_from(Value::from(s)).expect("String -> OwnedValue")
}

fn owned_bool(b: bool) -> OwnedValue {
    OwnedValue::try_from(Value::from(b)).expect("bool -> OwnedValue")
}

fn owned_i32(v: i32) -> OwnedValue {
    OwnedValue::try_from(Value::from(v)).expect("i32 -> OwnedValue")
}

fn owned_u32(v: u32) -> OwnedValue {
    OwnedValue::try_from(Value::from(v)).expect("u32 -> OwnedValue")
}

fn owned_str_vec(items: &[&str]) -> OwnedValue {
    let vec_s: Vec<String> = items.iter().map(|s| (*s).to_string()).collect();
    OwnedValue::try_from(Value::from(vec_s)).expect("Vec<String> -> OwnedValue")
}

/// Builds a Fedora 45 Anaconda `PartitioningRequest` D-Bus `a{sv}` map with exact kebab-case keys.
pub fn build_partitioning_request_owned(cfg: &InstallConfig) -> HashMap<String, OwnedValue> {
    let mut map = HashMap::new();
    map.insert(
        "partitioning-scheme".to_string(),
        owned_i32(cfg.storage_scheme.as_anaconda_scheme()),
    );
    map.insert(
        "file-system-type".to_string(),
        owned_str(cfg.storage_scheme.as_anaconda_fs_type()),
    );
    map.insert("excluded-mount-points".to_string(), owned_str_vec(&[]));
    map.insert("reformatted-mount-points".to_string(), owned_str_vec(&[]));
    map.insert("reused-mount-points".to_string(), owned_str_vec(&[]));
    map.insert("removed-mount-points".to_string(), owned_str_vec(&[]));
    map.insert("hibernation".to_string(), owned_bool(false));
    map.insert("encrypted".to_string(), owned_bool(cfg.encrypt_disk));
    map.insert(
        "passphrase".to_string(),
        owned_str(if cfg.encrypt_disk {
            cfg.luks_passphrase.as_str()
        } else {
            ""
        }),
    );
    map.insert("cipher".to_string(), owned_str(""));
    map.insert(
        "luks-version".to_string(),
        owned_str(if cfg.encrypt_disk { "luks2" } else { "" }),
    );
    map.insert("pbkdf".to_string(), owned_str(""));
    map.insert("pbkdf-memory".to_string(), owned_i32(0));
    map.insert("pbkdf-time".to_string(), owned_i32(0));
    map.insert("pbkdf-iterations".to_string(), owned_i32(0));
    map.insert("escrow-certificate".to_string(), owned_str(""));
    map.insert("backup-passphrase-enabled".to_string(), owned_bool(false));
    map.insert("opal-admin-passphrase".to_string(), owned_str(""));
    map
}

/// Builds a Fedora 45 Anaconda `UserData` D-Bus `a{sv}` map with exact kebab-case keys.
pub fn build_user_data_owned(cfg: &InstallConfig) -> HashMap<String, OwnedValue> {
    let mut map = HashMap::new();
    map.insert("name".to_string(), owned_str(cfg.username.trim()));
    map.insert("gecos".to_string(), owned_str(cfg.full_name.trim()));
    map.insert("password".to_string(), owned_str(&cfg.password));
    map.insert("is-crypted".to_string(), owned_bool(false));
    map.insert("lock".to_string(), owned_bool(false));
    map.insert("groups".to_string(), owned_str_vec(&["wheel"]));
    map.insert("shell".to_string(), owned_str("/bin/bash"));
    map.insert("homedir".to_string(), owned_str(""));
    map.insert("uid".to_string(), owned_u32(0));
    map.insert("gid".to_string(), owned_u32(0));
    map.insert("uid-mode".to_string(), owned_str("ID_MODE_USE_DEFAULT"));
    map.insert("gid-mode".to_string(), owned_str("ID_MODE_USE_DEFAULT"));
    map
}

/// Builds a Fedora 45 Anaconda `RebootData` D-Bus `a{sv}` map.
pub fn build_reboot_data_owned(action: i32, eject: bool) -> HashMap<String, OwnedValue> {
    let mut map = HashMap::new();
    map.insert("action".to_string(), owned_i32(action));
    map.insert("eject".to_string(), owned_bool(eject));
    map.insert("kexec".to_string(), owned_bool(false));
    map
}

fn write_atomic_choice(dir: &Path, name: &str, value: &str) -> Result<()> {
    let target = dir.join(name);
    let tmp = dir.join(format!(".{}.tmp.{}", name, std::process::id()));
    {
        let mut f = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o644)
            .open(&tmp)
            .with_context(|| format!("open {}", tmp.display()))?;
        f.write_all(format!("{}\n", value.trim()).as_bytes())?;
        f.sync_all()?;
    }
    fs::rename(&tmp, &target).with_context(|| format!("rename -> {}", target.display()))?;
    Ok(())
}

/// Persists BlazeOS installer selections atomically for `BlazeFinalizeInstallationTask`
/// and `blazeos-provision-bere-vault`.
///
/// Writes into `choices_dir` (`/run/anaconda/choices` when launched from `liveinst`) and
/// mirrors into `/tmp/anaconda_*` only when writable without following symlinks.
pub fn write_blazeos_install_choices(cfg: &InstallConfig, choices_dir: &Path) -> Result<()> {
    fs::create_dir_all(choices_dir)
        .with_context(|| format!("create {}", choices_dir.display()))?;
    let _ = fs::set_permissions(choices_dir, fs::Permissions::from_mode(0o750));

    let effective_remove_solarui = if matches!(
        cfg.desktop_choice.as_str(),
        "solarui" | "solarui_pure" | "solarui_gnome"
    ) {
        "no"
    } else if cfg.remove_solarui {
        "yes"
    } else {
        "no"
    };

    let entries = [
        ("desktop_choice", cfg.desktop_choice.as_str()),
        ("bootloader_choice", cfg.bootloader_choice.as_str()),
        ("desktop_profile", cfg.desktop_profile.as_str()),
        ("usage_profile", cfg.usage_profile.as_str()),
        ("remove_solarui", effective_remove_solarui),
        ("bere_vault_mode", cfg.bere_vault_mode.as_str()),
    ];

    for (name, val) in entries {
        write_atomic_choice(choices_dir, name, val)?;
    }

    // Best-effort legacy /tmp sync (safe under fs.protected_regular=1 because failures are ignored,
    // and O_NOFOLLOW prevents symlink following).
    if choices_dir == Path::new(ANACONDA_CHOICES_DIR) {
        for (name, val) in entries {
            let legacy = PathBuf::from(format!("/tmp/anaconda_{}", name));
            if let Ok(mut f) = fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .custom_flags(libc::O_NOFOLLOW)
                .mode(0o666)
                .open(&legacy)
            {
                let _ = f.write_all(format!("{}\n", val.trim()).as_bytes());
            }
        }
    }
    Ok(())
}

fn val_as_str(val: &OwnedValue) -> Option<String> {
    <&str>::try_from(val).ok().map(|s| s.to_string())
}

fn dict_str(map: &HashMap<String, OwnedValue>, key: &str) -> String {
    map.get(key).and_then(val_as_str).unwrap_or_default()
}

fn dict_bool(map: &HashMap<String, OwnedValue>, key: &str) -> bool {
    map.get(key)
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or(false)
}

fn dict_u64(map: &HashMap<String, OwnedValue>, key: &str) -> u64 {
    map.get(key)
        .and_then(|v| {
            u64::try_from(v)
                .ok()
                .or_else(|| u32::try_from(v).ok().map(u64::from))
                .or_else(|| i64::try_from(v).ok().filter(|&n| n >= 0).map(|n| n as u64))
        })
        .unwrap_or(0)
}

fn dict_str_list(map: &HashMap<String, OwnedValue>, key: &str) -> Vec<String> {
    map.get(key)
        .and_then(|v| Vec::<String>::try_from(v.clone()).ok())
        .unwrap_or_default()
}

fn dict_str_map(map: &HashMap<String, OwnedValue>, key: &str) -> HashMap<String, String> {
    map.get(key)
        .and_then(|v| HashMap::<String, String>::try_from(v.clone()).ok())
        .unwrap_or_default()
}

pub fn parse_validation_report(map: &HashMap<String, OwnedValue>) -> StorageValidationReport {
    StorageValidationReport {
        error_messages: dict_str_list(map, "error-messages"),
        warning_messages: dict_str_list(map, "warning-messages"),
    }
}

pub fn parse_device_action(map: &HashMap<String, OwnedValue>) -> StoragePlanAction {
    StoragePlanAction {
        action_type: dict_str(map, "action-type"),
        object_type: dict_str(map, "object-type"),
        device_name: dict_str(map, "device-name"),
        description: dict_str(map, "action-description"),
    }
}

pub fn parse_device_data(
    device_id: &str,
    map: &HashMap<String, OwnedValue>,
    free_bytes: u64,
    reclaimable_bytes: u64,
    existing_os_names: Vec<String>,
) -> AnacondaDiskInfo {
    let attrs = dict_str_map(map, "attrs");
    let model = attrs
        .get("model")
        .or_else(|| attrs.get("vendor"))
        .cloned()
        .unwrap_or_default();
    let bus = attrs.get("bus").cloned().unwrap_or_default();
    let path = dict_str(map, "path");
    let name = dict_str(map, "name");
    let dev_id = {
        let id = dict_str(map, "device-id");
        if id.is_empty() {
            device_id.to_string()
        } else {
            id
        }
    };
    AnacondaDiskInfo {
        device_id: dev_id,
        name: if name.is_empty() {
            device_id.to_string()
        } else {
            name
        },
        path: if path.is_empty() {
            format!("/dev/{}", device_id)
        } else {
            path
        },
        size_bytes: dict_u64(map, "size"),
        free_bytes,
        reclaimable_bytes,
        model,
        bus,
        removable: dict_bool(map, "removable"),
        protected: dict_bool(map, "protected"),
        description: dict_str(map, "description"),
        existing_os_names,
    }
}

/// Scans `/sys/block` when running standalone outside an active Anaconda backend.
pub fn probe_sysfs_disks() -> Vec<AnacondaDiskInfo> {
    let mut disks = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/block") else {
        return disks;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("loop")
            || name.starts_with("ram")
            || name.starts_with("zram")
            || name.starts_with("sr")
            || name.starts_with("dm-")
        {
            continue;
        }
        let sectors = fs::read_to_string(entry.path().join("size"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let size_bytes = sectors.saturating_mul(512);
        let model = fs::read_to_string(entry.path().join("device/model"))
            .ok()
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let removable = fs::read_to_string(entry.path().join("removable"))
            .map(|s| s.trim() == "1")
            .unwrap_or(false);
        let ro = fs::read_to_string(entry.path().join("ro"))
            .map(|s| s.trim() == "1")
            .unwrap_or(false);
        disks.push(AnacondaDiskInfo {
            device_id: name.clone(),
            name: name.clone(),
            path: format!("/dev/{}", name),
            size_bytes,
            free_bytes: size_bytes,
            reclaimable_bytes: 0,
            model,
            bus: String::new(),
            removable,
            protected: ro,
            description: String::new(),
            existing_os_names: Vec::new(),
        });
    }
    disks.sort_by(|a, b| a.name.cmp(&b.name));
    disks
}

/// Native async client for Fedora 45 Anaconda's modular D-Bus session.
pub struct AnacondaClient {
    conn: Connection,
}

impl AnacondaClient {
    /// Resolves the Anaconda bus address (from env or `/run/anaconda/bus.address`) and connects.
    pub async fn connect(addr_override: Option<&Path>) -> Result<Self> {
        let addr = if let Some(path) = addr_override {
            fs::read_to_string(path)
                .with_context(|| format!("read bus address {}", path.display()))?
                .trim()
                .to_string()
        } else if let Ok(env_addr) = std::env::var("DBUS_ANACONDA_SESSION_ADDRESS") {
            let trimmed = env_addr.trim().to_string();
            if trimmed.is_empty() {
                return Err(anyhow!("DBUS_ANACONDA_SESSION_ADDRESS is empty"));
            }
            trimmed
        } else {
            fs::read_to_string(ANACONDA_BUS_ADDR_FILE)
                .with_context(|| format!("read {}", ANACONDA_BUS_ADDR_FILE))?
                .trim()
                .to_string()
        };
        if addr.is_empty() {
            return Err(anyhow!("Anaconda D-Bus address is empty"));
        }
        let conn = zbus::connection::Builder::address(addr.as_str())?
            .build()
            .await
            .context("connect to Anaconda private D-Bus")?;
        Ok(Self { conn })
    }

    async fn proxy(&self, bus: &str, path: &str, iface: &str) -> Result<Proxy<'_>> {
        Proxy::new(&self.conn, bus.to_string(), path.to_string(), iface.to_string())
            .await
            .map_err(|e| anyhow!("proxy {} {} ({}): {e}", bus, path, iface))
    }

    /// Probes hardware firmware (UEFI/BIOS), OS installations, disks, and current locale/tz/host.
    pub async fn probe_environment(&self) -> Result<AnacondaProbeSnapshot> {
        let bl_proxy = self
            .proxy(BUS_STORAGE, PATH_BOOTLOADER, IFACE_BOOTLOADER)
            .await?;
        let is_efi: bool = bl_proxy.call("IsEFI", &()).await.unwrap_or(false);
        let windows_detected: bool = bl_proxy.call("DetectWindows", &()).await.unwrap_or(false);

        let dt_proxy = self
            .proxy(BUS_STORAGE, PATH_DEVICE_TREE, IFACE_DEVICE_TREE_VIEWER)
            .await?;
        let ds_proxy = self
            .proxy(BUS_STORAGE, PATH_DISK_SELECTION, IFACE_DISK_SELECTION)
            .await?;

        let raw_os: Vec<HashMap<String, OwnedValue>> =
            dt_proxy.call("GetExistingSystems", &()).await.unwrap_or_default();
        let mut existing_systems: Vec<(String, Vec<String>)> = Vec::new();
        for os_entry in &raw_os {
            let name = dict_str(os_entry, "os-name");
            let devs = dict_str_list(os_entry, "devices");
            if !name.is_empty() {
                existing_systems.push((name, devs));
            }
        }

        let usable_disks: Vec<String> = ds_proxy
            .call("GetUsableDisks", &())
            .await
            .context("DiskSelection.GetUsableDisks")?;
        let mut disks = Vec::with_capacity(usable_disks.len());
        for disk_id in usable_disks {
            let data: HashMap<String, OwnedValue> = dt_proxy
                .call("GetDeviceData", &(disk_id.as_str(),))
                .await
                .unwrap_or_default();
            let free_bytes: u64 = dt_proxy
                .call("GetDiskFreeSpace", &(vec![disk_id.clone()],))
                .await
                .unwrap_or(0);
            let reclaimable_bytes: u64 = dt_proxy
                .call("GetDiskReclaimableSpace", &(vec![disk_id.clone()],))
                .await
                .unwrap_or(0);
            let mut os_names: Vec<String> = existing_systems
                .iter()
                .filter(|(_, devs)| devs.iter().any(|d| d == &disk_id || d.contains(&disk_id)))
                .map(|(n, _)| n.clone())
                .collect();
            if windows_detected && os_names.is_empty() && !existing_systems.is_empty() {
                // Keep explicit existing_systems check above exact; fallback stays honest.
            }
            os_names.sort();
            os_names.dedup();
            disks.push(parse_device_data(
                &disk_id,
                &data,
                free_bytes,
                reclaimable_bytes,
                os_names,
            ));
        }

        let loc_proxy = self
            .proxy(BUS_LOCALIZATION, PATH_LOCALIZATION, BUS_LOCALIZATION)
            .await?;
        let current_locale: String = loc_proxy.get_property("Language").await.unwrap_or_default();
        let current_layouts: Vec<String> = loc_proxy.get_property("XLayouts").await.unwrap_or_default();

        let tz_proxy = self.proxy(BUS_TIMEZONE, PATH_TIMEZONE, BUS_TIMEZONE).await?;
        let current_timezone: String = tz_proxy.get_property("Timezone").await.unwrap_or_default();

        let net_proxy = self.proxy(BUS_NETWORK, PATH_NETWORK, BUS_NETWORK).await?;
        let current_hostname: String = net_proxy.get_property("Hostname").await.unwrap_or_default();

        Ok(AnacondaProbeSnapshot {
            backend_connected: true,
            is_efi,
            windows_detected,
            current_locale,
            current_layouts,
            current_timezone,
            current_hostname,
            disks,
            existing_systems,
        })
    }

    /// Runs an Anaconda `org.fedoraproject.Anaconda.Task` to completion, streaming progress callbacks.
    pub async fn run_task<F>(
        &self,
        bus: &str,
        task_path: &OwnedObjectPath,
        fetch_result: bool,
        mut on_progress: F,
    ) -> Result<Option<OwnedValue>>
    where
        F: FnMut(i32, i32, &str),
    {
        // Disable zbus property cache so IsRunning/Progress always reflect live Anaconda task state,
        // and subscribe to the `Stopped` signal BEFORE calling `Start` to eliminate the race where
        // an async task hasn't entered thread_manager yet when IsRunning is first queried.
        let task_proxy = zbus::proxy::Builder::<Proxy<'_>>::new(&self.conn)
            .destination(bus.to_string())?
            .path(task_path.as_str().to_string())?
            .interface(IFACE_TASK)?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await
            .with_context(|| format!("create uncached task proxy {}", task_path.as_str()))?;
        let task_name: String = task_proxy
            .get_property("Name")
            .await
            .unwrap_or_else(|_| "Anaconda Task".to_string());
        let total_steps: i32 = task_proxy.get_property("Steps").await.unwrap_or(1).max(1);

        let mut stopped_stream = task_proxy
            .receive_signal("Stopped")
            .await
            .with_context(|| format!("subscribe Stopped on {}", task_path.as_str()))?;

        let _: () = task_proxy
            .call("Start", &())
            .await
            .with_context(|| format!("Start task {}", task_path.as_str()))?;

        let mut saw_running = false;
        let mut zero_polls: u32 = 0;
        let mut consecutive_poll_errors: u32 = 0;
        let mut stream_closed = false;
        loop {
            tokio::select! {
                sig = stopped_stream.next(), if !stream_closed => {
                    match sig {
                        Some(_) => break,
                        None => {
                            // Signal stream closed (D-Bus disconnect or task unexported).
                            // Verify final IsRunning state once instead of busy-spinning.
                            stream_closed = true;
                            match task_proxy.get_property::<bool>("IsRunning").await {
                                Ok(false) => break,
                                Ok(true) => {
                                    saw_running = true;
                                }
                                Err(e) => {
                                    return Err(anyhow::anyhow!(
                                        "Anaconda task '{}' ({}) Stopped stream ended and IsRunning failed: {e}",
                                        task_name,
                                        task_path.as_str()
                                    ));
                                }
                            }
                        }
                    }
                }
                _ = tokio::time::sleep(Duration::from_millis(200)) => {
                    match task_proxy.get_property::<bool>("IsRunning").await {
                        Ok(running) => {
                            consecutive_poll_errors = 0;
                            if let Ok((step, msg)) = task_proxy.get_property::<(i32, String)>("Progress").await {
                                let disp = if msg.trim().is_empty() {
                                    task_name.as_str()
                                } else {
                                    msg.as_str()
                                };
                                on_progress(step.clamp(0, total_steps), total_steps, disp);
                            }
                            if running {
                                saw_running = true;
                            } else {
                                zero_polls += 1;
                                if saw_running || zero_polls >= 5 {
                                    break;
                                }
                            }
                        }
                        Err(e) => {
                            consecutive_poll_errors += 1;
                            if consecutive_poll_errors >= 3 {
                                return Err(anyhow::anyhow!(
                                    "Anaconda task '{}' ({}) IsRunning D-Bus query failed {} times: {e}",
                                    task_name,
                                    task_path.as_str(),
                                    consecutive_poll_errors
                                ));
                            }
                        }
                    }
                }
            }
        }

        let _: () = task_proxy
            .call("Finish", &())
            .await
            .with_context(|| format!("Finish task '{}' ({})", task_name, task_path.as_str()))?;

        on_progress(total_steps, total_steps, &task_name);

        if fetch_result {
            let res: OwnedValue = task_proxy
                .call("GetResult", &())
                .await
                .with_context(|| format!("GetResult {}", task_path.as_str()))?;
            Ok(Some(res))
        } else {
            Ok(None)
        }
    }

    /// Configures Blivet automatic partitioning + validation without touching physical disks yet.
    pub async fn plan_storage(&self, cfg: &InstallConfig) -> Result<StoragePlanReport> {
        let storage_proxy = self.proxy(BUS_STORAGE, PATH_STORAGE, BUS_STORAGE).await?;
        let ds_proxy = self
            .proxy(BUS_STORAGE, PATH_DISK_SELECTION, IFACE_DISK_SELECTION)
            .await?;
        let di_proxy = self
            .proxy(BUS_STORAGE, PATH_DISK_INIT, IFACE_DISK_INIT)
            .await?;

        let selected = vec![cfg.selected_disk_id.clone()];
        let val_sel: HashMap<String, OwnedValue> = ds_proxy
            .call("ValidateSelectedDisks", &(selected.clone(),))
            .await
            .context("ValidateSelectedDisks")?;
        let sel_report = parse_validation_report(&val_sel);
        if !sel_report.error_messages.is_empty() {
            return Err(anyhow!(
                "Disk seçimi doğrulanamadı: {}",
                sel_report.error_messages.join("; ")
            ));
        }

        ds_proxy
            .set_property("SelectedDisks", selected.clone())
            .await
            .context("set DiskSelection.SelectedDisks")?;

        di_proxy
            .set_property("InitializationMode", cfg.clear_mode.as_anaconda_init_mode())
            .await
            .context("set DiskInitialization.InitializationMode")?;
        let drives_to_clear = match cfg.clear_mode {
            DiskClearMode::ClearAll => selected,
            DiskClearMode::KeepExistingUseFreeSpace => Vec::new(),
        };
        di_proxy
            .set_property("DrivesToClear", drives_to_clear)
            .await
            .context("set DiskInitialization.DrivesToClear")?;
        let _ = di_proxy.set_property("InitializeLabelsEnabled", true).await;

        let part_path: OwnedObjectPath = storage_proxy
            .call("CreatePartitioning", &("AUTOMATIC",))
            .await
            .context("Storage.CreatePartitioning(AUTOMATIC)")?;

        let auto_proxy = self
            .proxy(BUS_STORAGE, part_path.as_str(), IFACE_AUTO_PARTITIONING)
            .await?;
        let req_map = build_partitioning_request_owned(cfg);
        auto_proxy
            .set_property("Request", req_map)
            .await
            .context("set Automatic.Request")?;
        if cfg.encrypt_disk && !cfg.luks_passphrase.is_empty() {
            let _: () = auto_proxy
                .call("SetPassphrase", &(cfg.luks_passphrase.as_str(),))
                .await
                .context("Automatic.SetPassphrase")?;
        }

        let part_proxy = self
            .proxy(BUS_STORAGE, part_path.as_str(), IFACE_PARTITIONING)
            .await?;
        let cfg_task: OwnedObjectPath = part_proxy
            .call("ConfigureWithTask", &())
            .await
            .context("Partitioning.ConfigureWithTask")?;
        self.run_task(BUS_STORAGE, &cfg_task, false, |_, _, _| {})
            .await?;

        let val_task: OwnedObjectPath = part_proxy
            .call("ValidateWithTask", &())
            .await
            .context("Partitioning.ValidateWithTask")?;
        let val_res = self
            .run_task(BUS_STORAGE, &val_task, true, |_, _, _| {})
            .await?;
        let validation = val_res
            .and_then(|v| HashMap::<String, OwnedValue>::try_from(v).ok())
            .map(|m| parse_validation_report(&m))
            .unwrap_or_default();

        let dt_path: OwnedObjectPath = part_proxy
            .call("GetDeviceTree", &())
            .await
            .context("Partitioning.GetDeviceTree")?;
        let dt_proxy = self
            .proxy(BUS_STORAGE, dt_path.as_str(), IFACE_DEVICE_TREE_VIEWER)
            .await?;
        let raw_actions: Vec<HashMap<String, OwnedValue>> =
            dt_proxy.call("GetActions", &()).await.unwrap_or_default();
        let actions = raw_actions.iter().map(parse_device_action).collect();

        Ok(StoragePlanReport {
            partitioning_path: part_path,
            validation,
            actions,
        })
    }

    /// Applies localization, timezone, network, users, storage partitioning, and runs Boss install tasks.
    pub async fn execute_installation<F>(
        &self,
        cfg: &InstallConfig,
        mut on_event: F,
    ) -> Result<()>
    where
        F: FnMut(InstallProgressEvent),
    {
        let bl_proxy = self
            .proxy(BUS_STORAGE, PATH_BOOTLOADER, IFACE_BOOTLOADER)
            .await?;
        let is_efi: bool = bl_proxy.call("IsEFI", &()).await.unwrap_or(false);
        validate_install_config(cfg, is_efi).map_err(|e| anyhow!(e))?;

        on_event(InstallProgressEvent {
            fraction: 0.03,
            stage_title: "BlazeOS tercihleri kaydediliyor".to_string(),
            log_line: format!(
                "[CONFIG] desktop={}, bootloader={}, profile={}/{}, bere_vault={}",
                cfg.desktop_choice,
                cfg.bootloader_choice,
                cfg.desktop_profile,
                cfg.usage_profile,
                cfg.bere_vault_mode
            ),
            finished: false,
            error: None,
        });
        write_blazeos_install_choices(cfg, Path::new(ANACONDA_CHOICES_DIR))?;

        // 1. Localization
        let boss_proxy = self.proxy(BUS_BOSS, PATH_BOSS, BUS_BOSS).await?;
        let loc_proxy = self
            .proxy(BUS_LOCALIZATION, PATH_LOCALIZATION, BUS_LOCALIZATION)
            .await?;
        loc_proxy
            .set_property("Language", cfg.locale.clone())
            .await
            .context("set Localization.Language")?;
        loc_proxy
            .set_property("XLayouts", vec![cfg.x_layout.clone()])
            .await
            .context("set Localization.XLayouts")?;
        loc_proxy
            .set_property("VirtualConsoleKeymap", cfg.vc_keymap.clone())
            .await
            .context("set Localization.VirtualConsoleKeymap")?;
        let kb_task: OwnedObjectPath = loc_proxy
            .call("ApplyKeyboardWithTask", &())
            .await
            .context("Localization.ApplyKeyboardWithTask")?;
        self.run_task(BUS_LOCALIZATION, &kb_task, false, |_, _, _| {})
            .await?;
        let _: () = boss_proxy
            .call("SetLocale", &(cfg.locale.as_str(),))
            .await
            .context("Boss.SetLocale")?;

        // 2. Timezone & NTP
        let tz_proxy = self.proxy(BUS_TIMEZONE, PATH_TIMEZONE, BUS_TIMEZONE).await?;
        tz_proxy
            .set_property("Timezone", cfg.timezone.clone())
            .await
            .context("set Timezone.Timezone")?;
        tz_proxy
            .set_property("NTPEnabled", cfg.ntp_enabled)
            .await
            .context("set Timezone.NTPEnabled")?;

        // 3. Network Hostname
        let net_proxy = self.proxy(BUS_NETWORK, PATH_NETWORK, BUS_NETWORK).await?;
        net_proxy
            .set_property("Hostname", cfg.hostname.trim().to_string())
            .await
            .context("set Network.Hostname")?;

        // 4. Administrator User & Locked Root
        let users_proxy = self.proxy(BUS_USERS, PATH_USERS, BUS_USERS).await?;
        let user_map = build_user_data_owned(cfg);
        users_proxy
            .set_property("Users", vec![user_map])
            .await
            .context("set Users.Users")?;
        let _ = users_proxy.set_property("IsRootAccountLocked", true).await;

        // 5. Storage Partitioning & Blivet Validation
        on_event(InstallProgressEvent {
            fraction: 0.08,
            stage_title: "Disk bölümleme planı doğrulanıyor".to_string(),
            log_line: format!(
                "[STORAGE] Disk={} ({:?}, {:?}, LUKS2={})",
                cfg.selected_disk_path, cfg.storage_scheme, cfg.clear_mode, cfg.encrypt_disk
            ),
            finished: false,
            error: None,
        });
        let plan = self.plan_storage(cfg).await?;
        if !plan.validation.error_messages.is_empty() {
            return Err(anyhow!(
                "Depolama doğrulama hatası: {}",
                plan.validation.error_messages.join("; ")
            ));
        }
        let storage_proxy = self.proxy(BUS_STORAGE, PATH_STORAGE, BUS_STORAGE).await?;
        let part_obj = zbus::zvariant::ObjectPath::try_from(plan.partitioning_path.as_str())
            .map_err(|e| anyhow!("invalid partitioning object path: {e}"))?;
        let _: () = storage_proxy
            .call("ApplyPartitioning", &(part_obj,))
            .await
            .context("Storage.ApplyPartitioning")?;

        // 6. Execute Boss Installation Tasks
        let install_tasks: Vec<OwnedObjectPath> = boss_proxy
            .call("InstallWithTasks", &())
            .await
            .context("Boss.InstallWithTasks")?;
        let total = install_tasks.len().max(1);

        for (idx, task_path) in install_tasks.iter().enumerate() {
            let base = 0.12 + 0.86 * (idx as f64 / total as f64);
            let span = 0.86 / total as f64;
            let mut last_step = -1;
            self.run_task(BUS_BOSS, task_path, false, |step, steps, msg| {
                if step != last_step {
                    last_step = step;
                    let sub_frac = (step as f64) / (steps.max(1) as f64);
                    on_event(InstallProgressEvent {
                        fraction: (base + span * sub_frac).clamp(0.12, 0.99),
                        stage_title: msg.to_string(),
                        log_line: format!("[{}/{}] {}", idx + 1, total, msg),
                        finished: false,
                        error: None,
                    });
                }
            })
            .await?;
        }

        on_event(InstallProgressEvent {
            fraction: 1.0,
            stage_title: "Kurulum başarıyla tamamlandı!".to_string(),
            log_line: "[DONE] BlazeOS kurulumu ve önyükleyici yapılandırması tamamlandı."
                .to_string(),
            finished: true,
            error: None,
        });
        Ok(())
    }

    /// Signals Anaconda Runtime/Boss to eject media and reboot cleanly.
    pub async fn request_reboot(&self) -> Result<()> {
        if let Ok(rt_proxy) = self.proxy(BUS_RUNTIME, PATH_RUNTIME, BUS_RUNTIME).await {
            let _ = rt_proxy
                .set_property("Reboot", build_reboot_data_owned(0, true))
                .await;
        }
        if let Ok(boss_proxy) = self.proxy(BUS_BOSS, PATH_BOSS, BUS_BOSS).await {
            let _: std::result::Result<(), _> = boss_proxy.call("Quit", &()).await;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn username_and_hostname_validators_enforce_safe_rules() {
        assert!(validate_username("blaze").is_ok());
        assert!(validate_username("dark_morpheus-01").is_ok());
        assert!(validate_username("root").is_err());
        assert!(validate_username("liveuser").is_err());
        assert!(validate_username("Blaze").is_err());
        assert!(validate_username("1blaze").is_err());
        assert!(validate_username("").is_err());

        assert!(validate_hostname("blazeos").is_ok());
        assert!(validate_hostname("workstation-01").is_ok());
        assert!(validate_hostname("-badhost").is_err());
        assert!(validate_hostname("badhost-").is_err());
        assert!(validate_hostname("bad host").is_err());
    }

    #[test]
    fn partitioning_request_and_user_data_use_exact_dasbus_kebab_keys() {
        let mut cfg = InstallConfig::default();
        cfg.selected_disk_id = "vda".to_string();
        cfg.password = "SecretPass9".to_string();
        cfg.encrypt_disk = true;
        cfg.luks_passphrase = "VeryStrongLuksPass!".to_string();

        let req = build_partitioning_request_owned(&cfg);
        assert_eq!(i32::try_from(req.get("partitioning-scheme").unwrap()).unwrap(), 1);
        assert_eq!(
            <&str>::try_from(req.get("file-system-type").unwrap()).unwrap(),
            ""
        );
        assert!(bool::try_from(req.get("encrypted").unwrap()).unwrap());
        assert_eq!(
            <&str>::try_from(req.get("luks-version").unwrap()).unwrap(),
            "luks2"
        );
        assert_eq!(
            <&str>::try_from(req.get("passphrase").unwrap()).unwrap(),
            "VeryStrongLuksPass!"
        );
        assert!(req.contains_key("excluded-mount-points"));
        assert!(req.contains_key("opal-admin-passphrase"));
        assert!(!req.contains_key("partitioning_scheme"));

        let user = build_user_data_owned(&cfg);
        assert_eq!(<&str>::try_from(user.get("name").unwrap()).unwrap(), "blaze");
        assert!(!bool::try_from(user.get("is-crypted").unwrap()).unwrap());
        assert_eq!(
            <&str>::try_from(user.get("uid-mode").unwrap()).unwrap(),
            "ID_MODE_USE_DEFAULT"
        );
        assert_eq!(
            Vec::<String>::try_from(user.get("groups").unwrap().clone()).unwrap(),
            vec!["wheel".to_string()]
        );
        assert!(!user.contains_key("is_crypted"));

        let rb = build_reboot_data_owned(0, true);
        assert_eq!(i32::try_from(rb.get("action").unwrap()).unwrap(), 0);
        assert!(bool::try_from(rb.get("eject").unwrap()).unwrap());
    }

    #[test]
    fn install_config_validation_blocks_limine_on_bios_and_short_luks() {
        let mut cfg = InstallConfig::default();
        cfg.selected_disk_id = "nvme0n1".to_string();
        cfg.password = "BlazePass1".to_string();
        cfg.bootloader_choice = "limine".to_string();
        assert!(validate_install_config(&cfg, false).is_err());
        assert!(validate_install_config(&cfg, true).is_ok());

        cfg.bootloader_choice = "grub2".to_string();
        cfg.encrypt_disk = true;
        cfg.luks_passphrase = "short".to_string();
        assert!(validate_install_config(&cfg, true).is_err());
    }

    #[test]
    fn write_blazeos_install_choices_writes_expected_files_atomically() {
        let dir = tempdir().unwrap();
        let mut cfg = InstallConfig::default();
        cfg.desktop_choice = "kde".to_string();
        cfg.remove_solarui = true;
        cfg.bere_vault_mode = "minimal".to_string();
        write_blazeos_install_choices(&cfg, dir.path()).unwrap();

        assert_eq!(
            fs::read_to_string(dir.path().join("desktop_choice")).unwrap(),
            "kde\n"
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("remove_solarui")).unwrap(),
            "yes\n"
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("bere_vault_mode")).unwrap(),
            "minimal\n"
        );

        // Selecting SolarUI must force remove_solarui = no
        cfg.desktop_choice = "solarui".to_string();
        cfg.remove_solarui = true;
        write_blazeos_install_choices(&cfg, dir.path()).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("remove_solarui")).unwrap(),
            "no\n"
        );
    }

    #[test]
    fn parse_validation_report_and_device_data_decodes_dasbus_dicts() {
        let mut vr_map = HashMap::new();
        vr_map.insert("error-messages".to_string(), owned_str_vec(&["Insufficient disk space"]));
        vr_map.insert("warning-messages".to_string(), owned_str_vec(&["Existing ESP found"]));
        let report = parse_validation_report(&vr_map);
        assert_eq!(report.error_messages, vec!["Insufficient disk space"]);
        assert_eq!(report.warning_messages, vec!["Existing ESP found"]);

        let mut dev_map = HashMap::new();
        dev_map.insert("device-id".to_string(), owned_str("nvme0n1"));
        dev_map.insert("name".to_string(), owned_str("nvme0n1"));
        dev_map.insert("path".to_string(), owned_str("/dev/nvme0n1"));
        dev_map.insert(
            "size".to_string(),
            OwnedValue::try_from(Value::from(512_u64 * 1024 * 1024 * 1024)).unwrap(),
        );
        dev_map.insert("removable".to_string(), owned_bool(false));
        let info = parse_device_data(
            "nvme0n1",
            &dev_map,
            100,
            200,
            vec!["Windows 11".to_string()],
        );
        assert_eq!(info.path, "/dev/nvme0n1");
        assert_eq!(info.size_bytes, 512_u64 * 1024 * 1024 * 1024);
        assert_eq!(info.existing_os_names, vec!["Windows 11"]);
    }
}
