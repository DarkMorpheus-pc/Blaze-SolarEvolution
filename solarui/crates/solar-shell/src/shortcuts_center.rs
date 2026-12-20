// ==============================================================================
// SolarUI Keyboard Shortcuts Center — Live Niri & Blaze Motion Bind Editor,
// Conflict Checker, and Standard / 65% Compact Keyboard Presets
// ==============================================================================

use crate::magic_pointer_shortcut::{
    display_shortcut_label, normalize_niri_shortcut, parse_niri_binds, read_effective_niri_kdl,
    user_niri_kdl_path,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutCategory {
    Window,
    Shell,
    Apps,
    BlazeMotion,
}

impl ShortcutCategory {
    pub fn label(self, is_tr: bool) -> &'static str {
        match (self, is_tr) {
            (Self::Window, true) => "Pencere & Odak",
            (Self::Window, false) => "Window & Focus",
            (Self::Shell, true) => "SolarUI & Kabuk",
            (Self::Shell, false) => "SolarUI & Shell",
            (Self::Apps, true) => "Uygulamalar & Ekran",
            (Self::Apps, false) => "Apps & Capture",
            (Self::BlazeMotion, true) => "Blaze Motion (Klip)",
            (Self::BlazeMotion, false) => "Blaze Motion (Clips)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardPreset {
    Standard,
    Compact65,
}

#[derive(Debug, Clone, Copy)]
pub enum ShortcutBackend {
    NiriAction {
        /// Substring uniquely identifying the action inside `binds { ... }`.
        action_match: &'static str,
        /// Exact replacement RHS inside `{ ... }` when inserting/rewriting.
        action_rhs: &'static str,
        allow_inhibiting_false: bool,
    },
    BlazeMotion {
        action_id: &'static str,
        ctl_args: &'static [&'static str],
    },
}

#[derive(Debug, Clone, Copy)]
pub struct ShortcutSpec {
    pub id: &'static str,
    pub category: ShortcutCategory,
    pub title_tr: &'static str,
    pub title_en: &'static str,
    pub standard_combo: &'static str,
    pub compact65_combo: &'static str,
    pub backend: ShortcutBackend,
}

pub const SHORTCUT_CATALOG: &[ShortcutSpec] = &[
    // ── Window & Focus ───────────────────────────────────────────────────
    ShortcutSpec {
        id: "close-window",
        category: ShortcutCategory::Window,
        title_tr: "Etkin pencereyi kapat",
        title_en: "Close active window",
        standard_combo: "Mod+Q",
        compact65_combo: "Mod+Q",
        backend: ShortcutBackend::NiriAction {
            action_match: "close-window",
            action_rhs: "close-window;",
            allow_inhibiting_false: true,
        },
    },
    ShortcutSpec {
        id: "maximize-column",
        category: ShortcutCategory::Window,
        title_tr: "Pencereyi büyüt / geri al",
        title_en: "Maximize / restore window",
        standard_combo: "Mod+M",
        compact65_combo: "Mod+M",
        backend: ShortcutBackend::NiriAction {
            action_match: "maximize-column",
            action_rhs: "maximize-column;",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "fullscreen-window",
        category: ShortcutCategory::Window,
        title_tr: "Tam ekran",
        title_en: "Toggle fullscreen",
        standard_combo: "Mod+Shift+F",
        compact65_combo: "Mod+Shift+F",
        backend: ShortcutBackend::NiriAction {
            action_match: "fullscreen-window",
            action_rhs: "fullscreen-window;",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "toggle-floating",
        category: ShortcutCategory::Window,
        title_tr: "Yüzer (floating) pencere",
        title_en: "Toggle floating window",
        standard_combo: "Mod+F",
        compact65_combo: "Mod+F",
        backend: ShortcutBackend::NiriAction {
            action_match: "toggle-window-floating",
            action_rhs: "toggle-window-floating;",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "toggle-overview",
        category: ShortcutCategory::Window,
        title_tr: "Çalışma alanı genel görünümü",
        title_en: "Workspace overview",
        standard_combo: "Mod+Tab",
        compact65_combo: "Mod+Tab",
        backend: ShortcutBackend::NiriAction {
            action_match: "toggle-overview",
            action_rhs: "toggle-overview;",
            allow_inhibiting_false: true,
        },
    },
    ShortcutSpec {
        id: "focus-left",
        category: ShortcutCategory::Window,
        title_tr: "Soldaki pencereye odaklan",
        title_en: "Focus window left",
        standard_combo: "Mod+Left",
        compact65_combo: "Mod+Alt+H",
        backend: ShortcutBackend::NiriAction {
            action_match: "focus-column-left",
            action_rhs: "focus-column-left;",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "focus-right",
        category: ShortcutCategory::Window,
        title_tr: "Sağdaki pencereye odaklan",
        title_en: "Focus window right",
        standard_combo: "Mod+Right",
        compact65_combo: "Mod+Alt+L",
        backend: ShortcutBackend::NiriAction {
            action_match: "focus-column-right",
            action_rhs: "focus-column-right;",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "focus-up",
        category: ShortcutCategory::Window,
        title_tr: "Yukarıdaki pencereye odaklan",
        title_en: "Focus window up",
        standard_combo: "Mod+Up",
        compact65_combo: "Mod+Alt+K",
        backend: ShortcutBackend::NiriAction {
            action_match: "focus-window-up",
            action_rhs: "focus-window-up;",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "focus-down",
        category: ShortcutCategory::Window,
        title_tr: "Aşağıdaki pencereye odaklan",
        title_en: "Focus window down",
        standard_combo: "Mod+Down",
        compact65_combo: "Mod+Alt+J",
        backend: ShortcutBackend::NiriAction {
            action_match: "focus-window-down",
            action_rhs: "focus-window-down;",
            allow_inhibiting_false: false,
        },
    },
    // ── SolarUI & Shell ──────────────────────────────────────────────────
    ShortcutSpec {
        id: "omnibar",
        category: ShortcutCategory::Shell,
        title_tr: "Blaze AI Omnibar",
        title_en: "Blaze AI Omnibar",
        standard_combo: "Mod+Space",
        compact65_combo: "Mod+Space",
        backend: ShortcutBackend::NiriAction {
            action_match: "\"omnibar\"",
            action_rhs: "spawn \"solar-shell\" \"omnibar\";",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "launcher",
        category: ShortcutCategory::Shell,
        title_tr: "Uygulama başlatıcı",
        title_en: "App launcher",
        standard_combo: "Mod+R",
        compact65_combo: "Mod+R",
        backend: ShortcutBackend::NiriAction {
            action_match: "\"launcher\"",
            action_rhs: "spawn \"solar-shell\" \"route\" \"launcher\";",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "settings",
        category: ShortcutCategory::Shell,
        title_tr: "SolarUI Ayarları",
        title_en: "SolarUI Settings",
        standard_combo: "Mod+I",
        compact65_combo: "Mod+I",
        backend: ShortcutBackend::NiriAction {
            action_match: "\"settings\"",
            action_rhs: "spawn \"solar-shell\" \"settings\";",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "control-center",
        category: ShortcutCategory::Shell,
        title_tr: "Denetim Merkezi",
        title_en: "Control Center",
        standard_combo: "Mod+S",
        compact65_combo: "Mod+S",
        backend: ShortcutBackend::NiriAction {
            action_match: "\"control-center\"",
            action_rhs: "spawn \"solar-shell\" \"route\" \"control-center\";",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "lock-screen",
        category: ShortcutCategory::Shell,
        title_tr: "Ekranı kilitle",
        title_en: "Lock screen",
        standard_combo: "Mod+L",
        compact65_combo: "Mod+L",
        backend: ShortcutBackend::NiriAction {
            action_match: "\"solar-lock\"",
            action_rhs: "spawn \"solar-lock\";",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "gamezone",
        category: ShortcutCategory::Shell,
        title_tr: "GameZone oyun merkezi",
        title_en: "GameZone hub",
        standard_combo: "Mod+G",
        compact65_combo: "Mod+G",
        backend: ShortcutBackend::NiriAction {
            action_match: "\"gamezone\"",
            action_rhs: "spawn \"solar-shell\" \"gamezone\";",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "time-scrubber",
        category: ShortcutCategory::Shell,
        title_tr: "Blaze Time-Scrubber",
        title_en: "Blaze Time-Scrubber",
        standard_combo: "Mod+Shift+Z",
        compact65_combo: "Mod+Shift+Z",
        backend: ShortcutBackend::NiriAction {
            action_match: "\"time-scrubber\"",
            action_rhs: "spawn \"solar-shell\" \"time-scrubber\";",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "subtitle-toggle",
        category: ShortcutCategory::Shell,
        title_tr: "Oyun içi altyazı çevirisi",
        title_en: "In-game subtitle translation",
        standard_combo: "Mod+Shift+T",
        compact65_combo: "Mod+Shift+T",
        backend: ShortcutBackend::NiriAction {
            action_match: "\"subtitle\"",
            action_rhs: "spawn \"solar-shell\" \"subtitle\" \"toggle\";",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "welcome-guide",
        category: ShortcutCategory::Shell,
        title_tr: "Karşılama ve kısayol rehberi",
        title_en: "Welcome & shortcuts guide",
        standard_combo: "Mod+F1",
        compact65_combo: "Mod+Slash",
        backend: ShortcutBackend::NiriAction {
            action_match: "\"welcome\"",
            action_rhs: "spawn \"solar-shell\" \"welcome\";",
            allow_inhibiting_false: false,
        },
    },
    // ── Apps & Capture ───────────────────────────────────────────────────
    ShortcutSpec {
        id: "terminal",
        category: ShortcutCategory::Apps,
        title_tr: "Uçbirim (Terminal)",
        title_en: "Terminal",
        standard_combo: "Mod+Return",
        compact65_combo: "Mod+Return",
        backend: ShortcutBackend::NiriAction {
            action_match: "exec kitty",
            action_rhs: "spawn \"sh\" \"-c\" \"command -v kitty >/dev/null && exec kitty || exec alacritty\";",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "files",
        category: ShortcutCategory::Apps,
        title_tr: "Dosyalar (Nautilus)",
        title_en: "Files (Nautilus)",
        standard_combo: "Mod+E",
        compact65_combo: "Mod+E",
        backend: ShortcutBackend::NiriAction {
            action_match: "\"nautilus\"",
            action_rhs: "spawn \"nautilus\";",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "firehub",
        category: ShortcutCategory::Apps,
        title_tr: "FireHub Uygulama Merkezi",
        title_en: "FireHub App Center",
        standard_combo: "Mod+H",
        compact65_combo: "Mod+H",
        backend: ShortcutBackend::NiriAction {
            action_match: "\"firehub\"",
            action_rhs: "spawn \"firehub\";",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "screenshot-region",
        category: ShortcutCategory::Apps,
        title_tr: "Bölgesel ekran görüntüsü",
        title_en: "Region screenshot",
        standard_combo: "Print",
        compact65_combo: "Mod+Shift+P",
        backend: ShortcutBackend::NiriAction {
            action_match: "grim -g",
            action_rhs: "spawn \"sh\" \"-c\" \"IMG=$(mktemp --suffix=.png) && grim -g \\\"$(slurp)\\\" \\\"$IMG\\\" && wl-copy < \\\"$IMG\\\" && swappy -f \\\"$IMG\\\"; rm -f \\\"$IMG\\\"\";",
            allow_inhibiting_false: false,
        },
    },
    ShortcutSpec {
        id: "screenshot-full",
        category: ShortcutCategory::Apps,
        title_tr: "Tam ekran görüntüsü",
        title_en: "Fullscreen screenshot",
        standard_combo: "Alt+Print",
        compact65_combo: "Mod+Ctrl+Shift+P",
        backend: ShortcutBackend::NiriAction {
            action_match: "grim \"$IMG\"",
            action_rhs: "spawn \"sh\" \"-c\" \"IMG=$(mktemp --suffix=.png) && grim \\\"$IMG\\\" && wl-copy < \\\"$IMG\\\" && swappy -f \\\"$IMG\\\"; rm -f \\\"$IMG\\\"\";",
            allow_inhibiting_false: false,
        },
    },
    // ── Blaze Motion (Clips) ─────────────────────────────────────────────
    ShortcutSpec {
        id: "bm-save-clip",
        category: ShortcutCategory::BlazeMotion,
        title_tr: "Blaze Motion — Son anları kliple",
        title_en: "Blaze Motion — Save replay clip",
        standard_combo: "F8",
        compact65_combo: "Mod+Shift+C",
        backend: ShortcutBackend::BlazeMotion {
            action_id: "save-clip",
            ctl_args: &["save-clip"],
        },
    },
    ShortcutSpec {
        id: "bm-save-long",
        category: ShortcutCategory::BlazeMotion,
        title_tr: "Blaze Motion — Uzun tamponu kaydet",
        title_en: "Blaze Motion — Save extended clip",
        standard_combo: "Shift+F8",
        compact65_combo: "Mod+Alt+C",
        backend: ShortcutBackend::BlazeMotion {
            action_id: "save-long-clip",
            ctl_args: &["save-clip", "--long"],
        },
    },
    ShortcutSpec {
        id: "bm-bookmark",
        category: ShortcutCategory::BlazeMotion,
        title_tr: "Blaze Motion — Canlı işaret bırak",
        title_en: "Blaze Motion — Drop live bookmark",
        standard_combo: "F10",
        compact65_combo: "Mod+Shift+B",
        backend: ShortcutBackend::BlazeMotion {
            action_id: "bookmark",
            ctl_args: &["bookmark"],
        },
    },
];

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

fn blaze_motion_config_path() -> PathBuf {
    home_dir().join(".config/blaze-motion/config.toml")
}

fn blaze_motion_solarui_kdl_path() -> PathBuf {
    home_dir().join(".config/solarui/blaze-motion.kdl")
}

fn blaze_motion_niri_kdl_path() -> PathBuf {
    home_dir().join(".config/niri/blaze-motion.kdl")
}

fn resolve_blazectl_cmd() -> &'static str {
    if Path::new("/usr/bin/blazectl").is_file() {
        "/usr/bin/blazectl"
    } else {
        "blazectl"
    }
}

/// Reads current combo for a catalog entry from live Niri KDL or Blaze Motion KDL/TOML.
pub fn current_combo_for(spec: &ShortcutSpec) -> String {
    match spec.backend {
        ShortcutBackend::NiriAction { action_match, .. } => {
            let kdl = read_effective_niri_kdl();
            for bind in parse_niri_binds(&kdl) {
                if bind.action.contains(action_match) {
                    return bind
                        .canonical_trigger
                        .unwrap_or(bind.raw_trigger);
                }
            }
            spec.standard_combo.to_string()
        }
        ShortcutBackend::BlazeMotion { action_id, .. } => {
            if let Some(combo) = read_blaze_motion_hotkey(action_id) {
                return combo;
            }
            spec.standard_combo.to_string()
        }
    }
}

fn read_blaze_motion_hotkey(action_id: &str) -> Option<String> {
    let raw = fs::read_to_string(blaze_motion_config_path()).ok()?;
    let val: toml::Value = toml::from_str(&raw).ok()?;
    let arr = val.get("hotkeys")?.as_array()?;
    for item in arr {
        if item.get("action").and_then(|v| v.as_str()) == Some(action_id) {
            if let Some(combo) = item.get("combo").and_then(|v| v.as_str()) {
                return Some(
                    normalize_niri_shortcut(combo).unwrap_or_else(|_| combo.to_string()),
                );
            }
        }
    }
    None
}

/// Normalizes a shortcut input for either Niri or Blaze Motion (which also permits bare F1..F24 / single keys for clips).
pub fn normalize_combo_for_spec(spec: &ShortcutSpec, raw: &str) -> Result<String, (String, String)> {
    let trimmed = raw.trim();
    if matches!(spec.backend, ShortcutBackend::BlazeMotion { .. })
        && trimmed.len() == 1
        && trimmed.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return Ok(trimmed.to_ascii_uppercase());
    }
    normalize_niri_shortcut(trimmed)
}

pub fn pretty_combo(combo: &str, is_tr: bool) -> String {
    if combo.trim().is_empty() {
        return if is_tr { "Atanmamış" } else { "Unbound" }.to_string();
    }
    display_shortcut_label(combo, is_tr)
}

fn strip_comment(line: &str) -> &str {
    match line.find("//") {
        Some(idx) => &line[..idx],
        None => line,
    }
}

/// Rewrites the first Niri bind line matching `action_match` inside `binds { ... }`,
/// or inserts a new bind before the closing `}` of `binds { ... }`.
pub fn rewrite_niri_bind_in_kdl(
    kdl: &str,
    action_match: &str,
    new_combo: &str,
    action_rhs: &str,
    allow_inhibiting_false: bool,
) -> String {
    let mut out = Vec::new();
    let mut in_binds = false;
    let mut depth: i32 = 0;
    let mut replaced = false;

    for raw_line in kdl.lines() {
        let code = strip_comment(raw_line).trim();
        let entering = !in_binds
            && (code.starts_with("binds ") || code == "binds{" || code == "binds {")
            && code.contains('{');

        if in_binds && depth == 1 && code.contains(action_match) {
            if !replaced {
                let inhibit = if allow_inhibiting_false || code.contains("allow-inhibiting=false") {
                    " allow-inhibiting=false"
                } else {
                    ""
                };
                out.push(format!("    {new_combo}{inhibit} {{ {action_rhs} }}"));
                replaced = true;
            }
            continue;
        }

        if in_binds && depth == 1 && code.starts_with('}') && !replaced {
            let inhibit = if allow_inhibiting_false {
                " allow-inhibiting=false"
            } else {
                ""
            };
            out.push(format!("    {new_combo}{inhibit} {{ {action_rhs} }}"));
            replaced = true;
        }

        out.push(raw_line.to_string());

        if entering {
            in_binds = true;
            depth = 0;
        }
        if in_binds {
            for ch in code.chars() {
                if ch == '{' {
                    depth += 1;
                } else if ch == '}' {
                    depth -= 1;
                }
            }
            if depth <= 0 {
                in_binds = false;
            }
        }
    }

    let mut joined = out.join("\n");
    if !joined.ends_with('\n') {
        joined.push('\n');
    }
    if !joined.contains("blaze-motion.kdl") {
        joined.push_str("\n// Blaze Motion global hotkeys\ninclude optional=true \"blaze-motion.kdl\"\n");
    }
    joined
}

fn validate_and_write_niri_kdl(updated: &str) -> Result<(), (String, String)> {
    let user_path = user_niri_kdl_path();
    if let Some(parent) = user_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp_path = user_path.with_extension("kdl.sccheck");
    fs::write(&tmp_path, updated).map_err(|e| {
        (
            format!("Niri yapılandırması yazılamadı: {e}"),
            format!("Failed to write Niri config: {e}"),
        )
    })?;

    if Path::new("/usr/bin/niri").is_file() {
        if let Ok(out) = Command::new("/usr/bin/niri")
            .args(["validate", "-c"])
            .arg(&tmp_path)
            .stdin(Stdio::null())
            .output()
        {
            if !out.status.success() {
                let _ = fs::remove_file(&tmp_path);
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err((
                    format!("Niri kısayolu reddetti: {err}"),
                    format!("Niri rejected shortcut config: {err}"),
                ));
            }
        }
    }

    fs::rename(&tmp_path, &user_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        (
            format!("Niri yapılandırması kaydedilemedi: {e}"),
            format!("Failed to save Niri config: {e}"),
        )
    })?;

    reload_niri();
    Ok(())
}

fn reload_niri() {
    let _ = Command::new("niri")
        .args(["msg", "action", "load-config-file"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn ensure_niri_includes_blaze_motion() {
    let kdl = read_effective_niri_kdl();
    if !kdl.trim().is_empty() && !kdl.contains("blaze-motion.kdl") {
        let mut updated = kdl;
        if !updated.ends_with('\n') {
            updated.push('\n');
        }
        updated.push_str("\n// Blaze Motion global hotkeys\ninclude optional=true \"blaze-motion.kdl\"\n");
        let _ = validate_and_write_niri_kdl(&updated);
    }
}

fn write_blaze_motion_hotkey(action_id: &str, new_combo: &str) -> Result<(), (String, String)> {
    let cfg_path = blaze_motion_config_path();
    let mut doc: toml::Value = if let Ok(raw) = fs::read_to_string(&cfg_path) {
        toml::from_str(&raw).unwrap_or_else(|_| toml::Value::Table(Default::default()))
    } else {
        toml::Value::Table(Default::default())
    };

    let tbl = doc.as_table_mut().ok_or_else(|| {
        (
            "Blaze Motion yapılandırması geçersiz".to_string(),
            "Invalid Blaze Motion config".to_string(),
        )
    })?;

    let mut hotkeys = tbl
        .get("hotkeys")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_else(|| {
            vec![
                toml::toml! { action = "save-clip" combo = "F8" }.into(),
                toml::toml! { action = "save-long-clip" combo = "Shift+F8" }.into(),
                toml::toml! { action = "bookmark" combo = "F10" }.into(),
            ]
        });

    let mut found = false;
    for item in &mut hotkeys {
        if item.get("action").and_then(|v| v.as_str()) == Some(action_id) {
            if let Some(map) = item.as_table_mut() {
                map.insert("combo".to_string(), toml::Value::String(new_combo.to_string()));
                found = true;
            }
        }
    }
    if !found {
        let mut map = toml::map::Map::new();
        map.insert("action".to_string(), toml::Value::String(action_id.to_string()));
        map.insert("combo".to_string(), toml::Value::String(new_combo.to_string()));
        hotkeys.push(toml::Value::Table(map));
    }
    tbl.insert("hotkeys".to_string(), toml::Value::Array(hotkeys.clone()));

    if let Some(parent) = cfg_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let body = toml::to_string_pretty(&doc).map_err(|e| {
        (
            format!("TOML serileştirme hatası: {e}"),
            format!("TOML serialize error: {e}"),
        )
    })?;
    solar_common::persistence::atomic_write(&cfg_path, body.as_bytes()).map_err(|e| {
        (
            format!("Blaze Motion config yazılamadı: {e}"),
            format!("Failed to write Blaze Motion config: {e}"),
        )
    })?;

    // Write blaze-motion.kdl for both ~/.config/solarui and ~/.config/niri
    let bin = resolve_blazectl_cmd();
    let mut kdl_out = String::from(
        "// Generated by SolarUI Shortcuts Center & Blaze Motion.\nbinds {\n",
    );
    for item in &hotkeys {
        let act = item.get("action").and_then(|v| v.as_str()).unwrap_or("");
        let raw_cmb = item.get("combo").and_then(|v| v.as_str()).unwrap_or("");
        if raw_cmb.is_empty() {
            continue;
        }
        let cmb = normalize_niri_shortcut(raw_cmb).unwrap_or_else(|_| raw_cmb.to_string());
        let args = match act {
            "save-clip" => "\"save-clip\"",
            "save-long-clip" => "\"save-clip\" \"--long\"",
            "bookmark" => "\"bookmark\"",
            _ => continue,
        };
        kdl_out.push_str(&format!(
            "    {cmb} allow-inhibiting=false {{ spawn \"{bin}\" {args}; }}\n"
        ));
    }
    kdl_out.push_str("}\n");

    for path in [blaze_motion_solarui_kdl_path(), blaze_motion_niri_kdl_path()] {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = solar_common::persistence::atomic_write(&path, kdl_out.as_bytes());
    }
    ensure_niri_includes_blaze_motion();
    let _ = Command::new(bin)
        .arg("reload-config")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    reload_niri();
    Ok(())
}

/// Checks conflict across all catalog entries AND non-catalog binds in live `niri.kdl`.
pub fn find_conflict_for(spec: &ShortcutSpec, canonical: &str) -> Option<String> {
    for other in SHORTCUT_CATALOG {
        if other.id == spec.id {
            continue;
        }
        let cur = current_combo_for(other);
        if !cur.is_empty() && cur.eq_ignore_ascii_case(canonical) {
            return Some(other.title_en.to_string());
        }
    }
    let kdl = read_effective_niri_kdl();
    for bind in parse_niri_binds(&kdl) {
        if let ShortcutBackend::NiriAction { action_match, .. } = spec.backend {
            if bind.action.contains(action_match) {
                continue;
            }
        }
        let matches = bind
            .canonical_trigger
            .as_deref()
            .map(|c| c.eq_ignore_ascii_case(canonical))
            .unwrap_or_else(|| bind.raw_trigger.eq_ignore_ascii_case(canonical));
        if matches {
            return Some(bind.action);
        }
    }
    None
}

/// Validates and applies a new shortcut for a single catalog entry.
pub fn apply_shortcut(spec: &ShortcutSpec, raw_combo: &str) -> Result<String, (String, String)> {
    let canonical = normalize_combo_for_spec(spec, raw_combo)?;
    if canonical.is_empty() {
        return Err((
            "Kısayol boş bırakılamaz.".to_string(),
            "Shortcut cannot be empty.".to_string(),
        ));
    }
    if let Some(conflict_title) = find_conflict_for(spec, &canonical) {
        return Err((
            format!("Çakışma: '{canonical}' zaten '{conflict_title}' için atanmış."),
            format!("Conflict: '{canonical}' is already bound to '{conflict_title}'."),
        ));
    }

    match spec.backend {
        ShortcutBackend::NiriAction {
            action_match,
            action_rhs,
            allow_inhibiting_false,
        } => {
            let kdl = read_effective_niri_kdl();
            if kdl.trim().is_empty() {
                return Err((
                    "Etkin Niri yapılandırması bulunamadı.".to_string(),
                    "Active Niri configuration not found.".to_string(),
                ));
            }
            let updated = rewrite_niri_bind_in_kdl(
                &kdl,
                action_match,
                &canonical,
                action_rhs,
                allow_inhibiting_false,
            );
            validate_and_write_niri_kdl(&updated)?;
        }
        ShortcutBackend::BlazeMotion { action_id, .. } => {
            write_blaze_motion_hotkey(action_id, &canonical)?;
        }
    }
    Ok(canonical)
}

/// Applies either Standard or 65% Compact keyboard preset across Niri and Blaze Motion atomically.
pub fn apply_preset(preset: KeyboardPreset) -> Result<(), (String, String)> {
    let mut kdl = read_effective_niri_kdl();
    if kdl.trim().is_empty() {
        return Err((
            "Etkin Niri yapılandırması bulunamadı.".to_string(),
            "Active Niri configuration not found.".to_string(),
        ));
    }

    for spec in SHORTCUT_CATALOG {
        let target_combo = match preset {
            KeyboardPreset::Standard => spec.standard_combo,
            KeyboardPreset::Compact65 => spec.compact65_combo,
        };
        if let ShortcutBackend::NiriAction {
            action_match,
            action_rhs,
            allow_inhibiting_false,
        } = spec.backend
        {
            kdl = rewrite_niri_bind_in_kdl(
                &kdl,
                action_match,
                target_combo,
                action_rhs,
                allow_inhibiting_false,
            );
        }
    }
    // Validate and commit Niri KDL first so a Niri validation error never leaves Blaze Motion mutated.
    validate_and_write_niri_kdl(&kdl)?;

    for spec in SHORTCUT_CATALOG {
        let target_combo = match preset {
            KeyboardPreset::Standard => spec.standard_combo,
            KeyboardPreset::Compact65 => spec.compact65_combo,
        };
        if let ShortcutBackend::BlazeMotion { action_id, .. } = spec.backend {
            write_blaze_motion_hotkey(action_id, target_combo)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrite_niri_bind_updates_existing_and_adds_blaze_motion_include() {
        let sample = "binds {\n    Mod+Q allow-inhibiting=false { close-window; }\n    Mod+Return { spawn \"foot\"; }\n}\n";
        let out = rewrite_niri_bind_in_kdl(sample, "close-window", "Mod+BackSpace", "close-window;", true);
        assert!(out.contains("Mod+BackSpace allow-inhibiting=false { close-window; }"));
        assert!(!out.contains("Mod+Q allow-inhibiting=false"));
        assert!(out.contains("include optional=true \"blaze-motion.kdl\""));
    }

    #[test]
    fn compact65_preset_has_unique_combos_across_catalog() {
        let mut seen = std::collections::HashSet::new();
        for spec in SHORTCUT_CATALOG {
            let key = spec.compact65_combo.to_ascii_lowercase();
            assert!(
                seen.insert(key.clone()),
                "duplicate 65% preset combo {} for {}",
                spec.compact65_combo,
                spec.id
            );
        }
    }
}
