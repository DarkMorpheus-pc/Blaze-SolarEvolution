# BlazeOS MEMZ / Blaze the Cat (Nyan Cat) Offline Update Easter Egg Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver the MEMZ / Blaze the Cat (Nyan Cat) offline-update easter egg across BlazeOS Plymouth, `/usr/libexec/blazeos-offline-update`, `/usr/libexec/blazeos-update`, Blaze House's 7-click secret UI, RPM packaging, and mandatory BIOS/UEFI QEMU verification.

**Architecture:** A deterministic Python generator produces crisp integer-scaled PNG sprites (`lo`/`hi` tiers, < 60 KiB total) and a royalty-free 8-bit chiptune loop (`/usr/share/sounds/blazeos/nyan-cat.ogg`). During offline updates, `/usr/libexec/blazeos-offline-update` launches a passive `/dev/input/event*` + ALSA Python controller (`/usr/libexec/blazeos-offline-easter-ctl`) that reads `/etc/blazeos/easter-eggs.conf` (`auto` 20% chance / `always` / `off`), owns authoritative state for `nyan`, `F2`, and `F3`, manages ALSA playback, and drives `blazeos.script` over `plymouth update --status=...`. Blaze House adds a 7-click secret unlock in `SystemUpdateView.tsx` reading `/etc/blazeos/easter-eggs.conf` directly and writing via `pkexec /usr/libexec/blazeos-update easter-egg-set`.

**Tech Stack:** Python 3 stdlib + Pillow (`PIL`) + `ffmpeg` / `aplay` / `amixer`, Plymouth Script (`script.so`), Bash, Tauri v2 (Rust) + React/TypeScript (`blaze-house/modern-ui`), Podman (`localhost/blaze-f45-node`, `localhost/blaze-f45-rust`, `registry.fedoraproject.org/fedora:45`), RPM/DNF5, QEMU (BIOS + UEFI OVMF).

**Spec:** `docs/superpowers/specs/2026-12-02-nyan-cat-update-easter-egg-design.md`

## Global Constraints

- Zero `/home/<user>` paths in committed scripts, Rust sources, specs, or checksums (`AGENTS.md`).
- Zero emojis in repo docs, code comments, and git commit messages (`AGENTS.md`).
- Normal boot splash (`anim-000.png`..`anim-049.png`, LUKS, shutdown, reboot) must remain 100% untouched in appearance, CPU/RAM cost, and startup latency; Easter Egg sprites load lazily only when `is_update == 1` and Easter Egg activates.
- Audio file `/usr/share/sounds/blazeos/nyan-cat.ogg` is deterministically synthesized first-party `GPL-3.0-or-later` chiptune and MUST stay in rootfs only (0 bytes added to `initrd`).
- Plymouth theme PNG delta in `blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/` MUST stay under 60 KiB total.
- Locked visual defaults from v2 studio: Theme `C` (Full-Screen Classic MEMZ Blue `#0f4d8f`) default, `F2` cycles `classic -> band -> obsidian -> classic`, `F3` audio default OFF, `nyan` toggles Easter Egg ON/OFF, scale `70%` (`lo` `cell=5` for `sh < 900`, `hi` `cell=7` for `sh >= 900`), Y offset `+88px` (`uiScale`-adjusted), 26 rapid full-screen 16:9 stars, seamless wavy rainbow to `x = 0`, top-left MEMZ white strip (`Your computer has been upgraded by the BlazeOS. Now enjoy the Blaze the cat...`), bottom footer `Secured by Blaze the Cat`.
- Privilege boundary: Blaze House reads `/etc/blazeos/easter-eggs.conf` unprivileged and writes ONLY via `pkexec /usr/libexec/blazeos-update easter-egg-set <auto|always|off>`.
- Mandatory QEMU verification under BOTH Legacy BIOS and UEFI OVMF (`AGENTS.md`) before completion.

## Review Focus

1. **Corrupt, missing, or out-of-range `/etc/blazeos/easter-eggs.conf` (`chance_percent=999`, `chance_percent=abc`, malformed INI):** Must fall back cleanly to `nyan_update=auto`, `chance_percent=20` across `blazeos-update`, `blazeos-offline-easter-ctl`, and Blaze House -> pinned in Tasks 2, 3, and 5.
2. **Typing `nyan` to turn OFF Easter Egg while `F3` audio is actively playing:** Must immediately terminate the `ffmpeg | aplay` process group and emit `blazeos-audio:off` + `blazeos-easter:off` -> pinned in Tasks 3 and 7.
3. **Pressing `F2` or `F3` while in Normal mode (Easter Egg OFF):** Must be a strict no-op (never start audio, never flip background color or show hints) -> pinned in Tasks 3 and 4.
4. **Missing `/dev/input/event*` keyboards or missing `/dev/snd/*` ALSA devices / missing `nyan-cat.ogg`:** Controller must degrade gracefully without crashing, busy-looping CPU, hanging reboot, or altering DNF5's exit code -> pinned in Task 3.
5. **Plymouth geometry changes (`720p` <-> `1080p` modeset handoff) and `quit_callback()`:** Must cleanly reposition/rescale all Easter Egg sprites without blur and hide every Easter Egg sprite + restore black background on exit -> pinned in Tasks 4 and 7.

---

## File Structure

### Created in `BlazeFedora`
- `scripts/generate_nyan_easter_assets.py` — Deterministic generator for `lo`/`hi` pixel-perfect PNG sprites, MEMZ banner PNGs, Theme C bottom scrim, and royalty-free 8-bit chiptune `/usr/share/sounds/blazeos/nyan-cat.ogg`.
- `blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/*.png` — Generated sprite assets (`cat-{lo,hi}-{0..5}.png`, `star-{lo,hi}-{0..5}.png`, `rainbow-{lo,hi}-{0,1}.png`, `banner-{lo,hi}.png`, `scrim.png`, `blue-px.png`, `border-px.png`).
- `blazeos_custom_apps/usr/share/sounds/blazeos/nyan-cat.ogg` — Generated royalty-free 8-bit chiptune audio loop.
- `blazeos_custom_apps/etc/blazeos/easter-eggs.conf` — Default system config (`nyan_update=auto`, `chance_percent=20`).
- `blazeos_custom_apps/usr/libexec/blazeos-offline-easter-ctl` — Pure-stdlib Python passive `evdev` + ALSA audio + Plymouth status controller.
- `tests/test_nyan_easter_assets.py` — Unit tests for asset dimensions, size budget, pixel eye-glint fidelity, and Ogg audio validity.
- `tests/test_blazeos_update_easter.py` — Unit tests for `blazeos-update` config read/write validation and injection rejection.
- `tests/test_offline_easter_ctl.py` — Unit tests for `blazeos-offline-easter-ctl` state machine, evdev decoding, audio stop-on-off, graceful headless fallback, and `blazeos-offline-update` exit-code preservation.
- `tests/test_plymouth_easter_script.py` — Static contract tests for `blazeos.script` IPC tokens, asset paths, lazy loading, and `quit_callback` cleanup.

### Modified in `BlazeFedora`
- `blazeos_custom_apps/usr/libexec/blazeos-update` — Add `easter-egg-status` and `easter-egg-set <auto|always|off>`.
- `blazeos_custom_apps/usr/libexec/blazeos-offline-update` — Launch `/usr/libexec/blazeos-offline-easter-ctl` in background with `EXIT`/`TERM`/`INT` cleanup trap preserving `$dnf_status`.
- `blazeos_custom_apps/usr/share/plymouth/themes/blazeos/blazeos.script` — Add lazy-loaded modular Nyan Cat Easter Egg renderer for Themes C/B/A and IPC handler in `update_status_callback`.
- `blazeos_custom_apps/usr/bin/blaze-house` — Updated compiled Tauri v2 binary from `blaze-house`.
- `packaging/specs/solarui-config.spec`, `packaging/specs/blaze-tools.spec`, `packaging/specs/blaze-release.spec`, `packaging/specs/blaze-house.spec`, `packaging/ownership-manifest.yaml`, `packaging/packages.json`, `SOURCES.md`, `build_f45_final.sh` — Ownership, release bumps, and SELinux labels.

### Modified in `blaze-house` (`${BLAZE_HOUSE_DIR:-../blaze-house}`)
- `modern-ui/src-tauri/src/commands/system_actions.rs` — Add `get_easter_egg_mode`, `set_easter_egg_mode`, and Rust unit tests.
- `modern-ui/src-tauri/src/lib.rs` — Register both Tauri commands in `invoke_handler`.
- `modern-ui/src/services/tauriBridge.ts` — Add `EasterEggMode`, `getEasterEggMode()`, `setEasterEggMode(mode)`.
- `modern-ui/src/views/SystemUpdateView.tsx` — Add 7-click secret unlock on `Güncellemeler` heading and hidden "Blaze the Cat Güncelleme Modu" M3Card.

---

### Task 1: Deterministic Sprite & Chiptune Asset Pipeline

**Files:**
- Create: `scripts/generate_nyan_easter_assets.py`
- Create (generated): `blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/*.png`
- Create (generated): `blazeos_custom_apps/usr/share/sounds/blazeos/nyan-cat.ogg`
- Test: `tests/test_nyan_easter_assets.py`

**Interfaces:**
- Consumes: Canonical 6-frame `36x23` cat RLE, 8-color palette, 6-frame `7x7` star bitmaps, and rainbow geometry from Spec §9.
- Produces:
  - `blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/cat-{lo,hi}-{0..5}.png` (`180x115` for `lo`, `252x161` for `hi`, RGBA)
  - `blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/star-{lo,hi}-{0..5}.png` (`35x35` for `lo`, `49x49` for `hi`, RGBA)
  - `blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/rainbow-{lo,hi}-{0,1}.png` (`80x95` for `lo`, `112x133` for `hi`, RGBA; 2 wavy 8-cell half-cycles per tile so horizontal tiling is seamless)
  - `blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/banner-{lo,hi}.png` (white strip `#f2f2f2` + bold black monospace `Your computer has been upgraded by the BlazeOS. Now enjoy the Blaze the cat...`)
  - `blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/scrim.png` (`8x360` vertical alpha gradient `rgba(5,20,48,0)` -> `rgba(3,12,30,230)`)
  - `blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/blue-px.png` (`1x1` solid `#0f4d8f` for Theme B horizontal band)
  - `blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/border-px.png` (`1x1` solid `#1d6ec2` for Theme B 2px band borders)
  - `blazeos_custom_apps/usr/share/sounds/blazeos/nyan-cat.ogg` (Ogg Vorbis, >= 10s seamless chiptune loop)

- [ ] **Step 1: Write the failing test `tests/test_nyan_easter_assets.py`**

```python
import subprocess
from pathlib import Path
from PIL import Image

REPO_ROOT = Path(__file__).resolve().parent.parent
NYAN_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan"
AUDIO_PATH = REPO_ROOT / "blazeos_custom_apps/usr/share/sounds/blazeos/nyan-cat.ogg"
GEN_SCRIPT = REPO_ROOT / "scripts/generate_nyan_easter_assets.py"

def test_generator_script_exists_and_has_no_developer_paths():
    assert GEN_SCRIPT.is_file()
    text = GEN_SCRIPT.read_text(encoding="utf-8")
    assert "/home/" not in text

def test_sprite_dimensions_and_size_budget():
    expected = {
        **{f"cat-lo-{i}.png": (180, 115) for i in range(6)},
        **{f"cat-hi-{i}.png": (252, 161) for i in range(6)},
        **{f"star-lo-{i}.png": (35, 35) for i in range(6)},
        **{f"star-hi-{i}.png": (49, 49) for i in range(6)},
        "rainbow-lo-0.png": (80, 95),
        "rainbow-lo-1.png": (80, 95),
        "rainbow-hi-0.png": (112, 133),
        "rainbow-hi-1.png": (112, 133),
        "scrim.png": (8, 360),
        "blue-px.png": (1, 1),
        "border-px.png": (1, 1),
    }
    total_bytes = 0
    for name, dims in expected.items():
        p = NYAN_DIR / name
        assert p.is_file(), f"Missing sprite: {name}"
        total_bytes += p.stat().st_size
        with Image.open(p) as im:
            assert im.size == dims, f"{name}: got {im.size}, expected {dims}"
            assert im.mode in ("RGBA", "P")
    for banner in ("banner-lo.png", "banner-hi.png"):
        p = NYAN_DIR / banner
        assert p.is_file(), f"Missing banner: {banner}"
        total_bytes += p.stat().st_size
        with Image.open(p) as im:
            assert im.width >= 500 and im.height >= 24
    assert total_bytes < 60 * 1024, f"Plymouth nyan delta too large: {total_bytes} bytes"

def test_cat_sprite_preserves_transparent_bg_and_both_eye_glints():
    with Image.open(NYAN_DIR / "cat-hi-0.png").convert("RGBA") as im:
        assert im.getpixel((0, 0))[3] == 0
        # Eye glints are pure white pixels in cat head area (grid cols 22..32, rows 10..14 at 7x scale)
        white_cols = sorted({
            x // 7 for y in range(10 * 7, 15 * 7) for x in range(20 * 7, 34 * 7)
            if im.getpixel((x, y)) == (255, 255, 255, 255)
        })
        assert len(white_cols) >= 2 and (white_cols[-1] - white_cols[0]) >= 5

def test_chiptune_ogg_valid_and_bounded():
    assert AUDIO_PATH.is_file()
    assert 20 * 1024 <= AUDIO_PATH.stat().st_size <= 400 * 1024
    out = subprocess.check_output([
        "ffprobe", "-v", "error",
        "-show_entries", "format=duration:stream=codec_name",
        "-of", "default=noprint_wrappers=1", str(AUDIO_PATH),
    ], text=True)
    assert "codec_name=vorbis" in out
    dur = float([l.split("=")[1] for l in out.splitlines() if l.startswith("duration=")][0])
    assert dur >= 10.0
```

- [ ] **Step 2: Run test to verify it fails**

Run: `python3 -m pytest tests/test_nyan_easter_assets.py -v`
Expected: FAIL (`scripts/generate_nyan_easter_assets.py` and generated assets do not exist yet).

- [ ] **Step 3: Implement `scripts/generate_nyan_easter_assets.py` and run it**

Implement deterministic functions in `scripts/generate_nyan_easter_assets.py`:
- `decode_cat_rle(rle: str) -> list[list[int]]` decoding the 6 verbatim `36x23` RLE strings from Spec §9.1 with the 8-color `CAT_PAL`.
- `render_cat_sprites(out_dir: Path)` saving `cat-lo-{0..5}.png` (`cell=5`) and `cat-hi-{0..5}.png` (`cell=7`) via `Image.Resampling.NEAREST`, optimized PNG.
- `render_star_sprites(out_dir: Path)` rendering Spec §9.2 `7x7` pure-white bitmaps at `cell=5` (`35x35`) and `cell=7` (`49x49`).
- `render_rainbow_tiles(out_dir: Path)` rendering `rainbow-{lo,hi}-{0,1}.png` (`16*cell` wide x `19*cell` tall: left `8*cell` half-segment at `y_shift=0`, right `8*cell` half-segment at `y_shift=cell`, swapped for phase `1`, 6 bands of height `3*cell` in Spec §9.4 colors).
- `render_banners(out_dir: Path)` rendering crisp bold monospace text `"Your computer has been upgraded by the BlazeOS. Now enjoy the Blaze the cat..."` on `#f2f2f2` (`banner-lo.png` at 14px font / 30px height, `banner-hi.png` at 18px font / 38px height, locating DejaVuSansMono-Bold / LiberationMono-Bold / Pillow fallback cleanly without hardcoded `/home/` paths).
- `render_scrim(out_dir: Path)` rendering `8x360` RGBA vertical gradient from `(5, 20, 48, 0)` at top to `(3, 12, 30, 230)` at bottom, plus `blue-px.png` (`1x1` `#0f4d8f`) and `border-px.png` (`1x1` `#1d6ec2`).
- `synthesize_chiptune_ogg(out_path: Path)` synthesizing a seamless ~14-second upbeat 142 BPM original 8-bit chiptune loop (square-wave melody + triangle bass + crisp short noise hi-hat ticks, sample rate 22050 Hz mono, zero-crossing loop boundary, peak normalized to 0.55) via stdlib `wave`/`math`/`struct` and encoding to Ogg Vorbis (`libvorbis -q:a 3`) with `ffmpeg`.
- Run `python3 scripts/generate_nyan_easter_assets.py`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `python3 -m pytest tests/test_nyan_easter_assets.py -v`
Expected: PASS (4 passed; total `nyan/` PNG bytes < 60 KiB; Ogg Vorbis duration >= 10s).

- [ ] **Step 5: Commit**

```bash
git add scripts/generate_nyan_easter_assets.py \
  blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan \
  blazeos_custom_apps/usr/share/sounds/blazeos/nyan-cat.ogg \
  tests/test_nyan_easter_assets.py
git commit -m "feat(plymouth): add deterministic Nyan Cat pixel sprites and 8-bit chiptune generator"
```

---

### Task 2: Persistent Config & Privilege Boundary Helper (`easter-eggs.conf` & `blazeos-update`)

**Files:**
- Create: `blazeos_custom_apps/etc/blazeos/easter-eggs.conf`
- Modify: `blazeos_custom_apps/usr/libexec/blazeos-update:1-69`
- Test: `tests/test_blazeos_update_easter.py`

**Interfaces:**
- Consumes: Nothing from Task 1.
- Produces:
  - Config format `/etc/blazeos/easter-eggs.conf`:
    ```ini
    [easter-eggs]
    nyan_update=auto
    chance_percent=20
    ```
  - CLI subcommands on `/usr/libexec/blazeos-update`:
    - `easter-egg-status` -> exits 0, stdout is strictly one of `auto`, `always`, `off` (unprivileged read allowed; falls back to `auto` if file missing/corrupt).
    - `easter-egg-set <auto|always|off>` -> requires `id -u == 0` (except explicit non-root test harness `BLAZEOS_UPDATE_TEST_MODE=1` with `BLAZEOS_EASTER_CONF=<tmp>`), rejects invalid values with exit `64`, atomically writes config (`0644`) preserving valid `chance_percent` (clamped `1..100`, default `20`), and runs `restorecon` best-effort.

- [ ] **Step 1: Write the failing test `tests/test_blazeos_update_easter.py`**

```python
import os, subprocess
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
HELPER = REPO_ROOT / "blazeos_custom_apps/usr/libexec/blazeos-update"
DEFAULT_CONF = REPO_ROOT / "blazeos_custom_apps/etc/blazeos/easter-eggs.conf"

def _run_helper(args, conf_path):
    env = os.environ.copy()
    env["BLAZEOS_UPDATE_TEST_MODE"] = "1"
    env["BLAZEOS_EASTER_CONF"] = str(conf_path)
    return subprocess.run(["bash", str(HELPER), *args], env=env, capture_output=True, text=True)

def test_default_config_shipped_with_auto_and_20_percent():
    text = DEFAULT_CONF.read_text(encoding="utf-8")
    assert "nyan_update=auto" in text
    assert "chance_percent=20" in text

def test_status_defaults_to_auto_when_missing_or_corrupt(tmp_path):
    missing = tmp_path / "missing.conf"
    r = _run_helper(["easter-egg-status"], missing)
    assert r.returncode == 0 and r.stdout.strip() == "auto"

    corrupt = tmp_path / "corrupt.conf"
    corrupt.write_text("nyan_update=bogus_value\nchance_percent=abc\n", encoding="utf-8")
    r2 = _run_helper(["easter-egg-status"], corrupt)
    assert r2.returncode == 0 and r2.stdout.strip() == "auto"

def test_set_and_get_valid_modes_preserving_chance_percent(tmp_path):
    conf = tmp_path / "easter-eggs.conf"
    conf.write_text("[easter-eggs]\nnyan_update=auto\nchance_percent=25\n", encoding="utf-8")
    for mode in ("always", "off", "auto"):
        r = _run_helper(["easter-egg-set", mode], conf)
        assert r.returncode == 0, r.stderr
        assert _run_helper(["easter-egg-status"], conf).stdout.strip() == mode
        assert "chance_percent=25" in conf.read_text(encoding="utf-8")

def test_set_rejects_invalid_and_injection_values(tmp_path):
    conf = tmp_path / "easter-eggs.conf"
    for bad in ("", "on", "always;rm -rf /", "../etc/passwd", "AUTO"):
        r = _run_helper(["easter-egg-set", bad], conf)
        assert r.returncode == 64
        assert not conf.exists()

def test_set_sanitizes_out_of_range_chance_percent(tmp_path):
    conf = tmp_path / "easter-eggs.conf"
    conf.write_text("[easter-eggs]\nnyan_update=auto\nchance_percent=999\n", encoding="utf-8")
    r = _run_helper(["easter-egg-set", "always"], conf)
    assert r.returncode == 0
    assert "chance_percent=20" in conf.read_text(encoding="utf-8")
```

- [ ] **Step 2: Run test to verify it fails**

Run: `python3 -m pytest tests/test_blazeos_update_easter.py -v`
Expected: FAIL (`easter-eggs.conf` missing; `blazeos-update` rejects unknown subcommand).

- [ ] **Step 3: Create `blazeos_custom_apps/etc/blazeos/easter-eggs.conf` and extend `blazeos_custom_apps/usr/libexec/blazeos-update`**

- Create `blazeos_custom_apps/etc/blazeos/easter-eggs.conf` matching Spec §5.3 (`nyan_update=auto`, `chance_percent=20`).
- Update `blazeos_custom_apps/usr/libexec/blazeos-update`:
  - Allow `easter-egg-status` to run without root (`id -u != 0`).
  - Keep root check (`id -u -ne 0 -> exit 77`) for all mutating commands unless `BLAZEOS_UPDATE_TEST_MODE=1` AND `id -u != 0` (when `id -u == 0`, always ignore `BLAZEOS_EASTER_CONF` and write strictly to `/etc/blazeos/easter-eggs.conf`!).
  - Implement `easter-egg-status` and `easter-egg-set <auto|always|off>` with atomic temp-file + `mv`, `chmod 0644`, preserved valid integer `chance_percent` (`1..100`, fallback `20`), and best-effort `restorecon`.
  - Update usage string to include `easter-egg-status|easter-egg-set <auto|always|off>`.

- [ ] **Step 4: Run tests and bash syntax check**

Run: `bash -n blazeos_custom_apps/usr/libexec/blazeos-update && python3 -m pytest tests/test_blazeos_update_easter.py -v`
Expected: PASS (5 passed).

- [ ] **Step 5: Commit**

```bash
git add blazeos_custom_apps/etc/blazeos/easter-eggs.conf \
  blazeos_custom_apps/usr/libexec/blazeos-update \
  tests/test_blazeos_update_easter.py
git commit -m "feat(update): add easter-eggs.conf and blazeos-update privilege subcommands"
```

---

### Task 3: Unified Passive Input & ALSA Audio Controller (`blazeos-offline-easter-ctl`) and Offline Update Hook

**Files:**
- Create: `blazeos_custom_apps/usr/libexec/blazeos-offline-easter-ctl`
- Modify: `blazeos_custom_apps/usr/libexec/blazeos-offline-update:1-62`
- Test: `tests/test_offline_easter_ctl.py`

**Interfaces:**
- Consumes:
  - `/etc/blazeos/easter-eggs.conf` (Task 2)
  - `/usr/share/sounds/blazeos/nyan-cat.ogg` (Task 1)
- Produces:
  - Executable Python module `/usr/libexec/blazeos-offline-easter-ctl` (`#!/usr/bin/python3`, stdlib-only) exposing testable helpers when imported via `importlib`:
    - `load_config(path: Path) -> tuple[str, int]` (returns `(mode, chance_percent)` with safe fallback `("auto", 20)`)
    - `decide_initial_active(mode: str, chance_percent: int, rng: random.Random) -> bool`
    - `EasterEggController(initial_active: bool, emitter: Callable[[str], None], audio: AudioBackend)` with `.handle_key(code: int, value: int) -> None` and `.shutdown() -> None`
    - `parse_input_event(raw: bytes) -> tuple[int, int, int] | None` (`struct.Struct('llHHI')` -> `(ev_type, code, value)`)
    - `AlsaAudioPlayer(ogg_path: Path)` with `.start() -> bool` and `.stop() -> None`
  - Emitted Plymouth status tokens (via `/usr/bin/plymouth update --status=<token>`):
    - `blazeos-easter:on`, `blazeos-easter:off`
    - `blazeos-theme:classic`, `blazeos-theme:band`, `blazeos-theme:obsidian`
    - `blazeos-audio:on`, `blazeos-audio:off`

- [ ] **Step 1: Write the failing test `tests/test_offline_easter_ctl.py`**

```python
import importlib.machinery, importlib.util, random, struct, subprocess
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
CTL_PATH = REPO_ROOT / "blazeos_custom_apps/usr/libexec/blazeos-offline-easter-ctl"
OFFLINE_SCRIPT = REPO_ROOT / "blazeos_custom_apps/usr/libexec/blazeos-offline-update"

def _load_ctl():
    loader = importlib.machinery.SourceFileLoader("easter_ctl", str(CTL_PATH))
    spec = importlib.util.spec_from_loader("easter_ctl", loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod

class DummyAudio:
    def __init__(self, succeed=True):
        self.playing = False
        self.starts = 0
        self.stops = 0
        self.succeed = succeed
    def start(self):
        self.starts += 1
        self.playing = self.succeed
        return self.succeed
    def stop(self):
        self.stops += 1
        self.playing = False

def test_config_fallback_and_initial_roll(tmp_path):
    ctl = _load_ctl()
    assert ctl.load_config(tmp_path / "missing.conf") == ("auto", 20)
    bad = tmp_path / "bad.conf"
    bad.write_text("[easter-eggs]\nnyan_update=nope\nchance_percent=999\n", encoding="utf-8")
    assert ctl.load_config(bad) == ("auto", 20)
    assert ctl.decide_initial_active("always", 20, random.Random(0)) is True
    assert ctl.decide_initial_active("off", 100, random.Random(0)) is False
    hits = sum(ctl.decide_initial_active("auto", 20, random.Random(s)) for s in range(1000))
    assert 150 <= hits <= 250

def test_f2_f3_ignored_when_off_and_nyan_toggles_and_stops_audio():
    ctl = _load_ctl()
    events, audio = [], DummyAudio()
    c = ctl.EasterEggController(initial_active=False, emitter=events.append, audio=audio)
    events.clear()
    # F2 (60) and F3 (61) must be no-op while OFF
    c.handle_key(60, 1)
    c.handle_key(61, 1)
    assert events == [] and not audio.playing
    # Type 'nyan' (49, 21, 30, 49) -> activates Theme C, audio still OFF
    for code in (49, 21, 30, 49):
        c.handle_key(code, 1)
    assert "blazeos-easter:on" in events
    assert "blazeos-theme:classic" in events
    assert not audio.playing
    # F2 cycles classic -> band -> obsidian -> classic
    events.clear()
    c.handle_key(60, 1)
    assert events == ["blazeos-theme:band"]
    c.handle_key(60, 1)
    assert events[-1] == "blazeos-theme:obsidian"
    c.handle_key(60, 1)
    assert events[-1] == "blazeos-theme:classic"
    # F3 toggles audio ON, then 'nyan' OFF must immediately stop audio!
    events.clear()
    c.handle_key(61, 1)
    assert audio.playing and events == ["blazeos-audio:on"]
    events.clear()
    for code in (49, 21, 30, 49):
        c.handle_key(code, 1)
    assert not audio.playing
    assert "blazeos-audio:off" in events
    assert "blazeos-easter:off" in events

def test_parse_input_event_and_missing_hardware_graceful(tmp_path):
    ctl = _load_ctl()
    raw = struct.pack("llHHI", 100, 200, 1, 61, 1)
    assert ctl.parse_input_event(raw) == (1, 61, 1)
    assert ctl.parse_input_event(b"short") is None
    player = ctl.AlsaAudioPlayer(tmp_path / "missing.ogg")
    assert player.start() is False
    player.stop()

def test_offline_update_script_hooks_controller_and_traps_cleanup():
    text = OFFLINE_SCRIPT.read_text(encoding="utf-8")
    assert "/usr/libexec/blazeos-offline-easter-ctl" in text
    assert "trap " in text
    assert subprocess.run(["bash", "-n", str(OFFLINE_SCRIPT)]).returncode == 0
```

- [ ] **Step 2: Run test to verify it fails**

Run: `python3 -m pytest tests/test_offline_easter_ctl.py -v`
Expected: FAIL (`blazeos-offline-easter-ctl` does not exist).

- [ ] **Step 3: Implement `blazeos_custom_apps/usr/libexec/blazeos-offline-easter-ctl` and hook into `blazeos-offline-update`**

- Create `blazeos_custom_apps/usr/libexec/blazeos-offline-easter-ctl` (`chmod 0755`, shebang `#!/usr/bin/python3`):
  - `load_config` / `decide_initial_active` / `parse_input_event` / `EasterEggController` / `AlsaAudioPlayer`.
  - Passive keyboard discovery via `/sys/class/input/event*/device/capabilities/ev` & `key`, opening matching `/dev/input/event*` with `os.O_RDONLY | os.O_NONBLOCK` (never calling `EVIOCGRAB`); if zero keyboards exist, sleep cleanly on `select`/event until `SIGTERM` (0% CPU, zero crash).
  - `AlsaAudioPlayer.start()` checks `ogg_path.is_file()` and `/dev/snd` presence, best-effort unmutes `Master`/`Speaker`/`Headphone`/`PCM` capped at `65%` via `amixer`, picks first analog/HDA/USB `aplay -l` device (falling back to `default`), launches `ffmpeg -nostdin -loglevel error -stream_loop -1 -i <ogg> -f wav - | aplay -q -D <dev>` in its own process group (`start_new_session=True`), and `stop()` cleanly kills the process group (`SIGTERM` -> 0.5s -> `SIGKILL`).
  - CLI entrypoint supports `--config <path>` and `--audio <path>` flags, catches `SIGTERM`/`SIGINT` to call `controller.shutdown()` and exit `0`.
- Modify `blazeos_custom_apps/usr/libexec/blazeos-offline-update`:
  - After `plymouth_call system-update --progress=0`, if `[ -x /usr/libexec/blazeos-offline-easter-ctl ]`, launch it in background (`EASTER_CTL_PID=$!`) and register `cleanup_easter_ctl()` via `trap cleanup_easter_ctl EXIT TERM INT` (sends `TERM`, waits up to 1s, then `KILL`, ignoring errors so `$dnf_status` is preserved intact!).

- [ ] **Step 4: Run tests to verify they pass**

Run: `python3 -m pytest tests/test_offline_easter_ctl.py -v`
Expected: PASS (4 passed).

- [ ] **Step 5: Commit**

```bash
git add blazeos_custom_apps/usr/libexec/blazeos-offline-easter-ctl \
  blazeos_custom_apps/usr/libexec/blazeos-offline-update \
  tests/test_offline_easter_ctl.py
git commit -m "feat(update): add passive evdev/ALSA easter egg controller and offline-update hook"
```

---

### Task 4: Modular Plymouth Sprite Engine (`blazeos.script`)

**Files:**
- Modify: `blazeos_custom_apps/usr/share/plymouth/themes/blazeos/blazeos.script:1-296`
- Test: `tests/test_plymouth_easter_script.py`

**Interfaces:**
- Consumes:
  - PNG assets in `nyan/` from Task 1
  - IPC status tokens from Task 3 (`blazeos-easter:{on|off}`, `blazeos-theme:{classic|band|obsidian}`, `blazeos-audio:{on|off}`)
- Produces:
  - Updated `blazeos.script` rendering Normal boot (100% untouched), Normal offline update (100% untouched), and Easter Egg Themes `C` (`classic`), `B` (`band`), `A` (`obsidian`) with locked v2 coordinates (`70%` scale -> `lo` `cell=5` / `hi` `cell=7`, Y offset `+88px`, 26 full-screen 16:9 rapid stars, seamless wavy rainbow to `x = 0`, MEMZ top-left white-strip banner, `Secured by Blaze the Cat`, bottom-right `[F2] Tema / [F3] Ses` hint).

- [ ] **Step 1: Write the failing test `tests/test_plymouth_easter_script.py`**

```python
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
THEME_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/plymouth/themes/blazeos"
SCRIPT_PATH = THEME_DIR / "blazeos.script"

def test_script_handles_all_ipc_tokens_and_labels():
    src = SCRIPT_PATH.read_text(encoding="utf-8")
    for token in (
        "blazeos-easter:on", "blazeos-easter:off",
        "blazeos-theme:classic", "blazeos-theme:band", "blazeos-theme:obsidian",
        "blazeos-audio:on", "blazeos-audio:off",
        "Secured by Blaze the Cat",
        "[F2] Tema:", "[F3] Ses:",
    ):
        assert token in src, f"Missing token/copy in blazeos.script: {token}"

def test_script_lazy_loads_nyan_assets_and_references_existing_files():
    src = SCRIPT_PATH.read_text(encoding="utf-8")
    # Normal top-level init before functions must NOT eagerly Image("nyan/...")
    top_block = src.split("fun ", 1)[0]
    assert 'Image("nyan/' not in top_block
    # Every literal Image("nyan/...") path referenced in script must exist on disk
    for rel in re.findall(r'Image\("(nyan/[^"]+)"\)', src):
        assert (THEME_DIR / rel).is_file(), f"Referenced asset missing: {rel}"

def test_script_restores_black_bg_and_hides_easter_sprites_on_quit():
    src = SCRIPT_PATH.read_text(encoding="utf-8")
    quit_fn = src.split("fun quit_callback()", 1)[1].split("Plymouth.SetQuitFunction", 1)[0]
    assert "hide_easter_sprites()" in quit_fn
    assert "Window.SetBackgroundTopColor(0.0, 0.0, 0.0)" in src
    assert "Window.SetBackgroundTopColor(15 / 255" in src or "0.0588" in src
```

- [ ] **Step 2: Run test to verify it fails**

Run: `python3 -m pytest tests/test_plymouth_easter_script.py -v`
Expected: FAIL (IPC tokens and `hide_easter_sprites()` not in `blazeos.script`).

- [ ] **Step 3: Implement the modular Easter Egg renderer in `blazeos_custom_apps/usr/share/plymouth/themes/blazeos/blazeos.script`**

Key details pinned from Spec §5.1, §6.2, §9:
- State variables: `easter_active = 0`, `easter_theme = "classic"`, `easter_audio = 0`, `easter_loaded_tier = ""`, `easter_tick = 0`, `last_easter_step = -1`.
- `ensure_easter_assets(tier)` (called ONLY when `is_update && easter_active`, reloads cleanly if screen height crosses `900px` between `lo` and `hi`!): loads `nyan/cat-{tier}-{0..5}.png`, `nyan/star-{tier}-{0..5}.png`, `nyan/rainbow-{tier}-{0,1}.png`, `nyan/banner-{tier}.png`, `nyan/scrim.png`, `nyan/blue-px.png`, and `nyan/border-px.png`, and builds the 26 star specs using Spec §9.3 exact coordinates (`i = 0..25`), plus up to 16 horizontal rainbow tile sprites (`rainbow_tiles[0..15]`), Theme B solid blue band + 2px `#1d6ec2` border sprites (scaled from `blue-px.png` / `border-px.png`), Theme C bottom scrim sprite, MEMZ banner sprite, cat sprite, and bottom-right `[F2] / [F3]` hint sprite.
- `hide_easter_sprites()` sets opacity `0.0` on cat, banner, scrim, band/borders, all 26 stars, all rainbow tiles, and hint sprite, and resets `Window.SetBackgroundTopColor/BottomColor(0.0, 0.0, 0.0)`.
- `update_status_callback(text)` handles all 7 tokens cleanly:
  - `blazeos-easter:on` -> `easter_active = 1; layout();`
  - `blazeos-easter:off` -> `easter_active = 0; easter_audio = 0; hide_easter_sprites(); layout();`
  - `blazeos-theme:classic|band|obsidian` -> updates `easter_theme`, refreshes layout if `easter_active`
  - `blazeos-audio:on|off` -> updates `easter_audio`, refreshes hint text if `easter_active`
- Inside `layout()` when `is_update && easter_active`:
  - Lock animation step to `step = Math.Int(refresh_tick / 4)` (~12.5 FPS on Plymouth's 50 Hz refresh clock, avoiding redundant DRM blits on identical steps unless geometry/progress/theme changed).
  - Hide `logo` (`logo.SetOpacity(0.0)`), set Theme C blue background `(15/255, 77/255, 143/255)` or Theme B/A black `(0, 0, 0)`.
  - Position all 26 stars, seamless wavy rainbow tiles attached at `catX + 9 * cellPx` leftward to `x = 0`, cat at `catX = (sw - catW)/2 + catW * 0.08`, `catY = zoneTop + (zoneH - catH)/2 + 52 * uiScale`, banner at `(14 * uiScale, 14 * uiScale)`, bottom scrim (Theme C only), lower update UI (`titleY = sh/2 + 115 * uiScale`), footer `"Secured by Blaze the Cat"`, and bottom-right hint `[F2] Tema: <C (Mavi Uzay)|B (Mavi Şerit)|A (Siyah Uzay)>  ·  [F3] Ses: <KAPALI|AÇIK>`.
- Inside `layout()` when `is_update && !easter_active`: call `hide_easter_sprites()` once on transition, keep exact original BlazeOS update layout (`logo-glow.png`, `Secured by Blaze`).
- Inside `quit_callback()`: call `hide_easter_sprites()` in addition to existing sprite hides.

- [ ] **Step 4: Run tests to verify they pass**

Run: `python3 -m pytest tests/test_plymouth_easter_script.py -v`
Expected: PASS (3 passed).

- [ ] **Step 5: Commit**

```bash
git add blazeos_custom_apps/usr/share/plymouth/themes/blazeos/blazeos.script \
  tests/test_plymouth_easter_script.py
git commit -m "feat(plymouth): add lazy-loaded Nyan Cat update renderer with F2 themes and F3 hint"
```

---

### Task 5: Blaze House 7-Click Secret Unlock UI, Tauri Commands & Podman Container Build

**Files:**
- Modify: `${BLAZE_HOUSE_DIR:-../blaze-house}/modern-ui/src-tauri/src/commands/system_actions.rs`
- Modify: `${BLAZE_HOUSE_DIR:-../blaze-house}/modern-ui/src-tauri/src/lib.rs`
- Modify: `${BLAZE_HOUSE_DIR:-../blaze-house}/modern-ui/src/services/tauriBridge.ts`
- Modify: `${BLAZE_HOUSE_DIR:-../blaze-house}/modern-ui/src/views/SystemUpdateView.tsx`
- Modify (synced artifact): `blazeos_custom_apps/usr/bin/blaze-house`

**Interfaces:**
- Consumes:
  - `/etc/blazeos/easter-eggs.conf` (Task 2)
  - `pkexec /usr/libexec/blazeos-update easter-egg-set <auto|always|off>` (Task 2)
- Produces:
  - Tauri commands: `get_easter_egg_mode() -> Result<String, String>` and `set_easter_egg_mode(mode: String) -> Result<String, String>`
  - TypeScript bridge exports: `type EasterEggMode = 'auto' | 'always' | 'off'`, `getEasterEggMode(): Promise<EasterEggMode>`, `setEasterEggMode(mode: EasterEggMode): Promise<EasterEggMode>`
  - Rebuilt Fedora 45 ELF binary synced into `blazeos_custom_apps/usr/bin/blaze-house`.

- [ ] **Step 1: Add Rust unit tests & command functions in `${BLAZE_HOUSE_DIR:-../blaze-house}/modern-ui/src-tauri/src/commands/system_actions.rs`**

Add pure helper `parse_easter_egg_mode(content: &str) -> String` (returns `"always"`, `"off"`, or fallback `"auto"`), `validate_easter_egg_mode(mode: &str) -> Result<&str, String>`, `#[tauri::command] pub async fn get_easter_egg_mode()`, and `#[tauri::command] pub async fn set_easter_egg_mode(mode: String)` invoking `pkexec /usr/libexec/blazeos-update easter-egg-set <mode>` (matching `run_blazeos_update_helper`). Add `#[cfg(test)] mod easter_egg_tests` testing missing/corrupt fallback to `"auto"`, valid `"always"`/`"off"`/`"auto"`, and rejection of invalid/injection strings. Register both commands in `src-tauri/src/lib.rs`.

- [ ] **Step 2: Add TypeScript bridge & 7-click secret UI in `tauriBridge.ts` and `SystemUpdateView.tsx`**

- In `src/services/tauriBridge.ts`: export `EasterEggMode`, `getEasterEggMode`, `setEasterEggMode`.
- In `src/views/SystemUpdateView.tsx` (Fedora mode):
  - Track clicks on `<h1>Güncellemeler</h1>` with a rolling 4000 ms reset timer (`clickCount` 1..7). Show subtle hint on clicks 5–6 (`"Gizli ayarı açmak için N tık kaldı…"`), unlock on click 7, and persist discovery under `localStorage.setItem('blazehouse_nyan_unlocked', '1')`.
  - Load `getEasterEggMode()` on mount; auto-reveal card if `mode !== 'auto'` or `localStorage` flag is set.
  - Render hidden `M3Card` titled **"Blaze the Cat Güncelleme Modu"** with 3 buttons (`Otomatik (%20 Şans)`, `Her Zaman Açık`, `Kapalı (Yalnızca 'nyan' tuşu)`), short hint explaining `nyan` / `F2` / `F3`, loading state, and error display.

- [ ] **Step 3: Build frontend & Rust release binary inside ephemeral Fedora 45 Podman containers and run Rust unit tests**

Run frontend build (ephemeral `localhost/blaze-f45-node`):
```bash
BLAZE_HOUSE_DIR="$(realpath "${BLAZE_HOUSE_DIR:-../blaze-house}")"
podman run --rm -v "$BLAZE_HOUSE_DIR/modern-ui:/src:Z" -w /src localhost/blaze-f45-node:latest \
  bash -euo pipefail -c 'npm ci && npm run build'
```
Run Rust tests + release build (ephemeral `localhost/blaze-f45-rust` with transient Tauri `-devel` packages):
```bash
podman run --rm -v "$BLAZE_HOUSE_DIR/modern-ui:/src:Z" -w /src/src-tauri localhost/blaze-f45-rust:latest \
  bash -euo pipefail -c '
    dnf -y -q --setopt=ip_resolve=4 install webkit2gtk4.1-devel gtk3-devel libsoup3-devel librsvg2-devel >/dev/null
    cargo test easter_egg_tests
    cargo build --release
  '
```
Expected: `npm run build` succeeds with 0 TypeScript errors, `cargo test easter_egg_tests` passes, and `target/release/blaze-house` is produced.

- [ ] **Step 4: Sync compiled binary into `BlazeFedora` overlay and verify ELF**

Copy `"$BLAZE_HOUSE_DIR/modern-ui/src-tauri/target/release/blaze-house"` to `blazeos_custom_apps/usr/bin/blaze-house`, `chmod 0755`, verify `file blazeos_custom_apps/usr/bin/blaze-house` reports `ELF 64-bit LSB pie executable, x86-64`, and verify `strings` contains `get_easter_egg_mode` and zero `/home/` developer paths.

- [ ] **Step 5: Commit in `blaze-house` and `BlazeFedora`**

Commit source changes in `"$BLAZE_HOUSE_DIR"` and updated binary in `BlazeFedora`:
```bash
git -C "$BLAZE_HOUSE_DIR" add modern-ui/src-tauri/src/commands/system_actions.rs \
  modern-ui/src-tauri/src/lib.rs modern-ui/src/services/tauriBridge.ts modern-ui/src/views/SystemUpdateView.tsx
git -C "$BLAZE_HOUSE_DIR" commit -m "feat(update): add 7-click secret Blaze the Cat offline update easter egg setting"
git add blazeos_custom_apps/usr/bin/blaze-house
git commit -m "chore(blaze-house): sync rebuilt Fedora 45 binary with secret easter egg unlock"
```

---

### Task 6: RPM Packaging, Ownership Manifest, SELinux Labels, `initrd` & ISO Build

**Files:**
- Modify: `packaging/specs/solarui-config.spec` (bump Release + changelog)
- Modify: `packaging/specs/blaze-tools.spec` (add `%attr(0755,root,root) /usr/libexec/blazeos-offline-easter-ctl`, bump Release + changelog)
- Modify: `packaging/specs/blaze-release.spec` (add `%config(noreplace) /etc/blazeos/easter-eggs.conf`, bump Release + changelog)
- Modify: `packaging/specs/blaze-house.spec` (bump Release + changelog)
- Modify: `packaging/ownership-manifest.yaml` (add `usr/libexec/blazeos-offline-easter-ctl` under `blaze-tools` and `etc/blazeos/easter-eggs.conf` under `blaze-release`)
- Modify: `packaging/packages.json` (add `/usr/libexec/blazeos-offline-easter-ctl` to `blaze-tools` and `/etc/blazeos/easter-eggs.conf` to `blaze-release`)
- Modify: `SOURCES.md` (note deterministic first-party `generate_nyan_easter_assets.py` sprite + chiptune synthesis)
- Modify: `build_f45_final.sh` (add syntax check, `chmod 0755`, and `bin_t` SELinux label for `blazeos-offline-easter-ctl`; `etc_t` SELinux label for `etc/blazeos/easter-eggs.conf`)

- [ ] **Step 1: Update specs, ownership manifest, `packages.json`, `SOURCES.md`, and `build_f45_final.sh`**

Make exact updates listed above (no emojis, valid RPM changelog dates matching `2026-12-02`).

- [ ] **Step 2: Run ownership audit and RPM build/signing verification**

Run: `python3 packaging/check_ownership.py && bash packaging/build-rpms.sh`
Expected: `check_ownership.py` exits 0 with 0 unowned files; `build-rpms.sh` builds all RPMs cleanly, passes `rpm -K` and `%{OPENPGP:pgpsig}` EdDSA signature verification.

- [ ] **Step 3: Rebuild patched `initrd` and verify `nyan-cat.ogg` is NOT inside `initrd`**

Run `scripts/patch_f45_initrd.sh` (or via `build_f45_final.sh`) and inspect the patched initrd file listing:
- `usr/share/plymouth/themes/blazeos/nyan/cat-hi-0.png` IS present
- `usr/share/sounds/blazeos/nyan-cat.ogg` is NOT present (0 bytes added to initrd)

- [ ] **Step 4: Rebuild the Fedora 45 Blaze SolarEvolution ISO**

Run: `sudo bash build_f45_final.sh` (or repo's standard ISO build invocation) and verify `Blaze-SolarEvolution-5.05.1-RC-x86_64.iso` and relative-path `.sha256` (no `/home/` paths!).

- [ ] **Step 5: Commit packaging and build script updates**

```bash
git add packaging/specs/solarui-config.spec packaging/specs/blaze-tools.spec \
  packaging/specs/blaze-release.spec packaging/specs/blaze-house.spec \
  packaging/ownership-manifest.yaml packaging/packages.json SOURCES.md build_f45_final.sh
git commit -m "chore(packaging): package Nyan Cat offline update easter egg and update SELinux labels"
```

---

### Task 7: Mandatory Live QEMU Verification (Legacy BIOS + UEFI OVMF) & Visual Screenshot Audit

**Files:**
- Modify/Verify: Run `tests/e2e/run_e2e.py` and dedicated QEMU Plymouth offline-update + Blaze House visual verification script in scratch/tests.

- [ ] **Step 1: Run full unit test suite**

Run: `python3 -m pytest tests/test_nyan_easter_assets.py tests/test_blazeos_update_easter.py tests/test_offline_easter_ctl.py tests/test_plymouth_easter_script.py -v`
Expected: All unit tests PASS.

- [ ] **Step 2: Run mandatory Legacy BIOS + UEFI OVMF E2E suite (`AGENTS.md`)**

Run: `LC_ALL=tr_TR.UTF-8 python3 -m tests.e2e.run_e2e --all --firmware both`
Expected: Existing boot splash (`anim-000..049`), SolarUI live desktop (no SDDM fallback), FireHub, and Anaconda WebUI checks all PASS on both BIOS and UEFI.

- [ ] **Step 3: Run live QEMU visual verification of Offline Update Easter Egg (Themes C/B/A, `nyan`, `F2`, `F3` audio, and Blaze House 7-click UI)**

Inside the live QEMU VM (with `-device intel-hda -device hda-duplex` audio device enabled), trigger Plymouth `updates` mode + `/usr/libexec/blazeos-offline-easter-ctl` and capture QEMU screendumps via QMP, inspecting EVERY screenshot visually with `read_file`:
1. Normal BlazeOS offline-update screen (blurred Blaze emblem + `Secured by Blaze`)
2. Easter Egg Theme C (`nyan` typed -> full-screen `#0f4d8f` blue space, `%70` scale, `+88px` Y offset, razor-sharp cat face with both eye glints, 26 stars, wide wavy rainbow to left edge, top-left MEMZ white strip, `Secured by Blaze the Cat`, `[F2] Tema: C (Mavi Uzay) · [F3] Ses: KAPALI`)
3. Theme B (`F2` sent via QMP -> panoramic blue space band)
4. Theme A (`F2` sent via QMP -> obsidian black space)
5. Audio ON (`F3` sent via QMP -> `[F3] Ses: AÇIK` on screen AND `pgrep -a aplay` / `ffmpeg` active in VM)
6. Toggle OFF (`nyan` sent via QMP -> returns to Normal BlazeOS update screen AND `aplay`/`ffmpeg` terminated)
7. Open Blaze House -> `Güncellemeler` -> click heading 7 times -> verify hidden *"Blaze the Cat Güncelleme Modu"* card appears and updates `/etc/blazeos/easter-eggs.conf`.

- [ ] **Step 4: Final clean-repo & privacy scan (`AGENTS.md`)**

Verify zero `/home/` paths in modified source/scripts/`.sha256`, zero emojis in docs/commits, clean `git status`, and all tests passing.
