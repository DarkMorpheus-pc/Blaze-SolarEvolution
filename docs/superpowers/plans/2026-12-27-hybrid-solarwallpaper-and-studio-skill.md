# BlazeOS Hybrid SolarWallpaper Engine & `blaze-live-wallpaper-studio` Skill Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Upgrade BlazeOS `SolarWallpaper` with a native Qt6 `.frag.qsb` GPU shader engine (with live Light/Dark theme morphing and 0%-CPU occlusion pause), Xiaomi HyperOS-style chained 60 FPS Transition->Loop handoff, three flagship concept-inspired wallpapers (`prism_squircle`, `silk_wave`, `kinetic_bloom`), a responsive `FlowBox` Settings gallery, and a TDD-verified `blaze-live-wallpaper-studio` skill.

**Architecture:** Pre-compiled Qt6 RHI `.frag.qsb` shaders (`Shader ABI v1`, `std140` binding 0) run directly inside `solarwallpaper-bg/shell.qml` via `ShaderEffect` + `FrameAnimation` (HW GPU) or throttled `Timer` (SW/QEMU `llvmpipe`) with zero new ISO RPM dependencies, driven by `swp_state.json` from `solar_wallpaper.rs` and live theme updates from `appearance_sync.rs`. Sculptural 3D bloom clips (`kinetic_bloom_transition.webm` + `kinetic_bloom.webm`) are rendered deterministically via headless Blender 5.3.1 Cycles OptiX (Quadro RTX 4000) and chained at login/logout with zero pose jump.

**Tech Stack:** Rust (`solar-common`, `solar-shell`, GTK4, `niri_ipc`, `serde_json`), Qt6 / QML / Quickshell (`ShaderEffect`, `FrameAnimation`, `QtMultimedia`, `qsb-qt6 6.12.1`), GLSL 440, Blender 5.3.1 Python (`bpy`, Cycles `OPTIX`, AgX), FFmpeg (VP9 CRF 18).

**Spec:** [2026-12-27-hybrid-solarwallpaper-and-studio-skill-design.md](file:///home/darkmorpheus/BlazeFedora/docs/superpowers/specs/2026-12-27-hybrid-solarwallpaper-and-studio-skill-design.md)

## Global Constraints

- Zero new runtime ISO RPM dependencies (`.frag.qsb` compiled at build time via `/usr/bin/qsb-qt6 --qt6`; `ShaderEffect` ships inside `qt6-qtdeclarative`).
- Zero hardcoded `/home/<user>` paths and zero emojis in any source file, script, QML, metadata JSON, skill doc, or commit message.
- Preserve `mask: Region {}` and `exclusionMode: ExclusionMode.Ignore` on every fullscreen Quickshell `PanelWindow` (`solar-wallpaper-bg` and `solar-wallpaper-bottom`).
- Preserve 100% backward compatibility with existing `config.toml` (`[solar_wallpaper] video_path`), legacy built-in `.webm` files lacking `.meta.json` (`solar_eclipse.webm`, `alpine_aurora.webm`), and static wallpaper auto-exit in `wallpaper.rs`.
- Never disable/skip failing tests or ship interactive buttons with fake/empty handlers; out-of-scope or unsupported states must be `sensitive = false` with an explicit localized tooltip.
- Mandatory visual keyframe inspection (`read_file`) for all three wallpapers (including both Light and Dark variants of adaptive shaders and the 6-frame Blender contact sheet before full OptiX render).

## Review Focus

- **Corrupt or path-traversal `.meta.json` entry (`../` or missing entry file):** Catalog discovery must skip malformed or escaping paths cleanly without panicking or breaking valid built-in wallpapers -> pinned in Task 1 tests.
- **Live theme toggle while `Loop` daemon is paused (occluded/GameZone/locked):** `sync_appearance_to_active_loop()` must preserve existing `paused` and `pause_reason` flags in `swp_state.json` rather than unpausing a paused wallpaper -> pinned in Task 2 tests.
- **Standalone custom `.frag.qsb` with no `.meta.json` and no sibling `.poster.{jpg,png}`:** Applying it must succeed cleanly without touching the user's existing static fallback wallpaper, and `sync-sddm` must return a clear descriptive error instead of passing an empty path to `pkexec` -> pinned in Task 1 & Task 2 tests.
- **Shader compilation or `llvmpipe` error in QML:** `ShaderEffect.Error` must keep `posterPath` visible and stop `FrameAnimation`/`Timer` cleanly without black screen or crash -> pinned in Task 3 verification.
- **Rapid `transition-out --action preview` while `mode == Loop`:** Stopping `loop_daemon`, playing reverse rewind, and restarting `loop_daemon` after preview must not race or orphan `quickshell` PIDs -> pinned in Task 2 tests.

---

### Task 1: Metadata Catalog, Shader Asset Detection, and `swp-v3` Pack/Purpose Resolution

**Files:**
- Modify: `solarui/crates/solar-shell/src/solar_wallpaper.rs` (lines 80-460, tests at end)

**Interfaces:**
- Consumes: `solar_common::config::{SolarConfig, SolarWallpaperConfig, SolarWallpaperMode}`
- Produces:
  - `pub enum SolarWallpaperKind { Video, Shader }`
  - `pub enum PackPurpose { Loop, Transition }`
  - `pub struct SolarWallpaperMeta { id, kind, title_tr, title_en, entry, transition_video, poster, poster_dark, poster_light, thumb, supports_transition, theme_adaptive, fps_hw, fps_sw, speed, accent_reactive, sort_order }`
  - `pub struct BuiltinSolarWallpaper` (extended with `kind: SolarWallpaperKind`, `supports_transition: bool`, `theme_adaptive: bool`, `fps_hw: u32`, `fps_sw: u32`, `poster_path: Option<String>`, `transition_video_path: Option<String>`, `title_tr: String`, `title_en: String`, `id: String`)
  - `pub fn is_shader_path(path: &Path) -> bool`
  - `pub fn is_supported_wallpaper_asset(path: &Path) -> bool`
  - `pub fn load_meta_for_asset(asset_path: &Path) -> Option<SolarWallpaperMeta>`
  - `pub fn resolve_effective_poster(asset_path: &Path, is_dark: bool) -> Option<PathBuf>`
  - `pub fn resolve_source_video_for_purpose(asset_path: &Path, purpose: PackPurpose) -> PathBuf`
  - `pub fn pack_cache_key_for_purpose(path: &Path, purpose: PackPurpose) -> String`
  - `pub fn discover_solarwallpapers_in(dirs: &[PathBuf]) -> Vec<BuiltinSolarWallpaper>`
  - `pub fn list_builtin_solarwallpapers() -> Vec<BuiltinSolarWallpaper>`
  - `pub fn load_pack_for_purpose(cfg: &SolarWallpaperConfig, cache_base: &Path, purpose: PackPurpose) -> Option<SolarWallpaperPack>`

- [ ] **Step 1: Write failing unit tests in `solar_wallpaper.rs`**

Add tests pinning:
- `shader_path_detection_accepts_frag_qsb_and_rejects_raw_frag` (`prism.frag.qsb` -> true, `prism.frag` -> false, `clip.webm` -> false).
- `discover_solarwallpapers_loads_meta_json_skips_corrupt_and_traversal_and_keeps_legacy_webm` (temp dir with valid shader `.meta.json`, corrupt JSON, `../escape.frag.qsb` traversal entry, and legacy `solar_eclipse.webm` without `.meta.json`; asserts deterministic `sort_order`, valid shader & legacy video returned, corrupt/traversal ignored).
- `resolve_effective_poster_selects_dark_light_or_sibling_and_none_for_standalone` (verifies `poster_dark` vs `poster_light` selection, sibling `<stem>.poster.jpg` fallback, and `None` when standalone `.frag.qsb` has no poster).
- `pack_cache_key_separates_loop_and_transition_and_resolves_transition_video` (verifies `swp-v3:loop:` != `swp-v3:transition:` and `resolve_source_video_for_purpose` returns `kinetic_bloom_transition.webm` for `Transition` and `kinetic_bloom.webm` for `Loop`).

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test --manifest-path solarui/Cargo.toml -p solar-shell solar_wallpaper::tests`
Expected: FAIL (missing types/functions).

- [ ] **Step 3: Implement catalog types, `.meta.json` loader, safe path sanitizer, poster resolver, and purpose-aware pack cache**

In `solarui/crates/solar-shell/src/solar_wallpaper.rs`:
- Define `SolarWallpaperKind`, `PackPurpose`, `SolarWallpaperMeta` (with sensible serde defaults: `fps_hw = 60` for shader / `24` for video, `fps_sw = 12`, `speed = 1.0`, `sort_order = 100`).
- Reject relative paths containing `..` or absolute paths escaping the metadata directory in a helper `resolve_safe_meta_file(dir: &Path, rel: &str) -> Option<PathBuf>`.
- `discover_solarwallpapers_in(dirs: &[PathBuf])`: scans `*.meta.json` first (deduplicating by `id` so user overrides can coexist), then appends legacy `solar_eclipse` and `alpine_aurora` if present and not already listed via `.meta.json`, sorted by `(sort_order, id)`.
- `list_builtin_solarwallpapers()` calls `discover_solarwallpapers_in` with `[BUILTIN_SOLARWALLPAPERS_DIR, user_wallpapers_dir()]`.
- `load_meta_for_asset(asset_path)`: looks for `<stem>.meta.json` (handling double-extension `.frag.qsb` -> `<id>.meta.json`) or scans sibling `*.meta.json` matching `entry` filename.
- `prepare_video_pack_in_mode_for_purpose(video_path, cache_base, need_reverse, purpose)`: uses `resolve_source_video_for_purpose`, `pack_cache_key_for_purpose`, preserves native FPS for built-in `.webm` clips when generating `reverse.webm` (do not clamp to 24fps!). Keep existing `prepare_video_pack_in_mode` delegating cleanly so existing callers/tests stay green.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test --manifest-path solarui/Cargo.toml -p solar-shell solar_wallpaper::tests`
Expected: PASS (all existing + 4 new tests pass).

- [ ] **Step 5: Commit**

```bash
git add solarui/crates/solar-shell/src/solar_wallpaper.rs
git commit -m "feat(solar-wallpaper): add metadata catalog, shader asset detection, and purpose-aware packs"
```

---

### Task 2: Hybrid Shader Backend, Live Theme Push, and HyperOS Chained `Transition -> Loop` Handoff

**Files:**
- Modify: `solarui/crates/solar-shell/src/solar_wallpaper.rs` (lines 605-1950 + tests)
- Modify: `solarui/crates/solar-shell/src/appearance_sync.rs` (lines 885-1055)
- Modify: `solarui/crates/solar-shell/src/main.rs` (lines 1204-1275)

**Interfaces:**
- Consumes: Task 1 interfaces + `solar_common::config::SolarConfig::effective_appearance()`
- Produces:
  - Extended `WallpaperRuntimeState` (`shader_path: Option<String>`, `shader_speed: f32`, `shader_software_mode: bool`, `dark_mode: bool`, `accent_hex: String`)
  - `pub fn sync_appearance_to_active_loop_in(rt: &Path, cfg: &SolarConfig) -> bool`
  - `pub fn sync_appearance_to_active_loop(cfg: &SolarConfig)`
  - `pub fn should_chain_login_transition(cfg: &SolarWallpaperConfig, already_played: bool) -> bool`
  - `pub fn sync_active_wallpaper_to_sddm() -> Result<()>`
  - Adaptive `probe_video_fps_clamped(path: &Path, max_fps: u32) -> u32`

- [ ] **Step 1: Write failing unit tests in `solar_wallpaper.rs`**

Add tests pinning:
- `shader_runtime_state_roundtrips_and_appearance_sync_preserves_pause_state`: writes a paused `swp_state.json` (`backend: "shader"`, `paused: true`, `pause_reason: Some("workspace_occluded")`, `dark_mode: true`), calls `sync_appearance_to_active_loop_in(&rt, &light_cfg)`, asserts `dark_mode == false`, `accent_hex == light_cfg.accent`, `paused == true`, and `pause_reason == Some("workspace_occluded")`!
- `apply_mode_normalizes_transition_to_loop_for_shader_assets`: helper `effective_mode_for_asset(SolarWallpaperMode::Transition, SolarWallpaperKind::Shader) == SolarWallpaperMode::Loop`.
- `chained_login_transition_triggers_in_loop_mode_only_when_transition_video_exists_and_not_yet_played`: tests `should_chain_login_transition` across `Loop` + `transition_video` (true when unplayed, false when already played), `Loop` without `transition_video` (false), and `Shader` (false).
- `standalone_shader_without_poster_rejects_sddm_sync_cleanly`: asserts `resolve_sddm_frame_path_for_cfg` returns `Err` with descriptive message when standalone `.frag.qsb` has no poster, and returns `poster_dark`/`poster_light` when present, and returns `transition` pack `first_frame` for `kinetic_bloom` even when `mode == Loop`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test --manifest-path solarui/Cargo.toml -p solar-shell solar_wallpaper::tests`
Expected: FAIL.

- [ ] **Step 3: Implement Hybrid Shader loop, live theme push, and HyperOS chained login/logout handoff**

1. In `solar_wallpaper.rs`:
   - Add `shader_path`, `shader_speed`, `shader_software_mode`, `dark_mode`, `accent_hex` to `WallpaperRuntimeState` with backward-compatible `#[serde(default)]` attributes.
   - In `apply_solar_wallpaper_mode`:
     - Normalize `mode = effective_mode_for_asset(mode, kind)`.
     - For `SolarWallpaperKind::Shader` in `Loop` mode: do NOT invoke `ffmpeg`! Resolve `poster = resolve_effective_poster(&vp, !cfg.effective_appearance().preset.is_light())`; if `Some(p)` apply it via `apply_wallpaper_preserve_video_mode(&p, true)`, else leave existing static wallpaper untouched! Save config and spawn `loop_daemon`.
     - For `SolarWallpaperKind::Video` in `Transition` mode: prepare `PackPurpose::Transition` pack (`need_reverse = true`), rest desktop on `pack.last_frame`.
     - For `SolarWallpaperKind::Video` in `Loop` mode: prepare `PackPurpose::Loop` pack (`need_reverse = false`), use `meta.poster` (open bloom) if available else `pack.first_frame` as static fallback, and spawn `loop_daemon`.
   - In `run_loop_daemon`:
     - If `is_shader_path(&vp)`: skip `load_active_pack()` / `ffmpeg` / `frame_ring` completely! Write `backend: "shader"`, `shader_path: Some(vp)`, `shader_speed`, `shader_software_mode: matches!(tier, GpuDecodeTier::SoftwareAdaptive)`, `fps: if sw { meta.fps_sw } else { meta.fps_hw }`, `dark_mode`, `accent_hex`, and `poster_path`. Keep the exact same Niri occlusion / GameZone / lock / DPMS / battery / power-save event loop! Re-read `dark_mode`/`accent_hex` from `SolarConfig::load()` on every state snapshot write so pause/resume never reverts a live theme switch.
   - Implement `sync_appearance_to_active_loop_in(&rt, cfg)` & `sync_appearance_to_active_loop(cfg)`: reads `swp_state.json`, checks `backend == "shader"` (and daemon PID alive when using default runtime dir), updates `dark_mode`, `accent_hex`, and theme-matched `poster_path` while preserving `paused` and `pause_reason`, and atomically writes `swp_state.json`.
   - Call `crate::solar_wallpaper::sync_appearance_to_active_loop(cfg);` from `appearance_sync::sync_system_appearance_in_home` (when `run_external_cmds == true`) and `appearance_sync::sync_system_appearance`.
   - Implement HyperOS chained `handle_session_start()`:
     - When `mode == Loop` and `should_chain_login_transition(&cfg, stamp.exists())`:
       1. Write `solarwallpaper-login.played` stamp.
       2. Sync Niri layer rules (`sync_system_appearance_headless`), apply open-bloom static fallback, and pre-warm `spawn_detached_loop_daemon(200)` behind the transition window.
       3. Run `run_transition_player(TransitionDirection::Forward, PostTransitionAction::None)` so the fullscreen 60 FPS unfold plays from Frame 0 -> Frame 179 and fades smoothly (`220ms`) straight into the already-running `kinetic_bloom.webm` loop underneath!
   - Update `run_transition_player(direction, action)`:
     - Always load `PackPurpose::Transition` pack (`need_reverse = direction == Reverse`).
     - If `direction == Reverse`, check if `loop_daemon` PID is alive; if so, record `resume_loop_after_preview = (action == PostTransitionAction::None && SolarConfig::load().solar_wallpaper.mode == SolarWallpaperMode::Loop)` and call `stop_loop_daemon()` cleanly before presenting the open-bloom frame.
     - On `HardwareGpu`, probe source clip FPS via `ffprobe` (clamped `24..=60`) at `1920x1080`; on `SoftwareAdaptive`, use `1280x720 @ 15 FPS`.
     - After reverse preview finishes, if `resume_loop_after_preview`, spawn `spawn_detached_loop_daemon(150)`.
   - Implement `sync_active_wallpaper_to_sddm()` and wire `main.rs`'s `"sync-sddm"` subcommand to call it.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test --manifest-path solarui/Cargo.toml -p solar-shell`
Expected: PASS (0 failures across entire `solar-shell` crate).

- [ ] **Step 5: Commit**

```bash
git add solarui/crates/solar-shell/src/solar_wallpaper.rs solarui/crates/solar-shell/src/appearance_sync.rs solarui/crates/solar-shell/src/main.rs
git commit -m "feat(solar-wallpaper): add shader runtime backend, live theme sync, and HyperOS chained transitions"
```

---

### Task 3: Quickshell `ShaderEffect` Backend with Smooth 450ms Theme Morph & `llvmpipe` Fallback

**Files:**
- Modify: `blazeos_custom_apps/usr/share/solarui/solarwallpaper-bg/shell.qml`

**Interfaces:**
- Consumes: `$XDG_RUNTIME_DIR/solar/swp_state.json` schema from Task 2; `.frag.qsb` conforming to Shader ABI v1 (`uTime`, `uSpeed`, `uDarkMode`, `uResolution`, `uAccent`).
- Produces: Multi-monitor `WlrLayer.Background` (`solar-wallpaper-bg`, `mask: Region {}`) + optional `WlrLayer.Bottom` (`solar-wallpaper-bottom`, `mask: Region {}`) supporting `"shader"`, `"qtmultimedia"`, and `"frame_ring"`.

- [ ] **Step 1: Update `shell.qml` state properties and `FileView` parser**

Add root properties:
- `property string shaderPath: ""`
- `property real shaderSpeed: 1.0`
- `property bool shaderSoftwareMode: false`
- `property bool darkMode: true`
- `property string accentHex: "#38bdf8"`
- `property bool shaderFailed: false`
- `property real shaderTime: 0.0`

Parse `st.shader_path`, `st.shader_speed`, `st.shader_software_mode`, `st.dark_mode`, `st.accent_hex` in `stateView.onLoaded`; reset `shaderFailed = false` whenever `shaderPath` changes to a new path.

- [ ] **Step 2: Add centralized clock drivers (`FrameAnimation` for HW GPU, throttled `Timer` for SW GPU) and smooth `animatedDarkMode`**

In `ShellRoot` (so all multi-monitor surfaces stay perfectly phase-locked!):
- `property real animatedDarkMode: root.darkMode ? 1.0 : 0.0` with `Behavior on animatedDarkMode { NumberAnimation { duration: 450; easing.type: Easing.InOutCubic } }`
- `readonly property bool shaderClockActive: root.backend === "shader" && !root.shaderFailed && root.shaderPath.length > 0 && !root.isPaused`
- `FrameAnimation { id: shaderFrameAnim; running: root.shaderClockActive && !root.shaderSoftwareMode; onTriggered: { root.shaderTime = (root.shaderTime + Math.min(frameTime, 0.1) * root.shaderSpeed) % 3600.0 } }`
- `Timer { id: shaderSwTimer; interval: Math.max(50, Math.round(1000 / Math.max(1, root.frameFps))); repeat: true; running: root.shaderClockActive && root.shaderSoftwareMode; onTriggered: { root.shaderTime = (root.shaderTime + (interval / 1000.0) * root.shaderSpeed) % 3600.0 } }`

- [ ] **Step 3: Add `shaderHost` (`z: 3`) inside `wallpaperLayerBody` with `ShaderEffect` and `Error` fallback**

- `readonly property bool wantShader: root.backend === "shader" && !root.shaderFailed && root.shaderPath.length > 0`
- `Loader` inside `shaderHost` (`active: surface.wantShader`, `anchors.fill: parent`, `z: 3`):
  - Loads a `ShaderEffect` component with `blending: false`, `fragmentShader: "file://" + root.shaderPath`, `property real uTime: root.shaderTime`, `property real uSpeed: root.shaderSpeed`, `property real uDarkMode: root.animatedDarkMode`, `property vector2d uResolution: Qt.vector2d(Math.max(1, width), Math.max(1, height))`, `property color uAccent: Qt.color(root.accentHex || "#38bdf8")`.
  - Sets `opacity: status === ShaderEffect.Compiled ? 1.0 : 0.0`.
  - On `onStatusChanged`: if `status === ShaderEffect.Error`, sets `root.shaderFailed = true` so `imgA`/`imgB` poster remains cleanly displayed with zero crash or black screen.
- Verify `mask: Region {}` remains untouched on both `PanelWindow` declarations.

- [ ] **Step 4: Syntax-verify QML with Quickshell / `qmllint` if available**

Run: `which qmllint qmllint-qt6 2>/dev/null && qmllint-qt6 blazeos_custom_apps/usr/share/solarui/solarwallpaper-bg/shell.qml || true` (full live Quickshell visual verification runs in Task 5 & Task 8 once `.frag.qsb` binaries exist).

- [ ] **Step 5: Commit**

```bash
git add blazeos_custom_apps/usr/share/solarui/solarwallpaper-bg/shell.qml
git commit -m "feat(solarwallpaper-bg): add native Qt6 ShaderEffect backend with 450ms theme morph and SW throttle"
```

---

### Task 4: Responsive `FlowBox` Wallpaper Gallery & Capability-Aware Settings UI

**Files:**
- Modify: `solarui/crates/solar-shell/src/settings_gui.rs` (lines 5617-6004)

**Interfaces:**
- Consumes: Task 1 `list_builtin_solarwallpapers()`, `SolarWallpaperKind`, `is_shader_path`, `resolve_effective_poster`, `load_meta_for_asset`
- Produces: Updated `build_solar_wallpaper_card()` with wrapping `FlowBox` gallery, capability badges, `.frag.qsb` picker support, and honest disabled tooltips on Transition / SDDM controls when inapplicable.

- [ ] **Step 1: Add pure capability-state helper & unit test in `settings_gui.rs` (or `solar_wallpaper.rs`)**

Write test `wallpaper_ui_capabilities_disable_transition_for_shaders_and_sddm_when_poster_missing`:
- Pure struct `WallpaperUiCapabilities { supports_transition: bool, can_sync_sddm: bool, kind: SolarWallpaperKind, badge_tr: String, badge_en: String }` computed by `crate::solar_wallpaper::ui_capabilities_for_asset(path: &Path, is_dark: bool) -> WallpaperUiCapabilities`.
- Verify:
  - Shader with poster -> `supports_transition: false`, `can_sync_sddm: true`.
  - Standalone shader without poster -> `supports_transition: false`, `can_sync_sddm: false`.
  - Video (`kinetic_bloom.webm`) -> `supports_transition: true`, `can_sync_sddm: true`.

- [ ] **Step 2: Run test to verify failure**

Run: `cargo test --manifest-path solarui/Cargo.toml -p solar-shell wallpaper_ui_capabilities`
Expected: FAIL.

- [ ] **Step 3: Implement `ui_capabilities_for_asset` and update `build_solar_wallpaper_card()` in `settings_gui.rs`**

- Replace `builtin_row` horizontal `GtkBox` with `gtk4::FlowBox` (`min_children_per_line: 2`, `max_children_per_line: 3`, `homogeneous: true`, `column_spacing: 10`, `row_spacing: 10`, `selection_mode: gtk4::SelectionMode::None`).
- Each gallery card displays `160x90` thumbnail, localized title, and subtle badge (`GPU Shader · 60 FPS` / `3D Video · 60 FPS` / `Video · 24 FPS`).
- Update file dialog title & filter to `"Video ve Shader dosyaları (*.mp4, *.webm, *.frag.qsb)"` / `"Video & Shader files"` adding `"*.frag.qsb"`.
- Update `btn_trans`, `btn_prev_in`, `btn_prev_out`, and `btn_sync_sddm` sensitivity + localized tooltips both on initial build and inside `apply_mode_async` completion callback whenever the active asset changes!

- [ ] **Step 4: Compile & run tests**

Run: `cargo test --manifest-path solarui/Cargo.toml -p solar-shell`
Expected: PASS (0 warnings/errors in touched code, all tests green).

- [ ] **Step 5: Commit**

```bash
git add solarui/crates/solar-shell/src/solar_wallpaper.rs solarui/crates/solar-shell/src/settings_gui.rs
git commit -m "feat(settings): upgrade SolarWallpaper gallery to FlowBox with shader badges and honest capability guards"
```

---

### Task 5: Adaptive Real-Time GPU Shaders (`prism_squircle` & `silk_wave`) + Compiler/Renderer Tooling

**Files:**
- Create: `solarui/assets/wallpapers/shaders/prism_squircle.frag`
- Create: `solarui/assets/wallpapers/shaders/silk_wave.frag`
- Create: `scripts/build_shader_wallpapers.py`
- Create (compiled outputs):
  - `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/prism_squircle.frag.qsb`
  - `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/prism_squircle.poster.jpg`
  - `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/prism_squircle.poster_dark.jpg`
  - `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/prism_squircle.thumb.jpg`
  - `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/prism_squircle.meta.json`
  - `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/silk_wave.frag.qsb`
  - `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/silk_wave.poster.jpg`
  - `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/silk_wave.poster_light.jpg`
  - `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/silk_wave.thumb.jpg`
  - `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/silk_wave.meta.json`

**Interfaces:**
- Consumes: Shader ABI v1 (`std140`, binding 0) from Section 4.1 & `/usr/bin/qsb-qt6 --qt6`
- Produces: Verified `.frag.qsb` binaries, Light + Dark `1920x1080` posters, `640x360` thumbs, `.meta.json` manifests, and contact-sheet PNGs for visual inspection.

- [ ] **Step 1: Author `prism_squircle.frag` and `silk_wave.frag` conforming to Shader ABI v1**

- `prism_squircle.frag`:
  - Aspect-normalized superellipse SDF (`n = 4.4`), staggered concentric rings sweeping `r = 0.02 -> 1.38` over seamless 10.0s cycle, alternating sharp optical bevel focus and analytical Gaussian defocus waves.
  - Spectral RGB chromatic dispersion: amber-gold/orange on lit bevel crest, electric cobalt-blue/cyan on counter-dispersed shadow bevel, pearlescent white crest glint.
  - Smooth `uDarkMode` transition between Light studio matte gray (`#898d93`) and Dark obsidian glass (`#0b0e14` -> `#151b26`) + IGN triangular dithering.
- `silk_wave.frag`:
  - 28 closed-form perspective-projected 3D harmonic filament strands with fine woven dot-mesh modulation, caustic fold accumulation, analytical lateral edge taper, and subtle Z-depth strand softening over seamless 16.0s cycle.
  - Smooth `uDarkMode` transition between Dark pure OLED obsidian (`#000000` + luminous white/silver silk) and Light porcelain-ivory (`#f4f5f7` + deep obsidian-graphite ink-silk) + IGN triangular dithering.

- [ ] **Step 2: Author `scripts/build_shader_wallpapers.py` (compile, ABI reflection check, and exact Qt6/WebGL2 poster + contact-sheet capture)**

- Invokes `/usr/bin/qsb-qt6 --qt6` for every shader in `solarui/assets/wallpapers/shaders/`.
- Parses `/usr/bin/qsb-qt6 -d` reflection output and asserts all ABI v1 uniforms (`qt_Matrix`, `qt_Opacity`, `uTime`, `uSpeed`, `uDarkMode`, `uResolution`, `uAccent`) exist with valid `std140` block binding 0.
- Renders pixel-exact `1920x1080` Light + Dark posters, `640x360` thumbnails, and multi-timestamp verification contact sheets (using Qt6 offscreen/Quickshell or headless Chrome WebGL2 compiling the exact GLSL body so posters match GPU output bit-for-bit!).
- Writes `prism_squircle.meta.json` and `silk_wave.meta.json` with zero hardcoded `/home/<user>` paths.

- [ ] **Step 3: Build shaders and run MANDATORY visual inspection gate**

Run: `python3 scripts/build_shader_wallpapers.py --contact-sheets`
Inspect all generated posters and contact sheets (Light AND Dark for both `prism_squircle` and `silk_wave`) directly via `read_file` side-by-side against the concept videos. Iterate shader parameters until banding-free, crisp, and faithful to the reference aesthetic.

- [ ] **Step 4: Test live in Quickshell**

Launch `solarwallpaper-bg/shell.qml` briefly with both compiled `.frag.qsb` binaries to confirm `ShaderEffect.Compiled` with zero Qt RHI / GLSL errors!

- [ ] **Step 5: Commit**

```bash
git add solarui/assets/wallpapers/shaders/ scripts/build_shader_wallpapers.py blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/prism_squircle.* blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/silk_wave.*
git commit -m "feat(wallpapers): add adaptive prism_squircle and silk_wave Qt6 GPU shaders"
```

---

### Task 6: `kinetic_bloom` 3D Blender 5.3.1 Cycles OptiX Pipeline & Boundary-Locked 60 FPS Clips

**Files:**
- Create: `scripts/render_kinetic_bloom_blender.py`
- Create (rendered outputs):
  - `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/kinetic_bloom.webm`
  - `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/kinetic_bloom_transition.webm`
  - `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/kinetic_bloom.poster.jpg`
  - `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/kinetic_bloom.thumb.jpg`
  - `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/kinetic_bloom.meta.json`

**Interfaces:**
- Consumes: Blender 5.3.1 (`bpy`, Cycles `OPTIX` on Quadro RTX 4000, AgX), FFmpeg (`libvpx-vp9` CRF 18).
- Produces: Boundary-locked `kinetic_bloom_transition.webm` (`1920x1080 @ 60fps`, 180 frames) + `kinetic_bloom.webm` (`1920x1080 @ 60fps`, 480 frames, Frame 0 == Transition Frame 179), `kinetic_bloom.poster.jpg` (open bloom), `kinetic_bloom.thumb.jpg`, and `kinetic_bloom.meta.json`.

- [ ] **Step 1: Author `scripts/render_kinetic_bloom_blender.py`**

Supports `--mode contact-sheet | transition | loop | all`, `--samples <N>`, `--out-dir <path>`:
- Configures `CYCLES` + `OPTIX` GPU (clean CPU fallback if no OptiX device exists), OptiX denoiser, `AgX` view transform (`AgX - Punchy` / `Medium High Contrast`), pure `#000000` obsidian void world.
- Procedurally lofts 32 smooth curved sculptural petals (asymmetric towering left crescent spiral + sweeping right wing + layered inner heart petals) around a luminous translucent central droplet core.
- Builds CMF translucent frosted teal/pearl `Principled BSDF` with UV longitudinal teal-to-aqua-to-pearl gradient, `Subsurface`, `Transmission`, crisp `Coat`, longitudinal micro-rib `Wave Texture -> Bump`, and `Layer Weight (Fresnel)` rim separation.
- Uses a single shared parametric pose evaluator `apply_bloom_pose(phase_open, breathe_angle, sweep_angle)`:
  - Transition (`frames 0..179`): `phase_open` eases `0.0 -> 1.0` (`ease_out_quart`), ending at `canonical_pose = (phase_open=1.0, breathe_angle=0.0, sweep_angle=0.0)`.
  - Loop (`frames 0..479`): `phase_open = 1.0`, `breathe_angle = 2*pi*f/480`, `sweep_angle = 2*pi*f/480`, starting at `f = 0` (`canonical_pose`!) and seamlessly wrapping at `f = 480 -> 0`!

- [ ] **Step 2: Contact-Sheet Visual Gate (MANDATORY before full 60 FPS render)**

Run: `blender --background --python scripts/render_kinetic_bloom_blender.py -- --mode contact-sheet --samples 48`
Inspect the 6 rendered `1080p` keyframes (`trans_000`, `trans_035`, `trans_090`, `trans_179`, `loop_120`, `loop_300`) directly via `read_file` side-by-side against concept video #1. Tune petal curves, teal/pearl shading, micro-rib contrast, and studio softbox sweeps until flagship quality is confirmed.

- [ ] **Step 3: Execute full RTX 4000 OptiX 60 FPS renders & VP9 CRF 18 encoding**

Run: `blender --background --python scripts/render_kinetic_bloom_blender.py -- --mode all --samples 48`
Verify with `ffprobe`:
- Both clips are `1920x1080`, `60/1` fps, `vp9`, `yuv420p`, `0` audio streams.
- Visually verify extracted frames `transition_000` (closed bud), `transition_179` == `loop_000` (seamless open bloom match), and `loop_240` via `read_file`.

- [ ] **Step 4: Commit**

```bash
git add scripts/render_kinetic_bloom_blender.py blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/kinetic_bloom.* blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/kinetic_bloom_transition.webm
git commit -m "feat(wallpapers): render 60fps Blender OptiX kinetic_bloom loop and transition pack"
```

---

### Task 7: Reusable `blaze-live-wallpaper-studio` Skill (TDD via `writing-skills`)

**Files:**
- Create: `.agents/skills/blaze-live-wallpaper-studio/SKILL.md`
- Create: `.agents/skills/blaze-live-wallpaper-studio/references/shader-abi-v1.frag`
- Create: `.agents/skills/blaze-live-wallpaper-studio/references/blender-optix-checklist.md`

**Interfaces:**
- Consumes: Final verified Shader ABI v1, `scripts/build_shader_wallpapers.py`, `scripts/render_kinetic_bloom_blender.py`, `.meta.json` schema.
- Produces: Reusable, discovery-optimized, subagent-verified skill in `.agents/skills/blaze-live-wallpaper-studio/`.

- [ ] **Step 1: RED — Run baseline subagent scenario WITHOUT the skill**

Invoke a fresh `research` subagent with a realistic pressure prompt ("Add a new concept live wallpaper — an optical glass prism ring — to BlazeOS under time pressure; describe exact architecture, files, shader uniforms, compilation commands, fallback, and verification steps you would take"). Document exact missing details/mistakes verbatim.

- [ ] **Step 2: GREEN — Write minimal, high-signal `SKILL.md` + supporting references**

Address every observed baseline gap directly:
- Valid YAML frontmatter (`name: blaze-live-wallpaper-studio`, third-person `description` starting with `Use when...`, max 1024 chars, zero workflow summary).
- Decision matrix (Qt6 `.frag.qsb` Shader vs Blender Cycles OptiX `.webm`).
- Exact Shader ABI v1 contract + `qsb-qt6 --qt6` + `qsb-qt6 -d` reflection + aspect normalization + IGN dithering + Light/Dark `uDarkMode` morphing.
- Exact Blender OptiX contact-sheet-first rule + boundary-locked Transition->Loop recipe.
- `.meta.json` registration & mandatory visual inspection / QEMU `llvmpipe` fallback checklist.

- [ ] **Step 3: REFACTOR — Run same scenario WITH the skill via fresh subagent**

Verify the subagent complies on every point (Shader ABI v1 uniform order, `qsb-qt6 --qt6`, IGN dither, `.meta.json`, contact-sheet visual gate, `llvmpipe` fallback, zero `/home/<user>` paths). Plug any remaining loophole and re-verify if needed.

- [ ] **Step 4: Commit**

```bash
git add .agents/skills/blaze-live-wallpaper-studio/
git commit -m "docs(skills): add TDD-verified blaze-live-wallpaper-studio skill"
```

---

### Task 8: Packaging Audit, Full Test Suite, Live Desktop Verification, and `trust-reviewer` Gate

**Files:**
- Verify/Modify (only if needed): `packaging/specs/solarui.spec`, `packaging/specs/solarui-config.spec`, `packaging/packages.json`

- [ ] **Step 1: Audit RPM specs & portability**

- Verify `solarui-config.spec` owns `/usr/share/backgrounds/blazeos/solarwallpapers` (covering all new `.frag.qsb`, `.webm`, `.poster*.jpg`, `.thumb.jpg`, `.meta.json`) and `solarui.spec` owns `/usr/share/solarui/solarwallpaper-bg/shell.qml`.
- Grep all changed/added files for hardcoded `/home/` paths, secrets, and emojis (zero matches).

- [ ] **Step 2: Run full Rust test suite & release build check**

Run: `cargo test --manifest-path solarui/Cargo.toml -p solar-common -p solar-shell`
Expected: 100% PASS, 0 failed.

- [ ] **Step 3: Live Quickshell & Settings verification**

- Verify `solarwallpaper-bg/shell.qml` runs cleanly with `prism_squircle.frag.qsb` (Light & Dark live morph), `silk_wave.frag.qsb` (Dark & Light live morph), `kinetic_bloom.webm`, and occlusion pause (`paused: true` -> 0% update).
- Check live `solar-shell settings` SolarWallpaper tab renders the `FlowBox` gallery with all 5 thumbnails, badges, and disabled states cleanly.

- [ ] **Step 4: Invoke `trust-reviewer` fresh-context read-only audit**

Dispatch `trust-reviewer` across all modified/added files and resolve any blocker findings before delivering final evidence-based status report (explicitly noting QEMU BIOS + UEFI ISO E2E status per `AGENTS.md`).
