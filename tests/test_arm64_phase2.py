"""Unit and integration tests for BlazeOS ARM64 Phase 2 packaging, staging, CI, and ISO pipeline.

Exercises real scripts, rpmspec parsing, embedded build_f45_final.sh Python gates,
tar.zst artifact staging, symlink preservation, and ELF64 LE e_machine contamination
gates inside isolated temporary directories without mutating host or repository state.
"""
from __future__ import annotations

import json
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import unittest
import yaml

ROOT = Path(__file__).resolve().parents[1]
SPECS_DIR = ROOT / "packaging/specs"
SCRIPTS = ROOT / "scripts"

CAELESTIA_LIB_NAMES = (
    "libcaelestia-blobs.so",
    "libcaelestia-components.so",
    "libcaelestia-config.so",
    "libcaelestia-core.so",
    "libcaelestia-i18n.so",
    "libcaelestia-images.so",
    "libcaelestia-models.so",
    "libcaelestia-multimedia.so",
    "libcaelestia-services.so",
    "libcaelestia-settings.so",
    "libcaelestia-shaders.so",
    "libcaelestia-state.so",
)

SOLAR_SHELL_MULTICALL_SYMLINKS = (
    "usr/bin/blaze-ai-motion",
    "usr/bin/blaze-firebond-gui",
    "usr/bin/blaze-gamezone",
    "usr/bin/blaze-installer",
    "usr/bin/blaze-bsm",
    "usr/bin/blaze-bsm-fullscreen",
    "usr/bin/bsm-compositor",
    "usr/bin/solar-omnibar",
)


def _make_minimal_elf_header(
    e_machine: int,
    *,
    ei_class: int = 2,
    ei_data: int = 1,
) -> bytes:
    hdr = bytearray(64)
    hdr[0:4] = b"\x7fELF"
    hdr[4] = ei_class  # 2 = ELFCLASS64, 1 = ELFCLASS32
    hdr[5] = ei_data   # 1 = ELFDATA2LSB, 2 = ELFDATA2MSB
    hdr[6] = 1         # EV_CURRENT
    endian = "<" if ei_data == 1 else ">"
    struct.pack_into(endian + "H", hdr, 16, 3)          # ET_DYN
    struct.pack_into(endian + "H", hdr, 18, e_machine)  # 62 = x86_64, 183 = aarch64
    struct.pack_into(endian + "I", hdr, 20, 1)
    return bytes(hdr)


def _read_elf_info(path: Path) -> tuple[int, int, int] | None:
    if path.is_symlink() or not path.is_file():
        return None
    hdr = path.read_bytes()[:20]
    if len(hdr) < 20 or hdr[:4] != b"\x7fELF":
        return None
    endian = "<" if hdr[5] == 1 else ">"
    return (hdr[4], hdr[5], struct.unpack(endian + "H", hdr[18:20])[0])


def _extract_heredoc(src: str, marker: str) -> str:
    m = re.search(
        rf"<<'{re.escape(marker)}'[^\n]*\n(.*?)\n{re.escape(marker)}(?:\n|$)",
        src,
        re.DOTALL,
    )
    if not m:
        raise AssertionError(f"Could not find heredoc <<'{marker}' in source")
    return m.group(1)


class Arm64Phase2Tests(unittest.TestCase):
    def test_all_rpm_specs_parse_for_x86_64_and_aarch64(self) -> None:
        self.assertIsNotNone(shutil.which("rpmspec"), "rpmspec is required to validate specs")
        specs = sorted(SPECS_DIR.glob("*.spec"))
        self.assertGreaterEqual(len(specs), 17)

        aarch64_ok = 0
        x86_only = []
        for spec in specs:
            r_x86 = subprocess.run(
                ["rpmspec", "-P", "--target", "x86_64-linux", str(spec)],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            self.assertEqual(r_x86.returncode, 0, f"x86_64 rpmspec failed for {spec.name}: {r_x86.stderr}")

            txt = spec.read_text(encoding="utf-8")
            if any(line.strip() in ("ExclusiveArch:  x86_64", "ExclusiveArch: x86_64") for line in txt.splitlines()):
                x86_only.append(spec.name)
                continue

            r_arm = subprocess.run(
                ["rpmspec", "-P", "--target", "aarch64-linux", str(spec)],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            self.assertEqual(r_arm.returncode, 0, f"aarch64 rpmspec failed for {spec.name}: {r_arm.stderr}")
            aarch64_ok += 1

        self.assertEqual(x86_only, ["blaze-firehub.spec"])
        self.assertGreaterEqual(aarch64_ok, 16)

    def test_stage_arm64_overlay_purges_foreign_elfs_symlinks_archives_and_guards(self) -> None:
        elf_x86 = _make_minimal_elf_header(62)
        elf_arm = _make_minimal_elf_header(183)
        elf_arm_be = _make_minimal_elf_header(183, ei_data=2)
        elf_32 = _make_minimal_elf_header(183, ei_class=1)

        with tempfile.TemporaryDirectory(prefix="blaze-stage-arm64-") as td:
            base = Path(td)
            src = base / "src_overlay"
            out = base / "out_overlay"
            solar_bins = base / "solar_bins"
            shells_tree = base / "shells_tree"
            shells_tar = base / "aarch64-shells.tar.zst"
            extra_root = base / "extra_root"

            # Populate synthetic shared overlay with mixed scripts + x86_64 ELFs + legacy wrappers
            (src / "usr/bin").mkdir(parents=True)
            (src / "usr/lib64/plymouth").mkdir(parents=True)
            (src / "opt/FireHub").mkdir(parents=True)
            (src / "etc/solarui").mkdir(parents=True)
            (src / "usr/bin/solar-shell").write_bytes(elf_x86 + b"X86-SOLAR")
            (src / "usr/bin/niri").write_bytes(elf_x86 + b"X86-NIRI")
            (src / "usr/bin/stale-x86-tool").write_bytes(elf_x86 + b"X86-STALE")
            (src / "usr/bin/quickshell").write_text("#!/bin/sh\nexec /usr/bin/quickshell.bin\n", encoding="utf-8")
            (src / "usr/bin/quickshell.bin").write_bytes(elf_x86 + b"X86-QS")
            (src / "usr/bin/qs").symlink_to("quickshell")
            (src / "usr/lib64/plymouth/script.so").write_bytes(elf_x86 + b"X86-PLY")
            (src / "usr/lib64/libfake-x86.so.1.0.0").write_bytes(elf_x86 + b"X86-LIB")
            (src / "usr/lib64/libfake-x86.so.1").symlink_to("libfake-x86.so.1.0.0")
            (src / "usr/lib64/libfake-x86.so").symlink_to("libfake-x86.so.1")
            (src / "usr/lib64/libguest-abs.so.1").symlink_to("/usr/lib64/guest-only-nonexistent-on-host.so")
            (src / "usr/lib64/libguest-abs.so").symlink_to("libguest-abs.so.1")
            (src / "usr/lib64/libescape.so").symlink_to("../../../../etc/passwd")
            (src / "opt/FireHub/firehub").write_bytes(elf_x86 + b"X86-ELECTRON")
            (src / "usr/bin/blaze-shared-script").write_text("#!/bin/sh\necho ok\n", encoding="utf-8")
            (src / "etc/solarui/niri.kdl").write_text("// shared config\n", encoding="utf-8")

            # Native aarch64 solarui artifacts
            solar_bins.mkdir()
            (solar_bins / "solar-shell").write_bytes(elf_arm + b"ARM64-SOLAR")
            (solar_bins / "blaze-sentinel").write_bytes(elf_arm + b"ARM64-SENTINEL")
            niri_arm = base / "niri-arm64"
            niri_arm.write_bytes(elf_arm + b"ARM64-NIRI")

            # Native aarch64 shells tree packed into .tar.zst (with root SHA256SUMS that must NOT leak)
            (shells_tree / "usr/bin").mkdir(parents=True)
            (shells_tree / "usr/lib64/quickshell/qml/Caelestia/lib").mkdir(parents=True)
            (shells_tree / "usr/lib64/qt6/qml/M3Shapes").mkdir(parents=True)
            (shells_tree / "SHA256SUMS").write_text("deadbeef  usr/bin/noctalia\n", encoding="utf-8")
            (shells_tree / "usr/bin/noctalia").write_bytes(elf_arm + b"ARM64-NOCTALIA")
            (shells_tree / "usr/lib64/quickshell/libcava.so.1.0.0").write_bytes(elf_arm + b"ARM64-CAVA")
            (shells_tree / "usr/lib64/qt6/qml/M3Shapes/libm3shapes.so").write_bytes(elf_arm + b"ARM64-M3")
            for lib_name in CAELESTIA_LIB_NAMES:
                (shells_tree / "usr/lib64/quickshell/qml/Caelestia/lib" / lib_name).write_bytes(
                    elf_arm + lib_name.encode()
                )
            subprocess.run(
                ["tar", "--zstd", "-cf", str(shells_tar), "-C", str(shells_tree), "."],
                check=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )

            # Extra aarch64 root packed as .tar.zst (e.g. sister apps: blaze-house)
            (extra_root / "usr/bin").mkdir(parents=True)
            (extra_root / "SHA256SUMS").write_text("deadbeef  usr/bin/blaze-house\n", encoding="utf-8")
            (extra_root / "usr/bin/blaze-house").write_bytes(elf_arm + b"ARM64-HOUSE")
            extra_tar = base / "aarch64-sister-apps.tar.zst"
            subprocess.run(
                ["tar", "--zstd", "-cf", str(extra_tar), "-C", str(extra_root), "."],
                check=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )

            res = subprocess.run(
                [
                    "bash",
                    str(SCRIPTS / "stage-arm64-overlay.sh"),
                    "--src", str(src),
                    "--out", str(out),
                    "--solarui-bins", str(solar_bins),
                    "--niri-bin", str(niri_arm),
                    "--shells-dir", str(shells_tar),
                    "--extra-root", str(extra_tar),
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                check=True,
            )
            self.assertIn("ARM64_OVERLAY_STAGED", res.stdout)

            # Shared configs/scripts preserved; x86 ELFs, FireHub, plymouth script, legacy quickshell wrappers, and root SHA256SUMS absent
            self.assertEqual((out / "etc/solarui/niri.kdl").read_text(encoding="utf-8"), "// shared config\n")
            self.assertTrue((out / "usr/bin/blaze-shared-script").is_file())
            self.assertFalse((out / "opt/FireHub").exists())
            self.assertFalse((out / "usr/lib64/plymouth/script.so").exists())
            self.assertFalse((out / "usr/lib64/libfake-x86.so.1.0.0").exists())
            self.assertFalse((out / "usr/lib64/libfake-x86.so.1").is_symlink() or (out / "usr/lib64/libfake-x86.so.1").exists())
            self.assertFalse((out / "usr/lib64/libfake-x86.so").is_symlink() or (out / "usr/lib64/libfake-x86.so").exists())
            self.assertFalse((out / "usr/lib64/libescape.so").is_symlink() or (out / "usr/lib64/libescape.so").exists())
            self.assertTrue((out / "usr/lib64/libguest-abs.so.1").is_symlink())
            self.assertTrue((out / "usr/lib64/libguest-abs.so").is_symlink())
            self.assertEqual((out / "usr/lib64/libguest-abs.so").readlink(), Path("libguest-abs.so.1"))
            self.assertFalse((out / "usr/bin/stale-x86-tool").exists())
            self.assertFalse((out / "usr/bin/quickshell").exists())
            self.assertFalse((out / "usr/bin/quickshell.bin").exists())
            self.assertFalse((out / "usr/bin/qs").is_symlink() or (out / "usr/bin/qs").exists())
            self.assertFalse((out / "SHA256SUMS").exists())

            # ARM64 SCMI cpufreq module-load config injected
            self.assertIn(
                "scmi-cpufreq",
                (out / "etc/modules-load.d/blazeos-arm64-cpufreq.conf").read_text(encoding="utf-8"),
            )

            # All 8 solar-shell multi-call symlinks recreated
            for rel_link in SOLAR_SHELL_MULTICALL_SYMLINKS:
                p = out / rel_link
                self.assertTrue(p.is_symlink(), f"{rel_link} must be symlink")
                self.assertEqual(p.readlink(), Path("solar-shell"))

            # All 12 Caelestia symlinks + libcaelestia-i18n.so + libcava.so.1 recreated
            for lib_name in CAELESTIA_LIB_NAMES:
                link_p = out / "usr/lib64/quickshell" / lib_name
                self.assertTrue(link_p.is_symlink(), f"Missing Caelestia symlink {lib_name}")
                self.assertEqual(link_p.readlink(), Path(f"qml/Caelestia/lib/{lib_name}"))
            self.assertEqual(
                (out / "usr/lib64/libcaelestia-i18n.so").readlink(),
                Path("quickshell/qml/Caelestia/lib/libcaelestia-i18n.so"),
            )
            self.assertEqual(
                (out / "usr/lib64/quickshell/libcava.so.1").readlink(),
                Path("libcava.so.1.0.0"),
            )

            # Native aarch64 ELFs installed and verified
            for rel in (
                "usr/bin/solar-shell",
                "usr/bin/solar-settings",
                "usr/bin/blaze-sentinel",
                "usr/bin/niri",
                "usr/bin/noctalia",
                "usr/bin/blaze-house",
                "usr/lib64/quickshell/libcava.so.1.0.0",
                "usr/lib64/qt6/qml/M3Shapes/libm3shapes.so",
            ):
                self.assertEqual(_read_elf_info(out / rel), (2, 1, 183), f"{rel} must be ELF64 LE EM_AARCH64")

            manifest = json.loads((out / ".blaze-arm64-stage-manifest.json").read_text(encoding="utf-8"))
            self.assertEqual(manifest["arch"], "aarch64")
            self.assertEqual(manifest["purged_foreign_elf_count"], 4)
            self.assertEqual(manifest["pruned_dangling_lib_symlinks"], 3)
            self.assertEqual(manifest["total_aarch64_elf_count"], 8 + len(CAELESTIA_LIB_NAMES))

            # Relative --out and symlinked-parent --out must canonicalize cleanly and keep valid symlinks
            sym_parent_real = base / "sym_parent_real"
            sym_parent_real.mkdir()
            sym_parent_link = base / "sym_parent_link"
            sym_parent_link.symlink_to(sym_parent_real)
            r_rel = subprocess.run(
                [
                    "bash", str(SCRIPTS / "stage-arm64-overlay.sh"),
                    "--src", str(src),
                    "--out", "sym_parent_link/rel_staged_out",
                    "--shells-dir", str(shells_tar),
                ],
                cwd=str(base),
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True,
            )
            self.assertIn("ARM64_OVERLAY_STAGED", r_rel.stdout)
            rel_out = sym_parent_real / "rel_staged_out"
            self.assertTrue((rel_out / "usr/lib64/quickshell/libcava.so.1").is_symlink())
            self.assertTrue((rel_out / "usr/lib64/libguest-abs.so").is_symlink())
            self.assertFalse((rel_out / "usr/lib64/libescape.so").is_symlink())

            # Fail-closed foreign/invalid ELF checks across ALL 4 input paths!
            bad_cases = [
                ("niri_x86", ["--niri-bin", str(base / "bad_niri")], base / "bad_niri", elf_x86),
                ("niri_be", ["--niri-bin", str(base / "bad_niri_be")], base / "bad_niri_be", elf_arm_be),
                ("niri_32", ["--niri-bin", str(base / "bad_niri_32")], base / "bad_niri_32", elf_32),
            ]
            for name, extra_args, path_to_write, payload in bad_cases:
                path_to_write.write_bytes(payload)
                r = subprocess.run(
                    ["bash", str(SCRIPTS / "stage-arm64-overlay.sh"), "--src", str(src), "--out", str(base / f"bad_{name}"), *extra_args],
                    stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                )
                self.assertNotEqual(r.returncode, 0, f"{name} must fail closed")

            # Foreign ELF in --solarui-bins
            bad_sb = base / "bad_solarui_bins"
            bad_sb.mkdir()
            (bad_sb / "solar-shell").write_bytes(elf_x86)
            r_sb = subprocess.run(
                ["bash", str(SCRIPTS / "stage-arm64-overlay.sh"), "--src", str(src), "--out", str(base / "out_bad_sb"), "--solarui-bins", str(bad_sb)],
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
            )
            self.assertNotEqual(r_sb.returncode, 0)

            # Foreign ELF in --shells-dir (directory)
            bad_sh = base / "bad_shells_dir"
            (bad_sh / "usr/bin").mkdir(parents=True)
            (bad_sh / "usr/bin/noctalia").write_bytes(elf_x86)
            r_sh = subprocess.run(
                ["bash", str(SCRIPTS / "stage-arm64-overlay.sh"), "--src", str(src), "--out", str(base / "out_bad_sh"), "--shells-dir", str(bad_sh)],
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
            )
            self.assertNotEqual(r_sh.returncode, 0)

            # Foreign ELF in --extra-root
            bad_ex = base / "bad_extra_root"
            (bad_ex / "usr/bin").mkdir(parents=True)
            (bad_ex / "usr/bin/blaze-house").write_bytes(elf_x86)
            r_ex = subprocess.run(
                ["bash", str(SCRIPTS / "stage-arm64-overlay.sh"), "--src", str(src), "--out", str(base / "out_bad_ex"), "--extra-root", str(bad_ex)],
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
            )
            self.assertNotEqual(r_ex.returncode, 0)

            # Fail-closed --out overlap guards: equal, descendant ($src/sub), ancestor ($base), repo root
            for bad_out in (src, src / "nested_out", base, ROOT):
                r_overlap = subprocess.run(
                    ["bash", str(SCRIPTS / "stage-arm64-overlay.sh"), "--src", str(src), "--out", str(bad_out)],
                    stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                )
                self.assertNotEqual(r_overlap.returncode, 0, f"Unsafe --out {bad_out} must be refused")
                self.assertTrue((src / "etc/solarui/niri.kdl").is_file(), f"Source overlay damaged by {bad_out}")

    def test_build_rpms_elf_gate_solarui_caelestia_dry_run_and_out_safety(self) -> None:
        # 1. Existing x86_64 overlay dry-run on representative arch + noarch packages
        res_x86 = subprocess.run(
            [
                "bash",
                str(ROOT / "packaging/build-rpms.sh"),
                "--arch", "x86_64",
                "--packages", "blaze-release,blaze-sentinel",
                "--dry-run",
            ],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=True,
        )
        self.assertIn("dry-run validation passed (2 specs eligible for x86_64)", res_x86.stdout)

        # 2. Full staged aarch64 dry-run covering solarui, solarui-caelestia, blaze-sentinel, and blaze-firehub skip
        elf_x86 = _make_minimal_elf_header(62)
        elf_arm = _make_minimal_elf_header(183)
        elf_arm_be = _make_minimal_elf_header(183, ei_data=2)

        with tempfile.TemporaryDirectory(prefix="blaze-rpm-gate-") as td:
            base = Path(td)
            src = base / "src"
            staged = base / "staged"
            solar_bins = base / "solar_bins"
            shells_dir = base / "shells_dir"

            # Minimal shared assets needed by solarui.spec, solarui-caelestia.spec, blaze-sentinel.spec
            for rel_script in (
                "usr/bin/solar-session-wrapper",
                "usr/bin/solar-lock",
                "usr/bin/blaze-gamezone-browser",
                "usr/bin/blaze-style-center",
                "usr/bin/blaze-system-monitor",
                "usr/libexec/blaze-subtitle-worker",
                "usr/libexec/blaze-cyber-qemu-bridge",
                "usr/libexec/blaze-bsm-webui",
            ):
                p = src / rel_script
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")

            for rel_file in (
                "etc/solarui/blaze-bsm.kdl",
                "etc/systemd/system/blaze-sentinel.service",
                "usr/lib/systemd/user/bsmd.service",
                "usr/share/applications/blaze-ai-motion.desktop",
                "usr/share/applications/blaze-firebond.desktop",
                "usr/share/applications/blaze-portadora.desktop",
                "usr/share/applications/blaze-bsm.desktop",
                "usr/share/applications/blaze-bsm-fullscreen.desktop",
                "usr/share/applications/blaze-bsm-installer.desktop",
                "usr/share/icons/hicolor/scalable/apps/blaze-ai-motion.svg",
                "usr/share/icons/hicolor/scalable/apps/blaze-firebond.svg",
                "usr/share/icons/hicolor/512x512/apps/blaze-portadora.png",
                "usr/share/icons/hicolor/512x512/apps/blaze-bsm.png",
                "usr/share/caelestia/translations/tr.mo",
            ):
                p = src / rel_file
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text("ok\n", encoding="utf-8")

            for rel_dir in (
                "usr/share/portadora",
                "usr/share/solarui",
                "usr/share/blaze-bsm-ui",
                "usr/share/blaze-portadora-ui",
                "usr/share/quickshell/blaze-live",
                "usr/share/quickshell/blaze-lock",
                "usr/share/quickshell/blaze-firebond",
                "usr/share/quickshell/blaze-subtitle",
                "usr/share/quickshell/we10x",
                "usr/share/icons/We10X",
                "usr/share/backgrounds/blazeos/we10x",
                "usr/share/backgrounds/blazeos/solarwallpapers",
            ):
                (src / rel_dir).mkdir(parents=True, exist_ok=True)

            # Native aarch64 binaries for solarui + sentinel + niri + caelestia + M3Shapes
            solar_bins.mkdir()
            for bin_name in (
                "solar-shell",
                "solar-session",
                "solar-core",
                "blaze-firebond",
                "portadora",
                "bsm",
                "bsmd",
                "bsmlaunch",
                "blaze-freeze-guard",
                "blaze-sentinel",
                "blaze-portadora-webui",
                "blaze-anaconda-webui",
            ):
                (solar_bins / bin_name).write_bytes(elf_arm + bin_name.encode())
            niri_arm = base / "niri"
            niri_arm.write_bytes(elf_arm + b"NIRI")

            (shells_dir / "usr/lib64/qt6/qml/M3Shapes").mkdir(parents=True)
            (shells_dir / "usr/lib64/qt6/qml/M3Shapes/libm3shapes.so").write_bytes(elf_arm + b"M3")
            (shells_dir / "usr/lib64/quickshell/qml/Caelestia/lib").mkdir(parents=True)
            (shells_dir / "usr/lib64/quickshell/libcava.so.1.0.0").write_bytes(elf_arm + b"CAVA")
            for lib_name in CAELESTIA_LIB_NAMES:
                (shells_dir / "usr/lib64/quickshell/qml/Caelestia/lib" / lib_name).write_bytes(
                    elf_arm + lib_name.encode()
                )

            subprocess.run(
                [
                    "bash", str(SCRIPTS / "stage-arm64-overlay.sh"),
                    "--src", str(src),
                    "--out", str(staged),
                    "--solarui-bins", str(solar_bins),
                    "--niri-bin", str(niri_arm),
                    "--shells-dir", str(shells_dir),
                ],
                check=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )

            res_arm_ok = subprocess.run(
                [
                    "bash",
                    str(ROOT / "packaging/build-rpms.sh"),
                    "--arch", "aarch64",
                    "--overlay", str(staged),
                    "--packages", "solarui,solarui-caelestia,blaze-sentinel,blaze-firehub",
                    "--dry-run",
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                check=True,
            )
            self.assertIn("[SKIP] blaze-firehub: ExclusiveArch excludes aarch64", res_arm_ok.stderr)
            self.assertIn("[VALIDATED] solarui-", res_arm_ok.stderr)
            self.assertIn("[VALIDATED] solarui-caelestia-", res_arm_ok.stderr)
            self.assertIn("[VALIDATED] blaze-sentinel-", res_arm_ok.stderr)
            self.assertIn("dry-run validation passed (3 specs eligible for aarch64)", res_arm_ok.stdout)

            # Contaminated x86_64 ELF in aarch64 overlay MUST FAIL CLOSED and preserve existing --out!
            out_dir = base / "preserved_out"
            out_dir.mkdir()
            sentinel_file = out_dir / "keep_me.txt"
            sentinel_file.write_text("prior-good-output\n", encoding="utf-8")

            (staged / "usr/bin/blaze-sentinel").write_bytes(elf_x86 + b"WRONG-X86")
            res_arm_bad = subprocess.run(
                [
                    "bash",
                    str(ROOT / "packaging/build-rpms.sh"),
                    "--arch", "aarch64",
                    "--overlay", str(staged),
                    "--out", str(out_dir),
                    "--packages", "blaze-sentinel",
                    "--unsigned",
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            self.assertNotEqual(res_arm_bad.returncode, 0)
            self.assertIn("ELF arch contamination", res_arm_bad.stderr)
            self.assertTrue(sentinel_file.is_file(), "Failed validation must NOT wipe prior --out directory")

            # Big-endian ELF MUST also fail closed
            (staged / "usr/bin/blaze-sentinel").write_bytes(elf_arm_be + b"WRONG-BE")
            res_be = subprocess.run(
                [
                    "bash",
                    str(ROOT / "packaging/build-rpms.sh"),
                    "--arch", "aarch64",
                    "--overlay", str(staged),
                    "--packages", "blaze-sentinel",
                    "--dry-run",
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            self.assertNotEqual(res_be.returncode, 0)
            self.assertIn("ELF arch contamination", res_be.stderr)

            # ELF injected inside a noarch package (blaze-scap-compat) MUST FAIL CLOSED!
            (staged / "usr/share/blazeos/scap").mkdir(parents=True)
            (staged / "usr/share/doc/blaze-scap-compat").mkdir(parents=True)
            (staged / "usr/bin/blazeos-scap-adapt").write_bytes(elf_arm + b"ELF-IN-NOARCH")
            (staged / "usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml").write_text("<x/>\n", encoding="utf-8")
            (staged / "usr/share/doc/blaze-scap-compat/README.md").write_text("ok\n", encoding="utf-8")
            res_noarch_bad = subprocess.run(
                [
                    "bash",
                    str(ROOT / "packaging/build-rpms.sh"),
                    "--arch", "aarch64",
                    "--overlay", str(staged),
                    "--packages", "blaze-scap-compat",
                    "--dry-run",
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            self.assertNotEqual(res_noarch_bad.returncode, 0)
            self.assertIn("ELF binary found in noarch package", res_noarch_bad.stderr)

            # Unsafe --out guard refuses repo root, overlay, and descendants of overlay
            for bad_out in (ROOT, staged, staged / "nested_out"):
                r_bad_out = subprocess.run(
                    [
                        "bash",
                        str(ROOT / "packaging/build-rpms.sh"),
                        "--arch", "aarch64",
                        "--overlay", str(staged),
                        "--out", str(bad_out),
                        "--dry-run",
                    ],
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    text=True,
                )
                self.assertNotEqual(r_bad_out.returncode, 0, f"Unsafe --out {bad_out} must be refused")

    def test_build_f45_final_embedded_heredocs_and_config_guards(self) -> None:
        build_sh = (ROOT / "build_f45_final.sh").read_text(encoding="utf-8")

        # 1. INNER_EOF parses cleanly with bash -n, has zero host-quote interpolation,
        # installs native aarch64 RPMs BEFORE copying $OVERLAY/., asserts pam_selinux close/open,
        # and preserves caller BLAZE_KITTY_SHA256.
        inner = _extract_heredoc(build_sh, "INNER_EOF")
        self.assertNotIn("'\\''", inner)
        self.assertNotIn("\"'\"$", inner)
        self.assertLess(
            inner.index('if [ "$TARGET_ARCH" != "x86_64" ]; then'),
            inner.index('cp -a --no-preserve=ownership "$OVERLAY/." "$ROOTFS/"'),
        )
        self.assertIn("pam_selinux\\.so close", inner)
        self.assertIn("pam_selinux\\.so open", inner)
        self.assertIn('BLAZE_KITTY_SHA256="${BLAZE_KITTY_SHA256:-${KITTY_SHA256:-}}"', build_sh)
        bash_chk = subprocess.run(["bash", "-n"], input=inner, text=True, capture_output=True)
        self.assertEqual(bash_chk.returncode, 0, f"INNER_EOF bash -n failed: {bash_chk.stderr}")

        # 2. All embedded Python heredocs compile cleanly
        py_pkgs = _extract_heredoc(inner, "PYPKGS")
        py_grp = _extract_heredoc(inner, "PYGRP")
        py_elf = _extract_heredoc(inner, "PYELFCHK")
        for label, code in (("PYPKGS", py_pkgs), ("PYGRP", py_grp), ("PYELFCHK", py_elf)):
            compile(code, f"build_f45_final.sh:{label}", "exec")

        # 3. Execute PYPKGS directly against real packaging/packages.json + packaging/specs
        r_x86 = subprocess.run(
            ["python3", "-", str(ROOT / "packaging/packages.json"), str(SPECS_DIR), "x86_64"],
            input=py_pkgs, text=True, capture_output=True, check=True,
        )
        x86_pkgs = [ln.strip() for ln in r_x86.stdout.splitlines() if ln.strip()]
        self.assertIn("blaze-firehub", x86_pkgs)
        self.assertIn("solarui", x86_pkgs)
        self.assertIn("solarui-caelestia", x86_pkgs)
        self.assertIn("blaze-release", x86_pkgs)

        r_arm = subprocess.run(
            ["python3", "-", str(ROOT / "packaging/packages.json"), str(SPECS_DIR), "aarch64"],
            input=py_pkgs, text=True, capture_output=True, check=True,
        )
        arm_pkgs = [ln.strip() for ln in r_arm.stdout.splitlines() if ln.strip()]
        self.assertGreaterEqual(len(arm_pkgs), 16)
        self.assertNotIn("blaze-firehub", arm_pkgs)
        self.assertIn("solarui", arm_pkgs)
        self.assertIn("solarui-caelestia", arm_pkgs)
        self.assertIn("blaze-release", arm_pkgs)

        # 4. Execute PYELFCHK directly against passing and failing synthetic rootfs trees
        elf_x86 = _make_minimal_elf_header(62)
        elf_arm = _make_minimal_elf_header(183)
        elf_arm_be = _make_minimal_elf_header(183, ei_data=2)
        with tempfile.TemporaryDirectory(prefix="blaze-pyelfchk-") as td:
            rootfs = Path(td)
            for rel in (
                "usr/bin/solar-shell",
                "usr/bin/niri",
                "usr/bin/blaze-recovery",
                "usr/bin/blaze-sentinel",
                "usr/bin/akrepd",
                "usr/bin/quickshell",
                "usr/bin/noctalia",
                "usr/bin/sddm",
                "usr/lib/kitty/bin/kitty",
                "usr/lib64/plymouth/script.so",
                "usr/lib64/quickshell/qml/Caelestia/lib/libcaelestia-core.so",
                "usr/lib64/qt6/qml/M3Shapes/libm3shapes.so",
            ):
                p = rootfs / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_bytes(elf_arm + rel.encode())
            (rootfs / "usr/bin/qs").symlink_to("quickshell")
            (rootfs / "usr/bin/kitty").symlink_to("../lib/kitty/bin/kitty")

            ok = subprocess.run(
                ["python3", "-", str(rootfs), "183", "aarch64"],
                input=py_elf, text=True, capture_output=True, check=True,
            )
            self.assertIn("Pre-squashfs ELF arch gate OK (aarch64, e_machine=183", ok.stdout)

            # Wrong arch binary fails closed
            (rootfs / "usr/bin/noctalia").write_bytes(elf_x86)
            bad_arch = subprocess.run(
                ["python3", "-", str(rootfs), "183", "aarch64"],
                input=py_elf, text=True, capture_output=True,
            )
            self.assertNotEqual(bad_arch.returncode, 0)
            self.assertIn("ELF arch mismatch", bad_arch.stderr)

            # Big-endian binary fails closed
            (rootfs / "usr/bin/noctalia").write_bytes(elf_arm_be)
            bad_be = subprocess.run(
                ["python3", "-", str(rootfs), "183", "aarch64"],
                input=py_elf, text=True, capture_output=True,
            )
            self.assertNotEqual(bad_be.returncode, 0)
            self.assertIn("class/endianness mismatch", bad_be.stderr)

            # Missing required binary fails closed
            (rootfs / "usr/bin/noctalia").unlink()
            bad_missing = subprocess.run(
                ["python3", "-", str(rootfs), "183", "aarch64"],
                input=py_elf, text=True, capture_output=True,
            )
            self.assertNotEqual(bad_missing.returncode, 0)
            self.assertIn("missing", bad_missing.stderr)

        # 5. CLI --print-config & guards
        def _parse_cfg(args: list[str]) -> dict[str, str]:
            r = subprocess.run(
                ["bash", str(ROOT / "build_f45_final.sh"), *args, "--print-config"],
                cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True,
            )
            return dict(line.split("=", 1) for line in r.stdout.splitlines() if "=" in line)

        cfg_x86 = _parse_cfg([])
        self.assertEqual(cfg_x86["TARGET_ARCH"], "x86_64")
        self.assertEqual(cfg_x86["INITRD_ISO_PATH"], "/boot/x86_64/loader/initrd")
        self.assertTrue(cfg_x86["KITTY_URL"].endswith("kitty-0.49.1-x86_64.txz"))
        self.assertTrue(cfg_x86["WORK"].endswith("/work_f45_stable"))
        self.assertTrue(cfg_x86["BLAZE_REPO_DIR"].endswith("/packaging/out/repo"))
        self.assertEqual(cfg_x86["EXPECTED_ELF_MACHINE"], "62")

        cfg_arm = _parse_cfg(["--arch", "aarch64"])
        self.assertEqual(cfg_arm["TARGET_ARCH"], "aarch64")
        self.assertEqual(cfg_arm["INITRD_ISO_PATH"], "/boot/aarch64/loader/initrd")
        self.assertTrue(cfg_arm["KITTY_URL"].endswith("kitty-0.49.1-arm64.txz"))
        self.assertTrue(cfg_arm["WORK"].endswith("/work_f45_stable_aarch64"))
        self.assertTrue(cfg_arm["OVERLAY"].endswith("/work_f45_stable_aarch64/overlay"))
        self.assertTrue(cfg_arm["BLAZE_REPO_DIR"].endswith("/packaging/out-aarch64/repo"))
        self.assertEqual(cfg_arm["SPICE_USB_HELPER_DIR"], "spice-gtk-aarch64")
        self.assertEqual(cfg_arm["EXPECTED_ELF_MACHINE"], "183")

        res_guard = subprocess.run(
            ["bash", str(ROOT / "build_f45_final.sh"), "--arch", "aarch64", "--overlay", str(ROOT / "blazeos_custom_apps")],
            cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        )
        self.assertNotEqual(res_guard.returncode, 0)
        self.assertIn("stage-arm64-overlay.sh", res_guard.stderr)

        res_bad_arch = subprocess.run(
            ["bash", str(ROOT / "build_f45_final.sh"), "--arch", "riscv64", "--print-config"],
            cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        )
        self.assertEqual(res_bad_arch.returncode, 2)

    def test_arm64_workflow_yaml_and_verify_repo_contracts(self) -> None:
        wf_path = ROOT / ".github/workflows/arm64-build.yml"
        wf_text = wf_path.read_text(encoding="utf-8")
        wf = yaml.safe_load(wf_text)

        # target_releasever must be restricted choice (anti-injection)
        rel_input = wf[True]["workflow_dispatch"]["inputs"]["target_releasever"] if True in wf else wf["on"]["workflow_dispatch"]["inputs"]["target_releasever"]
        self.assertEqual(rel_input["type"], "choice")
        self.assertIn("45", rel_input["options"])

        jobs = wf["jobs"]
        for job_name in (
            "build-solarui-arm64",
            "build-niri-arm64",
            "build-vendor-shells-arm64",
            "build-sister-apps-arm64",
            "verify-arm64-suite",
        ):
            self.assertIn(job_name, jobs)
            self.assertEqual(jobs[job_name]["runs-on"], "ubuntu-24.04-arm")
            self.assertIn("registry.fedoraproject.org/fedora:", jobs[job_name]["container"]["image"])

        # Pinned commit SHAs, --locked builds, tarball shells & sister-apps artifacts, full 16-spec dry-run, no unowned libsolar_brand.so
        self.assertIn("f03278ef9e5e7948fb206453d2f02758f8db216c", wf_text)
        self.assertIn("32ad9ce328bb77ed349b40a3be10ee9ea610b8ab", wf_text)
        self.assertIn("06a1a73e4910ec7e4494793611c5018ca0940c8d", wf_text)
        self.assertIn("62ff6129c027ad2ed68703cb60c83d0ed85ec6c7", wf_text)
        self.assertIn("4cb7fba0c3d643de7fcbe5668b74c6dc3964ad0b", wf_text)
        self.assertIn("dcb1c5c6ecea9c70c3d329d23832d0dd634dacec", wf_text)
        self.assertIn("cargo build --release --workspace --locked", wf_text)
        self.assertIn("aarch64-shells.tar.zst", wf_text)
        self.assertIn("aarch64-sister-apps.tar.zst", wf_text)
        self.assertIn("sha256sum --check --status SHA256SUMS", wf_text)
        self.assertIn("rpmspec -P --target aarch64-linux", wf_text)
        self.assertNotIn("libsolar_brand.so", wf_text)

        # prepare-arm64-base.sh syntax, --help, and unsafe --work guard
        prep_help = subprocess.run(
            ["bash", str(SCRIPTS / "prepare-arm64-base.sh"), "--help"],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True,
        )
        self.assertIn("--base-iso", prep_help.stdout)
        prep_bad = subprocess.run(
            ["bash", str(SCRIPTS / "prepare-arm64-base.sh"), "--work", str(ROOT)],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        )
        self.assertNotEqual(prep_bad.returncode, 0)
        self.assertIn("Refusing unsafe --work", prep_bad.stderr)
        prep_txt = (SCRIPTS / "prepare-arm64-base.sh").read_text(encoding="utf-8")
        self.assertIn('OVERLAY="${OVERLAY_ARG:-$WORK/overlay}"', prep_txt)
        self.assertIn('LC_ALL=C rpm --dbpath "$TMP_PLY/rpmdb" -K "$PLY_RPM"', prep_txt)
        self.assertIn("cpio -idmu --no-absolute-filenames", prep_txt)
        self.assertIn('rm -f "$dst_file"', prep_txt)
        self.assertIn("trap cleanup_tmp_ply EXIT", prep_txt)
        build_txt = (ROOT / "build_f45_final.sh").read_text(encoding="utf-8")
        self.assertIn("sdbus-cpp libsodium libjxl libical libwebp libsndfile md4c", build_txt)
        self.assertIn("unresolved shared libraries", build_txt)

        # verify-repo.sh CLI + Twin-Lane arch URL + no cross-arch fallback to packaging/out/repo
        help_res = subprocess.run(
            ["bash", str(ROOT / "packaging/verify-repo.sh"), "--help"],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True,
        )
        self.assertIn("--arch", help_res.stdout)
        verify_txt = (ROOT / "packaging/verify-repo.sh").read_text(encoding="utf-8")
        self.assertIn("repo/${TARGET_ARCH}/", verify_txt)
        self.assertIn("LC_ALL=C rpm -K", verify_txt)
        self.assertNotIn('elif [[ -d "$HERE/out/repo" ]]; then', verify_txt)

        if not (ROOT / "packaging/out-aarch64/repo").is_dir():
            r_missing = subprocess.run(
                ["bash", str(ROOT / "packaging/verify-repo.sh"), "--local", "--arch", "aarch64"],
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
            )
            self.assertNotEqual(r_missing.returncode, 0)
            self.assertIn("out-aarch64/repo", r_missing.stderr)


if __name__ == "__main__":
    unittest.main()
