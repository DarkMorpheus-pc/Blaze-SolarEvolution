#!/usr/bin/env python3
"""
Deterministic generator for BlazeOS built-in flagship SolarWallpaper videos:
  1. solar_eclipse.mp4  — Distant obsidian planet solar horizon (Frame 0) gliding
                          smoothly into a luminous golden-sapphire cosmic vista (Last Frame).
  2. alpine_aurora.mp4  — Calm midnight obsidian peaks (Frame 0) blooming smoothly
                          into sweeping emerald-cyan aurora ribbons (Last Frame).

Each video is 1280x720 @ 30 FPS, 3.0 seconds (90 frames), crisp H.264 fastdecode,
~0.8–1.4 MiB, with matching .thumb.jpg previews.
"""

import math
from pathlib import Path
import subprocess
import tempfile

from PIL import Image, ImageDraw, ImageFilter

REPO_ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers"

W, H = 1280, 720
FPS = 30
FRAMES = 90  # 3.0s smooth cinematic glide


def clamp(v: float, lo: float = 0.0, hi: float = 1.0) -> float:
    return lo if v < lo else (hi if v > hi else v)


def smoothstep(t: float) -> float:
    t = clamp(t)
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


def make_vertical_gradient(w: int, h: int, top_rgb, mid_rgb, bot_rgb) -> Image.Image:
    strip = Image.new("RGB", (1, h))
    px = strip.load()
    for y in range(h):
        f = y / max(1, h - 1)
        if f < 0.55:
            c = lerp_rgb(top_rgb, mid_rgb, f / 0.55)
        else:
            c = lerp_rgb(mid_rgb, bot_rgb, (f - 0.55) / 0.45)
        px[0, y] = c
    return strip.resize((w, h), Image.Resampling.BILINEAR)


def deterministic_stars(count: int, seed: int = 42):
    stars = []
    x = seed
    for _ in range(count):
        x = (1103515245 * x + 12345) & 0x7FFFFFFF
        sx = (x % 10000) / 10000.0
        x = (1103515245 * x + 12345) & 0x7FFFFFFF
        sy = (x % 10000) / 10000.0
        x = (1103515245 * x + 12345) & 0x7FFFFFFF
        br = 0.35 + ((x % 1000) / 1000.0) * 0.65
        stars.append((sx, sy, br))
    return stars


def render_solar_eclipse_frame(idx: int, stars) -> Image.Image:
    t = smoothstep(idx / (FRAMES - 1))

    # Sky deepens & warms slightly as camera approaches the solar horizon
    top_c = lerp_rgb((4, 7, 16), (8, 16, 36), t)
    mid_c = lerp_rgb((10, 18, 38), (18, 34, 68), t)
    bot_c = lerp_rgb((18, 22, 34), (42, 32, 30), t)
    bg = make_vertical_gradient(W, H, top_c, mid_c, bot_c).convert("RGBA")

    # Starfield gently drifting upward as camera dives forward
    sdraw = ImageDraw.Draw(bg)
    for sx, sy, br in stars:
        px = sx * W
        py = ((sy * H * 0.72) - t * 48.0) % (H * 0.75)
        a = int(clamp(200 * br * (1.0 - (py / (H * 0.78)) * 0.7), 20, 210))
        r = 1.0 if br < 0.78 else 1.5
        sdraw.ellipse((px - r, py - r, px + r, py + r), fill=(225, 238, 255, a))

    # Planet horizon center & radius grow dramatically (Xiaomi SuperWallpaper camera glide!)
    planet_r = lerp(310.0, 920.0, t)
    planet_cx = W * 0.50
    planet_cy = lerp(H * 0.96, H * 1.66, t)

    # Luminous solar corona & atmospheric rim behind planet
    glow = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    gdraw = ImageDraw.Draw(glow)

    # Outer cyan/indigo atmosphere halo
    atmo_r = planet_r + lerp(55.0, 130.0, t)
    gdraw.ellipse(
        (planet_cx - atmo_r, planet_cy - atmo_r, planet_cx + atmo_r, planet_cy + atmo_r),
        fill=(56, 155, 245, int(lerp(115, 165, t))),
    )
    # Warm golden solar flare cresting right over the top limb
    sun_x = lerp(W * 0.50, W * 0.58, t)
    sun_y = planet_cy - planet_r + lerp(12.0, 28.0, t)
    rx = lerp(180.0, 440.0, t)
    ry = lerp(64.0, 145.0, t)
    gdraw.ellipse((sun_x - rx, sun_y - ry, sun_x + rx, sun_y + ry), fill=(255, 168, 52, int(lerp(175, 225, t))))
    gdraw.ellipse(
        (sun_x - rx * 0.55, sun_y - ry * 0.52, sun_x + rx * 0.55, sun_y + ry * 0.52),
        fill=(255, 238, 178, int(lerp(215, 250, t))),
    )
    glow = glow.filter(ImageFilter.GaussianBlur(radius=36.0))
    bg = Image.alpha_composite(bg, glow)

    # Obsidian planetary disc masking lower half cleanly
    planet = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    pdraw = ImageDraw.Draw(planet)
    pdraw.ellipse(
        (planet_cx - planet_r, planet_cy - planet_r, planet_cx + planet_r, planet_cy + planet_r),
        fill=(7, 9, 15, 255),
    )
    # Subtle warm lit rim arc along upper curve of planet
    rim_r = planet_r - 2.0
    pdraw.arc(
        (planet_cx - rim_r, planet_cy - rim_r, planet_cx + rim_r, planet_cy + rim_r),
        start=215,
        end=325,
        fill=(255, 210, 125, int(lerp(145, 210, t))),
        width=4,
    )
    bg = Image.alpha_composite(bg, planet)
    return bg.convert("RGB")


def render_alpine_aurora_frame(idx: int, stars) -> Image.Image:
    t = smoothstep(idx / (FRAMES - 1))

    top_c = lerp_rgb((4, 8, 18), (6, 18, 36), t)
    mid_c = lerp_rgb((8, 16, 30), (14, 38, 58), t)
    bot_c = lerp_rgb((10, 14, 22), (12, 24, 38), t)
    bg = make_vertical_gradient(W, H, top_c, mid_c, bot_c).convert("RGBA")

    sdraw = ImageDraw.Draw(bg)
    for sx, sy, br in stars:
        px = (sx * W + t * 18.0) % W
        py = sy * H * 0.62
        a = int(clamp(190 * br, 25, 200))
        sdraw.ellipse((px - 1, py - 1, px + 1, py + 1), fill=(215, 240, 255, a))

    # Sweeping multi-ribbon emerald -> cyan -> indigo aurora curtain
    aurora = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    adraw = ImageDraw.Draw(aurora)
    ribbons = [
        (0.28, (32, 212, 158), 115, 1.0),
        (0.36, (56, 189, 248), 105, -0.75),
        (0.22, (99, 102, 241), 85, 0.55),
    ]
    for base_y_frac, col, max_a, dir_s in ribbons:
        a = int(lerp(max_a * 0.45, max_a * 1.15, t))
        pts_top = []
        pts_bot = []
        for k in range(28):
            u = k / 27.0
            x = u * W
            wave = (
                math.sin(u * 4.5 + t * 2.6 * dir_s) * 48.0
                + math.cos(u * 7.2 - t * 1.9 * dir_s) * 22.0
            )
            yc = H * base_y_frac + wave - t * 24.0
            thick = lerp(45.0, 96.0, t) * (0.65 + 0.35 * math.sin(u * math.pi))
            pts_top.append((x, yc - thick * 0.6))
            pts_bot.append((x, yc + thick * 0.5))
        poly = pts_top + list(reversed(pts_bot))
        adraw.polygon(poly, fill=(col[0], col[1], col[2], clamp(a, 0, 220)))

    aurora = aurora.filter(ImageFilter.GaussianBlur(radius=34.0))
    bg = Image.alpha_composite(bg, aurora)

    # Layered parallax obsidian mountain silhouettes smoothly scaling forward
    for layer_idx, (base_h, amp, col, speed) in enumerate(
        [
            (0.68, 95.0, (13, 21, 34, 255), 18.0),
            (0.76, 82.0, (9, 14, 24, 255), 36.0),
            (0.84, 65.0, (5, 8, 14, 255), 58.0),
        ]
    ):
        mdraw = ImageDraw.Draw(bg)
        pts = [(0, H)]
        for k in range(36):
            u = k / 35.0
            x = u * W
            # Zoom outward slightly from center for cinematic parallax push-in
            uz = (u - 0.5) / (1.0 + t * (0.08 + layer_idx * 0.06)) + 0.5
            h_ridge = (
                math.sin(uz * 6.2 + layer_idx * 1.7) * amp * 0.55
                + math.cos(uz * 13.5 + layer_idx * 2.9) * amp * 0.28
                + abs(math.sin(uz * 3.1 + layer_idx)) * amp * 0.35
            )
            y = H * base_h - h_ridge + t * speed * 0.35
            pts.append((x, y))
        pts.append((W, H))
        mdraw.polygon(pts, fill=col)

    return bg.convert("RGB")


def encode_video(name: str, frame_fn):
    stars = deterministic_stars(110, seed=42 if "eclipse" in name else 99)
    webm_path = OUT_DIR / f"{name}.webm"
    thumb_path = OUT_DIR / f"{name}.thumb.jpg"

    with tempfile.TemporaryDirectory(prefix=f"swp_{name}_") as td:
        td_path = Path(td)
        for i in range(FRAMES):
            im = frame_fn(i, stars)
            im.save(td_path / f"f_{i:04d}.png", format="PNG", compress_level=1)
            if i == FRAMES - 1:
                im.resize((360, 202), Image.Resampling.LANCZOS).save(thumb_path, format="JPEG", quality=88)

        subprocess.run(
            [
                "ffmpeg",
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-framerate",
                str(FPS),
                "-i",
                str(td_path / "f_%04d.png"),
                "-c:v",
                "libvpx",
                "-b:v",
                "4500k",
                "-crf",
                "10",
                "-deadline",
                "good",
                "-cpu-used",
                "4",
                "-pix_fmt",
                "yuv420p",
                str(webm_path),
            ],
            check=True,
        )
    print(f"Generated {webm_path.name}: {webm_path.stat().st_size / 1024:.1f} KiB")


def main():
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    encode_video("solar_eclipse", render_solar_eclipse_frame)
    encode_video("alpine_aurora", render_alpine_aurora_frame)


if __name__ == "__main__":
    main()
