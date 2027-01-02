%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none
# Binary repack of artefacts built from the repositories listed in SOURCES.md
Name:           solarui
Version:        5.16.0
Release:        1%{?dist}
Summary:        SolarUI desktop shell manager, session and settings
License:        GPL-3.0-or-later AND Apache-2.0
URL:            https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution
Source0:        %{name}-%{version}.tar
ExclusiveArch:  x86_64
Conflicts:      solarui-config < 5.14.0
Requires:       gtk4
Requires:       qt6-qtmultimedia
Requires:       python3-gobject
Requires:       webkitgtk6.0
Recommends:     bubblewrap
Recommends:     podman
Recommends:     libnotify
Recommends:     spice-server

%description
Niri-based Wayland session manager, multi-shell switcher (Noctalia/Caelestia/end4-pC/ii-p3drovfx/We10X), Pixel lock/SDDM clock styles, Portadora AUR Bridge & Rootless CIL, Portadora macOS (BSM) & Tam macOS Modu, Blaze Freeze-Guard watchdog, Blaze AI Motion Agent Hub, real-time CPU game subtitle translator, omnibar, and settings GUI.

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar

%files
/usr/bin/niri
/usr/bin/solar-shell
/usr/bin/solar-session
/usr/bin/solar-session-wrapper
/usr/bin/solar-core
/usr/bin/solar-settings
/usr/bin/solar-lock
/usr/bin/solar-omnibar
/usr/bin/blaze-ai-motion
/usr/bin/blaze-gamezone
/usr/bin/blaze-gamezone-browser
/usr/bin/blaze-style-center
/usr/bin/blaze-system-monitor
/usr/bin/blaze-firebond
/usr/bin/blaze-firebond-gui
/usr/bin/blaze-installer
/usr/bin/portadora
/usr/bin/bsm
/usr/bin/bsmd
/usr/bin/bsmlaunch
/usr/bin/blaze-bsm
/usr/bin/blaze-bsm-fullscreen
/usr/bin/bsm-compositor
/usr/bin/blaze-freeze-guard
/usr/libexec/blaze-subtitle-worker
/usr/libexec/blaze-cyber-qemu-bridge
/usr/libexec/blaze-bsm-webui
/usr/libexec/blaze-portadora-webui
/usr/libexec/blaze-anaconda-webui
%config(noreplace) /etc/solarui/blaze-bsm.kdl
/usr/lib/systemd/user/bsmd.service
/usr/share/applications/blaze-ai-motion.desktop
/usr/share/applications/blaze-firebond.desktop
/usr/share/applications/blaze-portadora.desktop
/usr/share/applications/blaze-bsm.desktop
/usr/share/applications/blaze-bsm-fullscreen.desktop
/usr/share/applications/blaze-bsm-installer.desktop
/usr/share/icons/hicolor/scalable/apps/blaze-ai-motion.svg
/usr/share/icons/hicolor/scalable/apps/blaze-firebond.svg
/usr/share/icons/hicolor/512x512/apps/blaze-portadora.png
/usr/share/icons/hicolor/512x512/apps/blaze-bsm.png
/usr/share/portadora
/usr/share/solarui
/usr/share/blaze-bsm-ui
/usr/share/blaze-portadora-ui
/usr/share/quickshell/blaze-live
/usr/share/quickshell/blaze-lock
/usr/share/quickshell/blaze-firebond
/usr/share/quickshell/blaze-subtitle
/usr/share/quickshell/we10x
/usr/share/icons/We10X
/usr/share/backgrounds/blazeos/we10x
/usr/share/backgrounds/blazeos/solarwallpapers
/usr/lib64/qt6/qml/M3Shapes

%posttrans
# Remove stale untracked /usr/bin/quickshell-fedora copied by older ISO builds when
# Fedora RPM-owned ELF /usr/bin/quickshell works cleanly and the unowned regular file
# fails the bounded Qt6 ABI probe.
if [ -f /usr/bin/quickshell-fedora ] && [ ! -L /usr/bin/quickshell-fedora ] && [ -x /usr/bin/quickshell ]; then
    if [ "$(head -c 4 /usr/bin/quickshell 2>/dev/null | od -An -tx1 | tr -d ' \n')" = "7f454c46" ] \
       && rpm -qf /usr/bin/quickshell >/dev/null 2>&1 \
       && ! rpm -qf /usr/bin/quickshell-fedora >/dev/null 2>&1; then
        if timeout 2s env -u LD_LIBRARY_PATH -u QT_PLUGIN_PATH -u QT_QPA_PLATFORM_PLUGIN_PATH -u QML2_IMPORT_PATH -u QML_IMPORT_PATH /usr/bin/quickshell --version >/dev/null 2>&1 \
           && ! timeout 2s env -u LD_LIBRARY_PATH -u QT_PLUGIN_PATH -u QT_QPA_PLATFORM_PLUGIN_PATH -u QML2_IMPORT_PATH -u QML_IMPORT_PATH /usr/bin/quickshell-fedora --version >/dev/null 2>&1; then
            rm -f /usr/bin/quickshell-fedora || :
        fi
    fi
fi

%changelog
* Sat Jan 02 2027 Blaze Release <release@blazeos.com.tr> - 5.16.0-1
- Add native solar-shell crash-watch coredump/OOM guardian + System Health v2 controls, hide live installer button on installed desktops, detect unaccelerated VM/llvmpipe renderers in New Year overlay, and optimize Anaconda rsync IPC stream
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.4-1
- Redesign Blaze AI Privacy/KVKK modal from scratch in Blaze Kinetic design language with telemetry/vault strip, scope cards, inline memory/web-research switches, and KVKK Art. 9/11 opt-in gate
- Default Circle to Search (MagicPointerConfig::enabled) to false, harden daemon lifecycle with PR_SET_PDEATHSIG and cmdline/reaper guards, and embed live QEMU-recorded shake tutorial video beside Settings toggle
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.3-1
- Fix BSM WebDAV truncated PUT (400/411/501), COPY self/hardlink guard, live daemon WebDAV toggle/reload, and WebUI schema/snapshot restore parity (B-01..B-04)
- Move solar-common config fallback to UID-owned /run/user/<uid>/solarui-config (B-10) and preserve OOBE keybind presets across shell switches
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-5
- Restore ii-p3drovfx desktop shell choice card and surface provider entry in SolarUI Settings v2
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-4
- Native per-shell SuperWallpaper lockscreen integration (Noctalia, Caelestia, end4-pC, ii-p3drovfx) via shared superwallpaper-lock.json bridge and Noctalia [lockscreen] Frame 0 staging
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-3
- Add SolarWallpaper visual preview hero & thumbnail gallery and auto-promote Static mode to Live Loop on scene selection
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-2
- Align lockstep release with solarui-config 5.15.2.1-2
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-1
- Silent stability and seasonal experience update for SolarUI 5.15.2.1
* Wed Dec 30 2026 Blaze Release <release@blazeos.com.tr> - 5.15.0-1
- Ship redesigned SolarUI Settings v2 with 3 modular design language packs (Blaze Kinetic stock, Solar Glass Part 2, Living Expressive Part 3 calibrated to official Material 3 Expressive specs)
- Include 60fps blaze_prime 3D SuperWallpaper and align runtime OS version fallback to 5.15.0
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.4-1
- Bump BlazeOS runtime crate branding fallback and binaries to 5.14.4
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.3-1
- Release Blaze SolarEvolution 5.14.3 with dynamic OS identity, AI Motion soul/temperature/drift fixes, and native F45 Noctalia rebuild
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-3
- Rebuild solar-shell with M2 AI Motion soul/temperature/drift-anchor fixes and dynamic /etc/os-release version detection
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-2
- Bump CaelestiaProvider sync stamp to .blaze-sync-5142-r2 and prune obsolete pre-v2.6.0 QML files safely during upgrade
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-1
- Bump solar-shell CaelestiaProvider sync stamp to .blaze-sync-5142-r1 for full Caelestia v2.6.0 tree sync on upgrades
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.1-1
- Add Unified SuperWallpaper zero-idle mode for both 3D video packs and Qt6 GPU shaders with pre-lock rewind, crisp unblurred Frame 0 blaze-lock handoff, and inotify unlock cubic ease-out glide
- Integrate clean Option 2A SuperWallpaper rewind/mirror-seek forward choreography directly into shell-transition ("Boyut degistiriliyor...")
- Optimize silk_wave.frag 6-8x for Intel UHD GT2 iGPUs and ship Liquid Glass Spheres (live color swatches + 450ms uAccent morphing), Super Saturn (60 FPS OptiX), and Super Earth (60 FPS OptiX)
* Sun Dec 27 2026 Blaze Release <release@blazeos.com.tr> - 5.14.0-1
- Add Hybrid SolarWallpaper engine: native Qt6 .frag.qsb GPU ShaderEffect backend with 450ms live Light/Dark theme adaptation, HyperOS-style chained 60 FPS SDDM-to-Desktop transitions, and RAII/flock daemon hardening
- Upgrade SolarUI Settings SolarWallpaper gallery to responsive FlowBox with capability badges and .frag.qsb asset picker
- Own /usr/share/backgrounds/blazeos/solarwallpapers and ship Prism Squircle (adaptive Qt6 GPU shader), Silk Wave (adaptive Qt6 GPU shader), and Kinetic Bloom (60 FPS Blender Cycles OptiX transition + loop)
* Sun Dec 27 2026 Blaze Release <release@blazeos.com.tr> - 5.13.0-1
- Add Blaze Power Manager (solar-shell power + Settings Power & Battery tab) with live Cairo battery/fan/temp telemetry, 4-tile Thermal Management (Optimized/Cool/Quiet/Ultra Performance), 5 battery charge modes with custom hysteresis sliders, reversible Battery Extender, and Dell WMI sysman firmware controls
- Upgrade SolarUI Display Settings to dynamic single/multi-monitor layout with visual arrangement canvas, independent per-monitor Resolution/Hz/Scale/Rotation/VRR/Primary/On-Off controls, and 15-second / Esc black-screen revert guard
- Implement true multi-monitor Circle to Search (parallel per-output grim captures and per-monitor fullscreen overlays with shared cross-monitor selection)
- Add GTA V-style 3-beat stepped dimension transition overlay (/usr/share/solarui/shell-transition/shell.qml) for manual shell switches
- Fix instant Files/Nautilus Set as Background wallpaper live sync across end4-pC and ii-p3drovfx shells
* Thu Dec 24 2026 Blaze Release <release@blazeos.com.tr> - 5.12.10-1
- Align with Blaze SolarEvolution 5.12.10 (portal runtime dependency enforcement and Blaze Motion 0.1.0-5 audio/screen control overhaul)
* Wed Dec 23 2026 Blaze Release <release@blazeos.com.tr> - 5.12.9-1
- Ship pure-Rust WebKitGTK 6.0 Anaconda WebUI host (/usr/libexec/blaze-anaconda-webui) with strict loopback confinement, borderless Niri liveinst window, and automatic Firefox 158 fallback
- Fix D-Bus task GetResult NoResultError race in opt-in blaze-installer (anaconda_dbus.rs CacheProperties::No + Stopped signal)
* Tue Dec 22 2026 Blaze Release <release@blazeos.com.tr> - 5.12.8-1
- Upgrade SolarUI Settings clock preview cards (clock_preview_ui.rs) with crisp optical Liquid Glass bevel/Fresnel and Frosted Glass vibrancy rendering, bump Caelestia user QML auto-upgrade stamp to 5.12.8-r1, and wire backdropSourceItem into blaze-lock
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.7-1
- Replace Python Portadora WebUI host with memory-safe pure-Rust ELF (/usr/libexec/blaze-portadora-webui) calling blaze-portadora in-process
- Add SSRF-hardened hop-by-hop /api/media cache proxy (CSP sandbox, 0700 dirs), vector SVG logo, custom matte AppDropdowns, and 5-stage breakdown pills
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.6-1
- Add Portadora AUR Bridge WebKitGTK 6.0 App Store WebUI (blaze-portadora-webui + /usr/share/blaze-portadora-ui) wired to real rootless portadora CLI and replace legacy SVG with transparent 512x512 PNG logo
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.5-1
- Align with Blaze SolarEvolution 5.12.5 (BSM TR/EN WebUI + transparent logo, Blaze Motion F8 hotkey live Niri sync)
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.2-1
- Replace BSM GTK4 manager with macOS Sequoia/Tahoe WebKitGTK 6.0 WebUI (blaze-bsm-webui + /usr/share/blaze-bsm-ui) wired to live bsm backend
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.1-1
- Add Portadora macOS (BSM) rootless KVM + reims-vgpu + Wayland/Niri macOS subsystem (bsm, bsmd, bsmlaunch, blaze-bsm, bsm-compositor, SO_PEERCRED IPC, ROOT_EXECUTION_BLOCKED, Btrfs nocow reflink snapshots, GTK4 manager, Portadora header bridge, Recommends: spice-server)
- Add Tam macOS Modu (blaze-bsm-fullscreen) with active SolarUI shell suspension, watchdog respawn guard, Niri fullscreen focus, and automatic shell restoration on VM exit
- Add BSM performance optimizer (bsm optimize, bsm eject) and blaze-freeze-guard BSM fullscreen awareness
* Fri Dec 18 2026 Blaze Release <release@blazeos.com.tr> - 5.11.0-1
- Integrate Blaze Cyber Intelligence Phase 1 (Settings-only Cyber Mode, 3-character lock, Router Mode ModelScheduler, pure-JSON specialists, Rust EvidenceGate, CaMeL web intel firewall, and headless blaze-cyber-qemu-bridge)
* Wed Dec 16 2026 Blaze Release <release@blazeos.com.tr> - 5.10.4-1
- Ship Portadora P2 Build Intelligence (ccache/sccache detection, cgroup v2 desktop-safe parallelism, BuildFingerprint content-addressed cache), real Fedora 45 Mock --clean-chroot and --verify-reproducible bit-for-bit verification, and align SolarUI 5.10.4

* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 5.10.3-1
- Ship Portadora real Fedora 45 RPM build/rpmlint verification engine (portadora build-rpm, verify-rpm, GTK4 RPM Derle) and align SolarUI 5.10.3

* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 5.10.2-1
- Ship Blaze SolarEvolution 5.10.2 (+0.00.1 fix and Portadora hardening release)
- Enforce unconditional ROOT_EXECUTION_BLOCKED rootless guard across Portadora CLI and GTK4 GUI
- Replace in-memory tar decompression with 64 KiB streaming tar/deb extractor, dirfd TOCTOU defense, 1 GiB cap, 64:1 ratio cap, and pure-Rust GNU ar .deb support
- Add per-app permissions.toml Threat Profiles (cli-strict, cli-net, gui-standard), --clearenv secret isolation, and bwrap --args <fd> controlled secret injection
- Add bounded depth-1 Bash brace expansion, expanded Arch to Fedora 45 dependency mappings, tiered Podman Live ISO VFS storage fallback, honest RpmVerificationStage reporting, and version rollback

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.10.1-1
- Ship Blaze SolarEvolution 5.10.1 (+0.01 feature release)
- Add 6 Pixel-inspired SDDM and Lock Screen clock styles (Classic, Dynamic 2x2, Small, Number Overlap die-cut, Inflate Cherry Bomb One, Puff DynaPuff) with 100%% SIL OFL 1.1 fonts, optional managed custom local font loader, Cairo visual picker in SolarUI Settings, and Option A Noctalia blaze-lock delegation
- Add Portadora AUR Bridge & Rootless Compatibility Isolation Layer (/usr/bin/portadora, solar-shell portadora GTK4 GUI, blaze-portadora.desktop) with pure-Rust USTAR/PAX safe snapshot extraction, deterministic PKGBUILD security veto engine, Portability Score (0-100), Arch-to-Fedora 45 dependency DB, pure-Rust ELF64 runtime discovery, Fedora 45 RPM .spec export, rootless bwrap/Arch-OCI isolation under ~/.local/share/portadora, and opt-in KVKK-gated local Ollama AI advisor
- Add Blaze Freeze-Guard (/usr/bin/blaze-freeze-guard) independent game and compositor hard-freeze watchdog with Stage 1 surgical Wine/Proton/Steam game termination (5s), Stage 2 in-session Niri compositor revival inside solar-session (9s, storm-guarded 2/10m, stale socket and helper cleanup, live Niri socket liveness probe, zero root-rollback interaction), post-recovery desktop notification, and SolarUI Settings System Health controls

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.09.4-1
- Optimize multi-shell startup and hot-swap latency across all 5 shells (cross-process Quickshell ABI cache, parallel provider stop, direct libc::kill, ipc.sock readiness gate, We10X fast-leave, ii-p3drovfx states.json pre-seed and fingerprinted local-QML bytecode cache)
- Synchronize SolarUI UI language preference into ii-p3drovfx, Caelestia, and end4-pC configs and upgrade existing user Caelestia QML trees atomically

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.09.3-1
- Hotfix Blaze SolarEvolution 5.09.3 (+0.00.1 fix release)
- Migrate legacy ii-p3drovfx states.json nested object maps before Quickshell startup to eliminate Qt 6.12 JsonAdapter SIGSEGV
- Synchronize user wallpaper into ii-p3drovfx and all shell configs prior to hot-swap so shell switches keep the chosen wallpaper
- Harden WatchdogCircuitBreaker with 120s sliding crash window, 30s stability soak, and persistent ~/.local/share/solarui/shell-supervisor.log

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 5.09.2-1
- Hotfix Blaze SolarEvolution 5.09.2 (+0.00.1 fix release)
- Add Qt6-ABI-safe Quickshell binary resolver (solar_common::resolve_quickshell_binary) preferring Fedora RPM-managed /usr/bin/quickshell over stale /usr/bin/quickshell-fedora across all shells (Caelestia, end4-pC, ii-p3drovfx, We10X) and overlays, plus automatic cleanup of ABI-broken untracked /usr/bin/quickshell-fedora in posttrans
- Add fail-fast daemon launch detection across Quickshell providers (100ms-2s instead of 30s blank screen on crash) and WatchdogCircuitBreaker in SolarShellSupervisor + safe Noctalia preflight fallback in SolarShellSwitcher to eliminate infinite Noctalia flapping loops

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 5.09.1-1
- Ship Blaze SolarEvolution 5.09.1 (+0.01 feature release)
- Add dedicated Blaze FireBond GTK4 desktop app (/usr/bin/blaze-firebond-gui, desktop launcher, SVG icon) with pure-Rust QR pairing, ColorOS 17 + Blaze AI Motion Fluid Glass UI, and Tailscale/WireGuard + Zero-Knowledge Relay failover
- Add read-only Gmail, Calendar (.ics/CalDAV), and LinkedIn curated MCP templates, periodic KVKK-gated AI Digest engine (desktop + encrypted FireBond phone delivery), and context-aware Proactive Startup Greeting with 1-click Mute and Open Chat actions

* Sat Dec 12 2026 Blaze Release <release@blazeos.com.tr> - 5.07.1-1
- Ship Blaze SolarEvolution 5.07.1 (+0.01 feature release: Blaze AI Motion Universal Coding & System Agent Hub)
- Add OS-native Blaze SysDoctor diagnostics engine (10 read-only probes, secret redaction, solar-shell sysdebug CLI) and Persephone/Stolas/Koz engineering roster roles in StudioViewId::Agents
- Add Universal MCP Client (Streamable HTTP + local stdio), pure-Rust OAuth 2.1 PKCE + RFC 9728/8414/7591 + Secret Service / 0600 O_NOFOLLOW vault, curated GitHub/Figma/Cloudflare catalog, and StudioViewId::Plugins
- Add External Coding Agents Bridge (Claude Code, OpenCode ACP, Codex CLI, Cursor CLI, honest interactive-terminal-only Antigravity) with /ajan delegation, read-only enforcement, and process-group kill
- Add Multi-Agent Swarm Orchestrator (/kadro / /swarm: Persephone read-only Architect -> Stolas Implementer -> Koz Verifier with bounded retries, approval gate, and redacted 0600 swarm_last.json persistence)

* Fri Dec 11 2026 Blaze Release <release@blazeos.com.tr> - 5.06.2-1
- Bump SolarUI core package to Blaze SolarEvolution 5.06.2 (+0.00.1 fix release)

* Thu Dec 10 2026 Blaze Release <release@blazeos.com.tr> - 5.06.1-1
- Ship Blaze SolarEvolution 5.06.1 (+0.01 feature release)
- Add standalone Blaze AI Motion desktop app (/usr/bin/blaze-ai-motion, blaze-ai-motion.desktop, SVG icon) launchable from both app launcher and Omnibar
- Add open-source CPU-only zero-VRAM real-time Game Subtitle Auto-Translator (solar-shell subtitle, /usr/libexec/blaze-subtitle-worker, click-through Quickshell Wayland overlay, Mod+Shift+T hotkey) with user-selectable Fast Mode (MarianMT/Opus-MT INT8 ~50 MB, 15-40 ms) and Multilingual Mode (NLLB-200-distilled-600M INT8 ~350 MB, 200 languages) in Blaze AI Motion Settings

* Thu Dec 10 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-42
- Fix mouse edge and corner window resizing on Server-Side Decorated (SSD / server-titlebar / prefer-no-csd) windows such as VirtualBox, Qt, and XWayland apps in custom BlazeOS Niri compositor (/usr/bin/niri) and subtract server-titlebar height from floating toplevel bounds
- Fix Blaze AI Motion Hybrid/DeepSeek 120s empty-response timeouts (live streaming subagent stages with 90s idle-stall timeout, VRAM-safe model selection, single-pass local Hybrid synthesis) and stop Stolas local-model verbatim repetition (Parrot Guard retry, repeat_penalty/repeat_last_n, local history compaction, cross-chat scoping, and Live screenshot overlay bubble masking)
- Add opt-in 100% local PipeWire voice wake-word and personal 24-dim speaker voiceprint calibration wizard (Hey/Selam Persephone, Stolas, Koz; strictly off by default; zero raw PCM persisted)
- Add Blaze GameForge AI-assisted per-game Wine/Proton PE32/PE32+ analyzer, .blz-game.toml/dxvk.conf recipe engine, crash log diagnoser, and Btrfs reflink 1-click rollback in GameZone and solar-shell
- Add Blaze FireBond (/usr/bin/blaze-firebond + /usr/share/quickshell/blaze-firebond) zero-leak encrypted continuity, AirDrop resumable transfer, and FireSync bridge (X25519 + HKDF-SHA256 + ChaCha20-Poly1305, 6-digit SAS pairing, 15-min rolling HMAC beacons, adaptive LZ chunks, click-through Solar Flare Magnetic Bridge overlay)
- Add Blaze Time-Scrubber (Mod+Shift+Z Btrfs reflink folder/config timeline with OS/secret vault protection) and Intent Workspaces (study, stream, gaming, code)

* Wed Dec 09 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-41
- Eliminate bogus sudo -n /usr/bin/blaze-gamemode auth errors in GameZone (apply powerprofilesctl directly without passwordless sudo spam) and silence fallback CDN 404 stderr noise
- Fix blaze-style-center silently exiting without a window on SolarUI sessions by presenting an Adw.ApplicationWindow StatusPage with an Open SolarUI Settings action

* Wed Dec 09 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-40
- Replace continuous ffmpeg MJPEG wallpaper decoding with adaptive GPU/Qt6Multimedia or one-shot cached frame-ring playback and event-driven Niri/lock/DPMS/powersave 0-CPU auto-pause in solar_wallpaper.rs and solarwallpaper-bg/shell.qml

* Tue Dec 08 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-39
- Remove non-reversible end4-pC Background.qml %%posttrans overwrite in favor of non-mutating runtime overlay fallback in End4PcProvider
- Add 3-tier layered configuration defaults and minimal user delta persistence across solar-common, solar-shell, solar-session, and solar-core (shipping /usr/share/solarui/defaults/{config.toml,niri.kdl})
- Run idempotent reversible user configuration migrations (legacy config.toml delta compaction) at session start in solar-session

* Tue Dec 08 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-38
- Add Sprint 1 Tier 2 per-user Session Health validation, automatic last_good_config restoration, and GTK4 session-recovery banner across solar-session and solar-shell without affecting root boot rollback counters
- Reap welcome and wl-paste helper child processes cleanly across solar-session and solar-shell to eliminate leaked zombie processes, and align solar-core XDG wallpaper portal configuration with blazeos backend

* Mon Dec 07 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-37
- Wait for desktop shell readiness and settled CPU PSI before auto-launching Anaconda liveinst on Live ISO boot, and run liveinst inside a low-priority systemd user scope (CPUWeight=40, IOWeight=40) with clean fallback

* Mon Dec 07 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-36
- Fix BeamNG stop-go stuttering and chatter during Live active driving by enforcing strict JSON-only silent driving telemetry (excluding Studio memory bloat, reducing inter-frame cadence to 350ms, rate-limiting emergency/stall callouts) and adding a 4-stage soft inter-frame momentum bridge in live_motor.rs SmoothDriveController
- Fix PipeWire microphone capture and Piper TTS audio playback (use parecord/paplay raw s16le instead of pw-record/pw-play sndfile failures, tune VadTracker for quiet laptop mics, add python3-pywhispercpp offline transcription support and resilient Gemini STT model fallback, surface TTS errors, and add Speaker + Settings voice toggles so typed chats can be spoken aloud)
- Add independent visual AI cursor (AiCursorOverlay.qml) + opt-in transient /dev/uinput virtual desktop pointer and wl-copy keyboard paste actuator (live_desktop_control.rs) with hard blocks on games, anti-cheat titles, sensitive windows, overlay hitboxes, and destructive shortcuts, plus Settings & bubble toggles
- Redesign /usr/share/quickshell/blaze-live/shell.qml to Blaze AI Motion Unslop quiet chrome synced dynamically to Studio ResolvedThemeTokens

* Sun Dec 06 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-35
- Fix Blaze Live Companion hanging indefinitely on local Ollama setups when Studio's subagent_router.active_brain was set to Hybrid (which swapped out fast VRAM models like qwen3.5:4b for CPU-spilled MiMo-VL-7B+DeepSeek two-stage pipelines) by forcing fast single-model direct routing (prepare_live_effective_config) across all Live Companion turns, proactive ticks, and BeamNG driving pilot loops
- Cap local Ollama Live vision payloads to a single crisp downscaled frame (<=720px user turns, <=512px proactive/driving frames) instead of stacking 3x 1280px frames; wire real-time token/phase/tool streaming (stream_status, stream_delta, stream_end) and 1-click Cloud/Local provider toggle into /usr/share/quickshell/blaze-live/shell.qml; add desktop app/Steam game launch guidance ([KOMUT_CALISTIR]) in Live desktop mode; and exit cleanly on daemon teardown so hung HTTP threads never leave zombie daemons

* Sun Dec 06 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-34
- Fix Blaze Live Companion overlay and Material You Edge Aurora failing silently on upgraded Fedora 45 installations by launching native /usr/bin/quickshell-fedora (via solar_wallpaper::find_quickshell_binary) with stripped legacy F44 Qt6/LD_LIBRARY_PATH environment overrides instead of invoking legacy /usr/bin/quickshell.bin wrapper, and add bounded overlay child watchdog respawn/clean-exit in run_live_daemon

* Sun Dec 06 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-33
- Add Phase 2 Blaze AI Motion Live Companion active driving motor engine (live_motor.rs): pure-Rust Linux /dev/uinput virtual Microsoft Xbox 360 controller (0x045e:0x028e, zero external crates) with compile-time kernel ABI checks, hard anti-cheat blocklist keeping NTE/EAC/BattlEye/Vanguard/VAC titles strictly Read-Only Co-Pilot, single-player sandbox allowlist (BeamNG.drive, ETS2, ATS, Assetto Corsa, DiRT Rally, Minecraft, Stardew Valley) excluding browsers/IDEs/terminals, 20 Hz slew-rate limited actuator with dead-man decay-to-center fail-safe and 2.8s stuck-wall reverse recovery, <1ms Turkish/English voice and chat reflex overrides (dur/fren/arabayi sifirla/kamerayi degistir/sola don/saga don), real-time Quickshell Telemetry HUD Strip and opt-in Take Wheel toggle in /usr/share/quickshell/blaze-live/shell.qml, Settings toggle (live_game_driver_enabled), and solar-shell live --uinput-probe / --drive-start / --drive-stop diagnostics

* Sun Dec 06 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-32
- Add Phase 1 Blaze AI Motion Live Companion: native Niri Mod+Space tap-vs-hold (350ms -> solar-shell live --toggle) and Mod+Alt+Space (allow-inhibiting=false) universal kill-switch preserving Esc for games and browsers, Material You wallpaper-themed perimeter Edge Aurora (EdgeAurora.qml, default ON, toggleable in Settings) on both Blaze AI Motion and Live Mode launches, multi-monitor click-through Quickshell overlay (/usr/share/quickshell/blaze-live) rendering all 6 customizable BlazeAI characters (8 shapes, 16 expressions, glasses, roaming, point_at ring, floating chat bubble, 3-step TR/EN onboarding), and provider-agnostic solar-shell live daemon supporting Cloud and 100%% offline local Ollama vision/voice across 3 vision modes (EventDriven, ContinuousSilent, ContinuousProactive) with KVKK pre-flight/hot-watch, sensitive-window auto-pause, strict game-only Read-Only Co-Pilot, and Studio-parity live coding approvals
- Remove redundant top-bar KVKK route pill from Blaze AI Motion Studio and Classic Omnibar while keeping Gizlilik & KVKK accessible in Settings and first-run consent gates

* Sat Dec 05 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-31
- Replace third-party commercial game covers, 20 MB trailer, and Microsoft Xbox icons in /usr/share/solarui/{covers,news} with original BlazeOS vector SVG showcase artwork
- Update SolarUI Settings About page to display DNF5 / EdDSA RPM package system, Bulut Ars. E. (DarkMorpheus) — Morpheus Studio attribution, GNU GPL-3.0-or-later (AS IS) notice, and official blazeos.com.tr/privacy and /terms references

* Sat Dec 05 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-30
- Implement unified bilingual (TR/EN) KVKK/Privacy & AI Usage consent gate across Blaze AI Motion, Classic Omnibar AI pane, Circle to Search, and SolarUI Settings: versioned consent persistence (CURRENT_AI_PRIVACY_CONSENT_VERSION = 1) with explicit None / LocalOnly / CloudAndLocal scopes and timestamps; strict backend enforcement in chat, subagent router, group chat, image generation, voice STT fallback, model probes, web research, and Chrome CDP; always-visible clickable Cloud/Local/Blocked data-route badges; one-click consent revocation and symlink-safe full local AI data erasure (all sessions, memory, brain/*, generated images, isolated browser profile) preserving downloaded offline Ollama/Whisper models, plus ai-privacy-status JSON diagnostics
- Add DevFest 2026 Agentic Trust Harness, Karpathy Two-Layer LLM-Wiki (brain/raw + brain/wiki + [WIKI_YAZ]), Dual-Layer Caveman inter-agent wire compression with REVIEW blocker=N parser, System-1 Complexity Router, Dynamic Effort (<think> gating preserving slash modes), deterministic KV-Cache prefix ordering with blaze-kv FNV-1a session affinity, O_NOFOLLOW write-protected .blaze-invariants.md enforcement across all 4 permission tiers, /wiki /phoenix /caveman /retro slash modes, and Studio Usage Token Economy & Cache Efficiency card

* Fri Dec 04 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-29
- Implement compositor-level Smart Pointer Capture Protection for Circle to Search (Blaze Magic Pointer): ship patched BlazeOS Niri (/usr/bin/niri) publishing real-time pointer_locked, pointer_confined, cursor_hidden (including NULL/1x1/all-transparent SHM blank cursors), pointer_grabbed, dnd_active, shortcuts_inhibited, session_locked, overview_open, screenshot_ui_open, tablet_active, and exclusive_layer_focus state to $XDG_RUNTIME_DIR/solar/niri-pointer-state.json; watch transitions via zero-idle-CPU inotify in magic-pointer-daemon with automatic resume on cursor release (320ms hard-capture grace, 0ms soft cursor-unhide), graphics tablet/stylus exclusion (BTN_TOOL_PEN/BTN_STYLUS), high-CPS rapid-click and wheel-scroll suppression, real XWayland (xwayland-satellite) client PID/WM_CLASS unwrapping, optional unlocked-cursor game window extra shield (pause_in_game_windows), and magic-pointer-status JSON diagnostics

* Thu Dec 03 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-28
- Pass WEBKIT_DISABLE_DMABUF_RENDERER=1 when launching BlazeHouse from We10X StartMenu.qml to avoid double-exec cold startup latency

* Wed Dec 02 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-27
- Ship patched end4-pC Background.qml inside /usr/share/solarui/patches and sync it in %%posttrans so dnf-upgrade users keep all end4-pC desktop widgets visible over live SolarWallpaper Continuous Loop without WlrLayer.Bottom occlusion; fix Magic Pointer and SolarWallpaper fullscreen detection for Niri IPC (compare window/tile layout against focused-output logical geometry instead of nonexistent is_fullscreen field) and add Wine/Proton/Steam/Lutris/Gamescope/emulator/VM/3D mouse-grab classifier plus mouse-button hold suppression and dominant-axis purity in ShakeDetector; add zero-idle-CPU Niri event-stream game-launch notification banner with 1-click Open Settings and Disable actions; add dedicated Circle to Search tab in SolarUI Settings with master toggle, daemon lifecycle sync, and Niri keybind conflict-checked optional custom shortcut (e.g. Win+C) synced to both Niri and We10X profiles

* Tue Dec 01 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-26
- Fix SolarWallpaper Continuous Loop visibility on the empty desktop across all 4 desktop shells (Noctalia, Caelestia, end4-pC, and We10X): unify Niri backdrop layer-rules for shell wallpapers in appearance_sync.rs and we10x_profile.rs, add WlrLayer.Bottom companion layer mode (SOLAR_WP_NEED_BOTTOM_LAYER=1) for end4-pC, make We10X DesktopIcons.qml transparent while SolarWallpaper Loop is active so desktop icons float above live video, automatically restart solar-wallpaper loop-daemon on shell switches in switcher.rs, and match 24 FPS playback to the calmer 14-second SolarWallpaper loops

* Tue Dec 01 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-25
- Upgrade Blaze AI Motion to Agentic vNext: strict permission tiers (Turbo auto-read/write/surgical-edit/command execution, Default clickable Run/Background/Apply buttons, Request Review inline approval cards) plus hard read-only /plan lock across all modes including Turbo; add user-invoked /grill-me and model self-triggered [SORU_SOR] interactive clickable option cards; implement real-time SSE/NDJSON token streaming (Gemini, OpenAI/compatible, Anthropic, Ollama) with live collapsible Working activity timeline, Antigravity-style Changed Files (+X -Y) unified diff reviewer, and split-pane Background Tasks live output drawer; introduce per-character persistent Character Brain (soul.md, growth.md, skills/) with recency anti-drift anchor and Option-A silent automatic learning badges with 1-click Undo; update embedded SolarUI Start/Settings brand emblem to the unified Gold+Red 4-petal Blaze SolarEvolution logo

* Tue Dec 01 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-24
- Synchronize desktop wallpaper changes across SDDM (via passwordless Polkit sync helper + DisplayConfig.auto_sync_sddm_wallpaper toggle), Noctalia default/last/per-monitor TOML outputs, and startup reconciliation (solar-shell sync-wallpaper) while ignoring unrelated dconf writes; fix SolarWallpaper Continuous Loop freeze on Fedora 45 by launching quickshell-fedora with a clean Qt6 environment, 3-slot 1920x1080 tmpfs frame ring with cache-busting shell.qml reload, and auto-reap/respawn; add pure-Rust GTK4 Wi-Fi, Bluetooth, and Date & Time configuration tabs to SolarUI Settings (supporting nmcli, bluetoothctl/rfkill, timedatectl, and 24h/12h clock format)

* Tue Dec 01 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-23
- Fix Blaze Magic Pointer AI HTTP 400 empty-contents error by synthesizing a trailing user turn in send_chat_completion_with_session and magic_pointer_gui, add synced Blaze AI Motion companion character selector (showing active character and manual visual customizations) and cloud/local Ollama model selector inside the Magic Pointer pill, and fix light-theme Ask button contrast using tokens.accent_fg

* Tue Dec 01 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-22
- Fix Noctalia duplicate stacked top bar and settings.toml invalid border="none" error by targeting [bar.default], stopping creation of legacy [bar.taskbar], and auto-healing existing user settings.toml on Noctalia start and sync-appearance; fix stretched vertical window-control buttons in Nautilus, Terminal, and Libadwaita 1.10 apps by styling windowcontrols > button > image circles with a transparent button target; reap magic-pointer-daemon child processes cleanly

* Tue Dec 01 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-21
- Fix local Ollama/GGUF models (MiMo-VL, Qwen-VL, Gemma4, llama-server) by omitting native Ollama think flag for hf.co GGUF/MiMo-VL models, expanding Ollama options.num_ctx (8192-32768+) with local vision downscaling, and auto-retrying HTTP 400 unsupported-thinking and context-overflow errors; synchronize manually customized companion avatar shape/color/expression across chat bubbles, participant chips, docked speaker, and switcher; unlock fluid Blaze AI Motion window resizing down to 460x340 for low-res/HiDPI displays via scrollable topbar/composer strips and add Studio-only Fullscreen mode (button + F11, strictly excluded from Classic Omnibar)

* Tue Dec 01 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-20
- Match Blaze Magic Pointer glowing cursor silhouette to BlazeOS stock Moga-Cursor rounded boomerang geometry with rotating prismatic neon contour glow, upgrade Libadwaita 1.10 / Nautilus 51 Frosted Glass CSS to native :root variables with zero double-alpha stacking and modernized pathbar/windowcontrols/hover cards, and add rounded corner clipping to Niri system-app blur rule

* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-19
- Implement Phase 3 SolarWallpaper in pure Rust: Xiaomi SuperWallpaper-inspired SDDM Frame-0 -> Forward Login Glide -> 0%-idle Final Frame desktop wallpaper -> Pre-reversed Desktop-to-SDDM Rewind, Continuous Loop mode via Quickshell WlrLayer.Background (mask: Region {}, auto-pause on fullscreen/GameZone), stock static wallpaper preservation, and SolarUI Settings gallery and preview controls

* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-18
- Implement Phase 2 Blaze Magic Pointer in pure Rust: zero-idle-CPU evdev pointer-shake daemon (strict non-keyboard EVIOCGBIT filter + fullscreen/GameZone guard), 60 FPS Cairo fullscreen Wayland overlay with glowing white prismatic halo cursor and 4-point neon sparkle burst, multi-region freehand lasso/box selection (up to 4 crops), compact frosted-glass Blaze AI Motion multimodal prompt pill wired to blazeai vision pipeline, and SolarUI Settings controls

* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-17
- Add solar-shell play-startup-chime (--force) PipeWire/PulseAudio startup chime engine with per-session stamp guard, AcousticConfig startup_chime_enabled toggle, and SolarUI Settings toggle plus Preview button

* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-16
- Phase 1 system apps modernization: pure-Rust solar-common Libadwaita GTK4 and adw-gtk3 GTK3 CSS synthesis (scoped strictly to Libadwaita tokens/containers with opaque media guard and safe opaque fallback), 4-rule Niri GPU blur manager (desktop system apps + terminal carve-out + mandatory last-rule blur-false exclusion shield for games/browsers/media viewers), non-destructive Flatpak global override merger, We10X snapshot isolation and Caelestia/end4-pC wallpaper hook re-sync, solar-shell sync-appearance CLI invoked on login by solar-session, SolarUI Settings System Apps & Icons controls, and USER+10 CSS provider priority hardening across first-party Rust GTK4 surfaces
* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-15
- Introduce unified system-wide solar-common BlazeAppearanceConfig & WCAG-verified token engine (4 Dark, 2 Light with Better-UI 3-layer shadows, 2 Real Niri GPU Frosted Glass themes, 6 accents, concentric radii, 4px rhythm), live 600ms mtime hot-reload across SolarUI Settings (+ Live Interactive Appearance & Frosted Glass Preview Card), Blaze AI Motion Theme Studio, Classic Omnibar, Solar Welcome, Solar Snap, and Solar Installer; add Niri GPU Kawase blur synchronizer (animation-safe xray true, explicit blur false override when off or Legacy, We10X 0px corner & snapshot sync, non-destructive GTK4/GSettings sync); and add dedicated Voice Chat Stage (VoiceStage, Ctrl+Shift+V) with 240x240 Cairo reactive voice ring, real-time 16 kHz PipeWire PCM RMS metering, adaptive 1.4s silence VAD Hands-Free loop, Spacebar barge-in, and non-blocking chat handoff pill
* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-14
- Expand Blaze AI Studio Local Models catalog with DeepSeek-R1 (1.5B/7B Distill-Qwen/8B), DeepSeek-Coder 6.7B, DeepSeek-Math 7B-RL, and Xiaomi MiMo-7B-RL / MiMo-VL-7B-RL via native Ollama hf.co/ tags, family/capability filters, and custom Ollama tag / local .gguf Modelfile import; add Multi-Brain & Subagent Orchestrator (Orchestrator -> MiMo Coder -> DeepSeek Critic, /usemimobrain /usedeepseekbrain /usehybridbrain /useqwenbrain /usemathbrain /agentloop, sequential VRAM guard, optional llama-server Multi-LoRA hot-swap, collapsible Subagent Flow cards, and Studio Settings Subagents tab); add Multi-Character & Multi-Model Group Chat rooms (Stolas + Persephone with per-participant provider/model binding, live dynamic add/remove, @mention targeting, mini Cairo avatars, live speaking focus, and 1-round cross-critique Debate); fix autonomous project folder comprehension (auto-detected folder paths, pre-loaded smart project bundle, multi-file [DOSYA_OKU: a | b], multi-turn tool history, and dangling-tag synthesis) and focused [WEB_ARA] synthesis; add semantic-preserving prompt enhancement across 1.5B-9B local models and cloud APIs plus 1-click composer Enhance; and add Perchance-style Art-Director hybrid image generation (/gorsel, 6 style presets, hidden negative filter, local 127.0.0.1 diffusion / cloud API / keyless FLUX backends, Save As, Set Wallpaper, Open, and Regenerate)
* Sun Nov 29 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-13
- Fix top glyph clipping of DM Sans 14px in Blaze AI Motion under GTK4 VulkanRenderer by pinning font-variation-settings "opsz" 14 across Studio CSS and popovers, add shared solar-common UiLang/UiLanguagePref (Auto/Tr/En) bilingual core, and localize SolarUI Settings, Blaze AI Motion, Classic Omnibar, BlazeAI personas/agent/voice/local AI hub, Solar Welcome, Solar Snap, Solar Installer, and Living Flow with instant in-place TR/EN switching
* Sun Nov 29 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-12
- Add SDDM Customization tab in SolarUI Settings (custom SDDM wallpaper, user avatar, 24-hour clock, auto-color, and cursor theme/size via Polkit helper), fix Caelestia shell switching on Fedora 45 Qt 6.11.2 by launching quickshell-fedora natively with a Fedora 45 Qt 6.11.2 build of M3Shapes (Apache-2.0, soramanew/m3shapes) and clean /usr/lib64 library precedence, and enforce Moga-Cursor (32px) across all 4 shells (Noctalia, Caelestia, end4-pC, We10X) including We10X Niri/GTK/GSettings enter and leave roundtrips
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
