%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none
# Binary repack of artefacts built from https://github.com/DarkMorpheus-pc/BlazeMotion
Name:           blaze-motion
Version:        0.1.0
Release:        7%{?dist}
Summary:        Blaze Motion game clip recorder and desktop studio
License:        Apache-2.0
URL:            https://github.com/DarkMorpheus-pc/BlazeMotion
Source0:        %{name}-%{version}.tar
ExclusiveArch:  x86_64 aarch64
Requires:       webkit2gtk4.1
Requires:       gtk3
Requires:       pipewire-libs
Requires:       libva
Requires:       /usr/bin/ffmpeg

%description
Blaze Motion (Capture the moment with Blaze!) is a zero-polling Wayland,
PipeWire, and VA-API game clip recorder and native Tauri 2 desktop studio
for BlazeOS SolarUI (Niri). Ships with the background replay daemon
(blaze-motiond), isolated DMA-BUF capture helper (blaze-capture), CLI
(blazectl), system default Niri hotkeys, and Live-ISO-safe systemd user unit.

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar

%files
/usr/bin/blaze-motion
/usr/bin/blaze-motiond
/usr/bin/blaze-capture
/usr/bin/blazectl
%config(noreplace) /etc/solarui/blaze-motion.kdl
/usr/lib/systemd/user/blaze-motiond.service
/usr/lib/systemd/user/graphical-session.target.wants/blaze-motiond.service
/usr/share/applications/blaze-motion.desktop
/usr/share/icons/hicolor/scalable/apps/blaze-motion.svg

%changelog
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 0.1.0-7
- Support combined blazectl status --json --exit-code flag ordering cleanly and expand unit test coverage
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 0.1.0-6
- Return structured JSON (running=false, state=stopped) with exit 0 on blazectl status when daemon is stopped (--exit-code preserves exit 3)
* Thu Dec 24 2026 Blaze Release <release@blazeos.com.tr> - 0.1.0-5
- Fix microphone capture remux drop (-map 0 / Option A single-mix + optional multitrack AAC) and multitrack Discord/Shorts audio mixing
- Add idle audio silence-fill with monotonic PTS gap padding, PipeWire output/mic device routing and gain, VA-API output resolution scaling, monitor selection, cursor toggle, and detailed SettingsView Audio & Screen control panels
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 0.1.0-4
- Default stop_on_window_close=true with --autostart skip and Request::Shutdown teardown for zero background CPU/GPU/Mic/Screen overhead
- Wire pure-Rust crystalline clip-saved/bookmark WAV audio cues via pw-play/paplay and SettingsView controls
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 0.1.0-2
- Reload active Niri compositor config automatically when blaze-motiond starts or hotkeys change
* Fri Dec 18 2026 Blaze Release <release@blazeos.com.tr> - 0.1.0-1
- Initial BlazeOS SolarEvolution 5.11.0 system package for Blaze Motion
- Defaults to in-game buffer mode with Live ISO systemd guard and SolarUI Niri hotkey integration
