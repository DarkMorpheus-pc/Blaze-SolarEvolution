#!/usr/bin/env bash
set -euo pipefail

# Boot an aarch64 UEFI ISO or QCOW2 disk in QEMU with isolated EFI vars.
# Uses KVM automatically on native aarch64 hosts with /dev/kvm, otherwise TCG.

ISO_PATH=""
DISK_PATH=""
CREATE_DISK_SIZE=""
RAM_MIB=4096
CPUS=2
SERIAL_LOG=""
HEADLESS=0
DRY_RUN=0
USE_RAMFB=0
UEFI_CODE="${BLAZE_AA64_EFI_CODE:-}"
UEFI_VARS="${BLAZE_AA64_EFI_VARS:-}"

usage() {
  cat <<EOF
Usage: $(basename "$0") (--iso <file> | --disk <file>) [options]

Options:
  --iso <path>           Boot aarch64 Live/Installer ISO via UEFI
  --disk <path>          Attach QCOW2 disk image (boot target or install target)
  --create-disk <size>   Create --disk as QCOW2 if missing (e.g. 32G or 64G)
  --ram <MiB>            Guest RAM in MiB (default: $RAM_MIB)
  --cpus <n>             Guest vCPU count (default: $CPUS)
  --serial-log <path>    Write guest serial console output to file
  --headless             Run without graphical window (-display none)
  --ramfb                Use ramfb instead of virtio-gpu-pci (debug early UEFI)
  --efi-code <path>      Override aarch64 UEFI firmware code image
  --efi-vars <path>      Override aarch64 UEFI vars template image
  --dry-run              Validate inputs and print QEMU command without launching
  -h, --help             Show this help text
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --iso)
      ISO_PATH="${2:?missing value for --iso}"
      shift 2
      ;;
    --disk)
      DISK_PATH="${2:?missing value for --disk}"
      shift 2
      ;;
    --create-disk)
      CREATE_DISK_SIZE="${2:?missing value for --create-disk}"
      shift 2
      ;;
    --ram)
      RAM_MIB="${2:?missing value for --ram}"
      shift 2
      ;;
    --cpus)
      CPUS="${2:?missing value for --cpus}"
      shift 2
      ;;
    --serial-log)
      SERIAL_LOG="${2:?missing value for --serial-log}"
      shift 2
      ;;
    --headless)
      HEADLESS=1
      shift
      ;;
    --ramfb)
      USE_RAMFB=1
      shift
      ;;
    --efi-code)
      UEFI_CODE="${2:?missing value for --efi-code}"
      shift 2
      ;;
    --efi-vars)
      UEFI_VARS="${2:?missing value for --efi-vars}"
      shift 2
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

if [ -z "$ISO_PATH" ] && [ -z "$DISK_PATH" ]; then
  echo "ERROR: Specify --iso <path> and/or --disk <path>." >&2
  usage >&2
  exit 1
fi

if ! command -v qemu-system-aarch64 >/dev/null 2>&1; then
  echo "ERROR: qemu-system-aarch64 not found. Install qemu-system-aarch64 (Fedora) or qemu-system-arm (Debian/Ubuntu)." >&2
  exit 1
fi

if [ -n "$ISO_PATH" ] && [ ! -f "$ISO_PATH" ] && [ "$DRY_RUN" -ne 1 ]; then
  echo "ERROR: ISO not found: $ISO_PATH" >&2
  exit 1
fi

if [ -n "$DISK_PATH" ] && [ ! -f "$DISK_PATH" ]; then
  if [ -n "$CREATE_DISK_SIZE" ]; then
    if [ "$DRY_RUN" -eq 1 ]; then
      echo "[dry-run] qemu-img create -f qcow2 '$DISK_PATH' '$CREATE_DISK_SIZE'"
    else
      command -v qemu-img >/dev/null 2>&1 || { echo "ERROR: qemu-img not found." >&2; exit 1; }
      qemu-img create -f qcow2 "$DISK_PATH" "$CREATE_DISK_SIZE"
    fi
  elif [ "$DRY_RUN" -ne 1 ]; then
    echo "ERROR: Disk not found: $DISK_PATH (pass --create-disk <size> to create it)" >&2
    exit 1
  fi
fi

# Auto-detect 64 MiB raw pflash images first (required by QEMU virt pflash).
# Fall back to stateless -bios QEMU_EFI.fd if only .fd files are present.
EFI_MODE="pflash"
if [ -z "$UEFI_CODE" ]; then
  if [ -f /usr/share/edk2/aarch64/QEMU_EFI-pflash.raw ] && [ -f /usr/share/edk2/aarch64/vars-template-pflash.raw ]; then
    UEFI_CODE="/usr/share/edk2/aarch64/QEMU_EFI-pflash.raw"
    UEFI_VARS="${UEFI_VARS:-/usr/share/edk2/aarch64/vars-template-pflash.raw}"
  elif [ -f /usr/share/AAVMF/AAVMF_CODE.fd ] && [ -f /usr/share/AAVMF/AAVMF_VARS.fd ]; then
    UEFI_CODE="/usr/share/AAVMF/AAVMF_CODE.fd"
    UEFI_VARS="${UEFI_VARS:-/usr/share/AAVMF/AAVMF_VARS.fd}"
  elif [ -f /usr/share/qemu-efi-aarch64/QEMU_EFI.fd ]; then
    UEFI_CODE="/usr/share/qemu-efi-aarch64/QEMU_EFI.fd"
    EFI_MODE="bios"
  elif [ -f /usr/share/edk2/aarch64/QEMU_EFI.fd ]; then
    UEFI_CODE="/usr/share/edk2/aarch64/QEMU_EFI.fd"
    EFI_MODE="bios"
  else
    echo "ERROR: Could not locate aarch64 UEFI firmware. Install edk2-aarch64 (Fedora) or qemu-efi-aarch64 (Debian/Ubuntu), or pass --efi-code." >&2
    exit 1
  fi
elif [ -z "$UEFI_VARS" ]; then
  EFI_MODE="bios"
fi

if [ ! -f "$UEFI_CODE" ]; then
  echo "ERROR: UEFI code firmware missing: $UEFI_CODE" >&2
  exit 1
fi
if [ "$EFI_MODE" = "pflash" ] && [ ! -f "$UEFI_VARS" ]; then
  echo "ERROR: UEFI vars template missing: $UEFI_VARS" >&2
  exit 1
fi

RUN_DIR="$(mktemp -d "${TMPDIR:-/tmp}/blaze-arm64-qemu.XXXXXX")"
cleanup() {
  rm -rf "$RUN_DIR"
}
trap cleanup EXIT

HOST_ARCH="$(uname -m)"
if [ "$HOST_ARCH" = "aarch64" ] && [ -e /dev/kvm ] && [ -r /dev/kvm ] && [ -w /dev/kvm ]; then
  ACCEL_ARGS=(-accel kvm -cpu host)
  MODE_LABEL="kvm-native"
else
  ACCEL_ARGS=(-accel tcg,thread=multi -cpu max)
  MODE_LABEL="tcg-emulated"
fi

CMD=(
  qemu-system-aarch64
  -name "blaze-arm64-${MODE_LABEL}"
  -machine virt,gic-version=max
  "${ACCEL_ARGS[@]}"
  -smp "$CPUS"
  -m "$RAM_MIB"
)

if [ "$EFI_MODE" = "pflash" ]; then
  VARS_COPY="$RUN_DIR/efi-vars.raw"
  if [ "$DRY_RUN" -ne 1 ]; then
    cp -- "$UEFI_VARS" "$VARS_COPY"
  fi
  CMD+=(
    -drive "if=pflash,format=raw,readonly=on,file=$UEFI_CODE"
    -drive "if=pflash,format=raw,file=$VARS_COPY"
  )
else
  CMD+=(-bios "$UEFI_CODE")
fi

CMD+=(
  -device qemu-xhci
  -device usb-kbd
  -device usb-tablet
  -netdev user,id=net0
  -device virtio-net-pci,netdev=net0
  -rtc base=utc
)

if [ "$HEADLESS" -eq 1 ]; then
  CMD+=(-display none)
else
  if [ "$USE_RAMFB" -eq 1 ]; then
    CMD+=(-device ramfb)
  else
    CMD+=(-device virtio-gpu-pci)
  fi
fi

if [ -n "$SERIAL_LOG" ]; then
  mkdir -p "$(dirname "$SERIAL_LOG")"
  CMD+=(-serial "file:$SERIAL_LOG")
elif [ "$HEADLESS" -eq 1 ]; then
  CMD+=(-serial mon:stdio)
else
  CMD+=(-serial "file:$RUN_DIR/serial.log")
fi

if [ -n "$DISK_PATH" ]; then
  CMD+=(-drive "if=virtio,format=qcow2,file=$DISK_PATH")
fi

if [ -n "$ISO_PATH" ]; then
  CMD+=(
    -device virtio-scsi-pci,id=scsi0
    -drive "if=none,id=cd0,media=cdrom,readonly=on,file=$ISO_PATH"
    -device scsi-cd,bus=scsi0.0,drive=cd0,bootindex=1
  )
fi

echo "Blaze ARM64 QEMU mode=$MODE_LABEL efi=$EFI_MODE code=$UEFI_CODE ram=${RAM_MIB}MiB cpus=$CPUS"
if [ "$DRY_RUN" -eq 1 ]; then
  printf '[dry-run]'
  printf ' %q' "${CMD[@]}"
  printf '\n'
  exit 0
fi

"${CMD[@]}"
