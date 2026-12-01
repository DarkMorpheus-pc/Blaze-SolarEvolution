# BlazeOS Phase 1 Design: Unified Rust GTK4/Libadwaita, GTK3, Flatpak & Colloid-Grey Icon Modernization

**Date:** 2026-11-30  
**Scope:** Phase 1 of 3 (Strict Sequential Delivery: Phase 1 System Apps Modernization -> Phase 2 Blaze Magic Pointer -> Phase 3 SolarWallpaper). Nothing from Phase 2 or Phase 3 is implemented in this phase.  
**Chosen Approach:** Approach A — Pure-Rust `solar-common` + `appearance_sync` live GTK4/Libadwaita, GTK3, Flatpak, and Niri GPU Frosted Glass synthesizer paired with `Colloid-Grey` / `Colloid-Grey-Dark` icons and Fedora 45 `adw-gtk3-theme`.

---

## 1. Intent & Why

Stock system applications shipped in BlazeOS (`org.gnome.Nautilus`, `org.gnome.Weather`, `org.gnome.Calculator`, `org.gnome.TextEditor`, `org.gnome.Calendar`, `org.gnome.clocks`, `org.gnome.Papers`, `org.gnome.Ptyxis`, `org.gnome.baobab`, `org.gnome.DiskUtility`, and user-installed Flatpak Libadwaita apps) currently look visually disconnected from SolarUI:

1. `/etc/skel/.config/gtk-{3,4}.0/settings.ini` sets only `gtk-application-prefer-dark-theme=1` and `gtk-icon-theme-name=Adwaita`, with no `~/.config/gtk-{3,4}.0/gtk.css` and no Flatpak config bridge.
2. `appearance_sync.rs` limits its managed Niri blur rule to 7 first-party BlazeOS binaries while `/etc/solarui/niri.kdl` has an unconditional global blur rule that does not exclude media viewers/browsers cleanly, and stock GTK4 apps remain flat `#242424` grey with boxy Adwaita blue folders.
3. No modern GTK3 theme (`adw-gtk3-theme`) or modern default icon pack (`Colloid-Grey` / `Colloid-Grey-Dark`) is installed in the base overlay, and post-install OOBE (`blaze-setup`) currently overwrites GTK configs with `Adwaita-dark` and exports `GTK_THEME=` into `.bashrc`, breaking dynamic Libadwaita styling.

Phase 1 extends BlazeOS's pure-Rust `solar-common` theme engine so every stock GTK4/Libadwaita, GTK3, and Flatpak application shares the exact same Dark, Light, and Real Niri GPU Frosted Glass surface tokens, WCAG-verified accent colors, concentric radii, `DM Sans` typography, and neutral `Colloid-Grey` icons — with zero extra background daemons and zero breakage to first-party apps, `We10X` shell isolation, or gaming/media apps.

---

## 2. Goals, Non-Goals & Anti-Goals

### Goals
- **Pure-Rust Dynamic GTK4/Libadwaita & GTK3 CSS Generation (`solar-common`):** Generate managed CSS blocks (`/* BLAZE-SYSTEM-GTK-THEME-START */ ... /* BLAZE-SYSTEM-GTK-THEME-END */`) from `ResolvedThemeTokens` for all 8 BlazeOS presets (4 Dark, 2 Light, 2 Frosted Glass) and 6 WCAG AA accents.
- **Zero First-Party CSS Collision:** Keep `~/.config/gtk-4.0/gtk.css` strictly scoped to Libadwaita `@define-color` variables and Libadwaita-specific selectors (no generic `window` / `button` overrides), AND raise our first-party Rust GTK4 CSS providers (`living_flow.rs`, `snap_gui.rs`, `gamezone_gui.rs`, `gui.rs`, `blaze-akrep-ui`) to `STYLE_PROVIDER_PRIORITY_USER + 10` (matching `studio_theme.rs`) so `~/.config/gtk-4.0/gtk.css` (priority 800) can never override first-party app styling.
- **Real Niri GPU Frosted Glass with Explicit Media/Game Exclusions & Terminal Carve-Out:** Remove the unconditional global blur rule from `/etc/solarui/niri.kdl` and `/etc/skel/.config/solarui/niri.kdl`, let `appearance_sync.rs` own desktop blur cleanly, ALWAYS append an explicit `blur false` rule for games, browsers, and media viewers (`Loupe`, `Showtime`, `Snapshot`, `mpv`, `vlc`, `firefox`, `steam_app_*`, `gamescope`, `solar-gamezone`, `obs`), and preserve a terminal blur carve-out (`kitty`, `Alacritty`, `foot`) on non-Legacy solid themes when `glass_blur_enabled == true` so `kitty`'s built-in `background_opacity 0.88` never degrades into unblurred transparency.
- **Safe Opaque Fallback:** Whenever `tokens.blur_active == false` (solid Dark/Light themes, `glass_blur_enabled = false`, or `PerformanceProfile::Legacy`), generated `gtk.css` emits 100% opaque hex backgrounds so no stock app ever renders unblurred see-through glass.
- **Automatic Flatpak Bridge:** Non-destructively ensure `~/.local/share/flatpak/overrides/global` (and `/etc/skel/.local/share/flatpak/overrides/global`) grants read-only access to `xdg-config/gtk-4.0:ro`, `xdg-config/gtk-3.0:ro`, `xdg-data/icons:ro`, and `xdg-data/themes:ro` without clobbering user Flatseal overrides.
- **Modern Neutral Icons (`Colloid-Grey` / `Colloid-Grey-Dark`) & GTK3 Parity (`adw-gtk3-theme`):**
  - Package `Colloid-Grey` (Light) and `Colloid-Grey-Dark` (Dark) from pinned `vinceliuice/Colloid-icon-theme` (GPL-3.0) into `blazeos_custom_apps/usr/share/icons/` owned by a dedicated standalone `blaze-icon-theme` noarch RPM (matching `We10X`/`Moga-Cursor` pipeline conventions while keeping `solarui-config` well under GitHub Pages' 100 MiB RPM ceiling).
  - Auto-switch `Colloid-Grey-Dark` <-> `Colloid-Grey` on Dark <-> Light changes when icon mode is `Auto`, while respecting explicit user icon-theme choices and never overwriting `We10X`.
  - Vendor the SHA-256-verified Fedora 45 `adw-gtk3-theme` (~180 KB) RPM in `packages/` for offline ISO builds (`build_f45_final.sh`) so GTK3 apps (`org.gnome.DiskUtility`, `pavucontrol`) honor `@define-color` tokens identically to Libadwaita, falling back cleanly to `Adwaita` if absent.
- **Post-Install OOBE Alignment (`blaze-setup` in `blaze-oobe` RPM):** Update `blaze-setup` to stop exporting `GTK_THEME=` in `~/.bashrc`, preserve `Moga-Cursor` (32px), set `Colloid-Grey-Dark`/`Colloid-Grey` + `adw-gtk3-dark`/`adw-gtk3` + `DM Sans 10`, write the user's chosen Light (`PorcelainLight`) / Dark (`AntigravityObsidian`) preset into `~/.config/solarui/config.toml` (`[appearance]`), and run `solar-shell sync-appearance`.
- **Clean Multi-Shell & Toggle Boundaries (`sync_system_gtk`, `We10X`, `Caelestia`, `end4-pC`):** Preserve all user CSS outside managed markers, keep `We10X` live session untouched (updating `PreWe10xSnapshot`), and re-apply BlazeOS managed GTK CSS after Caelestia/end4-pC wallpaper hooks whenever `sync_system_gtk == true`.
- **Controls in SolarUI Settings (`settings_gui.rs`):** Inside the existing **Görünüm & Sistem Teması** card, add a compact bilingual **Sistem Uygulamaları & İkonlar / System Apps & Icons** sub-section with:
  - Toggle: **"Sistem ve Flatpak uygulamalarına uygula / Apply to system & Flatpak apps"** (`sync_system_gtk`, default `true`).
  - Selector: **İkon Paketi / Icon Theme** (`Otomatik (Colloid-Grey) / Auto (Colloid-Grey)` plus dynamically detected non-cursor installed themes like `Adwaita`, `Papirus-Dark`, etc.).
  - Concise honest note that already-open GTK4/Flatpak apps apply new CSS tokens on reopen (while Light/Dark mode and icon changes apply live).

### Non-Goals
- Rewriting Nautilus, GNOME Weather, or other GNOME apps in Rust.
- Implementing Qt/KDE Kvantum theming in Phase 1.
- Implementing Magic Pointer (Phase 2) or SolarWallpaper (Phase 3).
- Full ISO rebuild during Phase 1 (deferred until Phase 3 completes, per user's Option A choice).

### Anti-Goals (Failure Conditions)
- `~/.config/gtk-4.0/gtk.css` overriding or corrupting `blaze-akrep-ui`, `solar-gamezone`, `solar-snap`, `solar-shell`, or Python GTK4 apps.
- Unreadable/washed-out text or icons on translucent Frosted Glass in Nautilus or Weather.
- Unblurred transparent windows when `blur_active == false` or under `PerformanceProfile::Legacy`, or broken `kitty` transparency on default Obsidian Dark.
- Blur active on games (`solar-gamezone`, `steam_app_*`, `gamescope`) or photo/video viewers (`org.gnome.Loupe`, `org.gnome.Showtime`, `org.gnome.Snapshot`).
- Clobbering user custom `~/.config/gtk-4.0/gtk.css`, Flatseal overrides, `Moga-Cursor` (32px), or `We10X` shell snapshot rollback.
- Exceeding GitHub Pages' 100 MiB per-RPM file size limit or leaving unclassified overlay files in `packaging/check_ownership.py`.

---

## 3. Approaches Considered

| Approach | Summary | Trade-offs | Decision |
| --- | --- | --- | --- |
| **A. Pure-Rust `solar-common` GTK4/GTK3/Flatpak Synthesizer + `Colloid-Grey` Icons** | Generate Libadwaita `@define-color` + Frosted Glass CSS directly from `ResolvedThemeTokens` inside `solar-common` / `appearance_sync.rs`, manage Niri GPU blur with explicit exclusions, bridge Flatpak overrides, fix OOBE, and ship standalone `blaze-icon-theme` (`Colloid-Grey` + `Colloid-Grey-Dark`) + offline `adw-gtk3-theme`. | Zero extra daemons; 100% live sync across all 8 presets, 6 accents, opacity slider, and blur passes; preserves BlazeOS visual identity. | **Selected** |
| **B. Static Third-Party GTK Theme (`WhiteSur-Glassy` / `Colloid-gtk-theme`)** | Bundle an upstream static GTK4/GTK3 theme. | Locked to one static palette/opacity; breaks live sync with BlazeOS's 8 presets and 6 accents; imposes foreign macOS window controls. | Rejected |
| **C. Rewrite Core System Apps in Rust** | Replace Nautilus, Weather, Calculator, etc. from scratch. | Multi-month effort to match GVFS/Samba/SFTP/thumbnails; newly installed FireHub Flatpak apps would still remain unthemed. | Rejected |

---

## 4. Technical Architecture

### 4.1 `solar-common` Data Model & Safe Libadwaita CSS Generator

1. **`BlazeAppearanceConfig` additions ([config.rs](file:///home/darkmorpheus/BlazeFedora/solarui/crates/solar-common/src/config.rs) / [theme.rs](file:///home/darkmorpheus/BlazeFedora/solarui/crates/solar-common/src/theme.rs)):**
   - `#[serde(default = "default_true")] pub sync_system_gtk: bool`
   - `#[serde(default)] pub icon_theme_override: String` — `""` or `"auto"` selects `Colloid-Grey-Dark` (Dark/FrostedDark) and `Colloid-Grey` (Light/FrostedLight) with fallback chain `Colloid-Grey-Dark`/`Colloid-Grey` -> `Colloid-Dark`/`Colloid` -> `Papirus-Dark`/`Papirus` -> `Adwaita`.

2. **Pure CSS Generators (`solar-common/src/theme.rs`):**
   - Delimiters:
     - `pub const SYSTEM_GTK_CSS_START: &str = "/* BLAZE-SYSTEM-GTK-THEME-START */";`
     - `pub const SYSTEM_GTK_CSS_END: &str = "/* BLAZE-SYSTEM-GTK-THEME-END */";`
   - `pub fn generate_system_gtk4_libadwaita_css(cfg: &BlazeAppearanceConfig) -> String`:
     - **Priority Safety Rule (Builder-Check Resolution #1):** Emits Libadwaita `@define-color` overrides (`@accent_bg_color`, `@accent_fg_color`, `@accent_color`, `@window_bg_color`, `@window_fg_color`, `@view_bg_color`, `@view_fg_color`, `@headerbar_bg_color`, `@headerbar_fg_color`, `@headerbar_border_color`, `@headerbar_backdrop_color`, `@headerbar_shade_color`, `@sidebar_bg_color`, `@sidebar_fg_color`, `@sidebar_backdrop_color`, `@sidebar_border_color`, `@sidebar_shade_color`, `@secondary_sidebar_bg_color`, `@secondary_sidebar_fg_color`, `@card_bg_color`, `@card_fg_color`, `@card_shade_color`, `@popover_bg_color`, `@popover_fg_color`, `@dialog_bg_color`, `@dialog_fg_color`, `@destructive_bg_color`, `@success_bg_color`, `@warning_bg_color`) PLUS **strictly Libadwaita-scoped selectors** (`navigation-split-view`, `.navigation-sidebar`, `toolbarview`, `list.boxed-list`, `preferencesgroup`, `.nautilus-window`, `window.csd.unified`, `popover.menu > contents`, `adw-status-page`) — **NEVER** bare `window`, `button`, or `entry` rules that could leak into non-Libadwaita GTK4 apps.
     - Typography (`DM Sans 10`) is delivered via `gtk-font-name=DM Sans 10` in `settings.ini` + GSettings, with `font-variation-settings: "opsz" 14;` scoped cleanly to Libadwaita containers.
     - **Layered Glass Calibration (`tokens.blur_active == true`):**
       - `@window_bg_color` / `@sidebar_bg_color` / `@headerbar_bg_color` use calibrated translucent tints matching `tokens.shell_bg` / `tokens.canvas_bg` (`alpha = glass_opacity_pct` 62–92%), `@view_bg_color` uses a slightly richer frosted tint (`clamp(alpha + 0.08, 0.72, 0.95)`), and `@popover_bg_color` / `@dialog_bg_color` stay crisp (`0.94`–`0.97`) for 100% text/icon legibility.
       - Single `tokens.glass_top_highlight` top edge on Libadwaita unified windows (`window.csd.unified`) — never double-prefixed `inset`.
       - **Opaque Media Guard:** Keeps `picture`, `video`, `.loupe-image-view`, and media canvases opaque so photo/video viewers stay color-accurate.
     - **Solid Calibration (`tokens.blur_active == false`):**
       - All `@*_bg_color` tokens emit 100% opaque hex colors (`shell_hex`, `canvas_hex`, `surface_hex`, `raised_hex`).
       - Light themes (`PorcelainLight`, `WarmPaperLight`) apply Better-UI 3-layer soft elevation shadows (`tokens.shadow_card`) to `list.boxed-list`, `.card`, and `popover.menu > contents`.
   - `pub fn generate_system_gtk3_css(cfg: &BlazeAppearanceConfig) -> String`:
     - Emits matching `@define-color` overrides compatible with `adw-gtk3` / `adw-gtk3-dark` (and fallback `Adwaita`) for GTK3 utilities (`org.gnome.DiskUtility`, `pavucontrol`, etc.).
   - `pub fn upsert_managed_css_block(existing: &str, managed_block: Option<&str>) -> String`:
     - Strips any previous `SYSTEM_GTK_CSS_START .. SYSTEM_GTK_CSS_END` block and appends the new managed block (or removes it completely when `None`), preserving all user CSS outside the markers verbatim.
3. **First-Party Rust Provider Priority Hardening (Builder-Check Resolution #1):**
   - Raise GTK4 `add_provider_for_display` priority from `STYLE_PROVIDER_PRIORITY_APPLICATION` (600) to `STYLE_PROVIDER_PRIORITY_USER + 10` (810, matching `studio_theme.rs`) in:
     - `solarui/crates/solar-shell/src/living_flow.rs`
     - `solarui/crates/solar-shell/src/snap_gui.rs`
     - `solarui/crates/solar-shell/src/gamezone_gui.rs`
     - `solarui/crates/solar-shell/src/gui.rs`
     - `solarui/crates/blaze-akrep-ui/src/themes/solarui.rs` (rebuild & sign `blaze-akrep` RPM alongside `solarui`).

### 4.2 Niri GPU Blur Rules, Exclusions & Terminal Carve-Out (Builder-Check Resolution #2)

1. Remove the unconditional `window-rule { background-effect { blur true; xray true; } }` block from `blazeos_custom_apps/etc/solarui/niri.kdl` and `blazeos_custom_apps/etc/skel/.config/solarui/niri.kdl` so blur is exclusively owned by the managed block.
2. Inside `// BLAZE-APPEARANCE-BLUR-START ... END` in `appearance_sync.rs` (Niri evaluates rules sequentially; last match wins):
   - **Global `blur {}` block:** Emitted whenever `tokens.blur_active == true` OR (non-Legacy AND `app.glass_blur_enabled == true` for terminal blur), unless an external user `blur {}` block already exists.
   - **Rule 1 (BlazeOS First-Party Apps):** `BLAZE_APPS_APP_ID_REGEX` gets `blur true; xray true; draw-border-with-background false` when `tokens.blur_active == true`, else `blur false`, preserving `geometry-corner-radius 0` under `We10X`.
   - **Rule 2 (Desktop System & Flatpak Apps):**
     - When `tokens.blur_active == true && app.sync_system_gtk && cfg.shell.engine != ShellEngine::We10x`: matches desktop windows (excluding excluded apps + BlazeOS first-party apps) with `draw-border-with-background false` and `background-effect { blur true; xray true; }`.
     - Otherwise: explicitly sets `background-effect { blur false; }` on desktop windows (overriding any legacy unconditional blur rule on upgraded users' `niri.kdl`).
   - **Rule 3 (Terminal Carve-Out):** `match app-id=r#"^(kitty|Alacritty|org\.Alacritty|foot)$"#`: when `cfg.performance.profile != PerformanceProfile::Legacy && app.glass_blur_enabled`: sets `background-effect { blur true; xray true; }` so `kitty`'s built-in `background_opacity 0.88` always renders cleanly blurred on default Obsidian Dark / Porcelain Light; when Legacy or `glass_blur_enabled == false`: sets `background-effect { blur false; }`.
   - **Rule 4 (Mandatory Explicit Exclusion Guard — ALWAYS LAST):** `match app-id=r#"^(solar-gamezone|solar-clock|steam|steam_app_.*|gamescope|cs2|dota2|hl2_linux|lutris|firefox|org\.mozilla\.firefox|google-chrome|chromium|brave-browser|org\.blazeos\.gamezone\.browser|blaze-gamezone-browser|org\.gnome\.Loupe|org\.gnome\.Showtime|org\.gnome\.Snapshot|mpv|vlc|obs|com\.obsproject\.Studio)$"#` ALWAYS emits `background-effect { blur false; }` so games, full-bleed browsers, and photo/video viewers NEVER get blurred even on upgraded `~/.config/solarui/niri.kdl` files.
3. Validate generated KDL against shipped `/usr/bin/niri validate` in unit tests across Frosted Dark, Solid Obsidian Dark, Legacy, `sync_system_gtk == false`, and `We10X`.

### 4.3 GTK Settings, Flatpak Merger, Multi-Shell Boundaries & OOBE Sync (Builder-Check Resolutions #4 & #5)

1. **`sync_system_gtk == false` Exact Behavior:**
   - Strips the managed CSS block from `~/.config/gtk-{3,4}.0/gtk.css` (preserving any user-authored CSS).
   - Disables Niri Rule 2 blur on external system/Flatpak apps (keeping Rule 1 for BlazeOS first-party apps and Rule 3 terminal carve-out if `glass_blur_enabled && !Legacy`).
   - Stops writing `gtk-theme-name` / `gtk-font-name` to `settings.ini` and stops appending to `~/.local/share/flatpak/overrides/global` (never deletes existing user Flatseal overrides).
   - Continues syncing `color-scheme` (`prefer-dark`/`prefer-light`) and any explicit `icon_theme_override`.
2. **`ShellEngine::We10x` Exact Behavior:**
   - `sync_system_appearance` skips live `~/.config/gtk-{3,4}.0/{settings.ini,gtk.css}`, skips live `gsettings color-scheme` / `icon-theme` / `gtk-theme`, skips Niri Rule 2 blur, keeps `0px` corners on Rule 1, and updates `PreWe10xSnapshot` (`niri_kdl`, `gtk3_css`, `gtk4_css`, `gtk3_settings_ini`, `gtk4_settings_ini`, `icon_theme`) so leaving We10X restores the latest BlazeOS system theme cleanly.
3. **`ShellEngine::Caelestia` & `ShellEngine::End4Pc` Exact Behavior:**
   - In `solarui/crates/solar-shell/src/wallpaper.rs`, right after running Caelestia/end4-pC wallpaper theme hooks, if `cfg.effective_appearance().sync_system_gtk` is `true`, re-apply `sync_system_appearance(&cfg)` so BlazeOS's managed GTK4/GTK3 CSS and `Colloid-Grey` icons remain authoritative (users who prefer shell-owned Material You GTK overrides can toggle `sync_system_gtk` off).
4. **GTK `settings.ini` & Flatpak Merger (`appearance_sync.rs`):**
   - `upsert_gtk_settings_ini`: preserves `gtk-cursor-theme-name=Moga-Cursor`, `gtk-cursor-theme-size=32`, and all custom user keys; updates `gtk-application-prefer-dark-theme`, `gtk-icon-theme-name`, GTK3 `gtk-theme-name` (`adw-gtk3-dark`/`adw-gtk3` when `/usr/share/themes/adw-gtk3-dark` exists, else `Adwaita-dark`/`Adwaita`), and updates `gtk-font-name=DM Sans 10` only when unset or stock (`Cantarell`/`Adwaita Sans`/`Inter 10`).
   - `upsert_flatpak_global_overrides`: pure-Rust INI parser for `~/.local/share/flatpak/overrides/global` that idempotently merges `xdg-config/gtk-4.0:ro`, `xdg-config/gtk-3.0:ro`, `xdg-data/icons:ro`, and `xdg-data/themes:ro` into `[Context]` `filesystems=` without disturbing existing Flatseal entries.
5. **Session Startup Sync (`solar-shell sync-appearance` + `solar-session`):**
   - Add fast CLI subcommand `solar-shell sync-appearance` (runs `sync_system_appearance(&SolarConfig::load())` without initializing GTK display).
   - Call it once during login in `solar-session` (after `reconcile_gtk_icon_theme()`, updated to prefer `Colloid-Grey-Dark` -> `Colloid-Dark` -> `Papirus-Dark` -> `Adwaita`) so upgraded users get the full Phase 1 theme automatically on first login.
6. **Post-Install OOBE Alignment (`blazeos_custom_apps/usr/bin/blaze-setup`, `blaze-oobe` RPM):**
   - Remove `export GTK_THEME=...` append from `~/.bashrc`.
   - Write `[appearance]` (`preset = "porcelain-light"` or `"antigravity-obsidian"`, `configured = true`) into `~/.config/solarui/config.toml`.
   - Preserve `Moga-Cursor` (32px), set `Colloid-Grey-Dark`/`Colloid-Grey`, `adw-gtk3-dark`/`adw-gtk3`, `DM Sans 10` in `/etc/dconf/db/local.d/00-blaze-theme` and `~/.config/gtk-{3,4}.0/settings.ini`, and invoke `solar-shell sync-appearance` as the newly created user.

### 4.4 Packaging, Offline Sources & Ownership (Builder-Check Resolution #3)

1. **Standalone `blaze-icon-theme` RPM (`packaging/specs/blaze-icon-theme.spec`):**
   - Install pinned upstream `vinceliuice/Colloid-icon-theme` (GPL-3.0, pinned commit SHA recorded in `SOURCES.md`) with `./install.sh -t grey` producing ONLY `/usr/share/icons/Colloid-Grey` and `/usr/share/icons/Colloid-Grey-Dark` inside `blazeos_custom_apps/usr/share/icons/` + `/usr/share/licenses/blaze-icon-theme/LICENSE`.
   - Intra-tree hardlink deduplication in `%install` + `gtk-update-icon-cache` in `%posttrans`; completely separate from `solarui-config` (each RPM stays well under GitHub Pages' 100 MiB file limit).
   - Registered in `packaging/packages.json` and `packaging/ownership-manifest.yaml` (100% classified).
2. **Offline Fedora 45 `adw-gtk3-theme` RPM:**
   - Download & verify the official Fedora 45 `adw-gtk3-theme-6.5-1.fc45.noarch.rpm` (~180 KB), vendor it in `packages/` with its SHA-256 checksum recorded in `build_f45_final.sh` and `packages/README.md` (matching `mate-polkit`/`htop` offline ISO builds).
   - Add `Requires: blaze-icon-theme` and `Recommends: adw-gtk3-theme` in `solarui-config.spec`.
3. **Default Skeleton & GSettings (`solarui-config`):**
   - Pre-populate `/etc/skel/.config/gtk-{3,4}.0/{settings.ini,gtk.css}` (default Obsidian Dark + `Colloid-Grey-Dark` + `Moga-Cursor` 32px + `DM Sans 10`).
   - Pre-populate `/etc/skel/.local/share/flatpak/overrides/global`.
   - Add `/usr/share/glib-2.0/schemas/99_blazeos-appearance.gschema.override` setting `icon-theme='Colloid-Grey-Dark'`, `gtk-theme='adw-gtk3-dark'`, `color-scheme='prefer-dark'`, `font-name='DM Sans 10'`.

---

## 5. What Is Left to the Builder

- Exact Libadwaita 1.6+ fine-tuning for borders, active sidebar pills, search bars, and headerbar hover fills verified visually in live QEMU on Nautilus and GNOME Weather.
- Exact UI layout spacing of the compact **System Apps & Icons** sub-row inside `settings_gui.rs`.
- Exact icon-theme directory filter helper for the Settings dropdown (skipping cursor-only themes like `Moga-Cursor` and `default`).

---

## 6. Verification Gate (100% Required Before Phase 2 — User Option A)

1. **Unit & Regression Tests:**
   - `cargo test -p solar-common -p solar-shell -p solar-core -p solar-session -p blaze-akrep-ui` — covering GTK4/GTK3 CSS generation across Dark/Light/Frosted/Legacy, zero generic `window`/`button` rules, zero double `inset`, managed block roundtrip preserving user CSS, Niri KDL validation via real `/usr/bin/niri validate` (blur rules + terminal carve-out + explicit game/media exclusions + `We10X` 0px corners), Flatpak override merger, and `settings.ini` `Moga-Cursor` preservation.
   - `packaging/check_ownership.py`: 100% file classification across all overlay files including `blaze-icon-theme`.
   - `tests/test_audit_regressions.py`: new Phase 1 regression test covering Libadwaita CSS scoping, Colloid-Grey packaging, Flatpak bridge, OOBE `GTK_THEME` removal, and Niri exclusions.
2. **Signed RPM Build:** Build & EdDSA-sign (`rpm -K` + `%{OPENPGP:pgpsig}`) all updated packages: `blaze-icon-theme`, `solarui`, `solarui-config`, `blaze-akrep`, and `blaze-oobe`; verify every RPM is well below 100 MiB and zero `/home/<user>` path leaks exist.
3. **Mandatory Live KVM QEMU Verification (UEFI OVMF + Legacy BIOS — Option A):**
   - Install the fresh signed Phase 1 RPMs + vendored `adw-gtk3-theme` RPM into live UEFI OVMF and Legacy BIOS QEMU guests.
   - Visually inspect live screenshots of **Nautilus (Dosyalar)**, **GNOME Weather (Hava Durumu)**, **SolarUI Ayarları**, and **Akrep** confirming:
     - **Frosted Dark:** Real Niri GPU Kawase blur behind translucent Nautilus sidebar/headerbar/content + neutral `Colloid-Grey-Dark` folders + crisp 100% opaque text/thumbnails + zero collision on Akrep/SolarUI Settings.
     - **Porcelain Light:** Crisp Better-UI light surfaces + `Colloid-Grey` light icons + zero dark leftovers.
     - **Frosted Light:** Bright frosted glass blur shining over wallpaper in Nautilus & Weather.
     - **Legacy BIOS:** Live desktop + frosted Nautilus/Weather verified with zero SDDM regression.
4. **Deferred Until Phase 3 Completion (User Option A):** Full `build_f45_final.sh` ISO rebuild and full `LC_ALL=tr_TR.UTF-8 python3 -m tests.e2e.run_e2e --all --firmware both` run after Phase 1 + Phase 2 + Phase 3 are all individually 100% verified.
