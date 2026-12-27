// ==============================================================================
// BlazeOS Appearance Synchronizer — Niri GPU Frosted Glass Blur & GTK Color Scheme
// - Manages a delimited Niri KDL block (`// BLAZE-APPEARANCE-BLUR-START ... END`)
//   in ~/.config/solarui/niri.kdl (plus ~/.config/niri/config.kdl & We10X snapshot)
// - Emits real GPU Kawase blur (`blur true; xray true`) for Frosted Glass themes
//   and explicit `blur false` override when solid themes / Legacy / blur-off apply
// - Preserves We10X 0px window corners and never overwrites user custom rules
// - Synchronizes GTK4 settings.ini (`gtk-application-prefer-dark-theme`) and
//   GSettings `color-scheme` (`prefer-dark` / `prefer-light`) non-destructively
// - Provides a zero-leak 600ms mtime GTK4 ThemeWatcher for live cross-app reload
// ==============================================================================

use gtk4::glib;
use solar_common::{
    generate_system_gtk3_css, generate_system_gtk4_libadwaita_css,
    resolve_system_icon_theme_name, resolve_theme_tokens, upsert_managed_css_block,
    BlazeAppearanceConfig, PerformanceProfile, ShellEngine, SolarConfig,
};
use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

pub const BLUR_BLOCK_START: &str = "// BLAZE-APPEARANCE-BLUR-START";
pub const BLUR_BLOCK_END: &str = "// BLAZE-APPEARANCE-BLUR-END";

pub const BLAZE_APPS_APP_ID_REGEX: &str =
    r#"^(solar-omnibar|solar-settings|solar-welcome|solar-snap|solar-installer-gui|solar-shell|tr\.com\.blazeos\.Akrep)$"#;

pub const TERMINAL_BLUR_APP_ID_REGEX: &str =
    r#"^(kitty|Alacritty|org\.Alacritty|foot)$"#;

pub const EXCLUDED_BLUR_APP_ID_REGEX: &str =
    r#"^(solar-gamezone|solar-clock|steam|com\.valvesoftware\.Steam|steam_app_.*|gamescope|cs2|dota2|hl2_linux|lutris|net\.lutris\.Lutris|com\.heroicgameslauncher\.hgl|firefox|org\.mozilla\.firefox|google-chrome|com\.google\.Chrome|chromium|chromium-browser|org\.chromium\.Chromium|brave-browser|com\.brave\.Browser|org\.blazeos\.gamezone\.browser|blaze-gamezone-browser|org\.gnome\.Loupe|org\.gnome\.Showtime|org\.gnome\.Snapshot|org\.gnome\.Totem|mpv|io\.mpv\.Mpv|vlc|org\.videolan\.VLC|io\.github\.celluloid_player\.Celluloid|obs|com\.obsproject\.Studio)$"#;

const FLATPAK_GTK_FILESYSTEMS: [&str; 4] = [
    "xdg-config/gtk-4.0:ro",
    "xdg-config/gtk-3.0:ro",
    "xdg-data/icons:ro",
    "xdg-data/themes:ro",
];

fn has_external_top_level_blur_block(kdl_without_managed: &str) -> bool {
    let mut depth: i32 = 0;
    for line in kdl_without_managed.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if depth == 0 && (trimmed == "blur {" || trimmed.starts_with("blur {")) {
            return true;
        }
        for ch in trimmed.chars() {
            if ch == '{' {
                depth += 1;
            } else if ch == '}' {
                depth = depth.saturating_sub(1);
            }
        }
    }
    false
}

/// Strips any existing managed `// BLAZE-APPEARANCE-BLUR-START ... END` section.
pub fn strip_managed_blur_block(raw_kdl: &str) -> String {
    let mut out = Vec::new();
    let mut skipping = false;
    for line in raw_kdl.lines() {
        let trimmed = line.trim();
        if trimmed == BLUR_BLOCK_START {
            skipping = true;
            continue;
        }
        if trimmed == BLUR_BLOCK_END {
            skipping = false;
            continue;
        }
        if !skipping {
            out.push(line);
        }
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    if out.is_empty() {
        String::new()
    } else {
        format!("{}\n", out.join("\n"))
    }
}

/// Renders and injects the managed Niri GPU Frosted Glass blur block for `cfg`:
/// - Rule 1: BlazeOS first-party apps (`BLAZE_APPS_APP_ID_REGEX`, 0px corners under We10X)
/// - Rule 2: Desktop system & Flatpak GTK/Libadwaita apps (blurred when Frosted + `sync_system_gtk` + !We10X)
/// - Rule 3: Terminal carve-out (`kitty`, `Alacritty`, `foot`) preserving translucent terminal blur on
///   non-Legacy profiles when `glass_blur_enabled == true`
/// - Rule 4 (ALWAYS LAST): Mandatory `blur false` exclusion shield for games, browsers, and media viewers
pub fn apply_managed_blur_block(raw_kdl: &str, cfg: &SolarConfig) -> String {
    let base = strip_managed_blur_block(raw_kdl);
    let app = cfg.effective_appearance();
    let tokens = resolve_theme_tokens(&app);
    let is_we10x = cfg.shell.engine == ShellEngine::We10x;
    let is_legacy = cfg.performance.profile == PerformanceProfile::Legacy;
    let corner_radius = if is_we10x { 0 } else { tokens.radius_window };
    let terminal_blur_active = !is_legacy && app.glass_blur_enabled;
    let system_apps_blur_active = tokens.blur_active && app.sync_system_gtk && !is_we10x;

    let mut block = String::new();
    block.push_str(BLUR_BLOCK_START);
    block.push('\n');

    if (tokens.blur_active || terminal_blur_active) && !has_external_top_level_blur_block(&base) {
        let offset = match tokens.blur_passes {
            1 => 2.0,
            2 => 2.5,
            3 => 3.0,
            4 => 3.6,
            _ => 4.2,
        };
        let sat = if tokens.is_light { 1.12 } else { 1.18 };
        block.push_str(&format!(
            "blur {{\n    passes {}\n    offset {:.1}\n    noise 0.02\n    saturation {:.2}\n}}\n",
            tokens.blur_passes, offset, sat
        ));
    }

    // Rule 1: First-party BlazeOS applications
    if tokens.blur_active {
        block.push_str(&format!(
            "window-rule {{\n    match app-id=r#\"{}\"#\n    geometry-corner-radius {}\n    clip-to-geometry true\n    draw-border-with-background false\n    background-effect {{\n        blur true\n        xray true\n    }}\n}}\n",
            BLAZE_APPS_APP_ID_REGEX, corner_radius
        ));
    } else {
        block.push_str(&format!(
            "window-rule {{\n    match app-id=r#\"{}\"#\n    geometry-corner-radius {}\n    clip-to-geometry true\n    background-effect {{\n        blur false\n    }}\n}}\n",
            BLAZE_APPS_APP_ID_REGEX, corner_radius
        ));
    }

    // Rule 2: Desktop system & Flatpak GTK/Libadwaita applications
    if system_apps_blur_active {
        let sys_radius = corner_radius.clamp(12, 18);
        block.push_str(&format!(
            "window-rule {{\n    exclude app-id=r#\"{}\"#\n    exclude app-id=r#\"{}\"#\n    geometry-corner-radius {}\n    clip-to-geometry true\n    draw-border-with-background false\n    background-effect {{\n        blur true\n        xray true\n    }}\n}}\n",
            BLAZE_APPS_APP_ID_REGEX, EXCLUDED_BLUR_APP_ID_REGEX, sys_radius
        ));
    } else {
        block.push_str(&format!(
            "window-rule {{\n    exclude app-id=r#\"{}\"#\n    background-effect {{\n        blur false\n    }}\n}}\n",
            BLAZE_APPS_APP_ID_REGEX
        ));
    }

    // Rule 3: Terminal carve-out (preserves kitty/Alacritty/foot translucent blur on non-Legacy solid themes)
    if terminal_blur_active {
        block.push_str(&format!(
            "window-rule {{\n    match app-id=r#\"{}\"#\n    background-effect {{\n        blur true\n        xray true\n    }}\n}}\n",
            TERMINAL_BLUR_APP_ID_REGEX
        ));
    } else {
        block.push_str(&format!(
            "window-rule {{\n    match app-id=r#\"{}\"#\n    background-effect {{\n        blur false\n    }}\n}}\n",
            TERMINAL_BLUR_APP_ID_REGEX
        ));
    }

    // Rule 4 (ALWAYS LAST window-rule): Mandatory explicit exclusion shield for games, browsers & media viewers
    block.push_str(&format!(
        "window-rule {{\n    match app-id=r#\"{}\"#\n    background-effect {{\n        blur false\n    }}\n}}\n",
        EXCLUDED_BLUR_APP_ID_REGEX
    ));

    // Unified Wallpaper Backdrop Layer Rule: keeps Noctalia, Caelestia, end4-pC, SolarUI Native
    // background surfaces and SolarWallpaper live video together in Niri's Backdrop so
    // both xray-true blurred windows and the empty desktop stay 100% synchronized.
    block.push_str(
        "layer-rule {\n    match namespace=\"^(noctalia-(desktop-widget|wallpaper).*|quickshell:wallpaper|caelestia-background|solar-wallpaper-bg|solarui-bg)$\"\n    place-within-backdrop true\n}\n",
    );
    if tokens.blur_active {
        block.push_str(
            "layer-rule {\n    match namespace=\"^(solarui-bar|solarui-shell)$\"\n    background-effect {\n        blur true\n        xray true\n    }\n}\n",
        );
    } else {
        block.push_str(
            "layer-rule {\n    match namespace=\"^(solarui-bar|solarui-shell)$\"\n    background-effect {\n        blur false\n    }\n}\n",
        );
    }

    block.push_str(BLUR_BLOCK_END);
    block.push('\n');

    if base.is_empty() {
        block
    } else {
        format!("{}\n{}", base, block)
    }
}

/// Non-destructively updates `[Settings]` keys inside a GTK `settings.ini` string while
/// preserving `gtk-cursor-theme-name=Moga-Cursor`, `gtk-cursor-theme-size=32`, and all
/// custom user keys. When `conditional_font` is `Some(font)`, updates `gtk-font-name` only
/// if currently unset or still a stock default (`Cantarell`, `Adwaita Sans`, `Inter 10`).
pub fn upsert_gtk_settings_ini(
    raw_ini: &str,
    updates: &[(&str, &str)],
    conditional_font: Option<&str>,
) -> String {
    let mut lines: Vec<String> = raw_ini.lines().map(|l| l.to_string()).collect();

    if lines.is_empty() {
        let mut out = String::from("[Settings]\n");
        for (k, v) in updates {
            out.push_str(&format!("{}={}\n", k, v));
        }
        if let Some(font) = conditional_font {
            out.push_str(&format!("gtk-font-name={}\n", font));
        }
        return out;
    }

    let mut applied: Vec<bool> = vec![false; updates.len()];
    let mut font_seen = false;
    let mut in_settings = false;
    let mut found_settings = false;
    let mut insert_idx = lines.len();

    for (idx, line) in lines.iter_mut().enumerate() {
        let trimmed = line.trim().to_string();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_settings {
                insert_idx = idx;
            }
            in_settings = trimmed.eq_ignore_ascii_case("[Settings]");
            if in_settings {
                found_settings = true;
                insert_idx = idx + 1;
            }
            continue;
        }
        if in_settings {
            if let Some((k, v)) = trimmed.split_once('=') {
                let key = k.trim();
                let val = v.trim();
                for (u_idx, (uk, uv)) in updates.iter().enumerate() {
                    if key.eq_ignore_ascii_case(uk) {
                        *line = format!("{}={}", uk, uv);
                        applied[u_idx] = true;
                    }
                }
                if key.eq_ignore_ascii_case("gtk-font-name") {
                    font_seen = true;
                    if let Some(font) = conditional_font {
                        let lower = val.to_ascii_lowercase();
                        let is_stock = val.is_empty()
                            || lower.starts_with("cantarell")
                            || lower.starts_with("adwaita sans")
                            || lower == "inter 10";
                        if is_stock {
                            *line = format!("gtk-font-name={}", font);
                        }
                    }
                }
            }
            insert_idx = idx + 1;
        }
    }

    let mut pending: Vec<String> = Vec::new();
    for (u_idx, (uk, uv)) in updates.iter().enumerate() {
        if !applied[u_idx] {
            pending.push(format!("{}={}", uk, uv));
        }
    }
    if let Some(font) = conditional_font {
        if !font_seen {
            pending.push(format!("gtk-font-name={}", font));
        }
    }

    if !found_settings {
        if !pending.is_empty() {
            lines.push(String::new());
            lines.push("[Settings]".to_string());
            lines.extend(pending);
        }
    } else if !pending.is_empty() {
        for (offset, item) in pending.into_iter().enumerate() {
            lines.insert(insert_idx + offset, item);
        }
    }

    let mut out = lines.join("\n");
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Updates `gtk-application-prefer-dark-theme` inside a GTK4 `settings.ini` string
/// while preserving all existing keys (such as `gtk-cursor-theme-name=Moga-Cursor`).
pub fn upsert_gtk4_settings_ini_dark_flag(raw_ini: &str, prefer_dark: bool) -> String {
    let val = if prefer_dark { "1" } else { "0" };
    upsert_gtk_settings_ini(raw_ini, &[("gtk-application-prefer-dark-theme", val)], None)
}

/// Non-destructively merges BlazeOS's read-only GTK/icon/theme filesystem grants into
/// `~/.local/share/flatpak/overrides/global`, preserving all existing Flatseal sections
/// and user filesystem entries without duplication.
pub fn upsert_flatpak_global_overrides(raw_ini: &str) -> String {
    let mut lines: Vec<String> = raw_ini.lines().map(|l| l.to_string()).collect();
    if lines.is_empty() {
        return format!(
            "[Context]\nfilesystems={};\n",
            FLATPAK_GTK_FILESYSTEMS.join(";")
        );
    }

    let mut in_context = false;
    let mut found_context = false;
    let mut replaced_fs = false;
    let mut context_end_idx = lines.len();

    for (idx, line) in lines.iter_mut().enumerate() {
        let trimmed = line.trim().to_string();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_context {
                context_end_idx = idx;
            }
            in_context = trimmed == "[Context]";
            if in_context {
                found_context = true;
                context_end_idx = idx + 1;
            }
            continue;
        }
        if in_context {
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim() == "filesystems" {
                    let mut entries: Vec<String> = v
                        .split(';')
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string())
                        .collect();
                    for req in FLATPAK_GTK_FILESYSTEMS {
                        if !entries.iter().any(|e| e == req) {
                            entries.push(req.to_string());
                        }
                    }
                    *line = format!("filesystems={};", entries.join(";"));
                    replaced_fs = true;
                }
            }
            context_end_idx = idx + 1;
        }
    }

    if !found_context {
        if !lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push("[Context]".to_string());
        lines.push(format!("filesystems={};", FLATPAK_GTK_FILESYSTEMS.join(";")));
    } else if !replaced_fs {
        lines.insert(
            context_end_idx,
            format!("filesystems={};", FLATPAK_GTK_FILESYSTEMS.join(";")),
        );
    }

    let mut out = lines.join("\n");
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn is_icon_theme_installed_in_home(home: &Path, theme_name: &str) -> bool {
    let clean = theme_name.trim().trim_matches('\'').trim_matches('"');
    if clean.is_empty() {
        return false;
    }
    [
        PathBuf::from("/usr/share/icons"),
        PathBuf::from("/usr/local/share/icons"),
        home.join(".local/share/icons"),
        home.join(".icons"),
    ]
    .into_iter()
    .any(|base| base.join(clean).join("index.theme").is_file())
}

fn resolve_gtk3_theme_name(home: &Path, prefer_dark: bool) -> &'static str {
    let preferred = if prefer_dark {
        "adw-gtk3-dark"
    } else {
        "adw-gtk3"
    };
    let installed = [
        PathBuf::from("/usr/share/themes"),
        PathBuf::from("/usr/local/share/themes"),
        home.join(".local/share/themes"),
        home.join(".themes"),
    ]
    .into_iter()
    .any(|base| base.join(preferred).is_dir());

    if installed {
        preferred
    } else if prefer_dark {
        "Adwaita-dark"
    } else {
        "Adwaita"
    }
}

fn upsert_kde_ini_section_key(raw: &str, target_section: &str, updates: &[(&str, &str)]) -> String {
    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
    let mut current_sec = String::new();
    let mut current_lines: Vec<String> = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            sections.push((current_sec, current_lines));
            current_sec = trimmed[1..trimmed.len() - 1].trim().to_string();
            current_lines = Vec::new();
        } else {
            current_lines.push(line.to_string());
        }
    }
    sections.push((current_sec, current_lines));

    let mut found = false;
    for (sec, lines) in &mut sections {
        if sec == target_section {
            found = true;
            for (k, v) in updates {
                let prefix = format!("{k}=");
                if let Some(pos) = lines.iter().position(|l| l.trim_start().starts_with(&prefix)) {
                    lines[pos] = format!("{k}={v}");
                } else {
                    lines.push(format!("{k}={v}"));
                }
            }
        }
    }
    if !found {
        let mut lines = Vec::new();
        for (k, v) in updates {
            lines.push(format!("{k}={v}"));
        }
        sections.push((target_section.to_string(), lines));
    }

    let mut out = String::new();
    for (sec, lines) in sections {
        if sec.is_empty() {
            for l in lines {
                if !l.trim().is_empty() {
                    out.push_str(&l);
                    out.push('\n');
                }
            }
        } else {
            if !out.is_empty() && !out.ends_with("\n\n") {
                out.push('\n');
            }
            out.push('[');
            out.push_str(&sec);
            out.push_str("]\n");
            for l in lines {
                if !l.trim().is_empty() {
                    out.push_str(&l);
                    out.push('\n');
                }
            }
        }
    }
    out
}

pub fn upsert_kdeglobals_icon_theme(home: &Path, icon_theme: &str) {
    let path = home.join(".config/kdeglobals");
    if let Some(p) = path.parent() {
        let _ = fs::create_dir_all(p);
    }
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let updated = upsert_kde_ini_section_key(&existing, "Icons", &[("Theme", icon_theme)]);
    let _ = solar_common::persistence::atomic_write(&path, updated.as_bytes());
}

pub fn upsert_kcminputrc_cursor(home: &Path, cursor_theme: &str, cursor_size: u16) {
    let path = home.join(".config/kcminputrc");
    if let Some(p) = path.parent() {
        let _ = fs::create_dir_all(p);
    }
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let size_str = cursor_size.clamp(16, 64).to_string();
    let updated = upsert_kde_ini_section_key(
        &existing,
        "Mouse",
        &[("cursorTheme", cursor_theme), ("cursorSize", &size_str)],
    );
    let _ = solar_common::persistence::atomic_write(&path, updated.as_bytes());
}

fn write_default_cursor_index_theme(home: &Path, cursor_theme: &str) {
    let path = home.join(".icons/default/index.theme");
    if let Some(p) = path.parent() {
        let _ = fs::create_dir_all(p);
    }
    let content = format!("[Icon Theme]\nName=Default\nInherits={cursor_theme}\n");
    let _ = solar_common::persistence::atomic_write(&path, content.as_bytes());
}

fn write_theme_lock_file(home: &Path, locked: bool) {
    let path = home.join(".config/solarui/theme-lock");
    if let Some(p) = path.parent() {
        let _ = fs::create_dir_all(p);
    }
    let body = if locked { "1\n" } else { "0\n" };
    let _ = solar_common::persistence::atomic_write(&path, body.as_bytes());
}

fn update_kdl_brace_delta(line: &str) -> i32 {
    let mut delta: i32 = 0;
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if !in_quotes && ch == '/' && chars.peek() == Some(&'/') {
            break;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if !in_quotes {
            if ch == '{' {
                delta += 1;
            } else if ch == '}' {
                delta -= 1;
            }
        }
    }
    delta
}

fn format_cursor_block(existing: Option<&[String]>, theme: &str, size: u16) -> Vec<String> {
    let clean_theme: String = theme.chars().filter(|c| *c != '"' && *c != '\n' && *c != '\r').collect();
    let mut result = vec!["cursor {".to_string()];
    let mut wrote_theme = false;
    let mut wrote_size = false;
    if let Some(lines) = existing {
        for line in lines.iter().skip(1) {
            let trimmed = line.trim();
            if trimmed == "}" {
                continue;
            }
            if trimmed.starts_with("xcursor-theme") {
                result.push(format!("    xcursor-theme \"{clean_theme}\""));
                wrote_theme = true;
            } else if trimmed.starts_with("xcursor-size") {
                result.push(format!("    xcursor-size {size}"));
                wrote_size = true;
            } else if !trimmed.is_empty() {
                result.push(line.to_string());
            }
        }
    }
    if !wrote_theme {
        result.push(format!("    xcursor-theme \"{clean_theme}\""));
    }
    if !wrote_size {
        result.push(format!("    xcursor-size {size}"));
    }
    result.push("}".to_string());
    result
}

fn format_animations_block(existing: Option<&[String]>, animation_speed: f32) -> Vec<String> {
    let mut children: Vec<String> = Vec::new();
    if let Some(lines) = existing {
        let mut inner_depth: i32 = 1;
        for line in lines.iter().skip(1) {
            let trimmed = line.trim();
            let delta = if trimmed.starts_with("//") {
                0
            } else {
                update_kdl_brace_delta(line)
            };
            if inner_depth == 1 && trimmed == "}" {
                break;
            }
            if inner_depth == 1 && (trimmed == "off" || trimmed.starts_with("off ") || trimmed.starts_with("slowdown ")) {
                inner_depth = (inner_depth + delta).max(1);
                continue;
            }
            children.push(line.to_string());
            inner_depth = (inner_depth + delta).max(1);
        }
    }
    let mut result = vec!["animations {".to_string()];
    if animation_speed <= 0.01 {
        result.push("    off".to_string());
    } else {
        let slowdown = (1.0_f64 / (animation_speed as f64)).clamp(0.25, 4.0);
        result.push(format!("    slowdown {slowdown:.2}"));
    }
    result.extend(children);
    result.push("}".to_string());
    result
}

fn transform_top_level_kdl_block<F>(kdl: &str, block_name: &str, mut transform: F) -> String
where
    F: FnMut(Option<&[String]>) -> Vec<String>,
{
    let mut out: Vec<String> = Vec::new();
    let mut depth: i32 = 0;
    let mut capturing = false;
    let mut captured: Vec<String> = Vec::new();
    let mut replaced = false;
    let prefix_space = format!("{block_name} ");
    let prefix_brace = format!("{block_name}{{");

    for line in kdl.lines() {
        let trimmed = line.trim();
        let delta = if trimmed.starts_with("//") {
            0
        } else {
            update_kdl_brace_delta(line)
        };

        if !capturing
            && depth == 0
            && !replaced
            && !trimmed.starts_with("//")
            && (trimmed.starts_with(&prefix_space) || trimmed.starts_with(&prefix_brace))
            && trimmed.contains('{')
        {
            capturing = true;
            captured.push(line.to_string());
            depth += delta;
            if depth <= 0 {
                depth = 0;
                capturing = false;
                replaced = true;
                out.extend(transform(Some(&captured)));
                captured.clear();
            }
            continue;
        }

        if capturing {
            captured.push(line.to_string());
            depth += delta;
            if depth <= 0 {
                depth = 0;
                capturing = false;
                replaced = true;
                out.extend(transform(Some(&captured)));
                captured.clear();
            }
            continue;
        }

        depth = (depth + delta).max(0);
        out.push(line.to_string());
    }

    if capturing {
        // Unclosed block fallback: preserve what was read
        out.extend(captured);
    } else if !replaced {
        if !out.is_empty() && !out.last().is_some_and(|l| l.trim().is_empty()) {
            out.push(String::new());
        }
        out.extend(transform(None));
    }

    if out.is_empty() {
        String::new()
    } else {
        format!("{}\n", out.join("\n"))
    }
}

/// Updates top-level `cursor { ... }` and `animations { ... }` blocks in-place so Niri
/// never sees duplicate top-level `cursor` or `animations` nodes.
pub fn apply_managed_cursor_and_anim_niri_kdl(
    kdl: &str,
    cursor_theme: &str,
    cursor_size: u16,
    animation_speed: f32,
) -> String {
    let clamped_size = cursor_size.clamp(16, 64);
    let step1 = transform_top_level_kdl_block(kdl, "cursor", |existing| {
        format_cursor_block(existing, cursor_theme, clamped_size)
    });
    transform_top_level_kdl_block(&step1, "animations", |existing| {
        format_animations_block(existing, animation_speed)
    })
}

fn effective_cursor_theme_and_size(cfg: &SolarConfig) -> (String, u16) {
    let app = cfg.effective_appearance();
    let size = if app.cursor_size > 0 {
        app.cursor_size.clamp(16, 64)
    } else {
        32
    };
    let theme = if !app.cursor_theme.trim().is_empty()
        && !app.cursor_theme.trim().eq_ignore_ascii_case("auto")
    {
        app.cursor_theme.trim().to_string()
    } else {
        "Moga-Cursor".to_string()
    };
    (theme, size)
}

fn sync_gtk_files_in_home(home: &Path, cfg: &SolarConfig) -> (String, &'static str) {
    let app = cfg.effective_appearance();
    let tokens = resolve_theme_tokens(&app);
    let prefer_dark = !tokens.is_light;
    let dark_flag = if prefer_dark { "1" } else { "0" };
    let icon_theme =
        resolve_system_icon_theme_name(&app, |name| is_icon_theme_installed_in_home(home, name));
    let gtk3_theme = resolve_gtk3_theme_name(home, prefer_dark);
    let (cursor_theme, cursor_size) = effective_cursor_theme_and_size(cfg);
    let cursor_size_str = cursor_size.to_string();

    let gtk4_block = app
        .sync_system_gtk
        .then(|| generate_system_gtk4_libadwaita_css(&app));
    let gtk3_block = app.sync_system_gtk.then(|| generate_system_gtk3_css(&app));

    // Under We10X: NEVER touch live We10X gtk-{3,4}.0/{settings.ini,gtk.css}; update PreWe10xSnapshot instead.
    if cfg.shell.engine == ShellEngine::We10x {
        let snap_file = home.join(".local/state/solarui/pre-we10x-snapshot.json");
        if snap_file.is_file() {
            if let Ok(bytes) = fs::read(&snap_file) {
                if let Ok(mut snap) =
                    serde_json::from_slice::<crate::we10x_profile::PreWe10xSnapshot>(&bytes)
                {
                    let scheme = if tokens.is_light {
                        "'prefer-light'"
                    } else {
                        "'prefer-dark'"
                    };
                    snap.color_scheme = Some(scheme.to_string());
                    snap.gtk_icon_theme = Some(format!("'{}'", icon_theme));
                    if app.sync_system_gtk {
                        snap.gtk_theme = Some(format!("'{}'", gtk3_theme));
                    }
                    let existing_css4 = snap.gtk4_css.as_deref().unwrap_or("");
                    let next_css4 = upsert_managed_css_block(existing_css4, gtk4_block.as_deref());
                    snap.gtk4_css = (!next_css4.trim().is_empty()).then_some(next_css4);

                    let existing_css3 = snap.gtk3_css.as_deref().unwrap_or("");
                    let next_css3 = upsert_managed_css_block(existing_css3, gtk3_block.as_deref());
                    snap.gtk3_css = (!next_css3.trim().is_empty()).then_some(next_css3);

                    let base_ini4 = snap.gtk4_settings_ini.as_deref().unwrap_or("");
                    let mut updates4: Vec<(&str, &str)> = vec![
                        ("gtk-application-prefer-dark-theme", dark_flag),
                        ("gtk-icon-theme-name", icon_theme.as_str()),
                    ];
                    let cond_font = app.sync_system_gtk.then_some("DM Sans 10");
                    snap.gtk4_settings_ini =
                        Some(upsert_gtk_settings_ini(base_ini4, &updates4, cond_font));

                    let base_ini3 = snap.gtk3_settings_ini.as_deref().unwrap_or("");
                    if app.sync_system_gtk {
                        updates4.push(("gtk-theme-name", gtk3_theme));
                    }
                    snap.gtk3_settings_ini =
                        Some(upsert_gtk_settings_ini(base_ini3, &updates4, cond_font));

                    if let Ok(out_bytes) = serde_json::to_vec_pretty(&snap) {
                        let _ = solar_common::persistence::atomic_write(&snap_file, &out_bytes);
                    }
                }
            }
        }
        return (icon_theme, gtk3_theme);
    }

    // Standard shells (Noctalia / Caelestia / end4-pC): update live GTK4 & GTK3 settings + managed CSS
    let gtk4_dir = home.join(".config/gtk-4.0");
    let gtk3_dir = home.join(".config/gtk-3.0");
    let _ = fs::create_dir_all(&gtk4_dir);
    let _ = fs::create_dir_all(&gtk3_dir);

    let cond_font = app.sync_system_gtk.then_some("DM Sans 10");
    let has_custom_icon = !app.icon_theme_override.trim().is_empty()
        && !app.icon_theme_override.trim().eq_ignore_ascii_case("auto");

    let mut updates4: Vec<(&str, &str)> = vec![
        ("gtk-application-prefer-dark-theme", dark_flag),
        ("gtk-cursor-theme-name", cursor_theme.as_str()),
        ("gtk-cursor-theme-size", cursor_size_str.as_str()),
    ];
    if app.sync_system_gtk || has_custom_icon {
        updates4.push(("gtk-icon-theme-name", icon_theme.as_str()));
    }
    let ini4_path = gtk4_dir.join("settings.ini");
    let existing_ini4 = fs::read_to_string(&ini4_path).unwrap_or_default();
    let updated_ini4 = upsert_gtk_settings_ini(&existing_ini4, &updates4, cond_font);
    let _ = solar_common::persistence::atomic_write(&ini4_path, updated_ini4.as_bytes());

    let mut updates3 = updates4;
    if app.sync_system_gtk {
        updates3.push(("gtk-theme-name", gtk3_theme));
    }
    let ini3_path = gtk3_dir.join("settings.ini");
    let existing_ini3 = fs::read_to_string(&ini3_path).unwrap_or_default();
    let updated_ini3 = upsert_gtk_settings_ini(&existing_ini3, &updates3, cond_font);
    let _ = solar_common::persistence::atomic_write(&ini3_path, updated_ini3.as_bytes());

    let css4_path = gtk4_dir.join("gtk.css");
    let existing_css4 = fs::read_to_string(&css4_path).unwrap_or_default();
    let updated_css4 = upsert_managed_css_block(&existing_css4, gtk4_block.as_deref());
    let _ = solar_common::persistence::atomic_write(&css4_path, updated_css4.as_bytes());

    let css3_path = gtk3_dir.join("gtk.css");
    let existing_css3 = fs::read_to_string(&css3_path).unwrap_or_default();
    let updated_css3 = upsert_managed_css_block(&existing_css3, gtk3_block.as_deref());
    let _ = solar_common::persistence::atomic_write(&css3_path, updated_css3.as_bytes());

    // Flatpak global bridge: non-destructively grant read-only access when sync_system_gtk is enabled
    if app.sync_system_gtk {
        let fp_path = home.join(".local/share/flatpak/overrides/global");
        if let Some(parent) = fp_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let existing_fp = fs::read_to_string(&fp_path).unwrap_or_default();
        let updated_fp = upsert_flatpak_global_overrides(&existing_fp);
        let _ = solar_common::persistence::atomic_write(&fp_path, updated_fp.as_bytes());
    }

    (icon_theme, gtk3_theme)
}

fn sync_niri_kdl_in_home(home: &Path, cfg: &SolarConfig) {
    let solar_kdl = home.join(".config/solarui/niri.kdl");
    let niri_kdl = home.join(".config/niri/config.kdl");
    let (cursor_theme, cursor_size) = effective_cursor_theme_and_size(cfg);
    let anim_speed = cfg.effective_appearance().animation_speed;

    let transform_kdl = |raw: &str, cfg_ref: &SolarConfig| -> String {
        let with_blur = apply_managed_blur_block(raw, cfg_ref);
        apply_managed_cursor_and_anim_niri_kdl(&with_blur, &cursor_theme, cursor_size, anim_speed)
    };

    if let Ok(content) = fs::read_to_string(&solar_kdl) {
        let updated = transform_kdl(&content, cfg);
        let _ = solar_common::persistence::atomic_write(&solar_kdl, updated.as_bytes());
        let is_symlink = fs::symlink_metadata(&niri_kdl)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        if !is_symlink && niri_kdl.exists() {
            let _ = solar_common::persistence::atomic_write(&niri_kdl, updated.as_bytes());
        }
    } else if let Ok(content) = fs::read_to_string(&niri_kdl) {
        let updated = transform_kdl(&content, cfg);
        let _ = solar_common::persistence::atomic_write(&niri_kdl, updated.as_bytes());
    }

    // Keep We10X pre-snapshot synchronized so leaving We10X preserves the user's blur/cursor/anim choice
    let snap_file = home.join(".local/state/solarui/pre-we10x-snapshot.json");
    if snap_file.is_file() {
        if let Ok(bytes) = fs::read(&snap_file) {
            if let Ok(mut snap) =
                serde_json::from_slice::<crate::we10x_profile::PreWe10xSnapshot>(&bytes)
            {
                if !snap.niri_kdl.trim().is_empty() {
                    let mut non_we10x_cfg = cfg.clone();
                    non_we10x_cfg.shell.engine = ShellEngine::Noctalia;
                    snap.niri_kdl = transform_kdl(&snap.niri_kdl, &non_we10x_cfg);
                    if let Ok(out_bytes) = serde_json::to_vec_pretty(&snap) {
                        let _ = solar_common::persistence::atomic_write(&snap_file, &out_bytes);
                    }
                }
            }
        }
    }
}

/// Core testable synchronizer operating on an arbitrary `home` directory.
/// When `run_external_cmds` is true, also updates `gsettings`, `niri`, and KDE signals
/// (color-scheme/gtk-theme/icon gsettings are skipped under We10X to preserve We10X's defaults).
pub fn sync_system_appearance_in_home(home: &Path, cfg: &SolarConfig, run_external_cmds: bool) {
    let app = cfg.effective_appearance();
    let tokens = resolve_theme_tokens(&app);
    let (cursor_theme, cursor_size) = effective_cursor_theme_and_size(cfg);

    sync_niri_kdl_in_home(home, cfg);
    let (icon_theme, gtk3_theme) = sync_gtk_files_in_home(home, cfg);
    upsert_kdeglobals_icon_theme(home, &icon_theme);
    upsert_kcminputrc_cursor(home, &cursor_theme, cursor_size);
    write_default_cursor_index_theme(home, &cursor_theme);
    write_theme_lock_file(home, app.theme_lock_external_shells);
    crate::noctalia_config::sanitize_noctalia_settings_in_home(home);

    if !run_external_cmds {
        return;
    }

    let _ = Command::new("niri")
        .args(["msg", "action", "load-config-file"])
        .status();

    if cfg.shell.engine == ShellEngine::We10x {
        return;
    }

    let scheme = if tokens.is_light {
        "prefer-light"
    } else {
        "prefer-dark"
    };
    let _ = Command::new("gsettings")
        .args(["set", "org.gnome.desktop.interface", "color-scheme", scheme])
        .status();

    let has_custom_icon = !app.icon_theme_override.trim().is_empty()
        && !app.icon_theme_override.trim().eq_ignore_ascii_case("auto");
    if app.sync_system_gtk || has_custom_icon {
        let _ = Command::new("gsettings")
            .args([
                "set",
                "org.gnome.desktop.interface",
                "icon-theme",
                &icon_theme,
            ])
            .status();
    }
    let _ = Command::new("gsettings")
        .args([
            "set",
            "org.gnome.desktop.interface",
            "cursor-theme",
            &cursor_theme,
        ])
        .status();
    let _ = Command::new("gsettings")
        .args([
            "set",
            "org.gnome.desktop.interface",
            "cursor-size",
            &cursor_size.to_string(),
        ])
        .status();
    if app.sync_system_gtk {
        let _ = Command::new("gsettings")
            .args([
                "set",
                "org.gnome.desktop.interface",
                "gtk-theme",
                gtk3_theme,
            ])
            .status();
    }
    let _ = Command::new("dbus-send")
        .args([
            "--session",
            "--type=signal",
            "/KGlobalSettings",
            "org.kde.KGlobalSettings.notifyChange",
            "int32:4",
            "int32:0",
        ])
        .status();
}

/// Reloads or restarts the active desktop shell asynchronously after icon/cursor/theme-lock
/// changes so Quickshell's process-level `QS_ICON_THEME` / `XCURSOR_THEME` updates immediately.
pub fn reload_active_quickshell_for_icon_change(cfg: &SolarConfig) {
    let engine = cfg.shell.engine;
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        rt.block_on(async move {
            use crate::providers::{
                CaelestiaProvider, End4PcProvider, IiP3drovfxProvider, NoctaliaProvider,
                ShellProvider, SolarNativeProvider, We10xProvider,
            };
            match engine {
                ShellEngine::Noctalia => {
                    let p = NoctaliaProvider::new();
                    let _ = p.stop().await;
                    let _ = p.start().await;
                }
                ShellEngine::Caelestia => {
                    let p = CaelestiaProvider::for_full();
                    let _ = p.stop().await;
                    let _ = p.start().await;
                }
                ShellEngine::End4Pc => {
                    let p = End4PcProvider::new();
                    let _ = p.stop().await;
                    let _ = p.start().await;
                }
                ShellEngine::IiP3drovfx => {
                    let p = IiP3drovfxProvider::new();
                    let _ = p.stop().await;
                    let _ = p.start().await;
                }
                ShellEngine::We10x => {
                    let p = We10xProvider::new();
                    let _ = p.stop().await;
                    let _ = p.start().await;
                }
                ShellEngine::SolarNative => {
                    let p = SolarNativeProvider::new();
                    let _ = p.stop().await;
                    let _ = p.start().await;
                }
            }
        });
    });
}

/// Headless entry point for `solar-shell sync-appearance` and background hooks (no GTK display required).
pub fn sync_system_appearance_headless(cfg: &SolarConfig) {
    if let Ok(home_str) = std::env::var("HOME") {
        let home = PathBuf::from(home_str);
        sync_system_appearance_in_home(&home, cfg, true);
    }
    crate::solar_wallpaper::sync_appearance_to_active_loop(cfg);
}

/// Applies system-wide side effects whenever `SolarConfig.appearance` (or `PerformanceProfile`) changes:
/// 1. Updates Niri 4-rule `background-effect` blur rules in `~/.config/solarui/niri.kdl`
/// 2. Writes managed Libadwaita GTK4 & GTK3 CSS blocks + Flatpak global overrides
/// 3. Syncs `gsettings` (`color-scheme`, `icon-theme`, `gtk-theme`) & GTK `settings.ini` (We10X-safe)
/// 4. Flips the current process's GTK4 `Settings::gtk_application_prefer_dark_theme`
pub fn sync_system_appearance(cfg: &SolarConfig) {
    let app = cfg.effective_appearance();
    let tokens = resolve_theme_tokens(&app);
    let prefer_dark = !tokens.is_light;

    if gtk4::is_initialized() {
        if let Some(settings) = gtk4::Settings::default() {
            settings.set_gtk_application_prefer_dark_theme(prefer_dark);
        }
    }

    sync_system_appearance_headless(cfg);
}

fn config_toml_mtime() -> Option<SystemTime> {
    let path = SolarConfig::config_path();
    fs::metadata(path).ok().and_then(|m| m.modified().ok())
}

/// Polls `~/.config/solarui/config.toml` mtime every 600ms (single stat syscall) and invokes
/// `on_change` whenever another BlazeOS app saves a new system appearance.
pub fn install_live_theme_watcher<F>(on_change: F)
where
    F: Fn(&BlazeAppearanceConfig) + 'static,
{
    let last_mtime: Rc<Cell<Option<SystemTime>>> = Rc::new(Cell::new(config_toml_mtime()));
    let last_app: Rc<std::cell::RefCell<BlazeAppearanceConfig>> =
        Rc::new(std::cell::RefCell::new(SolarConfig::load().effective_appearance()));

    glib::timeout_add_local(Duration::from_millis(600), move || {
        let cur_mtime = config_toml_mtime();
        if cur_mtime != last_mtime.get() {
            last_mtime.set(cur_mtime);
            let next_app = SolarConfig::load().effective_appearance();
            if *last_app.borrow() != next_app {
                let is_light = next_app.preset.is_light();
                if let Some(settings) = gtk4::Settings::default() {
                    settings.set_gtk_application_prefer_dark_theme(!is_light);
                }
                *last_app.borrow_mut() = next_app.clone();
                on_change(&next_app);
            }
        }
        glib::ControlFlow::Continue
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use solar_common::{BlazeThemePreset, PerformanceProfile};

    #[test]
    fn managed_blur_block_enables_frosted_glass_and_explicitly_disables_when_off_or_legacy() {
        let base_kdl = "// user rules\nwindow-rule {\n    background-effect {\n        blur true\n        xray true\n    }\n}\n";

        // 1. Frosted Dark under Noctalia -> passes 3, blur true, xray true, corner radius 16
        let mut cfg = SolarConfig::default();
        let mut app = BlazeAppearanceConfig::default();
        app.preset = BlazeThemePreset::FrostedDark;
        app.glass_blur_enabled = true;
        app.glass_blur_passes = 3;
        cfg.set_appearance(app);

        let kdl_glass = apply_managed_blur_block(base_kdl, &cfg);
        assert!(kdl_glass.contains("passes 3"));
        assert!(kdl_glass.contains("blur true"));
        assert!(kdl_glass.contains("xray true"));
        assert!(kdl_glass.contains("draw-border-with-background false"));
        assert!(kdl_glass.contains("geometry-corner-radius 16"));
        assert!(kdl_glass.contains("tr\\.com\\.blazeos\\.Akrep"));

        // 2. Under We10X -> corner radius stays 0px!
        cfg.shell.engine = ShellEngine::We10x;
        let kdl_we10x = apply_managed_blur_block(&kdl_glass, &cfg);
        assert!(kdl_we10x.contains("geometry-corner-radius 0"));
        assert_eq!(kdl_we10x.matches(BLUR_BLOCK_START).count(), 1);

        // 3. PerformanceProfile::Legacy -> explicit blur false override (even though preset is FrostedDark!)
        cfg.shell.engine = ShellEngine::Noctalia;
        cfg.performance.profile = PerformanceProfile::Legacy;
        let kdl_legacy = apply_managed_blur_block(&kdl_glass, &cfg);
        assert!(kdl_legacy.contains("blur false"));
        assert!(!kdl_legacy.contains("passes 3"));

        // 4. Solid PorcelainLight -> explicit blur false override
        cfg.performance.profile = PerformanceProfile::Balanced;
        let mut light_app = cfg.effective_appearance();
        light_app.preset = BlazeThemePreset::PorcelainLight;
        cfg.set_appearance(light_app);
        let kdl_light = apply_managed_blur_block(&kdl_glass, &cfg);
        assert!(kdl_light.contains("blur false"));
        assert_eq!(kdl_light.matches(BLUR_BLOCK_START).count(), 1);
    }

    #[test]
    fn gtk4_settings_ini_sync_preserves_moga_cursor_and_other_keys() {
        let initial = "[Settings]\ngtk-cursor-theme-name=Moga-Cursor\ngtk-cursor-theme-size=32\ngtk-icon-theme-name=Papirus-Dark\n";
        let light = upsert_gtk4_settings_ini_dark_flag(initial, false);
        assert!(light.contains("gtk-cursor-theme-name=Moga-Cursor"));
        assert!(light.contains("gtk-cursor-theme-size=32"));
        assert!(light.contains("gtk-application-prefer-dark-theme=0"));

        let dark = upsert_gtk4_settings_ini_dark_flag(&light, true);
        assert!(dark.contains("gtk-application-prefer-dark-theme=1"));
        assert_eq!(dark.matches("gtk-application-prefer-dark-theme=").count(), 1);
    }

    #[test]
    fn custom_niri_binary_validates_generated_frosted_glass_kdl() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .canonicalize()
            .unwrap();
        let shipped_niri = repo_root.join("blazeos_custom_apps/usr/bin/niri");
        let base_kdl_path = repo_root.join("blazeos_custom_apps/etc/solarui/niri.kdl");
        assert!(shipped_niri.is_file(), "missing niri binary at {:?}", shipped_niri);
        assert!(base_kdl_path.is_file(), "missing niri.kdl at {:?}", base_kdl_path);
        let raw = fs::read_to_string(base_kdl_path).unwrap();
        let mut cfg = SolarConfig::default();
        let mut app = BlazeAppearanceConfig::default();
        app.preset = BlazeThemePreset::FrostedDark;
        cfg.set_appearance(app);

        let rendered = apply_managed_blur_block(&raw, &cfg);
        let tmp = std::env::temp_dir().join(format!("blaze_blur_kdl_test_{}.kdl", std::process::id()));
        fs::write(&tmp, &rendered).unwrap();
        let out = Command::new(&shipped_niri)
            .args(["validate", "-c", tmp.to_str().unwrap()])
            .output()
            .unwrap();
        let _ = fs::remove_file(&tmp);
        assert!(
            out.status.success(),
            "niri validate failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn managed_blur_block_covers_system_apps_terminals_and_explicit_exclusions() {
        // Simulates an upgraded user whose ~/.config/solarui/niri.kdl still contains the legacy
        // unconditional blur rule — later rules in our managed block must override it cleanly.
        let legacy_kdl = "// user rules\nwindow-rule {\n    background-effect {\n        blur true\n        xray true\n    }\n}\n";

        // 1. FrostedDark with sync_system_gtk = true -> desktop apps blurred, terminals blurred, exclusions forced blur false LAST
        let mut cfg = SolarConfig::default();
        let mut app = BlazeAppearanceConfig::default();
        app.preset = BlazeThemePreset::FrostedDark;
        app.glass_blur_enabled = true;
        app.sync_system_gtk = true;
        cfg.set_appearance(app);

        let kdl_frosted = apply_managed_blur_block(legacy_kdl, &cfg);
        assert!(kdl_frosted.contains(TERMINAL_BLUR_APP_ID_REGEX));
        assert!(kdl_frosted.contains(EXCLUDED_BLUR_APP_ID_REGEX));
        let excl_pos = kdl_frosted.rfind(EXCLUDED_BLUR_APP_ID_REGEX).unwrap();
        let term_pos = kdl_frosted.rfind(TERMINAL_BLUR_APP_ID_REGEX).unwrap();
        assert!(
            excl_pos > term_pos,
            "Exclusion blur-false rule must appear LAST in managed block"
        );
        assert!(kdl_frosted[excl_pos..].contains("blur false"));

        // 2. Solid Obsidian Dark (Balanced, glass_blur_enabled = true) -> desktop blur false, terminals STILL blur true, exclusions blur false
        let mut solid = cfg.effective_appearance();
        solid.preset = BlazeThemePreset::AntigravityObsidian;
        cfg.set_appearance(solid);
        let kdl_solid = apply_managed_blur_block(legacy_kdl, &cfg);
        assert!(kdl_solid.contains("passes 3"));
        let term_slice = &kdl_solid[kdl_solid.rfind(TERMINAL_BLUR_APP_ID_REGEX).unwrap()..];
        let excl_rel = term_slice.find(EXCLUDED_BLUR_APP_ID_REGEX).unwrap();
        assert!(term_slice[..excl_rel].contains("blur true"));
        assert!(term_slice[excl_rel..].contains("blur false"));

        // 3. PerformanceProfile::Legacy -> ALL rules (including terminals) blur false and zero blur {} block
        let mut legacy_cfg = cfg.clone();
        legacy_cfg.performance.profile = PerformanceProfile::Legacy;
        let kdl_legacy = apply_managed_blur_block(legacy_kdl, &legacy_cfg);
        assert!(!kdl_legacy.contains("passes 3"));
        let term_slice_leg = &kdl_legacy[kdl_legacy.rfind(TERMINAL_BLUR_APP_ID_REGEX).unwrap()..];
        let excl_rel_leg = term_slice_leg.find(EXCLUDED_BLUR_APP_ID_REGEX).unwrap();
        assert!(term_slice_leg[..excl_rel_leg].contains("blur false"));

        // 4. FrostedDark with sync_system_gtk = false -> Blaze first-party blurs, external system apps stay blur false
        let mut no_sys = cfg.effective_appearance();
        no_sys.preset = BlazeThemePreset::FrostedDark;
        no_sys.sync_system_gtk = false;
        cfg.set_appearance(no_sys);
        let kdl_no_sys = apply_managed_blur_block(legacy_kdl, &cfg);
        let blaze_pos = kdl_no_sys.find(BLAZE_APPS_APP_ID_REGEX).unwrap();
        let term_pos2 = kdl_no_sys.find(TERMINAL_BLUR_APP_ID_REGEX).unwrap();
        assert!(kdl_no_sys[blaze_pos..term_pos2].contains("blur true"));
        assert!(kdl_no_sys[blaze_pos..term_pos2].contains("blur false"));
    }

    #[test]
    fn custom_niri_binary_validates_generated_kdl_across_all_modes() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .canonicalize()
            .unwrap();
        let shipped_niri = repo_root.join("blazeos_custom_apps/usr/bin/niri");
        let base_kdl_path = repo_root.join("blazeos_custom_apps/etc/solarui/niri.kdl");
        assert!(shipped_niri.is_file(), "missing niri binary at {:?}", shipped_niri);
        assert!(base_kdl_path.is_file(), "missing niri.kdl at {:?}", base_kdl_path);
        let raw = fs::read_to_string(base_kdl_path).unwrap();
        let scenarios: Vec<(&str, SolarConfig)> = vec![
            ("frosted_dark", {
                let mut c = SolarConfig::default();
                let mut a = BlazeAppearanceConfig::default();
                a.preset = BlazeThemePreset::FrostedDark;
                c.set_appearance(a);
                c
            }),
            ("solid_obsidian", SolarConfig::default()),
            ("legacy_perf", {
                let mut c = SolarConfig::default();
                c.performance.profile = PerformanceProfile::Legacy;
                c
            }),
            ("sync_system_off", {
                let mut c = SolarConfig::default();
                let mut a = BlazeAppearanceConfig::default();
                a.preset = BlazeThemePreset::FrostedLight;
                a.sync_system_gtk = false;
                c.set_appearance(a);
                c
            }),
            ("we10x_frosted", {
                let mut c = SolarConfig::default();
                c.shell.engine = ShellEngine::We10x;
                let mut a = BlazeAppearanceConfig::default();
                a.preset = BlazeThemePreset::FrostedDark;
                c.set_appearance(a);
                c
            }),
        ];
        for (name, cfg) in scenarios {
            let rendered = apply_managed_blur_block(&raw, &cfg);
            let tmp = std::env::temp_dir().join(format!(
                "blaze_blur_kdl_{}_{}.kdl",
                name,
                std::process::id()
            ));
            fs::write(&tmp, &rendered).unwrap();
            let out = Command::new(&shipped_niri)
                .args(["validate", "-c", tmp.to_str().unwrap()])
                .output()
                .unwrap();
            let _ = fs::remove_file(&tmp);
            assert!(
                out.status.success(),
                "niri validate failed for scenario '{}':\nstdout: {}\nstderr: {}",
                name,
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }

    #[test]
    fn flatpak_global_overrides_merger_preserves_flatseal_sections_and_deduplicates() {
        let existing = "[Environment]\nFOO=bar\n\n[Context]\nshared=network;ipc;\nfilesystems=home;;xdg-download;\n\n[Session Bus Policy]\norg.freedesktop.Notifications=talk\n";
        let merged = upsert_flatpak_global_overrides(existing);
        assert!(merged.contains("[Environment]\nFOO=bar"));
        assert!(merged.contains("[Session Bus Policy]\norg.freedesktop.Notifications=talk"));
        assert!(merged.contains("shared=network;ipc;"));
        assert!(merged.contains("home"));
        assert!(merged.contains("xdg-download"));
        assert!(merged.contains("xdg-config/gtk-4.0:ro"));
        assert!(merged.contains("xdg-config/gtk-3.0:ro"));
        assert!(merged.contains("xdg-data/icons:ro"));
        assert!(merged.contains("xdg-data/themes:ro"));

        // Second call must be strictly idempotent with zero duplicate entries
        let merged_twice = upsert_flatpak_global_overrides(&merged);
        assert_eq!(merged_twice.matches("xdg-config/gtk-4.0:ro").count(), 1);
        assert_eq!(merged_twice.matches("xdg-config/gtk-3.0:ro").count(), 1);
        assert_eq!(merged_twice.matches("xdg-data/icons:ro").count(), 1);
        assert_eq!(merged_twice.matches("xdg-data/themes:ro").count(), 1);
    }

    #[test]
    fn sync_system_appearance_in_home_respects_we10x_snapshot_and_sync_toggle() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        fs::create_dir_all(home.join(".config/gtk-4.0")).unwrap();
        fs::create_dir_all(home.join(".config/gtk-3.0")).unwrap();
        fs::create_dir_all(home.join(".config/solarui")).unwrap();
        fs::write(
            home.join(".config/gtk-4.0/settings.ini"),
            "[Settings]\ngtk-cursor-theme-name=Moga-Cursor\ngtk-cursor-theme-size=32\n",
        )
        .unwrap();
        fs::write(
            home.join(".config/gtk-4.0/gtk.css"),
            "/* user custom */\n.my-custom-box { margin: 4px; }\n",
        )
        .unwrap();
        fs::write(home.join(".config/solarui/niri.kdl"), "// base\n").unwrap();

        // 1. Normal mode: writes managed gtk-{3,4}.0/gtk.css, preserves user CSS & Moga-Cursor, writes Flatpak overrides
        let mut cfg = SolarConfig::default();
        let mut app = BlazeAppearanceConfig::default();
        app.preset = BlazeThemePreset::FrostedDark;
        app.sync_system_gtk = true;
        cfg.set_appearance(app);
        sync_system_appearance_in_home(home, &cfg, false);

        let gtk4_css = fs::read_to_string(home.join(".config/gtk-4.0/gtk.css")).unwrap();
        assert!(gtk4_css.contains(".my-custom-box { margin: 4px; }"));
        assert!(gtk4_css.contains(solar_common::SYSTEM_GTK_CSS_START));
        assert!(gtk4_css.contains("@define-color window_bg_color rgba("));

        let gtk4_ini = fs::read_to_string(home.join(".config/gtk-4.0/settings.ini")).unwrap();
        assert!(gtk4_ini.contains("gtk-cursor-theme-name=Moga-Cursor"));
        assert!(gtk4_ini.contains("gtk-cursor-theme-size=32"));
        assert!(gtk4_ini.contains("gtk-font-name=DM Sans 10"));

        let fp = fs::read_to_string(home.join(".local/share/flatpak/overrides/global")).unwrap();
        assert!(fp.contains("xdg-config/gtk-4.0:ro"));

        // 2. sync_system_gtk = false -> strips managed CSS block, keeps user CSS and existing Flatpak overrides intact
        let mut off_app = cfg.effective_appearance();
        off_app.sync_system_gtk = false;
        cfg.set_appearance(off_app);
        sync_system_appearance_in_home(home, &cfg, false);

        let gtk4_css_off = fs::read_to_string(home.join(".config/gtk-4.0/gtk.css")).unwrap();
        assert!(gtk4_css_off.contains(".my-custom-box { margin: 4px; }"));
        assert!(!gtk4_css_off.contains(solar_common::SYSTEM_GTK_CSS_START));
        assert!(home.join(".local/share/flatpak/overrides/global").is_file());

        // 3. We10X mode -> live We10X gtk.css/settings.ini untouched; PreWe10xSnapshot updated instead
        fs::write(
            home.join(".config/gtk-4.0/settings.ini"),
            "[Settings]\ngtk-icon-theme-name=We10X\ngtk-cursor-theme-name=Moga-Cursor\n",
        )
        .unwrap();
        fs::write(
            home.join(".config/gtk-4.0/gtk.css"),
            "/* SOLARUI-WE10X-GTK-CSS */\nwindow { border-radius: 0px; }\n",
        )
        .unwrap();
        let snap_dir = home.join(".local/state/solarui");
        fs::create_dir_all(&snap_dir).unwrap();
        let snap = crate::we10x_profile::PreWe10xSnapshot {
            niri_kdl: "// base\n".to_string(),
            gtk4_css: Some("/* user custom */\n".to_string()),
            ..Default::default()
        };
        fs::write(
            snap_dir.join("pre-we10x-snapshot.json"),
            serde_json::to_vec_pretty(&snap).unwrap(),
        )
        .unwrap();

        cfg.shell.engine = ShellEngine::We10x;
        let mut light_app = BlazeAppearanceConfig::default();
        light_app.preset = BlazeThemePreset::PorcelainLight;
        light_app.sync_system_gtk = true;
        cfg.set_appearance(light_app);
        sync_system_appearance_in_home(home, &cfg, false);

        let live_we10x_ini = fs::read_to_string(home.join(".config/gtk-4.0/settings.ini")).unwrap();
        assert!(live_we10x_ini.contains("gtk-icon-theme-name=We10X"));
        let live_we10x_css = fs::read_to_string(home.join(".config/gtk-4.0/gtk.css")).unwrap();
        assert!(live_we10x_css.contains("SOLARUI-WE10X-GTK-CSS"));
        assert!(!live_we10x_css.contains(solar_common::SYSTEM_GTK_CSS_START));

        let updated_snap: crate::we10x_profile::PreWe10xSnapshot = serde_json::from_slice(
            &fs::read(snap_dir.join("pre-we10x-snapshot.json")).unwrap(),
        )
        .unwrap();
        let snap_gtk4 = updated_snap.gtk4_css.unwrap_or_default();
        assert!(snap_gtk4.contains("/* user custom */"));
        assert!(snap_gtk4.contains("@define-color window_bg_color #fafafa;"));
    }

    #[test]
    fn excluded_blur_regex_covers_fedora_rpm_and_flatpak_browsers_games_and_media() {
        for app_id in [
            "chromium-browser",
            "org\\.chromium\\.Chromium",
            "com\\.google\\.Chrome",
            "com\\.brave\\.Browser",
            "com\\.valvesoftware\\.Steam",
            "net\\.lutris\\.Lutris",
            "com\\.heroicgameslauncher\\.hgl",
            "org\\.videolan\\.VLC",
            "io\\.mpv\\.Mpv",
            "org\\.gnome\\.Totem",
            "io\\.github\\.celluloid_player\\.Celluloid",
        ] {
            assert!(
                EXCLUDED_BLUR_APP_ID_REGEX.contains(app_id),
                "Missing exclusion ID '{}' in EXCLUDED_BLUR_APP_ID_REGEX",
                app_id
            );
        }
    }

    #[test]
    fn cursor_and_animations_update_in_place_and_pass_niri_validate() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .canonicalize()
            .unwrap();
        let stock_kdl_path = repo_root.join("blazeos_custom_apps/etc/skel/.config/niri/config.kdl");
        let raw_kdl = fs::read_to_string(&stock_kdl_path).unwrap();

        let fast_kdl = apply_managed_cursor_and_anim_niri_kdl(&raw_kdl, "Bibata-Modern-Ice", 40, 2.0);
        assert_eq!(fast_kdl.matches("\ncursor {").count(), 1);
        assert_eq!(fast_kdl.matches("\nanimations {").count(), 1);
        assert!(fast_kdl.contains("xcursor-theme \"Bibata-Modern-Ice\""));
        assert!(fast_kdl.contains("xcursor-size 40"));
        assert!(fast_kdl.contains("slowdown 0.50"));
        assert!(fast_kdl.contains("workspace-switch {"));

        let off_kdl = apply_managed_cursor_and_anim_niri_kdl(&fast_kdl, "Moga-Cursor", 32, 0.0);
        assert!(off_kdl.contains("    off\n"));
        assert!(!off_kdl.contains("slowdown 0.50"));

        let niri_bin = repo_root.join("blazeos_custom_apps/usr/bin/niri");
        if niri_bin.is_file() {
            let tmp = tempfile::tempdir().unwrap();
            for (name, content) in [("fast.kdl", &fast_kdl), ("off.kdl", &off_kdl)] {
                let p = tmp.path().join(name);
                fs::write(&p, content).unwrap();
                let out = Command::new(&niri_bin)
                    .args(["validate", "-c"])
                    .arg(&p)
                    .output()
                    .unwrap();
                assert!(
                    out.status.success(),
                    "niri validate failed for {name}: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
    }

    #[test]
    fn sync_writes_kde_cursor_theme_lock_files() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let ii_dir = home.join(".local/share/icons/ii-icon-pack");
        fs::create_dir_all(&ii_dir).unwrap();
        fs::write(
            ii_dir.join("index.theme"),
            "[Icon Theme]\nName=ii-icon-pack\nDirectories=apps/scalable\n",
        )
        .unwrap();
        let mut cfg = SolarConfig::default();
        cfg.appearance.configured = true;
        cfg.appearance.icon_theme_override = "ii-icon-pack".to_string();
        cfg.appearance.cursor_theme = "Moga-Cursor".to_string();
        cfg.appearance.cursor_size = 40;
        cfg.appearance.theme_lock_external_shells = true;

        sync_system_appearance_in_home(home, &cfg, false);

        let kdeglobals = fs::read_to_string(home.join(".config/kdeglobals")).unwrap();
        assert!(kdeglobals.contains("[Icons]"));
        assert!(kdeglobals.contains("Theme=ii-icon-pack"));

        let kcminputrc = fs::read_to_string(home.join(".config/kcminputrc")).unwrap();
        assert!(kcminputrc.contains("[Mouse]"));
        assert!(kcminputrc.contains("cursorTheme=Moga-Cursor"));
        assert!(kcminputrc.contains("cursorSize=40"));

        let default_cur = fs::read_to_string(home.join(".icons/default/index.theme")).unwrap();
        assert!(default_cur.contains("Inherits=Moga-Cursor"));

        let lock_file = fs::read_to_string(home.join(".config/solarui/theme-lock")).unwrap();
        assert_eq!(lock_file.trim(), "1");
    }
}
