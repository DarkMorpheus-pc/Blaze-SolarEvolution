#!/usr/bin/env python3
"""
Deterministic generator for BlazeOS SolarEvolution MEMZ / Blaze the Cat
(Nyan Cat) offline-update Plymouth sprites and original 8-bit chiptune loop.

Outputs:
  - blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/cat-{lo,hi}-{0..5}.png
  - blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/star-{lo,hi}-{0..5}.png
  - blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/rainbow-{lo,hi}-{0,1}.png
  - blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/banner-{lo,hi}.png
  - blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/scrim.png
  - blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/blue-px.png
  - blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan/border-px.png
  - blazeos_custom_apps/usr/share/sounds/blazeos/nyan-cat.ogg
"""

import math
from pathlib import Path
import random
import struct
import subprocess
import tempfile
import wave

from PIL import Image, ImageDraw, ImageFont

REPO_ROOT = Path(__file__).resolve().parent.parent
NYAN_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan"
AUDIO_PATH = REPO_ROOT / "blazeos_custom_apps/usr/share/sounds/blazeos/nyan-cat.ogg"

CAT_W = 36
CAT_H = 23

# Canonical 8-color palette (Spec Section 9.1)
CAT_PAL: dict[int, tuple[int, int, int, int]] = {
    0: (0, 0, 0, 0),          # transparent
    1: (255, 255, 255, 255),  # white eye glint
    2: (0, 0, 0, 255),        # black outline / eyes / nose / mouth
    3: (153, 153, 153, 255),  # cat gray
    4: (255, 153, 153, 255),  # blush pink
    5: (255, 204, 153, 255),  # pop-tart crust beige
    6: (255, 153, 255, 255),  # pop-tart frosting pink
    7: (255, 51, 153, 255),   # pop-tart sprinkles hot pink
}

# Canonical 6-frame 36x23 cat RLE strings (Spec Section 9.1)
CAT_FRAMES_RLE: tuple[str, ...] = (
    "045,217,018,2,517,2,016,2,53,613,53,2,015,2,52,66,7,62,7,65,52,2,015,2,5,62,7,614,5,2,015,2,5,611,22,6,7,62,5,2,02,22,011,2,5,610,2,32,2,63,5,2,0,2,32,2,010,2,5,66,7,63,2,33,2,62,5,22,33,2,010,2,5,610,2,34,24,34,2,010,2,5,63,7,66,2,312,2,08,23,5,67,7,6,2,314,2,05,22,32,2,5,6,7,67,2,33,1,2,35,1,2,32,2,04,2,34,2,5,69,2,33,22,33,2,3,22,32,2,03,2,32,24,5,65,7,63,2,3,42,39,42,2,03,2,32,2,02,2,52,6,7,66,2,3,42,3,2,32,2,32,2,3,42,2,04,22,03,2,53,68,2,33,27,32,2,010,22,511,2,310,2,010,2,32,222,011,2,32,2,0,2,32,2,06,2,32,2,0,2,32,2,012,23,03,23,07,23,02,23,078",
    "045,217,018,2,517,2,016,2,53,613,53,2,015,2,52,66,7,62,7,65,52,2,015,2,5,62,7,614,5,2,015,2,5,610,22,62,7,62,5,2,0,22,012,2,5,69,2,32,2,64,5,22,32,2,011,2,5,66,7,62,2,33,2,63,5,2,33,2,05,24,02,2,5,69,2,34,24,34,2,04,2,33,24,5,63,7,65,2,312,2,04,22,34,22,5,67,7,2,314,2,05,24,3,2,5,6,7,66,2,33,1,2,35,1,2,32,2,08,23,5,68,2,33,22,33,2,3,22,32,2,010,2,5,65,7,62,2,3,42,39,42,2,010,2,52,6,7,65,2,3,42,3,2,32,2,32,2,3,42,2,09,22,53,67,2,33,27,32,2,09,24,510,2,310,2,09,2,33,222,010,2,32,2,0,2,32,2,06,2,32,2,0,2,32,2,012,23,03,23,07,23,02,23,080",
    "045,217,018,2,517,2,016,2,53,613,53,2,015,2,52,66,7,62,7,65,52,2,015,2,5,62,7,67,22,65,5,2,0,22,012,2,5,69,2,32,2,6,7,62,5,22,32,2,011,2,5,69,2,33,2,63,5,2,33,2,06,22,03,2,5,66,7,62,2,34,24,34,2,05,2,32,2,02,2,5,69,2,312,2,05,2,32,24,5,63,7,64,2,314,2,05,2,34,2,5,67,7,2,33,1,2,35,1,2,32,2,06,22,32,2,5,6,7,66,2,33,22,33,2,3,22,32,2,08,23,5,68,2,3,42,39,42,2,010,2,5,65,7,62,2,3,42,3,2,32,2,32,2,3,42,2,010,2,52,6,7,66,2,33,27,32,2,010,22,53,68,2,310,2,010,2,3,22,511,210,010,2,33,218,3,2,012,2,32,2,0,2,32,2,06,2,32,2,0,2,32,2,012,23,02,23,07,23,03,23,080",
    "09,217,018,2,517,2,016,2,53,613,53,2,015,2,52,66,7,62,7,65,52,2,015,2,5,62,7,614,5,2,015,2,5,610,22,62,7,62,5,2,0,22,012,2,5,69,2,32,2,64,5,22,32,2,05,24,02,2,5,66,7,62,2,33,2,63,5,2,33,2,05,2,32,22,0,2,5,69,2,34,24,34,2,05,22,32,23,5,63,7,65,2,312,2,06,22,32,22,5,67,7,2,314,2,06,22,32,2,5,6,7,66,2,33,1,2,35,1,2,32,2,07,24,5,68,2,33,22,33,2,3,22,32,2,09,22,5,65,7,62,2,3,42,39,42,2,010,2,52,6,7,65,2,3,42,3,2,32,2,32,2,3,42,2,010,2,53,67,2,33,27,32,2,010,23,510,2,310,2,010,2,33,221,011,2,32,22,0,2,32,2,05,2,32,2,0,2,32,2,012,24,02,23,07,23,02,22,0116",
    "09,217,018,2,517,2,016,2,53,613,53,2,015,2,52,66,7,62,7,65,52,2,015,2,5,62,7,614,5,2,015,2,5,611,22,6,7,62,5,2,02,22,011,2,5,610,2,32,2,63,5,2,0,2,32,2,010,2,5,66,7,63,2,33,2,62,5,22,33,2,05,22,03,2,5,610,2,34,24,34,2,04,2,32,2,02,2,5,63,7,66,2,312,2,04,2,32,24,5,67,7,6,2,314,2,04,2,34,2,5,6,7,67,2,33,1,2,35,1,2,32,2,05,22,32,2,5,69,2,33,22,33,2,3,22,32,2,07,23,5,65,7,63,2,3,42,39,42,2,09,2,52,6,7,66,2,3,42,3,2,32,2,32,2,3,42,2,09,2,53,68,2,33,27,32,2,010,22,511,2,310,2,010,2,32,222,011,2,32,2,0,2,32,2,06,2,32,2,0,2,32,2,012,23,03,23,07,23,02,23,0114",
    "045,217,018,2,517,2,016,2,53,613,53,2,015,2,52,66,7,62,7,65,52,2,015,2,5,62,7,614,5,2,015,2,5,611,22,6,7,62,5,2,02,22,011,2,5,610,2,32,2,63,5,2,0,2,32,2,010,2,5,66,7,63,2,33,2,62,5,22,33,2,010,2,5,610,2,34,24,34,2,010,2,5,63,7,66,2,312,2,09,22,5,67,7,6,2,314,2,05,25,5,6,7,67,2,33,1,2,35,1,2,32,2,03,22,34,2,5,69,2,33,22,33,2,3,22,32,2,03,2,33,23,5,65,7,63,2,3,42,39,42,2,04,24,0,2,52,6,7,66,2,3,42,3,2,32,2,32,2,3,42,2,09,2,53,68,2,33,27,32,2,010,22,511,2,310,2,011,2,3,222,012,2,32,2,0,2,32,2,06,2,32,2,0,2,32,2,012,23,03,23,07,23,02,23,077",
)

# Canonical 6-frame 7x7 twinkling star pixel coordinates (Spec Section 9.2)
STAR_FRAMES: tuple[list[tuple[int, int]], ...] = (
    [(3, 3)],
    [(3, 2), (3, 4), (2, 3), (4, 3)],
    [(3, 1), (3, 2), (3, 4), (3, 5), (1, 3), (2, 3), (4, 3), (5, 3)],
    [(3, 0), (3, 1), (3, 3), (3, 5), (3, 6), (0, 3), (1, 3), (5, 3), (6, 3)],
    [(3, 0), (3, 6), (0, 3), (6, 3), (1, 1), (5, 1), (1, 5), (5, 5)],
    [(3, 0), (3, 6), (0, 3), (6, 3)],
)

# Canonical 6-band rainbow colors top-to-bottom (Spec Section 9.4)
RAINBOW_BANDS: tuple[tuple[int, int, int, int], ...] = (
    (255, 0, 0, 255),    # #ff0000
    (255, 153, 0, 255),  # #ff9900
    (255, 255, 0, 255),  # #ffff00
    (51, 255, 0, 255),   # #33ff00
    (0, 153, 255, 255),  # #0099ff
    (102, 51, 255, 255), # #6633ff
)

TIERS: tuple[tuple[str, int], ...] = (("lo", 5), ("hi", 7))

BANNER_TEXT = (
    "Your computer has been upgraded by the BlazeOS. Now enjoy the Blaze the cat..."
)

MONO_FONT_CANDIDATES: tuple[str, ...] = (
    "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono-Bold.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
    "/usr/share/fonts/liberation-mono-fonts/LiberationMono-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationMono-Bold.ttf",
    "/usr/share/fonts/adwaita-mono-fonts/AdwaitaMono-Bold.ttf",
)


def decode_cat_rle(rle: str) -> list[list[int]]:
    """Decode a canonical 36x23 comma-separated RLE string into palette indices."""
    flat: list[int] = []
    for token in rle.split(","):
        digit = int(token[0])
        run = int(token[1:]) if len(token) > 1 else 1
        flat.extend([digit] * run)
    if len(flat) != CAT_W * CAT_H:
        raise ValueError(f"Expected {CAT_W * CAT_H} cells, decoded {len(flat)}")
    return [flat[row * CAT_W : (row + 1) * CAT_W] for row in range(CAT_H)]


def render_cat_sprites(out_dir: Path) -> None:
    """Render 6-frame transparent cat sprites for lo (5x) and hi (7x) tiers."""
    for idx, rle in enumerate(CAT_FRAMES_RLE):
        grid = decode_cat_rle(rle)
        base = Image.new("RGBA", (CAT_W, CAT_H), (0, 0, 0, 0))
        px = base.load()
        for y in range(CAT_H):
            for x in range(CAT_W):
                px[x, y] = CAT_PAL[grid[y][x]]
        for tier, cell in TIERS:
            scaled = base.resize(
                (CAT_W * cell, CAT_H * cell), Image.Resampling.NEAREST
            )
            scaled.save(
                out_dir / f"cat-{tier}-{idx}.png",
                format="PNG",
                optimize=True,
                compress_level=9,
            )


def render_star_sprites(out_dir: Path) -> None:
    """Render 6-frame 7x7 pure-white star sprites for lo (35x35) and hi (49x49)."""
    for idx, coords in enumerate(STAR_FRAMES):
        base = Image.new("RGBA", (7, 7), (0, 0, 0, 0))
        px = base.load()
        for x, y in coords:
            px[x, y] = (255, 255, 255, 255)
        for tier, cell in TIERS:
            scaled = base.resize((7 * cell, 7 * cell), Image.Resampling.NEAREST)
            scaled.save(
                out_dir / f"star-{tier}-{idx}.png",
                format="PNG",
                optimize=True,
                compress_level=9,
            )


def render_rainbow_tiles(out_dir: Path) -> None:
    """Render 2-phase seamless 16*cell x 19*cell wavy 6-band rainbow tiles."""
    for tier, cell in TIERS:
        tile_w = 16 * cell
        tile_h = 19 * cell
        seg_w = 8 * cell
        band_h = 3 * cell
        for phase in (0, 1):
            img = Image.new("RGBA", (tile_w, tile_h), (0, 0, 0, 0))
            draw = ImageDraw.Draw(img)
            for seg in (0, 1):
                x0 = seg * seg_w
                x1 = x0 + seg_w - 1
                y_shift = cell if (seg ^ phase) == 1 else 0
                for b_idx, color in enumerate(RAINBOW_BANDS):
                    y0 = y_shift + b_idx * band_h
                    y1 = y0 + band_h - 1
                    draw.rectangle((x0, y0, x1, y1), fill=color)
            img.save(
                out_dir / f"rainbow-{tier}-{phase}.png",
                format="PNG",
                optimize=True,
                compress_level=9,
            )


def _load_bold_mono_font(size: int) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    for candidate in MONO_FONT_CANDIDATES:
        p = Path(candidate)
        if p.is_file():
            return ImageFont.truetype(str(p), size=size)
    return ImageFont.load_default(size=size)


def render_banners(out_dir: Path) -> None:
    """Render crisp bold monospace MEMZ banner strips on #f2f2f2."""
    specs = (
        ("lo", 14, 30, 10),
        ("hi", 18, 38, 14),
    )
    for tier, font_size, height, pad_x in specs:
        font = _load_bold_mono_font(font_size)
        probe = Image.new("RGBA", (1, 1))
        probe_draw = ImageDraw.Draw(probe)
        bbox = probe_draw.textbbox((0, 0), BANNER_TEXT, font=font)
        text_w = bbox[2] - bbox[0]
        text_h = bbox[3] - bbox[1]
        width = max(500, text_w + 2 * pad_x)
        img = Image.new("RGBA", (width, height), (242, 242, 242, 255))
        draw = ImageDraw.Draw(img)
        tx = pad_x - bbox[0]
        ty = (height - text_h) // 2 - bbox[1]
        draw.text((tx, ty), BANNER_TEXT, font=font, fill=(0, 0, 0, 255))
        img.save(
            out_dir / f"banner-{tier}.png",
            format="PNG",
            optimize=True,
            compress_level=9,
        )


def render_scrim(out_dir: Path) -> None:
    """Render 8x360 bottom scrim gradient and 1x1 solid Theme B pixel tiles."""
    scrim = Image.new("RGBA", (8, 360), (0, 0, 0, 0))
    px = scrim.load()
    for y in range(360):
        t = y / 359.0
        r = int(round(5 + (3 - 5) * t))
        g = int(round(20 + (12 - 20) * t))
        b = int(round(48 + (30 - 48) * t))
        a = int(round(230 * t))
        for x in range(8):
            px[x, y] = (r, g, b, a)
    scrim.save(
        out_dir / "scrim.png", format="PNG", optimize=True, compress_level=9
    )

    blue_px = Image.new("RGBA", (1, 1), (15, 77, 143, 255))
    blue_px.save(
        out_dir / "blue-px.png", format="PNG", optimize=True, compress_level=9
    )

    border_px = Image.new("RGBA", (1, 1), (29, 110, 194, 255))
    border_px.save(
        out_dir / "border-px.png", format="PNG", optimize=True, compress_level=9
    )


def _midi_to_hz(midi: int) -> float:
    return 440.0 * (2.0 ** ((midi - 69) / 12.0))


# Exact 64-step 16th-note Nyan Cat main melody (Hz, 0.0 = rest) matching
# the approved HTML preview (step = 105 ms, B major / F# major).
NYAN_MELODY_HZ: tuple[float, ...] = (
    622.25, 659.25, 739.99, 0.0,    987.77, 0.0,    659.25, 622.25,
    659.25, 739.99, 987.77, 1108.73, 1244.51, 1108.73, 932.33, 987.77,
    739.99, 0.0,    622.25, 659.25, 739.99, 0.0,    987.77, 0.0,
    1108.73, 932.33, 987.77, 1108.73, 1318.51, 1244.51, 1318.51, 987.77,
    739.99, 0.0,    739.99, 739.99, 622.25, 659.25, 739.99, 0.0,
    659.25, 622.25, 554.37, 0.0,    554.37, 622.25, 659.25, 0.0,
    659.25, 622.25, 554.37, 493.88, 554.37, 622.25, 739.99, 830.61,
    622.25, 739.99, 554.37, 622.25, 493.88, 554.37, 493.88, 0.0,
)


def synthesize_chiptune_ogg(out_path: Path) -> None:
    """
    Synthesize the exact ~13.44s seamless 8-bit Nyan Cat chiptune loop
    (matching the HTML preview's 64-step 105ms square-wave melody repeated twice,
    accompanied by a subtle harmonized B-major triangle bassline and crisp percussion)
    to Ogg Vorbis.
    """
    sr = 22050
    step_s = 0.105             # Exact 105ms 16th-note step from the approved HTML preview
    loops = 2
    total_steps = len(NYAN_MELODY_HZ) * loops  # 128 steps = 13.44s
    n_samples = int(round(total_steps * step_s * sr))

    # Harmonized B-major / F#-major octave-jumping bass roots (1 chord per 4 steps = 16 chords/loop):
    # E2(40), F#2(42), D#2(39), G#2(44), C#2(37), F#2(42), F#2(42), B2(47),
    # B2(47), G#2(44), C#2(37), F#2(42), E2(40), G#2(44), F#2(42), B2(47)
    chord_roots = (
        40, 42, 39, 44, 37, 42, 42, 47,
        47, 44, 37, 42, 40, 44, 42, 47,
    )
    bass_notes: list[tuple[int, int, int]] = []
    for loop_idx in range(loops):
        loop_offset = loop_idx * len(NYAN_MELODY_HZ)
        for beat_idx, root in enumerate(chord_roots):
            st = loop_offset + beat_idx * 4
            bass_notes.append((st, 2, root))
            bass_notes.append((st + 2, 2, root + 12))

    buf = [0.0] * n_samples
    step_samples = n_samples / total_steps
    two_pi = 2.0 * math.pi
    nyquist_guard = 0.45 * sr

    # Render crisp band-limited square-wave lead matching the HTML preview's
    # exact notes, 105ms tempo, and bouncy staccato decay.
    for st in range(total_steps):
        freq = NYAN_MELODY_HZ[st % len(NYAN_MELODY_HZ)]
        if freq <= 0.0:
            continue
        i0 = int(round(st * step_samples))
        # Match HTML preview's 100ms note gate inside the 105ms step grid
        note_len = min(n_samples - i0, int(round(0.100 * sr)))
        if note_len <= 0:
            continue
        dur_s = note_len / sr
        harmonics = [h for h in (1, 3, 5, 7) if freq * h < nyquist_guard]
        for k in range(note_len):
            t = k / sr
            atk = min(1.0, t / 0.0025)
            rel = min(1.0, max(0.0, (dur_s - t) / 0.010))
            decay = 0.28 + 0.72 * math.exp(-t / 0.042)
            env = atk * rel * decay
            ph = two_pi * freq * t
            sq = sum(math.sin(h * ph) / h for h in harmonics) * (4.0 / math.pi)
            buf[i0 + k] += 0.48 * env * sq

    # Render supportive harmonized triangle bassline
    for st, dur_steps, midi in bass_notes:
        i0 = int(round(st * step_samples))
        i1 = min(n_samples, int(round((st + dur_steps) * step_samples)))
        freq = _midi_to_hz(midi)
        dur_s = max(1e-4, (i1 - i0) / sr)
        for i in range(i0, i1):
            t = (i - i0) / sr
            atk = min(1.0, t / 0.003)
            rel = min(1.0, max(0.0, (dur_s - t) / 0.012))
            env = atk * rel * (0.72 + 0.28 * math.exp(-t / 0.09))
            frac = (freq * t) % 1.0
            tri = 1.0 - 4.0 * abs(frac - 0.5)
            buf[i] += 0.22 * env * tri

    # Render crisp short noise hi-hat ticks on off-beats and subtle snare accents
    rng = random.Random(20261203)
    for st in range(total_steps):
        i0 = int(round(st * step_samples))
        if st % 2 == 1:
            hat_len = min(n_samples - i0, int(0.024 * sr))
            for k in range(hat_len):
                t = k / sr
                env = math.exp(-t / 0.0055)
                buf[i0 + k] += 0.09 * env * rng.uniform(-1.0, 1.0)
        if st % 8 == 4:
            snare_len = min(n_samples - i0, int(0.048 * sr))
            for k in range(snare_len):
                t = k / sr
                env = math.exp(-t / 0.012)
                buf[i0 + k] += 0.12 * env * rng.uniform(-1.0, 1.0)

    # Zero-crossing loop boundary micro-fade (4 ms head/tail) for seamless loop
    fade_n = int(0.004 * sr)
    for k in range(fade_n):
        g = 0.5 * (1.0 - math.cos(math.pi * k / fade_n))
        buf[k] *= g
        buf[n_samples - 1 - k] *= g

    # Peak normalize to 0.55
    peak = max((abs(v) for v in buf), default=1e-6)
    gain = 0.55 / max(peak, 1e-6)

    pcm = bytearray(n_samples * 2)
    for i, val in enumerate(buf):
        clamped = max(-1.0, min(1.0, val * gain))
        struct.pack_into("<h", pcm, i * 2, int(round(clamped * 32767.0)))

    out_path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as tf:
        wav_path = Path(tf.name)
    try:
        with wave.open(str(wav_path), "wb") as wf:
            wf.setnchannels(1)
            wf.setsampwidth(2)
            wf.setframerate(sr)
            wf.writeframes(pcm)
        subprocess.run(
            [
                "ffmpeg",
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-i",
                str(wav_path),
                "-c:a",
                "libvorbis",
                "-q:a",
                "3",
                str(out_path),
            ],
            check=True,
        )
    finally:
        wav_path.unlink(missing_ok=True)


def main() -> None:
    NYAN_DIR.mkdir(parents=True, exist_ok=True)
    render_cat_sprites(NYAN_DIR)
    render_star_sprites(NYAN_DIR)
    render_rainbow_tiles(NYAN_DIR)
    render_banners(NYAN_DIR)
    render_scrim(NYAN_DIR)
    synthesize_chiptune_ogg(AUDIO_PATH)

    png_bytes = sum(p.stat().st_size for p in NYAN_DIR.glob("*.png"))
    ogg_bytes = AUDIO_PATH.stat().st_size
    print(f"Generated Plymouth nyan sprites: {png_bytes} bytes ({png_bytes / 1024:.2f} KiB)")
    print(f"Generated chiptune Ogg Vorbis: {ogg_bytes} bytes ({ogg_bytes / 1024:.2f} KiB)")


if __name__ == "__main__":
    main()
