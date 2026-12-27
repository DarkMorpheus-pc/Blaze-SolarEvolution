# Unified SuperWallpaper Engine, Lock/Shell-Switch Transitions, Planets & Liquid Glass Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver a zero-idle-GPU unified SuperWallpaper mode (`Super+L` lock rewind -> crisp Frame 0 `blaze-lock` -> ease-out unlock dive) across both 3D videos and Qt6 GPU shaders, integrate clean SuperWallpaper rewind/forward choreography into `"Boyut değiştiriliyor..."` shell switches, optimize `silk_wave.frag` 6–8x for Intel UHD GT2, and ship 3 new flagship wallpapers (`liquid_glass` with live color swatches, `super_saturn`, `super_earth`).

**Architecture:** Extend `SolarWallpaperConfig` (`accent_override`) and `SolarWallpaperMeta` (`color_variants`, `baked_ease_out`), add cubic ease-out / rewind burst control and `450ms` `uAccent` morphing to `solarwallpaper-bg/shell.qml`, add a multi-monitor VA-API `solarwallpaper-transition/shell.qml` surface wired into `lock_manager.rs` (Option 1A crisp `blaze-lock`) and an `inotify` unlock watcher in `solar-shell autostart`, and embed native video/shader SuperWallpaper playback into `shell-transition/shell.qml` (Option 2A clean choreography with mirror seek).

**Tech Stack:** Rust (`solar-common`, `solar-shell`, GTK4), Qt6 QML (`Quickshell`, `WlrLayershell`, `ShaderEffect`, `QtMultimedia` VA-API), Vulkan-GLSL 4.40 (`qsb-qt6 --qt6`), Python 3, Blender 5.3.1 Cycles OptiX (Quadro RTX 4000), FFmpeg VP9.

**Spec:** [2026-12-27-unified-superwallpaper-planets-and-liquid-glass-design.md](../specs/2026-12-27-unified-superwallpaper-planets-and-liquid-glass-design.md)

## Global Constraints

- **Shader ABI v1 Immutable:** `std140` binding 0 layout (`qt_Matrix`, `qt_Opacity`, `uTime`, `uSpeed`, `uDarkMode`, `uResolution`, `uAccent`) MUST NOT change.
- **Zero-Idle-GPU in `Transition` Mode:** After `super_forward` ease-out completes (`~2.5s`), `FrameAnimation` / `Timer` MUST stop (`0 FPS / 0% GPU`); video transitions MUST close after fading onto static resting wallpaper.
- **Lock Safety Ceiling:** Pre-lock rewind MUST never stall or block `Super+L` (hard `<= 3.5s` ceiling; immediate skip if uncached/error/live ISO).
- **Wayland Pass-Through Mask:** `solarwallpaper-bg/shell.qml` and unlocked `solarwallpaper-transition/shell.qml` MUST keep `mask: Region {}`.
- **RPM Payload Headroom:** `solarui` RPM MUST stay `<= 82 MiB` (GitHub Pages hard limit `100 MiB`; combined new Saturn + Earth + Liquid Glass assets `<= 22 MiB`).
- **Portability & Hygiene:** Zero hardcoded `/home/<user>` paths, zero emojis, stripped byte-identical `solar-shell` / `solar-settings` binaries.
- **Podman Cargo Environment:** Run all `cargo test` / `cargo build` commands inside `localhost/blaze-f45-rust:latest` (`podman run --rm -v "$(pwd):/src:Z" -v "$HOME/.cargo:/root/.cargo:Z" -w /src/solarui localhost/blaze-f45-rust:latest ...`).

## Review Focus

1. **Uncached `reverse.webm` on `Super+L`:** Locking before `reverse.webm` exists MUST NOT block on FFmpeg encoding; it must skip pre-lock rewind immediately, still pass `Frame 0` (or poster) to `blaze-lock`, and trigger background prep — pinned in Task 3 (`pre_lock_skips_rewind_when_reverse_pack_missing`).
2. **Invalid or traversal `color_variants` poster paths & malformed `accent_override` hex:** Corrupt hex (e.g. `"javascript:alert(1)"` or `"#12"`) or `../` / symlink variant posters MUST be ignored safely, falling back to system accent / default poster — pinned in Task 1 (`color_variant_poster_rejects_traversal_and_invalid_accent_override`).
3. **Stale `swp_transition.json` / crash while holding `Frame 0`:** If `lock_manager` dies before signaling `phase: "done"`, `solarwallpaper-transition/shell.qml` MUST self-exit via `owner_pid` check + hard 6s ceiling instead of stranding an unclickable `WlrLayer.Overlay` — pinned in Task 3 (`transition_overlay_state_carries_owner_pid_and_ceiling_fields`).
4. **Fast shell switch finishing mid-rewind in `shell-transition/shell.qml`:** Receiving `phase: "zoom_in"` while `reverse_video` is at 40% MUST compute a valid clamped `mirrorMs` (`0 <= mirrorMs <= duration`) and avoid hanging if `duration <= 0` — pinned in Task 4 (`mirror_seek_clamps_mid_rewind_and_zero_duration_safely`).
5. **Lock-screen occlusion / duplicate unlock bursts:** Rapid unlock / lock / suspend toggles or Niri `niri-pointer-state.json` writes where `session_locked` remains `false` MUST NOT re-fire duplicate forward bursts — pinned in Task 3 (`unlock_edge_detector_fires_only_on_true_to_false_transition`).

---

### Task 1: Config `accent_override`, Metadata `color_variants` / `baked_ease_out`, Unified Shader `Transition` Support & 60 FPS Reverse Packs

**Files:**
- Modify: `solarui/crates/solar-common/src/config.rs:3267-3300`
- Modify: `solarui/crates/solar-shell/src/solar_wallpaper.rs:110-165,294-350,503-575,662-845,1118-1130`

**Interfaces:**
- Consumes: existing `resolve_safe_meta_file`, `SolarWallpaperKind`, `SolarWallpaperMode`
- Produces:
  - `SolarWallpaperConfig.accent_override: String`
  - `pub struct SolarWallpaperColorVariant { pub id: String, pub label_tr: String, pub label_en: String, pub hex: String, pub poster: Option<String>, pub poster_light: Option<String> }`
  - `SolarWallpaperMeta.baked_ease_out: bool`, `SolarWallpaperMeta.color_variants: Vec<SolarWallpaperColorVariant>`
  - `pub fn normalize_optional_hex_accent(raw: &str) -> Option<String>`
  - `pub fn resolve_effective_poster_with_accent(asset_path: &Path, is_dark: bool, accent_override: &str) -> Option<PathBuf>`
  - `pub fn effective_mode_for_asset(mode: SolarWallpaperMode, kind: SolarWallpaperKind) -> SolarWallpaperMode` (returns `mode` directly — no longer forces `Shader + Transition -> Loop`)
  - `WallpaperUiCapabilities.color_variants: Vec<SolarWallpaperColorVariant>`

- [ ] **Step 1: Write failing unit tests in `solar-common` and `solar_wallpaper.rs`**

In `solarui/crates/solar-common/src/config.rs` tests, add `solar_wallpaper_accent_override_defaults_empty_and_roundtrips`: deserialize legacy TOML without `accent_override` (asserts `""`), then serialize/deserialize `"#ff6a24"` (asserts `"#ff6a24"`).

In `solarui/crates/solar-shell/src/solar_wallpaper.rs` tests:
- Update existing `apply_mode_normalizes_transition_to_loop_for_shader_assets` -> `shader_assets_support_transition_and_loop_modes` asserting `effective_mode_for_asset(SolarWallpaperMode::Transition, SolarWallpaperKind::Shader) == SolarWallpaperMode::Transition` and `ui_capabilities_for_asset` returns `supports_transition == true` for shaders.
- Add `color_variant_poster_rejects_traversal_and_invalid_accent_override`: create a shader `.meta.json` with `sapphire` (`#2f8cff`, valid poster), `amber` (`#ff6a24`, valid `poster` + `poster_light`), and `evil` (`#112233`, `"../escape.jpg"` + symlink poster). Assert:
  - `normalize_optional_hex_accent("#ff6a24") == Some("#ff6a24".into())`
  - `normalize_optional_hex_accent("bad") == None` and `normalize_optional_hex_accent("#12") == None`
  - `resolve_effective_poster_with_accent(&qsb, true, "#ff6a24")` returns `amber` dark poster; with `is_dark = false` returns `amber` light poster
  - `resolve_effective_poster_with_accent(&qsb, true, "#112233")` ignores traversal/symlink and falls back to default poster
  - `resolve_effective_poster_with_accent(&qsb, true, "")` returns default poster.

- [ ] **Step 2: Run tests to verify RED failure**

Run in Podman: `cargo test -p solar-common solar_wallpaper && cargo test -p solar-shell -- solar_wallpaper::tests`
Expected: FAIL (missing `accent_override`, `color_variants`, `resolve_effective_poster_with_accent`, and old shader downgrade assertion).

- [ ] **Step 3: Implement config, metadata, variant poster resolution, and 60 FPS reverse pack preservation**

1. `solarui/crates/solar-common/src/config.rs`: add `#[serde(default)] pub accent_override: String` to `SolarWallpaperConfig` and initialize `String::new()` in `Default`.
2. `solarui/crates/solar-shell/src/solar_wallpaper.rs`:
   - Add `SolarWallpaperColorVariant`, `baked_ease_out: bool`, and `color_variants: Vec<SolarWallpaperColorVariant>` on `SolarWallpaperMeta`.
   - Implement `normalize_optional_hex_accent(raw: &str) -> Option<String>` validating exact `#RRGGBB` ASCII hex and lowercasing.
   - Implement `resolve_effective_poster_with_accent(asset_path: &Path, is_dark: bool, accent_override: &str) -> Option<PathBuf>` matching normalized hex against `meta.color_variants`, resolving `poster_light` (when `!is_dark`) / `poster` strictly via `resolve_safe_meta_file`, and falling back to `resolve_effective_poster(asset_path, is_dark)`.
   - Update `effective_mode_for_asset` to return `mode` unchanged so shaders support `SolarWallpaperMode::Transition`, and update `ui_capabilities_for_asset` to set `supports_transition: true` and populate `color_variants`.
   - In `prepare_video_pack_in_mode_for_purpose`: when `source_video` is a built-in `.webm` under `BUILTIN_SOLARWALLPAPERS_DIR` and `need_reverse == true`, encode `reverse.webm` preserving native `probe_video_fps_clamped(source, 60)` (e.g. 60 FPS) instead of downsampling to 24 FPS.

- [ ] **Step 4: Run tests to verify GREEN**

Run in Podman: `cargo test -p solar-common && cargo test -p solar-shell -- solar_wallpaper::tests`
Expected: PASS (0 failed).

- [ ] **Step 5: Commit**

```bash
git add solarui/crates/solar-common/src/config.rs solarui/crates/solar-shell/src/solar_wallpaper.rs
git commit -m "feat(solar-wallpaper): add accent_override, color_variants metadata, shader transition mode, and 60fps reverse packs"
```

---

### Task 2: Unified SuperWallpaper Shader Engine (`motion_mode`, Cubic Ease-Out Burst -> 0% GPU, & Live 450ms Accent Morph)

**Files:**
- Modify: `solarui/crates/solar-shell/src/solar_wallpaper.rs:1190-1365,1740-1835,2445-2850`
- Modify: `blazeos_custom_apps/usr/share/solarui/solarwallpaper-bg/shell.qml:1-290`

**Interfaces:**
- Consumes: `SolarWallpaperConfig.accent_override`, `normalize_optional_hex_accent`, `resolve_effective_poster_with_accent` (Task 1)
- Produces:
  - `WallpaperRuntimeState`: adds `#[serde(default)] pub motion_mode: String`, `#[serde(default)] pub motion_nonce: u64`, `#[serde(default)] pub motion_duration_ms: u32`
  - `pub fn trigger_shader_motion_in(rt: &Path, cfg: &SolarConfig, motion_mode: &str, duration_ms: u32) -> bool`
  - `pub fn trigger_shader_motion(cfg: &SolarConfig, motion_mode: &str, duration_ms: u32) -> bool`
  - `solarwallpaper-bg/shell.qml`: handles `motion_mode` (`"loop" | "super_forward" | "super_reverse" | "super_rest"`), `motion_nonce`, `motion_duration_ms`, cubic ease-out deceleration to `0 FPS`, and `450ms` `ColorAnimation` on `animatedAccent`.

- [ ] **Step 1: Write failing tests in `solar_wallpaper.rs`**

Add `shader_superwallpaper_motion_state_and_accent_override_sync`:
- Write a `swp_state.json` with `backend: "shader"`, `motion_mode: "super_rest"`, `motion_nonce: 1`, `accent_hex: "#38bdf8"`.
- Call `trigger_shader_motion_in(rt, &cfg, "super_forward", 2500)` where `cfg.solar_wallpaper.accent_override = "#ff6a24"`: assert returns `true`, `motion_mode == "super_forward"`, `motion_nonce == 2`, `motion_duration_ms == 2500`, `accent_hex == "#ff6a24"`.
- Call `sync_appearance_to_active_loop_in(rt, &cfg)`: assert `accent_hex` preserves `"#ff6a24"` override (and falls back to system `effective_appearance().accent_hex` when `accent_override == ""`), and `motion_nonce` is preserved without re-triggering a burst.

- [ ] **Step 2: Run test to verify RED failure**

Run in Podman: `cargo test -p solar-shell -- solar_wallpaper::tests::shader_superwallpaper_motion_state_and_accent_override_sync`
Expected: FAIL (missing `motion_mode`, `motion_nonce`, `trigger_shader_motion_in`).

- [ ] **Step 3: Implement `WallpaperRuntimeState` motion fields, shader `Transition` lifecycle, and `shell.qml` ease-out/accent morph**

1. `solar_wallpaper.rs`:
   - Add `motion_mode`, `motion_nonce`, `motion_duration_ms` to `WallpaperRuntimeState`.
   - Implement `resolve_active_accent_hex(cfg: &SolarConfig) -> String` (`accent_override` if valid hex, else `effective_appearance().accent_hex`).
   - Implement `trigger_shader_motion_in` under `swp_state.lock` + atomic PID-unique temp rename: increments `motion_nonce` (`prev + 1`), updates `motion_mode`, `motion_duration_ms`, `accent_hex`, `dark_mode`, and `poster_path` via `resolve_runtime_poster_for_shader`.
   - Update `apply_solar_wallpaper_mode_and_video` & `handle_session_start` & `run_loop_daemon`: allow `run_loop_daemon` to run for `Shader` in BOTH `Loop` (`motion_mode = "loop"`) and `Transition` (`motion_mode = "super_forward"`, `motion_duration_ms = 2500`) modes! In `Transition` mode, `run_loop_daemon` stays alive sleeping on its `Condvar` (0% CPU) hosting the idle `solarwallpaper-bg` surface so unlock bursts fire in `< 16ms`.
2. `blazeos_custom_apps/usr/share/solarui/solarwallpaper-bg/shell.qml`:
   - Add `property string motionMode: "loop"`, `property int motionNonce: 0`, `property int motionDurationMs: 2500`, `property bool burstActive: false`, `property real burstElapsedMs: 0.0`, `property bool accentMorphing: false`, `property bool themeMorphing: false`.
   - Add `property color animatedAccent: root.accentHex` with `Behavior on animatedAccent { ColorAnimation { duration: 450; easing.type: Easing.InOutCubic; onRunningChanged: root.accentMorphing = running } }` (and track `themeMorphing` on `animatedDarkMode` `NumberAnimation`).
   - Update `shaderClockActive`:
     `root.backend === "shader" && !root.shaderFailed && !root.anySurfaceSoftwareRhi && root.shaderPath.length > 0 && !root.isPaused && (root.motionMode === "loop" || root.burstActive || root.accentMorphing || root.themeMorphing)`.
   - In `shaderFrameAnim.onTriggered` (and `shaderSwTimer.onTriggered`):
     - When `motionMode === "loop"`: advance `shaderTime` linearly as before.
     - When `burstActive && motionMode === "super_forward"`: advance `burstElapsedMs += dt * 1000`, `p = clamp(burstElapsedMs / dur, 0, 1)`, `vel = 0.05 + 2.35 * Math.pow(1.0 - p, 2.4)`, `shaderTime = (shaderTime + dt * shaderSpeed * vel) % 3600.0`; at `p >= 1.0`, `burstActive = false` (halts `FrameAnimation` -> 0% GPU!).
     - When `burstActive && motionMode === "super_reverse"`: `vel = 2.6 * Math.sin(Math.PI * p)`, `shaderTime = (shaderTime - dt * shaderSpeed * vel + 3600.0) % 3600.0`; at `p >= 1.0`, `burstActive = false`.
   - Preserve `mask: Region {}` on both `PanelWindow`s and bind `uAccent: root.animatedAccent` on `ShaderEffect`.

- [ ] **Step 4: Run Rust tests + live Wayland Quickshell check**

Run in Podman: `cargo test -p solar-shell -- solar_wallpaper::tests appearance_sync::tests`
Run on host: `QT_QPA_PLATFORM=wayland` smoke test loading `shell.qml` with `motion_mode: "super_forward"` -> confirm zero QML/ShaderEffect warnings.
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add solarui/crates/solar-shell/src/solar_wallpaper.rs blazeos_custom_apps/usr/share/solarui/solarwallpaper-bg/shell.qml
git commit -m "feat(solarwallpaper-bg): add zero-idle ease-out shader bursts and 450ms live accent morphing"
```

---

### Task 3: Multi-Monitor VA-API Video Transition Surface, Option 1A Crisp `blaze-lock`, & Zero-CPU `inotify` Unlock Watcher

**Files:**
- Create: `blazeos_custom_apps/usr/share/solarui/solarwallpaper-transition/shell.qml`
- Modify: `solarui/crates/solar-shell/src/solar_wallpaper.rs`
- Modify: `solarui/crates/solar-shell/src/lock_manager.rs:34-255`
- Modify: `solarui/crates/solar-shell/src/main.rs:467-525,1228-1290`
- Test: `tests/reliability/test_stage4_wallpaper_and_hardware.py`

**Interfaces:**
- Consumes: `trigger_shader_motion`, `resolve_effective_poster_with_accent` (Tasks 1–2)
- Produces:
  - `blazeos_custom_apps/usr/share/solarui/solarwallpaper-transition/shell.qml` (multi-monitor `QtMultimedia` VA-API reverse/forward + ease-out `playbackRate` ramp + hold-until-locked handoff + `owner_pid` liveness + 6s ceiling)
  - `pub fn is_super_wallpaper_lock_active(cfg: &SolarConfig) -> bool`
  - `pub fn resolve_super_wallpaper_lock_frame(cfg: &SolarConfig) -> Option<String>`
  - `pub struct PreLockTransitionHandle` (RAII handle holding `Frame 0` overlay cleanly until `release_after_lock()` or Drop!)
  - `pub fn prepare_pre_lock_transition(cfg: &SolarConfig) -> Option<PreLockTransitionHandle>`
  - `pub fn spawn_unlock_transition_watcher()` (zero-CPU `inotify` watcher on `$XDG_RUNTIME_DIR/solar/niri-pointer-state.json` detecting `session_locked: true -> false`)
  - `pub fn detect_unlock_edge(prev_locked: &mut bool, now_locked: bool) -> bool`
  - `pub fn build_video_transition_state_json(...) -> serde_json::Value`

- [ ] **Step 1: Write failing unit tests covering all Review Focus cases (1, 3, 5) + Option 1A lock routing**

In `solarui/crates/solar-shell/src/lock_manager.rs` tests:
- Add `resolve_lock_plan_delegates_to_blaze_lock_when_super_wallpaper_active`: assert `resolve_lock_plan_with_super_wp(ShellEngine::Noctalia, "native", "classic", false, true) == vec![LockStrategy::BlazeLock, LockStrategy::ExternalFallback]` and same for `End4Pc`, `Caelestia`, `IiP3drovfx`, while `super_wp == false` preserves native plans.
- Add `build_blaze_lock_cmd_disables_blur_and_uses_frame_zero_for_super_wallpaper`: assert `SOLAR_LOCK_BLUR=0` and `SOLAR_LOCK_WALLPAPER=<frame_zero>` when super wallpaper frame is provided.

In `solarui/crates/solar-shell/src/solar_wallpaper.rs` tests:
- Add `pre_lock_skips_rewind_when_reverse_pack_missing`: assert `resolve_cached_reverse_pack_fast(&cfg, cache_dir)` returns `None` immediately (without invoking ffmpeg) when `reverse.webm` is absent.
- Add `transition_overlay_state_carries_owner_pid_and_ceiling_fields`: assert `build_video_transition_state_json` includes `owner_pid`, `direction`, `phase`, `video_path`, `start_frame`, `end_frame`, `baked_ease_out`, `use_background_layer`, and `hold_at_end`.
- Add `unlock_edge_detector_fires_only_on_true_to_false_transition`: assert `false -> false` (`false`), `false -> true` (`false`), `true -> true` (`false`), `true -> false` (`true`), `false -> false` (`false`).

- [ ] **Step 2: Run tests to verify RED failure**

Run in Podman: `cargo test -p solar-shell -- lock_manager::tests solar_wallpaper::tests`
Expected: FAIL (missing new helpers and signatures).

- [ ] **Step 3: Create `solarwallpaper-transition/shell.qml` and implement lock/unlock orchestration**

1. Create `blazeos_custom_apps/usr/share/solarui/solarwallpaper-transition/shell.qml`:
   - `Variants { model: Quickshell.screens }` with `PanelWindow` (`WlrLayer.Overlay` or `WlrLayer.Background` when `useBackgroundLayer`, `mask: Region {}` on `forward` so unlocked clicks pass through; solid lock handoff on `reverse`).
   - Lazy `QtMultimedia` `MediaPlayer` + `VideoOutput` (falls back cleanly to `startFrame` / `endFrame` `Image` on `GraphicsInfo.Software` or `MediaPlayer.Error`).
   - On `forward` when `!bakedEaseOut`: `Timer` (33ms) smoothly eases `MediaPlayer.playbackRate` over the final 25% (`p = (pos/dur - 0.75) / 0.25`, `rate = 1.0 - 0.58 * p * p`).
   - On `reverse` (`holdAtEnd: true`): freezes cleanly on `endFrame` (`Frame 0`), writes `swp_transition_ready_lock` marker, and waits up to 2.5s for `phase: "done"` (or `owner_pid` exit / 6s hard ceiling) before `Qt.quit()`.
2. Update `solar_wallpaper.rs`:
   - Implement `is_super_wallpaper_lock_active`, `resolve_super_wallpaper_lock_frame`, `build_video_transition_state_json`, `detect_unlock_edge`, `PreLockTransitionHandle` (spawning `solarwallpaper-transition/shell.qml` for video reverse or triggering `super_reverse` for shaders, strictly bounded `<= 3.5s`, skipping immediately if `reverse.webm` uncached and spawning async cache warm-up), `run_quickshell_video_transition` (used by `run_transition_player` whenever `solarwallpaper-transition/shell.qml` & `QtMultimedia` are available, keeping GTK4 player as clean fallback), and `spawn_unlock_transition_watcher()` using `libc::inotify_init1(IN_CLOEXEC)` on `$XDG_RUNTIME_DIR/solar` watching `niri-pointer-state.json` (`IN_CLOSE_WRITE | IN_MOVED_TO`, zero polling!).
3. Update `lock_manager.rs`:
   - Wire `is_super_wallpaper_lock_active(&cfg)` -> Option 1A `BlazeLock` routing + `SOLAR_LOCK_BLUR=0` + `SOLAR_LOCK_WALLPAPER=<Frame 0>`.
   - Call `let _pre_lock = solar_wallpaper::prepare_pre_lock_transition(&cfg);` before spawning `blaze-lock`, then once `blaze-lock` maps (`200ms` confirmed alive), signal `pre_lock.release_after_lock()` so the overlay drops cleanly right behind the mapped lock screen!
4. Update `main.rs`:
   - Start `solar_wallpaper::spawn_unlock_transition_watcher()` in `"autostart"`.
   - Add `"transition-unlock"` CLI subcommand for manual/smoke testing.
5. Add a static QML safety test in `tests/reliability/test_stage4_wallpaper_and_hardware.py` verifying `solarwallpaper-transition/shell.qml` has `owner_pid` check, hard ceiling timer, `GraphicsInfo.Software` guard, and `mask: Region`.

- [ ] **Step 4: Run tests to verify GREEN**

Run in Podman: `cargo test -p solar-shell -- lock_manager::tests solar_wallpaper::tests`
Run on host: `python3 -B -m unittest discover -s tests/reliability -p "test_*.py" -v`
Expected: PASS (0 failed).

- [ ] **Step 5: Commit**

```bash
git add blazeos_custom_apps/usr/share/solarui/solarwallpaper-transition/shell.qml solarui/crates/solar-shell/src/solar_wallpaper.rs solarui/crates/solar-shell/src/lock_manager.rs solarui/crates/solar-shell/src/main.rs tests/reliability/test_stage4_wallpaper_and_hardware.py
git commit -m "feat(superwallpaper): add multi-monitor VA-API transition surface, crisp blaze-lock handoff, and inotify unlock watcher"
```

---

### Task 4: Clean Option 2A SuperWallpaper Choreography Inside `"Boyut değiştiriliyor..."`

**Files:**
- Modify: `solarui/crates/solar-shell/src/shell_transition.rs:60-85,225-445`
- Modify: `blazeos_custom_apps/usr/share/solarui/shell-transition/shell.qml:1-490`

**Interfaces:**
- Consumes: `SolarWallpaperPack`, `resolve_active_accent_hex`, `load_pack_for_purpose_with_reverse`, `is_shader_path` (Tasks 1–3)
- Produces:
  - `pub fn resolve_shell_switch_super_wallpaper(cfg: &SolarConfig, cache_base: &Path) -> Option<serde_json::Value>`
  - `pub fn compute_mirror_seek_ms(reverse_pos_ms: u64, duration_ms: u64) -> u64`
  - Extended `build_transition_state_json(...)` with optional `"super_wallpaper"` field
  - `shell-transition/shell.qml`: Option 2A clean branch (replaces GTA V blur/zoom/flashes when `superWallpaper` active; plays video reverse -> mirror-seek forward or shader rewind -> ease-out forward behind receding desktop capture & centered `"Boyut değiştiriliyor..."` pill).

- [ ] **Step 1: Write failing unit tests in `shell_transition.rs`**

Add tests in `solarui/crates/solar-shell/src/shell_transition.rs`:
- `build_transition_state_includes_super_wallpaper_video_and_shader_payloads`: assert `Static` mode emits `"super_wallpaper": null`; `Transition` video with valid `forward.webm` + `reverse.webm` emits `kind: "video"` with both paths; `Transition`/`Loop` shader emits `kind: "shader"` with `shader_path`, `dark_mode`, and `accent_hex` (honoring `accent_override`).
- `mirror_seek_clamps_mid_rewind_and_zero_duration_safely`: assert `compute_mirror_seek_ms(1000, 2500) == 1500`, `compute_mirror_seek_ms(2600, 2500) == 0`, `compute_mirror_seek_ms(0, 2500) == 2500`, `compute_mirror_seek_ms(500, 0) == 0`.

- [ ] **Step 2: Run test to verify RED failure**

Run in Podman: `cargo test -p solar-shell -- shell_transition::tests`
Expected: FAIL (missing `resolve_shell_switch_super_wallpaper` and `compute_mirror_seek_ms`).

- [ ] **Step 3: Implement `shell_transition.rs` payload + `shell-transition/shell.qml` Option 2A branch**

1. `shell_transition.rs`:
   - Implement `resolve_shell_switch_super_wallpaper` & `compute_mirror_seek_ms`.
   - Include `"super_wallpaper"` in `build_transition_state_json` (pass `Option<&serde_json::Value>`).
   - In `TransitionGuard::begin`: if `super_wallpaper` is `Some`, pause any active `solarwallpaper-bg` daemon cleanly (`swp_state.json` pause or stop) so two decoders don't contend, and extend `finish_success()` wait budget from `1400ms` to `3400ms` so the mirror-forward dive completes cleanly; on `finish_success()`, trigger/restore the resting or loop state cleanly!
2. `blazeos_custom_apps/usr/share/solarui/shell-transition/shell.qml`:
   - Parse `st.super_wallpaper` into `property var superWallpaper: null`, `readonly property bool superActive: superWallpaper !== null && stageRoot.useEffects`.
   - When `superActive`:
     - Skip GTA V `wallpaperBlur: 0.88`, `wallpaperScale: 1.34`, and beat flashes (`flashOpacity` stays `0`, `wallpaperBlur` stays `0`, `wallpaperScale` stays `1.0`).
     - Run clean smooth desktop-capture recede (`340ms OutCubic`, `scale 1.0 -> 0.88`, `opacity 1 -> 0`) + centered `"Boyut değiştiriliyor..."` pill fade-in.
     - **Video (`kind === "video"`):** Lazy `QtMultimedia` `MediaPlayer` + `VideoOutput` plays `reverse_video` during `zoom_out`; on `beginZoomIn()`, computes `mirrorMs = (revDur > 0 && revPos < revDur * 0.92) ? Math.max(0, revDur - revPos) : 0`, switches to `forward_video`, seeks to `mirrorMs`, applies smooth tail `playbackRate` ease-out if `!baked_ease_out`, and dissolves `backdropOpacity` smoothly onto the new desktop (`240ms`) -> `Qt.quit()` (with 3.0s safety timer so `Qt.quit()` never stalls).
     - **Shader (`kind === "shader"`):** Lazy `ShaderEffect` (ABI v1) rewinds `uTime` smoothly during `zoom_out`, glides forward with cubic ease-out on `beginZoomIn()`, and dissolves cleanly -> `Qt.quit()`.
   - When `!superActive`: existing GTA V 3-beat animation runs untouched.

- [ ] **Step 4: Run Rust tests + live Wayland QML parse/smoke check**

Run in Podman: `cargo test -p solar-shell -- shell_transition::tests`
Run on host: verify `QT_QPA_PLATFORM=wayland quickshell --path blazeos_custom_apps/usr/share/solarui/shell-transition` loads cleanly with a test `shell-transition.json` (both `kind: "shader"` and `kind: "video"`).
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add solarui/crates/solar-shell/src/shell_transition.rs blazeos_custom_apps/usr/share/solarui/shell-transition/shell.qml
git commit -m "feat(shell-transition): integrate clean Option 2A SuperWallpaper rewind/forward choreography"
```

---

### Task 5: SolarSettings FlowBox Color Swatches & SuperWallpaper Default Mode

**Files:**
- Modify: `solarui/crates/solar-shell/src/settings_gui.rs:5900-6365`

**Interfaces:**
- Consumes: `WallpaperUiCapabilities.color_variants`, `SolarWallpaperConfig.accent_override`, `trigger_shader_motion`, `sync_appearance_to_active_loop` (Tasks 1–2)
- Produces: Live clickable color swatch row (`Renk Teması` / `Color Palette`) for wallpapers with `color_variants`, updated capability badges (`SuperWallpaper`), and `Static -> Transition` default mode on built-in card click.

- [ ] **Step 1: Write failing UI helper test in `solar_wallpaper.rs` / `settings_gui.rs`**

Add `default_mode_on_card_click_uses_superwallpaper_transition`: helper `resolve_mode_on_gallery_select(current: SolarWallpaperMode) -> SolarWallpaperMode` returns `SolarWallpaperMode::Transition` when `current == SolarWallpaperMode::Static`, otherwise preserves `current`. Assert `Static -> Transition`, `Loop -> Loop`, `Transition -> Transition`.

- [ ] **Step 2: Run test to verify RED failure**

Run in Podman: `cargo test -p solar-shell -- solar_wallpaper::tests::default_mode_on_card_click`
Expected: FAIL (helper missing).

- [ ] **Step 3: Update `settings_gui.rs` gallery & color swatch picker**

1. Add `resolve_mode_on_gallery_select` and use it when clicking a gallery card (switching from `Static` -> `Transition` ("SuperWallpaper", 0% idle GPU) instead of `Loop`).
2. Update mode toggle label to `"SuperWallpaper"` / `"Sinematik Geçiş (0% Yük)"` and remove the disabled lock on `btn_transition` for shaders (since shaders now support `Transition`!).
3. Add a dynamic `Box` (`swatch_row`) below the gallery that rebuilds whenever the active asset changes:
   - Hidden when `cap.color_variants.is_empty()`.
   - Visible when non-empty (e.g., `liquid_glass`): renders rounded circular swatch buttons (`24x24` styled via inline CSS per hex, or gradient ring for `Sistem Rengi` `""`), highlights active `cfg.solar_wallpaper.accent_override`, and on click saves `accent_override` + immediately updates `swp_state.json` via `sync_appearance_to_active_loop(&cfg)` (triggering live `450ms` `uAccent` morph on screen without restarting Quickshell!).

- [ ] **Step 4: Run tests to verify GREEN**

Run in Podman: `cargo test -p solar-shell -- solar_wallpaper::tests settings_gui::tests`
Expected: PASS (0 failed).

- [ ] **Step 5: Commit**

```bash
git add solarui/crates/solar-shell/src/solar_wallpaper.rs solarui/crates/solar-shell/src/settings_gui.rs
git commit -m "feat(settings): add live shader color variant swatches and default to SuperWallpaper mode"
```

---

### Task 6: Intel UHD GT2 `silk_wave.frag` 6–8x Optimization & New `liquid_glass.frag` Shader with Per-Color Posters

**Files:**
- Modify: `solarui/assets/wallpapers/shaders/silk_wave.frag`
- Create: `solarui/assets/wallpapers/shaders/liquid_glass.frag`
- Modify: `scripts/build_shader_wallpapers.py`
- Create/Update: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/{silk_wave,liquid_glass}*`

**Interfaces:**
- Consumes: Shader ABI v1 contract (`references/shader-abi-v1.frag`), `SolarWallpaperMeta.color_variants` schema (Task 1)
- Produces:
  - Optimized `silk_wave.frag.qsb` (~6–8x lower ALU cost, visually verified parity)
  - `liquid_glass.frag.qsb` (~10–13 KiB, 4 analytical glass spheres, zero inner loops, live `uAccent` + `uDarkMode`)
  - `liquid_glass.meta.json` + 5 `color_variants` + Dark/Light posters for `sapphire`, `amber`, `violet`, `emerald` + `liquid_glass.thumb.jpg`

- [ ] **Step 1: Optimize `silk_wave.frag` for Intel UHD GT2**

Hoist `spineY`, `twist`, `ribbonAmp`, `cos(twist * 0.90)`, `cos(nx * 2.0 - w)`, and `envHalfH = ribbonAmp + 0.058 * tipPinch + 0.024` BEFORE the loop; early-return when `abs(p.y - spineY) > envHalfH`; reduce `STRANDS = 22` with calibrated width & gain; add `if (abs(dy) > sigma * 3.2) continue;` before `exp()` and replace inner `pow(weaveRaw, 1.5)` with `weaveRaw * sqrt(weaveRaw)`. Keep all `smoothstep(lo, hi, x)` with `lo < hi`.

- [ ] **Step 2: Author `liquid_glass.frag` matching Concept 1 (Liquid Glass Spheres)**

Author `solarui/assets/wallpapers/shaders/liquid_glass.frag` with strict ABI v1 binding 0:
- Deep rich `uAccent`-tinted studio backdrop adapting smoothly between Dark obsidian-glass (`uDarkMode = 1.0`) and Light frosted-crystal (`uDarkMode = 0.0`).
- 4 large overlapping analytical 3D-shaded glass orbs (outer left/right framing arcs + two central emerging refractive spheres that glide smoothly and kiss/separate organically with bounded harmonic motion so `t=0` is compact lock pose and `t=2.5` is balanced open desktop pose).
- Crisp Fresnel glass rims, internal caustic glow along curved edges, subtle radial optical refraction of rear orbs through front orbs, `minDim` aspect invariance, and IGN dithering (`+-0.5/255`). Zero loops!

- [ ] **Step 3: Extend `scripts/build_shader_wallpapers.py` for `liquid_glass` & per-color posters**

Add `liquid_glass` entry with its 5 `color_variants` (`sapphire`, `amber`, `violet`, `emerald`, `system`) and render Dark + Light posters for each preset (`liquid_glass.poster_sapphire.jpg`, `poster_sapphire_light.jpg`, `poster_amber.jpg`, `poster_amber_light.jpg`, `poster_violet.jpg`, `poster_violet_light.jpg`, `poster_emerald.jpg`, `poster_emerald_light.jpg`) plus `liquid_glass.poster.jpg` (default sapphire) and `liquid_glass.thumb.jpg` (`640x360`), passing `uAccent` directly to the headless Chrome WebGL2 renderer!

- [ ] **Step 4: Compile, verify ABI v1, visually inspect ALL renders, and live-test on Intel UHD Wayland**

Run: `python3 scripts/build_shader_wallpapers.py`
Inspect via `read_file`:
- Optimized `silk_wave.poster.jpg` & `silk_wave.poster_light.jpg` (confirm crisp visual parity with zero moire/banding)
- `liquid_glass` posters in Sapphire, Amber, Violet, Emerald (Dark & Light) (confirm clean Concept 1 fidelity, zero banding, crisp glass edges).
Run live `QT_QPA_PLATFORM=wayland quickshell --path .../solarwallpaper-bg` smoke test across both `silk_wave.frag.qsb` and `liquid_glass.frag.qsb` (with live Sapphire -> Amber -> Violet morph + `super_forward` ease-out halt).

- [ ] **Step 5: Commit**

```bash
git add solarui/assets/wallpapers/shaders/silk_wave.frag solarui/assets/wallpapers/shaders/liquid_glass.frag scripts/build_shader_wallpapers.py blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/silk_wave* blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/liquid_glass*
git commit -m "feat(wallpapers): optimize silk_wave for Intel UHD and add color-adaptive liquid_glass Qt6 shader"
```

---

### Task 7: `super_saturn` 60 FPS Blender Cycles OptiX Transition & Drift Loop

**Files:**
- Create: `scripts/render_super_saturn_blender.py`
- Create: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/super_saturn.webm`
- Create: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/super_saturn_transition.webm`
- Create: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/super_saturn.poster.jpg`
- Create: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/super_saturn.thumb.jpg`
- Create: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/super_saturn.meta.json`

**Interfaces:**
- Consumes: `blaze-live-wallpaper-studio` Blender Cycles OptiX checklist (`references/blender-optix-checklist.md`), `SolarWallpaperMeta.baked_ease_out` (Task 1)
- Produces: Boundary-locked `super_saturn_transition.webm` (`1920x1080 @ 60fps`, 150 frames, `<= 6.5 MiB`, baked cubic ease-out) + `super_saturn.webm` (`1920x1080 @ 60fps`, 240 frames, `<= 4.5 MiB`, periodic drift) + poster/thumb/meta.

- [ ] **Step 1: Author `scripts/render_super_saturn_blender.py` with `--mode contact|all`**

Build procedural Blender 5.3.1 Cycles OptiX scene matching Concept 2 (Xiaomi Saturn):
- High-res banded golden-ochre/burnt-amber gas giant sphere with delicate turbulent zonal jet streams, atmospheric Fresnel warm-amber limb scattering, crisp starfield world shader.
- Multi-band translucent icy ring disc (`C`, `B`, Cassini Division, `A`, Encke gap) with fine radial ringlets, forward/back-scattering warm gold & dusty rose-gold highlights, casting realistic soft ring shadow onto Saturn and receiving Saturn's shadow cleanly!
- Shared `apply_pose(phase_open, loop_angle)` using cubic ease-in-out / ease-out (`t_eased = 1.0 - (1.0 - u)^3` on tail) so `Frame 0` = sunlit wide orbital Saturn in deep space, `Frame 149` = dramatic diagonal close-up (burnt-amber curved limb on lower-left + shimmering golden/rose-gold layered rings sweeping diagonally across upper-right), and `Transition(149) == Loop(0) == Loop(240)` bit-for-bit!
- Encode `1920x1080 @ 60fps` VP9 CRF 20 (`-pix_fmt yuv420p -an`, `-fps_mode passthrough`) keeping total Saturn size `<= 10.5 MiB`.

- [ ] **Step 2: Contact-Sheet Visual Gate (Mandatory Before Full Render)**

Run: `blender --background --python scripts/render_super_saturn_blender.py -- --mode contact --samples 20`
Inspect the 6-frame contact sheet (`trans_000`, `trans_050`, `trans_100`, `trans_149`, `loop_120`, `loop_239`) via `read_file` side-by-side against Concept 2 (`concept_new_2.png` / `concept_new_2_last.png`). Iterate framing/lighting/ring translucency until flagship quality!

- [ ] **Step 3: Full RTX 4000 OptiX Render (`150` transition + `240` loop frames @ 60 FPS)**

Run: `blender --background --python scripts/render_super_saturn_blender.py -- --mode all --samples 20`

- [ ] **Step 4: Verify `ffprobe`, boundary MAE, file size budget, and visuals**

Verify `1920x1080`, `60/1` fps, `vp9`, `yuv420p`, zero audio, combined size `<= 11 MiB`, `MAE(trans_149, loop_0) < 2.0/255`, `MAE(loop_0, loop_239) < 2.5/255`, and visually inspect extracted Frame 0, Frame 149, Loop 0, and `super_saturn.poster.jpg` via `read_file`.

- [ ] **Step 5: Commit**

```bash
git add scripts/render_super_saturn_blender.py blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/super_saturn*
git commit -m "feat(wallpapers): render 60fps super_saturn Blender OptiX orbital dive and drift loop"
```

---

### Task 8: `super_earth` 60 FPS Blender Cycles OptiX Transition & Drift Loop + Full Verification & Binary Staging

**Files:**
- Create: `scripts/render_super_earth_blender.py`
- Create: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/super_earth.webm`
- Create: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/super_earth_transition.webm`
- Create: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/super_earth.poster.jpg`
- Create: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/super_earth.thumb.jpg`
- Create: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/super_earth.meta.json`
- Update: `blazeos_custom_apps/usr/bin/solar-shell`, `blazeos_custom_apps/usr/bin/solar-settings`

**Interfaces:**
- Consumes: `blaze-live-wallpaper-studio` Blender OptiX checklist, all runtime changes from Tasks 1–6
- Produces: Boundary-locked `super_earth_transition.webm` + `super_earth.webm` (`<= 11 MiB` combined) + stripped byte-identical release binaries + full verification evidence.

- [ ] **Step 1: Author `scripts/render_super_earth_blender.py` with `--mode contact|all`**

Build procedural Blender 5.3.1 Cycles OptiX Earth scene (zero external copyrighted textures):
- Multi-octave procedural deep sapphire oceans (micro-specular sun glint) + realistic emerald/ochre/alpine-snow continents + subtle warm amber night-side city light clusters masked smoothly across the dark terminator.
- Raised displaced swirling white cyclone cloud shell casting realistic micro-shadows onto the surface below.
- Separate translucent outer Rayleigh atmospheric scattering shell glowing luminous cyan-blue along the sunlit curved limb.
- Shared `apply_pose(phase_open, loop_angle)` with baked cubic ease-out: `Frame 0` = distant sunlit blue marble Earth in starfield; `Frame 149` = dramatic low-orbit close-up sweeping over sunlit sculpted cloud decks, turquoise ocean glint, and glowing curved cyan atmospheric horizon! `Transition(149) == Loop(0) == Loop(240)`.

- [ ] **Step 2: Contact-Sheet Visual Gate (Mandatory Before Full Render)**

Run: `blender --background --python scripts/render_super_earth_blender.py -- --mode contact --samples 20`
Inspect 6-frame contact sheet via `read_file`; refine clouds, ocean glint, and atmospheric limb glow until photorealistic!

- [ ] **Step 3: Full RTX 4000 OptiX Render (`150` transition + `240` loop frames @ 60 FPS)**

Run: `blender --background --python scripts/render_super_earth_blender.py -- --mode all --samples 20`

- [ ] **Step 4: Verify `ffprobe`, boundary MAE, rebuild & strip release binaries, and run full test + live Wayland suite**

- Verify `super_earth` `ffprobe`, size `<= 11 MiB`, `MAE(trans_149, loop_0) < 2.0/255`, visual inspection via `read_file`.
- Run in Podman: `cargo test -p solar-common`, `cargo test -p solar-shell -- solar_wallpaper::tests lock_manager::tests shell_transition::tests appearance_sync::tests wallpaper::tests settings_gui::tests`, `cargo build --release -p solar-shell --bin solar-shell`.
- Strip and copy to `blazeos_custom_apps/usr/bin/{solar-shell,solar-settings}`, verify `cmp -s`, zero `/home/` strings, zero emojis.
- Run `tests/reliability/` and live Wayland desktop verification (`eDP-1` Intel UHD GT2) of:
  - `liquid_glass` (live color swatch morph + `super_forward` 0 FPS halt)
  - optimized `silk_wave` (smooth 60 FPS)
  - `super_saturn` & `super_earth` via `solarwallpaper-transition/shell.qml` and `shell-transition/shell.qml`
  - `solar-settings --tab solarwallpaper` (8 built-in cards + `liquid_glass` color swatches via `grim` screenshot).
- Verify total size of `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/` stays comfortably within `solarui` RPM `< 82 MiB` budget.

- [ ] **Step 5: Commit & Final Whole-Branch `trust-reviewer` Audit**

```bash
git add scripts/render_super_earth_blender.py blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/super_earth* blazeos_custom_apps/usr/bin/solar-shell blazeos_custom_apps/usr/bin/solar-settings
git commit -m "feat(wallpapers): render 60fps super_earth Blender OptiX pack and stage release binaries"
```
Then dispatch fresh `trust-reviewer` over the entire branch before concluding (and offer `5.15.0` RPM build/publish once user confirms!).
