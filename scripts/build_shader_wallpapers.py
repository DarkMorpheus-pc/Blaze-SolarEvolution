#!/usr/bin/env python3
"""Compile BlazeOS Qt6 GPU Shader wallpapers (.frag -> .frag.qsb), validate
Shader ABI v1 std140 reflection via qsb-qt6, render pixel-exact 1920x1080
Light & Dark posters + 640x360 thumbnails + verification contact sheets, and
emit .meta.json manifests.

Zero hardcoded user home paths; resolves repo root relative to this script.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw

REPO_ROOT = Path(__file__).resolve().parent.parent
SHADER_SRC_DIR = REPO_ROOT / "solarui/assets/wallpapers/shaders"
OUT_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers"

REQUIRED_ABI_UNIFORMS = (
    "qt_Matrix",
    "qt_Opacity",
    "uTime",
    "uSpeed",
    "uDarkMode",
    "uResolution",
    "uAccent",
)

SHADER_CATALOG = [
    {
        "id": "prism_squircle",
        "title_tr": "Prizma Squircle",
        "title_en": "Prism Squircle",
        "sort_order": 20,
        "theme_adaptive": True,
        "accent_reactive": False,
        "fps_hw": 60,
        "fps_sw": 12,
        "speed": 1.0,
        "poster_time": 1.65,
        "poster_dark_time": 5.35,
        "thumb_dark": 0.0,
        "contact_samples": [
            ("Light t=0.15s", 0.15, 0.0, "#38bdf8"),
            ("Light t=1.65s", 1.65, 0.0, "#38bdf8"),
            ("Light t=5.35s", 5.35, 0.0, "#38bdf8"),
            ("Dark t=0.15s", 0.15, 1.0, "#38bdf8"),
            ("Dark t=1.65s", 1.65, 1.0, "#38bdf8"),
            ("Dark t=5.35s", 5.35, 1.0, "#38bdf8"),
        ],
    },
    {
        "id": "silk_wave",
        "title_tr": "İpek Dalga",
        "title_en": "Silk Wave",
        "sort_order": 30,
        "theme_adaptive": True,
        "accent_reactive": False,
        "fps_hw": 60,
        "fps_sw": 12,
        "speed": 1.0,
        "poster_time": 2.40,
        "poster_light_time": 6.20,
        "thumb_dark": 1.0,
        "contact_samples": [
            ("Dark t=0.0s", 0.0, 1.0, "#38bdf8"),
            ("Dark t=2.4s", 2.4, 1.0, "#38bdf8"),
            ("Dark t=8.0s", 8.0, 1.0, "#38bdf8"),
            ("Light t=0.0s", 0.0, 0.0, "#38bdf8"),
            ("Light t=2.4s", 2.4, 0.0, "#38bdf8"),
            ("Light t=8.0s", 8.0, 0.0, "#38bdf8"),
        ],
    },
    {
        "id": "liquid_glass",
        "title_tr": "Sıvı Cam Küreler",
        "title_en": "Liquid Glass Spheres",
        "sort_order": 15,
        "theme_adaptive": True,
        "accent_reactive": True,
        "fps_hw": 60,
        "fps_sw": 12,
        "speed": 0.45,
        "poster_time": 2.50,
        "poster_lock_time": 0.0,
        "color_variants": [
            {
                "id": "sapphire",
                "label_tr": "Okyanus Mavi",
                "label_en": "Ocean Blue",
                "hex": "#2f8cff",
                "poster": "liquid_glass.poster_sapphire.jpg",
                "poster_light": "liquid_glass.poster_sapphire_light.jpg",
            },
            {
                "id": "amber",
                "label_tr": "Günbatımı Turuncu",
                "label_en": "Sunset Orange",
                "hex": "#ff6a24",
                "poster": "liquid_glass.poster_amber.jpg",
                "poster_light": "liquid_glass.poster_amber_light.jpg",
            },
            {
                "id": "violet",
                "label_tr": "Kraliyet Moru",
                "label_en": "Royal Violet",
                "hex": "#9d4edd",
                "poster": "liquid_glass.poster_violet.jpg",
                "poster_light": "liquid_glass.poster_violet_light.jpg",
            },
            {
                "id": "emerald",
                "label_tr": "Zümrüt",
                "label_en": "Emerald",
                "hex": "#10b981",
                "poster": "liquid_glass.poster_emerald.jpg",
                "poster_light": "liquid_glass.poster_emerald_light.jpg",
            },
            {
                "id": "system",
                "label_tr": "Sistem Rengi",
                "label_en": "System Accent",
                "hex": "",
            },
        ],
        "contact_samples": [
            ("Sapphire Lock t=0.0", 0.0, 1.0, "#2f8cff"),
            ("Sapphire Open t=2.5", 2.5, 1.0, "#2f8cff"),
            ("Amber Open t=2.5", 2.5, 1.0, "#ff6a24"),
            ("Violet Open t=2.5", 2.5, 1.0, "#9d4edd"),
            ("Emerald Open t=2.5", 2.5, 1.0, "#10b981"),
            ("Sapphire Light t=2.5", 2.5, 0.0, "#2f8cff"),
        ],
    },
]


def find_qsb() -> str:
    for cand in ("/usr/bin/qsb-qt6", "/usr/lib64/qt6/bin/qsb", shutil.which("qsb-qt6"), shutil.which("qsb")):
        if cand and Path(cand).is_file():
            return str(cand)
    raise RuntimeError("qsb-qt6 not found; install qt6-qtshadertools")


def find_chrome() -> str:
    for cand in (
        shutil.which("google-chrome"),
        shutil.which("google-chrome-stable"),
        shutil.which("chromium"),
        shutil.which("chromium-browser"),
        "/usr/bin/google-chrome",
    ):
        if cand and Path(cand).is_file():
            return str(cand)
    raise RuntimeError("No Chromium/Google Chrome binary found for headless WebGL2 poster capture")


def compile_and_verify_qsb(qsb_bin: str, frag_path: Path, qsb_out: Path) -> None:
    qsb_out.parent.mkdir(parents=True, exist_ok=True)
    cmd = [qsb_bin, "--qt6", "-o", str(qsb_out), str(frag_path)]
    proc = subprocess.run(cmd, capture_output=True, text=True)
    if proc.returncode != 0:
        raise RuntimeError(f"qsb-qt6 failed for {frag_path.name}:\n{proc.stderr}\n{proc.stdout}")

    dump = subprocess.run([qsb_bin, "-d", str(qsb_out)], capture_output=True, text=True, check=True)
    reflection = dump.stdout + "\n" + dump.stderr
    missing = [u for u in REQUIRED_ABI_UNIFORMS if u not in reflection]
    if missing:
        raise RuntimeError(
            f"Shader ABI v1 reflection check failed for {frag_path.name}; missing uniforms: {missing}"
        )
    size_kb = qsb_out.stat().st_size / 1024.0
    print(f"[OK] Compiled & verified {qsb_out.name} ({size_kb:.1f} KiB) — ABI v1 reflection complete")


def qt_frag_to_webgl2(src: str) -> str:
    """Translate a Qt6 Shader ABI v1 #version 440 fragment shader to WebGL2 GLSL 300 es
    while preserving the mathematical shader body verbatim."""
    lines = src.splitlines()
    out_lines: list[str] = []
    in_ubuf = False
    for line in lines:
        stripped = line.strip()
        if stripped.startswith("#version"):
            continue
        if stripped.startswith("layout(location = 0) in vec2 qt_TexCoord0"):
            continue
        if stripped.startswith("layout(location = 0) out vec4 fragColor"):
            continue
        if re.match(r"layout\s*\(.*std140.*\)\s*uniform\s+\w+\s*\{", stripped):
            in_ubuf = True
            continue
        if in_ubuf:
            if "}" in stripped:
                in_ubuf = False
            continue
        out_lines.append(line)

    body = "\n".join(out_lines)
    # Replace ubuf.<member> with direct WebGL2 uniform names
    for name in ("qt_Opacity", "uTime", "uSpeed", "uDarkMode", "uResolution", "uAccent"):
        body = re.sub(rf"\bubuf\.{name}\b", name, body)

    header = """#version 300 es
precision highp float;
in vec2 qt_TexCoord0;
out vec4 fragColor;
uniform float qt_Opacity;
uniform float uTime;
uniform float uSpeed;
uniform float uDarkMode;
uniform vec2 uResolution;
uniform vec4 uAccent;
"""
    return header + "\n" + body


def parse_hex_rgb(hex_color: str) -> tuple[float, float, float]:
    h = hex_color.strip().lstrip("#")
    if len(h) != 6:
        return (0.22, 0.74, 0.97)
    return (int(h[0:2], 16) / 255.0, int(h[2:4], 16) / 255.0, int(h[4:6], 16) / 255.0)


def render_webgl2_frame(
    chrome_bin: str,
    webgl_frag: str,
    width: int,
    height: int,
    time_s: float,
    dark_mode: float,
    out_png: Path,
    tmpdir: Path,
    accent_hex: str = "#38bdf8",
) -> None:
    ar, ag, ab = parse_hex_rgb(accent_hex)
    html_path = tmpdir / f"render_{out_png.stem}.html"
    frag_json = json.dumps(webgl_frag)
    html = f"""<!doctype html>
<html>
<head><meta charset="utf-8"><style>
html, body {{ margin: 0; padding: 0; overflow: hidden; background: #000; width: {width}px; height: {height}px; }}
canvas {{ display: block; width: {width}px; height: {height}px; }}
</style></head>
<body>
<canvas id="c" width="{width}" height="{height}"></canvas>
<script>
const canvas = document.getElementById('c');
const gl = canvas.getContext('webgl2', {{ preserveDrawingBuffer: true, antialias: false, alpha: false }});
if (!gl) {{ document.body.style.background = '#f00'; throw new Error('No WebGL2'); }}
const vsSrc = `#version 300 es
in vec2 aPos;
out vec2 qt_TexCoord0;
void main() {{
  qt_TexCoord0 = vec2(aPos.x * 0.5 + 0.5, 0.5 - aPos.y * 0.5);
  gl_Position = vec4(aPos, 0.0, 1.0);
}}`;
const fsSrc = {frag_json};
function compile(type, src) {{
  const s = gl.createShader(type);
  gl.shaderSource(s, src);
  gl.compileShader(s);
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {{
    throw new Error(gl.getShaderInfoLog(s));
  }}
  return s;
}}
const prog = gl.createProgram();
gl.attachShader(prog, compile(gl.VERTEX_SHADER, vsSrc));
gl.attachShader(prog, compile(gl.FRAGMENT_SHADER, fsSrc));
gl.linkProgram(prog);
if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {{
  throw new Error(gl.getProgramInfoLog(prog));
}}
gl.useProgram(prog);
const buf = gl.createBuffer();
gl.bindBuffer(gl.ARRAY_BUFFER, buf);
gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 1,-1, -1,1, 1,1]), gl.STATIC_DRAW);
const loc = gl.getAttribLocation(prog, 'aPos');
gl.enableVertexAttribArray(loc);
gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
gl.viewport(0, 0, {width}, {height});
gl.uniform1f(gl.getUniformLocation(prog, 'qt_Opacity'), 1.0);
gl.uniform1f(gl.getUniformLocation(prog, 'uTime'), {time_s:.6f});
gl.uniform1f(gl.getUniformLocation(prog, 'uSpeed'), 1.0);
gl.uniform1f(gl.getUniformLocation(prog, 'uDarkMode'), {dark_mode:.6f});
gl.uniform2f(gl.getUniformLocation(prog, 'uResolution'), {width:.1f}, {height:.1f});
gl.uniform4f(gl.getUniformLocation(prog, 'uAccent'), {ar:.6f}, {ag:.6f}, {ab:.6f}, 1.0);
gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
gl.finish();
</script>
</body></html>
"""
    html_path.write_text(html, encoding="utf-8")
    user_data = tmpdir / f"profile_{out_png.stem}"
    cmd = [
        chrome_bin,
        "--headless=new",
        "--no-sandbox",
        "--disable-gpu-sandbox",
        "--disable-crash-reporter",
        "--disable-breakpad",
        "--disable-dev-shm-usage",
        "--use-gl=angle",
        "--use-angle=swiftshader-webgl",
        "--enable-unsafe-swiftshader",
        "--hide-scrollbars",
        f"--user-data-dir={user_data}",
        f"--window-size={width},{height}",
        "--force-device-scale-factor=1",
        f"--screenshot={out_png}",
        f"file://{html_path}",
    ]
    last_err = ""
    for _attempt in range(2):
        proc = subprocess.run(cmd, capture_output=True, text=True)
        if out_png.is_file() and out_png.stat().st_size > 1024:
            return
        last_err = proc.stderr[-600:]
    raise RuntimeError(f"Headless Chrome capture failed for {out_png.name}:\n{last_err}")


def save_jpg(src_png: Path, dst_jpg: Path, size: tuple[int, int] | None = None, quality: int = 94) -> None:
    with Image.open(src_png) as im:
        rgb = im.convert("RGB")
        if size is not None:
            rgb = rgb.resize(size, Image.Resampling.LANCZOS)
        rgb.save(dst_jpg, format="JPEG", quality=quality, subsampling=0)


def build_contact_sheet(
    chrome_bin: str,
    webgl_frag: str,
    samples: list[tuple[str, float, float, str]],
    out_sheet: Path,
    tmpdir: Path,
) -> None:
    tw, th = 640, 360
    cols, rows = 3, 2
    sheet = Image.new("RGB", (tw * cols, th * rows), (12, 14, 18))
    draw = ImageDraw.Draw(sheet)
    for idx, (label, t_s, dm, acc_hex) in enumerate(samples):
        tile_png = tmpdir / f"tile_{out_sheet.stem}_{idx}.png"
        render_webgl2_frame(chrome_bin, webgl_frag, tw, th, t_s, dm, tile_png, tmpdir, accent_hex=acc_hex)
        with Image.open(tile_png) as tile:
            r = idx // cols
            c = idx % cols
            sheet.paste(tile.convert("RGB"), (c * tw, r * th))
            draw.rectangle([c * tw + 8, r * th + 8, c * tw + 225, r * th + 30], fill=(0, 0, 0))
            draw.text((c * tw + 14, r * th + 13), label, fill=(240, 245, 255))
    out_sheet.parent.mkdir(parents=True, exist_ok=True)
    sheet.save(out_sheet, format="PNG")
    print(f"[OK] Saved contact sheet: {out_sheet}")


def build_one(
    qsb_bin: str,
    chrome_bin: str,
    spec: dict,
    contact_dir: Path | None,
    tmpdir: Path,
) -> None:
    sid = spec["id"]
    frag_path = SHADER_SRC_DIR / f"{sid}.frag"
    qsb_out = OUT_DIR / f"{sid}.frag.qsb"
    compile_and_verify_qsb(qsb_bin, frag_path, qsb_out)

    webgl_frag = qt_frag_to_webgl2(frag_path.read_text(encoding="utf-8"))

    if sid == "prism_squircle":
        light_png = tmpdir / f"{sid}_light.png"
        dark_png = tmpdir / f"{sid}_dark.png"
        render_webgl2_frame(chrome_bin, webgl_frag, 1920, 1080, spec["poster_time"], 0.0, light_png, tmpdir)
        render_webgl2_frame(chrome_bin, webgl_frag, 1920, 1080, spec["poster_dark_time"], 1.0, dark_png, tmpdir)
        save_jpg(light_png, OUT_DIR / f"{sid}.poster.jpg")
        save_jpg(dark_png, OUT_DIR / f"{sid}.poster_dark.jpg")
        save_jpg(light_png, OUT_DIR / f"{sid}.thumb.jpg", size=(640, 360), quality=92)
        meta = {
            "id": sid,
            "kind": "shader",
            "title_tr": spec["title_tr"],
            "title_en": spec["title_en"],
            "entry": f"{sid}.frag.qsb",
            "transition_video": None,
            "poster": f"{sid}.poster.jpg",
            "poster_dark": f"{sid}.poster_dark.jpg",
            "poster_light": f"{sid}.poster.jpg",
            "thumb": f"{sid}.thumb.jpg",
            "supports_transition": True,
            "theme_adaptive": spec["theme_adaptive"],
            "fps_hw": spec["fps_hw"],
            "fps_sw": spec["fps_sw"],
            "speed": spec["speed"],
            "accent_reactive": spec["accent_reactive"],
            "sort_order": spec["sort_order"],
        }
    elif sid == "liquid_glass":
        variants = spec["color_variants"]
        default_dark_png = None
        default_light_png = None
        for v in variants:
            if not v.get("hex"):
                continue
            vid = v["id"]
            hex_c = v["hex"]
            d_png = tmpdir / f"{sid}_{vid}_dark.png"
            l_png = tmpdir / f"{sid}_{vid}_light.png"
            render_webgl2_frame(
                chrome_bin, webgl_frag, 1920, 1080, spec["poster_time"], 1.0, d_png, tmpdir, accent_hex=hex_c
            )
            render_webgl2_frame(
                chrome_bin, webgl_frag, 1920, 1080, spec["poster_time"], 0.0, l_png, tmpdir, accent_hex=hex_c
            )
            save_jpg(d_png, OUT_DIR / v["poster"])
            save_jpg(l_png, OUT_DIR / v["poster_light"])
            if vid == "sapphire":
                default_dark_png = d_png
                default_light_png = l_png
        assert default_dark_png is not None and default_light_png is not None
        save_jpg(default_dark_png, OUT_DIR / f"{sid}.poster.jpg")
        save_jpg(default_light_png, OUT_DIR / f"{sid}.poster_light.jpg")
        save_jpg(default_dark_png, OUT_DIR / f"{sid}.thumb.jpg", size=(640, 360), quality=92)
        meta = {
            "id": sid,
            "kind": "shader",
            "title_tr": spec["title_tr"],
            "title_en": spec["title_en"],
            "entry": f"{sid}.frag.qsb",
            "transition_video": None,
            "poster": f"{sid}.poster.jpg",
            "poster_dark": f"{sid}.poster.jpg",
            "poster_light": f"{sid}.poster_light.jpg",
            "thumb": f"{sid}.thumb.jpg",
            "supports_transition": True,
            "theme_adaptive": spec["theme_adaptive"],
            "fps_hw": spec["fps_hw"],
            "fps_sw": spec["fps_sw"],
            "speed": spec["speed"],
            "accent_reactive": spec["accent_reactive"],
            "color_variants": variants,
            "sort_order": spec["sort_order"],
        }
    else:
        dark_png = tmpdir / f"{sid}_dark.png"
        light_png = tmpdir / f"{sid}_light.png"
        render_webgl2_frame(chrome_bin, webgl_frag, 1920, 1080, spec["poster_time"], 1.0, dark_png, tmpdir)
        render_webgl2_frame(chrome_bin, webgl_frag, 1920, 1080, spec["poster_light_time"], 0.0, light_png, tmpdir)
        save_jpg(dark_png, OUT_DIR / f"{sid}.poster.jpg")
        save_jpg(light_png, OUT_DIR / f"{sid}.poster_light.jpg")
        save_jpg(dark_png, OUT_DIR / f"{sid}.thumb.jpg", size=(640, 360), quality=92)
        meta = {
            "id": sid,
            "kind": "shader",
            "title_tr": spec["title_tr"],
            "title_en": spec["title_en"],
            "entry": f"{sid}.frag.qsb",
            "transition_video": None,
            "poster": f"{sid}.poster.jpg",
            "poster_dark": f"{sid}.poster.jpg",
            "poster_light": f"{sid}.poster_light.jpg",
            "thumb": f"{sid}.thumb.jpg",
            "supports_transition": True,
            "theme_adaptive": spec["theme_adaptive"],
            "fps_hw": spec["fps_hw"],
            "fps_sw": spec["fps_sw"],
            "speed": spec["speed"],
            "accent_reactive": spec["accent_reactive"],
            "sort_order": spec["sort_order"],
        }

    meta_path = OUT_DIR / f"{sid}.meta.json"
    meta_path.write_text(json.dumps(meta, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"[OK] Wrote posters, thumbnail, and manifest for {sid}")

    if contact_dir is not None:
        build_contact_sheet(
            chrome_bin,
            webgl_frag,
            spec["contact_samples"],
            contact_dir / f"{sid}_contact_sheet.png",
            tmpdir,
        )


def main() -> int:
    parser = argparse.ArgumentParser(description="Compile & render BlazeOS Qt6 GPU Shader wallpapers")
    parser.add_argument("--only", choices=[s["id"] for s in SHADER_CATALOG], help="Build only one shader")
    parser.add_argument("--contact-dir", type=Path, help="Optional directory for verification contact sheets")
    args = parser.parse_args()

    qsb_bin = find_qsb()
    chrome_bin = find_chrome()
    targets = [s for s in SHADER_CATALOG if not args.only or s["id"] == args.only]

    with tempfile.TemporaryDirectory(prefix="blaze-shader-build-") as td:
        tmpdir = Path(td)
        for spec in targets:
            build_one(qsb_bin, chrome_bin, spec, args.contact_dir, tmpdir)
    return 0


if __name__ == "__main__":
    sys.exit(main())
