%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none
# Binary repack of artefacts built from the repositories listed in SOURCES.md
Name:           blaze-tools
Version:        5.16.0
Release:        1%{?dist}
Summary:        BlazeOS helper tools and installers
License:        GPL-3.0-or-later
URL:            https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution
Source0:        %{name}-%{version}.tar
BuildArch:      noarch
Requires:       bash
Requires:       python3
Requires:       libdnf5-plugin-actions
Recommends:     blaze-recovery

%description
Post-install, desktop provisioning, NVIDIA/Waydroid/Limine helpers, bootloader switcher, optimizer, session diagnostics and the solar-torture soak test.

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar

%files
/usr/bin/blaze-bootloader
/usr/bin/blaze-optimize
/usr/bin/blazeos-apply-install-choices
/usr/bin/blazeos-control
/usr/bin/blazeos-desktop-provision
/usr/bin/blazeos-limine-install
/usr/bin/blazeos-nvidia-setup
/usr/bin/blazeos-postinstall
/usr/bin/blazeos-remove-solarui
/usr/bin/blazeos-session-diagnose
/usr/bin/blazeos-waydroid-setup
/usr/bin/blazeos-welcome
/usr/bin/solar-torture
%attr(0755,root,root) /usr/bin/blaze-snapshot
%attr(0755,root,root) /usr/bin/blaze-tpm-shield
%attr(0755,root,root) /usr/libexec/blaze-style-center-first-run
%attr(0755,root,root) /usr/libexec/blazeos-apply-logos
%attr(0755,root,root) /usr/libexec/blazeos-mglru-policy
%attr(0755,root,root) /usr/libexec/blazeos-offline-easter-ctl
%attr(0755,root,root) /usr/libexec/blazeos-offline-progress-filter
%attr(0755,root,root) /usr/libexec/blazeos-offline-update
%attr(0755,root,root) /usr/libexec/blazeos-system-health
%attr(0755,root,root) /usr/libexec/blazeos-update
%attr(0755,root,root) /usr/libexec/blazeos-update-notifier
%attr(0755,root,root) /usr/libexec/blazeos-wayland-session-ready
%attr(0755,root,root) /usr/libexec/blazeos-welcome-helper
%attr(0755,root,root) /usr/libexec/livesys/sessions.d/livesys-solarui
%config(noreplace) /etc/udev/rules.d/60-blaze-io-schedulers.rules
/etc/dnf/libdnf5-plugins/actions.d/blaze-snapshot.actions
%attr(0755,root,root) /etc/kernel/install.d/96-blaze-limine.install
%dir /usr/lib/blaze
%dir /usr/lib/blaze/health-check
%dir /usr/lib/blaze/health-check/required.d
%dir /usr/lib/blaze/health-check/wanted.d
%attr(0755,root,root) /usr/lib/blaze/health-check/required.d/*
%attr(0755,root,root) /usr/lib/blaze/health-check/wanted.d/*

%changelog
* Sat Jan 02 2027 Blaze Release <release@blazeos.com.tr> - 5.16.0-1
- Add protected Day-0 factory snapshot commands & disk headroom preflight in blaze-snapshot, require libdnf5-plugin-actions, ship blaze-tpm-shield opt-in LUKS2+TPM2 helper, optimize boot/ZRAM/Btrfs noatime & 5.16.0 hygiene in blaze-optimize, and add prepare-security/policy-status to blazeos-update
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.4-1
- Align blaze-tools package version to Blaze SolarEvolution 5.15.4
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.3-1
- Preserve AccountsService metadata via confined --apply-session in blazeos-control (B-09), switch blazeos-remove-solarui to non-destructive rpm-V-clean session masking (B-08), migrate livesys-solarui choices to 0700 /run/anaconda/choices (B-07), and tier liveinst MemoryHigh for 4 GiB VMs
* Wed Dec 30 2026 Blaze Release <release@blazeos.com.tr> - 5.15.0-1
- Add pending-reboot-after-swap guard to blazeos-offline-update, harden blazeos-postinstall and 60-blaze-io-schedulers.rules, and align with Blaze SolarEvolution 5.15.0
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.4-1
- Align blaze-diag and core utilities with Blaze SolarEvolution 5.14.4
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.3-1
- Consolidate blaze-diag PKG-001/PKG-003 fixes and align with Blaze SolarEvolution 5.14.3
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-2
- Fix ShellCheck directory creation hygiene in blazeos-system-health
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
- Align with Blaze SolarEvolution 5.12.9 optimized Anaconda Cockpit WebUI
* Tue Dec 22 2026 Blaze Release <release@blazeos.com.tr> - 5.12.8-1
- Align with Blaze SolarEvolution 5.12.8 (optical Liquid/Frosted Glass clock shaders & FireHub 5.05.1-5 reliability overhaul)
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.7-1
- Align with Blaze SolarEvolution 5.12.7 (Pure-Rust Portadora WebUI & Blaze Motion 0.1.0-4)
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.6-1
- Align with Blaze SolarEvolution 5.12.6 (Portadora AUR Bridge WebKitGTK 6.0 WebUI & Universe Motion Studio 0.1.0-7)
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.5-1
- Align with Blaze SolarEvolution 5.12.5 (BSM TR/EN WebUI + transparent logo, Blaze Motion F8 hotkey live Niri sync)
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.2-1
- Align blaze-tools with Blaze SolarEvolution 5.12.2
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.1-1
- Seed per-user blaze-bsm.kdl rules once in blazeos-wayland-session-ready and align blaze-tools with 5.12.1
* Fri Dec 18 2026 Blaze Release <release@blazeos.com.tr> - 5.11.0-1
- Bump Blaze SolarEvolution 5.11.0 helper tools version
* Wed Dec 16 2026 Blaze Release <release@blazeos.com.tr> - 5.10.4-1
- Align blaze-tools with Blaze SolarEvolution 5.10.4 release series

* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 5.10.3-1
- Read OS identity dynamically from /etc/os-release in blazeos-control and blazeos-update-notifier and align with 5.10.3

* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 5.10.2-1
- Align blaze-tools with Blaze SolarEvolution 5.10.2 release series

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.10.1-1
- Align blaze-tools with Blaze SolarEvolution 5.10.1, fix /etc/subuid and /etc/subgid synchronization for renamed primary users in blazeos-postinstall for rootless Portadora/podman, and start blaze-freeze-guard.service while suppressing startup chime on Freeze-Guard revivals in blazeos-wayland-session-ready

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.09.4-1
- Align blaze-tools with Blaze SolarEvolution 5.09.4 release series

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.09.3-1
- Align blaze-tools with Blaze SolarEvolution 5.09.3 release series

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 5.09.2-1
- Bump blaze-tools to 5.09.2-1 (+0.00.1 hotfix release)

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 5.09.1-1
- Bump blaze-tools to 5.09.1-1 (+0.01 feature release)

* Sat Dec 12 2026 Blaze Release <release@blazeos.com.tr> - 5.07.1-1
- Bump blaze-tools to 5.07.1-1 (+0.01 feature release)

* Fri Dec 11 2026 Blaze Release <release@blazeos.com.tr> - 5.06.2-1
- Fix premature dnf5 offline _execute login1 Reboot/PowerOff race via DNF_SYSTEM_UPGRADE_NO_REBOOT=1 in blazeos-offline-update so txn-commit, grub-sync, and BERE vault refresh always complete before rebooting
- Preserve offline-transaction-state.toml poweroff_after intent, default offline trial count to 1 (overridable via BLAZE_OFFLINE_BOOT_TRIES), scrub /system-update on failure/completion, and stop swallowing blaze-bootctl stderr logs

* Wed Dec 09 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-16
- Expand Live ISO Firefox 158 auxiliary-process, ML/translations, cache, VM software-WebRender, and deferred cgroup v2 MemoryHigh/reclaim controls in livesys-solarui
- Escape all Pango markup ampersands (&amp;) in blazeos-control Adwaita row and group titles so English-locale rows never render blank
* Wed Dec 09 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-15
- Ship /usr/libexec/blazeos-mglru-policy selective MGLRU and EEVDF/sched_ext boundary engine and integrate mglru policy evaluation/application into blaze-optimize
* Tue Dec 08 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-14
- Add 3-tier vendor/etc/conf.d layered configuration resolution in blazeos-offline-easter-ctl and blazeos-update-notifier
* Tue Dec 08 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-13
- Recommend blaze-recovery so generation registry, layout migration, kernel pinning, and boot state binaries accompany transactional update and health scripts by default
* Tue Dec 08 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-12
- Handle post-commit DNF5 offline reboot IPC fallback cleanly in blazeos-offline-update after verified history Status: Ok so valid updates trigger txn-commit rather than false txn-abort
* Tue Dec 08 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-11
- Add Sprint 1 Stage 7 Tier 1 System Health checks (/usr/lib/blaze/health-check/{required.d,wanted.d}) and /usr/libexec/blazeos-system-health gate runner, plus Tier 2 diagnostic sections in blazeos-session-diagnose
* Tue Dec 08 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-10
- Add Sprint 1 Stage 6 degraded early-userspace Limine rollback integration, kernel-install sync hook (96-blaze-limine.install), and honest UI/CLI disclosures
* Mon Dec 07 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-9
- Write live-only Firefox single-process and zero-telemetry preferences (zz-blaze-live-installer.js) inside livesys-solarui to reduce Anaconda WebUI Live ISO memory and CPU contention, and ensure blazeos-postinstall cleans them up on installed boots

* Thu Dec 03 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-8
- Pass WEBKIT_DISABLE_DMABUF_RENDERER=1 when launching blaze-house from blazeos-control and blazeos-update-notifier to avoid double-exec cold startup latency
* Wed Dec 02 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-7
- Add passive evdev/ALSA easter egg controller (/usr/libexec/blazeos-offline-easter-ctl), offline-update integration, and blazeos-update easter egg configuration subcommands
* Tue Dec 01 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-6
- Reconcile canonical desktop wallpaper and SDDM wallpaper on Wayland session startup via solar-shell sync-wallpaper in blazeos-wayland-session-ready
* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-5
- Raise blazeos-control GTK4/Libadwaita CssProvider priority to STYLE_PROVIDER_PRIORITY_USER + 10 so user-level ~/.config/gtk-4.0/gtk.css Light/Frosted theming never clashes with Blaze Control Center
* Sun Nov 29 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-4
- Add automatic locale detection (SOLARUI_LANG, SolarConfig ui_language, system locale) and live TR/EN toggle across blazeos-welcome first-boot wizard
* Sat Nov 28 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-3
- Use capability-only 0755 + cap_setuid/cap_setgid instead of SUID 4755 on newuidmap/newgidmap in blazeos-postinstall
* Thu Nov 26 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-2
- Ship unprivileged BlazeHouse desktop update notifier and trigger armored BERE vault refresh during offline updates
* Tue Nov 24 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-1
- Complete ownership of Blaze libexec helpers, livesys session hook, and udev I/O scheduler rules
* Mon Oct 26 2026 Blaze Release <release@blazeos.com.tr> - 5.05-1
- Initial RPM packaging of blaze-tools for the Blaze repository
