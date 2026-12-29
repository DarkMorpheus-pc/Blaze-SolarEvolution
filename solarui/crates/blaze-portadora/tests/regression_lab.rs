//! Portadora 5.10.2 Three-Suite Regression Lab:
//! - Suite A: Compatibility (static, dynamic, split brace expansion, VCS, .deb, .tar.{gz,xz,zst}, Arch-only deps)
//! - Suite B: Security (ROOT_EXECUTION_BLOCKED, traversal, TOCTOU symlink race, bombs, drift, --clearenv, threat profiles)
//! - Suite C: Lifecycle & Honest Verification (install -> upgrade -> failed upgrade rollback -> remove, RpmVerificationStage)

use blaze_portadora::cil::{
    generate_arch_oci_wrapper_script, generate_bwrap_wrapper_script, install_audited_package,
    load_permission_manifest, load_registry, remove_installed_package,
    resolve_safe_runtime_socket, rollback_installed_package, save_audit_receipt, save_registry,
    write_pipe_payload_async, InstallOptions, PortadoraPaths,
};
use blaze_portadora::deps::resolve_package_dependencies;
use blaze_portadora::ir::{
    check_euid_not_root, redact_secret_values, validate_secret_env_name, AppPermissionManifest,
    AuditVerdict, BuildSystem, CompatibilityMode, InstallStrategy, PodmanStorageBackend,
    RpmVerificationStage, ThreatProfilePreset,
};
use blaze_portadora::parser::parse_aur_recipe;
use blaze_portadora::rpm_spec::{
    generate_fedora_rpm_spec_checked, generate_fedora_rpm_spec_with_report,
};
use blaze_portadora::security::{evaluate_portability, run_security_audit};
use blaze_portadora::tar_safe::{
    extract_deb_file_streaming, extract_tar_file_streaming, extract_tar_stream_to_dir,
    parse_safe_tar, ArchiveLimits,
};
use solar_common::sha256::sha256_bytes;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::io::FromRawFd;
use std::path::Path;
use std::process::{Command, Stdio};

fn build_ustar(name: &str, typeflag: u8, mode: u32, linkname: &str, data: &[u8]) -> Vec<u8> {
    let mut hdr = [0u8; 512];
    let nb = name.as_bytes();
    hdr[..nb.len().min(100)].copy_from_slice(&nb[..nb.len().min(100)]);
    hdr[100..108].copy_from_slice(format!("{:07o}\0", mode).as_bytes());
    hdr[108..116].copy_from_slice(b"0001000\0");
    hdr[116..124].copy_from_slice(b"0001000\0");
    hdr[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
    hdr[136..148].copy_from_slice(b"00000000000\0");
    for b in &mut hdr[148..156] {
        *b = b' ';
    }
    hdr[156] = typeflag;
    let lb = linkname.as_bytes();
    hdr[157..157 + lb.len().min(100)].copy_from_slice(&lb[..lb.len().min(100)]);
    hdr[257..263].copy_from_slice(b"ustar\0");
    hdr[263..265].copy_from_slice(b"00");
    let csum: u32 = hdr.iter().map(|&b| b as u32).sum();
    hdr[148..156].copy_from_slice(format!("{:06o}\0 ", csum).as_bytes());
    let mut out = hdr.to_vec();
    out.extend_from_slice(data);
    let rem = data.len() % 512;
    if rem != 0 {
        out.resize(out.len() + (512 - rem), 0);
    }
    out
}

fn finish_tar(mut raw: Vec<u8>) -> Vec<u8> {
    raw.extend_from_slice(&[0u8; 1024]);
    raw
}

fn compress_bytes(tool: &str, args: &[&str], data: &[u8]) -> Vec<u8> {
    let mut child = Command::new(tool)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn compressor");
    child.stdin.take().unwrap().write_all(data).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{tool} failed");
    out.stdout
}

fn build_ar_member(name: &str, payload: &[u8]) -> Vec<u8> {
    let mut hdr = [b' '; 60];
    let nb = name.as_bytes();
    hdr[..nb.len().min(16)].copy_from_slice(&nb[..nb.len().min(16)]);
    let sz = payload.len().to_string();
    hdr[48..48 + sz.len()].copy_from_slice(sz.as_bytes());
    hdr[58] = b'`';
    hdr[59] = b'\n';
    let mut out = hdr.to_vec();
    out.extend_from_slice(payload);
    if payload.len() % 2 == 1 {
        out.push(b'\n');
    }
    out
}

// ============================================================================
// TEST SUITE A — COMPATIBILITY
// ============================================================================

#[test]
fn suite_a_gojq_style_static_bin_selects_native_port_and_cli_strict() {
    let si = r#"
pkgbase = gojq-bin
	pkgdesc = Pure Go implementation of jq
	pkgver = 0.12.20
	pkgrel = 1
	url = https://github.com/itchyny/gojq
	arch = x86_64
	arch = aarch64
	license = MIT
	depends = glibc
	depends = libgcc
	source_x86_64 = https://github.com/itchyny/gojq/releases/download/v0.12.20/gojq_v0.12.20_linux_amd64.tar.gz
	sha256sums_x86_64 = 1111111111111111111111111111111111111111111111111111111111111111
	source_aarch64 = https://github.com/itchyny/gojq/releases/download/v0.12.20/gojq_v0.12.20_linux_arm64.tar.gz
	sha256sums_aarch64 = 2222222222222222222222222222222222222222222222222222222222222222

pkgname = gojq-bin
"#;
    let pb = r#"
pkgname=gojq-bin
pkgver=0.12.20
pkgrel=1
pkgdesc="Pure Go implementation of jq"
arch=('x86_64' 'aarch64')
url="https://github.com/itchyny/gojq"
license=('MIT')
depends=('glibc' 'libgcc')
source_x86_64=("https://github.com/itchyny/gojq/releases/download/v${pkgver}/gojq_v${pkgver}_linux_amd64.tar.gz")
sha256sums_x86_64=('1111111111111111111111111111111111111111111111111111111111111111')
source_aarch64=("https://github.com/itchyny/gojq/releases/download/v${pkgver}/gojq_v${pkgver}_linux_arm64.tar.gz")
sha256sums_aarch64=('2222222222222222222222222222222222222222222222222222222222222222')
"#;
    let ir = parse_aur_recipe(Some(si), Some(pb)).unwrap();
    let deps = resolve_package_dependencies(&ir, false);
    assert!(deps.iter().all(|d| d.source != "unmapped"), "deps={deps:?}");
    let audit = run_security_audit(&ir, Some(pb), None);
    let rep = evaluate_portability(&ir, audit, deps, vec![]);
    assert_eq!(rep.verdict, AuditVerdict::Portable);
    assert_eq!(rep.recommended_strategy, InstallStrategy::NativeIsolated);
    assert_eq!(rep.compatibility_mode, CompatibilityMode::NativePort);
    assert_eq!(rep.recommended_profile, ThreatProfilePreset::CliStrict);
}

#[test]
fn suite_a_obsidian_split_brace_expansion_and_util_linux_libs_audit_cleanly() {
    let si = r#"
pkgbase = obsidian-bin
	pkgdesc = Powerful knowledge base
	pkgver = 1.15.0
	pkgrel = 1
	url = https://obsidian.md
	arch = x86_64
	arch = aarch64
	license = custom
	depends = gtk3
	depends = util-linux-libs
	depends = nss
	source = obsidian-bin
	source = obsidian-appimage
	source = https://github.com/obsidianmd/obsidian-releases/releases/download/v1.15.0/obsidian_1.15.0_amd64.deb
	sha256sums = 1111111111111111111111111111111111111111111111111111111111111111
	sha256sums = 2222222222222222222222222222222222222222222222222222222222222222
	sha256sums = 3333333333333333333333333333333333333333333333333333333333333333

pkgname = obsidian-bin
pkgname = obsidian-appimage
"#;
    let pb = r#"
pkgbase=obsidian-bin
pkgname=("${pkgbase%-bin}-"{bin,appimage})
pkgver=1.15.0
pkgrel=1
pkgdesc="Powerful knowledge base"
arch=('x86_64' 'aarch64')
url="https://obsidian.md"
license=('custom')
depends=('gtk3' 'util-linux-libs' 'nss')
source=("${pkgbase%-bin}-"{bin,appimage} "https://github.com/obsidianmd/obsidian-releases/releases/download/v${pkgver}/obsidian_${pkgver}_amd64.deb")
sha256sums=('1111111111111111111111111111111111111111111111111111111111111111'
            '2222222222222222222222222222222222222222222222222222222222222222'
            '3333333333333333333333333333333333333333333333333333333333333333')
"#;
    let ir = parse_aur_recipe(Some(si), Some(pb)).unwrap();
    assert!(ir.drift_notes.is_empty(), "drift={:?}", ir.drift_notes);
    let deps = resolve_package_dependencies(&ir, false);
    assert!(deps.iter().all(|d| d.source != "unmapped"), "deps={deps:?}");
    let audit = run_security_audit(&ir, Some(pb), None);
    let rep = evaluate_portability(&ir, audit, deps, vec![]);
    assert_eq!(rep.verdict, AuditVerdict::Portable);
    assert_eq!(rep.recommended_profile, ThreatProfilePreset::GuiStandard);
}

#[test]
fn suite_a_localsend_deb_native_install_supports_xz_and_zst_and_maps_all_deps() {
    let tmp = tempfile::TempDir::new().unwrap();
    let paths = PortadoraPaths::from_roots(
        tmp.path().join("portadora"),
        tmp.path().join("bin"),
        tmp.path().join("applications"),
    );

    let mut inner = Vec::new();
    inner.extend_from_slice(&build_ustar("./", b'5', 0o755, "", b""));
    inner.extend_from_slice(&build_ustar("./usr/share/localsend_app/", b'5', 0o755, "", b""));
    inner.extend_from_slice(&build_ustar("./usr/bin/", b'5', 0o755, "", b""));
    inner.extend_from_slice(&build_ustar(
        "./usr/share/localsend_app/localsend_app",
        b'0',
        0o755,
        "",
        b"#!/bin/sh\necho localsend-ready\n",
    ));
    inner.extend_from_slice(&build_ustar(
        "./usr/bin/localsend_app",
        b'2',
        0o777,
        "../share/localsend_app/localsend_app",
        b"",
    ));
    let tar_raw = finish_tar(inner);

    for (member, tool, args) in [
        ("data.tar.xz", "/usr/bin/xz", vec!["-c"]),
        ("data.tar.zst", "/usr/bin/zstd", vec!["-c", "-q"]),
    ] {
        let compressed = compress_bytes(tool, &args, &tar_raw);
        let mut deb = b"!<arch>\n".to_vec();
        deb.extend_from_slice(&build_ar_member("debian-binary", b"2.0\n"));
        deb.extend_from_slice(&build_ar_member("control.tar.gz", b"ctrl"));
        deb.extend_from_slice(&build_ar_member(member, &compressed));
        let deb_path = tmp.path().join(format!("LocalSend-{member}.deb"));
        fs::write(&deb_path, &deb).unwrap();

        let out = tmp.path().join(format!("out-{member}"));
        let mut lim = ArchiveLimits::verified_payload();
        lim.min_free_disk_bytes = 0;
        let rep = extract_deb_file_streaming(&deb_path, &out, lim).unwrap();
        assert_eq!(rep.files_extracted.len(), 1);
        assert_eq!(rep.symlinks_created, 1);
    }

    // Now perform full end-to-end Strategy A install of localsend-bin from a local .deb snapshot!
    let snap = tmp.path().join("snap-localsend");
    fs::create_dir_all(&snap).unwrap();
    let zst = compress_bytes("/usr/bin/zstd", &["-c", "-q"], &tar_raw);
    let mut deb = b"!<arch>\n".to_vec();
    deb.extend_from_slice(&build_ar_member("debian-binary", b"2.0\n"));
    deb.extend_from_slice(&build_ar_member("data.tar.zst", &zst));
    fs::write(snap.join("LocalSend.deb"), &deb).unwrap();
    let digest = sha256_bytes(&deb);

    let si = format!(
        "pkgbase = localsend-bin\n\tpkgdesc = Open source cross-platform alternative to AirDrop\n\tpkgver = 1.19.1\n\tpkgrel = 1\n\turl = https://localsend.org\n\tarch = x86_64\n\tarch = aarch64\n\tlicense = Apache-2.0\n\tdepends = xdg-user-dirs\n\tdepends = libayatana-appindicator\n\tdepends = libayatana-indicator\n\tdepends = gtk3\n\tsource_x86_64 = LocalSend.deb\n\tsha256sums_x86_64 = {digest}\n\tsource_aarch64 = LocalSend.deb\n\tsha256sums_aarch64 = {digest}\n\npkgname = localsend-bin\n"
    );
    let pb = format!(
        "pkgname=localsend-bin\npkgver=1.19.1\npkgrel=1\npkgdesc='Open source cross-platform alternative to AirDrop'\narch=('x86_64' 'aarch64')\nlicense=('Apache-2.0')\ndepends=('xdg-user-dirs' 'libayatana-appindicator' 'libayatana-indicator' 'gtk3')\nsource_x86_64=('LocalSend.deb')\nsha256sums_x86_64=('{digest}')\nsource_aarch64=('LocalSend.deb')\nsha256sums_aarch64=('{digest}')\nbuild() {{\n  tar -xf data.tar.zst\n}}\n"
    );
    let ir = parse_aur_recipe(Some(&si), Some(&pb)).unwrap();
    assert_eq!(ir.build_system, BuildSystem::PrebuiltBinary);
    let deps = resolve_package_dependencies(&ir, false);
    assert!(deps.iter().all(|d| d.source != "unmapped"), "deps={deps:?}");
    let audit = run_security_audit(&ir, Some(&pb), None);
    let rep = evaluate_portability(&ir, audit, deps, vec![]);
    assert_eq!(rep.verdict, AuditVerdict::Portable);
    assert_eq!(rep.recommended_strategy, InstallStrategy::NativeIsolated);

    let rec = install_audited_package(&paths, &rep, &snap, &InstallOptions::default()).unwrap();
    assert_eq!(rec.threat_profile, ThreatProfilePreset::GuiStandard);
    let manifest = load_permission_manifest(Path::new(
        rec.permissions_manifest_path.as_deref().unwrap(),
    ))
    .unwrap();
    assert!(manifest.permissions.wayland);
    assert!(manifest.permissions.gpu);
}

#[test]
fn suite_a_vcs_git_and_arch_specific_pacman_dep_select_expected_verdicts() {
    let vcs_si = "pkgbase = fastfetch-git\n\tpkgver = 2.40.r1\n\tpkgrel = 1\n\tarch = x86_64\n\tarch = aarch64\n\tlicense = MIT\n\tmakedepends = cmake\n\tsource = git+https://github.com/fastfetch-cli/fastfetch.git\n\tsha256sums = SKIP\npkgname = fastfetch-git\n";
    let vcs_pb = "pkgname=fastfetch-git\npkgver=2.40.r1\npkgrel=1\narch=('x86_64' 'aarch64')\nmakedepends=('cmake')\nsource=('git+https://github.com/fastfetch-cli/fastfetch.git')\nsha256sums=('SKIP')\nbuild() {\n  cmake -B build\n}\n";
    let vcs_ir = parse_aur_recipe(Some(vcs_si), Some(vcs_pb)).unwrap();
    let vcs_deps = resolve_package_dependencies(&vcs_ir, false);
    let vcs_audit = run_security_audit(&vcs_ir, Some(vcs_pb), None);
    let vcs_rep = evaluate_portability(&vcs_ir, vcs_audit, vcs_deps, vec![]);
    assert_eq!(vcs_rep.verdict, AuditVerdict::NeedsReview);
    assert_eq!(vcs_rep.recommended_strategy, InstallStrategy::ArchOciSandbox);
    assert_eq!(vcs_rep.compatibility_mode, CompatibilityMode::ArchFidelity);

    let yay_si = "pkgbase = yay-bin\n\tpkgver = 12.4.2\n\tpkgrel = 1\n\tarch = x86_64\n\tarch = aarch64\n\tlicense = GPL3\n\tdepends = pacman\n\tsource = https://example.org/yay.tar.gz\n\tsha256sums = 1111111111111111111111111111111111111111111111111111111111111111\npkgname = yay-bin\n";
    let yay_pb = "pkgname=yay-bin\npkgver=12.4.2\npkgrel=1\narch=('x86_64' 'aarch64')\ndepends=('pacman')\nsource=('https://example.org/yay.tar.gz')\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\n";
    let yay_ir = parse_aur_recipe(Some(yay_si), Some(yay_pb)).unwrap();
    let yay_deps = resolve_package_dependencies(&yay_ir, false);
    assert!(yay_deps.iter().any(|d| d.arch_name == "pacman" && d.source == "unmapped"));
    let yay_audit = run_security_audit(&yay_ir, Some(yay_pb), None);
    let yay_rep = evaluate_portability(&yay_ir, yay_audit, yay_deps, vec![]);
    assert_eq!(yay_rep.recommended_strategy, InstallStrategy::ArchOciSandbox);
    assert_eq!(yay_rep.compatibility_mode, CompatibilityMode::ArchFidelity);
}

#[test]
fn suite_a_support_files_desktop_json_install_never_shadow_real_executable() {
    let tmp = tempfile::TempDir::new().unwrap();
    let paths = PortadoraPaths::from_roots(
        tmp.path().join("portadora"),
        tmp.path().join("bin"),
        tmp.path().join("applications"),
    );
    let snap = tmp.path().join("snap-zen");
    fs::create_dir_all(&snap).unwrap();

    // Build tar.xz containing zen/zen (executable) + support metadata files
    let tar_raw = finish_tar(build_ustar("zen/zen", b'0', 0o755, "", b"#!/bin/sh\necho zen-ok\n"));
    let xz_bytes = compress_bytes("/usr/bin/xz", &["-c"], &tar_raw);
    fs::write(snap.join("zen.tar.xz"), &xz_bytes).unwrap();
    let desktop_bytes = b"[Desktop Entry]\nName=Zen\n";
    let policy_bytes = b"{\"policies\":{}}\n";
    fs::write(snap.join("zen.desktop"), desktop_bytes).unwrap();
    fs::write(snap.join("policies.json"), policy_bytes).unwrap();

    let d_xz = sha256_bytes(&xz_bytes);
    let d_desk = sha256_bytes(desktop_bytes);
    let d_pol = sha256_bytes(policy_bytes);

    let si = format!(
        "pkgbase = zen-browser-bin\n\tpkgdesc = Zen Browser\n\tpkgver = 1.26b\n\tpkgrel = 1\n\turl = https://zen-browser.app\n\tarch = x86_64\n\tarch = aarch64\n\tlicense = MPL-2.0\n\tdepends = gtk3\n\tdepends = dconf\n\tdepends = dbus-glib\n\tsource = zen.desktop\n\tsource = policies.json\n\tsource = zen.tar.xz\n\tsha256sums = {d_desk}\n\tsha256sums = {d_pol}\n\tsha256sums = {d_xz}\n\npkgname = zen-browser-bin\n"
    );
    let pb = format!(
        "pkgname=zen-browser-bin\npkgver=1.26b\npkgrel=1\narch=('x86_64' 'aarch64')\nlicense=('MPL-2.0')\ndepends=('gtk3' 'dconf' 'dbus-glib')\nsource=('zen.desktop' 'policies.json' 'zen.tar.xz')\nsha256sums=('{d_desk}' '{d_pol}' '{d_xz}')\n"
    );
    let ir = parse_aur_recipe(Some(&si), Some(&pb)).unwrap();
    let deps = resolve_package_dependencies(&ir, false);
    assert!(deps.iter().all(|d| d.source != "unmapped"), "deps={deps:?}");
    let audit = run_security_audit(&ir, Some(&pb), None);
    let rep = evaluate_portability(&ir, audit, deps, vec![]);
    assert_eq!(rep.recommended_strategy, InstallStrategy::NativeIsolated);

    let rec = install_audited_package(&paths, &rep, &snap, &InstallOptions::default()).unwrap();
    let wrapper = fs::read_to_string(&rec.launchers[0]).unwrap();
    assert!(
        wrapper.contains("/zen/zen'"),
        "wrapper must target zen/zen, not policies.json or zen.desktop: {wrapper}"
    );
    assert!(!Path::new(&rec.install_root).join("bin/policies.json").exists());
    assert!(Path::new(&rec.install_root)
        .join("share/portadora-meta/policies.json")
        .is_file());
}

// ============================================================================
// TEST SUITE B — SECURITY
// ============================================================================

#[test]
fn suite_b_root_guard_blocks_euid_zero_and_live_binary_when_running_as_root() {
    let err = check_euid_not_root(0).unwrap_err();
    assert!(err.contains("ROOT_EXECUTION_BLOCKED"));
    assert!(check_euid_not_root(1000).is_ok());

    // When cargo test executes inside the root build container, verify the real CLI binary rejects root immediately!
    if unsafe { libc::geteuid() } == 0 {
        let bin = env!("CARGO_BIN_EXE_portadora");
        let tmp_home = tempfile::TempDir::new().unwrap();
        let out = Command::new(bin)
            .arg("doctor")
            .env("HOME", tmp_home.path())
            .output()
            .expect("spawn portadora binary");
        assert!(!out.status.success(), "root execution MUST fail non-zero");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("ROOT_EXECUTION_BLOCKED"),
            "expected ROOT_EXECUTION_BLOCKED on stderr, got: {stderr}"
        );
        assert!(
            !tmp_home.path().join(".local/share/portadora").exists(),
            "root execution must NOT create any portadora directory"
        );
    }
}

#[test]
fn suite_b_archive_bombs_traversal_toctou_and_metadata_exhaustion_blocked() {
    let mut lim = ArchiveLimits::verified_payload();
    lim.min_free_disk_bytes = 0;

    // 1. Real gzip decompression bomb (highly compressible zero payload > 64:1 ratio)
    let tmp = tempfile::TempDir::new().unwrap();
    let zero_tar = finish_tar(build_ustar("zero.bin", b'0', 0o644, "", &vec![0u8; 4 * 1024 * 1024]));
    let gz_bomb = compress_bytes("/usr/bin/gzip", &["-9", "-c"], &zero_tar);
    assert!(gz_bomb.len() < 16384, "gzip should compress 4 MiB zeros tightly");
    let bomb_path = tmp.path().join("bomb.tar.gz");
    fs::write(&bomb_path, &gz_bomb).unwrap();
    let mut bomb_lim = lim;
    bomb_lim.ratio_floor_bytes = 512 * 1024;
    bomb_lim.max_compression_ratio = 64;
    let err = extract_tar_file_streaming(&bomb_path, &tmp.path().join("bomb_out"), bomb_lim)
        .unwrap_err();
    assert!(
        err.to_string().contains("compression ratio cap"),
        "expected ratio bomb rejection, got: {err}"
    );

    // 2. PAX metadata exhaustion bomb
    let huge_pax = vec![b'a'; 128 * 1024];
    let pax_tar = finish_tar(build_ustar("PaxHeader/x", b'x', 0o644, "", &huge_pax));
    let mut meta_lim = lim;
    meta_lim.max_metadata_bytes = 32 * 1024;
    let err_m =
        extract_tar_stream_to_dir(&pax_tar[..], &tmp.path().join("meta_out"), meta_lim, 0)
            .unwrap_err();
    assert!(
        err_m.to_string().contains("metadata exceeded"),
        "expected metadata cap rejection, got: {err_m}"
    );

    // 3. Pre-existing symlink race target inside destination directory
    let dest = tmp.path().join("race_dest");
    let outside = tmp.path().join("outside_secret");
    fs::create_dir_all(&dest).unwrap();
    fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, dest.join("subdir")).unwrap();
    let race_tar = finish_tar(build_ustar("subdir/pwn.txt", b'0', 0o644, "", b"pwned"));
    assert!(extract_tar_stream_to_dir(&race_tar[..], &dest, lim, 0).is_err());
    assert!(!outside.join("pwn.txt").exists());
}

#[test]
fn suite_b_clearenv_secret_isolation_and_capability_boundaries() {
    let strict = AppPermissionManifest::from_preset("gojq-bin", ThreatProfilePreset::CliStrict);
    let script_strict = generate_bwrap_wrapper_script(
        "gojq-bin",
        Path::new("/app/current/gojq"),
        Path::new("/app"),
        Path::new("/data"),
        &strict,
    )
    .unwrap();
    assert!(script_strict.contains("--clearenv"));
    assert!(script_strict.contains("--unshare-net"));
    assert!(script_strict.contains("--unshare-pid"));
    assert!(script_strict.contains("--die-with-parent"));
    assert!(script_strict.contains("--proc /proc"));
    assert!(!script_strict.contains("/sys"));
    assert!(!script_strict.contains("/dev/dri/renderD"));
    assert!(!script_strict.contains("WAYLAND_DISPLAY"));

    let gui = AppPermissionManifest::from_preset("vscodium-bin", ThreatProfilePreset::GuiStandard);
    let script_gui = generate_bwrap_wrapper_script(
        "vscodium-bin",
        Path::new("/app/current/codium"),
        Path::new("/app"),
        Path::new("/data"),
        &gui,
    )
    .unwrap();
    assert!(script_gui.contains("--clearenv"));
    assert!(!script_gui.contains("--unshare-net"));
    assert!(script_gui.contains("/dev/dri/renderD*"));
    assert!(!script_gui.contains("--dev-bind /dev/dri /dev/dri"));
    assert!(script_gui.contains("WAYLAND_DISPLAY"));

    // Controlled secret injection guard rejects dangerous loader/sandbox vars
    assert!(validate_secret_env_name("GITHUB_TOKEN").is_ok());
    assert!(validate_secret_env_name("LD_PRELOAD").is_err());
    assert!(validate_secret_env_name("LD_LIBRARY_PATH").is_err());
    assert!(validate_secret_env_name("PATH").is_err());
    assert!(validate_secret_env_name("SSH_AUTH_SOCK").is_ok()); // opt-in only if user explicitly requests
    assert_eq!(
        redact_secret_values("token=ghs_1234567890 leaked", &["ghs_1234567890"]),
        "token=[REDACTED] leaked"
    );
}

#[test]
fn suite_b_spotify_like_insecure_http_and_hash_drift_remains_rejected() {
    let si = "pkgbase = spotify\n\tpkgver = 1.3.12\n\tpkgrel = 1\n\tarch = x86_64\n\tsource = http://repository.spotify.com/spotify.deb\n\tsha512sums = aaaa\npkgname = spotify\n";
    let pb = "pkgname=spotify\npkgver=1.3.12\npkgrel=1\narch=('x86_64')\nsource=('http://repository.spotify.com/spotify.deb')\nsha512sums=('bbbb')\n";
    let ir = parse_aur_recipe(Some(si), Some(pb)).unwrap();
    let audit = run_security_audit(&ir, Some(pb), None);
    let rep = evaluate_portability(&ir, audit, vec![], vec![]);
    assert_eq!(rep.verdict, AuditVerdict::Rejected);
    assert!(rep.security.findings.iter().any(|f| f.code == "INSECURE_SOURCE_SCHEME"));
    assert!(rep.security.findings.iter().any(|f| f.code == "SRCINFO_PKGBUILD_DRIFT"));
}

// ============================================================================
// TEST SUITE C — LIFECYCLE & HONEST VERIFICATION
// ============================================================================

#[test]
fn suite_c_honest_rpm_verification_stage_never_claims_built_or_verified() {
    let si = "pkgbase = cool-cli\n\tpkgdesc = Cool %(macro)\n\tpkgver = 1.2.3\n\tpkgrel = 1\n\turl = https://example.org\n\tarch = x86_64\n\tlicense = MIT\n\tdepends = glibc\n\tprovides = cool\n\tconflicts = cool-old\n\treplaces = cool-legacy\n\tsource = https://example.org/cool.tar.gz\n\tsha256sums = 1111111111111111111111111111111111111111111111111111111111111111\npkgname = cool-cli\n";
    let ir = parse_aur_recipe(Some(si), None).unwrap();
    let deps = resolve_package_dependencies(&ir, false);
    let (spec, rpm_rep) = generate_fedora_rpm_spec_with_report(&ir, &deps).unwrap();

    assert_eq!(rpm_rep.stage, RpmVerificationStage::SpecGenerated);
    assert!(rpm_rep.spec_generated);
    assert!(!rpm_rep.rpm_built, "5.10.2 MUST NOT falsely claim rpm_built");
    assert!(!rpm_rep.rpm_verified, "5.10.2 MUST NOT falsely claim rpm_verified");
    assert!(!rpm_rep.rpm_lifecycle_tested);
    assert_eq!(rpm_rep.spec_sha256.len(), 64);
    assert!(spec.contains("Provides:       cool"));
    assert!(spec.contains("Conflicts:      cool-old"));
    assert!(spec.contains("Obsoletes:      cool-legacy"));
    assert!(spec.contains("%%(macro)"));
}

#[test]
fn suite_c_full_install_upgrade_failed_upgrade_rollback_remove_lifecycle() {
    let tmp = tempfile::TempDir::new().unwrap();
    let paths = PortadoraPaths::from_roots(
        tmp.path().join("portadora"),
        tmp.path().join("bin"),
        tmp.path().join("applications"),
    );

    let make_snap = |name: &str, ver: &str, body: &[u8]| {
        let dir = tmp.path().join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("hello"), body).unwrap();
        let h = sha256_bytes(body);
        let si = format!(
            "pkgbase = hello-bin\n\tpkgdesc = Hello\n\tpkgver = {ver}\n\tpkgrel = 1\n\turl = https://example.org\n\tarch = x86_64\n\tarch = aarch64\n\tlicense = MIT\n\tsource = hello\n\tsha256sums = {h}\npkgname = hello-bin\n"
        );
        let pb = format!(
            "pkgname=hello-bin\npkgver={ver}\npkgrel=1\narch=('x86_64' 'aarch64')\nlicense=('MIT')\nsource=('hello')\nsha256sums=('{h}')\n"
        );
        let ir = parse_aur_recipe(Some(&si), Some(&pb)).unwrap();
        let audit = run_security_audit(&ir, Some(&pb), None);
        let rep = evaluate_portability(&ir, audit, vec![], vec![]);
        (dir, rep)
    };

    let (s1, r1) = make_snap("s1", "1.0.0", b"#!/bin/sh\necho v1\n");
    let rec1 = install_audited_package(&paths, &r1, &s1, &InstallOptions::default()).unwrap();
    assert_eq!(rec1.version, "1.0.0-1");

    let (s2, r2) = make_snap("s2", "2.0.0", b"#!/bin/sh\necho v2\n");
    let rec2 = install_audited_package(&paths, &r2, &s2, &InstallOptions::default()).unwrap();
    assert_eq!(rec2.version, "2.0.0-1");
    assert_eq!(rec2.previous_version.as_deref(), Some("1.0.0-1"));

    // Corrupt v3.0.0 -> install fails, v2.0.0 remains live!
    let (s3, r3) = make_snap("s3", "3.0.0", b"#!/bin/sh\necho v3\n");
    fs::write(s3.join("hello"), b"TAMPERED").unwrap();
    assert!(install_audited_package(&paths, &r3, &s3, &InstallOptions::default()).is_err());
    assert_eq!(
        load_registry(&paths).unwrap().packages["hello-bin"].version,
        "2.0.0-1"
    );

    // Explicit rollback -> back to 1.0.0-1
    let rb = rollback_installed_package(&paths, "hello-bin").unwrap();
    assert_eq!(rb.version, "1.0.0-1");

    // Default remove preserves user sandbox data; --purge-data deletes everything!
    let user_cfg = paths.apps_dir.join("hello-bin/data/config/app.conf");
    fs::write(&user_cfg, b"theme=dark\n").unwrap();
    let keep_out = remove_installed_package(&paths, "hello-bin", false).unwrap();
    assert!(keep_out.removed && !keep_out.data_purged);
    assert!(load_registry(&paths).unwrap().packages.is_empty());
    assert!(!paths.bin_dir.join("portadora-hello-bin").exists());
    assert!(!paths.apps_dir.join("hello-bin/versions").exists());
    assert!(user_cfg.is_file(), "default remove must preserve user data");

    // Reinstall & remove with purge_data=true -> zero remnants
    let _ = install_audited_package(&paths, &r2, &s2, &InstallOptions::default()).unwrap();
    let purge_out = remove_installed_package(&paths, "hello-bin", true).unwrap();
    assert!(purge_out.removed && purge_out.data_purged);
    assert!(load_registry(&paths).unwrap().packages.is_empty());
    assert!(!paths.apps_dir.join("hello-bin").exists());
    assert!(!paths.bin_dir.join("portadora-hello-bin").exists());
}

// ============================================================================
// SECURITY REGRESSION TESTS FOR ROUND-1 TRUST-REVIEWER BLOCKERS
// ============================================================================

#[test]
fn suite_b_dynamic_var_in_source_or_pkgname_cannot_bypass_confirmed_drift_rejection() {
    let si = r#"
pkgbase = victim-bin
	pkgver = 1.0.0
	pkgrel = 1
	arch = x86_64
	source = https://good.example/victim.tar.gz
	sha256sums = 1111111111111111111111111111111111111111111111111111111111111111

pkgname = victim-bin
"#;
    // Attacker injects a malicious static source alongside an unresolved `$foo` trying to downgrade drift -> NeedsReview
    let pb = r#"
pkgname=('victim-bin' "$extra_pkg")
pkgver=1.0.0
pkgrel=1
arch=('x86_64')
source=('https://evil.attacker/pwn.tar.gz' "$foo")
sha256sums=('1111111111111111111111111111111111111111111111111111111111111111')
"#;
    let ir = parse_aur_recipe(Some(si), Some(pb)).unwrap();
    assert!(
        !ir.drift_notes.is_empty(),
        "tampered static source/pkgname count MUST emit drift_notes even when $var is present"
    );
    let audit = run_security_audit(&ir, Some(pb), None);
    let rep = evaluate_portability(&ir, audit, vec![], vec![]);
    assert_eq!(rep.verdict, AuditVerdict::Rejected);
    assert!(rep
        .security
        .findings
        .iter()
        .any(|f| f.code == "SRCINFO_PKGBUILD_DRIFT"));
}

#[test]
fn suite_b_install_script_mismatch_between_srcinfo_and_pkgbuild_is_rejected() {
    let si = "pkgbase = hook-bin\n\tpkgver = 1.0\n\tpkgrel = 1\n\tarch = x86_64\n\tinstall = benign.install\n\tsource = https://example.org/a.tar.gz\n\tsha256sums = 1111111111111111111111111111111111111111111111111111111111111111\npkgname = hook-bin\n";
    let pb_evil = "pkgname=hook-bin\npkgver=1.0\npkgrel=1\narch=('x86_64')\ninstall=evil.install\nsource=('https://example.org/a.tar.gz')\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\n";
    let ir = parse_aur_recipe(Some(si), Some(pb_evil)).unwrap();
    assert!(ir.drift_notes.iter().any(|n| n.contains("install script mismatch")));
    let rep = evaluate_portability(&ir, run_security_audit(&ir, Some(pb_evil), None), vec![], vec![]);
    assert_eq!(rep.verdict, AuditVerdict::Rejected);

    let pb_dyn = pb_evil.replace("install=evil.install", "install=\"$dyn_hook\"");
    let ir_dyn = parse_aur_recipe(Some(si), Some(&pb_dyn)).unwrap();
    let rep_dyn = evaluate_portability(&ir_dyn, run_security_audit(&ir_dyn, Some(&pb_dyn), None), vec![], vec![]);
    assert_eq!(rep_dyn.verdict, AuditVerdict::Rejected);
}

#[test]
fn suite_b_malformed_pax_records_never_panic_or_overflow() {
    // 1. Short record `rec_len <= sp_rel + 1` ("1 path=x\n")
    let mut bad1 = Vec::new();
    bad1.extend_from_slice(&build_ustar("PaxHeader/x", b'x', 0o644, "", b"1 path=x\n"));
    bad1.extend_from_slice(&build_ustar("demo.txt", b'0', 0o644, "", b"ok"));
    let t1 = finish_tar(bad1);
    let parsed = parse_safe_tar(&t1).unwrap();
    assert_eq!(parsed.len(), 1);

    // 2. Huge usize::MAX record length after a valid first record (tests checked_add overflow)
    let huge_pax = format!("9 a=b\n{} path=x\n", usize::MAX);
    let mut bad2 = Vec::new();
    bad2.extend_from_slice(&build_ustar("PaxHeader/x", b'x', 0o644, "", huge_pax.as_bytes()));
    bad2.extend_from_slice(&build_ustar("demo2.txt", b'0', 0o644, "", b"ok"));
    let t2 = finish_tar(bad2);
    let tmp = tempfile::TempDir::new().unwrap();
    let mut lim = ArchiveLimits::verified_payload();
    lim.min_free_disk_bytes = 0;
    let rep = extract_tar_stream_to_dir(&t2[..], tmp.path(), lim, 0).unwrap();
    assert_eq!(rep.files_extracted.len(), 1);
}

#[test]
fn suite_b_chained_phase2_symlink_escape_is_blocked() {
    let mut lim = ArchiveLimits::verified_payload();
    lim.min_free_disk_bytes = 0;

    // Attack 1: non-canonical `..` after normal segment (`a/b/up/../../../etc/passwd`)
    let mut tar1 = Vec::new();
    tar1.extend_from_slice(&build_ustar("a/b/", b'5', 0o755, "", b""));
    tar1.extend_from_slice(&build_ustar("a/b/up", b'2', 0o777, "../..", b""));
    tar1.extend_from_slice(&build_ustar("esc", b'2', 0o777, "a/b/up/../../../etc/passwd", b""));
    let d1 = tempfile::TempDir::new().unwrap();
    assert!(extract_tar_stream_to_dir(&finish_tar(tar1)[..], d1.path(), lim, 0).is_err());

    // Attack 2: pure leading-`..` two-hop symlink chain (`a/b/c/hop1 -> ../../d` + `a/d -> ../../outside` or loop)
    let mut tar_loop = Vec::new();
    tar_loop.extend_from_slice(&build_ustar("a/", b'5', 0o755, "", b""));
    tar_loop.extend_from_slice(&build_ustar("a/l1", b'2', 0o777, "l2", b""));
    tar_loop.extend_from_slice(&build_ustar("a/l2", b'2', 0o777, "l1", b""));
    let d2 = tempfile::TempDir::new().unwrap();
    let err_loop = extract_tar_stream_to_dir(&finish_tar(tar_loop)[..], d2.path(), lim, 0).unwrap_err();
    assert!(err_loop.to_string().contains("max resolution hops"), "err={err_loop}");
    assert!(!d2.path().join("a/l1").exists(), "rolled-back symlinks must be cleaned up");
}

#[test]
fn suite_b_large_secret_pipe_payload_over_64kib_transfers_without_deadlock() {
    let mut fds = [-1i32; 2];
    assert_eq!(unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) }, 0);
    let read_fd = fds[0];
    let write_fd = fds[1];

    // 128 KiB (> Linux 64 KiB pipe buffer) must transfer cleanly without blocking/deadlocking
    let payload = vec![b'X'; 128 * 1024];
    let handle = write_pipe_payload_async(write_fd, payload.clone());

    let mut reader = unsafe { fs::File::from_raw_fd(read_fd) };
    let mut received = Vec::new();
    reader.read_to_end(&mut received).unwrap();
    handle.join().unwrap().unwrap();
    assert_eq!(received.len(), payload.len());
    assert_eq!(received, payload);
}

#[test]
fn suite_b_rollback_rejects_path_traversal_previous_version_and_extended_forbidden_env_keys() {
    for bad_key in [
        "PERL5LIB",
        "RUBYLIB",
        "GTK_MODULES",
        "QT_PLUGIN_PATH",
        "JAVA_TOOL_OPTIONS",
        "_JAVA_OPTIONS",
        "SSL_CERT_FILE",
        "CURL_CA_BUNDLE",
    ] {
        assert!(
            validate_secret_env_name(bad_key).is_err(),
            "expected {bad_key} to be blocked"
        );
    }

    let tmp = tempfile::TempDir::new().unwrap();
    let paths = PortadoraPaths::from_roots(
        tmp.path().join("portadora"),
        tmp.path().join("bin"),
        tmp.path().join("applications"),
    );
    let snap = tmp.path().join("snap");
    fs::create_dir_all(&snap).unwrap();
    let body = b"#!/bin/sh\necho ok\n";
    fs::write(snap.join("demo"), body).unwrap();
    let h = sha256_bytes(body);
    let si = format!(
        "pkgbase = demo-bin\n\tpkgver = 1.0.0\n\tpkgrel = 1\n\tarch = x86_64\n\tarch = aarch64\n\tsource = demo\n\tsha256sums = {h}\npkgname = demo-bin\n"
    );
    let pb = format!(
        "pkgname=demo-bin\npkgver=1.0.0\npkgrel=1\narch=('x86_64' 'aarch64')\nsource=('demo')\nsha256sums=('{h}')\n"
    );
    let ir = parse_aur_recipe(Some(&si), Some(&pb)).unwrap();
    let rep = evaluate_portability(&ir, run_security_audit(&ir, Some(&pb), None), vec![], vec![]);
    install_audited_package(&paths, &rep, &snap, &InstallOptions::default()).unwrap();

    // Tamper registry.json with traversal `previous_version`
    let mut reg = load_registry(&paths).unwrap();
    reg.packages.get_mut("demo-bin").unwrap().previous_version = Some("../../../../tmp".to_string());
    save_registry(&paths, &reg).unwrap();

    let err = rollback_installed_package(&paths, "demo-bin").unwrap_err();
    assert!(err.to_string().contains("Unsafe previous_version"), "err={err}");
}

#[test]
fn suite_b_runtime_socket_validator_blocks_empty_dot_traversal_symlink_and_pkgbase_drift() {
    let tmp = tempfile::TempDir::new().unwrap();
    let xrd = tmp.path().display().to_string();
    // Create a real UNIX domain socket, a regular file, and a symlink to the socket
    let real_sock = tmp.path().join("wayland-1");
    let _listener = std::os::unix::net::UnixListener::bind(&real_sock).unwrap();
    fs::write(tmp.path().join("not-a-socket"), b"x").unwrap();
    std::os::unix::fs::symlink(&real_sock, tmp.path().join("sym-wayland")).unwrap();

    // Valid real socket succeeds
    assert!(resolve_safe_runtime_socket(&xrd, "wayland-1").is_some());
    // Empty, dot, traversal, comma, regular file, symlink, and empty/relative XDG_RUNTIME_DIR MUST ALL fail!
    assert!(resolve_safe_runtime_socket(&xrd, "").is_none());
    assert!(resolve_safe_runtime_socket(&xrd, ".").is_none());
    assert!(resolve_safe_runtime_socket(&xrd, "..").is_none());
    assert!(resolve_safe_runtime_socket(&xrd, "../bus").is_none());
    assert!(resolve_safe_runtime_socket(&xrd, "wayland-1,ro").is_none());
    assert!(resolve_safe_runtime_socket(&xrd, "not-a-socket").is_none());
    assert!(resolve_safe_runtime_socket(&xrd, "sym-wayland").is_none());
    assert!(resolve_safe_runtime_socket("", "wayland-1").is_none());
    assert!(resolve_safe_runtime_socket("relative/dir", "wayland-1").is_none());

    // Extended forbidden secret keys
    assert!(validate_secret_env_name("TMPDIR").is_err());
    assert!(validate_secret_env_name("USER").is_err());

    // `pkgbase` drift in PKGBUILD is caught even when `${pkgbase}` is referenced
    let si = "pkgbase = good-base\n\tpkgver = 1.0\n\tpkgrel = 1\n\tarch = x86_64\n\tsource = https://example.org/good-base.tar.gz\n\tsha256sums = 1111111111111111111111111111111111111111111111111111111111111111\npkgname = good-base\n";
    let pb = "pkgbase=evil-base\npkgname=good-base\npkgver=1.0\npkgrel=1\narch=('x86_64')\nsource=(\"https://example.org/${pkgbase}.tar.gz\")\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\n";
    let ir = parse_aur_recipe(Some(si), Some(pb)).unwrap();
    assert!(ir.drift_notes.iter().any(|n| n.contains("pkgbase mismatch")));
    assert!(ir.drift_notes.iter().any(|n| n.contains("evil-base.tar.gz")));
}

#[test]
fn suite_b_round3_oci_pipewire_live_guard_base256_overflow_and_phase2_midloop_rollback() {
    // 1. Comma in XDG_RUNTIME_DIR rejected by socket validator
    assert!(resolve_safe_runtime_socket("/run/user/1000,ro", "wayland-1").is_none());

    // 2. ArchOciSandbox wrapper with wayland=false, pipewire=true sets XDG_RUNTIME_DIR=/run/portadora + Live ISO owner guard
    let mut pw_only = AppPermissionManifest::from_preset("audio-cli", ThreatProfilePreset::CliStrict);
    pw_only.permissions.pipewire = true;
    let script = generate_arch_oci_wrapper_script(
        "audio-cli",
        "localhost/portadora-audio-cli:1.0-1",
        "/usr/bin/audio-cli",
        Path::new("/tmp/sb-audio"),
        &pw_only,
        PodmanStorageBackend::LiveIsoVfs,
    )
    .unwrap();
    assert!(script.contains("-e XDG_RUNTIME_DIR=/run/portadora"));
    assert!(script.contains("[ ! -O \"$_d\" ]"));
    assert!(script.contains("!= *,*"));

    // 3. Oversized GNU base-256 numeric size header overflows safely with Err (no panic/wrap)
    let mut bad_hdr = [0u8; 512];
    bad_hdr[..7].copy_from_slice(b"big.bin");
    bad_hdr[100..108].copy_from_slice(b"0000644\0");
    bad_hdr[124..136].copy_from_slice(&[0x80, 0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
    bad_hdr[156] = b'0';
    for b in &mut bad_hdr[148..156] {
        *b = b' ';
    }
    let csum: u32 = bad_hdr.iter().map(|&b| b as u32).sum();
    bad_hdr[148..156].copy_from_slice(format!("{:06o}\0 ", csum).as_bytes());
    let mut raw = bad_hdr.to_vec();
    raw.extend_from_slice(&[0u8; 1024]);
    let d_ov = tempfile::TempDir::new().unwrap();
    let mut lim = ArchiveLimits::verified_payload();
    lim.min_free_disk_bytes = 0;
    let err_ov = extract_tar_stream_to_dir(&raw[..], d_ov.path(), lim, 0).unwrap_err();
    assert!(err_ov.to_string().contains("overflow"), "err={err_ov}");

    // 4. Phase 2 mid-loop error rolls back earlier created symlinks
    let mut tar_mid = Vec::new();
    tar_mid.extend_from_slice(&build_ustar("dir/", b'5', 0o755, "", b""));
    tar_mid.extend_from_slice(&build_ustar("dir/target.txt", b'0', 0o644, "", b"hi"));
    tar_mid.extend_from_slice(&build_ustar("dir/good_link", b'2', 0o777, "target.txt", b""));
    // Second symlink collides with existing regular file `dir/target.txt`, forcing mid-loop error!
    tar_mid.extend_from_slice(&build_ustar("dir/target.txt", b'2', 0o777, "good_link", b""));
    let d_mid = tempfile::TempDir::new().unwrap();
    assert!(extract_tar_stream_to_dir(&finish_tar(tar_mid)[..], d_mid.path(), lim, 0).is_err());
    assert!(
        !d_mid.path().join("dir/good_link").exists(),
        "mid-loop Phase 2 failure must roll back earlier created symlinks"
    );
}

#[test]
fn suite_b_p0_audit_lock_rejected_spec_zero_label_disable_and_external_depmap() {
    // 1. Rejected package MUST NOT emit buildable RPM .spec by default; --allow-untrusted-draft adds %{error:...}
    let si = "pkgbase = spotify-bad\n\tpkgver = 1.0\n\tpkgrel = 1\n\tarch = x86_64\n\tsource = http://insecure.example/s.deb\n\tsha256sums = SKIP\npkgname = spotify-bad\n";
    let pb = "pkgname=spotify-bad\npkgver=1.0\npkgrel=1\narch=(x86_64)\nsource=('http://insecure.example/s.deb')\nsha256sums=('SKIP')\n";
    let ir = parse_aur_recipe(Some(si), Some(pb)).unwrap();
    let audit = run_security_audit(&ir, Some(pb), None);
    let rep = evaluate_portability(&ir, audit, resolve_package_dependencies(&ir, false), vec![]);
    assert_eq!(rep.verdict, AuditVerdict::Rejected);

    let err = generate_fedora_rpm_spec_checked(&rep, false).unwrap_err();
    assert!(err.to_string().contains("SPEC_GENERATION_BLOCKED"), "err={err}");

    let (draft, draft_rep) = generate_fedora_rpm_spec_checked(&rep, true).unwrap();
    assert!(draft.contains("UNTRUSTED / NON-BUILDABLE"));
    assert!(draft.contains("%{error:UNTRUSTED / NON-BUILDABLE"));
    assert_eq!(draft_rep.build_backend, "untrusted_non_buildable_draft");

    // 2. LiveIsoVfs wrapper MUST NEVER emit --security-opt label=disable; Unavailable fails with OCI_STORAGE_UNAVAILABLE
    let vfs_script = generate_arch_oci_wrapper_script(
        "demo-oci",
        "localhost/portadora-demo-oci:1.0-1",
        "/usr/bin/demo-oci",
        Path::new("/tmp/sb-demo-oci"),
        &AppPermissionManifest::from_preset("demo-oci", ThreatProfilePreset::CliStrict),
        PodmanStorageBackend::LiveIsoVfs,
    )
    .unwrap();
    assert!(!vfs_script.contains("--security-opt label=disable"));
    assert!(generate_arch_oci_wrapper_script(
        "demo-oci",
        "localhost/portadora-demo-oci:1.0-1",
        "/usr/bin/demo-oci",
        Path::new("/tmp/sb-demo-oci"),
        &AppPermissionManifest::from_preset("demo-oci", ThreatProfilePreset::CliStrict),
        PodmanStorageBackend::Unavailable,
    )
    .unwrap_err()
    .to_string()
    .contains("OCI_STORAGE_UNAVAILABLE"));

    // 3. Audit-to-Install Integrity Lock invalidates receipt on even a 1-byte PKGBUILD change
    let tmp = tempfile::TempDir::new().unwrap();
    let paths = PortadoraPaths::from_roots(
        tmp.path().join("portadora"),
        tmp.path().join("bin"),
        tmp.path().join("apps"),
    );
    let snap_a = tmp.path().join("snap_a");
    fs::create_dir_all(&snap_a).unwrap();
    let bin = b"#!/bin/sh\necho ok\n";
    let h = sha256_bytes(bin);
    fs::write(snap_a.join("tool"), bin).unwrap();
    let si_a = format!(
        "pkgbase = lock-demo\n\tpkgver = 1.0\n\tpkgrel = 1\n\tarch = x86_64\n\tarch = aarch64\n\tdepends = libgcc\n\tsource = tool\n\tsha256sums = {h}\npkgname = lock-demo\n"
    );
    let pb_a = format!(
        "pkgname=lock-demo\npkgver=1.0\npkgrel=1\narch=(x86_64 aarch64)\ndepends=(libgcc)\nsource=(tool)\nsha256sums=({h})\npackage() {{ install -Dm755 tool \"$pkgdir/usr/bin/tool\"; }}\n"
    );
    let ir_a = parse_aur_recipe(Some(&si_a), Some(&pb_a)).unwrap();
    let rep_a = evaluate_portability(
        &ir_a,
        run_security_audit(&ir_a, Some(&pb_a), None),
        resolve_package_dependencies(&ir_a, false),
        vec![],
    );
    assert_eq!(rep_a.dep_map_version, "fedora-45-2026.12.15");
    save_audit_receipt(&paths, &rep_a.audit_fingerprint).unwrap();

    // Mutate PKGBUILD description by 1 byte -> TOCTOU MUST fail!
    let pb_b = format!("{pb_a}# mutated\n");
    let ir_b = parse_aur_recipe(Some(&si_a), Some(&pb_b)).unwrap();
    let rep_b = evaluate_portability(
        &ir_b,
        run_security_audit(&ir_b, Some(&pb_b), None),
        resolve_package_dependencies(&ir_b, false),
        vec![],
    );
    assert_ne!(
        rep_a.audit_fingerprint.fingerprint_sha256,
        rep_b.audit_fingerprint.fingerprint_sha256
    );
    let err_toctou =
        install_audited_package(&paths, &rep_b, &snap_a, &InstallOptions::default()).unwrap_err();
    assert!(
        err_toctou.to_string().contains("AUDIT_FINGERPRINT_MISMATCH"),
        "err={err_toctou}"
    );
}
