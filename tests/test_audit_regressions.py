"""Isolated regressions; never execute privileged operations on the host."""
import ast
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
OVERLAY = ROOT / 'blazeos_custom_apps'


def _load_script_module(mod_name: str, path: Path):
    import importlib.util
    from importlib.machinery import SourceFileLoader
    loader = SourceFileLoader(mod_name, str(path))
    spec = importlib.util.spec_from_loader(mod_name, loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


class AuditRegressions(unittest.TestCase):
    def test_installer_starts_with_locale_and_persists_usage_profile(self):
        configs = [
            OVERLAY / 'etc/anaconda/conf.d/99-blazeos.conf',
            OVERLAY / 'etc/anaconda/anaconda.conf',
            OVERLAY / 'etc/anaconda/profile.d/fedora-kde.conf',
            OVERLAY / 'etc/anaconda/profile.d/fedora-workstation.conf',
        ]
        for config in configs:
            self.assertNotIn('    anaconda-screen-language', config.read_text())
        webui = (OVERLAY / 'usr/share/cockpit/anaconda-webui/index.js').read_text()
        self.assertIn('var BZReview=', webui)
        self.assertIn('BZI18N=', webui)
        for language in ('tr', 'en', 'de', 'es', 'ru'):
            self.assertIn(f'{language}:{{title:', webui)
        finalizer = (OVERLAY / 'usr/lib64/python3.15/site-packages/pyanaconda/modules/boss/installation.py').read_text()
        self.assertIn('etc/blazeos-usage-profile', finalizer)

    def test_end4_has_brand_assets_and_runtime_payloads(self):
        vendor = ROOT / 'solarui/vendor/end4-pC'
        self.assertTrue((vendor / 'assets/icons/blazeos-symbolic.svg').is_file())
        self.assertIn('case "blazeos":', (vendor / 'services/SystemInfo.qml').read_text())
        self.assertIn('/usr/share/blazeos/wallpapers/galaxy.png', (vendor / 'services/FirstRunExperience.qml').read_text())
        thumbnail = (vendor / 'modules/common/widgets/ThumbnailImage.qml').read_text()
        self.assertIn('source = sourcePath', thumbnail)
        build = (ROOT / 'build_f45_final.sh').read_text()
        for package in ('matugen', 'grim', 'slurp', 'swappy', 'cava', 'brightnessctl', 'playerctl'):
            self.assertIn(package, build)

    def test_niri_publishes_wayland_environment_for_portals(self):
        config = (OVERLAY / 'etc/solarui/niri.kdl').read_text()
        skel_config = (OVERLAY / 'etc/skel/.config/solarui/niri.kdl').read_text()
        helper = (OVERLAY / 'usr/libexec/blazeos-wayland-session-ready').read_text()
        self.assertIn('spawn-at-startup "/usr/libexec/blazeos-wayland-session-ready"', config)
        self.assertIn('spawn-at-startup "/usr/libexec/blazeos-wayland-session-ready"', skel_config)
        self.assertIn('import-environment WAYLAND_DISPLAY NIRI_SOCKET', helper)
        self.assertIn('dbus-update-activation-environment --systemd WAYLAND_DISPLAY NIRI_SOCKET', helper)
        self.assertIn('stop xdg-desktop-portal.service xdg-desktop-portal-gnome.service xdg-desktop-portal-gtk.service', helper)
        self.assertNotIn('restart xdg-desktop-portal.service', helper)

    def test_installer_choices_run_before_oobe_and_display_manager(self):
        service = (OVERLAY / 'etc/systemd/system/blazeos-apply-install-choices.service').read_text()
        helper = (OVERLAY / 'usr/bin/blazeos-apply-install-choices').read_text()
        provision_service = (OVERLAY / 'etc/systemd/system/blazeos-desktop-provision.service').read_text()
        provision = (OVERLAY / 'usr/bin/blazeos-desktop-provision').read_text()
        self.assertIn('Before=display-manager.service sddm.service blazeos-postinstall.service', service)
        self.assertNotIn('environment install', helper)
        self.assertIn('desktop-provision-pending', helper)
        self.assertIn('blazeos-apply-install-choices.service', provision_service)
        self.assertIn('After=network-online.target local-fs.target display-manager.service', provision_service)
        self.assertNotIn('Before=display-manager.service', provision_service)
        self.assertIn('kde:minimal)', provision)
        self.assertIn('plasma-systemsettings', provision)
        self.assertNotIn('plasma-workspace-wayland', provision)
        self.assertNotIn('kwin-wayland', provision)
        self.assertIn('kde:full)', provision)
        self.assertIn('@kde-desktop-environment', provision)
        self.assertIn('gnome:full)', provision)
        self.assertIn('@workstation-product-environment', provision)
        self.assertIn('gnome-session-wayland-session', provision)
        self.assertIn('upgrade_required gsettings-desktop-schemas gnome-desktop3 gnome-desktop4', provision)
        self.assertIn('XSession=', provision)
        self.assertIn('/var/lib/sddm/state.conf', provision)
        self.assertIn('@sway-desktop-environment', provision)
        self.assertIn('/etc/blazeos-selected-session', helper)
        self.assertIn('DONE="$STATE_DIR/install-choices-applied"', helper)

    def test_installer_exposes_profile_and_safe_solarui_removal(self):
        webui = (OVERLAY / 'usr/share/cockpit/anaconda-webui/index.js').read_text()
        provision = (OVERLAY / 'usr/bin/blazeos-desktop-provision').read_text()
        remover = (OVERLAY / 'usr/bin/blazeos-remove-solarui').read_text()
        self.assertIn('Yalnızca masaüstü ortamı', webui)
        self.assertIn('Tüm masaüstü uygulamaları', webui)
        self.assertIn('SolarUI kaldırılsın mı?', webui)
        self.assertIn('/run/anaconda/choices/desktop_profile', webui)
        self.assertIn('/run/anaconda/choices/remove_solarui', webui)
        self.assertIn('/run/anaconda/choices/usage_profile', webui)
        self.assertNotIn('/tmp/anaconda_', webui)
        for profile in ('light', 'daily', 'office', 'gaming', 'standard', 'developer'):
            self.assertIn(f'"{profile}"', webui)
        self.assertNotIn('{id:"hyprland",name:"Hyprland"', webui)
        self.assertIn('/usr/bin/blazeos-remove-solarui', provision)
        self.assertIn('Refusing to remove SolarUI without a validated replacement session.', remover)
        self.assertNotIn('/usr/bin/blaze-recovery', remover)

    def test_oobe_uses_anaconda_selected_session(self):
        source = (OVERLAY / 'usr/bin/blaze-setup').read_text()
        self.assertIn('/etc/blazeos-selected-session', source)
        self.assertIn('Session={selected_desktop}', source)
        self.assertIn('Session={selected_session}', source)

    def test_live_boot_exits_before_account_or_gdm_mutations(self):
        source = (OVERLAY / 'usr/bin/blazeos-postinstall').read_text()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / 'cmdline').write_text('quiet root=live:CDLABEL=Blaze-SE-5 rd.live.image\n')
            # Only the read-only live-boot input is replaced. A successful early
            # exit must happen before the first log redirect or system mutation.
            source = source.split('LOG="/var/log/blazeos-postinstall.log"', 1)[0]
            source += '\necho "UNSAFE_SETUP_REACHED"; exit 99\n'
            source = source.replace('/proc/cmdline', str(root / 'cmdline'))
            result = subprocess.run(['bash', '-c', source], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn('installed-system setup skipped', result.stdout)

    def test_missing_nvidia_module_does_not_retire_nouveau(self):
        source = (OVERLAY / 'usr/bin/blazeos-nvidia-setup').read_text()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bindir = root / 'bin'
            bindir.mkdir()
            stubs = {
                'lspci': 'echo "VGA NVIDIA"', 'rpm': 'echo 45',
                'dnf': 'exit 0', 'seq': 'echo 1', 'sleep': 'exit 0',
                'modinfo': 'exit 1',
                'grubby': f'echo touched >> "{root}/mutations"',
                'dracut': f'echo touched >> "{root}/mutations"',
            }
            for name, body in stubs.items():
                p = bindir / name
                p.write_text('#!/bin/sh\n' + body + '\n')
                p.chmod(0o755)
            for old, new in [('/var/lib/blazeos', str(root / 'state')),
                             ('/var/log/blazeos-nvidia-setup.log', str(root / 'log')),
                             ('/etc/modprobe.d', str(root / 'modprobe'))]:
                source = source.replace(old, new)
            result = subprocess.run(['bash', '-c', source], env={**os.environ, 'PATH': f'{bindir}:/usr/bin:/bin'}, capture_output=True, text=True)
            self.assertEqual(result.returncode, 1, result.stderr)
            self.assertFalse((root / 'state/nvidia-setup-done').exists())
            self.assertFalse((root / 'mutations').exists())
            self.assertFalse((root / 'modprobe/blazeos-nouveau-blacklist.conf').exists())

    def test_control_log_is_bounded(self):
        tree = ast.parse((OVERLAY / 'usr/bin/blazeos-control').read_text())
        cls = next(n for n in tree.body if isinstance(n, ast.ClassDef) and n.name == 'BlazeControlWindow')
        method = next(n for n in cls.body if isinstance(n, ast.FunctionDef) and n.name == 'append_log')
        ns = {}
        exec(compile(ast.Module(body=[method], type_ignores=[]), '<append_log>', 'exec'), ns)

        class Buffer:
            text = ''
            def insert(self, _, text): self.text += text
            def get_end_iter(self): return len(self.text)
            def get_start_iter(self): return 0
            def get_char_count(self): return len(self.text)
            def get_iter_at_offset(self, offset): return offset
            def delete(self, start, end): self.text = self.text[:start] + self.text[end:]

        obj = type('Window', (), {'log_buffer': Buffer()})()
        for i in range(100):
            ns['append_log'](obj, 'x' * 4096)
        ns['append_log'](obj, 'sonuç')
        self.assertEqual(len(obj.log_buffer.text), 200_000)
        self.assertTrue(obj.log_buffer.text.endswith('sonuç'))

    def test_session_sync_replaces_all_session_keys(self):
        source = (OVERLAY / 'usr/bin/blazeos-postinstall').read_text()
        block = source.split('# 4. Synchronize', 1)[1].split('# 5.', 1)[0]
        self.assertIn('/etc/blazeos-selected-session', block)
        self.assertIn('s/^Session=.*/Session=${SESSION_NAME}/', block)
        self.assertIn('s/^XSession=.*/XSession=${SESSION_NAME}/', block)
        self.assertIn('s/^SessionType=.*/SessionType=${SESSION_TYPE}/', block)

    def test_blazehouse_update_uses_fixed_offline_transaction(self):
        helper = (OVERLAY / 'usr/libexec/blazeos-update').read_text()
        wrapper = (OVERLAY / 'usr/libexec/blazeos-offline-update').read_text()
        dropin = (OVERLAY / 'etc/systemd/system/dnf5-offline-transaction.service.d/10-blazeos-ui.conf').read_text()
        theme = (OVERLAY / 'usr/share/plymouth/themes/blazeos/blazeos.script').read_text()
        self.assertIn('upgrade --offline -y', helper)
        self.assertIn('dnf5 -y offline reboot', helper)
        self.assertIn('dnf5 -y offline clean', helper)
        self.assertNotIn('eval ', helper)
        self.assertNotIn('sh -c', helper)
        self.assertIn('/usr/bin/dnf5 offline _execute', wrapper)
        self.assertIn('dnf_status=${PIPESTATUS[0]}', wrapper)
        self.assertIn('ExecStart=/usr/libexec/blazeos-offline-update', dropin)
        self.assertIn('Plymouth.SetSystemUpdateFunction', theme)
        self.assertIn('Evren güncelleniyor, daha da genişliyor…', theme)
        self.assertIn('Lütfen bilgisayarınızı kapatmayın', theme)
        self.assertIn('update_progress + "%"', theme)

    def test_graphical_polkit_agent_is_pinned_and_started_after_wayland(self):
        helper = (OVERLAY / 'usr/libexec/blazeos-wayland-session-ready').read_text()
        self.assertIn('/usr/libexec/polkit-mate-authentication-agent-1', helper)
        expected = {
            'mate-polkit-1.28.1-9.fc45.x86_64.rpm': '6e16a21f6c0c755a106a009fd84e5388709a9f02f8ea5fb7d424f6a558ddde28',
            'libappindicator-gtk3-12.10.1-11.fc45.x86_64.rpm': '7527f45d311ddadfe23c70567716104d517d55fc61a1240fada633a43564a8a7',
            'libdbusmenu-16.04.0-32.fc45.x86_64.rpm': '53a5856835e3da24812420b2849632a291a6b102362e5aa91f750af75d96a382',
            'libdbusmenu-gtk3-16.04.0-32.fc45.x86_64.rpm': 'fcaf227fbc3c212f1c1b203d504a6fe585eb65740d16f25a0c4087f67b0d0eba',
        }
        for name, digest in expected.items():
            payload = (ROOT / 'packages' / name).read_bytes()
            self.assertEqual(hashlib.sha256(payload).hexdigest(), digest)

    def test_style_center_is_only_offered_after_gnome_or_kde_selection(self):
        provision = (OVERLAY / 'usr/bin/blazeos-desktop-provision').read_text()
        launcher = (OVERLAY / 'usr/libexec/blaze-style-center-first-run').read_text()
        autostart = (OVERLAY / 'etc/xdg/autostart/blaze-style-center-first-run.desktop').read_text()
        source = (OVERLAY / 'usr/bin/blaze-style-center').read_text()
        compile(source, 'blaze-style-center', 'exec')
        self.assertIn('kde|gnome) touch "$STATE_DIR/style-center-pending"', provision)
        self.assertNotIn('solarui) touch "$STATE_DIR/style-center-pending"', provision)
        self.assertIn('[ -f /etc/blazeos-setup-completed ]', launcher)
        self.assertIn('X-KDE-autostart-after=panel', autostart)
        self.assertIn('/etc/blazeos-selected-session', launcher)
        self.assertIn('flock -n', launcher)
        self.assertIn('backup_once', source)
        self.assertIn('def restore(', source)
        self.assertIn('plasma-apply-lookandfeel', source)
        self.assertIn('dash-to-dock@micxgx.gmail.com', source)

    def test_appearance_is_integrated_and_dock_uses_session_helper(self):
        control = (OVERLAY / 'usr/bin/blazeos-control').read_text()
        style = (OVERLAY / 'usr/bin/blaze-style-center').read_text()
        desktop = (OVERLAY / 'usr/share/applications/blaze-style-center.desktop').read_text()
        license_notice = OVERLAY / 'usr/share/licenses/blazeos-control/PARDUS-GNOME-GREETER-LICENSE'
        compile(control, 'blazeos-control', 'exec')
        compile(style, 'blaze-style-center', 'exec')
        self.assertIn('self.build_appearance_page()', control)
        self.assertIn('BLAZEOS_CONTROL_PAGE', control)
        self.assertIn('def apply_appearance(', control)
        self.assertIn('"set-dock", action', control)
        self.assertNotIn('dash-to-dock@vswitch.com', control)
        self.assertIn('def command_line(', style)
        self.assertIn('NoDisplay=true', desktop)
        launcher = (OVERLAY / 'usr/libexec/blaze-style-center-first-run').read_text()
        self.assertIn('exec /usr/bin/blazeos-control', launcher)
        self.assertIn('pardus/pardus-gnome-greeter', license_notice.read_text())

    def test_core_image_trim_keeps_profiles_explicit(self):
        build = (ROOT / 'build_f45_final.sh').read_text()
        provision = (OVERLAY / 'usr/bin/blazeos-desktop-provision').read_text()
        self.assertIn('Trimming Workstation host payload', build)
        self.assertIn('libreoffice($|-)', build)
        self.assertIn('qemu-guest-agent', build)  # retained by the documented exclusion
        standard = provision.split('    standard)', 1)[1].split('    developer)', 1)[0]
        office = provision.split('    office)', 1)[1].split('    gaming)', 1)[0]
        self.assertNotIn('libreoffice', standard)
        self.assertIn('libreoffice-writer', office)
        preset = (OVERLAY / 'etc/systemd/system-preset/00-blazeos.preset').read_text()
        self.assertIn('disable NetworkManager-wait-online.service', preset)
        self.assertIn('disable avahi-daemon.service', preset)

    def test_desktop_provision_and_end4_use_fedora45_abi(self):
        provision = (OVERLAY / 'usr/bin/blazeos-desktop-provision').read_text()
        provider = (ROOT / 'solarui/crates/solar-shell/src/providers/end4_pc.rs').read_text()
        final_build = (ROOT / 'build_f45_final.sh').read_text()
        offline_build = (ROOT / 'build_f45_offline.sh').read_text()
        self.assertNotIn('--setopt=updates-testing-modular', provision)
        self.assertIn('DNF_STABLE=(--setopt=updates-testing.enabled=0)', provision)
        self.assertIn('solar_common::resolve_quickshell_binary', provider)
        for build in (final_build, offline_build):
            self.assertNotIn('cp -a --no-preserve=ownership /usr/lib64/qt6/qml/Qt5Compat', build)
            self.assertNotIn('mv -f "$ROOTFS/usr/bin/quickshell" "$ROOTFS/usr/bin/quickshell-fedora"', build)
            self.assertIn('readelf -V "$ROOTFS/usr/bin/quickshell"', build)
        self.assertIn('EXPECTED_QT_ABI="Qt_${ROOTFS_QT_MINOR}_PRIVATE_API"', final_build)
        self.assertIn('ROOTFS_QT_MINOR="6.11"', final_build)
        self.assertIn('Qt_6.11_PRIVATE_API', offline_build)
        expected = {
            'qt6-qt5compat-6.11.2-1.fc45.x86_64.rpm': '36677b8a807c93e12b0fb1ee9036f925bede904938ad7d7e8d9bb241b945e068',
            'quickshell-0.2.1_git20260209.dacfa9d-5.fc45.x86_64.rpm': '3f926860e9495029953a47b193428b98ccb2b339428ee18c37a4450edb0e3536',
            'jemalloc-5.3.0-14.fc44.x86_64.rpm': '3159390bdbcf46c3269fd499855e95421f92b3b6a155b68d5b641fb6cc7f7a88',
        }
        for name, digest in expected.items():
            payload = (ROOT / 'packages' / name).read_bytes()
            self.assertEqual(hashlib.sha256(payload).hexdigest(), digest)


class BerpBereSolarUISecurityAuditTests(unittest.TestCase):
    def test_berp_and_sentinel_cli_and_no_eager_canary(self):
        import json
        recovery_bin = OVERLAY / 'usr/bin/blaze-recovery'
        sentinel_bin = OVERLAY / 'usr/bin/blaze-sentinel'
        self.assertTrue(recovery_bin.is_file())
        self.assertTrue(sentinel_bin.is_file())

        for flag in ('--help', '--version', '--status', '--list-snapshots', '--verify'):
            res = subprocess.run([str(recovery_bin), flag], capture_output=True, text=True, timeout=10)
            self.assertEqual(res.returncode, 0, f'blaze-recovery {flag} failed: {res.stderr}')

        # Ensure /var/tmp/.blaze_canary is never created by status or --help
        var_tmp_canary = Path('/var/tmp/.blaze_canary')
        if var_tmp_canary.exists():
            try:
                var_tmp_canary.unlink()
            except OSError:
                pass

        for args in (['--help'], ['--version'], ['status'], ['status', '--json'], ['policy', 'list'], ['verify', '--json']):
            res = subprocess.run([str(sentinel_bin), *args], capture_output=True, text=True, timeout=10)
            self.assertEqual(res.returncode, 0, f'blaze-sentinel {args} failed: {res.stderr}')
            if '--json' in args and 'status' in args:
                data = json.loads(res.stdout)
                self.assertEqual(data.get('total'), 7)
                self.assertEqual(len(data.get('controls', [])), 7)

        self.assertFalse(var_tmp_canary.exists(), '/var/tmp/.blaze_canary must not be created!')

    def test_bere_grub_and_snapshot_hardening(self):
        # 11_berp must not exist in work_f45/rootfs
        self.assertFalse((ROOT / 'work_f45/rootfs/etc/grub.d/11_berp').exists())
        grub_99 = (OVERLAY / 'etc/grub.d/99_berp').read_text()
        self.assertIn('systemd.mask=sddm.service', grub_99)
        self.assertIn('systemd.mask=display-manager.service', grub_99)

        bere_gui = (OVERLAY / 'usr/bin/berp-recovery-gui').read_text()
        compile(bere_gui, 'berp-recovery-gui', 'exec')
        self.assertIn('strip_btrfs_source', bere_gui)
        self.assertIn('tempfile.mkdtemp', bere_gui)
        self.assertNotIn('?token={API_TOKEN}', bere_gui)
        self.assertNotIn('chmod -R 777', bere_gui)
        self.assertIn('userdel', bere_gui)
        self.assertIn('99-blaze-setup', bere_gui)
        self.assertIn('gen_grub_cfgstub', bere_gui)
        self.assertIn('efibootmgr', bere_gui)
        self.assertIn('resolve_target_context', bere_gui)
        self.assertIn('ensure_target_initramfs_has_death_screen', bere_gui)
        self.assertNotIn('recovery-initramfs.img', bere_gui)
        self.assertNotIn('"xorriso"', bere_gui)
        for endpoint in (
            '"delete_snapshot"',
            '"disk_mklabel"',
            '"part_create"',
            '"part_format"',
            '"part_delete"',
            '"part_fsck"',
            '"switch-to-limine"',
        ):
            self.assertIn(endpoint, bere_gui)

        bere_html = (OVERLAY / 'usr/share/berp-recovery/index.html').read_text()
        bere_js = (OVERLAY / 'usr/share/berp-recovery/app.js').read_text()
        for html_id in ('btn-disk-mklabel', 'btn-part-create', 'btn-repair-limine', 'btn-boot-status'):
            self.assertIn(html_id, bere_html)
            self.assertIn(html_id, bere_js)

        death_screen = OVERLAY / 'usr/bin/blaze-death-screen'
        self.assertTrue(death_screen.is_file())
        death_text = death_screen.read_text()
        self.assertTrue(death_text.startswith('#!/usr/bin/sh'))
        self.assertIn('CRITICAL SYSTEM FAULT / EMERGENCY RECOVERY', death_text)
        res_sh = subprocess.run(['sh', '-n', str(death_screen)], capture_output=True, text=True, timeout=10)
        self.assertEqual(res_sh.returncode, 0, res_sh.stderr)

        dracut_mod = OVERLAY / 'usr/lib/dracut/modules.d/99blaze-bere/module-setup.sh'
        dracut_conf = OVERLAY / 'etc/dracut.conf.d/99-blaze-bere.conf'
        self.assertTrue(dracut_mod.is_file())
        self.assertTrue(dracut_conf.is_file())
        self.assertIn('blaze-bere', dracut_conf.read_text())

        snap_script = (OVERLAY / 'usr/bin/blaze-snapshot').read_text()
        self.assertIn("sed 's/\\[.*//'", snap_script)
        self.assertIn('ro false', snap_script)
        self.assertIn('dnf-pre', snap_script)

    def test_solarui_shells_omnibar_and_niri_validation(self):
        # Validate all niri.kdl files
        niri_files = [
            ROOT / 'solarui/data/niri.kdl',
            OVERLAY / 'etc/solarui/niri.kdl',
            OVERLAY / 'usr/share/solarui/niri.kdl',
            OVERLAY / 'etc/skel/.config/solarui/niri.kdl',
        ]
        niri_bin = str(OVERLAY / 'usr/bin/niri') if (OVERLAY / 'usr/bin/niri').is_file() else 'niri'
        for nf in niri_files:
            self.assertTrue(nf.is_file(), f'Missing {nf}')
            res = subprocess.run([niri_bin, 'validate', '-c', str(nf)], capture_output=True, text=True, timeout=10)
            self.assertEqual(res.returncode, 0, f'niri validate failed for {nf}: {res.stderr}')

        # Verify SolarEnginePage.qml consistency and zero 'hybrid' references
        qml_paths = [
            ROOT / 'solarui/vendor/caelestia-shell/modules/nexus/pages/solarui/SolarEnginePage.qml',
            OVERLAY / 'etc/skel/.config/quickshell/caelestia/modules/nexus/pages/solarui/SolarEnginePage.qml',
        ]
        qml_contents = [p.read_text() for p in qml_paths]
        self.assertEqual(qml_contents[0], qml_contents[1])
        self.assertIn('"end4-pc"', qml_contents[0])
        self.assertNotIn('"hybrid"', qml_contents[0])

        # Verify icons and fastfetch logos exist
        self.assertTrue((OVERLAY / 'usr/share/solarui/icons/blaze-logo-256.png').is_file())
        self.assertTrue((OVERLAY / 'usr/share/solarui/icons/blaze-logo-wide.png').is_file())
        self.assertTrue((OVERLAY / 'usr/share/solarui/icons/living-flow/nav-shell.png').is_file())
        self.assertTrue((OVERLAY / 'usr/share/blazeos/ascii-logo.txt').is_file())
        self.assertTrue((OVERLAY / 'usr/share/blazeos/fastfetch/logo.ans').is_file())

        # Test solar-shell omnibar CLI status/disable/enable in isolated HOME
        solar_shell = OVERLAY / 'usr/bin/solar-shell'
        with tempfile.TemporaryDirectory() as tmp:
            env = {**os.environ, 'HOME': tmp, 'XDG_RUNTIME_DIR': tmp}
            r1 = subprocess.run([str(solar_shell), 'omnibar', 'disable'], env=env, capture_output=True, text=True, timeout=10)
            self.assertEqual(r1.returncode, 0)
            r2 = subprocess.run([str(solar_shell), 'omnibar', 'status'], env=env, capture_output=True, text=True, timeout=10)
            self.assertIn('enabled=false', r2.stdout)
            r3 = subprocess.run([str(solar_shell), 'omnibar', 'enable'], env=env, capture_output=True, text=True, timeout=10)
            self.assertEqual(r3.returncode, 0)
            r4 = subprocess.run([str(solar_shell), 'omnibar', 'status'], env=env, capture_output=True, text=True, timeout=10)
            self.assertIn('enabled=true', r4.stdout)

    def test_oobe_multide_firehub_and_continuum_hardening(self):
        setup_py = (OVERLAY / 'usr/bin/blaze-setup').read_text()
        compile(setup_py, 'blaze-setup', 'exec')
        self.assertIn('allow_reuse_address = True', setup_py)
        self.assertIn('tempfile.mkdtemp', setup_py)

        setup_js = (OVERLAY / 'usr/share/blaze-setup/app.js').read_text()
        self.assertIn('let desktopStarting = false', setup_js)

        plymouth_svc = (OVERLAY / 'etc/systemd/system/blazeos-plymouth-failsafe.service').read_text()
        self.assertNotIn('Before=display-manager.service', plymouth_svc)

        anaconda_conf = (OVERLAY / 'etc/anaconda/conf.d/99-blazeos.conf').read_text()
        self.assertIn('efi_dir = fedora', anaconda_conf)

        self.assertTrue(os.access(OVERLAY / 'usr/bin/blaze-system-monitor', os.X_OK))
        self.assertTrue(os.access(OVERLAY / 'usr/bin/solar-settings', os.X_OK))
        self.assertTrue(os.access(OVERLAY / 'usr/bin/blaze-house', os.X_OK))
        self.assertTrue((OVERLAY / 'opt/FireHub/resources/app.asar').is_file())

        continuum_bin = OVERLAY / 'usr/bin/blaze-continuum'
        res = subprocess.run([str(continuum_bin), 'check'], capture_output=True, text=True, timeout=10)
        self.assertEqual(res.returncode, 0, res.stderr)

    def test_welcome_firehub_license_and_oobe_autologin_integrity(self):
        # 1. Welcome GUI integrity: no wide logo and no 'Sistem Hazır' badge
        welcome_rs = (ROOT / 'solarui/crates/solar-shell/src/welcome_gui.rs').read_text()
        self.assertNotIn('LOGO_WIDE_PNG', welcome_rs)
        self.assertNotIn('FluidCloud::new("Sistem Hazır")', welcome_rs)
        self.assertIn('SolarUI Masaüstü Rehberi', welcome_rs)

        # 2. FireHub license integrity: GPL-3.0 present, GitHub repo linked, no proprietary claims
        firehub_asar = (OVERLAY / 'opt/FireHub/resources/app.asar').read_bytes()
        self.assertIn(b'GNU General Public License v3.0', firehub_asar)
        self.assertIn(b'DarkMorpheus-pc/Blaze-Fire-Hub', firehub_asar)
        self.assertNotIn(b'proprietary and confidential', firehub_asar)

        # 3. OOBE and SDDM autologin integrity
        oobe_sddm = (OVERLAY / 'etc/sddm.conf.d/00-blaze-oobe.conf').read_text()
        self.assertIn('Session=blaze-oobe.desktop', oobe_sddm)
        self.assertIn('User=blaze-setup', oobe_sddm)
        self.assertIn('MinimumUid=900', oobe_sddm)
        self.assertIn('RememberLastUser=false', oobe_sddm)

        main_sddm = (OVERLAY / 'etc/sddm.conf').read_text()
        self.assertIn('HideUsers=blaze-setup,liveuser', main_sddm)
        self.assertNotIn('\nMinimumUid=1000', main_sddm)

        sddm_pam = (OVERLAY / 'etc/pam.d/sddm-autologin').read_text()
        self.assertIn('user in blaze-setup:liveuser', sddm_pam)
        self.assertIn('pam_selinux.so close', sddm_pam)
        self.assertIn('pam_selinux.so open', sddm_pam)
        self.assertNotIn('pam_oo7.so', sddm_pam)

        # Verify SDDM wayland-session splits multi-arg strings (exec $@, NOT exec "$@") and OOBE wrapper exists
        ws_script = OVERLAY / 'etc/sddm/wayland-session'
        ws_txt = ws_script.read_text()
        self.assertNotIn('exec "$@"' , ws_txt)
        self.assertIn('exec $@', ws_txt)
        oobe_wrapper = OVERLAY / 'usr/libexec/blaze-oobe-session'
        self.assertTrue(os.access(oobe_wrapper, os.X_OK), 'Missing executable /usr/libexec/blaze-oobe-session')
        oobe_desktop = (OVERLAY / 'usr/share/wayland-sessions/blaze-oobe.desktop').read_text()
        self.assertIn('Exec=/usr/libexec/blaze-oobe-session', oobe_desktop)
        niri_setup_kdl = (OVERLAY / 'usr/share/blaze-setup/niri-setup.kdl').read_text()
        self.assertIn('layout "tr,tr,us,de"', niri_setup_kdl)
        with tempfile.TemporaryDirectory() as tmp:
            split_res = subprocess.run(
                ['sh', str(ws_script), 'echo BLAZE_SDDM_SPLIT_OK --flag'],
                env={'HOME': tmp, 'PATH': os.environ.get('PATH', '/usr/bin:/bin'), 'SHELL': '/bin/sh'},
                cwd=tmp,
                capture_output=True,
                text=True,
                timeout=10,
            )
            self.assertEqual(split_res.returncode, 0, split_res.stderr)
            self.assertIn('BLAZE_SDDM_SPLIT_OK --flag', split_res.stdout)

        postinstall_svc = (OVERLAY / 'etc/systemd/system/blazeos-postinstall.service').read_text()
        self.assertIn('Before=display-manager.service gdm.service sddm.service', postinstall_svc)
        self.assertIn('After=local-fs.target', postinstall_svc)
        self.assertNotIn('After=NetworkManager.service', postinstall_svc)

        postinstall_sh = (OVERLAY / 'usr/bin/blazeos-postinstall').read_text()
        self.assertIn('blaze-setup:!*:20726::::::', postinstall_sh)
        self.assertIn('blaze-setup:!*:'.strip(), postinstall_sh)
        self.assertNotIn('blaze-setup::', postinstall_sh)
        self.assertIn('/var/lib/sddm/state.conf', postinstall_sh)

        inst_py = (OVERLAY / 'usr/lib64/python3.15/site-packages/pyanaconda/modules/boss/installation.py').read_text()
        self.assertIn('blazeos-apply-install-choices.service', inst_py)
        self.assertIn('etc/sddm.conf.d/autologin.conf', inst_py)
        self.assertIn('_ensure_oobe_account_integrity', inst_py)
        self.assertIn('_provision_bere_vault', inst_py)

    def test_bere_immutable_vault_and_usb_iso_manager_integrity(self):
        # 1. Physical BLAZE_REC GPT PartSpec (unencrypted, outside Btrfs/LVM)
        auto_utils = (
            OVERLAY / 'usr/lib64/python3.15/site-packages/pyanaconda/modules/storage/partitioning/automatic/utils.py'
        ).read_text()
        self.assertIn('mountpoint="/boot/bere-vault"', auto_utils)
        self.assertIn('Size("2560MiB")', auto_utils)
        self.assertIn('lv=False', auto_utils)
        self.assertIn('btr=False', auto_utils)
        self.assertIn('encrypted=False', auto_utils)

        # 2. Udev desktop hiding rule + vault provisioner GPT RequiredPartition/ReadOnly lock
        udev_rule = (OVERLAY / 'etc/udev/rules.d/99-blaze-recovery-vault.rules').read_text()
        self.assertIn('ENV{ID_FS_LABEL}=="BLAZE_REC"', udev_rule)
        self.assertIn('ENV{UDISKS_IGNORE}="1"', udev_rule)

        prov_sh = (OVERLAY / 'usr/libexec/blazeos-provision-bere-vault').read_text()
        self.assertIn('e2label "$VAULT_DEV" BLAZE_REC', prov_sh)
        self.assertIn('RequiredPartition,60', prov_sh)

        # 3. Bootloaders & Crash Screen kexec into BLAZE_REC
        grub_berp = (OVERLAY / 'etc/grub.d/99_berp').read_text()
        self.assertIn('blkid -L BLAZE_REC', grub_berp)
        self.assertIn('vmlinuz-bere', grub_berp)

        death_sh = (OVERLAY / 'usr/bin/blaze-death-screen').read_text()
        self.assertIn('BLAZE_REC', death_sh)
        self.assertIn('kexec -l /run/bere_vault/boot/vmlinuz-bere', death_sh)

        # 4. BERE GUI vault lock + USB Explorer + ISO Pull + Multi-Distro + rd.live.ram + kexec
        bere_py = (OVERLAY / 'usr/bin/berp-recovery-gui').read_text()
        for sym in (
            'is_protected_recovery_device',
            'endpoint == "usb_devices"',
            'endpoint == "usb_browse"',
            'endpoint == "iso_targets"',
            'endpoint == "iso_pull"',
            'endpoint == "iso_pull_status"',
            'endpoint == "iso_delete"',
            'endpoint == "iso_inspect"',
            'rd.live.ram=1',
            'copytoram=y',
            '"engine_used": "kexec"',
        ):
            self.assertIn(sym, bere_py)

        bere_html = (OVERLAY / 'usr/share/berp-recovery/index.html').read_text()
        self.assertIn('id="usb-device-list"', bere_html)
        self.assertIn('id="btn-pull-iso"', bere_html)
        self.assertIn('id="iso-copy-to-ram"', bere_html)
        self.assertIn('id="iso-boot-engine"', bere_html)

    def test_we10x_shell_assets_oobe_and_zero_sddm_integrity(self):
        # 1. SolarEnginePage.qml 3-copy parity includes we10x
        qml_txt = (ROOT / 'solarui/vendor/caelestia-shell/modules/nexus/pages/solarui/SolarEnginePage.qml').read_text()
        self.assertIn('"we10x"', qml_txt)

        # 2. All 5 We10XOS wallpapers, We10X icon theme, and Quickshell QML modules exist with ZERO sddm content
        for variant in ('dark', 'light', 'black', 'green', 'purple'):
            wp = OVERLAY / f'usr/share/backgrounds/blazeos/we10x/We10XOS-{variant}.png'
            self.assertTrue(wp.is_file(), f'Missing We10X wallpaper: {wp}')

        self.assertTrue((OVERLAY / 'usr/share/icons/We10X/index.theme').is_file())
        for qml_mod in (
            'shell.qml',
            'UPSTREAM.md',
            'LICENSE',
            'modules/Taskbar.qml',
            'modules/StartMenu.qml',
            'modules/ActionCenter.qml',
            'modules/CalendarFlyout.qml',
            'modules/DesktopIcons.qml',
            'modules/AltTabSwitcher.qml',
            'modules/AeroSnapOverlay.qml',
        ):
            self.assertTrue((ROOT / 'solarui/vendor/we10x-shell' / qml_mod).is_file(), f'Missing {qml_mod}')
            self.assertTrue((OVERLAY / 'usr/share/quickshell/we10x' / qml_mod).is_file(), f'Missing overlay {qml_mod}')

        for tree in (
            ROOT / 'solarui/vendor/we10x-shell',
            OVERLAY / 'usr/share/quickshell/we10x',
            OVERLAY / 'usr/share/icons/We10X',
            OVERLAY / 'usr/share/backgrounds/blazeos/we10x',
        ):
            for child in tree.rglob('*'):
                self.assertNotIn('sddm', child.name.lower(), f'Forbidden sddm asset in We10X tree: {child}')

        # 3. SOURCES.md documents GPL-3.0 We10XOS-kde upstream
        sources_md = (ROOT / 'SOURCES.md').read_text()
        self.assertIn('We10XOS-kde', sources_md)
        self.assertIn('GPL-3.0', sources_md)

        # 4. OOBE 2x2 card, JS engineLabel mapping, offline/RPM build parity, and CLI provision-user roundtrip
        oobe_html = (OVERLAY / 'usr/share/blaze-setup/index.html').read_text()
        self.assertIn('data-engine="we10x"', oobe_html)
        self.assertIn("WINDOWS'TAN GEÇENLER İÇİN", oobe_html)

        oobe_js = (OVERLAY / 'usr/share/blaze-setup/app.js').read_text()
        self.assertIn('setupData.layout === "we10x" ? "We10X"', oobe_js)

        oobe_bin = (OVERLAY / 'usr/bin/blaze-setup').read_text()
        self.assertIn('"we10x-config", "provision-user"', oobe_bin)

        we10x_state_qml = (ROOT / 'solarui/vendor/we10x-shell/modules/We10xState.qml').read_text()
        self.assertIn('Quickshell.hasThemeIcon(', we10x_state_qml)
        self.assertNotIn('Quickshell.iconPath(iconName, true)', we10x_state_qml)
        for qml_shell in (
            ROOT / 'solarui/vendor/we10x-shell/shell.qml',
            OVERLAY / 'usr/share/quickshell/we10x/shell.qml',
        ):
            qml_src = qml_shell.read_text()
            self.assertNotIn('sourceComponent:', qml_src)
            self.assertIn('component: StartMenu {}', qml_src)

        offline_sh = (ROOT / 'build_f45_offline.sh').read_text()
        self.assertIn('we10x-shell', offline_sh)
        build_rpm_sh = (ROOT / 'solarui/scripts/build-rpm.sh').read_text()
        self.assertIn('/usr/share/quickshell/we10x', build_rpm_sh)

        solar_shell = OVERLAY / 'usr/bin/solar-shell'
        probe = subprocess.run([str(solar_shell), 'switch', '__invalid_probe__'], capture_output=True, text=True, timeout=10)
        self.assertNotEqual(probe.returncode, 0)
        self.assertIn('noctalia, caelestia, end4-pc, ii-p3drovfx, we10x', probe.stdout + probe.stderr)

        with tempfile.TemporaryDirectory() as tmp:
            tmp_home = Path(tmp) / 'newuser'
            tmp_home.mkdir()
            prov = subprocess.run(
                [str(solar_shell), 'we10x-config', 'provision-user', str(tmp_home), 'dark'],
                capture_output=True,
                text=True,
                timeout=10,
            )
            self.assertEqual(prov.returncode, 0, prov.stderr)
            self.assertIn('SOLARUI-WE10X-PROFILE-ACTIVE', (tmp_home / '.config/solarui/niri.kdl').read_text())
            self.assertTrue((tmp_home / '.local/state/solarui/pre-we10x-snapshot.json').is_file())
            self.assertIn('#e81123', (tmp_home / '.config/gtk-4.0/gtk.css').read_text())
            self.assertTrue((tmp_home / '.config/niri/config.kdl').is_symlink())

    def test_wallpaper_firehub_titlebar_and_display_personalization_integrity(self):
        # 1. Default BlazeOS & We10X Niri configs both enable 30px server-titlebar for FireHub & SSD apps
        sys_niri = (OVERLAY / 'etc/solarui/niri.kdl').read_text()
        skel_niri = (OVERLAY / 'etc/skel/.config/solarui/niri.kdl').read_text()
        self.assertEqual(sys_niri, skel_niri)
        self.assertIn('server-titlebar {', sys_niri)
        self.assertIn('allow-minimize false', sys_niri)
        self.assertIn('match app-id=r#"^(FireHub|firehub)$"#', sys_niri)

        wm_override = (OVERLAY / 'usr/share/glib-2.0/schemas/99_blazeos-wm.gschema.override').read_text()
        self.assertIn("button-layout='appmenu:maximize,close'", wm_override)
        self.assertNotIn('minimize', wm_override)

        we10x_rs = (ROOT / 'solarui/crates/solar-shell/src/we10x_profile.rs').read_text()
        self.assertIn('match app-id=r#"^(FireHub|firehub)$"#', we10x_rs)
        self.assertIn('build_we10x_niri_kdl_with_options', we10x_rs)
        self.assertIn('allow-minimize true', we10x_rs)
        self.assertIn('ShellEngine::We10x', we10x_rs)
        shell_main_rs = (ROOT / 'solarui/crates/solar-shell/src/main.rs').read_text()
        self.assertIn('cfg.shell.engine != engine::ShellEngine::We10x', shell_main_rs)

        lf_rs = (ROOT / 'solarui/crates/solar-shell/src/living_flow.rs').read_text()
        self.assertIn('Button::with_label("□")', lf_rs)

        # 2. SolarUI Settings Display Resolution/Hz + Wallpaper + We10X Red/Custom Hex Personalization
        settings_rs = (ROOT / 'solarui/crates/solar-shell/src/settings_gui.rs').read_text()
        display_rs = (ROOT / 'solarui/crates/solar-shell/src/display_settings_gui.rs').read_text()
        combined_settings_rs = settings_rs + "\n" + display_rs
        for sym in (
            'build_personalize_tab',
            'build_we10x_customization_card',
            'apply_per_output_mode_dynamically',
            'rewrite_niri_kdl_output_mode',
            'ColorDialogButton',
            '"#e81123"',
            'Yenileme (Hz)',
            'show_revert_confirmation_dialog',
        ):
            self.assertIn(sym, combined_settings_rs)

        # 3. CLI round-trip for wallpaper list & We10X custom accent color
        solar_shell = OVERLAY / 'usr/bin/solar-shell'
        wp_list = subprocess.run([str(solar_shell), 'wallpaper', 'list'], capture_output=True, text=True, timeout=10)
        self.assertEqual(wp_list.returncode, 0, wp_list.stderr)

        with tempfile.TemporaryDirectory() as tmp:
            env = {**os.environ, 'HOME': tmp}
            set_acc = subprocess.run(
                [str(solar_shell), 'we10x-config', 'set-accent', '#E81123'],
                env=env,
                capture_output=True,
                text=True,
                timeout=10,
            )
            self.assertEqual(set_acc.returncode, 0, set_acc.stderr)
            set_col = subprocess.run(
                [str(solar_shell), 'we10x-config', 'set-colorize', 'true'],
                env=env,
                capture_output=True,
                text=True,
                timeout=10,
            )
            self.assertEqual(set_col.returncode, 0, set_col.stderr)
            get_cfg = subprocess.run(
                [str(solar_shell), 'we10x-config', 'get'],
                env=env,
                capture_output=True,
                text=True,
                timeout=10,
            )
            self.assertEqual(get_cfg.returncode, 0, get_cfg.stderr)
            import json as _json
            parsed = _json.loads(get_cfg.stdout)
            self.assertEqual(parsed['accent_color'], '#e81123')
            self.assertTrue(parsed['colorize_surfaces'])

    def test_blazehouse_live_progress_and_offline_status(self):
        bh_root = Path(os.environ.get('BLAZE_HOUSE_SRC') or (ROOT.parent / 'blaze-house/modern-ui'))
        if bh_root.is_dir():
            actions_rs = (bh_root / 'src-tauri/src/commands/system_actions.rs').read_text()
            lib_rs = (bh_root / 'src-tauri/src/lib.rs').read_text()
            update_view = (bh_root / 'src/views/SystemUpdateView.tsx').read_text()
            bridge_ts = (bh_root / 'src/services/tauriBridge.ts').read_text()
            self.assertIn('offline-update-progress', actions_rs)
            self.assertIn('get_offline_update_status', actions_rs)
            self.assertIn('get_offline_update_status', lib_rs)
            self.assertIn('role="progressbar"', update_view)
            self.assertIn('subscribeOfflineUpdateProgress', update_view)
            self.assertIn('getOfflineUpdateStatus', bridge_ts)
        helper = (OVERLAY / 'usr/libexec/blazeos-update').read_text()
        self.assertIn('/usr/bin/script', helper)
        self.assertIn('/usr/bin/dnf5 --refresh upgrade --offline -y', helper)

    def test_bere_and_berp_mandatory_auth_and_optical_media_detection(self):
        bere_gui = (OVERLAY / 'usr/bin/berp-recovery-gui').read_text()
        compile(bere_gui, 'berp-recovery-gui', 'exec')
        app_js = (OVERLAY / 'usr/share/berp-recovery/app.js').read_text()
        idx_html = (OVERLAY / 'usr/share/berp-recovery/index.html').read_text()
        death_sh = (OVERLAY / 'usr/bin/blaze-death-screen').read_text()
        berp_rs = (ROOT / 'solarui/crates/blaze-recovery/src/main.rs').read_text()

        # No optional password labels anywhere in BERE
        self.assertNotIn('İsteğe Bağlı', app_js)
        self.assertNotIn('Şifresi (İsteğe Bağlı)', idx_html)
        self.assertIn('bere-lock-overlay', idx_html)
        self.assertIn('modal-action-auth', idx_html)
        self.assertIn('auth_unlock', app_js)
        self.assertIn('DVD/ISO', app_js)
        self.assertIn('Kurulum Medyası (DVD/ISO)', bere_gui)
        self.assertIn('media://', bere_gui)
        self.assertIn('_require_action_password', bere_gui)
        self.assertIn('--verify-auth', death_sh)
        self.assertIn('--verify-auth', berp_rs)
        self.assertIn('collect_admin_hashes_at', berp_rs)

        # Functional test of offline shadow hash verification (policy A1)
        mod = _load_script_module('berp_gui_test', OVERLAY / 'usr/bin/berp-recovery-gui')
        with tempfile.TemporaryDirectory() as tmp:
            etc = Path(tmp) / 'etc'
            etc.mkdir()
            import ctypes
            libcrypt = ctypes.CDLL('libcrypt.so.2')
            libcrypt.crypt.argtypes = [ctypes.c_char_p, ctypes.c_char_p]
            libcrypt.crypt.restype = ctypes.c_char_p
            wh = libcrypt.crypt(b'AdminPass#2026', b'$6$salt1234$').decode()
            gh = libcrypt.crypt(b'GuestPass#2026', b'$6$salt5678$').decode()
            (etc / 'group').write_text('root:x:0:\nwheel:x:10:blazeuser\nusers:x:100:\n')
            (etc / 'passwd').write_text('root:x:0:0:root:/root:/bin/bash\nblazeuser:x:1000:1000:B:/home/blazeuser:/bin/bash\nguest:x:1001:100:G:/home/guest:/bin/bash\n')
            (etc / 'shadow').write_text(f'root:!:19000:0:99999:7:::\nblazeuser:{wh}:19000:0:99999:7:::\nguest:{gh}:19000:0:99999:7:::\n')

            orig_resolve = mod.resolve_target_context
            mod.resolve_target_context = lambda auto_mount=True: (tmp, False, '/dev/vda1', 'root', 'ext4', False)
            try:
                entries, req, users = mod.get_target_admin_hashes(auto_mount=False)
                self.assertTrue(req)
                self.assertEqual(users, ['blazeuser'])
                self.assertEqual(mod.verify_target_admin_password('AdminPass#2026', entries), 'blazeuser')
                self.assertEqual(mod.verify_target_admin_password('GuestPass#2026', entries), '')
                self.assertEqual(mod.verify_target_admin_password('wrong', entries), '')
                self.assertEqual(mod.verify_target_admin_password('', entries), '')
            finally:
                mod.resolve_target_context = orig_resolve

    def test_deep_identity_persistence_and_anaconda_reinstall_integrity(self):
        id_dir = OVERLAY / 'usr/share/blazeos/identity'
        for name in ('os-release', 'fedora-release', 'blazeos-release', 'system-release-cpe', 'issue', 'issue.net', 'buildstamp'):
            self.assertTrue((id_dir / name).is_file(), f'Missing canonical identity file: {name}')

        self.assertEqual((OVERLAY / 'etc/os-release').read_text(), (id_dir / 'os-release').read_text())
        self.assertEqual((OVERLAY / 'usr/lib/os-release').read_text(), (id_dir / 'os-release').read_text())
        self.assertEqual((OVERLAY / 'usr/lib/fedora-release').read_text().strip(), 'Blaze SolarEvolution release 5.16.0 (SolarEvolution)')
        self.assertIn('GRUB_DISTRIBUTOR="Blaze SolarEvolution"', (OVERLAY / 'etc/default/grub').read_text())
        self.assertEqual((OVERLAY / 'etc/dnf/vars/releasever').read_text().strip(), '45')
        self.assertIn('excludepkgs=fedora-release*', (OVERLAY / 'etc/dnf/libdnf5.conf.d/10-blaze-identity.conf').read_text())
        self.assertIn('profile_id = blazeos-solarevolution', (OVERLAY / 'etc/anaconda/profile.d/blazeos-solarevolution.conf').read_text())
        self.assertIn('Product=Blaze SolarEvolution', (OVERLAY / '.buildstamp').read_text())

        for link_rel, target in (
            ('etc/fedora-release', '../usr/lib/fedora-release'),
            ('etc/redhat-release', 'fedora-release'),
            ('etc/system-release', 'fedora-release'),
        ):
            p = OVERLAY / link_rel
            self.assertTrue(p.is_symlink(), f'{link_rel} must be a symlink')
            self.assertEqual(os.readlink(p), target)

        webui_js = (OVERLAY / 'usr/share/cockpit/anaconda-webui/index.js').read_text()
        self.assertIn('n["os-name"].v.includes("Blaze")', webui_js)
        self.assertIn('m["os-name"].v.includes("Blaze")', webui_js)
        self.assertIn('bztBrand(', webui_js)

        sync_bin = OVERLAY / 'usr/bin/blazeos-sync-identity'
        self.assertTrue(os.access(sync_bin, os.X_OK))

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            import shutil as _shutil
            _shutil.copytree(id_dir, root / 'usr/share/blazeos/identity')
            for d in ('etc/default', 'etc/dnf/vars', 'etc/dnf/libdnf5.conf.d', 'etc/dnf/protected.d', 'etc/anaconda/profile.d', 'usr/lib', 'boot/loader/entries'):
                (root / d).mkdir(parents=True, exist_ok=True)
            (root / 'usr/lib/os-release').write_text('NAME="Fedora Linux"\nVERSION_ID=45\nPRETTY_NAME="Fedora Linux 45 (Workstation Edition)"\n')
            (root / 'usr/lib/fedora-release').write_text('Fedora release 45 (Forty Five)\n')
            (root / 'etc/default/grub').write_text('GRUB_TIMEOUT=10\nGRUB_DISTRIBUTOR="$(sed \'s, release .*$,,g\' /etc/system-release)"\nGRUB_ENABLE_BLSCFG=true\n')
            (root / 'boot/loader/entries/abc-7.3.4-300.fc45.x86_64.conf').write_text(
                'title Fedora Linux (7.3.4-300.fc45.x86_64) 45 (Workstation Edition)\n'
                'version 7.3.4-300.fc45.x86_64\n'
                'linux /vmlinuz-7.3.4-300.fc45.x86_64\n'
                'grub_class fedora\n'
            )
            (root / 'boot/loader/entries/abc-7.2.11-300.fc45.x86_64~debug.conf').write_text(
                'title Fedora Linux (7.2.11-300.fc45.x86_64) 45 (Workstation Edition) with debugging\n'
                'version 7.2.11-300.fc45.x86_64~debug\n'
                'linux /vmlinuz-7.2.11-300.fc45.x86_64\n'
                'grub_class fedora\n'
            )
            (root / 'boot/loader/entries/abc-snapshot.conf').write_text(
                'title Blaze snapshot 20261123 (kernel 7.2.11-300.fc45.x86_64)\n'
                'version 7.2.11-300.fc45.x86_64\n'
            )

            res = subprocess.run([str(sync_bin), f'--sysroot={root}'], capture_output=True, text=True, timeout=15)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertIn('PRETTY_NAME="Blaze SolarEvolution 5.16.0"', (root / 'usr/lib/os-release').read_text())
            self.assertEqual((root / 'usr/lib/fedora-release').read_text().strip(), 'Blaze SolarEvolution release 5.16.0 (SolarEvolution)')
            self.assertIn('BLAZE_BASE_ID=fedora', (root / 'usr/lib/os-release').read_text())
            self.assertIn('BLAZE_BASE_VERSION_ID=45', (root / 'usr/lib/os-release').read_text())
            self.assertNotIn('PLATFORM_ID=', (root / 'usr/lib/os-release').read_text())
            self.assertIn('GRUB_DISTRIBUTOR="Blaze SolarEvolution"', (root / 'etc/default/grub').read_text())
            self.assertEqual((root / 'etc/dnf/vars/releasever').read_text().strip(), '45')

            bls1 = (root / 'boot/loader/entries/abc-7.3.4-300.fc45.x86_64.conf').read_text()
            self.assertIn('title Blaze SolarEvolution (7.3.4-300.fc45.x86_64) 5.16.0', bls1)
            self.assertIn('grub_class blazeos', bls1)
            bls2 = (root / 'boot/loader/entries/abc-7.2.11-300.fc45.x86_64~debug.conf').read_text()
            self.assertIn('title Blaze SolarEvolution (7.2.11-300.fc45.x86_64) 5.16.0 with debugging', bls2)
            snap_bls = (root / 'boot/loader/entries/abc-snapshot.conf').read_text()
            self.assertIn('title Blaze snapshot 20261123 (kernel 7.2.11-300.fc45.x86_64)', snap_bls)

            res2 = subprocess.run([str(sync_bin), f'--sysroot={root}', '--check'], capture_output=True, text=True, timeout=15)
            self.assertEqual(res2.returncode, 0, res2.stdout + res2.stderr)
            self.assertNotIn('Identity sync completed', res2.stdout)

            # Verify major releasever transition preservation (e.g. 45 -> 46)
            chan_dir = root / 'etc/blazeos'
            chan_dir.mkdir(parents=True, exist_ok=True)
            (chan_dir / 'update-channel.conf').write_text(
                '[channel]\ndistro_family=solar-evolution\ncurrent_releasever=46\n'
            )
            res3 = subprocess.run([str(sync_bin), f'--sysroot={root}', '--force'], capture_output=True, text=True, timeout=15)
            self.assertEqual(res3.returncode, 0, res3.stdout + res3.stderr)
            self.assertEqual((root / 'etc/dnf/vars/releasever').read_text().strip(), '46')

    def test_github_channel_and_major_release_upgrade_contract(self):
        for rel in ('etc/blazeos/update-channel.conf', 'usr/share/blazeos/identity/update-channel.conf'):
            txt = (OVERLAY / rel).read_text(encoding='utf-8')
            self.assertIn('DarkMorpheus-pc/Blaze-SolarEvolution', txt)
            self.assertIn('repo/channel.json', txt)

        upd_sh = (OVERLAY / 'usr/libexec/blazeos-update').read_text(encoding='utf-8')
        self.assertIn('system-upgrade-download', upd_sh)
        self.assertIn('system-upgrade-reboot', upd_sh)
        self.assertIn('blaze-snapshot', upd_sh)
        self.assertNotIn('eval ', upd_sh)

        off_sh = (OVERLAY / 'usr/libexec/blazeos-offline-update').read_text(encoding='utf-8')
        self.assertIn('pending-system-upgrade-releasever', off_sh)
        self.assertIn('blazeos-sync-identity', off_sh)

        pub_sh = (ROOT / 'packaging/publish-repo.sh').read_text(encoding='utf-8')
        self.assertIn('channel.json', pub_sh)
        self.assertIn('upgrade_target', pub_sh)

        # Ensure Blaze-Galaxy references are completely retired from tracked manifests & docs
        for p in (
            ROOT / 'README.md',
            ROOT / 'SOURCES.md',
            ROOT / 'packaging/blaze.repo',
            OVERLAY / 'usr/share/dnf5/repos.d/blaze.repo',
            OVERLAY / 'etc/os-release',
        ):
            self.assertNotIn('Blaze-Galaxy', p.read_text(encoding='utf-8'), f'Stale Blaze-Galaxy URL in {p}')

        bh_root = Path(os.environ.get('BLAZE_HOUSE_SRC') or (ROOT.parent / 'blaze-house/modern-ui'))
        if bh_root.is_dir():
            updates_rs = (bh_root / 'src-tauri/src/commands/updates.rs').read_text(encoding='utf-8')
            actions_rs = (bh_root / 'src-tauri/src/commands/system_actions.rs').read_text(encoding='utf-8')
            lib_rs = (bh_root / 'src-tauri/src/lib.rs').read_text(encoding='utf-8')
            view_tsx = (bh_root / 'src/views/SystemUpdateView.tsx').read_text(encoding='utf-8')
            for sym in ('get_update_channel', 'Blaze-SolarEvolution', 'Blaze-Universe-'):
                self.assertIn(sym, updates_rs)
            self.assertIn('prepare_system_upgrade', actions_rs)
            self.assertIn('reboot_to_system_upgrade', actions_rs)
            self.assertIn('get_update_channel', lib_rs)
            self.assertIn('prepare_system_upgrade', lib_rs)
            self.assertIn('getUpdateChannel', view_tsx)

    def test_optional_unified_bere_vault_and_boot_wipe_immunity(self):
        webui_js = (OVERLAY / 'usr/share/cockpit/anaconda-webui/index.js').read_text(encoding='utf-8')
        for marker in ('anaconda_bere_vault_mode', 'vaultFull', 'vaultMinimal', 'vaultNone'):
            self.assertIn(marker, webui_js)

        auto_utils = (
            OVERLAY / 'usr/lib64/python3.15/site-packages/pyanaconda/modules/storage/partitioning/automatic/utils.py'
        ).read_text(encoding='utf-8')
        self.assertIn('/run/anaconda/choices', auto_utils)
        self.assertIn('bere_vault_mode', auto_utils)
        self.assertIn('Size("4400MiB")', auto_utils)
        self.assertIn('Size("2560MiB")', auto_utils)

        prov_sh = (OVERLAY / 'usr/libexec/blazeos-provision-bere-vault').read_text(encoding='utf-8')
        self.assertIn('/run/initramfs/live/LiveOS/squashfs.img', prov_sh)
        self.assertIn('full_os_embedded', prov_sh)
        self.assertIn('--refresh-kernel-only', prov_sh)
        self.assertIn('blockdev --setro', prov_sh)

        udev_rule = (OVERLAY / 'etc/udev/rules.d/99-blaze-recovery-vault.rules').read_text(encoding='utf-8')
        self.assertIn('blockdev --setro $devnode', udev_rule)

        cfgstub = (OVERLAY / 'usr/bin/gen_grub_cfgstub').read_text(encoding='utf-8')
        self.assertIn('BLAZE_RECOVERY_VAULT.json', cfgstub)

        inst_py = (OVERLAY / 'usr/lib64/python3.15/site-packages/pyanaconda/modules/boss/installation.py').read_text(encoding='utf-8')
        self.assertIn('EFI/BlazeRecovery', inst_py)
        self.assertIn('BlazeOS Recovery (BERE Vault)', inst_py)

        # Functional test of SHA-256 tamper detection in inspect_blaze_rec_vault
        mod = _load_script_module('berp_gui_vault_test', OVERLAY / 'usr/bin/berp-recovery-gui')
        with tempfile.TemporaryDirectory() as tmp:
            t = Path(tmp)
            (t / 'LiveOS').mkdir()
            (t / 'boot').mkdir()
            (t / 'LiveOS/squashfs.img').write_bytes(b'squash-payload')
            (t / 'boot/vmlinuz-bere').write_bytes(b'vmlinuz-payload')
            (t / 'boot/initrd-bere.img').write_bytes(b'initrd-payload')
            import hashlib as _hl, json as _json
            manifest = {
                'label': 'BLAZE_REC',
                'mode': 'full',
                'full_os_embedded': True,
                'sha256': {
                    'squashfs': _hl.sha256(b'squash-payload').hexdigest(),
                    'vmlinuz': _hl.sha256(b'vmlinuz-payload').hexdigest(),
                    'initrd': _hl.sha256(b'initrd-payload').hexdigest(),
                },
            }
            (t / 'BLAZE_RECOVERY_VAULT.json').write_text(_json.dumps(manifest), encoding='utf-8')

            orig_co = mod.subprocess.check_output
            orig_exists = mod.os.path.exists
            try:
                def fake_co(cmd, *a, **kw):
                    if cmd[:2] == ['blkid', '-L']:
                        return '/dev/fakevault\n'
                    if cmd[:3] == ['blkid', '-s', 'UUID']:
                        return 'dead-beef\n'
                    if cmd[:2] == ['findmnt', '-n']:
                        return f'{t}\n'
                    return orig_co(cmd, *a, **kw)

                mod.subprocess.check_output = fake_co
                mod.os.path.exists = lambda p: True if p == '/dev/fakevault' else orig_exists(p)

                ok_info = mod.inspect_blaze_rec_vault(verify_hashes=True)
                self.assertTrue(ok_info['present'])
                self.assertTrue(ok_info['full_os_embedded'])
                self.assertTrue(ok_info['hash_verified'])
                self.assertIsNone(ok_info['tamper_error'])

                # Tamper squashfs payload -> must detect SHA-256 mismatch
                (t / 'LiveOS/squashfs.img').write_bytes(b'tampered-payload')
                bad_info = mod.inspect_blaze_rec_vault(verify_hashes=True)
                self.assertFalse(bad_info['hash_verified'])
                self.assertIsNotNone(bad_info['tamper_error'])
                self.assertIn('SHA-256', bad_info['tamper_error'])
            finally:
                mod.subprocess.check_output = orig_co
                mod.os.path.exists = orig_exists

    def test_ota_update_notifier_ci_and_bere_armored_vault_self_update(self):
        import hashlib as _hl
        import importlib.util
        import json as _json

        # 1. Shell syntax check on all OTA and BERE vault scripts
        for rel_sh in (
            OVERLAY / 'usr/libexec/blazeos-provision-bere-vault',
            OVERLAY / 'usr/libexec/blazeos-offline-update',
            OVERLAY / 'usr/lib/dracut/modules.d/99blaze-bere/module-setup.sh',
            OVERLAY / 'usr/lib/dracut/modules.d/99blaze-bere/blaze-bere-overlay-mount.sh',
            OVERLAY / 'etc/kernel/install.d/95-blaze-bere-vault.install',
            ROOT / 'packaging/publish-repo.sh',
        ):
            chk = subprocess.run(['bash', '-n', str(rel_sh)], capture_output=True, text=True)
            self.assertEqual(chk.returncode, 0, f'bash -n failed for {rel_sh}: {chk.stderr}')

        # 2. BERE armored vault self-update security invariants (zero eval, RPMDB SHA-256, flock, RO relock trap)
        prov_sh = (OVERLAY / 'usr/libexec/blazeos-provision-bere-vault').read_text(encoding='utf-8')
        self.assertNotIn('eval ', prov_sh)
        for marker in (
            '--update-bere',
            'flock -w 60 9',
            'rpm", "-q", "--dump", "blaze-recovery"',
            'trap cleanup_update_bere EXIT INT TERM',
            'bere-overlay.sqsh',
            'relock_vault_device',
            'overlay_hook_v1',
        ):
            self.assertIn(marker, prov_sh)

        # 3. Dracut pre-pivot BERE overlay hook invariants (recovery-only cmdline, fail-closed SHA-256, ro,nosuid,nodev)
        hook_sh = (OVERLAY / 'usr/lib/dracut/modules.d/99blaze-bere/blaze-bere-overlay-mount.sh').read_text(encoding='utf-8')
        for marker in (
            'systemd.unit=blaze-recovery-gui.target',
            'systemd.unit=blaze-recovery.target',
            'bere_overlay',
            'sha256sum',
            'ro,nosuid,nodev',
            'remount,ro,bind,nosuid,nodev',
        ):
            self.assertIn(marker, hook_sh)

        mod_setup = (OVERLAY / 'usr/lib/dracut/modules.d/99blaze-bere/module-setup.sh').read_text(encoding='utf-8')
        self.assertIn('inst_hook pre-pivot 50 "${moddir}/blaze-bere-overlay-mount.sh"', mod_setup)

        # 4. Fail-closed bere_overlay SHA-256 verification inside inspect_blaze_rec_vault
        berp_mod = _load_script_module('berp_gui_ov_test', OVERLAY / 'usr/bin/berp-recovery-gui')
        with tempfile.TemporaryDirectory() as tmp:
            t = Path(tmp)
            (t / 'LiveOS').mkdir()
            (t / 'boot').mkdir()
            (t / 'LiveOS/squashfs.img').write_bytes(b'factory-squash')
            (t / 'LiveOS/bere-overlay.sqsh').write_bytes(b'overlay-v2')
            (t / 'boot/vmlinuz-bere').write_bytes(b'vmlinuz-v2')
            (t / 'boot/initrd-bere.img').write_bytes(b'initrd-v2')
            manifest = {
                'label': 'BLAZE_REC',
                'mode': 'full',
                'full_os_embedded': True,
                'overlay_hook_v1': True,
                'bere_version': '5.05.1-2.blaze',
                'sha256': {
                    'squashfs': _hl.sha256(b'factory-squash').hexdigest(),
                    'vmlinuz': _hl.sha256(b'vmlinuz-v2').hexdigest(),
                    'initrd': _hl.sha256(b'initrd-v2').hexdigest(),
                    'bere_overlay': _hl.sha256(b'overlay-v2').hexdigest(),
                },
            }
            (t / 'BLAZE_RECOVERY_VAULT.json').write_text(_json.dumps(manifest), encoding='utf-8')

            orig_co = berp_mod.subprocess.check_output
            orig_exists = berp_mod.os.path.exists
            try:
                def fake_co(cmd, *a, **kw):
                    if cmd[:2] == ['blkid', '-L']:
                        return '/dev/fakevault2\n'
                    if cmd[:3] == ['blkid', '-s', 'UUID']:
                        return 'cafe-babe\n'
                    if cmd[:2] == ['findmnt', '-n']:
                        return f'{t}\n'
                    return orig_co(cmd, *a, **kw)

                berp_mod.subprocess.check_output = fake_co
                berp_mod.os.path.exists = lambda p: True if p == '/dev/fakevault2' else orig_exists(p)

                ok = berp_mod.inspect_blaze_rec_vault(verify_hashes=True)
                self.assertTrue(ok['hash_verified'])
                self.assertTrue(ok['bere_overlay_present'])
                self.assertEqual(ok['bere_version'], '5.05.1-2.blaze')
                self.assertIsNone(ok['tamper_error'])

                # Tamper bere-overlay.sqsh -> must fail closed
                (t / 'LiveOS/bere-overlay.sqsh').write_bytes(b'evil-overlay')
                bad_ov = berp_mod.inspect_blaze_rec_vault(verify_hashes=True)
                self.assertFalse(bad_ov['hash_verified'])
                self.assertIsNotNone(bad_ov['tamper_error'])
                self.assertIn('bere_overlay', bad_ov['tamper_error'])

                # Missing bere_overlay digest when file exists -> must fail closed
                manifest['sha256'].pop('bere_overlay')
                (t / 'BLAZE_RECOVERY_VAULT.json').write_text(_json.dumps(manifest), encoding='utf-8')
                missing_sha = berp_mod.inspect_blaze_rec_vault(verify_hashes=True)
                self.assertFalse(missing_sha['hash_verified'])
                self.assertIsNotNone(missing_sha['tamper_error'])
                self.assertIn('eksik', missing_sha['tamper_error'])
            finally:
                berp_mod.subprocess.check_output = orig_co
                berp_mod.os.path.exists = orig_exists

        # 5. Functional unit tests for unprivileged blazeos-update-notifier
        notifier_path = OVERLAY / 'usr/libexec/blazeos-update-notifier'
        notif = _load_script_module('blazeos_update_notifier_mod', notifier_path)

        # HTTPS enforcement
        self.assertEqual(
            notif.validate_manifest_url('https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo/channel.json'),
            'https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo/channel.json',
        )
        with self.assertRaises(ValueError):
            notif.validate_manifest_url('http://darkmorpheus-pc.github.io/repo/channel.json')
        with self.assertRaises(ValueError):
            notif.validate_manifest_url('file:///etc/passwd')
        self.assertEqual(
            notif.validate_manifest_url('http://127.0.0.1:8080/channel.json', allow_local_test_url=True),
            'http://127.0.0.1:8080/channel.json',
        )

        # EVR comparisons
        self.assertLess(notif.compare_evr('5.05-1.blaze', '5.05.1-2.blaze'), 0)
        self.assertLess(notif.compare_evr('5.05.1-1.blaze', '5.05.1-2.blaze'), 0)
        self.assertLess(notif.compare_evr('0.3.1-2.blaze', '0.3.1-3.blaze'), 0)
        self.assertEqual(notif.compare_evr('1.0.0-2.blaze', '1.0.0-2.blaze'), 0)
        self.assertLess(notif.compare_evr('5.06~rc1-1.blaze', '5.06-1.blaze'), 0)

        # Evaluate 5.05 -> 5.05.1-2 upgrades + missing new core packages + dedup state 0600
        ev = notif.evaluate_updates(
            {
                'series': '5.05.1',
                'core_packages': ['blaze-release', 'blaze-akrep', 'solarui-config', 'blaze-scap-compat'],
                'packages': {
                    'blaze-release': '5.05.1-2.blaze',
                    'solarui': '5.05.1-2.blaze',
                    'blaze-akrep': '1.0.0-2.blaze',
                    'solarui-config': '5.05.1-2.blaze',
                    'blaze-scap-compat': '5.05.1-1.blaze',
                },
                'upgrade_target': None,
            },
            installed={'blaze-release': '5.05-3.blaze', 'solarui': '5.05-1.blaze'},
            current_releasever='45',
        )
        self.assertTrue(ev['has_updates'])
        self.assertEqual({u['name'] for u in ev['upgrades']}, {'blaze-release', 'solarui'})
        self.assertEqual({m['name'] for m in ev['missing_core']}, {'blaze-akrep', 'solarui-config', 'blaze-scap-compat'})

        with tempfile.TemporaryDirectory() as tmp:
            st_file = Path(tmp) / 'blazeos' / 'last-notified-update.json'
            notif.save_last_fingerprint(st_file, ev['fingerprint'], 'test')
            self.assertEqual(os.stat(st_file).st_mode & 0o777, 0o600)
            self.assertEqual(notif.load_last_fingerprint(st_file), ev['fingerprint'])

        # 6. GitHub workflow and blaze-release upgrade pull-in invariants
        wf = (ROOT / '.github/workflows/release-repo.yml').read_text(encoding='utf-8')
        for marker in ('packaging/packages.json', 'blaze-firehub', 'digests signatures OK', '%{OPENPGP:pgpsig}', 'publish-repo.sh'):
            self.assertIn(marker, wf)

        rel_spec = (ROOT / 'packaging/specs/blaze-release.spec').read_text(encoding='utf-8')
        for rec in ('Recommends:     blaze-akrep', 'Recommends:     solarui-config', 'Recommends:     blaze-scap-compat'):
            self.assertIn(rec, rel_spec)

        rec_spec = (ROOT / 'packaging/specs/blaze-recovery.spec').read_text(encoding='utf-8')
        self.assertIn('%posttrans', rec_spec)
        self.assertIn('blazeos-bere-vault-refresh.service', rec_spec)

        off_sh = (OVERLAY / 'usr/libexec/blazeos-offline-update').read_text(encoding='utf-8')
        self.assertIn('bere-vault-needs-refresh', off_sh)
        self.assertIn('--update-bere', off_sh)

    def test_ventoy_initrd_and_live_nvidia_compatibility(self):
        patch_sh = (ROOT / 'scripts/patch_f45_initrd.sh').read_text(encoding='utf-8')
        self.assertRegex(patch_sh, r'BASE_DISTRO=.*Fedora Linux 45')
        self.assertIn('../../../var/lib/dracut/hooks usr/lib/dracut/hooks', patch_sh)
        self.assertIn('var/lib/dracut/hooks/initqueue/timeout', patch_sh)
        self.assertIn('plymouth quit', (patch_sh.split('00-blaze-death-screen.sh')[1]))
        self.assertIn('99-blaze-ventoy-compat.rules', patch_sh)
        self.assertIn('cancel_wait_for_dev /dev/ventoy', patch_sh)
        self.assertIn('blkid -s TYPE -o value', patch_sh)
        self.assertIn('os.path.getsize(path) % 4', patch_sh)

        usb_quirks = (OVERLAY / 'usr/lib/modprobe.d/blazeos-usb-quirks.conf').read_text(encoding='utf-8')
        self.assertIn('346d:5678:u', usb_quirks)
        self.assertIn('152d:0578:u', usb_quirks)

        nvidia_svc = (OVERLAY / 'etc/systemd/system/blazeos-nvidia-firstboot.service').read_text(encoding='utf-8')
        self.assertIn('ConditionKernelCommandLine=!rd.live.image', nvidia_svc)

    def test_portable_x86_64_shells_and_gamezone_safety_focus_and_shell_restore(self):
        import re
        # 1. Verify noctalia, cliphist, Caelestia plugins & bundled libraries have zero unconditional VEX/BMI2 instructions in .init / startup and no x86-64-v3 ISA needed ELF property
        for rel in (
            'usr/bin/noctalia',
            'usr/bin/cliphist',
            'usr/bin/seatd',
            'usr/lib64/libtomlplusplus.so.3.4.0',
            'usr/lib64/libical.so.4.0.5',
            'usr/lib64/libqalculate.so.23.3.13',
            'usr/lib64/quickshell/libQt6Core.so.6.11.2',
            'usr/lib64/quickshell/libcava.so.1.0.0',
            'usr/lib64/quickshell/qml/M3Shapes/libm3shapes.so',
        ):
            bin_path = OVERLAY / rel
            self.assertTrue(bin_path.exists(), f'Missing binary {bin_path}')
            notes = subprocess.check_output(
                ['readelf', '-n', str(bin_path)],
                text=True,
                stderr=subprocess.DEVNULL,
            )
            self.assertNotIn('x86 ISA needed: x86-64-baseline, x86-64-v2, x86-64-v3', notes, f'{rel} still carries x86-64-v3 ISA needed ELF note!')
            out = subprocess.check_output(
                ['sh', '-c', f'objdump -d "{bin_path}" | head -n 1500'],
                text=True,
                stderr=subprocess.DEVNULL,
            )
            vex_hits = re.findall(r'\b(vzeroupper|vmovdqa|vmovdqu|vpxor|shrx|shlx|sarx|rorx|pdep|pext)\b', out)
            self.assertEqual(vex_hits, [], f'{rel} still contains x86-64-v3 VEX/BMI2 instructions in startup code: {vex_hits[:5]}')

        # 2. Verify quickshell wrapper & NoctaliaProvider software-GL fallback
        qs_sh = (OVERLAY / 'usr/bin/quickshell').read_text(encoding='utf-8')
        self.assertIn('QSG_RENDER_LOOP', qs_sh)
        self.assertNotIn('\nexport QSG_RENDER_LOOP=threaded\n', qs_sh)
        noct_rs = (ROOT / 'solarui/crates/solar-shell/src/providers/noctalia.rs').read_text(encoding='utf-8')
        self.assertIn('LIBGL_ALWAYS_SOFTWARE', noct_rs)
        self.assertIn('llvmpipe', noct_rs)

        # 3. Verify GameZone 18+ filter (stock OFF), dynamic rotation, browser focus, and Super+Q shell restore
        gz_live = (ROOT / 'solarui/crates/solar-shell/src/gamezone_live.rs').read_text(encoding='utf-8')
        self.assertIn('pub fn is_adult_or_nsfw_game(', gz_live)
        self.assertIn('pub fn is_steam_appdetails_adult(', gz_live)
        self.assertIn('AdultFiltered {', gz_live)
        self.assertIn('featuredcategories', gz_live)

        gz_gui = (ROOT / 'solarui/crates/solar-shell/src/gamezone_gui.rs').read_text(encoding='utf-8')
        self.assertIn('pub fn is_adult_content_allowed() -> bool', gz_gui)
        self.assertIn('pub fn set_adult_content_allowed(allow: bool)', gz_gui)
        self.assertIn('18 yaşından büyüğüm: kapalı', gz_gui)
        self.assertIn('18 yaşından büyüğüm: açık (+18 göster)', gz_gui)
        self.assertIn('Masaüstüne dön', gz_gui)
        self.assertIn('REBUILDING_FOR_LANG', gz_gui)
        self.assertIn('focus_external_window_over_gamezone', gz_gui)

        # 4. Verify blaze-gamezone-browser and niri.kdl window-rule prevent snapping back to fullscreen GameZone
        gz_browser = (OVERLAY / 'usr/bin/blaze-gamezone-browser').read_text(encoding='utf-8')
        self.assertNotIn('self.maximize()', gz_browser)
        self.assertIn('focus_browser_in_niri', gz_browser)
        for niri_rel in (
            OVERLAY / 'etc/solarui/niri.kdl',
            OVERLAY / 'etc/skel/.config/solarui/niri.kdl',
            OVERLAY / 'etc/skel/.config/niri/config.kdl',
            OVERLAY / 'usr/share/solarui/niri.kdl',
            ROOT / 'solarui/data/niri.kdl',
        ):
            kdl = niri_rel.read_text(encoding='utf-8')
            self.assertIn('org\\.blazeos\\.gamezone\\.browser|blaze-gamezone-browser', kdl)
            self.assertIn('open-focused true', kdl)

    def test_gate1_transactional_grub_efi_repair(self):
        mod = _load_script_module('berp_gui_g1', OVERLAY / 'usr/bin/berp-recovery-gui')

        with tempfile.TemporaryDirectory() as tmp:
            troot = Path(tmp)
            esp = troot / 'boot/efi'
            efi_fedora = esp / 'EFI/fedora'
            efi_boot = esp / 'EFI/BOOT'
            bls = troot / 'boot/loader/entries'
            grub2 = troot / 'boot/grub2'
            for d in (efi_fedora, efi_boot, bls, grub2, troot / 'etc'):
                d.mkdir(parents=True, exist_ok=True)

            (efi_fedora / 'shimx64.efi').write_bytes(b'SHIM_ORIG')
            (efi_fedora / 'grubx64.efi').write_bytes(b'GRUB_ORIG')
            (efi_boot / 'BOOTX64.EFI').write_bytes(b'BOOTX64_ORIG')
            (troot / 'boot/vmlinuz-7.2.11-300.fc45.x86_64').write_bytes(b'VMLINUZ')
            (troot / 'boot/initramfs-7.2.11-300.fc45.x86_64.img').write_bytes(b'INITRD')
            (troot / 'etc/machine-id').write_text('abc123machid\n', encoding='utf-8')
            (efi_fedora / 'grub.cfg').write_text('ORIG_STUB\n', encoding='utf-8')
            (grub2 / 'grub.cfg').write_text('ORIG_GRUB_CFG\n', encoding='utf-8')

            # 1. Verify samefile detection skips identical source/dest cleanly without SameFileError
            tx_same = mod.FileRepairTransaction(backup_roots=[str(esp)])
            self.assertTrue(mod.is_same_target_file(str(efi_boot / 'BOOTX64.EFI'), str(efi_boot / 'BOOTX64.EFI')))
            self.assertEqual(
                tx_same.copy_file(str(efi_boot / 'BOOTX64.EFI'), str(efi_boot / 'BOOTX64.EFI')),
                'skipped_samefile',
            )
            tx_same.cleanup()

            # 2. Verify multi-file rollback restores ALL EFI + BLS + GRUB files if late stage fails
            tx_rb = mod.FileRepairTransaction(backup_roots=[str(esp), str(troot / 'boot')])
            tx_rb.write_text(str(efi_boot / 'BOOTX64.EFI'), 'MODIFIED_EFI')
            tx_rb.write_text(str(bls / 'abc123machid-7.2.11.conf'), 'NEW_BLS_ENTRY\n')
            tx_rb.write_text(str(grub2 / 'grub.cfg'), 'NEW_GRUB_CFG\n')
            self.assertEqual((efi_boot / 'BOOTX64.EFI').read_text(encoding='utf-8'), 'MODIFIED_EFI')
            self.assertTrue((bls / 'abc123machid-7.2.11.conf').exists())
            errs = tx_rb.rollback()
            self.assertEqual(errs, [])
            self.assertEqual((efi_boot / 'BOOTX64.EFI').read_bytes(), b'BOOTX64_ORIG')
            self.assertFalse((bls / 'abc123machid-7.2.11.conf').exists())
            self.assertEqual((grub2 / 'grub.cfg').read_text(encoding='utf-8'), 'ORIG_GRUB_CFG\n')

            # 3. Verify _repair_efi_binaries when source == destination path
            tx_efi = mod.FileRepairTransaction(backup_roots=[str(esp)])
            try:
                log_efi = mod._repair_efi_binaries(tx_efi, str(esp))
                self.assertIn('skipped_samefile', log_efi)
                self.assertEqual((efi_boot / 'BOOTX64.EFI').read_bytes(), b'BOOTX64_ORIG')
            finally:
                tx_efi.cleanup()

    def test_gate2_blaze_setup_locked_and_pam_autologin(self):
        checked_paths = [
            OVERLAY / 'usr/bin/blazeos-postinstall',
            OVERLAY / 'usr/lib64/python3.15/site-packages/pyanaconda/modules/boss/installation.py',
            OVERLAY / 'usr/bin/berp-recovery-gui',
            ROOT / 'build_f45_final.sh',
            ROOT / 'build_f45_offline.sh',
        ]
        for p in checked_paths:
            txt = p.read_text(encoding='utf-8')
            self.assertNotIn('blaze-setup::', txt, f'Found unlocked empty blaze-setup shadow entry in {p}')
            self.assertIn('blaze-setup:!*:20726::::::', txt, f'Missing locked blaze-setup shadow entry in {p}')

        build_final = (ROOT / 'build_f45_final.sh').read_text(encoding='utf-8')
        self.assertIn('($2 == "" || $2 == "::")', build_final)

        pam_autologin = (OVERLAY / 'etc/pam.d/sddm-autologin').read_text(encoding='utf-8')
        self.assertIn('pam_permit.so', pam_autologin)
        self.assertIn('pam_succeed_if.so user in blaze-setup:liveuser', pam_autologin)
        self.assertIn('pam_selinux.so close', pam_autologin)
        self.assertIn('pam_selinux.so open', pam_autologin)

        setup_backend = (OVERLAY / 'usr/bin/blaze-setup').read_text(encoding='utf-8')
        self.assertIn(
            'if not isinstance(password, str) or not password or len(password) > 256 or any(ch in password for ch in ("\\n", "\\r", "\\x00")):',
            setup_backend,
        )
        self.assertIn('Geçersiz veya boş parola', setup_backend)
        self.assertIn('"--no-block"', setup_backend)
        self.assertNotIn('"--on-active=2s"', setup_backend)

    def test_gate3_ownership_manifest_and_scap_compat(self):
        # 1. Verify 100% overlay ownership manifest coverage
        chk = subprocess.run(
            ['python3', str(ROOT / 'packaging/check_ownership.py')],
            capture_output=True, text=True, timeout=90,
        )
        self.assertEqual(chk.returncode, 0, chk.stdout + chk.stderr)

        # 2. Verify canonical identity contract (BLAZE_BASE_ID/VERSION_ID, no PLATFORM_ID)
        for rel in ('etc/os-release', 'usr/lib/os-release', 'usr/share/blazeos/identity/os-release'):
            osr = (OVERLAY / rel).read_text(encoding='utf-8')
            self.assertIn('ID=blazeos', osr)
            self.assertIn('ID_LIKE=fedora', osr)
            self.assertIn('BLAZE_BASE_ID=fedora', osr)
            self.assertIn('BLAZE_BASE_VERSION_ID=45', osr)
            self.assertIn('PRETTY_NAME="Blaze SolarEvolution 5.16.0"', osr)
            self.assertNotIn('PLATFORM_ID=', osr)

        # 3. Verify CI .grype.yaml exists cleanly scoped
        grype_cfg = (ROOT / '.grype.yaml').read_text(encoding='utf-8')
        self.assertIn('distro: "fedora:45"', grype_cfg)

        # 4. Verify blazeos-scap-adapt cleanly injects BlazeOS CPE/OVAL without touching rule platforms
        from importlib.machinery import SourceFileLoader
        import importlib.util, xml.etree.ElementTree as ET
        loader = SourceFileLoader('scap_adapt', str(OVERLAY / 'usr/bin/blazeos-scap-adapt'))
        spec = importlib.util.spec_from_loader('scap_adapt', loader)
        mod = importlib.util.module_from_spec(spec)
        loader.exec_module(mod)

        sample_ds = '''<?xml version="1.0" encoding="UTF-8"?>
<ds:data-stream-collection xmlns:ds="http://scap.nist.gov/schema/scap/source/1.2"
  xmlns:cpe="http://cpe.mitre.org/dictionary/2.0"
  xmlns:xccdf="http://checklists.nist.gov/xccdf/1.2"
  xmlns:oval="http://oval.mitre.org/XMLSchema/oval-definitions-5"
  xmlns:ind="http://oval.mitre.org/XMLSchema/oval-definitions-5#independent"
  xmlns:lin="http://oval.mitre.org/XMLSchema/oval-definitions-5#linux">
  <ds:component id="scap_org.open-scap_comp_ssg-fedora-cpe-dictionary.xml" timestamp="2026-01-01T00:00:00">
    <cpe:cpe-list>
      <cpe:cpe-item name="cpe:/o:fedoraproject:fedora:45"><cpe:title xml:lang="en-us">Fedora 45</cpe:title></cpe:cpe-item>
    </cpe:cpe-list>
  </ds:component>
  <ds:component id="scap_org.open-scap_comp_ssg-fedora-xccdf.xml" timestamp="2026-01-01T00:00:00">
    <xccdf:Benchmark id="xccdf_org.ssgproject.content_benchmark_FEDORA">
      <xccdf:platform idref="cpe:/o:fedoraproject:fedora:45"/>
      <xccdf:Rule id="xccdf_org.ssgproject.content_rule_example"><xccdf:platform idref="#grub2"/></xccdf:Rule>
    </xccdf:Benchmark>
  </ds:component>
  <ds:component id="scap_org.open-scap_comp_ssg-fedora-cpe-oval.xml" timestamp="2026-01-01T00:00:00">
    <oval:oval_definitions>
      <oval:definitions>
        <oval:definition id="oval:ssg-installed_OS_is_part_of_Unix_family:def:1" version="1" class="inventory"><oval:metadata><oval:title>Unix</oval:title></oval:metadata><oval:criteria/></oval:definition>
      </oval:definitions>
      <oval:tests>
        <lin:rpminfo_test id="oval:ssg-test_fedora_release_rpm:tst:1" version="1" check="all" comment="fedora-release"><lin:object object_ref="oval:ssg-object_fedora_release_rpm:obj:1"/></lin:rpminfo_test>
      </oval:tests>
      <oval:objects>
        <lin:rpminfo_object id="oval:ssg-object_fedora_release_rpm:obj:1" version="1"><lin:name>fedora-release</lin:name></lin:rpminfo_object>
      </oval:objects>
    </oval:oval_definitions>
  </ds:component>
</ds:data-stream-collection>'''
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / 'ssg-fedora-ds.xml'
            dst = Path(tmp) / 'ssg-blazeos-fedora45-ds.xml'
            src.write_text(sample_ds, encoding='utf-8')
            mod.adapt_fedora_datastream(src, dst)
            out_txt = dst.read_text(encoding='utf-8')
            self.assertIn('cpe:/o:blazeos:solarevolution:5.05.1', out_txt)
            self.assertIn('cpe:/o:fedoraproject:fedora:45', out_txt)
            self.assertIn('oval:blazeos-installed_OS_is_solarevolution_fedora45:def:1', out_txt)
            self.assertIn('^BLAZE_BASE_ID=fedora$', out_txt)
            self.assertIn('^BLAZE_BASE_VERSION_ID=45$', out_txt)
            self.assertIn('#grub2', out_txt)


    def test_gate4_audit_log_gshadow_sync_and_initrd_blockdev(self):
        import importlib.machinery
        import importlib.util
        import json as _json
        import stat as _stat
        import tempfile
        from unittest import mock

        gui_path = str(OVERLAY / 'usr/bin/berp-recovery-gui')
        loader = importlib.machinery.SourceFileLoader('berp_recovery_gui_gate4', gui_path)
        spec = importlib.util.spec_from_loader('berp_recovery_gui_gate4', loader)
        mod = importlib.util.module_from_spec(spec)
        loader.exec_module(mod)

        # 1. Persistent structured audit log with secret redaction + dual-target write + 0600 perms
        with tempfile.TemporaryDirectory() as tmp:
            t = Path(tmp)
            rt_log = t / 'runtime/var/log/bere-recovery.log'
            target_root = t / 'target_root'
            (target_root / 'var/log').mkdir(parents=True)
            with mock.patch.dict(
                os.environ,
                {
                    'BLAZE_BERE_AUDIT_LOG': str(rt_log),
                    'BLAZE_BERE_TARGET_ROOT': str(target_root),
                },
                clear=False,
            ):
                mod.append_recovery_audit_event(
                    action='auth_unlock',
                    outcome='denied',
                    target='session',
                    details={'password': 'UltraSecretPassword!', 'reason': 'bad_pw'},
                    actor='unauthenticated',
                    client_ip='127.0.0.1',
                )
                mod.append_recovery_audit_event(
                    action='boot_repair',
                    outcome='ok',
                    target='grub',
                    details={'token': 'SecretTok99', 'command': 'grub2-mkconfig --password=LeakMe'},
                    actor='adminuser',
                    client_ip='127.0.0.1',
                )
                events, paths = mod.read_recovery_audit_events(limit=10)
                self.assertEqual(len(events), 2)
                self.assertEqual([e['action'] for e in events], ['auth_unlock', 'boot_repair'])
                self.assertEqual(events[0]['outcome'], 'denied')
                self.assertEqual(events[1]['outcome'], 'ok')

                # Verify locked API call records an audit event via handle_api
                handler = mod.RecoveryAPIHandler.__new__(mod.RecoveryAPIHandler)
                handler.client_address = ('127.0.0.1', 54321)
                with (
                    mock.patch.object(mod, 'get_target_admin_hashes', return_value=([], True, ['adminuser'])),
                    mock.patch.dict(mod._AUTH_STATE, {'unlocked': False, 'unlocked_user': ''}),
                ):
                    res = handler.handle_api('boot_repair', {'target': 'grub', 'password': 'NeverLogThisPassword'})
                    self.assertEqual(res['status'], 'locked')

                with (
                    mock.patch.object(mod, 'get_target_admin_hashes', return_value=([], False, ['adminuser'])),
                    mock.patch.object(mod, 'resolve_target_context', return_value=(str(target_root), True, '/dev/vda4', '@', 'btrfs', False)),
                ):
                    res_list = handler.handle_api('audit_log', {'limit': 10})
                    self.assertEqual(res_list['status'], 'ok')
                    self.assertEqual(res_list['count'], 3)
                    self.assertEqual(res_list['events'][-1]['action'], 'boot_repair')
                    self.assertEqual(res_list['events'][-1]['outcome'], 'locked')

            mirror_log = target_root / 'var/log/bere-recovery.log'
            for log_p in (rt_log, mirror_log):
                self.assertTrue(log_p.is_file(), f'Missing audit log: {log_p}')
                self.assertEqual(_stat.S_IMODE(log_p.stat().st_mode), 0o600)
                raw = log_p.read_text(encoding='utf-8')
                self.assertNotIn('UltraSecretPassword!', raw)
                self.assertNotIn('SecretTok99', raw)
                self.assertNotIn('LeakMe', raw)
                self.assertNotIn('NeverLogThisPassword', raw)
                self.assertIn('[REDACTED]', raw)
                parsed = [_json.loads(ln) for ln in raw.splitlines() if ln.strip()]
                self.assertEqual(len(parsed), 3)

        # 2. /etc/group and /etc/gshadow synchronized helper (grpck -r parity)
        inst_py = (
            OVERLAY / 'usr/lib64/python3.15/site-packages/pyanaconda/modules/boss/installation.py'
        ).read_text(encoding='utf-8')
        self.assertIn('_sync_gshadow_with_groups', inst_py)
        post_sh = (OVERLAY / 'usr/bin/blazeos-postinstall').read_text(encoding='utf-8')
        self.assertIn('AUTH-9216', post_sh)
        self.assertIn('/etc/gshadow', post_sh)

        with tempfile.TemporaryDirectory() as tmp:
            t = Path(tmp)
            etc = t / 'etc'
            etc.mkdir()
            (etc / 'group').write_text(
                'root:x:0:\nwheel:x:10:alice\nvideo:x:39:\naudio:x:63:\ninput:x:104:\nrender:x:105:\nextragrp:x:999:alice\n',
                encoding='utf-8',
            )
            gshadow_p = etc / 'gshadow'
            gshadow_p.write_text(
                'root::: \nwheel:!::\nvideo:!::\naudio:!::\ninput:!::\n'.replace(' ', ''),
                encoding='utf-8',
            )
            os.chmod(gshadow_p, 0o400)

            # Emulate installation.py _add_user_to_groups logic directly without importing pyanaconda
            ns = {}
            class DummyLog:
                def warning(self, *args, **kwargs):
                    pass
            def join_paths(a, b):
                return str(Path(a) / b)
            # Parse _sync_gshadow_with_groups and _add_user_to_groups cleanly via ast
            import ast
            tree = ast.parse(inst_py)
            fn_src = []
            for node in ast.walk(tree):
                if isinstance(node, ast.FunctionDef) and node.name in ('_sync_gshadow_with_groups', '_add_user_to_groups'):
                    fn_src.append(ast.get_source_segment(inst_py, node).lstrip())
            # Dedent class methods to module functions
            import textwrap
            src_block = '\n\n'.join(textwrap.dedent('    ' + s) for s in fn_src)
            helper_globals = {'os': os, 'join_paths': join_paths, 'log': DummyLog()}
            exec(src_block, helper_globals)

            class FakeTask:
                _sysroot = str(t)
            FakeTask._sync_gshadow_with_groups = helper_globals['_sync_gshadow_with_groups']
            FakeTask._add_user_to_groups = helper_globals['_add_user_to_groups']
            FakeTask()._add_user_to_groups('bob', ['wheel', 'video', 'audio', 'input', 'render'])

            self.assertEqual(_stat.S_IMODE(gshadow_p.stat().st_mode), 0o400)
            os.chmod(gshadow_p, 0o600)
            grp_map = {
                ln.split(':')[0]: ln.strip().split(':')[3]
                for ln in (etc / 'group').read_text(encoding='utf-8').splitlines() if ln
            }
            gsh_map = {
                ln.split(':')[0]: ln.strip().split(':')[3]
                for ln in gshadow_p.read_text(encoding='utf-8').splitlines() if ln
            }
            self.assertEqual(grp_map, gsh_map)
            for req_g in ('wheel', 'video', 'audio', 'input', 'render'):
                self.assertIn('bob', grp_map[req_g].split(','))

        # 3. Initrd blockdev callout & RO=1 udev rule
        mod_setup = (
            OVERLAY / 'usr/lib/dracut/modules.d/99blaze-bere/module-setup.sh'
        ).read_text(encoding='utf-8')
        self.assertIn('blockdev', mod_setup)
        self.assertIn('/sbin/blockdev', mod_setup)

        patch_sh = (ROOT / 'scripts/patch_f45_initrd.sh').read_text(encoding='utf-8')
        self.assertIn('blockdev', patch_sh)
        self.assertIn('sbin/blockdev', patch_sh)

        vault_rule = (OVERLAY / 'etc/udev/rules.d/99-blaze-recovery-vault.rules').read_text(encoding='utf-8')
        self.assertIn('ENV{ID_FS_LABEL}=="BLAZE_REC"', vault_rule)
        self.assertIn('/sbin/blockdev --setro $devnode', vault_rule)


    def test_gate45_akrep_readonly_contract_and_specs(self):
        cargo_toml = (ROOT / 'solarui/Cargo.toml').read_text(encoding='utf-8')
        for member in (
            'blaze-sentinel-core',
            'blaze-akrep-common',
            'blaze-akrep-privd',
            'blaze-akrep-daemon',
            'blaze-akrep-ui',
        ):
            self.assertIn(member, cargo_toml)

        daemon_cargo = (ROOT / 'solarui/crates/blaze-akrep-daemon/Cargo.toml').read_text(encoding='utf-8')
        privd_cargo = (ROOT / 'solarui/crates/blaze-akrep-privd/Cargo.toml').read_text(encoding='utf-8')
        for forbidden_gui in ('gtk4', 'gdk4', 'libadwaita'):
            self.assertNotIn(forbidden_gui, daemon_cargo)
            self.assertNotIn(forbidden_gui, privd_cargo)

        dbus_src = (ROOT / 'solarui/crates/blaze-akrep-daemon/src/dbus.rs').read_text(encoding='utf-8')
        for ro_fn in ('fn get_version', 'fn get_capabilities', 'fn get_snapshot', 'fn get_findings', 'fn get_section_detail'):
            self.assertIn(ro_fn, dbus_src)
        for forbidden_mutator in (
            'fn set_',
            'fn toggle_',
            'fn apply_',
            'fn execute',
            'fn run_shell',
            'fn write_',
            'fn create_plan',
            'fn commit_plan',
        ):
            self.assertNotIn(forbidden_mutator, dbus_src)

        priv_dbus_src = (ROOT / 'solarui/crates/blaze-akrep-privd/src/dbus.rs').read_text(encoding='utf-8')
        for priv_fn in (
            'fn create_plan',
            'fn commit_plan',
            'fn rollback_transaction',
            'fn get_history',
            'fn diagnose_selinux',
            'fn inspect_firewall',
            'fn list_profiles',
            'fn preview_profile',
        ):
            self.assertIn(priv_fn, priv_dbus_src)

        ui_src = (ROOT / 'solarui/crates/blaze-akrep-ui/src/main.rs').read_text(encoding='utf-8')
        self.assertIn('spawn_local', ui_src)
        self.assertIn('present_plan_preview_dialog', ui_src)
        ui_dbus = (ROOT / 'solarui/crates/blaze-akrep-ui/src/dbus_client.rs').read_text(encoding='utf-8')
        self.assertIn('async_channel', ui_dbus)
        self.assertIn('AKREP_BUS_NAME', ui_dbus)
        self.assertIn('AKREP_PRIV_BUS_NAME', ui_dbus)

        nav_src = (ROOT / 'solarui/crates/blaze-akrep-ui/src/components/nav_rail.rs').read_text(encoding='utf-8')
        for page_id in (
            '"overview"',
            '"threat_protection"',
            '"system_protection"',
            '"firewall"',
            '"applications"',
            '"device_security"',
            '"privacy"',
            '"profiles"',
            '"history"',
            '"settings"',
        ):
            self.assertIn(page_id, nav_src)

        self.assertTrue((OVERLAY / 'usr/lib/sysusers.d/blaze-akrep.conf').is_file())
        tmpfiles_cfg = (OVERLAY / 'usr/lib/tmpfiles.d/blaze-akrep.conf').read_text(encoding='utf-8')
        self.assertIn('d /var/lib/akrep 0700 root root -', tmpfiles_cfg)
        self.assertIn('d /var/cache/akrep 0755 root root -', tmpfiles_cfg)
        svc = (OVERLAY / 'usr/lib/systemd/system/akrepd.service').read_text(encoding='utf-8')
        self.assertIn('User=akrep', svc)
        self.assertIn('BusName=tr.com.blazeos.Akrep1', svc)
        priv_svc = (OVERLAY / 'usr/lib/systemd/system/akrep-privd.service').read_text(encoding='utf-8')
        self.assertIn('BusName=tr.com.blazeos.Akrep1.Privileged', priv_svc)
        self.assertIn('--idle-timeout-secs 60', priv_svc)
        self.assertTrue((OVERLAY / 'usr/lib/systemd/system-preset/90-blaze-akrep.preset').is_file())

        dbus_pol = (OVERLAY / 'usr/share/dbus-1/system.d/tr.com.blazeos.Akrep1.conf').read_text(encoding='utf-8')
        self.assertIn('<deny own="tr.com.blazeos.Akrep1"/>', dbus_pol)
        self.assertIn('<allow own="tr.com.blazeos.Akrep1"/>', dbus_pol)
        priv_dbus_pol = (OVERLAY / 'usr/share/dbus-1/system.d/tr.com.blazeos.Akrep1.Privileged.conf').read_text(encoding='utf-8')
        self.assertIn('<deny own="tr.com.blazeos.Akrep1.Privileged"/>', priv_dbus_pol)
        self.assertIn('<allow own="tr.com.blazeos.Akrep1.Privileged"/>', priv_dbus_pol)

        polkit_pol = (OVERLAY / 'usr/share/polkit-1/actions/tr.com.blazeos.Akrep1.policy').read_text(encoding='utf-8')
        self.assertIn('auth_admin_keep', polkit_pol)
        for pk_act in (
            'tr.com.blazeos.Akrep1.selinux.diagnose',
            'tr.com.blazeos.Akrep1.selinux.manage',
            'tr.com.blazeos.Akrep1.firewall.manage',
            'tr.com.blazeos.Akrep1.flatpak.system-manage',
            'tr.com.blazeos.Akrep1.quarantine.manage',
            'tr.com.blazeos.Akrep1.profile.apply',
            'tr.com.blazeos.Akrep1.packages.install-optional',
            'tr.com.blazeos.Akrep1.system.compat-manage',
        ):
            self.assertIn(pk_act, polkit_pol)

        sentinel_models = (ROOT / 'solarui/crates/blaze-sentinel-core/src/models.rs').read_text(encoding='utf-8')
        for snap_field in ('pub active_overrides:', 'pub system_compat:', 'pub driver_mok:'):
            self.assertIn(snap_field, sentinel_models)

        common_models = (ROOT / 'solarui/crates/blaze-akrep-common/src/models.rs').read_text(encoding='utf-8')
        sel_desired_block = common_models.split('pub enum SelinuxDesiredMode', 1)[1].split('}', 1)[0]
        self.assertIn('Enforcing', sel_desired_block)
        self.assertIn('Permissive', sel_desired_block)
        self.assertNotIn('Disabled', sel_desired_block)
        common_domain = (ROOT / 'solarui/crates/blaze-akrep-common/src/domain_types.rs').read_text(encoding='utf-8')
        self.assertIn('"selinux=disabled"', common_domain)
        priv_main = (ROOT / 'solarui/crates/blaze-akrep-privd/src/main.rs').read_text(encoding='utf-8')
        self.assertIn('"--revert-override"', priv_main)

        desktop = (OVERLAY / 'usr/share/applications/tr.com.blazeos.Akrep.desktop').read_text(encoding='utf-8')
        self.assertIn('Exec=akrep-ui', desktop)

        control_src = (OVERLAY / 'usr/bin/blazeos-control').read_text(encoding='utf-8')
        self.assertIn('subprocess.Popen(["/usr/bin/akrep-ui"])', control_src)
        self.assertIn('Akrep Security Center', control_src)

        omnibar = (ROOT / 'solarui/crates/solar-shell/src/omnibar.rs').read_text(encoding='utf-8')
        self.assertIn('"akrep-ui"', omnibar)

        for prof_name in ('balanced.toml', 'developer.toml', 'gaming.toml', 'public-network.toml'):
            prof_p = OVERLAY / 'usr/share/akrep/profiles' / prof_name
            self.assertTrue(prof_p.is_file(), f'Missing Akrep TOML profile: {prof_p}')
            self.assertIn('selinux_required = true', prof_p.read_text(encoding='utf-8'))

        for bin_name in ('akrepd', 'akrep-privd', 'akrep-ui'):
            bin_p = OVERLAY / 'usr/bin' / bin_name
            self.assertTrue(os.access(bin_p, os.X_OK), f'Missing executable {bin_p}')
            ver_res = subprocess.run([str(bin_p), '--version'], capture_output=True, text=True, timeout=10)
            self.assertEqual(ver_res.returncode, 0, ver_res.stderr)
            self.assertIn(f'{bin_name} 1.0.0', ver_res.stdout)

        priv_help = subprocess.run(
            [str(OVERLAY / 'usr/bin/akrep-privd'), '--help'],
            capture_output=True, text=True, timeout=10,
        )
        self.assertEqual(priv_help.returncode, 0, priv_help.stderr)
        self.assertIn('--revert-override', priv_help.stdout)

        smoke_res = subprocess.run(
            [str(OVERLAY / 'usr/bin/akrep-ui'), '--smoke-test'],
            capture_output=True, text=True, timeout=10,
        )
        self.assertEqual(smoke_res.returncode, 0, smoke_res.stderr)
        import json as _json
        smoke_json = _json.loads(smoke_res.stdout)
        self.assertEqual(smoke_json.get('version'), '1.0.0')
        self.assertEqual(smoke_json.get('nav_count'), 10)

        spec = (ROOT / 'packaging/specs/blaze-akrep.spec').read_text(encoding='utf-8')
        for sub in (
            'Version:        1.0.0',
            '%package daemon',
            '%package ui',
            'Suggests:       clamav, clamd, clamav-freshclam',
            'Requires:       gtk4',
            'systemd-tmpfiles --create /usr/lib/tmpfiles.d/blaze-akrep.conf',
            '%systemd_post akrepd.service',
            '/usr/bin/akrepd',
            '/usr/bin/akrep-privd',
            '/usr/share/akrep/profiles/balanced.toml',
            '/usr/share/akrep/profiles/public-network.toml',
        ):
            self.assertIn(sub, spec)

        pkgs_json = _json.loads((ROOT / 'packaging/packages.json').read_text(encoding='utf-8'))
        akrep_pkg = next(p for p in pkgs_json if p['name'] == 'blaze-akrep')
        self.assertEqual(akrep_pkg['ver'], '1.0.0')
        self.assertIn('/usr/bin/akrep-privd', akrep_pkg['files'])
        self.assertIn('/usr/share/akrep/profiles/public-network.toml', akrep_pkg['files'])

    def test_wallpaper_portal_fusermount_suid_and_async_settings_startup(self):
        """Native org.freedesktop.impl.portal.Wallpaper, portal/MIME/SUID fixes, and non-blocking solar-settings."""
        portal_bin = OVERLAY / 'usr/libexec/blazeos-wallpaper-portal'
        self.assertTrue(portal_bin.is_file() and os.access(portal_bin, os.X_OK))
        portal_dbus = (OVERLAY / 'usr/share/dbus-1/services/org.blazeos.WallpaperPortal.service').read_text(encoding='utf-8')
        self.assertIn('Name=org.blazeos.WallpaperPortal', portal_dbus)
        self.assertIn('Exec=/usr/libexec/blazeos-wallpaper-portal', portal_dbus)

        portal_desc = (OVERLAY / 'usr/share/xdg-desktop-portal/portals/blazeos.portal').read_text(encoding='utf-8')
        self.assertIn('DBusName=org.blazeos.WallpaperPortal', portal_desc)
        self.assertIn('org.freedesktop.impl.portal.Wallpaper', portal_desc)

        portals_conf = (OVERLAY / 'usr/share/xdg-desktop-portal/solarui-portals.conf').read_text(encoding='utf-8')
        self.assertIn('default=gtk;', portals_conf)
        self.assertIn('org.freedesktop.impl.portal.FileChooser=gtk;', portals_conf)
        self.assertIn('org.freedesktop.impl.portal.Wallpaper=blazeos;', portals_conf)

        # Functional test of blazeos-wallpaper-portal image validation & ephemeral staging
        import importlib.util as _ilu
        from importlib.machinery import SourceFileLoader as _SFL
        loader = _SFL('blazeos_wp_portal_test', str(portal_bin))
        spec = _ilu.spec_from_loader('blazeos_wp_portal_test', loader)
        mod = _ilu.module_from_spec(spec)
        loader.exec_module(mod)
        with tempfile.TemporaryDirectory() as td:
            png_p = Path(td) / 'sample.png'
            png_p.write_bytes(b'\x89PNG\r\n\x1a\n' + b'\x00' * 32)
            txt_p = Path(td) / 'evil.sh'
            txt_p.write_text('#!/bin/sh\necho hi\n', encoding='utf-8')
            self.assertEqual(mod.detect_image_extension(png_p.read_bytes()), '.png')
            self.assertIsNone(mod.detect_image_extension(txt_p.read_bytes()))
            self.assertIsNone(mod.resolve_and_stage_wallpaper(f'file://{txt_p}'))
            staged = mod.resolve_and_stage_wallpaper(f'file://{png_p}')
            self.assertIsNotNone(staged)
            self.assertTrue(Path(staged).is_file())
            if '/.local/share/blazeos/wallpapers/' in staged:
                Path(staged).unlink(missing_ok=True)

        # Global forced GDK_BACKEND must not poison portal/Nautilus dialogs
        sess_wrap = (OVERLAY / 'usr/bin/solar-session-wrapper').read_text(encoding='utf-8')
        self.assertNotIn('export GDK_BACKEND=', sess_wrap)
        sess_rs = (ROOT / 'solarui/crates/solar-session/src/main.rs').read_text(encoding='utf-8')
        self.assertNotIn('set_var("GDK_BACKEND"', sess_rs)
        self.assertIn('org.freedesktop.impl.portal.Wallpaper=blazeos;', sess_rs)

        # Nautilus default directory handler
        mimeapps = (OVERLAY / 'etc/xdg/mimeapps.list').read_text(encoding='utf-8')
        self.assertIn('inode/directory=org.gnome.Nautilus.desktop', mimeapps)

        # SUID fusermount3 + capability-only newuidmap/newgidmap in both ISO builder and blaze-release %posttrans
        build_sh = (ROOT / 'build_f45_final.sh').read_text(encoding='utf-8')
        self.assertIn('chmod 4755 "$ROOTFS/usr/bin/fusermount3"', build_sh)
        self.assertIn('chmod 0755 "$ROOTFS/usr/bin/newuidmap" "$ROOTFS/usr/bin/newgidmap"', build_sh)
        rel_spec = (ROOT / 'packaging/specs/blaze-release.spec').read_text(encoding='utf-8')
        self.assertIn('/usr/bin/fusermount3', rel_spec)
        self.assertIn('chmod 0755 /usr/bin/newuidmap', rel_spec)

        # solar-settings must not decode full-resolution wallpaper files synchronously before present()
        settings_rs = (ROOT / 'solarui/crates/solar-shell/src/settings_gui.rs').read_text(encoding='utf-8')
        self.assertNotIn('gtk4::Picture::for_filename(img_path)', settings_rs)
        self.assertIn('Pixbuf::from_file_at_scale', settings_rs)
        self.assertIn('wp-thumbs', settings_rs)

    def test_blazeai_gemini_38_migration_and_icon_theme_self_heal(self):
        """BlazeAI defaults to gemini-3.8-flash with 404 self-heal; GTK apps never strand on uninstalled Papirus-Dark."""
        cfg_rs = (ROOT / 'solarui/crates/solar-common/src/config.rs').read_text(encoding='utf-8')
        self.assertIn('BlazeAiProvider::Gemini => "gemini-3.8-flash"', cfg_rs)
        self.assertIn('"gemini-2.5-flash" | "gemini-2.0-flash"', cfg_rs)

        ai_rs = (ROOT / 'solarui/crates/solar-shell/src/blazeai.rs').read_text(encoding='utf-8')
        self.assertIn('"gemini-3.8-flash"', ai_rs)
        self.assertIn('extract_recommended_gemini_model', ai_rs)
        self.assertIn('probe_provider_models', ai_rs)
        self.assertIn('pick_preferred_live_model', ai_rs)

        omni_rs = (ROOT / 'solarui/crates/solar-shell/src/omnibar.rs').read_text(encoding='utf-8')
        self.assertIn('probe_provider_models', omni_rs)
        self.assertIn('format_model_chip_for_state', omni_rs)
        self.assertNotIn('curated_models_for_provider', omni_rs)
        self.assertIn('set_placeholder_text(Some("gemini-3.8-flash"))', omni_rs)

        # Icon theme guards across OOBE, We10X, SolarSession, SolarUI LivingFlow, Akrep UI, and blaze-release %posttrans
        setup_py = (OVERLAY / 'usr/bin/blaze-setup').read_text(encoding='utf-8')
        self.assertNotIn('gtk-icon-theme-name=Papirus-Dark', setup_py)
        self.assertNotIn("icon-theme='Papirus-Dark'", setup_py)

        we10x_rs = (ROOT / 'solarui/crates/solar-shell/src/we10x_profile.rs').read_text(encoding='utf-8')
        self.assertIn('default_installed_icon_theme', we10x_rs)

        sess_rs = (ROOT / 'solarui/crates/solar-session/src/main.rs').read_text(encoding='utf-8')
        self.assertIn('reconcile_gtk_icon_theme()', sess_rs)

        lf_rs = (ROOT / 'solarui/crates/solar-shell/src/living_flow.rs').read_text(encoding='utf-8')
        self.assertIn('set_gtk_icon_theme_name(Some("Adwaita"))', lf_rs)

        akrep_theme_rs = (ROOT / 'solarui/crates/blaze-akrep-ui/src/themes/solarui.rs').read_text(encoding='utf-8')
        self.assertIn('set_gtk_icon_theme_name(Some("Adwaita"))', akrep_theme_rs)

        rel_spec = (ROOT / 'packaging/specs/blaze-release.spec').read_text(encoding='utf-8')
        self.assertIn("blaze-config-migrate --scope system apply", rel_spec)
        migrate_sys = (ROOT / 'solarui/crates/blaze-config-migrate/src/steps_system.rs').read_text(encoding='utf-8')
        self.assertIn("etc/dconf/db/local.d/00-blaze-theme", migrate_sys)
        self.assertIn('Command::new("dconf").arg("update")', migrate_sys)

    def test_blazehouse_assumeyes_refresh_and_local_ai_hub_voice_brain_vision(self):
        """Faz 0-4: BlazeHouse repo_gpgcheck --assumeyes/--refresh, Local AI Hub, Brain, Safe Tools, Voice, Vision."""
        # Faz 0: blaze.repo fast metadata expiry + BlazeHouse --assumeyes / --refresh
        for repo_p in (ROOT / 'packaging/blaze.repo', OVERLAY / 'usr/share/dnf5/repos.d/blaze.repo'):
            self.assertIn('metadata_expire=15m', repo_p.read_text(encoding='utf-8'))
        bh_root = Path(os.environ.get('BLAZE_HOUSE_SRC') or (ROOT.parent / 'blaze-house/modern-ui'))
        if bh_root.is_dir():
            upd_rs = (bh_root / 'src-tauri/src/commands/updates.rs').read_text(encoding='utf-8')
            self.assertIn('--assumeyes', upd_rs)
            self.assertIn('--refresh', upd_rs)
            self.assertIn('blaze_channel_has_unseen_updates', upd_rs)
            bridge_ts = (bh_root / 'src/services/tauriBridge.ts').read_text(encoding='utf-8')
            self.assertRegex(
                bridge_ts,
                r"invoke<PackageUpdate\[\]>\(\s*'check_system_updates'\s*,\s*\{\s*distro\s*,\s*force\s*,\s*cacheOnly:\s*false\s*,?\s*\}\s*\)",
            )

        # Faz 1-4: Local AI Hub, Brain Store, Safe Agent Tools, Turkish Voice & Explicit Vision modules
        local_rs = (ROOT / 'solarui/crates/solar-shell/src/local_ai.rs').read_text(encoding='utf-8')
        for sym in ('LOCAL_MODEL_TIERS', 'qwen3.5:2b', 'qwen3.5:9b', 'gemma4:12b', 'qwen3:14b', 'OLLAMA_HOST', '127.0.0.1:11434'):
            self.assertIn(sym, local_rs)

        brain_rs = (ROOT / 'solarui/crates/solar-shell/src/brain_store.rs').read_text(encoding='utf-8')
        for sym in ('memory.md', 'record_task_summary', 'search_brain', 'O_NOFOLLOW'):
            self.assertIn(sym, brain_rs)

        tools_rs = (ROOT / 'solarui/crates/solar-shell/src/agent_tools.rs').read_text(encoding='utf-8')
        for sym in ('execute_web_research', 'extract_file_proposals_from_reply', 'validate_safe_user_path', '.blaze-signing', 'blazeai_secrets.json'):
            self.assertIn(sym, tools_rs)

        voice_rs = (ROOT / 'solarui/crates/solar-shell/src/voice_pipeline.rs').read_text(encoding='utf-8')
        for sym in ('tr_TR-dfki-medium', 'tr_TR-fahrettin-medium', '/usr/bin/pw-record', '/usr/bin/paplay', '/usr/bin/pw-cat', '/usr/bin/grim', 'VoiceSpeaker'):
            self.assertIn(sym, voice_rs)

        omni_rs = (ROOT / 'solarui/crates/solar-shell/src/omnibar.rs').read_text(encoding='utf-8')
        for sym in ('Yerel Modeller', 'Ses & Beyin', 'Onayla ve Oluştur', 'Düşünme süreci', 'capture_wayland_screen_for_vision', 'install_turkish_tts_pack'):
            self.assertIn(sym, omni_rs)

    def test_six_personas_stolas_glasses_slang_toggle_and_gemini_503_fallback(self):
        """6 official personas, Stolas round glasses, default-off Argo serbest, and Gemini 503/timeout fallback."""
        cfg_rs = (ROOT / 'solarui/crates/solar-common/src/config.rs').read_text(encoding='utf-8')
        for sym in (
            'pub enum CompanionCharacter',
            'Persephone',
            'Solar',
            'Stolas',
            'Kivilcim',
            'Sis',
            'pub ai_slang_enabled: bool',
            'ai_slang_enabled: false',
            'wears_round_glasses',
        ):
            self.assertIn(sym, cfg_rs)

        avatar_rs = (ROOT / 'solarui/crates/solar-shell/src/companion_avatar.rs').read_text(encoding='utf-8')
        self.assertIn('draw_companion_round_glasses', avatar_rs)
        self.assertIn('render_companion_with_accessories', avatar_rs)
        self.assertIn('Hazır karakterler', avatar_rs)

        ai_rs = (ROOT / 'solarui/crates/solar-shell/src/blazeai.rs').read_text(encoding='utf-8')
        for sym in (
            'should_auto_research_for_stolas',
            'persona_temperature',
            'Argo serbest modu (AÇIK)',
            'Argo serbest modu (KAPALI)',
            'gemini_overload_fallback_candidates',
            'is_transient_gemini_overload_or_quota',
            '"gemini-3.5-flash-lite"',
        ):
            self.assertIn(sym, ai_rs)

        omni_rs = (ROOT / 'solarui/crates/solar-shell/src/omnibar.rs').read_text(encoding='utf-8')
        self.assertIn('Argo serbest (samimi halk dili)', omni_rs)
        self.assertIn('yoğunluk yedeği', omni_rs)

    def test_voice_gallery_v1_downloads_command_approval_cards_and_mod_r_end4_shortcut(self):
        """Piper v1.0.0 6-voice gallery, Flathub/link/command approval cards, and global Mod+Space / Mod+R."""
        voice_rs = (ROOT / 'solarui/crates/solar-shell/src/voice_pipeline.rs').read_text(encoding='utf-8')
        for sym in (
            'resolve/v1.0.0/tr/tr_TR/dfki/medium/tr_TR-dfki-medium.onnx',
            'resolve/v1.0.0/tr/tr_TR/fahrettin/medium/tr_TR-fahrettin-medium.onnx',
            'resolve/v1.0.0/tr/tr_TR/fettah/medium/tr_TR-fettah-medium.onnx',
            '--output_raw',
            '--espeak_data',
            'VOICE_PROFILES',
            'stop_and_transcribe_with_fallback',
        ):
            self.assertIn(sym, voice_rs)

        tools_rs = (ROOT / 'solarui/crates/solar-shell/src/agent_tools.rs').read_text(encoding='utf-8')
        for sym in (
            'flathub.org/api/v2/search',
            'extract_web_links_from_reply',
            'extract_command_proposals_from_reply',
            'validate_safe_command_proposal',
            'launch_approved_command_in_terminal',
        ):
            self.assertIn(sym, tools_rs)

        main_rs = (ROOT / 'solarui/crates/solar-shell/src/main.rs').read_text(encoding='utf-8')
        self.assertRegex(
            main_rs,
            r"let should_route_to_shell_launcher\s*=\s*!force\s*&&\s*!start_studio\s*&&\s*!open_privacy\s*&&\s*initial_view\.is_none\(\)\s*&&\s*!cfg\.omnibar\.enabled;",
        )

        sup_rs = (ROOT / 'solarui/crates/solar-shell/src/supervisor.rs').read_text(encoding='utf-8')
        self.assertIn('ensure_mod_r_launcher_keybind', sup_rs)

        for kdl in (
            OVERLAY / 'usr/share/solarui/niri.kdl',
            OVERLAY / 'etc/solarui/niri.kdl',
            OVERLAY / 'etc/skel/.config/solarui/niri.kdl',
        ):
            txt = kdl.read_text(encoding='utf-8')
            self.assertIn('Mod+Space           { spawn "solar-shell" "omnibar"; }', txt)
            self.assertIn('Mod+R               { spawn "solar-shell" "route" "launcher"; }', txt)

    def test_multi_chat_archive_and_cross_chat_memory_recall(self):
        """Non-destructive New Chat archiving, Sohbetler history menu, and cross-chat memory/identity recall."""
        ai_rs = (ROOT / 'solarui/crates/solar-shell/src/blazeai.rs').read_text(encoding='utf-8')
        for sym in (
            'pub struct ChatSessionMeta',
            'pub struct ChatSessionIndex',
            'pub fn start_new_chat',
            'pub fn switch_to_session',
            'pub fn delete_session',
            'pub fn list_sessions',
            'pub fn extract_implicit_personal_facts',
            'pub fn is_identity_or_cross_chat_query',
            'pub fn extract_chat_search_tag',
            'pub fn search_other_sessions_in_dir',
            'pub fn build_cross_chat_context_in_dir',
            'pub fn send_chat_completion_with_session',
            '[SOHBET_ARA:',
        ):
            self.assertIn(sym, ai_rs)

        omni_rs = (ROOT / 'solarui/crates/solar-shell/src/omnibar.rs').read_text(encoding='utf-8')
        for sym in (
            'Sohbetler (geçmiş konuşmalar)',
            'Yeni sohbet (önceki sohbet kaydedilir)',
            'start_new_chat',
            'switch_to_session',
            'delete_session',
            'extract_implicit_personal_facts',
            'send_chat_completion_with_session',
            'Uzun vadeli hafıza ve sohbetler arası erişim',
        ):
            self.assertIn(sym, omni_rs)

    def test_agentic_studio_permissions_slash_clipboard_and_browser_cdp(self):
        """Dual-mode AI Studio, 4-tier Local Permissions, workspace agent, Ctrl+V multi-image, /plan /learn /browser CDP."""
        cfg_rs = (ROOT / 'solarui/crates/solar-common/src/config.rs').read_text(encoding='utf-8')
        for sym in (
            'pub enum AgentPermissionMode',
            'RequestReview',
            'Turbo',
            'ai_permission_mode',
            'ai_active_project_dir',
            'ai_recent_projects',
        ):
            self.assertIn(sym, cfg_rs)

        ws_rs = (ROOT / 'solarui/crates/solar-shell/src/workspace_agent.rs').read_text(encoding='utf-8')
        for sym in (
            'pub fn evaluate_permission',
            'pub fn tool_read_file',
            'pub fn tool_list_dir',
            'pub fn tool_search_code',
            'pub fn tool_run_command_captured',
            'pub fn save_plan_artifact',
            'pub fn save_learned_knowledge',
            'pub fn available_slash_commands',
            'pub fn list_workspace_files_for_mention',
            'is_sensitive_secret_path',
        ):
            self.assertIn(sym, ws_rs)

        cdp_rs = (ROOT / 'solarui/crates/solar-shell/src/browser_cdp.rs').read_text(encoding='utf-8')
        for sym in (
            'pub fn ensure_cdp_chrome_ready',
            'pub fn execute_browser_cdp_action',
            'pub fn detect_sensitive_or_captcha_page',
            'pub struct LoopbackWsClient',
            'compute_ws_accept_key',
            '127.0.0.1',
            'chrome-profile',
        ):
            self.assertIn(sym, cdp_rs)

        clip_rs = (ROOT / 'solarui/crates/solar-shell/src/clipboard_media.rs').read_text(encoding='utf-8')
        for sym in (
            'MAX_ATTACHED_IMAGES',
            'stage_image_from_bytes',
            'read_wayland_clipboard_image_bytes',
            'build_thumbnail_texture',
        ):
            self.assertIn(sym, clip_rs)

        omni_rs = (ROOT / 'solarui/crates/solar-shell/src/omnibar.rs').read_text(encoding='utf-8')
        for sym in (
            'OMNIBAR_STUDIO_WIDTH',
            'Tam AI Stüdyo',
            'Klasik Omnibar',
            'Yerel İzinler',
            'Proje Ekle',
            'Onayla ve Uygula',
            'Çalıştırılan adımlar',
            'stage_image_from_bytes',
            'list_workspace_files_for_mention',
        ):
            self.assertIn(sym, omni_rs)

        tools_rs = (ROOT / 'solarui/crates/solar-shell/src/agent_tools.rs').read_text(encoding='utf-8')
        for sym in ('extract_urls_from_prompt', 'fetch_url_readable_content', 'try_fetch_github_summary'):
            self.assertIn(sym, tools_rs)

        self.assertIn('find_matching_tool_bracket', ws_rs)
        self.assertIn('FetchUrl', ws_rs)

        ai_rs = (ROOT / 'solarui/crates/solar-shell/src/blazeai.rs').read_text(encoding='utf-8')
        for sym in ('wants_browser_cdp', 'execute_provider_resilient', 'WEB_OKU'):
            self.assertIn(sym, ai_rs)

    def test_blaze_ai_motion_studio_theme_views_and_character_integration(self) -> None:
        cfg_rs = (ROOT / 'solarui/crates/solar-common/src/config.rs').read_text(encoding='utf-8')
        for sym in (
            'StudioThemePreset',
            'StudioRadiusScale',
            'StudioDensityMode',
            'StudioThemeConfig',
            'studio_theme',
            'ai_layout_engineering',
            'ai_send_with_ctrl_enter',
            'Antigravity Obsidian',
            'GlassCode Graphite',
            'Midnight Slate',
            'Pure OLED Pitch',
            'Warm Carbon',
        ):
            self.assertIn(sym, cfg_rs)

        theme_rs = (ROOT / 'solarui/crates/solar-shell/src/studio_theme.rs').read_text(encoding='utf-8')
        common_theme_rs = (ROOT / 'solarui/crates/solar-common/src/theme.rs').read_text(encoding='utf-8')
        combined_theme_rs = theme_rs + "\n" + common_theme_rs
        for sym in (
            'LiveStudioCssManager',
            'generate_studio_gtk4_css',
            'generate_rust_theme_struct',
            'build_studio_brand_mark',
            'compute_local_usage_snapshot',
            'build_usage_heatmap_canvas',
            'AntigravityObsidian',
            'GlassCodeGraphite',
            'MidnightSlate',
            'PureOled',
            'WarmCarbon',
        ):
            self.assertIn(sym, combined_theme_rs)

        views_rs = (ROOT / 'solarui/crates/solar-shell/src/studio_views.rs').read_text(encoding='utf-8')
        for sym in (
            'StudioViewId',
            'StudioNavHistory',
            'build_studio_character_popover',
            'build_studio_models_view',
            'build_studio_providers_view',
            'build_studio_usage_view',
            'build_studio_theme_view',
            'open_studio_settings_modal',
            'open_studio_command_palette',
        ):
            self.assertIn(sym, views_rs)

        omni_rs = (ROOT / 'solarui/crates/solar-shell/src/omnibar.rs').read_text(encoding='utf-8')
        for sym in (
            'Blaze AI Motion',
            'hero_avatar_slot',
            'studio-composer-tray',
            'studio-composer-inner',
            'studio-send-circle',
            'studio_customizer_popover',
            'navigate_studio_view',
            'ai_send_with_ctrl_enter',
            'install_borderless_window_resize',
            'studio_resize_edge_at',
            'compute_clamped_studio_size',
            'studio_topbar_handle',
            'studio_sidebar_revealer',
            'docked_chat_avatar',
            'docked_avatar_revealer',
            'studio-entry-clean-wrap',
            'configure_wrappable_chat_label',
        ):
            self.assertIn(sym, omni_rs)

    def test_pixie_sddm_visible_cursor_moga_cursor_and_concept_fonts(self) -> None:
        # 1. Pixie SDDM theme (MIT, xCaptaiN09) + visible Qt6 Wayland cursor wiring
        pixie_dir = ROOT / 'blazeos_custom_apps/usr/share/sddm/themes/pixie'
        for rel in (
            'LICENSE',
            'metadata.desktop',
            'theme.conf',
            'Main.qml',
            'components/Clock.qml',
            'components/PowerBar.qml',
            'assets/fonts/FlexRounded-R.ttf',
            'assets/fonts/MaterialDesignIcons.ttf',
        ):
            self.assertTrue((pixie_dir / rel).is_file(), f'Missing pixie-sddm file: {rel}')

        pixie_qml = (pixie_dir / 'Main.qml').read_text(encoding='utf-8')
        self.assertIn('xCaptaiN09', pixie_qml)
        self.assertIn('HoverHandler', pixie_qml)
        self.assertIn('Qt.ArrowCursor', pixie_qml)
        self.assertIn('font.family: iconFont.name', pixie_qml)

        sddm_dropin = (ROOT / 'blazeos_custom_apps/etc/sddm.conf.d/10-blaze-theme.conf').read_text(encoding='utf-8')
        for sym in (
            'Current=pixie',
            'CursorTheme=Moga-Cursor',
            'CursorSize=32',
            'EnableAvatars=true',
            'FacesDir=/usr/share/sddm/faces',
            '/usr/libexec/blazeos-sddm-compositor',
            'XCURSOR_THEME=Moga-Cursor',
        ):
            self.assertIn(sym, sddm_dropin)

        sddm_niri = (ROOT / 'blazeos_custom_apps/etc/sddm/niri.kdl').read_text(encoding='utf-8')
        for sym in ('xcursor-theme "Moga-Cursor"', 'xcursor-size 32', 'open-fullscreen true'):
            self.assertIn(sym, sddm_niri)
        self.assertRegex(sddm_niri, r'binds\s*\{\s*\}')

        sddm_comp = (ROOT / 'blazeos_custom_apps/usr/libexec/blazeos-sddm-compositor').read_text(encoding='utf-8')
        self.assertIn('/etc/sddm/niri.kdl', sddm_comp)
        self.assertIn('/etc/sddm/weston.ini', sddm_comp)

        sddm_helper = (ROOT / 'blazeos_custom_apps/usr/libexec/blazeos-sddm-customize').read_text(encoding='utf-8')
        self.assertIn('PKEXEC_UID', sddm_helper)
        self.assertIn('theme.conf.user', sddm_helper)
        self.assertIn('/usr/share/sddm/faces', sddm_helper)

        sddm_policy = (ROOT / 'blazeos_custom_apps/usr/share/polkit-1/actions/tr.com.blazeos.SddmCustomize.policy').read_text(encoding='utf-8')
        self.assertIn('tr.com.blazeos.SddmCustomize.apply', sddm_policy)
        self.assertIn('/usr/libexec/blazeos-sddm-customize', sddm_policy)

        settings_rs = (ROOT / 'solarui/crates/solar-shell/src/settings_gui.rs').read_text(encoding='utf-8')
        for sym in ('SDDM Özelleştirme', 'build_sddm_tab', '/usr/libexec/blazeos-sddm-customize'):
            self.assertIn(sym, settings_rs)

        weston_ini = (ROOT / 'blazeos_custom_apps/etc/sddm/weston.ini').read_text(encoding='utf-8')
        self.assertIn('cursor-theme=Moga-Cursor', weston_ini)
        self.assertIn('cursor-size=32', weston_ini)

        skel_default_cursor = (ROOT / 'blazeos_custom_apps/etc/skel/.icons/default/index.theme').read_text(encoding='utf-8')
        self.assertIn('Inherits=Moga-Cursor', skel_default_cursor)

        we10x_rs = (ROOT / 'solarui/crates/solar-shell/src/we10x_profile.rs').read_text(encoding='utf-8')
        self.assertIn('gtk-cursor-theme-name=Moga-Cursor', we10x_rs)
        self.assertIn('xcursor-theme "Moga-Cursor"', we10x_rs)

        caelestia_rs = (ROOT / 'solarui/crates/solar-shell/src/providers/caelestia.rs').read_text(encoding='utf-8')
        for sym in ('solar_common::resolve_quickshell_binary', '/usr/lib64/qt6/qml:/usr/lib64/quickshell/qml', '/usr/lib64/qt6/qml/M3Shapes'):
            self.assertIn(sym, caelestia_rs)
        m3_plugin = ROOT / 'blazeos_custom_apps/usr/lib64/qt6/qml/M3Shapes/libm3shapesplugin.so'
        self.assertTrue(m3_plugin.is_file(), 'Missing Fedora 45 Qt 6.11.2 M3Shapes QML plugin')
        self.assertIn(b'Qt_6.11', m3_plugin.read_bytes(), 'M3Shapes plugin must target Fedora 45 Qt 6.11 ABI')

        readme = (ROOT / 'README.md').read_text(encoding='utf-8')
        self.assertIn('https://github.com/xCaptaiN09/pixie-sddm', readme)

        # 2. Moga-Cursor deduplicated installation & system-wide defaults
        moga_dir = ROOT / 'blazeos_custom_apps/usr/share/icons/Moga-Cursor'
        self.assertTrue((moga_dir / 'index.theme').is_file())
        self.assertTrue((moga_dir / 'cursors/left_ptr').exists())
        self.assertTrue((moga_dir / 'cursors/default').exists())
        self.assertIn('Inherits=Adwaita,hicolor', (moga_dir / 'index.theme').read_text(encoding='utf-8'))

        for kdl_rel in (
            'blazeos_custom_apps/etc/solarui/niri.kdl',
            'blazeos_custom_apps/etc/skel/.config/niri/config.kdl',
        ):
            kdl = (ROOT / kdl_rel).read_text(encoding='utf-8')
            self.assertIn('xcursor-theme "Moga-Cursor"', kdl)
            self.assertIn('xcursor-size 32', kdl)

        wrapper = (ROOT / 'blazeos_custom_apps/usr/bin/solar-session-wrapper').read_text(encoding='utf-8')
        self.assertIn('XCURSOR_THEME="${XCURSOR_THEME:-Moga-Cursor}"', wrapper)
        self.assertIn('XCURSOR_SIZE="${XCURSOR_SIZE:-32}"', wrapper)

        # 3. Bundled OFL 1.1 concept fonts (Plus Jakarta Sans, DM Sans, JetBrains Mono)
        fonts_dir = ROOT / 'blazeos_custom_apps/usr/share/fonts/blazeos'
        for fn in ('PlusJakartaSans.ttf', 'DMSans.ttf', 'JetBrainsMono.ttf'):
            self.assertTrue((fonts_dir / fn).is_file(), f'Missing concept font: {fn}')

    def test_bilingual_tr_en_support_and_dm_sans_opsz_fix(self) -> None:
        # 1. Shared solar-common i18n core
        i18n_rs = (ROOT / 'solarui/crates/solar-common/src/i18n.rs').read_text(encoding='utf-8')
        for sym in ('enum UiLanguagePref', 'enum UiLang', 'pub fn ui_lang()', 'pub fn save_ui_language_pref', 'pub fn t<'):
            self.assertIn(sym, i18n_rs)
        cfg_rs = (ROOT / 'solarui/crates/solar-common/src/config.rs').read_text(encoding='utf-8')
        self.assertIn('pub ui_language:', cfg_rs)

        # 2. Blaze AI Motion DM Sans 14px VulkanRenderer top-clipping fix
        studio_css = (ROOT / 'solarui/crates/solar-shell/src/studio_theme.rs').read_text(encoding='utf-8')
        self.assertGreaterEqual(studio_css.count('font-variation-settings: "opsz" 14;'), 5)

        # 3. Bilingual wiring across all solar-shell GUI & AI modules
        for rel in (
            'solarui/crates/solar-shell/src/settings_gui.rs',
            'solarui/crates/solar-shell/src/omnibar.rs',
            'solarui/crates/solar-shell/src/studio_views.rs',
            'solarui/crates/solar-shell/src/blazeai.rs',
            'solarui/crates/solar-shell/src/workspace_agent.rs',
            'solarui/crates/solar-shell/src/voice_pipeline.rs',
            'solarui/crates/solar-shell/src/local_ai.rs',
            'solarui/crates/solar-shell/src/companion_avatar.rs',
            'solarui/crates/solar-shell/src/welcome_gui.rs',
            'solarui/crates/solar-shell/src/snap_gui.rs',
            'solarui/crates/solar-shell/src/installer_gui.rs',
            'solarui/crates/solar-shell/src/living_flow.rs',
        ):
            src = (ROOT / rel).read_text(encoding='utf-8')
            self.assertTrue('solar_common' in src and ('t(' in src or 'ui_lang' in src), f'Missing i18n wiring in {rel}')

        # 4. System tools & Pixie SDDM bilingual TR/EN support
        welcome = (ROOT / 'blazeos_custom_apps/usr/bin/blazeos-welcome').read_text(encoding='utf-8')
        self.assertIn('detect_lang', welcome)
        self.assertIn('tr_en', welcome)

        bere = (ROOT / 'blazeos_custom_apps/usr/bin/berp-recovery-gui').read_text(encoding='utf-8')
        self.assertIn('def detect_lang', bere)
        self.assertIn('endpoint == "lang"', bere)

        pixie_main = (ROOT / 'blazeos_custom_apps/usr/share/sddm/themes/pixie/Main.qml').read_text(encoding='utf-8')
        self.assertIn('isTurkish', pixie_main)
        self.assertIn('Enter password', pixie_main)
        pixie_clock = (ROOT / 'blazeos_custom_apps/usr/share/sddm/themes/pixie/components/Clock.qml').read_text(encoding='utf-8')
        self.assertIn('dateStr', pixie_clock)
        pixie_power = (ROOT / 'blazeos_custom_apps/usr/share/sddm/themes/pixie/components/PowerBar.qml').read_text(encoding='utf-8')
        self.assertIn('Shut Down', pixie_power)

    def test_deepseek_mimo_catalog_subagent_router_and_group_chat(self) -> None:
        # 1. DeepSeek & Xiaomi MiMo expert catalog + custom hf.co / local .gguf import
        local_ai = (ROOT / 'solarui/crates/solar-shell/src/local_ai.rs').read_text(encoding='utf-8')
        for token in (
            'LOCAL_EXPERT_MODELS',
            'deepseek-r1:7b',
            'deepseek-coder:6.7b',
            'deepseek-math-7b-rl-GGUF',
            'MiMo-7B-RL-GGUF',
            'MiMo-VL-7B-RL-GGUF',
            'pub fn import_local_gguf_model',
        ):
            self.assertIn(token, local_ai)

        # 2. Multi-brain & subagent orchestrator + slash commands + llama-server LoRA
        sub_rs = (ROOT / 'solarui/crates/solar-shell/src/subagent_router.rs').read_text(encoding='utf-8')
        for token in (
            '/usemimobrain',
            '/usedeepseekbrain',
            '/usehybridbrain',
            '/useqwenbrain',
            '/usemathbrain',
            '/agentloop',
            'resolve_hybrid_multi_lora',
            'sequential_vram_guard',
            'execute_subagent_route',
        ):
            self.assertIn(token, sub_rs)

        cfg_rs = (ROOT / 'solarui/crates/solar-common/src/config.rs').read_text(encoding='utf-8')
        for token in ('enum AiBrainMode', 'struct SubagentRouterConfig', 'struct ChatParticipant'):
            self.assertIn(token, cfg_rs)

        # 3. Multi-character / multi-model group chat & UI controls
        blazeai_rs = (ROOT / 'solarui/crates/solar-shell/src/blazeai.rs').read_text(encoding='utf-8')
        for token in (
            'resolve_group_turn_targets',
            'build_group_participant_history',
            'send_group_participant_turn',
            'build_provider_request_payload_with_loras',
        ):
            self.assertIn(token, blazeai_rs)

        omnibar_rs = (ROOT / 'solarui/crates/solar-shell/src/omnibar.rs').read_text(encoding='utf-8')
        for token in (
            'build_group_participant_popover',
            'build_static_mini_avatar',
            '__BLAZE_GROUP_DEBATE__',
            'Alt Ajan Akışı',
            'Subagent Flow',
            '+ Katılımcı',
        ):
            self.assertIn(token, omnibar_rs)

        views_rs = (ROOT / 'solarui/crates/solar-shell/src/studio_views.rs').read_text(encoding='utf-8')
        for token in (
            'build_group_participant_popover',
            'Alt Ajanlar & Beyinler',
            'Subagents & Brains',
            'import_local_gguf_model',
            'ai_prompt_enhancer_enabled',
            'ai_image_backend',
        ):
            self.assertIn(token, views_rs)

        # 4. Project comprehension / web-search fixes + Semantic Prompt Enhancer + Hybrid Image Gen
        agent_tools_rs = (ROOT / 'solarui/crates/solar-shell/src/agent_tools.rs').read_text(encoding='utf-8')
        self.assertIn('extract_focused_web_query', agent_tools_rs)

        ws_agent_rs = (ROOT / 'solarui/crates/solar-shell/src/workspace_agent.rs').read_text(encoding='utf-8')
        for token in (
            'detect_folder_path_in_text',
            'build_smart_project_bundle',
            'reply_ended_with_stripped_tool_tag',
            'AgentToolCall::WebSearch',
        ):
            self.assertIn(token, ws_agent_rs)

        enh_rs = (ROOT / 'solarui/crates/solar-shell/src/prompt_enhancer.rs').read_text(encoding='utf-8')
        for token in (
            'build_semantic_preserving_enhancement',
            'expand_user_draft_visibly',
            'ModelScaleClass',
        ):
            self.assertIn(token, enh_rs)

        img_rs = (ROOT / 'solarui/crates/solar-shell/src/image_gen.rs').read_text(encoding='utf-8')
        for token in (
            'generate_studio_image',
            'expand_image_prompt_art_director',
            'DEFAULT_NEGATIVE_PROMPT',
        ):
            self.assertIn(token, img_rs)

    def test_unified_appearance_niri_blur_akrep_berp_and_voice_stage(self):
        # 1. Shared solar-common theme engine (8 presets, WCAG contrast, concentric radii)
        theme_rs = (ROOT / 'solarui/crates/solar-common/src/theme.rs').read_text(encoding='utf-8')
        for token in (
            'enum BlazeThemePreset',
            'PorcelainLight',
            'WarmPaperLight',
            'FrostedDark',
            'FrostedLight',
            'glass_code_graphite',
            'resolve_theme_tokens',
            'wcag_contrast_ratio',
        ):
            self.assertIn(token, theme_rs)

        # 2. Native Niri GPU blur sync & animation-safe xray true in shipped niri.kdl
        sync_rs = (ROOT / 'solarui/crates/solar-shell/src/appearance_sync.rs').read_text(encoding='utf-8')
        for token in (
            'BLUR_BLOCK_START',
            'apply_managed_blur_block',
            'sync_system_appearance',
            'install_live_theme_watcher',
            'tr\\.com\\.blazeos\\.Akrep',
            'xray true',
            'blur false',
        ):
            self.assertIn(token, sync_rs)

        for kdl_rel in ('etc/solarui/niri.kdl', 'etc/skel/.config/solarui/niri.kdl'):
            kdl = (OVERLAY / kdl_rel).read_text(encoding='utf-8')
            self.assertNotIn('window-rule {\n    background-effect {\n        blur true', kdl)

        # 3. Settings live preview + Living Flow + Akrep Cairo Security Posture Ring
        settings_rs = (ROOT / 'solarui/crates/solar-shell/src/settings_gui.rs').read_text(encoding='utf-8')
        self.assertIn('build_appearance_preview_canvas', settings_rs)
        self.assertIn('build_appearance_section', settings_rs)

        akrep_theme = (ROOT / 'solarui/crates/blaze-akrep-ui/src/themes/solarui.rs').read_text(encoding='utf-8')
        self.assertIn('generate_akrep_css', akrep_theme)
        self.assertIn('register_theme_redraw_widget', akrep_theme)

        akrep_ov = (ROOT / 'solarui/crates/blaze-akrep-ui/src/pages/overview.rs').read_text(encoding='utf-8')
        self.assertIn('build_security_posture_ring', akrep_ov)
        self.assertIn('akrep-defense-pill', akrep_ov)

        # 4. BERP recovery theme sync & CSS presets
        berp_py = (OVERLAY / 'usr/bin/berp-recovery-gui').read_text(encoding='utf-8')
        self.assertIn('def resolve_recovery_theme(', berp_py)
        self.assertIn('/api/theme', berp_py)
        berp_css = (OVERLAY / 'usr/share/berp-recovery/style.css').read_text(encoding='utf-8')
        for theme_sel in ('porcelain-light', 'warm-paper-light', 'frosted-dark', 'frosted-light'):
            self.assertIn(f'[data-theme="{theme_sel}"]', berp_css)

        # 5. VoiceStage + real-time 16 kHz PCM RMS/VAD pipeline
        vp_rs = (ROOT / 'solarui/crates/solar-shell/src/voice_pipeline.rs').read_text(encoding='utf-8')
        for token in ('compute_pcm16_rms', 'VadTracker', 'start_streaming_with_vad', 'write_pcm16_mono_wav'):
            self.assertIn(token, vp_rs)

        vs_rs = (ROOT / 'solarui/crates/solar-shell/src/voice_stage.rs').read_text(encoding='utf-8')
        for token in ('VoiceStageHandle', 'should_auto_rearm_after_tts', 'voice-handoff-pill'):
            self.assertIn(token, vs_rs)

    def test_phase1_system_apps_gtk_libadwaita_colloid_and_oobe(self):
        # 1. Pure-Rust solar-common Libadwaita GTK4 & GTK3 generators + safe scoping
        theme_rs = (ROOT / 'solarui/crates/solar-common/src/theme.rs').read_text(encoding='utf-8')
        for token in (
            'SYSTEM_GTK_CSS_START',
            'SYSTEM_GTK_CSS_END',
            'pub fn generate_system_gtk4_libadwaita_css(',
            'pub fn generate_system_gtk3_css(',
            'pub fn upsert_managed_css_block(',
            'pub fn resolve_system_icon_theme_name(',
            'Colloid-Grey-Dark',
            'Colloid-Grey',
        ):
            self.assertIn(token, theme_rs)

        # 2. 4-rule Niri blur expansion, terminal carve-out, explicit exclusion guard, Flatpak merger & sync-appearance CLI
        sync_rs = (ROOT / 'solarui/crates/solar-shell/src/appearance_sync.rs').read_text(encoding='utf-8')
        for token in (
            'TERMINAL_BLUR_APP_ID_REGEX',
            'EXCLUDED_BLUR_APP_ID_REGEX',
            'org\\.gnome\\.Loupe',
            'org\\.gnome\\.Showtime',
            'pub fn upsert_flatpak_global_overrides(',
            'pub fn sync_system_appearance_in_home(',
            'pub fn sync_system_appearance_headless(',
        ):
            self.assertIn(token, sync_rs)

        shell_main = (ROOT / 'solarui/crates/solar-shell/src/main.rs').read_text(encoding='utf-8')
        self.assertIn('"sync-appearance"', shell_main)

        # 3. First-party Rust GTK4 CSS provider priority hardened above USER (800)
        for rel in (
            'solarui/crates/solar-shell/src/living_flow.rs',
            'solarui/crates/solar-shell/src/snap_gui.rs',
            'solarui/crates/solar-shell/src/gamezone_gui.rs',
            'solarui/crates/solar-shell/src/gui.rs',
            'solarui/crates/solar-shell/src/pixel_clock.rs',
            'solarui/crates/blaze-akrep-ui/src/themes/solarui.rs',
        ):
            src = (ROOT / rel).read_text(encoding='utf-8')
            self.assertIn('STYLE_PROVIDER_PRIORITY_USER + 10', src, f'Missing USER+10 priority in {rel}')

        # 4. OOBE blaze-setup drops static GTK_THEME export and writes [appearance] + Colloid-Grey + Noctalia light/dark mode
        oobe = (OVERLAY / 'usr/bin/blaze-setup').read_text(encoding='utf-8')
        self.assertNotIn('export GTK_THEME={gtk_theme}', oobe)
        self.assertIn('[appearance]', oobe)
        self.assertIn('Colloid-Grey-Dark', oobe)
        self.assertIn('sync-appearance', oobe)
        self.assertIn('mode = "light"', oobe)

        # 4b. Python GTK4 flagship apps hardened to USER + 10, usr/share/solarui/niri.kdl clean,
        # Caelestia theme.py guards BlazeOS sync_system_gtk, and appearance_sync waits on gsettings
        for py_rel in ('usr/bin/blazeos-control', 'usr/bin/blaze-style-center'):
            py_src = (OVERLAY / py_rel).read_text(encoding='utf-8')
            self.assertIn('STYLE_PROVIDER_PRIORITY_USER + 10', py_src, f'Missing USER+10 in {py_rel}')
        share_kdl = (OVERLAY / 'usr/share/solarui/niri.kdl').read_text(encoding='utf-8')
        self.assertNotIn('window-rule {\n    background-effect {\n        blur true', share_kdl)
        cael_theme = (OVERLAY / 'usr/lib/python3.15/site-packages/caelestia/utils/theme.py').read_text(encoding='utf-8')
        self.assertIn('sync_system_gtk', cael_theme)
        self.assertNotIn('.args(["set", "org.gnome.desktop.interface", "color-scheme", scheme])\n        .spawn();', sync_rs)

        # 5. /etc/skel, GSettings, standalone Colloid-Grey triad, and offline adw-gtk3-theme RPM
        for rel in (
            'etc/skel/.config/gtk-4.0/gtk.css',
            'etc/skel/.config/gtk-3.0/gtk.css',
            'etc/skel/.local/share/flatpak/overrides/global',
            'usr/share/glib-2.0/schemas/99_blazeos-appearance.gschema.override',
            'usr/share/icons/Colloid-Grey/index.theme',
            'usr/share/icons/Colloid-Grey-Light/index.theme',
            'usr/share/icons/Colloid-Grey-Dark/index.theme',
            'usr/share/licenses/blaze-icon-theme/LICENSE',
        ):
            self.assertTrue((OVERLAY / rel).is_file(), f'Missing Phase 1 overlay asset: {rel}')
        self.assertTrue((ROOT / 'packaging/specs/blaze-icon-theme.spec').is_file())
        self.assertTrue(
            any((ROOT / 'packages').glob('adw-gtk3-theme-*.fc45.noarch.rpm')),
            'Missing vendored Fedora 45 adw-gtk3-theme RPM in packages/',
        )

    def test_offline_update_bootloop_fix_and_grub_instant_rollback_entry(self):
        # 1. blazeos-offline-update must suppress dnf5's premature login1 Reboot/PowerOff,
        #    preserve poweroff_after intent, scrub /system-update, and log blaze-bootctl output.
        off_sh = (OVERLAY / 'usr/libexec/blazeos-offline-update').read_text(encoding='utf-8')
        self.assertIn('DNF_SYSTEM_UPGRADE_NO_REBOOT=1', off_sh)
        self.assertIn('poweroff_after', off_sh)
        self.assertIn('BLAZE_OFFLINE_BOOT_TRIES:-1', off_sh)
        self.assertIn('rm -f /system-update', off_sh)
        self.assertIn('END { exit(ok ? 0 : 1) }', off_sh)
        self.assertNotIn('/usr/bin/blaze-bootctl txn-begin --reason dnf-offline-upgrade --tries 2 >/dev/null 2>&1', off_sh)
        self.assertNotIn('/usr/bin/blaze-bootctl txn-commit >/dev/null 2>&1', off_sh)

        # 2. blaze-boot-state must scrub offline-update triggers on swap_root_subvolume + reconcile,
        #    persist blaze_fallback_kernel, preserve snapshot BLS on empty-stub snapshot boots,
        #    and support blaze.rollback=1 explicit rollback.
        btrfs_rs = (ROOT / 'solarui/crates/blaze-boot-state/src/btrfs_ops.rs').read_text(encoding='utf-8')
        adapter_rs = (ROOT / 'solarui/crates/blaze-boot-state/src/adapter.rs').read_text(encoding='utf-8')
        machine_rs = (ROOT / 'solarui/crates/blaze-boot-state/src/machine.rs').read_text(encoding='utf-8')
        main_rs = (ROOT / 'solarui/crates/blaze-boot-state/src/main.rs').read_text(encoding='utf-8')
        self.assertIn('pub fn scrub_offline_update_triggers(', btrfs_rs)
        self.assertIn('scrub_offline_update_triggers(&dest_path)', btrfs_rs)
        self.assertIn('pub fn sync_snapshot_bls_entries_with_options(', btrfs_rs)
        self.assertIn('pub blaze_fallback_kernel: Option<String>', adapter_rs)
        self.assertIn('RolledBackManualRequest', machine_rs)
        self.assertIn('OfflineUpdateCancelled', machine_rs)
        self.assertIn('blaze.rollback=1', main_rs)

        # 3. 09_berp keeps visible 3s countdown on pending/trial/fallback and 99_berp emits
        #    top-level ASCII-safe GRUB rollback entry (--hotkey r) preserving LUKS/LVM args and passing grub2-script-check.
        grub_09 = (OVERLAY / 'etc/grub.d/09_berp').read_text(encoding='utf-8')
        grub_99 = (OVERLAY / 'etc/grub.d/99_berp').read_text(encoding='utf-8')
        self.assertIn('set timeout=3', grub_09)
        self.assertIn('BlazeOS - Guncellemeyi Geri Al / Iptal Et (Onceki Calisan Surum)', grub_99)
        self.assertIn('--hotkey r', grub_99)
        self.assertIn('blaze.rollback=1', grub_99)
        self.assertIn('blaze_fallback_kernel', grub_99)
        self.assertIn('GRUB_CMDLINE_LINUX', grub_99)
        self.assertIn('systemd.mask=dnf5-offline-transaction.service', grub_99)

        render_env = {
            **os.environ,
            'GRUB_FS': 'btrfs',
            'GRUB_DEVICE_UUID': '1111-2222',
            'GRUB_DEVICE_BOOT_UUID': '3333-4444',
            'GRUB_CMDLINE_LINUX': 'rd.luks.uuid=luks-aaaa-bbbb rhgb quiet rootflags=subvol=root',
            'pkgdatadir': '/usr/share/grub',
        }
        r09 = subprocess.run(['sh', str(OVERLAY / 'etc/grub.d/09_berp')], capture_output=True, text=True, check=True)
        c09 = subprocess.run(['grub2-script-check'], input=r09.stdout, capture_output=True, text=True)
        self.assertEqual(c09.returncode, 0, c09.stderr)
        r99 = subprocess.run(['sh', str(OVERLAY / 'etc/grub.d/99_berp')], env=render_env, capture_output=True, text=True, check=True)
        c99 = subprocess.run(['grub2-script-check'], input=r99.stdout, capture_output=True, text=True)
        self.assertEqual(c99.returncode, 0, c99.stderr)
        self.assertIn('--hotkey r', r99.stdout)
        self.assertIn('rd.luks.uuid=luks-aaaa-bbbb', r99.stdout)

    def test_agent_hub_5071_sysdoctor_mcp_bridge_swarm_invariants(self):
        shell_src = ROOT / 'solarui/crates/solar-shell/src'
        required_modules = (
            'sysdebug.rs',
            'mcp_vault.rs',
            'mcp_oauth.rs',
            'mcp_client.rs',
            'coding_bridge.rs',
            'agent_swarm.rs',
        )
        for mod in required_modules:
            p = shell_src / mod
            self.assertTrue(p.is_file(), f'Missing Phase 1-4 Agent Hub module: {mod}')
            txt = p.read_text(encoding='utf-8')
            self.assertNotIn('/home/darkmorpheus', txt, f'Hardcoded home path in {mod}')

        sysdebug_rs = (shell_src / 'sysdebug.rs').read_text(encoding='utf-8')
        self.assertIn('pub fn redact_sensitive_diagnostics(', sysdebug_rs)
        self.assertIn('pub fn run_full_sysdoctor_snapshot(', sysdebug_rs)

        ai_priv_rs = (shell_src / 'ai_privacy.rs').read_text(encoding='utf-8')
        self.assertIn('McpVault::purge_everything_default', ai_priv_rs)

        scrubber_rs = (shell_src / 'time_scrubber.rs').read_text(encoding='utf-8')
        self.assertIn('mcp_secrets.json', scrubber_rs)

        bridge_rs = (shell_src / 'coding_bridge.rs').read_text(encoding='utf-8')
        self.assertIn('setsid', bridge_rs)
        self.assertIn('killpg', bridge_rs)
        self.assertIn('Antigravity', bridge_rs)

        swarm_rs = (shell_src / 'agent_swarm.rs').read_text(encoding='utf-8')
        self.assertIn('pub const MAX_SWARM_RETRIES: usize = 1;', swarm_rs)
        self.assertIn('redact_sensitive_diagnostics', swarm_rs)
        self.assertIn('O_NOFOLLOW', swarm_rs)

        blazeai_rs = (shell_src / 'blazeai.rs').read_text(encoding='utf-8')
        self.assertIn('c.subagent_router.active_brain = solar_common::AiBrainMode::Auto;', blazeai_rs)
        self.assertIn('let prior_history = &history[..prior_end];', blazeai_rs)

    def test_phase1_wallpaper_gaming_niri_and_live_companion_fixes(self):
        niri_paths = [
            OVERLAY / 'etc/solarui/niri.kdl',
            OVERLAY / 'etc/skel/.config/solarui/niri.kdl',
            OVERLAY / 'usr/share/solarui/niri.kdl',
            OVERLAY / 'usr/share/solarui/defaults/niri.kdl',
            ROOT / 'solarui/data/niri.kdl',
        ]
        digests = {hashlib.sha256(p.read_bytes()).hexdigest() for p in niri_paths}
        self.assertEqual(len(digests), 1, 'All 5 niri.kdl copies must remain identical')
        kdl_txt = niri_paths[0].read_text(encoding='utf-8')
        self.assertIn('Mod+Q             allow-inhibiting=false { close-window; }', kdl_txt)
        self.assertIn('Mod+Ctrl+Q        allow-inhibiting=false { kill-window; }', kdl_txt)
        self.assertIn('Alt+F4            allow-inhibiting=false { close-window; }', kdl_txt)
        self.assertIn('Mod+Tab           allow-inhibiting=false { toggle-overview; }', kdl_txt)

        swp_qml = (OVERLAY / 'usr/share/solarui/solarwallpaper-bg/shell.qml').read_text(encoding='utf-8')
        self.assertIn('id: ringManifestView', swp_qml)
        self.assertIn('id: ringTimer', swp_qml)
        self.assertIn('surface.dynamicVideoItem.videoReady', swp_qml)
        self.assertIn('scheduleMediaSync()', swp_qml)

        live_qml = (OVERLAY / 'usr/share/quickshell/blaze-live/shell.qml').read_text(encoding='utf-8')
        self.assertIn('readonly property bool geometryReady:', live_qml)
        self.assertIn('readonly property real effW:', live_qml)
        self.assertIn('readonly property real effH:', live_qml)
        self.assertIn('property double lastLocalBubbleToggleMs: 0', live_qml)
        self.assertIn('Math.hypot(dx, dy) > 10', live_qml)

        spec_txt = (ROOT / 'packaging/specs/solarui.spec').read_text(encoding='utf-8')
        self.assertIn('Requires:       qt6-qtmultimedia', spec_txt)

    def test_phase2_live_iso_zero_lag_and_native_blaze_installer(self):
        livesys_txt = (
            OVERLAY / 'usr/libexec/livesys/sessions.d/livesys-solarui'
        ).read_text(encoding='utf-8')
        self.assertIn('TOTAL_RAM_MIB', livesys_txt)
        self.assertIn('-le 5120', livesys_txt)
        self.assertIn('sysctl -w vm.swappiness=60', livesys_txt)
        self.assertIn('profile = "legacy"', livesys_txt)
        self.assertNotIn('while true; do', livesys_txt)

        wrapper_txt = (OVERLAY / 'usr/bin/solar-session-wrapper').read_text(encoding='utf-8')
        self.assertIn('-le 5120', wrapper_txt)

        for rel in (
            'etc/systemd/system/blaze-optimization.service',
            'etc/systemd/system/blaze-sentinel.service',
            'usr/lib/systemd/system/akrepd.service',
            'usr/lib/systemd/system/akrep-privd.service',
        ):
            unit_txt = (OVERLAY / rel).read_text(encoding='utf-8')
            self.assertIn(
                'ConditionKernelCommandLine=!rd.live.image',
                unit_txt,
                f'Missing live ISO condition in {rel}',
            )

        webui_desktop = OVERLAY / 'usr/libexec/anaconda/webui-desktop'
        self.assertTrue(webui_desktop.is_file())
        wd_txt = webui_desktop.read_text(encoding='utf-8')
        self.assertIn('/usr/libexec/blaze-anaconda-webui', wd_txt)
        self.assertIn('/usr/bin/blaze-installer --liveinst', wd_txt)
        self.assertIn('BLAZE_CLASSIC_WEBUI', wd_txt)

        bi_link = OVERLAY / 'usr/bin/blaze-installer'
        self.assertTrue(bi_link.is_symlink())
        self.assertEqual(os.readlink(bi_link), 'solar-shell')

        spec_txt = (ROOT / 'packaging/specs/solarui.spec').read_text(encoding='utf-8')
        self.assertIn('/usr/bin/blaze-installer', spec_txt)
        self.assertIn('/usr/libexec/blaze-anaconda-webui', spec_txt)
        pkg_json = (ROOT / 'packaging/packages.json').read_text(encoding='utf-8')
        self.assertIn('"/usr/bin/blaze-installer"', pkg_json)
        self.assertIn('"/usr/libexec/blaze-anaconda-webui"', pkg_json)
        own_yaml = (ROOT / 'packaging/ownership-manifest.yaml').read_text(encoding='utf-8')
        self.assertIn('usr/bin/blaze-installer', own_yaml)
        self.assertIn('usr/libexec/blaze-anaconda-webui', own_yaml)
        self.assertIn('usr/libexec/anaconda/webui-desktop', own_yaml)
        self.assertIn('usr/bin/liveinst', own_yaml)

        kdl_txt = (ROOT / 'solarui/data/niri.kdl').read_text(encoding='utf-8')
        self.assertIn(
            'Mod+Shift+Q allow-inhibiting=false { spawn "solar-shell" "route" "session"; }',
            kdl_txt,
        )

    def test_phase3_ii_p3drovfx_lock_icons_and_cross_shell_settings(self):
        # 1. ii-p3drovfx & ii-icon-pack overlay staging & zero home leaks
        ii_dir = OVERLAY / 'usr/share/quickshell/ii-p3drovfx'
        self.assertTrue((ii_dir / 'shell.qml').is_file())
        self.assertTrue((ii_dir / 'services/NiriBackend.qml').is_file())
        weather_qml = (ii_dir / 'services/Weather.qml').read_text(encoding='utf-8')
        self.assertNotIn('QtPositioning', weather_qml)
        self.assertIn('target: "solarui"', (ii_dir / 'shell.qml').read_text(encoding='utf-8'))
        self.assertIn(
            'solarLoopActive',
            (ii_dir / 'modules/ii/background/BackgroundRoot.qml').read_text(encoding='utf-8'),
        )
        self.assertIn(
            'SOLARUI_THEME_LOCK',
            (ii_dir / 'scripts/colors/apply_icon_theme.sh').read_text(encoding='utf-8'),
        )
        self.assertIn(
            'SOLARUI_THEME_LOCK',
            (OVERLAY / 'usr/share/quickshell/end4-pC/scripts/system-appearance.sh').read_text(encoding='utf-8'),
        )
        self.assertIn(
            'SOLARUI_THEME_LOCK',
            (OVERLAY / 'usr/share/quickshell/end4-pC/scripts/colors/switchwall.sh').read_text(encoding='utf-8'),
        )
        self.assertIn(
            'SOLARUI_THEME_LOCK',
            (OVERLAY / 'usr/share/quickshell/ii-p3drovfx/scripts/colors/switchwall.sh').read_text(encoding='utf-8'),
        )

        iipack_script = OVERLAY / 'usr/share/ii-icon-pack/scripts/iipack.py'
        self.assertTrue(iipack_script.is_file())
        rendered_theme = OVERLAY / 'usr/share/icons/ii-icon-pack'
        self.assertTrue((rendered_theme / 'index.theme').is_file())
        pack_meta = (rendered_theme / '.ii-icon-pack.json').read_text(encoding='utf-8')
        self.assertNotIn('/home/', pack_meta)
        self.assertIn('/usr/share/ii-icon-pack', pack_meta)

        # 2. Packaging specs & ownership
        self.assertTrue((ROOT / 'packaging/specs/solarui-shells.spec').is_file())
        spec_txt = (ROOT / 'packaging/specs/solarui.spec').read_text(encoding='utf-8')
        self.assertIn('/usr/share/quickshell/blaze-lock', spec_txt)
        pkg_json = (ROOT / 'packaging/packages.json').read_text(encoding='utf-8')
        self.assertIn('solarui-shells', pkg_json)
        self.assertIn('"/usr/share/quickshell/blaze-lock"', pkg_json)
        own_yaml = (ROOT / 'packaging/ownership-manifest.yaml').read_text(encoding='utf-8')
        self.assertIn('usr/share/quickshell/blaze-lock', own_yaml)
        self.assertIn('usr/share/quickshell/ii-p3drovfx', own_yaml)

        # 3. Unified Super+L lock & Caelestia lock repair
        blaze_lock_qml = (OVERLAY / 'usr/share/quickshell/blaze-lock/shell.qml').read_text(encoding='utf-8')
        self.assertIn('WlSessionLock', blaze_lock_qml)
        self.assertIn('PamContext', blaze_lock_qml)
        self.assertIn('SetLockedHint', blaze_lock_qml)
        self.assertIn('target: "lock"', blaze_lock_qml)

        for cael_root in (
            OVERLAY / 'etc/skel/.config/quickshell/caelestia',
            ROOT / 'solarui/vendor/caelestia-shell',
        ):
            cshell = (cael_root / 'shell.qml').read_text(encoding='utf-8')
            self.assertNotIn('// Lock {', cshell)
            self.assertIn('sourceComponent: Lock {}', cshell)
            clock = (cael_root / 'modules/lock/Lock.qml').read_text(encoding='utf-8')
            self.assertNotIn('CustomShortcut', clock)
            self.assertNotIn('ScreencopyView', clock)
            self.assertIn('SetLockedHint', clock)

        solar_lock = (OVERLAY / 'usr/bin/solar-lock').read_text(encoding='utf-8')
        self.assertIn('solar-shell lock', solar_lock)
        self.assertIn(r'rd\.live\.image', solar_lock)

        # 4. We10X clock/pin persistence QML mirrored cleanly
        vendor_state = (ROOT / 'solarui/vendor/we10x-shell/modules/We10xState.qml').read_text(encoding='utf-8')
        overlay_state = (OVERLAY / 'usr/share/quickshell/we10x/modules/We10xState.qml').read_text(encoding='utf-8')
        self.assertEqual(vendor_state, overlay_state)
        self.assertIn('set-pinned-apps', overlay_state)
        self.assertIn('clock24h', overlay_state)

        vendor_tb = (ROOT / 'solarui/vendor/we10x-shell/modules/Taskbar.qml').read_text(encoding='utf-8')
        overlay_tb = (OVERLAY / 'usr/share/quickshell/we10x/modules/Taskbar.qml').read_text(encoding='utf-8')
        self.assertEqual(vendor_tb, overlay_tb)
        self.assertIn('We10xState.clock24h', overlay_tb)
        self.assertIn('We10xState.showSeconds', overlay_tb)

    def test_phase4_firebond_apps_relay_digest_and_proactive_ai(self):
        # 1. Zero-Knowledge Cloudflare Worker + SQLite Durable Object relay
        wrangler = (ROOT / 'firebond-relay/wrangler.jsonc').read_text(encoding='utf-8')
        self.assertIn('new_sqlite_classes', wrangler)
        self.assertIn('"FireBondRelayRoom"', wrangler)
        self.assertIn('"enabled": true', wrangler)
        relay_src = ''.join(
            p.read_text(encoding='utf-8')
            for p in (ROOT / 'firebond-relay/src').glob('*.ts')
        )
        self.assertNotRegex(relay_src, r'/home/(darkmorpheus|liveuser)')

        # 2. FireBond GTK4 Desktop App + launcher + icon + packaging parity
        fb_gui_bin = OVERLAY / 'usr/bin/blaze-firebond-gui'
        self.assertTrue(fb_gui_bin.is_symlink() or fb_gui_bin.is_file())
        self.assertTrue((OVERLAY / 'usr/share/applications/blaze-firebond.desktop').is_file())
        self.assertTrue((OVERLAY / 'usr/share/icons/hicolor/scalable/apps/blaze-firebond.svg').is_file())
        solarui_spec = (ROOT / 'packaging/specs/solarui.spec').read_text(encoding='utf-8')
        manifest_yaml = (ROOT / 'packaging/ownership-manifest.yaml').read_text(encoding='utf-8')
        for entry in (
            '/usr/bin/blaze-firebond',
            '/usr/bin/blaze-firebond-gui',
            '/usr/share/applications/blaze-firebond.desktop',
            '/usr/share/icons/hicolor/scalable/apps/blaze-firebond.svg',
        ):
            self.assertIn(entry, solarui_spec)
            self.assertIn(entry.lstrip('/'), manifest_yaml)

        # 3. Android Kotlin APK crypto + interop KAT test parity
        android_root = ROOT / 'firebond-android'
        self.assertTrue((android_root / 'app/src/main/java/tr/com/blazeos/firebond/crypto/FireBondCrypto.kt').is_file())
        self.assertTrue((android_root / 'app/src/test/java/tr/com/blazeos/firebond/FireBondInteropTest.kt').is_file())

        # 4. AI Digest & Proactive AI opt-in defaults, zero hardcoded paths, zero stubs
        digest_rs = (ROOT / 'solarui/crates/solar-shell/src/ai_digest.rs').read_text(encoding='utf-8')
        proactive_rs = (ROOT / 'solarui/crates/solar-shell/src/proactive_ai.rs').read_text(encoding='utf-8')
        cfg_rs = (ROOT / 'solarui/crates/solar-common/src/config.rs').read_text(encoding='utf-8')
        self.assertIn('pub struct AiDigestConfig', cfg_rs)
        self.assertIn('pub struct ProactiveAiConfig', cfg_rs)
        for mod_src in (digest_rs, proactive_rs):
            self.assertNotRegex(mod_src, r'/home/(darkmorpheus|liveuser)')
            self.assertNotIn('unimplemented!(', mod_src)
            self.assertNotIn('todo!(', mod_src)

        # 5. Version 5.16.0 alignment across core specs, os-release, and publish-repo.sh
        self.assertIn('PRETTY_NAME="Blaze SolarEvolution 5.16.0"', (OVERLAY / 'etc/os-release').read_text(encoding='utf-8'))
        pub_sh = (ROOT / 'packaging/publish-repo.sh').read_text(encoding='utf-8')
        self.assertIn('"series": "5.16.0"', pub_sh)
        self.assertIn('"solarui-shells"', pub_sh)
        for spec_name in (
            'blaze-release.spec',
            'solarui.spec',
            'solarui-config.spec',
            'solarui-shells.spec',
            'blaze-tools.spec',
            'blaze-recovery.spec',
            'blaze-scap-compat.spec',
        ):
            spec_txt = (ROOT / 'packaging/specs' / spec_name).read_text(encoding='utf-8')
            self.assertRegex(spec_txt, r'(?m)^Version:\s+5\.16\.0$')

    def test_5092_qt6_abi_quickshell_watchdog_and_shells_requires(self):
        # 1. solarui-config must pull solarui-shells in lockstep on every upgrade
        cfg_spec = (ROOT / 'packaging/specs/solarui-config.spec').read_text(encoding='utf-8')
        self.assertRegex(cfg_spec, r'(?m)^Requires:\s+solarui-shells\s*=\s*%\{version\}-%\{release\}$')

        # 2. solarui.spec posttrans removes stale unowned ABI-broken /usr/bin/quickshell-fedora safely
        sol_spec = (ROOT / 'packaging/specs/solarui.spec').read_text(encoding='utf-8')
        self.assertIn('%posttrans', sol_spec)
        self.assertIn('rm -f /usr/bin/quickshell-fedora', sol_spec)

        # 3. All Rust Quickshell callers use solar_common::resolve_quickshell_binary (zero hardcoded quickshell-fedora preference)
        for rel in (
            'solarui/crates/solar-shell/src/providers/caelestia.rs',
            'solarui/crates/solar-shell/src/providers/end4_pc.rs',
            'solarui/crates/solar-shell/src/providers/ii_p3drovfx.rs',
            'solarui/crates/solar-shell/src/providers/we10x.rs',
            'solarui/crates/solar-shell/src/solar_wallpaper.rs',
            'solarui/crates/solar-shell/src/wallpaper.rs',
            'solarui/crates/solar-shell/src/lock_manager.rs',
            'solarui/crates/solar-shell/src/subtitle_translator.rs',
            'solarui/crates/blaze-firebond/src/main.rs',
        ):
            src = (ROOT / rel).read_text(encoding='utf-8')
            self.assertIn('resolve_quickshell_binary', src, f'Missing centralized resolver in {rel}')
            self.assertNotIn('PathBuf::from("/usr/bin/quickshell-fedora")', src, f'Hardcoded quickshell-fedora in {rel}')
            self.assertNotIn('Path::new("/usr/bin/quickshell-fedora")', src, f'Hardcoded quickshell-fedora in {rel}')

        # 4. Watchdog circuit breaker and fail-fast daemon waiter exist
        sup_src = (ROOT / 'solarui/crates/solar-shell/src/supervisor.rs').read_text(encoding='utf-8')
        self.assertIn('struct WatchdogCircuitBreaker', sup_src)
        self.assertIn('should_skip_reconcile', sup_src)
        prov_mod = (ROOT / 'solarui/crates/solar-shell/src/providers/mod.rs').read_text(encoding='utf-8')
        self.assertIn('wait_for_quickshell_daemon_ready', prov_mod)

    def test_5093_ii_p3drovfx_qt612_persistent_wallpaper_and_watchdog_hardening(self):
        import re
        # 1. AST-like scan: ZERO nested JsonObject `property var` across ALL packaged Quickshell QML files
        qs_root = ROOT / 'blazeos_custom_apps/usr/share/quickshell'
        bad_nested_vars = []
        for qml in sorted(qs_root.rglob('*.qml')):
            txt = qml.read_text(encoding='utf-8', errors='ignore')
            if 'JsonAdapter' not in txt or 'JsonObject' not in txt:
                continue
            depth = 0
            stack = []
            for lineno, line in enumerate(txt.splitlines(), 1):
                code = re.sub(r'//.*$', '', line)
                m = re.search(r'\b(JsonAdapter|JsonObject)\s*\{', code)
                if m:
                    stack.append((m.group(1), depth + 1))
                if stack and stack[-1][0] == 'JsonObject' and re.search(r'\bproperty\s+var\b', code):
                    bad_nested_vars.append(f'{qml.relative_to(ROOT)}:{lineno}: {line.strip()}')
                depth += code.count('{') - code.count('}')
                while stack and depth < stack[-1][1]:
                    stack.pop()
        self.assertEqual(bad_nested_vars, [], f'Nested JsonObject property var crashes Quickshell Qt 6.12+: {bad_nested_vars}')

        # 2. Byte-for-byte parity between vendor and overlay ii-p3drovfx fixes + helper read-only staging
        for rel in (
            'modules/common/Persistent.qml',
            'modules/ii/background/BackgroundRoot.qml',
            'GlobalStates.qml',
            'scripts/rust-helpers.sh',
            'scripts/appStats/install-net-helper.sh',
            'services/OskAutoShow.qml',
            'services/TouchGestureService.qml',
        ):
            vendor_bytes = (ROOT / 'solarui/vendor/ii-p3drovfx' / rel).read_bytes()
            overlay_bytes = (ROOT / 'blazeos_custom_apps/usr/share/quickshell/ii-p3drovfx' / rel).read_bytes()
            self.assertEqual(vendor_bytes, overlay_bytes, f'Vendor/overlay drift in ii-p3drovfx/{rel}')

        rust_helpers = (ROOT / 'blazeos_custom_apps/usr/share/quickshell/ii-p3drovfx/scripts/rust-helpers.sh').read_text(encoding='utf-8')
        self.assertIn('target_dir_of()', rust_helpers)
        self.assertIn('mktemp -d', rust_helpers)
        net_helper = (ROOT / 'blazeos_custom_apps/usr/share/quickshell/ii-p3drovfx/scripts/appStats/install-net-helper.sh').read_text(encoding='utf-8')
        self.assertIn('[[ ! -w "$SRC" ]]', net_helper)
        for svc in ('services/OskAutoShow.qml', 'services/TouchGestureService.qml'):
            svc_txt = (ROOT / 'blazeos_custom_apps/usr/share/quickshell/ii-p3drovfx' / svc).read_text(encoding='utf-8')
            self.assertIn('startsWith("/usr/") || Directories.scriptPath.startsWith("/etc/")', svc_txt)
        gs_txt = (ROOT / 'blazeos_custom_apps/usr/share/quickshell/ii-p3drovfx/GlobalStates.qml').read_text(encoding='utf-8')
        self.assertNotIn('/home/pedro', gs_txt)

        # 3. Legacy states.json migrator & wallpaper pre-sync (after leave_we10x_profile) are wired in Rust
        ii_prov = (ROOT / 'solarui/crates/solar-shell/src/providers/ii_p3drovfx.rs').read_text(encoding='utf-8')
        self.assertIn('migrate_legacy_states_json', ii_prov)
        self.assertIn('sync_wallpaper_config_for_engine', ii_prov)
        self.assertIn('libc::O_NOFOLLOW', ii_prov)
        wp_src = (ROOT / 'solarui/crates/solar-shell/src/wallpaper.rs').read_text(encoding='utf-8')
        self.assertIn('sync_ii_p3drovfx_wallpaper_json_file', wp_src)
        sw_src = (ROOT / 'solarui/crates/solar-shell/src/switcher.rs').read_text(encoding='utf-8')
        self.assertIn('leave_we10x_profile().await;\n                    crate::wallpaper::sync_wallpaper_config_for_engine(ShellEngine::IiP3drovfx)', sw_src)

        # 4. Sliding crash-window WatchdogCircuitBreaker, We10X leave on fallback, + persistent shell-supervisor.log
        sup_src = (ROOT / 'solarui/crates/solar-shell/src/supervisor.rs').read_text(encoding='utf-8')
        self.assertIn('WATCHDOG_CRASH_WINDOW', sup_src)
        self.assertIn('WATCHDOG_STABILITY_SOAK', sup_src)
        self.assertIn('record_reconciled_at', sup_src)
        self.assertIn('leave_we10x_profile().await', sup_src)
        main_src = (ROOT / 'solarui/crates/solar-shell/src/main.rs').read_text(encoding='utf-8')
        self.assertIn('shell-supervisor.log', main_src)
        self.assertIn('O_NOFOLLOW', main_src)
        self.assertIn('rotate_if_oversized', main_src)

        # 5. SCAP CPE dictionary & adapter preserve 5.09.2 alongside 5.09.3
        cpe_xml = (ROOT / 'blazeos_custom_apps/usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml').read_text(encoding='utf-8')
        self.assertIn('cpe:/o:blazeos:solarevolution:5.09.3', cpe_xml)
        self.assertIn('cpe:/o:blazeos:solarevolution:5.09.2', cpe_xml)
        scap_adapt = (ROOT / 'blazeos_custom_apps/usr/bin/blazeos-scap-adapt').read_text(encoding='utf-8')
        self.assertIn('cpe:/o:blazeos:solarevolution:5.09.3', scap_adapt)
        self.assertIn('cpe:/o:blazeos:solarevolution:5.09.2', scap_adapt)

    def test_5094_ii_p3drovfx_caelestia_niri_i18n_lockscreen_and_startup_optimizations(self):
        """5.09.4 invariants: ii-p3drovfx Niri app launch, iconPath guard, opaque wallpaper lockscreen,
        SolarUI branding, Caelestia Tr.trMarked/tr_TR.mo & NiriService activeWindow, Turkish coverage,
        and startup/hot-swap optimizations."""
        import gettext as _gettext
        import json as _json

        ii_ov = OVERLAY / 'usr/share/quickshell/ii-p3drovfx'
        ii_vn = ROOT / 'solarui/vendor/ii-p3drovfx'
        cae_sk = OVERLAY / 'etc/skel/.config/quickshell/caelestia'
        cae_vn = ROOT / 'solarui/vendor/caelestia-shell'
        end4_ov = OVERLAY / 'usr/share/quickshell/end4-pC'

        # 1. Zero Qt6 Quickshell.iconPath(..., true) overload bugs across ii-p3drovfx
        for qml in ii_ov.rglob('*.qml'):
            txt = qml.read_text(encoding='utf-8', errors='ignore')
            for lineno, line in enumerate(txt.splitlines(), 1):
                if 'Quickshell.iconPath(' in line:
                    self.assertNotIn(', true)', line, f'Qt6 overload bug in {qml}:{lineno}')

        # 2. ii-p3drovfx launchDesktopEntry uses Niri-safe execution + LockScreen is opaque with synced wallpaper
        gs = (ii_ov / 'GlobalStates.qml').read_text(encoding='utf-8')
        self.assertIn('WM.compositor !== "hyprland"', gs)
        self.assertIn('entry.execute()', gs)
        lock_qml = (ii_ov / 'modules/common/panels/lock/LockScreen.qml').read_text(encoding='utf-8')
        self.assertIn('WM.compositor === "niri"', lock_qml)
        self.assertIn('lockscreenWallpaperPath', lock_qml)
        self.assertNotIn('colorAnimation', lock_qml)
        end4_lock = (end4_ov / 'modules/common/panels/lock/LockScreen.qml').read_text(encoding='utf-8')
        self.assertIn('numberAnimation', end4_lock)

        # 3. ii-p3drovfx SolarUI branding & BlazeHouse updates
        settings_qml = (ii_ov / 'apps/settingsApp/settings.qml').read_text(encoding='utf-8')
        self.assertIn('SolarUI Ayarları', settings_qml)
        about_qml = (ii_ov / 'modules/settings/configs/AboutConfig.qml').read_text(encoding='utf-8')
        self.assertIn('ShellUpdates.isSolarUiManaged', about_qml)
        self.assertIn('blazehouse', about_qml)
        reg_qml = (ii_ov / 'modules/common/SettingsPageRegistry.qml').read_text(encoding='utf-8')
        self.assertIn('"SolarUI"', reg_qml)

        # 4. Caelestia Tr.trMarked fixes, NiriService.activeWindow, opaque lockscreen, and tr_TR.mo
        for rel in (
            'modules/utilities/toasts/ToastItem.qml',
            'modules/launcher/items/ActionItem.qml',
            'modules/launcher/items/CalcItem.qml',
            'daemons/BatteryMonitor.qml',
        ):
            txt = (cae_sk / rel).read_text(encoding='utf-8')
            self.assertIn('Tr.trMarked', txt, f'Missing Tr.trMarked in {rel}')
            self.assertEqual((cae_vn / rel).read_bytes(), (cae_sk / rel).read_bytes(), f'Drift in Caelestia {rel}')
        self.assertIn('activeWindow', (cae_sk / 'services/NiriService.qml').read_text(encoding='utf-8'))
        self.assertIn('NiriService.activeWindow', (cae_sk / 'modules/bar/components/ActiveWindow.qml').read_text(encoding='utf-8'))
        self.assertIn('Colours.palette.m3surface', (cae_sk / 'modules/lock/LockSurface.qml').read_text(encoding='utf-8'))

        tr_tr_mo = OVERLAY / 'usr/share/caelestia/translations/tr_TR.mo'
        self.assertTrue(tr_tr_mo.is_file(), 'Missing Caelestia tr_TR.mo')
        with tr_tr_mo.open('rb') as fh:
            cat = _gettext.GNUTranslations(fh)
        self.assertEqual(cat.gettext('Config loaded'), 'Yapılandırma yüklendi')
        self.assertEqual(cat.gettext('No weather'), 'Hava durumu yok')
        self.assertEqual(cat.pgettext('shown when no window is focused', 'Desktop'), 'Masaüstü')
        self.assertEqual(cat.pgettext('launcher action', 'Shutdown'), 'Bilgisayarı Kapat')
        self.assertEqual(cat.pgettext('launcher action', 'Lock'), 'Kilitle')
        self.assertIn('/usr/share/caelestia/translations/tr_TR.mo', (ROOT / 'packaging/specs/solarui-shells.spec').read_text(encoding='utf-8'))

        # 5. Turkish catalog coverage for ii-p3drovfx and end4-pC
        ii_tr = _json.loads((ii_ov / 'translations/tr_TR.json').read_text(encoding='utf-8'))
        end4_tr = _json.loads((end4_ov / 'translations/tr_TR.json').read_text(encoding='utf-8'))
        self.assertGreaterEqual(len(ii_tr), 1900)
        self.assertGreaterEqual(len(end4_tr), 1800)
        self.assertEqual(ii_tr.get('Search, calculate or run'), 'Ara, hesapla veya çalıştır')
        self.assertEqual((ii_vn / 'translations/tr_TR.json').read_bytes(), (ii_ov / 'translations/tr_TR.json').read_bytes())

        # 6. Startup & hot-swap optimizations in QML + Rust
        self.assertIn('settings.watchFiles: false', (ii_ov / 'shell.qml').read_text(encoding='utf-8'))
        self.assertIn('settings.watchFiles: false', (end4_ov / 'shell.qml').read_text(encoding='utf-8'))
        self.assertIn('settings.watchFiles: false', (OVERLAY / 'usr/share/quickshell/we10x/shell.qml').read_text(encoding='utf-8'))
        self.assertIn('watch_line', (ii_ov / 'scripts/startup/build-local-qml.py').read_text(encoding='utf-8'))
        self.assertIn('ensure_states_json_ready', (ROOT / 'solarui/crates/solar-shell/src/providers/ii_p3drovfx.rs').read_text(encoding='utf-8'))
        self.assertIn('ensure_local_qml_cache', (ROOT / 'solarui/crates/solar-shell/src/providers/ii_p3drovfx.rs').read_text(encoding='utf-8'))
        self.assertIn('has_quickshell_ipc_socket', (ROOT / 'solarui/crates/solar-shell/src/providers/mod.rs').read_text(encoding='utf-8'))
        self.assertIn('sync_external_shell_languages', (ROOT / 'solarui/crates/solar-shell/src/providers/mod.rs').read_text(encoding='utf-8'))
        self.assertIn('quickshell-abi.cache', (ROOT / 'solarui/crates/solar-common/src/quickshell.rs').read_text(encoding='utf-8'))

    def test_update_rollback_live_swap_reboot_and_system_fixes(self):
        # 1. blaze-boot-reconcile.service must run strictly before offline-update units.
        rec_svc = (OVERLAY / 'etc/systemd/system/blaze-boot-reconcile.service').read_text(encoding='utf-8')
        for unit in ('dnf5-offline-transaction.service', 'dnf-system-upgrade.service', 'system-update.target'):
            self.assertIn(unit, rec_svc)

        # 2. blazeos-offline-update must abort and reboot if pending-reboot-after-swap is active.
        off_sh = (OVERLAY / 'usr/libexec/blazeos-offline-update').read_text(encoding='utf-8')
        self.assertIn('SWAP_REBOOT_MARKER="/run/blaze/pending-reboot-after-swap"', off_sh)
        self.assertLess(
            off_sh.index('SWAP_REBOOT_MARKER'),
            off_sh.index('run_txn_begin'),
        )

        # 3. blaze-boot-state must recommend reboot on live root swap, lock /run/blaze on live systemd,
        #    guard bless_boot/gc_all/manual_rollback/txn_abort, and resolve nested snapshots safely.
        machine_rs = (ROOT / 'solarui/crates/blaze-boot-state/src/machine.rs').read_text(encoding='utf-8')
        btrfs_rs = (ROOT / 'solarui/crates/blaze-boot-state/src/btrfs_ops.rs').read_text(encoding='utf-8')
        self.assertIn('pending-reboot-after-swap', machine_rs)
        self.assertIn('reboot_recommended: params.perform_root_swap && (booted_from_snapshot || swapped)', machine_rs)
        self.assertIn('custom_flags(libc::O_NOFOLLOW)', machine_rs)
        self.assertIn('write_pending_reboot_after_swap(opts);', machine_rs)
        self.assertIn('pub fn resolve_snapshot_source_rel(', btrfs_rs)
        self.assertIn('root_clean.rsplit(\'/\').next() == Some(short)', btrfs_rs)

        # 4. udev I/O scheduler rules must match whole block disks only (no partition or mmcblk0boot errors).
        udev = (OVERLAY / 'etc/udev/rules.d/60-blaze-io-schedulers.rules').read_text(encoding='utf-8')
        for line in udev.splitlines():
            if 'ATTR{queue/scheduler}' in line:
                self.assertIn('SUBSYSTEM=="block"', line)
                self.assertIn('ENV{DEVTYPE}=="disk"', line)

        # 5. blazeos-postinstall must mark completion and never re-create mismatched display-manager wants symlink.
        pi_svc = (OVERLAY / 'etc/systemd/system/blazeos-postinstall.service').read_text(encoding='utf-8')
        pi_sh = (OVERLAY / 'usr/bin/blazeos-postinstall').read_text(encoding='utf-8')
        pi_spec = (ROOT / 'packaging/specs/solarui-config.spec').read_text(encoding='utf-8')
        self.assertIn('ConditionPathExists=!/etc/blazeos-postinstall-done', pi_svc)
        self.assertIn('touch /etc/blazeos-postinstall-done', pi_sh)
        self.assertNotIn('ln -sf /usr/lib/systemd/system/sddm.service /etc/systemd/system/multi-user.target.wants/display-manager.service', pi_sh)
        self.assertIn('%post\n', pi_spec)
        self.assertIn('! id -u liveuser', pi_spec)
        self.assertIn('touch /etc/blazeos-postinstall-done', pi_spec)

        # 6. blaze-death-screen must print bounded failed unit and critical journal diagnostics on real rootfs
        #    and actually strip ESC control bytes at runtime.
        death_sh = (OVERLAY / 'usr/bin/blaze-death-screen').read_text(encoding='utf-8')
        self.assertIn('collect_emergency_details()', death_sh)
        self.assertIn('systemctl --failed --plain --no-legend --no-pager', death_sh)
        self.assertIn('journalctl -b -p err --no-pager -n 3 -o cat', death_sh)
        func_body = death_sh.split('collect_emergency_details()', 1)[1].split('\nread_single_key()', 1)[0]
        with tempfile.TemporaryDirectory() as td:
            fake_bin = Path(td)
            (fake_bin / 'systemctl').write_text(
                "#!/bin/sh\nprintf 'boot-efi.mount loaded failed failed /boot/efi\\033[31m!\\033[0m\\n'\n",
                encoding='utf-8',
            )
            (fake_bin / 'journalctl').write_text(
                "#!/bin/sh\nprintf 'mount: /boot/efi: unknown filesystem type vfat %s\\n' '0123456789012345678901234567890123456789'\n",
                encoding='utf-8',
            )
            for tool in ('systemctl', 'journalctl'):
                os.chmod(fake_bin / tool, 0o755)
            probe = subprocess.run(
                ['sh', '-c', f'PATH="{fake_bin}:$PATH"\ncollect_emergency_details(){func_body}\ncollect_emergency_details'],
                capture_output=True,
                text=True,
                check=True,
            )
            self.assertIn('boot-efi.mount', probe.stdout)
            self.assertNotIn('\x1b', probe.stdout)
            for out_line in probe.stdout.splitlines():
                self.assertLessEqual(len(out_line), 80, out_line)


if __name__ == '__main__':
    unittest.main()
