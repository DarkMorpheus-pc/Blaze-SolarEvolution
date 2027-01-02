%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none
%global __requires_exclude ^(/usr/bin/(fish|nu|zsh|bun|node|tsx|ruby|lua)|/bin/fish)$
%global __requires_exclude_from ^/usr/share/(quickshell|ii-icon-pack)/.*$
%global __provides_exclude_from ^/usr/share/(quickshell|ii-icon-pack|icons)/.*$

Name:           solarui-shells
Version:        5.16.0
Release:        1%{?dist}
Summary:        SolarUI Quickshell desktop environments (end4-pC, ii-p3drovfx) and ii-icon-pack
License:        GPL-3.0-or-later
URL:            https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution
Source0:        %{name}-%{version}.tar
BuildArch:      noarch
Requires:       solarui
Requires:       python3
Requires:       hicolor-icon-theme

%description
Packaged BlazeOS Niri ports of end4-pC and ii-p3drovfx (Illogical Impulse P3DROVFX Edition) Quickshell shells, plus the Material You dynamic ii-icon-pack generator and pre-rendered Squircle desktop icon theme.

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar
find %{buildroot}/usr/share/quickshell/end4-pC/scripts %{buildroot}/usr/share/quickshell/ii-p3drovfx/scripts -type f \( -name "*.sh" -o -name "*.py" \) -exec chmod 0755 {} + 2>/dev/null || :
find %{buildroot}/usr/share/ii-icon-pack/scripts -type f -name "*.py" -exec chmod 0755 {} + 2>/dev/null || :
rm -f %{buildroot}/usr/share/icons/ii-icon-pack/.icon-theme.cache %{buildroot}/usr/share/icons/ii-icon-pack/icon-theme.cache
# Deduplicate byte-identical assets via intra-tree hardlinks to keep RPM size compact
python3 - "%{buildroot}/usr/share" <<'PY'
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
/usr/share/quickshell/end4-pC
/usr/share/quickshell/ii-p3drovfx
/usr/share/ii-icon-pack
/usr/share/icons/ii-icon-pack
/usr/share/caelestia/translations/tr_TR.mo
/usr/share/caelestia/translations/tr_Latn_TR.mo

%posttrans
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/ii-icon-pack 2>/dev/null || :
fi

%changelog
* Sat Jan 02 2027 Blaze Release <release@blazeos.com.tr> - 5.16.0-1
- Align solarui-shells lockstep package version to Blaze SolarEvolution 5.16.0
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.4-1
- Align solarui-shells lockstep package version to Blaze SolarEvolution 5.15.4
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.3-1
- Align lockstep shell assets package with Blaze SolarEvolution 5.15.3
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-5
- Align lockstep release with solarui 5.15.2.1-5
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-4
- Add SuperWallpaper Frame 0 lockscreen backdrop hooks to end4-pC and ii-p3drovfx and route end4-pC UserCard lock button via solar-lock
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-3
- Align lockstep release with solarui 5.15.2.1-3
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-2
- Align lockstep release with solarui 5.15.2.1-2
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-1
- Align lockstep shell assets package with SolarUI 5.15.2.1
* Wed Dec 30 2026 Blaze Release <release@blazeos.com.tr> - 5.15.0-1
- Align shell assets package with Blaze SolarEvolution 5.15.0
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.4-1
- Align shell assets package with Blaze SolarEvolution 5.14.4
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.3-1
- Consolidate end4-pC Color Schemes theme-lock/matugen/FileDialog fixes and ii-p3drovfx duplicate-id fix for 5.14.3
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-3
- Fix end4-pC Color Schemes under SOLARUI_THEME_LOCK, add native FileDialog and matugen fallback, fix ii-p3drovfx AppCategoryGrid duplicate root id, and prune dangling symlinks
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-2
- Align release with solarui-config 5.14.2-2 Caelestia Niri hotfix
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-1
- Update Caelestia Turkish translation catalogs (tr_TR.mo, tr_Latn_TR.mo) to complete 873-entry v2.6.0 catalog and align with 5.14.2
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.1-1
- Align with Blaze SolarEvolution 5.14.1 patch release
* Sun Dec 27 2026 Blaze Release <release@blazeos.com.tr> - 5.14.0-1
- Align with Blaze SolarEvolution 5.14.0 feature release
* Sun Dec 27 2026 Blaze Release <release@blazeos.com.tr> - 5.13.0-1
- Align with Blaze SolarEvolution 5.13.0 feature release
* Thu Dec 24 2026 Blaze Release <release@blazeos.com.tr> - 5.12.10-1
- Align with Blaze SolarEvolution 5.12.10
* Wed Dec 23 2026 Blaze Release <release@blazeos.com.tr> - 5.12.9-1
- Align with Blaze SolarEvolution 5.12.9
* Tue Dec 22 2026 Blaze Release <release@blazeos.com.tr> - 5.12.8-1
- Wire live wallpaper backdropSourceItem into end4-pC and ii-p3drovfx lock screens for genuine optical Liquid Glass and Frosted Glass clock shaders and align with Blaze SolarEvolution 5.12.8
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.7-1
- Align with Blaze SolarEvolution 5.12.7
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.6-1
- Align with Blaze SolarEvolution 5.12.6
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.5-1
- Align with Blaze SolarEvolution 5.12.5 (BSM TR/EN WebUI + transparent logo, Blaze Motion F8 hotkey live Niri sync)
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.2-1
- Align solarui-shells with Blaze SolarEvolution 5.12.2
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.1-1
- Align solarui-shells with Blaze SolarEvolution 5.12.1
* Fri Dec 18 2026 Blaze Release <release@blazeos.com.tr> - 5.11.0-1
- Align solarui-shells version with Blaze SolarEvolution 5.11.0
* Wed Dec 16 2026 Blaze Release <release@blazeos.com.tr> - 5.10.4-1
- Align solarui-shells with Blaze SolarEvolution 5.10.4 release series

* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 5.10.3-1
- Align solarui-shells with Blaze SolarEvolution 5.10.3 release series

* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 5.10.2-1
- Align solarui-shells with Blaze SolarEvolution 5.10.2 release series

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.10.1-1
- Align solarui-shells with Blaze SolarEvolution 5.10.1 and integrate shared Pixel BlazeClockFace.qml Loader into ii-p3drovfx and end4-pC lock screens

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.09.4-1
- Fix ii-p3drovfx Niri app launch in search bar, all 12 Qt6 Quickshell.iconPath overload icon bugs, red lock screen (opaque Niri lockscreen with synced wallpaper and clock), blank wallpaper thumbnails, and blank keybinds cheatsheet
- Replace Hyprland and upstream git updater branding in ii-p3drovfx Settings and About pages with SolarUI, Niri, and BlazeHouse
- Deliver comprehensive Turkish localization for ii-p3drovfx (1986 entries), end4-pC (1883 entries), and Caelestia (/usr/share/caelestia/translations/tr_TR.mo and tr_Latn_TR.mo) and fix end4-pC Qt6 iconPath guard and opaque lockscreen

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.09.3-1
- Fix ii-p3drovfx Persistent.qml Qt 6.12 SIGSEGV by converting nested JsonObject property var fields (wallpaper.dimensions, overview.realGnomeAreas) to JSON strings
- Redirect ii-p3drovfx rust-helpers writes to XDG_STATE_HOME on read-only /usr/share installs and suppress unsolicited boot-time downloads

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 5.09.2-1
- Align solarui-shells with Blaze SolarEvolution 5.09.2 hotfix release series (installed automatically via solarui-config Requires)

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 5.09.1-1
- Align solarui-shells with Blaze SolarEvolution 5.09.1 release series and theme-lock hardening across end4-pC and ii-p3drovfx

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 5.08.1-1
- Initial standalone BlazeOS SolarEvolution packaging of Niri-ported end4-pC, P3DROVFX/ii-p3drovfx, and P3DROVFX/ii-icon-pack with intra-tree deduplication
