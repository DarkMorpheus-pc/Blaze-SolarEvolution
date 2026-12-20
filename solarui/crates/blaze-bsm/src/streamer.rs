//! Rootless window streaming bridge connecting QEMU VNC + SSH/JXA window watcher +
//! QMP input dispatcher to `bsm-compositor` over `$XDG_RUNTIME_DIR/bsm/compositor.sock`.
//!
//! Includes WSM #248 anti-ghosting occlusion cache: pixels are promoted to a window's
//! `clean` cache only after the window stack has remained settled for >250 ms.

use crate::apps::app_slug;
use crate::graphics::round_window_pixels;
use crate::guest_protocol::{
    read_message_sync, write_message_sync, CompositorToHost, HostToCompositor, WindowActionKind,
    WindowDescriptor,
};
use crate::guest_scripts::{gui_open_command, parse_window_list_line, GuestWindow, K_WINDOW_SCRIPT};
use crate::qmp::{InputCadence, InputQueueItem, QmpSession};
use crate::runtime_host::RuntimeHost;
use crate::vnc::{Framebuffer, VncClient};
use crate::{BsmConfig, BsmPaths};
use anyhow::{Context, Result};
use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
struct PendingClean {
    pixels: Vec<u8>,
    captured_at_ms: i64,
}

#[derive(Default)]
struct StreamShared {
    fb: Framebuffer,
    windows: Vec<GuestWindow>,
    screen_w: i32,
    screen_h: i32,
    stack_changed_ms: i64,
    last_stack_sig: String,
    clean_pixels: BTreeMap<u64, Vec<u8>>,
    pending_clean: BTreeMap<u64, PendingClean>,
    input_queue: VecDeque<InputQueueItem>,
    compositor_writer: Option<UnixStream>,
}

pub struct WindowStreamer {
    paths: BsmPaths,
    cfg: Arc<Mutex<BsmConfig>>,
    running: Arc<AtomicBool>,
    shared: Arc<Mutex<StreamShared>>,
    input_cv: Arc<(Mutex<bool>, Condvar)>,
    compositor_child: Arc<Mutex<Option<std::process::Child>>>,
    last_activity_ms: Arc<AtomicI64>,
    epoch: Instant,
}

impl WindowStreamer {
    pub fn new(paths: BsmPaths, cfg: BsmConfig) -> Self {
        Self {
            paths,
            cfg: Arc::new(Mutex::new(cfg)),
            running: Arc::new(AtomicBool::new(false)),
            shared: Arc::new(Mutex::new(StreamShared {
                screen_w: 1920,
                screen_h: 1080,
                ..Default::default()
            })),
            input_cv: Arc::new((Mutex::new(false), Condvar::new())),
            compositor_child: Arc::new(Mutex::new(None)),
            last_activity_ms: Arc::new(AtomicI64::new(0)),
            epoch: Instant::now(),
        }
    }

    fn now_ms(&self) -> i64 {
        self.epoch.elapsed().as_millis() as i64
    }

    pub fn update_config(&self, cfg: BsmConfig) {
        if let Ok(mut g) = self.cfg.lock() {
            *g = cfg;
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn start(&self) -> Result<()> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let _ = std::fs::remove_file(&self.paths.compositor_socket);
        let listener = UnixListener::bind(&self.paths.compositor_socket).with_context(|| {
            format!(
                "failed to bind compositor socket {}",
                self.paths.compositor_socket.display()
            )
        })?;
        let _ = std::fs::set_permissions(
            &self.paths.compositor_socket,
            std::fs::Permissions::from_mode(0o600),
        );

        self.spawn_compositor_accept(listener);
        self.spawn_compositor_process_if_wayland();
        self.spawn_vnc_loop();
        self.spawn_input_loop();
        self.spawn_ssh_watcher();
        Ok(())
    }

    fn spawn_compositor_process_if_wayland(&self) {
        if std::env::var_os("WAYLAND_DISPLAY").is_none() {
            return;
        }
        let sock = self.paths.compositor_socket.clone();
        let sibling = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("bsm-compositor")))
            .filter(|p| p.is_file());
        let mut cmd = if let Some(bin) = sibling {
            Command::new(bin)
        } else if Path::new("/usr/bin/bsm-compositor").is_file() {
            Command::new("/usr/bin/bsm-compositor")
        } else {
            let mut c = Command::new("solar-shell");
            c.arg("bsm-compositor");
            c
        };
        cmd.arg(&sock)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(child) = cmd.spawn() {
            if let Ok(mut slot) = self.compositor_child.lock() {
                if let Some(mut prev) = slot.replace(child) {
                    let _ = prev.kill();
                    let _ = prev.wait();
                }
            }
        }
    }

    pub fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
        let (_, cv) = &*self.input_cv;
        cv.notify_all();
        if let Ok(mut st) = self.shared.lock() {
            st.compositor_writer = None;
        }
        if let Ok(mut slot) = self.compositor_child.lock() {
            if let Some(mut child) = slot.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        let _ = std::fs::remove_file(&self.paths.compositor_socket);
    }

    pub fn open_app(&self, app: &str) -> Result<()> {
        let cfg = self.cfg.lock().unwrap().clone();
        let ssh_key = &self.paths.ssh_key_path;
        if !ssh_key.is_file() {
            anyhow::bail!("SSH key missing; complete macOS setup first.");
        }
        let cmd = gui_open_command(app);
        let status = Command::new("ssh")
            .args(ssh_args(ssh_key, cfg.ssh_port))
            .arg(cmd)
            .status()
            .context("failed to run ssh open")?;
        if !status.success() {
            anyhow::bail!("guest app launch returned exit {status}");
        }
        Ok(())
    }

    fn spawn_compositor_accept(&self, listener: UnixListener) {
        let running = self.running.clone();
        let shared = self.shared.clone();
        let input_cv = self.input_cv.clone();
        let cfg_arc = self.cfg.clone();
        let epoch = self.epoch;

        std::thread::spawn(move || {
            let _ = listener.set_nonblocking(true);
            while running.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if !crate::daemon::verify_peer_uid(&stream) {
                            continue;
                        }
                        let _ = stream.set_nonblocking(false);
                        let writer = match stream.try_clone() {
                            Ok(w) => w,
                            Err(_) => continue,
                        };
                        {
                            let mut st = shared.lock().unwrap();
                            st.compositor_writer = Some(writer);
                        }
                        let mut reader = stream;
                        while running.load(Ordering::SeqCst) {
                            match read_message_sync::<_, CompositorToHost>(&mut reader) {
                                Ok((msg, _)) => {
                                    handle_compositor_msg(
                                        msg,
                                        &shared,
                                        &input_cv,
                                        &cfg_arc,
                                        epoch,
                                    );
                                }
                                Err(_) => break,
                            }
                        }
                        if let Ok(mut st) = shared.lock() {
                            st.compositor_writer = None;
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(80));
                    }
                    Err(_) => break,
                }
            }
        });
    }

    fn spawn_vnc_loop(&self) {
        let running = self.running.clone();
        let shared = self.shared.clone();
        let cfg_arc = self.cfg.clone();
        let epoch = self.epoch;

        std::thread::spawn(move || {
            while running.load(Ordering::SeqCst) {
                let (vnc_port, corner_radius) = {
                    let c = cfg_arc.lock().unwrap();
                    (c.vnc_port(), c.window_corner_radius)
                };
                let Ok(mut client) = VncClient::connect_localhost(vnc_port, Duration::from_secs(2))
                else {
                    std::thread::sleep(Duration::from_millis(750));
                    continue;
                };
                if client.request_update(false).is_err() {
                    continue;
                }
                while running.load(Ordering::SeqCst) {
                    let updated = {
                        let mut st = shared.lock().unwrap();
                        client.read_message(&mut st.fb)
                    };
                    match updated {
                        Ok(true) => {
                            let now_ms = epoch.elapsed().as_millis() as i64;
                            emit_cropped_frames(&shared, now_ms, corner_radius);
                        }
                        Ok(false) => {}
                        Err(_) => break,
                    }
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }

    fn spawn_input_loop(&self) {
        let running = self.running.clone();
        let shared = self.shared.clone();
        let input_cv = self.input_cv.clone();
        let cfg_arc = self.cfg.clone();
        let paths = self.paths.clone();
        let epoch = self.epoch;

        std::thread::spawn(move || {
            let mut cadence = InputCadence::default();
            let mut qmp_slot: Option<(String, QmpSession)> = None;
            while running.load(Ordering::SeqCst) {
                let items: Vec<InputQueueItem> = {
                    let (lk, cv) = &*input_cv;
                    let guard = lk.lock().unwrap();
                    let _ = cv.wait_timeout(guard, Duration::from_millis(120));
                    let mut st = shared.lock().unwrap();
                    st.input_queue.drain(..).collect()
                };
                if items.is_empty() {
                    continue;
                }
                let vm_name = cfg_arc.lock().unwrap().vm_name.clone();
                if qmp_slot.as_ref().is_none_or(|(name, _)| name != &vm_name) {
                    let host = RuntimeHost::new(paths.clone(), &vm_name);
                    let Ok(in_sock) = host.input_qmp_socket() else {
                        continue;
                    };
                    let fb_sock = host.qmp_socket().ok();
                    qmp_slot = Some((vm_name, QmpSession::new(in_sock, fb_sock)));
                }
                let Some((_, qmp)) = qmp_slot.as_mut() else {
                    continue;
                };
                for batch in crate::qmp::synchronized_input_batches(&items) {
                    let now = epoch.elapsed().as_millis() as i64;
                    let wait = cadence.wait_ms(&batch, now);
                    if wait > 0 {
                        std::thread::sleep(Duration::from_millis(wait as u64));
                    }
                    let _ = qmp.send_input_events(&batch);
                    cadence.delivered(&batch, epoch.elapsed().as_millis() as i64);
                }
            }
        });
    }

    fn spawn_ssh_watcher(&self) {
        let running = self.running.clone();
        let shared = self.shared.clone();
        let cfg_arc = self.cfg.clone();
        let paths = self.paths.clone();
        let epoch = self.epoch;

        std::thread::spawn(move || {
            while running.load(Ordering::SeqCst) {
                let ssh_port = cfg_arc.lock().unwrap().ssh_port;
                if !paths.ssh_key_path.is_file() {
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
                let child = Command::new("ssh")
                    .args(ssh_args(&paths.ssh_key_path, ssh_port))
                    .arg("osascript -l JavaScript -")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn();
                let Ok(mut child) = child else {
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                };
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(K_WINDOW_SCRIPT.as_bytes());
                }
                if let Some(stdout) = child.stdout.take() {
                    let reader = BufReader::new(stdout);
                    for line in reader.lines().map_while(Result::ok) {
                        if !running.load(Ordering::SeqCst) {
                            break;
                        }
                        if let Some(rest) = line.strip_prefix("S ") {
                            let mut parts = rest.split_whitespace();
                            if let (Some(w), Some(h)) = (
                                parts.next().and_then(|s| s.parse::<i32>().ok()),
                                parts.next().and_then(|s| s.parse::<i32>().ok()),
                            ) {
                                let mut st = shared.lock().unwrap();
                                st.screen_w = w.max(640);
                                st.screen_h = h.max(480);
                            }
                        } else if line.starts_with("W ") {
                            let wins = parse_window_list_line(&line);
                            let now_ms = epoch.elapsed().as_millis() as i64;
                            apply_window_update(&shared, wins, now_ms);
                        } else if let Some(b64) = line.strip_prefix("C ") {
                            if let Some(text) = decode_base64_simple(b64.trim()) {
                                set_wayland_clipboard(&text);
                            }
                        } else if line == "R" {
                            break;
                        }
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
                std::thread::sleep(Duration::from_millis(800));
            }
        });
    }

    pub fn touch_activity(&self) {
        self.last_activity_ms.store(self.now_ms(), Ordering::Relaxed);
    }
}

fn apply_window_update(shared: &Arc<Mutex<StreamShared>>, wins: Vec<GuestWindow>, now_ms: i64) {
    let mut st = shared.lock().unwrap();
    let old_wids: Vec<u64> = st.windows.iter().map(|w| w.wid).collect();
    let new_sig: String = wins
        .iter()
        .map(|w| format!("{}:{}:{}:{}:{}", w.wid, w.x, w.y, w.width, w.height))
        .collect::<Vec<_>>()
        .join(",");
    if new_sig != st.last_stack_sig {
        st.last_stack_sig = new_sig;
        st.stack_changed_ms = now_ms;
    }

    let new_wids: Vec<u64> = wins.iter().map(|w| w.wid).collect();
    st.windows = wins.clone();

    if let Some(mut writer) = st.compositor_writer.as_ref().and_then(|w| w.try_clone().ok()) {
        for old in old_wids {
            if !new_wids.contains(&old) {
                let _ = write_message_sync(&mut writer, &HostToCompositor::WindowDestroy { wid: old }, &[]);
                st.clean_pixels.remove(&old);
                st.pending_clean.remove(&old);
            }
        }
        for w in &wins {
            let slug = app_slug(&if w.bundle_id.is_empty() {
                &w.owner
            } else {
                &w.bundle_id
            });
            let desc = WindowDescriptor {
                wid: w.wid,
                pid: w.pid,
                layer: w.layer,
                x: w.x,
                y: w.y,
                width: w.width,
                height: w.height,
                scale_factor: 1.0,
                visible: true,
                focused: false,
                is_menu: w.layer >= 100,
                title: w.owner.clone(),
                owner: w.owner.clone(),
                bundle_id: w.bundle_id.clone(),
                app_id: format!("bsm-win-{slug}"),
            };
            let _ = write_message_sync(&mut writer, &HostToCompositor::WindowUpsert { desc }, &[]);
        }
        let _ = write_message_sync(
            &mut writer,
            &HostToCompositor::Restack {
                wids_bottom_to_top: new_wids,
                activate: false,
            },
            &[],
        );
    }
}

fn emit_cropped_frames(shared: &Arc<Mutex<StreamShared>>, now_ms: i64, radius: f64) {
    let mut st = shared.lock().unwrap();
    if st.compositor_writer.is_none() || st.windows.is_empty() {
        return;
    }
    let settled = (now_ms - st.stack_changed_ms) > 250;
    let windows = st.windows.clone();
    let Some(mut writer) = st.compositor_writer.as_ref().and_then(|w| w.try_clone().ok()) else {
        return;
    };
    let fb_snapshot = st.fb.clone();

    for w in windows {
        if w.width <= 0 || w.height <= 0 || w.width > 8192 || w.height > 8192 {
            continue;
        }
        let Some(stride) = (w.width as u32).checked_mul(4) else {
            continue;
        };
        let Some(mut px) = fb_snapshot.crop_bgra(w.x, w.y, w.width, w.height) else {
            continue;
        };
        if settled {
            // WSM #248 anti-ghosting: promote previous pending clean buffer only after stack settles.
            let promote = st
                .pending_clean
                .get(&w.wid)
                .filter(|p| now_ms - p.captured_at_ms >= 250)
                .map(|p| p.pixels.clone());
            if let Some(clean_px) = promote {
                st.clean_pixels.insert(w.wid, clean_px);
            }
            st.pending_clean.entry(w.wid).or_insert(PendingClean {
                pixels: px.clone(),
                captured_at_ms: now_ms,
            });
        } else {
            st.pending_clean.remove(&w.wid);
        }
        if w.layer == 0 && radius >= 1.0 {
            round_window_pixels(&mut px, w.width as usize, w.height as usize, radius);
        }
        let Ok(bgra_len) = u32::try_from(px.len()) else {
            continue;
        };
        let msg = HostToCompositor::WindowFrame {
            wid: w.wid,
            width: w.width as u32,
            height: w.height as u32,
            stride,
            dirty_x: 0,
            dirty_y: 0,
            dirty_w: w.width as u32,
            dirty_h: w.height as u32,
            bgra_len,
        };
        if write_message_sync(&mut writer, &msg, &px).is_err() {
            st.compositor_writer = None;
            break;
        }
    }
}

fn handle_compositor_msg(
    msg: CompositorToHost,
    shared: &Arc<Mutex<StreamShared>>,
    input_cv: &Arc<(Mutex<bool>, Condvar)>,
    _cfg: &Arc<Mutex<BsmConfig>>,
    _epoch: Instant,
) {
    let mut st = shared.lock().unwrap();
    let find_win = |wid: u64| st.windows.iter().find(|w| w.wid == wid).cloned();
    let sw = st.screen_w.max(640);
    let sh = st.screen_h.max(480);

    match msg {
        CompositorToHost::MouseMove { wid, x, y } => {
            if let Some(w) = find_win(wid) {
                let ax = ((w.x + x).clamp(0, sw - 1) as i64) * 32767 / ((sw - 1) as i64);
                let ay = ((w.y + y).clamp(0, sh - 1) as i64) * 32767 / ((sh - 1) as i64);
                st.input_queue.push_back(InputQueueItem::Move(format!(
                    "{{\"type\":\"abs\",\"data\":{{\"axis\":\"x\",\"value\":{ax}}}}},{{\"type\":\"abs\",\"data\":{{\"axis\":\"y\",\"value\":{ay}}}}}"
                )));
            }
        }
        CompositorToHost::MouseButton {
            wid,
            x,
            y,
            button,
            pressed,
        } => {
            if let Some(w) = find_win(wid) {
                let ax = ((w.x + x).clamp(0, sw - 1) as i64) * 32767 / ((sw - 1) as i64);
                let ay = ((w.y + y).clamp(0, sh - 1) as i64) * 32767 / ((sh - 1) as i64);
                st.input_queue.push_back(InputQueueItem::Move(format!(
                    "{{\"type\":\"abs\",\"data\":{{\"axis\":\"x\",\"value\":{ax}}}}},{{\"type\":\"abs\",\"data\":{{\"axis\":\"y\",\"value\":{ay}}}}}"
                )));
                let btn = match button {
                    2 => "right",
                    3 => "middle",
                    _ => "left",
                };
                st.input_queue.push_back(InputQueueItem::Event(format!(
                    "{{\"type\":\"btn\",\"data\":{{\"down\":{},\"button\":\"{btn}\"}}}}",
                    if pressed { "true" } else { "false" }
                )));
            }
        }
        CompositorToHost::Key { qcode, pressed, .. } => {
            if !is_safe_qcode(&qcode) {
                return;
            }
            let ev = serde_json::json!({
                "type": "key",
                "data": {
                    "down": pressed,
                    "key": { "type": "qcode", "data": qcode }
                }
            });
            st.input_queue.push_back(InputQueueItem::Event(ev.to_string()));
        }
        CompositorToHost::Scroll {
            delta_x, delta_y, ..
        } => {
            let sideways = delta_x.abs() > 0.01 && delta_y.abs() < 0.01;
            let btn = if sideways {
                if delta_x > 0.0 {
                    "wheel-down"
                } else {
                    "wheel-up"
                }
            } else if delta_y > 0.0 {
                "wheel-up"
            } else {
                "wheel-down"
            };
            if sideways {
                st.input_queue.push_back(InputQueueItem::Event(
                    "{\"type\":\"key\",\"data\":{\"down\":true,\"key\":{\"type\":\"qcode\",\"data\":\"shift\"}}}".into(),
                ));
            }
            st.input_queue.push_back(InputQueueItem::Wheel(format!(
                "{{\"type\":\"btn\",\"data\":{{\"down\":true,\"button\":\"{btn}\"}}}},{{\"type\":\"btn\",\"data\":{{\"down\":false,\"button\":\"{btn}\"}}}}"
            )));
            if sideways {
                st.input_queue.push_back(InputQueueItem::Event(
                    "{\"type\":\"key\",\"data\":{\"down\":false,\"key\":{\"type\":\"qcode\",\"data\":\"shift\"}}}".into(),
                ));
            }
        }
        CompositorToHost::FocusLost { .. } => {
            let rel = crate::qmp::released_input_events(&Default::default());
            st.input_queue.push_back(InputQueueItem::Event(rel));
        }
        CompositorToHost::WindowAction {
            action: WindowActionKind::Close,
            ..
        } => {
            // Send Cmd+W to close active macOS window cleanly.
            st.input_queue.push_back(InputQueueItem::Event(
                "{\"type\":\"key\",\"data\":{\"down\":true,\"key\":{\"type\":\"qcode\",\"data\":\"meta_l\"}}}".into(),
            ));
            st.input_queue.push_back(InputQueueItem::Event(
                "{\"type\":\"key\",\"data\":{\"down\":true,\"key\":{\"type\":\"qcode\",\"data\":\"w\"}}}".into(),
            ));
            st.input_queue.push_back(InputQueueItem::Event(
                "{\"type\":\"key\",\"data\":{\"down\":false,\"key\":{\"type\":\"qcode\",\"data\":\"w\"}}}".into(),
            ));
            st.input_queue.push_back(InputQueueItem::Event(
                "{\"type\":\"key\",\"data\":{\"down\":false,\"key\":{\"type\":\"qcode\",\"data\":\"meta_l\"}}}".into(),
            ));
        }
        CompositorToHost::ClipboardFromHost { text } => {
            set_wayland_clipboard(&text);
        }
        _ => {}
    }
    drop(st);
    let (_, cv) = &**input_cv;
    cv.notify_one();
}

fn is_safe_qcode(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 24
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn ssh_args(key: &Path, port: u16) -> Vec<String> {
    vec![
        "-i".into(),
        key.to_string_lossy().to_string(),
        "-p".into(),
        port.to_string(),
        "-o".into(),
        "IdentitiesOnly=yes".into(),
        "-o".into(),
        "BatchMode=yes".into(),
        "-o".into(),
        "StrictHostKeyChecking=no".into(),
        "-o".into(),
        "UserKnownHostsFile=/dev/null".into(),
        "-o".into(),
        "LogLevel=ERROR".into(),
        "-o".into(),
        "ConnectTimeout=10".into(),
        "wsm@127.0.0.1".into(),
    ]
}

fn set_wayland_clipboard(text: &str) {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return;
    }
    if let Ok(mut child) = Command::new("wl-copy").stdin(Stdio::piped()).spawn() {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let _ = child.wait();
    }
}

fn decode_base64_simple(input: &str) -> Option<String> {
    let lut = |c: u8| -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::new();
    let mut val = 0u32;
    let mut bits = -8i32;
    for b in input.bytes() {
        if b == b'=' {
            break;
        }
        let Some(d) = lut(b) else { continue };
        val = (val << 6) + d as u32;
        bits += 6;
        if bits >= 0 {
            out.push(((val >> bits) & 0xFF) as u8);
            bits -= 8;
        }
    }
    String::from_utf8(out).ok()
}
