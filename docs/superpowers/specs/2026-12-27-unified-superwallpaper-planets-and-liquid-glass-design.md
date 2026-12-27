# Unified SuperWallpaper Engine, Lock/Shell-Switch Transitions, Planetary 3D Packs & Liquid Glass Shader — Design Document

**Date:** 2026-12-27  
**Target Release:** Blaze SolarEvolution `5.15.0` (Fedora 45 Base, `solarui` + `solarui-config` + core alignment)  
**Status:** Ready for User Approval (Builder Check Completed)

---

## 1. Intent & Why

Users want BlazeOS live wallpapers to deliver true **Xiaomi HyperOS Super Wallpaper** ergonomics without burning background GPU/CPU cycles during normal desktop work:
1. **Zero-Idle-Load SuperWallpaper Lifecycle (`Super+L`, Suspend/Lid, & Unlock):** In `Transition` ("SuperWallpaper / Sinematik Geçiş") mode, locking the screen smoothly rewinds the wallpaper back to its distant/closed state (`Frame 0`) so the lock screen rests on the crisp, unblurred orbital/closed view. Unlocking plays the forward orbital dive/unfold animation and **smoothly decelerates (`ease-out`)** to a graceful stop at **0% idle CPU/GPU**. Abrupt constant-speed halts are an explicit anti-goal.
2. **Unified Across Both 3D Videos and GPU Shaders:** Both 3D planetary/sculptural video wallpapers (`super_saturn`, `super_earth`, `kinetic_bloom`, plus legacy `solar_eclipse` and `alpine_aurora`) and real-time Qt6 `.frag.qsb` GPU shaders (`liquid_glass`, `prism_squircle`, `silk_wave`) participate in SuperWallpaper mode (`%0` idle GPU), while still allowing continuous `Loop` mode whenever the user prefers.
3. **"Boyut değiştiriliyor..." Clean SuperWallpaper Shell-Switch Choreography:** When manually switching desktop shells (`Noctalia`, `Caelestia`, `end4-pC`, `ii-p3drovfx`, `We10X`) with SuperWallpaper active, the multi-monitor `"Boyut değiştiriliyor..."` overlay replaces GTA V heavy blur/zoom/flashes with crisp SuperWallpaper rewind (`zoom_out`) -> centered glass pill -> mirror-continuous forward dive (`zoom_in`).
4. **Three New Flagship Wallpapers + Intel iGPU Performance Fix:**
   - **Sıvı Cam Küreler (`liquid_glass`):** Ultra-lean 4K/60 FPS Qt6 GPU shader (~12 KiB, 4 analytical glass spheres, zero loops) with selectable color presets (**Okyanus Mavi, Günbatımı Turuncu, Kraliyet Moru, Zümrüt, Sistem Rengi**) morphing live over `450ms` via existing Shader ABI v1 `uAccent` + per-color static posters for Lock/SDDM/fallback.
   - **Super Satürn (`super_saturn`):** Blender 5.3.1 Cycles OptiX `1080p @ 60fps` orbital wide shot on Lock Screen diving smoothly with baked cubic ease-out into shimmering golden/rose-gold icy ring bands hugging Saturn's limb on Unlock.
   - **Super Dünya (`super_earth`):** Matching planetary Super Wallpaper — sunlit blue marble Earth with procedural continents, swirling cloud decks, cyan Rayleigh atmospheric limb halo, and subtle night-side city lights on Lock Screen, diving into glowing sunlit cloud decks & curved turquoise horizon on Unlock.
   - **`silk_wave.frag` Intel UHD GT2 Performance Fix:** Optimize per-pixel ALU load by ~6–8x (spine-bounded Y early-out + hoisted loop invariants + 22 analytically-broadened strands without inner `pow()`) to eliminate stutter on Intel CometLake-H UHD Graphics GT2.

---

## 2. Decisions Locked With User & Builder Calls

### User-Approved Choices
- **Unified Scope (Option A):** Both 3D Planets/Videos and GPU Shaders support SuperWallpaper (`Transition`, 0% idle GPU) as well as `Loop` and `Static`.
- **Approach 1:** Unified Quickshell/Qt6 SuperWallpaper & Dimension Transition Engine (no chained external GTK4 windows during shell switching).
- **Lock Screen Handling (Option 1A):** When `SolarWallpaperMode::Transition` (or `Loop` with a `transition_video`) is active, `lock_manager::resolve_lock_plan` delegates `Super+L` across **all** shells to unified **`blaze-lock`** with `SOLAR_LOCK_BLUR=0` and `SOLAR_LOCK_WALLPAPER=<Frame 0 / effective lock poster>`, so the lock screen always displays a razor-sharp, unblurred distant planet / closed pose and hands off with zero discontinuity on unlock. (When `Static` or regular `Loop` without `transition_video` is active, existing per-shell lock plan & `cfg.lock.blur_wallpaper` remain 100% untouched.)
- **Shell-Switch Choreography (Option 2A):** When `super_wallpaper` is active inside `shell-transition/shell.qml`, it **replaces** the GTA V heavy blur (`0.88`), `1.34x` scale zoom, and white flashes on `wpStage` with clean SuperWallpaper rewind (`zoom_out`) + fading frozen desktop capture + centered `"Boyut değiştiriliyor..."` glass pill. If the target shell becomes ready mid-rewind, `forward_video` seeks to the mirror timestamp (`duration - reversePos`) so fast shell switches dive smoothly back from mid-flight without stalling! (When `Static` mode is active, the classic GTA V 3-beat choreography runs untouched.)

### Architect / Builder Calls (Editable on Approval)
1. **[Builder Call — Multi-Monitor `WlrLayer.Overlay` VA-API Transition Surface]:** Replace the single-monitor GTK4 raw-RGB24 transition window for SuperWallpaper lock/unlock with a unified multi-monitor Quickshell surface (`blazeos_custom_apps/usr/share/solarui/solarwallpaper-transition/shell.qml`) using hardware-accelerated `QtMultimedia` (`VA-API`) + `ShaderEffect`:
   - Eliminates 373 MB/s raw RGB24 pipe overhead at 1080p60 and syncs across all monitors.
   - During **Pre-Lock Reverse**, renders on `WlrLayer.Overlay` and **holds `Frame 0` cleanly until `session_locked == true`** (up to a 2.5s safety handoff ceiling) so open windows NEVER flash between rewind completion and `blaze-lock` mapping.
   - During **Post-Unlock Forward**, if all outputs are covered by maximized/fullscreen windows (checked via existing Niri occlusion logic), plays smoothly on `WlrLayer.Background` (or settles immediately to resting still) instead of covering active windows for 2.5s and blocking user input; when desktop is visible, plays smoothly with `mask: Region {}` pass-through so desktop clicks are never swallowed!
2. **[Builder Call — Per-Color Posters & Bounded Pose for `liquid_glass`]:** Extend `SolarWallpaperColorVariant` with optional `poster` / `poster_light` fields and generate Dark + Light posters for each preset (`sapphire`, `amber`, `violet`, `emerald` -> ~0.9 MiB total) so `blaze-lock`, SDDM, and software fallback always match the user's selected color. Define `liquid_glass.frag` with clean reversible pose progression (`t=0` compact/lock orb spacing -> `t=rest` open overlapping glass composition), while periodic shaders (`prism_squircle`, `silk_wave`) execute smooth relative ease-out bursts from their current `uTime`.
3. **[Builder Call — Zero-CPU `inotify` Unlock Watcher]:** Hook into existing `$XDG_RUNTIME_DIR/solar/niri-pointer-state.json` (`session_locked: true -> false`) via an `inotify`-backed watcher inside `solar-shell autostart` (plus `blaze-lock` child-exit fallback) so unlock dives trigger reliably after **both** `Super+L`, lid-close/suspend, and shell-menu locks with **0% idle CPU**.
4. **[Builder Call — Keep Legacy Wallpapers (8 Built-Ins) & SuperWallpaper Default on Card Click]:** Retain `solar_eclipse.webm` and `alpine_aurora.webm` (8 total built-in wallpapers; zero upgrade breakage for 5.13/5.14 users; `solarui` RPM stays `<= 78 MiB`, well below GitHub's 100 MiB cap). When a user clicks any built-in gallery card while in `Static` mode in SolarSettings, activate **`Transition` ("SuperWallpaper — %0 Boşta Yük")** by default instead of `Loop`.

---

## 3. Approaches Considered

| Approach | Summary | Trade-offs | Decision |
| :--- | :--- | :--- | :--- |
| **Approach 1: Unified Quickshell/Qt6 SuperWallpaper & Dimension Transition Engine** | Multi-monitor Quickshell `WlrLayer.Overlay`/`Background` VA-API + `ShaderEffect` engine for lock/unlock, embedded directly inside `shell-transition/shell.qml` for shell switches, with ease-out shader bursts (0% idle GPU), live `uAccent` color swatches, RTX 4000 OptiX Saturn/Earth packs, and `silk_wave` Intel UHD optimization. | Touches `solar_wallpaper.rs`, `lock_manager.rs`, `shell_transition.rs`, `settings_gui.rs`, `solar-common`, and QML surfaces; delivers zero flash, multi-monitor sync, hardware VA-API 60 FPS, 0% idle GPU, and 4K live shader color morphing. | **Selected by User** |
| **Approach 2: Chain External GTK4 Transition Processes** | Keep static `shell-transition/shell.qml` and chain separate GTK4 RGB24 processes before/after shell switches; pre-render shaders to video. | Minimal QML edits, but introduces two-window flashes, single-monitor restriction, 373 MB/s RGB24 CPU overhead, loss of 4K shader crispness/live color switching, and larger RPMs. | Rejected |

---

## 4. Detailed Architecture & Component Design

### 4.1 Config & Metadata Schema (`solar-common` + `solar_wallpaper.rs`)
1. **`SolarWallpaperConfig` (`solarui/crates/solar-common/src/config.rs`):**
   - Add `#[serde(default)] pub accent_override: String` (`""` = inherit system `effective_appearance().accent_hex`; `#rrggbb` = explicit swatch override). Backward-compatible with existing `config.toml`.
2. **`SolarWallpaperMeta` (`solarui/crates/solar-shell/src/solar_wallpaper.rs`):**
   - Add:
     ```rust
     #[serde(default)]
     pub baked_ease_out: bool,
     #[serde(default)]
     pub color_variants: Vec<SolarWallpaperColorVariant>,
     ```
     where `SolarWallpaperColorVariant { id: String, label_tr: String, label_en: String, hex: String, #[serde(default)] poster: Option<String>, #[serde(default)] poster_light: Option<String> }` (all poster paths validated via existing `resolve_safe_meta_file` symlink + `canonicalize()` containment guard!).
   - Update `effective_mode_for_asset`: **allow `SolarWallpaperMode::Transition` for BOTH `Shader` and `Video`** (no longer downgrading shaders to `Loop`).
   - Update `resolve_effective_poster_with_accent(asset, is_dark, accent_override)` so selecting `amber`/`violet`/`emerald` resolves the matching variant poster (falling back cleanly to default poster when `system` or unmatched).
   - Update `ui_capabilities_for_asset`: shaders advertise `supports_transition = true` and `color_variants`; standalone `.frag.qsb` without poster still keeps `can_sync_sddm = false`.
3. **`WallpaperRuntimeState` (`swp_state.json`) Backward-Compatible Extensions:**
   - `motion_mode: String` — `"loop"` | `"super_forward"` | `"super_reverse"` | `"super_rest"`
   - `motion_nonce: u64` — incremented on every burst trigger (`session-start`, `unlock`, `apply`, `lock`)
   - `motion_duration_ms: u32` — `2500` forward ease-out, `950` reverse rewind

### 4.2 Unified SuperWallpaper Shader Engine (`solarwallpaper-bg/shell.qml`)
- **Live 450ms Color Morphing:** Add `property color animatedAccent: root.accentHex` with `Behavior on animatedAccent { ColorAnimation { duration: 450; easing.type: Easing.InOutCubic } }` and bind `uAccent: root.animatedAccent` on `ShaderEffect` (Shader ABI v1 `std140` binding 0 remains 100% unchanged).
- **Cubic Ease-Out & Rewind Burst Controller (0% Idle GPU):**
  - `motionMode === "loop"`: continuous 60 FPS (pausing on occlusion/fullscreen/lock as in 5.14.0).
  - `motionMode === "super_forward"` (on new `motionNonce`): runs `burstProgress` `0.0 -> 1.0` over `motionDurationMs` (`~2500ms`), advancing `shaderTime` with `velocity = 0.05 + 2.35 * Math.pow(1.0 - p, 2.4)` (brisk orbital entry gliding smoothly to `0.0`). At `p >= 1.0`, sets `burstActive = false` -> **`shaderFrameAnim.running` and `shaderSwTimer.running` become `false` (0 FPS / 0% GPU)** while the final crisp 4K frame stays composited on screen!
  - `motionMode === "super_reverse"` (on pre-lock): rewinds `shaderTime` smoothly over `~950ms` using `velocity = 2.6 * Math.sin(Math.PI * p)` and halts cleanly at `p >= 1.0`.
  - During `450ms` Light/Dark or color-swatch transitions while resting (`super_rest`), `FrameAnimation` runs *only* while `animatedDarkMode` or `animatedAccent` animates, then drops straight back to **0% GPU**.
  - `mask: Region {}` preserved on both `PanelWindow`s.

### 4.3 Multi-Monitor Video SuperWallpaper Transition Surface, Lock (`Super+L`) & Unlock
1. **New Multi-Monitor Quickshell Transition Surface (`blazeos_custom_apps/usr/share/solarui/solarwallpaper-transition/shell.qml`):**
   - Driven by `$XDG_RUNTIME_DIR/solar/swp_transition.json` (atomic temp-write + rename, guarded by `owner_pid` liveness + 6s hard ceiling).
   - Uses `QtMultimedia` (`MediaPlayer` + `VideoOutput`, Intel VA-API hardware decode at 60 FPS) across `Variants { model: Quickshell.screens }` — zero raw RGB24 pipe overhead!
   - **Pre-Lock (`direction: "reverse"`, `WlrLayer.Overlay`):** Plays `reverse.webm` once -> locks onto `first_frame` (`Frame 0`) -> writes `swp_transition_at_rest` marker -> holds `Frame 0` cleanly until Rust signals `phase: "done"` (after `blaze-lock` maps and `session_locked == true`, max 2.5s handoff ceiling) -> `Qt.quit()`. Zero desktop flash!
   - **Post-Unlock / Login (`direction: "forward"`):**
     - Uses `WlrLayer.Overlay` with `mask: Region {}` when desktop is visible, or `WlrLayer.Background` with `mask: Region {}` when maximized windows occlude the outputs (never blocking user clicks/typing!).
     - Plays `forward.webm` with smooth ease-out:
       - If `baked_ease_out == true` (`super_saturn`, `super_earth`): plays at native `playbackRate = 1.0` (60 FPS cubic ease-out baked directly into Blender camera curve!).
       - If `baked_ease_out == false` (`kinetic_bloom`, legacy, custom user videos): smoothly ramps `MediaPlayer.playbackRate` over the final 25% of duration (`1.0 -> 0.42` cubic ease-out curve!) so **every** video wallpaper decelerates smoothly to rest!
     - On playback end, locks onto crisp `last_frame` / open `poster`, fades cleanly (`220ms`) onto identical static desktop wallpaper (0% CPU/GPU) or pre-warmed `Loop` daemon, and exits!
   - Falls back gracefully to static poster / immediate exit on software renderers (`GraphicsInfo.Software`) or `MediaPlayer.Error`.
2. **Pack Preparation Upgrade (`solar_wallpaper.rs`):**
   - Preserve native **60 FPS** when generating cached `reverse.webm` for built-in 60 FPS `transition_video` packs (`super_saturn`, `super_earth`, `kinetic_bloom`), and generate `reverse.webm` eagerly on `apply` in `Transition` mode (background non-blocking if invoked on `Super+L` when uncached).
3. **Lock Manager Integration (`lock_manager.rs`):**
   - In `resolve_lock_plan(..., super_wallpaper_active: bool)`: when `super_wallpaper_active == true` (Option 1A), route to `[LockStrategy::BlazeLock, LockStrategy::ExternalFallback]` across all shells.
   - In `build_blaze_lock_cmd`: when `super_wallpaper_active == true`, set `SOLAR_LOCK_WALLPAPER` to `Frame 0` (`pack.first_frame` for videos, or effective variant poster for shaders) and `SOLAR_LOCK_BLUR=0` for a crystal-clear distant planet lock screen!
   - In `execute_lock`: run bounded pre-lock reverse (`<= 3.5s` ceiling, skipped immediately if uncached/error so `Super+L` NEVER stalls!), spawn `blaze-lock` while overlay holds `Frame 0`, signal overlay done once locked!
4. **Zero-CPU Unlock Watcher (`solar-shell autostart` + `solar_wallpaper.rs`):**
   - Watch `$XDG_RUNTIME_DIR/solar/niri-pointer-state.json` via `inotify` inside `solar-shell autostart` (reusing existing runtime state file written by patched Niri).
   - Whenever `session_locked` transitions `true -> false`:
     - Video in `Transition` (or `Loop` with `transition_video`): trigger `Forward` SuperWallpaper dive!
     - Shader in `Transition`: increment `motion_nonce` + set `motion_mode = "super_forward"` in `swp_state.json` -> immediate 2.5s cubic ease-out glide -> 0% GPU rest!

### 4.4 "Boyut değiştiriliyor..." Clean SuperWallpaper Integration (Option 2A)
- **Rust (`shell_transition.rs`):**
  - When `SolarConfig::load().solar_wallpaper.mode != Static` and a valid video pack (`reverse_video` + `forward_video`) or shader (`.frag.qsb`) is active, embed `"super_wallpaper": { ... }` into `shell-transition.json`.
  - Pause any running `solarwallpaper-bg` daemon while `TransitionGuard` is active so two video decoders never contend; extend `finish_success()` wait ceiling from `1400ms` to `3400ms` when `super_wallpaper` is active so the full ease-out dive completes cleanly.
- **QML (`blazeos_custom_apps/usr/share/solarui/shell-transition/shell.qml`):**
  - When `superWallpaper !== null && stageRoot.useEffects`:
    - **Clean SuperWallpaper branch (Option 2A):** Bypass `MultiEffect` blur (`0.88`), `1.34x` zoom, and white flashes on `wpStage`. Keep the outgoing desktop capture receding cleanly (`scale 1.0 -> 0.88`, `opacity 1 -> 0` over `340ms`) and the centered `"Boyut değiştiriliyor..."` + target shell pill floating cleanly over the crisp live SuperWallpaper!
    - **Video:** On `zoom_out`, play `reverse_video` via `QtMultimedia`; hold `first_frame` if waiting. On `zoom_in`, compute mirror seek timestamp `mirrorMs = Math.max(0, revDuration - revPos)` if rewind is still in progress (`< 92%`), switch to `forward_video` seeking to `mirrorMs`, play forward with cubic ease-out, and dissolve cleanly (`240ms`) onto the live new shell!
    - **Shader:** On `zoom_out`, smoothly rewind `uTime`; on `zoom_in`, glide forward with ease-out and dissolve cleanly onto the live new shell!
  - When `superWallpaper === null` (Static mode) or software fallback: existing GTA V 3-beat choreography runs 100% unchanged.

### 4.5 New Flagship Assets & Intel UHD GT2 Shader Optimization

1. **`silk_wave.frag` Intel UHD GT2 60 FPS Optimization:**
   - Compute `spineY`, `twist`, `ribbonAmp`, `cos(twist * 0.90)`, `cos(nx * 2.0 - w)` and exact vertical bound `envHalfH` **before** the loop; early-return if `abs(p.y - spineY) > envHalfH` (~55% fewer active pixels).
   - Reduce `STRANDS` `44 -> 22` with calibrated `sigma` & luminance curve, pre-skip `if (abs(dy) > sigma * 3.2) continue;` before `exp()`, and replace inner `pow()` with fast algebraic multiply (`w * sqrt(w)`).
   - Target: **6–8x lower ALU cost** on Intel CometLake-H UHD Graphics GT2 with visually verified parity to v2 posters.

2. **`liquid_glass` ("Sıvı Cam Küreler" / "Liquid Glass Spheres") — New Qt6 GPU Shader:**
   - Source: `solarui/assets/wallpapers/shaders/liquid_glass.frag` -> `liquid_glass.frag.qsb` (~11 KiB, ABI v1, zero inner loops, 4 analytical 3D glass spheres + optical edge refraction + Fresnel rim glow + IGN dither).
   - `liquid_glass.meta.json`: `kind: "shader"`, `supports_transition: true`, `theme_adaptive: true`, `accent_reactive: true`, `sort_order: 15`, with 5 `color_variants` (`sapphire` `#2f8cff`, `amber` `#ff6a24`, `violet` `#9d4edd`, `emerald` `#10b981`, `system` `""`) and dedicated Dark/Light posters per color preset generated via `scripts/build_shader_wallpapers.py`.
   - `settings_gui.rs`: Compact color-swatch selector row shown whenever the selected wallpaper defines `color_variants`; clicking a swatch updates `accent_override` and morphs live in 450ms; clicking any built-in card from `Static` mode defaults to `Transition` ("SuperWallpaper").

3. **`super_saturn` ("Super Satürn" / "Super Saturn") — Blender 5.3.1 Cycles OptiX (RTX 4000):**
   - Script: `scripts/render_super_saturn_blender.py` (mandatory 6-frame contact-sheet visual gate before full render!).
   - `super_saturn_transition.webm`: `1920x1080 @ 60fps`, 150 frames (`2.5s`), VP9 CRF 20 (`~4.5–6.5 MiB`), curved orbital dive from sunlit distant ringed Saturn in starfield down to shimmering golden/rose-gold ring bands hugging Saturn's burnt-amber curved horizon — **baked cubic ease-out** landing!
   - `super_saturn.webm`: `1920x1080 @ 60fps`, 240 frames (`4.0s`), VP9 CRF 20 (`~3.5–4.5 MiB`), seamless periodic micro-drift locked bit-for-bit to `Transition(last_frame)`.
   - `super_saturn.poster.jpg` (close-up horizon), `super_saturn.thumb.jpg`, `super_saturn.meta.json` (`baked_ease_out: true`, `sort_order: 5`).

4. **`super_earth` ("Super Dünya" / "Super Earth") — Blender 5.3.1 Cycles OptiX (RTX 4000):**
   - Script: `scripts/render_super_earth_blender.py` (mandatory 6-frame contact-sheet visual gate before full render!).
   - Procedural zero-copyright multi-octave continents, oceans, swirling cloud deck casting micro-shadows, luminous cyan-blue Rayleigh Fresnel limb halo, and subtle warm amber night-side city lights.
   - `super_earth_transition.webm`: `1920x1080 @ 60fps`, 150 frames (`2.5s`), VP9 CRF 20 (`~5.0–7.0 MiB`), sweeping orbital dive with **baked cubic ease-out** down over glowing sunlit cloud decks & curved turquoise horizon!
   - `super_earth.webm`: `1920x1080 @ 60fps`, 240 frames (`4.0s`), VP9 CRF 20 (`~3.5–4.5 MiB`), seamless periodic cloud/orbital drift locked bit-for-bit to `Transition(last_frame)`.
   - `super_earth.poster.jpg`, `super_earth.thumb.jpg`, `super_earth.meta.json` (`baked_ease_out: true`, `sort_order: 6`).

---

## 5. Constraints & Invariants

1. **RPM Size Headroom (`< 100 MiB`):** `solarui-5.15.0-1.blaze.x86_64.rpm` MUST remain `<= 82 MiB` (`53.5 MiB` base + `<= 22 MiB` Saturn + Earth + Liquid Glass posters = `<= 76 MiB`).
2. **Wayland Pass-Through Mask:** `solarwallpaper-bg/shell.qml` and unlocked `solarwallpaper-transition/shell.qml` MUST keep `mask: Region {}`.
3. **Lock Safety Guarantee:** Pre-lock reverse MUST NEVER prevent or hang `Super+L` (`<= 3.5s` hard ceiling; immediate skip on uncached pack or error).
4. **Zero Hardcoded Home Paths & Zero Emojis:** Across all Rust, QML, Python, GLSL, `.meta.json`, docs, and stripped binaries (`solar-shell` == `solar-settings` byte-identical).
5. **Contact-Sheet Gate:** Both `super_saturn` and `super_earth` MUST pass a 6-frame `1920x1080` visual inspection via `read_file` before running full 60 FPS OptiX renders.
6. **Packaging Ownership:** `packaging/specs/solarui.spec` already owns `/usr/share/solarui` (includes new `solarwallpaper-transition/shell.qml`) and `/usr/share/backgrounds/blazeos/solarwallpapers` (includes all 8 built-ins). Zero new Fedora runtime RPMs required.

---

## 6. Verification Strategy

- **Rust Unit Tests (Podman `localhost/blaze-f45-rust:latest`):**
  - `solar-common`: `accent_override` config roundtrip & legacy TOML compatibility.
  - `solar-shell`: `color_variants` & `baked_ease_out` `.meta.json` parsing + path traversal guard, `Shader + Transition` mode support, `resolve_effective_poster_with_accent`, `resolve_lock_plan` Option 1A delegation + `SOLAR_LOCK_BLUR=0`, `build_transition_state_json` with video/shader/static `super_wallpaper`, `compute_ease_out_playback_rate` curve bounds, `swp_state.json` `motion_mode`/`motion_nonce`.
- **Shader & Asset Verification:**
  - `qsb-qt6 --qt6` + `qsb-qt6 -d` ABI v1 verification for `liquid_glass.frag.qsb` and optimized `silk_wave.frag.qsb`.
  - Visual inspection (`read_file`) of `liquid_glass` across all 4 color presets + Light/Dark, optimized `silk_wave` parity check, and `super_saturn` + `super_earth` 6-frame contact sheets + boundary continuity MAE (`MAE(trans_last, loop_0) < 2.0/255`).
- **Live Wayland Desktop Verification (`eDP-1` Intel UHD GT2):**
  - Live `quickshell` test of `solarwallpaper-bg/shell.qml` (`super_forward` -> confirmed 0 FPS idle halt; `super_reverse`; live 450ms `liquid_glass` color morph; smooth 60 FPS `silk_wave`).
  - Live `quickshell` test of `solarwallpaper-transition/shell.qml` (reverse -> hold Frame 0; forward ease-out) and `shell-transition/shell.qml` (clean Option 2A reverse -> mirror forward).
  - Live `solar-settings --tab solarwallpaper` GTK4 screenshot verifying all 8 built-in wallpapers + `liquid_glass` color swatches.
- **Audit, Reliability & Review:**
  - `tests/reliability/`, `tests/test_audit_regressions.py`, `tests/test_security_audit_regressions.py`, `packaging/check_ownership.py`, and independent `trust-reviewer` audit.
  - Note: Full BIOS + UEFI QEMU ISO E2E (`tests.e2e.run_e2e --all --firmware both`) remains required before cutting a new ISO release.
