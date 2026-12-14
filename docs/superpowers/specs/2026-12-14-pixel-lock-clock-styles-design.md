# Pixel-Inspired Lock Screen & SDDM Clock Styles — Design Document

**Date:** 2026-12-14  
**Target Release:** Blaze SolarEvolution 5.10.1 (`+0.01` feature increment, combined with Portadora AUR Bridge milestone)  
**Status:** Approved (User confirmed Approach A, Noctalia Option A, 6 styles including DynaPuff, and 5.10.1 target)

---

## 1. Intent & Why

Users want expressive, Material You PixelOS-style lock screen and login screen clock styles across **both Pixie SDDM** and **BlazeOS desktop shell lock screens**:

1. **Dynamic (2×2 Bold Tilted)** — Large stacked `HH` / `MM` geometric numerals with alternating two-tone wallpaper-derived shades and playful subtle per-digit tilt.
2. **Small (Compact Horizontal)** — Compact single-line `HH:MM` in the same bold tilted geometric style with date tucked cleanly underneath (upper-left on SDDM, compact header on lock screens).
3. **Number Overlap (Die-Cut)** — Tightly overlapping 2×2 ultra-bold rounded numerals where each upper-layer digit carves a crisp transparent/background die-cut gap into lower digits.
4. **Inflate (Balloon / Puffy — Cherry Bomb One)** — Tightly tucked 2×2 ultra-puffy balloon numerals with four alternating Material You tonal fills and thick contrasting (light/dark) sticker outlines.
5. **Puff (Soft Variable Balloon — DynaPuff)** — 6th style using SIL OFL `DynaPuff[wdth,wght].ttf` variable font (`wght: 700`, `wdth: 100`) with bouncy alternating tilt, 4-tone Material You fills, and smooth contrasting outlines (sleeker playful alternative to Inflate).
6. **Classic** — Preserves the existing SDDM Pixie and shell-native clock appearance untouched as the safe default and fallback.

**Core Motivation:** Deliver an authentic, high-craft visual experience quickly without hand-tuning five separate shell implementations — and **without** embedding proprietary Google Pixel APK assets (`InflateVF.ttf`, `SystemUIClocks-*.apk`) that would create copyright/DMCA liability for a public GPL-3.0 distribution.

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- Single canonical Qt6/QML clock rendering component (`BlazeClockFace.qml`) shared by Pixie SDDM, `blaze-lock`, `ii-p3drovfx`, `end4-pC`, and `Caelestia`.
- 100% legally clean typography bundled under `/usr/share/fonts/blazeos/` with SIL OFL 1.1 license files (`GoogleSansFlex`, `CherryBombOne`, `DynaPuff`).
- Optional power-user custom local `.ttf`/`.otf` font override (loaded from user's local storage; never distributed by BlazeOS).
- Real-time wallpaper Material You accent integration (SDDM `extractedAccent`, Quickshell `Appearance`/`Colours`, and `blaze-lock` accent).
- Zero shell restart required when switching desktop lock clock styles (live `FileView` reload via `~/.local/state/solar/lock_clock.json`).
- Interactive SolarUI Settings UI with live rendered preview cards (zero stub controls) for both SDDM and desktop lock screens, fully localized in Turkish and English.
- Zero idle GPU overhead (clock layers cached and only updated when time/style/accent changes).

### Non-Goals
- Distributing extracted Android/Pixel proprietary `.ttf` or `.apk` blobs in any BlazeOS repo, RPM, or ISO.
- Replacing the desktop wallpaper widget clock (`solar-shell clock` / `pixel_clock.rs`) in this milestone (this milestone targets SDDM and session lock screens; desktop clock parity can follow separately if desired).
- Rewriting Noctalia's C++ OpenGL text renderer to replicate Qt6 `MultiEffect` die-cut masking.

### Anti-Goals
- Breaking SDDM autologin, SDDM login input/focus, Wayland cursor visibility, or PAM authentication on any lock screen.
- Introducing `Qt5Compat.GraphicalEffects` as a runtime dependency for SDDM (`sddm-greeter-qt6` must rely strictly on Qt6 core `QtQuick` + `QtQuick.Effects`).
- Hardcoding `/home/<user>` paths anywhere in QML, Rust, Python, or RPM specs.
- Allowing unvalidated or symlink-escaped user font files to be read by root/SDDM.

---

## 3. Approaches Considered

| Approach | Description | Trade-offs | Decision |
|---|---|---|---|
| **Rejected: Extract Pixel Vendor APKs (`InflateVF.ttf`)** | Pull proprietary `.ttf` blobs from AOSP vendor repos (`Atelier-AOSP`, `BlissRoms`, etc.) and write QML layout wrappers. | Severe copyright/DMCA risk for a public GPL-3.0 OS; still requires writing the entire QML tilt/overlap/cutout/4-tone outline engine anyway. | Rejected |
| **Approach A: Shared Qt6/QML Clock Engine + 100% SIL OFL Fonts (Selected)** | Build one pure-Qt6 `BlazeClockFace.qml` using SIL OFL `Google Sans Flex` (already in repo) for Dynamic/Small/Overlap and SIL OFL `Cherry Bomb One` + `DynaPuff` for Inflate, plus optional local custom `.ttf`/`.otf` override. | Fast delivery, full glyph/Turkish/AM-PM support, zero legal risk, consistent look across SDDM and shells, easy maintenance. Slight silhouette variance vs proprietary Google `InflateVF` mitigated by tuning `Cherry Bomb One` + thick dual-tone outline + tilt. | **Selected by user** |
| **Approach B: Custom 0–9 SVG Balloon Pack + SIL OFL for 1–2** | Same shared QML engine, but hand-author 10 custom SVG vector glyphs for Inflate (`0`–`9`). | Highest silhouette fidelity for Inflate, but significantly higher vector design/tuning effort and harder to extend to colons/AM-PM/custom fonts. | Not selected |

---

## 4. Technical Architecture

### 4.1 Bundled SIL OFL 1.1 Typography (`/usr/share/fonts/blazeos/`)
Owned by `solarui-config.spec` (which already runs `fc-cache -f /usr/share/fonts/blazeos` in `%posttrans`):
- `GoogleSansFlex.ttf` + `OFL-GoogleSansFlex.txt` (sourced directly from existing verified repo asset `solarui/vendor/caelestia-shell/assets/google-sans-flex/GoogleSansFlex-VariableFont_GRAD,ROND,opsz,slnt,wdth,wght.ttf`, SIL OFL 1.1) — powers **Dynamic**, **Small**, and **Number Overlap** via Qt6 `font.variableAxes` (`wght`, `ROND`, `wdth`).
- `CherryBombOne.ttf` + `OFL-CherryBombOne.txt` (official Google Fonts `ofl/cherrybombone`, ~215 KB, SIL OFL 1.1) — ultra-puffy balloon face for **`inflate`**.
- `DynaPuff.ttf` + `OFL-DynaPuff.txt` (`DynaPuff[wdth,wght].ttf`, ~213 KB, SIL OFL 1.1) — variable puffy face powering the 6th selectable style **`puff`** (`wght: 700`, `wdth: 100`).

### 4.2 Canonical Shared QML Component (`/usr/share/blazeos/clock-styles/`)
Owned by `solarui-config.spec` (`0644` files, `0755` dir, readable by both `sddm` greeter user and normal desktop users):
- `/usr/share/blazeos/clock-styles/qmldir`
- `/usr/share/blazeos/clock-styles/BlazeClockFace.qml`

**Design Constraints for `BlazeClockFace.qml`:**
- Strict `pragma ComponentBehavior: Bound` compatibility (required by Quickshell in `blaze-lock`, `Caelestia`, `ii-p3drovfx`, `end4-pC`) while remaining 100% compatible with `sddm-greeter-qt6`.
- Imports ONLY Qt6 standard modules: `import QtQuick` and `import QtQuick.Effects`. Zero `Qt5Compat`, zero `Quickshell.*`, zero shell-specific singletons.
- Loads bundled fonts via local `FontLoader` pointing to `file:///usr/share/fonts/blazeos/...` (with family-name fallback if system fontconfig resolves it first) plus optional `customFontPath` (`FontLoader`) when configured by user.

**Public Component API:**
```qml
Item {
    property string clockStyle: "classic"   // "classic" | "dynamic" | "small" | "overlap" | "inflate"
    property string hoursText: "17"         // 2-char padded hour string ("00"-"23" or "01"-"12")
    property string minutesText: "39"       // 2-char padded minute string ("00"-"59")
    property string amPmText: ""            // "" in 24h mode, "AM"/"PM" (or "ÖÖ"/"ÖS") in 12h mode
    property color accentColor: "#38BDF8"   // Wallpaper-derived Material You accent
    property bool aodMode: false            // Dimmed/outline-friendly Always-On Display treatment
    property real pixelScale: 1.0           // Scales full geometry proportionally (1.0 = ~340x360 SDDM hero)
    property string customFontPath: ""      // Optional local file:// .ttf/.otf override
    property string fallbackFontFamily: ""  // Caller's theme font for graceful fallback
}
```

**Visual Rendering Specifications (per style):**
1. **`dynamic` (Image 1 — Dynamic 2×2):**
   - Font: `Google Sans Flex` (`wght: 1000`, `ROND: 35`, `wdth: 110`).
   - Layout: 2×2 tight stacked grid (`d0` top-left, `d1` top-right, `d2` bottom-left, `d3` bottom-right) with subtle organic per-digit rotations (`-5°`, `+4°`, `+4°`, `-5°`).
   - Colors: Two-tone diagonal Material You palette derived from `accentColor` (`d0` & `d3`: vivid luminous shade; `d1` & `d2`: deeper warm/rich tonal shift).
   - Subtle drop shadow (`MultiEffect` shadow) for legibility on bright wallpapers.
2. **`small` (Image 1 — Small Horizontal):**
   - Font: `Google Sans Flex` (`wght: 1000`, `ROND: 35`, `wdth: 110`).
   - Layout: Single-line compact `HH:MM` with gentle playful tilt per digit (`-3°`, `+3°`, colon `0°`, `-3°`, `+3°`) and tight kerning, sized at ~0.38× hero height so the date sits cleanly right underneath it.
   - Colors: Alternating two-tone Material You shades (`H1`, `M1` vivid; `H2`, `M2`, `:` deeper tone).
3. **`overlap` (Image 2 — Number Overlap / Die-Cut):**
   - Font: `Google Sans Flex` (`wght: 1000`, `ROND: 100`, `wdth: 108`).
   - Layout: Tight overlapping 2×2 grid (`d0 < d1 < d2 < d3` z-order).
   - Die-Cut Cutout: Uses pure Qt6 `MultiEffect { maskEnabled: true; maskInverted: true; maskThresholdMin: 0.45; maskSpreadAtMin: 0.15 }` on layers `d0`, `d1`, `d2` against a radial 16-offset mask of the upper digits (`strokeWidth ≈ 0.024 * height`), creating a razor-sharp transparent gap separating overlapping numerals without `Qt5Compat`.
   - Colors: Soft luminous pastel/tonal Material You duo (diagonal or upper/lower tone shift) that reads cleanly against dark/blurred wallpapers.
4. **`inflate` (Image 3 — Balonlu / Inflate):**
   - Font: `Cherry Bomb One` (primary) or user's `customFontPath` if set.
   - Layout: Tightly tucked 2×2 grid (`d0 < d1 < d2 < d3` z-order) with playful balloon tilts (`-6°`, `+6°`, `-4°`, `+7°`).
   - 4-Tone Palette + Contrasting Thick Outlines (matching Image 3):
     - `d0` (top-left): Deep primary fill + bright off-white/tint thick outline
     - `d1` (top-right): Light pastel tint fill + deep dark primary outline
     - `d2` (bottom-left): Soft complementary/lavender tint fill + deep dark primary outline
     - `d3` (bottom-right): Mid-deep slate-primary fill + crisp white thick outline
   - Thick Outline Implementation: Each digit renders a 16-angle radial outline ring behind its fill, wrapped in a `layer.enabled: true` item so Qt6 rasterizes the glyph+outline once per minute change (`0%` idle GPU overhead).

### 4.3 Configuration, Custom Font Security & State Synchronization

#### A. Desktop Lock Screen Config (`SolarConfig` + Live State Mirror)
In `solarui/crates/solar-common/src/config.rs` (`LockConfig`):
```rust
#[serde(default = "default_clock_style")]
pub clock_style: String,        // "classic" | "dynamic" | "small" | "overlap" | "inflate"
#[serde(default)]
pub clock_custom_font: String,  // managed copy path ($XDG_STATE_HOME/solar/custom-clock-font.<ext>) or empty
```
- **Custom font scope (Builder/Engineering Call):** When configured, `clock_custom_font` / `customClockFont` overrides the display typeface across **all non-classic Pixel styles** (`dynamic`, `small`, `overlap`, `inflate`), while `classic` always keeps the theme/shell default font. Resetting to default immediately restores `Google Sans Flex` + `Cherry Bomb One`.
- **Custom font security & managed copy (Builder/Engineering Call):** Both the Rust desktop validator and `blazeos-sddm-customize` allow selecting any regular, non-symlink `.ttf`/`.otf` file owned by the calling user under their `$HOME` (e.g. `~/.local/share/fonts`, `~/Downloads`) or under `/usr/share/fonts`, validated strictly via component-wise `O_NOFOLLOW` traversal, UID ownership check (for `PKEXEC_UID`), OpenType/TrueType magic bytes (`\x00\x01\x00\x00`, `OTTO`, `true`, `ttcf`), and `<= 16 MiB` cap. Validated bytes are copied atomically into managed state (`$XDG_STATE_HOME/solar/custom-clock-font.<ext>` for desktop lock screens; `/var/lib/blaze/sddm/custom-clock-font.<ext>` with `0644` + `restorecon` for SDDM) so moving or deleting the source file never breaks the lock or login screen.
- **12h/24h Authoritative Source (Builder/Engineering Call):** Native Quickshell lock screens (`Caelestia`, `ii-p3drovfx`, `end4-pC`) preserve their own existing 12h/24h time settings (`GlobalConfig.services.useTwelveHourClock`, `Config.options.time.format`). Unified `blaze-lock` reads the system Date & Time setting (`org.gnome.desktop.interface clock-format`, synced into `lock_clock.json`) so no duplicate 24h toggle is added to the Lock Screen tab. SDDM Pixie retains its existing `use24HourClock` setting in the SDDM tab.
- **Live JSON Mirror:** On every `SolarConfig::save()` (and `solar-shell` lock/start), atomically write `$XDG_STATE_HOME/solar/lock_clock.json` (fallback `$HOME/.local/state/solar/lock_clock.json`):
```json
{
  "style": "inflate",
  "use24h": true,
  "customFont": ""
}
```
Running Quickshell daemons (`ii-p3drovfx`, `end4-pC`, `Caelestia`) watch this file with `FileView { watchChanges: true }` and pick up clock style changes **immediately without restarting the desktop shell**.

#### B. SDDM Configuration (`theme.conf.user` + `blazeos-sddm-customize`) & Explicit Sync
In `blazeos_custom_apps/usr/share/sddm/themes/pixie/theme.conf` (defaults):
```ini
clockStyle=classic
customClockFont=
```
In `blazeos_custom_apps/usr/libexec/blazeos-sddm-customize`:
- Keep the existing password-prompted Polkit action (`tr.com.blazeos.SddmCustomize.apply`, `auth_admin_keep`) — **no new passwordless root Polkit rule**.
- Allow `--set-options` to accept `--clock-style {classic,dynamic,small,overlap,inflate}`, `--set-clock-font <FONT_PATH>`, and `--reset-clock-font` **in the same single `pkexec` invocation** alongside `--clock-24h`, `--auto-color`, `--cursor-theme`, `--cursor-size`, so users only authenticate once.
- **Sync UX (Builder/Engineering Call):** Syncing is explicit and predictable — never triggers unexpected `pkexec` popups:
  - In **SDDM Özelleştirme**: a checkbox *"Kaydederken masaüstü kilit ekranlarına da uygula"* (checked by default) mirrors `clockStyle` and `customClockFont` (including font resets) into `SolarConfig` + `lock_clock.json` right after "SDDM ayarlarını kaydet" succeeds.
  - In **Kilit Ekranı & Super+L**: clicking a style card saves to desktop lock screens immediately (no root prompt), and an explicit **"SDDM giriş ekranına da uygula"** button triggers one `pkexec blazeos-sddm-customize --set-options ...` call copying `clock_style` + `clock_custom_font` (or `--reset-clock-font`) to SDDM.

### 4.4 Surface-by-Surface Integration Plan

| Surface | Technology | Integration Behavior |
|---|---|---|
| **Pixie SDDM** (`Main.qml`) | Qt6 QML (`sddm-greeter-qt6`) | Imports `/usr/share/blazeos/clock-styles`. When `config.clockStyle === "classic"`, renders existing `Clock.qml` unchanged. When `dynamic`/`overlap`/`inflate`, renders centered `BlazeClockFace` with `extractedAccent` + date above/below. When `small`, renders compact `BlazeClockFace` in top-left with date directly underneath (Pixel Small layout, Image 1). |
| **Unified `blaze-lock`** (`shell.qml`) | Qt6 Quickshell | Imports `/usr/share/blazeos/clock-styles`, reads env (`SOLAR_LOCK_CLOCK_STYLE`, `SOLAR_LOCK_CLOCK_24H`, `SOLAR_LOCK_CUSTOM_FONT`) + `lock_clock.json`. Replaces static `HH:mm` text with `BlazeClockFace` (classic renders sleek 76px text; Pixel styles render full `BlazeClockFace` above the glass auth card). |
| **`ii-p3drovfx`** (`LockScreen.qml`) | Qt6 Quickshell | In `niriLockBackdrop`, watches `lock_clock.json`. When `style === "classic"`, preserves current `DateTime.time` text; otherwise renders `BlazeClockFace` tinted with `Appearance.colors.colPrimary` (with AOD dimming support). |
| **`end4-pC`** (`LockSurface.qml`) | Qt6 Quickshell | In the Niri backdrop section, adds a clean upper-center clock + date block watching `lock_clock.json` and rendering `BlazeClockFace` tinted with `Appearance.m3colors.m3primary` above the bottom password island. |
| **`Caelestia`** (`modules/lock/center/Clock.qml`) | Qt6 Quickshell | Watches `lock_clock.json`. When `style === "classic"`, renders original `Clock.qml` horizontal display unchanged. When `dynamic`/`small`/`overlap`/`inflate`, renders compactly scaled `BlazeClockFace` (`pixelScale: 0.50 * centerScale`) with `Colours.palette.m3primary` inside the center card without clipping avatar/password controls. |
| **`Noctalia`** (`lock_manager.rs`) | C++ native + `blaze-lock` | **Proposed Call:** In `lock_manager.rs` `resolve_lock_plan`: when `engine == ShellEngine::Noctalia`, `lock.style == "auto"`, and `lock.clock_style != "classic"`, prefer `LockStrategy::BlazeLock` so the user gets the identical Pixel clock experience on Noctalia too without C++ shader divergence. When `clock_style == "classic"` or `lock.style == "native"`, `NoctaliaNative` remains first. |

### 4.5 SolarUI Settings UI (`solarui/crates/solar-shell/src/settings_gui.rs`)
- **Visual Clock Style Picker Widget (shared helper in `settings_gui.rs`):**
  - Renders 5 clickable preview cards (`Klasik`, `Dynamic 2×2`, `Small Yatay`, `Number Overlap`, `Balonlu (Inflate)`) using Cairo `DrawingArea` thumbnails that genuinely illustrate each style's geometry, overlap/cutout, and multi-tone/outline look in the active accent color.
  - Placed in **SDDM Özelleştirme -> Saat, renk ve imleç ayarları** (with a checkbox **"Kilit ekranıyla eşitle"** / **"Sync with desktop lock screens"**) AND in **Kilit Ekranı & Super+L** (with a button **"SDDM giriş ekranına da uygula"**).
  - Includes a **"Özel yerel font (.ttf / .otf)"** picker (`FileDialog` starting in `$HOME/.local/share/fonts` if it exists) + **"Varsayılan fonta dön"** reset button, with real validation feedback via `FluidCloud`.
  - Zero stub handlers: every button/card persists real state to `config.toml` + `lock_clock.json` and/or `theme.conf.user` via `blazeos-sddm-customize`.

### 4.6 Packaging & Verification Strategy
- **RPM Specs:**
  - `packaging/specs/solarui-config.spec`, `packaging/ownership-manifest.yaml`, `packaging/packages.json`: add `/usr/share/blazeos/clock-styles` and the 3 SIL OFL fonts + license texts in `/usr/share/fonts/blazeos/`.
  - `packaging/specs/solarui.spec`: ships updated `solar-shell`, `blaze-lock`, and updated shell vendor patches (via `solarui-shells.spec`).
- **Automated Tests:**
  - Rust unit tests: `LockConfig` serde/default/validation, `lock_clock.json` atomic mirror, `resolve_lock_plan` Noctalia + Pixel style routing, SDDM KV parser reading `clockStyle` / `customClockFont`, font magic-byte validator.
  - Python unit tests: `blazeos-sddm-customize` CLI handling `--clock-style`, `--set-clock-font` (valid TTF/OTF, invalid magic bytes, oversize > 16 MiB, non-file rejection), `--reset-clock-font`.
  - Live Qt6 QML verification: instantiate `BlazeClockFace` across all 5 styles and check 0 QML warnings/errors.
- **Mandatory QEMU/KVM Verification (UEFI + Legacy BIOS):**
  - Visually verify SDDM Pixie rendering (and login flow) + `blaze-lock` + native shell locks (`ii-p3drovfx`, `Caelestia`, `end4-pC`, `Noctalia`) via screenshots and zero coredumps/SELinux AVCs.
- **Security & Trust Audit:**
  - Run fresh read-only `trust-reviewer` subagent (`blocker=0`) before finalizing and publishing.

---

## 5. Confirmed Decisions

1. **Noctalia handling (Option A — Approved):** When `lock.style == "auto"` and a non-classic clock style (`dynamic`, `small`, `overlap`, `inflate`, `puff`) is chosen, `solar-lock` (`Super+L` / Omnibar / Settings test) delegates Noctalia locking to unified `blaze-lock` so the clock matches SDDM and the other 4 shells pixel-for-pixel; sleep/idle locking remains on Noctalia's existing behavior. When `classic` or `native` is chosen, `NoctaliaNative` remains first.
2. **6 Styles Total (Approved):** `classic`, `dynamic`, `small`, `overlap`, `inflate` (`Cherry Bomb One`), and `puff` (`DynaPuff` variable font), plus optional local custom `.ttf`/`.otf` override.
3. **Target Release (Approved):** `Blaze SolarEvolution 5.10.1` (`+0.01`).
