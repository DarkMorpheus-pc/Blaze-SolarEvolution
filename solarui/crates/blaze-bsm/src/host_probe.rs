//! Host environment doctor for BSM (Linux kernel, KVM, `/dev/udmabuf`, Vulkan GPUs,
//! `vm.max_map_count`, SELinux, storage type, free space, and required tools).

use crate::{is_btrfs_filesystem, toolchain::inspect_toolchain, BsmPaths};
use serde::{Deserialize, Serialize};
use std::ffi::CStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OverallStatus {
    Ready,
    NeedsToolchain,
    Degraded,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GpuType {
    Discrete,
    Integrated,
    Cpu,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VulkanGpuInfo {
    pub index: usize,
    pub vendor_id: String,
    pub device_id: String,
    pub device_type: GpuType,
    pub device_name: String,
    pub api_version: String,
    pub driver_name: String,
    pub driver_info: String,
    pub meets_vulkan_1_3: bool,
    pub recommended_for_reims: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorCheck {
    pub id: String,
    pub label: String,
    pub status: CheckStatus,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolPresence {
    pub name: String,
    pub found: bool,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostDoctorReport {
    pub kernel_version: String,
    pub kernel_major_minor: (u32, u32),
    pub kernel_ok: bool,
    pub arch: String,
    pub kvm_available: bool,
    pub kvm_rw: bool,
    pub udmabuf_available: bool,
    pub udmabuf_rw: bool,
    pub host_ram_mib: u64,
    pub host_cpus: u32,
    pub vm_max_map_count: u64,
    pub live_iso_detected: bool,
    pub selinux_mode: String,
    pub storage_path: String,
    pub storage_free_gib: f64,
    pub storage_is_btrfs: bool,
    pub gpus: Vec<VulkanGpuInfo>,
    pub tools: Vec<ToolPresence>,
    pub checks: Vec<DoctorCheck>,
    pub recommendations: Vec<String>,
    pub overall_status: OverallStatus,
}

/// Parses a Linux kernel release string (e.g. `"7.3.8-300.fc45.x86_64"`) into `(major, minor)`.
pub fn parse_kernel_release(rel: &str) -> (u32, u32) {
    let mut parts = rel.trim().split(['.', '-', '_']);
    let major = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    (major, minor)
}

/// Returns true if `(major, minor)` meets `reims-vgpu`'s Linux >= 7.2 DMA-safety requirement.
pub fn kernel_meets_reims_floor(mm: (u32, u32)) -> bool {
    mm.0 > 7 || (mm.0 == 7 && mm.1 >= 2)
}

/// Parses a Vulkan API version string (e.g. `"1.4.357"`) and returns true if `>= 1.3`.
pub fn is_vulkan_1_3_or_newer(api: &str) -> bool {
    let mut it = api.trim().split('.');
    let major: u32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor: u32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    major > 1 || (major == 1 && minor >= 3)
}

/// Parses `vulkaninfo --summary` output into structured GPU descriptors.
pub fn parse_vulkaninfo_summary(stdout: &str) -> Vec<VulkanGpuInfo> {
    let mut out = Vec::new();
    let mut current: Option<VulkanGpuInfo> = None;

    let flush = |cur: &mut Option<VulkanGpuInfo>, out: &mut Vec<VulkanGpuInfo>| {
        if let Some(mut g) = cur.take() {
            g.meets_vulkan_1_3 = is_vulkan_1_3_or_newer(&g.api_version);
            g.recommended_for_reims = g.meets_vulkan_1_3
                && matches!(g.device_type, GpuType::Discrete | GpuType::Integrated);
            if !g.device_name.is_empty() {
                out.push(g);
            }
        }
    };

    let mut in_devices = false;
    for raw in stdout.lines() {
        let line = raw.trim();
        if line == "Devices:" {
            in_devices = true;
            continue;
        }
        if !in_devices {
            continue;
        }
        if line.starts_with("GPU") && line.ends_with(':') {
            flush(&mut current, &mut out);
            let idx = line
                .trim_start_matches("GPU")
                .trim_end_matches(':')
                .parse()
                .unwrap_or(out.len());
            current = Some(VulkanGpuInfo {
                index: idx,
                vendor_id: String::new(),
                device_id: String::new(),
                device_type: GpuType::Other,
                device_name: String::new(),
                api_version: String::new(),
                driver_name: String::new(),
                driver_info: String::new(),
                meets_vulkan_1_3: false,
                recommended_for_reims: false,
            });
            continue;
        }
        let Some(ref mut g) = current else {
            continue;
        };
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "apiVersion" => g.api_version = val.to_string(),
                "vendorID" => g.vendor_id = val.to_string(),
                "deviceID" => g.device_id = val.to_string(),
                "deviceName" => g.device_name = val.to_string(),
                "driverName" => g.driver_name = val.to_string(),
                "driverInfo" => g.driver_info = val.to_string(),
                "deviceType" => {
                    g.device_type = if val.contains("DISCRETE") {
                        GpuType::Discrete
                    } else if val.contains("INTEGRATED") {
                        GpuType::Integrated
                    } else if val.contains("CPU") {
                        GpuType::Cpu
                    } else {
                        GpuType::Other
                    };
                }
                _ => {}
            }
        }
    }
    flush(&mut current, &mut out);
    out
}

/// Parses `MemTotal:` from `/proc/meminfo` in MiB.
pub fn parse_meminfo_total_mib(meminfo: &str) -> u64 {
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kb: u64 = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            return kb / 1024;
        }
    }
    0
}

fn read_kernel_version() -> String {
    let mut u: libc::utsname = unsafe { std::mem::zeroed() };
    if unsafe { libc::uname(&mut u) } == 0 {
        let release = unsafe { CStr::from_ptr(u.release.as_ptr()) };
        return release.to_string_lossy().to_string();
    }
    fs::read_to_string("/proc/sys/kernel/osrelease")
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn check_rw(path: &Path) -> (bool, bool) {
    if !path.exists() {
        return (false, false);
    }
    let rw = fs::OpenOptions::new().read(true).write(true).open(path).is_ok();
    (true, rw)
}

fn statvfs_free_gib(path: &Path) -> f64 {
    use std::ffi::CString;
    let probe = if path.exists() {
        path
    } else {
        path.parent().unwrap_or_else(|| Path::new("/"))
    };
    let Ok(cpath) = CString::new(probe.as_os_str().as_bytes()) else {
        return 0.0;
    };
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(cpath.as_ptr(), &mut st) } != 0 {
        return 0.0;
    }
    let bytes = (st.f_bavail as u128) * (st.f_frsize as u128);
    (bytes as f64) / (1024.0 * 1024.0 * 1024.0)
}

fn find_in_path(name: &str) -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand.display().to_string());
        }
    }
    None
}

fn read_selinux_mode() -> String {
    if let Ok(out) = Command::new("getenforce").output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    match fs::read_to_string("/sys/fs/selinux/enforce") {
        Ok(s) if s.trim() == "1" => "Enforcing".to_string(),
        Ok(s) if s.trim() == "0" => "Permissive".to_string(),
        _ => "Disabled".to_string(),
    }
}

/// Extracts missing shared library names from `ldd` output (`<lib> => not found`).
pub fn parse_ldd_missing_libs(ldd_stdout: &str) -> Vec<String> {
    let mut missing = Vec::new();
    for raw in ldd_stdout.lines() {
        let line = raw.trim();
        if let Some((lhs, rhs)) = line.split_once("=>") {
            if rhs.trim().eq_ignore_ascii_case("not found") {
                let lib = lhs.trim();
                if !lib.is_empty() && !missing.iter().any(|m| m == lib) {
                    missing.push(lib.to_string());
                }
            }
        }
    }
    missing
}

fn probe_qemu_runtime_libs(paths: &BsmPaths, qemu_bin: &Path) -> Result<String, Vec<String>> {
    let ld = crate::toolchain::compat_ld_library_path(paths);
    let mut ver_cmd = Command::new(qemu_bin);
    ver_cmd.arg("--version");
    if let Some(ref v) = ld {
        ver_cmd.env("LD_LIBRARY_PATH", v);
    }
    match ver_cmd.output() {
        Ok(out) if out.status.success() => {
            let first = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("ok")
                .trim()
                .to_string();
            return Ok(first);
        }
        Ok(out) => {
            let mut ldd_cmd = Command::new("ldd");
            ldd_cmd.arg(qemu_bin);
            if let Some(ref v) = ld {
                ldd_cmd.env("LD_LIBRARY_PATH", v);
            }
            if let Ok(ldd_out) = ldd_cmd.output() {
                let missing = parse_ldd_missing_libs(&String::from_utf8_lossy(&ldd_out.stdout));
                if !missing.is_empty() {
                    return Err(missing);
                }
            }
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(vec![if err.is_empty() {
                format!("exit {:?}", out.status.code())
            } else {
                err
            }])
        }
        Err(e) => Err(vec![format!("calistirilamadi: {e}")]),
    }
}

/// Evaluates whether `arch` supports KVM-accelerated x86_64 macOS guests (BSM / reims-vgpu).
pub fn evaluate_arch_check(arch: &str) -> (DoctorCheck, Option<String>, bool) {
    if arch == "x86_64" {
        (
            DoctorCheck {
                id: "arch".into(),
                label: "Mimari / Architecture".into(),
                status: CheckStatus::Pass,
                detail: "x86_64 (KVM hizlandirmali macOS misafiri destekleniyor)".into(),
            },
            None,
            false,
        )
    } else {
        (
            DoctorCheck {
                id: "arch".into(),
                label: "Mimari / Architecture".into(),
                status: CheckStatus::Fail,
                detail: format!(
                    "{arch} — Portadora macOS (BSM) x86_64 KVM donanim sanallastirmasi gerektirir; ARM64 /dev/kvm x86_64 macOS misafirini hizlandiramaz"
                ),
            },
            Some(
                "Portadora macOS (BSM) yalnizca x86_64 KVM donaniminda desteklenir; ARM64 makinelerde yerel KVM Linux/Windows sanal makineleri icin Cyber QEMU aracini kullanin.".into(),
            ),
            true,
        )
    }
}

/// Runs a full live diagnostic probe against this Linux / BlazeOS host.
pub fn run_host_doctor(paths: &BsmPaths) -> HostDoctorReport {
    let kernel_version = read_kernel_version();
    let kernel_major_minor = parse_kernel_release(&kernel_version);
    let kernel_ok = kernel_meets_reims_floor(kernel_major_minor);
    let arch = std::env::consts::ARCH.to_string();

    let (kvm_available, kvm_rw) = check_rw(Path::new("/dev/kvm"));
    let (udmabuf_available, udmabuf_rw) = check_rw(Path::new("/dev/udmabuf"));

    let host_ram_mib = fs::read_to_string("/proc/meminfo")
        .map(|s| parse_meminfo_total_mib(&s))
        .unwrap_or(0);
    let host_cpus = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(1);
    let vm_max_map_count = fs::read_to_string("/proc/sys/vm/max_map_count")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let live_iso_detected = Path::new("/run/initramfs/live").exists();
    let selinux_mode = read_selinux_mode();

    let storage_root = paths.effective_data_root();
    let storage_probe = if storage_root.exists() {
        storage_root.as_path()
    } else {
        storage_root.parent().unwrap_or_else(|| Path::new("/"))
    };
    let storage_free_gib = statvfs_free_gib(storage_probe);
    let storage_is_btrfs = is_btrfs_filesystem(storage_probe);

    let gpus = Command::new("vulkaninfo")
        .arg("--summary")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_vulkaninfo_summary(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();

    let tc = inspect_toolchain(paths);
    let mut tools = Vec::new();
    let toolchain_entries = [
        ("reims-ctl", tc.reims_ctl.as_ref()),
        ("reims-util", tc.reims_util.as_ref()),
        ("qemu-system-x86_64", tc.qemu_system_x86_64.as_ref()),
        ("qemu-img", tc.qemu_img.as_ref()),
    ];
    for (name, found_path) in toolchain_entries {
        tools.push(ToolPresence {
            name: name.to_string(),
            found: found_path.is_some(),
            path: found_path.map(|p| p.display().to_string()),
        });
    }
    for name in [
        "ssh",
        "scp",
        "ssh-keygen",
        "curl",
        "tar",
        "wl-copy",
        "wl-paste",
        "pipewire",
        "btrfs",
    ] {
        let p = find_in_path(name);
        tools.push(ToolPresence {
            name: name.to_string(),
            found: p.is_some(),
            path: p,
        });
    }

    let mut checks = Vec::new();
    let mut recommendations = Vec::new();
    let mut blocked = false;
    let mut degraded = false;

    // Arch check
    let (arch_check, arch_rec, arch_blocked) = evaluate_arch_check(&arch);
    checks.push(arch_check);
    if let Some(rec) = arch_rec {
        recommendations.push(rec);
    }
    if arch_blocked {
        blocked = true;
    }

    // Kernel check
    checks.push(DoctorCheck {
        id: "kernel".into(),
        label: "Linux Cekirdegi (reims-vgpu >= 7.2)".into(),
        status: if kernel_ok {
            CheckStatus::Pass
        } else {
            degraded = true;
            CheckStatus::Fail
        },
        detail: if kernel_ok {
            format!("{kernel_version} (>= 7.2 uyumlu)")
        } else {
            format!("{kernel_version} (< 7.2 — reims-vgpu DMA guvenligi icin >= 7.2 gerekir)")
        },
    });
    if !kernel_ok {
        recommendations.push("reims-vgpu GPU modu icin Linux 7.2+ cekirdek gerekir; aksi halde vmware-svga modu kullanilir.".into());
    }

    // KVM check
    checks.push(DoctorCheck {
        id: "kvm".into(),
        label: "KVM Donanim Sanallastirmasi (/dev/kvm)".into(),
        status: if kvm_rw {
            CheckStatus::Pass
        } else {
            blocked = true;
            CheckStatus::Fail
        },
        detail: match (kvm_available, kvm_rw) {
            (true, true) => "/dev/kvm okuma/yazma erisilebilir".into(),
            (true, false) => "/dev/kvm mevcut ancak izin yok (kvm grubuna eklenin)".into(),
            _ => "/dev/kvm bulunamadi (BIOS/UEFI sanallastirmayi etkinlestirin)".into(),
        },
    });
    if !kvm_rw {
        recommendations.push("Kullanicinizi kvm grubuna ekleyin: sudo usermod -aG kvm $USER".into());
    }

    // udmabuf check
    checks.push(DoctorCheck {
        id: "udmabuf".into(),
        label: "Sifir-Kopya GPU Bellegi (/dev/udmabuf)".into(),
        status: if udmabuf_rw {
            CheckStatus::Pass
        } else {
            degraded = true;
            CheckStatus::Warn
        },
        detail: match (udmabuf_available, udmabuf_rw) {
            (true, true) => "/dev/udmabuf okuma/yazma erisilebilir".into(),
            (true, false) => "/dev/udmabuf mevcut ancak izin yok".into(),
            _ => "/dev/udmabuf yok — yuksek cozunurlukte kararlik dusebilir".into(),
        },
    });

    // Vulkan GPU check
    let has_discrete = gpus
        .iter()
        .any(|g| g.device_type == GpuType::Discrete && g.meets_vulkan_1_3);
    let has_nvidia = gpus
        .iter()
        .any(|g| g.vendor_id.eq_ignore_ascii_case("0x10de") || g.driver_name.to_lowercase().contains("nvidia"));
    let has_any_vk13 = gpus.iter().any(|g| g.recommended_for_reims);
    let gpu_detail = if gpus.is_empty() {
        "vulkaninfo Vulkan GPU tespit edemedi".to_string()
    } else {
        gpus.iter()
            .filter(|g| g.device_type != GpuType::Cpu)
            .map(|g| format!("{} (Vulkan {}, {})", g.device_name, g.api_version, g.driver_name))
            .collect::<Vec<_>>()
            .join(" | ")
    };
    checks.push(DoctorCheck {
        id: "vulkan".into(),
        label: "Vulkan 1.3+ GPU (Metal -> Vulkan)".into(),
        status: if has_any_vk13 {
            CheckStatus::Pass
        } else {
            degraded = true;
            CheckStatus::Warn
        },
        detail: if has_discrete {
            format!("Harici GPU hazir: {gpu_detail}")
        } else if has_any_vk13 {
            format!("Tumlesik GPU hazir: {gpu_detail}")
        } else {
            format!("Uygun Vulkan 1.3 GPU yok (vmware-svga yedegi kullanilir): {gpu_detail}")
        },
    });

    // NVIDIA vm.max_map_count hint
    if has_nvidia && vm_max_map_count < 1_048_576 {
        checks.push(DoctorCheck {
            id: "max_map_count".into(),
            label: "NVIDIA vm.max_map_count Optimizasyonu".into(),
            status: CheckStatus::Warn,
            detail: format!("Mevcut: {vm_max_map_count} (NVIDIA GPU'da onerilen: 1048576+)"),
        });
        recommendations.push("NVIDIA bellek kopyalamasini azaltmak icin: sudo sysctl -w vm.max_map_count=1048576".into());
    } else {
        checks.push(DoctorCheck {
            id: "max_map_count".into(),
            label: "vm.max_map_count".into(),
            status: CheckStatus::Pass,
            detail: format!("{vm_max_map_count}"),
        });
    }

    // RAM check
    let ram_status = if host_ram_mib >= 15_000 {
        CheckStatus::Pass
    } else if host_ram_mib >= 6_000 {
        CheckStatus::Warn
    } else {
        degraded = true;
        CheckStatus::Fail
    };
    checks.push(DoctorCheck {
        id: "ram".into(),
        label: "Sistem Bellegi (RAM)".into(),
        status: ram_status,
        detail: format!("{:.1} GiB ({} vCPU)", host_ram_mib as f64 / 1024.0, host_cpus),
    });
    if host_ram_mib < 15_000 {
        recommendations.push("Xcode + iOS Simulator icin en az 16 GiB RAM onerilir.".into());
    }

    // Storage check
    let storage_status = if storage_free_gib >= 45.0 {
        CheckStatus::Pass
    } else if storage_free_gib >= 25.0 {
        degraded = true;
        CheckStatus::Warn
    } else {
        degraded = true;
        CheckStatus::Fail
    };
    checks.push(DoctorCheck {
        id: "storage".into(),
        label: "Depolama Alani".into(),
        status: storage_status,
        detail: format!(
            "{:.1} GiB bos ({}, {})",
            storage_free_gib,
            if storage_is_btrfs { "Btrfs + nocow hazir" } else { "POSIX FS" },
            storage_root.display()
        ),
    });

    // Live ISO warning
    if live_iso_detected {
        checks.push(DoctorCheck {
            id: "live_iso".into(),
            label: "Calisma Ortami".into(),
            status: CheckStatus::Warn,
            detail: "Live ISO algilandi — kurulum icin kalici disk klasoru secin (--storage-dir)".into(),
        });
        recommendations.push("Live ISO oturumunda macOS kurulumu yapmadan once kalici bir disk secin.".into());
    }

    // lru_gen min_ttl_ms informational check (matches `reims-ctl doctor` stability warning)
    if let Ok(raw_ttl) = fs::read_to_string("/sys/kernel/mm/lru_gen/min_ttl_ms") {
        if let Ok(ttl_ms) = raw_ttl.trim().parse::<u64>() {
            if ttl_ms > 0 {
                checks.push(DoctorCheck {
                    id: "lru_gen_min_ttl".into(),
                    label: "Bellek Koruma (lru_gen min_ttl_ms)".into(),
                    status: CheckStatus::Warn,
                    detail: format!(
                        "Mevcut: {ttl_ms} ms — QEMU VM calisirken bos RAM varken bile erken OOM riskini azaltmak icin 0 onerilir"
                    ),
                });
                recommendations.push(
                    "Kalici olarak 0 yapmak icin /etc/tmpfiles.d/reims-ctl-min-ttl.conf dosyasina `w /sys/kernel/mm/lru_gen/min_ttl_ms - - - - 0` ekleyin (istege bagli).".into(),
                );
            }
        }
    }

    // Toolchain check (including real dynamic library resolution probe on QEMU)
    if tc.complete {
        let qemu_probe = tc
            .qemu_system_x86_64
            .as_deref()
            .map(|p| probe_qemu_runtime_libs(paths, p));
        match qemu_probe {
            Some(Ok(ver)) => {
                checks.push(DoctorCheck {
                    id: "toolchain".into(),
                    label: "reims-vgpu & QEMU Arac Zinciri".into(),
                    status: CheckStatus::Pass,
                    detail: format!("Kurulu ({}) — {ver}", tc.source),
                });
            }
            Some(Err(missing)) => {
                degraded = true;
                let list = missing.join(", ");
                checks.push(DoctorCheck {
                    id: "toolchain".into(),
                    label: "reims-vgpu & QEMU Arac Zinciri".into(),
                    status: CheckStatus::Fail,
                    detail: format!("Kurulu ({}) ancak eksik kutuphane(ler): {list}", tc.source),
                });
                if missing.iter().any(|m| m.contains("libspice-server")) {
                    recommendations.push(
                        "Fedora 45'te eksik spice-server kutuphanesini kurun: sudo dnf install spice-server (veya 'Yamali Kaynak Derleme Betigi Hazirla' ile yerel derleyin).".into(),
                    );
                } else {
                    recommendations.push(format!(
                        "QEMU calisma zamani kutuphaneleri eksik: {list}. Yerel Fedora derlemesi icin 'Yamali Kaynak Derleme Betigi Hazirla' secenegini kullanabilirsiniz."
                    ));
                }
            }
            None => {
                checks.push(DoctorCheck {
                    id: "toolchain".into(),
                    label: "reims-vgpu & QEMU Arac Zinciri".into(),
                    status: CheckStatus::Pass,
                    detail: format!("Kurulu ({})", tc.source),
                });
            }
        }
    } else {
        checks.push(DoctorCheck {
            id: "toolchain".into(),
            label: "reims-vgpu & QEMU Arac Zinciri".into(),
            status: CheckStatus::Warn,
            detail: "Henuz kurulmadi — `bsm toolchain install` veya GUI uzerinden kurabilirsiniz".into(),
        });
        recommendations.push("reims-vgpu Linux arac zincirini kurun: bsm toolchain install".into());
    }

    let overall_status = if blocked {
        OverallStatus::Blocked
    } else if !tc.complete {
        OverallStatus::NeedsToolchain
    } else if degraded {
        OverallStatus::Degraded
    } else {
        OverallStatus::Ready
    };

    HostDoctorReport {
        kernel_version,
        kernel_major_minor,
        kernel_ok,
        arch,
        kvm_available,
        kvm_rw,
        udmabuf_available,
        udmabuf_rw,
        host_ram_mib,
        host_cpus,
        vm_max_map_count,
        live_iso_detected,
        selinux_mode,
        storage_path: storage_root.display().to_string(),
        storage_free_gib,
        storage_is_btrfs,
        gpus,
        tools,
        checks,
        recommendations,
        overall_status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kernel_and_reims_floor() {
        assert_eq!(parse_kernel_release("7.3.8-300.fc45.x86_64"), (7, 3));
        assert!(kernel_meets_reims_floor((7, 3)));
        assert!(kernel_meets_reims_floor((7, 2)));
        assert!(!kernel_meets_reims_floor((7, 1)));
        assert!(!kernel_meets_reims_floor((6, 18)));
    }

    #[test]
    fn parses_multi_gpu_vulkaninfo_summary() {
        let sample = r#"
==========
VULKANINFO
==========
Devices:
========
GPU0:
	apiVersion         = 1.4.354
	vendorID           = 0x8086
	deviceID           = 0x9bc4
	deviceType         = PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU
	deviceName         = Intel(R) UHD Graphics (CML GT2)
	driverName         = Intel open-source Mesa driver
	driverInfo         = Mesa 26.2.8
GPU1:
	apiVersion         = 1.4.357
	vendorID           = 0x10de
	deviceID           = 0x1eb6
	deviceType         = PHYSICAL_DEVICE_TYPE_DISCRETE_GPU
	deviceName         = Quadro RTX 4000
	driverName         = NVIDIA
	driverInfo         = 620.85.02
GPU2:
	apiVersion         = 1.4.354
	vendorID           = 0x10005
	deviceID           = 0x0000
	deviceType         = PHYSICAL_DEVICE_TYPE_CPU
	deviceName         = llvmpipe (LLVM 23.1.5, 256 bits)
	driverName         = llvmpipe
"#;
        let gpus = parse_vulkaninfo_summary(sample);
        assert_eq!(gpus.len(), 3);
        assert_eq!(gpus[0].device_type, GpuType::Integrated);
        assert!(gpus[0].recommended_for_reims);
        assert_eq!(gpus[1].device_type, GpuType::Discrete);
        assert_eq!(gpus[1].device_name, "Quadro RTX 4000");
        assert!(gpus[1].meets_vulkan_1_3);
        assert_eq!(gpus[2].device_type, GpuType::Cpu);
        assert!(!gpus[2].recommended_for_reims);
    }

    #[test]
    fn parses_meminfo() {
        assert_eq!(
            parse_meminfo_total_mib("MemTotal:       32653312 kB\nMemFree: 100 kB\n"),
            31888
        );
    }

    #[test]
    fn parses_ldd_missing_libs() {
        let sample = "\
\tlinux-vdso.so.1 (0x00007fff)\n\
\tlibspice-server.so.1 => not found\n\
\tlibbz2.so.1.0 => not found\n\
\tlibz.so.1 => /lib64/libz.so.1 (0x00007f00)\n\
\tlibspice-server.so.1 => not found\n";
        assert_eq!(
            parse_ldd_missing_libs(sample),
            vec!["libspice-server.so.1", "libbz2.so.1.0"]
        );
    }

    #[test]
    fn arch_check_passes_x86_64_and_blocks_aarch64() {
        let (x86_chk, x86_rec, x86_blocked) = evaluate_arch_check("x86_64");
        assert_eq!(x86_chk.status, CheckStatus::Pass);
        assert!(x86_rec.is_none());
        assert!(!x86_blocked);

        let (arm_chk, arm_rec, arm_blocked) = evaluate_arch_check("aarch64");
        assert_eq!(arm_chk.status, CheckStatus::Fail);
        assert!(arm_blocked);
        assert!(arm_chk.detail.contains("aarch64"));
        assert!(arm_rec.as_deref().is_some_and(|r| r.contains("Cyber QEMU")));
    }
}
