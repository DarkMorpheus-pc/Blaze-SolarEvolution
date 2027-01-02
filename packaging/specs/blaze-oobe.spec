%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none
# Binary repack of artefacts built from the repositories listed in SOURCES.md
Name:           blaze-oobe
Version:        5.16.0
Release:        1%{?dist}
Summary:        BlazeOS Out-Of-Box Experience first-boot wizard
License:        GPL-3.0-or-later
URL:            https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution
Source0:        %{name}-%{version}.tar
BuildArch:      noarch
Requires:       python3

%description
Token-authenticated first-boot setup assistant and post-OOBE hygiene helper.

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar

%files
/usr/bin/blaze-setup
/usr/share/blaze-setup
/usr/libexec/blaze-oobe-session
/usr/libexec/blazeos-oobe-hygiene
%config(missingok) /etc/sddm.conf.d/00-blaze-oobe.conf
%config(missingok) /usr/share/wayland-sessions/blaze-oobe.desktop
%config(missingok) %attr(0440,root,root) /etc/sudoers.d/99-blaze-setup

%changelog
* Sat Jan 02 2027 Blaze Release <release@blazeos.com.tr> - 5.16.0-1
- Align blaze-oobe package version to Blaze SolarEvolution 5.16.0
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.4-1
- Align blaze-oobe package version to Blaze SolarEvolution 5.15.4
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.3-1
- Add OOBE keybinding presets (BlazeOS, Windows lone-Super tap, Hyprland, macOS, GNOME/KDE), real shell preview gallery, warmer copy, and SDDM Niri/Weston keymap sync (B-05)
* Wed Dec 30 2026 Blaze Release <release@blazeos.com.tr> - 5.15.0-1
- Align OOBE package metadata with Blaze SolarEvolution 5.15.0
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.4-1
- Clean up fallback XDG runtime mkdtemp directory on exit in blaze-setup and align with Blaze SolarEvolution 5.14.4
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.3-1
- Align with Blaze SolarEvolution 5.14.3 security audit hardening (blaze-setup mkdtemp) and Qt 6.12 ISO parity
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-2
- Replace predictable /tmp/blaze-setup runtime fallback with mkdtemp 0700 directory
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-1
- Align with Blaze SolarEvolution 5.14.2 patch release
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
- Align with Blaze SolarEvolution 5.12.8 (optical Liquid/Frosted Glass clock shaders & FireHub 5.05.1-5 reliability overhaul)
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.7-1
- Align with Blaze SolarEvolution 5.12.7 (Pure-Rust Portadora WebUI & Blaze Motion 0.1.0-4)
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.6-1
- Align with Blaze SolarEvolution 5.12.6 (Portadora AUR Bridge WebKitGTK 6.0 WebUI & Universe Motion Studio 0.1.0-7)
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.5-1
- Align with Blaze SolarEvolution 5.12.5 (BSM TR/EN WebUI + transparent logo, Blaze Motion F8 hotkey live Niri sync)
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.2-1
- Align blaze-oobe with Blaze SolarEvolution 5.12.2
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.1-1
- Align blaze-oobe with Blaze SolarEvolution 5.12.1
* Fri Dec 18 2026 Blaze Release <release@blazeos.com.tr> - 5.11.0-1
- Bump Blaze SolarEvolution 5.11.0 release metadata
* Wed Dec 16 2026 Blaze Release <release@blazeos.com.tr> - 5.10.4-1
- Align blaze-oobe with Blaze SolarEvolution 5.10.4 release series

* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 5.10.3-1
- Harden blaze-setup with peer-UID + non-zero inode check, single-use BOOT_NONCE 303 cookie, chpasswd newline/NUL injection block, bounded Content-Length, and add ii-p3drovfx shell option

* Sat Dec 05 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-4
- Eliminate plaintext Wi-Fi PSK command-line exposure in blaze-setup by writing mode 0600 NetworkManager keyfiles via stdin pipe; eliminate ?token= query parameter from browser argv via HttpOnly SameSite=Strict loopback session cookie with Host/Origin validation
- Replace Microsoft 4-pane blue SVG in We10X OOBE card with an original classic desktop/taskbar SVG and add bilingual (TR/EN) GNU GPL-3.0 / AS-IS and zero-telemetry privacy acknowledgement checkbox
* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-3
- Align post-install OOBE (blaze-setup) with unified BlazeOS appearance engine: stop exporting static GTK_THEME in .bashrc, write chosen Light/Dark preset into ~/.config/solarui/config.toml, preserve Moga-Cursor (32px) and DM Sans 10 with Colloid-Grey and adw-gtk3 defaults, and invoke solar-shell sync-appearance
* Fri Nov 27 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-2
- Use Adwaita icon theme fallback in OOBE GTK/dconf baseline when Papirus-Dark is not installed
* Tue Nov 24 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-1
- Track one-shot OOBE SDDM/sudoers drop-ins with missingok and harden post-OOBE transition
* Wed Nov 18 2026 Blaze Release <release@blazeos.com.tr> - 5.05-1
- Initial RPM packaging of BlazeOS OOBE for the Blaze repository
