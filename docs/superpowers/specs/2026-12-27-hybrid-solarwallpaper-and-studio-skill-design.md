# BlazeOS Hybrid SolarWallpaper Engine (Qt6 GPU Shader + Blender OptiX 3D) & `blaze-live-wallpaper-studio` Skill Design

**Date:** 2026-12-27
**Scope:** `solarui/crates/solar-common`, `solarui/crates/solar-shell`, `blazeos_custom_apps/usr/share/solarui/solarwallpaper-bg/shell.qml`, `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/`, `solarui/assets/wallpapers/shaders/`, `scripts/`, `.agents/skills/blaze-live-wallpaper-studio/`, and RPM packaging specs.
**Status:** Ready for user approval (Approach 1 Hybrid Engine + 1A HyperOS Chained Handoff + 2B Adaptive Light/Dark Shaders).

---

## 1. Intent & Why

BlazeOS currently ships `SolarWallpaper` with two CPU-generated `1920x1080 @ 24fps` VP9 clips (`solar_eclipse.webm`, `alpine_aurora.webm`, ~4.4–5.0 MiB each) rendered via a C99 OpenMP script (`scripts/generate_solarwallpapers.py`) and played back only as video (`qtmultimedia` or `frame_ring`).

The user supplied three flagship motion concepts and requested:
1. **Flagship-grade BlazeOS live wallpapers** inspired by all three concepts with maximum visual fidelity and minimal runtime overhead:
   - **Concept 1 (`kinetic_bloom` — "Kinetik Yaprak" / "Kinetic Bloom"):** Pure obsidian-black void (`#000000`) with a sculptural 3D helical fan of 28–34 curved, micro-ribbed translucent teal/pearl glass-silk petals blooming from a luminous central droplet, swept by grazing pearlescent highlights. Supports **Xiaomi HyperOS-style chained SuperWallpaper transitions**: SDDM Frame 0 (closed bud) -> 60 FPS login unfold (`kinetic_bloom_transition.webm`) -> zero-seam handoff into continuous breathing `Loop` (`kinetic_bloom.webm`) or 0%-CPU resting frame in `Transition` mode -> smooth reverse fold on lock/logout!
   - **Concept 2 (`prism_squircle` — "Prizma Squircle" / "Prism Squircle"):** Real-time Qt6 GPU shader with concentric expanding superellipse (squircle) beveled glass rings exhibiting crisp amber-gold vs. cobalt-blue spectral chromatic dispersion and rhythmic optical defocus breathing, adapting smoothly between **Light Mode** (matte studio gray `#898d93`) and **Dark Mode** (deep obsidian glass `#0b0e14`).
   - **Concept 3 (`silk_wave` — "İpek Dalga" / "Silk Wave"):** Real-time Qt6 GPU shader featuring a floating horizontal 3D dotted filament-mesh silk ribbon undulating gracefully in perspective with soft lateral depth fade, adapting smoothly between **Dark Mode** (pure OLED obsidian black `#000000` with luminous white/silver silk) and **Light Mode** (clean porcelain-ivory `#f4f5f7` with deep graphite ink-silk).
2. **A reusable project skill (`blaze-live-wallpaper-studio`)** so future concept videos or art directions can be reproduced with the same Shader-vs-Blender architecture, ABI contracts, and visual verification gates.

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- **G1 — Hybrid Dual-Engine SolarWallpaper Runtime (Zero Extra ISO Packages):**
  - Extend `solar_wallpaper.rs` and `/usr/share/solarui/solarwallpaper-bg/shell.qml` with a third native rendering backend: **`shader`** (Qt6 `QtQuick` `ShaderEffect` executing pre-compiled `.frag.qsb` RHI binaries).
  - Pre-compile `.frag.qsb` files at build time via `/usr/bin/qsb-qt6 --qt6` so the BlazeOS runtime ISO requires **zero** new RPM dependencies (`ShaderEffect` is built into `qt6-qtdeclarative`).
  - Connect the `shader` backend to the existing Niri IPC occlusion / fullscreen / GameZone / lock / DPMS / battery / power-save controller so paused shaders freeze cleanly with **0.0% CPU and 0.0% GPU** (`FrameAnimation.running = false`).
  - Throttle shader playback gracefully on software/VM GPUs (`GpuDecodeTier::SoftwareAdaptive`, e.g., QEMU `llvmpipe`) and fall back automatically to the static `1920x1080` poster frame on `ShaderEffect.Error`.
- **G2 — Xiaomi HyperOS-Style Chained Unfold -> Loop Handoff & 60 FPS Hardware Playback (1A):**
  - Support optional `transition_video` in wallpaper pack metadata (`kinetic_bloom_transition.webm`) engineered so `transition_video` final frame (`Frame 179`) matches `entry` (`kinetic_bloom.webm` `Frame 0`) seamlessly.
  - When a wallpaper provides `transition_video`:
    - In **`Loop` mode on login (`session-start`)**: pre-warm `solarwallpaper-bg` (`Loop` daemon) behind the fullscreen `transition-in` window so once the 60 FPS bud-to-bloom unfold completes, the transition window cross-fades cleanly (`~220ms`) directly onto the already-running breathing `kinetic_bloom.webm` loop underneath with zero flash or frame jump.
    - In **`Loop` mode on logout/lock/preview (`transition-out`)**: stop `loop_daemon` cleanly, present the open-bloom frame on the fullscreen transition player, rewind `reverse.webm` back to Frame 0 (closed droplet), and execute the post-action (if `action == None` i.e. preview while `mode == Loop`, cleanly resume `loop_daemon` afterwards!).
    - In **`Transition` mode**: unfold on login -> freeze on Final Frame (open bloom, 0% idle CPU/GPU) -> rewind on lock/logout.
    - **`sync-sddm`**, **`Preview Login Glide`**, and **`Preview SDDM Rewind`** ALWAYS resolve the `transition_video` pack whenever the active wallpaper defines one, regardless of whether `mode` is `Transition` or `Loop`.
  - Upgrade `run_transition_player` to play native clip FPS up to **`60 FPS`** on `HardwareGpu` (keeping `15 FPS` at `1280x720` on `SoftwareAdaptive` VMs).
- **G3 — Live Theme-Adaptive Shaders (`appearance_sync.rs` -> `swp_state.json`, 2B):**
  - Both built-in shaders (`prism_squircle`, `silk_wave`) visually adapt between Light (`uDarkMode = 0.0`) and Dark (`uDarkMode = 1.0`) BlazeOS presets (`!cfg.effective_appearance().preset.is_light()`).
  - Switching theme presets in SolarUI (`appearance_sync.rs`) immediately pushes updated `dark_mode`, `accent_hex`, and theme-matched `poster_path` into `$XDG_RUNTIME_DIR/solar/swp_state.json` without restarting the Quickshell surface, and `shell.qml` smoothly morphs `uDarkMode` over `450ms` (`Easing.InOutCubic`).
- **G4 — Metadata-Driven Wallpaper Catalog & Responsive Gallery UI:**
  - Replace the hardcoded 2-item list in `list_builtin_solarwallpapers()` with a metadata-driven scanner (`*.meta.json` in `/usr/share/backgrounds/blazeos/solarwallpapers/` plus `$XDG_DATA_HOME/solarui/solarwallpapers/`), preserving backward compatibility with legacy `.webm` assets (`solar_eclipse`, `alpine_aurora`).
  - Upgrade `build_solar_wallpaper_card()` in `settings_gui.rs` to a wrapping `gtk4::FlowBox` gallery displaying all built-in/user wallpapers with thumbnails, engine/FPS badges (`GPU Shader 60 FPS` / `3D Video 60 FPS`), and honest disabled states with tooltips on Transition-only controls for shader wallpapers.
- **G5 — Three Flagship Built-in Wallpapers + Reusable `blaze-live-wallpaper-studio` Skill:**
  - Deliver `prism_squircle.frag.qsb`, `silk_wave.frag.qsb`, `kinetic_bloom.webm` + `kinetic_bloom_transition.webm` (with posters, thumbnails, metadata), and TDD-validated `.agents/skills/blaze-live-wallpaper-studio/SKILL.md`.

### Non-Goals
- Runtime GLSL compilation on end-user machines (all `.frag.qsb` assets are pre-baked during build/authoring via `qsb-qt6`).
- Audio-reactive / PipeWire FFT wallpaper coupling in this release.
- Installing external third-party wallpaper daemons (`mpvpaper`, `swww`, `linux-wallpaperengine`) or adding new ISO RPM dependencies.
- Runtime `ShaderEffect.grabToImage()` poster synthesis for arbitrary standalone custom `.frag.qsb` files (handled cleanly via `[Architect Call]` in Section 4.5).

### Anti-Goals (Failure Conditions Even If Code Compiles)
- Visible 8-bit color banding on matte gray / porcelain white (`prism_squircle`, `silk_wave` Light) or obsidian black (`silk_wave` Dark, `kinetic_bloom`) gradients.
- Aspect-ratio distortion (squircle turning oval on `16:9` / `21:9` / portrait outputs).
- Visible flicker, gray compositor flash, or pose jump during `kinetic_bloom` `Transition -> Loop` login handoff.
- `WlrLayer.Background` swallowing desktop clicks (missing `mask: Region {}`) or failing to clear on static wallpaper selection from Files/Settings.
- Continuous GPU/CPU spin while occluded, locked, DPMS off, or in GameZone/fullscreen games.
- Crashing, showing a black/blank desktop, or timing out in Legacy BIOS / UEFI QEMU `llvmpipe` software rendering.
- Hardcoded `/home/<user>` paths or emojis anywhere in source code, scripts, QML, metadata, or specs.
- Unverified "blind" Blender or shader assets shipped without visually inspecting rendered keyframes (in both Light & Dark states for adaptive shaders).

---

## 3. Approaches Considered & Selected

| Approach | Description | Trade-offs | Decision |
| :--- | :--- | :--- | :--- |
| **1. Hybrid Dual-Engine (`ShaderEffect` + Blender OptiX Video) + 1A Chained Handoff + 2B Adaptive Shaders** | Add native Qt6 `.frag.qsb` GPU shader backend with live Light/Dark theme sync; author Concepts 2 & 3 as adaptive GPU shaders (~10 KiB, native 4K/60fps) and Concept 1 as Blender 5.3 OptiX 3D 1080p@60fps chained Transition + Loop `.webm` clips, plus reusable `blaze-live-wallpaper-studio` skill. | Adds ~350 LOC across Rust/QML and requires careful `Transition -> Loop` handoff and `llvmpipe` testing, but yields zero-artifact 4K sharpness, ~10 KiB shader footprint, smooth Light/Dark live morphing, real 3D SSS/refraction Bloom with HyperOS-style unfold, and reusable studio workflow. | **Selected by user** |
| **2. Video-Only (`.webm` for all 3)** | Render all three concepts offline to `1920x1080` VP9 `.webm` files without extending `SolarWallpaper` runtime. | Faster short-term, but VP9 `yuv420p` introduces banding on studio gray prisms and softens thin monochrome filaments, cannot morph live between Light/Dark themes, and adds +15–25 MiB to ISO. | Rejected |
| **3. Pure Real-Time 3D (`QtQuick3D` for all 3)** | Build Concept 1 in `QtQuick3D` instead of Blender Cycles OptiX. | Adds heavy `qt6-qtquick3d` runtime dependency to ISO, loses physically accurate multi-bounce SSS/transmission/AgX studio look of Cycles, and raises laptop GPU draw. | Rejected |

---

## 4. Technical Architecture & Contracts

### 4.1 SolarWallpaper Shader ABI v1 (`.frag` -> `.frag.qsb`)
Every shader wallpaper source lives in `solarui/assets/wallpapers/shaders/<id>.frag` and is compiled with:
```bash
/usr/bin/qsb-qt6 --qt6 -o blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/<id>.frag.qsb solarui/assets/wallpapers/shaders/<id>.frag
```

All `.frag` shaders MUST conform to this exact `std140` binding-0 layout so `shell.qml` drives every shader generically without per-wallpaper QML code:
```glsl
#version 440

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;      // QtQuick automatic MVP matrix
    float qt_Opacity;    // QtQuick automatic item opacity
    float uTime;         // Monotonic/wrapped seconds (0..3600) paused when occluded
    float uSpeed;        // Playback speed multiplier (default 1.0)
    float uDarkMode;     // Smoothly interpolated 0.0 (Light) .. 1.0 (Dark)
    vec2 uResolution;    // Output pixel dimensions (width, height)
    vec4 uAccent;        // SolarUI theme accent color RGBA
} ubuf;
```
- **Coordinate convention:** `vec2 p = (qt_TexCoord0 * ubuf.uResolution - 0.5 * ubuf.uResolution) / min(ubuf.uResolution.x, ubuf.uResolution.y);` guarantees isotropic geometry on `16:9`, `16:10`, `21:9`, and rotated portrait screens.
- **Anti-banding rule:** Every shader applies subtle per-pixel Interleaved Gradient Noise (IGN) triangular dithering (`±0.5/255.0`) before final output so smooth gray/porcelain/obsidian gradients show zero 8-bit stepping.
- **Premultiplied alpha / opacity:** Fullscreen opaque wallpaper shaders output `vec4(col * ubuf.qt_Opacity, ubuf.qt_Opacity)` with `blending: false` on `ShaderEffect`.

### 4.2 Metadata Manifest & Pack Discovery (`<id>.meta.json`)
Built-in wallpapers live under `/usr/share/backgrounds/blazeos/solarwallpapers/` (and optional user studio wallpapers under `$XDG_DATA_HOME/solarui/solarwallpapers/` or `~/.local/share/solarui/solarwallpapers/`).

Schema (`SolarWallpaperMeta` in `solar_wallpaper.rs`):
```json
{
  "id": "prism_squircle",
  "kind": "shader",
  "title_tr": "Prizma Squircle",
  "title_en": "Prism Squircle",
  "entry": "prism_squircle.frag.qsb",
  "transition_video": null,
  "poster": "prism_squircle.poster.jpg",
  "poster_dark": "prism_squircle.poster_dark.jpg",
  "poster_light": "prism_squircle.poster.jpg",
  "thumb": "prism_squircle.thumb.jpg",
  "supports_transition": false,
  "theme_adaptive": true,
  "fps_hw": 60,
  "fps_sw": 12,
  "speed": 1.0,
  "accent_reactive": false,
  "sort_order": 20
}
```
- **Poster Selection Rule:** `resolve_effective_poster(meta, is_dark)`:
  - When `is_dark == true`, prefers `poster_dark` (if present and exists) -> else `poster`.
  - When `is_dark == false`, prefers `poster_light` (if present and exists) -> else `poster`.
  - For `kinetic_bloom`, `poster` (`kinetic_bloom.poster.jpg`) depicts the canonical **open bloom** (used for `Loop` static fallback and gallery base), whereas `frame_first.jpg` extracted from `kinetic_bloom_transition.webm` depicts the **closed glowing bud** (used for SDDM Frame 0!).
- **Backward Compatibility:**
  - `SolarConfig.solar_wallpaper.video_path` keeps its existing field name in `config.toml` and now accepts `.frag.qsb` paths alongside `.mp4/.webm/.mkv/.mov/.m4v`.
  - Legacy `.webm` files without a `.meta.json` (`solar_eclipse.webm`, `alpine_aurora.webm`) remain automatically discovered with their existing localized titles and default video metadata.

### 4.3 Runtime State Machine & Live Theme Push (`solar_wallpaper.rs`, `appearance_sync.rs` <-> `shell.qml`)
Extend `WallpaperRuntimeState` serialized to `$XDG_RUNTIME_DIR/solar/swp_state.json`:
- `backend`: `"shader" | "qtmultimedia" | "frame_ring"`
- `paused`: `bool`
- `pause_reason`: `Option<String>`
- `video_path`: `String` (empty for pure shaders)
- `shader_path`: `Option<String>` (`#[serde(default)]`)
- `poster_path`: `String` (theme-appropriate `1920x1080` static fallback; empty only if standalone custom `.frag.qsb` has no poster)
- `fps`: `u32` (60 on HW GPU; 12 on `SoftwareAdaptive` for shaders, 8 for frame_ring)
- `width`, `height`: `i32`
- `shader_speed`: `f32` (`#[serde(default = "default_one")]`)
- `shader_software_mode`: `bool` (`#[serde(default)]`)
- `dark_mode`: `bool` (`#[serde(default = "default_true")]`)
- `accent_hex`: `String` (`#[serde(default)]`)
- `ring_manifest_path`: `Option<String>`

**Live Theme Push (2B):**
- Add `pub fn sync_appearance_to_active_loop(cfg: &SolarConfig)` in `solar_wallpaper.rs`, invoked by `appearance_sync::sync_system_appearance_in_home()` (when `run_external_cmds == true`) and `appearance_sync::sync_system_appearance()`.
- If `swp_state.json` exists and `solarwallpaper-loop.pid` is alive (and active backend is `"shader"`), update `dark_mode` (`!cfg.effective_appearance().preset.is_light()`), `accent_hex`, and theme-matched `poster_path` atomically in `swp_state.json` (while the loop daemon's own state-write loop reads fresh `dark_mode`/`accent_hex` on every write so daemon pause/resume transitions never clobber the updated theme!).
- In `shell.qml`:
  - `property real targetDarkMode: root.darkMode ? 1.0 : 0.0`
  - `property real animatedDarkMode: targetDarkMode` with `Behavior on animatedDarkMode { NumberAnimation { duration: 450; easing.type: Easing.InOutCubic } }`
  - `ShaderEffect` binds `uDarkMode: animatedDarkMode` and `uAccent: Qt.color(root.accentHex || "#38bdf8")`!

**QML Shader Lifecycle (`solarwallpaper-bg/shell.qml`):**
1. Static poster (`imgA`/`imgB`) renders immediately at `z: 1..2` (or transparent/dark color if no poster).
2. When `root.backend === "shader"` and `root.shaderPath.length > 0` and `!root.shaderFailed`:
   - `shaderHost` (`z: 3`) instantiates a `ShaderEffect` with `fragmentShader: "file://" + root.shaderPath`, `blending: false`, and ABI v1 uniforms.
   - Hardware GPU (`!root.shaderSoftwareMode`): Qt6 `FrameAnimation` increments `uTime = (uTime + frameTime * uSpeed) % 3600.0` strictly when `!root.isPaused`.
   - Software/VM GPU (`root.shaderSoftwareMode`): `FrameAnimation` stays disabled; lightweight `Timer` ticks at `root.frameFps` (12 FPS -> `83ms`) only when `!root.isPaused`.
   - `shaderHost.opacity` becomes `1.0` when `status === ShaderEffect.Compiled`; on `ShaderEffect.Error`, QML sets `root.shaderFailed = true` and leaves `posterPath` visible without crashing.
   - When `root.isPaused === true`, both `FrameAnimation` and `shaderSwTimer` stop completely -> **0.0% CPU / 0.0% GPU**!
3. Preserve `mask: Region {}` and `exclusionMode: ExclusionMode.Ignore` on both `WlrLayer.Background` (`solar-wallpaper-bg`) and optional `WlrLayer.Bottom` (`solar-wallpaper-bottom`).

### 4.4 HyperOS Chained `Transition -> Loop` Handoff & 60 FPS Transition Player (1A)
- **Pack Resolution (`load_pack_for_purpose`):**
  - Distinguish `PackPurpose::Loop` (uses `meta.entry`, e.g. `kinetic_bloom.webm`) vs `PackPurpose::Transition` (prefers `meta.transition_video` if defined, e.g. `kinetic_bloom_transition.webm`, else `meta.entry`).
  - `pack_cache_key` bumps to `swp-v3:<purpose>:` so Loop and Transition packs live cleanly in distinct cache directories without clobbering each other.
  - `sync-sddm`, `transition-in`, and `transition-out` ALWAYS use `PackPurpose::Transition` (ensuring SDDM Frame 0 is the closed droplet and login/logout transitions always unfold/fold cleanly whether `mode` is `Transition` or `Loop`!).
- **Chained Login Handoff (`handle_session_start()` when `mode == Loop` and wallpaper has `transition_video`):**
  1. Check session-once stamp `$XDG_RUNTIME_DIR/solar/solarwallpaper-login.played`; if already played, simply spawn `loop_daemon` as usual.
  2. Write stamp, sync Niri backdrop layer-rules (`sync_system_appearance_headless`), apply `open-bloom` static fallback underneath, and **pre-warm `spawn_detached_loop_daemon(200)`** so `solarwallpaper-bg` (`kinetic_bloom.webm`) mounts cleanly on `WlrLayer.Background` while covered by the fullscreen transition window!
  3. Immediately run `run_transition_player(Forward, None)` using `PackPurpose::Transition` (`kinetic_bloom_transition.webm` @ 60 FPS on HW GPU): starts on Frame 0 (closed bud matching SDDM), unfolds to Frame 179 (open bloom), holds cleanly, then fades the fullscreen window opacity `1.0 -> 0.0` over `220ms`, revealing the live breathing `kinetic_bloom.webm` loop underneath with zero flash or pose jump!
- **Chained Logout / Lock / Preview Rewind (`run_transition_player(Reverse, action)`):**
  - If `loop_daemon` is running (`mode == Loop`), stop `loop_daemon` cleanly before starting the reverse player (passing `was_loop_active = true`), start fullscreen window immediately on `pack.last_frame` (open bloom), play `reverse.webm` @ 60 FPS folding back to Frame 0 (closed droplet), then execute `action` (`LogoutToSddm`, `Lock`, or if `action == None` preview and `was_loop_active`, restart `spawn_detached_loop_daemon(150)` so the user's live loop seamlessly returns after previewing!).
- **Adaptive 60 FPS Transition Player:**
  - `run_transition_player` checks `detect_gpu_decode_tier`:
    - `HardwareGpu`: probes source clip FPS via `ffprobe` (clamped `24..=60`, defaulting to `60` for `60fps` clips) at `1920x1080`.
    - `SoftwareAdaptive`: caps at `1280x720 @ 15 FPS` so QEMU VMs stay smooth.
- **Shader Asset in `Transition` Mode:**
  - Calling `apply_solar_wallpaper_mode(Transition, Some(shader_path))` transparently normalizes to `Loop` mode (shaders run continuously in GPU real-time).

### 4.5 Settings UI & Standalone Custom Shader Handling (`settings_gui.rs`)
- Replace horizontal `builtin_row` with a wrapping `gtk4::FlowBox` (`min_children_per_line: 2`, `max_children_per_line: 3`, `homogeneous: true`, `selection_mode: None`) displaying `160x90` rounded thumbnails, localized titles, active highlight, and crisp capability badges (`GPU Shader · 60 FPS` / `3D Video · 60 FPS` / `Video · 24 FPS`).
- Update `Choose video / shader...` file dialog filter to accept `*.mp4`, `*.webm`, `*.mkv`, `*.mov`, `*.m4v`, and `*.frag.qsb`.
- **`[Architect Call]` Standalone custom `.frag.qsb` without `.meta.json` or sibling `.poster.{jpg,png}`:**
  - Look for optional sibling `<stem>.poster.jpg` or `<stem>.poster.png`.
  - If absent, preserve the user's current static desktop wallpaper as fallback (zero black screen, zero runtime `grabToImage()` machinery) and set `btn_sync_sddm` insensitive with a localized tooltip (`"Bu shader yanında poster görseli yok / No poster image found alongside this shader"`).
- When any shader wallpaper (`supports_transition == false`) is selected, set `btn_trans`, `btn_prev_in`, and `btn_prev_out` insensitive with a localized tooltip explaining that GPU Shader wallpapers run in real-time Loop mode (keeping `Sync SDDM Frame 0` enabled whenever a poster exists).

---

## 5. Visual Design & Production Pipelines for the 3 Wallpapers

### 5.1 Reference Verification Protocol (`[Resolved from Builder Check]`)
- External user-supplied concept videos are never stored inside or hardcoded into distributable repo files (strictly preserving zero `/home/<user>` paths and small repo size).
- Authoring build/verification scripts accept an optional `--ref-dir <path>` CLI argument for side-by-side contact-sheet extraction during local authoring, while the detailed visual acceptance criteria below serve as the permanent repo specification.

### 5.2 `prism_squircle` (Qt6 GPU Shader — `solarui/assets/wallpapers/shaders/prism_squircle.frag`)
- **Geometry:** Aspect-normalized superellipse SDF (`sdSquircle(p, r, 4.4)`), 2–3 staggered concentric expanding rings sweeping smoothly from tiny glowing center seed (`r = 0.02`) past viewport edge (`r = 1.38`) in a seamless 10.0s periodic cycle with alternating sharp optical bevel focus and analytical defocus breathing waves.
- **Light Mode (`uDarkMode = 0.0` — reference-faithful):** Refined studio matte neutral gray canvas (`#898d93`) with subtle radial depth gradient, luminous golden-amber/orange dispersion along lit bevel crest and electric cobalt-blue/cyan counter-dispersion along the shadow edge, plus crisp white-gold specular edge glint.
- **Dark Mode (`uDarkMode = 1.0` — Obsidian Glass variant):** Deep studio obsidian-slate canvas (`#0b0e14` -> `#151b26`) with glowing molten amber-gold (`#ff9e2c`) and electric sapphire-cyan (`#2f7dff` / `#5ce1ff`) prismatic bevel dispersion and subtle volumetric ring bloom, smoothly blended by `mix(lightCol, darkCol, ubuf.uDarkMode)`.
- **Artifacts:** `prism_squircle.frag.qsb`, `prism_squircle.poster.jpg` (Light studio gray), `prism_squircle.poster_dark.jpg` (Dark obsidian glass), `prism_squircle.thumb.jpg`, `prism_squircle.meta.json`.

### 5.3 `silk_wave` (Qt6 GPU Shader — `solarui/assets/wallpapers/shaders/silk_wave.frag`)
- **Geometry:** Closed-form 3D perspective-projected parametric ribbon sheet evaluated analytically across `N = 28` harmonic filament strands per fragment, undulating gracefully over a seamless 16.0s cycle with fine longitudinal dotted/woven-mesh modulation, tangential caustic fold brightness, analytical lateral edge taper, and subtle Z-depth strand softening.
- **Dark Mode (`uDarkMode = 1.0` — reference-faithful):** Pure OLED obsidian black (`#000000`) canvas with luminous pure-white caustic crests (`#ffffff`) and ghostly silver-gray (`#7c8594`) translucent silk bellies.
- **Light Mode (`uDarkMode = 0.0` — Porcelain Ink variant):** Crisp porcelain-ivory studio white (`#f4f5f7`) canvas with refined deep obsidian-graphite (`#141820` -> `#5a6372`) absorptive ink-silk wave (smoothly interpolated via `ubuf.uDarkMode` so toggling Light <-> Dark morphs fluidly!).
- **Artifacts:** `silk_wave.frag.qsb`, `silk_wave.poster.jpg` (Dark OLED), `silk_wave.poster_light.jpg` (Light porcelain), `silk_wave.thumb.jpg`, `silk_wave.meta.json`.

### 5.4 `kinetic_bloom` (Blender 5.3.1 Cycles OptiX — `scripts/render_kinetic_bloom_blender.py`)
- **Deterministic Headless Blender 5.3.1 Python (`bpy`) Pipeline:**
  - Engine: `CYCLES`, `GPU` (`OPTIX` on Quadro RTX 4000 with OptiX denoiser; clean CPU fallback if invoked without NVIDIA GPU).
  - Color Management: `AgX` (`AgX - Medium High Contrast` / `Punchy`) on pure `#000000` obsidian void.
- **Procedural 3D Sculptural Geometry & CMF Material:**
  - 32 smooth curved lofted petals (`Subsurf` smooth normals) arranged in an asymmetric dual-wing helical fan (tall curving left crescent + sweeping right wing + layered inner petals) surrounding a luminous translucent pearl droplet core.
  - `Principled BSDF`: longitudinal teal-to-aqua-to-pearl gradient (`#1e8c99` -> `#6bd0d8` -> `#eaf7f9`), translucent frosted-silk `Subsurface` + `Transmission`, crisp `Coat` highlights, longitudinal micro-ribbed `Wave Texture -> Bump` weave, and `Layer Weight (Fresnel)` edge separation against obsidian black.
- **Two Boundary-Locked 1080p @ 60fps VP9 Clips (CRF 18):**
  1. `kinetic_bloom_transition.webm` (`180 frames = 3.0s @ 60fps`): Frame 0 = tightly furled bud around glowing droplet (SDDM Frame 0!) -> staggered `ease-out-quart` helical unfurl into canonical full-bloom pose at Frame 179.
  2. `kinetic_bloom.webm` (`480 frames = 8.0s @ 60fps`): exact periodic `sin(2πt)/cos(2πt)` loop starting and ending on the identical canonical full-bloom pose (0-jump handoff from Transition Frame 179!), with serene organic petal breathing and sweeping pearlescent softbox highlights.
- **Mandatory Contact-Sheet Gate:** Render 6 representative 1080p frames (Transition `0, 35, 90, 179` + Loop `120, 300`) first, visually inspect with `read_file` against the concept video, refine geometry/material/lighting until flagship quality is confirmed, and only then run the full 60fps OptiX renders.

---

## 6. Reusable Skill Design (`blaze-live-wallpaper-studio`)

- **Path:** `.agents/skills/blaze-live-wallpaper-studio/SKILL.md` (with concise supporting templates `references/shader-abi-v1.frag` and `references/blender-optix-checklist.md`).
- **Authoring Process:** Follow `writing-skills` TDD cycle (RED baseline subagent test without skill -> GREEN minimal skill targeting observed gaps/rationalizations -> REFACTOR verification with skill until compliant).

---

## 7. Builder Discretion (Left to Implementation Plan)
- Exact CSS class names and padding tokens for the `FlowBox` gallery in `settings_gui.rs`.
- Exact internal helper names and test fixture helpers in `solar_wallpaper.rs` and `appearance_sync.rs`.
- Exact OptiX sample count (`48–64` samples + OptiX denoiser) tuned during the contact-sheet visual gate.
- Exact RPM spec changelog bumps in `packaging/specs/solarui.spec` and `packaging/specs/solarui-config.spec`.

---

## 8. Verification Plan
1. **Shader Compilation & Reflection:** Compile both `.frag` shaders via `/usr/bin/qsb-qt6 --qt6` and verify `std140` uniform offsets via `qsb-qt6 -d`.
2. **Rust Unit & Integration Tests (`cargo test`):**
   - Metadata catalog discovery (`*.meta.json` + user dir + legacy `.webm` fallback), `.frag.qsb` detection, Light/Dark poster selection, `WallpaperRuntimeState` serialization, `sync_appearance_to_active_loop` atomic update without clobbering pause state, `PackPurpose::Loop` vs `PackPurpose::Transition` cache separation (`swp-v3:`), HyperOS chained `session-start` / `transition-out` state routing, standalone `.frag.qsb` without poster handling, and `GpuDecodeTier` adaptive FPS.
3. **Mandatory Visual Inspection Gate:**
   - Visually inspect rendered keyframes via `read_file` for `prism_squircle` (Light & Dark), `silk_wave` (Dark & Light), and `kinetic_bloom` (Transition bud/mid/open + Loop) before finalizing.
4. **Live Desktop & QEMU Verification:**
   - Verify live Quickshell `solarwallpaper-bg/shell.qml` rendering of both shaders (including live Light <-> Dark theme morphing and occlusion pause) and `kinetic_bloom` chained handoff.
   - Run mandatory **Legacy BIOS** and **UEFI OVMF** QEMU verification (`AGENTS.md` rule 1) confirming `llvmpipe` fallback with zero crashes or blank screens before any ISO release claim.
5. **Skill TDD Check:** Run fresh-context RED/GREEN subagent verification on `.agents/skills/blaze-live-wallpaper-studio/SKILL.md`.
