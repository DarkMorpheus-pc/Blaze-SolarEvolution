//! `bsmd` local control daemon using a `0600` UNIX domain socket with `SO_PEERCRED`
//! UID verification (eliminates DNS rebinding and cross-site HTTP attacks completely).

use crate::apps::{install_package_file, sync_desktop_entries, AppRegistry};
use crate::host_probe::run_host_doctor;
use crate::provisioner::{
    ensure_runtime_password, save_runtime_password, start_setup, ProvSnapshot, SetupOptions,
};
use crate::runtime_host::RuntimeHost;
use crate::streamer::WindowStreamer;
use crate::toolchain::{inspect_toolchain, install_prebuilt_toolchain};
use crate::webdav::WebDavServer;
use crate::{BsmConfig, BsmPaths, GraphicsMode, BSM_VERSION};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc as tokio_mpsc, watch};

enum WebDavCmd {
    Sync(BsmConfig, std::sync::mpsc::Sender<Result<Option<u16>>>),
    Stop(std::sync::mpsc::Sender<()>),
}

const MAX_DAEMON_REQ_BYTES: u64 = 256 * 1024;
const MAX_DAEMON_CLIENTS: usize = 32;

struct ClientSlotGuard(Arc<AtomicUsize>);

impl Drop for ClientSlotGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonRequest {
    pub cmd: String,
    #[serde(default)]
    pub args: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonResponse {
    pub ok: bool,
    #[serde(default)]
    pub data: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Verifies via kernel `SO_PEERCRED` that the connected UNIX socket peer has the same UID.
pub fn verify_peer_uid(stream: &UnixStream) -> bool {
    let fd = stream.as_raw_fd();
    let mut cred = libc::ucred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `fd` is a valid AF_UNIX stream socket and `cred`/`len` match `ucred`.
    let rc = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut len,
        )
    };
    rc == 0 && cred.uid == crate::current_euid()
}

pub struct DaemonState {
    pub paths: BsmPaths,
    pub cfg: Mutex<BsmConfig>,
    pub streamer: WindowStreamer,
    pub webdav_port: Arc<Mutex<Option<u16>>>,
    pub webdav_token: String,
    pub shutdown_tx: watch::Sender<bool>,
    webdav_cmd_tx: Option<tokio_mpsc::UnboundedSender<WebDavCmd>>,
}

fn ensure_webdav_token(paths: &BsmPaths) -> Result<String> {
    use std::io::{Read, Write};
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let token_path = paths.state_dir.join("webdav-token");
    if let Ok(existing) = fs::read_to_string(&token_path) {
        let t = existing.trim();
        if t.len() >= 24 {
            return Ok(t.to_string());
        }
    }
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut raw = [0u8; 32];
    fs::File::open("/dev/urandom")?.read_exact(&mut raw)?;
    let tok: String = raw
        .iter()
        .map(|b| ALPHABET[(*b as usize) % ALPHABET.len()] as char)
        .collect();
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&token_path)?;
    f.set_permissions(fs::Permissions::from_mode(0o600))?;
    f.write_all(tok.as_bytes())?;
    f.sync_all()?;
    Ok(tok)
}

impl DaemonState {
    pub fn new(paths: BsmPaths) -> Result<(Arc<Self>, watch::Receiver<bool>)> {
        Self::new_with_webdav_ctrl(paths, None)
    }

    fn new_with_webdav_ctrl(
        paths: BsmPaths,
        webdav_cmd_tx: Option<tokio_mpsc::UnboundedSender<WebDavCmd>>,
    ) -> Result<(Arc<Self>, watch::Receiver<bool>)> {
        paths.ensure_dirs()?;
        let cfg = BsmConfig::load(&paths);
        let webdav_token = ensure_webdav_token(&paths)?;
        let streamer = WindowStreamer::new(paths.clone(), cfg.clone());
        let (tx, rx) = watch::channel(false);
        Ok((
            Arc::new(Self {
                paths,
                cfg: Mutex::new(cfg),
                streamer,
                webdav_port: Arc::new(Mutex::new(None)),
                webdav_token,
                shutdown_tx: tx,
                webdav_cmd_tx,
            }),
            rx,
        ))
    }

    fn sync_webdav(&self, cfg: &BsmConfig) -> Result<Option<u16>> {
        let Some(ref tx) = self.webdav_cmd_tx else {
            return Ok(*self.webdav_port.lock().unwrap());
        };
        let (reply_tx, reply_rx) = std::sync::mpsc::channel();
        tx.send(WebDavCmd::Sync(cfg.clone(), reply_tx))
            .map_err(|_| anyhow::anyhow!("WebDAV supervisor channel closed"))?;
        reply_rx
            .recv_timeout(Duration::from_secs(10))
            .context("timed out waiting for WebDAV server state sync")?
    }

    fn stop_webdav(&self) {
        if let Some(ref tx) = self.webdav_cmd_tx {
            let (reply_tx, reply_rx) = std::sync::mpsc::channel();
            if tx.send(WebDavCmd::Stop(reply_tx)).is_ok() {
                let _ = reply_rx.recv_timeout(Duration::from_secs(5));
            }
        }
    }

    pub fn dispatch(&self, req: &DaemonRequest) -> DaemonResponse {
        match self.dispatch_inner(req) {
            Ok(data) => DaemonResponse {
                ok: true,
                data,
                error: None,
            },
            Err(e) => DaemonResponse {
                ok: false,
                data: Value::Null,
                error: Some(format!("{e:#}")),
            },
        }
    }

    fn dispatch_inner(&self, req: &DaemonRequest) -> Result<Value> {
        match req.cmd.as_str() {
            "ping" => Ok(json!({ "service": "bsmd", "version": BSM_VERSION })),
            "status" => {
                let cfg = self.cfg.lock().unwrap().clone();
                let host = RuntimeHost::new(self.paths.clone(), &cfg.vm_name);
                let rt = host.status(&cfg);
                let tc = inspect_toolchain(&self.paths);
                let setup = ProvSnapshot::load(&self.paths);
                let webdav_port = *self.webdav_port.lock().unwrap();
                Ok(json!({
                    "version": BSM_VERSION,
                    "runtime": rt,
                    "toolchain": tc,
                    "setup": setup,
                    "config": cfg,
                    "webdav_port": webdav_port,
                    "streaming": self.streamer.is_running(),
                }))
            }
            "doctor" => Ok(serde_json::to_value(run_host_doctor(&self.paths))?),
            "toolchain_status" => Ok(serde_json::to_value(inspect_toolchain(&self.paths))?),
            "toolchain_install" => {
                let mut log = Vec::new();
                let tc = install_prebuilt_toolchain(&self.paths, |m| log.push(m.to_string()))?;
                Ok(json!({ "toolchain": tc, "log": log }))
            }
            "setup_status" => Ok(serde_json::to_value(ProvSnapshot::load(&self.paths))?),
            "setup_start" => {
                let mut cfg = self.cfg.lock().unwrap().clone();
                let opts = SetupOptions {
                    macos_version: req.args["macos_version"].as_str().map(String::from),
                    offline_installer_img: req.args["offline_installer_img"]
                        .as_str()
                        .map(PathBuf::from),
                    storage_dir: req.args["storage_dir"].as_str().map(PathBuf::from),
                };
                let snap = start_setup(&self.paths, &mut cfg, &opts)?;
                *self.cfg.lock().unwrap() = cfg;
                Ok(serde_json::to_value(snap)?)
            }
            "vm_start" => {
                let mut cfg = self.cfg.lock().unwrap().clone();
                let host = RuntimeHost::new(self.paths.clone(), &cfg.vm_name);
                let st = host.ensure_running(&mut cfg)?;
                *self.cfg.lock().unwrap() = cfg.clone();
                self.streamer.update_config(cfg);
                let _ = self.streamer.start();
                Ok(serde_json::to_value(st)?)
            }
            "vm_stop" => {
                let force = req.args["force"].as_bool().unwrap_or(false);
                let vm_name = self.cfg.lock().unwrap().vm_name.clone();
                self.streamer.stop();
                RuntimeHost::new(self.paths.clone(), vm_name).stop(force)?;
                Ok(json!({ "stopped": true, "force": force }))
            }
            "vm_pause" => {
                let vm_name = self.cfg.lock().unwrap().vm_name.clone();
                RuntimeHost::new(self.paths.clone(), vm_name).pause()?;
                Ok(json!({ "paused": true }))
            }
            "vm_resume" => {
                let vm_name = self.cfg.lock().unwrap().vm_name.clone();
                RuntimeHost::new(self.paths.clone(), vm_name).resume()?;
                Ok(json!({ "resumed": true }))
            }
            "set_config" => {
                let mut cfg = self.cfg.lock().unwrap().clone();
                if let Some(cpus) = req.args["cpus"].as_u64() {
                    cfg.cpus = (cpus as u32).clamp(1, 64);
                }
                if let Some(mem) = req.args["memory_mib"].as_u64() {
                    cfg.memory_mib = mem.max(2048);
                }
                if let Some(res) = req.args["display_resolution"].as_str() {
                    crate::validate_resolution(res)?;
                    cfg.display_resolution = res.to_string();
                }
                if let Some(g) = req.args["graphics_mode"].as_str() {
                    let mode = GraphicsMode::parse(g)
                        .with_context(|| format!("Unknown graphics mode: {g}"))?;
                    RuntimeHost::new(self.paths.clone(), &cfg.vm_name)
                        .set_graphics(&mut cfg, mode)?;
                }
                if let Some(cc) = req.args["ctrl_as_command"].as_bool() {
                    cfg.ctrl_as_command = cc;
                }
                let mut webdav_changed = false;
                if let Some(wd) = req.args["webdav_enabled"].as_bool() {
                    if cfg.webdav_enabled != wd {
                        webdav_changed = true;
                    }
                    cfg.webdav_enabled = wd;
                }
                if !req.args["webdav_port"].is_null() {
                    let raw_port = req.args["webdav_port"]
                        .as_u64()
                        .context("invalid webdav_port (must be an integer 0..=65535)")?;
                    let p = u16::try_from(raw_port)
                        .map_err(|_| anyhow::anyhow!("webdav_port {raw_port} out of valid range 0..=65535"))?;
                    if cfg.webdav_port != p {
                        webdav_changed = true;
                    }
                    cfg.webdav_port = p;
                }
                if webdav_changed {
                    // Apply runtime bind/stop BEFORE persisting so a failed bind (e.g. EADDRINUSE)
                    // never leaves broken config on disk or kills an already-working listener.
                    self.sync_webdav(&cfg)?;
                }
                cfg.save(&self.paths)?;
                *self.cfg.lock().unwrap() = cfg.clone();
                self.streamer.update_config(cfg.clone());
                Ok(serde_json::to_value(cfg)?)
            }
            "list_apps" => {
                let reg = AppRegistry::load(&self.paths);
                Ok(serde_json::to_value(reg.merged_catalog())?)
            }
            "sync_shortcuts" => {
                let reg = AppRegistry::load(&self.paths);
                let apps = reg.merged_catalog();
                let (written, pruned) = sync_desktop_entries(
                    &self.paths.user_applications_dir(),
                    &self.paths.icons_dir,
                    "/usr/bin/bsmlaunch",
                    &apps,
                )?;
                Ok(json!({ "written": written, "pruned": pruned }))
            }
            "launch_app" => {
                let app = req.args["app"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .context("missing 'app' argument")?;
                let mut cfg = self.cfg.lock().unwrap().clone();
                let host = RuntimeHost::new(self.paths.clone(), &cfg.vm_name);
                host.ensure_running(&mut cfg)?;
                *self.cfg.lock().unwrap() = cfg.clone();
                self.streamer.update_config(cfg);
                let _ = self.streamer.start();
                self.streamer.open_app(app)?;
                Ok(json!({ "launched": app }))
            }
            "install_app" => {
                let file = req.args["file"]
                    .as_str()
                    .map(PathBuf::from)
                    .context("missing 'file' argument")?;
                let ssh_port = self.cfg.lock().unwrap().ssh_port;
                let log = install_package_file(&self.paths, ssh_port, &file)?;
                Ok(json!({ "installed": file.display().to_string(), "log": log }))
            }
            "password_get" => {
                let pw = ensure_runtime_password(&self.paths)?;
                Ok(json!({ "password": pw }))
            }
            "password_set" => {
                let pw = req.args["password"]
                    .as_str()
                    .context("missing 'password' argument")?;
                save_runtime_password(&self.paths, pw)?;
                Ok(json!({ "saved": true }))
            }
            "snapshot_create" => {
                let label = req.args["label"].as_str().unwrap_or("manual");
                let vm_name = self.cfg.lock().unwrap().vm_name.clone();
                let dest = RuntimeHost::new(self.paths.clone(), vm_name)
                    .create_btrfs_snapshot(label)?;
                Ok(json!({ "snapshot": dest.display().to_string() }))
            }
            "webdav_status" => {
                let port = *self.webdav_port.lock().unwrap();
                let cfg = self.cfg.lock().unwrap().clone();
                Ok(json!({
                    "enabled": cfg.webdav_enabled,
                    "port": port,
                    "auth_user": "bsm",
                    "auth_token": self.webdav_token,
                    "guest_url": port.map(|p| format!("http://bsm:{}@10.0.2.2:{p}/", self.webdav_token)),
                    "shared_folders": cfg.shared_folders,
                }))
            }
            "webdav_reload" => {
                let reloaded = BsmConfig::load(&self.paths);
                *self.cfg.lock().unwrap() = reloaded.clone();
                self.streamer.update_config(reloaded.clone());
                let port = self.sync_webdav(&reloaded)?;
                Ok(json!({
                    "enabled": reloaded.webdav_enabled,
                    "port": port,
                    "auth_user": "bsm",
                    "auth_token": self.webdav_token,
                    "guest_url": port.map(|p| format!("http://bsm:{}@10.0.2.2:{p}/", self.webdav_token)),
                    "shared_folders": reloaded.shared_folders,
                }))
            }
            "shutdown_daemon" => {
                self.streamer.stop();
                self.stop_webdav();
                let _ = self.shutdown_tx.send(true);
                Ok(json!({ "shutting_down": true }))
            }
            other => bail!("unknown daemon command: '{other}'"),
        }
    }
}

/// Runs `bsmd` in the foreground until `shutdown_daemon` is requested or signal terminates it.
pub async fn run_daemon(paths: BsmPaths) -> Result<()> {
    crate::require_non_root().map_err(|e| anyhow::anyhow!(e))?;
    run_daemon_server(paths).await
}

async fn run_daemon_server(paths: BsmPaths) -> Result<()> {
    paths.ensure_dirs()?;

    if paths.control_socket.exists() {
        // Check if another live daemon already responds.
        if daemon_call(&paths, "ping", json!({})).is_ok() {
            bail!("bsmd is already running at {}", paths.control_socket.display());
        }
        let _ = fs::remove_file(&paths.control_socket);
    }

    let (wd_cmd_tx, mut wd_cmd_rx) = tokio_mpsc::unbounded_channel::<WebDavCmd>();
    let (state, shutdown_rx) = DaemonState::new_with_webdav_ctrl(paths.clone(), Some(wd_cmd_tx))?;

    let wd_port_arc = state.webdav_port.clone();
    let wd_token = state.webdav_token.clone();
    let webdav_supervisor = tokio::spawn(async move {
        let mut active: Option<(u16, watch::Sender<bool>, tokio::task::JoinHandle<()>)> = None;
        while let Some(cmd) = wd_cmd_rx.recv().await {
            match cmd {
                WebDavCmd::Stop(reply) => {
                    if let Some((_, tx, h)) = active.take() {
                        let _ = tx.send(true);
                        let _ = h.await;
                    }
                    *wd_port_arc.lock().unwrap() = None;
                    let _ = reply.send(());
                }
                WebDavCmd::Sync(cfg, reply) => {
                    let active_folders: Vec<_> = cfg
                        .shared_folders
                        .iter()
                        .filter(|f| !f.disabled)
                        .cloned()
                        .collect();
                    if !cfg.webdav_enabled || active_folders.is_empty() {
                        if let Some((_, tx, h)) = active.take() {
                            let _ = tx.send(true);
                            let _ = h.await;
                        }
                        *wd_port_arc.lock().unwrap() = None;
                        let _ = reply.send(Ok(None));
                        continue;
                    }

                    // If we are re-binding to the exact same fixed port currently held by us,
                    // we must stop our own listener first; otherwise bind the new listener FIRST
                    // so a bind error (EADDRINUSE) leaves the existing working listener alive.
                    let same_fixed_port = active
                        .as_ref()
                        .is_some_and(|(p, _, _)| cfg.webdav_port != 0 && *p == cfg.webdav_port);
                    if same_fixed_port {
                        if let Some((_, tx, h)) = active.take() {
                            let _ = tx.send(true);
                            let _ = h.await;
                        }
                        *wd_port_arc.lock().unwrap() = None;
                    }

                    let (tx, rx) = watch::channel(false);
                    let res = match WebDavServer::start(
                        cfg.webdav_port,
                        active_folders,
                        Some(wd_token.clone()),
                        rx,
                    )
                    .await
                    {
                        Ok((port, handle)) => {
                            if let Some((_, old_tx, old_h)) = active.take() {
                                let _ = old_tx.send(true);
                                let _ = old_h.await;
                            }
                            *wd_port_arc.lock().unwrap() = Some(port);
                            active = Some((port, tx, handle));
                            Ok(Some(port))
                        }
                        Err(e) => Err(e),
                    };
                    let _ = reply.send(res);
                }
            }
        }
        if let Some((_, tx, h)) = active.take() {
            let _ = tx.send(true);
            let _ = h.await;
        }
        *wd_port_arc.lock().unwrap() = None;
    });

    // Start WebDAV server if enabled at boot.
    {
        let cfg_snap = state.cfg.lock().unwrap().clone();
        if let Some(ref tx) = state.webdav_cmd_tx {
            let (reply_tx, _reply_rx) = std::sync::mpsc::channel();
            let _ = tx.send(WebDavCmd::Sync(cfg_snap, reply_tx));
        }
    }

    let listener = UnixListener::bind(&paths.control_socket).with_context(|| {
        format!(
            "failed to bind bsmd socket {}",
            paths.control_socket.display()
        )
    })?;
    fs::set_permissions(&paths.control_socket, fs::Permissions::from_mode(0o600))?;
    let _ = fs::write(&paths.daemon_pid_file, std::process::id().to_string());
    let _ = listener.set_nonblocking(true);

    let active_clients = Arc::new(AtomicUsize::new(0));

    while !*shutdown_rx.borrow() {
        match listener.accept() {
            Ok((stream, _)) => {
                if !verify_peer_uid(&stream) {
                    continue;
                }
                let prev = active_clients.fetch_add(1, Ordering::AcqRel);
                if prev >= MAX_DAEMON_CLIENTS {
                    active_clients.fetch_sub(1, Ordering::AcqRel);
                    continue;
                }
                let _ = stream.set_nonblocking(false);
                let st = state.clone();
                let slot_guard = ClientSlotGuard(active_clients.clone());
                std::thread::spawn(move || {
                    let _slot = slot_guard;
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
                    let mut r = BufReader::new(match stream.try_clone() {
                        Ok(c) => c,
                        Err(_) => return,
                    })
                    .take(MAX_DAEMON_REQ_BYTES);
                    let mut w = stream;
                    let mut line = String::new();
                    let n = r.read_line(&mut line).ok().unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    let resp = if line.len() as u64 >= MAX_DAEMON_REQ_BYTES && !line.ends_with('\n') {
                        DaemonResponse {
                            ok: false,
                            data: Value::Null,
                            error: Some("request exceeds maximum allowed size".to_string()),
                        }
                    } else {
                        match serde_json::from_str::<DaemonRequest>(line.trim()) {
                            Ok(req) => st.dispatch(&req),
                            Err(e) => DaemonResponse {
                                ok: false,
                                data: Value::Null,
                                error: Some(format!("invalid request JSON: {e}")),
                            },
                        }
                    };
                    if let Ok(mut out) = serde_json::to_vec(&resp) {
                        out.push(b'\n');
                        let _ = w.write_all(&out);
                        let _ = w.flush();
                    }
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(e) => {
                let _ = state.shutdown_tx.send(true);
                let _ = fs::remove_file(&paths.control_socket);
                let _ = fs::remove_file(&paths.daemon_pid_file);
                return Err(e.into());
            }
        }
    }

    state.streamer.stop();
    if let Some(ref tx) = state.webdav_cmd_tx {
        let (reply_tx, _reply_rx) = std::sync::mpsc::channel();
        let _ = tx.send(WebDavCmd::Stop(reply_tx));
    }
    drop(state);
    let _ = webdav_supervisor.await;
    let _ = fs::remove_file(&paths.control_socket);
    let _ = fs::remove_file(&paths.daemon_pid_file);
    Ok(())
}

/// Sends a single JSON-RPC request to a running `bsmd` over its `SO_PEERCRED`-guarded UNIX socket.
pub fn daemon_call(paths: &BsmPaths, cmd: &str, args: Value) -> Result<DaemonResponse> {
    let mut stream = UnixStream::connect(&paths.control_socket).with_context(|| {
        format!(
            "cannot connect to bsmd at {}",
            paths.control_socket.display()
        )
    })?;
    if !verify_peer_uid(&stream) {
        bail!("refusing bsmd socket owned by a different UID");
    }
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let req = DaemonRequest {
        cmd: cmd.to_string(),
        args,
    };
    let mut encoded = serde_json::to_vec(&req)?;
    encoded.push(b'\n');
    stream.write_all(&encoded)?;
    stream.flush()?;

    let mut r = BufReader::new(stream);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let resp: DaemonResponse = serde_json::from_str(line.trim())
        .with_context(|| format!("invalid bsmd reply: {line}"))?;
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn daemon_unix_socket_so_peercred_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = BsmPaths::from_roots(
            tmp.path().join("data"),
            tmp.path().join("cache"),
            tmp.path().join("config"),
            tmp.path().join("run"),
        );
        let p_srv = paths.clone();
        let handle = tokio::spawn(async move { run_daemon_server(p_srv).await });

        // Wait for socket to come up.
        let mut ready = false;
        for _ in 0..40 {
            if paths.control_socket.exists() {
                ready = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(ready, "bsmd socket did not appear");

        let p_cli = paths.clone();
        let ping = tokio::task::spawn_blocking(move || daemon_call(&p_cli, "ping", json!({})))
            .await
            .unwrap()
            .unwrap();
        assert!(ping.ok);
        assert_eq!(ping.data["service"], "bsmd");

        let p_cli = paths.clone();
        let status = tokio::task::spawn_blocking(move || daemon_call(&p_cli, "status", json!({})))
            .await
            .unwrap()
            .unwrap();
        assert!(status.ok);
        assert_eq!(status.data["runtime"]["state"], "not_installed");

        let p_cli = paths.clone();
        let apps = tokio::task::spawn_blocking(move || daemon_call(&p_cli, "list_apps", json!({})))
            .await
            .unwrap()
            .unwrap();
        assert!(apps.ok);
        assert!(!apps.data.as_array().unwrap().is_empty());

        let p_cli = paths.clone();
        let stop =
            tokio::task::spawn_blocking(move || daemon_call(&p_cli, "shutdown_daemon", json!({})))
                .await
                .unwrap()
                .unwrap();
        assert!(stop.ok);

        handle.await.unwrap().unwrap();
        assert!(!paths.control_socket.exists());
    }

    #[tokio::test]
    async fn daemon_webdav_toggle_starts_and_stops_listener() {
        let tmp = tempfile::tempdir().unwrap();
        let share_dir = tmp.path().join("share");
        std::fs::create_dir_all(&share_dir).unwrap();
        let paths = BsmPaths::from_roots(
            tmp.path().join("data"),
            tmp.path().join("cache"),
            tmp.path().join("config"),
            tmp.path().join("run"),
        );
        paths.ensure_dirs().unwrap();
        let cfg = BsmConfig {
            webdav_enabled: true,
            webdav_port: 0,
            shared_folders: vec![crate::SharedFolderEntry {
                alias: "Share".into(),
                host_path: share_dir,
                readonly: false,
                disabled: false,
            }],
            ..Default::default()
        };
        cfg.save(&paths).unwrap();

        let p_srv = paths.clone();
        let handle = tokio::spawn(async move { run_daemon_server(p_srv).await });

        for _ in 0..40 {
            if paths.control_socket.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }

        // Wait briefly for initial async WebDAV startup.
        let mut initial_port = None;
        for _ in 0..20 {
            let p_cli = paths.clone();
            let wd = tokio::task::spawn_blocking(move || {
                daemon_call(&p_cli, "webdav_status", json!({}))
            })
            .await
            .unwrap()
            .unwrap();
            if let Some(p) = wd.data["port"].as_u64() {
                initial_port = Some(p as u16);
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let port1 = initial_port.expect("WebDAV server did not bind on daemon startup");
        assert!(
            tokio::net::TcpStream::connect(("127.0.0.1", port1))
                .await
                .is_ok(),
            "expected WebDAV listener to accept TCP on port {port1}"
        );

        // Disable WebDAV via set_config -> listener MUST actually shut down.
        let p_cli = paths.clone();
        let off = tokio::task::spawn_blocking(move || {
            daemon_call(&p_cli, "set_config", json!({ "webdav_enabled": false }))
        })
        .await
        .unwrap()
        .unwrap();
        assert!(off.ok, "set_config disable failed: {:?}", off.error);

        let p_cli = paths.clone();
        let wd_off = tokio::task::spawn_blocking(move || {
            daemon_call(&p_cli, "webdav_status", json!({}))
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(wd_off.data["enabled"], false);
        assert!(wd_off.data["port"].is_null());
        assert!(
            tokio::net::TcpStream::connect(("127.0.0.1", port1))
                .await
                .is_err(),
            "WebDAV listener STILL accepted connections on port {port1} after disable!"
        );

        // Re-enable WebDAV via set_config -> listener MUST restart and accept connections.
        let p_cli = paths.clone();
        let on = tokio::task::spawn_blocking(move || {
            daemon_call(&p_cli, "set_config", json!({ "webdav_enabled": true }))
        })
        .await
        .unwrap()
        .unwrap();
        assert!(on.ok, "set_config enable failed: {:?}", on.error);

        let p_cli = paths.clone();
        let wd_on = tokio::task::spawn_blocking(move || {
            daemon_call(&p_cli, "webdav_status", json!({}))
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(wd_on.data["enabled"], true);
        let port2 = wd_on.data["port"]
            .as_u64()
            .expect("WebDAV port missing after re-enable") as u16;
        assert!(
            tokio::net::TcpStream::connect(("127.0.0.1", port2))
                .await
                .is_ok(),
            "expected restarted WebDAV listener on port {port2}"
        );

        let p_cli = paths.clone();
        let stop = tokio::task::spawn_blocking(move || {
            daemon_call(&p_cli, "shutdown_daemon", json!({}))
        })
        .await
        .unwrap()
        .unwrap();
        assert!(stop.ok);
        handle.await.unwrap().unwrap();
    }
}
