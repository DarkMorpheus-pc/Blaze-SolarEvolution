"""Regression & contract tests for BlazeOS 5.12.9 Optimized Anaconda Cockpit WebUI."""

import ast
import configparser
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OVERLAY = ROOT / "blazeos_custom_apps"


class TestAnacondaWebuiOptimization(unittest.TestCase):
    def test_99_blazeos_conf_disables_unused_modules_and_geolocation(self):
        cfg_path = OVERLAY / "etc/anaconda/conf.d/99-blazeos.conf"
        self.assertTrue(cfg_path.is_file(), f"Missing {cfg_path}")

        cp = configparser.ConfigParser()
        cp.read(cfg_path, encoding="utf-8")

        self.assertEqual(cp.get("Storage", "default_scheme").strip(), "BTRFS")
        forbidden = cp.get("Anaconda", "forbidden_modules")
        self.assertIn("org.fedoraproject.Anaconda.Modules.Subscription", forbidden)
        self.assertIn("org.fedoraproject.Anaconda.Addons.*", forbidden)
        self.assertEqual(cp.get("Timezone", "geolocation_provider").strip(), "")
        self.assertEqual(cp.get("Localization", "use_geolocation").strip().lower(), "false")

    def test_webui_desktop_defaults_to_rust_webkit_with_firefox_fallback_and_optin_native(self):
        script = OVERLAY / "usr/libexec/anaconda/webui-desktop"
        self.assertTrue(script.is_file(), f"Missing {script}")
        self.assertTrue(script.stat().st_mode & 0o111, "webui-desktop must be executable")

        syntax = subprocess.run(["bash", "-n", str(script)], capture_output=True, text=True)
        self.assertEqual(syntax.returncode, 0, syntax.stderr)

        txt = script.read_text(encoding="utf-8")
        # Default engine is pure-Rust WebKitGTK host
        self.assertIn("/usr/libexec/blaze-anaconda-webui", txt)
        self.assertIn("WEBKIT_DISABLE_DMABUF_RENDERER=1", txt)
        self.assertIn("GTK_THEME=Adwaita:dark", txt)
        self.assertIn("WEBKIT_DISABLE_COMPOSITING_MODE=1", txt)
        # Fallback to hardened Firefox 158 on exit code 2 or BLAZE_WEBUI_ENGINE=firefox
        self.assertIn("BLAZE_WEBUI_ENGINE", txt)
        self.assertIn('if [ "$WEBKIT_RC" -ne 2 ]', txt)
        self.assertIn("/usr/bin/firefox --new-instance --profile", txt)
        # Native GTK4 installer is strictly opt-in (BLAZE_NATIVE_INSTALLER=1)
        self.assertIn('BLAZE_NATIVE_INSTALLER:-0', txt)
        self.assertIn("/usr/bin/blaze-installer --liveinst", txt)
        # Zero redundant pkexec --user invocations in active code; uses fast /dev/tcp/127.0.0.1/80 probe
        non_comment = "\n".join(
            ln for ln in txt.splitlines() if not ln.lstrip().startswith("#")
        )
        self.assertNotIn("pkexec --user", non_comment)
        self.assertIn("/dev/tcp/127.0.0.1/80", txt)
        self.assertIn("[ -s /run/anaconda/anaconda.conf ]", txt)
        self.assertIn("wait_for_anaconda_conf", txt)
        # Unconditional FD 9 closure, exiting signal traps, and unprivileged Firefox profile setup
        self.assertIn("exec 9>&-", txt)
        self.assertIn("trap 'cleanup' EXIT", txt)
        self.assertIn("trap 'exit 143' TERM", txt)
        self.assertIn('runuser -u "${INSTALLER_USER}" -- bash', txt)

    def test_liveinst_uses_single_modprobe_runuser_and_low_ram_backend_scope(self):
        script = OVERLAY / "usr/bin/liveinst"
        self.assertTrue(script.is_file(), f"Missing {script}")
        self.assertTrue(script.stat().st_mode & 0o111, "liveinst must be executable")

        syntax = subprocess.run(["bash", "-n", str(script)], capture_output=True, text=True)
        self.assertEqual(syntax.returncode, 0, syntax.stderr)

        txt = script.read_text(encoding="utf-8")
        self.assertIn("/sbin/modprobe -a -q", txt)
        self.assertNotIn("for i in raid0", txt)
        self.assertNotIn("pkexec --user", txt)
        self.assertIn("runuser -u", txt)
        self.assertIn("9>&- /usr/libexec/anaconda/webui-desktop", txt)
        self.assertIn("liveinst-engine.env", txt)
        self.assertIn("blaze-anaconda-backend", txt)
        self.assertIn("MemoryHigh=440M", txt)

    def test_live_image_installation_uses_inplace_rsync_without_kiwi_recopy(self):
        py_path = (
            OVERLAY
            / "usr/lib64/python3.15/site-packages/pyanaconda/modules/payloads/payload/live_image/installation.py"
        )
        self.assertTrue(py_path.is_file(), f"Missing {py_path}")
        src = py_path.read_text(encoding="utf-8")

        # Valid Python AST
        tree = ast.parse(src, filename=str(py_path))
        install_cls = next(
            (n for n in tree.body if isinstance(n, ast.ClassDef) and n.name == "InstallFromImageTask"),
            None,
        )
        self.assertIsNotNone(install_cls, "InstallFromImageTask missing")
        run_fn = next(
            (n for n in install_cls.body if isinstance(n, ast.FunctionDef) and n.name == "run"),
            None,
        )
        self.assertIsNotNone(run_fn, "InstallFromImageTask.run missing")
        run_src = ast.get_source_segment(src, run_fn) or ""

        self.assertIn('"--inplace"', run_src)
        self.assertNotIn("os.sync()", run_src)
        self.assertNotIn("kiwi-boxed-plugin", run_src)
        self.assertNotIn('"/boot/grub2/"', run_src)
        self.assertNotIn('"/etc/sysconfig/"', run_src)
        self.assertNotIn('"/usr/lib/grub/"', run_src)
        # Must preserve FAT /boot/efi separate -rx copy
        self.assertIn('boot/efi', run_src)
        self.assertIn('"-rx"', run_src)

    def test_live_os_initialization_uses_precomputed_rootfs_bytes_with_du_fallback(self):
        import importlib.util
        import sys
        import tempfile
        import types

        py_path = (
            OVERLAY
            / "usr/lib64/python3.15/site-packages/pyanaconda/modules/payloads/source/live_os/initialization.py"
        )
        self.assertTrue(py_path.is_file(), f"Missing {py_path}")
        src = py_path.read_text(encoding="utf-8")
        ast.parse(src, filename=str(py_path))

        # Behavioral test: load initialization.py with minimal stdlib-only pyanaconda/blivet shims
        saved_modules = {}
        stub_names = [
            "blivet",
            "blivet.util",
            "blivet.size",
            "pyanaconda",
            "pyanaconda.anaconda_loggers",
            "pyanaconda.core",
            "pyanaconda.core.util",
            "pyanaconda.modules",
            "pyanaconda.modules.common",
            "pyanaconda.modules.common.constants",
            "pyanaconda.modules.common.constants.objects",
            "pyanaconda.modules.common.constants.services",
            "pyanaconda.modules.common.errors",
            "pyanaconda.modules.common.errors.payload",
            "pyanaconda.modules.common.structures",
            "pyanaconda.modules.common.structures.storage",
            "pyanaconda.modules.common.task",
            "pyanaconda.modules.payloads",
            "pyanaconda.modules.payloads.source",
            "pyanaconda.modules.payloads.source.mount_tasks",
        ]
        try:
            for name in stub_names:
                saved_modules[name] = sys.modules.get(name)
                sys.modules[name] = types.ModuleType(name)

            import logging

            sys.modules["blivet.size"].Size = lambda v: f"{v} B"
            sys.modules["pyanaconda.anaconda_loggers"].get_module_logger = lambda n: logging.getLogger(n)
            sys.modules["pyanaconda.core.util"].execWithCapture = (
                lambda cmd, args: subprocess.check_output([cmd, *args], text=True)
            )
            sys.modules["pyanaconda.modules.common.constants.objects"].DEVICE_TREE = "DT"
            sys.modules["pyanaconda.modules.common.constants.services"].STORAGE = None
            sys.modules["pyanaconda.modules.common.errors.payload"].SourceSetupError = RuntimeError
            sys.modules["pyanaconda.modules.common.structures.storage"].DeviceData = object

            class _Task:
                pass

            class _MountTask(_Task):
                def __init__(self, target_mount):
                    self._target_mount = target_mount

            sys.modules["pyanaconda.modules.common.task"].Task = _Task
            sys.modules["pyanaconda.modules.payloads.source.mount_tasks"].SetUpMountTask = _MountTask

            spec = importlib.util.spec_from_file_location("_test_live_os_init", py_path)
            mod = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(mod)

            with tempfile.TemporaryDirectory() as tmp:
                t = Path(tmp)
                hint = t / "usr/share/blazeos/live-rootfs-bytes"
                hint.parent.mkdir(parents=True, exist_ok=True)
                (t / "payload.bin").write_bytes(b"x" * 4096)

                task = mod.SetUpLiveOSSourceTask("/dev/loop0", str(t))

                # 1. Valid precomputed byte count (>= 100 MiB) returned directly
                hint.write_text("7440701037\n", encoding="utf-8")
                self.assertEqual(task._calculate_required_space(), 7440701037)

                # 2. Corrupt non-numeric hint falls back to live `du --bytes --summarize`
                hint.write_text("not-a-number\n", encoding="utf-8")
                du_val = task._calculate_required_space()
                self.assertGreaterEqual(du_val, 4096)
                self.assertLess(du_val, 100 * 1024 * 1024)

                # 3. Under-100MiB hint rejected and falls back to live `du`
                hint.write_text("12345\n", encoding="utf-8")
                self.assertIsNone(task._read_precomputed_required_space())
                self.assertGreaterEqual(task._calculate_required_space(), 4096)

                # 4. Missing hint file falls back cleanly to live `du`
                hint.unlink()
                self.assertIsNone(task._read_precomputed_required_space())
                self.assertGreaterEqual(task._calculate_required_space(), 4096)
        finally:
            for name, orig in saved_modules.items():
                if orig is None:
                    sys.modules.pop(name, None)
                else:
                    sys.modules[name] = orig

    def test_build_script_strips_sourcemaps_and_precompiles_pyanaconda(self):
        build_sh = (ROOT / "build_f45_final.sh").read_text(encoding="utf-8")
        self.assertIn('rm -f "$ROOTFS/usr/share/cockpit/anaconda-webui/"*.map', build_sh)
        self.assertIn("pyanaconda/modules/payloads/payload/live_image/installation.py", build_sh)
        self.assertIn("pyanaconda/modules/payloads/source/live_os/initialization.py", build_sh)
        self.assertIn("live-rootfs-bytes", build_sh)
        self.assertIn("python3 -m py_compile", build_sh)
        self.assertIn("blaze-anaconda-webui", build_sh)

    def test_anaconda_dbus_fixes_no_result_error_race(self):
        dbus_rs = (ROOT / "solarui/crates/solar-shell/src/anaconda_dbus.rs").read_text(encoding="utf-8")
        self.assertIn("CacheProperties::No", dbus_rs)
        self.assertIn('receive_signal("Stopped")', dbus_rs)
        self.assertIn("if !stream_closed", dbus_rs)
        self.assertIn("consecutive_poll_errors", dbus_rs)
        self.assertNotIn('get_property("IsRunning").await.unwrap_or(false)', dbus_rs)

    def test_niri_liveinst_rule_disables_server_titlebar(self):
        for rel in (
            "blazeos_custom_apps/etc/solarui/niri.kdl",
            "blazeos_custom_apps/etc/skel/.config/solarui/niri.kdl",
            "blazeos_custom_apps/usr/share/solarui/niri.kdl",
            "blazeos_custom_apps/usr/share/solarui/defaults/niri.kdl",
            "solarui/data/niri.kdl",
        ):
            txt = (ROOT / rel).read_text(encoding="utf-8")
            idx = txt.find('match app-id="^liveinst$"')
            self.assertNotEqual(idx, -1, f"Missing liveinst rule in {rel}")
            block = txt[idx : idx + 220]
            self.assertIn("server-titlebar false", block, f"Missing server-titlebar false in {rel}")

        we10x_rs = (ROOT / "solarui/crates/solar-shell/src/we10x_profile.rs").read_text(encoding="utf-8")
        widx = we10x_rs.find('liveinst)$"#')
        self.assertNotEqual(widx, -1, "Missing liveinst rule in we10x_profile.rs")
        self.assertIn("server-titlebar false", we10x_rs[widx : widx + 220])

    def test_blaze_anaconda_webui_binary_hygiene_and_help(self):
        bin_path = OVERLAY / "usr/libexec/blaze-anaconda-webui"
        if not bin_path.is_file():
            self.skipTest("blaze-anaconda-webui not built/staged yet")
        self.assertTrue(bin_path.stat().st_mode & 0o111, "blaze-anaconda-webui must be executable")
        raw = bin_path.read_bytes()
        self.assertEqual(raw[:4], b"\x7fELF", "blaze-anaconda-webui must be a native ELF binary")
        home_bytes = str(Path.home()).encode("utf-8")
        self.assertNotIn(home_bytes, raw, "Dev home path leaked into blaze-anaconda-webui")

        help_res = subprocess.run([str(bin_path), "--help"], capture_output=True, text=True, timeout=10)
        self.assertEqual(help_res.returncode, 0, help_res.stderr)
        self.assertIn("blaze-anaconda-webui", help_res.stdout)

        # CLI must refuse non-loopback and file:// URLs with non-zero exit code
        for bad_url in ("https://example.com/evil", "file:///etc/passwd", "http://127.0.0.1@evil.com/"):
            bad_res = subprocess.run([str(bin_path), bad_url], capture_output=True, text=True, timeout=10)
            self.assertNotEqual(bad_res.returncode, 0, f"Should reject {bad_url}")
            self.assertIn("non-loopback", bad_res.stderr)


if __name__ == "__main__":
    unittest.main()
