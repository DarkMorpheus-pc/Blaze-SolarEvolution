%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none
# Binary repack of artefacts built from the repositories listed in SOURCES.md
Name:           blaze-house
Version:        2.1.1
Release:        1%{?dist}
Summary:        BlazeHouse system control center
License:        GPL-3.0-or-later
URL:            https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution
Source0:        %{name}-%{version}.tar
ExclusiveArch:  x86_64 aarch64

%description
Tauri v2 system control center (displays, storage, optimization, ZRAM, GitHub update channel and major release upgrades).

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar

%files
/usr/bin/blaze-house
/usr/share/applications/blaze-house.desktop
/usr/share/icons/hicolor/*/apps/blaze-house.png

%changelog
* Thu Dec 10 2026 Blaze Release <release@blazeos.com.tr> - 2.1.1-1
- Query installed RPM versions via batched rpm -q during DNF5 update checks (replaces placeholder text with actual installed -> new version pairs)
- Render full dynamic VERSION_ID from /etc/os-release in the HomeView hero banner instead of hardcoded 5.05

* Thu Dec 03 2026 Blaze Release <release@blazeos.com.tr> - 2.1.0-4
- Eliminate BlazeHouse startup lag and DNF5 repo lock contention: pass --skip-file-locks and bounded mirror timeouts (--setopt=timeout=12 --setopt=retries=2) with hard subprocess timeouts, batch rpm -q EVR comparison with targeted [blaze]-only refresh, decouple fast GitHub channel display from DNF5 checks, skip heavy recursive du scans and network dnf5 runs on app launch, and fix offline update progress freezes (race child exit against pipe readers to defeat orphan gpg-agent FDs, throttle IPC emits, and persist backend job status with periodic UI heartbeat)
* Wed Dec 02 2026 Blaze Release <release@blazeos.com.tr> - 2.1.0-3
- Add 7-click secret Blaze the Cat offline update mode and trigger probability settings card in Updates view
* Fri Nov 27 2026 Blaze Release <release@blazeos.com.tr> - 2.1.0-2
- Pass --assumeyes and --refresh on Fedora DNF5 check-upgrade so repo_gpgcheck=1 imports local Blaze GPG keys cleanly for unprivileged users and forces fresh metadata when channel.json has newer packages
* Mon Nov 23 2026 Blaze Release <release@blazeos.com.tr> - 2.1.0-1
- Add GitHub update channel integration and major Fedora release upgrade workflow
* Mon Oct 26 2026 Blaze Release <release@blazeos.com.tr> - 2.0.0-1
- Initial RPM packaging of blaze-house for the Blaze repository
