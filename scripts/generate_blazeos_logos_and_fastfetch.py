#!/usr/bin/env python3
"""
Deterministic generator for BlazeOS SolarEvolution main logos and animated
fastfetch terminal branding (APNG + GIF + static PNG + 24-bit truecolor ANSI).

Uses the official 4-petal Gold+Red Blaze SolarEvolution emblem
(blazeos_custom_apps/usr/share/blazeos/gdm/logo.png) across all desktop,
SolarUI, pixmap, and fastfetch assets while leaving the Plymouth boot
animation theme untouched.
"""

import base64
import io
import math
from pathlib import Path
from PIL import Image, ImageChops, ImageDraw, ImageEnhance, ImageFilter

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC_LOGO = REPO_ROOT / "blazeos_custom_apps/usr/share/blazeos/gdm/logo.png"
FASTFETCH_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/blazeos/fastfetch"

# Animated fastfetch canvas (clean ~1.38:1 aspect matching 34x17 cells in Kitty)
ANIM_W = 320
ANIM_H = 232
NUM_FRAMES = 36
FRAME_MS = 65  # ~2.34s silky continuous loop (~15.4 FPS)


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
    """Same Blaze SolarEvolution harmony as the Plymouth boot animation."""
    s = clamp(phase * 0.92 + u * 0.28 - 0.08)
    gold = (255, 220, 88)
    amber = (248, 138, 42)
    crimson = (226, 56, 48)
    sky = (64, 194, 248)
    sapphire = (58, 108, 232)
    deep_indigo = (32, 62, 168)

    if s < 0.24:
        return lerp_rgb(gold, amber, s / 0.24)
    if s < 0.48:
        return lerp_rgb(amber, crimson, (s - 0.24) / 0.24)
    if s < 0.70:
        return lerp_rgb(crimson, sky, (s - 0.48) / 0.22)
    if s < 0.86:
        return lerp_rgb(sky, sapphire, (s - 0.70) / 0.16)
    return lerp_rgb(sapphire, deep_indigo, (s - 0.86) / 0.14)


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
        # BlazeOS system icons
        ("blazeos_custom_apps/usr/share/blazeos/icons/blazeos-logo.png", 64, 64, 0.88),
        ("blazeos_custom_apps/usr/share/blazeos/icons/blazeos-logo-48.png", 48, 48, 0.88),
        ("blazeos_custom_apps/usr/share/blazeos/icons/blazeos-logo-128.png", 128, 128, 0.86),
        ("blazeos_custom_apps/usr/share/blazeos/icons/blazeos-logo-256.png", 256, 256, 0.86),
        # Pixmaps (OS branding + Fedora overrides)
        ("blazeos_custom_apps/usr/share/pixmaps/blaze-logo.png", 256, 256, 0.86),
        ("blazeos_custom_apps/usr/share/pixmaps/solar-logo.png", 256, 256, 0.86),
        ("blazeos_custom_apps/usr/share/pixmaps/fedora-logo.png", 328, 140, 0.86),
        ("blazeos_custom_apps/usr/share/pixmaps/fedora-logo-small.png", 112, 48, 0.88),
        ("blazeos_custom_apps/usr/share/pixmaps/fedora-logo-sprite.png", 112, 48, 0.88),
        # SolarUI compiled-in assets (Start button + Settings About + Branding)
        ("solarui/data/icons/solar-logo-48.png", 48, 48, 0.90),
        ("solarui/data/icons/solar-logo-256.png", 256, 256, 0.86),
        ("solarui/data/icons/blaze-logo-256.png", 256, 256, 0.86),
        ("solarui/data/icons/blaze-logo-wide.png", 320, 170, 0.88),
        # Runtime mirror under /usr/share/solarui/icons
        ("blazeos_custom_apps/usr/share/solarui/icons/solar-logo-48.png", 48, 48, 0.90),
        ("blazeos_custom_apps/usr/share/solarui/icons/solar-logo-256.png", 256, 256, 0.86),
        ("blazeos_custom_apps/usr/share/solarui/icons/blaze-logo-256.png", 256, 256, 0.86),
        ("blazeos_custom_apps/usr/share/solarui/icons/blaze-logo-wide.png", 320, 170, 0.88),
    ]
    for rel, w, h, ratio in targets:
        out = REPO_ROOT / rel
        out.parent.mkdir(parents=True, exist_ok=True)
        img = fit_on_canvas(emblem, w, h, fill_ratio=ratio)
        img.save(out, format="PNG", optimize=True)

    # Full-color scalable SVGs for LOGO=blazeos-logo & fedora-logo-sprite.svg
    svg_256 = fit_on_canvas(emblem, 256, 256, fill_ratio=0.86)
    write_svg_wrapping_png(
        svg_256,
        REPO_ROOT / "blazeos_custom_apps/usr/share/icons/hicolor/scalable/apps/blazeos-logo.svg",
        256,
        256,
    )
    svg_sprite = fit_on_canvas(emblem, 112, 48, fill_ratio=0.88)
    write_svg_wrapping_png(
        svg_sprite,
        REPO_ROOT / "blazeos_custom_apps/usr/share/pixmaps/fedora-logo-sprite.svg",
        112,
        48,
    )
    print(f"Updated {len(targets)} PNG logos + 2 SVG brand logos.")


def build_edge_feather_mask(w: int, h: int, margin: int = 24) -> Image.Image:
    mask = Image.new("L", (w, h), 255)
    px = mask.load()
    for y in range(h):
        fy = min(1.0, y / margin, (h - 1 - y) / margin)
        sy = fy * fy * (3.0 - 2.0 * fy) if fy < 1.0 else 1.0
        for x in range(w):
            fx = min(1.0, x / margin, (w - 1 - x) / margin)
            sx = fx * fx * (3.0 - 2.0 * fx) if fx < 1.0 else 1.0
            px[x, y] = int(round(255.0 * sx * sy))
    return mask


def render_solar_wave_layer(t: float, edge_mask: Image.Image) -> Image.Image:
    """
    Renders the Plymouth-signature 3D luminous halftone silk wave sweeping
    across the 4-petal Blaze emblem over transparent RGBA.
    Active during t in [0.06, 0.90] so frame 0 stays crisp and clean as a
    static PNG fallback while looping seamlessly in Kitty & WezTerm.
    """
    aura = Image.new("RGBA", (ANIM_W, ANIM_H), (0, 0, 0, 0))
    dots = Image.new("RGBA", (ANIM_W, ANIM_H), (0, 0, 0, 0))

    env_in = smoothstep(0.05, 0.22, t)
    env_out = 1.0 - smoothstep(0.68, 0.92, t)
    intensity = env_in * env_out
    if intensity <= 0.004:
        return Image.new("RGBA", (ANIM_W, ANIM_H), (0, 0, 0, 0))

    sweep = smoothstep(0.10, 0.86, t)
    cx = lerp(ANIM_W * 0.28, ANIM_W * 0.74, sweep)
    rise = smoothstep(0.06, 0.40, t)
    cy = lerp(ANIM_H * 0.62, ANIM_H * 0.48, rise)

    # 1. Volumetric Blaze nebula aura behind the halftone ribbon
    adraw = ImageDraw.Draw(aura)
    blobs = [
        (-10.0 + 18.0 * sweep, -22.0 * rise + 4.0, 68, 52, 0.82, 0.30),
        (-22.0 * (1.0 - sweep) + 22.0 * sweep, 10.0 * (1.0 - rise) - 4.0 * rise, 76, 46, 0.14, 0.48),
        (14.0 + 28.0 * sweep, 12.0 - 8.0 * sweep, 58, 36, 0.44, 0.54),
        (6.0 + 24.0 * sweep, 8.0 - 8.0 * sweep, 38, 22, 0.24, 0.40),
    ]
    for ox, oy, rx, ry, u_col, a_scale in blobs:
        bx = cx + ox
        by = cy + oy
        r, g, b = wave_palette(u_col, t)
        alpha = int(clamp(255.0 * intensity * a_scale, 0, 215))
        adraw.ellipse((bx - rx, by - ry, bx + rx, by + ry), fill=(r, g, b, alpha))

    # Warm solar-gold ignition core during early rise
    early_core = smoothstep(0.06, 0.20, t) * (1.0 - smoothstep(0.26, 0.44, t))
    if early_core > 0.01:
        r, g, b = lerp_rgb((255, 242, 152), (248, 132, 54), smoothstep(0.12, 0.34, t))
        a = int(clamp(210.0 * early_core, 0, 210))
        adraw.ellipse((cx - 32, cy + 4, cx + 32, cy + 20), fill=(r, g, b, a))

    aura = aura.filter(ImageFilter.GaussianBlur(radius=18.0))

    # 2. Delicate 3D halftone dotted silk wave
    ddraw = ImageDraw.Draw(dots)
    cols = 42
    rows = 20
    phase_ang = t * math.pi * 2.5

    for j in range(rows):
        v = (j / (rows - 1)) * 2.0 - 1.0
        for i in range(cols):
            u = (i / (cols - 1)) * 2.0 - 1.0
            dist2 = (u * u) * 0.84 + (v * v) * 1.15
            if dist2 > 1.08:
                continue

            z = (
                0.50 * math.sin(u * 3.1 - phase_ang * 1.15 + v * 0.9) * math.cos(v * 1.7)
                + 0.32 * math.cos(v * 2.8 + phase_ang * 0.85 - u * 1.3)
            )
            persp = 1.0 / (1.58 - 0.38 * z)
            spread_x = lerp(68.0, 126.0, smoothstep(0.08, 0.56, t))
            spread_y = lerp(36.0, 68.0, smoothstep(0.08, 0.56, t))

            px = cx + (u * spread_x + 18.0 * z * math.sin(v * 1.7)) * persp
            py = cy + (v * spread_y - 18.0 * z) * persp

            edge_fade = smoothstep(1.08, 0.22, dist2)
            crest_boost = smoothstep(-0.35, 0.65, z)
            dot_alpha = int(clamp(190.0 * intensity * edge_fade * (0.24 + 0.76 * crest_boost), 0, 200))
            if dot_alpha < 8:
                continue

            base_rgb = wave_palette((u + 1.0) * 0.5, t)
            hi_mix = clamp((z - 0.08) * 1.05)
            rgb = lerp_rgb(base_rgb, (245, 250, 255), hi_mix * 0.60)
            rad = clamp(0.65 + 0.75 * persp * (0.35 + 0.65 * crest_boost), 0.6, 1.5)
            ddraw.ellipse((px - rad, py - rad, px + rad, py + rad), fill=(rgb[0], rgb[1], rgb[2], dot_alpha))

    dots_glow = dots.filter(ImageFilter.GaussianBlur(radius=1.4))
    out = Image.alpha_composite(aura, dots_glow)
    out = Image.alpha_composite(out, dots)

    r, g, b, a = out.split()
    return Image.merge("RGBA", (r, g, b, ImageChops.multiply(a, edge_mask)))


def render_animated_emblem(t: float, sharp: Image.Image, blur_sm: Image.Image, blur_md: Image.Image,
                           bright: Image.Image, x_left: float, x_right: float) -> Image.Image:
    """
    Keeps the 4-petal Blaze emblem unmistakably visible at all times while
    passing an optical focus + luminous solar specular wave across it synced
    to the Plymouth halftone silk ribbon.
    """
    # At t == 0 or t >= 0.88: razor-sharp hero logo (perfect static PNG frame 0 & seamless loop)
    if t <= 0.02 or t >= 0.88:
        return sharp.copy()

    wave_strength = smoothstep(0.06, 0.22, t) * (1.0 - smoothstep(0.66, 0.86, t))
    span = (x_right - x_left) + 130.0
    front_x = (x_left - 65.0) + span * smoothstep(0.12, 0.80, t)

    m_sharp = Image.new("L", (ANIM_W, 1), 255)
    m_sm = Image.new("L", (ANIM_W, 1), 0)
    m_md = Image.new("L", (ANIM_W, 1), 0)
    m_hi = Image.new("L", (ANIM_W, 1), 0)

    ps, p1, p2, ph = m_sharp.load(), m_sm.load(), m_md.load(), m_hi.load()
    for x in range(ANIM_W):
        dist = abs(x - front_x)
        # Soft localized optical focus ripple + warm luminous gleam right on the wave crest
        focus_band = math.exp(-(dist * dist) / (2.0 * 28.0 * 28.0)) * wave_strength
        glow_band = math.exp(-(dist * dist) / (2.0 * 20.0 * 20.0)) * wave_strength
        w_sharp = clamp(1.0 - 0.52 * focus_band, 0.42, 1.0)
        ps[x, 0] = int(round(w_sharp * 255.0))
        p1[x, 0] = int(round(clamp(focus_band * 0.72, 0.0, 1.0) * 255.0))
        p2[x, 0] = int(round(clamp(focus_band * 0.44, 0.0, 1.0) * 255.0))
        ph[x, 0] = int(round(clamp(glow_band * 0.58, 0.0, 1.0) * 255.0))

    def mask_layer(img: Image.Image, m1d: Image.Image) -> Image.Image:
        m2d = m1d.resize((ANIM_W, ANIM_H), Image.Resampling.NEAREST)
        r, g, b, a = img.split()
        return Image.merge("RGBA", (r, g, b, ImageChops.multiply(a, m2d)))

    comp = Image.new("RGBA", (ANIM_W, ANIM_H), (0, 0, 0, 0))
    for layer, m in ((blur_md, m_md), (blur_sm, m_sm), (sharp, m_sharp), (bright, m_hi)):
        comp = Image.alpha_composite(comp, mask_layer(layer, m))
    return comp


def render_ansi_halfblock(emblem: Image.Image, cols: int = 34) -> str:
    """Renders crisp 24-bit truecolor ANSI half-block art for non-graphics terminals."""
    ew, eh = emblem.size
    target_w = cols
    # Each terminal cell holds 2 vertical pixels via ▀/▄ (aspect ~1:1 in cell space)
    target_h = max(8, int(round(cols * (eh / ew))))
    if target_h % 2 == 1:
        target_h += 1
    img = emblem.resize((target_w, target_h), Image.Resampling.LANCZOS)
    px = img.load()
    lines = []
    for y in range(0, target_h, 2):
        row = []
        for x in range(target_w):
            r1, g1, b1, a1 = px[x, y]
            r2, g2, b2, a2 = px[x, y + 1]
            t1 = a1 >= 96
            t2 = a2 >= 96
            if t1 and t2:
                row.append(f"\x1b[38;2;{r1};{g1};{b1};48;2;{r2};{g2};{b2}m\u2580")
            elif t1 and not t2:
                row.append(f"\x1b[0;38;2;{r1};{g1};{b1}m\u2580")
            elif not t1 and t2:
                row.append(f"\x1b[0;38;2;{r2};{g2};{b2}m\u2584")
            else:
                row.append("\x1b[0m ")
        lines.append("".join(row) + "\x1b[0m")
    return "\n".join(lines) + "\n"


def generate_fastfetch_assets(emblem: Image.Image):
    FASTFETCH_DIR.mkdir(parents=True, exist_ok=True)

    # Fit emblem generously into the 320x232 canvas with room around it for the ambient halo & wave
    ew, eh = emblem.size
    target_w = 244
    target_h = int(round(target_w * (eh / ew)))
    hero_emblem = emblem.resize((target_w, target_h), Image.Resampling.LANCZOS)
    paste_x = (ANIM_W - target_w) // 2
    paste_y = (ANIM_H - target_h) // 2

    sharp = Image.new("RGBA", (ANIM_W, ANIM_H), (0, 0, 0, 0))
    sharp.alpha_composite(hero_emblem, (paste_x, paste_y))

    blur_sm = sharp.filter(ImageFilter.GaussianBlur(radius=3.0))
    blur_md = sharp.filter(ImageFilter.GaussianBlur(radius=7.5))

    # Warm radiant specular highlight copy of the petals
    rgb_bright = ImageEnhance.Brightness(sharp.convert("RGB")).enhance(1.38)
    rgb_bright = ImageEnhance.Color(rgb_bright).enhance(1.18)
    bright = rgb_bright.convert("RGBA")
    bright.putalpha(sharp.getchannel("A"))

    # Subtle steady ambient solar halo behind the emblem (breathing gently across frames)
    base_halo = Image.new("RGBA", (ANIM_W, ANIM_H), (0, 0, 0, 0))
    hdraw = ImageDraw.Draw(base_halo)
    hdraw.ellipse((paste_x + 18, paste_y - 6, paste_x + target_w - 18, paste_y + target_h // 2 + 24),
                  fill=(255, 206, 70, 56))
    hdraw.ellipse((paste_x + 4, paste_y + target_h // 3, paste_x + target_w - 4, paste_y + target_h + 14),
                  fill=(232, 62, 46, 62))
    base_halo = base_halo.filter(ImageFilter.GaussianBlur(radius=22.0))

    edge_mask = build_edge_feather_mask(ANIM_W, ANIM_H, margin=22)
    r, g, b, a = base_halo.split()
    base_halo = Image.merge("RGBA", (r, g, b, ImageChops.multiply(a, edge_mask)))

    # Static crisp PNG fallback
    static_png = Image.alpha_composite(base_halo, sharp)
    static_png.save(FASTFETCH_DIR / "logo.png", format="PNG", optimize=True)

    # 36-frame silky loop RGBA APNG (exact Plymouth halftone wave + optical focus shimmer)
    frames_rgba = []
    for i in range(NUM_FRAMES):
        t = i / float(NUM_FRAMES)
        # Gentle breathing ambient halo (smooth sinusoidal cycle -> seamless wrap at t=0/1)
        breath = 0.72 + 0.28 * (0.5 - 0.5 * math.cos(2.0 * math.pi * t))
        hr, hg, hb, ha = base_halo.split()
        ha_scaled = ha.point(lambda v: int(round(v * breath)))
        frame = Image.merge("RGBA", (hr, hg, hb, ha_scaled))

        wave = render_solar_wave_layer(t, edge_mask)
        # Put volumetric wave glow behind the emblem, then emblem, then subtle front halftone veil
        frame = Image.alpha_composite(frame, wave)
        emb = render_animated_emblem(t, sharp, blur_sm, blur_md, bright, float(paste_x), float(paste_x + target_w))
        frame = Image.alpha_composite(frame, emb)

        # Delicate foreground sparkle pass (22% of wave alpha) so halftone crest crosses softly over petals
        wr, wg, wb, wa = wave.split()
        wa_front = wa.point(lambda v: int(round(v * 0.24)))
        frame = Image.alpha_composite(frame, Image.merge("RGBA", (wr, wg, wb, wa_front)))
        frames_rgba.append(frame)

    apng_path = FASTFETCH_DIR / "blaze-animated.png"
    frames_rgba[0].save(
        apng_path,
        format="PNG",
        save_all=True,
        append_images=frames_rgba[1:],
        duration=FRAME_MS,
        loop=0,
        disposal=1,  # OP_BACKGROUND (clear previous frame cleanly before next RGBA frame)
        blend=0,     # OP_SOURCE (replace pixels directly — zero alpha accumulation)
    )

    # Also refresh legacy blaze-animated.gif (matted cleanly onto Kitty dark #131317 so zero jagged alpha)
    gif_frames = []
    bg = Image.new("RGBA", (ANIM_W, ANIM_H), (19, 19, 23, 255))
    for fr in frames_rgba:
        flat = Image.alpha_composite(bg, fr).convert("RGB").quantize(colors=256, method=Image.Quantize.FASTOCTREE)
        gif_frames.append(flat)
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

    # Truecolor ANSI half-block fallback for TTY / Alacritty / SSH
    ans_text = render_ansi_halfblock(emblem, cols=34)
    (FASTFETCH_DIR / "logo.ans").write_text(ans_text, encoding="utf-8")

    # Export 4 preview keyframes into /tmp for quick visual verification if needed
    print(
        f"Generated fastfetch assets: blaze-animated.png ({apng_path.stat().st_size // 1024} KiB, {NUM_FRAMES} frames), "
        f"blaze-animated.gif ({gif_path.stat().st_size // 1024} KiB), logo.png, logo.ans"
    )
    return frames_rgba


def main():
    emblem = load_trimmed_emblem()
    update_all_main_logos(emblem)
    generate_fastfetch_assets(emblem)


if __name__ == "__main__":
    main()
