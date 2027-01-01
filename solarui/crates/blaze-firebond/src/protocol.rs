// ==============================================================================
// Blaze FireBond — Zero-Leak Discovery, Mutual Auth & Resumable Transfer Engine
// ==============================================================================
// - Default-deny peer trust store (`0600` inside `0700` dir) with X25519 + SAS
//   out-of-band pairing and instant peer revocation.
// - Rolling 15-minute HMAC-SHA256 privacy beacons: unpaired sniffers see zero
//   device names, zero usernames, and zero static identifiers.
// - Forward-secret X25519 + HKDF-SHA256 + ChaCha20-Poly1305 AEAD wire frames
//   with monotonic replay-proof nonces and 3 priority lanes (Control, Media, Bulk).
// - Adaptive pure-Rust fast block compression + SHA-256 verified resumable chunks
//   (`.fbpart` + `.fbstate.json`) that survive Wi-Fi drops and transport switches.
// ==============================================================================

use crate::crypto::{
    chacha20_poly1305_open, chacha20_poly1305_seal, ct_eq, derive_sas_code, hex_decode, hex_encode,
    hkdf_expand, hkdf_extract, hmac_sha256, random_bytes, sha256, x25519_diffie_hellman,
    x25519_keypair, zeroize_bytes, Sha256,
};
use crate::firesync::{FireSyncState, ScreenShareSignal};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const PROTOCOL_VERSION: u8 = 1;
pub const BEACON_EPOCH_SECS: u64 = 900; // 15-minute rolling privacy beacon
pub const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_CHUNK_BYTES: usize = 1024 * 1024;
pub const DEFAULT_CHUNK_BYTES: usize = 256 * 1024;
/// Hard per-transfer size ceiling (16 GiB) preventing remote sparse-file / disk-exhaustion DoS.
pub const MAX_TRANSFER_BYTES: u64 = 16 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Lane {
    Control = 0,
    MediaSignaling = 1,
    BulkTransfer = 2,
}

impl Lane {
    pub fn from_u8(v: u8) -> Result<Self, String> {
        match v {
            0 => Ok(Self::Control),
            1 => Ok(Self::MediaSignaling),
            2 => Ok(Self::BulkTransfer),
            _ => Err(format!("Unknown FireBond lane {v}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum CompressionMode {
    Raw = 0,
    LzFast = 1,
}

impl CompressionMode {
    pub fn from_u8(v: u8) -> Result<Self, String> {
        match v {
            0 => Ok(Self::Raw),
            1 => Ok(Self::LzFast),
            _ => Err(format!("Unknown compression mode {v}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportKind {
    UsbDirect,
    WifiLanDirect,
    TailscaleWireGuard,
    WifiDirectSoftAp,
    ZeroKnowledgeRelay,
    BleWakeOnly,
}

impl TransportKind {
    pub fn priority_rank(&self) -> u8 {
        match self {
            Self::UsbDirect => 0,
            Self::WifiLanDirect => 1,
            Self::TailscaleWireGuard => 2,
            Self::WifiDirectSoftAp => 3,
            Self::ZeroKnowledgeRelay => 4,
            Self::BleWakeOnly => 5,
        }
    }

    pub fn display_label(&self) -> &'static str {
        match self {
            Self::UsbDirect => "USB-C Direct",
            Self::WifiLanDirect => "Wi-Fi LAN",
            Self::TailscaleWireGuard => "Tailscale / WireGuard P2P",
            Self::WifiDirectSoftAp => "Wi-Fi Direct / SoftAP",
            Self::ZeroKnowledgeRelay => "Zero-Knowledge Relay",
            Self::BleWakeOnly => "BLE Wake",
        }
    }
}

/// Picks the best available transport and dynamically sizes chunks based on measured link speed
/// so low-bandwidth links never stall or feel unresponsive.
pub fn select_best_transport(available: &[TransportKind]) -> Option<TransportKind> {
    available.iter().copied().min_by_key(|t| t.priority_rank())
}

pub fn choose_adaptive_chunk_size(measured_bytes_per_sec: u64, transport: TransportKind) -> usize {
    if measured_bytes_per_sec == 0 {
        return match transport {
            TransportKind::UsbDirect => 512 * 1024,
            TransportKind::WifiLanDirect | TransportKind::TailscaleWireGuard => DEFAULT_CHUNK_BYTES,
            TransportKind::WifiDirectSoftAp => 128 * 1024,
            TransportKind::ZeroKnowledgeRelay | TransportKind::BleWakeOnly => 64 * 1024,
        };
    }
    if measured_bytes_per_sec < 1_500_000 {
        64 * 1024 // < 1.5 MB/s: small 64 KiB chunks for instant progress & zero UI stall
    } else if measured_bytes_per_sec < 12_000_000 {
        128 * 1024
    } else if measured_bytes_per_sec < 40_000_000 {
        256 * 1024
    } else {
        512 * 1024 // Fast Wi-Fi 6 / USB-C
    }
}

// ============================================================================
// Default-Deny Trust Store & Out-of-Band X25519 Pairing
// ============================================================================

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PairedPeer {
    pub peer_id: String,
    pub display_name: String,
    pub static_pub_hex: String,
    pub pair_root_key_hex: String,
    pub paired_at: String,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default)]
    pub last_endpoint: String,
    #[serde(default)]
    pub tailscale_endpoint: String,
    #[serde(default)]
    pub relay_url: String,
}

impl PairedPeer {
    pub fn pair_root_key(&self) -> Result<[u8; 32], String> {
        let b = hex_decode(&self.pair_root_key_hex)?;
        b.try_into()
            .map_err(|_| "Invalid pair_root_key length".to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustStore {
    pub schema_version: u32,
    pub local_device_id: String,
    pub local_display_name: String,
    pub local_static_sec_hex: String,
    pub local_static_pub_hex: String,
    pub peers: BTreeMap<String, PairedPeer>,
    /// One-time out-of-band pairing tokens generated by `pair-init` awaiting `pair-finalize`.
    #[serde(default)]
    pub pending_offers: BTreeMap<String, String>,
}

pub fn firebond_state_dir() -> PathBuf {
    let base = std::env::var("XDG_STATE_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
            PathBuf::from(home).join(".local/state")
        });
    base.join("blazeos").join("firebond")
}

pub fn trust_store_path() -> PathBuf {
    firebond_state_dir().join("peers.json")
}

impl TrustStore {
    pub fn load_or_create_at(path: &Path, default_name: &str) -> Result<Self, String> {
        match fs::symlink_metadata(path) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err("Refusing symlink for peers.json".to_string());
                }
                let mut f = OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NOFOLLOW)
                    .open(path)
                    .map_err(|e| format!("open peers.json failed: {e}"))?;
                let mut raw = String::new();
                std::io::Read::read_to_string(&mut std::io::Read::take(&mut f, 2 * 1024 * 1024), &mut raw)
                    .map_err(|e| format!("read peers.json failed: {e}"))?;
                let store: Self =
                    serde_json::from_str(&raw).map_err(|e| format!("parse peers.json failed: {e}"))?;
                return Ok(store);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("stat peers.json failed: {e}")),
        }
        let (sec, pubk) = x25519_keypair()?;
        let mut id_bytes = [0u8; 8];
        random_bytes(&mut id_bytes)?;
        let store = Self {
            schema_version: 1,
            local_device_id: format!("fb-{}", hex_encode(&id_bytes)),
            local_display_name: default_name.to_string(),
            local_static_sec_hex: hex_encode(&sec),
            local_static_pub_hex: hex_encode(&pubk),
            peers: BTreeMap::new(),
            pending_offers: BTreeMap::new(),
        };
        store.save_at(path)?;
        Ok(store)
    }

    pub fn save_at(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("firebond mkdir failed: {e}"))?;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| format!("serialize peers.json failed: {e}"))?;
        let mut rnd = [0u8; 6];
        random_bytes(&mut rnd)?;
        let tmp = path.with_extension(format!("tmp.{}.{}", std::process::id(), hex_encode(&rnd)));
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&tmp)
            .map_err(|e| format!("open tmp peers.json failed: {e}"))?;
        f.write_all(&bytes)
            .map_err(|e| format!("write tmp peers.json failed: {e}"))?;
        f.sync_all()
            .map_err(|e| format!("sync tmp peers.json failed: {e}"))?;
        drop(f);
        fs::rename(&tmp, path).map_err(|e| format!("rename peers.json failed: {e}"))?;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        Ok(())
    }

    pub fn local_static_secret(&self) -> Result<[u8; 32], String> {
        hex_decode(&self.local_static_sec_hex)?
            .try_into()
            .map_err(|_| "Invalid local static secret".to_string())
    }

    pub fn local_static_pub(&self) -> Result<[u8; 32], String> {
        hex_decode(&self.local_static_pub_hex)?
            .try_into()
            .map_err(|_| "Invalid local static pub".to_string())
    }

    pub fn active_peer(&self, peer_id: &str) -> Option<&PairedPeer> {
        self.peers.get(peer_id).filter(|p| !p.revoked)
    }

    pub fn revoke_peer(&mut self, peer_id: &str) -> bool {
        if let Some(p) = self.peers.get_mut(peer_id) {
            p.revoked = true;
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairingOffer {
    pub version: u8,
    pub device_id: String,
    pub display_name: String,
    pub static_pub_hex: String,
    pub pairing_token_hex: String,
    pub addr_hint: String,
}

impl PairingOffer {
    pub fn to_uri(&self) -> String {
        format!(
            "firebond://pair?v={}&id={}&name={}&pub={}&tok={}&addr={}",
            self.version,
            self.device_id,
            self.display_name.replace('&', "_").replace(' ', "%20"),
            self.static_pub_hex,
            self.pairing_token_hex,
            self.addr_hint
        )
    }

    pub fn to_reply_uri(&self) -> String {
        format!(
            "firebond://pair-reply?v={}&id={}&name={}&pub={}&tok={}&addr={}",
            self.version,
            self.device_id,
            self.display_name.replace('&', "_").replace(' ', "%20"),
            self.static_pub_hex,
            self.pairing_token_hex,
            self.addr_hint
        )
    }

    pub fn from_uri(uri: &str) -> Result<Self, String> {
        let trimmed = uri.trim();
        let rest = trimmed
            .strip_prefix("firebond://pair?")
            .or_else(|| trimmed.strip_prefix("firebond://pair-reply?"))
            .ok_or("Invalid FireBond pairing URI prefix")?;
        let mut kv = BTreeMap::new();
        for pair in rest.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                kv.insert(k, v.replace("%20", " "));
            }
        }
        let version: u8 = kv
            .get("v")
            .and_then(|s| s.parse().ok())
            .ok_or("Missing pairing URI version")?;
        if version != PROTOCOL_VERSION {
            return Err(format!("Unsupported FireBond pairing version {version}"));
        }
        Ok(Self {
            version,
            device_id: kv.get("id").cloned().ok_or("Missing id")?,
            display_name: kv
                .get("name")
                .cloned()
                .unwrap_or_else(|| "Paired Device".to_string()),
            static_pub_hex: kv.get("pub").cloned().ok_or("Missing pub")?,
            pairing_token_hex: kv.get("tok").cloned().ok_or("Missing tok")?,
            addr_hint: kv.get("addr").cloned().unwrap_or_default(),
        })
    }
}

/// Creates a fresh out-of-band pairing offer containing a random 128-bit pairing salt
/// and records the one-time token in `store.pending_offers` so `finalize_pairing_reply`
/// on this initiating device derives the exact same symmetric key and 6-digit SAS.
pub fn create_pairing_offer(store: &mut TrustStore, addr_hint: &str) -> Result<PairingOffer, String> {
    let mut tok = [0u8; 16];
    random_bytes(&mut tok)?;
    let tok_hex = hex_encode(&tok);
    // Keep pending offer table bounded to 16 most recent one-time offers (evict oldest timestamp)
    while store.pending_offers.len() >= 16 {
        if let Some(oldest) = store
            .pending_offers
            .iter()
            .min_by_key(|(_, ts)| (*ts).clone())
            .map(|(k, _)| k.clone())
        {
            store.pending_offers.remove(&oldest);
        } else {
            break;
        }
    }
    store
        .pending_offers
        .insert(tok_hex.clone(), chrono::Local::now().to_rfc3339());
    Ok(PairingOffer {
        version: PROTOCOL_VERSION,
        device_id: store.local_device_id.clone(),
        display_name: store.local_display_name.clone(),
        static_pub_hex: store.local_static_pub_hex.clone(),
        pairing_token_hex: tok_hex,
        addr_hint: addr_hint.to_string(),
    })
}

/// Derives the shared `pair_root_key` and identical 6-digit SAS verification code symmetrically
/// on both devices from static X25519 keys + out-of-band pairing token.
pub fn complete_pairing(
    store: &mut TrustStore,
    offer: &PairingOffer,
) -> Result<(PairedPeer, String), String> {
    if offer.device_id == store.local_device_id {
        return Err("Refused self-pairing with local device_id".to_string());
    }
    if let Some(existing) = store.peers.get(&offer.device_id) {
        if existing.revoked {
            return Err(format!(
                "Refused re-pairing previously revoked peer_id '{}'; remove explicitly first",
                offer.device_id
            ));
        }
        if existing.static_pub_hex != offer.static_pub_hex {
            return Err(format!(
                "Refused silently overwriting existing peer_id '{}' with a different public key",
                offer.device_id
            ));
        }
    }
    let mut local_sec = store.local_static_secret()?;
    let local_pub = store.local_static_pub()?;
    let peer_pub: [u8; 32] = hex_decode(&offer.static_pub_hex)?
        .try_into()
        .map_err(|_| "Invalid peer static public key")?;
    let token = hex_decode(&offer.pairing_token_hex)?;
    if token.len() < 16 {
        zeroize_bytes(&mut local_sec);
        return Err("Pairing token too short (minimum 128 bits required)".to_string());
    }

    let mut dh = x25519_diffie_hellman(&local_sec, &peer_pub)?;
    zeroize_bytes(&mut local_sec);
    // Canonical sorted public key transcript so BOTH sides compute the exact same SAS & root key
    let (pub_a, pub_b) = if local_pub <= peer_pub {
        (local_pub, peer_pub)
    } else {
        (peer_pub, local_pub)
    };
    let mut transcript = Vec::with_capacity(64 + token.len());
    transcript.extend_from_slice(&pub_a);
    transcript.extend_from_slice(&pub_b);
    transcript.extend_from_slice(&token);

    let mut prk = hkdf_extract(&token, &dh);
    zeroize_bytes(&mut dh);
    let mut pair_root_key = [0u8; 32];
    hkdf_expand(&prk, b"firebond-pair-root-v1", &mut pair_root_key);
    zeroize_bytes(&mut prk);
    let sas = derive_sas_code(&pair_root_key, &transcript);

    let peer = PairedPeer {
        peer_id: offer.device_id.clone(),
        display_name: offer.display_name.clone(),
        static_pub_hex: offer.static_pub_hex.clone(),
        pair_root_key_hex: hex_encode(&pair_root_key),
        paired_at: chrono::Local::now().to_rfc3339(),
        revoked: false,
        last_endpoint: offer.addr_hint.trim().to_string(),
        tailscale_endpoint: String::new(),
        relay_url: String::new(),
    };
    zeroize_bytes(&mut pair_root_key);
    store.peers.insert(peer.peer_id.clone(), peer.clone());
    Ok((peer, sas))
}

/// Device B calls this with Device A's `pair-init` URI: persists A into B's trust store
/// and returns a reciprocal `PairingOffer` (`to_reply_uri()`) echoing A's exact pairing token.
pub fn accept_pairing_offer(
    store: &mut TrustStore,
    offer: &PairingOffer,
    local_addr_hint: &str,
) -> Result<(PairedPeer, String, PairingOffer), String> {
    let (peer, sas) = complete_pairing(store, offer)?;
    let reply = PairingOffer {
        version: PROTOCOL_VERSION,
        device_id: store.local_device_id.clone(),
        display_name: store.local_display_name.clone(),
        static_pub_hex: store.local_static_pub_hex.clone(),
        pairing_token_hex: offer.pairing_token_hex.clone(),
        addr_hint: local_addr_hint.to_string(),
    };
    Ok((peer, sas, reply))
}

/// Device A calls this with Device B's `pair-reply` URI: verifies the one-time pairing token
/// was generated locally by `pair-init`, consumes it, and derives the matching root key & SAS.
pub fn finalize_pairing_reply(
    store: &mut TrustStore,
    reply: &PairingOffer,
) -> Result<(PairedPeer, String), String> {
    if store.pending_offers.remove(&reply.pairing_token_hex).is_none() {
        return Err(
            "Rejected pair-reply: unknown or already-consumed one-time pairing token".to_string(),
        );
    }
    complete_pairing(store, reply)
}

// ============================================================================
// Rolling 15-Minute Privacy Discovery Beacon (Zero Unpaired Metadata Leak)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollingBeacon {
    pub nonce_hex: String,
    pub tag_hex: String,
}

fn beacon_tag_for_epoch(pair_root_key: &[u8; 32], epoch: u64, nonce: &[u8; 16]) -> [u8; 16] {
    let mut msg = Vec::with_capacity(19 + 8 + 16);
    msg.extend_from_slice(b"firebond-beacon-v1:");
    msg.extend_from_slice(&epoch.to_be_bytes());
    msg.extend_from_slice(nonce);
    let full = hmac_sha256(pair_root_key, &msg);
    let mut tag = [0u8; 16];
    tag.copy_from_slice(&full[..16]);
    tag
}

pub fn build_rolling_beacon(pair_root_key: &[u8; 32], unix_secs: u64) -> Result<RollingBeacon, String> {
    let mut nonce = [0u8; 16];
    random_bytes(&mut nonce)?;
    let epoch = unix_secs / BEACON_EPOCH_SECS;
    let tag = beacon_tag_for_epoch(pair_root_key, epoch, &nonce);
    Ok(RollingBeacon {
        nonce_hex: hex_encode(&nonce),
        tag_hex: hex_encode(&tag),
    })
}

/// Checks a received opaque beacon against all active (non-revoked) paired peers within a
/// ±1 epoch (±15 min) clock skew window. Unpaired devices cannot decode or spoof this tag.
pub fn match_rolling_beacon<'a>(
    store: &'a TrustStore,
    beacon: &RollingBeacon,
    unix_secs: u64,
) -> Option<&'a PairedPeer> {
    let nonce: [u8; 16] = hex_decode(&beacon.nonce_hex).ok()?.try_into().ok()?;
    let tag: [u8; 16] = hex_decode(&beacon.tag_hex).ok()?.try_into().ok()?;
    let cur_epoch = unix_secs / BEACON_EPOCH_SECS;
    let epochs = [
        cur_epoch.saturating_sub(1),
        cur_epoch,
        cur_epoch.saturating_add(1),
    ];
    for peer in store.peers.values() {
        if peer.revoked {
            continue;
        }
        let Ok(key) = peer.pair_root_key() else {
            continue;
        };
        for &ep in &epochs {
            let expected = beacon_tag_for_epoch(&key, ep, &nonce);
            if ct_eq(&expected, &tag) {
                return Some(peer);
            }
        }
    }
    None
}

// ============================================================================
// Pure-Rust Fast Adaptive Chunk Compression (LZ-Fast with Bomb Protection)
// ============================================================================

/// Fast byte-stream LZ compressor suitable for bulk file chunks. Automatically returns
/// `(CompressionMode::Raw, input)` when data is incompressible (e.g. MP4, JPEG, ZIP, ZSTD).
pub fn compress_chunk_adaptive(input: &[u8]) -> (CompressionMode, Vec<u8>) {
    if input.len() < 64 {
        return (CompressionMode::Raw, input.to_vec());
    }
    let compressed = lz_fast_compress(input);
    if compressed.len() * 100 < input.len() * 92 {
        (CompressionMode::LzFast, compressed)
    } else {
        (CompressionMode::Raw, input.to_vec())
    }
}

pub fn decompress_chunk(
    mode: CompressionMode,
    data: &[u8],
    max_output: usize,
) -> Result<Vec<u8>, String> {
    match mode {
        CompressionMode::Raw => {
            if data.len() > max_output {
                return Err("Raw chunk exceeds maximum allowed size".to_string());
            }
            Ok(data.to_vec())
        }
        CompressionMode::LzFast => lz_fast_decompress(data, max_output),
    }
}

fn lz_fast_compress(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() / 2 + 16);
    out.extend_from_slice(&(input.len() as u32).to_le_bytes());

    let mut table = [u32::MAX; 4096];
    let mut i = 0usize;
    let mut lit_start = 0usize;

    let flush_literals = |out: &mut Vec<u8>, src: &[u8]| {
        let mut p = 0usize;
        while p < src.len() {
            let take = (src.len() - p).min(127);
            out.push(take as u8); // bit 7 == 0 -> literal run of 1..=127 bytes
            out.extend_from_slice(&src[p..p + take]);
            p += take;
        }
    };

    while i + 4 <= input.len() {
        let key = u32::from_le_bytes([input[i], input[i + 1], input[i + 2], input[i + 3]]);
        let h = ((key.wrapping_mul(2654435761)) >> 20) as usize & 4095;
        let cand = table[h];
        table[h] = i as u32;

        if cand != u32::MAX {
            let c = cand as usize;
            let dist = i - c;
            if dist > 0
                && dist <= 65_535
                && input[c] == input[i]
                && input[c + 1] == input[i + 1]
                && input[c + 2] == input[i + 2]
                && input[c + 3] == input[i + 3]
            {
                let mut mlen = 4usize;
                let max_mlen = (input.len() - i).min(130); // encoded as (mlen - 3) in 1..=127
                while mlen < max_mlen && input[c + mlen] == input[i + mlen] {
                    mlen += 1;
                }
                if lit_start < i {
                    flush_literals(&mut out, &input[lit_start..i]);
                }
                out.push(0x80 | ((mlen - 3) as u8)); // bit 7 == 1 -> match
                out.extend_from_slice(&(dist as u16).to_le_bytes());
                i += mlen;
                lit_start = i;
                continue;
            }
        }
        i += 1;
    }

    if lit_start < input.len() {
        flush_literals(&mut out, &input[lit_start..]);
    }
    out
}

fn lz_fast_decompress(data: &[u8], max_output: usize) -> Result<Vec<u8>, String> {
    if data.len() < 4 {
        return Err("Truncated compressed chunk header".to_string());
    }
    let expected_len = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
    if expected_len > max_output {
        return Err(format!(
            "Decompressed chunk length {} exceeds safety cap {}",
            expected_len, max_output
        ));
    }
    let mut out = Vec::with_capacity(expected_len);
    let mut pos = 4usize;
    while pos < data.len() {
        let token = data[pos];
        pos += 1;
        if token & 0x80 == 0 {
            let lit_len = token as usize;
            if lit_len == 0 || pos + lit_len > data.len() || out.len() + lit_len > expected_len {
                return Err("Corrupt LZ literal run".to_string());
            }
            out.extend_from_slice(&data[pos..pos + lit_len]);
            pos += lit_len;
        } else {
            let mlen = ((token & 0x7f) as usize) + 3;
            if pos + 2 > data.len() {
                return Err("Truncated LZ match offset".to_string());
            }
            let dist = u16::from_le_bytes([data[pos], data[pos + 1]]) as usize;
            pos += 2;
            if dist == 0 || dist > out.len() || out.len() + mlen > expected_len {
                return Err("Corrupt LZ back-reference".to_string());
            }
            for _ in 0..mlen {
                let b = out[out.len() - dist];
                out.push(b);
            }
        }
    }
    if out.len() != expected_len {
        return Err(format!(
            "LZ output length mismatch: got {}, expected {}",
            out.len(),
            expected_len
        ));
    }
    Ok(out)
}

// ============================================================================
// Wire Handshake & Replay-Proof ChaCha20-Poly1305 Encrypted Channel
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ClientHello {
    version: u8,
    peer_id: String,
    eph_pub_hex: String,
    client_nonce_hex: String,
    auth_tag_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ServerHello {
    version: u8,
    peer_id: String,
    eph_pub_hex: String,
    server_nonce_hex: String,
    auth_tag_hex: String,
}

pub struct EncryptedChannel<S> {
    stream: S,
    pub peer_id: String,
    pub peer_display_name: String,
    send_key: [u8; 32],
    recv_key: [u8; 32],
    send_dir: [u8; 4],
    recv_dir: [u8; 4],
    send_seq: u64,
    recv_seq: u64,
}

impl<S> Drop for EncryptedChannel<S> {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.send_key);
        zeroize_bytes(&mut self.recv_key);
    }
}

async fn write_plain_msg<S: AsyncWrite + Unpin>(stream: &mut S, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > 64 * 1024 {
        return Err("Handshake frame too large".to_string());
    }
    stream
        .write_all(&(bytes.len() as u32).to_be_bytes())
        .await
        .map_err(|e| format!("handshake write len error: {e}"))?;
    stream
        .write_all(bytes)
        .await
        .map_err(|e| format!("handshake write body error: {e}"))?;
    stream
        .flush()
        .await
        .map_err(|e| format!("handshake flush error: {e}"))?;
    Ok(())
}

async fn read_plain_msg<S: AsyncRead + Unpin>(stream: &mut S) -> Result<Vec<u8>, String> {
    let mut len_buf = [0u8; 4];
    stream
        .read_exact(&mut len_buf)
        .await
        .map_err(|e| format!("handshake read len error: {e}"))?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > 64 * 1024 {
        return Err(format!("Invalid handshake frame length {len}"));
    }
    let mut buf = vec![0u8; len];
    stream
        .read_exact(&mut buf)
        .await
        .map_err(|e| format!("handshake read body error: {e}"))?;
    Ok(buf)
}

fn derive_session_keys(
    pair_root_key: &[u8; 32],
    eph_dh: &[u8; 32],
    client_nonce: &[u8; 16],
    server_nonce: &[u8; 16],
) -> ([u8; 32], [u8; 32]) {
    let mut ikm = Vec::with_capacity(64);
    ikm.extend_from_slice(eph_dh);
    ikm.extend_from_slice(client_nonce);
    ikm.extend_from_slice(server_nonce);
    let prk = hkdf_extract(pair_root_key, &ikm);
    let mut c2s = [0u8; 32];
    let mut s2c = [0u8; 32];
    hkdf_expand(&prk, b"firebond-session-c2s-v1", &mut c2s);
    hkdf_expand(&prk, b"firebond-session-s2c-v1", &mut s2c);
    (c2s, s2c)
}

fn compute_client_hello_mac(
    pair_root_key: &[u8; 32],
    peer_id: &str,
    client_eph_pub: &[u8; 32],
    client_nonce: &[u8; 16],
) -> [u8; 32] {
    let mut data = Vec::with_capacity(64 + peer_id.len());
    data.extend_from_slice(b"fb-c2s-hello-v1:");
    data.extend_from_slice(peer_id.as_bytes());
    data.extend_from_slice(client_eph_pub);
    data.extend_from_slice(client_nonce);
    hmac_sha256(pair_root_key, &data)
}

fn compute_server_hello_mac(
    pair_root_key: &[u8; 32],
    server_id: &str,
    server_eph_pub: &[u8; 32],
    client_eph_pub: &[u8; 32],
    client_nonce: &[u8; 16],
    server_nonce: &[u8; 16],
) -> [u8; 32] {
    let mut data = Vec::with_capacity(112 + server_id.len());
    data.extend_from_slice(b"fb-s2c-hello-v1:");
    data.extend_from_slice(server_id.as_bytes());
    data.extend_from_slice(server_eph_pub);
    data.extend_from_slice(client_eph_pub);
    data.extend_from_slice(client_nonce);
    data.extend_from_slice(server_nonce);
    hmac_sha256(pair_root_key, &data)
}

/// Performs mutual X25519 + HMAC-SHA256 authenticated handshake as Initiator (Client).
pub async fn handshake_initiator<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    store: &TrustStore,
    target_peer_id: &str,
) -> Result<EncryptedChannel<S>, String> {
    let peer = store
        .active_peer(target_peer_id)
        .ok_or_else(|| format!("Peer '{}' is not paired or has been revoked", target_peer_id))?;
    let pair_key = peer.pair_root_key()?;

    let (eph_sec, eph_pub) = x25519_keypair()?;
    let mut client_nonce = [0u8; 16];
    random_bytes(&mut client_nonce)?;

    let mac = compute_client_hello_mac(&pair_key, &store.local_device_id, &eph_pub, &client_nonce);
    let hello = ClientHello {
        version: PROTOCOL_VERSION,
        peer_id: store.local_device_id.clone(),
        eph_pub_hex: hex_encode(&eph_pub),
        client_nonce_hex: hex_encode(&client_nonce),
        auth_tag_hex: hex_encode(&mac),
    };
    let hello_bytes = serde_json::to_vec(&hello).map_err(|e| e.to_string())?;
    write_plain_msg(&mut stream, &hello_bytes).await?;

    let resp_bytes = read_plain_msg(&mut stream).await?;
    let resp: ServerHello =
        serde_json::from_slice(&resp_bytes).map_err(|e| format!("Invalid ServerHello: {e}"))?;
    if resp.version != PROTOCOL_VERSION || resp.peer_id != peer.peer_id {
        return Err("ServerHello peer identity mismatch".to_string());
    }
    let srv_eph_pub: [u8; 32] = hex_decode(&resp.eph_pub_hex)?
        .try_into()
        .map_err(|_| "Invalid server ephemeral key")?;
    let srv_nonce: [u8; 16] = hex_decode(&resp.server_nonce_hex)?
        .try_into()
        .map_err(|_| "Invalid server nonce")?;
    let srv_tag: [u8; 32] = hex_decode(&resp.auth_tag_hex)?
        .try_into()
        .map_err(|_| "Invalid server auth tag")?;

    let expected_srv_mac = compute_server_hello_mac(
        &pair_key,
        &resp.peer_id,
        &srv_eph_pub,
        &eph_pub,
        &client_nonce,
        &srv_nonce,
    );
    if !ct_eq(&expected_srv_mac, &srv_tag) {
        return Err("Mutual authentication failed: invalid ServerHello MAC".to_string());
    }

    let mut dh = x25519_diffie_hellman(&eph_sec, &srv_eph_pub)?;
    let (c2s, s2c) = derive_session_keys(&pair_key, &dh, &client_nonce, &srv_nonce);
    zeroize_bytes(&mut dh);
    let mut eph_sec_wipe = eph_sec;
    zeroize_bytes(&mut eph_sec_wipe);
    let mut pair_key_wipe = pair_key;
    zeroize_bytes(&mut pair_key_wipe);

    Ok(EncryptedChannel {
        stream,
        peer_id: peer.peer_id.clone(),
        peer_display_name: peer.display_name.clone(),
        send_key: c2s,
        recv_key: s2c,
        send_dir: *b"FBC2",
        recv_dir: *b"FBS2",
        send_seq: 0,
        recv_seq: 0,
    })
}

/// Performs mutual X25519 + HMAC-SHA256 authenticated handshake as Responder (Daemon).
/// Immediately rejects any unknown, unpaired, or revoked peer BEFORE reading any app payload.
pub async fn handshake_responder<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    store: &TrustStore,
) -> Result<EncryptedChannel<S>, String> {
    let req_bytes = read_plain_msg(&mut stream).await?;
    let req: ClientHello =
        serde_json::from_slice(&req_bytes).map_err(|e| format!("Invalid ClientHello: {e}"))?;
    if req.version != PROTOCOL_VERSION {
        return Err(format!("Unsupported protocol version {}", req.version));
    }
    let peer = store.active_peer(&req.peer_id).ok_or_else(|| {
        format!(
            "REJECTED unpaired or revoked peer '{}'",
            req.peer_id
        )
    })?;
    let pair_key = peer.pair_root_key()?;

    let cli_eph_pub: [u8; 32] = hex_decode(&req.eph_pub_hex)?
        .try_into()
        .map_err(|_| "Invalid client ephemeral key")?;
    let cli_nonce: [u8; 16] = hex_decode(&req.client_nonce_hex)?
        .try_into()
        .map_err(|_| "Invalid client nonce")?;
    let cli_tag: [u8; 32] = hex_decode(&req.auth_tag_hex)?
        .try_into()
        .map_err(|_| "Invalid client auth tag")?;

    let expected_cli_mac =
        compute_client_hello_mac(&pair_key, &req.peer_id, &cli_eph_pub, &cli_nonce);
    if !ct_eq(&expected_cli_mac, &cli_tag) {
        return Err("REJECTED peer: invalid ClientHello HMAC".to_string());
    }

    let (srv_eph_sec, srv_eph_pub) = x25519_keypair()?;
    let mut srv_nonce = [0u8; 16];
    random_bytes(&mut srv_nonce)?;
    let mut dh = x25519_diffie_hellman(&srv_eph_sec, &cli_eph_pub)?;
    let (c2s, s2c) = derive_session_keys(&pair_key, &dh, &cli_nonce, &srv_nonce);
    zeroize_bytes(&mut dh);
    let mut srv_eph_wipe = srv_eph_sec;
    zeroize_bytes(&mut srv_eph_wipe);

    let srv_mac = compute_server_hello_mac(
        &pair_key,
        &store.local_device_id,
        &srv_eph_pub,
        &cli_eph_pub,
        &cli_nonce,
        &srv_nonce,
    );
    let mut pair_key_wipe = pair_key;
    zeroize_bytes(&mut pair_key_wipe);
    let resp = ServerHello {
        version: PROTOCOL_VERSION,
        peer_id: store.local_device_id.clone(),
        eph_pub_hex: hex_encode(&srv_eph_pub),
        server_nonce_hex: hex_encode(&srv_nonce),
        auth_tag_hex: hex_encode(&srv_mac),
    };
    let resp_bytes = serde_json::to_vec(&resp).map_err(|e| e.to_string())?;
    write_plain_msg(&mut stream, &resp_bytes).await?;

    Ok(EncryptedChannel {
        stream,
        peer_id: peer.peer_id.clone(),
        peer_display_name: peer.display_name.clone(),
        send_key: s2c,
        recv_key: c2s,
        send_dir: *b"FBS2",
        recv_dir: *b"FBC2",
        send_seq: 0,
        recv_seq: 0,
    })
}

impl<S: AsyncRead + AsyncWrite + Unpin> EncryptedChannel<S> {
    fn build_nonce(dir: [u8; 4], seq: u64) -> [u8; 12] {
        let mut n = [0u8; 12];
        n[0..4].copy_from_slice(&dir);
        n[4..12].copy_from_slice(&seq.to_be_bytes());
        n
    }

    pub async fn send_frame(&mut self, lane: Lane, payload: &[u8]) -> Result<(), String> {
        if payload.len() > MAX_FRAME_BYTES {
            return Err("Payload exceeds MAX_FRAME_BYTES".to_string());
        }
        let (comp_mode, wire_body) = compress_chunk_adaptive(payload);
        let seq = self.send_seq;
        self.send_seq = self
            .send_seq
            .checked_add(1)
            .ok_or("FireBond session sequence exhausted (rekey required)")?;

        let nonce = Self::build_nonce(self.send_dir, seq);
        let mut aad = [0u8; 11];
        aad[0] = PROTOCOL_VERSION;
        aad[1] = lane as u8;
        aad[2] = comp_mode as u8;
        aad[3..11].copy_from_slice(&seq.to_be_bytes());

        let (ct, tag) = chacha20_poly1305_seal(&self.send_key, &nonce, &aad, &wire_body);
        let mut header = [0u8; 15];
        header[0..11].copy_from_slice(&aad);
        header[11..15].copy_from_slice(&(ct.len() as u32).to_be_bytes());

        self.stream
            .write_all(&header)
            .await
            .map_err(|e| format!("send header failed: {e}"))?;
        self.stream
            .write_all(&ct)
            .await
            .map_err(|e| format!("send ciphertext failed: {e}"))?;
        self.stream
            .write_all(&tag)
            .await
            .map_err(|e| format!("send tag failed: {e}"))?;
        self.stream
            .flush()
            .await
            .map_err(|e| format!("send flush failed: {e}"))?;
        Ok(())
    }

    pub async fn recv_frame(&mut self) -> Result<(Lane, Vec<u8>), String> {
        let mut header = [0u8; 15];
        self.stream
            .read_exact(&mut header)
            .await
            .map_err(|e| format!("recv header failed: {e}"))?;
        let ver = header[0];
        if ver != PROTOCOL_VERSION {
            return Err(format!("Unsupported frame version {ver}"));
        }
        let lane = Lane::from_u8(header[1])?;
        let comp = CompressionMode::from_u8(header[2])?;
        let seq = u64::from_be_bytes(header[3..11].try_into().unwrap());
        if seq != self.recv_seq {
            return Err(format!(
                "Replay/reorder detected: expected seq {}, got {}",
                self.recv_seq, seq
            ));
        }
        let ct_len = u32::from_be_bytes(header[11..15].try_into().unwrap()) as usize;
        if ct_len > MAX_FRAME_BYTES + 64 {
            return Err(format!("Ciphertext frame too large: {ct_len}"));
        }

        let mut ct = vec![0u8; ct_len];
        self.stream
            .read_exact(&mut ct)
            .await
            .map_err(|e| format!("recv ciphertext failed: {e}"))?;
        let mut tag = [0u8; 16];
        self.stream
            .read_exact(&mut tag)
            .await
            .map_err(|e| format!("recv tag failed: {e}"))?;

        let nonce = Self::build_nonce(self.recv_dir, seq);
        let plain_wire = chacha20_poly1305_open(&self.recv_key, &nonce, &header[0..11], &ct, &tag)
            .map_err(|_| "AEAD tag verification failed (tampered frame)".to_string())?;
        self.recv_seq = self
            .recv_seq
            .checked_add(1)
            .ok_or("Receive sequence overflow")?;

        let plain = decompress_chunk(comp, &plain_wire, MAX_FRAME_BYTES)?;
        Ok((lane, plain))
    }

    pub async fn send_message(&mut self, msg: &FireBondMessage) -> Result<(), String> {
        let lane = msg.lane();
        let bytes = serde_json::to_vec(msg).map_err(|e| format!("encode msg failed: {e}"))?;
        self.send_frame(lane, &bytes).await
    }

    pub async fn recv_message(&mut self) -> Result<FireBondMessage, String> {
        let (_lane, bytes) = self.recv_frame().await?;
        serde_json::from_slice(&bytes).map_err(|e| format!("decode msg failed: {e}"))
    }
}

// ============================================================================
// High-Level FireBond Protocol Messages & Resumable File Engine
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiDigestItem {
    pub source: String,
    pub title: String,
    pub detail: String,
    #[serde(default)]
    pub timestamp: String,
    #[serde(default)]
    pub priority: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FireBondMessage {
    Ping {
        sent_at_ms: i64,
    },
    Pong {
        echo_sent_at_ms: i64,
        responder_now_ms: i64,
    },
    ClipboardPush {
        mime: String,
        text: String,
    },
    FireSyncUpdate(FireSyncState),
    ScreenSignal(ScreenShareSignal),
    AiDigest {
        digest_id: String,
        character: String,
        title: String,
        summary: String,
        items: Vec<AiDigestItem>,
        generated_at_rfc3339: String,
        #[serde(default)]
        unread: bool,
    },
    TransferOffer {
        transfer_id: String,
        file_name: String,
        total_bytes: u64,
        chunk_size: u32,
        total_chunks: u32,
        file_sha256_hex: String,
    },
    TransferAccept {
        transfer_id: String,
        completed_chunks: Vec<u32>,
    },
    TransferChunk {
        transfer_id: String,
        chunk_index: u32,
        chunk_sha256_hex: String,
        data_hex: String,
    },
    TransferAck {
        transfer_id: String,
        chunk_index: u32,
    },
    TransferComplete {
        transfer_id: String,
        saved_path: String,
        verified_sha256_hex: String,
    },
    Error {
        message: String,
    },
}

impl FireBondMessage {
    pub fn lane(&self) -> Lane {
        match self {
            Self::Ping { .. }
            | Self::Pong { .. }
            | Self::ClipboardPush { .. }
            | Self::FireSyncUpdate(_)
            | Self::AiDigest { .. }
            | Self::TransferOffer { .. }
            | Self::TransferAccept { .. }
            | Self::TransferAck { .. }
            | Self::TransferComplete { .. }
            | Self::Error { .. } => Lane::Control,
            Self::ScreenSignal(_) => Lane::MediaSignaling,
            Self::TransferChunk { .. } => Lane::BulkTransfer,
        }
    }
}

// ============================================================================
// Zero-Knowledge Relay Envelopes (Opaque Mailbox + End-to-End AEAD)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayEnvelope {
    pub version: u8,
    pub mailbox_id: String,
    pub envelope_id: String,
    pub sender_tag: String,
    pub nonce_hex: String,
    pub ciphertext_hex: String,
    pub tag_hex: String,
    pub created_at_ms: i64,
}

/// Derives `(mailbox_id_hex_32, mailbox_secret_hex_64)` for a given recipient peer.
/// The relay server verifies `sha256("fb-mb-id-v1:" || bearer_secret)[..16] == mailbox_id`,
/// learning neither device identities nor encryption keys.
pub fn derive_relay_mailbox(pair_root_key: &[u8; 32], recipient_peer_id: &str) -> (String, String) {
    let mut prk = hkdf_extract(b"firebond-relay-salt-v1", pair_root_key);
    let info = format!("firebond-relay-secret-v1:{}", recipient_peer_id);
    let mut mailbox_secret = [0u8; 32];
    hkdf_expand(&prk, info.as_bytes(), &mut mailbox_secret);
    zeroize_bytes(&mut prk);

    let mut id_input = Vec::with_capacity(12 + 32);
    id_input.extend_from_slice(b"fb-mb-id-v1:");
    id_input.extend_from_slice(&mailbox_secret);
    let mb_hash = sha256(&id_input);
    let mailbox_id = hex_encode(&mb_hash[..16]);
    let secret_hex = hex_encode(&mailbox_secret);
    zeroize_bytes(&mut mailbox_secret);
    (mailbox_id, secret_hex)
}

pub fn derive_sender_tag(pair_root_key: &[u8; 32], sender_device_id: &str) -> String {
    let msg = format!("fb-sender-tag-v1:{}", sender_device_id);
    let mac = hmac_sha256(pair_root_key, msg.as_bytes());
    hex_encode(&mac[..8])
}

fn derive_relay_aead_key(pair_root_key: &[u8; 32], mailbox_id: &str) -> [u8; 32] {
    let mut prk = hkdf_extract(b"firebond-relay-salt-v1", pair_root_key);
    let info = format!("firebond-relay-aead-v1:{}", mailbox_id);
    let mut env_key = [0u8; 32];
    hkdf_expand(&prk, info.as_bytes(), &mut env_key);
    zeroize_bytes(&mut prk);
    env_key
}

fn relay_envelope_aad(mailbox_id: &str, sender_tag: &str, envelope_id: &str) -> Vec<u8> {
    format!("fb-relay-env-v1:{}:{}:{}", mailbox_id, sender_tag, envelope_id).into_bytes()
}

pub fn seal_relay_envelope_with_nonce(
    pair_root_key: &[u8; 32],
    sender_device_id: &str,
    recipient_peer_id: &str,
    msg: &FireBondMessage,
    nonce: [u8; 12],
    envelope_id: &str,
    created_at_ms: i64,
) -> Result<RelayEnvelope, String> {
    let (mailbox_id, _) = derive_relay_mailbox(pair_root_key, recipient_peer_id);
    let sender_tag = derive_sender_tag(pair_root_key, sender_device_id);
    let mut env_key = derive_relay_aead_key(pair_root_key, &mailbox_id);
    let plaintext = serde_json::to_vec(msg).map_err(|e| format!("encode relay msg failed: {e}"))?;
    let aad = relay_envelope_aad(&mailbox_id, &sender_tag, envelope_id);
    let (ct, tag) = chacha20_poly1305_seal(&env_key, &nonce, &aad, &plaintext);
    zeroize_bytes(&mut env_key);
    Ok(RelayEnvelope {
        version: PROTOCOL_VERSION,
        mailbox_id,
        envelope_id: envelope_id.to_string(),
        sender_tag,
        nonce_hex: hex_encode(&nonce),
        ciphertext_hex: hex_encode(&ct),
        tag_hex: hex_encode(&tag),
        created_at_ms,
    })
}

pub fn seal_relay_envelope(
    pair_root_key: &[u8; 32],
    sender_device_id: &str,
    recipient_peer_id: &str,
    msg: &FireBondMessage,
) -> Result<RelayEnvelope, String> {
    let mut nonce = [0u8; 12];
    random_bytes(&mut nonce)?;
    let mut id_rnd = [0u8; 12];
    random_bytes(&mut id_rnd)?;
    let envelope_id = format!("fb-env-{}", hex_encode(&id_rnd));
    let created_at_ms = chrono::Utc::now().timestamp_millis();
    seal_relay_envelope_with_nonce(
        pair_root_key,
        sender_device_id,
        recipient_peer_id,
        msg,
        nonce,
        &envelope_id,
        created_at_ms,
    )
}

pub fn open_relay_envelope(
    pair_root_key: &[u8; 32],
    local_device_id: &str,
    env: &RelayEnvelope,
) -> Result<FireBondMessage, String> {
    if env.version != PROTOCOL_VERSION {
        return Err(format!("Unsupported RelayEnvelope version {}", env.version));
    }
    let (expected_mailbox_id, _) = derive_relay_mailbox(pair_root_key, local_device_id);
    if !ct_eq(expected_mailbox_id.as_bytes(), env.mailbox_id.as_bytes()) {
        return Err("RelayEnvelope mailbox_id mismatch for local device".to_string());
    }
    let nonce: [u8; 12] = hex_decode(&env.nonce_hex)?
        .try_into()
        .map_err(|_| "Invalid relay nonce length".to_string())?;
    let tag: [u8; 16] = hex_decode(&env.tag_hex)?
        .try_into()
        .map_err(|_| "Invalid relay tag length".to_string())?;
    let ct = hex_decode(&env.ciphertext_hex)?;
    let aad = relay_envelope_aad(&env.mailbox_id, &env.sender_tag, &env.envelope_id);

    let mut env_key = derive_relay_aead_key(pair_root_key, &env.mailbox_id);
    let opened = chacha20_poly1305_open(&env_key, &nonce, &aad, &ct, &tag);
    zeroize_bytes(&mut env_key);
    let plain = opened.map_err(|_| "RelayEnvelope AEAD verification failed".to_string())?;
    serde_json::from_slice(&plain).map_err(|e| format!("decode relay payload failed: {e}"))
}

/// Deterministic cross-platform KAT vectors so Android Kotlin and Cloudflare TypeScript
/// verify byte-for-byte parity with BlazeOS Rust primitives.
pub fn build_interop_kat_vectors() -> serde_json::Value {
    let a_priv: [u8; 32] =
        hex_decode("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a")
            .unwrap()
            .try_into()
            .unwrap();
    let b_priv: [u8; 32] =
        hex_decode("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb")
            .unwrap()
            .try_into()
            .unwrap();
    let a_pub = crate::crypto::x25519(&a_priv, &crate::crypto::X25519_BASEPOINT);
    let b_pub = crate::crypto::x25519(&b_priv, &crate::crypto::X25519_BASEPOINT);
    let dh = x25519_diffie_hellman(&a_priv, &b_pub).unwrap();
    let token = hex_decode("00112233445566778899aabbccddeeff").unwrap();

    let (pub_lo, pub_hi) = if a_pub <= b_pub {
        (a_pub, b_pub)
    } else {
        (b_pub, a_pub)
    };
    let mut transcript = Vec::with_capacity(64 + token.len());
    transcript.extend_from_slice(&pub_lo);
    transcript.extend_from_slice(&pub_hi);
    transcript.extend_from_slice(&token);

    let prk = hkdf_extract(&token, &dh);
    let mut pair_root_key = [0u8; 32];
    hkdf_expand(&prk, b"firebond-pair-root-v1", &mut pair_root_key);
    let sas = derive_sas_code(&pair_root_key, &transcript);

    let (mailbox_id, mailbox_secret_hex) = derive_relay_mailbox(&pair_root_key, "fb-phone-kat");
    let sender_tag = derive_sender_tag(&pair_root_key, "fb-pc-kat");
    let digest_msg = FireBondMessage::AiDigest {
        digest_id: "digest-kat-1".to_string(),
        character: "Stolas".to_string(),
        title: "Hourly Summary".to_string(),
        summary: "2 unread emails, 1 meeting at 14:00".to_string(),
        items: vec![AiDigestItem {
            source: "gmail".to_string(),
            title: "Build finished".to_string(),
            detail: "BlazeOS ISO E2E passed".to_string(),
            timestamp: "2026-12-13T10:00:00Z".to_string(),
            priority: "normal".to_string(),
        }],
        generated_at_rfc3339: "2026-12-13T10:00:00Z".to_string(),
        unread: true,
    };
    let env = seal_relay_envelope_with_nonce(
        &pair_root_key,
        "fb-pc-kat",
        "fb-phone-kat",
        &digest_msg,
        [0x2au8; 12],
        "fb-env-kat-1",
        1_765_000_000_000,
    )
    .unwrap();

    let epoch = 1_765_000_000u64 / BEACON_EPOCH_SECS;
    let beacon_nonce = [0x11u8; 16];
    let beacon_tag = beacon_tag_for_epoch(&pair_root_key, epoch, &beacon_nonce);

    let sample_text = "BlazeOS FireBond encrypted continuity stream!\n".repeat(4);
    let (lz_mode, lz_wire) = compress_chunk_adaptive(sample_text.as_bytes());

    serde_json::json!({
        "a_priv_hex": hex_encode(&a_priv),
        "a_pub_hex": hex_encode(&a_pub),
        "b_priv_hex": hex_encode(&b_priv),
        "b_pub_hex": hex_encode(&b_pub),
        "token_hex": hex_encode(&token),
        "shared_dh_hex": hex_encode(&dh),
        "pair_root_key_hex": hex_encode(&pair_root_key),
        "sas_code": sas,
        "recipient_peer_id": "fb-phone-kat",
        "sender_device_id": "fb-pc-kat",
        "mailbox_id": mailbox_id,
        "mailbox_secret_hex": mailbox_secret_hex,
        "sender_tag": sender_tag,
        "relay_envelope": env,
        "beacon_epoch": epoch,
        "beacon_nonce_hex": hex_encode(&beacon_nonce),
        "beacon_tag_hex": hex_encode(&beacon_tag),
        "lz_mode": lz_mode as u8,
        "lz_input": sample_text,
        "lz_wire_hex": hex_encode(&lz_wire),
    })
}

/// Strictly sanitizes a remote filename against path traversal (`../`, absolute paths, NULs).
pub fn sanitize_transfer_filename(raw: &str) -> String {
    let base = Path::new(raw)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("firebond-file");
    let cleaned: String = base
        .chars()
        .filter(|&c| !c.is_control() && c != '/' && c != '\\' && c != '\0')
        .collect();
    let trimmed = cleaned.trim().trim_start_matches('.');
    if trimmed.is_empty() {
        "firebond-file".to_string()
    } else {
        trimmed.chars().take(180).collect()
    }
}

pub fn hash_file_sha256(path: &Path) -> Result<(u64, [u8; 32]), String> {
    let mut f = File::open(path).map_err(|e| format!("open file failed: {e}"))?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("read file failed: {e}"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        total += n as u64;
    }
    Ok((total, h.finalize()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ResumeStateFile {
    transfer_id: String,
    file_name: String,
    total_bytes: u64,
    chunk_size: u32,
    total_chunks: u32,
    file_sha256_hex: String,
    completed_chunks: BTreeSet<u32>,
}

/// Sends a file over an authenticated `EncryptedChannel`, supporting exact-byte resume
/// if the receiver already verified part of the file before an interruption.
pub async fn send_file_resumable<S, F>(
    chan: &mut EncryptedChannel<S>,
    file_path: &Path,
    chunk_size: usize,
    mut on_progress: F,
) -> Result<String, String>
where
    S: AsyncRead + AsyncWrite + Unpin,
    F: FnMut(u32, u32, u64, u64),
{
    let eff_chunk = chunk_size.clamp(16 * 1024, MAX_CHUNK_BYTES);
    let (total_bytes, file_hash) = hash_file_sha256(file_path)?;
    let file_sha256_hex = hex_encode(&file_hash);
    let file_name = sanitize_transfer_filename(
        &file_path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "file.bin".to_string()),
    );
    let total_chunks = if total_bytes == 0 {
        0
    } else {
        ((total_bytes + (eff_chunk as u64) - 1) / (eff_chunk as u64)) as u32
    };
    let transfer_id = format!("tx-{}", &file_sha256_hex[..16]);

    chan.send_message(&FireBondMessage::TransferOffer {
        transfer_id: transfer_id.clone(),
        file_name,
        total_bytes,
        chunk_size: eff_chunk as u32,
        total_chunks,
        file_sha256_hex: file_sha256_hex.clone(),
    })
    .await?;

    let completed_set: BTreeSet<u32> = match chan.recv_message().await? {
        FireBondMessage::TransferAccept {
            transfer_id: tid,
            completed_chunks,
        } if tid == transfer_id => completed_chunks.into_iter().collect(),
        FireBondMessage::Error { message } => return Err(message),
        other => return Err(format!("Unexpected reply to TransferOffer: {:?}", other)),
    };

    let mut f = File::open(file_path).map_err(|e| format!("reopen file failed: {e}"))?;
    let mut done_chunks = completed_set.len() as u32;
    let mut sent_bytes = (done_chunks as u64 * eff_chunk as u64).min(total_bytes);
    on_progress(done_chunks, total_chunks, sent_bytes, total_bytes);

    let mut buf = vec![0u8; eff_chunk];
    for idx in 0..total_chunks {
        if completed_set.contains(&idx) {
            continue;
        }
        let offset = (idx as u64) * (eff_chunk as u64);
        f.seek(SeekFrom::Start(offset))
            .map_err(|e| format!("seek failed: {e}"))?;
        let to_read = ((total_bytes - offset).min(eff_chunk as u64)) as usize;
        f.read_exact(&mut buf[..to_read])
            .map_err(|e| format!("read chunk failed: {e}"))?;
        let c_hash = hex_encode(&sha256(&buf[..to_read]));
        chan.send_message(&FireBondMessage::TransferChunk {
            transfer_id: transfer_id.clone(),
            chunk_index: idx,
            chunk_sha256_hex: c_hash,
            data_hex: hex_encode(&buf[..to_read]),
        })
        .await?;

        match chan.recv_message().await? {
            FireBondMessage::TransferAck {
                transfer_id: tid,
                chunk_index,
            } if tid == transfer_id && chunk_index == idx => {
                done_chunks += 1;
                sent_bytes = (sent_bytes + to_read as u64).min(total_bytes);
                on_progress(done_chunks, total_chunks, sent_bytes, total_bytes);
            }
            FireBondMessage::Error { message } => return Err(message),
            other => return Err(format!("Unexpected chunk ACK: {:?}", other)),
        }
    }

    match chan.recv_message().await? {
        FireBondMessage::TransferComplete {
            transfer_id: tid,
            saved_path,
            verified_sha256_hex,
        } if tid == transfer_id && verified_sha256_hex == file_sha256_hex => Ok(saved_path),
        FireBondMessage::Error { message } => Err(message),
        other => Err(format!("Unexpected completion frame: {:?}", other)),
    }
}

fn pick_non_clobbering_dest(dest_dir: &Path, safe_name: &str) -> PathBuf {
    let primary = dest_dir.join(safe_name);
    if !primary.exists() && fs::symlink_metadata(&primary).is_err() {
        return primary;
    }
    let p = Path::new(safe_name);
    let stem = p
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("firebond-file");
    let ext = p.extension().and_then(|s| s.to_str());
    for n in 1..=9999u32 {
        let cand_name = match ext {
            Some(e) if !e.is_empty() => format!("{stem} ({n}).{e}"),
            _ => format!("{stem} ({n})"),
        };
        let cand = dest_dir.join(cand_name);
        if !cand.exists() && fs::symlink_metadata(&cand).is_err() {
            return cand;
        }
    }
    dest_dir.join(format!("{safe_name}.{}", chrono::Utc::now().timestamp_millis()))
}

fn write_state_file_0600(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut rnd = [0u8; 4];
    random_bytes(&mut rnd)?;
    let tmp = path.with_extension(format!("tmp.{}.{}", std::process::id(), hex_encode(&rnd)));
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&tmp)
        .map_err(|e| format!("open .fbstate tmp failed: {e}"))?;
    f.write_all(bytes)
        .map_err(|e| format!("write .fbstate tmp failed: {e}"))?;
    drop(f);
    fs::rename(&tmp, path).map_err(|e| format!("rename .fbstate failed: {e}"))?;
    Ok(())
}

/// Receives a file offer + chunks into `dest_dir`, verifying size caps, chunk bounds,
/// per-chunk & full-file SHA-256, `O_NOFOLLOW` `0600` temp files, and non-clobbering final save.
pub async fn receive_file_resumable<S, F>(
    chan: &mut EncryptedChannel<S>,
    dest_dir: &Path,
    offer: FireBondMessage,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    S: AsyncRead + AsyncWrite + Unpin,
    F: FnMut(u32, u32, u64, u64),
{
    let (transfer_id, raw_name, total_bytes, chunk_size, total_chunks, file_sha256_hex) =
        match offer {
            FireBondMessage::TransferOffer {
                transfer_id,
                file_name,
                total_bytes,
                chunk_size,
                total_chunks,
                file_sha256_hex,
            } => (
                transfer_id,
                file_name,
                total_bytes,
                chunk_size,
                total_chunks,
                file_sha256_hex,
            ),
            _ => return Err("Expected TransferOffer".to_string()),
        };

    if (chunk_size as usize) > MAX_CHUNK_BYTES || chunk_size == 0 {
        let msg = format!("Rejected invalid chunk_size {chunk_size}");
        let _ = chan
            .send_message(&FireBondMessage::Error {
                message: msg.clone(),
            })
            .await;
        return Err(msg);
    }
    if total_bytes > MAX_TRANSFER_BYTES {
        let msg = format!(
            "Rejected transfer exceeding MAX_TRANSFER_BYTES ({total_bytes} > {MAX_TRANSFER_BYTES})"
        );
        let _ = chan
            .send_message(&FireBondMessage::Error {
                message: msg.clone(),
            })
            .await;
        return Err(msg);
    }
    let expected_chunks_u64 = if total_bytes == 0 {
        0
    } else {
        total_bytes.div_ceil(chunk_size as u64)
    };
    if expected_chunks_u64 != total_chunks as u64 {
        let msg = format!(
            "Rejected mismatched chunk count: got {total_chunks}, expected {expected_chunks_u64}"
        );
        let _ = chan
            .send_message(&FireBondMessage::Error {
                message: msg.clone(),
            })
            .await;
        return Err(msg);
    }

    fs::create_dir_all(dest_dir).map_err(|e| format!("dest_dir mkdir failed: {e}"))?;
    let safe_name = sanitize_transfer_filename(&raw_name);
    let part_path = dest_dir.join(format!("{}.fbpart", safe_name));
    let state_path = dest_dir.join(format!("{}.fbstate.json", safe_name));

    let mut state = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&state_path)
        .ok()
        .and_then(|mut f| {
            let mut s = String::new();
            f.read_to_string(&mut s).ok()?;
            serde_json::from_str::<ResumeStateFile>(&s).ok()
        })
        .filter(|st| {
            st.transfer_id == transfer_id
                && st.file_sha256_hex == file_sha256_hex
                && st.total_bytes == total_bytes
                && st.chunk_size == chunk_size
                && st.total_chunks == total_chunks
                && st.completed_chunks.iter().all(|&c| c < total_chunks)
                && fs::symlink_metadata(&part_path)
                    .map(|m| m.file_type().is_file())
                    .unwrap_or(false)
        })
        .unwrap_or_else(|| ResumeStateFile {
            transfer_id: transfer_id.clone(),
            file_name: safe_name.clone(),
            total_bytes,
            chunk_size,
            total_chunks,
            file_sha256_hex: file_sha256_hex.clone(),
            completed_chunks: BTreeSet::new(),
        });

    let mut part_file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&part_path)
        .map_err(|e| format!("open .fbpart failed: {e}"))?;
    part_file
        .set_len(total_bytes)
        .map_err(|e| format!("preallocate .fbpart failed: {e}"))?;

    chan.send_message(&FireBondMessage::TransferAccept {
        transfer_id: transfer_id.clone(),
        completed_chunks: state.completed_chunks.iter().copied().collect(),
    })
    .await?;

    let mut recv_bytes = (state.completed_chunks.len() as u64 * chunk_size as u64).min(total_bytes);
    on_progress(
        state.completed_chunks.len() as u32,
        total_chunks,
        recv_bytes,
        total_bytes,
    );

    while (state.completed_chunks.len() as u32) < total_chunks {
        match chan.recv_message().await? {
            FireBondMessage::TransferChunk {
                transfer_id: tid,
                chunk_index,
                chunk_sha256_hex,
                data_hex,
            } if tid == transfer_id => {
                if chunk_index >= total_chunks {
                    let msg = format!("Chunk index {} out of range", chunk_index);
                    let _ = chan
                        .send_message(&FireBondMessage::Error {
                            message: msg.clone(),
                        })
                        .await;
                    return Err(msg);
                }
                let offset = (chunk_index as u64) * (chunk_size as u64);
                let expected_len = ((total_bytes - offset).min(chunk_size as u64)) as usize;
                let data = hex_decode(&data_hex)?;
                if data.len() != expected_len
                    || offset.checked_add(data.len() as u64).is_none_or(|end| end > total_bytes)
                {
                    let msg = format!(
                        "Rejected out-of-bounds chunk {} (got {} bytes, expected {})",
                        chunk_index,
                        data.len(),
                        expected_len
                    );
                    let _ = chan
                        .send_message(&FireBondMessage::Error {
                            message: msg.clone(),
                        })
                        .await;
                    return Err(msg);
                }
                let actual_hash = hex_encode(&sha256(&data));
                if !ct_eq(actual_hash.as_bytes(), chunk_sha256_hex.as_bytes()) {
                    let msg = format!("Chunk {} SHA-256 verification failed", chunk_index);
                    let _ = chan
                        .send_message(&FireBondMessage::Error {
                            message: msg.clone(),
                        })
                        .await;
                    return Err(msg);
                }
                part_file
                    .seek(SeekFrom::Start(offset))
                    .map_err(|e| format!("part seek failed: {e}"))?;
                part_file
                    .write_all(&data)
                    .map_err(|e| format!("part write failed: {e}"))?;
                part_file
                    .flush()
                    .map_err(|e| format!("part flush failed: {e}"))?;

                if state.completed_chunks.insert(chunk_index) {
                    recv_bytes = (recv_bytes + data.len() as u64).min(total_bytes);
                }
                if let Ok(st_bytes) = serde_json::to_vec(&state) {
                    let _ = write_state_file_0600(&state_path, &st_bytes);
                }

                chan.send_message(&FireBondMessage::TransferAck {
                    transfer_id: transfer_id.clone(),
                    chunk_index,
                })
                .await?;
                on_progress(
                    state.completed_chunks.len() as u32,
                    total_chunks,
                    recv_bytes,
                    total_bytes,
                );
            }
            FireBondMessage::Error { message } => return Err(message),
            other => return Err(format!("Unexpected frame during receive: {:?}", other)),
        }
    }

    part_file
        .sync_all()
        .map_err(|e| format!("part fsync failed: {e}"))?;
    drop(part_file);

    let (actual_len, actual_hash) = hash_file_sha256(&part_path)?;
    let actual_hex = hex_encode(&actual_hash);
    if actual_len != total_bytes || !ct_eq(actual_hex.as_bytes(), file_sha256_hex.as_bytes()) {
        let msg = "Final full-file SHA-256 verification failed".to_string();
        let _ = chan
            .send_message(&FireBondMessage::Error {
                message: msg.clone(),
            })
            .await;
        return Err(msg);
    }

    let mut final_path = pick_non_clobbering_dest(dest_dir, &safe_name);
    let mut installed = false;
    for _ in 0..32 {
        match fs::hard_link(&part_path, &final_path) {
            Ok(()) => {
                let _ = fs::remove_file(&part_path);
                installed = true;
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                final_path = pick_non_clobbering_dest(dest_dir, &safe_name);
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::Unsupported
                    || e.raw_os_error() == Some(libc::EXDEV)
                    || e.raw_os_error() == Some(libc::EPERM) =>
            {
                fs::rename(&part_path, &final_path)
                    .map_err(|re| format!("atomic final rename fallback failed: {re}"))?;
                installed = true;
                break;
            }
            Err(e) => return Err(format!("atomic final install failed: {e}")),
        }
    }
    if !installed {
        return Err("Could not allocate non-clobbering destination filename".to_string());
    }
    let _ = fs::remove_file(&state_path);

    chan.send_message(&FireBondMessage::TransferComplete {
        transfer_id,
        saved_path: final_path.to_string_lossy().to_string(),
        verified_sha256_hex: actual_hex,
    })
    .await?;

    Ok(final_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::{TcpListener, TcpStream};

    #[test]
    fn pairing_sas_matches_both_sides_and_rolling_beacon_hides_identity() {
        let tmp = tempfile::tempdir().unwrap();
        let p_a = tmp.path().join("a.json");
        let p_b = tmp.path().join("b.json");
        let mut store_a = TrustStore::load_or_create_at(&p_a, "BlazePC").unwrap();
        let mut store_b = TrustStore::load_or_create_at(&p_b, "Phone").unwrap();

        // Permissions must be strictly 0600
        let mode = fs::metadata(&p_a).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        // Realistic 2-device CLI round-trip: A pair-init -> B pair-accept (produces reply_uri) -> A pair-finalize
        let offer_a = create_pairing_offer(&mut store_a, "192.168.1.10:47890").unwrap();
        let uri_a = offer_a.to_uri();
        let parsed_a = PairingOffer::from_uri(&uri_a).unwrap();

        let (peer_a_on_b, sas_b, reply_from_b) =
            accept_pairing_offer(&mut store_b, &parsed_a, "192.168.1.20:47890").unwrap();
        let reply_uri = reply_from_b.to_reply_uri();
        let parsed_reply = PairingOffer::from_uri(&reply_uri).unwrap();

        let (peer_b_on_a, sas_a) = finalize_pairing_reply(&mut store_a, &parsed_reply).unwrap();
        // Replaying the same one-time reply token MUST be rejected!
        assert!(finalize_pairing_reply(&mut store_a, &parsed_reply).is_err());

        assert_eq!(sas_a, sas_b, "Both paired devices MUST display identical 6-digit SAS");
        assert_eq!(peer_a_on_b.pair_root_key_hex, peer_b_on_a.pair_root_key_hex);

        // Rolling 15-min privacy beacon matches paired store, hides device name, rejects unpaired store
        let root_key = peer_b_on_a.pair_root_key().unwrap();
        let beacon = build_rolling_beacon(&root_key, 1_765_000_000).unwrap();
        assert!(!beacon.tag_hex.contains("BlazePC"));
        assert!(match_rolling_beacon(&store_b, &beacon, 1_765_000_050).is_some());
        assert!(match_rolling_beacon(&store_b, &beacon, 1_765_000_000 + 3600).is_none());

        let store_stranger =
            TrustStore::load_or_create_at(&tmp.path().join("stranger.json"), "Stranger").unwrap();
        assert!(match_rolling_beacon(&store_stranger, &beacon, 1_765_000_050).is_none());

        // Revoked peer beacon is immediately ignored
        store_b.revoke_peer(&store_a.local_device_id);
        assert!(match_rolling_beacon(&store_b, &beacon, 1_765_000_050).is_none());
    }

    #[test]
    fn adaptive_lz_compresses_text_bypasses_random_and_blocks_path_traversal() {
        let text = "BlazeOS FireBond encrypted continuity stream!\n".repeat(400);
        let (mode, wire) = compress_chunk_adaptive(text.as_bytes());
        assert_eq!(mode, CompressionMode::LzFast);
        assert!(wire.len() < text.len() / 4);
        assert_eq!(
            decompress_chunk(mode, &wire, MAX_CHUNK_BYTES).unwrap(),
            text.as_bytes()
        );

        let mut noise = vec![0u8; 4096];
        random_bytes(&mut noise).unwrap();
        let (n_mode, n_wire) = compress_chunk_adaptive(&noise);
        assert_eq!(n_mode, CompressionMode::Raw);
        assert_eq!(n_wire, noise);

        assert_eq!(sanitize_transfer_filename("../../etc/shadow"), "shadow");
        assert_eq!(sanitize_transfer_filename(".hidden/.."), "firebond-file");
    }

    #[tokio::test]
    async fn e2e_encrypted_transfer_rejects_unpaired_and_resumes_after_mid_transfer_drop() {
        let tmp = tempfile::tempdir().unwrap();
        let mut pc_store =
            TrustStore::load_or_create_at(&tmp.path().join("pc.json"), "BlazePC").unwrap();
        let mut phone_store =
            TrustStore::load_or_create_at(&tmp.path().join("phone.json"), "MyPhone").unwrap();
        let stranger_store =
            TrustStore::load_or_create_at(&tmp.path().join("stranger.json"), "Eve").unwrap();

        // Pair PC <-> Phone using exact symmetric offer -> accept -> finalize flow
        let offer_pc = create_pairing_offer(&mut pc_store, "").unwrap();
        let (_, _, reply_phone) = accept_pairing_offer(&mut phone_store, &offer_pc, "").unwrap();
        finalize_pairing_reply(&mut pc_store, &reply_phone).unwrap();

        // 1. Unpaired device MUST be rejected at handshake
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let pc_for_unpaired = pc_store.clone();
        let srv = tokio::spawn(async move {
            let (sock, _) = listener.accept().await.unwrap();
            handshake_responder(sock, &pc_for_unpaired).await
        });
        let cli_sock = TcpStream::connect(addr).await.unwrap();
        let mut forged_stranger = stranger_store.clone();
        // Give stranger a fake key claiming to be an unknown device
        forged_stranger.peers.insert(
            pc_store.local_device_id.clone(),
            PairedPeer {
                peer_id: pc_store.local_device_id.clone(),
                display_name: "BlazePC".to_string(),
                static_pub_hex: pc_store.local_static_pub_hex.clone(),
                pair_root_key_hex: hex_encode(&[0x42u8; 32]),
                paired_at: String::new(),
                revoked: false,
                ..Default::default()
            },
        );
        assert!(handshake_initiator(cli_sock, &forged_stranger, &pc_store.local_device_id)
            .await
            .is_err());
        assert!(srv.await.unwrap().is_err());

        // 2. Mid-transfer drop & exact-byte resume over encrypted channel
        let src_file = tmp.path().join("video_clip.bin");
        let mut payload = Vec::with_capacity(96 * 1024);
        for i in 0..(96 * 1024) {
            payload.push(((i * 31 + 7) % 251) as u8);
        }
        fs::write(&src_file, &payload).unwrap();
        let dest_dir = tmp.path().join("downloads");
        fs::create_dir_all(&dest_dir).unwrap();

        // Pre-seed receiver with chunk 0..2 already verified in .fbpart + .fbstate.json
        // to prove resume skips already-verified chunks and completes cleanly!
        let (total_bytes, full_hash) = hash_file_sha256(&src_file).unwrap();
        let full_hex = hex_encode(&full_hash);
        let chunk_sz = 16 * 1024usize;
        let part_path = dest_dir.join("video_clip.bin.fbpart");
        let mut pre_part = vec![0u8; payload.len()];
        pre_part[..chunk_sz * 2].copy_from_slice(&payload[..chunk_sz * 2]);
        fs::write(&part_path, &pre_part).unwrap();
        let pre_state = ResumeStateFile {
            transfer_id: format!("tx-{}", &full_hex[..16]),
            file_name: "video_clip.bin".to_string(),
            total_bytes,
            chunk_size: chunk_sz as u32,
            total_chunks: 6,
            file_sha256_hex: full_hex.clone(),
            completed_chunks: BTreeSet::from([0u32, 1u32]),
        };
        fs::write(
            dest_dir.join("video_clip.bin.fbstate.json"),
            serde_json::to_vec(&pre_state).unwrap(),
        )
        .unwrap();

        let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr2 = listener2.local_addr().unwrap();
        let pc_s2 = pc_store.clone();
        let dest_s2 = dest_dir.clone();
        let recv_task = tokio::spawn(async move {
            let (sock, _) = listener2.accept().await.unwrap();
            let mut ch = handshake_responder(sock, &pc_s2).await.unwrap();
            let offer = ch.recv_message().await.unwrap();
            receive_file_resumable(&mut ch, &dest_s2, offer, |_, _, _, _| {}).await
        });

        let sock2 = TcpStream::connect(addr2).await.unwrap();
        let mut cli_ch =
            handshake_initiator(sock2, &phone_store, &pc_store.local_device_id)
                .await
                .unwrap();
        let mut progress_steps = 0usize;
        let saved = send_file_resumable(&mut cli_ch, &src_file, chunk_sz, |_, _, _, _| {
            progress_steps += 1;
        })
        .await
        .unwrap();
        let recv_path = recv_task.await.unwrap().unwrap();
        assert_eq!(saved, recv_path.to_string_lossy());
        // Started with 2/6 chunks already done -> only 4 chunks needed transmission (+1 initial progress callback = 5)
        assert_eq!(progress_steps, 5, "Resumed transfer must skip already-verified chunks");
        assert_eq!(fs::read(&recv_path).unwrap(), payload);
        assert!(!dest_dir.join("video_clip.bin.fbpart").exists());
        assert!(!dest_dir.join("video_clip.bin.fbstate.json").exists());

        // 3. Re-sending the same filename must NEVER silently clobber existing file in dest_dir
        let listener3 = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr3 = listener3.local_addr().unwrap();
        let pc_s3 = pc_store.clone();
        let dest_s3 = dest_dir.clone();
        let recv_task3 = tokio::spawn(async move {
            let (sock, _) = listener3.accept().await.unwrap();
            let mut ch = handshake_responder(sock, &pc_s3).await.unwrap();
            let offer = ch.recv_message().await.unwrap();
            receive_file_resumable(&mut ch, &dest_s3, offer, |_, _, _, _| {}).await
        });
        let sock3 = TcpStream::connect(addr3).await.unwrap();
        let mut cli_ch3 =
            handshake_initiator(sock3, &phone_store, &pc_store.local_device_id)
                .await
                .unwrap();
        send_file_resumable(&mut cli_ch3, &src_file, chunk_sz, |_, _, _, _| {})
            .await
            .unwrap();
        let recv_path3 = recv_task3.await.unwrap().unwrap();
        assert_ne!(recv_path3, recv_path, "Existing file must never be clobbered");
        assert!(recv_path3.to_string_lossy().contains("(1)"));
        assert_eq!(fs::read(&recv_path3).unwrap(), payload);

        // 4. Malicious mismatched chunk_count / oversized total_bytes offer MUST be rejected before disk prealloc
        let listener4 = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr4 = listener4.local_addr().unwrap();
        let pc_s4 = pc_store.clone();
        let dest_s4 = dest_dir.clone();
        let recv_task4 = tokio::spawn(async move {
            let (sock, _) = listener4.accept().await.unwrap();
            let mut ch = handshake_responder(sock, &pc_s4).await.unwrap();
            let offer = ch.recv_message().await.unwrap();
            receive_file_resumable(&mut ch, &dest_s4, offer, |_, _, _, _| {}).await
        });
        let sock4 = TcpStream::connect(addr4).await.unwrap();
        let mut cli_ch4 =
            handshake_initiator(sock4, &phone_store, &pc_store.local_device_id)
                .await
                .unwrap();
        cli_ch4
            .send_message(&FireBondMessage::TransferOffer {
                transfer_id: "tx-bad".to_string(),
                file_name: "dos.bin".to_string(),
                total_bytes: 1_000_000,
                chunk_size: 16384,
                total_chunks: 0, // Mismatched chunk count DoS attempt
                file_sha256_hex: "00".repeat(32),
            })
            .await
            .unwrap();
        assert!(recv_task4.await.unwrap().is_err());
        assert!(!dest_dir.join("dos.bin.fbpart").exists());
    }

    #[test]
    fn zero_knowledge_relay_envelope_seals_opens_and_rejects_tampering() {
        let mut root_key = [0u8; 32];
        random_bytes(&mut root_key).unwrap();
        let digest = FireBondMessage::AiDigest {
            digest_id: "digest-99".to_string(),
            character: "Stolas".to_string(),
            title: "Hourly Report".to_string(),
            summary: "1 meeting and 3 priority emails".to_string(),
            items: vec![AiDigestItem {
                source: "gmail".to_string(),
                title: "Release review".to_string(),
                detail: "Ready for merge".to_string(),
                timestamp: "2026-12-13T11:00:00Z".to_string(),
                priority: "high".to_string(),
            }],
            generated_at_rfc3339: "2026-12-13T11:00:00Z".to_string(),
            unread: true,
        };
        let env = seal_relay_envelope(&root_key, "fb-pc-1", "fb-phone-1", &digest).unwrap();
        assert!(!env.ciphertext_hex.contains("Release review"));
        assert!(!env.ciphertext_hex.contains("Stolas"));

        let opened = open_relay_envelope(&root_key, "fb-phone-1", &env).unwrap();
        match opened {
            FireBondMessage::AiDigest { digest_id, items, .. } => {
                assert_eq!(digest_id, "digest-99");
                assert_eq!(items.len(), 1);
            }
            other => panic!("Unexpected decoded message: {:?}", other),
        }

        // Wrong recipient identity must fail mailbox verification
        assert!(open_relay_envelope(&root_key, "fb-other-phone", &env).is_err());

        // Single-bit tag tamper must fail AEAD
        let mut tampered = env.clone();
        let first = if tampered.tag_hex.starts_with('0') { '1' } else { '0' };
        tampered.tag_hex = format!("{}{}", first, &tampered.tag_hex[1..]);
        assert!(open_relay_envelope(&root_key, "fb-phone-1", &tampered).is_err());

        let kat = build_interop_kat_vectors();
        assert_eq!(kat["sas_code"].as_str().unwrap().len(), 6);
        assert_eq!(kat["mailbox_id"].as_str().unwrap().len(), 32);
    }
}
