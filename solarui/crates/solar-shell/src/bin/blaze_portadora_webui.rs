//! Pure-Rust WebKitGTK 6.0 Host, In-Process `blaze-portadora` API & Cached Media Proxy.
//!
//! Replaces the legacy Python helper with a memory-safe, zero-interpreter ELF binary
//! (`/usr/libexec/blaze-portadora-webui`):
//! - Enforces `ROOT_EXECUTION_BLOCKED` on `euid == 0`.
//! - Calls `blaze_portadora` directly in-process (zero CLI flag injection, zero subprocess lag).
//! - Loopback-only (`127.0.0.1`) HTTP/1.1 server protected by `/proc/net/tcp` `ESTABLISHED`
//!   same-UID peer verification, single-use `boot_nonce`, constant-time `X-Portadora-Token`,
//!   and `HttpOnly; SameSite=Strict` cookie for authenticated `/api/media` image loads.
//! - Allowlisted `/api/media` image cache proxy (`dl.flathub.org`, `flathub.org`, `github.com`,
//!   `avatars.githubusercontent.com`, `raw.githubusercontent.com`) with 8 MiB cap, magic-byte
//!   verification, SVG script/event-handler blocking, and SHA-256 disk cache so high-res
//!   screenshots and icons load reliably even behind institutional CA networks.
//! - Embeds native `libwebkitgtk-6.0.so.4` inside a GTK4 `ApplicationWindow` with strict
//!   `decide-policy` confinement (zero Python, zero white flash).

use blaze_portadora::aur::search_aur;
use blaze_portadora::cil::{
    load_permission_manifest, load_registry, remove_installed_package, rollback_installed_package,
    run_doctor, save_audit_receipt, InstallOptions, PortadoraPaths,
};
use blaze_portadora::ir::{
    require_non_root, validate_pkg_name, AiMode, AuditVerdict, CompatibilityMode, InstallStrategy,
    PackageIr, PortabilityReport, RequestedStrategy, Severity, StageStatus, ThreatProfilePreset,
};
use blaze_portadora::rpm_build::RpmBuildOptions;
use blaze_portadora::rpm_spec::generate_fedora_rpm_spec_checked;
use blaze_portadora::{
    audit_and_build_fedora_rpm, audit_and_install_package, inspect_or_audit_package,
};
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use solar_common::persistence::atomic_write;
use solar_common::sha256::sha256_bytes;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 1024 * 1024;
const MAX_MEDIA_BYTES: usize = 8 * 1024 * 1024;
const MAX_CONCURRENT_CONNS: usize = 48;
const STOREFRONT_TTL_SECS: u64 = 600;
const APPSTREAM_DISK_TTL_SECS: u64 = 86_400;
const PORTADORA_UA: &str = "Portadora-AUR-Bridge/5.12.9";

const ALLOWED_MEDIA_HOSTS: &[&str] = &[
    "dl.flathub.org",
    "flathub.org",
    "github.com",
    "avatars.githubusercontent.com",
    "raw.githubusercontent.com",
];

const KNOWN_FLATHUB_MAP: &[(&str, &str)] = &[
    ("spotify", "com.spotify.Client"),
    ("spotify-launcher", "com.spotify.Client"),
    ("spotify-adblock", "com.spotify.Client"),
    ("obs-studio", "com.obsproject.Studio"),
    ("obs-studio-git", "com.obsproject.Studio"),
    ("obs-studio-tytan652", "com.obsproject.Studio"),
    ("visual-studio-code-bin", "com.visualstudio.code"),
    ("code", "com.visualstudio.code"),
    ("vscodium", "com.vscodium.codium"),
    ("vscodium-bin", "com.vscodium.codium"),
    ("vesktop", "dev.vencord.Vesktop"),
    ("vesktop-bin", "dev.vencord.Vesktop"),
    ("discord", "com.discordapp.Discord"),
    ("discord-canary", "com.discordapp.DiscordCanary"),
    ("zen-browser", "app.zen_browser.zen"),
    ("zen-browser-bin", "app.zen_browser.zen"),
    ("firefox", "org.mozilla.firefox"),
    ("firefox-nightly", "org.mozilla.firefox"),
    ("brave-bin", "com.brave.Browser"),
    ("brave", "com.brave.Browser"),
    ("google-chrome", "com.google.Chrome"),
    ("chromium", "org.chromium.Chromium"),
    ("blender", "org.blender.Blender"),
    ("blender-bin", "org.blender.Blender"),
    ("obsidian", "md.obsidian.Obsidian"),
    ("obsidian-bin", "md.obsidian.Obsidian"),
    ("obsidian-appimage", "md.obsidian.Obsidian"),
    ("vlc", "org.videolan.VLC"),
    ("vlc-git", "org.videolan.VLC"),
    ("telegram-desktop", "org.telegram.desktop"),
    ("telegram-desktop-bin", "org.telegram.desktop"),
    ("bitwarden", "com.bitwarden.desktop"),
    ("bitwarden-bin", "com.bitwarden.desktop"),
    ("dbeaver", "io.dbeaver.DBeaverCommunity"),
    ("kdenlive", "org.kde.kdenlive"),
    ("krita", "org.kde.krita"),
    ("gimp", "org.gimp.GIMP"),
    ("inkscape", "org.inkscape.Inkscape"),
    ("prismlauncher", "org.prismlauncher.PrismLauncher"),
    ("lutris", "net.lutris.Lutris"),
    ("heroic-games-launcher", "com.heroicgameslauncher.hgl"),
    ("heroic-games-launcher-bin", "com.heroicgameslauncher.hgl"),
    ("steam", "com.valvesoftware.Steam"),
    ("slack-desktop", "com.slack.Slack"),
    ("postman-bin", "com.getpostman.Postman"),
    ("postman", "com.getpostman.Postman"),
    ("insomnia-bin", "rest.insomnia.Insomnia"),
    ("zoom", "us.zoom.Zoom"),
    ("signal-desktop", "org.signal.Signal"),
    ("thunderbird", "org.mozilla.Thunderbird"),
    ("libreoffice-fresh", "org.libreoffice.LibreOffice"),
    ("bottles", "com.usebottles.bottles"),
    ("flatseal", "com.github.tchx84.Flatseal"),
    ("audacity", "org.audacityteam.Audacity"),
    ("handbrake", "fr.handbrake.ghb"),
    ("mpv", "io.mpv.Mpv"),
    ("qbittorrent", "org.qbittorrent.qBittorrent"),
    ("remmina", "org.remmina.Remmina"),
    ("wireshark-qt", "org.wireshark.Wireshark"),
    ("keepassxc", "org.keepassxc.KeePassXC"),
    ("nextcloud-client", "com.nextcloud.desktopclient.nextcloud"),
    ("localsend-bin", "org.localsend.localsend_app"),
    ("localsend", "org.localsend.localsend_app"),
];

const ACCENT_PALETTE: &[&str] = &[
    "#2563EB", "#0284C7", "#0D9488", "#16A34A", "#D97706", "#DC2626", "#4F46E5",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HighResScreenshot {
    id: String,
    high_res_url: String,
    preview_url: String,
    width: u32,
    height: u32,
    resolution_tier: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    caption: Option<String>,
}

#[derive(Clone, Debug)]
struct FlathubEnrichment {
    flathub_id: String,
    display_name: Option<String>,
    developer_name: Option<String>,
    long_description: Option<String>,
    icon_high_res_url: Option<String>,
    icon_fallback_url: Option<String>,
    icon_resolution_label: Option<String>,
    screenshots: Vec<HighResScreenshot>,
}

struct ServerState {
    ui_root: PathBuf,
    api_token: String,
    boot_nonce: String,
    nonce_used: Mutex<bool>,
    initial_tab: String,
    server_port: u16,
    flathub_cache: RwLock<HashMap<String, Option<FlathubEnrichment>>>,
    storefront_cache: RwLock<Option<(u64, Vec<Value>)>>,
    active_conns: AtomicUsize,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= std::hint::black_box(*x) ^ std::hint::black_box(*y);
    }
    std::hint::black_box(diff) == 0
}

fn random_hex(num_bytes: usize) -> Result<String, String> {
    let mut buf = vec![0u8; num_bytes];
    let mut filled = 0usize;
    while filled < num_bytes {
        let rc = unsafe {
            libc::getrandom(
                buf[filled..].as_mut_ptr() as *mut c_void,
                num_bytes - filled,
                0,
            )
        };
        if rc < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(format!("CSPRNG getrandom failed: {err}"));
        }
        if rc == 0 {
            return Err("CSPRNG getrandom returned 0 bytes".to_string());
        }
        filled += rc as usize;
    }
    let mut out = String::with_capacity(num_bytes * 2);
    for b in buf {
        out.push_str(&format!("{b:02x}"));
    }
    Ok(out)
}

fn ensure_private_dir_0700(dir: &Path) -> std::io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    fs::set_permissions(dir, Permissions::from_mode(0o700))?;
    Ok(())
}

fn read_regular_nofollow_capped(path: &Path, max_bytes: u64) -> Option<Vec<u8>> {
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .ok()?;
    let meta = f.metadata().ok()?;
    if !meta.is_file() || meta.len() > max_bytes {
        return None;
    }
    let mut buf = Vec::with_capacity((meta.len().min(max_bytes)) as usize);
    f.take(max_bytes.saturating_add(1)).read_to_end(&mut buf).ok()?;
    if (buf.len() as u64) > max_bytes {
        return None;
    }
    Some(buf)
}

fn xdg_config_home() -> PathBuf {
    if let Some(val) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(val);
    }
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
}

fn xdg_cache_home() -> PathBuf {
    if let Some(val) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(val);
    }
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache")
}

fn compact_home_path(p: &Path) -> String {
    let raw = p.display().to_string();
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        let home_s = PathBuf::from(home).display().to_string();
        if let Some(rest) = raw.strip_prefix(&home_s) {
            if rest.is_empty() || rest.starts_with('/') {
                return format!("~{rest}");
            }
        }
    }
    raw
}

fn prefs_path() -> PathBuf {
    xdg_config_home().join("portadora").join("webui-prefs.json")
}

fn load_prefs_theme() -> String {
    let p = prefs_path();
    if let Some(bytes) = read_regular_nofollow_capped(&p, 16 * 1024) {
        if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
            if v.get("theme").and_then(Value::as_str) == Some("light") {
                return "light".to_string();
            }
        }
    }
    "dark".to_string()
}

fn save_prefs_theme(theme: &str) -> Result<(), String> {
    let t = if theme == "light" { "light" } else { "dark" };
    let p = prefs_path();
    if let Some(parent) = p.parent() {
        ensure_private_dir_0700(parent).map_err(|e| e.to_string())?;
    }
    let payload = json!({ "theme": t }).to_string();
    atomic_write(&p, payload.as_bytes()).map_err(|e| e.to_string())
}

fn resolve_ui_dir() -> PathBuf {
    if let Some(env_dir) = std::env::var_os("BLAZE_PORTADORA_UI_DIR").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(env_dir);
        if p.is_dir() {
            return p;
        }
    }
    PathBuf::from("/usr/share/blaze-portadora-ui")
}

fn resolve_portadora_bin() -> PathBuf {
    if let Some(env_b) = std::env::var_os("BLAZE_PORTADORA_BIN").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(env_b);
        if p.is_file() {
            return p;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(sib) = exe.parent().and_then(|d| d.parent()).map(|p| p.join("bin/portadora")) {
            if sib.is_file() {
                return sib;
            }
        }
    }
    PathBuf::from("/usr/bin/portadora")
}

fn resolve_solar_shell_bin() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(sib) = exe.parent().and_then(|d| d.parent()).map(|p| p.join("bin/solar-shell")) {
            if sib.is_file() {
                return sib;
            }
        }
    }
    PathBuf::from("/usr/bin/solar-shell")
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_query_params(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(percent_decode(k), percent_decode(v));
        } else {
            map.insert(percent_decode(pair), String::new());
        }
    }
    map
}

fn extract_host_and_port(url: &str) -> Option<(String, String, Option<u16>)> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme_l = scheme.to_ascii_lowercase();
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    if authority.starts_with('[') {
        let end = authority.find(']')?;
        let host = authority[1..end].to_ascii_lowercase();
        let port = if let Some(p) = authority[end + 1..].strip_prefix(':') {
            Some(p.parse::<u16>().ok()?)
        } else {
            None
        };
        return Some((scheme_l, host, port));
    }
    if let Some((h, p)) = authority.rsplit_once(':') {
        let port = p.parse::<u16>().ok()?;
        Some((scheme_l, h.to_ascii_lowercase(), Some(port)))
    } else {
        Some((scheme_l, authority.to_ascii_lowercase(), None))
    }
}

fn is_non_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || (o[0] == 100 && (o[1] & 0xC0) == 64) // CGNAT 100.64.0.0/10
                || o[0] == 0
        }
        IpAddr::V6(v6) => {
            let segs = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (segs[0] & 0xfe00) == 0xfc00 // ULA fc00::/7
                || (segs[0] & 0xffc0) == 0xfe80 // Link-local fe80::/10
                || v6
                    .to_ipv4_mapped()
                    .is_some_and(|v4| is_non_public_ip(IpAddr::V4(v4)))
        }
    }
}

fn host_is_local_or_private(host: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if h.is_empty() || h == "localhost" || h.ends_with(".localhost") || h == "::1" || h == "0.0.0.0" {
        return true;
    }
    if let Ok(ip) = h.parse::<IpAddr>() {
        return is_non_public_ip(ip);
    }
    if let Ok(v4) = h.parse::<Ipv4Addr>() {
        return is_non_public_ip(IpAddr::V4(v4));
    }
    if let Ok(v6) = h.parse::<Ipv6Addr>() {
        return is_non_public_ip(IpAddr::V6(v6));
    }
    false
}

fn sanitize_external_url(raw: Option<&str>, fallback: &str) -> String {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return fallback.to_string();
    };
    if s.len() > 2048 || s.bytes().any(|b| b.is_ascii_control() || b == b' ' || b == b'\\') {
        return fallback.to_string();
    }
    if let Some((scheme, host, _)) = extract_host_and_port(s) {
        if (scheme == "http" || scheme == "https") && !host_is_local_or_private(&host) {
            return s.to_string();
        }
    }
    fallback.to_string()
}

fn is_allowed_media_url(url: &str) -> bool {
    if url.len() > 1024
        || url
            .bytes()
            .any(|b| b.is_ascii_control() || matches!(b, b' ' | b'[' | b']' | b'{' | b'}' | b'\\'))
    {
        return false;
    }
    let Some((scheme, host, port)) = extract_host_and_port(url) else {
        return false;
    };
    if scheme != "https" {
        return false;
    }
    if let Some(p) = port {
        if p != 443 {
            return false;
        }
    }
    ALLOWED_MEDIA_HOSTS.iter().any(|&allowed| host == allowed)
}

fn host_resolves_only_public_ips(host: &str) -> bool {
    let Ok(addrs) = (host, 443u16).to_socket_addrs() else {
        return false;
    };
    let mut saw_any = false;
    for addr in addrs {
        saw_any = true;
        if is_non_public_ip(addr.ip()) {
            return false;
        }
    }
    saw_any
}

fn resolve_redirect_url(current_url: &str, location: &str) -> Option<String> {
    let loc = location.trim();
    if loc.is_empty() || loc.bytes().any(|b| b.is_ascii_control()) {
        return None;
    }
    if loc.starts_with("https://") {
        return Some(loc.to_string());
    }
    if loc.starts_with('/') && !loc.starts_with("//") {
        let (_, host, _) = extract_host_and_port(current_url)?;
        return Some(format!("https://{host}{loc}"));
    }
    None
}

fn proxy_media_url(raw: &str) -> String {
    if is_allowed_media_url(raw) {
        format!("/api/media?url={}", percent_encode(raw))
    } else {
        String::new()
    }
}

fn sniff_safe_image_mime(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.len() < 8 {
        return None;
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(("image/png", "png"));
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(("image/jpeg", "jpg"));
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("image/webp", "webp"));
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(("image/gif", "gif"));
    }
    // Check sanitized SVG (block scripts / namespaced scripts / entity obfuscation / data: / event handlers / foreignObject)
    if let Ok(txt) = std::str::from_utf8(bytes) {
        let trimmed = txt.trim_start();
        let low = trimmed.to_ascii_lowercase();
        if (low.starts_with("<svg") || (low.starts_with("<?xml") && low.contains("<svg")))
            && !low.contains("<script")
            && !low.contains(":script")
            && !low.contains("javascript:")
            && !low.contains("vbscript:")
            && !low.contains("data:")
            && !low.contains("&#")
            && !low.contains("foreignobject")
            && !has_svg_event_handler(&low)
        {
            return Some(("image/svg+xml", "svg"));
        }
    }
    None
}

fn has_svg_event_handler(lower_svg: &str) -> bool {
    let bytes = lower_svg.as_bytes();
    for i in 0..bytes.len().saturating_sub(4) {
        let prev_is_delim = !bytes[i].is_ascii_alphanumeric() && bytes[i] != b'-' && bytes[i] != b'_';
        if prev_is_delim
            && bytes[i + 1] == b'o'
            && bytes[i + 2] == b'n'
            && bytes[i + 3].is_ascii_alphabetic()
        {
            // Look ahead for '=' within attribute name (catches both ` onload=` and `"onload=`)
            let mut j = i + 3;
            while j < bytes.len() && bytes[j].is_ascii_alphabetic() && j - i < 24 {
                j += 1;
            }
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'=' {
                return true;
            }
        }
    }
    false
}

/// Hop-by-hop HTTPS fetch using `/usr/bin/curl` WITHOUT `-L` (`--location`), re-validating
/// `ALLOWED_MEDIA_HOSTS` and non-private DNS IPs on every single redirect hop, and passing
/// `--globoff` to prevent curl URL glob expansion DoS.
fn fetch_curl_bytes(url: &str, max_bytes: usize, timeout_secs: u64) -> Option<Vec<u8>> {
    let mut current = url.to_string();
    for _hop in 0..=4 {
        if !is_allowed_media_url(&current) {
            return None;
        }
        let (_, host, _) = extract_host_and_port(&current)?;
        if !host_resolves_only_public_ips(&host) {
            return None;
        }
        let out = Command::new("/usr/bin/curl")
            .args([
                "-sS",
                "--globoff",
                "--proto",
                "=https",
                "--connect-timeout",
                "4",
                "--max-time",
                &timeout_secs.to_string(),
                "--max-filesize",
                &max_bytes.to_string(),
                "-i",
                "-A",
                PORTADORA_UA,
                "--",
                &current,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() || out.stdout.is_empty() {
            return None;
        }
        let mut remaining = out.stdout.as_slice();
        let (code, head_str, body) = loop {
            let sep_pos = remaining
                .windows(4)
                .position(|w| w == b"\r\n\r\n")
                .map(|p| (p, 4usize))
                .or_else(|| remaining.windows(2).position(|w| w == b"\n\n").map(|p| (p, 2usize)))?;
            let hstr = std::str::from_utf8(&remaining[..sep_pos.0]).ok()?;
            let rest = &remaining[sep_pos.0 + sep_pos.1..];
            let status_line = hstr.lines().next()?.trim();
            let c: u16 = status_line.split_whitespace().nth(1)?.parse().ok()?;
            // Skip proxy CONNECT 200 ("Connection established") or 1xx interim responses when another HTTP block follows.
            let is_interim = (100..200).contains(&c)
                || (c == 200
                    && status_line.to_ascii_lowercase().contains("connection established")
                    && rest.starts_with(b"HTTP/"));
            if is_interim && rest.starts_with(b"HTTP/") {
                remaining = rest;
                continue;
            }
            break (c, hstr, rest);
        };
        let mut lines = head_str.lines();
        let _ = lines.next();
        if (300..400).contains(&code) {
            let loc = lines.find_map(|l| {
                let (k, v) = l.split_once(':')?;
                if k.trim().eq_ignore_ascii_case("location") {
                    Some(v.trim())
                } else {
                    None
                }
            })?;
            current = resolve_redirect_url(&current, loc)?;
            continue;
        }
        if code != 200 || body.is_empty() || body.len() > max_bytes {
            return None;
        }
        return Some(body.to_vec());
    }
    None
}

fn fetch_cached_media(url: &str) -> Option<(Vec<u8>, &'static str)> {
    if !is_allowed_media_url(url) {
        return None;
    }
    let cache_dir = xdg_cache_home().join("portadora").join("media");
    let _ = ensure_private_dir_0700(&cache_dir);
    let key = sha256_bytes(url.as_bytes());
    for ext in ["png", "jpg", "webp", "gif", "svg"] {
        let p = cache_dir.join(format!("{key}.{ext}"));
        if let Some(buf) = read_regular_nofollow_capped(&p, MAX_MEDIA_BYTES as u64) {
            if let Some((mime, _)) = sniff_safe_image_mime(&buf) {
                return Some((buf, mime));
            }
        }
    }

    let bytes = fetch_curl_bytes(url, MAX_MEDIA_BYTES, 10)?;
    let (mime, ext) = sniff_safe_image_mime(&bytes)?;
    let dst = cache_dir.join(format!("{key}.{ext}"));
    let _ = atomic_write(&dst, &bytes);
    Some((bytes, mime))
}

fn normalize_pkg_name(raw: &str) -> String {
    let mut s = raw.trim().to_ascii_lowercase();
    for pref in ["lib32-", "python-", "mingw-w64-"] {
        if let Some(stripped) = s.strip_prefix(pref) {
            s = stripped.to_string();
        }
    }
    let suffixes = [
        "-bin", "-git", "-hg", "-svn", "-bzr", "-nightly", "-beta", "-alpha", "-rc", "-preview",
        "-devel", "-dev", "-launcher", "-desktop", "-client", "-appimage", "-wayland", "-x11",
        "-qt5", "-qt6", "-gtk", "-fresh",
    ];
    loop {
        let mut changed = false;
        for suf in suffixes {
            if let Some(stripped) = s.strip_suffix(suf) {
                if !stripped.is_empty() {
                    s = stripped.to_string();
                    changed = true;
                    break;
                }
            }
        }
        if !changed {
            break;
        }
    }
    if s.is_empty() {
        raw.trim().to_ascii_lowercase()
    } else {
        s
    }
}

fn resolve_known_flathub_id(pkg_name: &str, explicit: Option<&str>) -> Option<String> {
    if let Some(e) = explicit.filter(|s| !s.is_empty()) {
        return Some(e.to_string());
    }
    let low = pkg_name.trim().to_ascii_lowercase();
    if let Some(&(_, id)) = KNOWN_FLATHUB_MAP.iter().find(|&&(k, _)| k == low) {
        return Some(id.to_string());
    }
    let norm = normalize_pkg_name(&low);
    KNOWN_FLATHUB_MAP
        .iter()
        .find(|&&(k, _)| k == norm)
        .map(|&(_, id)| id.to_string())
}

fn pick_accent(pkg_name: &str) -> &'static str {
    let mut h: u32 = 0;
    for b in pkg_name.bytes() {
        h = h.wrapping_mul(31).wrapping_add(b as u32);
    }
    ACCENT_PALETTE[(h as usize) % ACCENT_PALETTE.len()]
}

fn infer_category(name: &str, desc: &str) -> &'static str {
    let hay = format!("{name} {desc}").to_ascii_lowercase();
    let has_any = |needles: &[&str]| needles.iter().any(|n| hay.contains(n));
    if has_any(&["game", "steam", "lutris", "minecraft", "prism", "wine", "proton", "heroic", "vulkan", "gpu", "nvidia", "mesa", "shader"]) {
        if has_any(&["nvidia", "driver", "kernel", "dkms", "firmware", "bwrap", "podman", "systemd"]) {
            return "system";
        }
        return "gaming";
    }
    if has_any(&["security", "vpn", "password", "bitwarden", "keepass", "wireshark", "crypt", "cipher", "firewall", "auth"]) {
        return "security";
    }
    if has_any(&["audio", "video", "music", "spotify", "vlc", "obs", "mpv", "media", "blender", "krita", "gimp", "kdenlive", "inkscape", "sound"]) {
        return "multimedia";
    }
    if has_any(&["code", "ide", "editor", "git", "docker", "cli", "terminal", "rust", "go", "python", "db", "postman", "insomnia", "grep", "btop", "nvim", "neovim", "jq", "fzf"]) {
        return "devtools";
    }
    if has_any(&["driver", "kernel", "system", "cpu", "disk", "wayland", "x11", "lib32", "opencl", "utils"]) {
        return "system";
    }
    "productivity"
}

fn github_owner_avatar(url: Option<&str>) -> Option<String> {
    let u = url?;
    let rest = u
        .strip_prefix("https://github.com/")
        .or_else(|| u.strip_prefix("http://github.com/"))?;
    let owner = rest.split('/').next()?;
    if owner.is_empty()
        || !owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return None;
    }
    Some(format!("https://github.com/{owner}.png?size=512"))
}

fn resolution_tier(w: u32, h: u32) -> String {
    let m = w.max(h);
    if m >= 3840 {
        format!("{w}×{h} 4K UHD")
    } else if m >= 2560 {
        format!("{w}×{h} QHD")
    } else if m >= 1920 {
        format!("{w}×{h} Full HD")
    } else if m >= 1200 {
        format!("{w}×{h} HD+")
    } else {
        format!("{w}×{h}")
    }
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    let mut last_space = true;
    for ch in input.chars() {
        if ch == '<' {
            in_tag = true;
            if !last_space {
                out.push(' ');
                last_space = true;
            }
            continue;
        }
        if ch == '>' {
            in_tag = false;
            continue;
        }
        if !in_tag {
            if ch.is_whitespace() {
                if !last_space {
                    out.push(' ');
                    last_space = true;
                }
            } else {
                out.push(ch);
                last_space = false;
            }
        }
    }
    out.trim().to_string()
}

fn parse_flathub_appstream_json(data: &Value) -> Option<FlathubEnrichment> {
    let id = data.get("id")?.as_str()?.to_string();
    let raw_icon = data.get("icon").and_then(Value::as_str);
    let (icon_hi, icon_fb, icon_lbl) = if let Some(ic) = raw_icon.filter(|u| is_allowed_media_url(u)) {
        let p = proxy_media_url(ic);
        let lbl = if ic.ends_with(".svg") {
            "Vektör SVG"
        } else if ic.contains("128x128@2") {
            "256×256 Retina"
        } else {
            "128×128 HD"
        };
        (Some(p.clone()), Some(p), Some(lbl.to_string()))
    } else {
        (None, None, None)
    };

    let mut screenshots = Vec::new();
    if let Some(arr) = data.get("screenshots").and_then(Value::as_array) {
        for (idx, shot) in arr.iter().take(6).enumerate() {
            let Some(sizes) = shot.get("sizes").and_then(Value::as_array) else {
                continue;
            };
            let mut parsed: Vec<(u64, u8, u32, u32, String)> = Vec::new();
            for s in sizes {
                let Some(src) = s.get("src").and_then(Value::as_str) else {
                    continue;
                };
                if !is_allowed_media_url(src) {
                    continue;
                }
                let w = s
                    .get("width")
                    .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|x| x.parse().ok())))
                    .unwrap_or(0) as u32;
                let h = s
                    .get("height")
                    .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|x| x.parse().ok())))
                    .unwrap_or(0) as u32;
                if w > 0 && h > 0 {
                    let area = (w as u64).saturating_mul(h as u64);
                    let is_orig = u8::from(src.contains("_orig."));
                    parsed.push((area, is_orig, w, h, src.to_string()));
                }
            }
            if parsed.is_empty() {
                continue;
            }
            parsed.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
            let (_, _, hw, hh, ref hsrc) = parsed[0];
            let psrc = parsed
                .iter()
                .find(|x| x.2 >= 700 && x.2 <= 1400)
                .map(|x| x.4.as_str())
                .unwrap_or(hsrc.as_str());
            screenshots.push(HighResScreenshot {
                id: format!("shot-{}", idx + 1),
                high_res_url: proxy_media_url(hsrc),
                preview_url: proxy_media_url(psrc),
                width: hw,
                height: hh,
                resolution_tier: resolution_tier(hw, hh),
                caption: shot
                    .get("caption")
                    .and_then(Value::as_str)
                    .map(|c| c.trim().to_string())
                    .filter(|c| !c.is_empty()),
            });
        }
    }

    let long_description = data
        .get("description")
        .and_then(Value::as_str)
        .map(strip_html_tags)
        .filter(|s| !s.is_empty());

    Some(FlathubEnrichment {
        flathub_id: id,
        display_name: data.get("name").and_then(Value::as_str).map(ToString::to_string),
        developer_name: data
            .get("developer_name")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        long_description,
        icon_high_res_url: icon_hi,
        icon_fallback_url: icon_fb,
        icon_resolution_label: icon_lbl,
        screenshots,
    })
}

fn get_flathub_enrichment(state: &ServerState, app_id: &str) -> Option<FlathubEnrichment> {
    if let Ok(guard) = state.flathub_cache.read() {
        if let Some(hit) = guard.get(app_id) {
            return hit.clone();
        }
    }

    // Check 24h disk cache first for instant startup (0700 dir, O_NOFOLLOW + 1 MiB cap)
    let cache_dir = xdg_cache_home().join("portadora").join("appstream");
    let _ = ensure_private_dir_0700(&cache_dir);
    let key = sha256_bytes(app_id.as_bytes());
    let cache_file = cache_dir.join(format!("{key}.json"));
    let mut raw_json: Option<Value> = None;

    if let Ok(meta) = fs::symlink_metadata(&cache_file) {
        if !meta.file_type().is_symlink() && meta.is_file() {
            let fresh = meta
                .modified()
                .ok()
                .and_then(|m| m.elapsed().ok())
                .map(|e| e.as_secs() < APPSTREAM_DISK_TTL_SECS)
                .unwrap_or(false);
            if fresh {
                if let Some(bytes) = read_regular_nofollow_capped(&cache_file, 1024 * 1024) {
                    raw_json = serde_json::from_slice::<Value>(&bytes).ok();
                }
            }
        }
    }

    if raw_json.is_none() {
        let url = format!("https://flathub.org/api/v2/appstream/{}", percent_encode(app_id));
        if let Some(bytes) = fetch_curl_bytes(&url, 1024 * 1024, 6) {
            if let Ok(val) = serde_json::from_slice::<Value>(&bytes) {
                let _ = atomic_write(&cache_file, &bytes);
                raw_json = Some(val);
            }
        }
    }

    let enriched = raw_json.as_ref().and_then(parse_flathub_appstream_json);
    if let Ok(mut guard) = state.flathub_cache.write() {
        guard.insert(app_id.to_string(), enriched.clone());
    }
    enriched
}

fn enrich_package_json(state: &ServerState, mut pkg: Value) -> Value {
    let name = pkg.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let explicit_fid = pkg.get("flathubId").and_then(Value::as_str).map(ToString::to_string);
    let url = pkg.get("url").and_then(Value::as_str).map(ToString::to_string);

    let fh = resolve_known_flathub_id(&name, explicit_fid.as_deref())
        .and_then(|fid| get_flathub_enrichment(state, &fid));
    let gh_avatar = github_owner_avatar(url.as_deref()).map(|u| proxy_media_url(&u));

    if let Some(obj) = pkg.as_object_mut() {
        // Rewrite any raw iconHighResUrl / iconFallbackUrl through /api/media proxy
        if let Some(cur_hi) = obj.get("iconHighResUrl").and_then(Value::as_str).map(ToString::to_string) {
            if cur_hi.starts_with("https://") {
                let proxied = proxy_media_url(&cur_hi);
                if !proxied.is_empty() {
                    obj.insert("iconHighResUrl".to_string(), Value::String(proxied));
                }
            }
        }
        if let Some(cur_fb) = obj.get("iconFallbackUrl").and_then(Value::as_str).map(ToString::to_string) {
            if cur_fb.starts_with("https://") {
                let proxied = proxy_media_url(&cur_fb);
                if !proxied.is_empty() {
                    obj.insert("iconFallbackUrl".to_string(), Value::String(proxied));
                }
            }
        }

        if let Some(fh_data) = fh {
            obj.insert("flathubId".to_string(), Value::String(fh_data.flathub_id));
            let cur_disp = obj.get("displayName").and_then(Value::as_str).unwrap_or("");
            if cur_disp == name {
                if let Some(dn) = fh_data.display_name {
                    obj.insert("displayName".to_string(), Value::String(dn));
                }
            }
            if obj.get("developerName").and_then(Value::as_str).is_none() {
                if let Some(dev) = fh_data.developer_name {
                    obj.insert("developerName".to_string(), Value::String(dev));
                }
            }
            if obj.get("longDescription").and_then(Value::as_str).is_none() {
                if let Some(ld) = fh_data.long_description {
                    obj.insert("longDescription".to_string(), Value::String(ld));
                }
            }
            if let Some(hi) = fh_data.icon_high_res_url {
                obj.insert("iconHighResUrl".to_string(), Value::String(hi));
            } else if obj.get("iconHighResUrl").is_none() {
                if let Some(ref gh) = gh_avatar {
                    obj.insert("iconHighResUrl".to_string(), Value::String(gh.clone()));
                }
            }
            if let Some(fb) = fh_data.icon_fallback_url {
                obj.insert("iconFallbackUrl".to_string(), Value::String(fb));
            } else if obj.get("iconFallbackUrl").is_none() {
                if let Some(ref gh) = gh_avatar {
                    obj.insert("iconFallbackUrl".to_string(), Value::String(gh.clone()));
                }
            }
            if let Some(lbl) = fh_data.icon_resolution_label {
                obj.insert("iconResolutionLabel".to_string(), Value::String(lbl));
            }
            if !fh_data.screenshots.is_empty() {
                if let Ok(shots_val) = serde_json::to_value(&fh_data.screenshots) {
                    obj.insert("screenshots".to_string(), shots_val);
                }
            }
        } else if obj.get("iconHighResUrl").is_none() {
            if let Some(gh) = gh_avatar {
                obj.insert("iconHighResUrl".to_string(), Value::String(gh.clone()));
                obj.insert("iconFallbackUrl".to_string(), Value::String(gh));
                obj.insert(
                    "iconResolutionLabel".to_string(),
                    Value::String("512×512 GitHub HD".to_string()),
                );
            }
        }
    }
    pkg
}

fn curated_storefront_seed() -> Vec<Value> {
    vec![
        json!({
            "name": "zen-browser-bin",
            "packageBase": "zen-browser-bin",
            "displayName": "Zen Browser",
            "version": "1.10.3b-1",
            "description": "Odaklanma, gizlilik ve dikey çalışma alanları için tasarlanmış modern Firefox tabanlı tarayıcı",
            "longDescription": "Zen Browser; dikey sekme grupları, bölünmüş ekran görünümü ve donanım hızlandırmalı Wayland desteğiyle Fedora 45 üzerinde bwrap ağ/portal izolasyonu altında çalışır.",
            "url": "https://github.com/zen-browser/desktop",
            "votes": 642,
            "popularity": 28.4,
            "maintainer": "zen-team",
            "license": "MPL-2.0",
            "lastModified": 1765400000,
            "outOfDate": null,
            "category": "productivity",
            "flathubId": "app.zen_browser.zen",
            "developerName": "Zen Team",
            "accentHex": "#2563EB",
            "iconHighResUrl": "https://github.com/zen-browser.png?size=512",
            "iconFallbackUrl": "https://github.com/zen-browser.png?size=256",
            "iconResolutionLabel": "512×512 HD",
            "screenshots": [],
            "depends": ["gtk3", "nss", "alsa-lib", "libxtst", "libdrm", "mesa"],
            "featuredKicker": "ÖNE ÇIKAN İZOLE PAKET",
            "featuredHeadline": "Zen Browser ile İzole Web Deneyimi",
            "featuredSubtitle": "Wayland yerel pencereleme ve rootless Portadora profili ile sıfır sistem kirliliği",
            "portabilityPreviewScore": 94
        }),
        json!({
            "name": "obs-studio-git",
            "packageBase": "obs-studio-git",
            "displayName": "OBS Studio",
            "version": "31.0.2-1",
            "description": "PipeWire ekran yakalama ve Vulkan/VAAPI donanım kodlamalı açık kaynak yayın stüdyosu",
            "longDescription": "Canlı yayın ve yüksek bit hızlı ekran kaydı için endüstri standardı. Portadora GUI profili ile /dev/dri erişimi kontrollü sağlanırken ana dosya sistemi salt-okunur kalır.",
            "url": "https://github.com/obsproject/obs-studio",
            "votes": 814,
            "popularity": 19.6,
            "maintainer": "tytan652",
            "license": "GPL-2.0-or-later",
            "lastModified": 1765800000,
            "outOfDate": null,
            "category": "multimedia",
            "flathubId": "com.obsproject.Studio",
            "developerName": "OBS Project",
            "accentHex": "#0284C7",
            "iconHighResUrl": "https://github.com/obsproject.png?size=512",
            "iconFallbackUrl": "https://github.com/obsproject.png?size=256",
            "iconResolutionLabel": "512×512 HD",
            "screenshots": [],
            "depends": ["qt6-base", "ffmpeg", "pipewire", "libdrm", "vulkan-icd-loader", "zlib"],
            "featuredKicker": "DONANIM HIZLANDIRMALI STÜDYO",
            "featuredHeadline": "OBS Studio — PipeWire & Vulkan Hazır",
            "featuredSubtitle": "Fedora 45 multimedya çözücüleriyle gerçek deterministik bağımlılık eşlemesi",
            "portabilityPreviewScore": 86
        }),
        json!({
            "name": "vesktop-bin",
            "packageBase": "vesktop-bin",
            "displayName": "Vesktop",
            "version": "1.5.6-1",
            "description": "Wayland ekran paylaşımı ve PipeWire ses yönlendirmesi düzeltilmiş hafif Discord istemcisi",
            "longDescription": "Linux masaüstleri için optimize edilmiş, düşük bellek tüketimli ve yerleşik Wayland sesli ekran paylaşımı sunan topluluk istemcisi.",
            "url": "https://github.com/Vencord/Vesktop",
            "votes": 739,
            "popularity": 34.1,
            "maintainer": "Vendicated",
            "license": "GPL-3.0-only",
            "lastModified": 1766100000,
            "outOfDate": null,
            "category": "productivity",
            "flathubId": "dev.vencord.Vesktop",
            "developerName": "Vencord",
            "accentHex": "#4F46E5",
            "iconHighResUrl": "https://github.com/Vencord.png?size=512",
            "iconFallbackUrl": "https://github.com/Vencord.png?size=256",
            "iconResolutionLabel": "512×512 HD",
            "screenshots": [],
            "depends": ["gtk3", "nss", "alsa-lib", "libnotify", "pipewire", "xdg-utils"],
            "featuredKicker": "TOPLULUK FAVORİSİ",
            "featuredHeadline": "Vesktop — Kusursuz Linux Ses & Ekran Paylaşımı",
            "featuredSubtitle": "Bubblewrap sandbox içinde sadece XDG Portal izinleriyle güvenli iletişim",
            "portabilityPreviewScore": 95
        }),
        json!({
            "name": "vscodium-bin",
            "packageBase": "vscodium-bin",
            "displayName": "VSCodium",
            "version": "1.99.2-1",
            "description": "Telemetrisiz, tamamen açık kaynaklı Visual Studio Code derlemesi",
            "url": "https://github.com/VSCodium/vscodium",
            "votes": 1480,
            "popularity": 36.4,
            "maintainer": "vscodium",
            "license": "MIT",
            "lastModified": 1766200000,
            "outOfDate": null,
            "category": "devtools",
            "flathubId": "com.vscodium.codium",
            "developerName": "VSCodium",
            "accentHex": "#0284C7",
            "iconHighResUrl": "https://github.com/VSCodium.png?size=512",
            "screenshots": [],
            "depends": ["glibc", "gtk3", "nss", "alsa-lib", "libnotify", "libxss"],
            "portabilityPreviewScore": 96
        }),
        json!({
            "name": "visual-studio-code-bin",
            "packageBase": "visual-studio-code-bin",
            "displayName": "Visual Studio Code",
            "version": "1.99.2-1",
            "description": "Gelişmiş hata ayıklama, Git entegrasyonu ve uzantı ekosistemine sahip kod düzenleyici",
            "url": "https://github.com/microsoft/vscode",
            "votes": 3190,
            "popularity": 39.2,
            "maintainer": "dcelasun",
            "license": "LicenseRef-Microsoft",
            "lastModified": 1766200000,
            "outOfDate": null,
            "category": "devtools",
            "flathubId": "com.visualstudio.code",
            "developerName": "Microsoft",
            "accentHex": "#0284C7",
            "iconHighResUrl": "https://github.com/microsoft.png?size=512",
            "screenshots": [],
            "depends": ["glibc", "gtk3", "nss", "alsa-lib", "libnotify", "libxss", "libxtst"],
            "portabilityPreviewScore": 96
        }),
        json!({
            "name": "spotify",
            "packageBase": "spotify",
            "displayName": "Spotify",
            "version": "1:1.2.59.514-1",
            "description": "Milyonlarca şarkı ve podcast için masaüstü müzik akış istemcisi",
            "url": "https://www.spotify.com",
            "votes": 4218,
            "popularity": 41.8,
            "maintainer": "kpcyrd",
            "license": "LicenseRef-Proprietary",
            "lastModified": 1765900000,
            "outOfDate": null,
            "category": "multimedia",
            "flathubId": "com.spotify.Client",
            "developerName": "Spotify AB",
            "accentHex": "#16A34A",
            "screenshots": [],
            "depends": ["alsa-lib", "gtk3", "libxss", "nss", "at-spi2-core", "curl"],
            "portabilityPreviewScore": 88
        }),
        json!({
            "name": "obsidian-appimage",
            "packageBase": "obsidian-appimage",
            "displayName": "Obsidian",
            "version": "1.8.9-1",
            "description": "Yerel Markdown dosyaları üzerinde çalışan bağlantı grafiği tabanlı kişisel bilgi tabanı",
            "url": "https://obsidian.md",
            "votes": 912,
            "popularity": 24.5,
            "maintainer": "obsidian-aur",
            "license": "LicenseRef-Obsidian",
            "lastModified": 1765700000,
            "outOfDate": null,
            "category": "productivity",
            "flathubId": "md.obsidian.Obsidian",
            "developerName": "Obsidian",
            "accentHex": "#4F46E5",
            "screenshots": [],
            "depends": ["gtk3", "nss", "alsa-lib", "zlib", "wayland"],
            "portabilityPreviewScore": 94
        }),
        json!({
            "name": "bitwarden-bin",
            "packageBase": "bitwarden-bin",
            "displayName": "Bitwarden",
            "version": "2025.3.1-1",
            "description": "Uçtan uca sıfır bilgi şifrelemeli açık kaynak parola ve geçiş anahtarı kasası",
            "url": "https://github.com/bitwarden/clients",
            "votes": 764,
            "popularity": 21.0,
            "maintainer": "severach",
            "license": "GPL-3.0-only",
            "lastModified": 1766050000,
            "outOfDate": null,
            "category": "security",
            "flathubId": "com.bitwarden.desktop",
            "developerName": "Bitwarden Inc.",
            "accentHex": "#2563EB",
            "iconHighResUrl": "https://github.com/bitwarden.png?size=512",
            "screenshots": [],
            "depends": ["gtk3", "nss", "libnotify", "libxss", "openssl"],
            "portabilityPreviewScore": 95
        }),
        json!({
            "name": "heroic-games-launcher-bin",
            "packageBase": "heroic-games-launcher-bin",
            "displayName": "Heroic Games Launcher",
            "version": "2.16.1-1",
            "description": "Epic Games, GOG ve Amazon oyunları için Wine/Proton destekli açık kaynak oyun başlatıcısı",
            "url": "https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher",
            "votes": 890,
            "popularity": 27.3,
            "maintainer": "heroic",
            "license": "GPL-3.0-only",
            "lastModified": 1766000000,
            "outOfDate": null,
            "category": "gaming",
            "flathubId": "com.heroicgameslauncher.hgl",
            "developerName": "Heroic Games",
            "accentHex": "#0284C7",
            "iconHighResUrl": "https://github.com/Heroic-Games-Launcher.png?size=512",
            "screenshots": [],
            "depends": ["gtk3", "nss", "libdrm", "mesa", "vulkan-icd-loader"],
            "portabilityPreviewScore": 94
        }),
        json!({
            "name": "prismlauncher",
            "packageBase": "prismlauncher",
            "displayName": "Prism Launcher",
            "version": "9.4-1",
            "description": "Çoklu mod paketleri ve izole Java çalışma zamanlarını yöneten açık kaynak Minecraft başlatıcısı",
            "url": "https://github.com/PrismLauncher/PrismLauncher",
            "votes": 1120,
            "popularity": 29.7,
            "maintainer": "SefaEyeoglu",
            "license": "GPL-3.0-only",
            "lastModified": 1765950000,
            "outOfDate": null,
            "category": "gaming",
            "flathubId": "org.prismlauncher.PrismLauncher",
            "developerName": "Prism Launcher",
            "accentHex": "#16A34A",
            "iconHighResUrl": "https://github.com/PrismLauncher.png?size=512",
            "screenshots": [],
            "depends": ["qt6-base", "zlib", "mesa", "vulkan-icd-loader"],
            "portabilityPreviewScore": 93
        }),
        json!({
            "name": "gojq-bin",
            "packageBase": "gojq-bin",
            "displayName": "gojq",
            "version": "0.12.17-1",
            "description": "Go ile yazılmış hızlı, sıfır bağımlılıklı JSON sorgu ve dönüştürme CLI aracı",
            "url": "https://github.com/itchyny/gojq",
            "votes": 44,
            "popularity": 4.2,
            "maintainer": "itchyny",
            "license": "MIT",
            "lastModified": 1765500000,
            "outOfDate": null,
            "category": "devtools",
            "isCli": true,
            "developerName": "itchyny",
            "accentHex": "#0D9488",
            "iconHighResUrl": "https://github.com/itchyny.png?size=512",
            "screenshots": [],
            "depends": ["glibc"],
            "portabilityPreviewScore": 98
        }),
        json!({
            "name": "localsend-bin",
            "packageBase": "localsend-bin",
            "displayName": "LocalSend",
            "version": "1.17.0-1",
            "description": "Yerel ağda internet olmadan cihazlar arası şifreli dosya paylaşımı",
            "url": "https://github.com/localsend/localsend",
            "votes": 412,
            "popularity": 18.9,
            "maintainer": "localsend",
            "license": "MIT",
            "lastModified": 1765850000,
            "outOfDate": null,
            "category": "security",
            "flathubId": "org.localsend.localsend_app",
            "developerName": "LocalSend",
            "accentHex": "#0D9488",
            "iconHighResUrl": "https://github.com/localsend.png?size=512",
            "screenshots": [],
            "depends": ["gtk3", "glibc", "libnotify"],
            "portabilityPreviewScore": 96
        }),
    ]
}

fn get_storefront_items(state: &ServerState) -> (Vec<Value>, &'static str) {
    let now = now_unix();
    if let Ok(guard) = state.storefront_cache.read() {
        if let Some((ts, ref items)) = *guard {
            if now.saturating_sub(ts) < STOREFRONT_TTL_SECS {
                return (items.clone(), "cached-highres");
            }
        }
    }

    let seed = curated_storefront_seed();
    let enriched: Vec<Value> = std::thread::scope(|s| {
        let handles: Vec<_> = seed
            .into_iter()
            .map(|item| s.spawn(move || enrich_package_json(state, item)))
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok())
            .collect()
    });

    if let Ok(mut guard) = state.storefront_cache.write() {
        *guard = Some((now, enriched.clone()));
    }
    (enriched, "live-highres")
}

fn dir_size_mib(path: &Path) -> u64 {
    if !path.is_dir() {
        return 0;
    }
    let mut total = 0u64;
    for (idx, entry) in walkdir::WalkDir::new(path).into_iter().flatten().enumerate() {
        if idx > 4000 {
            break;
        }
        if entry.file_type().is_file() && !entry.file_type().is_symlink() {
            if let Ok(m) = entry.metadata() {
                total = total.saturating_add(m.len());
            }
        }
    }
    if total == 0 {
        0
    } else {
        (total / (1024 * 1024)).max(1)
    }
}

fn collect_installed_json(state: &ServerState) -> Vec<Value> {
    let Ok(paths) = PortadoraPaths::from_env() else {
        return Vec::new();
    };
    let Ok(reg) = load_registry(&paths) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for (name, rec) in reg.packages {
        let prof_str = match rec.threat_profile {
            ThreatProfilePreset::CliStrict => "cli-strict",
            ThreatProfilePreset::CliNet => "cli-net",
            ThreatProfilePreset::GuiStandard => "gui-standard",
            ThreatProfilePreset::Custom => "custom",
        };
        let perms: &[&str] = match rec.threat_profile {
            ThreatProfilePreset::GuiStandard => {
                &["wayland-socket", "dri3-gpu", "pipewire-audio", "network", "no-new-privs"]
            }
            ThreatProfilePreset::CliNet => {
                &["ro-usr", "private-home", "network", "clearenv", "no-new-privs"]
            }
            ThreatProfilePreset::CliStrict => {
                &["ro-usr", "private-home", "airgapped-no-net", "clearenv", "no-new-privs"]
            }
            ThreatProfilePreset::Custom => {
                &["ro-usr", "private-home", "custom-manifest", "clearenv", "no-new-privs"]
            }
        };
        let fh = resolve_known_flathub_id(&name, None).and_then(|fid| {
            state
                .flathub_cache
                .read()
                .ok()
                .and_then(|g| g.get(&fid).cloned().flatten())
        });
        let strat_str = match rec.strategy {
            InstallStrategy::NativeIsolated => "native_isolated",
            InstallStrategy::ArchOciSandbox => "arch_oci_sandbox",
            InstallStrategy::Unsupported => "unsupported",
        };
        let mode_str = match rec.compatibility_mode {
            CompatibilityMode::NativePort => "native_port",
            CompatibilityMode::ArchFidelity => "arch_fidelity",
        };
        let verdict_str = match rec.verdict {
            AuditVerdict::Portable => "portable",
            AuditVerdict::NeedsReview => "needs_review",
            AuditVerdict::Rejected => "rejected",
        };
        items.push(json!({
            "name": name,
            "displayName": fh.as_ref().and_then(|f| f.display_name.clone()).unwrap_or_else(|| rec.pkgname.clone()),
            "version": rec.version,
            "previousVersion": rec.previous_version,
            "installedAt": rec.installed_at,
            "cilPath": compact_home_path(Path::new(&rec.install_root)),
            "dataDir": compact_home_path(Path::new(&rec.data_dir)),
            "strategy": strat_str,
            "compatibilityMode": mode_str,
            "profile": prof_str,
            "portabilityScore": rec.portability_score,
            "verdict": verdict_str,
            "sizeMiB": dir_size_mib(Path::new(&rec.install_root)),
            "iconHighResUrl": fh.as_ref().and_then(|f| f.icon_high_res_url.clone()),
            "iconFallbackUrl": fh.as_ref().and_then(|f| f.icon_fallback_url.clone()),
            "accentHex": pick_accent(&rec.pkgname),
            "sandboxPermissions": perms,
            "launchers": rec.launchers,
            "desktopFiles": rec.desktop_files,
            "auditFingerprint": rec.audit_fingerprint,
        }));
    }
    items.sort_by(|a, b| {
        let ta = a.get("installedAt").and_then(Value::as_str).unwrap_or("");
        let tb = b.get("installedAt").and_then(Value::as_str).unwrap_or("");
        tb.cmp(ta)
    });
    items
}

fn collect_doctor_json() -> Value {
    let Ok(paths) = PortadoraPaths::from_env() else {
        return json!({
            "overallOk": false,
            "cilDirectory": "~/.local/share/portadora",
            "liveIso": false,
            "availableRamMiB": 0,
            "podmanStorageBackend": "unavailable",
            "fedoraTarget": format!("Fedora 45 Rootless CIL ({})", std::env::consts::ARCH),
            "checkedAt": chrono::Utc::now().to_rfc3339(),
            "checks": []
        });
    };
    let rep = run_doctor(&paths);
    let checks: Vec<Value> = rep
        .checks
        .iter()
        .map(|c| {
            let short = c
                .detail
                .split(" (")
                .next()
                .unwrap_or(&c.detail)
                .to_string();
            json!({
                "id": c.name,
                "component": c.name,
                "status": if c.ok { "OK" } else { "WARN" },
                "binaryPathOrValue": short,
                "detail": c.detail,
            })
        })
        .collect();
    json!({
        "overallOk": rep.overall_ok,
        "cilDirectory": compact_home_path(Path::new(&rep.root_dir)),
        "liveIso": rep.is_live_iso,
        "availableRamMiB": rep.mem_available_mib,
        "podmanStorageBackend": rep.podman_storage_backend,
        "fedoraTarget": format!("Fedora 45 Rootless CIL ({})", std::env::consts::ARCH),
        "checkedAt": chrono::Utc::now().to_rfc3339(),
        "checks": checks,
    })
}

fn read_pkgbuild_snippet_safe(snap_dir: &Path, ir: &PackageIr, cil_root: &Path) -> String {
    let pb = snap_dir.join("PKGBUILD");
    if let Ok(meta) = fs::symlink_metadata(&pb) {
        if !meta.file_type().is_symlink() && meta.is_file() && meta.len() <= 256 * 1024 {
            if let (Ok(canon_dir), Ok(canon_pb)) = (fs::canonicalize(snap_dir), fs::canonicalize(&pb)) {
                if canon_pb.starts_with(&canon_dir) {
                    if let Ok(mut f) = OpenOptions::new()
                        .read(true)
                        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
                        .open(&canon_pb)
                    {
                        let mut txt = String::new();
                        if f.read_to_string(&mut txt).is_ok() && !txt.trim().is_empty() {
                            return txt.lines().take(48).collect::<Vec<_>>().join("\n");
                        }
                    }
                }
            }
        }
    }
    let deps = ir
        .depends
        .iter()
        .take(12)
        .map(|d| format!("'{d}'"))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "# Portadora Gerçek Deterministik IR — {}\npkgname={}\npkgver={}\npkgdesc=\"{}\"\nurl=\"{}\"\nbuild_system={:?}\npkgbuild_sha256={}...\ndepends=({})\n# Fedora 45 CIL Hedefi: {}/apps/{}",
        ir.pkgname,
        ir.pkgname,
        ir.full_version(),
        ir.pkgdesc,
        ir.url,
        ir.build_system,
        ir.pkgbuild_sha256.chars().take(24).collect::<String>(),
        deps,
        compact_home_path(cil_root),
        ir.pkgname
    )
}

fn stage_to_str(s: StageStatus) -> &'static str {
    match s {
        StageStatus::Passed => "passed",
        StageStatus::Partial => "partial",
        StageStatus::Failed => "failed",
        StageStatus::Skipped => "skipped",
    }
}

fn parse_ui_strategy(raw: &str) -> RequestedStrategy {
    match raw.trim().to_ascii_lowercase().as_str() {
        "native" | "bwrap" | "native_isolated" | "direct-cil" => RequestedStrategy::Native,
        "arch-oci" | "podman" | "arch_oci_sandbox" => RequestedStrategy::ArchOci,
        _ => RequestedStrategy::Auto,
    }
}

fn parse_ui_profile(raw: &str) -> Option<ThreatProfilePreset> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "cli-strict" | "strict-airgap" => Some(ThreatProfilePreset::CliStrict),
        "cli-net" | "cli-tui" => Some(ThreatProfilePreset::CliNet),
        "gui-standard" | "desktop-gui" | "gaming-gpu" => Some(ThreatProfilePreset::GuiStandard),
        _ => None,
    }
}

fn parse_ui_ai(raw: &str) -> AiMode {
    match raw.trim().to_ascii_lowercase().as_str() {
        "assisted" => AiMode::Assisted,
        "advanced" => AiMode::Advanced,
        _ => AiMode::Off,
    }
}

fn map_report_to_ui(
    rep: &PortabilityReport,
    snap_dir: &Path,
    paths: &PortadoraPaths,
    req_strategy: RequestedStrategy,
    req_profile: Option<ThreatProfilePreset>,
) -> Value {
    let verdict_str = match rep.verdict {
        AuditVerdict::Portable => "portable",
        AuditVerdict::NeedsReview => "needs_review",
        AuditVerdict::Rejected => "rejected",
    };
    let rec_strat_str = match rep.recommended_strategy {
        InstallStrategy::NativeIsolated => "native_isolated",
        InstallStrategy::ArchOciSandbox => "arch_oci_sandbox",
        InstallStrategy::Unsupported => "unsupported",
    };
    let compat_mode_str = match rep.compatibility_mode {
        CompatibilityMode::NativePort => "native_port",
        CompatibilityMode::ArchFidelity => "arch_fidelity",
    };
    let rec_prof_str = match rep.recommended_profile {
        ThreatProfilePreset::GuiStandard => "gui-standard",
        ThreatProfilePreset::CliNet => "cli-net",
        ThreatProfilePreset::CliStrict => "cli-strict",
        ThreatProfilePreset::Custom => "custom",
    };

    let mut ui_findings: Vec<Value> = Vec::new();
    if !rep.security.has_critical_veto {
        ui_findings.push(json!({
            "id": "rust-rootless-gate",
            "rule": "ROOTLESS_USERNS_COMPATIBLE",
            "severity": "pass",
            "detail": format!("Blaze Portadora saf-Rust güvenlik kapısı kritik veto bulmadı (Mod: {compat_mode_str}, Profil: {rec_prof_str}).")
        }));
    }
    for (idx, f) in rep.security.findings.iter().enumerate() {
        let sev = match f.severity {
            Severity::Critical => "block",
            Severity::High | Severity::Warn => "warn",
            Severity::Info => "pass",
        };
        let mut detail = f.message.clone();
        if let Some(ln) = f.line {
            detail = format!("[Satır {ln}] {detail}");
        }
        if let Some(ref ev) = f.evidence {
            if !ev.is_empty() && !f.message.contains(ev) {
                detail = format!("{detail} — {ev}");
            }
        }
        ui_findings.push(json!({
            "id": format!("finding-{idx}-{}", f.code),
            "rule": f.code,
            "severity": sev,
            "detail": detail,
        }));
    }
    if rep.ir.srcinfo_present && rep.ir.pkgbuild_present && rep.ir.drift_notes.is_empty() {
        ui_findings.push(json!({
            "id": "srcinfo-verified",
            "rule": "SRCINFO_PKGBUILD_SYNC",
            "severity": "pass",
            "detail": format!(".SRCINFO ve PKGBUILD SHA-256 doğrulandı ({}...).", rep.ir.pkgbuild_sha256.chars().take(16).collect::<String>())
        }));
    }

    let mut ui_deps: Vec<Value> = rep
        .dependencies
        .iter()
        .map(|d| {
            let unmapped = d.source == "unmapped" || d.fedora_packages.is_empty();
            let arch_low = d.arch_name.to_ascii_lowercase();
            let status = if arch_low.contains("dkms")
                || arch_low.contains("linux-headers")
                || arch_low.contains("nvidia-dkms")
            {
                "host-kernel"
            } else if unmapped {
                "cil-bundled"
            } else {
                "mapped"
            };
            let fed_label = if unmapped {
                format!("{} (CIL / Arch OCI)", d.arch_name)
            } else {
                d.fedora_packages.join(", ")
            };
            let mut notes = vec![format!("rol: {}", d.role), format!("güven: {}", d.confidence)];
            match d.installed_on_host {
                Some(true) => notes.push("hostta kurulu".to_string()),
                Some(false) => notes.push("hostta eksik".to_string()),
                None => {}
            }
            if !d.resolution_layer.is_empty() {
                notes.push(d.resolution_layer.clone());
            }
            if !d.evidence.is_empty() {
                notes.push(d.evidence.clone());
            }
            json!({
                "archDep": d.arch_name,
                "fedora45Pkg": fed_label,
                "status": status,
                "note": notes.join(" · "),
            })
        })
        .collect();
    if ui_deps.is_empty() {
        ui_deps.push(json!({
            "archDep": "glibc",
            "fedora45Pkg": "glibc (Fedora 45 Host)",
            "status": "mapped",
            "note": "Ek bağımlılık bildirilmedi — statik/bağımsız ikili",
        }));
    }

    let strat_label = |s: InstallStrategy| match s {
        InstallStrategy::NativeIsolated => "Yerel İzole (bwrap / CIL)",
        InstallStrategy::ArchOciSandbox => "Arch OCI (Podman Rootless)",
        InstallStrategy::Unsupported => "Desteklenmiyor (Güvenlik/Uyumluluk)",
    };
    let applied_strategy = match req_strategy {
        RequestedStrategy::Auto => format!("Otomatik → {}", strat_label(rep.recommended_strategy)),
        RequestedStrategy::Native => "Yerel İzole (bwrap / CIL)".to_string(),
        RequestedStrategy::ArchOci => "Arch OCI (Podman Rootless)".to_string(),
    };
    let prof_label = |p: ThreatProfilePreset| match p {
        ThreatProfilePreset::GuiStandard => "Masaüstü GUI (Wayland/Portal)",
        ThreatProfilePreset::CliNet => "CLI + Ağ (clearenv)",
        ThreatProfilePreset::CliStrict => "CLI Katı (Ağsız Airgap)",
        ThreatProfilePreset::Custom => "Özel Manifest (capabilities)",
    };
    let applied_profile = match req_profile {
        None => format!("Otomatik → {}", prof_label(rep.recommended_profile)),
        Some(p) => prof_label(p).to_string(),
    };

    let fp_sha = &rep.audit_fingerprint.fingerprint_sha256;
    let elf_summary = if let Some(first) = rep.elf_reports.first() {
        format!(
            "{} · min glibc {} / host {} · ABI {}",
            first.arch,
            first.min_glibc.as_deref().unwrap_or("-"),
            first.host_glibc.as_deref().unwrap_or("-"),
            if first.abi_compatible { "uyumlu" } else { "uyuşmaz" }
        )
    } else {
        format!(
            "Derleme: {:?} · DepMap: {} · Audit SHA-256: {}...",
            rep.ir.build_system,
            rep.dep_map_version,
            fp_sha.chars().take(16).collect::<String>()
        )
    };

    let snippet = read_pkgbuild_snippet_safe(snap_dir, &rep.ir, &paths.root_dir);
    json!({
        "packageName": rep.ir.pkgname,
        "portabilityScore": rep.score,
        "verdict": verdict_str,
        "recommendedStrategy": rec_strat_str,
        "compatibilityMode": compat_mode_str,
        "recommendedProfile": rec_prof_str,
        "appliedStrategy": applied_strategy,
        "appliedProfile": applied_profile,
        "auditFingerprint": fp_sha,
        "depMapVersion": rep.dep_map_version,
        "breakdown": {
            "metadata": stage_to_str(rep.breakdown.metadata),
            "dependencies": stage_to_str(rep.breakdown.dependencies),
            "build_instructions": stage_to_str(rep.breakdown.build_instructions),
            "security_audit": stage_to_str(rep.breakdown.security_audit),
            "elf_abi": stage_to_str(rep.breakdown.elf_abi),
        },
        "cilTargetDir": format!("{}/apps/{}", compact_home_path(&paths.root_dir), rep.ir.pkgname),
        "elfAbiCompatibility": elf_summary,
        "findings": ui_findings,
        "dependencies": ui_deps,
        "pkgbuildSnippet": snippet,
        "aiNote": rep.ai_note,
        "auditedAt": rep.generated_at,
    })
}

fn handle_search(state: &ServerState, query: &str) -> Value {
    let q = query.trim();
    if q.is_empty() {
        return json!({ "results": [], "count": 0, "source": "empty" });
    }
    if q.starts_with('-') {
        return json!({
            "results": [],
            "count": 0,
            "source": "invalid-query",
            "warning": "Arama sorgusu '-' karakteri ile başlayamaz."
        });
    }
    let Ok(paths) = PortadoraPaths::from_env() else {
        return json!({ "results": [], "count": 0, "source": "error" });
    };
    let _ = paths.ensure_dirs();
    match search_aur(q, &paths.cache_dir, 24) {
        Ok(hits) => {
            let base: Vec<Value> = hits
                .into_iter()
                .map(|h| {
                    let fallback_url = format!(
                        "https://aur.archlinux.org/packages/{}",
                        percent_encode(&h.name)
                    );
                    let safe_url = sanitize_external_url(h.url.as_deref(), &fallback_url);
                    let cat = infer_category(&h.name, &h.description);
                    let pop: f64 = h.popularity.parse().unwrap_or(0.0);
                    json!({
                        "name": h.name,
                        "packageBase": h.package_base,
                        "displayName": h.name,
                        "version": h.version,
                        "description": if h.description.is_empty() { "Arch User Repository topluluk paketi".to_string() } else { h.description },
                        "url": safe_url,
                        "votes": h.num_votes,
                        "popularity": (pop * 100.0).round() / 100.0,
                        "maintainer": h.maintainer.unwrap_or_else(|| "orphan".to_string()),
                        "license": "AUR",
                        "lastModified": h.last_modified.unwrap_or(now_unix() as i64),
                        "outOfDate": h.out_of_date,
                        "category": cat,
                        "isCli": cat == "devtools",
                        "accentHex": pick_accent(&h.name),
                        "screenshots": [],
                        "depends": [],
                        "portabilityPreviewScore": 90,
                    })
                })
                .collect();

            let split = base.len().min(10);
            let head: Vec<Value> = base[..split].to_vec();
            let mut tail: Vec<Value> = base[split..].to_vec();

            let mut results: Vec<Value> = std::thread::scope(|s| {
                let handles: Vec<_> = head
                    .into_iter()
                    .map(|it| s.spawn(move || enrich_package_json(state, it)))
                    .collect();
                handles.into_iter().filter_map(|h| h.join().ok()).collect()
            });
            for t in &mut tail {
                if let Some(obj) = t.as_object_mut() {
                    if let Some(gh) = github_owner_avatar(obj.get("url").and_then(Value::as_str)) {
                        let proxied = proxy_media_url(&gh);
                        if !proxied.is_empty() {
                            obj.insert("iconHighResUrl".to_string(), Value::String(proxied.clone()));
                            obj.insert("iconFallbackUrl".to_string(), Value::String(proxied));
                        }
                    }
                }
            }
            results.extend(tail);
            json!({
                "results": results,
                "count": results.len(),
                "source": "portadora-rust-aur-rpc",
            })
        }
        Err(err) => {
            let (items, _) = get_storefront_items(state);
            let ql = q.to_ascii_lowercase();
            let local: Vec<Value> = items
                .into_iter()
                .filter(|it| {
                    let n = it.get("name").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
                    let d = it.get("displayName").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
                    let desc = it.get("description").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
                    n.contains(&ql) || d.contains(&ql) || desc.contains(&ql)
                })
                .collect();
            json!({
                "results": local,
                "count": local.len(),
                "source": "offline-catalog",
                "warning": format!("AUR RPC çevrimdışı ({err}) — yerel vitrin arandı"),
            })
        }
    }
}

fn handle_inspect(
    state: &ServerState,
    pkg_raw: &str,
    strat_raw: &str,
    prof_raw: &str,
    ai_raw: &str,
) -> (u16, Value) {
    let clean = match validate_pkg_name(pkg_raw) {
        Ok(c) => c.to_string(),
        Err(e) => return (400, json!({ "ok": false, "error": e })),
    };
    let paths = match PortadoraPaths::from_env() {
        Ok(p) => p,
        Err(e) => return (500, json!({ "ok": false, "error": e.to_string() })),
    };
    let req_strat = parse_ui_strategy(strat_raw);
    let req_prof = parse_ui_profile(prof_raw);
    let ai_mode = parse_ui_ai(ai_raw);

    let (snap_dir, mut rep) = match inspect_or_audit_package(&paths, &clean, None, true, ai_mode) {
        Ok(v) => v,
        Err(e) => return (400, json!({ "ok": false, "error": format!("{e:#}") })),
    };
    if let Some(p) = req_prof {
        rep.audit_fingerprint.target_profile = p;
        rep.audit_fingerprint.recompute_digest();
    }
    let _ = save_audit_receipt(&paths, &rep.audit_fingerprint);

    let curated_seed = curated_storefront_seed();
    let curated_match = curated_seed
        .into_iter()
        .find(|p| p.get("name").and_then(Value::as_str) == Some(clean.as_str()));

    let fallback_url = format!("https://aur.archlinux.org/packages/{}", percent_encode(&clean));
    let safe_url = sanitize_external_url(
        if rep.ir.url.is_empty() { None } else { Some(rep.ir.url.as_str()) },
        &fallback_url,
    );
    let full_ver = rep.ir.full_version();
    let desc = if !rep.ir.pkgdesc.is_empty() {
        rep.ir.pkgdesc.clone()
    } else {
        curated_match
            .as_ref()
            .and_then(|m| m.get("description").and_then(Value::as_str))
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("{clean} AUR paketi"))
    };
    let lic = if rep.ir.license.is_empty() {
        "AUR".to_string()
    } else {
        rep.ir.license.join(", ")
    };

    let mut pkg_item = curated_match.unwrap_or_else(|| {
        json!({
            "name": rep.ir.pkgname,
            "packageBase": rep.ir.pkgbase,
            "displayName": rep.ir.pkgname,
            "version": full_ver,
            "description": desc,
            "url": safe_url,
            "votes": 0,
            "popularity": 0.0,
            "maintainer": "aur",
            "license": lic,
            "lastModified": now_unix(),
            "outOfDate": null,
            "category": infer_category(&clean, &desc),
            "isCli": matches!(rep.recommended_profile, ThreatProfilePreset::CliStrict | ThreatProfilePreset::CliNet),
            "accentHex": pick_accent(&clean),
            "screenshots": [],
            "depends": rep.ir.depends,
            "makeDepends": rep.ir.makedepends,
            "portabilityPreviewScore": rep.score,
        })
    });
    if let Some(obj) = pkg_item.as_object_mut() {
        obj.insert("version".to_string(), Value::String(full_ver));
        obj.insert("description".to_string(), Value::String(desc));
        obj.insert("license".to_string(), Value::String(lic));
        obj.insert("url".to_string(), Value::String(safe_url));
        obj.insert("depends".to_string(), json!(rep.ir.depends));
        obj.insert("makeDepends".to_string(), json!(rep.ir.makedepends));
        obj.insert("portabilityPreviewScore".to_string(), json!(rep.score));
    }

    let enriched_pkg = enrich_package_json(state, pkg_item);
    let audit_json = map_report_to_ui(&rep, &snap_dir, &paths, req_strat, req_prof);
    (
        200,
        json!({
            "ok": true,
            "package": enriched_pkg,
            "audit": audit_json,
        }),
    )
}

fn spawn_detached_reaped(program: &Path, args: &[&str]) -> std::io::Result<()> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn handle_action(state: &ServerState, action: &str, payload: &Value) -> (u16, Value) {
    match action {
        "set_theme" => {
            let t = if payload.get("theme").and_then(Value::as_str) == Some("light") {
                "light"
            } else {
                "dark"
            };
            match save_prefs_theme(t) {
                Ok(()) => (200, json!({ "ok": true, "theme": t })),
                Err(e) => (500, json!({ "ok": false, "error": e })),
            }
        }
        "launch_bsm" => {
            let bin = resolve_solar_shell_bin();
            match spawn_detached_reaped(&bin, &["bsm"]) {
                Ok(()) => (
                    200,
                    json!({ "ok": true, "message": "Portadora macOS (BSM) yöneticisi başlatıldı." }),
                ),
                Err(e) => (
                    500,
                    json!({ "ok": false, "error": format!("BSM başlatılamadı: {e}") }),
                ),
            }
        }
        _ => {
            let pkg_raw = payload.get("package").and_then(Value::as_str).unwrap_or("");
            let pkg = match validate_pkg_name(pkg_raw) {
                Ok(c) => c.to_string(),
                Err(e) => return (400, json!({ "ok": false, "error": e })),
            };
            let paths = match PortadoraPaths::from_env() {
                Ok(p) => p,
                Err(e) => return (500, json!({ "ok": false, "error": e.to_string() })),
            };

            match action {
                "install" => {
                    let fp = payload
                        .get("auditFingerprint")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| is_sha256_hex(s))
                        .map(ToString::to_string);
                    let opts = InstallOptions {
                        requested_strategy: parse_ui_strategy(
                            payload.get("strategy").and_then(Value::as_str).unwrap_or("auto"),
                        ),
                        requested_profile: parse_ui_profile(
                            payload.get("profile").and_then(Value::as_str).unwrap_or("auto"),
                        ),
                        allow_needs_review: payload
                            .get("allowNeedsReview")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        expected_audit_fingerprint: fp,
                        allow_live_ram: false,
                        no_cache: false,
                        local_snapshot_dir: None,
                        quiet_stdout: true,
                    };
                    let ai = parse_ui_ai(payload.get("ai").and_then(Value::as_str).unwrap_or("off"));
                    match audit_and_install_package(&paths, &pkg, ai, &opts) {
                        Ok((rep, rec)) => (
                            200,
                            json!({
                                "ok": true,
                                "message": format!("'{}' ({}) rootless Portadora CIL katmanına kuruldu.", rec.pkgname, rec.version),
                                "result": { "record": rec, "report": rep },
                                "installed": collect_installed_json(state),
                            }),
                        ),
                        Err(e) => (400, json!({ "ok": false, "error": format!("{e:#}") })),
                    }
                }
                "remove" => {
                    let purge = payload
                        .get("purgeData")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    match remove_installed_package(&paths, &pkg, purge) {
                        Ok(outcome) => (
                            200,
                            json!({
                                "ok": true,
                                "message": if outcome.removed {
                                    format!("'{pkg}' izole katmandan kaldırıldı.")
                                } else {
                                    format!("'{pkg}' zaten kurulu değil.")
                                },
                                "installed": collect_installed_json(state),
                            }),
                        ),
                        Err(e) => (400, json!({ "ok": false, "error": format!("{e:#}") })),
                    }
                }
                "rollback" => match rollback_installed_package(&paths, &pkg) {
                    Ok(rec) => (
                        200,
                        json!({
                            "ok": true,
                            "message": format!("'{}' sürüm {} konumuna geri alındı.", rec.pkgname, rec.version),
                            "installed": collect_installed_json(state),
                        }),
                    ),
                    Err(e) => (400, json!({ "ok": false, "error": format!("{e:#}") })),
                },
                "run" => {
                    let tmp_path = std::env::temp_dir().join(format!(
                        "portadora-run-{}-{}.log",
                        std::process::id(),
                        random_hex(6).unwrap_or_else(|_| now_unix().to_string())
                    ));
                    let log_file = match OpenOptions::new()
                        .read(true)
                        .write(true)
                        .create_new(true)
                        .mode(0o600)
                        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
                        .open(&tmp_path)
                    {
                        Ok(f) => f,
                        Err(e) => {
                            return (
                                500,
                                json!({ "ok": false, "error": format!("Geçici günlük açılamadı: {e}") }),
                            )
                        }
                    };
                    let _ = fs::remove_file(&tmp_path); // Unlinked immediately: private fd-only temp file!
                    let Ok(err_dup) = log_file.try_clone() else {
                        return (500, json!({ "ok": false, "error": "FD kopyalanamadı" }));
                    };
                    let Ok(mut read_dup) = log_file.try_clone() else {
                        return (500, json!({ "ok": false, "error": "FD kopyalanamadı" }));
                    };
                    let bin = resolve_portadora_bin();
                    match Command::new(&bin)
                        .args(["run", &pkg])
                        .stdin(Stdio::null())
                        .stdout(Stdio::from(log_file))
                        .stderr(Stdio::from(err_dup))
                        .spawn()
                    {
                        Ok(mut child) => {
                            let pid = child.id();
                            std::thread::sleep(Duration::from_millis(350));
                            match child.try_wait() {
                                Ok(None) => {
                                    std::thread::spawn(move || {
                                        let _ = child.wait();
                                        drop(read_dup);
                                    });
                                    (
                                        200,
                                        json!({
                                            "ok": true,
                                            "pid": pid,
                                            "message": format!("'{pkg}' izole sandbox içinde başlatıldı (PID {pid}).")
                                        }),
                                    )
                                }
                                Ok(Some(st)) => {
                                    let _ = read_dup.seek(SeekFrom::Start(0));
                                    let mut buf = vec![0u8; 4096];
                                    let n = read_dup.read(&mut buf).unwrap_or(0);
                                    let out_txt = String::from_utf8_lossy(&buf[..n]).trim().to_string();
                                    if st.success() {
                                        let msg = if out_txt.is_empty() {
                                            format!("'{pkg}' çalıştırıldı ve başarıyla tamamlandı.")
                                        } else {
                                            format!(
                                                "'{pkg}' çalıştırıldı ve başarıyla tamamlandı.\n{}",
                                                out_txt.chars().take(400).collect::<String>()
                                            )
                                        };
                                        (200, json!({ "ok": true, "pid": pid, "output": out_txt, "message": msg }))
                                    } else {
                                        let err_s = if out_txt.is_empty() {
                                            format!("Uygulama çıkış kodu {:?}", st.code())
                                        } else {
                                            out_txt.chars().take(500).collect::<String>()
                                        };
                                        (400, json!({ "ok": false, "error": err_s }))
                                    }
                                }
                                Err(e) => (500, json!({ "ok": false, "error": e.to_string() })),
                            }
                        }
                        Err(e) => (
                            500,
                            json!({ "ok": false, "error": format!("'{pkg}' başlatılamadı: {e}") }),
                        ),
                    }
                }
                "emit_spec" => {
                    let allow_untrusted = payload
                        .get("allowUntrustedDraft")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    match inspect_or_audit_package(&paths, &pkg, None, true, AiMode::Off)
                        .and_then(|(_, rep)| generate_fedora_rpm_spec_checked(&rep, allow_untrusted))
                    {
                        Ok((spec, ver)) => (
                            200,
                            json!({ "ok": true, "spec": spec, "verification": ver }),
                        ),
                        Err(e) => (400, json!({ "ok": false, "error": format!("{e:#}") })),
                    }
                }
                "build_rpm" => {
                    let fp = payload
                        .get("auditFingerprint")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| is_sha256_hex(s))
                        .map(ToString::to_string);
                    let opts = RpmBuildOptions {
                        allow_needs_review: payload
                            .get("allowNeedsReview")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        requested_profile: parse_ui_profile(
                            payload.get("profile").and_then(Value::as_str).unwrap_or("auto"),
                        ),
                        expected_audit_fingerprint: fp,
                        use_clean_chroot: false,
                        verify_reproducible: false,
                        no_cache: false,
                        source_date_epoch: None,
                        out_dir: None,
                        local_snapshot_dir: None,
                        quiet_stdout: true,
                    };
                    match audit_and_build_fedora_rpm(&paths, &pkg, AiMode::Off, &opts) {
                        Ok((_, ver)) => {
                            let label = ver
                                .rpm_path
                                .as_deref()
                                .unwrap_or(&ver.rpm_name)
                                .to_string();
                            (
                                200,
                                json!({
                                    "ok": true,
                                    "verification": ver,
                                    "message": format!("Fedora 45 RPM derlendi: {label}")
                                }),
                            )
                        }
                        Err(e) => (400, json!({ "ok": false, "error": format!("{e:#}") })),
                    }
                }
                "permissions" => match load_registry(&paths) {
                    Ok(reg) => match reg.packages.get(&pkg) {
                        Some(rec) => match rec.permissions_manifest_path.as_deref() {
                            Some(mp) => match load_permission_manifest(Path::new(mp)) {
                                Ok(manifest) => (200, json!({ "ok": true, "manifest": manifest })),
                                Err(e) => (400, json!({ "ok": false, "error": format!("{e:#}") })),
                            },
                            None => (
                                404,
                                json!({ "ok": false, "error": format!("'{pkg}' için permissions.toml bulunamadı") }),
                            ),
                        },
                        None => (
                            404,
                            json!({ "ok": false, "error": format!("'{pkg}' kurulu değil") }),
                        ),
                    },
                    Err(e) => (500, json!({ "ok": false, "error": format!("{e:#}") })),
                },
                other => (400, json!({ "ok": false, "error": format!("Bilinmeyen eylem: '{other}'") })),
            }
        }
    }
}

fn peer_uid_matches(peer: SocketAddr, server_port: u16) -> bool {
    let SocketAddr::V4(v4) = peer else {
        return false;
    };
    if !v4.ip().is_loopback() {
        return false;
    }
    let cli_hex = format!("0100007F:{:04X}", v4.port());
    let srv_hex = format!("0100007F:{:04X}", server_port);
    let my_uid = unsafe { libc::getuid() };
    let Ok(txt) = fs::read_to_string("/proc/net/tcp") else {
        return false;
    };
    for line in txt.lines().skip(1) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 10
            && parts[1] == cli_hex
            && parts[2] == srv_hex
            && parts[3] == "01"
            && parts[9].parse::<u64>().unwrap_or(0) > 0
        {
            return parts[7].parse::<u32>().ok() == Some(my_uid);
        }
    }
    false
}

fn is_loopback_origin(headers: &HashMap<String, String>, server_port: u16) -> bool {
    if let Some(sfs) = headers.get("sec-fetch-site").map(|s| s.trim().to_ascii_lowercase()) {
        if sfs == "cross-site" {
            return false;
        }
    }
    if let Some(host_hdr) = headers.get("host") {
        let trimmed = host_hdr.trim();
        if !trimmed.is_empty() {
            let (host, port) = if let Some(rest) = trimmed.strip_prefix('[') {
                let Some((h, tail)) = rest.split_once(']') else {
                    return false;
                };
                let p = if tail.is_empty() {
                    None
                } else if let Some(ps) = tail.strip_prefix(':') {
                    let Ok(pn) = ps.parse::<u16>() else {
                        return false;
                    };
                    Some(pn)
                } else {
                    return false;
                };
                (h.to_ascii_lowercase(), p)
            } else if let Some((h, p)) = trimmed.rsplit_once(':') {
                let Ok(pn) = p.parse::<u16>() else {
                    return false;
                };
                (h.to_ascii_lowercase(), Some(pn))
            } else {
                (trimmed.to_ascii_lowercase(), None)
            };
            if !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1") {
                return false;
            }
            if let Some(p) = port {
                if p != server_port {
                    return false;
                }
            }
        }
    }
    if let Some(origin) = headers.get("origin").filter(|o| !o.trim().is_empty()) {
        let Some((scheme, host, port)) = extract_host_and_port(origin.trim()) else {
            return false;
        };
        if scheme != "http"
            || !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1")
            || port != Some(server_port)
        {
            return false;
        }
    }
    true
}

fn has_valid_header_token(headers: &HashMap<String, String>, expected: &str, server_port: u16) -> bool {
    if !is_loopback_origin(headers, server_port) {
        return false;
    }
    headers
        .get("x-portadora-token")
        .map(|v| ct_eq(v.trim().as_bytes(), expected.as_bytes()))
        .unwrap_or(false)
}

fn has_valid_cookie_or_header(headers: &HashMap<String, String>, expected: &str, server_port: u16) -> bool {
    if has_valid_header_token(headers, expected, server_port) {
        return true;
    }
    if !is_loopback_origin(headers, server_port) {
        return false;
    }
    if let Some(cookie_hdr) = headers.get("cookie") {
        for part in cookie_hdr.split(';') {
            if let Some((k, v)) = part.trim().split_once('=') {
                if k.trim() == "portadora_sid"
                    && ct_eq(v.trim().as_bytes(), expected.as_bytes())
                {
                    return true;
                }
            }
        }
    }
    false
}

fn status_reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

fn write_http_response(
    stream: &mut TcpStream,
    code: u16,
    content_type: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
) {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n",
        code,
        status_reason(code),
        content_type,
        body.len()
    );
    for (k, v) in extra_headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn write_json(stream: &mut TcpStream, code: u16, extra_headers: &[(&str, &str)], val: &Value) {
    let body = serde_json::to_vec(val).unwrap_or_else(|_| b"{}".to_vec());
    let mut hdrs = vec![("Cache-Control", "no-store")];
    hdrs.extend_from_slice(extra_headers);
    write_http_response(stream, code, "application/json; charset=utf-8", &hdrs, &body);
}

fn mime_for_path(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "json" => "application/json; charset=utf-8",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

fn handle_client(mut stream: TcpStream, peer: SocketAddr, state: Arc<ServerState>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));

    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });

    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 || req_line.len() > 4096 {
        return;
    }
    let parts: Vec<&str> = req_line.trim_end().split_whitespace().collect();
    if parts.len() < 2 {
        write_json(&mut stream, 400, &[], &json!({ "ok": false, "error": "Malformed request" }));
        return;
    }
    let method = parts[0];
    let raw_target = parts[1];

    let mut headers = HashMap::new();
    let mut total_hdr = req_line.len();
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap_or(0);
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        total_hdr += n;
        if total_hdr > MAX_HEADER_BYTES {
            write_json(&mut stream, 400, &[], &json!({ "ok": false, "error": "Headers too large" }));
            return;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let (path, query) = match raw_target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (raw_target, ""),
    };
    let qs = parse_query_params(query);

    if method == "GET" {
        if path == "/api/bootstrap" {
            if !is_loopback_origin(&headers, state.server_port) {
                write_json(&mut stream, 403, &[], &json!({ "ok": false, "error": "Forbidden origin" }));
                return;
            }
            if !peer_uid_matches(peer, state.server_port) {
                write_json(&mut stream, 403, &[], &json!({ "ok": false, "error": "Peer UID mismatch" }));
                return;
            }
            let supplied = qs
                .get("boot")
                .map(String::as_str)
                .or_else(|| headers.get("x-portadora-boot").map(String::as_str))
                .unwrap_or("");
            {
                let mut used = state.nonce_used.lock().unwrap_or_else(|e| e.into_inner());
                if *used || !ct_eq(supplied.as_bytes(), state.boot_nonce.as_bytes()) {
                    write_json(
                        &mut stream,
                        403,
                        &[],
                        &json!({ "ok": false, "error": "Invalid or consumed boot nonce" }),
                    );
                    return;
                }
                *used = true;
            }
            let cil_dir = PortadoraPaths::from_env()
                .map(|p| compact_home_path(&p.root_dir))
                .unwrap_or_else(|_| "~/.local/share/portadora".to_string());
            let cookie = format!(
                "portadora_sid={}; HttpOnly; SameSite=Strict; Path=/",
                state.api_token
            );
            write_json(
                &mut stream,
                200,
                &[("Set-Cookie", cookie.as_str())],
                &json!({
                    "ok": true,
                    "token": state.api_token,
                    "initialTab": state.initial_tab,
                    "theme": load_prefs_theme(),
                    "cilDirectory": cil_dir,
                }),
            );
            return;
        }

        if path == "/api/media" {
            if !has_valid_cookie_or_header(&headers, &state.api_token, state.server_port) {
                write_json(&mut stream, 401, &[], &json!({ "ok": false, "error": "Unauthorized" }));
                return;
            }
            let target_url = qs.get("url").map(String::as_str).unwrap_or("");
            if !is_allowed_media_url(target_url) {
                write_json(&mut stream, 400, &[], &json!({ "ok": false, "error": "Disallowed media URL" }));
                return;
            }
            match fetch_cached_media(target_url) {
                Some((bytes, mime)) => {
                    write_http_response(
                        &mut stream,
                        200,
                        mime,
                        &[
                            ("Cache-Control", "private, max-age=86400"),
                            ("Content-Security-Policy", "default-src 'none'; sandbox"),
                            ("X-Frame-Options", "DENY"),
                        ],
                        &bytes,
                    );
                }
                None => {
                    write_json(&mut stream, 404, &[], &json!({ "ok": false, "error": "Media unavailable" }));
                }
            }
            return;
        }

        if path.starts_with("/api/") {
            if !has_valid_header_token(&headers, &state.api_token, state.server_port) {
                write_json(&mut stream, 401, &[], &json!({ "ok": false, "error": "Unauthorized" }));
                return;
            }
            match path {
                "/api/aur/storefront" => {
                    let (items, src) = get_storefront_items(&state);
                    write_json(&mut stream, 200, &[], &json!({ "ok": true, "items": items, "source": src }));
                }
                "/api/aur/search" => {
                    let q = qs.get("q").map(String::as_str).unwrap_or("");
                    write_json(&mut stream, 200, &[], &handle_search(&state, q));
                }
                "/api/aur/inspect" => {
                    let name = qs.get("name").map(String::as_str).unwrap_or("");
                    let strat = qs.get("strategy").map(String::as_str).unwrap_or("auto");
                    let prof = qs.get("profile").map(String::as_str).unwrap_or("auto");
                    let ai = qs.get("ai").map(String::as_str).unwrap_or("off");
                    let (code, body) = handle_inspect(&state, name, strat, prof, ai);
                    write_json(&mut stream, code, &[], &body);
                }
                "/api/installed" => {
                    let cil_dir = PortadoraPaths::from_env()
                        .map(|p| compact_home_path(&p.root_dir))
                        .unwrap_or_else(|_| "~/.local/share/portadora".to_string());
                    write_json(
                        &mut stream,
                        200,
                        &[],
                        &json!({ "ok": true, "items": collect_installed_json(&state), "cilDirectory": cil_dir }),
                    );
                }
                "/api/doctor" => {
                    write_json(&mut stream, 200, &[], &collect_doctor_json());
                }
                "/api/prefs" => {
                    let cil_dir = PortadoraPaths::from_env()
                        .map(|p| compact_home_path(&p.root_dir))
                        .unwrap_or_else(|_| "~/.local/share/portadora".to_string());
                    write_json(
                        &mut stream,
                        200,
                        &[],
                        &json!({ "ok": true, "theme": load_prefs_theme(), "cilDirectory": cil_dir }),
                    );
                }
                _ => {
                    write_json(&mut stream, 404, &[], &json!({ "ok": false, "error": "Not found" }));
                }
            }
            return;
        }

        // Static Vite bundle with strict canonical traversal guard
        let rel = path.trim_start_matches('/');
        let rel = if rel.is_empty() { "index.html" } else { rel };
        let candidate = state.ui_root.join(rel);
        let resolved = match fs::canonicalize(&candidate) {
            Ok(c) if c.starts_with(&state.ui_root) && c.is_file() => c,
            _ => state.ui_root.join("index.html"),
        };
        match fs::read(&resolved) {
            Ok(bytes) => {
                let mime = mime_for_path(&resolved);
                let cache = if rel.starts_with("assets/") {
                    "public, max-age=3600"
                } else {
                    "no-cache"
                };
                write_http_response(&mut stream, 200, mime, &[("Cache-Control", cache)], &bytes);
            }
            Err(_) => {
                write_http_response(&mut stream, 404, "text/plain; charset=utf-8", &[], b"UI bundle not found");
            }
        }
        return;
    }

    if method == "POST" {
        if path != "/api/action" {
            write_json(&mut stream, 404, &[], &json!({ "ok": false, "error": "Not found" }));
            return;
        }
        if !has_valid_header_token(&headers, &state.api_token, state.server_port) {
            write_json(&mut stream, 401, &[], &json!({ "ok": false, "error": "Unauthorized" }));
            return;
        }
        let clen = match headers.get("content-length") {
            None => 0usize,
            Some(s) => match s.parse::<usize>() {
                Ok(n) => n,
                Err(_) => {
                    write_json(&mut stream, 400, &[], &json!({ "ok": false, "error": "Invalid Content-Length" }));
                    return;
                }
            },
        };
        if clen > MAX_BODY_BYTES {
            write_json(&mut stream, 413, &[], &json!({ "ok": false, "error": "Payload too large" }));
            return;
        }
        let mut body_buf = vec![0u8; clen];
        if clen > 0 && reader.read_exact(&mut body_buf).is_err() {
            write_json(&mut stream, 400, &[], &json!({ "ok": false, "error": "Incomplete request body" }));
            return;
        }
        let parsed: Value = if clen == 0 {
            json!({})
        } else {
            match serde_json::from_slice(&body_buf) {
                Ok(v) => v,
                Err(_) => {
                    write_json(&mut stream, 400, &[], &json!({ "ok": false, "error": "Invalid JSON" }));
                    return;
                }
            }
        };
        let action = parsed.get("action").and_then(Value::as_str).unwrap_or("");
        let payload = parsed.get("payload").cloned().unwrap_or_else(|| json!({}));
        let (code, resp) = handle_action(&state, action, &payload);
        write_json(&mut stream, code, &[], &resp);
        return;
    }

    write_json(&mut stream, 405, &[], &json!({ "ok": false, "error": "Method not allowed" }));
}

fn spawn_http_server(
    ui_root: PathBuf,
    initial_tab: String,
    bind_port: u16,
) -> Result<(u16, String, Arc<ServerState>), String> {
    let listener = TcpListener::bind(("127.0.0.1", bind_port))
        .map_err(|e| format!("127.0.0.1:{bind_port} dinlenemedi: {e}"))?;
    let actual_port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();
    let api_token = random_hex(32)?;
    let boot_nonce = random_hex(24)?;
    let state = Arc::new(ServerState {
        ui_root,
        api_token,
        boot_nonce: boot_nonce.clone(),
        nonce_used: Mutex::new(false),
        initial_tab,
        server_port: actual_port,
        flathub_cache: RwLock::new(HashMap::new()),
        storefront_cache: RwLock::new(None),
        active_conns: AtomicUsize::new(0),
    });

    let srv_state = Arc::clone(&state);
    std::thread::spawn(move || {
        for incoming in listener.incoming() {
            let Ok(mut stream) = incoming else { continue };
            let Ok(peer) = stream.peer_addr() else { continue };
            if srv_state.active_conns.load(Ordering::Acquire) >= MAX_CONCURRENT_CONNS {
                write_json(&mut stream, 503, &[], &json!({ "ok": false, "error": "Busy" }));
                continue;
            }
            let st = Arc::clone(&srv_state);
            st.active_conns.fetch_add(1, Ordering::AcqRel);
            std::thread::spawn(move || {
                struct ConnGuard(Arc<ServerState>);
                impl Drop for ConnGuard {
                    fn drop(&mut self) {
                        self.0.active_conns.fetch_sub(1, Ordering::AcqRel);
                    }
                }
                let _guard = ConnGuard(Arc::clone(&st));
                handle_client(stream, peer, st);
            });
        }
    });

    Ok((actual_port, boot_nonce, state))
}

// ---------------------------------------------------------------------------
// Native GTK4 + libwebkitgtk-6.0.so.4 dynamic FFI (Zero Python!)
// ---------------------------------------------------------------------------

#[repr(C)]
struct GdkRgbaFfi {
    red: f32,
    green: f32,
    blue: f32,
    alpha: f32,
}

struct WebKitApi {
    web_view_new: unsafe extern "C" fn() -> *mut c_void,
    web_view_load_uri: unsafe extern "C" fn(*mut c_void, *const c_char),
    web_view_get_settings: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    web_view_set_background_color: unsafe extern "C" fn(*mut c_void, *const GdkRgbaFfi),
    settings_set_dev_extras: unsafe extern "C" fn(*mut c_void, c_int),
    policy_decision_ignore: unsafe extern "C" fn(*mut c_void),
    nav_decision_get_action: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    nav_action_get_request: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    uri_request_get_uri: unsafe extern "C" fn(*mut c_void) -> *const c_char,
}

static WEBKIT_API: OnceLock<Option<WebKitApi>> = OnceLock::new();
static ALLOWED_LOCAL_PORT: OnceLock<u16> = OnceLock::new();

fn load_webkit_api() -> Option<&'static WebKitApi> {
    WEBKIT_API
        .get_or_init(|| unsafe {
            let lib_name = CString::new("libwebkitgtk-6.0.so.4").ok()?;
            let handle = libc::dlopen(lib_name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
            if handle.is_null() {
                return None;
            }
            macro_rules! sym {
                ($name:literal) => {{
                    let Ok(cs) = CString::new($name) else {
                        libc::dlclose(handle);
                        return None;
                    };
                    let ptr = libc::dlsym(handle, cs.as_ptr());
                    if ptr.is_null() {
                        libc::dlclose(handle);
                        return None;
                    }
                    std::mem::transmute(ptr)
                }};
            }
            Some(WebKitApi {
                web_view_new: sym!("webkit_web_view_new"),
                web_view_load_uri: sym!("webkit_web_view_load_uri"),
                web_view_get_settings: sym!("webkit_web_view_get_settings"),
                web_view_set_background_color: sym!("webkit_web_view_set_background_color"),
                settings_set_dev_extras: sym!("webkit_settings_set_enable_developer_extras"),
                policy_decision_ignore: sym!("webkit_policy_decision_ignore"),
                nav_decision_get_action: sym!("webkit_navigation_policy_decision_get_navigation_action"),
                nav_action_get_request: sym!("webkit_navigation_action_get_request"),
                uri_request_get_uri: sym!("webkit_uri_request_get_uri"),
            })
        })
        .as_ref()
}

// WebKitPolicyDecisionType enum values from WebKitGTK 6.0 headers:
// 0 = WEBKIT_POLICY_DECISION_TYPE_NAVIGATION_ACTION
// 1 = WEBKIT_POLICY_DECISION_TYPE_NEW_WINDOW_ACTION
// 2 = WEBKIT_POLICY_DECISION_TYPE_RESPONSE
unsafe extern "C" fn on_decide_policy(
    _web_view: *mut c_void,
    decision: *mut c_void,
    decision_type: c_int,
    _user_data: *mut c_void,
) -> c_int {
    if decision.is_null() || (decision_type != 0 && decision_type != 1) {
        return 0; // FALSE -> default handling for HTTP responses
    }
    let Some(api) = load_webkit_api() else {
        return 0;
    };
    let action = (api.nav_decision_get_action)(decision);
    if action.is_null() {
        (api.policy_decision_ignore)(decision);
        return 1;
    }
    let req = (api.nav_action_get_request)(action);
    if req.is_null() {
        (api.policy_decision_ignore)(decision);
        return 1;
    }
    let uri_ptr = (api.uri_request_get_uri)(req);
    if uri_ptr.is_null() {
        (api.policy_decision_ignore)(decision);
        return 1;
    }
    let uri = CStr::from_ptr(uri_ptr).to_string_lossy();
    let allowed_port = ALLOWED_LOCAL_PORT.get().copied().unwrap_or(0);

    if let Some((scheme, host, port)) = extract_host_and_port(&uri) {
        if decision_type == 0 && scheme == "http" && host == "127.0.0.1" && port == Some(allowed_port) {
            return 0; // Allow in-WebView navigation strictly on our loopback port
        }
        (api.policy_decision_ignore)(decision);
        let safe = sanitize_external_url(Some(&uri), "");
        if !safe.is_empty() {
            let _ = spawn_detached_reaped(Path::new("/usr/bin/xdg-open"), &[&safe]);
        }
        return 1;
    }

    (api.policy_decision_ignore)(decision);
    1
}

fn launch_webkit_gtk4_window(actual_port: u16, boot_nonce: &str) -> i32 {
    let Some(api) = load_webkit_api() else {
        eprintln!("blaze-portadora-webui: libwebkitgtk-6.0.so.4 bulunamadı");
        return 2;
    };
    let _ = ALLOWED_LOCAL_PORT.set(actual_port);

    let url = format!("http://127.0.0.1:{actual_port}/?boot={boot_nonce}");
    let app = gtk4::Application::builder()
        .application_id("tr.com.blazeos.Portadora")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();

    app.connect_activate(move |gtk_app| {
        // Dark window surface eliminates any white flash while WebKit paints initial frame
        let provider = gtk4::CssProvider::new();
        provider.load_from_string("window.portadora-webui-win { background: #131314; }");
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let win = gtk4::ApplicationWindow::builder()
            .application(gtk_app)
            .title("Portadora — AUR Köprüsü & İzolasyon Katmanı")
            .default_width(1220)
            .default_height(780)
            .icon_name("blaze-portadora")
            .build();
        win.add_css_class("portadora-webui-win");

        unsafe {
            let wv_ptr = (api.web_view_new)();
            if !wv_ptr.is_null() {
                let settings = (api.web_view_get_settings)(wv_ptr);
                if !settings.is_null() {
                    (api.settings_set_dev_extras)(settings, 0);
                }
                let bg = GdkRgbaFfi {
                    red: 0.075,
                    green: 0.075,
                    blue: 0.078,
                    alpha: 1.0,
                };
                (api.web_view_set_background_color)(wv_ptr, &bg);

                if let Ok(sig) = CString::new("decide-policy") {
                    glib::gobject_ffi::g_signal_connect_data(
                        wv_ptr as *mut glib::gobject_ffi::GObject,
                        sig.as_ptr(),
                        Some(std::mem::transmute::<
                            unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, *mut c_void) -> c_int,
                            unsafe extern "C" fn(),
                        >(on_decide_policy)),
                        std::ptr::null_mut(),
                        None,
                        0,
                    );
                }

                if let Ok(c_uri) = CString::new(url.as_str()) {
                    (api.web_view_load_uri)(wv_ptr, c_uri.as_ptr());
                }

                let widget: gtk4::Widget =
                    glib::translate::from_glib_none(wv_ptr as *mut gtk4::ffi::GtkWidget);
                win.set_child(Some(&widget));
            }
        }
        win.present();
    });

    app.run_with_args::<&str>(&[]).into()
}

fn main() {
    if let Err(err) = require_non_root() {
        eprintln!("{err}");
        std::process::exit(1);
    }

    let args: Vec<String> = std::env::args().collect();
    let mut initial_tab = "discover".to_string();
    let mut headless_api = false;
    let mut bind_port: u16 = 0;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--headless-api" => headless_api = true,
            "--tab" => {
                if let Some(t) = args.get(i + 1) {
                    if matches!(
                        t.as_str(),
                        "discover" | "apps" | "cli" | "gaming" | "installed" | "doctor" | "macos-bsm"
                    ) {
                        initial_tab = t.clone();
                    }
                    i += 1;
                }
            }
            "--port" => {
                if let Some(p) = args.get(i + 1).and_then(|v| v.parse::<u16>().ok()) {
                    bind_port = p;
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }

    let ui_dir = resolve_ui_dir();
    let ui_root = match fs::canonicalize(&ui_dir) {
        Ok(r) if r.join("index.html").is_file() => r,
        _ => {
            eprintln!("blaze-portadora-webui: UI bundle not found at {}", ui_dir.display());
            std::process::exit(1);
        }
    };

    let (actual_port, boot_nonce, state) = match spawn_http_server(ui_root, initial_tab, bind_port) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("blaze-portadora-webui: {e}");
            std::process::exit(1);
        }
    };

    // Pre-warm storefront enrichment asynchronously so screenshots are ready immediately
    let warm_state = Arc::clone(&state);
    std::thread::spawn(move || {
        let _ = get_storefront_items(&warm_state);
    });

    if headless_api {
        println!(
            "{}",
            json!({
                "url": format!("http://127.0.0.1:{actual_port}/?boot={boot_nonce}"),
                "port": actual_port,
                "boot_nonce": boot_nonce,
            })
        );
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    }

    let code = launch_webkit_gtk4_window(actual_port, &boot_nonce);
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_url_allowlist_blocks_ssrf_and_non_https() {
        assert!(is_allowed_media_url("https://dl.flathub.org/media/a.png"));
        assert!(is_allowed_media_url("https://github.com/Vencord.png?size=512"));
        assert!(is_allowed_media_url("https://avatars.githubusercontent.com/u/1?v=4"));
        assert!(!is_allowed_media_url("http://dl.flathub.org/media/a.png"));
        assert!(!is_allowed_media_url("https://127.0.0.1/secret.png"));
        assert!(!is_allowed_media_url("https://evil.example/x.png"));
        assert!(!is_allowed_media_url("https://dl.flathub.org@evil.example/x.png"));
        assert!(!is_allowed_media_url("https://dl.flathub.org/media/{a,b}.png"));
        assert!(!is_allowed_media_url("https://dl.flathub.org/media/[1-100].png"));
        assert!(!is_allowed_media_url("file:///etc/passwd"));
        assert!(!is_allowed_media_url("javascript:alert(1)"));
        assert!(is_non_public_ip(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2))));
        assert!(is_non_public_ip(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))));
        assert!(is_non_public_ip(IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254))));
        assert!(!is_non_public_ip(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))));
    }

    #[test]
    fn image_magic_sniffer_blocks_svg_xss_and_allows_safe_formats() {
        assert_eq!(sniff_safe_image_mime(b"\x89PNG\r\n\x1a\nxxxx"), Some(("image/png", "png")));
        assert_eq!(sniff_safe_image_mime(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0, 0, 0]), Some(("image/jpeg", "jpg")));
        assert_eq!(sniff_safe_image_mime(b"RIFF1234WEBPxxxx"), Some(("image/webp", "webp")));
        assert_eq!(sniff_safe_image_mime(b"<svg viewBox=\"0 0 10 10\"></svg>"), Some(("image/svg+xml", "svg")));
        assert_eq!(sniff_safe_image_mime(b"<svg><script>alert(1)</script></svg>"), None);
        assert_eq!(sniff_safe_image_mime(b"<svg><svg:script>alert(1)</svg:script></svg>"), None);
        assert_eq!(sniff_safe_image_mime(b"<svg xmlns=\"http://www.w3.org/2000/svg\"onload=\"alert(1)\"></svg>"), None);
        assert_eq!(sniff_safe_image_mime(b"<svg><a href=\"&#x6a;avascript:alert(1)\"></a></svg>"), None);
        assert_eq!(sniff_safe_image_mime(b"<svg><use href=\"data:image/svg+xml;base64,AA==\"/></svg>"), None);
        assert_eq!(sniff_safe_image_mime(b"<svg onload=\"alert(1)\"></svg>"), None);
        assert_eq!(sniff_safe_image_mime(b"<html>not an image</html>"), None);
    }

    #[test]
    fn origin_port_pinning_and_sec_fetch_site_enforced() {
        let mut h = HashMap::new();
        h.insert("host".to_string(), "127.0.0.1:41234".to_string());
        h.insert("origin".to_string(), "http://127.0.0.1:41234".to_string());
        assert!(is_loopback_origin(&h, 41234));
        assert!(!is_loopback_origin(&h, 49999));
        h.insert("sec-fetch-site".to_string(), "cross-site".to_string());
        assert!(!is_loopback_origin(&h, 41234));
    }

    #[test]
    fn external_url_sanitizer_rejects_local_and_non_http() {
        assert_eq!(
            sanitize_external_url(Some("https://github.com/a/b"), "https://fallback"),
            "https://github.com/a/b"
        );
        assert_eq!(
            sanitize_external_url(Some("file:///etc/passwd"), "https://fallback"),
            "https://fallback"
        );
        assert_eq!(
            sanitize_external_url(Some("http://127.0.0.1:8080/admin"), "https://fallback"),
            "https://fallback"
        );
        assert_eq!(
            sanitize_external_url(Some("javascript:alert(1)"), "https://fallback"),
            "https://fallback"
        );
    }

    #[test]
    fn constant_time_compare_works() {
        assert!(ct_eq(b"secret123", b"secret123"));
        assert!(!ct_eq(b"secret123", b"secret124"));
        assert!(!ct_eq(b"secret123", b"short"));
    }
}
