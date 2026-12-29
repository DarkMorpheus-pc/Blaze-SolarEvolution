import json
import subprocess
import tempfile
import unittest
from pathlib import Path

from PIL import Image

REPO_ROOT = Path(__file__).resolve().parents[2]
SWP_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers"
SCRIPT_PATH = REPO_ROOT / "scripts/render_blaze_prime_blender.py"


class TestBlazePrimeWallpaper(unittest.TestCase):
    def test_script_and_metadata_hygiene(self):
        self.assertTrue(SCRIPT_PATH.is_file(), "render_blaze_prime_blender.py missing")
        src = SCRIPT_PATH.read_text(encoding="utf-8")
        self.assertNotIn("/home/", src)

        meta_path = SWP_DIR / "blaze_prime.meta.json"
        self.assertTrue(meta_path.is_file(), "blaze_prime.meta.json missing")
        raw_meta = meta_path.read_text(encoding="utf-8")
        self.assertNotIn("/home/", raw_meta)
        meta = json.loads(raw_meta)
        self.assertEqual(meta["id"], "blaze_prime")
        self.assertEqual(meta["kind"], "video")
        self.assertEqual(meta["title_tr"], "Blaze Prime")
        self.assertEqual(meta["title_en"], "Blaze Prime")
        self.assertEqual(meta["entry"], "blaze_prime.webm")
        self.assertEqual(meta["transition_video"], "blaze_prime_transition.webm")
        self.assertTrue(meta["supports_transition"])
        self.assertTrue(meta["baked_ease_out"])
        self.assertEqual(meta["fps_hw"], 60)
        self.assertEqual(meta["sort_order"], 3)

    def test_packaged_media_streams_and_size_budget(self):
        files = [
            "blaze_prime.webm",
            "blaze_prime_transition.webm",
            "blaze_prime.poster.jpg",
            "blaze_prime.thumb.jpg",
            "blaze_prime.meta.json",
        ]
        total_bytes = 0
        for name in files:
            p = SWP_DIR / name
            self.assertTrue(p.is_file() and p.stat().st_size > 0, f"missing or empty: {name}")
            total_bytes += p.stat().st_size
        self.assertLessEqual(total_bytes, 14 * 1024 * 1024, f"pack too large: {total_bytes} bytes")

        with Image.open(SWP_DIR / "blaze_prime.poster.jpg") as poster:
            self.assertEqual(poster.size, (1920, 1080))
        with Image.open(SWP_DIR / "blaze_prime.thumb.jpg") as thumb:
            self.assertEqual(thumb.size, (640, 360))

        for clip, expected_frames in [("blaze_prime_transition.webm", 150), ("blaze_prime.webm", 240)]:
            out = subprocess.check_output(
                [
                    "ffprobe",
                    "-v",
                    "error",
                    "-select_streams",
                    "v:0",
                    "-count_frames",
                    "-show_entries",
                    "stream=codec_name,width,height,r_frame_rate,nb_read_frames",
                    "-of",
                    "json",
                    str(SWP_DIR / clip),
                ],
                text=True,
            )
            st = json.loads(out)["streams"][0]
            self.assertEqual(st["codec_name"], "vp9")
            self.assertEqual((st["width"], st["height"]), (1920, 1080))
            self.assertEqual(st["r_frame_rate"], "60/1")
            self.assertEqual(int(st["nb_read_frames"]), expected_frames)

    def test_boundary_continuity_and_loop_seam(self):
        with tempfile.TemporaryDirectory(prefix="bp-test-") as td:
            td_p = Path(td)
            trans_last = td_p / "trans_last.png"
            loop_f0 = td_p / "loop_f0.png"
            loop_f1 = td_p / "loop_f1.png"
            loop_last = td_p / "loop_last.png"
            subprocess.run(
                [
                    "ffmpeg",
                    "-y",
                    "-v",
                    "error",
                    "-i",
                    str(SWP_DIR / "blaze_prime_transition.webm"),
                    "-vf",
                    "select='eq(n,149)'",
                    "-fps_mode",
                    "passthrough",
                    "-frames:v",
                    "1",
                    str(trans_last),
                ],
                check=True,
            )
            subprocess.run(
                [
                    "ffmpeg",
                    "-y",
                    "-v",
                    "error",
                    "-i",
                    str(SWP_DIR / "blaze_prime.webm"),
                    "-fps_mode",
                    "passthrough",
                    "-frames:v",
                    "2",
                    str(td_p / "loop_head_%02d.png"),
                ],
                check=True,
            )
            (td_p / "loop_head_01.png").rename(loop_f0)
            (td_p / "loop_head_02.png").rename(loop_f1)
            subprocess.run(
                [
                    "ffmpeg",
                    "-y",
                    "-v",
                    "error",
                    "-i",
                    str(SWP_DIR / "blaze_prime.webm"),
                    "-vf",
                    "select='eq(n,239)'",
                    "-fps_mode",
                    "passthrough",
                    "-frames:v",
                    "1",
                    str(loop_last),
                ],
                check=True,
            )

            def mae(a_path: Path, b_path: Path) -> float:
                a = Image.open(a_path).convert("RGB").tobytes()
                b = Image.open(b_path).convert("RGB").tobytes()
                return sum(abs(x - y) for x, y in zip(a, b)) / len(a)

            handoff_mae = mae(trans_last, loop_f0)
            step_01_mae = mae(loop_f1, loop_f0)
            wrap_mae = mae(loop_last, loop_f0)
            self.assertLessEqual(handoff_mae, 2.2, f"transition->loop handoff MAE too high: {handoff_mae}")
            self.assertLessEqual(
                abs(wrap_mae - step_01_mae),
                1.2,
                f"loop wrap step ({wrap_mae}) diverges from normal 1-frame motion ({step_01_mae})",
            )


if __name__ == "__main__":
    unittest.main()
