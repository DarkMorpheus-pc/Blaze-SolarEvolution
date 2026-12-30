#!/usr/bin/env bash
# Stage a clean, x86_64-ELF-free BlazeOS aarch64 overlay tree from the shared
# tracked `blazeos_custom_apps/` overlay + native aarch64 compiled artifacts.
#
# Never mutates `blazeos_custom_apps/` in place. Fails closed if any supplied
# native binary has ELF64 LE e_machine != 183 (EM_AARCH64), if `--out` overlaps
# `--src` / `/` / `$HOME` / repo root, or if any foreign-arch ELF remains.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SRC_OVERLAY="$REPO_ROOT/blazeos_custom_apps"
OUT_OVERLAY="$REPO_ROOT/work_f45_stable_aarch64/overlay"
SOLARUI_BINS=""
NIRI_BIN=""
SHELLS_DIR=""
EXTRA_ROOTS=()

usage() {
  cat <<'EOF'
Usage: scripts/stage-arm64-overlay.sh [OPTIONS]
  --src <DIR>            Source shared overlay (default: blazeos_custom_apps)
  --out <DIR>            Destination staged aarch64 overlay (default: work_f45_stable_aarch64/overlay)
  --solarui-bins <DIR>   Directory containing native aarch64 solarui release binaries
  --niri-bin <FILE>      Path to native aarch64 niri compositor binary
  --shells-dir <DIR>     Staged root/usr tree (or .tar/.tar.zst) with native aarch64 noctalia/caelestia/M3Shapes
  --extra-root <DIR>     Additional aarch64 root dir or .tar/.tar.zst (e.g. blaze-house/motion/studio); repeatable
  -h, --help             Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --src)
      [[ $# -ge 2 ]] || { echo "ERROR: --src requires a directory" >&2; exit 2; }
      SRC_OVERLAY="$2"; shift 2 ;;
    --src=*)
      SRC_OVERLAY="${1#*=}"; shift ;;
    --out)
      [[ $# -ge 2 ]] || { echo "ERROR: --out requires a directory" >&2; exit 2; }
      OUT_OVERLAY="$2"; shift 2 ;;
    --out=*)
      OUT_OVERLAY="${1#*=}"; shift ;;
    --solarui-bins)
      [[ $# -ge 2 ]] || { echo "ERROR: --solarui-bins requires a directory" >&2; exit 2; }
      SOLARUI_BINS="$2"; shift 2 ;;
    --solarui-bins=*)
      SOLARUI_BINS="${1#*=}"; shift ;;
    --niri-bin)
      [[ $# -ge 2 ]] || { echo "ERROR: --niri-bin requires a file" >&2; exit 2; }
      NIRI_BIN="$2"; shift 2 ;;
    --niri-bin=*)
      NIRI_BIN="${1#*=}"; shift ;;
    --shells-dir)
      [[ $# -ge 2 ]] || { echo "ERROR: --shells-dir requires a directory or archive" >&2; exit 2; }
      SHELLS_DIR="$2"; shift 2 ;;
    --shells-dir=*)
      SHELLS_DIR="${1#*=}"; shift ;;
    --extra-root)
      [[ $# -ge 2 ]] || { echo "ERROR: --extra-root requires a directory" >&2; exit 2; }
      EXTRA_ROOTS+=("$2"); shift 2 ;;
    --extra-root=*)
      EXTRA_ROOTS+=("${1#*=}"); shift ;;
    -h|--help)
      usage; exit 0 ;;
    *)
      echo "ERROR: Unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
done

[[ -d "$SRC_OVERLAY" ]] || { echo "ERROR: Source overlay not found: $SRC_OVERLAY" >&2; exit 1; }

SRC_REAL="$(realpath "$SRC_OVERLAY")"
OUT_REAL="$(realpath -m "$OUT_OVERLAY")"
REPO_REAL="$(realpath "$REPO_ROOT")"
HOME_REAL="$(realpath -m "${HOME:-/nonexistent}")"

if [[ -z "$OUT_REAL" \
   || "$OUT_REAL" == "/" \
   || "$OUT_REAL" == "$SRC_REAL" \
   || "$OUT_REAL" == "$REPO_REAL" \
   || "$OUT_REAL" == "$HOME_REAL" \
   || "$OUT_REAL" == "$SRC_REAL/"* \
   || "$SRC_REAL" == "$OUT_REAL/"* ]]; then
  echo "ERROR: Refusing unsafe destination overlay path: $OUT_REAL (must not equal or overlap src/repo/home/root)" >&2
  exit 1
fi
OUT_OVERLAY="$OUT_REAL"
SRC_OVERLAY="$SRC_REAL"

UNPACK_TMPS=()
UNPACK_RESULT=""
cleanup() {
  for d in "${UNPACK_TMPS[@]}"; do
    if [[ -n "$d" && -d "$d" ]]; then
      rm -rf "$d"
    fi
  done
}
trap cleanup EXIT

unpack_if_archive() {
  local path="$1"
  local flag_name="$2"
  if [[ -n "$path" && -f "$path" ]]; then
    local tmp_dir
    tmp_dir="$(mktemp -d)"
    UNPACK_TMPS+=("$tmp_dir")
    case "$path" in
      *.tar.zst|*.tzst) tar --zstd -xf "$path" -C "$tmp_dir" ;;
      *.tar.gz|*.tgz) tar -xzf "$path" -C "$tmp_dir" ;;
      *.tar) tar -xf "$path" -C "$tmp_dir" ;;
      *) echo "ERROR: Unsupported $flag_name archive format: $path" >&2; exit 2 ;;
    esac
    UNPACK_RESULT="$tmp_dir"
  else
    UNPACK_RESULT="$path"
  fi
}

unpack_if_archive "$SHELLS_DIR" "--shells-dir"
SHELLS_DIR="$UNPACK_RESULT"
RESOLVED_EXTRA_ROOTS=()
for extra in "${EXTRA_ROOTS[@]}"; do
  unpack_if_archive "$extra" "--extra-root"
  RESOLVED_EXTRA_ROOTS+=("$UNPACK_RESULT")
done
EXTRA_ROOTS=("${RESOLVED_EXTRA_ROOTS[@]}")

echo "==> Staging BlazeOS aarch64 overlay: $SRC_OVERLAY -> $OUT_OVERLAY"
mkdir -p "$(dirname "$OUT_OVERLAY")"
rm -rf "$OUT_OVERLAY"
mkdir -p "$OUT_OVERLAY"
cp -a --no-preserve=ownership "$SRC_OVERLAY/." "$OUT_OVERLAY/"

# Drop x86_64-only Electron bundle, x86_64 plymouth plugin, and legacy x86_64 quickshell wrapper
# so native Fedora 45 aarch64 packages (`quickshell`, `plymouth-plugin-script`) own them cleanly.
rm -rf "$OUT_OVERLAY/opt/FireHub"
rm -f "$OUT_OVERLAY/usr/lib64/plymouth/script.so" \
      "$OUT_OVERLAY/usr/bin/quickshell" \
      "$OUT_OVERLAY/usr/bin/quickshell.bin" \
      "$OUT_OVERLAY/usr/bin/qs"

# Ensure ARM64 SCMI CPU frequency driver auto-loads on Snapdragon X1E/X1P and ACPI/DT SoCs
mkdir -p "$OUT_OVERLAY/etc/modules-load.d"
cat > "$OUT_OVERLAY/etc/modules-load.d/blazeos-arm64-cpufreq.conf" <<'EOF'
# BlazeOS ARM64 CPU frequency scaling (Qualcomm Snapdragon X Elite/Plus, SCMI SoCs)
scmi-cpufreq
EOF
chmod 0644 "$OUT_OVERLAY/etc/modules-load.d/blazeos-arm64-cpufreq.conf"

python3 - "$OUT_OVERLAY" "$SOLARUI_BINS" "$NIRI_BIN" "$SHELLS_DIR" "${EXTRA_ROOTS[@]}" <<'PY'
import json
import os
import shutil
import struct
import sys
from pathlib import Path

out_root = Path(sys.argv[1]).resolve()
solarui_bins = sys.argv[2]
niri_bin = sys.argv[3]
shells_dir = sys.argv[4]
extra_roots = sys.argv[5:]

EM_AARCH64 = 183
ELFCLASS64 = 2
ELFDATA2LSB = 1

SKIP_ROOT_FILES = frozenset({"SHA256SUMS", ".blaze-arm64-stage-manifest.json"})


def read_elf_info(path: Path):
    """Return `(ei_class, ei_data, e_machine)` if regular file starts with ELF magic, else None."""
    if path.is_symlink() or not path.is_file():
        return None
    try:
        with path.open("rb") as f:
            hdr = f.read(20)
    except OSError:
        return None
    if len(hdr) < 20 or hdr[:4] != b"\x7fELF":
        return None
    ei_class = hdr[4]
    ei_data = hdr[5]
    endian = "<" if ei_data == ELFDATA2LSB else ">"
    e_machine = struct.unpack(endian + "H", hdr[18:20])[0]
    return (ei_class, ei_data, e_machine)


def is_valid_aarch64_elf(info) -> bool:
    return info == (ELFCLASS64, ELFDATA2LSB, EM_AARCH64)


def verify_aarch64_elf(path: Path, label: str) -> None:
    info = read_elf_info(path)
    if not is_valid_aarch64_elf(info):
        sys.exit(
            f"FATAL: {label} ({path}) is not an ELF64 LE aarch64 binary "
            f"(detected={info}, expected={(ELFCLASS64, ELFDATA2LSB, EM_AARCH64)})"
        )


def install_checked_bin(src: Path, dst: Path, mode: int = 0o755) -> None:
    verify_aarch64_elf(src, src.name)
    dst.parent.mkdir(parents=True, exist_ok=True)
    if dst.is_symlink() or dst.exists():
        dst.unlink()
    shutil.copy2(src, dst)
    os.chmod(dst, mode)


def ensure_symlink(link_path: Path, target: str) -> None:
    link_path.parent.mkdir(parents=True, exist_ok=True)
    if link_path.is_symlink() or link_path.exists():
        link_path.unlink()
    os.symlink(target, link_path)


# 1. Purge all non-aarch64 ELF files inherited from the shared x86_64 overlay
purged_foreign = []
for dirpath, _, filenames in os.walk(out_root, followlinks=False):
    for fn in filenames:
        p = Path(dirpath) / fn
        info = read_elf_info(p)
        if info is not None and not is_valid_aarch64_elf(info):
            rel = str(p.relative_to(out_root))
            p.unlink()
            purged_foreign.append({"path": rel, "elf": list(info)})

installed_native = []

# 2. Overlay native aarch64 solarui workspace binaries (if provided)
SOLARUI_DEST_MAP = {
    "solar-shell": "usr/bin/solar-shell",
    "solar-session": "usr/bin/solar-session",
    "solar-core": "usr/bin/solar-core",
    "blaze-firebond": "usr/bin/blaze-firebond",
    "portadora": "usr/bin/portadora",
    "bsm": "usr/bin/bsm",
    "bsmd": "usr/bin/bsmd",
    "bsmlaunch": "usr/bin/bsmlaunch",
    "blaze-freeze-guard": "usr/bin/blaze-freeze-guard",
    "blaze-kernel-pin": "usr/bin/blaze-kernel-pin",
    "blaze-bootctl": "usr/bin/blaze-bootctl",
    "blaze-gen": "usr/bin/blaze-gen",
    "blaze-layout": "usr/bin/blaze-layout",
    "blaze-config-migrate": "usr/bin/blaze-config-migrate",
    "blaze-doctor": "usr/bin/blaze-doctor",
    "blaze-recovery": "usr/bin/blaze-recovery",
    "blaze-sentinel": "usr/bin/blaze-sentinel",
    "akrepd": "usr/bin/akrepd",
    "akrep-privd": "usr/bin/akrep-privd",
    "akrep-ui": "usr/bin/akrep-ui",
    "blaze-anaconda-webui": "usr/libexec/blaze-anaconda-webui",
    "blaze-portadora-webui": "usr/libexec/blaze-portadora-webui",
    "blaze-bsm-webui": "usr/libexec/blaze-bsm-webui",
}

SOLAR_SHELL_MULTICALL_SYMLINKS = (
    "usr/bin/blaze-ai-motion",
    "usr/bin/blaze-firebond-gui",
    "usr/bin/blaze-gamezone",
    "usr/bin/blaze-installer",
    "usr/bin/blaze-bsm",
    "usr/bin/blaze-bsm-fullscreen",
    "usr/bin/bsm-compositor",
    "usr/bin/solar-omnibar",
)

if solarui_bins:
    sb_dir = Path(solarui_bins)
    if not sb_dir.is_dir():
        sys.exit(f"ERROR: --solarui-bins directory not found: {sb_dir}")
    for name, rel_dst in SOLARUI_DEST_MAP.items():
        cand = sb_dir / name
        if cand.is_file():
            install_checked_bin(cand, out_root / rel_dst, 0o755)
            installed_native.append(rel_dst)
    # solar-settings shares solar-shell binary; recreate all multi-call symlinks cleanly
    if (sb_dir / "solar-shell").is_file():
        install_checked_bin(sb_dir / "solar-shell", out_root / "usr/bin/solar-settings", 0o755)
        installed_native.append("usr/bin/solar-settings")
        for rel_link in SOLAR_SHELL_MULTICALL_SYMLINKS:
            ensure_symlink(out_root / rel_link, "solar-shell")

# 3. Overlay native aarch64 niri compositor binary (if provided)
if niri_bin:
    nb = Path(niri_bin)
    if not nb.is_file():
        sys.exit(f"ERROR: --niri-bin not found: {nb}")
    install_checked_bin(nb, out_root / "usr/bin/niri", 0o755)
    installed_native.append("usr/bin/niri")

# 4. Merge staged native shells root & any extra aarch64 overlay roots
def merge_overlay_root(src_dir: Path, label: str) -> None:
    if not src_dir.is_dir():
        sys.exit(f"ERROR: {label} directory not found: {src_dir}")
    for dirpath, _, filenames in os.walk(src_dir, followlinks=False):
        rel_dir = Path(dirpath).relative_to(src_dir)
        dst_dir = out_root / rel_dir
        dst_dir.mkdir(parents=True, exist_ok=True)
        for fn in filenames:
            if rel_dir == Path(".") and fn in SKIP_ROOT_FILES:
                continue
            src_f = Path(dirpath) / fn
            dst_f = dst_dir / fn
            if src_f.is_symlink():
                target = os.readlink(src_f)
                ensure_symlink(dst_f, target)
                continue
            info = read_elf_info(src_f)
            if info is not None:
                if not is_valid_aarch64_elf(info):
                    sys.exit(
                        f"FATAL: foreign-arch ELF in {label}: {src_f} "
                        f"(detected={info}, expected={(ELFCLASS64, ELFDATA2LSB, EM_AARCH64)})"
                    )
                installed_native.append(str(rel_dir / fn))
            if dst_f.is_symlink() or dst_f.exists():
                dst_f.unlink()
            shutil.copy2(src_f, dst_f)

if shells_dir:
    merge_overlay_root(Path(shells_dir), "--shells-dir")
for extra in extra_roots:
    if extra:
        merge_overlay_root(Path(extra), "--extra-root")

# 5. Recreate Caelestia & libcava compatibility symlinks required by solarui-caelestia.spec
caelestia_lib_dir = out_root / "usr/lib64/quickshell/qml/Caelestia/lib"
if caelestia_lib_dir.is_dir():
    for so_file in sorted(caelestia_lib_dir.glob("libcaelestia-*.so")):
        if so_file.is_file() and not so_file.is_symlink():
            ensure_symlink(
                out_root / "usr/lib64/quickshell" / so_file.name,
                f"qml/Caelestia/lib/{so_file.name}",
            )
    if (caelestia_lib_dir / "libcaelestia-i18n.so").is_file():
        ensure_symlink(
            out_root / "usr/lib64/libcaelestia-i18n.so",
            "quickshell/qml/Caelestia/lib/libcaelestia-i18n.so",
        )
libcava_real = out_root / "usr/lib64/quickshell/libcava.so.1.0.0"
if libcava_real.is_file() and not libcava_real.is_symlink():
    ensure_symlink(out_root / "usr/lib64/quickshell/libcava.so.1", "libcava.so.1.0.0")

# 5b. Prune dangling relative symlinks left behind under usr/lib64 and usr/lib
# after purging foreign x86_64 shared objects (e.g. libqalculate.so.23 -> *.x86_64,
# bundled Qt 6.11 libQt6*.so* symlinks) so they never clobber native Fedora aarch64 libs.
# Strictly confine resolution inside out_root using lexists so host paths are never probed
# and valid relative -> absolute guest symlinks survive intact.
pruned_dangling_libs = 0
out_root_str = str(out_root.resolve())
for lib_sub in ("usr/lib64", "usr/lib"):
    lib_root = out_root / lib_sub
    if not lib_root.is_dir():
        continue
    while True:
        removed_pass = 0
        for dirpath, _, filenames in os.walk(lib_root, followlinks=False):
            for fn in filenames:
                p = Path(dirpath) / fn
                if not p.is_symlink():
                    continue
                tgt = os.readlink(p)
                if tgt.startswith("/"):
                    continue
                resolved = os.path.normpath(os.path.join(dirpath, tgt))
                in_root = os.path.commonpath([out_root_str, resolved]) == out_root_str
                if (not in_root) or (not os.path.lexists(resolved)):
                    p.unlink()
                    removed_pass += 1
                    pruned_dangling_libs += 1
        if removed_pass == 0:
            break

# 6. Final fail-closed audit: ZERO non-aarch64 ELFs may remain anywhere in out_root
remaining_foreign = []
aarch64_elfs = []
for dirpath, _, filenames in os.walk(out_root, followlinks=False):
    for fn in filenames:
        p = Path(dirpath) / fn
        info = read_elf_info(p)
        if info is None:
            continue
        rel = str(p.relative_to(out_root))
        if is_valid_aarch64_elf(info):
            aarch64_elfs.append(rel)
        else:
            remaining_foreign.append({"path": rel, "elf": list(info)})

if remaining_foreign:
    sys.exit(f"FATAL: foreign ELF binaries remain in staged aarch64 overlay: {remaining_foreign[:10]}")

manifest = {
    "arch": "aarch64",
    "purged_foreign_elf_count": len(purged_foreign),
    "pruned_dangling_lib_symlinks": pruned_dangling_libs,
    "installed_native_elf_count": len(set(installed_native)),
    "total_aarch64_elf_count": len(aarch64_elfs),
    "aarch64_elfs": sorted(aarch64_elfs),
}
manifest_path = out_root / ".blaze-arm64-stage-manifest.json"
manifest_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
print(
    f"ARM64_OVERLAY_STAGED purged_foreign={len(purged_foreign)} "
    f"pruned_dangling_libs={pruned_dangling_libs} "
    f"installed_native={len(set(installed_native))} total_aarch64={len(aarch64_elfs)}"
)
PY
