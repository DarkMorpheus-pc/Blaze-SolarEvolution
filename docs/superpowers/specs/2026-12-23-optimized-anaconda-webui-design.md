# Blaze SolarEvolution 5.12.9 — Optimized Customized Stock Anaconda WebUI Design

## Intent & Why
The experimental native GTK4 frontend (`blaze-installer`) hit a D-Bus `NoResultError` on `Storage/Task/3` during real disk partitioning in VirtualBox (`GetResult` invoked after `Finish`). The user requested returning to BlazeOS's proven customized stock Fedora 45 **Anaconda Cockpit WebUI** (preserving all BlazeOS options: branding, 9 desktop environments, usage profile, GRUB2/Limine, BERE Vault) while deeply optimizing Anaconda from source for startup speed, low RAM usage, and installation throughput.

## Goals
1. Restore customized stock Anaconda WebUI (`anaconda-45.30` + `anaconda-webui-90` + BlazeOS `index.js`) as the default installer via `/usr/bin/liveinst` and `/usr/libexec/anaconda/webui-desktop`.
2. Replace the heavy Firefox 158 WebUI host (~435–457 MB PSS, 5 processes, 3–6 s cold start) with a lightweight pure-Rust GTK4 + `libwebkitgtk-6.0.so.4` kiosk host (`/usr/libexec/blaze-anaconda-webui`) targeting ~120–170 MB RAM and native Wayland/Niri `app_id="liveinst"` integration, while preserving hardened Firefox 158 as automatic fallback (`BLAZE_WEBUI_ENGINE=firefox` or WebKit load failure) and keeping `blaze-installer` opt-in behind `BLAZE_NATIVE_INSTALLER=1` (with its `GetResult`-before-`Finish` bug also fixed).
3. Optimize Anaconda backend startup, module footprint, and LiveOS installation copy from source:
   - `etc/anaconda/conf.d/99-blazeos.conf`: forbid unused `org.fedoraproject.Anaconda.Modules.Subscription` and `org.fedoraproject.Anaconda.Addons.*` (kdump), disable offline-blocking `use_geolocation = False` / empty `geolocation_provider`.
   - `usr/bin/liveinst` (`fedora-config-override` of `anaconda-live`): collapse 17 sequential `modprobe` forks into one `modprobe -a -q`, replace redundant `pkexec --user` with `runuser -u`, retain `<= 5 GiB` low-RAM cgroup v2 `MemoryHigh=440M` scope.
   - `usr/libexec/anaconda/webui-desktop`: default to Cockpit WebUI + `/usr/libexec/blaze-anaconda-webui`, eliminate 3 redundant `pkexec --user` Polkit roundtrips when already root, replace `sleep 0.5`/`sleep 1` polling with 50 ms TCP `/dev/tcp/127.0.0.1/80` readiness probes, set safe VM/DMABUF WebKit env vars automatically, and fall back seamlessly to Firefox 158 if WebKit exits with code 2 or `BLAZE_WEBUI_ENGINE=firefox`.
   - `pyanaconda/modules/payloads/payload/live_image/installation.py`: remove redundant pre-copy `os.sync()`, add `--inplace` to main `rsync` (eliminating ~168k temp-file + rename metadata writes on freshly formatted Btrfs/ext4 targets while safely preserving `/home` reuse), and remove the 3 KIWI-only workaround exclusions + redundant `rsync -rx` re-copy passes (also preserving SELinux xattrs on `boot/grub2`, `etc/sysconfig`, and `usr/lib/grub`).
   - `build_f45_final.sh`: strip 8.8 MB of unused dev `.map` sourcemaps from `/usr/share/cockpit/anaconda-webui/` and precompile `.pyc` bytecode for patched `pyanaconda` modules instead of forcing cold Python recompilation on Live boot.

## Non-Goals & Anti-Goals
- Do NOT break or alter any existing BlazeOS Anaconda customizations (`bztBrand`, 9 DEs, `anaconda_desktop_choice`, `anaconda_bootloader_choice`, `anaconda_bere_vault_mode`, `anaconda_usage_profile`, `BlazeFinalizeInstallationTask`, BERE Vault `PartSpec`).
- Do NOT break dual-firmware BIOS+UEFI QEMU E2E Step 7 gates (`app_id="liveinst"`, floating `>= 900x550`, Cockpit HTTP 200, dark PatternFly WebUI with blue top banner).
- Do NOT leave any hardcoded `/home/<user>` paths or unverified WebKit UI regressions.

## Approaches Considered
- **Approach A (Selected):** Customized stock Anaconda WebUI + pure-Rust WebKitGTK 6.0 host (`/usr/libexec/blaze-anaconda-webui`, Firefox fallback) + deep `pyanaconda`/`liveinst`/`webui-desktop` optimizations. Best balance of huge RAM/startup wins and 100% upstream Anaconda storage/D-Bus stability.
- **Approach B (Rejected):** Same backend optimizations with Firefox 158 default. Lowest browser risk, but leaves ~250–300 MB extra Firefox RAM overhead on 4 GB machines.
- **Approach C (Rejected):** Forking upstream `rhinstaller/anaconda-webui` React sources from scratch. High ongoing Fedora 45 rebase cost.

## Constraints
- Release version: `Blaze SolarEvolution 5.12.9` (`+0.00.1` fix/optimization release over `5.12.8`).
- Package ownership: `/usr/libexec/blaze-anaconda-webui` owned by `solarui` RPM; `/usr/bin/liveinst` and `pyanaconda/modules/payloads/payload/live_image/installation.py` classified as `fedora-config-override` in `packaging/ownership-manifest.yaml`.
- Mandatory verification: Rust unit tests, Python regression tests, `check_ownership.py`, `verify-repo.sh`, dual-firmware BIOS+UEFI QEMU E2E (`tests.e2e.run_e2e --all --firmware both`), visual screenshot inspection of WebKitGTK Anaconda WebUI, AND a live QEMU disk-installation test proving zero storage/rsync errors.
