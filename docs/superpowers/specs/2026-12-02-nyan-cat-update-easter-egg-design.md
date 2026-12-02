# BlazeOS SolarEvolution — MEMZ / Blaze the Cat (Nyan Cat) Offline Update Easter Egg Design

Date: 2026-12-02
Status: Approved (2026-12-02)
Scope: Multi-component project across `BlazeFedora` (Plymouth theme, deterministic sprite & chiptune asset pipeline, offline-update input/audio controller, privilege helper, RPM packaging, QEMU verification) and `blaze-house` (Tauri v2 System Update 7-click secret unlock UI).

---

## 1. Intent and Why

Blaze SolarEvolution maintains a focused, polished visual identity on routine updates while rewarding users who discover hidden personality. This feature adds an opt-in / surprise easter egg to the DNF5 offline update and system-upgrade screen (Plymouth `updates` / `system-upgrade` mode) that flips the classic MEMZ trojan MBR payload (`"Your computer has been trashed by the MEMZ trojan. Now enjoy the Nyan Cat..."`) into a playful, positive BlazeOS & Blaze the Cat homage:

- Top-left classic MEMZ white-strip monospace banner:
  `Your computer has been upgraded by the BlazeOS. Now enjoy the Blaze the cat...`
- Center animated pixel-perfect Nyan Cat flying across full-screen 16:9 twinkling pixel space with a seamless wavy rainbow extending to the left edge of the monitor (replacing the blurred BlazeOS update emblem while Easter Egg mode is active).
- Below the animation: standard BlazeOS offline-update title (`Evren güncelleniyor, daha da genişliyor…`), subtitle (`Lütfen bilgisayarınızı kapatmayın`), progress bar, percentage, and live DNF5 status line.
- Bottom signature changed from `Secured by Blaze` to `Secured by Blaze the Cat` while Easter Egg mode is active.

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- Keep the standard BlazeOS offline-update screen clean by default while activating the easter egg through all four channels:
  1. **Automatic surprise chance (`auto`, default):** `20%` chance (within the requested `10%–30%` range, configurable via `chance_percent` in `/etc/blazeos/easter-eggs.conf`) to activate automatically on offline updates without user input.
  2. **Persistent system config** at `/etc/blazeos/easter-eggs.conf` (`nyan_update=auto|always|off`, `chance_percent=20`).
  3. **Blaze House secret unlock:** clicking the System Update screen header/badge 7 times reveals a hidden "Blaze the Cat Güncelleme Modu" control (`Otomatik (%20 Şans)` / `Her Zaman Açık` / `Kapalı (Yalnızca 'nyan' tuşu)`) wired through the existing fixed-command `pkexec /usr/libexec/blazeos-update` boundary.
  4. **Live keyboard controls during offline update:**
     - Typing `nyan` toggles Easter Egg mode ON/OFF live (works in `auto`, `always`, AND `off` modes).
     - Pressing `F2` (when Easter Egg mode is active) cycles themes live: `C` (Full-Screen Classic MEMZ Blue Space, default) -> `B` (Panoramic Blue Space Band) -> `A` (Obsidian Black Space) -> `C`.
     - Pressing `F3` (when Easter Egg mode is active) toggles the royalty-free synthesized 8-bit chiptune loop ON/OFF (default **OFF**).
- Achieve 1:1 pixel-art sharpness with zero 4:3 box seam across `1280x720`, `1366x768`, `1920x1080`, and `2560x1440+` displays.
- Keep normal boot (`boot`, `shutdown`, `reboot`, LUKS password prompt) 100% untouched in appearance, RAM usage, and startup latency.
- Keep all generated visual and audio assets 100% deterministic and license-clean (`GPL-3.0-or-later`) for public GitHub and RPM repository distribution.

### Non-Goals
- Playing audio over Bluetooth headphones or starting PipeWire during `system-update.target` (early offline update only has kernel ALSA devices; speakers/3.5mm/USB/QEMU HDA are supported, Bluetooth or missing audio hardware fails silently).
- Modifying normal Plymouth boot splash animation (`anim-000.png`..`anim-049.png`) or SDDM login visuals.
- Shipping any copyrighted `.mp4` or copyrighted audio recording inside Git, RPMs, ISO, or `initrd`.

### Anti-Goals (Failure Conditions Even If Code Works)
- **Blocking or crashing DNF5 offline updates:** Any failure in the input watcher, ALSA audio, missing Ogg file, or Plymouth IPC must fail silently and never delay, fail, or hang `dnf5-offline-transaction.service` or system reboot.
- **State desync between visuals and audio:** Toggling Easter Egg mode OFF by typing `nyan` while audio is playing must immediately stop audio playback.
- **Blurry pixel art or visible 4:3 seam:** Letting Plymouth Cairo bilinearly upscale tiny sprites or baking stars into a 4:3 box around the cat.
- **Initrd bloat:** Adding the audio file into `initrd` or bloating Plymouth theme assets beyond ~100 KiB.
- **Hardcoded developer paths or emojis:** Any `/home/<user>` paths in committed scripts/source files or emojis in docs/commits (per `AGENTS.md`).

---

## 3. Constraints

1. **Plymouth Runtime Limits (`script.so`):**
   - Cannot play video/audio, spawn external processes, or read arbitrary files in `/etc`.
   - `Image.Scale(w, h)` uses Cairo bilinear filtering, which blurs pixel art unless sprites are pre-scaled with nearest-neighbor at clean integer pixel sizes.
   - Communicates externally via `plymouth update --status=<token>` (`update_status_callback(text)` in `blazeos.script`).
2. **Offline Update Execution Environment (`dnf5-offline-transaction.service`):**
   - Runs under `system-update.target` (`After=sysinit.target systemd-journald.socket system-update-pre.target`) with full read-write rootfs, udev-populated `/dev/input/event*` and `/dev/snd/*`, and pre-installed `/usr/bin/python3`, `/usr/bin/ffmpeg`, `/usr/bin/aplay`, `/usr/bin/amixer`, `/usr/bin/alsactl`.
   - Service has `TimeoutStopFailureMode=abort` — background helpers must terminate promptly on `SIGTERM`/`EXIT`.
3. **Privilege, SELinux, Licensing, and Packaging Invariants (`AGENTS.md`):**
   - Blaze House must NOT invoke arbitrary root shell commands; all privileged config writes go through fixed subcommands in `/usr/libexec/blazeos-update` via `pkexec`.
   - Audio track `/usr/share/sounds/blazeos/nyan-cat.ogg` is deterministically synthesized in Python (first-party `GPL-3.0-or-later`, identical model to `startup-chime.ogg` in `scripts/generate_blazeos_boot_assets.py`), keeping `solarui-config` license clean for public GitHub Pages RPM publishing (`packaging/publish-repo.sh`).
   - New files must be owned in `packaging/ownership-manifest.yaml`, `packaging/packages.json`, and the corresponding RPM specs:
     - Plymouth PNGs & script + `/usr/share/sounds/blazeos/nyan-cat.ogg` -> `packaging/specs/solarui-config.spec`
     - `/usr/libexec/blazeos-offline-easter-ctl`, `/usr/libexec/blazeos-offline-update`, `/usr/libexec/blazeos-update` -> `packaging/specs/blaze-tools.spec`
     - `/etc/blazeos/easter-eggs.conf` (`%config(noreplace)`) -> `packaging/specs/blaze-release.spec`
     - `/usr/bin/blaze-house` -> `packaging/specs/blaze-house.spec`
   - SELinux labels in `build_f45_final.sh`: `bin_t` for `/usr/libexec/blazeos-offline-easter-ctl`, `etc_t` for `/etc/blazeos/easter-eggs.conf`, `usr_t` for Plymouth theme and `/usr/share/sounds/blazeos`.
   - Initrd (`scripts/patch_f45_initrd.sh`): copies `/usr/share/plymouth/themes/blazeos/.` into initrd (tiny PNGs < 60 KiB); `/usr/share/sounds/blazeos/nyan-cat.ogg` stays in rootfs only (0 bytes added to initrd).
4. **Blaze House Build Environment *(Our Call)*:**
   - `localhost/blaze-f45-rust:latest` currently lacks `webkit2gtk4.1-devel`, `gtk3-devel`, and `libsoup3-devel` needed by Tauri v2, and `blaze-house/modern-ui` has no pre-populated `node_modules/`.
   - **Call:** Build the frontend (`npm ci && npm run build`) in an ephemeral Podman container from `localhost/blaze-f45-node:latest`, and build the Tauri v2 Rust binary (`cargo build --release`) in an ephemeral Podman container derived from `localhost/blaze-f45-rust:latest` that transiently installs `webkit2gtk4.1-devel gtk3-devel libsoup3-devel librsvg2-devel` via `dnf` during the build — leaving the host OS and base Podman images unmodified.
5. **Mandatory Verification (`AGENTS.md`):**
   - Must verify both host/container unit tests AND live QEMU verification (BIOS + UEFI) capturing screenshots of normal boot, normal update mode, Easter Egg Theme C / B / A transitions (`F2`), `nyan` toggle, and `F3` audio indicator/playback.

---

## 4. Approaches Considered

### Approach 1 — Unified Offline-Update Controller + Modular Plymouth Sprite Engine + Blaze House `pkexec` Toggle *(Selected)*
- **Design:** A single passive `/dev/input/event*` + ALSA Python daemon (`/usr/libexec/blazeos-offline-easter-ctl`) launched and trapped by `/usr/libexec/blazeos-offline-update` owns the authoritative state (`easter_on`, `theme`, `audio_on`), handles `nyan`, `F2`, and `F3`, manages `ffmpeg | aplay` audio, and pushes state updates to `blazeos.script` via `plymouth update --status=...`. Plymouth renders independent crisp nearest-neighbor PNG sprites (6-frame cat, 2-frame wavy rainbow tile, 6-frame twinkling star, pre-rendered MEMZ banner, bottom readability scrim) lazily only when Easter Egg mode activates. Blaze House gets a 7-click secret unlock in `SystemUpdateView.tsx` calling `easter-egg-status` / `easter-egg-set` on `/usr/libexec/blazeos-update`.
- **Trade-offs:** Requires rebuilding and repackaging `blaze-house` alongside `BlazeFedora` packages, but guarantees zero visual/audio state desync, full pixel sharpness across resolutions, zero initrd bloat, and strict Polkit/SELinux compliance.

### Approach 2 — Split Input (Plymouth `SetKeyboardInputFunction` for `nyan` + Separate `F2/F3` Listener) + Config-Only Toggle
- **Trade-offs:** Avoids rebuilding `blaze-house` initially, but splits keyboard state between Plymouth and an external process (closing Easter Egg via `nyan` in Plymouth leaves external F3 audio running out of sync) and omits the requested Blaze House 7-click GUI unlock. Rejected.

### Approach 3 — Pre-Rendered Full-Screen 1080p PNG Sequences per Theme
- **Trade-offs:** 3 themes x 12+ frames at 1080p would bloat `initrd` by 10+ MB, blur under Cairo scaling on non-1080p screens, and shorten the starfield loop. Rejected.

---

## 5. Approved User Decisions & Visual Specification

All visual parameters were validated interactively in the v2 preview studio and locked by the user:

### 5.1 Default & Live Visual Layout (Easter Egg Mode)
- **Default Theme (`F2` Cycle Order):**
  1. **Theme C — Full-Screen Classic MEMZ Blue Space *(Default)***: Full-screen `#0f4d8f` background (`Window.SetBackgroundTopColor/BottomColor(15/255, 77/255, 143/255)`), 26 rapid full-screen stars across `0..sw`, bottom dark readability gradient scrim behind the BlazeOS progress UI.
  2. **Theme B — Panoramic Blue Space Band**: Pure `#000000` top/bottom regions with a `#0f4d8f` horizontal space band (with subtle `#1d6ec2` 2px top/bottom pixel border) spanning `zoneTop..zoneBottom` between the MEMZ header and BlazeOS update title.
  3. **Theme A — Obsidian Black Space**: Pure `#000000` background with transparent Nyan Cat, rainbow, and twinkling white stars floating seamlessly in black space.
- **Sprite Scale & Vertical Position:**
  - **Scale:** `70%` of baseline (`rawCell = (sh * 0.215 * 0.70) / 23`, matching the v2 preview math: `7px` art-pixel for `sh >= 900`, `5px` art-pixel for `sh < 900`).
  - **Y Offset:** `+88px` (scaled by `uiScale = clamp(sh / 920, 0.78, 1.15)`, placed inside `zoneTop..zoneBottom` with `catY = zoneTop + (zoneH - catH)/2 + (88 - 36) * uiScale`).
  - **X Position:** Slightly right of center (`(sw - catW)/2 + catW * 0.08`) so the rainbow trail gets balanced horizontal runway.
  - **Blaze Update Emblem:** Hidden completely while Easter Egg mode is active (restored immediately when toggled back to Normal mode).
- **Rainbow Trail:**
  - Seamless 6-band wavy rainbow (`#ff0000`, `#ff9900`, `#ffff00`, `#33ff00`, `#0099ff`, `#6633ff`) attached directly behind the Pop-Tart body (`catX + 9 * cellPx`, aligned with Pop-Tart rows `1..18`) and tiled continuously to `x = 0`, alternating wave phase every 2 animation ticks.
- **Starfield:**
  - **26 stars**, full `16:9` horizontal span (`0..sw`), zero 4:3 box seam, golden-ratio deterministic initial distribution (Section 9), 6-frame authentic pixel-art twinkle sequence, scrolling right-to-left at `1.0x` original cadence (`~5.2 * cellPx` per animation frame, ~12.5 FPS locked 1:4 onto Plymouth's 50 Hz refresh clock).
- **Top MEMZ Banner:**
  - Classic MEMZ white strip (`#f2f2f2`) with bold black monospace text anchored at top-left (`x = 14 * uiScale`, `y = 14 * uiScale`):
    `Your computer has been upgraded by the BlazeOS. Now enjoy the Blaze the cat...`
  - Pre-rendered as crisp PNG(s) so monospace font rendering never depends on initrd fontconfig state.
- **Lower Update UI & Footer:**
  - Standard BlazeOS offline update typography and progress bar positioned cleanly below the animation (`titleY = sh/2 + 115 * uiScale` in Easter Egg mode):
    - `Evren güncelleniyor, daha da genişliyor…`
    - `Lütfen bilgisayarınızı kapatmayın`
    - Golden progress track/fill + percentage + live DNF5 package status message
  - Bottom-center signature: `Secured by Blaze the Cat` (switches back to `Secured by Blaze` in Normal mode).
  - Bottom-right subtle monospace status hint (only when Easter Egg mode is active):
    `[F2] Tema: C (Mavi Uzay)   ·   [F3] Ses: KAPALI` (updates live for `B (Mavi Şerit)`, `A (Siyah Uzay)`, and `[F3] Ses: AÇIK`).

### 5.2 Royalty-Free Chiptune Audio Behavior (`F3`)
- Deterministically synthesized in Python inside `scripts/generate_nyan_easter_assets.py` (using pure standard-library `math` / `struct` / `wave` + `ffmpeg` Ogg Vorbis encoding, matching the pattern of `scripts/generate_blazeos_boot_assets.py`) into `/usr/share/sounds/blazeos/nyan-cat.ogg` (~120–220 KiB, seamless upbeat original 8-bit chiptune loop with square-wave lead, triangle bassline, and crisp noise percussion, normalized to comfortable listening level).
- Zero copyrighted external recordings; 100% first-party `GPL-3.0-or-later`.
- **Default state: OFF.** Never auto-plays without explicit `F3` keypress.
- Pressing `F3` while Easter Egg mode is active starts looped playback via ALSA (`ffmpeg -nostdin -loglevel error -stream_loop -1 -i /usr/share/sounds/blazeos/nyan-cat.ogg -f wav - | aplay -q -D <device>`), after best-effort `alsactl restore` / `amixer` unmute at ~65% cap.
- Pressing `F3` again, toggling Easter Egg OFF via `nyan`, or exiting `blazeos-offline-update` immediately terminates the audio pipeline cleanly (`SIGTERM`, then `SIGKILL` after 0.5s).

### 5.3 Config File & Trigger Rules
- File: `/etc/blazeos/easter-eggs.conf` (root-owned `0644`, world-readable so Blaze House reads status without prompting Polkit):
  ```ini
  [easter-eggs]
  # auto   = automatic surprise chance during offline updates (default: 20%)
  # always = always show Blaze the Cat / Nyan Cat on offline updates
  # off    = disable automatic trigger (typing 'nyan' live still toggles it)
  nyan_update=auto
  chance_percent=20
  ```
- Behavior when `/usr/libexec/blazeos-offline-update` starts:
  - `/usr/libexec/blazeos-offline-easter-ctl` always starts in background (passive, read-only evdev) so live `nyan` activation always works cleanly.
  - `always` -> activate Easter Egg immediately (`Theme C`, `audio OFF`).
  - `auto` (or missing file) -> roll `random.randrange(100) < chance_percent` (default `20%`, clamped `1..100`; falls within user's `10%–30%` preference); if hit, activate Easter Egg (`Theme C`, `audio OFF`), otherwise start in Normal BlazeOS update screen.
  - `off` -> disable automatic/random trigger completely (0% roll; start in Normal BlazeOS update screen), while keeping live `nyan` typing active if the user manually triggers it during update.

### 5.4 Blaze House 7-Click Secret Unlock
- In `blaze-house/modern-ui/src/views/SystemUpdateView.tsx`:
  - Clicking the System Update view header icon/title **7 times** (within a rolling ~4 second window, showing subtle hint feedback on clicks 5–6) unlocks a subtle hidden section inside `SystemUpdateView`: **"Blaze the Cat Güncelleme Modu"** with 3 clear choices:
    - `Otomatik (%20 Şans)` (`auto`, default)
    - `Her Zaman Açık` (`always`)
    - `Kapalı (Yalnızca 'nyan' kısayolu)` (`off`)
  - If `/etc/blazeos/easter-eggs.conf` is already set to `always` or `off`, or once discovered (`localStorage` flag), the hidden section stays visible for easy toggling.
  - Reading status does NOT require `pkexec` (Tauri Rust command reads `/etc/blazeos/easter-eggs.conf` directly).
  - Changing mode invokes `pkexec /usr/libexec/blazeos-update easter-egg-set <auto|always|off>` via the existing `run_blazeos_update_helper` pattern in `src-tauri/src/commands/system_actions.rs`.

---

## 6. Component Architecture & Contracts

### 6.1 Deterministic Asset Generator (`scripts/generate_nyan_easter_assets.py`)
- Fully self-contained Python 3 script (zero external MP4 required; embeds the canonical 6-frame `36x23` RLE + palette + 6-frame `7x7` star bitmaps from Section 9 and the procedural 8-bit chiptune synthesizer).
- Outputs:
  - `blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/`:
    - Crisp nearest-neighbor pre-scaled sprite sets for 2 resolution tiers (`lo`: `cell=5px` for `sh < 900`, `hi`: `cell=7px` for `sh >= 900`):
      - `cat-{lo,hi}-{0..5}.png` (6-frame transparent `36x23` cat + Pop-Tart + tail -> `180x115` and `252x161`)
      - `star-{lo,hi}-{0..5}.png` (6-frame transparent `7x7` twinkling pixel star -> `35x35` and `49x49`)
      - `rainbow-{lo,hi}-{0,1}.png` (2-phase wavy 6-color rainbow tile -> `16*cell` wide x `19*cell` tall for seamless horizontal tiling)
      - `banner-{lo,hi}.png` (pre-rendered crisp bold monospace MEMZ white strip)
      - `scrim.png` (vertical bottom readability alpha gradient for Theme C, tiled horizontally)
  - `blazeos_custom_apps/usr/share/sounds/blazeos/nyan-cat.ogg` (synthesized upbeat 8-bit chiptune Ogg Vorbis loop).

### 6.2 Plymouth IPC Protocol (`blazeos-offline-easter-ctl` -> `blazeos.script`)
Status strings emitted via `/usr/bin/plymouth update --status=<token>`:
- `blazeos-easter:on` / `blazeos-easter:off`
- `blazeos-theme:classic` / `blazeos-theme:band` / `blazeos-theme:obsidian`
- `blazeos-audio:on` / `blazeos-audio:off`

`blazeos.script` parses these tokens in `update_status_callback(text)` without displaying them as user-facing error text. Normal `display_message_callback(text)` continues displaying DNF5 package progress lines uninterrupted.

### 6.3 Offline Controller (`/usr/libexec/blazeos-offline-easter-ctl`)
- Pure Python 3 standard library only (`struct`, `select`, `os`, `glob`, `subprocess`, `signal`, `random`, `time`, `configparser` — zero external pip/evdev dependency).
- Reads Linux `input_event` structs (`struct.Struct('llHHI')` on x86_64) passively (`O_RDONLY | O_NONBLOCK`) from keyboard devices discovered under `/sys/class/input/event*/device/capabilities/ev` & `key` (filtering for devices that support `EV_KEY` and `KEY_F2`/`KEY_F3`/`KEY_N`). Never calls `EVIOCGRAB`.
- Key codes (Linux `input-event-codes.h`, trigger on `value == 1` key-down only):
  - `KEY_F2 = 60`, `KEY_F3 = 61`
  - `KEY_N = 49`, `KEY_Y = 21`, `KEY_A = 30` (sliding 8-char ring buffer checking suffix `"nyan"`).
- Handles `SIGTERM`/`SIGINT` cleanly: stops `ffmpeg`/`aplay` process group immediately and exits `0`.
- Launched in background from `/usr/libexec/blazeos-offline-update` with `EASTER_CTL_PID=$!` and `trap 'cleanup_easter_ctl' EXIT TERM INT`.

### 6.4 Privilege Helper (`/usr/libexec/blazeos-update`)
Extend `case "${1:-}"` with:
- `easter-egg-status`: prints current `nyan_update` value (`auto`, `always`, or `off`) from `/etc/blazeos/easter-eggs.conf` (defaulting to `auto`).
- `easter-egg-set <auto|always|off>`: validates value strictly against `^(auto|always|off)$`, writes `/etc/blazeos/easter-eggs.conf` atomically (`0644`, `root:root`), preserves existing `chance_percent` if set (default `20`), and restores SELinux context (`restorecon` / `etc_t`).

---

## 7. Left to the Builder

The builder may decide these implementation internals without changing user-visible behavior:
- Exact ALSA device probing order in `blazeos-offline-easter-ctl` (preferring analog HDA/USB playback devices over muted HDMI outputs, with graceful silent fallback).
- Exact `Image.Text` vs pre-rendered PNG rendering of the bottom-right `[F2] Tema / [F3] Ses` hint (whichever renders cleanest in Plymouth).
- Exact subtle step hint wording during clicks 5–6 of the 7-click secret unlock in Blaze House (`SystemUpdateView.tsx`).
- Exact chiptune note progression/harmony arrangement for the royalty-free 8-bit loop in `scripts/generate_nyan_easter_assets.py` (upbeat ~142 BPM retro game feel, seamless zero-click loop).
- Exact unit test layout and mocking details.

---

## 8. Verification Strategy

1. **Unit & Static Checks:**
   - Python unit tests for `blazeos-offline-easter-ctl` state machine (`auto` 20% roll, `always`, `off` disabling auto-roll while still allowing live `nyan`, `nyan` toggle stopping active audio, `F2` C->B->A->C wrap, `F3` ignored when Easter Egg is off, `evdev` binary event decoding).
   - Bash syntax & validation tests for `blazeos-update` (`easter-egg-status`, `easter-egg-set` input validation & atomic write) and `blazeos-offline-update`.
   - Asset generator verification: verify all PNG dimensions, total theme size delta (< 60 KiB), Ogg validity (`ffprobe`), and zero `/home/` paths.
   - `blaze-house` frontend (`npm ci && npm run build`) and Tauri Rust (`cargo build --release`) builds in ephemeral Podman containers.
2. **RPM Packaging & Ownership Checks:**
   - Rebuild updated RPMs (`solarui-config`, `blaze-tools`, `blaze-release`, `blaze-house`) and verify `packaging/ownership-manifest.yaml`, `packaging/packages.json`, `SOURCES.md`, and `rpmlint` compliance.
3. **Mandatory Live QEMU Verification (`AGENTS.md`):**
   - Rebuild patched `initrd` and ISO.
   - Boot ISO in QEMU under **both Legacy BIOS and UEFI OVMF**:
     - Verify normal boot splash (`anim-000..049`) is completely unchanged.
     - Verify Plymouth offline-update simulation inside QEMU and capture visual screenshots of:
       1. Normal BlazeOS update screen (default)
       2. Easter Egg Theme C (Full-Screen MEMZ Blue Space, `%70` scale, `+88px` Y offset, crisp face, 26 stars, wide rainbow, `Secured by Blaze the Cat`)
       3. Theme B (`F2` press -> Panoramic Blue Band)
       4. Theme A (`F2` press -> Obsidian Black Space)
       5. Audio indicator ON (`F3` press -> `[F3] Ses: AÇIK` and verify ALSA playback process starts cleanly with QEMU HDA audio)
       6. Return to Normal mode (`nyan` typed -> emblem restored, audio stopped)
     - Verify Blaze House 7-click secret unlock UI inside SolarUI live session.

---

## 9. Appendix: Canonical Sprite, Palette, and Star Data (Verified in v2 Preview)

This canonical data is embedded verbatim in `scripts/generate_nyan_easter_assets.py` so builds are 100% deterministic and pixel-faithful without any external source files.

### 9.1 Cat + Pop-Tart + Tail Grid (`36 x 23`, 6 frames)
- Palette (`0..7`):
  - `0`: `(0, 0, 0, 0)` transparent
  - `1`: `(255, 255, 255, 255)` white eye glint
  - `2`: `(0, 0, 0, 255)` black outline / eyes / nose / mouth
  - `3`: `(153, 153, 153, 255)` cat gray
  - `4`: `(255, 153, 153, 255)` blush pink
  - `5`: `(255, 204, 153, 255)` pop-tart crust beige
  - `6`: `(255, 153, 255, 255)` pop-tart frosting pink
  - `7`: `(255, 51, 153, 255)` pop-tart sprinkles hot pink
- RLE format: comma-separated tokens `<palette_digit>[<run_length>]` (omitted length = 1), row-major across `36 * 23 = 828` cells:
  - Frame 0: `"045,217,018,2,517,2,016,2,53,613,53,2,015,2,52,66,7,62,7,65,52,2,015,2,5,62,7,614,5,2,015,2,5,611,22,6,7,62,5,2,02,22,011,2,5,610,2,32,2,63,5,2,0,2,32,2,010,2,5,66,7,63,2,33,2,62,5,22,33,2,010,2,5,610,2,34,24,34,2,010,2,5,63,7,66,2,312,2,08,23,5,67,7,6,2,314,2,05,22,32,2,5,6,7,67,2,33,1,2,35,1,2,32,2,04,2,34,2,5,69,2,33,22,33,2,3,22,32,2,03,2,32,24,5,65,7,63,2,3,42,39,42,2,03,2,32,2,02,2,52,6,7,66,2,3,42,3,2,32,2,32,2,3,42,2,04,22,03,2,53,68,2,33,27,32,2,010,22,511,2,310,2,010,2,32,222,011,2,32,2,0,2,32,2,06,2,32,2,0,2,32,2,012,23,03,23,07,23,02,23,078"`
  - Frame 1: `"045,217,018,2,517,2,016,2,53,613,53,2,015,2,52,66,7,62,7,65,52,2,015,2,5,62,7,614,5,2,015,2,5,610,22,62,7,62,5,2,0,22,012,2,5,69,2,32,2,64,5,22,32,2,011,2,5,66,7,62,2,33,2,63,5,2,33,2,05,24,02,2,5,69,2,34,24,34,2,04,2,33,24,5,63,7,65,2,312,2,04,22,34,22,5,67,7,2,314,2,05,24,3,2,5,6,7,66,2,33,1,2,35,1,2,32,2,08,23,5,68,2,33,22,33,2,3,22,32,2,010,2,5,65,7,62,2,3,42,39,42,2,010,2,52,6,7,65,2,3,42,3,2,32,2,32,2,3,42,2,09,22,53,67,2,33,27,32,2,09,24,510,2,310,2,09,2,33,222,010,2,32,2,0,2,32,2,06,2,32,2,0,2,32,2,012,23,03,23,07,23,02,23,080"`
  - Frame 2: `"045,217,018,2,517,2,016,2,53,613,53,2,015,2,52,66,7,62,7,65,52,2,015,2,5,62,7,67,22,65,5,2,0,22,012,2,5,69,2,32,2,6,7,62,5,22,32,2,011,2,5,69,2,33,2,63,5,2,33,2,06,22,03,2,5,66,7,62,2,34,24,34,2,05,2,32,2,02,2,5,69,2,312,2,05,2,32,24,5,63,7,64,2,314,2,05,2,34,2,5,67,7,2,33,1,2,35,1,2,32,2,06,22,32,2,5,6,7,66,2,33,22,33,2,3,22,32,2,08,23,5,68,2,3,42,39,42,2,010,2,5,65,7,62,2,3,42,3,2,32,2,32,2,3,42,2,010,2,52,6,7,66,2,33,27,32,2,010,22,53,68,2,310,2,010,2,3,22,511,210,010,2,33,218,3,2,012,2,32,2,0,2,32,2,06,2,32,2,0,2,32,2,012,23,02,23,07,23,03,23,080"`
  - Frame 3: `"09,217,018,2,517,2,016,2,53,613,53,2,015,2,52,66,7,62,7,65,52,2,015,2,5,62,7,614,5,2,015,2,5,610,22,62,7,62,5,2,0,22,012,2,5,69,2,32,2,64,5,22,32,2,05,24,02,2,5,66,7,62,2,33,2,63,5,2,33,2,05,2,32,22,0,2,5,69,2,34,24,34,2,05,22,32,23,5,63,7,65,2,312,2,06,22,32,22,5,67,7,2,314,2,06,22,32,2,5,6,7,66,2,33,1,2,35,1,2,32,2,07,24,5,68,2,33,22,33,2,3,22,32,2,09,22,5,65,7,62,2,3,42,39,42,2,010,2,52,6,7,65,2,3,42,3,2,32,2,32,2,3,42,2,010,2,53,67,2,33,27,32,2,010,23,510,2,310,2,010,2,33,221,011,2,32,22,0,2,32,2,05,2,32,2,0,2,32,2,012,24,02,23,07,23,02,22,0116"`
  - Frame 4: `"09,217,018,2,517,2,016,2,53,613,53,2,015,2,52,66,7,62,7,65,52,2,015,2,5,62,7,614,5,2,015,2,5,611,22,6,7,62,5,2,02,22,011,2,5,610,2,32,2,63,5,2,0,2,32,2,010,2,5,66,7,63,2,33,2,62,5,22,33,2,05,22,03,2,5,610,2,34,24,34,2,04,2,32,2,02,2,5,63,7,66,2,312,2,04,2,32,24,5,67,7,6,2,314,2,04,2,34,2,5,6,7,67,2,33,1,2,35,1,2,32,2,05,22,32,2,5,69,2,33,22,33,2,3,22,32,2,07,23,5,65,7,63,2,3,42,39,42,2,09,2,52,6,7,66,2,3,42,3,2,32,2,32,2,3,42,2,09,2,53,68,2,33,27,32,2,010,22,511,2,310,2,010,2,32,222,011,2,32,2,0,2,32,2,06,2,32,2,0,2,32,2,012,23,03,23,07,23,02,23,0114"`
  - Frame 5: `"045,217,018,2,517,2,016,2,53,613,53,2,015,2,52,66,7,62,7,65,52,2,015,2,5,62,7,614,5,2,015,2,5,611,22,6,7,62,5,2,02,22,011,2,5,610,2,32,2,63,5,2,0,2,32,2,010,2,5,66,7,63,2,33,2,62,5,22,33,2,010,2,5,610,2,34,24,34,2,010,2,5,63,7,66,2,312,2,09,22,5,67,7,6,2,314,2,05,25,5,6,7,67,2,33,1,2,35,1,2,32,2,03,22,34,2,5,69,2,33,22,33,2,3,22,32,2,03,2,33,23,5,65,7,63,2,3,42,39,42,2,04,24,0,2,52,6,7,66,2,3,42,3,2,32,2,32,2,3,42,2,09,2,53,68,2,33,27,32,2,010,22,511,2,310,2,011,2,3,222,012,2,32,2,0,2,32,2,06,2,32,2,0,2,32,2,012,23,03,23,07,23,02,23,077"`

### 9.2 Twinkling Pixel Star Grid (`7 x 7`, 6 frames, pure `#ffffff` on transparent)
- Frame 0: `[(3,3)]`
- Frame 1: `[(3,2),(3,4),(2,3),(4,3)]`
- Frame 2: `[(3,1),(3,2),(3,4),(3,5),(1,3),(2,3),(4,3),(5,3)]`
- Frame 3: `[(3,0),(3,1),(3,3),(3,5),(3,6),(0,3),(1,3),(5,3),(6,3)]`
- Frame 4: `[(3,0),(3,6),(0,3),(6,3),(1,1),(5,1),(1,5),(5,5)]`
- Frame 5: `[(3,0),(3,6),(0,3),(6,3)]`

### 9.3 Full-Screen Star Distribution (26 Stars)
For `i = 0..25`:
- `x0 = ((i * 0.61803398875 + 0.07) % 1.0 + abs((sin(i * 12.9898) * 43758.5453) % 1.0) * 0.06) % 1.0`
- `y0 = (i + 0.5) / 26.0`
- `phase = i % 6`
- `speed_mul = 1.12 if (i % 3 == 0) else 1.0`

### 9.4 Rainbow Tile Geometry
- 6 bands top-to-bottom: `#ff0000`, `#ff9900`, `#ffff00`, `#33ff00`, `#0099ff`, `#6633ff`.
- Band height = `3 * cellPx` (matching the Pop-Tart height from row `1` to `18`), wavy step width = `8 * cellPx`, vertical wave offset = `+1 * cellPx` on alternating segments, phase flips every 2 animation ticks.
