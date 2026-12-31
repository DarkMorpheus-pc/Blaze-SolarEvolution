use anyhow::{bail, Context, Result};
use std::path::PathBuf;

fn get_noctalia_settings_path() -> PathBuf {
    let home = std::env::var("HOME")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| {
            std::env::var("USER")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .map(|u| format!("/home/{}", u))
                .unwrap_or_else(|| "/tmp".to_string())
        });
    PathBuf::from(home).join(".local/state/noctalia/settings.toml")
}

pub fn get_config_json() -> Result<String> {
    let path = get_noctalia_settings_path();
    if !path.exists() {
        return Ok("{}".to_string());
    }
    let content = std::fs::read_to_string(&path)
        .with_context(|| format!("Failed to read {:?}", path))?;
    let toml_val: toml::Value = toml::from_str(&content)
        .with_context(|| format!("Failed to parse TOML from {:?}", path))?;
    let json_val = serde_json::to_string(&toml_val)?;
    Ok(json_val)
}

pub fn set_config_value(key_path: &str, raw_value: &str) -> Result<()> {
    let path = get_noctalia_settings_path();
    set_config_value_at(&path, key_path, raw_value)
}

fn set_config_value_at(path: &std::path::Path, key_path: &str, raw_value: &str) -> Result<()> {
    let keys: Vec<&str> = key_path.split('.').collect();
    if key_path.is_empty() || keys.iter().any(|k| k.is_empty()) {
        bail!("Empty key path or segment in '{}'", key_path);
    }

    let mut toml_val: toml::Value = if path.exists() {
        let content = std::fs::read_to_string(path)?;
        toml::from_str(&content)?
    } else {
        toml::Value::Table(toml::map::Map::new())
    };

    let parsed_val: toml::Value = if raw_value.eq_ignore_ascii_case("true") {
        toml::Value::Boolean(true)
    } else if raw_value.eq_ignore_ascii_case("false") {
        toml::Value::Boolean(false)
    } else if let Ok(i) = raw_value.parse::<i64>() {
        toml::Value::Integer(i)
    } else if let Ok(f) = raw_value.parse::<f64>() {
        toml::Value::Float(f)
    } else {
        toml::Value::String(raw_value.to_string())
    };

    let mut current = &mut toml_val;
    for k in &keys[..keys.len() - 1] {
        let table = current.as_table_mut().ok_or_else(|| {
            anyhow::anyhow!("Cannot set '{}': parent path is not a TOML table", key_path)
        })?;
        if !table.contains_key(*k) {
            table.insert(k.to_string(), toml::Value::Table(toml::map::Map::new()));
        }
        current = table.get_mut(*k).unwrap();
    }

    let leaf_table = current.as_table_mut().ok_or_else(|| {
        anyhow::anyhow!("Cannot set '{}': parent path is not a TOML table", key_path)
    })?;
    leaf_table.insert(keys.last().unwrap().to_string(), parsed_val);

    let toml_str = toml::to_string_pretty(&toml_val)?;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, toml_str)?;
    Ok(())
}

/// Auto-heals legacy Noctalia `settings.toml` files where SolarUI previously created a
/// duplicate `[bar.taskbar]` bar definition or wrote invalid `border = "none"` color values
/// (Noctalia v5 requires a valid color role token or `#RRGGBB[AA]` hex color).
/// Returns `true` if the document was modified.
pub fn sanitize_noctalia_toml_doc(doc: &mut toml::Value) -> bool {
    let mut changed = false;
    let Some(root) = doc.as_table_mut() else {
        return false;
    };

    if let Some(bar) = root.get_mut("bar").and_then(|v| v.as_table_mut()) {
        // Remove legacy bogus second top bar `[bar.taskbar]` that rendered a duplicate bar
        if bar.remove("taskbar").is_some() {
            changed = true;
        }
        // Strip `"taskbar"` from `bar.order` so Noctalia never renders a second stacked bar
        if let Some(order) = bar.get_mut("order").and_then(|v| v.as_array_mut()) {
            let before_len = order.len();
            order.retain(|item| item.as_str() != Some("taskbar"));
            if order.is_empty() {
                order.push(toml::Value::String("default".to_string()));
                changed = true;
            } else if order.len() != before_len {
                changed = true;
            }
        }
        // Strip invalid `border = "none"` from every `[bar.<name>]` sub-table
        for (_bar_name, val) in bar.iter_mut() {
            if let Some(bt) = val.as_table_mut() {
                if bt
                    .get("border")
                    .and_then(|v| v.as_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("none"))
                {
                    bt.remove("border");
                    changed = true;
                }
            }
        }
    }

    if let Some(widget) = root.get_mut("widget").and_then(|v| v.as_table_mut()) {
        for (_w_name, val) in widget.iter_mut() {
            if let Some(wt) = val.as_table_mut() {
                if wt
                    .get("border")
                    .and_then(|v| v.as_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("none"))
                {
                    wt.remove("border");
                    changed = true;
                }
            }
        }
    }

    changed
}

/// Sanitizes `<home>/.local/state/noctalia/settings.toml` and `<home>/.config/noctalia/settings.toml`
/// in place if either contains a legacy duplicate `[bar.taskbar]` or invalid `border = "none"`.
pub fn sanitize_noctalia_settings_in_home(home: &std::path::Path) -> bool {
    let mut any_changed = false;
    for rel in [
        ".local/state/noctalia/settings.toml",
        ".config/noctalia/settings.toml",
    ] {
        let path = home.join(rel);
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mut doc) = toml::from_str::<toml::Value>(&content) else {
            continue;
        };
        if sanitize_noctalia_toml_doc(&mut doc) {
            if let Ok(serialized) = toml::to_string_pretty(&doc) {
                if std::fs::write(&path, serialized).is_ok() {
                    any_changed = true;
                }
            }
        }
    }
    any_changed
}

pub fn sanitize_noctalia_settings_toml() -> bool {
    let Ok(home) = std::env::var("HOME") else {
        return false;
    };
    sanitize_noctalia_settings_in_home(std::path::Path::new(&home))
}

pub fn sync_taskbar_state(_enabled: bool) -> Result<()> {
    let path = get_noctalia_settings_path();
    if !path.exists() {
        return Ok(());
    }
    let content = std::fs::read_to_string(&path)?;
    let mut toml_val: toml::Value = toml::from_str(&content)?;

    // Never add a second `"taskbar"` bar to Noctalia `bar.order` — the SolarUI bottom
    // taskbar is managed by solar-shell itself, while Noctalia owns only `[bar.default]`.
    let sanitized = sanitize_noctalia_toml_doc(&mut toml_val);
    if let Some(bar_val) = toml_val
        .as_table_mut()
        .and_then(|t| t.get_mut("bar"))
        .and_then(|v| v.as_table_mut())
    {
        if !bar_val.contains_key("order") {
            bar_val.insert(
                "order".to_string(),
                toml::Value::Array(vec![toml::Value::String("default".to_string())]),
            );
        }
    }

    if sanitized {
        let toml_str = toml::to_string_pretty(&toml_val)?;
        std::fs::write(&path, toml_str)?;
        let _ = std::process::Command::new("noctalia")
            .args(["msg", "reload"])
            .status();
    }

    Ok(())
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct NoctaliaLockBackup {
    wallpaper: Option<toml::Value>,
    blurred_desktop: Option<toml::Value>,
    blur_intensity: Option<toml::Value>,
    tint_intensity: Option<toml::Value>,
    transition: Option<toml::Value>,
}

fn noctalia_lock_backup_path() -> PathBuf {
    // Store in persistent state dir (matching ~/.local/state/noctalia/settings.toml)
    // so a crash or reboot while locked never loses the original [lockscreen] backup.
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("solar/noctalia-lock-backup.json");
        }
    }
    let home = std::env::var("HOME")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "/tmp".to_string());
    PathBuf::from(home).join(".local/state/solar/noctalia-lock-backup.json")
}

/// Temporarily points Noctalia's native `[lockscreen]` wallpaper to SuperWallpaper Frame 0
/// with blur/transition disabled, backing up the user's previous `[lockscreen]` values so
/// `restore_super_wallpaper_lock_override()` restores them cleanly on unlock.
pub fn apply_super_wallpaper_lock_override_at(
    settings_path: &std::path::Path,
    backup_path: &std::path::Path,
    frame_path: &str,
) -> Result<()> {
    let mut doc: toml::Value = if settings_path.exists() {
        let content = std::fs::read_to_string(settings_path)?;
        toml::from_str(&content)?
    } else {
        toml::Value::Table(toml::map::Map::new())
    };

    let root = doc
        .as_table_mut()
        .ok_or_else(|| anyhow::anyhow!("Noctalia settings root is not a TOML table"))?;
    let lock_table = root
        .entry("lockscreen".to_string())
        .or_insert_with(|| toml::Value::Table(toml::map::Map::new()))
        .as_table_mut()
        .ok_or_else(|| anyhow::anyhow!("Noctalia [lockscreen] is not a TOML table"))?;

    // Only write backup if one doesn't already exist (avoid clobbering original user settings
    // if lock is re-entered before a prior restore ran).
    if !backup_path.is_file() {
        let backup = NoctaliaLockBackup {
            wallpaper: lock_table.get("wallpaper").cloned(),
            blurred_desktop: lock_table.get("blurred_desktop").cloned(),
            blur_intensity: lock_table.get("blur_intensity").cloned(),
            tint_intensity: lock_table.get("tint_intensity").cloned(),
            transition: lock_table.get("transition").cloned(),
        };
        let bytes = serde_json::to_vec_pretty(&backup)?;
        solar_common::persistence::atomic_write(backup_path, &bytes)?;
    }

    lock_table.insert(
        "wallpaper".to_string(),
        toml::Value::String(frame_path.to_string()),
    );
    lock_table.insert("blurred_desktop".to_string(), toml::Value::Boolean(false));
    lock_table.insert("blur_intensity".to_string(), toml::Value::Float(0.0));
    lock_table.insert("tint_intensity".to_string(), toml::Value::Float(0.08));
    lock_table.insert("transition".to_string(), toml::Value::Array(Vec::new()));

    let toml_str = toml::to_string_pretty(&doc)?;
    solar_common::persistence::atomic_write(settings_path, toml_str.as_bytes())?;
    Ok(())
}

pub fn restore_super_wallpaper_lock_override_at(
    settings_path: &std::path::Path,
    backup_path: &std::path::Path,
) -> Result<bool> {
    if !backup_path.is_file() {
        return Ok(false);
    }
    let backup_raw = std::fs::read_to_string(backup_path)?;
    let backup: NoctaliaLockBackup = serde_json::from_str(&backup_raw)?;

    if settings_path.is_file() {
        let content = std::fs::read_to_string(settings_path)?;
        let mut doc = toml::from_str::<toml::Value>(&content)
            .with_context(|| format!("Failed to parse Noctalia settings {:?} during restore", settings_path))?;
        if let Some(lock_table) = doc
            .as_table_mut()
            .and_then(|r| r.get_mut("lockscreen"))
            .and_then(|v| v.as_table_mut())
        {
            let restore_key = |tbl: &mut toml::map::Map<String, toml::Value>,
                               key: &str,
                               val: Option<toml::Value>| {
                if let Some(v) = val {
                    tbl.insert(key.to_string(), v);
                } else {
                    tbl.remove(key);
                }
            };
            restore_key(lock_table, "wallpaper", backup.wallpaper);
            restore_key(lock_table, "blurred_desktop", backup.blurred_desktop);
            restore_key(lock_table, "blur_intensity", backup.blur_intensity);
            restore_key(lock_table, "tint_intensity", backup.tint_intensity);
            restore_key(lock_table, "transition", backup.transition);
        }
        let toml_str = toml::to_string_pretty(&doc)?;
        solar_common::persistence::atomic_write(settings_path, toml_str.as_bytes())?;
    }

    let _ = std::fs::remove_file(backup_path);
    Ok(true)
}

pub fn apply_super_wallpaper_lock_override(frame_path: &str) -> Result<()> {
    let settings = get_noctalia_settings_path();
    let backup = noctalia_lock_backup_path();
    apply_super_wallpaper_lock_override_at(&settings, &backup, frame_path)?;
    let _ = std::process::Command::new("noctalia")
        .args(["msg", "reload"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    Ok(())
}

pub fn restore_super_wallpaper_lock_override() -> Result<()> {
    let settings = get_noctalia_settings_path();
    let backup = noctalia_lock_backup_path();
    if restore_super_wallpaper_lock_override_at(&settings, &backup)? {
        let _ = std::process::Command::new("noctalia")
            .args(["msg", "reload"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_noctalia_removes_duplicate_taskbar_bar_and_invalid_none_border() {
        let legacy = r#"config_version = 15

[bar]
order = ["default", "taskbar"]

[bar.default]
background_opacity = 0.23
border = "none"
thickness = 28

[bar.taskbar]
background_opacity = 1.0
border = "none"
radius = 12

[widget.taskbar]
border = "none"
radius = 12
"#;
        let mut doc: toml::Value = toml::from_str(legacy).unwrap();
        assert!(sanitize_noctalia_toml_doc(&mut doc));
        // Second call is idempotent
        assert!(!sanitize_noctalia_toml_doc(&mut doc));

        let bar = doc.get("bar").unwrap().as_table().unwrap();
        assert!(bar.get("taskbar").is_none());
        let order: Vec<&str> = bar
            .get("order")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert_eq!(order, vec!["default"]);
        assert!(bar.get("default").unwrap().get("border").is_none());
        assert!(doc
            .get("widget")
            .unwrap()
            .get("taskbar")
            .unwrap()
            .get("border")
            .is_none());
    }

    #[test]
    fn set_config_value_rejects_empty_path_and_non_table_parent() {
        let dir = std::env::temp_dir().join(format!("blaze_noctalia_t5_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".local/state/noctalia/settings.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "scalar = 42\n").unwrap();

        assert!(set_config_value_at(&path, "", "badval").is_err());
        assert!(set_config_value_at(&path, "a..b", "badval").is_err());
        assert!(set_config_value_at(&path, ".leading", "badval").is_err());
        assert!(set_config_value_at(&path, "trailing.", "badval").is_err());
        assert!(set_config_value_at(&path, "scalar.nested", "dropped").is_err());
        assert!(set_config_value_at(&path, "scalar.nested.deep", "dropped").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "scalar = 42\n");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn super_wallpaper_lock_override_applies_and_restores_cleanly() {
        let dir = std::env::temp_dir().join(format!("blaze_noctalia_swp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("settings.toml");
        let backup = dir.join("noctalia-lock-backup.json");
        std::fs::write(
            &settings,
            "[lockscreen]\nblurred_desktop = true\nblur_intensity = 0.65\ntint_intensity = 0.3\ntransition = [\"fade\"]\n",
        )
        .unwrap();

        apply_super_wallpaper_lock_override_at(&settings, &backup, "/tmp/blaze_frame0.jpg")
            .unwrap();
        // Second apply before unlock must preserve the original user backup
        apply_super_wallpaper_lock_override_at(&settings, &backup, "/tmp/blaze_frame0_v2.jpg")
            .unwrap();

        let staged: toml::Value =
            toml::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
        let ls = staged.get("lockscreen").unwrap().as_table().unwrap();
        assert_eq!(
            ls.get("wallpaper").and_then(|v| v.as_str()),
            Some("/tmp/blaze_frame0_v2.jpg")
        );
        assert_eq!(ls.get("blurred_desktop").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(ls.get("blur_intensity").and_then(|v| v.as_float()), Some(0.0));
        assert_eq!(ls.get("transition").and_then(|v| v.as_array()).map(|a| a.len()), Some(0));

        assert!(restore_super_wallpaper_lock_override_at(&settings, &backup).unwrap());
        assert!(!backup.exists());
        let restored: toml::Value =
            toml::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
        let rls = restored.get("lockscreen").unwrap().as_table().unwrap();
        assert!(rls.get("wallpaper").is_none());
        assert_eq!(rls.get("blurred_desktop").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(rls.get("blur_intensity").and_then(|v| v.as_float()), Some(0.65));
        assert_eq!(
            rls.get("transition")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_str()),
            Some("fade")
        );

        // Idempotent when no backup remains
        assert!(!restore_super_wallpaper_lock_override_at(&settings, &backup).unwrap());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
