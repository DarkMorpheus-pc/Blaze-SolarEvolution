#!/usr/bin/env python3
"""Real Linux kernel + KVM Btrfs end-to-end verification for Stage 2 (`blaze-layout`).

Exercises:
  Test A: Low-space (< 5 GiB) Btrfs rejection with zero mutations.
  Test B: Full v1 -> v2 migration across all 5 persistent subvolumes, 0755 blaze
          normalization, nofail-free fstab, immutable +i layout_version=2,
          layout_version=1 generation exclusion from eligible-rollback, and
          idempotent second run (`already_v2`).
  Test C: Root snapshot rollback proof verifying /etc/* rolls back while /var/log,
          /var/lib/blaze/generations, and /var/lib/libvirt survive intact.
  Test D: Full `blaze-layout revert` restoration + interrupted `.migrating` power-cut
          crash recovery back to v2.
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
    "/usr/bin/bash",
    "/usr/bin/btrfs",
    "/usr/bin/mkfs.btrfs",
    "/usr/bin/mount",
    "/usr/bin/umount",
    "/usr/bin/findmnt",
    "/usr/bin/cp",
    "/usr/bin/sha256sum",
    "/usr/bin/lsattr",
    "/usr/bin/chattr",
    "/usr/bin/chroot",
    "/usr/bin/mkdir",
    "/usr/bin/rmdir",
    "/usr/bin/mv",
    "/usr/bin/rm",
    "/usr/bin/cat",
    "/usr/bin/stat",
    "/usr/bin/chmod",
    "/usr/bin/chown",
    "/usr/bin/ln",
    "/usr/bin/grep",
    "/usr/bin/awk",
    "/usr/bin/sleep",
    "/usr/bin/test",
    "/usr/bin/ls",
    "/usr/bin/head",
]


def find_kernel() -> Path:
    env_k = os.environ.get("BLAZE_TEST_KERNEL")
    if env_k:
        p = Path(env_k)
        if not p.is_file():
            raise FileNotFoundError(f"BLAZE_TEST_KERNEL not found: {p}")
        return p
    candidates = sorted(
        (p for p in Path("/boot").glob("vmlinuz-*") if "rescue" not in p.name and os.access(p, os.R_OK)),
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

    rel = str(host_path).lstrip("/")
    dst = stage / rel
    # If ancestor directory (e.g. /lib64 -> usr/lib64) is already symlinked into stage,
    # dst is reachable through that symlink once real_dst is populated.
    if dst.exists() or dst.is_symlink():
        return
    if host_path.is_symlink():
        dst.parent.mkdir(parents=True, exist_ok=True)
        os.symlink(os.readlink(host_path), dst)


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

    trailer = b"TRAILER!!!\x00"
    header = (
        f"070701{ino:08X}{0:08X}{0:08X}{0:08X}{1:08X}{0:08X}"
        f"{0:08X}{0:08X}{0:08X}{0:08X}{0:08X}{len(trailer):08X}{0:08X}"
    ).encode("ascii")
    buf.write(header)
    buf.write(trailer)
    while buf.tell() % 4 != 0:
        buf.write(b"\x00")

    with gzip.open(out_cpio_gz, "wb", compresslevel=6) as gz:
        gz.write(buf.getvalue())


INIT_SCRIPT = r"""#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/bin:/usr/sbin:/bin:/sbin

fail() {
    echo "STAGE2_KVM_FAIL: $*" >&2
    exit 1
}

trap 'echo "STAGE2_KVM_FAIL: line $LINENO status $?" >&2' ERR

mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
mkdir -p /run /tmp /small /target /mnt/top
mount -t tmpfs tmpfs /run
mount -t tmpfs tmpfs /tmp

echo "=== Prepare Test A (2G low-space Btrfs disk /dev/vda) ==="
mkfs.btrfs -q -L SMALL_BTRFS /dev/vda
mount /dev/vda /small
btrfs subvolume create /small/root >/dev/null
mkdir -p /small/root/{usr/bin,usr/lib,usr/lib64,dev,proc,sys,run,etc,var/log,var/lib/blaze}
ln -sf usr/bin /small/root/bin
ln -sf usr/lib /small/root/lib
ln -sf usr/lib64 /small/root/lib64
umount /small

mount -t btrfs -o subvol=root /dev/vda /small
mount --bind /usr /small/usr
mount --bind /dev /small/dev
mount --bind /proc /small/proc
mount --bind /sys /small/sys
mount -t tmpfs tmpfs /small/run

SMALL_UUID=$(btrfs filesystem show /dev/vda | awk '/uuid:/ {print $4; exit}')
cat > /small/etc/fstab <<EOF
UUID=${SMALL_UUID} / btrfs subvol=root,compress=zstd:1 0 0
EOF

if chroot /small /usr/bin/blaze-layout migrate --context offline-update --json >/tmp/test_a.out 2>&1; then
    fail "Test A: low-space 2G Btrfs unexpectedly succeeded"
fi
grep -qi "insufficient" /tmp/test_a.out || fail "Test A: expected insufficient space error, got: $(cat /tmp/test_a.out)"
test ! -f /small/etc/blazeos/layout_version || fail "Test A mutated layout_version"
echo "TEST_A_PASS"

umount /small/run /small/sys /small/proc /small/dev /small/usr
umount /small

echo "=== Prepare Test B (12G Btrfs disk /dev/vdb) ==="
mkfs.btrfs -q -L MAIN_BTRFS /dev/vdb
mount /dev/vdb /mnt/top
btrfs subvolume create /mnt/top/root >/dev/null
btrfs subvolume create /mnt/top/home >/dev/null
MAIN_UUID=$(btrfs filesystem show /dev/vdb | awk '/uuid:/ {print $4; exit}')
umount /mnt/top

mount -t btrfs -o subvol=root,compress=zstd:1 /dev/vdb /target
mkdir -p /target/{home,dev,proc,sys,run,tmp,etc/blazeos,etc/flatpak,etc/containers,var/log/journal,var/lib/blaze/sddm,var/lib/flatpak/repo,var/lib/containers/storage/overlay}
mount -t btrfs -o subvol=home,compress=zstd:1 /dev/vdb /target/home
cp -a /usr /target/
cp -a /lib* /target/ 2>/dev/null || true
ln -sf /usr/bin /target/bin
mount --bind /dev /target/dev
mount --bind /proc /target/proc
mount --bind /sys /target/sys
mount -t tmpfs tmpfs /target/run
mount -t tmpfs tmpfs /target/tmp

cat > /target/etc/fstab <<EOF
# BlazeOS KVM test fstab
UUID=${MAIN_UUID} / btrfs subvol=root,compress=zstd:1 0 0
UUID=${MAIN_UUID} /home btrfs subvol=home,compress=zstd:1 0 0
EOF

echo "log-line-1" > /target/var/log/boot.log
ln -s boot.log /target/var/log/latest.log
echo "sddm-wallpaper" > /target/var/lib/blaze/sddm/bg.txt
chmod 0700 /target/var/lib/blaze
printf '[core]\nrepo_version=1\n' > /target/var/lib/flatpak/repo/config
echo "layer-data" > /target/var/lib/containers/storage/overlay/layer.tar
echo "flatpak-etc-v1" > /target/etc/flatpak/test.conf
printf '[storage]\ndriver = "overlay"\n' > /target/etc/containers/storage.conf

# Seed layout_version=1 generation before migration
chroot /target /usr/bin/blaze-gen init --layout-version 1
chroot /target /usr/bin/blaze-gen create --id gen-v1 --reason initial --snapshot .blaze-snapshots/gen-v1 --layout-version 1
chroot /target /usr/bin/blaze-gen transition gen-v1 pending_txn
chroot /target /usr/bin/blaze-gen transition gen-v1 trial
chroot /target /usr/bin/blaze-gen transition gen-v1 good

BOOT_SHA_BEFORE=$(sha256sum /target/var/log/boot.log | awk '{print $1}')
LAYER_SHA_BEFORE=$(sha256sum /target/var/lib/containers/storage/overlay/layer.tar | awk '{print $1}')

# Run Test B migration
chroot /target /usr/bin/blaze-layout migrate --context offline-update --json >/tmp/test_b.json
cat /tmp/test_b.json
grep -q '"outcome": "migrated"' /tmp/test_b.json || fail "Test B expected outcome=migrated"

# Verify 5 subvolumes mounted, permissions 0755, sha256 identical, nofail absent, immutable +i
test "$(stat -c '%a' /target/var/lib/blaze)" = "755" || fail "var/lib/blaze mode not 755"
test "$(sha256sum /target/var/log/boot.log | awk '{print $1}')" = "$BOOT_SHA_BEFORE" || fail "boot.log sha mismatch"
test "$(sha256sum /target/var/lib/containers/storage/overlay/layer.tar | awk '{print $1}')" = "$LAYER_SHA_BEFORE" || fail "layer.tar sha mismatch"
test -L /target/var/log/latest.log || fail "latest.log symlink lost"
ls -l /target/var/log/latest.log | grep -q 'boot.log' || fail "latest.log symlink target mismatch"
if grep -q 'nofail' /target/etc/fstab; then
    fail "nofail found in /etc/fstab"
fi
for mp in /var/log /var/lib/blaze /var/lib/flatpak /var/lib/containers /var/lib/libvirt; do
    chroot /target findmnt -no FSTYPE "$mp" | grep -qx btrfs || fail "$mp not mounted as btrfs"
done
test "$(cat /target/etc/blazeos/layout_version)" = "2" || fail "layout_version != 2"
lsattr /target/etc/blazeos/layout_version | grep -q 'i' || fail "immutable +i not set on layout_version"

# Verify gen-v1 preserved for manual inspection but excluded from auto-rollback
chroot /target /usr/bin/blaze-gen show gen-v1 >/dev/null
if chroot /target /usr/bin/blaze-gen eligible-rollback | grep -q 'gen-v1'; then
    fail "gen-v1 should be excluded from eligible-rollback after layout_version=2"
fi
chroot /target /usr/bin/blaze-gen verify-events

# Idempotency check
chroot /target /usr/bin/blaze-layout migrate --context postinstall --json >/tmp/test_b2.json
grep -q '"outcome": "already_v2"' /tmp/test_b2.json || fail "Expected already_v2 on repeat migrate"
echo "TEST_B_PASS"

echo "=== Test C: Root Rollback Survival Proof ==="
btrfs subvolume create /target/.blaze-snapshots >/dev/null
btrfs subvolume snapshot -r /target /target/.blaze-snapshots/snap-v2 >/dev/null

# Simulate broken update on @root + post-update writes in persistent subvolumes
echo "flatpak-etc-BROKEN" > /target/etc/flatpak/test.conf
echo "post-crash-evidence" > /target/var/log/post-crash.log
echo "vm-disk-bytes" > /target/var/lib/libvirt/vm1.img
chroot /target /usr/bin/blaze-gen create --id gen-v2-bad --reason dnf-offline-upgrade --snapshot .blaze-snapshots/snap-v2
chroot /target /usr/bin/blaze-gen transition gen-v2-bad pending_txn
chroot /target /usr/bin/blaze-gen transition gen-v2-bad bad

# Unmount subvols, roll back @root to snap-v2 via subvolid=5, remount cleanly
umount /target/var/lib/libvirt /target/var/lib/containers /target/var/lib/flatpak /target/var/lib/blaze /target/var/log /target/home
umount /target/tmp /target/run /target/sys /target/proc /target/dev
umount /target

mount -t btrfs -o subvolid=5 /dev/vdb /mnt/top
mv /mnt/top/root /mnt/top/root_old
btrfs subvolume snapshot /mnt/top/root_old/.blaze-snapshots/snap-v2 /mnt/top/root >/dev/null
btrfs property set -ts /mnt/top/root ro false
rmdir /mnt/top/root/.blaze-snapshots || ls -la /mnt/top/root/.blaze-snapshots
mv /mnt/top/root_old/.blaze-snapshots /mnt/top/root/.blaze-snapshots
# Note: root_old still had .pre-migration sub-dirs; delete cleanly with subvolume delete after removing read-only snapshots if any
rm -rf /mnt/top/root_old/var/log.pre-migration /mnt/top/root_old/var/lib/blaze.pre-migration /mnt/top/root_old/var/lib/flatpak.pre-migration /mnt/top/root_old/var/lib/containers.pre-migration 2>/dev/null || true
btrfs subvolume delete /mnt/top/root_old >/dev/null
umount /mnt/top

mount -t btrfs -o subvol=root,compress=zstd:1 /dev/vdb /target
mount --bind /dev /target/dev
mount --bind /proc /target/proc
mount --bind /sys /target/sys
mount -t tmpfs tmpfs /target/run
mount -t tmpfs tmpfs /target/tmp
chroot /target mount -a

test "$(cat /target/etc/flatpak/test.conf)" = "flatpak-etc-v1" || fail "/etc/flatpak did not roll back"
test "$(cat /target/var/log/post-crash.log)" = "post-crash-evidence" || fail "post-crash.log lost after root rollback"
test "$(cat /target/var/lib/libvirt/vm1.img)" = "vm-disk-bytes" || fail "libvirt vm1.img lost after root rollback"
chroot /target /usr/bin/blaze-gen show gen-v2-bad >/dev/null
echo "TEST_C_PASS"

echo "=== Test D: Revert & Power-Cut Crash Recovery ==="
chroot /target /usr/bin/blaze-layout revert --json >/tmp/test_d_revert.json
cat /tmp/test_d_revert.json
test "$(cat /target/etc/blazeos/layout_version)" = "1" || fail "revert did not restore layout_version=1"
test "$(cat /target/var/log/post-crash.log)" = "post-crash-evidence" || fail "revert lost post-crash.log"
test "$(cat /target/var/lib/libvirt/vm1.img)" = "vm-disk-bytes" || fail "revert lost vm1.img"
if chroot /target findmnt -no TARGET /var/log >/dev/null 2>&1; then
    fail "/var/log still separately mounted after revert"
fi

# Simulate mid-migration power loss: partial stale var-log.migrating on subvolid=5
mount -t btrfs -o subvolid=5 /dev/vdb /mnt/top
btrfs subvolume create /mnt/top/var-log.migrating >/dev/null
echo "stale-partial" > /mnt/top/var-log.migrating/stale.tmp
umount /mnt/top

chroot /target /usr/bin/blaze-layout migrate --context manual --json >/tmp/test_d_resume.json
grep -q '"outcome": "migrated"' /tmp/test_d_resume.json || fail "Power-cut resume migrate failed"
test ! -e /target/var/log/stale.tmp || fail "Stale .migrating content leaked into migrated /var/log"
test "$(cat /target/var/log/boot.log)" = "log-line-1" || fail "boot.log lost across crash resume"
test "$(cat /target/etc/blazeos/layout_version)" = "2" || fail "layout_version != 2 after crash resume"
echo "TEST_D_PASS"

echo "STAGE2_KVM_ALL_PASS"
echo o > /proc/sysrq-trigger 2>/dev/null || true
sleep 2
"""


def main() -> int:
    blaze_layout_bin = RELEASE_DIR / "blaze-layout"
    blaze_gen_bin = RELEASE_DIR / "blaze-gen"
    for b in (blaze_layout_bin, blaze_gen_bin):
        if not b.is_file():
            print(f"Missing release binary: {b}", file=sys.stderr)
            return 1

    kernel = find_kernel()
    print(f"Using kernel: {kernel}")

    with tempfile.TemporaryDirectory(prefix="blaze_stage2_kvm_") as tmp:
        workdir = Path(tmp)
        stage = workdir / "initrd"
        for d in ["usr/bin", "usr/sbin", "bin", "sbin", "lib", "lib64", "dev", "proc", "sys", "etc"]:
            (stage / d).mkdir(parents=True, exist_ok=True)
        (stage / "lib").rmdir()
        if Path("/lib").is_symlink():
            os.symlink("usr/lib", stage / "lib")
        else:
            (stage / "lib").mkdir()
        (stage / "lib64").rmdir()
        if Path("/lib64").is_symlink():
            os.symlink("usr/lib64", stage / "lib64")
        else:
            (stage / "lib64").mkdir()

        host_bins = [Path(p) for p in HOST_TOOLS if Path(p).exists()]
        all_bins = host_bins + [blaze_layout_bin, blaze_gen_bin]
        libs = resolve_shared_libs(all_bins)

        for hp in host_bins + libs:
            copy_with_symlinks(stage, hp)

        # Ensure /bin/sh and /usr/sbin symlinks exist if needed inside initrd/chroot
        if not (stage / "usr/bin/sh").exists() and (stage / "usr/bin/bash").exists():
            os.symlink("bash", stage / "usr/bin/sh")
        if not (stage / "bin/bash").exists():
            os.symlink("../usr/bin/bash", stage / "bin/bash")
        if not (stage / "bin/sh").exists():
            os.symlink("../usr/bin/bash", stage / "bin/sh")

        shutil.copy2(blaze_layout_bin, stage / "usr/bin/blaze-layout")
        shutil.copy2(blaze_gen_bin, stage / "usr/bin/blaze-gen")

        init_path = stage / "init"
        init_path.write_text(INIT_SCRIPT, encoding="utf-8")
        init_path.chmod(0o755)

        initrd_img = workdir / "initramfs.cpio.gz"
        build_newc_cpio(stage, initrd_img)

        small_disk = workdir / "small.img"
        main_disk = workdir / "main.img"
        subprocess.run(["truncate", "-s", "2G", str(small_disk)], check=True)
        subprocess.run(["truncate", "-s", "12G", str(main_disk)], check=True)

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
                "1024",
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
                "file=/work/small.img,format=raw,if=virtio",
                "-drive",
                "file=/work/main.img,format=raw,if=virtio",
            ]
        )

        print(f"Booting real Btrfs VM (accel={accel})...")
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
        lines: list[str] = []
        assert proc.stdout is not None
        deadline = time.monotonic() + 180.0
        try:
            for line in proc.stdout:
                lines.append(line.rstrip())
                print(f"[VM] {line.rstrip()}")
                if "STAGE2_KVM_ALL_PASS" in line:
                    passed = True
                    break
                if "STAGE2_KVM_FAIL" in line or "Kernel panic" in line:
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
            print(f"Real Btrfs KVM verification PASSED in {elapsed:.1f}s")
            return 0
        print(f"Real Btrfs KVM verification FAILED in {elapsed:.1f}s", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
