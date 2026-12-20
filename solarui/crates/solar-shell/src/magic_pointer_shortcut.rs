// ==============================================================================
// Blaze Circle to Search (Magic Pointer) — Niri Shortcut Normalizer, Conflict
// Detector & Live KDL Synchronizer
// ==============================================================================

use solar_common::config::SolarConfig;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutCheckResult {
    Free {
        canonical: String,
    },
    Unbound,
    Conflict {
        canonical: String,
        existing_bind: String,
        existing_action: String,
    },
    Invalid {
        reason_tr: String,
        reason_en: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutApplyOutcome {
    pub canonical: String,
    pub message_tr: String,
    pub message_en: String,
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

pub fn user_niri_kdl_path() -> PathBuf {
    home_dir().join(".config/solarui/niri.kdl")
}

/// Normalizes a human-typed or captured shortcut such as `Win+c`, `Super+Shift+M`,
/// `Ctrl+Alt+C`, or `""` / `"none"` into canonical Niri KDL syntax (`Mod+C`, `Mod+Shift+M`, etc.).
/// Requires at least one modifier key so bare letters can never hijack normal typing.
pub fn normalize_niri_shortcut(raw: &str) -> Result<String, (String, String)> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.is_empty()
        || matches!(
            lower.as_str(),
            "none" | "off" | "disabled" | "yok" | "kapalı" | "kapali" | "devre dışı" | "devre disi"
        )
    {
        return Ok(String::new());
    }

    let mut has_mod = false;
    let mut has_ctrl = false;
    let mut has_alt = false;
    let mut has_shift = false;
    let mut key_token: Option<String> = None;

    for part in trimmed.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "mod" | "super" | "win" | "windows" | "meta" | "logo" | "super_l" | "super_r" => {
                has_mod = true;
            }
            "ctrl" | "control" | "control_l" | "control_r" => {
                has_ctrl = true;
            }
            "alt" | "alt_l" | "alt_r" => {
                has_alt = true;
            }
            "shift" | "shift_l" | "shift_r" => {
                has_shift = true;
            }
            other => {
                if key_token.is_some() {
                    return Err((
                        format!("Yalnızca tek bir ana tuş kullanılabilir: '{trimmed}'"),
                        format!("Only one primary key may be used: '{trimmed}'"),
                    ));
                }
                let normalized_key = normalize_key_name(other)?;
                key_token = Some(normalized_key);
            }
        }
    }

    let Some(key) = key_token else {
        return Err((
            "Lütfen bir ana tuş ekleyin (ör. Win+C veya Win+Shift+M).".to_string(),
            "Please include a primary key (e.g. Win+C or Win+Shift+M).".to_string(),
        ));
    };

    if !(has_mod || has_ctrl || has_alt || has_shift) && !key.starts_with('F') && key != "Print" {
        return Err((
            "Güvenlik için en az bir yardımcı tuş (Win/Super, Ctrl veya Alt) gereklidir.".to_string(),
            "At least one modifier key (Win/Super, Ctrl, or Alt) is required.".to_string(),
        ));
    }

    // Reject Shift-only + alphanumeric so typing capital letters is never broken
    if has_shift && !has_mod && !has_ctrl && !has_alt && key.len() == 1 {
        return Err((
            "Yalnızca Shift + harf kısayolu normal yazmayı engeller; Win, Ctrl veya Alt ekleyin."
                .to_string(),
            "Shift + letter alone breaks normal typing; please add Win, Ctrl, or Alt.".to_string(),
        ));
    }

    let mut parts: Vec<String> = Vec::new();
    if has_mod {
        parts.push("Mod".to_string());
    }
    if has_ctrl {
        parts.push("Ctrl".to_string());
    }
    if has_alt {
        parts.push("Alt".to_string());
    }
    if has_shift {
        parts.push("Shift".to_string());
    }
    parts.push(key);
    Ok(parts.join("+"))
}

fn normalize_key_name(raw_lower: &str) -> Result<String, (String, String)> {
    let key = match raw_lower {
        "space" => "Space".to_string(),
        "return" | "enter" => "Return".to_string(),
        "tab" | "iso_left_tab" => "Tab".to_string(),
        "escape" | "esc" => "Escape".to_string(),
        "backspace" => "BackSpace".to_string(),
        "delete" | "del" => "Delete".to_string(),
        "insert" | "ins" => "Insert".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "pageup" | "page_up" | "prior" => "Page_Up".to_string(),
        "pagedown" | "page_down" | "next" => "Page_Down".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "comma" | "," => "Comma".to_string(),
        "period" | "." => "Period".to_string(),
        "slash" | "/" => "Slash".to_string(),
        "minus" | "-" => "Minus".to_string(),
        "equal" | "=" => "Equal".to_string(),
        "grave" | "`" => "Grave".to_string(),
        "print" => "Print".to_string(),
        s if s.len() == 1 && s.chars().all(|c| c.is_ascii_alphanumeric()) => {
            s.to_ascii_uppercase()
        }
        s if s.starts_with('f')
            && s.len() >= 2
            && s.len() <= 3
            && s[1..].parse::<u8>().ok().is_some_and(|n| (1..=24).contains(&n)) =>
        {
            format!("F{}", &s[1..])
        }
        other => {
            return Err((
                format!("Desteklenmeyen tuş adı: '{other}'"),
                format!("Unsupported key name: '{other}'"),
            ));
        }
    };
    Ok(key)
}

/// Formats canonical Niri shortcut nicely for UI display (`Mod+C` -> `Win+C` / `Super+C`).
pub fn display_shortcut_label(canonical: &str, is_tr: bool) -> String {
    if canonical.trim().is_empty() {
        return if is_tr {
            "Atanmadı (Yalnızca fare sallama)".to_string()
        } else {
            "Unassigned (Pointer shake only)".to_string()
        };
    }
    canonical.replace("Mod+", "Win+")
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedBind {
    pub(crate) raw_trigger: String,
    pub(crate) canonical_trigger: Option<String>,
    pub(crate) action: String,
}

fn strip_line_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
            in_quotes = !in_quotes;
        } else if !in_quotes && i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn is_magic_pointer_action(action: &str) -> bool {
    action.contains("solar-shell") && action.contains("magic-pointer")
}

/// Extracts all top-level keybinds inside Niri's `binds { ... }` block.
pub(crate) fn parse_niri_binds(kdl_content: &str) -> Vec<ParsedBind> {
    let mut binds = Vec::new();
    let mut in_binds = false;
    let mut depth: i32 = 0;

    for raw_line in kdl_content.lines() {
        let code = strip_line_comment(raw_line).trim();
        if code.is_empty() {
            continue;
        }

        if !in_binds {
            if code.starts_with("mod-space-tap-spawn ")
                || code.starts_with("mod-space-hold-spawn ")
            {
                if !binds
                    .iter()
                    .any(|b: &ParsedBind| b.canonical_trigger.as_deref() == Some("Mod+Space"))
                {
                    binds.push(ParsedBind {
                        raw_trigger: "Mod+Space".to_string(),
                        canonical_trigger: Some("Mod+Space".to_string()),
                        action: code.to_string(),
                    });
                }
                continue;
            }
            if (code.starts_with("binds ") || code == "binds{" || code == "binds {")
                && code.contains('{')
            {
                in_binds = true;
                depth = 0;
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
            continue;
        }

        // At depth == 1 inside `binds { ... }`, each line with `{ ... }` is a keybind entry
        if depth == 1 && !code.starts_with('}') {
            if let Some(brace_idx) = code.find('{') {
                let lhs = code[..brace_idx].trim();
                let rhs = code[brace_idx + 1..].trim();
                let action = rhs
                    .strip_suffix('}')
                    .unwrap_or(rhs)
                    .trim()
                    .trim_end_matches(';')
                    .trim()
                    .to_string();
                if let Some(trigger) = lhs.split_whitespace().next() {
                    if !trigger.is_empty() {
                        let canonical = normalize_niri_shortcut(trigger).ok();
                        binds.push(ParsedBind {
                            raw_trigger: trigger.to_string(),
                            canonical_trigger: canonical,
                            action,
                        });
                    }
                }
            }
        }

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

    binds
}

/// Checks whether `candidate` triggers anything else inside the given `niri.kdl` content.
pub fn check_niri_shortcut_conflict(candidate: &str, kdl_content: &str) -> ShortcutCheckResult {
    let canonical = match normalize_niri_shortcut(candidate) {
        Ok(c) if c.is_empty() => return ShortcutCheckResult::Unbound,
        Ok(c) => c,
        Err((tr, en)) => {
            return ShortcutCheckResult::Invalid {
                reason_tr: tr,
                reason_en: en,
            };
        }
    };

    for bind in parse_niri_binds(kdl_content) {
        if is_magic_pointer_action(&bind.action) {
            continue;
        }
        let matches = bind
            .canonical_trigger
            .as_deref()
            .map(|c| c.eq_ignore_ascii_case(&canonical))
            .unwrap_or_else(|| bind.raw_trigger.eq_ignore_ascii_case(&canonical));
        if matches {
            return ShortcutCheckResult::Conflict {
                canonical,
                existing_bind: bind.raw_trigger,
                existing_action: bind.action,
            };
        }
    }

    ShortcutCheckResult::Free { canonical }
}

/// Rewrites (or inserts/removes) the `solar-shell magic-pointer` bind inside Niri's `binds { ... }` block.
pub fn rewrite_niri_kdl_magic_pointer_bind(kdl_content: &str, new_shortcut: &str) -> String {
    let mut out_lines: Vec<String> = Vec::new();
    let mut in_binds = false;
    let mut depth: i32 = 0;
    let mut replaced = false;

    for raw_line in kdl_content.lines() {
        let code = strip_line_comment(raw_line).trim();
        let entering_binds = !in_binds
            && (code.starts_with("binds ") || code == "binds{" || code == "binds {")
            && code.contains('{');

        if in_binds && depth == 1 && is_magic_pointer_action(code) {
            if !new_shortcut.is_empty() && !replaced {
                out_lines.push(format!(
                    "    {:<19} {{ spawn \"solar-shell\" \"magic-pointer\"; }}",
                    new_shortcut
                ));
                replaced = true;
            }
            // Update depth just in case the bind spanned multiple lines (rare)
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
            continue;
        }

        // If closing `binds { ... }` and we still need to insert the new bind, insert right before `}`
        let mut next_depth = depth;
        if entering_binds || in_binds {
            for ch in code.chars() {
                if ch == '{' {
                    next_depth += 1;
                } else if ch == '}' {
                    next_depth -= 1;
                }
            }
        }

        if in_binds && next_depth <= 0 && !new_shortcut.is_empty() && !replaced {
            out_lines.push(format!(
                "    {:<19} {{ spawn \"solar-shell\" \"magic-pointer\"; }}",
                new_shortcut
            ));
            replaced = true;
        }

        out_lines.push(raw_line.to_string());

        if entering_binds {
            in_binds = next_depth > 0;
            depth = next_depth;
        } else if in_binds {
            depth = next_depth;
            if depth <= 0 {
                in_binds = false;
            }
        }
    }

    let mut result = out_lines.join("\n");
    if kdl_content.ends_with('\n') {
        result.push('\n');
    }
    result
}

pub fn read_effective_niri_kdl() -> String {
    let user_path = user_niri_kdl_path();
    if let Ok(s) = fs::read_to_string(&user_path) {
        if !s.trim().is_empty() {
            return s;
        }
    }
    for fallback in [
        Path::new("/etc/solarui/niri.kdl"),
        Path::new("/etc/skel/.config/solarui/niri.kdl"),
    ] {
        if let Ok(s) = fs::read_to_string(fallback) {
            if !s.trim().is_empty() {
                return s;
            }
        }
    }
    String::new()
}

/// Checks `raw_input` against the active Niri configuration (without mutating anything).
pub fn check_current_shortcut(raw_input: &str) -> ShortcutCheckResult {
    let kdl = read_effective_niri_kdl();
    check_niri_shortcut_conflict(raw_input, &kdl)
}

/// Checks for conflicts, validates rewritten Niri KDL with `niri validate`, persists to
/// `~/.config/solarui/niri.kdl` and `config.toml`, and reloads Niri live!
pub fn apply_magic_pointer_shortcut(raw_input: &str) -> Result<ShortcutApplyOutcome, (String, String)> {
    let kdl = read_effective_niri_kdl();
    let canonical = match check_niri_shortcut_conflict(raw_input, &kdl) {
        ShortcutCheckResult::Free { canonical } => canonical,
        ShortcutCheckResult::Unbound => String::new(),
        ShortcutCheckResult::Conflict {
            canonical,
            existing_bind,
            existing_action,
        } => {
            let pretty = display_shortcut_label(&canonical, true);
            return Err((
                format!(
                    "Çakışma tespit edildi: {pretty} ({existing_bind}) zaten '{existing_action}' komutunu tetikliyor. Lütfen boş bir kısayol seçin (ör. Win+C)."
                ),
                format!(
                    "Conflict detected: {pretty} ({existing_bind}) already triggers '{existing_action}'. Please choose a free shortcut (e.g. Win+C)."
                ),
            ));
        }
        ShortcutCheckResult::Invalid {
            reason_tr,
            reason_en,
        } => return Err((reason_tr, reason_en)),
    };

    if !kdl.trim().is_empty() {
        let updated = rewrite_niri_kdl_magic_pointer_bind(&kdl, &canonical);
        let user_path = user_niri_kdl_path();
        if let Some(parent) = user_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let tmp_path = user_path.with_extension("kdl.mpcheck");
        fs::write(&tmp_path, &updated).map_err(|e| {
            (
                format!("Niri yapılandırması yazılamadı: {e}"),
                format!("Could not write temporary Niri config: {e}"),
            )
        })?;

        if Path::new("/usr/bin/niri").is_file() {
            let val = Command::new("/usr/bin/niri")
                .args(["validate", "-c"])
                .arg(&tmp_path)
                .stdin(Stdio::null())
                .output();
            if let Ok(out) = val {
                if !out.status.success() {
                    let _ = fs::remove_file(&tmp_path);
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    return Err((
                        format!("Niri kısayolu doğrulayamadı: {err}"),
                        format!("Niri rejected the shortcut syntax: {err}"),
                    ));
                }
            }
        }
        fs::rename(&tmp_path, &user_path).map_err(|e| {
            (
                format!("Niri yapılandırması kaydedilemedi: {e}"),
                format!("Could not save Niri config: {e}"),
            )
        })?;
        let _ = Command::new("niri")
            .args(["msg", "action", "load-config-file"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    let mut cfg = SolarConfig::load();
    cfg.magic_pointer.shortcut = canonical.clone();
    cfg.save().map_err(|e| {
        (
            format!("SolarUI yapılandırması kaydedilemedi: {e}"),
            format!("Could not save SolarUI config: {e}"),
        )
    })?;

    if canonical.is_empty() {
        Ok(ShortcutApplyOutcome {
            canonical,
            message_tr: "Kısayol kaldırıldı (yalnızca fare sallama veya ayarlardan başlatılabilir)."
                .to_string(),
            message_en: "Shortcut cleared (trigger via pointer shake or Settings only).".to_string(),
        })
    } else {
        let pretty = display_shortcut_label(&canonical, true);
        Ok(ShortcutApplyOutcome {
            canonical,
            message_tr: format!(
                "Onaylandı: {pretty} başka hiçbir komutu tetiklemiyor ve anında etkinleştirildi."
            ),
            message_en: format!(
                "Approved: {pretty} triggers no other action and is now active."
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_NIRI_KDL: &str = r#"
layout {
    gaps 14
}
binds {
    Mod+Space           { spawn "solar-shell" "omnibar"; }
    Mod+Shift+M         { spawn "solar-shell" "magic-pointer"; }
    Mod+E               { spawn "nautilus"; }
    Alt+F4              { close-window; }
    XF86AudioMute allow-when-locked=true { spawn "wpctl" "set-mute" "@DEFAULT_AUDIO_SINK@" "toggle"; }
}
"#;

    #[test]
    fn normalizes_win_super_and_modifier_order() {
        assert_eq!(normalize_niri_shortcut("win+c").unwrap(), "Mod+C");
        assert_eq!(
            normalize_niri_shortcut("Shift+Super+m").unwrap(),
            "Mod+Shift+M"
        );
        assert_eq!(
            normalize_niri_shortcut("alt + ctrl + c").unwrap(),
            "Ctrl+Alt+C"
        );
        assert_eq!(normalize_niri_shortcut("none").unwrap(), "");
        assert!(normalize_niri_shortcut("c").is_err());
        assert!(normalize_niri_shortcut("Shift+c").is_err());
    }

    #[test]
    fn detects_real_conflicts_and_approves_free_win_c() {
        // Win+C is free -> approved!
        assert_eq!(
            check_niri_shortcut_conflict("Win+C", SAMPLE_NIRI_KDL),
            ShortcutCheckResult::Free {
                canonical: "Mod+C".to_string()
            }
        );
        // Existing self-bind Mod+Shift+M is allowed (not self-conflict)
        assert_eq!(
            check_niri_shortcut_conflict("Super+Shift+M", SAMPLE_NIRI_KDL),
            ShortcutCheckResult::Free {
                canonical: "Mod+Shift+M".to_string()
            }
        );
        // Win+E collides with nautilus -> blocked!
        match check_niri_shortcut_conflict("Win+E", SAMPLE_NIRI_KDL) {
            ShortcutCheckResult::Conflict {
                canonical,
                existing_action,
                ..
            } => {
                assert_eq!(canonical, "Mod+E");
                assert!(existing_action.contains("nautilus"));
            }
            other => panic!("Expected conflict for Win+E, got {:?}", other),
        }
        // Win+Space collides with omnibar -> blocked!
        assert!(matches!(
            check_niri_shortcut_conflict("Win+Space", SAMPLE_NIRI_KDL),
            ShortcutCheckResult::Conflict { .. }
        ));
    }

    #[test]
    fn rewrites_and_removes_magic_pointer_bind_cleanly() {
        let updated = rewrite_niri_kdl_magic_pointer_bind(SAMPLE_NIRI_KDL, "Mod+C");
        assert!(updated.contains("Mod+C"));
        assert!(!updated.contains("Mod+Shift+M"));
        assert!(updated.contains("Mod+Space"));

        let removed = rewrite_niri_kdl_magic_pointer_bind(&updated, "");
        assert!(!removed.contains("magic-pointer"));
        assert!(removed.contains("Mod+E"));

        let reinserted = rewrite_niri_kdl_magic_pointer_bind(&removed, "Mod+Alt+C");
        assert!(reinserted.contains("Mod+Alt+C"));
        assert!(reinserted.contains("magic-pointer"));
    }
}
