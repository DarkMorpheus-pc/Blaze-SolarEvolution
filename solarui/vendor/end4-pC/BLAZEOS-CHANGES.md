# BlazeOS / SolarUI changes

This is the vendored source of end4-pC used for the Niri-based SolarUI integration.

## Integration policy

- Preserve the end4-pC name, copyright notices, credits and GPL-3.0 license.
- Replace or isolate compositor-specific Hyprland paths when running under Niri.
- Replace Arch-only package operations with distribution-aware adapters.
- Keep program files read-only at runtime and store user configuration/state under XDG paths.
- Do not expose controls whose implementation or optional dependency is unavailable.
- Launch and stop this shell only through the SolarUI supervisor with health checks and rollback.

## 2026-10-16

- Imported upstream commit `8fbb6716cba628a13103e665e9538021683a7250` without functional modifications.
- Began the Niri compatibility and SolarUI provider audit.
- Disabled Hyprland autostart and conflict-killer execution in Niri sessions.
- Removed the unsafe unknown-compositor fallback to the Hyprland backend.
- Added a SolarUI IPC readiness probe for supervisor health checks.
- Replaced Arch-only update counting and package statistics with Fedora/DNF/RPM-aware fallbacks.
- Replaced KDE/Plasma application defaults with BlazeOS-compatible NetworkManager, Blueman, htop and pavucontrol commands.
- Removed the hard QtPositioning startup dependency; weather falls back to the configured city until portal/GeoClue location support is implemented.
- Removed the KDE syntax-highlighting runtime dependency from AI code blocks; language labels, editing, copying and saving remain available.
- Replaced the Kirigami-only application icon widget with a native Qt Quick image widget.

## 2026-12-28

- Decoupled shell-internal Color Schemes (`services/ColorSchemes.qml`, `scripts/colors/switchwall.sh`, `scripts/colors/named_scheme.py`) from `SOLARUI_THEME_LOCK` so Quickshell `colors.json`, `material_colors.scss`, and `color.txt` update cleanly while still preventing external GTK/KDE/VSCode theme mutations when theme lock is active.
- Bundled shell-scoped `scripts/colors/matugen-shell.toml` and `scripts/colors/templates/colors.json` fallbacks so named schemes and Matugen Material color extraction work out-of-the-box without requiring `~/.config/matugen/config.toml`.
- Replaced `kdialog` dependency in `services/ColorSchemes.qml` `addScheme()` with native `QtQuick.Dialogs` `FileDialog`.
- Added system `python3` fallback to `scripts/{images,thumbnails}/*-venv.sh` and `services/gCloud/token-from-key-venv.sh` when `ILLOGICAL_IMPULSE_VIRTUAL_ENV` / `.venv` is absent.
