#!/usr/bin/env bash
# Publish packaging/out/repo to the gh-pages branch using Twin-Lane architecture
# isolation:
#   https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo/x86_64/
#   https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo/aarch64/
# while keeping top-level repo/ as a backward-compatible x86_64 transition bridge
# for existing 5.05..5.14.4 installations.
#
# Invariants:
# 1. Every RPM (recursively) passes cryptographic `rpm -K` against pinned GPG key,
#    non-empty `%{OPENPGP:pgpsig}`, size < 100 MiB, and strict target-arch check.
# 2. Remote `gh-pages` probing via `git ls-remote` + `git clone` fails CLOSED on
#    any network/auth/transport error so a sibling lane can never be silently wiped.
# 3. Publishing one architecture NEVER mutates a single byte of the sibling lane
#    (enforced by a pre/post SHA-256 sibling lane integrity gate) and NEVER leaks
#    or clobbers the sibling lane's `upgrade_target` or `packages`.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(dirname "$HERE")"
REPO_DIR="${BLAZE_REPO_DIR:-$HERE/out/repo}"
GPG_KEY_FILE="${BLAZE_GPG_KEY_FILE:-$HERE/keys/RPM-GPG-KEY-blaze}"
TARGET_ARCH="${BLAZE_PUBLISH_ARCH:-auto}"
PREV_TREE=""
STAGE_ONLY_DIR=""
DRY_RUN=0
SKIP_REMOTE_FETCH=0

usage() {
  cat <<EOF
Usage: $(basename "$0") [options]

Options:
  --arch <x86_64|aarch64|auto>  Target architecture lane (default: auto)
  --repo-dir <path>             Signed RPM repo input directory (default: $REPO_DIR)
  --gpg-key <path>              Public GPG key for cryptographic rpm -K verify (default: $GPG_KEY_FILE)
  --prev-tree <path>            Local seed directory representing existing gh-pages tree
  --stage-only <dir>            Stage and verify gh-pages output into <dir> without git push
  --dry-run                     Validate, stage in temp dir, verify sibling integrity, no push
  --no-remote-fetch             Do not attempt git ls-remote/clone of existing gh-pages branch
  -h, --help                    Show this help text
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --arch)
      TARGET_ARCH="${2:?missing value for --arch}"
      shift 2
      ;;
    --repo-dir)
      REPO_DIR="${2:?missing value for --repo-dir}"
      shift 2
      ;;
    --gpg-key)
      GPG_KEY_FILE="${2:?missing value for --gpg-key}"
      shift 2
      ;;
    --prev-tree)
      PREV_TREE="${2:?missing value for --prev-tree}"
      shift 2
      ;;
    --stage-only)
      STAGE_ONLY_DIR="${2:?missing value for --stage-only}"
      shift 2
      ;;
    --dry-run)
      DRY_RUN=1
      shift
      ;;
    --no-remote-fetch)
      SKIP_REMOTE_FETCH=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "FATAL: unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [ -n "$STAGE_ONLY_DIR" ]; then
  norm_stage="${STAGE_ONLY_DIR%/}"
  if [ -z "$norm_stage" ] || [ "$STAGE_ONLY_DIR" = "/" ]; then
    echo "FATAL: refusing dangerous --stage-only path: '$STAGE_ONLY_DIR'" >&2
    exit 2
  fi
fi

REMOTE="${BLAZE_REMOTE:-$(git -C "$ROOT" remote get-url origin 2>/dev/null || true)}"

[ -d "$REPO_DIR" ] || { echo "FATAL: repo directory not found: $REPO_DIR" >&2; exit 1; }
[ -f "$REPO_DIR/repodata/repomd.xml.asc" ] || { echo "run build-rpms.sh first (signed repomd missing)" >&2; exit 1; }
[ -f "$GPG_KEY_FILE" ] || { echo "FATAL: pinned GPG public key missing: $GPG_KEY_FILE" >&2; exit 1; }

# Collect ALL files and ALL RPMs recursively under REPO_DIR (no nested-file bypass)
mapfile -d '' ALL_FILES < <(find "$REPO_DIR" -type f -print0)
mapfile -d '' RPMS < <(find "$REPO_DIR" -type f -name '*.rpm' -print0)
[ "${#RPMS[@]}" -gt 0 ] || { echo "no RPM packages found in $REPO_DIR" >&2; exit 1; }

# Enforce GitHub 100 MiB file limit across EVERY file in REPO_DIR (RPMs and non-RPMs)
for any_file in "${ALL_FILES[@]}"; do
  size_bytes="$(stat -c '%s' "$any_file")"
  if [ "$size_bytes" -ge 104857600 ]; then
    echo "FATAL: file exceeds GitHub 100 MiB file limit ($size_bytes bytes): $any_file" >&2
    exit 1
  fi
done

# Auto-detect target architecture strictly from binary RPMs (fail closed on noarch-only ambiguity)
if [ "$TARGET_ARCH" = "auto" ]; then
  detected_arch=""
  for rpm_file in "${RPMS[@]}"; do
    rpm_arch="$(rpm -qp --qf '%{ARCH}' "$rpm_file" 2>/dev/null || true)"
    case "$rpm_arch" in
      noarch|"") continue ;;
      x86_64|aarch64)
        if [ -z "$detected_arch" ]; then
          detected_arch="$rpm_arch"
        elif [ "$detected_arch" != "$rpm_arch" ]; then
          echo "FATAL: mixed binary architectures ($detected_arch and $rpm_arch) in $REPO_DIR; publish lanes separately via --arch" >&2
          exit 1
        fi
        ;;
      *)
        echo "FATAL: unsupported RPM architecture '$rpm_arch' in $rpm_file" >&2
        exit 1
        ;;
    esac
  done
  if [ -z "$detected_arch" ]; then
    echo "FATAL: cannot infer target lane from noarch-only RPMs with --arch auto; pass explicit --arch x86_64 or --arch aarch64" >&2
    exit 1
  fi
  TARGET_ARCH="$detected_arch"
fi

case "$TARGET_ARCH" in
  x86_64)  SIBLING_ARCH="aarch64" ;;
  aarch64) SIBLING_ARCH="x86_64" ;;
  *)
    echo "FATAL: unsupported --arch '$TARGET_ARCH' (expected x86_64 or aarch64)" >&2
    exit 1
    ;;
esac

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
RPMDB_TMP="$TMP/rpmdb"
mkdir -p "$RPMDB_TMP"
rpm --dbpath "$RPMDB_TMP" --import "$GPG_KEY_FILE"

# Cryptographic RPM verification gate: arch isolation + `rpm -K` + `%{OPENPGP:pgpsig}`
for rpm_file in "${RPMS[@]}"; do
  rpm_arch="$(rpm -qp --qf '%{ARCH}' "$rpm_file" 2>/dev/null || true)"
  if [ "$rpm_arch" != "$TARGET_ARCH" ] && [ "$rpm_arch" != "noarch" ]; then
    echo "FATAL: cross-arch contamination in $TARGET_ARCH lane: $rpm_file has arch '$rpm_arch'" >&2
    exit 1
  fi
  sig="$(rpm -qp --qf '%{OPENPGP:pgpsig}|%{SIGPGP:pgpsig}|%{RSAHEADER:pgpsig}|%{DSAHEADER:pgpsig}' "$rpm_file" 2>/dev/null || echo '(none)|(none)|(none)|(none)')"
  if [ "$sig" = "(none)|(none)|(none)|(none)" ] || [ -z "$sig" ]; then
    echo "FATAL: refusing to publish unsigned RPM: $rpm_file" >&2
    exit 1
  fi
  rpm_k_out="$(LC_ALL=C rpm --dbpath "$RPMDB_TMP" -K "$rpm_file" 2>&1)" || {
    echo "FATAL: cryptographic rpm -K signature verify failed: $rpm_file ($rpm_k_out)" >&2
    exit 1
  }
  if ! grep -q "digests signatures OK" <<<"$rpm_k_out"; then
    echo "FATAL: cryptographic rpm -K signature verify failed: $rpm_file ($rpm_k_out)" >&2
    exit 1
  fi
done

PREV_WORK="$TMP/prev"
STAGE="$TMP/stage"
mkdir -p "$STAGE/repo"

# Seed existing gh-pages snapshot FAIL-CLOSED so transport/auth failures never wipe sibling lanes
if [ -n "$PREV_TREE" ]; then
  [ -d "$PREV_TREE" ] || { echo "FATAL: --prev-tree directory does not exist: $PREV_TREE" >&2; exit 1; }
  mkdir -p "$PREV_WORK"
  cp -a "$PREV_TREE/." "$PREV_WORK/"
elif [ "$SKIP_REMOTE_FETCH" -eq 0 ] && [ -n "$REMOTE" ]; then
  if ! ls_out="$(git ls-remote --heads "$REMOTE" gh-pages)"; then
    echo "FATAL: failed to query remote gh-pages branch from $REMOTE; refusing to publish blindly" >&2
    exit 1
  fi
  if [ -n "$ls_out" ]; then
    if ! git clone --quiet --depth=1 --branch gh-pages "$REMOTE" "$PREV_WORK"; then
      echo "FATAL: failed to clone existing gh-pages branch from $REMOTE; refusing to wipe sibling lane" >&2
      exit 1
    fi
    rm -rf "$PREV_WORK/.git"
  fi
fi

# Preserve sibling lane and, when publishing aarch64, preserve legacy top-level x86_64 bridge
PROTECTED_MANIFEST_BEFORE="$TMP/protected_before.sha256"
PROTECTED_MANIFEST_AFTER="$TMP/protected_after.sha256"

hash_protected_paths() {
  local base_dir="$1"
  local out_file="$2"
  python3 - "$base_dir" "$TARGET_ARCH" "$SIBLING_ARCH" "$out_file" <<'PY'
import hashlib, os, sys

base_dir, target_arch, sibling_arch, out_file = sys.argv[1:5]
repo_root = os.path.join(base_dir, "repo")
rows = []

def record_tree(rel_root):
    abs_root = os.path.join(base_dir, rel_root)
    if not os.path.isdir(abs_root):
        return
    for r, dirs, files in os.walk(abs_root):
        dirs.sort()
        for fn in sorted(files):
            full = os.path.join(r, fn)
            rel = os.path.relpath(full, base_dir)
            h = hashlib.sha256()
            with open(full, "rb") as fh:
                for chunk in iter(lambda: fh.read(65536), b""):
                    h.update(chunk)
            rows.append(f"{h.hexdigest()}  {rel}")

# Always protect the entire sibling architecture lane
record_tree(os.path.join("repo", sibling_arch))

# When publishing aarch64, also protect top-level legacy x86_64 RPMs & repodata
if target_arch == "aarch64" and os.path.isdir(repo_root):
    for fn in sorted(os.listdir(repo_root)):
        if fn in (target_arch, sibling_arch, "channel.json"):
            continue
        full = os.path.join(repo_root, fn)
        if os.path.isfile(full):
            h = hashlib.sha256()
            with open(full, "rb") as fh:
                for chunk in iter(lambda: fh.read(65536), b""):
                    h.update(chunk)
            rows.append(f"{h.hexdigest()}  repo/{fn}")
        elif fn == "repodata" and os.path.isdir(full):
            record_tree(os.path.join("repo", "repodata"))

with open(out_file, "w", encoding="utf-8") as fh:
    fh.write("\n".join(sorted(rows)) + ("\n" if rows else ""))
PY
}

if [ -d "$PREV_WORK/repo/$SIBLING_ARCH" ]; then
  mkdir -p "$STAGE/repo/$SIBLING_ARCH"
  cp -a "$PREV_WORK/repo/$SIBLING_ARCH/." "$STAGE/repo/$SIBLING_ARCH/"
fi

# Backward-compatible legacy bridge preservation + one-time flat-to-Twin-Lane x86_64 migration
MIGRATED_LEGACY_X86=0
if [ "$TARGET_ARCH" = "aarch64" ] && [ -d "$PREV_WORK/repo" ]; then
  for item in "$PREV_WORK/repo"/*; do
    [ -e "$item" ] || continue
    base="$(basename "$item")"
    case "$base" in
      x86_64|aarch64|channel.json) continue ;;
      *) cp -a "$item" "$STAGE/repo/$base" ;;
    esac
  done
  if [ ! -d "$STAGE/repo/x86_64" ] && [ -f "$PREV_WORK/repo/repodata/repomd.xml.asc" ]; then
    mkdir -p "$STAGE/repo/x86_64"
    for item in "$PREV_WORK/repo"/*; do
      [ -e "$item" ] || continue
      base="$(basename "$item")"
      case "$base" in
        x86_64|aarch64|channel.json) continue ;;
        *) cp -a "$item" "$STAGE/repo/x86_64/$base" ;;
      esac
    done
    MIGRATED_LEGACY_X86=1
  fi
fi

# Synthesize a valid repo/x86_64/channel.json BEFORE snapshotting protected sibling hashes
if [ "$MIGRATED_LEGACY_X86" -eq 1 ]; then
  python3 - "$STAGE/repo/x86_64" "$PREV_WORK/repo/channel.json" <<'PY'
import datetime, json, os, subprocess, sys

x86_dir, prev_flat_chan = sys.argv[1:3]
CORE_ORDER = (
    "blaze-release",
    "blaze-akrep",
    "solarui",
    "solarui-config",
    "solarui-shells",
    "solarui-caelestia",
    "blaze-recovery",
    "blaze-tools",
    "blaze-sentinel",
    "blaze-scap-compat",
)
prev_data = {}
if os.path.isfile(prev_flat_chan):
    try:
        with open(prev_flat_chan, "r", encoding="utf-8") as fh:
            d = json.load(fh)
            if isinstance(d, dict):
                prev_data = d
    except Exception:
        prev_data = {}

pkgs = {}
for fn in sorted(os.listdir(x86_dir)):
    if not fn.endswith(".rpm"):
        continue
    out = subprocess.check_output(
        ["rpm", "-qp", "--qf", "%{NAME}\t%{EPOCHNUM}\t%{VERSION}\t%{RELEASE}", os.path.join(x86_dir, fn)],
        text=True,
        stderr=subprocess.DEVNULL,
    ).strip()
    parts = out.split("\t")
    if len(parts) == 4:
        name, ep, ver, rel = parts
        vr = f"{ver}-{rel}" if ep in ("", "0", "(none)") else f"{ep}:{ver}-{rel}"
        pkgs[name] = vr

manifest = {
    "product": "Blaze SolarEvolution",
    "series": str(prev_data.get("series") or "5.14.4"),
    "base_fedora": str(prev_data.get("base_fedora") or "45"),
    "arch": "x86_64",
    "published_at": str(prev_data.get("published_at") or datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")),
    "repo_url": "https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo/x86_64/",
    "github_repo": "DarkMorpheus-pc/Blaze-SolarEvolution",
    "core_packages": [p for p in CORE_ORDER if p in pkgs],
    "packages": pkgs,
    "upgrade_target": prev_data.get("upgrade_target"),
}
with open(os.path.join(x86_dir, "channel.json"), "w", encoding="utf-8") as fh:
    json.dump(manifest, fh, indent=2, ensure_ascii=False)
PY
fi

# Ensure top-level signing key is always published (prevents 404 from index.html on aarch64-only bootstrap)
if [ ! -f "$STAGE/repo/RPM-GPG-KEY-blaze" ]; then
  cp -f "$GPG_KEY_FILE" "$STAGE/repo/RPM-GPG-KEY-blaze"
fi

hash_protected_paths "$STAGE" "$PROTECTED_MANIFEST_BEFORE"

# Stage the active target lane (repo/<arch>/)
rm -rf "${STAGE:?}/repo/${TARGET_ARCH:?}"
mkdir -p "$STAGE/repo/$TARGET_ARCH"
cp -a "$REPO_DIR/." "$STAGE/repo/$TARGET_ARCH/"
if [ ! -f "$STAGE/repo/$TARGET_ARCH/RPM-GPG-KEY-blaze" ]; then
  cp -f "$GPG_KEY_FILE" "$STAGE/repo/$TARGET_ARCH/RPM-GPG-KEY-blaze"
fi

# When publishing x86_64, also mirror to top-level repo/ for existing 5.05..5.14.4 clients
if [ "$TARGET_ARCH" = "x86_64" ]; then
  for item in "$REPO_DIR"/*; do
    [ -e "$item" ] || continue
    base="$(basename "$item")"
    case "$base" in
      x86_64|aarch64|channel.json) continue ;;
      *)
        rm -rf "${STAGE:?}/repo/${base:?}"
        cp -a "$item" "$STAGE/repo/$base"
        ;;
    esac
  done
fi

# Generate per-lane channel.json AND unified multi-lane top-level repo/channel.json
# without ever leaking or clobbering sibling lane packages or upgrade_target.
python3 - "$STAGE/repo" "$TARGET_ARCH" <<'PY'
import datetime, json, os, subprocess, sys

repo_root, target_arch = sys.argv[1:3]
BASE_URL = "https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo"
CORE_ORDER = (
    "blaze-release",
    "blaze-akrep",
    "solarui",
    "solarui-config",
    "solarui-shells",
    "solarui-caelestia",
    "blaze-recovery",
    "blaze-tools",
    "blaze-sentinel",
    "blaze-scap-compat",
)
PUBLISHED_AT = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")

def _split_rpm_segments(s):
    segs = []
    i, n = 0, len(s)
    while i < n:
        ch = s[i]
        if ch == "~":
            segs.append((-1, "~"))
            i += 1
        elif ch == "^":
            segs.append((0, "^"))
            i += 1
        elif ch.isdigit():
            j = i
            while j < n and s[j].isdigit():
                j += 1
            segs.append((2, s[i:j].lstrip("0") or "0"))
            i = j
        elif ch.isalpha():
            j = i
            while j < n and s[j].isalpha():
                j += 1
            segs.append((1, s[i:j]))
            i = j
        else:
            i += 1
    return segs

def _vercmp_part(a, b):
    if a == b:
        return 0
    sa, sb = _split_rpm_segments(a), _split_rpm_segments(b)
    for (ta, va), (tb, vb) in zip(sa, sb):
        if ta != tb:
            return -1 if ta < tb else 1
        if ta == 2 and len(va) != len(vb):
            return -1 if len(va) < len(vb) else 1
        if va != vb:
            return -1 if va < vb else 1
    if len(sa) == len(sb):
        return 0
    if len(sa) < len(sb):
        return 1 if sb[len(sa)][0] == -1 else -1
    return -1 if sa[len(sb)][0] == -1 else 1

def compare_evr_tuples(t1, t2):
    try:
        import rpm  # type: ignore
        return int(rpm.labelCompare(t1, t2))
    except Exception:
        if int(t1[0]) != int(t2[0]):
            return -1 if int(t1[0]) < int(t2[0]) else 1
        cv = _vercmp_part(t1[1], t2[1])
        if cv != 0:
            return cv
        return _vercmp_part(t1[2], t2[2])

def scan_lane_rpms(lane_dir):
    best = {}
    if not os.path.isdir(lane_dir):
        return {}
    for root, dirs, files in os.walk(lane_dir):
        dirs.sort()
        for fn in sorted(files):
            if not fn.endswith(".rpm"):
                continue
            out = subprocess.check_output(
                ["rpm", "-qp", "--qf", "%{NAME}\t%{EPOCHNUM}\t%{VERSION}\t%{RELEASE}", os.path.join(root, fn)],
                text=True,
                stderr=subprocess.DEVNULL,
            ).strip()
            parts = out.split("\t")
            if len(parts) != 4:
                continue
            name, ep, ver, rel = parts
            ep_norm = ep if ep.isdigit() else "0"
            evr_tuple = (ep_norm, ver, rel)
            vr = f"{ver}-{rel}" if ep_norm == "0" else f"{ep_norm}:{ver}-{rel}"
            if name not in best or compare_evr_tuples(best[name][0], evr_tuple) < 0:
                best[name] = (evr_tuple, vr)
    return {k: v[1] for k, v in sorted(best.items())}

def build_upgrade_target(pkgs):
    if not os.environ.get("BLAZE_UPGRADE_TARGET_VER"):
        return None
    return {
        "series": os.environ.get("BLAZE_UPGRADE_SERIES", "6.0"),
        "target_releasever": os.environ["BLAZE_UPGRADE_TARGET_VER"],
        "ready": os.environ.get("BLAZE_UPGRADE_READY", "false").lower() == "true",
        "min_blaze_release": pkgs.get("blaze-release", "5.14.4-1.blaze"),
        "notes": os.environ.get("BLAZE_UPGRADE_NOTES", "Yeni Blaze SolarEvolution ana surum yukseltmesi hazir."),
    }

# 1. Write target lane channel.json strictly from target lane RPMs
target_dir = os.path.join(repo_root, target_arch)
target_pkgs = scan_lane_rpms(target_dir)
target_core = [p for p in CORE_ORDER if p in target_pkgs]
lane_manifest = {
    "product": "Blaze SolarEvolution",
    "series": "5.14.4",
    "base_fedora": "45",
    "arch": target_arch,
    "published_at": PUBLISHED_AT,
    "repo_url": f"{BASE_URL}/{target_arch}/",
    "github_repo": "DarkMorpheus-pc/Blaze-SolarEvolution",
    "core_packages": target_core,
    "packages": target_pkgs,
    "upgrade_target": build_upgrade_target(target_pkgs),
}
with open(os.path.join(target_dir, "channel.json"), "w", encoding="utf-8") as f:
    json.dump(lane_manifest, f, indent=2, ensure_ascii=False)

# 2. Build unified top-level channel.json read-only from each lane's channel.json
packages_by_arch = {}
core_by_arch = {}
upgrade_target_by_arch = {}
lanes = {}
for arch in ("x86_64", "aarch64"):
    arch_dir = os.path.join(repo_root, arch)
    arch_chan_path = os.path.join(arch_dir, "channel.json")
    if os.path.isfile(arch_chan_path):
        with open(arch_chan_path, "r", encoding="utf-8") as f:
            arch_data = json.load(f)
        pkgs = arch_data.get("packages") or {}
        if pkgs:
            packages_by_arch[arch] = pkgs
            core_by_arch[arch] = arch_data.get("core_packages") or [p for p in CORE_ORDER if p in pkgs]
            upgrade_target_by_arch[arch] = arch_data.get("upgrade_target")
            lanes[arch] = f"{BASE_URL}/{arch}/channel.json"

# Legacy top-level "packages" & "upgrade_target" ALWAYS map strictly to x86_64
# (never leaks aarch64-only versions/upgrades to legacy x86_64 clients or clobbers x86_64 upgrade_target).
legacy_x86_pkgs = packages_by_arch.get("x86_64", {})
legacy_x86_core = core_by_arch.get("x86_64", [p for p in CORE_ORDER if p in legacy_x86_pkgs])
legacy_x86_upgrade_target = upgrade_target_by_arch.get("x86_64")

root_manifest = {
    "product": "Blaze SolarEvolution",
    "series": "5.14.4",
    "base_fedora": "45",
    "published_at": PUBLISHED_AT,
    "repo_url": f"{BASE_URL}/",
    "github_repo": "DarkMorpheus-pc/Blaze-SolarEvolution",
    "lanes": lanes,
    "core_packages": legacy_x86_core,
    "packages": legacy_x86_pkgs,
    "core_packages_by_arch": core_by_arch,
    "packages_by_arch": packages_by_arch,
    "upgrade_target": legacy_x86_upgrade_target,
    "upgrade_target_by_arch": upgrade_target_by_arch,
}
with open(os.path.join(repo_root, "channel.json"), "w", encoding="utf-8") as f:
    json.dump(root_manifest, f, indent=2, ensure_ascii=False)
PY

# Sibling Lane SHA-256 Integrity Gate: abort if any protected file in sibling lane changed
hash_protected_paths "$STAGE" "$PROTECTED_MANIFEST_AFTER"
if ! cmp -s "$PROTECTED_MANIFEST_BEFORE" "$PROTECTED_MANIFEST_AFTER"; then
  echo "FATAL: sibling lane integrity violation detected while publishing $TARGET_ARCH!" >&2
  diff -u "$PROTECTED_MANIFEST_BEFORE" "$PROTECTED_MANIFEST_AFTER" >&2 || true
  exit 1
fi

touch "$STAGE/.nojekyll"
cat > "$STAGE/index.html" <<'HTML'
<!doctype html><meta charset="utf-8"><title>Blaze SolarEvolution package repository</title>
<h1>Blaze SolarEvolution package repository</h1>
<p>Install <code>blaze-release</code> to enable it, or add <code>repo/$basearch/</code> to <code>/etc/yum.repos.d/</code>.</p>
<p>Signing key: <a href="repo/RPM-GPG-KEY-blaze">RPM-GPG-KEY-blaze</a></p>
<ul>
  <li><a href="repo/x86_64/">x86_64 Packages</a> (<a href="repo/x86_64/channel.json">channel.json</a>)</li>
  <li><a href="repo/aarch64/">aarch64 Packages</a> (<a href="repo/aarch64/channel.json">channel.json</a>)</li>
  <li><a href="repo/">Legacy x86_64 Bridge</a> (<a href="repo/channel.json">channel.json</a>)</li>
</ul>
HTML

if [ -n "$STAGE_ONLY_DIR" ]; then
  rm -rf "$STAGE_ONLY_DIR"
  mkdir -p "$STAGE_ONLY_DIR"
  cp -a "$STAGE/." "$STAGE_ONLY_DIR/"
  echo "staged $TARGET_ARCH lane into $STAGE_ONLY_DIR (sibling $SIBLING_ARCH integrity verified)"
  exit 0
fi

if [ "$DRY_RUN" -eq 1 ]; then
  echo "dry-run OK: $TARGET_ARCH lane verified (sibling $SIBLING_ARCH integrity verified; no push performed)"
  exit 0
fi

[ -n "$REMOTE" ] || { echo "FATAL: git remote URL not configured (set BLAZE_REMOTE)" >&2; exit 1; }

cd "$STAGE"
git init -q -b gh-pages
git add -A
git -c user.name="Blaze Release" -c user.email="release@blazeos.com.tr" commit -q -m "Publish Blaze $TARGET_ARCH repo snapshot $(date -u +%Y-%m-%dT%H:%MZ)"
git push -q --force "$REMOTE" gh-pages
echo "published $TARGET_ARCH lane to gh-pages of $REMOTE (sibling $SIBLING_ARCH preserved)"
