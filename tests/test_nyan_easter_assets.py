import subprocess
import unittest
from pathlib import Path
from PIL import Image

REPO_ROOT = Path(__file__).resolve().parent.parent
NYAN_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/plymouth/themes/blazeos/nyan"
AUDIO_PATH = REPO_ROOT / "blazeos_custom_apps/usr/share/sounds/blazeos/nyan-cat.ogg"
GEN_SCRIPT = REPO_ROOT / "scripts/generate_nyan_easter_assets.py"


class TestNyanEasterAssets(unittest.TestCase):
    def test_generator_script_exists_and_has_no_developer_paths(self):
        self.assertTrue(GEN_SCRIPT.is_file(), f"Missing generator script: {GEN_SCRIPT}")
        text = GEN_SCRIPT.read_text(encoding="utf-8")
        self.assertNotIn("/home/", text)

    def test_sprite_dimensions_and_size_budget(self):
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
            self.assertTrue(p.is_file(), f"Missing sprite: {name}")
            total_bytes += p.stat().st_size
            with Image.open(p) as im:
                self.assertEqual(im.size, dims, f"{name}: got {im.size}, expected {dims}")
                self.assertIn(im.mode, ("RGBA", "P"))
        for banner in ("banner-lo.png", "banner-hi.png"):
            p = NYAN_DIR / banner
            self.assertTrue(p.is_file(), f"Missing banner: {banner}")
            total_bytes += p.stat().st_size
            with Image.open(p) as im:
                self.assertGreaterEqual(im.width, 500)
                self.assertGreaterEqual(im.height, 24)
        self.assertLess(
            total_bytes,
            60 * 1024,
            f"Plymouth nyan delta too large: {total_bytes} bytes",
        )

    def test_cat_sprite_preserves_transparent_bg_and_both_eye_glints(self):
        with Image.open(NYAN_DIR / "cat-hi-0.png").convert("RGBA") as im:
            self.assertEqual(im.getpixel((0, 0))[3], 0)
            # Eye glints are pure white pixels in cat head area (grid cols 22..32, rows 10..14 at 7x scale)
            white_cols = sorted(
                {
                    x // 7
                    for y in range(10 * 7, 15 * 7)
                    for x in range(20 * 7, 34 * 7)
                    if im.getpixel((x, y)) == (255, 255, 255, 255)
                }
            )
            self.assertGreaterEqual(len(white_cols), 2)
            self.assertGreaterEqual(white_cols[-1] - white_cols[0], 5)

    def test_chiptune_ogg_valid_and_bounded(self):
        self.assertTrue(AUDIO_PATH.is_file(), f"Missing audio: {AUDIO_PATH}")
        size = AUDIO_PATH.stat().st_size
        self.assertTrue(
            20 * 1024 <= size <= 400 * 1024,
            f"Audio size out of bounds: {size} bytes",
        )
        out = subprocess.check_output(
            [
                "ffprobe",
                "-v",
                "error",
                "-show_entries",
                "format=duration:stream=codec_name",
                "-of",
                "default=noprint_wrappers=1",
                str(AUDIO_PATH),
            ],
            text=True,
        )
        self.assertIn("codec_name=vorbis", out)
        dur = float(
            [line.split("=")[1] for line in out.splitlines() if line.startswith("duration=")][0]
        )
        self.assertGreaterEqual(dur, 10.0)


if __name__ == "__main__":
    unittest.main()
