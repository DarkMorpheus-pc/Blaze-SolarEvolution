#!/usr/bin/env python3
"""Live ISO First-Boot Memory (PSS), CPU PSI, Zombie & Visual Profiler (2 vCPU / 4 GB QEMU).

Promotes the Live ISO profiling harness referenced in `docs/reliability/06-performans-butcesi.md`
into `tests/e2e/profile_live_installer.py` with dual-firmware support (`bios`, `uefi`, `both`),
zero hardcoded workspace or user paths, and optional `--enforce-budget` Release Gate checking.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import sys
import time
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from tests.e2e.config import get_artifacts_dir, get_target_iso_path
from tests.e2e.harness.imaging import is_non_black_content
from tests.e2e.harness.qemu_vm import QemuVM
from tests.reliability.performance_budget import evaluate_live_iso_budget

GUEST_SAMPLE_SCRIPT = r"""
awk '/MemAvailable:/{printf "MEM_AVAIL_MB=%.2f\n",$2/1024.0}' /proc/meminfo
printf "CPU_PSI_LINE=%s\n" "$(head -n 1 /proc/pressure/cpu 2>/dev/null || echo 'some avg10=0.00')"
Z_COUNT=$(ps -eo stat= | grep -c 'Z' || true)
Z_PIDS=$(ps -eo pid=,stat= | awk '$2 ~ /Z/ {print $1}' | paste -sd, - || true)
printf "ZOMBIE_PROCS=%s\n" "${Z_COUNT}"
printf "ZOMBIE_PIDS=%s\n" "${Z_PIDS}"
python3 - <<'PY_PSS'
import glob
groups = {"firefox": 0, "anaconda": 0, "shell": 0}
counts = {"firefox": 0, "anaconda": 0, "shell": 0}
for sp in glob.glob("/proc/[0-9]*"):
    try:
        comm = open(f"{sp}/comm", encoding="utf-8", errors="ignore").read().strip()
        cmd = open(f"{sp}/cmdline", "rb").read().replace(b"\x00", b" ").decode("utf-8", "ignore")
        smaps = open(f"{sp}/smaps_rollup", encoding="utf-8", errors="ignore").read()
    except OSError:
        continue
    pss_kb = 0
    for line in smaps.splitlines():
        if line.startswith("Pss:"):
            pss_kb = int(line.split()[1])
            break
    low = f"{comm} {cmd}".lower()
    if "firefox" in low:
        groups["firefox"] += pss_kb
        counts["firefox"] += 1
    elif "anaconda" in low or "pyanaconda" in low:
        groups["anaconda"] += pss_kb
        counts["anaconda"] += 1
    elif any(k in comm.lower() for k in ("niri", "noctalia", "quickshell", "solar-shell")):
        groups["shell"] += pss_kb
        counts["shell"] += 1
print(
    f"PSS_JSON={{\"firefox_mb\":{round(groups['firefox']/1024.0, 2)},"
    f"\"firefox_procs\":{counts['firefox']},"
    f"\"anaconda_mb\":{round(groups['anaconda']/1024.0, 2)},"
    f"\"shell_mb\":{round(groups['shell']/1024.0, 2)}}}"
)
PY_PSS
"""


def parse_guest_sample(stdout: str) -> dict[str, Any]:
    """Parses one structured Live ISO guest telemetry sample."""
    mem_avail = 0.0
    cpu_psi_avg10 = 0.0
    zombies = 0
    zombie_pids: list[int] = []
    pss_data: dict[str, Any] = {"firefox_mb": 0.0, "firefox_procs": 0, "anaconda_mb": 0.0, "shell_mb": 0.0}
    for line in stdout.splitlines():
        if line.startswith("MEM_AVAIL_MB="):
            mem_avail = float(line.split("=", 1)[1].strip())
        elif line.startswith("CPU_PSI_LINE="):
            for tok in line.split("=", 1)[1].split():
                if tok.startswith("avg10="):
                    cpu_psi_avg10 = float(tok.split("=", 1)[1])
        elif line.startswith("ZOMBIE_PROCS="):
            zombies = int(line.split("=", 1)[1].strip() or "0")
        elif line.startswith("ZOMBIE_PIDS="):
            val = line.split("=", 1)[1].strip()
            zombie_pids = [int(x) for x in val.split(",") if x.strip().isdigit()]
        elif line.startswith("PSS_JSON="):
            pss_data = json.loads(line.split("=", 1)[1].strip())
    return {
        "mem_available_mb": mem_avail,
        "cpu_psi_avg10": cpu_psi_avg10,
        "zombie_procs": zombies,
        "zombie_pids": zombie_pids,
        **pss_data,
    }


def profile_firmware(
    *,
    iso_path: Path,
    firmware: str,
    output_dir: Path,
    samples: int,
    interval_secs: float,
    enforce_budget: bool,
) -> dict[str, Any]:
    """Boots Live ISO in 2 vCPU / 4 GB QEMU under `firmware`, profiles & captures screenshot."""
    output_dir.mkdir(parents=True, exist_ok=True)
    vm = QemuVM(
        iso_path=iso_path,
        firmware=firmware,
        memory_mb=4096,
        cpus=2,
        artifacts_dir=output_dir,
        vm_label=f"live_prof_{firmware}",
    )
    timeline: list[dict[str, Any]] = []
    screenshot = output_dir / f"{firmware}_installer.png"
    try:
        vm.start()
        # Advance bootloader menu cleanly on both BIOS ISOLINUX/GRUB and UEFI GRUB2.
        time.sleep(6.0)
        vm.qmp.send_key("ret")
        time.sleep(0.5)
        vm.qmp.send_key("ret")
        vm.qga.wait_until_ready(timeout=240.0)

        for idx in range(samples):
            res = vm.qga.guest_exec("/bin/bash", ["-lc", GUEST_SAMPLE_SCRIPT], timeout=45.0)
            if res.exitcode != 0:
                raise RuntimeError(f"Guest telemetry sample {idx} failed: {res.stderr}")
            parsed = parse_guest_sample(res.stdout)
            parsed["sample_index"] = idx
            timeline.append(parsed)
            print(
                f"  [{firmware} sample {idx + 1}/{samples}] "
                f"firefox={parsed['firefox_mb']}MB({parsed['firefox_procs']}) "
                f"MemAvail={parsed['mem_available_mb']}MB "
                f"CPU_PSI={parsed['cpu_psi_avg10']} zombies={parsed['zombie_procs']}",
                flush=True,
            )
            if idx + 1 < samples:
                time.sleep(interval_secs)

        vm.capture_png(f"{firmware}_installer")
        if not is_non_black_content(screenshot):
            raise AssertionError(f"Captured Live ISO screendump {screenshot} looks blank/black")
    finally:
        vm.stop()

    persistent_zombies: set[int] = set()
    for prev_s, cur_s in zip(timeline, timeline[1:]):
        persistent_zombies.update(set(prev_s.get("zombie_pids", [])) & set(cur_s.get("zombie_pids", [])))
    settled = timeline[-1]
    leaked_zombie_count = max(len(persistent_zombies), int(settled["zombie_procs"]))

    summary = {
        "firmware": firmware,
        "iso": str(iso_path),
        "peak_firefox_pss_mb": round(max(s["firefox_mb"] for s in timeline), 2),
        "min_mem_available_mb": round(min(s["mem_available_mb"] for s in timeline), 2),
        "peak_cpu_psi_avg10": round(max(s["cpu_psi_avg10"] for s in timeline), 2),
        "max_zombie_procs": leaked_zombie_count,
        "transient_zombie_peak": max(s["zombie_procs"] for s in timeline),
        "settled_firefox_pss_mb": settled["firefox_mb"],
        "settled_mem_available_mb": settled["mem_available_mb"],
        "settled_cpu_psi_avg10": settled["cpu_psi_avg10"],
        "settled_zombie_procs": settled["zombie_procs"],
        "screenshot": str(screenshot),
        "samples": timeline,
    }
    report = evaluate_live_iso_budget(summary)
    (output_dir / f"{firmware}_live_budget.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="BlazeOS Live ISO Dual-Firmware Performance Profiler")
    parser.add_argument("--iso", type=Path, default=get_target_iso_path())
    parser.add_argument("--firmware", choices=["bios", "uefi", "both"], default="both")
    parser.add_argument("--output-dir", type=Path, default=get_artifacts_dir() / "live_profile")
    parser.add_argument("--samples", type=int, default=12)
    parser.add_argument("--interval", type=float, default=7.5)
    parser.add_argument("--enforce-budget", action="store_true")
    args = parser.parse_args(argv)

    if not args.iso.is_file():
        print(f"FATAL: Missing target ISO: {args.iso}", file=sys.stderr)
        return 2

    firmwares = ["bios", "uefi"] if args.firmware == "both" else [args.firmware]
    all_passed = True
    for fw in firmwares:
        print(f"=== Profiling Live ISO ({fw}) on {args.iso.name} ===", flush=True)
        rep = profile_firmware(
            iso_path=args.iso,
            firmware=fw,
            output_dir=args.output_dir,
            samples=args.samples,
            interval_secs=args.interval,
            enforce_budget=args.enforce_budget,
        )
        status = "PASS" if rep["passed"] else f"WARN_VIOLATIONS ({rep['violations']})"
        print(f"LIVE_ISO_{fw.upper()}_BUDGET: {status}", flush=True)
        if not rep["passed"]:
            all_passed = False

    if all_passed:
        print("LIVE_ISO_PROFILE_ALL_PASS", flush=True)
        return 0
    if not args.enforce_budget:
        print("LIVE_ISO_PROFILE_CAPTURED_OK", flush=True)
        return 0
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
