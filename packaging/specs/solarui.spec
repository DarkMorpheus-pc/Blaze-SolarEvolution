%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none
# Binary repack of artefacts built from the repositories listed in SOURCES.md
Name:           solarui
Version:        5.05.1
Release:        11%{?dist}
Summary:        SolarUI desktop shell manager, session and settings
License:        GPL-3.0-or-later
URL:            https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution
Source0:        %{name}-%{version}.tar
ExclusiveArch:  x86_64
Requires:       gtk4

%description
Niri-based Wayland session manager, multi-shell switcher (Noctalia/Caelestia/end4-pC/We10X), omnibar and settings GUI.

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar

%files
/usr/bin/solar-shell
/usr/bin/solar-session
/usr/bin/solar-session-wrapper
/usr/bin/solar-core
/usr/bin/solar-settings
/usr/bin/solar-lock
/usr/bin/solar-omnibar
/usr/bin/blaze-gamezone
/usr/bin/blaze-gamezone-browser
/usr/bin/blaze-style-center
/usr/bin/blaze-system-monitor
/usr/share/solarui
/usr/share/quickshell/we10x
/usr/share/icons/We10X
/usr/share/backgrounds/blazeos/we10x

%changelog
* Sun Nov 29 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-11
- Polish Blaze AI Motion Studio: add interactive borderless Wayland edge/corner resizing and native WindowHandle topbar drag, clamp initial Studio window to HiDPI monitor geometry with zero auto-expansion on long chat messages, center top-left brand prism alignment, dock active conversation character to top-left of chat canvas with live pointer and conversation gaze tracking, restore exact Plus Jakarta Sans / DM Sans / JetBrains Mono typography, smooth sidebar revealer transitions, clean double-shell composer and unboxed editorial assistant turns, and wire default Moga-Cursor into solar-session-wrapper
* Sun Nov 29 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-10
- Port Blaze AI Motion Full AI Studio design natively to Rust/GTK4: minimalist top chrome bar with live 6-character Cairo avatar switcher and view history, collapsible 5-view sidebar (Workspace, Local Models, API & Providers, Real Local Usage with 52-week Cairo heatmap, Live Theme Studio with 5 dark palettes and 6 accents), cursor-tracking character hero welcome screen, double-shell nested composer deck, split-pane Settings modal (Ctrl+,), and searchable Command Palette (Ctrl+K)
* Sun Nov 29 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-9
- Add direct GitHub REST API and HTML web page reader ([WEB_OKU] + automatic prompt URL pre-fetch), fix quote/nested-bracket truncation in agent tool parser, trigger Chrome CDP for natural Turkish browser requests with readyState load waiting, and add resilient Gemini fallback across multi-step agent turns with guaranteed final synthesis
* Sat Nov 28 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-8
- Upgrade Solar Omnibar / BlazeAI with Antigravity-style switchable Full AI Studio mode (1240x760 resizable <-> Classic 1040x520 Omnibar), 4-tier Local Permissions (RequestReview/Default/Auto/Turbo + Core Safety Shield), multi-step local workspace/code/command agent, /plan /learn /browser /incele + custom brain/commands slash engine, @file autocomplete, Ctrl+V multi-image paste (up to 4 images), and zero-dependency hybrid Google Chrome CDP controller
* Sat Nov 28 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-7
- Add non-destructive multi-chat archiving (Sohbetler menu with open/switch/delete), deterministic Turkish/English personal-fact extraction, automatic cross-chat identity and topic recall, and [SOHBET_ARA] on-demand archive lookup
* Sat Nov 28 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-6
- Fix Piper TTS v1.0.0 Turkish voice downloads (--output_raw, espeak_data, 3 ONNX voices), add 6-profile Voice Gallery with live sample preview and Gemini STT fallback, add Flathub/web clickable link chips and user-approved terminal command cards, bind Super+Space to Omnibar across all shells and Super+R to end4-pC/shell stock search
* Sat Nov 28 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-5
- Add 6 distinct BlazeAI companion personas (Persephone, Koz, Solar, Stolas with round vector glasses, Kivilcim, Sis), opt-in Argo serbest colloquial Turkish mode, improved Gemini model filtering/ranking, automatic HTTP 503/timeout Flash-Lite fallback, and Gemini native thought separation
* Fri Nov 27 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-4
- Add Omnibar Local AI Model Hub (1.5B-16B hardware-recommended tiers, user-space Ollama installer/puller, hybrid thinking toggle), Antigravity-style local Brain folder, safe web/file agent tools with approval cards, Turkish voice mode (whisper.cpp + Piper TTS with barge-in), and explicit Wayland grim Vision capture
* Fri Nov 27 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-3
- Upgrade BlazeAI Gemini default to gemini-3.8-flash with live model discovery and HTTP 404 auto-retry, guard GTK4/session icon theme fallback to Adwaita, speed up solar-settings startup, migrate user solarui-portals.conf, and drop forced global GDK_BACKEND
* Thu Nov 26 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-2
- Add Solar Omnibar Persephone/Koz vector companion, 16-persona BlazeAI with local memory, UI unslop polish, and solar-settings --tab routing fix
* Tue Nov 24 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-1
- Own full SolarUI binary/helper set and /usr/share/solarui resources
* Wed Nov 18 2026 Blaze Release <release@blazeos.com.tr> - 5.05-1
- Initial RPM packaging of SolarUI for the Blaze repository
