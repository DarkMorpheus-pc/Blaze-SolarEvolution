#!/usr/bin/env python3
"""Unit and regression tests for Sprint 2 Stage 3: service QoS, portal idle exit, and selective MGLRU."""

from __future__ import annotations

import configparser
from importlib.machinery import SourceFileLoader
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import types
import unittest
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parents[2]
OVERLAY = REPO_ROOT / "blazeos_custom_apps"
MGLRU_SCRIPT = OVERLAY / "usr/libexec/blazeos-mglru-policy"
MGLRU_VENDOR_CONF = OVERLAY / "usr/share/blazeos/defaults/qos-mglru.conf"
WALLPAPER_PORTAL = OVERLAY / "usr/libexec/blazeos-wallpaper-portal"
BLAZE_OPTIMIZE = OVERLAY / "usr/bin/blaze-optimize"


def _load_python_script(name: str, path: Path) -> types.ModuleType:
    loader = SourceFileLoader(name, str(path))
    spec = __import__("importlib.util").util.spec_from_loader(name, loader)
    assert spec is not None and spec.loader is not None
    module = __import__("importlib.util").util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


def _read_service_section(path: Path) -> dict[str, str]:
    parser = configparser.ConfigParser(interpolation=None, strict=False)
    parser.optionxform = str  # preserve systemd CamelCase keys
    parser.read(path, encoding="utf-8")
    assert parser.has_section("Service"), f"Missing [Service] in {path}"
    return dict(parser.items("Service"))


class TestSystemdQoSPolicy(unittest.TestCase):
    def test_interactive_user_and_akmods_dropins(self) -> None:
        niri_dropin = OVERLAY / "usr/lib/systemd/user/niri.service.d/10-blaze-qos.conf"
        pipewire_dropin = OVERLAY / "usr/lib/systemd/user/pipewire.service.d/10-blaze-qos.conf"
        wireplumber_dropin = (
            OVERLAY / "usr/lib/systemd/user/wireplumber.service.d/10-blaze-qos.conf"
        )
        akmods_dropin = OVERLAY / "etc/systemd/system/akmods.service.d/20-blaze-qos.conf"

        niri_svc = _read_service_section(niri_dropin)
        self.assertEqual(niri_svc.get("CPUWeight"), "200")
        self.assertEqual(niri_svc.get("IOWeight"), "200")
        self.assertEqual(niri_svc.get("OOMScoreAdjust"), "-500")

        # Keep third-party vendor niri.service free of Blaze QoS edits.
        vendor_niri = (OVERLAY / "usr/lib/systemd/user/niri.service").read_text(
            encoding="utf-8"
        )
        self.assertNotIn("CPUWeight=", vendor_niri)
        self.assertNotIn("OOMScoreAdjust=", vendor_niri)

        pw_svc = _read_service_section(pipewire_dropin)
        self.assertEqual(pw_svc.get("CPUWeight"), "180")
        self.assertEqual(pw_svc.get("IOWeight"), "150")

        wp_svc = _read_service_section(wireplumber_dropin)
        self.assertEqual(wp_svc.get("CPUWeight"), "150")
        self.assertEqual(wp_svc.get("IOWeight"), "150")

        ak_svc = _read_service_section(akmods_dropin)
        self.assertEqual(ak_svc.get("Nice"), "19")
        self.assertEqual(ak_svc.get("CPUWeight"), "20")
        self.assertEqual(ak_svc.get("IOWeight"), "20")

    def test_background_services_avoid_hard_cliffs_and_priority_inversions(self) -> None:
        expected_units = [
            OVERLAY / "etc/systemd/system/blazeos-bere-vault-refresh.service",
            OVERLAY / "usr/lib/systemd/user/blazeos-update-notifier.service",
            OVERLAY / "etc/systemd/system/blaze-optimization.service",
            OVERLAY / "usr/lib/systemd/system/akrepd.service",
            OVERLAY / "usr/lib/systemd/system/akrep-privd.service",
            OVERLAY / "etc/systemd/system/blaze-sentinel.service",
            OVERLAY / "etc/systemd/system/blazeos-nvidia-firstboot.service",
            OVERLAY / "etc/systemd/system/blazeos-desktop-provision.service",
        ]
        for unit in expected_units:
            svc = _read_service_section(unit)
            nice = int(svc["Nice"])
            cpu_weight = int(svc["CPUWeight"])
            io_weight = int(svc["IOWeight"])
            self.assertGreaterEqual(nice, 10, f"Nice too low on {unit}: {nice}")
            self.assertLessEqual(nice, 19, f"Nice above 19 on {unit}: {nice}")
            self.assertGreaterEqual(cpu_weight, 15, f"CPUWeight too low on {unit}")
            self.assertLessEqual(cpu_weight, 30, f"CPUWeight too high on {unit}")
            self.assertGreaterEqual(io_weight, 15, f"IOWeight too low on {unit}")
            self.assertLessEqual(io_weight, 30, f"IOWeight too high on {unit}")
            self.assertNotIn("MemoryMax", svc, f"Hard MemoryMax cliff on {unit}")
            self.assertNotIn("CPUQuota", svc, f"Hard CPUQuota cliff on {unit}")

        sentinel_svc = _read_service_section(
            OVERLAY / "etc/systemd/system/blaze-sentinel.service"
        )
        self.assertEqual(sentinel_svc["Nice"], "19")
        self.assertEqual(sentinel_svc["MemoryHigh"], "64M")

        akrepd_svc = _read_service_section(OVERLAY / "usr/lib/systemd/system/akrepd.service")
        self.assertEqual(akrepd_svc["User"], "akrep")
        self.assertEqual(akrepd_svc["ProtectHome"], "yes")
        self.assertEqual(akrepd_svc["PrivateTmp"], "yes")
        self.assertEqual(akrepd_svc["MemoryHigh"], "96M")


class TestWallpaperPortalIdleExit(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.portal = _load_python_script("blazeos_wallpaper_portal_stage3", WALLPAPER_PORTAL)

    def test_idle_timeout_env_resolution(self) -> None:
        self.assertEqual(self.portal.resolve_idle_timeout_secs({}), 60)
        self.assertEqual(self.portal.resolve_idle_timeout_secs({"BLAZE_PORTAL_IDLE_SECS": "15"}), 15)
        self.assertEqual(self.portal.resolve_idle_timeout_secs({"BLAZE_PORTAL_IDLE_SECS": "0"}), 0)
        self.assertEqual(self.portal.resolve_idle_timeout_secs({"BLAZE_PORTAL_IDLE_SECS": "bad"}), 60)

    def test_idle_exit_controller_tracks_activity_and_inflight(self) -> None:
        clock = [100.0]
        ctrl = self.portal.IdleExitController(timeout_secs=60, now_fn=lambda: clock[0])
        self.assertFalse(ctrl.should_exit())

        clock[0] = 159.9
        self.assertFalse(ctrl.should_exit())

        ctrl.begin_request()
        clock[0] = 250.0
        # Active request must never be terminated by idle timer.
        self.assertFalse(ctrl.should_exit())

        ctrl.end_request()
        self.assertFalse(ctrl.should_exit())

        clock[0] = 309.9
        self.assertFalse(ctrl.should_exit())
        clock[0] = 310.0
        self.assertTrue(ctrl.should_exit())

        ctrl.touch()
        self.assertFalse(ctrl.should_exit())

        disabled = self.portal.IdleExitController(timeout_secs=0, now_fn=lambda: clock[0])
        clock[0] = 9999.0
        self.assertFalse(disabled.should_exit())

    def test_apply_wallpaper_reaps_notify_send(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            img = Path(tmp) / "wall.png"
            img.write_bytes(b"\x89PNG\r\n\x1a\n" + b"\x00" * 32)
            with (
                mock.patch.object(
                    self.portal, "resolve_and_stage_wallpaper", return_value=str(img)
                ),
                mock.patch.object(
                    self.portal.shutil,
                    "which",
                    side_effect=lambda name: f"/usr/bin/{name}",
                ),
                mock.patch.object(self.portal.subprocess, "run") as run_mock,
            ):
                run_mock.side_effect = [
                    subprocess.CompletedProcess(["solar-shell"], 0),
                    subprocess.CompletedProcess(["notify-send"], 0),
                ]
                code = self.portal.apply_wallpaper(img.as_uri())

        self.assertEqual(code, 0)
        self.assertEqual(run_mock.call_count, 2)
        notify_kwargs = run_mock.call_args_list[1].kwargs
        self.assertEqual(notify_kwargs.get("timeout"), 3)
        self.assertEqual(notify_kwargs.get("check"), False)


class TestSelectiveMglruPolicy(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.mglru = _load_python_script("blazeos_mglru_policy_stage3", MGLRU_SCRIPT)

    def _make_sys_root(
        self,
        root: Path,
        ram_mib: int = 32768,
        zram_kb: int = 8388608,
        psi_mem: float | None = 1.5,
        psi_io: float | None = 2.0,
        with_lru_gen: bool = True,
        initial_enabled: str = "0x0000",
        initial_min_ttl: str = "0",
    ) -> None:
        (root / "proc").mkdir(parents=True, exist_ok=True)
        (root / "proc/meminfo").write_text(f"MemTotal:       {ram_mib * 1024} kB\n", encoding="utf-8")
        swaps = "Filename\t\t\t\tType\t\tSize\t\tUsed\t\tPriority\n"
        if zram_kb > 0:
            swaps += f"/dev/zram0                              partition\t{zram_kb}\t\t0\t\t100\n"
        (root / "proc/swaps").write_text(swaps, encoding="utf-8")

        if psi_mem is not None or psi_io is not None:
            (root / "proc/pressure").mkdir(parents=True, exist_ok=True)
            if psi_mem is not None:
                (root / "proc/pressure/memory").write_text(
                    f"some avg10={psi_mem:.2f} avg60=1.00 avg300=0.50 total=100\n",
                    encoding="utf-8",
                )
            if psi_io is not None:
                (root / "proc/pressure/io").write_text(
                    f"some avg10={psi_io:.2f} avg60=1.00 avg300=0.50 total=100\n",
                    encoding="utf-8",
                )

        if with_lru_gen:
            lru_dir = root / "sys/kernel/mm/lru_gen"
            lru_dir.mkdir(parents=True, exist_ok=True)
            (lru_dir / "enabled").write_text(f"{initial_enabled}\n", encoding="utf-8")
            (lru_dir / "min_ttl_ms").write_text(f"{initial_min_ttl}\n", encoding="utf-8")

    def test_layered_config_precedence_and_unsafe_dropin_rejection(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            etc_conf = base / "qos-mglru.conf"
            etc_conf.write_text("[mglru]\nhealthy_min_ttl_ms=1500\n", encoding="utf-8")
            dropin_dir = base / "qos-mglru.conf.d"
            dropin_dir.mkdir()
            (dropin_dir / "10-custom.conf").write_text(
                "[mglru]\nhealthy_min_ttl_ms=2000\n", encoding="utf-8"
            )
            (dropin_dir / "99-bad.conf.rpmnew").write_text(
                "[mglru]\nmode=off\n", encoding="utf-8"
            )
            (dropin_dir / ".hidden.conf").write_text(
                "[mglru]\nmode=off\n", encoding="utf-8"
            )
            sym_target = base / "target.conf"
            sym_target.write_text("[mglru]\nmode=off\n", encoding="utf-8")
            (dropin_dir / "50-link.conf").symlink_to(sym_target)

            cfg, sources = self.mglru.load_layered_config(
                vendor_default=MGLRU_VENDOR_CONF,
                etc_override=etc_conf,
                dropin_dir=dropin_dir,
            )

        self.assertEqual(cfg["mode"], "auto")
        self.assertEqual(cfg["healthy_min_ttl_ms"], 2000)
        self.assertEqual(cfg["sched_ext_policy"], "disabled")
        self.assertEqual(len(sources), 3)

    def test_selective_policy_guards_and_apply(self) -> None:
        cfg, sources = self.mglru.load_layered_config(
            vendor_default=MGLRU_VENDOR_CONF,
            etc_override=Path("/nonexistent-override.conf"),
            dropin_dir=Path("/nonexistent-dropin.d"),
        )

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)

            # 1. Sub-16 GiB OOM guard -> min_ttl_ms = 0
            self._make_sys_root(root / "lowram", ram_mib=8192, zram_kb=4194304)
            sig = self.mglru.probe_system_signals(root / "lowram")
            ev = self.mglru.evaluate_policy(cfg, sig, profile="balanced", config_sources=sources)
            self.assertEqual(ev["target_min_ttl_ms"], 0)
            self.assertEqual(ev["decision_reason"], "ram_below_16gib_oom_guard")

            # 2. >=16 GiB without ZRAM -> min_ttl_ms = 0
            self._make_sys_root(root / "nozram", ram_mib=32768, zram_kb=0)
            sig = self.mglru.probe_system_signals(root / "nozram")
            ev = self.mglru.evaluate_policy(cfg, sig, profile="balanced", config_sources=sources)
            self.assertEqual(ev["target_min_ttl_ms"], 0)
            self.assertEqual(ev["decision_reason"], "zram_inactive_guard")

            # 3. >=16 GiB + ZRAM + active memory PSI -> backoff to 0
            self._make_sys_root(root / "pressure", ram_mib=32768, zram_kb=8388608, psi_mem=22.5)
            sig = self.mglru.probe_system_signals(root / "pressure")
            ev = self.mglru.evaluate_policy(cfg, sig, profile="gaming", config_sources=sources)
            self.assertEqual(ev["target_min_ttl_ms"], 0)
            self.assertEqual(ev["decision_reason"], "psi_memory_pressure_backoff")

            # 4. Powersave profile on healthy machine -> min_ttl_ms = 0
            self._make_sys_root(root / "powersave", ram_mib=32768, zram_kb=8388608, psi_mem=0.5)
            sig = self.mglru.probe_system_signals(root / "powersave")
            ev = self.mglru.evaluate_policy(cfg, sig, profile="powersave", config_sources=sources)
            self.assertEqual(ev["target_min_ttl_ms"], 0)
            self.assertEqual(ev["decision_reason"], "powersave_profile_backoff")

            # 5. Healthy >=16 GiB + ZRAM + calm PSI -> 1000 ms & sysfs apply works
            healthy_root = root / "healthy"
            self._make_sys_root(healthy_root, ram_mib=16384, zram_kb=8388608, psi_mem=1.2, psi_io=3.0)
            sig = self.mglru.probe_system_signals(healthy_root)
            ev = self.mglru.evaluate_policy(cfg, sig, profile="balanced", config_sources=sources)
            self.assertEqual(ev["target_min_ttl_ms"], 1000)
            self.assertEqual(ev["decision_reason"], "healthy_16gib_zram_calm_psi")
            self.assertEqual(ev["scheduler"]["default_scheduler"], "EEVDF")
            self.assertEqual(ev["scheduler"]["sched_ext_policy"], "disabled")

            applied, status = self.mglru.apply_policy(ev, sys_root=healthy_root)
            self.assertTrue(applied)
            self.assertEqual(status, "applied")
            self.assertEqual(
                (healthy_root / "sys/kernel/mm/lru_gen/enabled").read_text().strip(),
                "y",
            )
            self.assertEqual(
                (healthy_root / "sys/kernel/mm/lru_gen/min_ttl_ms").read_text().strip(),
                "1000",
            )

            # 6. Missing lru_gen sysfs degrades cleanly on apply
            nolru_root = root / "nolru"
            self._make_sys_root(nolru_root, with_lru_gen=False)
            applied, status = self.mglru.apply_policy(ev, sys_root=nolru_root)
            self.assertFalse(applied)
            self.assertEqual(status, "lru_gen_unavailable")

            # 7. Root-UID gate cannot be bypassed via path aliases such as /proc/..
            with mock.patch.object(self.mglru.os, "geteuid", return_value=1000):
                applied, status = self.mglru.apply_policy(ev, sys_root=Path("/proc/.."))
            self.assertFalse(applied)
            self.assertEqual(status, "root_required")

    def test_blaze_optimize_cli_status_and_mglru_integration(self) -> None:
        status_proc = subprocess.run(
            ["bash", str(BLAZE_OPTIMIZE), "status"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(status_proc.returncode, 0, status_proc.stderr)
        self.assertIn("default_scheduler=EEVDF", status_proc.stdout)

        mglru_proc = subprocess.run(
            [
                sys.executable,
                str(MGLRU_SCRIPT),
                "status",
                "--json",
                "--vendor-default",
                str(MGLRU_VENDOR_CONF),
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(mglru_proc.returncode, 0, mglru_proc.stderr)
        payload = json.loads(mglru_proc.stdout)
        self.assertEqual(payload["scheduler"]["default_scheduler"], "EEVDF")
        self.assertEqual(payload["scheduler"]["sched_ext_policy"], "disabled")

        bogus_proc = subprocess.run(
            ["bash", str(BLAZE_OPTIMIZE), "--bogus"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(bogus_proc.returncode, 1)


if __name__ == "__main__":
    unittest.main()
