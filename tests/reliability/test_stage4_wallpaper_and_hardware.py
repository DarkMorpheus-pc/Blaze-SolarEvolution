#!/usr/bin/env python3
"""Unit and regression tests for Sprint 2 Stage 4: GPU live wallpaper and hardware health."""

from __future__ import annotations

import getpass
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

REPO_ROOT = Path(__file__).resolve().parents[2]
OVERLAY = REPO_ROOT / "blazeos_custom_apps"
SHELL_QML = OVERLAY / "usr/share/solarui/solarwallpaper-bg/shell.qml"
SOLAR_SHELL_BIN = OVERLAY / "usr/bin/solar-shell"
SOLAR_SETTINGS_BIN = OVERLAY / "usr/bin/solar-settings"
BLAZE_DOCTOR_BIN = OVERLAY / "usr/bin/blaze-doctor"


class TestStage4WallpaperAndHardware(unittest.TestCase):
    def test_solarwallpaper_bg_qml_is_event_driven_and_safe(self) -> None:
        text = SHELL_QML.read_text(encoding="utf-8")
        # Must keep empty input mask on both WlrLayer PanelWindows (AGENTS.md Rule 4).
        self.assertGreaterEqual(text.count("mask: Region {}"), 2)
        # No 40ms polling timer or top-level hard QtMultimedia import.
        self.assertNotIn("interval: 40", text)
        self.assertNotRegex(text, r"(?m)^\s*import QtMultimedia\b")
        # Mipmap disabled to avoid extra VRAM/CPU scaling overhead.
        self.assertIn("mipmap: false", text)
        self.assertNotIn("mipmap: true", text)
        # Qt6 MediaPlayer must bind videoOutput explicitly.
        self.assertIn("videoOutput: vo", text)
        # Watches declarative state + frame pointer via FileView.
        self.assertIn("swp_state.json", text)
        self.assertIn("swp_frame.txt", text)
        self.assertIn("watchChanges: true", text)

    def test_solarwallpaper_transition_qml_safety_guards(self) -> None:
        trans_qml = OVERLAY / "usr/share/solarui/solarwallpaper-transition/shell.qml"
        self.assertTrue(trans_qml.is_file(), "solarwallpaper-transition/shell.qml missing")
        text = trans_qml.read_text(encoding="utf-8")
        self.assertIn("owner_pid", text)
        self.assertIn("hardCeilingTimer", text)
        self.assertIn("GraphicsInfo.Software", text)
        self.assertIn("mask: Region", text)
        self.assertNotRegex(text, r"(?m)^\s*import QtMultimedia\b")

    def test_staged_release_binaries_are_clean_and_identical(self) -> None:
        self.assertTrue(SOLAR_SHELL_BIN.is_file())
        self.assertTrue(SOLAR_SETTINGS_BIN.is_file())
        self.assertTrue(BLAZE_DOCTOR_BIN.is_file())
        self.assertEqual(
            SOLAR_SHELL_BIN.read_bytes(),
            SOLAR_SETTINGS_BIN.read_bytes(),
            "solar-settings must mirror solar-shell exactly",
        )

        # Ensure ELF binaries do not contain local developer workspace paths.
        strings_proc = subprocess.run(
            ["strings", str(SOLAR_SHELL_BIN), str(BLAZE_DOCTOR_BIN)],
            capture_output=True,
            text=True,
            check=True,
        )
        self.assertNotIn(f"/home/{getpass.getuser()}", strings_proc.stdout)
        self.assertNotIn("/repo/solarui", strings_proc.stdout)

    def test_blaze_doctor_hardware_category_and_explanations(self) -> None:
        list_proc = subprocess.run(
            [str(BLAZE_DOCTOR_BIN), "explain", "--list", "--lang", "en", "--json"],
            capture_output=True,
            text=True,
            check=True,
        )
        rules = json.loads(list_proc.stdout)
        rule_ids = {r["check_id"] for r in rules}
        self.assertTrue({"HW-001", "HW-002", "HW-003", "HW-004"}.issubset(rule_ids))

        for check_id in ("HW-001", "HW-002", "HW-003", "HW-004"):
            for lang in ("tr", "en"):
                res = subprocess.run(
                    [str(BLAZE_DOCTOR_BIN), "explain", check_id, "--lang", lang, "--json"],
                    capture_output=True,
                    text=True,
                    check=True,
                )
                payload = json.loads(res.stdout)
                self.assertEqual(payload["check_id"], check_id)
                self.assertEqual(payload["category"], "hardware")
                self.assertEqual(payload["lang"], lang)
                self.assertFalse(payload["safe_autofix"])

        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            target_root = base / "target"
            proc_root = base / "proc"
            sys_root = base / "sys"
            (target_root / "etc").mkdir(parents=True)
            (target_root / "etc/machine-id").write_text(
                "0123456789abcdef0123456789abcdef\n", encoding="utf-8"
            )
            (proc_root / "pressure").mkdir(parents=True)
            (proc_root / "meminfo").write_text(
                "MemTotal:       16777216 kB\nMemAvailable:   12582912 kB\nSwapTotal:       4194304 kB\nSwapFree:        4096000 kB\n",
                encoding="utf-8",
            )
            (proc_root / "pressure/cpu").write_text(
                "some avg10=0.50 avg60=0.40 avg300=0.30 total=10\n", encoding="utf-8"
            )
            (proc_root / "pressure/memory").write_text(
                "some avg10=0.10 avg60=0.05 avg300=0.01 total=2\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=0\n",
                encoding="utf-8",
            )
            (proc_root / "pressure/io").write_text(
                "some avg10=0.20 avg60=0.10 avg300=0.05 total=4\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=0\n",
                encoding="utf-8",
            )
            (sys_root / "block/zram0").mkdir(parents=True)
            (sys_root / "block/zram0/disksize").write_text("4294967296\n", encoding="utf-8")
            (sys_root / "block/zram0/mm_stat").write_text(
                "52428800 17476266 18000000 0 18000000 10 0 0 0\n", encoding="utf-8"
            )
            # Use realistic Linux sysfs symlink structure for class/hwmon/hwmon0.
            real_hwmon = sys_root / "devices/pci0000:00/hwmon/hwmon0"
            real_hwmon.mkdir(parents=True)
            (real_hwmon / "name").write_text("amdgpu\n", encoding="utf-8")
            (real_hwmon / "temp1_input").write_text("44000\n", encoding="utf-8")
            (sys_root / "class/hwmon").mkdir(parents=True)
            (sys_root / "class/hwmon/hwmon0").symlink_to(
                "../../devices/pci0000:00/hwmon/hwmon0"
            )

            hw_proc = subprocess.run(
                [
                    str(BLAZE_DOCTOR_BIN),
                    "--target-root",
                    str(target_root),
                    "--proc-root",
                    str(proc_root),
                    "--sys-root",
                    str(sys_root),
                    "--json",
                    "check",
                    "--category",
                    "hardware",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(hw_proc.returncode, 0, hw_proc.stderr)
            report = json.loads(hw_proc.stdout)
            self.assertFalse(report["ai_used"])
            self.assertEqual(report["categories_checked"], ["hardware"])
            self.assertIn("hardware", report)
            self.assertEqual(report["hardware"]["thermal"]["max_temp_c"], 44.0)
            self.assertGreater(
                report["hardware"]["memory_swap"]["zram_devices"][0]["compression_ratio"], 2.5
            )


if __name__ == "__main__":
    unittest.main()
