#!/usr/bin/env python3
"""Unit tests for Sprint 1 Stage 8 performance budget evaluation and /proc sampling."""
from __future__ import annotations

from pathlib import Path
import tempfile
import unittest

from tests.reliability.performance_budget import (
    InstalledBudgetThresholds,
    LiveIsoBudgetThresholds,
    collect_installed_sample,
    evaluate_installed_budget,
    evaluate_live_iso_budget,
    parse_mem_available_mb,
    parse_psi_some_avg10,
)


class PerformanceBudgetTests(unittest.TestCase):
    def test_parsers_extract_psi_and_mem_available(self) -> None:
        psi = "some avg10=14.25 avg60=5.10 avg300=1.20 total=123456\nfull avg10=2.00 avg60=1.00 avg300=0.50 total=1000\n"
        self.assertEqual(parse_psi_some_avg10(psi), 14.25)
        mem = "MemTotal:       4000000 kB\nMemFree:         500000 kB\nMemAvailable:   1478656 kB\n"
        self.assertEqual(parse_mem_available_mb(mem), 1444.0)

    def test_installed_budget_pass_and_threshold_violations(self) -> None:
        good = {
            "blaze_idle_cpu_pct": 1.8,
            "blaze_pss_mb": 210.5,
            "blaze_bg_procs": 4,
            "zombie_procs": 0,
            "greeter_boot_secs": 3.4,
            "desktop_ready_secs": 2.1,
            "boot_cpu_psi_avg10": 18.2,
        }
        ok_res = evaluate_installed_budget(good, InstalledBudgetThresholds())
        self.assertTrue(ok_res["passed"], ok_res)
        self.assertEqual(ok_res["violations"], [])

        for field, bad_val in (
            ("zombie_procs", 1),
            ("blaze_idle_cpu_pct", 5.5),
            ("blaze_pss_mb", 610.0),
            ("blaze_bg_procs", 12),
            ("greeter_boot_secs", 13.0),
            ("desktop_ready_secs", 8.5),
            ("boot_cpu_psi_avg10", 36.2),
        ):
            mut = dict(good)
            mut[field] = bad_val
            bad_res = evaluate_installed_budget(mut, InstalledBudgetThresholds())
            self.assertFalse(bad_res["passed"], f"Expected failure on {field}={bad_val}")
            self.assertTrue(any(field in v for v in bad_res["violations"]), bad_res)

    def test_live_iso_budget_pass_and_violations(self) -> None:
        baseline = {
            "peak_firefox_pss_mb": 578.0,
            "min_mem_available_mb": 1444.0,
            "peak_cpu_psi_avg10": 60.42,
            "max_zombie_procs": 0,
        }
        self.assertTrue(evaluate_live_iso_budget(baseline, LiveIsoBudgetThresholds())["passed"])

        too_heavy = dict(baseline, peak_firefox_pss_mb=739.0, min_mem_available_mb=1300.0)
        res = evaluate_live_iso_budget(too_heavy, LiveIsoBudgetThresholds())
        self.assertFalse(res["passed"])
        self.assertEqual(len(res["violations"]), 2)

    def test_collect_installed_sample_reads_synthetic_proc_and_catches_zombie(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            proc = Path(td)
            (proc / "pressure").mkdir()
            (proc / "pressure/cpu").write_text("some avg10=12.50 avg60=1.00 avg300=0.50 total=100\n")
            (proc / "meminfo").write_text("MemAvailable:   2048000 kB\n")

            p1 = proc / "101"
            p1.mkdir()
            (p1 / "comm").write_text("akrepd\n")
            (p1 / "stat").write_text("101 (akrepd) S 1 101 101 0 -1 0\n")
            (p1 / "smaps_rollup").write_text("Pss:               20480 kB\n")

            p2 = proc / "102"
            p2.mkdir()
            (p2 / "comm").write_text("solar-shell\n")
            (p2 / "stat").write_text("102 (solar-shell) Z 100 100 100 0 -1 0\n")
            (p2 / "smaps_rollup").write_text("Pss:                   0 kB\n")

            # Linux truncates /proc/<pid>/comm to 15 bytes; full >15-char daemon name must match via cmdline.
            p3 = proc / "103"
            p3.mkdir()
            (p3 / "comm").write_text("blazeos-update-\n")
            (p3 / "cmdline").write_bytes(b"/usr/bin/blazeos-update-notifier\x00--background\x00")
            (p3 / "stat").write_text("103 (blazeos-update-) S 1 103 103 0 -1 0\n")
            (p3 / "smaps_rollup").write_text("Pss:               10240 kB\n")

            metrics = collect_installed_sample(
                greeter_boot_secs=3.0,
                desktop_ready_secs=2.0,
                proc_root=proc,
            )
            self.assertEqual(metrics["blaze_pss_mb"], 30.0)
            self.assertEqual(metrics["blaze_bg_procs"], 2)
            self.assertEqual(metrics["zombie_procs"], 1)
            self.assertEqual(metrics["boot_cpu_psi_avg10"], 12.5)
            res = evaluate_installed_budget(metrics)
            self.assertFalse(res["passed"])


if __name__ == "__main__":
    unittest.main()
