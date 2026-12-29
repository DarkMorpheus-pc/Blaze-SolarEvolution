# BlazeOS SolarUI Adaptations for ii-p3drovfx

1. Added Niri compositor IPC abstractions (`services/WM.qml`, `services/NiriBackend.qml`, `services/NiriXkb.qml`) ported from `end4-pC` and extended with normalized window/workspace/monitor/active-window state.
2. Made `services/HyprlandData.qml`, `services/HyprlandXkb.qml`, `modules/ii/bar/widgets/workspaces/WorkspaceBarModel.qml`, `modules/ii/bar/widgets/activeWindow/{ActiveWindow,ExpressiveActiveWindow}.qml`, and `services/Hyprsunset.qml` dual-compositor aware so they run natively under Niri without invoking `hyprctl`.
3. Isolated configuration directory to `$XDG_CONFIG_HOME/ii-p3drovfx` (`modules/common/Directories.qml`) so `end4-pC` (`illogical-impulse`) and `ii-p3drovfx` never overwrite each other's settings.
4. Added `IpcHandler { target: "solarui"; function ping() }` in `shell.qml`, disabled `hyprlock` override on Niri, and guarded Hyprland-only startup probes (`ConflictKiller`, `FullGameMode`).
5. Wired `BackgroundRoot.qml` `solarLoopActive` watcher (`$XDG_RUNTIME_DIR/solar/swp_current.txt`) for seamless SolarWallpaper Continuous Loop compositing.
6. Wired `Session.qml`, `Lock.qml`, `LockSurface.qml`, and `LockScreen.qml` to Niri + unified `solar-lock` with `isLocked()` IPC.
7. Replaced `QtPositioning` `PositionSource` in `services/Weather.qml` with a clean stub for Fedora 45 `quickshell-fedora` compatibility.
8. Added `SOLARUI_THEME_LOCK` guard in `scripts/colors/apply_icon_theme.sh` so external shell theme scripts do not clobber SolarUI Settings.
9. Fixed duplicate `id: root` QML syntax error in `modules/waffle/startMenu/startPage/AppCategoryGrid.qml`, fixed `scripts/colors/generate_colors_material.py` shebang (`#!/usr/bin/env python3`), bundled `scripts/colors/templates/colors.json` fallback for `SOLARUI_THEME_LOCK=1` when `~/.config/matugen/` is absent, and added system `python3` fallback in `*-venv.sh` scripts.
