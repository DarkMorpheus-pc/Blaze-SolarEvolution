#!/usr/bin/env bash
# Install the freshly built packages from the signed local repo into a clean Fedora
# container, with gpgcheck and repo_gpgcheck enabled, and smoke-test them.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
FEDORA_IMAGE="${FEDORA_IMAGE:-registry.fedoraproject.org/fedora:45}"

CA_TMP=""
CA_ARGS=()
if [ -d /etc/pki/ca-trust/source/anchors ] && ls /etc/pki/ca-trust/source/anchors/*.crt >/dev/null 2>&1; then
  CA_TMP="$(mktemp -d)"
  cp -a /etc/pki/ca-trust/source/anchors/*.crt "$CA_TMP/"
  CA_ARGS=(-v "$CA_TMP:/host-ca-anchors:ro,Z")
  trap 'rm -rf "$CA_TMP"' EXIT
fi
podman run --rm "${CA_ARGS[@]}" -v "$HERE/out/repo:/repo:ro,Z" "$FEDORA_IMAGE" bash -euo pipefail -c '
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
  dnf -y -q --setopt=ip_resolve=4 --setopt=fastestmirror=True --setopt=timeout=20 --disablerepo=fedora-cisco-openh264 install blaze-release blaze-sentinel blaze-tools blaze-recovery blaze-continuum blaze-house blaze-motion universe-motion-studio solarui solarui-config solarui-shells blaze-oobe blaze-firehub blaze-scap-compat blaze-akrep 2>&1 | tail -8
  echo "--- installed:"
  rpm -q blaze-release blaze-sentinel blaze-tools blaze-recovery blaze-continuum blaze-house blaze-motion universe-motion-studio solarui solarui-config solarui-shells blaze-oobe blaze-firehub blaze-scap-compat blaze-akrep blaze-akrep-daemon blaze-akrep-ui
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
  echo "--- identity persistence & releasever=45 checks:"
  grep -qxF "PRETTY_NAME=\"Blaze SolarEvolution 5.12.9\"" /etc/os-release
  grep -qxF "Blaze SolarEvolution release 5.12.9 (SolarEvolution)" /etc/redhat-release
  test -s /usr/share/caelestia/translations/tr_TR.mo
  grep -qx "BLAZE_BASE_ID=fedora" /etc/os-release
  grep -qx "BLAZE_BASE_VERSION_ID=45" /etc/os-release
  grep -qx "45" /etc/dnf/vars/releasever
  dnf5 --dump-variables | grep -qx "releasever = 45" || { dnf5 --dump-variables | grep -E "^releasever"; exit 1; }
  grep -qF "excludepkgs=fedora-release*" /etc/dnf/libdnf5.conf.d/10-blaze-identity.conf
  dnf5 check --dependencies
  echo "--- rpm -V first-party suite:"
  rpm -V blaze-sentinel blaze-continuum blaze-house blaze-motion universe-motion-studio blaze-recovery blaze-tools solarui solarui-config solarui-shells blaze-oobe blaze-firehub blaze-scap-compat blaze-akrep blaze-akrep-daemon blaze-akrep-ui blaze-release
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
