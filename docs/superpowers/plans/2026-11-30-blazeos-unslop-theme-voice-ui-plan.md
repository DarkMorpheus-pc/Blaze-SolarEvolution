# BlazeOS System-Wide Design Refresh, Unified Theme Engine & Voice Chat Stage — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build one unified `solar-common` appearance engine (4 Dark, 2 Light, 2 Real Niri GPU Frosted Glass themes + 6 accents + concentric radii + 4px rhythm), apply Unslop/Better-UI/Designer-Skills polish with live cross-app hot-reload across Blaze AI Motion, Solar Omnibar, SolarUI Settings (+ Live Preview card), Akrep (+ Cairo Security Posture Ring), Welcome, Snap, Installer, and BERP Recovery, and add a dedicated real-time PCM RMS/VAD Hands-Free Voice Chat Stage.

**Architecture:** `solar_common::theme` computes deterministic WCAG-checked `ResolvedThemeTokens` from `[appearance]` in `~/.config/solarui/config.toml` (auto-migrated from legacy `[omnibar.studio_theme]`). `solar-shell/src/appearance_sync.rs` maintains an explicit managed Niri `background-effect` block (`blur true; xray true` for Frosted Glass, explicit `blur false` when off/Legacy, preserving We10X `0px` corners and `PreWe10xSnapshot`) plus GSettings/GTK4 color-scheme sync. Each GTK4 app mounts a live 600ms mtime `ThemeWatcher` swapping its display `CssProvider` in-place, and `voice_pipeline.rs` + `voice_stage.rs` add live 16 kHz PCM RMS metering, 1.4s trailing-silence VAD auto-endpointing, and a 240x240 Cairo reactive Voice Chat Stage.

**Tech Stack:** Rust 2021, GTK4 (`gtk4 0.11` / GTK 4.24 on Fedora 45), Cairo (`cairo-rs`), Niri 26.04 (`ext_background_effect` / `background-effect`), PipeWire `pw-record`, Piper TTS, Whisper STT / Gemini audio fallback, Python 3 (`berp-recovery-gui`), RPM 6.1+ EdDSA signing, KVM QEMU (UEFI OVMF + Legacy BIOS).

**Spec:** [2026-11-30-blazeos-unslop-theme-voice-ui-design.md](file:///home/darkmorpheus/BlazeFedora/docs/superpowers/specs/2026-11-30-blazeos-unslop-theme-voice-ui-design.md)

## Global Constraints
- Strictly zero `/home/<user>` developer paths in Rust sources, compiled binaries, scripts, or specs.
- Strictly zero emojis in UI copy, docs, comments, or commit messages.
- Pin `font-variation-settings: "opsz" 14` on DM Sans across Studio/Settings CSS to prevent GTK4 VulkanRenderer top glyph clipping.
- Every new user-facing string MUST be bilingual TR/EN via `solar_common::t(tr, en)`.
- Maintain 100% `packaging/check_ownership.py` classification, `rpm -K` EdDSA verification, and `we10x_profile.rs` rollback / `niri validate` compatibility.
- Visually verify freshly built signed RPMs in live KVM QEMU (BOTH UEFI OVMF and Legacy BIOS) via `read_file` before declaring complete.

## Review Focus
1. **Legacy `config.toml` without `[appearance]`** — must migrate existing `[omnibar.studio_theme]` preset/accent/radius/density cleanly without dropping settings or failing on `glass_code_graphite` (tested in Task 1).
2. **Blur disabled or `PerformanceProfile::Legacy` when a global blur rule exists in `niri.kdl`** — must emit explicit `background-effect { blur false }` on matched BlazeOS `app-id`s and preserve We10X `0px` corners + `PreWe10xSnapshot` (tested in Task 2).
3. **Low-contrast accent/text pairs on Light & Frosted Glass** — WCAG relative luminance must automatically pick `#09090b` vs `#ffffff` foreground text (`>= 4.5:1`) and clamp `glass_opacity_pct` to `62..=92` (tested in Task 1).
4. **BERP Recovery running as `root` with unmounted target disk or missing user config** — `/api/theme` must scan `{target_root}/home/*/.config/solarui/config.toml` safely without crashing and fall back cleanly to Obsidian Dark (tested in Task 5).
5. **VoiceStage VAD on continuous silence, background noise, or abrupt barge-in** — noise-floor calibration must prevent false triggers, 45s safety cap must prevent runaway recording, and hiding VoiceStage must stop the 30fps Cairo timer (tested in Task 6).

---

### Task 1: Shared `solar-common` Unified Appearance & Token Engine

**Files:**
- Create: `solarui/crates/solar-common/src/theme.rs`
- Modify: `solarui/crates/solar-common/src/lib.rs`
- Modify: `solarui/crates/solar-common/src/config.rs`

**Interfaces:**
- Produces:
  - `solar_common::theme::{BlazeThemePreset, BlazeAppearanceConfig, BlazeAccentSwatch, ResolvedThemeTokens, BLAZE_ACCENT_SWATCHES, resolve_theme_tokens, accent_fg_for_hex, wcag_contrast_ratio, hex_to_rgb}`
  - `SolarConfig.appearance: BlazeAppearanceConfig` and `SolarConfig::effective_appearance(&self) -> BlazeAppearanceConfig`
  - Backward-compatible `StudioThemePreset` / `StudioThemeConfig` bidirectional conversion (`From` / `Into`)

- [ ] **Step 1:** Write unit tests in `solar-common/src/theme.rs` verifying all 8 presets (`is_light`, `is_glass`), legacy `glass_code_graphite` alias -> `FrostedDark`, WCAG contrast `>= 4.5` on every accent swatch, concentric radii (`radius_card == radius_inner + pad`), opacity clamping (`62..=92`), and legacy `[omnibar.studio_theme]` migration into `SolarConfig::effective_appearance()`.
- [ ] **Step 2:** Implement `solar-common/src/theme.rs`, wire `pub mod theme;` in `lib.rs`, and add `[appearance]` + migration in `config.rs`.
- [ ] **Step 3:** Run `cargo test -p solar-common` inside `localhost/blaze-f45-rust:latest` — expected: all tests PASS.

---

### Task 2: Native Niri GPU Blur Sync & GTK Color-Scheme Manager

**Files:**
- Create: `solarui/crates/solar-shell/src/appearance_sync.rs`
- Modify: `solarui/crates/solar-shell/src/main.rs`
- Modify: `blazeos_custom_apps/etc/solarui/niri.kdl`
- Modify: `blazeos_custom_apps/etc/skel/.config/niri/config.kdl`

**Interfaces:**
- Consumes: `solar_common::theme::{BlazeAppearanceConfig, resolve_theme_tokens}`, `SolarConfig`
- Produces:
  - `appearance_sync::apply_managed_blur_block(raw_kdl: &str, cfg: &SolarConfig) -> String`
  - `appearance_sync::sync_system_appearance(cfg: &SolarConfig)` (updates `niri.kdl`, `PreWe10xSnapshot` if active, `gtk-4.0/settings.ini` non-destructively, and `gsettings color-scheme`)
  - `appearance_sync::install_live_theme_watcher<F: Fn(&BlazeAppearanceConfig) + 'static>(on_change: F)`

- [ ] **Step 1:** Write unit tests in `appearance_sync.rs` verifying: (a) Frosted Glass emits `blur { passes ... }` + `background-effect { blur true; xray true }` with `geometry-corner-radius 0` under We10X and `tokens.radius_window` under Noctalia; (b) Solid theme or `glass_blur_enabled = false` or `PerformanceProfile::Legacy` emits explicit `background-effect { blur false }`; (c) generated KDL passes `niri validate`; (d) `sync_gtk4_settings_ini` preserves `gtk-cursor-theme-name=Moga-Cursor`.
- [ ] **Step 2:** Implement `appearance_sync.rs`, export `pub mod appearance_sync;` in `main.rs`, and update legacy `xray false` -> `xray true` in `etc/solarui/niri.kdl` and `etc/skel/.config/niri/config.kdl`.
- [ ] **Step 3:** Run `cargo test -p solar-shell appearance_sync` + `we10x_profile` inside `localhost/blaze-f45-rust:latest` — expected: PASS.

---

### Task 3: Cross-App Living Flow, Blaze AI Motion Theme Studio, SolarUI Settings Live Preview, Omnibar, Welcome, Snap & Installer

**Files:**
- Modify: `solarui/crates/solar-shell/src/living_flow.rs`
- Modify: `solarui/crates/solar-shell/src/studio_theme.rs`
- Modify: `solarui/crates/solar-shell/src/studio_views.rs`
- Modify: `solarui/crates/solar-shell/src/settings_gui.rs`
- Modify: `solarui/crates/solar-shell/src/omnibar.rs`
- Modify: `solarui/crates/solar-shell/src/welcome_gui.rs`
- Modify: `solarui/crates/solar-shell/src/snap_gui.rs`
- Modify: `solarui/crates/solar-shell/src/installer_gui.rs`

**Interfaces:**
- Consumes: `solar_common::theme::*`, `crate::appearance_sync::*`
- Produces:
  - `living_flow::generate_living_flow_css(cfg: &BlazeAppearanceConfig) -> String`
  - `living_flow::install_live_living_flow_theme(extra_css: String)`
  - Upgraded `studio_theme::generate_studio_gtk4_css` supporting all 8 presets (Dark, Light, Frosted Dark, Frosted Light), concentric radii, 3-layer Light shadows, 1px pure black/white image outlines, `"opsz" 14` pin
  - Live interactive **Appearance & Frosted Glass Preview Card** widget in `settings_gui.rs` + `PerformanceProfile::Legacy` blur hook

- [ ] **Step 1:** Refactor `living_flow.rs` to generate token-driven CSS for Dark, Light, Frosted Dark, and Frosted Light + attach live `ThemeWatcher` (preserving `apply_living_flow_theme` signature so all callers automatically become theme-aware & live-reloading!).
- [ ] **Step 2:** Upgrade `studio_theme.rs` and `studio_views.rs` Theme Studio to edit `SolarConfig.appearance` (grouped Dark / Light / Frosted Glass cards, 6 accents, Niri GPU Blur switch + passes/opacity sliders, concentric radii, density) and call `sync_system_appearance` on change.
- [ ] **Step 3:** Add the **"Görünüm & Tema / Appearance & Theme"** section + **Live Interactive Appearance & Frosted Glass Preview Card** to `settings_gui.rs` (plus `PerformanceProfile::Legacy` -> `glass_blur_enabled = false`), and polish `omnibar.rs` / `snap_gui.rs` / `welcome_gui.rs` / `installer_gui.rs` with Unslop & Better-UI concentric radii, 4px rhythm, and light-mode readability.
- [ ] **Step 4:** Run `cargo test -p solar-shell` — expected: all tests PASS.

---

### Task 4: Akrep Security Center (`blaze-akrep-ui`) Unified Theme, Live Watcher & Cairo Security Posture Ring

**Files:**
- Modify: `solarui/crates/blaze-akrep-ui/Cargo.toml`
- Modify: `solarui/crates/blaze-akrep-ui/src/themes/solarui.rs`
- Modify: `solarui/crates/blaze-akrep-ui/src/main.rs`
- Modify: `solarui/crates/blaze-akrep-ui/src/pages/overview.rs`

**Interfaces:**
- Consumes: `solar_common::theme::{BlazeAppearanceConfig, resolve_theme_tokens}`, `SolarConfig::load()`
- Produces:
  - `themes::solarui::generate_akrep_css(cfg: &BlazeAppearanceConfig) -> String`
  - `themes::solarui::install_live_akrep_theme()` (live 600ms mtime watcher + `gtk4::Settings` dark/light flip + redraw trigger callback)
  - Cairo **Security Posture Ring** `DrawingArea` in `pages/overview.rs` displaying `X/Y` core controls (`tnum`) + live defense status strip (`SELinux`, `Firewall`, `Flatpak`, `ClamAV`)

- [ ] **Step 1:** Add `solar-common = { workspace = true }` to `blaze-akrep-ui/Cargo.toml` and write unit tests in `themes/solarui.rs` verifying Dark, Light, Frosted Dark, and Frosted Light CSS generation with readable foregrounds and semantic defense colors.
- [ ] **Step 2:** Implement `generate_akrep_css` + live `config.toml` mtime watcher in `themes/solarui.rs` and wire into `main.rs`.
- [ ] **Step 3:** Add the theme-aware Cairo **Security Posture Ring** widget + Unslop/Better-UI concentric polish to `pages/overview.rs`.
- [ ] **Step 4:** Run `cargo test -p blaze-akrep-ui` — expected: PASS.

---

### Task 5: BERP Recovery GUI (`berp-recovery-gui`) Theme Sync & Light/Glass CSS

**Files:**
- Modify: `blazeos_custom_apps/usr/bin/berp-recovery-gui`
- Modify: `blazeos_custom_apps/usr/share/berp-recovery/style.css`
- Modify: `blazeos_custom_apps/usr/share/berp-recovery/index.html`
- Modify: `blazeos_custom_apps/usr/share/berp-recovery/app.js`

**Interfaces:**
- Produces: `GET /api/theme` returning `{"preset": "...", "is_light": bool, "is_glass": bool, "accent_hex": "#..."}` resolved by scanning `{target_root}/home/*/.config/solarui/config.toml` -> `/home/*` -> `/root` -> Obsidian Dark fallback; quiet header theme toggle pill (`Koyu / Açık / Cam`) in BERE topbar.

- [ ] **Step 1:** Add `resolve_recovery_theme()` + `GET /api/theme` endpoint in `berp-recovery-gui` (pure stdlib `tomllib` / safe parser, zero crash when disk unmounted).
- [ ] **Step 2:** Add Light (`porcelain-light`, `warm-paper-light`) and Frosted Glass (`frosted-dark`, `frosted-light`) `[data-theme]` CSS variable sets + concentric radii & 3-layer Light shadows in `style.css`, and wire auto-fetch + manual header toggle pill in `index.html` + `app.js`.
- [ ] **Step 3:** Verify `berp-recovery-gui` Python AST (`ast.parse`) and test `resolve_recovery_theme()` against temp Dark/Light/Glass/missing `config.toml` fixtures.

---

### Task 6: Real-Time PCM RMS/VAD Audio Capture & Dedicated Voice Chat Stage (`VoiceStage`)

**Files:**
- Modify: `solarui/crates/solar-shell/src/voice_pipeline.rs`
- Create: `solarui/crates/solar-shell/src/voice_stage.rs`
- Modify: `solarui/crates/solar-shell/src/main.rs`
- Modify: `solarui/crates/solar-shell/src/studio_views.rs`
- Modify: `solarui/crates/solar-shell/src/omnibar.rs`

**Interfaces:**
- Produces:
  - `voice_pipeline::{VadState, ActiveRecording::start_streaming_with_vad(hands_free: bool) -> Result<(ActiveRecording, Arc<AtomicU32>, async_channel::Receiver<()>), String>, compute_pcm16_rms(samples: &[i16]) -> f32, VadTracker}`
  - `voice_stage::{VoiceStageState, VoiceStageWidget, build_voice_stage(...)}`
  - `StudioViewId::Voice` + top bar / composer `"Sesli Sohbet / Voice"` button + `Ctrl+Shift+V` shortcut

- [ ] **Step 1:** Write unit tests in `voice_pipeline.rs` for `compute_pcm16_rms`, `VadTracker` noise-floor calibration (250ms), speech onset, 1400ms trailing-silence auto-endpoint trigger, silence-only non-trigger, and 45s safety cap + WAV header writer.
- [ ] **Step 2:** Implement PCM streaming `ActiveRecording::start_streaming_with_vad` & `VadTracker` in `voice_pipeline.rs` (preserving existing `ActiveRecording::start()` API for backward compatibility!).
- [ ] **Step 3:** Implement `voice_stage.rs` (240x240 Cairo Reactive Voice Ring gated on `is_visible()` so 0% CPU when hidden, centered 112px `CompanionAvatarWidget`, live 2–3 line caption synced to `LocalMemoryStore`, Spacebar start/send/barge-in, Mute, Hands-Free 600ms auto-rearm loop, and non-blocking `"Sohbette görüntüle (onay / görsel hazır)"` handoff pill) and wire `StudioViewId::Voice` into `studio_views.rs` & `omnibar.rs`.
- [ ] **Step 4:** Run `cargo test -p solar-shell` — expected: all tests PASS.

---

### Task 7: Release Build, Signed RPMs, Audit Regressions & Live QEMU (UEFI + BIOS) Visual Verification

**Files:**
- Modify: `packaging/specs/solarui.spec` (bump to `5.05.1-15`)
- Modify: `packaging/specs/blaze-akrep.spec` (bump to `1.0.0-4`)
- Modify: `packaging/specs/blaze-recovery.spec` (bump to `5.05.1-4`)
- Modify: `packaging/specs/solarui-config.spec` (bump to `5.05.1-8`)
- Modify: `tests/test_audit_regressions.py`

- [ ] **Step 1:** Run full `cargo test -p solar-common -p solar-shell -p solar-core -p solar-session -p blaze-akrep-ui` inside `localhost/blaze-f45-rust:latest`.
- [ ] **Step 2:** Build stripped release binaries (`solar-shell`, `solar-settings`, `solar-core`, `solar-session`, `akrep-ui`), stage into `blazeos_custom_apps/usr/bin/`, verify zero `/home/<user>` paths, update spec changelogs + `tests/test_audit_regressions.py`, run `packaging/check_ownership.py`, `unittest tests.test_audit_regressions`, `./packaging/build-rpms.sh`, and `rpm -K`.
- [ ] **Step 3:** Boot live **UEFI OVMF** and **Legacy BIOS** KVM QEMU VMs, install freshly built signed `solarui` + `blaze-akrep-ui` + `solarui-config` RPMs, and capture + visually inspect (`read_file`) real screenshots of:
  1. Blaze AI Motion — **Koyu Buzlu Cam** (real Niri GPU blur over desktop wallpaper!)
  2. Blaze AI Motion — **Porselen Açık** / **Açık Buzlu Cam**
  3. Blaze AI Motion — **Sesli Sohbet Sahnesi (`VoiceStage`)**
  4. SolarUI Ayarları — **Görünüm & Tema + Canlı Önizleme Kartı**
  5. Akrep Güvenlik Merkezi — **Cairo Güvenlik Halkası + Senkron Açık/Buzlu Cam Tema**
  6. Legacy BIOS live desktop & Studio verification
- [ ] **Step 4:** Create walkthrough artifact with embedded QEMU screenshots and deliver final report.
