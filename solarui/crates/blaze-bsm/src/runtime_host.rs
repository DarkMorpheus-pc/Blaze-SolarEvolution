//! KVM / `reims-ctl` lifecycle manager for BSM (Portadora macOS).
//!
//! Enforces:
//! - Isolated `XDG_DATA_HOME` / `XDG_CACHE_HOME` under `BsmPaths`.
//! - Safe PID verification via `/proc/<pid>/exe` before signaling or reporting running state.
//! - PipeWire audio (`-audiodev pipewire,id=snd0`), localhost-only VNC, 3 dedicated QMP sockets
//!   (`bsm-in.sock`, `bsm-cap.sock`, `qmp.sock`), `detect-zeroes=on`, `l2-cache-size=32M`.
//! - Automatic GPU fallback from `reims-vgpu` -> `vmware-svga` when hardware is below Vulkan floor.

use crate::graphics::{
    gpu_action, gpu_fault_in_log, qemu_memory_runaway, read_proc_rss_mib, toml_graphics,
    toml_logs_enabled, GpuAction, GpuFault,
};
use crate::qmp::QmpSession;
use crate::toolchain::inspect_toolchain;
use crate::{is_btrfs_filesystem, BsmConfig, BsmPaths, GraphicsMode};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeState {
    NotInstalled,
    Stopped,
    Starting,
    Ready,
    Paused,
    Stopping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeStatus {
    pub state: RuntimeState,
    pub vm_name: String,
    pub pid: Option<u32>,
    pub qmp_reachable: bool,
    pub rss_mib: u64,
    pub graphics_mode: String,
    pub display_resolution: String,
    pub cpus: u32,
    pub memory_mib: u64,
    pub ssh_port: u16,
    pub vnc_port: u16,
    pub last_gpu_fault: GpuFault,
}

pub struct RuntimeHost {
    pub paths: BsmPaths,
    pub vm_name: String,
}

impl RuntimeHost {
    pub fn new(paths: BsmPaths, vm_name: impl Into<String>) -> Self {
        Self {
            paths,
            vm_name: vm_name.into(),
        }
    }

    pub fn vm_dir(&self) -> Result<PathBuf> {
        self.paths.vm_dir(&self.vm_name)
    }

    pub fn qmp_socket(&self) -> Result<PathBuf> {
        Ok(self.vm_dir()?.join("qmp.sock"))
    }

    pub fn input_qmp_socket(&self) -> Result<PathBuf> {
        Ok(self.vm_dir()?.join("bsm-in.sock"))
    }

    pub fn capture_qmp_socket(&self) -> Result<PathBuf> {
        Ok(self.vm_dir()?.join("bsm-cap.sock"))
    }

    pub fn qemu_log_path(&self) -> Result<PathBuf> {
        let vm = self.vm_dir()?;
        let nested = vm.join("logs/qemu.log");
        if nested.is_file() || vm.join("logs").is_dir() {
            Ok(nested)
        } else {
            Ok(vm.join("qemu.log"))
        }
    }

    fn run_reims(&self, args: &[&str]) -> Result<(i32, String)> {
        let tc = inspect_toolchain(&self.paths);
        let Some(ctl) = tc.reims_ctl else {
            bail!("reims-ctl not installed. Run `bsm toolchain install` first.");
        };
        self.paths.ensure_dirs()?;
        let mut cmd = Command::new(&ctl);
        cmd.args(args)
            .env("REIMS_CTL_CONFIG_DIR", self.paths.config_dir.join("reims-ctl"))
            .env("XDG_DATA_HOME", self.paths.reims_data_home())
            .env("XDG_CACHE_HOME", self.paths.reims_cache_home());
        if let Some(ld) = crate::toolchain::compat_ld_library_path(&self.paths) {
            cmd.env("LD_LIBRARY_PATH", ld);
        }
        let out = cmd
            .output()
            .with_context(|| format!("failed to execute {}", ctl.display()))?;
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let _ = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.paths.logs_dir.join("runtime.log"))
            .and_then(|mut f| {
                use std::io::Write;
                writeln!(
                    f,
                    "reims-ctl {} -> {:?}\n{}",
                    args.join(" "),
                    out.status.code(),
                    combined
                )
            });
        Ok((out.status.code().unwrap_or(-1), combined))
    }

    /// Reads `qemu.pid` and verifies `/proc/<pid>/exe` actually belongs to `qemu-system-x86_64`.
    pub fn verified_pid(&self) -> Option<u32> {
        let pid_file = self.vm_dir().ok()?.join("qemu.pid");
        let text = fs::read_to_string(pid_file).ok()?;
        let pid: u32 = text.trim().parse().ok()?;
        if pid == 0 {
            return None;
        }
        verify_qemu_pid(pid).then_some(pid)
    }

    pub fn read_qemu_log_tail(&self, max_bytes: usize) -> String {
        let Ok(path) = self.qemu_log_path() else {
            return String::new();
        };
        let Ok(bytes) = fs::read(path) else {
            return String::new();
        };
        let start = bytes.len().saturating_sub(max_bytes);
        String::from_utf8_lossy(&bytes[start..]).to_string()
    }

    pub fn status(&self, cfg: &BsmConfig) -> RuntimeStatus {
        let vm_dir = self.vm_dir().ok();
        let vm_toml = vm_dir
            .as_ref()
            .map(|d| d.join("vm.toml"))
            .filter(|p| p.is_file());
        let toml_text = vm_toml
            .as_ref()
            .and_then(|p| fs::read_to_string(p).ok())
            .unwrap_or_default();
        let graphics_mode = if toml_text.is_empty() {
            cfg.graphics_mode.as_reims_str().to_string()
        } else {
            toml_graphics(&toml_text)
        };
        let log_tail = self.read_qemu_log_tail(64 * 1024);
        let last_gpu_fault = gpu_fault_in_log(&log_tail);

        if vm_toml.is_none() {
            return RuntimeStatus {
                state: RuntimeState::NotInstalled,
                vm_name: self.vm_name.clone(),
                pid: None,
                qmp_reachable: false,
                rss_mib: 0,
                graphics_mode,
                display_resolution: cfg.display_resolution.clone(),
                cpus: cfg.cpus,
                memory_mib: cfg.memory_mib,
                ssh_port: cfg.ssh_port,
                vnc_port: cfg.vnc_port(),
                last_gpu_fault,
            };
        }

        let Some(pid) = self.verified_pid() else {
            return RuntimeStatus {
                state: RuntimeState::Stopped,
                vm_name: self.vm_name.clone(),
                pid: None,
                qmp_reachable: false,
                rss_mib: 0,
                graphics_mode,
                display_resolution: cfg.display_resolution.clone(),
                cpus: cfg.cpus,
                memory_mib: cfg.memory_mib,
                ssh_port: cfg.ssh_port,
                vnc_port: cfg.vnc_port(),
                last_gpu_fault,
            };
        };

        let rss_mib = read_proc_rss_mib(pid).unwrap_or(0);
        let mut qmp_reachable = false;
        let mut state = RuntimeState::Starting;
        if let Ok(sock) = self.qmp_socket() {
            let mut qmp = QmpSession::new(sock, None).with_timeout(Duration::from_millis(1200));
            if let Ok(val) = qmp.query_status() {
                qmp_reachable = true;
                let ret = &val["return"];
                if ret["running"].as_bool() == Some(true) {
                    state = RuntimeState::Ready;
                } else {
                    match ret["status"].as_str().unwrap_or("") {
                        "paused" | "suspended" => state = RuntimeState::Paused,
                        "shutdown" | "finish-migrate" => state = RuntimeState::Stopping,
                        _ => state = RuntimeState::Starting,
                    }
                }
            }
        }

        RuntimeStatus {
            state,
            vm_name: self.vm_name.clone(),
            pid: Some(pid),
            qmp_reachable,
            rss_mib,
            graphics_mode,
            display_resolution: cfg.display_resolution.clone(),
            cpus: cfg.cpus,
            memory_mib: cfg.memory_mib,
            ssh_port: cfg.ssh_port,
            vnc_port: cfg.vnc_port(),
            last_gpu_fault,
        }
    }

    pub fn ensure_free_ssh_port(&self, cfg: &mut BsmConfig) -> Result<()> {
        if self.verified_pid().is_some() {
            return Ok(());
        }
        if tcp_port_free(cfg.ssh_port) {
            return Ok(());
        }
        for cand in (cfg.ssh_port.saturating_add(1))..=(cfg.ssh_port.saturating_add(64)) {
            if tcp_port_free(cand) {
                cfg.ssh_port = cand;
                cfg.save(&self.paths)?;
                let _ = self.run_reims(&["set", &self.vm_name, "--ssh-port", &cand.to_string()]);
                return Ok(());
            }
        }
        bail!("No free localhost TCP port found for SSH forwarding")
    }

    pub fn has_installer_attached(&self) -> bool {
        let Ok(vm_toml) = self.vm_dir().map(|d| d.join("vm.toml")) else {
            return false;
        };
        let Ok(text) = fs::read_to_string(vm_toml) else {
            return false;
        };
        text.lines().any(|line| {
            let trimmed = line.trim();
            trimmed
                .strip_prefix("installer")
                .and_then(|r| r.trim_start().strip_prefix('='))
                .map(|v| {
                    let clean = v.trim().trim_matches('"').trim_matches('\'');
                    !clean.is_empty()
                })
                .unwrap_or(false)
        })
    }

    /// Ejects the macOS Recovery installer image from the VM (safe while VM is running;
    /// takes effect cleanly at the next boot).
    pub fn eject_installer(&self) -> Result<String> {
        crate::require_non_root().map_err(|e| anyhow::anyhow!(e))?;
        if !self.has_installer_attached() {
            return Ok("Kurulum imajı zaten çıkarılmış.".to_string());
        }
        let (code, out) = self.run_reims(&["eject", &self.vm_name])?;
        if code != 0 {
            bail!("reims-ctl eject failed (exit {code}): {out}");
        }
        Ok(out.trim().to_string())
    }

    /// Applies the maximum-performance preset for dedicated macOS usage (takes effect at next start;
    /// never interrupts or restarts an already running VM).
    pub fn apply_max_performance_preset(
        &self,
        cfg: &mut BsmConfig,
        host_ram_mib: u64,
    ) -> Result<Vec<String>> {
        crate::require_non_root().map_err(|e| anyhow::anyhow!(e))?;
        let mut applied = Vec::new();
        let host_cpus = std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(8);

        if self.has_installer_attached() {
            let _ = self.eject_installer()?;
            applied.push("installer ejected (reims-ctl eject)".to_string());
        }

        let target_ram = recommended_memory_mib(host_ram_mib).max(cfg.memory_mib);
        if cfg.memory_mib != target_ram {
            cfg.memory_mib = target_ram;
            applied.push(format!("memory_mib={target_ram}"));
        }

        // Apple names Core i9 cleanly at 5..=8 vCPUs; keep 8 on hosts with >= 12 threads.
        let target_cpus = if host_cpus >= 12 {
            8
        } else {
            (host_cpus / 2).clamp(2, 8)
        };
        if cfg.cpus != target_cpus {
            cfg.cpus = target_cpus;
            applied.push(format!("cpus={target_cpus}"));
        }

        cfg.dedicated_fullscreen = true;
        cfg.verbose_logs = false;
        applied.push("dedicated_fullscreen=true (borderless, no -vnc BAR2 dirty-log)".to_string());
        applied.push("verbose_logs=false".to_string());

        let can_virtio = !self.has_installer_attached();
        if can_virtio && cfg.disk_controller != "virtio" {
            cfg.disk_controller = "virtio".to_string();
            applied.push("disk_controller=virtio (dedicated iothread io0)".to_string());
        }

        cfg.save(&self.paths)?;

        if self.vm_dir()?.join("vm.toml").is_file() {
            let extra = self.bsm_extra_args(cfg)?;
            let mut args = vec![
                "set".to_string(),
                self.vm_name.clone(),
                "--cpus".to_string(),
                cfg.cpus.to_string(),
                "--memory".to_string(),
                format!("{}M", cfg.memory_mib),
                "--borderless".to_string(),
                "true".to_string(),
                "--logs".to_string(),
                "false".to_string(),
                "--extra-args".to_string(),
                extra,
            ];
            if can_virtio {
                args.push("--disk-controller".to_string());
                args.push("virtio".to_string());
            }
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let (code, out) = self.run_reims(&refs)?;
            if code != 0 {
                bail!("reims-ctl set optimize failed (exit {code}): {out}");
            }
        }
        Ok(applied)
    }

    pub fn bsm_extra_args(&self, cfg: &BsmConfig) -> Result<String> {
        let d = self.vm_dir()?;
        let ds = d
            .to_string_lossy()
            .replace(',', ",,")
            .replace('\'', "'\\''");
        if cfg.dedicated_fullscreen {
            Ok(format!(
                "-qmp 'unix:{ds}/bsm-in.sock,server=on,wait=off' \
                 -qmp 'unix:{ds}/bsm-cap.sock,server=on,wait=off'"
            ))
        } else {
            Ok(format!(
                "-vnc 127.0.0.1:{},display=gfx \
                 -qmp 'unix:{ds}/bsm-in.sock,server=on,wait=off' \
                 -qmp 'unix:{ds}/bsm-cap.sock,server=on,wait=off'",
                cfg.vnc_display
            ))
        }
    }

    pub fn apply_profile(&self, cfg: &BsmConfig) -> Result<()> {
        let vm_toml = self.vm_dir()?.join("vm.toml");
        if !vm_toml.is_file() {
            return Ok(());
        }
        let all = fs::read_to_string(&vm_toml).unwrap_or_default();
        let ready = self.paths.runtime_ready_file().is_file();
        if ready && !all.contains("REIMS_VGPU_WINDOW = \"0\"") && !cfg.dedicated_fullscreen {
            let _ = self.run_reims(&["set", &self.vm_name, "--env", "REIMS_VGPU_WINDOW=0"]);
        }
        let res_env = format!("REIMS_VGPU_HEADLESS_MODE={}", cfg.display_resolution);
        let borderless_str = if cfg.dedicated_fullscreen {
            "true"
        } else {
            "false"
        };
        let logs_str = if cfg.verbose_logs { "true" } else { "false" };
        let _ = self.run_reims(&[
            "set",
            &self.vm_name,
            "--cpus",
            &cfg.cpus.to_string(),
            "--memory",
            &format!("{}M", cfg.memory_mib),
            "--resolution",
            &cfg.display_resolution,
            "--borderless",
            borderless_str,
            "--logs",
            logs_str,
            "--env",
            &res_env,
        ]);
        let want_vnc = !cfg.dedicated_fullscreen;
        let has_vnc = all.contains("-vnc");
        if !all.contains("bsm-cap.sock") || !all.contains("bsm-in.sock") || want_vnc != has_vnc {
            let extra = self.bsm_extra_args(cfg)?;
            let _ = self.run_reims(&["set", &self.vm_name, "--extra-args", &extra]);
        }
        if cfg.verbose_logs && !toml_logs_enabled(&all) {
            let _ = self.run_reims(&["set", &self.vm_name, "--logs", "true", "--log-level", "warn"]);
        }
        Ok(())
    }

    pub fn ensure_running(&self, cfg: &mut BsmConfig) -> Result<RuntimeStatus> {
        crate::require_non_root().map_err(|e| anyhow::anyhow!(e))?;
        if self.paths.setup_running_file().exists() {
            bail!("macOS setup is currently running; wait for it to finish.");
        }
        let st = self.status(cfg);
        match st.state {
            RuntimeState::NotInstalled => {
                bail!("macOS runtime is not installed. Run `bsm setup` first.");
            }
            RuntimeState::Ready | RuntimeState::Starting => return Ok(st),
            RuntimeState::Paused => {
                self.resume()?;
                return Ok(self.status(cfg));
            }
            RuntimeState::Stopped | RuntimeState::Stopping => {}
        }

        // Preserve stale PID file for diagnostics if it does not match a live QEMU process.
        let pid_path = self.vm_dir()?.join("qemu.pid");
        if self.verified_pid().is_none() && pid_path.is_file() {
            let stamp = chrono::Utc::now().timestamp();
            let _ = fs::rename(&pid_path, self.vm_dir()?.join(format!("qemu.pid.stale-{stamp}")));
        }

        self.apply_profile(cfg)?;
        self.ensure_free_ssh_port(cfg)?;

        let (code, out) = self.run_reims(&["start", &self.vm_name])?;
        if code != 0 {
            let combined = format!("{out}\n{}", self.read_qemu_log_tail(64 * 1024));
            let fault = gpu_fault_in_log(&combined);
            if fault == GpuFault::BelowFloor
                && cfg.graphics_mode == GraphicsMode::ReimsVgpu
                && gpu_action(fault, 0, false) == GpuAction::UseCompatible
            {
                let _ = self.run_reims(&["set", &self.vm_name, "--graphics", "vmware-svga"]);
                cfg.graphics_mode = GraphicsMode::VmwareSvga;
                let _ = cfg.save(&self.paths);
                let (rc2, out2) = self.run_reims(&["start", &self.vm_name])?;
                if rc2 == 0 {
                    return Ok(self.status(cfg));
                }
                bail!("Failed starting VM even on vmware-svga fallback: {out2}");
            }
            bail!("Failed starting macOS runtime (exit {code}, fault={}): {out}", fault.as_str());
        }

        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            let cur = self.status(cfg);
            if cur.pid.is_some() {
                return Ok(cur);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Ok(self.status(cfg))
    }

    pub fn pause(&self) -> Result<()> {
        let mut qmp = QmpSession::new(self.qmp_socket()?, None);
        qmp.stop_vm()
    }

    pub fn resume(&self) -> Result<()> {
        let mut qmp = QmpSession::new(self.qmp_socket()?, None);
        qmp.cont_vm()
    }

    pub fn stop(&self, force: bool) -> Result<()> {
        if !force {
            if let Ok(sock) = self.qmp_socket() {
                let mut qmp = QmpSession::new(sock, None).with_timeout(Duration::from_secs(2));
                if qmp.system_powerdown().is_ok() {
                    let deadline = Instant::now() + Duration::from_secs(12);
                    while Instant::now() < deadline {
                        if self.verified_pid().is_none() {
                            return Ok(());
                        }
                        std::thread::sleep(Duration::from_millis(300));
                    }
                }
            }
        }
        let args = if force {
            vec!["stop", &self.vm_name, "--force"]
        } else {
            vec!["stop", &self.vm_name]
        };
        let _ = self.run_reims(&args);
        Ok(())
    }

    pub fn set_graphics(&self, cfg: &mut BsmConfig, mode: GraphicsMode) -> Result<()> {
        cfg.graphics_mode = mode;
        cfg.save(&self.paths)?;
        if self.vm_dir()?.join("vm.toml").is_file() {
            let _ = self.run_reims(&["set", &self.vm_name, "--graphics", mode.as_reims_str()]);
        }
        Ok(())
    }

    /// Creates a Btrfs CoW snapshot of the VM directory if hosted on Btrfs.
    pub fn create_btrfs_snapshot(&self, label: &str) -> Result<PathBuf> {
        crate::require_non_root().map_err(|e| anyhow::anyhow!(e))?;
        let clean: String = label
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            .collect();
        if clean.is_empty() {
            bail!("Invalid snapshot label");
        }
        let vm_dir = self.vm_dir()?;
        if !vm_dir.is_dir() {
            bail!("VM directory does not exist: {}", vm_dir.display());
        }
        if !is_btrfs_filesystem(&vm_dir) {
            bail!("VM storage is not on Btrfs; CoW snapshots require Btrfs.");
        }
        if self.verified_pid().is_some() {
            bail!("Pause or stop the macOS runtime before creating a snapshot.");
        }
        let snap_root = self.paths.effective_data_root().join("snapshots");
        fs::create_dir_all(&snap_root)?;
        // Match the VM directory's Btrfs `nocow` (+C) flag so `--reflink=always` succeeds
        // cleanly instead of returning EINVAL when cloning `+C` files into a CoW directory.
        let _ = crate::apply_btrfs_nocow(&snap_root);
        let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S");
        let dest = snap_root.join(format!("{}-{clean}-{ts}", self.vm_name));
        let status = Command::new("cp")
            .args(["-a", "--reflink=always"])
            .arg(&vm_dir)
            .arg(&dest)
            .status()
            .context("failed to create Btrfs reflink snapshot")?;
        if !status.success() {
            let _ = fs::remove_dir_all(&dest);
            bail!("Btrfs reflink snapshot failed (exit {status})");
        }
        Ok(dest)
    }

    /// Evaluates whether the running QEMU process needs intervention due to runaway RSS or GPU loss.
    pub fn check_watchdog(&self, host_physical_mib: u64, gpu_losses: u32) -> (GpuAction, bool) {
        let log = self.read_qemu_log_tail(128 * 1024);
        let fault = gpu_fault_in_log(&log);
        let action = gpu_action(fault, gpu_losses, false);
        let runaway = self
            .verified_pid()
            .and_then(read_proc_rss_mib)
            .is_some_and(|rss| qemu_memory_runaway(rss, host_physical_mib));
        (action, runaway)
    }
}

/// Computes recommended VM RAM allocation based on total host physical memory.
pub fn recommended_memory_mib(host_ram_mib: u64) -> u64 {
    if host_ram_mib >= 48_000 {
        16_384
    } else if host_ram_mib >= 28_000 {
        12_288
    } else if host_ram_mib >= 15_000 {
        8_192
    } else {
        6_144
    }
}

/// Returns true if `pid`'s executable symlink resolves to a `qemu-system-*` binary.
pub fn verify_qemu_pid(pid: u32) -> bool {
    let exe_path = Path::new("/proc").join(pid.to_string()).join("exe");
    let Ok(target) = fs::read_link(exe_path) else {
        return false;
    };
    let name = target
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    name.starts_with("qemu-system-")
}

fn tcp_port_free(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_qemu_pid_rejects_self() {
        assert!(!verify_qemu_pid(std::process::id()));
        assert!(!verify_qemu_pid(0));
    }

    #[test]
    fn bsm_extra_args_escapes_quotes_and_commas() {
        let paths = BsmPaths::from_roots(
            PathBuf::from("/tmp/it's,dir/data"),
            PathBuf::from("/tmp/it's,dir/cache"),
            PathBuf::from("/tmp/it's,dir/config"),
            PathBuf::from("/tmp/it's,dir/run"),
        );
        let host = RuntimeHost::new(paths, "macos");
        let mut cfg = BsmConfig::default();
        let args = host.bsm_extra_args(&cfg).unwrap();
        assert!(args.contains("it'\\''s,,dir"), "unexpected args: {args}");
        assert!(args.contains("-vnc 127.0.0.1:15,display=gfx"));
        assert!(args.contains("bsm-in.sock"));
        assert!(args.contains("bsm-cap.sock"));
        assert!(!args.contains("/qmp.sock"), "must not collide with reims-ctl qmp.sock: {args}");

        cfg.dedicated_fullscreen = true;
        let fs_args = host.bsm_extra_args(&cfg).unwrap();
        assert!(!fs_args.contains("-vnc"), "dedicated fullscreen must omit -vnc: {fs_args}");
        assert!(fs_args.contains("bsm-in.sock"));
        assert!(fs_args.contains("bsm-cap.sock"));
    }

    #[test]
    fn recommended_memory_mib_scales_with_host_ram() {
        assert_eq!(recommended_memory_mib(63_918), 16_384);
        assert_eq!(recommended_memory_mib(32_000), 12_288);
        assert_eq!(recommended_memory_mib(16_000), 8_192);
        assert_eq!(recommended_memory_mib(8_000), 6_144);
    }
}
