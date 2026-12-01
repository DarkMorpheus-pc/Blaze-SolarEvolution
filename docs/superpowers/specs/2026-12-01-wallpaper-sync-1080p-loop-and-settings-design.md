# BlazeOS SolarEvolution 5.05.1 — Wallpaper Sync, 1080p SolarWallpaper Loop, and System Settings Tabs Design

## Intent
Resolve three user-reported desktop quality and usability gaps in pure Rust + native Fedora 45 tooling:
1. Keep Pixie SDDM login wallpaper and desktop wallpaper reliably synchronized and prevent random wallpaper resets across reboots and shell switches.
2. Make SolarWallpaper Continuous Loop play smoothly at native Full HD (`1920x1080`) with crisp visuals instead of freezing or appearing low-resolution.
3. Add native **Wi-Fi**, **Bluetooth**, and **Date & Time** configuration sections directly inside SolarUI Settings (`solar-settings` / `solar-shell settings`).

## Approaches Considered
- **SDDM Auto-Sync:**
  - *Selected:* Dedicated single-purpose root helper `/usr/libexec/blazeos-sddm-sync-wallpaper` (strictly image-validated, `0755` `/var/lib/blaze` & `/var/lib/blaze/sddm`, `0644` `background.<ext>`, `restorecon`) authorized for active local `wheel` sessions via narrow Polkit rule `50-blazeos-sddm-wallpaper.rules`, gated by `display.auto_sync_sddm_wallpaper` (default `true`). Full SDDM customization (`blazeos-sddm-customize` for avatar/cursor/options) remains `auth_admin_keep`.
  - *Rejected:* Prompting `pkexec` password on every desktop wallpaper change disrupts everyday UX; making `/var/lib/blaze/sddm` world-writable weakens multi-user integrity.
- **SolarWallpaper Live Loop & Quality:**
  - *Selected:* Launch `/usr/share/solarui/solarwallpaper-bg/shell.qml` via Fedora 45's native `/usr/bin/quickshell-fedora` with sanitized Qt env (fixing the Fedora 44 `quickshell.bin` `Qt_6_PRIVATE_API` crash), cache-busted double-buffered `Image` swap, native `1920x1080` procedural flagship clips (`solar_eclipse.webm`, `alpine_aurora.webm`) with seamless cyclical loop motion and crisp `-q:v 2` tmpfs frame streaming (24 FPS, zero triple lossy realtime re-encode).
  - *Rejected:* Installing extra `qt6-qtmultimedia` / `mpvpaper` dependencies would expand ISO footprint and risk Wayland EGL incompatibilities on older GPUs / BIOS QEMU.
- **Settings Wi-Fi / Bluetooth / Date & Time:**
  - *Selected:* Dedicated pure-Rust GTK4 module `system_settings_tabs.rs` driving installed Fedora 45 `nmcli`, `bluetoothctl`/`rfkill`, and `timedatectl` asynchronously on background worker threads with `async_channel` UI updates and zero extra background daemons.
  - *Rejected:* Shelling out to external GNOME Control Center or KDE modules breaks SolarUI's unified frosted-glass design and pulls GNOME/Plasma dependencies.

## Constraints
- Pure Rust (`solar-common`, `solar-shell`), GTK4, zero extra background daemons, zero emojis, zero `/home/<user>` paths.
- Preserve `mask: Region {}` on fullscreen transparent Quickshell `PanelWindow` surfaces (`AGENTS.md`).
- Mandatory live verification in both **UEFI OVMF** and **Legacy BIOS** KVM QEMU with visual screenshot inspection before release.
