# SolarUI 5.13.x Design Spec: Multi-Monitor Circle to Search, Independent Display Settings with Black-Screen Safety, GTA-Style Shell Dimension Transition, and Instant Wallpaper Sync

**Date:** 2026-12-26
**Scope:** `/home` path-free distributable changes in `solarui/crates/solar-common`, `solarui/crates/solar-shell`, `blazeos_custom_apps/usr/share/solarui/`, `blazeos_custom_apps/etc/skel/` (if needed), and RPM packaging specs.
**Status:** Draft awaiting user approval (following `1A + 2A + 3A` selection + Files/Nautilus wallpaper live-sync fix).

---

## 1. Intent & Why

Users running multi-monitor setups, switching among SolarUI's five Wayland shells (`Noctalia`, `Caelestia`, `end4-pC`, `ii-p3drovfx`, `We10X`), or setting wallpapers from Files (Nautilus) currently hit four distinct UX failures:

1. **Circle to Search (`Blaze Magic Pointer`) breaks on multi-monitor setups:** `grim` captures the full virtual desktop across all outputs into one wide pixbuf, while `magic_pointer_gui.rs` opens a single fullscreen GTK4 window on only the focused output and scales the entire multi-monitor image into that single monitor, distorting aspect ratio, breaking crop coordinates, and leaving secondary monitors uncovered.
2. **Display Settings lack true per-monitor autonomy and black-screen recovery:** `build_display_tab()` exposes only resolution, Hz, and scale per monitor without rotation (`transform`), VRR, enable/disable, primary/focus-at-startup, visual multi-monitor arrangement, or hotplug refresh. Worse, applying an unsupported refresh rate or mode writes immediately to `niri.kdl` with no confirmation countdown or `Esc` revert, risking a persistent black screen, and switching to Caelestia can overwrite per-monitor scales via `apply_display_scale_if_needed`.
3. **Shell switching flashes a bare gray compositor surface:** `switcher.rs` kills the outgoing shell (which owns the wallpaper layer) before launching the incoming Quickshell/Noctalia instance, leaving 1-3 seconds of flat gray surface that undermines the desktop feel.
4. **Setting a wallpaper from Files ("Arka plan olarak ayarla") often fails to update the active shell until a shell switch:** `end4-pC` keeps an in-memory `Wallpapers.confirmedPath` that shadows `config.json` and `wallpaper.rs` replaces `config.json` via `rename()` without calling `end4-pC`'s `wallpapers apply` IPC; `ii-p3drovfx` IPC targets `/usr/share/quickshell/ii-p3drovfx` instead of the active `~/.cache/solarui/ii-p3drovfx-local/quickshell/ii` instance; and setting a static wallpaper does not exit an active `SolarWallpaper` video loop.

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- **G1 (Multi-Monitor Circle to Search — 1A):** Every active output receives its own native-resolution `grim -o <output>` frozen capture and fullscreen overlay window. Users can circle regions on any monitor, compare regions across monitors (up to 4 total), see the prompt pill anchor on the monitor where they last drew, and press `Esc` once to close all monitor overlays cleanly.
- **G2 (Dynamic Per-Monitor Display Settings + 15s / Esc Guard — 2A):**
  - 1 connected monitor: clean single-monitor panel.
  - 2+ connected monitors: interactive visual monitor arrangement canvas (showing logical size, landscape/portrait orientation, and `(x, y)` coordinates, clickable to select which monitor's controls are shown, with directional alignment & X/Y placement) plus fully independent per-monitor controls: Resolution, Refresh Rate (Hz), Scale, Rotation (`0/90/180/270` + flipped), VRR (`Off`, `On`, `On-Demand (Games)` when supported), Primary (`focus-at-startup`), and On/Off toggle (blocking turning off the last active monitor).
  - Global scale removed everywhere (`[Architect Call]`): scaling is exclusively per-monitor and no longer mutates global `gsettings org.gnome.desktop.interface text-scaling-factor`, preventing double-scaled GTK text on mixed-DPI multi-monitor setups.
  - Safe temporary apply: clicking "Apply" captures a full pre-change live snapshot of the affected output(s), applies **temporarily** via `niri msg output ...` without touching `niri.kdl` or `SolarConfig`, and opens a keyboard-focused confirmation overlay/dialog (`Keep changes` / `Revert changes (15s - Esc)`). Pressing `Esc`, clicking `Revert`, or letting the 15s timer expire restores the exact previous Niri state automatically. Only clicking `Keep changes` persists to `niri.kdl`, `~/.config/niri/config.kdl`, We10X pre-snapshot, and `SolarConfig`.
  - Switching shells (including to Caelestia) never clobbers user-configured per-monitor scales.
- **G3 (GTA V-Style "Boyut değiştiriliyor..." Shell Transition — 3A):**
  - During explicit user-initiated shell switches (`switch_engine`), before stopping the outgoing shell, SolarUI captures each active output via `grim -o <output>` and launches a dedicated multi-monitor Quickshell `WlrLayer.Overlay` (`/usr/share/solarui/shell-transition/shell.qml`) that survives provider `stop()` calls.
  - **Exit choreography (3 rhythmic beats):** Live desktop capture scales backward over a GPU-blurred (`QtQuick.Effects` `MultiEffect`) wallpaper backdrop in 3 GTA-style stepped beats (`1.00 -> 0.86 -> 0.72 -> 0.56`) with crisp camera flash/vignette micro-pulses.
  - **Hold state:** Centered *"Boyut değiştiriliyor..."* (EN: *"Switching dimensions..."*) with target shell subtitle breathes gently while `switcher.rs` stops the old shell, syncs profiles, and starts + health-checks the target shell invisibly behind the overlay.
  - **Enter choreography (3 rhythmic beats):** Once the target shell passes `health_check()` (plus brief first-frame settle), the text blurs and dissolves out, and the blurred portal/backdrop expands toward the camera in 3 rhythmic beats, smoothly unblurring to reveal the live new shell underneath.
  - **Crash-proof lifecycle (`[Architect Call]`):** Rather than a short 12s wall-clock ceiling that could cut off a cold `ii-p3drovfx` cache build (`30s` provider timeout), rollback, or QEMU `llvmpipe` run, `shell-transition.json` carries `owner_pid` (the switcher process PID) and QML checks `/proc/<owner_pid>` every `1500ms` (exiting cleanly within ~1.5s if the switcher dies unexpectedly), paired with a `45000ms` hard ceiling safety timer so the overlay can never strand the desktop.
- **G4 (Instant Files/Nautilus Wallpaper Sync):** Choosing "Arka plan olarak ayarla" / "Set as Wallpaper" from Files immediately updates all 5 shells (`Noctalia`, `We10X`, `Caelestia`, `end4-pC`, `ii-p3drovfx`) live without requiring a shell switch, automatically exits `SolarWallpaper` video loop back to `Static` mode when a user selects a static image, and keeps the `gsettings monitor` listener resilient with auto-restart.

### Non-Goals
- Per-monitor independent wallpapers or per-monitor taskbar positioning (explicitly excluded by user; wallpaper stays unified across outputs, display hardware/layout settings are per-monitor).
- Replacing Niri's native compositor animations for normal window/workspace switching.
- Running the GTA-style transition on initial login (`autostart`), crash recovery (`reconcile`), or headless test fixtures (`profile_sync_enabled == false`).

### Anti-Goals (Failure Conditions Even If Code Compiles)
- Leaving a user trapped on a black screen after selecting an unsupported Hz/mode (changes written to `niri.kdl` before explicit user confirmation is a hard failure).
- Leaving a `WlrLayer.Overlay` transition surface stuck over the desktop if a shell fails to start or rolls back.
- Breaking single-monitor Circle to Search or causing `magic_pointer_gui` to lock up or double-launch.
- Breaking existing provider PID isolation (a shell provider's `stop()` must never kill `shell-transition` or `solarwallpaper-bg`).
- Embedding hardcoded `/home/<user>` paths or emojis anywhere in source/QML/spec files.

---

## 3. Technical Constraints & Architectural Decisions

1. **Wayland / Niri Capture Constraint (Transition Enter Phase):** While a `WlrLayer.Overlay` surface covers an output, `grim` captures the overlay itself rather than windows underneath. Therefore, Phase 1 (zoom-out) animates the real `grim -o <output>` pre-switch desktop capture shrinking backward in 3 beats, while Phase 3 (zoom-in) animates the blurred wallpaper + portal frame expanding in 3 beats and unblurring/fading directly into the live newly mounted shell underneath.
2. **Wayland Layer-Shell & Provider Isolation:** All 5 providers (`noctalia`, `caelestia`, `end4_pc`, `ii_p3drovfx`, `we10x`) filter target PIDs strictly by `/proc/<pid>/cmdline`. Launching the transition overlay as `quickshell --path /usr/share/solarui/shell-transition` ensures zero provider `stop()` calls match it.
3. **Qt6 GPU Blur Availability:** Fedora 45 ships `qt6-qtdeclarative 6.12.1` with `QtQuick.Effects` (`MultiEffect` / `BlurItem.qml`) and `quickshell 0.2.1`. The transition QML uses `QtQuick.Effects` `MultiEffect` with graceful fallback if `MultiEffect` fails to initialize in software rendering (QEMU `llvmpipe`).
4. **Niri Output IPC & KDL Persistence:** Live `niri msg --json outputs` provides `name`, `make`, `model`, `modes`, `current_mode`, `is_custom_mode`, `vrr_supported`, `vrr_enabled`, and `logical` (`Option<{x, y, width, height, scale, transform}>`, where `null` indicates output is `off`). Temporary runtime commands use `niri msg output <NAME> {on|off|mode|custom-mode|scale|transform|position set X Y|vrr on|off|on-demand}`. Note that `focus-at-startup` is a KDL-only block directive (no live `niri msg` action), so primary output selection updates KDL + `SolarConfig` cleanly and can focus the output immediately via `niri msg action focus-monitor <NAME>`.
5. **No Hardcoded User Paths & Clean Packaging:** All new runtime files live under `$XDG_RUNTIME_DIR/solar/` (`0700` dir); QML lives under `/usr/share/solarui/shell-transition/shell.qml` (installed by `solarui.spec` and `blazeos_custom_apps`).

---

## 4. Approaches Considered & Selected

| Workstream | Selected Approach | Rejected Alternative & Why |
| :--- | :--- | :--- |
| **1. Circle to Search Multi-Monitor** | **1A — Per-output parallel `grim -o` + multi-window `fullscreen_on_monitor` overlay with shared selection state.** Each active output shows its own pixel-accurate capture; regions from any monitor share the 4-slot compare tray; prompt pill anchors on the monitor where the user last circled; `Esc` closes all windows together. | *1B (Focused monitor only):* Prevents circling content on a secondary monitor without first refocusing and re-triggering. |
| **2. Per-Monitor Display Settings** | **2A — Dynamic 1-vs-N layout + visual arrangement canvas + 15s / `Esc` temporary-apply confirmation guard.** 1 monitor shows a clean single card (hiding global scale); 2+ monitors show an interactive layout preview + independent per-monitor editor (Resolution, Hz, Scale, Rotation, VRR, Primary, On/Off, Position). Changes apply live temporarily first and auto-revert on `Esc` or 15s timeout unless confirmed. | *2B (Stacked cards without visual map):* Hard to align mixed landscape/portrait monitors accurately by raw X/Y numbers alone. |
| **3. Shell Transition** | **3A — Dedicated Quickshell `WlrLayer.Overlay` with 3-beat GTA-style zoom-out, GPU-blurred wallpaper, "Boyut değiştiriliyor..." hold, and 3-beat portal zoom-in.** Controlled via atomic JSON state file in `$XDG_RUNTIME_DIR/solar/shell-transition.json` watched by `FileView`. | *3B (Flat blur + text fade only):* Removes gray flash but misses the signature stepped rhythmic camera feel requested by the user. |
| **4. Files Wallpaper Live Sync** | **Direct live IPC dispatch + inode-safe JSON sync + SolarWallpaper auto-exit.** Dispatch live `wallpapers apply` IPC for `end4-pC` and `ii-p3drovfx` (using `IiP3drovfxProvider`'s resolved cache dir), keep Noctalia/Caelestia/We10X live updates, stop active `SolarWallpaper` video loop when a static image is chosen, and supervise `gsettings monitor` with restart backoff + faster dconf check. | *Config-file-only writes:* Breaks `FileView` inode watch via `rename()` and gets shadowed by `end4-pC`'s in-memory `Wallpapers.confirmedPath`. |

---

## 5. Detailed Component Design

### 5.1 Multi-Monitor Circle to Search (`magic_pointer_gui.rs`)
- **Output Enumeration & Capture:**
  - Query active outputs via `niri msg --json outputs` (filtering `logical.is_some()`). Map each GTK4 `gdk::Monitor` from `gdk::Display::default().monitors()` to its Niri output using `monitor.connector()`. Fallback gracefully to a single window + plain `grim` if Niri IPC or connector names are unavailable (e.g., non-Niri test env).
  - Capture all active outputs **in parallel** on scoped worker threads using `/usr/bin/grim -o <connector> <rt_dir>/magic-screen-<pid>-<idx>.png` (deleting temp PNGs immediately after loading into `gdk_pixbuf::Pixbuf`).
- **Shared State & Per-Monitor Windows:**
  - Extract shared multi-monitor state (`Rc<RefCell<SharedOverlayState>>`) holding `regions: Vec<CapturedRegion>` (max 4, tagged with `output_name`), `next_region_id`, `active_pill_output: Option<String>`, and `windows: Vec<ApplicationWindow>`.
  - Each monitor creates its own `ApplicationWindow` (`tr.com.blazeos.MagicPointer`), calls `win.fullscreen_on_monitor(&monitor)`, renders ONLY its own monitor's `Pixbuf` (1:1 aspect ratio, zero squishing even with mixed 2K/1080p/vertical 90-degree outputs), and tracks its own cursor/lasso coordinates.
  - Because `niri.kdl` currently has `match app-id="^tr\\.com\\.blazeos\\.MagicPointer$" open-fullscreen true`, verify and preserve clean targeting: `win.fullscreen_on_monitor(&monitor)` requests the exact `wl_output` before `present()`. If Niri maps a window onto the wrong output when `open-fullscreen true` races with `fullscreen_on_monitor`, remove the redundant `open-fullscreen true` override from `niri.kdl` or keep `win.fullscreen_on_monitor(&monitor)` as the authoritative Wayland request (verified in unit/live check during implementation).
  - When a drag ends on monitor `M`, the cropped `CapturedRegion` (using monitor `M`'s own pixbuf and `canvas_w`/`canvas_h`) is appended to `SharedOverlayState.regions`, the prompt pill is shown and anchored on monitor `M` (hiding any pill currently visible on other monitors), and all other monitor canvases redraw to keep numbering/state synchronized.
  - Pressing `Esc` or clicking Close on any monitor closes **all** monitor windows cleanly and removes the single-instance lock file.

### 5.2 Dynamic Per-Monitor Display Settings & 15s / Esc Black-Screen Guard (`solar-common/src/config.rs`, `solar-shell/src/settings_gui.rs`, `switcher.rs`)
- **Config Model (`MonitorOutputConfig` in `solar-common/src/config.rs`):**
  - Backward-compatible serde defaults extending `MonitorOutputConfig`:
    - `name: String`
    - `scale: f64`
    - `mode: Option<String>`
    - `custom_mode: bool`
    - `transform: String` (default `"normal"`, valid: `"normal"`, `"90"`, `"180"`, `"270"`, `"flipped"`, `"flipped-90"`, `"flipped-180"`, `"flipped-270"`)
    - `vrr: String` (default `"off"`, valid: `"off"`, `"on"`, `"on-demand"`)
    - `position_x: Option<i32>`, `position_y: Option<i32>`
    - `enabled: bool` (default `true`)
    - `primary: bool` (default `false`)
- **Dynamic UI (`build_display_tab()` in `settings_gui.rs`):**
  - Wrap tab body in a refreshable container with a **"Ekranları yenile" / "Refresh displays"** button so plugging/unplugging a monitor updates the UI without reopening Settings.
  - Query live Niri outputs into `OutputDetails` (extended with `enabled`, `logical_x`, `logical_y`, `logical_w`, `logical_h`, `transform`, `vrr_supported`, `vrr_enabled`, `is_custom_mode`, `is_primary`).
  - **Single monitor (`outputs.len() == 1`):** Render ONLY that monitor's clean settings card (Resolution, Hz, Scale, Rotation, VRR if supported, Custom Mode). Hide the multi-monitor layout canvas and hide the On/Off switch (cannot disable the sole display).
  - **Multi-monitor (`outputs.len() >= 2`):**
    1. **Visual Arrangement Card:** Cairo `DrawingArea` drawing scaled proportional rectangles for each monitor at `(logical_x, logical_y)` with rotated width/height, connector label (`DP-1`, `HDMI-A-1`), active resolution/Hz badge, primary star badge, and disabled dimming. Clicking a monitor selects it; quick placement buttons (**Soluna / Sağına / Üstüne / Altına hizala**) plus exact `X` / `Y` spin inputs position monitors without overlap.
    2. **Monitor Selector Strip + Independent Editor Card:** One toggle chip/tab per monitor (`DP-1`, `HDMI-A-1`, ...) synced with the layout canvas, displaying the selected monitor's independent controls:
       - Active toggle (`Açık / Kapalı`) — disabled with tooltip when only 1 output is currently enabled.
       - Primary display (`Birincil ekran / focus-at-startup`).
       - Resolution dropdown (EDID hardware modes + common custom options).
       - Refresh rate (Hz) dropdown dynamically filtered for selected resolution.
       - Independent DPI Scale dropdown (`0.75x` .. `2.00x`).
       - Rotation / Transform dropdown (`0° Normal`, `90° Dikey`, `180° Ters`, `270° Dikey`).
       - Variable Refresh Rate (`VRR`) dropdown (`Kapalı`, `Açık`, `İsteğe bağlı (Oyunlar)`) — sensitive only when `vrr_supported` is true (with clear hint when monitor does not advertise VRR). `[Architect Call]` Because Niri's `variable-refresh-rate on-demand=true` activates only when a visible window matches a `window-rule { variable-refresh-rate true }` (Niri has no generic `is-fullscreen` matcher), stock `blazeos_custom_apps/usr/share/solarui/niri.kdl` adds `variable-refresh-rate true` to the existing `solar-gamezone` and Steam/gamescope/Proton/Lutris game rules, and persisting `vrr = "on-demand"` also ensures that game VRR rule exists in existing users' `~/.config/solarui/niri.kdl` without requiring a Niri compositor binary patch.
       - Custom `W × H @ Hz` entry.
  - **Removal of Legacy Global Scale Section (`[Architect Call]`):** Remove Section 2 (`Genel ölçek`) completely for both 1-monitor and 2+-monitor setups so changing one monitor's scale never flattens other monitors and global `gsettings org.gnome.desktop.interface text-scaling-factor` is not overwritten across mixed-DPI outputs.
- **Safe Temporary Apply + 15-Second / `Esc` Revert Guard:**
  - Before applying any live change (mode/Hz/scale/transform/position/VRR/enable-disable) to output `O`:
    1. Record `OutputLiveSnapshot` of `O` from `niri msg --json outputs` (exact mode string, `is_custom_mode`, `scale`, `transform`, `vrr_enabled`, `logical_x`, `logical_y`, `enabled`).
    2. Execute ONLY live temporary `niri msg output <O> ...` commands — **do NOT write `niri.kdl` or `SolarConfig` yet**.
    3. Immediately open a modal, keyboard-focused confirmation dialog (`Ekran değişikliklerini koru?` / `Keep display changes?`) showing a live 1-second countdown (`15 sn içinde otomatik geri alınacak · İptal için Esc`):
       - **Default focused button:** *"Değişiklikleri geri al (Esc)"* so even pressing `Enter` or `Esc` blind on a black screen safely reverts!
       - **Confirm button:** *"Değişiklikleri koru"* (requires deliberate click/Tab selection) cancels the timer and persists the full `output "<O>" { ... }` block atomically to `~/.config/solarui/niri.kdl`, `~/.config/niri/config.kdl` (if separate), We10X pre-snapshot, and `SolarConfig`.
       - **Revert path (`Esc`, Revert button, dialog close, or 15s timeout):** Restores `OutputLiveSnapshot` via `niri msg output <O> ...` in safe order (`on` first if it was turned off, then `mode`/`custom-mode`, `scale`, `transform`, `position`, `vrr`), then refreshes the Display tab UI to match live state.
- **KDL Output Block Rewriter (`rewrite_niri_kdl_output_block`):**
  - Replace separate scale-only / mode-only KDL rewriters with a unified, comment-safe `output "<NAME>" { ... }` rewriter that preserves unrelated custom directives (`hot-corners`, `backdrop-color`, etc.) while updating `mode`, `scale`, `transform`, `position x=.. y=..`, `variable-refresh-rate`, `focus-at-startup`, and `off` cleanly.
- **Caelestia Scale Overwrite Fix (`switcher.rs`):**
  - When `cfg.display.outputs` already contains user-configured per-output entries (or when multiple outputs exist with distinct scales), `switcher.rs` switching to Caelestia must NOT call `apply_display_scale_if_needed(auto_scale)` to flatten all monitors to one uniform scale.

### 5.3 GTA V-Style "Boyut değiştiriliyor..." Shell Transition (`shell_transition.rs`, `switcher.rs`, `shell-transition/shell.qml`)
- **Trigger Policy:** Runs ONLY during explicit user-initiated `SolarShellSwitcher::switch_engine(target)` when `profile_sync_enabled == true`, a Wayland display is active, and `target != previous`. Never runs during `reconcile()`, `autostart`, OOBE boot, or unit tests.
- **State Machine & IPC (`$XDG_RUNTIME_DIR/solar/shell-transition.json`):**
  - Before `stop()` in `switcher.rs`:
    1. Resolve current effective wallpaper path via `wallpaper::current_effective_wallpaper()`.
    2. Capture all active outputs in parallel via `grim -o <connector> $XDG_RUNTIME_DIR/solar/transition-capture-<connector>.png`.
    3. Write initial `shell-transition.json` (`phase: "zoom_out"`, `owner_pid: std::process::id()`, `target_label`, `title_tr: "Boyut değiştiriliyor..."`, `title_en: "Switching dimensions..."`, `wallpaper_path`, `captures: { "<connector>": "<png_path>" }`, `sound_enabled: cfg.shell.transition_sound`, `nonce`).
    4. Spawn detached `quickshell --path /usr/share/solarui/shell-transition` (using `resolve_quickshell_binary_checked()`), waiting briefly (~180ms max or readiness marker file `transition-ready`) so the overlay covers all screens **before** the outgoing shell receives `SIGTERM` (completely eliminating the flat gray flash!).
  - During `transition_with_rollback()`:
    - The old shell stops, profile/wallpaper/We10X rules sync, and the new shell starts and passes `health_check()`.
    - On success (or after rollback finishes so the overlay NEVER hangs on failure!): wait ~250ms for the new shell's first Wayland frame to commit, then atomically update `shell-transition.json` with `phase: "zoom_in"` (or `phase: "abort"` on error).
    - The Rust switcher waits up to ~1.2s for the QML process to finish the 3-beat zoom-in and exit cleanly (cleaning up capture PNGs and state JSON on drop via a RAII `TransitionGuard` so early `?` returns can never strand the overlay!).
- **QML Visual Choreography (`/usr/share/solarui/shell-transition/shell.qml`):**
  - `Variants { model: Quickshell.screens }` -> `PanelWindow` per screen on `WlrLayer.Overlay`, `WlrLayershell.namespace: "solar-shell-transition"`, `exclusionMode: ExclusionMode.Ignore`, full anchors, `color: "transparent"`.
  - **Layer 1 (Backdrop):** Current wallpaper `Image` rendered through `MultiEffect` (`blurEnabled: true`, `blurMax: 64`, animated `blur: 0.0 -> 0.88` during zoom-out, then `0.88 -> 0.0` during zoom-in, subtle scale `1.06 -> 1.0`).
  - **Layer 2 (Frozen Live Desktop Plane):** Per-screen `grim -o <modelData.name>` screenshot inside a clipped container with subtle rounded border + soft drop shadow.
    - **Phase 1 (`zoom_out`, ~660ms total — 3 rhythmic GTA V beats):**
      - Beat 1 (`0..180ms`, `OutCubic`): `scale 1.00 -> 0.86`, crisp subtle flash pulse (`opacity 0.14 -> 0.0`) + vignette deepen.
      - Micro-pause (`40ms`).
      - Beat 2 (`220..400ms`, `OutCubic`): `scale 0.86 -> 0.72`, beat pulse.
      - Micro-pause (`40ms`).
      - Beat 3 (`440..660ms`, `OutCubic`): `scale 0.72 -> 0.56`, `opacity 1.0 -> 0.0` as blurred wallpaper reaches full depth.
  - **Layer 3 (Dimension Label — Phase 2 `hold`):**
    - Crisp centered typography: **"Boyut değiştiriliyor..."** (or localized English) + subtle target shell pill (`Noctalia` / `Caelestia` / `end4-pC` / `ii-p3drovfx` / `We10X`) with gentle breathing opacity/blur halo while waiting for `phase === "zoom_in"`.
  - **Layer 4 (Zoom-In Reveal — Phase 3 `zoom_in`, ~680ms total — 3 rhythmic beats):**
    - First `160ms`: label blurs out (`MultiEffect` blur `0 -> 1.0`, `opacity 1 -> 0`, `scale 1.0 -> 1.06`).
    - Then 3 rhythmic camera punch-in beats on the blurred wallpaper/portal overlay (`scale 1.00 -> 1.08 -> 1.18 -> 1.32`, `blur 0.88 -> 0.45 -> 0.15 -> 0.0`, `opacity 1.0 -> 0.78 -> 0.42 -> 0.0`) with subtle beat vignette pulses, cleanly exposing the live newly started shell underneath before `Qt.quit()`.
  - **Crash-Proof Lifecycle & Watchdog (`[Architect Call]`):** QML polls `/proc/<owner_pid>` every `1500ms` via lightweight `Process` (`test -d /proc/<pid>`) and exits cleanly if the switcher process disappears unexpectedly, backed by a `45000ms` hard ceiling `Timer` so cold `ii-p3drovfx` cache builds (`30s` provider timeout), rollbacks, and QEMU `llvmpipe` runs never get cut off early while crashed switches still clean up within ~1.5s.
  - **Optional Beat Audio (My Call — Default Off):** Add `shell.transition_sound: bool` (default `false` in `SolarConfig`, configurable under SolarUI Shell settings) so the transition is cleanly silent by default, with an opt-in low-pass synthesized pulse via `pw-play` if desired.

### 5.4 Instant Files/Nautilus Wallpaper Sync (`wallpaper.rs`, `providers/ii_p3drovfx.rs`, `providers/end4_pc.rs`)
1. **Live IPC for `end4-pC`:** In `apply_wallpaper_everywhere_inner()`, when `end4-pC` is active (check both `cfg.shell.engine == End4Pc` and running process detection), call `quickshell --path <end4_dir> ipc call wallpapers apply <clean_path>` (with clean Qt env vars and `SOLARUI_THEME_LOCK`) so `Wallpapers.confirmedPath` updates **immediately** in memory AND `Background.qml` switches live on screen. Fall back to `switchwall.sh --image <clean_path>` if IPC fails.
2. **Correct Active Cache Path for `ii-p3drovfx`:** Expose a helper on `IiP3drovfxProvider` (e.g., `resolve_active_launch_dir()`) returning the actual running cache path (`~/.cache/solarui/ii-p3drovfx-local/quickshell/ii` if active, else system dir) and use it in `wallpaper.rs` when invoking `ipc call wallpapers apply <clean_path>`.
3. **Inode-Safe JSON Updates:** When updating existing `~/.config/illogical-impulse/config.json` or `~/.config/ii-p3drovfx/config.json`, write updates safely without breaking Qt `FileView` watchers when possible (or trigger live IPC right after atomic update so `FileView` never drifts).
4. **Exit Video Loop Automatically on Static Image Selection:** When `apply_wallpaper_everywhere_inner()` is called with a static image from an external source (Nautilus/Files, Settings static picker, CLI) while `cfg.solar_wallpaper.mode != Static` (excluding internal calls from `solar_wallpaper.rs` setting first/last frames!), stop `solarwallpaper-bg` (`crate::solar_wallpaper::stop_loop_daemon()`) and persist `cfg.solar_wallpaper.mode = Static` so the video layer no longer hides the user's newly picked wallpaper.
5. **Resilient Watcher (`spawn_gsettings_wallpaper_watcher`):**
   - Wrap the `stdbuf -oL gsettings monitor org.gnome.desktop.background` thread in a supervised restart loop (2s backoff on unexpected exit) so it never dies silently over a long session.
   - Deduplicate `picture-uri` + `picture-uri-dark` burst writes cleanly via an in-process mutex + short debounce rather than only skipping via `last-wallpaper.txt` before an apply finishes (and if the user picks the *same* wallpaper file again after switching back from video mode or an in-shell change, re-apply it when `last_seen` or shell state differs).
   - Reduce `dconf/user` mtime fallback poll interval from `5000ms` to `1500ms` (a single `stat(2)` syscall — negligible CPU, much snappier fallback).

### 5.5 Blaze Power Manager — Dell Power Manager & Optimizer Inspired (`power_manager.rs`, `power_manager_gui.rs`, `blazeos-power-ctl`, Polkit policy/rule)
- **Visual Design (Matched to User Reference Screenshots):**
  - Adaptive frosted blue-glass hero & card layout following SolarUI Light/Dark theme tokens and the clean Dell Optimizer Power & Battery / Dell Power Manager architecture:
    - **Top Hero Card:** Vertical animated Cairo battery graphic (fill level, charging bolt/glow, health color coding) + bold live `%` and status (`Şarj Oluyor` / `Deşarj Oluyor` / `Dolu` / `AC Gücü`) + horizontal metric strip:
      - **Pil Sağlığı (Battery Health):** Rated `Mükemmel (≥80%)` / `İyi (60–79%)` / `Orta (40–59%)` / `Zayıf (<40%)` with 4-dot health meter + exact capacity percentage (`full / design`, supporting both `energy_full*` µWh and `charge_full*` µAh batteries like Dell `BAT0`!).
      - **Şarj / Deşarj Hızı:** Live watts (`W`) and `%/Saat` computed from `power_now` (or `current_now * voltage_now`).
      - **Kalan Süre:** Estimated time to full or empty (`X sa Y dk`).
      - **Expandable Pil Detayları (`Expander`):** Manufacturer, Model, Serial Number, Chemistry (`Li-poly`/`Li-ion`), Cycle Count, Design vs Current Full Capacity (`Wh`), Voltage (`V`), plus live Fan 1 / Fan 2 RPM and chassis/CPU temperature (`hwmon`).
    - **Termal Yönetim (Thermal Management) Collapsible Card:**
      - 4 side-by-side selectable icon tiles matching the Dell Optimizer screenshots:
        1. **Optimize (`balanced`)** — Balanced fan curve and processor thermals.
        2. **Serin / Cool (`cool`)** — Native ACPI/Dell `cool` firmware profile when exposed in `/sys/firmware/acpi/platform_profile_choices`; on hardware without firmware `cool`, falls back cleanly to `low-power`/`quiet` + CPU EPP `power` + disabling turbo boost (`intel_pstate/no_turbo=1` or `cpufreq/boost=0`) to genuinely reduce chassis surface temperature.
        3. **Sessiz / Quiet (`quiet` / `low-power`)** — Minimizes fan acoustic noise with conservative thermal ceiling.
        4. **Ultra Performans (`performance`)** — Maximum fan and processor power envelope.
      - Live status footer showing active hardware profile, active fan RPMs (`dell_smm` / `hwmon`), CPU temp, and the checkbox **"Termal modu işletim sistemi güç profiliyle (UPower / Tuned) eşitle"**.
    - **Şarj Yönetimi (Battery Charge Mode) Collapsible Card:**
      - All 5 authentic Dell Power Manager charge modes mapped to Linux `/sys/class/power_supply/BAT*/charge_types` + `charge_control_{start,end}_threshold`:
        1. **Uyarlanabilir (`Adaptive`)**
        2. **Öncelikli AC Kullanımı (`Trickle` / `Long_Life`, or `55%–80%` threshold fallback on non-Dell ThinkPad/ASUS/Framework laptops)**
        3. **Standart (`Standard` / `0–100%`)**
        4. **Hızlı Şarj / ExpressCharge (`Fast`)**
        5. **Özel (`Custom`)** — Interactive **Başlat (`50%–95%`)** and **Durdur (`55%–100%`)** sliders (enforcing `start <= end - 5`) with explicit Apply button.
      - Unavailable hardware modes are clearly indicated (disabled with hardware reason tooltip, never silent stubs!).
    - **Pil Uzatıcı (Battery Extender) Collapsible Card:**
      - Real one-click power-saving actions with reversible state: CPU turbo cap (`no_turbo=1` / `boost=0`), display brightness trim (via `brightnessctl` or `/sys/class/backlight`), and OS `power-saver` profile, plus **"Önceki ayarlara dön"** restore button.
    - **Gelişmiş Şarj & Yoğun Saatler (Advanced Charge & Peak Shift) Collapsible Card:**
      - Reads and toggles Dell `dell-wmi-sysman` (`AdvBatteryChargeCfg`, `PeakShiftCfg`, `PeakShiftBatteryThreshold`) when supported and unlocked, or clearly shows read-only BIOS/non-Dell status with configurable BlazeOS battery-threshold alert settings (`SolarConfig.power`).
- **Privileged Helper & Security:**
  - Single-purpose Python/Rust-clean executable `/usr/libexec/blazeos-power-ctl` (mode `0755`, `root:root`) invoked via `pkexec` with Polkit action `tr.com.blazeos.PowerControl.apply` and rule `50-blazeos-power-control.rules` (local active `wheel`/`liveuser` sessions, zero arbitrary paths, strict allow-lists for `platform_profile`, `charge_type`, `charge_thresholds <bat> <start> <end>`, `turbo <0|1>`, `epp <value>`, `dell_attr <AdvBatteryChargeCfg|PeakShiftCfg|PeakShiftBatteryThreshold> <val>`).
- **Entrypoints:**
  - Standalone app window: `solar-shell power` + `/usr/share/applications/blaze-power-manager.desktop` (`Blaze Power Manager` / `Blaze Güç Yöneticisi`).
  - Embedded SolarUI Settings tab: `Güç ve Pil` (`Power & Battery`) in `settings_gui.rs`, reusing the exact shared widget builder (`power_manager_gui::build_power_manager_view`) with zero duplication.

---

## 6. Builder Discretion (Left to Implementation Plan)
- Exact CSS class names and padding tokens for the new Display visual arrangement canvas and confirmation dialog in `settings_gui.rs` (must follow existing SolarUI Living Flow / Glass tokens).
- Exact easing curves and subtle accent tinting of the 3-beat flash/vignette pulses in `shell-transition/shell.qml`, plus software-renderer fallback detection when `MultiEffect` is unavailable.
- Exact RPM `%files` packaging entries (`packaging/rpm/solarui.spec`) and unit test fixtures for KDL output rewriting, `OutputLiveSnapshot` revert ordering, multi-monitor `SelectionRect` isolation, and `wallpaper.rs` live dispatch.

---

## 7. Verification Plan
- **Unit & Integration Tests (`cargo test`):**
  - `magic_pointer_gui`: multi-monitor mapping, per-output crop coordinate isolation across mixed landscape/portrait & fractional scales, shared 4-region tray + cross-monitor removal.
  - `settings_gui`: unified KDL output block rewriter (mode, custom-mode, scale, transform, position, vrr, focus-at-startup, off, comment/brace preservation), last-monitor-off guard, `OutputLiveSnapshot` revert command sequence, Caelestia switch preserving per-monitor scales.
  - `switcher` + `shell_transition`: transition state JSON lifecycle, RAII cleanup on switch error/rollback, non-invocation during `reconcile()`/unit tests, provider `stop()` never matching `solar-shell-transition` cmdline.
  - `wallpaper`: `end4-pC` IPC target resolution, `ii-p3drovfx` active cache-dir IPC resolution, video-loop auto-exit on static external selection (while preserving `solar_wallpaper.rs` internal frame sync), `gsettings` burst dedup.
- **Live Verification:**
  - Build and test locally + full Legacy BIOS and UEFI OVMF QEMU verification (including visual screenshot verification of Display Settings, Circle to Search, Shell Transition, and Files wallpaper apply before any ISO release).
