"""Regression & behavioral tests for Static Report B-01..B-10 fixes and Anaconda speedups."""

import ast
import hashlib
import importlib.machinery
import importlib.util
import os
import re
import stat
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OVERLAY = ROOT / "blazeos_custom_apps"


def _load_python_script_module(name: str, path: Path):
    loader = importlib.machinery.SourceFileLoader(name, str(path))
    spec = importlib.util.spec_from_loader(name, loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


class TestStaticReportFixes(unittest.TestCase):
    # --- B-04: BSM WebUI <-> daemon schema & restore_snapshot path ---
    def test_b04_bsm_webui_schema_and_restore_path(self):
        webui_path = OVERLAY / "usr/libexec/blaze-bsm-webui"
        mod = _load_python_script_module("blaze_bsm_webui_test", webui_path)

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            cfg_home = root / "config"
            data_home = root / "data"
            old_cfg = os.environ.get("XDG_CONFIG_HOME")
            old_data = os.environ.get("XDG_DATA_HOME")
            try:
                os.environ["XDG_CONFIG_HOME"] = str(cfg_home)
                os.environ["XDG_DATA_HOME"] = str(data_home)

                # Create a fake snapshot directory for bsm-default
                snap_dir = data_home / "bsm" / "snapshots" / "bsm-default-snap1"
                snap_dir.mkdir(parents=True)
                (snap_dir / "disk.qcow2").write_bytes(b"snapshot-payload")

                # 1. Verify add_mapping writes `readonly` and `disabled` (never `read_only`)
                share_host = root / "myshare"
                share_host.mkdir()
                res_add = mod.execute_action(
                    "add_mapping",
                    {"guestPath": "/Volumes/BlazeShared/Projects", "hostPath": str(share_host)},
                )
                self.assertTrue(res_add.get("ok"), res_add)
                toml_text = (cfg_home / "bsm" / "config.toml").read_text(encoding="utf-8")
                self.assertNotIn("read_only", toml_text)
                parsed = tomllib.loads(toml_text)
                proj_idx, sf = next(
                    (i, f) for i, f in enumerate(parsed["shared_folders"]) if f.get("alias") == "Projects"
                )
                self.assertEqual(sf["alias"], "Projects")
                self.assertFalse(sf["readonly"])
                self.assertFalse(sf["disabled"])

                # 2. Verify toggle_mapping flips `disabled` cleanly
                res_tog = mod.execute_action("toggle_mapping", {"mappingId": f"map-{proj_idx}-Projects"})
                self.assertTrue(res_tog.get("ok"), res_tog)
                parsed2 = tomllib.loads((cfg_home / "bsm" / "config.toml").read_text(encoding="utf-8"))
                self.assertTrue(parsed2["shared_folders"][proj_idx]["disabled"])

                # 3. Verify restore_snapshot targets <root>/reims-ctl/vms/<vm_name>, guards running VM, and rolls back on failure
                src_text = webui_path.read_text(encoding="utf-8")
                self.assertIn('/ "reims-ctl" / "vms" / vm_name', src_text)
                self.assertNotIn('_effective_data_root(cfg) / "vms" / vm_name', src_text)
                self.assertIn("backup_dir.rename(vm_dir)", src_text)
                self.assertIn("macOS sanal makinesini durdurun", src_text)
            finally:
                if old_cfg is None:
                    os.environ.pop("XDG_CONFIG_HOME", None)
                else:
                    os.environ["XDG_CONFIG_HOME"] = old_cfg
                if old_data is None:
                    os.environ.pop("XDG_DATA_HOME", None)
                else:
                    os.environ["XDG_DATA_HOME"] = old_data

    # --- B-05: OOBE keymap syncs /etc/sddm/niri.kdl and /etc/sddm/weston.ini ---
    def test_b05_oobe_syncs_sddm_niri_and_weston_keymaps(self):
        setup_path = OVERLAY / "usr/bin/blaze-setup"
        src = setup_path.read_text(encoding="utf-8")
        tree = ast.parse(src, filename=str(setup_path))
        fns = {
            n.name: n
            for n in tree.body
            if isinstance(n, ast.FunctionDef)
            and n.name in ("_sync_sddm_niri_keymap", "_sync_sddm_weston_keymap")
        }
        self.assertEqual(set(fns.keys()), {"_sync_sddm_niri_keymap", "_sync_sddm_weston_keymap"})
        ns = {"re": re}
        exec(compile(ast.Module(body=list(fns.values()), type_ignores=[]), "<oobe-sddm>", "exec"), ns)

        orig_niri = (OVERLAY / "etc/sddm/niri.kdl").read_text(encoding="utf-8")
        orig_weston = (OVERLAY / "etc/sddm/weston.ini").read_text(encoding="utf-8")

        # Turkish F layout adds variant "f," and layout "tr,us"
        niri_trf = ns["_sync_sddm_niri_keymap"](orig_niri, "tr", "f")
        self.assertIn('layout "tr,us"', niri_trf)
        self.assertIn('variant "f,"', niri_trf)
        self.assertIn('xcursor-theme "Moga-Cursor"', niri_trf)
        self.assertIn("binds {", niri_trf)

        # Switching to German clears previous variant and sets layout "de,us"
        niri_de = ns["_sync_sddm_niri_keymap"](niri_trf, "de", "")
        self.assertIn('layout "de,us"', niri_de)
        self.assertNotIn("variant ", niri_de)

        # Switching to US does not duplicate "us,us"
        niri_us = ns["_sync_sddm_niri_keymap"](niri_de, "us", "")
        self.assertIn('layout "us"', niri_us)

        # Weston preserves [core] and [shell] while inserting/updating [keyboard]
        w_trf = ns["_sync_sddm_weston_keymap"](orig_weston, "tr", "f")
        self.assertIn("cursor-theme=Moga-Cursor", w_trf)
        self.assertIn("[keyboard]\nkeymap_layout=tr\nkeymap_variant=f\n", w_trf)

        # Re-running with French replaces old [keyboard] section without duplicates
        w_fr = ns["_sync_sddm_weston_keymap"](w_trf, "fr", "")
        self.assertEqual(w_fr.count("[keyboard]"), 1)
        self.assertIn("keymap_layout=fr\n", w_fr)
        self.assertNotIn("keymap_variant=", w_fr)

        # Ensure set_keymap invokes both SDDM config updates
        self.assertIn('"/etc/sddm/niri.kdl"', src)
        self.assertIn('"/etc/sddm/weston.ini"', src)

    # --- B-06: Android RelayClient pagination & bounded non-truncating read ---
    def test_b06_android_relay_client_paginates_and_rejects_truncation(self):
        relay_ts = (ROOT / "firebond-relay/src/index.ts").read_text(encoding="utf-8")
        self.assertIn('url.searchParams.get("limit")', relay_ts)

        kt_path = ROOT / "firebond-android/app/src/main/java/tr/com/blazeos/firebond/protocol/RelayClient.kt"
        self.assertTrue(kt_path.is_file(), f"Missing {kt_path}")
        kt = kt_path.read_text(encoding="utf-8")
        self.assertIn("MAX_RESPONSE_BYTES", kt)
        self.assertIn("POLL_PAGE_LIMIT", kt)
        self.assertIn("/poll?limit=$POLL_PAGE_LIMIT", kt)
        self.assertIn("throw IOException(", kt)
        self.assertNotIn("while (total < 600_000)", kt)

    # --- B-07: Zero world-writable /tmp/anaconda_*; root-only /run/anaconda/choices ---
    def test_b07_anaconda_choices_are_root_only_without_tmp_0666(self):
        livesys = (OVERLAY / "usr/libexec/livesys/sessions.d/livesys-solarui").read_text(encoding="utf-8")
        self.assertNotIn("/tmp/anaconda_", livesys)
        self.assertNotIn("chmod 666 /tmp/anaconda_", livesys)
        self.assertIn("install -d -m 0700 -o root -g root /run/anaconda/choices", livesys)

        webui_desk = (OVERLAY / "usr/libexec/anaconda/webui-desktop").read_text(encoding="utf-8")
        self.assertIn("install -d -m 0700 -o root -g root /run/anaconda/choices", webui_desk)

        index_js = (OVERLAY / "usr/share/cockpit/anaconda-webui/index.js").read_text(encoding="utf-8")
        self.assertNotIn("/tmp/anaconda_", index_js)
        self.assertIn("/run/anaconda/choices/", index_js)

        auto_utils = (
            OVERLAY / "usr/lib64/python3.15/site-packages/pyanaconda/modules/storage/partitioning/automatic/utils.py"
        ).read_text(encoding="utf-8")
        self.assertNotIn("/tmp/anaconda_", auto_utils)
        self.assertIn("/run/anaconda/choices", auto_utils)

        bere_prov = (OVERLAY / "usr/libexec/blazeos-provision-bere-vault").read_text(encoding="utf-8")
        self.assertNotIn("/tmp/anaconda_", bere_prov)
        self.assertIn("/run/anaconda/choices/bere_vault_mode", bere_prov)

        boss_inst = (
            OVERLAY / "usr/lib64/python3.15/site-packages/pyanaconda/modules/boss/installation.py"
        ).read_text(encoding="utf-8")
        self.assertNotIn("/tmp/anaconda_", boss_inst)

        # Behavioral test of _read_trusted_choice rejecting symlinks & world-writable files
        tree = ast.parse(boss_inst)
        fn = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "_read_trusted_choice")
        class _DummyLog:
            def info(self, *a, **k): pass
            def warning(self, *a, **k): pass
        ns = {"os": os, "stat": stat, "log": _DummyLog()}
        exec(compile(ast.Module(body=[fn], type_ignores=[]), "<trusted-choice>", "exec"), ns)
        self.assertIn("O_NOFOLLOW", ast.get_source_segment(boss_inst, fn))
        self.assertIn("os.fstat", ast.get_source_segment(boss_inst, fn))
        self.assertIn("selectors.DefaultSelector", boss_inst)
        self.assertIn("blazeos-bere-vault-mode", boss_inst)
        read_choice = ns["_read_trusted_choice"]

        with tempfile.TemporaryDirectory() as tmp:
            tdir = Path(tmp) / "choices"
            tdir.mkdir(mode=0o700)
            ok_file = tdir / "desktop_choice"
            ok_file.write_text("kde\n", encoding="utf-8")
            ok_file.chmod(0o600)

            bad_perm = tdir / "world_writable"
            bad_perm.write_text("none\n", encoding="utf-8")
            bad_perm.chmod(0o666)

            target_real = Path(tmp) / "real"
            target_real.write_text("none\n", encoding="utf-8")
            sym_file = tdir / "sym_choice"
            sym_file.symlink_to(target_real)

            # Monkeypatch paths inside function constants via source replace for isolated test
            patched_src = ast.get_source_segment(boss_inst, fn).replace(
                '("/run/anaconda/choices", "/run/anaconda")',
                f"({str(tdir)!r},)",
            )
            exec(compile(patched_src, "<trusted-choice-test>", "exec"), ns)
            fn_local = ns["_read_trusted_choice"]
            self.assertEqual(fn_local("desktop_choice", default="solarui"), "kde")
            self.assertEqual(fn_local("world_writable", default="full"), "full")
            self.assertEqual(fn_local("sym_choice", default="full"), "full")

    # --- B-08: blazeos-remove-solarui masks session without deleting RPM-owned files ---
    def test_b08_remove_solarui_masks_session_without_breaking_rpms_or_recovery(self):
        remover = (OVERLAY / "usr/bin/blazeos-remove-solarui").read_text(encoding="utf-8")
        sync_id = (OVERLAY / "usr/bin/blazeos-sync-identity").read_text(encoding="utf-8")
        spec_txt = (ROOT / "packaging/specs/solarui-config.spec").read_text(encoding="utf-8")

        self.assertEqual(
            subprocess.run(["bash", "-n", str(OVERLAY / "usr/bin/blazeos-remove-solarui")]).returncode, 0
        )
        self.assertEqual(
            subprocess.run(["bash", "-n", str(OVERLAY / "usr/bin/blazeos-sync-identity")]).returncode, 0
        )

        self.assertIn("Refusing to remove SolarUI without a validated replacement session.", remover)
        self.assertIn("/etc/blazeos-solarui-removed", remover)
        self.assertIn("/etc/systemd/user/${unit}", remover)
        self.assertIn("NoDisplay=true", remover)
        self.assertIn("Hidden=true", remover)
        self.assertNotIn("rm -f -- \"$path\"", remover)
        self.assertNotIn("dnf5 remove", remover)
        self.assertNotIn("20-blaze-solarui-removed.conf", remover)
        self.assertIn("%config(noreplace) /usr/share/wayland-sessions/solarui.desktop", spec_txt)
        self.assertIn("/etc/blazeos-solarui-removed", spec_txt)
        self.assertIn("solarui\nsolarui-config", sync_id)

        # Guarded refusal test when no replacement session is selected
        res = subprocess.run(
            ["bash", "-c", remover.replace("/etc/blazeos-selected-session", "/nonexistent/selected-session")],
            capture_output=True,
            text=True,
        )
        self.assertNotEqual(res.returncode, 0)
        self.assertIn("Refusing to remove SolarUI", res.stderr)

    # --- B-09: blazeos-control preserves AccountsService fields ---
    def test_b09_control_preserves_accountsservice_metadata(self):
        # --- B-09: blazeos-control preserves AccountsService fields & confines --apply-session ---
        ctrl_path = OVERLAY / "usr/bin/blazeos-control"
        src = ctrl_path.read_text(encoding="utf-8")
        tree = ast.parse(src, filename=str(ctrl_path))
        merge_ast = next(
            n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "merge_accountsservice_user"
        )
        apply_ast = next(
            n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "apply_desktop_session_privileged"
        )
        import pwd as _pwd, shutil as _shutil
        ns = {
            "os": os,
            "re": re,
            "pwd": _pwd,
            "shutil": _shutil,
            "subprocess": subprocess,
            "tempfile": tempfile,
        }
        exec(compile(ast.Module(body=[merge_ast, apply_ast], type_ignores=[]), "<acc-helpers>", "exec"), ns)
        merge_fn = ns["merge_accountsservice_user"]
        apply_fn = ns["apply_desktop_session_privileged"]

        existing = (
            "[User]\n"
            "RealName=Ali Veli\n"
            "Language=tr_TR.UTF-8\n"
            "Session=solarui\n"
            "SessionType=wayland\n"
            "Icon=/var/lib/AccountsService/icons/ali\n"
            "SystemAccount=false\n"
            "\n"
            "[InputSource0]\n"
            "xkb=tr\n"
        )
        merged = merge_fn(existing, "plasma", "wayland")
        self.assertIn("RealName=Ali Veli", merged)
        self.assertIn("Language=tr_TR.UTF-8", merged)
        self.assertIn("Icon=/var/lib/AccountsService/icons/ali", merged)
        self.assertNotIn("solarui.png", merged)
        self.assertIn("SystemAccount=false", merged)
        self.assertIn("Session=plasma", merged)
        self.assertIn("SessionType=wayland", merged)
        self.assertIn("XSession=plasma", merged)
        self.assertIn("[InputSource0]\nxkb=tr", merged)

        # Fresh user without existing file gets [User] + default Icon
        fresh = merge_fn("", "gnome", "wayland")
        self.assertIn("[User]\nSession=gnome\nSessionType=wayland\nXSession=gnome\n", fresh)
        self.assertIn("Icon=/usr/share/icons/hicolor/256x256/apps/solarui.png", fresh)

        # Ensure --apply-session dispatches BEFORE importing GTK4/Adwaita
        self.assertLess(src.index('"--apply-session"'), src.index("import gi"))
        self.assertNotIn("cat > {acc_file}", src)
        self.assertNotIn("helper_py =", src)

        # Behavioral test of confined apply_desktop_session_privileged (rejects traversal/symlinks)
        with tempfile.TemporaryDirectory() as tmp:
            acc_dir = Path(tmp) / "users"
            acc_dir.mkdir(parents=True)
            acc = acc_dir / "ali"
            acc.write_text(existing, encoding="utf-8")
            sel = Path(tmp) / "selected-session"
            gdm = Path(tmp) / "custom.conf"
            gdm.write_text("[daemon]\nDefaultSession=solarui.desktop\n", encoding="utf-8")

            with self.assertRaises(ValueError):
                apply_fn("../etc/passwd", "plasma", "wayland", "plasma.desktop", str(acc_dir), str(sel), str(gdm), False)

            sym_user = acc_dir / "symuser"
            sym_user.symlink_to(Path(tmp) / "outside")
            with self.assertRaises(ValueError):
                apply_fn("symuser", "plasma", "wayland", "plasma.desktop", str(acc_dir), str(sel), str(gdm), False)

            apply_fn("ali", "plasma", "wayland", "plasma.desktop", str(acc_dir), str(sel), str(gdm), False)
            acc_after = acc.read_text(encoding="utf-8")
            self.assertIn("RealName=Ali Veli", acc_after)
            self.assertIn("Icon=/var/lib/AccountsService/icons/ali", acc_after)
            self.assertIn("Session=plasma", acc_after)
            self.assertEqual(os.stat(acc).st_mode & 0o777, 0o600)
            self.assertEqual(sel.read_text(encoding="utf-8").strip(), "plasma.desktop")
            self.assertIn("DefaultSession=plasma.desktop", gdm.read_text(encoding="utf-8"))

    # --- B-10: CI workflow choice validation & UID-scoped fallback ---
    def test_b10_release_workflow_pins_target_releasever_choices(self):
        wf = (ROOT / ".github/workflows/release-repo.yml").read_text(encoding="utf-8")
        self.assertIn("type: choice", wf)
        self.assertIn('options:\n          - "45"\n          - "46"', wf)
        self.assertIn("target_releasever == '46' && '46' || '45'", wf)
        self.assertNotIn("fedora:${{ github.event.inputs.target_releasever || '45' }}", wf)

    # --- Anaconda Speedups & Live Finalization Progress ---
    def test_anaconda_speedup_dracut_rescue_disabled_and_tiered_memory_high(self):
        dracut_conf = (OVERLAY / "etc/dracut.conf.d/99-blaze-bere.conf").read_text(encoding="utf-8")
        self.assertIn('dracut_rescue_image="no"', dracut_conf)

        liveinst = (OVERLAY / "usr/bin/liveinst").read_text(encoding="utf-8")
        self.assertIn("MemoryHigh=440M", liveinst)
        self.assertIn("MemoryHigh=1600M", liveinst)
        self.assertIn("-le 2560", liveinst)

        boss_inst = (
            OVERLAY / "usr/lib64/python3.15/site-packages/pyanaconda/modules/boss/installation.py"
        ).read_text(encoding="utf-8")
        ast.parse(boss_inst)
        self.assertIn("progress_cb=self.report_progress", boss_inst)
        self.assertIn("BERE_PROGRESS:", boss_inst)
        self.assertIn("SELinux güvenlik bağlamları uygulanıyor...", boss_inst)

    def test_bere_vault_single_pass_copy_and_sha256_progress(self):
        bere_src = (OVERLAY / "usr/libexec/blazeos-provision-bere-vault").read_text(encoding="utf-8")
        self.assertEqual(
            subprocess.run(["bash", "-n", str(OVERLAY / "usr/libexec/blazeos-provision-bere-vault")]).returncode,
            0,
        )
        m = re.search(r"<<'PYCOPY'\n(.*?)\nPYCOPY", bere_src, re.S)
        self.assertIsNotNone(m, "Embedded PYCOPY single-pass helper missing")
        pycopy_code = m.group(1)

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src_f = root / "src.img"
            dst_f = root / "dst.img"
            sha_f = root / "out.sha256"
            payload = os.urandom(5 * 1024 * 1024 + 12345)  # > 4 MiB chunk boundary
            src_f.write_bytes(payload)
            expected_sha = hashlib.sha256(payload).hexdigest()

            res = subprocess.run(
                ["python3", "-c", pycopy_code, str(src_f), str(dst_f), str(sha_f)],
                capture_output=True,
                text=True,
                check=True,
            )
            self.assertEqual(dst_f.read_bytes(), payload)
            self.assertEqual(sha_f.read_text(encoding="utf-8").strip(), expected_sha)
            self.assertIn("BERE_PROGRESS:100:", res.stdout)


if __name__ == "__main__":
    unittest.main()
