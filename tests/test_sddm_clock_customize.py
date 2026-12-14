#!/usr/bin/env python3
"""TDD tests for blazeos-sddm-customize clock style/font options and Pixie Main.qml."""
from __future__ import annotations

import importlib.machinery
import importlib.util
import os
import sys
import tempfile
import types
import unittest
from pathlib import Path
from unittest import mock

sys.dont_write_bytecode = True

REPO_ROOT = Path(__file__).resolve().parent.parent
HELPER_PATH = REPO_ROOT / "blazeos_custom_apps/usr/libexec/blazeos-sddm-customize"
PIXIE_MAIN_QML = REPO_ROOT / "blazeos_custom_apps/usr/share/sddm/themes/pixie/Main.qml"
PIXIE_THEME_CONF = REPO_ROOT / "blazeos_custom_apps/usr/share/sddm/themes/pixie/theme.conf"


def load_helper_module():
    loader = importlib.machinery.SourceFileLoader("blazeos_sddm_customize", str(HELPER_PATH))
    spec = importlib.util.spec_from_loader(loader.name, loader)
    assert spec is not None
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


class TestSddmClockCustomize(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory(prefix="sddm-clock-test-")
        self.root = Path(self.tmp.name)
        self.pixie_dir = self.root / "pixie"
        self.pixie_dir.mkdir(parents=True)
        self.state_dir = self.root / "sddm-state"
        self.user_home = self.root / "user-home"
        self.user_home.mkdir(parents=True)
        self.sys_fonts = self.root / "sys-fonts"
        self.sys_fonts.mkdir(parents=True)
        self.faces_dir = self.root / "sddm-faces"
        self.faces_dir.mkdir(parents=True)
        self.icons_root = self.root / "icons"
        (self.icons_root / "Moga-Cursor" / "cursors").mkdir(parents=True)

        self.theme_default = self.pixie_dir / "theme.conf"
        self.theme_user = self.pixie_dir / "theme.conf.user"
        self.theme_default.write_text(
            "[General]\nbackground=/usr/share/backgrounds/blazeos/Wallpaperdefault.jpg\n"
            "accentColor=#38BDF8\nautoColor=true\nuse24HourClock=true\n"
            "backgroundColor=#101012\ntextColor=#F4F4F5\nfontFamily=\n"
            "clockStyle=classic\ncustomClockFont=\n",
            encoding="utf-8",
        )

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def _run_helper(
        self,
        mod,
        argv: list[str],
        env_extra: dict[str, str] | None = None,
        pkexec_uid: int | None = None,
    ) -> None:
        patches = [
            mock.patch.object(mod, "PIXIE_DIR", self.pixie_dir),
            mock.patch.object(mod, "THEME_CONF_DEFAULT", self.theme_default),
            mock.patch.object(mod, "THEME_CONF_USER", self.theme_user),
            mock.patch.object(mod, "SDDM_STATE_DIR", self.state_dir),
            mock.patch.object(mod, "SDDM_FACES_DIR", self.faces_dir),
            mock.patch.object(mod, "ACCOUNTS_ICONS_DIR", self.root / "nonexistent-accounts-icons"),
            mock.patch.object(mod, "ACCOUNTS_USERS_DIR", self.root / "nonexistent-accounts-users"),
            mock.patch.object(mod, "ICONS_ROOT", self.icons_root),
            mock.patch.object(mod, "SYSTEM_FONT_ROOTS", (self.sys_fonts,)),
            mock.patch.object(mod, "require_root", lambda: None),
            mock.patch.object(mod, "restorecon_quiet", lambda *_a, **_k: None),
            mock.patch("os.chown", lambda *_a, **_k: None),
            mock.patch("sys.argv", ["blazeos-sddm-customize", *argv]),
        ]
        caller_uid = os.getuid() if pkexec_uid is None else pkexec_uid
        env = dict(os.environ)
        env["PKEXEC_UID"] = str(caller_uid)
        if env_extra:
            env.update(env_extra)
        with mock.patch.dict(os.environ, env, clear=True):
            with mock.patch("pwd.getpwuid", return_value=types.SimpleNamespace(pw_dir=str(self.user_home), pw_uid=caller_uid)):
                for p in patches:
                    p.start()
                try:
                    mod.main()
                finally:
                    for p in reversed(patches):
                        p.stop()

    def test_set_options_writes_clock_style_and_preserves_background(self) -> None:
        mod = load_helper_module()
        self.theme_user.write_text(
            "[General]\nbackground=/var/lib/blaze/sddm/background.png\n",
            encoding="utf-8",
        )
        self._run_helper(mod, ["--set-options", "--clock-style", "inflate", "--clock-24h", "false"])
        kv = mod.parse_kv_file(self.theme_user)
        self.assertEqual(kv.get("clockStyle"), "inflate")
        self.assertEqual(kv.get("use24HourClock"), "false")
        self.assertEqual(kv.get("background"), "/var/lib/blaze/sddm/background.png")

    def test_invalid_clock_style_rejected(self) -> None:
        mod = load_helper_module()
        with self.assertRaises(SystemExit) as ctx:
            self._run_helper(mod, ["--set-options", "--clock-style", "bogus"])
        self.assertNotEqual(ctx.exception.code, 0)

    def test_combined_set_options_installs_valid_ttf_and_otf_and_resets(self) -> None:
        mod = load_helper_module()
        ttf_src = self.user_home / "MyClock.ttf"
        ttf_src.write_bytes(b"\x00\x01\x00\x00" + b"\x00" * 2048)

        self._run_helper(
            mod,
            ["--set-options", "--clock-style", "puff", "--set-clock-font", str(ttf_src)],
        )
        kv = mod.parse_kv_file(self.theme_user)
        self.assertEqual(kv.get("clockStyle"), "puff")
        copied = self.state_dir / "custom-clock-font.ttf"
        self.assertTrue(copied.is_file())
        self.assertEqual(kv.get("customClockFont"), str(copied))
        self.assertEqual(copied.stat().st_mode & 0o777, 0o644)

        # Replacing with OTF removes old .ttf cleanly
        otf_src = self.user_home / "MyClock.otf"
        otf_src.write_bytes(b"OTTO" + b"\x00" * 2048)
        self._run_helper(mod, ["--set-options", "--set-clock-font", str(otf_src)])
        self.assertFalse(copied.exists())
        copied_otf = self.state_dir / "custom-clock-font.otf"
        self.assertTrue(copied_otf.is_file())

        # Reset clears file and config key
        self._run_helper(mod, ["--set-options", "--reset-clock-font"])
        self.assertFalse(copied_otf.exists())
        kv2 = mod.parse_kv_file(self.theme_user)
        self.assertEqual(kv2.get("customClockFont"), "")

    def test_set_clock_font_rejects_symlink_bad_magic_and_oversize(self) -> None:
        mod = load_helper_module()

        # 1. Symlink escape rejected (O_NOFOLLOW)
        real_ttf = self.user_home / "real.ttf"
        real_ttf.write_bytes(b"\x00\x01\x00\x00" + b"\x00" * 1024)
        link_ttf = self.user_home / "link.ttf"
        link_ttf.symlink_to(real_ttf)
        with self.assertRaises(SystemExit):
            self._run_helper(mod, ["--set-options", "--set-clock-font", str(link_ttf)])

        # 2. Bad magic bytes (PNG disguised as .ttf) rejected
        fake_ttf = self.user_home / "fake.ttf"
        fake_ttf.write_bytes(b"\x89PNG\r\n\x1a\n" + b"\x00" * 1024)
        with self.assertRaises(SystemExit):
            self._run_helper(mod, ["--set-options", "--set-clock-font", str(fake_ttf)])

        # 3. Path outside user home / system fonts rejected
        outside = self.root / "outside.ttf"
        outside.write_bytes(b"\x00\x01\x00\x00" + b"\x00" * 1024)
        with self.assertRaises(SystemExit):
            self._run_helper(mod, ["--set-options", "--set-clock-font", str(outside)])

        # 4. Oversize (> 16 MiB) rejected
        big_ttf = self.user_home / "big.ttf"
        with big_ttf.open("wb") as fh:
            fh.write(b"\x00\x01\x00\x00")
            fh.truncate(16 * 1024 * 1024 + 1024)
        with self.assertRaises(SystemExit):
            self._run_helper(mod, ["--set-options", "--set-clock-font", str(big_ttf)])

        # 5. Parent-directory symlink traversal rejected
        real_sub = self.user_home / "real_fonts_dir"
        real_sub.mkdir()
        (real_sub / "ok.ttf").write_bytes(b"\x00\x01\x00\x00" + b"\x00" * 512)
        sym_sub = self.user_home / "sym_fonts_dir"
        sym_sub.symlink_to(real_sub)
        with self.assertRaises(SystemExit):
            self._run_helper(mod, ["--set-options", "--set-clock-font", str(sym_sub / "ok.ttf")])

        # 6. Cross-UID ownership mismatch inside user home rejected
        other_uid = os.getuid() + 1 if os.getuid() != 0 else 1001
        with self.assertRaises(SystemExit):
            self._run_helper(mod, ["--set-options", "--set-clock-font", str(real_ttf)], pkexec_uid=other_uid)

        # 7. FIFO under user home rejected immediately without blocking (O_NONBLOCK)
        fifo_path = self.user_home / "trap.ttf"
        os.mkfifo(fifo_path)
        with self.assertRaises(SystemExit):
            self._run_helper(mod, ["--set-options", "--set-clock-font", str(fifo_path)])

        # 8. NUL byte in path exits cleanly via die() (SystemExit, not ValueError)
        with self.assertRaises(SystemExit):
            self._run_helper(mod, ["--set-options", "--set-clock-font", str(self.user_home / "bad\x00.ttf")])

    def test_set_background_enforces_nofollow_fifo_and_uid_confinement(self) -> None:
        mod = load_helper_module()
        # 1. Valid PNG inside user home succeeds
        png = self.user_home / "bg.png"
        png.write_bytes(b"\x89PNG\r\n\x1a\n" + b"\x00" * 64)
        self._run_helper(mod, ["--set-background", str(png)])
        self.assertTrue((self.state_dir / "background.png").is_file())

        # 2. Symlink to PNG rejected (O_NOFOLLOW)
        sym = self.user_home / "sym.png"
        sym.symlink_to(png)
        with self.assertRaises(SystemExit):
            self._run_helper(mod, ["--set-background", str(sym)])

        # 3. FIFO rejected immediately without blocking (O_NONBLOCK)
        fifo = self.user_home / "trap.png"
        os.mkfifo(fifo)
        with self.assertRaises(SystemExit):
            self._run_helper(mod, ["--set-background", str(fifo)])

        # 4. Path outside user home and system image roots rejected
        outside = Path(self.tmp.name) / "outside.png"
        outside.write_bytes(b"\x89PNG\r\n\x1a\n" + b"\x00" * 64)
        with self.assertRaises(SystemExit):
            self._run_helper(mod, ["--set-background", str(outside)])

    def test_set_options_cursor_size_and_validation_use_portable_icons_root(self) -> None:
        mod = load_helper_module()
        dropin = Path(self.tmp.name) / "10-blaze-theme.conf"
        dropin.write_text("[Theme]\nCursorTheme=Moga-Cursor\nCursorSize=32\n", encoding="utf-8")
        mod.SDDM_DROPIN = dropin
        mod.SDDM_NIRI_KDL = Path(self.tmp.name) / "nonexistent-niri.kdl"
        mod.SDDM_WESTON_INI = Path(self.tmp.name) / "nonexistent-weston.ini"
        mod.SDDM_MAIN_CONF = Path(self.tmp.name) / "nonexistent-sddm.conf"
        self._run_helper(mod, ["--set-options", "--cursor-size", "48"])
        self.assertIn("CursorSize=48", dropin.read_text(encoding="utf-8"))

        # Invalid cursor size rejected
        with self.assertRaises(SystemExit):
            self._run_helper(mod, ["--set-options", "--cursor-size", "99"])

        # Trailing newline in hex color rejected (\Z anchor, not $)
        with self.assertRaises(SystemExit):
            self._run_helper(mod, ["--set-options", "--accent-hex", "#38BDF8\n"])

        # Nonexistent cursor theme and traversal cursor theme rejected
        with self.assertRaises(SystemExit):
            self._run_helper(mod, ["--set-options", "--cursor-theme", "NoSuchTheme"])
        for bad_theme in (".", "..", "a..b", "Moga-Cursor\n"):
            with self.assertRaises(SystemExit):
                self._run_helper(mod, ["--set-options", "--cursor-theme", bad_theme])

    def test_set_avatar_enforces_nofollow_fifo_and_home_confinement(self) -> None:
        mod = load_helper_module()
        actual_uid = os.getuid()
        if actual_uid >= 1000:
            target_uid = actual_uid
            caller_uid = actual_uid
        else:
            # Works cleanly under UID 0 (root) and system UIDs 1..999 in CI containers
            target_uid = 1000
            caller_uid = 0
        fake_pw = types.SimpleNamespace(
            pw_name="blazeuser",
            pw_dir=str(self.user_home),
            pw_uid=target_uid,
            pw_gid=os.getgid(),
        )

        # 1. Valid PNG inside user home succeeds
        png = self.user_home / "avatar.png"
        png.write_bytes(b"\x89PNG\r\n\x1a\n" + b"\x00" * 64)
        with mock.patch("pwd.getpwnam", return_value=fake_pw):
            self._run_helper(mod, ["--set-avatar", "blazeuser", str(png)], pkexec_uid=caller_uid)
        self.assertTrue((self.faces_dir / "blazeuser.face.icon").is_file())
        self.assertTrue((self.user_home / ".face.icon").is_file())

        # 2. Symlink rejected (O_NOFOLLOW)
        sym = self.user_home / "sym-avatar.png"
        sym.symlink_to(png)
        with mock.patch("pwd.getpwnam", return_value=fake_pw):
            with self.assertRaises(SystemExit):
                self._run_helper(mod, ["--set-avatar", "blazeuser", str(sym)], pkexec_uid=caller_uid)

        # 3. FIFO rejected immediately without blocking (O_NONBLOCK)
        fifo = self.user_home / "trap-avatar.png"
        os.mkfifo(fifo)
        with mock.patch("pwd.getpwnam", return_value=fake_pw):
            with self.assertRaises(SystemExit):
                self._run_helper(mod, ["--set-avatar", "blazeuser", str(fifo)], pkexec_uid=caller_uid)

        # 4. Path outside user home and system image roots rejected
        outside = self.root / "outside-avatar.png"
        outside.write_bytes(b"\x89PNG\r\n\x1a\n" + b"\x00" * 64)
        with mock.patch("pwd.getpwnam", return_value=fake_pw):
            with self.assertRaises(SystemExit):
                self._run_helper(mod, ["--set-avatar", "blazeuser", str(outside)], pkexec_uid=caller_uid)

        # 5. Trailing newline in username rejected by VALID_USER_RE (\A...\Z) before pwd.getpwnam lookup
        with mock.patch("pwd.getpwnam", return_value=fake_pw) as pwnam:
            with self.assertRaises(SystemExit):
                self._run_helper(mod, ["--set-avatar", "blazeuser\n", str(png)], pkexec_uid=caller_uid)
            pwnam.assert_not_called()


class TestPixieSddmQmlIntegration(unittest.TestCase):
    def test_theme_conf_and_main_qml_wire_pixel_clock_safely(self) -> None:
        conf_txt = PIXIE_THEME_CONF.read_text(encoding="utf-8")
        self.assertIn("clockStyle=classic", conf_txt)
        self.assertIn("customClockFont=", conf_txt)

        qml = PIXIE_MAIN_QML.read_text(encoding="utf-8")
        self.assertIn("file:///usr/share/blazeos/clock-styles/BlazeClockFace.qml", qml)
        for style in ("classic", "dynamic", "small", "overlap", "inflate", "puff"):
            self.assertIn(f'"{style}"', qml)
        self.assertIn("customClockFont", qml)
        self.assertIn("activeClockStyle", qml)
        self.assertNotIn("/home/", qml)


if __name__ == "__main__":
    unittest.main()
