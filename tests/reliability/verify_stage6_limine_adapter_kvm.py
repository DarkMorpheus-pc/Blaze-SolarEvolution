#!/usr/bin/env python3
"""Real UEFI OVMF + Limine 12.9.0 + Linux kernel KVM verification for Stage 6.

Exercises without any `-kernel` bypass on Phase 2 boots (UEFI OVMF -> BOOTX64.EFI [Limine 12.9.0] -> Linux):
  Test A: `blaze-bootloader switch-to-limine` + `blaze-bootctl limine-sync` status/degraded
          disclosure (`degraded_mode: true`), `remember_last_entry: no`, and content-addressed
          FAT32 ESP kernel slot deduplication (2 GOOD generations sharing 1 kernel occupy 1 slot).
  Test B: Happy `TRIAL(2) -> GOOD` via real UEFI Limine boot -> early-userspace
          `blaze-bootctl reconcile-boot --once-per-boot` (2 -> 1), idempotency, and `mark-good`.
  Test C (T1b Power Cut): `txn-begin` pre-arms `limine.conf` `default_entry: 2` (fallback GOOD
          snapshot) + sabotaged writable `subvol=root` -> real UEFI Limine auto-boots `ro` snapshot ->
          `reconcile-boot` restores writable `subvol=root`, resets `default_entry: 1`, and reboots clean.
  Test D (T5 Userspace/Service Crash Exhaustion): `TRIAL(2)` boots reach early userspace
          `reconcile-boot` (2 -> 1, then 1 -> 0 pre-arming `default_entry: 2`) before simulated service
          crash forces reboot prior to `mark-good` -> Boot 3 UEFI Limine auto-boots fallback `ro`
          snapshot -> `reconcile-boot` swaps `subvol=root` back, marks failed gen `bad`, resets
          `default_entry: 1` -> Boot 4 enters clean writable `subvol=root`.
  Test E (T9 Post-Rollback Loop-Breaker -> BERE): second post-rollback fault escalates (`exit 7`)
          and sets `limine.conf` `default_entry:` to BERE -> real UEFI Limine auto-boots BERE.
"""
from __future__ import annotations

import gzip
import io
import lzma
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
RELEASE_DIR = REPO_ROOT / "solarui" / "target" / "release"
LIMINE_EFI = REPO_ROOT / "blazeos_custom_apps" / "usr" / "share" / "limine" / "BOOTX64.EFI"
BLAZE_BOOTLOADER = REPO_ROOT / "blazeos_custom_apps" / "usr" / "bin" / "blaze-bootloader"
QEMU_IMAGE = os.environ.get("BLAZE_QEMU_IMAGE", "localhost/blaze-f45-qemu:latest")

HOST_TOOLS = [
    "/usr/bin/awk",
    "/usr/bin/basename",
    "/usr/bin/bash",
    "/usr/bin/blkid",
    "/usr/bin/btrfs",
    "/usr/bin/cat",
    "/usr/bin/chmod",
    "/usr/bin/chown",
    "/usr/bin/chroot",
    "/usr/bin/cp",
    "/usr/bin/cut",
    "/usr/bin/date",
    "/usr/bin/dd",
    "/usr/bin/df",
    "/usr/bin/dirname",
    "/usr/bin/env",
    "/usr/bin/find",
    "/usr/bin/findmnt",
    "/usr/bin/grep",
    "/usr/bin/head",
    "/usr/bin/id",
    "/usr/bin/insmod",
    "/usr/bin/ln",
    "/usr/bin/ls",
    "/usr/bin/lsblk",
    "/usr/bin/mkdir",
    "/usr/bin/mkfs.btrfs",
    "/usr/bin/mkfs.ext4",
    "/usr/bin/mkfs.vfat",
    "/usr/bin/mktemp",
    "/usr/bin/mount",
    "/usr/bin/mv",
    "/usr/bin/readlink",
    "/usr/bin/realpath",
    "/usr/bin/rm",
    "/usr/bin/rmdir",
    "/usr/bin/sed",
    "/usr/bin/seq",
    "/usr/bin/sfdisk",
    "/usr/bin/sh",
    "/usr/bin/sha256sum",
    "/usr/bin/sort",
    "/usr/bin/stat",
    "/usr/bin/sync",
    "/usr/bin/tail",
    "/usr/bin/test",
    "/usr/bin/tr",
    "/usr/bin/touch",
    "/usr/bin/umount",
    "/usr/bin/uname",
    "/usr/bin/wc",
]

RUST_BINS = [
    RELEASE_DIR / "blaze-gen",
    RELEASE_DIR / "blaze-layout",
    RELEASE_DIR / "blaze-kernel-pin",
    RELEASE_DIR / "blaze-bootctl",
]


def detect_host_kernel() -> tuple[str, Path]:
    rel = os.uname().release
    cand = Path(f"/boot/vmlinuz-{rel}")
    if cand.is_file() and os.access(cand, os.R_OK):
        return rel, cand
    for p in sorted(Path("/boot").glob("vmlinuz-*"), reverse=True):
        if "rescue" not in p.name and os.access(p, os.R_OK):
            return p.name.removeprefix("vmlinuz-"), p
    raise RuntimeError("No readable /boot/vmlinuz-* kernel found on host")


def resolve_shared_libs(binaries: list[Path]) -> list[Path]:
    ldd_re = re.compile(r"(?:/[^\s=>]+)")
    seen: set[Path] = set()
    libs: dict[str, Path] = {}
    queue = list(binaries)
    while queue:
        cur = queue.pop()
        if cur in seen or not cur.exists():
            continue
        seen.add(cur)
        res = subprocess.run(["ldd", str(cur)], capture_output=True, text=True, check=False)
        for line in res.stdout.splitlines():
            for match in ldd_re.finditer(line):
                lp = Path(match.group(0))
                if lp.exists() and str(lp) not in libs and not lp.is_dir():
                    libs[str(lp)] = lp
                    queue.append(lp)
    return sorted(libs.values(), key=str)


def copy_with_symlinks(stage: Path, host_path: Path) -> None:
    real_path = host_path.resolve()
    real_dst = stage / str(real_path).lstrip("/")
    real_dst.parent.mkdir(parents=True, exist_ok=True)
    if real_path.is_file() and not real_dst.exists():
        shutil.copy2(real_path, real_dst)

    dst = stage / str(host_path).lstrip("/")
    if dst.exists() or dst.is_symlink():
        return
    if host_path.is_symlink():
        dst.parent.mkdir(parents=True, exist_ok=True)
        os.symlink(os.readlink(host_path), dst)


def init_stage_dirs(stage: Path) -> None:
    for d in ["usr/bin", "usr/lib", "usr/lib64", "usr/share/limine", "dev", "proc", "sys", "etc", "tmp", "run"]:
        (stage / d).mkdir(parents=True, exist_ok=True)
    if not (stage / "usr/sbin").exists() and not (stage / "usr/sbin").is_symlink():
        os.symlink("bin", stage / "usr/sbin")
    for link_name, target in [("bin", "usr/bin"), ("sbin", "usr/sbin"), ("lib", "usr/lib"), ("lib64", "usr/lib64")]:
        lp = stage / link_name
        if not lp.exists() and not lp.is_symlink():
            os.symlink(target, lp)


def build_newc_cpio(stage: Path, out_cpio_gz: Path) -> None:
    entries: list[Path] = []
    for root, dirs, files in os.walk(stage, followlinks=False):
        rpath = Path(root)
        for name in sorted(dirs) + sorted(files):
            entries.append(rpath / name)

    buf = io.BytesIO()
    ino = 100
    for path in entries:
        rel = str(path.relative_to(stage)).encode("utf-8")
        st = os.lstat(path)
        mode = st.st_mode
        nlink = 2 if stat.S_ISDIR(mode) else 1
        payload = b""
        if stat.S_ISLNK(mode):
            payload = os.readlink(path).encode("utf-8")
        elif stat.S_ISREG(mode):
            payload = path.read_bytes()
        size = len(payload)
        name_bytes = rel + b"\x00"
        header = (
            f"070701{ino:08X}{mode:08X}{0:08X}{0:08X}{nlink:08X}{0:08X}"
            f"{size:08X}{0:08X}{0:08X}{0:08X}{0:08X}{len(name_bytes):08X}{0:08X}"
        ).encode("ascii")
        buf.write(header)
        buf.write(name_bytes)
        while buf.tell() % 4 != 0:
            buf.write(b"\x00")
        if payload:
            buf.write(payload)
            while buf.tell() % 4 != 0:
                buf.write(b"\x00")
        ino += 1

    trailer = b"TRAILER!!\x00"
    header = (
        f"070701{ino:08X}{0:08X}{0:08X}{0:08X}{1:08X}{0:08X}"
        f"{0:08X}{0:08X}{0:08X}{0:08X}{0:08X}{len(trailer):08X}{0:08X}"
    ).encode("ascii")
    buf.write(header)
    buf.write(trailer)
    while buf.tell() % 4 != 0:
        buf.write(b"\x00")

    with gzip.open(out_cpio_gz, "wb", compresslevel=1) as gz:
        gz.write(buf.getvalue())


GUEST_DISK_INIT = r"""#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/bin:/usr/sbin:/bin:/sbin
export BLAZE_LIMINE_TIMEOUT=1

mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
insmod /opt/kmods/fat.ko 2>/dev/null || true
insmod /opt/kmods/vfat.ko 2>/dev/null || true
mkdir -p /sysroot /run /tmp /boot

CMDLINE=$(cat /proc/cmdline)
echo "[GUEST] cmdline=$CMDLINE"

if echo "$CMDLINE" | grep -q 'systemd.unit=blaze-recovery-gui.target'; then
    echo "BERE_RECOVERY_BOOTED"
    ! echo "$CMDLINE" | grep -q 'root_old_' \
        || { echo "FAIL Test E: BERE booted with stale leftover root_old subvol: $CMDLINE"; exit 1; }
    mount /dev/vda1 /boot
    echo "[GUEST] limine.conf on BERE boot:"
    grep -E '^(default_entry|remember_last_entry|timeout):' /boot/EFI/limine/limine.conf || true
    umount /boot
    echo "TEST_E_REAL_LIMINE_PASS"
    echo "STAGE6_LIMINE_KVM_ALL_PASS"
    sync
    echo 1 > /proc/sys/kernel/sysrq
    echo o > /proc/sysrq-trigger
    while :; do :; done
fi

ROOTFLAGS="subvol=root"
for tok in $CMDLINE; do
    case "$tok" in
        rootflags=*) ROOTFLAGS="${tok#rootflags=}" ;;
    esac
done

MOUNT_MODE="rw"
for tok in $CMDLINE; do
    if [ "$tok" = "ro" ]; then
        MOUNT_MODE="ro"
    elif [ "$tok" = "rw" ]; then
        MOUNT_MODE="rw"
    fi
done

echo "[GUEST] mounting /dev/vda3 ($MOUNT_MODE,$ROOTFLAGS)"
mount -o "${MOUNT_MODE},${ROOTFLAGS},compress=zstd:1" /dev/vda3 /sysroot
mount -o rw /dev/vda2 /sysroot/boot
mkdir -p /sysroot/boot/efi
mount -o rw /dev/vda1 /sysroot/boot/efi
mount -o rw,subvol=home /dev/vda3 /sysroot/home
mount -o rw,subvol=var-log /dev/vda3 /sysroot/var/log
mount -o rw,subvol=var-lib-blaze /dev/vda3 /sysroot/var/lib/blaze
mount --bind /dev /sysroot/dev
mount --bind /proc /sysroot/proc
mount --bind /sys /sysroot/sys
mount -t tmpfs tmpfs /sysroot/run
mount -t tmpfs tmpfs /sysroot/tmp

STAGE_FILE="/sysroot/var/lib/blaze/stage6-phase"
PHASE=$(cat "$STAGE_FILE" 2>/dev/null || echo "unset")
echo "[GUEST] active phase=$PHASE"

poweroff_clean() {
    sync
    umount /sysroot/tmp /sysroot/run /sysroot/sys /sysroot/proc /sysroot/dev \
           /sysroot/var/lib/blaze /sysroot/var/log /sysroot/home /sysroot/boot/efi /sysroot/boot /sysroot 2>/dev/null || true
    sync
    echo 1 > /proc/sys/kernel/sysrq
    echo o > /proc/sysrq-trigger
    while :; do :; done
}

reboot_clean() {
    sync
    umount /sysroot/tmp /sysroot/run /sysroot/sys /sysroot/proc /sysroot/dev \
           /sysroot/var/lib/blaze /sysroot/var/log /sysroot/home /sysroot/boot/efi /sysroot/boot /sysroot 2>/dev/null || true
    sync
    echo 1 > /proc/sys/kernel/sysrq
    echo b > /proc/sysrq-trigger
    while :; do :; done
}

trap 'echo "STAGE6_GUEST_FAIL: line=$LINENO status=$?" >&2; poweroff_clean' ERR

case "$PHASE" in
    test_b_happy)
        echo "$MOUNT_MODE:$ROOTFLAGS" | grep -q '^rw:subvol=root$' \
            || { echo "FAIL Test B: expected rw:subvol=root, got $MOUNT_MODE:$ROOTFLAGS"; exit 1; }

        REC_B1=$(chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json reconcile-boot --once-per-boot)
        echo "REC_B1=$REC_B1"
        echo "$REC_B1" | grep -q '"outcome": "trial_attempt_recorded"'
        echo "$REC_B1" | grep -q '"boot_tries": 1'

        REC_B2=$(chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json reconcile-boot --once-per-boot)
        echo "$REC_B2" | grep -q '"boot_tries": 1'

        MG_B=$(chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json mark-good --prune-leftovers)
        echo "MG_B=$MG_B"
        echo "$MG_B" | grep -q '"blaze_txn": "idle"'
        echo "$MG_B" | grep -q '"boot_tries": 0'
        echo "$MG_B" | grep -q '"boot_success": 1'
        grep -q '^default_entry: 1$' /sysroot/boot/efi/EFI/limine/limine.conf \
            || { echo "FAIL Test B: expected default_entry: 1 after mark-good"; exit 1; }
        echo "TEST_B_REAL_LIMINE_PASS"

        # Arm Test C (T1b power-cut): txn-begin must pre-arm default_entry: 2 BEFORE reboot!
        chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json txn-begin --id gen-cut >/dev/null
        grep -q '^default_entry: 2$' /sysroot/boot/efi/EFI/limine/limine.conf \
            || { echo "FAIL Test C prep: txn-begin did not pre-arm default_entry: 2"; exit 1; }
        echo "CORRUPT_POWERCUT_ROOT" > /sysroot/etc/corrupt-powercut
        rm -f /sysroot/etc/root-ok
        echo "test_c_boot1_snapshot" > "$STAGE_FILE"
        poweroff_clean
        ;;
    test_c_boot1_snapshot)
        echo "$MOUNT_MODE:$ROOTFLAGS" | grep -q '^ro:.*blaze-snapshots/gen-v3' \
            || { echo "FAIL Test C1: expected ro snapshot mount, got $MOUNT_MODE:$ROOTFLAGS"; exit 1; }
        grep -q 'blaze.snapshot_gen=gen-v3' /proc/cmdline \
            || { echo "FAIL Test C1: expected blaze.snapshot_gen=gen-v3 on cmdline"; exit 1; }

        REC_C1=$(chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json reconcile-boot --once-per-boot)
        echo "REC_C1=$REC_C1"
        echo "$REC_C1" | grep -q '"outcome": "rolled_back_power_cut"'
        echo "$REC_C1" | grep -q '"booted_from_snapshot": true'
        echo "$REC_C1" | grep -q '"reboot_recommended": true'
        grep -q '^default_entry: 1$' /sysroot/boot/efi/EFI/limine/limine.conf \
            || { echo "FAIL Test C1: limine.conf not reset to default_entry: 1"; exit 1; }
        echo "test_c_boot2_restored" > "$STAGE_FILE"
        reboot_clean
        ;;
    test_c_boot2_restored)
        echo "$MOUNT_MODE:$ROOTFLAGS" | grep -q '^rw:subvol=root$' \
            || { echo "FAIL Test C2: expected rw:subvol=root, got $MOUNT_MODE:$ROOTFLAGS"; exit 1; }
        [ ! -e /sysroot/etc/corrupt-powercut ] || { echo "FAIL Test C2: /etc/corrupt-powercut survived"; exit 1; }
        [ -f /sysroot/etc/root-ok ] || { echo "FAIL Test C2: /etc/root-ok missing"; exit 1; }
        chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json mark-good --prune-leftovers >/dev/null
        echo "TEST_C_REAL_LIMINE_PASS"

        # Arm Test D (T5 early-userspace/service crash across TRIAL(2) boots)
        chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json txn-begin --id gen-bad-svc --tries 2 >/dev/null
        echo "BAD_SERVICE_CRASH" > /sysroot/etc/service-crash-marker
        COM_D=$(chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json txn-commit --gen gen-bad-svc --no-driver-gate)
        echo "COM_D=$COM_D"
        echo "$COM_D" | grep -q '"boot_tries": 2'
        grep -q '^default_entry: 1$' /sysroot/boot/efi/EFI/limine/limine.conf \
            || { echo "FAIL Test D prep: expected default_entry: 1"; exit 1; }
        echo "test_d_trial_loop" > "$STAGE_FILE"
        poweroff_clean
        ;;
    test_d_trial_loop)
        if echo "$ROOTFLAGS" | grep -q 'blaze-snapshots/gen-v3'; then
            echo "$MOUNT_MODE:$ROOTFLAGS" | grep -q '^ro:.*blaze-snapshots/gen-v3' \
                || { echo "FAIL Test D3: expected ro snapshot mount, got $MOUNT_MODE:$ROOTFLAGS"; exit 1; }
            REC_D3=$(chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json reconcile-boot --once-per-boot)
            echo "REC_D3=$REC_D3"
            echo "$REC_D3" | grep -q '"outcome": "rolled_back_trial_exhausted"'
            echo "$REC_D3" | grep -q '"rolled_back_from": "gen-bad-svc"'
            echo "$REC_D3" | grep -q '"reboot_recommended": true'
            grep -q '^default_entry: 1$' /sysroot/boot/efi/EFI/limine/limine.conf \
                || { echo "FAIL Test D3: default_entry not reset to 1"; exit 1; }
            echo "test_d_restored" > "$STAGE_FILE"
            reboot_clean
        fi

        echo "$MOUNT_MODE:$ROOTFLAGS" | grep -q '^rw:subvol=root$' \
            || { echo "FAIL Test D1/D2: expected rw:subvol=root"; exit 1; }
        REC_D=$(chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json reconcile-boot --once-per-boot)
        echo "REC_D=$REC_D"
        echo "$REC_D" | grep -q '"outcome": "trial_attempt_recorded"'

        if echo "$REC_D" | grep -q '"boot_tries": 1'; then
            echo "[GUEST] Trial boot 1 recorded (2 -> 1); simulating service crash before mark-good"
            grep -q '^default_entry: 1$' /sysroot/boot/efi/EFI/limine/limine.conf \
                || { echo "FAIL Test D1: default_entry should still be 1 after boot 1"; exit 1; }
            reboot_clean
        fi

        echo "$REC_D" | grep -q '"boot_tries": 0' \
            || { echo "FAIL Test D2: expected boot_tries=0 on final trial boot"; exit 1; }
        echo "[GUEST] Trial boot 2 recorded (1 -> 0); verifying Limine fallback pre-armed to entry 2"
        grep -q '^default_entry: 2$' /sysroot/boot/efi/EFI/limine/limine.conf \
            || { echo "FAIL Test D2: final trial attempt did not pre-arm default_entry: 2"; exit 1; }
        reboot_clean
        ;;
    test_d_restored)
        echo "$MOUNT_MODE:$ROOTFLAGS" | grep -q '^rw:subvol=root$' \
            || { echo "FAIL Test D4: expected rw:subvol=root, got $MOUNT_MODE:$ROOTFLAGS"; exit 1; }
        [ ! -e /sysroot/etc/service-crash-marker ] || { echo "FAIL Test D4: /etc/service-crash-marker survived"; exit 1; }
        grep -q '"status": "bad"' /sysroot/var/lib/blaze/generations/gen-bad-svc/manifest.json \
            || { echo "FAIL Test D4: gen-bad-svc not marked bad"; exit 1; }
        chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json mark-good --prune-leftovers >/dev/null
        chroot /sysroot blaze-gen --json verify-events | grep -q '"verified_events":' \
            || { echo "FAIL Test D4: verify-events failed"; exit 1; }
        echo "TEST_D_REAL_LIMINE_PASS"

        # Arm Test E (T9 second fault while post_rollback_guard_gen is active -> BERE via Limine)
        chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json txn-begin --id gen-t9 >/dev/null
        chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json txn-commit --gen gen-t9 --no-driver-gate >/dev/null
        # Fault 1 rolls back gen-t9 -> gen-v3 and sets post_rollback_guard_gen = gen-v3
        REC_T9_1=$(chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json reconcile-boot --fail "first fault")
        echo "$REC_T9_1" | grep -q '"outcome": "rolled_back_health_failed"'
        # Fault 2 hits post_rollback_guard_gen -> exit 7 + arms default_entry to BERE index!
        rc=0
        chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json reconcile-boot --fail "second fault under limine" >/dev/null 2>&1 || rc=$?
        [ "$rc" -eq 7 ] || { echo "FAIL Test E prep: expected EXIT_BERE_ESCALATION (7), got $rc"; exit 1; }
        BERE_IDX=$(chroot /sysroot env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json limine-sync | grep -o '"bere_entry_index": [0-9]*' | awk '{print $2}')
        grep -q "^default_entry: ${BERE_IDX}$" /sysroot/boot/efi/EFI/limine/limine.conf \
            || { echo "FAIL Test E prep: limine.conf default_entry not armed to BERE index ${BERE_IDX}"; exit 1; }
        echo "test_e_expect_bere" > "$STAGE_FILE"
        poweroff_clean
        ;;
    *)
        echo "FAIL unexpected phase=$PHASE" >&2
        exit 1
        ;;
esac
"""

BUILDER_INIT = r"""#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/bin:/usr/sbin:/bin:/sbin
export BLAZE_LIMINE_TIMEOUT=1

fail() {
    echo "STAGE6_KVM_FAIL: $*" >&2
    exit 1
}
trap 'echo "STAGE6_KVM_FAIL: line $LINENO status $?" >&2' ERR

mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
ln -sfn /proc/self/fd /dev/fd
insmod /opt/kmods/fat.ko 2>/dev/null || true
insmod /opt/kmods/vfat.ko 2>/dev/null || true
mkdir -p /run /tmp /target /mnt/top

echo "=== Partition /dev/vda (FAT32 ESP + ext4 /boot + Btrfs v2 /) & install Limine 12.9.0 ==="
sfdisk --quiet /dev/vda << 'SFDISK'
label: gpt
size=256M, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B
size=768M, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4
type=0FC63DAF-8483-4772-8E79-3D69D8477DE4
SFDISK
while [ ! -b /dev/vda3 ]; do :; done

mkfs.vfat -F 32 -n BLAZE_ESP /dev/vda1 >/dev/null
mkfs.ext4 -q -F -L BLAZE_BOOT /dev/vda2
mkfs.btrfs -q -f -L BLAZE_ROOT /dev/vda3

mount /dev/vda3 /mnt/top
for sv in root home var-log var-lib-blaze var-lib-flatpak var-lib-containers var-lib-libvirt; do
    btrfs subvolume create "/mnt/top/${sv}" >/dev/null
done
umount /mnt/top

mount -o subvol=root,compress=zstd:1 /dev/vda3 /target
mkdir -p /target/{boot,home,dev,proc,sys,tmp,run,var/log,var/lib/blaze,var/lib/flatpak,var/lib/containers,var/lib/libvirt,etc/blazeos,etc/default,etc/blaze-dracut,usr/bin,usr/sbin,usr/lib,usr/lib64,usr/share/limine}
mount /dev/vda2 /target/boot
mkdir -p /target/boot/efi /target/boot/loader/entries
mount /dev/vda1 /target/boot/efi
mount -o subvol=home /dev/vda3 /target/home
mount -o subvol=var-log /dev/vda3 /target/var/log
mount -o subvol=var-lib-blaze /dev/vda3 /target/var/lib/blaze

cp -a /usr/bin/* /target/usr/bin/
cp -a /usr/lib64/* /target/usr/lib64/
cp -a /opt/stage6/BOOTX64.EFI /target/usr/share/limine/BOOTX64.EFI
cp -a /opt/stage6/blaze-bootloader /target/usr/bin/blaze-bootloader
chmod 0755 /target/usr/bin/blaze-bootloader
ln -sfn bin /target/usr/sbin
ln -sfn usr/bin /target/bin
ln -sfn usr/sbin /target/sbin
ln -sfn usr/lib /target/lib
ln -sfn usr/lib64 /target/lib64

printf '11112222333344445555666677778888\n' > /target/etc/machine-id
printf '2\n' > /target/etc/blazeos/layout_version
printf 'NAME=BlazeOS\nVERSION_ID=45\n' > /target/etc/os-release
printf 'LABEL=BLAZE_ROOT / btrfs subvol=root,compress=zstd:1 0 0\nLABEL=BLAZE_BOOT /boot ext4 defaults 0 2\nLABEL=BLAZE_ESP /boot/efi vfat umask=0077 0 2\n' > /target/etc/fstab
printf 'GRUB_CMDLINE_LINUX="ro quiet console=ttyS0"\n' > /target/etc/default/grub
echo "OK_ROOT" > /target/etc/root-ok

cp -f /opt/stage6/vmlinuz-host /target/boot/vmlinuz-__KVER__
cp -f /opt/stage6/guest-initramfs.img /target/boot/initramfs-__KVER__.img
cat > /target/boot/loader/entries/11112222333344445555666677778888-__KVER__.conf << 'BLS1'
title BlazeOS (__KVER__)
version __KVER__
id 11112222333344445555666677778888-__KVER__
linux /vmlinuz-__KVER__
initrd /initramfs-__KVER__.img
options root=LABEL=BLAZE_ROOT rw console=ttyS0 rootflags=subvol=root
BLS1

mount --bind /dev /target/dev
mount --bind /proc /target/proc
mount --bind /sys /target/sys

echo "=== Test A: Switch to Limine, verify degraded disclosure & ESP slot deduplication ==="
BL_OUT=$(chroot /target env BLAZE_LIMINE_TIMEOUT=1 blaze-bootloader switch-to-limine)
echo "$BL_OUT" | grep -q 'kısıtlı erken-kullanıcı-alanı' \
    || fail "Test A: blaze-bootloader did not emit degraded notice"
[ -f /target/boot/efi/EFI/limine/BOOTX64.EFI ] || fail "Test A: BOOTX64.EFI missing on ESP"
[ -f /target/boot/efi/EFI/BOOT/BOOTX64.EFI ] || fail "Test A: EFI fallback BOOTX64.EFI missing on ESP"
[ "$(cat /target/etc/blazeos-bootloader-choice | tr -d ' \n\r')" = "limine" ] || fail "Test A: bootloader choice not persisted"

# Create gen-v1 (GOOD) and gen-v2 (GOOD) sharing the same kernel -> must deduplicate to 1 ESP slot!
chroot /target env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json txn-begin --id gen-v1 >/dev/null
chroot /target env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json txn-commit --gen gen-v1 --no-driver-gate >/dev/null
chroot /target env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json mark-good >/dev/null

chroot /target env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json txn-begin --id gen-v2 >/dev/null
chroot /target env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json txn-commit --gen gen-v2 --no-driver-gate >/dev/null
chroot /target env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json mark-good >/dev/null

SLOT_COUNT=$(find /target/boot/efi/blazeos/kernels -mindepth 1 -maxdepth 1 -type d | wc -l)
echo "ESP_KERNEL_SLOTS_FOR_2_GENS=$SLOT_COUNT"
[ "$SLOT_COUNT" -eq 1 ] || fail "Test A: expected 1 deduplicated ESP kernel slot for 2 generations, got $SLOT_COUNT"

ST_A=$(chroot /target env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json status)
echo "$ST_A" | grep -q '"adapter_kind": "limine_degraded"' || fail "Test A: adapter_kind not limine_degraded"
echo "$ST_A" | grep -q '"degraded_mode": true' || fail "Test A: degraded_mode not true"
echo "$ST_A" | grep -q '"esp_vfat_supported": true' || fail "Test A: esp_vfat_supported not true"

# Arm gen-v3 as TRIAL(2) for real UEFI Limine Test B boot
COM_V3=$(chroot /target env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json txn-begin --id gen-v3 >/dev/null && chroot /target env BLAZE_LIMINE_TIMEOUT=1 blaze-bootctl --btrfs-device /dev/vda3 --json txn-commit --gen gen-v3 --no-driver-gate)
echo "$COM_V3" | grep -q '"boot_tries": 2' || fail "Test A: gen-v3 commit did not arm boot_tries=2"

grep -q '^remember_last_entry: no$' /target/boot/efi/EFI/limine/limine.conf || fail "Test A: missing remember_last_entry: no"
grep -q '^default_entry: 1$' /target/boot/efi/EFI/limine/limine.conf || fail "Test A: expected default_entry: 1 after txn-commit"
grep -q 'blaze.snapshot_gen=gen-v2' /target/boot/efi/EFI/limine/limine.conf || fail "Test A: missing gen-v2 fallback snapshot in limine.conf"

echo "test_b_happy" > /target/var/lib/blaze/stage6-phase
sync
umount /target/sys /target/proc /target/dev /target/var/lib/blaze /target/var/log /target/home /target/boot/efi /target/boot /target
sync
echo "TEST_A_PASS"
"""


def run_qemu(qemu_args: list[str], tmp_dir: Path, timeout: int = 120) -> str:
    cmd = [
        "podman",
        "run",
        "--rm",
        "--privileged",
        "--security-opt",
        "label=disable",
        "-v",
        f"{tmp_dir}:{tmp_dir}:Z",
        QEMU_IMAGE,
        "qemu-system-x86_64",
        "-m",
        "1024",
        "-smp",
        "2",
        "-cpu",
        "host",
        "-machine",
        "q35,accel=kvm",
        "-nographic",
        "-no-user-config",
        "-nic",
        "none",
        *qemu_args,
    ]
    try:
        res = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, check=False)
    except subprocess.TimeoutExpired as exc:
        out = (exc.stdout or b"").decode("utf-8", errors="replace") if isinstance(exc.stdout, bytes) else (exc.stdout or "")
        err = (exc.stderr or b"").decode("utf-8", errors="replace") if isinstance(exc.stderr, bytes) else (exc.stderr or "")
        raise RuntimeError(f"QEMU timed out after {timeout}s:\n{out[-3000:]}\n---STDERR---\n{err[-1000:]}") from exc
    combined = res.stdout + ("\n---STDERR---\n" + res.stderr if res.stderr.strip() else "")
    if res.returncode != 0:
        raise RuntimeError(f"QEMU failed (rc={res.returncode}):\n{combined[-4000:]}")
    return combined


def prepare_ovmf_vars(out_vars: Path) -> None:
    cmd = [
        "podman",
        "run",
        "--rm",
        "--entrypoint",
        "/bin/cat",
        QEMU_IMAGE,
        "/usr/share/edk2/ovmf/OVMF_VARS.fd",
    ]
    res = subprocess.run(cmd, capture_output=True, check=True)
    out_vars.write_bytes(res.stdout)


def install_vfat_kmods(stage: Path, kver: str) -> None:
    kmod_dir = stage / "opt/kmods"
    kmod_dir.mkdir(parents=True, exist_ok=True)
    for mod in ("fat", "vfat"):
        xz_path = Path(f"/usr/lib/modules/{kver}/kernel/fs/fat/{mod}.ko.xz")
        raw_path = Path(f"/usr/lib/modules/{kver}/kernel/fs/fat/{mod}.ko")
        dst = kmod_dir / f"{mod}.ko"
        if xz_path.is_file():
            dst.write_bytes(lzma.decompress(xz_path.read_bytes()))
        elif raw_path.is_file():
            shutil.copy2(raw_path, dst)
        else:
            raise RuntimeError(f"Missing required kernel module {mod} for {kver}")


def main() -> int:
    if not Path("/dev/kvm").exists():
        print("FATAL: /dev/kvm is required for Stage 6 UEFI Limine KVM verification", file=sys.stderr)
        return 1
    for p in [*RUST_BINS, LIMINE_EFI, BLAZE_BOOTLOADER]:
        if not p.is_file():
            print(f"FATAL: Missing required artifact {p}; run release build first", file=sys.stderr)
            return 1

    kver, kpath = detect_host_kernel()
    print(f"Using kernel: {kpath} ({kver})")

    with tempfile.TemporaryDirectory(prefix="blaze-stage6-kvm-") as td:
        work = Path(td)
        ovmf_vars = work / "OVMF_VARS.fd"
        prepare_ovmf_vars(ovmf_vars)

        # Build guest disk initramfs
        guest_stage = work / "guest_stage"
        init_stage_dirs(guest_stage)
        guest_tools = [Path(t) for t in HOST_TOOLS if Path(t).exists()] + list(RUST_BINS)
        for tp in guest_tools:
            if tp.parent == RELEASE_DIR:
                dst = guest_stage / "usr/bin" / tp.name
                dst.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(tp, dst)
            else:
                copy_with_symlinks(guest_stage, tp)
        for lib in resolve_shared_libs(guest_tools):
            copy_with_symlinks(guest_stage, lib)
        install_vfat_kmods(guest_stage, kver)
        (guest_stage / "init").write_text(GUEST_DISK_INIT.replace("__KVER__", kver), encoding="utf-8")
        (guest_stage / "init").chmod(0o755)
        guest_img = work / "guest-initramfs.img"
        build_newc_cpio(guest_stage, guest_img)

        # Build provisioner initramfs
        bstage = work / "builder_stage"
        init_stage_dirs(bstage)
        for tp in guest_tools:
            if tp.parent == RELEASE_DIR:
                dst = bstage / "usr/bin" / tp.name
                dst.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(tp, dst)
            else:
                copy_with_symlinks(bstage, tp)
        for lib in resolve_shared_libs(guest_tools):
            copy_with_symlinks(bstage, lib)
        install_vfat_kmods(bstage, kver)

        opt_s6 = bstage / "opt/stage6"
        opt_s6.mkdir(parents=True, exist_ok=True)
        shutil.copy2(kpath, opt_s6 / "vmlinuz-host")
        shutil.copy2(guest_img, opt_s6 / "guest-initramfs.img")
        shutil.copy2(LIMINE_EFI, opt_s6 / "BOOTX64.EFI")
        shutil.copy2(BLAZE_BOOTLOADER, opt_s6 / "blaze-bootloader")
        (bstage / "init").write_text(BUILDER_INIT.replace("__KVER__", kver), encoding="utf-8")
        (bstage / "init").chmod(0o755)
        builder_img = work / "builder-initramfs.img"
        build_newc_cpio(bstage, builder_img)

        main_disk = work / "disk.raw"
        with open(main_disk, "wb") as f:
            f.truncate(14 * 1024 * 1024 * 1024)

        work_kernel = work / "vmlinuz"
        shutil.copy2(kpath, work_kernel)

        t0 = time.monotonic()
        print("Phase 1: Provisioning GPT + FAT32 ESP + ext4 /boot + Btrfs / + Limine 12.9.0...")
        out_a = run_qemu(
            [
                "-kernel", str(work_kernel),
                "-initrd", str(builder_img),
                "-append", "console=ttyS0 panic=1 rdinit=/init",
                "-drive", f"file={main_disk},format=raw,if=virtio",
                "-no-reboot",
            ],
            work,
            timeout=90,
        )
        if "TEST_A_PASS" not in out_a:
            print(out_a[-4000:])
            raise RuntimeError("Phase 1 / Test A failed")
        print("  -> TEST_A_PASS")

        ovmf_args = [
            "-drive", "if=pflash,format=raw,readonly=on,file=/usr/share/edk2/ovmf/OVMF_CODE.fd",
            "-drive", f"if=pflash,format=raw,file={ovmf_vars}",
            "-drive", f"if=none,id=hd0,format=raw,file={main_disk}",
            "-device", "virtio-blk-pci,drive=hd0,bootindex=1",
        ]

        for label, marker in [
            ("Test B (Happy TRIAL(2)->GOOD via real UEFI Limine 12.9.0)", "TEST_B_REAL_LIMINE_PASS"),
            ("Test C (Power-Cut T1b via real UEFI Limine 12.9.0)", "TEST_C_REAL_LIMINE_PASS"),
            ("Test D (Service-Crash TRIAL(2) Exhaustion via real UEFI Limine 12.9.0)", "TEST_D_REAL_LIMINE_PASS"),
            ("Test E (T9 Loop-Breaker -> BERE via real UEFI Limine 12.9.0)", "STAGE6_LIMINE_KVM_ALL_PASS"),
        ]:
            print(f"Phase 2: Booting disk directly via UEFI OVMF -> Limine 12.9.0 for {label}...")
            out = run_qemu(ovmf_args, work, timeout=120)
            for line in out.splitlines():
                if any(tag in line for tag in ("[GUEST]", "REC_", "MG_", "COM_", "PASS", "BERE_RECOVERY_BOOTED")):
                    print(" ", line)
            if marker not in out:
                print(out[-4000:])
                raise RuntimeError(f"{label} failed: marker {marker!r} missing")

        elapsed = time.monotonic() - t0
        print(f"Real Stage 6 UEFI Limine 12.9.0 KVM verification PASSED in {elapsed:.1f}s")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
