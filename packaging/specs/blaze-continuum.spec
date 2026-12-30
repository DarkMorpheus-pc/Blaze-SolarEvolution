%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none
# Binary repack of artefacts built from the repositories listed in SOURCES.md
Name:           blaze-continuum
Version:        0.1.0
Release:        2%{?dist}
Summary:        Blaze Continuum stateful session teleportation (experimental)
License:        MIT or GPL-3.0-or-later
URL:            https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution
Source0:        %{name}-%{version}.tar
ExclusiveArch:  x86_64 aarch64
Requires:       criu
Requires:       python3-gobject
Requires:       gtk4

%description
CRIU based freeze/restore of a window or session into a .blz-state capsule and LAN transfer over BCTP/1, with a Ghost Overlay surface. Experimental.

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar

%files
/usr/bin/blaze-continuum
/usr/bin/blaze-ghost-overlay

%changelog
* Sat Dec 05 2026 Blaze Release <release@blazeos.com.tr> - 0.1.0-2
- Rebuild stripped blaze-continuum binary with --remap-path-prefix to remove developer home paths from panic/debug symbols
* Mon Oct 26 2026 Blaze Release <release@blazeos.com.tr> - 0.1.0-1
- Initial RPM packaging of blaze-continuum for the Blaze repository
