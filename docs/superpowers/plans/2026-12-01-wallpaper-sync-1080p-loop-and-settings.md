# Wallpaper Sync, 1080p SolarWallpaper Loop & System Settings Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix SDDM/desktop wallpaper synchronization and reboot drift, repair and upgrade SolarWallpaper to crisp 1080p live playback, and add Wi-Fi, Bluetooth, and Date & Time tabs to SolarUI Settings.

**Architecture:** Three independent, cleanly tested modules: (1) SDDM permission/Polkit sync helper + multi-monitor Noctalia/dconf/session wallpaper reconciliation; (2) `quickshell-fedora` live background player + `1920x1080` seamless procedural flagship clips + `1920x1080` `-q:v 2` streaming; (3) pure-Rust GTK4 `system_settings_tabs.rs` backed by async `nmcli`, `bluetoothctl`, and `timedatectl` parsers and commands.

**Tech Stack:** Rust (`solar-common`, `solar-shell`), GTK4, Quickshell (`quickshell-fedora`), Python 3 (PIL + FFmpeg), Polkit, NetworkManager (`nmcli`), BlueZ (`bluetoothctl`), systemd (`timedatectl`).

**Spec:** `docs/superpowers/specs/2026-12-01-wallpaper-sync-1080p-loop-and-settings-design.md`

## Global Constraints
- Zero developer paths (`/home/<user>`) in source, binaries, scripts, specs, or `.iso.sha256`.
- Zero emojis in code, UI strings, docs, specs, or commits.
- Preserve `mask: Region {}` on fullscreen Quickshell `PanelWindow` surfaces.
- Every RPM file change must pass `packaging/check_ownership.py`, `packaging/verify-repo.sh`, and live UEFI OVMF + Legacy BIOS KVM QEMU verification.

## Review Focus
- `/var/lib/blaze` parent directory permissions (`0755`) must allow `sddm` (UID 962) to read `/var/lib/blaze/sddm/background.*` on both fresh installs and upgraded systems (`%posttrans`).
- Noctalia `[wallpaper.monitors.<OUTPUT>].path` and `[wallpaper.last].path` must stay synced with `[wallpaper.default].path` so reboot never reverts to stale monitor-specific entries.
- `dconf` mtime changes from unrelated GTK keys must never trigger a wallpaper rollback.
- SolarWallpaper `quickshell-fedora` child process must be reaped cleanly and must not be occluded by static shell wallpapers when Loop mode is active.
- `nmcli` escaped colons (`\:`) in SSIDs/BSSIDs, missing Wi-Fi/Bluetooth hardware in QEMU VMs, and disabled NTP manual date validation must never panic or block the GTK4 main thread.

---

### Task 1: SDDM + Desktop Wallpaper Sync & Reboot Persistence
**Files:**
- Modify: `blazeos_custom_apps/usr/libexec/blazeos-sddm-customize`
- Create: `blazeos_custom_apps/usr/libexec/blazeos-sddm-sync-wallpaper`
- Create: `blazeos_custom_apps/usr/share/polkit-1/actions/tr.com.blazeos.SddmSyncWallpaper.policy`
- Create: `blazeos_custom_apps/usr/share/polkit-1/rules.d/50-blazeos-sddm-wallpaper.rules`
- Modify: `solarui/crates/solar-common/src/config.rs` (`DisplayConfig::auto_sync_sddm_wallpaper`)
- Modify: `solarui/crates/solar-shell/src/wallpaper.rs` (Noctalia monitors/last sync, exact URI diff watcher, auto-sync SDDM, `reconcile_startup_wallpaper`)
- Modify: `solarui/crates/solar-shell/src/main.rs` (`sync-wallpaper` subcommand)
- Modify: `blazeos_custom_apps/usr/libexec/blazeos-wayland-session-ready` (call `solar-shell sync-wallpaper`)
- Modify: `packaging/specs/solarui-config.spec` & `packaging/ownership-manifest.yaml`

- [ ] **Step 1:** Add unit tests in `wallpaper.rs` covering `[wallpaper.monitors.eDP-1]` & `[wallpaper.last]` sync and non-wallpaper dconf noise suppression.
- [ ] **Step 2:** Fix `/var/lib/blaze` `0755` permissions in `blazeos-sddm-customize`, add `/usr/libexec/blazeos-sddm-sync-wallpaper` + narrow Polkit action & rule for active local `wheel` sessions.
- [ ] **Step 3:** Add `auto_sync_sddm_wallpaper: bool` (default `true`), wire `apply_wallpaper_everywhere()` auto-sync + `sync-wallpaper` startup reconciliation + fix `solar_wallpaper.rs` `--set-background` flag.
- [ ] **Step 4:** Run `cargo test -p solar-common` and `cargo test -p solar-shell wallpaper` -> verify PASS.

### Task 2: SolarWallpaper Native 1080p + Working Continuous Loop
**Files:**
- Modify: `scripts/generate_solarwallpapers.py` (1920x1080 high-detail seamless cyclical clips)
- Modify: `blazeos_custom_apps/usr/share/solarui/solarwallpaper-bg/shell.qml` (cache-busted `file://...?v=seq` reload + clean double-buffer swap + `WlrLayer.Background` / Niri backdrop)
- Modify: `blazeos_custom_apps/etc/solarui/niri.kdl` & `blazeos_custom_apps/etc/skel/.config/solarui/niri.kdl` (`solar-wallpaper-bg` layer-rule)
- Modify: `solarui/crates/solar-shell/src/solar_wallpaper.rs` (`1920x1080`, `/usr/bin/quickshell-fedora` with clean Qt env, `-q:v 2` crisp streaming, skip redundant realtime re-encode for already-normalized 1080p built-in clips, proper child wait/reap)

- [ ] **Step 1:** Upgrade `generate_solarwallpapers.py` to crisp `1920x1080` seamless loops, regenerate `solar_eclipse.webm` and `alpine_aurora.webm` + `.thumb.jpg`, verify resolution with `ffprobe` and inspect keyframes visually.
- [ ] **Step 2:** Fix `solar_wallpaper.rs` (`quickshell-fedora`, clean env, `1920x1080`, `-q:v 2`, `--set-background`, child reap) and `solarwallpaper-bg/shell.qml` (cache-busting URL + double-buffered swap).
- [ ] **Step 3:** Run `cargo test -p solar-shell solar_wallpaper` -> verify PASS.

### Task 3: SolarUI Settings — Wi-Fi, Bluetooth, and Date & Time Tabs
**Files:**
- Create: `solarui/crates/solar-shell/src/system_settings_tabs.rs`
- Modify: `solarui/crates/solar-shell/src/main.rs` (`mod system_settings_tabs;`)
- Modify: `solarui/crates/solar-shell/src/settings_gui.rs` (wire `wifi`, `bluetooth`, `datetime` tabs + SDDM auto-sync toggle)

- [ ] **Step 1:** Implement pure-Rust parsers (`parse_nmcli_wifi_list`, `parse_bluetooth_devices`, `parse_timedatectl_status`) with unit tests covering escaped colons, empty hardware, and NTP states.
- [ ] **Step 2:** Build GTK4 tabs (`build_wifi_tab`, `build_bluetooth_tab`, `build_datetime_tab`) using async background threads (`async_channel`), SolarUI theme classes, and `FluidCloud` notifications.
- [ ] **Step 3:** Wire sidebar group (`Bağlantı & Zaman` / `Connectivity & Time`), deep-link routes (`wifi`, `bluetooth`, `datetime`), and SDDM auto-sync toggle in `settings_gui.rs`.
- [ ] **Step 4:** Run `cargo test -p solar-shell system_settings_tabs` and `cargo build --release -p solar-shell` -> verify PASS and zero `/home/<user>` leaks.

### Task 4: Packaging, Hybrid ISO, UEFI/BIOS QEMU Verification & Publish
- [ ] **Step 1:** Bump specs (`solarui` `5.05.1-24`, `solarui-config` `5.05.1-17`), update `ownership-manifest.yaml` and `tests/e2e/config.py`, run `check_ownership.py`.
- [ ] **Step 2:** Run `build-rpms.sh`, `verify-repo.sh`, and `SKIP_CARGO_BUILD=1 SKIP_RPM_BUILD=1 ./build_f45_final.sh`.
- [ ] **Step 3:** Verify in **UEFI OVMF** and **Legacy BIOS** KVM QEMU (`verify_qemu_polish_v5.py`):
  - SDDM `/var/lib/blaze/sddm/background.*` readable as `sddm` UID + Noctalia `[wallpaper.monitors.*]` synced + survives reboot reconciliation.
  - SolarWallpaper Continuous Loop runs live via `quickshell-fedora` at `1920x1080` with ZERO `<defunct>` zombies and visually animated frames verified 1.2s apart.
  - SolarUI Settings Wi-Fi, Bluetooth, and Date & Time tabs render cleanly and interactively on both UEFI and BIOS.
- [ ] **Step 4:** Commit, publish signed RPMs (`gh-pages`), push `main`, and update release walkthrough.
