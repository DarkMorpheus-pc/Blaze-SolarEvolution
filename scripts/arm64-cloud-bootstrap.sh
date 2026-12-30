#!/usr/bin/env bash
set -euo pipefail

# Bootstrap an Oracle Ampere A1 or Hetzner CAX (Ubuntu/Fedora aarch64) cloud VM
# for native Blaze SolarEvolution ARM64 builds, ISO work, and KVM QEMU testing.

DRY_RUN=0
ALLOW_NON_ARM64=0
FEDORA_VER="${BLAZE_FEDORA_VER:-45}"
WORKDIR="${BLAZE_ARM64_WORKDIR:-$HOME/blaze-arm64}"

usage() {
  cat <<EOF
Usage: $(basename "$0") [options]

Options:
  --fedora-ver <ver>   Target Fedora container version (default: $FEDORA_VER)
  --workdir <path>     Working directory for ARM64 builds (default: $WORKDIR)
  --allow-non-arm64    Allow running on non-aarch64 hosts (for dry inspection)
  --dry-run            Print commands without installing packages or pulling images
  -h, --help           Show this help text
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --fedora-ver)
      FEDORA_VER="${2:?missing value for --fedora-ver}"
      shift 2
      ;;
    --workdir)
      WORKDIR="${2:?missing value for --workdir}"
      shift 2
      ;;
    --allow-non-arm64)
      ALLOW_NON_ARM64=1
      shift
      ;;
    --dry-run)
      DRY_RUN=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "ERROR: Unknown option: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

run_cmd() {
  if [ "$DRY_RUN" -eq 1 ]; then
    printf '[dry-run]'
    printf ' %q' "$@"
    printf '\n'
  else
    "$@"
  fi
}

ARCH="$(uname -m)"
if [ "$ARCH" != "aarch64" ] && [ "$ALLOW_NON_ARM64" -ne 1 ] && [ "$DRY_RUN" -ne 1 ]; then
  echo "ERROR: Expected aarch64 host, got '$ARCH'. Pass --allow-non-arm64 to override." >&2
  exit 1
fi

RAM_MIB="$(awk '/MemTotal:/ {print int($2/1024)}' /proc/meminfo 2>/dev/null || echo 0)"
DISK_GIB="$(df -BG "${WORKDIR%/*}" 2>/dev/null | awk 'NR==2 {gsub("G","",$4); print $4}' || echo 0)"
echo "Host: arch=$ARCH ram=${RAM_MIB}MiB free_disk=${DISK_GIB}GiB workdir=$WORKDIR"

if [ "$RAM_MIB" -gt 0 ] && [ "$RAM_MIB" -lt 7500 ]; then
  echo "WARN: Less than 8 GiB RAM detected (${RAM_MIB} MiB). Consider enabling swap or using a larger instance (e.g. Ampere A1 4 OCPU/24 GiB or Hetzner CAX21+)." >&2
fi
if [ "$DISK_GIB" -gt 0 ] && [ "$DISK_GIB" -lt 35 ]; then
  echo "WARN: Less than 35 GiB free disk detected (${DISK_GIB} GiB). ISO extraction and Rust target caches can exceed 25 GiB." >&2
fi

SUDO=()
if [ "$(id -u)" -ne 0 ]; then
  if command -v sudo >/dev/null 2>&1; then
    SUDO=(sudo)
  else
    echo "ERROR: Must run as root or have sudo installed." >&2
    exit 1
  fi
fi

if command -v dnf >/dev/null 2>&1; then
  echo "Detected DNF-based host."
  run_cmd "${SUDO[@]}" dnf -y install \
    git podman xorriso squashfs-tools erofs-utils isomd5sum python3 tar zstd \
    qemu-system-aarch64 edk2-aarch64 rpm-build createrepo_c curl
elif command -v apt-get >/dev/null 2>&1; then
  echo "Detected APT-based host."
  run_cmd "${SUDO[@]}" apt-get update
  run_cmd "${SUDO[@]}" apt-get install -y \
    git podman xorriso squashfs-tools erofs-utils isomd5sum python3 tar zstd \
    qemu-system-arm qemu-efi-aarch64 rpm createrepo-c curl
else
  echo "ERROR: Unsupported package manager (expected dnf or apt-get)." >&2
  exit 1
fi

run_cmd mkdir -p "$WORKDIR"/{src,iso,out,cache/cargo}

if [ "$ARCH" = "aarch64" ] && [ -e /dev/kvm ] && [ -r /dev/kvm ] && [ -w /dev/kvm ]; then
  echo "KVM acceleration: AVAILABLE (/dev/kvm, native aarch64)"
else
  echo "KVM acceleration: UNAVAILABLE for aarch64 (QEMU will fall back to TCG software emulation)"
fi

FEDORA_IMAGE="registry.fedoraproject.org/fedora:${FEDORA_VER}"
run_cmd podman pull --arch arm64 "$FEDORA_IMAGE"

cat <<EOF

Bootstrap complete. Next steps on this ARM64 host:

1. Clone or pull Blaze-SolarEvolution:
   git clone https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution.git "$WORKDIR/src/BlazeFedora"

2. Native Fedora ${FEDORA_VER} aarch64 Rust build (inside container):
   podman run --rm --arch arm64 \\
     -v "$WORKDIR/src/BlazeFedora:/src:Z" \\
     -v "$WORKDIR/cache/cargo:/root/.cargo:Z" \\
     -w /src/solarui \\
     "$FEDORA_IMAGE" \\
     bash -lc 'dnf -y -q install rust cargo gcc pkgconf-pkg-config gtk4-devel gdk-pixbuf2-devel cairo-devel cairo-gobject-devel pango-devel libxcrypt-devel && cargo build --release --workspace'

3. Boot any aarch64 ISO with auto-detected KVM/TCG + UEFI:
   "$WORKDIR/src/BlazeFedora/scripts/test-arm64-qemu.sh" --iso "$WORKDIR/iso/Fedora-Workstation-Live-${FEDORA_VER}.aarch64.iso" --ram 4096 --cpus 4 --headless
EOF
