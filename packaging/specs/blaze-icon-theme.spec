%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none

Name:           blaze-icon-theme
Version:        1.0.0
Release:        1%{?dist}
Summary:        Neutral Colloid-Grey desktop icon theme pair for BlazeOS
License:        GPL-3.0-or-later
URL:            https://github.com/vinceliuice/Colloid-icon-theme
Source0:        %{name}-%{version}.tar
BuildArch:      noarch
Requires:       adwaita-icon-theme
Requires:       hicolor-icon-theme

%description
Neutral graphite Colloid-Grey, Colloid-Grey-Light, and Colloid-Grey-Dark desktop
icon themes packaged for BlazeOS SolarEvolution with Adwaita and hicolor fallback.

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar
# Deduplicate byte-identical SVG assets via intra-tree hardlinks to keep RPM size minimal
python3 - "%{buildroot}/usr/share/icons" <<'PY'
import hashlib, os, stat, sys
root = sys.argv[1]
if os.path.isdir(root):
    seen = {}
    for dp, _dns, fns in os.walk(root):
        for fn in sorted(fns):
            p = os.path.join(dp, fn)
            st = os.lstat(p)
            if not stat.S_ISREG(st.st_mode) or st.st_size < 128:
                continue
            h = hashlib.sha256()
            with open(p, "rb") as fh:
                for chunk in iter(lambda: fh.read(65536), b""):
                    h.update(chunk)
            key = (st.st_size, st.st_mode & 0o7777, h.hexdigest())
            if key in seen:
                os.unlink(p)
                os.link(seen[key], p)
            else:
                seen[key] = p
PY

%files
/usr/share/icons/Colloid-Grey
/usr/share/icons/Colloid-Grey-Light
/usr/share/icons/Colloid-Grey-Dark
/usr/share/licenses/blaze-icon-theme

%posttrans
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    for d in /usr/share/icons/Colloid-Grey /usr/share/icons/Colloid-Grey-Light /usr/share/icons/Colloid-Grey-Dark; do
        [ -d "$d" ] && gtk-update-icon-cache -q -t -f "$d" 2>/dev/null || :
    done
fi

%changelog
* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 1.0.0-1
- Initial standalone BlazeOS packaging of upstream Colloid-icon-theme grey variant (commit ceac6608ecd0e40025cbc2ebbd32bf0e0f4ebc6a, GPL-3.0) with Adwaita/hicolor fallback and intra-tree SVG deduplication
