#!/usr/bin/env python3
"""Unit & integration tests for OOBE keybinding presets, shell previews, and Anaconda WebUI UX."""
from __future__ import annotations

import gzip
import importlib.machinery
import importlib.util
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
OVERLAY = ROOT / "blazeos_custom_apps"
OOBE_DIR = OVERLAY / "usr/share/blaze-setup"
ANA_DIR = OVERLAY / "usr/share/cockpit/anaconda-webui"
NIRI_BIN = OVERLAY / "usr/bin/niri"
STOCK_NIRI_KDL = OVERLAY / "etc/solarui/niri.kdl"


def _load_blaze_setup():
    loader = importlib.machinery.SourceFileLoader("blaze_setup_ux_mod", str(OVERLAY / "usr/bin/blaze-setup"))
    spec = importlib.util.spec_from_loader(loader.name, loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


class TestOobeKeybindPresetsAndPreviews(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.mod = _load_blaze_setup()
        cls.stock_kdl = STOCK_NIRI_KDL.read_text(encoding="utf-8")

    def test_all_keybind_presets_pass_real_niri_validate(self):
        self.assertTrue(NIRI_BIN.is_file(), "niri binary missing in overlay")
        expected_tap = {
            "blazeos": False,
            "windows": True,
            "hyprland": False,
            "macos": False,
            "gnome_kde": True,
        }
        self.assertEqual(set(self.mod.KEYBIND_PRESETS), set(expected_tap.keys()))

        for preset, want_tap in expected_tap.items():
            # Apply to stock KDL, switched KDL, AND We10X-provisioned KDL (ensuring blazeos replaces We10X binds too!)
            seeded = 'super-tap-spawn "solar-shell" "route" "launcher"\n' + self.stock_kdl
            we10x_kdl = (
                "// SOLARUI-WE10X-PROFILE-ACTIVE\n"
                'super-tap-spawn "solar-shell" "route" "launcher"\n'
                'binds {\n'
                '    Mod+S { spawn "solar-shell" "we10x-ipc" "searchBox" "toggle"; }\n'
                '    Mod+D { spawn "solar-shell" "show-desktop"; }\n'
                '}\n'
            )
            for label, base in (("stock", self.stock_kdl), ("switched", seeded), ("we10x", we10x_kdl)):
                out = self.mod.apply_keybind_preset_to_niri_kdl(base, preset)
                self.assertIn(f"// BLAZE-OOBE-KEYBIND-PRESET: {preset}", out)
                if label == "we10x":
                    self.assertNotIn("we10x-ipc", out, f"preset={preset} left stale We10X binds behind")
                tap_lines = [ln for ln in out.splitlines() if ln.strip().startswith("super-tap-spawn")]
                self.assertEqual(
                    len(tap_lines),
                    1 if want_tap else 0,
                    f"preset={preset} ({label}) super-tap-spawn directive count mismatch: {tap_lines}",
                )
                if want_tap:
                    self.assertEqual(tap_lines[0].strip(), 'super-tap-spawn "solar-shell" "route" "launcher"')
                self.assertIn("Mod+R", out, f"preset={preset} must bind Mod+R so supervisor never injects duplicate")
                if preset == "hyprland":
                    for ws in range(1, 10):
                        self.assertIn(f"Mod+Shift+{ws}", out)
                if preset in ("windows", "gnome_kde"):
                    self.assertNotIn("show-desktop", out, f"preset={preset} must not bind We10X-only show-desktop")
                if preset in ("macos", "gnome_kde"):
                    self.assertNotIn("solar-shell minimize", out, f"preset={preset} must not bind We10X-only minimize")
                with tempfile.NamedTemporaryFile("w", suffix=f"_{preset}.kdl", delete=False, encoding="utf-8") as tf:
                    tf.write(out)
                    tf_path = Path(tf.name)
                try:
                    res = subprocess.run([str(NIRI_BIN), "validate", "-c", str(tf_path)], capture_output=True, text=True)
                    self.assertEqual(
                        res.returncode,
                        0,
                        f"niri validate failed for preset={preset} ({label}):\n{res.stdout}\n{res.stderr}",
                    )
                finally:
                    tf_path.unlink(missing_ok=True)

    def test_oobe_shell_preview_assets_and_ui_wiring(self):
        html = (OOBE_DIR / "index.html").read_text(encoding="utf-8")
        js = (OOBE_DIR / "app.js").read_text(encoding="utf-8")
        css = (OOBE_DIR / "style.css").read_text(encoding="utf-8")

        for engine in ("noctalia", "caelestia", "end4-pc", "ii-p3drovfx", "we10x"):
            img = OOBE_DIR / "assets/previews" / f"{engine}.jpg"
            self.assertTrue(img.is_file(), f"Missing OOBE shell preview: {img}")
            raw = img.read_bytes()
            self.assertGreater(len(raw), 5_000, f"Preview too small: {img}")
            self.assertEqual(raw[:2], b"\xff\xd8", f"Not a valid JPEG: {img}")
            self.assertIn(f'data-engine="{engine}"', html)
            self.assertIn(f"assets/previews/{engine}.jpg", js)

        for preset in self.mod.KEYBIND_PRESETS:
            self.assertIn(f'data-preset="{preset}"', html)
            self.assertIn(f"{preset}:", js)

        self.assertIn('id="shell-preview-img"', html)
        self.assertIn('id="keybind-preview-list"', html)
        self.assertIn("keybind_preset: setupData.keybindPreset", js)
        self.assertIn(".shell-stage-layout", css)
        self.assertIn(".keybind-stage-layout", css)

        # Syntax checks
        js_chk = subprocess.run(["node", "--check", str(OOBE_DIR / "app.js")], capture_output=True, text=True)
        self.assertEqual(js_chk.returncode, 0, js_chk.stderr)
        py_chk = subprocess.run(["python3", "-m", "py_compile", str(OVERLAY / "usr/bin/blaze-setup")], capture_output=True, text=True)
        self.assertEqual(py_chk.returncode, 0, py_chk.stderr)

    def test_zero_hardcoded_home_paths_and_zero_emojis_in_oobe_and_anaconda(self):
        emoji_re = re.compile(r"[\U0001F300-\U0001FAFF\u2600-\u27BF]")
        home_re = re.compile(r"/home/[a-zA-Z0-9._-]+/")
        targets = [
            OVERLAY / "usr/bin/blaze-setup",
            OOBE_DIR / "index.html",
            OOBE_DIR / "app.js",
            OOBE_DIR / "style.css",
            ROOT / "SOURCES.md",
        ]
        for path in targets:
            txt = path.read_text(encoding="utf-8")
            self.assertIsNone(emoji_re.search(txt), f"Unexpected emoji in {path}")
            self.assertIsNone(home_re.search(txt), f"Hardcoded /home/<user>/ path in {path}")

        ana_txt = (ANA_DIR / "index.js").read_text(encoding="utf-8")
        self.assertIsNone(home_re.search(ana_txt), "Hardcoded /home/<user>/ path in anaconda-webui/index.js")
        bz_slice = ana_txt[ana_txt.index("BZI18N={"):ana_txt.index("};var ah=class{")]
        self.assertIsNone(emoji_re.search(bz_slice), "Unexpected emoji in BlazeOS Anaconda WebUI slice")


class TestAnacondaWebuiPreviewsAndInfoTooltips(unittest.TestCase):
    def test_anaconda_de_previews_and_gzip_parity(self):
        js_path = ANA_DIR / "index.js"
        gz_path = ANA_DIR / "index.js.gz"
        js_bytes = js_path.read_bytes()
        gz_bytes = gzip.decompress(gz_path.read_bytes())
        self.assertEqual(js_bytes, gz_bytes, "index.js.gz out of sync with index.js")

        chk = subprocess.run(["node", "--check", str(js_path)], capture_output=True, text=True)
        self.assertEqual(chk.returncode, 0, chk.stderr)

        js_txt = js_bytes.decode("utf-8")
        for de in ("solarui", "gnome", "niri", "kde", "cosmic", "cinnamon", "xfce", "sway"):
            img = ANA_DIR / "previews" / f"{de}.jpg"
            self.assertTrue(img.is_file(), f"Missing Anaconda DE preview: {img}")
            raw = img.read_bytes()
            self.assertGreater(len(raw), 5_000, f"DE preview too small: {img}")
            self.assertEqual(raw[:2], b"\xff\xd8", f"Not a valid JPEG: {img}")
            self.assertIn(f"info_{de}:", js_txt)
            self.assertIn(f"meta_{de}:", js_txt)

        for marker in (
            "var BZInfo=",
            'src:"previews/"+activeDe+".jpg"',
            "info_grub2:",
            "info_limine:",
            "info_vault_full:",
            "info_light:",
            "info_gaming:",
            "info_developer:",
            "Yalnızca masaüstü ortamı",
            "Tüm masaüstü uygulamaları",
            "SolarUI kaldırılsın mı?",
        ):
            self.assertIn(marker, js_txt)


if __name__ == "__main__":
    unittest.main()
