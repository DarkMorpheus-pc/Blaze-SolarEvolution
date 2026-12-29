#!/usr/bin/env bash
# Workspace-scoped static security, QML, ShellCheck, Bandit, XML, and Rust audit runner.
# Runs container/scratch checks without mutating host OS configuration.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FEDORA_IMAGE="${FEDORA_IMAGE:-registry.fedoraproject.org/fedora:45}"
CAELESTIA_IMAGE="${CAELESTIA_IMAGE:-localhost/blaze-f45-caelestia-build:latest}"
RUST_IMAGE="${RUST_IMAGE:-localhost/blaze-f45-rust:latest}"

SKIP_RUST=0
SKIP_QML=0
SKIP_CONTAINERS=0
for arg in "$@"; do
  case "$arg" in
    --skip-rust) SKIP_RUST=1 ;;
    --skip-qml) SKIP_QML=1 ;;
    --skip-containers) SKIP_CONTAINERS=1 ;;
    -h|--help)
      echo "Usage: $0 [--skip-rust] [--skip-qml] [--skip-containers]"
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 2
      ;;
  esac
done

FAILURES=0

echo "=== [1/5] Overlay Ownership Manifest Check ==="
if PYTHONDONTWRITEBYTECODE=1 python3 "$ROOT/packaging/check_ownership.py"; then
  echo "[PASS] check_ownership.py"
else
  echo "[FAIL] check_ownership.py" >&2
  FAILURES=$((FAILURES + 1))
fi

echo "=== [2/5] SCAP / CPE XML Validation ==="
CPE_XML="$ROOT/blazeos_custom_apps/usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml"
if command -v xmllint >/dev/null 2>&1; then
  if xmllint --noout "$CPE_XML"; then
    echo "[PASS] xmllint --noout $CPE_XML"
  else
    echo "[FAIL] xmllint failed on $CPE_XML" >&2
    FAILURES=$((FAILURES + 1))
  fi
else
  echo "[WARN] xmllint not installed on host; checking via Python xml.etree.ElementTree"
  if PYTHONDONTWRITEBYTECODE=1 python3 -c "import xml.etree.ElementTree as ET; ET.parse('$CPE_XML')"; then
    echo "[PASS] XML well-formedness check"
  else
    echo "[FAIL] XML parse error" >&2
    FAILURES=$((FAILURES + 1))
  fi
fi

if [ "$SKIP_QML" -eq 0 ]; then
  echo "=== [3/5] Qt6 QML Syntax Audit (qmllint-qt6) ==="
  if podman image exists "$CAELESTIA_IMAGE" >/dev/null 2>&1; then
    if podman run --rm --security-opt label=disable \
      -v "$ROOT/blazeos_custom_apps:/overlay:ro" \
      "$CAELESTIA_IMAGE" bash -euo pipefail -c '
        total=0
        errs=0
        qml_list=$(mktemp)
        for tree in \
          /overlay/usr/share/quickshell/end4-pC \
          /overlay/usr/share/quickshell/ii-p3drovfx \
          /overlay/etc/skel/.config/quickshell/caelestia \
          /overlay/usr/share/quickshell/we10x; do
          [ -d "$tree" ] || continue
          find "$tree" -type f -name "*.qml" -size +0c -print0 >> "$qml_list"
        done
        total=$(tr -cd "\0" < "$qml_list" | wc -c)
        out_log=$(mktemp)
        xargs -0 -n 64 -P "$(nproc)" /usr/bin/qmllint-qt6 < "$qml_list" > "$out_log" 2>&1 || true
        if grep -qE "^(Error:|Warning: .*(Expected token|Duplicate id|Syntax error|\[syntax\]))" "$out_log"; then
          grep -E -B1 -A2 "^(Error:|Warning: .*(Expected token|Duplicate id|Syntax error|\[syntax\]))" "$out_log" >&2 || true
          errs=$(grep -cE "^(Error:|Warning: .*(Expected token|Duplicate id|Syntax error|\[syntax\]))" "$out_log" || echo 1)
        fi
        rm -f "$qml_list" "$out_log"
        echo "TOTAL_QML=${total} SYNTAX_ERRORS=${errs}"
        test "$errs" -eq 0
      '; then
      echo "[PASS] qmllint-qt6"
    else
      echo "[FAIL] qmllint-qt6 reported syntax errors" >&2
      FAILURES=$((FAILURES + 1))
    fi
  else
    echo "[SKIP] Container image $CAELESTIA_IMAGE not available"
  fi
fi

if [ "$SKIP_CONTAINERS" -eq 0 ]; then
  echo "=== [4/5] Ephemeral Fedora 45 ShellCheck & Bandit Static Audit ==="
  AUDIT_CA_ARGS=()
  AUDIT_CA_TMP=""
  if [ -d /etc/pki/ca-trust/source/anchors ] && ls /etc/pki/ca-trust/source/anchors/*.crt >/dev/null 2>&1; then
    AUDIT_CA_TMP="$(mktemp -d)"
    cp -a /etc/pki/ca-trust/source/anchors/*.crt "$AUDIT_CA_TMP/"
    AUDIT_CA_ARGS=(-v "$AUDIT_CA_TMP:/host-ca-anchors:ro")
  fi
  if podman run --rm --security-opt label=disable \
    "${AUDIT_CA_ARGS[@]}" \
    -v "$ROOT:/workspace:ro" \
    "$FEDORA_IMAGE" bash -euo pipefail -c '
      if [ -d /host-ca-anchors ]; then
        cp -a /host-ca-anchors/*.crt /etc/pki/ca-trust/source/anchors/
        update-ca-trust
        ca_bundle=/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem
        [ -f "$ca_bundle" ] || ca_bundle=/etc/pki/tls/certs/ca-bundle.crt
        export PIP_CERT="$ca_bundle"
        export SSL_CERT_FILE="$ca_bundle"
        export REQUESTS_CA_BUNDLE="$ca_bundle"
      fi
      dnf -y -q --setopt=ip_resolve=4 --setopt=fastestmirror=True --setopt=timeout=20 \
        --disablerepo=fedora-cisco-openh264 install ShellCheck python3-pip python3-defusedxml >/dev/null
      python3 -m venv /tmp/audit-venv
      /tmp/audit-venv/bin/pip install -q bandit
      echo "--- ShellCheck (strict error across all, strict warning on Blaze scripts) ---"
      strict_sc_targets=(
        /workspace/scripts/run_static_security_audit.sh
        /workspace/packaging/build-rpms.sh
        /workspace/packaging/verify-repo.sh
        /workspace/blazeos_custom_apps/etc/profile.d/blaze-fastfetch.sh
        /workspace/blazeos_custom_apps/usr/bin/gen_grub_cfgstub
        /workspace/blazeos_custom_apps/usr/lib/dracut/modules.d/99blaze-bere/blaze-bere-overlay-mount.sh
        /workspace/blazeos_custom_apps/usr/lib/dracut/modules.d/99blaze-bere/blaze-fstab-device-timeout.sh
        /workspace/blazeos_custom_apps/usr/libexec/blazeos-system-health
      )
      compat_sc_targets=(
        /workspace/blazeos_custom_apps/etc/sddm/wayland-session
        /workspace/blazeos_custom_apps/usr/share/sddm/scripts/Xsession
        /workspace/blazeos_custom_apps/usr/share/sddm/scripts/wayland-session
        /workspace/blazeos_custom_apps/usr/lib/dracut/modules.d/99blaze-bere/module-setup.sh
        /workspace/blazeos_custom_apps/usr/libexec/blazeos-provision-bere-vault
      )
      shellcheck -S warning "${strict_sc_targets[@]}"
      shellcheck -S error "${compat_sc_targets[@]}"
      echo "--- Bandit (strict high/medium on desktop/packaging scripts; informational on recovery shell) ---"
      /tmp/audit-venv/bin/bandit -q -ll \
        /workspace/blazeos_custom_apps/usr/bin/blaze-setup \
        /workspace/blazeos_custom_apps/usr/bin/blazeos-scap-adapt \
        /workspace/blazeos_custom_apps/usr/bin/blazeos-control \
        /workspace/blazeos_custom_apps/usr/libexec/blazeos-power-ctl \
        /workspace/blazeos_custom_apps/usr/libexec/blaze-bsm-webui \
        /workspace/blazeos_custom_apps/usr/libexec/blazeos-update-notifier \
        /workspace/blazeos_custom_apps/usr/share/quickshell/end4-pC/scripts/colors/named_scheme.py \
        /workspace/packaging/check_ownership.py
      /tmp/audit-venv/bin/bandit -q -ll --exit-zero \
        /workspace/blazeos_custom_apps/usr/bin/berp-recovery-gui || true
    '; then
    echo "[PASS] ShellCheck & Bandit"
  else
    echo "[FAIL] ShellCheck or Bandit reported findings" >&2
    FAILURES=$((FAILURES + 1))
  fi
  [ -n "${AUDIT_CA_TMP:-}" ] && rm -rf "$AUDIT_CA_TMP"
fi

if [ "$SKIP_RUST" -eq 0 ]; then
  echo "=== [5/5] Rust Workspace Tests (solarui/) ==="
  if podman image exists "$RUST_IMAGE" >/dev/null 2>&1; then
    if podman run --rm \
      -v "$ROOT/solarui:/work:Z" \
      -w /work \
      -e CARGO_HOME=/work/.cargo \
      -e XDG_RUNTIME_DIR=/tmp \
      "$RUST_IMAGE" cargo test --workspace --offline -- --test-threads=1; then
      echo "[PASS] cargo test --workspace"
    else
      echo "[FAIL] cargo test --workspace" >&2
      FAILURES=$((FAILURES + 1))
    fi
  else
    echo "[SKIP] Container image $RUST_IMAGE not available"
  fi
fi

echo "=== Audit Summary: FAILURES=$FAILURES ==="
exit "$FAILURES"
