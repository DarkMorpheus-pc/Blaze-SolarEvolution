# BlazeOS Modifications to Niri (GPL-3.0 Section 5(a) Notice)

Upstream project: Niri Wayland Compositor (https://github.com/YaLTeR/niri), licensed under GNU GPL-3.0-or-later.
Modified by: Bulut Ars. E. (DarkMorpheus) — Morpheus Studio (contact@blazeos.com.tr).

## Summary of Dated Modifications
- **2026-09 — 2026-12:** Integrated BlazeOS SolarUI IPC compatibility, multi-shell (`noctalia`, `caelestia`, `end4-pc`, `we10x`) workspace/window-rule support, pointer constraint / relative-pointer state reporting for Circle to Search game-safety detection, server-side titlebar edge/corner interactive resize handles with directional hover cursors and working-area titlebar bounds clamping (fixes VirtualBox/Qt/XWayland mouse resizing), `Action::KillWindow` (`Mod+Ctrl+Q allow-inhibiting=false`) with protected-daemon safeguards (`xwayland-satellite`, `niri`, etc.), bounded DRM frame sync point wait (`150ms` timeout preventing single-threaded compositor/VT lockups), hybrid multi-GPU direct-scanout safety bypass, `wp_linux_drm_syncobj_manager_v1` Explicit Sync wiring via Smithay, and Fedora 45 Wayland packaging.
- Full commit-by-commit diffs are publicly available at https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution.
