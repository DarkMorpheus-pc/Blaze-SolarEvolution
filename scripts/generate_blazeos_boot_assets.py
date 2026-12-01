#!/usr/bin/env python3
"""
Deterministic generator for BlazeOS SolarEvolution Plymouth boot animation
(inspired by Googlebook's luminous 3D halftone wave reveal) and soft
PipeWire startup chime.

Outputs:
  - blazeos_custom_apps/usr/share/plymouth/themes/blazeos/anim-000.png .. anim-049.png
  - blazeos_custom_apps/usr/share/plymouth/themes/blazeos/tagline.png
  - blazeos_custom_apps/usr/share/sounds/blazeos/startup-chime.ogg
"""

import math
from pathlib import Path
import struct
import subprocess
import tempfile
import wave

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

REPO_ROOT = Path(__file__).resolve().parent.parent
PLYMOUTH_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/plymouth/themes/blazeos"
SOUNDS_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/sounds/blazeos"
FONT_PATH = REPO_ROOT / "blazeos_custom_apps/usr/share/fonts/blazeos/DMSans.ttf"
BOOTLOGO_SRC = PLYMOUTH_DIR / "bootlogo-source.png"

WIDTH = 620
HEIGHT = 260
NUM_FRAMES = 50  # 2.00s at exact 25 FPS (locked 1:2 onto Plymouth's 50 Hz refresh clock, pre-cached in RAM)


def clamp(v: float, lo: float = 0.0, hi: float = 1.0) -> float:
    return lo if v < lo else (hi if v > hi else v)


def smoothstep(edge0: float, edge1: float, x: float) -> float:
    t = clamp((x - edge0) / (edge1 - edge0))
    return t * t * (3.0 - 2.0 * t)


def lerp(a: float, b: float, t: float) -> float:
    return a + (b - a) * t


def lerp_rgb(c1, c2, t: float):
    t = clamp(t)
    return (
        int(round(lerp(c1[0], c2[0], t))),
        int(round(lerp(c1[1], c2[1], t))),
        int(round(lerp(c1[2], c2[2], t))),
    )


def wave_palette(u: float, phase: float):
    """Blaze SolarEvolution harmony: Solar Gold -> Blaze Amber/Crimson -> Prismatic Cyan/Sapphire."""
    s = clamp(phase * 0.92 + u * 0.28 - 0.10)
    gold = (255, 220, 88)
    amber = (248, 138, 42)
    crimson = (226, 56, 48)
    sky = (64, 194, 248)
    sapphire = (58, 108, 232)
    deep_indigo = (24, 44, 122)

    if s < 0.24:
        return lerp_rgb(gold, amber, s / 0.24)
    if s < 0.48:
        return lerp_rgb(amber, crimson, (s - 0.24) / 0.24)
    if s < 0.70:
        return lerp_rgb(crimson, sky, (s - 0.48) / 0.22)
    if s < 0.86:
        return lerp_rgb(sky, sapphire, (s - 0.70) / 0.16)
    return lerp_rgb(sapphire, deep_indigo, (s - 0.86) / 0.14)


def load_dm_sans(size: int, weight: int = 500) -> ImageFont.FreeTypeFont:
    font = ImageFont.truetype(str(FONT_PATH), size=size)
    try:
        font.set_variation_by_axes([14, weight])
    except Exception:
        try:
            font.set_variation_by_name("Medium" if weight <= 550 else "SemiBold")
        except Exception:
            pass
    return font


def render_wordmark_layers():
    """
    Loads the official BlazeOS bootlogo (4-petal golden/crimson emblem + Secured by Blaze SELinux
    orbital badge), cleanly keys pure obsidian black background to smooth alpha so the luminous
    3D wave glows seamlessly behind/through it, centers it optically at high crispness, and builds
    blur mip levels for progressive left-to-right optical de-blur reveal.
    """
    if not BOOTLOGO_SRC.is_file():
        raise FileNotFoundError(f"Missing official bootlogo source: {BOOTLOGO_SRC}")

    src = Image.open(BOOTLOGO_SRC).convert("RGBA")
    sw, sh = src.size
    spx = src.load()

    # Detect tight content bounding box (ignoring pure black backdrop) and
    # the exact bounding box of the 4 red/yellow Blaze petals so the petals
    # sit mathematically DEAD CENTER on screen while 'Secured by Blaze SELinux'
    # extends naturally to the right exactly as designed.
    xs, ys = [], []
    pet_xs, pet_ys = [], []
    for y in range(sh):
        for x in range(sw):
            r, g, b, a = spx[x, y]
            if a > 10 and max(r, g, b) > 10:
                xs.append(x)
                ys.append(y)
    pad = 8
    x0 = max(0, min(xs) - pad)
    y0 = max(0, min(ys) - pad)
    x1 = min(sw, max(xs) + pad + 1)
    y1 = min(sh, max(ys) + pad + 1)

    # Identify pure red/yellow petal pixels strictly in the upper emblem band
    # (excludes the white SELinux text and right-hand orbital badge)
    content_h = y1 - y0
    petal_y_limit = y0 + int(content_h * 0.66)
    for y in range(y0, petal_y_limit):
        for x in range(x0, x1):
            r, g, b, a = spx[x, y]
            if a > 15 and r > 120 and b < 45:
                pet_xs.append(x)
                pet_ys.append(y)
    if not pet_xs:
        raise RuntimeError("Could not detect red/yellow petal pixels in bootlogo-source.png")
    pet_cx_in_crop = ((min(pet_xs) + max(pet_xs)) / 2.0) - x0

    cropped = src.crop((x0, y0, x1, y1))

    # Smooth black-to-alpha matting preserving 100% native 1:1 pixel sharpness
    # (ZERO upscaling/resampling so the logo matches original crispness and size)
    cw, ch = cropped.size
    matted = Image.new("RGBA", (cw, ch), (0, 0, 0, 0))
    cpx = cropped.load()
    mpx = matted.load()
    for y in range(ch):
        for x in range(cw):
            r, g, b, a = cpx[x, y]
            peak = max(r, g, b)
            if peak <= 5 or a <= 5:
                mpx[x, y] = (0, 0, 0, 0)
            elif peak < 28:
                # Smooth anti-aliased edge ramp without dark fringing
                t_a = (peak - 5) / 23.0
                alpha = int(round(255.0 * t_a * (a / 255.0)))
                boost = 1.0 / max(t_a, 0.28)
                nr = int(min(255, round(r * min(boost, 1.8))))
                ng = int(min(255, round(g * min(boost, 1.8))))
                nb = int(min(255, round(b * min(boost, 1.8))))
                mpx[x, y] = (nr, ng, nb, alpha)
            else:
                mpx[x, y] = (r, g, b, a)

    hero_native = matted
    target_w, target_h = cw, ch

    sharp = Image.new("RGBA", (WIDTH, HEIGHT), (0, 0, 0, 0))
    # Center horizontally on the 4 red/yellow petals (dx = 0.0 px from screen center)
    paste_x = int(round((WIDTH / 2.0) - pet_cx_in_crop))
    paste_y = (HEIGHT - target_h) // 2
    if paste_x < 12 or paste_x + target_w > WIDTH - 12:
        raise RuntimeError(
            f"Native logo ({target_w}x{target_h}) at paste_x={paste_x} exceeds canvas width {WIDTH}"
        )
    sharp.alpha_composite(hero_native, (paste_x, paste_y))

    blur_sm = sharp.filter(ImageFilter.GaussianBlur(radius=3.5))
    blur_md = sharp.filter(ImageFilter.GaussianBlur(radius=9.5))
    blur_lg = sharp.filter(ImageFilter.GaussianBlur(radius=18.0))

    x_left = float(paste_x)
    x_right = float(paste_x + target_w)
    return sharp, blur_sm, blur_md, blur_lg, x_left, x_right


def render_wave_frame(t: float) -> Image.Image:
    """
    Renders the 3D volumetric halftone dotted light wave for normalized time t in [0, 1].
    - t in [0.00, 0.30]: Warm gold/emerald crescent blooms from below center and rises.
    - t in [0.30, 0.78]: Curved 3D dotted wave sweeps smoothly left->right in emerald/sky/sapphire.
    - t in [0.78, 0.96]: Wave drifts right and dissolves smoothly into pure black.
    """
    aura = Image.new("RGBA", (WIDTH, HEIGHT), (0, 0, 0, 0))
    dots = Image.new("RGBA", (WIDTH, HEIGHT), (0, 0, 0, 0))

    # Global envelope: soft rise from t=0.02, graceful dissolve by t=0.95
    env_in = smoothstep(0.01, 0.16, t)
    env_out = 1.0 - smoothstep(0.70, 0.95, t)
    intensity = env_in * env_out
    if intensity <= 0.002:
        return Image.new("RGBA", (WIDTH, HEIGHT), (0, 0, 0, 0))

    # Wave horizontal center blooms beneath the centered 4-petal mark and sweeps right across SELinux badge
    sweep = smoothstep(0.18, 0.88, t)
    cx = lerp(WIDTH * 0.45, WIDTH * 0.74, sweep)
    # Vertical center rises from lower bowl up through petal/wordmark centerline
    rise = smoothstep(0.04, 0.38, t)
    cy = lerp(HEIGHT * 0.66, HEIGHT * 0.48, rise)

    # 1. Richer, layered volumetric nebula puffs behind the delicate halftone silk sheet
    adraw = ImageDraw.Draw(aura)
    blobs = [
        # Deep ambient sapphire upper plume
        (-6.0 + 26.0 * sweep, -32.0 * rise + 4.0, 86, 68, 0.85, 0.34),
        # Main sweeping luminous body
        (-28.0 * (1.0 - sweep) + 32.0 * sweep, 11.0 * (1.0 - rise) - 6.0 * rise, 94, 56, 0.15, 0.50),
        # Bright lower-right leading caustic pocket
        (18.0 + 40.0 * sweep, 16.0 - 9.0 * sweep, 74, 44, 0.42, 0.58),
        # Crisp bright crest highlight
        (8.0 + 36.0 * sweep, 10.0 - 10.0 * sweep, 46, 26, 0.25, 0.44),
    ]
    for ox, oy, rx, ry, u_col, a_scale in blobs:
        bx = cx + ox
        by = cy + oy
        r, g, b = wave_palette(u_col, t)
        alpha = int(clamp(255 * intensity * a_scale, 0, 225))
        adraw.ellipse((bx - rx, by - ry, bx + rx, by + ry), fill=(r, g, b, alpha))

    # Radiant warm Blaze solar-gold / flame-amber horizon crescent during early rise phase
    early_core = smoothstep(0.02, 0.16, t) * (1.0 - smoothstep(0.22, 0.40, t))
    if early_core > 0.01:
        r, g, b = lerp_rgb((255, 244, 158), (248, 132, 54), smoothstep(0.10, 0.30, t))
        a = int(clamp(245 * early_core, 0, 245))
        adraw.ellipse((cx - 36, cy + 8, cx + 36, cy + 26), fill=(r, g, b, a))

    aura = aura.filter(ImageFilter.GaussianBlur(radius=25.0))

    # 2. Delicate fine-grain 3D halftone silk ribbon (pinpoint dots nestled in the bloom)
    ddraw = ImageDraw.Draw(dots)
    cols = 52
    rows = 24
    phase_ang = t * math.pi * 2.35

    for j in range(rows):
        v = (j / (rows - 1)) * 2.0 - 1.0  # -1..1
        for i in range(cols):
            u = (i / (cols - 1)) * 2.0 - 1.0  # -1..1

            dist2 = (u * u) * 0.82 + (v * v) * 1.18
            if dist2 > 1.12:
                continue

            # Sweeping curved silk fold with organic double-crest depth
            z = (
                0.50 * math.sin(u * 3.1 - phase_ang * 1.1 + v * 0.9) * math.cos(v * 1.7)
                + 0.32 * math.cos(v * 2.9 + phase_ang * 0.8 - u * 1.3)
            )
            persp = 1.0 / (1.60 - 0.40 * z)
            spread_x = lerp(80.0, 158.0, smoothstep(0.06, 0.56, t))
            spread_y = lerp(42.0, 82.0, smoothstep(0.06, 0.56, t))

            px = cx + (u * spread_x + 24.0 * z * math.sin(v * 1.7)) * persp
            py = cy + (v * spread_y - 24.0 * z) * persp

            edge_fade = smoothstep(1.12, 0.22, dist2)
            # Only crests shimmer sharply; troughs melt softly into the volumetric aura
            crest_boost = smoothstep(-0.35, 0.65, z)
            dot_alpha = int(clamp(165.0 * intensity * edge_fade * (0.22 + 0.78 * crest_boost), 0, 175))
            if dot_alpha < 7:
                continue

            base_rgb = wave_palette((u + 1.0) * 0.5, t)
            hi_mix = clamp((z - 0.10) * 1.05)
            rgb = lerp_rgb(base_rgb, (242, 250, 255), hi_mix * 0.62)
            rad = clamp(0.55 + 0.72 * persp * (0.35 + 0.65 * crest_boost), 0.5, 1.35)
            ddraw.ellipse((px - rad, py - rad, px + rad, py + rad), fill=(rgb[0], rgb[1], rgb[2], dot_alpha))

    dots_glow = dots.filter(ImageFilter.GaussianBlur(radius=1.6))
    out = Image.alpha_composite(aura, dots_glow)
    out = Image.alpha_composite(out, dots)

    # Guarantee all 4 frame boundaries feather smoothly to pure #000000 (zero visible sprite box edge)
    edge_mask = Image.new("L", (WIDTH, HEIGHT), 255)
    mpx = edge_mask.load()
    margin = 36
    for y in range(HEIGHT):
        fy = min(1.0, y / margin, (HEIGHT - 1 - y) / margin)
        if fy >= 1.0:
            for x in range(margin):
                fx = x / margin
                v = int(255 * fx * fx * (3.0 - 2.0 * fx))
                mpx[x, y] = v
                mpx[WIDTH - 1 - x, y] = v
        else:
            sy = fy * fy * (3.0 - 2.0 * fy)
            for x in range(WIDTH):
                fx = min(1.0, x / margin, (WIDTH - 1 - x) / margin)
                sx = fx * fx * (3.0 - 2.0 * fx) if fx < 1.0 else 1.0
                mpx[x, y] = int(255 * sy * sx)
    r, g, b, a = out.split()
    out = Image.merge("RGBA", (r, g, b, ImageChops.multiply(a, edge_mask)))
    return out


def render_revealed_wordmark(t: float, layers) -> Image.Image:
    """
    Progressive left-to-right optical de-blur reveal of 'BlazeOS' synced to the wave sweep.
    """
    sharp, blur_sm, blur_md, blur_lg, x_left, x_right = layers

    if t < 0.24:
        return Image.new("RGBA", (WIDTH, HEIGHT), (0, 0, 0, 0))
    if t >= 0.84:
        return sharp.copy()

    # Wave front sweeps left -> right across wordmark between t=0.25 and t=0.80
    span = (x_right - x_left) + 180.0
    front_x = (x_left - 70.0) + span * smoothstep(0.24, 0.80, t)

    # Build 1D horizontal masks (width x 1) stretched vertically — fast & silky smooth
    m_sharp = Image.new("L", (WIDTH, 1), 0)
    m_sm = Image.new("L", (WIDTH, 1), 0)
    m_md = Image.new("L", (WIDTH, 1), 0)
    m_lg = Image.new("L", (WIDTH, 1), 0)

    ps = m_sharp.load()
    p1 = m_sm.load()
    p2 = m_md.load()
    p3 = m_lg.load()

    for x in range(WIDTH):
        # d > 0 means behind the wave front (sharpening); d < 0 means ahead of front
        d = front_x - x
        # Sharp text locks in smoothly behind front_x
        w_sharp = smoothstep(25.0, 125.0, d)
        # Transition band: soft optical focus halo right at the wave front
        w_sm = smoothstep(-20.0, 45.0, d) * (1.0 - smoothstep(65.0, 140.0, d))
        w_md = smoothstep(-70.0, 5.0, d) * (1.0 - smoothstep(25.0, 95.0, d))
        w_lg = smoothstep(-125.0, -35.0, d) * (1.0 - smoothstep(-10.0, 55.0, d))

        ps[x, 0] = int(clamp(w_sharp * 255.0, 0, 255))
        p1[x, 0] = int(clamp(w_sm * 215.0, 0, 255))
        p2[x, 0] = int(clamp(w_md * 175.0, 0, 255))
        p3[x, 0] = int(clamp(w_lg * 125.0, 0, 255))

    def apply_col_mask(img: Image.Image, col_mask_1d: Image.Image) -> Image.Image:
        mask2d = col_mask_1d.resize((WIDTH, HEIGHT), Image.Resampling.NEAREST)
        r, g, b, a = img.split()
        a_mod = ImageChops.multiply(a, mask2d)
        return Image.merge("RGBA", (r, g, b, a_mod))

    comp = Image.new("RGBA", (WIDTH, HEIGHT), (0, 0, 0, 0))
    for layer, mask in ((blur_lg, m_lg), (blur_md, m_md), (blur_sm, m_sm), (sharp, m_sharp)):
        comp = Image.alpha_composite(comp, apply_col_mask(layer, mask))
    return comp


def render_tagline_png(out_path: Path):
    """Renders crisp 'Designed for  [4-point prism star]  Blaze AI Motion' footer PNG."""
    w, h = 540, 44
    scale = 2
    img = Image.new("RGBA", (w * scale, h * scale), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)

    font_reg = load_dm_sans(size=18 * scale, weight=420)
    font_med = load_dm_sans(size=18 * scale, weight=540)

    left_txt = "Designed for"
    right_txt = "Blaze AI Motion"

    lw = font_reg.getlength(left_txt)
    rw = font_med.getlength(right_txt)
    star_slot = 34 * scale
    total = lw + star_slot + rw

    x0 = (w * scale - total) / 2.0
    bbox = font_med.getbbox("Designed for Blaze AI Motion")
    th = bbox[3] - bbox[1]
    y0 = (h * scale - th) / 2.0 - bbox[1]

    draw.text((x0, y0), left_txt, font=font_reg, fill=(182, 188, 200, 255))

    # 4-point prismatic star emblem centered between the phrases
    scx = x0 + lw + star_slot / 2.0
    scy = (h * scale) / 2.0
    outer_r = 10.5 * scale
    inner_r = 3.2 * scale

    # Soft colored quadrant glows inside star
    star_mask = Image.new("L", (w * scale, h * scale), 0)
    sdraw = ImageDraw.Draw(star_mask)
    pts = [
        (scx, scy - outer_r),
        (scx + inner_r, scy - inner_r),
        (scx + outer_r, scy),
        (scx + inner_r, scy + inner_r),
        (scx, scy + outer_r),
        (scx - inner_r, scy + inner_r),
        (scx - outer_r, scy),
        (scx - inner_r, scy - inner_r),
    ]
    sdraw.polygon(pts, fill=255)

    grad = Image.new("RGBA", (w * scale, h * scale), (0, 0, 0, 0))
    gpx = grad.load()
    x_min = max(0, int(scx - outer_r) - 2)
    x_max = min(w * scale - 1, int(scx + outer_r) + 2)
    y_min = max(0, int(scy - outer_r) - 2)
    y_max = min(h * scale - 1, int(scy + outer_r) + 2)
    for py in range(y_min, y_max + 1):
        for px in range(x_min, x_max + 1):
            fx = clamp((px - (scx - outer_r)) / (2.0 * outer_r))
            fy = clamp((py - (scy - outer_r)) / (2.0 * outer_r))
            top_c = lerp_rgb((255, 206, 84), (56, 189, 248), fx)
            bot_c = lerp_rgb((52, 211, 153), (99, 102, 241), fx)
            c = lerp_rgb(top_c, bot_c, fy)
            gpx[px, py] = (c[0], c[1], c[2], 255)

    grad.putalpha(star_mask)
    img = Image.alpha_composite(img, grad)

    draw2 = ImageDraw.Draw(img)
    draw2.text((x0 + lw + star_slot, y0), right_txt, font=font_med, fill=(228, 233, 242, 255))

    final = img.resize((w, h), Image.Resampling.LANCZOS)
    final.save(out_path, format="PNG", optimize=True)


def generate_startup_chime(out_ogg: Path):
    """
    Synthesizes a warm, velvety, completely original 1.95s BlazeOS startup chime
    (soft D major 9 ambient glass/rhodes bloom, -12 dBFS peak, zero harshness).
    """
    sr = 48000
    duration = 1.95
    n_samples = int(sr * duration)

    # Soft rising Dmaj9 chord: D3 cushion + D4 -> A4 -> E5 -> F#5 -> A5 shimmer
    notes = [
        # (freq_hz, start_s, amp, decay_s, pan_lr[-1..1], warmth_2nd, warmth_3rd)
        (146.83, 0.00, 0.16, 1.45, 0.00, 0.14, 0.03),  # D3 warm pad cushion
        (293.66, 0.02, 0.28, 1.35, -0.22, 0.18, 0.04), # D4 root
        (440.00, 0.15, 0.25, 1.25, 0.18, 0.14, 0.03),  # A4 fifth
        (659.25, 0.30, 0.22, 1.15, -0.14, 0.10, 0.02), # E5 ninth
        (739.99, 0.45, 0.21, 1.15, 0.24, 0.08, 0.015), # F#5 major third
        (880.00, 0.56, 0.10, 1.05, -0.05, 0.05, 0.00), # A5 soft airy shimmer
    ]

    left = [0.0] * n_samples
    right = [0.0] * n_samples
    two_pi = 2.0 * math.pi

    for freq, t0, amp, decay, pan, h2, h3 in notes:
        i0 = int(t0 * sr)
        pan_l = math.cos((pan + 1.0) * math.pi * 0.25)
        pan_r = math.sin((pan + 1.0) * math.pi * 0.25)
        detune_l = freq - 0.32
        detune_r = freq + 0.32

        for i in range(i0, n_samples):
            dt = (i - i0) / sr
            # Silky 42 ms raised-cosine attack + exponential velvet release
            atk = 0.5 - 0.5 * math.cos(math.pi * min(1.0, dt / 0.042))
            env = atk * math.exp(-dt / decay)
            # Harmonics decay faster than fundamental so tail becomes pure velvety sine
            env2 = atk * math.exp(-dt / (decay * 0.42))
            env3 = atk * math.exp(-dt / (decay * 0.24))

            vl = (
                math.sin(two_pi * detune_l * dt) * env
                + h2 * math.sin(two_pi * detune_l * 2.0 * dt) * env2
                + h3 * math.sin(two_pi * detune_l * 3.0 * dt) * env3
            )
            vr = (
                math.sin(two_pi * detune_r * dt) * env
                + h2 * math.sin(two_pi * detune_r * 2.0 * dt) * env2
                + h3 * math.sin(two_pi * detune_r * 3.0 * dt) * env3
            )
            left[i] += amp * vl * pan_l
            right[i] += amp * vr * pan_r

    # Smooth tail fade-out over last 220 ms so zero click at EOF
    fade_n = int(0.22 * sr)
    for k in range(fade_n):
        idx = n_samples - fade_n + k
        g = 0.5 * (1.0 + math.cos(math.pi * (k / fade_n)))
        left[idx] *= g
        right[idx] *= g

    # Normalize to gentle -12 dBFS (linear ~0.25) so it feels refined and never startling
    peak = max(max(abs(x) for x in left), max(abs(x) for x in right), 1e-6)
    gain = 0.25 / peak

    pcm = bytearray(n_samples * 4)
    for i in range(n_samples):
        sl = int(clamp(left[i] * gain, -1.0, 1.0) * 32767.0)
        sr_val = int(clamp(right[i] * gain, -1.0, 1.0) * 32767.0)
        struct.pack_into("<hh", pcm, i * 4, sl, sr_val)

    out_ogg.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as tf:
        wav_path = Path(tf.name)
    try:
        with wave.open(str(wav_path), "wb") as wf:
            wf.setnchannels(2)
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
                "5",
                str(out_ogg),
            ],
            check=True,
        )
    finally:
        wav_path.unlink(missing_ok=True)


def main():
    PLYMOUTH_DIR.mkdir(parents=True, exist_ok=True)
    SOUNDS_DIR.mkdir(parents=True, exist_ok=True)

    # Clean any stale anim frames
    for old in PLYMOUTH_DIR.glob("anim-*.png"):
        old.unlink()

    print(f"Rendering {NUM_FRAMES} BlazeOS Plymouth animation frames ({WIDTH}x{HEIGHT})...")
    layers = render_wordmark_layers()
    black_bg = Image.new("RGBA", (WIDTH, HEIGHT), (0, 0, 0, 255))

    total_bytes = 0
    for idx in range(NUM_FRAMES):
        t = idx / (NUM_FRAMES - 1)
        wave_img = render_wave_frame(t)
        word_img = render_revealed_wordmark(t, layers)

        # Composite wave behind, crisp revealed BlazeOS wordmark in front on pure black
        frame = Image.alpha_composite(black_bg, wave_img)
        frame = Image.alpha_composite(frame, word_img).convert("RGB")

        out_file = PLYMOUTH_DIR / f"anim-{idx:03d}.png"
        frame.save(out_file, format="PNG", optimize=True, compress_level=9)
        total_bytes += out_file.stat().st_size

    tagline_file = PLYMOUTH_DIR / "tagline.png"
    render_tagline_png(tagline_file)
    total_bytes += tagline_file.stat().st_size
    print(f"Plymouth animation generated: {NUM_FRAMES} frames + tagline.png ({total_bytes / 1024:.1f} KiB total)")

    chime_file = SOUNDS_DIR / "startup-chime.ogg"
    generate_startup_chime(chime_file)
    print(f"Startup chime generated: {chime_file} ({chime_file.stat().st_size / 1024:.1f} KiB)")


if __name__ == "__main__":
    main()
