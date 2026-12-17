#!/usr/bin/env python3
"""Unit tests for standalone headless dual-mode blaze-cyber-qemu-bridge."""
from __future__ import annotations

import base64
import importlib.machinery
import importlib.util
import json
import os
from pathlib import Path
import re
import socket
import stat
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from unittest import mock

sys.dont_write_bytecode = True

REPO_ROOT = Path(__file__).resolve().parents[2]
BRIDGE_PATH = REPO_ROOT / "blazeos_custom_apps/usr/libexec/blaze-cyber-qemu-bridge"
SOLARUI_SPEC_PATH = REPO_ROOT / "packaging/specs/solarui.spec"
OWNERSHIP_MANIFEST_PATH = REPO_ROOT / "packaging/ownership-manifest.yaml"
PACKAGES_JSON_PATH = REPO_ROOT / "packaging/packages.json"

EXPECTED_12_PROBE_IDS = (
    "selinux_ps",
    "pam_autologin",
    "suid_sgid",
    "polkit_rules",
    "dbus_system_services",
    "systemd_hardening",
    "open_sockets",
    "rpm_manifest",
    "zombie_procs",
    "berp_grub_state",
    "btrfs_subvols",
    "lynis_summary",
)


def load_bridge_module():
    if not BRIDGE_PATH.is_file():
        raise FileNotFoundError(f"Missing bridge script: {BRIDGE_PATH}")
    loader = importlib.machinery.SourceFileLoader("blaze_cyber_qemu_bridge", str(BRIDGE_PATH))
    spec = importlib.util.spec_from_loader(loader.name, loader)
    assert spec is not None
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


def create_managed_run_dir(tmp_root: Path, suffix: str = "test") -> Path:
    run_dir = tmp_root / f"blaze_cyber_vm_{suffix}"
    run_dir.mkdir(mode=0o700, parents=True, exist_ok=True)
    return run_dir


def write_state_file(run_dir: Path, payload: dict) -> Path:
    state_path = run_dir / "state.json"
    state_path.write_text(json.dumps(payload), encoding="utf-8")
    os.chmod(state_path, 0o600)
    return state_path


class FakeQmpServer:
    """Minimal local AF_UNIX QMP server capturing commands & snapshot lifecycle."""

    def __init__(self, sock_path: Path, fail_loadvm: bool = False) -> None:
        self.sock_path = sock_path
        self.fail_loadvm = fail_loadvm
        self.commands: list[tuple[str, dict | None]] = []
        self.hmp_commands: list[str] = []
        self._srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self._srv.bind(str(sock_path))
        self._srv.listen(4)
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._serve, daemon=True)
        self._thread.start()

    def _serve(self) -> None:
        self._srv.settimeout(0.1)
        while not self._stop.is_set():
            try:
                conn, _ = self._srv.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            with conn:
                conn.sendall(
                    b'{"QMP": {"version": {"qemu": {"major": 11}}, "capabilities": []}}\n'
                )
                buf = b""
                while not self._stop.is_set():
                    try:
                        chunk = conn.recv(4096)
                    except OSError:
                        break
                    if not chunk:
                        break
                    buf += chunk
                    while b"\n" in buf:
                        line, buf = buf.split(b"\n", 1)
                        msg = json.loads(line.decode("utf-8"))
                        op = msg.get("execute", "")
                        args = msg.get("arguments")
                        self.commands.append((op, args))
                        if op == "query-status":
                            conn.sendall(b'{"event": "RESUME"}\n')
                            conn.sendall(
                                b'{"return": {"running": true, "status": "running"}}\n'
                            )
                        elif op == "human-monitor-command":
                            cmd_line = (args or {}).get("command-line", "")
                            self.hmp_commands.append(cmd_line)
                            if cmd_line.startswith("loadvm ") and self.fail_loadvm:
                                conn.sendall(
                                    json.dumps(
                                        {"return": "Error: Snapshot missing\r\n"}
                                    ).encode("utf-8")
                                    + b"\n"
                                )
                            else:
                                conn.sendall(b'{"event": "STOP"}\n')
                                conn.sendall(b'{"event": "RESUME"}\n')
                                conn.sendall(b'{"return": ""}\n')
                        else:
                            conn.sendall(b'{"return": {}}\n')

    def close(self) -> None:
        self._stop.set()
        try:
            self._srv.close()
        except OSError:
            pass
        self._thread.join(timeout=2.0)


class FakeQgaServer:
    """Minimal local AF_UNIX QGA server simulating guest-sync, guest-ping, guest-exec."""

    def __init__(
        self,
        sock_path: Path,
        stdout_bytes: bytes = b"uid=0(root)\n",
        stderr_bytes: bytes = b"",
        exitcode: int = 0,
        fail_exec: bool = False,
    ) -> None:
        self.sock_path = sock_path
        self.stdout_bytes = stdout_bytes
        self.stderr_bytes = stderr_bytes
        self.exitcode = exitcode
        self.fail_exec = fail_exec
        self.exec_calls: list[dict] = []
        self._srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self._srv.bind(str(sock_path))
        self._srv.listen(4)
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._serve, daemon=True)
        self._thread.start()

    def _serve(self) -> None:
        self._srv.settimeout(0.1)
        while not self._stop.is_set():
            try:
                conn, _ = self._srv.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            with conn:
                buf = b""
                polls = 0
                while not self._stop.is_set():
                    try:
                        chunk = conn.recv(4096)
                    except OSError:
                        break
                    if not chunk:
                        break
                    buf += chunk
                    while b"\n" in buf:
                        line, buf = buf.split(b"\n", 1)
                        msg = json.loads(line.decode("utf-8"))
                        op = msg.get("execute", "")
                        args = msg.get("arguments") or {}
                        if op == "guest-sync":
                            # Emit stale junk first to test sync stream filtering
                            conn.sendall(b'{"return": 999999999}\n')
                            conn.sendall(
                                (json.dumps({"return": args["id"]}) + "\n").encode(
                                    "utf-8"
                                )
                            )
                        elif op == "guest-ping":
                            conn.sendall(b'{"return": {}}\n')
                        elif op == "guest-exec":
                            self.exec_calls.append(args)
                            if self.fail_exec:
                                conn.sendall(
                                    b'{"error": {"class": "GenericError", "desc": "simulated exec failure"}}\n'
                                )
                            else:
                                polls = 0
                                conn.sendall(b'{"return": {"pid": 4242}}\n')
                        elif op == "guest-exec-status":
                            polls += 1
                            if polls < 2:
                                conn.sendall(b'{"return": {"exited": false}}\n')
                            else:
                                payload = {
                                    "return": {
                                        "exited": True,
                                        "exitcode": self.exitcode,
                                        "out-data": base64.b64encode(
                                            self.stdout_bytes
                                        ).decode("ascii"),
                                        "err-data": base64.b64encode(
                                            self.stderr_bytes
                                        ).decode("ascii"),
                                    }
                                }
                                conn.sendall(
                                    (json.dumps(payload) + "\n").encode("utf-8")
                                )
                        else:
                            conn.sendall(b'{"return": {}}\n')

    def close(self) -> None:
        self._stop.set()
        try:
            self._srv.close()
        except OSError:
            pass
        self._thread.join(timeout=2.0)


class TestCyberQemuBridgePackagingAndHygiene(unittest.TestCase):
    def test_bridge_exists_is_executable_and_standalone_stdlib_only(self):
        self.assertTrue(BRIDGE_PATH.is_file(), f"Missing {BRIDGE_PATH}")
        self.assertTrue(os.access(BRIDGE_PATH, os.X_OK), "Bridge must be executable")
        src = BRIDGE_PATH.read_text(encoding="utf-8")
        self.assertTrue(src.startswith("#!/usr/bin/env python3"))
        self.assertNotIn("tests.e2e", src)
        self.assertNotIn("tests/e2e", src)
        self.assertEqual(re.findall(r"/home/[A-Za-z0-9._-]+", src), [])
        self.assertEqual(re.findall(r"[\U0001F300-\U0001FAFF\u2600-\u27BF]", src), [])

    def test_rpm_packaging_and_ownership_manifest_register_bridge(self):
        spec_txt = SOLARUI_SPEC_PATH.read_text(encoding="utf-8")
        self.assertIn("/usr/libexec/blaze-cyber-qemu-bridge", spec_txt)

        manifest_txt = OWNERSHIP_MANIFEST_PATH.read_text(encoding="utf-8")
        self.assertIn('prefix: "usr/libexec/blaze-cyber-qemu-bridge"', manifest_txt)

        pkgs = json.loads(PACKAGES_JSON_PATH.read_text(encoding="utf-8"))
        solarui_pkg = next(p for p in pkgs if p["name"] == "solarui")
        self.assertIn("/usr/libexec/blaze-cyber-qemu-bridge", solarui_pkg["files"])


class TestCyberQemuCommandAndDiskSafety(unittest.TestCase):
    def test_live_iso_command_uses_zero_vram_headless_and_offline_nic(self):
        bridge = load_bridge_module()
        with tempfile.TemporaryDirectory(prefix="blaze_bridge_t_") as td:
            tmp_path = Path(td)
            iso = tmp_path / "blaze.iso"
            iso.write_bytes(b"iso")
            cmd = bridge.build_qemu_command(
                mode="live_iso",
                iso_path=iso,
                golden_disk_path=None,
                overlay_path=tmp_path / "scratch.qcow2",
                ovmf_vars_qcow2=tmp_path / "OVMF_VARS.qcow2",
                qmp_sock=tmp_path / "qmp.sock",
                qga_sock=tmp_path / "qga.sock",
                serial_log=tmp_path / "serial.log",
                memory_mb=3072,
                firmware="uefi",
            )
            self.assertEqual(cmd[0], "qemu-system-x86_64")
            self.assertIn("-display", cmd)
            self.assertEqual(cmd[cmd.index("-display") + 1], "none")
            self.assertIn("-vga", cmd)
            self.assertEqual(cmd[cmd.index("-vga") + 1], "virtio")
            self.assertIn("-nic", cmd)
            self.assertEqual(cmd[cmd.index("-nic") + 1], "none")
            self.assertIn("-cdrom", cmd)
            self.assertEqual(cmd[cmd.index("-cdrom") + 1], str(iso))
            self.assertTrue(
                any("format=qcow2" in arg and "OVMF_VARS.qcow2" in arg for arg in cmd)
            )
            self.assertTrue(
                any("if=pflash,format=raw,unit=0" in arg and "readonly=on" in arg for arg in cmd)
            )
            self.assertFalse(
                any(x in arg for arg in cmd for x in ("-virtfs", "-fsdev", "vvfat", ".blaze-signing", ".ssh", ".gnupg"))
            )

    def test_installed_golden_disk_command_mounts_only_cow_overlay_never_golden_disk(self):
        bridge = load_bridge_module()
        with tempfile.TemporaryDirectory(prefix="blaze_bridge_t_") as td:
            tmp_path = Path(td)
            golden = tmp_path / "golden_immutable.qcow2"
            overlay = tmp_path / "overlay.qcow2"
            cmd = bridge.build_qemu_command(
                mode="installed_golden_disk",
                iso_path=None,
                golden_disk_path=golden,
                overlay_path=overlay,
                ovmf_vars_qcow2=tmp_path / "OVMF_VARS.qcow2",
                qmp_sock=tmp_path / "qmp.sock",
                qga_sock=tmp_path / "qga.sock",
                serial_log=tmp_path / "serial.log",
                memory_mb=4096,
                firmware="bios",
            )
            self.assertNotIn("-cdrom", cmd)
            self.assertFalse(any("golden_immutable.qcow2" in arg for arg in cmd))
            self.assertTrue(
                any(f"file={overlay},if=virtio,format=qcow2" in arg for arg in cmd)
            )
            self.assertFalse(any("if=pflash" in arg for arg in cmd))

    def test_memory_and_idle_timeout_bounds_and_validation(self):
        bridge = load_bridge_module()
        self.assertEqual(bridge.clamp_memory_mb(512), 2048)
        self.assertEqual(bridge.clamp_memory_mb(3072), 3072)
        self.assertEqual(bridge.clamp_memory_mb(32768), 8192)
        with self.assertRaises(ValueError):
            bridge.clamp_memory_mb(True)

        self.assertEqual(bridge.clamp_idle_timeout_secs(5), 60)
        self.assertEqual(bridge.clamp_idle_timeout_secs(900), 900)
        self.assertEqual(bridge.clamp_idle_timeout_secs(99999), 3600)
        with self.assertRaises(ValueError):
            bridge.clamp_idle_timeout_secs(False)

    def test_ovmf_vars_conversion_raw_vs_qcow2_and_corrupt_rejection(self):
        bridge = load_bridge_module()
        with tempfile.TemporaryDirectory(prefix="blaze_bridge_ovmf_") as td:
            tmp_path = Path(td)
            raw_vars = tmp_path / "OVMF_VARS.4m.fd"
            raw_vars.write_bytes(b"\x00" * 4096)
            dst_from_raw = tmp_path / "out_from_raw.qcow2"

            with mock.patch.object(subprocess, "run") as m_run:
                m_run.return_value = subprocess.CompletedProcess([], 0, "", "")
                bridge.prepare_ovmf_vars(raw_vars, dst_from_raw, qemu_img_bin="qemu-img")
                m_run.assert_called_once()
                argv = m_run.call_args[0][0]
                self.assertEqual(
                    argv,
                    [
                        "qemu-img",
                        "convert",
                        "-f",
                        "raw",
                        "-O",
                        "qcow2",
                        str(raw_vars),
                        str(dst_from_raw),
                    ],
                )

            qcow2_vars = tmp_path / "OVMF_VARS.qcow2"
            qcow2_payload = b"QFI\xfb" + b"\x00" * 64
            qcow2_vars.write_bytes(qcow2_payload)
            dst_from_qcow2 = tmp_path / "out_from_qcow2.qcow2"
            with mock.patch.object(subprocess, "run") as m_run:
                bridge.prepare_ovmf_vars(qcow2_vars, dst_from_qcow2, qemu_img_bin="qemu-img")
                m_run.assert_not_called()
            self.assertEqual(dst_from_qcow2.read_bytes(), qcow2_payload)

            bad_qcow2 = tmp_path / "corrupt.qcow2"
            bad_qcow2.write_bytes(b"NOT_QCOW2")
            with self.assertRaises(ValueError):
                bridge.prepare_ovmf_vars(bad_qcow2, tmp_path / "out_bad.qcow2", qemu_img_bin="qemu-img")

            with self.assertRaises(FileNotFoundError):
                bridge.prepare_ovmf_vars(tmp_path / "missing.fd", tmp_path / "out_miss.qcow2", qemu_img_bin="qemu-img")

    def test_golden_overlay_fails_before_qemu_when_missing_or_corrupt_and_uses_backing_file(self):
        bridge = load_bridge_module()
        with tempfile.TemporaryDirectory(prefix="blaze_bridge_gold_") as td:
            tmp_path = Path(td)
            with self.assertRaises(FileNotFoundError):
                bridge.prepare_golden_overlay(
                    tmp_path / "nonexistent.qcow2",
                    tmp_path / "overlay.qcow2",
                    qemu_img_bin="qemu-img",
                )

            empty_golden = tmp_path / "empty.qcow2"
            empty_golden.write_bytes(b"")
            with self.assertRaises(ValueError):
                bridge.prepare_golden_overlay(
                    empty_golden,
                    tmp_path / "overlay.qcow2",
                    qemu_img_bin="qemu-img",
                )

            golden = tmp_path / "golden.qcow2"
            golden.write_bytes(b"QFI\xfb" + b"\x00" * 128)
            overlay = tmp_path / "overlay.qcow2"
            with mock.patch.object(subprocess, "run") as m_run:
                m_run.return_value = subprocess.CompletedProcess([], 0, "", "")
                bridge.prepare_golden_overlay(golden, overlay, qemu_img_bin="qemu-img")
                argv = m_run.call_args[0][0]
                self.assertEqual(
                    argv,
                    [
                        "qemu-img",
                        "create",
                        "-f",
                        "qcow2",
                        "-F",
                        "qcow2",
                        "-b",
                        str(golden.resolve()),
                        str(overlay),
                    ],
                )


class TestCyberProbeAndPocAllowlist(unittest.TestCase):
    def test_probe_rejects_arbitrary_command_and_covers_all_12_ids(self):
        bridge = load_bridge_module()
        self.assertEqual(tuple(bridge.TIER1_PROBES.keys()), EXPECTED_12_PROBE_IDS)
        for pid in EXPECTED_12_PROBE_IDS:
            argv = bridge.resolve_tier1_probe_argv(pid)
            self.assertIsNotNone(argv, f"Expected argv for {pid}")
            self.assertIsInstance(argv, list)
            self.assertGreaterEqual(len(argv), 1)

        for bad in (
            "selinux_ps; rm -rf /",
            "selinux_ps && id",
            "SELINUX_PS",
            "../selinux_ps",
            "",
            "arbitrary_cmd",
            None,
        ):
            self.assertIsNone(bridge.resolve_tier1_probe_argv(bad))

    def test_poc_requires_user_approval_size_cap_language_and_timeout_bounds(self):
        bridge = load_bridge_module()
        with self.assertRaises(ValueError):
            bridge.validate_poc_request(
                language="sh", script="id", timeout_secs=10, approved_by_user=False
            )
        with self.assertRaises(ValueError):
            bridge.validate_poc_request(
                language="sh", script="id", timeout_secs=10, approved_by_user=1
            )
        with self.assertRaises(ValueError):
            bridge.validate_poc_request(
                language="sh", script="x" * 9000, timeout_secs=10, approved_by_user=True
            )
        with self.assertRaises(ValueError):
            bridge.validate_poc_request(
                language="bash", script="id", timeout_secs=10, approved_by_user=True
            )
        with self.assertRaises(ValueError):
            bridge.validate_poc_request(
                language="sh", script="id", timeout_secs=0, approved_by_user=True
            )
        with self.assertRaises(ValueError):
            bridge.validate_poc_request(
                language="sh", script="id", timeout_secs=31, approved_by_user=True
            )
        with self.assertRaises(ValueError):
            bridge.validate_poc_request(
                language="python3", script="print(1)\x00", timeout_secs=10, approved_by_user=True
            )

        ok_sh = bridge.validate_poc_request(
            language="sh", script="id", timeout_secs=10, approved_by_user=True
        )
        self.assertEqual(ok_sh["language"], "sh")
        ok_py = bridge.validate_poc_request(
            language="python3", script="print('ok')", timeout_secs=30, approved_by_user=True
        )
        self.assertEqual(ok_py["language"], "python3")


class TestManagedRunDirAndQmpQgaSockets(unittest.TestCase):
    def test_validate_managed_run_dir_rejects_traversal_symlinks_and_unmanaged_paths(self):
        bridge = load_bridge_module()
        with tempfile.TemporaryDirectory(prefix="blaze_bridge_rd_") as td:
            tmp_path = Path(td)
            valid = create_managed_run_dir(tmp_path, "valid1")
            write_state_file(valid, {"version": 1, "state": "stopped"})
            self.assertEqual(bridge.validate_managed_run_dir(str(valid)), valid.resolve())

            unmanaged = tmp_path / "evil_dir"
            unmanaged.mkdir()
            write_state_file(unmanaged, {"version": 1})
            with self.assertRaises(ValueError):
                bridge.validate_managed_run_dir(str(unmanaged))

            with self.assertRaises(ValueError):
                bridge.validate_managed_run_dir("/etc")

            with self.assertRaises(ValueError):
                bridge.validate_managed_run_dir(f"{valid}/../evil_dir")

            sym = tmp_path / "blaze_cyber_vm_sym"
            sym.symlink_to(valid)
            with self.assertRaises(ValueError):
                bridge.validate_managed_run_dir(str(sym))

    def test_qmp_qga_probe_and_poc_always_restore_snapshot_in_finally(self):
        bridge = load_bridge_module()
        with tempfile.TemporaryDirectory(prefix="blaze_bridge_sock_") as td:
            tmp_path = Path(td)
            run_dir = create_managed_run_dir(tmp_path, "sock1")
            qmp_sock = run_dir / "qmp.sock"
            qga_sock = run_dir / "qga.sock"

            # Output > 16 KiB to verify 16 KiB stdout cap
            huge_stdout = ("A" * 20000).encode("utf-8")
            qmp_srv = FakeQmpServer(qmp_sock)
            qga_srv = FakeQgaServer(qga_sock, stdout_bytes=huge_stdout, stderr_bytes=b"warn\n")
            try:
                write_state_file(
                    run_dir,
                    {
                        "version": 1,
                        "run_dir": str(run_dir),
                        "mode": "installed_golden_disk",
                        "firmware": "uefi",
                        "memory_mb": 3072,
                        "idle_timeout_secs": 900,
                        "qemu_pid": os.getpid(),
                        "qmp_sock": str(qmp_sock),
                        "qga_sock": str(qga_sock),
                        "baseline_snapshot": "cyber_clean",
                        "state": "running",
                        "created_ts": time.time(),
                        "last_activity_ts": time.time(),
                    },
                )

                # Test Tier-1 probe via handle_request
                probe_resp = bridge.handle_request(
                    {
                        "action": "probe",
                        "run_dir": str(run_dir),
                        "probe_id": "selinux_ps",
                    }
                )
                self.assertTrue(probe_resp["ok"])
                self.assertEqual(probe_resp["probe_id"], "selinux_ps")
                self.assertLessEqual(len(probe_resp["stdout"].encode("utf-8")), 16384)
                self.assertTrue(probe_resp["stdout_truncated"])
                self.assertEqual(probe_resp["stderr"], "warn\n")

                # Test status with live QMP & QGA
                status_resp = bridge.handle_request(
                    {"action": "status", "run_dir": str(run_dir)}
                )
                self.assertTrue(status_resp["ok"])
                self.assertTrue(status_resp["running"])
                self.assertTrue(status_resp["qmp_connected"])
                self.assertTrue(status_resp["qga_ready"])

                # Test Tier-2 PoC happy path restores cyber_clean
                poc_ok = bridge.handle_request(
                    {
                        "action": "run_approved_poc",
                        "run_dir": str(run_dir),
                        "language": "python3",
                        "script": "print('poc_ran')",
                        "timeout_secs": 5,
                        "approved_by_user": True,
                    }
                )
                self.assertTrue(poc_ok["ok"])
                self.assertTrue(poc_ok["snapshot_restored"])
                self.assertEqual(poc_ok["snapshot_name"], "cyber_clean")
                self.assertIn("loadvm cyber_clean", qmp_srv.hmp_commands)

                # Test explicit snapshot_restore
                qmp_srv.hmp_commands.clear()
                snap_resp = bridge.handle_request(
                    {
                        "action": "snapshot_restore",
                        "run_dir": str(run_dir),
                        "snapshot_name": "cyber_clean",
                    }
                )
                self.assertTrue(snap_resp["ok"])
                self.assertEqual(qmp_srv.hmp_commands, ["loadvm cyber_clean"])

                # Test Tier-2 PoC restores cyber_clean even when guest-exec fails!
                qmp_srv.hmp_commands.clear()
                qga_srv.fail_exec = True
                with self.assertRaises(Exception):
                    bridge.handle_request(
                        {
                            "action": "run_approved_poc",
                            "run_dir": str(run_dir),
                            "language": "sh",
                            "script": "id",
                            "timeout_secs": 5,
                            "approved_by_user": True,
                        }
                    )
                self.assertIn("loadvm cyber_clean", qmp_srv.hmp_commands)
            finally:
                qmp_srv.close()
                qga_srv.close()

    def test_utf8_cap_truncates_on_multibyte_boundary_and_stop_cleans_artifacts(self):
        bridge = load_bridge_module()
        # 5000 Turkish multi-byte characters (~10000 bytes) + 5000 3-byte chars (> 16 KiB)
        raw = ("ğüşiöç" * 1500 + "€" * 3000).encode("utf-8")
        capped, truncated = bridge.cap_utf8_bytes(raw, 16384)
        self.assertTrue(truncated)
        self.assertLessEqual(len(capped.encode("utf-8")), 16384)
        # Re-encoding roundtrip must be strictly valid UTF-8 with no replacement chars
        self.assertNotIn("\ufffd", capped)

        with tempfile.TemporaryDirectory(prefix="blaze_bridge_stop_") as td:
            tmp_path = Path(td)
            run_dir = create_managed_run_dir(tmp_path, "stop1")
            overlay = run_dir / "overlay.qcow2"
            ovmf_vars = run_dir / "OVMF_VARS.qcow2"
            overlay.write_bytes(b"QFI\xfb")
            ovmf_vars.write_bytes(b"QFI\xfb")
            write_state_file(
                run_dir,
                {
                    "version": 1,
                    "run_dir": str(run_dir),
                    "mode": "installed_golden_disk",
                    "firmware": "uefi",
                    "memory_mb": 3072,
                    "idle_timeout_secs": 900,
                    "qemu_pid": None,
                    "watchdog_pid": None,
                    "overlay_path": str(overlay),
                    "ovmf_vars_qcow2": str(ovmf_vars),
                    "state": "running",
                    "created_ts": time.time(),
                    "last_activity_ts": time.time(),
                },
            )
            stop_resp = bridge.handle_request({"action": "stop", "run_dir": str(run_dir)})
            self.assertTrue(stop_resp["ok"])
            self.assertFalse(stop_resp["running"])
            self.assertFalse(overlay.exists())
            self.assertFalse(ovmf_vars.exists())
            state_mode = stat.S_IMODE((run_dir / "state.json").stat().st_mode)
            self.assertEqual(state_mode, 0o600)


class TestCliInvocation(unittest.TestCase):
    def test_cli_capabilities_and_invalid_start_fail_cleanly(self):
        proc = subprocess.run(
            [str(BRIDGE_PATH)],
            input=json.dumps({"action": "capabilities"}) + "\n",
            text=True,
            capture_output=True,
            timeout=10,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        caps = json.loads(proc.stdout)
        self.assertTrue(caps["ok"])
        self.assertEqual(tuple(caps["tier1_probes"]), EXPECTED_12_PROBE_IDS)

        bad_start = subprocess.run(
            [str(BRIDGE_PATH), "--request-json", json.dumps({
                "action": "start",
                "mode": "installed_golden_disk",
                "golden_disk_path": "/nonexistent/path/golden.qcow2",
                "firmware": "uefi",
            })],
            text=True,
            capture_output=True,
            timeout=10,
        )
        self.assertNotEqual(bad_start.returncode, 0)
        err_json = json.loads(bad_start.stdout)
        self.assertFalse(err_json["ok"])
        self.assertIn("error", err_json)


if __name__ == "__main__":
    unittest.main()
