# Optimized Customized Stock Anaconda WebUI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Restore customized stock Fedora 45 Anaconda Cockpit WebUI as the default BlazeOS installer hosted inside a lightweight pure-Rust WebKitGTK 6.0 kiosk binary (`/usr/libexec/blaze-anaconda-webui`) with deep `pyanaconda`, `liveinst`, `webui-desktop`, and ISO payload optimizations.

**Architecture:** `/usr/bin/liveinst` starts Anaconda backend (without unused Subscription/kdump modules or GeoIP hangs) and `/usr/libexec/anaconda/webui-desktop` in parallel. `webui-desktop` waits for `cockpit-ws` on `127.0.0.1:80` via 50 ms probes and launches `/usr/libexec/blaze-anaconda-webui` (`app_id="liveinst"`, dark theme, loopback-confined WebKitGTK 6.0, `DOCUMENT_VIEWER` cache model) with automatic fallback to hardened Firefox 158 when `BLAZE_WEBUI_ENGINE=firefox` or WebKit fails.

**Tech Stack:** Rust (`solar-shell` crate, GTK4 + `libwebkitgtk-6.0.so.4` dynamic FFI), Bash (`liveinst`, `webui-desktop`, `build_f45_final.sh`), Python 3.15 (`pyanaconda`), Fedora 45 RPM/DNF5, QEMU BIOS+UEFI E2E.

**Spec:** `docs/superpowers/specs/2026-12-23-optimized-anaconda-webui-design.md`

## Global Constraints
- Target release: `Blaze SolarEvolution 5.12.9` (`+0.00.1`).
- Zero `/home/<user>` paths in distributables, binaries, scripts, or `.iso.sha256`.
- Zero emojis in `README.md` or git commits; preserve existing image tags/links.
- `app_id` of installer window MUST be `liveinst` (`glib::set_prgname(Some("liveinst"))` with no D-Bus `application_id` override) and render Cockpit dark theme (`prefers-color-scheme: dark`) so Niri floating rules and E2E visual oracles pass identically on BIOS and UEFI.
- `blaze-anaconda-webui` MUST refuse running as `euid == 0` (`ROOT_EXECUTION_BLOCKED`) and confine in-WebView navigation strictly to `127.0.0.1` / `localhost` / `about:` / `blob:` / `data:`.

## Review Focus
1. **Cockpit iframe & WebSocket confinement:** WebKitGTK `decide-policy` must allow `http://127.0.0.1`, `http://localhost`, `about:blank`, `blob:`, and `data:` in `NAVIGATION_ACTION` while redirecting `extlink:` / external `http(s)` links safely via `xdg-open` and rejecting `file://` / `javascript:` popups.
2. **Cockpit startup race (`load-failed`):** If `blaze-anaconda-webui` opens before `cockpit-ws` serves HTTP 200, bounded retry (up to 15 s) reloads cleanly instead of sticking on a WebKit error page.
3. **Software GPU / VM rendering:** Under QEMU/VirtualBox (`systemd-detect-virt` or missing `/dev/dri/renderD128`), `WEBKIT_DISABLE_DMABUF_RENDERER=1` and `WEBKIT_DISABLE_COMPOSITING_MODE=1` prevent blank WebKit frames.
4. **LiveOS `rsync --inplace` + `home-reuse` & SELinux xattrs:** Main `rsync -pogAXtlHrDx --inplace` copies `/boot/grub2`, `/etc/sysconfig`, and `/usr/lib/grub` in one pass with intact `security.selinux` labels and zero KIWI re-copy passes.
5. **`blaze-installer` opt-in fix:** Fixing `GetResult` before `Finish` in `anaconda_dbus.rs` ensures even opt-in `BLAZE_NATIVE_INSTALLER=1` no longer hits `NoResultError`.

---

### Task 1: Pure-Rust WebKitGTK 6.0 Anaconda WebUI Host (`blaze-anaconda-webui`) + `anaconda_dbus.rs` Fix
**Files:**
- Create: `solarui/crates/solar-shell/src/bin/blaze_anaconda_webui.rs`
- Modify: `solarui/crates/solar-shell/Cargo.toml` (register `[[bin]] name = "blaze-anaconda-webui"`)
- Modify: `solarui/crates/solar-shell/src/anaconda_dbus.rs` (call `GetResult` before `Finish` when `fetch_result == true`)
- Test: Unit tests inside `blaze_anaconda_webui.rs` (URL policy, `extlink:` parsing, non-root guard, CLI arg parsing) + `cargo test -p solar-shell --bin blaze-anaconda-webui` inside `localhost/blaze-f45-rust:latest`.

**Interfaces:**
- Produces: `/usr/libexec/blaze-anaconda-webui [--url <loopback-url>] [--title <title>] [--help]`
  - Exit `0` on clean window close; exit `2` if `libwebkitgtk-6.0.so.4` cannot be loaded (triggers Firefox fallback in `webui-desktop`); exit `1` on root execution or invalid non-loopback URL.

- [ ] **Step 1:** Add `[[bin]] name = "blaze-anaconda-webui"` to `solarui/crates/solar-shell/Cargo.toml`.
- [ ] **Step 2:** Implement `blaze_anaconda_webui.rs` with dynamic `libwebkitgtk-6.0.so.4` FFI (`webkit_web_view_new`, `webkit_web_view_load_uri`, `webkit_web_view_get_settings`, `webkit_web_view_set_background_color`, `webkit_web_view_get_context`, `webkit_web_context_set_cache_model(ctx, 0)`, `webkit_settings_set_enable_developer_extras(s, 0)`, `decide-policy`, `load-failed` bounded retry), dark GTK4 theme + compact 32 px headerbar, `glib::set_prgname(Some("liveinst"))`, non-root check, and comprehensive unit tests.
- [ ] **Step 3:** Fix `GetResult`-before-`Finish` ordering in `solarui/crates/solar-shell/src/anaconda_dbus.rs`.
- [ ] **Step 4:** Build & test in `localhost/blaze-f45-rust:latest`, install stripped `/usr/libexec/blaze-anaconda-webui` and `/usr/bin/{solar-shell,solar-settings}`.

### Task 2: Deep Source Optimizations for `99-blazeos.conf`, `webui-desktop`, `liveinst`, `live_image/installation.py`, and `build_f45_final.sh`
**Files:**
- Modify: `blazeos_custom_apps/etc/anaconda/conf.d/99-blazeos.conf`
- Modify: `blazeos_custom_apps/usr/libexec/anaconda/webui-desktop`
- Create: `blazeos_custom_apps/usr/bin/liveinst` (optimized from F45 `anaconda-live`)
- Create: `blazeos_custom_apps/usr/lib64/python3.15/site-packages/pyanaconda/modules/payloads/payload/live_image/installation.py` (optimized from F45 `anaconda-core`)
- Modify: `build_f45_final.sh` (strip 8.8 MB `anaconda-webui/*.map`, compile `.pyc` for patched `pyanaconda` modules, validate `liveinst` & `live_image/installation.py` syntax, install `blaze-anaconda-webui`)
- Modify: `packaging/specs/solarui.spec`, `packaging/packages.json`, `packaging/ownership-manifest.yaml`

- [ ] **Step 1:** Update `99-blazeos.conf` (`forbidden_modules`, `use_geolocation = False`, empty `geolocation_provider`).
- [ ] **Step 2:** Rewrite `webui-desktop` to default to Cockpit WebUI + `/usr/libexec/blaze-anaconda-webui`, with seamless fallback to hardened Firefox 158 (`BLAZE_WEBUI_ENGINE=firefox` or WebKit exit 2) and opt-in `BLAZE_NATIVE_INSTALLER=1` for `blaze-installer`; remove redundant `pkexec` roundtrips and switch to 50 ms TCP readiness probes.
- [ ] **Step 3:** Create optimized `blazeos_custom_apps/usr/bin/liveinst` (single `modprobe -a -q`, `runuser` env import, built-in `<= 5 GiB` cgroup v2 `MemoryHigh=440M` scope).
- [ ] **Step 4:** Create optimized `pyanaconda/modules/payloads/payload/live_image/installation.py` (`--inplace` main `rsync`, single-pass `/boot/grub2`, `/etc/sysconfig`, `/usr/lib/grub` with SELinux xattrs intact, drop redundant pre-copy `os.sync()` and KIWI re-copy passes).
- [ ] **Step 5:** Update `build_f45_final.sh` and packaging metadata (`solarui.spec`, `packages.json`, `ownership-manifest.yaml`), and verify `python3 packaging/check_ownership.py`.

### Task 3: Regression Tests, E2E Process/Visual Alignment & Version Bump (`5.12.9`)
**Files:**
- Create: `tests/test_anaconda_webui_optimization.py` (verifies `99-blazeos.conf`, `liveinst`, `webui-desktop`, `live_image/installation.py`, `blaze-anaconda-webui` binary & zero dev paths)
- Modify: `tests/test_audit_regressions.py`, `tests/e2e/test_tier4_qemu_e2e.py`, `tests/e2e/test_bere_benchmark.py` (recognize `blaze-anaconda-webui` / `blaze-anaconda-` cleanly alongside `firefox`)
- Bump `5.12.8` -> `5.12.9` across OS identity, specs, `README.md`, `AGENTS.md`, Rust crates, `patched_initrd`, and tests.

### Task 4: Full Build, Verification Gate, Dual-Firmware BIOS+UEFI QEMU E2E + Live Disk Install Verification, Audit & Publish
- [ ] **Step 1:** Run all Rust + Python unit & regression tests (`check_ownership.py`, `test_anaconda_webui_optimization.py`, `test_audit_regressions.py`, `test_security_audit_regressions.py`, `test_pixel_clock_styles.py`, `test_stage5_live_budget_config.py`).
- [ ] **Step 2:** Run `packaging/build-rpms.sh` & `packaging/verify-repo.sh`.
- [ ] **Step 3:** Build `Blaze-SolarEvolution-5.12.9-RC-x86_64.iso` via `SKIP_CARGO_BUILD=1 SKIP_RPM_BUILD=1 ./build_f45_final.sh`.
- [ ] **Step 4:** Run full E2E suite `LC_ALL=tr_TR.UTF-8 python3 -m tests.e2e.run_e2e --all --firmware both` and visually inspect captured BIOS + UEFI Anaconda WebUI screenshots (confirming WebKitGTK rendered the customized BlazeOS Anaconda WebUI cleanly, dark theme, blue banner, zero glitches, AND log actual RAM PSS!).
- [ ] **Step 5:** Run a live QEMU automated installation verification (exercising our optimized `99-blazeos.conf` + `InstallFromImageTask --inplace` + `BlazeFinalizeInstallationTask` on a virtual disk) so we have 100% end-to-end installation proof!
- [ ] **Step 6:** Run independent read-only `trust-reviewer` audit (`blocker=0`), publish signed RPM repo to `gh-pages`, and commit & push `main` via HTTPS.
