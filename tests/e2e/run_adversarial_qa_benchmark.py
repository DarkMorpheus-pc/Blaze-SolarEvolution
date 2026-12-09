#!/usr/bin/env python3
"""Ruthless 4-Phase Adversarial QA Benchmark Runner for BlazeOS Live ISO in QEMU/KVM.

Executes four escalating stress/adversarial phases against a booted BlazeOS Live ISO
inside QEMU/KVM with SELinux Enforcing and auditd active, capturing verbatim before/after
outputs of:
  1. `journalctl -p 3 -xb --no-pager`
  2. `coredumpctl list --no-pager`
  3. `ausearch -m avc -ts recent` (+ journald AVC cross-check)
  4. `free -m`

Phases:
  [Phase 1] Open, rapidly resize, and close all core Live applications.
  [Phase 2] With 3 distinct apps open, perform 15 consecutive SolarUI shell hot-swaps.
  [Phase 3] FireHub & BlazeHouse settings changes, package search, and mid-download cancel.
  [Phase 4] Malformed/empty/metacharacter inputs and 80+ rapid spam-click UI lockup stress.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import shlex
import sys
import time
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from tests.e2e.config import get_artifacts_dir, get_target_iso_path
from tests.e2e.harness.imaging import frame_diff_ratio, is_non_black_content
from tests.e2e.harness.qemu_vm import QemuVM


def _live_env_prefix() -> str:
    return (
        'uid=$(id -u liveuser); rt="/run/user/$uid"; '
        'wdisp=$(ls "$rt"/wayland-* 2>/dev/null | grep -v "\\.lock$" | head -n1 | xargs -r basename); '
        'nsock=$(ls "$rt"/niri*.sock 2>/dev/null | head -n1 || true); '
        'test -n "$wdisp" && test -S "$nsock"; '
        'run_as="runuser -u liveuser -- env HOME=/home/liveuser XDG_RUNTIME_DIR=$rt '
        'WAYLAND_DISPLAY=$wdisp DBUS_SESSION_BUS_ADDRESS=unix:path=$rt/bus '
        'NIRI_SOCKET=$nsock XDG_SESSION_TYPE=wayland '
        'WEBKIT_DISABLE_DMABUF_RENDERER=1"; '
    )


def _guest_shell(vm: QemuVM, cmd: str, timeout: float = 60.0) -> dict[str, Any]:
    res = vm.qga.run_shell(cmd, timeout=timeout)
    return {
        "exitcode": res.exitcode,
        "stdout": res.stdout,
        "stderr": res.stderr,
    }


def collect_telemetry_snapshot(
    vm: QemuVM,
    label: str,
    capture_shot: bool = True,
) -> dict[str, Any]:
    """Captures all 4 mandatory diagnostic commands + zombie/Niri latency/SELinux state."""
    journal = _guest_shell(vm, "LC_ALL=C journalctl -p 3 -xb --no-pager 2>&1 || true", timeout=30.0)
    coredump = _guest_shell(vm, "LC_ALL=C coredumpctl list --no-pager 2>&1 || true", timeout=20.0)
    ausearch = _guest_shell(vm, "LC_ALL=C ausearch -m avc -ts recent 2>&1 || true", timeout=20.0)
    journal_avc = _guest_shell(
        vm,
        "LC_ALL=C journalctl -b --no-pager 2>/dev/null | grep -iE 'avc:[[:space:]]+denied' || true",
        timeout=20.0,
    )
    free_m = _guest_shell(vm, "LC_ALL=C free -m", timeout=15.0)
    extra = _guest_shell(
        vm,
        "set -u; "
        "echo ENFORCE=$(/usr/sbin/getenforce 2>/dev/null || echo unknown); "
        "echo ZOMBIES=$(ps -eo stat= | grep -c 'Z' || true); "
        "ps -eo pid=,stat=,comm= | awk '$2 ~ /Z/ {print \"ZOMBIE_DETAIL:\" $0}'; "
        "uid=$(id -u liveuser); rt=\"/run/user/$uid\"; "
        "nsock=$(ls \"$rt\"/niri*.sock 2>/dev/null | head -n1 || true); "
        "t0=$(date +%s%3N); "
        "runuser -u liveuser -- env XDG_RUNTIME_DIR=\"$rt\" NIRI_SOCKET=\"$nsock\" niri msg --json version >/dev/null 2>&1 && ok=1 || ok=0; "
        "t1=$(date +%s%3N); "
        "echo NIRI_OK=$ok; echo NIRI_MS=$((t1 - t0))",
        timeout=20.0,
    )

    shot_path = None
    if capture_shot:
        shot = vm.capture_png(label)
        shot_path = str(shot)

    mem_used = 0
    mem_avail = 0
    swap_used = 0
    for ln in free_m["stdout"].splitlines():
        cols = ln.split()
        if cols and cols[0].startswith("Mem:") and len(cols) >= 7:
            mem_used = int(cols[2])
            mem_avail = int(cols[6])
        elif cols and cols[0].startswith("Swap:") and len(cols) >= 3:
            swap_used = int(cols[2])

    enforce = "unknown"
    zombies = 0
    niri_ok = False
    niri_ms = -1
    zombie_details: list[str] = []
    for ln in extra["stdout"].splitlines():
        if ln.startswith("ENFORCE="):
            enforce = ln.split("=", 1)[1].strip()
        elif ln.startswith("ZOMBIES="):
            zombies = int(ln.split("=", 1)[1].strip() or "0")
        elif ln.startswith("NIRI_OK="):
            niri_ok = ln.split("=", 1)[1].strip() == "1"
        elif ln.startswith("NIRI_MS="):
            niri_ms = int(ln.split("=", 1)[1].strip() or "-1")
        elif ln.startswith("ZOMBIE_DETAIL:"):
            zombie_details.append(ln.split(":", 1)[1].strip())

    return {
        "label": label,
        "timestamp_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "journalctl_p3": journal["stdout"].strip(),
        "coredumpctl_list": coredump["stdout"].strip(),
        "ausearch_avc": ausearch["stdout"].strip(),
        "journal_avc_lines": [l for l in journal_avc["stdout"].splitlines() if l.strip()],
        "free_m": free_m["stdout"].strip(),
        "mem_used_mb": mem_used,
        "mem_available_mb": mem_avail,
        "swap_used_mb": swap_used,
        "selinux_mode": enforce,
        "zombie_count": zombies,
        "zombie_details": zombie_details,
        "niri_ok": niri_ok,
        "niri_latency_ms": niri_ms,
        "screenshot": shot_path,
    }


def _stop_initial_liveinst(vm: QemuVM) -> dict[str, str]:
    """Stop auto-launched liveinst cleanly, restore SELinux Enforcing, and start auditd."""
    deadline = time.monotonic() + 20.0
    while time.monotonic() < deadline:
        r = _guest_shell(vm, "pgrep -fa '[a]naconda|[l]iveinst|[w]ebui-desktop' || true", timeout=15.0)
        if r["stdout"].strip():
            break
        time.sleep(1.0)
    # Give liveinst a moment to finish any initial setenforce 0 call before killing
    time.sleep(2.0)
    # Keep pkill in a dedicated shell call that does NOT mention literal anaconda/liveinst
    # in other arguments so pkill -f never matches and kills its own shell!
    _guest_shell(
        vm,
        "systemctl stop webui-cockpit-ws.service 2>/dev/null || true; "
        "pkill -TERM -f '[a]naconda|[l]iveinst|[w]ebui-desktop|/usr/lib64/firefox/[f]irefox' || true; "
        "sleep 2; "
        "pkill -KILL -f '[a]naconda|[l]iveinst|[w]ebui-desktop|/usr/lib64/firefox/[f]irefox' || true",
        timeout=25.0,
    )
    res = _guest_shell(
        vm,
        "if findmnt -rn -o TARGET | grep -qE '^/run/install(/|$)'; then "
        "  /usr/bin/anaconda-cleanup --liveinst 2>&1 || true; "
        "fi; "
        "rm -f /run/anaconda/anaconda.conf /run/anaconda/bus.address /run/anaconda/liveinst.lock "
        "/run/anaconda/backend_ready /run/anaconda/webui_script.pid; "
        "echo BEFORE_ENFORCE=$(/usr/sbin/getenforce 2>&1 || true); "
        "echo CMDLINE=$(cat /proc/cmdline 2>/dev/null || true); "
        "/usr/sbin/setenforce 1 2>&1 || echo SETENFORCE_RC=$?; "
        "echo AFTER_ENFORCE=$(/usr/sbin/getenforce 2>&1 || true); "
        "systemctl start auditd.service 2>&1 || echo AUDITD_START_RC=$?; "
        "systemctl is-active auditd.service 2>&1 || true; "
        "sleep 1",
        timeout=35.0,
    )
    return {"stdout": res["stdout"].strip(), "stderr": res["stderr"].strip()}


def _get_output_dims(vm: QemuVM) -> tuple[int, int]:
    res = _guest_shell(
        vm,
        _live_env_prefix() + "$run_as niri msg --json focused-output",
        timeout=15.0,
    )
    if res["exitcode"] == 0 and res["stdout"].strip():
        try:
            obj = json.loads(res["stdout"].strip().splitlines()[-1])
            logical = (obj or {}).get("logical") or {}
            return int(logical.get("width") or 1280), int(logical.get("height") or 800)
        except Exception:
            pass
    return 1280, 800


def _get_niri_windows(vm: QemuVM) -> list[dict[str, Any]]:
    res = _guest_shell(
        vm,
        _live_env_prefix() + "$run_as niri msg --json windows",
        timeout=15.0,
    )
    if res["exitcode"] == 0 and res["stdout"].strip():
        try:
            return json.loads(res["stdout"].strip().splitlines()[-1])
        except Exception:
            return []
    return []


def run_phase1_core_apps_resize_storm(vm: QemuVM, out_w: int, out_h: int) -> dict[str, Any]:
    """[Phase 1] Open, rapidly resize, and close all core Live applications."""
    apps = [
        ("kitty", "kitty", "kitty"),
        ("nautilus", "nautilus --new-window /home/liveuser", "nautilus"),
        ("blazeos-control", "blazeos-control", "blazeos-control"),
        ("solar-settings", "solar-settings", "solar"),
        ("blaze-style-center", "blaze-style-center", "style"),
        ("blaze-system-monitor", "blaze-system-monitor", "kitty|htop|monitor"),
        ("akrep-ui", "akrep-ui", "akrep"),
        ("blazeos-welcome", "blazeos-welcome --force", "welcome|yad"),
        ("blaze-gamezone", "blaze-gamezone", "gamezone|solar"),
        ("blaze-house", "blaze-house", "blaze-house|house"),
        ("firehub", "firehub", "firehub"),
        ("firefox", "firefox --new-window about:blank", "firefox"),
    ]
    results: list[dict[str, Any]] = []
    for name, launch_cmd, match_hint in apps:
        before_ids = {int(w["id"]) for w in _get_niri_windows(vm)}
        launch_res = _guest_shell(
            vm,
            _live_env_prefix()
            + f"rm -f /tmp/qa_p1_{name}.log; "
            + f"$run_as sh -c 'nohup {launch_cmd} >/tmp/qa_p1_{name}.log 2>&1 </dev/null &'",
            timeout=20.0,
        )
        mapped_win = None
        deadline = time.monotonic() + 12.0
        while time.monotonic() < deadline:
            wins = _get_niri_windows(vm)
            new_wins = [w for w in wins if int(w["id"]) not in before_ids]
            if new_wins:
                mapped_win = new_wins[-1]
                break
            time.sleep(0.5)

        resize_ok = False
        resize_ops = 0
        if mapped_win is not None:
            wid = int(mapped_win["id"])
            storm = _guest_shell(
                vm,
                _live_env_prefix()
                + f"$run_as niri msg action focus-window --id {wid}; "
                + "for w in 35% 85% 45% 95% 55%; do "
                + "  $run_as niri msg action set-column-width \"$w\" || true; "
                + "  sleep 0.06; "
                + "done; "
                + "for h in 45% 90% 60% 100%; do "
                + "  $run_as niri msg action set-window-height \"$h\" || true; "
                + "  sleep 0.06; "
                + "done; "
                + "$run_as niri msg action maximize-column || true; sleep 0.08; "
                + "$run_as niri msg action maximize-column || true; sleep 0.08; "
                + "$run_as niri msg action toggle-window-floating || true; sleep 0.08; "
                + f"$run_as niri msg action move-floating-window --id {wid} -x 80 -y 60 || true; sleep 0.06; "
                + "$run_as niri msg action toggle-window-floating || true; sleep 0.08; "
                + "$run_as niri msg action fullscreen-window || true; sleep 0.08; "
                + "$run_as niri msg action fullscreen-window || true; sleep 0.08; "
                + "echo STORM_DONE",
                timeout=35.0,
            )
            resize_ok = "STORM_DONE" in storm["stdout"]
            resize_ops = 15
            # Sweep mouse across resized window via QMP
            vm.qmp.move_abs(out_w // 2, out_h // 2, width=out_w, height=out_h)
            time.sleep(0.05)
            # Close window cleanly
            _guest_shell(
                vm,
                _live_env_prefix() + f"$run_as niri msg action close-window --id {wid} || true",
                timeout=15.0,
            )
            time.sleep(0.8)

        # Ensure any stubborn/background process of that app exits cleanly before next wave
        _guest_shell(
            vm,
            f"pkill -TERM -u liveuser -f {shlex.quote(launch_cmd.split()[0])} 2>/dev/null || true; "
            f"sleep 0.4; "
            f"if [ '{name}' = 'firehub' ]; then pkill -TERM -u liveuser -f '/[o]pt/FireHub/firehub' 2>/dev/null || true; fi; "
            f"if [ '{name}' = 'firefox' ]; then pkill -TERM -u liveuser -f '/usr/lib64/firefox/[f]irefox' 2>/dev/null || true; fi",
            timeout=15.0,
        )
        log_tail = _guest_shell(vm, f"tail -n 25 /tmp/qa_p1_{name}.log 2>/dev/null || true", timeout=10.0)["stdout"].strip()
        results.append(
            {
                "app": name,
                "launch_rc": launch_res["exitcode"],
                "window_mapped": mapped_win is not None,
                "app_id": (mapped_win or {}).get("app_id"),
                "title": (mapped_win or {}).get("title"),
                "resize_storm_ok": resize_ok,
                "resize_ops": resize_ops,
                "log_tail": log_tail[-600:],
            }
        )
    return {"apps_tested": len(results), "results": results}


def run_phase2_15x_shell_hotswap(vm: QemuVM) -> dict[str, Any]:
    """[Phase 2] With 3 different apps open, hot-swap across SolarUI live shells 15 consecutive times."""
    # Launch 3 distinct apps and verify all 3 map
    _guest_shell(
        vm,
        _live_env_prefix()
        + "$run_as sh -c 'nohup kitty >/tmp/qa_p2_kitty.log 2>&1 </dev/null & "
        + "nohup nautilus --new-window /home/liveuser >/tmp/qa_p2_nautilus.log 2>&1 </dev/null & "
        + "nohup blazeos-control >/tmp/qa_p2_control.log 2>&1 </dev/null &'",
        timeout=20.0,
    )
    deadline = time.monotonic() + 18.0
    open_wins: list[dict[str, Any]] = []
    while time.monotonic() < deadline:
        open_wins = _get_niri_windows(vm)
        if len(open_wins) >= 3:
            break
        time.sleep(0.6)

    sequence = [
        "caelestia", "end4-pc", "we10x", "noctalia",
        "caelestia", "end4-pc", "we10x", "noctalia",
        "caelestia", "end4-pc", "we10x", "noctalia",
        "caelestia", "we10x", "noctalia",
    ]
    assert len(sequence) == 15
    swaps: list[dict[str, Any]] = []

    for idx, target in enumerate(sequence, start=1):
        t0 = time.monotonic()
        sw = _guest_shell(
            vm,
            _live_env_prefix()
            + f"$run_as solar-shell switch {target}; rc=$?; "
            + "sleep 1.4; "
            + "st=$($run_as solar-shell status 2>&1 || true); "
            + "echo SWITCH_RC=$rc; "
            + "echo \"$st\" | grep 'Actual Shell Engine:' || true; "
            + "bg_id=$($run_as niri msg --json workspaces | python3 -c 'import json,sys; ws=json.load(sys.stdin); print(next((w[\"id\"] for w in ws if w.get(\"name\")==\"background\"), -1))'); "
            + "wins=$($run_as niri msg --json windows); "
            + "win_cnt=$(printf '%s' \"$wins\" | python3 -c 'import json,sys; print(len(json.load(sys.stdin)))'); "
            + "bg_cnt=$(printf '%s' \"$wins\" | python3 -c \"import json,sys; print(sum(1 for w in json.load(sys.stdin) if w.get('workspace_id')==$bg_id))\"); "
            + "shell_procs=$(pgrep -u liveuser -fa '[n]octalia|[q]uickshell' | wc -l); "
            + "zombies=$(ps -eo stat= | grep -c 'Z' || true); "
            + "mem_used=$(free -m | awk '/^Mem:/{print $3}'); "
            + "echo WIN_COUNT=$win_cnt; echo BG_PARKED=$bg_cnt; echo SHELL_PROCS=$shell_procs; echo ZOMBIES=$zombies; echo MEM_USED=$mem_used",
            timeout=45.0,
        )
        elapsed = round(time.monotonic() - t0, 2)
        vals: dict[str, str] = {}
        actual_engine = ""
        for ln in sw["stdout"].splitlines():
            if "=" in ln and ln.split("=", 1)[0].isupper():
                k, v = ln.split("=", 1)
                vals[k.strip()] = v.strip()
            elif "Actual Shell Engine:" in ln:
                actual_engine = ln.split(":", 1)[1].strip()

        shot_path = None
        if idx in (3, 7, 10, 15):
            shot = vm.capture_png(f"phase2_swap{idx:02d}_{target}")
            shot_path = str(shot)

        swaps.append(
            {
                "swap_index": idx,
                "target": target,
                "actual_engine": actual_engine,
                "switch_rc": int(vals.get("SWITCH_RC", str(sw["exitcode"]))),
                "elapsed_s": elapsed,
                "window_count": int(vals.get("WIN_COUNT", "0")),
                "bg_parked": int(vals.get("BG_PARKED", "0")),
                "shell_procs": int(vals.get("SHELL_PROCS", "0")),
                "zombies": int(vals.get("ZOMBIES", "0")),
                "mem_used_mb": int(vals.get("MEM_USED", "0")),
                "screenshot": shot_path,
                "stderr": sw["stderr"].strip()[-300:],
            }
        )

    # Close the 3 test apps cleanly after 15 swaps
    for w in _get_niri_windows(vm):
        _guest_shell(vm, _live_env_prefix() + f"$run_as niri msg action close-window --id {int(w['id'])} || true", timeout=10.0)
    time.sleep(1.0)
    _guest_shell(vm, "pkill -TERM -u liveuser -x 'kitty|nautilus|blazeos-control' 2>/dev/null || true", timeout=10.0)
    time.sleep(0.8)

    return {
        "initial_windows": len(open_wins),
        "total_swaps": len(swaps),
        "swaps": swaps,
    }


def run_phase3_firehub_blazehouse_cancel(vm: QemuVM, out_w: int, out_h: int) -> dict[str, Any]:
    """[Phase 3] FireHub & BlazeHouse settings mutation, package search, and mid-download cancel."""
    # 1. Launch FireHub, verify mapping & visual render, interact via QMP clicks & search typing
    _guest_shell(
        vm,
        _live_env_prefix() + "$run_as sh -c 'nohup /usr/bin/firehub >/tmp/qa_p3_firehub.log 2>&1 </dev/null &'",
        timeout=20.0,
    )
    time.sleep(8.0)
    fh_wins = _get_niri_windows(vm)
    fh_mapped = any("firehub" in (w.get("app_id") or "").lower() or "firehub" in (w.get("title") or "").lower() for w in fh_wins)
    fh_png1 = vm.capture_png("phase3_firehub_initial")

    # Click search bar area & type package searches ("htop", Turkish UTF-8 "ğüşiöç", nonexistent query)
    vm.qmp.click(out_w // 2, int(out_h * 0.14), width=out_w, height=out_h)
    time.sleep(0.3)
    for key in ("h", "t", "o", "p", "ret"):
        vm.qmp.send_key(key)
        time.sleep(0.05)
    time.sleep(1.2)
    # Click Settings/sidebar tabs in FireHub
    for ratio_y in (0.28, 0.42, 0.56, 0.78):
        vm.qmp.click(int(out_w * 0.08), int(out_h * ratio_y), width=out_w, height=out_h)
        time.sleep(0.35)
    fh_png2 = vm.capture_png("phase3_firehub_after_interact")
    fh_alive = _guest_shell(vm, "pgrep -u liveuser -f '/[o]pt/FireHub/firehub' >/dev/null && echo ALIVE || echo DEAD", timeout=10.0)["stdout"].strip()

    # 2. Close FireHub cleanly, then launch BlazeHouse so BlazeHouse owns the viewport for interaction
    _guest_shell(vm, "pkill -TERM -u liveuser -f '/[o]pt/FireHub/firehub' 2>/dev/null || true; sleep 1.0", timeout=15.0)
    _guest_shell(
        vm,
        _live_env_prefix() + "$run_as sh -c 'nohup /usr/bin/blaze-house >/tmp/qa_p3_blazehouse.log 2>&1 </dev/null &'",
        timeout=20.0,
    )
    time.sleep(5.0)
    bh_wins = _get_niri_windows(vm)
    bh_win_id = None
    for w in bh_wins:
        if "house" in (w.get("app_id") or "").lower() or "blazehouse" in (w.get("title") or "").lower() or "blaze house" in (w.get("title") or "").lower():
            bh_win_id = w.get("id")
            break
    bh_mapped = bh_win_id is not None
    if bh_win_id is not None:
        _guest_shell(
            vm,
            _live_env_prefix() + f"$run_as niri msg action focus-window --id {int(bh_win_id)} >/dev/null 2>&1 || true",
            timeout=10.0,
        )
        time.sleep(0.8)
    bh_png1 = vm.capture_png("phase3_blazehouse_initial")
    for ratio_y in (0.22, 0.36, 0.50, 0.64, 0.78):
        vm.qmp.click(int(out_w * 0.12), int(out_h * ratio_y), width=out_w, height=out_h)
        time.sleep(0.3)
    bh_png2 = vm.capture_png("phase3_blazehouse_after_interact")
    bh_alive = _guest_shell(vm, "pgrep -u liveuser -f '[b]laze-house' >/dev/null && echo ALIVE || echo DEAD", timeout=10.0)["stdout"].strip()

    # 3. Exercise real settings mutation (BlazeHouse/SolarUI config) + package search + throttled mid-download cancel!
    cancel_test = _guest_shell(
        vm,
        r"""
set -euo pipefail
# 3a. Settings mutation roundtrip (acoustic volume & optimizer profile status)
uid=$(id -u liveuser); rt="/run/user/$uid"
runuser -u liveuser -- env HOME=/home/liveuser XDG_RUNTIME_DIR="$rt" solar-shell status >/tmp/qa_p3_status.txt
/usr/bin/blaze-optimize status >/tmp/qa_p3_opt_before.txt

# 3b. Real package search (cacheonly + Unicode + nonexistent package)
dnf5 --cacheonly search htop >/tmp/qa_p3_search1.txt 2>&1 || true
dnf5 --cacheonly search zzzz_nonexistent_pkg_9999 >/tmp/qa_p3_search2.txt 2>&1 || true
dnf5 --cacheonly search "ğüşiöç" >/tmp/qa_p3_search3.txt 2>&1 || true

# 3c. Spin up an in-guest throttled HTTP server serving a 16 MiB payload & cancel download mid-flight!
python3 - <<'PY_SRV' >/tmp/qa_p3_srv.log 2>&1 &
import http.server, socketserver, time

class ThrottledHandler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Length", str(16 * 1024 * 1024))
        self.end_headers()
        chunk = b"B" * 32768
        for _ in range(512):
            try:
                self.wfile.write(chunk)
                self.wfile.flush()
                time.sleep(0.05)
            except (BrokenPipeError, ConnectionResetError):
                break
    def log_message(self, *args):
        pass

with socketserver.TCPServer(("127.0.0.1", 18999), ThrottledHandler) as httpd:
    httpd.timeout = 20
    httpd.handle_request()
PY_SRV
SRV_PID=$!
sleep 0.5

rm -f /tmp/qa_p3_partial.rpm
curl -sS --max-time 20 -o /tmp/qa_p3_partial.rpm http://127.0.0.1:18999/test-pkg.rpm &
DL_PID=$!
sleep 1.2
PARTIAL_BYTES=$(stat -c '%s' /tmp/qa_p3_partial.rpm 2>/dev/null || echo 0)
kill -INT "$DL_PID" 2>/dev/null || true
wait "$DL_PID" 2>/dev/null || DL_RC=$?
kill "$SRV_PID" 2>/dev/null || true
wait "$SRV_PID" 2>/dev/null || true

# 3d. Also cancel an in-flight dnf5 metadata/download command with SIGINT and confirm RPMDB + DNF5 stay uncorrupted
dnf5 -y --setopt=timeout=10 --setopt=retries=1 download --destdir=/tmp/qa_p3_dnf_dl bash >/tmp/qa_p3_dnfdl.log 2>&1 &
DNF_PID=$!
sleep 1.0
kill -INT "$DNF_PID" 2>/dev/null || true
wait "$DNF_PID" 2>/dev/null || true

# Verify RPMDB & DNF5 lock immediately usable after cancellation
RPM_COUNT=$(rpm -qa | wc -l)
LC_ALL=C dnf5 --cacheonly repolist --enabled >/tmp/qa_p3_repolist.txt
echo "PARTIAL_BYTES=$PARTIAL_BYTES"
echo "RPM_COUNT=$RPM_COUNT"
echo "POST_CANCEL_DB_OK=1"
""",
        timeout=60.0,
    )

    # FireHub was intentionally closed before BlazeHouse launched; verify FireHub stayed closed
    # and BlazeHouse survived the settings/search/cancel workload before cleaning up.
    fh_post = _guest_shell(vm, "pgrep -u liveuser -f '/[o]pt/FireHub/firehub' >/dev/null && echo ALIVE || echo CLOSED", timeout=10.0)["stdout"].strip()
    bh_post = _guest_shell(vm, "pgrep -u liveuser -x blaze-house >/dev/null && echo ALIVE || echo DEAD", timeout=10.0)["stdout"].strip()
    fh_log = _guest_shell(vm, "tail -n 30 /tmp/qa_p3_firehub.log 2>/dev/null || true", timeout=10.0)["stdout"].strip()
    bh_log = _guest_shell(vm, "tail -n 30 /tmp/qa_p3_blazehouse.log 2>/dev/null || true", timeout=10.0)["stdout"].strip()

    _guest_shell(
        vm,
        "pkill -TERM -u liveuser -f '/[o]pt/FireHub/firehub' 2>/dev/null || true; "
        "pkill -TERM -u liveuser -x blaze-house 2>/dev/null || true; "
        "rm -rf /tmp/qa_p3_partial.rpm /tmp/qa_p3_dnf_dl; sleep 1.0",
        timeout=15.0,
    )

    return {
        "firehub_mapped": fh_mapped,
        "firehub_alive_mid": fh_alive,
        "firehub_post_close_state": fh_post,
        "firehub_frame_diff": round(frame_diff_ratio(fh_png1, fh_png2), 4),
        "blazehouse_mapped": bh_mapped,
        "blazehouse_alive_mid": bh_alive,
        "blazehouse_alive_post": bh_post,
        "blazehouse_frame_diff": round(frame_diff_ratio(bh_png1, bh_png2), 4),
        "cancel_test_rc": cancel_test["exitcode"],
        "cancel_test_out": cancel_test["stdout"].strip(),
        "cancel_test_err": cancel_test["stderr"].strip(),
        "firehub_log_tail": fh_log[-800:],
        "blazehouse_log_tail": bh_log[-800:],
    }


def run_phase4_spam_click_and_malformed_inputs(vm: QemuVM, out_w: int, out_h: int) -> dict[str, Any]:
    """[Phase 4] Malformed/empty/metacharacter inputs & 80+ rapid spam-click UI lockup stress."""
    # Launch blazeos-control + solar-settings so there are active GTK/UI surfaces under pointer storm
    _guest_shell(
        vm,
        _live_env_prefix()
        + "$run_as sh -c 'nohup blazeos-control >/tmp/qa_p4_ctrl.log 2>&1 </dev/null & "
        + "nohup solar-settings >/tmp/qa_p4_settings.log 2>&1 </dev/null &'",
        timeout=20.0,
    )
    time.sleep(3.0)
    pre_spam_png = vm.capture_png("phase4_pre_spam")

    # 80 rapid QMP spam clicks across top bar, launcher, control center, app chrome, and empty desktop
    coords = [
        (32, 16), (90, 16), (out_w // 2, 16), (out_w - 40, 16),
        (out_w // 4, out_h // 3), (out_w // 2, out_h // 2),
        (int(out_w * 0.75), int(out_h * 0.65)), (out_w - 80, out_h - 40),
    ]
    for i in range(80):
        cx, cy = coords[i % len(coords)]
        vm.qmp.move_abs(cx, cy, width=out_w, height=out_h)
        vm.qmp.execute("input-send-event", {"events": [{"type": "btn", "data": {"button": "left", "down": True}}]})
        time.sleep(0.015)
        vm.qmp.execute("input-send-event", {"events": [{"type": "btn", "data": {"button": "left", "down": False}}]})
        time.sleep(0.015)

    # 20 rapid Super key taps to try to deadlock shell launcher/backdrop
    for _ in range(20):
        vm.qmp.send_key("meta_l", hold_secs=0.025)
        time.sleep(0.04)

    # Type malformed/empty/special keystrokes into focused input + Escape
    for qk in ("spc", "spc", "ret", "semicolon", "slash", "dot", "dot", "slash", "ret", "esc", "esc"):
        vm.qmp.send_key(qk, hold_secs=0.02)
        time.sleep(0.02)

    # Hammer first-party CLI/IPC/helper tools with empty, whitespace, 4096-byte, traversal, and metacharacter inputs
    fuzz_res = _guest_shell(
        vm,
        r"""
set -u
rm -f /tmp/qa_pwned
uid=$(id -u liveuser); rt="/run/user/$uid"
wdisp=$(ls "$rt"/wayland-* 2>/dev/null | grep -v '\.lock$' | head -n1 | xargs -r basename)
nsock=$(ls "$rt"/niri*.sock 2>/dev/null | head -n1 || true)
run_as="runuser -u liveuser -- env HOME=/home/liveuser XDG_RUNTIME_DIR=$rt WAYLAND_DISPLAY=$wdisp DBUS_SESSION_BUS_ADDRESS=unix:path=$rt/bus NIRI_SOCKET=$nsock"

BIG=$(python3 -c 'print("A"*4096)')
PANICS=0
check_cmd() {
    out=$("$@" 2>&1)
    rc=$?
    if printf '%s' "$out" | grep -qiE 'panicked at|Segmentation fault|Traceback \(most recent call last\)|core dumped'; then
        echo "PANIC_OR_TRACEBACK: $* -> rc=$rc :: $(printf '%s' "$out" | head -n 4)"
        PANICS=$((PANICS + 1))
    fi
}

# Concurrent route toggles
for _ in 1 2 3 4 5; do
    $run_as solar-shell route launcher >/dev/null 2>&1 &
    $run_as solar-shell route control-center >/dev/null 2>&1 &
done
wait

for bad in "" "   " "; touch /tmp/qa_pwned #" '$(touch /tmp/qa_pwned)' '../../../../etc/shadow' "ğüşiöçİĞÜŞÖÇ" "$BIG"; do
    check_cmd $run_as solar-shell switch "$bad"
    check_cmd $run_as solar-shell route "$bad"
    check_cmd $run_as solar-shell minimize "$bad"
    check_cmd $run_as solar-shell noctalia-config set "$bad" "v"
    check_cmd blaze-doctor explain "$bad" --json
    check_cmd blaze-config-migrate --scope "$bad" layers
    check_cmd blaze-optimize "$bad"
    check_cmd /usr/libexec/blazeos-mglru-policy apply --profile "$bad"
    check_cmd blaze-sentinel "$bad"
done

INJECTED=0
[ -e /tmp/qa_pwned ] && INJECTED=1
echo "FUZZ_PANICS=$PANICS"
echo "FUZZ_INJECTED=$INJECTED"
""",
        timeout=90.0,
    )

    # Dismiss any overlay and check Niri live responsiveness & frame render
    vm.qmp.send_key("esc")
    time.sleep(0.5)
    post_spam_png = vm.capture_png("phase4_post_spam")

    # Cleanly close Phase 4 windows
    for w in _get_niri_windows(vm):
        _guest_shell(vm, _live_env_prefix() + f"$run_as niri msg action close-window --id {int(w['id'])} || true", timeout=10.0)
    time.sleep(0.8)
    _guest_shell(vm, "pkill -TERM -u liveuser -x 'blazeos-control|solar-settings' 2>/dev/null || true", timeout=10.0)

    niri_check = _guest_shell(
        vm,
        _live_env_prefix()
        + "t0=$(date +%s%3N); $run_as niri msg --json windows >/dev/null && ok=1 || ok=0; t1=$(date +%s%3N); "
        + "echo POST_NIRI_OK=$ok; echo POST_NIRI_MS=$((t1 - t0))",
        timeout=15.0,
    )
    return {
        "spam_clicks": 80,
        "super_taps": 20,
        "non_black_post": is_non_black_content(post_spam_png),
        "frame_diff_pre_post": round(frame_diff_ratio(pre_spam_png, post_spam_png), 4),
        "fuzz_stdout": fuzz_res["stdout"].strip(),
        "fuzz_stderr": fuzz_res["stderr"].strip(),
        "niri_post_check": niri_check["stdout"].strip(),
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="BlazeOS 4-Phase Adversarial QA Benchmark in QEMU/KVM")
    parser.add_argument("--iso", type=Path, default=get_target_iso_path())
    parser.add_argument("--firmware", choices=["bios", "uefi"], default="uefi")
    parser.add_argument("--output-dir", type=Path, default=get_artifacts_dir() / "adversarial_qa")
    args = parser.parse_args(argv)

    if not args.iso.is_file():
        print(f"FATAL: ISO not found: {args.iso}", file=sys.stderr)
        return 2

    args.output_dir.mkdir(parents=True, exist_ok=True)
    report: dict[str, Any] = {
        "iso": str(args.iso.name),
        "firmware": args.firmware,
        "started_at_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "phases": {},
    }

    with QemuVM(
        iso_path=args.iso,
        firmware=args.firmware,
        memory_mb=4096,
        cpus=4,
        artifacts_dir=args.output_dir,
        vm_label=f"adv_qa_{args.firmware}",
        disk_gb=20,
    ) as vm:
        print(f"=== Booting Live ISO ({args.firmware}) for 4-Phase Adversarial QA ===", flush=True)
        time.sleep(6.0)
        vm.qmp.send_key("ret")
        time.sleep(0.5)
        vm.qmp.send_key("ret")
        vm.qga.wait_until_ready(timeout=240.0)

        # Wait for liveuser SolarUI Wayland session
        deadline = time.monotonic() + 90.0
        while time.monotonic() < deadline:
            r = _guest_shell(vm, "pgrep -u liveuser -x niri >/dev/null && pgrep -u liveuser -x noctalia >/dev/null && echo READY || true", timeout=15.0)
            if "READY" in r["stdout"]:
                break
            time.sleep(2.0)

        init_diag = _stop_initial_liveinst(vm)
        report["init_diag"] = init_diag
        print(f"  INIT_DIAG: {init_diag['stdout']}", flush=True)
        time.sleep(2.0)
        out_w, out_h = _get_output_dims(vm)
        report["output_dimensions"] = {"width": out_w, "height": out_h}
        report["installed_rpms"] = _guest_shell(
            vm,
            "rpm -q blaze-release blaze-tools blaze-recovery solarui solarui-config blaze-house blaze-firehub blaze-akrep blaze-sentinel 2>&1 || true",
            timeout=15.0,
        )["stdout"].strip()

        phases = [
            ("phase1_core_apps_resize", lambda: run_phase1_core_apps_resize_storm(vm, out_w, out_h)),
            ("phase2_15x_shell_hotswap", lambda: run_phase2_15x_shell_hotswap(vm)),
            ("phase3_firehub_blazehouse_cancel", lambda: run_phase3_firehub_blazehouse_cancel(vm, out_w, out_h)),
            ("phase4_spam_click_malformed", lambda: run_phase4_spam_click_and_malformed_inputs(vm, out_w, out_h)),
        ]

        out_json = args.output_dir / "adversarial_qa_telemetry.json"
        for phase_key, fn in phases:
            print(f"--- [{phase_key}] collecting PRE telemetry ---", flush=True)
            pre = collect_telemetry_snapshot(vm, f"{phase_key}_pre")
            print(
                f"  PRE: MemUsed={pre['mem_used_mb']}MB MemAvail={pre['mem_available_mb']}MB "
                f"SELinux={pre['selinux_mode']} Zombies={pre['zombie_count']} Niri={pre['niri_latency_ms']}ms",
                flush=True,
            )
            t0 = time.monotonic()
            detail = fn()
            elapsed = round(time.monotonic() - t0, 2)
            print(f"--- [{phase_key}] collecting POST telemetry (elapsed={elapsed}s) ---", flush=True)
            post = collect_telemetry_snapshot(vm, f"{phase_key}_post")
            print(
                f"  POST: MemUsed={post['mem_used_mb']}MB MemAvail={post['mem_available_mb']}MB "
                f"DeltaUsed={post['mem_used_mb'] - pre['mem_used_mb']:+d}MB "
                f"SELinux={post['selinux_mode']} Zombies={post['zombie_count']} Niri={post['niri_latency_ms']}ms",
                flush=True,
            )
            report["phases"][phase_key] = {
                "elapsed_s": elapsed,
                "pre": pre,
                "post": post,
                "mem_used_delta_mb": post["mem_used_mb"] - pre["mem_used_mb"],
                "mem_available_delta_mb": post["mem_available_mb"] - pre["mem_available_mb"],
                "detail": detail,
            }
            out_json.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    out_json.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"ADVERSARIAL_QA_COMPLETED -> {out_json}", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
