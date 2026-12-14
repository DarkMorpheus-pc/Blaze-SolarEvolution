# Pixel-Inspired Lock Screen & SDDM Clock Styles Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver 6 Material You Pixel-inspired lock screen and SDDM clock styles (`classic`, `dynamic`, `small`, `overlap`, `inflate`, `puff`) plus optional validated local custom font override across Pixie SDDM, unified `blaze-lock`, `ii-p3drovfx`, `end4-pC`, `Caelestia`, and `Noctalia` (Option A delegation), managed via interactive visual preview cards in SolarUI Settings.

**Architecture:** One pure-Qt6 canonical QML component (`/usr/share/blazeos/clock-styles/BlazeClockFace.qml`) using bundled SIL OFL 1.1 fonts (`Google Sans Flex`, `Cherry Bomb One`, `DynaPuff`) powers SDDM and all QML shell lock screens without `Qt5Compat` dependencies. Desktop lock settings persist in `SolarConfig` and mirror atomically to `$XDG_STATE_HOME/solar/lock_clock.json` for zero-restart live updates across running Quickshell daemons, while SDDM settings persist in `/usr/share/sddm/themes/pixie/theme.conf.user` via a single-`pkexec` hardened `blazeos-sddm-customize` invocation.

**Tech Stack:** Qt6 QML (`QtQuick`, `QtQuick.Effects`), Rust (`solar-common`, `solar-shell`, GTK4 + Cairo), Python 3 (`blazeos-sddm-customize`), RPM specs (`solarui-config`, `solarui`, `solarui-shells`).

**Spec:** `docs/superpowers/specs/2026-12-14-pixel-lock-clock-styles-design.md`

## Global Constraints

- Only 100% SIL OFL 1.1 fonts may be distributed in BlazeOS (`GoogleSansFlex.ttf`, `CherryBombOne.ttf`, `DynaPuff.ttf` with matching `OFL-*.txt` files in `/usr/share/fonts/blazeos/`); never bundle proprietary Google Pixel APK/vendor blobs.
- Zero hardcoded `/home/<user>` paths anywhere in Rust, Python, QML, or RPM specs.
- `BlazeClockFace.qml` MUST use `pragma ComponentBehavior: Bound`, import ONLY `QtQuick` and `QtQuick.Effects` (zero `Qt5Compat.GraphicalEffects`, zero `Quickshell.*`), and work identically in `sddm-greeter-qt6` and `quickshell`.
- No new passwordless Polkit rules; SDDM writes stay behind `tr.com.blazeos.SddmCustomize.apply` (`auth_admin_keep`).
- Custom font imports MUST enforce component-wise `O_NOFOLLOW`, ownership check (for user paths), TrueType/OpenType magic bytes (`\x00\x01\x00\x00`, `OTTO`, `true`, `ttcf`), `<= 16 MiB` size limit, and atomic copy into managed storage.
- Zero stub UI controls (`() => {}`, `TODO`, fake delays) and zero emojis in docs, specs, or commit messages.
- Native Quickshell lock screens (`Caelestia`, `ii-p3drovfx`, `end4-pC`) keep their own 12h/24h setting; `blaze-lock` follows system Date & Time (`org.gnome.desktop.interface clock-format`); SDDM Pixie keeps `use24HourClock`.

## Review Focus

- **Corrupt / missing / symlink-escaped custom font path:** A user picks a symlink pointing to `/etc/shadow`, a renamed `.png`, or later deletes the original file in `~/Downloads` -> validator rejects symlinks/bad magic bytes cleanly; once imported, lock/SDDM reads its managed copy and falls back to bundled OFL fonts if the managed file is ever unreadable.
- **Malformed or missing `lock_clock.json`:** On first boot or after truncated write, QML shells must never crash or show a blank clock -> every QML reader safely parses JSON inside `try/catch` and defaults to `"classic"`.
- **12-hour vs 24-hour boundary hours (`00:05`, `12:00`, `23:59`):** 12h conversion must map `00` -> `12` (`AM`) and `13` -> `01` (`PM`) without showing `00` or clipping `AM`/`PM` pills on `small` or `Caelestia` compact cards.
- **SDDM `small` mode vs login transition (`loginState.visible`):** Switching from lock view to password card (and pressing `Escape` back) must hide/restore the clock cleanly without leaving overlapping date text or stealing keyboard focus from `passwordField`.
- **Upgraded `dnf` users with existing `~/.config/quickshell/caelestia`:** `CaelestiaProvider::sync_updated_user_files` must bump `SYNC_STAMP` and include `modules/lock/center/Clock.qml` so upgraded users actually receive the new clock styles rather than stale cached QML.

---

### Task 1: Bundled SIL OFL 1.1 Fonts & Shared Pure-Qt6 `BlazeClockFace.qml`

**Files:**
- Create: `blazeos_custom_apps/usr/share/fonts/blazeos/GoogleSansFlex.ttf` (copied from `solarui/vendor/caelestia-shell/assets/google-sans-flex/GoogleSansFlex-VariableFont_GRAD,ROND,opsz,slnt,wdth,wght.ttf`)
- Create: `blazeos_custom_apps/usr/share/fonts/blazeos/OFL-GoogleSansFlex.txt` (copied from `solarui/vendor/caelestia-shell/assets/google-sans-flex/LICENSE`)
- Create: `blazeos_custom_apps/usr/share/fonts/blazeos/CherryBombOne.ttf` + `OFL-CherryBombOne.txt` (downloaded from official `google/fonts` `ofl/cherrybombone`)
- Create: `blazeos_custom_apps/usr/share/fonts/blazeos/DynaPuff.ttf` + `OFL-DynaPuff.txt` (downloaded from official `google/fonts` `ofl/dynapuff/DynaPuff[wdth,wght].ttf`)
- Create: `blazeos_custom_apps/usr/share/blazeos/clock-styles/qmldir`
- Create: `blazeos_custom_apps/usr/share/blazeos/clock-styles/BlazeClockFace.qml`
- Test: `tests/test_pixel_clock_styles.py`

**Interfaces:**
- Consumes: `/usr/share/fonts/blazeos/{GoogleSansFlex,CherryBombOne,DynaPuff}.ttf`
- Produces: QML module `BlazeClockFace` at `/usr/share/blazeos/clock-styles/BlazeClockFace.qml` with properties:
  - `clockStyle: string` (`"classic" | "dynamic" | "small" | "overlap" | "inflate" | "puff"`)
  - `hoursText: string`, `minutesText: string`, `amPmText: string`
  - `accentColor: color`, `aodMode: bool`, `pixelScale: real`
  - `customFontPath: string`, `fallbackFontFamily: string`

- [ ] **Step 1: Write failing asset & QML contract test `tests/test_pixel_clock_styles.py`**

Create `tests/test_pixel_clock_styles.py` asserting:
1. All 3 TTF files exist under `blazeos_custom_apps/usr/share/fonts/blazeos/`, start with valid TrueType/OpenType magic (`\x00\x01\x00\x00` or `OTTO`), and each has a non-empty `OFL-*.txt` containing `SIL OPEN FONT LICENSE`.
2. `blazeos_custom_apps/usr/share/blazeos/clock-styles/qmldir` exports `BlazeClockFace 1.0 BlazeClockFace.qml`.
3. `BlazeClockFace.qml` contains `pragma ComponentBehavior: Bound`, imports ONLY `QtQuick` and `QtQuick.Effects`, forbids `Qt5Compat`, `Quickshell`, and `/home/`, handles all 6 styles (`classic`, `dynamic`, `small`, `overlap`, `inflate`, `puff`), and includes `FontLoader` fallback logic for `customFontPath`.
4. If `qml` / `qml6` / `quickshell` is available on host, instantiate `BlazeClockFace` in offscreen Qt6 mode across all 6 styles, `aodMode: true`, and an invalid `customFontPath: "/nonexistent/font.ttf"`, asserting exit code 0 and zero QML errors.

- [ ] **Step 2: Run test to verify it fails**

Run: `python3 -m unittest tests/test_pixel_clock_styles.py -v`
Expected: FAIL (missing fonts and `BlazeClockFace.qml`).

- [ ] **Step 3: Populate SIL OFL fonts and author `qmldir` + `BlazeClockFace.qml`**

1. Copy `GoogleSansFlex` TTF + `LICENSE` from `solarui/vendor/caelestia-shell/assets/google-sans-flex/`.
2. Download official `CherryBombOne-Regular.ttf`, `DynaPuff[wdth,wght].ttf`, and both `OFL.txt` files from `https://raw.githubusercontent.com/google/fonts/main/ofl/...`, verifying HTTP 200 and TrueType magic bytes.
3. Write `qmldir`:
   ```text
   BlazeClockFace 1.0 BlazeClockFace.qml
   ```
4. Implement `BlazeClockFace.qml`:
   - Resolve font directory dynamically via `Qt.resolvedUrl("../../fonts/blazeos/")` with fallback to `file:///usr/share/fonts/blazeos/` so it works both from an installed OS and from a repo checkout test.
   - Compute Material You tonal shades from `accentColor` (`Qt.hsva` clamping saturation/value safely for monochrome/dark/bright wallpapers, plus AOD desaturated dimmed mode when `aodMode` is `true`).
   - Implement reusable `OutlinedDigit` sub-component (16-angle radial stroke ring behind fill, `layer.enabled: true` so it caches cleanly between minute ticks) for `inflate` (`Cherry Bomb One`, 4-tone fills + alternating light/dark thick outlines, rotations `-6°, +6°, -4°, +7°`) and `puff` (`DynaPuff` with `variableAxes: ({ "wght": 700, "wdth": 100 })`, 4-tone fills + contrasting outlines, rotations `-5°, +5°, -3°, +6°`).
   - Implement `overlap` via 4 stacked `Google Sans Flex` (`wght: 1000, ROND: 100, wdth: 108`) layers where layers `d0`, `d1`, `d2` apply pure Qt6 `MultiEffect { maskEnabled: true; maskInverted: true; maskThresholdMin: 0.45; maskSpreadAtMin: 0.15 }` against radial-offset upper-digit mask sources (`layer.enabled: true`).
   - Implement `dynamic` (2×2 stacked `Google Sans Flex` `wght: 1000, ROND: 35, wdth: 110`, diagonal two-tone shades, tilts `-5°, +4°, +4°, -5°`, subtle `MultiEffect` shadow) and `small` (compact horizontal `HH:MM` with gentle alternating tilts `-3°, +3°` and optional `amPmText` pill).
   - When `customFontPath` is non-empty and its `FontLoader.status === FontLoader.Ready`, override the typeface on `dynamic`, `small`, `overlap`, `inflate`, and `puff` (keeping `classic` untouched).

- [ ] **Step 4: Run test to verify it passes**

Run: `python3 -m unittest tests/test_pixel_clock_styles.py -v`
Expected: PASS (all checks green, 0 QML errors).

---

### Task 2: Hardened `blazeos-sddm-customize` & Pixie SDDM Integration

**Files:**
- Modify: `blazeos_custom_apps/usr/libexec/blazeos-sddm-customize:20-328`
- Modify: `blazeos_custom_apps/usr/share/sddm/themes/pixie/theme.conf:1-14`
- Modify: `blazeos_custom_apps/usr/share/sddm/themes/pixie/Main.qml:1-385`
- Test: `tests/test_sddm_clock_customize.py`

**Interfaces:**
- Consumes: `/usr/share/blazeos/clock-styles/BlazeClockFace.qml`
- Produces:
  - CLI options on `/usr/libexec/blazeos-sddm-customize --set-options`: `--clock-style {classic,dynamic,small,overlap,inflate,puff}`, `--set-clock-font <PATH>`, `--reset-clock-font` (combinable in one `pkexec` call alongside `--clock-24h`, `--auto-color`, `--accent-hex`, `--cursor-theme`, `--cursor-size`)
  - Keys in `/usr/share/sddm/themes/pixie/theme.conf` & `theme.conf.user`: `clockStyle`, `customClockFont`

- [ ] **Step 1: Write failing Python tests `tests/test_sddm_clock_customize.py`**

Import `blazeos-sddm-customize` via `importlib` (monkeypatching directory constants to a `tempfile.TemporaryDirectory`) and assert:
1. `--set-options --clock-style inflate --clock-24h true` writes `clockStyle=inflate` and `use24HourClock=true` to `theme.conf.user` while preserving `background=`.
2. Invalid `--clock-style bogus` exits non-zero.
3. `--set-options --clock-style puff --set-clock-font <valid_ttf>` validates TrueType magic bytes (`\x00\x01\x00\x00` and `OTTO`), copies atomically to `<sddm_state>/custom-clock-font.ttf` (`0644`), and writes `customClockFont=...` in one call.
4. `--set-clock-font` rejects: (a) a symlink anywhere in the path (`O_NOFOLLOW` failure), (b) non-font PNG/text bytes, (c) file > 16 MiB, (d) file owned by a different non-root UID when `PKEXEC_UID` is set (unless under `/usr/share/fonts`).
5. `--reset-clock-font` deletes `<sddm_state>/custom-clock-font.*` and clears `customClockFont=`.
6. Static check on `pixie/Main.qml`: handles all 6 styles, hides clock cleanly when `loginState.visible`, handles 12h `00` -> `12` conversion, positions `small` mode + `dateText` cleanly in top-left without duplicate dates.

- [ ] **Step 2: Run test to verify it fails**

Run: `python3 -m unittest tests/test_sddm_clock_customize.py -v`
Expected: FAIL (`--clock-style` / font validator not implemented).

- [ ] **Step 3: Implement font validator & CLI options in `blazeos-sddm-customize`, update `theme.conf` and `pixie/Main.qml`**

1. In `blazeos-sddm-customize`:
   - Add `MAX_FONT_BYTES = 16 * 1024 * 1024`, `VALID_CLOCK_STYLES = ("classic", "dynamic", "small", "overlap", "inflate", "puff")`.
   - Implement `open_regular_nofollow(path_str: str, allowed_roots: list[Path], expected_uid: int | None) -> tuple[bytes, str]` that walks every path component with `os.open(..., os.O_RDONLY | os.O_NOFOLLOW | os.O_CLOEXEC)` from `/` (never calling `resolve()`), verifies regular file (`S_ISREG`), size `1..=MAX_FONT_BYTES`, UID ownership when inside user home (or root-owned inside `/usr/share/fonts`), and magic header (`\x00\x01\x00\x00`, `OTTO`, `true`, `ttcf` -> returns `.otf` for `OTTO`, `.ttf` otherwise).
   - Support `--clock-style`, `--set-clock-font`, `--reset-clock-font` both inside `--set-options` (single `pkexec` call!) and keep existing `ordered_keys` updated with `"clockStyle"` and `"customClockFont"`.
2. In `pixie/theme.conf`, add defaults `clockStyle=classic` and `customClockFont=`.
3. In `pixie/Main.qml`:
   - Import `"/usr/share/blazeos/clock-styles"`.
   - Normalize `readonly property string activeClockStyle` against the 6 allowed values (fallback `"classic"`).
   - Keep existing `Clock { id: mainClock }` for `dateStr` & `"classic"` mode (`visible: activeClockStyle === "classic"`).
   - Render `BlazeClockFace { id: pixelClock }` when `activeClockStyle !== "classic"`:
     - Compute 24h / 12h hours (`0` -> `12` in 12h mode!), minutes, and `amPmText` cleanly.
     - When `activeClockStyle === "small"`: anchor `pixelClock` at top-left (`topMargin: 56, leftMargin: 60`) and position `dateText` directly below `pixelClock` (`anchors.top: pixelClock.bottom; anchors.topMargin: 10`), hiding the duplicate top-left `dateText` when `loginState.visible`.
     - When `activeClockStyle` is `dynamic`, `overlap`, `inflate`, or `puff`: center `pixelClock` in `lockState` (`pixelScale: Math.max(0.75, Math.min(1.25, container.height / 1080.0))`) and keep top-left `dateText` as before.

- [ ] **Step 4: Run test to verify it passes**

Run: `python3 -m unittest tests/test_sddm_clock_customize.py -v`
Expected: PASS.

---

### Task 3: `solar-common` Config, Managed User Font Import & Live `lock_clock.json` Mirror

**Files:**
- Create: `solarui/crates/solar-common/src/lock_clock.rs`
- Modify: `solarui/crates/solar-common/src/lib.rs` (export `pub mod lock_clock;`)
- Modify: `solarui/crates/solar-common/src/config.rs:39-69, 515-560`
- Modify: `solarui/crates/solar-shell/src/system_settings_tabs.rs:2030-2055`

**Interfaces:**
- Produces (in `solar_common::lock_clock`):
  - `pub const VALID_LOCK_CLOCK_STYLES: &[&str] = &["classic", "dynamic", "small", "overlap", "inflate", "puff"];`
  - `pub fn normalize_clock_style(raw: &str) -> &'static str`
  - `pub fn validate_and_install_user_clock_font(src: &Path, state_dir: &Path, home_dir: &Path) -> anyhow::Result<PathBuf>`
  - `pub fn remove_user_clock_font(state_dir: &Path) -> anyhow::Result<()>`
  - `pub fn read_system_clock_use_24h() -> bool`
  - `pub fn write_lock_clock_state(cfg: &SolarConfig, use_24h_override: Option<bool>) -> anyhow::Result<PathBuf>`
  - `pub fn lock_clock_state_path() -> PathBuf`
- Produces (in `solar_common::config::LockConfig`):
  - `pub clock_style: String` (default `"classic"`)
  - `pub clock_custom_font: String` (default `""`)

- [ ] **Step 1: Write failing Rust unit tests in `solarui/crates/solar-common/src/lock_clock.rs`**

Add `#[cfg(test)] mod tests` asserting:
1. `normalize_clock_style` accepts all 6 styles case-insensitively and maps unknown/empty strings to `"classic"`.
2. `validate_and_install_user_clock_font` copies valid TTF (`\x00\x01\x00\x00`) and OTF (`OTTO`) files from `<tmp_home>` into `<state_dir>/custom-clock-font.{ttf,otf}`, replacing any stale extension.
3. `validate_and_install_user_clock_font` rejects: symlinks (including parent-dir symlink traversal), non-font magic bytes, empty files, files > 16 MiB, and paths outside `<home_dir>` and `/usr/share/fonts`.
4. `write_lock_clock_state_to_path` writes valid JSON containing `style`, `use24h`, `customFont` atomically, and `LockConfig` deserializes legacy TOML without `clock_style`/`clock_custom_font` cleanly with defaults `"classic"` and `""`.

- [ ] **Step 2: Run tests to verify failure**

Run: `podman run --rm -v "$PWD":/work -w /work/solarui localhost/blaze-f45-rust:latest cargo test --offline -p solar-common lock_clock`
Expected: FAIL (module not yet created).

- [ ] **Step 3: Implement `lock_clock.rs`, extend `LockConfig`, hook `SolarConfig::save` & Date/Time toggle**

1. Implement `lock_clock.rs` with component-wise `O_NOFOLLOW` open (`nix`/`libc` `openat` with `O_RDONLY | O_NOFOLLOW | O_CLOEXEC`), magic byte inspection, 16 MiB limit, atomic write via `crate::persistence::atomic_write`, and `gsettings get org.gnome.desktop.interface clock-format` query (`"12h"` -> `false`, default `true`).
2. Add `clock_style` and `clock_custom_font` to `LockConfig` in `config.rs`, and call `let _ = crate::lock_clock::write_lock_clock_state(self, None);` inside `SolarConfig::save()` (after writing `config.toml`).
3. In `system_settings_tabs.rs` where `gsettings set org.gnome.desktop.interface clock-format` runs, call `let _ = solar_common::lock_clock::write_lock_clock_state(&SolarConfig::load(), Some(mode != "12h"));` so `blaze-lock` immediately tracks Date & Time 12h/24h changes.

- [ ] **Step 4: Run tests to verify they pass**

Run: `podman run --rm -v "$PWD":/work -w /work/solarui localhost/blaze-f45-rust:latest cargo test --offline -p solar-common`
Expected: All `solar-common` tests PASS.

---

### Task 4: Noctalia Option A Routing (`lock_manager.rs`) & Unified `blaze-lock` Integration

**Files:**
- Modify: `solarui/crates/solar-shell/src/lock_manager.rs:34-200, 240-313`
- Modify: `blazeos_custom_apps/usr/share/quickshell/blaze-lock/shell.qml:1-200`

**Interfaces:**
- Consumes: `solar_common::lock_clock::{normalize_clock_style, read_system_clock_use_24h, write_lock_clock_state}`, `/usr/share/blazeos/clock-styles/BlazeClockFace.qml`
- Produces:
  - `resolve_lock_plan(engine: ShellEngine, style: &str, clock_style: &str, is_live_iso: bool) -> Vec<LockStrategy>`
  - `blaze-lock` env vars: `SOLAR_LOCK_CLOCK_STYLE`, `SOLAR_LOCK_CLOCK_24H`, `SOLAR_LOCK_CUSTOM_FONT`

- [ ] **Step 1: Write failing Rust unit tests in `lock_manager.rs`**

Update/add tests in `lock_manager.rs` asserting:
1. `resolve_lock_plan(ShellEngine::Noctalia, "auto", "classic", false)` -> `[NoctaliaNative, BlazeLock, ExternalFallback]`.
2. `resolve_lock_plan(ShellEngine::Noctalia, "auto", "inflate", false)` -> `[BlazeLock, ExternalFallback]` (Option A delegation).
3. `resolve_lock_plan(ShellEngine::Noctalia, "native", "inflate", false)` -> `[NoctaliaNative, BlazeLock, ExternalFallback]` (explicit native preference preserved).
4. `resolve_lock_plan(ShellEngine::Caelestia, "auto", "overlap", false)` -> `[CaelestiaNative, BlazeLock, ExternalFallback]` (QML shells stay native!).
5. `build_blaze_lock_cmd(&cfg)` passes `SOLAR_LOCK_CLOCK_STYLE`, `SOLAR_LOCK_CLOCK_24H`, and `SOLAR_LOCK_CUSTOM_FONT` alongside cleaned Qt env vars.

- [ ] **Step 2: Run test to verify failure**

Run: `podman run --rm -v "$PWD":/work -w /work/solarui localhost/blaze-f45-rust:latest cargo test --offline -p solar-shell lock_manager::`
Expected: FAIL (signature mismatch / missing env vars).

- [ ] **Step 3: Update `lock_manager.rs` and `blaze-lock/shell.qml`**

1. Update `resolve_lock_plan`, `execute_lock`, and `build_blaze_lock_cmd` in `lock_manager.rs` (also call `let _ = solar_common::lock_clock::write_lock_clock_state(&cfg, None);` inside `execute_lock`).
2. Update `blazeos_custom_apps/usr/share/quickshell/blaze-lock/shell.qml`:
   - Import `"/usr/share/blazeos/clock-styles"`.
   - Read `SOLAR_LOCK_CLOCK_STYLE`, `SOLAR_LOCK_CLOCK_24H`, `SOLAR_LOCK_CUSTOM_FONT` AND watch `$XDG_STATE_HOME/solar/lock_clock.json` (fallback `$HOME/.local/state/solar/lock_clock.json`) via `FileView { watchChanges: true }` wrapped in `try/catch`.
   - Compute 12h/24h `hoursText`, `minutesText`, `amPmText` cleanly (handling midnight `0 -> 12` in 12h mode).
   - Render existing 76px `Text` when `clockStyle === "classic"`, or `BlazeClockFace` (`accentColor: root.accentHex`, `aodMode: root.aodEnabled`, `pixelScale: clockStyle === "small" ? 0.95 : 0.78`) above the date + glass PAM auth card when non-classic.

- [ ] **Step 4: Run tests to verify pass**

Run: `podman run --rm -v "$PWD":/work -w /work/solarui localhost/blaze-f45-rust:latest cargo test --offline -p solar-shell lock_manager::`
Expected: PASS.

---

### Task 5: Native QML Lock Screen Integrations (`ii-p3drovfx`, `end4-pC`, `Caelestia`)

**Files:**
- Modify: `solarui/vendor/ii-p3drovfx/modules/common/panels/lock/LockScreen.qml:1-125` (mirror to `blazeos_custom_apps/usr/share/quickshell/ii-p3drovfx/modules/common/panels/lock/LockScreen.qml`)
- Modify: `solarui/vendor/end4-pC/modules/ii/lock/LockSurface.qml:1-155` (mirror to `blazeos_custom_apps/usr/share/quickshell/end4-pC/modules/ii/lock/LockSurface.qml`)
- Modify: `solarui/vendor/caelestia-shell/modules/lock/center/Clock.qml:1-93` (mirror to `blazeos_custom_apps/etc/skel/.config/quickshell/caelestia/modules/lock/center/Clock.qml`)
- Modify: `solarui/crates/solar-shell/src/providers/caelestia.rs:109-175`
- Test: `tests/test_pixel_clock_styles.py` (extend with multi-shell QML contract & sync checks)

**Interfaces:**
- Consumes: `/usr/share/blazeos/clock-styles/BlazeClockFace.qml` + `$XDG_STATE_HOME/solar/lock_clock.json`
- Produces: Live-reloading Pixel clock rendering inside `ii-p3drovfx`, `end4-pC`, and `Caelestia` lock surfaces while preserving each shell's native 12h/24h setting and fallback `classic` appearance.

- [ ] **Step 1: Add failing static + Rust tests covering all 3 shells and Caelestia user-file sync**

1. Extend `tests/test_pixel_clock_styles.py` to assert `ii-p3drovfx/modules/common/panels/lock/LockScreen.qml`, `end4-pC/modules/ii/lock/LockSurface.qml`, and `caelestia-shell/modules/lock/center/Clock.qml` each import `/usr/share/blazeos/clock-styles`, watch `lock_clock.json` safely with `try/catch`, preserve `"classic"` fallback, and contain zero `/home/` paths.
2. Add a Rust unit test in `caelestia.rs` verifying `sync_updated_user_files` copies `modules/lock/center/Clock.qml` and writes the `.blaze-sync-5101-r1` stamp.

- [ ] **Step 2: Run tests to verify failure**

Run: `python3 -m unittest tests/test_pixel_clock_styles.py -v`
Expected: FAIL (shells not yet wired).

- [ ] **Step 3: Wire `BlazeClockFace` into `ii-p3drovfx`, `end4-pC`, `Caelestia`, and bump Caelestia sync stamp**

1. **`ii-p3drovfx` (`LockScreen.qml`):** Import `"/usr/share/blazeos/clock-styles"`, add `FileView` reading `lock_clock.json`, parse `DateTime.time` (honoring `ii-p3drovfx`'s own 12h/24h setting including optional AM/PM suffix), show `BlazeClockFace` (`accentColor: Appearance.colors.colPrimary`, `aodMode: niriLockBackdrop.isAod`) when `style !== "classic"` and keep original `DateTime.time` `Text` when `"classic"`.
2. **`end4-pC` (`LockSurface.qml`):** Import `"/usr/share/blazeos/clock-styles"`, add `FileView` reading `lock_clock.json` inside the Niri backdrop loader, render upper-center `BlazeClockFace` (for non-classic styles, `accentColor: Appearance.m3colors.m3primary`) or clean white `DateTime.time` (for classic) + date line well above `mainIsland` password toolbar.
3. **`Caelestia` (`modules/lock/center/Clock.qml`):** Import `"/usr/share/blazeos/clock-styles"` and `Quickshell.Io`, watch `lock_clock.json`; when `style === "classic"`, render existing `hours`/`minutes`/AM-PM layout untouched; when non-classic, hide classic `StyledText` items and show `BlazeClockFace` (`hoursText: Time.hourStr`, `minutesText: Time.minuteStr`, `amPmText: GlobalConfig.services.useTwelveHourClock ? Time.amPmStr : ""`, `accentColor: Colours.palette.m3primary`, `pixelScale: (style === "small" ? 0.72 : 0.48) * root.centerScale`) sizing `implicitWidth`/`implicitHeight` dynamically so `Center.qml` never clips `ProfilePic` or `PasswordInput`.
4. **`caelestia.rs`:** Bump `SYNC_STAMP` to `".blaze-sync-5101-r1"`, stamp content `"5.10.1-r1\n"`, and add `"modules/lock/center/Clock.qml"` to `UPDATED_REL_FILES`.

- [ ] **Step 4: Run tests to verify pass**

Run:
- `python3 -m unittest tests/test_pixel_clock_styles.py -v`
- `podman run --rm -v "$PWD":/work -w /work/solarui localhost/blaze-f45-rust:latest cargo test --offline -p solar-shell providers::caelestia::`
Expected: PASS.

---

### Task 6: SolarUI Settings Interactive Visual Preview Picker (`clock_preview_ui.rs` & `settings_gui.rs`)

**Files:**
- Create: `solarui/crates/solar-shell/src/clock_preview_ui.rs`
- Modify: `solarui/crates/solar-shell/src/main.rs` (declare `pub mod clock_preview_ui;`)
- Modify: `solarui/crates/solar-shell/src/settings_gui.rs:3570-3695, 8330-8405, 9130-9350`

**Interfaces:**
- Consumes: `solar_common::lock_clock::*`, `run_sddm_customize_async`
- Produces:
  - `ClockStylePicker` widget helper in `clock_preview_ui.rs`: renders 6 interactive Cairo `DrawingArea` style cards (`Klasik`, `Dynamic 2×2`, `Small Yatay`, `Number Overlap`, `Inflate Balonlu`, `Puff (DynaPuff)`), tracks active selection, fires `on_select` callback with exact style ID.
  - Extended `SddmThemeState` with `clock_style: String` and `custom_clock_font: String`.

- [ ] **Step 1: Write failing Rust unit tests in `clock_preview_ui.rs` and `settings_gui.rs`**

Assert:
1. `CLOCK_STYLE_OPTIONS` exposes exactly 6 items in order (`classic`, `dynamic`, `small`, `overlap`, `inflate`, `puff`) with non-empty TR/EN labels and descriptions.
2. `parse_sddm_kv_text` + `sddm_clock_fields_from_kv` reads `clockStyle` and `customClockFont` accurately and normalizes unknown `clockStyle` values to `"classic"`.
3. `build_sddm_options_args` produces a single `--set-options` argument vector containing `--clock-style`, `--clock-24h`, `--auto-color`, `--cursor-theme`, `--cursor-size`, plus `--set-clock-font <path>` or `--reset-clock-font` when requested.

- [ ] **Step 2: Run tests to verify failure**

Run: `podman run --rm -v "$PWD":/work -w /work/solarui localhost/blaze-f45-rust:latest cargo test --offline -p solar-shell clock_preview`
Expected: FAIL (module not yet created).

- [ ] **Step 3: Implement `clock_preview_ui.rs` and integrate into Lock Screen & SDDM tabs in `settings_gui.rs`**

1. Build `clock_preview_ui.rs`:
   - 2×3 responsive `gtk4::FlowBox` / `Grid` of selectable cards, each containing a `gtk4::DrawingArea` (136×88 px) that draws an authentic mini preview of that style (2×2 tilted two-tone for `dynamic`, compact top-left `17:39` + date bar for `small`, overlapping die-cut stroke for `overlap`, 4-tone thick-outlined rounded bubbles for `inflate` & `puff`, clean centered stack for `classic`) in the user's accent color, with active highlight border and TR/EN caption.
2. Wire into **Kilit Ekranı & Super+L** (`settings_gui.rs`):
   - Embed `ClockStylePicker` initialized to `cfg.lock.clock_style`; clicking any card updates `SolarConfig.lock.clock_style` + `lock_clock.json` immediately and pulses `FluidCloud`.
   - Add **"Özel yerel font (.ttf / .otf) seç"** (`FileDialog` opening `$HOME/.local/share/fonts` if present, validating & copying via `validate_and_install_user_clock_font`), **"Varsayılan fonta dön"** (`remove_user_clock_font`), and **"SDDM giriş ekranına da uygula"** button invoking a single `pkexec blazeos-sddm-customize --set-options --clock-style <style> [--set-clock-font <path> | --reset-clock-font]`.
3. Wire into **SDDM Özelleştirme -> Saat, renk ve imleç ayarları** (`settings_gui.rs`):
   - Extend `SddmThemeState` with `clock_style` and `custom_clock_font`.
   - Embed `ClockStylePicker`, custom SDDM font picker + reset toggle, and checkbox **"Kaydederken masaüstü kilit ekranlarına da uygula"** (active by default).
   - On **"SDDM ayarlarını kaydet"**, invoke a single `run_sddm_customize_async(build_sddm_options_args(...))` and on `Ok(())`, if sync checkbox is active, mirror `clock_style` and `clock_custom_font` into `SolarConfig` + `lock_clock.json` cleanly.

- [ ] **Step 4: Run Rust tests & release build verification**

Run: `podman run --rm -v "$PWD":/work -w /work/solarui localhost/blaze-f45-rust:latest cargo test --offline -p solar-shell`
Expected: Compile clean, all unit tests PASS.

---

### Task 7: RPM Packaging Ownership, Full Test Suite & Fresh `trust-reviewer` Audit

**Files:**
- Modify: `packaging/specs/solarui-config.spec:145-190`
- Modify: `packaging/ownership-manifest.yaml:685-720`
- Modify: `packaging/packages.json:270-305`

**Interfaces:**
- Consumes: All files created/modified in Tasks 1–6
- Produces: Clean RPM ownership for `/usr/share/blazeos/clock-styles` and `/usr/share/fonts/blazeos/{GoogleSansFlex,CherryBombOne,DynaPuff}.ttf` + `OFL-*.txt`; verified release binaries copied into `blazeos_custom_apps/` and audited with `trust-reviewer` (`blocker=0`).

- [ ] **Step 1: Update `solarui-config.spec`, `ownership-manifest.yaml`, and `packages.json`**

Add `/usr/share/blazeos/clock-styles` to `solarui-config.spec` (`%files`), `ownership-manifest.yaml` (`owner_rpm: "solarui-config"`), and `packages.json` (`solarui-config` files array). Confirm `/usr/share/fonts/blazeos` directory ownership already captures the 3 new SIL OFL fonts + license texts and runs `fc-cache -f /usr/share/fonts/blazeos` in `%posttrans`.

- [ ] **Step 2: Run full automated verification suite**

Run:
1. `podman run --rm -v "$PWD":/work -w /work/solarui localhost/blaze-f45-rust:latest cargo test --offline -p solar-common -p solar-shell -- --test-threads=1`
2. `python3 -m unittest tests/test_pixel_clock_styles.py tests/test_sddm_clock_customize.py -v`
3. Hardcoded path & secret scan (`grep -rn "/home/" blazeos_custom_apps/usr/share/blazeos/clock-styles/ blazeos_custom_apps/usr/share/sddm/themes/pixie/ blazeos_custom_apps/usr/share/quickshell/blaze-lock/ blazeos_custom_apps/usr/libexec/blazeos-sddm-customize solarui/crates/solar-common/src/lock_clock.rs solarui/crates/solar-shell/src/clock_preview_ui.rs`) -> expect 0 matches.

- [ ] **Step 3: Invoke fresh read-only `trust-reviewer` subagent**

Audit all Aşama 1 changed files against the spec, security boundaries (`O_NOFOLLOW`, magic bytes, zero `/home/` paths, zero stubs, `pragma ComponentBehavior: Bound`), and fix any blockers until `REVIEW blocker=0`.

- [ ] **Step 4: Live visual verification (Qt6 render + QEMU/KVM UEFI & BIOS checkpoint)**

Render screenshots of `BlazeClockFace` across all 6 styles + verify in QEMU/KVM UEFI & Legacy BIOS (SDDM Pixie + lock screens across shells) as part of the `5.10.1` release gate before publishing.
