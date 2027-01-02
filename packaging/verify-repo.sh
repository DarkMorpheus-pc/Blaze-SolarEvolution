#!/usr/bin/env bash
# Verify BlazeOS signed RPM repository in a clean Fedora 45 container with gpgcheck=1
# and repo_gpgcheck=1.
# - Default: uses local $HERE/out/repo when present (build-time full smoke suite),
#   and automatically falls back to live public GitHub Pages (--remote) on a fresh
#   git clone where packaging/out/repo does not exist.
# - Flags: --local (require local out/repo), --remote (audit live gh-pages repo).
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
FEDORA_IMAGE="${FEDORA_IMAGE:-registry.fedoraproject.org/fedora:45}"
REMOTE_REPO_URL="${REMOTE_REPO_URL:-https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo/}"
EXPECTED_FPR="B4F00B95EEFF80C83731370851A9C9F830E024EE"

MODE="auto"
for arg in "$@"; do
  case "$arg" in
    --local) MODE="local" ;;
    --remote) MODE="remote" ;;
    -h|--help)
      echo "Usage: $0 [--local | --remote]"
      exit 0
      ;;
    *)
      echo "Unknown argument: $arg" >&2
      exit 2
      ;;
  esac
done

if [ "$MODE" = "auto" ]; then
  if [ -f "$HERE/out/repo/repodata/repomd.xml" ]; then
    MODE="local"
  else
    MODE="remote"
  fi
fi

CA_TMP=""
CA_ARGS=()
if [ -d /etc/pki/ca-trust/source/anchors ] && ls /etc/pki/ca-trust/source/anchors/*.crt >/dev/null 2>&1; then
  CA_TMP="$(mktemp -d)"
  cp -a /etc/pki/ca-trust/source/anchors/*.crt "$CA_TMP/"
  CA_ARGS=(-v "$CA_TMP:/host-ca-anchors:ro,Z")
  trap 'rm -rf "$CA_TMP"' EXIT
fi

if [ "$MODE" = "remote" ]; then
  echo "[verify-repo] Auditing live public repository: $REMOTE_REPO_URL"
  KEY_MOUNT=()
  LOCAL_KEY="$HERE/../blazeos_custom_apps/etc/pki/rpm-gpg/RPM-GPG-KEY-blaze"
  if [ -f "$LOCAL_KEY" ]; then
    KEY_MOUNT=(-v "$LOCAL_KEY:/host-RPM-GPG-KEY-blaze:ro,Z")
  fi
  podman run --rm "${CA_ARGS[@]}" "${KEY_MOUNT[@]}" \
    -e "REMOTE_REPO_URL=$REMOTE_REPO_URL" \
    -e "EXPECTED_FPR=$EXPECTED_FPR" \
    "$FEDORA_IMAGE" bash -euo pipefail -c '
      if [ -d /host-ca-anchors ]; then cp -a /host-ca-anchors/*.crt /etc/pki/ca-trust/source/anchors/ && update-ca-trust; fi
      if [ -f /host-RPM-GPG-KEY-blaze ]; then
        cp /host-RPM-GPG-KEY-blaze /etc/pki/rpm-gpg/RPM-GPG-KEY-blaze
      else
        curl -fsSL "${REMOTE_REPO_URL%/}/RPM-GPG-KEY-blaze" -o /etc/pki/rpm-gpg/RPM-GPG-KEY-blaze
      fi
      gpg --with-colons --show-keys /etc/pki/rpm-gpg/RPM-GPG-KEY-blaze | grep -q "fpr:::::::::${EXPECTED_FPR}:" || {
        echo "FATAL: Ed25519 key fingerprint mismatch!" >&2
        exit 1
      }
      rpm --import /etc/pki/rpm-gpg/RPM-GPG-KEY-blaze
      mkdir -p /usr/share/dnf5/repos.d
      cat > /usr/share/dnf5/repos.d/blaze.repo <<REPO
[blaze]
name=Blaze SolarEvolution - Packages
baseurl=${REMOTE_REPO_URL}
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=file:///etc/pki/rpm-gpg/RPM-GPG-KEY-blaze
REPO
      mkdir -p /tmp/blaze-rpms
      PKGS=(
        blaze-release blaze-sentinel blaze-tools blaze-recovery blaze-continuum
        blaze-house blaze-motion universe-motion-studio solarui solarui-config
        solarui-shells solarui-caelestia blaze-oobe blaze-firehub blaze-scap-compat
        blaze-akrep blaze-akrep-daemon blaze-akrep-ui blaze-icon-theme
      )
      echo "--- verifying repomd.xml.asc (repo_gpgcheck=1) & downloading ${#PKGS[@]} signed RPMs:"
      dnf5 -y --refresh --setopt=ip_resolve=4 download --repo=blaze --destdir=/tmp/blaze-rpms "${PKGS[@]}"
      count=$(ls -1 /tmp/blaze-rpms/*.rpm | wc -l)
      echo "--- verifying rpm -K & %{OPENPGP:pgpsig} on $count RPMs:"
      for rpmfile in /tmp/blaze-rpms/*.rpm; do
        rpm -K "$rpmfile"
        sig=$(rpm -qp --qf "%{OPENPGP:pgpsig}" "$rpmfile")
        if [ -z "$sig" ] || [ "$sig" = "(none)" ]; then
          echo "FATAL: unsigned RPM detected: $rpmfile" >&2
          exit 1
        fi
        echo "  OK: $(basename "$rpmfile") -> $sig"
      done
      echo "--- tamper test (must be rejected by rpm -K):"
      cp /tmp/blaze-rpms/blaze-sentinel-*.rpm /tmp/tampered.rpm
      sz=$(stat -c %s /tmp/tampered.rpm)
      printf X | dd of=/tmp/tampered.rpm bs=1 seek=$((sz/2)) conv=notrunc 2>/dev/null
      if rpm -K /tmp/tampered.rpm >/dev/null 2>&1; then
        echo "FATAL: tampered RPM unexpectedly passed rpm -K!" >&2
        exit 1
      fi
      echo "  OK: tamper-detected"
      echo "--- verifying full Fedora 45 DNF5 dependency tree resolution:"
      dnf5 --setopt=ip_resolve=4 --disablerepo=fedora-cisco-openh264 install --assumeno "${PKGS[@]}" >/tmp/dnf-solve.log 2>&1 || true
      grep -q "Transaction Summary:" /tmp/dnf-solve.log || { cat /tmp/dnf-solve.log >&2; exit 1; }
      tail -n 12 /tmp/dnf-solve.log
      echo "REMOTE_SIGNED_REPO_VERIFICATION_PASS ($count/${#PKGS[@]} Ed25519 RPMs + repomd.xml.asc + DNF5 dependency solve)"
    '
  exit 0
fi

if [ ! -d "$HERE/out/repo" ]; then
  echo "ERROR: $HERE/out/repo not found for --local mode (run without --local to verify live GitHub Pages repo)." >&2
  exit 1
fi
REPO_TMP="$(mktemp -d)"
cp -a "$HERE/out/repo/." "$REPO_TMP/"
chmod -R a+rX "$REPO_TMP"
trap 'rm -rf "$REPO_TMP" "${CA_TMP:-}"' EXIT
podman run --rm "${CA_ARGS[@]}" -v "$REPO_TMP:/repo:ro,Z" "$FEDORA_IMAGE" bash -euo pipefail -c '
  if [ -d /host-ca-anchors ]; then cp -a /host-ca-anchors/*.crt /etc/pki/ca-trust/source/anchors/ && update-ca-trust; fi
  cat > /etc/yum.repos.d/blaze-test.repo <<REPO
[blaze-test]
name=Blaze test
baseurl=file:///repo
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=file:///repo/RPM-GPG-KEY-blaze
REPO
  dnf -y -q --setopt=ip_resolve=4 --setopt=fastestmirror=True --setopt=timeout=20 --disablerepo=fedora-cisco-openh264 install blaze-release blaze-sentinel blaze-tools blaze-recovery blaze-continuum blaze-house blaze-motion universe-motion-studio solarui solarui-config solarui-shells solarui-caelestia blaze-oobe blaze-firehub blaze-scap-compat blaze-akrep 2>&1 | tail -8
  echo "--- installed:"
  rpm -q blaze-release blaze-sentinel blaze-tools blaze-recovery blaze-continuum blaze-house blaze-motion universe-motion-studio solarui solarui-config solarui-shells solarui-caelestia blaze-oobe blaze-firehub blaze-scap-compat blaze-akrep blaze-akrep-daemon blaze-akrep-ui
  echo "--- sentinel & akrep smoke test:"
  blaze-sentinel status | head -6
  blaze-gen --help >/dev/null 2>&1
  blaze-layout --help >/dev/null 2>&1
  blaze-kernel-pin --help >/dev/null 2>&1
  blaze-bootctl --help >/dev/null 2>&1
  blaze-config-migrate --help >/dev/null 2>&1
  blaze-config-migrate layers --json >/dev/null
  blaze-config-migrate --scope system --json apply --dry-run >/dev/null
  rm -rf /tmp/bcm-smoke
  mkdir -p /tmp/bcm-smoke/etc/xdg /tmp/bcm-smoke/etc/sddm.conf.d /tmp/bcm-smoke/etc/plymouth
  printf "[Default Applications]\ntext/plain=a.desktop\n" > /tmp/bcm-smoke/etc/xdg/mimeapps.list
  printf "[Theme]\nCurrent=maldives\n" > /tmp/bcm-smoke/etc/sddm.conf
  printf "[Daemon]\nTheme=blazeos\n" > /tmp/bcm-smoke/etc/plymouth/plymouthd.conf
  blaze-config-migrate --scope system --target-root /tmp/bcm-smoke --json apply >/dev/null
  grep -q "^inode/directory=org.gnome.Nautilus.desktop" /tmp/bcm-smoke/etc/xdg/mimeapps.list
  grep -q "^Current=pixie" /tmp/bcm-smoke/etc/sddm.conf
  grep -q "^UseSimpledrm=0" /tmp/bcm-smoke/etc/plymouth/plymouthd.conf
  blaze-config-migrate --scope system --target-root /tmp/bcm-smoke verify-events >/dev/null
  blaze-config-migrate --scope system --target-root /tmp/bcm-smoke rollback --to 0 >/dev/null
  grep -q "^Current=maldives" /tmp/bcm-smoke/etc/sddm.conf
  rm -rf /tmp/bcm-smoke
  test -f /usr/share/polkit-1/actions/tr.com.blazeos.doctor.policy
  blaze-doctor --help >/dev/null 2>&1
  blaze-doctor explain --list --json | grep -q "GEN-001"
  blaze-doctor explain GEN-001 --lang tr --json | grep -q "\"lang\": \"tr\""
  blaze-doctor explain HW-001 --lang tr --json | grep -q "HW-001"
  { blaze-doctor check --category hardware --json > /tmp/hw-smoke.json || test $? -eq 2; } && grep -q "\"hardware\"" /tmp/hw-smoke.json && rm -f /tmp/hw-smoke.json
  blaze-doctor check --json >/dev/null || true
  rm -rf /tmp/bdoc-smoke
  mkdir -p /tmp/bdoc-smoke/etc /tmp/bdoc-smoke/boot/loader/entries /tmp/bdoc-smoke/var/lib/blaze
  ln -s /nonexistent-dnf-offline /tmp/bdoc-smoke/system-update
  printf "[Theme]\nCurrent=maldives\n" > /tmp/bdoc-smoke/etc/sddm.conf
  blaze-doctor --target-root /tmp/bdoc-smoke --boot-root /tmp/bdoc-smoke/boot --gen-root /tmp/bdoc-smoke/var/lib/blaze/generations fix --all-safe --json > /tmp/bdoc-fix.json
  test ! -e /tmp/bdoc-smoke/system-update && test ! -L /tmp/bdoc-smoke/system-update
  grep -q "^Current=pixie" /tmp/bdoc-smoke/etc/sddm.conf
  blaze-doctor --target-root /tmp/bdoc-smoke verify-audit >/dev/null
  for op in $(python3 -c "import json,sys; d=json.load(open(\"/tmp/bdoc-fix.json\")); print(\" \".join(x[\"op_id\"] for x in reversed(d[\"applied\"]) if x.get(\"op_id\")))"); do
    blaze-doctor --target-root /tmp/bdoc-smoke undo "$op" --json >/dev/null
  done
  test -L /tmp/bdoc-smoke/system-update
  grep -q "^Current=maldives" /tmp/bdoc-smoke/etc/sddm.conf
  blaze-doctor --target-root /tmp/bdoc-smoke verify-audit >/dev/null
  rm -rf /tmp/bdoc-smoke /tmp/bdoc-fix.json
  test -x /usr/libexec/blazeos-system-health
  test -x /usr/libexec/blazeos-mglru-policy
  test -f /usr/share/blazeos/defaults/qos-mglru.conf
  test -f /etc/systemd/zram-generator.conf.d/10-blazeos.conf
  grep -q "compression-algorithm = zstd" /etc/systemd/zram-generator.conf.d/10-blazeos.conf
  test -f /usr/lib/systemd/user/niri.service.d/10-blaze-qos.conf
  test -f /usr/lib/systemd/user/pipewire.service.d/10-blaze-qos.conf
  test -f /usr/lib/systemd/user/wireplumber.service.d/10-blaze-qos.conf
  test -f /etc/systemd/system/akmods.service.d/20-blaze-qos.conf
  /usr/libexec/blazeos-mglru-policy status --json | grep -q "\"default_scheduler\": \"EEVDF\""
  /usr/libexec/blazeos-mglru-policy status --json | grep -q "\"sched_ext_policy\": \"disabled\""
  /usr/bin/blaze-optimize mglru status --json | grep -q "\"target_min_ttl_ms\":"
  akrepd --version | grep -q "1.0.0"
  akrep-privd --version | grep -q "1.0.0"
  akrep-ui --version | grep -q "1.0.0"
  akrepd --oneshot-json | grep -q "\"read_only\": true" || { echo "FATAL: akrepd read_only must be true"; exit 1; }
  test -f /usr/share/akrep/profiles/balanced.toml
  test -f /usr/share/akrep/profiles/developer.toml
  test -f /usr/share/akrep/profiles/gaming.toml
  test -f /usr/share/akrep/profiles/public-network.toml
  echo "--- blaze.repo shipped by blaze-release:"
  cat /usr/share/dnf5/repos.d/blaze.repo
  echo "--- 5.12.1 Pixel clock, Portadora, Portadora macOS (BSM), Freeze-Guard, Cyber AI, BlazeMotion & UniverseStudio smoke checks:"
  test -f /usr/share/blazeos/clock-styles/BlazeClockFace.qml
  test -f /usr/share/fonts/blazeos/CherryBombOne.ttf
  test -f /usr/share/fonts/blazeos/DynaPuff.ttf
  test -f /usr/share/applications/blaze-portadora.desktop
  test -f /usr/lib/systemd/user/blaze-freeze-guard.service
  test -L /usr/lib/systemd/user/graphical-session.target.wants/blaze-freeze-guard.service
  test -x /usr/libexec/blaze-cyber-qemu-bridge
  /usr/libexec/blaze-cyber-qemu-bridge --help >/dev/null 2>&1
  test -x /usr/bin/blaze-motion
  test -x /usr/bin/blaze-motiond
  test -x /usr/bin/blaze-capture
  test -x /usr/bin/blazectl
  test -f /etc/solarui/blaze-motion.kdl
  grep -q "allow-inhibiting=false" /etc/solarui/blaze-motion.kdl
  grep -q "ConditionPathExists=!/run/initramfs/live" /usr/lib/systemd/user/blaze-motiond.service
  test -L /usr/lib/systemd/user/graphical-session.target.wants/blaze-motiond.service
  grep -q "include optional=true \"blaze-motion.kdl\"" /etc/solarui/niri.kdl
  if grep -Eq "^[[:space:]]*include[[:space:]].*/etc/solarui/blaze-motion\.kdl" /etc/solarui/niri.kdl; then echo "FATAL: unconditional system blaze-motion.kdl include found"; exit 1; fi
  grep -q "cpe:/o:blazeos:solarevolution:5.16.0" /usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml
  grep -q "cpe:/o:blazeos:solarevolution:5.15.4" /usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml
  grep -q "cpe:/o:blazeos:solarevolution:5.15.3" /usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml
  grep -q "cpe:/o:blazeos:solarevolution:5.15.0" /usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml
  grep -q "cpe:/o:blazeos:solarevolution:5.14.0" /usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml
  grep -q "cpe:/o:blazeos:solarevolution:5.13.0" /usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml
  grep -q "cpe:/o:blazeos:solarevolution:5.12.10" /usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml
  grep -q "cpe:/o:blazeos:solarevolution:5.12.9" /usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml
  grep -q "cpe:/o:blazeos:solarevolution:5.12.2" /usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml
  grep -q "cpe:/o:blazeos:solarevolution:5.12.1" /usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml
  grep -q "cpe:/o:blazeos:solarevolution:5.11.1" /usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml
  grep -q "cpe:/o:blazeos:solarevolution:5.11.0" /usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml
  grep -q "cpe:/o:blazeos:solarevolution:5.10.4" /usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml
  test -x /usr/bin/universe-motion-studio
  test -f /usr/share/applications/com.blazeos.universemotionstudio.desktop
  test -f /usr/share/icons/hicolor/512x512/apps/com.blazeos.universemotionstudio.png
  if portadora --help >/tmp/portadora-root.log 2>&1; then
    echo "FATAL: portadora MUST reject root execution (ROOT_EXECUTION_BLOCKED)" >&2
    exit 1
  fi
  grep -q "ROOT_EXECUTION_BLOCKED" /tmp/portadora-root.log
  test ! -e /root/.local/share/portadora
  rm -rf /tmp/portadora-verify-user && mkdir -p /tmp/portadora-verify-user && chmod 700 /tmp/portadora-verify-user && chown nobody:nobody /tmp/portadora-verify-user
  python3 -c "import os, subprocess; os.setgid(65534); os.setuid(65534); env=dict(os.environ, HOME=\"/tmp/portadora-verify-user\"); subprocess.run([\"portadora\", \"--help\"], env=env, check=True, stdout=subprocess.DEVNULL); subprocess.run([\"portadora\", \"doctor\", \"--json\"], env=env, stdout=subprocess.DEVNULL)"
  rm -rf /tmp/portadora-verify-user /tmp/portadora-root.log
  test -x /usr/bin/bsm && test -x /usr/bin/bsmd && test -x /usr/bin/bsmlaunch
  test -L /usr/bin/blaze-bsm && test -L /usr/bin/blaze-bsm-fullscreen && test -L /usr/bin/bsm-compositor
  test -f /etc/solarui/blaze-bsm.kdl && test -f /usr/lib/systemd/user/bsmd.service
  test -f /usr/share/applications/blaze-bsm.desktop && test -f /usr/share/applications/blaze-bsm-fullscreen.desktop && test -f /usr/share/applications/blaze-bsm-installer.desktop && test -f /usr/share/icons/hicolor/512x512/apps/blaze-bsm.png
  test -x /usr/libexec/blaze-bsm-webui && test -f /usr/share/blaze-bsm-ui/index.html
  test -x /usr/libexec/blaze-portadora-webui && test -f /usr/share/blaze-portadora-ui/index.html && test -f /usr/share/icons/hicolor/512x512/apps/blaze-portadora.png && test ! -e /usr/share/icons/hicolor/scalable/apps/blaze-portadora.svg
  grep -q "include optional=true \"blaze-bsm.kdl\"" /etc/solarui/niri.kdl
  if bsm --help >/tmp/bsm-root.log 2>&1; then
    echo "FATAL: bsm MUST reject root execution (ROOT_EXECUTION_BLOCKED)" >&2
    exit 1
  fi
  grep -q "ROOT_EXECUTION_BLOCKED" /tmp/bsm-root.log
  rm -rf /tmp/bsm-verify-user && mkdir -p /tmp/bsm-verify-user && chmod 700 /tmp/bsm-verify-user && chown nobody:nobody /tmp/bsm-verify-user
  python3 -c "import json, os, subprocess; os.setgid(65534); os.setuid(65534); env=dict(os.environ, HOME=\"/tmp/bsm-verify-user\"); subprocess.run([\"bsm\", \"--help\"], env=env, check=True, stdout=subprocess.DEVNULL); out=subprocess.check_output([\"bsm\", \"doctor\", \"--json\"], env=env, text=True); data=json.loads(out); assert \"checks\" in data, out"
  rm -rf /tmp/bsm-verify-user /tmp/bsm-root.log
  blaze-freeze-guard --help >/dev/null 2>&1
  blaze-freeze-guard status --json | grep -q "\"enabled\":"
  echo "--- 5.13.0 Power Manager, Shell Transition & Multi-Monitor VRR checks:"
  test -x /usr/libexec/blazeos-power-ctl
  test -f /usr/share/polkit-1/actions/tr.com.blazeos.PowerControl.policy
  test -f /usr/share/polkit-1/rules.d/50-blazeos-power-control.rules
  test -f /usr/share/applications/blaze-power-manager.desktop
  test -f /usr/share/solarui/shell-transition/shell.qml
  grep -q "variable-refresh-rate true" /etc/solarui/niri.kdl
  /usr/bin/solar-shell power status >/dev/null
  echo "--- 5.14.0 Hybrid SolarWallpaper GPU Shaders & 60 FPS Kinetic Bloom checks:"
  grep -q "ShaderEffect" /usr/share/solarui/solarwallpaper-bg/shell.qml
  grep -q "mask: Region" /usr/share/solarui/solarwallpaper-bg/shell.qml
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/prism_squircle.frag.qsb
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/prism_squircle.meta.json
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/prism_squircle.poster.jpg
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/prism_squircle.poster_dark.jpg
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/silk_wave.frag.qsb
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/silk_wave.meta.json
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/silk_wave.poster.jpg
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/silk_wave.poster_light.jpg
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/kinetic_bloom.webm
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/kinetic_bloom_transition.webm
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/kinetic_bloom.meta.json
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/kinetic_bloom.poster.jpg
  echo "--- 5.14.1 Unified SuperWallpaper, Liquid Glass, Super Saturn & Super Earth checks:"
  test -s /usr/share/solarui/solarwallpaper-transition/shell.qml
  grep -q "mask: Region" /usr/share/solarui/solarwallpaper-transition/shell.qml
  grep -q "super_wallpaper" /usr/share/solarui/shell-transition/shell.qml
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/liquid_glass.frag.qsb
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/liquid_glass.meta.json
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/liquid_glass.poster_sapphire.jpg
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/liquid_glass.poster_amber.jpg
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/liquid_glass.poster_violet.jpg
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/liquid_glass.poster_emerald.jpg
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/super_saturn.webm
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/super_saturn_transition.webm
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/super_saturn.meta.json
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/super_saturn.poster.jpg
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/super_earth.webm
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/super_earth_transition.webm
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/super_earth.meta.json
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/super_earth.poster.jpg
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.webm
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime_transition.webm
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.meta.json
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.poster.jpg
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.thumb.jpg
  echo "--- 5.16.0 OS Arena Upgrade (factory snapshot, crash-watch, TPM shield, zero external sockets, sysctl & Btrfs noatime) checks:"
  grep -q "pending-reboot-after-swap" /usr/libexec/blazeos-offline-update
  blaze-recovery --version | grep -q "5.16.0"
  rpm -q libdnf5-plugin-actions
  test -x /usr/bin/blaze-tpm-shield
  /usr/bin/blaze-tpm-shield status --json | grep -q "\"tpm2_present\":"
  /usr/bin/blaze-snapshot factory-status --json | grep -q "\"alias\":\"@factory\""
  /usr/bin/solar-shell crash-watch status --json | grep -q "\"enabled\":"
  test -f /usr/lib/systemd/user/solar-crash-watch.service
  test -L /usr/lib/systemd/user/graphical-session.target.wants/solar-crash-watch.service
  grep -qx "LLMNR=no" /etc/systemd/resolved.conf.d/fallback_dns.conf
  grep -qx "MulticastDNS=no" /etc/systemd/resolved.conf.d/fallback_dns.conf
  grep -qx "kernel.kptr_restrict = 2" /etc/sysctl.d/99-blaze-optimization.conf
  grep -qx "net.core.bpf_jit_harden = 2" /etc/sysctl.d/99-blaze-optimization.conf
  grep -qx '\''dracut_rescue_image="no"'\'' /etc/dracut.conf.d/99-blaze-bere.conf
  test -s /usr/share/solarui/tutorials/circle-to-search-shake.webm
  test -s /usr/share/solarui/tutorials/circle-to-search-shake.jpg
  grep -q "^enabled = false" /usr/share/solarui/defaults/config.toml
  echo "--- identity persistence & releasever=45 checks:"
  rpm -q xdg-desktop-portal xdg-desktop-portal-gtk xdg-desktop-portal-gnome
  if grep -q "^\[Added Associations\]" /usr/share/applications/solarui-mimeapps.list; then echo "FATAL: disallowed [Added Associations] in solarui-mimeapps.list"; exit 1; fi
  grep -qxF "PRETTY_NAME=\"Blaze SolarEvolution 5.16.0\"" /etc/os-release
  grep -qxF "Blaze SolarEvolution release 5.16.0 (SolarEvolution)" /etc/redhat-release
  test -s /usr/share/caelestia/translations/tr_TR.mo
  test -s /usr/share/caelestia/translations/tr.mo
  test -s /usr/lib64/quickshell/qml/Caelestia/lib/libcaelestia-multimedia.so
  test -s /usr/lib64/quickshell/qml/Caelestia/lib/libcaelestia-shaders.so
  test -s /usr/lib64/quickshell/qml/Caelestia/lib/libcaelestia-state.so
  test -s /usr/lib64/quickshell/qml/Caelestia/lib/libcaelestia-i18n.so
  grep -qx "BLAZE_BASE_ID=fedora" /etc/os-release
  grep -qx "BLAZE_BASE_VERSION_ID=45" /etc/os-release
  grep -qx "45" /etc/dnf/vars/releasever
  dnf5 --dump-variables | grep -qx "releasever = 45" || { dnf5 --dump-variables | grep -E "^releasever"; exit 1; }
  grep -qF "excludepkgs=fedora-release*" /etc/dnf/libdnf5.conf.d/10-blaze-identity.conf
  dnf5 check --dependencies
  echo "--- rpm -V first-party suite:"
  rpm -V blaze-sentinel blaze-continuum blaze-house blaze-motion universe-motion-studio blaze-recovery blaze-tools solarui solarui-config solarui-shells solarui-caelestia blaze-oobe blaze-firehub blaze-scap-compat blaze-akrep blaze-akrep-daemon blaze-akrep-ui blaze-release
  echo "--- blaze-akrep upgrade/remove/reinstall roundtrip:"
  rpm -V blaze-akrep-daemon blaze-akrep-ui
  dnf -y -q remove blaze-akrep blaze-akrep-ui blaze-akrep-daemon >/dev/null
  dnf -y -q install blaze-akrep >/dev/null
  rpm -V blaze-akrep blaze-akrep-daemon blaze-akrep-ui
  echo "--- akrep RPM install/remove/reinstall + rpm -V OK!"
  echo "--- blaze-scap-compat offline XML & datastream smoke test:"
  dnf -y -q --setopt=ip_resolve=4 --setopt=fastestmirror=True --setopt=timeout=20 --disablerepo=fedora-cisco-openh264 install scap-security-guide openscap-scanner >/dev/null
  test -s /usr/share/blazeos/scap/ssg-blazeos-fedora45-ds.xml
  oscap info /usr/share/blazeos/scap/ssg-blazeos-fedora45-ds.xml | head -n 12
  oscap xccdf eval --verbose INFO --profile xccdf_org.ssgproject.content_profile_standard --rule xccdf_org.ssgproject.content_rule_rpm_verify_hashes /usr/share/blazeos/scap/ssg-blazeos-fedora45-ds.xml >/tmp/scap_test.log 2>&1 || true
  grep -qE "oval:blazeos-installed_OS_is_solarevolution_fedora45:def:1.*evaluated as true" /tmp/scap_test.log || { tail -n 30 /tmp/scap_test.log; echo "FATAL: blaze-scap-compat OVAL did not evaluate true"; exit 1; }
  grep -qE "Result[[:space:]]+(pass|fail)" /tmp/scap_test.log || { tail -n 30 /tmp/scap_test.log; echo "FATAL: blaze-scap-compat rule returned non-applicable"; exit 1; }
  echo "--- blaze-scap-compat applicability & rule evaluation OK!"
  echo "--- tamper test (must be detected):"
  cp /repo/blaze-sentinel-*.rpm /tmp/x.rpm
  sz=$(stat -c %s /tmp/x.rpm)
  printf X | dd of=/tmp/x.rpm bs=1 seek=$((sz/2)) conv=notrunc 2>/dev/null
  if rpm -K /tmp/x.rpm; then echo UNEXPECTED-PASS; exit 1; else echo tamper-detected-OK; fi
'
