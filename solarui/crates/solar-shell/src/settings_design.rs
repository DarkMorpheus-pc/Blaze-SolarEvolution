// ==============================================================================
// SolarUI Next-Gen Settings Design System (GTK4 + Cairo)
// Hybrid architecture combining ColorOS 17 (Living Flow glass rims, vivid
// squircle icon badges, pointer-following radial glow) with Vivo OriginOS 6
// (airy borderless headers, concentric ring metrics, calm card hierarchy).
// ==============================================================================

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, DrawingArea, Entry, Image, Label, Orientation, Overlay,
    Revealer, RevealerTransitionType, ScrolledWindow, Window, WindowHandle,
};
use solar_common::{
    hex_to_rgb, resolve_theme_tokens, t, BlazeAppearanceConfig, BlazeThemeCategory,
    BlazeThemePreset, PerformanceProfile, SolarConfig,
};
use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;

use crate::living_flow::{FluidCloud, FluidCloudTone, LiveLivingFlowTheme};

pub const DEFAULT_BLAZE_OS_VERSION: &str = "5.16.0";

// ==============================================================================
// Pure System Parsers & Theme/Motion Helpers (Unit-Testable)
// ==============================================================================

/// Parses `VERSION_ID` from `/etc/os-release` content, stripping optional quotes.
pub fn parse_os_release_version(raw: &str) -> Option<String> {
    raw.lines().find_map(|line| {
        let val = line.trim().strip_prefix("VERSION_ID=")?;
        let cleaned = val.trim().trim_matches('"').trim_matches('\'').trim();
        if cleaned.is_empty() {
            None
        } else {
            Some(cleaned.to_string())
        }
    })
}

/// Reads the live BlazeOS version from `/etc/os-release`, falling back to `5.16.0`.
pub fn read_blaze_os_version() -> String {
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|txt| parse_os_release_version(&txt))
        .unwrap_or_else(|| DEFAULT_BLAZE_OS_VERSION.to_string())
}

/// Parses a clean base/variant label from `/etc/os-release` (e.g., `Fedora 45` or `BlazeOS`).
pub fn parse_os_release_base_label(raw: &str) -> Option<String> {
    let mut pretty: Option<String> = None;
    let mut platform: Option<String> = None;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("PLATFORM_ID=") {
            let clean = val.trim().trim_matches('"').trim_matches('\'');
            if let Some(slug) = clean.strip_prefix("platform:") {
                if let Some(num) = slug.strip_prefix('f') {
                    if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                        platform = Some(format!("Fedora {}", num));
                    }
                }
            }
        } else if let Some(val) = trimmed.strip_prefix("PRETTY_NAME=") {
            let clean = val.trim().trim_matches('"').trim_matches('\'').trim();
            if !clean.is_empty() {
                pretty = Some(clean.to_string());
            }
        }
    }
    platform.or(pretty)
}

pub fn read_blaze_os_base_label() -> String {
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|txt| parse_os_release_base_label(&txt))
        .unwrap_or_else(|| "BlazeOS".to_string())
}

/// Parses `/proc/meminfo` and returns `(used_bytes, total_bytes)`.
/// Returns `None` if `MemTotal:` or `MemAvailable:` is missing or invalid.
pub fn parse_meminfo_bytes(raw: &str) -> Option<(u64, u64)> {
    let mut total_kib: Option<u64> = None;
    let mut avail_kib: Option<u64> = None;
    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kib = rest.split_whitespace().next()?.parse::<u64>().ok();
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kib = rest.split_whitespace().next()?.parse::<u64>().ok();
        }
    }
    let total = total_kib?;
    let avail = avail_kib?.min(total);
    if total == 0 {
        return None;
    }
    let used = total.saturating_sub(avail);
    Some((used.saturating_mul(1024), total.saturating_mul(1024)))
}

pub fn read_memory_stats() -> Option<(u64, u64)> {
    let raw = std::fs::read_to_string("/proc/meminfo").ok()?;
    parse_meminfo_bytes(&raw)
}

/// Parses `/proc/loadavg` 1-minute load and normalizes to `0.0..=1.0` against CPU core count.
pub fn parse_loadavg_ratio(raw: &str, cpu_cores: usize) -> Option<(f64, f64)> {
    let first = raw.split_whitespace().next()?;
    let load_1m = first.parse::<f64>().ok()?;
    if !load_1m.is_finite() || load_1m < 0.0 {
        return None;
    }
    let cores = cpu_cores.max(1) as f64;
    let ratio = (load_1m / cores).clamp(0.0, 1.0);
    Some((load_1m, ratio))
}

pub fn read_load_stats() -> Option<(f64, f64)> {
    let raw = std::fs::read_to_string("/proc/loadavg").ok()?;
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    parse_loadavg_ratio(&raw, cores)
}

/// Reads root filesystem `(used_bytes, total_bytes)` using POSIX `statvfs("/")`.
pub fn read_root_storage_stats() -> Option<(u64, u64)> {
    let path = std::ffi::CString::new("/").ok()?;
    // SAFETY: `statvfs` initializes the zeroed struct when it returns 0.
    unsafe {
        let mut st: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(path.as_ptr(), &mut st) != 0 {
            return None;
        }
        let frsize = if st.f_frsize > 0 {
            st.f_frsize as u64
        } else {
            st.f_bsize as u64
        };
        let total = (st.f_blocks as u64).saturating_mul(frsize);
        if total == 0 {
            return None;
        }
        let avail = (st.f_bavail as u64).saturating_mul(frsize).min(total);
        let used = total.saturating_sub(avail);
        Some((used, total))
    }
}

pub fn format_gb_tabular(bytes: u64) -> String {
    let gib = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if gib >= 100.0 {
        format!("{:.0} GiB", gib)
    } else {
        format!("{:.1} GiB", gib)
    }
}

/// Returns `true` when animations and pointer hover glows should be disabled
/// to preserve responsiveness on lightweight/VM hardware (AGENTS.md Rule 6).
pub fn should_reduce_motion(profile: PerformanceProfile) -> bool {
    profile == PerformanceProfile::Legacy
}

pub fn is_legacy_animations_disabled() -> bool {
    should_reduce_motion(SolarConfig::load().performance.profile)
}

/// Quick topbar theme mode target (`Koyu | Cam | Açık`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickThemeMode {
    Dark,
    Glass,
    Light,
}

pub fn quick_mode_for_preset(preset: BlazeThemePreset) -> QuickThemeMode {
    match preset.category() {
        BlazeThemeCategory::Dark => QuickThemeMode::Dark,
        BlazeThemeCategory::FrostedGlass => QuickThemeMode::Glass,
        BlazeThemeCategory::Light => QuickThemeMode::Light,
    }
}

pub fn preset_for_quick_mode(mode: QuickThemeMode, current: BlazeThemePreset) -> BlazeThemePreset {
    match mode {
        QuickThemeMode::Dark => {
            if current.category() == BlazeThemeCategory::Dark {
                current
            } else if current == BlazeThemePreset::WarmPaperLight {
                BlazeThemePreset::WarmCarbon
            } else {
                BlazeThemePreset::AntigravityObsidian
            }
        }
        QuickThemeMode::Glass => {
            if current.category() == BlazeThemeCategory::FrostedGlass {
                current
            } else if current.is_light() {
                BlazeThemePreset::FrostedLight
            } else {
                BlazeThemePreset::FrostedDark
            }
        }
        QuickThemeMode::Light => {
            if current.category() == BlazeThemeCategory::Light {
                current
            } else if current == BlazeThemePreset::WarmCarbon {
                BlazeThemePreset::WarmPaperLight
            } else {
                BlazeThemePreset::PorcelainLight
            }
        }
    }
}

// ==============================================================================
// Page Metadata & ColorOS 17 Vivid Squircle Icon Palette (All 20 Pages)
// ==============================================================================

#[derive(Clone, Copy, Debug)]
pub struct SettingsPageMeta {
    pub page_id: &'static str,
    pub category_tr: &'static str,
    pub category_en: &'static str,
    pub title_tr: &'static str,
    pub title_en: &'static str,
    pub icon_name: &'static str,
    pub badge_top_hex: &'static str,
    pub badge_bottom_hex: &'static str,
}

impl SettingsPageMeta {
    pub fn title(&self) -> &'static str {
        t(self.title_tr, self.title_en)
    }

    pub fn category(&self) -> &'static str {
        t(self.category_tr, self.category_en)
    }
}

pub const ALL_SETTINGS_PAGES: &[SettingsPageMeta] = &[
    // Görünüm / Appearance
    SettingsPageMeta {
        page_id: "personalize",
        category_tr: "Görünüm",
        category_en: "Appearance",
        title_tr: "Kişiselleştirme",
        title_en: "Personalization",
        icon_name: "preferences-desktop-wallpaper-symbolic",
        badge_top_hex: "#ff7a3d",
        badge_bottom_hex: "#e04a2b",
    },
    SettingsPageMeta {
        page_id: "solarwallpaper",
        category_tr: "Görünüm",
        category_en: "Appearance",
        title_tr: "SolarWallpaper",
        title_en: "SolarWallpaper",
        icon_name: "video-x-generic-symbolic",
        badge_top_hex: "#a855f7",
        badge_bottom_hex: "#6d28d9",
    },
    SettingsPageMeta {
        page_id: "sddm",
        category_tr: "Görünüm",
        category_en: "Appearance",
        title_tr: "SDDM Özelleştirme",
        title_en: "SDDM Customization",
        icon_name: "avatar-default-symbolic",
        badge_top_hex: "#38bdf8",
        badge_bottom_hex: "#0284c7",
    },
    SettingsPageMeta {
        page_id: "display",
        category_tr: "Görünüm",
        category_en: "Appearance",
        title_tr: "Ekran",
        title_en: "Display",
        icon_name: "video-display-symbolic",
        badge_top_hex: "#60a5fa",
        badge_bottom_hex: "#2563eb",
    },
    SettingsPageMeta {
        page_id: "clock",
        category_tr: "Görünüm",
        category_en: "Appearance",
        title_tr: "Masaüstü saati",
        title_en: "Desktop clock",
        icon_name: "preferences-system-time-symbolic",
        badge_top_hex: "#f59e0b",
        badge_bottom_hex: "#b45309",
    },
    SettingsPageMeta {
        page_id: "taskbar",
        category_tr: "Görünüm",
        category_en: "Appearance",
        title_tr: "Görev çubuğu",
        title_en: "Taskbar",
        icon_name: "view-paged-symbolic",
        badge_top_hex: "#2dd4bf",
        badge_bottom_hex: "#0d9488",
    },
    // Kabuk / Shell
    SettingsPageMeta {
        page_id: "shell",
        category_tr: "Kabuk",
        category_en: "Shell",
        title_tr: "Masaüstü kabuğu",
        title_en: "Desktop shell",
        icon_name: "user-desktop-symbolic",
        badge_top_hex: "#818cf8",
        badge_bottom_hex: "#4f46e5",
    },
    SettingsPageMeta {
        page_id: "caelestia",
        category_tr: "Kabuk",
        category_en: "Shell",
        title_tr: "Caelestia",
        title_en: "Caelestia",
        icon_name: "view-grid-symbolic",
        badge_top_hex: "#c084fc",
        badge_bottom_hex: "#9333ea",
    },
    SettingsPageMeta {
        page_id: "noctalia",
        category_tr: "Kabuk",
        category_en: "Shell",
        title_tr: "Noctalia Bar",
        title_en: "Noctalia Bar",
        icon_name: "weather-clear-night-symbolic",
        badge_top_hex: "#64748b",
        badge_bottom_hex: "#334155",
    },
    SettingsPageMeta {
        page_id: "lock_motion",
        category_tr: "Kabuk",
        category_en: "Shell",
        title_tr: "Kilit & Hareket",
        title_en: "Lock & Motion",
        icon_name: "system-lock-screen-symbolic",
        badge_top_hex: "#fb7185",
        badge_bottom_hex: "#e11d48",
    },
    // Bağlantı ve Zaman / Connectivity & Time
    SettingsPageMeta {
        page_id: "wifi",
        category_tr: "Bağlantı ve Zaman",
        category_en: "Connectivity & Time",
        title_tr: "Wi-Fi",
        title_en: "Wi-Fi",
        icon_name: "network-wireless-symbolic",
        badge_top_hex: "#3b82f6",
        badge_bottom_hex: "#1d4ed8",
    },
    SettingsPageMeta {
        page_id: "bluetooth",
        category_tr: "Bağlantı ve Zaman",
        category_en: "Connectivity & Time",
        title_tr: "Bluetooth",
        title_en: "Bluetooth",
        icon_name: "bluetooth-active-symbolic",
        badge_top_hex: "#6366f1",
        badge_bottom_hex: "#4338ca",
    },
    SettingsPageMeta {
        page_id: "datetime",
        category_tr: "Bağlantı ve Zaman",
        category_en: "Connectivity & Time",
        title_tr: "Tarih ve Saat",
        title_en: "Date & Time",
        icon_name: "preferences-system-time-symbolic",
        badge_top_hex: "#f59e0b",
        badge_bottom_hex: "#ea580c",
    },
    // Sistem / System
    SettingsPageMeta {
        page_id: "perf",
        category_tr: "Sistem",
        category_en: "System",
        title_tr: "Performans",
        title_en: "Performance",
        icon_name: "power-profile-performance-symbolic",
        badge_top_hex: "#a855f7",
        badge_bottom_hex: "#7e22ce",
    },
    SettingsPageMeta {
        page_id: "power",
        category_tr: "Sistem",
        category_en: "System",
        title_tr: "Güç ve Pil",
        title_en: "Power & Battery",
        icon_name: "battery-good-symbolic",
        badge_top_hex: "#34d399",
        badge_bottom_hex: "#059669",
    },
    SettingsPageMeta {
        page_id: "health",
        category_tr: "Sistem",
        category_en: "System",
        title_tr: "Sistem sağlığı",
        title_en: "System health",
        icon_name: "security-high-symbolic",
        badge_top_hex: "#22c55e",
        badge_bottom_hex: "#15803d",
    },
    SettingsPageMeta {
        page_id: "omnibar",
        category_tr: "Sistem",
        category_en: "System",
        title_tr: "Omnibar",
        title_en: "Omnibar",
        icon_name: "system-search-symbolic",
        badge_top_hex: "#06b6d4",
        badge_bottom_hex: "#0e7490",
    },
    SettingsPageMeta {
        page_id: "magic-pointer",
        category_tr: "Sistem",
        category_en: "System",
        title_tr: "Circle to Search",
        title_en: "Circle to Search",
        icon_name: "edit-find-symbolic",
        badge_top_hex: "#f472b6",
        badge_bottom_hex: "#db2777",
    },
    SettingsPageMeta {
        page_id: "hud",
        category_tr: "Sistem",
        category_en: "System",
        title_tr: "Kısayollar",
        title_en: "Shortcuts",
        icon_name: "input-keyboard-symbolic",
        badge_top_hex: "#94a3b8",
        badge_bottom_hex: "#475569",
    },
    SettingsPageMeta {
        page_id: "about",
        category_tr: "Sistem",
        category_en: "System",
        title_tr: "Hakkında",
        title_en: "About",
        icon_name: "help-about-symbolic",
        badge_top_hex: "#38bdf8",
        badge_bottom_hex: "#2563eb",
    },
];

pub fn page_meta(page_id: &str) -> &'static SettingsPageMeta {
    ALL_SETTINGS_PAGES
        .iter()
        .find(|m| m.page_id == page_id)
        .unwrap_or(&ALL_SETTINGS_PAGES[0])
}

/// Attempts to map a raw page title passed into legacy `build_page_header`
/// back to its canonical `SettingsPageMeta` so every tab receives a matching
/// ColorOS 17 squircle icon badge automatically.
pub fn find_page_meta_by_title(title: &str) -> Option<&'static SettingsPageMeta> {
    let needle = fold_tr_ascii(title.trim());
    let alias_id = match needle.as_str() {
        "wi-fi ve ag" | "wi-fi & network" => Some("wifi"),
        "kisayol merkezi" | "keyboard shortcuts center" => Some("hud"),
        _ => None,
    };
    if let Some(pid) = alias_id {
        return ALL_SETTINGS_PAGES.iter().find(|m| m.page_id == pid);
    }
    ALL_SETTINGS_PAGES.iter().find(|m| {
        fold_tr_ascii(m.title_tr) == needle || fold_tr_ascii(m.title_en) == needle
    })
}

// ==============================================================================
// Bilingual Instant Search Index (Ctrl+K)
// ==============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchIndexItem {
    pub page_id: &'static str,
    pub title_tr: &'static str,
    pub title_en: &'static str,
    pub hint_tr: &'static str,
    pub hint_en: &'static str,
    pub keywords: &'static str,
}

impl SearchIndexItem {
    pub fn display_title(&self) -> &'static str {
        t(self.title_tr, self.title_en)
    }

    pub fn display_hint(&self) -> &'static str {
        t(self.hint_tr, self.hint_en)
    }
}

pub fn build_settings_search_index() -> Vec<SearchIndexItem> {
    vec![
        // Appearance / Personalization
        SearchIndexItem { page_id: "personalize", title_tr: "Kişiselleştirme", title_en: "Personalization", hint_tr: "Tema, cam bulanıklığı, dil ve vurgu", hint_en: "Theme, glass blur, language, and accent", keywords: "tema theme gorunum appearance kisellestirme personalize obsidian porcelain frosted" },
        SearchIndexItem { page_id: "personalize", title_tr: "Buzlu Cam & Bulanıklık", title_en: "Frosted Glass & Blur", hint_tr: "Niri GPU Kawase blur ve opaklık", hint_en: "Niri GPU Kawase blur and opacity", keywords: "cam glass blur bulaniklik kawase opaklik opacity seffaflik translucency" },
        SearchIndexItem { page_id: "personalize", title_tr: "Vurgu Rengi & Köşe Stili", title_en: "Accent Color & Radius", hint_tr: "Ember, mavi, zümrüt, köşe yarıçapı", hint_en: "Ember, sky, emerald, corner radius", keywords: "renk color accent vurgu kose radius yaricap squircle density yogunluk" },
        SearchIndexItem { page_id: "personalize", title_tr: "Arayüz Dili", title_en: "Interface Language", hint_tr: "Türkçe / English / Otomatik", hint_en: "Turkish / English / Auto", keywords: "dil language turkce english locale cevir" },
        SearchIndexItem { page_id: "personalize", title_tr: "İkon & İmleç Teması", title_en: "Icon & Cursor Theme", hint_tr: "Colloid, We10X, imleç boyutu", hint_en: "Colloid, We10X, cursor size", keywords: "ikon icon imlec cursor colloid we10x tema" },
        // SolarWallpaper
        SearchIndexItem { page_id: "solarwallpaper", title_tr: "SolarWallpaper", title_en: "SolarWallpaper", hint_tr: "Canlı shader ve video duvar kağıtları", hint_en: "Live shader and video wallpapers", keywords: "duvar kagidi wallpaper video shader canli live background" },
        // SDDM
        SearchIndexItem { page_id: "sddm", title_tr: "SDDM Özelleştirme", title_en: "SDDM Customization", hint_tr: "Giriş ekranı arka planı ve avatar", hint_en: "Login screen background and avatar", keywords: "sddm giris login avatar profil foto background" },
        // Display
        SearchIndexItem { page_id: "display", title_tr: "Ekran ve Monitörler", title_en: "Display & Monitors", hint_tr: "Çözünürlük, yenileme hızı, ölçek, VRR", hint_en: "Resolution, refresh rate, scale, VRR", keywords: "ekran display monitor cozunurluk resolution hz refresh vrr olcek scale dondurme rotate" },
        // Clock
        SearchIndexItem { page_id: "clock", title_tr: "Masaüstü Saati", title_en: "Desktop Clock", hint_tr: "Saat stili, renk ve konum", hint_en: "Clock style, color, and placement", keywords: "saat clock pixel widget masaustu" },
        // Taskbar
        SearchIndexItem { page_id: "taskbar", title_tr: "Görev Çubuğu", title_en: "Taskbar", hint_tr: "Konum, yükseklik, dock ve şeffaflık", hint_en: "Position, height, dock, and opacity", keywords: "gorev cubugu taskbar dock panel bar yukseklik" },
        // Shell
        SearchIndexItem { page_id: "shell", title_tr: "Masaüstü Kabuğu", title_en: "Desktop Shell", hint_tr: "SolarUI, Noctalia, Caelestia, We10X, end4", hint_en: "SolarUI, Noctalia, Caelestia, We10X, end4", keywords: "kabuk shell motor engine niri we10x end4 illogical solarnative" },
        // Caelestia
        SearchIndexItem { page_id: "caelestia", title_tr: "Caelestia", title_en: "Caelestia", hint_tr: "Caelestia düzeni ve duvar kağıdı", hint_en: "Caelestia layout and wallpaper", keywords: "caelestia quickshell layout duzen" },
        // Noctalia
        SearchIndexItem { page_id: "noctalia", title_tr: "Noctalia Bar", title_en: "Noctalia Bar", hint_tr: "Kontrol merkezi ve ses mikseri kısayolu", hint_en: "Control center and audio mixer launcher", keywords: "noctalia bar ust cubuk audio ses mikser kontrol merkezi" },
        // Lock & Motion
        SearchIndexItem { page_id: "lock_motion", title_tr: "Kilit ve Hareket", title_en: "Lock & Motion", hint_tr: "Kilit ekranı, animasyon hızı ve efektler", hint_en: "Lock screen, animation speed, and effects", keywords: "kilit lock ekran animasyon motion hareket transition gecis" },
        // Wi-Fi
        SearchIndexItem { page_id: "wifi", title_tr: "Wi-Fi ve Ağ", title_en: "Wi-Fi & Network", hint_tr: "Kablosuz ağlar, bağlantı ve IP durumu", hint_en: "Wireless networks, connection, and IP status", keywords: "wifi wi-fi ag network internet nmcli ip ethernet" },
        // Bluetooth
        SearchIndexItem { page_id: "bluetooth", title_tr: "Bluetooth", title_en: "Bluetooth", hint_tr: "Cihaz eşleştirme ve bağlantı yönetimi", hint_en: "Device pairing and connection management", keywords: "bluetooth kulaklik cihaz pair eslestir bt" },
        // Date & Time
        SearchIndexItem { page_id: "datetime", title_tr: "Tarih ve Saat", title_en: "Date & Time", hint_tr: "Saat dilimi, NTP senkronizasyonu ve 24s", hint_en: "Timezone, NTP sync, and 24-hour clock", keywords: "tarih date saat time timezone ntp saat dilimi 24" },
        // Performance
        SearchIndexItem { page_id: "perf", title_tr: "Performans", title_en: "Performance", hint_tr: "Legacy, Dengeli, Ultra donanım profili", hint_en: "Legacy, Balanced, Ultra hardware profile", keywords: "performans performance profile legacy balanced ultra cpu gpu hiz fps" },
        // Power & Battery
        SearchIndexItem { page_id: "power", title_tr: "Güç ve Pil", title_en: "Power & Battery", hint_tr: "Pil sağlığı, şarj sınırı ve termal mod", hint_en: "Battery health, charge limit, thermal mode", keywords: "guc power pil battery sarj charge termal fan thermal" },
        // Health
        SearchIndexItem { page_id: "health", title_tr: "Sistem Sağlığı", title_en: "System Health", hint_tr: "Donma koruması, USB kurtarma, güvenlik", hint_en: "Freeze guard, USB recovery, security", keywords: "saglik health guvenlik security usb kurtarma recovery freeze guard berp" },
        // Omnibar
        SearchIndexItem { page_id: "omnibar", title_tr: "Omnibar ve Yapay Zeka", title_en: "Omnibar & AI", hint_tr: "Yoldaş karakteri, AI sağlayıcı ve görünüm", hint_en: "Companion character, AI provider, appearance", keywords: "omnibar ai yapay zeka ollama karakter companion persephone stolas" },
        // Magic Pointer
        SearchIndexItem { page_id: "magic-pointer", title_tr: "Circle to Search", title_en: "Circle to Search", hint_tr: "Magic Pointer kısayolu ve gizlilik", hint_en: "Magic Pointer shortcut and privacy", keywords: "circle search magic pointer ara gizlilik privacy ekran sec" },
        // Shortcuts
        SearchIndexItem { page_id: "hud", title_tr: "Klavye Kısayolları", title_en: "Keyboard Shortcuts", hint_tr: "Niri ve SolarUI tuş kombinasyonları", hint_en: "Niri and SolarUI key bindings", keywords: "kisayol shortcut keybind tus klavye hud" },
        // About
        SearchIndexItem { page_id: "about", title_tr: "Hakkında", title_en: "About", hint_tr: "Blaze SolarEvolution sürümü, çekirdek ve lisans", hint_en: "Blaze SolarEvolution version, kernel, license", keywords: "hakkinda about surum version kernel cekirdek lisans license blaze" },
    ]
}

fn fold_tr_ascii(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'ı' | 'İ' | 'I' => 'i',
            'ş' | 'Ş' => 's',
            'ğ' | 'Ğ' => 'g',
            'ü' | 'Ü' => 'u',
            'ö' | 'Ö' => 'o',
            'ç' | 'Ç' => 'c',
            other => other.to_ascii_lowercase(),
        })
        .collect()
}

pub fn filter_search_items<'a>(
    index: &'a [SearchIndexItem],
    query: &str,
    max_results: usize,
) -> Vec<&'a SearchIndexItem> {
    let q = fold_tr_ascii(query.trim());
    if q.is_empty() {
        return index
            .iter()
            .take(max_results.min(8))
            .collect();
    }

    let mut scored: Vec<(u8, usize, &'a SearchIndexItem)> = Vec::new();
    for (idx, item) in index.iter().enumerate() {
        let t_tr = fold_tr_ascii(item.title_tr);
        let t_en = fold_tr_ascii(item.title_en);
        let h_tr = fold_tr_ascii(item.hint_tr);
        let h_en = fold_tr_ascii(item.hint_en);
        let kw = fold_tr_ascii(item.keywords);
        let score = if t_tr.starts_with(&q) || t_en.starts_with(&q) {
            0
        } else if t_tr.contains(&q) || t_en.contains(&q) {
            1
        } else if kw.contains(&q) {
            2
        } else if h_tr.contains(&q) || h_en.contains(&q) {
            3
        } else {
            continue;
        };
        scored.push((score, idx, item));
    }
    scored.sort_by_key(|(s, idx, _)| (*s, *idx));
    scored
        .into_iter()
        .take(max_results)
        .map(|(_, _, it)| it)
        .collect()
}

// ==============================================================================
// Cairo Visual Primitives (Squircle Badges, Hover Spotlight, Concentric Rings)
// ==============================================================================

pub fn draw_rounded_rect_cairo(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI * 0.5, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI * 0.5);
    cr.arc(x + r, y + h - r, r, PI * 0.5, PI);
    cr.arc(x + r, y + r, r, PI, PI * 1.5);
    cr.close_path();
}

/// ColorOS 17-inspired vivid squircle icon badge with vertical gradient,
/// subtle inner top specular highlight, and crisp centered white symbolic icon.
pub fn build_squircle_badge(
    icon_name: &str,
    top_hex: &str,
    bottom_hex: &str,
    size: i32,
) -> Overlay {
    let overlay = Overlay::new();
    overlay.set_size_request(size, size);
    overlay.set_halign(Align::Center);
    overlay.set_valign(Align::Center);
    overlay.set_can_target(false);

    let (tr, tg, tb) = hex_to_rgb(top_hex);
    let (br, bg, bb) = hex_to_rgb(bottom_hex);
    let bg_area = DrawingArea::new();
    bg_area.set_content_width(size);
    bg_area.set_content_height(size);
    bg_area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let r = (wf.min(hf) * 0.28).max(5.0);

        draw_rounded_rect_cairo(cr, 0.5, 0.5, wf - 1.0, hf - 1.0, r);
        let grad = cairo::LinearGradient::new(0.0, 0.0, 0.0, hf);
        grad.add_color_stop_rgba(0.0, tr as f64 / 255.0, tg as f64 / 255.0, tb as f64 / 255.0, 1.0);
        grad.add_color_stop_rgba(1.0, br as f64 / 255.0, bg as f64 / 255.0, bb as f64 / 255.0, 1.0);
        let _ = cr.set_source(&grad);
        let _ = cr.fill();

        // Top-edge luminous glass specular rim
        draw_rounded_rect_cairo(cr, 1.0, 1.0, wf - 2.0, hf - 2.0, (r - 0.5).max(3.0));
        let rim = cairo::LinearGradient::new(0.0, 0.0, 0.0, hf * 0.55);
        rim.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.42);
        rim.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);
        cr.set_line_width(1.0);
        let _ = cr.set_source(&rim);
        let _ = cr.stroke();
    });
    overlay.set_child(Some(&bg_area));

    let img = Image::from_icon_name(icon_name);
    let icon_px = ((size as f64) * 0.56).round().clamp(12.0, 26.0) as i32;
    img.set_pixel_size(icon_px);
    img.add_css_class("sd-badge-glyph");
    img.set_halign(Align::Center);
    img.set_valign(Align::Center);
    overlay.add_overlay(&img);

    overlay
}

/// OriginOS 6 clean borderless page header paired with the page's ColorOS 17 squircle badge.
pub fn build_page_hero_header(page_id: &str, title: &str, subtitle: &str) -> GtkBox {
    let meta = page_meta(page_id);
    let row = GtkBox::new(Orientation::Horizontal, 14);
    row.add_css_class("settings-page-header");
    row.set_valign(Align::Center);

    let badge = build_squircle_badge(
        meta.icon_name,
        meta.badge_top_hex,
        meta.badge_bottom_hex,
        42,
    );
    badge.set_valign(Align::Center);
    row.append(&badge);

    let text_col = GtkBox::new(Orientation::Vertical, 2);
    text_col.set_hexpand(true);
    text_col.set_valign(Align::Center);

    let t_lbl = Label::new(Some(title));
    t_lbl.add_css_class("settings-page-title");
    t_lbl.set_halign(Align::Start);
    text_col.append(&t_lbl);

    if !subtitle.trim().is_empty() {
        let s_lbl = Label::new(Some(subtitle));
        s_lbl.add_css_class("settings-page-subtitle");
        s_lbl.set_wrap(true);
        s_lbl.set_xalign(0.0);
        s_lbl.set_halign(Align::Start);
        text_col.append(&s_lbl);
    }

    row.append(&text_col);
    row
}

/// Wraps a widget with ColorOS 17's subtle Touch-Sensitive radial hover spotlight.
/// Checks `reduced_motion` live so toggling `PerformanceProfile::Legacy` disables
/// spotlight rendering immediately with zero restart.
pub fn attach_radial_hover_glow(
    widget: &impl IsA<gtk4::Widget>,
    accent_rgb: (u8, u8, u8),
    corner_radius: f64,
    reduced_motion: Rc<Cell<bool>>,
) -> Overlay {
    let overlay = Overlay::new();
    overlay.set_child(Some(widget));

    let glow = DrawingArea::new();
    glow.set_can_target(false);
    glow.set_hexpand(true);
    glow.set_vexpand(true);

    let ptr_state = Rc::new(RefCell::new((0.0_f64, 0.0_f64, false)));
    {
        let st = ptr_state.clone();
        let rm = reduced_motion.clone();
        let (ar, ag, ab) = accent_rgb;
        glow.set_draw_func(move |_, cr, w, h| {
            if rm.get() {
                return;
            }
            let (px, py, active) = *st.borrow();
            if !active {
                return;
            }
            let radius = (w.max(h) as f64 * 0.42).clamp(90.0, 260.0);
            let grad = cairo::RadialGradient::new(px, py, 4.0, px, py, radius);
            grad.add_color_stop_rgba(
                0.0,
                ar as f64 / 255.0,
                ag as f64 / 255.0,
                ab as f64 / 255.0,
                0.14,
            );
            grad.add_color_stop_rgba(
                0.55,
                ar as f64 / 255.0,
                ag as f64 / 255.0,
                ab as f64 / 255.0,
                0.04,
            );
            grad.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.0);
            draw_rounded_rect_cairo(cr, 0.0, 0.0, w as f64, h as f64, corner_radius);
            let _ = cr.set_source(&grad);
            let _ = cr.fill();
        });
    }

    let motion = gtk4::EventControllerMotion::new();
    {
        let st = ptr_state.clone();
        let g = glow.clone();
        let rm = reduced_motion.clone();
        motion.connect_enter(move |_, x, y| {
            if rm.get() {
                return;
            }
            *st.borrow_mut() = (x, y, true);
            g.queue_draw();
        });
    }
    {
        let st = ptr_state.clone();
        let g = glow.clone();
        let rm = reduced_motion;
        motion.connect_motion(move |_, x, y| {
            if rm.get() {
                if st.borrow().2 {
                    st.borrow_mut().2 = false;
                    g.queue_draw();
                }
                return;
            }
            *st.borrow_mut() = (x, y, true);
            g.queue_draw();
        });
    }
    {
        let st = ptr_state;
        let g = glow.clone();
        motion.connect_leave(move |_| {
            st.borrow_mut().2 = false;
            g.queue_draw();
        });
    }
    overlay.add_controller(motion);
    overlay.add_overlay(&glow);
    overlay
}

// ==============================================================================
// Concept C Hero Bento Row (System Identity + Storage Bar + Concentric Rings)
// ==============================================================================

/// Builds the Konsept C top bento row for Personalization & About pages using
/// strictly real system data (`/etc/os-release`, `statvfs("/")`, `/proc/meminfo`,
/// `/proc/loadavg`). Returns the row plus a lightweight refresh callback synced
/// to live theme/profile changes.
pub fn build_system_hero_row(
    logo_widget: Image,
    reduced_motion: Rc<Cell<bool>>,
) -> (GtkBox, Rc<dyn Fn()>) {
    let row = GtkBox::new(Orientation::Horizontal, 14);
    row.add_css_class("sd-hero-row");
    row.set_homogeneous(false);

    let cfg = SolarConfig::load();
    let app_cfg = cfg.effective_appearance();
    let tk = resolve_theme_tokens(&app_cfg);
    let os_ver = read_blaze_os_version();
    let base_label = read_blaze_os_base_label();
    let storage = read_root_storage_stats();
    let mem = read_memory_stats();
    let load = read_load_stats();

    let live_accent: Rc<Cell<(u8, u8, u8)>> = Rc::new(Cell::new(tk.accent_rgb));
    let live_light: Rc<Cell<bool>> = Rc::new(Cell::new(tk.is_light));

    // ── Left Card: Blaze SolarEvolution Identity & Root Storage Bar ──
    let id_card = GtkBox::new(Orientation::Vertical, 14);
    id_card.add_css_class("sd-hero-card");
    id_card.set_hexpand(true);

    let id_top = GtkBox::new(Orientation::Horizontal, 14);
    id_top.set_valign(Align::Center);

    let logo_wrap = Overlay::new();
    logo_wrap.set_size_request(56, 56);
    let logo_glow = DrawingArea::new();
    logo_glow.set_content_width(56);
    logo_glow.set_content_height(56);
    {
        let la = live_accent.clone();
        logo_glow.set_draw_func(move |_, cr, w, h| {
            let (ar, ag, ab) = la.get();
            let wf = w as f64;
            let hf = h as f64;
            let rg = cairo::RadialGradient::new(wf * 0.5, hf * 0.5, 4.0, wf * 0.5, hf * 0.5, wf * 0.52);
            rg.add_color_stop_rgba(0.0, ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.34);
            rg.add_color_stop_rgba(1.0, ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.0);
            let _ = cr.set_source(&rg);
            let _ = cr.paint();

            draw_rounded_rect_cairo(cr, 1.0, 1.0, wf - 2.0, hf - 2.0, 16.0);
            cr.set_source_rgba(ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.14);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.36);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        });
    }
    logo_wrap.set_child(Some(&logo_glow));
    logo_widget.set_halign(Align::Center);
    logo_widget.set_valign(Align::Center);
    logo_wrap.add_overlay(&logo_widget);
    id_top.append(&logo_wrap);

    let id_titles = GtkBox::new(Orientation::Vertical, 4);
    id_titles.set_hexpand(true);
    id_titles.set_valign(Align::Center);

    let h_title = Label::new(Some(&format!("Blaze SolarEvolution {}", os_ver)));
    h_title.add_css_class("sd-hero-title");
    h_title.set_halign(Align::Start);
    h_title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    id_titles.append(&h_title);

    let badge_row = GtkBox::new(Orientation::Horizontal, 8);
    let ver_pill = Label::new(Some(&base_label));
    ver_pill.add_css_class("sd-hero-pill");
    badge_row.append(&ver_pill);

    let preset_pill = Label::new(Some(app_cfg.preset.display_name()));
    preset_pill.add_css_class("sd-hero-pill-muted");
    badge_row.append(&preset_pill);
    id_titles.append(&badge_row);
    id_top.append(&id_titles);
    id_card.append(&id_top);

    // Storage bar
    let (stor_ratio, stor_text) = match storage {
        Some((used, total)) => (
            (used as f64 / total as f64).clamp(0.0, 1.0),
            format!("{} / {}", format_gb_tabular(used), format_gb_tabular(total)),
        ),
        None => (0.0, "—".to_string()),
    };

    let stor_hdr = GtkBox::new(Orientation::Horizontal, 8);
    let s_lbl = Label::new(Some(t("Depolama (/)", "Storage (/)")));
    s_lbl.add_css_class("settings-meta");
    s_lbl.set_hexpand(true);
    s_lbl.set_halign(Align::Start);
    let s_val = Label::new(Some(&stor_text));
    s_val.add_css_class("sd-metric-mono");
    s_val.set_halign(Align::End);
    stor_hdr.append(&s_lbl);
    stor_hdr.append(&s_val);
    id_card.append(&stor_hdr);

    let stor_bar = DrawingArea::new();
    stor_bar.set_content_height(8);
    stor_bar.set_hexpand(true);
    {
        let la = live_accent.clone();
        let ll = live_light.clone();
        stor_bar.set_draw_func(move |_, cr, w, h| {
            let (ar, ag, ab) = la.get();
            let is_light = ll.get();
            let wf = w as f64;
            let hf = h as f64;
            let r = hf * 0.5;
            draw_rounded_rect_cairo(cr, 0.0, 0.0, wf, hf, r);
            if is_light {
                cr.set_source_rgba(15.0 / 255.0, 23.0 / 255.0, 42.0 / 255.0, 0.10);
            } else {
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.10);
            }
            let _ = cr.fill();

            if stor_ratio > 0.01 {
                let fw = (wf * stor_ratio).max(hf);
                draw_rounded_rect_cairo(cr, 0.0, 0.0, fw, hf, r);
                let grad = cairo::LinearGradient::new(0.0, 0.0, fw, 0.0);
                grad.add_color_stop_rgba(0.0, ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.96);
                grad.add_color_stop_rgba(1.0, 0.98, 0.58, 0.24, 0.92);
                let _ = cr.set_source(&grad);
                let _ = cr.fill();
            }
        });
    }
    id_card.append(&stor_bar);

    let id_overlay = attach_radial_hover_glow(
        &id_card,
        tk.accent_rgb,
        tk.radius_card as f64,
        reduced_motion.clone(),
    );
    id_overlay.set_hexpand(true);
    row.append(&id_overlay);

    // ── Right Card: OriginOS 6 Concentric Ring System Gauge ──
    let gauge_card = GtkBox::new(Orientation::Horizontal, 16);
    gauge_card.add_css_class("sd-hero-card");
    gauge_card.set_valign(Align::Fill);
    gauge_card.set_size_request(280, -1);

    let (ram_ratio, ram_text) = match mem {
        Some((used, total)) => (
            (used as f64 / total as f64).clamp(0.0, 1.0),
            format!("{} / {}", format_gb_tabular(used), format_gb_tabular(total)),
        ),
        None => (0.0, "—".to_string()),
    };
    let (load_ratio, load_text) = match load {
        Some((l1, ratio)) => (ratio, format!("{:.2}", l1)),
        None => (0.0, "—".to_string()),
    };

    let rings = DrawingArea::new();
    rings.set_content_width(76);
    rings.set_content_height(76);
    rings.set_valign(Align::Center);
    {
        let la = live_accent.clone();
        let ll = live_light.clone();
        rings.set_draw_func(move |_, cr, w, h| {
            let (ar, ag, ab) = la.get();
            let is_light = ll.get();
            let cx = w as f64 * 0.5;
            let cy = h as f64 * 0.5;
            let lw = 6.5;
            let track_a = if is_light { 0.10 } else { 0.13 };
            let specs = [
                (32.0, ram_ratio, (ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0)),
                (22.0, load_ratio, (0.22, 0.74, 0.97)),
                (12.0, stor_ratio, (0.20, 0.83, 0.60)),
            ];
            cr.set_line_width(lw);
            cr.set_line_cap(cairo::LineCap::Round);
            for (rad, frac, (cr_r, cr_g, cr_b)) in specs {
                cr.new_path();
                cr.arc(cx, cy, rad, 0.0, 2.0 * PI);
                if is_light {
                    cr.set_source_rgba(15.0 / 255.0, 23.0 / 255.0, 42.0 / 255.0, track_a);
                } else {
                    cr.set_source_rgba(1.0, 1.0, 1.0, track_a);
                }
                let _ = cr.stroke();

                if frac > 0.01 {
                    let start = -PI * 0.5;
                    let end = start + (2.0 * PI * frac.clamp(0.02, 1.0));
                    cr.new_path();
                    cr.arc(cx, cy, rad, start, end);
                    cr.set_source_rgba(cr_r, cr_g, cr_b, 0.95);
                    let _ = cr.stroke();
                }
            }
        });
    }
    gauge_card.append(&rings);

    let metrics_col = GtkBox::new(Orientation::Vertical, 6);
    metrics_col.set_valign(Align::Center);
    metrics_col.set_hexpand(true);

    let add_metric = |label_txt: &str, val_txt: &str, bar_cls: &str| -> Label {
        let m_row = GtkBox::new(Orientation::Horizontal, 8);
        let pill = GtkBox::new(Orientation::Horizontal, 0);
        pill.add_css_class("sd-ring-dot");
        pill.add_css_class(bar_cls);
        pill.set_valign(Align::Center);
        m_row.append(&pill);

        let k = Label::new(Some(label_txt));
        k.add_css_class("settings-meta");
        k.set_halign(Align::Start);
        k.set_hexpand(true);
        m_row.append(&k);

        let v = Label::new(Some(val_txt));
        v.add_css_class("sd-metric-mono");
        v.set_halign(Align::End);
        m_row.append(&v);
        metrics_col.append(&m_row);
        v
    };

    let _ = add_metric("RAM", &ram_text, "sd-ring-accent");
    let _ = add_metric(t("Yük", "Load"), &load_text, "sd-ring-sky");
    let tier_label = match cfg.performance.profile {
        PerformanceProfile::Legacy => "Legacy",
        PerformanceProfile::Balanced => t("Dengeli", "Balanced"),
        PerformanceProfile::Ultra => "Ultra",
    };
    let tier_val_lbl = add_metric(t("Profil", "Profile"), tier_label, "sd-ring-emerald");

    gauge_card.append(&metrics_col);
    let gauge_overlay = attach_radial_hover_glow(
        &gauge_card,
        tk.accent_rgb,
        tk.radius_card as f64,
        reduced_motion,
    );
    row.append(&gauge_overlay);

    let preset_pill_w = preset_pill.downgrade();
    let tier_val_w = tier_val_lbl.downgrade();
    let logo_glow_w = logo_glow.downgrade();
    let stor_bar_w = stor_bar.downgrade();
    let rings_w = rings.downgrade();
    let refresh_fn: Rc<dyn Fn()> = Rc::new(move || {
        let fresh = SolarConfig::load();
        let eff = fresh.effective_appearance();
        let fresh_tk = resolve_theme_tokens(&eff);
        live_accent.set(fresh_tk.accent_rgb);
        live_light.set(fresh_tk.is_light);
        if let Some(p) = preset_pill_w.upgrade() {
            p.set_text(eff.preset.display_name());
        }
        if let Some(tv) = tier_val_w.upgrade() {
            let lbl = match fresh.performance.profile {
                PerformanceProfile::Legacy => "Legacy",
                PerformanceProfile::Balanced => t("Dengeli", "Balanced"),
                PerformanceProfile::Ultra => "Ultra",
            };
            tv.set_text(lbl);
        }
        if let Some(lg) = logo_glow_w.upgrade() {
            lg.queue_draw();
        }
        if let Some(sb) = stor_bar_w.upgrade() {
            sb.queue_draw();
        }
        if let Some(rg) = rings_w.upgrade() {
            rg.queue_draw();
        }
    });

    (row, refresh_fn)
}

// ==============================================================================
// Topbar Quick Theme Mode Segment (Dark | Glass | Light)
// ==============================================================================

pub fn build_quick_mode_segment(
    live_theme: LiveLivingFlowTheme,
    fluid_cloud: FluidCloud,
    on_mode_changed: Option<Rc<dyn Fn(BlazeThemePreset)>>,
) -> (GtkBox, Rc<dyn Fn(BlazeThemePreset)>) {
    let seg = GtkBox::new(Orientation::Horizontal, 2);
    seg.add_css_class("sd-mode-seg");
    seg.set_valign(Align::Center);

    let init_mode = quick_mode_for_preset(SolarConfig::load().effective_appearance().preset);
    let modes = [
        (QuickThemeMode::Dark, t("Koyu", "Dark")),
        (QuickThemeMode::Glass, t("Cam", "Glass")),
        (QuickThemeMode::Light, t("Açık", "Light")),
    ];

    let buttons: Rc<RefCell<Vec<(QuickThemeMode, Button)>>> = Rc::new(RefCell::new(Vec::new()));
    for (mode, label_txt) in modes {
        let btn = Button::with_label(label_txt);
        btn.add_css_class("sd-mode-pill");
        if mode == init_mode {
            btn.add_css_class("active");
        }
        buttons.borrow_mut().push((mode, btn.clone()));
        seg.append(&btn);
    }

    let btns_sync = buttons.clone();
    let sync_active_fn: Rc<dyn Fn(BlazeThemePreset)> = Rc::new(move |preset: BlazeThemePreset| {
        let target_mode = quick_mode_for_preset(preset);
        for (m, b) in btns_sync.borrow().iter() {
            if *m == target_mode {
                b.add_css_class("active");
            } else {
                b.remove_css_class("active");
            }
        }
    });

    let sync_for_click = sync_active_fn.clone();
    for (mode, btn) in buttons.borrow().iter() {
        let chosen_mode = *mode;
        let theme_ref = live_theme.clone();
        let cloud_ref = fluid_cloud.clone();
        let cb_ref = on_mode_changed.clone();
        let sync_c = sync_for_click.clone();
        btn.connect_clicked(move |_| {
            let mut full = SolarConfig::load();
            let mut app = full.effective_appearance();
            let next_preset = preset_for_quick_mode(chosen_mode, app.preset);
            if app.preset != next_preset {
                app.preset = next_preset;
                full.set_appearance(app);
                if let Err(err) = full.save() {
                    cloud_ref.pulse(
                        &format!("{}: {}", t("Kaydedilemedi", "Save failed"), err),
                        FluidCloudTone::Danger,
                        false,
                    );
                    return;
                }
                let eff = full.effective_appearance();
                theme_ref.apply(&eff);
                crate::appearance_sync::sync_system_appearance(&full);
                cloud_ref.pulse(eff.preset.display_name(), FluidCloudTone::Success, false);
                sync_c(eff.preset);
                if let Some(ref cb) = cb_ref {
                    cb(eff.preset);
                }
            } else {
                sync_c(app.preset);
            }
        });
    }

    (seg, sync_active_fn)
}

// ==============================================================================
// Settings Topbar + Floating Ctrl+K Live Search Overlay + History Bar
// ==============================================================================

pub struct SettingsTopbarBundle {
    pub topbar: WindowHandle,
    pub search_entry: Entry,
    pub search_revealer: Revealer,
    pub sync_quick_mode: Rc<dyn Fn(BlazeThemePreset)>,
    pub dismiss_search: Rc<dyn Fn() -> bool>,
    pub open_search: Rc<dyn Fn()>,
}

pub fn build_settings_topbar(
    window: &Window,
    title_text: &str,
    fluid_cloud: &FluidCloud,
    live_theme: LiveLivingFlowTheme,
    reduced_motion: Rc<Cell<bool>>,
    on_close: Box<dyn Fn()>,
    on_navigate: Rc<dyn Fn(&str)>,
    on_mode_changed: Option<Rc<dyn Fn(BlazeThemePreset)>>,
) -> SettingsTopbarBundle {
    let handle = WindowHandle::new();
    let bar = GtkBox::new(Orientation::Horizontal, 12);
    bar.add_css_class("lf-topbar");

    // Left: Emblem + Compact Title
    let brand = GtkBox::new(Orientation::Horizontal, 10);
    brand.set_valign(Align::Center);
    let emblem = Image::from_icon_name("preferences-system-symbolic");
    emblem.add_css_class("lf-topbar-icon");
    brand.append(&emblem);

    let t_lbl = Label::new(Some(title_text));
    t_lbl.add_css_class("lf-topbar-title");
    t_lbl.set_halign(Align::Start);
    brand.append(&t_lbl);
    bar.append(&brand);

    // Center: Sleek Pill Search Entry with Ctrl+K Keycap Hint
    let search_wrap = GtkBox::new(Orientation::Horizontal, 6);
    search_wrap.add_css_class("sd-search-pill");
    search_wrap.set_hexpand(true);
    search_wrap.set_halign(Align::Center);
    search_wrap.set_valign(Align::Center);
    search_wrap.set_size_request(240, -1);

    let s_icon = Image::from_icon_name("system-search-symbolic");
    s_icon.add_css_class("sd-search-icon");
    search_wrap.append(&s_icon);

    let search_entry = Entry::new();
    search_entry.add_css_class("sd-search-entry");
    search_entry.set_placeholder_text(Some(t("Ayarlarda ara...", "Search settings...")));
    search_entry.set_hexpand(true);
    search_entry.set_has_frame(false);
    search_wrap.append(&search_entry);

    let kbd_hint = Label::new(Some("Ctrl+K"));
    kbd_hint.add_css_class("lf-keycap");
    kbd_hint.set_valign(Align::Center);
    search_wrap.append(&kbd_hint);

    bar.append(&search_wrap);

    // Right: Status Pill + Quick Mode Segment + Window Controls
    bar.append(fluid_cloud.widget());
    let (mode_seg, sync_quick_mode) =
        build_quick_mode_segment(live_theme, fluid_cloud.clone(), on_mode_changed);
    bar.append(&mode_seg);

    let controls = GtkBox::new(Orientation::Horizontal, 4);
    controls.set_valign(Align::Center);

    let icon_theme = gdk::Display::default().map(|d| gtk4::IconTheme::for_display(&d));
    let has_icon = |name: &str| {
        icon_theme
            .as_ref()
            .map(|th| th.has_icon(name))
            .unwrap_or(false)
    };

    let min_btn = if has_icon("window-minimize-symbolic") {
        Button::from_icon_name("window-minimize-symbolic")
    } else {
        Button::with_label("—")
    };
    min_btn.add_css_class("lf-win-btn");
    min_btn.set_tooltip_text(Some(t("Küçült", "Minimize")));
    let win_min = window.downgrade();
    min_btn.connect_clicked(move |_| {
        if let Some(w) = win_min.upgrade() {
            w.minimize();
        }
        let _ = std::process::Command::new("solar-shell")
            .arg("minimize")
            .spawn();
    });
    controls.append(&min_btn);

    let max_btn = if has_icon("window-maximize-symbolic") {
        Button::from_icon_name("window-maximize-symbolic")
    } else {
        Button::with_label("□")
    };
    max_btn.add_css_class("lf-win-btn");
    max_btn.set_tooltip_text(Some(t("Ekranı kapla", "Maximize")));
    let win_max = window.downgrade();
    max_btn.connect_clicked(move |_| {
        if let Some(w) = win_max.upgrade() {
            if w.is_maximized() {
                w.unmaximize();
            } else {
                w.maximize();
            }
        }
    });
    controls.append(&max_btn);

    let close_btn = if has_icon("window-close-symbolic") {
        Button::from_icon_name("window-close-symbolic")
    } else {
        Button::with_label("✕")
    };
    close_btn.add_css_class("lf-win-btn");
    close_btn.add_css_class("lf-win-close");
    close_btn.set_tooltip_text(Some(t("Kapat", "Close")));
    let win_close = window.downgrade();
    let on_close_rc = Rc::new(on_close);
    close_btn.connect_clicked(move |_| {
        on_close_rc();
        if let Some(w) = win_close.upgrade() {
            w.close();
        }
    });
    controls.append(&close_btn);

    bar.append(&controls);
    handle.set_child(Some(&bar));

    // Floating Frosted Glass Search Results Card (mounted in Overlay above split_box)
    let search_revealer = Revealer::new();
    let rm_init = reduced_motion.get();
    search_revealer.set_transition_type(if rm_init {
        RevealerTransitionType::None
    } else {
        RevealerTransitionType::Crossfade
    });
    search_revealer.set_transition_duration(if rm_init { 0 } else { 160 });
    search_revealer.set_halign(Align::Center);
    search_revealer.set_valign(Align::Start);
    search_revealer.set_margin_top(10);
    search_revealer.set_reveal_child(false);

    let card = GtkBox::new(Orientation::Vertical, 6);
    card.add_css_class("sd-search-popover");
    card.set_size_request(460, -1);

    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .max_content_height(340)
        .propagate_natural_height(true)
        .build();

    let search_results_box = GtkBox::new(Orientation::Vertical, 2);
    scroll.set_child(Some(&search_results_box));
    card.append(&scroll);
    search_revealer.set_child(Some(&card));

    let index = Rc::new(build_settings_search_index());
    let active_idx = Rc::new(Cell::new(0usize));
    let suppress_change = Rc::new(Cell::new(false));
    let dismiss_gen = Rc::new(Cell::new(0u64));
    let pointer_in_popover = Rc::new(Cell::new(false));
    let armed_by_user = Rc::new(Cell::new(false));
    let current_matches: Rc<RefCell<Vec<(&'static str, Button)>>> =
        Rc::new(RefCell::new(Vec::new()));

    // Track pointer hover inside the popover so scrollbar interaction cancels auto-dismiss
    {
        let pop_motion = gtk4::EventControllerMotion::new();
        let pip_e = pointer_in_popover.clone();
        let dg_e = dismiss_gen.clone();
        pop_motion.connect_enter(move |_, _, _| {
            pip_e.set(true);
            dg_e.set(dg_e.get().wrapping_add(1));
        });
        let pip_l = pointer_in_popover.clone();
        pop_motion.connect_leave(move |_| {
            pip_l.set(false);
        });
        card.add_controller(pop_motion);
    }

    let dismiss_search: Rc<dyn Fn() -> bool> = {
        let rev = search_revealer.clone();
        let entry = search_entry.clone();
        let sup = suppress_change.clone();
        let dg = dismiss_gen.clone();
        Rc::new(move || {
            dg.set(dg.get().wrapping_add(1));
            if rev.reveals_child() || !entry.text().is_empty() {
                rev.set_reveal_child(false);
                sup.set(true);
                entry.set_text("");
                sup.set(false);
                true
            } else {
                false
            }
        })
    };

    let update_highlight = {
        let matches = current_matches.clone();
        let active = active_idx.clone();
        Rc::new(move |next_idx: usize| {
            let list = matches.borrow();
            if list.is_empty() {
                return;
            }
            let clamped = next_idx.min(list.len() - 1);
            active.set(clamped);
            for (i, (_, b)) in list.iter().enumerate() {
                if i == clamped {
                    b.add_css_class("active");
                } else {
                    b.remove_css_class("active");
                }
            }
        })
    };

    let populate_results = {
        let rbox = search_results_box.clone();
        let rev = search_revealer.clone();
        let dismiss_c = dismiss_search.clone();
        let idx_rc = index.clone();
        let matches = current_matches.clone();
        let active = active_idx.clone();
        let nav = on_navigate.clone();
        let hl = update_highlight.clone();
        Rc::new(move |q: &str| {
            while let Some(ch) = rbox.first_child() {
                rbox.remove(&ch);
            }
            matches.borrow_mut().clear();

            let found = filter_search_items(&idx_rc, q, 10);
            if found.is_empty() {
                let empty = Label::new(Some(t(
                    "Eşleşen ayar bulunamadı",
                    "No matching settings found",
                )));
                empty.add_css_class("settings-meta");
                empty.set_margin_top(12);
                empty.set_margin_bottom(12);
                rbox.append(&empty);
                rev.set_reveal_child(!q.trim().is_empty());
                return;
            }

            for (i, item) in found.iter().enumerate() {
                let meta = page_meta(item.page_id);
                let btn = Button::new();
                btn.add_css_class("sd-search-row");
                if i == 0 {
                    btn.add_css_class("active");
                }

                let hb = GtkBox::new(Orientation::Horizontal, 10);
                hb.append(&build_squircle_badge(
                    meta.icon_name,
                    meta.badge_top_hex,
                    meta.badge_bottom_hex,
                    26,
                ));

                let vb = GtkBox::new(Orientation::Vertical, 1);
                vb.set_hexpand(true);
                let tl = Label::new(Some(item.display_title()));
                tl.add_css_class("setting-label");
                tl.set_halign(Align::Start);
                let hl_lbl = Label::new(Some(item.display_hint()));
                hl_lbl.add_css_class("settings-meta");
                hl_lbl.set_halign(Align::Start);
                hl_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                vb.append(&tl);
                vb.append(&hl_lbl);
                hb.append(&vb);

                let cat_lbl = Label::new(Some(meta.category()));
                cat_lbl.add_css_class("sd-hero-pill-muted");
                cat_lbl.set_valign(Align::Center);
                hb.append(&cat_lbl);

                btn.set_child(Some(&hb));

                let pid = item.page_id;
                let nav_c = nav.clone();
                let dis_c = dismiss_c.clone();
                btn.connect_clicked(move |_| {
                    nav_c(pid);
                    // Defer clearing until after button click signal unwinds
                    let d_idle = dis_c.clone();
                    glib::idle_add_local_once(move || {
                        let _ = d_idle();
                    });
                });

                matches.borrow_mut().push((pid, btn.clone()));
                rbox.append(&btn);
            }
            active.set(0);
            hl(0);
            rev.set_reveal_child(true);
        })
    };

    {
        let pop = populate_results.clone();
        let sup = suppress_change.clone();
        let dg = dismiss_gen.clone();
        search_entry.connect_changed(move |e| {
            if sup.get() {
                return;
            }
            dg.set(dg.get().wrapping_add(1));
            let txt = e.text();
            pop(&txt);
        });
    }

    {
        let key_ctrl = gtk4::EventControllerKey::new();
        let matches = current_matches.clone();
        let active = active_idx.clone();
        let hl = update_highlight.clone();
        let rev = search_revealer.clone();
        let dis_c = dismiss_search.clone();
        let nav = on_navigate.clone();
        key_ctrl.connect_key_pressed(move |_, key, _, _| match key {
            gdk::Key::Down => {
                if rev.reveals_child() {
                    hl(active.get().saturating_add(1));
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
            gdk::Key::Up => {
                if rev.reveals_child() {
                    hl(active.get().saturating_sub(1));
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
            gdk::Key::Return | gdk::Key::KP_Enter => {
                if rev.reveals_child() {
                    let target = matches
                        .borrow()
                        .get(active.get())
                        .map(|(pid, _)| *pid);
                    if let Some(pid) = target {
                        nav(pid);
                        let _ = dis_c();
                        return glib::Propagation::Stop;
                    }
                }
                glib::Propagation::Proceed
            }
            gdk::Key::Escape => {
                if dis_c() {
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
            _ => glib::Propagation::Proceed,
        });
        search_entry.add_controller(key_ctrl);
    }

    // Cancelable focus-leave auto-dismiss (generation-guarded + popover hover aware)
    {
        let focus_ctrl = gtk4::EventControllerFocus::new();
        let rev_w = search_revealer.downgrade();
        let entry_w = search_entry.downgrade();
        let dg = dismiss_gen.clone();
        let pip = pointer_in_popover;
        focus_ctrl.connect_leave(move |_| {
            let next_gen = dg.get().wrapping_add(1);
            dg.set(next_gen);
            let dg_c = dg.clone();
            let pip_c = pip.clone();
            let rev_c = rev_w.clone();
            let entry_c = entry_w.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(180), move || {
                if dg_c.get() != next_gen || pip_c.get() {
                    return;
                }
                if entry_c.upgrade().is_some_and(|e| e.has_focus()) {
                    return;
                }
                if let Some(rev) = rev_c.upgrade() {
                    rev.set_reveal_child(false);
                }
            });
        });
        search_entry.add_controller(focus_ctrl);
    }

    // Open popover immediately when the user clicks the search field or invokes Ctrl+K.
    {
        let click = gtk4::GestureClick::new();
        let arm = armed_by_user.clone();
        let pop = populate_results.clone();
        let entry = search_entry.clone();
        click.connect_pressed(move |_, _, _, _| {
            arm.set(true);
            pop(&entry.text());
        });
        search_entry.add_controller(click);
    }

    let open_search: Rc<dyn Fn()> = {
        let arm = armed_by_user.clone();
        let pop = populate_results.clone();
        let entry = search_entry.clone();
        let dg = dismiss_gen.clone();
        Rc::new(move || {
            arm.set(true);
            dg.set(dg.get().wrapping_add(1));
            entry.grab_focus();
            entry.select_region(0, -1);
            pop(&entry.text());
        })
    };

    // Populate on focus only when armed by explicit user interaction (click or Ctrl+K),
    // preventing GTK initial auto-focus from popping the search card over the landing page.
    {
        let focus_ctrl = gtk4::EventControllerFocus::new();
        let pop = populate_results;
        let entry = search_entry.clone();
        let dg = dismiss_gen;
        let arm = armed_by_user;
        focus_ctrl.connect_enter(move |_| {
            dg.set(dg.get().wrapping_add(1));
            if arm.get() || !entry.text().is_empty() {
                pop(&entry.text());
            }
        });
        search_entry.add_controller(focus_ctrl);
    }

    SettingsTopbarBundle {
        topbar: handle,
        search_entry,
        search_revealer,
        sync_quick_mode,
        dismiss_search,
        open_search,
    }
}

/// Builds the subtle stage navigation strip (`←` `→` + `Category / Page` breadcrumb).
pub fn build_history_strip(
    initial_page_id: &str,
    on_back: Rc<dyn Fn()>,
    on_forward: Rc<dyn Fn()>,
) -> (GtkBox, Button, Button, Label, Label) {
    let strip = GtkBox::new(Orientation::Horizontal, 8);
    strip.add_css_class("sd-history-strip");
    strip.set_valign(Align::Center);

    let back_btn = Button::from_icon_name("go-previous-symbolic");
    back_btn.add_css_class("sd-hist-btn");
    back_btn.set_tooltip_text(Some(t("Geri (Alt+Sol)", "Back (Alt+Left)")));
    back_btn.set_sensitive(false);
    back_btn.connect_clicked(move |_| on_back());
    strip.append(&back_btn);

    let fwd_btn = Button::from_icon_name("go-next-symbolic");
    fwd_btn.add_css_class("sd-hist-btn");
    fwd_btn.set_tooltip_text(Some(t("İleri (Alt+Sağ)", "Forward (Alt+Right)")));
    fwd_btn.set_sensitive(false);
    fwd_btn.connect_clicked(move |_| on_forward());
    strip.append(&fwd_btn);

    let meta = page_meta(initial_page_id);
    let cat_lbl = Label::new(Some(meta.category()));
    cat_lbl.add_css_class("sd-crumb-cat");
    strip.append(&cat_lbl);

    let sep = Label::new(Some("/"));
    sep.add_css_class("sd-crumb-sep");
    strip.append(&sep);

    let page_lbl = Label::new(Some(meta.title()));
    page_lbl.add_css_class("sd-crumb-page");
    strip.append(&page_lbl);

    (strip, back_btn, fwd_btn, cat_lbl, page_lbl)
}

/// Extra CSS rules for the Next-Gen Settings shell (Concept C tokens).
pub fn generate_settings_design_css(cfg: &BlazeAppearanceConfig) -> String {
    let tk = resolve_theme_tokens(cfg);
    let r_card = tk.radius_card;
    let r_ctrl = tk.radius_control;
    let (ar, ag, ab) = tk.accent_rgb;
    let card_border = if tk.is_light && !tk.is_glass {
        "transparent".to_string()
    } else {
        tk.border_subtle.clone()
    };
    let search_bg = if tk.is_light {
        "rgba(15, 23, 42, 0.05)".to_string()
    } else {
        "rgba(255, 255, 255, 0.06)".to_string()
    };
    let pill_bg = if tk.is_light {
        "rgba(15, 23, 42, 0.06)".to_string()
    } else {
        "rgba(255, 255, 255, 0.08)".to_string()
    };

    format!(
        r#"
        .sd-badge-glyph {{
            color: #ffffff;
            -gtk-icon-shadow: 0 1px 2px rgba(0, 0, 0, 0.25);
        }}

        /* Topbar Pill Search */
        .sd-search-pill {{
            background-color: {search_bg};
            border: 1px solid {border_subtle};
            border-radius: 999px;
            padding: 2px 6px 2px 12px;
            min-height: 32px;
            box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.06);
            transition: background-color 180ms cubic-bezier(0.22, 1, 0.36, 1),
                        border-color 180ms cubic-bezier(0.22, 1, 0.36, 1),
                        box-shadow 180ms cubic-bezier(0.22, 1, 0.36, 1);
        }}

        .sd-search-pill:focus-within {{
            background-color: {input_bg};
            border-color: {accent_border};
            box-shadow: 0 0 0 3px rgba({ar}, {ag}, {ab}, 0.16);
        }}

        .sd-search-icon {{
            color: {tm};
            -gtk-icon-size: 14px;
        }}

        .sd-search-entry,
        .sd-search-entry > text {{
            background-color: transparent;
            background-image: none;
            border: none;
            box-shadow: none;
            padding: 2px 4px;
            min-height: 24px;
            font-size: 13px;
            color: {tp};
        }}

        .sd-search-entry:focus,
        .sd-search-entry:focus-within {{
            outline: none;
            box-shadow: none;
            border: none;
        }}

        .sd-search-popover {{
            background-color: {popover_bg};
            border: 1px solid {border_default};
            border-radius: {r_card}px;
            padding: 8px;
            box-shadow: {shadow_modal};
        }}

        .sd-search-row {{
            background-color: transparent;
            background-image: none;
            border: 1px solid transparent;
            border-radius: {r_ctrl}px;
            padding: 8px 10px;
            box-shadow: none;
            transition: background-color 140ms ease, border-color 140ms ease;
        }}

        .sd-search-row:hover,
        .sd-search-row.active {{
            background-color: {accent_soft};
            border-color: {accent_border};
        }}

        /* Topbar Dark | Glass | Light Quick Switch */
        .sd-mode-seg {{
            background-color: {pill_bg};
            border: 1px solid {border_subtle};
            border-radius: 999px;
            padding: 2px;
        }}

        .sd-mode-pill {{
            background-color: transparent;
            background-image: none;
            color: {ts};
            border: 1px solid transparent;
            border-radius: 999px;
            padding: 3px 10px;
            min-height: 24px;
            font-size: 12px;
            font-weight: 500;
            box-shadow: none;
            transition: background-color 160ms ease, color 160ms ease, border-color 160ms ease;
        }}

        .sd-mode-pill:hover {{
            color: {tp};
        }}

        .sd-mode-pill.active {{
            background-color: {raised_bg};
            color: {tp};
            border-color: {border_default};
            box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.14);
            font-weight: 600;
        }}

        /* History & Breadcrumb Strip */
        .sd-history-strip {{
            padding: 10px 24px 0px 24px;
        }}

        .sd-hist-btn {{
            background-color: {pill_bg};
            background-image: none;
            color: {ts};
            border: 1px solid {border_subtle};
            border-radius: 999px;
            min-width: 28px;
            min-height: 28px;
            padding: 0px;
            box-shadow: none;
            transition: background-color 150ms ease, color 150ms ease, border-color 150ms ease;
        }}

        .sd-hist-btn:hover:not(:disabled) {{
            background-color: {hover_bg};
            color: {tp};
            border-color: {border_default};
        }}

        .sd-crumb-cat {{
            color: {tm};
            font-size: 12.5px;
            font-weight: 500;
            margin-left: 4px;
        }}

        .sd-crumb-sep {{
            color: {tm};
            font-size: 12px;
            opacity: 0.65;
        }}

        .sd-crumb-page {{
            color: {tp};
            font-size: 12.5px;
            font-weight: 600;
        }}

        /* Concept C Hero Bento Row */
        .sd-hero-row {{
            margin-bottom: 14px;
        }}

        .sd-hero-card {{
            background-color: {surface_bg};
            border: 1px solid {card_border};
            border-radius: {r_card}px;
            padding: 18px 20px;
            box-shadow: {shadow_card};
            transition: border-color 180ms cubic-bezier(0.22, 1, 0.36, 1),
                        box-shadow 180ms cubic-bezier(0.22, 1, 0.36, 1);
        }}

        .sd-hero-card:hover {{
            border-color: {border_default};
            box-shadow: {shadow_card_hover};
        }}

        .sd-hero-title {{
            color: {tp};
            font-size: 17px;
            font-weight: 700;
            letter-spacing: -0.2px;
        }}

        .sd-hero-pill {{
            background-color: {accent_soft};
            color: {accent};
            border: 1px solid {accent_border};
            border-radius: 999px;
            padding: 2px 10px;
            font-size: 11.5px;
            font-weight: 600;
        }}

        .sd-hero-pill-muted {{
            background-color: {pill_bg};
            color: {ts};
            border: 1px solid {border_subtle};
            border-radius: 999px;
            padding: 2px 10px;
            font-size: 11.5px;
            font-weight: 500;
        }}

        .sd-metric-mono {{
            color: {tp};
            font-family: "JetBrains Mono", monospace;
            font-size: 12px;
            font-weight: 600;
            font-feature-settings: "tnum";
        }}

        .sd-ring-dot {{
            min-width: 4px;
            min-height: 12px;
            border-radius: 999px;
        }}

        .sd-ring-accent {{ background-color: {accent}; }}
        .sd-ring-sky {{ background-color: #38bdf8; }}
        .sd-ring-emerald {{ background-color: #34d399; }}

        .sd-version-chip {{
            color: {tm};
            font-family: "JetBrains Mono", monospace;
            font-size: 11px;
            font-feature-settings: "tnum";
        }}

        /* Active Theme Card Corner Checkmark */
        .sd-corner-check {{
            background-color: {accent};
            color: {accent_fg};
            border-radius: 999px;
            min-width: 20px;
            min-height: 20px;
            padding: 2px;
            box-shadow: 0 2px 6px rgba(0, 0, 0, 0.28);
        }}

        /* Circle to Search Tutorial Video Card (shared with legacy Settings) */
        .v2-tutorial-frame {{
            background-color: #09090b;
            border: 1px solid {card_border};
            border-radius: 15px;
            box-shadow: 0 8px 22px rgba(0, 0, 0, 0.28);
        }}
        .v2-tutorial-badge {{
            font-family: "JetBrains Mono", monospace;
            font-size: 9.5px;
            font-weight: 700;
            letter-spacing: 0.6px;
            color: #f5f5f5;
            background-color: rgba(8, 8, 10, 0.78);
            border: 1px solid rgba(255, 255, 255, 0.16);
            border-radius: 999px;
            padding: 3px 9px;
        }}
        button.v2-tutorial-ctrl-btn {{
            background-image: none;
            background-color: rgba(8, 8, 10, 0.76);
            border: 1px solid rgba(255, 255, 255, 0.20);
            border-radius: 999px;
            min-width: 28px;
            min-height: 28px;
            padding: 0;
            color: #f5f5f5;
        }}
        button.v2-tutorial-ctrl-btn:hover {{
            background-color: {accent};
            border-color: {accent};
            color: {accent_fg};
        }}
        .v2-tutorial-caption {{
            font-family: "JetBrains Mono", monospace;
            font-size: 10.5px;
            color: {ts};
        }}
        "#,
        search_bg = search_bg,
        pill_bg = pill_bg,
        tp = tk.text_primary,
        ts = tk.text_secondary,
        tm = tk.text_muted,
        input_bg = tk.input_bg,
        raised_bg = tk.raised_bg,
        hover_bg = tk.hover_bg,
        surface_bg = tk.surface_bg,
        popover_bg = tk.popover_bg,
        border_subtle = tk.border_subtle,
        border_default = tk.border_default,
        card_border = card_border,
        shadow_card = tk.shadow_card,
        shadow_card_hover = tk.shadow_card_hover,
        shadow_modal = tk.shadow_modal,
        accent = tk.accent_hex,
        accent_fg = tk.accent_fg,
        accent_soft = tk.accent_soft_bg,
        accent_border = tk.accent_border,
        ar = ar,
        ag = ag,
        ab = ab,
        r_card = r_card,
        r_ctrl = r_ctrl,
    )
}

// ==============================================================================
// Unit Tests
// ==============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_os_release_extracts_version_id_and_falls_back() {
        let sample = "NAME=\"BlazeOS\"\nVERSION_ID=\"5.16.0\"\nID=blazeos\n";
        assert_eq!(parse_os_release_version(sample).as_deref(), Some("5.16.0"));
        assert_eq!(parse_os_release_version("VERSION_ID=5.16.0\n").as_deref(), Some("5.16.0"));
        assert_eq!(parse_os_release_version("NAME=\"BlazeOS\"\n"), None);
        assert_eq!(DEFAULT_BLAZE_OS_VERSION, "5.16.0");
    }

    #[test]
    fn parse_meminfo_computes_used_and_total_bytes() {
        let sample = "MemTotal:       16384000 kB\nMemFree:         2000000 kB\nMemAvailable:    8192000 kB\n";
        let (used, total) = parse_meminfo_bytes(sample).unwrap();
        assert_eq!(total, 16_384_000 * 1024);
        assert_eq!(used, 8_192_000 * 1024);
        assert!(parse_meminfo_bytes("MemTotal: 0 kB\n").is_none());
        assert!(parse_meminfo_bytes("MemTotal: 16384000 kB\nMemFree: 1000 kB\n").is_none());
        assert_eq!(
            parse_os_release_base_label("PLATFORM_ID=\"platform:f45\"\nPRETTY_NAME=\"BlazeOS\"\n")
                .as_deref(),
            Some("Fedora 45")
        );
        assert_eq!(
            parse_os_release_base_label("PRETTY_NAME=\"BlazeOS Rawhide\"\n").as_deref(),
            Some("BlazeOS Rawhide")
        );
        assert!(format_gb_tabular(2 * 1024 * 1024 * 1024).ends_with("GiB"));
    }

    #[test]
    fn parse_loadavg_clamps_ratio_safely() {
        let (l1, r) = parse_loadavg_ratio("2.00 1.50 1.00 1/200 1234", 4).unwrap();
        assert!((l1 - 2.0).abs() < 1e-6);
        assert!((r - 0.5).abs() < 1e-6);
        let (_, r_high) = parse_loadavg_ratio("9.50 8.00 7.00 4/200 99", 4).unwrap();
        assert!((r_high - 1.0).abs() < 1e-6);
        assert!(parse_loadavg_ratio("-1.0 0 0", 4).is_none());
    }

    #[test]
    fn all_twenty_pages_have_squircle_meta_and_search_coverage() {
        assert_eq!(ALL_SETTINGS_PAGES.len(), 20);
        let index = build_settings_search_index();
        for meta in ALL_SETTINGS_PAGES {
            assert!(
                index.iter().any(|item| item.page_id == meta.page_id),
                "Missing search index entry for {}",
                meta.page_id
            );
            assert_eq!(find_page_meta_by_title(meta.title_tr).unwrap().page_id, meta.page_id);
            assert_eq!(find_page_meta_by_title(meta.title_en).unwrap().page_id, meta.page_id);
            assert!(meta.badge_top_hex.starts_with('#'));
            assert!(meta.badge_bottom_hex.starts_with('#'));
        }
        assert_eq!(find_page_meta_by_title("KİŞİSELLEŞTİRME").unwrap().page_id, "personalize");
    }

    #[test]
    fn search_filter_matches_turkish_folded_and_english_queries() {
        let idx = build_settings_search_index();
        let wifi = filter_search_items(&idx, "wi-fi", 5);
        assert_eq!(wifi[0].page_id, "wifi");

        let blur = filter_search_items(&idx, "bulanıklık", 5);
        assert!(blur.iter().any(|x| x.page_id == "personalize"));

        let tr_folded = filter_search_items(&idx, "guc", 5);
        assert!(tr_folded.iter().any(|x| x.page_id == "power"));

        let about = filter_search_items(&idx, "kernel", 5);
        assert!(about.iter().any(|x| x.page_id == "about"));

        assert!(filter_search_items(&idx, "zzznomatch999", 5).is_empty());
        assert_eq!(find_page_meta_by_title("Wi-Fi ve Ağ").unwrap().page_id, "wifi");
        assert_eq!(
            find_page_meta_by_title("Keyboard Shortcuts Center").unwrap().page_id,
            "hud"
        );
    }

    #[test]
    fn legacy_profile_disables_motion_and_quick_mode_preserves_family() {
        assert!(should_reduce_motion(PerformanceProfile::Legacy));
        assert!(!should_reduce_motion(PerformanceProfile::Balanced));
        assert!(!should_reduce_motion(PerformanceProfile::Ultra));

        assert_eq!(
            preset_for_quick_mode(QuickThemeMode::Glass, BlazeThemePreset::AntigravityObsidian),
            BlazeThemePreset::FrostedDark
        );
        assert_eq!(
            preset_for_quick_mode(QuickThemeMode::Glass, BlazeThemePreset::PorcelainLight),
            BlazeThemePreset::FrostedLight
        );
        assert_eq!(
            preset_for_quick_mode(QuickThemeMode::Light, BlazeThemePreset::WarmCarbon),
            BlazeThemePreset::WarmPaperLight
        );
    }
}
