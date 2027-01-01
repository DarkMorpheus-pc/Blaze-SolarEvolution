// ==============================================================================
// SolarUI Settings v2 — Android-Style Non-Destructive SystemUI Reload Engine
// Switching BlazeDesignLanguage packs updates design tokens, icons, Niri KDL
// rules, GTK4/3 & Flatpak overrides, and cleanly restarts SystemUI surfaces
// (solar-settings, active bar/shell, optional taskbar, desktop clock) WITHOUT
// closing open user applications (browsers, IDEs, games).
// ==============================================================================

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Label, Orientation, Overlay, Window};
use solar_common::{
    t, BlazeAppearanceConfig, BlazeDesignLanguage, BlazeThemePreset, PerformanceProfile,
    ShellEngine, SolarConfig,
};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

static SYSTEMUI_RELOADING: AtomicBool = AtomicBool::new(false);

/// Returns `true` while an Android-style SystemUI pack transition is in flight so
/// live config watchers do not redundantly rebuild the closing window behind the curtain.
pub fn is_systemui_reloading() -> bool {
    SYSTEMUI_RELOADING.load(Ordering::Acquire)
}

/// Computes CLI arguments used to cleanly re-launch `solar-settings` on the same tab.
pub fn build_settings_relaunch_args(active_tab: &str) -> Vec<String> {
    let tab = if active_tab.trim().is_empty() {
        "personalize"
    } else {
        active_tab.trim()
    };
    vec!["settings".to_string(), tab.to_string()]
}

/// Resolves an unimplemented pack request back to the stock implemented pack.
pub fn normalize_implemented_pack(target: BlazeDesignLanguage) -> BlazeDesignLanguage {
    if target.is_implemented() {
        target
    } else {
        BlazeDesignLanguage::BlazeKinetic
    }
}

/// Applies all SystemUI configuration artifacts and reloads active desktop shell
/// surfaces non-destructively (100% GTK-free — safe to run off the GTK main thread!).
pub fn reload_system_ui_surfaces(cfg: &SolarConfig) {
    crate::appearance_sync::sync_system_appearance_headless(cfg);
    crate::appearance_sync::reload_active_quickshell_for_icon_change(cfg);

    if cfg.shell.engine == ShellEngine::We10x {
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new(&exe).args(["we10x-config", "reload"]).spawn();
        }
    }
    crate::settings_gui::restart_taskbar_if_enabled();
}

/// Transitions an appearance config cleanly when switching between implemented
/// `BlazeDesignLanguage` packs:
/// - Swaps stock pack-signature accents (`#e02626`/`#d71921` <-> `#38bdf8`/`#0071e3`)
///   while preserving any explicit custom user swatch (e.g., Emerald, Amber, Cobalt).
/// - On non-Legacy hardware, automatically activates Frosted Glass presets when entering
///   `SolarGlass` from stock matte presets, and restores matte monochrome presets when
///   returning to `BlazeKinetic`.
pub fn transition_appearance_for_pack(
    current: &BlazeAppearanceConfig,
    target: BlazeDesignLanguage,
    perf_profile: PerformanceProfile,
) -> BlazeAppearanceConfig {
    let resolved = normalize_implemented_pack(target);
    let mut app = crate::settings_v2::theme::effective_pack_appearance(current);
    let prev_lang = app.design_language;
    app.design_language = resolved;

    if prev_lang != resolved {
        // Smart preset pairing across packs (respecting Light vs Dark polarity & Legacy gate)
        let is_legacy = perf_profile == PerformanceProfile::Legacy;
        if resolved == BlazeDesignLanguage::SolarGlass && !is_legacy {
            app.glass_blur_enabled = true;
            if matches!(
                app.preset,
                BlazeThemePreset::AntigravityObsidian
                    | BlazeThemePreset::WarmCarbon
                    | BlazeThemePreset::MidnightSlate
                    | BlazeThemePreset::PureOled
            ) {
                app.preset = BlazeThemePreset::FrostedDark;
            } else if matches!(
                app.preset,
                BlazeThemePreset::PorcelainLight | BlazeThemePreset::WarmPaperLight
            ) {
                app.preset = BlazeThemePreset::FrostedLight;
            }
        } else if resolved == BlazeDesignLanguage::BlazeKinetic {
            if app.preset == BlazeThemePreset::FrostedDark {
                app.preset = BlazeThemePreset::AntigravityObsidian;
            } else if app.preset == BlazeThemePreset::FrostedLight {
                app.preset = BlazeThemePreset::PorcelainLight;
            }
        }

        // Swap stock signature accents seamlessly across all 3 packs; preserve explicit custom user accents
        let is_prev_stock_accent = app.accent_hex.eq_ignore_ascii_case("#e02626")
            || app.accent_hex.eq_ignore_ascii_case("#d71921")
            || app.accent_hex.eq_ignore_ascii_case("#38bdf8")
            || app.accent_hex.eq_ignore_ascii_case("#0071e3")
            || app.accent_hex.eq_ignore_ascii_case("#d0bcff")
            || app.accent_hex.eq_ignore_ascii_case("#6750a4");
        if is_prev_stock_accent {
            app.accent_hex = resolved
                .default_accent_hex(app.preset.is_light())
                .to_string();
        }
    }

    crate::settings_v2::theme::effective_pack_appearance(&app)
}

/// Persists `target_lang` (preserving explicit user accent choices while transitioning
/// pack-signature defaults cleanly), updates GTK4 Settings on the main thread, displays
/// a SystemUI reload curtain, synchronizes all SystemUI surfaces off-thread, and cleanly
/// relaunches `solar-settings` on `active_tab` without closing user applications.
pub fn apply_design_language_and_reload_ui(
    target_lang: BlazeDesignLanguage,
    active_tab: String,
    window: &Window,
    root_overlay: &Overlay,
) {
    if SYSTEMUI_RELOADING.swap(true, Ordering::AcqRel) {
        return;
    }

    let resolved_lang = normalize_implemented_pack(target_lang);
    let mut cfg = SolarConfig::load();
    let app = transition_appearance_for_pack(
        &cfg.effective_appearance(),
        resolved_lang,
        cfg.performance.profile,
    );
    let tokens = crate::settings_v2::theme::tokens_for(&app);
    cfg.set_appearance(app);
    if let Err(e) = cfg.save() {
        tracing::warn!("SystemUI reload failed to persist SolarConfig: {}", e);
    }

    // Apply GTK4 dark/light preference strictly on the GTK main thread
    if let Some(settings) = gtk4::Settings::default() {
        settings.set_gtk_application_prefer_dark_theme(!tokens.is_light);
    }

    // Brief tactile SystemUI reload curtain (Android-style visual confirmation)
    let curtain = GtkBox::new(Orientation::Vertical, 8);
    curtain.add_css_class("v2-systemui-curtain");
    curtain.set_halign(Align::Fill);
    curtain.set_valign(Align::Fill);
    curtain.set_hexpand(true);
    curtain.set_vexpand(true);

    let center = GtkBox::new(Orientation::Vertical, 6);
    center.set_halign(Align::Center);
    center.set_valign(Align::Center);
    center.set_vexpand(true);

    let badge = Label::new(Some("SYSTEMUI RELOAD"));
    badge.add_css_class("v2-micro-label");
    badge.set_halign(Align::Center);
    center.append(&badge);

    let msg = Label::new(Some(&format!(
        "{} — {}",
        resolved_lang.display_name(),
        t(
            "SystemUI katmanı yenileniyor...",
            "Reloading SystemUI layer..."
        )
    )));
    msg.add_css_class("v2-row-title");
    msg.set_halign(Align::Center);
    center.append(&msg);

    curtain.append(&center);
    root_overlay.add_overlay(&curtain);

    let win_w = window.downgrade();
    let ov_w = root_overlay.downgrade();
    let curtain_w = curtain.downgrade();
    let tab_c = active_tab;
    crate::settings_v2::components::run_async(
        move || {
            reload_system_ui_surfaces(&cfg);
        },
        move |()| {
            let relaunched = std::env::current_exe()
                .and_then(|exe| {
                    let args = build_settings_relaunch_args(&tab_c);
                    Command::new(exe).args(&args).spawn()
                })
                .is_ok();

            if relaunched {
                glib::timeout_add_local_once(std::time::Duration::from_millis(180), move || {
                    SYSTEMUI_RELOADING.store(false, Ordering::Release);
                    if let Some(w) = win_w.upgrade() {
                        w.close();
                    }
                });
            } else {
                tracing::warn!("SystemUI reload failed to spawn replacement settings window");
                SYSTEMUI_RELOADING.store(false, Ordering::Release);
                if let (Some(ov), Some(curt)) = (ov_w.upgrade(), curtain_w.upgrade()) {
                    ov.remove_overlay(&curt);
                }
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relaunch_args_default_and_preserve_active_tab() {
        assert_eq!(
            build_settings_relaunch_args(""),
            vec!["settings".to_string(), "personalize".to_string()]
        );
        assert_eq!(
            build_settings_relaunch_args("about"),
            vec!["settings".to_string(), "about".to_string()]
        );
        assert_eq!(
            normalize_implemented_pack(BlazeDesignLanguage::SolarGlass),
            BlazeDesignLanguage::SolarGlass
        );
        assert_eq!(
            normalize_implemented_pack(BlazeDesignLanguage::LivingExpressive),
            BlazeDesignLanguage::LivingExpressive
        );
    }

    #[test]
    fn transition_pack_swaps_stock_defaults_and_preserves_custom_accent() {
        // Stock BlazeKinetic -> SolarGlass (Balanced): activates FrostedDark + Solar Cyan
        let kinetic = BlazeAppearanceConfig::default();
        let to_glass = transition_appearance_for_pack(
            &kinetic,
            BlazeDesignLanguage::SolarGlass,
            PerformanceProfile::Balanced,
        );
        assert_eq!(to_glass.design_language, BlazeDesignLanguage::SolarGlass);
        assert_eq!(to_glass.preset, BlazeThemePreset::FrostedDark);
        assert_eq!(to_glass.accent_hex, "#38bdf8");

        // Returning SolarGlass -> BlazeKinetic restores AntigravityObsidian + Blaze Ember
        let back_kinetic = transition_appearance_for_pack(
            &to_glass,
            BlazeDesignLanguage::BlazeKinetic,
            PerformanceProfile::Balanced,
        );
        assert_eq!(back_kinetic.design_language, BlazeDesignLanguage::BlazeKinetic);
        assert_eq!(back_kinetic.preset, BlazeThemePreset::AntigravityObsidian);
        assert_eq!(back_kinetic.accent_hex, "#e02626");

        // Legacy profile must NOT switch matte obsidian to frosted glass
        let legacy_glass = transition_appearance_for_pack(
            &kinetic,
            BlazeDesignLanguage::SolarGlass,
            PerformanceProfile::Legacy,
        );
        assert_eq!(legacy_glass.preset, BlazeThemePreset::AntigravityObsidian);

        // Explicit custom user accent (Emerald) survives pack transitions untouched (even when configured=false)
        let mut custom = BlazeAppearanceConfig::default();
        custom.configured = false;
        custom.accent_hex = "#10b981".to_string();
        let custom_glass = transition_appearance_for_pack(
            &custom,
            BlazeDesignLanguage::SolarGlass,
            PerformanceProfile::Balanced,
        );
        assert_eq!(custom_glass.accent_hex, "#10b981");

        // Light-mode round-trip: PorcelainLight -> SolarGlass (FrostedLight + #0071e3) -> BlazeKinetic (PorcelainLight + #d71921)
        let mut light_kinetic = BlazeAppearanceConfig::default();
        light_kinetic.preset = BlazeThemePreset::PorcelainLight;
        let light_glass = transition_appearance_for_pack(
            &light_kinetic,
            BlazeDesignLanguage::SolarGlass,
            PerformanceProfile::Balanced,
        );
        assert_eq!(light_glass.preset, BlazeThemePreset::FrostedLight);
        assert_eq!(light_glass.accent_hex, "#0071e3");
        let back_light_kinetic = transition_appearance_for_pack(
            &light_glass,
            BlazeDesignLanguage::BlazeKinetic,
            PerformanceProfile::Balanced,
        );
        assert_eq!(back_light_kinetic.preset, BlazeThemePreset::PorcelainLight);
        assert_eq!(back_light_kinetic.accent_hex, "#d71921");

        // All opaque dark presets (WarmCarbon, MidnightSlate) also promote symmetrically to FrostedDark
        let mut warm = BlazeAppearanceConfig::default();
        warm.preset = BlazeThemePreset::WarmCarbon;
        assert_eq!(
            transition_appearance_for_pack(
                &warm,
                BlazeDesignLanguage::SolarGlass,
                PerformanceProfile::Balanced
            )
            .preset,
            BlazeThemePreset::FrostedDark
        );

        // Full 3-way pack transition: BlazeKinetic -> LivingExpressive (#d0bcff) -> SolarGlass (#38bdf8) -> BlazeKinetic (#e02626)
        let to_exp = transition_appearance_for_pack(
            &kinetic,
            BlazeDesignLanguage::LivingExpressive,
            PerformanceProfile::Balanced,
        );
        assert_eq!(to_exp.design_language, BlazeDesignLanguage::LivingExpressive);
        assert_eq!(to_exp.accent_hex, "#d0bcff");
        let exp_to_glass = transition_appearance_for_pack(
            &to_exp,
            BlazeDesignLanguage::SolarGlass,
            PerformanceProfile::Balanced,
        );
        assert_eq!(exp_to_glass.design_language, BlazeDesignLanguage::SolarGlass);
        assert_eq!(exp_to_glass.accent_hex, "#38bdf8");
        assert_eq!(exp_to_glass.preset, BlazeThemePreset::FrostedDark);
        let glass_to_exp = transition_appearance_for_pack(
            &exp_to_glass,
            BlazeDesignLanguage::LivingExpressive,
            PerformanceProfile::Balanced,
        );
        assert_eq!(glass_to_exp.accent_hex, "#d0bcff");
        let exp_to_kinetic = transition_appearance_for_pack(
            &glass_to_exp,
            BlazeDesignLanguage::BlazeKinetic,
            PerformanceProfile::Balanced,
        );
        assert_eq!(exp_to_kinetic.accent_hex, "#e02626");
        assert_eq!(exp_to_kinetic.preset, BlazeThemePreset::AntigravityObsidian);

        // Light-mode LivingExpressive uses AAA #6750a4 and preserves custom Emerald across all 3 packs
        let light_exp = transition_appearance_for_pack(
            &light_kinetic,
            BlazeDesignLanguage::LivingExpressive,
            PerformanceProfile::Balanced,
        );
        assert_eq!(light_exp.accent_hex, "#6750a4");
        let custom_exp = transition_appearance_for_pack(
            &custom,
            BlazeDesignLanguage::LivingExpressive,
            PerformanceProfile::Balanced,
        );
        assert_eq!(custom_exp.accent_hex, "#10b981");
    }
}
