#!/usr/bin/env bash
# Build, sign and index the Blaze RPM repository (x86_64 or aarch64).
#
#   packaging/build-rpms.sh                                        # build host-arch signed repo into packaging/out/repo
#   packaging/build-rpms.sh --arch aarch64 --overlay DIR --out DIR # build aarch64 repo from staged ARM64 overlay
#   packaging/build-rpms.sh --arch aarch64 --overlay DIR --dry-run # validate specs, overlay files, and ELF e_machine gate
#   packaging/build-rpms.sh --arch aarch64 --overlay DIR --unsigned --packages solarui,blaze-recovery
#
# Host needs: bash, tar, podman, python3 and the Blaze signing key in
#   $BLAZE_GNUPGHOME (default ~/.blaze-signing) unless --unsigned or --dry-run is set.
# Private keys never enter git.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(dirname "$HERE")"
OVERLAY="${BLAZE_OVERLAY:-$ROOT/blazeos_custom_apps}"
OUT=""
GNUPGHOME_HOST="${BLAZE_GNUPGHOME:-$HOME/.blaze-signing}"
FEDORA_IMAGE="${FEDORA_IMAGE:-registry.fedoraproject.org/fedora:45}"
KEYID="${BLAZE_KEYID:-Blaze Release}"
TARGET_ARCH="${BLAZE_ARCH:-auto}"
PACKAGES_FILTER=""
UNSIGNED=0
DRY_RUN=0

usage() {
  cat <<'EOF'
Usage: packaging/build-rpms.sh [OPTIONS]
  --arch <x86_64|aarch64|auto>  Target RPM architecture (default: host arch)
  --overlay <DIR>               Overlay root directory (default: blazeos_custom_apps)
  --out <DIR>                   Output build/repo directory (default: packaging/out or packaging/out-<arch>)
  --packages <a,b,c>            Comma-separated subset of packages from packages.json
  --unsigned                    Skip GPG signing (CI/dev build check only; never for public publish)
  --dry-run                     Validate specs, files, and ELF e_machine gate without running podman
  -h, --help                    Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --arch)
      [[ $# -ge 2 ]] || { echo "ERROR: --arch requires a value" >&2; exit 2; }
      TARGET_ARCH="$2"; shift 2 ;;
    --arch=*)
      TARGET_ARCH="${1#*=}"; shift ;;
    --overlay)
      [[ $# -ge 2 ]] || { echo "ERROR: --overlay requires a directory" >&2; exit 2; }
      OVERLAY="$2"; shift 2 ;;
    --overlay=*)
      OVERLAY="${1#*=}"; shift ;;
    --out)
      [[ $# -ge 2 ]] || { echo "ERROR: --out requires a directory" >&2; exit 2; }
      OUT="$2"; shift 2 ;;
    --out=*)
      OUT="${1#*=}"; shift ;;
    --packages)
      [[ $# -ge 2 ]] || { echo "ERROR: --packages requires a comma-separated list" >&2; exit 2; }
      PACKAGES_FILTER="$2"; shift 2 ;;
    --packages=*)
      PACKAGES_FILTER="${1#*=}"; shift ;;
    --unsigned)
      UNSIGNED=1; shift ;;
    --dry-run)
      DRY_RUN=1; shift ;;
    -h|--help)
      usage; exit 0 ;;
    *)
      echo "ERROR: Unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
done

normalize_arch() {
  case "$1" in
    x86_64|amd64) echo "x86_64" ;;
    aarch64|arm64) echo "aarch64" ;;
    auto)
      local m
      m="$(uname -m)"
      case "$m" in
        x86_64|amd64) echo "x86_64" ;;
        aarch64|arm64) echo "aarch64" ;;
        *) echo "ERROR: Unsupported host architecture: $m" >&2; exit 2 ;;
      esac
      ;;
    *)
      echo "ERROR: Unsupported target architecture '$1' (expected x86_64, aarch64, or auto)" >&2
      exit 2 ;;
  esac
}

HOST_ARCH="$(normalize_arch auto)"
TARGET_ARCH="$(normalize_arch "$TARGET_ARCH")"
if [[ -z "$OUT" ]]; then
  if [[ "$TARGET_ARCH" == "x86_64" ]]; then
    OUT="$HERE/out"
  else
    OUT="$HERE/out-${TARGET_ARCH}"
  fi
fi

[[ -d "$OVERLAY" ]] || { echo "ERROR: overlay directory not found: $OVERLAY" >&2; exit 1; }

OUT_REAL="$(realpath -m "$OUT")"
ROOT_REAL="$(realpath "$ROOT")"
OVERLAY_REAL="$(realpath "$OVERLAY")"
HOME_REAL="$(realpath -m "${HOME:-/nonexistent}")"
if [[ -z "$OUT_REAL" \
   || "$OUT_REAL" == "/" \
   || "$OUT_REAL" == "$ROOT_REAL" \
   || "$OUT_REAL" == "$HOME_REAL" \
   || "$OUT_REAL" == "$OVERLAY_REAL" \
   || "$ROOT_REAL" == "$OUT_REAL/"* \
   || "$OVERLAY_REAL" == "$OUT_REAL/"* \
   || "$OUT_REAL" == "$OVERLAY_REAL/"* ]]; then
  echo "ERROR: Refusing unsafe --out path: $OUT_REAL" >&2
  exit 1
fi
OUT="$OUT_REAL"
OVERLAY="$OVERLAY_REAL"

if [[ "$DRY_RUN" -eq 0 && "$UNSIGNED" -eq 0 ]]; then
  [[ -d "$GNUPGHOME_HOST" ]] || { echo "missing signing keyring: $GNUPGHOME_HOST" >&2; exit 1; }
fi

echo "==> target_arch=${TARGET_ARCH} (host=${HOST_ARCH}) overlay=${OVERLAY} out=${OUT} dry_run=${DRY_RUN} unsigned=${UNSIGNED}"

# Run full validation & ELF e_machine gate BEFORE touching or wiping $OUT!
echo "==> validating spec arch eligibility, payload paths, and ELF64 LE e_machine gate"
SELECTED_SPECS="$(python3 - "$HERE" "$OVERLAY" "$TARGET_ARCH" "$PACKAGES_FILTER" <<'PY'
import json
import os
import re
import struct
import sys

here, overlay, target_arch, pkg_filter_raw = sys.argv[1:5]
expected_machine = 62 if target_arch == "x86_64" else 183
ELFCLASS64 = 2
ELFDATA2LSB = 1
pkg_filter = {p.strip() for p in pkg_filter_raw.split(",") if p.strip()} if pkg_filter_raw else None

specs_dir = os.path.join(here, "specs")
packages = json.load(open(os.path.join(here, "packages.json"), encoding="utf-8"))
known_names = {p["name"] for p in packages}
if pkg_filter:
    unknown = sorted(pkg_filter - known_names)
    if unknown:
        sys.exit(f"ERROR: unknown package(s) in --packages: {', '.join(unknown)}")


def spec_allows_arch(spec_path: str, arch: str) -> tuple[bool, bool]:
    text = open(spec_path, encoding="utf-8").read()
    is_noarch = bool(re.search(r"^BuildArch:\s+noarch\b", text, re.MULTILINE))
    m = re.search(r"^ExclusiveArch:\s*(.+)$", text, re.MULTILINE)
    if m:
        arches = m.group(1).strip().split()
        return (arch in arches), is_noarch
    return True, is_noarch


def read_elf_info(path: str):
    if os.path.islink(path) or not os.path.isfile(path):
        return None
    try:
        with open(path, "rb") as f:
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


def inspect_elf_tree(root_overlay: str, rel_paths: list[str], pkg_name: str, is_noarch: bool) -> int:
    elf_count = 0
    expected_info = (ELFCLASS64, ELFDATA2LSB, expected_machine)
    for rel in rel_paths:
        full = os.path.join(root_overlay, rel)
        candidates = []
        if os.path.islink(full):
            # Verify relative symlinks inside the package payload (e.g. solar-shell, libcaelestia-*)
            # do not dangle inside the overlay when targeting sibling payload files.
            link_target = os.readlink(full)
            if not os.path.isabs(link_target) and not link_target.startswith(".."):
                resolved = os.path.normpath(os.path.join(os.path.dirname(full), link_target))
                if not os.path.lexists(resolved):
                    sys.exit(
                        f"FATAL: dangling intra-overlay symlink in package '{pkg_name}': {rel} -> {link_target}"
                    )
            continue
        if os.path.isdir(full):
            for dirpath, _, filenames in os.walk(full, followlinks=False):
                for fn in filenames:
                    candidates.append(os.path.join(dirpath, fn))
        else:
            candidates.append(full)
        for cand in candidates:
            info = read_elf_info(cand)
            if info is None:
                continue
            elf_count += 1
            rel_cand = os.path.relpath(cand, root_overlay)
            if is_noarch:
                sys.exit(
                    f"FATAL: ELF binary found in noarch package '{pkg_name}': {rel_cand} (elf={info})"
                )
            if info != expected_info:
                sys.exit(
                    f"FATAL: ELF arch contamination in package '{pkg_name}' for {target_arch}: "
                    f"{rel_cand} has elf={info} (expected {expected_info})"
                )
    return elf_count


selected = []
for p in packages:
    name = p["name"]
    if pkg_filter and name not in pkg_filter:
        continue
    spec_path = os.path.join(specs_dir, f"{name}.spec")
    if not os.path.isfile(spec_path):
        sys.exit(f"ERROR: missing spec file for package '{name}': {spec_path}")
    allowed, is_noarch = spec_allows_arch(spec_path, target_arch)
    if not allowed:
        print(f"  [SKIP] {name}: ExclusiveArch excludes {target_arch}", file=sys.stderr)
        continue

    paths = [f.lstrip("/") for f in p["files"]]
    if p.get("icons"):
        icon_root = os.path.join(overlay, "usr/share/icons/hicolor")
        if os.path.isdir(icon_root):
            for root, _, names in os.walk(icon_root):
                for n in names:
                    if n == "blaze-house.png":
                        paths.append(os.path.relpath(os.path.join(root, n), overlay))

    for rel in paths:
        if not os.path.lexists(os.path.join(overlay, rel)):
            sys.exit(f"{name}: missing in overlay ({overlay}): {rel}")

    elf_count = inspect_elf_tree(overlay, paths, name, is_noarch)
    print(
        f"  [VALIDATED] {name}-{p['ver']} ({'noarch' if is_noarch else target_arch}, verified {elf_count} ELF)",
        file=sys.stderr,
    )
    selected.append(f"{name}.spec")

if not selected:
    sys.exit(f"ERROR: zero packages selected for target_arch={target_arch}")

print("\n".join(selected))
PY
)"

if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "==> dry-run validation passed ($(printf '%s\n' "$SELECTED_SPECS" | wc -l) specs eligible for $TARGET_ARCH)"
  exit 0
fi

rm -rf "$OUT"
mkdir -p "$OUT/SOURCES" "$OUT/repo"

echo "==> staging validated source tarballs into $OUT/SOURCES"
python3 - "$HERE" "$OVERLAY" "$OUT/SOURCES" "$SELECTED_SPECS" <<'PY'
import json
import os
import subprocess
import sys

here, overlay, dest, selected_raw = sys.argv[1:5]
selected_names = {line.strip().removesuffix(".spec") for line in selected_raw.splitlines() if line.strip()}
for p in json.load(open(os.path.join(here, "packages.json"), encoding="utf-8")):
    name = p["name"]
    if name not in selected_names:
        continue
    paths = [f.lstrip("/") for f in p["files"]]
    if p.get("icons"):
        icon_root = os.path.join(overlay, "usr/share/icons/hicolor")
        if os.path.isdir(icon_root):
            for root, _, names in os.walk(icon_root):
                for n in names:
                    if n == "blaze-house.png":
                        paths.append(os.path.relpath(os.path.join(root, n), overlay))
    tar = os.path.join(dest, f"{name}-{p['ver']}.tar")
    subprocess.check_call(
        [
            "tar", "-C", overlay, "--owner=0", "--group=0", "--numeric-owner",
            "--exclude=__pycache__", "--exclude=*.pyc", "--exclude=.env*",
            "--exclude=.git*", "--exclude=*.map", "--exclude=*.log",
            "-cf", tar,
        ] + paths
    )
    print("  [TAR]", os.path.basename(tar))
PY

cp "$HERE/blaze.repo" "$HERE/keys/RPM-GPG-KEY-blaze" "$OUT/SOURCES/"
while IFS= read -r spec_name; do
  [[ -n "$spec_name" ]] || continue
  cp "$HERE/specs/$spec_name" "$OUT/"
done <<< "$SELECTED_SPECS"

echo "==> building, signing and indexing inside $FEDORA_IMAGE (target=${TARGET_ARCH})"
CA_TMP=""
CA_ARGS=()
if [[ -d /etc/pki/ca-trust/source/anchors ]] && ls /etc/pki/ca-trust/source/anchors/*.crt >/dev/null 2>&1; then
  CA_TMP="$(mktemp -d)"
  cp -a /etc/pki/ca-trust/source/anchors/*.crt "$CA_TMP/"
  CA_ARGS=(-v "$CA_TMP:/host-ca-anchors:ro,Z")
  trap 'rm -rf "$CA_TMP"' EXIT
fi

PODMAN_ARCH_ARGS=()
if [[ "$TARGET_ARCH" != "$HOST_ARCH" ]]; then
  PODMAN_ARCH="amd64"
  [[ "$TARGET_ARCH" == "aarch64" ]] && PODMAN_ARCH="arm64"
  echo "  -> Cross-arch container execution requested (${HOST_ARCH} -> ${TARGET_ARCH}; --arch ${PODMAN_ARCH})"
  PODMAN_ARCH_ARGS=(--arch "$PODMAN_ARCH")
fi

GPG_ARGS=()
if [[ "$UNSIGNED" -eq 0 ]]; then
  GPG_ARGS=(-v "$GNUPGHOME_HOST:/gnupg:Z")
fi

podman run --rm \
  "${PODMAN_ARCH_ARGS[@]}" \
  "${CA_ARGS[@]}" \
  "${GPG_ARGS[@]}" \
  -v "$OUT:/work:Z" \
  -e KEYID="$KEYID" \
  -e TARGET_ARCH="$TARGET_ARCH" \
  -e UNSIGNED="$UNSIGNED" \
  "$FEDORA_IMAGE" bash -euo pipefail -c '
    if [ -d /host-ca-anchors ]; then cp -a /host-ca-anchors/*.crt /etc/pki/ca-trust/source/anchors/ && update-ca-trust; fi
    dnf -y -q --setopt=ip_resolve=4 --setopt=fastestmirror=True --setopt=timeout=20 --setopt=install_weak_deps=False --disablerepo=fedora-cisco-openh264 install rpm-build rpm-sign createrepo_c gnupg2 rpmlint systemd-rpm-macros >/dev/null
    if [ "$UNSIGNED" = "0" ]; then
      export GNUPGHOME=/tmp/gnupg; cp -a /gnupg /tmp/gnupg; chmod 700 /tmp/gnupg
    fi
    cat > ~/.rpmmacros <<EOF
%dist .blaze
%_topdir /work/rpmbuild
%_sourcedir /work/SOURCES
%_gpg_name $KEYID
%_gpg_path /tmp/gnupg
EOF
    mkdir -p /work/rpmbuild/{BUILD,RPMS,SRPMS}
    for spec in /work/*.spec; do
      rpmbuild --target "${TARGET_ARCH}-linux" -bb "$spec" >/work/$(basename "$spec" .spec).build.log 2>&1 || { tail -30 /work/$(basename "$spec" .spec).build.log; exit 1; }
    done
    find /work/rpmbuild/RPMS -name "*.rpm" -exec cp {} /work/repo/ \;
    for rpm_file in /work/repo/*.rpm; do
      rpm_arch="$(rpm -qp --qf "%{ARCH}" "$rpm_file")"
      if [[ "$rpm_arch" != "noarch" && "$rpm_arch" != "$TARGET_ARCH" ]]; then
        echo "FATAL: cross-arch RPM output contamination: $rpm_file has ARCH=$rpm_arch (expected $TARGET_ARCH or noarch)" >&2
        exit 1
      fi
      if rpm -qp --scripts "$rpm_file" 2>/dev/null | grep -Eq "^[[:space:]]*%[a-zA-Z_]+"; then
        echo "FATAL: unexpanded RPM macro in scriptlet of $rpm_file" >&2
        exit 1
      fi
    done
    if [ "$UNSIGNED" = "0" ]; then
      rpmsign --addsign /work/repo/*.rpm
      rpm --import /work/SOURCES/RPM-GPG-KEY-blaze
      for rpm_file in /work/repo/*.rpm; do
        LC_ALL=C rpm -K "$rpm_file" | grep -q "digests signatures OK" || { echo "FATAL: signature verify failed: $rpm_file" >&2; exit 1; }
        sig="$(rpm -qp --qf "%{OPENPGP:pgpsig}|%{SIGPGP:pgpsig}|%{RSAHEADER:pgpsig}|%{DSAHEADER:pgpsig}" "$rpm_file")"
        if [[ "$sig" == "(none)|(none)|(none)|(none)" ]]; then
          echo "FATAL: unsigned RPM detected after rpmsign: $rpm_file" >&2
          exit 1
        fi
      done
    else
      echo "WARNING: --unsigned mode enabled; skipping rpmsign and repomd.xml.asc" >&2
    fi
    createrepo_c -q /work/repo
    if [ "$UNSIGNED" = "0" ]; then
      gpg --batch --yes --pinentry-mode loopback -u "$KEYID" --detach-sign --armor /work/repo/repodata/repomd.xml
    fi
    cp /work/SOURCES/RPM-GPG-KEY-blaze /work/repo/RPM-GPG-KEY-blaze
    rpmlint /work/repo/*.rpm > /work/rpmlint.txt 2>&1 || true
  '
echo "==> done ($TARGET_ARCH)"
ls -lh "$OUT/repo"
