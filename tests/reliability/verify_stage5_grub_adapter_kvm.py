#!/usr/bin/env python3
"""Real GNU GRUB2 (i386-pc) + Linux kernel KVM end-to-end verification for Stage 5.

Exercises without any `-kernel` bypass on Phase 2 boots (SeaBIOS -> MBR -> GRUB2 -> blscfg -> Linux):
  Test A: `blaze-bootctl grub-sync` ext4 vs btrfs `save_env` detection, `08_fallback_counting`
          neutralization, `grub2-script-check` validation, hash-gated `grub2-mkconfig` skip, and
          `<machine-id>-0-blaze-snap-*` BLS sort order below live kernels across 00xx..ffxx IDs.
  Test B: Happy `TRIAL(2) -> GOOD` via real GRUB2 pre-boot `boot_tries` decrement (2 -> 1),
          `blaze-bootctl reconcile-boot --once-per-boot` idempotency, and `mark-good`.
  Test C (T1b/T1c): Mid-update power cut (`blaze_txn=pending` + broken `subvol=root`) -> real GRUB2
          `09_berp` automatically selects `ro` snapshot `<mid>-0-blaze-snap-gen-v2`, `reconcile-boot`
          swaps `subvol=root` back cleanly and reboots into writable `subvol=root`.
  Test D (T2): Double early initramfs panic (`TRIAL(2)`) before mounting `/var/lib/blaze` ->
          real GRUB2 decrements 2 -> 1 -> 0 -> selects fallback snapshot on boot 3 -> restores
          `subvol=root` and `saved_entry` -> marks `gen-panic` `bad` and verifies `events.jsonl`.
  Test E (T9 + next_entry): `next_entry` (`boot_once=true`) one-shot snapshot boot while `idle`,
          then T9 `boot_counter=3` loop-breaker auto-boots `"BlazeOS Recovery Environment (BERE - Powered by BERP)"`.
"""
from __future__ import annotations

import gzip
import io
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
    "/usr/bin/grub2-editenv",
    "/usr/bin/grub2-install",
    "/usr/bin/grub2-mkconfig",
    "/usr/bin/grub2-mkrelpath",
    "/usr/bin/grub2-probe",
    "/usr/bin/grub2-script-check",
    "/usr/bin/head",
    "/usr/bin/id",
    "/usr/bin/ln",
    "/usr/bin/ls",
    "/usr/bin/mkdir",
    "/usr/bin/mkfs.btrfs",
    "/usr/bin/mkfs.ext4",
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
    for d in ["usr/bin", "usr/lib", "usr/lib64", "usr/share/grub", "dev", "proc", "sys", "etc", "tmp", "run"]:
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


GRUB_00_HEADER = r"""#!/usr/bin/sh
cat << 'EOF'
set pager=0
serial --unit=0 --speed=115200
terminal_input serial console
terminal_output serial console
if [ -f ${config_directory}/grubenv ]; then
  load_env -f ${config_directory}/grubenv
elif [ -s $prefix/grubenv ]; then
  load_env
fi
if [ "${next_entry}" ]; then
  set default="${next_entry}"
  set next_entry=
  save_env next_entry
  set boot_once=true
elif [ -n "${saved_entry}" ]; then
  set default="${saved_entry}"
else
  set default="0"
fi
set timeout=0
EOF
"""

GRUB_10_LINUX = r"""#!/usr/bin/sh
BOOT_UUID=$(grub2-probe --target=fs_uuid /boot 2>/dev/null || blkid -s UUID -o value "$(findmnt -no SOURCE /boot 2>/dev/null)" 2>/dev/null || true)
cat << EOF
if [ -n "${BOOT_UUID}" ]; then
  insmod part_gpt
  insmod ext2
  insmod search_fs_uuid
  search --no-floppy --fs-uuid --set=root ${BOOT_UUID}
fi
insmod blscfg
blscfg
EOF
"""

GRUB_10_RESET = r"""#!/usr/bin/sh
cat << 'EOF'
set boot_success=0
save_env boot_success
EOF
"""

GRUB_99_BERP_TEST = r"""#!/usr/bin/sh
BOOT_UUID=$(grub2-probe --target=fs_uuid /boot 2>/dev/null || blkid -s UUID -o value "$(findmnt -no SOURCE /boot 2>/dev/null)" 2>/dev/null || true)
cat << EOF
menuentry "BlazeOS Recovery Environment (BERE - Powered by BERP)" --id bere-gui {
  insmod gzio
  insmod part_gpt
  insmod ext2
  search --no-floppy --fs-uuid --set=root ${BOOT_UUID}
  linux /vmlinuz-__KVER__ root=LABEL=BLAZE_ROOT ro console=ttyS0 rootflags=subvol=root systemd.unit=blaze-recovery-gui.target
  initrd /initramfs-__KVER__.img
}
EOF
"""

GUEST_DISK_INIT = r"""#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/bin:/usr/sbin:/bin:/sbin

mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
mkdir -p /sysroot /run /tmp /boot

CMDLINE=$(cat /proc/cmdline)
echo "[GUEST] cmdline=$CMDLINE"

if echo "$CMDLINE" | grep -q 'systemd.unit=blaze-recovery-gui.target'; then
    echo "BERE_RECOVERY_BOOTED"
    mount /dev/vda2 /boot
    echo "[GUEST] grubenv on BERE boot:"
    grub2-editenv /boot/grub2/grubenv list
    umount /boot
    echo "TEST_E_REAL_GRUB_PASS"
    echo "STAGE5_GRUB_KVM_ALL_PASS"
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
mount -o rw,subvol=home /dev/vda3 /sysroot/home
mount -o rw,subvol=var-log /dev/vda3 /sysroot/var/log
mount -o rw,subvol=var-lib-blaze /dev/vda3 /sysroot/var/lib/blaze
mount --bind /dev /sysroot/dev
mount --bind /proc /sysroot/proc
mount --bind /sys /sysroot/sys
mount -t tmpfs tmpfs /sysroot/run
mount -t tmpfs tmpfs /sysroot/tmp

STAGE_FILE="/sysroot/var/lib/blaze/stage5-phase"
PHASE=$(cat "$STAGE_FILE" 2>/dev/null || echo "unset")
echo "[GUEST] active phase=$PHASE"

poweroff_clean() {
    sync
    umount /sysroot/tmp /sysroot/run /sysroot/sys /sysroot/proc /sysroot/dev \
           /sysroot/var/lib/blaze /sysroot/var/log /sysroot/home /sysroot/boot /sysroot 2>/dev/null || true
    sync
    echo 1 > /proc/sys/kernel/sysrq
    echo o > /proc/sysrq-trigger
    while :; do :; done
}

reboot_clean() {
    sync
    umount /sysroot/tmp /sysroot/run /sysroot/sys /sysroot/proc /sysroot/dev \
           /sysroot/var/lib/blaze /sysroot/var/log /sysroot/home /sysroot/boot /sysroot 2>/dev/null || true
    sync
    echo 1 > /proc/sys/kernel/sysrq
    echo b > /proc/sysrq-trigger
    while :; do :; done
}

case "$PHASE" in
    test_b_happy)
        chroot /sysroot grub2-editenv /boot/grub2/grubenv list | grep -q '^boot_tries=1$' \
            || { echo "FAIL Test B: expected GRUB to decrement boot_tries 2 -> 1"; exit 1; }
        chroot /sysroot grub2-editenv /boot/grub2/grubenv list | grep -q '^blaze_boot_mode=trial$' \
            || { echo "FAIL Test B: expected blaze_boot_mode=trial"; exit 1; }

        REC1=$(chroot /sysroot blaze-bootctl --btrfs-device /dev/vda3 --json reconcile-boot --once-per-boot)
        echo "REC_B1=$REC1"
        echo "$REC1" | grep -q '"outcome": "trial_attempt_recorded"'
        echo "$REC1" | grep -q '"boot_tries": 1'

        # Verify --once-per-boot second invocation on same boot does not consume another try.
        REC2=$(chroot /sysroot blaze-bootctl --btrfs-device /dev/vda3 --json reconcile-boot --once-per-boot)
        echo "$REC2" | grep -q '"boot_tries": 1'

        MG_B=$(chroot /sysroot blaze-bootctl --btrfs-device /dev/vda3 --json mark-good --prune-leftovers)
        echo "MG_B=$MG_B"
        echo "$MG_B" | grep -q '"blaze_txn": "idle"'
        echo "$MG_B" | grep -q '"boot_tries": 0'
        echo "$MG_B" | grep -q '"boot_success": 1'
        echo "TEST_B_REAL_GRUB_PASS"

        # Arm Test C (T1b mid-update power cut with corrupted subvol=root marker)
        chroot /sysroot blaze-bootctl --btrfs-device /dev/vda3 --json txn-begin --id gen-cut >/dev/null
        echo "CORRUPT_POWERCUT_ROOT" > /sysroot/etc/corrupt-powercut
        rm -f /sysroot/etc/root-ok
        echo "test_c_boot1_snapshot" > "$STAGE_FILE"
        poweroff_clean
        ;;
    test_c_boot1_snapshot)
        echo "$MOUNT_MODE:$ROOTFLAGS" | grep -q '^ro:.*blaze-snapshots/gen-v2' \
            || { echo "FAIL Test C1: expected ro snapshot mount, got $MOUNT_MODE:$ROOTFLAGS"; exit 1; }
        chroot /sysroot grub2-editenv /boot/grub2/grubenv list | grep -q '^blaze_boot_mode=fallback_powercut$' \
            || { echo "FAIL Test C1: expected blaze_boot_mode=fallback_powercut"; exit 1; }

        REC_C1=$(chroot /sysroot blaze-bootctl --btrfs-device /dev/vda3 --json reconcile-boot --once-per-boot)
        echo "REC_C1=$REC_C1"
        echo "$REC_C1" | grep -q '"outcome": "rolled_back_power_cut"'
        echo "$REC_C1" | grep -q '"booted_from_snapshot": true'
        echo "$REC_C1" | grep -q '"reboot_recommended": true'
        echo "test_c_boot2_restored" > "$STAGE_FILE"
        reboot_clean
        ;;
    test_c_boot2_restored)
        echo "$MOUNT_MODE:$ROOTFLAGS" | grep -q '^rw:subvol=root$' \
            || { echo "FAIL Test C2: expected rw:subvol=root, got $MOUNT_MODE:$ROOTFLAGS"; exit 1; }
        [ ! -e /sysroot/etc/corrupt-powercut ] || { echo "FAIL Test C2: /etc/corrupt-powercut survived"; exit 1; }
        [ -f /sysroot/etc/root-ok ] || { echo "FAIL Test C2: /etc/root-ok missing"; exit 1; }
        chroot /sysroot blaze-bootctl --btrfs-device /dev/vda3 --json mark-good --prune-leftovers >/dev/null
        echo "TEST_C_REAL_GRUB_PASS"

        # Arm Test D (TRIAL(2) commit with an early-panicking kernel/initramfs)
        chroot /sysroot blaze-bootctl --btrfs-device /dev/vda3 --json txn-begin --id gen-panic >/dev/null
        echo "PANIC_ROOT_SHOULD_ROLLBACK" > /sysroot/etc/panic-marker
        K_PANIC="__KVER__-panic"
        cp -f /sysroot/boot/vmlinuz-__KVER__ "/sysroot/boot/vmlinuz-${K_PANIC}"
        cp -f /tmp/panic-initramfs.img "/sysroot/boot/initramfs-${K_PANIC}.img" 2>/dev/null || cp -f /sysroot/boot/initramfs-panic.img "/sysroot/boot/initramfs-${K_PANIC}.img"
        cat > "/sysroot/boot/loader/entries/11112222333344445555666677778888-${K_PANIC}.conf" << BLSP
title Blaze Panic (${K_PANIC})
version ${K_PANIC}
id 11112222333344445555666677778888-${K_PANIC}
linux /vmlinuz-${K_PANIC}
initrd /initramfs-${K_PANIC}.img
options root=LABEL=BLAZE_ROOT rw console=ttyS0 rootflags=subvol=root
BLSP
        COM_D=$(chroot /sysroot blaze-bootctl --btrfs-device /dev/vda3 --json txn-commit --gen gen-panic --kernel "${K_PANIC}" --no-driver-gate)
        echo "COM_D=$COM_D"
        echo "$COM_D" | grep -q '"boot_tries": 2'
        echo "test_d_boot1_snapshot" > "$STAGE_FILE"
        poweroff_clean
        ;;
    test_d_boot1_snapshot)
        echo "$MOUNT_MODE:$ROOTFLAGS" | grep -q '^ro:.*blaze-snapshots/gen-v2' \
            || { echo "FAIL Test D1: expected ro snapshot after double panic, got $MOUNT_MODE:$ROOTFLAGS"; exit 1; }
        chroot /sysroot grub2-editenv /boot/grub2/grubenv list | grep -q '^blaze_boot_mode=fallback_exhausted$' \
            || { echo "FAIL Test D1: expected blaze_boot_mode=fallback_exhausted"; exit 1; }
        chroot /sysroot grub2-editenv /boot/grub2/grubenv list | grep -q '^boot_tries=0$' \
            || { echo "FAIL Test D1: expected boot_tries=0"; exit 1; }

        REC_D1=$(chroot /sysroot blaze-bootctl --btrfs-device /dev/vda3 --json reconcile-boot --once-per-boot)
        echo "REC_D1=$REC_D1"
        echo "$REC_D1" | grep -q '"outcome": "rolled_back_trial_exhausted"'
        echo "$REC_D1" | grep -q '"rolled_back_from": "gen-panic"'
        echo "$REC_D1" | grep -q '"reboot_recommended": true'
        chroot /sysroot grub2-editenv /boot/grub2/grubenv list | grep -q '^saved_entry=11112222333344445555666677778888-__KVER__$' \
            || { echo "FAIL Test D1: saved_entry not restored to gen-v2"; exit 1; }
        echo "test_d_boot2_restored" > "$STAGE_FILE"
        reboot_clean
        ;;
    test_d_boot2_restored)
        echo "$MOUNT_MODE:$ROOTFLAGS" | grep -q '^rw:subvol=root$' \
            || { echo "FAIL Test D2: expected rw:subvol=root, got $MOUNT_MODE:$ROOTFLAGS"; exit 1; }
        [ ! -e /sysroot/etc/panic-marker ] || { echo "FAIL Test D2: /etc/panic-marker survived"; exit 1; }
        grep -q '"status": "bad"' /sysroot/var/lib/blaze/generations/gen-panic/manifest.json \
            || { echo "FAIL Test D2: gen-panic not marked bad"; exit 1; }
        chroot /sysroot blaze-bootctl --btrfs-device /dev/vda3 --json mark-good --prune-leftovers >/dev/null
        chroot /sysroot blaze-gen --json verify-events | grep -q '"verified_events":' \
            || { echo "FAIL Test D2: verify-events failed"; exit 1; }
        echo "TEST_D_REAL_GRUB_PASS"

        # Arm Test E boot 1: one-shot next_entry selection while blaze_txn=idle
        chroot /sysroot grub2-editenv /boot/grub2/grubenv set next_entry="11112222333344445555666677778888-0-blaze-snap-gen-v2"
        echo "test_e_next_entry" > "$STAGE_FILE"
        poweroff_clean
        ;;
    test_e_next_entry)
        echo "$MOUNT_MODE:$ROOTFLAGS" | grep -q '^ro:.*blaze-snapshots/gen-v2' \
            || { echo "FAIL Test E1: next_entry did not boot snapshot once"; exit 1; }
        ! chroot /sysroot grub2-editenv /boot/grub2/grubenv list | grep -q '^next_entry=.' \
            || { echo "FAIL Test E1: next_entry was not cleared"; exit 1; }
        echo "NEXT_ENTRY_ONE_SHOT_PASS"

        # Arm Test E boot 2: T9 boot_counter=3 triggers BERE auto-boot via real GRUB2
        chroot /sysroot grub2-editenv /boot/grub2/grubenv set boot_counter=3
        echo "test_e_expect_bere" > "$STAGE_FILE"
        reboot_clean
        ;;
    *)
        echo "FAIL unexpected phase=$PHASE" >&2
        exit 1
        ;;
esac
"""

PANIC_INIT = r"""#!/usr/bin/bash
export PATH=/usr/bin:/bin
mount -t proc proc /proc 2>/dev/null || true
echo "SIMULATED_EARLY_KERNEL_PANIC"
echo 1 > /proc/sys/kernel/sysrq
echo b > /proc/sysrq-trigger
while :; do :; done
"""

BUILDER_INIT = r"""#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/bin:/usr/sbin:/bin:/sbin

fail() {
    echo "STAGE5_KVM_FAIL: $*" >&2
    exit 1
}
trap 'echo "STAGE5_KVM_FAIL: line $LINENO status $?" >&2' ERR

mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
ln -sfn /proc/self/fd /dev/fd
mkdir -p /run /tmp /mnt/btrfs_boot /target /mnt/top

echo "=== Test A1: Btrfs /boot save_env warning check ==="
mkfs.btrfs -q -L BTRFS_BOOT /dev/vdb
mount /dev/vdb /mnt/btrfs_boot
mkdir -p /mnt/btrfs_boot/grub2 /mnt/btrfs_boot/loader/entries
GS_BTRFS=$(blaze-bootctl --target-root / --boot-root /mnt/btrfs_boot --gen-root /tmp/g_btrfs --blaze-state-dir /tmp/s_btrfs --json grub-sync --no-mkconfig)
echo "GS_BTRFS=$GS_BTRFS"
echo "$GS_BTRFS" | grep -q '"boot_fstype": "btrfs"' || fail "Test A1: expected boot_fstype btrfs"
echo "$GS_BTRFS" | grep -q '"grub_save_env_supported": false' || fail "Test A1: expected save_env false on btrfs"
umount /mnt/btrfs_boot

echo "=== Test A2: Partition /dev/vda (BIOS boot + ext4 /boot + Btrfs v2 /) & install real GRUB2 ==="
sfdisk --quiet /dev/vda << 'SFDISK'
label: gpt
size=2M, type=21686148-6449-6E6F-744E-656564454649
size=768M, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4
type=0FC63DAF-8483-4772-8E79-3D69D8477DE4
SFDISK
while [ ! -b /dev/vda3 ]; do :; done

mkfs.ext4 -q -F -L BLAZE_BOOT /dev/vda2
mkfs.btrfs -q -f -L BLAZE_ROOT /dev/vda3

mount /dev/vda3 /mnt/top
for sv in root home var-log var-lib-blaze var-lib-flatpak var-lib-containers var-lib-libvirt; do
    btrfs subvolume create "/mnt/top/${sv}" >/dev/null
done
umount /mnt/top

mount -o subvol=root,compress=zstd:1 /dev/vda3 /target
mkdir -p /target/{boot,home,dev,proc,sys,tmp,run,var/log,var/lib/blaze,var/lib/flatpak,var/lib/containers,var/lib/libvirt,etc/blazeos,etc/default,etc/grub.d,etc/blaze-dracut,usr/bin,usr/sbin,usr/lib,usr/lib64,usr/share/grub}
mount /dev/vda2 /target/boot
mount -o subvol=home /dev/vda3 /target/home
mount -o subvol=var-log /dev/vda3 /target/var/log
mount -o subvol=var-lib-blaze /dev/vda3 /target/var/lib/blaze

cp -a /usr/bin/* /target/usr/bin/
cp -a /usr/lib64/* /target/usr/lib64/
cp -a /usr/lib/grub /target/usr/lib/
cp -a /usr/share/grub/* /target/usr/share/grub/
ln -sfn bin /target/usr/sbin
ln -sfn usr/bin /target/bin
ln -sfn usr/sbin /target/sbin
ln -sfn usr/lib /target/lib
ln -sfn usr/lib64 /target/lib64

printf '11112222333344445555666677778888\n' > /target/etc/machine-id
printf '2\n' > /target/etc/blazeos/layout_version
printf 'NAME=BlazeOS\nVERSION_ID=45\n' > /target/etc/os-release
printf 'LABEL=BLAZE_ROOT / btrfs subvol=root,compress=zstd:1 0 0\nLABEL=BLAZE_BOOT /boot ext4 defaults 0 2\n' > /target/etc/fstab
printf 'GRUB_TIMEOUT=0\nGRUB_DEFAULT=saved\nGRUB_ENABLE_BLSCFG=true\nGRUB_TERMINAL_INPUT=console\nGRUB_TERMINAL_OUTPUT="serial console"\n' > /target/etc/default/grub
printf 'root=LABEL=BLAZE_ROOT ro console=ttyS0 rootflags=subvol=root\n' > /target/etc/kernel-cmdline-seed
echo "OK_ROOT" > /target/etc/root-ok

mkdir -p /target/boot/grub2 /target/boot/loader/entries /target/boot/efi/EFI/fedora
cp -f /opt/stage5/vmlinuz-host /target/boot/vmlinuz-__KVER__
cp -f /opt/stage5/guest-initramfs.img /target/boot/initramfs-__KVER__.img
cp -f /opt/stage5/panic-initramfs.img /target/boot/initramfs-panic.img
cat > /target/boot/loader/entries/11112222333344445555666677778888-__KVER__.conf << 'BLS1'
title BlazeOS (__KVER__)
version __KVER__
id 11112222333344445555666677778888-__KVER__
linux /vmlinuz-__KVER__
initrd /initramfs-__KVER__.img
options root=LABEL=BLAZE_ROOT rw console=ttyS0 rootflags=subvol=root
BLS1

cp -f /opt/stage5/00_header /target/etc/grub.d/00_header
printf '#!/bin/sh\nset boot_counter=-1\n' > /target/etc/grub.d/08_fallback_counting
cp -f /opt/stage5/09_berp /target/etc/grub.d/09_berp
cp -f /opt/stage5/10_linux /target/etc/grub.d/10_linux
cp -f /opt/stage5/10_reset_boot_success /target/etc/grub.d/10_reset_boot_success
cp -f /opt/stage5/99_berp /target/etc/grub.d/99_berp
chmod 0755 /target/etc/grub.d/*

grub2-editenv /target/boot/grub2/grubenv create
grub2-editenv /target/boot/grub2/grubenv set boot_counter=0 boot_success=1 blaze_txn=idle boot_tries=0 saved_entry="11112222333344445555666677778888-__KVER__"

mount --bind /dev /target/dev
mount --bind /proc /target/proc
mount --bind /sys /target/sys

grub2-install --target=i386-pc --boot-directory=/target/boot /dev/vda >/dev/null
GS_EXT4=$(chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json grub-sync --force-mkconfig)
echo "GS_EXT4=$GS_EXT4"
echo "$GS_EXT4" | grep -q '"grub_save_env_supported": true' || fail "Test A2: ext4 save_env should be true"
echo "$GS_EXT4" | grep -q '"fallback_counting_neutralized": true' || fail "Test A2: 08_fallback_counting not neutralized"
echo "$GS_EXT4" | grep -q '"mkconfig_regenerated": true' || fail "Test A2: mkconfig did not run"
[ ! -x /target/etc/grub.d/08_fallback_counting ] || fail "Test A2: 08_fallback_counting still executable"
grub2-script-check /target/boot/grub2/grub.cfg || fail "Test A2: grub2-script-check failed on generated grub.cfg"
! grep -q 'boot_counter=-1' /target/boot/grub2/grub.cfg || fail "Test A2: neutralized 08_fallback_counting still included"

GS_SKIP=$(chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json grub-sync)
echo "$GS_SKIP" | grep -q '"mkconfig_regenerated": false' || fail "Test A2: hash gate did not skip unchanged grub2-mkconfig"

# Verify BLS sort order invariant across both low and high machine-id prefixes
for mid in 00112233445566778899aabbccddeeff ffffffffffffffffffffffffffffffff; do
    FIRST=$(printf '%s\n' "${mid}-0-blaze-snap-gen-v1" "${mid}-__KVER__" "${mid}-0-rescue" | sort -Vr | head -n1)
    [ "$FIRST" = "${mid}-__KVER__" ] || fail "Test A2: snapshot sorted above live kernel for $mid ($FIRST)"
done

# Create baseline gen-v1 (GOOD) + gen-v2 (TRIAL(2)) before real GRUB boot Test B
chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json txn-begin --id gen-v1 >/dev/null
chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json txn-commit --gen gen-v1 --no-driver-gate >/dev/null
chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json mark-good >/dev/null
chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json txn-begin --id gen-v2 >/dev/null
chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json txn-commit --gen gen-v2 --no-driver-gate >/dev/null

ls -1 /target/boot/loader/entries/ | grep -q '^11112222333344445555666677778888-0-blaze-snap-gen-v1.conf$' \
    || fail "Test A2: canonical snapshot BLS filename missing"

echo "test_b_happy" > /target/var/lib/blaze/stage5-phase
sync
umount /target/sys /target/proc /target/dev /target/var/lib/blaze /target/var/log /target/home /target/boot /target
sync
echo "TEST_A_PASS"
"""


def run_qemu(qemu_args: list[str], tmp_dir: Path, timeout: int = 90) -> str:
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
        *qemu_args,
    ]
    res = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, check=False)
    combined = res.stdout + ("\n---STDERR---\n" + res.stderr if res.stderr.strip() else "")
    if res.returncode != 0:
        raise RuntimeError(f"QEMU failed (rc={res.returncode}):\n{combined[-4000:]}")
    return combined


def main() -> int:
    if not Path("/dev/kvm").exists():
        print("FATAL: /dev/kvm is required for Stage 5 KVM verification", file=sys.stderr)
        return 1
    for b in RUST_BINS:
        if not b.is_file():
            print(f"FATAL: Missing release binary {b}; run cargo build --release first", file=sys.stderr)
            return 1

    kver, kpath = detect_host_kernel()
    print(f"Using kernel: {kpath} ({kver})")

    with tempfile.TemporaryDirectory(prefix="blaze-stage5-kvm-") as td:
        work = Path(td)

        # Build panic initramfs
        panic_stage = work / "panic_stage"
        init_stage_dirs(panic_stage)
        panic_tools = [Path("/usr/bin/bash"), Path("/usr/bin/mount"), Path("/usr/bin/sleep")]
        for tp in panic_tools:
            copy_with_symlinks(panic_stage, tp)
        for lib in resolve_shared_libs(panic_tools):
            copy_with_symlinks(panic_stage, lib)
        (panic_stage / "init").write_text(PANIC_INIT, encoding="utf-8")
        (panic_stage / "init").chmod(0o755)
        panic_img = work / "panic-initramfs.img"
        build_newc_cpio(panic_stage, panic_img)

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
        shutil.copytree(Path("/usr/lib/grub/i386-pc"), bstage / "usr/lib/grub/i386-pc", dirs_exist_ok=True)
        for p in Path("/usr/share/grub").iterdir():
            if p.is_file():
                shutil.copy2(p, bstage / "usr/share/grub" / p.name)

        opt_s5 = bstage / "opt/stage5"
        opt_s5.mkdir(parents=True, exist_ok=True)
        shutil.copy2(kpath, opt_s5 / "vmlinuz-host")
        shutil.copy2(guest_img, opt_s5 / "guest-initramfs.img")
        shutil.copy2(panic_img, opt_s5 / "panic-initramfs.img")
        (opt_s5 / "00_header").write_text(GRUB_00_HEADER, encoding="utf-8")
        (opt_s5 / "10_linux").write_text(GRUB_10_LINUX, encoding="utf-8")
        (opt_s5 / "10_reset_boot_success").write_text(GRUB_10_RESET, encoding="utf-8")
        (opt_s5 / "99_berp").write_text(GRUB_99_BERP_TEST.replace("__KVER__", kver), encoding="utf-8")
        shutil.copy2(REPO_ROOT / "blazeos_custom_apps/etc/grub.d/09_berp", opt_s5 / "09_berp")
        shutil.copy2(REPO_ROOT / "blazeos_custom_apps/usr/bin/blaze-snapshot", bstage / "usr/bin/blaze-snapshot")
        (bstage / "init").write_text(BUILDER_INIT.replace("__KVER__", kver), encoding="utf-8")
        (bstage / "init").chmod(0o755)
        builder_img = work / "builder-initramfs.img"
        build_newc_cpio(bstage, builder_img)

        main_disk = work / "disk.raw"
        with open(main_disk, "wb") as f:
            f.truncate(14 * 1024 * 1024 * 1024)
        btrfs_scratch = work / "btrfs-boot.img"
        with open(btrfs_scratch, "wb") as f:
            f.truncate(512 * 1024 * 1024)

        work_kernel = work / "vmlinuz"
        shutil.copy2(kpath, work_kernel)

        t0 = time.monotonic()
        print("Phase 1: Provisioning GPT + ext4 /boot + Btrfs / + real GNU GRUB2 (i386-pc)...")
        out_a = run_qemu(
            [
                "-kernel", str(work_kernel),
                "-initrd", str(builder_img),
                "-append", "console=ttyS0 panic=1 rdinit=/init",
                "-drive", f"file={main_disk},format=raw,if=virtio",
                "-drive", f"file={btrfs_scratch},format=raw,if=virtio",
                "-no-reboot",
            ],
            work,
            timeout=90,
        )
        if "TEST_A_PASS" not in out_a:
            print(out_a[-4000:])
            raise RuntimeError("Phase 1 / Test A failed")
        print("  -> TEST_A_PASS")

        for label, marker in [
            ("Test B (Happy TRIAL(2)->GOOD via real GRUB2)", "TEST_B_REAL_GRUB_PASS"),
            ("Test C (Power-Cut T1b/T1c via real GRUB2)", "TEST_C_REAL_GRUB_PASS"),
            ("Test D (Double Kernel Panic TRIAL(2)->GOOD via real GRUB2)", "TEST_D_REAL_GRUB_PASS"),
            ("Test E (next_entry One-Shot & T9 BERE Auto-Boot via real GRUB2)", "STAGE5_GRUB_KVM_ALL_PASS"),
        ]:
            print(f"Phase 2: Booting disk directly via real SeaBIOS -> GRUB2 for {label}...")
            out = run_qemu(["-drive", f"file={main_disk},format=raw,if=virtio"], work, timeout=90)
            for line in out.splitlines():
                if any(tag in line for tag in ("[GUEST]", "GS_", "REC_", "MG_", "COM_", "PASS", "BERE_RECOVERY_BOOTED")):
                    print(" ", line)
            if marker not in out:
                print(out[-4000:])
                raise RuntimeError(f"{label} failed: marker {marker!r} missing")

        elapsed = time.monotonic() - t0
        print(f"Real Stage 5 GNU GRUB2 KVM verification PASSED in {elapsed:.1f}s")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
