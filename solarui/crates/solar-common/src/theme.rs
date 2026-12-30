use material_colors::color::Argb;
use material_colors::hct::Hct;
use material_colors::scheme::variant::{SchemeExpressive, SchemeTonalSpot, SchemeVibrant};
use material_colors::theme::ThemeBuilder;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct M3Theme {
    pub primary: String,
    pub on_primary: String,
    pub primary_container: String,
    pub on_primary_container: String,

    pub secondary: String,
    pub on_secondary: String,
    pub secondary_container: String,
    pub on_secondary_container: String,

    pub tertiary: String,
    pub on_tertiary: String,
    pub tertiary_container: String,
    pub on_tertiary_container: String,

    pub surface: String,
    pub on_surface: String,
    pub surface_variant: String,
    pub on_surface_variant: String,
    pub surface_container_lowest: String,
    pub surface_container_low: String,
    pub surface_container: String,
    pub surface_container_high: String,
    pub surface_container_highest: String,

    pub outline: String,
    pub outline_variant: String,

    pub error: String,
    pub on_error: String,

    // Motion Easing Curves
    pub easing_emphasized: String,
    pub easing_emphasized_decelerate: String,
    pub easing_emphasized_accelerate: String,
    pub easing_standard: String,

    // Motion Durations (ms)
    pub duration_short: u32,
    pub duration_medium: u32,
    pub duration_long: u32,

    // Dimensions / Radius
    pub corner_small: u32,
    pub corner_medium: u32,
    pub corner_large: u32,
    pub corner_full: u32,
}

impl Default for M3Theme {
    fn default() -> Self {
        // BlazeOS Solar Dark (Deep obsidian with Blaze electric cyan/blue accents)
        Self::from_seed_color(0xFF80D4FF)
    }
}

impl M3Theme {
    pub fn from_seed_color(seed_argb_u32: u32) -> Self {
        let theme = ThemeBuilder::with_source(Argb::from_u32(seed_argb_u32)).build();
        let d = theme.schemes.dark;

        Self {
            primary: argb_to_hex(d.primary),
            on_primary: argb_to_hex(d.on_primary),
            primary_container: argb_to_hex(d.primary_container),
            on_primary_container: argb_to_hex(d.on_primary_container),

            secondary: argb_to_hex(d.secondary),
            on_secondary: argb_to_hex(d.on_secondary),
            secondary_container: argb_to_hex(d.secondary_container),
            on_secondary_container: argb_to_hex(d.on_secondary_container),

            tertiary: argb_to_hex(d.tertiary),
            on_tertiary: argb_to_hex(d.on_tertiary),
            tertiary_container: argb_to_hex(d.tertiary_container),
            on_tertiary_container: argb_to_hex(d.on_tertiary_container),

            surface: argb_to_hex(d.surface),
            on_surface: argb_to_hex(d.on_surface),
            surface_variant: argb_to_hex(d.surface_variant),
            on_surface_variant: argb_to_hex(d.on_surface_variant),
            surface_container_lowest: "#0b0e10".to_string(),
            surface_container_low: "#15181a".to_string(),
            surface_container: "#1b1e20".to_string(),
            surface_container_high: "#25282b".to_string(),
            surface_container_highest: "#303437".to_string(),

            outline: argb_to_hex(d.outline),
            outline_variant: argb_to_hex(d.outline_variant),

            error: argb_to_hex(d.error),
            on_error: argb_to_hex(d.on_error),

            // Google Material 3 Standard Motion
            easing_emphasized: "cubic-bezier(0.2, 0.0, 0.0, 1.0)".to_string(),
            easing_emphasized_decelerate: "cubic-bezier(0.05, 0.7, 0.1, 1.0)".to_string(),
            easing_emphasized_accelerate: "cubic-bezier(0.3, 0.0, 0.8, 0.15)".to_string(),
            easing_standard: "cubic-bezier(0.4, 0.0, 0.2, 1.0)".to_string(),

            duration_short: 150,
            duration_medium: 300,
            duration_long: 500,

            corner_small: 8,
            corner_medium: 16,
            corner_large: 24,
            corner_full: 9999,
        }
    }

    pub fn to_gtk_css(&self) -> String {
        format!(
            r#"
            /* Google Material 3 Design Tokens (BlazeOS Edition) */
            @define-color md_sys_color_primary {};
            @define-color md_sys_color_on_primary {};
            @define-color md_sys_color_primary_container {};
            @define-color md_sys_color_on_primary_container {};

            @define-color md_sys_color_secondary {};
            @define-color md_sys_color_on_secondary {};
            @define-color md_sys_color_secondary_container {};
            @define-color md_sys_color_on_secondary_container {};

            @define-color md_sys_color_tertiary {};
            @define-color md_sys_color_on_tertiary {};

            @define-color md_sys_color_surface {};
            @define-color md_sys_color_on_surface {};
            @define-color md_sys_color_surface_variant {};
            @define-color md_sys_color_on_surface_variant {};

            @define-color md_sys_color_surface_container_lowest {};
            @define-color md_sys_color_surface_container_low {};
            @define-color md_sys_color_surface_container {};
            @define-color md_sys_color_surface_container_high {};
            @define-color md_sys_color_surface_container_highest {};

            @define-color md_sys_color_outline {};
            @define-color md_sys_color_outline_variant {};
            @define-color md_sys_color_error {};

            * {{
                font-family: 'Google Sans', 'Roboto Flex', 'Inter', sans-serif;
            }}

            .solar-bar {{
                background-color: alpha(@md_sys_color_surface_container_low, 0.90);
                border-radius: {}px;
                border: 1px solid alpha(@md_sys_color_outline_variant, 0.35);
                box-shadow: 0 4px 12px rgba(0, 0, 0, 0.35);
                padding: 4px 12px;
            }}

            .solar-pill {{
                background-color: @md_sys_color_surface_container_high;
                color: @md_sys_color_on_surface;
                border-radius: {}px;
                padding: 6px 14px;
                margin: 2px 4px;
                transition: all {}ms {};
            }}

            .solar-pill:hover {{
                background-color: @md_sys_color_primary_container;
                color: @md_sys_color_on_primary_container;
            }}

            .solar-pill-active {{
                background-color: @md_sys_color_primary;
                color: @md_sys_color_on_primary;
                font-weight: 600;
            }}

            .solar-quick-settings {{
                background-color: alpha(@md_sys_color_surface_container, 0.96);
                border-radius: {}px;
                border: 1px solid alpha(@md_sys_color_outline_variant, 0.4);
                padding: 20px;
                box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5);
            }}
            "#,
            self.primary,
            self.on_primary,
            self.primary_container,
            self.on_primary_container,
            self.secondary,
            self.on_secondary,
            self.secondary_container,
            self.on_secondary_container,
            self.tertiary,
            self.on_tertiary,
            self.surface,
            self.on_surface,
            self.surface_variant,
            self.on_surface_variant,
            self.surface_container_lowest,
            self.surface_container_low,
            self.surface_container,
            self.surface_container_high,
            self.surface_container_highest,
            self.outline,
            self.outline_variant,
            self.error,
            self.corner_full,
            self.corner_full,
            self.duration_short,
            self.easing_emphasized,
            self.corner_large
        )
    }
}

fn argb_to_hex(argb: Argb) -> String {
    format!("#{:02x}{:02x}{:02x}", argb.red, argb.green, argb.blue)
}

// ==============================================================================
// BlazeOS Unified System-Wide Appearance & Craft Token Engine
// - Implements Unslop (CC-BY-4.0), Better-UI concentric geometry & shadow rings,
//   and Designer-Skills neutral/semantic ramps across all first-party apps:
//   Blaze AI Motion, Solar Omnibar, SolarUI Settings, Akrep, Welcome, Snap,
//   Installer, and BERP Recovery GUI.
// - Supports 8 curated themes: 4 Dark, 2 Light, 2 Real Niri GPU Frosted Glass.
// ==============================================================================

use crate::config::{StudioDensityMode, StudioRadiusScale, StudioThemeConfig, StudioThemePreset};

/// First-class modular BlazeOS Design Language Pack selector.
/// Switching packs triggers a non-destructive Android-style SystemUI reload
/// (re-initializing icons, geometry, telemetry widgets, Niri blur/corners, and first-party apps).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BlazeDesignLanguage {
    /// Part 1 (Stock Default): OriginOS/ColorOS borderless card ergonomics fused with
    /// Nothing OS 3.5 monochrome 90/8/2 hardware telemetry, Blaze Ember focal dots,
    /// and pure circular 5x7 LED dot-matrix brand wordmarks.
    #[default]
    #[serde(alias = "kinetic", alias = "blaze_kinetic")]
    BlazeKinetic,
    /// Part 2: Oppo Living Flow + Apple Liquid Glass specular surfaces + OriginOS calm.
    #[serde(alias = "glass", alias = "solar_glass")]
    SolarGlass,
    /// Part 3: Google Material 3 Expressive wallpaper-tinted dynamics + OriginOS breathing space.
    #[serde(alias = "expressive", alias = "living_expressive")]
    LivingExpressive,
}

impl BlazeDesignLanguage {
    pub const ALL: [BlazeDesignLanguage; 3] = [
        BlazeDesignLanguage::BlazeKinetic,
        BlazeDesignLanguage::SolarGlass,
        BlazeDesignLanguage::LivingExpressive,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::BlazeKinetic => "blaze-kinetic",
            Self::SolarGlass => "solar-glass",
            Self::LivingExpressive => "living-expressive",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::BlazeKinetic => "Blaze Kinetic",
            Self::SolarGlass => "Solar Glass",
            Self::LivingExpressive => "Living Expressive",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::BlazeKinetic => crate::t(
                "Mat monokrom omurga, 5x7 nokta-matris ve Blaze Kor vurgusu",
                "Matte monochrome spine, 5x7 dot-matrix & Blaze Ember",
            ),
            Self::SolarGlass => crate::t(
                "Living Flow + Liquid Glass optik cam kenarları",
                "Living Flow + Liquid Glass optical specular edges",
            ),
            Self::LivingExpressive => crate::t(
                "Material 3 Expressive dinamik renk + OriginOS boşluk",
                "Material 3 Expressive dynamic color + OriginOS space",
            ),
        }
    }

    pub fn is_implemented(self) -> bool {
        matches!(
            self,
            Self::BlazeKinetic | Self::SolarGlass | Self::LivingExpressive
        )
    }

    pub fn part_badge(self) -> &'static str {
        match self {
            Self::BlazeKinetic => crate::t("STOK", "STOCK"),
            Self::SolarGlass => "PART 2",
            Self::LivingExpressive => "PART 3",
        }
    }

    /// Signature default focal accent hex for each design language pack.
    /// Both Dark and Light defaults are verified for WCAG AA contrast (>= 4.5:1)
    /// against their computed `accent_fg_for_hex` foreground ink.
    pub fn default_accent_hex(self, is_light: bool) -> &'static str {
        match (self, is_light) {
            (Self::BlazeKinetic, false) => "#e02626",
            (Self::BlazeKinetic, true) => "#d71921",
            (Self::SolarGlass, false) => "#38bdf8",
            (Self::SolarGlass, true) => "#0071e3",
            (Self::LivingExpressive, false) => "#d0bcff",
            (Self::LivingExpressive, true) => "#6750a4",
        }
    }
}

/// Google Material 3 Expressive HCT dynamic color harmony selector for
/// `BlazeDesignLanguage::LivingExpressive` (powered by `material_colors`):
/// - `TonalSpot` (default): Google's official Android 16 QPR1 velvety tonal harmony
///   (plush `primaryContainer` surfaces without neon gamut clipping).
/// - `Vibrant`: heightened chroma on `primary` with vivid rotated secondary & tertiary containers.
/// - `Expressive`: Google's bold `+240 deg` artistic multi-hue expressive triad.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BlazeExpressiveScheme {
    #[default]
    #[serde(
        alias = "tonal",
        alias = "dengeli",
        alias = "yumusak",
        alias = "soft",
        alias = "pastel",
        alias = "tonal_spot"
    )]
    TonalSpot,
    #[serde(alias = "canli", alias = "vivid")]
    Vibrant,
    #[serde(alias = "artistik", alias = "playful", alias = "ifade")]
    Expressive,
}

impl BlazeExpressiveScheme {
    pub const ALL: [BlazeExpressiveScheme; 3] = [
        BlazeExpressiveScheme::TonalSpot,
        BlazeExpressiveScheme::Vibrant,
        BlazeExpressiveScheme::Expressive,
    ];

    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Vibrant,
            2 => Self::Expressive,
            _ => Self::TonalSpot,
        }
    }

    pub fn to_index(self) -> usize {
        match self {
            Self::TonalSpot => 0,
            Self::Vibrant => 1,
            Self::Expressive => 2,
        }
    }
}

/// Full Google HCT Material 3 Expressive tonal color palette resolved dynamically
/// from any seed hex, polarity (`is_light`), and `BlazeExpressiveScheme` variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedExpressivePalette {
    pub is_light: bool,
    pub primary: String,
    pub on_primary: String,
    pub primary_container: String,
    pub on_primary_container: String,
    pub secondary: String,
    pub on_secondary: String,
    pub secondary_container: String,
    pub on_secondary_container: String,
    pub tertiary: String,
    pub on_tertiary: String,
    pub tertiary_container: String,
    pub on_tertiary_container: String,
    pub surface: String,
    pub surface_container_lowest: String,
    pub surface_container_low: String,
    pub surface_container: String,
    pub surface_container_high: String,
    pub surface_container_highest: String,
    pub on_surface: String,
    pub on_surface_variant: String,
    pub outline: String,
    pub outline_variant: String,
    pub primary_rgb: (u8, u8, u8),
    pub secondary_rgb: (u8, u8, u8),
    pub tertiary_rgb: (u8, u8, u8),
    pub surface_rgb: (u8, u8, u8),
    pub surface_low_rgb: (u8, u8, u8),
    pub primary_container_rgb: (u8, u8, u8),
    pub on_primary_container_rgb: (u8, u8, u8),
    pub secondary_container_rgb: (u8, u8, u8),
    pub on_secondary_container_rgb: (u8, u8, u8),
    pub tertiary_container_rgb: (u8, u8, u8),
    pub on_tertiary_container_rgb: (u8, u8, u8),
}

/// Resolves a complete WCAG-verified Google HCT Material 3 Expressive dynamic tonal
/// scheme directly from `seed_hex`, `is_light`, and `BlazeExpressiveScheme`.
pub fn resolve_expressive_palette(
    seed_hex: &str,
    is_light: bool,
    variant: BlazeExpressiveScheme,
) -> ResolvedExpressivePalette {
    // Normalize dark pastel stock lavender `#d0bcff` back to vibrant seed `#6750a4`
    // so HCT chroma stays lush across Light/Dark polarity switches.
    let effective_seed = if seed_hex.eq_ignore_ascii_case("#d0bcff") {
        "#6750a4"
    } else {
        seed_hex
    };
    let (sr, sg, sb) = hex_to_rgb(effective_seed);
    let hct = Hct::new(Argb::new(255, sr, sg, sb));
    let is_dark = !is_light;
    let ds = match variant {
        BlazeExpressiveScheme::Vibrant => SchemeVibrant::new(hct, is_dark, None).scheme,
        BlazeExpressiveScheme::TonalSpot => SchemeTonalSpot::new(hct, is_dark, None).scheme,
        BlazeExpressiveScheme::Expressive => SchemeExpressive::new(hct, is_dark, None).scheme,
    };

    let rgb = |a: Argb| (a.red, a.green, a.blue);
    let p = ds.primary();
    let s = ds.secondary();
    let t = ds.tertiary();
    let sf = ds.surface();
    let sfl = ds.surface_container_low();
    let pc = ds.primary_container();
    let opc = ds.on_primary_container();
    let sc = ds.secondary_container();
    let osc = ds.on_secondary_container();
    let tc = ds.tertiary_container();
    let otc = ds.on_tertiary_container();

    ResolvedExpressivePalette {
        is_light,
        primary: argb_to_hex(p),
        on_primary: argb_to_hex(ds.on_primary()),
        primary_container: argb_to_hex(pc),
        on_primary_container: argb_to_hex(opc),
        secondary: argb_to_hex(s),
        on_secondary: argb_to_hex(ds.on_secondary()),
        secondary_container: argb_to_hex(sc),
        on_secondary_container: argb_to_hex(osc),
        tertiary: argb_to_hex(t),
        on_tertiary: argb_to_hex(ds.on_tertiary()),
        tertiary_container: argb_to_hex(tc),
        on_tertiary_container: argb_to_hex(otc),
        surface: argb_to_hex(sf),
        surface_container_lowest: argb_to_hex(ds.surface_container_lowest()),
        surface_container_low: argb_to_hex(sfl),
        surface_container: argb_to_hex(ds.surface_container()),
        surface_container_high: argb_to_hex(ds.surface_container_high()),
        surface_container_highest: argb_to_hex(ds.surface_container_highest()),
        on_surface: argb_to_hex(ds.on_surface()),
        on_surface_variant: argb_to_hex(ds.on_surface_variant()),
        outline: argb_to_hex(ds.outline()),
        outline_variant: argb_to_hex(ds.outline_variant()),
        primary_rgb: rgb(p),
        secondary_rgb: rgb(s),
        tertiary_rgb: rgb(t),
        surface_rgb: rgb(sf),
        surface_low_rgb: rgb(sfl),
        primary_container_rgb: rgb(pc),
        on_primary_container_rgb: rgb(opc),
        secondary_container_rgb: rgb(sc),
        on_secondary_container_rgb: rgb(osc),
        tertiary_container_rgb: rgb(tc),
        on_tertiary_container_rgb: rgb(otc),
    }
}

/// Apple Liquid Glass material density selector for `BlazeDesignLanguage::SolarGlass`
/// (matching macOS Tahoe 26 / iOS 26.1 System Settings > Appearance):
/// - `Regular` (default): balanced translucent refractive glass + crisp specular rims
/// - `Clear`: higher translucency and heightened optical specular edge highlights
/// - `Frosted`: calmer high-contrast tinted glass for maximum legibility
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BlazeGlassMaterial {
    #[default]
    #[serde(alias = "normal", alias = "balanced")]
    Regular,
    #[serde(alias = "berrak", alias = "transparent")]
    Clear,
    #[serde(alias = "mat", alias = "tinted", alias = "opaque")]
    Frosted,
}

impl BlazeGlassMaterial {
    pub const ALL: [BlazeGlassMaterial; 3] = [
        BlazeGlassMaterial::Regular,
        BlazeGlassMaterial::Clear,
        BlazeGlassMaterial::Frosted,
    ];

    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Clear,
            2 => Self::Frosted,
            _ => Self::Regular,
        }
    }

    pub fn to_index(self) -> usize {
        match self {
            Self::Regular => 0,
            Self::Clear => 1,
            Self::Frosted => 2,
        }
    }
}

/// Nothing OS 5.0 three-voice page header typography selector for `BlazeKinetic`.
/// - `EditorialSerif` (default): light architectural Serif (`Noto Serif`, 31px, 400)
/// - `DotMatrix`: pure-Rust Cairo `5x7` circular LED dot-matrix headers
/// - `CleanSans`: calm Swiss grotesk sans-serif
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BlazeTitleStyle {
    #[default]
    #[serde(alias = "serif", alias = "editorial_serif")]
    EditorialSerif,
    #[serde(alias = "dot", alias = "dot_matrix", alias = "ndot")]
    DotMatrix,
    #[serde(alias = "sans", alias = "clean_sans")]
    CleanSans,
}

impl BlazeTitleStyle {
    pub const ALL: [BlazeTitleStyle; 3] = [
        BlazeTitleStyle::EditorialSerif,
        BlazeTitleStyle::DotMatrix,
        BlazeTitleStyle::CleanSans,
    ];

    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::DotMatrix,
            2 => Self::CleanSans,
            _ => Self::EditorialSerif,
        }
    }

    pub fn to_index(self) -> usize {
        match self {
            Self::EditorialSerif => 0,
            Self::DotMatrix => 1,
            Self::CleanSans => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlazeThemeCategory {
    Dark,
    Light,
    FrostedGlass,
}

impl BlazeThemeCategory {
    pub fn label(&self) -> &'static str {
        match self {
            BlazeThemeCategory::Dark => crate::t("Koyu Temalar", "Dark Themes"),
            BlazeThemeCategory::Light => crate::t("Açık Temalar", "Light Themes"),
            BlazeThemeCategory::FrostedGlass => crate::t("Buzlu Cam Temalar", "Frosted Glass"),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BlazeThemePreset {
    #[default]
    #[serde(alias = "obsidian", alias = "antigravity-obsidian")]
    AntigravityObsidian,
    #[serde(alias = "warm-carbon")]
    WarmCarbon,
    #[serde(alias = "midnight-slate")]
    MidnightSlate,
    #[serde(alias = "pure-oled")]
    PureOled,
    #[serde(alias = "porcelain-light")]
    PorcelainLight,
    #[serde(alias = "warm-paper-light")]
    WarmPaperLight,
    #[serde(
        alias = "glass_code_graphite",
        alias = "glasscode_graphite",
        alias = "frosted-dark"
    )]
    FrostedDark,
    #[serde(alias = "frosted-light")]
    FrostedLight,
}

impl BlazeThemePreset {
    pub const ALL: [BlazeThemePreset; 8] = [
        BlazeThemePreset::AntigravityObsidian,
        BlazeThemePreset::WarmCarbon,
        BlazeThemePreset::MidnightSlate,
        BlazeThemePreset::PureOled,
        BlazeThemePreset::PorcelainLight,
        BlazeThemePreset::WarmPaperLight,
        BlazeThemePreset::FrostedDark,
        BlazeThemePreset::FrostedLight,
    ];

    pub const DARK: [BlazeThemePreset; 4] = [
        BlazeThemePreset::AntigravityObsidian,
        BlazeThemePreset::WarmCarbon,
        BlazeThemePreset::MidnightSlate,
        BlazeThemePreset::PureOled,
    ];

    pub const LIGHT: [BlazeThemePreset; 2] = [
        BlazeThemePreset::PorcelainLight,
        BlazeThemePreset::WarmPaperLight,
    ];

    pub const GLASS: [BlazeThemePreset; 2] = [
        BlazeThemePreset::FrostedDark,
        BlazeThemePreset::FrostedLight,
    ];

    pub fn id(&self) -> &'static str {
        match self {
            BlazeThemePreset::AntigravityObsidian => "antigravity-obsidian",
            BlazeThemePreset::WarmCarbon => "warm-carbon",
            BlazeThemePreset::MidnightSlate => "midnight-slate",
            BlazeThemePreset::PureOled => "pure-oled",
            BlazeThemePreset::PorcelainLight => "porcelain-light",
            BlazeThemePreset::WarmPaperLight => "warm-paper-light",
            BlazeThemePreset::FrostedDark => "frosted-dark",
            BlazeThemePreset::FrostedLight => "frosted-light",
        }
    }

    pub fn category(&self) -> BlazeThemeCategory {
        match self {
            BlazeThemePreset::AntigravityObsidian
            | BlazeThemePreset::WarmCarbon
            | BlazeThemePreset::MidnightSlate
            | BlazeThemePreset::PureOled => BlazeThemeCategory::Dark,
            BlazeThemePreset::PorcelainLight | BlazeThemePreset::WarmPaperLight => {
                BlazeThemeCategory::Light
            }
            BlazeThemePreset::FrostedDark | BlazeThemePreset::FrostedLight => {
                BlazeThemeCategory::FrostedGlass
            }
        }
    }

    pub fn is_light(&self) -> bool {
        matches!(
            self,
            BlazeThemePreset::PorcelainLight
                | BlazeThemePreset::WarmPaperLight
                | BlazeThemePreset::FrostedLight
        )
    }

    pub fn is_glass(&self) -> bool {
        matches!(
            self,
            BlazeThemePreset::FrostedDark | BlazeThemePreset::FrostedLight
        )
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            BlazeThemePreset::AntigravityObsidian => {
                crate::t("Obsidian Grafit", "Obsidian Graphite")
            }
            BlazeThemePreset::WarmCarbon => crate::t("Sıcak Karbon", "Warm Carbon"),
            BlazeThemePreset::MidnightSlate => crate::t("Gece Arduvazı", "Midnight Slate"),
            BlazeThemePreset::PureOled => crate::t("Saf OLED", "Pure OLED"),
            BlazeThemePreset::PorcelainLight => crate::t("Porselen Açık", "Porcelain Light"),
            BlazeThemePreset::WarmPaperLight => {
                crate::t("Sıcak Kâğıt Açık", "Warm Paper Light")
            }
            BlazeThemePreset::FrostedDark => crate::t("Koyu Buzlu Cam", "Frosted Glass Dark"),
            BlazeThemePreset::FrostedLight => {
                crate::t("Açık Buzlu Cam", "Frosted Glass Light")
            }
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            BlazeThemePreset::AntigravityObsidian => crate::t(
                "Saf koyu tuval ve nötr grafit yüzey dengesi",
                "Pure dark canvas balanced with neutral graphite surfaces",
            ),
            BlazeThemePreset::WarmCarbon => crate::t(
                "Göz yorgunluğunu azaltan sıcak antrasit ve kömür dokusu",
                "Warm anthracite and charcoal surfaces to ease eye strain",
            ),
            BlazeThemePreset::MidnightSlate => crate::t(
                "Soğuk arduvaz alt tonlu yüksek okunabilirlikli gece paleti",
                "High-readability night palette with cool slate undertones",
            ),
            BlazeThemePreset::PureOled => crate::t(
                "OLED ekranlar için sıfır ışık sızıntılı derin siyah yüzey",
                "True-black surfaces crafted for zero glow on OLED displays",
            ),
            BlazeThemePreset::PorcelainLight => crate::t(
                "Yüksek kontrastlı, katmanlı gölgeli berrak açık tema",
                "Crisp high-contrast light mode with layered neutral shadows",
            ),
            BlazeThemePreset::WarmPaperLight => crate::t(
                "Yumuşak kâğıt tonunda göz dostu sıcak gündüz teması",
                "Warm archival paper light mode designed for long reading",
            ),
            BlazeThemePreset::FrostedDark => crate::t(
                "Gerçek Niri GPU bulanıklığı ve yarı saydam koyu buzlu cam",
                "Real Niri GPU blur with translucent dark frosted glass",
            ),
            BlazeThemePreset::FrostedLight => crate::t(
                "Gerçek Niri GPU bulanıklığı ve aydınlık yarı saydam buzlu cam",
                "Real Niri GPU blur with luminous light frosted glass",
            ),
        }
    }

    pub fn from_studio_preset(p: StudioThemePreset) -> Self {
        match p {
            StudioThemePreset::AntigravityObsidian => BlazeThemePreset::AntigravityObsidian,
            StudioThemePreset::GlassCodeGraphite => BlazeThemePreset::FrostedDark,
            StudioThemePreset::MidnightSlate => BlazeThemePreset::MidnightSlate,
            StudioThemePreset::PureOled => BlazeThemePreset::PureOled,
            StudioThemePreset::WarmCarbon => BlazeThemePreset::WarmCarbon,
        }
    }

    pub fn to_studio_preset(&self) -> StudioThemePreset {
        match self {
            BlazeThemePreset::AntigravityObsidian | BlazeThemePreset::PorcelainLight => {
                StudioThemePreset::AntigravityObsidian
            }
            BlazeThemePreset::WarmCarbon | BlazeThemePreset::WarmPaperLight => {
                StudioThemePreset::WarmCarbon
            }
            BlazeThemePreset::MidnightSlate => StudioThemePreset::MidnightSlate,
            BlazeThemePreset::PureOled => StudioThemePreset::PureOled,
            BlazeThemePreset::FrostedDark | BlazeThemePreset::FrostedLight => {
                StudioThemePreset::GlassCodeGraphite
            }
        }
    }

    /// Returns `(shell_hex, canvas_hex, surface_hex)` for compact miniature swatch previews.
    pub fn preview_swatches(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            BlazeThemePreset::AntigravityObsidian => ("#0f0f11", "#141416", "#1d1d21"),
            BlazeThemePreset::WarmCarbon => ("#12110f", "#171513", "#221f1c"),
            BlazeThemePreset::MidnightSlate => ("#0a0e14", "#0f141d", "#182130"),
            BlazeThemePreset::PureOled => ("#000000", "#050507", "#101014"),
            BlazeThemePreset::PorcelainLight => ("#f1f2f5", "#fafafa", "#ffffff"),
            BlazeThemePreset::WarmPaperLight => ("#efeae0", "#f7f4ee", "#fdfbf7"),
            BlazeThemePreset::FrostedDark => ("#141821", "#1c2230", "#273042"),
            BlazeThemePreset::FrostedLight => ("#e4eaf4", "#f2f5fa", "#ffffff"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BlazeAccentSwatch {
    pub id: &'static str,
    pub name_tr: &'static str,
    pub name_en: &'static str,
    pub hex: &'static str,
}

impl BlazeAccentSwatch {
    pub fn display_name(&self) -> &'static str {
        crate::t(self.name_tr, self.name_en)
    }
}

pub const BLAZE_ACCENT_SWATCHES: &[BlazeAccentSwatch] = &[
    BlazeAccentSwatch {
        id: "blaze-crimson",
        name_tr: "Blaze Kor",
        name_en: "Blaze Crimson",
        hex: "#e02626",
    },
    BlazeAccentSwatch {
        id: "ice-blue",
        name_tr: "Buz Mavi",
        name_en: "Ice Blue",
        hex: "#38bdf8",
    },
    BlazeAccentSwatch {
        id: "blaze-ember",
        name_tr: "Blaze Mercan",
        name_en: "Blaze Ember",
        hex: "#e0573c",
    },
    BlazeAccentSwatch {
        id: "emerald-pulse",
        name_tr: "Zümrüt",
        name_en: "Emerald",
        hex: "#10b981",
    },
    BlazeAccentSwatch {
        id: "amber-forge",
        name_tr: "Kehribar",
        name_en: "Amber",
        hex: "#f59e0b",
    },
    BlazeAccentSwatch {
        id: "cobalt-iris",
        name_tr: "Kobalt",
        name_en: "Cobalt",
        hex: "#2563eb",
    },
    BlazeAccentSwatch {
        id: "expressive-iris",
        name_tr: "İris Lavanta",
        name_en: "Iris Lavender",
        hex: "#6750a4",
    },
    BlazeAccentSwatch {
        id: "monochrome",
        name_tr: "Monokrom",
        name_en: "Monochrome",
        hex: "#e4e4e7",
    },
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BlazeAppearanceConfig {
    /// Active modular BlazeOS Design Language Pack (stock default: `BlazeKinetic`).
    #[serde(default)]
    pub design_language: BlazeDesignLanguage,
    /// Apple Liquid Glass material density (`Regular`, `Clear`, or `Frosted`) used when
    /// `design_language == BlazeDesignLanguage::SolarGlass`.
    #[serde(default)]
    pub glass_material: BlazeGlassMaterial,
    /// Google Material 3 Expressive HCT dynamic color harmony variant (`Vibrant`,
    /// `TonalSpot`, or `Expressive`) used when `design_language == BlazeDesignLanguage::LivingExpressive`.
    #[serde(default)]
    pub expressive_scheme: BlazeExpressiveScheme,
    /// Optional Nothing OS 5.0 three-voice page header style (`EditorialSerif` default,
    /// `DotMatrix`, or `CleanSans`). `None` falls back to `dot_matrix_titles` for
    /// backwards compatibility with pre-5.0 configs, otherwise `EditorialSerif`.
    #[serde(default)]
    pub title_style: Option<BlazeTitleStyle>,
    /// Legacy boolean flag for 5x7 circular dot-matrix page titles in Settings
    /// (brand wordmarks like `BLAZE SOLAREVOLUTION` always render in dot-matrix under BlazeKinetic).
    #[serde(default)]
    pub dot_matrix_titles: bool,
    #[serde(default)]
    pub preset: BlazeThemePreset,
    #[serde(default = "default_blaze_accent_hex")]
    pub accent_hex: String,
    #[serde(default)]
    pub radius_scale: StudioRadiusScale,
    #[serde(default = "default_blaze_border_contrast")]
    pub border_contrast: u8,
    #[serde(default)]
    pub density: StudioDensityMode,
    #[serde(default = "default_blaze_true")]
    pub glass_blur_enabled: bool,
    #[serde(default = "default_glass_blur_passes")]
    pub glass_blur_passes: u8,
    #[serde(default = "default_glass_opacity_pct")]
    pub glass_opacity_pct: u8,
    /// Marks whether `[appearance]` was explicitly written by the user so legacy
    /// `[omnibar.studio_theme]` configs can migrate automatically on first load.
    #[serde(default)]
    pub configured: bool,
    /// When true (default), BlazeOS synthesizes managed GTK4/Libadwaita & GTK3 CSS
    /// and Flatpak config overrides so stock system & Flatpak apps match SolarUI.
    #[serde(default = "default_blaze_true")]
    pub sync_system_gtk: bool,
    /// Empty or `"auto"` selects `Colloid-Grey-Dark` / `Colloid-Grey` automatically
    /// (falling back to `Colloid-*` -> `Papirus-*` -> `Adwaita`). Any non-empty
    /// installed icon theme name is respected verbatim.
    #[serde(default)]
    pub icon_theme_override: String,
    #[serde(default)]
    pub cursor_theme: String,
    #[serde(default = "default_cursor_size")]
    pub cursor_size: u16,
    #[serde(default = "default_ii_icon_shape")]
    pub ii_icon_shape: String,
    #[serde(default)]
    pub ii_icon_use_accent: bool,
    #[serde(default = "default_blaze_true")]
    pub theme_lock_external_shells: bool,
    #[serde(default = "default_animation_speed")]
    pub animation_speed: f32,
}

fn default_blaze_accent_hex() -> String {
    "#38bdf8".to_string()
}

fn default_blaze_border_contrast() -> u8 {
    48
}

fn default_blaze_true() -> bool {
    true
}

fn default_glass_blur_passes() -> u8 {
    3
}

fn default_glass_opacity_pct() -> u8 {
    74
}

fn default_cursor_size() -> u16 {
    32
}

fn default_ii_icon_shape() -> String {
    "squircle".to_string()
}

fn default_animation_speed() -> f32 {
    1.0
}

impl Default for BlazeAppearanceConfig {
    fn default() -> Self {
        Self {
            design_language: BlazeDesignLanguage::default(),
            glass_material: BlazeGlassMaterial::default(),
            expressive_scheme: BlazeExpressiveScheme::default(),
            title_style: None,
            dot_matrix_titles: false,
            preset: BlazeThemePreset::AntigravityObsidian,
            accent_hex: default_blaze_accent_hex(),
            radius_scale: StudioRadiusScale::Balanced,
            border_contrast: default_blaze_border_contrast(),
            density: StudioDensityMode::Comfortable,
            glass_blur_enabled: true,
            glass_blur_passes: default_glass_blur_passes(),
            glass_opacity_pct: default_glass_opacity_pct(),
            configured: false,
            sync_system_gtk: true,
            icon_theme_override: String::new(),
            cursor_theme: String::new(),
            cursor_size: default_cursor_size(),
            ii_icon_shape: default_ii_icon_shape(),
            ii_icon_use_accent: false,
            theme_lock_external_shells: true,
            animation_speed: default_animation_speed(),
        }
    }
}

impl BlazeAppearanceConfig {
    pub fn from_legacy_studio(st: &StudioThemeConfig) -> Self {
        Self {
            design_language: BlazeDesignLanguage::default(),
            glass_material: BlazeGlassMaterial::default(),
            expressive_scheme: BlazeExpressiveScheme::default(),
            title_style: None,
            dot_matrix_titles: false,
            preset: BlazeThemePreset::from_studio_preset(st.preset),
            accent_hex: normalize_hex_color(&st.accent_hex),
            radius_scale: st.radius_scale,
            border_contrast: st.border_contrast.clamp(20, 100),
            density: st.density,
            glass_blur_enabled: true,
            glass_blur_passes: default_glass_blur_passes(),
            glass_opacity_pct: default_glass_opacity_pct(),
            configured: false,
            sync_system_gtk: true,
            icon_theme_override: String::new(),
            cursor_theme: String::new(),
            cursor_size: default_cursor_size(),
            ii_icon_shape: default_ii_icon_shape(),
            ii_icon_use_accent: false,
            theme_lock_external_shells: true,
            animation_speed: default_animation_speed(),
        }
    }

    pub fn to_legacy_studio(&self) -> StudioThemeConfig {
        StudioThemeConfig {
            preset: self.preset.to_studio_preset(),
            accent_hex: normalize_hex_color(&self.accent_hex),
            radius_scale: self.radius_scale,
            border_contrast: self.border_contrast.clamp(20, 100),
            density: self.density,
        }
    }

    pub fn clamped_opacity_pct(&self) -> u8 {
        self.glass_opacity_pct.clamp(62, 92)
    }

    pub fn clamped_blur_passes(&self) -> u8 {
        self.glass_blur_passes.clamp(1, 5)
    }

    pub fn clamped_border_contrast(&self) -> u8 {
        self.border_contrast.clamp(20, 100)
    }

    /// Resolves effective Nothing OS 5.0 three-voice display header style, preserving
    /// backwards compatibility with configs that only set `dot_matrix_titles = true`.
    pub fn effective_title_style(&self) -> BlazeTitleStyle {
        if let Some(style) = self.title_style {
            style
        } else if self.dot_matrix_titles {
            BlazeTitleStyle::DotMatrix
        } else {
            BlazeTitleStyle::EditorialSerif
        }
    }

    /// Updates both `title_style` and the legacy `dot_matrix_titles` mirror flag in sync.
    pub fn set_title_style(&mut self, style: BlazeTitleStyle) {
        self.title_style = Some(style);
        self.dot_matrix_titles = matches!(style, BlazeTitleStyle::DotMatrix);
    }
}

pub fn normalize_hex_color(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches('#');
    if trimmed.len() == 6 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        format!("#{}", trimmed.to_ascii_lowercase())
    } else if trimmed.len() == 3 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        let chars: Vec<char> = trimmed.chars().collect();
        format!(
            "#{0}{0}{1}{1}{2}{2}",
            chars[0].to_ascii_lowercase(),
            chars[1].to_ascii_lowercase(),
            chars[2].to_ascii_lowercase()
        )
    } else {
        "#38bdf8".to_string()
    }
}

pub fn hex_to_rgb(hex: &str) -> (u8, u8, u8) {
    let clean = normalize_hex_color(hex);
    let r = u8::from_str_radix(&clean[1..3], 16).unwrap_or(56);
    let g = u8::from_str_radix(&clean[3..5], 16).unwrap_or(189);
    let b = u8::from_str_radix(&clean[5..7], 16).unwrap_or(248);
    (r, g, b)
}

fn srgb_channel_luminance(c: u8) -> f64 {
    let v = (c as f64) / 255.0;
    if v <= 0.03928 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub fn relative_luminance(rgb: (u8, u8, u8)) -> f64 {
    0.2126 * srgb_channel_luminance(rgb.0)
        + 0.7152 * srgb_channel_luminance(rgb.1)
        + 0.0722 * srgb_channel_luminance(rgb.2)
}

pub fn wcag_contrast_ratio(rgb1: (u8, u8, u8), rgb2: (u8, u8, u8)) -> f64 {
    let l1 = relative_luminance(rgb1);
    let l2 = relative_luminance(rgb2);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

/// Picks `#09090b` or `#ffffff` foreground text with the highest WCAG contrast against `hex`.
pub fn accent_fg_for_hex(hex: &str) -> &'static str {
    let rgb = hex_to_rgb(hex);
    let dark_ratio = wcag_contrast_ratio(rgb, (9, 9, 11));
    let light_ratio = wcag_contrast_ratio(rgb, (255, 255, 255));
    if dark_ratio >= light_ratio {
        "#09090b"
    } else {
        "#ffffff"
    }
}

fn darken_rgb(rgb: (u8, u8, u8), factor: f64) -> String {
    let r = ((rgb.0 as f64) * factor).round().clamp(0.0, 255.0) as u8;
    let g = ((rgb.1 as f64) * factor).round().clamp(0.0, 255.0) as u8;
    let b = ((rgb.2 as f64) * factor).round().clamp(0.0, 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

fn rgba_str(rgb: (u8, u8, u8), alpha: f64) -> String {
    format!(
        "rgba({}, {}, {}, {:.3})",
        rgb.0,
        rgb.1,
        rgb.2,
        alpha.clamp(0.0, 1.0)
    )
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedThemeTokens {
    pub preset: BlazeThemePreset,
    pub is_light: bool,
    pub is_glass: bool,
    pub blur_active: bool,
    pub blur_passes: u8,
    pub glass_opacity_pct: u8,

    // Effective CSS surface colors (solid hex or calibrated rgba for Frosted Glass)
    pub shell_bg: String,
    pub canvas_bg: String,
    pub surface_bg: String,
    pub raised_bg: String,
    pub hover_bg: String,
    pub input_bg: String,
    pub popover_bg: String,

    // Solid fallback hex colors (for Cairo rendering and opaque charts)
    pub shell_hex: &'static str,
    pub canvas_hex: &'static str,
    pub surface_hex: &'static str,
    pub raised_hex: &'static str,

    // Typography ramp
    pub text_primary: &'static str,
    pub text_secondary: &'static str,
    pub text_muted: &'static str,

    // Structural hairlines & top specular highlights
    pub border_subtle: String,
    pub border_default: String,
    pub border_strong: String,
    pub glass_top_highlight: String,

    // Calibrated accent ramp (automatically flips light monochrome to deep graphite)
    pub accent_hex: String,
    pub accent_hover_hex: String,
    pub accent_fg: &'static str,
    pub accent_soft_bg: String,
    pub accent_border: String,
    pub accent_focus_ring: String,
    pub accent_rgb: (u8, u8, u8),

    // Semantic status ramp (separate tuned Dark vs Light values from unslop/tokens.md)
    pub positive: &'static str,
    pub positive_soft: &'static str,
    pub warning: &'static str,
    pub warning_soft: &'static str,
    pub danger: &'static str,
    pub danger_soft: &'static str,
    pub danger_solid: &'static str,

    // Concentric border radii (outer = inner + pad)
    pub radius_window: u16,
    pub radius_card: u16,
    pub radius_control: u16,
    pub radius_inner: u16,
    pub radius_pill: u16,

    // 4px spacing grid + 2px optical icon-side padding nudge
    pub pad_card: u16,
    pub pad_control_v: u16,
    pub pad_control_h: u16,
    pub pad_control_icon_side: u16,
    pub gap_section: u16,
    pub gap_row: u16,

    // Better-UI layered elevation shadows + pure black/white content image outlines
    pub shadow_card: String,
    pub shadow_card_hover: String,
    pub shadow_modal: String,
    pub image_outline: &'static str,
}

pub fn resolve_theme_tokens(cfg: &BlazeAppearanceConfig) -> ResolvedThemeTokens {
    let preset = cfg.preset;
    let is_light = preset.is_light();
    let is_glass = preset.is_glass();
    let blur_active = is_glass && cfg.glass_blur_enabled;
    let opacity_pct = cfg.clamped_opacity_pct();
    let base_alpha = (opacity_pct as f64) / 100.0;

    let (shell_hex, canvas_hex, surface_hex, raised_hex, hover_hex, input_hex, text_primary, text_secondary, text_muted) =
        match preset {
            BlazeThemePreset::AntigravityObsidian => (
                "#0f0f11", "#141416", "#19191c", "#222226", "#2a2a30", "#111114",
                "#ededed", "#a1a1a6", "#85858b",
            ),
            BlazeThemePreset::WarmCarbon => (
                "#12110f", "#161513", "#1c1a18", "#262421", "#302d29", "#141311",
                "#efe9de", "#aaa398", "#8a847a",
            ),
            BlazeThemePreset::MidnightSlate => (
                "#080c12", "#0d121a", "#131a25", "#1c2636", "#243145", "#0f1520",
                "#eef0f5", "#9fb0c7", "#74859d",
            ),
            BlazeThemePreset::PureOled => (
                "#000000", "#050507", "#0d0d10", "#17171c", "#212128", "#09090c",
                "#f4f4f6", "#a1a1aa", "#767680",
            ),
            BlazeThemePreset::PorcelainLight => (
                "#f1f2f5", "#fafafa", "#ffffff", "#eef0f3", "#e5e7ec", "#ffffff",
                "#171717", "#525252", "#6e6e75",
            ),
            BlazeThemePreset::WarmPaperLight => (
                "#efeae0", "#f7f4ee", "#fdfbf7", "#ebe4d8", "#e2d9c9", "#fdfbf7",
                "#1f1b16", "#5e554a", "#766d61",
            ),
            BlazeThemePreset::FrostedDark => (
                "#101218", "#0c0e13", "#171a23", "#232836", "#2c3344", "#12151e",
                "#f1f3f7", "#a6aebc", "#7c8596",
            ),
            BlazeThemePreset::FrostedLight => (
                "#e9edf5", "#f4f6fa", "#ffffff", "#e5eaf2", "#dce3ef", "#ffffff",
                "#14171f", "#475163", "#647085",
            ),
        };

    let (shell_bg, canvas_bg, surface_bg, raised_bg, hover_bg, input_bg, popover_bg) = if is_glass {
        let shell_a = (base_alpha + 0.04).min(0.94);
        let canvas_a = (base_alpha - 0.04).max(0.58);
        let surf_a = (base_alpha + 0.02).min(0.92);
        let raised_a = (base_alpha + 0.08).min(0.95);
        let pop_a = (base_alpha + 0.16).min(0.96);
        (
            rgba_str(hex_to_rgb(shell_hex), shell_a),
            rgba_str(hex_to_rgb(canvas_hex), canvas_a),
            rgba_str(hex_to_rgb(surface_hex), surf_a),
            rgba_str(hex_to_rgb(raised_hex), raised_a),
            rgba_str(hex_to_rgb(hover_hex), (raised_a + 0.04).min(0.97)),
            rgba_str(hex_to_rgb(input_hex), (surf_a + 0.04).min(0.94)),
            rgba_str(hex_to_rgb(surface_hex), pop_a),
        )
    } else {
        (
            shell_hex.to_string(),
            canvas_hex.to_string(),
            surface_hex.to_string(),
            raised_hex.to_string(),
            hover_hex.to_string(),
            input_hex.to_string(),
            surface_hex.to_string(),
        )
    };

    // Calibrate monochrome swatch (#e4e4e7) to deep ink (#171717) on light themes so it stays visible
    let mut accent_hex = normalize_hex_color(&cfg.accent_hex);
    if is_light && accent_hex == "#e4e4e7" {
        accent_hex = "#171717".to_string();
    } else if is_light && accent_hex == "#38bdf8" {
        // Deeper sky blue on light backgrounds to guarantee >= 4.5:1 text/control contrast
        accent_hex = "#0284c7".to_string();
    } else if is_light && accent_hex == "#10b981" {
        accent_hex = "#059669".to_string();
    } else if is_light && accent_hex == "#f59e0b" {
        accent_hex = "#d97706".to_string();
    } else if is_light && accent_hex == "#e0573c" {
        accent_hex = "#c83b22".to_string();
    }

    let accent_rgb = hex_to_rgb(&accent_hex);
    let accent_fg = accent_fg_for_hex(&accent_hex);
    let accent_hover_hex = if is_light {
        darken_rgb(accent_rgb, 0.88)
    } else {
        darken_rgb(accent_rgb, 0.90)
    };
    let accent_soft_bg = rgba_str(accent_rgb, if is_light { 0.12 } else { 0.15 });
    let accent_border = rgba_str(accent_rgb, if is_light { 0.34 } else { 0.42 });
    let accent_focus_ring = rgba_str(accent_rgb, 0.65);

    let bc_scale = (cfg.clamped_border_contrast() as f64) / 48.0;
    let (border_subtle, border_default, border_strong, glass_top_highlight) = if is_light {
        let a_sub = (0.07 * bc_scale).clamp(0.05, 0.16);
        let a_def = (0.11 * bc_scale).clamp(0.08, 0.24);
        let a_str = (0.18 * bc_scale).clamp(0.12, 0.36);
        let top_hi = if is_glass {
            "inset 0 1px 0 rgba(255, 255, 255, 0.85)".to_string()
        } else {
            "inset 0 1px 0 rgba(255, 255, 255, 0.65)".to_string()
        };
        (
            format!("rgba(15, 23, 42, {:.3})", a_sub),
            format!("rgba(15, 23, 42, {:.3})", a_def),
            format!("rgba(15, 23, 42, {:.3})", a_str),
            top_hi,
        )
    } else {
        let a_sub = ((if is_glass { 0.10 } else { 0.07 }) * bc_scale).clamp(0.05, 0.20);
        let a_def = ((if is_glass { 0.15 } else { 0.10 }) * bc_scale).clamp(0.08, 0.28);
        let a_str = ((if is_glass { 0.22 } else { 0.17 }) * bc_scale).clamp(0.12, 0.38);
        let top_hi = if is_glass {
            "inset 0 1px 0 rgba(255, 255, 255, 0.16)".to_string()
        } else {
            "inset 0 1px 0 rgba(255, 255, 255, 0.08)".to_string()
        };
        (
            format!("rgba(255, 255, 255, {:.3})", a_sub),
            format!("rgba(255, 255, 255, {:.3})", a_def),
            format!("rgba(255, 255, 255, {:.3})", a_str),
            top_hi,
        )
    };

    let (positive, positive_soft, warning, warning_soft, danger, danger_soft, danger_solid) =
        if is_light {
            (
                "#15803d",
                "rgba(22, 163, 74, 0.12)",
                "#b45309",
                "rgba(217, 119, 6, 0.13)",
                "#dc2626",
                "rgba(220, 38, 38, 0.11)",
                "#b91c1c",
            )
        } else {
            (
                "#4cc38a",
                "rgba(76, 195, 138, 0.14)",
                "#d9a03f",
                "rgba(217, 160, 63, 0.14)",
                "#e5484d",
                "rgba(229, 72, 77, 0.14)",
                "#c62f34",
            )
        };

    // Concentric radius system (outer = inner + pad; Soft follows ColorOS 17 / OriginOS 6 Living Flow curves)
    let (radius_window, radius_card, radius_control, radius_inner, radius_pill) =
        match cfg.radius_scale {
            StudioRadiusScale::Sharp => (8, 8, 6, 4, 6),
            StudioRadiusScale::Balanced => (18, 16, 12, 8, 12),
            StudioRadiusScale::Soft => (24, 20, 14, 10, 14),
        };

    // Strict 4px spacing scale + 2px optical icon-side padding nudge
    let (pad_card, pad_control_v, pad_control_h, gap_section, gap_row): (u16, u16, u16, u16, u16) =
        match cfg.density {
            StudioDensityMode::Comfortable => (16, 8, 14, 20, 8),
            StudioDensityMode::Compact => (12, 6, 12, 16, 4),
        };
    let pad_control_icon_side = pad_control_h.saturating_sub(2);

    // Better-UI layered neutral shadows (Light) vs 1px hairline ring + specular highlight (Dark/Glass)
    let (shadow_card, shadow_card_hover, shadow_modal, image_outline) = if is_light {
        (
            if is_glass {
                format!(
                    "{}, 0 0 0 1px rgba(15, 23, 42, 0.08), 0 2px 6px rgba(15, 23, 42, 0.06)",
                    glass_top_highlight
                )
            } else {
                "0 0 0 1px rgba(0, 0, 0, 0.06), 0 1px 2px -1px rgba(0, 0, 0, 0.06), 0 2px 4px 0 rgba(0, 0, 0, 0.04)".to_string()
            },
            "0 0 0 1px rgba(0, 0, 0, 0.10), 0 2px 4px -1px rgba(0, 0, 0, 0.08), 0 4px 8px 0 rgba(0, 0, 0, 0.06)".to_string(),
            "0 0 0 1px rgba(0, 0, 0, 0.09), 0 14px 36px rgba(15, 23, 42, 0.16)".to_string(),
            "rgba(0, 0, 0, 0.10)",
        )
    } else {
        (
            format!("{}, 0 0 0 1px {}", glass_top_highlight, border_subtle),
            format!("{}, 0 0 0 1px {}", glass_top_highlight, border_strong),
            format!(
                "{}, 0 0 0 1px {}, 0 16px 40px rgba(0, 0, 0, 0.50)",
                glass_top_highlight, border_default
            ),
            "rgba(255, 255, 255, 0.10)",
        )
    };

    ResolvedThemeTokens {
        preset,
        is_light,
        is_glass,
        blur_active,
        blur_passes: cfg.clamped_blur_passes(),
        glass_opacity_pct: opacity_pct,
        shell_bg,
        canvas_bg,
        surface_bg,
        raised_bg,
        hover_bg,
        input_bg,
        popover_bg,
        shell_hex,
        canvas_hex,
        surface_hex,
        raised_hex,
        text_primary,
        text_secondary,
        text_muted,
        border_subtle,
        border_default,
        border_strong,
        glass_top_highlight,
        accent_hex,
        accent_hover_hex,
        accent_fg,
        accent_soft_bg,
        accent_border,
        accent_focus_ring,
        accent_rgb,
        positive,
        positive_soft,
        warning,
        warning_soft,
        danger,
        danger_soft,
        danger_solid,
        radius_window,
        radius_card,
        radius_control,
        radius_inner,
        radius_pill,
        pad_card,
        pad_control_v,
        pad_control_h,
        pad_control_icon_side,
        gap_section,
        gap_row,
        shadow_card,
        shadow_card_hover,
        shadow_modal,
        image_outline,
    }
}

pub const SYSTEM_GTK_CSS_START: &str = "/* BLAZE-SYSTEM-GTK-THEME-START */";
pub const SYSTEM_GTK_CSS_END: &str = "/* BLAZE-SYSTEM-GTK-THEME-END */";

/// Resolves the active system GTK icon theme for `cfg` using `is_installed`.
/// Auto mode prefers neutral `Colloid-Grey-Dark` / `Colloid-Grey`, falling back to
/// `Colloid-Dark`/`Colloid` -> `Papirus-Dark`/`Papirus` -> `Adwaita`.
pub fn resolve_system_icon_theme_name(
    cfg: &BlazeAppearanceConfig,
    is_installed: impl Fn(&str) -> bool,
) -> String {
    let custom = cfg.icon_theme_override.trim();
    if !custom.is_empty() && !custom.eq_ignore_ascii_case("auto") && is_installed(custom) {
        return custom.to_string();
    }

    let candidates: &[&str] = if cfg.preset.is_light() {
        &[
            "Colloid-Grey",
            "Colloid",
            "Colloid-Grey-Dark",
            "Papirus-Light",
            "Papirus",
            "Adwaita",
        ]
    } else {
        &[
            "Colloid-Grey-Dark",
            "Colloid-Dark",
            "Colloid-Grey",
            "Papirus-Dark",
            "Papirus",
            "Adwaita",
        ]
    };

    for &name in candidates {
        if is_installed(name) {
            return name.to_string();
        }
    }
    "Adwaita".to_string()
}

/// Inserts, updates, or removes the delimited BlazeOS managed CSS block inside
/// `~/.config/gtk-{3,4}.0/gtk.css` while preserving all user-authored CSS outside
/// the markers verbatim (including recovery from an unclosed start marker).
pub fn upsert_managed_css_block(existing: &str, managed_block: Option<&str>) -> String {
    let mut preserved: Vec<&str> = Vec::new();
    let mut skipping = false;
    for line in existing.lines() {
        let trimmed = line.trim();
        if trimmed == SYSTEM_GTK_CSS_START {
            skipping = true;
            continue;
        }
        if trimmed == SYSTEM_GTK_CSS_END {
            skipping = false;
            continue;
        }
        if !skipping {
            preserved.push(line);
        }
    }
    while preserved.last().is_some_and(|l| l.trim().is_empty()) {
        preserved.pop();
    }

    let mut out = preserved.join("\n");
    if let Some(block) = managed_block {
        let trimmed_block = block.trim();
        if !trimmed_block.is_empty() {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(trimmed_block);
        }
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Generates a delimited Libadwaita / GTK4 stylesheet block from `BlazeAppearanceConfig`.
/// Strictly scoped to Libadwaita `@define-color` variables and Libadwaita container classes
/// (never bare `window`, `button`, or `entry` selectors) so non-Libadwaita GTK4 apps remain untouched.
pub fn generate_system_gtk4_libadwaita_css(cfg: &BlazeAppearanceConfig) -> String {
    let tk = resolve_theme_tokens(cfg);
    let base_alpha = (tk.glass_opacity_pct as f64) / 100.0;

    let (
        win_bg,
        sidebar_bg,
        sec_sidebar_bg,
        header_bg,
        view_bg,
        card_bg,
        popover_bg,
        dialog_bg,
        shade_col,
        sidebar_shade,
    ) = if tk.blur_active {
        let shell_rgb = hex_to_rgb(tk.shell_hex);
        let canvas_rgb = hex_to_rgb(tk.canvas_hex);
        let surf_rgb = hex_to_rgb(tk.surface_hex);
        // Single-layer frosted glass alphas (avoid opaque double-stacking on Libadwaita 1.10 / Nautilus 51)
        let win_a = (base_alpha - 0.16).clamp(0.40, 0.72);
        let sb_a = (base_alpha - 0.34).clamp(0.28, 0.56);
        let hdr_a = (base_alpha - 0.28).clamp(0.32, 0.62);
        let view_a = (base_alpha - 0.16).clamp(0.44, 0.76);
        let card_a = (base_alpha - 0.10).clamp(0.50, 0.82);
        let pop_a = 0.94;
        (
            rgba_str(shell_rgb, win_a),
            rgba_str(shell_rgb, sb_a),
            rgba_str(shell_rgb, hdr_a),
            rgba_str(shell_rgb, hdr_a),
            rgba_str(canvas_rgb, view_a),
            rgba_str(surf_rgb, card_a),
            rgba_str(surf_rgb, pop_a),
            rgba_str(surf_rgb, pop_a),
            if tk.is_light {
                "rgba(15, 23, 42, 0.07)".to_string()
            } else {
                "rgba(0, 0, 0, 0.24)".to_string()
            },
            if tk.is_light {
                "rgba(15, 23, 42, 0.05)".to_string()
            } else {
                "rgba(0, 0, 0, 0.18)".to_string()
            },
        )
    } else if tk.is_light {
        (
            tk.canvas_hex.to_string(),
            tk.shell_hex.to_string(),
            tk.shell_hex.to_string(),
            tk.canvas_hex.to_string(),
            tk.surface_hex.to_string(),
            tk.surface_hex.to_string(),
            tk.surface_hex.to_string(),
            tk.surface_hex.to_string(),
            "rgba(15, 23, 42, 0.07)".to_string(),
            "rgba(15, 23, 42, 0.06)".to_string(),
        )
    } else {
        (
            tk.shell_hex.to_string(),
            tk.shell_hex.to_string(),
            tk.canvas_hex.to_string(),
            tk.shell_hex.to_string(),
            tk.canvas_hex.to_string(),
            tk.surface_hex.to_string(),
            tk.surface_hex.to_string(),
            tk.surface_hex.to_string(),
            "rgba(0, 0, 0, 0.36)".to_string(),
            "rgba(0, 0, 0, 0.28)".to_string(),
        )
    };

    let card_shadow = if tk.is_light && !tk.blur_active {
        tk.shadow_card.clone()
    } else if tk.blur_active {
        tk.glass_top_highlight.clone()
    } else {
        "none".to_string()
    };
    let unified_shadow = if tk.blur_active {
        tk.glass_top_highlight.clone()
    } else {
        "none".to_string()
    };
    let pill_surface = if tk.is_light {
        "rgba(15, 23, 42, 0.055)"
    } else {
        "rgba(255, 255, 255, 0.065)"
    };
    let pill_hover = if tk.is_light {
        "rgba(15, 23, 42, 0.10)"
    } else {
        "rgba(255, 255, 255, 0.11)"
    };
    let nautilus_root_bg = if tk.blur_active {
        "transparent"
    } else {
        "@window_bg_color"
    };
    let header_pane_bg = if tk.blur_active {
        "transparent"
    } else {
        "@headerbar_bg_color"
    };
    let sidebar_list_bg = if tk.blur_active {
        "transparent"
    } else {
        "@sidebar_bg_color"
    };
    let single_pane_glass_extra = if tk.blur_active {
        r#"
window.csd.view,
window.csd.view.background,
window.csd.unified,
window.nautilus-window,
window.nautilus-window.background {
    background-color: transparent;
}

overlay-split-view > .sidebar-pane,
navigation-split-view > .sidebar-pane {
    background-color: var(--sidebar-bg-color);
    border-right: 1px solid var(--sidebar-border-color);
}

overlay-split-view > .content-pane,
navigation-split-view > .content-pane {
    background-color: var(--view-bg-color);
}

.sidebar-pane .navigation-sidebar,
.sidebar-pane .navigation-sidebar.background,
.sidebar-pane list,
.sidebar-pane listview,
.sidebar-pane scrolledwindow,
.sidebar-pane toolbarview,
.sidebar-pane headerbar,
.sidebar-pane .top-bar,
.content-pane toolbarview,
.content-pane headerbar,
.content-pane .top-bar,
.content-pane scrolledwindow,
.content-pane .view,
.content-pane gridview,
.content-pane listview,
.nautilus-grid-view,
.nautilus-grid-view gridview,
.nautilus-list-view,
.nautilus-list-view listview,
.nautilus-network-view,
.nautilus-network-view listview {
    background-color: transparent;
}
"#
    } else {
        ""
    };

    format!(
        r#"{start}
/* Generated by BlazeOS solar-common ({preset}, blur={blur}) */
@define-color accent_bg_color {accent};
@define-color accent_fg_color {accent_fg};
@define-color accent_color {accent};

@define-color destructive_bg_color {danger_solid};
@define-color destructive_fg_color #ffffff;
@define-color destructive_color {danger};

@define-color success_bg_color {positive};
@define-color success_fg_color #ffffff;
@define-color success_color {positive};

@define-color warning_bg_color {warning};
@define-color warning_fg_color #09090b;
@define-color warning_color {warning};

@define-color window_bg_color {win_bg};
@define-color window_fg_color {tp};

@define-color view_bg_color {view_bg};
@define-color view_fg_color {tp};

@define-color headerbar_bg_color {header_bg};
@define-color headerbar_fg_color {tp};
@define-color headerbar_border_color {border_subtle};
@define-color headerbar_backdrop_color {header_bg};
@define-color headerbar_shade_color {shade_col};

@define-color sidebar_bg_color {sidebar_bg};
@define-color sidebar_fg_color {tp};
@define-color sidebar_backdrop_color {sidebar_bg};
@define-color sidebar_border_color {border_subtle};
@define-color sidebar_shade_color {sidebar_shade};

@define-color secondary_sidebar_bg_color {sec_sidebar_bg};
@define-color secondary_sidebar_fg_color {tp};
@define-color secondary_sidebar_backdrop_color {sec_sidebar_bg};
@define-color secondary_sidebar_border_color {border_subtle};
@define-color secondary_sidebar_shade_color {sidebar_shade};

@define-color card_bg_color {card_bg};
@define-color card_fg_color {tp};
@define-color card_shade_color {shade_col};

@define-color dialog_bg_color {dialog_bg};
@define-color dialog_fg_color {tp};

@define-color popover_bg_color {popover_bg};
@define-color popover_fg_color {tp};

@define-color shade_color {shade_col};

/* Native Libadwaita 1.6-1.10+ CSS Custom Properties */
:root {{
    --accent-bg-color: {accent};
    --accent-fg-color: {accent_fg};
    --accent-color: {accent};
    --window-bg-color: {win_bg};
    --window-fg-color: {tp};
    --view-bg-color: {view_bg};
    --view-fg-color: {tp};
    --headerbar-bg-color: {header_bg};
    --headerbar-fg-color: {tp};
    --headerbar-border-color: {border_subtle};
    --headerbar-backdrop-color: {header_bg};
    --headerbar-shade-color: {shade_col};
    --sidebar-bg-color: {sidebar_bg};
    --sidebar-fg-color: {tp};
    --sidebar-backdrop-color: {sidebar_bg};
    --sidebar-border-color: {border_subtle};
    --sidebar-shade-color: {sidebar_shade};
    --secondary-sidebar-bg-color: {sec_sidebar_bg};
    --secondary-sidebar-fg-color: {tp};
    --card-bg-color: {card_bg};
    --card-fg-color: {tp};
    --dialog-bg-color: {dialog_bg};
    --dialog-fg-color: {tp};
    --popover-bg-color: {popover_bg};
    --popover-fg-color: {tp};
    --window-radius: {r_win}px;
}}

window.csd.unified,
window.csd.view,
window.nautilus-window {{
    background-color: {nautilus_root_bg};
    color: @window_fg_color;
    box-shadow: {unified_shadow};
    font-variation-settings: "opsz" 14;
}}
{single_pane_glass_extra}
navigation-split-view,
overlay-split-view,
toolbarview {{
    font-variation-settings: "opsz" 14;
}}

.navigation-sidebar {{
    background-color: {sidebar_list_bg};
    color: @sidebar_fg_color;
}}

.navigation-sidebar row {{
    border-radius: {r_ctrl}px;
    min-height: 36px;
    margin: 2px 8px;
    padding: 0 6px;
    transition: background-color 140ms ease, box-shadow 140ms ease;
}}

.navigation-sidebar row:hover:not(:selected) {{
    background-color: {pill_surface};
}}

.navigation-sidebar row:selected {{
    background-color: {accent_soft};
    color: {tp};
    box-shadow: inset 0 0 0 1px {accent_border};
}}

overlay-split-view headerbar,
navigation-split-view headerbar,
toolbarview > .top-bar > headerbar {{
    background-color: {header_pane_bg};
    border-bottom: 1px solid {border_subtle};
}}

.nautilus-pathbar,
.nautilus-path-bar,
.path-bar {{
    background-color: {pill_surface};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    padding: 2px 6px;
}}

.nautilus-list-view listview,
.nautilus-grid-view gridview,
.nautilus-network-view listview {{
    --accent-bg-color: {accent};
    --accent-color: {accent};
}}

.nautilus-grid-view gridview > child,
.nautilus-list-view listview > row,
.nautilus-network-view listview > row {{
    border-radius: {r_ctrl}px;
    transition: background-color 140ms ease, box-shadow 140ms ease;
}}

.nautilus-grid-view gridview > child:hover:not(:selected),
.nautilus-list-view listview > row:hover:not(:selected),
.nautilus-network-view listview > row:hover:not(:selected) {{
    background-color: {pill_surface};
    box-shadow: inset 0 0 0 1px {border_subtle};
}}

.nautilus-grid-view gridview > child:selected,
.nautilus-list-view listview > row:selected,
.nautilus-network-view listview > row:selected {{
    background-color: {accent_soft};
    box-shadow: inset 0 0 0 1px {accent_border};
}}

toolbarview headerbar windowcontrols > button,
overlay-split-view headerbar windowcontrols > button,
navigation-split-view headerbar windowcontrols > button,
toolbarview headerbar windowcontrols > button:hover,
overlay-split-view headerbar windowcontrols > button:hover,
navigation-split-view headerbar windowcontrols > button:hover,
toolbarview headerbar windowcontrols > button:active,
overlay-split-view headerbar windowcontrols > button:active,
navigation-split-view headerbar windowcontrols > button:active {{
    background: none;
    background-color: transparent;
    border: none;
    box-shadow: none;
    padding: 5px;
}}

toolbarview headerbar windowcontrols > button > image,
overlay-split-view headerbar windowcontrols > button > image,
navigation-split-view headerbar windowcontrols > button > image {{
    min-width: 16px;
    min-height: 16px;
    padding: 5px;
    border-radius: 999px;
    background-color: {pill_surface};
    transition: background-color 140ms ease;
}}

toolbarview headerbar windowcontrols > button:hover > image,
overlay-split-view headerbar windowcontrols > button:hover > image,
navigation-split-view headerbar windowcontrols > button:hover > image {{
    background-color: {pill_hover};
}}

toolbarview headerbar windowcontrols > button.close:hover > image,
overlay-split-view headerbar windowcontrols > button.close:hover > image,
navigation-split-view headerbar windowcontrols > button.close:hover > image {{
    background-color: rgba(229, 72, 77, 0.85);
    color: #ffffff;
}}

list.boxed-list,
preferencesgroup list.boxed-list {{
    background-color: @card_bg_color;
    border: 1px solid {border_subtle};
    border-radius: {r_card}px;
    box-shadow: {card_shadow};
}}

popover.menu > contents,
popover > contents {{
    background-color: @popover_bg_color;
    color: @popover_fg_color;
    border: 1px solid {border_default};
    border-radius: {r_card}px;
    box-shadow: {shadow_modal};
}}

adw-status-page .title,
.title-1,
.title-2,
.numeric {{
    font-feature-settings: "tnum";
}}

/* Opaque Media Guard: keep photo and video surfaces color-accurate */
picture,
video,
.loupe-image-view,
.media-canvas {{
    background-color: transparent;
    opacity: 1;
}}
{end}"#,
        start = SYSTEM_GTK_CSS_START,
        end = SYSTEM_GTK_CSS_END,
        preset = cfg.preset.id(),
        blur = tk.blur_active,
        accent = tk.accent_hex,
        accent_fg = tk.accent_fg,
        accent_soft = tk.accent_soft_bg,
        accent_border = tk.accent_border,
        danger_solid = tk.danger_solid,
        danger = tk.danger,
        positive = tk.positive,
        warning = tk.warning,
        win_bg = win_bg,
        view_bg = view_bg,
        header_bg = header_bg,
        sidebar_bg = sidebar_bg,
        sec_sidebar_bg = sec_sidebar_bg,
        card_bg = card_bg,
        dialog_bg = dialog_bg,
        popover_bg = popover_bg,
        shade_col = shade_col,
        sidebar_shade = sidebar_shade,
        tp = tk.text_primary,
        border_subtle = tk.border_subtle,
        border_default = tk.border_default,
        r_win = tk.radius_window.clamp(12, 18),
        r_card = tk.radius_card,
        r_ctrl = tk.radius_control,
        card_shadow = card_shadow,
        unified_shadow = unified_shadow,
        shadow_modal = tk.shadow_modal,
        pill_surface = pill_surface,
        pill_hover = pill_hover,
        nautilus_root_bg = nautilus_root_bg,
        header_pane_bg = header_pane_bg,
        sidebar_list_bg = sidebar_list_bg,
        single_pane_glass_extra = single_pane_glass_extra,
    )
}

/// Generates a delimited GTK3 stylesheet block compatible with `adw-gtk3` / `adw-gtk3-dark`
/// (and fallback `Adwaita`) so GTK3 utilities match SolarUI & Libadwaita apps.
pub fn generate_system_gtk3_css(cfg: &BlazeAppearanceConfig) -> String {
    let tk = resolve_theme_tokens(cfg);
    let base_alpha = (tk.glass_opacity_pct as f64) / 100.0;

    let (win_bg, view_bg, header_bg, sidebar_bg, popover_bg) = if tk.blur_active {
        let shell_rgb = hex_to_rgb(tk.shell_hex);
        let canvas_rgb = hex_to_rgb(tk.canvas_hex);
        let surf_rgb = hex_to_rgb(tk.surface_hex);
        (
            rgba_str(shell_rgb, (base_alpha + 0.02).clamp(0.62, 0.92)),
            rgba_str(canvas_rgb, (base_alpha + 0.08).clamp(0.72, 0.95)),
            rgba_str(shell_rgb, (base_alpha - 0.04).clamp(0.56, 0.90)),
            rgba_str(shell_rgb, (base_alpha - 0.06).clamp(0.54, 0.88)),
            rgba_str(surf_rgb, 0.96),
        )
    } else if tk.is_light {
        (
            tk.canvas_hex.to_string(),
            tk.surface_hex.to_string(),
            tk.canvas_hex.to_string(),
            tk.shell_hex.to_string(),
            tk.surface_hex.to_string(),
        )
    } else {
        (
            tk.shell_hex.to_string(),
            tk.canvas_hex.to_string(),
            tk.shell_hex.to_string(),
            tk.shell_hex.to_string(),
            tk.surface_hex.to_string(),
        )
    };

    format!(
        r#"{start}
/* Generated by BlazeOS solar-common GTK3 / adw-gtk3 ({preset}, blur={blur}) */
@define-color accent_bg_color {accent};
@define-color accent_fg_color {accent_fg};
@define-color accent_color {accent};
@define-color theme_selected_bg_color {accent};
@define-color theme_selected_fg_color {accent_fg};

@define-color window_bg_color {win_bg};
@define-color window_fg_color {tp};
@define-color theme_bg_color {win_bg};
@define-color theme_fg_color {tp};
@define-color theme_base_color {view_bg};
@define-color theme_text_color {tp};
@define-color view_bg_color {view_bg};
@define-color view_fg_color {tp};
@define-color headerbar_bg_color {header_bg};
@define-color headerbar_fg_color {tp};
@define-color headerbar_backdrop_color {header_bg};
@define-color sidebar_bg_color {sidebar_bg};
@define-color sidebar_fg_color {tp};
@define-color card_bg_color {popover_bg};
@define-color card_fg_color {tp};
@define-color popover_bg_color {popover_bg};
@define-color popover_fg_color {tp};
@define-color borders {border_subtle};
@define-color unfocused_borders {border_subtle};
{end}"#,
        start = SYSTEM_GTK_CSS_START,
        end = SYSTEM_GTK_CSS_END,
        preset = cfg.preset.id(),
        blur = tk.blur_active,
        accent = tk.accent_hex,
        accent_fg = tk.accent_fg,
        win_bg = win_bg,
        view_bg = view_bg,
        header_bg = header_bg,
        sidebar_bg = sidebar_bg,
        popover_bg = popover_bg,
        tp = tk.text_primary,
        border_subtle = tk.border_subtle,
    )
}

/// Four-color Material You palette driving the perimeter Edge Aurora glow animation
/// on Blaze AI Motion and Blaze Live Companion launches.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EdgeAuroraPalette {
    pub primary: String,
    pub secondary: String,
    pub tertiary: String,
    pub container: String,
}

impl EdgeAuroraPalette {
    pub fn from_seed_argb(seed_argb_u32: u32) -> Self {
        let m3 = M3Theme::from_seed_color(seed_argb_u32);
        Self {
            primary: m3.primary,
            secondary: m3.secondary,
            tertiary: m3.tertiary,
            container: m3.primary_container,
        }
    }

    pub fn from_seed_hex(hex: &str) -> Self {
        let (r, g, b) = hex_to_rgb(hex);
        let argb = 0xFF00_0000u32 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
        Self::from_seed_argb(argb)
    }

    /// Parses live Material You palette JSON emitted by BlazeOS shells:
    /// - Caelestia (`~/.local/state/caelestia/scheme.json` -> `colours.{primary, secondary, tertiary, primaryContainer}`)
    /// - Noctalia (`~/.config/noctalia/colors.json` -> `mPrimary`, `mSecondary`, `mTertiary`, `mPrimaryContainer`)
    /// - end4-pC (`~/.local/state/quickshell/user/generated/colors.json` -> `primary`, `secondary`, `tertiary`, `primary_container`)
    pub fn parse_shell_palette_json(raw: &str) -> Option<Self> {
        let root: serde_json::Value = serde_json::from_str(raw).ok()?;
        let obj = root
            .get("colours")
            .and_then(|v| v.as_object())
            .or_else(|| root.get("colors").and_then(|v| v.as_object()))
            .or_else(|| root.as_object())?;

        let pick = |keys: &[&str]| -> Option<String> {
            for k in keys {
                if let Some(s) = obj.get(*k).and_then(|v| v.as_str()) {
                    let trimmed = s.trim().trim_start_matches('#');
                    if (trimmed.len() == 6 || trimmed.len() == 3)
                        && trimmed.chars().all(|c| c.is_ascii_hexdigit())
                    {
                        return Some(normalize_hex_color(s));
                    }
                }
            }
            None
        };

        let primary = pick(&["mPrimary", "primary"])?;
        let secondary = pick(&["mSecondary", "secondary"]).unwrap_or_else(|| primary.clone());
        let tertiary = pick(&["mTertiary", "tertiary"]).unwrap_or_else(|| secondary.clone());
        let container = pick(&["mPrimaryContainer", "primaryContainer", "primary_container"])
            .unwrap_or_else(|| Self::from_seed_hex(&primary).container);

        Some(Self {
            primary,
            secondary,
            tertiary,
            container,
        })
    }
}

/// Resolves the active Material You perimeter aurora palette for the user's current
/// desktop wallpaper & shell, prioritizing the active shell's live generated palette
/// and falling back to a Material 3 harmonic scheme derived from `cfg.effective_appearance().accent_hex`.
pub fn resolve_edge_aurora_palette(cfg: &crate::config::SolarConfig) -> EdgeAuroraPalette {
    if let Ok(home) = std::env::var("HOME") {
        let home_path = std::path::PathBuf::from(home);
        let noctalia = home_path.join(".config/noctalia/colors.json");
        let caelestia = home_path.join(".local/state/caelestia/scheme.json");
        let end4 = home_path.join(".local/state/quickshell/user/generated/colors.json");

        let ordered_paths = match cfg.shell.engine {
            crate::config::ShellEngine::Noctalia => [noctalia, caelestia, end4],
            crate::config::ShellEngine::Caelestia => [caelestia, noctalia, end4],
            crate::config::ShellEngine::End4Pc => [end4, noctalia, caelestia],
            crate::config::ShellEngine::IiP3drovfx => [end4, noctalia, caelestia],
            crate::config::ShellEngine::We10x => [noctalia, caelestia, end4],
            crate::config::ShellEngine::SolarNative => [noctalia, caelestia, end4],
        };

        for path in ordered_paths {
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Some(palette) = EdgeAuroraPalette::parse_shell_palette_json(&raw) {
                    return palette;
                }
            }
        }
    }

    let appearance = cfg.effective_appearance();
    let seed_hex = if !appearance.accent_hex.trim().is_empty() {
        appearance.accent_hex
    } else if !cfg.omnibar.studio_theme.accent_hex.trim().is_empty() {
        cfg.omnibar.studio_theme.accent_hex.clone()
    } else {
        "#80d4ff".to_string()
    };
    EdgeAuroraPalette::from_seed_hex(&seed_hex)
}

#[cfg(test)]
mod appearance_tests {
    use super::*;
    use crate::config::{PerformanceProfile, SolarConfig};

    #[test]
    fn all_eight_presets_resolve_with_wcag_accent_contrast_and_concentric_radii() {
        for preset in BlazeThemePreset::ALL {
            for swatch in BLAZE_ACCENT_SWATCHES {
                let cfg = BlazeAppearanceConfig {
                    preset,
                    accent_hex: swatch.hex.to_string(),
                    radius_scale: StudioRadiusScale::Balanced,
                    border_contrast: 48,
                    density: StudioDensityMode::Comfortable,
                    glass_blur_enabled: true,
                    glass_blur_passes: 3,
                    glass_opacity_pct: 74,
                    configured: true,
                    sync_system_gtk: true,
                    icon_theme_override: String::new(),
                    ..Default::default()
                };
                let t = resolve_theme_tokens(&cfg);
                assert_eq!(t.is_light, preset.is_light());
                assert_eq!(t.is_glass, preset.is_glass());

                // Accent foreground contrast must always satisfy WCAG AA (>= 4.5:1)
                let ratio = wcag_contrast_ratio(hex_to_rgb(&t.accent_hex), hex_to_rgb(t.accent_fg));
                assert!(
                    ratio >= 4.5,
                    "Preset {:?} accent {} on {} contrast {:.2} < 4.5",
                    preset,
                    t.accent_hex,
                    t.accent_fg,
                    ratio
                );

                // Concentric radius invariant: outer window > card > control > inner
                assert!(t.radius_window >= t.radius_card);
                assert!(t.radius_card > t.radius_control);
                assert_eq!(t.radius_window, 18);
                assert_eq!(t.radius_card, 16);
                assert_eq!(t.radius_control, 12);
                let mut soft_cfg = cfg.clone();
                soft_cfg.radius_scale = StudioRadiusScale::Soft;
                let soft_t = resolve_theme_tokens(&soft_cfg);
                assert_eq!((soft_t.radius_window, soft_t.radius_card, soft_t.radius_control), (24, 20, 14));
                let mut sharp_cfg = cfg.clone();
                sharp_cfg.radius_scale = StudioRadiusScale::Sharp;
                let sharp_t = resolve_theme_tokens(&sharp_cfg);
                assert_eq!((sharp_t.radius_window, sharp_t.radius_card, sharp_t.radius_control), (8, 8, 6));
                assert!(t.radius_control > t.radius_inner);

                // Optical icon-side padding is 2px tighter than text side
                assert_eq!(t.pad_control_icon_side + 2, t.pad_control_h);

                // Frosted Glass presets use translucent rgba surfaces; solid themes use hex
                if preset.is_glass() {
                    assert!(t.canvas_bg.starts_with("rgba("));
                    assert!(t.blur_active);
                } else {
                    assert!(t.canvas_bg.starts_with('#'));
                    assert!(!t.blur_active);
                }
            }
        }
    }

    #[test]
    fn legacy_studio_theme_migrates_and_glass_opacity_clamps_safely() {
        // Legacy glass_code_graphite alias parses cleanly to FrostedDark
        let legacy_toml = r#"
[appearance]
preset = "glass_code_graphite"
glass_opacity_pct = 15
glass_blur_passes = 99
configured = true
"#;
        let parsed: SolarConfig = toml::from_str(legacy_toml).unwrap();
        let eff = parsed.effective_appearance();
        assert_eq!(eff.preset, BlazeThemePreset::FrostedDark);
        assert_eq!(eff.clamped_opacity_pct(), 62);
        assert_eq!(eff.clamped_blur_passes(), 5);

        // Legacy config without [appearance] auto-migrates from [omnibar.studio_theme]
        let old_toml = r##"
[omnibar.studio_theme]
preset = "warm_carbon"
accent_hex = "#f59e0b"
radius_scale = "soft"
density = "compact"
"##;
        let old_cfg: SolarConfig = toml::from_str(old_toml).unwrap();
        let migrated = old_cfg.effective_appearance();
        assert_eq!(migrated.preset, BlazeThemePreset::WarmCarbon);
        assert_eq!(migrated.accent_hex, "#f59e0b");
        assert_eq!(migrated.radius_scale, StudioRadiusScale::Soft);
        assert_eq!(migrated.density, StudioDensityMode::Compact);

        // PerformanceProfile::Legacy forces glass_blur_enabled = false
        let mut legacy_perf = parsed.clone();
        legacy_perf.performance.profile = PerformanceProfile::Legacy;
        assert!(!legacy_perf.effective_appearance().glass_blur_enabled);
    }

    #[test]
    fn legacy_config_toml_defaults_sync_system_gtk_true_and_auto_icon() {
        let old_toml = r##"
[appearance]
preset = "antigravity-obsidian"
configured = true
"##;
        let parsed: SolarConfig = toml::from_str(old_toml).unwrap();
        let eff = parsed.effective_appearance();
        assert!(eff.sync_system_gtk);
        assert!(eff.icon_theme_override.is_empty());
    }

    #[test]
    fn system_gtk4_libadwaita_css_adapts_dark_light_frosted_and_legacy_without_generic_leaks() {
        let mut cfg = BlazeAppearanceConfig::default();
        let dark = generate_system_gtk4_libadwaita_css(&cfg);
        assert!(dark.contains(SYSTEM_GTK_CSS_START));
        assert!(dark.contains(SYSTEM_GTK_CSS_END));
        assert!(dark.contains("@define-color window_bg_color #0f0f11;"));
        assert!(dark.contains("@define-color accent_bg_color #38bdf8;"));
        assert!(!dark.contains("\nwindow {"));
        assert!(!dark.contains("\nbutton {"));
        assert!(!dark.contains("\nentry {"));
        assert!(!dark.contains("inset 0 1px 0 inset"));

        cfg.preset = BlazeThemePreset::PorcelainLight;
        let light = generate_system_gtk4_libadwaita_css(&cfg);
        assert!(light.contains("@define-color window_bg_color #fafafa;"));
        assert!(light.contains("@define-color window_fg_color #171717;"));
        assert!(light.contains("list.boxed-list"));
        assert!(!light.contains("\nwindow {"));

        cfg.preset = BlazeThemePreset::FrostedDark;
        cfg.glass_opacity_pct = 74;
        cfg.glass_blur_enabled = true;
        let glass = generate_system_gtk4_libadwaita_css(&cfg);
        assert!(glass.contains("@define-color window_bg_color rgba("));
        assert!(glass.contains("@define-color sidebar_bg_color rgba("));
        assert!(glass.contains("@define-color view_bg_color rgba("));
        assert!(glass.contains("@define-color popover_bg_color rgba("));
        assert!(glass.contains("--window-bg-color: rgba("));
        assert!(glass.contains("--sidebar-bg-color: rgba("));
        assert!(glass.contains("window.csd.view"));
        assert!(glass.contains(".nautilus-pathbar"));
        assert!(glass.contains(".nautilus-grid-view gridview > child"));
        assert!(glass.contains("windowcontrols > button > image"));
        assert!(glass.contains("windowcontrols > button.close:hover > image"));
        assert!(glass.contains("inset 0 1px 0 rgba("));
        assert!(!glass.contains("inset 0 1px 0 inset"));
        assert!(glass.contains("picture"));

        // Safe opaque fallback when blur is disabled (e.g., Legacy profile or user toggle off)
        cfg.glass_blur_enabled = false;
        let opaque_fallback = generate_system_gtk4_libadwaita_css(&cfg);
        assert!(opaque_fallback.contains("@define-color window_bg_color #101218;"));
        assert!(!opaque_fallback.contains("@define-color window_bg_color rgba("));
    }

    #[test]
    fn system_gtk3_css_emits_adw_gtk3_define_colors() {
        let mut cfg = BlazeAppearanceConfig::default();
        let dark = generate_system_gtk3_css(&cfg);
        assert!(dark.contains(SYSTEM_GTK_CSS_START));
        assert!(dark.contains("@define-color theme_bg_color #0f0f11;"));
        assert!(dark.contains("@define-color window_bg_color #0f0f11;"));
        assert!(dark.contains("@define-color accent_bg_color #38bdf8;"));

        cfg.preset = BlazeThemePreset::PorcelainLight;
        let light = generate_system_gtk3_css(&cfg);
        assert!(light.contains("@define-color window_bg_color #fafafa;"));
        assert!(light.contains("@define-color window_fg_color #171717;"));

        cfg.preset = BlazeThemePreset::FrostedDark;
        cfg.glass_blur_enabled = true;
        let glass = generate_system_gtk3_css(&cfg);
        assert!(glass.contains("@define-color window_bg_color rgba("));
    }

    #[test]
    fn upsert_managed_css_block_preserves_user_css_and_recovers_from_unclosed_marker() {
        let user_css = "/* my custom rule */\n.my-badge { padding: 4px; }\n";
        let block_a = format!("{}\n/* v1 */\n{}", SYSTEM_GTK_CSS_START, SYSTEM_GTK_CSS_END);
        let block_b = format!("{}\n/* v2 */\n{}", SYSTEM_GTK_CSS_START, SYSTEM_GTK_CSS_END);

        let inserted = upsert_managed_css_block(user_css, Some(&block_a));
        assert!(inserted.contains(".my-badge { padding: 4px; }"));
        assert!(inserted.contains("/* v1 */"));

        let updated = upsert_managed_css_block(&inserted, Some(&block_b));
        assert!(updated.contains(".my-badge { padding: 4px; }"));
        assert!(!updated.contains("/* v1 */"));
        assert!(updated.contains("/* v2 */"));
        assert_eq!(updated.matches(SYSTEM_GTK_CSS_START).count(), 1);

        let removed = upsert_managed_css_block(&updated, None);
        assert!(removed.contains(".my-badge { padding: 4px; }"));
        assert!(!removed.contains(SYSTEM_GTK_CSS_START));

        // Corrupt file with unclosed start marker must still preserve pre-marker user CSS
        let corrupt = format!("{}\n{}\n/* truncated */\n", user_css, SYSTEM_GTK_CSS_START);
        let recovered = upsert_managed_css_block(&corrupt, Some(&block_b));
        assert!(recovered.contains(".my-badge { padding: 4px; }"));
        assert!(!recovered.contains("/* truncated */"));
        assert!(recovered.contains("/* v2 */"));
        assert_eq!(recovered.matches(SYSTEM_GTK_CSS_START).count(), 1);
    }

    #[test]
    fn resolve_system_icon_theme_name_prefers_colloid_grey_and_respects_override() {
        let mut cfg = BlazeAppearanceConfig::default();
        let all_installed = |name: &str| {
            matches!(
                name,
                "Colloid-Grey-Dark" | "Colloid-Grey" | "Papirus-Dark" | "Adwaita"
            )
        };
        assert_eq!(
            resolve_system_icon_theme_name(&cfg, all_installed),
            "Colloid-Grey-Dark"
        );

        cfg.preset = BlazeThemePreset::PorcelainLight;
        assert_eq!(
            resolve_system_icon_theme_name(&cfg, all_installed),
            "Colloid-Grey"
        );

        cfg.icon_theme_override = "Papirus-Dark".to_string();
        assert_eq!(
            resolve_system_icon_theme_name(&cfg, all_installed),
            "Papirus-Dark"
        );

        // Missing override gracefully falls back to Auto chain
        cfg.icon_theme_override = "NonExistentPack".to_string();
        assert_eq!(
            resolve_system_icon_theme_name(&cfg, all_installed),
            "Colloid-Grey"
        );

        // Minimal system with only Adwaita
        cfg.icon_theme_override.clear();
        assert_eq!(
            resolve_system_icon_theme_name(&cfg, |n| n == "Adwaita"),
            "Adwaita"
        );
    }

    #[test]
    fn edge_aurora_palette_derives_material_you_hex_and_parses_shell_jsons() {
        let is_valid_hex = |s: &str| {
            s.len() == 7
                && s.starts_with('#')
                && s[1..].chars().all(|c| c.is_ascii_hexdigit())
        };

        let p_warm = EdgeAuroraPalette::from_seed_hex("#d97706");
        assert!(is_valid_hex(&p_warm.primary));
        assert!(is_valid_hex(&p_warm.secondary));
        assert!(is_valid_hex(&p_warm.tertiary));
        assert!(is_valid_hex(&p_warm.container));

        let p_crimson = EdgeAuroraPalette::from_seed_hex("#e11d48");
        assert!(is_valid_hex(&p_crimson.primary));
        assert_ne!(p_warm.primary, p_crimson.primary);

        // Caelestia unprefixed hex inside `colours`
        let caelestia_json = r#"{"mode":"dark","colours":{"primary":"c2c1ff","secondary":"c6c4e0","tertiary":"f5b2e0","primaryContainer":"7171ac"}}"#;
        let parsed_c = EdgeAuroraPalette::parse_shell_palette_json(caelestia_json).unwrap();
        assert_eq!(parsed_c.primary, "#c2c1ff");
        assert_eq!(parsed_c.secondary, "#c6c4e0");
        assert_eq!(parsed_c.tertiary, "#f5b2e0");
        assert_eq!(parsed_c.container, "#7171ac");

        // Noctalia mPrimary/mSecondary/mTertiary
        let noctalia_json = r##"{"mPrimary":"#e2c46d","mSecondary":"#a3c9e2","mTertiary":"#8eb57a"}"##;
        let parsed_n = EdgeAuroraPalette::parse_shell_palette_json(noctalia_json).unwrap();
        assert_eq!(parsed_n.primary, "#e2c46d");
        assert_eq!(parsed_n.secondary, "#a3c9e2");
        assert_eq!(parsed_n.tertiary, "#8eb57a");
        assert!(is_valid_hex(&parsed_n.container));

        // end4-pC snake_case
        let end4_json = r##"{"primary":"#ffb2be","secondary":"#d9a7ff","tertiary":"#ff7a8a","primary_container":"#6b1f33"}"##;
        let parsed_e = EdgeAuroraPalette::parse_shell_palette_json(end4_json).unwrap();
        assert_eq!(parsed_e.primary, "#ffb2be");
        assert_eq!(parsed_e.container, "#6b1f33");

        // Fallback via SolarConfig
        let cfg = SolarConfig::default();
        let resolved = resolve_edge_aurora_palette(&cfg);
        assert!(is_valid_hex(&resolved.primary));
        assert!(is_valid_hex(&resolved.secondary));
        assert!(is_valid_hex(&resolved.tertiary));
        assert!(is_valid_hex(&resolved.container));
    }

    #[test]
    fn design_language_defaults_to_blaze_kinetic_and_parses_aliases() {
        let mut def = BlazeAppearanceConfig::default();
        assert_eq!(def.design_language, BlazeDesignLanguage::BlazeKinetic);
        assert!(!def.dot_matrix_titles);
        assert_eq!(def.effective_title_style(), BlazeTitleStyle::EditorialSerif);
        assert!(BlazeDesignLanguage::BlazeKinetic.is_implemented());
        assert!(BlazeDesignLanguage::SolarGlass.is_implemented());
        assert!(BlazeDesignLanguage::LivingExpressive.is_implemented());
        assert_eq!(def.glass_material, BlazeGlassMaterial::Regular);
        assert_eq!(def.expressive_scheme, BlazeExpressiveScheme::TonalSpot);

        def.set_title_style(BlazeTitleStyle::DotMatrix);
        assert_eq!(def.effective_title_style(), BlazeTitleStyle::DotMatrix);
        assert!(def.dot_matrix_titles);
        def.set_title_style(BlazeTitleStyle::CleanSans);
        assert_eq!(def.effective_title_style(), BlazeTitleStyle::CleanSans);
        assert!(!def.dot_matrix_titles);

        // WCAG AA foreground contrast check on ALL 3 implemented packs
        for pack in BlazeDesignLanguage::ALL {
            for is_light in [false, true] {
                let hex = pack.default_accent_hex(is_light);
                let fg = accent_fg_for_hex(hex);
                let ratio = wcag_contrast_ratio(hex_to_rgb(hex), hex_to_rgb(fg));
                assert!(
                    ratio >= 4.5,
                    "{:?} (light={}) accent {} on {} contrast {:.2} < 4.5",
                    pack,
                    is_light,
                    hex,
                    fg,
                    ratio
                );
            }
        }

        // BlazeExpressiveScheme index round-trip, serde aliases & full HCT palette WCAG AA check
        // across all 8 BLAZE_ACCENT_SWATCHES + #d0bcff -> #6750a4 dark seed normalization
        assert_eq!(
            resolve_expressive_palette("#d0bcff", false, BlazeExpressiveScheme::TonalSpot),
            resolve_expressive_palette("#6750a4", false, BlazeExpressiveScheme::TonalSpot)
        );
        for (idx, sc) in [
            (0, BlazeExpressiveScheme::TonalSpot),
            (1, BlazeExpressiveScheme::Vibrant),
            (2, BlazeExpressiveScheme::Expressive),
        ] {
            assert_eq!(BlazeExpressiveScheme::from_index(idx), sc);
            assert_eq!(sc.to_index(), idx);
            for sw in BLAZE_ACCENT_SWATCHES {
                for is_light in [false, true] {
                    let pal = resolve_expressive_palette(sw.hex, is_light, sc);
                    let p_ratio =
                        wcag_contrast_ratio(hex_to_rgb(&pal.primary), hex_to_rgb(&pal.on_primary));
                    let pc_ratio = wcag_contrast_ratio(
                        hex_to_rgb(&pal.primary_container),
                        hex_to_rgb(&pal.on_primary_container),
                    );
                    let sc_ratio = wcag_contrast_ratio(
                        hex_to_rgb(&pal.secondary_container),
                        hex_to_rgb(&pal.on_secondary_container),
                    );
                    let tc_ratio = wcag_contrast_ratio(
                        hex_to_rgb(&pal.tertiary_container),
                        hex_to_rgb(&pal.on_tertiary_container),
                    );
                    let sf_ratio =
                        wcag_contrast_ratio(hex_to_rgb(&pal.surface), hex_to_rgb(&pal.on_surface));
                    let sv_ratio = wcag_contrast_ratio(
                        hex_to_rgb(&pal.surface),
                        hex_to_rgb(&pal.on_surface_variant),
                    );
                    assert!(p_ratio >= 4.5, "HCT primary {:.2} < 4.5 ({}, {:?}, light={})", p_ratio, sw.hex, sc, is_light);
                    assert!(pc_ratio >= 4.5, "HCT primary_container {:.2} < 4.5 ({}, {:?}, light={})", pc_ratio, sw.hex, sc, is_light);
                    assert!(sc_ratio >= 4.5, "HCT secondary_container {:.2} < 4.5 ({}, {:?}, light={})", sc_ratio, sw.hex, sc, is_light);
                    assert!(tc_ratio >= 4.5, "HCT tertiary_container {:.2} < 4.5 ({}, {:?}, light={})", tc_ratio, sw.hex, sc, is_light);
                    assert!(sf_ratio >= 7.0, "HCT surface {:.2} < 7.0 ({}, {:?}, light={})", sf_ratio, sw.hex, sc, is_light);
                    assert!(sv_ratio >= 4.5, "HCT on_surface_variant {:.2} < 4.5 ({}, {:?}, light={})", sv_ratio, sw.hex, sc, is_light);
                }
            }
        }
        for (alias, expected) in [
            ("tonal", BlazeExpressiveScheme::TonalSpot),
            ("canli", BlazeExpressiveScheme::Vibrant),
            ("vibrant", BlazeExpressiveScheme::Vibrant),
            ("yumusak", BlazeExpressiveScheme::TonalSpot),
            ("pastel", BlazeExpressiveScheme::TonalSpot),
            ("tonal-spot", BlazeExpressiveScheme::TonalSpot),
            ("artistik", BlazeExpressiveScheme::Expressive),
            ("expressive", BlazeExpressiveScheme::Expressive),
        ] {
            let src = format!("[appearance]\nexpressive_scheme = \"{}\"\n", alias);
            let cfg: SolarConfig = toml::from_str(&src).unwrap();
            assert_eq!(cfg.appearance.expressive_scheme, expected, "alias={alias}");
        }

        // Legacy `dot_matrix_titles = true` maps cleanly to `BlazeTitleStyle::DotMatrix`
        let toml_src = r#"
[appearance]
design_language = "kinetic"
dot_matrix_titles = true
"#;
        let parsed: SolarConfig = toml::from_str(toml_src).unwrap();
        assert_eq!(parsed.appearance.design_language, BlazeDesignLanguage::BlazeKinetic);
        assert!(parsed.appearance.dot_matrix_titles);
        assert_eq!(parsed.appearance.effective_title_style(), BlazeTitleStyle::DotMatrix);

        let serif_toml = r#"
[appearance]
title_style = "clean-sans"
"#;
        let parsed_sans: SolarConfig = toml::from_str(serif_toml).unwrap();
        assert_eq!(parsed_sans.appearance.effective_title_style(), BlazeTitleStyle::CleanSans);

        let glass_toml = r#"
[appearance]
design_language = "solar-glass"
glass_material = "clear"
"#;
        let parsed_glass: SolarConfig = toml::from_str(glass_toml).unwrap();
        assert_eq!(parsed_glass.appearance.design_language, BlazeDesignLanguage::SolarGlass);
        assert_eq!(parsed_glass.appearance.glass_material, BlazeGlassMaterial::Clear);

        // BlazeGlassMaterial index round-trip & serde alias coverage
        for (idx, mat) in [
            (0, BlazeGlassMaterial::Regular),
            (1, BlazeGlassMaterial::Clear),
            (2, BlazeGlassMaterial::Frosted),
        ] {
            assert_eq!(BlazeGlassMaterial::from_index(idx), mat);
            assert_eq!(mat.to_index(), idx);
        }
        for (alias, expected) in [
            ("normal", BlazeGlassMaterial::Regular),
            ("balanced", BlazeGlassMaterial::Regular),
            ("berrak", BlazeGlassMaterial::Clear),
            ("transparent", BlazeGlassMaterial::Clear),
            ("mat", BlazeGlassMaterial::Frosted),
            ("tinted", BlazeGlassMaterial::Frosted),
            ("opaque", BlazeGlassMaterial::Frosted),
        ] {
            let src = format!("[appearance]\nglass_material = \"{}\"\n", alias);
            let cfg: SolarConfig = toml::from_str(&src).unwrap();
            assert_eq!(cfg.appearance.glass_material, expected, "alias={alias}");
        }
    }
}
