#!/usr/bin/env python3
"""
Deterministic generator for BlazeOS SolarEvolution main logos and animated
ASCII-art fastfetch terminal branding:
  - Main Gold+Red 4-petal emblem across desktop, SolarUI, pixmaps, and SVGs
    (leaving the Plymouth boot animation theme untouched).
  - High-detail slow foreground-wave animated ASCII art APNG + GIF for Kitty,
    WezTerm, Ghostty, and Konsole (48 frames @ 95ms = 4.56s calm loop).
  - High-density 50x24 truecolor ASCII art (logo.ans) + 22 pre-rendered
    ANSI sweep frames (ascii-frames/) for plain terminals (GNOME Console /
    Ptyxis / Alacritty / Tilix / SSH) with zero chunky half-blocks.
"""

import base64
import io
import math
from pathlib import Path
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC_LOGO = REPO_ROOT / "blazeos_custom_apps/usr/share/blazeos/gdm/logo.png"
FASTFETCH_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/blazeos/fastfetch"
ASCII_FRAMES_DIR = FASTFETCH_DIR / "ascii-frames"
MONO_FONT_PATH = REPO_ROOT / "blazeos_custom_apps/usr/share/fonts/blazeos/JetBrainsMono.ttf"

# High-detail ASCII character grid dimensions
# 52 cols x 23 rows gives ~1,196 crisp monospace glyphs (way finer than old 34-col blocks)
ASCII_COLS = 52
ASCII_ROWS = 23

# Pixel geometry for each rendered ASCII glyph cell in the Kitty APNG
CELL_W = 8
CELL_H = 14
PAD_X = 14
PAD_Y = 12
ANIM_W = ASCII_COLS * CELL_W + PAD_X * 2   # 444 px
ANIM_H = ASCII_ROWS * CELL_H + PAD_Y * 2   # 346 px

# Calm, hypnotic slow animation: 40 frames @ 115 ms = 4.60 seconds per cycle
NUM_FRAMES = 40
FRAME_MS = 115

# Pre-rendered ANSI text sweep frames for plain terminals (Uç Birim / Ptyxis / Alacritty)
ANSI_SWEEP_FRAMES = 22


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


def screen_rgb(base, over, strength: float):
    """Luminous optical screen blend so foreground wave glows OVER petals without muddying."""
    s = clamp(strength)
    out = []
    for b, o in zip(base, over):
        bf = b / 255.0
        of = (o / 255.0) * s
        res = 1.0 - (1.0 - bf) * (1.0 - of)
        out.append(int(clamp(round(res * 255.0), 0, 255)))
    return tuple(out)


def wave_palette(u: float, phase: float):
    """Luminous foreground SolarEvolution ribbon: Sunlit Gold -> Warm Pearl/Coral -> Prismatic Sky -> Sapphire."""
    s = clamp(phase * 0.88 + u * 0.32 - 0.06)
    gold = (255, 232, 118)
    warm_white = (255, 214, 152)
    coral = (255, 118, 86)
    sky = (86, 222, 255)
    sapphire = (112, 158, 255)
    ice = (196, 238, 255)

    if s < 0.22:
        return lerp_rgb(gold, warm_white, s / 0.22)
    if s < 0.44:
        return lerp_rgb(warm_white, coral, (s - 0.22) / 0.22)
    if s < 0.70:
        return lerp_rgb(coral, sky, (s - 0.44) / 0.26)
    if s < 0.88:
        return lerp_rgb(sky, sapphire, (s - 0.70) / 0.18)
    return lerp_rgb(sapphire, ice, (s - 0.88) / 0.12)


def load_trimmed_emblem() -> Image.Image:
    if not SRC_LOGO.is_file():
        raise FileNotFoundError(f"Missing canonical BlazeOS logo: {SRC_LOGO}")
    im = Image.open(SRC_LOGO).convert("RGBA")
    bbox = im.getbbox()
    if not bbox:
        raise RuntimeError("Canonical logo has empty alpha channel")
    return im.crop(bbox)


def fit_on_canvas(emblem: Image.Image, w: int, h: int, fill_ratio: float = 0.84) -> Image.Image:
    ew, eh = emblem.size
    max_w = max(1, int(round(w * fill_ratio)))
    max_h = max(1, int(round(h * fill_ratio)))
    scale = min(max_w / ew, max_h / eh)
    nw = max(1, int(round(ew * scale)))
    nh = max(1, int(round(eh * scale)))
    resized = emblem.resize((nw, nh), Image.Resampling.LANCZOS)
    canvas = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    px = (w - nw) // 2
    py = (h - nh) // 2
    canvas.alpha_composite(resized, (px, py))
    return canvas


def write_svg_wrapping_png(png_img: Image.Image, out_svg: Path, vb_w: int, vb_h: int):
    buf = io.BytesIO()
    png_img.save(buf, format="PNG", optimize=True)
    b64 = base64.b64encode(buf.getvalue()).decode("ascii")
    svg = (
        f'<?xml version="1.0" encoding="UTF-8"?>\n'
        f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" '
        f'width="{vb_w}" height="{vb_h}" viewBox="0 0 {vb_w} {vb_h}">\n'
        f'  <image width="{vb_w}" height="{vb_h}" preserveAspectRatio="xMidYMid meet" '
        f'xlink:href="data:image/png;base64,{b64}"/>\n'
        f'</svg>\n'
    )
    out_svg.parent.mkdir(parents=True, exist_ok=True)
    out_svg.write_text(svg, encoding="utf-8")


def update_all_main_logos(emblem: Image.Image):
    """Update every Blaze SolarEvolution system/SolarUI logo (excluding Plymouth)."""
    targets = [
        ("blazeos_custom_apps/usr/share/blazeos/icons/blazeos-logo.png", 64, 64, 0.88),
        ("blazeos_custom_apps/usr/share/blazeos/icons/blazeos-logo-48.png", 48, 48, 0.88),
        ("blazeos_custom_apps/usr/share/blazeos/icons/blazeos-logo-128.png", 128, 128, 0.86),
        ("blazeos_custom_apps/usr/share/blazeos/icons/blazeos-logo-256.png", 256, 256, 0.86),
        ("blazeos_custom_apps/usr/share/pixmaps/blaze-logo.png", 256, 256, 0.86),
        ("blazeos_custom_apps/usr/share/pixmaps/solar-logo.png", 256, 256, 0.86),
        ("blazeos_custom_apps/usr/share/pixmaps/fedora-logo.png", 328, 140, 0.86),
        ("blazeos_custom_apps/usr/share/pixmaps/fedora-logo-small.png", 112, 48, 0.88),
        ("blazeos_custom_apps/usr/share/pixmaps/fedora-logo-sprite.png", 112, 48, 0.88),
        ("solarui/data/icons/solar-logo-48.png", 48, 48, 0.90),
        ("solarui/data/icons/solar-logo-256.png", 256, 256, 0.86),
        ("solarui/data/icons/blaze-logo-256.png", 256, 256, 0.86),
        ("solarui/data/icons/blaze-logo-wide.png", 320, 170, 0.88),
        ("blazeos_custom_apps/usr/share/solarui/icons/solar-logo-48.png", 48, 48, 0.90),
        ("blazeos_custom_apps/usr/share/solarui/icons/solar-logo-256.png", 256, 256, 0.86),
        ("blazeos_custom_apps/usr/share/solarui/icons/blaze-logo-256.png", 256, 256, 0.86),
        ("blazeos_custom_apps/usr/share/solarui/icons/blaze-logo-wide.png", 320, 170, 0.88),
    ]
    for rel, w, h, ratio in targets:
        out = REPO_ROOT / rel
        out.parent.mkdir(parents=True, exist_ok=True)
        fit_on_canvas(emblem, w, h, fill_ratio=ratio).save(out, format="PNG", optimize=True)

    write_svg_wrapping_png(
        fit_on_canvas(emblem, 256, 256, fill_ratio=0.86),
        REPO_ROOT / "blazeos_custom_apps/usr/share/icons/hicolor/scalable/apps/blazeos-logo.svg",
        256,
        256,
    )
    write_svg_wrapping_png(
        fit_on_canvas(emblem, 112, 48, fill_ratio=0.88),
        REPO_ROOT / "blazeos_custom_apps/usr/share/pixmaps/fedora-logo-sprite.svg",
        112,
        48,
    )
    print(f"Updated {len(targets)} PNG logos + 2 SVG brand logos.")


def sample_emblem_ascii_grid(
    emblem: Image.Image,
    cols: int,
    rows: int,
    cell_aspect: float = 1.78,
    pad_cols: int = 6,
    pad_rows: int = 4,
):
    """
    Samples the trimmed 4-petal Blaze emblem onto an ASCII cell grid with
    proper aspect correction (`cell_aspect=1.78` for the Kitty APNG pixel grid,
    `cell_aspect=2.12` for real monospace terminal fonts like Ptyxis/Adwaita Mono).
    """
    ew, eh = emblem.size
    inner_cols = max(8, cols - pad_cols)
    inner_rows = max(6, rows - pad_rows)
    grid_w_eff = inner_cols
    grid_h_eff = inner_rows * cell_aspect
    scale = min(grid_w_eff / ew, grid_h_eff / eh)
    target_w = max(4, int(round(ew * scale)))
    target_h = max(4, int(round((eh * scale) / cell_aspect)))

    # Supersample 4x per cell for razor-sharp edge coverage and gradients
    ss = 4
    emb_ss = emblem.resize((target_w * ss, target_h * ss), Image.Resampling.LANCZOS)
    canvas = Image.new("RGBA", (cols * ss, rows * ss), (0, 0, 0, 0))
    ox = ((cols - target_w) // 2) * ss
    oy = ((rows - target_h) // 2) * ss
    canvas.alpha_composite(emb_ss, (ox, oy))
    px = canvas.load()

    grid = []
    alpha_map = [[0.0] * cols for _ in range(rows)]
    rgb_map = [[(0, 0, 0)] * cols for _ in range(rows)]
    lum_map = [[0.0] * cols for _ in range(rows)]

    for r in range(rows):
        for c in range(cols):
            sum_a = 0.0
            sum_r = 0.0
            sum_g = 0.0
            sum_b = 0.0
            for dy in range(ss):
                for dx in range(ss):
                    cr, cg, cb, ca = px[c * ss + dx, r * ss + dy]
                    af = ca / 255.0
                    sum_a += af
                    sum_r += cr * af
                    sum_g += cg * af
                    sum_b += cb * af
            cov = sum_a / (ss * ss)
            alpha_map[r][c] = cov
            if sum_a > 0.05:
                rr = int(clamp(round(sum_r / sum_a), 0, 255))
                gg = int(clamp(round(sum_g / sum_a), 0, 255))
                bb = int(clamp(round(sum_b / sum_a), 0, 255))
                # Use HSV Value (max channel) so deep-crimson red petals receive the exact
                # same bold rich ASCII density as golden-yellow petals (never dim/sparse!)
                val = max(rr, gg, bb) / 255.0
                # Gentle luminous boost for crisp terminal readability
                boost = 1.12 if gg < 110 else 1.05
                rgb_map[r][c] = (
                    int(clamp(round(rr * boost), 0, 255)),
                    int(clamp(round(gg * boost), 0, 255)),
                    int(clamp(round(bb * boost), 0, 255)),
                )
                lum_map[r][c] = val

    # Compute alpha gradient per cell so petal curves pick crisp directional ASCII glyphs
    for r in range(rows):
        row_cells = []
        for c in range(cols):
            cov = alpha_map[r][c]
            al = alpha_map[r][c - 1] if c > 0 else 0.0
            ar = alpha_map[r][c + 1] if c + 1 < cols else 0.0
            au = alpha_map[r - 1][c] if r > 0 else 0.0
            ad = alpha_map[r + 1][c] if r + 1 < rows else 0.0
            gx = ar - al
            gy = ad - au
            base_char = choose_emblem_ascii_char(cov, lum_map[r][c], gx, gy, c, r)
            row_cells.append((cov, rgb_map[r][c], lum_map[r][c], base_char))
        grid.append(row_cells)
    return grid


def choose_emblem_ascii_char(cov: float, val: float, gx: float, gy: float, col: int, row: int) -> str:
    """Selects sculptural EndeavourOS-style curved ASCII glyphs with balanced gold+red shading."""
    if cov < 0.16:
        return " "
    if cov < 0.38:
        if abs(gx) > 0.24 and abs(gy) > 0.20:
            return "/" if (gx * gy) > 0 else "\\"
        if gy > 0.28:
            return "."
        if gy < -0.28:
            return "`"
        return ":"
    if cov < 0.70:
        if abs(gx) > 0.34 and abs(gy) > 0.24:
            return "/" if (gx * gy) > 0 else "\\"
        if abs(gy) > 0.42:
            return "=" if cov > 0.52 else "-"
        return "+" if (col + row) % 2 == 0 else "o"
    # Rich shaded petal interior (both golden top petals and crimson bottom petals!)
    ramp = ":+=*osS#@"
    dither = ((col * 3 + row * 5) % 4 - 1.5) * 0.035
    t_val = clamp((val - 0.38) / 0.58 + dither, 0.0, 1.0)
    idx = int(round(t_val * (len(ramp) - 1)))
    return ramp[idx]


def evaluate_foreground_wave(col: int, row: int, cols: int, rows: int, t: float):
    """
    Evaluates the Plymouth-signature 3D luminous halftone silk wave IN FRONT OF
    the 4-petal ASCII emblem at cell (col, row) and normalized cycle time t in [0, 1].

    Returns (wave_intensity, wave_crest, wave_rgb, wave_glyph) where:
      - wave_intensity in [0, 1]: how strongly the foreground wave illuminates this cell
      - wave_crest in [0, 1]: sharp 3D silk fold crest highlight (draws crisp foreground glyphs!)
    """
    # Slow graceful cycle: wave sweeps in at t=0.05, crosses all 4 petals smoothly
    # through t=0.14..0.82, and dissolves cleanly by t=0.94 -> calm breath at t=0.94..1.05
    env_in = smoothstep(0.04, 0.18, t)
    env_out = 1.0 - smoothstep(0.74, 0.94, t)
    envelope = env_in * env_out
    if envelope <= 0.005:
        return 0.0, 0.0, (0, 0, 0), " "

    sweep = smoothstep(0.08, 0.88, t)
    rise = smoothstep(0.06, 0.44, t)

    # Wave center sweeps fully left -> center -> right across all 4 petals
    cx = lerp(cols * 0.14, cols * 0.88, sweep)
    cy = lerp(rows * 0.68, rows * 0.44, rise)

    # Normalized local ribbon coordinates u, v in [-1, 1]
    spread_x = lerp(cols * 0.24, cols * 0.38, smoothstep(0.08, 0.52, t))
    spread_y = lerp(rows * 0.26, rows * 0.40, smoothstep(0.08, 0.52, t))
    u = (col - cx) / max(1.0, spread_x)
    v = (row - cy) / max(1.0, spread_y)

    # Curved 3D silk fold warp (exact same harmonic soul as Plymouth boot animation)
    phase_ang = t * math.pi * 2.4
    fold_y = 0.28 * math.sin(u * 2.7 - phase_ang * 1.15)
    v_w = v - fold_y

    dist2 = (u * u) * 0.78 + (v_w * v_w) * 1.45
    if dist2 > 1.28:
        return 0.0, 0.0, (0, 0, 0), " "

    edge_fade = smoothstep(1.28, 0.16, dist2)

    # 3D volumetric silk double-crest height z in [-0.85, +0.85]
    z = (
        0.54 * math.sin(u * 3.3 - phase_ang * 1.2 + v_w * 1.1) * math.cos(v_w * 1.6)
        + 0.34 * math.cos(v_w * 2.9 + phase_ang * 0.9 - u * 1.4)
    )
    crest = smoothstep(-0.20, 0.72, z)

    # Halftone dotted sparkle modulation so foreground wave feels airy & translucent OVER petals
    dot_mod = 0.55 + 0.45 * math.sin(col * 1.65 + row * 1.35 - phase_ang * 1.8)
    intensity = clamp(envelope * edge_fade * (0.38 + 0.62 * crest) * (0.72 + 0.28 * dot_mod), 0.0, 1.0)

    base_rgb = wave_palette((u + 1.0) * 0.5, t)
    hi_mix = clamp((z - 0.05) * 1.05, 0.0, 1.0)
    rgb = lerp_rgb(base_rgb, (255, 252, 240), hi_mix * 0.68)

    # Choose crisp foreground ASCII wave glyph by crest strength
    if crest > 0.76 and intensity > 0.50:
        wch = "*"
    elif crest > 0.54 and intensity > 0.36:
        wch = "+"
    elif intensity > 0.24:
        wch = ":" if (col + row) % 2 == 0 else "~"
    elif intensity > 0.11:
        wch = "."
    else:
        wch = " "

    return intensity, crest, rgb, wch


def compose_ascii_frame_cells(grid, t: float):
    """
    Builds one complete frame of (char, (r, g, b), glow_strength) cells with
    the 3D halftone silk wave layered IN FRONT OF the 4-petal Blaze ASCII logo.
    """
    rows = len(grid)
    cols = len(grid[0])
    # Gentle sinusoidal ambient breathing of the emblem itself
    breath = 0.94 + 0.08 * (0.5 - 0.5 * math.cos(2.0 * math.pi * t))

    out = []
    for r in range(rows):
        row_out = []
        for c in range(cols):
            cov, base_rgb, lum, emb_ch = grid[r][c]
            w_int, w_crest, w_rgb, w_ch = evaluate_foreground_wave(c, r, cols, rows, t)

            if emb_ch != " ":
                # Apply gentle breathing warmth to base petal color
                pr = int(clamp(round(base_rgb[0] * breath), 0, 255))
                pg = int(clamp(round(base_rgb[1] * breath), 0, 255))
                pb = int(clamp(round(base_rgb[2] * breath), 0, 255))
                col_rgb = (pr, pg, pb)
                ch = emb_ch
                glow = 0.0

                if w_int > 0.08:
                    # FOREGROUND WAVE GLIDES VISIBLY IN FRONT OF ALL 4 PETALS!
                    # Blend bright foreground ribbon color directly over the petal glyphs
                    mix_front = clamp(w_int * (0.58 + 0.42 * w_crest), 0.0, 0.94)
                    lit_rgb = screen_rgb(col_rgb, w_rgb, clamp(w_int * 0.95, 0.0, 0.95))
                    col_rgb = lerp_rgb(lit_rgb, w_rgb, mix_front * 0.58)
                    glow = clamp(w_int * (0.62 + 0.38 * w_crest), 0.0, 1.0)
                    # Crisp luminous foreground silk-ribbon ASCII glyphs riding IN FRONT OF petals
                    if w_crest > 0.54 and w_int > 0.34:
                        ch = "*" if ((c + r) % 2 == 0) else "+"
                        col_rgb = lerp_rgb(col_rgb, (255, 254, 246), 0.52)
                    elif w_crest > 0.36 and w_int > 0.24 and ((c + r) % 2 == 0):
                        ch = "+" if w_int > 0.32 else "~"
                        col_rgb = lerp_rgb(col_rgb, (255, 250, 235), 0.25)
                row_out.append((ch, col_rgb, glow))
            else:
                # Background space around & between the 4 petals:
                # render floating foreground 3D halftone wave ASCII particles cleanly!
                if w_ch != " " and w_int > 0.11:
                    fade = clamp(w_int * 1.15, 0.18, 1.0)
                    f_rgb = (
                        int(clamp(round(w_rgb[0] * fade), 0, 255)),
                        int(clamp(round(w_rgb[1] * fade), 0, 255)),
                        int(clamp(round(w_rgb[2] * fade), 0, 255)),
                    )
                    row_out.append((w_ch, f_rgb, clamp(w_int * 0.85, 0.0, 1.0)))
                else:
                    row_out.append((" ", (0, 0, 0), 0.0))
        out.append(row_out)
    return out


def cells_to_ansi_string(cells) -> str:
    """Converts a cell grid into compact 24-bit truecolor ANSI text."""
    lines = []
    for row in cells:
        parts = []
        last_rgb = None
        for ch, rgb, glow in row:
            if ch == " ":
                if last_rgb is not None:
                    parts.append("\x1b[0m")
                    last_rgb = None
                parts.append(" ")
            else:
                bold = "1;" if glow > 0.48 else ""
                key = (bold, rgb)
                if key != last_rgb:
                    parts.append(f"\x1b[0;{bold}38;2;{rgb[0]};{rgb[1]};{rgb[2]}m")
                    last_rgb = key
                parts.append(ch)
        if last_rgb is not None:
            parts.append("\x1b[0m")
        lines.append("".join(parts))
    return "\n".join(lines) + "\n"


def render_ascii_cells_to_rgba(cells, font_reg: ImageFont.FreeTypeFont,
                               font_bold: ImageFont.FreeTypeFont) -> Image.Image:
    """
    Renders the ASCII character matrix crisply in JetBrains Mono onto a transparent
    RGBA canvas with a subtle luminous bloom around the foreground wave crest.
    """
    base_txt = Image.new("RGBA", (ANIM_W, ANIM_H), (0, 0, 0, 0))
    glow_txt = Image.new("RGBA", (ANIM_W, ANIM_H), (0, 0, 0, 0))
    d_base = ImageDraw.Draw(base_txt)
    d_glow = ImageDraw.Draw(glow_txt)

    for r, row in enumerate(cells):
        y = PAD_Y + r * CELL_H
        for c, (ch, rgb, glow) in enumerate(row):
            if ch == " ":
                continue
            x = PAD_X + c * CELL_W
            fnt = font_bold if glow > 0.45 else font_reg
            d_base.text((x, y), ch, font=fnt, fill=(rgb[0], rgb[1], rgb[2], 255))
            if glow > 0.14:
                ga = int(clamp(round(glow * 225.0), 0, 225))
                d_glow.text((x, y), ch, font=font_bold, fill=(rgb[0], rgb[1], rgb[2], ga))

    # Crisp luminous neon bloom strictly around the active foreground wave characters
    bloom_wide = glow_txt.filter(ImageFilter.GaussianBlur(radius=6.5))
    bloom_tight = glow_txt.filter(ImageFilter.GaussianBlur(radius=2.2))

    # Soften bloom alpha slightly so individual ASCII glyphs remain razor-sharp
    br, bg, bb, ba = bloom_wide.split()
    bloom_wide = Image.merge("RGBA", (br, bg, bb, ba.point(lambda v: int(v * 0.62))))

    out = Image.alpha_composite(bloom_wide, bloom_tight)
    out = Image.alpha_composite(out, base_txt)
    return out


def load_mono_fonts():
    f_reg = ImageFont.truetype(str(MONO_FONT_PATH), size=13)
    f_bold = ImageFont.truetype(str(MONO_FONT_PATH), size=13)
    try:
        f_reg.set_variation_by_axes([500])
        f_bold.set_variation_by_axes([750])
    except Exception:
        try:
            f_reg.set_variation_by_name("Medium")
            f_bold.set_variation_by_name("Bold")
        except Exception:
            pass
    return f_reg, f_bold


def generate_fastfetch_assets(emblem: Image.Image):
    FASTFETCH_DIR.mkdir(parents=True, exist_ok=True)
    ASCII_FRAMES_DIR.mkdir(parents=True, exist_ok=True)

    # Clean old frames if count changed
    for old in ASCII_FRAMES_DIR.glob("frame-*.ans"):
        old.unlink()

    # Kitty APNG grid (52x23 @ 8x14 px cell aspect = 1.75, breathing room for foreground wave)
    grid = sample_emblem_ascii_grid(emblem, ASCII_COLS, ASCII_ROWS, cell_aspect=1.78, pad_cols=6, pad_rows=4)
    font_reg, font_bold = load_mono_fonts()

    # 1. Static crisp high-detail ASCII logo.ans for non-animation terminals (Ptyxis / GNOME Console / Alacritty / Tilix)
    #    Uses real monospace terminal cell ratio (2.12) and tight margins so the static lotus matches
    #    Kitty's exact visual proportions without vertical stretching!
    term_wide_grid = sample_emblem_ascii_grid(emblem, 48, 17, cell_aspect=2.12, pad_cols=2, pad_rows=0)
    term_wide_hero = compose_ascii_frame_cells(term_wide_grid, 0.0)
    (FASTFETCH_DIR / "logo.ans").write_text(cells_to_ansi_string(term_wide_hero), encoding="utf-8")

    # 1b. Compact 40x14 static Kitty-proportioned ASCII art for default 80x24 plain terminals
    term_compact_grid = sample_emblem_ascii_grid(emblem, 40, 14, cell_aspect=2.12, pad_cols=2, pad_rows=0)
    term_compact_hero = compose_ascii_frame_cells(term_compact_grid, 0.0)
    (FASTFETCH_DIR / "logo-compact.ans").write_text(
        cells_to_ansi_string(term_compact_hero), encoding="utf-8"
    )

    # 2. Static crisp rendered ASCII PNG fallback (logo.png)
    hero_cells = compose_ascii_frame_cells(grid, 0.0)
    hero_rgba = render_ascii_cells_to_rgba(hero_cells, font_reg, font_bold)
    hero_rgba.save(FASTFETCH_DIR / "logo.png", format="PNG", optimize=True)

    # 3. Pre-rendered ANSI sweep frames (retained cleanly for optional standalone use)
    for i in range(ANSI_SWEEP_FRAMES):
        t = (i / float(ANSI_SWEEP_FRAMES - 1)) * 0.96 if i < ANSI_SWEEP_FRAMES - 1 else 0.0
        cells = compose_ascii_frame_cells(term_wide_grid, t)
        (ASCII_FRAMES_DIR / f"frame-{i:02d}.ans").write_text(
            cells_to_ansi_string(cells), encoding="utf-8"
        )
    compact_dir = FASTFETCH_DIR / "ascii-frames-compact"
    compact_dir.mkdir(parents=True, exist_ok=True)
    for old in compact_dir.glob("frame-*.ans"):
        old.unlink()
    for i in range(ANSI_SWEEP_FRAMES):
        t = (i / float(ANSI_SWEEP_FRAMES - 1)) * 0.96 if i < ANSI_SWEEP_FRAMES - 1 else 0.0
        cells = compose_ascii_frame_cells(term_compact_grid, t)
        (compact_dir / f"frame-{i:02d}.ans").write_text(
            cells_to_ansi_string(cells), encoding="utf-8"
        )

    # 4. 48-frame slow hypnotic RGBA APNG of pure crisp monospace ASCII art for Kitty/Ghostty/WezTerm/Konsole
    frames_rgba = []
    for i in range(NUM_FRAMES):
        t = i / float(NUM_FRAMES)
        cells = compose_ascii_frame_cells(grid, t)
        frames_rgba.append(render_ascii_cells_to_rgba(cells, font_reg, font_bold))

    apng_path = FASTFETCH_DIR / "blaze-animated.png"
    frames_rgba[0].save(
        apng_path,
        format="PNG",
        save_all=True,
        append_images=frames_rgba[1:],
        duration=FRAME_MS,
        loop=0,
        disposal=1,
        blend=0,
    )

    # 5. Legacy blaze-animated.gif mirror (matted cleanly onto Kitty #131317)
    bg = Image.new("RGBA", (ANIM_W, ANIM_H), (19, 19, 23, 255))
    gif_frames = [
        Image.alpha_composite(bg, fr).convert("RGB").quantize(colors=256, method=Image.Quantize.FASTOCTREE)
        for fr in frames_rgba
    ]
    gif_path = FASTFETCH_DIR / "blaze-animated.gif"
    gif_frames[0].save(
        gif_path,
        format="GIF",
        save_all=True,
        append_images=gif_frames[1:],
        duration=FRAME_MS,
        loop=0,
        optimize=True,
    )

    print(
        f"Generated ASCII fastfetch assets: {ASCII_COLS}x{ASCII_ROWS} grid, "
        f"blaze-animated.png ({apng_path.stat().st_size // 1024} KiB, {NUM_FRAMES} frames @ {FRAME_MS}ms = {NUM_FRAMES*FRAME_MS/1000:.2f}s), "
        f"blaze-animated.gif ({gif_path.stat().st_size // 1024} KiB), "
        f"logo.ans + {ANSI_SWEEP_FRAMES} ANSI sweep frames."
    )


def main():
    emblem = load_trimmed_emblem()
    update_all_main_logos(emblem)
    generate_fastfetch_assets(emblem)


if __name__ == "__main__":
    main()
