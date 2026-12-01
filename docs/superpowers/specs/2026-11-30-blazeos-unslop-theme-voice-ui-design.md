# BlazeOS System-Wide Design Refresh, Unified Theme Engine (Light / Dark / Real Frosted Glass), and Voice Chat Stage — Design Document

**Date:** 2026-11-30  
**Selected Approach:** Yaklaşım A (`solar-common` Unified Theme Engine + Native Niri GPU Kawase Blur + Cross-App Live Hot-Reload + Full Voice Chat Stage)  
**Design Craft References:** `heydamir/unslop` (CC-BY-4.0, Damir Sokolovsky), `jakubkrehel/skills` (`better-ui`), `owl-listener/designer-skills` (`dark-mode-design`, `color-system`, `visual-hierarchy`, `spacing-system`, `critique-*`)

---

## 1. Intent & Why

BlazeOS SolarEvolution ships multiple first-party desktop applications (`Blaze AI Motion / Solar Omnibar`, `SolarUI Ayarları`, `Akrep Güvenlik Merkezi`, `Solar Welcome`, `Solar Snap`, `Solar Installer`, and `BERP Recovery GUI`), each currently maintaining separate hardcoded dark-only CSS files. Users cannot switch to a crisp light mode or a genuine frosted-glass look, visual polish (border radii, shadow depth, icon alignment, hierarchy) varies from app to app, and Blaze AI's voice conversation experience is hidden behind a single tiny microphone icon inside the text composer.

This project establishes **one unified, craft-driven BlazeOS visual language** across all first-party desktop applications, introduces **real GPU-accelerated Frosted Glass (Dark & Light) and Light Mode themes** synchronized live across running apps, and elevates voice interaction into a dedicated, calm **Voice Chat Stage** inside Blaze AI Motion.

---

## 2. Design Direction (Derived from Unslop, Better-UI, and Designer-Skills)

- **Product:** BlazeOS SolarEvolution desktop suite (AI Studio, System Settings, Akrep Security Center, Desktop Utilities, Recovery).
- **Character:** Precise, calm, tactile.
- **World:** Machined graphite, frosted architectural glass, and warm archival paper — paired with one restrained accent (`#e0573c` Blaze Ember or user-chosen swatch).
- **Moments (One Focal Point Per Screen):**
  - *Blaze AI Motion Workspace / Voice Stage:* The live cursor-tracking Cairo companion avatar (and reactive voice ring in Voice Mode).
  - *SolarUI Ayarları:* The interactive live appearance/shell preview card.
  - *Akrep Security Center:* The security posture ring & live defense status strip.
  - *Chrome everywhere else stays quiet:* zero purple-to-blue gradients, zero neon/colored drop-shadows, zero emoji labels, zero shouting copy.
- **Signature Details:**
  - **Concentric Border Radii (`better-ui`):** `outerRadius = innerRadius + padding + borderWidth` (up to `24px` inset cutoff), e.g., `16px` card with `6px` padding wraps `10px` inner control.
  - **4px Spacing Rhythm (`unslop` & `spacing-system`):** All gaps, paddings, margins, and row heights on a strict 4px grid (`4, 8, 12, 16, 20, 24, 32`), with `2px` optical icon-side padding nudges inside text+icon buttons.
  - **Elevation vs. Structure (`better-ui`):**
    - *Light themes:* 3-layer neutral shadow ring (`0 0 0 1px rgba(0,0,0,0.06), 0 1px 2px -1px rgba(0,0,0,0.06), 0 2px 4px 0 rgba(0,0,0,0.04)`) paired with `border: 1px solid transparent` so high-contrast / forced-colors still draws an edge.
    - *Dark & Frosted Glass themes:* `1px` crisp neutral hairline (`rgba(255,255,255,0.08)` hover `0.14`) plus subtle top specular highlight `inset 0 1px 0 rgba(255,255,255,0.12)` on raised surfaces and primary glass panels — never colored glows.
  - **Content Image Outlines (`better-ui`):** Generated images and wallpaper previews get `1px` inset pure-black (`rgba(0,0,0,0.10)`) in Light or pure-white (`rgba(255,255,255,0.10)`) in Dark — never tinted accent borders.
  - **Typography & Tabular Numerals:** `Plus Jakarta Sans` / `DM Sans` (preserving `"opsz" 14` fix for GTK4 VulkanRenderer!), `JetBrains Mono` for technical identifiers, `font-feature-settings: "tnum"` on all stats, timers, versions, and tables. Text on accent fills is contrast-checked (`>= 4.5:1`, automatically selecting `#09090b` or `#ffffff`).

---

## 3. Goals, Non-Goals & Anti-Goals

### Goals
1. **Single Source of Truth in `solar-common`:** One `BlazeAppearanceConfig` persisted in `~/.config/solarui/config.toml` that drives **8 themes** (4 Dark, 2 Light, 2 Frosted Glass), 6 accent swatches, radius scale, density mode, and Niri blur toggle/intensity.
2. **Real GPU Frosted Glass on Niri 26.04:** Leverage the already-shipped Niri `ext_background_effect` / `background-effect` Kawase blur via a cleanly managed config block in `~/.config/solarui/niri.kdl`, paired with translucent GTK4 surfaces (`0.72–0.78` alpha) and specular glass hairlines.
3. **Live Cross-App Hot-Reload:** Changing the theme in **SolarUI Ayarları** or **Blaze AI Motion Theme Studio** updates all open first-party GTK4 windows (`solar-omnibar`, `solar-settings`, `tr.com.blazeos.Akrep`, `solar-welcome`, `solar-snap`, `solar-installer-gui`) within <= 1 second without restarting any app, and syncs `berp-recovery-gui` via `/api/theme`.
4. **Cross-App Unslop & Better-UI Craft Pass:** Audit and elevate `omnibar.rs` / `studio_views.rs`, `settings_gui.rs`, `blaze-akrep-ui`, `welcome_gui.rs`, `snap_gui.rs`, `installer_gui.rs`, and `berp-recovery-gui` (`style.css`).
5. **Dedicated Voice Chat Stage (`VoiceStage`) in Blaze AI Motion:** Full-canvas voice conversation UI wired directly to existing `voice_pipeline.rs` (`ActiveRecording`, Whisper STT + Gemini STT fallback, `VoiceSpeaker` Piper TTS with barge-in) and `LocalMemoryStore`.
6. **Full Bilingual (TR/EN) Support & Live QEMU Verification:** Every new label/tooltip supports TR/EN (`solar_common::t`) and is visually verified inside QEMU (both UEFI OVMF and Legacy BIOS) across Dark, Light, Frosted Glass, Akrep, SolarUI Settings, and Voice Chat Mode.

### Non-Goals
- Overwriting desktop shell bar/panel themes (Noctalia, Caelestia, end4-pC, We10X own their panel themes and We10X preserves its `0px` sharp corners; `[appearance]` strictly governs all first-party BlazeOS apps plus GTK/GSettings `color-scheme` `prefer-dark`/`prefer-light`).
- Rewriting third-party Electron/WebKit apps (FireHub, Chrome) or non-BlazeOS upstream apps' internal themes.
- Replacing Niri's compositor source code or adding a separate blur daemon.
- Introducing WebRTC or cloud streaming voice APIs (Voice Stage builds strictly on local PipeWire `pw-record` PCM capture + local Whisper STT / Gemini audio fallback + Piper TTS).

### Anti-Goals
- Never break `we10x_profile.rs` Niri snapshot/restore (`PreWe10xSnapshot`) or overwrite We10X's `0px` corner-radius rules or user-customized rules in `~/.config/solarui/niri.kdl` / `~/.config/niri/config.kdl`.
- Never allow low-contrast unreadable text on Frosted Glass (glass panels MUST maintain calibrated `0.72–0.80` tinted frost opacity so text stays >= 4.5:1 legible over bright or busy wallpapers!).
- Never fall back silently onto an experimental `xray false` blur rule when the user turns blur OFF or selects `PerformanceProfile::Legacy`.
- Never reintroduce `DM Sans` top-glyph clipping (keep `"opsz" 14` pin everywhere).
- Zero emojis in UI copy, docs, or commit messages; zero `/home/<user>` paths anywhere.

---

## 4. Technical Constraints

- **Wayland / Niri 26.04 Blur Behavior (`niri-src/docs/wiki/Window-Effects.md`):**
  - `xray true` (Niri's default when `blur true` is active) blurs the wallpaper once and shares it across all blurred windows with smooth open/close/drag animations and low GPU overhead. `xray false` is explicitly documented as experimental in Niri 26.04 and disappears during animations. **Decision (our call):** Use `xray true` by default in the managed Niri blur block, plus `draw-border-with-background false` and `clip-to-geometry true` with matching `geometry-corner-radius` so focus rings never bleed through translucent glass windows and corners never leak square blur edges.
  - Exact matched first-party Wayland `app-id` regex:
    `^(solar-omnibar|solar-settings|solar-welcome|solar-snap|solar-installer-gui|solar-shell|tr\.com\.blazeos\.Akrep)$`
- **GTK4 CSS Engine (GTK 4.24 on Fedora 45):**
  - GTK4 CSS supports `rgba(...)`, `linear-gradient(...)`, multi-layer `box-shadow`, `inset` shadows, `outline` / `outline-offset`, `font-feature-settings`, `font-variation-settings`, and `@define-color`, but does NOT support `oklch()` or `backdrop-filter`. All `better-ui` `oklch` recipes are converted cleanly to exact sRGB `rgba(...)` equivalents, and backdrop blur is provided natively by Niri.
  - Translucent GTK4 windows require `window` background alpha (`rgba(..., 0.74)`) with NO opaque intermediate wrapper covering the alpha channel.
- **Backward Compatibility (`SolarConfig`):**
  - Existing `~/.config/solarui/config.toml` files store `[omnibar.studio_theme]`. `SolarConfig` adds a top-level `[appearance]` (`BlazeAppearanceConfig`) that mirrors/migrates from legacy `omnibar.studio_theme` on first load if `[appearance]` is absent, and keeps `omnibar.studio_theme` synchronized on writes so older binaries or tests never break.
- **Package Ownership (`packaging/check_ownership.py`):**
  - No untracked/unowned overlay files may be introduced; updated binaries (`solar-shell`, `solar-settings`, `akrep-ui`) and `berp-recovery` web assets map directly to existing RPM specs (`solarui`, `blaze-akrep`, `blaze-recovery` / `blaze-tools`).

---

## 5. Approaches Considered

| Approach | Summary | Trade-offs | Decision |
|---|---|---|---|
| **Yaklaşım A (Chosen)** | Single `BlazeAppearanceConfig` + token engine in `solar-common`, native Niri Kawase blur managed block, live hot-reload across `solar-shell` (`omnibar`, `settings`, `welcome`, `snap`, `installer`), `blaze-akrep-ui`, and `berp-recovery-gui`, plus full `VoiceStage` UI. | Updates `solarui`, `blaze-akrep-ui`, and `berp-recovery-gui` together in one coordinated release; guarantees 100% visual consistency and real frosted glass across the entire OS. | **Approved by User** |
| **Yaklaşım B** | Same shared token engine but GTK4 alpha transparency only, without touching `niri.kdl`. | Zero compositor interaction, but windows show unblurred raw text behind them instead of true frosted glass. | Rejected |
| **Yaklaşım C** | Two-phase rollout (`solar-shell` first, `Akrep` & `BERP` later). | Smaller initial diff, but leaves Akrep mismatched in old dark styling while Settings & Studio switch to Light/Glass. | Rejected |

---

## 6. Architecture & Component Design

### 6.1 Shared Appearance Engine (`solarui/crates/solar-common/src/theme.rs` & `config.rs`)

Create a pure-Rust, GTK-independent design token module `solar_common::theme` so both `solar-shell`, `blaze-akrep-ui`, and any future crate (plus `berp-recovery-gui` reading `config.toml`) share identical computed tokens.

- **`BlazeThemePreset` (8 Themes, extending `StudioThemePreset` seamlessly):**
  1. `AntigravityObsidian` — **Obsidian Grafit** (Dark neutral graphite: shell `#101012`, canvas `#08080a`, surface `#141417`, raised `#1c1c21`)
  2. `WarmCarbon` — **Sıcak Karbon** (Warm dark charcoal: shell `#121110`, canvas `#0b0a09`, surface `#181614`, raised `#24211e`)
  3. `MidnightSlate` — **Gece Arduvazı** (Cool ink slate: shell `#0d1117`, canvas `#070a0f`, surface `#131923`, raised `#1b2432`)
  4. `PureOled` — **Saf OLED** (True `#000000` canvas, `#08080a` shell, `#111114` surface)
  5. `PorcelainLight` — **Porselen Açık** (Crisp neutral light: shell `#f4f4f6`, canvas `#fafafa`, surface `#ffffff`, raised `#eef0f3`, text `#171717` / `#525252` / `#737373`)
  6. `WarmPaperLight` — **Sıcak Kâğıt Açık** (Warm archival light: shell `#f1ede4`, canvas `#f7f4ee`, surface `#fdfbf7`, raised `#ebe4d8`, text `#1f1b16` / `#5e554a` / `#7b7266`)
  7. `FrostedDark` — **Koyu Buzlu Cam** (Real Niri GPU blur + translucent graphite: shell `rgba(14, 15, 19, 0.74)`, canvas `rgba(10, 11, 15, 0.68)`, surface `rgba(24, 26, 33, 0.72)`, raised `rgba(38, 41, 51, 0.78)`, inner glass edge `rgba(255, 255, 255, 0.14)`)
  8. `FrostedLight` — **Açık Buzlu Cam** (Real Niri GPU blur + translucent frost: shell `rgba(242, 244, 248, 0.78)`, canvas `rgba(248, 250, 253, 0.74)`, surface `rgba(255, 255, 255, 0.80)`, raised `rgba(232, 236, 242, 0.82)`, text `#14171f`, inner glass edge `rgba(255, 255, 255, 0.82)`)
  *(Legacy `GlassCodeGraphite` deserializes cleanly as an alias or maps to `FrostedDark` so existing configs never fail to parse!)*

- **`BlazeAppearanceConfig` (stored at `[appearance]` in `SolarConfig`):**
  - `preset: BlazeThemePreset` (default: `AntigravityObsidian`)
  - `accent_hex: String` (default: `"#38bdf8"` or `"#e0573c"`; 6 curated swatches: Ice Blue `#38bdf8`, Blaze Ember `#e0573c`, Amber Forge `#f59e0b`, Emerald Pulse `#10b981`, Cobalt Iris `#6366f1`, Graphite Mono `#e4e4e7` / `#171717`)
  - `radius_scale: StudioRadiusScale` (`Sharp`, `Balanced`, `Soft`)
  - `density: StudioDensityMode` (`Comfortable`, `Compact`)
  - `border_contrast: u8` (`20..=100`, default `48`)
  - `glass_blur_enabled: bool` (default `true` — lets users on weak GPUs disable Niri Kawase blur independently while keeping translucent frost!)
  - `glass_blur_passes: u8` (`1..=5`, default `3`)
  - `glass_opacity_pct: u8` (`62..=92`, default `74` — clamped >= 62% to guarantee readability!)

- **`ResolvedThemeTokens` (computed deterministically in `solar_common::theme`):**
  - Mode flags: `is_light`, `is_glass`
  - Exact surface colors (solid hex or computed `rgba(...)` using `glass_opacity_pct`)
  - Text ramp (`text_primary`, `text_secondary`, `text_muted`)
  - Accent ramp (`accent_hex`, `accent_fg` automatically computed via WCAG relative luminance >= 4.5:1, `accent_soft_bg`, `accent_border`)
  - Semantic ramp (`positive`, `warning`, `danger` — separate tuned Dark vs. Light values from `unslop/tokens.md`)
  - Concentric radii (`radius_window`, `radius_card`, `radius_control`, `radius_inner`, `radius_pill`) strictly obeying `outer = inner + pad`
  - Elevation shadows (`shadow_card`, `shadow_card_hover`, `shadow_modal`, `glass_top_highlight`, `image_outline`)

### 6.2 Native Niri GPU Frosted Glass & Desktop Color-Scheme Sync (`solar-shell/src/appearance_sync.rs`)

When `BlazeAppearanceConfig` is saved (from either SolarUI Settings or Blaze AI Motion Theme Studio), or when `PerformanceProfile::Legacy` is toggled:
1. **Managed Niri Blur Block (`~/.config/solarui/niri.kdl`, `~/.config/niri/config.kdl` if non-symlink, and `PreWe10xSnapshot` when We10X is active):**
   - **Blur ON (`preset.is_glass() && glass_blur_enabled && perf != Legacy`):** Replaces or inserts a delimited block (using `0` corner radius automatically whenever `cfg.shell.engine == ShellEngine::We10x` to preserve We10X sharp corners; otherwise `tokens.radius_window`):
     ```kdl
     // BLAZE-APPEARANCE-BLUR-START
     blur {
         passes 3
         offset 3.0
         noise 0.02
         saturation 1.15
     }
     window-rule {
         match app-id="^(solar-omnibar|solar-settings|solar-welcome|solar-snap|solar-installer-gui|solar-shell|tr\.com\.blazeos\.Akrep)$"
         geometry-corner-radius 14
         clip-to-geometry true
         draw-border-with-background false
         background-effect {
             blur true
             xray true
         }
     }
     // BLAZE-APPEARANCE-BLUR-END
     ```
   - **Blur OFF (solid Dark/Light theme, `glass_blur_enabled = false`, or `PerformanceProfile::Legacy`) [Engineering Call]:** Emits an explicit override block disabling blur on matched BlazeOS apps (`background-effect { blur false }`) rather than merely deleting the block — guaranteeing blur is truly OFF on weak GPUs even if a user or legacy config has a global blur rule.
   - **Base Skel Cleanup [Engineering Call]:** Update the legacy global rule in `blazeos_custom_apps/etc/solarui/niri.kdl` and `blazeos_custom_apps/etc/skel/.config/niri/config.kdl` from experimental `xray false` to animation-safe `xray true` so window open/close/drag animations never drop blur.
   - Validated by unit tests AND `niri validate` in the F45 Podman container (`we10x_profile.rs` enter/leave roundtrip verified!).
2. **GTK / Freedesktop `color-scheme` Sync:**
   - Runs `gsettings set org.gnome.desktop.interface color-scheme prefer-light` (for Light / Frosted Light) or `prefer-dark` (for Dark / Frosted Dark) and updates `~/.config/gtk-4.0/settings.ini` (`gtk-application-prefer-dark-theme`, preserving existing non-conflicting keys such as We10X cursor settings) so GTK4 symbolic icons (`currentColor`) and native dialogs flip dark/light in sync.
   - Note: `PerformanceProfile::Legacy` in `settings_gui.rs` automatically sets `appearance.glass_blur_enabled = false` and re-syncs Niri blur.

### 6.3 Cross-App CSS Engines, New Focal Widgets & Live Hot-Reload

1. **Shared `ThemeWatcher` Helper (GTK4):**
   - Each GTK4 app mounts one dynamic `CssProvider` at `STYLE_PROVIDER_PRIORITY_USER` (`800`).
   - A lightweight `glib::timeout_add_local(Duration::from_millis(600), ...)` checks the `mtime` of `~/.config/solarui/config.toml` (single `fs::metadata` stat — negligible CPU). Whenever `mtime` changes, it reloads `SolarConfig::load().effective_appearance()`, swaps the `CssProvider` CSS in place, and updates `gtk4::Settings::default().set_gtk_application_prefer_dark_theme(!tokens.is_light)`.
2. **App-by-App Coverage:**
   - **`living_flow.rs`** (`SolarUI Ayarları`, `Solar Welcome`, `Solar Installer`, `Omnibar` base chrome): Replace static dark `LIVING_FLOW_CSS` with `generate_living_flow_css(&BlazeAppearanceConfig)` + `install_live_living_flow_theme(extra_css_fn)`. Every hardcoded `#141415` / `#ededed` becomes token-driven (`tokens.canvas`, `tokens.surface`, `tokens.raised`, `tokens.text_primary`, `tokens.shadow_card`, `tokens.glass_top_highlight`).
   - **`studio_theme.rs` & `studio_views.rs` & `omnibar.rs`** (`Blaze AI Motion` + `Classic Omnibar`):
     - `Theme Studio` view upgraded from 5 dark-only presets to 3 grouped categories (**Koyu Temalar**, **Açık Temalar**, **Buzlu Cam Temalar**) + **Niri GPU Cam Bulanıklığı** toggle + blur passes/opacity controls + live indicator *"Tüm BlazeOS uygulamalarına eşzamanlı uygulanır"*.
     - Unslop + Better-UI polish pass on Omnibar & Studio: concentric radii (`composer_card` 16px / `6px` pad -> `composer_inner` 10px), optical 2px icon padding on pills/nav buttons, `1px` black/white `0.10` inset outline on generated image previews, crisp light-mode hover/selection states, quiet chrome without colored glows.
   - **`settings_gui.rs`** (`SolarUI Ayarları`):
     - Add a top-level **"Görünüm & Tema / Appearance & Theme"** section inside Appearance/Theme with:
       - **New Focal Widget (User Approved): Live Interactive Appearance & Frosted Glass Preview Card** — a crisp miniature desktop-and-window mockup rendered with live wallpaper backdrop + concentric glass/light/dark mini window chrome + live accent button that updates immediately as the user hovers/clicks any preset, accent, blur, or radius token.
       - 8 visual theme preset cards grouped by Dark / Light / Frosted Glass, 6 accent color buttons, Niri GPU Blur toggle + transparency/passes controls, radius & density selectors.
     - Apply Unslop + Better-UI audit fixes across Settings cards (uniform 4px spacing, concentric nested radii, tabular numbers, light-mode readability).
   - **`blaze-akrep-ui`** (`solarui/crates/blaze-akrep-ui/`):
     - Add `solar-common = { workspace = true }` to `Cargo.toml`.
     - Refactor `themes/solarui.rs` into `generate_akrep_css(&BlazeAppearanceConfig)` + live `config.toml` watcher so Akrep seamlessly switches Dark / Light / Frosted Dark / Frosted Light + accent while preserving semantic security colors (`SAFE`, `WARN`, `CRITICAL`) and crisp 3-layer light-mode card shadows.
     - **New Focal Widget (User Approved): Cairo Security Posture Ring (`pages/overview.rs`)** — replaces the plain text-only hero box with a crisp theme-aware `DrawingArea` posture ring showing active core controls (`X/Y` in `tnum`) + live defense status strip (`SELinux`, `Firewall`, `Flatpak`, `ClamAV`) with zero neon glow, re-drawing automatically whenever the live theme changes.
     - Audit Akrep pages for concentric radii, 4px spacing, optical icon padding, and light-mode contrast on badges/pills/status indicators.
   - **`snap_gui.rs`** (`Solar Snap`): Refactor hardcoded dark CSS to use `ResolvedThemeTokens` + live watcher.
   - **`berp-recovery-gui`** (`blazeos_custom_apps/usr/bin/berp-recovery-gui` + `usr/share/berp-recovery/{style.css,app.js,index.html}`) **[Engineering Call for Root/Kiosk Resolution]**:
     - Add read-only `GET /api/theme` endpoint in `berp-recovery-gui` that resolves user appearance by scanning `{target_root}/home/*/.config/solarui/config.toml` (picking the most recently modified regular human user config, falling back to `/home/*/.config/solarui/config.toml`, then `/root/.config/solarui/config.toml`, then Obsidian Dark when unmounted).
     - Add a quiet theme pill (`Koyu / Açık / Cam`) next to the TR/EN toggle in the BERE header so recovery users can also switch themes manually at any time.
     - Add `[data-theme="porcelain-light"]`, `[data-theme="warm-paper-light"]`, `[data-theme="frosted-dark"]`, `[data-theme="frosted-light"]` + accent CSS variable overrides in `style.css` (rendering Frosted Glass cards as translucent glass panels over a calm subtle recovery backdrop gradient) + Unslop/Better-UI concentric radius & shadow polish.

### 6.4 Dedicated Voice Chat Stage (`VoiceStage` — `solarui/crates/solar-shell/src/voice_stage.rs` & `voice_pipeline.rs`)

A clean, modular Rust/GTK4 component integrated into Blaze AI Motion as a dedicated view (`StudioViewId::Voice`) and accessible via a prominent **"Sesli Sohbet / Voice"** button in the top bar & composer (`Ctrl+Shift+V`):

- **Real-Time PCM RMS Metering & Hands-Free VAD (`voice_pipeline.rs` — User Approved):**
  - Upgrade `ActiveRecording` to stream raw 16 kHz mono signed 16-bit PCM from `pw-record --rate 16000 --channels 1 --format s16 -` into an in-memory WAV writer thread while computing live normalized RMS amplitude (`Arc<AtomicU32>` at ~30 Hz) for real microphone-reactive waveform animation!
  - Implement deterministic **Hands-Free Voice Activity Detection (VAD)** right inside the capture thread:
    - Brief `250ms` ambient noise-floor calibration at recording start.
    - Speech-onset trigger when RMS exceeds `max(noise_floor * 2.4, 0.028)` for >= `180ms`.
    - Auto-endpoint trigger after **`1400ms` of continuous trailing silence** following speech onset (or hard safety cap at `45s`), automatically firing an async signal to stop, write the buffered WAV cleanly, transcribe via Whisper STT / Gemini audio fallback, and dispatch!
    - Manual `Spacebar` / main button press ALWAYS works immediately to send early or barge-in interrupt TTS.
- **Visual Layout (Quiet Chrome, Single Centerpiece):**
  - **Top Minimal Bar:** Active character pill (switch among all 6 characters + their voice profile), active model/brain pill, voice pack readiness dot (*Piper + Whisper Hazır* / *Gemini Ses Yedeği*), and **"Metne Dön / Back to Chat"** button.
  - **Centerpiece Stage (Cairo DrawingArea + Live Companion Avatar Overlay):**
    - Centered **112px live Cairo Companion Avatar** inside a **240×240 Cairo Reactive Voice Ring** drawn at 30fps strictly while `VoiceStage` is visible (0% CPU when hidden!).
    - **4 Distinct States:**
      - `Idle`: calm subtle 1px hairline ring + gentle breathing scale (`1.00..1.03`), character default expression.
      - `Listening`: smooth harmonic multi-ring waveform **modulated directly by real microphone RMS level** + elapsed timer (`00:04` in `tnum` monospace), accent pulse, expression `Attentive`.
      - `Thinking`: slow rotating segmented arc around avatar, expression `Curious`, status `"Çözümleniyor..."` / `"Düşünüyor..."`.
      - `Speaking`: warm fluid acoustic wave ring while `VoiceSpeaker` plays Piper TTS, expression `Happy`, status `"Konuşuyor..."`.
  - **Live Subtitle / Transcript Strip & Shared Session Policy [Engineering Call]:**
    - Centered 2–3 line caption box (`max-width: 620px`, `16px`) showing user transcript and live assistant spoken reply. Every voice turn appends directly to the active `LocalMemoryStore` session.
    - Voice turns run cleanly through the active/focused single character (preserving memory, brain mode, and semantic prompt enhancer). If a reply produces an interactive approval card (`command_proposals`, `file_proposals`, `plan_cards`) or a generated image, `VoiceStage` keeps flowing without breaking and surfaces a quiet pill button: **`"Sohbette görüntüle (onay / görsel hazır)"`** that jumps directly to Workspace.
  - **Bottom Tactile Control Dock (3–4 Controls, Zero Clutter):**
    - **`Sustur / Mute`** toggle (silences TTS playback while displaying live spoken captions)
    - **Primary Circular Action Button (`Konuş / Gönder / Kes` — bound to `Spacebar`):** Idle -> Start listening; Listening -> Stop & send immediately; Speaking -> Instant barge-in (`VoiceSpeaker::stop()`) and resume listening!
    - **`Eller Serbest / Hands-Free`** toggle: enables automatic VAD silence-endpointing AND automatically re-arms listening `600ms` after TTS finishes speaking until toggled off or user leaves `VoiceStage`.
    - **`Ses Ayarları / Voice Pack`** shortcut -> opens Studio Settings on `Ses & Beyin`.

---

## 7. Verification Strategy

1. **Automated Unit Tests (`cargo test` across `solar-common`, `solar-shell`, `solar-core`, `solar-session`, `blaze-akrep-ui`):**
   - `BlazeAppearanceConfig` TOML migration from legacy `studio_theme`, WCAG accent contrast calculation (`>= 4.5:1`), concentric radius math, CSS generation for all 8 themes (Dark, Light, Frosted Dark, Frosted Light), and Niri KDL blur block insert/remove roundtrip + `niri validate` check + We10X rollback preservation.
   - `VoiceStage` state machine transitions (`Idle -> Listening -> Thinking -> Speaking -> Idle/HandsFree`, barge-in interrupt, mute behavior).
2. **Packaging, Ownership & Audit Regressions:**
   - Rebuild & strip `solar-shell`, `solar-settings`, `solar-core`, `solar-session`, `akrep-ui`; verify zero `/home/<user>` strings; run `packaging/check_ownership.py`, `tests/test_audit_regressions.py`, `./packaging/build-rpms.sh`, and `rpm -K` on all RPMs.
3. **Mandatory Live QEMU Visual Verification (Both UEFI OVMF & Legacy BIOS):**
   - Install freshly built signed `solarui` + `blaze-akrep-ui` RPMs into live QEMU guest and visually inspect real screenshots (`read_file`) of:
     1. **Blaze AI Motion — Koyu Buzlu Cam (Real Niri GPU Blur over desktop wallpaper!)**
     2. **Blaze AI Motion — Açık Tema (Porselen Açık / Açık Buzlu Cam)**
     3. **Blaze AI Motion — Sesli Sohbet Sahnesi (`VoiceStage`)**
     4. **SolarUI Ayarları — Görünüm & Tema (Light + Frosted Glass controls)**
     5. **Akrep Güvenlik Merkezi — Synced Light / Frosted Glass Theme**
     6. **Legacy BIOS Live Desktop & Studio verification**

---

## 8. What's Left to the Builder

- Exact CSS selector names and internal widget refactoring details inside `living_flow.rs`, `studio_theme.rs`, `settings_gui.rs`, `blaze-akrep-ui/src/themes/solarui.rs`, and `berp-recovery/style.css`, provided all 8 themes, concentric radius math, 4px grid, and live hot-reload invariants are upheld.
- Exact Cairo Bezier/sine parameters for the `VoiceStage` 30fps acoustic wave ring (must pause timer completely when `VoiceStage` is hidden).
- Choice of default accent swatch for brand-new installations (preserve existing `#38bdf8` in Studio or `#e0573c` Blaze Ember when user has not customized — builder documents exact default in config tests).
