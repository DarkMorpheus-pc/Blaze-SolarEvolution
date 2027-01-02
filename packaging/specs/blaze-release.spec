Name:           blaze-release
Version:        5.16.0
Release:        1%{?dist}
Summary:        Blaze repository definition, GPG key and OS identity guard
License:        GPL-3.0-or-later
URL:            https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution
BuildArch:      noarch
Source0:        blaze.repo
Source1:        RPM-GPG-KEY-blaze
Source2:        %{name}-%{version}.tar
Requires:       coreutils
Requires:       gawk
Requires:       grep
Recommends:     blaze-akrep
Recommends:     solarui-config
Recommends:     blaze-scap-compat

%description
Installs the Blaze package repository definition, the public GPG signing key,
DNF5 releasever=45 pinning and excludepkgs protections, kernel-install hooks,
and the Blaze SolarEvolution 5.16.0 identity guard so system updates preserve
BlazeOS branding across release files, GRUB entries, Anaconda, and logos.

%prep
%setup -q -c -T -a 2

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar
install -Dpm0644 %{SOURCE0} %{buildroot}/usr/share/dnf5/repos.d/blaze.repo
install -Dpm0644 %{SOURCE1} %{buildroot}/etc/pki/rpm-gpg/RPM-GPG-KEY-blaze

%post
if [ -x /usr/bin/blazeos-sync-identity ]; then
    /usr/bin/blazeos-sync-identity --force --quiet || :
fi

%posttrans
# Heal SUID permissions on FUSE desktop helpers if stripped by older ISO installs
for suid_bin in /usr/bin/fusermount3 /usr/bin/fusermount; do
    if [ -f "$suid_bin" ] && [ ! -u "$suid_bin" ]; then
        chmod 4755 "$suid_bin" 2>/dev/null || :
    fi
done
# Ensure newuidmap/newgidmap use file capabilities ONLY (0755 + cap_setuid/cap_setgid)
# because combining SUID 4755 with file caps drops cap_dac_override and breaks rootless podman!
if [ -f /usr/bin/newuidmap ] && [ -x /usr/sbin/setcap ]; then
    chmod 0755 /usr/bin/newuidmap 2>/dev/null || :
    /usr/sbin/setcap cap_setuid+ep /usr/bin/newuidmap 2>/dev/null || chmod 4755 /usr/bin/newuidmap 2>/dev/null || :
fi
if [ -f /usr/bin/newgidmap ] && [ -x /usr/sbin/setcap ]; then
    chmod 0755 /usr/bin/newgidmap 2>/dev/null || :
    /usr/sbin/setcap cap_setgid+ep /usr/bin/newgidmap 2>/dev/null || chmod 4755 /usr/bin/newgidmap 2>/dev/null || :
fi
# Delegate legacy dconf icon-theme / fedora-workstation cleanup to reversible blaze-config-migrate on live host systems
if [ -d /run/systemd/system ] && [ ! -f /.dockerenv ] && [ ! -f /run/.containerenv ] \
   && [ ! -d /run/initramfs/live ] && [ ! -e /dev/mapper/live-base ]; then
    if [ -x /usr/bin/blaze-config-migrate ]; then
        /usr/bin/blaze-config-migrate --scope system apply >/dev/null 2>&1 || :
    fi
fi
if [ -x /usr/bin/blazeos-sync-identity ]; then
    /usr/bin/blazeos-sync-identity --quiet || :
fi

%transfiletriggerin -- /usr/bin
if grep -E '^/usr/bin/new(uid|gid)map$' >/dev/null 2>&1; then
    if [ -x /usr/sbin/setcap ]; then
        if [ -f /usr/bin/newuidmap ]; then
            chmod 0755 /usr/bin/newuidmap 2>/dev/null || :
            /usr/sbin/setcap cap_setuid+ep /usr/bin/newuidmap 2>/dev/null || :
        fi
        if [ -f /usr/bin/newgidmap ]; then
            chmod 0755 /usr/bin/newgidmap 2>/dev/null || :
            /usr/sbin/setcap cap_setgid+ep /usr/bin/newgidmap 2>/dev/null || :
        fi
    fi
fi

%transfiletriggerin -- /etc /usr/lib /boot/loader/entries /usr/share/pixmaps /usr/share/icons
if grep -E '^(/etc/(os-release|fedora-release|redhat-release|system-release|system-release-cpe|issue(\.net)?|default/grub)|/usr/lib/(os-release|fedora-release|system-release-cpe|issue(\.net)?)|/boot/loader/entries/|/usr/share/(pixmaps|icons)/)' >/dev/null 2>&1; then
    if [ -x /usr/bin/blazeos-sync-identity ]; then
        /usr/bin/blazeos-sync-identity --force --quiet || :
    fi
fi

%transfiletriggerpostun -- /etc /usr/lib /boot/loader/entries /usr/share/pixmaps /usr/share/icons
if grep -E '^(/etc/(os-release|fedora-release|redhat-release|system-release|system-release-cpe|issue(\.net)?|default/grub)|/usr/lib/(os-release|fedora-release|system-release-cpe|issue(\.net)?)|/boot/loader/entries/|/usr/share/(pixmaps|icons)/)' >/dev/null 2>&1; then
    if [ -x /usr/bin/blazeos-sync-identity ]; then
        /usr/bin/blazeos-sync-identity --quiet || :
    fi
fi

%files
/usr/share/dnf5/repos.d/blaze.repo
/etc/pki/rpm-gpg/RPM-GPG-KEY-blaze
/usr/share/blazeos/identity
/usr/share/blazeos/defaults/easter-eggs.conf
/usr/share/blazeos/defaults/update-channel.conf
%attr(0755,root,root) /usr/bin/blazeos-sync-identity
/etc/dnf/vars/releasever
/usr/share/dnf5/vars.d/releasever
/etc/dnf/libdnf5.conf.d/10-blaze-identity.conf
/etc/dnf/protected.d/blaze-release.conf
/etc/dnf/libdnf5-plugins/actions.d/blaze-identity.actions
%attr(0755,root,root) /etc/kernel/install.d/05-blaze-identity.install
%attr(0755,root,root) /etc/kernel/install.d/99-zz-blaze-identity.install
/etc/systemd/system/blazeos-identity-guard.service
/etc/systemd/system/multi-user.target.wants/blazeos-identity-guard.service
/etc/anaconda/profile.d/blazeos-solarevolution.conf
%config(noreplace) /etc/blazeos/easter-eggs.conf
%config(noreplace) /etc/blazeos/update-channel.conf

%changelog
* Sat Jan 02 2027 Blaze Release <release@blazeos.com.tr> - 5.16.0-1
- Bump Blaze SolarEvolution OS release identity and update channel to 5.16.0 and drop unnecessary SUID restoration on legacy glusterfs/nfs helpers
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.4-1
- Bump Blaze SolarEvolution OS release identity and update channel to 5.15.4
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.3-1
- Bump Blaze SolarEvolution OS release identity and update channel to 5.15.3
* Wed Dec 30 2026 Blaze Release <release@blazeos.com.tr> - 5.15.0-1
- Bump Blaze SolarEvolution OS release identity and update channel to 5.15.0
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.4-1
- Bump Blaze SolarEvolution OS release identity and update channel to 5.14.4
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.3-1
- Bump Blaze SolarEvolution OS release identity and update channel to 5.14.3
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-1
- Bump Blaze SolarEvolution OS release identity and update channel to 5.14.2
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.1-1
- Bump Blaze SolarEvolution OS release identity and update channel to 5.14.1
* Sun Dec 27 2026 Blaze Release <release@blazeos.com.tr> - 5.14.0-1
- Bump Blaze SolarEvolution OS release identity and update channel to 5.14.0
* Sun Dec 27 2026 Blaze Release <release@blazeos.com.tr> - 5.13.0-1
- Bump Blaze SolarEvolution OS release identity and update channel to 5.13.0
* Thu Dec 24 2026 Blaze Release <release@blazeos.com.tr> - 5.12.10-1
- Bump Blaze SolarEvolution OS release identity to 5.12.10
* Wed Dec 23 2026 Blaze Release <release@blazeos.com.tr> - 5.12.9-1
- Bump Blaze SolarEvolution OS release identity to 5.12.9
* Tue Dec 22 2026 Blaze Release <release@blazeos.com.tr> - 5.12.8-1
- Bump Blaze SolarEvolution 5.12.8 OS identity and update channel
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.7-1
- Bump Blaze SolarEvolution 5.12.7 OS identity and update channel
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.6-1
- Bump Blaze SolarEvolution 5.12.6 OS identity and update channel
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.5-1
- Bump Blaze SolarEvolution 5.12.5 OS identity and update channel
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.2-1
- Bump Blaze SolarEvolution release identity to 5.12.2
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.1-1
- Bump Blaze SolarEvolution 5.12.1 OS identity and update channel (Portadora macOS BSM, Tam macOS Modu, BERE GUI freeze fix)
* Fri Dec 18 2026 Blaze Release <release@blazeos.com.tr> - 5.11.0-1
- Bump Blaze SolarEvolution 5.11.0 OS identity and update channel
* Wed Dec 16 2026 Blaze Release <release@blazeos.com.tr> - 5.10.4-1
- Bump Blaze SolarEvolution OS release identity to 5.10.4 (+0.00.1 Portadora P2 Build Intelligence, Mock/Reproducible RPM verification, and systemd/QA hardening release)

* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 5.10.3-1
- Bump Blaze SolarEvolution OS release identity to 5.10.3 (+0.00.1 Portadora RPM build engine and security audit release)

* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 5.10.2-1
- Bump Blaze SolarEvolution OS release identity to 5.10.2 (+0.00.1 Portadora security hardening and compatibility release)

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.10.1-1
- Bump Blaze SolarEvolution OS release identity to 5.10.1 (+0.01 major feature release: Pixel Lock/SDDM Clock Styles, Portadora AUR Bridge & Rootless CIL, Blaze Freeze-Guard)

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.09.4-1
- Bump Blaze SolarEvolution OS release identity to 5.09.4 (+0.00.1 fix and optimization release)

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.09.3-1
- Bump Blaze SolarEvolution OS release identity to 5.09.3 (+0.00.1 hotfix release)

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 5.09.2-1
- Bump Blaze SolarEvolution OS series to 5.09.2 (+0.00.1 hotfix release: Qt 6.12 Quickshell ABI resilience, watchdog circuit-breaker, and solarui-shells dependency enforcement)

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 5.09.1-1
- Bump Blaze SolarEvolution OS series to 5.09.1 (+0.01 feature release: FireBond Continuity Apps & Relay, Multi-Shell Integration, Periodic AI Digest & Proactive Greeting) across release identity files, update-channel defaults, and BLS title guard

* Sat Dec 12 2026 Blaze Release <release@blazeos.com.tr> - 5.07.1-1
- Bump Blaze SolarEvolution OS series to 5.07.1 (+0.01 feature release: Blaze Agent Hub) across release identity files, update-channel defaults, and BLS title guard

* Fri Dec 11 2026 Blaze Release <release@blazeos.com.tr> - 5.06.2-1
- Bump Blaze SolarEvolution OS series to 5.06.2 (+0.00.1 critical offline-update and GRUB rollback fix release) across release identity files, update-channel defaults, and BLS title guard

* Thu Dec 10 2026 Blaze Release <release@blazeos.com.tr> - 5.06.1-1
- Bump Blaze SolarEvolution OS series to 5.06.1 (+0.01 feature release per semantic versioning policy) across release identity files, update-channel defaults, and BLS title guard

* Tue Dec 08 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-7
- Ship multi-user.target.wants/blazeos-identity-guard.service symlink and /usr/share/blazeos/defaults/{easter-eggs.conf,update-channel.conf} declaratively, mark update-channel.conf %%config(noreplace), and replace non-reversible scriptlet rm/sed/ln mutations with blaze-config-migrate
* Wed Dec 02 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-6
- Ship /etc/blazeos/easter-eggs.conf (noreplace config) default configuration for offline update easter egg mode and trigger probability
* Sat Nov 28 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-5
- Add RPM file trigger on /usr/bin/newuidmap and /usr/bin/newgidmap using explicit /usr/sbin/setcap so shadow-utils upgrades never combine SUID 4755 with file capabilities
* Fri Nov 27 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-4
- Shorten blaze.repo metadata_expire to 15m so new BlazeHouse OTA releases appear promptly
* Fri Nov 27 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-3
- Heal missing fusermount3/FUSE SUID bits, capability-only newuidmap/newgidmap permissions, and uninstalled Papirus-Dark dconf icon theme baseline in %%posttrans

* Thu Nov 26 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-2
- Recommend blaze-akrep, solarui-config, and blaze-scap-compat for seamless in-place upgrades from 5.05

* Tue Nov 24 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-1
- Bump SolarEvolution identity to 5.05.1 with BLAZE_BASE_ID=fedora and BLAZE_BASE_VERSION_ID=45

* Mon Nov 23 2026 Blaze Release <release@blazeos.com.tr> - 5.05-3
- Update Blaze-SolarEvolution GitHub URLs and add /etc/blazeos/update-channel.conf for BlazeHouse channel upgrades

* Mon Nov 23 2026 Blaze Release <release@blazeos.com.tr> - 5.05-2
- Embed Blaze SolarEvolution 5.05 identity guard, DNF5 releasever=45 pinning, excludepkgs, kernel-install hooks, and RPM file triggers

* Mon Oct 26 2026 Blaze Release <release@blazeos.com.tr> - 5.05-1
- Initial blaze-release package
