#!/usr/bin/env python3
"""Performance budget evaluator and /proc sampler for BlazeOS Release Gate.

Implements approved thresholds from `docs/reliability/06-performans-butcesi.md`:
  Installed desktop idle budgets:
    - Total Blaze processes idle CPU%: <= 5.0%
    - Total Blaze processes PSS:       <= 550.0 MB
    - Blaze background process count:  <= 10
    - Zombie ('Z') processes:          == 0
    - Greeter (SDDM) boot time:        <= 12.0 s
    - Desktop ready (Niri+Shell):      <= 8.0 s
    - First 120s peak CPU PSI avg10:   <= 35.0
  Live ISO boot budgets (2 vCPU / 4 GB -virgl):
    - Peak Firefox PSS (WebUI):        <= 600.0 MB
    - Min MemAvailable:                >= 1400.0 MB
    - Peak CPU PSI (some avg10):       <= 62.0
    - Zombie ('Z') processes:          == 0
"""
from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
import glob
import json
from pathlib import Path
import subprocess
import sys
from typing import Any

BLAZE_SESSION_PROCESSES = (
    "niri",
    "noctalia",
    "quickshell",
    "quickshell-fedora",
    "solar-shell",
    "solar-session",
    "solar-core",
    "akrepd",
)

BLAZE_BACKGROUND_PROCESSES = (
    "akrepd",
    "solar-core",
    "blaze-sentinel",
    "blazeos-update-notifier",
    "blazeos-bere-vault-refresh",
    "loop-daemon",
    "blazeos-wallpaper-portal",
)


@dataclass(frozen=True)
class InstalledBudgetThresholds:
    max_blaze_idle_cpu_pct: float = 5.0
    max_blaze_pss_mb: float = 550.0
    max_blaze_bg_procs: int = 10
    max_zombie_procs: int = 0
    max_greeter_boot_secs: float = 12.0
    max_desktop_ready_secs: float = 8.0
    max_boot_cpu_psi_avg10: float = 35.0


@dataclass(frozen=True)
class LiveIsoBudgetThresholds:
    max_firefox_pss_mb: float = 600.0
    min_mem_available_mb: float = 1400.0
    max_cpu_psi_avg10: float = 62.0
    max_zombie_procs: int = 0


def parse_psi_some_avg10(psi_text: str) -> float:
    """Extracts the `some avg10=<float>` value from `/proc/pressure/cpu` output."""
    for line in psi_text.splitlines():
        if not line.startswith("some "):
            continue
        for token in line.split():
            if token.startswith("avg10="):
                return float(token.split("=", 1)[1])
    raise ValueError(f"Missing 'some avg10=' field in PSI text: {psi_text!r}")


def parse_mem_available_mb(meminfo_text: str) -> float:
    """Extracts `MemAvailable` in MiB/MB (kB / 1024.0) from `/proc/meminfo`."""
    for line in meminfo_text.splitlines():
        if line.startswith("MemAvailable:"):
            parts = line.split()
            if len(parts) >= 2:
                return round(float(parts[1]) / 1024.0, 2)
    raise ValueError("Missing MemAvailable in /proc/meminfo")


def _read_text(path: Path) -> str:
    return path.read_text(encoding="utf-8", errors="ignore")


def collect_installed_sample(
    *,
    greeter_boot_secs: float,
    desktop_ready_secs: float,
    proc_root: Path = Path("/proc"),
) -> dict[str, Any]:
    """Collects live installed-system /proc PSS, zombie, background proc, and CPU PSI metrics."""
    cpu_psi = 0.0
    cpu_psi_path = proc_root / "pressure/cpu"
    if cpu_psi_path.is_file():
        cpu_psi = parse_psi_some_avg10(_read_text(cpu_psi_path))

    mem_avail_mb = 0.0
    meminfo_path = proc_root / "meminfo"
    if meminfo_path.is_file():
        mem_avail_mb = parse_mem_available_mb(_read_text(meminfo_path))

    blaze_pss_kb = 0
    bg_count = 0
    zombie_count = 0
    for pid_dir_str in glob.glob(str(proc_root / "[0-9]*")):
        pid_dir = Path(pid_dir_str)
        try:
            comm = _read_text(pid_dir / "comm").strip()
            cmdline_raw = (pid_dir / "cmdline").read_bytes() if (pid_dir / "cmdline").is_file() else b""
            cmdline = cmdline_raw.replace(b"\x00", b" ").decode("utf-8", errors="ignore").strip()
            stat_text = _read_text(pid_dir / "stat")
            # Process comm may contain spaces/parens, so find final ')' before state char.
            rparen = stat_text.rfind(")")
            state = stat_text[rparen + 2 : rparen + 3] if rparen != -1 else ""
        except OSError:
            continue

        if state == "Z":
            zombie_count += 1

        # Match against comm + full cmdline because Linux truncates comm to 15 bytes (TASK_COMM_LEN - 1).
        low = f"{comm} {cmdline}".lower()
        is_blaze_bg = any(name in low for name in BLAZE_BACKGROUND_PROCESSES)
        if is_blaze_bg:
            bg_count += 1

        if any(name in low for name in BLAZE_SESSION_PROCESSES) or is_blaze_bg:
            smaps = pid_dir / "smaps_rollup"
            if smaps.is_file():
                try:
                    for line in _read_text(smaps).splitlines():
                        if line.startswith("Pss:"):
                            blaze_pss_kb += int(line.split()[1])
                            break
                except (OSError, ValueError):
                    pass

    # Fallback ps check ensures zombie count never misses non-/proc custom wrappers.
    if proc_root == Path("/proc"):
        ps_out = subprocess.run(
            ["ps", "-eo", "stat=,pcpu=,args="],
            capture_output=True,
            text=True,
            check=False,
        )
        blaze_cpu_pct = 0.0
        ps_zombies = 0
        for line in ps_out.stdout.splitlines():
            cols = line.split(None, 2)
            if len(cols) < 3:
                continue
            st, pcpu_s, cmd_args = cols
            if "Z" in st:
                ps_zombies += 1
            low = cmd_args.lower()
            if any(name in low for name in (*BLAZE_SESSION_PROCESSES, *BLAZE_BACKGROUND_PROCESSES)):
                try:
                    blaze_cpu_pct += float(pcpu_s)
                except ValueError:
                    pass
        zombie_count = max(zombie_count, ps_zombies)
    else:
        blaze_cpu_pct = 0.0

    return {
        "blaze_idle_cpu_pct": round(blaze_cpu_pct, 2),
        "blaze_pss_mb": round(blaze_pss_kb / 1024.0, 2),
        "blaze_bg_procs": bg_count,
        "zombie_procs": zombie_count,
        "greeter_boot_secs": round(greeter_boot_secs, 2),
        "desktop_ready_secs": round(desktop_ready_secs, 2),
        "boot_cpu_psi_avg10": round(cpu_psi, 2),
        "mem_available_mb": round(mem_avail_mb, 2),
    }


def evaluate_installed_budget(
    metrics: dict[str, Any],
    thresholds: InstalledBudgetThresholds = InstalledBudgetThresholds(),
) -> dict[str, Any]:
    """Evaluates measured installed-desktop metrics against Sprint 1 release budgets."""
    checks = [
        ("blaze_idle_cpu_pct", float(metrics["blaze_idle_cpu_pct"]), "<=", thresholds.max_blaze_idle_cpu_pct),
        ("blaze_pss_mb", float(metrics["blaze_pss_mb"]), "<=", thresholds.max_blaze_pss_mb),
        ("blaze_bg_procs", float(metrics["blaze_bg_procs"]), "<=", float(thresholds.max_blaze_bg_procs)),
        ("zombie_procs", float(metrics["zombie_procs"]), "<=", float(thresholds.max_zombie_procs)),
        ("greeter_boot_secs", float(metrics["greeter_boot_secs"]), "<=", thresholds.max_greeter_boot_secs),
        ("desktop_ready_secs", float(metrics["desktop_ready_secs"]), "<=", thresholds.max_desktop_ready_secs),
        ("boot_cpu_psi_avg10", float(metrics["boot_cpu_psi_avg10"]), "<=", thresholds.max_boot_cpu_psi_avg10),
    ]
    violations: list[str] = []
    for key, actual, op, limit in checks:
        ok = actual <= limit if op == "<=" else actual >= limit
        if not ok:
            violations.append(f"{key}: actual={actual} violates {op} {limit}")
    return {
        "mode": "installed",
        "passed": not violations,
        "violations": violations,
        "thresholds": asdict(thresholds),
        "metrics": metrics,
    }


def evaluate_live_iso_budget(
    metrics: dict[str, Any],
    thresholds: LiveIsoBudgetThresholds = LiveIsoBudgetThresholds(),
) -> dict[str, Any]:
    """Evaluates measured Live ISO installer metrics against Sprint 1 release budgets."""
    checks = [
        ("peak_firefox_pss_mb", float(metrics["peak_firefox_pss_mb"]), "<=", thresholds.max_firefox_pss_mb),
        ("min_mem_available_mb", float(metrics["min_mem_available_mb"]), ">=", thresholds.min_mem_available_mb),
        ("peak_cpu_psi_avg10", float(metrics["peak_cpu_psi_avg10"]), "<=", thresholds.max_cpu_psi_avg10),
        ("max_zombie_procs", float(metrics["max_zombie_procs"]), "<=", float(thresholds.max_zombie_procs)),
    ]
    violations: list[str] = []
    for key, actual, op, limit in checks:
        ok = actual <= limit if op == "<=" else actual >= limit
        if not ok:
            violations.append(f"{key}: actual={actual} violates {op} {limit}")
    return {
        "mode": "live_iso",
        "passed": not violations,
        "violations": violations,
        "thresholds": asdict(thresholds),
        "metrics": metrics,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="BlazeOS Sprint 1 Performance Budget Gate")
    parser.add_argument("--mode", choices=["installed-guest-probe", "eval-live-json"], required=True)
    parser.add_argument("--greeter-secs", type=float, default=0.0)
    parser.add_argument("--desktop-secs", type=float, default=0.0)
    parser.add_argument("--input-json", type=Path, default=None)
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args(argv)

    if args.mode == "installed-guest-probe":
        sample = collect_installed_sample(
            greeter_boot_secs=args.greeter_secs,
            desktop_ready_secs=args.desktop_secs,
        )
        res = evaluate_installed_budget(sample)
    else:
        if not args.input_json or not args.input_json.is_file():
            raise SystemExit(f"Missing --input-json: {args.input_json}")
        data = json.loads(args.input_json.read_text(encoding="utf-8"))
        res = evaluate_live_iso_budget(data)

    if args.json:
        print(json.dumps(res, indent=2))
    else:
        status = "PASS" if res["passed"] else "FAIL"
        print(f"[BUDGET] mode={res['mode']} status={status} violations={res['violations']}")
    return 0 if res["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
