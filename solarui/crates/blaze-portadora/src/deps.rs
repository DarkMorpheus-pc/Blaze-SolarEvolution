//! Curated Arch Linux -> Fedora 45 Dependency Translation Database + optional live `dnf5` resolver.
//!
//! Splits runtime dependencies (`Requires`) from build dependencies (`BuildRequires` -> `-devel`).

use crate::ir::{DependencyResolution, PackageIr};
use std::process::Command;

struct DepEntry {
    arch: &'static str,
    fedora_runtime: &'static [&'static str],
    fedora_devel: &'static [&'static str],
}

/// Curated Arch -> Fedora 45 mapping table (~120 high-frequency desktop/CLI/game/toolchain packages).
const ARCH_TO_FEDORA45_DB: &[DepEntry] = &[
    // Core C / system libraries
    DepEntry { arch: "glibc", fedora_runtime: &["glibc"], fedora_devel: &["glibc-devel"] },
    DepEntry { arch: "libgcc", fedora_runtime: &["libgcc"], fedora_devel: &["gcc"] },
    DepEntry { arch: "gcc-libs", fedora_runtime: &["libgcc", "libstdc++"], fedora_devel: &["gcc-c++"] },
    DepEntry { arch: "util-linux-libs", fedora_runtime: &["libuuid", "libblkid", "libmount"], fedora_devel: &["libuuid-devel"] },
    DepEntry { arch: "ca-certificates", fedora_runtime: &["ca-certificates"], fedora_devel: &["ca-certificates"] },
    DepEntry { arch: "zlib", fedora_runtime: &["zlib-ng-compat"], fedora_devel: &["zlib-ng-compat-devel"] },
    DepEntry { arch: "bzip2", fedora_runtime: &["bzip2-libs"], fedora_devel: &["bzip2-devel"] },
    DepEntry { arch: "xz", fedora_runtime: &["xz-libs"], fedora_devel: &["xz-devel"] },
    DepEntry { arch: "zstd", fedora_runtime: &["libzstd"], fedora_devel: &["libzstd-devel"] },
    DepEntry { arch: "lz4", fedora_runtime: &["lz4-libs"], fedora_devel: &["lz4-devel"] },
    DepEntry { arch: "openssl", fedora_runtime: &["openssl-libs"], fedora_devel: &["openssl-devel"] },
    DepEntry { arch: "openssl-1.1", fedora_runtime: &["openssl1.1"], fedora_devel: &["openssl1.1-devel"] },
    DepEntry { arch: "gnutls", fedora_runtime: &["gnutls"], fedora_devel: &["gnutls-devel"] },
    DepEntry { arch: "curl", fedora_runtime: &["libcurl"], fedora_devel: &["libcurl-devel"] },
    DepEntry { arch: "libcurl-gnutls", fedora_runtime: &["libcurl"], fedora_devel: &["libcurl-devel"] },
    DepEntry { arch: "sqlite", fedora_runtime: &["sqlite-libs"], fedora_devel: &["sqlite-devel"] },
    DepEntry { arch: "libxml2", fedora_runtime: &["libxml2"], fedora_devel: &["libxml2-devel"] },
    DepEntry { arch: "libxslt", fedora_runtime: &["libxslt"], fedora_devel: &["libxslt-devel"] },
    DepEntry { arch: "expat", fedora_runtime: &["expat"], fedora_devel: &["expat-devel"] },
    DepEntry { arch: "libffi", fedora_runtime: &["libffi"], fedora_devel: &["libffi-devel"] },
    DepEntry { arch: "pcre2", fedora_runtime: &["pcre2"], fedora_devel: &["pcre2-devel"] },
    DepEntry { arch: "icu", fedora_runtime: &["libicu"], fedora_devel: &["libicu-devel"] },
    DepEntry { arch: "readline", fedora_runtime: &["readline"], fedora_devel: &["readline-devel"] },
    DepEntry { arch: "ncurses", fedora_runtime: &["ncurses-libs"], fedora_devel: &["ncurses-devel"] },
    DepEntry { arch: "libarchive", fedora_runtime: &["libarchive"], fedora_devel: &["libarchive-devel"] },
    DepEntry { arch: "libcap", fedora_runtime: &["libcap"], fedora_devel: &["libcap-devel"] },
    DepEntry { arch: "libseccomp", fedora_runtime: &["libseccomp"], fedora_devel: &["libseccomp-devel"] },
    DepEntry { arch: "libusb", fedora_runtime: &["libusb1"], fedora_devel: &["libusb1-devel"] },
    DepEntry { arch: "systemd", fedora_runtime: &["systemd"], fedora_devel: &["systemd-devel"] },
    DepEntry { arch: "systemd-libs", fedora_runtime: &["systemd-libs"], fedora_devel: &["systemd-devel"] },
    DepEntry { arch: "dbus", fedora_runtime: &["dbus-libs"], fedora_devel: &["dbus-devel"] },
    DepEntry { arch: "dbus-glib", fedora_runtime: &["dbus-glib"], fedora_devel: &["dbus-glib-devel"] },
    DepEntry { arch: "dconf", fedora_runtime: &["dconf"], fedora_devel: &["dconf-devel"] },
    DepEntry { arch: "polkit", fedora_runtime: &["polkit-libs"], fedora_devel: &["polkit-devel"] },
    DepEntry { arch: "libsecret", fedora_runtime: &["libsecret"], fedora_devel: &["libsecret-devel"] },
    DepEntry { arch: "nss", fedora_runtime: &["nss"], fedora_devel: &["nss-devel"] },
    DepEntry { arch: "nspr", fedora_runtime: &["nspr"], fedora_devel: &["nspr-devel"] },
    DepEntry { arch: "fuse2", fedora_runtime: &["fuse-libs"], fedora_devel: &["fuse-devel"] },
    DepEntry { arch: "fuse3", fedora_runtime: &["fuse3-libs"], fedora_devel: &["fuse3-devel"] },
    DepEntry { arch: "libnotify", fedora_runtime: &["libnotify"], fedora_devel: &["libnotify-devel"] },
    DepEntry { arch: "libappindicator-gtk3", fedora_runtime: &["libayatana-appindicator-gtk3"], fedora_devel: &["libayatana-appindicator-gtk3-devel"] },
    DepEntry { arch: "libayatana-appindicator", fedora_runtime: &["libayatana-appindicator-gtk3"], fedora_devel: &["libayatana-appindicator-gtk3-devel"] },
    DepEntry { arch: "libayatana-indicator", fedora_runtime: &["libayatana-indicator-gtk3"], fedora_devel: &["libayatana-indicator-gtk3-devel"] },
    DepEntry { arch: "libnm", fedora_runtime: &["NetworkManager-libnm"], fedora_devel: &["NetworkManager-libnm-devel"] },
    DepEntry { arch: "libevent", fedora_runtime: &["libevent"], fedora_devel: &["libevent-devel"] },
    DepEntry { arch: "libcups", fedora_runtime: &["cups-libs"], fedora_devel: &["cups-devel"] },
    DepEntry { arch: "pciutils", fedora_runtime: &["pciutils-libs"], fedora_devel: &["pciutils-devel"] },
    DepEntry { arch: "ocl-icd", fedora_runtime: &["ocl-icd"], fedora_devel: &["ocl-icd-devel"] },
    DepEntry { arch: "mime-types", fedora_runtime: &["mailcap"], fedora_devel: &["mailcap"] },
    DepEntry { arch: "mailcap", fedora_runtime: &["mailcap"], fedora_devel: &["mailcap"] },
    // Graphics, Wayland, X11, Vulkan, Mesa
    DepEntry { arch: "wayland", fedora_runtime: &["wayland-libs-client", "wayland-libs-egl"], fedora_devel: &["wayland-devel"] },
    DepEntry { arch: "wayland-protocols", fedora_runtime: &["wayland-protocols-devel"], fedora_devel: &["wayland-protocols-devel"] },
    DepEntry { arch: "libxkbcommon", fedora_runtime: &["libxkbcommon"], fedora_devel: &["libxkbcommon-devel"] },
    DepEntry { arch: "libxkbcommon-x11", fedora_runtime: &["libxkbcommon-x11"], fedora_devel: &["libxkbcommon-x11-devel"] },
    DepEntry { arch: "libx11", fedora_runtime: &["libX11"], fedora_devel: &["libX11-devel"] },
    DepEntry { arch: "libxext", fedora_runtime: &["libXext"], fedora_devel: &["libXext-devel"] },
    DepEntry { arch: "libxfixes", fedora_runtime: &["libXfixes"], fedora_devel: &["libXfixes-devel"] },
    DepEntry { arch: "libxi", fedora_runtime: &["libXi"], fedora_devel: &["libXi-devel"] },
    DepEntry { arch: "libxrandr", fedora_runtime: &["libXrandr"], fedora_devel: &["libXrandr-devel"] },
    DepEntry { arch: "libxrender", fedora_runtime: &["libXrender"], fedora_devel: &["libXrender-devel"] },
    DepEntry { arch: "libxcursor", fedora_runtime: &["libXcursor"], fedora_devel: &["libXcursor-devel"] },
    DepEntry { arch: "libxcomposite", fedora_runtime: &["libXcomposite"], fedora_devel: &["libXcomposite-devel"] },
    DepEntry { arch: "libxdamage", fedora_runtime: &["libXdamage"], fedora_devel: &["libXdamage-devel"] },
    DepEntry { arch: "libxtst", fedora_runtime: &["libXtst"], fedora_devel: &["libXtst-devel"] },
    DepEntry { arch: "libxss", fedora_runtime: &["libXScrnSaver"], fedora_devel: &["libXScrnSaver-devel"] },
    DepEntry { arch: "libsm", fedora_runtime: &["libSM"], fedora_devel: &["libSM-devel"] },
    DepEntry { arch: "libice", fedora_runtime: &["libICE"], fedora_devel: &["libICE-devel"] },
    DepEntry { arch: "libxt", fedora_runtime: &["libXt"], fedora_devel: &["libXt-devel"] },
    DepEntry { arch: "libxmu", fedora_runtime: &["libXmu"], fedora_devel: &["libXmu-devel"] },
    DepEntry { arch: "libxinerama", fedora_runtime: &["libXinerama"], fedora_devel: &["libXinerama-devel"] },
    DepEntry { arch: "libxau", fedora_runtime: &["libXau"], fedora_devel: &["libXau-devel"] },
    DepEntry { arch: "libxdmcp", fedora_runtime: &["libXdmcp"], fedora_devel: &["libXdmcp-devel"] },
    DepEntry { arch: "libxpm", fedora_runtime: &["libXpm"], fedora_devel: &["libXpm-devel"] },
    DepEntry { arch: "libxshmfence", fedora_runtime: &["libxshmfence"], fedora_devel: &["libxshmfence-devel"] },
    DepEntry { arch: "libxcb", fedora_runtime: &["libxcb"], fedora_devel: &["libxcb-devel"] },
    DepEntry { arch: "libepoxy", fedora_runtime: &["libepoxy"], fedora_devel: &["libepoxy-devel"] },
    DepEntry { arch: "startup-notification", fedora_runtime: &["startup-notification"], fedora_devel: &["startup-notification-devel"] },
    DepEntry { arch: "mesa", fedora_runtime: &["mesa-libGL", "mesa-libEGL", "mesa-libgbm"], fedora_devel: &["mesa-libGL-devel", "mesa-libEGL-devel", "mesa-libgbm-devel"] },
    DepEntry { arch: "libglvnd", fedora_runtime: &["libglvnd-glx", "libglvnd-egl"], fedora_devel: &["libglvnd-devel"] },
    DepEntry { arch: "libdrm", fedora_runtime: &["libdrm"], fedora_devel: &["libdrm-devel"] },
    DepEntry { arch: "vulkan-icd-loader", fedora_runtime: &["vulkan-loader"], fedora_devel: &["vulkan-loader-devel"] },
    DepEntry { arch: "vulkan-headers", fedora_runtime: &["vulkan-headers"], fedora_devel: &["vulkan-headers"] },
    DepEntry { arch: "libva", fedora_runtime: &["libva"], fedora_devel: &["libva-devel"] },
    // Toolkits: GTK / Qt / Electron / WebKit / Fonts
    DepEntry { arch: "glib2", fedora_runtime: &["glib2"], fedora_devel: &["glib2-devel"] },
    DepEntry { arch: "atk", fedora_runtime: &["atk"], fedora_devel: &["atk-devel"] },
    DepEntry { arch: "at-spi2-atk", fedora_runtime: &["at-spi2-atk"], fedora_devel: &["at-spi2-atk-devel"] },
    DepEntry { arch: "gtk2", fedora_runtime: &["gtk2"], fedora_devel: &["gtk2-devel"] },
    DepEntry { arch: "gtk3", fedora_runtime: &["gtk3"], fedora_devel: &["gtk3-devel"] },
    DepEntry { arch: "gtk4", fedora_runtime: &["gtk4"], fedora_devel: &["gtk4-devel"] },
    DepEntry { arch: "libadwaita", fedora_runtime: &["libadwaita"], fedora_devel: &["libadwaita-devel"] },
    DepEntry { arch: "gdk-pixbuf2", fedora_runtime: &["gdk-pixbuf2"], fedora_devel: &["gdk-pixbuf2-devel"] },
    DepEntry { arch: "cairo", fedora_runtime: &["cairo"], fedora_devel: &["cairo-devel"] },
    DepEntry { arch: "pango", fedora_runtime: &["pango"], fedora_devel: &["pango-devel"] },
    DepEntry { arch: "harfbuzz", fedora_runtime: &["harfbuzz"], fedora_devel: &["harfbuzz-devel"] },
    DepEntry { arch: "freetype2", fedora_runtime: &["freetype"], fedora_devel: &["freetype-devel"] },
    DepEntry { arch: "fontconfig", fedora_runtime: &["fontconfig"], fedora_devel: &["fontconfig-devel"] },
    DepEntry { arch: "ttf-font", fedora_runtime: &["dejavu-sans-fonts"], fedora_devel: &["dejavu-sans-fonts"] },
    DepEntry { arch: "at-spi2-core", fedora_runtime: &["at-spi2-core"], fedora_devel: &["at-spi2-core-devel"] },
    DepEntry { arch: "webkit2gtk", fedora_runtime: &["webkit2gtk4.1"], fedora_devel: &["webkit2gtk4.1-devel"] },
    DepEntry { arch: "webkit2gtk-4.1", fedora_runtime: &["webkit2gtk4.1"], fedora_devel: &["webkit2gtk4.1-devel"] },
    DepEntry { arch: "qt5-base", fedora_runtime: &["qt5-qtbase"], fedora_devel: &["qt5-qtbase-devel"] },
    DepEntry { arch: "qt5-wayland", fedora_runtime: &["qt5-qtwayland"], fedora_devel: &["qt5-qtwayland-devel"] },
    DepEntry { arch: "qt6-base", fedora_runtime: &["qt6-qtbase"], fedora_devel: &["qt6-qtbase-devel"] },
    DepEntry { arch: "qt6-declarative", fedora_runtime: &["qt6-qtdeclarative"], fedora_devel: &["qt6-qtdeclarative-devel"] },
    DepEntry { arch: "qt6-wayland", fedora_runtime: &["qt6-qtwayland"], fedora_devel: &["qt6-qtwayland-devel"] },
    DepEntry { arch: "qt6-svg", fedora_runtime: &["qt6-qtsvg"], fedora_devel: &["qt6-qtsvg-devel"] },
    DepEntry { arch: "qt6-multimedia", fedora_runtime: &["qt6-qtmultimedia"], fedora_devel: &["qt6-qtmultimedia-devel"] },
    DepEntry { arch: "hicolor-icon-theme", fedora_runtime: &["hicolor-icon-theme"], fedora_devel: &["hicolor-icon-theme"] },
    DepEntry { arch: "desktop-file-utils", fedora_runtime: &["desktop-file-utils"], fedora_devel: &["desktop-file-utils"] },
    DepEntry { arch: "xdg-utils", fedora_runtime: &["xdg-utils"], fedora_devel: &["xdg-utils"] },
    DepEntry { arch: "xdg-user-dirs", fedora_runtime: &["xdg-user-dirs"], fedora_devel: &["xdg-user-dirs"] },
    // Audio & Multimedia & Gaming
    DepEntry { arch: "alsa-lib", fedora_runtime: &["alsa-lib"], fedora_devel: &["alsa-lib-devel"] },
    DepEntry { arch: "libpulse", fedora_runtime: &["pulseaudio-libs"], fedora_devel: &["pulseaudio-libs-devel"] },
    DepEntry { arch: "pipewire", fedora_runtime: &["pipewire-libs"], fedora_devel: &["pipewire-devel"] },
    DepEntry { arch: "libpipewire", fedora_runtime: &["pipewire-libs"], fedora_devel: &["pipewire-devel"] },
    DepEntry { arch: "sdl2", fedora_runtime: &["SDL2"], fedora_devel: &["SDL2-devel"] },
    DepEntry { arch: "sdl3", fedora_runtime: &["SDL3"], fedora_devel: &["SDL3-devel"] },
    DepEntry { arch: "ffmpeg", fedora_runtime: &["ffmpeg-free"], fedora_devel: &["ffmpeg-free-devel"] },
    DepEntry { arch: "libvpx", fedora_runtime: &["libvpx"], fedora_devel: &["libvpx-devel"] },
    DepEntry { arch: "imagemagick", fedora_runtime: &["ImageMagick"], fedora_devel: &["ImageMagick-devel"] },
    DepEntry { arch: "gstreamer", fedora_runtime: &["gstreamer1"], fedora_devel: &["gstreamer1-devel"] },
    DepEntry { arch: "gst-plugins-base-libs", fedora_runtime: &["gstreamer1-plugins-base"], fedora_devel: &["gstreamer1-plugins-base-devel"] },
    DepEntry { arch: "libpng", fedora_runtime: &["libpng"], fedora_devel: &["libpng-devel"] },
    DepEntry { arch: "libjpeg-turbo", fedora_runtime: &["libjpeg-turbo"], fedora_devel: &["libjpeg-turbo-devel"] },
    DepEntry { arch: "libwebp", fedora_runtime: &["libwebp"], fedora_devel: &["libwebp-devel"] },
    DepEntry { arch: "librsvg", fedora_runtime: &["librsvg2"], fedora_devel: &["librsvg2-devel"] },
    // Toolchains, Interpreters & Build Systems
    DepEntry { arch: "base-devel", fedora_runtime: &["@development-tools"], fedora_devel: &["gcc", "gcc-c++", "make", "pkgconf-pkg-config"] },
    DepEntry { arch: "gcc", fedora_runtime: &["gcc"], fedora_devel: &["gcc", "gcc-c++"] },
    DepEntry { arch: "clang", fedora_runtime: &["clang"], fedora_devel: &["clang", "clang-devel"] },
    DepEntry { arch: "llvm", fedora_runtime: &["llvm-libs"], fedora_devel: &["llvm-devel"] },
    DepEntry { arch: "cmake", fedora_runtime: &["cmake"], fedora_devel: &["cmake"] },
    DepEntry { arch: "meson", fedora_runtime: &["meson"], fedora_devel: &["meson"] },
    DepEntry { arch: "ninja", fedora_runtime: &["ninja-build"], fedora_devel: &["ninja-build"] },
    DepEntry { arch: "pkgconf", fedora_runtime: &["pkgconf-pkg-config"], fedora_devel: &["pkgconf-pkg-config"] },
    DepEntry { arch: "pkg-config", fedora_runtime: &["pkgconf-pkg-config"], fedora_devel: &["pkgconf-pkg-config"] },
    DepEntry { arch: "rust", fedora_runtime: &["rust", "cargo"], fedora_devel: &["rust", "cargo"] },
    DepEntry { arch: "cargo", fedora_runtime: &["cargo"], fedora_devel: &["cargo", "rust"] },
    DepEntry { arch: "go", fedora_runtime: &["golang"], fedora_devel: &["golang"] },
    DepEntry { arch: "git", fedora_runtime: &["git-core"], fedora_devel: &["git-core"] },
    DepEntry { arch: "python", fedora_runtime: &["python3"], fedora_devel: &["python3-devel"] },
    DepEntry { arch: "python-build", fedora_runtime: &["python3-build"], fedora_devel: &["python3-build"] },
    DepEntry { arch: "python-installer", fedora_runtime: &["python3-installer"], fedora_devel: &["python3-installer"] },
    DepEntry { arch: "python-setuptools", fedora_runtime: &["python3-setuptools"], fedora_devel: &["python3-setuptools"] },
    DepEntry { arch: "python-wheel", fedora_runtime: &["python3-wheel"], fedora_devel: &["python3-wheel"] },
    DepEntry { arch: "python-pip", fedora_runtime: &["python3-pip"], fedora_devel: &["python3-pip"] },
    DepEntry { arch: "python-gobject", fedora_runtime: &["python3-gobject"], fedora_devel: &["python3-gobject"] },
    DepEntry { arch: "python-requests", fedora_runtime: &["python3-requests"], fedora_devel: &["python3-requests"] },
    DepEntry { arch: "nodejs", fedora_runtime: &["nodejs"], fedora_devel: &["nodejs-devel"] },
    DepEntry { arch: "npm", fedora_runtime: &["nodejs-npm"], fedora_devel: &["nodejs-npm"] },
    DepEntry { arch: "bash", fedora_runtime: &["bash"], fedora_devel: &["bash"] },
    DepEntry { arch: "sh", fedora_runtime: &["bash"], fedora_devel: &["bash"] },
    DepEntry { arch: "coreutils", fedora_runtime: &["coreutils"], fedora_devel: &["coreutils"] },
    DepEntry { arch: "libxkbfile", fedora_runtime: &["libxkbfile"], fedora_devel: &["libxkbfile-devel"] },
    DepEntry { arch: "electron", fedora_runtime: &["gtk3", "nss", "alsa-lib", "libXScrnSaver"], fedora_devel: &["nodejs"] },
];

/// Strips Arch version constraints (`foo>=1.2`, `bar=3`, `baz: description`) cleanly.
pub fn strip_arch_dep_constraint(raw: &str) -> String {
    let before_colon = raw.split(':').next().unwrap_or(raw).trim();
    let end = before_colon
        .find(|c: char| matches!(c, '>' | '<' | '='))
        .unwrap_or(before_colon.len());
    before_colon[..end].trim().to_string()
}

/// Translates a single Arch package name into Fedora 45 RPM package(s).
/// When `probe_live_dnf5` is true, falls back to `dnf5 repoquery --whatprovides` if absent from the curated DB.
pub fn translate_arch_dep(
    raw_arch_dep: &str,
    is_build_dep: bool,
    probe_live_dnf5: bool,
) -> DependencyResolution {
    let arch_name = strip_arch_dep_constraint(raw_arch_dep);
    let role = if is_build_dep { "build" } else { "runtime" }.to_string();

    if let Some(entry) = ARCH_TO_FEDORA45_DB
        .iter()
        .find(|e| e.arch.eq_ignore_ascii_case(&arch_name))
    {
        let pkgs: Vec<String> = if is_build_dep {
            entry.fedora_devel.iter().map(|s| (*s).to_string()).collect()
        } else {
            entry.fedora_runtime.iter().map(|s| (*s).to_string()).collect()
        };
        let installed = if probe_live_dnf5 {
            check_rpm_installed(&pkgs)
        } else {
            None
        };
        return DependencyResolution {
            arch_name,
            role,
            fedora_packages: pkgs,
            source: "curated_db".to_string(),
            installed_on_host: installed,
        };
    }

    if probe_live_dnf5 {
        if let Some(found) = query_dnf5_whatprovides(&arch_name) {
            let installed = check_rpm_installed(&found);
            return DependencyResolution {
                arch_name,
                role,
                fedora_packages: found,
                source: "dnf5_repoquery".to_string(),
                installed_on_host: installed,
            };
        }
    }

    // Heuristic: `python-*` in Arch -> `python3-*` in Fedora (labeled honestly as "heuristic")
    if let Some(rest) = arch_name.strip_prefix("python-") {
        let candidate = format!("python3-{rest}");
        let installed = if probe_live_dnf5 {
            check_rpm_installed(std::slice::from_ref(&candidate))
        } else {
            None
        };
        return DependencyResolution {
            arch_name,
            role,
            fedora_packages: vec![candidate],
            source: "heuristic".to_string(),
            installed_on_host: installed,
        };
    }

    DependencyResolution {
        arch_name,
        role,
        fedora_packages: Vec::new(),
        source: "unmapped".to_string(),
        installed_on_host: None,
    }
}

/// Resolves runtime (`depends`), build (`makedepends`), and test (`checkdepends`) dependencies of a `PackageIr`.
/// `optdepends` are intentionally preserved separately in `PackageIr` and NEVER promoted into required runtime deps.
pub fn resolve_package_dependencies(
    ir: &PackageIr,
    probe_live_dnf5: bool,
) -> Vec<DependencyResolution> {
    let mut out = Vec::new();
    for dep in &ir.depends {
        out.push(translate_arch_dep(dep, false, probe_live_dnf5));
    }
    for mdep in &ir.makedepends {
        out.push(translate_arch_dep(mdep, true, probe_live_dnf5));
    }
    for cdep in &ir.checkdepends {
        let mut r = translate_arch_dep(cdep, true, probe_live_dnf5);
        r.role = "check".to_string();
        out.push(r);
    }
    out
}

fn check_rpm_installed(pkgs: &[String]) -> Option<bool> {
    if pkgs.is_empty() {
        return None;
    }
    for p in pkgs {
        if p.starts_with('@') {
            continue;
        }
        let status = Command::new("/usr/bin/rpm")
            .args(["-q", "--quiet", p])
            .status()
            .ok()?;
        if !status.success() {
            return Some(false);
        }
    }
    Some(true)
}

fn query_dnf5_whatprovides(name: &str) -> Option<Vec<String>> {
    // Only allow safe RPM identifier tokens
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+'))
    {
        return None;
    }
    let out = Command::new("/usr/bin/dnf5")
        .args([
            "-q",
            "--cacheonly",
            "repoquery",
            "--qf",
            "%{name}\n",
            "--whatprovides",
            name,
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let first = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())?
        .to_string();
    Some(vec![first])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_common_arch_runtime_and_devel_deps() {
        let rt = translate_arch_dep("openssl>=3.0", false, false);
        assert_eq!(rt.arch_name, "openssl");
        assert_eq!(rt.fedora_packages, vec!["openssl-libs"]);
        assert_eq!(rt.source, "curated_db");

        let dev = translate_arch_dep("openssl", true, false);
        assert_eq!(dev.fedora_packages, vec!["openssl-devel"]);

        let qt = translate_arch_dep("qt6-base", false, false);
        assert_eq!(qt.fedora_packages, vec!["qt6-qtbase"]);

        let x11 = translate_arch_dep("libx11", false, false);
        assert_eq!(x11.fedora_packages, vec!["libX11"]);

        let py = translate_arch_dep("python-click", false, false);
        assert_eq!(py.fedora_packages, vec!["python3-click"]);

        let sd = translate_arch_dep("systemd", false, false);
        assert_eq!(sd.fedora_packages, vec!["systemd"]);
        assert_eq!(sd.source, "curated_db");

        let unknown = translate_arch_dep("arch-only-weird-lib-xyz", false, false);
        assert_eq!(unknown.source, "unmapped");
        assert!(unknown.fedora_packages.is_empty());
    }
}
