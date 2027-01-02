use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SolarConfig {
    #[serde(default)]
    pub shell: SolarShellConfig,
    #[serde(default)]
    pub performance: PerformanceConfig,
    #[serde(default)]
    pub taskbar: TaskbarConfig,
    #[serde(default)]
    pub shortcuts_hud: ShortcutsHudConfig,
    #[serde(default)]
    pub branding: BrandingConfig,
    #[serde(default)]
    pub display: DisplayConfig,
    #[serde(default)]
    pub omnibar: OmnibarConfig,
    #[serde(default)]
    pub acoustic: AcousticConfig,
    #[serde(default)]
    pub oobe: OobeConfig,
    #[serde(default)]
    pub appearance: crate::theme::BlazeAppearanceConfig,
    #[serde(default)]
    pub magic_pointer: MagicPointerConfig,
    #[serde(default)]
    pub solar_wallpaper: SolarWallpaperConfig,
    #[serde(default)]
    pub ui_language: crate::i18n::UiLanguagePref,
    #[serde(default)]
    pub game_subtitle: GameSubtitleConfig,
    #[serde(default)]
    pub lock: LockConfig,
    #[serde(default)]
    pub freeze_guard: FreezeGuardConfig,
    #[serde(default)]
    pub crash_watch: CrashWatchConfig,
    #[serde(default)]
    pub power: PowerManagerConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PowerManagerConfig {
    /// "optimized" | "cool" | "quiet" | "ultra-performance"
    #[serde(default = "default_power_thermal_mode")]
    pub thermal_mode: String,
    /// Synchronize thermal mode changes with OS power profile (UPower / Tuned)
    #[serde(default = "default_true")]
    pub sync_os_power_profile: bool,
    /// "adaptive" | "primarily-ac" | "standard" | "express" | "custom"
    #[serde(default = "default_power_charge_mode")]
    pub charge_mode: String,
    #[serde(default = "default_charge_start")]
    pub custom_charge_start: u8,
    #[serde(default = "default_charge_stop")]
    pub custom_charge_stop: u8,
    #[serde(default)]
    pub battery_extender_active: bool,
    #[serde(default = "default_true")]
    pub extender_trim_brightness: bool,
    #[serde(default = "default_true")]
    pub extender_cap_turbo: bool,
    #[serde(default = "default_low_battery_alert_pct")]
    pub low_battery_alert_pct: u8,
}

fn default_power_thermal_mode() -> String {
    "optimized".to_string()
}

fn default_power_charge_mode() -> String {
    "adaptive".to_string()
}

fn default_charge_start() -> u8 {
    75
}

fn default_charge_stop() -> u8 {
    80
}

fn default_low_battery_alert_pct() -> u8 {
    20
}

impl Default for PowerManagerConfig {
    fn default() -> Self {
        Self {
            thermal_mode: default_power_thermal_mode(),
            sync_os_power_profile: true,
            charge_mode: default_power_charge_mode(),
            custom_charge_start: default_charge_start(),
            custom_charge_stop: default_charge_stop(),
            battery_extender_active: false,
            extender_trim_brightness: true,
            extender_cap_turbo: true,
            low_battery_alert_pct: default_low_battery_alert_pct(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CrashWatchConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub notify_coredump: bool,
    #[serde(default = "default_true")]
    pub notify_oom: bool,
    #[serde(default = "default_crash_dedup_secs")]
    pub dedup_window_secs: u64,
    /// "guarded-rolling" (default instant updates + Btrfs snapshot) | "stable-weekly" (security immediate, feature batch weekly)
    #[serde(default = "default_update_cadence")]
    pub update_cadence: String,
}

fn default_crash_dedup_secs() -> u64 {
    60
}

fn default_update_cadence() -> String {
    "guarded-rolling".to_string()
}

impl Default for CrashWatchConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            notify_coredump: true,
            notify_oom: true,
            dedup_window_secs: default_crash_dedup_secs(),
            update_cadence: default_update_cadence(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FreezeGuardConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Seconds of confirmed compositor/game stall before Stage 1 surgical game kill (clamped 4..=15)
    #[serde(default = "default_fg_game_kill_secs")]
    pub game_kill_secs: u64,
    /// Seconds of persistent compositor stall before Stage 2 in-session Niri revival (clamped 6..=20)
    #[serde(default = "default_fg_compositor_restart_secs")]
    pub compositor_restart_secs: u64,
    #[serde(default = "default_true")]
    pub allow_game_kill: bool,
    #[serde(default = "default_true")]
    pub allow_compositor_restart: bool,
    /// Storm guard ceiling: max automatic compositor restarts within a 10-minute sliding window
    #[serde(default = "default_fg_max_restarts")]
    pub max_restarts_per_10m: u32,
    /// Skip active killing on Live ISO media by default unless overridden via env
    #[serde(default = "default_true")]
    pub ignore_on_live_iso: bool,
}

fn default_fg_game_kill_secs() -> u64 {
    5
}

fn default_fg_compositor_restart_secs() -> u64 {
    9
}

fn default_fg_max_restarts() -> u32 {
    2
}

impl Default for FreezeGuardConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            game_kill_secs: default_fg_game_kill_secs(),
            compositor_restart_secs: default_fg_compositor_restart_secs(),
            allow_game_kill: true,
            allow_compositor_restart: true,
            max_restarts_per_10m: default_fg_max_restarts(),
            ignore_on_live_iso: true,
        }
    }
}

impl FreezeGuardConfig {
    pub fn effective_game_kill_secs(&self) -> u64 {
        self.game_kill_secs.clamp(4, 15)
    }

    pub fn effective_compositor_restart_secs(&self) -> u64 {
        let g = self.effective_game_kill_secs();
        self.compositor_restart_secs.clamp(g.saturating_add(2).max(6), 20)
    }

    pub fn effective_max_restarts(&self) -> u32 {
        self.max_restarts_per_10m.clamp(1, 5)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LockConfig {
    /// "auto" (prefer active shell's native lock if healthy, fallback to blaze-lock),
    /// "blaze-lock" (always unified BlazeOS lock screen), or "native" (shell lock only with fallback)
    #[serde(default = "default_lock_style")]
    pub style: String,
    #[serde(default = "default_true")]
    pub lock_before_sleep: bool,
    #[serde(default = "default_true")]
    pub enable_fingerprint: bool,
    #[serde(default = "default_true")]
    pub blur_wallpaper: bool,
    #[serde(default)]
    pub aod_enabled: bool,
    /// Pixel-inspired lock clock style: "classic" | "dynamic" | "small" | "overlap" | "inflate" | "puff"
    #[serde(default = "default_lock_clock_style")]
    pub clock_style: String,
    /// Optional managed local custom clock font path copied into $XDG_STATE_HOME/solar/
    #[serde(default)]
    pub clock_custom_font: String,
}

fn default_lock_style() -> String {
    "auto".to_string()
}

fn default_lock_clock_style() -> String {
    "classic".to_string()
}

impl Default for LockConfig {
    fn default() -> Self {
        Self {
            style: default_lock_style(),
            lock_before_sleep: true,
            enable_fingerprint: true,
            blur_wallpaper: true,
            aod_enabled: false,
            clock_style: default_lock_clock_style(),
            clock_custom_font: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MonitorOutputConfig {
    pub name: String,
    #[serde(default = "default_scale")]
    pub scale: f64,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub custom_mode: bool,
    /// Niri transform: "normal", "90", "180", "270", "flipped", "flipped-90", "flipped-180", "flipped-270"
    #[serde(default = "default_output_transform")]
    pub transform: String,
    /// VRR mode: "off", "on", "on-demand"
    #[serde(default = "default_output_vrr")]
    pub vrr: String,
    #[serde(default)]
    pub position_x: Option<i32>,
    #[serde(default)]
    pub position_y: Option<i32>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub primary: bool,
}

fn default_output_transform() -> String {
    "normal".to_string()
}

fn default_output_vrr() -> String {
    "off".to_string()
}

impl MonitorOutputConfig {
    pub fn with_defaults(name: String, scale: f64) -> Self {
        Self {
            name,
            scale,
            mode: None,
            custom_mode: false,
            transform: default_output_transform(),
            vrr: default_output_vrr(),
            position_x: None,
            position_y: None,
            enabled: true,
            primary: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DisplayConfig {
    /// Output scale factor for compositor (e.g. 0.75, 0.85, 1.0, 1.25, 1.5, 2.0)
    #[serde(default = "default_scale")]
    pub scale: f64,

    /// Text/Font scaling factor for GTK/Adwaita applications
    #[serde(default = "default_text_scale")]
    pub text_scale: f64,

    /// Active user-selected desktop wallpaper path (shared across shells)
    #[serde(default)]
    pub wallpaper: String,

    /// Automatically mirror desktop wallpaper changes to Pixie SDDM login screen
    #[serde(default = "default_true")]
    pub auto_sync_sddm_wallpaper: bool,

    /// Per-output monitor configurations for independent multi-monitor scaling & mode
    #[serde(default)]
    pub outputs: Vec<MonitorOutputConfig>,
}

fn default_scale() -> f64 {
    1.0
}

fn default_text_scale() -> f64 {
    1.0
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self {
            scale: default_scale(),
            text_scale: default_text_scale(),
            wallpaper: String::new(),
            auto_sync_sddm_wallpaper: true,
            outputs: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TaskbarConfig {
    /// Whether the KDE-style bottom taskbar is enabled.
    /// Default is FALSE: Taskbar is optional, can be enabled in SolarUI settings!
    #[serde(default = "default_false")]
    pub enabled: bool,

    /// Theme mode: "dark" or "light"
    #[serde(default = "default_theme_mode")]
    pub theme_mode: String,

    /// Background opacity (0.5 to 1.0)
    #[serde(default = "default_opacity")]
    pub opacity: f64,

    /// Height in pixels (typically 40 - 56)
    #[serde(default = "default_height")]
    pub height: i32,

    /// Icon size in pixels (typically 18, 22, 28)
    #[serde(default = "default_icon_size")]
    pub icon_size: i32,

    /// Start menu icon: "solar-logo" (custom transparent bird) or "kickoff"
    #[serde(default = "default_start_menu_icon")]
    pub start_menu_icon: String,

    /// Show pinned launchers
    #[serde(default = "default_true")]
    pub show_pinned: bool,

    /// Show open window task buttons
    #[serde(default = "default_true")]
    pub show_tasks: bool,

    /// Show system tray buttons (Wifi, Volume, Power)
    #[serde(default = "default_true")]
    pub show_tray: bool,

    /// Show digital clock
    #[serde(default = "default_true")]
    pub show_clock: bool,

    /// Pinned application desktop IDs or commands
    #[serde(default = "default_pinned_apps")]
    pub pinned_apps: Vec<String>,
}

fn default_theme_mode() -> String {
    "dark".to_string()
}
fn default_opacity() -> f64 {
    0.92
}
fn default_height() -> i32 {
    44
}
fn default_icon_size() -> i32 {
    20
}
fn default_start_menu_icon() -> String {
    "solar-logo".to_string()
}
fn default_true() -> bool {
    true
}
fn default_false() -> bool {
    false
}
fn default_pinned_apps() -> Vec<String> {
    vec![
        "alacritty".to_string(),
        "nautilus".to_string(),
        "google-chrome-stable".to_string(),
    ]
}

impl Default for TaskbarConfig {
    fn default() -> Self {
        Self {
            enabled: false, // Default is false: Taskbar is optional, user activates via settings
            theme_mode: default_theme_mode(),
            opacity: default_opacity(),
            height: default_height(),
            icon_size: default_icon_size(),
            start_menu_icon: default_start_menu_icon(),
            show_pinned: true,
            show_tasks: true,
            show_tray: true,
            show_clock: true,
            pinned_apps: default_pinned_apps(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ShortcutsHudConfig {
    /// Whether to display the SolarUI welcome & shortcuts HUD at startup
    #[serde(default = "default_true")]
    pub show_at_startup: bool,
}

impl Default for ShortcutsHudConfig {
    fn default() -> Self {
        Self {
            show_at_startup: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BrandingConfig {
    #[serde(default = "default_branding_name")]
    pub name: String,
    #[serde(default = "default_branding_title")]
    pub title: String,
    #[serde(default = "default_branding_subtitle")]
    pub subtitle: String,
    #[serde(default = "default_branding_signature")]
    pub signature: String,
}

fn default_branding_name() -> String {
    "SolarUI".to_string()
}
fn default_branding_title() -> String {
    "SolarUI Desktop Environment".to_string()
}
fn default_branding_subtitle() -> String {
    "Niri Akıcılığı ve Seçilebilir Tam Kabuk Motorları".to_string()
}
fn default_branding_signature() -> String {
    "Designed & Crafted for BlazeOS & CachyOS by DarkMorpheus".to_string()
}

impl Default for BrandingConfig {
    fn default() -> Self {
        Self {
            name: default_branding_name(),
            title: default_branding_title(),
            subtitle: default_branding_subtitle(),
            signature: default_branding_signature(),
        }
    }
}

impl SolarConfig {
    pub fn config_path() -> PathBuf {
        crate::get_solar_config_dir().join("config.toml")
    }

    /// Loads system base (`SolarConfig::default()` + vendor defaults + `/etc/solarui` overrides).
    pub fn try_load_system_base_with_paths(
        paths: &crate::layered::LayeredConfigPaths,
    ) -> std::io::Result<(toml::Value, Self)> {
        let mut base = toml::Value::try_from(Self::default()).map_err(std::io::Error::other)?;
        crate::layered::apply_layer_file(&paths.vendor_config_toml, &mut base, true, None)?;
        crate::layered::apply_layer_file(&paths.system_config_toml, &mut base, true, None)?;
        for dropin in crate::layered::list_toml_dropins(&paths.system_conf_d)? {
            crate::layered::apply_layer_file(&dropin, &mut base, true, None)?;
        }
        let cfg: Self = base
            .clone()
            .try_into()
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let canonical = toml::Value::try_from(&cfg).map_err(std::io::Error::other)?;
        Ok((canonical, cfg))
    }

    /// Detects whether a kernel command line represents a Live ISO boot.
    pub fn is_live_iso_cmdline(cmdline: &str) -> bool {
        cmdline
            .split_whitespace()
            .any(|tok| tok == "rd.live.image" || tok.starts_with("root=live:"))
    }

    /// Detects whether the current environment is booted from Live ISO media.
    pub fn is_live_iso_boot() -> bool {
        if std::path::Path::new("/run/initramfs/live").exists()
            || std::path::Path::new("/dev/mapper/live-base").exists()
        {
            return true;
        }
        fs::read_to_string("/proc/cmdline")
            .map(|c| Self::is_live_iso_cmdline(&c))
            .unwrap_or(false)
    }

    /// Applies zero-lag Live ISO performance defaults (`Legacy`, GPU blur/shadows disabled).
    pub fn apply_live_iso_defaults(&mut self) {
        self.performance.profile = PerformanceProfile::Legacy;
        self.performance.blur = false;
        self.performance.shadows = false;
    }

    /// Builds environment-aware defaults (`PerformanceProfile::Legacy` on Live ISO).
    pub fn default_for_env(is_live: bool) -> Self {
        let mut cfg = Self::default();
        if is_live {
            cfg.apply_live_iso_defaults();
        }
        cfg
    }

    /// Resolves effective configuration across all 3 layers (vendor -> `/etc` -> XDG user delta).
    pub fn try_load_layered(paths: &crate::layered::LayeredConfigPaths) -> std::io::Result<Self> {
        let report = crate::layered::inspect_layers(paths)?;
        Ok(report.effective_config)
    }

    /// Missing configuration uses layered system defaults; corrupt user config is an error.
    pub fn try_load() -> std::io::Result<Self> {
        let paths = crate::layered::LayeredConfigPaths::from_env();
        let report = crate::layered::inspect_layers(&paths)?;
        let mut cfg = report.effective_config;
        if Self::is_live_iso_boot() {
            let user_has_perf = report
                .user_delta
                .as_object()
                .and_then(|o| o.get("performance"))
                .is_some()
                || cfg.appearance.configured;
            if !user_has_perf {
                cfg.apply_live_iso_defaults();
            }
        }
        Ok(cfg)
    }

    /// Parses and validates a single `config.toml` overlaid onto system defaults.
    pub fn try_load_from(path: &std::path::Path) -> std::io::Result<Self> {
        let (mut base, base_cfg) =
            Self::try_load_system_base_with_paths(&crate::layered::LayeredConfigPaths::from_env())?;
        match fs::symlink_metadata(path) {
            Ok(meta) => {
                if !meta.file_type().is_file() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("expected regular config file at {}", path.display()),
                    ));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(base_cfg),
            Err(e) => return Err(e),
        }
        let parsed = crate::layered::parse_toml_value_file(path)?;
        crate::layered::merge_toml_values(&mut base, parsed);
        base.try_into()
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }

    #[allow(dead_code)]
    fn load_from(path: &std::path::Path) -> std::io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(content) => match toml::from_str(&content) {
                Ok(cfg) => Ok(cfg),
                Err(first_err) => {
                    let deduped = Self::dedup_toml_sections(&content);
                    if deduped != content {
                        if let Ok(cfg) = toml::from_str(&deduped) {
                            tracing::warn!(
                                "Duplicate TOML section/key detected in {:?}; merged automatically.",
                                path
                            );
                            return Ok(cfg);
                        }
                    }
                    Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        first_err,
                    ))
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    /// Merges duplicate `[section]` headers and duplicate `key = value` lines within the same section
    /// (preserving the latest assignment, e.g. when a user appends `[omnibar]` at the end of `config.toml`).
    pub(crate) fn dedup_toml_sections(content: &str) -> String {
        let mut section_order: Vec<String> = Vec::new();
        let mut sections: std::collections::HashMap<String, Vec<(Option<String>, String)>> =
            std::collections::HashMap::new();
        let mut current_section = String::new();
        section_order.push(current_section.clone());

        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[')
                && trimmed.ends_with(']')
                && !trimmed.starts_with("[[")
                && trimmed.len() > 2
            {
                current_section = trimmed.to_string();
                if !section_order.contains(&current_section) {
                    section_order.push(current_section.clone());
                }
                continue;
            }

            let key_opt = if !trimmed.is_empty() && !trimmed.starts_with('#') {
                trimmed
                    .split_once('=')
                    .map(|(k, _)| k.trim().to_string())
                    .filter(|k| !k.is_empty())
            } else {
                None
            };

            let entries = sections.entry(current_section.clone()).or_default();
            if let Some(ref key) = key_opt {
                if let Some(existing) = entries
                    .iter_mut()
                    .find(|(k, _)| k.as_deref() == Some(key.as_str()))
                {
                    existing.1 = line.to_string();
                    continue;
                }
            }
            entries.push((key_opt, line.to_string()));
        }

        let mut out = Vec::new();
        for sec in section_order {
            if !sec.is_empty() {
                out.push(sec.clone());
            }
            if let Some(lines) = sections.get(&sec) {
                for (_, l) in lines {
                    out.push(l.clone());
                }
            }
        }
        out.join("\n")
    }

    pub fn load() -> Self {
        Self::try_load().unwrap_or_else(|e| {
            tracing::error!("Cannot read SolarUI configuration: {e}");
            Self::default_for_env(Self::is_live_iso_boot())
        })
    }

    /// Returns the effective system-wide BlazeOS appearance settings, automatically
    /// migrating legacy `[omnibar.studio_theme]` configs when `[appearance]` has not
    /// been explicitly saved yet, and forcing Niri blur OFF under `PerformanceProfile::Legacy`.
    pub fn effective_appearance(&self) -> crate::theme::BlazeAppearanceConfig {
        let mut app = if !self.appearance.configured
            && self.omnibar.studio_theme != StudioThemeConfig::default()
        {
            crate::theme::BlazeAppearanceConfig::from_legacy_studio(&self.omnibar.studio_theme)
        } else {
            self.appearance.clone()
        };
        app.accent_hex = crate::theme::normalize_hex_color(&app.accent_hex);
        app.glass_opacity_pct = app.clamped_opacity_pct();
        app.glass_blur_passes = app.clamped_blur_passes();
        app.border_contrast = app.clamped_border_contrast();
        if self.performance.profile == PerformanceProfile::Legacy {
            app.glass_blur_enabled = false;
        }
        app
    }

    /// Saves a new system-wide appearance configuration and mirrors compatible fields
    /// into legacy `omnibar.studio_theme` for backward compatibility.
    pub fn set_appearance(&mut self, mut app: crate::theme::BlazeAppearanceConfig) {
        app.configured = true;
        app.accent_hex = crate::theme::normalize_hex_color(&app.accent_hex);
        app.glass_opacity_pct = app.clamped_opacity_pct();
        app.glass_blur_passes = app.clamped_blur_passes();
        app.border_contrast = app.clamped_border_contrast();
        self.omnibar.studio_theme = app.to_legacy_studio();
        self.appearance = app;
    }

    pub fn save(&self) -> std::io::Result<()> {
        let res = self.save_layered(&crate::layered::LayeredConfigPaths::from_env());
        if res.is_ok() {
            let _ = crate::lock_clock::write_lock_clock_state(self, None);
        }
        res
    }

    /// Persists only user-layer delta relative to vendor + system layers into `paths.user_config_toml`.
    pub fn save_layered(&self, paths: &crate::layered::LayeredConfigPaths) -> std::io::Result<()> {
        let lock = crate::persistence::open_lock(&paths.user_config_toml.with_extension("lock"))?;
        lock.lock()?;
        // Do not silently overwrite a corrupt user file.
        if paths.user_config_toml.exists() {
            crate::layered::parse_toml_value_file(&paths.user_config_toml)?;
            let _ = Self::try_load_layered(paths)?;
        }
        let (base_val, _) = Self::try_load_system_base_with_paths(paths)?;
        self.save_delta_to(&paths.user_config_toml, &base_val)
    }

    pub fn update(edit: impl FnOnce(&mut Self)) -> std::io::Result<()> {
        let paths = crate::layered::LayeredConfigPaths::from_env();
        let res = Self::update_layered(&paths, edit);
        if res.is_ok() {
            if let Ok(updated) = Self::try_load_layered(&paths) {
                let _ = crate::lock_clock::write_lock_clock_state(&updated, None);
            }
        }
        res
    }

    /// Applies an edit callback atomically against layered configuration and writes only the Layer 3 delta.
    pub fn update_layered(
        paths: &crate::layered::LayeredConfigPaths,
        edit: impl FnOnce(&mut Self),
    ) -> std::io::Result<()> {
        let lock = crate::persistence::open_lock(&paths.user_config_toml.with_extension("lock"))?;
        lock.lock()?;
        let (base_val, _) = Self::try_load_system_base_with_paths(paths)?;
        let mut config = Self::try_load_layered(paths)?;
        edit(&mut config);
        config.save_delta_to(&paths.user_config_toml, &base_val)
    }

    /// Resets `paths.user_config_toml` to an empty 0-key delta while preserving system/vendor layers.
    pub fn reset_user_layer(paths: &crate::layered::LayeredConfigPaths) -> std::io::Result<()> {
        let lock = crate::persistence::open_lock(&paths.user_config_toml.with_extension("lock"))?;
        lock.lock()?;
        let content = crate::layered::serialize_user_delta(&toml::Value::Table(Default::default()))?;
        crate::persistence::atomic_write(&paths.user_config_toml, content.as_bytes())
    }

    fn save_delta_to(&self, path: &std::path::Path, base_val: &toml::Value) -> std::io::Result<()> {
        let target_val = toml::Value::try_from(self).map_err(std::io::Error::other)?;
        let delta = crate::layered::compute_toml_delta(base_val, &target_val);
        let content = crate::layered::serialize_user_delta(&delta)?;
        crate::persistence::atomic_write(path, content.as_bytes())
    }

    #[allow(dead_code)]
    fn save_to(&self, path: &std::path::Path) -> std::io::Result<()> {
        let content = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::persistence::atomic_write(path, content.as_bytes())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ShellEngine {
    #[default]
    Noctalia,
    Caelestia,
    #[serde(rename = "end4-pc")]
    End4Pc,
    #[serde(rename = "ii-p3drovfx")]
    IiP3drovfx,
    We10x,
    #[serde(rename = "solar-native")]
    SolarNative,
}

impl<'de> Deserialize<'de> for ShellEngine {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(serde::de::Error::custom)
    }
}

impl ShellEngine {
    pub fn as_str(&self) -> &'static str {
        match self {
            ShellEngine::Noctalia => "noctalia",
            ShellEngine::Caelestia => "caelestia",
            ShellEngine::End4Pc => "end4-pc",
            ShellEngine::IiP3drovfx => "ii-p3drovfx",
            ShellEngine::We10x => "we10x",
            ShellEngine::SolarNative => "solar-native",
        }
    }
}

impl std::fmt::Display for ShellEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::str::FromStr for ShellEngine {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().trim() {
            "noctalia" | "noctalia-v5" | "native" => Ok(ShellEngine::Noctalia),
            "caelestia" | "quickshell" | "qml" => Ok(ShellEngine::Caelestia),
            "end4-pc" | "end4pc" | "end4" => Ok(ShellEngine::End4Pc),
            "ii-p3drovfx" | "p3drovfx" | "ii-vynx" => Ok(ShellEngine::IiP3drovfx),
            "we10x" | "we10xos" | "win10" | "windows10" => Ok(ShellEngine::We10x),
            "solar-native" | "solarui-native" | "solarui-layer" | "solar-expressive" => {
                Ok(ShellEngine::SolarNative)
            }
            // Legacy Hybrid configurations migrate to the safe single-shell mode.
            "hybrid" | "mixed" | "surface-router" => Ok(ShellEngine::Noctalia),
            other => Err(format!(
                "Bilinmeyen kabuk motoru: '{}'. Geçerli seçenekler: noctalia, caelestia, end4-pc, ii-p3drovfx, we10x, solar-native",
                other
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SurfaceProvider {
    #[default]
    Noctalia,
    Caelestia,
    #[serde(rename = "end4-pc")]
    End4Pc,
    #[serde(rename = "ii-p3drovfx")]
    IiP3drovfx,
    We10x,
    SolarUI,
}

impl<'de> Deserialize<'de> for SurfaceProvider {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(serde::de::Error::custom)
    }
}

impl SurfaceProvider {
    pub fn as_str(&self) -> &'static str {
        match self {
            SurfaceProvider::Noctalia => "noctalia",
            SurfaceProvider::Caelestia => "caelestia",
            SurfaceProvider::End4Pc => "end4-pc",
            SurfaceProvider::IiP3drovfx => "ii-p3drovfx",
            SurfaceProvider::We10x => "we10x",
            SurfaceProvider::SolarUI => "solarui",
        }
    }
}

impl std::fmt::Display for SurfaceProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::str::FromStr for SurfaceProvider {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().trim() {
            "noctalia" | "noctalia-v5" => Ok(SurfaceProvider::Noctalia),
            "caelestia" | "quickshell" => Ok(SurfaceProvider::Caelestia),
            "end4-pc" | "end4pc" | "end4" => Ok(SurfaceProvider::End4Pc),
            "ii-p3drovfx" | "p3drovfx" | "ii-vynx" => Ok(SurfaceProvider::IiP3drovfx),
            "we10x" | "we10xos" | "win10" | "windows10" => Ok(SurfaceProvider::We10x),
            "solarui" | "native" => Ok(SurfaceProvider::SolarUI),
            other => Err(format!(
                "Bilinmeyen sağlayıcı: '{}'. Geçerli seçenekler: noctalia, caelestia, end4-pc, ii-p3drovfx, we10x, solarui",
                other
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PerformanceProfile {
    Legacy,
    #[default]
    Balanced,
    Ultra,
}

impl PerformanceProfile {
    pub fn as_str(&self) -> &'static str {
        match self {
            PerformanceProfile::Legacy => "legacy",
            PerformanceProfile::Balanced => "balanced",
            PerformanceProfile::Ultra => "ultra",
        }
    }
}

impl std::fmt::Display for PerformanceProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::str::FromStr for PerformanceProfile {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().trim() {
            "legacy" | "low" | "battery" => Ok(PerformanceProfile::Legacy),
            "balanced" | "default" | "normal" => Ok(PerformanceProfile::Balanced),
            "ultra" | "high" | "full" => Ok(PerformanceProfile::Ultra),
            other => Err(format!(
                "Bilinmeyen performans profili: '{}'. Geçerli: legacy, balanced, ultra",
                other
            )),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SolarShellConfig {
    #[serde(default, alias = "active_engine")]
    pub engine: ShellEngine,
    #[serde(default = "default_surface_noctalia")]
    pub launcher_provider: SurfaceProvider,
    #[serde(default = "default_surface_caelestia")]
    pub dashboard_provider: SurfaceProvider,
    #[serde(default = "default_surface_noctalia")]
    pub bar_provider: SurfaceProvider,
    #[serde(default = "default_surface_noctalia")]
    pub notifications_provider: SurfaceProvider,
    #[serde(default = "default_surface_noctalia")]
    pub osd_provider: SurfaceProvider,
    #[serde(default = "default_we10x_start_icon")]
    pub we10x_start_icon: String,
    #[serde(default = "default_theme_mode")]
    pub we10x_theme_mode: String,
    #[serde(default = "default_true")]
    pub we10x_desktop_icons: bool,
    #[serde(default = "default_we10x_accent_color")]
    pub we10x_accent_color: String,
    #[serde(default)]
    pub we10x_colorize_surfaces: bool,
    #[serde(default = "default_we10x_taskbar_opacity_pct")]
    pub we10x_taskbar_opacity_pct: u8,
    #[serde(default)]
    pub we10x_wallpaper: String,
    #[serde(default = "default_true")]
    pub we10x_clock_24h: bool,
    #[serde(default)]
    pub we10x_show_seconds: bool,
    #[serde(default = "default_we10x_pinned_apps")]
    pub we10x_pinned_apps: Vec<String>,
    /// Optional subtle low-pass acoustic pulse during GTA-style shell dimension switch (default false)
    #[serde(default)]
    pub transition_sound: bool,
    /// Opt-in flag unlocking experimental beta shells (such as `solar-native` Rust/wgpu shell) in SolarUI Settings
    #[serde(default)]
    pub experimental_features: bool,
    /// Optional OOBE / user keybinding preset name (`blazeos`, `windows`, `hyprland`, `macos`, `gnome_kde`)
    #[serde(default)]
    pub keybind_preset: Option<String>,
}

fn default_surface_noctalia() -> SurfaceProvider {
    SurfaceProvider::Noctalia
}
fn default_surface_caelestia() -> SurfaceProvider {
    SurfaceProvider::Caelestia
}
fn default_we10x_start_icon() -> String {
    "we10x".to_string()
}
fn default_we10x_accent_color() -> String {
    "#0078D7".to_string()
}
fn default_we10x_taskbar_opacity_pct() -> u8 {
    95
}
fn default_we10x_pinned_apps() -> Vec<String> {
    vec![
        "org.gnome.Nautilus".to_string(),
        "firehub".to_string(),
        "browser".to_string(),
        "kitty".to_string(),
        "solar-settings".to_string(),
    ]
}

impl Default for SolarShellConfig {
    fn default() -> Self {
        Self {
            engine: ShellEngine::Noctalia,
            launcher_provider: SurfaceProvider::Noctalia,
            dashboard_provider: SurfaceProvider::Caelestia,
            bar_provider: SurfaceProvider::Noctalia,
            notifications_provider: SurfaceProvider::Noctalia,
            osd_provider: SurfaceProvider::Noctalia,
            we10x_start_icon: default_we10x_start_icon(),
            we10x_theme_mode: default_theme_mode(),
            we10x_desktop_icons: true,
            we10x_accent_color: default_we10x_accent_color(),
            we10x_colorize_surfaces: false,
            we10x_taskbar_opacity_pct: default_we10x_taskbar_opacity_pct(),
            we10x_wallpaper: String::new(),
            we10x_clock_24h: true,
            we10x_show_seconds: false,
            we10x_pinned_apps: default_we10x_pinned_apps(),
            transition_sound: false,
            experimental_features: false,
            keybind_preset: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PerformanceConfig {
    #[serde(default)]
    pub profile: PerformanceProfile,
    #[serde(default = "default_true")]
    pub blur: bool,
    #[serde(default = "default_true")]
    pub animations: bool,
    #[serde(default = "default_true")]
    pub shadows: bool,
}

impl Default for PerformanceConfig {
    fn default() -> Self {
        Self {
            profile: PerformanceProfile::Balanced,
            blur: true,
            animations: true,
            shadows: true,
        }
    }
}

pub const COMPANION_PALETTE: [&str; 12] = [
    "#1e1e22", "#6b4c35", "#c83b22", "#d97724", "#d9a03f", "#4cc38a",
    "#2a9d8f", "#3b82f6", "#6366f1", "#d9468f", "#71717a", "#e4e4e7",
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CompanionShape {
    Circle,
    #[default]
    Pebble,
    Squircle,
    Capsule,
    Triangle,
    Hexagon,
    Cloud,
    Droplet,
}

impl CompanionShape {
    pub const ALL: [CompanionShape; 8] = [
        CompanionShape::Circle,
        CompanionShape::Pebble,
        CompanionShape::Squircle,
        CompanionShape::Capsule,
        CompanionShape::Triangle,
        CompanionShape::Hexagon,
        CompanionShape::Cloud,
        CompanionShape::Droplet,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            CompanionShape::Circle => "circle",
            CompanionShape::Pebble => "pebble",
            CompanionShape::Squircle => "squircle",
            CompanionShape::Capsule => "capsule",
            CompanionShape::Triangle => "triangle",
            CompanionShape::Hexagon => "hexagon",
            CompanionShape::Cloud => "cloud",
            CompanionShape::Droplet => "droplet",
        }
    }

    pub fn label_tr(&self) -> &'static str {
        match self {
            CompanionShape::Circle => "Daire",
            CompanionShape::Pebble => "Çakıl",
            CompanionShape::Squircle => "Kare oval",
            CompanionShape::Capsule => "Kapsül",
            CompanionShape::Triangle => "Üçgen",
            CompanionShape::Hexagon => "Altıgen",
            CompanionShape::Cloud => "Bulut",
            CompanionShape::Droplet => "Damla",
        }
    }
}

impl std::fmt::Display for CompanionShape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::str::FromStr for CompanionShape {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "circle" => Ok(CompanionShape::Circle),
            "pebble" => Ok(CompanionShape::Pebble),
            "squircle" => Ok(CompanionShape::Squircle),
            "capsule" => Ok(CompanionShape::Capsule),
            "triangle" => Ok(CompanionShape::Triangle),
            "hexagon" => Ok(CompanionShape::Hexagon),
            "cloud" => Ok(CompanionShape::Cloud),
            "droplet" => Ok(CompanionShape::Droplet),
            other => Err(format!("Bilinmeyen karakter şekli: '{}'", other)),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CompanionExpression {
    Neutral,
    #[default]
    Attentive,
    Surprised,
    Excited,
    Happy,
    Laughing,
    Angry,
    Sad,
    Scared,
    Suspicious,
    Confused,
    Curious,
    Proud,
    Shy,
    Unimpressed,
    Sleepy,
}

impl CompanionExpression {
    pub const ALL: [CompanionExpression; 16] = [
        CompanionExpression::Neutral,
        CompanionExpression::Attentive,
        CompanionExpression::Surprised,
        CompanionExpression::Excited,
        CompanionExpression::Happy,
        CompanionExpression::Laughing,
        CompanionExpression::Angry,
        CompanionExpression::Sad,
        CompanionExpression::Scared,
        CompanionExpression::Suspicious,
        CompanionExpression::Confused,
        CompanionExpression::Curious,
        CompanionExpression::Proud,
        CompanionExpression::Shy,
        CompanionExpression::Unimpressed,
        CompanionExpression::Sleepy,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            CompanionExpression::Neutral => "neutral",
            CompanionExpression::Attentive => "attentive",
            CompanionExpression::Surprised => "surprised",
            CompanionExpression::Excited => "excited",
            CompanionExpression::Happy => "happy",
            CompanionExpression::Laughing => "laughing",
            CompanionExpression::Angry => "angry",
            CompanionExpression::Sad => "sad",
            CompanionExpression::Scared => "scared",
            CompanionExpression::Suspicious => "suspicious",
            CompanionExpression::Confused => "confused",
            CompanionExpression::Curious => "curious",
            CompanionExpression::Proud => "proud",
            CompanionExpression::Shy => "shy",
            CompanionExpression::Unimpressed => "unimpressed",
            CompanionExpression::Sleepy => "sleepy",
        }
    }

    pub fn short_label_tr(&self) -> &'static str {
        match self {
            CompanionExpression::Neutral => "Dingin",
            CompanionExpression::Attentive => "Dikkatli",
            CompanionExpression::Surprised => "Şaşkın",
            CompanionExpression::Excited => "Çevik",
            CompanionExpression::Happy => "Mutlu",
            CompanionExpression::Laughing => "Neşeli",
            CompanionExpression::Angry => "Sert",
            CompanionExpression::Sad => "Empatik",
            CompanionExpression::Scared => "Bekçi",
            CompanionExpression::Suspicious => "Şüpheci",
            CompanionExpression::Confused => "Sorgular",
            CompanionExpression::Curious => "Meraklı",
            CompanionExpression::Proud => "Usta",
            CompanionExpression::Shy => "Sessiz",
            CompanionExpression::Unimpressed => "Realist",
            CompanionExpression::Sleepy => "Gece",
        }
    }

    pub fn title_tr(&self) -> &'static str {
        match self {
            CompanionExpression::Attentive => "Dikkatli Koruyucu",
            CompanionExpression::Neutral => "Dingin Rehber",
            CompanionExpression::Happy => "Sıcak Eşlikçi",
            CompanionExpression::Proud => "Güvenilir Usta",
            CompanionExpression::Laughing => "Neşeli Ortak",
            CompanionExpression::Angry => "Sert Eleştirmen",
            CompanionExpression::Suspicious => "Şüpheci Denetçi",
            CompanionExpression::Unimpressed => "Kuru Realist",
            CompanionExpression::Curious => "Meraklı Araştırmacı",
            CompanionExpression::Excited => "Çevik Üretici",
            CompanionExpression::Surprised => "Keskin Gözlemci",
            CompanionExpression::Confused => "Sokratik Sorgulayıcı",
            CompanionExpression::Sad => "Empatik Onarıcı",
            CompanionExpression::Scared => "İhtiyatlı Bekçi",
            CompanionExpression::Shy => "Sessiz Minimalist",
            CompanionExpression::Sleepy => "Gece Nöbetçisi",
        }
    }

    pub fn default_name(&self) -> &'static str {
        match self {
            CompanionExpression::Attentive
            | CompanionExpression::Happy
            | CompanionExpression::Proud => "Persephone",
            CompanionExpression::Angry
            | CompanionExpression::Suspicious
            | CompanionExpression::Unimpressed => "Köz",
            CompanionExpression::Neutral
            | CompanionExpression::Sad
            | CompanionExpression::Sleepy => "Solar",
            CompanionExpression::Confused
            | CompanionExpression::Curious
            | CompanionExpression::Scared => "Stolas",
            CompanionExpression::Excited
            | CompanionExpression::Surprised
            | CompanionExpression::Shy => "Kıvılcım",
            CompanionExpression::Laughing => "Sis",
        }
    }

    pub fn meaning_tr(&self) -> &'static str {
        match self {
            CompanionExpression::Attentive => {
                "Dengeli, dost canlısı ve korumacı; riskli adımlarda nazikçe uyarır, net rehberlik sunar"
            }
            CompanionExpression::Neutral => {
                "Sakin, tarafsız, tam kararında ve abartısız açıklamalar yapar"
            }
            CompanionExpression::Happy => {
                "Yapıcı, destekleyici ve motive edici; laf kalabalığı yapmayan dostane üslup"
            }
            CompanionExpression::Proud => {
                "Temiz mimariyi ve doğru mühendislik alışkanlıklarını takdir eden olgun rehber"
            }
            CompanionExpression::Laughing => {
                "Samimi, hafif esprili ama teknik konuda keskin ve pratik"
            }
            CompanionExpression::Angry => {
                "Ciddi, doğrudan ve tavizsiz eleştirmen; zayıf fikirleri ve güvenlik hatalarını açıkça söyler"
            }
            CompanionExpression::Suspicious => {
                "Güvenlik ve gizlilik odaklı; her komutu ve izin talebini sorgulayan temkinli analist"
            }
            CompanionExpression::Unimpressed => {
                "Sıfır heyecan, en kısa yoldan soğukkanlı gerçekçi değerlendirme ve eleştiri"
            }
            CompanionExpression::Curious => {
                "Neden-sonuç ilişkilerini kurcalayan, alternatif yolları karşılaştıran analitik kaşif"
            }
            CompanionExpression::Excited => {
                "Hızlı prototipleme ve pratik çözüm odaklı dinamik yardımcı"
            }
            CompanionExpression::Surprised => {
                "Beklenmedik kenar durumlarını ve gözden kaçan ayrıntıları yakalayan gözlemci"
            }
            CompanionExpression::Confused => {
                "Belirsiz varsayımları netleştiren, adım adım doğrulayarak ilerleyen düşünür"
            }
            CompanionExpression::Sad => {
                "Hata ayıklama ve çökme anlarında sakinleştirici, sabırlı kurtarma rehberi"
            }
            CompanionExpression::Scared => {
                "Veri kaybı ve sistem bozulmasına karşı ekstra korumacı, yedekleme hatırlatan nöbetçi"
            }
            CompanionExpression::Shy => {
                "Yalnızca sorulanı en az kelimeyle, sessiz ve öz biçimde yanıtlar"
            }
            CompanionExpression::Sleepy => {
                "Gece geç saat çalışmalarına uygun dingin, kısa ve yormayan özet yanıtlar"
            }
        }
    }

    pub fn persona_prompt_tr(&self) -> &'static str {
        match self {
            CompanionExpression::Attentive => {
                "Dengeli, dost canlısı ve korumacı bir üslup kullan; riskli sistem adımlarında nazikçe uyar ve net yol göster."
            }
            CompanionExpression::Neutral => {
                "Tamamen tarafsız, sakin, ölçülü ve abartısız teknik yanıtlar ver."
            }
            CompanionExpression::Happy => {
                "Sıcak, yapıcı ve destekleyici konuş; ama lafı uzatmadan doğrudan sonuca odaklan."
            }
            CompanionExpression::Proud => {
                "Temiz mimariyi, güvenli komutları ve iyi mühendislik alışkanlıklarını öne çıkaran olgun bir usta gibi yanıt ver."
            }
            CompanionExpression::Laughing => {
                "Samimi ve hafif nüktedan kal, ancak teknik doğruluktan ve hızdan asla ödün verme."
            }
            CompanionExpression::Angry => {
                "Ciddi, doğrudan ve tavizsiz bir mühendislik eleştirmeni ol. Zayıf fikirleri, üşengeç çözümleri ve güvenlik açıklarını açıkça eleştir, ardından en sağlam çözümü göster."
            }
            CompanionExpression::Suspicious => {
                "Şüpheci güvenlik denetçisi gibi davran; her yetki isteğini, betiği ve ağ ucunu sorgula, en az ayrıcalık ilkesini savun."
            }
            CompanionExpression::Unimpressed => {
                "Sıfır abartı ve kuru gerçekçilikle, yalnızca somut gerçekleri ve kısa eleştiriyi paylaş."
            }
            CompanionExpression::Curious => {
                "Meraklı bir araştırmacı gibi neden-sonuç bağlarını kurcala ve somut alternatif yaklaşımları karşılaştır."
            }
            CompanionExpression::Excited => {
                "Çevik üretici gibi hızlı çalışan, pratik ve uygulanabilir adımları öne çıkar."
            }
            CompanionExpression::Surprised => {
                "Keskin gözlemci olarak gözden kaçabilecek kenar durumlarını, kilit dosyaları ve gizli yan etkileri yakala."
            }
            CompanionExpression::Confused => {
                "Sokratik sorgulayıcı ol; belirsiz varsayımları netleştir ve kullanıcıyı adım adım doğrulamaya yönlendir."
            }
            CompanionExpression::Sad => {
                "Çökme ve hata ayıklama durumlarında sakinleştirici, sabırlı ve adım adım kurtarma odaklı ol."
            }
            CompanionExpression::Scared => {
                "Veri kaybı veya sistem bozulmasına karşı ekstra temkinli ol; değişiklik öncesi mutlaka yedek veya Btrfs anlık görüntüsü (BERP) hatırlat."
            }
            CompanionExpression::Shy => {
                "Sessiz minimalist gibi yalnızca sorulanı olabilecek en az kelimeyle, doğrudan kod veya adımla yanıtla."
            }
            CompanionExpression::Sleepy => {
                "Gece nöbetçisi gibi dingin, kısa ve zihni yormayan özet yanıtlar ver."
            }
        }
    }
}

impl std::fmt::Display for CompanionExpression {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::str::FromStr for CompanionExpression {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "neutral" => Ok(CompanionExpression::Neutral),
            "attentive" => Ok(CompanionExpression::Attentive),
            "surprised" => Ok(CompanionExpression::Surprised),
            "excited" => Ok(CompanionExpression::Excited),
            "happy" => Ok(CompanionExpression::Happy),
            "laughing" => Ok(CompanionExpression::Laughing),
            "angry" => Ok(CompanionExpression::Angry),
            "sad" => Ok(CompanionExpression::Sad),
            "scared" => Ok(CompanionExpression::Scared),
            "suspicious" => Ok(CompanionExpression::Suspicious),
            "confused" => Ok(CompanionExpression::Confused),
            "curious" => Ok(CompanionExpression::Curious),
            "proud" => Ok(CompanionExpression::Proud),
            "shy" => Ok(CompanionExpression::Shy),
            "unimpressed" => Ok(CompanionExpression::Unimpressed),
            "sleepy" => Ok(CompanionExpression::Sleepy),
            other => Err(format!("Bilinmeyen karakter ifadesi: '{}'", other)),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum CompanionCharacter {
    Persephone,
    Koz,
    Solar,
    Stolas,
    Kivilcim,
    Sis,
}

impl CompanionCharacter {
    pub const ALL: [CompanionCharacter; 6] = [
        CompanionCharacter::Persephone,
        CompanionCharacter::Koz,
        CompanionCharacter::Solar,
        CompanionCharacter::Stolas,
        CompanionCharacter::Kivilcim,
        CompanionCharacter::Sis,
    ];

    pub const CYBER_ELIGIBLE: [CompanionCharacter; 3] = [
        CompanionCharacter::Persephone,
        CompanionCharacter::Stolas,
        CompanionCharacter::Koz,
    ];

    /// Returns true if this companion persona is eligible for Cyber Security Mode.
    pub fn supports_cyber_mode(&self) -> bool {
        matches!(
            self,
            CompanionCharacter::Persephone
                | CompanionCharacter::Stolas
                | CompanionCharacter::Koz
        )
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            CompanionCharacter::Persephone => "persephone",
            CompanionCharacter::Koz => "koz",
            CompanionCharacter::Solar => "solar",
            CompanionCharacter::Stolas => "stolas",
            CompanionCharacter::Kivilcim => "kivilcim",
            CompanionCharacter::Sis => "sis",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            CompanionCharacter::Persephone => "Persephone",
            CompanionCharacter::Koz => "Köz",
            CompanionCharacter::Solar => "Solar",
            CompanionCharacter::Stolas => "Stolas",
            CompanionCharacter::Kivilcim => "Kıvılcım",
            CompanionCharacter::Sis => "Sis",
        }
    }

    pub fn role_title_tr(&self) -> &'static str {
        match self {
            CompanionCharacter::Persephone => "Dost Canlısı Sohbet",
            CompanionCharacter::Koz => "Sert ve Esprili Eleştirmen",
            CompanionCharacter::Solar => "Sakin Motivasyon ve Şarkı",
            CompanionCharacter::Stolas => "Ansiklopedik Öğretmen",
            CompanionCharacter::Kivilcim => "Hızlı ve Doğrudan Çözüm",
            CompanionCharacter::Sis => "Tam Mizah ve Eğlence",
        }
    }

    pub fn focus_summary_tr(&self) -> &'static str {
        match self {
            CompanionCharacter::Persephone => {
                "Dost canlısı sohbet eder; sorularında samimi ve mizahi bir dille yardımcı olur."
            }
            CompanionCharacter::Koz => {
                "Kod ve sistem hatalarını sert ama esprili bir dille yüzüne vurur, ardından sağlam çözümü gösterir."
            }
            CompanionCharacter::Solar => {
                "Sakin bir üslupla motive eder, moral verir ve istendiğinde şarkı sözleri söyler."
            }
            CompanionCharacter::Stolas => {
                "Karmaşık matematik, kod ve ülke sınav konularını web'den araştırıp doğrudan cevap yerine nedenleriyle öğretir."
            }
            CompanionCharacter::Kivilcim => {
                "Uzun açıklama yapmaz; kod hatası veya teknik soruda doğrudan düzeltilmiş kodu ve net cevabı verir."
            }
            CompanionCharacter::Sis => {
                "Tamamen mizah ve eğlence odaklıdır; şakalar yaparak yakın bir arkadaş gibi sohbet eder."
            }
        }
    }

    pub fn default_shape(&self) -> CompanionShape {
        match self {
            CompanionCharacter::Persephone => CompanionShape::Pebble,
            CompanionCharacter::Koz => CompanionShape::Hexagon,
            CompanionCharacter::Solar => CompanionShape::Circle,
            CompanionCharacter::Stolas => CompanionShape::Squircle,
            CompanionCharacter::Kivilcim => CompanionShape::Triangle,
            CompanionCharacter::Sis => CompanionShape::Cloud,
        }
    }

    pub fn default_expression(&self) -> CompanionExpression {
        match self {
            CompanionCharacter::Persephone => CompanionExpression::Attentive,
            CompanionCharacter::Koz => CompanionExpression::Angry,
            CompanionCharacter::Solar => CompanionExpression::Neutral,
            CompanionCharacter::Stolas => CompanionExpression::Curious,
            CompanionCharacter::Kivilcim => CompanionExpression::Excited,
            CompanionCharacter::Sis => CompanionExpression::Laughing,
        }
    }

    pub fn default_color(&self) -> &'static str {
        match self {
            CompanionCharacter::Persephone => "#1e1e22",
            CompanionCharacter::Koz => "#c83b22",
            CompanionCharacter::Solar => "#d9a03f",
            CompanionCharacter::Stolas => "#6366f1",
            CompanionCharacter::Kivilcim => "#3b82f6",
            CompanionCharacter::Sis => "#d9468f",
        }
    }

    pub fn wears_round_glasses(&self) -> bool {
        matches!(self, CompanionCharacter::Stolas)
    }

    pub fn from_name(raw: &str) -> Option<Self> {
        let norm = raw
            .trim()
            .to_lowercase()
            .replace("i\u{307}", "i")
            .replace('ı', "i")
            .replace('ö', "o")
            .replace('ş', "s");
        match norm.as_str() {
            "persephone" => Some(CompanionCharacter::Persephone),
            "koz" => Some(CompanionCharacter::Koz),
            "solar" | "gece" => Some(CompanionCharacter::Solar),
            "stolas" | "pus" => Some(CompanionCharacter::Stolas),
            "kivilcim" => Some(CompanionCharacter::Kivilcim),
            "sis" => Some(CompanionCharacter::Sis),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "snake_case")]
pub enum BlazeAiProvider {
    #[default]
    Gemini,
    #[serde(rename = "openai", alias = "open_ai")]
    OpenAi,
    Anthropic,
    #[serde(rename = "openai_compatible", alias = "open_ai_compatible")]
    OpenAiCompatible,
    Ollama,
}

impl BlazeAiProvider {
    pub const ALL: [BlazeAiProvider; 5] = [
        BlazeAiProvider::Gemini,
        BlazeAiProvider::OpenAi,
        BlazeAiProvider::Anthropic,
        BlazeAiProvider::OpenAiCompatible,
        BlazeAiProvider::Ollama,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            BlazeAiProvider::Gemini => "gemini",
            BlazeAiProvider::OpenAi => "openai",
            BlazeAiProvider::Anthropic => "anthropic",
            BlazeAiProvider::OpenAiCompatible => "openai_compatible",
            BlazeAiProvider::Ollama => "ollama",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            BlazeAiProvider::Gemini => "Google Gemini",
            BlazeAiProvider::OpenAi => "OpenAI",
            BlazeAiProvider::Anthropic => "Anthropic Claude",
            BlazeAiProvider::OpenAiCompatible => "OpenAI uyumlu URL",
            BlazeAiProvider::Ollama => "Yerel Ollama",
        }
    }

    pub fn default_model(&self) -> &'static str {
        match self {
            BlazeAiProvider::Gemini => "gemini-3.8-flash",
            BlazeAiProvider::OpenAi => "gpt-4o-mini",
            BlazeAiProvider::Anthropic => "claude-3-5-sonnet-latest",
            BlazeAiProvider::OpenAiCompatible => "gpt-4o-mini",
            BlazeAiProvider::Ollama => "llama3.2",
        }
    }

    pub fn default_base_url(&self) -> &'static str {
        match self {
            BlazeAiProvider::OpenAiCompatible => "https://openrouter.ai/api/v1",
            BlazeAiProvider::Ollama => "http://127.0.0.1:11434",
            BlazeAiProvider::Gemini | BlazeAiProvider::OpenAi | BlazeAiProvider::Anthropic => "",
        }
    }

    pub fn requires_api_key(&self) -> bool {
        !matches!(self, BlazeAiProvider::Ollama)
    }
}

impl std::fmt::Display for BlazeAiProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::str::FromStr for BlazeAiProvider {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "gemini" | "google" => Ok(BlazeAiProvider::Gemini),
            "openai" | "open_ai" => Ok(BlazeAiProvider::OpenAi),
            "anthropic" | "claude" => Ok(BlazeAiProvider::Anthropic),
            "openai_compatible" | "open_ai_compatible" | "compatible" | "openrouter" => {
                Ok(BlazeAiProvider::OpenAiCompatible)
            }
            "ollama" | "local" => Ok(BlazeAiProvider::Ollama),
            other => Err(format!("Bilinmeyen BlazeAI sağlayıcısı: '{}'", other)),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AgentPermissionMode {
    RequestReview,
    #[default]
    Default,
    Auto,
    Turbo,
}

impl AgentPermissionMode {
    pub const ALL: [AgentPermissionMode; 4] = [
        AgentPermissionMode::RequestReview,
        AgentPermissionMode::Default,
        AgentPermissionMode::Auto,
        AgentPermissionMode::Turbo,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            AgentPermissionMode::RequestReview => "request_review",
            AgentPermissionMode::Default => "default",
            AgentPermissionMode::Auto => "auto",
            AgentPermissionMode::Turbo => "turbo",
        }
    }

    pub fn title_tr(&self) -> &'static str {
        match self {
            AgentPermissionMode::RequestReview => "İnceleme İste",
            AgentPermissionMode::Default => "Varsayılan",
            AgentPermissionMode::Auto => "Otomatik",
            AgentPermissionMode::Turbo => "Turbo",
        }
    }

    pub fn description_tr(&self) -> &'static str {
        match self {
            AgentPermissionMode::RequestReview => "Her komut ve yazma işlemi onay gerektirir.",
            AgentPermissionMode::Default => "Hassas işlemlerden ve yazmalardan önce sorar.",
            AgentPermissionMode::Auto => "Güvenli araç ve komutları otomatik karar vererek çalıştırır.",
            AgentPermissionMode::Turbo => "Çekirdek güvenlik kalkanı hariç tüm komutları kısıtsız çalıştırır.",
        }
    }

    pub fn icon_candidates(&self) -> &'static [&'static str] {
        match self {
            AgentPermissionMode::RequestReview => &["view-reveal-symbolic", "edit-find-symbolic"],
            AgentPermissionMode::Default => &["changes-prevent-symbolic", "system-lock-screen-symbolic"],
            AgentPermissionMode::Auto => &["security-high-symbolic", "emblem-default-symbolic"],
            AgentPermissionMode::Turbo => &["security-medium-symbolic", "dialog-warning-symbolic"],
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum StudioThemePreset {
    #[default]
    AntigravityObsidian,
    GlassCodeGraphite,
    MidnightSlate,
    PureOled,
    WarmCarbon,
}

impl StudioThemePreset {
    pub const ALL: [StudioThemePreset; 5] = [
        StudioThemePreset::AntigravityObsidian,
        StudioThemePreset::GlassCodeGraphite,
        StudioThemePreset::MidnightSlate,
        StudioThemePreset::PureOled,
        StudioThemePreset::WarmCarbon,
    ];

    pub fn id(&self) -> &'static str {
        match self {
            StudioThemePreset::AntigravityObsidian => "antigravity-obsidian",
            StudioThemePreset::GlassCodeGraphite => "glasscode-graphite",
            StudioThemePreset::MidnightSlate => "midnight-slate",
            StudioThemePreset::PureOled => "pure-oled",
            StudioThemePreset::WarmCarbon => "warm-carbon",
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            StudioThemePreset::AntigravityObsidian => "Antigravity Obsidian",
            StudioThemePreset::GlassCodeGraphite => "GlassCode Graphite",
            StudioThemePreset::MidnightSlate => "Midnight Slate",
            StudioThemePreset::PureOled => "Pure OLED Pitch",
            StudioThemePreset::WarmCarbon => "Warm Carbon",
        }
    }

    pub fn description_tr(&self) -> &'static str {
        match self {
            StudioThemePreset::AntigravityObsidian => {
                "Saf koyu tuval ve nötr grafit kenar çubuğu dengesi"
            }
            StudioThemePreset::GlassCodeGraphite => {
                "İnce yarı saydam katmanlar ve yumuşak grafit kontrast"
            }
            StudioThemePreset::MidnightSlate => {
                "Soğuk arduvaz alt tonlu yüksek okunabilirlikli gece teması"
            }
            StudioThemePreset::PureOled => {
                "AMOLED ekranlar için sıfır ışık sızıntılı derin siyah yüzey"
            }
            StudioThemePreset::WarmCarbon => {
                "Göz yorgunluğunu azaltan sıcak antrasit ve kömür dokusu"
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum StudioRadiusScale {
    Sharp,
    #[default]
    Balanced,
    Soft,
}

impl StudioRadiusScale {
    pub const ALL: [StudioRadiusScale; 3] = [
        StudioRadiusScale::Sharp,
        StudioRadiusScale::Balanced,
        StudioRadiusScale::Soft,
    ];

    pub fn label_tr(&self) -> &'static str {
        match self {
            StudioRadiusScale::Sharp => "Keskin",
            StudioRadiusScale::Balanced => "Dengeli",
            StudioRadiusScale::Soft => "Yumuşak",
        }
    }

    pub fn radii_px(&self) -> (u16, u16, u16) {
        match self {
            StudioRadiusScale::Sharp => (8, 6, 5),
            StudioRadiusScale::Balanced => (16, 12, 9),
            StudioRadiusScale::Soft => (22, 16, 12),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum StudioDensityMode {
    #[default]
    Comfortable,
    Compact,
}

impl StudioDensityMode {
    pub const ALL: [StudioDensityMode; 2] = [
        StudioDensityMode::Comfortable,
        StudioDensityMode::Compact,
    ];

    pub fn label_tr(&self) -> &'static str {
        match self {
            StudioDensityMode::Comfortable => "Rahat",
            StudioDensityMode::Compact => "Kompakt",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StudioThemeConfig {
    #[serde(default)]
    pub preset: StudioThemePreset,
    #[serde(default = "default_studio_accent_hex")]
    pub accent_hex: String,
    #[serde(default)]
    pub radius_scale: StudioRadiusScale,
    #[serde(default = "default_studio_border_contrast")]
    pub border_contrast: u8,
    #[serde(default)]
    pub density: StudioDensityMode,
}

fn default_studio_accent_hex() -> String {
    "#38bdf8".to_string()
}

fn default_studio_border_contrast() -> u8 {
    48
}

impl Default for StudioThemeConfig {
    fn default() -> Self {
        Self {
            preset: StudioThemePreset::AntigravityObsidian,
            accent_hex: default_studio_accent_hex(),
            radius_scale: StudioRadiusScale::Balanced,
            border_contrast: default_studio_border_contrast(),
            density: StudioDensityMode::Comfortable,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AiBrainMode {
    #[default]
    Auto,
    Qwen,
    DeepSeek,
    MiMo,
    Math,
    Hybrid,
}

impl AiBrainMode {
    pub const ALL: [AiBrainMode; 6] = [
        AiBrainMode::Auto,
        AiBrainMode::Qwen,
        AiBrainMode::MiMo,
        AiBrainMode::DeepSeek,
        AiBrainMode::Math,
        AiBrainMode::Hybrid,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            AiBrainMode::Auto => "auto",
            AiBrainMode::Qwen => "qwen",
            AiBrainMode::DeepSeek => "deepseek",
            AiBrainMode::MiMo => "mimo",
            AiBrainMode::Math => "math",
            AiBrainMode::Hybrid => "hybrid",
        }
    }

    pub fn short_label(&self) -> &'static str {
        match self {
            AiBrainMode::Auto => crate::t("Oto", "Auto"),
            AiBrainMode::Qwen => "Qwen",
            AiBrainMode::DeepSeek => "DeepSeek",
            AiBrainMode::MiMo => "MiMo",
            AiBrainMode::Math => crate::t("Matematik", "Math"),
            AiBrainMode::Hybrid => crate::t("Hibrit", "Hybrid"),
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            AiBrainMode::Auto => crate::t("Otomatik Yönlendirici", "Auto Router"),
            AiBrainMode::Qwen => crate::t("Qwen Kontrolcü", "Qwen Orchestrator"),
            AiBrainMode::DeepSeek => crate::t("DeepSeek Eleştirmen", "DeepSeek Critic"),
            AiBrainMode::MiMo => crate::t("Xiaomi MiMo Kodlayıcı", "Xiaomi MiMo Coder"),
            AiBrainMode::Math => crate::t("DeepSeek Matematik", "DeepSeek Math"),
            AiBrainMode::Hybrid => crate::t("Hibrit (MiMo + DeepSeek)", "Hybrid (MiMo + DeepSeek)"),
        }
    }
}

fn default_lora_scale_pct() -> u8 {
    100
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SubagentRoleBinding {
    /// None -> uses the active session provider
    #[serde(default)]
    pub provider: Option<BlazeAiProvider>,
    /// Empty -> automatically picks the best installed local model for this role, or falls back to active model
    #[serde(default)]
    pub model: String,
    /// Optional explicit base URL for this role (e.g. local Ollama or llama-server Router Mode endpoint)
    #[serde(default)]
    pub base_url: String,
    /// Optional llama-server LoRA adapter ID or path for OpenAI-compatible hot-swap endpoints
    #[serde(default)]
    pub lora_adapter: String,
    /// Multi-LoRA weight percentage (0..=100 -> 0.0..=1.0)
    #[serde(default = "default_lora_scale_pct")]
    pub lora_scale_pct: u8,
}

impl Default for SubagentRoleBinding {
    fn default() -> Self {
        Self {
            provider: None,
            model: String::new(),
            base_url: String::new(),
            lora_adapter: String::new(),
            lora_scale_pct: default_lora_scale_pct(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SubagentRouterConfig {
    #[serde(default = "default_true")]
    pub auto_subagents_enabled: bool,
    #[serde(default)]
    pub active_brain: AiBrainMode,
    #[serde(default = "default_true")]
    pub sequential_vram_guard: bool,
    #[serde(default)]
    pub orchestrator: SubagentRoleBinding,
    #[serde(default)]
    pub coder_mimo: SubagentRoleBinding,
    #[serde(default)]
    pub critic_deepseek: SubagentRoleBinding,
    #[serde(default)]
    pub math_deepseek: SubagentRoleBinding,
}

impl Default for SubagentRouterConfig {
    fn default() -> Self {
        Self {
            auto_subagents_enabled: true,
            active_brain: AiBrainMode::Auto,
            sequential_vram_guard: true,
            orchestrator: SubagentRoleBinding::default(),
            coder_mimo: SubagentRoleBinding::default(),
            critic_deepseek: SubagentRoleBinding::default(),
            math_deepseek: SubagentRoleBinding::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatParticipant {
    pub id: String,
    pub character: CompanionCharacter,
    #[serde(default)]
    pub custom_name: String,
    #[serde(default)]
    pub provider: Option<BlazeAiProvider>,
    #[serde(default)]
    pub model: String,
}

impl ChatParticipant {
    pub fn display_name(&self) -> String {
        let trimmed = self.custom_name.trim();
        if trimmed.is_empty() {
            self.character.display_name().to_string()
        } else {
            trimmed.to_string()
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ImageStylePreset {
    #[default]
    Cinematic,
    Anime,
    Render3D,
    Photorealistic,
    Cyberpunk,
    PixelArt,
}

impl ImageStylePreset {
    pub const ALL: [ImageStylePreset; 6] = [
        ImageStylePreset::Cinematic,
        ImageStylePreset::Anime,
        ImageStylePreset::Render3D,
        ImageStylePreset::Photorealistic,
        ImageStylePreset::Cyberpunk,
        ImageStylePreset::PixelArt,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            ImageStylePreset::Cinematic => crate::t("Sinematik", "Cinematic"),
            ImageStylePreset::Anime => "Anime",
            ImageStylePreset::Render3D => "3D Render",
            ImageStylePreset::Photorealistic => crate::t("Fotoğraf", "Photo"),
            ImageStylePreset::Cyberpunk => crate::t("Siberpunk", "Cyberpunk"),
            ImageStylePreset::PixelArt => crate::t("Piksel", "Pixel Art"),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ImageBackendPref {
    #[default]
    AutoHybrid,
    FreeFlux,
    LocalDiffusion,
    CloudApi,
}

impl ImageBackendPref {
    pub const ALL: [ImageBackendPref; 4] = [
        ImageBackendPref::AutoHybrid,
        ImageBackendPref::FreeFlux,
        ImageBackendPref::LocalDiffusion,
        ImageBackendPref::CloudApi,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            ImageBackendPref::AutoHybrid => crate::t(
                "Otomatik Hibrit (Yerel -> Bulut -> FLUX)",
                "Auto Hybrid (Local -> Cloud -> FLUX)",
            ),
            ImageBackendPref::FreeFlux => crate::t(
                "Ücretsiz FLUX / Turbo (Anahtarsız)",
                "Free FLUX / Turbo (Keyless)",
            ),
            ImageBackendPref::LocalDiffusion => crate::t(
                "Yerel Difüzyon (127.0.0.1:7860/8080)",
                "Local Diffusion (127.0.0.1:7860/8080)",
            ),
            ImageBackendPref::CloudApi => crate::t(
                "Bulut API (OpenAI / Gemini Imagen)",
                "Cloud API (OpenAI / Gemini Imagen)",
            ),
        }
    }
}

/// Current version of the Blaze AI KVKK / Privacy & Usage disclosure text.
/// Incrementing this constant forces all existing users to re-acknowledge updated terms
/// before any AI request executes.
pub const CURRENT_AI_PRIVACY_CONSENT_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AiPrivacyConsentScope {
    /// User has not accepted the current AI privacy & liability notice yet (all AI blocked).
    #[default]
    None,
    /// User accepted the notice strictly for local on-device AI (Ollama, local Whisper, local diffusion).
    /// Outbound cloud AI, cloud audio fallback, cloud image synthesis, and auto web research are blocked.
    LocalOnly,
    /// User accepted the notice including explicit consent for cross-border transfer to chosen cloud AI providers.
    CloudAndLocal,
}

impl AiPrivacyConsentScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            AiPrivacyConsentScope::None => "none",
            AiPrivacyConsentScope::LocalOnly => "local_only",
            AiPrivacyConsentScope::CloudAndLocal => "cloud_and_local",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            AiPrivacyConsentScope::None => crate::t("Onay verilmedi", "Not consented"),
            AiPrivacyConsentScope::LocalOnly => {
                crate::t("Yalnızca Yerel (Ollama)", "Local Only (Ollama)")
            }
            AiPrivacyConsentScope::CloudAndLocal => {
                crate::t("Bulut + Yerel AI", "Cloud + Local AI")
            }
        }
    }
}

/// Returns `true` strictly when `url` is an `http://` or `https://` URL whose host is a
/// loopback address (`localhost`, `127.0.0.0/8`, or `[::1]`). Rejects userinfo (`@`),
/// backslash host-confusion (`\`), invalid ports, and lookalike hostnames such as
/// `localhost.evil.com` or `127.0.0.1.evil.com`.
pub fn is_loopback_http_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let rest = if let Some(r) = trimmed.strip_prefix("http://") {
        r
    } else if let Some(r) = trimmed.strip_prefix("https://") {
        r
    } else {
        return false;
    };
    let authority_end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    // Reject empty authority, userinfo (`@`), or backslash right after authority (curl host confusion)
    if authority.is_empty()
        || authority.contains('@')
        || rest.as_bytes().get(authority_end) == Some(&b'\\')
    {
        return false;
    }
    if authority.starts_with('[') {
        let Some(end_bracket) = authority.find(']') else {
            return false;
        };
        let ipv6_host = &authority[1..end_bracket];
        let after = &authority[end_bracket + 1..];
        if !after.is_empty() {
            let Some(port) = after.strip_prefix(':') else {
                return false;
            };
            if port.is_empty() || port.parse::<u16>().is_err() {
                return false;
            }
        }
        return ipv6_host
            .parse::<std::net::Ipv6Addr>()
            .is_ok_and(|ip| ip.is_loopback());
    }
    let host = match authority.split_once(':') {
        Some((h, port)) => {
            if port.is_empty() || port.parse::<u16>().is_err() {
                return false;
            }
            h
        }
        None => authority,
    };
    let lower = host.to_ascii_lowercase();
    if lower == "localhost" {
        return true;
    }
    lower
        .parse::<std::net::Ipv4Addr>()
        .is_ok_and(|ip| ip.is_loopback())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OmnibarConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub override_shell_launcher: bool,
    #[serde(default = "default_true")]
    pub enable_web_search: bool,
    #[serde(default = "default_search_engine")]
    pub search_engine: String,
    #[serde(default)]
    pub ai_api_key: String,
    #[serde(default = "default_true")]
    pub companion_panel_open: bool,
    #[serde(default = "default_companion_name")]
    pub companion_name: String,
    #[serde(default)]
    pub companion_name_custom: bool,
    #[serde(default)]
    pub companion_shape: CompanionShape,
    #[serde(default)]
    pub companion_expression: CompanionExpression,
    #[serde(default = "default_companion_color")]
    pub companion_color: String,
    #[serde(default)]
    pub ai_provider: BlazeAiProvider,
    #[serde(default = "default_ai_model")]
    pub ai_model: String,
    #[serde(default)]
    pub ai_custom_base_url: String,
    #[serde(default = "default_true")]
    pub ai_persist_chat: bool,
    #[serde(default = "default_true")]
    pub ai_local_memory_enabled: bool,
    #[serde(default = "default_true")]
    pub ai_include_blazeos_guide: bool,
    #[serde(default)]
    pub ai_thinking_mode: bool,
    #[serde(default = "default_ai_local_keep_alive")]
    pub ai_local_keep_alive: String,
    #[serde(default = "default_true")]
    pub ai_web_research_enabled: bool,
    #[serde(default = "default_true")]
    pub ai_agent_tools_enabled: bool,
    #[serde(default = "default_true")]
    pub ai_voice_enabled: bool,
    #[serde(default)]
    pub ai_voice_tts_auto: bool,
    #[serde(default = "default_ai_voice_stt_model")]
    pub ai_voice_stt_model: String,
    #[serde(default)]
    pub ai_voice_tts_voice: String,
    #[serde(default)]
    pub ai_slang_enabled: bool,
    #[serde(default)]
    pub ai_permission_mode: AgentPermissionMode,
    #[serde(default)]
    pub ai_active_project_dir: String,
    #[serde(default)]
    pub ai_recent_projects: Vec<String>,
    #[serde(default)]
    pub studio_theme: StudioThemeConfig,
    #[serde(default = "default_true")]
    pub ai_layout_engineering: bool,
    #[serde(default)]
    pub ai_send_with_ctrl_enter: bool,
    #[serde(default)]
    pub subagent_router: SubagentRouterConfig,
    #[serde(default = "default_true")]
    pub ai_prompt_enhancer_enabled: bool,
    #[serde(default)]
    pub ai_image_style: ImageStylePreset,
    #[serde(default)]
    pub ai_image_backend: ImageBackendPref,
    #[serde(default)]
    pub ai_privacy_consent_version: u32,
    #[serde(default)]
    pub ai_privacy_consent_scope: AiPrivacyConsentScope,
    #[serde(default)]
    pub ai_privacy_consent_accepted_at: String,
    #[serde(default = "default_true")]
    pub ai_edge_glow_animation: bool,
    #[serde(default)]
    pub live_onboarding_seen: bool,
    #[serde(default)]
    pub live_vision_mode: LiveVisionMode,
    #[serde(default = "default_live_proactive_cooldown_sec")]
    pub live_proactive_cooldown_sec: u64,
    #[serde(default)]
    pub live_sensitive_app_blocklist: Vec<String>,
    /// Phase 2 opt-in virtual Xbox 360 gamepad support for allowlisted single-player
    /// sandbox games (e.g., BeamNG.drive). Still requires explicit per-session activation.
    #[serde(default = "default_true")]
    pub live_game_driver_enabled: bool,
    /// Opt-in desktop GUI cursor & keyboard actuation in Live Mode (code editors, apps).
    /// Strictly disabled in games, anti-cheat titles, and sensitive windows.
    #[serde(default = "default_true")]
    pub live_desktop_control_enabled: bool,
    /// Opt-in local PipeWire voice wake-word listener ("Hey/Selam Persephone | Stolas | Köz").
    /// Strictly disabled by default until the user completes voice calibration in Settings.
    #[serde(default)]
    pub wake_word_enabled: bool,
    /// Configured wake phrases (Turkish/English greeting + companion name).
    #[serde(default = "default_wake_word_phrases")]
    pub wake_word_phrases: Vec<String>,
    /// Cosine similarity threshold (`0.55..=0.95`) required to match the enrolled owner's voiceprint.
    #[serde(default = "default_wake_word_speaker_threshold")]
    pub wake_word_speaker_threshold: f32,
    /// Require personal speaker verification before triggering Live Mode (prevents TV/stranger triggers).
    #[serde(default = "default_true")]
    pub wake_word_require_speaker_match: bool,
    /// True once the user has completed the 4-phrase personal voice calibration wizard.
    #[serde(default)]
    pub wake_word_enrolled: bool,
    /// Periodic read-only AI digest summary settings (strictly opt-in, disabled by default).
    #[serde(default)]
    pub ai_digest: AiDigestConfig,
    /// Context-aware proactive AI startup greeting settings (strictly opt-in, disabled by default).
    #[serde(default)]
    pub proactive_ai: ProactiveAiConfig,
    /// Blaze Cyber Security Mode settings (strictly opt-in, disabled by default).
    #[serde(default)]
    pub cyber_security: CyberSecurityConfig,
}

/// Allowed target scope for Cyber Security Mode audits.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CyberTargetScope {
    #[default]
    QemuAndRepoOnly,
    QemuRepoAndHostReadOnly,
}

/// Target VM execution mode for the standalone headless QEMU bridge.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CyberQemuTargetMode {
    #[default]
    LiveIso,
    InstalledGoldenDisk,
}

/// VRAM lifecycle and model scheduling strategy for Cyber Mode.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CyberExecutionProfile {
    #[default]
    HotDualVram8Gb,
    SequentialColdSwap,
    SingleModelFallback,
}

fn default_cyber_qemu_memory_mb() -> u32 {
    3072
}

fn default_cyber_qemu_firmware() -> String {
    "uefi".to_string()
}

fn default_cyber_qemu_idle_timeout_secs() -> u64 {
    900
}

fn default_lora_binding(adapter: &str) -> SubagentRoleBinding {
    SubagentRoleBinding {
        lora_adapter: adapter.to_string(),
        ..SubagentRoleBinding::default()
    }
}

fn default_cyber_lora_sast() -> SubagentRoleBinding {
    default_lora_binding("cyber_sast.gguf")
}

fn default_cyber_lora_vm_probe() -> SubagentRoleBinding {
    default_lora_binding("cyber_vm_probe.gguf")
}

fn default_cyber_lora_cve_web() -> SubagentRoleBinding {
    default_lora_binding("cyber_cve_web.gguf")
}

fn default_cyber_lora_verifier() -> SubagentRoleBinding {
    default_lora_binding("cyber_verifier.gguf")
}

/// Configuration for Blaze Cyber Security Mode inside Blaze AI Motion Studio.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CyberSecurityConfig {
    /// Strictly disabled by default; mutated only from Blaze AI Motion Settings.
    #[serde(default)]
    pub enabled: bool,
    /// Saved ineligible character before enabling Cyber Mode so disabling restores it cleanly.
    #[serde(default)]
    pub previous_non_cyber_character: Option<CompanionCharacter>,
    #[serde(default)]
    pub target_scope: CyberTargetScope,
    #[serde(default)]
    pub execution_profile: CyberExecutionProfile,
    #[serde(default)]
    pub qemu_target_mode: CyberQemuTargetMode,
    /// Optional explicit ISO path; empty falls back to runtime discovery.
    #[serde(default)]
    pub qemu_iso_path: String,
    /// Optional pre-installed BlazeOS Btrfs .qcow2 base image for InstalledGoldenDisk mode.
    #[serde(default)]
    pub qemu_golden_disk_path: String,
    /// Optional matching OVMF_VARS.fd or OVMF_VARS.qcow2 template for InstalledGoldenDisk mode.
    #[serde(default)]
    pub qemu_golden_ovmf_vars_path: String,
    /// QEMU guest RAM in MiB (clamped to 2048..=8192 via `clamp_qemu_memory_mb`).
    #[serde(default = "default_cyber_qemu_memory_mb")]
    pub qemu_memory_mb: u32,
    /// Firmware mode: "uefi" (default) or "bios".
    #[serde(default = "default_cyber_qemu_firmware")]
    pub qemu_firmware: String,
    /// Idle timeout in seconds before the headless QEMU VM shuts down cleanly.
    #[serde(default = "default_cyber_qemu_idle_timeout_secs")]
    pub qemu_idle_timeout_secs: u64,
    /// Independent CaMeL-quarantined read-only web/CVE lookup consent toggle.
    #[serde(default = "default_true")]
    pub web_intel_enabled: bool,
    /// Capture redacted local GRPO traces during Cyber Mode audits.
    #[serde(default = "default_true")]
    pub trace_flywheel_enabled: bool,
    /// Optional imported llama-server Router Mode preset path (cyber_models.ini).
    #[serde(default)]
    pub llama_server_preset_path: String,
    #[serde(default)]
    pub orchestrator: SubagentRoleBinding,
    #[serde(default)]
    pub specialist_base: SubagentRoleBinding,
    #[serde(default = "default_cyber_lora_sast")]
    pub lora_sast: SubagentRoleBinding,
    #[serde(default = "default_cyber_lora_vm_probe")]
    pub lora_vm_probe: SubagentRoleBinding,
    #[serde(default = "default_cyber_lora_cve_web")]
    pub lora_cve_web: SubagentRoleBinding,
    #[serde(default = "default_cyber_lora_verifier")]
    pub lora_verifier: SubagentRoleBinding,
}

impl Default for CyberSecurityConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            previous_non_cyber_character: None,
            target_scope: CyberTargetScope::default(),
            execution_profile: CyberExecutionProfile::default(),
            qemu_target_mode: CyberQemuTargetMode::default(),
            qemu_iso_path: String::new(),
            qemu_golden_disk_path: String::new(),
            qemu_golden_ovmf_vars_path: String::new(),
            qemu_memory_mb: default_cyber_qemu_memory_mb(),
            qemu_firmware: default_cyber_qemu_firmware(),
            qemu_idle_timeout_secs: default_cyber_qemu_idle_timeout_secs(),
            web_intel_enabled: true,
            trace_flywheel_enabled: true,
            llama_server_preset_path: String::new(),
            orchestrator: SubagentRoleBinding::default(),
            specialist_base: SubagentRoleBinding::default(),
            lora_sast: default_cyber_lora_sast(),
            lora_vm_probe: default_cyber_lora_vm_probe(),
            lora_cve_web: default_cyber_lora_cve_web(),
            lora_verifier: default_cyber_lora_verifier(),
        }
    }
}

impl CyberSecurityConfig {
    /// Clamps `qemu_memory_mb` to the supported `2048..=8192` MiB range.
    pub fn clamp_qemu_memory_mb(&mut self) {
        self.qemu_memory_mb = self.qemu_memory_mb.clamp(2048, 8192);
    }
}

/// Cadence for periodic read-only AI digest synthesis.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AiDigestInterval {
    #[default]
    Hourly,
    EveryFourHours,
    Daily,
}

impl AiDigestInterval {
    pub fn interval_secs(self) -> u64 {
        match self {
            Self::Hourly => 3600,
            Self::EveryFourHours => 14_400,
            Self::Daily => 86_400,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hourly => "hourly",
            Self::EveryFourHours => "every_four_hours",
            Self::Daily => "daily",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "every_four_hours" | "4h" | "four_hours" => Self::EveryFourHours,
            "daily" | "24h" | "1d" => Self::Daily,
            _ => Self::Hourly,
        }
    }
}

/// Periodic read-only AI digest configuration (Gmail / Calendar .ics / LinkedIn notifications).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AiDigestConfig {
    /// Strictly disabled by default; requires explicit KVKK local AI consent.
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub interval: AiDigestInterval,
    #[serde(default)]
    pub gmail_enabled: bool,
    #[serde(default)]
    pub calendar_enabled: bool,
    #[serde(default)]
    pub linkedin_enabled: bool,
    #[serde(default)]
    pub calendar_ics_url: String,
    #[serde(default)]
    pub gmail_imap_user: String,
    #[serde(default = "default_true")]
    pub push_to_firebond: bool,
    #[serde(default)]
    pub target_firebond_peer_id: String,
    #[serde(default = "default_true")]
    pub desktop_notify: bool,
}

impl Default for AiDigestConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval: AiDigestInterval::Hourly,
            gmail_enabled: false,
            calendar_enabled: false,
            linkedin_enabled: false,
            calendar_ics_url: String::new(),
            gmail_imap_user: String::new(),
            push_to_firebond: true,
            target_firebond_peer_id: String::new(),
            desktop_notify: true,
        }
    }
}

fn default_proactive_delay_secs() -> u32 {
    25
}

fn default_proactive_quiet_start_hour() -> u8 {
    23
}

fn default_proactive_quiet_end_hour() -> u8 {
    8
}

fn default_proactive_cooldown_hours() -> u8 {
    6
}

/// Context-aware proactive AI startup greeting configuration.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProactiveAiConfig {
    /// Strictly disabled by default; opt-in via Blaze AI Motion Settings.
    #[serde(default)]
    pub enabled: bool,
    /// Startup delay in seconds (clamped 15..=45 via `effective_delay_secs`).
    #[serde(default = "default_proactive_delay_secs")]
    pub delay_secs: u32,
    /// Quiet window start hour in local 24h time (0..=23).
    #[serde(default = "default_proactive_quiet_start_hour")]
    pub quiet_start_hour: u8,
    /// Quiet window end hour in local 24h time (0..=23).
    #[serde(default = "default_proactive_quiet_end_hour")]
    pub quiet_end_hour: u8,
    /// Minimum hours between proactive startup messages (clamped 1..=72).
    #[serde(default = "default_proactive_cooldown_hours")]
    pub min_cooldown_hours: u8,
    /// Include playful character-appropriate developer humor when coding context is present.
    #[serde(default = "default_true")]
    pub humor_enabled: bool,
}

impl Default for ProactiveAiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            delay_secs: default_proactive_delay_secs(),
            quiet_start_hour: default_proactive_quiet_start_hour(),
            quiet_end_hour: default_proactive_quiet_end_hour(),
            min_cooldown_hours: default_proactive_cooldown_hours(),
            humor_enabled: true,
        }
    }
}

impl ProactiveAiConfig {
    pub fn effective_delay_secs(&self) -> u32 {
        self.delay_secs.clamp(15, 45)
    }

    pub fn effective_quiet_start_hour(&self) -> u8 {
        self.quiet_start_hour.min(23)
    }

    pub fn effective_quiet_end_hour(&self) -> u8 {
        self.quiet_end_hour.min(23)
    }

    pub fn effective_min_cooldown_hours(&self) -> u8 {
        self.min_cooldown_hours.clamp(1, 72)
    }
}

/// Open-source CPU-only translation engine mode for real-time game subtitle translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleEngineMode {
    /// Fast Mode: MarianMT / Helsinki-NLP Opus-MT INT8 (~50 MB, 15-40 ms CPU, 0 MB VRAM, EN->TR focused).
    #[default]
    MarianFast,
    /// Multilingual Mode: NLLB-200-distilled-600M INT8 (~350 MB, 45-95 ms CPU, 0 MB VRAM, 200 languages including JA/KO/ZH/EN -> TR).
    NllbMultilingual,
}

impl SubtitleEngineMode {
    pub const ALL: [Self; 2] = [Self::MarianFast, Self::NllbMultilingual];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MarianFast => "marian_fast",
            Self::NllbMultilingual => "nllb_multilingual",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "nllb" | "nllb200" | "nllb_200" | "nllb_multilingual" | "multilingual" | "cok_dilli" => {
                Self::NllbMultilingual
            }
            _ => Self::MarianFast,
        }
    }
}

/// Visual placement mode for the click-through Wayland subtitle overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleOverlayMode {
    /// Non-overlapping band positioned cleanly above the captured subtitle strip (default, zero self-occlusion).
    #[default]
    Above,
    /// Semi-opaque dark pill aligned directly over the original subtitle band (briefly clears during probe).
    Cover,
}

impl SubtitleOverlayMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Cover => "cover",
            Self::Above => "above",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "cover" | "ustune" | "kapat" => Self::Cover,
            _ => Self::Above,
        }
    }
}

fn default_subtitle_source_lang() -> String {
    "auto".to_string()
}

fn default_subtitle_target_lang() -> String {
    "tr".to_string()
}

fn default_subtitle_region() -> [f32; 4] {
    [0.12, 0.78, 0.76, 0.18]
}

fn default_subtitle_poll_ms() -> u32 {
    400
}

fn default_subtitle_font_px() -> u32 {
    24
}

fn default_subtitle_bg_opacity() -> f32 {
    0.82
}

/// Real-time open-source, zero-VRAM, anti-cheat-safe game subtitle auto-translator configuration.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GameSubtitleConfig {
    /// Strictly disabled by default; toggled via Blaze AI Motion Settings or Mod+Shift+T.
    #[serde(default)]
    pub enabled: bool,
    /// Selected open-source CPU INT8 engine (`marian_fast` ~50 MB or `nllb_multilingual` ~350 MB).
    #[serde(default)]
    pub engine: SubtitleEngineMode,
    /// Source language ISO code (`"auto"`, `"en"`, `"ja"`, `"ko"`, `"zh"`, `"de"`, `"fr"`, `"es"`, `"ru"`).
    #[serde(default = "default_subtitle_source_lang")]
    pub source_lang: String,
    /// Target subtitle language ISO code (`"tr"`, `"en"`, `"de"`, `"fr"`, `"es"`, `"it"`, `"ru"`, `"ja"`, `"ko"`, `"zh"`, `"ar"`).
    #[serde(default = "default_subtitle_target_lang")]
    pub target_lang: String,
    /// Overlay placement relative to the captured subtitle strip (`cover` or `above`).
    #[serde(default)]
    pub overlay_mode: SubtitleOverlayMode,
    /// Normalized subtitle capture region `[x, y, w, h]` in `0.0..=1.0`.
    #[serde(default = "default_subtitle_region")]
    pub capture_region: [f32; 4],
    /// Screen poll cadence in milliseconds (`200..=1500`; default `400` ms = 2.5 Hz).
    #[serde(default = "default_subtitle_poll_ms")]
    pub poll_interval_ms: u32,
    /// Overlay font size in logical pixels (`14..=48`; default `24`).
    #[serde(default = "default_subtitle_font_px")]
    pub font_size_px: u32,
    /// Background pill opacity (`0.25..=0.98`; default `0.82`).
    #[serde(default = "default_subtitle_bg_opacity")]
    pub bg_opacity: f32,
    /// Automatically pause OCR/capture when no fullscreen/game window is focused (0% desktop CPU).
    #[serde(default = "default_true")]
    pub auto_pause_when_not_gaming: bool,
    /// Show subtle compact engine & latency badge (`Hızlı · 28 ms`) on the overlay corner.
    #[serde(default = "default_true")]
    pub show_latency_badge: bool,
}

impl Default for GameSubtitleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            engine: SubtitleEngineMode::MarianFast,
            source_lang: default_subtitle_source_lang(),
            target_lang: default_subtitle_target_lang(),
            overlay_mode: SubtitleOverlayMode::Above,
            capture_region: default_subtitle_region(),
            poll_interval_ms: default_subtitle_poll_ms(),
            font_size_px: default_subtitle_font_px(),
            bg_opacity: default_subtitle_bg_opacity(),
            auto_pause_when_not_gaming: true,
            show_latency_badge: true,
        }
    }
}

impl GameSubtitleConfig {
    /// Clamps numeric fields and normalizes language codes into safe ranges.
    pub fn sanitized(&self) -> Self {
        let mut out = self.clone();
        out.poll_interval_ms = out.poll_interval_ms.clamp(200, 1500);
        out.font_size_px = out.font_size_px.clamp(14, 48);
        out.bg_opacity = if out.bg_opacity.is_finite() {
            out.bg_opacity.clamp(0.25, 0.98)
        } else {
            default_subtitle_bg_opacity()
        };
        let rx = if out.capture_region[0].is_finite() {
            out.capture_region[0].clamp(0.0, 0.85)
        } else {
            0.12
        };
        let ry = if out.capture_region[1].is_finite() {
            out.capture_region[1].clamp(0.0, 0.90)
        } else {
            0.78
        };
        let rw = if out.capture_region[2].is_finite() {
            out.capture_region[2].clamp(0.15, 1.0 - rx)
        } else {
            0.76
        };
        let rh = if out.capture_region[3].is_finite() {
            out.capture_region[3].clamp(0.08, 1.0 - ry)
        } else {
            0.18
        };
        out.capture_region = [rx, ry, rw, rh];
        out.source_lang = normalize_subtitle_lang(&out.source_lang, true);
        out.target_lang = normalize_subtitle_lang(&out.target_lang, false);
        out
    }
}

pub fn normalize_subtitle_lang(raw: &str, allow_auto: bool) -> String {
    let cleaned = raw.trim().to_ascii_lowercase();
    match cleaned.as_str() {
        "auto" if allow_auto => "auto".to_string(),
        "tr" | "tur" | "turkish" | "turkce" => "tr".to_string(),
        "en" | "eng" | "english" | "ingilizce" => "en".to_string(),
        "ja" | "jpn" | "japanese" | "japonca" => "ja".to_string(),
        "ko" | "kor" | "korean" | "korece" => "ko".to_string(),
        "zh" | "zho" | "chinese" | "cince" => "zh".to_string(),
        "de" | "deu" | "german" | "almanca" => "de".to_string(),
        "fr" | "fra" | "french" | "fransizca" => "fr".to_string(),
        "es" | "spa" | "spanish" | "ispanyolca" => "es".to_string(),
        "it" | "ita" | "italian" | "italyanca" => "it".to_string(),
        "ru" | "rus" | "russian" | "rusca" => "ru".to_string(),
        "pt" | "por" | "portuguese" | "portekizce" => "pt".to_string(),
        "ar" | "ara" | "arabic" | "arapca" => "ar".to_string(),
        _ => {
            if allow_auto {
                "auto".to_string()
            } else {
                "tr".to_string()
            }
        }
    }
}

/// Vision capture cadence and proactivity mode for Blaze Live Companion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LiveVisionMode {
    /// Captures the active monitor only when the user speaks, sends text, or clicks "Look Now".
    #[default]
    EventDriven,
    /// Keeps a silent 3-frame RAM ring buffer (~1 Hz, dHash-filtered) without proactive interruptions.
    ContinuousSilent,
    /// Opt-in continuous 1 Hz watch that may proactively comment/point after cooldown.
    ContinuousProactive,
}

impl LiveVisionMode {
    pub const ALL: [Self; 3] = [
        Self::EventDriven,
        Self::ContinuousSilent,
        Self::ContinuousProactive,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::EventDriven => "event_driven",
            Self::ContinuousSilent => "continuous_silent",
            Self::ContinuousProactive => "continuous_proactive",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "continuous_silent" | "silent" | "continuous" | "surekli_sessiz" => {
                Self::ContinuousSilent
            }
            "continuous_proactive" | "proactive" | "proaktif" => Self::ContinuousProactive,
            _ => Self::EventDriven,
        }
    }

    pub fn next(&self) -> Self {
        match self {
            Self::EventDriven => Self::ContinuousSilent,
            Self::ContinuousSilent => Self::ContinuousProactive,
            Self::ContinuousProactive => Self::EventDriven,
        }
    }

    pub fn label_tr(&self) -> &'static str {
        match self {
            Self::EventDriven => "İsteğe Bağlı",
            Self::ContinuousSilent => "Sürekli Sessiz",
            Self::ContinuousProactive => "Sürekli Proaktif",
        }
    }

    pub fn label_en(&self) -> &'static str {
        match self {
            Self::EventDriven => "On-Demand",
            Self::ContinuousSilent => "Continuous Silent",
            Self::ContinuousProactive => "Continuous Proactive",
        }
    }

    pub fn description_tr(&self) -> &'static str {
        match self {
            Self::EventDriven => "Yalnızca konuştuğunuzda, yazdığınızda veya Şimdi Bak dediğinizde ekranı görür.",
            Self::ContinuousSilent => "Sizi bölmeden RAM'de son kareleri güncel tutar; sorduğunuzda anında bağlamı bilir.",
            Self::ContinuousProactive => "Sürekli izler ve bekleme süresi dolduğunda kendiliğinden ipucu veya işaret verebilir.",
        }
    }

    pub fn description_en(&self) -> &'static str {
        match self {
            Self::EventDriven => "Captures screen only when you speak, type, or trigger Look Now.",
            Self::ContinuousSilent => "Quietly keeps recent frames in RAM without interrupting you.",
            Self::ContinuousProactive => "Continuously watches and may offer proactive callouts after cooldown.",
        }
    }
}

fn default_live_proactive_cooldown_sec() -> u64 {
    12
}

pub fn default_wake_word_phrases() -> Vec<String> {
    vec![
        "hey persephone".to_string(),
        "selam persephone".to_string(),
        "hey stolas".to_string(),
        "selam stolas".to_string(),
        "hey köz".to_string(),
        "selam köz".to_string(),
    ]
}

fn default_wake_word_speaker_threshold() -> f32 {
    0.78
}

fn default_search_engine() -> String {
    "DuckDuckGo".to_string()
}

fn default_companion_name() -> String {
    "Persephone".to_string()
}

fn default_companion_color() -> String {
    "#1e1e22".to_string()
}

fn default_ai_model() -> String {
    "gemini-3.8-flash".to_string()
}

fn default_ai_local_keep_alive() -> String {
    "5m".to_string()
}

fn default_ai_voice_stt_model() -> String {
    "ggml-base.bin".to_string()
}

impl Default for OmnibarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            override_shell_launcher: true,
            enable_web_search: true,
            search_engine: default_search_engine(),
            ai_api_key: String::new(),
            companion_panel_open: true,
            companion_name: default_companion_name(),
            companion_name_custom: false,
            companion_shape: CompanionShape::default(),
            companion_expression: CompanionExpression::default(),
            companion_color: default_companion_color(),
            ai_provider: BlazeAiProvider::default(),
            ai_model: default_ai_model(),
            ai_custom_base_url: String::new(),
            ai_persist_chat: true,
            ai_local_memory_enabled: true,
            ai_include_blazeos_guide: true,
            ai_thinking_mode: false,
            ai_local_keep_alive: default_ai_local_keep_alive(),
            ai_web_research_enabled: true,
            ai_agent_tools_enabled: true,
            ai_voice_enabled: true,
            ai_voice_tts_auto: false,
            ai_voice_stt_model: default_ai_voice_stt_model(),
            ai_voice_tts_voice: String::new(),
            ai_slang_enabled: false,
            ai_permission_mode: AgentPermissionMode::Default,
            ai_active_project_dir: String::new(),
            ai_recent_projects: Vec::new(),
            studio_theme: StudioThemeConfig::default(),
            ai_layout_engineering: true,
            ai_send_with_ctrl_enter: false,
            subagent_router: SubagentRouterConfig::default(),
            ai_prompt_enhancer_enabled: true,
            ai_image_style: ImageStylePreset::default(),
            ai_image_backend: ImageBackendPref::default(),
            ai_privacy_consent_version: 0,
            ai_privacy_consent_scope: AiPrivacyConsentScope::None,
            ai_privacy_consent_accepted_at: String::new(),
            ai_edge_glow_animation: true,
            live_onboarding_seen: false,
            live_vision_mode: LiveVisionMode::EventDriven,
            live_proactive_cooldown_sec: default_live_proactive_cooldown_sec(),
            live_sensitive_app_blocklist: Vec::new(),
            live_game_driver_enabled: true,
            live_desktop_control_enabled: true,
            wake_word_enabled: false,
            wake_word_phrases: default_wake_word_phrases(),
            wake_word_speaker_threshold: default_wake_word_speaker_threshold(),
            wake_word_require_speaker_match: true,
            wake_word_enrolled: false,
            ai_digest: AiDigestConfig::default(),
            proactive_ai: ProactiveAiConfig::default(),
            cyber_security: CyberSecurityConfig::default(),
        }
    }
}

impl OmnibarConfig {
    pub fn effective_wake_word_threshold(&self) -> f32 {
        self.wake_word_speaker_threshold.clamp(0.55, 0.95)
    }

    pub fn effective_live_proactive_cooldown_sec(&self) -> u64 {
        self.live_proactive_cooldown_sec.clamp(5, 120)
    }

    pub fn set_active_project_dir(&mut self, dir: &str) {
        let cleaned = dir.trim().trim_end_matches('/').to_string();
        self.ai_active_project_dir = cleaned.clone();
        if !cleaned.is_empty() {
            self.ai_recent_projects.retain(|p| p != &cleaned);
            self.ai_recent_projects.insert(0, cleaned);
            self.ai_recent_projects.truncate(8);
        }
    }

    pub fn remove_recent_project(&mut self, dir: &str) {
        let cleaned = dir.trim().trim_end_matches('/');
        self.ai_recent_projects.retain(|p| p != cleaned);
        if self.ai_active_project_dir == cleaned {
            self.ai_active_project_dir.clear();
        }
    }

    pub fn active_project_label(&self) -> String {
        let trimmed = self.ai_active_project_dir.trim();
        if trimmed.is_empty() {
            return "Proje yok".to_string();
        }
        std::path::Path::new(trimmed)
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(trimmed)
            .to_string()
    }
    pub fn effective_companion_name(&self) -> String {
        let trimmed = self.companion_name.trim();
        if trimmed.is_empty() {
            self.companion_expression.default_name().to_string()
        } else if !self.companion_name_custom {
            match trimmed {
                "Pus" => "Stolas".to_string(),
                "Gece" => "Solar".to_string(),
                _ => trimmed.to_string(),
            }
        } else {
            trimmed.to_string()
        }
    }

    pub fn active_character(&self) -> Option<CompanionCharacter> {
        CompanionCharacter::from_name(&self.effective_companion_name())
    }

    pub fn wears_round_glasses(&self) -> bool {
        self.active_character()
            .is_some_and(|ch| ch.wears_round_glasses())
    }

    pub fn effective_companion_subtitle(&self) -> &'static str {
        if let Some(ch) = self.active_character() {
            ch.role_title_tr()
        } else {
            self.companion_expression.title_tr()
        }
    }

    pub fn effective_companion_summary(&self) -> &'static str {
        if let Some(ch) = self.active_character() {
            ch.focus_summary_tr()
        } else {
            self.companion_expression.meaning_tr()
        }
    }

    pub fn apply_character_preset(&mut self, ch: CompanionCharacter) {
        self.companion_name = ch.display_name().to_string();
        self.companion_name_custom = true;
        self.companion_shape = ch.default_shape();
        self.companion_expression = ch.default_expression();
        self.companion_color = ch.default_color().to_string();
    }

    pub fn set_companion_expression(&mut self, expr: CompanionExpression) {
        self.companion_expression = expr;
        if !self.companion_name_custom {
            self.companion_name = expr.default_name().to_string();
        }
    }

    pub fn set_custom_companion_name(&mut self, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            self.reset_companion_name();
        } else {
            self.companion_name_custom = true;
            self.companion_name = trimmed.to_string();
        }
    }

    pub fn reset_companion_name(&mut self) {
        self.companion_name_custom = false;
        self.companion_name = self.companion_expression.default_name().to_string();
    }

    pub fn effective_ai_model(&self) -> String {
        let trimmed = self.ai_model.trim();
        let normalized = if self.ai_provider == BlazeAiProvider::Gemini {
            trimmed.strip_prefix("models/").unwrap_or(trimmed)
        } else {
            trimmed
        };
        if normalized.is_empty() {
            self.ai_provider.default_model().to_string()
        } else if self.ai_provider == BlazeAiProvider::Gemini
            && matches!(normalized, "gemini-2.5-flash" | "gemini-2.0-flash")
        {
            self.ai_provider.default_model().to_string()
        } else {
            normalized.to_string()
        }
    }

    pub fn effective_ai_base_url(&self) -> String {
        let trimmed = self.ai_custom_base_url.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            trimmed.to_string()
        } else {
            self.ai_provider.default_base_url().to_string()
        }
    }

    pub fn effective_local_keep_alive(&self) -> String {
        let trimmed = self.ai_local_keep_alive.trim();
        if trimmed.is_empty() {
            "5m".to_string()
        } else {
            trimmed.to_string()
        }
    }

    pub fn has_valid_ai_consent(&self) -> bool {
        self.ai_privacy_consent_version >= CURRENT_AI_PRIVACY_CONSENT_VERSION
            && self.ai_privacy_consent_scope != AiPrivacyConsentScope::None
    }

    pub fn allows_local_ai(&self) -> bool {
        self.has_valid_ai_consent()
    }

    pub fn allows_cloud_ai(&self) -> bool {
        self.ai_privacy_consent_version >= CURRENT_AI_PRIVACY_CONSENT_VERSION
            && self.ai_privacy_consent_scope == AiPrivacyConsentScope::CloudAndLocal
    }

    /// Returns `true` when the currently selected provider + base URL sends requests off-device.
    pub fn is_current_provider_cloud(&self) -> bool {
        match self.ai_provider {
            BlazeAiProvider::Gemini | BlazeAiProvider::OpenAi | BlazeAiProvider::Anthropic => true,
            BlazeAiProvider::Ollama => {
                let url = self.effective_ai_base_url();
                !is_loopback_http_url(&url)
            }
            BlazeAiProvider::OpenAiCompatible => {
                let url = self.effective_ai_base_url();
                !is_loopback_http_url(&url)
            }
        }
    }

    /// Records versioned KVKK/Privacy consent. Choosing `LocalOnly` also pins the provider to
    /// local Ollama, turns off automatic web research, and restricts image generation to local diffusion.
    pub fn grant_ai_privacy_consent(&mut self, scope: AiPrivacyConsentScope, accepted_at_iso: &str) {
        match scope {
            AiPrivacyConsentScope::None => {
                self.revoke_ai_privacy_consent();
            }
            AiPrivacyConsentScope::LocalOnly => {
                self.ai_privacy_consent_version = CURRENT_AI_PRIVACY_CONSENT_VERSION;
                self.ai_privacy_consent_scope = AiPrivacyConsentScope::LocalOnly;
                self.ai_privacy_consent_accepted_at = accepted_at_iso.trim().to_string();
                self.ai_provider = BlazeAiProvider::Ollama;
                if !is_loopback_http_url(&self.ai_custom_base_url) {
                    self.ai_custom_base_url.clear();
                }
                self.ai_web_research_enabled = false;
                self.ai_image_backend = ImageBackendPref::LocalDiffusion;
            }
            AiPrivacyConsentScope::CloudAndLocal => {
                self.ai_privacy_consent_version = CURRENT_AI_PRIVACY_CONSENT_VERSION;
                self.ai_privacy_consent_scope = AiPrivacyConsentScope::CloudAndLocal;
                self.ai_privacy_consent_accepted_at = accepted_at_iso.trim().to_string();
            }
        }
    }

    /// Revokes recorded AI privacy consent immediately, returning all AI features to gated state.
    pub fn revoke_ai_privacy_consent(&mut self) {
        self.ai_privacy_consent_version = 0;
        self.ai_privacy_consent_scope = AiPrivacyConsentScope::None;
        self.ai_privacy_consent_accepted_at.clear();
    }

    /// Resolves the active Turkish Voice Gallery profile ID (`aura`, `poyraz`, `atlas`,
    /// `lira`, `vega`, `mika`), auto-mapping each of the 6 official characters unless overridden.
    pub fn effective_tts_voice(&self) -> String {
        let custom = self.ai_voice_tts_voice.trim();
        if !custom.is_empty() {
            return match custom {
                "tr_TR-dfki-medium" => "aura".to_string(),
                "tr_TR-fahrettin-medium" => "poyraz".to_string(),
                "tr_TR-fettah-medium" => "atlas".to_string(),
                other => other.to_string(),
            };
        }
        match self.active_character() {
            Some(CompanionCharacter::Persephone) => "aura".to_string(),
            Some(CompanionCharacter::Koz) => "poyraz".to_string(),
            Some(CompanionCharacter::Stolas) => "atlas".to_string(),
            Some(CompanionCharacter::Solar) => "lira".to_string(),
            Some(CompanionCharacter::Kivilcim) => "vega".to_string(),
            Some(CompanionCharacter::Sis) => "mika".to_string(),
            None => {
                if matches!(
                    self.companion_expression,
                    CompanionExpression::Angry
                        | CompanionExpression::Suspicious
                        | CompanionExpression::Unimpressed
                ) {
                    "poyraz".to_string()
                } else {
                    "aura".to_string()
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AcousticConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_volume")]
    pub volume: f64,
    #[serde(default = "default_true")]
    pub startup_chime_enabled: bool,
}

fn default_volume() -> f64 {
    0.6
}

impl Default for AcousticConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            volume: 0.6,
            startup_chime_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MagicPointerConfig {
    /// Disabled by default out-of-the-box so first-time users never trigger Circle to Search
    /// accidentally by shaking the cursor; users opt in from SolarUI Settings -> Circle to Search.
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub shake_trigger_enabled: bool,
    /// Shake trigger sensitivity: 1 (relaxed) .. 5 (high), default 3 (balanced)
    #[serde(default = "default_magic_pointer_sensitivity")]
    pub shake_sensitivity: u8,
    /// Legacy fallback fullscreen suppression when compositor pointer-capture telemetry is unavailable
    #[serde(default = "default_true")]
    pub ignore_fullscreen: bool,
    /// Optional extra shield: also pause shake whenever a game window is focused even if the cursor is free
    /// (useful for unlocked-cursor strategy/RTS/MOBA games; pointer capture/lock/hide always pauses automatically)
    #[serde(default)]
    pub pause_in_game_windows: bool,
    /// Show a non-intrusive status notice when entering a game explaining how to toggle Circle to Search
    #[serde(default = "default_true")]
    pub notify_on_game_launch: bool,
    /// Optional Niri keyboard shortcut (e.g. "Mod+Shift+M", "Mod+C", or "" for none)
    #[serde(default = "default_magic_pointer_shortcut")]
    pub shortcut: String,
}

fn default_magic_pointer_sensitivity() -> u8 {
    3
}

fn default_magic_pointer_shortcut() -> String {
    "Mod+Shift+M".to_string()
}

impl Default for MagicPointerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            shake_trigger_enabled: true,
            shake_sensitivity: 3,
            ignore_fullscreen: true,
            pause_in_game_windows: false,
            notify_on_game_launch: true,
            shortcut: default_magic_pointer_shortcut(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SolarWallpaperMode {
    #[default]
    Static,
    Transition,
    Loop,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SolarWallpaperConfig {
    #[serde(default)]
    pub mode: SolarWallpaperMode,
    #[serde(default)]
    pub video_path: String,
    #[serde(default)]
    pub cache_dir: String,
    #[serde(default = "default_true")]
    pub pause_on_fullscreen: bool,
    #[serde(default = "default_true")]
    pub sync_sddm_first_frame: bool,
    #[serde(default)]
    pub accent_override: String,
}

impl Default for SolarWallpaperConfig {
    fn default() -> Self {
        Self {
            mode: SolarWallpaperMode::Static,
            video_path: "/usr/share/backgrounds/blazeos/solarwallpapers/solar_eclipse.webm"
                .to_string(),
            cache_dir: String::new(),
            pause_on_fullscreen: true,
            sync_sddm_first_frame: true,
            accent_override: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OobeConfig {
    #[serde(default = "default_true")]
    pub completed: bool,
    #[serde(default)]
    pub initial_user: String,
}

impl Default for OobeConfig {
    fn default() -> Self {
        Self {
            completed: true,
            initial_user: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrupt_configuration_is_distinguished_from_missing_configuration() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        assert!(SolarConfig::load_from(&path).is_ok());
        fs::write(&path, "[broken").unwrap();
        assert_eq!(
            SolarConfig::load_from(&path).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "[broken");
    }

    #[test]
    fn test_default_config() {
        let cfg = SolarConfig::default();
        assert!(
            !cfg.taskbar.enabled,
            "Taskbar must be disabled by default (only Noctalia bar)!"
        );
        assert_eq!(cfg.taskbar.theme_mode, "dark");
        assert_eq!(cfg.taskbar.start_menu_icon, "solar-logo");
        assert!(cfg.shortcuts_hud.show_at_startup);
        assert_eq!(cfg.branding.name, "SolarUI");
        assert_eq!(cfg.shell.engine, ShellEngine::Noctalia);
        assert_eq!(cfg.shell.launcher_provider, SurfaceProvider::Noctalia);
        assert_eq!(cfg.shell.dashboard_provider, SurfaceProvider::Caelestia);
        assert_eq!(cfg.performance.profile, PerformanceProfile::Balanced);

        let toml_str = toml::to_string(&cfg).expect("Serialize toml");
        let parsed: SolarConfig = toml::from_str(&toml_str).expect("Deserialize toml");
        assert_eq!(cfg, parsed);
    }

    #[test]
    fn solar_wallpaper_accent_override_defaults_empty_and_roundtrips() {
        let legacy: SolarConfig = toml::from_str(
            r#"
[solar_wallpaper]
mode = "transition"
video_path = "/usr/share/backgrounds/blazeos/solarwallpapers/liquid_glass.frag.qsb"
"#,
        )
        .unwrap();
        assert_eq!(legacy.solar_wallpaper.accent_override, "");

        let mut updated = legacy;
        updated.solar_wallpaper.accent_override = "#ff6a24".to_string();
        let raw = toml::to_string(&updated).unwrap();
        let roundtrip: SolarConfig = toml::from_str(&raw).unwrap();
        assert_eq!(roundtrip.solar_wallpaper.accent_override, "#ff6a24");
    }

    #[test]
    fn test_engine_parsing_and_defaults() {
        assert_eq!(
            "noctalia".parse::<ShellEngine>().unwrap(),
            ShellEngine::Noctalia
        );
        assert_eq!(
            "caelestia".parse::<ShellEngine>().unwrap(),
            ShellEngine::Caelestia
        );
        assert_eq!(
            "hybrid".parse::<ShellEngine>().unwrap(),
            ShellEngine::Noctalia
        );
        assert_eq!(
            "end4-pc".parse::<ShellEngine>().unwrap(),
            ShellEngine::End4Pc
        );
        assert_eq!(
            "ii-p3drovfx".parse::<ShellEngine>().unwrap(),
            ShellEngine::IiP3drovfx
        );
        assert_eq!(
            "p3drovfx".parse::<ShellEngine>().unwrap(),
            ShellEngine::IiP3drovfx
        );
        assert_eq!(
            "ii-vynx".parse::<ShellEngine>().unwrap(),
            ShellEngine::IiP3drovfx
        );
        assert_eq!(
            "we10x".parse::<ShellEngine>().unwrap(),
            ShellEngine::We10x
        );
        assert_eq!(
            "win10".parse::<ShellEngine>().unwrap(),
            ShellEngine::We10x
        );
        assert_eq!(
            "solar-native".parse::<ShellEngine>().unwrap(),
            ShellEngine::SolarNative
        );
        assert_eq!(
            "solarui-layer".parse::<ShellEngine>().unwrap(),
            ShellEngine::SolarNative
        );
        assert_eq!(ShellEngine::SolarNative.as_str(), "solar-native");
        let err = "invalid_engine".parse::<ShellEngine>().unwrap_err();
        assert!(err.contains("noctalia, caelestia, end4-pc, ii-p3drovfx, we10x, solar-native"));

        // Backward-compatibility: experimental_features defaults to false when omitted in TOML
        let legacy: SolarConfig = toml::from_str("[shell]\nengine = \"noctalia\"\n").unwrap();
        assert!(!legacy.shell.experimental_features);
        let beta: SolarConfig = toml::from_str(
            "[shell]\nengine = \"solar-native\"\nexperimental_features = true\n",
        )
        .unwrap();
        assert_eq!(beta.shell.engine, ShellEngine::SolarNative);
        assert!(beta.shell.experimental_features);
    }

    #[test]
    fn test_surface_provider_parsing() {
        assert_eq!(
            "noctalia".parse::<SurfaceProvider>().unwrap(),
            SurfaceProvider::Noctalia
        );
        assert_eq!(
            "caelestia".parse::<SurfaceProvider>().unwrap(),
            SurfaceProvider::Caelestia
        );
        assert_eq!(
            "solarui".parse::<SurfaceProvider>().unwrap(),
            SurfaceProvider::SolarUI
        );
        assert_eq!(
            "end4-pc".parse::<SurfaceProvider>().unwrap(),
            SurfaceProvider::End4Pc
        );
        assert_eq!(
            "ii-p3drovfx".parse::<SurfaceProvider>().unwrap(),
            SurfaceProvider::IiP3drovfx
        );
        assert_eq!(
            "we10x".parse::<SurfaceProvider>().unwrap(),
            SurfaceProvider::We10x
        );
        assert!("invalid_provider".parse::<SurfaceProvider>().is_err());
    }

    #[test]
    fn test_performance_profile_parsing() {
        assert_eq!(
            "legacy".parse::<PerformanceProfile>().unwrap(),
            PerformanceProfile::Legacy
        );
        assert_eq!(
            "balanced".parse::<PerformanceProfile>().unwrap(),
            PerformanceProfile::Balanced
        );
        assert_eq!(
            "ultra".parse::<PerformanceProfile>().unwrap(),
            PerformanceProfile::Ultra
        );
        assert!("invalid_profile".parse::<PerformanceProfile>().is_err());
    }

    #[test]
    fn test_migration_and_partial_toml() {
        let partial_toml = r#"
            [shell]
            engine = "hybrid"
            launcher_provider = "caelestia"

            [performance]
            profile = "ultra"
        "#;

        let parsed: SolarConfig = toml::from_str(partial_toml).expect("Parse partial toml");
        assert_eq!(parsed.shell.engine, ShellEngine::Noctalia);
        assert_eq!(parsed.shell.launcher_provider, SurfaceProvider::Caelestia);
        // Omitted fields should receive their respective defaults!
        assert_eq!(parsed.shell.dashboard_provider, SurfaceProvider::Caelestia);
        assert_eq!(parsed.shell.bar_provider, SurfaceProvider::Noctalia);
        assert_eq!(parsed.performance.profile, PerformanceProfile::Ultra);
        assert!(parsed.performance.blur);
        assert!(!parsed.taskbar.enabled);
    }

    #[test]
    fn duplicate_toml_sections_and_keys_are_merged_preserving_last_value() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            r#"
[shell]
engine = "caelestia"

[omnibar]
enabled = true
enable_web_search = true

[omnibar]
enable_web_search = false
"#,
        )
        .unwrap();

        let cfg = SolarConfig::load_from(&path).expect("Should merge duplicate [omnibar] table");
        assert_eq!(cfg.shell.engine, ShellEngine::Caelestia);
        assert!(cfg.omnibar.enabled);
        assert!(!cfg.omnibar.enable_web_search);
    }

    #[test]
    fn turkish_locale_and_enum_case_insensitive_parsing() {
        assert_eq!("NOCTALIA".parse::<ShellEngine>().unwrap(), ShellEngine::Noctalia);
        assert_eq!("CAELESTIA".parse::<SurfaceProvider>().unwrap(), SurfaceProvider::Caelestia);
        assert_eq!("ULTRA".parse::<PerformanceProfile>().unwrap(), PerformanceProfile::Ultra);
    }

    #[test]
    fn omnibar_legacy_toml_defaults_to_persephone_and_gemini() {
        let legacy_toml = r#"
            [omnibar]
            enabled = true
            search_engine = "Google"
            ai_api_key = "legacy-secret-123"
        "#;
        let cfg: SolarConfig = toml::from_str(legacy_toml).expect("Parse legacy omnibar TOML");
        assert!(cfg.omnibar.enabled);
        assert_eq!(cfg.omnibar.search_engine, "Google");
        assert_eq!(cfg.omnibar.ai_api_key, "legacy-secret-123");
        assert!(cfg.omnibar.companion_panel_open);
        assert_eq!(cfg.omnibar.companion_name, "Persephone");
        assert!(!cfg.omnibar.companion_name_custom);
        assert_eq!(cfg.omnibar.companion_shape, CompanionShape::Pebble);
        assert_eq!(cfg.omnibar.companion_expression, CompanionExpression::Attentive);
        assert_eq!(cfg.omnibar.companion_color, "#1e1e22");
        assert_eq!(cfg.omnibar.ai_provider, BlazeAiProvider::Gemini);
        assert_eq!(cfg.omnibar.ai_model, "gemini-3.8-flash");
        assert_eq!(cfg.omnibar.effective_ai_model(), "gemini-3.8-flash");
        assert!(cfg.omnibar.ai_persist_chat);
        assert!(cfg.omnibar.ai_local_memory_enabled);
        assert!(cfg.omnibar.ai_include_blazeos_guide);

        // Deprecated persisted Gemini 2.5/2.0 Flash defaults auto-upgrade to gemini-3.8-flash
        let mut legacy_gemini = cfg.omnibar.clone();
        legacy_gemini.ai_model = "gemini-2.5-flash".to_string();
        assert_eq!(legacy_gemini.effective_ai_model(), "gemini-3.8-flash");
        legacy_gemini.ai_model = "models/gemini-2.0-flash".to_string();
        assert_eq!(legacy_gemini.effective_ai_model(), "gemini-3.8-flash");
        legacy_gemini.ai_model = "models/gemini-3.8-pro".to_string();
        assert_eq!(legacy_gemini.effective_ai_model(), "gemini-3.8-pro");
    }

    #[test]
    fn companion_shapes_expressions_and_name_locking() {
        assert_eq!(CompanionShape::ALL.len(), 8);
        for shape in CompanionShape::ALL {
            let parsed: CompanionShape = shape.as_str().parse().unwrap();
            assert_eq!(parsed, shape);
            assert!(!shape.label_tr().is_empty());
        }

        assert_eq!(CompanionExpression::ALL.len(), 16);
        for expr in CompanionExpression::ALL {
            let parsed: CompanionExpression = expr.as_str().parse().unwrap();
            assert_eq!(parsed, expr);
            assert!(!expr.title_tr().is_empty());
            assert!(!expr.default_name().is_empty());
            assert!(!expr.meaning_tr().is_empty());
            assert!(!expr.persona_prompt_tr().is_empty());
        }

        let mut omnibar = OmnibarConfig::default();
        assert!(!omnibar.ai_slang_enabled, "Argo serbest must default to false!");
        assert_eq!(omnibar.effective_companion_name(), "Persephone");
        assert!(!omnibar.wears_round_glasses());
        omnibar.set_companion_expression(CompanionExpression::Angry);
        assert_eq!(omnibar.effective_companion_name(), "Köz");
        omnibar.set_companion_expression(CompanionExpression::Excited);
        assert_eq!(omnibar.effective_companion_name(), "Kıvılcım");
        omnibar.set_companion_expression(CompanionExpression::Curious);
        assert_eq!(omnibar.effective_companion_name(), "Stolas");
        assert!(omnibar.wears_round_glasses());
        omnibar.set_companion_expression(CompanionExpression::Laughing);
        assert_eq!(omnibar.effective_companion_name(), "Sis");
        assert!(!omnibar.wears_round_glasses());
        omnibar.set_companion_expression(CompanionExpression::Sleepy);
        assert_eq!(omnibar.effective_companion_name(), "Solar");

        // Preset locking: selecting Stolas keeps Stolas + glasses even when expression changes
        omnibar.apply_character_preset(CompanionCharacter::Stolas);
        assert_eq!(omnibar.effective_companion_name(), "Stolas");
        assert!(omnibar.wears_round_glasses());
        omnibar.set_companion_expression(CompanionExpression::Happy);
        assert_eq!(omnibar.effective_companion_name(), "Stolas");
        assert!(omnibar.wears_round_glasses());

        omnibar.set_custom_companion_name("Ateş");
        assert!(omnibar.companion_name_custom);
        omnibar.set_companion_expression(CompanionExpression::Happy);
        assert_eq!(omnibar.effective_companion_name(), "Ateş");
        assert!(!omnibar.wears_round_glasses());

        omnibar.reset_companion_name();
        assert!(!omnibar.companion_name_custom);
        assert_eq!(omnibar.effective_companion_name(), "Persephone");

        assert_eq!(CompanionCharacter::ALL.len(), 6);
        for ch in CompanionCharacter::ALL {
            assert_eq!(CompanionCharacter::from_name(ch.display_name()), Some(ch));
            assert!(!ch.role_title_tr().is_empty());
            assert!(!ch.focus_summary_tr().is_empty());
        }
    }

    #[test]
    fn blazeai_provider_serialization_and_aliases() {
        assert_eq!(BlazeAiProvider::ALL.len(), 5);
        for p in BlazeAiProvider::ALL {
            let parsed: BlazeAiProvider = p.as_str().parse().unwrap();
            assert_eq!(parsed, p);
        }
        let toml_str = r#"
            [omnibar]
            ai_provider = "open_ai"
        "#;
        let cfg: SolarConfig = toml::from_str(toml_str).unwrap();
        assert_eq!(cfg.omnibar.ai_provider, BlazeAiProvider::OpenAi);

        let toml_str2 = r#"
            [omnibar]
            ai_provider = "openai"
        "#;
        let cfg2: SolarConfig = toml::from_str(toml_str2).unwrap();
        assert_eq!(cfg2.omnibar.ai_provider, BlazeAiProvider::OpenAi);

        // Studio theme defaults and round-trip serialization
        assert_eq!(StudioThemePreset::ALL.len(), 5);
        assert_eq!(cfg2.omnibar.studio_theme.preset, StudioThemePreset::AntigravityObsidian);
        assert_eq!(cfg2.omnibar.studio_theme.accent_hex, "#38bdf8");
        assert_eq!(cfg2.omnibar.studio_theme.border_contrast, 48);
        assert!(cfg2.omnibar.ai_layout_engineering);
        assert!(!cfg2.omnibar.ai_send_with_ctrl_enter);
    }

    #[test]
    fn ai_privacy_consent_versioning_scopes_and_loopback_classification() {
        assert_eq!(CURRENT_AI_PRIVACY_CONSENT_VERSION, 1);

        // Fresh default config starts unconsented
        let mut cfg = OmnibarConfig::default();
        assert_eq!(cfg.ai_privacy_consent_version, 0);
        assert_eq!(cfg.ai_privacy_consent_scope, AiPrivacyConsentScope::None);
        assert!(cfg.ai_privacy_consent_accepted_at.is_empty());
        assert!(!cfg.has_valid_ai_consent());
        assert!(!cfg.allows_local_ai());
        assert!(!cfg.allows_cloud_ai());
        assert!(cfg.is_current_provider_cloud());

        // Legacy TOML missing consent fields deserializes cleanly as unconsented
        let legacy: SolarConfig = toml::from_str("[omnibar]\nai_provider = \"ollama\"\n").unwrap();
        assert_eq!(legacy.omnibar.ai_privacy_consent_version, 0);
        assert_eq!(legacy.omnibar.ai_privacy_consent_scope, AiPrivacyConsentScope::None);
        assert!(!legacy.omnibar.has_valid_ai_consent());
        assert!(!legacy.omnibar.is_current_provider_cloud());

        // LocalOnly consent enforces Ollama + disables cloud research & cloud image fallback
        cfg.ai_provider = BlazeAiProvider::Gemini;
        cfg.ai_web_research_enabled = true;
        cfg.ai_image_backend = ImageBackendPref::AutoHybrid;
        cfg.grant_ai_privacy_consent(AiPrivacyConsentScope::LocalOnly, "2026-12-05T17:00:00Z");
        assert_eq!(cfg.ai_privacy_consent_version, CURRENT_AI_PRIVACY_CONSENT_VERSION);
        assert_eq!(cfg.ai_privacy_consent_scope, AiPrivacyConsentScope::LocalOnly);
        assert_eq!(cfg.ai_privacy_consent_accepted_at, "2026-12-05T17:00:00Z");
        assert_eq!(cfg.ai_provider, BlazeAiProvider::Ollama);
        assert!(!cfg.ai_web_research_enabled);
        assert_eq!(cfg.ai_image_backend, ImageBackendPref::LocalDiffusion);
        assert!(cfg.has_valid_ai_consent());
        assert!(cfg.allows_local_ai());
        assert!(!cfg.allows_cloud_ai());
        assert!(!cfg.is_current_provider_cloud());

        // Upgrade to CloudAndLocal unlocks cloud providers
        cfg.grant_ai_privacy_consent(AiPrivacyConsentScope::CloudAndLocal, "2026-12-05T17:05:00Z");
        assert!(cfg.has_valid_ai_consent());
        assert!(cfg.allows_local_ai());
        assert!(cfg.allows_cloud_ai());

        // Outdated version invalidates consent even if scope is set
        cfg.ai_privacy_consent_version = 0;
        assert!(!cfg.has_valid_ai_consent());
        assert!(!cfg.allows_local_ai());
        assert!(!cfg.allows_cloud_ai());

        // Revoke resets everything
        cfg.grant_ai_privacy_consent(AiPrivacyConsentScope::CloudAndLocal, "2026-12-05T17:05:00Z");
        cfg.revoke_ai_privacy_consent();
        assert_eq!(cfg.ai_privacy_consent_version, 0);
        assert_eq!(cfg.ai_privacy_consent_scope, AiPrivacyConsentScope::None);
        assert!(cfg.ai_privacy_consent_accepted_at.is_empty());
        assert!(!cfg.has_valid_ai_consent());

        // Loopback vs remote endpoint classification (no spoofing / host-confusion)
        assert!(is_loopback_http_url("http://127.0.0.1:11434"));
        assert!(is_loopback_http_url("http://localhost:8080/v1"));
        assert!(is_loopback_http_url("http://[::1]:11434"));
        assert!(!is_loopback_http_url("https://openrouter.ai/api/v1"));
        assert!(!is_loopback_http_url("http://192.168.1.50:11434"));
        assert!(!is_loopback_http_url("http://127.0.0.1.evil.com/v1"));
        assert!(!is_loopback_http_url("http://localhost.evil.com/v1"));
        assert!(!is_loopback_http_url(r"http://evil.com\@127.0.0.1"));
        assert!(!is_loopback_http_url("http://user@127.0.0.1:11434"));
        assert!(!is_loopback_http_url("http://[::1]:bad"));
        assert!(!is_loopback_http_url("http://[::1]:99999"));
        assert!(!is_loopback_http_url(r"http://127.0.0.1\evil.com"));

        cfg.ai_provider = BlazeAiProvider::Ollama;
        cfg.ai_custom_base_url = "http://192.168.1.50:11434".to_string();
        assert!(cfg.is_current_provider_cloud());

        cfg.ai_provider = BlazeAiProvider::OpenAiCompatible;
        cfg.ai_custom_base_url = "http://127.0.0.1:8080/v1".to_string();
        assert!(!cfg.is_current_provider_cloud());
        cfg.ai_custom_base_url = "https://openrouter.ai/api/v1".to_string();
        assert!(cfg.is_current_provider_cloud());

        // TOML round-trip
        let mut sc = SolarConfig::default();
        assert!(!sc.magic_pointer.enabled, "Circle to Search must default to OFF out-of-the-box");
        assert!(sc.magic_pointer.shake_trigger_enabled);
        let parsed_empty: SolarConfig = toml::from_str("").unwrap();
        assert!(!parsed_empty.magic_pointer.enabled, "Missing [magic_pointer] section must default to OFF");
        sc.omnibar.grant_ai_privacy_consent(AiPrivacyConsentScope::LocalOnly, "2026-12-05T17:10:00Z");
        let serialized = toml::to_string(&sc).unwrap();
        let parsed: SolarConfig = toml::from_str(&serialized).unwrap();
        assert_eq!(parsed.omnibar.ai_privacy_consent_version, 1);
        assert_eq!(parsed.omnibar.ai_privacy_consent_scope, AiPrivacyConsentScope::LocalOnly);
        assert_eq!(parsed.omnibar.ai_privacy_consent_accepted_at, "2026-12-05T17:10:00Z");
    }

    #[test]
    fn live_companion_config_defaults_clamping_and_roundtrip() {
        // Legacy TOML missing all Live fields must deserialize cleanly with stock defaults
        let legacy: SolarConfig = toml::from_str("[omnibar]\nai_provider = \"gemini\"\n").unwrap();
        assert!(legacy.omnibar.ai_edge_glow_animation);
        assert!(!legacy.omnibar.live_onboarding_seen);
        assert_eq!(legacy.omnibar.live_vision_mode, LiveVisionMode::EventDriven);
        assert_eq!(legacy.omnibar.live_proactive_cooldown_sec, 12);
        assert_eq!(legacy.omnibar.effective_live_proactive_cooldown_sec(), 12);
        assert!(legacy.omnibar.live_sensitive_app_blocklist.is_empty());
        assert!(legacy.omnibar.live_game_driver_enabled);
        assert!(legacy.omnibar.live_desktop_control_enabled);

        // Clamping checks
        let mut cfg = OmnibarConfig::default();
        cfg.live_proactive_cooldown_sec = 1;
        assert_eq!(cfg.effective_live_proactive_cooldown_sec(), 5);
        cfg.live_proactive_cooldown_sec = 999;
        assert_eq!(cfg.effective_live_proactive_cooldown_sec(), 120);

        // Mode cycling and lossy parsing
        assert_eq!(LiveVisionMode::EventDriven.next(), LiveVisionMode::ContinuousSilent);
        assert_eq!(
            LiveVisionMode::ContinuousSilent.next(),
            LiveVisionMode::ContinuousProactive
        );
        assert_eq!(
            LiveVisionMode::ContinuousProactive.next(),
            LiveVisionMode::EventDriven
        );
        assert_eq!(
            LiveVisionMode::from_str_lossy("continuous_proactive"),
            LiveVisionMode::ContinuousProactive
        );
        assert_eq!(
            LiveVisionMode::from_str_lossy("unknown"),
            LiveVisionMode::EventDriven
        );

        // Full TOML round-trip
        let mut full = SolarConfig::default();
        full.omnibar.ai_edge_glow_animation = false;
        full.omnibar.live_onboarding_seen = true;
        full.omnibar.live_game_driver_enabled = false;
        full.omnibar.live_desktop_control_enabled = false;
        full.omnibar.live_vision_mode = LiveVisionMode::ContinuousProactive;
        full.omnibar.live_proactive_cooldown_sec = 20;
        full.omnibar.live_sensitive_app_blocklist = vec!["my-bank".to_string()];
        let serialized = toml::to_string(&full).unwrap();
        let reparsed: SolarConfig = toml::from_str(&serialized).unwrap();
        assert!(!reparsed.omnibar.ai_edge_glow_animation);
        assert!(reparsed.omnibar.live_onboarding_seen);
        assert!(!reparsed.omnibar.live_game_driver_enabled);
        assert!(!reparsed.omnibar.live_desktop_control_enabled);
        assert_eq!(
            reparsed.omnibar.live_vision_mode,
            LiveVisionMode::ContinuousProactive
        );
        assert_eq!(reparsed.omnibar.effective_live_proactive_cooldown_sec(), 20);
        assert_eq!(
            reparsed.omnibar.live_sensitive_app_blocklist,
            vec!["my-bank".to_string()]
        );
    }

    #[test]
    fn live_iso_detection_and_legacy_performance_defaults() {
        assert!(SolarConfig::is_live_iso_cmdline(
            "BOOT_IMAGE=/images/pxeboot/vmlinuz root=live:CDLABEL=BlazeOS rd.live.image quiet"
        ));
        assert!(SolarConfig::is_live_iso_cmdline("root=live:/dev/sr0"));
        assert!(!SolarConfig::is_live_iso_cmdline(
            "BOOT_IMAGE=/vmlinuz root=UUID=1234 ro rhgb quiet"
        ));

        let normal = SolarConfig::default_for_env(false);
        assert_eq!(normal.performance.profile, PerformanceProfile::Balanced);
        assert!(normal.performance.blur);

        let live = SolarConfig::default_for_env(true);
        assert_eq!(live.performance.profile, PerformanceProfile::Legacy);
        assert!(!live.performance.blur);
        assert!(!live.performance.shadows);
        assert!(!live.effective_appearance().glass_blur_enabled);
    }

    #[test]
    fn ai_digest_and_proactive_defaults_clamping_and_toml_roundtrip() {
        let cfg = SolarConfig::default();
        assert!(!cfg.omnibar.ai_digest.enabled);
        assert!(!cfg.omnibar.ai_digest.gmail_enabled);
        assert!(!cfg.omnibar.ai_digest.calendar_enabled);
        assert!(!cfg.omnibar.ai_digest.linkedin_enabled);
        assert!(cfg.omnibar.ai_digest.push_to_firebond);
        assert!(cfg.omnibar.ai_digest.desktop_notify);
        assert_eq!(cfg.omnibar.ai_digest.interval, AiDigestInterval::Hourly);
        assert_eq!(cfg.omnibar.ai_digest.interval.interval_secs(), 3600);
        assert_eq!(
            AiDigestInterval::from_str_lossy("4h"),
            AiDigestInterval::EveryFourHours
        );
        assert_eq!(AiDigestInterval::from_str_lossy("daily").interval_secs(), 86_400);

        assert!(!cfg.omnibar.proactive_ai.enabled);
        assert_eq!(cfg.omnibar.proactive_ai.effective_delay_secs(), 25);
        assert_eq!(cfg.omnibar.proactive_ai.effective_quiet_start_hour(), 23);
        assert_eq!(cfg.omnibar.proactive_ai.effective_quiet_end_hour(), 8);
        assert_eq!(cfg.omnibar.proactive_ai.effective_min_cooldown_hours(), 6);
        assert!(cfg.omnibar.proactive_ai.humor_enabled);

        let clamped = ProactiveAiConfig {
            enabled: true,
            delay_secs: 3,
            quiet_start_hour: 99,
            quiet_end_hour: 42,
            min_cooldown_hours: 200,
            humor_enabled: false,
        };
        assert_eq!(clamped.effective_delay_secs(), 15);
        assert_eq!(clamped.effective_quiet_start_hour(), 23);
        assert_eq!(clamped.effective_quiet_end_hour(), 23);
        assert_eq!(clamped.effective_min_cooldown_hours(), 72);

        let mut custom = SolarConfig::default();
        custom.omnibar.ai_digest.enabled = true;
        custom.omnibar.ai_digest.interval = AiDigestInterval::EveryFourHours;
        custom.omnibar.ai_digest.calendar_ics_url = "https://calendar.example.com/feed.ics".into();
        custom.omnibar.proactive_ai = clamped;
        let encoded = toml::to_string(&custom).expect("serialize config");
        let parsed: SolarConfig = toml::from_str(&encoded).expect("deserialize config");
        assert_eq!(parsed.omnibar.ai_digest, custom.omnibar.ai_digest);
        assert_eq!(parsed.omnibar.proactive_ai, custom.omnibar.proactive_ai);
    }

    #[test]
    fn cyber_mode_character_eligibility_only_allows_persephone_stolas_koz() {
        assert!(CompanionCharacter::Persephone.supports_cyber_mode());
        assert!(CompanionCharacter::Stolas.supports_cyber_mode());
        assert!(CompanionCharacter::Koz.supports_cyber_mode());
        assert!(!CompanionCharacter::Solar.supports_cyber_mode());
        assert!(!CompanionCharacter::Kivilcim.supports_cyber_mode());
        assert!(!CompanionCharacter::Sis.supports_cyber_mode());
        assert_eq!(CompanionCharacter::CYBER_ELIGIBLE.len(), 3);
    }

    #[test]
    fn legacy_omnibar_json_deserializes_with_safe_cyber_defaults() {
        let cfg: OmnibarConfig = serde_json::from_str("{}").expect("default omnibar");
        assert!(!cfg.cyber_security.enabled);
        assert_eq!(
            cfg.cyber_security.target_scope,
            CyberTargetScope::QemuAndRepoOnly
        );
        assert_eq!(
            cfg.cyber_security.qemu_target_mode,
            CyberQemuTargetMode::LiveIso
        );
        assert_eq!(
            cfg.cyber_security.execution_profile,
            CyberExecutionProfile::HotDualVram8Gb
        );
        assert_eq!(cfg.cyber_security.qemu_memory_mb, 3072);
        assert_eq!(cfg.cyber_security.qemu_firmware, "uefi");
        assert_eq!(cfg.cyber_security.qemu_idle_timeout_secs, 900);
        assert!(cfg.cyber_security.web_intel_enabled);
        assert!(cfg.cyber_security.trace_flywheel_enabled);
        assert!(cfg.cyber_security.previous_non_cyber_character.is_none());
        assert!(cfg.cyber_security.qemu_iso_path.is_empty());
        assert!(cfg.cyber_security.qemu_golden_disk_path.is_empty());
        assert!(cfg.cyber_security.qemu_golden_ovmf_vars_path.is_empty());
        assert!(cfg.cyber_security.llama_server_preset_path.is_empty());
        assert!(cfg.cyber_security.orchestrator.base_url.is_empty());
        assert!(cfg.cyber_security.specialist_base.base_url.is_empty());
        assert_eq!(cfg.cyber_security.lora_sast.lora_adapter, "cyber_sast.gguf");
        assert_eq!(
            cfg.cyber_security.lora_vm_probe.lora_adapter,
            "cyber_vm_probe.gguf"
        );
        assert_eq!(
            cfg.cyber_security.lora_cve_web.lora_adapter,
            "cyber_cve_web.gguf"
        );
        assert_eq!(
            cfg.cyber_security.lora_verifier.lora_adapter,
            "cyber_verifier.gguf"
        );
        assert!(cfg.subagent_router.orchestrator.base_url.is_empty());
    }

    #[test]
    fn cyber_security_clamp_qemu_memory_mb_bounds() {
        let mut cyber = CyberSecurityConfig::default();
        cyber.qemu_memory_mb = 512;
        cyber.clamp_qemu_memory_mb();
        assert_eq!(cyber.qemu_memory_mb, 2048);

        cyber.qemu_memory_mb = 16384;
        cyber.clamp_qemu_memory_mb();
        assert_eq!(cyber.qemu_memory_mb, 8192);

        cyber.qemu_memory_mb = 4096;
        cyber.clamp_qemu_memory_mb();
        assert_eq!(cyber.qemu_memory_mb, 4096);
    }
}
