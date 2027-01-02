%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none
%global __requires_exclude ^/usr/bin/fish$

Name:           solarui-config
Version:        5.16.0
Release:        1%{?dist}
Summary:        SolarUI and BlazeOS system, compositor, skeleton, and service configurations
License:        GPL-3.0-or-later AND MIT AND OFL-1.1
URL:            https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution
Source0:        %{name}-%{version}.tar
BuildArch:      noarch
Requires:       solarui = %{version}-%{release}
Requires:       solarui-shells = %{version}-%{release}
Requires:       solarui-caelestia = %{version}-%{release}
Requires:       blaze-tools
Requires:       blaze-icon-theme
Requires:       xdg-desktop-portal
Requires:       xdg-desktop-portal-gtk
Requires:       xdg-desktop-portal-gnome
Recommends:     adw-gtk3-theme

%description
Blaze-authored system, Niri compositor, NetworkManager, sysctl, systemd unit,
Plymouth theme, Wayland session, and skeleton configuration defaults.

%prep
%setup -q -c

%build

%install
mkdir -p %{buildroot}
cp -a . %{buildroot}/
rm -f %{buildroot}/%{name}-%{version}.tar
# Deduplicate byte-identical assets (wallpapers, etc.) via intra-tree hardlinks
# so RPM payloads stay well under GitHub Pages' 100 MiB file limit without
# ever creating cross-filesystem hardlinks between /etc and /usr.
python3 - "%{buildroot}" <<'PY'
import hashlib, os, stat, sys
root = sys.argv[1]
for subtree in ("usr/share", "etc/skel"):
    base = os.path.join(root, subtree)
    if not os.path.isdir(base):
        continue
    seen = {}
    for dp, _dns, fns in os.walk(base):
        for fn in sorted(fns):
            p = os.path.join(dp, fn)
            st = os.lstat(p)
            if not stat.S_ISREG(st.st_mode) or st.st_size < 4096:
                continue
            h = hashlib.sha256()
            with open(p, "rb") as fh:
                for chunk in iter(lambda: fh.read(1048576), b""):
                    h.update(chunk)
            key = (st.st_size, st.st_mode & 0o7777, h.hexdigest())
            if key in seen:
                os.unlink(p)
                os.link(seen[key], p)
            else:
                seen[key] = p
PY

%files
%config(noreplace) /etc/NetworkManager/conf.d/00-blaze-network.conf
%attr(0755,root,root) /etc/NetworkManager/dispatcher.d/99-blazeos-provision.sh
%config(noreplace) %attr(0600,root,root) /etc/NetworkManager/system-connections/10-wired-autoconnect.nmconnection
/etc/anaconda/conf.d/99-blazeos.conf
%config(noreplace) /etc/environment.d/20-blaze-cursor.conf
%config(noreplace) /etc/fastfetch/config.jsonc
/etc/profile.d/blaze-fastfetch.sh
/etc/profile.d/blaze-noctalia.sh
/etc/profile.d/zz-blaze-new-year.sh
/etc/flatpak/remotes.d/flathub.flatpakrepo
%config(noreplace) /etc/sddm/niri.kdl
%config(noreplace) /etc/sddm/weston.ini
%config(noreplace) /etc/sddm.conf.d/10-blaze-theme.conf
%dir /etc/solarui
%config(noreplace) /etc/solarui/niri.kdl
%config(noreplace) /etc/sysctl.d/99-blaze-optimization.conf
/etc/systemd/resolved.conf.d/fallback_dns.conf
%dir /etc/systemd/zram-generator.conf.d
%config(noreplace) /etc/systemd/zram-generator.conf.d/10-blazeos.conf
/etc/systemd/system/blaze-boot-reconcile.service
/etc/systemd/system/blaze-boot-success.service
/etc/systemd/system/blaze-config-migrate.service
/etc/systemd/system/blaze-optimization.service
/etc/systemd/system/blazeos-apply-install-choices.service
/etc/systemd/system/blazeos-desktop-provision.service
/etc/systemd/system/blazeos-nvidia-firstboot.service
/etc/systemd/system/blazeos-oobe-hygiene.service
/etc/systemd/system/blazeos-plymouth-failsafe.service
/etc/systemd/system/blazeos-postinstall.service
/etc/systemd/system/akmods.service.d
/etc/systemd/system/plymouth-quit.service.d
/etc/systemd/system/plymouth-quit-wait.service.d
/etc/systemd/system/dnf5-offline-transaction.service.d
/etc/systemd/system/emergency.service.d
/etc/systemd/system/rescue.service.d
/etc/systemd/system/sddm.service.d
/etc/systemd/system/graphical.target.wants/blazeos-apply-install-choices.service
/etc/systemd/system/graphical.target.wants/blazeos-desktop-provision.service
/etc/systemd/system/graphical.target.wants/blazeos-oobe-hygiene.service
/etc/systemd/system/multi-user.target.wants/blazeos-postinstall.service
/etc/systemd/system/multi-user.target.wants/blaze-config-migrate.service
/etc/systemd/system/sysinit.target.wants/blaze-boot-reconcile.service
/etc/systemd/system-preset/00-blazeos.preset
/etc/xdg/autostart/blaze-style-center-first-run.desktop
%config(noreplace) /etc/xdg/mimeapps.list
/etc/udev/rules.d/70-blazeos-magic-pointer.rules
/etc/udev/rules.d/71-blazeos-live-uinput.rules
/etc/modules-load.d/blazeos-uinput.conf
/etc/skel/.config
/etc/skel/.icons
/etc/skel/.local
/etc/skel/Desktop
/etc/skel/Pictures
/etc/skel/Resimler
/usr/lib/modprobe.d/blazeos-usb-quirks.conf
/usr/lib/sddm/sddm.conf.d/10-blaze-defaults.conf
/usr/lib/tmpfiles.d/blazeos-sddm.conf
/usr/lib/systemd/user/blazeos-update-notifier.service
/usr/lib/systemd/user/blazeos-update-notifier.timer
/usr/lib/systemd/user/timers.target.wants/blazeos-update-notifier.timer
/usr/lib/systemd/user/blaze-freeze-guard.service
/usr/lib/systemd/user/graphical-session.target.wants/blaze-freeze-guard.service
/usr/lib/systemd/user/solar-crash-watch.service
/usr/lib/systemd/user/graphical-session.target.wants/solar-crash-watch.service
/usr/lib/systemd/user/niri.service.d
/usr/lib/systemd/user/pipewire.service.d
/usr/lib/systemd/user/wireplumber.service.d
%attr(0755,root,root) /usr/local/bin/gnome-control-center
/usr/share/blaze-kinetic-glass
/usr/share/applications/blaze-gamezone.desktop
/usr/share/applications/blazeos-control.desktop
/usr/share/applications/blazeos-waydroid-setup.desktop
/usr/share/applications/blazeos-welcome.desktop
/usr/share/applications/blaze-style-center.desktop
/usr/share/applications/blaze-system-monitor.desktop
/usr/share/applications/blaze-power-manager.desktop
/usr/share/applications/solar-settings.desktop
/usr/share/applications/solar-welcome.desktop
/usr/share/applications/solarui-mimeapps.list
/usr/share/backgrounds/blazeos/default.png
/usr/share/backgrounds/blazeos/galaxy.png
/usr/share/backgrounds/blazeos/Wallpaper1s.jpg
/usr/share/backgrounds/blazeos/Wallpaper2s.jpg
/usr/share/backgrounds/blazeos/Wallpaper3s.jpg
/usr/share/backgrounds/blazeos/Wallpaper4s.jpg
/usr/share/backgrounds/blazeos/Wallpaper5s.jpg
/usr/share/backgrounds/blazeos/Wallpaperdefault.jpg
/usr/share/backgrounds/blazeos/wallpapergreen.jpeg
/usr/share/backgrounds/blazeos/wallpaperplant.jpeg
/usr/share/backgrounds/blazeos/wallpaperyellow.jpeg
/usr/share/blazeos/ascii-logo.txt
/usr/share/blazeos/clock-styles
/usr/share/blazeos/defaults/mimeapps.list
/usr/share/blazeos/defaults/plymouthd.conf
/usr/share/blazeos/defaults/sddm-10-blaze-theme.conf
/usr/share/blazeos/defaults/qos-mglru.conf
/usr/share/blazeos/fastfetch
/usr/share/blazeos/gdm
/usr/share/blazeos/grub-efi-stub.cfg
/usr/share/blazeos/icons
/usr/share/blazeos/overlay
/usr/share/blazeos/wallpapers
%doc /usr/share/doc/blazeos
/usr/share/doc/blaze-style-center
/usr/share/fonts/blazeos
%license /usr/share/licenses/blazeos-control
/usr/share/glib-2.0/schemas/99_blazeos-appearance.gschema.override
/usr/share/glib-2.0/schemas/99_blazeos-background.gschema.override
/usr/share/glib-2.0/schemas/99_blazeos-cursor.gschema.override
/usr/share/glib-2.0/schemas/99_blazeos-wm.gschema.override
/usr/share/icons/Moga-Cursor
/usr/share/icons/hicolor/128x128/apps/application-generic.png
/usr/share/icons/hicolor/128x128/apps/blaze-system-monitor.png
/usr/share/icons/hicolor/128x128/apps/solar-settings.png
/usr/share/icons/hicolor/256x256/apps/blaze-gamezone.png
/usr/share/icons/hicolor/256x256/apps/solarui.png
/usr/share/icons/hicolor/48x48/apps/solarui.png
/usr/share/icons/hicolor/scalable/apps/blazeos-logo.svg
/usr/share/icons/hicolor/scalable/apps/blazeos-symbolic.svg
/usr/share/icons/hicolor/scalable/apps/solarui.svg
/usr/share/pixmaps/blaze-logo.png
/usr/share/pixmaps/solar-logo.png
/usr/share/plymouth/themes/blazeos
/usr/share/sounds/blazeos
/usr/share/sddm/themes/pixie
%attr(0755,root,root) /usr/libexec/blazeos-power-ctl
%attr(0755,root,root) /usr/libexec/blazeos-sddm-compositor
%attr(0755,root,root) /usr/libexec/blazeos-sddm-customize
%attr(0755,root,root) /usr/libexec/blazeos-sddm-sync-wallpaper
%attr(0755,root,root) /usr/libexec/blazeos-wallpaper-portal
%attr(0755,root,root) /usr/libexec/blazeos-plymouth-failsafe
/usr/share/dbus-1/services/org.blazeos.WallpaperPortal.service
/usr/share/polkit-1/actions/tr.com.blazeos.PowerControl.policy
/usr/share/polkit-1/actions/tr.com.blazeos.SddmCustomize.policy
/usr/share/polkit-1/actions/tr.com.blazeos.SddmSyncWallpaper.policy
/usr/share/polkit-1/rules.d/50-blazeos-power-control.rules
/usr/share/polkit-1/rules.d/50-blazeos-sddm-wallpaper.rules
%config(noreplace) /usr/share/wayland-sessions/solarui.desktop
/usr/share/xdg-desktop-portal/portals/blazeos.portal
/usr/share/xdg-desktop-portal/solarui-portals.conf

%post
# On package upgrades of already-configured systems (after postinstall purged liveuser),
# prevent blazeos-postinstall from re-running (and re-running grub2-mkconfig/os-prober) on the next boot.
if [ "${1:-0}" -ge 2 ] && [ -f /etc/blazeos-setup-completed ] && ! id -u liveuser >/dev/null 2>&1; then
    touch /etc/blazeos-postinstall-done 2>/dev/null || :
    rm -f /etc/systemd/system/multi-user.target.wants/blazeos-postinstall.service 2>/dev/null || :
fi
# Remove legacy mismatched wants symlink created by older blazeos-postinstall versions.
if [ "$(readlink /etc/systemd/system/multi-user.target.wants/display-manager.service 2>/dev/null || true)" = "/usr/lib/systemd/system/sddm.service" ]; then
    rm -f /etc/systemd/system/multi-user.target.wants/display-manager.service 2>/dev/null || :
fi
# Preserve user opt-out of SolarUI desktop session across package upgrades.
if [ -f /etc/blazeos-solarui-removed ] && [ -f /usr/share/wayland-sessions/solarui.desktop ]; then
    if ! grep -qx 'Hidden=true' /usr/share/wayland-sessions/solarui.desktop 2>/dev/null; then
        sed -i '/^NoDisplay=/d;/^Hidden=/d;/^\[Desktop Entry\]$/a NoDisplay=true\nHidden=true' /usr/share/wayland-sessions/solarui.desktop 2>/dev/null || :
    fi
fi

%posttrans
# Refresh font cache and GSettings schemas for bundled OFL typography and Moga-Cursor defaults
if command -v fc-cache >/dev/null 2>&1; then
    fc-cache -f /usr/share/fonts/blazeos >/dev/null 2>&1 || :
fi
if [ -x /usr/libexec/blazeos-apply-logos ]; then
    /usr/libexec/blazeos-apply-logos >/dev/null 2>&1 || :
fi
if command -v glib-compile-schemas >/dev/null 2>&1; then
    glib-compile-schemas /usr/share/glib-2.0/schemas >/dev/null 2>&1 || :
fi
# Apply declarative tmpfiles rules for SDDM wallpaper state directory without manual chmod/restorecon
if command -v systemd-tmpfiles >/dev/null 2>&1; then
    systemd-tmpfiles --create /usr/lib/tmpfiles.d/blazeos-sddm.conf >/dev/null 2>&1 || :
fi
# On real installed systems (never inside containers, chroots, or live ISO media),
# run idempotent reversible system migrations before Plymouth KMS checks and dracut sync.
if [ -d /run/systemd/system ] && [ ! -f /.dockerenv ] && [ ! -f /run/.containerenv ] \
   && [ ! -d /run/initramfs/live ] && [ ! -e /dev/mapper/live-base ]; then
    if [ -x /usr/bin/blaze-config-migrate ]; then
        /usr/bin/blaze-config-migrate --scope system apply >/dev/null 2>&1 || :
    fi
    if command -v plymouth-set-default-theme >/dev/null 2>&1; then
        plymouth-set-default-theme blazeos >/dev/null 2>&1 || :
    fi
    if [ -x /usr/bin/blaze-kernel-pin ]; then
        /usr/bin/blaze-kernel-pin dracut-sync >/dev/null 2>&1 || :
    elif [ -x /usr/bin/dracut ] && [ -d /boot ]; then
        _state_dir="/var/lib/blaze/dracut-state"
        _input_hash=""
        if command -v sha256sum >/dev/null 2>&1; then
            _input_hash="$(
                LC_ALL=C
                for _p in \
                    /etc/dracut.conf \
                    /etc/dracut.conf.d \
                    /etc/kernel/cmdline \
                    /etc/modules-load.d/blazeos-uinput.conf \
                    /etc/plymouth/plymouthd.conf \
                    /etc/udev/rules.d/99-blaze-recovery-vault.rules \
                    /usr/bin/blaze-death-screen \
                    /usr/bin/blaze-recovery \
                    /usr/lib/dracut/modules.d/99blaze-bere \
                    /usr/lib/modprobe.d/blazeos-usb-quirks.conf \
                    /usr/share/plymouth/plymouthd.defaults \
                    /usr/share/plymouth/themes/blazeos; do
                    [ -e "$_p" ] || continue
                    find "$_p" -type f 2>/dev/null || :
                done | LC_ALL=C sort -u | while IFS= read -r _f; do
                    [ -n "$_f" ] || continue
                    sha256sum -- "$_f" 2>/dev/null || :
                done | sha256sum | awk '{print $1}'
            )"
        fi
        _found_kernel=0
        for _img in /boot/initramfs-*.img; do
            [ -f "$_img" ] || continue
            case "$_img" in
                *rescue*|*kdump*) continue ;;
            esac
            _kver="${_img#/boot/initramfs-}"
            _kver="${_kver%.img}"
            if [ -n "$_kver" ] && [ -d "/lib/modules/${_kver}" ]; then
                _found_kernel=1
                _stamp="${_state_dir}/${_kver}.stamp"
                _img_stat="$(stat -c '%d:%i:%s' "$_img" 2>/dev/null || true)"
                _cur_stamp="${_input_hash} ${_img_stat}"
                if [ -n "$_input_hash" ] && [ -f "$_stamp" ] && [ "$(cat "$_stamp" 2>/dev/null || true)" = "$_cur_stamp" ]; then
                    continue
                fi
                _tmp_img="/boot/.initramfs-${_kver}.img.dracut-tmp"
                rm -f "$_tmp_img" 2>/dev/null || :
                if dracut --force "$_tmp_img" "$_kver" >/dev/null 2>&1 && [ -s "$_tmp_img" ] && mv -f "$_tmp_img" "$_img" >/dev/null 2>&1; then
                    if [ -n "$_input_hash" ] && mkdir -p "$_state_dir" 2>/dev/null; then
                        _new_stat="$(stat -c '%d:%i:%s' "$_img" 2>/dev/null || true)"
                        printf '%s %s\n' "$_input_hash" "$_new_stat" > "${_stamp}.tmp" 2>/dev/null && mv -f "${_stamp}.tmp" "$_stamp" 2>/dev/null || rm -f "${_stamp}.tmp" 2>/dev/null || :
                    fi
                else
                    rm -f "$_tmp_img" 2>/dev/null || :
                fi
            fi
        done
        if [ "$_found_kernel" -eq 0 ] && command -v plymouth-set-default-theme >/dev/null 2>&1; then
            plymouth-set-default-theme -R blazeos >/dev/null 2>&1 || :
        fi
    fi
fi

if [ -d /run/systemd/system ] && [ ! -f /.dockerenv ] && [ ! -f /run/.containerenv ]; then
    modprobe uinput >/dev/null 2>&1 || :
    if command -v udevadm >/dev/null 2>&1; then
        udevadm control --reload-rules >/dev/null 2>&1 || :
        udevadm trigger --subsystem-match=misc --sysname-match=uinput >/dev/null 2>&1 || :
    fi
fi

%changelog
* Sat Jan 02 2027 Blaze Release <release@blazeos.com.tr> - 5.16.0-1
- Ship solar-crash-watch.service user guardian, enforce LLMNR=no & MulticastDNS=no in resolved config, harden 99-blaze-optimization.conf sysctls (kptr_restrict=2, bpf_jit_harden=2, ldisc_autoload=0, unprivileged_userfaultfd=0, sysrq=176), unblock display-manager in blaze-optimization.service, and disable unused gssproxy/nfs-client boot units by default
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.4-1
- Sync vendor defaults and SolarUI config lockstep to Blaze SolarEvolution 5.15.4
* Fri Jan 01 2027 Blaze Release <release@blazeos.com.tr> - 5.15.3-1
- Mark solarui.desktop %config(noreplace) and preserve user opt-out on upgrades (B-08); align lockstep release with Blaze SolarEvolution 5.15.3
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-5
- Align lockstep release with solarui 5.15.2.1-5
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-4
- Ship Caelestia LockSurface.qml SuperWallpaper Frame 0 backdrop hook and align lockstep release with solarui 5.15.2.1-4
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-3
- Align lockstep release with solarui 5.15.2.1-3
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-2
- Rename profile.d hook to zz-blaze-new-year.sh so it loads after PackageKit.sh in tr_TR.UTF-8 locale
* Thu Dec 31 2026 Blaze Release <release@blazeos.com.tr> - 5.15.2.1-1
- Align lockstep SolarUI configuration and profile scripts with 5.15.2.1
* Wed Dec 30 2026 Blaze Release <release@blazeos.com.tr> - 5.15.0-1
- Harden post-update boot reconciliation and postinstall upgrade guard (%post) to prevent re-running postinstall/grub2-mkconfig on upgraded systems
- Align lockstep configuration and release metadata with Blaze SolarEvolution 5.15.0
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.4-1
- Align lockstep configuration and release metadata with Blaze SolarEvolution 5.14.4
* Tue Dec 29 2026 Blaze Release <release@blazeos.com.tr> - 5.14.3-1
- Ship /etc/profile.d/blaze-noctalia.sh (NOCTALIA_ASSETS_DIR), consolidated CIS/Lynis sysctl hardening, and 5.14.3 alignment
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-3
- Apply CIS/Lynis sysctl hardenings, fix emergency/rescue tty1 output, and add unconditional BLAZE_REC fallback to grub-efi-stub.cfg
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-2
- Fix Caelestia v2.6.0 Niri startup (ShellState.forActive, Shortcuts/OsIcon null guards, GameMode PersistentState.doNotDisturb, Colours Hypr guard)
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.2-1
- Bundle upgraded Caelestia Shell v2.6.0 Niri/SolarUI QML tree in /etc/skel/.config/quickshell/caelestia and require solarui-caelestia 5.14.2
* Mon Dec 28 2026 Blaze Release <release@blazeos.com.tr> - 5.14.1-1
- Align with Blaze SolarEvolution 5.14.1 Unified SuperWallpaper patch release
* Sun Dec 27 2026 Blaze Release <release@blazeos.com.tr> - 5.14.0-1
- Transfer /usr/share/backgrounds/blazeos/solarwallpapers ownership to lockstep-required solarui package to keep all signed RPMs well below GitHub Pages 100 MiB payload budget
- Align with Blaze SolarEvolution 5.14.0 Hybrid SolarWallpaper release
* Sun Dec 27 2026 Blaze Release <release@blazeos.com.tr> - 5.13.0-1
- Ship hardened Polkit power helper (/usr/libexec/blazeos-power-ctl), tr.com.blazeos.PowerControl.policy, 50-blazeos-power-control.rules, and blaze-power-manager.desktop
- Enable on-demand game VRR window-rules across stock SolarUI niri.kdl templates
* Thu Dec 24 2026 Blaze Release <release@blazeos.com.tr> - 5.12.10-1
- Require xdg-desktop-portal, xdg-desktop-portal-gtk, and xdg-desktop-portal-gnome so Wayland ScreenCast (Discord, OBS, Blaze Motion) works out of the box on all Fedora bases
- Remove disallowed [Added Associations] block from /usr/share/applications/solarui-mimeapps.list per Freedesktop MIME Apps spec
* Wed Dec 23 2026 Blaze Release <release@blazeos.com.tr> - 5.12.9-1
- Optimize /etc/anaconda/conf.d/99-blazeos.conf (forbid unused Subscription & Addons.* D-Bus modules, disable geolocation stalls) and set server-titlebar false on liveinst Niri window rules
* Tue Dec 22 2026 Blaze Release <release@blazeos.com.tr> - 5.12.8-1
- Rewrite BlazeClockFace.qml with analytical GPU Text.CurveRendering across all 8 styles and 4 precompiled Qt6 RHI .frag.qsb shaders (optical live-wallpaper refraction liquid_glass, Sonoma vibrancy frosted_glass, balloon_outline, diecut_mask), and wire live backdropSourceItem in Pixie SDDM and Caelestia lock screen
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.7-1
- Align with Blaze SolarEvolution 5.12.7
* Mon Dec 21 2026 Blaze Release <release@blazeos.com.tr> - 5.12.6-1
- Align with Blaze SolarEvolution 5.12.6
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.5-1
- Align with Blaze SolarEvolution 5.12.5 (BSM TR/EN WebUI + transparent logo, Blaze Motion F8 hotkey live Niri sync)
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.2-1
- Align solarui-config with Blaze SolarEvolution 5.12.2
* Sun Dec 20 2026 Blaze Release <release@blazeos.com.tr> - 5.12.1-1
- Add optional blaze-bsm.kdl Niri floating window rule includes across SolarUI profiles for 5.12.1
* Fri Dec 18 2026 Blaze Release <release@blazeos.com.tr> - 5.11.0-1
- Add optional Blaze Motion Niri hotkey includes across all SolarUI niri.kdl profiles for 5.11.0
* Wed Dec 16 2026 Blaze Release <release@blazeos.com.tr> - 5.10.4-1
- Align solarui-config defaults and sysctl metadata with Blaze SolarEvolution 5.10.4

* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 5.10.3-1
- Enable blazeos-identity-guard, blazeos-bere-vault-refresh, blaze-recovery-gui, and blaze-recovery in 00-blazeos.preset so first-boot preset-all preserves all recovery and identity symlinks

* Tue Dec 15 2026 Blaze Release <release@blazeos.com.tr> - 5.10.2-1
- Align solarui-config with Blaze SolarEvolution 5.10.2 release series

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.10.1-1
- Align solarui-config with Blaze SolarEvolution 5.10.1 release series
- Ship shared pure-Qt6 Pixel clock style engine (/usr/share/blazeos/clock-styles/BlazeClockFace.qml), SIL OFL 1.1 CherryBombOne and DynaPuff fonts, hardened single-pkexec blazeos-sddm-customize options/font support, and Pixie SDDM clock integration
- Ship blaze-freeze-guard.service user watchdog unit enabled under graphical-session.target.wants

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.09.4-1
- Align solarui-config with Blaze SolarEvolution 5.09.4 release series and update Caelestia skeleton QMLs (Tr.trMarked toast/launcher localization, Niri activeWindow, workspace focus, keyboard layout switcher, real Niri GameMode, opaque lockscreen, and hasThemeIcon guards)

* Mon Dec 14 2026 Blaze Release <release@blazeos.com.tr> - 5.09.3-1
- Align solarui-config with Blaze SolarEvolution 5.09.3 hotfix release series (locks matching solarui and solarui-shells 5.09.3)

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 5.09.2-1
- Require solarui-shells = %%{version}-%%{release} so upgrades always install ii-p3drovfx, updated end4-pC, and ii-icon-pack cleanly alongside solarui

* Sun Dec 13 2026 Blaze Release <release@blazeos.com.tr> - 5.09.1-1
- Bump solarui-config to 5.09.1-1 (+0.01 feature release)

* Sat Dec 12 2026 Blaze Release <release@blazeos.com.tr> - 5.07.1-1
- Bump solarui-config to 5.07.1-1 (+0.01 feature release)

* Fri Dec 11 2026 Blaze Release <release@blazeos.com.tr> - 5.06.2-1
- Bump solarui-config to 5.06.2-1 (+0.00.1 fix release)

* Thu Dec 10 2026 Blaze Release <release@blazeos.com.tr> - 5.06.1-1
- Bump solarui-config to 5.06.1-1 and bind Mod+Shift+T to toggle the real-time Game Subtitle Auto-Translator across default niri.kdl configs

* Thu Dec 10 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-31
- Add centered floating SSD window-rule for VirtualBox (preventing off-screen clipping) and bind Mod+Shift+Z to Blaze Time-Scrubber across default niri.kdl configs in /etc/solarui and /etc/skel/.config/solarui
* Wed Dec 09 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-30
- Ship /etc/systemd/zram-generator.conf.d/10-blazeos.conf with zstd ZRAM compression and tune Anaconda WebUI Live Firefox memory/process budget in firefox-theme/live/user.js
* Wed Dec 09 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-29
- Ship interactive desktop/audio QoS drop-ins (niri, pipewire, wireplumber, akmods), background unit QoS weighting, wallpaper-portal idle-exit + child reaping, and Layer 1 qos-mglru.conf defaults
* Tue Dec 08 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-28
- Replace non-reversible %%posttrans sed mutations (mimeapps, sddm.conf, plymouthd.conf) and manual /var/lib/blaze/sddm chmod/restorecon with declarative vendor defaults, /usr/lib/tmpfiles.d/blazeos-sddm.conf, and blaze-config-migrate.service
* Tue Dec 08 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-27
- Gate blaze-boot-success.service behind Tier 1 System Health (/usr/libexec/blazeos-system-health) so TRIAL->GOOD sealing requires required.d verification instead of passive graphical.target
- Ship blaze-boot-reconcile.service early-boot reconciliation unit (plus preset enablement) and delegate %%posttrans initramfs rebuilds to hash-gated blaze-kernel-pin dracut-sync when available

* Mon Dec 07 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-26
- Keep Plymouth splash visible during post-kernel-update akmods NVIDIA builds via plymouth-quit/plymouth-quit-wait After=akmods.service, akmods status display-message drop-in, and akmods-aware /usr/libexec/blazeos-plymouth-failsafe (900s bounded wait)

* Sun Dec 06 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-25
- Ship seat-scoped /etc/udev/rules.d/71-blazeos-live-uinput.rules (TAG+="uaccess") and /etc/modules-load.d/blazeos-uinput.conf so Phase 2 Blaze AI Motion Live Companion virtual Xbox 360 controller works out of the box on allowlisted single-player sandbox games (BeamNG.drive) and activates immediately on dnf5 upgrade

* Sun Dec 06 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-24
- Configure native Niri Mod+Space tap (solar-shell omnibar) vs hold (350ms -> solar-shell live --toggle) and Mod+Alt+Space (allow-inhibiting=false -> solar-shell live --stop) across default niri.kdl templates in /etc/solarui and /etc/skel/.config/solarui

* Sat Dec 05 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-23
- Disable automatic plaintext http://ip-api.com/json geolocation fallback in Caelestia services/Weather.qml so weather lookups run only when weatherLocation is explicitly configured
- Ship PRIVACY.md, TRADEMARK.md, SECURITY.md, NOTICE, and GNU GPL-3.0 LICENSE in /usr/share/doc/blazeos and /usr/share/licenses/blazeos-control with explicit RPM %%doc and %%license directives, plus GPL-3.0 Section 5(a) BLAZEOS-CHANGES.md in Caelestia

* Thu Dec 03 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-22
- Replace Nyan Cat offline-update audio (/usr/share/sounds/blazeos/nyan-cat.ogg) with the exact 64-step 105ms B-major/F#-major square-wave melody from the approved HTML preview, accompanied by harmonized triangle bass and crisp chiptune percussion

* Wed Dec 02 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-21
- Add lazy-loaded Nyan Cat offline-update Plymouth theme renderer and sprites (/usr/share/plymouth/themes/blazeos/nyan/*.png, blazeos.script) with F2 themes, F3 audio hint, and deterministic GPL-3.0-or-later 8-bit chiptune (/usr/share/sounds/blazeos/nyan-cat.ogg)

* Wed Dec 02 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-20
- Replace animated plain-terminal fastfetch output with static Kitty-proportioned truecolor ASCII art (48x17 wide and 40x14 compact using real 2.12 monospace cell aspect correction so non-animation terminals such as Ptyxis, GNOME Console, Alacritty, and Tilix render the exact crisp static silhouette of Kitty's animated emblem)

* Tue Dec 01 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-19
- Upgrade fastfetch branding to slow 4.60s foreground-wave animated 52x23 monospace ASCII art APNG for Kitty/Ghostty/WezTerm/Konsole plus high-density 52x23 truecolor ASCII art and interruptible in-place sweep player (play-ascii-anim.sh) for plain terminals; replace Memory Nerd Font icon with universal U+F035B glyph and set update_check_interval 0 in default kitty.conf; upgrade SolarWallpaper clips (solar_eclipse.webm and alpine_aurora.webm) to serene 14-second 1080p 24fps VP9 seamless loops; unify Niri backdrop layer-rules across Noctalia, Caelestia, end4-pC, and SolarWallpaper and make Caelestia Background.qml transparent while SolarWallpaper Loop runs

* Tue Dec 01 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-18
- Unify main Blaze SolarEvolution 4-petal Gold+Red emblem across pixmaps, hicolor SVG, GDM, and BlazeOS icon directories (leaving Plymouth boot animation untouched); fix invisible fastfetch logo in Kitty by switching kitty-config.jsonc from kitty-direct to kitty-icat with a 36-frame RGBA APNG animated with the signature SolarEvolution 3D halftone wave shimmer; redesign fastfetch output into colorful EndeavourOS-style Hardware, Software (OS and DE trees), and Uptime/Age framed sections; add /etc/profile.d/blaze-fastfetch.sh for automatic animated fastfetch in Kitty, Ghostty, WezTerm, and Konsole with crisp truecolor ANSI fallback; configure Nerd Font symbol_map in default kitty.conf

* Tue Dec 01 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-17
- Fix SDDM background permission error by ensuring /var/lib/blaze and /var/lib/blaze/sddm are mode 0755 with SELinux restorecon in blazeos-sddm-customize and %%posttrans, add single-purpose passwordless Polkit helper blazeos-sddm-sync-wallpaper for local wheel/liveuser sessions, add Niri place-within-backdrop rule for solar-wallpaper-bg, and upgrade built-in SolarWallpapers (solar_eclipse.webm and alpine_aurora.webm) to crisp volumetric 1920x1080 30fps VP9 clips

* Tue Dec 01 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-16
- Disable Plymouth UseSimpledrm and UseSimpledrmNoLuks (DeviceTimeout=4) in plymouthd.conf and %%posttrans before dracut initramfs rebuild so simpledrm-to-KMS modeset handoff never freezes or skips the animated boot splash; restore razor-sharp 1:1 native bootlogo scale (620x260 frames, 1.7 MiB total) centered mathematically on the 4 red/yellow petals with 25 Hz frame-transition-only DRM flushes

* Tue Dec 01 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-15
- Optimize Plymouth boot animation to 50 pre-cached 680x320 frames locked at exact 25 FPS (1:2 on Plymouth 50 Hz timer) with zero mid-playback PNG decode stutter and 0%-CPU hold on the final official bootlogo until boot completes; refresh default skel GTK4 CSS with circular windowcontrols > button > image styling

* Tue Dec 01 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-14
- Adapt 84-frame luminous 3D halftone Plymouth boot animation to the official BlazeOS 4-petal and Secured by Blaze SELinux bootlogo, refresh default skel GTK4 Libadwaita 1.10 CSS, and regenerate installed kernel initramfs in %%posttrans on real installed systems so RPM upgrades immediately activate the new boot animation

* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-13
- Lazy-load Plymouth 84-frame boot animation frames on demand in blazeos.script for instant <20ms Frame 0 presentation and 4 MB startup memory footprint on Legacy BIOS and UEFI

* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-12
- Bundle flagship built-in SolarWallpaper VP8 videos (solar_eclipse.webm, alpine_aurora.webm + thumbnails), add SolarWallpaperTransition fullscreen Niri window-rule and Mod+Shift+L rewind-to-SDDM shortcut, smooth Pixie SDDM login unblur/zoom handoff, and trigger solar-wallpaper session-start on login

* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-11
- Add Blaze Magic Pointer fullscreen Niri window-rule and Mod+Shift+M keybind across niri.kdl configs, seat-scoped non-keyboard pointer udev rule (70-blazeos-magic-pointer.rules), and auto-start solar-shell magic-pointer-daemon in blazeos-wayland-session-ready

* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-10
- Replace static Plymouth boot splash with 84-frame luminous 3D halftone wave BlazeOS animation and tagline, bundle soft PipeWire startup chime at /usr/share/sounds/blazeos/startup-chime.ogg, and trigger once-per-session playback from blazeos-wayland-session-ready

* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-9
- Ship default BlazeOS GTK4/Libadwaita and GTK3 managed CSS, Flatpak read-only config bridge in /etc/skel, 99_blazeos-appearance.gschema.override (Colloid-Grey-Dark, adw-gtk3-dark, DM Sans 10), remove unconditional global Niri blur rule in favor of SolarUI managed 4-rule blur/exclusion sync, and depend on standalone blaze-icon-theme
* Mon Nov 30 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-8
- Upgrade default Niri window-rule backdrop blur in /etc/solarui/niri.kdl and /etc/skel/.config/solarui/niri.kdl from xray false to animation-safe xray true for smooth Frosted Glass transitions
* Sun Nov 29 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-7
- Add automatic Turkish and English (TR/EN) locale support across Pixie SDDM login greeter (Main.qml prompts/errors/tooltips, Clock.qml locale-aware date formatting, and PowerBar.qml tooltips)
* Sun Nov 29 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-6
- Fix invisible mouse cursor in SDDM Wayland greeter by switching CompositorCommand to locked-down zero-keybinding Niri (/etc/sddm/niri.kdl via /usr/libexec/blazeos-sddm-compositor with Weston fallback), add Polkit-authorized /usr/libexec/blazeos-sddm-customize helper and tr.com.blazeos.SddmCustomize.policy for custom SDDM wallpaper/avatar/theme customization, fix Pixie SDDM .face.icon avatar loading and aspect-preserving crop, and ship /etc/skel/.icons/default/index.theme inheriting Moga-Cursor
* Sun Nov 29 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-5
- Port Pixie SDDM theme (upstream https://github.com/xCaptaiN09/pixie-sddm by xCaptaiN09, MIT License) with BlazeOS Turkish defaults and explicit Qt6 Wayland cursor handlers, fix invisible SDDM Wayland mouse cursor via /etc/sddm/weston.ini and /etc/sddm.conf.d/10-blaze-theme.conf, integrate deduplicated Moga-Cursor system-wide (Niri, SDDM, GTK3/4, GSettings, environment.d), and bundle SIL OFL 1.1 Plus Jakarta Sans, DM Sans, and JetBrains Mono variable fonts
* Sat Nov 28 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-4
- Bind Super+R (Mod+R) in Niri defaults to active shell stock launcher (end4-pC/Noctalia/Caelestia/We10X) while keeping Super+Space for Solar Omnibar across all shells
* Fri Nov 27 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-3
- Add native blazeos-wallpaper-portal backend for org.freedesktop.impl.portal.Wallpaper, fix solarui-portals.conf FileChooser/GTK routing, and set Nautilus as default inode/directory handler
* Thu Nov 26 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-2
- Enable dynamic Omnibar sizing in Niri config and ship unprivileged BlazeHouse update notifier user timer
* Tue Nov 24 2026 Blaze Release <release@blazeos.com.tr> - 5.05.1-1
- Split SolarUI and BlazeOS configuration defaults into solarui-config RPM
