%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none
# Binary repack of artefacts built from https://github.com/DarkMorpheus-pc/Universe-Studio
Name:           universe-motion-studio
Version:        0.1.0
Release:        7%{?dist}
Summary:        Universe Motion Studio (Blaze Studio) local multi-language IDE
License:        MIT
URL:            https://github.com/DarkMorpheus-pc/Universe-Studio
Source0:        %{name}-%{version}.tar
ExclusiveArch:  x86_64 aarch64
Requires:       webkit2gtk4.1
Requires:       gtk3
Requires:       git

%description
Universe Motion Studio (Blaze Studio) is an offline-first local IDE built
with Rust, Tauri 2, Monaco Editor, Tree-sitter, LSP, GDB/MI, and Blaze AI
Motion integration for BlazeOS SolarEvolution.

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar

%files
%dir /usr/share/licenses/universe-motion-studio
%license /usr/share/licenses/universe-motion-studio/LICENSE
/usr/bin/universe-motion-studio
/usr/share/applications/com.blazeos.universemotionstudio.desktop
/usr/share/icons/hicolor/512x512/apps/com.blazeos.universemotionstudio.png

%changelog
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 0.1.0-7
- Update Universe Motion Studio with full-pane live browser preview (overlay buffers, device modes, inspect-to-line, console drawer, freeform save guard), Monaco Dosyalarda sec asset picker, and zero-home-path CFLAGS remapping
* Fri Dec 18 2026 Blaze Release <release@blazeos.com.tr> - 0.1.0-6
- Initial BlazeOS SolarEvolution 5.11.0 signed first-party RPM package
- Enforces strict SHA-256 pinned Tauri WebView CSP, stripped binary, and remapped build paths
