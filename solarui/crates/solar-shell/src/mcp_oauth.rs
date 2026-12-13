// ==============================================================================
// Blaze AI Motion — Pure-Rust OAuth 2.1 + PKCE (S256) + MCP Discovery Engine
// - Zero new external crate dependencies (--locked --offline safe):
//     * FIPS 180-4 SHA-256 + RFC 4648 Base64URL (no padding)
//     * OS CSPRNG via libc::getrandom (fail-closed)
//     * Constant-time `ct_eq` for OAuth `state` CSRF verification
//     * RFC 9728 Protected Resource Metadata + RFC 8414 Authorization Server
//       Metadata + RFC 7591 Dynamic Client Registration
//     * Loopback callback listener (`127.0.0.1:0`) with timeout
//     * Strict HTTPS enforcement on all remote OAuth endpoints
//     * Zero secrets/codes in curl argv (always `-K -` stdin)
// ==============================================================================

use crate::mcp_vault::{McpTokenRecord, McpVault};
use serde::{Deserialize, Serialize};
use solar_common::t;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX_OAUTH_HTTP_BYTES: usize = 128 * 1024;
const OAUTH_HTTP_TIMEOUT_SECS: &str = "20";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkceChallenge {
    pub verifier: String,
    pub challenge: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OAuthServerMetadata {
    pub resource: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    #[serde(default)]
    pub registration_endpoint: Option<String>,
    #[serde(default)]
    pub scopes_supported: Vec<String>,
}

// ============================================================================
// Pure-Rust Cryptographic Primitives (SHA-256, Base64URL, CSPRNG, ct_eq)
// ============================================================================

pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn os_random_bytes(buf: &mut [u8]) -> Result<(), String> {
    let mut filled = 0usize;
    while filled < buf.len() {
        let rc = unsafe {
            libc::getrandom(
                buf[filled..].as_mut_ptr() as *mut libc::c_void,
                buf.len() - filled,
                0,
            )
        };
        if rc < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(format!("OS getrandom failed: {err}"));
        }
        if rc == 0 {
            return Err("OS getrandom returned 0 bytes".to_string());
        }
        filled += rc as usize;
    }
    Ok(())
}

/// FIPS 180-4 SHA-256 digest.
pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for block in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut digest = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        digest[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

/// RFC 4648 Section 5 Base64URL encoding without `=` padding.
pub fn base64url_encode_nopad(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((input.len() * 4).div_ceil(3));
    let mut i = 0usize;
    while i + 3 <= input.len() {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8) | (input[i + 2] as u32);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push(TABLE[(n & 0x3f) as usize] as char);
        i += 3;
    }
    match input.len() - i {
        1 => {
            let n = (input[i] as u32) << 16;
            out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        }
        2 => {
            let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8);
            out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        }
        _ => {}
    }
    out
}

/// Computes RFC 7636 `S256` challenge from a given verifier (`BASE64URL(SHA256(ASCII(verifier)))`).
pub fn pkce_s256_challenge(verifier: &str) -> String {
    let digest = sha256_bytes(verifier.as_bytes());
    base64url_encode_nopad(&digest)
}

/// Generates a fresh CSPRNG PKCE `S256` verifier (43..=128 chars) and challenge.
pub fn generate_pkce_s256() -> Result<PkceChallenge, String> {
    let mut raw = [0u8; 48];
    os_random_bytes(&mut raw)?;
    let verifier = base64url_encode_nopad(&raw);
    let challenge = pkce_s256_challenge(&verifier);
    Ok(PkceChallenge {
        verifier,
        challenge,
    })
}

fn generate_oauth_state() -> Result<String, String> {
    let mut raw = [0u8; 32];
    os_random_bytes(&mut raw)?;
    Ok(base64url_encode_nopad(&raw))
}

// ============================================================================
// URL Validation, Encoding & Safe Curl Helpers
// ============================================================================

/// Enforces strict HTTPS for all OAuth / remote MCP URLs, rejecting plaintext HTTP,
/// embedded credentials (`user:pass@`), control characters, and non-HTTP schemes.
/// Only allows `http://127.0.0.1` / `http://localhost` when `allow_loopback_http == true`.
pub fn validate_oauth_endpoint_url(url: &str, allow_loopback_http: bool) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err("Empty or oversized OAuth endpoint URL".to_string());
    }
    if trimmed
        .bytes()
        .any(|b| b < 0x21 || b == 0x7f || b == b'"' || b == b'\\' || b == b'<' || b == b'>')
    {
        return Err("OAuth endpoint URL contains illegal control or whitespace characters".to_string());
    }

    let (is_http, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (false, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (true, r)
    } else {
        return Err(format!("OAuth endpoint must use https:// (got '{}')", trimmed));
    };

    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err("OAuth endpoint URL must have a valid host without embedded credentials".to_string());
    }
    let host = authority_host(authority);
    if host.is_empty() {
        return Err("OAuth endpoint host cannot be empty".to_string());
    }
    if is_http {
        let is_loopback = is_loopback_host(&host);
        if !(allow_loopback_http && is_loopback) {
            return Err(format!(
                "Plaintext http:// OAuth endpoint rejected for security: '{}'",
                trimmed
            ));
        }
    }
    Ok(())
}

/// Extracts the lowercase host (without port, keeping `[..]` for IPv6) from a URL authority.
pub fn authority_host(authority: &str) -> String {
    let a = authority.trim();
    if let Some(rest) = a.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            let tail = &rest[end + 1..];
            if !(tail.is_empty() || tail.starts_with(':')) {
                return String::new();
            }
            return format!("[{}]", rest[..end].to_ascii_lowercase());
        }
        return String::new();
    }
    a.split(':').next().unwrap_or("").to_ascii_lowercase()
}

/// Exact loopback host match (never a prefix match: `localhost.evil.com` is NOT loopback).
pub fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

/// Returns the exact host of an `http(s)://` URL, or `None` when malformed.
pub fn url_host(url: &str) -> Option<String> {
    let t = url.trim();
    let rest = t.strip_prefix("https://").or_else(|| t.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let h = authority_host(authority);
    if h.is_empty() { None } else { Some(h) }
}

pub fn url_origin(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    let (scheme, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        ("https://", r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        ("http://", r)
    } else {
        return Err(format!("Invalid URL scheme: {}", trimmed));
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return Err(format!("Missing host in URL: {}", trimmed));
    }
    Ok(format!("{}{}", scheme, authority))
}

pub fn percent_encode_rfc3986(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

pub fn percent_decode_query(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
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
    String::from_utf8_lossy(&out).to_string()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn curl_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn curl_http_request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
    allow_loopback_http: bool,
) -> Result<(u16, String), String> {
    validate_oauth_endpoint_url(url, allow_loopback_http)?;

    let mut cfg = String::new();
    cfg.push_str(&format!("url = {}\n", curl_quote(url)));
    cfg.push_str(&format!("request = {}\n", curl_quote(method)));
    cfg.push_str(&format!("max-time = {}\n", OAUTH_HTTP_TIMEOUT_SECS));
    cfg.push_str("connect-timeout = 10\n");
    cfg.push_str("silent\n");
    cfg.push_str("show-error\n");
    // Do NOT follow redirects automatically on OAuth token/metadata endpoints (prevents open redirect / token leak)
    cfg.push_str("write-out = \"\\n__BLAZE_HTTP_CODE__:%{http_code}\"\n");
    for (k, v) in headers {
        cfg.push_str(&format!("header = {}\n", curl_quote(&format!("{}: {}", k, v))));
    }
    if let Some(b) = body {
        cfg.push_str(&format!("data-raw = {}\n", curl_quote(b)));
    }

    let mut child = Command::new("/usr/bin/curl")
        .args(["-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl spawn failed: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(cfg.as_bytes())
            .map_err(|e| format!("curl stdin write failed: {e}"))?;
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let cap = (MAX_OAUTH_HTTP_BYTES + 1024) as u64;
    let h_out = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut s) = stdout {
            let _ = s.by_ref().take(cap).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });
    let h_err = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut s) = stderr {
            let _ = s.by_ref().take(8192).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });

    let status = child
        .wait()
        .map_err(|e| format!("curl wait failed: {e}"))?;
    let raw_out = h_out.join().unwrap_or_default();
    let raw_err = h_err.join().unwrap_or_default();

    if !status.success() {
        return Err(format!(
            "OAuth HTTP request failed (rc={}): {}",
            status.code().unwrap_or(-1),
            crate::sysdebug::redact_sensitive_diagnostics(raw_err.trim())
        ));
    }

    let marker = "\n__BLAZE_HTTP_CODE__:";
    let (resp_body, code_str) = raw_out
        .rsplit_once(marker)
        .ok_or_else(|| "Malformed curl HTTP status sentinel".to_string())?;
    let http_code: u16 = code_str
        .trim()
        .parse()
        .map_err(|_| format!("Invalid HTTP status code '{}'", code_str.trim()))?;
    Ok((http_code, resp_body.to_string()))
}

// ============================================================================
// RFC 9728 + RFC 8414 Metadata Discovery & RFC 7591 Dynamic Client Registration
// ============================================================================

/// Extracts `resource_metadata="..."` from an HTTP `WWW-Authenticate: Bearer ...` header.
pub fn parse_resource_metadata_header(www_authenticate: &str) -> Option<String> {
    let lower = www_authenticate.to_ascii_lowercase();
    let key = "resource_metadata=";
    let pos = lower.find(key)?;
    let tail = www_authenticate[pos + key.len()..].trim_start();
    if let Some(quoted) = tail.strip_prefix('"') {
        let end = quoted.find('"')?;
        Some(quoted[..end].to_string())
    } else {
        let end = tail
            .find(|c: char| c == ',' || c.is_whitespace())
            .unwrap_or(tail.len());
        let val = tail[..end].trim();
        if val.is_empty() {
            None
        } else {
            Some(val.to_string())
        }
    }
}

/// Discovers OAuth 2.1 metadata for a remote MCP server via RFC 9728 + RFC 8414.
pub fn discover_oauth_metadata(
    mcp_url: &str,
    www_authenticate: Option<&str>,
    allow_loopback_http: bool,
) -> Result<OAuthServerMetadata, String> {
    validate_oauth_endpoint_url(mcp_url, allow_loopback_http)?;
    let origin = url_origin(mcp_url)?;

    // Step 1: RFC 9728 Protected Resource Metadata
    let mut prm_candidates: Vec<String> = Vec::new();
    if let Some(hdr) = www_authenticate {
        if let Some(meta_url) = parse_resource_metadata_header(hdr) {
            validate_oauth_endpoint_url(&meta_url, allow_loopback_http)?;
            prm_candidates.push(meta_url);
        }
    }
    prm_candidates.push(format!("{}/.well-known/oauth-protected-resource", origin));

    let mut auth_server_origin = origin.clone();
    let mut scopes_supported: Vec<String> = Vec::new();
    let mut resource_id = mcp_url.to_string();

    for prm_url in prm_candidates {
        if let Ok((code, body)) = curl_http_request(
            "GET",
            &prm_url,
            &[("Accept", "application/json")],
            None,
            allow_loopback_http,
        ) {
            if (200..300).contains(&code) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&body) {
                    if let Some(r) = val.get("resource").and_then(|v| v.as_str()) {
                        if validate_oauth_endpoint_url(r, allow_loopback_http).is_ok() {
                            resource_id = r.to_string();
                        }
                    }
                    if let Some(as_url) = val
                        .get("authorization_servers")
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.first())
                        .and_then(|v| v.as_str())
                    {
                        validate_oauth_endpoint_url(as_url, allow_loopback_http)?;
                        auth_server_origin = as_url.trim_end_matches('/').to_string();
                    }
                    if let Some(sc) = val.get("scopes_supported").and_then(|v| v.as_array()) {
                        scopes_supported = sc
                            .iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect();
                    }
                    break;
                }
            }
        }
    }

    // Step 2: RFC 8414 Authorization Server Metadata (with OpenID fallback)
    let as_candidates = [
        format!("{}/.well-known/oauth-authorization-server", auth_server_origin),
        format!("{}/.well-known/openid-configuration", auth_server_origin),
    ];

    let mut last_err = String::from("No OAuth 2.1 authorization server metadata found");
    for as_url in as_candidates {
        match curl_http_request(
            "GET",
            &as_url,
            &[("Accept", "application/json")],
            None,
            allow_loopback_http,
        ) {
            Ok((code, body)) if (200..300).contains(&code) => {
                let val: serde_json::Value = serde_json::from_str(&body)
                    .map_err(|e| format!("Invalid OAuth AS metadata JSON: {e}"))?;
                let auth_ep = val
                    .get("authorization_endpoint")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "OAuth metadata missing authorization_endpoint".to_string())?
                    .to_string();
                let tok_ep = val
                    .get("token_endpoint")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "OAuth metadata missing token_endpoint".to_string())?
                    .to_string();
                let reg_ep = val
                    .get("registration_endpoint")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());

                // Enforce HTTPS (or loopback test mode) on every discovered endpoint!
                validate_oauth_endpoint_url(&auth_ep, allow_loopback_http)?;
                validate_oauth_endpoint_url(&tok_ep, allow_loopback_http)?;
                if let Some(ref r) = reg_ep {
                    validate_oauth_endpoint_url(r, allow_loopback_http)?;
                }

                if scopes_supported.is_empty() {
                    if let Some(sc) = val.get("scopes_supported").and_then(|v| v.as_array()) {
                        scopes_supported = sc
                            .iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect();
                    }
                }

                return Ok(OAuthServerMetadata {
                    resource: resource_id,
                    authorization_endpoint: auth_ep,
                    token_endpoint: tok_ep,
                    registration_endpoint: reg_ep,
                    scopes_supported,
                });
            }
            Ok((code, _)) => {
                last_err = format!("OAuth metadata endpoint {} returned HTTP {}", as_url, code);
            }
            Err(e) => {
                last_err = e;
            }
        }
    }

    Err(last_err)
}

/// Performs RFC 7591 Dynamic Client Registration for a public native loopback client (`token_endpoint_auth_method: "none"`).
pub fn register_dynamic_client_rfc7591(
    registration_endpoint: &str,
    redirect_uri: &str,
    allow_loopback_http: bool,
) -> Result<String, String> {
    validate_oauth_endpoint_url(registration_endpoint, allow_loopback_http)?;
    let payload = serde_json::json!({
        "client_name": "Blaze AI Motion (BlazeOS)",
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none"
    })
    .to_string();

    let (code, body) = curl_http_request(
        "POST",
        registration_endpoint,
        &[
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
        ],
        Some(&payload),
        allow_loopback_http,
    )?;
    if !(200..300).contains(&code) {
        return Err(format!(
            "Dynamic client registration failed (HTTP {}): {}",
            code,
            crate::sysdebug::redact_sensitive_diagnostics(&body.chars().take(240).collect::<String>())
        ));
    }
    let val: serde_json::Value = serde_json::from_str(&body)
        .map_err(|e| format!("Invalid DCR response JSON: {e}"))?;
    val.get("client_id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
        .ok_or_else(|| "DCR response missing client_id".to_string())
}

// ============================================================================
// Loopback OAuth 2.1 + PKCE Authorization Code Exchange
// ============================================================================

fn parse_callback_query(http_request: &str) -> Result<(String, String), String> {
    let first_line = http_request
        .lines()
        .next()
        .ok_or_else(|| "Empty HTTP callback request".to_string())?;
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    if method != "GET" {
        return Err(format!("Unexpected OAuth callback method '{}'", method));
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != "/callback" {
        return Err(format!("Unexpected OAuth callback path '{}'", path));
    }

    let mut code: Option<String> = None;
    let mut state: Option<String> = None;
    let mut error: Option<String> = None;
    let mut error_desc: Option<String> = None;

    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            let val = percent_decode_query(v);
            match k {
                "code" => code = Some(val),
                "state" => state = Some(val),
                "error" => error = Some(val),
                "error_description" => error_desc = Some(val),
                _ => {}
            }
        }
    }

    if let Some(err) = error {
        return Err(format!(
            "OAuth authorization denied: {}{}",
            err,
            error_desc
                .map(|d| format!(" ({})", d))
                .unwrap_or_default()
        ));
    }

    let c = code
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "OAuth callback missing 'code' parameter".to_string())?;
    let s = state
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "OAuth callback missing 'state' parameter".to_string())?;
    Ok((c, s))
}

fn parse_token_endpoint_response(
    body: &str,
    fallback_scopes: &[String],
    client_id: Option<String>,
) -> Result<McpTokenRecord, String> {
    let val: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("Invalid token JSON: {e}"))?;
    let access_token = val
        .get("access_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "OAuth token response missing access_token".to_string())?
        .to_string();
    let refresh_token = val
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string());
    let token_type = val
        .get("token_type")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Bearer")
        .to_string();
    let expires_at_unix = val
        .get("expires_in")
        .and_then(|v| v.as_i64())
        .filter(|&secs| secs > 0)
        .map(|secs| chrono::Utc::now().timestamp() + secs);
    let scopes: Vec<String> = val
        .get("scope")
        .and_then(|v| v.as_str())
        .map(|s| s.split_whitespace().map(|x| x.to_string()).collect())
        .unwrap_or_else(|| fallback_scopes.to_vec());

    Ok(McpTokenRecord {
        access_token,
        refresh_token,
        expires_at_unix,
        token_type,
        scopes,
        auth_mode: "oauth2".to_string(),
        client_id,
    })
}

/// Runs the full OAuth 2.1 + PKCE `S256` loopback flow using a custom URL launcher callback
/// (allows headless unit tests without invoking a real browser).
#[allow(clippy::too_many_arguments)]
pub fn run_loopback_oauth_flow_with_launcher(
    server_id: &str,
    meta: &OAuthServerMetadata,
    explicit_client_id: Option<&str>,
    scopes: &[String],
    timeout_secs: u64,
    vault: &McpVault,
    allow_loopback_http: bool,
    open_auth_url: impl FnOnce(&str) -> Result<(), String>,
) -> Result<McpTokenRecord, String> {
    validate_oauth_endpoint_url(&meta.authorization_endpoint, allow_loopback_http)?;
    validate_oauth_endpoint_url(&meta.token_endpoint, allow_loopback_http)?;

    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed to bind loopback OAuth listener: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed to read loopback port: {e}"))?
        .port();
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Failed to set nonblocking OAuth listener: {e}"))?;

    let redirect_uri = format!("http://127.0.0.1:{}/callback", port);
    let client_id = if let Some(cid) = explicit_client_id.filter(|s| !s.trim().is_empty()) {
        cid.trim().to_string()
    } else if let Some(ref reg_ep) = meta.registration_endpoint {
        register_dynamic_client_rfc7591(reg_ep, &redirect_uri, allow_loopback_http)?
    } else {
        return Err(t(
            "Bu MCP sunucusu dinamik istemci kaydı (RFC 7591) sunmuyor; lütfen Client ID veya API Token girin",
            "This MCP server does not advertise RFC 7591 dynamic client registration; please enter a Client ID or API Token",
        )
        .to_string());
    };

    let pkce = generate_pkce_s256()?;
    let expected_state = generate_oauth_state()?;
    let scope_str = if scopes.is_empty() {
        meta.scopes_supported.join(" ")
    } else {
        scopes.join(" ")
    };

    let mut auth_url = format!(
        "{}?response_type=code&client_id={}&redirect_uri={}&code_challenge={}&code_challenge_method=S256&state={}&resource={}",
        meta.authorization_endpoint,
        percent_encode_rfc3986(&client_id),
        percent_encode_rfc3986(&redirect_uri),
        percent_encode_rfc3986(&pkce.challenge),
        percent_encode_rfc3986(&expected_state),
        percent_encode_rfc3986(&meta.resource),
    );
    if !scope_str.trim().is_empty() {
        auth_url.push_str("&scope=");
        auth_url.push_str(&percent_encode_rfc3986(scope_str.trim()));
    }

    open_auth_url(&auth_url)?;

    // Wait for loopback callback with hard timeout
    let deadline = Instant::now() + Duration::from_secs(timeout_secs.clamp(5, 300));
    let mut stream = loop {
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err(t(
                        "OAuth 2.1 yetkilendirmesi zaman aşımına uğradı",
                        "OAuth 2.1 authorization timed out waiting for browser callback",
                    )
                    .to_string());
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(e) => return Err(format!("OAuth loopback accept failed: {e}")),
        }
    };

    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut req_buf = [0u8; 8192];
    let n = stream
        .read(&mut req_buf)
        .map_err(|e| format!("Failed reading OAuth callback request: {e}"))?;
    let req_text = String::from_utf8_lossy(&req_buf[..n]).to_string();

    let (auth_code, got_state) = match parse_callback_query(&req_text) {
        Ok(pair) => pair,
        Err(err) => {
            let html = "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<html><body><h2>Blaze AI Motion</h2><p>Authorization failed or was cancelled. You may close this tab.</p></body></html>";
            let _ = stream.write_all(html.as_bytes());
            return Err(err);
        }
    };

    // Constant-time CSRF state check
    if !ct_eq(got_state.as_bytes(), expected_state.as_bytes()) {
        let html = "HTTP/1.1 403 Forbidden\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<html><body><h2>Blaze AI Motion</h2><p>Security error: OAuth state mismatch (possible CSRF). Rejected.</p></body></html>";
        let _ = stream.write_all(html.as_bytes());
        return Err("Security block: OAuth state mismatch (CSRF protection)".to_string());
    }

    let ok_html = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<html><body style=\"font-family:sans-serif;background:#111;color:#eee;padding:32px\"><h2>Blaze AI Motion</h2><p>Yetkilendirme tamamlandi. Bu tarayici sekmesini kapatabilirsiniz. / Authorization complete. You can close this tab.</p></body></html>";
    let _ = stream.write_all(ok_html.as_bytes());
    drop(stream);

    // Exchange authorization code + PKCE verifier at token_endpoint
    let form_body = format!(
        "grant_type=authorization_code&code={}&redirect_uri={}&client_id={}&code_verifier={}&resource={}",
        percent_encode_rfc3986(&auth_code),
        percent_encode_rfc3986(&redirect_uri),
        percent_encode_rfc3986(&client_id),
        percent_encode_rfc3986(&pkce.verifier),
        percent_encode_rfc3986(&meta.resource),
    );
    let (http_code, resp_body) = curl_http_request(
        "POST",
        &meta.token_endpoint,
        &[
            ("Content-Type", "application/x-www-form-urlencoded"),
            ("Accept", "application/json"),
        ],
        Some(&form_body),
        allow_loopback_http,
    )?;
    if !(200..300).contains(&http_code) {
        return Err(format!(
            "OAuth token exchange failed (HTTP {}): {}",
            http_code,
            crate::sysdebug::redact_sensitive_diagnostics(&resp_body.chars().take(240).collect::<String>())
        ));
    }

    let record = parse_token_endpoint_response(&resp_body, scopes, Some(client_id))?;
    vault.save_token(server_id, &record)?;
    Ok(record)
}

/// Runs the interactive browser OAuth 2.1 flow using `/usr/bin/xdg-open`.
pub fn run_loopback_oauth_flow(
    server_id: &str,
    meta: &OAuthServerMetadata,
    explicit_client_id: Option<&str>,
    scopes: &[String],
    timeout_secs: u64,
) -> Result<McpTokenRecord, String> {
    let vault = McpVault::open_default();
    run_loopback_oauth_flow_with_launcher(
        server_id,
        meta,
        explicit_client_id,
        scopes,
        timeout_secs,
        &vault,
        false,
        |url| {
            Command::new("/usr/bin/xdg-open")
                .arg(url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Could not launch browser via xdg-open: {e}"))
        },
    )
}

/// Refreshes an expired (or soon-expiring) OAuth 2.1 access token if a `refresh_token` is present.
pub fn refresh_token_if_expired(
    server_id: &str,
    meta: &OAuthServerMetadata,
    rec: &McpTokenRecord,
    vault: &McpVault,
    allow_loopback_http: bool,
) -> Result<McpTokenRecord, String> {
    if !rec.is_expired_within(60) {
        return Ok(rec.clone());
    }
    let Some(ref rt) = rec.refresh_token else {
        return Err("OAuth access token expired and no refresh_token is available".to_string());
    };
    let mut form_body = format!(
        "grant_type=refresh_token&refresh_token={}&resource={}",
        percent_encode_rfc3986(rt),
        percent_encode_rfc3986(&meta.resource),
    );
    if let Some(ref cid) = rec.client_id {
        form_body.push_str("&client_id=");
        form_body.push_str(&percent_encode_rfc3986(cid));
    }

    let (code, body) = curl_http_request(
        "POST",
        &meta.token_endpoint,
        &[
            ("Content-Type", "application/x-www-form-urlencoded"),
            ("Accept", "application/json"),
        ],
        Some(&form_body),
        allow_loopback_http,
    )?;
    if !(200..300).contains(&code) {
        return Err(format!("OAuth refresh failed (HTTP {})", code));
    }
    let mut refreshed = parse_token_endpoint_response(&body, &rec.scopes, rec.client_id.clone())?;
    if refreshed.refresh_token.is_none() {
        refreshed.refresh_token = rec.refresh_token.clone();
    }
    vault.save_token(server_id, &refreshed)?;
    Ok(refreshed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpStream;

    #[test]
    fn pkce_s256_matches_rfc7636_appendix_b_vector() {
        // RFC 7636 Appendix B official test vector:
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let expected = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert_eq!(pkce_s256_challenge(verifier), expected);

        let generated = generate_pkce_s256().unwrap();
        assert!(generated.verifier.len() >= 43 && generated.verifier.len() <= 128);
        assert_eq!(
            pkce_s256_challenge(&generated.verifier),
            generated.challenge
        );
    }

    #[test]
    fn host_parsing_is_exact_and_handles_ipv6_loopback() {
        assert_eq!(url_host("http://[::1]:8080/x").as_deref(), Some("[::1]"));
        assert_eq!(url_host("https://localhost.example.com/").as_deref(), Some("localhost.example.com"));
        assert_eq!(url_host("https://a@evil.com/").as_deref(), Some("evil.com"));
        assert!(validate_oauth_endpoint_url("http://[::1]:8080/token", true).is_ok());
        assert!(validate_oauth_endpoint_url("http://localhost.evil.com/token", true).is_err());
    }

    #[test]
    fn https_validation_rejects_plaintext_remote_and_malformed_urls() {
        assert!(validate_oauth_endpoint_url("https://mcp.figma.com/mcp", false).is_ok());
        assert!(validate_oauth_endpoint_url("http://mcp.figma.com/mcp", false).is_err());
        assert!(validate_oauth_endpoint_url("http://evil.example.com/auth", true).is_err());
        assert!(validate_oauth_endpoint_url("http://127.0.0.1:9999/token", false).is_err());
        assert!(validate_oauth_endpoint_url("http://127.0.0.1:9999/token", true).is_ok());
        assert!(validate_oauth_endpoint_url("https://user:pass@mcp.figma.com/mcp", false).is_err());
        assert!(validate_oauth_endpoint_url("javascript:alert(1)", false).is_err());
    }

    #[test]
    fn live_loopback_oauth21_discovery_dcr_pkce_and_csrf_block() {
        // Spin up a real loopback mock OAuth 2.1 Authorization Server (RFC 9728 + RFC 8414 + RFC 7591 + Token)
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{}", port);
        let base_srv = base.clone();

        let captured_challenge = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let cap_srv = captured_challenge.clone();

        let srv_handle = std::thread::spawn(move || {
            // Serve up to 6 sequential HTTP requests for discovery + DCR + token exchange
            for _ in 0..6 {
                let Ok((mut stream, _)) = server.accept() else {
                    break;
                };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut req_line = String::new();
                if reader.read_line(&mut req_line).is_err() {
                    continue;
                }
                let mut content_len = 0usize;
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" || h == "\n" {
                        break;
                    }
                    if let Some((k, v)) = h.split_once(':') {
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            content_len = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
                let mut body_bytes = vec![0u8; content_len];
                if content_len > 0 {
                    let _ = reader.read_exact(&mut body_bytes);
                }
                let body_str = String::from_utf8_lossy(&body_bytes).to_string();
                let path = req_line.split_whitespace().nth(1).unwrap_or("/");

                let (status, resp_json) = match path {
                    "/.well-known/oauth-protected-resource" => (
                        "200 OK",
                        serde_json::json!({
                            "resource": format!("{}/mcp", base_srv),
                            "authorization_servers": [base_srv],
                            "scopes_supported": ["mcp:read", "mcp:write"]
                        })
                        .to_string(),
                    ),
                    "/.well-known/oauth-authorization-server" => (
                        "200 OK",
                        serde_json::json!({
                            "issuer": base_srv,
                            "authorization_endpoint": format!("{}/authorize", base_srv),
                            "token_endpoint": format!("{}/token", base_srv),
                            "registration_endpoint": format!("{}/register", base_srv),
                            "code_challenge_methods_supported": ["S256"]
                        })
                        .to_string(),
                    ),
                    "/register" => (
                        "201 Created",
                        serde_json::json!({
                            "client_id": "blaze-dynamic-client-42"
                        })
                        .to_string(),
                    ),
                    "/token" => {
                        // Verify PKCE S256 verifier matches the challenge sent to /authorize!
                        let mut verifier = String::new();
                        for pair in body_str.split('&') {
                            if let Some((k, v)) = pair.split_once('=') {
                                if k == "code_verifier" {
                                    verifier = percent_decode_query(v);
                                }
                            }
                        }
                        let expected_ch = cap_srv.lock().unwrap().clone();
                        if !expected_ch.is_empty() && pkce_s256_challenge(&verifier) == expected_ch {
                            (
                                "200 OK",
                                serde_json::json!({
                                    "access_token": "oauth2_live_access_xyz",
                                    "refresh_token": "oauth2_live_refresh_abc",
                                    "token_type": "Bearer",
                                    "expires_in": 3600,
                                    "scope": "mcp:read mcp:write"
                                })
                                .to_string(),
                            )
                        } else {
                            (
                                "400 Bad Request",
                                serde_json::json!({"error": "invalid_grant"}).to_string(),
                            )
                        }
                    }
                    _ => ("404 Not Found", "{}".to_string()),
                };

                let resp = format!(
                    "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status,
                    resp_json.len(),
                    resp_json
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });

        // 1. Discover metadata via RFC 9728 + RFC 8414
        let mcp_url = format!("{}/mcp", base);
        let meta = discover_oauth_metadata(&mcp_url, None, true).unwrap();
        assert_eq!(meta.authorization_endpoint, format!("{}/authorize", base));
        assert_eq!(meta.token_endpoint, format!("{}/token", base));
        assert_eq!(meta.registration_endpoint, Some(format!("{}/register", base)));

        let tmp = tempfile::tempdir().unwrap();
        let vault = McpVault::open_in_file(tmp.path().join("blazeai_mcp_secrets.json"), false);

        // 2. Positive test: full PKCE S256 + DCR + exact state callback -> token stored in 0600 vault
        let cap_client = captured_challenge.clone();
        let rec = run_loopback_oauth_flow_with_launcher(
            "demo_srv",
            &meta,
            None,
            &["mcp:read".to_string()],
            10,
            &vault,
            true,
            move |auth_url| {
                // Parse redirect_uri, state, code_challenge from auth_url and simulate browser redirect
                let query = auth_url.split_once('?').unwrap().1;
                let mut redirect_uri = String::new();
                let mut state = String::new();
                let mut challenge = String::new();
                for pair in query.split('&') {
                    if let Some((k, v)) = pair.split_once('=') {
                        match k {
                            "redirect_uri" => redirect_uri = percent_decode_query(v),
                            "state" => state = percent_decode_query(v),
                            "code_challenge" => challenge = percent_decode_query(v),
                            _ => {}
                        }
                    }
                }
                *cap_client.lock().unwrap() = challenge;
                let host_port = redirect_uri
                    .strip_prefix("http://")
                    .unwrap()
                    .split('/')
                    .next()
                    .unwrap()
                    .to_string();
                std::thread::spawn(move || {
                    if let Ok(mut conn) = TcpStream::connect(&host_port) {
                        let req = format!(
                            "GET /callback?code=authcode_999&state={} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
                            state, host_port
                        );
                        let _ = conn.write_all(req.as_bytes());
                    }
                });
                Ok(())
            },
        )
        .unwrap();

        assert_eq!(rec.access_token, "oauth2_live_access_xyz");
        assert_eq!(rec.refresh_token.as_deref(), Some("oauth2_live_refresh_abc"));
        assert_eq!(rec.client_id.as_deref(), Some("blaze-dynamic-client-42"));
        assert_eq!(vault.load_token("demo_srv").unwrap().unwrap(), rec);

        // 3. Negative test: mismatched OAuth state MUST be rejected (CSRF protection)
        let csrf_err = run_loopback_oauth_flow_with_launcher(
            "demo_csrf",
            &meta,
            Some("fixed-client"),
            &[],
            10,
            &vault,
            true,
            move |auth_url| {
                let query = auth_url.split_once('?').unwrap().1;
                let mut redirect_uri = String::new();
                for pair in query.split('&') {
                    if let Some((k, v)) = pair.split_once('=') {
                        if k == "redirect_uri" {
                            redirect_uri = percent_decode_query(v);
                        }
                    }
                }
                let host_port = redirect_uri
                    .strip_prefix("http://")
                    .unwrap()
                    .split('/')
                    .next()
                    .unwrap()
                    .to_string();
                std::thread::spawn(move || {
                    if let Ok(mut conn) = TcpStream::connect(&host_port) {
                        let req = format!(
                            "GET /callback?code=stolen_code&state=WRONG_CSRF_STATE HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
                            host_port
                        );
                        let _ = conn.write_all(req.as_bytes());
                    }
                });
                Ok(())
            },
        )
        .unwrap_err();
        assert!(csrf_err.contains("CSRF") || csrf_err.contains("state mismatch"));
        assert!(!vault.has_token("demo_csrf"));

        // Close server cleanly
        let _ = TcpStream::connect(format!("127.0.0.1:{}", port));
        let _ = TcpStream::connect(format!("127.0.0.1:{}", port));
        let _ = srv_handle.join();
    }
}
