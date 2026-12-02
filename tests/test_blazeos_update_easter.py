import os
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
HELPER = REPO_ROOT / "blazeos_custom_apps/usr/libexec/blazeos-update"
DEFAULT_CONF = REPO_ROOT / "blazeos_custom_apps/etc/blazeos/easter-eggs.conf"


def _run_helper(args, conf_path, test_mode=True):
    env = os.environ.copy()
    if test_mode:
        env["BLAZEOS_UPDATE_TEST_MODE"] = "1"
        env["BLAZEOS_EASTER_CONF"] = str(conf_path)
    else:
        env.pop("BLAZEOS_UPDATE_TEST_MODE", None)
        env.pop("BLAZEOS_EASTER_CONF", None)
    return subprocess.run(
        ["bash", str(HELPER), *args],
        env=env,
        capture_output=True,
        text=True,
    )


class TestBlazeosUpdateEaster(unittest.TestCase):
    def test_default_config_shipped_with_auto_and_20_percent(self):
        self.assertTrue(DEFAULT_CONF.is_file(), f"Missing default config: {DEFAULT_CONF}")
        text = DEFAULT_CONF.read_text(encoding="utf-8")
        self.assertIn("[easter-eggs]", text)
        self.assertIn("nyan_update=auto", text)
        self.assertIn("chance_percent=20", text)

    def test_status_defaults_to_auto_when_missing_or_corrupt(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            missing = tmp_path / "missing.conf"
            r = _run_helper(["easter-egg-status"], missing)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertEqual(r.stdout.strip(), "auto")

            corrupt = tmp_path / "corrupt.conf"
            corrupt.write_text("nyan_update=bogus_value\nchance_percent=abc\n", encoding="utf-8")
            r2 = _run_helper(["easter-egg-status"], corrupt)
            self.assertEqual(r2.returncode, 0, r2.stderr)
            self.assertEqual(r2.stdout.strip(), "auto")

    def test_set_and_get_valid_modes_preserving_chance_percent(self):
        with tempfile.TemporaryDirectory() as tmp:
            conf = Path(tmp) / "easter-eggs.conf"
            conf.write_text("[easter-eggs]\nnyan_update=auto\nchance_percent=25\n", encoding="utf-8")
            for mode in ("always", "off", "auto"):
                r = _run_helper(["easter-egg-set", mode], conf)
                self.assertEqual(r.returncode, 0, r.stderr)
                status = _run_helper(["easter-egg-status"], conf)
                self.assertEqual(status.returncode, 0, status.stderr)
                self.assertEqual(status.stdout.strip(), mode)
                content = conf.read_text(encoding="utf-8")
                self.assertIn("chance_percent=25", content)
                self.assertEqual(stat.S_IMODE(conf.stat().st_mode), 0o644)

    def test_set_rejects_invalid_and_injection_values(self):
        with tempfile.TemporaryDirectory() as tmp:
            conf = Path(tmp) / "easter-eggs.conf"
            for bad in ("", "on", "always;rm -rf /", "../etc/passwd", "AUTO"):
                r = _run_helper(["easter-egg-set", bad], conf)
                self.assertEqual(r.returncode, 64, f"Expected exit 64 for {bad!r}, got {r.returncode}")
                self.assertFalse(conf.exists(), f"Config should not exist for {bad!r}")

    def test_set_sanitizes_out_of_range_chance_percent(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            for bad_chance in ("999", "0", "-5", "abc", "101", "999999999999999999999999999"):
                conf = tmp_path / f"easter-{bad_chance}.conf"
                conf.write_text(
                    f"[easter-eggs]\nnyan_update=auto\nchance_percent={bad_chance}\n",
                    encoding="utf-8",
                )
                r = _run_helper(["easter-egg-set", "always"], conf)
                self.assertEqual(r.returncode, 0, r.stderr)
                self.assertIn("chance_percent=20", conf.read_text(encoding="utf-8"))

            for ok_chance in ("1", "100"):
                conf = tmp_path / f"easter-ok-{ok_chance}.conf"
                conf.write_text(
                    f"[easter-eggs]\nnyan_update=auto\nchance_percent={ok_chance}\n",
                    encoding="utf-8",
                )
                r = _run_helper(["easter-egg-set", "off"], conf)
                self.assertEqual(r.returncode, 0, r.stderr)
                self.assertIn(f"chance_percent={ok_chance}", conf.read_text(encoding="utf-8"))

    def test_set_requires_root_without_test_mode(self):
        if os.geteuid() == 0:
            self.skipTest("Test requires non-root UID")
        with tempfile.TemporaryDirectory() as tmp:
            conf = Path(tmp) / "easter-eggs.conf"
            r = _run_helper(["easter-egg-set", "off"], conf, test_mode=False)
            self.assertEqual(r.returncode, 77, f"Expected exit 77 without root, got {r.returncode}: {r.stderr}")
            self.assertFalse(conf.exists())

    def test_status_works_without_test_mode_and_without_root(self):
        r = _run_helper(["easter-egg-status"], None, test_mode=False)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn(r.stdout.strip(), ("auto", "always", "off"))

    def test_set_rejects_missing_or_extra_arguments(self):
        with tempfile.TemporaryDirectory() as tmp:
            conf = Path(tmp) / "easter-eggs.conf"
            r_missing = _run_helper(["easter-egg-set"], conf)
            self.assertEqual(r_missing.returncode, 64)
            r_extra = _run_helper(["easter-egg-set", "always", "extra"], conf)
            self.assertEqual(r_extra.returncode, 64)
            self.assertFalse(conf.exists())

    def test_unknown_subcommand_exits_64_with_usage(self):
        r = _run_helper(["unknown-subcommand"], None, test_mode=False)
        self.assertEqual(r.returncode, 64)
        self.assertIn("easter-egg-status", r.stderr)
        self.assertIn("easter-egg-set", r.stderr)

    def test_helper_has_no_developer_paths(self):
        helper_text = HELPER.read_text(encoding="utf-8")
        self.assertNotIn("/home/", helper_text)


if __name__ == "__main__":
    unittest.main()
