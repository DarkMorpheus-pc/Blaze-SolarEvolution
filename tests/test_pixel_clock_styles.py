#!/usr/bin/env python3
"""TDD tests for BlazeOS Pixel-inspired SDDM & lock screen clock styles."""
from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
FONTS_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/fonts/blazeos"
CLOCK_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/blazeos/clock-styles"
CLOCK_QML = CLOCK_DIR / "BlazeClockFace.qml"
CLOCK_QMLDIR = CLOCK_DIR / "qmldir"

VALID_FONT_MAGICS = (b"\x00\x01\x00\x00", b"OTTO", b"true", b"ttcf")
EXPECTED_STYLES = ("classic", "dynamic", "small", "overlap", "inflate", "puff", "liquid", "frosted")
EXPECTED_SHADERS = ("liquid_glass", "frosted_glass", "balloon_outline", "diecut_mask")


class TestBundledOflClockFonts(unittest.TestCase):
    def test_required_ofl_fonts_and_licenses_exist_with_valid_headers(self) -> None:
        required = [
            ("GoogleSansFlex.ttf", "OFL-GoogleSansFlex.txt"),
            ("CherryBombOne.ttf", "OFL-CherryBombOne.txt"),
            ("DynaPuff.ttf", "OFL-DynaPuff.txt"),
        ]
        for font_name, license_name in required:
            font_path = FONTS_DIR / font_name
            lic_path = FONTS_DIR / license_name
            self.assertTrue(font_path.is_file(), f"Missing font: {font_path}")
            self.assertTrue(lic_path.is_file(), f"Missing license: {lic_path}")
            self.assertGreater(font_path.stat().st_size, 16_000, f"Font unexpectedly small: {font_path}")
            head = font_path.read_bytes()[:4]
            self.assertIn(head, VALID_FONT_MAGICS, f"Invalid TTF/OTF header {head!r} in {font_name}")
            lic_text = lic_path.read_text(encoding="utf-8", errors="replace")
            self.assertIn("SIL OPEN FONT LICENSE", lic_text.upper(), f"License missing SIL OFL header: {license_name}")


class TestBlazeClockFaceContract(unittest.TestCase):
    def test_qmldir_and_pure_qt6_component_invariants(self) -> None:
        self.assertTrue(CLOCK_QMLDIR.is_file(), f"Missing {CLOCK_QMLDIR}")
        self.assertTrue(CLOCK_QML.is_file(), f"Missing {CLOCK_QML}")
        qmldir_txt = CLOCK_QMLDIR.read_text(encoding="utf-8")
        self.assertIn("BlazeClockFace 1.0 BlazeClockFace.qml", qmldir_txt)

        src = CLOCK_QML.read_text(encoding="utf-8")
        self.assertIn("pragma ComponentBehavior: Bound", src)
        self.assertIn("import QtQuick", src)
        self.assertIn("import QtQuick.Effects", src)
        self.assertNotIn("Qt5Compat", src, "BlazeClockFace must not depend on Qt5Compat")
        self.assertNotIn("Quickshell", src, "BlazeClockFace must be pure Qt6 so SDDM can import it")
        self.assertNotIn("/home/", src, "Hardcoded /home/ path forbidden")
        for style in EXPECTED_STYLES:
            self.assertIn(f'"{style}"', src, f"Missing style branch {style}")
        self.assertIn("property string customFontPath", src)
        self.assertIn("property bool aodMode", src)
        self.assertIn("property Item backdropSourceItem", src)
        self.assertIn("renderType: Text.CurveRendering", src, "BlazeClockFace must use GPU CurveRendering for crisp antialiased edges")
        self.assertNotIn("maskEnabled: true", src, "MultiEffect hard-threshold maskEnabled causes 1-bit pixelated edges")
        self.assertNotIn("layer.textureSize:", src, "Un-mipmapped 2x layer.textureSize degrades antialiasing")

        shaders_dir = CLOCK_DIR / "shaders"
        self.assertIn('Qt.resolvedUrl("shaders/")', src, "BlazeClockFace must resolve shaders/ relative to module dir")
        for sh in EXPECTED_SHADERS:
            frag = shaders_dir / f"{sh}.frag"
            qsb = shaders_dir / f"{sh}.frag.qsb"
            self.assertTrue(frag.is_file(), f"Missing GLSL shader source: {frag}")
            self.assertTrue(qsb.is_file(), f"Missing compiled Qt6 RHI shader: {qsb}")
            self.assertGreater(qsb.stat().st_size, 512, f"Compiled shader unexpectedly small: {qsb}")
            self.assertIn(f'"{sh}.frag.qsb"', src, f"BlazeClockFace does not reference {sh}.frag.qsb")

    def test_live_qt6_instantiation_across_all_styles_and_invalid_custom_font(self) -> None:
        qs_bin = shutil.which("quickshell")
        if not qs_bin:
            self.skipTest("quickshell not installed on test host")
        self.assertTrue(CLOCK_QML.is_file(), f"Missing {CLOCK_QML}")

        with tempfile.TemporaryDirectory(prefix="blaze-clock-qml-test-") as td:
            td_path = Path(td)
            harness = td_path / "shell.qml"
            harness.write_text(
                f'''pragma ComponentBehavior: Bound
import QtQuick
import Quickshell

ShellRoot {{
    id: root
    property var styles: ["classic", "dynamic", "small", "overlap", "inflate", "puff", "liquid", "frosted"]
    property int idx: 0
    property int passed: 0

    Loader {{
        id: faceLoader
        source: "file://{CLOCK_QML.as_posix()}"
        onLoaded: {{
            if (item) {{
                item.clockStyle = Qt.binding(() => root.styles[root.idx]);
                item.hoursText = Qt.binding(() => root.idx === 2 ? "12" : "17");
                item.minutesText = "39";
                item.amPmText = Qt.binding(() => root.idx === 2 ? "AM" : "");
                item.accentColor = "#F59E0B";
                item.aodMode = Qt.binding(() => root.idx === 5);
                item.pixelScale = 1.0;
                item.customFontPath = Qt.binding(() => root.idx === 4 ? "file:///nonexistent/missing-font.ttf" : "");
            }}
        }}
    }}

    Timer {{
        interval: 40
        running: true
        repeat: true
        onTriggered: {{
            if (faceLoader.status === Loader.Error) {{
                console.error("LOADER_ERROR");
                Qt.exit(3);
                return;
            }}
            if (faceLoader.status !== Loader.Ready || !faceLoader.item)
                return;
            const face = faceLoader.item;
            const s = root.styles[root.idx];
            if (s !== "classic" && (face.implicitWidth <= 0 || face.implicitHeight <= 0)) {{
                console.error("ZERO_GEOMETRY:" + s + ":" + face.implicitWidth + "x" + face.implicitHeight);
                Qt.exit(2);
                return;
            }}
            root.passed += 1;
            if (root.idx + 1 >= root.styles.length) {{
                console.warn("BLAZE_CLOCK_LIVE_OK:" + root.passed);
                Qt.quit();
            }} else {{
                root.idx += 1;
            }}
        }}
    }}
}}
''',
                encoding="utf-8",
            )
            env = {
                k: v
                for k, v in os.environ.items()
                if k
                not in (
                    "LD_LIBRARY_PATH",
                    "QT_PLUGIN_PATH",
                    "QT_QPA_PLATFORM_PLUGIN_PATH",
                    "QML2_IMPORT_PATH",
                    "QML_IMPORT_PATH",
                )
            }
            env["QT_QPA_PLATFORM"] = "offscreen"
            env["QS_NO_RELOAD_POPUP"] = "1"
            proc = subprocess.run(
                [qs_bin, "--no-duplicate", "--path", str(td_path)],
                env=env,
                capture_output=True,
                text=True,
                timeout=20,
            )
            combined = proc.stdout + "\n" + proc.stderr
            self.assertEqual(proc.returncode, 0, f"quickshell exited {proc.returncode}:\n{combined}")
            self.assertIn("BLAZE_CLOCK_LIVE_OK:8", combined, f"Missing live OK marker:\n{combined}")
            for bad in ("TypeError", "ReferenceError", "ZERO_GEOMETRY", "LOADER_ERROR", "is not a type", 'Unable to load font \'\''):
                self.assertNotIn(bad, combined, f"QML runtime error ({bad}):\n{combined}")


class TestShellLockScreenIntegrations(unittest.TestCase):
    def test_all_qml_lock_screens_load_blaze_clock_face_and_mirror_packaging_copies(self) -> None:
        pairs = [
            (
                REPO_ROOT / "blazeos_custom_apps/usr/share/quickshell/blaze-lock/shell.qml",
                None,
            ),
            (
                REPO_ROOT / "solarui/vendor/ii-p3drovfx/modules/common/panels/lock/LockScreen.qml",
                REPO_ROOT / "blazeos_custom_apps/usr/share/quickshell/ii-p3drovfx/modules/common/panels/lock/LockScreen.qml",
            ),
            (
                REPO_ROOT / "solarui/vendor/end4-pC/modules/ii/lock/LockSurface.qml",
                REPO_ROOT / "blazeos_custom_apps/usr/share/quickshell/end4-pC/modules/ii/lock/LockSurface.qml",
            ),
            (
                REPO_ROOT / "solarui/vendor/caelestia-shell/modules/lock/center/Clock.qml",
                REPO_ROOT / "blazeos_custom_apps/etc/skel/.config/quickshell/caelestia/modules/lock/center/Clock.qml",
            ),
        ]
        for primary, mirror in pairs:
            self.assertTrue(primary.is_file(), f"Missing {primary}")
            src = primary.read_text(encoding="utf-8")
            self.assertIn("file:///usr/share/blazeos/clock-styles/BlazeClockFace.qml", src, f"{primary} missing BlazeClockFace loader")
            self.assertIn("lock_clock.json", src, f"{primary} missing live lock_clock.json watcher")
            self.assertIn("try {", src, f"{primary} must parse lock_clock.json inside try/catch")
            self.assertIn('"classic"', src, f"{primary} missing classic fallback")
            self.assertIn('"liquid"', src, f"{primary} missing liquid clock style support")
            self.assertIn('"frosted"', src, f"{primary} missing frosted clock style support")
            self.assertIn("backdropSourceItem", src, f"{primary} must wire backdropSourceItem for live glass refraction/frost")
            self.assertNotIn("/home/", src, f"{primary} contains forbidden /home/ path")
            if mirror is not None:
                self.assertTrue(mirror.is_file(), f"Missing packaged mirror {mirror}")
                self.assertEqual(src, mirror.read_text(encoding="utf-8"), f"Mirror out of sync: {mirror}")

    def test_sddm_pixie_and_firehub_asar_invariants(self) -> None:
        pixie_main = REPO_ROOT / "blazeos_custom_apps/usr/share/sddm/themes/pixie/Main.qml"
        pixie_src = pixie_main.read_text(encoding="utf-8")
        self.assertIn("backdropSourceItem", pixie_src, "SDDM Pixie Main.qml must pass wallpaper to BlazeClockFace")
        self.assertIn('"liquid"', pixie_src)
        self.assertIn('"frosted"', pixie_src)

        asar_path = REPO_ROOT / "blazeos_custom_apps/opt/FireHub/resources/app.asar"
        if asar_path.is_file():
            import re
            raw = asar_path.read_bytes()
            self.assertIsNone(
                re.search(rb"(?:pkexec|sudo)[^\n;]{0,120}portadora", raw, re.I),
                "FireHub app.asar must never invoke rootless portadora via pkexec or sudo",
            )
            self.assertIsNone(
                re.search(rb"/home/[a-zA-Z0-9._-]+/", raw),
                "FireHub app.asar must not contain hardcoded developer home paths",
            )


if __name__ == "__main__":
    unittest.main()
