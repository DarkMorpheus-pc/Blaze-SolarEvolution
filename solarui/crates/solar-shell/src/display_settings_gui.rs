// ==============================================================================
// SolarUI Dynamic Per-Monitor Display Settings & Windows-Style 15s / Esc
// Black-Screen Revert Confirmation Guard (Pure Rust + GTK4 + Cairo + Niri IPC)
// ==============================================================================

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, DrawingArea, DropDown, Entry, EventControllerKey, GestureClick,
    Label, Orientation, Separator, SpinButton, StringList, Switch, Window,
};
use solar_common::i18n::ui_lang;
use solar_common::{t, MonitorOutputConfig, SolarConfig};
use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

const REVERT_COUNTDOWN_SECS: u32 = 15;

#[derive(Clone, Debug)]
pub struct OutputModeEntry {
    pub width: u32,
    pub height: u32,
    pub refresh_mhz: u32,
    pub is_preferred: bool,
}

#[derive(Clone, Debug)]
pub struct OutputDetails {
    pub name: String,
    pub description: String,
    pub resolution: String,
    pub scale: f64,
    pub current_width: u32,
    pub current_height: u32,
    pub current_refresh_mhz: u32,
    pub is_custom_mode: bool,
    pub enabled: bool,
    pub logical_x: i32,
    pub logical_y: i32,
    pub logical_w: u32,
    pub logical_h: u32,
    pub transform: String,
    pub vrr_supported: bool,
    pub vrr_mode: String,
    pub is_primary: bool,
    pub modes: Vec<OutputModeEntry>,
}

/// Snapshot of an output's complete live Niri state used for both applying new settings
/// and restoring the exact pre-change working state on `Esc`, Revert, or 15s timeout.
#[derive(Clone, Debug, PartialEq)]
pub struct OutputLiveSnapshot {
    pub name: String,
    pub enabled: bool,
    pub mode: Option<String>,
    pub custom_mode: bool,
    pub scale: f64,
    pub transform: String,
    pub vrr: String,
    pub position_x: Option<i32>,
    pub position_y: Option<i32>,
    pub primary: bool,
}

impl OutputLiveSnapshot {
    pub fn from_details(d: &OutputDetails) -> Self {
        Self {
            name: d.name.clone(),
            enabled: d.enabled,
            mode: Some(format!(
                "{}x{}@{:.3}",
                d.current_width,
                d.current_height,
                d.current_refresh_mhz as f64 / 1000.0
            )),
            custom_mode: d.is_custom_mode,
            scale: d.scale,
            transform: normalize_transform_kdl(&d.transform).to_string(),
            vrr: normalize_vrr_mode(&d.vrr_mode).to_string(),
            position_x: Some(d.logical_x),
            position_y: Some(d.logical_y),
            primary: d.is_primary,
        }
    }

    pub fn to_config(&self) -> MonitorOutputConfig {
        MonitorOutputConfig {
            name: self.name.clone(),
            scale: self.scale,
            mode: self.mode.clone(),
            custom_mode: self.custom_mode,
            transform: normalize_transform_kdl(&self.transform).to_string(),
            vrr: normalize_vrr_mode(&self.vrr).to_string(),
            position_x: self.position_x,
            position_y: self.position_y,
            enabled: self.enabled,
            primary: self.primary,
        }
    }
}

pub fn normalize_transform_kdl(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "90" | "_90" | "normal90" => "90",
        "180" | "_180" | "normal180" => "180",
        "270" | "_270" | "normal270" => "270",
        "flipped" => "flipped",
        "flipped-90" | "flipped90" => "flipped-90",
        "flipped-180" | "flipped180" => "flipped-180",
        "flipped-270" | "flipped270" => "flipped-270",
        _ => "normal",
    }
}

pub fn normalize_vrr_mode(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "on" | "true" => "on",
        "on-demand" | "ondemand" => "on-demand",
        _ => "off",
    }
}

/// Prevents turning off the last remaining enabled display so users can never lock themselves out.
pub fn can_disable_output(outputs: &[OutputDetails], target_name: &str) -> bool {
    let enabled_others = outputs
        .iter()
        .filter(|o| o.enabled && o.name != target_name)
        .count();
    enabled_others >= 1
}

/// Decides whether switching to Caelestia may auto-apply a uniform display scale.
/// Never overwrites per-monitor user configurations or multi-monitor setups.
pub fn should_auto_apply_caelestia_scale(cfg: &SolarConfig, active_output_count: usize) -> bool {
    if active_output_count > 1 || !cfg.display.outputs.is_empty() {
        return false;
    }
    (cfg.display.scale - 1.0).abs() <= 0.04
}

/// Computes the exact ordered `niri msg output ...` argument vectors needed to apply or revert
/// `target` safely (always turning `on` BEFORE applying mode/scale/transform/position/vrr).
pub fn build_output_niri_commands(target: &OutputLiveSnapshot) -> Vec<Vec<String>> {
    let mut cmds: Vec<Vec<String>> = Vec::new();
    let name = target.name.clone();

    if !target.enabled {
        cmds.push(vec!["msg".into(), "output".into(), name, "off".into()]);
        return cmds;
    }

    cmds.push(vec!["msg".into(), "output".into(), name.clone(), "on".into()]);

    if let Some(ref mode_str) = target.mode {
        if !mode_str.trim().is_empty() {
            let sub = if target.custom_mode {
                "custom-mode"
            } else {
                "mode"
            };
            cmds.push(vec![
                "msg".into(),
                "output".into(),
                name.clone(),
                sub.into(),
                mode_str.clone(),
            ]);
        }
    }

    cmds.push(vec![
        "msg".into(),
        "output".into(),
        name.clone(),
        "scale".into(),
        format!("{:.2}", target.scale.clamp(0.5, 4.0)),
    ]);

    cmds.push(vec![
        "msg".into(),
        "output".into(),
        name.clone(),
        "transform".into(),
        normalize_transform_kdl(&target.transform).into(),
    ]);

    if let (Some(x), Some(y)) = (target.position_x, target.position_y) {
        cmds.push(vec![
            "msg".into(),
            "output".into(),
            name.clone(),
            "position".into(),
            "set".into(),
            x.to_string(),
            y.to_string(),
        ]);
    }

    match normalize_vrr_mode(&target.vrr) {
        "on" => cmds.push(vec![
            "msg".into(),
            "output".into(),
            name,
            "vrr".into(),
            "on".into(),
        ]),
        "on-demand" => cmds.push(vec![
            "msg".into(),
            "output".into(),
            name,
            "vrr".into(),
            "on".into(),
            "--on-demand".into(),
        ]),
        _ => cmds.push(vec![
            "msg".into(),
            "output".into(),
            name,
            "vrr".into(),
            "off".into(),
        ]),
    }

    cmds
}

fn execute_temporary_output_snapshot(
    target: &OutputLiveSnapshot,
    vrr_supported: bool,
) -> anyhow::Result<bool> {
    let mut used_custom_mode = target.custom_mode;
    let cmds = build_output_niri_commands(target);
    for args in cmds {
        if args.get(3).map(|s| s.as_str()) == Some("vrr") && !vrr_supported {
            continue;
        }
        let is_custom_mode_cmd = args.get(3).map(|s| s.as_str()) == Some("custom-mode");
        let out = Command::new("niri").args(&args).output();
        match out {
            Ok(res) if res.status.success() => {}
            _ if is_custom_mode_cmd => {
                let mut fallback_args = args.clone();
                fallback_args[3] = "mode".to_string();
                let retry = Command::new("niri").args(&fallback_args).output()?;
                if !retry.status.success() {
                    anyhow::bail!(
                        "{}",
                        String::from_utf8_lossy(&retry.stderr).trim().to_string()
                    );
                }
                used_custom_mode = false;
            }
            Ok(res) => {
                if args.get(3).map(|s| s.as_str()) == Some("vrr") {
                    continue;
                }
                anyhow::bail!(
                    "{}",
                    String::from_utf8_lossy(&res.stderr).trim().to_string()
                );
            }
            Err(e) => anyhow::bail!("{}", e),
        }
    }
    Ok(used_custom_mode)
}

/// Best-effort full revert: executes EVERY restore command (`on`, `mode`, `scale`, `transform`,
/// `position`, `vrr`) even if one command fails so a single driver quirk can never leave the
/// display half-restored or black.
fn revert_output_snapshot_best_effort(target: &OutputLiveSnapshot, vrr_supported: bool) {
    for args in build_output_niri_commands(target) {
        if args.get(3).map(|s| s.as_str()) == Some("vrr") && !vrr_supported {
            continue;
        }
        let is_custom = args.get(3).map(|s| s.as_str()) == Some("custom-mode");
        let ok = Command::new("niri")
            .args(&args)
            .output()
            .map(|r| r.status.success())
            .unwrap_or(false);
        if !ok && is_custom {
            let mut fb = args.clone();
            fb[3] = "mode".to_string();
            if let Ok(r) = Command::new("niri").args(&fb).output() {
                if !r.status.success() {
                    tracing::warn!(
                        "Display revert fallback {:?} failed: {}",
                        fb,
                        String::from_utf8_lossy(&r.stderr).trim()
                    );
                }
            }
        } else if !ok {
            tracing::warn!("Display revert command {:?} failed; continuing best-effort restore", args);
        }
    }
}

fn strip_kdl_line_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_quotes = false;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if b == b'\\' && in_quotes {
            escaped = true;
            i += 1;
            continue;
        }
        if b == b'"' {
            in_quotes = !in_quotes;
        } else if !in_quotes && b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn count_kdl_braces(code: &str) -> (usize, usize) {
    let mut opens = 0usize;
    let mut closes = 0usize;
    let mut in_quotes = false;
    let mut escaped = false;
    for b in code.bytes() {
        if escaped {
            escaped = false;
            continue;
        }
        if b == b'\\' && in_quotes {
            escaped = true;
            continue;
        }
        if b == b'"' {
            in_quotes = !in_quotes;
        } else if !in_quotes {
            if b == b'{' {
                opens += 1;
            } else if b == b'}' {
                closes += 1;
            }
        }
    }
    (opens, closes)
}

fn build_managed_output_directives(cfg: &MonitorOutputConfig) -> Vec<String> {
    let mut lines = Vec::new();
    if !cfg.enabled {
        lines.push("    off".to_string());
    }
    if let Some(ref mode_str) = cfg.mode {
        if !mode_str.trim().is_empty() {
            if cfg.custom_mode {
                lines.push(format!("    mode \"{}\" custom=true", mode_str));
            } else {
                lines.push(format!("    mode \"{}\"", mode_str));
            }
        }
    }
    lines.push(format!("    scale {:.2}", cfg.scale.clamp(0.5, 4.0)));
    let tr = normalize_transform_kdl(&cfg.transform);
    if tr != "normal" {
        lines.push(format!("    transform \"{}\"", tr));
    }
    if let (Some(x), Some(y)) = (cfg.position_x, cfg.position_y) {
        lines.push(format!("    position x={} y={}", x, y));
    }
    match normalize_vrr_mode(&cfg.vrr) {
        "on" => lines.push("    variable-refresh-rate".to_string()),
        "on-demand" => lines.push("    variable-refresh-rate on-demand=true".to_string()),
        _ => {}
    }
    if cfg.primary && cfg.enabled {
        lines.push("    focus-at-startup".to_string());
    }
    lines
}

fn is_managed_output_directive(code: &str) -> bool {
    const KEYS: [&str; 7] = [
        "off",
        "mode",
        "scale",
        "transform",
        "position",
        "variable-refresh-rate",
        "focus-at-startup",
    ];
    KEYS.iter().any(|k| {
        code == *k
            || code.starts_with(&format!("{} ", k))
            || code.starts_with(&format!("{}\t", k))
    })
}

/// Comment- and brace-safe unified `output "<NAME>" { ... }` KDL rewriter.
/// Preserves custom nested directives (e.g. `hot-corners`, `backdrop-color`) while updating
/// managed display directives (`off`, `mode`, `scale`, `transform`, `position`, `vrr`, `focus-at-startup`).
/// When `cfg.primary == true`, also strips stale `focus-at-startup` from sibling output blocks.
pub fn rewrite_niri_kdl_output_block(content: &str, cfg: &MonitorOutputConfig) -> String {
    let mut new_lines = Vec::new();
    let mut in_any_output = false;
    let mut in_target_output = false;
    let mut brace_depth: usize = 0;
    let mut replaced_in_existing = false;
    let mut target_header_line = String::new();
    let mut preserved_inner_lines: Vec<String> = Vec::new();
    let target_header = format!("output \"{}\"", cfg.name);
    let managed = build_managed_output_directives(cfg);

    for line in content.lines() {
        let code = strip_kdl_line_comment(line).trim();
        if !in_any_output {
            if code.starts_with("output \"") && code.ends_with('{') {
                in_any_output = true;
                brace_depth = 1;
                let is_target = code.strip_prefix(&target_header).is_some_and(|rest| {
                    let boundary = rest.is_empty()
                        || rest.starts_with(char::is_whitespace)
                        || rest.starts_with('{');
                    boundary && rest.trim() == "{"
                });
                if is_target {
                    in_target_output = true;
                    target_header_line = line.to_string();
                    preserved_inner_lines.clear();
                    continue;
                }
                new_lines.push(line.to_string());
                continue;
            }
            new_lines.push(line.to_string());
            continue;
        }

        let (opens, closes) = count_kdl_braces(code);
        let depth_before = brace_depth;
        brace_depth = brace_depth.saturating_add(opens).saturating_sub(closes);

        if in_target_output {
            if brace_depth == 0 {
                in_target_output = false;
                in_any_output = false;
                if !replaced_in_existing {
                    new_lines.push(target_header_line.clone());
                    for d in &managed {
                        new_lines.push(d.clone());
                    }
                    for inner in &preserved_inner_lines {
                        new_lines.push(inner.clone());
                    }
                    new_lines.push(line.to_string());
                    replaced_in_existing = true;
                }
            } else {
                let is_managed_top =
                    depth_before == 1 && opens == 0 && closes == 0 && is_managed_output_directive(code);
                if !is_managed_top {
                    preserved_inner_lines.push(line.to_string());
                }
            }
        } else {
            if brace_depth == 0 {
                in_any_output = false;
            }
            // Strip stale `focus-at-startup` from sibling outputs if this output is now primary
            let strip_sibling_primary = cfg.primary
                && cfg.enabled
                && depth_before == 1
                && opens == 0
                && closes == 0
                && code == "focus-at-startup";
            if !strip_sibling_primary {
                new_lines.push(line.to_string());
            }
        }
    }

    if in_target_output && !replaced_in_existing {
        new_lines.push(target_header_line);
        for d in &managed {
            new_lines.push(d.clone());
        }
        for inner in &preserved_inner_lines {
            new_lines.push(inner.clone());
        }
        new_lines.push("}".to_string());
        replaced_in_existing = true;
    }

    if !replaced_in_existing {
        let mut block = format!("\noutput \"{}\" {{\n", cfg.name);
        for d in &managed {
            block.push_str(d);
            block.push('\n');
        }
        block.push('}');
        new_lines.push(block);
    }

    new_lines.join("\n") + "\n"
}

/// Ensures existing user `niri.kdl` files contain a `window-rule { variable-refresh-rate true }`
/// for Blaze GameZone & Steam/gamescope/Proton/Lutris games so Niri's `variable-refresh-rate
/// on-demand=true` actually triggers for games (idempotent).
pub fn ensure_niri_kdl_game_vrr_rules(content: &str) -> String {
    if content.contains("variable-refresh-rate true") {
        return content.to_string();
    }
    let mut out = content.trim_end().to_string();
    out.push_str(
        "\n\n// SolarUI On-Demand VRR Game Rules (auto-synced by Display Settings)\nwindow-rule {\n    match app-id=r#\"^(solar-gamezone|steam_app_.*|gamescope|cs2|dota2|hl2_linux|lutris)$\"#\n    variable-refresh-rate true\n}\n",
    );
    out
}

fn safe_atomic_write_if_regular(path: &std::path::Path, content: &str) {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() || !meta.is_file() {
            tracing::warn!("Refusing to overwrite symlink or non-regular KDL file: {:?}", path);
            return;
        }
    }
    let _ = solar_common::persistence::atomic_write(path, content.as_bytes());
}

fn write_niri_kdl_all_paths(transform: impl Fn(&str) -> String) {
    if let Ok(home) = std::env::var("HOME") {
        let home_pb = PathBuf::from(home);
        let solar_kdl = home_pb.join(".config/solarui/niri.kdl");
        let niri_kdl = home_pb.join(".config/niri/config.kdl");

        if let Ok(content) = std::fs::read_to_string(&solar_kdl) {
            let updated = transform(&content);
            safe_atomic_write_if_regular(&solar_kdl, &updated);
            let is_symlink = std::fs::symlink_metadata(&niri_kdl)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);
            if !is_symlink && niri_kdl.exists() {
                safe_atomic_write_if_regular(&niri_kdl, &updated);
            }
        } else if let Ok(content) = std::fs::read_to_string(&niri_kdl) {
            let updated = transform(&content);
            safe_atomic_write_if_regular(&niri_kdl, &updated);
        }

        let snap_file = home_pb.join(".local/state/solarui/pre-we10x-snapshot.json");
        if snap_file.is_file() {
            if let Ok(bytes) = std::fs::read(&snap_file) {
                if let Ok(mut snap) =
                    serde_json::from_slice::<crate::we10x_profile::PreWe10xSnapshot>(&bytes)
                {
                    if !snap.niri_kdl.trim().is_empty() {
                        snap.niri_kdl = transform(&snap.niri_kdl);
                        if let Ok(out_bytes) = serde_json::to_vec_pretty(&snap) {
                            let _ = solar_common::persistence::atomic_write(&snap_file, &out_bytes);
                        }
                    }
                }
            }
        }
    }
}

fn persist_confirmed_output(snap: &OutputLiveSnapshot) {
    let out_cfg = snap.to_config();
    let need_vrr_rules = normalize_vrr_mode(&out_cfg.vrr) == "on-demand";

    let cfg_clone = out_cfg.clone();
    write_niri_kdl_all_paths(|content| {
        let mut updated = rewrite_niri_kdl_output_block(content, &cfg_clone);
        if need_vrr_rules {
            updated = ensure_niri_kdl_game_vrr_rules(&updated);
        }
        updated
    });

    if out_cfg.primary && out_cfg.enabled {
        let _ = Command::new("niri")
            .args(["msg", "action", "focus-monitor", &out_cfg.name])
            .status();
    }

    let mut cfg = SolarConfig::load();
    if out_cfg.primary && out_cfg.enabled {
        for o in &mut cfg.display.outputs {
            if o.name != out_cfg.name {
                o.primary = false;
            }
        }
    }
    if let Some(pos) = cfg.display.outputs.iter().position(|o| o.name == out_cfg.name) {
        cfg.display.outputs[pos] = out_cfg;
    } else {
        cfg.display.outputs.push(out_cfg);
    }
    let _ = cfg.save();
}

pub fn get_detected_outputs() -> Vec<OutputDetails> {
    let mut outputs = Vec::new();
    let cfg = SolarConfig::load();

    if let Ok(out) = Command::new("niri").args(["msg", "--json", "outputs"]).output() {
        if out.status.success() {
            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                if let Some(obj) = val.as_object() {
                    for (name, data) in obj {
                        let make = data.get("make").and_then(|v| v.as_str()).unwrap_or("");
                        let model = data.get("model").and_then(|v| v.as_str()).unwrap_or("");
                        let desc = if !make.is_empty() || !model.is_empty() {
                            format!("{} {}", make, model).trim().to_string()
                        } else {
                            t("Dahili veya harici ekran", "Built-in or external display").to_string()
                        };

                        let mut parsed_modes = Vec::new();
                        let mut cur_w: u32 = 1920;
                        let mut cur_h: u32 = 1080;
                        let mut cur_mhz: u32 = 60_000;
                        let mut res_str = "1920×1080 @ 60.00 Hz".to_string();

                        if let Some(modes) = data.get("modes").and_then(|v| v.as_array()) {
                            for m in modes {
                                let w = m.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                                let h = m.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                                let rr =
                                    m.get("refresh_rate").and_then(|v| v.as_u64()).unwrap_or(60_000)
                                        as u32;
                                let pref = m
                                    .get("is_preferred")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(false);
                                if w > 0 && h > 0 {
                                    parsed_modes.push(OutputModeEntry {
                                        width: w,
                                        height: h,
                                        refresh_mhz: rr,
                                        is_preferred: pref,
                                    });
                                }
                            }
                            let cur_idx = data
                                .get("current_mode")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0) as usize;
                            if let Some(m) = modes.get(cur_idx).or_else(|| modes.first()) {
                                cur_w = m.get("width").and_then(|v| v.as_u64()).unwrap_or(1920) as u32;
                                cur_h = m.get("height").and_then(|v| v.as_u64()).unwrap_or(1080) as u32;
                                cur_mhz = m
                                    .get("refresh_rate")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(60_000) as u32;
                                res_str = format!(
                                    "{}×{} @ {:.2} Hz",
                                    cur_w,
                                    cur_h,
                                    cur_mhz as f64 / 1000.0
                                );
                            }
                        }

                        let saved = cfg.display.outputs.iter().find(|o| o.name == *name);
                        let logical = data.get("logical").filter(|v| v.is_object());
                        let enabled = logical.is_some();
                        let logical_scale = logical
                            .and_then(|l| l.get("scale"))
                            .and_then(|v| v.as_f64());
                        let cur_scale = logical_scale
                            .or_else(|| saved.map(|o| o.scale))
                            .unwrap_or(cfg.display.scale);
                        let lx = logical
                            .and_then(|l| l.get("x"))
                            .and_then(|v| v.as_i64())
                            .map(|v| v as i32)
                            .or_else(|| saved.and_then(|o| o.position_x))
                            .unwrap_or(0);
                        let ly = logical
                            .and_then(|l| l.get("y"))
                            .and_then(|v| v.as_i64())
                            .map(|v| v as i32)
                            .or_else(|| saved.and_then(|o| o.position_y))
                            .unwrap_or(0);
                        let lw = logical
                            .and_then(|l| l.get("width"))
                            .and_then(|v| v.as_u64())
                            .map(|v| v as u32)
                            .unwrap_or(((cur_w as f64) / cur_scale.max(0.5)).round() as u32);
                        let lh = logical
                            .and_then(|l| l.get("height"))
                            .and_then(|v| v.as_u64())
                            .map(|v| v as u32)
                            .unwrap_or(((cur_h as f64) / cur_scale.max(0.5)).round() as u32);
                        let transform = logical
                            .and_then(|l| l.get("transform"))
                            .and_then(|v| v.as_str())
                            .map(|s| normalize_transform_kdl(s).to_string())
                            .or_else(|| saved.map(|o| normalize_transform_kdl(&o.transform).to_string()))
                            .unwrap_or_else(|| "normal".to_string());
                        let vrr_supported = data
                            .get("vrr_supported")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        let vrr_enabled = data
                            .get("vrr_enabled")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        let vrr_mode = saved
                            .map(|o| normalize_vrr_mode(&o.vrr).to_string())
                            .unwrap_or_else(|| if vrr_enabled { "on".into() } else { "off".into() });
                        let is_custom_mode = data
                            .get("is_custom_mode")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        let is_primary = saved.map(|o| o.primary).unwrap_or(false);

                        outputs.push(OutputDetails {
                            name: name.clone(),
                            description: desc,
                            resolution: res_str,
                            scale: cur_scale,
                            current_width: cur_w,
                            current_height: cur_h,
                            current_refresh_mhz: cur_mhz,
                            is_custom_mode,
                            enabled,
                            logical_x: lx,
                            logical_y: ly,
                            logical_w: lw.max(320),
                            logical_h: lh.max(240),
                            transform,
                            vrr_supported,
                            vrr_mode,
                            is_primary,
                            modes: parsed_modes,
                        });
                    }
                }
            }
        }
    }

    outputs.sort_by(|a, b| a.logical_x.cmp(&b.logical_x).then(a.name.cmp(&b.name)));

    if outputs.is_empty() {
        outputs.push(OutputDetails {
            name: "Virtual-1".to_string(),
            description: t("Sanal ekran", "Virtual display").to_string(),
            resolution: "1920×1080 @ 60.00 Hz".to_string(),
            scale: cfg.display.scale,
            current_width: 1920,
            current_height: 1080,
            current_refresh_mhz: 60_000,
            is_custom_mode: false,
            enabled: true,
            logical_x: 0,
            logical_y: 0,
            logical_w: 1920,
            logical_h: 1080,
            transform: "normal".to_string(),
            vrr_supported: false,
            vrr_mode: "off".to_string(),
            is_primary: true,
            modes: vec![OutputModeEntry {
                width: 1920,
                height: 1080,
                refresh_mhz: 60_000,
                is_preferred: true,
            }],
        });
    } else if !outputs.iter().any(|o| o.is_primary) {
        if let Some(first_on) = outputs.iter_mut().find(|o| o.enabled) {
            first_on.is_primary = true;
        }
    }

    outputs
}

/// Computes logical `(width, height)` after rotation and scaling so directional placement
/// aligns mixed landscape (1920x1080) and vertical (1080x1920) displays edge-to-edge.
pub fn effective_logical_dims(w: u32, h: u32, scale: f64, transform: &str) -> (i32, i32) {
    let sc = scale.clamp(0.5, 4.0);
    let (rw, rh) = match normalize_transform_kdl(transform) {
        "90" | "270" | "flipped-90" | "flipped-270" => (h, w),
        _ => (w, h),
    };
    (
        ((rw as f64) / sc).round().max(320.0) as i32,
        ((rh as f64) / sc).round().max(240.0) as i32,
    )
}

fn draw_rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI * 0.5, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI * 0.5);
    cr.arc(x + r, y + h - r, r, PI * 0.5, PI);
    cr.arc(x + r, y + r, r, PI, PI * 1.5);
    cr.close_path();
}

/// Launches the Windows-style keyboard-focused confirmation dialog after temporary live apply.
/// Default focus is on "Revert (Esc)" so pressing Esc, Enter blindly on a black screen, closing
/// the dialog, or letting the 15s timer expire automatically restores `previous`.
fn show_revert_confirmation_dialog(
    anchor_widget: &impl IsA<gtk4::Widget>,
    previous: OutputLiveSnapshot,
    proposed: OutputLiveSnapshot,
    vrr_supported: bool,
    on_done: Rc<dyn Fn(bool, String)>,
) {
    let dlg = Window::builder()
        .title(t("Ekran değişikliklerini koru?", "Keep display changes?"))
        .modal(true)
        .resizable(false)
        .default_width(450)
        .build();
    if let Some(root_win) = anchor_widget
        .root()
        .and_then(|r| r.downcast::<Window>().ok())
    {
        dlg.set_transient_for(Some(&root_win));
    }

    let root_box = GtkBox::new(Orientation::Vertical, 14);
    root_box.set_margin_top(20);
    root_box.set_margin_bottom(20);
    root_box.set_margin_start(22);
    root_box.set_margin_end(22);

    let hdr = Label::new(Some(t(
        "Bu ekran ayarlarını korumak istiyor musunuz?",
        "Do you want to keep these display settings?",
    )));
    hdr.add_css_class("section-title");
    hdr.set_halign(Align::Start);
    hdr.set_wrap(true);
    root_box.append(&hdr);

    let detail_txt = if ui_lang().is_en() {
        format!(
            "Monitor: {} · Mode: {} · Scale: {:.2}x · Rotation: {}",
            proposed.name,
            proposed.mode.as_deref().unwrap_or("auto"),
            proposed.scale,
            proposed.transform
        )
    } else {
        format!(
            "Monitör: {} · Mod: {} · Ölçek: {:.2}x · Döndürme: {}",
            proposed.name,
            proposed.mode.as_deref().unwrap_or("otomatik"),
            proposed.scale,
            proposed.transform
        )
    };
    let detail_lbl = Label::new(Some(&detail_txt));
    detail_lbl.add_css_class("setting-subtext");
    detail_lbl.set_halign(Align::Start);
    detail_lbl.set_wrap(true);
    root_box.append(&detail_lbl);

    let countdown_lbl = Label::new(None);
    countdown_lbl.add_css_class("status-text-warn");
    countdown_lbl.set_halign(Align::Start);
    countdown_lbl.set_wrap(true);
    let fmt_countdown = |secs: u32| -> String {
        if ui_lang().is_en() {
            format!(
                "Reverting automatically in {}s — press Esc to revert immediately.",
                secs
            )
        } else {
            format!(
                "{} saniye içinde eski ayarlara otomatik dönülecek — hemen geri almak için Esc'ye basın.",
                secs
            )
        }
    };
    countdown_lbl.set_text(&fmt_countdown(REVERT_COUNTDOWN_SECS));
    root_box.append(&countdown_lbl);

    let btn_row = GtkBox::new(Orientation::Horizontal, 10);
    btn_row.set_halign(Align::End);
    btn_row.set_margin_top(6);

    let revert_btn = Button::with_label(t("Değişiklikleri geri al (Esc)", "Revert changes (Esc)"));
    revert_btn.add_css_class("secondary-btn");

    let keep_btn = Button::with_label(t("Değişiklikleri koru", "Keep changes"));
    keep_btn.add_css_class("action-btn");

    btn_row.append(&revert_btn);
    btn_row.append(&keep_btn);
    root_box.append(&btn_row);
    dlg.set_child(Some(&root_box));

    let settled = Rc::new(Cell::new(false));
    let remaining = Rc::new(Cell::new(REVERT_COUNTDOWN_SECS));

    let do_revert: Rc<dyn Fn()> = {
        let settled = settled.clone();
        let prev = previous.clone();
        let dlg_r = dlg.clone();
        let done_r = on_done.clone();
        Rc::new(move || {
            if settled.replace(true) {
                return;
            }
            revert_output_snapshot_best_effort(&prev, vrr_supported);
            dlg_r.close();
            done_r(
                false,
                t(
                    "Önceki çalışan ekran ayarlarına geri dönüldü",
                    "Reverted to previous working display settings",
                )
                .to_string(),
            );
        })
    };

    let do_keep: Rc<dyn Fn()> = {
        let settled = settled.clone();
        let prop = proposed.clone();
        let dlg_k = dlg.clone();
        let done_k = on_done.clone();
        Rc::new(move || {
            if settled.replace(true) {
                return;
            }
            persist_confirmed_output(&prop);
            dlg_k.close();
            let msg = if ui_lang().is_en() {
                format!("Saved settings for {}", prop.name)
            } else {
                format!("{} ayarları kalıcı olarak kaydedildi", prop.name)
            };
            done_k(true, msg);
        })
    };

    {
        let rev = do_revert.clone();
        revert_btn.connect_clicked(move |_| rev());
    }
    {
        let kp = do_keep.clone();
        keep_btn.connect_clicked(move |_| kp());
    }
    {
        let key_ctrl = EventControllerKey::new();
        let rev = do_revert.clone();
        key_ctrl.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                rev();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        dlg.add_controller(key_ctrl);
    }
    {
        let rev = do_revert.clone();
        let settled_c = settled.clone();
        dlg.connect_close_request(move |_| {
            if !settled_c.get() {
                rev();
            }
            glib::Propagation::Proceed
        });
    }
    {
        let rem = remaining.clone();
        let lbl = countdown_lbl.clone();
        let rev = do_revert.clone();
        let settled_t = settled.clone();
        let dlg_w = dlg.downgrade();
        glib::timeout_add_local(Duration::from_secs(1), move || {
            if settled_t.get() || dlg_w.upgrade().is_none() {
                return glib::ControlFlow::Break;
            }
            let next = rem.get().saturating_sub(1);
            rem.set(next);
            if next == 0 {
                rev();
                return glib::ControlFlow::Break;
            }
            lbl.set_text(&fmt_countdown(next));
            glib::ControlFlow::Continue
        });
    }

    dlg.present();
    // Safe default keyboard focus: blind Enter or Esc on a black screen always reverts!
    revert_btn.grab_focus();
}

pub fn build_display_tab() -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 10);

    let header_row = GtkBox::new(Orientation::Horizontal, 12);
    let hdr_left = GtkBox::new(Orientation::Vertical, 2);
    hdr_left.set_hexpand(true);
    let page_title = Label::new(Some(t("Ekran", "Display")));
    page_title.add_css_class("page-title");
    page_title.set_halign(Align::Start);
    let page_sub = Label::new(Some(t(
        "Her monitör için bağımsız çözünürlük, yenileme hızı, ölçek, döndürme, VRR ve konum ayarlayın",
        "Configure independent resolution, refresh rate, scale, rotation, VRR, and layout per monitor",
    )));
    page_sub.add_css_class("page-subtitle");
    page_sub.set_wrap(true);
    page_sub.set_xalign(0.0);
    page_sub.set_halign(Align::Start);
    hdr_left.append(&page_title);
    hdr_left.append(&page_sub);
    header_row.append(&hdr_left);

    let refresh_btn = Button::with_label(t("Ekranları yenile", "Refresh displays"));
    refresh_btn.add_css_class("secondary-btn");
    refresh_btn.set_valign(Align::Center);
    header_row.append(&refresh_btn);
    tab.append(&header_row);

    let body = GtkBox::new(Orientation::Vertical, 12);
    tab.append(&body);

    let selected_output_name: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let banner_status: Rc<RefCell<Option<(bool, String)>>> = Rc::new(RefCell::new(None));

    let rebuild_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let rebuild_fn: Rc<dyn Fn()> = {
        let body = body.clone();
        let sel_name = selected_output_name.clone();
        let banner = banner_status.clone();
        let rebuild_slot_inner = rebuild_slot.clone();

        Rc::new(move || {
            while let Some(child) = body.first_child() {
                body.remove(&child);
            }

            let outputs = get_detected_outputs();
            let multi_monitor = outputs.len() >= 2;

            // Keep selected monitor valid across hotplug refreshes
            let active_name = {
                let mut guard = sel_name.borrow_mut();
                let still_exists = guard
                    .as_deref()
                    .is_some_and(|n| outputs.iter().any(|o| o.name == n));
                if !still_exists {
                    *guard = outputs.first().map(|o| o.name.clone());
                }
                guard.clone().unwrap_or_else(|| outputs[0].name.clone())
            };

            if let Some((ok, msg)) = banner.borrow().clone() {
                let b_lbl = Label::new(Some(&msg));
                b_lbl.add_css_class(if ok {
                    "status-text-ok"
                } else {
                    "status-text-warn"
                });
                b_lbl.set_halign(Align::Start);
                b_lbl.set_wrap(true);
                body.append(&b_lbl);
            }

            // ── MULTI-MONITOR VISUAL ARRANGEMENT CANVAS + MONITOR SELECTOR (2+ monitors only) ──
            if multi_monitor {
                let arr_sec = GtkBox::new(Orientation::Vertical, 10);
                arr_sec.add_css_class("section-box");

                let arr_title = Label::new(Some(t(
                    "Monitör yerleşimi ve seçimi",
                    "Monitor arrangement & selection",
                )));
                arr_title.add_css_class("section-title");
                arr_title.set_halign(Align::Start);
                arr_sec.append(&arr_title);

                let arr_sub = Label::new(Some(t(
                    "Düzenlemek istediğiniz monitöre tıklayın; tüm ayarlar seçili monitöre bağımsız uygulanır",
                    "Click a monitor to edit its settings independently",
                )));
                arr_sub.add_css_class("setting-subtext");
                arr_sub.set_halign(Align::Start);
                arr_sec.append(&arr_sub);

                // Monitor selector strip (auto-grows with connected monitor count)
                let selector_row = GtkBox::new(Orientation::Horizontal, 8);
                for (idx, out) in outputs.iter().enumerate() {
                    let is_sel = out.name == active_name;
                    let badge = if !out.enabled {
                        t("Kapalı", "Off")
                    } else if out.is_primary {
                        t("Birincil", "Primary")
                    } else {
                        t("Aktif", "Active")
                    };
                    let btn = Button::with_label(&format!(
                        "{}. {} · {}",
                        idx + 1,
                        out.name,
                        badge
                    ));
                    btn.add_css_class(if is_sel { "action-btn" } else { "secondary-btn" });
                    let out_n = out.name.clone();
                    let sel_c = sel_name.clone();
                    let reb_slot = rebuild_slot_inner.clone();
                    btn.connect_clicked(move |_| {
                        *sel_c.borrow_mut() = Some(out_n.clone());
                        if let Some(ref f) = *reb_slot.borrow() {
                            f();
                        }
                    });
                    selector_row.append(&btn);
                }
                arr_sec.append(&selector_row);

                // Interactive Cairo visual monitor map
                let map_area = DrawingArea::new();
                map_area.set_content_height(175);
                map_area.set_hexpand(true);

                let hit_rects: Rc<RefCell<Vec<(String, f64, f64, f64, f64)>>> =
                    Rc::new(RefCell::new(Vec::new()));

                {
                    let outs_draw = outputs.clone();
                    let sel_draw = active_name.clone();
                    let hits_draw = hit_rects.clone();
                    map_area.set_draw_func(move |_, cr, width, height| {
                        let cw = width as f64;
                        let ch = height as f64;
                        draw_rounded_rect(cr, 1.0, 1.0, cw - 2.0, ch - 2.0, 14.0);
                        cr.set_source_rgba(0.08, 0.11, 0.19, 0.55);
                        let _ = cr.fill_preserve();
                        cr.set_source_rgba(0.45, 0.62, 0.88, 0.22);
                        cr.set_line_width(1.0);
                        let _ = cr.stroke();

                        let mut min_x = f64::INFINITY;
                        let mut min_y = f64::INFINITY;
                        let mut max_x = f64::NEG_INFINITY;
                        let mut max_y = f64::NEG_INFINITY;
                        let mut boxes = Vec::new();
                        let mut next_fallback_x = 0.0;
                        for o in &outs_draw {
                            let (ew, eh) = effective_logical_dims(
                                o.current_width,
                                o.current_height,
                                o.scale,
                                &o.transform,
                            );
                            let x = if o.enabled {
                                o.logical_x as f64
                            } else {
                                next_fallback_x
                            };
                            let y = if o.enabled { o.logical_y as f64 } else { 0.0 };
                            let w = ew as f64;
                            let h = eh as f64;
                            next_fallback_x = next_fallback_x.max(x + w + 80.0);
                            min_x = min_x.min(x);
                            min_y = min_y.min(y);
                            max_x = max_x.max(x + w);
                            max_y = max_y.max(y + h);
                            boxes.push((o.clone(), x, y, w, h));
                        }
                        let span_w = (max_x - min_x).max(640.0);
                        let span_h = (max_y - min_y).max(360.0);
                        let pad = 20.0;
                        let scale = ((cw - pad * 2.0) / span_w)
                            .min((ch - pad * 2.0) / span_h)
                            .max(0.01);
                        let draw_w = span_w * scale;
                        let draw_h = span_h * scale;
                        let off_x = (cw - draw_w) * 0.5 - min_x * scale;
                        let off_y = (ch - draw_h) * 0.5 - min_y * scale;

                        let mut hits = hits_draw.borrow_mut();
                        hits.clear();

                        for (idx, (o, x, y, w, h)) in boxes.iter().enumerate() {
                            let rx = off_x + x * scale + 3.0;
                            let ry = off_y + y * scale + 3.0;
                            let rw = (w * scale - 6.0).max(58.0);
                            let rh = (h * scale - 6.0).max(42.0);
                            hits.push((o.name.clone(), rx, ry, rw, rh));

                            let is_sel = o.name == sel_draw;
                            draw_rounded_rect(cr, rx, ry, rw, rh, 10.0);
                            if !o.enabled {
                                cr.set_source_rgba(0.18, 0.20, 0.26, 0.55);
                            } else if is_sel {
                                cr.set_source_rgba(0.13, 0.45, 0.88, 0.82);
                            } else {
                                cr.set_source_rgba(0.16, 0.23, 0.36, 0.78);
                            }
                            let _ = cr.fill_preserve();

                            if is_sel {
                                cr.set_source_rgba(0.54, 0.82, 1.0, 0.98);
                                cr.set_line_width(2.2);
                            } else {
                                cr.set_source_rgba(0.65, 0.74, 0.88, 0.38);
                                cr.set_line_width(1.2);
                            }
                            let _ = cr.stroke();

                            cr.set_source_rgba(0.97, 0.98, 1.0, if o.enabled { 0.98 } else { 0.55 });
                            cr.select_font_face(
                                "DM Sans",
                                cairo::FontSlant::Normal,
                                cairo::FontWeight::Bold,
                            );
                            cr.set_font_size(12.5);
                            let title_txt = if o.is_primary {
                                format!("{}. {} · {}", idx + 1, o.name, t("Birincil", "Primary"))
                            } else {
                                format!("{}. {}", idx + 1, o.name)
                            };
                            cr.move_to(rx + 10.0, ry + 20.0);
                            let _ = cr.show_text(&title_txt);

                            cr.select_font_face(
                                "DM Sans",
                                cairo::FontSlant::Normal,
                                cairo::FontWeight::Normal,
                            );
                            cr.set_font_size(10.5);
                            cr.set_source_rgba(0.84, 0.90, 0.98, if o.enabled { 0.86 } else { 0.50 });
                            let sub_txt = if !o.enabled {
                                t("Devre dışı", "Disabled").to_string()
                            } else {
                                format!(
                                    "{}×{} · {:.0}Hz · {:.2}x",
                                    o.current_width,
                                    o.current_height,
                                    o.current_refresh_mhz as f64 / 1000.0,
                                    o.scale
                                )
                            };
                            cr.move_to(rx + 10.0, ry + 36.0);
                            let _ = cr.show_text(&sub_txt);
                        }
                    });
                }

                {
                    let click = GestureClick::new();
                    let hits_c = hit_rects.clone();
                    let sel_c = sel_name.clone();
                    let reb_slot = rebuild_slot_inner.clone();
                    click.connect_pressed(move |_, _, x, y| {
                        let picked = hits_c.borrow().iter().find_map(|(n, rx, ry, rw, rh)| {
                            (x >= *rx && x <= *rx + *rw && y >= *ry && y <= *ry + *rh)
                                .then(|| n.clone())
                        });
                        if let Some(name) = picked {
                            *sel_c.borrow_mut() = Some(name);
                            if let Some(ref f) = *reb_slot.borrow() {
                                f();
                            }
                        }
                    });
                    map_area.add_controller(click);
                }

                arr_sec.append(&map_area);
                body.append(&arr_sec);
            }

            // ── SELECTED MONITOR INDEPENDENT EDITOR CARD ─────────────────────────
            let out = outputs
                .iter()
                .find(|o| o.name == active_name)
                .cloned()
                .unwrap_or_else(|| outputs[0].clone());

            let mon_card = GtkBox::new(Orientation::Vertical, 12);
            mon_card.add_css_class("section-box");

            let mon_header = GtkBox::new(Orientation::Horizontal, 10);
            let mon_icon = gtk4::Image::from_icon_name("video-display-symbolic");
            mon_icon.set_pixel_size(22);
            mon_header.append(&mon_icon);

            let info_box = GtkBox::new(Orientation::Vertical, 2);
            info_box.set_hexpand(true);
            let name_lbl = Label::new(Some(&format!("{} ({})", out.name, out.description)));
            name_lbl.add_css_class("section-title");
            name_lbl.set_halign(Align::Start);
            info_box.append(&name_lbl);

            let meta_str = if ui_lang().is_en() {
                format!(
                    "Active: {} · Scale: {:.2}x · Rotation: {} · Position: ({}, {})",
                    out.resolution, out.scale, out.transform, out.logical_x, out.logical_y
                )
            } else {
                format!(
                    "Etkin: {} · Ölçek: {:.2}x · Döndürme: {} · Konum: ({}, {})",
                    out.resolution, out.scale, out.transform, out.logical_x, out.logical_y
                )
            };
            let meta_lbl = Label::new(Some(&meta_str));
            meta_lbl.add_css_class("setting-subtext");
            meta_lbl.set_halign(Align::Start);
            info_box.append(&meta_lbl);
            mon_header.append(&info_box);
            mon_card.append(&mon_header);

            // Multi-monitor switches: Enable/Disable (with last-active guard) & Primary Display
            let enable_sw = Switch::new();
            enable_sw.set_active(out.enabled);
            let primary_sw = Switch::new();
            primary_sw.set_active(out.is_primary);

            if multi_monitor {
                let power_row = GtkBox::new(Orientation::Horizontal, 12);
                let l_en = Label::new(Some(t("Ekran etkin", "Display enabled")));
                l_en.add_css_class("setting-label");
                l_en.set_hexpand(true);
                l_en.set_halign(Align::Start);
                if out.enabled && !can_disable_output(&outputs, &out.name) {
                    enable_sw.set_sensitive(false);
                    enable_sw.set_tooltip_text(Some(t(
                        "Son açık ekran kapatılamaz",
                        "Cannot disable the only active display",
                    )));
                }
                power_row.append(&l_en);
                power_row.append(&enable_sw);
                mon_card.append(&power_row);

                let prim_row = GtkBox::new(Orientation::Horizontal, 12);
                let l_pr = Label::new(Some(t(
                    "Birincil ekran (başlangıç odağı)",
                    "Primary display (focus at startup)",
                )));
                l_pr.add_css_class("setting-label");
                l_pr.set_hexpand(true);
                l_pr.set_halign(Align::Start);
                prim_row.append(&l_pr);
                prim_row.append(&primary_sw);
                mon_card.append(&prim_row);
                mon_card.append(&Separator::new(Orientation::Horizontal));
            }

            // Resolution & Refresh Rate dropdowns
            let common_resolutions: [(u32, u32); 11] = [
                (3840, 2160),
                (2560, 1440),
                (1920, 1200),
                (1920, 1080),
                (1680, 1050),
                (1600, 900),
                (1440, 900),
                (1366, 768),
                (1280, 800),
                (1280, 720),
                (1024, 768),
            ];
            let common_hz: [u32; 7] = [60_000, 75_000, 90_000, 120_000, 144_000, 165_000, 240_000];

            let mut res_items: Vec<(u32, u32, bool)> = Vec::new();
            for m in &out.modes {
                if !res_items.iter().any(|(w, h, _)| *w == m.width && *h == m.height) {
                    res_items.push((m.width, m.height, true));
                }
            }
            if !res_items
                .iter()
                .any(|(w, h, _)| *w == out.current_width && *h == out.current_height)
            {
                res_items.push((out.current_width, out.current_height, true));
            }
            for (cw, ch) in common_resolutions {
                if !res_items.iter().any(|(w, h, _)| *w == cw && *h == ch) {
                    res_items.push((cw, ch, false));
                }
            }
            res_items.sort_by(|a, b| (b.0 as u64 * b.1 as u64).cmp(&(a.0 as u64 * a.1 as u64)));

            let res_labels: Vec<String> = res_items
                .iter()
                .map(|(w, h, is_hw)| {
                    format!(
                        "{} × {} ({})",
                        w,
                        h,
                        if *is_hw {
                            t("donanım", "hardware")
                        } else {
                            t("özel", "custom")
                        }
                    )
                })
                .collect();
            let res_refs: Vec<&str> = res_labels.iter().map(|s| s.as_str()).collect();
            let res_dd = DropDown::new(Some(StringList::new(&res_refs)), None::<gtk4::Expression>);
            res_dd.set_hexpand(true);
            let init_res_idx = res_items
                .iter()
                .position(|(w, h, _)| *w == out.current_width && *h == out.current_height)
                .unwrap_or(0);
            res_dd.set_selected(init_res_idx as u32);

            let hw_modes = out.modes.clone();
            let build_hz_options = move |w: u32, h: u32| -> Vec<(u32, bool)> {
                let mut list: Vec<(u32, bool)> = Vec::new();
                for m in &hw_modes {
                    if m.width == w
                        && m.height == h
                        && !list
                            .iter()
                            .any(|(r, _)| (*r as i64 - m.refresh_mhz as i64).abs() < 50)
                    {
                        list.push((m.refresh_mhz, true));
                    }
                }
                for chz in common_hz {
                    if !list.iter().any(|(r, _)| (*r as i64 - chz as i64).abs() < 600) {
                        list.push((chz, false));
                    }
                }
                list.sort_by(|a, b| b.0.cmp(&a.0));
                list
            };

            let init_pair = res_items
                .get(init_res_idx)
                .copied()
                .unwrap_or((1920, 1080, true));
            let init_hz_opts = build_hz_options(init_pair.0, init_pair.1);
            let hz_state: Rc<RefCell<Vec<(u32, bool)>>> = Rc::new(RefCell::new(init_hz_opts.clone()));
            let hz_labels_init: Vec<String> = init_hz_opts
                .iter()
                .map(|(mhz, is_hw)| {
                    format!(
                        "{:.2} Hz ({})",
                        *mhz as f64 / 1000.0,
                        if *is_hw {
                            t("donanım", "hardware")
                        } else {
                            t("özel", "custom")
                        }
                    )
                })
                .collect();
            let hz_refs_init: Vec<&str> = hz_labels_init.iter().map(|s| s.as_str()).collect();
            let hz_dd = DropDown::new(Some(StringList::new(&hz_refs_init)), None::<gtk4::Expression>);
            hz_dd.set_hexpand(true);
            let init_hz_idx = init_hz_opts
                .iter()
                .position(|(mhz, _)| (*mhz as i64 - out.current_refresh_mhz as i64).abs() < 600)
                .unwrap_or(0);
            hz_dd.set_selected(init_hz_idx as u32);

            let res_items_rc = Rc::new(res_items);
            {
                let res_for_hz = res_items_rc.clone();
                let hz_dd_ref = hz_dd.clone();
                let hz_state_ref = hz_state.clone();
                let build_hz_cb = build_hz_options.clone();
                let pref_mhz = out.current_refresh_mhz;
                res_dd.connect_selected_notify(move |dd| {
                    let idx = dd.selected() as usize;
                    let (w, h, _) = res_for_hz.get(idx).copied().unwrap_or((1920, 1080, true));
                    let next_opts = build_hz_cb(w, h);
                    let labels: Vec<String> = next_opts
                        .iter()
                        .map(|(mhz, is_hw)| {
                            format!(
                                "{:.2} Hz ({})",
                                *mhz as f64 / 1000.0,
                                if *is_hw {
                                    t("donanım", "hardware")
                                } else {
                                    t("özel", "custom")
                                }
                            )
                        })
                        .collect();
                    let refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
                    hz_dd_ref.set_model(Some(&StringList::new(&refs)));
                    let best_idx = next_opts
                        .iter()
                        .position(|(mhz, _)| (*mhz as i64 - pref_mhz as i64).abs() < 600)
                        .unwrap_or(0);
                    *hz_state_ref.borrow_mut() = next_opts;
                    hz_dd_ref.set_selected(best_idx as u32);
                });
            }

            let row_mode = GtkBox::new(Orientation::Horizontal, 10);
            let l_res = Label::new(Some(t("Çözünürlük", "Resolution")));
            l_res.add_css_class("setting-label");
            row_mode.append(&l_res);
            row_mode.append(&res_dd);
            let l_hz = Label::new(Some(t("Yenileme (Hz)", "Refresh (Hz)")));
            l_hz.add_css_class("setting-label");
            l_hz.set_margin_start(8);
            row_mode.append(&l_hz);
            row_mode.append(&hz_dd);
            mon_card.append(&row_mode);

            // Scale & Rotation row (preserving custom non-preset scale & all 8 Niri transforms!)
            let mut scale_entries: Vec<(f64, String)> = vec![
                (0.75, t("0.75x (%75, kompakt)", "0.75x (75%, compact)").to_string()),
                (0.85, t("0.85x (%85)", "0.85x (85%)").to_string()),
                (1.00, t("1.00x (%100, varsayılan)", "1.00x (100%, default)").to_string()),
                (1.25, t("1.25x (%125)", "1.25x (125%)").to_string()),
                (1.50, t("1.50x (%150, 2K)", "1.50x (150%, 2K)").to_string()),
                (1.75, t("1.75x (%175)", "1.75x (175%)").to_string()),
                (2.00, t("2.00x (%200, 4K)", "2.00x (200%, 4K)").to_string()),
            ];
            let mut sc_idx = scale_entries
                .iter()
                .position(|(v, _)| (out.scale - *v).abs() < 0.02);
            if sc_idx.is_none() {
                let custom_lbl = format!("{:.2}x ({})", out.scale, t("mevcut", "current"));
                scale_entries.push((out.scale, custom_lbl));
                sc_idx = Some(scale_entries.len() - 1);
            }
            let scale_label_refs: Vec<&str> = scale_entries.iter().map(|(_, s)| s.as_str()).collect();
            let scale_values_rc: Rc<Vec<f64>> =
                Rc::new(scale_entries.iter().map(|(v, _)| *v).collect());
            let scale_dd =
                DropDown::new(Some(StringList::new(&scale_label_refs)), None::<gtk4::Expression>);
            scale_dd.set_hexpand(true);
            scale_dd.set_selected(sc_idx.unwrap_or(2) as u32);

            let rot_labels = [
                t("0° Normal (Yatay)", "0° Normal (Landscape)"),
                t("90° Dikey (Saat yönü)", "90° Portrait (Clockwise)"),
                t("180° Ters Yatay", "180° Inverted Landscape"),
                t("270° Dikey (Saat yönü tersi)", "270° Portrait (Counter-CW)"),
                t("Yatay Çevrilmiş", "Flipped"),
                t("90° Çevrilmiş", "Flipped 90°"),
                t("180° Çevrilmiş", "Flipped 180°"),
                t("270° Çevrilmiş", "Flipped 270°"),
            ];
            let rot_values = [
                "normal",
                "90",
                "180",
                "270",
                "flipped",
                "flipped-90",
                "flipped-180",
                "flipped-270",
            ];
            let rot_dd = DropDown::new(Some(StringList::new(&rot_labels)), None::<gtk4::Expression>);
            rot_dd.set_hexpand(true);
            let cur_tr = normalize_transform_kdl(&out.transform);
            let init_rot_idx = rot_values.iter().position(|&v| v == cur_tr).unwrap_or(0);
            rot_dd.set_selected(init_rot_idx as u32);

            let row_sc_rot = GtkBox::new(Orientation::Horizontal, 10);
            let l_sc = Label::new(Some(t("Ölçek", "Scale")));
            l_sc.add_css_class("setting-label");
            row_sc_rot.append(&l_sc);
            row_sc_rot.append(&scale_dd);
            let l_rot = Label::new(Some(t("Döndürme", "Rotation")));
            l_rot.add_css_class("setting-label");
            l_rot.set_margin_start(8);
            row_sc_rot.append(&l_rot);
            row_sc_rot.append(&rot_dd);
            mon_card.append(&row_sc_rot);

            // VRR row
            let vrr_labels = [
                t("Kapalı", "Off"),
                t("Açık (Her zaman)", "On (Always)"),
                t("İsteğe bağlı (Oyunlar)", "On-Demand (Games)"),
            ];
            let vrr_values = ["off", "on", "on-demand"];
            let vrr_dd = DropDown::new(Some(StringList::new(&vrr_labels)), None::<gtk4::Expression>);
            vrr_dd.set_hexpand(true);
            let cur_vrr = normalize_vrr_mode(&out.vrr_mode);
            let init_vrr_idx = vrr_values.iter().position(|&v| v == cur_vrr).unwrap_or(0);
            vrr_dd.set_selected(init_vrr_idx as u32);
            if !out.vrr_supported {
                vrr_dd.set_sensitive(false);
                vrr_dd.set_tooltip_text(Some(t(
                    "Bu monitör/kablo değişken yenileme hızını (VRR / FreeSync / G-Sync) raporlamıyor",
                    "This monitor/cable does not advertise Variable Refresh Rate (VRR)",
                )));
            }

            let row_vrr = GtkBox::new(Orientation::Horizontal, 10);
            let l_vrr = Label::new(Some(t("Değişken yenileme (VRR)", "Variable refresh (VRR)")));
            l_vrr.add_css_class("setting-label");
            row_vrr.append(&l_vrr);
            row_vrr.append(&vrr_dd);
            mon_card.append(&row_vrr);

            // Position / Arrangement controls (shown when 2+ monitors connected)
            let x_spin = SpinButton::with_range(-15360.0, 15360.0, 10.0);
            x_spin.set_value(out.logical_x as f64);
            let y_spin = SpinButton::with_range(-8640.0, 8640.0, 10.0);
            y_spin.set_value(out.logical_y as f64);

            if multi_monitor {
                mon_card.append(&Separator::new(Orientation::Horizontal));
                let pos_row = GtkBox::new(Orientation::Horizontal, 8);
                let l_pos = Label::new(Some(t("Konum (X, Y)", "Position (X, Y)")));
                l_pos.add_css_class("setting-label");
                pos_row.append(&l_pos);
                pos_row.append(&x_spin);
                pos_row.append(&y_spin);

                // Quick directional placement relative to another enabled anchor monitor
                if let Some(anchor) = outputs.iter().find(|o| o.name != out.name && o.enabled) {
                    let (aw, ah) = effective_logical_dims(
                        anchor.current_width,
                        anchor.current_height,
                        anchor.scale,
                        &anchor.transform,
                    );
                    let ax = anchor.logical_x;
                    let ay = anchor.logical_y;

                    for (dir_label, kind) in [
                        (t("Soluna", "Left"), 0),
                        (t("Sağına", "Right"), 1),
                        (t("Üstüne", "Above"), 2),
                        (t("Altına", "Below"), 3),
                    ] {
                        let b = Button::with_label(dir_label);
                        b.add_css_class("secondary-btn");
                        let xs = x_spin.clone();
                        let ys = y_spin.clone();
                        let res_d = res_dd.clone();
                        let res_list = res_items_rc.clone();
                        let sc_d = scale_dd.clone();
                        let sc_vals = scale_values_rc.clone();
                        let rt_d = rot_dd.clone();
                        b.connect_clicked(move |_| {
                            let (mw, mh, _) = res_list
                                .get(res_d.selected() as usize)
                                .copied()
                                .unwrap_or((1920, 1080, true));
                            let sc = sc_vals
                                .get(sc_d.selected() as usize)
                                .copied()
                                .unwrap_or(1.0);
                            let tr = rot_values
                                .get(rt_d.selected() as usize)
                                .copied()
                                .unwrap_or("normal");
                            let (lw, lh) = effective_logical_dims(mw, mh, sc, tr);
                            match kind {
                                0 => {
                                    xs.set_value((ax - lw) as f64);
                                    ys.set_value(ay as f64);
                                }
                                1 => {
                                    xs.set_value((ax + aw) as f64);
                                    ys.set_value(ay as f64);
                                }
                                2 => {
                                    xs.set_value(ax as f64);
                                    ys.set_value((ay - lh) as f64);
                                }
                                _ => {
                                    xs.set_value(ax as f64);
                                    ys.set_value((ay + ah) as f64);
                                }
                            }
                        });
                        pos_row.append(&b);
                    }
                }
                mon_card.append(&pos_row);
            }

            // Apply button + inline error label (uses Windows-style 15s / Esc Revert Dialog!)
            let action_row = GtkBox::new(Orientation::Horizontal, 10);
            let mon_status = Label::new(None);
            mon_status.add_css_class("status-text");
            mon_status.set_hexpand(true);
            mon_status.set_halign(Align::Start);
            mon_status.set_wrap(true);
            mon_status.set_visible(false);
            action_row.append(&mon_status);

            let apply_btn = Button::with_label(t("Değişiklikleri uygula", "Apply changes"));
            apply_btn.add_css_class("action-btn");
            action_row.append(&apply_btn);
            mon_card.append(&action_row);

            {
                let target_out_name = out.name.clone();
                let fallback_snap = OutputLiveSnapshot::from_details(&out);
                let vrr_sup = out.vrr_supported;
                let en_sw = enable_sw.clone();
                let pr_sw = primary_sw.clone();
                let r_dd = res_dd.clone();
                let h_dd = hz_dd.clone();
                let s_dd = scale_dd.clone();
                let sc_vals_apply = scale_values_rc.clone();
                let rt_dd = rot_dd.clone();
                let vr_dd = vrr_dd.clone();
                let xs = x_spin.clone();
                let ys = y_spin.clone();
                let r_items = res_items_rc.clone();
                let h_state = hz_state.clone();
                let st_lbl = mon_status.clone();
                let ban_c = banner.clone();
                let reb_slot = rebuild_slot_inner.clone();

                apply_btn.connect_clicked(move |btn| {
                    for cls in ["status-text-ok", "status-text-warn", "status-text-danger"] {
                        st_lbl.remove_css_class(cls);
                    }
                    // Always re-query live outputs on click so hot-unplugged displays cannot leave stale state!
                    let live_outputs = get_detected_outputs();
                    let live_snap = live_outputs
                        .iter()
                        .find(|o| o.name == target_out_name)
                        .map(OutputLiveSnapshot::from_details)
                        .unwrap_or_else(|| fallback_snap.clone());
                    let live_vrr_sup = live_outputs
                        .iter()
                        .find(|o| o.name == target_out_name)
                        .map(|o| o.vrr_supported)
                        .unwrap_or(vrr_sup);

                    let want_enabled = !multi_monitor || en_sw.is_active();
                    if !want_enabled && !can_disable_output(&live_outputs, &live_snap.name) {
                        st_lbl.add_css_class("status-text-danger");
                        st_lbl.set_text(t(
                            "Son açık ekran devre dışı bırakılamaz",
                            "Cannot disable the last active display",
                        ));
                        st_lbl.set_visible(true);
                        return;
                    }

                    let (w, h, is_hw_res) = r_items
                        .get(r_dd.selected() as usize)
                        .copied()
                        .unwrap_or((1920, 1080, true));
                    let (mhz, is_hw_hz) = h_state
                        .borrow()
                        .get(h_dd.selected() as usize)
                        .copied()
                        .unwrap_or((60_000, false));
                    let sc = sc_vals_apply
                        .get(s_dd.selected() as usize)
                        .copied()
                        .unwrap_or(1.0);
                    let tr = rot_values
                        .get(rt_dd.selected() as usize)
                        .copied()
                        .unwrap_or("normal")
                        .to_string();
                    let vr = if live_vrr_sup {
                        vrr_values
                            .get(vr_dd.selected() as usize)
                            .copied()
                            .unwrap_or("off")
                            .to_string()
                    } else {
                        "off".to_string()
                    };

                    let mut proposed = OutputLiveSnapshot {
                        name: live_snap.name.clone(),
                        enabled: want_enabled,
                        mode: Some(format!("{}x{}@{:.3}", w, h, mhz as f64 / 1000.0)),
                        custom_mode: !(is_hw_res && is_hw_hz),
                        scale: sc,
                        transform: tr,
                        vrr: vr,
                        position_x: if multi_monitor {
                            Some(xs.value().round() as i32)
                        } else {
                            live_snap.position_x
                        },
                        position_y: if multi_monitor {
                            Some(ys.value().round() as i32)
                        } else {
                            live_snap.position_y
                        },
                        primary: if multi_monitor {
                            pr_sw.is_active()
                        } else {
                            true
                        },
                    };

                    match execute_temporary_output_snapshot(&proposed, live_vrr_sup) {
                        Ok(used_custom) => {
                            proposed.custom_mode = used_custom;
                            let ban_done = ban_c.clone();
                            let reb_done = reb_slot.clone();
                            show_revert_confirmation_dialog(
                                btn,
                                live_snap,
                                proposed,
                                live_vrr_sup,
                                Rc::new(move |kept, msg| {
                                    *ban_done.borrow_mut() = Some((kept, msg));
                                    if let Some(ref f) = *reb_done.borrow() {
                                        f();
                                    }
                                }),
                            );
                        }
                        Err(err) => {
                            revert_output_snapshot_best_effort(&live_snap, live_vrr_sup);
                            st_lbl.add_css_class("status-text-warn");
                            st_lbl.set_text(&format!(
                                "{}: {}",
                                t("Ayar uygulanamadı, eski duruma dönüldü", "Failed to apply, reverted"),
                                err
                            ));
                            st_lbl.set_visible(true);
                        }
                    }
                });
            }

            mon_card.append(&Separator::new(Orientation::Horizontal));

            // Custom W × H @ Hz row (also protected by the 15s / Esc Revert Confirmation Dialog!)
            let custom_row = GtkBox::new(Orientation::Horizontal, 8);
            let c_lbl = Label::new(Some(t("Özel mod", "Custom mode")));
            c_lbl.add_css_class("setting-subtext");
            custom_row.append(&c_lbl);

            let w_entry = Entry::builder()
                .text(out.current_width.to_string())
                .width_chars(6)
                .placeholder_text("1920")
                .build();
            w_entry.add_css_class("settings-mono");
            let x_lbl = Label::new(Some("×"));
            let h_entry = Entry::builder()
                .text(out.current_height.to_string())
                .width_chars(6)
                .placeholder_text("1080")
                .build();
            h_entry.add_css_class("settings-mono");
            let at_lbl = Label::new(Some("@"));
            let hz_entry = Entry::builder()
                .text(format!("{:.0}", out.current_refresh_mhz as f64 / 1000.0))
                .width_chars(5)
                .placeholder_text("60")
                .build();
            hz_entry.add_css_class("settings-mono");
            let hz_u_lbl = Label::new(Some("Hz"));

            let custom_btn = Button::with_label(t("Özel modu dene", "Test custom mode"));
            custom_btn.add_css_class("secondary-btn");
            {
                let target_out_name = out.name.clone();
                let fallback_snap = OutputLiveSnapshot::from_details(&out);
                let vrr_sup = out.vrr_supported;
                let w_e = w_entry.clone();
                let h_e = h_entry.clone();
                let hz_e = hz_entry.clone();
                let st_lbl = mon_status.clone();
                let ban_c = banner.clone();
                let reb_slot = rebuild_slot_inner.clone();
                custom_btn.connect_clicked(move |btn| {
                    for cls in ["status-text-ok", "status-text-warn", "status-text-danger"] {
                        st_lbl.remove_css_class(cls);
                    }
                    let w_ok = w_e.text().trim().parse::<u32>().unwrap_or(0);
                    let h_ok = h_e.text().trim().parse::<u32>().unwrap_or(0);
                    let hz_ok = hz_e
                        .text()
                        .trim()
                        .replace(',', ".")
                        .parse::<f64>()
                        .unwrap_or(0.0);
                    if !(640..=7680).contains(&w_ok)
                        || !(480..=4320).contains(&h_ok)
                        || !(24.0..=500.0).contains(&hz_ok)
                    {
                        st_lbl.add_css_class("status-text-danger");
                        st_lbl.set_text(t(
                            "Geçerli bir çözünürlük (640..7680 × 480..4320) ve yenileme hızı (24..500 Hz) girin",
                            "Enter a valid resolution (640..7680 × 480..4320) and refresh rate (24..500 Hz)",
                        ));
                        st_lbl.set_visible(true);
                        return;
                    }
                    let live_outputs = get_detected_outputs();
                    let live_snap = live_outputs
                        .iter()
                        .find(|o| o.name == target_out_name)
                        .map(OutputLiveSnapshot::from_details)
                        .unwrap_or_else(|| fallback_snap.clone());
                    let live_vrr_sup = live_outputs
                        .iter()
                        .find(|o| o.name == target_out_name)
                        .map(|o| o.vrr_supported)
                        .unwrap_or(vrr_sup);

                    let mut proposed = live_snap.clone();
                    proposed.enabled = true;
                    proposed.mode = Some(format!("{}x{}@{:.3}", w_ok, h_ok, hz_ok));
                    proposed.custom_mode = true;
                    match execute_temporary_output_snapshot(&proposed, live_vrr_sup) {
                        Ok(used_custom) => {
                            proposed.custom_mode = used_custom;
                            let ban_done = ban_c.clone();
                            let reb_done = reb_slot.clone();
                            show_revert_confirmation_dialog(
                                btn,
                                live_snap,
                                proposed,
                                live_vrr_sup,
                                Rc::new(move |kept, msg| {
                                    *ban_done.borrow_mut() = Some((kept, msg));
                                    if let Some(ref f) = *reb_done.borrow() {
                                        f();
                                    }
                                }),
                            );
                        }
                        Err(err) => {
                            revert_output_snapshot_best_effort(&live_snap, live_vrr_sup);
                            st_lbl.add_css_class("status-text-warn");
                            st_lbl.set_text(&format!(
                                "{}: {}",
                                t("Özel mod uygulanamadı", "Custom mode failed"),
                                err
                            ));
                            st_lbl.set_visible(true);
                        }
                    }
                });
            }

            custom_row.append(&w_entry);
            custom_row.append(&x_lbl);
            custom_row.append(&h_entry);
            custom_row.append(&at_lbl);
            custom_row.append(&hz_entry);
            custom_row.append(&hz_u_lbl);
            let sp = GtkBox::new(Orientation::Horizontal, 0);
            sp.set_hexpand(true);
            custom_row.append(&sp);
            custom_row.append(&custom_btn);
            mon_card.append(&custom_row);

            body.append(&mon_card);
        })
    };

    *rebuild_slot.borrow_mut() = Some(rebuild_fn.clone());
    {
        let ban_r = banner_status.clone();
        let reb = rebuild_fn.clone();
        refresh_btn.connect_clicked(move |_| {
            *ban_r.borrow_mut() = None;
            reb();
        });
    }
    rebuild_fn();

    tab
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_output(name: &str, enabled: bool) -> OutputDetails {
        OutputDetails {
            name: name.to_string(),
            description: "Test".to_string(),
            resolution: "1920x1080 @ 60.00 Hz".to_string(),
            scale: 1.0,
            current_width: 1920,
            current_height: 1080,
            current_refresh_mhz: 60_000,
            is_custom_mode: false,
            enabled,
            logical_x: 0,
            logical_y: 0,
            logical_w: 1920,
            logical_h: 1080,
            transform: "normal".to_string(),
            vrr_supported: true,
            vrr_mode: "off".to_string(),
            is_primary: false,
            modes: vec![],
        }
    }

    #[test]
    fn unified_kdl_rewriter_preserves_custom_blocks_and_updates_all_monitor_fields() {
        let sample = r#"output "DP-1" { // primary monitor
    hot-corners {
        off
    }
    scale 1.00
    focus-at-startup
}

output "HDMI-A-1" {
    scale 1.00
}
"#;
        let cfg = MonitorOutputConfig {
            name: "HDMI-A-1".to_string(),
            scale: 1.25,
            mode: Some("1920x1080@144.000".to_string()),
            custom_mode: false,
            transform: "90".to_string(),
            vrr: "on-demand".to_string(),
            position_x: Some(2560),
            position_y: Some(0),
            enabled: true,
            primary: true,
        };
        let updated = rewrite_niri_kdl_output_block(sample, &cfg);
        assert!(updated.contains("hot-corners {\n        off\n    }"));
        assert!(updated.contains("mode \"1920x1080@144.000\""));
        assert!(updated.contains("scale 1.25"));
        assert!(updated.contains("transform \"90\""));
        assert!(updated.contains("position x=2560 y=0"));
        assert!(updated.contains("variable-refresh-rate on-demand=true"));
        assert_eq!(
            updated.matches("focus-at-startup").count(),
            1,
            "Sibling focus-at-startup must be cleared when a new primary is set"
        );
    }

    #[test]
    fn ensure_niri_kdl_game_vrr_rules_is_idempotent() {
        let base = "output \"DP-1\" {\n    scale 1.00\n}\n";
        let once = ensure_niri_kdl_game_vrr_rules(base);
        assert!(once.contains("variable-refresh-rate true"));
        let twice = ensure_niri_kdl_game_vrr_rules(&once);
        assert_eq!(once, twice);
    }

    #[test]
    fn can_disable_output_blocks_disabling_last_active_display() {
        let one = vec![sample_output("eDP-1", true)];
        assert!(!can_disable_output(&one, "eDP-1"));

        let two = vec![sample_output("eDP-1", true), sample_output("DP-1", true)];
        assert!(can_disable_output(&two, "DP-1"));

        let one_active_one_off = vec![sample_output("eDP-1", true), sample_output("DP-1", false)];
        assert!(!can_disable_output(&one_active_one_off, "eDP-1"));
        assert!(can_disable_output(&one_active_one_off, "DP-1"));
    }

    #[test]
    fn build_output_niri_commands_enables_before_applying_mode_and_position() {
        let snap = OutputLiveSnapshot {
            name: "HDMI-A-1".into(),
            enabled: true,
            mode: Some("2560x1440@120.000".into()),
            custom_mode: false,
            scale: 1.25,
            transform: "270".into(),
            vrr: "on-demand".into(),
            position_x: Some(1920),
            position_y: Some(0),
            primary: false,
        };
        let cmds = build_output_niri_commands(&snap);
        assert_eq!(cmds[0], vec!["msg", "output", "HDMI-A-1", "on"]);
        assert_eq!(
            cmds[1],
            vec!["msg", "output", "HDMI-A-1", "mode", "2560x1440@120.000"]
        );
        assert_eq!(cmds[2], vec!["msg", "output", "HDMI-A-1", "scale", "1.25"]);
        assert_eq!(
            cmds[3],
            vec!["msg", "output", "HDMI-A-1", "transform", "270"]
        );
        assert_eq!(
            cmds[4],
            vec!["msg", "output", "HDMI-A-1", "position", "set", "1920", "0"]
        );
        assert_eq!(
            cmds[5],
            vec!["msg", "output", "HDMI-A-1", "vrr", "on", "--on-demand"]
        );

        let off_snap = OutputLiveSnapshot {
            enabled: false,
            ..snap
        };
        assert_eq!(
            build_output_niri_commands(&off_snap),
            vec![vec!["msg", "output", "HDMI-A-1", "off"]]
        );
    }

    #[test]
    fn caelestia_auto_scale_never_clobbers_multi_monitor_or_custom_outputs() {
        let mut cfg = SolarConfig::default();
        assert!(should_auto_apply_caelestia_scale(&cfg, 1));
        assert!(!should_auto_apply_caelestia_scale(&cfg, 2));

        cfg.display
            .outputs
            .push(MonitorOutputConfig::with_defaults("DP-1".into(), 1.25));
        assert!(!should_auto_apply_caelestia_scale(&cfg, 1));
    }

    #[test]
    fn effective_logical_dims_swaps_axes_for_portrait_rotations() {
        assert_eq!(effective_logical_dims(1920, 1080, 1.0, "normal"), (1920, 1080));
        assert_eq!(effective_logical_dims(1920, 1080, 1.0, "90"), (1080, 1920));
        assert_eq!(effective_logical_dims(2560, 1440, 1.25, "270"), (1152, 2048));
    }
}
