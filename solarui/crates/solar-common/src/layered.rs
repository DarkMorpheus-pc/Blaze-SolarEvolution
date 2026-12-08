//! Three-tier layered configuration resolution and minimal user-delta serialization.
//!
//! Precedence order (lowest to highest):
//! 1. Read-only vendor defaults (`/usr/share/solarui/defaults/config.toml`)
//! 2. System administrator overrides (`/etc/solarui/config.toml`, `/etc/solarui/conf.d/*.toml`)
//! 3. User delta overrides (`$XDG_CONFIG_HOME/solarui/config.toml`, `$XDG_CONFIG_HOME/solarui/conf.d/*.toml`)

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use toml::map::Map;
use toml::Value;

use crate::config::SolarConfig;
use crate::paths::get_solar_config_dir;

pub const LAYERED_SCHEMA_HEADER: &str = "# blaze-layered-schema = 1";
const LAYERED_COMMENT_LINE: &str = "# SolarUI User Configuration Overrides (Layer 3 delta)";

pub const DEFAULT_VENDOR_SOLAR_CONFIG: &str = "/usr/share/solarui/defaults/config.toml";
pub const DEFAULT_SYSTEM_SOLAR_CONFIG: &str = "/etc/solarui/config.toml";
pub const DEFAULT_SYSTEM_SOLAR_CONF_D: &str = "/etc/solarui/conf.d";

/// Filesystem paths for the 3-tier SolarUI configuration hierarchy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayeredConfigPaths {
    pub vendor_config_toml: PathBuf,
    pub system_config_toml: PathBuf,
    pub system_conf_d: PathBuf,
    pub user_config_toml: PathBuf,
    pub user_conf_d: PathBuf,
}

impl Default for LayeredConfigPaths {
    fn default() -> Self {
        Self::from_env()
    }
}

fn non_empty_env_path(key: &str) -> Option<PathBuf> {
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

impl LayeredConfigPaths {
    /// Resolves vendor, system, and XDG user configuration paths at runtime.
    pub fn from_env() -> Self {
        let user_dir = get_solar_config_dir();
        Self {
            vendor_config_toml: non_empty_env_path("BLAZE_VENDOR_SOLAR_CONFIG")
                .unwrap_or_else(|| PathBuf::from(DEFAULT_VENDOR_SOLAR_CONFIG)),
            system_config_toml: non_empty_env_path("BLAZE_SYSTEM_SOLAR_CONFIG")
                .unwrap_or_else(|| PathBuf::from(DEFAULT_SYSTEM_SOLAR_CONFIG)),
            system_conf_d: non_empty_env_path("BLAZE_SYSTEM_SOLAR_CONF_D")
                .unwrap_or_else(|| PathBuf::from(DEFAULT_SYSTEM_SOLAR_CONF_D)),
            user_config_toml: user_dir.join("config.toml"),
            user_conf_d: user_dir.join("conf.d"),
        }
    }

    /// Builds layered paths anchored inside custom system root and user XDG config root.
    pub fn with_roots(system_root: &Path, user_config_root: &Path) -> Self {
        let root = system_root;
        let user_dir = user_config_root.join("solarui");
        Self {
            vendor_config_toml: root.join(DEFAULT_VENDOR_SOLAR_CONFIG.trim_start_matches('/')),
            system_config_toml: root.join(DEFAULT_SYSTEM_SOLAR_CONFIG.trim_start_matches('/')),
            system_conf_d: root.join(DEFAULT_SYSTEM_SOLAR_CONF_D.trim_start_matches('/')),
            user_config_toml: user_dir.join("config.toml"),
            user_conf_d: user_dir.join("conf.d"),
        }
    }
}

/// Status of an individual layer file examined during layer resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerFileStatus {
    pub path: String,
    pub exists: bool,
    pub valid: bool,
    pub error: Option<String>,
}

/// Complete inspection report across all three configuration layers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerInspectionReport {
    pub schema_version: u32,
    pub vendor_files: Vec<LayerFileStatus>,
    pub system_files: Vec<LayerFileStatus>,
    pub user_files: Vec<LayerFileStatus>,
    pub effective_config: SolarConfig,
    pub user_delta: serde_json::Value,
}

fn should_skip_dropin_name(name: &str) -> bool {
    if name.starts_with('.') {
        return true;
    }
    if name.ends_with('~')
        || name.ends_with(".bak")
        || name.ends_with(".rpmnew")
        || name.ends_with(".rpmsave")
        || name.ends_with(".orig")
    {
        return true;
    }
    !name.ends_with(".toml")
}

/// Returns sorted regular `.toml` drop-in files under `dir` using byte/LC_ALL=C ordering.
pub fn list_toml_dropins(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };

    let mut matched: BTreeMap<Vec<u8>, PathBuf> = BTreeMap::new();
    for entry_res in entries {
        let entry = entry_res?;
        let fname = entry.file_name();
        let Some(name_str) = fname.to_str() else {
            continue;
        };
        if should_skip_dropin_name(name_str) {
            continue;
        }
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_file() {
            matched.insert(name_str.as_bytes().to_vec(), path);
        }
    }

    Ok(matched.into_values().collect())
}

/// Parses a single TOML file into a `toml::Value::Table` using duplicate-section tolerance.
pub fn parse_toml_value_file(path: &Path) -> io::Result<Value> {
    let content = fs::read_to_string(path)?;
    parse_toml_value_str(&content)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {err}", path.display())))
}

/// Parses TOML text into `toml::Value::Table`, merging duplicate `[section]` headers when needed.
pub fn parse_toml_value_str(content: &str) -> Result<Value, String> {
    match toml::from_str::<Value>(content) {
        Ok(val) => {
            if val.is_table() {
                Ok(val)
            } else {
                Err("root TOML value must be a table".to_string())
            }
        }
        Err(first_err) => {
            let deduped = SolarConfig::dedup_toml_sections(content);
            if deduped != content {
                if let Ok(val) = toml::from_str::<Value>(&deduped) {
                    if val.is_table() {
                        return Ok(val);
                    }
                }
            }
            Err(first_err.to_string())
        }
    }
}

/// Recursively merges `overlay` onto `base` (`Table` merges key-by-key; scalars/arrays replace).
pub fn merge_toml_values(base: &mut Value, overlay: Value) {
    match (base, overlay) {
        (Value::Table(base_map), Value::Table(overlay_map)) => {
            for (key, over_val) in overlay_map {
                match base_map.get_mut(&key) {
                    Some(existing) => merge_toml_values(existing, over_val),
                    None => {
                        base_map.insert(key, over_val);
                    }
                }
            }
        }
        (slot, over_val) => *slot = over_val,
    }
}

/// Computes minimal TOML table containing only keys in `target` that differ from `base`.
pub fn compute_toml_delta(base: &Value, target: &Value) -> Value {
    match (base, target) {
        (Value::Table(base_map), Value::Table(target_map)) => {
            let mut out = Map::new();
            for (key, target_val) in target_map {
                match base_map.get(key) {
                    Some(base_val) => {
                        if target_val.is_table() && base_val.is_table() {
                            let sub = compute_toml_delta(base_val, target_val);
                            if let Some(sub_tbl) = sub.as_table() {
                                if !sub_tbl.is_empty() {
                                    out.insert(key.clone(), sub);
                                }
                            }
                        } else if !toml_values_equal(base_val, target_val) {
                            out.insert(key.clone(), target_val.clone());
                        }
                    }
                    None => {
                        if let Some(tbl) = target_val.as_table() {
                            if !tbl.is_empty() {
                                out.insert(key.clone(), target_val.clone());
                            }
                        } else {
                            out.insert(key.clone(), target_val.clone());
                        }
                    }
                }
            }
            Value::Table(out)
        }
        _ => target.clone(),
    }
}

fn toml_values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Float(fa), Value::Float(fb)) => (fa - fb).abs() <= f64::EPSILON || (*fa == *fb),
        (Value::Array(aa), Value::Array(ab)) => {
            aa.len() == ab.len() && aa.iter().zip(ab).all(|(x, y)| toml_values_equal(x, y))
        }
        (Value::Table(ta), Value::Table(tb)) => {
            ta.len() == tb.len()
                && ta
                    .iter()
                    .all(|(k, va)| tb.get(k).is_some_and(|vb| toml_values_equal(va, vb)))
        }
        _ => a == b,
    }
}

/// Formats Layer 3 delta TOML with the canonical schema marker header.
pub fn serialize_user_delta(delta: &Value) -> io::Result<String> {
    let body = match delta.as_table() {
        Some(tbl) if tbl.is_empty() => String::new(),
        _ => toml::to_string_pretty(delta).map_err(io::Error::other)?,
    };
    let mut out = format!("{LAYERED_SCHEMA_HEADER}\n{LAYERED_COMMENT_LINE}\n");
    if !body.is_empty() {
        out.push_str(&body);
        if !out.ends_with('\n') {
            out.push('\n');
        }
    }
    Ok(out)
}

/// Validates and merges a list of optional TOML files in order, recording file status if `log` is provided.
pub(crate) fn apply_layer_file(
    path: &Path,
    acc: &mut Value,
    required_valid_if_exists: bool,
    log: Option<&mut Vec<LayerFileStatus>>,
) -> io::Result<()> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if let Some(v) = log {
                v.push(LayerFileStatus {
                    path: path.display().to_string(),
                    exists: false,
                    valid: true,
                    error: None,
                });
            }
            return Ok(());
        }
        Err(e) => return Err(e),
    };

    if !meta.file_type().is_file() {
        let msg = format!("non-regular config file at {}", path.display());
        if let Some(v) = log {
            v.push(LayerFileStatus {
                path: path.display().to_string(),
                exists: true,
                valid: false,
                error: Some(msg.clone()),
            });
        }
        if required_valid_if_exists {
            return Err(io::Error::new(io::ErrorKind::InvalidData, msg));
        }
        return Ok(());
    }

    match parse_toml_value_file(path) {
        Ok(parsed) => {
            // Also validate schema deserialization when overlaid onto current accumulated config.
            let mut probe = acc.clone();
            merge_toml_values(&mut probe, parsed.clone());
            match probe.clone().try_into::<SolarConfig>() {
                Ok(_) => {
                    *acc = probe;
                    if let Some(v) = log {
                        v.push(LayerFileStatus {
                            path: path.display().to_string(),
                            exists: true,
                            valid: true,
                            error: None,
                        });
                    }
                    Ok(())
                }
                Err(schema_err) => {
                    let msg = schema_err.to_string();
                    if let Some(v) = log {
                        v.push(LayerFileStatus {
                            path: path.display().to_string(),
                            exists: true,
                            valid: false,
                            error: Some(msg.clone()),
                        });
                    }
                    if required_valid_if_exists {
                        Err(io::Error::new(io::ErrorKind::InvalidData, msg))
                    } else {
                        Ok(())
                    }
                }
            }
        }
        Err(err) => {
            let msg = err.to_string();
            if let Some(v) = log {
                v.push(LayerFileStatus {
                    path: path.display().to_string(),
                    exists: true,
                    valid: false,
                    error: Some(msg),
                });
            }
            if required_valid_if_exists {
                Err(err)
            } else {
                Ok(())
            }
        }
    }
}

/// Inspects all 3 tiers (`vendor`, `system`, `user`), returning effective config and user delta.
pub fn inspect_layers(paths: &LayeredConfigPaths) -> io::Result<LayerInspectionReport> {
    let mut base = Value::try_from(SolarConfig::default()).map_err(io::Error::other)?;

    let mut vendor_files = Vec::new();
    apply_layer_file(&paths.vendor_config_toml, &mut base, true, Some(&mut vendor_files))?;

    let mut system_files = Vec::new();
    apply_layer_file(&paths.system_config_toml, &mut base, true, Some(&mut system_files))?;
    for dropin in list_toml_dropins(&paths.system_conf_d)? {
        apply_layer_file(&dropin, &mut base, true, Some(&mut system_files))?;
    }

    let mut effective_val = base.clone();
    let mut user_files = Vec::new();
    apply_layer_file(
        &paths.user_config_toml,
        &mut effective_val,
        true,
        Some(&mut user_files),
    )?;
    for dropin in list_toml_dropins(&paths.user_conf_d)? {
        apply_layer_file(&dropin, &mut effective_val, true, Some(&mut user_files))?;
    }

    let effective_config: SolarConfig = effective_val
        .clone()
        .try_into()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let target_canonical = Value::try_from(&effective_config).map_err(io::Error::other)?;
    let base_cfg: SolarConfig = base
        .try_into()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let base_canonical = Value::try_from(&base_cfg).map_err(io::Error::other)?;
    let delta_toml = compute_toml_delta(&base_canonical, &target_canonical);
    let user_delta = serde_json::to_value(&delta_toml).map_err(io::Error::other)?;

    Ok(LayerInspectionReport {
        schema_version: 1,
        vendor_files,
        system_files,
        user_files,
        effective_config,
        user_delta,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    #[test]
    fn three_tier_precedence_and_minimal_delta_preserve_system_overrides() {
        let tmp = TempDir::new().unwrap();
        let vendor = tmp.path().join("usr/share/solarui/defaults/config.toml");
        let sys_main = tmp.path().join("etc/solarui/config.toml");
        let sys_d = tmp.path().join("etc/solarui/conf.d");
        let user_main = tmp.path().join("home/.config/solarui/config.toml");
        let user_d = tmp.path().join("home/.config/solarui/conf.d");

        fs::create_dir_all(vendor.parent().unwrap()).unwrap();
        fs::create_dir_all(&sys_d).unwrap();
        fs::create_dir_all(&user_d).unwrap();

        fs::write(&vendor, "[performance]\nblur = true\nanimations = true\n").unwrap();
        fs::write(&sys_main, "[display]\nscale = 1.25\n").unwrap();
        fs::write(sys_d.join("10-gpu.toml"), "[performance]\nblur = false\n").unwrap();
        fs::write(sys_d.join("99-ignore.bak"), "[performance]\nblur = true\n").unwrap();
        fs::write(sys_d.join(".hidden.toml"), "[performance]\nblur = true\n").unwrap();

        let paths = LayeredConfigPaths {
            vendor_config_toml: vendor,
            system_config_toml: sys_main,
            system_conf_d: sys_d.clone(),
            user_config_toml: user_main.clone(),
            user_conf_d: user_d,
        };

        // Load inherits Layer 2 admin overrides when no user file exists yet.
        let loaded = SolarConfig::try_load_layered(&paths).unwrap();
        assert!((loaded.display.scale - 1.25).abs() < 1e-6);
        assert!(!loaded.performance.blur);
        assert!(loaded.performance.animations);

        // User edits only taskbar.enabled -> saved user TOML must NOT freeze Layer 2 blur/scale.
        SolarConfig::update_layered(&paths, |c| {
            c.taskbar.enabled = true;
        })
        .unwrap();

        let written = fs::read_to_string(&user_main).unwrap();
        assert!(written.starts_with(LAYERED_SCHEMA_HEADER));
        assert!(written.contains("enabled = true"));
        assert!(!written.contains("scale = 1.25"));
        assert!(!written.contains("blur = false"));

        // Future system update removes 10-gpu.toml -> user automatically gets vendor blur=true back.
        fs::remove_file(sys_d.join("10-gpu.toml")).unwrap();
        let reloaded = SolarConfig::try_load_layered(&paths).unwrap();
        assert!(reloaded.performance.blur);
        assert!(reloaded.taskbar.enabled);

        // Reset user layer removes user overrides while retaining system layer.
        SolarConfig::reset_user_layer(&paths).unwrap();
        let after_reset = SolarConfig::try_load_layered(&paths).unwrap();
        assert!(!after_reset.taskbar.enabled);
        assert!((after_reset.display.scale - 1.25).abs() < 1e-6);

        // Clean empty delta file is valid TOML with 0 keys.
        let reset_txt = fs::read_to_string(&user_main).unwrap();
        assert!(reset_txt.starts_with(LAYERED_SCHEMA_HEADER));
        assert!(toml::from_str::<Value>(&reset_txt).unwrap().as_table().unwrap().is_empty());
    }

    #[test]
    fn list_toml_dropins_ignores_backups_hidden_and_symlinks() {
        let tmp = TempDir::new().unwrap();
        let d = tmp.path().join("conf.d");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("20-b.toml"), "").unwrap();
        fs::write(d.join("10-a.toml"), "").unwrap();
        fs::write(d.join(".hidden.toml"), "").unwrap();
        fs::write(d.join("30-old.toml.rpmnew"), "").unwrap();
        fs::write(d.join("40-old.toml.bak"), "").unwrap();
        fs::write(d.join("50-notes.txt"), "").unwrap();
        let outside = tmp.path().join("outside.toml");
        fs::write(&outside, "").unwrap();
        symlink(&outside, d.join("15-link.toml")).unwrap();

        let files = list_toml_dropins(&d).unwrap();
        let names: Vec<_> = files
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["10-a.toml", "20-b.toml"]);
    }
}
