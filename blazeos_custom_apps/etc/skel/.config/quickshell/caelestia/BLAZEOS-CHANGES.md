# BlazeOS Modifications to Caelestia Shell (GPL-3.0 Section 5(a) Notice)

Upstream project: Caelestia Shell (https://github.com/caelestia-dots/shell), licensed under GNU GPL-3.0-or-later.
Modified by: Bulut Ars. E. (DarkMorpheus) — Morpheus Studio (contact@blazeos.com.tr).

## Summary of Dated Modifications
- **2026-10 — 2026-11:** Full Turkish (`tr_TR`) UI localization, Niri Wayland IPC adaptation, SolarUI theme/wallpaper integration, and Quickshell icon resolution hardening.
- **2026-12-05:** Disabled automatic plaintext `http://ip-api.com/json` geolocation fallback in `services/Weather.qml` so weather lookups only run when the user explicitly sets `services.weatherLocation`.
- **2026-12-28:** Upgraded vendor base to upstream Caelestia Shell `v2.6.0` (commit `e357dfb`), re-ported all Niri/SolarUI/privacy/lockscreen/input-mask patches (`services/NiriService.qml`, `daemons/GameMode.qml`, `modules/background/Background.qml`, `modules/lock/*`, `modules/bar/*`, `modules/drawers/Regions.qml`, `modules/nexus/pages/solarui/*`, `utils/{Icons,Paths,SysInfo}.qml`, `modules/launcher/items/CalcItem.qml`), updated `plugin/src/Caelestia/I18n` to load `/usr/share/caelestia/translations/*.mo` with explicit `en` selection and `msgfmt`-based build, and refreshed complete Turkish (`tr`) localization catalog.
- **2026-12-28 (5.14.2-2 hotfix):** Added `NiriService.focusedOutput` and Niri/fallback handling in `services/ShellState.qml` (`forActive`, `componentsForActive`) with null guards in `daemons/Shortcuts.qml` and `modules/bar/components/OsIcon.qml`, migrated `daemons/GameMode.qml` Niri DND toggle from removed `Notifs.dnd` to `PersistentState.doNotDisturb`, and guarded `services/Colours.qml` `reloadHyprRules()` on Niri.
- Full source and commit history are publicly available at https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution and https://github.com/DarkMorpheus-pc/SolarUI.
