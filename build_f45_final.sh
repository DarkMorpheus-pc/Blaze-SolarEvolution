#!/bin/bash
set -euo pipefail
export LC_ALL=C.UTF-8 LANG=C.UTF-8
export PATH="${HOME}/bin:${HOME}/.local/bin:/usr/local/bin:/usr/local/sbin:$PATH"

ROOT_DIR="${BLAZEOS_ROOT:-$(pwd)}"
TARGET_ARCH="${BLAZE_ARCH:-x86_64}"
BASE_ISO_ARG="${BASE_ISO:-}"
OUT_ISO_ARG="${OUT_ISO:-}"
WORK_ARG="${WORK:-}"
OVERLAY_ARG="${BLAZEOS_OVERLAY:-}"
PRINT_CONFIG=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --arch)
            [[ $# -ge 2 ]] || { echo "ERROR: --arch requires x86_64 or aarch64" >&2; exit 2; }
            TARGET_ARCH="$2"; shift 2 ;;
        --arch=*)
            TARGET_ARCH="${1#*=}"; shift ;;
        --base-iso)
            [[ $# -ge 2 ]] || { echo "ERROR: --base-iso requires a path" >&2; exit 2; }
            BASE_ISO_ARG="$2"; shift 2 ;;
        --base-iso=*)
            BASE_ISO_ARG="${1#*=}"; shift ;;
        --out-iso)
            [[ $# -ge 2 ]] || { echo "ERROR: --out-iso requires a path" >&2; exit 2; }
            OUT_ISO_ARG="$2"; shift 2 ;;
        --out-iso=*)
            OUT_ISO_ARG="${1#*=}"; shift ;;
        --work)
            [[ $# -ge 2 ]] || { echo "ERROR: --work requires a directory" >&2; exit 2; }
            WORK_ARG="$2"; shift 2 ;;
        --work=*)
            WORK_ARG="${1#*=}"; shift ;;
        --overlay)
            [[ $# -ge 2 ]] || { echo "ERROR: --overlay requires a directory" >&2; exit 2; }
            OVERLAY_ARG="$2"; shift 2 ;;
        --overlay=*)
            OVERLAY_ARG="${1#*=}"; shift ;;
        --print-config)
            PRINT_CONFIG=1; shift ;;
        -h|--help)
            echo "Usage: $0 [--arch x86_64|aarch64] [--base-iso FILE] [--out-iso FILE] [--work DIR] [--overlay DIR] [--print-config]"
            exit 0 ;;
        *)
            echo "ERROR: Unknown argument: $1" >&2; exit 2 ;;
    esac
done

case "$TARGET_ARCH" in
    x86_64|amd64) TARGET_ARCH="x86_64" ;;
    aarch64|arm64) TARGET_ARCH="aarch64" ;;
    *)
        echo "ERROR: Unsupported architecture '$TARGET_ARCH' (expected x86_64 or aarch64)" >&2
        exit 2 ;;
esac

HOST_ARCH="$(uname -m)"
[[ "$HOST_ARCH" == "arm64" ]] && HOST_ARCH="aarch64"

if [ "$TARGET_ARCH" = "x86_64" ]; then
    BASE_ISO="${BASE_ISO_ARG:-$ROOT_DIR/f45_base/Fedora-Workstation-Live-45-1.4.x86_64.iso}"
    OUT_ISO="${OUT_ISO_ARG:-$ROOT_DIR/Blaze-SolarEvolution-5.14.4-RC-x86_64.iso}"
    CANONICAL_ISO_LINK="$ROOT_DIR/Blaze-SolarEvolution-5-x86_64.iso"
    WORK="${WORK_ARG:-$ROOT_DIR/work_f45_stable}"
    OVERLAY="${OVERLAY_ARG:-$ROOT_DIR/blazeos_custom_apps}"
    BLAZE_RPM_OUT="$ROOT_DIR/packaging/out"
    KITTY_URL="https://github.com/kovidgoyal/kitty/releases/download/v0.49.1/kitty-0.49.1-x86_64.txz"
    EXPECTED_ELF_MACHINE="62"
else
    BASE_ISO="${BASE_ISO_ARG:-$ROOT_DIR/f45_base/Fedora-Workstation-Live-45-1.4.aarch64.iso}"
    OUT_ISO="${OUT_ISO_ARG:-$ROOT_DIR/Blaze-SolarEvolution-5.14.4-RC-aarch64.iso}"
    CANONICAL_ISO_LINK="$ROOT_DIR/Blaze-SolarEvolution-5-aarch64.iso"
    WORK="${WORK_ARG:-$ROOT_DIR/work_f45_stable_aarch64}"
    OVERLAY="${OVERLAY_ARG:-$WORK/overlay}"
    BLAZE_RPM_OUT="$ROOT_DIR/packaging/out-aarch64"
    KITTY_URL="https://github.com/kovidgoyal/kitty/releases/download/v0.49.1/kitty-0.49.1-arm64.txz"
    EXPECTED_ELF_MACHINE="183"
fi

BLAZE_REPO_DIR="$BLAZE_RPM_OUT/repo"
INITRD_ISO_PATH="/boot/${TARGET_ARCH}/loader/initrd"
SPICE_USB_HELPER_DIR="spice-gtk-${TARGET_ARCH}"
ROOTFS_SRC="$WORK/rootfs"
NEW_SQUASHFS="$WORK/LiveOS/squashfs.img"
PATCHED_INITRD="$WORK/initrd_work/patched_initrd"
GRUB_CFG="$WORK/iso_mods/boot/grub2/grub.cfg"
SOLARUI_SRC="$ROOT_DIR/solarui"

if [ "$PRINT_CONFIG" -eq 1 ]; then
    cat <<EOF
TARGET_ARCH=$TARGET_ARCH
HOST_ARCH=$HOST_ARCH
BASE_ISO=$BASE_ISO
OUT_ISO=$OUT_ISO
CANONICAL_ISO_LINK=$CANONICAL_ISO_LINK
WORK=$WORK
OVERLAY=$OVERLAY
BLAZE_REPO_DIR=$BLAZE_REPO_DIR
INITRD_ISO_PATH=$INITRD_ISO_PATH
KITTY_URL=$KITTY_URL
SPICE_USB_HELPER_DIR=$SPICE_USB_HELPER_DIR
EXPECTED_ELF_MACHINE=$EXPECTED_ELF_MACHINE
EOF
    exit 0
fi

if [ "$TARGET_ARCH" = "aarch64" ] && [ "$(realpath -m "$OVERLAY")" = "$(realpath -m "$ROOT_DIR/blazeos_custom_apps")" ]; then
    echo "Refusing to build aarch64 ISO directly from x86_64 blazeos_custom_apps; run scripts/stage-arm64-overlay.sh first." >&2
    exit 1
fi

echo "=== [0/5] Building SolarUI controller and validating tracked code (arch=${TARGET_ARCH}) ==="
test -f "$PATCHED_INITRD"
if (( $(stat -c %s "$PATCHED_INITRD") % 4 != 0 )); then
    echo "Refusing to build: patched_initrd size is not 4-byte aligned for trailing cpio archives" >&2
    exit 1
fi
if [ "${SKIP_CARGO_BUILD:-0}" != "1" ]; then
    if [ "$TARGET_ARCH" != "$HOST_ARCH" ]; then
        echo "Refusing cross-arch host cargo build (${HOST_ARCH} -> ${TARGET_ARCH}); build native binaries on aarch64 and pass SKIP_CARGO_BUILD=1 with --overlay." >&2
        exit 1
    fi
    if pkg-config --exists gtk4 2>/dev/null; then
        RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=${HOME}=/build" cargo build --manifest-path "$SOLARUI_SRC/Cargo.toml" --locked --offline --release -p solar-shell -p solar-session -p solar-core -p blaze-firebond -p blaze-portadora -p blaze-bsm -p blaze-freeze-guard -p blaze-kernel-pin -p blaze-boot-state -p blaze-recovery -p blaze-akrep-daemon -p blaze-akrep-privd -p blaze-akrep-ui
    else
        echo "Host gtk4-devel not found; building SolarUI workspace inside localhost/blaze-f45-rust..."
        podman run --rm -v "${SOLARUI_SRC}:/work/solarui:Z" -v "${HOME}/.cargo/registry:/root/.cargo/registry:Z" -w /work/solarui localhost/blaze-f45-rust cargo build --manifest-path /work/solarui/Cargo.toml --locked --offline --release -p solar-shell -p solar-session -p solar-core -p blaze-firebond -p blaze-portadora -p blaze-bsm -p blaze-freeze-guard -p blaze-kernel-pin -p blaze-boot-state -p blaze-recovery -p blaze-akrep-daemon -p blaze-akrep-privd -p blaze-akrep-ui
    fi
    strip --strip-unneeded "$SOLARUI_SRC/target/release/"{solar-shell,blaze-anaconda-webui,blaze-portadora-webui,solar-session,solar-core,blaze-firebond,portadora,bsm,bsmd,bsmlaunch,blaze-freeze-guard,blaze-kernel-pin,blaze-bootctl,blaze-recovery,blaze-sentinel,akrepd,akrep-privd,akrep-ui}
    install -m 0755 "$SOLARUI_SRC/target/release/solar-shell" "$OVERLAY/usr/bin/solar-shell"
    install -m 0755 "$SOLARUI_SRC/target/release/solar-shell" "$OVERLAY/usr/bin/solar-settings"
    install -m 0755 "$SOLARUI_SRC/target/release/blaze-anaconda-webui" "$OVERLAY/usr/libexec/blaze-anaconda-webui"
    install -m 0755 "$SOLARUI_SRC/target/release/blaze-portadora-webui" "$OVERLAY/usr/libexec/blaze-portadora-webui"
    ln -sfn solar-shell "$OVERLAY/usr/bin/blaze-ai-motion"
    ln -sfn solar-shell "$OVERLAY/usr/bin/blaze-firebond-gui"
    ln -sfn solar-shell "$OVERLAY/usr/bin/blaze-bsm"
    ln -sfn solar-shell "$OVERLAY/usr/bin/blaze-bsm-fullscreen"
    ln -sfn solar-shell "$OVERLAY/usr/bin/bsm-compositor"
    ln -sfn solar-shell "$OVERLAY/usr/bin/solar-omnibar"
    install -m 0755 "$SOLARUI_SRC/target/release/solar-session" "$OVERLAY/usr/bin/solar-session"
    install -m 0755 "$SOLARUI_SRC/target/release/solar-core" "$OVERLAY/usr/bin/solar-core"
    install -m 0755 "$SOLARUI_SRC/target/release/blaze-firebond" "$OVERLAY/usr/bin/blaze-firebond"
    install -m 0755 "$SOLARUI_SRC/target/release/portadora" "$OVERLAY/usr/bin/portadora"
    install -m 0755 "$SOLARUI_SRC/target/release/bsm" "$OVERLAY/usr/bin/bsm"
    install -m 0755 "$SOLARUI_SRC/target/release/bsmd" "$OVERLAY/usr/bin/bsmd"
    install -m 0755 "$SOLARUI_SRC/target/release/bsmlaunch" "$OVERLAY/usr/bin/bsmlaunch"
    install -m 0755 "$SOLARUI_SRC/target/release/blaze-freeze-guard" "$OVERLAY/usr/bin/blaze-freeze-guard"
    install -m 0755 "$SOLARUI_SRC/target/release/blaze-kernel-pin" "$OVERLAY/usr/bin/blaze-kernel-pin"
    install -m 0755 "$SOLARUI_SRC/target/release/blaze-bootctl" "$OVERLAY/usr/bin/blaze-bootctl"
    install -m 0755 "$SOLARUI_SRC/target/release/blaze-recovery" "$OVERLAY/usr/bin/blaze-recovery"
    install -m 0755 "$SOLARUI_SRC/target/release/blaze-sentinel" "$OVERLAY/usr/bin/blaze-sentinel"
    install -m 0755 "$SOLARUI_SRC/target/release/akrepd" "$OVERLAY/usr/bin/akrepd"
    install -m 0755 "$SOLARUI_SRC/target/release/akrep-privd" "$OVERLAY/usr/bin/akrep-privd"
    install -m 0755 "$SOLARUI_SRC/target/release/akrep-ui" "$OVERLAY/usr/bin/akrep-ui"
fi
if [ "$TARGET_ARCH" = "$HOST_ARCH" ] && [ -x "$OVERLAY/usr/bin/solar-shell" ]; then
    SOLAR_SHELL_PROBE="$($OVERLAY/usr/bin/solar-shell switch __blazeos_build_probe__ 2>&1 || true)"
    if ! grep -q 'end4-pc' <<<"$SOLAR_SHELL_PROBE"; then
        echo "Refusing to build: solar-shell does not contain the End4 switch implementation" >&2
        exit 1
    fi
    if ! grep -q 'we10x' <<<"$SOLAR_SHELL_PROBE"; then
        echo "Refusing to build: solar-shell does not contain the We10X switch implementation" >&2
        exit 1
    fi
fi
test -f "$SOLARUI_SRC/vendor/we10x-shell/shell.qml"
mkdir -p "$OVERLAY/usr/share/quickshell"
rm -rf "$OVERLAY/usr/share/quickshell/we10x"
cp -a "$SOLARUI_SRC/vendor/we10x-shell" "$OVERLAY/usr/share/quickshell/we10x"
find "$OVERLAY/usr/share/quickshell/we10x" -type d -exec chmod 755 {} +
find "$OVERLAY/usr/share/quickshell/we10x" -type f -exec chmod 644 {} +
grep -qx 'VERSION="5.14.4"' "$OVERLAY/etc/os-release"
grep -qx 'VERSION_ID=5.14.4' "$OVERLAY/etc/os-release"
grep -qx 'BLAZE_BASE_ID=fedora' "$OVERLAY/etc/os-release"
grep -qx 'BLAZE_BASE_VERSION_ID=45' "$OVERLAY/etc/os-release"
grep -qx 'PRETTY_NAME="Blaze SolarEvolution 5.14.4"' "$OVERLAY/etc/os-release"
! grep -q '^PLATFORM_ID=' "$OVERLAY/etc/os-release"
grep -qx 'Blaze SolarEvolution release 5.14.4 (SolarEvolution)' "$OVERLAY/usr/share/blazeos/identity/fedora-release"
grep -qx 'Product=Blaze SolarEvolution' "$OVERLAY/.buildstamp"
grep -qx 'GRUB_DISTRIBUTOR="Blaze SolarEvolution"' "$OVERLAY/etc/default/grub"
grep -qx '45' "$OVERLAY/etc/dnf/vars/releasever"
grep -q 'excludepkgs=fedora-release\*' "$OVERLAY/etc/dnf/libdnf5.conf.d/10-blaze-identity.conf"
PYTHONDONTWRITEBYTECODE=1 python3 -c 'import ast, pathlib, sys; ast.parse(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"), filename=sys.argv[1])' "$OVERLAY/usr/libexec/blaze-subtitle-worker"
PYTHONDONTWRITEBYTECODE=1 python3 -c 'import ast, pathlib, sys; ast.parse(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"), filename=sys.argv[1])' "$OVERLAY/usr/libexec/blaze-cyber-qemu-bridge"
if [ "$TARGET_ARCH" = "x86_64" ]; then
    python3 "$ROOT_DIR/packaging/check_ownership.py"
fi
if [ "${SKIP_RPM_BUILD:-0}" != "1" ]; then
    "$ROOT_DIR/packaging/build-rpms.sh" --arch "$TARGET_ARCH" --overlay "$OVERLAY" --out "$BLAZE_RPM_OUT"
fi
BLAZE_RELEASE_RPM="$(ls -1 "$BLAZE_REPO_DIR"/blaze-release-*.blaze.noarch.rpm 2>/dev/null | sort -V | tail -n1)"
test -f "$BLAZE_RELEASE_RPM"
bash -n \
    "$OVERLAY/usr/bin/blazeos-sync-identity" \
    "$OVERLAY/etc/kernel/install.d/05-blaze-identity.install" \
    "$OVERLAY/etc/kernel/install.d/95-blaze-bere-vault.install" \
    "$OVERLAY/etc/kernel/install.d/99-zz-blaze-identity.install" \
    "$OVERLAY/usr/libexec/livesys/sessions.d/livesys-solarui" \
    "$OVERLAY/usr/libexec/blazeos-oobe-hygiene" \
    "$OVERLAY/usr/bin/blazeos-apply-install-choices" \
    "$OVERLAY/usr/bin/blazeos-desktop-provision" \
    "$OVERLAY/usr/bin/blazeos-remove-solarui" \
    "$OVERLAY/usr/bin/blazeos-postinstall" \
    "$OVERLAY/usr/libexec/blazeos-wayland-session-ready" \
    "$OVERLAY/usr/libexec/blazeos-update" \
    "$OVERLAY/usr/libexec/blazeos-offline-update" \
    "$OVERLAY/usr/libexec/blaze-style-center-first-run" \
    "$OVERLAY/usr/bin/blaze-bootloader" \
    "$OVERLAY/usr/bin/blazeos-limine-install" \
    "$OVERLAY/usr/bin/blaze-system-monitor" \
    "$OVERLAY/usr/bin/blaze-optimize" \
    "$OVERLAY/usr/bin/blaze-recovery-gui-launcher" \
    "$OVERLAY/usr/libexec/blazeos-provision-bere-vault" \
    "$OVERLAY/usr/libexec/blaze-oobe-session" \
    "$OVERLAY/usr/bin/liveinst" \
    "$OVERLAY/usr/libexec/anaconda/webui-desktop" \
    "$OVERLAY/usr/lib/dracut/modules.d/99blaze-bere/module-setup.sh" \
    "$OVERLAY/usr/lib/dracut/modules.d/99blaze-bere/blaze-bere-overlay-mount.sh"
sh -n "$OVERLAY/etc/sddm/wayland-session" "$OVERLAY/usr/bin/blaze-death-screen" "$OVERLAY/etc/grub.d/09_berp" "$OVERLAY/etc/grub.d/99_berp"
check_js_syntax() {
    local js_file="$1"
    if command -v node >/dev/null 2>&1; then
        node --check "$js_file"
    elif command -v gjs >/dev/null 2>&1; then
        gjs -c "const Gio = imports.gi.Gio; const [, b] = Gio.File.new_for_path(ARGV[0]).load_contents(null); new Function(new TextDecoder().decode(b));" "$js_file"
    else
        echo "Refusing to build: neither node nor gjs available to check $js_file" >&2
        exit 1
    fi
}
check_js_syntax "$OVERLAY/usr/share/cockpit/anaconda-webui/index.js"
check_js_syntax "$OVERLAY/usr/share/berp-recovery/app.js"
grep -q 'spawn-at-startup "/usr/libexec/blazeos-wayland-session-ready"' "$OVERLAY/etc/solarui/niri.kdl"
grep -q 'spawn-at-startup "/usr/libexec/blazeos-wayland-session-ready"' "$OVERLAY/etc/skel/.config/solarui/niri.kdl"
grep -q 'spawn-at-startup "/usr/libexec/blazeos-wayland-session-ready"' "$OVERLAY/etc/skel/.config/niri/config.kdl"
grep -q 'spawn-at-startup "/usr/libexec/blazeos-wayland-session-ready"' "$OVERLAY/usr/share/solarui/niri.kdl"
bash -n "$OVERLAY/usr/bin/blazeos-welcome"
check_py_syntax() {
    PYTHONDONTWRITEBYTECODE=1 python3 -c 'import sys; p = sys.argv[1]; compile(open(p, encoding="utf-8").read(), p, "exec")' "$1"
}
check_py_syntax "$OVERLAY/usr/libexec/blazeos-sddm-customize"
sh -n "$OVERLAY/usr/libexec/blazeos-sddm-compositor"
check_py_syntax "$OVERLAY/usr/bin/blaze-setup"
check_py_syntax "$OVERLAY/usr/libexec/blazeos-update-notifier"
check_py_syntax "$OVERLAY/usr/libexec/blazeos-offline-easter-ctl"
check_py_syntax "$OVERLAY/usr/libexec/blazeos-wallpaper-portal"
check_py_syntax "$OVERLAY/usr/bin/berp-recovery-gui"
check_py_syntax "$OVERLAY/usr/bin/blaze-style-center"
check_py_syntax "$OVERLAY/usr/bin/blaze-gamezone-browser"
check_py_syntax "$OVERLAY/usr/lib64/python3.15/site-packages/pyanaconda/modules/boss/installation.py"
check_py_syntax "$OVERLAY/usr/lib64/python3.15/site-packages/pyanaconda/modules/storage/partitioning/automatic/utils.py"
check_py_syntax "$OVERLAY/usr/lib64/python3.15/site-packages/pyanaconda/modules/payloads/payload/live_image/installation.py"
check_py_syntax "$OVERLAY/usr/lib64/python3.15/site-packages/pyanaconda/modules/payloads/source/live_os/initialization.py"
if grep -Eq '/root/var/lib/mock|image-root' "$OVERLAY/boot/efi/EFI/fedora/grub.cfg"; then
    echo "Refusing to build: EFI grub.cfg contains a build-host path" >&2
    exit 1
fi
grep -q 'search --no-floppy --file --set=dev /grub2/grub.cfg' \
    "$OVERLAY/boot/efi/EFI/fedora/grub.cfg"
test -L "$OVERLAY/etc/systemd/system/graphical.target.wants/blazeos-oobe-hygiene.service"
test -L "$OVERLAY/etc/systemd/system/graphical.target.wants/blazeos-apply-install-choices.service"
test -L "$OVERLAY/etc/systemd/system/graphical.target.wants/blazeos-desktop-provision.service"
test -L "$OVERLAY/etc/systemd/system/dbus-org.freedesktop.PolicyKit1.service"
cmp -s "$OVERLAY/usr/share/wayland-sessions/blaze-oobe.desktop" \
    "$OVERLAY/usr/share/blaze-setup/blaze-oobe.desktop"
cmp -s "$OVERLAY/usr/share/sddm/scripts/wayland-session" \
    "$OVERLAY/etc/sddm/wayland-session"
if grep -Fq 'exec "$@"' "$OVERLAY/etc/sddm/wayland-session"; then
    echo "Refusing to build: etc/sddm/wayland-session contains exec \"\$@\" which breaks OOBE SDDM startup" >&2
    exit 1
fi
test -x "$OVERLAY/usr/libexec/blaze-oobe-session"
grep -qx "Exec=/usr/libexec/blaze-oobe-session" "$OVERLAY/usr/share/wayland-sessions/blaze-oobe.desktop"
if [ "$TARGET_ARCH" = "$HOST_ARCH" ] && [ -x "$OVERLAY/usr/bin/niri" ]; then
    "$OVERLAY/usr/bin/niri" validate -c "$OVERLAY/usr/share/blaze-setup/niri-setup.kdl"
    "$OVERLAY/usr/bin/niri" validate -c "$OVERLAY/etc/sddm/niri.kdl"
fi
if grep -Eq 'id="input-password(-confirm)?"[^>]*value=' \
    "$OVERLAY/usr/share/blaze-setup/index.html"; then
    echo "Refusing to build: OOBE password fields must never contain a preset value" >&2
    exit 1
fi
if grep -Eq 'cat > /etc/sddm\.conf\.d/(10-blaze-session|autologin)\.conf|DisplayServer=wayland|CompositorCommand=weston' \
    "$OVERLAY/usr/bin/blazeos-postinstall"; then
    echo "Refusing to build: postinstall overrides the known-good SDDM greeter path" >&2
    exit 1
fi
grep -q 'default_scheme = BTRFS' "$OVERLAY/etc/anaconda/conf.d/99-blazeos.conf"
if grep -Eq '^\s*enabled\s*=\s*1' "$ROOTFS_SRC"/usr/share/dnf5/repos.d/*testing*.repo "$ROOTFS_SRC"/etc/yum.repos.d/*testing*.repo 2>/dev/null; then
    echo "Refusing to build: updates-testing repository is enabled in base rootfs" >&2
    exit 1
fi
if [ "$TARGET_ARCH" = "x86_64" ]; then
    if ! rpm --root "$ROOTFS_SRC" -q qt6-qtmultimedia >/dev/null 2>&1; then
        echo "Refusing to build: qt6-qtmultimedia is missing from base rootfs ($ROOTFS_SRC)" >&2
        exit 1
    fi
fi

echo "=== [1/5] Building Squashfs with full SELinux labels in tmpfs ==="
UNSHARE_FLAGS="-rm --map-auto -p -f"
if [ "$(id -u)" -eq 0 ]; then
    UNSHARE_FLAGS="-m -p -f"
fi
INNER_SCRIPT="$(mktemp "$WORK/.unshare_build.XXXXXX.sh")"
CA_TMP=""
cleanup_build_tmps() {
    rm -f "$INNER_SCRIPT"
    if [ -n "$CA_TMP" ] && [ -d "$CA_TMP" ]; then
        rm -rf "$CA_TMP"
    fi
}
trap cleanup_build_tmps EXIT
cat <<'INNER_EOF' > "$INNER_SCRIPT"
set -euo pipefail
ROOT_DIR="$BLAZE_ROOT_DIR"
ROOTFS_SRC="$BLAZE_ROOTFS_SRC"
OVERLAY="$BLAZE_OVERLAY"
WORK="$BLAZE_WORK"
NEW_SQUASHFS="$BLAZE_NEW_SQUASHFS"
HOST_ARCH="$BLAZE_HOST_ARCH"
TARGET_ARCH="$BLAZE_TARGET_ARCH"
EXPECTED_ELF_MACHINE="$BLAZE_EXPECTED_ELF_MACHINE"
BLAZE_RPM_OUT="$BLAZE_RPM_OUT"
BLAZE_REPO_DIR="$BLAZE_REPO_DIR"
KITTY_URL="$BLAZE_KITTY_URL"
KITTY_SHA256="${BLAZE_KITTY_SHA256:-}"
SPICE_USB_HELPER_DIR="$BLAZE_SPICE_USB_HELPER_DIR"

MNT="/tmp/f45_build_mnt"
mkdir -p "$MNT"
echo "  -> Mounting tmpfs (28G)..."
mount -t tmpfs -o size=28G tmpfs "$MNT"
ROOTFS="$MNT/rootfs"
ROOTFS_WORK="$ROOTFS"

echo "  -> Copying rootfs into tmpfs..."
cp -a --no-preserve=ownership "$ROOTFS_SRC" "$ROOTFS"
rm -rf "$ROOTFS/home/"*

echo "  -> Ensuring root:root ownership..."
chown -R 0:0 "$ROOTFS"

if [ "$TARGET_ARCH" != "x86_64" ]; then
echo "  -> Installing native Fedora 45 ${TARGET_ARCH} runtime, SDDM, Quickshell & ARM64 laptop/SoC driver stack (pre-overlay)..."
ARM64_OFFLINE_DIR="$ROOT_DIR/packages/aarch64"
if [ -f "$ARM64_OFFLINE_DIR/SHA256SUMS" ]; then
    (cd "$ARM64_OFFLINE_DIR" && sha256sum --check --status SHA256SUMS)
    ARM64_RPMS=()
    while read -r _sha _rpm; do
        [ -n "$_rpm" ] || continue
        case "$_rpm" in */* ) echo "FATAL: unsafe path in aarch64 SHA256SUMS: $_rpm" >&2; exit 1 ;; esac
        [ -f "$ARM64_OFFLINE_DIR/$_rpm" ] || { echo "FATAL: missing aarch64 RPM: $_rpm" >&2; exit 1; }
        rpm_arch="$(rpm -qp --qf '%{ARCH}' "$ARM64_OFFLINE_DIR/$_rpm")"
        case "$rpm_arch" in
            aarch64|noarch) ;;
            *) echo "FATAL: non-aarch64 RPM in $ARM64_OFFLINE_DIR: $_rpm (arch=$rpm_arch)" >&2; exit 1 ;;
        esac
        ARM64_RPMS+=("$ARM64_OFFLINE_DIR/$_rpm")
    done < "$ARM64_OFFLINE_DIR/SHA256SUMS"
    [ "${#ARM64_RPMS[@]}" -gt 0 ] || { echo "FATAL: no RPMs in $ARM64_OFFLINE_DIR/SHA256SUMS" >&2; exit 1; }
    rpm --root "$ROOTFS" -Uvh --replacepkgs --replacefiles --noscripts "${ARM64_RPMS[@]}"
else
    mkdir -p "$ROOTFS/dev" "$ROOTFS/proc"
    touch "$ROOTFS/dev/null" "$ROOTFS/dev/urandom" "$ROOTFS/dev/zero"
    mount --bind /dev/null "$ROOTFS/dev/null"
    mount --bind /dev/urandom "$ROOTFS/dev/urandom"
    mount --bind /dev/zero "$ROOTFS/dev/zero"
    mount -t proc proc "$ROOTFS/proc"
    dnf5 --installroot="$ROOTFS" --releasever=45 --forcearch=aarch64 -y \
        --setopt=ip_resolve=4 --setopt=timeout=30 \
        --setopt=install_weak_deps=False \
        --setopt=updates-testing.enabled=0 \
        --disablerepo=fedora-cisco-openh264 \
        install \
        quickshell qt6-qt5compat qt6-qtmultimedia qt6-qtquick3d qt6-qtquicktimeline qt6-qtshadertools \
        libqalculate tomlplusplus aubio-lib jemalloc libseat \
        sdbus-cpp libsodium libjxl libical libwebp libsndfile md4c \
        kitty sddm sddm-wayland-generic weston gnome-keyring gnome-keyring-pam \
        plymouth-plugin-script fastfetch cliphist wl-clipboard seatd \
        brightnessctl cava grim matugen playerctl slurp swappy \
        squashfs-tools htop mate-polkit adw-gtk3-theme \
        linux-firmware mesa-dri-drivers mesa-vulkan-drivers grub2-efi-aa64 shim-aa64
    dnf5 --installroot="$ROOTFS" --releasever=45 --forcearch=aarch64 -y \
        --setopt=ip_resolve=4 --setopt=timeout=30 \
        --setopt=install_weak_deps=False \
        --setopt=updates-testing.enabled=0 \
        --disablerepo=fedora-cisco-openh264 \
        upgrade "qt6-*"
    # Best-effort ARM64 laptop/Snapdragon firmware & DeviceTree packages when published in F45 repos
    for opt_pkg in dtbloader qcom-firmware qcom-wwan-firmware qcom-accel-firmware; do
        dnf5 --installroot="$ROOTFS" --releasever=45 --forcearch=aarch64 -y \
            --setopt=ip_resolve=4 --setopt=timeout=30 \
            --setopt=install_weak_deps=False --setopt=updates-testing.enabled=0 \
            --disablerepo=fedora-cisco-openh264 \
            install "$opt_pkg" 2>/dev/null || true
    done
    umount "$ROOTFS/proc" "$ROOTFS/dev/zero" "$ROOTFS/dev/urandom" "$ROOTFS/dev/null"
    rm -rf "$ROOTFS/var/cache/libdnf5/"*
fi
rpm --root "$ROOTFS" -q qt6-qtmultimedia >/dev/null 2>&1 || { echo "FATAL: qt6-qtmultimedia is missing from aarch64 ROOTFS" >&2; exit 1; }
rpm --root "$ROOTFS" -q kitty >/dev/null 2>&1 || test -x "$ROOTFS/usr/bin/kitty" || { echo "FATAL: native aarch64 kitty is missing from ROOTFS" >&2; exit 1; }
fi

echo "  -> Applying tracked BlazeOS overlay (configs & third-party vendor assets)..."
rm -f "$ROOTFS/usr/bin/solar-settings"
cp -a --no-preserve=ownership "$OVERLAY/." "$ROOTFS/"
rm -f "$ROOTFS/.blaze-arm64-stage-manifest.json" \
      "$ROOTFS/etc/pam.d/sddm-autologin.rpmnew" "$ROOTFS/etc/pam.d/sddm-autologin.rpmsave" \
      "$ROOTFS/etc/sddm.conf.rpmnew" "$ROOTFS/etc/sddm.conf.rpmsave"
rm -rf "$ROOTFS/usr/bin/__pycache__" "$ROOTFS/etc/skel/.config/quickshell/caelestia/.github" "$ROOTFS/etc/skel/.config/quickshell/caelestia/.gitignore"
if [ -f "$ROOTFS/transparent_boot_logo.png" ]; then
    install -D -m 0644 "$ROOTFS/transparent_boot_logo.png" \
        "$ROOTFS/usr/share/plymouth/themes/blazeos/logo.png"
    install -D -m 0644 "$ROOTFS/transparent_boot_logo.png" \
        "$ROOTFS/usr/share/plymouth/themes/blazeos/logo-glow.png"
    rm -f "$ROOTFS/transparent_boot_logo.png"
fi

if [ "$TARGET_ARCH" = "x86_64" ]; then
echo "  -> Upgrading ROOTFS Qt6 & Quickshell runtime to unified Fedora 45 Qt 6.12.1 ABI..."
QT612_DIR="$ROOT_DIR/packages/qt612"
(cd "$QT612_DIR" && sha256sum --check --status SHA256SUMS)
QT612_RPMS=()
while read -r _sha _rpm; do
    [ -n "$_rpm" ] || continue
    case "$_rpm" in */* ) echo "FATAL: unsafe path in SHA256SUMS: $_rpm" >&2; exit 1 ;; esac
    [ -f "$QT612_DIR/$_rpm" ] || { echo "FATAL: missing QT612 RPM: $_rpm" >&2; exit 1; }
    QT612_RPMS+=("$QT612_DIR/$_rpm")
done < "$QT612_DIR/SHA256SUMS"
[ "${#QT612_RPMS[@]}" -gt 0 ] || { echo "FATAL: no RPMs in $QT612_DIR/SHA256SUMS" >&2; exit 1; }
rm -f "$ROOTFS/usr/lib64/libqalculate.so.23" "$ROOTFS/usr/lib64/libqalculate.so.23.3.13" \
      "$ROOTFS/usr/lib64/quickshell/libaubio.so.5" "$ROOTFS/usr/lib64/quickshell/libaubio.so.5.4.8"
rpm --root "$ROOTFS" -Uvh --replacepkgs --replacefiles --noscripts "${QT612_RPMS[@]}"
else
mkdir -p "$ROOTFS/etc/modules-load.d"
printf "# BlazeOS ARM64 SCMI CPU frequency scaling (Snapdragon X1E/X1P & SoCs)\nscmi-cpufreq\n" > "$ROOTFS/etc/modules-load.d/blazeos-arm64-cpufreq.conf"
chmod 0644 "$ROOTFS/etc/modules-load.d/blazeos-arm64-cpufreq.conf"
fi

echo "  -> Verifying GPG signatures & installing signed first-party Blaze RPMs via DNF5..."
mapfile -t BLAZE_PKG_NAMES < <(python3 - "$ROOT_DIR/packaging/packages.json" "$ROOT_DIR/packaging/specs" "$TARGET_ARCH" <<'PYPKGS'
import json, os, re, sys
pkgs = json.load(open(sys.argv[1], encoding="utf-8"))
specs_dir, arch = sys.argv[2], sys.argv[3]
for p in pkgs:
    name = p["name"]
    sp = os.path.join(specs_dir, f"{name}.spec")
    txt = open(sp, encoding="utf-8").read()
    m = re.search(r"^ExclusiveArch:\s*(.+)$", txt, re.MULTILINE)
    if m and arch not in m.group(1).strip().split():
        continue
    print(name)
PYPKGS
)
if [ "${#BLAZE_PKG_NAMES[@]}" -eq 0 ]; then
    echo "FATAL: no Blaze RPM packages resolved for arch=${TARGET_ARCH}" >&2
    exit 1
fi
mkdir -p "$ROOTFS/tmp/blaze-build-repo" "$ROOTFS/proc"
cp -a "$BLAZE_REPO_DIR/." "$ROOTFS/tmp/blaze-build-repo/"
touch "$ROOTFS/dev/null" "$ROOTFS/dev/urandom" "$ROOTFS/dev/zero"
mount --bind /dev/null "$ROOTFS/dev/null"
mount --bind /dev/urandom "$ROOTFS/dev/urandom"
mount --bind /dev/zero "$ROOTFS/dev/zero"
mount -t proc proc "$ROOTFS/proc"
chroot "$ROOTFS" rpm --import /tmp/blaze-build-repo/RPM-GPG-KEY-blaze
for blaze_rpm in "$ROOTFS/tmp/blaze-build-repo"/*.rpm; do
    LC_ALL=C chroot "$ROOTFS" rpm -K "/tmp/blaze-build-repo/$(basename "$blaze_rpm")" | grep -q "digests signatures OK"
    sig="$(chroot "$ROOTFS" rpm -qp --qf "%{OPENPGP:pgpsig}|%{SIGPGP:pgpsig}|%{RSAHEADER:pgpsig}|%{DSAHEADER:pgpsig}" "/tmp/blaze-build-repo/$(basename "$blaze_rpm")")"
    if [ "$sig" = "(none)|(none)|(none)|(none)" ]; then
        echo "FATAL: unsigned Blaze RPM: $blaze_rpm" >&2
        exit 1
    fi
done
chroot "$ROOTFS" dnf5 -y --disablerepo="*" \
    --repofrompath="blaze-local,/tmp/blaze-build-repo" \
    --setopt=blaze-local.gpgcheck=1 \
    --setopt=blaze-local.repo_gpgcheck=1 \
    --setopt=blaze-local.gpgkey="file:///tmp/blaze-build-repo/RPM-GPG-KEY-blaze" \
    --setopt=install_weak_deps=False \
    install "${BLAZE_PKG_NAMES[@]}"
chroot "$ROOTFS" dnf5 -y --disablerepo="*" \
    --repofrompath="blaze-local,/tmp/blaze-build-repo" \
    --setopt=blaze-local.gpgcheck=1 \
    --setopt=blaze-local.repo_gpgcheck=1 \
    --setopt=blaze-local.gpgkey="file:///tmp/blaze-build-repo/RPM-GPG-KEY-blaze" \
    --setopt=install_weak_deps=False \
    upgrade "${BLAZE_PKG_NAMES[@]}"
chroot "$ROOTFS" dnf5 -y --disablerepo="*" \
    --repofrompath="blaze-local,/tmp/blaze-build-repo" \
    --setopt=blaze-local.gpgcheck=1 \
    --setopt=blaze-local.repo_gpgcheck=1 \
    --setopt=blaze-local.gpgkey="file:///tmp/blaze-build-repo/RPM-GPG-KEY-blaze" \
    --setopt=install_weak_deps=False \
    reinstall "${BLAZE_PKG_NAMES[@]}" blaze-akrep-daemon blaze-akrep-ui
umount "$ROOTFS/proc" "$ROOTFS/dev/zero" "$ROOTFS/dev/urandom" "$ROOTFS/dev/null"
rm -rf "$ROOTFS/tmp/blaze-build-repo" "$ROOTFS/var/cache/libdnf5/"*
rm -f "$ROOTFS/etc/dnf/protected.d/fedora-workstation.conf"
head -c 4 "$ROOTFS/usr/bin/solar-shell" | grep -q "ELF"
rm -f "$ROOTFS_WORK/etc/grub.d/11_berp" "$ROOTFS/etc/grub.d/08_fallback_counting"
rm -f "$ROOTFS/boot/loader/entries/"*rescue*.conf
for bls_f in "$ROOTFS/boot/loader/entries/"*.conf; do
    [ -f "$bls_f" ] || continue
    if grep -qE "/var/lib/mock/|f45-kiwi-build" "$bls_f"; then
        rm -f "$bls_f"
    fi
done

echo "  -> Recording end4-pC, ii-p3drovfx & ii-icon-pack docs & licenses (preserving solarui-shells RPM files & modes)..."
mkdir -p "$ROOTFS/usr/share/doc/solarui" "$ROOTFS/usr/share/licenses/solarui/end4-pC" "$ROOTFS/usr/share/licenses/solarui/ii-p3drovfx" "$ROOTFS/usr/share/licenses/solarui/ii-icon-pack"
cp -f "$ROOTFS/usr/share/quickshell/end4-pC/UPSTREAM.md" "$ROOTFS/usr/share/doc/solarui/end4-pC-UPSTREAM"
cp -f "$ROOTFS/usr/share/quickshell/end4-pC/BLAZEOS-CHANGES.md" "$ROOTFS/usr/share/doc/solarui/end4-pC-BLAZEOS-CHANGES"
cp -f "$ROOTFS/usr/share/quickshell/end4-pC/LICENSE" "$ROOTFS/usr/share/licenses/solarui/end4-pC/LICENSE"
cp -f "$ROOTFS/usr/share/quickshell/ii-p3drovfx/UPSTREAM.md" "$ROOTFS/usr/share/doc/solarui/ii-p3drovfx-UPSTREAM"
cp -f "$ROOTFS/usr/share/quickshell/ii-p3drovfx/BLAZEOS-CHANGES.md" "$ROOTFS/usr/share/doc/solarui/ii-p3drovfx-BLAZEOS-CHANGES"
cp -f "$ROOTFS/usr/share/quickshell/ii-p3drovfx/LICENSE" "$ROOTFS/usr/share/licenses/solarui/ii-p3drovfx/LICENSE"
cp -f "$ROOTFS/usr/share/ii-icon-pack/LICENSE" "$ROOTFS/usr/share/licenses/solarui/ii-icon-pack/LICENSE"

echo "  -> Recording We10X (Tanıdık Klasik Düzen) docs, licenses & icon cache (preserving solarui RPM files)..."
mkdir -p "$ROOTFS/usr/share/doc/solarui" "$ROOTFS/usr/share/licenses/solarui/we10x"
cp "$ROOTFS/usr/share/quickshell/we10x/UPSTREAM.md" "$ROOTFS/usr/share/doc/solarui/we10x-UPSTREAM"
cp "$ROOTFS/usr/share/quickshell/we10x/BLAZEOS-CHANGES.md" "$ROOTFS/usr/share/doc/solarui/we10x-BLAZEOS-CHANGES"
cp "$ROOTFS/usr/share/quickshell/we10x/LICENSE" "$ROOTFS/usr/share/licenses/solarui/we10x/LICENSE"
gtk-update-icon-cache -f -t "$ROOTFS/usr/share/icons/We10X" 2>/dev/null || true

echo "  -> Validating / installing Fedora 45-matched Quickshell & Qt6 ABI runtime..."
# Quickshell, Caelestia plugins, and Qt QML plugins use private Qt ABI.
# Prefer Qt 6.12 when present in ROOTFS (matching Fedora 45 updates and
# libcaelestia-*.so), falling back to pinned packages/ RPMs only if ROOTFS
# is still on Qt 6.11 or missing quickshell.
ROOTFS_QT_MINOR="$(rpm --root "$ROOTFS" -q --qf "%{VERSION}" qt6-qtbase 2>/dev/null | cut -d. -f1,2 || true)"
if [ "$TARGET_ARCH" != "x86_64" ]; then
    echo "  -> Detected native Fedora 45 ${TARGET_ARCH} Qt ${ROOTFS_QT_MINOR:-unknown} + quickshell; removing any stale bundled Qt libs..."
    rm -f "$ROOTFS/usr/lib64/quickshell"/libQt6*.so* "$ROOTFS/usr/bin/quickshell.bin"
    rpm --root "$ROOTFS" -q quickshell >/dev/null 2>&1 || { echo "FATAL: native Fedora 45 ${TARGET_ARCH} quickshell RPM is missing from ROOTFS" >&2; exit 1; }
elif [ "$ROOTFS_QT_MINOR" = "6.12" ] && rpm --root "$ROOTFS" -q quickshell >/dev/null 2>&1; then
    echo "  -> Detected Fedora 45 Qt 6.12 + quickshell in ROOTFS; keeping Qt 6.12 ABI and removing stale Qt 6.11 bundled libs..."
    rm -f "$ROOTFS/usr/lib64/quickshell"/libQt6*.so* "$ROOTFS/usr/bin/quickshell.bin"
else
    QT_SHELL_RPMS=()
    for spec in \
      "qt6-qtbase-6.11.2-3.fc45.x86_64.rpm:b8910b17cc2598f8677f3f6d450b45292480047c8bd90c69e93806181c14c192" \
      "qt6-qtbase-common-6.11.2-3.fc45.noarch.rpm:66a7bca247c43705c2fa42a79263a57f0685c7464dc23f50cea90d939ad3620b" \
      "qt6-qtbase-gui-6.11.2-3.fc45.x86_64.rpm:2357e6e50dcc10dfd335d17eb21ebece873b422c429a40eae2f1f915ca5c629e" \
      "qt6-qtdeclarative-6.11.2-2.fc45.x86_64.rpm:c3af9a7cb60063bd2c229e3f201b4fafb768562c87fa0f71d4b721869654a75d" \
      "qt6-qtshadertools-6.11.2-1.fc45.x86_64.rpm:6a51c2af07c7fc2c785d30349c20f395e2e5a1577250cb0fc97b2956ff07315c" \
      "qt6-qtsvg-6.11.2-1.fc45.x86_64.rpm:c4e20cd6e9bd91735c6af2340874e5221f0c080c2840e2e799a19947903dda9e" \
      "qt6-qtwayland-6.11.2-1.fc45.x86_64.rpm:ea7f133edfaa61c94c01882571b986ed6211acfa5c466cbc474a77491bbc3a17" \
      "qt6-qtwayland-adwaita-decoration-6.11.2-1.fc45.x86_64.rpm:f4d2d15f5d1684490a23a7bd61853470aa063369682bcf678d8d7921e54f48c9" \
      "qt6-qt5compat-6.11.2-1.fc45.x86_64.rpm:36677b8a807c93e12b0fb1ee9036f925bede904938ad7d7e8d9bb241b945e068" \
      "qt6-qtquicktimeline-6.11.2-1.fc45.x86_64.rpm:9bef5165ac604725b482ca4985dfb623dac4e4a26af0ab83630ad7c9af806859" \
      "qt6-qtquick3d-6.11.2-1.fc45.x86_64.rpm:f332616ba1c1654db5992a60eb81f7b6237065884f6adee37edb42d0b098e13e" \
      "qt6-qtmultimedia-6.11.2-2.fc45.x86_64.rpm:efb5f325ef9f59be83ce779c8196895f3adee9cf1328724b6c86e7253dd45c5f" \
      "jemalloc-5.3.0-14.fc44.x86_64.rpm:3159390bdbcf46c3269fd499855e95421f92b3b6a155b68d5b641fb6cc7f7a88" \
      "quickshell-0.2.1_git20260209.dacfa9d-5.fc45.x86_64.rpm:3f926860e9495029953a47b193428b98ccb2b339428ee18c37a4450edb0e3536"; do
        file="${spec%%:*}"; hash="${spec#*:}"
        rpm_path="$ROOT_DIR/packages/${file}"
        echo "${hash}  ${rpm_path}" | sha256sum --check --status
        QT_SHELL_RPMS+=("$rpm_path")
    done
    rpm --root "$ROOTFS" -Uvh --replacepkgs --replacefiles --noscripts "${QT_SHELL_RPMS[@]}"
    ROOTFS_QT_MINOR="6.11"
fi
# Keep Fedora RPM native /usr/bin/quickshell intact so future dnf5 Qt6 upgrades
# update it atomically without leaving an untracked stale /usr/bin/quickshell-fedora binary.
rm -f "$ROOTFS/usr/bin/quickshell-fedora"
if [ "$TARGET_ARCH" = "x86_64" ]; then
    rm -f "$ROOTFS/usr/lib64/libQt6ShaderTools.so.6.12.0"
fi
chmod 755 "$ROOTFS/usr/bin/quickshell"
# Fail the build if the Fedora plugin or executable can see a mismatched ABI,
# or if /usr/bin/qs does not resolve cleanly to the Fedora ELF executable.
test -L "$ROOTFS/usr/bin/qs" || { echo "FATAL: /usr/bin/qs must be RPM symlink to /usr/bin/quickshell" >&2; exit 1; }
EXPECTED_QT_ABI="Qt_${ROOTFS_QT_MINOR}_PRIVATE_API"
readelf -V "$ROOTFS/usr/bin/quickshell" >"$ROOTFS/tmp/quickshell.versions"
readelf -V "$ROOTFS/usr/lib64/qt6/qml/Qt5Compat/GraphicalEffects/libqtgraphicaleffectsplugin.so" >"$ROOTFS/tmp/qt5compat.versions"
readelf -V "$ROOTFS/usr/lib64/qt6/qml/QtMultimedia/libquickmultimediaplugin.so" >"$ROOTFS/tmp/qtmultimedia.versions"
grep -q "$EXPECTED_QT_ABI" "$ROOTFS/tmp/quickshell.versions"
grep -q "$EXPECTED_QT_ABI" "$ROOTFS/tmp/qt5compat.versions"
grep -q "$EXPECTED_QT_ABI" "$ROOTFS/tmp/qtmultimedia.versions"
if [ -f "$ROOTFS/usr/lib64/quickshell/qml/Caelestia/lib/libcaelestia-core.so" ]; then
    readelf -V "$ROOTFS/usr/lib64/quickshell/qml/Caelestia/lib/libcaelestia-core.so" >"$ROOTFS/tmp/caelestia.versions"
    if ! grep -q "Qt_${ROOTFS_QT_MINOR}" "$ROOTFS/tmp/caelestia.versions"; then
        echo "WARNING: libcaelestia-core.so Qt ABI differs from ROOTFS (${ROOTFS_QT_MINOR}); refresh packages/ to Qt 6.12 RPMs before ISO release." >&2
    fi
    rm -f "$ROOTFS/tmp/caelestia.versions"
fi
rm -f "$ROOTFS/tmp/quickshell.versions" "$ROOTFS/tmp/qt5compat.versions" "$ROOTFS/tmp/qtmultimedia.versions"

if [ "$TARGET_ARCH" = "x86_64" ]; then
echo "  -> Installing pinned end4-pC runtime tools..."
END4_RPMS=()
for spec in \
  "brightnessctl-0.5.1-17.fc45.x86_64.rpm:aad4219055ce9a45149a2778057c093b178a905d2b99a03aa53fcf65973c91a3" \
  "cava-0.10.2-8.fc45.x86_64.rpm:363a696a0e8fb762f210b40075a7cb0d28016adda5e43eb8cd2b3a0260af4ffa" \
  "grim-1.5.0-4.fc45.x86_64.rpm:250c718d4c1ff738d320fec19c02e3c0fb70d3b9d7c52a59ac0760b5b4358863" \
  "matugen-3.1.0-2.fc45.x86_64.rpm:7b991bb4dbe25210034d80a83da54a1a7d7964f1b432817e9ed9a8d910ce27e8" \
  "playerctl-libs-2.4.1-13.fc45.x86_64.rpm:abf50f92aa200d41db0887bf3609aa2689dd49cdfd613ff60062aca83da87641" \
  "playerctl-2.4.1-13.fc45.x86_64.rpm:082898252dfe9c770bccec8704a08ef888c074ef945070d85188f69f4e40ef8c" \
  "slurp-1.5.0-7.fc45.x86_64.rpm:091c9af9b9188ece37fdfc3c66e398fb7f0310db06d8bbc05a8f5c93ab915816" \
  "swappy-1.5.1-9.fc45.x86_64.rpm:8fb84850b5373608c2be70af519d08eb63ea29e6cd92120d362199a96c7dec64"; do
    file="${spec%%:*}"; hash="${spec#*:}"
    rpm_path="$ROOT_DIR/packages/${file}"
    echo "${hash}  ${rpm_path}" | sha256sum --check --status
    END4_RPMS+=("$rpm_path")
done
rpm --root "$ROOTFS" -Uvh --replacepkgs --noscripts "${END4_RPMS[@]}"
fi
if [ -f "$ROOTFS/usr/share/applications/swappy.desktop" ]; then
    sed -i -E "s|^Exec=.*|Exec=swappy -f %F|" "$ROOTFS/usr/share/applications/swappy.desktop"
fi

# Cockpit prefers pre-compressed assets when the browser advertises gzip.
# Rebuild the compressed bundle, drop unused dev sourcemaps (~8.8 MB), and pre-compile patched pyanaconda bytecode.
echo "  -> Synchronizing Anaconda WebUI compressed bundle, pruning .map files & compiling Python bytecode..."
gzip -9 -n -c "$ROOTFS/usr/share/cockpit/anaconda-webui/index.js" > "$ROOTFS/usr/share/cockpit/anaconda-webui/index.js.gz"
rm -f "$ROOTFS/usr/share/cockpit/anaconda-webui/"*.map
rm -f "$ROOTFS/usr/lib64/python3.15/site-packages/pyanaconda/modules/boss/__pycache__/installation.cpython-"*
rm -f "$ROOTFS/usr/lib64/python3.15/site-packages/pyanaconda/modules/storage/partitioning/automatic/__pycache__/utils.cpython-"*
rm -f "$ROOTFS/usr/lib64/python3.15/site-packages/pyanaconda/modules/payloads/payload/live_image/__pycache__/installation.cpython-"*
rm -f "$ROOTFS/usr/lib64/python3.15/site-packages/pyanaconda/modules/payloads/source/live_os/__pycache__/initialization.cpython-"*
chroot "$ROOTFS" python3 -m py_compile \
    /usr/lib64/python3.15/site-packages/pyanaconda/modules/boss/installation.py \
    /usr/lib64/python3.15/site-packages/pyanaconda/modules/storage/partitioning/automatic/utils.py \
    /usr/lib64/python3.15/site-packages/pyanaconda/modules/payloads/payload/live_image/installation.py \
    /usr/lib64/python3.15/site-packages/pyanaconda/modules/payloads/source/live_os/initialization.py

if [ "$TARGET_ARCH" = "x86_64" ]; then
echo "  -> Installing squashfs-tools for BLAZE_REC immutable recovery vault provisioning..."
SQUASHFS_RPM="$ROOT_DIR/packages/squashfs-tools-4.7.4-2.fc45.x86_64.rpm"
SQUASHFS_SHA256="c3ba4b1a1d4fa32779a692a50770ba0d53c4063f983ecfe9c6dbb08ae94c2c39"
echo "${SQUASHFS_SHA256}  ${SQUASHFS_RPM}" | sha256sum --check --status
rpm --root "$ROOTFS" -Uvh --replacepkgs --noscripts "$SQUASHFS_RPM"

echo "  -> Replacing GNOME System Monitor with Fedora htop..."
HTOP_RPM="$ROOT_DIR/packages/htop-3.5.3-1.fc45.x86_64.rpm"
HTOP_SHA256="a5f21195a6094f6abe43b97fb90554dc8617ff98dc8ee1ff92e85e6782719573"
HWLOC_RPM="$ROOT_DIR/packages/hwloc-libs-2.14.0-2.fc45.x86_64.rpm"
HWLOC_SHA256="6e187ec895352dcd52d46a9cb0299b83389acae2d8051b93811b78720838d464"
echo "${HTOP_SHA256}  ${HTOP_RPM}" | sha256sum --check --status
echo "${HWLOC_SHA256}  ${HWLOC_RPM}" | sha256sum --check --status
if rpm --root "$ROOTFS" -q gnome-system-monitor >/dev/null 2>&1; then
    rpm --root "$ROOTFS" -e --nodeps --noscripts gnome-system-monitor
fi
rpm --root "$ROOTFS" -Uvh --replacepkgs --noscripts "$HWLOC_RPM" "$HTOP_RPM"
else
if rpm --root "$ROOTFS" -q gnome-system-monitor >/dev/null 2>&1; then
    rpm --root "$ROOTFS" -e --nodeps --noscripts gnome-system-monitor
fi
fi

echo "  -> Purging stock GNOME desktop & bloat packages (selectable via Anaconda)..."
mapfile -t GNOME_PURGE < <(
    rpm --root "$ROOTFS" -qa --qf "%{NAME}\n" | grep -E \
        "^(gdm|gnome-shell($|-extension-.*)|gnome-tour|gnome-initial-setup|gnome-control-center|gnome-classic-session|gnome-session-wayland-session|gnome-browser-connector|gnome-system-monitor|oo7-daemon|oo7-portal|pam_oo7)$" || true
)
if ((${#GNOME_PURGE[@]})); then
    rpm --root "$ROOTFS" -e --nodeps --noscripts "${GNOME_PURGE[@]}"
fi
rm -f "$ROOTFS/usr/lib/systemd/user/dbus-org.freedesktop.secrets.service" \
      "$ROOTFS/usr/lib/systemd/user/dbus-org.freedesktop.impl.portal.desktop.oo7.service"
systemctl --root="$ROOTFS" --global mask oo7-daemon.service oo7-portal.service 2>/dev/null || true

echo "  -> Suppressing Workstation background autostart agents inside SolarUI sessions..."
for xdg_auto in \
    "$ROOTFS/etc/xdg/autostart/org.gnome.Evolution-alarm-notify.desktop" \
    "$ROOTFS/etc/xdg/autostart/geoclue-demo-agent.desktop" \
    "$ROOTFS/etc/xdg/autostart/user-dirs-update-gtk.desktop"; do
    if [ -f "$xdg_auto" ] && ! grep -q "SolarUI;" "$xdg_auto"; then
        if grep -q "^NotShowIn=" "$xdg_auto"; then
            sed -i "/^NotShowIn=/ s/\$/SolarUI;/" "$xdg_auto"
        else
            sed -i "/^\[Desktop Entry\]/a NotShowIn=SolarUI;" "$xdg_auto"
        fi
    fi
done

echo "  -> Trimming Workstation host payload from the SolarUI core image..."
# The Fedora Workstation source image carries a complete office suite and a
# QEMU/libvirt *host* stack. They are not needed to boot or run SolarUI and are
# installed later only by the explicit Office/virtualization choices. Guest
# integration (`qemu-guest-agent`, `spice-vdagent`, open-vm-tools and the
# VirtualBox guest service) stays in the image so BlazeOS still works in VMs.
mapfile -t CORE_TRIM < <(
    rpm --root "$ROOTFS" -qa --qf "%{NAME}\n" | grep -E \
        "^(libreoffice($|-)|qemu-(audio|block|char|common$|device|img$|kvm|pr-helper|system|ui)|libvirt($|-)|edk2-ovmf$|spice-server$|uresourced$|stratisd-dracut$)" || true
)
if ((${#CORE_TRIM[@]})); then
    rpm --root "$ROOTFS" -e --nodeps --noscripts "${CORE_TRIM[@]}"
fi
chroot "$ROOTFS" find /etc/systemd/system -xtype l -delete
rm -f "$ROOTFS/etc/systemd/system/sockets.target.wants/virt"*.socket \
      "$ROOTFS/etc/systemd/system/multi-user.target.wants/virt"*.service
# These eager units add boot latency/RSS on ordinary desktops. Their packages
# remain installed and D-Bus/socket activation still starts the feature when a
# user actually needs printing, discovery, cellular networking or remote FS.
for unit in \
    network-online.target.wants/NetworkManager-wait-online.service \
    multi-user.target.wants/avahi-daemon.service \
    sockets.target.wants/avahi-daemon.socket \
    multi-user.target.wants/systemd-homed.service \
    systemd-homed.service.wants/systemd-homed-activate.service \
    dbus-org.freedesktop.home1.service \
    multi-user.target.wants/atd.service \
    multi-user.target.wants/crond.service \
    user@.service.wants/uresourced.service \
    multi-user.target.wants/auditd.service \
    multi-user.target.wants/audit-rules.service \
    multi-user.target.wants/sssd.service \
    sockets.target.wants/sssd-kcm.socket \
    multi-user.target.wants/stratisd.service \
    multi-user.target.wants/mcelog.service \
    multi-user.target.wants/rsyslog.service \
    multi-user.target.wants/ModemManager.service \
    timers.target.wants/dnf-makecache.timer \
    sysinit.target.wants/iscsi-onboot.service \
    sysinit.target.wants/iscsi-starter.service \
    sockets.target.wants/iscsid.socket \
    sockets.target.wants/iscsiuio.socket \
    sockets.target.wants/systemd-journalctl-metrics.socket \
    sockets.target.wants/systemd-journald-audit.socket \
    systemd-journald.service.wants/systemd-journald-audit.socket \
    sockets.target.wants/systemd-report.socket \
    sockets.target.wants/systemd-report-basic.socket \
    sockets.target.wants/systemd-report-cgroup.socket \
    sockets.target.wants/systemd-report-files.socket \
    sockets.target.wants/systemd-report-sign-plain.socket \
    sockets.target.wants/systemd-report-sign-tsm.socket \
    multi-user.target.wants/mdmonitor.service; do
    rm -f "$ROOTFS/etc/systemd/system/$unit"
done
rm -f "$ROOTFS/etc/systemd/system/uresourced.service" \
      "$ROOTFS/etc/systemd/user/uresourced.service"
ln -sf /dev/null "$ROOTFS/etc/systemd/system/systemd-homed.service"
systemctl --root="$ROOTFS" preset \
    sddm.service \
    blaze-sentinel.service \
    akrepd.service \
    blaze-boot-success.service \
    blazeos-postinstall.service \
    blazeos-apply-install-choices.service \
    blazeos-desktop-provision.service \
    blazeos-plymouth-failsafe.service \
    blazeos-nvidia-firstboot.service \
    blazeos-oobe-hygiene.service \
    blaze-optimization.service \
    blazeos-identity-guard.service \
    polkit.service
ln -sf /usr/lib/systemd/system/NetworkManager.service "$ROOTFS/etc/systemd/system/dbus-org.freedesktop.NetworkManager.service"
CORE_PACKAGE_COUNT=$(chroot "$ROOTFS" rpm -qa | wc -l)
echo "  -> SolarUI core package count after trim: $CORE_PACKAGE_COUNT"
test "$CORE_PACKAGE_COUNT" -lt 1950

if [ "$TARGET_ARCH" = "x86_64" ]; then
echo "  -> Installing the graphical polkit authentication agent..."
MATE_POLKIT_RPM="$ROOT_DIR/packages/mate-polkit-1.28.1-9.fc45.x86_64.rpm"
MATE_POLKIT_SHA256="6e16a21f6c0c755a106a009fd84e5388709a9f02f8ea5fb7d424f6a558ddde28"
APPINDICATOR_RPM="$ROOT_DIR/packages/libappindicator-gtk3-12.10.1-11.fc45.x86_64.rpm"
APPINDICATOR_SHA256="7527f45d311ddadfe23c70567716104d517d55fc61a1240fada633a43564a8a7"
DBUSMENU_RPM="$ROOT_DIR/packages/libdbusmenu-16.04.0-32.fc45.x86_64.rpm"
DBUSMENU_SHA256="53a5856835e3da24812420b2849632a291a6b102362e5aa91f750af75d96a382"
DBUSMENU_GTK_RPM="$ROOT_DIR/packages/libdbusmenu-gtk3-16.04.0-32.fc45.x86_64.rpm"
DBUSMENU_GTK_SHA256="fcaf227fbc3c212f1c1b203d504a6fe585eb65740d16f25a0c4087f67b0d0eba"
echo "${MATE_POLKIT_SHA256}  ${MATE_POLKIT_RPM}" | sha256sum --check --status
echo "${APPINDICATOR_SHA256}  ${APPINDICATOR_RPM}" | sha256sum --check --status
echo "${DBUSMENU_SHA256}  ${DBUSMENU_RPM}" | sha256sum --check --status
echo "${DBUSMENU_GTK_SHA256}  ${DBUSMENU_GTK_RPM}" | sha256sum --check --status
rpm --root "$ROOTFS" -Uvh --replacepkgs --noscripts \
    "$DBUSMENU_RPM" "$DBUSMENU_GTK_RPM" "$APPINDICATOR_RPM" "$MATE_POLKIT_RPM"

echo "  -> Installing Fedora adw-gtk3-theme for unified GTK3/Libadwaita parity..."
ADW_GTK3_RPM="$ROOT_DIR/packages/adw-gtk3-theme-6.5-1.fc45.noarch.rpm"
ADW_GTK3_SHA256="6dc6285d59bc0d6368adea60a7859910299ee33edbf5094efb2e3e8a129221e3"
echo "${ADW_GTK3_SHA256}  ${ADW_GTK3_RPM}" | sha256sum --check --status
rpm --root "$ROOTFS" -Uvh --replacepkgs --noscripts "$ADW_GTK3_RPM"
fi

echo "  -> Restoring SUID/SGID permissions stripped by chown..."
chmod 4755 "$ROOTFS/usr/bin/sudo" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/bin/su" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/bin/pkexec" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/bin/passwd" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/bin/gpasswd" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/bin/mount" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/bin/umount" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/bin/chsh" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/bin/chfn" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/bin/newgrp" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/bin/userhelper" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/bin/fusermount3" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/bin/fusermount" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/bin/fusermount-glusterfs" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/bin/mount.nfs" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/libexec/$SPICE_USB_HELPER_DIR/spice-client-glib-usb-acl-helper" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/lib/polkit-1/polkit-agent-helper-1" 2>/dev/null || true
DBUS_GID=$(grep "^dbus:" "$ROOTFS/etc/group" 2>/dev/null | cut -d: -f3 | head -n1 || true)
chown "0:${DBUS_GID:-81}" "$ROOTFS/usr/libexec/dbus-1/dbus-daemon-launch-helper" 2>/dev/null || true
chmod 4750 "$ROOTFS/usr/libexec/dbus-1/dbus-daemon-launch-helper" 2>/dev/null || true
POLKIT_UID=$(grep "^polkitd:" "$ROOTFS/etc/passwd" 2>/dev/null | cut -d: -f3 | head -n1 || true)
POLKIT_GID=$(grep "^polkitd:" "$ROOTFS/etc/passwd" 2>/dev/null | cut -d: -f4 | head -n1 || true)
if [ -n "$POLKIT_UID" ] && [ -d "$ROOTFS/etc/polkit-1/rules.d" ]; then
    chown "${POLKIT_UID}:${POLKIT_GID:-$POLKIT_UID}" "$ROOTFS/etc/polkit-1/rules.d" 2>/dev/null || true
    chmod 0750 "$ROOTFS/etc/polkit-1/rules.d" 2>/dev/null || true
fi
chmod 0755 "$ROOTFS/usr/bin/newuidmap" "$ROOTFS/usr/bin/newgidmap" 2>/dev/null || true
setcap cap_setuid+ep "$ROOTFS/usr/bin/newuidmap" 2>/dev/null || chmod 4755 "$ROOTFS/usr/bin/newuidmap" 2>/dev/null || true
setcap cap_setgid+ep "$ROOTFS/usr/bin/newgidmap" 2>/dev/null || chmod 4755 "$ROOTFS/usr/bin/newgidmap" 2>/dev/null || true
chmod 4755 "$ROOTFS/opt/FireHub/chrome-sandbox" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/bin/unix_chkpwd" 2>/dev/null || true
chmod 4755 "$ROOTFS/usr/sbin/unix_chkpwd" 2>/dev/null || true
chmod 2755 "$ROOTFS/usr/bin/crontab" 2>/dev/null || true
chmod 2755 "$ROOTFS/usr/bin/at" 2>/dev/null || true
chmod 2755 "$ROOTFS/usr/bin/chage" 2>/dev/null || true
chmod 2755 "$ROOTFS/usr/libexec/utempter/utempter" 2>/dev/null || true
chmod 2755 "$ROOTFS/usr/bin/plocate" 2>/dev/null || true
chmod 2755 "$ROOTFS/usr/bin/lockdev" 2>/dev/null || true
echo "  -> Enforcing OOBE blaze-setup & sddm account / shadow / group / home integrity..."
grep -q "^sddm:" "$ROOTFS/etc/passwd" || echo "sddm:x:962:962:SDDM Greeter Account:/var/lib/sddm:/usr/sbin/nologin" >> "$ROOTFS/etc/passwd"
grep -q "^blaze-setup:" "$ROOTFS/etc/passwd" || echo "blaze-setup:x:961:961:BlazeOS Setup Assistant:/var/lib/blaze-setup:/bin/bash" >> "$ROOTFS/etc/passwd"
grep -q "^sddm:" "$ROOTFS/etc/group" || echo "sddm:x:962:" >> "$ROOTFS/etc/group"
grep -q "^blaze-setup:" "$ROOTFS/etc/group" || echo "blaze-setup:x:961:" >> "$ROOTFS/etc/group"
chmod 0600 "$ROOTFS/etc/shadow" "$ROOTFS/etc/gshadow"
grep -q "^sddm:" "$ROOTFS/etc/shadow" || echo "sddm:!*:20726::::::" >> "$ROOTFS/etc/shadow"
if grep -q "^blaze-setup:" "$ROOTFS/etc/shadow"; then
    sed -i "s/^blaze-setup:[^:]*:/blaze-setup:!*:/" "$ROOTFS/etc/shadow"
else
    echo "blaze-setup:!*:20726::::::" >> "$ROOTFS/etc/shadow"
fi
grep -q "^sddm:" "$ROOTFS/etc/gshadow" || echo "sddm:!*::" >> "$ROOTFS/etc/gshadow"
grep -q "^blaze-setup:" "$ROOTFS/etc/gshadow" || echo "blaze-setup:!::" >> "$ROOTFS/etc/gshadow"
python3 - "$ROOTFS/etc/group" "$ROOTFS/etc/gshadow" <<'PYGRP'
import sys
for path in sys.argv[1:]:
    out = []
    for ln in open(path, encoding="utf-8"):
        cols = ln.rstrip("\n").split(":")
        if len(cols) == 4 and cols[0] in ("wheel", "video", "audio", "input", "render"):
            mems = [m for m in cols[3].split(",") if m]
            if "blaze-setup" not in mems:
                mems.append("blaze-setup")
            cols[3] = ",".join(mems)
            ln = ":".join(cols) + "\n"
        out.append(ln)
    open(path, "w", encoding="utf-8").writelines(out)
PYGRP
chmod 0000 "$ROOTFS/etc/shadow" "$ROOTFS/etc/gshadow"
chmod 0600 "$ROOTFS/etc/shadow"
grep -q "^blaze-setup:!\*:" "$ROOTFS/etc/shadow"
if awk -F: '($2 == "" || $2 == "::") { print $1; exit 1 }' "$ROOTFS/etc/shadow"; then
    echo "Verified: zero empty password fields in /etc/shadow"
else
    echo "FATAL: Empty password hash detected in $ROOTFS/etc/shadow"
    exit 1
fi
grep -q "^sddm:" "$ROOTFS/etc/shadow"
chmod 0000 "$ROOTFS/etc/shadow"
grep -q "^wheel:.*blaze-setup" "$ROOTFS/etc/group"
grep -q "^video:.*blaze-setup" "$ROOTFS/etc/group"
mkdir -p "$ROOTFS/var/lib/blaze-setup"
chown -R 961:961 "$ROOTFS/var/lib/blaze-setup" 2>/dev/null || true
chmod 0755 "$ROOTFS/var/lib/blaze-setup"
chmod 0440 "$ROOTFS/etc/sudoers.d/99-blaze-setup" 2>/dev/null || true
if [ ! -f "$ROOTFS/usr/lib/kitty/bin/kitty" ] && [ ! -x "$ROOTFS/usr/bin/kitty" ]; then
    if [ "$TARGET_ARCH" != "x86_64" ]; then
        echo "FATAL: native Fedora ${TARGET_ARCH} kitty binary is missing; refusing unverified curl download" >&2
        exit 1
    fi
    echo "  -> Fetching Kitty standalone bundle ($TARGET_ARCH)..."
    mkdir -p "$ROOTFS/usr/lib/kitty"
    KITTY_TMP="$(mktemp)"
    curl -fsSL "$KITTY_URL" -o "$KITTY_TMP"
    if [ -n "$KITTY_SHA256" ]; then
        echo "${KITTY_SHA256}  ${KITTY_TMP}" | sha256sum --check --status
    fi
    tar -xJ -f "$KITTY_TMP" -C "$ROOTFS/usr/lib/kitty"
    rm -f "$KITTY_TMP"
fi
if [ -f "$ROOTFS/usr/lib/kitty/bin/kitty" ]; then
    ln -sf ../lib/kitty/bin/kitty "$ROOTFS/usr/bin/kitty"
    ln -sf ../lib/kitty/bin/kitten "$ROOTFS/usr/bin/kitten"
fi

chmod 755 "$ROOTFS/usr/bin/firehub" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/blaze-house" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/blaze-recovery" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/blaze-sentinel" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/akrepd" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/akrep-privd" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/akrep-ui" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/solar-shell" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/blaze-gamezone" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/solar-omnibar" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/protonup-qt" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/solar-session" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/kitty" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/kitten" 2>/dev/null || true
chmod -R 755 "$ROOTFS/usr/lib/kitty" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/blazeos-control" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/blazeos-apply-install-choices" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/blazeos-desktop-provision" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/blazeos-remove-solarui" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/caelestia" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/quickshell" 2>/dev/null || true
[ -f "$ROOTFS/usr/bin/quickshell.bin" ] && chmod 755 "$ROOTFS/usr/bin/quickshell.bin" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/qs" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/sddm" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/weston" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/berp-recovery-gui" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/blaze-recovery-gui-launcher" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/blaze-gamezone-browser" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/blaze-setup" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/blaze-system-monitor" 2>/dev/null || true
chmod 0755 "$ROOTFS/usr/bin/blaze-recovery" \
    "$ROOTFS/usr/bin/berp-recovery-gui" \
    "$ROOTFS/usr/bin/blaze-recovery-gui-launcher" \
    "$ROOTFS/usr/bin/blaze-death-screen" \
    "$ROOTFS/usr/bin/blaze-sentinel" \
    "$ROOTFS/usr/bin/akrepd" \
    "$ROOTFS/usr/bin/akrep-privd" \
    "$ROOTFS/usr/bin/akrep-ui" \
    "$ROOTFS/usr/bin/blaze-continuum" \
    "$ROOTFS/usr/bin/blaze-ghost-overlay" \
    "$ROOTFS/usr/bin/blaze-system-monitor" \
    "$ROOTFS/usr/bin/solar-settings" \
    "$ROOTFS/usr/bin/blaze-house" \
    "$ROOTFS/usr/bin/blaze-setup" \
    "$ROOTFS/usr/bin/blaze-snapshot" \
    "$ROOTFS/usr/bin/blaze-bootloader" \
    "$ROOTFS/usr/bin/blazeos-postinstall" \
    "$ROOTFS/usr/bin/blazeos-limine-install" \
    "$ROOTFS/usr/bin/blazeos-control" \
    "$ROOTFS/usr/bin/blazeos-desktop-provision" \
    "$ROOTFS/usr/bin/blazeos-remove-solarui" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/libexec/blazeos-wayland-session-ready" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/libexec/blaze-oobe-session" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/libexec/blazeos-update" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/libexec/blazeos-offline-update" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/libexec/blazeos-offline-easter-ctl" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/libexec/blazeos-offline-progress-filter" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/libexec/blaze-style-center-first-run" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/blaze-style-center" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/blazeos-apply-install-choices" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/gen_grub_cfgstub" 2>/dev/null || true
chmod 755 "$ROOTFS/etc/grub.d/09_berp" 2>/dev/null || true
chmod 755 "$ROOTFS/etc/grub.d/99_berp" 2>/dev/null || true
chmod 755 "$ROOTFS/usr/bin/solar-torture" 2>/dev/null || true
chmod 600 "$ROOTFS/etc/NetworkManager/system-connections/"*.nmconnection 2>/dev/null || true

echo "  -> Compiling GSettings schemas..."
glib-compile-schemas "$ROOTFS/usr/share/glib-2.0/schemas" 2>/dev/null || true

echo "  -> Ensuring SDDM default display manager and masking GDM..."
mkdir -p "$ROOTFS/etc/systemd/system"
mkdir -p "$ROOTFS/etc/systemd/system/graphical.target.wants"
mkdir -p "$ROOTFS/etc/systemd/system/multi-user.target.wants"
ln -sf /usr/lib/systemd/system/sddm.service "$ROOTFS/etc/systemd/system/display-manager.service"
ln -sf /usr/lib/systemd/system/sddm.service "$ROOTFS/etc/systemd/system/graphical.target.wants/sddm.service"
ln -sf /usr/lib/systemd/system/sddm.service "$ROOTFS/etc/systemd/system/multi-user.target.wants/display-manager.service"
ln -sf /usr/lib/systemd/system/graphical.target "$ROOTFS/etc/systemd/system/default.target"
ln -sf /dev/null "$ROOTFS/etc/systemd/system/gdm.service"
ln -sf /usr/lib/systemd/system/polkit.service "$ROOTFS/etc/systemd/system/dbus-org.freedesktop.PolicyKit1.service"
ln -sf ../blazeos-identity-guard.service "$ROOTFS/etc/systemd/system/multi-user.target.wants/blazeos-identity-guard.service"

test -f "$ROOTFS/usr/bin/blaze-optimize"
echo "  -> Applying BlazeOS identity & logos..."
mkdir -p "$ROOTFS/proc"
mount --rbind /proc "$ROOTFS/proc"
chroot "$ROOTFS" /usr/libexec/blazeos-apply-logos || true
chroot "$ROOTFS" /usr/bin/blazeos-sync-identity --force || true
umount -l "$ROOTFS/proc"
test -z "$(ls -A "$ROOTFS/proc")"

echo "  -> Updating dynamic linker cache (ldconfig)..."
chroot "$ROOTFS" ldconfig 2>/dev/null || ldconfig -r "$ROOTFS" -f /etc/ld.so.conf -C /etc/ld.so.cache 2>/dev/null || true

echo "  -> Setting SELinux contexts with setfiles -F..."
if [ "$TARGET_ARCH" = "$HOST_ARCH" ] && [ -f /etc/fedora-release ]; then
    LD_LIBRARY_PATH="$ROOTFS/usr/lib64" "$ROOTFS/usr/sbin/setfiles" -F -r "$ROOTFS" "$ROOTFS/etc/selinux/targeted/contexts/files/file_contexts" "$ROOTFS" 2>&1 | tail -10
elif [ -x /usr/sbin/setfiles ]; then
    /usr/sbin/setfiles -F -r "$ROOTFS" "$ROOTFS/etc/selinux/targeted/contexts/files/file_contexts" "$ROOTFS" 2>&1 | tail -10
else
    chroot "$ROOTFS" /usr/sbin/setfiles -F /etc/selinux/targeted/contexts/files/file_contexts / 2>&1 | tail -10
fi
chroot "$ROOTFS" semanage permissive -a virt_qemu_ga_t 2>/dev/null || true

echo "  -> Explicitly ensuring systemd and custom apps have correct labels..."
setfattr -n security.selinux -v "system_u:object_r:init_exec_t:s0" "$ROOTFS/usr/lib/systemd/systemd"
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blazeos-welcome" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blazeos-control" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/solar-torture" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blazeos-nvidia-setup" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/solar-shell" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/solar-session" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/lib/kitty/bin/kitty" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/lib/kitty/bin/kitten" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blazeos-limine-install" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/libexec/blazeos-welcome-helper" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blazeos-control" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blaze-optimize" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blaze-bootloader" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blazeos-postinstall" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/limine" 2>/dev/null || true
find "$ROOTFS/usr/share/limine" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:systemd_unit_file_t:s0" "$ROOTFS/etc/systemd/system/blaze-optimization.service" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:systemd_unit_file_t:s0" "$ROOTFS/etc/systemd/system/blazeos-postinstall.service" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:systemd_unit_file_t:s0" "$ROOTFS/etc/systemd/system/blazeos-identity-guard.service" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/fastfetch" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/yad" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/firehub" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blaze-house" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/opt/FireHub/firehub" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:systemd_unit_file_t:s0" "$ROOTFS/etc/systemd/system/blazeos-nvidia-firstboot.service" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/solar-core" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blaze-recovery" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blaze-sentinel" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/akrepd" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/akrep-privd" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/akrep-ui" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:systemd_unit_file_t:s0" "$ROOTFS/usr/lib/systemd/system/akrepd.service" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:systemd_unit_file_t:s0" "$ROOTFS/usr/lib/systemd/system/akrep-privd.service" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" "$ROOTFS/usr/lib/systemd/system-preset/90-blaze-akrep.preset" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" "$ROOTFS/usr/lib/sysusers.d/blaze-akrep.conf" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" "$ROOTFS/usr/lib/tmpfiles.d/blaze-akrep.conf" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" "$ROOTFS/usr/share/dbus-1/system.d/tr.com.blazeos.Akrep1.conf" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" "$ROOTFS/usr/share/dbus-1/system.d/tr.com.blazeos.Akrep1.Privileged.conf" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" "$ROOTFS/usr/share/dbus-1/system-services/tr.com.blazeos.Akrep1.Privileged.service" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" "$ROOTFS/usr/share/polkit-1/actions/tr.com.blazeos.Akrep1.policy" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" "$ROOTFS/usr/share/applications/tr.com.blazeos.Akrep.desktop" 2>/dev/null || true
find "$ROOTFS/usr/share/akrep" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:systemd_unit_file_t:s0" "$ROOTFS/etc/systemd/system/blaze-recovery.target" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:systemd_unit_file_t:s0" "$ROOTFS/etc/systemd/system/blaze-recovery.service" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:systemd_unit_file_t:s0" "$ROOTFS/etc/systemd/system/blaze-recovery-gui.target" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:systemd_unit_file_t:s0" "$ROOTFS/etc/systemd/system/blaze-recovery-gui.service" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blaze-recovery-gui-launcher" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/seatd" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/seatd-launch" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/berp-recovery-gui" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/gen_grub_cfgstub" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:systemd_unit_file_t:s0" "$ROOTFS/etc/systemd/system/blaze-sentinel.service" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:systemd_unit_file_t:s0" "$ROOTFS/etc/systemd/system/blaze-boot-success.service" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/solar-shell" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blaze-gamezone" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blaze-gamezone-browser" 2>/dev/null || true
setfattr -h -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/solar-omnibar" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/protonup-qt" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/solar-session" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/solar-session-wrapper" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/niri" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/niri-session" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/noctalia" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/solar-settings" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/quickshell" 2>/dev/null || true
[ -f "$ROOTFS/usr/bin/quickshell.bin" ] && setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/quickshell.bin" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/qs" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/caelestia" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/liveinst" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blaze-setup" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blaze-system-monitor" 2>/dev/null || true
for bin_path in \
    "$ROOTFS/usr/bin/blaze-recovery" \
    "$ROOTFS/usr/bin/blaze-bootctl" \
    "$ROOTFS/usr/bin/blaze-gen" \
    "$ROOTFS/usr/bin/blaze-layout" \
    "$ROOTFS/usr/bin/blaze-kernel-pin" \
    "$ROOTFS/usr/bin/blaze-config-migrate" \
    "$ROOTFS/usr/bin/blaze-doctor" \
    "$ROOTFS/usr/bin/berp-recovery-gui" \
    "$ROOTFS/usr/bin/blaze-recovery-gui-launcher" \
    "$ROOTFS/usr/bin/blaze-death-screen" \
    "$ROOTFS/usr/bin/blaze-sentinel" \
    "$ROOTFS/usr/bin/akrepd" \
    "$ROOTFS/usr/bin/akrep-privd" \
    "$ROOTFS/usr/bin/akrep-ui" \
    "$ROOTFS/usr/bin/blaze-continuum" \
    "$ROOTFS/usr/bin/blaze-ghost-overlay" \
    "$ROOTFS/usr/bin/blaze-system-monitor" \
    "$ROOTFS/usr/bin/solar-shell" \
    "$ROOTFS/usr/bin/solar-settings" \
    "$ROOTFS/usr/bin/blaze-firebond" \
    "$ROOTFS/usr/bin/blaze-house" \
    "$ROOTFS/usr/bin/blaze-setup" \
    "$ROOTFS/usr/bin/blaze-snapshot" \
    "$ROOTFS/usr/bin/blaze-bootloader" \
    "$ROOTFS/usr/bin/blazeos-postinstall" \
    "$ROOTFS/usr/bin/blazeos-limine-install" \
    "$ROOTFS/usr/bin/blazeos-control" \
    "$ROOTFS/usr/bin/blazeos-desktop-provision" \
    "$ROOTFS/usr/bin/blazeos-remove-solarui" \
    "$ROOTFS/usr/bin/blazeos-sync-identity" \
    "$ROOTFS/etc/kernel/install.d/05-blaze-identity.install" \
    "$ROOTFS/etc/kernel/install.d/95-blaze-bere-vault.install" \
    "$ROOTFS/etc/kernel/install.d/99-zz-blaze-identity.install" \
    "$ROOTFS/usr/libexec/blazeos-offline-easter-ctl" \
    "$ROOTFS/usr/libexec/blazeos-provision-bere-vault" \
    "$ROOTFS/usr/libexec/blazeos-update-notifier" \
    "$ROOTFS/usr/libexec/blazeos-wallpaper-portal" \
    "$ROOTFS/usr/libexec/blaze-oobe-session" \
    "$ROOTFS/usr/libexec/blaze-subtitle-worker" \
    "$ROOTFS/usr/libexec/blaze-anaconda-webui" \
    "$ROOTFS/usr/libexec/anaconda/webui-desktop" \
    "$ROOTFS/usr/bin/liveinst" \
    "$ROOTFS/usr/lib/dracut/modules.d/99blaze-bere/module-setup.sh" \
    "$ROOTFS/usr/lib/dracut/modules.d/99blaze-bere/blaze-emergency-hook.sh" \
    "$ROOTFS/usr/lib/dracut/modules.d/99blaze-bere/blaze-bere-overlay-mount.sh"; do
    chmod 0755 "$bin_path" 2>/dev/null || true
    setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$bin_path" 2>/dev/null || true
done
setfattr -n security.selinux -v "system_u:object_r:shadow_t:s0" "$ROOTFS/etc/shadow" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:shadow_t:s0" "$ROOTFS/etc/gshadow" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:user_home_dir_t:s0" "$ROOTFS/var/lib/blaze-setup" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:etc_t:s0" "$ROOTFS/etc/udev/rules.d/99-blaze-recovery-vault.rules" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:etc_t:s0" "$ROOTFS/etc/udev/rules.d/70-blazeos-magic-pointer.rules" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:etc_t:s0" "$ROOTFS/etc/sddm.conf.d/00-blaze-oobe.conf" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:etc_t:s0" "$ROOTFS/etc/sddm.conf.d/10-blaze-theme.conf" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:etc_t:s0" "$ROOTFS/etc/sddm/niri.kdl" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:etc_t:s0" "$ROOTFS/etc/sddm/weston.ini" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:etc_t:s0" "$ROOTFS/etc/blazeos/easter-eggs.conf" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/libexec/blazeos-sddm-compositor" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/libexec/blazeos-sddm-customize" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" "$ROOTFS/usr/share/polkit-1/actions/tr.com.blazeos.SddmCustomize.policy" 2>/dev/null || true
find "$ROOTFS/usr/share/sddm/themes/pixie" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/plymouth/themes/blazeos" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/sounds/blazeos" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/backgrounds/blazeos/solarwallpapers" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/solarui/solarwallpaper-bg" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/icons/Colloid-Grey" "$ROOTFS/usr/share/icons/Colloid-Grey-Light" "$ROOTFS/usr/share/icons/Colloid-Grey-Dark" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/icons/Moga-Cursor" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/fonts/blazeos" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/lib64/qt6/qml/M3Shapes" -exec setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" {} + 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:etc_t:s0" "$ROOTFS/etc/sudoers.d/99-blaze-setup" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" "$ROOTFS/usr/share/wayland-sessions/blaze-oobe.desktop" 2>/dev/null || true
find "$ROOTFS/usr/share/blaze-setup" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/libexec/livesys/sessions.d/livesys-solarui" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:xdm_exec_t:s0" "$ROOTFS/usr/bin/sddm" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:xdm_exec_t:s0" "$ROOTFS/usr/bin/sddm-greeter-qt6" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/weston" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS/usr/lib64/solarui/libsolar_brand.so" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS/usr/lib/solarui/libsolar_brand.so" 2>/dev/null || true
find "$ROOTFS/usr/lib64/quickshell" -exec setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/caelestia" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/quickshell/end4-pC" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/quickshell/ii-p3drovfx" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/ii-icon-pack" "$ROOTFS/usr/share/icons/ii-icon-pack" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/quickshell/we10x" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/quickshell/blaze-live" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/quickshell/blaze-lock" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/quickshell/blaze-firebond" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/quickshell/blaze-subtitle" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
setfattr -h -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/solar-lock" 2>/dev/null || true
setfattr -h -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blaze-ai-motion" 2>/dev/null || true
setfattr -h -n security.selinux -v "system_u:object_r:bin_t:s0" "$ROOTFS/usr/bin/blaze-firebond-gui" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" "$ROOTFS/usr/share/applications/blaze-ai-motion.desktop" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" "$ROOTFS/usr/share/applications/blaze-firebond.desktop" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" "$ROOTFS/usr/share/icons/hicolor/scalable/apps/blaze-ai-motion.svg" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" "$ROOTFS/usr/share/icons/hicolor/scalable/apps/blaze-firebond.svg" 2>/dev/null || true
find "$ROOTFS/usr/share/icons/We10X" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
find "$ROOTFS/usr/share/backgrounds/blazeos/we10x" -exec setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" {} + 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS/usr/lib64/plymouth/script.so" 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS"/usr/lib64/libqalculate.so* 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS"/usr/lib64/libical.so.4* 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS"/usr/lib64/libtomlplusplus.so* 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS"/usr/lib64/libjxl*.so.0.12* 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS"/usr/lib64/libseat.so* 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS"/usr/lib64/libyyjson.so* 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS"/usr/lib64/libgtksourceview-3.0.so* 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS"/usr/lib64/libgspell-1.so* 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS"/usr/lib64/libicu*.so* 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS"/usr/lib64/libjpeg*.so* 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS"/usr/lib64/libjasper*.so* 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS"/usr/lib64/libmng*.so* 2>/dev/null || true
setfattr -n security.selinux -v "system_u:object_r:lib_t:s0" "$ROOTFS"/usr/lib/python3.15/site-packages/materialyoucolor/quantize/celebi*.so 2>/dev/null || true

echo "  -> Verifying critical SELinux labels & SDDM Wayland session integrity..."
cmp -s "$ROOTFS/usr/share/sddm/scripts/wayland-session" "$ROOTFS/etc/sddm/wayland-session"
grep -Fq "exec \$@" "$ROOTFS/etc/sddm/wayland-session"
grep -q 'pam_selinux\.so close' "$ROOTFS/etc/pam.d/sddm-autologin" || { echo "FATAL: etc/pam.d/sddm-autologin missing pam_selinux.so close" >&2; exit 1; }
grep -q 'pam_selinux\.so open' "$ROOTFS/etc/pam.d/sddm-autologin" || { echo "FATAL: etc/pam.d/sddm-autologin missing pam_selinux.so open" >&2; exit 1; }
test -x "$ROOTFS/usr/libexec/blaze-oobe-session"
for ws in "$ROOTFS/usr/share/wayland-sessions/"*.desktop; do
    [ -f "$ws" ] || continue
    ws_exec=$(awk -F= "/^Exec=/{print substr(\$0,6); exit}" "$ws" | awk "{print \$1}")
    case "$ws_exec" in
        /*) test -x "$ROOTFS$ws_exec" ;;
    esac
done
getfattr -d -m - "$ROOTFS/usr/lib/systemd/systemd" | tee /dev/stderr | grep -q 'init_exec_t' || { echo "FATAL: systemd lost init_exec_t SELinux label" >&2; exit 1; }
getfattr -d -m - "$ROOTFS/usr/bin/sudo" | tee /dev/stderr | grep -q 'sudo_exec_t' || { echo "FATAL: /usr/bin/sudo lost sudo_exec_t SELinux label (podman :Z contamination?)" >&2; exit 1; }
getfattr -d -m - "$ROOTFS/usr/bin/blazeos-welcome"
getfattr -d -m - "$ROOTFS/usr/bin/blazeos-control"
getfattr -d -m - "$ROOTFS/usr/bin/blaze-house"
chroot "$ROOTFS" rpm -q "${BLAZE_PKG_NAMES[@]}" blaze-akrep-daemon blaze-akrep-ui
chroot "$ROOTFS" rpm -V "${BLAZE_PKG_NAMES[@]}" blaze-akrep-daemon blaze-akrep-ui || { echo "FATAL: rpm -V verification failed on first-party Blaze RPMs" >&2; exit 1; }
python3 - "$ROOTFS" "$EXPECTED_ELF_MACHINE" "$TARGET_ARCH" <<'PYELFCHK'
import glob, os, posixpath, struct, sys
rootfs, exp, arch = os.path.realpath(sys.argv[1]), int(sys.argv[2]), sys.argv[3]

def resolve_in_rootfs(rel):
    cur = posixpath.normpath("/" + rel.lstrip("/"))
    for _ in range(16):
        host_p = os.path.join(rootfs, cur.lstrip("/"))
        if os.path.islink(host_p):
            tgt = os.readlink(host_p)
            if tgt.startswith("/"):
                cur = posixpath.normpath(tgt)
            else:
                cur = posixpath.normpath(posixpath.join(posixpath.dirname(cur), tgt))
            continue
        return host_p, cur
    sys.exit(f"FATAL: pre-squashfs symlink loop for {rel}")

def assert_elf64_le(rel):
    host_p, resolved = resolve_in_rootfs(rel)
    if not os.path.isfile(host_p):
        sys.exit(f"FATAL: pre-squashfs required runtime binary missing: {rel} (resolved={resolved})")
    with open(host_p, "rb") as f:
        hdr = f.read(20)
    if len(hdr) < 20 or hdr[:4] != b"\x7fELF":
        sys.exit(f"FATAL: pre-squashfs required runtime binary is not ELF: {rel} (resolved={resolved})")
    ei_class, ei_data = hdr[4], hdr[5]
    if ei_class != 2 or ei_data != 1:
        sys.exit(f"FATAL: pre-squashfs ELF class/endianness mismatch for {rel}: class={ei_class} data={ei_data} (expected ELF64 LE)")
    mach = struct.unpack("<H", hdr[18:20])[0]
    if mach != exp:
        sys.exit(f"FATAL: pre-squashfs ELF arch mismatch for {rel}: e_machine={mach} (expected {exp} for {arch})")

required = (
    "usr/bin/solar-shell",
    "usr/bin/niri",
    "usr/bin/blaze-recovery",
    "usr/bin/blaze-sentinel",
    "usr/bin/akrepd",
    "usr/bin/quickshell",
    "usr/bin/qs",
    "usr/bin/noctalia",
    "usr/bin/kitty",
    "usr/bin/sddm",
    "usr/lib64/plymouth/script.so",
    "usr/lib64/quickshell/qml/Caelestia/lib/libcaelestia-core.so",
)
for rel in required:
    assert_elf64_le(rel)

m3_sos = sorted(glob.glob(os.path.join(rootfs, "usr/lib64/qt6/qml/M3Shapes/*.so")))
if not m3_sos:
    sys.exit(f"FATAL: pre-squashfs M3Shapes Qt6 plugin missing under usr/lib64/qt6/qml/M3Shapes/*.so ({arch})")
for so_p in m3_sos:
    assert_elf64_le(os.path.relpath(so_p, rootfs))

print(f"Pre-squashfs ELF arch gate OK ({arch}, e_machine={exp}, verified={len(required) + len(m3_sos)})")
PYELFCHK
echo "  -> Verifying dynamic library resolution (ldd) for core runtime binaries..."
for ldd_bin in \
    /usr/bin/solar-shell \
    /usr/bin/niri \
    /usr/bin/noctalia \
    /usr/bin/blaze-house \
    /usr/bin/blaze-recovery \
    /usr/bin/akrepd \
    /usr/bin/quickshell \
    /usr/lib64/quickshell/qml/Caelestia/lib/libcaelestia-core.so; do
    if [ -e "$ROOTFS$ldd_bin" ]; then
        LDD_OUT="$(LC_ALL=C chroot "$ROOTFS" ldd "$ldd_bin" 2>&1)"
        if grep -q "not found" <<<"$LDD_OUT"; then
            echo "FATAL: unresolved shared libraries for $ldd_bin ($TARGET_ARCH):" >&2
            grep "not found" <<<"$LDD_OUT" >&2
            exit 1
        fi
    fi
done
if [ "$TARGET_ARCH" = "x86_64" ]; then
    python3 "$ROOT_DIR/packaging/check_ownership.py" --rootfs "$ROOTFS"
fi
grep -qx 'PRETTY_NAME="Blaze SolarEvolution 5.14.4"' "$ROOTFS/usr/lib/os-release"
grep -qx 'BLAZE_BASE_ID=fedora' "$ROOTFS/usr/lib/os-release"
grep -qx 'BLAZE_BASE_VERSION_ID=45' "$ROOTFS/usr/lib/os-release"
grep -qx 'Blaze SolarEvolution release 5.14.4 (SolarEvolution)' "$ROOTFS/usr/lib/fedora-release"
grep -qx 'GRUB_DISTRIBUTOR="Blaze SolarEvolution"' "$ROOTFS/etc/default/grub"
grep -qx '45' "$ROOTFS/etc/dnf/vars/releasever"
grep -qx 'Product=Blaze SolarEvolution' "$ROOTFS/.buildstamp"
test -L "$ROOTFS/etc/redhat-release"
test -L "$ROOTFS/etc/system-release"
test -L "$ROOTFS/etc/systemd/system/multi-user.target.wants/blazeos-identity-guard.service"

if command -v syft >/dev/null 2>&1 || [ -x "$ROOT_DIR/.cache/eval_tools/syft" ]; then
    SYFT_BIN="$(command -v syft || echo "$ROOT_DIR/.cache/eval_tools/syft")"
    GRYPE_BIN="$(command -v grype || echo "$ROOT_DIR/.cache/eval_tools/grype")"
    SBOM_OUT="$BLAZE_RPM_OUT/sbom"
    mkdir -p "$SBOM_OUT"
    "$SYFT_BIN" scan "dir:$ROOTFS" -o "cyclonedx-json=$SBOM_OUT/rootfs-cyclonedx.json" -o "spdx-json=$SBOM_OUT/rootfs-spdx.json"
    if [ -x "$GRYPE_BIN" ]; then
        "$GRYPE_BIN" -c "$ROOT_DIR/.grype.yaml" "sbom:$SBOM_OUT/rootfs-cyclonedx.json" -o json --file "$SBOM_OUT/rootfs-grype.json"
        python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); m=d.get("matches",[]); assert len(m)>0, "FATAL: 0 Grype matches on Fedora 45 base rootfs"; print(f"Grype CI gate ok: {len(m)} matches with distro=fedora:45")' "$SBOM_OUT/rootfs-grype.json"
    fi
fi

echo "  -> Precomputing live rootfs byte count for instant Anaconda startup..."
LIVE_ROOTFS_BYTES="$(du --bytes --summarize "$ROOTFS" \
    --exclude "$ROOTFS/dev/" \
    --exclude "$ROOTFS/proc/" \
    --exclude "$ROOTFS/tmp/*" \
    --exclude "$ROOTFS/sys/" \
    --exclude "$ROOTFS/run/" \
    --exclude "$ROOTFS/boot/*rescue*" \
    --exclude "$ROOTFS/boot/loader/" \
    --exclude "$ROOTFS/boot/efi/loader/" \
    --exclude "$ROOTFS/etc/machine-id" \
    --exclude "$ROOTFS/etc/machine-info" \
    | tail -n1 | awk "{print \$1}")"
mkdir -p "$ROOTFS/usr/share/blazeos"
printf "%s\n" "$LIVE_ROOTFS_BYTES" > "$ROOTFS/usr/share/blazeos/live-rootfs-bytes"
chmod 0644 "$ROOTFS/usr/share/blazeos/live-rootfs-bytes"
setfattr -n security.selinux -v "system_u:object_r:usr_t:s0" "$ROOTFS/usr/share/blazeos/live-rootfs-bytes" 2>/dev/null || true
echo "  -> Precomputed live-rootfs-bytes: $LIVE_ROOTFS_BYTES"

echo "  -> Compressing rootfs into LiveOS/squashfs.img with zstd & xattrs..."
mkdir -p "$WORK/LiveOS"
rm -f "$NEW_SQUASHFS"
mksquashfs "$ROOTFS" "$NEW_SQUASHFS" \
    -comp zstd \
    -Xcompression-level 15 \
    -b 131072 \
    -no-progress \
    -noappend \
    -xattrs

echo "  -> Unmounting tmpfs..."
umount "$MNT"
rmdir "$MNT"
echo "  -> Squashfs build done!"
INNER_EOF
chmod 700 "$INNER_SCRIPT"
env \
    BLAZE_ROOT_DIR="$ROOT_DIR" \
    BLAZE_ROOTFS_SRC="$ROOTFS_SRC" \
    BLAZE_OVERLAY="$OVERLAY" \
    BLAZE_WORK="$WORK" \
    BLAZE_NEW_SQUASHFS="$NEW_SQUASHFS" \
    BLAZE_HOST_ARCH="$HOST_ARCH" \
    BLAZE_TARGET_ARCH="$TARGET_ARCH" \
    BLAZE_EXPECTED_ELF_MACHINE="$EXPECTED_ELF_MACHINE" \
    BLAZE_RPM_OUT="$BLAZE_RPM_OUT" \
    BLAZE_REPO_DIR="$BLAZE_REPO_DIR" \
    BLAZE_KITTY_URL="$KITTY_URL" \
    BLAZE_KITTY_SHA256="${BLAZE_KITTY_SHA256:-${KITTY_SHA256:-}}" \
    BLAZE_SPICE_USB_HELPER_DIR="$SPICE_USB_HELPER_DIR" \
    unshare $UNSHARE_FLAGS bash "$INNER_SCRIPT"
rm -f "$INNER_SCRIPT"

echo "=== [2/5] Verifying new squashfs.img xattrs ==="
unsquashfs -s "$NEW_SQUASHFS" | grep -i xattr

echo "=== [3/5] Building hybrid ISO with xorriso ==="
rm -f "$OUT_ISO"
if command -v xorriso >/dev/null 2>&1; then
    xorriso \
      -indev "$BASE_ISO" \
      -outdev "$OUT_ISO" \
      -volid "Blaze-SE-5" \
      -publisher "BlazeOS Project" \
      -application_id "Blaze SolarEvolution 5" \
      -map "$NEW_SQUASHFS" /LiveOS/squashfs.img \
      -map "$PATCHED_INITRD" "$INITRD_ISO_PATH" \
      -map "$GRUB_CFG" /boot/grub2/grub.cfg \
      -boot_image any replay \
      -padding 0

    echo "=== [4/5] Implanting ISO checksum ==="
    if command -v implantisomd5 >/dev/null 2>&1; then
        implantisomd5 "$OUT_ISO"
    elif [ -x "${HOME}/bin/implantisomd5" ]; then
        "${HOME}/bin/implantisomd5" "$OUT_ISO"
    else
        echo "  (implantisomd5 not found in PATH, skipping checksum embedding)"
    fi

    echo "=== [5/5] Verifying ISO checksum ==="
    if command -v checkisomd5 >/dev/null 2>&1; then
        checkisomd5 --verbose "$OUT_ISO"
    elif [ -x "${HOME}/bin/checkisomd5" ]; then
        "${HOME}/bin/checkisomd5" --verbose "$OUT_ISO"
    else
        echo "  (checkisomd5 not found in PATH, skipping checksum verification)"
    fi
elif command -v podman >/dev/null 2>&1; then
    BLAZE_ROOT_MOUNT="$ROOT_DIR"
    if podman image exists localhost/blaze-f45-qemu 2>/dev/null; then
        echo "  -> Host xorriso not found; running xorriso + implantisomd5 + checkisomd5 in cached localhost/blaze-f45-qemu..."
        ISO_IMG="localhost/blaze-f45-qemu"
        ISO_NEED_DNF=0
    else
        echo "  -> Host xorriso not found; running xorriso + implantisomd5 + checkisomd5 in Fedora 45 podman..."
        ISO_IMG="registry.fedoraproject.org/fedora:45"
        ISO_NEED_DNF=1
    fi
    CA_ARGS=()
    if [ "$ISO_IMG" != "localhost/blaze-f45-qemu" ] && [ -d /etc/pki/ca-trust/source/anchors ] && ls /etc/pki/ca-trust/source/anchors/*.crt >/dev/null 2>&1; then
        CA_TMP="$(mktemp -d)"
        cp -a /etc/pki/ca-trust/source/anchors/*.crt "$CA_TMP/"
        CA_ARGS=(-v "$CA_TMP:/host-ca-anchors:ro,Z")
    fi
    podman run --rm --security-opt label=disable \
      "${CA_ARGS[@]}" \
      -e ISO_NEED_DNF="$ISO_NEED_DNF" \
      -e BASE_ISO="$BASE_ISO" \
      -e OUT_ISO="$OUT_ISO" \
      -e NEW_SQUASHFS="$NEW_SQUASHFS" \
      -e PATCHED_INITRD="$PATCHED_INITRD" \
      -e INITRD_ISO_PATH="$INITRD_ISO_PATH" \
      -e GRUB_CFG="$GRUB_CFG" \
      -v "$BLAZE_ROOT_MOUNT:$BLAZE_ROOT_MOUNT" \
      -w "$BLAZE_ROOT_MOUNT" \
      "$ISO_IMG" \
      bash -euo pipefail -c '
        if [ -d /host-ca-anchors ]; then cp -a /host-ca-anchors/*.crt /etc/pki/ca-trust/source/anchors/ && update-ca-trust; fi
        if [ "$ISO_NEED_DNF" = "1" ]; then
            dnf install -y --setopt=install_weak_deps=False --setopt=ip_resolve=4 --setopt=fastestmirror=True --setopt=timeout=20 --disablerepo=fedora-cisco-openh264 xorriso isomd5sum
        fi
        xorriso \
          -indev "$BASE_ISO" \
          -outdev "$OUT_ISO" \
          -volid "Blaze-SE-5" \
          -publisher "BlazeOS Project" \
          -application_id "Blaze SolarEvolution 5" \
          -map "$NEW_SQUASHFS" /LiveOS/squashfs.img \
          -map "$PATCHED_INITRD" "$INITRD_ISO_PATH" \
          -map "$GRUB_CFG" /boot/grub2/grub.cfg \
          -boot_image any replay \
          -padding 0
        echo "=== [4/5] Implanting ISO checksum ==="
        implantisomd5 "$OUT_ISO"
        echo "=== [5/5] Verifying ISO checksum ==="
        checkisomd5 --verbose "$OUT_ISO"
      '
else
    echo "FATAL: xorriso not found and podman is unavailable" >&2
    exit 1
fi

echo "=== BUILD COMPLETE! ==="
ls -lh "$OUT_ISO"
(cd "$(dirname "$OUT_ISO")" && sha256sum "$(basename "$OUT_ISO")") > "${OUT_ISO}.sha256"
if [ "$(basename "$OUT_ISO")" != "$(basename "$CANONICAL_ISO_LINK")" ]; then
    ln -sf "$(basename "$OUT_ISO")" "$CANONICAL_ISO_LINK"
    (cd "$(dirname "$CANONICAL_ISO_LINK")" && sha256sum "$(basename "$CANONICAL_ISO_LINK")") > "${CANONICAL_ISO_LINK}.sha256"
fi
echo "SHA-256: $(cut -d' ' -f1 "${OUT_ISO}.sha256")"
