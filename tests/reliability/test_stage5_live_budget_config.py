#!/usr/bin/env python3
"""Unit and regression tests for Sprint 2 Stage 5 Live ISO 4 GiB memory budget configuration."""

from __future__ import annotations

from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

from tests.reliability.performance_budget import LiveIsoBudgetThresholds

REPO_ROOT = Path(__file__).resolve().parents[2]
OVERLAY = REPO_ROOT / "blazeos_custom_apps"
LIVE_USER_JS = OVERLAY / "usr/share/anaconda/firefox-theme/live/user.js"
LIVESYS_SOLARUI = OVERLAY / "usr/libexec/livesys/sessions.d/livesys-solarui"
POSTINSTALL = OVERLAY / "usr/bin/blazeos-postinstall"
ZRAM_CONF = OVERLAY / "etc/systemd/zram-generator.conf.d/10-blazeos.conf"


class TestStage5LiveBudgetConfig(unittest.TestCase):
    def test_live_iso_budget_thresholds_are_not_relaxed(self) -> None:
        thresholds = LiveIsoBudgetThresholds()
        self.assertEqual(thresholds.max_firefox_pss_mb, 600.0)
        self.assertEqual(thresholds.min_mem_available_mb, 1400.0)
        self.assertEqual(thresholds.max_cpu_psi_avg10, 62.0)
        self.assertEqual(thresholds.max_zombie_procs, 0)

    def test_anaconda_live_firefox_profile_controls(self) -> None:
        txt = LIVE_USER_JS.read_text(encoding="utf-8")
        expected = [
            'user_pref("extensions.webextensions.remote", false);',
            'user_pref("browser.tabs.remote.separatePrivilegedContentProcess", false);',
            'user_pref("browser.tabs.remote.separatePrivilegedMozillaWebContentProcess", false);',
            'user_pref("browser.tabs.remote.separateFileUriProcess", false);',
            'user_pref("browser.ml.enable", false);',
            'user_pref("browser.ml.chat.enabled", false);',
            'user_pref("browser.ml.linkPreview.enabled", false);',
            'user_pref("browser.translations.enable", false);',
            'user_pref("dom.ipc.forkserver.enable", false);',
            'user_pref("network.process.enabled", false);',
            'user_pref("media.rdd-process.enabled", false);',
            'user_pref("media.utility-process.enabled", false);',
            'user_pref("gfx.webrender.software", true);',
            'user_pref("layers.acceleration.disabled", true);',
            'user_pref("browser.cache.memory.capacity", 16384);',
            'user_pref("image.mem.surfacecache.max_size_kb", 32768);',
            'user_pref("browser.newtab.preload", false);',
            'user_pref("browser.newtabpage.enabled", false);',
            'user_pref("browser.startup.homepage.abouthome_cache.enabled", false);',
            'user_pref("javascript.options.wasm", false);',
            'user_pref("javascript.options.mem.max", 98304);',
        ]
        for pref in expected:
            self.assertIn(pref, txt)
        self.assertNotIn("accessibility.force_disabled", txt)

    def test_livesys_solarui_and_postinstall_cleanup(self) -> None:
        sh_res = subprocess.run(["sh", "-n", str(LIVESYS_SOLARUI)], capture_output=True, text=True)
        self.assertEqual(sh_res.returncode, 0, sh_res.stderr)

        src = LIVESYS_SOLARUI.read_text(encoding="utf-8")
        for token in (
            "zz-blaze-live-installer.js",
            'pref("extensions.webextensions.remote", false);',
            'pref("browser.tabs.remote.separatePrivilegedContentProcess", false);',
            'pref("browser.ml.enable", false);',
            'pref("dom.ipc.forkserver.enable", false);',
            'pref("network.process.enabled", false);',
            'pref("media.rdd-process.enabled", false);',
            'pref("media.utility-process.enabled", false);',
            'pref("browser.cache.memory.capacity", 16384);',
            'pref("browser.newtab.preload", false);',
            'pref("javascript.options.mem.max", 98304);',
            'pref("gfx.webrender.software", true);',
            "blaze-webui-firefox",
            "9>&- systemd-run --system --scope",
            "blaze-anaconda-backend",
            "exec 9>&-",
            "grep -qE 'rd\\.live\\.image|root=live:' /proc/cmdline",
            "[ -d /run/initramfs/live ]",
        ):
            self.assertIn(token, src)
        guard_pos = src.index("grep -qE 'rd\\.live\\.image|root=live:' /proc/cmdline")
        self.assertLess(guard_pos, src.index("zz-blaze-live-installer.js"))
        self.assertLess(guard_pos, src.index("PY_LIVE_SCOPES"))

        post = POSTINSTALL.read_text(encoding="utf-8")
        self.assertIn(
            "rm -f /usr/lib64/firefox/browser/defaults/preferences/zz-blaze-live-installer.js",
            post,
        )

    def test_livesys_installer_scope_patch_syntax_on_fedora_scripts(self) -> None:
        base_webui = REPO_ROOT / "work_f45_stable/rootfs/usr/libexec/anaconda/webui-desktop"
        base_liveinst = REPO_ROOT / "work_f45_stable/rootfs/usr/bin/liveinst"
        if not base_webui.is_file() or not base_liveinst.is_file():
            self.skipTest("work_f45_stable/rootfs not present")

        src = LIVESYS_SOLARUI.read_text(encoding="utf-8")
        marker_start = "python3 - << 'PY_LIVE_SCOPES'"
        marker_end = "\nPY_LIVE_SCOPES\n"
        self.assertIn(marker_start, src)
        snippet = src.split(marker_start, 1)[1].split("2>/dev/null", 1)[1]
        snippet = snippet.split("\n", 1)[1].split(marker_end, 1)[0]

        with tempfile.TemporaryDirectory() as tmp:
            t = Path(tmp)
            tmp_webui = t / "webui-desktop"
            tmp_liveinst = t / "liveinst"
            shutil.copy2(base_webui, tmp_webui)
            shutil.copy2(base_liveinst, tmp_liveinst)
            patched_snippet = (
                snippet.replace("/usr/libexec/anaconda/webui-desktop", str(tmp_webui))
                .replace("/usr/bin/liveinst", str(tmp_liveinst))
            )
            subprocess.run(["python3", "-"], input=patched_snippet, text=True, check=True)
            # Re-run to prove idempotency.
            subprocess.run(["python3", "-"], input=patched_snippet, text=True, check=True)

            webui_txt = tmp_webui.read_text(encoding="utf-8")
            liveinst_txt = tmp_liveinst.read_text(encoding="utf-8")
            self.assertIn("blaze-webui-firefox", webui_txt)
            self.assertIn("9>&- systemd-run --system --scope", webui_txt)
            self.assertIn("MOZ_CRASHREPORTER_DISABLE=1", webui_txt)
            self.assertIn("blaze-anaconda-backend", liveinst_txt)
            self.assertIn("exec 9>&-", liveinst_txt)

            for p in (tmp_webui, tmp_liveinst):
                res = subprocess.run(["bash", "-n", str(p)], capture_output=True, text=True)
                self.assertEqual(res.returncode, 0, res.stderr)

    def test_zram_zstd_configuration(self) -> None:
        self.assertTrue(ZRAM_CONF.is_file())
        txt = ZRAM_CONF.read_text(encoding="utf-8")
        self.assertIn("[zram0]", txt)
        self.assertIn("zram-size = min(ram, 8192)", txt)
        self.assertIn("compression-algorithm = zstd", txt)


if __name__ == "__main__":
    unittest.main()
