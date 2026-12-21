#!/usr/bin/env bash
# Build, sign and index the Blaze RPM repository.
#
#   packaging/build-rpms.sh            # build everything into packaging/out/repo
#
# Host needs: bash, tar, podman, python3 and the Blaze signing key in
#   $BLAZE_GNUPGHOME (default ~/.blaze-signing). The private key never enters git.
# Everything RPM related runs inside a Fedora container, so the host distribution
# does not matter.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(dirname "$HERE")"
OVERLAY="$ROOT/blazeos_custom_apps"
OUT="$HERE/out"
GNUPGHOME_HOST="${BLAZE_GNUPGHOME:-$HOME/.blaze-signing}"
FEDORA_IMAGE="${FEDORA_IMAGE:-registry.fedoraproject.org/fedora:45}"
KEYID="${BLAZE_KEYID:-Blaze Release}"

[ -d "$GNUPGHOME_HOST" ] || { echo "missing signing keyring: $GNUPGHOME_HOST" >&2; exit 1; }

rm -rf "$OUT"
mkdir -p "$OUT/SOURCES" "$OUT/repo"

echo "==> staging source tarballs from overlay"
python3 - "$HERE" "$OVERLAY" "$OUT/SOURCES" <<'PY'
import json, os, subprocess, sys
here, overlay, dest = sys.argv[1:4]
for p in json.load(open(os.path.join(here, 'packages.json'))):
    paths = [f.lstrip('/') for f in p['files']]
    if p.get('icons'):
        for root, _, names in os.walk(os.path.join(overlay, 'usr/share/icons/hicolor')):
            for n in names:
                if n == 'blaze-house.png':
                    paths.append(os.path.relpath(os.path.join(root, n), overlay))
    for rel in paths:
        if not os.path.lexists(os.path.join(overlay, rel)):
            sys.exit(f"{p['name']}: missing in overlay: {rel}")
    tar = os.path.join(dest, f"{p['name']}-{p['ver']}.tar")
    subprocess.check_call(['tar', '-C', overlay, '--owner=0', '--group=0', '--numeric-owner',
                           '--exclude=__pycache__', '--exclude=*.pyc', '--exclude=.env*',
                           '--exclude=.git*', '--exclude=*.map', '--exclude=*.log', '-cf', tar] + paths)
    print('  ', os.path.basename(tar))
PY
cp "$HERE/blaze.repo" "$HERE/keys/RPM-GPG-KEY-blaze" "$OUT/SOURCES/"
cp "$HERE/specs/"*.spec "$OUT/"

echo "==> building, signing and indexing inside $FEDORA_IMAGE"
CA_TMP=""
CA_ARGS=()
if [ -d /etc/pki/ca-trust/source/anchors ] && ls /etc/pki/ca-trust/source/anchors/*.crt >/dev/null 2>&1; then
  CA_TMP="$(mktemp -d)"
  cp -a /etc/pki/ca-trust/source/anchors/*.crt "$CA_TMP/"
  CA_ARGS=(-v "$CA_TMP:/host-ca-anchors:ro,Z")
  trap 'rm -rf "$CA_TMP"' EXIT
fi
podman run --rm \
  "${CA_ARGS[@]}" \
  -v "$OUT:/work:Z" \
  -v "$GNUPGHOME_HOST:/gnupg:Z" \
  -e KEYID="$KEYID" \
  "$FEDORA_IMAGE" bash -euo pipefail -c '
    if [ -d /host-ca-anchors ]; then cp -a /host-ca-anchors/*.crt /etc/pki/ca-trust/source/anchors/ && update-ca-trust; fi
    dnf -y -q --setopt=ip_resolve=4 --setopt=fastestmirror=True --setopt=timeout=20 --setopt=install_weak_deps=False --disablerepo=fedora-cisco-openh264 install rpm-build rpm-sign createrepo_c gnupg2 rpmlint systemd-rpm-macros >/dev/null
    export GNUPGHOME=/tmp/gnupg; cp -a /gnupg /tmp/gnupg; chmod 700 /tmp/gnupg
    cat > ~/.rpmmacros <<EOF
%dist .blaze
%_topdir /work/rpmbuild
%_sourcedir /work/SOURCES
%_gpg_name $KEYID
%_gpg_path /tmp/gnupg
EOF
    mkdir -p /work/rpmbuild/{BUILD,RPMS,SRPMS}
    for spec in /work/*.spec; do rpmbuild -bb "$spec" >/work/$(basename "$spec" .spec).build.log 2>&1 || { tail -30 /work/$(basename "$spec" .spec).build.log; exit 1; }; done
    find /work/rpmbuild/RPMS -name "*.rpm" -exec cp {} /work/repo/ \;
    rpmsign --addsign /work/repo/*.rpm
    rpm --import /work/SOURCES/RPM-GPG-KEY-blaze
    for rpm_file in /work/repo/*.rpm; do
      rpm -K "$rpm_file" | grep -q "digests signatures OK" || { echo "FATAL: signature verify failed: $rpm_file" >&2; exit 1; }
      sig="$(rpm -qp --qf "%{OPENPGP:pgpsig}|%{SIGPGP:pgpsig}|%{RSAHEADER:pgpsig}|%{DSAHEADER:pgpsig}" "$rpm_file")"
      if [[ "$sig" == "(none)|(none)|(none)|(none)" ]]; then
        echo "FATAL: unsigned RPM detected after rpmsign: $rpm_file" >&2
        exit 1
      fi
      if rpm -qp --scripts "$rpm_file" 2>/dev/null | grep -Eq "^[[:space:]]*%[a-zA-Z_]+"; then
        echo "FATAL: unexpanded RPM macro in scriptlet of $rpm_file" >&2
        exit 1
      fi
    done
    createrepo_c -q /work/repo
    gpg --batch --yes --pinentry-mode loopback -u "$KEYID" --detach-sign --armor /work/repo/repodata/repomd.xml
    cp /work/SOURCES/RPM-GPG-KEY-blaze /work/repo/RPM-GPG-KEY-blaze
    rpmlint /work/repo/*.rpm > /work/rpmlint.txt 2>&1 || true
  '
echo "==> done"
ls -lh "$OUT/repo"
