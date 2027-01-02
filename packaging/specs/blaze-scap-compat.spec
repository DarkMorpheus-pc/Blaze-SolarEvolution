%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none

Name:           blaze-scap-compat
Version:        5.16.0
Release:        1%{?dist}
Summary:        Blaze SolarEvolution CPE/OVAL compatibility adapter for OpenSCAP SSG
License:        GPL-3.0-or-later
URL:            https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution
Source0:        %{name}-%{version}.tar
BuildArch:      noarch
Requires:       python3
Requires:       blaze-release

%description
Preserves upstream Fedora scap-security-guide files untouched while providing
a CPE/OVAL applicability adapter for Blaze SolarEvolution (ID=blazeos,
BLAZE_BASE_ID=fedora, BLAZE_BASE_VERSION_ID=45).

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar
mkdir -p %{buildroot}/usr/share/blazeos/scap
touch %{buildroot}/usr/share/blazeos/scap/ssg-blazeos-fedora45-ds.xml

%post
if [ -x /usr/bin/blazeos-scap-adapt ]; then
    /usr/bin/blazeos-scap-adapt --quiet || :
fi

%triggerin -- scap-security-guide
if [ -x /usr/bin/blazeos-scap-adapt ]; then
    /usr/bin/blazeos-scap-adapt --quiet || :
fi

%files
%attr(0755,root,root) /usr/bin/blazeos-scap-adapt
%dir /usr/share/blazeos/scap
/usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml
%ghost /usr/share/blazeos/scap/ssg-blazeos-fedora45-ds.xml
/usr/share/doc/blaze-scap-compat/README.md

%changelog
* Sat Jan 02 2027 Blaze Release <release@blazeos.com.tr> - 5.16.0-1
- Add Blaze SolarEvolution 5.16.0 CPE applicability entry
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.4-1
- Add Blaze SolarEvolution 5.15.4 CPE applicability entry
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.3-1
- Align Blaze SolarEvolution 5.15.3 CPE 2.3 XSD-valid entry and SCAP adaptor support
* Wed Dec 30 2026 Blaze Release <release@blazeos.com.tr> - 5.15.0-1
- Add Blaze SolarEvolution 5.15.0 CPE 2.3 XSD-valid entry and SCAP adaptor support
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.4-1
- Add Blaze SolarEvolution 5.14.4 CPE 2.3 XSD-valid entry and SCAP adaptor support
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.3-1
- Add Blaze SolarEvolution 5.14.3 CPE 2.3 XSD-valid entry and XXE-safe SCAP adaptor
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-2
- Fix CPE 2.0 dictionary XSD note elements and harden blazeos-scap-adapt XML parser against XXE/DTD attacks
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-1
- Add Blaze SolarEvolution 5.14.2 CPE applicability entry
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.1-1
- Add Blaze SolarEvolution 5.14.1 CPE applicability entry
* Sun Dec 27 2026 Blaze Release <release@blazeos.com.tr> - 5.14.0-1
- Add Blaze SolarEvolution 5.14.0 CPE applicability entry
* Sun Dec 27 2026 Blaze Release <release@blazeos.com.tr> - 5.13.0-1
- Add Blaze SolarEvolution 5.13.0 CPE applicability entry
* Thu Dec 24 2026 Blaze Release <release@blazeos.com.tr> - 5.12.10-1
- Add cpe:/o:blazeos:solarevolution:5.12.10 applicability entry
* Wed Dec 23 2026 Blaze Release <release@blazeos.com.tr> - 5.12.9-1
- Add cpe:/o:blazeos:solarevolution:5.12.9 applicability entry
* Tue Dec 22 2026 Blaze Release <release@blazeos.com.tr> - 5.12.8-1
- Align with Blaze SolarEvolution 5.12.8 (add 5.12.8 SCAP CPE entry)
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.7-1
- Align with Blaze SolarEvolution 5.12.7 (add 5.12.7 SCAP CPE entry)
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.6-1
- Align with Blaze SolarEvolution 5.12.6 (add 5.12.6 SCAP CPE entry)
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.5-1
- Align with Blaze SolarEvolution 5.12.5 (BSM TR/EN WebUI + transparent logo, Blaze Motion F8 hotkey live Niri sync)
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.2-1
- Add Blaze SolarEvolution 5.12.2 SCAP CPE mapping
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.1-1
- Add Blaze SolarEvolution 5.12.1 and 5.11.1 SCAP CPE entries while preserving 5.11.0 and 5.10.x
* Fri Dec 18 2026 Blaze Release <release@blazeos.com.tr> - 5.11.0-1
- Bump Blaze SolarEvolution 5.11.0 SCAP CPE/OVAL version
* Wed Dec 16 2026 Blaze Release <release@blazeos.com.tr> - 5.10.4-1
- Add Blaze SolarEvolution 5.10.4 CPE entry and align OpenSCAP compatibility adapter

* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 5.10.3-1
- Add Blaze SolarEvolution 5.10.3 CPE entry and align OpenSCAP compatibility adapter

* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 5.10.2-1
- Add Blaze SolarEvolution 5.10.2 CPE entry while preserving 5.10.1 and earlier backwards compatibility

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.10.1-1
- Add Blaze SolarEvolution 5.10.1 and 5.10 CPE entries while preserving 5.09.4 and earlier backwards compatibility

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.09.4-1
- Align blaze-scap-compat CPE identity with Blaze SolarEvolution 5.09.4 while preserving 5.09.3 backwards compatibility

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.09.3-1
- Align blaze-scap-compat CPE identity with Blaze SolarEvolution 5.09.3

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 5.09.2-1
- Add Blaze SolarEvolution 5.09.2 CPE entry while preserving 5.09.1, 5.09, 5.07.1, 5.07, 5.06.2, 5.06.1, 5.06, 5.05.1, and 5.05 compatibility

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 5.09.1-1
- Add Blaze SolarEvolution 5.09.1 and 5.09 CPE entries while preserving 5.07.1, 5.07, 5.06.2, 5.06.1, 5.06, 5.05.1, and 5.05 compatibility

* Sat Dec 12 2026 Blaze Release <release@blazeos.com.tr> - 5.07.1-1
- Add Blaze SolarEvolution 5.07.1 and 5.07 CPE entries while preserving 5.06.2, 5.06.1, 5.06, 5.05.1, and 5.05 compatibility

* Fri Dec 11 2026 Blaze Release <release@blazeos.com.tr> - 5.06.2-1
- Add Blaze SolarEvolution 5.06.2 CPE entry while preserving 5.06.1, 5.06, 5.05.1, and 5.05 compatibility

* Thu Dec 10 2026 Blaze Release <release@blazeos.com.tr> - 5.06.1-1
- Add Blaze SolarEvolution 5.06.1 and 5.06 CPE entries while preserving 5.05.1 compatibility

* Tue Nov 24 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-1
- Add BlazeOS CPE/OVAL SCAP adapter preserving upstream scap-security-guide
