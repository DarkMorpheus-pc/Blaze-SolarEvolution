#!/usr/bin/env python3
"""Real Linux kernel + KVM end-to-end verification for Stage 3 (`blaze-kernel-pin`).

Exercises:
  Test 0: Low /boot space (< 460 MiB) preflight refusal with exit 3 and Turkish message.
  Test 1: Hardlink pinning in /boot/blaze-generations/<gen_id>/ (nlink=2), microcode BLS
          initrd preservation, and real /usr/bin/dracut hash-gated sync (rebuild on first
          run leaving pinned hardlinks untouched via atomic staging, skip on unchanged second
          run, rebuild on /etc/plymouth/plymouthd.conf edit).
  Test 2: Real /usr/lib/kernel/install.d/{50-dracut,20-grub}.install remove survival +
          bootability proof of surviving pinned kernel + initramfs in a second QEMU KVM VM.
  Test 3: `blaze-kernel-pin gc` removing surplus old generation and reclaiming >= 40 MiB
          of real ext4 /boot blocks while preserving recent good generations.
  Test 4: In-place /boot tamper detection + copy-fallback repair (`repaired_via_copy`) from
          /lib/modules/<kver>/vmlinuz, plus Kernel/Driver Gate blocking on critical NVIDIA
          (even when fake `akmods` exits 0) vs allowing optional VirtualBox failure.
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
import tarfile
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
    "/usr/bin/cmp",
    "/usr/bin/comm",
    "/usr/bin/cp",
    "/usr/bin/cpio",
    "/usr/bin/cut",
    "/usr/bin/date",
    "/usr/bin/dd",
    "/usr/bin/df",
    "/usr/bin/diff",
    "/usr/bin/dirname",
    "/usr/bin/dmesg",
    "/usr/bin/dracut",
    "/usr/bin/env",
    "/usr/bin/expr",
    "/usr/bin/file",
    "/usr/bin/find",
    "/usr/bin/findmnt",
    "/usr/bin/flock",
    "/usr/bin/getconf",
    "/usr/bin/getent",
    "/usr/bin/getopt",
    "/usr/bin/grep",
    "/usr/bin/gzip",
    "/usr/bin/head",
    "/usr/bin/id",
    "/usr/bin/kmod",
    "/usr/bin/ldconfig",
    "/usr/bin/ldd",
    "/usr/bin/ln",
    "/usr/bin/ls",
    "/usr/bin/lsattr",
    "/usr/bin/mkdir",
    "/usr/bin/mkfifo",
    "/usr/bin/mknod",
    "/usr/bin/mkfs.btrfs",
    "/usr/bin/mktemp",
    "/usr/bin/mount",
    "/usr/bin/mv",
    "/usr/bin/paste",
    "/usr/bin/readlink",
    "/usr/bin/realpath",
    "/usr/bin/rm",
    "/usr/bin/rmdir",
    "/usr/bin/sed",
    "/usr/bin/setsid",
    "/usr/bin/sha256sum",
    "/usr/bin/sleep",
    "/usr/bin/sort",
    "/usr/bin/stat",
    "/usr/bin/stty",
    "/usr/bin/sync",
    "/usr/bin/tail",
    "/usr/bin/tar",
    "/usr/bin/tee",
    "/usr/bin/test",
    "/usr/bin/touch",
    "/usr/bin/tput",
    "/usr/bin/tr",
    "/usr/bin/umount",
    "/usr/bin/uname",
    "/usr/bin/uniq",
    "/usr/bin/wc",
    "/usr/bin/which",
    "/usr/bin/xargs",
    "/usr/lib/dracut/dracut-cpio",
    "/usr/lib/dracut/dracut-install",
    "/usr/lib/dracut/dracut-util",
    "/usr/sbin/mkfs.ext4",
]

HOST_DATA_FILES = [
    "/usr/lib/dracut/dracut-functions",
    "/usr/lib/dracut/dracut-functions.sh",
    "/usr/lib/dracut/dracut-logger.sh",
    "/usr/lib/dracut/dracut-version.sh",
    "/usr/lib/kernel/install.d/20-grub.install",
    "/usr/lib/kernel/install.d/50-dracut.install",
]

HOST_DATA_DIRS = [
    "/usr/lib/dracut/modules.d/10bash",
    "/usr/lib/dracut/modules.d/80base",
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


def copy_host_dir(stage: Path, host_dir: Path) -> None:
    if not host_dir.is_dir():
        return
    for root, dirs, files in os.walk(host_dir, followlinks=False):
        rpath = Path(root)
        rel_root = stage / str(rpath).lstrip("/")
        rel_root.mkdir(parents=True, exist_ok=True)
        for d in dirs:
            p = rpath / d
            dst = stage / str(p).lstrip("/")
            if p.is_symlink():
                if not dst.exists() and not dst.is_symlink():
                    os.symlink(os.readlink(p), dst)
            else:
                dst.mkdir(parents=True, exist_ok=True)
        for f in files:
            p = rpath / f
            dst = stage / str(p).lstrip("/")
            if p.is_symlink():
                if not dst.exists() and not dst.is_symlink():
                    os.symlink(os.readlink(p), dst)
            elif p.is_file() and not dst.exists():
                shutil.copy2(p, dst)


def init_stage_dirs(stage: Path) -> None:
    for d in ["usr/bin", "usr/lib", "usr/lib64", "dev", "proc", "sys", "etc", "tmp", "run"]:
        (stage / d).mkdir(parents=True, exist_ok=True)
    if not (stage / "usr/sbin").exists() and not (stage / "usr/sbin").is_symlink():
        os.symlink("bin", stage / "usr/sbin")
    for link_name, target in [("bin", "usr/bin"), ("sbin", "usr/sbin"), ("lib", "usr/lib"), ("lib64", "usr/lib64")]:
        lp = stage / link_name
        if not lp.exists() and not lp.is_symlink():
            os.symlink(target, lp)


def build_newc_cpio(stage: Path, out_cpio_gz: Path, compresslevel: int = 1) -> None:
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

    with gzip.open(out_cpio_gz, "wb", compresslevel=compresslevel) as gz:
        gz.write(buf.getvalue())


def build_pinned_bootable_initrd(out_path: Path) -> None:
    """Create a ~46 MiB real bootable gzipped initramfs for Test 1..3 & Phase 2 VM boot."""
    with tempfile.TemporaryDirectory(prefix="blaze_stage3_boot2_") as tmp:
        stage = Path(tmp) / "root"
        init_stage_dirs(stage)
        bins = [Path("/usr/bin/bash"), Path("/usr/bin/mount"), Path("/usr/bin/sleep")]
        libs = resolve_shared_libs(bins)
        for p in bins + libs:
            copy_with_symlinks(stage, p)
        if not (stage / "usr/bin/sh").exists():
            os.symlink("bash", stage / "usr/bin/sh")

        payload_dir = stage / "usr/share"
        payload_dir.mkdir(parents=True, exist_ok=True)
        # 46 MiB incompressible random payload so GC freeing gen-001 reclaims >= 40 MiB real ext4 blocks.
        (payload_dir / "blaze-pin-payload.bin").write_bytes(os.urandom(46 * 1024 * 1024))

        init_sh = stage / "init"
        init_sh.write_text(
            "#!/usr/bin/bash\n"
            "export PATH=/usr/bin:/bin\n"
            "mount -t proc proc /proc 2>/dev/null || true\n"
            "echo \"BOOTED_PINNED_GEN_001_OK\"\n"
            "echo o > /proc/sysrq-trigger 2>/dev/null || true\n"
            "sleep 2\n",
            encoding="utf-8",
        )
        init_sh.chmod(0o755)
        build_newc_cpio(stage, out_path, compresslevel=1)


INIT_SCRIPT = r"""#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/bin:/usr/sbin:/bin:/sbin

fail() {
    echo "STAGE3_KVM_FAIL: $*" >&2
    exit 1
}

trap 'echo "STAGE3_KVM_FAIL: line $LINENO status $?" >&2' ERR

mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
ln -sfn /proc/self/fd /dev/fd
ln -sfn /proc/self/fd/0 /dev/stdin
ln -sfn /proc/self/fd/1 /dev/stdout
ln -sfn /proc/self/fd/2 /dev/stderr
mkdir -p /run /tmp /small_boot /target /mnt/top
mount -t tmpfs tmpfs /run
mount -t tmpfs tmpfs /tmp
chmod 1777 /tmp

echo "=== Test 0: /boot Low-Space Preflight Refusal (/dev/vda 300M ext4) ==="
mkfs.ext4 -q -F -L SMALL_BOOT /dev/vda
mount /dev/vda /small_boot
set +e
trap - ERR
PRE_OUT=$(blaze-kernel-pin --boot-root /small_boot --target-root / preflight 2>&1)
PRE_RC=$?
set -e
trap 'echo "STAGE3_KVM_FAIL: line $LINENO status $?" >&2' ERR
if [ "$PRE_RC" -ne 3 ]; then
    fail "Test 0: expected exit 3 for 300M /boot, got $PRE_RC ($PRE_OUT)"
fi
echo "$PRE_OUT" | grep -q "Gerekli: 460 MiB" || fail "Test 0: missing 'Gerekli: 460 MiB' in: $PRE_OUT"
echo "$PRE_OUT" | grep -q "blaze-gen gc" || fail "Test 0: missing 'blaze-gen gc' hint in: $PRE_OUT"
umount /small_boot
echo "TEST_0_PASS"

echo "=== Setup Btrfs Root (/dev/vdc) + ext4 /boot (/dev/vdb) ==="
mkfs.ext4 -q -F -L BLAZE_BOOT /dev/vdb
mkfs.btrfs -q -L BLAZE_ROOT /dev/vdc
mount /dev/vdc /mnt/top
btrfs subvolume create /mnt/top/root >/dev/null
btrfs subvolume create /mnt/top/var_lib_blaze >/dev/null
umount /mnt/top

mount -t btrfs -o subvol=root /dev/vdc /target
mkdir -p /target/{boot,dev,proc,sys,run,tmp,etc,var/lib/blaze,var/tmp}
chmod 1777 /target/var/tmp
mount -t btrfs -o subvol=var_lib_blaze /dev/vdc /target/var/lib/blaze
mount /dev/vdb /target/boot

cp -a /usr /target/
ln -sf usr/bin /target/bin
ln -sf usr/sbin /target/sbin
ln -sf usr/lib /target/lib
ln -sf usr/lib64 /target/lib64
mkdir -p /target/etc/{default,kernel,plymouth,udev/rules.d,dracut.conf.d}
mkdir -p /target/var/lib/blaze/dracut-state
echo "11112222333344445555666677778888" > /target/etc/machine-id
echo "GRUB_ENABLE_BLSCFG=true" > /target/etc/default/grub
echo "root=LABEL=BLAZE_ROOT ro quiet splash" > /target/etc/kernel/cmdline
printf "Theme=blazeos\nDeviceTimeout=2\n" > /target/etc/plymouth/plymouthd.conf
touch /target/etc/ld.so.conf
mkdir -p /target/boot/loader/entries
mkdir -p /target/lib/modules/7.3.6-test
mkdir -p /target/tmp/empty-dracut-conf

mount --bind /dev /target/dev
mount --bind /proc /target/proc
mount --bind /sys /target/sys
mount -t tmpfs tmpfs /target/run
mount -t tmpfs tmpfs /target/tmp
mkdir -p /target/tmp/empty-dracut-conf
chmod 1777 /target/tmp

echo "=== Test 1: Hardlink Pinning + Microcode BLS + Hash-Gated Real Dracut ==="
K1="7.3.6-test"
cp /usr/share/blaze-test/vmlinuz "/target/boot/vmlinuz-${K1}"
cp /usr/share/blaze-test/initrd-7.3.6-test.cpio.gz "/target/boot/initramfs-${K1}.img"
printf "AMD-UCODE-TEST" > /target/boot/amd-ucode.img
cat > "/target/boot/loader/entries/11112222333344445555666677778888-${K1}.conf" <<EOF
title BlazeOS (${K1})
version ${K1}
linux /vmlinuz-${K1}
initrd /amd-ucode.img /initramfs-${K1}.img
options root=LABEL=BLAZE_ROOT ro quiet
EOF

chroot /target blaze-gen init --layout-version 2 >/dev/null
chroot /target blaze-gen create --id gen-001 --reason initial --snapshot .blaze-snapshots/gen-001 >/dev/null
chroot /target blaze-gen transition gen-001 pending_txn >/dev/null
chroot /target blaze-kernel-pin pin --gen gen-001 --kernel "${K1}" --json >/dev/null
chroot /target blaze-gen transition gen-001 trial >/dev/null
chroot /target blaze-gen transition gen-001 good >/dev/null

K_NLINK=$(stat -c '%h' "/target/boot/blaze-generations/gen-001/vmlinuz-${K1}")
I_NLINK=$(stat -c '%h' "/target/boot/blaze-generations/gen-001/initramfs-${K1}.img")
[ "$K_NLINK" -eq 2 ] || fail "Test 1: expected kernel nlink=2, got $K_NLINK"
[ "$I_NLINK" -eq 2 ] || fail "Test 1: expected initrd nlink=2, got $I_NLINK"
grep -q "^initrd /amd-ucode.img /blaze-generations/gen-001/initramfs-${K1}.img$" \
    /target/boot/blaze-generations/gen-001/boot-entry.conf \
    || fail "Test 1: boot-entry.conf did not preserve /amd-ucode.img before pinned initramfs"

PIN_INITRD_SHA_BEFORE=$(sha256sum "/target/boot/blaze-generations/gen-001/initramfs-${K1}.img" | awk '{print $1}')
PIN_INITRD_INO_BEFORE=$(stat -c '%i' "/target/boot/blaze-generations/gen-001/initramfs-${K1}.img")

DRACUT_ENV_ARGS="--no-hostonly --no-kernel --no-compress --nostrip --no-early-microcode --conf /dev/null --confdir /tmp/empty-dracut-conf -m bash"

# First real dracut-sync run: no stamp yet -> rebuilds /boot/initramfs-7.3.6-test.img on new inode,
# MUST leave pinned hardlinked copy untouched!
DRACUT1=$(chroot /target env BLAZE_DRACUT_EXTRA_ARGS="$DRACUT_ENV_ARGS" blaze-kernel-pin dracut-sync --json)
echo "DRACUT1=$DRACUT1"
echo "$DRACUT1" | tr -d ' \n\r' | grep -q "\"rebuilt_kernels\":\[\"${K1}\"\]" || fail "Test 1: expected dracut1 to rebuild ${K1}: $DRACUT1"

PIN_INITRD_SHA_AFTER=$(sha256sum "/target/boot/blaze-generations/gen-001/initramfs-${K1}.img" | awk '{print $1}')
PIN_INITRD_INO_AFTER=$(stat -c '%i' "/target/boot/blaze-generations/gen-001/initramfs-${K1}.img")
[ "$PIN_INITRD_SHA_BEFORE" = "$PIN_INITRD_SHA_AFTER" ] || fail "Test 1: dracut-sync mutated pinned initramfs hash!"
[ "$PIN_INITRD_INO_BEFORE" = "$PIN_INITRD_INO_AFTER" ] || fail "Test 1: dracut-sync changed pinned initramfs inode!"

# Second run with identical inputs MUST skip
DRACUT2=$(chroot /target env BLAZE_DRACUT_EXTRA_ARGS="$DRACUT_ENV_ARGS" blaze-kernel-pin dracut-sync --json)
echo "DRACUT2=$DRACUT2"
echo "$DRACUT2" | tr -d ' \n\r' | grep -q "\"skipped_kernels\":\[\"${K1}\"\]" || fail "Test 1: expected dracut2 to skip ${K1}: $DRACUT2"

# Modifying /etc/plymouth/plymouthd.conf invalidates hash -> third run rebuilds
printf "Theme=blazeos\nDeviceTimeout=5\n" > /target/etc/plymouth/plymouthd.conf
DRACUT3=$(chroot /target env BLAZE_DRACUT_EXTRA_ARGS="$DRACUT_ENV_ARGS" blaze-kernel-pin dracut-sync --json)
echo "DRACUT3=$DRACUT3"
echo "$DRACUT3" | tr -d ' \n\r' | grep -q "\"rebuilt_kernels\":\[\"${K1}\"\]" || fail "Test 1: expected dracut3 to rebuild ${K1}: $DRACUT3"

echo "TEST_1_PASS"

echo "=== Test 2: Real kernel-install Remove Survival + Export Surviving Pinned Artifacts ==="
chroot /target env \
    KERNEL_INSTALL_MACHINE_ID="11112222333344445555666677778888" \
    KERNEL_INSTALL_BOOT_ROOT="/boot" \
    KERNEL_INSTALL_LAYOUT="bls" \
    /usr/lib/kernel/install.d/50-dracut.install remove "${K1}" "/boot/11112222333344445555666677778888/${K1}"
chroot /target env \
    KERNEL_INSTALL_MACHINE_ID="11112222333344445555666677778888" \
    KERNEL_INSTALL_BOOT_ROOT="/boot" \
    KERNEL_INSTALL_LAYOUT="bls" \
    /usr/lib/kernel/install.d/20-grub.install remove "${K1}" "/boot/11112222333344445555666677778888/${K1}"

test ! -e "/target/boot/vmlinuz-${K1}" || fail "Test 2: top-level vmlinuz-${K1} still exists"
test ! -e "/target/boot/initramfs-${K1}.img" || fail "Test 2: top-level initramfs-${K1}.img still exists"
test ! -e "/target/boot/loader/entries/11112222333344445555666677778888-${K1}.conf" || fail "Test 2: BLS entry still exists"

VERIFY1=$(chroot /target blaze-kernel-pin verify --gen gen-001 --json)
echo "VERIFY1=$VERIFY1"
echo "$VERIFY1" | grep -q '"outcome": "verified"' || fail "Test 2: verify failed after kernel removal: $VERIFY1"

tar -cf /dev/vdd -C /target/boot/blaze-generations/gen-001 "vmlinuz-${K1}" "initramfs-${K1}.img"
sync
echo "TEST_2_PHASE1_PASS"

echo "=== Test 3: GC Real /boot Free Space Reclamation (>= 40 MiB) ==="
K2="7.3.8-test"
mkdir -p "/target/lib/modules/${K2}"
cp /usr/share/blaze-test/vmlinuz "/target/boot/vmlinuz-${K2}"
cp /usr/share/blaze-test/vmlinuz "/target/lib/modules/${K2}/vmlinuz"
printf "INITRD-738-TEST-DATA" > "/target/boot/initramfs-${K2}.img"
cat > "/target/boot/loader/entries/11112222333344445555666677778888-${K2}.conf" <<EOF
title BlazeOS (${K2})
version ${K2}
linux /vmlinuz-${K2}
initrd /initramfs-${K2}.img
options root=LABEL=BLAZE_ROOT ro quiet
EOF

for g in gen-002 gen-003 gen-004 gen-005; do
    chroot /target blaze-gen create --id "$g" --reason dnf-upgrade --snapshot ".blaze-snapshots/$g" >/dev/null
    chroot /target blaze-gen transition "$g" pending_txn >/dev/null
    chroot /target blaze-kernel-pin pin --gen "$g" --kernel "${K2}" --json >/dev/null
    chroot /target blaze-gen transition "$g" trial >/dev/null
    chroot /target blaze-gen transition "$g" good >/dev/null
done

AVAIL_BEFORE=$(df -B1 --output=avail /target/boot | tail -n 1 | tr -d ' ')
GC_OUT=$(chroot /target blaze-kernel-pin gc --keep-good 4 --json)
echo "GC_OUT=$GC_OUT"
echo "$GC_OUT" | grep -q '"gen-001"' || fail "Test 3: expected gen-001 to be pruned by gc: $GC_OUT"
test ! -d /target/boot/blaze-generations/gen-001 || fail "Test 3: gen-001 archive dir still exists after gc"
test ! -d /target/var/lib/blaze/generations/gen-001 || fail "Test 3: gen-001 generation dir still exists after gc"
test ! -f /target/var/lib/blaze/generations/gen-001/manifest.json || fail "Test 3: gen-001 manifest still exists after gc"
AVAIL_AFTER=$(df -B1 --output=avail /target/boot | tail -n 1 | tr -d ' ')
RECLAIMED=$((AVAIL_AFTER - AVAIL_BEFORE))
echo "RECLAIMED_BYTES=$RECLAIMED (before=$AVAIL_BEFORE after=$AVAIL_AFTER)"
[ "$RECLAIMED" -ge 41943040 ] || fail "Test 3: expected >= 40 MiB reclaimed, got $RECLAIMED bytes"
echo "TEST_3_PASS"

echo "=== Test 4: In-Place Tamper Copy-Fallback Healing & Driver Gate ==="
ORIG_VMLINUZ_SHA=$(sha256sum "/target/lib/modules/${K2}/vmlinuz" | awk '{print $1}')
dd if=/dev/zero of="/target/boot/vmlinuz-${K2}" bs=4096 count=1 conv=notrunc status=none
VERIFY_HEAL=$(chroot /target blaze-kernel-pin verify --gen gen-005 --json)
echo "VERIFY_HEAL=$VERIFY_HEAL"
echo "$VERIFY_HEAL" | grep -q '"outcome": "repaired_via_copy"' || fail "Test 4: expected repaired_via_copy: $VERIFY_HEAL"
HEAL_NLINK=$(stat -c '%h' "/target/boot/blaze-generations/gen-005/vmlinuz-${K2}")
[ "$HEAL_NLINK" -eq 1 ] || fail "Test 4: expected isolated nlink=1 after repair, got $HEAL_NLINK"
HEAL_SHA=$(sha256sum "/target/boot/blaze-generations/gen-005/vmlinuz-${K2}" | awk '{print $1}')
[ "$HEAL_SHA" = "$ORIG_VMLINUZ_SHA" ] || fail "Test 4: healed hash mismatch ($HEAL_SHA vs $ORIG_VMLINUZ_SHA)"

# Driver Gate setup inside /target
K3="7.3.9-test"
mkdir -p "/target/lib/modules/${K3}/extra"
mkdir -p "/target/usr/src/akmods"
touch "/target/usr/src/akmods/nvidia-kmod.latest" "/target/usr/src/akmods/VirtualBox-kmod.latest"
mkdir -p "/target/tmp/pci/0000:01:00.0"
printf "0x10de\n" > "/target/tmp/pci/0000:01:00.0/vendor"
printf "0x030000\n" > "/target/tmp/pci/0000:01:00.0/class"
mkdir -p "/target/tmp/driver-bin"

cat > /target/tmp/driver-bin/akmods <<'EOF'
#!/usr/bin/bash
exit 0
EOF
cat > /target/tmp/driver-bin/mokutil <<'EOF'
#!/usr/bin/bash
echo "SecureBoot disabled"
exit 0
EOF
cat > /target/tmp/driver-bin/grubby <<'EOF'
#!/usr/bin/bash
echo "$*" >> /tmp/grubby.calls
exit 0
EOF
chmod +x /target/tmp/driver-bin/{akmods,mokutil,grubby}

cp /usr/share/blaze-test/vmlinuz "/target/boot/vmlinuz-${K3}"
printf "INITRD-739-TEST" > "/target/boot/initramfs-${K3}.img"
chroot /target blaze-gen create --id gen-006 --reason dnf-upgrade --snapshot .blaze-snapshots/gen-006 >/dev/null
chroot /target blaze-gen transition gen-006 pending_txn >/dev/null
chroot /target blaze-kernel-pin pin --gen gen-006 --kernel "${K3}" --json >/dev/null

# Critical NVIDIA missing .ko* while fake akmods exits 0 -> MUST exit 5, call grubby, mark bad + DRIVER_FAILED
set +e
trap - ERR
DG_FAIL_OUT=$(chroot /target env \
    BLAZE_PCI_DEVICES_DIR=/tmp/pci \
    BLAZE_AKMODS_BIN=/tmp/driver-bin/akmods \
    BLAZE_MOKUTIL_BIN=/tmp/driver-bin/mokutil \
    BLAZE_GRUBBY_BIN=/tmp/driver-bin/grubby \
    blaze-kernel-pin driver-gate --new-kernel "${K3}" --prev-kernel "${K2}" --gen gen-006 --json 2>&1)
DG_FAIL_RC=$?
set -e
trap 'echo "STAGE3_KVM_FAIL: line $LINENO status $?" >&2' ERR
[ "$DG_FAIL_RC" -eq 5 ] || fail "Test 4: expected driver-gate exit 5, got $DG_FAIL_RC ($DG_FAIL_OUT)"
grep -q -- "--set-default=/boot/vmlinuz-${K2}" /target/tmp/grubby.calls || fail "Test 4: grubby hold not called"
grep -q '"status": "bad"' /target/var/lib/blaze/generations/gen-006/manifest.json || fail "Test 4: gen-006 not marked bad"
grep -q 'DRIVER_FAILED' /target/var/lib/blaze/generations/gen-006/manifest.json || fail "Test 4: DRIVER_FAILED missing in gen-006 manifest"

# Now provide real nvidia.ko.xz while VirtualBox module stays missing -> MUST succeed (optional failed)
touch "/target/lib/modules/${K3}/extra/nvidia.ko.xz"
DG_PASS_OUT=$(chroot /target env \
    BLAZE_PCI_DEVICES_DIR=/tmp/pci \
    BLAZE_AKMODS_BIN=/tmp/driver-bin/akmods \
    BLAZE_MOKUTIL_BIN=/tmp/driver-bin/mokutil \
    BLAZE_GRUBBY_BIN=/tmp/driver-bin/grubby \
    blaze-kernel-pin driver-gate --new-kernel "${K3}" --prev-kernel "${K2}" --json)
echo "DG_PASS_OUT=$DG_PASS_OUT"
echo "$DG_PASS_OUT" | grep -q '"blocked": false' || fail "Test 4: expected blocked=false when nvidia built & VirtualBox optional failed"
echo "$DG_PASS_OUT" | grep -q '"VirtualBox"' || fail "Test 4: expected VirtualBox in optional_failures"
echo "TEST_4_PASS"

umount /target/tmp /target/run /target/sys /target/proc /target/dev
umount /target/boot /target/var/lib/blaze /target
sync
echo "STAGE3_KVM_PHASE1_PASS"
echo o > /proc/sysrq-trigger 2>/dev/null || true
sleep 2
"""


def run_qemu_vm(
    workdir: Path,
    kernel_path: Path,
    initrd_path: Path,
    drives: list[Path],
    mem_mb: int,
    success_sentinel: str,
    fail_sentinels: tuple[str, ...],
    label: str,
) -> int:
    qemu_cmd = [
        "podman",
        "run",
        "--rm",
        "--security-opt",
        "label=disable",
        "-v",
        f"{workdir}:/work",
        "-v",
        f"{kernel_path}:/work/boot_kernel:ro",
        "-v",
        f"{initrd_path}:/work/boot_initrd:ro",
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
            str(mem_mb),
            "-smp",
            "2",
            "-nographic",
            "-no-reboot",
            "-kernel",
            "/work/boot_kernel",
            "-initrd",
            "/work/boot_initrd",
            "-append",
            "console=ttyS0 panic=1 rdinit=/init",
        ]
    )
    for idx, drv in enumerate(drives):
        qemu_cmd.extend(["-drive", f"file=/work/{drv.name},format=raw,if=virtio"])

    print(f"Booting {label} (accel={accel})...")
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
            print(f"[{label}] {sline}")
            if success_sentinel in sline:
                passed = True
                break
            if any(fs in sline for fs in fail_sentinels):
                failed = True
                break
            if time.monotonic() > deadline:
                print(f"{label} timed out after 180s", file=sys.stderr)
                failed = True
                break
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
    return 0 if (passed and not failed) else 1


def main() -> int:
    blaze_gen_bin = RELEASE_DIR / "blaze-gen"
    blaze_pin_bin = RELEASE_DIR / "blaze-kernel-pin"
    for b in (blaze_gen_bin, blaze_pin_bin):
        if not b.is_file():
            print(
                f"Missing release binary {b}; run `cargo build --release -p blaze-generations -p blaze-kernel-pin` first.",
                file=sys.stderr,
            )
            return 1

    kernel = find_kernel()
    print(f"Using host kernel: {kernel}")

    with tempfile.TemporaryDirectory(prefix="blaze_stage3_kvm_") as tmp:
        workdir = Path(tmp)
        boot2_initrd = workdir / "initrd-7.3.6-test.cpio.gz"
        print("Building ~46 MiB bootable initramfs payload for gen-001...")
        build_pinned_bootable_initrd(boot2_initrd)

        stage = workdir / "initrd"
        init_stage_dirs(stage)

        host_bins = [Path(p) for p in HOST_TOOLS if Path(p).exists()]
        all_bins = host_bins + [blaze_gen_bin, blaze_pin_bin]
        libs = resolve_shared_libs(all_bins)

        for hp in host_bins + libs:
            copy_with_symlinks(stage, hp)
        for dp in HOST_DATA_FILES:
            p = Path(dp)
            if p.exists():
                copy_with_symlinks(stage, p)
        for dd in HOST_DATA_DIRS:
            copy_host_dir(stage, Path(dd))

        if not (stage / "usr/bin/sh").exists() and (stage / "usr/bin/bash").exists():
            os.symlink("bash", stage / "usr/bin/sh")
        if not (stage / "usr/bin/modprobe").exists() and (stage / "usr/bin/kmod").exists():
            os.symlink("kmod", stage / "usr/bin/modprobe")

        shutil.copy2(blaze_gen_bin, stage / "usr/bin/blaze-gen")
        shutil.copy2(blaze_pin_bin, stage / "usr/bin/blaze-kernel-pin")

        test_assets = stage / "usr/share/blaze-test"
        test_assets.mkdir(parents=True, exist_ok=True)
        shutil.copy2(kernel, test_assets / "vmlinuz")
        shutil.copy2(boot2_initrd, test_assets / "initrd-7.3.6-test.cpio.gz")

        init_path = stage / "init"
        init_path.write_text(INIT_SCRIPT, encoding="utf-8")
        init_path.chmod(0o755)

        initrd_img = workdir / "stage3-phase1.cpio.gz"
        build_newc_cpio(stage, initrd_img, compresslevel=1)

        small_boot = workdir / "small_boot.img"
        main_boot = workdir / "main_boot.img"
        main_root = workdir / "main_root.img"
        export_disk = workdir / "export.img"
        subprocess.run(["truncate", "-s", "300M", str(small_boot)], check=True)
        subprocess.run(["truncate", "-s", "1024M", str(main_boot)], check=True)
        subprocess.run(["truncate", "-s", "8G", str(main_root)], check=True)
        subprocess.run(["truncate", "-s", "128M", str(export_disk)], check=True)

        t0 = time.monotonic()
        rc1 = run_qemu_vm(
            workdir=workdir,
            kernel_path=kernel,
            initrd_path=initrd_img,
            drives=[small_boot, main_boot, main_root, export_disk],
            mem_mb=1536,
            success_sentinel="STAGE3_KVM_PHASE1_PASS",
            fail_sentinels=("STAGE3_KVM_FAIL", "Kernel panic"),
            label="VM-Phase1",
        )
        if rc1 != 0:
            print("Stage 3 KVM Phase 1 FAILED", file=sys.stderr)
            return 1

        # Extract exact surviving pinned kernel + initramfs exported by Test 2 and boot Phase 2 VM
        extracted_dir = workdir / "extracted_gen001"
        extracted_dir.mkdir(parents=True, exist_ok=True)
        with tarfile.open(export_disk, mode="r:") as tf:
            tf.extract("vmlinuz-7.3.6-test", extracted_dir, filter="data")
            tf.extract("initramfs-7.3.6-test.img", extracted_dir, filter="data")

        pinned_k = extracted_dir / "vmlinuz-7.3.6-test"
        pinned_i = extracted_dir / "initramfs-7.3.6-test.img"
        if not pinned_k.is_file() or not pinned_i.is_file():
            print("Missing exported surviving pinned kernel/initramfs from export.img", file=sys.stderr)
            return 1

        rc2 = run_qemu_vm(
            workdir=workdir,
            kernel_path=pinned_k,
            initrd_path=pinned_i,
            drives=[],
            mem_mb=768,
            success_sentinel="BOOTED_PINNED_GEN_001_OK",
            fail_sentinels=("Kernel panic",),
            label="VM-Phase2-PinnedBoot",
        )
        elapsed = time.monotonic() - t0
        if rc2 != 0:
            print(f"Stage 3 KVM Phase 2 bootability proof FAILED in {elapsed:.1f}s", file=sys.stderr)
            return 1

        print(f"Real Stage 3 KVM verification PASSED in {elapsed:.1f}s")
        return 0


if __name__ == "__main__":
    raise SystemExit(main())
