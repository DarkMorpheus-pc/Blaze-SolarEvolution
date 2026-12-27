use anyhow::{bail, Result};
use solar_common::{ShellEngine, SolarConfig};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tracing::{info, warn};

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("XDG_RUNTIME_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", solar_common::current_uid())))
}

fn stamp_path() -> PathBuf {
    home_dir().join(".local/state/solarui/last-wallpaper.txt")
}

fn internal_poster_stamp_path() -> PathBuf {
    home_dir().join(".local/state/solarui/last-internal-poster.txt")
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let h1 = (bytes[i + 1] as char).to_digit(16);
            let h2 = (bytes[i + 2] as char).to_digit(16);
            if let (Some(a), Some(b)) = (h1, h2) {
                out.push(((a << 4) | b) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode_file_uri(abs_path: &str) -> String {
    let mut out = String::from("file://");
    for b in abs_path.bytes() {
        match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'/'
            | b'-'
            | b'_'
            | b'.'
            | b'~'
            | b'('
            | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

pub fn normalize_wallpaper_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('\'').trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    let without_scheme = if let Some(rest) = trimmed.strip_prefix("file://") {
        percent_decode(rest)
    } else {
        trimmed.to_string()
    };
    let expanded = if let Some(rest) = without_scheme.strip_prefix("~/") {
        home_dir().join(rest).to_string_lossy().into_owned()
    } else {
        without_scheme
    };
    let p = Path::new(&expanded);
    if !p.is_file() {
        return None;
    }
    Some(
        std::fs::canonicalize(p)
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .into_owned(),
    )
}

pub fn current_effective_wallpaper() -> String {
    let cfg = SolarConfig::load();
    if cfg.shell.engine == ShellEngine::We10x {
        if !cfg.shell.we10x_wallpaper.trim().is_empty()
            && Path::new(&cfg.shell.we10x_wallpaper).is_file()
        {
            return cfg.shell.we10x_wallpaper;
        }
        if !cfg.display.wallpaper.trim().is_empty() && Path::new(&cfg.display.wallpaper).is_file() {
            return cfg.display.wallpaper;
        }
        return if cfg.shell.we10x_theme_mode.eq_ignore_ascii_case("light") {
            crate::we10x_profile::WE10X_WALLPAPER_LIGHT.to_string()
        } else {
            crate::we10x_profile::WE10X_WALLPAPER_DARK.to_string()
        };
    }

    if !cfg.display.wallpaper.trim().is_empty() && Path::new(&cfg.display.wallpaper).is_file() {
        return cfg.display.wallpaper;
    }

    for fallback in [
        "/usr/share/backgrounds/blazeos/default.png",
        "/usr/share/backgrounds/blazeos/Wallpaperdefault.jpg",
    ] {
        if Path::new(fallback).is_file() {
            return fallback.to_string();
        }
    }
    String::new()
}

fn friendly_wallpaper_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Duvar Kağıdı");
    match stem {
        "default" => "BlazeOS Varsayılan (Koyu Kaya)".to_string(),
        "Wallpaperdefault" => "BlazeOS Çöl Ufku".to_string(),
        "galaxy" => "BlazeOS Kozmik Galaksi".to_string(),
        "Wallpaper1s" => "BlazeOS Kanyon Kemeri".to_string(),
        "Wallpaper2s" => "BlazeOS Kumul Tepeleri".to_string(),
        "Wallpaper3s" => "BlazeOS Okyanus Kıyısı".to_string(),
        "Wallpaper4s" => "BlazeOS Zümrüt Zirve".to_string(),
        "Wallpaper5s" => "BlazeOS Gün Batımı Kumulu".to_string(),
        "wallpapergreen" => "BlazeOS Botanik Yeşil".to_string(),
        "wallpaperplant" => "BlazeOS Gece Yaprakları".to_string(),
        "wallpaperyellow" => "BlazeOS Kehribar Doku".to_string(),
        "We10XOS-dark" => "We10X Klasik Koyu (Mavi)".to_string(),
        "We10XOS-light" => "We10X Klasik Açık (Buz Mavisi)".to_string(),
        "We10XOS-black" => "We10X Koyu Antrasit / OLED".to_string(),
        "We10XOS-green" => "We10X Zümrüt Yeşili".to_string(),
        "We10XOS-purple" => "We10X Kraliyet Moru".to_string(),
        other => other.replace(['_', '-'], " "),
    }
}

pub fn discover_available_wallpapers() -> Vec<(String, String)> {
    let home = home_dir();
    let dirs = [
        PathBuf::from("/usr/share/backgrounds/blazeos"),
        PathBuf::from("/usr/share/backgrounds/blazeos/we10x"),
        home.join("Resimler/Wallpapers"),
        home.join("Pictures/Wallpapers"),
    ];

    let mut seen_names = std::collections::HashSet::new();
    let mut results = Vec::new();

    for dir in &dirs {
        let Ok(rd) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|x| x.to_str())
                        .map(|ext| {
                            matches!(
                                ext.to_ascii_lowercase().as_str(),
                                "png" | "jpg" | "jpeg" | "webp"
                            )
                        })
                        .unwrap_or(false)
            })
            .collect();
        files.sort();
        for f in files {
            let fname = f
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_lowercase();
            if fname.is_empty() || !seen_names.insert(fname) {
                continue;
            }
            let label = friendly_wallpaper_name(&f);
            results.push((label, f.to_string_lossy().into_owned()));
        }
    }
    results
}

pub(crate) fn is_builtin_we10x_wallpaper(path: &str) -> bool {
    path.trim().starts_with("/usr/share/backgrounds/blazeos/we10x/")
}

pub(crate) fn read_noctalia_wallpaper_toml(home: &Path) -> Option<String> {
    for rel in [
        ".local/state/noctalia/settings.toml",
        ".config/noctalia/settings.toml",
    ] {
        let p = home.join(rel);
        if let Ok(content) = std::fs::read_to_string(&p) {
            if let Ok(doc) = content.parse::<toml::Value>() {
                if let Some(wp) = doc
                    .get("wallpaper")
                    .and_then(|w| w.get("default"))
                    .and_then(|d| d.get("path"))
                    .and_then(|v| v.as_str())
                {
                    let trimmed = wp.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_string());
                    }
                }
            }
        }
    }
    None
}

pub(crate) fn update_noctalia_wallpaper_toml(toml_path: &Path, clean_path: &str) {
    let mut doc = std::fs::read_to_string(toml_path)
        .ok()
        .and_then(|c| c.parse::<toml::Value>().ok())
        .unwrap_or_else(|| toml::Value::Table(toml::map::Map::new()));

    if !doc.is_table() {
        doc = toml::Value::Table(toml::map::Map::new());
    }
    if let Some(root) = doc.as_table_mut() {
        let wp = root
            .entry("wallpaper".to_string())
            .or_insert_with(|| toml::Value::Table(toml::map::Map::new()));
        if let Some(wpt) = wp.as_table_mut() {
            wpt.entry("enabled".to_string())
                .or_insert(toml::Value::Boolean(true));
            for section in ["default", "last"] {
                let tbl = wpt
                    .entry(section.to_string())
                    .or_insert_with(|| toml::Value::Table(toml::map::Map::new()));
                if let Some(t) = tbl.as_table_mut() {
                    t.insert(
                        "path".to_string(),
                        toml::Value::String(clean_path.to_string()),
                    );
                }
            }
            // Noctalia prioritizes per-monitor [wallpaper.monitors.<OUT>].path over [wallpaper.default];
            // update every monitor entry too so reboots never snap back to a stale output wallpaper.
            if let Some(monitors) = wpt.get_mut("monitors").and_then(|v| v.as_table_mut()) {
                for (_output_name, mon_val) in monitors.iter_mut() {
                    if let Some(mon_tbl) = mon_val.as_table_mut() {
                        mon_tbl.insert(
                            "path".to_string(),
                            toml::Value::String(clean_path.to_string()),
                        );
                    }
                }
            }
        }
    }

    if let Some(parent) = toml_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(s) = toml::to_string_pretty(&doc) {
        let _ = solar_common::persistence::atomic_write(toml_path, s.as_bytes());
    }
}

/// Synchronizes a desktop wallpaper image to Pixie SDDM synchronously via the
/// single-purpose Polkit helper `/usr/libexec/blazeos-sddm-sync-wallpaper`.
pub fn sync_wallpaper_to_sddm_blocking(clean_path: &str) -> bool {
    if is_builtin_we10x_wallpaper(clean_path) {
        return false;
    }
    let helper = Path::new("/usr/libexec/blazeos-sddm-sync-wallpaper");
    if !helper.is_file() || !Path::new(clean_path).is_file() {
        return false;
    }
    Command::new("/usr/bin/pkexec")
        .args(["/usr/libexec/blazeos-sddm-sync-wallpaper", clean_path])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Synchronizes a desktop wallpaper image to Pixie SDDM asynchronously via the
/// single-purpose Polkit helper `/usr/libexec/blazeos-sddm-sync-wallpaper`.
pub fn sync_wallpaper_to_sddm_async(clean_path: &str) {
    if is_builtin_we10x_wallpaper(clean_path) {
        return;
    }
    let helper = Path::new("/usr/libexec/blazeos-sddm-sync-wallpaper");
    if !helper.is_file() || !Path::new(clean_path).is_file() {
        return;
    }
    let target = clean_path.to_string();
    std::thread::spawn(move || {
        let _ = sync_wallpaper_to_sddm_blocking(&target);
    });
}

/// Reconciles all shell wallpaper configs, Noctalia per-monitor entries, GSettings,
/// and (when enabled) SDDM with the canonical `SolarConfig` wallpaper on session startup.
pub fn reconcile_startup_wallpaper() -> Result<()> {
    let cfg = SolarConfig::load();
    if cfg.solar_wallpaper.mode != solar_common::config::SolarWallpaperMode::Static {
        return Ok(());
    }
    let eff = current_effective_wallpaper();
    if eff.trim().is_empty() || !Path::new(&eff).is_file() {
        return Ok(());
    }
    let _ = apply_wallpaper_everywhere_inner(&eff, true, true, true)?;
    Ok(())
}

fn sync_caelestia_wallpaper_files(home: &Path, clean_path: &str) {
    let wp_dir = home.join(".local/state/caelestia/wallpaper");
    if std::fs::create_dir_all(&wp_dir).is_ok() {
        let _ = solar_common::persistence::atomic_write(
            &wp_dir.join("path.txt"),
            clean_path.as_bytes(),
        );
        let cur = wp_dir.join("current");
        let _ = std::fs::remove_file(&cur);
        let _ = std::os::unix::fs::symlink(clean_path, &cur);
    }
}

fn is_ii_p3drovfx_default_wallpaper(path: &str) -> bool {
    let trimmed = path.trim();
    trimmed.is_empty() || trimmed.ends_with("/assets/images/default_wallpaper.png")
}

/// Synchronizes a wallpaper path into `~/.config/ii-p3drovfx/config.json`, creating
/// a clean schema v35 config if absent (0600, refusing symlinks and non-regular files)
/// and preserving all existing user settings while updating `background.wallpaperPath`
/// (and clearing stale default / per-monitor path overrides) so switching into
/// `ii-p3drovfx` never flashes its bundled default wallpaper.
///
/// On read errors other than `NotFound` or on malformed JSON, returns without
/// overwriting the file so existing user settings are never clobbered.
pub(crate) fn sync_ii_p3drovfx_wallpaper_json_file(cfg_path: &Path, clean_path: &str) -> Result<()> {
    if let Ok(meta) = std::fs::symlink_metadata(cfg_path) {
        if meta.file_type().is_symlink() || !meta.is_file() {
            warn!(
                "Refusing to modify symlink or non-regular file while syncing ii-p3drovfx wallpaper config: {:?}",
                cfg_path
            );
            return Ok(());
        }
    }
    if let Some(parent) = cfg_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut val = {
        use std::io::Read;
        use std::os::unix::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(cfg_path)
        {
            Ok(mut f) => {
                let mut raw = String::new();
                f.read_to_string(&mut raw)?;
                if raw.trim().is_empty() {
                    serde_json::json!({ "configVersion": 35 })
                } else {
                    match serde_json::from_str::<serde_json::Value>(&raw) {
                        Ok(v) if v.is_object() => v,
                        Ok(_) => {
                            warn!(
                                "Skipping ii-p3drovfx wallpaper sync because {:?} root is not a JSON object",
                                cfg_path
                            );
                            return Ok(());
                        }
                        Err(e) => {
                            warn!(
                                "Skipping ii-p3drovfx wallpaper sync to avoid clobbering malformed JSON at {:?}: {e}",
                                cfg_path
                            );
                            return Ok(());
                        }
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                serde_json::json!({ "configVersion": 35 })
            }
            Err(e) => {
                warn!(
                    "Skipping ii-p3drovfx wallpaper sync because {:?} could not be read safely: {e}",
                    cfg_path
                );
                return Ok(());
            }
        }
    };
    if let Some(obj) = val.as_object_mut() {
        obj.entry("configVersion".to_string())
            .or_insert_with(|| serde_json::json!(35));
        let bg = obj
            .entry("background".to_string())
            .or_insert_with(|| serde_json::json!({}));
        if !bg.is_object() {
            *bg = serde_json::json!({});
        }
        if let Some(bgo) = bg.as_object_mut() {
            bgo.insert(
                "wallpaperPath".to_string(),
                serde_json::Value::String(clean_path.to_string()),
            );
            let separate_light = bgo
                .get("useSeparateLightModeWallpaper")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let cur_light = bgo
                .get("lightModeWallpaperPath")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if !separate_light || is_ii_p3drovfx_default_wallpaper(cur_light) {
                bgo.insert(
                    "lightModeWallpaperPath".to_string(),
                    serde_json::Value::String(clean_path.to_string()),
                );
            }
            let separate_lock = bgo
                .get("useSeparateLockscreenWallpaper")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let cur_lock = bgo
                .get("lockscreenWallpaperPath")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if !separate_lock || is_ii_p3drovfx_default_wallpaper(cur_lock) {
                bgo.insert(
                    "lockscreenWallpaperPath".to_string(),
                    serde_json::Value::String(clean_path.to_string()),
                );
            }
            if let Some(monitors) = bgo
                .get_mut("monitorWallpapers")
                .and_then(|v| v.as_array_mut())
            {
                for entry in monitors.iter_mut() {
                    if let Some(map) = entry.as_object_mut() {
                        if let Some(p) = map.get("path").and_then(|v| v.as_str()) {
                            if !p.trim().is_empty() && p != clean_path {
                                map.insert(
                                    "path".to_string(),
                                    serde_json::Value::String(String::new()),
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    let out = serde_json::to_string_pretty(&val)?;
    solar_common::persistence::atomic_write(cfg_path, out.as_bytes())?;
    Ok(())
}

fn sync_illogical_wallpaper_json(home: &Path, rel_cfg_path: &str, clean_path: &str) {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;

    let cfg_path = home.join(rel_cfg_path);
    if !cfg_path.exists() {
        return;
    }
    if let Ok(meta) = std::fs::symlink_metadata(&cfg_path) {
        if meta.file_type().is_symlink() || !meta.is_file() {
            return;
        }
    }
    let raw = match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&cfg_path)
    {
        Ok(mut f) => {
            let mut s = String::new();
            if f.read_to_string(&mut s).is_err() {
                return;
            }
            s
        }
        Err(_) => return,
    };
    if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&raw) {
        if let Some(obj) = val.as_object_mut() {
            let bg = obj
                .entry("background".to_string())
                .or_insert_with(|| serde_json::json!({}));
            if let Some(bgo) = bg.as_object_mut() {
                bgo.insert(
                    "wallpaperPath".to_string(),
                    serde_json::Value::String(clean_path.to_string()),
                );
            }
            if let Ok(out) = serde_json::to_string_pretty(&val) {
                let _ = solar_common::persistence::atomic_write(&cfg_path, out.as_bytes());
            }
        }
    }
}

fn sync_end4_wallpaper_json(home: &Path, clean_path: &str) {
    sync_illogical_wallpaper_json(home, ".config/illogical-impulse/config.json", clean_path);
    let ii_dir = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
        .join("ii-p3drovfx");
    if ii_dir.is_dir() {
        let _ = sync_ii_p3drovfx_wallpaper_json_file(&ii_dir.join("config.json"), clean_path);
    }
}

/// Resolves the canonical desktop wallpaper to display for `target` without
/// leaking We10X's built-in wallpapers into other shells.
pub fn effective_wallpaper_for_engine(target: ShellEngine) -> String {
    let cfg = SolarConfig::load();
    if target == ShellEngine::We10x {
        if !cfg.shell.we10x_wallpaper.trim().is_empty()
            && Path::new(&cfg.shell.we10x_wallpaper).is_file()
        {
            return cfg.shell.we10x_wallpaper;
        }
        if !cfg.display.wallpaper.trim().is_empty() && Path::new(&cfg.display.wallpaper).is_file() {
            return cfg.display.wallpaper;
        }
        return if cfg.shell.we10x_theme_mode.eq_ignore_ascii_case("light") {
            crate::we10x_profile::WE10X_WALLPAPER_LIGHT.to_string()
        } else {
            crate::we10x_profile::WE10X_WALLPAPER_DARK.to_string()
        };
    }

    if !cfg.display.wallpaper.trim().is_empty()
        && !is_builtin_we10x_wallpaper(&cfg.display.wallpaper)
        && Path::new(&cfg.display.wallpaper).is_file()
    {
        return cfg.display.wallpaper;
    }

    if let Some(noctalia_wp) = read_noctalia_wallpaper_toml(&home_dir()) {
        if !is_builtin_we10x_wallpaper(&noctalia_wp) && Path::new(&noctalia_wp).is_file() {
            return noctalia_wp;
        }
    }

    for fallback in [
        "/usr/share/backgrounds/blazeos/default.png",
        "/usr/share/backgrounds/blazeos/Wallpaperdefault.jpg",
    ] {
        if Path::new(fallback).is_file() {
            return fallback.to_string();
        }
    }
    String::new()
}

/// Pre-synchronizes `target`'s on-disk wallpaper configuration before the shell
/// starts so hot-swapping between shells preserves the user's chosen wallpaper
/// seamlessly (especially `ii-p3drovfx`, which otherwise falls back to its own
/// bundled `default_wallpaper.png`).
pub fn sync_wallpaper_config_for_engine(target: ShellEngine) {
    let eff = effective_wallpaper_for_engine(target);
    let Some(clean_path) = normalize_wallpaper_path(&eff) else {
        return;
    };
    let home = home_dir();
    match target {
        ShellEngine::IiP3drovfx => {
            let cfg_base = std::env::var_os("XDG_CONFIG_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".config"));
            if let Err(e) = sync_ii_p3drovfx_wallpaper_json_file(
                &cfg_base.join("ii-p3drovfx/config.json"),
                &clean_path,
            ) {
                warn!("Could not pre-sync ii-p3drovfx wallpaper config: {e:#}");
            }
        }
        ShellEngine::End4Pc => {
            sync_illogical_wallpaper_json(&home, ".config/illogical-impulse/config.json", &clean_path);
        }
        ShellEngine::Caelestia => {
            sync_caelestia_wallpaper_files(&home, &clean_path);
        }
        ShellEngine::Noctalia => {
            update_noctalia_wallpaper_toml(&home.join(".local/state/noctalia/settings.toml"), &clean_path);
            update_noctalia_wallpaper_toml(&home.join(".config/noctalia/settings.toml"), &clean_path);
        }
        ShellEngine::We10x | ShellEngine::SolarNative => {}
    }
}

pub(crate) fn should_stop_video_loop_on_static_apply(
    preserve_video_mode: bool,
    current_mode: solar_common::config::SolarWallpaperMode,
) -> bool {
    !preserve_video_mode && current_mode != solar_common::config::SolarWallpaperMode::Static
}

pub fn apply_wallpaper_everywhere(raw_path: &str, update_gsettings: bool) -> Result<String> {
    apply_wallpaper_everywhere_inner(raw_path, update_gsettings, false, false)
}

/// Internal variant used by `solar_wallpaper.rs` when writing first/last video poster frames
/// so applying the poster does not cancel an active `SolarWallpaper` video mode.
pub fn apply_wallpaper_preserve_video_mode(
    raw_path: &str,
    update_gsettings: bool,
) -> Result<String> {
    apply_wallpaper_everywhere_inner(raw_path, update_gsettings, false, true)
}

fn dispatch_quickshell_wallpapers_apply_ipc(
    launch_dir: &Path,
    clean_path: &str,
    rt_dir: &str,
    theme_lock: bool,
) -> bool {
    let qs_bin = solar_common::resolve_quickshell_binary_checked()
        .unwrap_or_else(solar_common::resolve_quickshell_binary);
    let mut cmd = Command::new(qs_bin);
    cmd.env_remove("LD_LIBRARY_PATH")
        .env_remove("QT_PLUGIN_PATH")
        .env_remove("QT_QPA_PLATFORM_PLUGIN_PATH")
        .env_remove("QML2_IMPORT_PATH")
        .env_remove("QML_IMPORT_PATH")
        .env("XDG_RUNTIME_DIR", rt_dir)
        .env("SOLARUI_THEME_LOCK", if theme_lock { "1" } else { "0" })
        .args(["--path"])
        .arg(launch_dir)
        .args(["ipc", "call", "wallpapers", "apply", clean_path])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Ok(wd) = std::env::var("WAYLAND_DISPLAY") {
        cmd.env("WAYLAND_DISPLAY", wd);
    } else if let Ok(rd) = std::fs::read_dir(rt_dir) {
        if let Some(sock) = rd.flatten().find_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            (n.starts_with("wayland-") && !n.ends_with(".lock")).then_some(n)
        }) {
            cmd.env("WAYLAND_DISPLAY", sock);
        }
    }
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

fn apply_wallpaper_everywhere_inner(
    raw_path: &str,
    update_gsettings: bool,
    blocking_sddm: bool,
    preserve_video_mode: bool,
) -> Result<String> {
    let Some(clean_path) = normalize_wallpaper_path(raw_path) else {
        bail!("Geçerli bir duvar kağıdı dosyası bulunamadı: {}", raw_path);
    };

    let prev_cfg = SolarConfig::load();
    let exit_video_loop =
        should_stop_video_loop_on_static_apply(preserve_video_mode, prev_cfg.solar_wallpaper.mode);
    if exit_video_loop {
        crate::solar_wallpaper::stop_loop_daemon();
    }

    let home = home_dir();
    let stamp = stamp_path();
    if let Some(parent) = stamp.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = solar_common::persistence::atomic_write(&stamp, clean_path.as_bytes());
    let poster_stamp = internal_poster_stamp_path();
    if preserve_video_mode {
        let _ = solar_common::persistence::atomic_write(&poster_stamp, clean_path.as_bytes());
    } else {
        let _ = std::fs::remove_file(&poster_stamp);
    }

    SolarConfig::update(|c| {
        c.display.wallpaper = clean_path.clone();
        c.shell.we10x_wallpaper = clean_path.clone();
        if exit_video_loop {
            c.solar_wallpaper.mode = solar_common::config::SolarWallpaperMode::Static;
        }
    })?;

    let file_uri = percent_encode_file_uri(&clean_path);

    // If We10X pre-snapshot exists, update its stored wallpaper URI too so switching back to
    // Noctalia/Caelestia/end4-pC keeps the user's newly chosen wallpaper!
    let snap_file = crate::we10x_profile::snapshot_path();
    if snap_file.is_file() && !is_builtin_we10x_wallpaper(&clean_path) {
        if let Ok(bytes) = std::fs::read(&snap_file) {
            if let Ok(mut snap) =
                serde_json::from_slice::<crate::we10x_profile::PreWe10xSnapshot>(&bytes)
            {
                let quoted = format!("'{}'", file_uri);
                snap.wallpaper_uri = Some(quoted.clone());
                snap.wallpaper_uri_dark = Some(quoted);
                snap.display_wallpaper = Some(clean_path.clone());
                snap.noctalia_wallpaper = Some(clean_path.clone());
                if let Ok(updated) = serde_json::to_vec_pretty(&snap) {
                    let _ = solar_common::persistence::atomic_write(&snap_file, &updated);
                }
            }
        }
    }

    // 1. Update Noctalia config files & live daemon (if active)
    update_noctalia_wallpaper_toml(&home.join(".local/state/noctalia/settings.toml"), &clean_path);
    update_noctalia_wallpaper_toml(&home.join(".config/noctalia/settings.toml"), &clean_path);
    let uid = solar_common::current_uid();
    let uid_str = uid.to_string();
    let rt_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| format!("/run/user/{}", uid));
    let dbus_addr = std::env::var("DBUS_SESSION_BUS_ADDRESS")
        .unwrap_or_else(|_| format!("unix:path={}/bus", rt_dir));

    if Command::new("pgrep")
        .args(["-u", &uid_str, "-x", "noctalia"])
        .stdout(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
    {
        let mut ncmd = Command::new("noctalia");
        ncmd.env("XDG_RUNTIME_DIR", &rt_dir)
            .env("DBUS_SESSION_BUS_ADDRESS", &dbus_addr)
            .args(["msg", "wallpaper-set", &clean_path]);
        if let Ok(wd) = std::env::var("WAYLAND_DISPLAY") {
            ncmd.env("WAYLAND_DISPLAY", wd);
        } else if let Ok(rd) = std::fs::read_dir(&rt_dir) {
            if let Some(sock) = rd.flatten().find_map(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                (n.starts_with("wayland-") && !n.ends_with(".lock")).then_some(n)
            }) {
                ncmd.env("WAYLAND_DISPLAY", sock);
            }
        }
        let _ = ncmd.status();
    }

    // 2. Update We10X live QML surface (if active)
    let cfg = SolarConfig::load();
    if cfg.shell.engine == ShellEngine::We10x {
        let _ = Command::new("solar-shell")
            .env("XDG_RUNTIME_DIR", &rt_dir)
            .args(["we10x-ipc", "reloadConfig", "reload"])
            .status();
    }

    // 3. Update Caelestia state & live shell (if active)
    sync_caelestia_wallpaper_files(&home, &clean_path);
    if cfg.shell.engine == ShellEngine::Caelestia {
        let _ = Command::new("caelestia")
            .env("XDG_RUNTIME_DIR", &rt_dir)
            .args(["wallpaper", "-f", &clean_path])
            .status();
        let eff_app = cfg.effective_appearance();
        let has_custom_icon = !eff_app.icon_theme_override.trim().is_empty()
            && !eff_app.icon_theme_override.trim().eq_ignore_ascii_case("auto");
        if eff_app.sync_system_gtk || has_custom_icon {
            crate::appearance_sync::sync_system_appearance_headless(&cfg);
        }
    }

    // 4. Update end4-pC / ii-p3drovfx state & live shell (if active)
    sync_end4_wallpaper_json(&home, &clean_path);
    let end4_live_dir = crate::providers::find_running_quickshell_path(&["end4-pC"]);
    let ii_live_dir = crate::providers::find_running_quickshell_path(&["ii-p3drovfx"]);

    if cfg.shell.engine == ShellEngine::End4Pc || end4_live_dir.is_some() {
        let eff_app = cfg.effective_appearance();
        let launch_dir = end4_live_dir
            .unwrap_or_else(crate::providers::End4PcProvider::resolve_active_launch_dir);
        let ipc_ok = dispatch_quickshell_wallpapers_apply_ipc(
            &launch_dir,
            &clean_path,
            &rt_dir,
            eff_app.theme_lock_external_shells,
        );
        if !ipc_ok {
            for sw in [
                "/usr/share/quickshell/end4-pC/scripts/colors/switchwall.sh",
                "/etc/xdg/quickshell/end4-pC/scripts/colors/switchwall.sh",
            ] {
                if Path::new(sw).is_file() {
                    let _ = Command::new("bash")
                        .env("XDG_RUNTIME_DIR", &rt_dir)
                        .env(
                            "SOLARUI_THEME_LOCK",
                            if eff_app.theme_lock_external_shells {
                                "1"
                            } else {
                                "0"
                            },
                        )
                        .args([sw, "--image", &clean_path])
                        .status();
                    break;
                }
            }
        }
        let has_custom_icon = !eff_app.icon_theme_override.trim().is_empty()
            && !eff_app.icon_theme_override.trim().eq_ignore_ascii_case("auto");
        if eff_app.sync_system_gtk || has_custom_icon {
            crate::appearance_sync::sync_system_appearance_headless(&cfg);
        }
    }
    if cfg.shell.engine == ShellEngine::IiP3drovfx || ii_live_dir.is_some() {
        let launch_dir = ii_live_dir
            .unwrap_or_else(crate::providers::IiP3drovfxProvider::resolve_active_launch_dir);
        let eff_app = cfg.effective_appearance();
        let _ = dispatch_quickshell_wallpapers_apply_ipc(
            &launch_dir,
            &clean_path,
            &rt_dir,
            eff_app.theme_lock_external_shells,
        );
        let has_custom_icon = !eff_app.icon_theme_override.trim().is_empty()
            && !eff_app.icon_theme_override.trim().eq_ignore_ascii_case("auto");
        if eff_app.sync_system_gtk || has_custom_icon {
            crate::appearance_sync::sync_system_appearance_headless(&cfg);
        }
    }

    // 5. Sync GSettings (for Nautilus, portals, BlazeHouse, and lockscreen)
    if update_gsettings {
        for (schema, key) in [
            ("org.gnome.desktop.background", "picture-uri"),
            ("org.gnome.desktop.background", "picture-uri-dark"),
            ("org.gnome.desktop.screensaver", "picture-uri"),
        ] {
            let _ = Command::new("gsettings")
                .env("XDG_RUNTIME_DIR", &rt_dir)
                .env("DBUS_SESSION_BUS_ADDRESS", &dbus_addr)
                .args(["set", schema, key, &file_uri])
                .status();
        }
    }

    // 6. Auto-sync Pixie SDDM login background when enabled (and not during transient SolarWallpaper Loop)
    if cfg.display.auto_sync_sddm_wallpaper
        && cfg.solar_wallpaper.mode == solar_common::config::SolarWallpaperMode::Static
    {
        if blocking_sddm {
            let _ = sync_wallpaper_to_sddm_blocking(&clean_path);
        } else {
            sync_wallpaper_to_sddm_async(&clean_path);
        }
    }

    info!("Applied desktop wallpaper across SolarUI engines: {}", clean_path);
    Ok(clean_path)
}

static EXTERNAL_WP_BURST: std::sync::OnceLock<
    std::sync::Mutex<Option<(String, std::time::Instant)>>,
> = std::sync::OnceLock::new();

pub(crate) fn should_skip_external_burst(
    last_burst: &mut Option<(String, std::time::Instant)>,
    clean: &str,
    now: std::time::Instant,
) -> bool {
    if let Some((prev_path, prev_at)) = last_burst.as_ref() {
        if prev_path == clean && now.duration_since(*prev_at) < std::time::Duration::from_millis(800)
        {
            return true;
        }
    }
    *last_burst = Some((clean.to_string(), now));
    false
}

pub(crate) fn should_ignore_external_gsetting(
    clean: &str,
    last_stamp: &str,
    internal_poster_stamp: &str,
    video_active: bool,
) -> bool {
    if clean != last_stamp {
        return false;
    }
    if !video_active {
        return true;
    }
    // Self-emitted first/last video poster frame during Loop/Transition must NEVER kill the video loop!
    !internal_poster_stamp.is_empty() && clean == internal_poster_stamp
}

fn handle_external_gsetting_uri(raw_val: &str) {
    let Some(clean) = normalize_wallpaper_path(raw_val) else {
        return;
    };
    if is_builtin_we10x_wallpaper(&clean) {
        return;
    }
    let burst_lock = EXTERNAL_WP_BURST.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut guard) = burst_lock.lock() {
        if should_skip_external_burst(&mut guard, &clean, std::time::Instant::now()) {
            return;
        }
    }
    let last = std::fs::read_to_string(stamp_path())
        .unwrap_or_default()
        .trim()
        .to_string();
    let internal_poster = std::fs::read_to_string(internal_poster_stamp_path())
        .unwrap_or_default()
        .trim()
        .to_string();
    let cfg_now = SolarConfig::load();
    let video_active =
        cfg_now.solar_wallpaper.mode != solar_common::config::SolarWallpaperMode::Static;
    if should_ignore_external_gsetting(&clean, &last, &internal_poster, video_active) {
        return;
    }
    if let Err(e) = apply_wallpaper_everywhere(&clean, false) {
        warn!("GSettings wallpaper sync failed for {}: {}", clean, e);
    }
}

pub(crate) fn should_apply_polled_gsetting_change(
    previous_seen: &mut Option<String>,
    observed_raw: &str,
) -> Option<String> {
    let clean = normalize_wallpaper_path(observed_raw)?;
    if previous_seen.as_deref() == Some(clean.as_str()) {
        return None;
    }
    *previous_seen = Some(clean.clone());
    Some(clean)
}

/// Spawns a background listener watching `org.gnome.desktop.background` (line-buffered via `stdbuf -oL`
/// PLUS zero-overhead `~/.config/dconf/user` mtime polling) so setting a wallpaper from Nautilus
/// ("Set as Wallpaper"), BlazeHouse, or any portal immediately updates Noctalia, We10X, Caelestia,
/// and end4-pC live!
pub fn spawn_gsettings_wallpaper_watcher() {
    let uid = solar_common::current_uid();
    let rt_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| format!("/run/user/{}", uid));
    let dbus_addr = std::env::var("DBUS_SESSION_BUS_ADDRESS")
        .unwrap_or_else(|_| format!("unix:path={}/bus", rt_dir));

    // Seed stamp file with initial GSettings picture-uri so initial startup doesn't spuriously overwrite default.png
    if !stamp_path().exists() {
        if let Ok(out) = Command::new("gsettings")
            .env("XDG_RUNTIME_DIR", &rt_dir)
            .env("DBUS_SESSION_BUS_ADDRESS", &dbus_addr)
            .args(["get", "org.gnome.desktop.background", "picture-uri"])
            .output()
        {
            if out.status.success() {
                if let Some(init_clean) =
                    normalize_wallpaper_path(&String::from_utf8_lossy(&out.stdout))
                {
                    if let Some(parent) = stamp_path().parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = solar_common::persistence::atomic_write(
                        &stamp_path(),
                        init_clean.as_bytes(),
                    );
                }
            }
        }
    }

    // 1. Supervised real-time line-buffered `stdbuf -oL gsettings monitor` stream
    let rt1 = rt_dir.clone();
    let db1 = dbus_addr.clone();
    std::thread::spawn(move || loop {
        let mut cmd = if Path::new("/usr/bin/stdbuf").is_file() {
            let mut c = Command::new("/usr/bin/stdbuf");
            c.args(["-oL", "gsettings", "monitor", "org.gnome.desktop.background"]);
            c
        } else {
            let mut c = Command::new("gsettings");
            c.args(["monitor", "org.gnome.desktop.background"]);
            c
        };
        cmd.env("XDG_RUNTIME_DIR", &rt1)
            .env("DBUS_SESSION_BUS_ADDRESS", &db1)
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        match cmd.spawn() {
            Ok(mut child) => {
                if let Some(stdout) = child.stdout.take() {
                    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                        let trimmed = line.trim();
                        let raw_val = if let Some(rest) = trimmed.strip_prefix("picture-uri-dark:")
                        {
                            Some(rest.trim())
                        } else {
                            trimmed.strip_prefix("picture-uri:").map(|r| r.trim())
                        };
                        if let Some(val) = raw_val {
                            handle_external_gsetting_uri(val);
                        }
                    }
                }
                let _ = child.wait();
                warn!("gsettings wallpaper monitor exited unexpectedly; restarting in 2s");
            }
            Err(_) => {
                warn!("Could not start gsettings monitor for org.gnome.desktop.background; retrying in 2s");
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    });

    // 2. Deterministic dconf database mtime fallback (catches updates even if D-Bus wasn't up at t=0,
    //    but ONLY fires when picture-uri or picture-uri-dark actually changed — never on unrelated GTK/dconf writes!)
    std::thread::spawn(move || {
        let read_key = |key: &str| -> Option<String> {
            Command::new("gsettings")
                .env("XDG_RUNTIME_DIR", &rt_dir)
                .env("DBUS_SESSION_BUS_ADDRESS", &dbus_addr)
                .args(["get", "org.gnome.desktop.background", key])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| normalize_wallpaper_path(&String::from_utf8_lossy(&o.stdout)))
        };
        let mut last_seen_dark = read_key("picture-uri-dark");
        let mut last_seen_light = read_key("picture-uri");

        let dconf_file = home_dir().join(".config/dconf/user");
        let mut last_mtime = std::fs::metadata(&dconf_file)
            .and_then(|m| m.modified())
            .ok();
        loop {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            let cur_mtime = std::fs::metadata(&dconf_file)
                .and_then(|m| m.modified())
                .ok();
            if cur_mtime.is_some() && cur_mtime != last_mtime {
                last_mtime = cur_mtime;
                if let Some(cur_dark) = read_key("picture-uri-dark") {
                    if should_apply_polled_gsetting_change(&mut last_seen_dark, &cur_dark).is_some()
                    {
                        handle_external_gsetting_uri(&cur_dark);
                        last_seen_light = read_key("picture-uri");
                        continue;
                    }
                }
                if let Some(cur_light) = read_key("picture-uri") {
                    if should_apply_polled_gsetting_change(&mut last_seen_light, &cur_light)
                        .is_some()
                    {
                        handle_external_gsetting_uri(&cur_light);
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_noctalia_wallpaper_toml_updates_default_last_and_all_monitors() {
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("settings.toml");
        std::fs::write(
            &p,
            r#"[wallpaper]
enabled = true

[wallpaper.default]
path = "/old/default.jpg"

[wallpaper.last]
path = "/old/last.jpg"

[wallpaper.monitors.eDP-1]
path = "/usr/share/backgrounds/blazeos/Wallpaper1s.jpg"

[wallpaper.monitors.HDMI-A-1]
path = "/usr/share/backgrounds/blazeos/Wallpaper2s.jpg"
"#,
        )
        .unwrap();

        let new_wp = "/usr/share/backgrounds/blazeos/galaxy.png";
        update_noctalia_wallpaper_toml(&p, new_wp);
        let parsed: toml::Value = std::fs::read_to_string(&p).unwrap().parse().unwrap();
        assert_eq!(parsed["wallpaper"]["default"]["path"].as_str(), Some(new_wp));
        assert_eq!(parsed["wallpaper"]["last"]["path"].as_str(), Some(new_wp));
        assert_eq!(
            parsed["wallpaper"]["monitors"]["eDP-1"]["path"].as_str(),
            Some(new_wp)
        );
        assert_eq!(
            parsed["wallpaper"]["monitors"]["HDMI-A-1"]["path"].as_str(),
            Some(new_wp)
        );
    }

    #[test]
    fn polled_gsetting_ignores_unchanged_uri_on_unrelated_dconf_writes() {
        let td = tempfile::tempdir().unwrap();
        let img = td.path().join("wall.png");
        std::fs::write(&img, b"png").unwrap();
        let img_str = img.to_string_lossy().to_string();
        let mut prev = Some(std::fs::canonicalize(&img).unwrap().to_string_lossy().to_string());
        assert!(should_apply_polled_gsetting_change(&mut prev, &img_str).is_none());

        let img2 = td.path().join("wall2.png");
        std::fs::write(&img2, b"png2").unwrap();
        let img2_str = img2.to_string_lossy().to_string();
        assert!(should_apply_polled_gsetting_change(&mut prev, &img2_str).is_some());
        assert!(should_apply_polled_gsetting_change(&mut prev, &img2_str).is_none());
    }

    #[test]
    fn normalize_wallpaper_handles_file_uris_and_spaces() {
        let dir = std::env::temp_dir().join(format!("blaze_wp_t1_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = dir.join("My Cool Wallpaper.png");
        std::fs::write(&img, b"PNG").unwrap();

        let uri = format!(
            "file://{}",
            img.to_string_lossy().replace(' ', "%20")
        );
        let resolved = normalize_wallpaper_path(&format!("'{}'", uri)).unwrap();
        assert_eq!(
            PathBuf::from(resolved),
            std::fs::canonicalize(&img).unwrap()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_noctalia_wallpaper_toml_sets_default_path() {
        let dir = std::env::temp_dir().join(format!("blaze_wp_t2_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("settings.toml");
        update_noctalia_wallpaper_toml(&p, "/usr/share/backgrounds/blazeos/galaxy.png");
        let s = std::fs::read_to_string(&p).unwrap();
        assert!(s.contains("/usr/share/backgrounds/blazeos/galaxy.png"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn builtin_we10x_wallpapers_detected_accurately() {
        assert!(is_builtin_we10x_wallpaper(
            "/usr/share/backgrounds/blazeos/we10x/We10XOS-dark.png"
        ));
        assert!(!is_builtin_we10x_wallpaper(
            "/usr/share/backgrounds/blazeos/default.png"
        ));
    }

    #[test]
    fn sync_ii_p3drovfx_wallpaper_json_creates_and_updates_without_clobbering_settings() {
        let td = tempfile::tempdir().unwrap();
        let cfg = td.path().join("ii-p3drovfx/config.json");
        let wp1 = "/usr/share/backgrounds/blazeos/wallpaperplant.jpeg";

        // 1. Fresh creation includes configVersion=35 and wallpaperPath
        sync_ii_p3drovfx_wallpaper_json_file(&cfg, wp1).unwrap();
        let parsed: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
        assert_eq!(parsed["configVersion"].as_i64(), Some(35));
        assert_eq!(parsed["background"]["wallpaperPath"].as_str(), Some(wp1));
        assert_eq!(
            parsed["background"]["lightModeWallpaperPath"].as_str(),
            Some(wp1)
        );

        // 2. Existing config with unrelated user settings + stale per-monitor override
        let wp2 = "/usr/share/backgrounds/blazeos/galaxy.png";
        let existing = serde_json::json!({
            "configVersion": 35,
            "appearance": { "transparency": { "enable": true } },
            "background": {
                "wallpaperPath": "/usr/share/quickshell/ii-p3drovfx/assets/images/default_wallpaper.png",
                "useSeparateLightModeWallpaper": false,
                "lightModeWallpaperPath": "",
                "monitorWallpapers": [
                    { "monitor": "eDP-1", "path": "/usr/share/quickshell/ii-p3drovfx/assets/images/default_wallpaper.png" }
                ]
            }
        });
        std::fs::write(&cfg, serde_json::to_string_pretty(&existing).unwrap()).unwrap();
        sync_ii_p3drovfx_wallpaper_json_file(&cfg, wp2).unwrap();
        let updated: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
        assert_eq!(updated["appearance"]["transparency"]["enable"], serde_json::json!(true));
        assert_eq!(updated["background"]["wallpaperPath"].as_str(), Some(wp2));
        assert_eq!(
            updated["background"]["lightModeWallpaperPath"].as_str(),
            Some(wp2)
        );
        assert_eq!(
            updated["background"]["monitorWallpapers"][0]["path"].as_str(),
            Some("")
        );

        // 3. Symlink is refused safely
        let target = td.path().join("outside.json");
        std::fs::write(&target, b"{\"untouched\":true}").unwrap();
        let link = td.path().join("link-config.json");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        sync_ii_p3drovfx_wallpaper_json_file(&link, wp2).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "{\"untouched\":true}");

        // 4. Malformed JSON is NEVER clobbered
        let malformed = td.path().join("malformed.json");
        std::fs::write(&malformed, b"{ \"appearance\": { broken").unwrap();
        sync_ii_p3drovfx_wallpaper_json_file(&malformed, wp2).unwrap();
        assert_eq!(
            std::fs::read_to_string(&malformed).unwrap(),
            "{ \"appearance\": { broken"
        );
    }

    #[test]
    fn self_emitted_video_poster_does_not_kill_loop_while_external_static_pick_does() {
        // Self-emitted first_frame while video loop is active -> MUST be ignored!
        assert!(should_ignore_external_gsetting(
            "/cache/first_frame.png",
            "/cache/first_frame.png",
            "/cache/first_frame.png",
            true
        ));
        // User explicitly picks a previously-used static wallpaper while video loop is active -> MUST apply!
        assert!(!should_ignore_external_gsetting(
            "/Pictures/mountain.jpg",
            "/Pictures/mountain.jpg",
            "/cache/first_frame.png",
            true
        ));
        // User picks a brand new static wallpaper while video loop is active -> MUST apply!
        assert!(!should_ignore_external_gsetting(
            "/Pictures/new.jpg",
            "/cache/first_frame.png",
            "/cache/first_frame.png",
            true
        ));
        // Already-applied static wallpaper in static mode -> ignore duplicate
        assert!(should_ignore_external_gsetting(
            "/Pictures/new.jpg",
            "/Pictures/new.jpg",
            "",
            false
        ));
    }

    #[test]
    fn external_static_wallpaper_exits_video_mode_while_internal_poster_preserves_it() {
        use solar_common::config::SolarWallpaperMode;
        assert!(should_stop_video_loop_on_static_apply(false, SolarWallpaperMode::Loop));
        assert!(should_stop_video_loop_on_static_apply(
            false,
            SolarWallpaperMode::Transition
        ));
        assert!(!should_stop_video_loop_on_static_apply(
            false,
            SolarWallpaperMode::Static
        ));
        assert!(!should_stop_video_loop_on_static_apply(
            true,
            SolarWallpaperMode::Loop
        ));
    }

    #[test]
    fn external_gsettings_burst_dedup_suppresses_immediate_duplicate_only() {
        let t0 = std::time::Instant::now();
        let mut last = None;
        assert!(!should_skip_external_burst(&mut last, "/wp1.jpg", t0));
        assert!(should_skip_external_burst(
            &mut last,
            "/wp1.jpg",
            t0 + std::time::Duration::from_millis(120)
        ));
        assert!(!should_skip_external_burst(
            &mut last,
            "/wp2.jpg",
            t0 + std::time::Duration::from_millis(150)
        ));
        assert!(!should_skip_external_burst(
            &mut last,
            "/wp2.jpg",
            t0 + std::time::Duration::from_secs(2)
        ));
    }

    #[test]
    fn parse_quickshell_path_from_args_finds_live_daemon_and_ignores_ipc_clients() {
        let daemon_args: Vec<String> = vec![
            "/usr/bin/quickshell",
            "--path",
            "/tmp/cache/solarui/ii-p3drovfx-local/quickshell/ii",
            "--daemonize",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(
            crate::providers::parse_quickshell_path_from_args(&daemon_args, &["ii-p3drovfx"]),
            Some(PathBuf::from(
                "/tmp/cache/solarui/ii-p3drovfx-local/quickshell/ii"
            ))
        );

        let ipc_args: Vec<String> = vec![
            "/usr/bin/quickshell",
            "--path",
            "/usr/share/quickshell/end4-pC",
            "ipc",
            "call",
            "wallpapers",
            "apply",
            "/tmp/x.jpg",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(
            crate::providers::parse_quickshell_path_from_args(&ipc_args, &["end4-pC"]),
            None
        );
    }
}
