%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none
%global __requires_exclude_from ^/opt/FireHub/.*$
%global __provides_exclude_from ^/opt/FireHub/.*$

Name:           blaze-firehub
Version:        5.05.1
Release:        7%{?dist}
Summary:        FireHub unified application store and update companion for BlazeOS
License:        GPL-3.0-or-later
URL:            https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution
Source0:        %{name}-%{version}.tar
# Kept x86_64-only until upstream Blaze-Fire-Hub publishes a native Electron arm64 dist.
ExclusiveArch:  x86_64
Requires:       gtk3
Requires:       nss
Requires:       alsa-lib
Requires:       libX11

%description
Production packaging of FireHub (/opt/FireHub, desktop entry, MIME association,
and application icon), excluding local development caches and environment secrets.

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar
find %{buildroot}/opt/FireHub -name '.env*' -o -name '.git*' -o -name '*.log' -o -name '*.map' -delete 2>/dev/null || :
chmod 0755 %{buildroot}/usr/bin/firehub %{buildroot}/opt/FireHub/firehub 2>/dev/null || :
chmod 4755 %{buildroot}/opt/FireHub/chrome-sandbox 2>/dev/null || :

%files
/opt/FireHub
%attr(0755,root,root) /usr/bin/firehub
/usr/share/applications/firehub.desktop
/usr/share/mime/packages/firehub.xml
/usr/share/icons/hicolor/512x512/apps/firehub.png

%changelog
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-7
- Enforce shared typeof appId === string review validation across addReview/deleteReview with live unit coverage

* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-6
- Guard Firestore collection()/doc() calls against null db/auth in offline/uninitialized mode (eliminating Expected first argument to collection() errors)
- Force ozone-platform=wayland in electron/main.js when WAYLAND_DISPLAY is set without DISPLAY and disable GPU sandbox when /dev/dri/renderD128 is absent

* Tue Dec 22 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-5
- Eliminate all sudo/pkexec invocations of rootless portadora (fixing ROOT_EXECUTION_BLOCKED errors on install and uninstall); route all BlazeOS/Fedora system RPMs through DNF and local .blz packages through rootless /usr/bin/portadora
- Add live multi-method detection (system RPM, rootless Portadora, Flatpak --user and --system), rpm -qf owning package resolution with protected core RPM safety guard, ordered multi-step uninstall plans with post-removal verification, and system-scope Flatpak update support
- Fix 10 broken catalog Flathub IDs/RPMs/URLs, add Mullvad CDN allowlist, and dispatch live firehub:installed-changed UI sync events

* Sun Dec 06 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-4
- Ship updated FireHub app.asar with mandatory KVKK privacy/terms consent gate, strict account review erasure, blazeos.com.tr external URL allowlist, and Morpheus Studio attribution

* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-3
- Fix 64KB stdout pipe deadlock on Steam and large Flatpak/DNF5 installs via unified streaming process helper, add live progress percentage streaming, Fedora-to-Flathub fallback, and local RPM Fedora version compatibility warnings

* Fri Nov 27 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-2
- Eliminate all synchronous spawnSync calls in FireHub Electron main process, add single-flight Flatpak cache and batch checkInstalled IPC, and use fast esbuild production minification

* Tue Nov 24 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-1
- Initial clean RPM packaging of FireHub without secrets or dev caches
