#!/usr/bin/env bash
# Prepare `work_f45_stable_aarch64/` from an official Fedora 45 Workstation Live
# aarch64 ISO: extracts base rootfs, stock aarch64 initrd, brands GRUB config
# preserving the base ISO's exact `/boot/0x...` search marker, installs native
# aarch64 plymouth-plugin-script if absent, and optionally patches the initrd.
set -euo pipefail
export PATH="${HOME}/bin:${HOME}/.local/bin:/usr/local/bin:/usr/local/sbin:$PATH"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BASE_ISO="${BASE_ISO:-$REPO_ROOT/f45_base/Fedora-Workstation-Live-45-1.4.aarch64.iso}"
WORK="${WORK:-$REPO_ROOT/work_f45_stable_aarch64}"
OVERLAY_ARG="${BLAZEOS_OVERLAY:-}"
SKIP_ROOTFS=0
SKIP_INITRD=0
SKIP_PLYMOUTH_INSTALL=0

usage() {
  cat <<'EOF'
Usage: scripts/prepare-arm64-base.sh [OPTIONS]
  --base-iso <FILE>       Fedora 45 Workstation Live aarch64 ISO
  --work <DIR>            Working directory (default: work_f45_stable_aarch64)
  --overlay <DIR>         Staged aarch64 overlay for initrd patching (default: <work>/overlay)
  --skip-rootfs           Keep existing <work>/rootfs if already extracted
  --skip-initrd           Skip scripts/patch_f45_initrd.sh (extract rootfs/initrd/grub only)
  --skip-plymouth-install Do not invoke dnf5 to install plymouth-plugin-script into base rootfs
  -h, --help              Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --base-iso)
      [[ $# -ge 2 ]] || { echo "ERROR: --base-iso requires a file" >&2; exit 2; }
      BASE_ISO="$2"; shift 2 ;;
    --base-iso=*)
      BASE_ISO="${1#*=}"; shift ;;
    --work)
      [[ $# -ge 2 ]] || { echo "ERROR: --work requires a directory" >&2; exit 2; }
      WORK="$2"; shift 2 ;;
    --work=*)
      WORK="${1#*=}"; shift ;;
    --overlay)
      [[ $# -ge 2 ]] || { echo "ERROR: --overlay requires a directory" >&2; exit 2; }
      OVERLAY_ARG="$2"; shift 2 ;;
    --overlay=*)
      OVERLAY_ARG="${1#*=}"; shift ;;
    --skip-rootfs)
      SKIP_ROOTFS=1; shift ;;
    --skip-initrd)
      SKIP_INITRD=1; shift ;;
    --skip-plymouth-install)
      SKIP_PLYMOUTH_INSTALL=1; shift ;;
    -h|--help)
      usage; exit 0 ;;
    *)
      echo "ERROR: Unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
done

OVERLAY="${OVERLAY_ARG:-$WORK/overlay}"

WORK_REAL="$(realpath -m "$WORK")"
REPO_REAL="$(realpath "$REPO_ROOT")"
HOME_REAL="$(realpath -m "${HOME:-/nonexistent}")"
SRC_OVERLAY_REAL="$(realpath -m "$REPO_ROOT/blazeos_custom_apps")"

if [[ -z "$WORK_REAL" \
   || "$WORK_REAL" == "/" \
   || "$WORK_REAL" == "$REPO_REAL" \
   || "$WORK_REAL" == "$HOME_REAL" \
   || "$WORK_REAL" == "$SRC_OVERLAY_REAL" \
   || "$REPO_REAL" == "$WORK_REAL/"* \
   || "$SRC_OVERLAY_REAL" == "$WORK_REAL/"* \
   || "$WORK_REAL" == "$SRC_OVERLAY_REAL/"* ]]; then
  echo "ERROR: Refusing unsafe --work path: $WORK_REAL" >&2
  exit 1
fi

[[ -f "$BASE_ISO" ]] || { echo "ERROR: Base aarch64 ISO not found: $BASE_ISO" >&2; exit 1; }

TMP_PLY=""
cleanup_tmp_ply() {
  if [[ -n "$TMP_PLY" && -d "$TMP_PLY" ]]; then
    rm -rf "$TMP_PLY"
  fi
}
trap cleanup_tmp_ply EXIT

extract_iso_file() {
  local iso_file="$1"
  local rel_path="$2"
  local dst_file="$3"
  mkdir -p "$(dirname "$dst_file")"
  rm -f "$dst_file"
  if command -v 7z >/dev/null 2>&1; then
    7z e -so "$iso_file" "$rel_path" > "$dst_file"
  elif command -v bsdtar >/dev/null 2>&1; then
    bsdtar -xOf "$iso_file" "$rel_path" > "$dst_file"
  elif command -v xorriso >/dev/null 2>&1; then
    xorriso -osirrox on -indev "$iso_file" -extract "/$rel_path" "$dst_file" >/dev/null
  else
    echo "ERROR: Need 7z, bsdtar, or xorriso to extract files from $iso_file" >&2
    exit 1
  fi
  test -s "$dst_file" || { echo "ERROR: Extracted empty file for $rel_path from $iso_file" >&2; exit 1; }
}

mkdir -p "$WORK/initrd_orig" "$WORK/initrd_work" "$WORK/iso_mods/boot/grub2" "$WORK/LiveOS"

echo "==> [1/4] Extracting stock aarch64 initrd and grub.cfg from $(basename "$BASE_ISO")..."
extract_iso_file "$BASE_ISO" "boot/aarch64/loader/initrd" "$WORK/initrd_orig/initrd"
RAW_GRUB="$WORK/iso_mods/boot/grub2/grub.cfg.stock"
extract_iso_file "$BASE_ISO" "boot/grub2/grub.cfg" "$RAW_GRUB"

echo "==> [2/4] Generating Blaze SolarEvolution 5 aarch64 GRUB config (preserving base search marker)..."
python3 - "$RAW_GRUB" "$WORK/iso_mods/boot/grub2/grub.cfg" <<'PYGRUB'
import re, sys

stock_path, out_path = sys.argv[1], sys.argv[2]
stock = open(stock_path, encoding="utf-8", errors="replace").read()
m = re.search(r"^\s*(search\s+[^\n]+)$", stock, re.MULTILINE)
if not m:
    sys.exit(f"FATAL: could not find 'search ...' directive in stock grub.cfg ({stock_path})")
search_line = m.group(1).strip()

grub_cfg = f"""# Blaze SolarEvolution 5 (aarch64 UEFI Live Media)

set default="0"

function load_video {{
\tinsmod efi_gop
\tinsmod all_video
}}

set basicgfx="nomodeset"

load_video
set gfxpayload=keep
insmod gzio
insmod part_gpt
insmod ext2

terminal_input console
terminal_output console

set timeout=10
set timeout_style=menu

{search_line}

menuentry "Start Blaze SolarEvolution 5 (ARM64)" --class fedora --class gnu-linux --class gnu --class os {{
\tlinux ($root)/boot/aarch64/loader/linux quiet rhgb root=live:CDLABEL=Blaze-SE-5 rd.live.image audit_backlog_limit=8192
\tinitrd ($root)/boot/aarch64/loader/initrd
}}
menuentry "Blaze Emergency Recovery Protocol (BERP)" --class recovery --class tool {{
\tlinux ($root)/boot/aarch64/loader/linux quiet rhgb root=live:CDLABEL=Blaze-SE-5 rd.live.image audit_backlog_limit=8192 console=tty1 systemd.unit=blaze-recovery.target
\tinitrd ($root)/boot/aarch64/loader/initrd
}}
menuentry "BlazeOS Recovery Environment (BERE Graphical)" --class recovery --class tool {{
\tlinux ($root)/boot/aarch64/loader/linux quiet rhgb root=live:CDLABEL=Blaze-SE-5 rd.live.image audit_backlog_limit=8192 systemd.unit=blaze-recovery-gui.target
\tinitrd ($root)/boot/aarch64/loader/initrd
}}
menuentry "Test this media & start Blaze SolarEvolution 5 (ARM64)" --class fedora --class gnu-linux --class gnu --class os {{
\tlinux ($root)/boot/aarch64/loader/linux quiet rhgb root=live:CDLABEL=Blaze-SE-5 rd.live.image audit_backlog_limit=8192 rd.live.check
\tinitrd ($root)/boot/aarch64/loader/initrd
}}
submenu "Troubleshooting -->" {{
\tmenuentry "Start Blaze SolarEvolution 5 (ARM64) in basic graphics mode" --class fedora --class gnu-linux --class gnu --class os {{
\t\tlinux ($root)/boot/aarch64/loader/linux quiet rhgb root=live:CDLABEL=Blaze-SE-5 rd.live.image audit_backlog_limit=8192 ${{basicgfx}}
\t\tinitrd ($root)/boot/aarch64/loader/initrd
\t}}
\tmenuentry "Start Blaze SolarEvolution 5 (ARM64 Snapdragon / clk_ignore_unused)" --class fedora --class gnu-linux --class gnu --class os {{
\t\tlinux ($root)/boot/aarch64/loader/linux quiet rhgb root=live:CDLABEL=Blaze-SE-5 rd.live.image audit_backlog_limit=8192 clk_ignore_unused systemd.tpm2_wait=0
\t\tinitrd ($root)/boot/aarch64/loader/initrd
\t}}
}}
"""
with open(out_path, "w", encoding="utf-8") as f:
    f.write(grub_cfg)
print(f"Generated {out_path} with search directive: {search_line}")
PYGRUB
rm -f "$RAW_GRUB"

if [[ "$SKIP_ROOTFS" -eq 0 ]]; then
  echo "==> [3/4] Extracting base LiveOS/squashfs.img into $WORK/rootfs..."
  STOCK_SQUASH="$WORK/LiveOS/squashfs.stock.img"
  extract_iso_file "$BASE_ISO" "LiveOS/squashfs.img" "$STOCK_SQUASH"
  rm -rf "$WORK/rootfs"
  mkdir -p "$WORK/rootfs"
  IMG_DESC="$(file -b "$STOCK_SQUASH" 2>/dev/null || true)"
  if echo "$IMG_DESC" | grep -qi "EROFS"; then
    command -v fsck.erofs >/dev/null 2>&1 || { echo "ERROR: Fedora 45 LiveOS image is EROFS but fsck.erofs was not found in PATH" >&2; exit 1; }
    echo "  -> Detected EROFS LiveOS image; extracting with fsck.erofs..."
    fsck.erofs --extract="$WORK/rootfs" --no-preserve-owner --preserve-perms --overwrite "$STOCK_SQUASH" >/dev/null
  else
    echo "  -> Detected SquashFS LiveOS image; extracting with unsquashfs..."
    UNSQ_ARGS=(-f -d "$WORK/rootfs")
    if [[ "$(id -u)" -ne 0 ]]; then
      UNSQ_ARGS+=(-no-xattrs)
    fi
    unsquashfs "${UNSQ_ARGS[@]}" "$STOCK_SQUASH" >/dev/null
  fi
  rm -f "$STOCK_SQUASH"
  # Fedora 45 LiveOS EROFS images can wrap an inner LiveOS/rootfs.img ext4 or direct rootfs
  if [[ -f "$WORK/rootfs/LiveOS/rootfs.img" && ! -f "$WORK/rootfs/usr/lib/os-release" ]]; then
    echo "ERROR: Nested LiveOS/rootfs.img detected inside $WORK/rootfs; unpack it into $WORK/rootfs first" >&2
    exit 1
  fi
  test -f "$WORK/rootfs/usr/lib/os-release"
  echo "  -> Base aarch64 rootfs extracted cleanly."
else
  [[ -d "$WORK/rootfs" ]] || { echo "ERROR: --skip-rootfs passed but $WORK/rootfs does not exist" >&2; exit 1; }
fi

if [[ "$SKIP_PLYMOUTH_INSTALL" -eq 0 && ! -f "$WORK/rootfs/usr/lib64/plymouth/script.so" ]]; then
  echo "==> Downloading, verifying OpenPGP signature, and extracting native Fedora 45 aarch64 plymouth-plugin-script..."
  TMP_PLY="$(mktemp -d)"
  dnf5 --releasever=45 --forcearch=aarch64 \
    --setopt=updates-testing.enabled=0 \
    --disablerepo=fedora-cisco-openh264 \
    download --destdir="$TMP_PLY" plymouth-plugin-script
  PLY_RPM="$(find "$TMP_PLY" -maxdepth 1 -name 'plymouth-plugin-script-*.aarch64.rpm' | head -n1)"
  test -f "$PLY_RPM"
  FEDORA_GPG_KEY=""
  for cand_key in \
    "$WORK/rootfs/usr/share/pki/rpm-gpg/RPM-GPG-KEY-fedora-45-primary" \
    "$WORK/rootfs/usr/share/pki/rpm-gpg/RPM-GPG-KEY-45-fedora" \
    "$WORK/rootfs/etc/pki/rpm-gpg/RPM-GPG-KEY-fedora-45-primary"; do
    if [[ -f "$cand_key" ]]; then
      FEDORA_GPG_KEY="$cand_key"
      break
    fi
  done
  [[ -n "$FEDORA_GPG_KEY" ]] || { echo "ERROR: Fedora 45 GPG key missing in $WORK/rootfs; refusing unverified RPM extraction" >&2; exit 1; }
  mkdir -p "$TMP_PLY/rpmdb"
  rpm --dbpath "$TMP_PLY/rpmdb" --import "$FEDORA_GPG_KEY"
  LC_ALL=C rpm --dbpath "$TMP_PLY/rpmdb" -K "$PLY_RPM" | grep -q "digests signatures OK" || {
    echo "ERROR: OpenPGP signature verification failed for downloaded $PLY_RPM" >&2
    exit 1
  }
  (cd "$TMP_PLY" && rpm2cpio "$PLY_RPM" | cpio -idmu --no-absolute-filenames --quiet ./usr/lib64/plymouth/script.so)
  file -b "$TMP_PLY/usr/lib64/plymouth/script.so" | grep -q "ARM aarch64" || {
    echo "ERROR: Downloaded plymouth script.so is not ARM aarch64" >&2
    exit 1
  }
  install -D -m 0755 "$TMP_PLY/usr/lib64/plymouth/script.so" "$WORK/rootfs/usr/lib64/plymouth/script.so"
  rm -rf "$TMP_PLY"
  TMP_PLY=""
fi

if [[ "$SKIP_INITRD" -eq 0 ]]; then
  echo "==> [4/4] Patching aarch64 initrd via scripts/patch_f45_initrd.sh..."
  [[ -d "$OVERLAY" ]] || { echo "ERROR: Staged aarch64 overlay not found: $OVERLAY (pass --overlay or --skip-initrd)" >&2; exit 1; }
  ORIG_INITRD="$WORK/initrd_orig/initrd" \
  OUT_INITRD="$WORK/initrd_work/patched_initrd" \
  OVERLAY="$OVERLAY" \
  ROOTFS_SRC="$WORK/rootfs" \
  bash "$REPO_ROOT/scripts/patch_f45_initrd.sh"
fi

echo "ARM64_BASE_PREPARED work=$WORK"
