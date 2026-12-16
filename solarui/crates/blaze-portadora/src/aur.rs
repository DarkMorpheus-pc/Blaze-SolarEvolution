//! AUR RPC v5 client and bounded snapshot downloader using `/usr/bin/curl` (zero unvendored crates).
//!
//! Security guarantees:
//! - Strictly enforces HTTPS + TLS 1.2+ (`--proto =https --tlsv1.2`) and safe curl argv.
//! - Applies a hard Rust byte read limit on stdout (defense-in-depth when upstream omits Content-Length).
//! - Polite client-side rate throttling + atomic local JSON cache.
//! - Extracts `.tar.gz` snapshots exclusively via `crate::tar_safe` (pure-Rust USTAR/PAX validator).

use crate::ir::{validate_pkg_name, AurSearchHit};
use crate::tar_safe::{extract_safe_tar_entries, gunzip_bounded, parse_safe_tar, MAX_SNAPSHOT_BYTES};
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use solar_common::persistence::atomic_write;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

const AUR_RPC_BASE: &str = "https://aur.archlinux.org/rpc/v5";
const AUR_SNAPSHOT_BASE: &str = "https://aur.archlinux.org/cgit/aur.git/snapshot";
const USER_AGENT: &str = "Portadora/5.10.4 (BlazeOS SolarEvolution; Fedora 45)";
const MAX_RPC_JSON_BYTES: usize = 4 * 1024 * 1024;
const CACHE_TTL_SECS: u64 = 300;
const MIN_REQUEST_GAP_MS: u64 = 250;

static LAST_AUR_REQ: Mutex<Option<Instant>> = Mutex::new(None);

#[derive(Debug, Deserialize)]
struct AurRpcResponse {
    #[serde(default)]
    resultcount: usize,
    #[serde(default)]
    results: Vec<AurRpcItem>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AurRpcItem {
    #[serde(rename = "Name", default)]
    name: String,
    #[serde(rename = "PackageBase", default)]
    package_base: String,
    #[serde(rename = "Version", default)]
    version: String,
    #[serde(rename = "Description", default)]
    description: Option<String>,
    #[serde(rename = "URL", default)]
    url: Option<String>,
    #[serde(rename = "NumVotes", default)]
    num_votes: u64,
    #[serde(rename = "Popularity", default)]
    popularity: f64,
    #[serde(rename = "OutOfDate", default)]
    out_of_date: Option<i64>,
    #[serde(rename = "Maintainer", default)]
    maintainer: Option<String>,
    #[serde(rename = "LastModified", default)]
    last_modified: Option<i64>,
}

fn polite_throttle() {
    if let Ok(mut guard) = LAST_AUR_REQ.lock() {
        if let Some(prev) = *guard {
            let elapsed = prev.elapsed();
            let gap = Duration::from_millis(MIN_REQUEST_GAP_MS);
            if elapsed < gap {
                std::thread::sleep(gap - elapsed);
            }
        }
        *guard = Some(Instant::now());
    }
}

pub fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// Fetches an HTTPS URL via `/usr/bin/curl` with TLS 1.2+, timeout, and hard Rust byte cap.
pub fn curl_https_bounded(url: &str, max_bytes: usize, max_time_secs: u32) -> Result<Vec<u8>> {
    if !url.starts_with("https://") {
        bail!("Refused non-HTTPS URL: {url}");
    }
    if url.contains('\0') || url.contains('\n') || url.contains('\r') {
        bail!("Refused URL with control characters");
    }

    let mut child = Command::new("/usr/bin/curl")
        .args([
            "--proto",
            "=https",
            "--tlsv1.2",
            "-fsSL",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "10",
            "--max-time",
            &max_time_secs.to_string(),
            "--max-filesize",
            &max_bytes.to_string(),
            "-A",
            USER_AGENT,
            "--",
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("failed to execute /usr/bin/curl")?;

    let mut stdout = child.stdout.take().context("missing curl stdout")?;
    let mut data = Vec::new();
    let mut buf = [0u8; 32768];
    loop {
        let n = stdout.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if data.len().saturating_add(n) > max_bytes {
            let _ = child.kill();
            let _ = child.wait();
            bail!("HTTP response exceeded hard safety limit ({max_bytes} bytes)");
        }
        data.extend_from_slice(&buf[..n]);
    }

    let output = child.wait_with_output()?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        bail!("curl failed ({}): {}", output.status, err.trim());
    }
    Ok(data)
}

/// Streams an HTTPS payload directly to `dest_path` using a fixed 64 KiB buffer (zero full-file RAM load)
/// with strict TLS 1.2+, hard byte cap, `O_NOFOLLOW`, and atomic rename.
pub fn curl_https_to_file_bounded(
    url: &str,
    dest_path: &Path,
    max_bytes: u64,
    max_time_secs: u32,
) -> Result<u64> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    if !url.starts_with("https://") {
        bail!("Refused non-HTTPS URL: {url}");
    }
    if url.contains('\0') || url.contains('\n') || url.contains('\r') {
        bail!("Refused URL with control characters");
    }
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_name = format!(
        ".{}.dl.tmp",
        dest_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("payload")
    );
    let tmp_path = dest_path.with_file_name(tmp_name);
    let _ = fs::remove_file(&tmp_path);

    let mut out_file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o644)
        .open(&tmp_path)
        .with_context(|| format!("failed to open temp download file {}", tmp_path.display()))?;

    let mut child = Command::new("/usr/bin/curl")
        .args([
            "--proto",
            "=https",
            "--tlsv1.2",
            "-fsSL",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "15",
            "--max-time",
            &max_time_secs.to_string(),
            "--max-filesize",
            &max_bytes.to_string(),
            "-A",
            USER_AGENT,
            "--",
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("failed to execute /usr/bin/curl")?;

    let mut stdout = child.stdout.take().context("missing curl stdout")?;
    let mut written: u64 = 0;
    let mut buf = [0u8; 65536];
    loop {
        let n = stdout.read(&mut buf)?;
        if n == 0 {
            break;
        }
        written = written.saturating_add(n as u64);
        if written > max_bytes {
            let _ = child.kill();
            let _ = child.wait();
            drop(out_file);
            let _ = fs::remove_file(&tmp_path);
            bail!("HTTP response exceeded hard safety limit ({max_bytes} bytes)");
        }
        if let Err(e) = out_file.write_all(&buf[..n]) {
            let _ = child.kill();
            let _ = child.wait();
            drop(out_file);
            let _ = fs::remove_file(&tmp_path);
            return Err(e.into());
        }
    }
    out_file.sync_all()?;
    drop(out_file);

    let output = child.wait_with_output()?;
    if !output.status.success() {
        let _ = fs::remove_file(&tmp_path);
        let err = String::from_utf8_lossy(&output.stderr);
        bail!("curl failed ({}): {}", output.status, err.trim());
    }
    fs::rename(&tmp_path, dest_path)?;
    Ok(written)
}

fn cache_file_fresh(path: &Path, ttl_secs: u64) -> Option<Vec<u8>> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    let age = SystemTime::now().duration_since(modified).ok()?;
    if age.as_secs() <= ttl_secs {
        fs::read(path).ok()
    } else {
        None
    }
}

fn parse_rpc_hits(raw: &[u8]) -> Result<Vec<AurSearchHit>> {
    let parsed: AurRpcResponse =
        serde_json::from_slice(raw).context("failed to parse AUR RPC v5 JSON")?;
    if let Some(err) = parsed.error {
        bail!("AUR RPC error: {err}");
    }
    let _ = parsed.resultcount;
    let mut hits: Vec<AurSearchHit> = parsed
        .results
        .into_iter()
        .filter(|item| validate_pkg_name(&item.name).is_ok())
        .map(|item| AurSearchHit {
            name: item.name,
            package_base: item.package_base,
            version: item.version,
            description: item.description.unwrap_or_default(),
            url: item.url,
            num_votes: item.num_votes,
            popularity: format!("{:.2}", item.popularity),
            out_of_date: item.out_of_date,
            maintainer: item.maintainer,
            last_modified: item.last_modified,
        })
        .collect();
    hits.sort_by(|a, b| b.num_votes.cmp(&a.num_votes).then_with(|| a.name.cmp(&b.name)));
    Ok(hits)
}

/// Searches AUR RPC v5 with caching and polite throttling.
pub fn search_aur(query: &str, cache_dir: &Path, limit: usize) -> Result<Vec<AurSearchHit>> {
    let trimmed = query.trim();
    if trimmed.len() < 2 {
        bail!("Search query must be at least 2 characters");
    }
    let cache_key = solar_common::sha256::sha256_bytes(trimmed.as_bytes());
    let cache_path = cache_dir.join("rpc").join(format!("search-{}.json", &cache_key[..16]));

    let bytes = if let Some(cached) = cache_file_fresh(&cache_path, CACHE_TTL_SECS) {
        cached
    } else {
        polite_throttle();
        let url = format!("{AUR_RPC_BASE}/search/{}", percent_encode_query(trimmed));
        let fresh = curl_https_bounded(&url, MAX_RPC_JSON_BYTES, 20)?;
        if let Some(parent) = cache_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = atomic_write(&cache_path, &fresh);
        fresh
    };

    let mut hits = parse_rpc_hits(&bytes)?;
    hits.truncate(limit.max(1));
    Ok(hits)
}

/// Queries AUR RPC v5 `/info/<pkgname>` to resolve canonical `pkgbase` and metadata.
pub fn fetch_aur_info(pkgname: &str, cache_dir: &Path) -> Result<Option<AurSearchHit>> {
    let clean = validate_pkg_name(pkgname).map_err(|e| anyhow::anyhow!(e))?;
    let cache_path = cache_dir.join("rpc").join(format!("info-{clean}.json"));

    let bytes = if let Some(cached) = cache_file_fresh(&cache_path, CACHE_TTL_SECS) {
        cached
    } else {
        polite_throttle();
        let url = format!("{AUR_RPC_BASE}/info/{}", percent_encode_query(clean));
        let fresh = curl_https_bounded(&url, MAX_RPC_JSON_BYTES, 20)?;
        if let Some(parent) = cache_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = atomic_write(&cache_path, &fresh);
        fresh
    };

    let hits = parse_rpc_hits(&bytes)?;
    Ok(hits.into_iter().find(|h| h.name == clean))
}

/// Downloads an AUR snapshot `.tar.gz` and extracts it safely via `crate::tar_safe` into `cache_dir/snapshots/<pkgbase>`.
pub fn fetch_and_extract_snapshot(pkgname: &str, cache_dir: &Path) -> Result<PathBuf> {
    let clean = validate_pkg_name(pkgname).map_err(|e| anyhow::anyhow!(e))?;
    let pkgbase = match fetch_aur_info(clean, cache_dir) {
        Ok(Some(hit)) if validate_pkg_name(&hit.package_base).is_ok() => hit.package_base,
        _ => clean.to_string(),
    };

    polite_throttle();
    let url = format!("{AUR_SNAPSHOT_BASE}/{}.tar.gz", percent_encode_query(&pkgbase));
    let gz_bytes = curl_https_bounded(&url, 8 * 1024 * 1024, 30)?;
    let tar_bytes = gunzip_bounded(&gz_bytes, MAX_SNAPSHOT_BYTES)?;
    let entries = parse_safe_tar(&tar_bytes)?;

    let snap_root = cache_dir.join("snapshots").join(&pkgbase);
    if snap_root.exists() {
        fs::remove_dir_all(&snap_root)?;
    }
    extract_safe_tar_entries(&entries, &snap_root)?;

    // AUR snapshots typically contain `<pkgbase>/PKGBUILD`
    let nested = snap_root.join(&pkgbase);
    if nested.join("PKGBUILD").is_file() || nested.join(".SRCINFO").is_file() {
        Ok(nested)
    } else {
        Ok(snap_root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encodes_search_queries_cleanly() {
        assert_eq!(percent_encode_query("hello world+1"), "hello%20world%2B1");
        assert_eq!(percent_encode_query("visual-studio-code-bin"), "visual-studio-code-bin");
    }

    #[test]
    fn parses_aur_rpc_v5_and_sorts_by_votes() {
        let sample = br#"{
            "resultcount": 3,
            "results": [
                {"Name": "pkg-a", "PackageBase": "pkg-a", "Version": "1.0-1", "Description": "A", "NumVotes": 10, "Popularity": 1.5},
                {"Name": "../bad", "PackageBase": "bad", "Version": "1.0-1", "NumVotes": 999, "Popularity": 9.9},
                {"Name": "pkg-b", "PackageBase": "pkg-b", "Version": "2.0-1", "Description": "B", "NumVotes": 42, "Popularity": 5.2}
            ]
        }"#;
        let hits = parse_rpc_hits(sample).unwrap();
        assert_eq!(hits.len(), 2, "invalid package name must be filtered out");
        assert_eq!(hits[0].name, "pkg-b");
        assert_eq!(hits[1].name, "pkg-a");
    }
}
