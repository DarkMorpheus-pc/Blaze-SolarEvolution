// ==============================================================================
// Blaze FireBond — Dedicated Desktop Continuity App (GTK4 + Cairo QR)
// ==============================================================================
// - Aesthetic: Blaze AI Motion + ColorOS 17 Fluid Glass synced live to
//   BlazeAppearanceConfig tokens (`studio_theme.rs`).
// - Pure-Rust ISO 18004 Byte-mode QR generator rendered crisply via Cairo.
// - Real X25519 + 6-digit SAS pairing, endpoint/revocation management, resumable
//   AEAD file transfer with live Solar Flare orbital gauge, clipboard/FireSync/
//   screen-share dispatch, Tailscale & Zero-Knowledge Relay health check, and
//   AI Digest delivery inbox. Zero stubs or fake handlers.
// ==============================================================================

use crate::studio_theme::{contrasting_fg_for_hex, parse_hex_u8};
use blaze_firebond::firesync::{FireSyncState, ScreenShareSignal};
use blaze_firebond::protocol::{
    accept_pairing_offer, choose_adaptive_chunk_size, create_pairing_offer,
    finalize_pairing_reply, handshake_initiator, send_file_resumable, trust_store_path,
    FireBondMessage, PairingOffer, TransportKind, TrustStore,
};
use blaze_firebond::relay::{
    detect_tailscale_ipv4, poll_local_relay_mailboxes, push_message_to_peer,
    resolve_peer_routes, seen_envelopes_path, DigestDeliveryLog, FireBondAppConfig, RelayClient,
};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, DrawingArea,
    DropDown, Entry, FileDialog, Label, Orientation, PolicyType, ScrolledWindow, Stack,
    StackTransitionType, StringList, Switch,
};
use solar_common::{
    resolve_edge_aurora_palette, resolve_theme_tokens, t, BlazeAppearanceConfig, SolarConfig,
};
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::Duration;
use tokio::net::TcpStream;

// ============================================================================
// Pure-Rust ISO/IEC 18004 Byte-Mode QR Code Encoder (Versions 1..=10, ECC L)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrMatrix {
    pub size: usize,
    /// Row-major `size * size` dark modules (`true` = dark, `false` = light).
    pub modules: Vec<bool>,
}

impl QrMatrix {
    #[inline]
    pub fn get(&self, r: usize, c: usize) -> bool {
        self.modules[r * self.size + c]
    }
}

// (total_codewords, ec_codewords_per_block, num_blocks_g1, data_cw_g1, num_blocks_g2, data_cw_g2)
const QR_VER_L_SPEC: [(usize, usize, usize, usize, usize, usize); 10] = [
    (26, 7, 1, 19, 0, 0),    // V1:  21x21, max 17 bytes
    (44, 10, 1, 34, 0, 0),   // V2:  25x25, max 32 bytes
    (70, 15, 1, 55, 0, 0),   // V3:  29x29, max 53 bytes
    (100, 20, 1, 80, 0, 0),  // V4:  33x33, max 78 bytes
    (134, 26, 1, 108, 0, 0), // V5:  37x37, max 106 bytes
    (172, 18, 2, 68, 0, 0),  // V6:  41x41, max 134 bytes
    (196, 20, 2, 78, 0, 0),  // V7:  45x45, max 154 bytes
    (242, 24, 2, 97, 0, 0),  // V8:  49x49, max 192 bytes
    (292, 30, 2, 116, 0, 0), // V9:  53x53, max 230 bytes
    (346, 18, 2, 68, 2, 69), // V10: 57x57, max 271 bytes
];

const ALIGNMENT_POSITIONS: [&[usize]; 10] = [
    &[],
    &[6, 18],
    &[6, 22],
    &[6, 26],
    &[6, 30],
    &[6, 34],
    &[6, 22, 38],
    &[6, 24, 42],
    &[6, 26, 46],
    &[6, 28, 50],
];

fn gf256_tables() -> ([u8; 256], [u8; 512]) {
    let mut log = [0u8; 256];
    let mut exp = [0u8; 512];
    let mut x = 1u16;
    for i in 0..255usize {
        exp[i] = x as u8;
        exp[i + 255] = x as u8;
        log[x as usize] = i as u8;
        x <<= 1;
        if x & 0x100 != 0 {
            x ^= 0x11d;
        }
    }
    (log, exp)
}

fn gf_mul(a: u8, b: u8, log: &[u8; 256], exp: &[u8; 512]) -> u8 {
    if a == 0 || b == 0 {
        0
    } else {
        exp[(log[a as usize] as usize) + (log[b as usize] as usize)]
    }
}

fn rs_generator_poly(ec_len: usize, log: &[u8; 256], exp: &[u8; 512]) -> Vec<u8> {
    let mut gen = vec![1u8];
    for i in 0..ec_len {
        let root = exp[i];
        let mut next = vec![0u8; gen.len() + 1];
        for (j, &coef) in gen.iter().enumerate() {
            next[j] ^= coef;
            next[j + 1] ^= gf_mul(coef, root, log, exp);
        }
        gen = next;
    }
    gen
}

fn rs_remainder(data: &[u8], ec_len: usize, log: &[u8; 256], exp: &[u8; 512]) -> Vec<u8> {
    let gen = rs_generator_poly(ec_len, log, exp);
    let mut buf = vec![0u8; data.len() + ec_len];
    buf[..data.len()].copy_from_slice(data);
    for i in 0..data.len() {
        let factor = buf[i];
        if factor != 0 {
            for j in 1..gen.len() {
                buf[i + j] ^= gf_mul(gen[j], factor, log, exp);
            }
        }
    }
    buf[data.len()..].to_vec()
}

fn push_bits(bits: &mut Vec<bool>, val: u32, count: usize) {
    for i in (0..count).rev() {
        bits.push(((val >> i) & 1) == 1);
    }
}

fn bch_format_bits(ec_level_bits: u32, mask_id: u32) -> u32 {
    let data = (ec_level_bits << 3) | mask_id;
    let mut rem = data << 10;
    let poly = 0x537u32;
    for shift in (0..=4).rev() {
        if ((rem >> (shift + 10)) & 1) != 0 {
            rem ^= poly << shift;
        }
    }
    ((data << 10) | rem) ^ 0x5412
}

fn place_finder(grid: &mut [i8], reserved: &mut [bool], size: usize, top: usize, left: usize) {
    for dr in -1isize..=7 {
        for dc in -1isize..=7 {
            let rr = top as isize + dr;
            let cc = left as isize + dc;
            if rr < 0 || cc < 0 || rr >= size as isize || cc >= size as isize {
                continue;
            }
            let r = rr as usize;
            let c = cc as usize;
            let dark = dr >= 0
                && dr <= 6
                && dc >= 0
                && dc <= 6
                && (dr == 0
                    || dr == 6
                    || dc == 0
                    || dc == 6
                    || (dr >= 2 && dr <= 4 && dc >= 2 && dc <= 4));
            grid[r * size + c] = if dark { 1 } else { 0 };
            reserved[r * size + c] = true;
        }
    }
}

fn place_alignment(grid: &mut [i8], reserved: &mut [bool], size: usize, cr: usize, cc: usize) {
    for dr in -2isize..=2 {
        for dc in -2isize..=2 {
            let r = (cr as isize + dr) as usize;
            let c = (cc as isize + dc) as usize;
            let dark = dr.abs() == 2 || dc.abs() == 2 || (dr == 0 && dc == 0);
            grid[r * size + c] = if dark { 1 } else { 0 };
            reserved[r * size + c] = true;
        }
    }
}

fn apply_format_info(modules: &mut [bool], size: usize, mask_id: u32) {
    // EC Level L = 01
    let fmt = bch_format_bits(0b01, mask_id);
    for i in 0..15usize {
        let dark = ((fmt >> i) & 1) == 1;
        // Horizontal near top-left
        let c = if i < 6 { i } else if i == 6 { 7 } else if i == 7 { 8 } else { size - (15 - i) };
        modules[8 * size + c] = dark;
        // Vertical near top-left & bottom-left
        let r = if i < 7 {
            size - 1 - i
        } else if i == 7 {
            8
        } else if i == 8 {
            7
        } else {
            14 - i
        };
        modules[r * size + 8] = dark;
    }
    // Dark module always at (size - 8, 8)
    modules[(size - 8) * size + 8] = true;
}

fn penalty_score(modules: &[bool], size: usize) -> usize {
    let mut score = 0usize;
    // 1. Adjacent same-color runs in rows and columns
    for r in 0..size {
        let mut run_len = 1usize;
        let mut last = modules[r * size];
        for c in 1..size {
            let cur = modules[r * size + c];
            if cur == last {
                run_len += 1;
            } else {
                if run_len >= 5 {
                    score += 3 + (run_len - 5);
                }
                run_len = 1;
                last = cur;
            }
        }
        if run_len >= 5 {
            score += 3 + (run_len - 5);
        }
    }
    for c in 0..size {
        let mut run_len = 1usize;
        let mut last = modules[c];
        for r in 1..size {
            let cur = modules[r * size + c];
            if cur == last {
                run_len += 1;
            } else {
                if run_len >= 5 {
                    score += 3 + (run_len - 5);
                }
                run_len = 1;
                last = cur;
            }
        }
        if run_len >= 5 {
            score += 3 + (run_len - 5);
        }
    }
    // 2. 2x2 same-color blocks
    for r in 0..size - 1 {
        for c in 0..size - 1 {
            let v = modules[r * size + c];
            if modules[r * size + c + 1] == v
                && modules[(r + 1) * size + c] == v
                && modules[(r + 1) * size + c + 1] == v
            {
                score += 3;
            }
        }
    }
    score
}

pub fn qr_encode_matrix(data: &[u8]) -> Result<QrMatrix, String> {
    if data.is_empty() {
        return Err("QR data cannot be empty".to_string());
    }
    let ver_idx = QR_VER_L_SPEC
        .iter()
        .enumerate()
        .position(|(i, &(_, _, g1_n, g1_d, g2_n, g2_d))| {
            let total_data_bytes = g1_n * g1_d + g2_n * g2_d;
            let char_count_bits = if i < 9 { 8 } else { 16 };
            let header_bits = 4 + char_count_bits;
            let needed_cw = (header_bits + data.len() * 8 + 7) / 8;
            needed_cw <= total_data_bytes
        })
        .unwrap_or(9);

    let version = ver_idx + 1;
    let (_, ec_per_block, g1_blocks, g1_data, g2_blocks, g2_data) = QR_VER_L_SPEC[ver_idx];
    let total_data_cw = g1_blocks * g1_data + g2_blocks * g2_data;
    let char_count_bits = if version <= 9 { 8 } else { 16 };
    let capacity_bytes = (total_data_cw * 8 - 4 - char_count_bits) / 8;
    if data.len() > capacity_bytes {
        return Err(format!(
            "QR payload too long ({} bytes > max {} bytes for V10-L)",
            data.len(),
            capacity_bytes
        ));
    }

    let mut bits = Vec::with_capacity(total_data_cw * 8);
    push_bits(&mut bits, 0b0100, 4); // Byte mode
    push_bits(&mut bits, data.len() as u32, char_count_bits);
    for &b in data {
        push_bits(&mut bits, b as u32, 8);
    }
    let max_bits = total_data_cw * 8;
    let term = (max_bits - bits.len()).min(4);
    push_bits(&mut bits, 0, term);
    while bits.len() % 8 != 0 {
        bits.push(false);
    }
    let mut data_cws = Vec::with_capacity(total_data_cw);
    for chunk in bits.chunks(8) {
        let mut byte = 0u8;
        for &bit in chunk {
            byte = (byte << 1) | u8::from(bit);
        }
        data_cws.push(byte);
    }
    let mut pad_toggle = false;
    while data_cws.len() < total_data_cw {
        data_cws.push(if pad_toggle { 0x11 } else { 0xec });
        pad_toggle = !pad_toggle;
    }

    let (log, exp) = gf256_tables();
    let mut data_blocks: Vec<Vec<u8>> = Vec::new();
    let mut ec_blocks: Vec<Vec<u8>> = Vec::new();
    let mut pos = 0usize;
    for _ in 0..g1_blocks {
        let blk = data_cws[pos..pos + g1_data].to_vec();
        pos += g1_data;
        ec_blocks.push(rs_remainder(&blk, ec_per_block, &log, &exp));
        data_blocks.push(blk);
    }
    for _ in 0..g2_blocks {
        let blk = data_cws[pos..pos + g2_data].to_vec();
        pos += g2_data;
        ec_blocks.push(rs_remainder(&blk, ec_per_block, &log, &exp));
        data_blocks.push(blk);
    }

    let max_data_blk = data_blocks.iter().map(|b| b.len()).max().unwrap_or(0);
    let mut final_cws = Vec::with_capacity(total_data_cw + (g1_blocks + g2_blocks) * ec_per_block);
    for i in 0..max_data_blk {
        for blk in &data_blocks {
            if i < blk.len() {
                final_cws.push(blk[i]);
            }
        }
    }
    for i in 0..ec_per_block {
        for blk in &ec_blocks {
            if i < blk.len() {
                final_cws.push(blk[i]);
            }
        }
    }

    let mut bitstream = Vec::with_capacity(final_cws.len() * 8 + 7);
    for &cw in &final_cws {
        push_bits(&mut bitstream, cw as u32, 8);
    }

    let size = 17 + 4 * version;
    let mut grid = vec![0i8; size * size];
    let mut reserved = vec![false; size * size];

    place_finder(&mut grid, &mut reserved, size, 0, 0);
    place_finder(&mut grid, &mut reserved, size, 0, size - 7);
    place_finder(&mut grid, &mut reserved, size, size - 7, 0);

    // Timing strips
    for i in 8..size - 8 {
        let dark = if i % 2 == 0 { 1 } else { 0 };
        if !reserved[6 * size + i] {
            grid[6 * size + i] = dark;
            reserved[6 * size + i] = true;
        }
        if !reserved[i * size + 6] {
            grid[i * size + 6] = dark;
            reserved[i * size + 6] = true;
        }
    }

    // Alignment patterns
    let ap = ALIGNMENT_POSITIONS[ver_idx];
    for &r in ap {
        for &c in ap {
            if (r < 9 && c < 9) || (r < 9 && c >= size - 9) || (r >= size - 9 && c < 9) {
                continue;
            }
            place_alignment(&mut grid, &mut reserved, size, r, c);
        }
    }

    // Reserve format & dark module areas
    for i in 0..9usize {
        reserved[8 * size + i] = true;
        reserved[i * size + 8] = true;
    }
    for i in (size - 8)..size {
        reserved[8 * size + i] = true;
        reserved[i * size + 8] = true;
    }
    reserved[(size - 8) * size + 8] = true;
    // Version info reserve (versions 7..=10)
    if version >= 7 {
        let mut ver_bits = (version as u32) << 12;
        let g = 0x1f25u32;
        for s in (0..=5).rev() {
            if ((ver_bits >> (s + 12)) & 1) != 0 {
                ver_bits ^= g << s;
            }
        }
        let vinfo = ((version as u32) << 12) | ver_bits;
        for i in 0..18usize {
            let dark = if ((vinfo >> i) & 1) == 1 { 1 } else { 0 };
            let a = i / 3;
            let b = size - 11 + (i % 3);
            grid[a * size + b] = dark;
            reserved[a * size + b] = true;
            grid[b * size + a] = dark;
            reserved[b * size + a] = true;
        }
    }

    // Place data bits zigzag right-to-left
    let mut bit_idx = 0usize;
    let mut c = (size as isize) - 1;
    let mut upward = true;
    while c > 0 {
        if c == 6 {
            c -= 1;
        }
        for step in 0..size {
            let r = if upward { size - 1 - step } else { step };
            for dc in 0..=1usize {
                let cc = (c as usize) - dc;
                if !reserved[r * size + cc] {
                    let bit = bitstream.get(bit_idx).copied().unwrap_or(false);
                    bit_idx += 1;
                    grid[r * size + cc] = if bit { 1 } else { 0 };
                }
            }
        }
        upward = !upward;
        c -= 2;
    }

    // Evaluate masks 0..=7
    let mut best_modules = vec![false; size * size];
    let mut best_score = usize::MAX;
    for mask_id in 0..8u32 {
        let mut cand = vec![false; size * size];
        for r in 0..size {
            for col in 0..size {
                let idx = r * size + col;
                let mut val = grid[idx] == 1;
                if !reserved[idx] {
                    let flip = match mask_id {
                        0 => (r + col) % 2 == 0,
                        1 => r % 2 == 0,
                        2 => col % 3 == 0,
                        3 => (r + col) % 3 == 0,
                        4 => ((r / 2) + (col / 3)) % 2 == 0,
                        5 => ((r * col) % 2) + ((r * col) % 3) == 0,
                        6 => (((r * col) % 2) + ((r * col) % 3)) % 2 == 0,
                        _ => (((r + col) % 2) + ((r * col) % 3)) % 2 == 0,
                    };
                    if flip {
                        val = !val;
                    }
                }
                cand[idx] = val;
            }
        }
        apply_format_info(&mut cand, size, mask_id);
        let sc = penalty_score(&cand, size);
        if sc < best_score {
            best_score = sc;
            best_modules = cand;
        }
    }

    Ok(QrMatrix {
        size,
        modules: best_modules,
    })
}

// ============================================================================
// Daemon Management & Live Helper Probes
// ============================================================================

fn daemon_pid_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("firebond-daemon.pid")
}

fn find_firebond_cli() -> String {
    if std::path::Path::new("/usr/bin/blaze-firebond").is_file() {
        "/usr/bin/blaze-firebond".to_string()
    } else if let Ok(cur) = std::env::current_exe() {
        let cand = cur.with_file_name("blaze-firebond");
        if cand.is_file() {
            return cand.to_string_lossy().to_string();
        }
        "blaze-firebond".to_string()
    } else {
        "blaze-firebond".to_string()
    }
}

fn is_daemon_reachable(bind_addr: &str) -> bool {
    let port = bind_addr
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok())
        .unwrap_or(47890);
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(250),
    )
    .is_ok()
}

fn read_hostname() -> String {
    fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "BlazeOS".to_string())
}

fn detect_local_lan_endpoint(bind_addr: &str) -> String {
    let port = bind_addr
        .rsplit_once(':')
        .map(|(_, p)| p)
        .unwrap_or("47890");
    if let Ok(out) = Command::new("ip")
        .args(["-4", "-o", "addr", "show", "scope", "global"])
        .output()
    {
        if out.status.success() {
            let txt = String::from_utf8_lossy(&out.stdout);
            for line in txt.lines() {
                if line.contains("tailscale") || line.contains("docker") || line.contains("virbr") {
                    continue;
                }
                let cols: Vec<&str> = line.split_whitespace().collect();
                if let Some(cidr) = cols.get(3) {
                    if let Some(ip) = cidr.split('/').next() {
                        return format!("{ip}:{port}");
                    }
                }
            }
        }
    }
    format!("127.0.0.1:{port}")
}

fn query_mpris_now_playing() -> FireSyncState {
    let out = Command::new("playerctl")
        .args(["metadata", "--format", "{{status}}||{{mpris:trackid}}||{{title}}||{{position}}"])
        .output();
    if let Ok(o) = out {
        if o.status.success() {
            let line = String::from_utf8_lossy(&o.stdout);
            let parts: Vec<&str> = line.trim().split("||").collect();
            if parts.len() >= 3 {
                let playing = parts[0].eq_ignore_ascii_case("Playing");
                let media_id = if parts[1].trim().is_empty() {
                    "mpris-active".to_string()
                } else {
                    parts[1].trim().to_string()
                };
                let title = if parts[2].trim().is_empty() {
                    "Blaze Media".to_string()
                } else {
                    parts[2].trim().to_string()
                };
                let pos_us: u64 = parts.get(3).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
                return FireSyncState {
                    session_id: "blaze-firesync".to_string(),
                    media_id,
                    title,
                    playing,
                    position_ms: pos_us / 1000,
                    playback_rate: 1.0,
                    author_peer_id: String::new(),
                    updated_at_ms: chrono::Utc::now().timestamp_millis(),
                    revision: chrono::Utc::now().timestamp_millis() as u64,
                };
            }
        }
    }
    FireSyncState {
        session_id: "blaze-firesync".to_string(),
        media_id: "desktop-media".to_string(),
        title: "BlazeOS Desktop Session".to_string(),
        playing: true,
        position_ms: 0,
        playback_rate: 1.0,
        author_peer_id: String::new(),
        updated_at_ms: chrono::Utc::now().timestamp_millis(),
        revision: chrono::Utc::now().timestamp_millis() as u64,
    }
}

fn query_focused_output_geometry() -> (u32, u32) {
    if let Ok(out) = Command::new("niri").args(["msg", "--json", "outputs"]).output() {
        if out.status.success() {
            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                if let Some(obj) = val.as_object() {
                    for (_, info) in obj {
                        let w = info["logical"]["width"].as_u64().unwrap_or(1920) as u32;
                        let h = info["logical"]["height"].as_u64().unwrap_or(1080) as u32;
                        return (w, h);
                    }
                }
            }
        }
    }
    (1920, 1080)
}

// ============================================================================
// ColorOS 17 + Blaze AI Motion Fluid Glass CSS Generator
// ============================================================================

fn build_firebond_css(app_cfg: &BlazeAppearanceConfig) -> String {
    let tk = resolve_theme_tokens(app_cfg);
    let accent = tk.accent_hex;
    let accent_fg = contrasting_fg_for_hex(&accent);
    let bg = tk.canvas_bg;
    let surface = tk.surface_bg;
    let elevated = tk.raised_bg;
    let border = tk.border_subtle;
    let fg = tk.text_primary;
    let fg_muted = tk.text_secondary;

    format!(
        r#"
window.fb-window {{
    background: {bg};
    color: {fg};
    font-family: "DM Sans", "Plus Jakarta Sans", sans-serif;
}}
.fb-header {{
    background: {surface};
    border-bottom: 1px solid {border};
    padding: 12px 18px;
}}
.fb-title {{
    font-size: 16px;
    font-weight: 700;
    color: {fg};
}}
.fb-subtitle {{
    font-size: 12px;
    color: {fg_muted};
}}
.fb-nav-pill {{
    background: transparent;
    border: 1px solid transparent;
    border-radius: 999px;
    padding: 7px 14px;
    color: {fg_muted};
    font-weight: 600;
}}
.fb-nav-pill:hover {{
    background: alpha({fg}, 0.08);
    color: {fg};
}}
.fb-nav-pill.fb-active {{
    background: alpha({accent}, 0.18);
    border-color: alpha({accent}, 0.50);
    color: {fg};
}}
.fb-glass-card {{
    background: alpha({elevated}, 0.86);
    border: 1px solid {border};
    border-radius: 18px;
    padding: 16px 18px;
}}
.fb-badge {{
    background: alpha({accent}, 0.16);
    color: {fg};
    border: 1px solid alpha({accent}, 0.35);
    border-radius: 999px;
    padding: 3px 10px;
    font-size: 11px;
    font-weight: 600;
}}
.fb-sas-box {{
    background: alpha({accent}, 0.18);
    border: 1px solid {accent};
    border-radius: 14px;
    padding: 10px 18px;
    font-family: "JetBrains Mono", monospace;
    font-size: 22px;
    font-weight: 700;
    letter-spacing: 5px;
    color: {fg};
}}
button.fb-primary {{
    background: {accent};
    color: {accent_fg};
    border-radius: 12px;
    padding: 8px 16px;
    font-weight: 700;
    border: none;
}}
button.fb-primary:hover {{
    opacity: 0.92;
}}
button.fb-secondary {{
    background: alpha({fg}, 0.08);
    color: {fg};
    border: 1px solid {border};
    border-radius: 12px;
    padding: 8px 14px;
    font-weight: 600;
}}
button.fb-danger {{
    background: alpha(#ef4444, 0.16);
    color: #f87171;
    border: 1px solid alpha(#ef4444, 0.35);
    border-radius: 12px;
    padding: 6px 12px;
    font-weight: 600;
}}
entry.fb-entry {{
    background: alpha({bg}, 0.65);
    border: 1px solid {border};
    border-radius: 11px;
    padding: 8px 12px;
    color: {fg};
}}
"#
    )
}

// ============================================================================
// GTK4 Application Window Entry Point
// ============================================================================

pub fn run_firebond_gui() {
    let app = Application::builder()
        .application_id("tr.com.blazeos.firebond")
        .build();

    app.connect_activate(|app| {
        if let Some(existing) = app.active_window() {
            existing.present();
            return;
        }
        build_firebond_window(app);
    });

    let empty: [&str; 0] = [];
    app.run_with_args(&empty);
}

fn build_firebond_window(app: &Application) {
    let solar_cfg = SolarConfig::load();
    let app_cfg = solar_cfg.appearance.clone();
    let palette = resolve_edge_aurora_palette(&solar_cfg);
    let (ar, ag, ab) = parse_hex_u8(&palette.primary);
    let (br, bg_c, bb) = parse_hex_u8(&palette.secondary);

    let css_provider = CssProvider::new();
    css_provider.load_from_string(&build_firebond_css(&app_cfg));
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &css_provider,
            gtk4::STYLE_PROVIDER_PRIORITY_USER + 12,
        );
    }

    let win = ApplicationWindow::builder()
        .application(app)
        .title("Blaze FireBond")
        .default_width(980)
        .default_height(680)
        .build();
    win.add_css_class("fb-window");

    let root = GtkBox::new(Orientation::Vertical, 0);

    // Header Bar
    let header = GtkBox::new(Orientation::Horizontal, 14);
    header.add_css_class("fb-header");

    let title_col = GtkBox::new(Orientation::Vertical, 2);
    let title_lbl = Label::new(Some("Blaze FireBond"));
    title_lbl.add_css_class("fb-title");
    title_lbl.set_halign(Align::Start);
    let sub_lbl = Label::new(Some(t(
        "Şifreli AirDrop, FireSync ve AI Rapor Köprüsü",
        "Encrypted AirDrop, FireSync & AI Digest Bridge",
    )));
    sub_lbl.add_css_class("fb-subtitle");
    sub_lbl.set_halign(Align::Start);
    title_col.append(&title_lbl);
    title_col.append(&sub_lbl);
    title_col.set_hexpand(true);
    header.append(&title_col);

    // Nav tabs
    let stack = Stack::builder()
        .transition_type(StackTransitionType::Crossfade)
        .transition_duration(180)
        .vexpand(true)
        .build();

    let tab_specs = [
        ("devices", t("Cihazlar", "Devices")),
        ("transfer", t("Aktarım & Sync", "Transfer & Sync")),
        ("relay", t("WAN & Relay", "WAN & Relay")),
        ("digests", t("AI Raporlar", "AI Digests")),
    ];
    let nav_box = GtkBox::new(Orientation::Horizontal, 6);
    let nav_btns: Rc<RefCell<Vec<(&'static str, Button)>>> = Rc::new(RefCell::new(Vec::new()));
    for (id, lbl) in tab_specs {
        let btn = Button::with_label(lbl);
        btn.add_css_class("fb-nav-pill");
        if id == "devices" {
            btn.add_css_class("fb-active");
        }
        let st = stack.clone();
        let nb = nav_btns.clone();
        btn.connect_clicked(move |_| {
            st.set_visible_child_name(id);
            for (bid, b) in nb.borrow().iter() {
                if *bid == id {
                    b.add_css_class("fb-active");
                } else {
                    b.remove_css_class("fb-active");
                }
            }
        });
        nav_box.append(&btn);
        nav_btns.borrow_mut().push((id, btn));
    }
    header.append(&nav_box);
    root.append(&header);

    // Shared reactive state
    let store_path = trust_store_path();
    let host_name = read_hostname();
    let fb_cfg_rc = Rc::new(RefCell::new(FireBondAppConfig::load()));
    let qr_matrix_rc: Rc<RefCell<Option<QrMatrix>>> = Rc::new(RefCell::new(None));
    let current_uri_rc: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
    let flare_progress_rc = Rc::new(Cell::new(0.0f64));
    let flare_active_rc = Rc::new(Cell::new(false));
    let flare_phase_rc = Rc::new(Cell::new(0.0f64));

    // Peer dropdown refresh hook (shared across Tabs 1 & 2)
    let peer_ids_rc: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let peer_dropdown = DropDown::new(Option::<StringList>::None, Option::<gtk4::Expression>::None);

    // =========================================================================
    // TAB 1: DEVICES & PAIRING
    // =========================================================================
    let devices_box = GtkBox::new(Orientation::Vertical, 14);
    devices_box.set_margin_top(18);
    devices_box.set_margin_bottom(18);
    devices_box.set_margin_start(18);
    devices_box.set_margin_end(18);

    // Status & Daemon Card
    let status_card = GtkBox::new(Orientation::Vertical, 10);
    status_card.add_css_class("fb-glass-card");
    let status_top = GtkBox::new(Orientation::Horizontal, 10);
    let init_store = TrustStore::load_or_create_at(&store_path, &host_name).ok();
    let local_id_txt = init_store
        .as_ref()
        .map(|s| format!("ID: {} ({})", s.local_device_id, s.local_display_name))
        .unwrap_or_else(|| "ID: unavailable".to_string());
    let local_id_lbl = Label::new(Some(&local_id_txt));
    local_id_lbl.add_css_class("fb-badge");
    let ts_ip = detect_tailscale_ipv4();
    let ts_lbl = Label::new(Some(&match ts_ip {
        Some(ref ip) => format!("Tailscale: {ip}"),
        None => t("Tailscale: Kapalı", "Tailscale: Off").to_string(),
    }));
    ts_lbl.add_css_class("fb-badge");
    let daemon_lbl = Label::new(Some(if is_daemon_reachable(&fb_cfg_rc.borrow().daemon_bind) {
        t("Daemon: Aktif", "Daemon: Running")
    } else {
        t("Daemon: Durdu", "Daemon: Stopped")
    }));
    daemon_lbl.add_css_class("fb-badge");
    let daemon_btn = Button::with_label(if is_daemon_reachable(&fb_cfg_rc.borrow().daemon_bind) {
        t("Durdur", "Stop")
    } else {
        t("Daemon Başlat", "Start Daemon")
    });
    daemon_btn.add_css_class("fb-secondary");
    daemon_btn.set_halign(Align::End);
    daemon_btn.set_hexpand(true);

    status_top.append(&local_id_lbl);
    status_top.append(&ts_lbl);
    status_top.append(&daemon_lbl);
    status_top.append(&daemon_btn);
    status_card.append(&status_top);
    devices_box.append(&status_card);

    {
        let fbc = fb_cfg_rc.clone();
        let dlbl = daemon_lbl.clone();
        let dbtn = daemon_btn.clone();
        daemon_btn.connect_clicked(move |_| {
            let bind = fbc.borrow().daemon_bind.clone();
            let pid_file = daemon_pid_path();
            if is_daemon_reachable(&bind) {
                if let Ok(raw_pid) = fs::read_to_string(&pid_file) {
                    if let Ok(pid) = raw_pid.trim().parse::<i32>() {
                        unsafe {
                            libc::kill(pid, libc::SIGTERM);
                        }
                    }
                }
                let _ = fs::remove_file(&pid_file);
                dlbl.set_text(t("Daemon: Durdu", "Daemon: Stopped"));
                dbtn.set_label(t("Daemon Başlat", "Start Daemon"));
            } else {
                let cli = find_firebond_cli();
                if let Ok(mut child) = Command::new(&cli)
                    .args(["daemon", "--bind", &bind])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    let pid = child.id();
                    if let Some(p) = pid_file.parent() {
                        let _ = fs::create_dir_all(p);
                    }
                    let _ = fs::write(&pid_file, pid.to_string());
                    std::thread::spawn(move || {
                        let _ = child.wait();
                    });
                    dlbl.set_text(t("Daemon: Aktif", "Daemon: Running"));
                    dbtn.set_label(t("Durdur", "Stop"));
                }
            }
        });
    }

    // Pairing Row: QR + Offer/Reply Flow
    let pair_row = GtkBox::new(Orientation::Horizontal, 14);
    pair_row.set_homogeneous(true);

    let qr_card = GtkBox::new(Orientation::Vertical, 10);
    qr_card.add_css_class("fb-glass-card");
    let qr_hdr = Label::new(Some(t("QR ile Eşleştirme", "QR Code Pairing")));
    qr_hdr.set_halign(Align::Start);
    qr_card.append(&qr_hdr);

    let qr_area = DrawingArea::builder()
        .content_width(210)
        .content_height(210)
        .halign(Align::Center)
        .build();
    {
        let qm = qr_matrix_rc.clone();
        qr_area.set_draw_func(move |_, cr, w, h| {
            let wf = w as f64;
            let hf = h as f64;
            cr.set_source_rgb(0.98, 0.98, 0.99);
            let _ = cr.paint();
            if let Some(ref mat) = *qm.borrow() {
                let quiet = 3usize;
                let total = (mat.size + quiet * 2) as f64;
                let cell = (wf.min(hf) / total).floor().max(2.0);
                let side = cell * total;
                let ox = (wf - side) * 0.5;
                let oy = (hf - side) * 0.5;
                cr.set_source_rgb(0.07, 0.08, 0.11);
                for r in 0..mat.size {
                    for c in 0..mat.size {
                        if mat.get(r, c) {
                            cr.rectangle(
                                ox + (c + quiet) as f64 * cell,
                                oy + (r + quiet) as f64 * cell,
                                cell,
                                cell,
                            );
                        }
                    }
                }
                let _ = cr.fill();
            } else {
                cr.set_source_rgb(0.35, 0.38, 0.44);
                cr.set_font_size(12.0);
                cr.move_to(26.0, hf * 0.5);
                let _ = cr.show_text("FireBond QR");
            }
        });
    }
    qr_card.append(&qr_area);

    let qr_btn_row = GtkBox::new(Orientation::Horizontal, 8);
    let gen_qr_btn = Button::with_label(t("QR Kod Üret", "Generate Pairing QR"));
    gen_qr_btn.add_css_class("fb-primary");
    let copy_uri_btn = Button::with_label(t("URI Kopyala", "Copy URI"));
    copy_uri_btn.add_css_class("fb-secondary");
    qr_btn_row.append(&gen_qr_btn);
    qr_btn_row.append(&copy_uri_btn);
    qr_card.append(&qr_btn_row);

    let uri_preview_lbl = Label::new(Some(""));
    uri_preview_lbl.add_css_class("fb-subtitle");
    uri_preview_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
    uri_preview_lbl.set_max_width_chars(38);
    qr_card.append(&uri_preview_lbl);
    pair_row.append(&qr_card);

    // Right Pairing Card: Finalize Reply or Accept Offer + 6-digit SAS display
    let sas_card = GtkBox::new(Orientation::Vertical, 10);
    sas_card.add_css_class("fb-glass-card");
    let sas_hdr = Label::new(Some(t(
        "Eşleştirme Onayı & 6 Haneli SAS",
        "Pairing Verification & 6-Digit SAS",
    )));
    sas_hdr.set_halign(Align::Start);
    sas_card.append(&sas_hdr);

    let uri_input = Entry::builder()
        .placeholder_text("firebond://pair?... veya firebond://pair-reply?...")
        .build();
    uri_input.add_css_class("fb-entry");
    sas_card.append(&uri_input);

    let action_row = GtkBox::new(Orientation::Horizontal, 8);
    let finalize_btn = Button::with_label(t("Yanıtı Tamamla", "Finalize Reply"));
    finalize_btn.add_css_class("fb-primary");
    let accept_btn = Button::with_label(t("Teklifi Kabul Et", "Accept Offer"));
    accept_btn.add_css_class("fb-secondary");
    action_row.append(&finalize_btn);
    action_row.append(&accept_btn);
    sas_card.append(&action_row);

    let sas_code_lbl = Label::new(Some("------"));
    sas_code_lbl.add_css_class("fb-sas-box");
    sas_code_lbl.set_halign(Align::Center);
    sas_card.append(&sas_code_lbl);

    let pair_feedback_lbl = Label::new(Some(t(
        "İki cihaz aynı 6 haneli SAS kodunu gösterdiğinde eşleşme doğrulanır.",
        "Confirm both devices show the identical 6-digit SAS code.",
    )));
    pair_feedback_lbl.add_css_class("fb-subtitle");
    pair_feedback_lbl.set_wrap(true);
    sas_card.append(&pair_feedback_lbl);
    pair_row.append(&sas_card);
    devices_box.append(&pair_row);

    // Paired Devices List Container
    let peers_hdr = Label::new(Some(t("Eşleştirilmiş Cihazlar", "Paired Devices")));
    peers_hdr.set_halign(Align::Start);
    devices_box.append(&peers_hdr);
    let peers_list_box = GtkBox::new(Orientation::Vertical, 8);
    devices_box.append(&peers_list_box);

    let devices_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vexpand(true)
        .child(&devices_box)
        .build();
    stack.add_named(&devices_scroll, Some("devices"));

    // Helper to rebuild paired devices list and update dropdown
    let rebuild_peers_ui: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    {
        let sp = store_path.clone();
        let hn = host_name.clone();
        let fbc = fb_cfg_rc.clone();
        let lbox = peers_list_box.clone();
        let pids = peer_ids_rc.clone();
        let pdd = peer_dropdown.clone();
        let rcb = rebuild_peers_ui.clone();
        let fn_ptr: Rc<dyn Fn()> = Rc::new(move || {
            while let Some(ch) = lbox.first_child() {
                lbox.remove(&ch);
            }
            pids.borrow_mut().clear();
            let store = match TrustStore::load_or_create_at(&sp, &hn) {
                Ok(s) => s,
                Err(_) => return,
            };
            let cfg_snap = fbc.borrow().clone();
            let active: Vec<_> = store.peers.values().filter(|p| !p.revoked).cloned().collect();
            let mut dd_labels: Vec<String> = Vec::new();
            if active.is_empty() {
                let empty = Label::new(Some(t(
                    "Henüz eşleştirilmiş cihaz yok. Yukarıdan QR kod üretip telefonunuzla tarayın.",
                    "No paired devices yet. Generate a QR code above and scan it with your phone.",
                )));
                empty.add_css_class("fb-subtitle");
                empty.set_halign(Align::Start);
                lbox.append(&empty);
            } else {
                for peer in active {
                    pids.borrow_mut().push(peer.peer_id.clone());
                    dd_labels.push(format!("{} ({})", peer.display_name, peer.peer_id));

                    let card = GtkBox::new(Orientation::Vertical, 8);
                    card.add_css_class("fb-glass-card");

                    let top = GtkBox::new(Orientation::Horizontal, 8);
                    let name_lbl =
                        Label::new(Some(&format!("{}  ·  {}", peer.display_name, peer.peer_id)));
                    name_lbl.set_hexpand(true);
                    name_lbl.set_halign(Align::Start);
                    top.append(&name_lbl);

                    let routes = resolve_peer_routes(&peer, &cfg_snap);
                    let route_str = routes
                        .first()
                        .map(|r| r.label())
                        .unwrap_or("Unrouted");
                    let rbadge = Label::new(Some(route_str));
                    rbadge.add_css_class("fb-badge");
                    top.append(&rbadge);

                    let revoke_btn = Button::with_label(t("Erişimi İptal Et", "Revoke"));
                    revoke_btn.add_css_class("fb-danger");
                    {
                        let sp_r = sp.clone();
                        let hn_r = hn.clone();
                        let pid = peer.peer_id.clone();
                        let rcb_r = rcb.clone();
                        revoke_btn.connect_clicked(move |_| {
                            if let Ok(mut st) = TrustStore::load_or_create_at(&sp_r, &hn_r) {
                                if st.revoke_peer(&pid) {
                                    let _ = st.save_at(&sp_r);
                                }
                            }
                            if let Some(ref f) = *rcb_r.borrow() {
                                f();
                            }
                        });
                    }
                    top.append(&revoke_btn);
                    card.append(&top);

                    // Editable LAN / Tailscale endpoints row
                    let ep_row = GtkBox::new(Orientation::Horizontal, 8);
                    let lan_entry = Entry::builder()
                        .placeholder_text("LAN IP:47890")
                        .text(&peer.last_endpoint)
                        .hexpand(true)
                        .build();
                    lan_entry.add_css_class("fb-entry");
                    let ts_entry = Entry::builder()
                        .placeholder_text("Tailscale 100.x:47890")
                        .text(&peer.tailscale_endpoint)
                        .hexpand(true)
                        .build();
                    ts_entry.add_css_class("fb-entry");
                    let save_ep_btn = Button::with_label(t("Kaydet", "Save"));
                    save_ep_btn.add_css_class("fb-secondary");
                    {
                        let sp_e = sp.clone();
                        let hn_e = hn.clone();
                        let pid = peer.peer_id.clone();
                        let le = lan_entry.clone();
                        let te = ts_entry.clone();
                        let rcb_e = rcb.clone();
                        save_ep_btn.connect_clicked(move |_| {
                            if let Ok(mut st) = TrustStore::load_or_create_at(&sp_e, &hn_e) {
                                if let Some(p) = st.peers.get_mut(&pid) {
                                    p.last_endpoint = le.text().trim().to_string();
                                    p.tailscale_endpoint = te.text().trim().to_string();
                                }
                                let _ = st.save_at(&sp_e);
                            }
                            if let Some(ref f) = *rcb_e.borrow() {
                                f();
                            }
                        });
                    }
                    ep_row.append(&lan_entry);
                    ep_row.append(&ts_entry);
                    ep_row.append(&save_ep_btn);
                    card.append(&ep_row);

                    lbox.append(&card);
                }
            }
            let str_refs: Vec<&str> = dd_labels.iter().map(|s| s.as_str()).collect();
            pdd.set_model(Some(&StringList::new(&str_refs)));
        });
        *rebuild_peers_ui.borrow_mut() = Some(fn_ptr.clone());
        fn_ptr();
    }

    // Wire QR & SAS pairing buttons
    {
        let sp = store_path.clone();
        let hn = host_name.clone();
        let fbc = fb_cfg_rc.clone();
        let qm = qr_matrix_rc.clone();
        let cur_uri = current_uri_rc.clone();
        let qa = qr_area.clone();
        let ulbl = uri_preview_lbl.clone();
        let flbl = pair_feedback_lbl.clone();
        gen_qr_btn.connect_clicked(move |_| {
            let bind = fbc.borrow().daemon_bind.clone();
            let addr_hint = detect_local_lan_endpoint(&bind);
            match TrustStore::load_or_create_at(&sp, &hn)
                .and_then(|mut st| create_pairing_offer(&mut st, &addr_hint).map(|o| (st, o)))
                .and_then(|(st, o)| st.save_at(&sp).map(|()| o))
            {
                Ok(offer) => {
                    let uri = offer.to_uri();
                    *cur_uri.borrow_mut() = uri.clone();
                    ulbl.set_text(&uri);
                    match qr_encode_matrix(uri.as_bytes()) {
                        Ok(mat) => {
                            *qm.borrow_mut() = Some(mat);
                            qa.queue_draw();
                            flbl.set_text(t(
                                "QR kodu telefonunuzdaki FireBond uygulamasından taratın ve dönen pair-reply URI'sini sağa yapıştırın.",
                                "Scan this QR in FireBond Android and paste the pair-reply URI on the right.",
                            ));
                        }
                        Err(e) => flbl.set_text(&format!("QR error: {e}")),
                    }
                }
                Err(e) => flbl.set_text(&format!("Offer error: {e}")),
            }
        });
    }
    {
        let cur_uri = current_uri_rc.clone();
        let flbl = pair_feedback_lbl.clone();
        copy_uri_btn.connect_clicked(move |btn| {
            let uri = cur_uri.borrow().clone();
            if uri.is_empty() {
                return;
            }
            btn.display().clipboard().set_text(&uri);
            let _ = Command::new("wl-copy").arg("--").arg(&uri).status();
            flbl.set_text(t("Eşleştirme URI'si panoya kopyalandı.", "Pairing URI copied to clipboard."));
        });
    }
    {
        let sp = store_path.clone();
        let hn = host_name.clone();
        let uin = uri_input.clone();
        let sas_l = sas_code_lbl.clone();
        let flbl = pair_feedback_lbl.clone();
        let rcb = rebuild_peers_ui.clone();
        finalize_btn.connect_clicked(move |_| {
            let raw = uin.text().trim().to_string();
            let res = PairingOffer::from_uri(&raw).and_then(|reply| {
                let mut st = TrustStore::load_or_create_at(&sp, &hn)?;
                let (peer, sas) = finalize_pairing_reply(&mut st, &reply)?;
                st.save_at(&sp)?;
                Ok((peer, sas))
            });
            match res {
                Ok((peer, sas)) => {
                    sas_l.set_text(&sas);
                    flbl.set_text(&format!(
                        "{}: {}",
                        t("Eşleşti ve doğrulandı", "Paired and verified"),
                        peer.display_name
                    ));
                    uin.set_text("");
                    if let Some(ref f) = *rcb.borrow() {
                        f();
                    }
                }
                Err(e) => flbl.set_text(&format!("Error: {e}")),
            }
        });
    }
    {
        let sp = store_path.clone();
        let hn = host_name.clone();
        let fbc = fb_cfg_rc.clone();
        let uin = uri_input.clone();
        let sas_l = sas_code_lbl.clone();
        let flbl = pair_feedback_lbl.clone();
        let qm = qr_matrix_rc.clone();
        let qa = qr_area.clone();
        let cur_uri = current_uri_rc.clone();
        let ulbl = uri_preview_lbl.clone();
        let rcb = rebuild_peers_ui.clone();
        accept_btn.connect_clicked(move |_| {
            let raw = uin.text().trim().to_string();
            let addr_hint = detect_local_lan_endpoint(&fbc.borrow().daemon_bind);
            let res = PairingOffer::from_uri(&raw).and_then(|offer| {
                let mut st = TrustStore::load_or_create_at(&sp, &hn)?;
                let (peer, sas, reply) = accept_pairing_offer(&mut st, &offer, &addr_hint)?;
                st.save_at(&sp)?;
                Ok((peer, sas, reply))
            });
            match res {
                Ok((peer, sas, reply)) => {
                    sas_l.set_text(&sas);
                    let r_uri = reply.to_reply_uri();
                    *cur_uri.borrow_mut() = r_uri.clone();
                    ulbl.set_text(&r_uri);
                    if let Ok(mat) = qr_encode_matrix(r_uri.as_bytes()) {
                        *qm.borrow_mut() = Some(mat);
                        qa.queue_draw();
                    }
                    flbl.set_text(&format!(
                        "{} ({}) — reply URI QR & kopyalama için hazır.",
                        peer.display_name, sas
                    ));
                    if let Some(ref f) = *rcb.borrow() {
                        f();
                    }
                }
                Err(e) => flbl.set_text(&format!("Error: {e}")),
            }
        });
    }

    // =========================================================================
    // TAB 2: TRANSFER & CONTINUITY (Solar Flare + File + Clipboard + FireSync + Screen)
    // =========================================================================
    let transfer_box = GtkBox::new(Orientation::Vertical, 14);
    transfer_box.set_margin_top(18);
    transfer_box.set_margin_bottom(18);
    transfer_box.set_margin_start(18);
    transfer_box.set_margin_end(18);

    let target_card = GtkBox::new(Orientation::Horizontal, 12);
    target_card.add_css_class("fb-glass-card");
    let target_lbl = Label::new(Some(t("Hedef Cihaz:", "Target Device:")));
    peer_dropdown.set_hexpand(true);
    target_card.append(&target_lbl);
    target_card.append(&peer_dropdown);
    transfer_box.append(&target_card);

    // Solar Flare Gauge + File Picker Card
    let flare_card = GtkBox::new(Orientation::Horizontal, 18);
    flare_card.add_css_class("fb-glass-card");

    let flare_area = DrawingArea::builder()
        .content_width(140)
        .content_height(140)
        .build();
    {
        let fp = flare_progress_rc.clone();
        let fa = flare_active_rc.clone();
        let ph = flare_phase_rc.clone();
        flare_area.set_draw_func(move |_, cr, w, h| {
            let cx = w as f64 * 0.5;
            let cy = h as f64 * 0.5;
            let rad = cx.min(cy) - 14.0;
            let progress = fp.get().clamp(0.0, 1.0);
            let angle_shift = ph.get();

            cr.set_line_width(7.0);
            cr.set_source_rgba(
                ar as f64 / 255.0,
                ag as f64 / 255.0,
                ab as f64 / 255.0,
                0.18,
            );
            cr.arc(cx, cy, rad, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();

            let sweep = if progress > 0.001 {
                progress * std::f64::consts::TAU
            } else if fa.get() {
                1.4
            } else {
                0.35
            };
            cr.set_line_cap(gtk4::cairo::LineCap::Round);
            cr.set_source_rgba(
                br as f64 / 255.0,
                bg_c as f64 / 255.0,
                bb as f64 / 255.0,
                if fa.get() { 0.95 } else { 0.72 },
            );
            cr.arc(
                cx,
                cy,
                rad,
                -std::f64::consts::FRAC_PI_2 + angle_shift,
                -std::f64::consts::FRAC_PI_2 + angle_shift + sweep,
            );
            let _ = cr.stroke();

            cr.set_source_rgba(1.0, 1.0, 1.0, 0.92);
            cr.set_font_size(14.0);
            let txt = if progress > 0.001 {
                format!("{:.0}%", progress * 100.0)
            } else {
                "AEAD".to_string()
            };
            cr.move_to(cx - 18.0, cy + 5.0);
            let _ = cr.show_text(&txt);
        });
    }
    flare_card.append(&flare_area);

    let tx_col = GtkBox::new(Orientation::Vertical, 10);
    tx_col.set_hexpand(true);
    let tx_hdr = Label::new(Some(t(
        "Solar Flare Şifreli Dosya Aktarımı",
        "Solar Flare Encrypted File Transfer",
    )));
    tx_hdr.set_halign(Align::Start);
    let tx_status_lbl = Label::new(Some(t(
        "ChaCha20-Poly1305 AEAD · Kesintiden devam eden parçalı aktarım",
        "ChaCha20-Poly1305 AEAD · SHA-256 verified resumable chunks",
    )));
    tx_status_lbl.add_css_class("fb-subtitle");
    tx_status_lbl.set_halign(Align::Start);
    tx_status_lbl.set_wrap(true);
    let send_file_btn = Button::with_label(t("Dosya Seç ve Gönder...", "Choose & Send File..."));
    send_file_btn.add_css_class("fb-primary");
    send_file_btn.set_halign(Align::Start);

    tx_col.append(&tx_hdr);
    tx_col.append(&tx_status_lbl);
    tx_col.append(&send_file_btn);
    flare_card.append(&tx_col);
    transfer_box.append(&flare_card);

    // Animation tick for Solar Flare ring
    {
        let fa_area = flare_area.clone();
        let fa_flag = flare_active_rc.clone();
        let fa_phase = flare_phase_rc.clone();
        glib::timeout_add_local(Duration::from_millis(60), move || {
            if fa_flag.get() {
                fa_phase.set((fa_phase.get() + 0.14) % std::f64::consts::TAU);
                fa_area.queue_draw();
            }
            glib::ControlFlow::Continue
        });
    }

    // Wire Send File Button via gtk4::FileDialog
    {
        let win_c = win.clone();
        let pdd = peer_dropdown.clone();
        let pids = peer_ids_rc.clone();
        let sp = store_path.clone();
        let hn = host_name.clone();
        let fbc = fb_cfg_rc.clone();
        let tsl = tx_status_lbl.clone();
        let fp = flare_progress_rc.clone();
        let fa = flare_active_rc.clone();
        let farea = flare_area.clone();
        send_file_btn.connect_clicked(move |_| {
            let idx = pdd.selected() as usize;
            let Some(peer_id) = pids.borrow().get(idx).cloned() else {
                tsl.set_text(t("Önce bir hedef cihaz eşleştirin.", "Pair a target device first."));
                return;
            };
            let dialog = FileDialog::builder()
                .title(t("FireBond ile Gönderilecek Dosya", "Select File for FireBond"))
                .build();
            let sp_d = sp.clone();
            let hn_d = hn.clone();
            let fbc_d = fbc.clone();
            let tsl_d = tsl.clone();
            let fp_d = fp.clone();
            let fa_d = fa.clone();
            let farea_d = farea.clone();
            dialog.open(Some(&win_c), gtk4::gio::Cancellable::NONE, move |res| {
                let Ok(file) = res else {
                    return;
                };
                let Some(path) = file.path() else {
                    return;
                };
                let store = match TrustStore::load_or_create_at(&sp_d, &hn_d) {
                    Ok(s) => s,
                    Err(e) => {
                        tsl_d.set_text(&e);
                        return;
                    }
                };
                let Some(peer) = store.active_peer(&peer_id).cloned() else {
                    tsl_d.set_text(t("Seçili cihaz aktif değil.", "Selected peer unavailable."));
                    return;
                };
                let cfg_snap = fbc_d.borrow().clone();
                let routes = resolve_peer_routes(&peer, &cfg_snap);
                let addr_opt = routes.into_iter().find_map(|r| match r {
                    blaze_firebond::relay::PeerRoute::DirectLan(a)
                    | blaze_firebond::relay::PeerRoute::TailscaleP2P(a) => Some(a),
                    _ => None,
                });
                let Some(addr) = addr_opt else {
                    tsl_d.set_text(t(
                        "Toplu dosya aktarımı için cihazın LAN veya Tailscale IP adresi gerekir.",
                        "Bulk file transfer requires a LAN or Tailscale IP endpoint on the peer.",
                    ));
                    return;
                };
                fa_d.set(true);
                fp_d.set(0.02);
                farea_d.queue_draw();
                tsl_d.set_text(&format!("{} -> {}", path.display(), addr));

                let (tx_chan, rx_chan) = async_channel::unbounded::<(f64, String, bool)>();
                std::thread::spawn(move || {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build();
                    let tx_prog = tx_chan.clone();
                    let result: Result<String, String> = match rt {
                        Ok(r) => r.block_on(async move {
                            let sock = TcpStream::connect(&addr)
                                .await
                                .map_err(|e| format!("Connect {addr}: {e}"))?;
                            let mut chan = handshake_initiator(sock, &store, &peer.peer_id).await?;
                            let chunk_sz =
                                choose_adaptive_chunk_size(0, TransportKind::WifiLanDirect);
                            send_file_resumable(&mut chan, &path, chunk_sz, |done, tot, b, tb| {
                                let pct = if tb > 0 { b as f64 / tb as f64 } else { 1.0 };
                                let _ = tx_prog.send_blocking((
                                    pct,
                                    format!("Parça {done}/{tot} ({:.1}%)", pct * 100.0),
                                    false,
                                ));
                            })
                            .await
                        }),
                        Err(e) => Err(e.to_string()),
                    };
                    match result {
                        Ok(saved) => {
                            let _ = tx_chan
                                .send_blocking((1.0, format!("Tamamlandı: {saved}"), true));
                        }
                        Err(e) => {
                            let _ = tx_chan.send_blocking((0.0, format!("Hata: {e}"), true));
                        }
                    }
                });

                let tsl_u = tsl_d.clone();
                let fp_u = fp_d.clone();
                let fa_u = fa_d.clone();
                let farea_u = farea_d.clone();
                glib::MainContext::default().spawn_local(async move {
                    while let Ok((pct, msg, done)) = rx_chan.recv().await {
                        fp_u.set(pct);
                        tsl_u.set_text(&msg);
                        farea_u.queue_draw();
                        if done {
                            fa_u.set(false);
                            break;
                        }
                    }
                });
            });
        });
    }

    // Clipboard + FireSync + Screen Share Card
    let cont_card = GtkBox::new(Orientation::Vertical, 10);
    cont_card.add_css_class("fb-glass-card");
    let cont_hdr = Label::new(Some(t(
        "Pano, FireSync Medya & Ekran Paylaşımı",
        "Clipboard, FireSync Media & Screen Share",
    )));
    cont_hdr.set_halign(Align::Start);
    cont_card.append(&cont_hdr);

    let clip_entry = Entry::builder()
        .placeholder_text(t(
            "Gönderilecek metin (boş bırakılırsa Wayland panosu okunur)...",
            "Text to push (leave blank to read Wayland clipboard)...",
        ))
        .build();
    clip_entry.add_css_class("fb-entry");
    cont_card.append(&clip_entry);

    let cont_btns = GtkBox::new(Orientation::Horizontal, 8);
    let push_clip_btn = Button::with_label(t("Panoyu Gönder", "Push Clipboard"));
    push_clip_btn.add_css_class("fb-secondary");
    let sync_media_btn = Button::with_label(t("Medyayı Senkronize Et", "Sync Now Playing"));
    sync_media_btn.add_css_class("fb-secondary");
    let screen_sig_btn = Button::with_label(t("Ekran Paylaşımı Başlat", "Start Screen Share"));
    screen_sig_btn.add_css_class("fb-secondary");
    cont_btns.append(&push_clip_btn);
    cont_btns.append(&sync_media_btn);
    cont_btns.append(&screen_sig_btn);
    cont_card.append(&cont_btns);

    let cont_status_lbl = Label::new(Some(""));
    cont_status_lbl.add_css_class("fb-subtitle");
    cont_status_lbl.set_halign(Align::Start);
    cont_status_lbl.set_wrap(true);
    cont_card.append(&cont_status_lbl);
    transfer_box.append(&cont_card);

    let dispatch_msg_to_selected = {
        let pdd = peer_dropdown.clone();
        let pids = peer_ids_rc.clone();
        let sp = store_path.clone();
        let hn = host_name.clone();
        let fbc = fb_cfg_rc.clone();
        let csl = cont_status_lbl.clone();
        Rc::new(move |msg: FireBondMessage| {
            let idx = pdd.selected() as usize;
            let Some(peer_id) = pids.borrow().get(idx).cloned() else {
                csl.set_text(t("Önce bir hedef cihaz seçin.", "Select a paired device first."));
                return;
            };
            let store = match TrustStore::load_or_create_at(&sp, &hn) {
                Ok(s) => s,
                Err(e) => {
                    csl.set_text(&e);
                    return;
                }
            };
            let Some(peer) = store.active_peer(&peer_id).cloned() else {
                return;
            };
            let cfg_snap = fbc.borrow().clone();
            let (tx_c, rx_c) = async_channel::bounded::<String>(1);
            std::thread::spawn(move || {
                let res = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map(|rt| rt.block_on(push_message_to_peer(&store, &peer, &msg, &cfg_snap)));
                let line = match res {
                    Ok(out) if out.delivered => format!("[{}] {}", out.route, out.detail),
                    Ok(out) => format!("Başarısız: {}", out.detail),
                    Err(e) => format!("Hata: {e}"),
                };
                let _ = tx_c.send_blocking(line);
            });
            let csl_u = csl.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(line) = rx_c.recv().await {
                    csl_u.set_text(&line);
                }
            });
        })
    };

    {
        let disp = dispatch_msg_to_selected.clone();
        let ce = clip_entry.clone();
        push_clip_btn.connect_clicked(move |_| {
            let mut text = ce.text().to_string();
            if text.trim().is_empty() {
                if let Ok(o) = Command::new("wl-paste").arg("--no-newline").output() {
                    if o.status.success() {
                        text = String::from_utf8_lossy(&o.stdout).to_string();
                    }
                }
            }
            if text.trim().is_empty() {
                return;
            }
            disp(FireBondMessage::ClipboardPush {
                mime: "text/plain".to_string(),
                text,
            });
        });
    }
    {
        let disp = dispatch_msg_to_selected.clone();
        let sp = store_path.clone();
        let hn = host_name.clone();
        sync_media_btn.connect_clicked(move |_| {
            let mut state = query_mpris_now_playing();
            if let Ok(st) = TrustStore::load_or_create_at(&sp, &hn) {
                state.author_peer_id = st.local_device_id;
            }
            disp(FireBondMessage::FireSyncUpdate(state));
        });
    }
    {
        let disp = dispatch_msg_to_selected.clone();
        let screen_active = Rc::new(Cell::new(false));
        screen_sig_btn.connect_clicked(move |btn| {
            let was = screen_active.get();
            screen_active.set(!was);
            if !was {
                let (w, h) = query_focused_output_geometry();
                btn.set_label(t("Ekran Paylaşımını Durdur", "Stop Screen Share"));
                disp(FireBondMessage::ScreenSignal(ScreenShareSignal::Offer {
                    stream_id: "niri-primary".to_string(),
                    sdp: format!("pipewire://wayland-display/blazeos-{}x{}", w, h),
                    width: w,
                    height: h,
                    fps: 60,
                    codec: "h264".to_string(),
                }));
            } else {
                btn.set_label(t("Ekran Paylaşımı Başlat", "Start Screen Share"));
                disp(FireBondMessage::ScreenSignal(ScreenShareSignal::Stop {
                    stream_id: "niri-primary".to_string(),
                    reason: "User stopped FireBond screen share".to_string(),
                }));
            }
        });
    }

    let transfer_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vexpand(true)
        .child(&transfer_box)
        .build();
    stack.add_named(&transfer_scroll, Some("transfer"));

    // =========================================================================
    // TAB 3: WAN & RELAY SETTINGS
    // =========================================================================
    let relay_box = GtkBox::new(Orientation::Vertical, 14);
    relay_box.set_margin_top(18);
    relay_box.set_margin_bottom(18);
    relay_box.set_margin_start(18);
    relay_box.set_margin_end(18);

    let relay_card = GtkBox::new(Orientation::Vertical, 12);
    relay_card.add_css_class("fb-glass-card");
    let relay_hdr = Label::new(Some(t(
        "Zero-Knowledge Cloudflare Relay & Tailscale P2P",
        "Zero-Knowledge Cloudflare Relay & Tailscale P2P",
    )));
    relay_hdr.set_halign(Align::Start);
    relay_card.append(&relay_hdr);

    let relay_desc = Label::new(Some(t(
        "Relay sunucusu yalnızca opak posta kutusu kimliğini ve ChaCha20-Poly1305 şifreli yükü görür; anahtarlar asla cihazınızdan çıkmaz.",
        "The relay server sees only opaque mailbox IDs and ChaCha20-Poly1305 ciphertext; keys never leave your devices.",
    )));
    relay_desc.add_css_class("fb-subtitle");
    relay_desc.set_halign(Align::Start);
    relay_desc.set_wrap(true);
    relay_card.append(&relay_desc);

    let relay_url_entry = Entry::builder()
        .placeholder_text("https://firebond-relay.workers.dev")
        .text(&fb_cfg_rc.borrow().relay_url)
        .build();
    relay_url_entry.add_css_class("fb-entry");
    relay_card.append(&relay_url_entry);

    let bind_entry = Entry::builder()
        .placeholder_text("0.0.0.0:47890")
        .text(&fb_cfg_rc.borrow().daemon_bind)
        .build();
    bind_entry.add_css_class("fb-entry");
    relay_card.append(&bind_entry);

    let ts_row = GtkBox::new(Orientation::Horizontal, 10);
    let ts_switch_lbl = Label::new(Some(t(
        "Tailscale / WireGuard P2P doğrudan tünelini tercih et",
        "Prefer Tailscale / WireGuard P2P direct tunnel",
    )));
    ts_switch_lbl.set_hexpand(true);
    ts_switch_lbl.set_halign(Align::Start);
    let ts_switch = Switch::builder()
        .active(fb_cfg_rc.borrow().prefer_tailscale_p2p)
        .build();
    ts_row.append(&ts_switch_lbl);
    ts_row.append(&ts_switch);
    relay_card.append(&ts_row);

    let relay_btns = GtkBox::new(Orientation::Horizontal, 10);
    let save_relay_btn = Button::with_label(t("Ayarları Kaydet", "Save Relay Settings"));
    save_relay_btn.add_css_class("fb-primary");
    let test_relay_btn = Button::with_label(t("Bağlantıyı Test Et", "Test Relay Health"));
    test_relay_btn.add_css_class("fb-secondary");
    relay_btns.append(&save_relay_btn);
    relay_btns.append(&test_relay_btn);
    relay_card.append(&relay_btns);

    let relay_status_lbl = Label::new(Some(""));
    relay_status_lbl.add_css_class("fb-subtitle");
    relay_status_lbl.set_halign(Align::Start);
    relay_status_lbl.set_wrap(true);
    relay_card.append(&relay_status_lbl);
    relay_box.append(&relay_card);

    {
        let fbc = fb_cfg_rc.clone();
        let rue = relay_url_entry.clone();
        let bde = bind_entry.clone();
        let tsw = ts_switch.clone();
        let rsl = relay_status_lbl.clone();
        save_relay_btn.connect_clicked(move |_| {
            let mut cfg = fbc.borrow().clone();
            cfg.relay_url = rue.text().trim().to_string();
            cfg.daemon_bind = bde.text().trim().to_string();
            cfg.prefer_tailscale_p2p = tsw.is_active();
            match cfg.save() {
                Ok(()) => {
                    *fbc.borrow_mut() = FireBondAppConfig::load();
                    rsl.set_text(t("Ayarlar 0600 izinleriyle kaydedildi.", "Settings saved with 0600 permissions."));
                }
                Err(e) => rsl.set_text(&format!("Error: {e}")),
            }
        });
    }
    {
        let rue = relay_url_entry.clone();
        let rsl = relay_status_lbl.clone();
        test_relay_btn.connect_clicked(move |_| {
            let url = rue.text().trim().to_string();
            rsl.set_text(t("Relay sağlık uç noktası test ediliyor...", "Testing relay /health endpoint..."));
            let (tx_c, rx_c) = async_channel::bounded::<String>(1);
            std::thread::spawn(move || {
                let res = RelayClient::default().health_check(&url);
                let _ = tx_c.send_blocking(match res {
                    Ok(body) => format!("OK: {body}"),
                    Err(e) => format!("Failed: {e}"),
                });
            });
            let rsl_u = rsl.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(msg) = rx_c.recv().await {
                    rsl_u.set_text(&msg);
                }
            });
        });
    }

    stack.add_named(&relay_box, Some("relay"));

    // =========================================================================
    // TAB 4: AI DIGEST INBOX
    // =========================================================================
    let digests_box = GtkBox::new(Orientation::Vertical, 14);
    digests_box.set_margin_top(18);
    digests_box.set_margin_bottom(18);
    digests_box.set_margin_start(18);
    digests_box.set_margin_end(18);

    let dig_bar = GtkBox::new(Orientation::Horizontal, 10);
    let dig_hdr = Label::new(Some(t("AI Rapor Geçmişi", "AI Digest Delivery Log")));
    dig_hdr.set_hexpand(true);
    dig_hdr.set_halign(Align::Start);
    let poll_now_btn = Button::with_label(t("Relay'den Çek", "Poll Relay"));
    poll_now_btn.add_css_class("fb-primary");
    let open_aim_btn = Button::with_label(t("Blaze AI Motion'da Aç", "Open Blaze AI Motion"));
    open_aim_btn.add_css_class("fb-secondary");
    dig_bar.append(&dig_hdr);
    dig_bar.append(&poll_now_btn);
    dig_bar.append(&open_aim_btn);
    digests_box.append(&dig_bar);

    let dig_status_lbl = Label::new(Some(""));
    dig_status_lbl.add_css_class("fb-subtitle");
    dig_status_lbl.set_halign(Align::Start);
    digests_box.append(&dig_status_lbl);

    let dig_list_box = GtkBox::new(Orientation::Vertical, 8);
    digests_box.append(&dig_list_box);

    let rebuild_digests: Rc<dyn Fn()> = {
        let dlb = dig_list_box.clone();
        Rc::new(move || {
            while let Some(ch) = dlb.first_child() {
                dlb.remove(&ch);
            }
            let log = DigestDeliveryLog::load();
            if log.entries.is_empty() {
                let empty = Label::new(Some(t(
                    "Henüz gönderilen veya alınan AI özeti bulunmuyor.",
                    "No AI digests delivered or received yet.",
                )));
                empty.add_css_class("fb-subtitle");
                empty.set_halign(Align::Start);
                dlb.append(&empty);
                return;
            }
            for entry in log.entries.iter().take(20) {
                let card = GtkBox::new(Orientation::Vertical, 6);
                card.add_css_class("fb-glass-card");
                let top = GtkBox::new(Orientation::Horizontal, 8);
                let ttl = Label::new(Some(&format!(
                    "{} · {}",
                    entry.character, entry.title
                )));
                ttl.set_halign(Align::Start);
                ttl.set_hexpand(true);
                let badge = Label::new(Some(&format!("{} · {}", entry.direction, entry.route)));
                badge.add_css_class("fb-badge");
                top.append(&ttl);
                top.append(&badge);
                card.append(&top);

                let body = Label::new(Some(&entry.summary));
                body.add_css_class("fb-subtitle");
                body.set_halign(Align::Start);
                body.set_wrap(true);
                card.append(&body);
                dlb.append(&card);
            }
        })
    };
    rebuild_digests();

    {
        let sp = store_path.clone();
        let hn = host_name.clone();
        let fbc = fb_cfg_rc.clone();
        let dsl = dig_status_lbl.clone();
        let rd = rebuild_digests.clone();
        poll_now_btn.connect_clicked(move |_| {
            let store = match TrustStore::load_or_create_at(&sp, &hn) {
                Ok(s) => s,
                Err(e) => {
                    dsl.set_text(&e);
                    return;
                }
            };
            let cfg_snap = fbc.borrow().clone();
            let seen = seen_envelopes_path();
            dsl.set_text(t("Şifreli posta kutusu kontrol ediliyor...", "Polling encrypted relay mailbox..."));
            let (tx_c, rx_c) = async_channel::bounded::<String>(1);
            std::thread::spawn(move || {
                let msg = match poll_local_relay_mailboxes(&store, &cfg_snap, &seen) {
                    Ok(items) => {
                        let mut log = DigestDeliveryLog::load();
                        let mut count = 0usize;
                        for (pid, pname, m) in items {
                            if let FireBondMessage::AiDigest {
                                digest_id,
                                character,
                                title,
                                summary,
                                items: d_items,
                                generated_at_rfc3339,
                                ..
                            } = m
                            {
                                count += 1;
                                let _ = log.append_and_save(blaze_firebond::relay::DigestLogEntry {
                                    digest_id,
                                    peer_id: pid,
                                    peer_name: pname,
                                    character,
                                    title,
                                    summary,
                                    items: d_items,
                                    generated_at_rfc3339,
                                    delivered_at_rfc3339: chrono::Utc::now().to_rfc3339(),
                                    route: TransportKind::ZeroKnowledgeRelay
                                        .display_label()
                                        .to_string(),
                                    direction: "inbound".to_string(),
                                });
                            }
                        }
                        format!("{} yeni şifreli rapor alındı.", count)
                    }
                    Err(e) => format!("Poll error: {e}"),
                };
                let _ = tx_c.send_blocking(msg);
            });
            let dsl_u = dsl.clone();
            let rd_u = rd.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(msg) = rx_c.recv().await {
                    dsl_u.set_text(&msg);
                    rd_u();
                }
            });
        });
    }
    open_aim_btn.connect_clicked(|_| {
        if let Ok(mut ch) = Command::new("blaze-ai-motion")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            std::thread::spawn(move || {
                let _ = ch.wait();
            });
        }
    });

    let digests_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vexpand(true)
        .child(&digests_box)
        .build();
    stack.add_named(&digests_scroll, Some("digests"));

    root.append(&stack);
    win.set_child(Some(&root));
    win.present();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_encoder_builds_valid_finder_patterns_for_long_firebond_pairing_uri() {
        let uri = "firebond://pair?v=1&id=fb-0123456789abcdef&name=BlazeOS%20PC&pub=8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a&tok=00112233445566778899aabbccddeeff&addr=192.168.1.44:47890";
        let qr = qr_encode_matrix(uri.as_bytes()).unwrap();
        assert!(qr.size >= 45 && qr.size <= 57, "Unexpected QR size {}", qr.size);
        // Verify top-left finder outer dark 7x7 corners and hollow inner white ring
        assert!(qr.get(0, 0));
        assert!(qr.get(0, 6));
        assert!(qr.get(6, 0));
        assert!(!qr.get(1, 1));
        assert!(qr.get(3, 3));
        // Dark module invariant at (size - 8, 8)
        assert!(qr.get(qr.size - 8, 8));
        // Empty input rejected
        assert!(qr_encode_matrix(b"").is_err());
    }
}
