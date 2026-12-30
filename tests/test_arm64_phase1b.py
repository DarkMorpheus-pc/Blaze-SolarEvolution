"""Unit and integration tests for BlazeOS ARM64 Phase 1B compatibility changes.

Exercises real state mutations in temporary directories (no mocks of units under test,
never modifies host system state).
"""
from __future__ import annotations

import importlib.util
from importlib.machinery import SourceFileLoader
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
OVERLAY = ROOT / "blazeos_custom_apps"
SCRIPTS = ROOT / "scripts"


def _load_script_module(mod_name: str, path: Path):
    loader = SourceFileLoader(mod_name, str(path))
    spec = importlib.util.spec_from_loader(mod_name, loader)
    assert spec is not None
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


def _make_minimal_elf64_header(e_machine: int) -> bytes:
    """Builds a minimal 64-byte little-endian ELF64 header with the requested `e_machine`."""
    hdr = bytearray(64)
    hdr[0:4] = b"\x7fELF"
    hdr[4] = 2  # ELFCLASS64
    hdr[5] = 1  # ELFDATA2LSB
    hdr[6] = 1  # EV_CURRENT
    struct.pack_into("<H", hdr, 16, 3)  # ET_DYN
    struct.pack_into("<H", hdr, 18, e_machine)  # 62 = x86_64, 183 = aarch64
    struct.pack_into("<I", hdr, 20, 1)
    return bytes(hdr)


def _make_minimal_cpio_newc(files: dict[str, bytes]) -> bytes:
    """Builds a real newc CPIO archive via system `cpio` inside a temporary directory."""
    with tempfile.TemporaryDirectory(prefix="blaze-cpio-src-") as td:
        base = Path(td)
        rel_list = []
        for rel, content in sorted(files.items()):
            p = base / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_bytes(content)
            rel_list.append(rel)
        proc = subprocess.run(
            ["cpio", "-o", "-H", "newc", "--quiet"],
            cwd=td,
            input=("\n".join(rel_list) + "\n").encode("utf-8"),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=True,
        )
        return proc.stdout


class Arm64Phase1BTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.berp = _load_script_module("berp_recovery_gui_p1b", OVERLAY / "usr/bin/berp-recovery-gui")
        cls.power_ctl = _load_script_module("blazeos_power_ctl_p1b", OVERLAY / "usr/libexec/blazeos-power-ctl")

    def test_berp_efi_filenames_and_repair_aarch64(self) -> None:
        self.assertEqual(
            self.berp._efi_arch_filenames("x86_64"),
            ("BOOTX64.EFI", "shimx64.efi", "grubx64.efi", "mmx64.efi", "BOOTX64.CSV", "fbx64.efi"),
        )
        self.assertEqual(
            self.berp._efi_arch_filenames("aarch64"),
            ("BOOTAA64.EFI", "shimaa64.efi", "grubaa64.efi", "mmaa64.efi", "BOOTAA64.CSV", "fbaa64.efi"),
        )
        self.assertEqual(
            self.berp._efi_arch_filenames("arm64"),
            ("BOOTAA64.EFI", "shimaa64.efi", "grubaa64.efi", "mmaa64.efi", "BOOTAA64.CSV", "fbaa64.efi"),
        )

        # Case A: Restore BOOTAA64.EFI from BOOTAA64.EFI.grub-backup
        with tempfile.TemporaryDirectory(prefix="blaze-esp-arm64-bak-") as td:
            esp = Path(td)
            efi_boot = esp / "EFI/BOOT"
            efi_boot.mkdir(parents=True)
            backup_payload = b"MZ-SYNTHETIC-ARM64-GRUB-BACKUP"
            (efi_boot / "BOOTAA64.EFI.grub-backup").write_bytes(backup_payload)

            tx = self.berp.FileRepairTransaction(backup_roots=[str(esp)])
            try:
                logs = self.berp._repair_efi_binaries(tx, str(esp), arch="aarch64")
                self.assertIn("BOOTAA64.EFI (grub-backup): copied", logs)
                self.assertEqual((efi_boot / "BOOTAA64.EFI").read_bytes(), backup_payload)
                self.assertFalse((efi_boot / "BOOTX64.EFI").exists())
            finally:
                tx.cleanup()

        # Case B: Fallback from EFI/fedora/shimaa64.efi when BOOTAA64.EFI and backup are absent
        with tempfile.TemporaryDirectory(prefix="blaze-esp-arm64-fb-") as td:
            esp = Path(td)
            efi_fedora = esp / "EFI/fedora"
            efi_fedora.mkdir(parents=True)
            shim_payload = b"MZ-SYNTHETIC-SHIMAA64"
            (efi_fedora / "shimaa64.efi").write_bytes(shim_payload)

            tx = self.berp.FileRepairTransaction(backup_roots=[str(esp)])
            try:
                logs = self.berp._repair_efi_binaries(tx, str(esp), arch="aarch64")
                self.assertIn("BOOTAA64.EFI (fallback shimaa64.efi): copied", logs)
                self.assertEqual((esp / "EFI/BOOT/BOOTAA64.EFI").read_bytes(), shim_payload)
            finally:
                tx.cleanup()

    def test_berp_inspect_mounted_tree_strict_host_arch_isolation(self) -> None:
        with tempfile.TemporaryDirectory(prefix="blaze-iso-arm64-fed-") as td:
            root = Path(td)
            loader = root / "boot/aarch64/loader"
            loader.mkdir(parents=True)
            (loader / "linux").write_bytes(b"ARM64-KERNEL")
            (loader / "initrd").write_bytes(b"ARM64-INITRD")

            # On aarch64 host -> supported
            info_arm = self.berp._inspect_mounted_tree(
                str(root), cd_label="BlazeOS-5.14.4-aarch64", base_name="blazeos.iso", host_arch="aarch64"
            )
            self.assertTrue(info_arm["supported"])
            self.assertEqual(info_arm["distro_family"], "fedora")
            self.assertEqual(info_arm["kernel_path"], "/boot/aarch64/loader/linux")
            self.assertEqual(info_arm["initrd_path"], "/boot/aarch64/loader/initrd")

            # On x86_64 host -> foreign-arch aarch64 ISO MUST NOT be marked supported
            info_x86 = self.berp._inspect_mounted_tree(
                str(root), cd_label="BlazeOS-5.14.4-aarch64", base_name="blazeos.iso", host_arch="x86_64"
            )
            self.assertFalse(info_x86["supported"])

        with tempfile.TemporaryDirectory(prefix="blaze-iso-x86-fed-") as td:
            root = Path(td)
            loader = root / "boot/x86_64/loader"
            loader.mkdir(parents=True)
            (loader / "linux").write_bytes(b"X86-KERNEL")
            (loader / "initrd").write_bytes(b"X86-INITRD")

            # On aarch64 host -> foreign-arch x86_64 ISO MUST NOT be marked supported
            info_arm = self.berp._inspect_mounted_tree(
                str(root), cd_label="BlazeOS-5.14.4-x86_64", base_name="blazeos.iso", host_arch="aarch64"
            )
            self.assertFalse(info_arm["supported"])

        with tempfile.TemporaryDirectory(prefix="blaze-iso-arm64-arch-") as td:
            root = Path(td)
            arch_boot = root / "arch/boot/aarch64"
            arch_boot.mkdir(parents=True)
            (arch_boot / "vmlinuz-linux").write_bytes(b"ARCH-ARM64-K")
            (arch_boot / "initramfs-linux.img").write_bytes(b"ARCH-ARM64-I")

            info = self.berp._inspect_mounted_tree(
                str(root), cd_label="ARCH_ARM64", base_name="arch.iso", host_arch="aarch64"
            )
            self.assertTrue(info["supported"])
            self.assertEqual(info["distro_family"], "arch")
            self.assertEqual(info["kernel_path"], "/arch/boot/aarch64/vmlinuz-linux")
            self.assertEqual(info["initrd_path"], "/arch/boot/aarch64/initramfs-linux.img")

            info_foreign = self.berp._inspect_mounted_tree(
                str(root), cd_label="ARCH_ARM64", base_name="arch.iso", host_arch="x86_64"
            )
            self.assertFalse(info_foreign["supported"])

    def test_power_ctl_arm64_cpufreq_governor_fallback_boost_and_x86_precedence(self) -> None:
        old_root = os.environ.get("BLAZE_POWER_SYS_ROOT")
        try:
            # Case A: ARM64 SoC with cpufreq/boost + scaling_governor (NO ACPI platform_profile / EPP)
            with tempfile.TemporaryDirectory(prefix="blaze-sys-arm64-") as td:
                sys_dir = Path(td)
                pol = sys_dir / "devices/system/cpu/cpufreq/policy0"
                pol.mkdir(parents=True)
                gov = pol / "scaling_governor"
                avail = pol / "scaling_available_governors"
                boost = sys_dir / "devices/system/cpu/cpufreq/boost"
                gov.write_text("schedutil\n", encoding="utf-8")
                avail.write_text("powersave schedutil performance\n", encoding="utf-8")
                boost.write_text("1\n", encoding="utf-8")

                os.environ["BLAZE_POWER_SYS_ROOT"] = str(sys_dir)
                # Even when `turbo` (cpufreq/boost) succeeds, governor fallback MUST still run!
                self.assertEqual(
                    self.power_ctl.dispatch(["blazeos-power-ctl", "thermal-bundle", "low-power", "power", "0"]), 0
                )
                self.assertEqual(boost.read_text(encoding="utf-8"), "0\n")
                self.assertEqual(gov.read_text(encoding="utf-8"), "powersave\n")

                # Verify all VALID_PROFILES mappings including `cool` and `balanced-performance`
                self.assertEqual(
                    self.power_ctl.dispatch(["blazeos-power-ctl", "thermal-bundle", "balanced-performance", "-", "1"]), 0
                )
                self.assertEqual(boost.read_text(encoding="utf-8"), "1\n")
                self.assertEqual(gov.read_text(encoding="utf-8"), "performance\n")

                self.assertEqual(self.power_ctl.dispatch(["blazeos-power-ctl", "thermal-bundle", "cool", "-", "-"]), 0)
                self.assertEqual(gov.read_text(encoding="utf-8"), "powersave\n")

                self.assertEqual(self.power_ctl.dispatch(["blazeos-power-ctl", "thermal-bundle", "balanced", "-", "-"]), 0)
                self.assertEqual(gov.read_text(encoding="utf-8"), "schedutil\n")

                # Invalid profile MUST still fail with ValueError (never swallowed by fallback)
                with self.assertRaises(ValueError):
                    self.power_ctl.dispatch(["blazeos-power-ctl", "thermal-bundle", "bogus-profile", "-", "-"])

                # Symlinked scaling_governor MUST be refused by O_NOFOLLOW containment check
                outside = sys_dir.parent / "outside-target.txt"
                outside.write_text("untouched\n", encoding="utf-8")
                try:
                    gov.unlink()
                    gov.symlink_to(outside)
                    with self.assertRaises((ValueError, FileNotFoundError)):
                        self.power_ctl.dispatch(["blazeos-power-ctl", "thermal-bundle", "performance", "-", "-"])
                    self.assertEqual(outside.read_text(encoding="utf-8"), "untouched\n")
                finally:
                    if outside.exists():
                        outside.unlink()

            # Case B: x86_64 host with ACPI platform_profile -> writes platform_profile, leaves governor untouched
            with tempfile.TemporaryDirectory(prefix="blaze-sys-x86-") as td:
                sys_dir = Path(td)
                acpi = sys_dir / "firmware/acpi"
                acpi.mkdir(parents=True)
                (acpi / "platform_profile_choices").write_text("low-power balanced performance\n", encoding="utf-8")
                (acpi / "platform_profile").write_text("balanced\n", encoding="utf-8")
                pol = sys_dir / "devices/system/cpu/cpufreq/policy0"
                pol.mkdir(parents=True)
                (pol / "scaling_governor").write_text("schedutil\n", encoding="utf-8")

                os.environ["BLAZE_POWER_SYS_ROOT"] = str(sys_dir)
                self.assertEqual(self.power_ctl.dispatch(["blazeos-power-ctl", "thermal-bundle", "low-power", "-", "-"]), 0)
                self.assertEqual((acpi / "platform_profile").read_text(encoding="utf-8"), "low-power\n")
                self.assertEqual((pol / "scaling_governor").read_text(encoding="utf-8"), "schedutil\n")
        finally:
            if old_root is None:
                os.environ.pop("BLAZE_POWER_SYS_ROOT", None)
            else:
                os.environ["BLAZE_POWER_SYS_ROOT"] = old_root

    def test_patch_f45_initrd_handles_offset_zero_aarch64_elf_arch_gate_and_x86_64(self) -> None:
        for tool in ("fakeroot", "zstd", "cpio"):
            self.assertIsNotNone(shutil.which(tool), f"Required tool missing for real initrd test: {tool}")

        dmsquash_stub = (
            b"#!/bin/sh\n"
            b"    livedev_fstype=$(det_fs \"$livedev\")\n"
            b"    load_fstype \"$livedev_fstype\"\n"
            b"ln -s null /dev/root\n"
        )
        elf_aarch64 = _make_minimal_elf64_header(183)
        elf_x86_64 = _make_minimal_elf64_header(62)

        def _make_zstd_initrd(probe_elf: bytes) -> bytes:
            cpio_bytes = _make_minimal_cpio_newc({
                "usr/bin/dmsquash-live-root": dmsquash_stub,
                "usr/lib/initrd-release": b"NAME=\"Fedora Linux\"\nDRACUT_VERSION=\"107\"\n",
                "usr/bin/plymouthd": probe_elf,
            })
            zst = subprocess.run(
                ["zstd", "-1", "-c"],
                input=cpio_bytes,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                check=True,
            ).stdout
            self.assertTrue(zst.startswith(b"\x28\xb5\x2f\xfd"))
            return zst

        zstd_arm_main = _make_zstd_initrd(elf_aarch64)
        zstd_x86_main = _make_zstd_initrd(elf_x86_64)

        with tempfile.TemporaryDirectory(prefix="blaze-initrd-p1b-") as td:
            base = Path(td)
            fake_arm_rootfs = base / "rootfs_arm64"
            ply_so = fake_arm_rootfs / "usr/lib64/plymouth/script.so"
            ply_so.parent.mkdir(parents=True)
            rootfs_ply_marker = elf_aarch64 + b"AARCH64-PLYMOUTH-SO"
            ply_so.write_bytes(rootfs_ply_marker)
            rec_bin = fake_arm_rootfs / "usr/bin/blaze-recovery"
            rec_bin.parent.mkdir(parents=True)
            rec_bin.write_bytes(elf_aarch64 + b"AARCH64-BLAZE-RECOVERY")

            # 1. ARM64-style initrd starting directly at offset 0 with zstd magic + matching aarch64 ELFs
            arm_orig = base / "initrd_arm64"
            arm_out = base / "patched_arm64"
            arm_orig.write_bytes(zstd_arm_main)

            env = os.environ.copy()
            env.update({
                "ORIG_INITRD": str(arm_orig),
                "OUT_INITRD": str(arm_out),
                "OVERLAY": str(OVERLAY),
                "ROOTFS_SRC": str(fake_arm_rootfs),
            })
            res_arm = subprocess.run(
                ["bash", str(SCRIPTS / "patch_f45_initrd.sh")],
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                check=True,
            )
            self.assertIn("Detected zstd offset in initrd: 0", res_arm.stdout)
            patched_arm_bytes = arm_out.read_bytes()
            self.assertEqual(len(patched_arm_bytes) % 4, 0)
            self.assertTrue(patched_arm_bytes.startswith(b"\x28\xb5\x2f\xfd"))

            unpacked_arm = base / "unpacked_arm"
            unpacked_arm.mkdir()
            dec_arm = subprocess.run(
                ["zstd", "-d", "-c", str(arm_out)],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                check=True,
            ).stdout
            subprocess.run(
                ["cpio", "-id", "--no-absolute-filenames", "--quiet"],
                cwd=unpacked_arm,
                input=dec_arm,
                stderr=subprocess.PIPE,
                check=True,
            )
            self.assertEqual(
                (unpacked_arm / "usr/lib64/plymouth/script.so").read_bytes(),
                rootfs_ply_marker,
            )
            self.assertEqual(
                (unpacked_arm / "etc/blaze-bere-guard").read_text(encoding="utf-8").strip(),
                "BLAZE_BERE_DEATH_GUARD_V1",
            )
            self.assertIn("cancel_wait_for_dev", (unpacked_arm / "usr/bin/dmsquash-live-root").read_text(encoding="utf-8"))

            # 2. Cross-arch fail-closed gate: x86_64 script.so OR x86_64 lsblk against aarch64 initrd MUST FAIL!
            bad_rootfs = base / "rootfs_wrong_arch"
            (bad_rootfs / "usr/lib64/plymouth").mkdir(parents=True)
            (bad_rootfs / "usr/lib64/plymouth/script.so").write_bytes(elf_x86_64 + b"WRONG-ARCH")
            (bad_rootfs / "usr/bin").mkdir(parents=True)
            (bad_rootfs / "usr/bin/blaze-recovery").write_bytes(elf_aarch64)
            env_bad = env.copy()
            env_bad["ROOTFS_SRC"] = str(bad_rootfs)
            env_bad["OUT_INITRD"] = str(base / "should_not_exist")
            res_bad = subprocess.run(
                ["bash", str(SCRIPTS / "patch_f45_initrd.sh")],
                env=env_bad,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            self.assertNotEqual(res_bad.returncode, 0)
            self.assertIn("ELF arch mismatch", res_bad.stderr)
            self.assertFalse((base / "should_not_exist").exists())

            # 3. x86_64-style initrd with early microcode CPIO (TRAILER!!!) + NUL pad + zstd stream
            early_cpio = _make_minimal_cpio_newc({"kernel/x86/microcode/GenuineIntel.bin": b"UCODE"})
            self.assertIn(b"TRAILER!!!", early_cpio)
            pad_len = (-len(early_cpio)) % 4
            early_padded = early_cpio + (b"\x00" * pad_len)
            x86_orig = base / "initrd_x86_64"
            x86_out = base / "patched_x86_64"
            x86_orig.write_bytes(early_padded + zstd_x86_main)

            empty_rootfs = base / "empty_rootfs_x86"
            empty_rootfs.mkdir()
            env_x86 = env.copy()
            env_x86.update({
                "ORIG_INITRD": str(x86_orig),
                "OUT_INITRD": str(x86_out),
                "ROOTFS_SRC": str(empty_rootfs),
            })
            res_x86 = subprocess.run(
                ["bash", str(SCRIPTS / "patch_f45_initrd.sh")],
                env=env_x86,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                check=True,
            )
            self.assertIn(f"Detected zstd offset in initrd: {len(early_padded)}", res_x86.stdout)
            patched_x86_bytes = x86_out.read_bytes()
            self.assertEqual(len(patched_x86_bytes) % 4, 0)
            self.assertEqual(patched_x86_bytes[: len(early_padded)], early_padded)
            dec_x86 = subprocess.run(
                ["zstd", "-d", "-c"],
                input=patched_x86_bytes[len(early_padded) :],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                check=True,
            ).stdout
            self.assertIn(b"BLAZE_BERE_DEATH_GUARD_V1", dec_x86)

    def test_domain2_and_domain3_scripts_arm64_contracts(self) -> None:
        help_res = subprocess.run(
            ["bash", str(OVERLAY / "usr/bin/blaze-bootloader"), "--help"],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=True,
        )
        self.assertIn("blaze-bootloader", help_res.stdout)

        bootloader_txt = (OVERLAY / "usr/bin/blaze-bootloader").read_text(encoding="utf-8")
        self.assertIn('EFI_BOOT_NAME="BOOTAA64.EFI"', bootloader_txt)
        self.assertIn('SHIM_EFI="shimaa64.efi"', bootloader_txt)
        self.assertIn('GRUB_EFI="grubaa64.efi"', bootloader_txt)
        self.assertIn('[[ "$HOST_ARCH" == "x86_64" && -f "$bios_sys" ]]', bootloader_txt)
        self.assertIn('$esp/EFI/fedora/$GRUB_EFI', bootloader_txt)

        limine_hook = (OVERLAY / "etc/kernel/install.d/96-blaze-limine.install").read_text(encoding="utf-8")
        self.assertIn("BOOTAA64.EFI.grub-backup", limine_hook)
        self.assertIn("BOOTX64.EFI.grub-backup", limine_hook)

        berp_txt = (OVERLAY / "usr/bin/berp-recovery-gui").read_text(encoding="utf-8")
        self.assertIn('if os.uname().machine.lower() in ("aarch64", "arm64"):', berp_txt)
        self.assertIn("mmcblk[0-9]+", berp_txt)
        self.assertIn("mmcblk[0-9]+p[0-9]+", berp_txt)

        vault_txt = (OVERLAY / "usr/libexec/blazeos-provision-bere-vault").read_text(encoding="utf-8")
        self.assertIn("/run/initramfs/live/boot/${LIVE_ARCH}/loader/linux", vault_txt)
        self.assertNotIn("/run/initramfs/live/boot/x86_64/loader/linux", vault_txt)

        inst_txt = (OVERLAY / "usr/lib64/python3.15/site-packages/pyanaconda/modules/boss/installation.py").read_text(encoding="utf-8")
        self.assertIn('"shimaa64.efi", "grubaa64.efi", "mmaa64.efi"', inst_txt)
        self.assertIn('"shimx64.efi", "grubx64.efi", "mmx64.efi"', inst_txt)

        dracut_txt = (OVERLAY / "usr/lib/dracut/modules.d/99blaze-bere/module-setup.sh").read_text(encoding="utf-8")
        for mod in ("virtio_pci", "virtio_mmio", "xhci_plat_hcd", "dwc3", "ufshcd_core", "mmc_block", "sdhci_pltfrm"):
            self.assertIn(mod, dracut_txt)

        for rel in ("usr/bin/quickshell", "usr/bin/blaze-gamezone-browser"):
            self.assertIn("systemd-detect-virt", (OVERLAY / rel).read_text(encoding="utf-8"))

        welcome_txt = (OVERLAY / "usr/libexec/blazeos-welcome-helper").read_text(encoding="utf-8")
        self.assertIn("dnf -y install waydroid waydroid-selinux", welcome_txt)
        self.assertIn("dnf -y copr enable aleasto/waydroid", welcome_txt)
        self.assertIn("config-manager addrepo --overwrite", welcome_txt)
        self.assertIn("https://copr.fedorainfracloud.org/coprs/aleasto/waydroid/repo/fedora-", welcome_txt)
        self.assertNotIn("--add-repo", welcome_txt)

        dev_prov_txt = (OVERLAY / "usr/bin/blazeos-desktop-provision").read_text(encoding="utf-8")
        self.assertIn("qemu-system-aarch64 edk2-aarch64", dev_prov_txt)
        self.assertIn("qemu-system-x86", dev_prov_txt)


if __name__ == "__main__":
    unittest.main()
