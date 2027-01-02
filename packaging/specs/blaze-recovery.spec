%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none
# Binary repack of artefacts built from the repositories listed in SOURCES.md
Name:           blaze-recovery
Version:        5.16.0
Release:        1%{?dist}
Summary:        BlazeOS BERP/BERE emergency recovery environment
License:        GPL-3.0-or-later
URL:            https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution
Source0:        %{name}-%{version}.tar
ExclusiveArch:  x86_64
Requires:       python3

%description
Graphical recovery environment (BERE) with swipe-to-confirm actions, recovery backend and the terminal Screen of Death.

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar

%posttrans
if [ ! -e /run/initramfs/live ] && [ ! -e /dev/mapper/live-base ]; then
    if ! (command -v systemd-detect-virt >/dev/null 2>&1 && systemd-detect-virt --container --quiet 2>/dev/null); then
        if [ -f /etc/grub.d/08_fallback_counting ]; then
            chmod 0644 /etc/grub.d/08_fallback_counting 2>/dev/null || :
        fi
        if [ -f /boot/grub2/grub.cfg ] && [ -x /usr/bin/blaze-bootctl ]; then
            /usr/bin/blaze-bootctl grub-sync >/dev/null 2>&1 || :
        fi
        if command -v blkid >/dev/null 2>&1 && [ -n "$(blkid -L BLAZE_REC 2>/dev/null || true)" ]; then
            mkdir -p -m 0755 /var/lib/blazeos 2>/dev/null || :
            printf 'rpm:blaze-recovery-%{version}-%{release}\n' > /var/lib/blazeos/bere-vault-needs-refresh 2>/dev/null || :
            if [ -d /run/systemd/system ] && command -v systemctl >/dev/null 2>&1; then
                systemctl daemon-reload >/dev/null 2>&1 || :
                systemctl start --no-block blazeos-bere-vault-refresh.service >/dev/null 2>&1 || :
            fi
        fi
    fi
fi

%files
/usr/bin/blaze-recovery
/usr/bin/blaze-gen
/usr/bin/blaze-layout
/usr/bin/blaze-kernel-pin
/usr/bin/blaze-bootctl
/usr/bin/blaze-config-migrate
/usr/bin/blaze-doctor
/usr/share/polkit-1/actions/tr.com.blazeos.doctor.policy
/usr/bin/berp-recovery-gui
/usr/bin/blaze-recovery-gui-launcher
/usr/bin/blaze-death-screen
/usr/libexec/blazeos-provision-bere-vault
/usr/share/berp-recovery
/usr/lib/dracut/modules.d/99blaze-bere
%config(noreplace) /etc/dracut.conf.d/99-blaze-bere.conf
%config(noreplace) /etc/udev/rules.d/99-blaze-recovery-vault.rules
%attr(0755,root,root) /etc/grub.d/09_berp
%attr(0755,root,root) /etc/grub.d/99_berp
%attr(0755,root,root) /etc/kernel/install.d/95-blaze-bere-vault.install
/etc/systemd/system/blaze-recovery.service
/etc/systemd/system/blaze-recovery.target
/etc/systemd/system/blaze-recovery.target.wants
/etc/systemd/system/blaze-recovery-gui.service
/etc/systemd/system/blaze-recovery-gui.target
/etc/systemd/system/blaze-recovery-gui.target.wants
/etc/systemd/system/blazeos-bere-vault-refresh.service
/etc/systemd/system/multi-user.target.wants/blazeos-bere-vault-refresh.service

%changelog
* Sat Jan 02 2027 Blaze Release <release@blazeos.com.tr> - 5.16.0-1
- Add reversible Btrfs noatime fstab (Step 0006) and 5.16.0 sysctl hardening (Step 0007) migrations to blaze-config-migrate, switch BERE vault squashfs generation to multi-core zstd level 3, and bump BERP_VERSION to 5.16.0
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.4-1
- Bump BERP/BERE version string to Blaze SolarEvolution 5.15.4
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.3-1
- Disable redundant 0-rescue dracut image (dracut_rescue_image=no), harden /run/anaconda/choices (B-07), and optimize BLAZE_REC vault copy to single-pass posix_fallocate + streaming SHA-256 with live progress
* Wed Dec 30 2026 Blaze Release <release@blazeos.com.tr> - 5.15.0-1
- Harden blaze-bootctl Btrfs rollback state machine with boot-state.lock, pending-reboot-after-swap mutation guard, nested snapshot safety, and blaze-death-screen diagnostics
- Bump BERP_VERSION to 5.15.0
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.4-1
- Bump BERP_VERSION to 5.14.4 for stability and verification release
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.3-1
- Bump BERP_VERSION to 5.14.3; consolidate BERE U1/U3 auto-recovery, fstab timeout, and EFI grub stub fixes
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-4
- Sync updated blazeos-provision-bere-vault sync_efi_grub_fallback_stub() fix (remove early return 0 so fallback rewrite always runs when gen_grub_cfgstub delegates to stale stub)
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-3
- Update blaze-doctor PKG-001 postinstall allowlist for blazeos-postinstall.service, bypass systemctl isolate in blaze-death-screen when local-fs.target failed, and upgrade legacy EFI GRUB stubs via sync_efi_grub_fallback_stub()
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-2
- Harden blaze-recovery-gui.service, add dracut 99blaze-bere fstab 20s device timeout hook, and update blaze-doctor PKG-001/PKG-003 diagnostics
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-1
- Bump BERP_VERSION to 5.14.2 and align with Blaze SolarEvolution 5.14.2
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.1-1
- Bump BERP_VERSION to 5.14.1 and align with Blaze SolarEvolution 5.14.1
* Sun Dec 27 2026 Blaze Release <release@blazeos.com.tr> - 5.14.0-1
- Bump BERP_VERSION to 5.14.0 and align with Blaze SolarEvolution 5.14.0
* Sun Dec 27 2026 Blaze Release <release@blazeos.com.tr> - 5.13.0-1
- Bump BERP_VERSION to 5.13.0 and align with Blaze SolarEvolution 5.13.0
* Thu Dec 24 2026 Blaze Release <release@blazeos.com.tr> - 5.12.10-1
- Align with Blaze SolarEvolution 5.12.10
* Wed Dec 23 2026 Blaze Release <release@blazeos.com.tr> - 5.12.9-1
- Bump BERP/BERE recovery binary and package to Blaze SolarEvolution 5.12.9
* Tue Dec 22 2026 Blaze Release <release@blazeos.com.tr> - 5.12.8-1
- Align with Blaze SolarEvolution 5.12.8 (optical Liquid/Frosted Glass clock shaders & FireHub 5.05.1-5 reliability overhaul)
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.7-1
- Align with Blaze SolarEvolution 5.12.7 (Pure-Rust Portadora WebUI & Blaze Motion 0.1.0-4)
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.6-1
- Align with Blaze SolarEvolution 5.12.6 (Portadora AUR Bridge WebKitGTK 6.0 WebUI & Universe Motion Studio 0.1.0-7)
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.5-1
- Align with Blaze SolarEvolution 5.12.5 (BSM TR/EN WebUI + transparent logo, Blaze Motion F8 hotkey live Niri sync)
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.2-1
- Align blaze-recovery with Blaze SolarEvolution 5.12.2
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.1-1
- Fix BERE GUI 100% CPU MutationObserver microtask freeze, upgrade RecoveryAPIHandler to ThreadingHTTPServer with mount locks, deduplicate app.js bootstrap token fetches, and bump to 5.12.1
* Fri Dec 18 2026 Blaze Release <release@blazeos.com.tr> - 5.11.0-1
- Bump Blaze SolarEvolution 5.11.0 release version
* Wed Dec 16 2026 Blaze Release <release@blazeos.com.tr> - 5.10.4-1
- Bump BERP CLI version to 5.10.4 and align recovery package with Blaze SolarEvolution 5.10.4

* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 5.10.3-1
- Harden berp-recovery-gui with kernel peer-UID + non-zero inode verification, single-use BOOT_NONCE 303 HttpOnly session cookie, bounded Content-Length, READONLY_GET_ENDPOINTS, and update BERP CLI version to 5.10.3

* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 5.10.2-1
- Align blaze-recovery with Blaze SolarEvolution 5.10.2 release series

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.10.1-1
- Align blaze-recovery with Blaze SolarEvolution 5.10.1 release series

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.09.4-1
- Align blaze-recovery with Blaze SolarEvolution 5.09.4 release series

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.09.3-1
- Align blaze-recovery with Blaze SolarEvolution 5.09.3 release series

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 5.09.2-1
- Bump blaze-recovery to 5.09.2-1 (+0.00.1 hotfix release)

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 5.09.1-1
- Bump blaze-recovery to 5.09.1-1 (+0.01 feature release)

* Sat Dec 12 2026 Blaze Release <release@blazeos.com.tr> - 5.07.1-1
- Bump blaze-recovery to 5.07.1-1 (+0.01 feature release)

* Fri Dec 11 2026 Blaze Release <release@blazeos.com.tr> - 5.06.2-1
- Scrub stale /system-update and DNF5 offline state files on every restored Btrfs root subvolume and reconcile rollback in blaze-bootctl so snapshots taken inside system-update.target never bootloop
- Add top-level GRUB instant rollback/cancel entry (hotkey r) in 99_berp using pinned blaze_fallback_kernel + fallback snapshot with blaze.rollback=1 handling in blaze-bootctl reconcile-boot, fix 99_berp kernel version sorting, extend 09_berp trial/fallback menu window to 3s, and silence early-boot D-Bus reboot noise

* Wed Dec 09 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-10
- Add read-only Hardware Health Monitor rules (HW-001..HW-004: Btrfs device stats, NVMe/SATA SMART, thermal/throttling, ZRAM/Linux PSI) and --sys-root telemetry JSON schema to blaze-diag and blaze-doctor
* Wed Dec 09 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-9
- Add background QoS CPUWeight/IOWeight/MemoryHigh limits to blazeos-bere-vault-refresh.service
* Tue Dec 08 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-8
- Ship Sprint 2 Stage 2 shared deterministic diagnostic library (blaze-diag), /usr/bin/blaze-doctor CLI, and Polkit policy tr.com.blazeos.doctor.policy
* Tue Dec 08 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-7
- Ship Sprint 2 Stage 1 reversible numbered configuration migration CLI (/usr/bin/blaze-config-migrate) with SHA-256 pre-image backups and hash-chained audit ledger
* Tue Dec 08 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-6
- Ship Sprint 1 reliability engines (blaze-gen, blaze-layout, blaze-kernel-pin, blaze-bootctl), integrate 09_berp GRUB boot-counting rollback adapter, and update blaze-recovery Tier 2 per-user session config awareness
* Sat Dec 05 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-5
- Tighten /home/preserved_data and per-user recovery directories from 0755 to 0700 in blaze-recovery
- Harden berp-recovery-gui /api/bootstrap with Host, Origin, and Sec-Fetch-Site validation and extend bere-recovery.log redaction to shadow hashes, Bearer tokens, and API key prefixes
* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-4
- Sync berp-recovery-gui with the user's SolarUI appearance theme via /api/theme target-root config scan (Dark, Light, and Frosted Glass CSS presets with Better-UI layered shadows) and add a quiet header theme switcher pill
* Sun Nov 29 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-3
- Add full Turkish and English (TR/EN) bilingual support with locale auto-detection and pre-login TR/EN toggle across berp-recovery-gui recovery backend and interface
* Thu Nov 26 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-2
- Add SHA-256 and RPMDB-verified physical BLAZE_REC vault self-update overlay, dracut pre-pivot mount guard, kernel refresh hook, and UI unslop polish
* Tue Nov 24 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-1
- Transactional GRUB/EFI repair, recovery systemd units, and GRUB hooks
* Mon Nov 23 2026 Blaze Release <release@blazeos.com.tr> - 5.05-2
- Support optional full-OS BLAZE_REC vault, SHA-256 Zero-USB kexec reinstall, and udev RO lock
* Mon Oct 26 2026 Blaze Release <release@blazeos.com.tr> - 5.05-1
- Initial RPM packaging of blaze-recovery for the Blaze repository
