// ==============================================================================
// Blaze FireBond — WAN Zero-Knowledge Relay, Tailscale P2P & Delivery Engine
// ==============================================================================
// - Resolves peer connectivity routes in strict priority:
//     Direct LAN -> Tailscale/WireGuard P2P -> Zero-Knowledge Cloudflare Relay
// - Relay sees ONLY opaque mailbox IDs and ChaCha20-Poly1305 AEAD ciphertext;
//   bearer capability tokens are passed via `curl --config -` stdin (never argv).
// - Persists config, digest inbox, and seen-envelope replay protection at `0600`.
// ==============================================================================

use crate::crypto::{hex_encode, random_bytes};
use crate::protocol::{
    derive_relay_mailbox, firebond_state_dir, handshake_initiator, open_relay_envelope,
    seal_relay_envelope, AiDigestItem, FireBondMessage, PairedPeer, RelayEnvelope, TrustStore,
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use tokio::net::TcpStream;

pub const MAX_DIGEST_LOG_ENTRIES: usize = 50;
pub const MAX_SEEN_ENVELOPE_IDS: usize = 500;
const DEFAULT_HANDSHAKE_CONNECT_SECS: u64 = 4;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FireBondAppConfig {
    #[serde(default)]
    pub relay_url: String,
    #[serde(default = "default_true")]
    pub prefer_tailscale_p2p: bool,
    #[serde(default = "default_daemon_bind")]
    pub daemon_bind: String,
    #[serde(default)]
    pub auto_start_daemon: bool,
    #[serde(default = "default_poll_secs")]
    pub digest_poll_secs: u64,
}

fn default_true() -> bool {
    true
}

fn default_daemon_bind() -> String {
    "0.0.0.0:47890".to_string()
}

fn default_poll_secs() -> u64 {
    60
}

impl Default for FireBondAppConfig {
    fn default() -> Self {
        Self {
            relay_url: String::new(),
            prefer_tailscale_p2p: true,
            daemon_bind: default_daemon_bind(),
            auto_start_daemon: false,
            digest_poll_secs: default_poll_secs(),
        }
    }
}

pub fn config_path() -> PathBuf {
    firebond_state_dir().join("config.json")
}

pub fn digest_log_path() -> PathBuf {
    firebond_state_dir().join("digest_log.json")
}

pub fn seen_envelopes_path() -> PathBuf {
    firebond_state_dir().join("seen_envelope_ids.json")
}

fn write_private_atomic_0600(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if let Ok(meta) = fs::symlink_metadata(parent) {
            if meta.file_type().is_symlink() {
                return Err("Refusing symlinked FireBond directory".to_string());
            }
        }
        fs::create_dir_all(parent).map_err(|e| format!("firebond mkdir failed: {e}"))?;
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err("Refusing to overwrite symlinked FireBond file".to_string());
        }
    }
    let mut rnd = [0u8; 6];
    random_bytes(&mut rnd)?;
    let tmp = path.with_extension(format!("tmp.{}.{}", std::process::id(), hex_encode(&rnd)));
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&tmp)
        .map_err(|e| format!("open tmp firebond file failed: {e}"))?;
    f.set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("chmod tmp firebond file failed: {e}"))?;
    if let Err(e) = f.write_all(bytes).and_then(|_| f.sync_all()) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("write tmp firebond file failed: {e}"));
    }
    drop(f);
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("rename firebond file failed: {e}"));
    }
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    Ok(())
}

fn read_private_file_capped(path: &Path, max_bytes: u64) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return None;
    }
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let mut raw = String::new();
    f.take(max_bytes).read_to_string(&mut raw).ok()?;
    Some(raw)
}

impl FireBondAppConfig {
    pub fn load_from(path: &Path) -> Self {
        read_private_file_capped(path, 64 * 1024)
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default()
    }

    pub fn load() -> Self {
        Self::load_from(&config_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        let mut normalized = self.clone();
        if !normalized.relay_url.trim().is_empty() {
            normalized.relay_url = validate_relay_base_url(&normalized.relay_url)?;
        } else {
            normalized.relay_url.clear();
        }
        let bytes = serde_json::to_vec_pretty(&normalized)
            .map_err(|e| format!("encode FireBond config failed: {e}"))?;
        write_private_atomic_0600(path, &bytes)
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&config_path())
    }
}

/// Validates relay base URL: requires HTTPS everywhere except explicit loopback (`127.0.0.1` / `localhost`).
pub fn validate_relay_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Relay URL cannot be empty".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Relay URL contains invalid whitespace or control characters".to_string());
    }
    if trimmed.contains('?') || trimmed.contains('#') {
        return Err("Relay base URL must not contain query or fragment parts".to_string());
    }
    let (scheme, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        ("https", r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        ("http", r)
    } else {
        return Err("Relay URL must start with https:// (or http://localhost for local testing)".to_string());
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err("Relay URL has invalid authority or embedded credentials".to_string());
    }
    let host_only = if let Some(inner) = authority.strip_prefix('[') {
        inner.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if host_only.is_empty() {
        return Err("Relay URL is missing hostname".to_string());
    }
    let is_loopback = host_only == "127.0.0.1"
        || host_only.eq_ignore_ascii_case("localhost")
        || host_only == "::1";
    if scheme == "http" && !is_loopback {
        return Err("Cleartext http:// relay URL is rejected outside localhost/127.0.0.1".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn parse_ip_addr_show_iface(stdout: &str, iface_prefix: &str) -> Option<String> {
    for line in stdout.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        // Format: `4: tailscale0    inet 100.64.1.2/32 ...`
        if cols.len() >= 4 && cols[1].starts_with(iface_prefix) && cols[2] == "inet" {
            let ip = cols[3].split('/').next().unwrap_or("").trim();
            if !ip.is_empty() {
                return Some(ip.to_string());
            }
        }
    }
    None
}

/// Probes Tailscale/WireGuard IPv4 cleanly without failing if Tailscale is absent.
pub fn detect_tailscale_ipv4() -> Option<String> {
    if let Ok(out) = Command::new("tailscale")
        .args(["ip", "-4"])
        .stdin(Stdio::null())
        .output()
    {
        if out.status.success() {
            let first = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            if !first.is_empty() && first.parse::<std::net::Ipv4Addr>().is_ok() {
                return Some(first);
            }
        }
    }
    if let Ok(out) = Command::new("ip")
        .args(["-4", "-o", "addr", "show"])
        .stdin(Stdio::null())
        .output()
    {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(ip) = parse_ip_addr_show_iface(&text, "tailscale") {
                return Some(ip);
            }
            if let Some(ip) = parse_ip_addr_show_iface(&text, "wg") {
                return Some(ip);
            }
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeerRoute {
    DirectLan(String),
    TailscaleP2P(String),
    ZeroKnowledgeRelay(String),
}

impl PeerRoute {
    pub fn label(&self) -> &'static str {
        match self {
            Self::DirectLan(_) => "Wi-Fi LAN",
            Self::TailscaleP2P(_) => "Tailscale / WireGuard P2P",
            Self::ZeroKnowledgeRelay(_) => "Zero-Knowledge Relay",
        }
    }
}

pub fn normalize_peer_socket_addr(raw: &str, default_port: u16) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() || s.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    if s.contains(':') && (!s.starts_with('[') || s.contains("]:")) {
        Some(s.to_string())
    } else {
        Some(format!("{}:{}", s, default_port))
    }
}

pub fn resolve_peer_routes(peer: &PairedPeer, cfg: &FireBondAppConfig) -> Vec<PeerRoute> {
    let mut routes = Vec::new();
    if let Some(lan) = normalize_peer_socket_addr(&peer.last_endpoint, 47890) {
        routes.push(PeerRoute::DirectLan(lan));
    }
    if cfg.prefer_tailscale_p2p {
        if let Some(ts) = normalize_peer_socket_addr(&peer.tailscale_endpoint, 47890) {
            routes.push(PeerRoute::TailscaleP2P(ts));
        }
    }
    let relay_candidate = if !peer.relay_url.trim().is_empty() {
        peer.relay_url.trim()
    } else {
        cfg.relay_url.trim()
    };
    if let Ok(valid_relay) = validate_relay_base_url(relay_candidate) {
        routes.push(PeerRoute::ZeroKnowledgeRelay(valid_relay));
    }
    routes
}

// ============================================================================
// Digest Delivery Log & Replay Guard
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestLogEntry {
    pub digest_id: String,
    pub peer_id: String,
    pub peer_name: String,
    pub character: String,
    pub title: String,
    pub summary: String,
    pub items: Vec<AiDigestItem>,
    pub generated_at_rfc3339: String,
    pub delivered_at_rfc3339: String,
    pub route: String,
    pub direction: String, // "outbound" or "inbound"
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DigestDeliveryLog {
    #[serde(default)]
    pub entries: Vec<DigestLogEntry>,
}

impl DigestDeliveryLog {
    pub fn load_from(path: &Path) -> Self {
        read_private_file_capped(path, 512 * 1024)
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default()
    }

    pub fn load() -> Self {
        Self::load_from(&digest_log_path())
    }

    pub fn append_and_save_to(&mut self, path: &Path, entry: DigestLogEntry) -> Result<(), String> {
        self.entries
            .retain(|e| !(e.digest_id == entry.digest_id && e.direction == entry.direction && e.peer_id == entry.peer_id));
        self.entries.insert(0, entry);
        self.entries.truncate(MAX_DIGEST_LOG_ENTRIES);
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| format!("encode digest_log failed: {e}"))?;
        write_private_atomic_0600(path, &bytes)
    }

    pub fn append_and_save(&mut self, entry: DigestLogEntry) -> Result<(), String> {
        self.append_and_save_to(&digest_log_path(), entry)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SeenEnvelopeStore {
    ids: VecDeque<String>,
}

impl SeenEnvelopeStore {
    fn load_from(path: &Path) -> Self {
        read_private_file_capped(path, 128 * 1024)
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default()
    }

    fn contains(&self, id: &str) -> bool {
        self.ids.iter().any(|x| x == id)
    }

    fn insert_and_save(&mut self, path: &Path, id: String) -> Result<(), String> {
        if !self.contains(&id) {
            self.ids.push_back(id);
            while self.ids.len() > MAX_SEEN_ENVELOPE_IDS {
                self.ids.pop_front();
            }
            let bytes =
                serde_json::to_vec(self).map_err(|e| format!("encode seen_ids failed: {e}"))?;
            write_private_atomic_0600(path, &bytes)?;
        }
        Ok(())
    }
}

// ============================================================================
// HTTP Zero-Knowledge Relay Client (`curl --config -` stdin secrets)
// ============================================================================

#[derive(Debug, Clone, Deserialize)]
struct PollResponse {
    #[serde(default)]
    envelopes: Vec<RelayEnvelope>,
}

#[derive(Debug, Clone)]
pub struct RelayClient {
    pub timeout_secs: u64,
}

impl Default for RelayClient {
    fn default() -> Self {
        Self { timeout_secs: 15 }
    }
}

fn curl_quote_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' | '\r' | '\0' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

impl RelayClient {
    fn execute_curl(
        &self,
        method: &str,
        url: &str,
        bearer_secret: Option<&str>,
        json_body: Option<&str>,
    ) -> Result<(u16, String), String> {
        let mut cfg = String::new();
        cfg.push_str(&format!("url = {}\n", curl_quote_value(url)));
        cfg.push_str(&format!("request = {}\n", curl_quote_value(method)));
        if let Some(tok) = bearer_secret {
            cfg.push_str(&format!(
                "header = {}\n",
                curl_quote_value(&format!("Authorization: Bearer {}", tok.trim()))
            ));
        }
        if let Some(body) = json_body {
            cfg.push_str("header = \"Content-Type: application/json\"\n");
            cfg.push_str(&format!("data-raw = {}\n", curl_quote_value(body)));
        }

        let mut child = Command::new("curl")
            .args([
                "-sS",
                "--max-time",
                &self.timeout_secs.to_string(),
                "--write-out",
                "\n%{http_code}",
                "--config",
                "-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to spawn curl: {e}"))?;

        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(cfg.as_bytes())
                .map_err(|e| format!("Failed writing curl config: {e}"))?;
        }
        let out = child
            .wait_with_output()
            .map_err(|e| format!("Failed waiting for curl: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!("Relay HTTP request failed: {}", err.trim()));
        }
        let raw = String::from_utf8_lossy(&out.stdout);
        let (body, code_str) = raw
            .rsplit_once('\n')
            .ok_or_else(|| "Malformed curl status trailer".to_string())?;
        let code: u16 = code_str
            .trim()
            .parse()
            .map_err(|_| format!("Invalid HTTP status code: {}", code_str.trim()))?;
        Ok((code, body.to_string()))
    }

    pub fn health_check(&self, base_url: &str) -> Result<String, String> {
        let base = validate_relay_base_url(base_url)?;
        let (code, body) = self.execute_curl("GET", &format!("{base}/health"), None, None)?;
        if (200..300).contains(&code) {
            Ok(body.trim().to_string())
        } else {
            Err(format!("Relay health HTTP {}: {}", code, body.trim()))
        }
    }

    pub fn enqueue_envelope(
        &self,
        base_url: &str,
        mailbox_id: &str,
        mailbox_secret_hex: &str,
        env: &RelayEnvelope,
    ) -> Result<(), String> {
        let base = validate_relay_base_url(base_url)?;
        let url = format!("{base}/v1/mailbox/{mailbox_id}/enqueue");
        let payload = serde_json::to_string(env).map_err(|e| e.to_string())?;
        let (code, body) = self.execute_curl("POST", &url, Some(mailbox_secret_hex), Some(&payload))?;
        if (200..300).contains(&code) {
            Ok(())
        } else {
            Err(format!("Relay enqueue HTTP {}: {}", code, body.trim()))
        }
    }

    pub fn poll_envelopes(
        &self,
        base_url: &str,
        mailbox_id: &str,
        mailbox_secret_hex: &str,
    ) -> Result<Vec<RelayEnvelope>, String> {
        let base = validate_relay_base_url(base_url)?;
        let url = format!("{base}/v1/mailbox/{mailbox_id}/poll");
        let (code, body) = self.execute_curl("GET", &url, Some(mailbox_secret_hex), None)?;
        if !(200..300).contains(&code) {
            return Err(format!("Relay poll HTTP {}: {}", code, body.trim()));
        }
        let parsed: PollResponse =
            serde_json::from_str(&body).map_err(|e| format!("Invalid poll JSON: {e}"))?;
        Ok(parsed.envelopes)
    }

    pub fn ack_envelopes(
        &self,
        base_url: &str,
        mailbox_id: &str,
        mailbox_secret_hex: &str,
        envelope_ids: &[String],
    ) -> Result<(), String> {
        if envelope_ids.is_empty() {
            return Ok(());
        }
        let base = validate_relay_base_url(base_url)?;
        let url = format!("{base}/v1/mailbox/{mailbox_id}/ack");
        let payload = serde_json::json!({ "envelope_ids": envelope_ids }).to_string();
        let (code, body) = self.execute_curl("POST", &url, Some(mailbox_secret_hex), Some(&payload))?;
        if (200..300).contains(&code) {
            Ok(())
        } else {
            Err(format!("Relay ack HTTP {}: {}", code, body.trim()))
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliverOutcome {
    pub peer_id: String,
    pub peer_name: String,
    pub route: String,
    pub delivered: bool,
    pub detail: String,
}

async fn try_direct_tcp_send(
    addr: &str,
    store: &TrustStore,
    peer_id: &str,
    msg: &FireBondMessage,
) -> Result<(), String> {
    let connect_fut = TcpStream::connect(addr);
    let sock = tokio::time::timeout(Duration::from_secs(DEFAULT_HANDSHAKE_CONNECT_SECS), connect_fut)
        .await
        .map_err(|_| format!("Connect timeout to {addr}"))?
        .map_err(|e| format!("Connect to {addr} failed: {e}"))?;
    let mut chan = tokio::time::timeout(
        Duration::from_secs(DEFAULT_HANDSHAKE_CONNECT_SECS),
        handshake_initiator(sock, store, peer_id),
    )
    .await
    .map_err(|_| format!("Handshake timeout with {addr}"))??;
    tokio::time::timeout(Duration::from_secs(8), chan.send_message(msg))
        .await
        .map_err(|_| format!("Send timeout to {addr}"))?
}

/// Pushes any `FireBondMessage` to an active paired peer over Direct LAN -> Tailscale P2P -> Zero-Knowledge Relay.
pub async fn push_message_to_peer(
    store: &TrustStore,
    peer: &PairedPeer,
    msg: &FireBondMessage,
    cfg: &FireBondAppConfig,
) -> DeliverOutcome {
    if peer.revoked {
        return DeliverOutcome {
            peer_id: peer.peer_id.clone(),
            peer_name: peer.display_name.clone(),
            route: "Revoked".to_string(),
            delivered: false,
            detail: "Peer has been revoked".to_string(),
        };
    }

    let routes = resolve_peer_routes(peer, cfg);
    if routes.is_empty() {
        return DeliverOutcome {
            peer_id: peer.peer_id.clone(),
            peer_name: peer.display_name.clone(),
            route: "None".to_string(),
            delivered: false,
            detail: "No LAN/Tailscale endpoint or Relay URL configured for this peer".to_string(),
        };
    }

    let mut errors: Vec<String> = Vec::new();
    for route in routes {
        match &route {
            PeerRoute::DirectLan(addr) | PeerRoute::TailscaleP2P(addr) => {
                match try_direct_tcp_send(addr, store, &peer.peer_id, msg).await {
                    Ok(()) => {
                        return DeliverOutcome {
                            peer_id: peer.peer_id.clone(),
                            peer_name: peer.display_name.clone(),
                            route: route.label().to_string(),
                            delivered: true,
                            detail: format!("Delivered directly via {}", addr),
                        };
                    }
                    Err(e) => errors.push(format!("{}: {}", route.label(), e)),
                }
            }
            PeerRoute::ZeroKnowledgeRelay(base_url) => {
                let Ok(pair_key) = peer.pair_root_key() else {
                    errors.push("Relay: invalid pair_root_key".to_string());
                    continue;
                };
                let (mailbox_id, mailbox_secret) =
                    derive_relay_mailbox(&pair_key, &peer.peer_id);
                let env = match seal_relay_envelope(
                    &pair_key,
                    &store.local_device_id,
                    &peer.peer_id,
                    msg,
                ) {
                    Ok(e) => e,
                    Err(e) => {
                        errors.push(format!("Relay seal failed: {e}"));
                        continue;
                    }
                };
                let base = base_url.clone();
                let mb_id = mailbox_id.clone();
                let mb_sec = mailbox_secret.clone();
                let res = tokio::task::spawn_blocking(move || {
                    RelayClient::default().enqueue_envelope(&base, &mb_id, &mb_sec, &env)
                })
                .await;
                match res {
                    Ok(Ok(())) => {
                        return DeliverOutcome {
                            peer_id: peer.peer_id.clone(),
                            peer_name: peer.display_name.clone(),
                            route: route.label().to_string(),
                            delivered: true,
                            detail: format!("Queued zero-knowledge AEAD envelope at {}", base_url),
                        };
                    }
                    Ok(Err(e)) => errors.push(format!("Relay: {e}")),
                    Err(e) => errors.push(format!("Relay join error: {e}")),
                }
            }
        }
    }

    DeliverOutcome {
        peer_id: peer.peer_id.clone(),
        peer_name: peer.display_name.clone(),
        route: "Exhausted".to_string(),
        delivered: false,
        detail: errors.join(" | "),
    }
}

/// Polls the configured Zero-Knowledge Relay for envelopes addressed to this local device across
/// all active paired peers, decrypts & verifies AEAD tags, guards against replays, ACKs processed
/// envelopes, and returns decoded `(peer_id, peer_name, FireBondMessage)` items.
pub fn poll_local_relay_mailboxes(
    store: &TrustStore,
    cfg: &FireBondAppConfig,
    seen_path: &Path,
) -> Result<Vec<(String, String, FireBondMessage)>, String> {
    let mut seen = SeenEnvelopeStore::load_from(seen_path);
    let client = RelayClient::default();
    let mut decoded: Vec<(String, String, FireBondMessage)> = Vec::new();

    for peer in store.peers.values() {
        if peer.revoked {
            continue;
        }
        let relay_candidate = if !peer.relay_url.trim().is_empty() {
            peer.relay_url.trim()
        } else {
            cfg.relay_url.trim()
        };
        let Ok(base_url) = validate_relay_base_url(relay_candidate) else {
            continue;
        };
        let Ok(pair_key) = peer.pair_root_key() else {
            continue;
        };
        let (mailbox_id, mailbox_secret) =
            derive_relay_mailbox(&pair_key, &store.local_device_id);
        let Ok(envs) = client.poll_envelopes(&base_url, &mailbox_id, &mailbox_secret) else {
            continue;
        };

        let mut ack_ids = Vec::new();
        for env in envs {
            ack_ids.push(env.envelope_id.clone());
            if seen.contains(&env.envelope_id) {
                continue;
            }
            if let Ok(msg) = open_relay_envelope(&pair_key, &store.local_device_id, &env) {
                let _ = seen.insert_and_save(seen_path, env.envelope_id.clone());
                decoded.push((peer.peer_id.clone(), peer.display_name.clone(), msg));
            }
        }
        if !ack_ids.is_empty() {
            let _ = client.ack_envelopes(&base_url, &mailbox_id, &mailbox_secret, &ack_ids);
        }
    }
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{hex_encode, sha256};
    use crate::protocol::{accept_pairing_offer, create_pairing_offer, finalize_pairing_reply};
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn relay_url_validation_rejects_cleartext_non_loopback_and_credentials() {
        assert!(validate_relay_base_url("https://relay.blazeos.com.tr/").is_ok());
        assert_eq!(
            validate_relay_base_url("https://relay.blazeos.com.tr/").unwrap(),
            "https://relay.blazeos.com.tr"
        );
        assert!(validate_relay_base_url("http://127.0.0.1:8787").is_ok());
        assert!(validate_relay_base_url("http://localhost:8787/").is_ok());
        assert!(validate_relay_base_url("http://evil.example.com").is_err());
        assert!(validate_relay_base_url("https://user:pass@relay.blazeos.com.tr").is_err());
        assert!(validate_relay_base_url("https://relay.blazeos.com.tr?foo=1").is_err());
        assert!(validate_relay_base_url("").is_err());
    }

    #[test]
    fn tailscale_parser_and_route_ordering_preserve_priority() {
        let sample = "1: lo    inet 127.0.0.1/8 scope host lo\n4: tailscale0    inet 100.88.12.5/32 scope global tailscale0\n";
        assert_eq!(
            parse_ip_addr_show_iface(sample, "tailscale").as_deref(),
            Some("100.88.12.5")
        );

        let peer = PairedPeer {
            peer_id: "fb-phone".to_string(),
            display_name: "Pixel".to_string(),
            static_pub_hex: "00".repeat(32),
            pair_root_key_hex: "11".repeat(32),
            paired_at: String::new(),
            revoked: false,
            last_endpoint: "192.168.1.50:47890".to_string(),
            tailscale_endpoint: "100.88.12.99".to_string(),
            relay_url: String::new(),
        };
        let cfg = FireBondAppConfig {
            relay_url: "https://relay.blazeos.com.tr".to_string(),
            prefer_tailscale_p2p: true,
            ..Default::default()
        };
        let routes = resolve_peer_routes(&peer, &cfg);
        assert_eq!(
            routes,
            vec![
                PeerRoute::DirectLan("192.168.1.50:47890".to_string()),
                PeerRoute::TailscaleP2P("100.88.12.99:47890".to_string()),
                PeerRoute::ZeroKnowledgeRelay("https://relay.blazeos.com.tr".to_string()),
            ]
        );
    }

    #[test]
    fn config_and_digest_log_persist_with_0600_perms() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg_p = tmp.path().join("firebond/config.json");
        let cfg = FireBondAppConfig {
            relay_url: "https://relay.blazeos.com.tr/".to_string(),
            prefer_tailscale_p2p: false,
            daemon_bind: "127.0.0.1:47890".to_string(),
            auto_start_daemon: true,
            digest_poll_secs: 120,
        };
        cfg.save_to(&cfg_p).unwrap();
        let mode = fs::metadata(&cfg_p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let reloaded = FireBondAppConfig::load_from(&cfg_p);
        assert_eq!(reloaded.relay_url, "https://relay.blazeos.com.tr");
        assert!(!reloaded.prefer_tailscale_p2p);

        let log_p = tmp.path().join("firebond/digest_log.json");
        let mut log = DigestDeliveryLog::default();
        log.append_and_save_to(
            &log_p,
            DigestLogEntry {
                digest_id: "d-1".to_string(),
                peer_id: "fb-1".to_string(),
                peer_name: "Phone".to_string(),
                character: "Stolas".to_string(),
                title: "Hourly Digest".to_string(),
                summary: "All good".to_string(),
                items: vec![],
                generated_at_rfc3339: "2026-12-13T10:00:00Z".to_string(),
                delivered_at_rfc3339: "2026-12-13T10:00:01Z".to_string(),
                route: "Zero-Knowledge Relay".to_string(),
                direction: "outbound".to_string(),
            },
        )
        .unwrap();
        assert_eq!(DigestDeliveryLog::load_from(&log_p).entries.len(), 1);
    }

    #[tokio::test]
    async fn loopback_relay_roundtrip_delivers_and_decrypts_digest_with_replay_guard() {
        let tmp = tempfile::tempdir().unwrap();
        let mut pc = TrustStore::load_or_create_at(&tmp.path().join("pc.json"), "BlazePC").unwrap();
        let mut phone =
            TrustStore::load_or_create_at(&tmp.path().join("phone.json"), "Phone").unwrap();
        let offer = create_pairing_offer(&mut pc, "").unwrap();
        let (_, _, reply) = accept_pairing_offer(&mut phone, &offer, "").unwrap();
        finalize_pairing_reply(&mut pc, &reply).unwrap();

        let stored: Arc<Mutex<Vec<RelayEnvelope>>> = Arc::new(Mutex::new(Vec::new()));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let stored_srv = stored.clone();

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let store_ref = stored_srv.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 64 * 1024];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let (head, body) = req.split_once("\r\n\r\n").unwrap_or((&req, ""));
                    let first = head.lines().next().unwrap_or("");
                    let parts: Vec<&str> = first.split_whitespace().collect();
                    let (method, path) = (
                        parts.first().copied().unwrap_or(""),
                        parts.get(1).copied().unwrap_or(""),
                    );

                    let bearer = head
                        .lines()
                        .find(|l| l.to_ascii_lowercase().starts_with("authorization:"))
                        .and_then(|l| l.split_once(':').map(|x| x.1))
                        .and_then(|v| v.trim().strip_prefix("Bearer "))
                        .unwrap_or("")
                        .trim();

                    let write_resp = |status: &str, json_body: &str| -> Vec<u8> {
                        format!(
                            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json_body}",
                            json_body.len()
                        )
                        .into_bytes()
                    };

                    if path == "/health" {
                        let _ = sock.write_all(&write_resp("200 OK", "{\"ok\":true}")).await;
                        return;
                    }
                    let segs: Vec<&str> = path.trim_start_matches('/').split('/').collect();
                    if segs.len() == 4 && segs[0] == "v1" && segs[1] == "mailbox" {
                        let mb_id = segs[2];
                        let sec_bytes = crate::crypto::hex_decode(bearer).unwrap_or_default();
                        let mut id_in = b"fb-mb-id-v1:".to_vec();
                        id_in.extend_from_slice(&sec_bytes);
                        let expected_id = hex_encode(&sha256(&id_in)[..16]);
                        if expected_id != mb_id {
                            let _ = sock.write_all(&write_resp("403 Forbidden", "{\"error\":\"auth\"}")).await;
                            return;
                        }
                        match (method, segs[3]) {
                            ("POST", "enqueue") => {
                                let env: RelayEnvelope = serde_json::from_str(body).unwrap();
                                store_ref.lock().unwrap().push(env);
                                let _ = sock.write_all(&write_resp("200 OK", "{\"ok\":true}")).await;
                            }
                            ("GET", "poll") => {
                                let envs = store_ref.lock().unwrap().clone();
                                let out = serde_json::json!({ "envelopes": envs }).to_string();
                                let _ = sock.write_all(&write_resp("200 OK", &out)).await;
                            }
                            ("POST", "ack") => {
                                let v: serde_json::Value = serde_json::from_str(body).unwrap();
                                let acks: Vec<String> = v["envelope_ids"]
                                    .as_array()
                                    .unwrap()
                                    .iter()
                                    .filter_map(|x| x.as_str().map(String::from))
                                    .collect();
                                store_ref
                                    .lock()
                                    .unwrap()
                                    .retain(|e| !acks.contains(&e.envelope_id));
                                let _ = sock.write_all(&write_resp("200 OK", "{\"ok\":true}")).await;
                            }
                            _ => {
                                let _ = sock.write_all(&write_resp("404 Not Found", "{}")).await;
                            }
                        }
                    }
                });
            }
        });

        let relay_url = format!("http://127.0.0.1:{port}");
        let cfg = FireBondAppConfig {
            relay_url: relay_url.clone(),
            ..Default::default()
        };
        let peer_on_pc = pc.active_peer(&phone.local_device_id).unwrap().clone();
        let digest = FireBondMessage::AiDigest {
            digest_id: "d-loop-1".to_string(),
            character: "Stolas".to_string(),
            title: "Saatlik Ozet".to_string(),
            summary: "2 yeni posta, 1 takvim hatirlatmasi".to_string(),
            items: vec![],
            generated_at_rfc3339: "2026-12-13T12:00:00Z".to_string(),
            unread: true,
        };
        let outcome = push_message_to_peer(&pc, &peer_on_pc, &digest, &cfg).await;
        assert!(outcome.delivered, "Relay enqueue failed: {}", outcome.detail);
        assert_eq!(outcome.route, "Zero-Knowledge Relay");

        let phone_seen = tmp.path().join("seen.json");
        let received = tokio::task::spawn_blocking(move || {
            poll_local_relay_mailboxes(&phone, &cfg, &phone_seen)
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(received.len(), 1);
        assert!(stored.lock().unwrap().is_empty(), "ACK should drain mailbox");
    }
}
