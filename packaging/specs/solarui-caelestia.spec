%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none
%global __brp_check_rpaths %{nil}
%global __requires_exclude ^(libcava\.so\.1|libcaelestia-[a-z0-9]+\.so).*$
%global __provides_exclude_from ^/usr/lib64/quickshell/qml/Caelestia/.*$

Name:           solarui-caelestia
Version:        5.16.0
Release:        1%{?dist}
Summary:        Caelestia Shell v2.6.0 Qt6 QML plugins and Turkish catalog for SolarUI
License:        GPL-3.0-or-later
URL:            https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution
Source0:        %{name}-%{version}.tar
ExclusiveArch:  x86_64
Requires:       solarui = %{version}-%{release}
Requires:       qt6-qtbase
Requires:       qt6-qtdeclarative
Requires:       qt6-qtmultimedia

%description
BlazeOS Fedora 45 (Qt 6.12) build of Caelestia Shell v2.6.0 C++ QML plugins
(including Multimedia, Shaders, State, and I18n modules) with embedded and
filesystem Turkish (tr) translations, Niri IPC adaptation, and Weather privacy
hardening.

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar

%files
/usr/lib64/libcaelestia-i18n.so
/usr/lib64/quickshell/libcaelestia-blobs.so
/usr/lib64/quickshell/libcaelestia-components.so
/usr/lib64/quickshell/libcaelestia-config.so
/usr/lib64/quickshell/libcaelestia-core.so
/usr/lib64/quickshell/libcaelestia-i18n.so
/usr/lib64/quickshell/libcaelestia-images.so
/usr/lib64/quickshell/libcaelestia-models.so
/usr/lib64/quickshell/libcaelestia-multimedia.so
/usr/lib64/quickshell/libcaelestia-services.so
/usr/lib64/quickshell/libcaelestia-settings.so
/usr/lib64/quickshell/libcaelestia-shaders.so
/usr/lib64/quickshell/libcaelestia-state.so
/usr/lib64/quickshell/libcava.so.1
/usr/lib64/quickshell/libcava.so.1.0.0
/usr/lib64/quickshell/qml/Caelestia
/usr/share/caelestia/translations/tr.mo

%changelog
* Sat Jan 02 2027 Blaze Release <release@blazeos.com.tr> - 5.16.0-1
- Align solarui-caelestia lockstep package version to Blaze SolarEvolution 5.16.0
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.4-1
- Align solarui-caelestia lockstep package version to Blaze SolarEvolution 5.15.4
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.3-1
- Align lockstep Caelestia plugins package with Blaze SolarEvolution 5.15.3
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-5
- Align lockstep release with solarui 5.15.2.1-5
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-4
- Align lockstep release with solarui 5.15.2.1-4
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-3
- Align lockstep release with solarui 5.15.2.1-3
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-2
- Align lockstep release with solarui 5.15.2.1-2
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-1
- Align lockstep Requires with solarui 5.15.2.1-1
* Wed Dec 30 2026 Blaze Release <release@blazeos.com.tr> - 5.15.0-1
- Align lockstep Requires with solarui 5.15.0-1
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.4-1
- Align lockstep Requires with solarui 5.14.4-1
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.3-1
- Package Fedora 45 sndio-free libcava.so.1.0.0 alongside Caelestia Qt 6.12 plugins and align lockstep Requires with solarui 5.14.3-1
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-3
- Align lockstep Requires with solarui 5.14.2-3
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-2
- Align lockstep Requires with solarui 5.14.2-2 Caelestia Niri hotfix
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-1
- Initial standalone x86_64 RPM packaging of Caelestia Shell v2.6.0 Qt6 QML plugins (including Multimedia, Shaders, State, I18n) and complete 873-entry Turkish catalog for Blaze SolarEvolution 5.14.2
