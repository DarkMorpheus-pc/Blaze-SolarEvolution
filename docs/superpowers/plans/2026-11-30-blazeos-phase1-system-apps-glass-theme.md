# BlazeOS Phase 1 (System Apps GTK4/Libadwaita, GTK3, Flatpak & Colloid-Grey) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Synchronize all stock GTK4/Libadwaita, GTK3, and Flatpak applications on BlazeOS (`org.gnome.Nautilus`, `org.gnome.Weather`, `Calculator`, `TextEditor`, `DiskUtility`, and FireHub Flatpaks) with BlazeOS's pure-Rust `solar-common` 8-preset theme engine, real Niri GPU Kawase frosted glass blur, `adw-gtk3-theme`, and neutral `Colloid-Grey` / `Colloid-Grey-Dark` icons — verified in live UEFI OVMF and Legacy BIOS QEMU before Phase 2.

**Architecture:** Pure-Rust CSS and config synthesis inside `solar-common` and `solar-shell::appearance_sync` writes delimited managed CSS blocks into `~/.config/gtk-{3,4}.0/gtk.css`, manages a 4-rule Niri blur block with explicit media/game exclusions and terminal carve-out, merges Flatpak global filesystem overrides non-destructively, preserves `We10X` snapshot isolation and `Caelestia`/`end4-pC` coexistence, aligns post-install `blaze-setup` OOBE, and ships `Colloid-Grey` / `Colloid-Grey-Dark` in a standalone `blaze-icon-theme` noarch RPM alongside offline-vendored Fedora 45 `adw-gtk3-theme`.

**Tech Stack:** Rust (`solar-common`, `solar-shell`, `solar-session`, `blaze-akrep-ui`), GTK4 / Libadwaita 1.6+, GTK3 (`adw-gtk3-theme`), Niri Wayland KDL (`background-effect`), Python (`blaze-setup`, `check_ownership.py`, `unittest`), Fedora 45 RPM / EdDSA GPG (`packaging/build-rpms.sh`), KVM QEMU (UEFI OVMF + Legacy BIOS).

**Spec:** `docs/superpowers/specs/2026-11-30-blazeos-system-apps-glass-theme-design.md`

## Global Constraints

- Zero `/home/<user>` developer paths in Rust sources, binaries, scripts, specs, or generated configs.
- Zero emojis in UI copy, docs, specs, or commit messages.
- `~/.config/gtk-4.0/gtk.css` MUST NOT emit bare `window`, `button`, or `entry` rules that could collide with non-Libadwaita GTK4 apps; first-party Rust GTK4 CSS providers MUST use `STYLE_PROVIDER_PRIORITY_USER + 10` (810).
- `Moga-Cursor` (32px), `We10X` `0px` window corners + `PreWe10xSnapshot` rollback, and user-authored CSS/Flatseal permissions outside managed markers MUST be preserved.
- Games (`solar-gamezone`, `steam*`, `gamescope`, `cs2`, `dota2`, `lutris`), browsers, and media viewers (`org.gnome.Loupe`, `org.gnome.Showtime`, `org.gnome.Snapshot`, `mpv`, `vlc`, `obs`) MUST ALWAYS have `background-effect { blur false; }`.
- Every built RPM MUST be EdDSA-signed (`rpm -K` + `%{OPENPGP:pgpsig}`), stay strictly under GitHub Pages' 100 MiB file limit, and pass 100% `packaging/check_ownership.py` classification.
- Phase 1 completion requires live KVM QEMU visual screenshot verification in BOTH **UEFI OVMF** and **Legacy BIOS** (Option A; full ISO rebuild deferred to Phase 3 completion).

## Review Focus

1. **Corrupt or empty `~/.config/gtk-4.0/gtk.css` with half-missing marker or custom user CSS:** `upsert_managed_css_block` must handle missing end marker gracefully without wiping user rules and round-trip idempotently (pinned in Task 1).
2. **Upgraded user whose `~/.config/solarui/niri.kdl` still contains the old unconditional `blur true` block:** `apply_managed_blur_block` must still force `blur false` on games/media viewers and on desktop apps under solid/Legacy profiles via explicit later rules (pinned in Task 2).
3. **Existing Flatseal `~/.local/share/flatpak/overrides/global` with duplicate semicolons, multiple sections (`[Environment]`, `[Session Bus Policy]`), or pre-existing `filesystems=` entries:** `upsert_flatpak_global_overrides` must preserve all other sections and existing filesystems without duplicating our 4 `:ro` entries (pinned in Task 2).
4. **Cursor-only icon directories (`Moga-Cursor`, `default`) in `/usr/share/icons`:** Icon theme selector scanner in SolarUI Settings must never present cursor-only packs as GTK application icon themes (pinned in Task 3).
5. **User choosing Light theme in `blaze-setup` OOBE:** First SolarUI login must honor Light (`PorcelainLight` + `Colloid-Grey`) instead of resetting to Dark or leaking `export GTK_THEME=...` in `~/.bashrc` (pinned in Task 4).

---

### Task 1: `solar-common` Appearance Config Extensions & Safe Libadwaita GTK4/GTK3 CSS Generators

**Files:**
- Modify: `solarui/crates/solar-common/src/theme.rs`
- Modify: `solarui/crates/solar-common/src/config.rs`
- Modify: `solarui/crates/solar-common/src/lib.rs` (re-export new constants & functions)
- Test: `solarui/crates/solar-common/src/theme.rs` (`mod tests`), `solarui/crates/solar-common/src/config.rs` (`mod tests`)

**Interfaces:**
- Consumes: `BlazeAppearanceConfig`, `ResolvedThemeTokens`, `resolve_theme_tokens`, `hex_to_rgb`, `PerformanceProfile`
- Produces:
  - `BlazeAppearanceConfig::sync_system_gtk: bool` (serde default `true`)
  - `BlazeAppearanceConfig::icon_theme_override: String` (serde default `""`)
  - `pub const SYSTEM_GTK_CSS_START: &str = "/* BLAZE-SYSTEM-GTK-THEME-START */";`
  - `pub const SYSTEM_GTK_CSS_END: &str = "/* BLAZE-SYSTEM-GTK-THEME-END */";`
  - `pub fn resolve_system_icon_theme_name(cfg: &BlazeAppearanceConfig, is_installed: impl Fn(&str) -> bool) -> String`
  - `pub fn generate_system_gtk4_libadwaita_css(cfg: &BlazeAppearanceConfig) -> String`
  - `pub fn generate_system_gtk3_css(cfg: &BlazeAppearanceConfig) -> String`
  - `pub fn upsert_managed_css_block(existing: &str, managed_block: Option<&str>) -> String`

- [ ] **Step 1: Write failing unit tests in `solar-common/src/theme.rs` and `solar-common/src/config.rs`**

Add tests asserting:
- `legacy_config_toml_defaults_sync_system_gtk_true_and_auto_icon`: deserializing old `[appearance]` TOML without `sync_system_gtk` or `icon_theme_override` gives `sync_system_gtk == true` and `icon_theme_override.is_empty()`.
- `system_gtk4_libadwaita_css_adapts_dark_light_frosted_and_legacy_without_generic_leaks`:
  - `AntigravityObsidian`: emits `@define-color window_bg_color #0f0f11;`, `@define-color accent_bg_color #38bdf8;`, contains `SYSTEM_GTK_CSS_START` & `SYSTEM_GTK_CSS_END`, does NOT contain `\nwindow {` or `\nbutton {` or `inset 0 1px 0 inset`.
  - `PorcelainLight`: emits `@define-color window_bg_color #fafafa;`, `@define-color window_fg_color #09090b;`, Better-UI multi-layer shadow on `list.boxed-list`.
  - `FrostedDark` (`glass_opacity_pct = 74`, `glass_blur_enabled = true`): emits translucent `rgba(` for `@window_bg_color` and `@sidebar_bg_color`, denser `rgba(` for `@view_bg_color`, crisp `rgba(` for `@popover_bg_color`, single `inset 0 1px 0 rgba(` on `window.csd.unified`, and opaque media guard (`picture`, `video`).
  - `FrostedDark` with `glass_blur_enabled = false`: falls back to opaque hex `@window_bg_color #101218;` (no translucent `@window_bg_color rgba(`).
- `system_gtk3_css_emits_adw_gtk3_define_colors`: emits `@define-color theme_bg_color`, `@define-color window_bg_color`, `@define-color accent_bg_color` for Dark, Light, and Frosted presets.
- `upsert_managed_css_block_preserves_user_css_and_recovers_from_unclosed_marker`: preserves custom user CSS before/after managed block, replaces idempotently on update, removes cleanly on `None`, and keeps pre-marker user CSS intact even if an old file has an unclosed `SYSTEM_GTK_CSS_START`.
- `resolve_system_icon_theme_name_prefers_colloid_grey_and_respects_override`: selects `Colloid-Grey-Dark` (dark) / `Colloid-Grey` (light) -> `Colloid-Dark`/`Colloid` -> `Papirus-Dark`/`Papirus` -> `Adwaita`, and returns explicit installed override verbatim.

- [ ] **Step 2: Run `cargo test -p solar-common` inside `localhost/blaze-f45-rust:latest` to verify tests fail**

Run: `podman run --rm -v /home/darkmorpheus/BlazeFedora:/ws:Z -v /tmp/blaze_cargo_cache:/cargo-cache:Z -e CARGO_HOME=/cargo-cache/cargo -e CARGO_TARGET_DIR=/cargo-cache/target localhost/blaze-f45-rust:latest bash -c 'cd /ws/solarui && cargo test -p solar-common'`
Expected: FAIL (compile error: missing fields/functions).

- [ ] **Step 3: Implement `BlazeAppearanceConfig` fields, CSS generators, icon resolver, and managed CSS block helper in `solar-common`**

- Add `sync_system_gtk: bool` (serde default `true`) and `icon_theme_override: String` (serde default `""`) to `BlazeAppearanceConfig` in `theme.rs` (and ensure `SolarConfig::effective_appearance` preserves both fields).
- Implement `resolve_system_icon_theme_name`, `generate_system_gtk4_libadwaita_css`, `generate_system_gtk3_css`, and `upsert_managed_css_block` in `theme.rs`, and re-export from `lib.rs`.
- Follow the spec's layered glass opacity math (`view_alpha = clamp(glass_alpha + 0.08, 0.72, 0.95)`, `popover_alpha = 0.96`), strictly Libadwaita-scoped selectors, and opaque media guard (`picture, video, .loupe-image-view`).

- [ ] **Step 4: Run `cargo test -p solar-common` to verify all tests pass**

Expected: PASS (31+ tests, 0 failures, 0 new warnings).

---

### Task 2: Niri Blur Rules, Flatpak Merger, Multi-Shell Safety, `sync-appearance` CLI & First-Party Provider Priority Hardening

**Files:**
- Modify: `blazeos_custom_apps/etc/solarui/niri.kdl:126-140`
- Modify: `blazeos_custom_apps/etc/skel/.config/solarui/niri.kdl:126-140`
- Modify: `solarui/crates/solar-shell/src/appearance_sync.rs`
- Modify: `solarui/crates/solar-shell/src/main.rs` (add `sync-appearance` command)
- Modify: `solarui/crates/solar-shell/src/we10x_profile.rs` (`default_installed_icon_theme` -> prefer `Colloid-Grey-Dark`/`Colloid-Grey`, keep `PreWe10xSnapshot` fields synced)
- Modify: `solarui/crates/solar-shell/src/wallpaper.rs` (re-apply `sync_system_appearance` after Caelestia/end4-pC hooks when `sync_system_gtk == true`)
- Modify: `solarui/crates/solar-session/src/main.rs` (`reconcile_gtk_icon_theme` prefer `Colloid-Grey-Dark` + run `solar-shell sync-appearance` once at session start)
- Modify: `solarui/crates/solar-shell/src/living_flow.rs:1036`, `snap_gui.rs:285`, `gamezone_gui.rs:1862`, `gui.rs:332`, `pixel_clock.rs:148`, `solarui/crates/blaze-akrep-ui/src/themes/solarui.rs:802` (raise priority to `STYLE_PROVIDER_PRIORITY_USER + 10`)

**Interfaces:**
- Consumes: Task 1 functions (`generate_system_gtk4_libadwaita_css`, `generate_system_gtk3_css`, `upsert_managed_css_block`, `resolve_system_icon_theme_name`)
- Produces:
  - `pub const EXCLUDED_BLUR_APP_ID_REGEX: &str`
  - `pub const TERMINAL_BLUR_APP_ID_REGEX: &str`
  - `pub fn upsert_gtk_settings_ini(raw_ini: &str, updates: &[(&str, &str)], conditional_font: Option<&str>) -> String`
  - `pub fn upsert_flatpak_global_overrides(raw_ini: &str) -> String`
  - `pub fn sync_system_appearance_in_home(home: &Path, cfg: &SolarConfig, run_external_cmds: bool)`
  - CLI command: `solar-shell sync-appearance`

- [ ] **Step 1: Write failing unit tests in `solar-shell/src/appearance_sync.rs`**

Add tests asserting:
- `managed_blur_block_covers_system_apps_terminals_and_explicit_exclusions`:
  - FrostedDark (`sync_system_gtk = true`, `Noctalia`): Rule 1 blurs `BLAZE_APPS_APP_ID_REGEX`, Rule 2 blurs desktop apps, Rule 3 blurs terminals, Rule 4 (LAST in block!) sets `blur false` on `EXCLUDED_BLUR_APP_ID_REGEX` (`org.gnome.Loupe`, `org.gnome.Showtime`, `firefox`, `solar-gamezone`, `steam_app_.*`, etc.).
  - Solid `AntigravityObsidian` (`glass_blur_enabled = true`, `Balanced`): Rule 1 & Rule 2 emit `blur false`, Rule 3 STILL keeps `blur true` on `kitty`/`Alacritty`/`foot`, Rule 4 emits `blur false` on exclusions.
  - `PerformanceProfile::Legacy`: ALL rules (including Rule 3 terminals!) emit `blur false` and no `blur { passes ... }` block.
  - `sync_system_gtk == false` on FrostedDark: Rule 1 blurs first-party apps, Rule 2 emits `blur false` on desktop system apps.
  - `ShellEngine::We10x`: `geometry-corner-radius 0` preserved, Rule 2 emits `blur false`.
- `upgraded_niri_kdl_with_old_unconditional_blur_is_overridden_by_managed_rules`: verifies passing legacy `niri.kdl` containing unconditional `blur true` still yields explicit `blur false` for exclusions and solid/Legacy desktop rules.
- `custom_niri_binary_validates_generated_kdl_across_all_modes`: validates FrostedDark, Solid Obsidian, Legacy, `sync_system_gtk == false`, and We10X outputs with `/ws/blazeos_custom_apps/usr/bin/niri validate`.
- `flatpak_global_overrides_merger_preserves_flatseal_sections_and_deduplicates`: tests existing `[Environment]`, `[Session Bus Policy]`, and `[Context] filesystems=home;;xdg-download;` — output keeps all other sections/entries intact, adds the 4 `:ro` entries once, and is idempotent on second call.
- `sync_system_appearance_in_home_respects_we10x_snapshot_and_sync_toggle`:
  - Normal mode (`sync_system_gtk = true`, FrostedDark): writes managed `gtk-{3,4}.0/gtk.css` preserving user CSS outside markers, updates `settings.ini` keeping `Moga-Cursor`, writes Flatpak overrides.
  - Toggle off (`sync_system_gtk = false`): strips managed CSS block from `gtk-{3,4}.0/gtk.css` while keeping user CSS and existing Flatpak overrides untouched.
  - `ShellEngine::We10x`: leaves live We10X `gtk-{3,4}.0/{settings.ini,gtk.css}` untouched (`gtk-icon-theme-name=We10X` intact) and updates `PreWe10xSnapshot` instead.

- [ ] **Step 2: Run `cargo test -p solar-shell appearance_sync` to verify tests fail**

Expected: FAIL (missing functions/rules).

- [ ] **Step 3: Implement Niri KDL updates, `appearance_sync.rs`, `solar-shell sync-appearance`, `solar-session`, `wallpaper.rs`, `we10x_profile.rs`, and `USER + 10` provider priorities**

- Remove unconditional `window-rule { background-effect { blur true; xray true; } }` from `blazeos_custom_apps/etc/solarui/niri.kdl` and `blazeos_custom_apps/etc/skel/.config/solarui/niri.kdl`.
- Implement 4-rule `apply_managed_blur_block`, `upsert_gtk_settings_ini`, `upsert_flatpak_global_overrides`, and `sync_system_appearance_in_home` in `appearance_sync.rs`.
- Wire `sync-appearance` subcommand in `solar-shell/src/main.rs` (running `sync_system_appearance` before GTK init).
- Update `solar-session/src/main.rs` (`reconcile_gtk_icon_theme` -> prefer `Colloid-Grey-Dark` -> `Colloid-Dark` -> `Papirus-Dark` -> `Adwaita`, and spawn `solar-shell sync-appearance` once before shell start).
- Update `we10x_profile.rs::default_installed_icon_theme()` to prefer `Colloid-Grey-Dark` -> `Colloid-Dark` -> `Papirus-Dark` -> `Adwaita`.
- Update `wallpaper.rs` so after Caelestia/end4-pC wallpaper hook, if `cfg.effective_appearance().sync_system_gtk`, re-apply `sync_system_appearance(&cfg)`.
- Raise `add_provider_for_display` priority to `STYLE_PROVIDER_PRIORITY_USER + 10` in `living_flow.rs`, `snap_gui.rs`, `gamezone_gui.rs`, `gui.rs`, `pixel_clock.rs`, and `blaze-akrep-ui/src/themes/solarui.rs`.

- [ ] **Step 4: Run Rust tests across all crates**

Run: `podman run --rm --privileged -v /home/darkmorpheus/BlazeFedora:/ws:Z -v /tmp/blaze_cargo_cache:/cargo-cache:Z -e CARGO_HOME=/cargo-cache/cargo -e CARGO_TARGET_DIR=/cargo-cache/target localhost/blaze-f45-rust:latest bash -c 'cd /ws/solarui && cargo test -p solar-common -p solar-shell -p solar-core -p solar-session -p blaze-akrep-ui'`
Expected: ALL PASS (0 failures, including real `niri validate`).

---

### Task 3: SolarUI Settings UI (`settings_gui.rs`) — System Apps & Icon Theme Controls

**Files:**
- Modify: `solarui/crates/solar-shell/src/settings_gui.rs`
- Test: `solarui/crates/solar-shell/src/settings_gui.rs` (`mod tests`)

**Interfaces:**
- Consumes: `BlazeAppearanceConfig::{sync_system_gtk, icon_theme_override}`, `appearance_sync::sync_system_appearance`
- Produces:
  - `pub fn list_installed_icon_themes_in_dirs(dirs: &[PathBuf]) -> Vec<String>` (excludes cursor-only themes like `Moga-Cursor`, `default`, `hicolor`, `locolor`)
  - Compact bilingual **Sistem Uygulamaları & İkonlar / System Apps & Icons** sub-row inside the **Görünüm & Sistem Teması** card.

- [ ] **Step 1: Write failing unit test `icon_theme_scanner_excludes_cursor_only_and_hicolor_themes` in `settings_gui.rs`**

Assert that a tempdir containing `Colloid-Grey-Dark` (has `Directories=apps/scalable,places/scalable`), `Moga-Cursor` (only `cursors/` or `Inherits=` with no `Directories=`), `default`, and `hicolor` returns ONLY `["Colloid-Grey-Dark"]`.

- [ ] **Step 2: Run `cargo test -p solar-shell icon_theme_scanner` to verify failure**

Expected: FAIL.

- [ ] **Step 3: Implement `list_installed_icon_themes_in_dirs` and add the compact System Apps & Icons controls inside `settings_gui.rs`**

- Add toggle switch for `sync_system_gtk` ("Sistem ve Flatpak uygulamalarına uygula" / "Apply to system & Flatpak apps").
- Add dropdown for `icon_theme_override` starting with `"Otomatik (Colloid-Grey)"` / `"Auto (Colloid-Grey)"` followed by installed non-cursor icon themes.
- Add concise subtle hint label: `"Açık GTK4/Flatpak pencereleri yeni CSS tokenlarını yeniden açılışta uygular."` / `"Already-open GTK4/Flatpak windows apply updated CSS tokens on reopen."`.
- Wire both controls to save `SolarConfig`, call `sync_system_appearance(&cfg)`, and refresh the live appearance preview canvas.

- [ ] **Step 4: Run `cargo test -p solar-shell` to verify pass**

Expected: PASS.

---

### Task 4: Post-Install OOBE (`blaze-setup`) Alignment & `/etc/skel` + GSettings Defaults

**Files:**
- Modify: `blazeos_custom_apps/usr/bin/blaze-setup:470-575`
- Modify: `blazeos_custom_apps/etc/skel/.config/gtk-3.0/settings.ini`
- Modify: `blazeos_custom_apps/etc/skel/.config/gtk-4.0/settings.ini`
- Create: `blazeos_custom_apps/etc/skel/.config/gtk-3.0/gtk.css`
- Create: `blazeos_custom_apps/etc/skel/.config/gtk-4.0/gtk.css`
- Create: `blazeos_custom_apps/etc/skel/.local/share/flatpak/overrides/global`
- Create: `blazeos_custom_apps/usr/share/glib-2.0/schemas/99_blazeos-appearance.gschema.override`
- Modify: `packaging/specs/solarui-config.spec` & `packaging/packages.json` & `packaging/ownership-manifest.yaml` (register new schema file)
- Test: `tests/test_audit_regressions.py`

**Interfaces:**
- Consumes: `solar-shell sync-appearance`, default `AntigravityObsidian` GTK4/GTK3 CSS output
- Produces: OOBE-safe Light/Dark initialization with zero `export GTK_THEME=` leak + ready-to-boot `/etc/skel` defaults.

- [ ] **Step 1: Inspect `blaze-setup` lines 460-575 and update OOBE appearance setup**

- Remove the `export GTK_THEME=...` append to `~/.bashrc` (and strip any stale `export GTK_THEME=` line if re-run).
- Select `Colloid-Grey` (Light) / `Colloid-Grey-Dark` (Dark) with fallback `Colloid`/`Papirus-Dark`/`Adwaita`, and `adw-gtk3`/`adw-gtk3-dark` with fallback `Adwaita`.
- Preserve `gtk-cursor-theme-name=Moga-Cursor`, `gtk-cursor-theme-size=32`, and `gtk-font-name=DM Sans 10` in `~/.config/gtk-{3,4}.0/settings.ini` and `/etc/dconf/db/local.d/00-blaze-theme`.
- Write `[appearance]` (`preset = "porcelain-light"` for Light else `"antigravity-obsidian"`, `configured = true`, `sync_system_gtk = true`) into `~/.config/solarui/config.toml` (merging cleanly with existing `[shell]` config) and invoke `sudo -u <username> HOME=<user_home> /usr/bin/solar-shell sync-appearance` (non-fatal).

- [ ] **Step 2: Write `/etc/skel` GTK4/GTK3 settings & CSS, Flatpak global override, and `99_blazeos-appearance.gschema.override`**

- Populate `/etc/skel/.config/gtk-{3,4}.0/settings.ini` with `Colloid-Grey-Dark`, `Moga-Cursor` (32), `DM Sans 10`, and `adw-gtk3-dark` (GTK3).
- Populate `/etc/skel/.config/gtk-{3,4}.0/gtk.css` with the exact delimited `AntigravityObsidian` managed CSS block produced by `solar-common`.
- Populate `/etc/skel/.local/share/flatpak/overrides/global` with `[Context]\nfilesystems=xdg-config/gtk-4.0:ro;xdg-config/gtk-3.0:ro;xdg-data/icons:ro;xdg-data/themes:ro;\n`.
- Create `/usr/share/glib-2.0/schemas/99_blazeos-appearance.gschema.override` with `color-scheme='prefer-dark'`, `icon-theme='Colloid-Grey-Dark'`, `gtk-theme='adw-gtk3-dark'`, `font-name='DM Sans 10'`.

- [ ] **Step 3: Syntax-check `blaze-setup` with `python3 -B -m py_compile`**

Expected: Exit code 0.

---

### Task 5: Standalone `blaze-icon-theme` (`Colloid-Grey` / `Colloid-Grey-Dark`) & Offline Fedora 45 `adw-gtk3-theme`

**Files:**
- Create: `blazeos_custom_apps/usr/share/icons/Colloid-Grey/` & `Colloid-Grey-Dark/` (installed via upstream `install.sh -t grey`)
- Create: `blazeos_custom_apps/usr/share/licenses/blaze-icon-theme/LICENSE`
- Create: `packaging/specs/blaze-icon-theme.spec`
- Create: `packages/adw-gtk3-theme-6.5-1.fc45.noarch.rpm` (verified against Fedora 45 official mirror)
- Modify: `packaging/packages.json`, `packaging/ownership-manifest.yaml`, `packaging/specs/solarui-config.spec`, `build_f45_final.sh`, `packages/README.md`, `SOURCES.md`

**Interfaces:**
- Produces: Signed `blaze-icon-theme-1.0.0-1.blaze.noarch.rpm` (<100 MiB) + offline SHA-256-verified `packages/adw-gtk3-theme-6.5-1.fc45.noarch.rpm`.

- [ ] **Step 1: Fetch pinned `vinceliuice/Colloid-icon-theme` (GPL-3.0) in a temporary directory and install ONLY `Colloid-Grey` + `Colloid-Grey-Dark`**

- Clone shallow pinned HEAD commit of `https://github.com/vinceliuice/Colloid-icon-theme`, record exact commit SHA in `SOURCES.md`.
- Run `./install.sh -d /home/darkmorpheus/BlazeFedora/blazeos_custom_apps/usr/share/icons -t grey` so ONLY `Colloid-Grey` and `Colloid-Grey-Dark` are generated (remove any `-Light` alias if not needed or verify exact generated directory names).
- Copy upstream `COPYING` / `LICENSE` to `blazeos_custom_apps/usr/share/licenses/blaze-icon-theme/LICENSE`.
- Clean up the temporary clone.

- [ ] **Step 2: Create `packaging/specs/blaze-icon-theme.spec` and wire into `packages.json` & `ownership-manifest.yaml`**

- Add intra-tree hardlink deduplication in `%install` (matching `solarui-config.spec`) and `gtk-update-icon-cache` in `%posttrans`.
- Add `blaze-icon-theme` entry to `packaging/packages.json` and `first-party-rpm` rules in `packaging/ownership-manifest.yaml`.
- Update `packaging/specs/solarui-config.spec` with `Requires: blaze-icon-theme`, `Recommends: adw-gtk3-theme`, and `/usr/share/glib-2.0/schemas/99_blazeos-appearance.gschema.override`.

- [ ] **Step 3: Download & vendor Fedora 45 `adw-gtk3-theme` RPM into `packages/` with SHA-256 check in `build_f45_final.sh`**

- Download `adw-gtk3-theme` inside `registry.fedoraproject.org/fedora:45` (`dnf download --destdir=/out adw-gtk3-theme`), compute SHA-256, copy into `packages/`, document in `packages/README.md`, and install offline with SHA-256 verification in `build_f45_final.sh` (also add `blaze-icon-theme` to `build_f45_final.sh` Blaze RPM install list if explicit).

- [ ] **Step 4: Run `PYTHONDONTWRITEBYTECODE=1 python3 -B packaging/check_ownership.py`**

Expected: 100% classified, exit code 0.

---

### Task 6: Release Builds, Audit Regressions, Signed RPMs & Live UEFI + Legacy BIOS QEMU Visual Verification

**Files:**
- Modify: `tests/test_audit_regressions.py` (add Phase 1 regression test)
- Modify: `packaging/specs/{solarui.spec,solarui-config.spec,blaze-akrep.spec,blaze-oobe.spec}` (bump Release + changelog)
- Stage stripped binaries: `blazeos_custom_apps/usr/bin/{solar-shell,solar-settings,solar-core,solar-session,akrep-ui}`

- [ ] **Step 1: Add Phase 1 audit regression test in `tests/test_audit_regressions.py`**

Verify:
- `generate_system_gtk4_libadwaita_css` exists and contains Libadwaita `@define-color` tokens with zero bare `window {` / `button {` rules
- First-party Rust GTK4 providers use `STYLE_PROVIDER_PRIORITY_USER + 10`
- `/etc/solarui/niri.kdl` no longer has the unconditional global blur rule and `appearance_sync.rs` contains `EXCLUDED_BLUR_APP_ID_REGEX`
- `blaze-setup` does NOT emit `export GTK_THEME=` and writes `[appearance]`
- `/etc/skel/.local/share/flatpak/overrides/global`, `/usr/share/icons/Colloid-Grey-Dark/index.theme`, `/usr/share/icons/Colloid-Grey/index.theme`, and `packages/adw-gtk3-theme-*.rpm` exist.

- [ ] **Step 2: Build stripped release binaries, sync `solar-settings`, verify zero `/home/<user>` path leaks, and run all Rust + Python tests**

Run inside `localhost/blaze-f45-rust:latest` (`--privileged`):
- `cargo test -p solar-common -p solar-shell -p solar-core -p solar-session -p blaze-akrep-ui`
- `cargo build --release -p solar-shell -p solar-core -p solar-session -p blaze-akrep-ui`
- Stage & strip `solar-shell`, copy identical `solar-settings`, stage `solar-core`, `solar-session`, `akrep-ui`, confirm `strings` has 0 `/home/` developer path leaks.
- Run `PYTHONDONTWRITEBYTECODE=1 python3 -B packaging/check_ownership.py` and `PYTHONDONTWRITEBYTECODE=1 python3 -B -m unittest tests.test_audit_regressions`.

- [ ] **Step 3: Build & EdDSA-sign all RPMs via `./packaging/build-rpms.sh` and verify `rpm -K` + `< 100 MiB`**

Expected: All RPMs including `blaze-icon-theme-1.0.0-1.blaze.noarch.rpm`, `solarui-5.05.1-16`, `solarui-config-5.05.1-9`, `blaze-akrep-1.0.0-5`, `blaze-oobe-5.05.1-3` pass `rpm -K` (`digests signatures OK`) and `%{OPENPGP:pgpsig}`, and every RPM file size is strictly `< 100 MiB`.

- [ ] **Step 4: Run Live KVM QEMU Verification (UEFI OVMF + Legacy BIOS) and visually inspect all screenshots**

Write and run a scratch QEMU harness (`verify_qemu_phase1_system_apps.py`) inside `localhost/blaze-f45-qemu:latest` that:
- Boots the live ISO in **UEFI OVMF** and **Legacy BIOS**
- Injects fresh signed Phase 1 RPMs + vendored `adw-gtk3-theme` RPM over HTTP
- Runs `solar-shell sync-appearance` and launches **Nautilus (Dosyalar)**, **GNOME Weather (Hava Durumu)**, **SolarUI Ayarları**, and **Akrep** across:
  1. **Frosted Dark** (UEFI): real Niri GPU Kawase blur behind Nautilus sidebar/headerbar + neutral `Colloid-Grey-Dark` folders + crisp Weather + zero collision on Akrep
  2. **Porcelain Light** (UEFI): crisp Better-UI Light Nautilus + `Colloid-Grey` light icons + Weather
  3. **Frosted Light** (UEFI): bright frosted glass Nautilus + SolarUI Ayarları showing the new System Apps & Icons controls
  4. **Legacy BIOS**: live desktop + frosted Nautilus + Weather verified with zero SDDM fallback
- Visually inspect EVERY screenshot with `read_file`; fix any visual imperfection and re-verify before declaring Phase 1 100% complete!
