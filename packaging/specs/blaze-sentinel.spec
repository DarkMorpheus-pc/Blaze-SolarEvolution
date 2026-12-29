%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none
# Binary repack of artefacts built from the repositories listed in SOURCES.md
Name:           blaze-sentinel
Version:        0.3.1
Release:        7%{?dist}
Summary:        Blaze Sentinel security posture inspector
License:        MIT or GPL-3.0-or-later
URL:            https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution
Source0:        %{name}-%{version}.tar
ExclusiveArch:  x86_64 aarch64

%description
Reports SELinux/AppArmor state, Secure Boot, kernel lockdown, firewall and kernel hardening sysctls; supports --json and verify exit codes.

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar

%files
/usr/bin/blaze-sentinel
/etc/systemd/system/blaze-sentinel.service

%changelog
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 0.3.1-7
- Harden blaze-sentinel.service systemd sandboxing (PrivateNetwork, ProtectProc, RestrictNamespaces, SystemCallFilter)
* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 0.3.1-6
- Harden blaze-sentinel.service with ProtectSystem=strict, StateDirectory=blaze, UnsetEnvironment=HOME, NoNewPrivileges, and MemoryDenyWriteExecute

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 0.3.1-5
- Run canary attack simulation on an isolated temp file so live /var/lib/blaze/.blaze_canary is never corrupted
* Wed Dec 09 2026 Blaze Release <release@blazeos.com.tr> - 0.3.1-4
- Fix priority inversion on blaze-sentinel.service (Nice=-5 -> Nice=19) and add background CPUWeight/IOWeight/MemoryHigh limits
* Thu Nov 26 2026 Blaze Release <release@blazeos.com.tr> - 0.3.1-3
- Refresh stripped blaze-sentinel binary for 5.05.1-2 repository release
* Tue Nov 24 2026 Blaze Release <release@blazeos.com.tr> - 0.3.1-2
- Own /etc/systemd/system/blaze-sentinel.service cleanly in RPM payload
* Thu Nov 19 2026 Blaze Release <release@blazeos.com.tr> - 0.3.1-1
- Fail-closed SHA-256 canary verification and unified CLI posture/JSON handling

* Mon Oct 26 2026 Blaze Release <release@blazeos.com.tr> - 0.3.0-1
- Initial RPM packaging of blaze-sentinel for the Blaze repository
