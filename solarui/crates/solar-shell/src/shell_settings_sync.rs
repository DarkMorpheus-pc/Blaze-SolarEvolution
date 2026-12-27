use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use solar_common::{ShellEngine, SolarConfig};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnifiedBarSettings {
    pub position: String, // "top" | "bottom"
    pub floating: bool,
    pub compact_or_autohide: bool,
    pub opacity_pct: u8,
}

impl Default for UnifiedBarSettings {
    fn default() -> Self {
        Self {
            position: "top".to_string(),
            floating: true,
            compact_or_autohide: false,
            opacity_pct: 92,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoctaliaFineSettings {
    pub bar_position: String,
    pub bar_floating: bool,
    pub bar_density: String,
    pub visualizer_enabled: bool,
    pub workspace_labels: bool,
    pub background_opacity: f64,
}

impl Default for NoctaliaFineSettings {
    fn default() -> Self {
        Self {
            bar_position: "top".to_string(),
            bar_floating: false,
            bar_density: "default".to_string(),
            visualizer_enabled: true,
            workspace_labels: true,
            background_opacity: 0.90,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaelestiaFineSettings {
    pub bar_bottom: bool,
    pub bar_persistent: bool,
    pub show_dashboard: bool,
    pub show_launcher: bool,
    pub transparency_enabled: bool,
    pub transparency_base: f64,
}

impl Default for CaelestiaFineSettings {
    fn default() -> Self {
        Self {
            bar_bottom: false,
            bar_persistent: true,
            show_dashboard: true,
            show_launcher: true,
            transparency_enabled: false,
            transparency_base: 0.85,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IllogicalFineSettings {
    pub bar_bottom: bool,
    pub corner_style: i64, // 0=hug, 1=floating, 2=rectangular
    pub floating_notch: bool,
    pub auto_hide: bool,
    pub dock_enable: bool,
    pub overview_style: String, // "niri" | "hypr"
    pub transparency_enable: bool,
}

impl Default for IllogicalFineSettings {
    fn default() -> Self {
        Self {
            bar_bottom: false,
            corner_style: 1,
            floating_notch: false,
            auto_hide: false,
            dock_enable: false,
            overview_style: "niri".to_string(),
            transparency_enable: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct We10xFineSettings {
    pub theme_mode: String,
    pub start_icon: String,
    pub accent_color: String,
    pub colorize_surfaces: bool,
    pub taskbar_opacity_pct: u8,
    pub desktop_icons: bool,
    pub wallpaper: String,
    pub clock_24h: bool,
    pub show_seconds: bool,
    pub pinned_apps: Vec<String>,
}

impl From<&SolarConfig> for We10xFineSettings {
    fn from(cfg: &SolarConfig) -> Self {
        Self {
            theme_mode: cfg.shell.we10x_theme_mode.clone(),
            start_icon: cfg.shell.we10x_start_icon.clone(),
            accent_color: crate::we10x_profile::normalize_hex_color(&cfg.shell.we10x_accent_color),
            colorize_surfaces: cfg.shell.we10x_colorize_surfaces,
            taskbar_opacity_pct: cfg.shell.we10x_taskbar_opacity_pct.clamp(45, 100),
            desktop_icons: cfg.shell.we10x_desktop_icons,
            wallpaper: cfg.shell.we10x_wallpaper.clone(),
            clock_24h: cfg.shell.we10x_clock_24h,
            show_seconds: cfg.shell.we10x_show_seconds,
            pinned_apps: cfg.shell.we10x_pinned_apps.clone(),
        }
    }
}

fn ensure_parent(path: &Path) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
}

fn read_json_value(path: &Path) -> serde_json::Value {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| serde_json::json!({}))
}

fn write_json_value(path: &Path, val: &serde_json::Value) -> Result<()> {
    ensure_parent(path);
    let formatted = serde_json::to_string_pretty(val)?;
    solar_common::persistence::atomic_write(path, formatted.as_bytes())?;
    Ok(())
}

fn ensure_json_obj<'a>(
    root: &'a mut serde_json::Value,
    keys: &[&str],
) -> &'a mut serde_json::Map<String, serde_json::Value> {
    let mut cur = root;
    for k in keys {
        if !cur.is_object() {
            *cur = serde_json::json!({});
        }
        let map = cur.as_object_mut().expect("object guaranteed");
        cur = map
            .entry((*k).to_string())
            .or_insert_with(|| serde_json::json!({}));
    }
    if !cur.is_object() {
        *cur = serde_json::json!({});
    }
    cur.as_object_mut().expect("object guaranteed")
}

fn read_toml_value(path: &Path) -> toml::Value {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| toml::from_str::<toml::Value>(&s).ok())
        .filter(|v| v.is_table())
        .unwrap_or_else(|| toml::Value::Table(toml::map::Map::new()))
}

fn ensure_toml_value_table<'a>(
    val: &'a mut toml::Value,
    key: &str,
) -> &'a mut toml::map::Map<String, toml::Value> {
    if !val.is_table() {
        *val = toml::Value::Table(toml::map::Map::new());
    }
    let root = val.as_table_mut().expect("table guaranteed");
    let entry = root
        .entry(key.to_string())
        .or_insert_with(|| toml::Value::Table(toml::map::Map::new()));
    if !entry.is_table() {
        *entry = toml::Value::Table(toml::map::Map::new());
    }
    entry.as_table_mut().expect("table guaranteed")
}

fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/tmp"))
}

pub fn illogical_config_rel_path(is_ii_p3drovfx: bool) -> &'static str {
    if is_ii_p3drovfx {
        ".config/ii-p3drovfx/config.json"
    } else {
        ".config/illogical-impulse/config.json"
    }
}

pub fn load_noctalia_settings_in_home(home: &Path) -> NoctaliaFineSettings {
    let path = home.join(".local/state/noctalia/settings.toml");
    let val = read_toml_value(&path);
    let mut out = NoctaliaFineSettings::default();
    if let Some(bar) = val.get("bar").and_then(|v| v.as_table()) {
        if let Some(pos) = bar.get("position").and_then(|v| v.as_str()) {
            if matches!(pos, "top" | "bottom" | "left" | "right") {
                out.bar_position = pos.to_string();
            }
        }
        if let Some(fl) = bar.get("floating").and_then(|v| v.as_bool()) {
            out.bar_floating = fl;
        }
        if let Some(dens) = bar.get("density").and_then(|v| v.as_str()) {
            out.bar_density = dens.to_string();
        }
        if let Some(vis) = bar.get("audio_visualizer").and_then(|v| v.as_bool()) {
            out.visualizer_enabled = vis;
        }
        if let Some(wl) = bar.get("show_workspace_labels").and_then(|v| v.as_bool()) {
            out.workspace_labels = wl;
        }
        if let Some(op) = bar.get("background_opacity").and_then(|v| v.as_float()) {
            out.background_opacity = op.clamp(0.45, 1.0);
        }
    }
    out
}

pub fn save_noctalia_settings_in_home(home: &Path, s: &NoctaliaFineSettings) -> Result<()> {
    let path = home.join(".local/state/noctalia/settings.toml");
    ensure_parent(&path);
    let mut doc = read_toml_value(&path);
    {
        let bar = ensure_toml_value_table(&mut doc, "bar");
        let pos = if matches!(s.bar_position.as_str(), "top" | "bottom") {
            s.bar_position.as_str()
        } else {
            "top"
        };
        bar.insert(
            "position".to_string(),
            toml::Value::String(pos.to_string()),
        );
        bar.insert("floating".to_string(), toml::Value::Boolean(s.bar_floating));
        let density = if s.bar_density == "compact" {
            "compact"
        } else {
            "default"
        };
        bar.insert(
            "density".to_string(),
            toml::Value::String(density.to_string()),
        );
        bar.insert(
            "audio_visualizer".to_string(),
            toml::Value::Boolean(s.visualizer_enabled),
        );
        bar.insert(
            "show_workspace_labels".to_string(),
            toml::Value::Boolean(s.workspace_labels),
        );
        bar.insert(
            "background_opacity".to_string(),
            toml::Value::Float(s.background_opacity.clamp(0.45, 1.0)),
        );
    }
    let _ = crate::noctalia_config::sanitize_noctalia_toml_doc(&mut doc);
    let serialized = toml::to_string_pretty(&doc)?;
    solar_common::persistence::atomic_write(&path, serialized.as_bytes())?;
    Ok(())
}

pub fn load_caelestia_settings_in_home(home: &Path) -> CaelestiaFineSettings {
    let val = read_json_value(&home.join(".config/caelestia/shell.json"));
    let mut out = CaelestiaFineSettings::default();
    if let Some(b) = val.pointer("/bar/bottom").and_then(|v| v.as_bool()) {
        out.bar_bottom = b;
    }
    if let Some(b) = val.pointer("/bar/persistent").and_then(|v| v.as_bool()) {
        out.bar_persistent = b;
    }
    if let Some(b) = val.pointer("/dashboard/enabled").and_then(|v| v.as_bool()) {
        out.show_dashboard = b;
    }
    if let Some(b) = val.pointer("/launcher/enabled").and_then(|v| v.as_bool()) {
        out.show_launcher = b;
    }
    if let Some(b) = val
        .pointer("/appearance/transparency/enabled")
        .and_then(|v| v.as_bool())
    {
        out.transparency_enabled = b;
    }
    if let Some(f) = val
        .pointer("/appearance/transparency/base")
        .and_then(|v| v.as_f64())
    {
        out.transparency_base = f.clamp(0.45, 1.0);
    }
    out
}

pub fn save_caelestia_settings_in_home(home: &Path, s: &CaelestiaFineSettings) -> Result<()> {
    let path = home.join(".config/caelestia/shell.json");
    let mut val = read_json_value(&path);
    {
        let bar = ensure_json_obj(&mut val, &["bar"]);
        bar.insert("bottom".to_string(), serde_json::json!(s.bar_bottom));
        bar.insert("persistent".to_string(), serde_json::json!(s.bar_persistent));
    }
    {
        let dash = ensure_json_obj(&mut val, &["dashboard"]);
        dash.insert("enabled".to_string(), serde_json::json!(s.show_dashboard));
    }
    {
        let launcher = ensure_json_obj(&mut val, &["launcher"]);
        launcher.insert("enabled".to_string(), serde_json::json!(s.show_launcher));
    }
    {
        let trans = ensure_json_obj(&mut val, &["appearance", "transparency"]);
        trans.insert("enabled".to_string(), serde_json::json!(s.transparency_enabled));
        trans.insert(
            "base".to_string(),
            serde_json::json!(s.transparency_base.clamp(0.45, 1.0)),
        );
    }
    write_json_value(&path, &val)
}

pub fn load_illogical_settings_in_home(
    home: &Path,
    is_ii_p3drovfx: bool,
) -> IllogicalFineSettings {
    let val = read_json_value(&home.join(illogical_config_rel_path(is_ii_p3drovfx)));
    let mut out = IllogicalFineSettings::default();
    if let Some(b) = val.pointer("/bar/bottom").and_then(|v| v.as_bool()) {
        out.bar_bottom = b;
    }
    if let Some(n) = val.pointer("/bar/cornerStyle").and_then(|v| v.as_i64()) {
        out.corner_style = n.clamp(0, 2);
    }
    if let Some(b) = val.pointer("/bar/floatingNotch").and_then(|v| v.as_bool()) {
        out.floating_notch = b;
    }
    if let Some(b) = val
        .pointer("/bar/autoHide/enable")
        .and_then(|v| v.as_bool())
    {
        out.auto_hide = b;
    }
    if let Some(b) = val.pointer("/dock/enable").and_then(|v| v.as_bool()) {
        out.dock_enable = b;
    }
    if let Some(st) = val.pointer("/overview/style").and_then(|v| v.as_str()) {
        out.overview_style = st.to_string();
    }
    if let Some(b) = val
        .pointer("/appearance/transparency/enable")
        .and_then(|v| v.as_bool())
    {
        out.transparency_enable = b;
    }
    out
}

pub fn save_illogical_settings_in_home(
    home: &Path,
    is_ii_p3drovfx: bool,
    s: &IllogicalFineSettings,
) -> Result<()> {
    let path = home.join(illogical_config_rel_path(is_ii_p3drovfx));
    let mut val = read_json_value(&path);
    {
        let bar = ensure_json_obj(&mut val, &["bar"]);
        bar.insert("bottom".to_string(), serde_json::json!(s.bar_bottom));
        bar.insert(
            "cornerStyle".to_string(),
            serde_json::json!(s.corner_style.clamp(0, 2)),
        );
        bar.insert("floatingNotch".to_string(), serde_json::json!(s.floating_notch));
    }
    {
        let ah = ensure_json_obj(&mut val, &["bar", "autoHide"]);
        ah.insert("enable".to_string(), serde_json::json!(s.auto_hide));
    }
    {
        let dock = ensure_json_obj(&mut val, &["dock"]);
        dock.insert("enable".to_string(), serde_json::json!(s.dock_enable));
    }
    {
        let ov = ensure_json_obj(&mut val, &["overview"]);
        ov.insert("style".to_string(), serde_json::json!(s.overview_style));
    }
    {
        let tr = ensure_json_obj(&mut val, &["appearance", "transparency"]);
        tr.insert("enable".to_string(), serde_json::json!(s.transparency_enable));
    }
    write_json_value(&path, &val)
}

pub fn load_unified_bar_in_home(
    home: &Path,
    engine: ShellEngine,
    cfg: &SolarConfig,
) -> UnifiedBarSettings {
    match engine {
        ShellEngine::Noctalia => {
            let s = load_noctalia_settings_in_home(home);
            UnifiedBarSettings {
                position: if s.bar_position == "bottom" {
                    "bottom".to_string()
                } else {
                    "top".to_string()
                },
                floating: s.bar_floating,
                compact_or_autohide: s.bar_density == "compact",
                opacity_pct: (s.background_opacity * 100.0).round().clamp(45.0, 100.0) as u8,
            }
        }
        ShellEngine::Caelestia => {
            let s = load_caelestia_settings_in_home(home);
            UnifiedBarSettings {
                position: if s.bar_bottom {
                    "bottom".to_string()
                } else {
                    "top".to_string()
                },
                floating: true,
                compact_or_autohide: !s.bar_persistent,
                opacity_pct: (s.transparency_base * 100.0).round().clamp(45.0, 100.0) as u8,
            }
        }
        ShellEngine::End4Pc | ShellEngine::IiP3drovfx => {
            let s = load_illogical_settings_in_home(home, engine == ShellEngine::IiP3drovfx);
            UnifiedBarSettings {
                position: if s.bar_bottom {
                    "bottom".to_string()
                } else {
                    "top".to_string()
                },
                floating: s.corner_style == 1,
                compact_or_autohide: s.auto_hide,
                opacity_pct: if s.transparency_enable { 85 } else { 100 },
            }
        }
        ShellEngine::We10x => UnifiedBarSettings {
            position: "bottom".to_string(),
            floating: false,
            compact_or_autohide: false,
            opacity_pct: cfg.shell.we10x_taskbar_opacity_pct.clamp(45, 100),
        },
        ShellEngine::SolarNative => UnifiedBarSettings {
            position: "bottom".to_string(),
            floating: true,
            compact_or_autohide: false,
            opacity_pct: 92,
        },
    }
}

pub fn save_unified_bar_in_home(
    home: &Path,
    engine: ShellEngine,
    bar: &UnifiedBarSettings,
) -> Result<()> {
    let opacity_pct = bar.opacity_pct.clamp(45, 100);
    let opacity_f = opacity_pct as f64 / 100.0;
    let is_bottom = bar.position == "bottom";

    match engine {
        ShellEngine::Noctalia => {
            let mut s = load_noctalia_settings_in_home(home);
            s.bar_position = if is_bottom {
                "bottom".to_string()
            } else {
                "top".to_string()
            };
            s.bar_floating = bar.floating;
            s.bar_density = if bar.compact_or_autohide {
                "compact".to_string()
            } else {
                "default".to_string()
            };
            s.background_opacity = opacity_f;
            save_noctalia_settings_in_home(home, &s)?;
        }
        ShellEngine::Caelestia => {
            let mut s = load_caelestia_settings_in_home(home);
            s.bar_bottom = is_bottom;
            s.bar_persistent = !bar.compact_or_autohide;
            s.transparency_enabled = opacity_pct < 98;
            s.transparency_base = opacity_f;
            save_caelestia_settings_in_home(home, &s)?;
        }
        ShellEngine::End4Pc | ShellEngine::IiP3drovfx => {
            let is_ii = engine == ShellEngine::IiP3drovfx;
            let mut s = load_illogical_settings_in_home(home, is_ii);
            s.bar_bottom = is_bottom;
            s.corner_style = if bar.floating { 1 } else { 0 };
            s.auto_hide = bar.compact_or_autohide;
            s.transparency_enable = opacity_pct < 98;
            save_illogical_settings_in_home(home, is_ii, &s)?;
        }
        ShellEngine::We10x | ShellEngine::SolarNative => {
            // Managed natively by SolarConfig / solarui-layer's own settings
        }
    }
    Ok(())
}

pub fn load_unified_bar(engine: ShellEngine, cfg: &SolarConfig) -> UnifiedBarSettings {
    load_unified_bar_in_home(&home_dir(), engine, cfg)
}

pub fn save_unified_bar(engine: ShellEngine, bar: &UnifiedBarSettings) -> Result<()> {
    if engine == ShellEngine::We10x {
        SolarConfig::update(|c| {
            c.shell.we10x_taskbar_opacity_pct = bar.opacity_pct.clamp(45, 100);
        })?;
        return Ok(());
    }
    save_unified_bar_in_home(&home_dir(), engine, bar)
}

pub fn load_noctalia_settings() -> NoctaliaFineSettings {
    load_noctalia_settings_in_home(&home_dir())
}

pub fn save_noctalia_settings(s: &NoctaliaFineSettings) -> Result<()> {
    save_noctalia_settings_in_home(&home_dir(), s)
}

pub fn load_caelestia_settings() -> CaelestiaFineSettings {
    load_caelestia_settings_in_home(&home_dir())
}

pub fn save_caelestia_settings(s: &CaelestiaFineSettings) -> Result<()> {
    save_caelestia_settings_in_home(&home_dir(), s)
}

pub fn load_illogical_settings(is_ii_p3drovfx: bool) -> IllogicalFineSettings {
    load_illogical_settings_in_home(&home_dir(), is_ii_p3drovfx)
}

pub fn save_illogical_settings(is_ii_p3drovfx: bool, s: &IllogicalFineSettings) -> Result<()> {
    save_illogical_settings_in_home(&home_dir(), is_ii_p3drovfx, s)
}

pub fn discover_iipack_script() -> PathBuf {
    let checkout = std::env::current_exe().ok().and_then(|p| {
        p.parent()
            .map(|d| d.join("../../../blazeos_custom_apps/usr/share/ii-icon-pack/scripts/iipack.py"))
    });
    let candidates = [
        Some(PathBuf::from("/usr/share/ii-icon-pack/scripts/iipack.py")),
        checkout,
    ];
    candidates
        .into_iter()
        .flatten()
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("/usr/share/ii-icon-pack/scripts/iipack.py"))
}

/// Builds an invocation of `ii-icon-pack`'s `iipack.py` targeting a user-writable `out_dir`
/// (e.g. `$HOME/.local/share/icons/ii-icon-pack`), never mutating `/usr/share/icons/ii-icon-pack`.
pub fn render_ii_icon_pack_cmd(
    shape: &str,
    accent_hex: Option<&str>,
    out_dir: &Path,
) -> std::process::Command {
    let script = discover_iipack_script();
    let valid_shape = match shape.trim().to_ascii_lowercase().as_str() {
        "circle" | "rounded" | "cookie-9" | "teardrop" | "squircle" => {
            shape.trim().to_ascii_lowercase()
        }
        _ => "squircle".to_string(),
    };
    let mut cmd = std::process::Command::new("python3");
    cmd.arg(script)
        .arg("install")
        .arg("--dest")
        .arg(out_dir)
        .arg("--shape")
        .arg(valid_shape);
    if let Some(hex) = accent_hex {
        let trimmed = hex.trim();
        if trimmed.starts_with('#') && trimmed.len() == 7 {
            cmd.arg("--plate-color").arg(trimmed);
        }
    }
    cmd
}

pub fn render_ii_icon_pack_to_user_dir(
    shape: &str,
    accent_hex: Option<&str>,
) -> Result<PathBuf> {
    let dest = home_dir().join(".local/share/icons/ii-icon-pack");
    ensure_parent(&dest.join("index.theme"));
    let mut cmd = render_ii_icon_pack_cmd(shape, accent_hex, &dest);
    let out = cmd
        .output()
        .context("Failed to execute iipack.py icon pack renderer")?;
    anyhow::ensure!(
        out.status.success(),
        "iipack.py failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noctalia_settings_roundtrip_and_never_emits_banned_taskbar_table() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let s = NoctaliaFineSettings {
            bar_position: "bottom".to_string(),
            bar_floating: true,
            bar_density: "compact".to_string(),
            visualizer_enabled: false,
            workspace_labels: true,
            background_opacity: 0.78,
        };
        save_noctalia_settings_in_home(home, &s).unwrap();
        let loaded = load_noctalia_settings_in_home(home);
        assert_eq!(loaded, s);

        let raw = fs::read_to_string(home.join(".local/state/noctalia/settings.toml")).unwrap();
        assert!(!raw.contains("[bar.taskbar]"));
        assert!(!raw.contains("border = \"none\""));
    }

    #[test]
    fn caelestia_and_illogical_settings_roundtrip_for_both_shells() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();

        let cs = CaelestiaFineSettings {
            bar_bottom: true,
            bar_persistent: false,
            show_dashboard: true,
            show_launcher: true,
            transparency_enabled: true,
            transparency_base: 0.72,
        };
        save_caelestia_settings_in_home(home, &cs).unwrap();
        assert_eq!(load_caelestia_settings_in_home(home), cs);

        for is_ii in [false, true] {
            let il = IllogicalFineSettings {
                bar_bottom: is_ii,
                corner_style: if is_ii { 2 } else { 1 },
                floating_notch: is_ii,
                auto_hide: true,
                dock_enable: is_ii,
                overview_style: "niri".to_string(),
                transparency_enable: true,
            };
            save_illogical_settings_in_home(home, is_ii, &il).unwrap();
            assert_eq!(load_illogical_settings_in_home(home, is_ii), il);
        }
    }

    #[test]
    fn unified_bar_sync_maps_across_all_non_we10x_engines() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let cfg = SolarConfig::default();

        for engine in [
            ShellEngine::Noctalia,
            ShellEngine::Caelestia,
            ShellEngine::End4Pc,
            ShellEngine::IiP3drovfx,
        ] {
            let bar = UnifiedBarSettings {
                position: "bottom".to_string(),
                floating: false,
                compact_or_autohide: true,
                opacity_pct: 80,
            };
            save_unified_bar_in_home(home, engine, &bar).unwrap();
            let back = load_unified_bar_in_home(home, engine, &cfg);
            assert_eq!(back.position, "bottom");
            assert_eq!(back.compact_or_autohide, true);
        }
    }

    #[test]
    fn render_ii_icon_pack_cmd_builds_safe_user_dest_args() {
        let out = PathBuf::from("/tmp/blaze-test-icons");
        let cmd = render_ii_icon_pack_cmd("cookie-9", Some("#38bdf8"), &out);
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(args.iter().any(|a| a.ends_with("iipack.py")));
        assert!(args.windows(2).any(|w| w == ["--dest", "/tmp/blaze-test-icons"]));
        assert!(args.windows(2).any(|w| w == ["--shape", "cookie-9"]));
        assert!(args.windows(2).any(|w| w == ["--plate-color", "#38bdf8"]));
    }
}
