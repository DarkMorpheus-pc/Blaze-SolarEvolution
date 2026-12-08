//! Numbered, idempotent user-scope migrations (`~/.config/` -> compact layered delta).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use solar_common::config::{SolarConfig, StudioThemeConfig};
use solar_common::layered::{
    compute_toml_delta, parse_toml_value_str, serialize_user_delta, LayeredConfigPaths,
    LAYERED_SCHEMA_HEADER,
};

use crate::error::MigrateError;
use crate::ledger::safe_join_regular;
use crate::steps_system::{MigrationStepDef, PlannedMutation, StepCheck};

fn read_user_regular_if_exists(
    user_config_root: &Path,
    rel: &str,
) -> Result<Option<(String, u32)>, MigrateError> {
    let abs = safe_join_regular(user_config_root, Path::new(rel))?;
    match fs::symlink_metadata(&abs) {
        Ok(meta) => {
            if !meta.file_type().is_file() {
                return Err(MigrateError::UnsafePath(format!(
                    "expected regular file at {}",
                    abs.display()
                )));
            }
            let mode = meta.permissions().mode() & 0o7777;
            let text = fs::read_to_string(&abs)?;
            Ok(Some((text, mode)))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(MigrateError::Io(e)),
    }
}

/// 0001: Convert legacy monolithic `~/.config/solarui/config.toml` into minimal Layer 3 delta.
struct Step0001CompactUserDelta {
    system_root: PathBuf,
}

impl MigrationStepDef for Step0001CompactUserDelta {
    fn id(&self) -> &'static str {
        "0001_compact_solarui_user_config_delta"
    }
    fn number(&self) -> u32 {
        1
    }
    fn description(&self) -> &'static str {
        "Compact monolithic user solarui/config.toml into minimal Layer 3 delta"
    }

    fn plan(&self, user_config_root: &Path) -> Result<StepCheck, MigrateError> {
        let rel = "solarui/config.toml";
        let Some((text, mode)) = read_user_regular_if_exists(user_config_root, rel)? else {
            return Ok(StepCheck::AlreadySatisfied);
        };
        if text.trim_start().starts_with(LAYERED_SCHEMA_HEADER) {
            return Ok(StepCheck::AlreadySatisfied);
        }

        // Parse and validate legacy file; if syntactically corrupt, leave untouched so
        // Tier 2 Session Health quarantines and restores it safely.
        let Ok(raw_val) = parse_toml_value_str(&text) else {
            return Ok(StepCheck::AlreadySatisfied);
        };
        let Ok(mut cfg) = raw_val.try_into::<SolarConfig>() else {
            return Ok(StepCheck::AlreadySatisfied);
        };

        if !cfg.appearance.configured
            && cfg.omnibar.studio_theme != StudioThemeConfig::default()
        {
            let eff = cfg.effective_appearance();
            cfg.set_appearance(eff);
        }

        let layered_paths = LayeredConfigPaths::with_roots(&self.system_root, user_config_root);
        let (base_val, _) = SolarConfig::try_load_system_base_with_paths(&layered_paths)?;
        let target_val =
            toml::Value::try_from(&cfg).map_err(|e| MigrateError::InvalidInput(e.to_string()))?;
        let delta = compute_toml_delta(&base_val, &target_val);
        let rendered = serialize_user_delta(&delta)?;

        Ok(StepCheck::NeedsApply {
            summary: "Convert monolithic config.toml to layered user delta".to_string(),
            mutations: vec![PlannedMutation {
                rel_path: PathBuf::from(rel),
                new_content: Some(rendered.into_bytes()),
                mode,
            }],
        })
    }
}

/// 0002: Ensure `~/.config/xdg-desktop-portal/solarui-portals.conf` routes Wallpaper via `blazeos;gtk;`.
struct Step0002PortalWallpaperBackend;

impl MigrationStepDef for Step0002PortalWallpaperBackend {
    fn id(&self) -> &'static str {
        "0002_portal_wallpaper_backend_blazeos"
    }
    fn number(&self) -> u32 {
        2
    }
    fn description(&self) -> &'static str {
        "Route org.freedesktop.impl.portal.Wallpaper through blazeos backend in user solarui-portals.conf"
    }

    fn plan(&self, user_config_root: &Path) -> Result<StepCheck, MigrateError> {
        let rel = "xdg-desktop-portal/solarui-portals.conf";
        let Some((text, mode)) = read_user_regular_if_exists(user_config_root, rel)? else {
            return Ok(StepCheck::AlreadySatisfied);
        };

        let mut changed = false;
        let mut out = String::with_capacity(text.len() + 16);
        for line in text.lines() {
            let trimmed = line.trim();
            if let Some(val) = trimmed.strip_prefix("org.freedesktop.impl.portal.Wallpaper=") {
                if !val.split(';').any(|tok| tok.trim() == "blazeos") {
                    out.push_str("org.freedesktop.impl.portal.Wallpaper=blazeos;gtk;\n");
                    changed = true;
                    continue;
                }
            }
            out.push_str(line);
            out.push('\n');
        }

        if !changed {
            return Ok(StepCheck::AlreadySatisfied);
        }

        Ok(StepCheck::NeedsApply {
            summary: "Set org.freedesktop.impl.portal.Wallpaper=blazeos;gtk;".to_string(),
            mutations: vec![PlannedMutation {
                rel_path: PathBuf::from(rel),
                new_content: Some(out.into_bytes()),
                mode,
            }],
        })
    }
}

pub fn all_user_steps(system_root: &Path) -> Vec<Box<dyn MigrationStepDef>> {
    vec![
        Box::new(Step0001CompactUserDelta {
            system_root: system_root.to_path_buf(),
        }),
        Box::new(Step0002PortalWallpaperBackend),
    ]
}
