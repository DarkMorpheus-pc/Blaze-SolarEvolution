// ==============================================================================
// Blaze FireBond — Encrypted Phone <-> BlazeOS Continuity Daemon & CLI
// ==============================================================================

use blaze_firebond::firesync::{apply_mpris_sync, merge_firesync_state, FireSyncState};
use blaze_firebond::protocol::{
    accept_pairing_offer, build_interop_kat_vectors, choose_adaptive_chunk_size,
    create_pairing_offer, finalize_pairing_reply, handshake_initiator, handshake_responder,
    receive_file_resumable, send_file_resumable, trust_store_path, AiDigestItem, FireBondMessage,
    PairingOffer, TransportKind, TrustStore,
};
use blaze_firebond::relay::{
    detect_tailscale_ipv4, poll_local_relay_mailboxes, push_message_to_peer,
    seen_envelopes_path, DigestDeliveryLog, DigestLogEntry, FireBondAppConfig,
};
use solar_common::SolarConfig;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::{TcpListener, TcpStream};
use tracing::{info, warn};

const FIREBOND_OVERLAY_QML: &str = "/usr/share/quickshell/blaze-firebond/shell.qml";
const HANDSHAKE_TIMEOUT_SECS: u64 = 10;

fn overlay_state_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("firebond-overlay.json")
}

fn default_downloads_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    let dl = PathBuf::from(home).join("Downloads").join("FireBond");
    let _ = fs::create_dir_all(&dl);
    dl
}

fn write_overlay_state(
    phase: &str,
    peer_name: &str,
    title: &str,
    progress: f64,
    speed_mbps: f64,
    transport: &str,
) {
    let path = overlay_state_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let payload = serde_json::json!({
        "phase": phase,
        "peer_name": peer_name,
        "title": title,
        "progress": progress.clamp(0.0, 1.0),
        "speed_mbps": speed_mbps,
        "transport": transport,
        "cipher": "X25519 + ChaCha20-Poly1305",
        "updated_ms": chrono::Utc::now().timestamp_millis(),
    });
    let _ = fs::write(&path, serde_json::to_vec(&payload).unwrap_or_default());
}

fn find_quickshell_binary() -> Option<PathBuf> {
    solar_common::resolve_quickshell_binary_checked()
}

/// Spawns the Fedora 45 native Quickshell Solar Flare Magnetic Bridge overlay with sanitized
/// Qt6 environment variables and reaps the child process on a background thread (zero zombies).
fn spawn_solar_flare_overlay() {
    if !Path::new(FIREBOND_OVERLAY_QML).exists() {
        return;
    }
    let Some(qs_bin) = find_quickshell_binary() else {
        return;
    };
    let cfg = SolarConfig::load();
    let palette = solar_common::resolve_edge_aurora_palette(&cfg);
    if let Ok(mut child) = Command::new(&qs_bin)
        .args(["-p", FIREBOND_OVERLAY_QML])
        .env_remove("LD_LIBRARY_PATH")
        .env_remove("QT_PLUGIN_PATH")
        .env_remove("QT_QPA_PLATFORM_PLUGIN_PATH")
        .env_remove("QML_IMPORT_PATH")
        .env_remove("QML2_IMPORT_PATH")
        .env("BLAZE_FIREBOND_STATE", overlay_state_path())
        .env("BLAZE_AURORA_PRIMARY", palette.primary)
        .env("BLAZE_AURORA_SECONDARY", palette.secondary)
        .env("BLAZE_AURORA_TERTIARY", palette.tertiary)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

fn print_usage() {
    eprintln!(
        "Blaze FireBond — Encrypted Continuity, AirDrop & FireSync Bridge\n\
         Usage:\n\
         \tblaze-firebond pair-init [--name DEVICE] [--addr HOST:PORT]\n\
         \tblaze-firebond pair-accept <firebond://pair?...> [--addr HOST:PORT]\n\
         \tblaze-firebond pair-finalize <firebond://pair-reply?...>\n\
         \tblaze-firebond peers\n\
         \tblaze-firebond revoke <peer-id>\n\
         \tblaze-firebond daemon [--bind 0.0.0.0:47890] [--dest DIR]\n\
         \tblaze-firebond send <peer-id> <file-path> --addr <HOST:PORT>\n\
         \tblaze-firebond sync-play <peer-id> --addr <HOST:PORT> --media ID --title TITLE --pos-ms MS [--playing true|false]\n\
         \tblaze-firebond send-digest <peer-id|all> --title TITLE --summary SUMMARY [--character Stolas]\n\
         \tblaze-firebond send-clipboard <peer-id> <TEXT>\n\
         \tblaze-firebond relay-poll\n\
         \tblaze-firebond tailscale-status\n\
         \tblaze-firebond kat-vectors\n\
         \tblaze-firebond status"
    );
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "blaze_firebond=info".into()),
        )
        .init();

    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("status");
    let store_path = trust_store_path();
    let host_name = fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "BlazeOS".to_string());

    match cmd {
        "pair-init" => {
            let name = args
                .windows(2)
                .find(|w| w[0] == "--name")
                .map(|w| w[1].as_str())
                .unwrap_or(&host_name);
            let addr = args
                .windows(2)
                .find(|w| w[0] == "--addr")
                .map(|w| w[1].as_str())
                .unwrap_or("127.0.0.1:47890");
            let mut store = TrustStore::load_or_create_at(&store_path, name)
                .map_err(|e| anyhow::anyhow!(e))?;
            let offer = create_pairing_offer(&mut store, addr).map_err(|e| anyhow::anyhow!(e))?;
            store
                .save_at(&store_path)
                .map_err(|e| anyhow::anyhow!(e))?;
            let out = serde_json::json!({
                "device_id": store.local_device_id,
                "display_name": store.local_display_name,
                "pairing_uri": offer.to_uri(),
                "next_step": "Run `blaze-firebond pair-accept <pairing_uri>` on the other device, then pass its `reply_uri` into `blaze-firebond pair-finalize <reply_uri>` here.",
                "offer": offer,
            });
            println!("{}", serde_json::to_string_pretty(&out)?);
            Ok(())
        }
        "pair-accept" => {
            let uri = args
                .get(2)
                .ok_or_else(|| anyhow::anyhow!("Missing pairing URI"))?;
            let local_addr = args
                .windows(2)
                .find(|w| w[0] == "--addr")
                .map(|w| w[1].as_str())
                .unwrap_or("");
            let offer = PairingOffer::from_uri(uri).map_err(|e| anyhow::anyhow!(e))?;
            let mut store = TrustStore::load_or_create_at(&store_path, &host_name)
                .map_err(|e| anyhow::anyhow!(e))?;
            let (peer, sas, reply) = accept_pairing_offer(&mut store, &offer, local_addr)
                .map_err(|e| anyhow::anyhow!(e))?;
            store
                .save_at(&store_path)
                .map_err(|e| anyhow::anyhow!(e))?;
            let out = serde_json::json!({
                "status": "paired",
                "peer_id": peer.peer_id,
                "display_name": peer.display_name,
                "sas_code_6digit": sas,
                "reply_uri": reply.to_reply_uri(),
                "verify_note": "Pass `reply_uri` to `blaze-firebond pair-finalize` on the initiating device and confirm both show the exact same 6-digit SAS code.",
            });
            println!("{}", serde_json::to_string_pretty(&out)?);
            Ok(())
        }
        "pair-finalize" => {
            let uri = args
                .get(2)
                .ok_or_else(|| anyhow::anyhow!("Missing pair-reply URI"))?;
            let reply = PairingOffer::from_uri(uri).map_err(|e| anyhow::anyhow!(e))?;
            let mut store = TrustStore::load_or_create_at(&store_path, &host_name)
                .map_err(|e| anyhow::anyhow!(e))?;
            let (peer, sas) =
                finalize_pairing_reply(&mut store, &reply).map_err(|e| anyhow::anyhow!(e))?;
            store
                .save_at(&store_path)
                .map_err(|e| anyhow::anyhow!(e))?;
            let out = serde_json::json!({
                "status": "paired_finalized",
                "peer_id": peer.peer_id,
                "display_name": peer.display_name,
                "sas_code_6digit": sas,
                "verify_note": "Confirm this exact 6-digit SAS code matches the other device.",
            });
            println!("{}", serde_json::to_string_pretty(&out)?);
            Ok(())
        }
        "peers" => {
            let store = TrustStore::load_or_create_at(&store_path, &host_name)
                .map_err(|e| anyhow::anyhow!(e))?;
            let peers: Vec<_> = store
                .peers
                .values()
                .map(|p| {
                    serde_json::json!({
                        "peer_id": p.peer_id,
                        "display_name": p.display_name,
                        "paired_at": p.paired_at,
                        "revoked": p.revoked,
                    })
                })
                .collect();
            println!("{}", serde_json::to_string_pretty(&peers)?);
            Ok(())
        }
        "revoke" => {
            let peer_id = args
                .get(2)
                .ok_or_else(|| anyhow::anyhow!("Usage: blaze-firebond revoke <peer-id>"))?;
            let mut store = TrustStore::load_or_create_at(&store_path, &host_name)
                .map_err(|e| anyhow::anyhow!(e))?;
            if store.revoke_peer(peer_id) {
                store
                    .save_at(&store_path)
                    .map_err(|e| anyhow::anyhow!(e))?;
                println!(
                    "{}",
                    serde_json::json!({"status": "revoked", "peer_id": peer_id})
                );
                Ok(())
            } else {
                anyhow::bail!("Peer '{}' not found", peer_id);
            }
        }
        "status" => {
            let store = TrustStore::load_or_create_at(&store_path, &host_name)
                .map_err(|e| anyhow::anyhow!(e))?;
            let active_count = store.peers.values().filter(|p| !p.revoked).count();
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "device_id": store.local_device_id,
                    "display_name": store.local_display_name,
                    "active_paired_peers": active_count,
                    "trust_store_path": store_path,
                    "default_deny": true,
                    "cipher": "X25519 + HKDF-SHA256 + ChaCha20-Poly1305",
                    "rolling_beacon_secs": 900,
                }))?
            );
            Ok(())
        }
        "daemon" => {
            let bind = args
                .windows(2)
                .find(|w| w[0] == "--bind")
                .map(|w| w[1].as_str())
                .unwrap_or("127.0.0.1:47890");
            let dest_dir = args
                .windows(2)
                .find(|w| w[0] == "--dest")
                .map(|w| PathBuf::from(&w[1]))
                .unwrap_or_else(default_downloads_dir);

            let _ = TrustStore::load_or_create_at(&store_path, &host_name)
                .map_err(|e| anyhow::anyhow!(e))?;
            let listener = TcpListener::bind(bind).await?;
            let sync_state: Arc<Mutex<Option<FireSyncState>>> = Arc::new(Mutex::new(None));
            info!(
                "Blaze FireBond daemon listening on {} (default-deny encrypted mode)",
                bind
            );

            let conn_sem = Arc::new(tokio::sync::Semaphore::new(64));
            loop {
                let (sock, peer_addr) = match listener.accept().await {
                    Ok(pair) => pair,
                    Err(err) => {
                        tracing::warn!("FireBond accept error (retrying): {}", err);
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        continue;
                    }
                };
                let Ok(permit) = conn_sem.clone().try_acquire_owned() else {
                    tracing::warn!("FireBond connection limit reached; rejecting {}", peer_addr);
                    continue;
                };
                let sp = store_path.clone();
                let hn = host_name.clone();
                let dd = dest_dir.clone();
                let ss = sync_state.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    let Ok(store) = TrustStore::load_or_create_at(&sp, &hn) else {
                        return;
                    };
                    let mut chan = match tokio::time::timeout(
                        Duration::from_secs(HANDSHAKE_TIMEOUT_SECS),
                        handshake_responder(sock, &store),
                    )
                    .await
                    {
                        Ok(Ok(c)) => c,
                        Ok(Err(e)) => {
                            warn!("FireBond connection from {} rejected: {}", peer_addr, e);
                            return;
                        }
                        Err(_) => {
                            warn!("FireBond handshake from {} timed out", peer_addr);
                            return;
                        }
                    };
                    let peer_name = chan.peer_display_name.clone();
                    info!("FireBond authenticated peer '{}' from {}", peer_name, peer_addr);
                    while let Ok(msg) = chan.recv_message().await {
                        match msg {
                            FireBondMessage::Ping { sent_at_ms } => {
                                let _ = chan
                                    .send_message(&FireBondMessage::Pong {
                                        echo_sent_at_ms: sent_at_ms,
                                        responder_now_ms: chrono::Utc::now().timestamp_millis(),
                                    })
                                    .await;
                            }
                            FireBondMessage::FireSyncUpdate(inc) => {
                                let changed = {
                                    let mut guard = ss.lock().unwrap_or_else(|e| e.into_inner());
                                    let (merged, chg) = merge_firesync_state(guard.as_ref(), &inc);
                                    if chg {
                                        *guard = Some(merged.clone());
                                    }
                                    (chg, merged)
                                };
                                if changed.0 {
                                    let now = chrono::Utc::now().timestamp_millis();
                                    let state_for_mpris = changed.1.clone();
                                    let _ = tokio::task::spawn_blocking(move || {
                                        apply_mpris_sync(&state_for_mpris, now, 0);
                                    })
                                    .await;
                                    write_overlay_state(
                                        "sync",
                                        &peer_name,
                                        &changed.1.title,
                                        1.0,
                                        0.0,
                                        "FireSync",
                                    );
                                    spawn_solar_flare_overlay();
                                }
                            }
                            FireBondMessage::ClipboardPush { text, .. } => {
                                let _ = tokio::task::spawn_blocking(move || {
                                    let _ = Command::new("wl-copy").arg("--").arg(&text).status();
                                })
                                .await;
                            }
                            FireBondMessage::AiDigest {
                                digest_id,
                                character,
                                title,
                                summary,
                                items,
                                generated_at_rfc3339,
                                ..
                            } => {
                                let mut log = DigestDeliveryLog::load();
                                let _ = log.append_and_save(DigestLogEntry {
                                    digest_id,
                                    peer_id: chan.peer_id.clone(),
                                    peer_name: peer_name.clone(),
                                    character: character.clone(),
                                    title: title.clone(),
                                    summary: summary.clone(),
                                    items,
                                    generated_at_rfc3339,
                                    delivered_at_rfc3339: chrono::Utc::now().to_rfc3339(),
                                    route: TransportKind::WifiLanDirect.display_label().to_string(),
                                    direction: "inbound".to_string(),
                                });
                                write_overlay_state(
                                    "digest",
                                    &peer_name,
                                    &title,
                                    1.0,
                                    0.0,
                                    "FireBond Digest",
                                );
                                spawn_solar_flare_overlay();
                                let notify_body = format!("{}: {}", character, summary);
                                let notify_title = format!("Blaze AI Motion · {}", title);
                                let _ = tokio::task::spawn_blocking(move || {
                                    let _ = Command::new("notify-send")
                                        .args(["-a", "Blaze FireBond", "--", &notify_title, &notify_body])
                                        .status();
                                })
                                .await;
                            }
                            offer @ FireBondMessage::TransferOffer { .. } => {
                                let fname = match &offer {
                                    FireBondMessage::TransferOffer { file_name, .. } => {
                                        file_name.clone()
                                    }
                                    _ => String::new(),
                                };
                                write_overlay_state(
                                    "transfer",
                                    &peer_name,
                                    &fname,
                                    0.0,
                                    0.0,
                                    TransportKind::WifiLanDirect.display_label(),
                                );
                                spawn_solar_flare_overlay();
                                let t0 = Instant::now();
                                let pn = peer_name.clone();
                                let fn_c = fname.clone();
                                match receive_file_resumable(
                                    &mut chan,
                                    &dd,
                                    offer,
                                    move |_done, _tot, bytes, total| {
                                        let elapsed = t0.elapsed().as_secs_f64().max(0.05);
                                        let mbps = (bytes as f64) / (1024.0 * 1024.0) / elapsed;
                                        let pct = if total > 0 {
                                            (bytes as f64) / (total as f64)
                                        } else {
                                            1.0
                                        };
                                        write_overlay_state(
                                            "transfer",
                                            &pn,
                                            &fn_c,
                                            pct,
                                            mbps,
                                            TransportKind::WifiLanDirect.display_label(),
                                        );
                                    },
                                )
                                .await
                                {
                                    Ok(saved) => {
                                        write_overlay_state(
                                            "done",
                                            &peer_name,
                                            &fname,
                                            1.0,
                                            0.0,
                                            TransportKind::WifiLanDirect.display_label(),
                                        );
                                        info!("FireBond saved verified file: {}", saved.display());
                                    }
                                    Err(e) => {
                                        warn!("FireBond receive error: {}", e);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                });
            }
        }
        "send" => {
            let peer_id = args
                .get(2)
                .ok_or_else(|| anyhow::anyhow!("Usage: blaze-firebond send <peer-id> <file> --addr HOST:PORT"))?;
            let file_path = args
                .get(3)
                .ok_or_else(|| anyhow::anyhow!("Missing file path"))?;
            let addr = args
                .windows(2)
                .find(|w| w[0] == "--addr")
                .map(|w| w[1].as_str())
                .ok_or_else(|| anyhow::anyhow!("Missing --addr HOST:PORT"))?;

            let store = TrustStore::load_or_create_at(&store_path, &host_name)
                .map_err(|e| anyhow::anyhow!(e))?;
            let sock = TcpStream::connect(addr).await?;
            let mut chan = handshake_initiator(sock, &store, peer_id)
                .await
                .map_err(|e| anyhow::anyhow!(e))?;

            let peer_name = chan.peer_display_name.clone();
            let fname = Path::new(file_path)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "file".to_string());
            let transport = if addr.starts_with("127.0.0.1") {
                TransportKind::UsbDirect
            } else {
                TransportKind::WifiLanDirect
            };
            let chunk_sz = choose_adaptive_chunk_size(0, transport);

            write_overlay_state("transfer", &peer_name, &fname, 0.0, 0.0, transport.display_label());
            spawn_solar_flare_overlay();
            let t0 = Instant::now();
            let saved = send_file_resumable(
                &mut chan,
                Path::new(file_path),
                chunk_sz,
                |done, total, bytes, total_b| {
                    let elapsed = t0.elapsed().as_secs_f64().max(0.05);
                    let mbps = (bytes as f64) / (1024.0 * 1024.0) / elapsed;
                    let pct = if total_b > 0 {
                        (bytes as f64) / (total_b as f64)
                    } else {
                        1.0
                    };
                    write_overlay_state(
                        "transfer",
                        &peer_name,
                        &fname,
                        pct,
                        mbps,
                        transport.display_label(),
                    );
                    eprintln!(
                        "FireBond [{}/{}] {:.1}% ({:.2} MB/s)",
                        done,
                        total,
                        pct * 100.0,
                        mbps
                    );
                },
            )
            .await
            .map_err(|e| anyhow::anyhow!(e))?;

            write_overlay_state("done", &peer_name, &fname, 1.0, 0.0, transport.display_label());
            println!(
                "{}",
                serde_json::json!({
                    "status": "completed",
                    "peer_id": peer_id,
                    "remote_saved_path": saved,
                    "transport": transport.display_label(),
                })
            );
            Ok(())
        }
        "sync-play" => {
            let peer_id = args
                .get(2)
                .ok_or_else(|| anyhow::anyhow!("Missing peer-id"))?;
            let addr = args
                .windows(2)
                .find(|w| w[0] == "--addr")
                .map(|w| w[1].as_str())
                .ok_or_else(|| anyhow::anyhow!("Missing --addr HOST:PORT"))?;
            let media_id = args
                .windows(2)
                .find(|w| w[0] == "--media")
                .map(|w| w[1].clone())
                .unwrap_or_else(|| "media-1".to_string());
            let title = args
                .windows(2)
                .find(|w| w[0] == "--title")
                .map(|w| w[1].clone())
                .unwrap_or_else(|| "FireSync Media".to_string());
            let pos_ms: u64 = args
                .windows(2)
                .find(|w| w[0] == "--pos-ms")
                .and_then(|w| w[1].parse().ok())
                .unwrap_or(0);
            let playing = args
                .windows(2)
                .find(|w| w[0] == "--playing")
                .map(|w| w[1] != "false")
                .unwrap_or(true);

            let store = TrustStore::load_or_create_at(&store_path, &host_name)
                .map_err(|e| anyhow::anyhow!(e))?;
            let sock = TcpStream::connect(addr).await?;
            let mut chan = handshake_initiator(sock, &store, peer_id)
                .await
                .map_err(|e| anyhow::anyhow!(e))?;
            let state = FireSyncState {
                session_id: format!("sync-{}", media_id),
                media_id,
                title,
                playing,
                position_ms: pos_ms,
                playback_rate: 1.0,
                author_peer_id: store.local_device_id,
                updated_at_ms: chrono::Utc::now().timestamp_millis(),
                revision: chrono::Utc::now().timestamp_millis() as u64,
            };
            chan.send_message(&FireBondMessage::FireSyncUpdate(state.clone()))
                .await
                .map_err(|e| anyhow::anyhow!(e))?;
            println!("{}", serde_json::to_string_pretty(&state)?);
            Ok(())
        }
        "send-digest" => {
            let target = args
                .get(2)
                .ok_or_else(|| anyhow::anyhow!("Usage: blaze-firebond send-digest <peer-id|all> --title TITLE --summary SUMMARY"))?;
            let title = args
                .windows(2)
                .find(|w| w[0] == "--title")
                .map(|w| w[1].clone())
                .unwrap_or_else(|| "Blaze AI Motion Summary".to_string());
            let summary = args
                .windows(2)
                .find(|w| w[0] == "--summary")
                .map(|w| w[1].clone())
                .ok_or_else(|| anyhow::anyhow!("Missing --summary"))?;
            let character = args
                .windows(2)
                .find(|w| w[0] == "--character")
                .map(|w| w[1].clone())
                .unwrap_or_else(|| "Stolas".to_string());

            let store = TrustStore::load_or_create_at(&store_path, &host_name)
                .map_err(|e| anyhow::anyhow!(e))?;
            let cfg = FireBondAppConfig::load();
            let digest_id = format!("digest-{}", chrono::Utc::now().timestamp_millis());
            let now_rfc = chrono::Utc::now().to_rfc3339();
            let msg = FireBondMessage::AiDigest {
                digest_id: digest_id.clone(),
                character: character.clone(),
                title: title.clone(),
                summary: summary.clone(),
                items: Vec::<AiDigestItem>::new(),
                generated_at_rfc3339: now_rfc.clone(),
                unread: true,
            };
            let targets: Vec<_> = if target == "all" {
                store.peers.values().filter(|p| !p.revoked).cloned().collect()
            } else {
                vec![store
                    .active_peer(target)
                    .ok_or_else(|| anyhow::anyhow!("Peer '{}' not found or revoked", target))?
                    .clone()]
            };
            let mut outcomes = Vec::new();
            let mut log = DigestDeliveryLog::load();
            for peer in &targets {
                let out = push_message_to_peer(&store, peer, &msg, &cfg).await;
                if out.delivered {
                    let _ = log.append_and_save(DigestLogEntry {
                        digest_id: digest_id.clone(),
                        peer_id: peer.peer_id.clone(),
                        peer_name: peer.display_name.clone(),
                        character: character.clone(),
                        title: title.clone(),
                        summary: summary.clone(),
                        items: Vec::new(),
                        generated_at_rfc3339: now_rfc.clone(),
                        delivered_at_rfc3339: chrono::Utc::now().to_rfc3339(),
                        route: out.route.clone(),
                        direction: "outbound".to_string(),
                    });
                }
                outcomes.push(out);
            }
            println!("{}", serde_json::to_string_pretty(&outcomes)?);
            Ok(())
        }
        "send-clipboard" => {
            let peer_id = args
                .get(2)
                .ok_or_else(|| anyhow::anyhow!("Usage: blaze-firebond send-clipboard <peer-id> <TEXT>"))?;
            let text = args
                .get(3)
                .ok_or_else(|| anyhow::anyhow!("Missing clipboard text"))?
                .clone();
            let store = TrustStore::load_or_create_at(&store_path, &host_name)
                .map_err(|e| anyhow::anyhow!(e))?;
            let peer = store
                .active_peer(peer_id)
                .ok_or_else(|| anyhow::anyhow!("Peer '{}' not found or revoked", peer_id))?
                .clone();
            let cfg = FireBondAppConfig::load();
            let out = push_message_to_peer(
                &store,
                &peer,
                &FireBondMessage::ClipboardPush {
                    mime: "text/plain".to_string(),
                    text,
                },
                &cfg,
            )
            .await;
            println!("{}", serde_json::to_string_pretty(&out)?);
            if out.delivered {
                Ok(())
            } else {
                anyhow::bail!("{}", out.detail);
            }
        }
        "relay-poll" => {
            let store = TrustStore::load_or_create_at(&store_path, &host_name)
                .map_err(|e| anyhow::anyhow!(e))?;
            let cfg = FireBondAppConfig::load();
            let seen = seen_envelopes_path();
            let items = tokio::task::spawn_blocking(move || {
                poll_local_relay_mailboxes(&store, &cfg, &seen)
            })
            .await?
            .map_err(|e| anyhow::anyhow!(e))?;
            let mut log = DigestDeliveryLog::load();
            for (pid, pname, msg) in &items {
                if let FireBondMessage::AiDigest {
                    digest_id,
                    character,
                    title,
                    summary,
                    items: d_items,
                    generated_at_rfc3339,
                    ..
                } = msg
                {
                    let _ = log.append_and_save(DigestLogEntry {
                        digest_id: digest_id.clone(),
                        peer_id: pid.clone(),
                        peer_name: pname.clone(),
                        character: character.clone(),
                        title: title.clone(),
                        summary: summary.clone(),
                        items: d_items.clone(),
                        generated_at_rfc3339: generated_at_rfc3339.clone(),
                        delivered_at_rfc3339: chrono::Utc::now().to_rfc3339(),
                        route: TransportKind::ZeroKnowledgeRelay.display_label().to_string(),
                        direction: "inbound".to_string(),
                    });
                }
            }
            println!("{}", serde_json::to_string_pretty(&items)?);
            Ok(())
        }
        "tailscale-status" => {
            let ip = detect_tailscale_ipv4();
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "available": ip.is_some(),
                    "ipv4": ip,
                }))?
            );
            Ok(())
        }
        "kat-vectors" => {
            println!("{}", serde_json::to_string_pretty(&build_interop_kat_vectors())?);
            Ok(())
        }
        _ => {
            print_usage();
            Ok(())
        }
    }
}
