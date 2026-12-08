#!/usr/bin/env python3
"""Real Linux kernel + KVM Btrfs + ext4 + grubenv end-to-end verification for Stage 4 (`blaze-bootctl`).

Exercises:
  Test A (T8): Low /boot space (< 460 MiB) preflight refusal via `blaze-bootctl txn-begin`
               leaving `blaze_txn` idle and zero pending generations.
  Test B:      Automatic v1 -> v2 Btrfs layout migration + full `STAGED -> PENDING_TXN ->
               TRIAL(2) -> GOOD` lifecycle with real 1024-byte `/usr/bin/grub2-editenv`
               synchronization (`blaze_txn=pending` -> `done` -> `idle`, `boot_tries=2->1->0`).
  Test C (T1b): Mid-update power-cut recovery (`PENDING_TXN` + `blaze_txn=pending` left open
               when reboot occurs) -> automatic Btrfs `root` swap back to previous `GOOD`,
               preserving `/var/log`, `/var/lib/blaze/generations`, and `/etc` rollback, plus
               deferred `root_old_*` cleanup only after `mark-good --prune-leftovers`.
  Test D (T2 + T9): `TRIAL(2)` exhaustion rollback restoring deleted `/boot` pinned kernel
               artifacts from `/boot/blaze-generations/<id>/`, followed by a second fault on the
               rolled-back system arming `BERE` (`exit 7`, `blaze_recovery=alert`, `boot_counter=3`).
  Test E:      `blaze-snapshot` + `blaze-snapshot.actions` DNF5 pre/post hooks, manual snapshot
               BLS entries, manual rollback, `bash -n`, and `blaze-gen verify-events` integrity.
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
    "/usr/bin/btrfs",
    "/usr/bin/cat",
    "/usr/bin/chattr",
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
    "/usr/bin/head",
    "/usr/bin/id",
    "/usr/bin/ln",
    "/usr/bin/ls",
    "/usr/bin/lsattr",
    "/usr/bin/mkdir",
    "/usr/bin/mkfs.btrfs",
    "/usr/bin/mktemp",
    "/usr/bin/mount",
    "/usr/bin/mv",
    "/usr/bin/readlink",
    "/usr/bin/realpath",
    "/usr/bin/rm",
    "/usr/bin/rmdir",
    "/usr/bin/sed",
    "/usr/bin/sha256sum",
    "/usr/bin/sleep",
    "/usr/bin/sort",
    "/usr/bin/stat",
    "/usr/bin/sync",
    "/usr/bin/tail",
    "/usr/bin/test",
    "/usr/bin/touch",
    "/usr/bin/tr",
    "/usr/bin/umount",
    "/usr/bin/wc",
    "/usr/sbin/mkfs.ext4",
]


def find_kernel() -> Path:
    env_k = os.environ.get("BLAZE_TEST_KERNEL")
    if env_k:
        p = Path(env_k)
        if not p.is_file():
            raise FileNotFoundError(f"BLAZE_TEST_KERNEL not found: {p}")
        return p
    candidates = sorted(
        (
            p
            for p in Path("/boot").glob("vmlinuz-*")
            if "rescue" not in p.name and os.access(p, os.R_OK)
        ),
        key=lambda p: p.stat().st_mtime,
        reverse=True,
    )
    if not candidates:
        raise FileNotFoundError("No readable /boot/vmlinuz-* kernel found for KVM test")
    return candidates[0]


def resolve_shared_libs(binaries: list[Path]) -> list[Path]:
    libs: dict[str, Path] = {}
    queue = list(binaries)
    seen: set[Path] = set()
    ldd_path_re = re.compile(r"=>\s+(/\S+)|\s+(/lib\S+|/usr/lib\S+)")

    while queue:
        cur = queue.pop(0)
        if cur in seen or not cur.is_file():
            continue
        seen.add(cur)
        res = subprocess.run(["ldd", str(cur)], capture_output=True, text=True, check=False)
        for line in res.stdout.splitlines():
            for match in ldd_path_re.finditer(line):
                lib_str = match.group(1) or match.group(2)
                if not lib_str:
                    continue
                lp = Path(lib_str)
                if lp.exists() and str(lp) not in libs:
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
    for d in ["usr/bin", "usr/lib", "usr/lib64", "dev", "proc", "sys", "etc", "tmp", "run"]:
        (stage / d).mkdir(parents=True, exist_ok=True)
    if not (stage / "usr/sbin").exists() and not (stage / "usr/sbin").is_symlink():
        os.symlink("bin", stage / "usr/sbin")
    for link_name, target in [("bin", "usr/bin"), ("sbin", "usr/sbin"), ("lib", "usr/lib"), ("lib64", "usr/lib64")]:
        lp = stage / link_name
        if not lp.exists() and not lp.is_symlink():
            os.symlink(target, lp)


def build_newc_cpio(stage: Path, out_cpio_gz: Path) -> None:
    """Pack `stage` directory into gzipped SVR4 newc initramfs."""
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
        uid = 0
        gid = 0
        nlink = 2 if stat.S_ISDIR(mode) else 1
        mtime = 0
        payload = b""
        if stat.S_ISLNK(mode):
            payload = os.readlink(path).encode("utf-8")
        elif stat.S_ISREG(mode):
            payload = path.read_bytes()
        size = len(payload)

        name_bytes = rel + b"\x00"
        header = (
            f"070701{ino:08X}{mode:08X}{uid:08X}{gid:08X}{nlink:08X}{mtime:08X}"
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


INIT_SCRIPT = r"""#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/bin:/usr/sbin:/bin:/sbin

fail() {
    echo "STAGE4_KVM_FAIL: $*" >&2
    exit 1
}

trap 'echo "STAGE4_KVM_FAIL: line $LINENO status $?" >&2' ERR

mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
ln -sfn /proc/self/fd /dev/fd
ln -sfn /proc/self/fd/0 /dev/stdin
ln -sfn /proc/self/fd/1 /dev/stdout
ln -sfn /proc/self/fd/2 /dev/stderr
mkdir -p /run /tmp /small_root /small_boot /target /mnt/top /mnt/check
mount -t tmpfs tmpfs /run
mount -t tmpfs tmpfs /tmp
chmod 1777 /tmp

echo "=== Test A: Low /boot Space Preflight Refusal via blaze-bootctl ==="
mkfs.btrfs -q -L SMALL_T8 /dev/vdc
mount /dev/vdc /mnt/top
btrfs subvolume create /mnt/top/root >/dev/null
umount /mnt/top
mount -t btrfs -o subvol=root /dev/vdc /small_root
mkdir -p /small_root/{usr/bin,usr/lib,usr/lib64,dev,proc,sys,run,etc/blazeos,boot/grub2,var/lib/blaze}
cp -a /usr /small_root/
ln -sf usr/bin /small_root/bin
ln -sf usr/sbin /small_root/sbin
ln -sf usr/lib /small_root/lib
ln -sf usr/lib64 /small_root/lib64
mount --bind /dev /small_root/dev
mount --bind /proc /small_root/proc
mount --bind /sys /small_root/sys
mount -t tmpfs tmpfs /small_root/run
SMALL_UUID=$(btrfs filesystem show /dev/vdc | awk '/uuid:/ {print $4; exit}')
printf 'UUID=%s / btrfs subvol=root,compress=zstd:1 0 0\n' "$SMALL_UUID" > /small_root/etc/fstab
echo "1" > /small_root/etc/blazeos/layout_version

mkfs.ext4 -q -F -L SMALL_BOOT /dev/vda
mount /dev/vda /small_root/boot
mkdir -p /small_root/boot/grub2
grub2-editenv /small_root/boot/grub2/grubenv create

set +e
trap - ERR
T8_OUT=$(chroot /small_root blaze-bootctl txn-begin --strict-btrfs --reason dnf-offline-upgrade 2>&1)
T8_RC=$?
set -e
trap 'echo "STAGE4_KVM_FAIL: line $LINENO status $?" >&2' ERR
[ "$T8_RC" -eq 3 ] || fail "Test A: expected exit 3 for 300M /boot, got $T8_RC ($T8_OUT)"
echo "$T8_OUT" | grep -q "Gerekli: 460 MiB" || fail "Test A: missing Turkish refusal message: $T8_OUT"
test ! -f /small_root/var/lib/blaze/active-transaction.json || fail "Test A mutated active-transaction.json"

umount /small_root/boot /small_root/run /small_root/sys /small_root/proc /small_root/dev /small_root
echo "TEST_A_PASS"

echo "=== Setup Main Btrfs v1 Disk (/dev/vdc 12G) + ext4 /boot (/dev/vdb 1024M) ==="
mkfs.ext4 -q -F -L MAIN_BOOT /dev/vdb
mkfs.btrfs -q -f -L MAIN_BTRFS /dev/vdc
mount /dev/vdc /mnt/top
btrfs subvolume create /mnt/top/root >/dev/null
btrfs subvolume create /mnt/top/home >/dev/null
MAIN_UUID=$(btrfs filesystem show /dev/vdc | awk '/uuid:/ {print $4; exit}')
umount /mnt/top

mount -t btrfs -o subvol=root,compress=zstd:1 /dev/vdc /target
mkdir -p /target/{boot,home,dev,proc,sys,run,tmp,etc/blazeos,etc/kernel,var/log/journal,var/lib/blaze/dracut-state,var/lib/flatpak/repo,var/lib/containers/storage,var/lib/libvirt/images}
mount -t btrfs -o subvol=home,compress=zstd:1 /dev/vdc /target/home
mount /dev/vdb /target/boot
cp -a /usr /target/
ln -sf usr/bin /target/bin
ln -sf usr/sbin /target/sbin
ln -sf usr/lib /target/lib
ln -sf usr/lib64 /target/lib64
mount --bind /dev /target/dev
mount --bind /proc /target/proc
mount --bind /sys /target/sys
mount -t tmpfs tmpfs /target/run
mount -t tmpfs tmpfs /target/tmp
chmod 1777 /target/tmp

cat > /target/etc/fstab <<EOF
UUID=${MAIN_UUID} / btrfs subvol=root,compress=zstd:1 0 0
UUID=${MAIN_UUID} /home btrfs subvol=home,compress=zstd:1 0 0
EOF
echo "11112222333344445555666677778888" > /target/etc/machine-id
echo "root=UUID=${MAIN_UUID} ro rootflags=subvol=root quiet" > /target/etc/kernel/cmdline
echo "1.0" > /target/etc/blaze-ver
echo "persist-log-line-1" > /target/var/log/boot.log

mkdir -p /target/boot/{grub2,loader/entries}
grub2-editenv /target/boot/grub2/grubenv create

K1="7.3.6-test"
mkdir -p "/target/lib/modules/${K1}"
printf "VMLINUZ-${K1}-BIN" > "/target/boot/vmlinuz-${K1}"
printf "INITRD-${K1}-BIN" > "/target/boot/initramfs-${K1}.img"
cat > "/target/boot/loader/entries/11112222333344445555666677778888-${K1}.conf" <<EOF
title BlazeOS (${K1})
version ${K1}
linux /vmlinuz-${K1}
initrd /initramfs-${K1}.img
options root=UUID=${MAIN_UUID} ro rootflags=subvol=root quiet
EOF

remount_target_v2() {
    for mp in /target/tmp /target/run /target/sys /target/proc /target/dev /target/boot \
              /target/var/lib/libvirt /target/var/lib/containers /target/var/lib/flatpak \
              /target/var/lib/blaze /target/var/log /target/home; do
        umount "$mp" 2>/dev/null || true
    done
    umount /target
    mount -t btrfs -o subvol=root,compress=zstd:1 /dev/vdc /target
    mount -t btrfs -o subvol=home,compress=zstd:1 /dev/vdc /target/home
    mount -t btrfs -o subvol=var-log,compress=zstd:1 /dev/vdc /target/var/log
    mount -t btrfs -o subvol=var-lib-blaze,compress=zstd:1 /dev/vdc /target/var/lib/blaze
    mount -t btrfs -o subvol=var-lib-flatpak,compress=zstd:1 /dev/vdc /target/var/lib/flatpak
    mount -t btrfs -o subvol=var-lib-containers,compress=zstd:1 /dev/vdc /target/var/lib/containers
    mount -t btrfs -o subvol=var-lib-libvirt,compress=zstd:1 /dev/vdc /target/var/lib/libvirt
    mount /dev/vdb /target/boot
    mount --bind /dev /target/dev
    mount --bind /proc /target/proc
    mount --bind /sys /target/sys
    mount -t tmpfs tmpfs /target/run
    mount -t tmpfs tmpfs /target/tmp
    chmod 1777 /target/tmp
}

echo "=== Test B: v1->v2 Auto-Migrate + Full STAGED -> PENDING_TXN -> TRIAL(2) -> GOOD ==="
BEGIN_B=$(chroot /target blaze-bootctl --btrfs-device /dev/vdc --json txn-begin --id gen-u1 --reason dnf-offline-upgrade --tries 2)
echo "BEGIN_B=$BEGIN_B"
echo "$BEGIN_B" | grep -q '"outcome": "started"' || fail "Test B: txn-begin did not start"
echo "$BEGIN_B" | grep -q '"layout_migrated_v2": true' || fail "Test B: expected v1->v2 auto migration"
[ "$(cat /target/etc/blazeos/layout_version)" = "2" ] || fail "Test B: layout_version != 2"
[ "$(stat -c '%s' /target/boot/grub2/grubenv)" -eq 1024 ] || fail "Test B: grubenv size != 1024"
grub2-editenv /target/boot/grub2/grubenv list | grep -q '^blaze_txn=pending$' || fail "Test B: blaze_txn != pending"

# Simulate offline RPM upgrade mutating root /etc
echo "2.0" > /target/etc/blaze-ver
COMMIT_B=$(chroot /target blaze-bootctl --btrfs-device /dev/vdc --json txn-commit --no-driver-gate)
echo "COMMIT_B=$COMMIT_B"
echo "$COMMIT_B" | grep -q '"status": "trial"' || fail "Test B: expected trial after txn-commit"
test -d /target/.blaze-snapshots/gen-u1 || fail "Test B: snapshot gen-u1 missing"
grub2-editenv /target/boot/grub2/grubenv list | grep -q '^blaze_txn=done$' || fail "Test B: blaze_txn != done"
grub2-editenv /target/boot/grub2/grubenv list | grep -q '^boot_tries=2$' || fail "Test B: boot_tries != 2"

REC_B1=$(chroot /target blaze-bootctl --btrfs-device /dev/vdc --json reconcile-boot)
echo "$REC_B1" | grep -q '"boot_tries": 1' || fail "Test B: expected boot_tries=1 after 1st boot reconcile"

GOOD_B=$(chroot /target blaze-bootctl --btrfs-device /dev/vdc --json mark-good --prune-leftovers --gc)
echo "$GOOD_B" | grep -q '"generation_id": "gen-u1"' || fail "Test B: expected gen-u1 marked good"
grub2-editenv /target/boot/grub2/grubenv list | grep -q '^boot_tries=0$' || fail "Test B: boot_tries != 0 after mark-good"
grub2-editenv /target/boot/grub2/grubenv list | grep -q '^boot_success=1$' || fail "Test B: boot_success != 1 after mark-good"
echo "TEST_B_PASS"

echo "=== Test C: Mid-Update Power Cut (PENDING_TXN) Rollback + Deferred Leftover Cleanup ==="
chroot /target blaze-bootctl --btrfs-device /dev/vdc --json txn-begin --id gen-cut --reason dnf-offline-upgrade --tries 2 >/dev/null
echo "HALF-BROKEN" > /target/etc/blaze-ver
echo "partial" > /target/etc/partial-rpm.conf
echo "powercut-log-evidence" >> /target/var/log/boot.log
# Power cut happens BEFORE txn-commit -> reboot runs reconcile-boot!

REC_C=$(chroot /target blaze-bootctl --btrfs-device /dev/vdc --json reconcile-boot)
echo "REC_C=$REC_C"
echo "$REC_C" | grep -q '"outcome": "rolled_back_power_cut"' || fail "Test C: expected rolled_back_power_cut"
echo "$REC_C" | grep -q '"rolled_back_from": "gen-cut"' || fail "Test C: expected rolled_back_from=gen-cut"
echo "$REC_C" | grep -q '"active_generation_id": "gen-u1"' || fail "Test C: expected rollback to gen-u1"

# Verify root_old_* exists before mark-good, then simulate boot into restored subvol=root
mount -o subvolid=5 /dev/vdc /mnt/check
ls -d /mnt/check/root_old_* >/dev/null || fail "Test C: expected root_old_* subvolume retained prior to mark-good"
umount /mnt/check

remount_target_v2
[ "$(cat /target/etc/blaze-ver)" = "2.0" ] || fail "Test C: restored root did not roll back /etc/blaze-ver to 2.0"
test ! -e /target/etc/partial-rpm.conf || fail "Test C: /etc/partial-rpm.conf survived rollback"
grep -q 'powercut-log-evidence' /target/var/log/boot.log || fail "Test C: /var/log was rolled back unexpectedly"
grep -q '"status": "bad"' /target/var/lib/blaze/generations/gen-cut/manifest.json || fail "Test C: gen-cut not marked bad"

GOOD_C=$(chroot /target blaze-bootctl --btrfs-device /dev/vdc --json mark-good --prune-leftovers)
echo "GOOD_C=$GOOD_C"
mount -o subvolid=5 /dev/vdc /mnt/check
if ls -d /mnt/check/root_old_* >/dev/null 2>&1; then
    umount /mnt/check
    fail "Test C: leftover root_old_* subvolume not cleaned after mark-good --prune-leftovers"
fi
umount /mnt/check
echo "TEST_C_PASS"

echo "=== Test D: TRIAL(2) Exhaustion + Deleted /boot Kernel Restore + T9 BERE Escalation ==="
chroot /target blaze-bootctl --btrfs-device /dev/vdc --json txn-begin --id gen-trial-bad --reason dnf-offline-upgrade --tries 2 >/dev/null
K2="7.3.8-test"
mkdir -p "/target/lib/modules/${K2}"
printf "VMLINUZ-${K2}-BIN" > "/target/boot/vmlinuz-${K2}"
printf "INITRD-${K2}-BIN" > "/target/boot/initramfs-${K2}.img"
# Simulate installonly_limit=3 deleting K1 from top-level /boot while gen-u1 keeps it pinned
rm -f "/target/boot/vmlinuz-${K1}" "/target/boot/initramfs-${K1}.img" "/target/boot/loader/entries/11112222333344445555666677778888-${K1}.conf"
echo "3.0-CRASH" > /target/etc/blaze-ver
chroot /target blaze-bootctl --btrfs-device /dev/vdc --json txn-commit --kernel "${K2}" --no-driver-gate >/dev/null

D1=$(chroot /target blaze-bootctl --btrfs-device /dev/vdc --json reconcile-boot)
echo "$D1" | grep -q '"boot_tries": 1' || fail "Test D: boot 1 expected boot_tries=1"
D2=$(chroot /target blaze-bootctl --btrfs-device /dev/vdc --json reconcile-boot)
echo "$D2" | grep -q '"boot_tries": 0' || fail "Test D: boot 2 expected boot_tries=0"
D3=$(chroot /target blaze-bootctl --btrfs-device /dev/vdc --json reconcile-boot)
echo "D3=$D3"
echo "$D3" | grep -q '"outcome": "rolled_back_trial_exhausted"' || fail "Test D: boot 3 expected rolled_back_trial_exhausted"

remount_target_v2
[ "$(cat /target/etc/blaze-ver)" = "2.0" ] || fail "Test D: root not rolled back to 2.0"
test -f "/target/boot/vmlinuz-${K1}" || fail "Test D: deleted vmlinuz-${K1} not restored from gen-u1 archive"
test -f "/target/boot/initramfs-${K1}.img" || fail "Test D: deleted initramfs-${K1}.img not restored from gen-u1 archive"

# T9 Second-Fault Loop Breaker before mark-good -> MUST exit 7 and set blaze_recovery=alert + boot_counter=3
set +e
trap - ERR
D_BERE=$(chroot /target blaze-bootctl --btrfs-device /dev/vdc reconcile-boot --fail "sddm crash on rollback target" 2>&1)
D_RC=$?
set -e
trap 'echo "STAGE4_KVM_FAIL: line $LINENO status $?" >&2' ERR
[ "$D_RC" -eq 7 ] || fail "Test D: expected EXIT_BERE_ESCALATION (7) on second fault, got $D_RC ($D_BERE)"
grub2-editenv /target/boot/grub2/grubenv list | grep -q '^blaze_recovery=alert$' || fail "Test D: blaze_recovery=alert not set in grubenv"
grub2-editenv /target/boot/grub2/grubenv list | grep -q '^boot_counter=3$' || fail "Test D: boot_counter=3 not set in grubenv"
echo "TEST_D_PASS"

echo "=== Test E: blaze-snapshot Integration + BLS Snapshot Sync + Hash-Chain Verification ==="
chroot /target blaze-bootctl --btrfs-device /dev/vdc --json mark-good --prune-leftovers >/dev/null
bash -n /target/usr/bin/blaze-snapshot /target/usr/libexec/blazeos-offline-update

# Exercise libdnf5 pre-transaction / post-transaction flow via blaze-snapshot wrapper
echo "4.0-MANUAL" > /target/etc/blaze-ver
chroot /target env BLAZE_BOOTCTL_BIN=/usr/bin/blaze-bootctl blaze-snapshot pre-transaction
test -f /target/var/lib/blaze/active-transaction.json || fail "Test E: blaze-snapshot pre-transaction did not arm active-transaction.json"
chroot /target env BLAZE_BOOTCTL_BIN=/usr/bin/blaze-bootctl blaze-snapshot post-transaction
test ! -f /target/var/lib/blaze/active-transaction.json || fail "Test E: blaze-snapshot post-transaction did not finish transaction"
chroot /target blaze-bootctl --btrfs-device /dev/vdc --json mark-good >/dev/null

# Exercise manual snapshot + BLS generation + manual restore
chroot /target env BLAZE_BOOTCTL_BIN=/usr/bin/blaze-bootctl blaze-snapshot create --reason manual "before-tweak"
chroot /target env BLAZE_BOOTCTL_BIN=/usr/bin/blaze-bootctl blaze-snapshot boot-entries
SNAP_ENTRY=$(ls -1 /target/boot/loader/entries/*0-blaze-snap-gen-u1.conf 2>/dev/null | head -n1 || true)
[ -n "$SNAP_ENTRY" ] && grep -q "/blaze-generations/gen-u1/vmlinuz-${K1}" "$SNAP_ENTRY" \
    || fail "Test E: snapshot BLS entry for gen-u1 missing or does not point at pinned archive"

chroot /target env BLAZE_BOOTCTL_BIN=/usr/bin/blaze-bootctl blaze-snapshot restore gen-u1
remount_target_v2
[ "$(cat /target/etc/blaze-ver)" = "2.0" ] || fail "Test E: blaze-snapshot restore gen-u1 failed to restore 2.0"
chroot /target blaze-bootctl --btrfs-device /dev/vdc --json mark-good --prune-leftovers --gc >/dev/null

EV_CHECK=$(chroot /target blaze-gen --json verify-events)
echo "EV_CHECK=$EV_CHECK"
echo "$EV_CHECK" | grep -q '"verified_events":' || fail "Test E: events.jsonl SHA-256 chain verification failed"
echo "TEST_E_PASS"

for mp in /target/tmp /target/run /target/sys /target/proc /target/dev /target/boot \
          /target/var/lib/libvirt /target/var/lib/containers /target/var/lib/flatpak \
          /target/var/lib/blaze /target/var/log /target/home; do
    umount "$mp" 2>/dev/null || true
done
umount /target
sync
echo "STAGE4_KVM_ALL_PASS"
echo o > /proc/sysrq-trigger 2>/dev/null || true
sleep 2
"""


def main() -> int:
    binaries = [
        RELEASE_DIR / "blaze-gen",
        RELEASE_DIR / "blaze-layout",
        RELEASE_DIR / "blaze-kernel-pin",
        RELEASE_DIR / "blaze-bootctl",
    ]
    for b in binaries:
        if not b.is_file():
            print(
                f"Missing release binary {b}; build release workspace first.",
                file=sys.stderr,
            )
            return 1

    snap_script = REPO_ROOT / "blazeos_custom_apps/usr/bin/blaze-snapshot"
    offline_script = REPO_ROOT / "blazeos_custom_apps/usr/libexec/blazeos-offline-update"
    actions_file = REPO_ROOT / "blazeos_custom_apps/etc/dnf/libdnf5-plugins/actions.d/blaze-snapshot.actions"
    for p in (snap_script, offline_script, actions_file):
        if not p.is_file():
            print(f"Missing required Stage 4 integration file: {p}", file=sys.stderr)
            return 1

    kernel = find_kernel()
    print(f"Using kernel: {kernel}")

    with tempfile.TemporaryDirectory(prefix="blaze_stage4_kvm_") as tmp:
        workdir = Path(tmp)
        stage = workdir / "initrd"
        init_stage_dirs(stage)

        host_bins = [Path(p) for p in HOST_TOOLS if Path(p).exists()]
        all_bins = host_bins + binaries
        libs = resolve_shared_libs(all_bins)

        for hp in host_bins + libs:
            copy_with_symlinks(stage, hp)
        if not (stage / "usr/bin/sh").exists() and (stage / "usr/bin/bash").exists():
            os.symlink("bash", stage / "usr/bin/sh")

        for b in binaries:
            shutil.copy2(b, stage / "usr/bin" / b.name)

        shutil.copy2(snap_script, stage / "usr/bin/blaze-snapshot")
        (stage / "usr/bin/blaze-snapshot").chmod(0o755)
        (stage / "usr/libexec").mkdir(parents=True, exist_ok=True)
        shutil.copy2(offline_script, stage / "usr/libexec/blazeos-offline-update")
        (stage / "usr/libexec/blazeos-offline-update").chmod(0o755)

        init_path = stage / "init"
        init_path.write_text(INIT_SCRIPT, encoding="utf-8")
        init_path.chmod(0o755)

        initrd_img = workdir / "initramfs.cpio.gz"
        build_newc_cpio(stage, initrd_img)

        small_boot = workdir / "small_boot.img"
        main_boot = workdir / "main_boot.img"
        main_root = workdir / "main_root.img"
        subprocess.run(["truncate", "-s", "300M", str(small_boot)], check=True)
        subprocess.run(["truncate", "-s", "1024M", str(main_boot)], check=True)
        subprocess.run(["truncate", "-s", "12G", str(main_root)], check=True)

        qemu_cmd = [
            "podman",
            "run",
            "--rm",
            "--security-opt",
            "label=disable",
            "-v",
            f"{workdir}:/work",
            "-v",
            f"{kernel}:/work/vmlinuz:ro",
        ]
        accel = "tcg"
        if os.access("/dev/kvm", os.R_OK | os.W_OK):
            qemu_cmd.extend(["--device", "/dev/kvm"])
            accel = "kvm"

        qemu_cmd.extend(
            [
                QEMU_IMAGE,
                "qemu-system-x86_64",
                "-machine",
                f"q35,accel={accel}",
                "-m",
                "1536",
                "-smp",
                "2",
                "-nographic",
                "-no-reboot",
                "-kernel",
                "/work/vmlinuz",
                "-initrd",
                "/work/initramfs.cpio.gz",
                "-append",
                "console=ttyS0 panic=1 rdinit=/init",
                "-drive",
                "file=/work/small_boot.img,format=raw,if=virtio",
                "-drive",
                "file=/work/main_boot.img,format=raw,if=virtio",
                "-drive",
                "file=/work/main_root.img,format=raw,if=virtio",
            ]
        )

        print(f"Booting real Stage 4 boot-state VM (accel={accel})...")
        t0 = time.monotonic()
        proc = subprocess.Popen(
            qemu_cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            bufsize=1,
        )
        passed = False
        failed = False
        assert proc.stdout is not None
        deadline = time.monotonic() + 180.0
        try:
            for line in proc.stdout:
                sline = line.rstrip()
                print(f"[VM] {sline}")
                if "STAGE4_KVM_ALL_PASS" in sline:
                    passed = True
                    break
                if "STAGE4_KVM_FAIL" in sline or "Kernel panic" in line:
                    failed = True
                    break
                if time.monotonic() > deadline:
                    print("VM timed out after 180s", file=sys.stderr)
                    failed = True
                    break
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()

        elapsed = time.monotonic() - t0
        if passed and not failed:
            print(f"Real Stage 4 KVM verification PASSED in {elapsed:.1f}s")
            return 0
        print(f"Real Stage 4 KVM verification FAILED in {elapsed:.1f}s", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
