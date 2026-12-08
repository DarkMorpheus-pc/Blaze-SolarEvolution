#!/usr/bin/env python3
"""Real GNU GRUB2 (i386-pc) + Linux kernel + Btrfs + Niri KVM end-to-end verification for Stage 7.

Exercises without `-kernel` bypass on Phase 2 boots (SeaBIOS -> GRUB2 -> blscfg -> Linux):
  Test A: Real execution of `/usr/lib/blaze/health-check/{required.d,wanted.d}` (`10-systemd-critical-units`,
          `20-niri-system-config` using real `/usr/bin/niri validate`, `30-gpu-akmods-gate`, `40-rootfs-rw`,
          `10-vboxdrv-check`, `20-network-online`, `30-pipewire-user`), `/dev/null` mask, timeout SIGKILL,
          and `/var/lib/blaze` `0755` permission invariant.
  Test B (T5): `TRIAL(2)` service crash (`10-systemd-critical-units` failing on broken `akrepd.service`) ->
          `/usr/libexec/blazeos-system-health` (`bless-boot --auto-reboot`) blocks `mark-good`, reboots
          autonomously across `boot_tries 2 -> 1 -> 0` -> GRUB boots `gen-good` fallback snapshot ->
          `reconcile-boot` swaps Btrfs `root` back to `gen-good` -> Boot 4 heals, passes `bless-boot`,
          seals `GOOD`, and `/var/lib/blaze/health/history.jsonl` retains failed `gen-bad-svc` records.
  Test C (T4): Unprivileged UID 1000 `solar-session` promotes valid custom config to
          `~/.local/state/blazeos/last_good_config/`, then corrupt `niri.kdl`, `config.toml`, and
          regular-file `~/.config/niri/config.kdl` are quarantined, healed from `last_good_config`,
          noticed in `session-recovery.json` (`root_rollback_triggered: false`), and leave
          `/boot/grub2/grubenv` and `GenerationStore` completely untouched.
  Test D: `< 3s` early compositor crash recovers custom config in-session (`EarlyCompositorCrash`),
          `--recovery-status`/`--dismiss-recovery`/`--reset-system-default`/`--restore-last-good` work,
          and an unmodified system-default crash propagates non-zero for `solar-session-wrapper` `pixman`.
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
OVERLAY_DIR = REPO_ROOT / "blazeos_custom_apps"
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
    "/usr/bin/cmp",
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
    "/usr/bin/modinfo",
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
    "/usr/bin/sleep",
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
    RELEASE_DIR / "blaze-recovery",
    RELEASE_DIR / "solar-session",
    OVERLAY_DIR / "usr/bin/niri",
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
    for d in [
        "usr/bin",
        "usr/libexec",
        "usr/lib/blaze/health-check/required.d",
        "usr/lib/blaze/health-check/wanted.d",
        "usr/lib64",
        "usr/share/grub",
        "usr/share/wayland-sessions",
        "etc/solarui",
        "etc/sddm",
        "dev",
        "proc",
        "sys",
        "tmp",
        "run",
    ]:
        (stage / d).mkdir(parents=True, exist_ok=True)
    if not (stage / "usr/sbin").exists() and not (stage / "usr/sbin").is_symlink():
        os.symlink("bin", stage / "usr/sbin")
    for link_name, target in [
        ("bin", "usr/bin"),
        ("sbin", "usr/sbin"),
        ("lib", "usr/lib"),
        ("lib64", "usr/lib64"),
    ]:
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

MOCK_SYSTEMCTL = r"""#!/usr/bin/bash
STATE_DIR="${BLAZE_MOCK_SYSTEMD_DIR:-/run/mock-systemd}"
if [ "${1:-}" = "--no-block" ] && [ "${2:-}" = "reboot" ]; then
    touch /run/reboot-requested
    exit 0
fi
if [ "${1:-}" = "is-active" ]; then
    shift
    [ "${1:-}" = "--quiet" ] && shift
    unit="${1:-}"
    [ -f "$STATE_DIR/$unit" ] || exit 1
    st=$(awk -F= '$1=="ActiveState"{print $2}' "$STATE_DIR/$unit")
    [ "$st" = "active" ]
    exit $?
fi
if [ "${1:-}" = "get-default" ]; then
    cat "$STATE_DIR/default-target" 2>/dev/null || echo "graphical.target"
    exit 0
fi
if [ "${1:-}" = "show" ]; then
    prop=""
    shift
    while [ $# -gt 0 ]; do
        case "$1" in
            -p) prop="$2"; shift 2 ;;
            --value) shift ;;
            -*) shift ;;
            *) unit="$1"; shift ;;
        esac
    done
    f="$STATE_DIR/${unit}"
    if [ ! -f "$f" ]; then
        [ "$prop" = "LoadState" ] && echo "not-found" || true
        exit 0
    fi
    awk -F= -v k="$prop" '$1==k{print $2; exit}' "$f"
    exit 0
fi
exit 0
"""

COMPOSITOR_WRAP_NIRI = r"""#!/usr/bin/bash
REAL_NIRI="/usr/bin/niri.real"
[ -x "$REAL_NIRI" ] || REAL_NIRI="/usr/bin/niri"
if [ "${1:-}" = "validate" ]; then
    exec "$REAL_NIRI" "$@"
fi
if [ "${1:-}" = "--session" ]; then
    if [ "${FORCE_DISPLAY_FAIL:-0}" = "1" ]; then
        exit 1
    fi
    cfg=""
    prev=""
    for a in "$@"; do
        if [ "$prev" = "-c" ]; then
            cfg="$a"
            break
        fi
        prev="$a"
    done
    if [ -n "$cfg" ] && grep -q 'force-early-crash' "$cfg" 2>/dev/null; then
        exit 1
    fi
    sleep "${MOCK_NIRI_RUN_SECS:-0.25}"
    exit 0
fi
exec "$REAL_NIRI" "$@"
"""

GUEST_DISK_INIT = r"""#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/bin:/usr/sbin:/bin:/sbin

mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
ln -sfn /proc/self/fd /dev/fd
mkdir -p /sysroot /run /tmp /boot

CMDLINE=$(cat /proc/cmdline)
echo "[GUEST] cmdline=$CMDLINE"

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

STAGE_FILE="/sysroot/var/lib/blaze/stage7-phase"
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

guest_fail() {
    echo "STAGE7_GUEST_FAIL: phase=${PHASE:-unset} msg=$*" >&2
    poweroff_clean
}

on_guest_err() {
    local rc=$?
    echo "STAGE7_GUEST_FAIL: phase=${PHASE:-unset} line=$1 rc=$rc" >&2
    poweroff_clean
}
trap 'on_guest_err $LINENO' ERR

setup_mock_systemd() {
    local root="$1"
    local akrep_state="$2"
    mkdir -p "$root/run/systemd/system" "$root/run/mock-systemd"
    printf 'graphical.target\n' > "$root/run/mock-systemd/default-target"
    printf 'LoadState=loaded\nActiveState=active\nSubState=running\n' > "$root/run/mock-systemd/graphical.target"
    printf 'LoadState=loaded\nActiveState=active\nSubState=running\n' > "$root/run/mock-systemd/display-manager.service"
    printf 'LoadState=loaded\nActiveState=active\nSubState=running\n' > "$root/run/mock-systemd/sddm.service"
    printf 'LoadState=loaded\nActiveState=active\nSubState=running\n' > "$root/run/mock-systemd/dbus-broker.service"
    printf 'LoadState=loaded\nActiveState=active\nSubState=running\n' > "$root/run/mock-systemd/systemd-logind.service"
    printf 'LoadState=loaded\nActiveState=inactive\nSubState=dead\nResult=success\n' > "$root/run/mock-systemd/polkit.service"
    printf 'LoadState=loaded\nUnitFileState=enabled\nActiveState=%s\nSubState=%s\n' \
        "$akrep_state" "$([ "$akrep_state" = "active" ] && echo running || echo failed)" \
        > "$root/run/mock-systemd/akrepd.service"
    printf 'LoadState=loaded\nActiveState=active\nSubState=running\n' > "$root/run/mock-systemd/NetworkManager.service"
}

case "$PHASE" in
    test_b_t5_trial1)
        echo "  [GUEST] Boot 1 of T5: akrepd failed -> system-health blocks mark-good & reboots (tries 2 -> 1)"
        setup_mock_systemd /sysroot failed
        chroot /sysroot grub2-editenv /boot/grub2/grubenv list | grep -q '^boot_tries=1$'
        REC=$(chroot /sysroot blaze-bootctl --btrfs-device /dev/vda3 --json reconcile-boot --once-per-boot)
        echo "$REC" | grep -q '"outcome": "trial_attempt_recorded"'

        HRC=0
        chroot /sysroot /usr/libexec/blazeos-system-health >/tmp/health1.log 2>&1 || HRC=$?
        [ "$HRC" -eq 8 ] || { cat /tmp/health1.log; guest_fail "T5 Boot 1 expected rc=8 got $HRC"; }
        [ -f /sysroot/run/reboot-requested ] || guest_fail "T5 Boot 1: expected --auto-reboot trigger"
        chroot /sysroot grub2-editenv /boot/grub2/grubenv list | grep -q '^boot_success=0$'
        grep -q '"required_passed": false' /sysroot/var/lib/blaze/health/last-system-health.json
        grep -q '10-systemd-critical-units' /sysroot/var/lib/blaze/health/last-system-health.json
        echo "test_b_t5_trial2" > "$STAGE_FILE"
        echo "TEST_B_BOOT1_BLOCKED_REBOOT"
        reboot_clean
        ;;

    test_b_t5_trial2)
        echo "  [GUEST] Boot 2 of T5: second required.d failure consumes final try (tries 1 -> 0)"
        setup_mock_systemd /sysroot failed
        chroot /sysroot grub2-editenv /boot/grub2/grubenv list | grep -q '^boot_tries=0$'
        REC=$(chroot /sysroot blaze-bootctl --btrfs-device /dev/vda3 --json reconcile-boot --once-per-boot)
        echo "$REC" | grep -q '"boot_tries": 0'

        HRC=0
        chroot /sysroot /usr/libexec/blazeos-system-health >/tmp/health2.log 2>&1 || HRC=$?
        [ "$HRC" -eq 8 ] || { cat /tmp/health2.log; guest_fail "T5 Boot 2 expected rc=8 got $HRC"; }
        [ -f /sysroot/run/reboot-requested ] || guest_fail "T5 Boot 2: expected --auto-reboot trigger"
        echo "test_b_t5_snap_rollback" > "$STAGE_FILE"
        echo "TEST_B_BOOT2_EXHAUSTED_REBOOT"
        reboot_clean
        ;;

    test_b_t5_snap_rollback)
        echo "  [GUEST] Boot 3 of T5: GRUB selected ro fallback snapshot -> reconcile-boot swaps root to gen-good"
        echo "$CMDLINE" | grep -q 'subvol=root/.blaze-snapshots/gen-good' \
            || guest_fail "T5 Boot 3: expected fallback snapshot boot, cmdline=$CMDLINE"
        grep -q 'gen-bad-svc' /sysroot/var/lib/blaze/health/history.jsonl
        REC3=$(chroot /sysroot blaze-bootctl --btrfs-device /dev/vda3 --json reconcile-boot --once-per-boot)
        echo "REC3=$REC3"
        echo "$REC3" | grep -q '"outcome": "rolled_back_trial_exhausted"'
        echo "$REC3" | grep -q '"active_generation_id": "gen-good"'
        echo "$REC3" | grep -q '"reboot_recommended": true'
        echo "test_b_t5_restored" > "$STAGE_FILE"
        echo "TEST_B_BOOT3_ROLLED_BACK"
        reboot_clean
        ;;

    test_b_t5_restored)
        echo "  [GUEST] Boot 4: writable gen-good root recovered -> blazeos-system-health seals GOOD"
        grep -q 'OK_ROOT' /sysroot/etc/root-ok
        setup_mock_systemd /sysroot active
        chroot /sysroot blaze-bootctl --btrfs-device /dev/vda3 --json reconcile-boot --once-per-boot >/dev/null
        chmod 0700 /sysroot/var/lib/blaze # test permission restoration back to 0755
        chroot /sysroot /usr/libexec/blazeos-system-health --json >/tmp/bless_ok.json
        cat /tmp/bless_ok.json | grep -q '"required_passed": true'
        [ "$(stat -c '%a' /sysroot/var/lib/blaze)" = "755" ] || guest_fail "var/lib/blaze not 755 (got $(stat -c '%a' /sysroot/var/lib/blaze))"
        chroot /sysroot grub2-editenv /boot/grub2/grubenv list | grep -q '^boot_success=1$'
        chroot /sysroot grub2-editenv /boot/grub2/grubenv list | grep -q '^boot_counter=0$'

        # Verify failed gen-bad-svc health diagnostics survived the root rollback inside var-lib-blaze.
        grep -Eq '"generation_id":[[:space:]]*"gen-bad-svc"' /sysroot/var/lib/blaze/health/history.jsonl
        grep -Eq '"required_passed":[[:space:]]*false' /sysroot/var/lib/blaze/health/history.jsonl
        echo "TEST_B_T5_REAL_GRUB_PASS"

        echo "=== Test C (T4): UID 1000 Tier 2 Session Health without touching GRUB/GenerationStore ==="
        BEFORE_GRUB=$(sha256sum /sysroot/boot/grub2/grubenv | awk '{print $1}')
        BEFORE_EVENTS=$(wc -l < /sysroot/var/lib/blaze/generations/events.jsonl)

        chmod 1777 /sysroot/tmp
        mv -f /sysroot/usr/bin/niri /sysroot/usr/bin/niri.real
        mkdir -p /sysroot/opt/mock-niri-path /sysroot/home/testuser/.config/solarui /sysroot/home/testuser/.config/niri /sysroot/home/testuser/.local/share/solarui
        cp -f /opt/stage7/compositor-wrap-niri /sysroot/opt/mock-niri-path/niri
        chmod 0755 /sysroot/opt/mock-niri-path/niri

        cat > /sysroot/home/testuser/.config/solarui/niri.kdl << 'UKDL'
// user custom healthy config
hotkey-overlay {
    skip-at-startup
}
binds {
    Mod+Return { spawn "alacritty"; }
}
UKDL
        cat > /sysroot/home/testuser/.config/solarui/config.toml << 'UTOML'
[taskbar]
enabled = true
UTOML
        chown -R 1000:1000 /sysroot/home/testuser

        # 1. Healthy UID 1000 run survives 100ms window and promotes last_good_config.
        chroot --userspec=1000:1000 /sysroot /usr/bin/env -i \
            HOME=/home/testuser \
            PATH=/opt/mock-niri-path:/usr/bin:/bin \
            XDG_RUNTIME_DIR=/tmp \
            BLAZE_SESSION_CRASH_WINDOW_MS=100 \
            MOCK_NIRI_RUN_SECS=0.25 \
            /usr/bin/solar-session >/tmp/sess_ok.log 2>&1

        [ -f /sysroot/home/testuser/.local/state/blazeos/last_good_config/niri.kdl ]
        [ -f /sysroot/home/testuser/.local/state/blazeos/last_good_config/config.toml ]
        [ -f /sysroot/home/testuser/.local/state/blazeos/last_good_config/metadata.json ]
        [ "$(stat -c '%a' /sysroot/home/testuser/.local/state/blazeos/last_good_config)" = "700" ]
        [ "$(stat -c '%a' /sysroot/home/testuser/.local/state/blazeos/last_good_config/niri.kdl)" = "600" ]

        # 2. Break user niri.kdl + config.toml + regular-file legacy config.kdl
        printf 'layout { BROKEN_SYNTAX !!! }\n' > /sysroot/home/testuser/.config/solarui/niri.kdl
        printf '[broken\n===invalid\n' > /sysroot/home/testuser/.config/solarui/config.toml
        rm -f /sysroot/home/testuser/.config/niri/config.kdl
        printf 'BROKEN_LEGACY_POISON !!!\n' > /sysroot/home/testuser/.config/niri/config.kdl
        chown -R 1000:1000 /sysroot/home/testuser

        CRC=0
        chroot --userspec=1000:1000 /sysroot /usr/bin/env -i \
            HOME=/home/testuser \
            PATH=/opt/mock-niri-path:/usr/bin:/bin \
            /usr/bin/solar-session --check-config --json >/tmp/check_bad.json 2>&1 || CRC=$?
        [ "$CRC" -ne 0 ] || { cat /tmp/check_bad.json; guest_fail "check-config expected non-zero"; }
        grep -q '"valid": false' /tmp/check_bad.json

        chroot --userspec=1000:1000 /sysroot /usr/bin/env -i \
            HOME=/home/testuser \
            PATH=/opt/mock-niri-path:/usr/bin:/bin \
            XDG_RUNTIME_DIR=/tmp \
            BLAZE_SESSION_CRASH_WINDOW_MS=100 \
            MOCK_NIRI_RUN_SECS=0.25 \
            /usr/bin/solar-session >/tmp/sess_recover.log 2>&1

        grep -q 'user custom healthy config' /sysroot/home/testuser/.config/solarui/niri.kdl
        grep -q 'enabled = true' /sysroot/home/testuser/.config/solarui/config.toml
        [ -L /sysroot/home/testuser/.config/niri/config.kdl ]
        grep -q '"pending_notice": true' /sysroot/home/testuser/.local/state/blazeos/session-recovery.json
        grep -q '"root_rollback_triggered": false' /sysroot/home/testuser/.local/state/blazeos/session-recovery.json
        grep -q '"fallback_source": "last_good"' /sysroot/home/testuser/.local/state/blazeos/session-recovery.json
        [ "$(ls -1 /sysroot/home/testuser/.local/state/blazeos/broken_config | wc -l)" -ge 2 ]
        echo "TEST_C_T4_PASS"

        echo "=== Test D: Early < 3s Crash Recovery + CLI + Stock Pixman Pass-Through ==="
        chroot --userspec=1000:1000 /sysroot /usr/bin/env -i \
            HOME=/home/testuser PATH=/opt/mock-niri-path:/usr/bin:/bin \
            /usr/bin/solar-session --dismiss-recovery >/dev/null
        grep -q '"pending_notice": false' /sysroot/home/testuser/.local/state/blazeos/session-recovery.json

        cat > /sysroot/home/testuser/.config/solarui/niri.kdl << 'ECKDL'
// force-early-crash
hotkey-overlay {
    skip-at-startup
}
ECKDL
        chown 1000:1000 /sysroot/home/testuser/.config/solarui/niri.kdl

        chroot --userspec=1000:1000 /sysroot /usr/bin/env -i \
            HOME=/home/testuser \
            PATH=/opt/mock-niri-path:/usr/bin:/bin \
            XDG_RUNTIME_DIR=/tmp \
            BLAZE_SESSION_CRASH_WINDOW_MS=400 \
            MOCK_NIRI_RUN_SECS=0.55 \
            /usr/bin/solar-session >/tmp/sess_crash_rec.log 2>&1

        grep -q 'user custom healthy config' /sysroot/home/testuser/.config/solarui/niri.kdl
        grep -q '"reason": "early_compositor_crash"' /sysroot/home/testuser/.local/state/blazeos/session-recovery.json
        grep -q '"pending_notice": true' /sysroot/home/testuser/.local/state/blazeos/session-recovery.json

        # Reset to system default -> restore back to last_good via CLI
        chroot --userspec=1000:1000 /sysroot /usr/bin/env -i \
            HOME=/home/testuser PATH=/opt/mock-niri-path:/usr/bin:/bin \
            /usr/bin/solar-session --reset-system-default >/dev/null
        ! grep -q 'user custom healthy config' /sysroot/home/testuser/.config/solarui/niri.kdl

        # Unmodified system default display failure must propagate non-zero exit (no false config quarantine)
        DF_RC=0
        chroot --userspec=1000:1000 /sysroot /usr/bin/env -i \
            HOME=/home/testuser PATH=/opt/mock-niri-path:/usr/bin:/bin \
            XDG_RUNTIME_DIR=/tmp BLAZE_SESSION_CRASH_WINDOW_MS=400 FORCE_DISPLAY_FAIL=1 \
            /usr/bin/solar-session >/tmp/sess_disp_fail.log 2>&1 || DF_RC=$?
        [ "$DF_RC" -ne 0 ] || guest_fail "Test D: stock config display failure must exit non-zero"
        grep -q '"pending_notice": false' /sysroot/home/testuser/.local/state/blazeos/session-recovery.json

        chroot --userspec=1000:1000 /sysroot /usr/bin/env -i \
            HOME=/home/testuser PATH=/opt/mock-niri-path:/usr/bin:/bin \
            /usr/bin/solar-session --restore-last-good >/dev/null
        grep -q 'user custom healthy config' /sysroot/home/testuser/.config/solarui/niri.kdl

        AFTER_GRUB=$(sha256sum /sysroot/boot/grub2/grubenv | awk '{print $1}')
        AFTER_EVENTS=$(wc -l < /sysroot/var/lib/blaze/generations/events.jsonl)
        [ "$BEFORE_GRUB" = "$AFTER_GRUB" ] || guest_fail "T4: Tier 2 mutated grubenv"
        [ "$BEFORE_EVENTS" = "$AFTER_EVENTS" ] || guest_fail "T4: Tier 2 mutated GenerationStore"

        echo "TEST_D_PASS"
        echo "STAGE7_HEALTH_KVM_ALL_PASS"
        poweroff_clean
        ;;

    *)
        guest_fail "unknown stage7 phase '$PHASE'"
        ;;
esac
"""

BUILDER_INIT = r"""#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/bin:/usr/sbin:/bin:/sbin

fail() {
    echo "STAGE7_KVM_FAIL: $*" >&2
    exit 1
}
trap 'echo "STAGE7_KVM_FAIL: line $LINENO status $?" >&2' ERR

mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
ln -sfn /proc/self/fd /dev/fd
mkdir -p /run /tmp /target /mnt/top

echo "=== Partition /dev/vda (BIOS boot + ext4 /boot + Btrfs v2 /) & install GRUB2 ==="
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
mkdir -p /target/{boot,home,dev,proc,sys,tmp,run,var/log,var/lib/blaze,var/lib/flatpak,var/lib/containers,var/lib/libvirt,var/cache,etc/blazeos,etc/default,etc/grub.d,etc/blaze-dracut,etc/solarui,etc/sddm,usr/bin,usr/sbin,usr/lib/blaze/health-check/required.d,usr/lib/blaze/health-check/wanted.d,usr/lib/systemd/user,usr/libexec,usr/lib64,usr/share/grub,usr/share/wayland-sessions}
mount /dev/vda2 /target/boot
mount -o subvol=home /dev/vda3 /target/home
mount -o subvol=var-log /dev/vda3 /target/var/log
mount -o subvol=var-lib-blaze /dev/vda3 /target/var/lib/blaze
chmod 0755 /target/var/lib/blaze

cp -a /usr/bin/* /target/usr/bin/
cp -a /usr/libexec/* /target/usr/libexec/ 2>/dev/null || true
cp -a /usr/lib64/* /target/usr/lib64/
cp -a /usr/lib/blaze /target/usr/lib/
cp -a /usr/lib/grub /target/usr/lib/
cp -a /usr/share/grub/* /target/usr/share/grub/
cp -a /etc/solarui/* /target/etc/solarui/
cp -a /etc/sddm/* /target/etc/sddm/
cp -a /usr/share/wayland-sessions/* /target/usr/share/wayland-sessions/
ln -sfn bin /target/usr/sbin
ln -sfn usr/bin /target/bin
ln -sfn usr/sbin /target/sbin
ln -sfn usr/lib /target/lib
ln -sfn usr/lib64 /target/lib64

printf 'pipewire stub\n' > /target/usr/bin/pipewire
chmod 0755 /target/usr/bin/pipewire
printf '[Unit]\nDescription=PipeWire stub\n' > /target/usr/lib/systemd/user/pipewire.service

printf '11112222333344445555666677778888\n' > /target/etc/machine-id
printf 'root:x:0:0:root:/root:/bin/bash\ntestuser:x:1000:1000:testuser:/home/testuser:/bin/bash\n' > /target/etc/passwd
printf 'root:x:0:\ntestuser:x:1000:\n' > /target/etc/group
printf '2\n' > /target/etc/blazeos/layout_version
printf 'NAME=BlazeOS\nVERSION_ID=45\n' > /target/etc/os-release
printf 'LABEL=BLAZE_ROOT / btrfs subvol=root,compress=zstd:1 0 0\nLABEL=BLAZE_BOOT /boot ext4 defaults 0 2\n' > /target/etc/fstab
printf 'GRUB_TIMEOUT=0\nGRUB_DEFAULT=saved\nGRUB_ENABLE_BLSCFG=true\nGRUB_TERMINAL_INPUT=console\nGRUB_TERMINAL_OUTPUT="serial console"\n' > /target/etc/default/grub
printf 'root=LABEL=BLAZE_ROOT ro console=ttyS0 rootflags=subvol=root\n' > /target/etc/kernel-cmdline-seed
echo "OK_ROOT" > /target/etc/root-ok

mkdir -p /target/boot/grub2 /target/boot/loader/entries
cp -f /opt/stage7/vmlinuz-host /target/boot/vmlinuz-__KVER__
cp -f /opt/stage7/guest-initramfs.img /target/boot/initramfs-__KVER__.img
cat > /target/boot/loader/entries/11112222333344445555666677778888-__KVER__.conf << 'BLS1'
title BlazeOS (__KVER__)
version __KVER__
id 11112222333344445555666677778888-__KVER__
linux /vmlinuz-__KVER__
initrd /initramfs-__KVER__.img
options root=LABEL=BLAZE_ROOT rw console=ttyS0 rootflags=subvol=root
BLS1

cp -f /opt/stage7/00_header /target/etc/grub.d/00_header
cp -f /opt/stage7/09_berp /target/etc/grub.d/09_berp
cp -f /opt/stage7/10_linux /target/etc/grub.d/10_linux
cp -f /opt/stage7/10_reset_boot_success /target/etc/grub.d/10_reset_boot_success
cp -f /opt/stage7/99_berp /target/etc/grub.d/99_berp
chmod 0755 /target/etc/grub.d/*

grub2-editenv /target/boot/grub2/grubenv create
grub2-editenv /target/boot/grub2/grubenv set boot_counter=0 boot_success=1 blaze_txn=idle boot_tries=0 saved_entry="11112222333344445555666677778888-__KVER__"

mount --bind /dev /target/dev
mount --bind /proc /target/proc
mount --bind /sys /target/sys
mount -t tmpfs tmpfs /target/run
mkdir -p /target/run/systemd/system /target/run/mock-systemd
printf 'graphical.target\n' > /target/run/mock-systemd/default-target
printf 'LoadState=loaded\nActiveState=active\nSubState=running\n' > /target/run/mock-systemd/graphical.target
printf 'LoadState=loaded\nActiveState=active\nSubState=running\n' > /target/run/mock-systemd/display-manager.service
printf 'LoadState=loaded\nActiveState=active\nSubState=running\n' > /target/run/mock-systemd/sddm.service
printf 'LoadState=loaded\nActiveState=active\nSubState=running\n' > /target/run/mock-systemd/dbus-broker.service
printf 'LoadState=loaded\nActiveState=active\nSubState=running\n' > /target/run/mock-systemd/systemd-logind.service
printf 'LoadState=loaded\nActiveState=inactive\nSubState=dead\nResult=success\n' > /target/run/mock-systemd/polkit.service
printf 'LoadState=loaded\nUnitFileState=enabled\nActiveState=active\nSubState=running\n' > /target/run/mock-systemd/akrepd.service
printf 'LoadState=loaded\nActiveState=active\nSubState=running\n' > /target/run/mock-systemd/NetworkManager.service

echo "=== Test A: Real Tier 1 health-check scripts (Niri, GPU/akmods, Btrfs RW, /dev/null mask, timeout) ==="
# 1. Clean pass across all real scripts
HC_OK=$(chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json health-check)
echo "$HC_OK" | grep -q '"required_passed": true' || fail "Test A1: expected required_passed true ($HC_OK)"
[ "$(stat -c '%a' /target/var/lib/blaze)" = "755" ] || fail "Test A1: /var/lib/blaze not 755"

# 2. Corrupt /etc/solarui/niri.kdl -> real 20-niri-system-config fails (exit 8)
cp -f /target/etc/solarui/niri.kdl /tmp/niri.kdl.orig
printf 'layout { BROKEN_SYNTAX !!! }\n' > /target/etc/solarui/niri.kdl
set +e
chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json health-check >/tmp/hc_bad_niri.json 2>&1
RC_BN=$?
set -e
[ "$RC_BN" -eq 8 ] || fail "Test A2: expected exit 8 on corrupt /etc/solarui/niri.kdl, got $RC_BN"
grep -q '20-niri-system-config' /tmp/hc_bad_niri.json || fail "Test A2: expected 20-niri-system-config failure"

# 3. Masking 20-niri-system-config via /etc/blaze/health-check/required.d -> /dev/null allows pass
mkdir -p /target/etc/blaze/health-check/required.d
ln -sfn /dev/null /target/etc/blaze/health-check/required.d/20-niri-system-config
HC_MASK=$(chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json health-check)
echo "$HC_MASK" | grep -q '"required_passed": true' || fail "Test A3: expected /dev/null mask to pass"
rm -f /target/etc/blaze/health-check/required.d/20-niri-system-config
cp -f /tmp/niri.kdl.orig /target/etc/solarui/niri.kdl

# 4. GPU/akmods check under mock NVIDIA PCI + VirtualBox wanted warning
mkdir -p /target/tmp/mock-pci/0000_01_00_0 /target/usr/src/akmods /target/usr/lib/modules/__KVER__/extra
printf '0x10de\n' > /target/tmp/mock-pci/0000_01_00_0/vendor
printf '0x030000\n' > /target/tmp/mock-pci/0000_01_00_0/class
touch /target/usr/src/akmods/nvidia-kmod.latest /target/usr/src/akmods/VirtualBox-kmod.latest
set +e
BLAZE_PCI_DEVICES_DIR=/tmp/mock-pci BLAZE_KERNEL_VERSION=__KVER__ \
    chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json health-check >/tmp/hc_nv_miss.json 2>&1
RC_NV=$?
set -e
[ "$RC_NV" -eq 8 ] || fail "Test A4a: missing nvidia.ko should exit 8, got $RC_NV"
grep -q '30-gpu-akmods-gate' /tmp/hc_nv_miss.json
grep -q '10-vboxdrv-check' /tmp/hc_nv_miss.json

touch /target/usr/lib/modules/__KVER__/extra/nvidia.ko.xz
HC_NV_OK=$(BLAZE_PCI_DEVICES_DIR=/tmp/mock-pci BLAZE_KERNEL_VERSION=__KVER__ \
    chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json health-check)
echo "$HC_NV_OK" | grep -q '"required_passed": true' || fail "Test A4b: nvidia.ko present should pass even with vboxdrv warning"
echo "$HC_NV_OK" | grep -q '"wanted_warnings": 1' || fail "Test A4b: expected wanted_warnings=1 for missing vboxdrv"
rm -rf /target/tmp/mock-pci /target/usr/src/akmods/nvidia-kmod.latest /target/usr/src/akmods/VirtualBox-kmod.latest

# 5. Btrfs root_old_* leftover detection & timeout SIGKILL check
printf '42 1 0:30 /root_old_123 / rw,relatime shared:1 - btrfs /dev/vda3 rw,subvol=/root_old_123\n' > /target/tmp/bad-mountinfo
set +e
BLAZE_MOUNTINFO_PATH=/tmp/bad-mountinfo chroot /target /usr/lib/blaze/health-check/required.d/40-rootfs-rw
RC_RO=$?
set -e
[ "$RC_RO" -eq 1 ] || fail "Test A5a: root_old_* mount should fail 40-rootfs-rw"
rm -f /target/tmp/bad-mountinfo

printf '#!/bin/sh\nsleep 20\n' > /target/etc/blaze/health-check/required.d/99-hang-test
chmod 0755 /target/etc/blaze/health-check/required.d/99-hang-test
set +e
chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json health-check --timeout-secs 1 >/tmp/hc_timeout.json 2>&1
RC_TO=$?
set -e
[ "$RC_TO" -eq 8 ] || fail "Test A5b: expected exit 8 on hung check"
grep -q '"status": "timed_out"' /tmp/hc_timeout.json
rm -f /target/etc/blaze/health-check/required.d/99-hang-test

echo "TEST_A_PASS"

echo "=== Install GRUB2 and create gen-good (GOOD) + gen-bad-svc (TRIAL(2)) ==="
grub2-install --target=i386-pc --boot-directory=/target/boot /dev/vda >/dev/null
chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json grub-sync --force-mkconfig >/dev/null
grub2-script-check /target/boot/grub2/grub.cfg

chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json txn-begin --id gen-good >/dev/null
chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json txn-commit --gen gen-good --no-driver-gate >/dev/null
chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json mark-good >/dev/null

# Second generation diverges root marker & goes into TRIAL(2) for Test B (T5)
chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json txn-begin --id gen-bad-svc --tries 2 >/dev/null
echo "BROKEN_SVC_ROOT" > /target/etc/root-ok
chroot /target blaze-bootctl --btrfs-device /dev/vda3 --json txn-commit --gen gen-bad-svc --no-driver-gate >/dev/null

echo "test_b_t5_trial1" > /target/var/lib/blaze/stage7-phase
sync
umount /target/run /target/sys /target/proc /target/dev /target/var/lib/blaze /target/var/log /target/home /target/boot /target
sync
echo "PHASE1_DONE"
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
        *qemu_args,
    ]
    res = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, check=False)
    output = (res.stdout or "") + "\n" + (res.stderr or "")
    if res.returncode != 0:
        raise RuntimeError(f"QEMU exited {res.returncode}:\n{output}")
    return output


def main() -> int:
    t0 = time.monotonic()
    for p in RUST_BINS:
        if not p.is_file():
            raise FileNotFoundError(f"Missing binary: {p}")

    kver, vmlinuz = detect_host_kernel()
    print(f"Using kernel: {vmlinuz} ({kver})")

    with tempfile.TemporaryDirectory(prefix="blaze_stage7_kvm_") as td:
        tmp = Path(td)
        disk_img = tmp / "stage7-disk.raw"
        subprocess.run(["truncate", "-s", "8G", str(disk_img)], check=True)

        stage = tmp / "stage"
        init_stage_dirs(stage)
        host_bins = [Path(p) for p in HOST_TOOLS if Path(p).exists()]
        all_bins = host_bins + list(RUST_BINS)
        libs = resolve_shared_libs(all_bins)
        for p in host_bins + libs:
            copy_with_symlinks(stage, p)
        for p in RUST_BINS:
            dst = stage / "usr/bin" / p.name
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(p, dst)
            dst.chmod(0o755)
        shutil.copytree(Path("/usr/lib/grub/i386-pc"), stage / "usr/lib/grub/i386-pc", dirs_exist_ok=True)
        for p in Path("/usr/share/grub").iterdir():
            if p.is_file():
                shutil.copy2(p, stage / "usr/share/grub" / p.name)

        # Install real Stage 7 overlay scripts, system Niri configs, and mock systemd helper
        req_dst = stage / "usr/lib/blaze/health-check/required.d"
        want_dst = stage / "usr/lib/blaze/health-check/wanted.d"
        for p in (OVERLAY_DIR / "usr/lib/blaze/health-check/required.d").iterdir():
            shutil.copy2(p, req_dst / p.name)
            (req_dst / p.name).chmod(0o755)
        for p in (OVERLAY_DIR / "usr/lib/blaze/health-check/wanted.d").iterdir():
            shutil.copy2(p, want_dst / p.name)
            (want_dst / p.name).chmod(0o755)

        shutil.copy2(OVERLAY_DIR / "usr/libexec/blazeos-system-health", stage / "usr/libexec/blazeos-system-health")
        (stage / "usr/libexec/blazeos-system-health").chmod(0o755)
        shutil.copy2(OVERLAY_DIR / "etc/solarui/niri.kdl", stage / "etc/solarui/niri.kdl")
        shutil.copy2(OVERLAY_DIR / "etc/sddm/niri.kdl", stage / "etc/sddm/niri.kdl")
        shutil.copy2(OVERLAY_DIR / "usr/share/wayland-sessions/solarui.desktop", stage / "usr/share/wayland-sessions/solarui.desktop")

        systemctl_p = stage / "usr/bin/systemctl"
        systemctl_p.write_text(MOCK_SYSTEMCTL, encoding="utf-8")
        systemctl_p.chmod(0o755)

        opt = stage / "opt/stage7"
        opt.mkdir(parents=True, exist_ok=True)
        comp_wrap = opt / "compositor-wrap-niri"
        comp_wrap.write_text(COMPOSITOR_WRAP_NIRI, encoding="utf-8")
        comp_wrap.chmod(0o755)

        # Build guest_stage BEFORE embedding vmlinuz-host into builder's /opt/stage7.
        guest_initramfs = tmp / "guest-initramfs.img"
        guest_stage = tmp / "guest_stage"
        shutil.copytree(stage, guest_stage, symlinks=True)
        ginit = guest_stage / "init"
        ginit.write_text(GUEST_DISK_INIT.replace("__KVER__", kver), encoding="utf-8")
        ginit.chmod(0o755)
        build_newc_cpio(guest_stage, guest_initramfs)

        shutil.copy2(vmlinuz, opt / "vmlinuz-host")
        host_kernel = tmp / "vmlinuz-host"
        shutil.copy2(vmlinuz, host_kernel)
        (opt / "00_header").write_text(GRUB_00_HEADER, encoding="utf-8")
        shutil.copy2(OVERLAY_DIR / "etc/grub.d/09_berp", opt / "09_berp")
        (opt / "10_linux").write_text(GRUB_10_LINUX, encoding="utf-8")
        (opt / "10_reset_boot_success").write_text(GRUB_10_RESET, encoding="utf-8")
        (opt / "99_berp").write_text(GRUB_99_BERP_TEST.replace("__KVER__", kver), encoding="utf-8")
        shutil.copy2(guest_initramfs, opt / "guest-initramfs.img")

        binit = stage / "init"
        binit.write_text(BUILDER_INIT.replace("__KVER__", kver), encoding="utf-8")
        binit.chmod(0o755)
        builder_initramfs = tmp / "builder-initramfs.img"
        build_newc_cpio(stage, builder_initramfs)

        print("Phase 1: Provisioning GPT + ext4 /boot + Btrfs v2 / + GRUB2 & running Test A...")
        out1 = run_qemu(
            [
                "-kernel", str(host_kernel),
                "-initrd", str(builder_initramfs),
                "-append", "console=ttyS0 rdinit=/init panic=1",
                "-drive", f"file={disk_img},format=raw,if=virtio",
                "-no-reboot",
            ],
            tmp,
            timeout=120,
        )
        if "TEST_A_PASS" not in out1 or "PHASE1_DONE" not in out1:
            raise AssertionError(f"Phase 1 / Test A failed:\n{out1}")
        print("  -> TEST_A_PASS")

        print("Phase 2: Booting disk via real SeaBIOS -> GRUB2 for Test B (T5), Test C (T4), Test D...")
        out2 = run_qemu(
            [
                "-drive", f"file={disk_img},format=raw,if=virtio",
                "-boot", "order=c",
            ],
            tmp,
            timeout=150,
        )
        for line in out2.splitlines():
            if any(
                tag in line
                for tag in (
                    "[GUEST]",
                    "TEST_B_",
                    "REC3=",
                    "TEST_C_",
                    "TEST_D_",
                    "STAGE7_HEALTH_KVM_ALL_PASS",
                )
            ):
                print(f"  {line}")

        for marker in (
            "TEST_B_BOOT1_BLOCKED_REBOOT",
            "TEST_B_BOOT2_EXHAUSTED_REBOOT",
            "TEST_B_BOOT3_ROLLED_BACK",
            "TEST_B_T5_REAL_GRUB_PASS",
            "TEST_C_T4_PASS",
            "TEST_D_PASS",
            "STAGE7_HEALTH_KVM_ALL_PASS",
        ):
            assert marker in out2, f"Missing marker {marker} in Phase 2 output:\n{out2}"

        dt = time.monotonic() - t0
        print(f"Real Stage 7 SeaBIOS -> GRUB2 + Tier 1 & Tier 2 KVM verification PASSED in {dt:.1f}s")
    return 0


if __name__ == "__main__":
    sys.exit(main())
