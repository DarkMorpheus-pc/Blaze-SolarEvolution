// ==============================================================================
// Blaze Power Manager — Hardware Telemetry, Thermal Cooling & Battery Charge
// Engine (Dell Power Manager / Dell Optimizer Inspired, Universal Linux sysfs)
// Supports Dell (dell_pc, dell_laptop, dell_smm, dell-wmi-sysman), ThinkPad,
// ASUS, HP, Framework, and generic ACPI/cpufreq hardware safely via Polkit.
// ==============================================================================

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use solar_common::SolarConfig;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThermalMode {
    Optimized,
    Cool,
    Quiet,
    UltraPerformance,
}

impl ThermalMode {
    pub fn as_config_str(self) -> &'static str {
        match self {
            Self::Optimized => "optimized",
            Self::Cool => "cool",
            Self::Quiet => "quiet",
            Self::UltraPerformance => "ultra-performance",
        }
    }

    pub fn from_config_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "cool" => Self::Cool,
            "quiet" | "low-power" | "power-saver" => Self::Quiet,
            "ultra-performance" | "performance" | "ultra" => Self::UltraPerformance,
            _ => Self::Optimized,
        }
    }

    pub fn from_platform_profile(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "cool" => Self::Cool,
            "quiet" | "low-power" => Self::Quiet,
            "performance" => Self::UltraPerformance,
            _ => Self::Optimized,
        }
    }

    pub fn os_power_profile_name(self) -> &'static str {
        match self {
            Self::Optimized => "balanced",
            Self::Cool | Self::Quiet => "power-saver",
            Self::UltraPerformance => "performance",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryChargeMode {
    Adaptive,
    PrimarilyAc,
    Standard,
    ExpressCharge,
    Custom,
}

impl BatteryChargeMode {
    pub fn as_config_str(self) -> &'static str {
        match self {
            Self::Adaptive => "adaptive",
            Self::PrimarilyAc => "primarily-ac",
            Self::Standard => "standard",
            Self::ExpressCharge => "express",
            Self::Custom => "custom",
        }
    }

    pub fn from_config_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "primarily-ac" | "primacuse" | "trickle" | "long_life" => Self::PrimarilyAc,
            "standard" => Self::Standard,
            "express" | "fast" => Self::ExpressCharge,
            "custom" => Self::Custom,
            _ => Self::Adaptive,
        }
    }

    pub fn from_kernel_charge_type(raw: &str) -> Option<Self> {
        match raw.trim() {
            "Adaptive" => Some(Self::Adaptive),
            "Trickle" | "Long_Life" => Some(Self::PrimarilyAc),
            "Standard" => Some(Self::Standard),
            "Fast" => Some(Self::ExpressCharge),
            "Custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryHealthRating {
    Excellent,
    Good,
    Fair,
    Poor,
    Unknown,
}

impl BatteryHealthRating {
    pub fn from_pct(pct: Option<f64>) -> Self {
        match pct {
            Some(p) if p >= 80.0 => Self::Excellent,
            Some(p) if p >= 60.0 => Self::Good,
            Some(p) if p >= 40.0 => Self::Fair,
            Some(_) => Self::Poor,
            None => Self::Unknown,
        }
    }

    pub fn dots(self) -> u8 {
        match self {
            Self::Excellent => 4,
            Self::Good => 3,
            Self::Fair => 2,
            Self::Poor => 1,
            Self::Unknown => 0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BatteryTelemetry {
    pub name: String,
    pub present: bool,
    pub capacity_pct: u8,
    pub status: String,
    pub manufacturer: String,
    pub model_name: String,
    pub serial_number: String,
    pub technology: String,
    pub cycle_count: Option<u32>,
    pub design_wh: Option<f64>,
    pub full_wh: Option<f64>,
    pub now_wh: Option<f64>,
    pub power_watts: Option<f64>,
    pub voltage_v: Option<f64>,
    pub health_pct: Option<f64>,
    pub rate_pct_per_hour: Option<f64>,
    pub time_remaining_mins: Option<u32>,
    pub supported_charge_types: Vec<String>,
    pub active_charge_type: Option<String>,
    pub has_start_threshold: bool,
    pub has_end_threshold: bool,
    pub start_threshold: Option<u8>,
    pub end_threshold: Option<u8>,
}

impl BatteryTelemetry {
    pub fn health_rating(&self) -> BatteryHealthRating {
        BatteryHealthRating::from_pct(self.health_pct)
    }

    pub fn active_charge_mode(&self) -> Option<BatteryChargeMode> {
        self.effective_charge_mode(None)
    }

    pub fn effective_charge_mode(
        &self,
        saved: Option<BatteryChargeMode>,
    ) -> Option<BatteryChargeMode> {
        if let Some(ref ct) = self.active_charge_type {
            if let Some(m) = BatteryChargeMode::from_kernel_charge_type(ct) {
                return Some(m);
            }
        }
        if let Some(end) = self.end_threshold {
            if end >= 99 {
                return Some(BatteryChargeMode::Standard);
            }
            if end == 80 && self.start_threshold.unwrap_or(55) <= 60 {
                if saved == Some(BatteryChargeMode::Custom) {
                    return Some(BatteryChargeMode::Custom);
                }
                return Some(BatteryChargeMode::PrimarilyAc);
            }
            return Some(BatteryChargeMode::Custom);
        }
        None
    }

    pub fn supports_charge_mode(&self, mode: BatteryChargeMode) -> bool {
        let has_ct = |tok: &str| self.supported_charge_types.iter().any(|s| s == tok);
        match mode {
            BatteryChargeMode::Adaptive => has_ct("Adaptive"),
            BatteryChargeMode::PrimarilyAc => {
                has_ct("Trickle") || has_ct("Long_Life") || self.has_end_threshold
            }
            BatteryChargeMode::Standard => has_ct("Standard") || self.has_end_threshold,
            BatteryChargeMode::ExpressCharge => has_ct("Fast"),
            BatteryChargeMode::Custom => has_ct("Custom") || self.has_end_threshold,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FanReading {
    pub label: String,
    pub rpm: u32,
}

#[derive(Debug, Clone, Default)]
pub struct DellFirmwareAttrs {
    pub available: bool,
    pub has_adv_charge: bool,
    pub has_peak_shift: bool,
    pub has_peak_shift_threshold: bool,
    pub adv_charge: Option<String>,
    pub peak_shift: Option<String>,
    pub peak_shift_threshold: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct BatteryExtenderPrevState {
    pub brightness_pct: Option<u32>,
    pub turbo_disabled: Option<bool>,
    pub epp: Option<String>,
    pub os_profile: Option<String>,
    #[serde(default)]
    pub capped_turbo: bool,
    #[serde(default)]
    pub trimmed_brightness: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PowerSnapshot {
    pub vendor: String,
    pub product_name: String,
    pub ac_online: bool,
    pub battery: Option<BatteryTelemetry>,
    pub platform_profile_choices: Vec<String>,
    pub active_platform_profile: Option<String>,
    pub fans: Vec<FanReading>,
    pub cpu_temp_c: Option<f64>,
    pub surface_temp_c: Option<f64>,
    pub turbo_disabled: Option<bool>,
    pub dell_attrs: DellFirmwareAttrs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThermalApplyPlan {
    pub platform_profile: Option<&'static str>,
    pub epp: Option<&'static str>,
    pub set_turbo_enabled: Option<bool>,
    pub os_power_profile: &'static str,
}

/// Computes the exact hardware commands for `mode` given this machine's exposed
/// `/sys/firmware/acpi/platform_profile_choices`.
/// - On Dell (exposing `cool quiet balanced performance`), maps 1:1 to real EC thermal modes.
/// - On laptops without firmware `cool`, lowers CPU EPP to `power` and disables turbo boost
///   alongside `low-power`/`quiet` so chassis surface temperature still genuinely drops.
pub fn plan_thermal_mode(mode: ThermalMode, choices: &[String]) -> ThermalApplyPlan {
    let has = |name: &str| choices.iter().any(|c| c == name);
    match mode {
        ThermalMode::Optimized => ThermalApplyPlan {
            platform_profile: if has("balanced") {
                Some("balanced")
            } else if has("balanced-performance") {
                Some("balanced-performance")
            } else {
                None
            },
            epp: Some("balance_performance"),
            set_turbo_enabled: Some(true),
            os_power_profile: mode.os_power_profile_name(),
        },
        ThermalMode::Cool => {
            if has("cool") {
                ThermalApplyPlan {
                    platform_profile: Some("cool"),
                    epp: Some("balance_power"),
                    set_turbo_enabled: Some(true),
                    os_power_profile: mode.os_power_profile_name(),
                }
            } else {
                ThermalApplyPlan {
                    platform_profile: if has("low-power") {
                        Some("low-power")
                    } else if has("quiet") {
                        Some("quiet")
                    } else {
                        None
                    },
                    epp: Some("power"),
                    set_turbo_enabled: Some(false),
                    os_power_profile: mode.os_power_profile_name(),
                }
            }
        }
        ThermalMode::Quiet => ThermalApplyPlan {
            platform_profile: if has("quiet") {
                Some("quiet")
            } else if has("low-power") {
                Some("low-power")
            } else {
                None
            },
            epp: Some("power"),
            set_turbo_enabled: Some(false),
            os_power_profile: mode.os_power_profile_name(),
        },
        ThermalMode::UltraPerformance => ThermalApplyPlan {
            platform_profile: if has("performance") {
                Some("performance")
            } else if has("balanced-performance") {
                Some("balanced-performance")
            } else {
                None
            },
            epp: Some("performance"),
            set_turbo_enabled: Some(true),
            os_power_profile: mode.os_power_profile_name(),
        },
    }
}

/// Clamps custom battery charge thresholds to safe kernel bounds (`start <= end - 5`).
pub fn clamp_charge_thresholds(start: u8, end: u8) -> (u8, u8) {
    let e = end.clamp(55, 100);
    let s = start.clamp(50, e.saturating_sub(5).min(95));
    (s, e)
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn read_u64(path: &Path) -> Option<u64> {
    read_trimmed(path)?.parse::<u64>().ok()
}

fn parse_charge_types(raw: &str) -> (Vec<String>, Option<String>) {
    let mut supported = Vec::new();
    let mut active = None;
    for tok in raw.split_whitespace() {
        if let Some(inner) = tok.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if !inner.is_empty() {
                supported.push(inner.to_string());
                active = Some(inner.to_string());
            }
        } else if !tok.is_empty() {
            supported.push(tok.to_string());
        }
    }
    (supported, active)
}

fn probe_battery_dir(bat_dir: &Path, name: &str) -> BatteryTelemetry {
    let status = read_trimmed(&bat_dir.join("status")).unwrap_or_else(|| "Unknown".to_string());
    let capacity_pct = read_u64(&bat_dir.join("capacity"))
        .map(|v| v.min(100) as u8)
        .unwrap_or(0);
    let manufacturer = read_trimmed(&bat_dir.join("manufacturer")).unwrap_or_default();
    let model_name = read_trimmed(&bat_dir.join("model_name")).unwrap_or_default();
    let serial_number = read_trimmed(&bat_dir.join("serial_number")).unwrap_or_default();
    let technology = read_trimmed(&bat_dir.join("technology")).unwrap_or_default();
    let cycle_count = read_u64(&bat_dir.join("cycle_count"))
        .filter(|&c| c > 0)
        .map(|c| c as u32);

    let voltage_uv = read_u64(&bat_dir.join("voltage_now"))
        .or_else(|| read_u64(&bat_dir.join("voltage_min_design")));
    let voltage_v = voltage_uv.map(|uv| uv as f64 / 1_000_000.0);

    // Support BOTH energy-based (µWh) and charge-based (µAh, e.g. Dell BAT0) batteries cleanly.
    let (design_wh, full_wh, now_wh) =
        if let (Some(ed), Some(ef)) = (
            read_u64(&bat_dir.join("energy_full_design")),
            read_u64(&bat_dir.join("energy_full")),
        ) {
            let en = read_u64(&bat_dir.join("energy_now"));
            (
                (ed > 0).then(|| ed as f64 / 1_000_000.0),
                (ef > 0).then(|| ef as f64 / 1_000_000.0),
                en.map(|v| v as f64 / 1_000_000.0),
            )
        } else if let (Some(cd), Some(cf)) = (
            read_u64(&bat_dir.join("charge_full_design")),
            read_u64(&bat_dir.join("charge_full")),
        ) {
            let cn = read_u64(&bat_dir.join("charge_now"));
            let v_nom = read_u64(&bat_dir.join("voltage_min_design"))
                .or(voltage_uv)
                .unwrap_or(11_400_000) as f64
                / 1_000_000.0;
            (
                (cd > 0).then(|| (cd as f64 / 1_000_000.0) * v_nom),
                (cf > 0).then(|| (cf as f64 / 1_000_000.0) * v_nom),
                cn.map(|v| (v as f64 / 1_000_000.0) * v_nom),
            )
        } else {
            (None, None, None)
        };

    let health_pct = match (full_wh, design_wh) {
        (Some(f), Some(d)) if d > 0.1 => Some(((f / d) * 100.0).clamp(1.0, 100.0)),
        _ => None,
    };

    let power_watts = if let Some(pw) = read_u64(&bat_dir.join("power_now")) {
        (pw > 10_000).then(|| pw as f64 / 1_000_000.0)
    } else if let (Some(ua), Some(v)) = (read_u64(&bat_dir.join("current_now")), voltage_v) {
        let w = (ua as f64 / 1_000_000.0) * v;
        (w > 0.05).then_some(w)
    } else {
        None
    };

    let rate_pct_per_hour = match (power_watts, full_wh) {
        (Some(w), Some(f)) if f > 0.5 && w > 0.1 => Some((w / f) * 100.0),
        _ => None,
    };

    let time_remaining_mins = match (status.as_str(), power_watts, full_wh, now_wh) {
        ("Discharging", Some(w), _, Some(now)) if w > 0.25 => {
            Some(((now / w) * 60.0).round().clamp(1.0, 3600.0) as u32)
        }
        ("Charging", Some(w), Some(full), Some(now)) if w > 0.25 && full > now => {
            Some((((full - now) / w) * 60.0).round().clamp(1.0, 1440.0) as u32)
        }
        _ => None,
    };

    let (supported_charge_types, active_charge_type) = read_trimmed(&bat_dir.join("charge_types"))
        .map(|raw| parse_charge_types(&raw))
        .unwrap_or_default();

    let start_path = bat_dir.join("charge_control_start_threshold");
    let end_path = bat_dir.join("charge_control_end_threshold");
    let has_start_threshold = start_path.is_file();
    let has_end_threshold = end_path.is_file();
    let start_threshold = read_u64(&start_path).map(|v| v.min(100) as u8);
    let end_threshold = read_u64(&end_path).map(|v| v.min(100) as u8);

    BatteryTelemetry {
        name: name.to_string(),
        present: true,
        capacity_pct,
        status,
        manufacturer,
        model_name,
        serial_number,
        technology,
        cycle_count,
        design_wh,
        full_wh,
        now_wh,
        power_watts,
        voltage_v,
        health_pct,
        rate_pct_per_hour,
        time_remaining_mins,
        supported_charge_types,
        active_charge_type,
        has_start_threshold,
        has_end_threshold,
        start_threshold,
        end_threshold,
    }
}

impl PowerSnapshot {
    pub fn probe() -> Self {
        Self::probe_from(Path::new("/sys"))
    }

    pub fn probe_from(sys_root: &Path) -> Self {
        let vendor = read_trimmed(&sys_root.join("class/dmi/id/sys_vendor")).unwrap_or_default();
        let product_name =
            read_trimmed(&sys_root.join("class/dmi/id/product_name")).unwrap_or_default();

        let mut ac_online = false;
        let mut battery = None;
        let ps_dir = sys_root.join("class/power_supply");
        if let Ok(entries) = fs::read_dir(&ps_dir) {
            let mut names: Vec<String> = entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            for name in names {
                let p = ps_dir.join(&name);
                let kind = read_trimmed(&p.join("type")).unwrap_or_default();
                if kind.eq_ignore_ascii_case("Mains")
                    || name.starts_with("AC")
                    || name.starts_with("ADP")
                {
                    if read_u64(&p.join("online")) == Some(1) {
                        ac_online = true;
                    }
                } else if (kind.eq_ignore_ascii_case("Battery") || name.starts_with("BAT"))
                    && battery.is_none()
                    && read_u64(&p.join("present")).unwrap_or(1) == 1
                {
                    battery = Some(probe_battery_dir(&p, &name));
                }
            }
        }

        let platform_profile_choices =
            read_trimmed(&sys_root.join("firmware/acpi/platform_profile_choices"))
                .map(|s| s.split_whitespace().map(String::from).collect::<Vec<_>>())
                .unwrap_or_default();
        let active_platform_profile = read_trimmed(&sys_root.join("firmware/acpi/platform_profile"));

        let mut fans = Vec::new();
        let mut cpu_temp_c = None;
        let mut surface_temp_c = None;
        let hwmon_dir = sys_root.join("class/hwmon");
        if let Ok(entries) = fs::read_dir(&hwmon_dir) {
            let mut dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            dirs.sort();
            for h in dirs {
                let drv = read_trimmed(&h.join("name")).unwrap_or_default();
                for fan_idx in 1..=4 {
                    if let Some(rpm) = read_u64(&h.join(format!("fan{}_input", fan_idx))) {
                        let lbl = read_trimmed(&h.join(format!("fan{}_label", fan_idx)))
                            .unwrap_or_else(|| format!("Fan {}", fans.len() + 1));
                        fans.push(FanReading {
                            label: lbl,
                            rpm: rpm as u32,
                        });
                    }
                }
                if (drv == "coretemp" || drv == "k10temp" || drv == "zenpower")
                    && cpu_temp_c.is_none()
                {
                    if let Some(mc) = read_u64(&h.join("temp1_input")) {
                        cpu_temp_c = Some(mc as f64 / 1000.0);
                    }
                }
                if (drv == "dell_smm" || drv == "acpitz" || drv == "thinkpad")
                    && surface_temp_c.is_none()
                {
                    if let Some(mc) = read_u64(&h.join("temp1_input")) {
                        surface_temp_c = Some(mc as f64 / 1000.0);
                    }
                }
            }
        }
        if cpu_temp_c.is_none() {
            cpu_temp_c = surface_temp_c;
        }

        let turbo_disabled = if let Some(nt) =
            read_u64(&sys_root.join("devices/system/cpu/intel_pstate/no_turbo"))
        {
            Some(nt == 1)
        } else {
            read_u64(&sys_root.join("devices/system/cpu/cpufreq/boost")).map(|b| b == 0)
        };

        let dell_base = sys_root.join("class/firmware-attributes/dell-wmi-sysman/attributes");
        let dell_attrs = if dell_base.is_dir() {
            let adv_p = dell_base.join("AdvBatteryChargeCfg/current_value");
            let peak_p = dell_base.join("PeakShiftCfg/current_value");
            let thresh_p = dell_base.join("PeakShiftBatteryThreshold/current_value");
            let has_adv = adv_p.is_file();
            let has_peak = peak_p.is_file();
            let has_thresh = thresh_p.is_file();
            DellFirmwareAttrs {
                available: has_adv || has_peak || has_thresh,
                has_adv_charge: has_adv,
                has_peak_shift: has_peak,
                has_peak_shift_threshold: has_thresh,
                adv_charge: read_trimmed(&adv_p),
                peak_shift: read_trimmed(&peak_p),
                peak_shift_threshold: read_u64(&thresh_p).map(|v| v.min(100) as u8),
            }
        } else {
            DellFirmwareAttrs::default()
        };

        Self {
            vendor,
            product_name,
            ac_online,
            battery,
            platform_profile_choices,
            active_platform_profile,
            fans,
            cpu_temp_c,
            surface_temp_c,
            turbo_disabled,
            dell_attrs,
        }
    }

    pub fn effective_thermal_mode(&self) -> ThermalMode {
        let saved = ThermalMode::from_config_str(&SolarConfig::load().power.thermal_mode);
        if let Some(ref p) = self.active_platform_profile {
            let has_native_cool = self.platform_profile_choices.iter().any(|c| c == "cool");
            // On non-Dell laptops lacking firmware `cool`, Cool falls back to `low-power` + turbo cap;
            // preserve Cool selection instead of jumping visually to Quiet on telemetry refresh.
            if !has_native_cool && saved == ThermalMode::Cool && (p == "low-power" || p == "quiet") {
                return ThermalMode::Cool;
            }
            return ThermalMode::from_platform_profile(p);
        }
        saved
    }
}

fn resolve_power_ctl_path() -> PathBuf {
    #[cfg(test)]
    if let Ok(env_p) = std::env::var("BLAZE_POWER_CTL") {
        let p = PathBuf::from(env_p.trim());
        if p.is_file() {
            return p;
        }
    }
    let installed = PathBuf::from("/usr/libexec/blazeos-power-ctl");
    if installed.is_file() {
        return installed;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for rel in [
                "../../../blazeos_custom_apps/usr/libexec/blazeos-power-ctl",
                "../../blazeos_custom_apps/usr/libexec/blazeos-power-ctl",
            ] {
                let cand = dir.join(rel);
                if cand.is_file() {
                    return cand;
                }
            }
        }
    }
    installed
}

fn run_power_ctl(args: &[&str]) -> Result<()> {
    let helper = resolve_power_ctl_path();
    if !helper.is_file() {
        bail!(
            "Güç denetleyicisi bulunamadı: {}",
            helper.to_string_lossy()
        );
    }
    let out = Command::new("/usr/bin/pkexec")
        .arg(&helper)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("pkexec blazeos-power-ctl çalıştırılamadı")?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        bail!(
            "{}",
            if stderr.is_empty() {
                format!("blazeos-power-ctl başarısız ({})", out.status)
            } else {
                stderr
            }
        );
    }
    Ok(())
}

/// Syncs OS power profile via UPower PowerProfiles D-Bus (works with both power-profiles-daemon & tuned-ppd).
pub fn sync_os_power_profile(profile: &str) {
    let _ = Command::new("gdbus")
        .args([
            "call",
            "--system",
            "--dest",
            "org.freedesktop.UPower.PowerProfiles",
            "--object-path",
            "/org/freedesktop/UPower/PowerProfiles",
            "--method",
            "org.freedesktop.DBus.Properties.Set",
            "org.freedesktop.UPower.PowerProfiles",
            "ActiveProfile",
            &format!("<'{}'>", profile),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

pub fn apply_thermal_mode(mode: ThermalMode, sync_os_profile: bool) -> Result<String> {
    let snap = PowerSnapshot::probe();
    let plan = plan_thermal_mode(mode, &snap.platform_profile_choices);

    let profile_arg = plan.platform_profile.unwrap_or("-");
    let epp_arg = plan.epp.unwrap_or("-");
    let turbo_arg = match plan.set_turbo_enabled {
        Some(true) => "1",
        Some(false) => "0",
        None => "-",
    };

    // Single batched Polkit invocation prevents multi-prompt auth fatigue for non-wheel users
    run_power_ctl(&["thermal-bundle", profile_arg, epp_arg, turbo_arg])?;

    let mut applied_parts: Vec<String> = Vec::new();
    if let Some(pp) = plan.platform_profile {
        applied_parts.push(format!("ACPI {}", pp));
    }
    if let Some(epp) = plan.epp {
        applied_parts.push(format!("EPP {}", epp));
    }
    if let Some(turbo_on) = plan.set_turbo_enabled {
        applied_parts.push(if turbo_on {
            "Turbo on".to_string()
        } else {
            "Turbo off".to_string()
        });
    }
    if sync_os_profile {
        sync_os_power_profile(plan.os_power_profile);
        applied_parts.push(format!("OS {}", plan.os_power_profile));
    }

    let _ = SolarConfig::update(|c| {
        c.power.thermal_mode = mode.as_config_str().to_string();
        c.power.sync_os_power_profile = sync_os_profile;
    });

    Ok(applied_parts.join(" · "))
}

pub fn apply_charge_mode(
    bat_name: &str,
    mode: BatteryChargeMode,
    custom_start: u8,
    custom_stop: u8,
) -> Result<String> {
    let snap = PowerSnapshot::probe();
    let bat = snap
        .battery
        .as_ref()
        .filter(|b| b.name == bat_name)
        .or(snap.battery.as_ref())
        .context("Pil aygıtı bulunamadı")?;

    let has_ct = |tok: &str| bat.supported_charge_types.iter().any(|s| s == tok);
    let (clamped_start, clamped_stop) = clamp_charge_thresholds(custom_start, custom_stop);

    match mode {
        BatteryChargeMode::Adaptive => {
            if !has_ct("Adaptive") {
                bail!("Uyarlanabilir şarj modu bu pil donanımı tarafından desteklenmiyor");
            }
            run_power_ctl(&["charge-type", &bat.name, "Adaptive"])?;
        }
        BatteryChargeMode::PrimarilyAc => {
            if has_ct("Trickle") {
                run_power_ctl(&["charge-type", &bat.name, "Trickle"])?;
            } else if has_ct("Long_Life") {
                run_power_ctl(&["charge-type", &bat.name, "Long_Life"])?;
            } else if bat.has_end_threshold {
                run_power_ctl(&["charge-thresholds", &bat.name, "55", "80"])?;
            } else {
                bail!("Öncelikli AC şarj sınırı bu pil tarafından desteklenmiyor");
            }
        }
        BatteryChargeMode::Standard => {
            if has_ct("Standard") {
                run_power_ctl(&["charge-type", &bat.name, "Standard"])?;
            } else if bat.has_end_threshold {
                run_power_ctl(&["charge-thresholds", &bat.name, "95", "100"])?;
            } else {
                bail!("Standart şarj kontrolü bu pil tarafından desteklenmiyor");
            }
        }
        BatteryChargeMode::ExpressCharge => {
            if !has_ct("Fast") {
                bail!("Hızlı şarj (ExpressCharge) bu pil donanımı tarafından desteklenmiyor");
            }
            run_power_ctl(&["charge-type", &bat.name, "Fast"])?;
        }
        BatteryChargeMode::Custom => {
            if has_ct("Custom") {
                run_power_ctl(&["charge-type", &bat.name, "Custom"])?;
            }
            if !bat.has_end_threshold {
                bail!("Özel şarj eşikleri bu pil tarafından desteklenmiyor");
            }
            let s_str = clamped_start.to_string();
            let e_str = clamped_stop.to_string();
            run_power_ctl(&["charge-thresholds", &bat.name, &s_str, &e_str])?;
        }
    }

    let _ = SolarConfig::update(|c| {
        c.power.charge_mode = mode.as_config_str().to_string();
        c.power.custom_charge_start = clamped_start;
        c.power.custom_charge_stop = clamped_stop;
    });

    Ok(match mode {
        BatteryChargeMode::Custom => format!("{}%–{}%", clamped_start, clamped_stop),
        _ => mode.as_config_str().to_string(),
    })
}

fn extender_snapshot_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("power-extender-prev.json")
}

fn read_current_brightness_pct() -> Option<u32> {
    let out = Command::new("brightnessctl")
        .args(["-m"])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let line = String::from_utf8_lossy(&out.stdout);
    // CSV format: device,class,cur,pct%,max
    line.split(',')
        .nth(3)?
        .trim()
        .trim_end_matches('%')
        .parse::<u32>()
        .ok()
        .map(|v| v.clamp(5, 100))
}

fn read_current_os_power_profile() -> Option<String> {
    let out = Command::new("gdbus")
        .args([
            "call",
            "--system",
            "--dest",
            "org.freedesktop.UPower.PowerProfiles",
            "--object-path",
            "/org/freedesktop/UPower/PowerProfiles",
            "--method",
            "org.freedesktop.DBus.Properties.Get",
            "org.freedesktop.UPower.PowerProfiles",
            "ActiveProfile",
        ])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    for p in ["power-saver", "balanced", "performance"] {
        if s.contains(p) {
            return Some(p.to_string());
        }
    }
    None
}

fn capture_extender_prev_state(sys_root: &Path) -> BatteryExtenderPrevState {
    let snap = PowerSnapshot::probe_from(sys_root);
    let epp = read_trimmed(&sys_root.join("devices/system/cpu/cpu0/cpufreq/energy_performance_preference"));
    BatteryExtenderPrevState {
        brightness_pct: read_current_brightness_pct(),
        turbo_disabled: snap.turbo_disabled,
        epp,
        os_profile: read_current_os_power_profile(),
        capped_turbo: false,
        trimmed_brightness: false,
    }
}

pub(crate) fn extender_restore_bundle_args(
    prev: &BatteryExtenderPrevState,
) -> Option<(&'static str, &'static str)> {
    if !prev.capped_turbo {
        return None;
    }
    let epp_arg = match prev.epp.as_deref() {
        Some("default") => "default",
        Some("performance") => "performance",
        Some("balance_performance") => "balance_performance",
        Some("balance_power") => "balance_power",
        Some("power") => "power",
        _ => "-",
    };
    let turbo_arg = match prev.turbo_disabled {
        Some(true) => "0",
        Some(false) => "1",
        None => "-",
    };
    if epp_arg == "-" && turbo_arg == "-" {
        return None;
    }
    Some((epp_arg, turbo_arg))
}

pub fn apply_battery_extender(
    enable: bool,
    trim_brightness: bool,
    cap_turbo: bool,
) -> Result<String> {
    let snap_path = extender_snapshot_path();
    if enable {
        // Load existing pre-extender baseline if already active, otherwise capture fresh baseline.
        let mut prev: BatteryExtenderPrevState = fs::read(&snap_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| capture_extender_prev_state(Path::new("/sys")));

        if cap_turbo {
            run_power_ctl(&["thermal-bundle", "-", "power", "0"])?;
            prev.capped_turbo = true;
        }
        sync_os_power_profile("power-saver");
        if trim_brightness {
            let out = Command::new("brightnessctl")
                .args(["set", "45%"])
                .stdin(Stdio::null())
                .output();
            if let Ok(r) = out {
                if r.status.success() {
                    prev.trimmed_brightness = true;
                } else {
                    tracing::warn!(
                        "brightnessctl set 45% failed: {}",
                        String::from_utf8_lossy(&r.stderr).trim()
                    );
                }
            }
        }
        if let Ok(bytes) = serde_json::to_vec_pretty(&prev) {
            let _ = solar_common::persistence::atomic_write(&snap_path, &bytes);
        }
        let _ = SolarConfig::update(|c| {
            c.power.battery_extender_active = true;
            c.power.extender_trim_brightness = trim_brightness;
            c.power.extender_cap_turbo = cap_turbo;
        });
        Ok("Battery Extender active".to_string())
    } else {
        let prev: BatteryExtenderPrevState = fs::read(&snap_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();

        // Always restore unprivileged OS power profile and display brightness FIRST so a
        // VM/hardware lacking EPP+turbo or a cancelled pkexec never leaves brightness stuck dim.
        sync_os_power_profile(prev.os_profile.as_deref().unwrap_or("balanced"));

        if prev.trimmed_brightness {
            if let Some(pct) = prev.brightness_pct {
                let _ = Command::new("brightnessctl")
                    .args(["set", &format!("{}%", pct.clamp(5, 100))])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        }

        if let Some((restore_epp, restore_turbo)) = extender_restore_bundle_args(&prev) {
            run_power_ctl(&["thermal-bundle", "-", restore_epp, restore_turbo])?;
        }

        let _ = fs::remove_file(&snap_path);

        // Preserve user's extender_trim_brightness / extender_cap_turbo preferences on restore!
        let _ = SolarConfig::update(|c| {
            c.power.battery_extender_active = false;
        });
        Ok("Previous power and brightness settings restored".to_string())
    }
}

pub fn apply_dell_firmware_attr(attr: &str, value: &str) -> Result<()> {
    run_power_ctl(&["dell-attr", attr, value])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_charge_based_dell_battery_computes_health_watts_and_modes() {
        let td = tempfile::tempdir().unwrap();
        let sys = td.path();
        fs::create_dir_all(sys.join("class/dmi/id")).unwrap();
        fs::write(sys.join("class/dmi/id/sys_vendor"), "Dell Inc.\n").unwrap();
        fs::write(sys.join("class/dmi/id/product_name"), "Precision 7750\n").unwrap();

        fs::create_dir_all(sys.join("firmware/acpi")).unwrap();
        fs::write(
            sys.join("firmware/acpi/platform_profile_choices"),
            "cool quiet balanced performance\n",
        )
        .unwrap();
        fs::write(sys.join("firmware/acpi/platform_profile"), "cool\n").unwrap();

        let bat = sys.join("class/power_supply/BAT0");
        fs::create_dir_all(&bat).unwrap();
        fs::write(bat.join("type"), "Battery\n").unwrap();
        fs::write(bat.join("present"), "1\n").unwrap();
        fs::write(bat.join("status"), "Discharging\n").unwrap();
        fs::write(bat.join("capacity"), "50\n").unwrap();
        fs::write(bat.join("charge_full_design"), "8000000\n").unwrap();
        fs::write(bat.join("charge_full"), "6400000\n").unwrap();
        fs::write(bat.join("charge_now"), "3200000\n").unwrap();
        fs::write(bat.join("current_now"), "1500000\n").unwrap();
        fs::write(bat.join("voltage_now"), "11500000\n").unwrap();
        fs::write(bat.join("voltage_min_design"), "11400000\n").unwrap();
        fs::write(bat.join("manufacturer"), "SMP\n").unwrap();
        fs::write(bat.join("model_name"), "DELL 68ND309\n").unwrap();
        fs::write(
            bat.join("charge_types"),
            "Trickle Fast Standard Adaptive [Custom]\n",
        )
        .unwrap();
        fs::write(bat.join("charge_control_start_threshold"), "75\n").unwrap();
        fs::write(bat.join("charge_control_end_threshold"), "80\n").unwrap();

        let hw = sys.join("class/hwmon/hwmon7");
        fs::create_dir_all(&hw).unwrap();
        fs::write(hw.join("name"), "dell_smm\n").unwrap();
        fs::write(hw.join("fan1_input"), "2800\n").unwrap();
        fs::write(hw.join("temp1_input"), "54000\n").unwrap();

        let snap = PowerSnapshot::probe_from(sys);
        assert_eq!(snap.effective_thermal_mode(), ThermalMode::Cool);
        assert_eq!(snap.fans.len(), 1);
        assert_eq!(snap.fans[0].rpm, 2800);
        assert!((snap.cpu_temp_c.unwrap() - 54.0).abs() < 0.1);

        let b = snap.battery.expect("battery parsed");
        assert_eq!(b.capacity_pct, 50);
        assert!((b.health_pct.unwrap() - 80.0).abs() < 0.5);
        assert_eq!(b.health_rating(), BatteryHealthRating::Excellent);
        assert!((b.power_watts.unwrap() - 17.25).abs() < 0.1);
        assert!(b.time_remaining_mins.unwrap() > 100);
        assert_eq!(b.active_charge_mode(), Some(BatteryChargeMode::Custom));
        assert!(b.supports_charge_mode(BatteryChargeMode::PrimarilyAc));
        assert!(b.supports_charge_mode(BatteryChargeMode::ExpressCharge));
    }

    #[test]
    fn probe_energy_based_battery_handles_zero_power_without_nan() {
        let td = tempfile::tempdir().unwrap();
        let bat = td.path().join("class/power_supply/BAT1");
        fs::create_dir_all(&bat).unwrap();
        fs::write(bat.join("type"), "Battery\n").unwrap();
        fs::write(bat.join("present"), "1\n").unwrap();
        fs::write(bat.join("status"), "Full\n").unwrap();
        fs::write(bat.join("capacity"), "100\n").unwrap();
        fs::write(bat.join("energy_full_design"), "60000000\n").unwrap();
        fs::write(bat.join("energy_full"), "54000000\n").unwrap();
        fs::write(bat.join("energy_now"), "54000000\n").unwrap();
        fs::write(bat.join("power_now"), "0\n").unwrap();

        let snap = PowerSnapshot::probe_from(td.path());
        let b = snap.battery.unwrap();
        assert!((b.health_pct.unwrap() - 90.0).abs() < 0.1);
        assert!(b.power_watts.is_none());
        assert!(b.time_remaining_mins.is_none());
    }

    #[test]
    fn plan_thermal_mode_uses_native_cool_on_dell_and_turbo_cap_fallback_elsewhere() {
        let dell = vec![
            "cool".into(),
            "quiet".into(),
            "balanced".into(),
            "performance".into(),
        ];
        let p_dell = plan_thermal_mode(ThermalMode::Cool, &dell);
        assert_eq!(p_dell.platform_profile, Some("cool"));
        assert_eq!(p_dell.set_turbo_enabled, Some(true));

        let generic = vec!["low-power".into(), "balanced".into(), "performance".into()];
        let p_gen = plan_thermal_mode(ThermalMode::Cool, &generic);
        assert_eq!(p_gen.platform_profile, Some("low-power"));
        assert_eq!(p_gen.epp, Some("power"));
        assert_eq!(p_gen.set_turbo_enabled, Some(false));
    }

    #[test]
    fn clamp_charge_thresholds_enforces_five_percent_hysteresis() {
        assert_eq!(clamp_charge_thresholds(75, 80), (75, 80));
        assert_eq!(clamp_charge_thresholds(80, 80), (75, 80));
        assert_eq!(clamp_charge_thresholds(20, 40), (50, 55));
        assert_eq!(clamp_charge_thresholds(99, 100), (95, 100));
    }

    #[test]
    fn dell_partial_firmware_attributes_report_exact_per_attribute_presence() {
        let td = tempfile::tempdir().unwrap();
        let attrs = td
            .path()
            .join("class/firmware-attributes/dell-wmi-sysman/attributes");
        fs::create_dir_all(attrs.join("AdvBatteryChargeCfg")).unwrap();
        fs::write(attrs.join("AdvBatteryChargeCfg/current_value"), "Enabled\n").unwrap();

        let snap = PowerSnapshot::probe_from(td.path());
        assert!(snap.dell_attrs.available);
        assert!(snap.dell_attrs.has_adv_charge);
        assert!(!snap.dell_attrs.has_peak_shift);
        assert!(!snap.dell_attrs.has_peak_shift_threshold);
    }

    #[test]
    fn power_and_extended_monitor_config_defaults_roundtrip_cleanly() {
        let parsed: SolarConfig = toml::from_str(
            r#"
            [[display.outputs]]
            name = "DP-1"
            scale = 1.25
            "#,
        )
        .expect("legacy MonitorOutputConfig TOML must still deserialize");
        assert_eq!(parsed.display.outputs.len(), 1);
        assert_eq!(parsed.display.outputs[0].transform, "normal");
        assert_eq!(parsed.display.outputs[0].vrr, "off");
        assert!(parsed.display.outputs[0].enabled);
        assert!(!parsed.display.outputs[0].primary);
        assert_eq!(parsed.power.thermal_mode, "optimized");
        assert!(parsed.power.sync_os_power_profile);
        assert_eq!(parsed.power.low_battery_alert_pct, 20);
        assert!(!parsed.shell.transition_sound);
    }

    #[test]
    fn battery_extender_prev_state_json_roundtrips_and_skips_bundle_when_uncapped() {
        let prev = BatteryExtenderPrevState {
            brightness_pct: Some(82),
            turbo_disabled: Some(false),
            epp: Some("balance_performance".to_string()),
            os_profile: Some("balanced".to_string()),
            capped_turbo: true,
            trimmed_brightness: true,
        };
        let encoded = serde_json::to_vec(&prev).unwrap();
        let decoded: BatteryExtenderPrevState = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(prev, decoded);
        assert_eq!(
            extender_restore_bundle_args(&decoded),
            Some(("balance_performance", "1"))
        );

        // When cap_turbo was false, Restore must NOT call thermal-bundle at all.
        let no_cap = BatteryExtenderPrevState {
            capped_turbo: false,
            ..decoded.clone()
        };
        assert_eq!(extender_restore_bundle_args(&no_cap), None);

        // On VM lacking both EPP and turbo sysfs, Restore must skip thermal-bundle cleanly.
        let vm_state = BatteryExtenderPrevState {
            brightness_pct: Some(70),
            turbo_disabled: None,
            epp: None,
            os_profile: Some("balanced".to_string()),
            capped_turbo: true,
            trimmed_brightness: true,
        };
        assert_eq!(extender_restore_bundle_args(&vm_state), None);

        // Threshold-only battery with 60-80% respects saved Custom mode.
        let bat = BatteryTelemetry {
            start_threshold: Some(60),
            end_threshold: Some(80),
            has_end_threshold: true,
            ..Default::default()
        };
        assert_eq!(
            bat.effective_charge_mode(Some(BatteryChargeMode::Custom)),
            Some(BatteryChargeMode::Custom)
        );
        assert_eq!(
            bat.effective_charge_mode(Some(BatteryChargeMode::PrimarilyAc)),
            Some(BatteryChargeMode::PrimarilyAc)
        );
    }
}
