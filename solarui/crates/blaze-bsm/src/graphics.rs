//! GPU fault analyzer, fallback state machine, runaway-memory watchdog, and
//! premultiplied-alpha geometric rounded-corner clipper (ported from WSM
//! `graphics_fallback.hpp` and `window_pixels.hpp`).

use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GpuFault {
    None,
    DeviceLost,
    BelowFloor,
    NoVulkan,
    DriverCrash,
}

impl GpuFault {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::DeviceLost => "device-lost",
            Self::BelowFloor => "below-floor",
            Self::NoVulkan => "no-vulkan",
            Self::DriverCrash => "driver-crash",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GpuAction {
    Nothing,
    RestartOnGpu,
    UseCompatible,
    TellUser,
    StopMacos,
}

/// Inspects a QEMU log and returns the most recent GPU fault detected.
pub fn gpu_fault_in_log(log: &str) -> GpuFault {
    let last = |s: &str| log.rfind(s);
    let lost = last("(rt-device-lost)").max(last("rt's device is lost"));
    let floor = last("rt-refused-no-device")
        .max(last("below the runtime's floor"))
        .max(last("MTLCreateSystemDefaultDevice: metal2vulkan-runtime refused it"));
    let novk = last("Unable to find a Vulkan driver").max(last("vkCreateInstance failed"));

    let mut crash: Option<usize> = None;
    let mark = "reims-vgpu: exception 0x";
    let mut search_end = log.len();
    while let Some(p) = log[..search_end].rfind(mark) {
        let eol = log[p..].find('\n').map(|o| p + o).unwrap_or(log.len());
        if log[p..eol].contains("the process ends") {
            crash = Some(p);
            break;
        }
        if p == 0 {
            break;
        }
        search_end = p;
    }

    let best = [lost, floor, novk, crash].into_iter().flatten().max();
    match best {
        None => GpuFault::None,
        Some(pos) if lost == Some(pos) => GpuFault::DeviceLost,
        Some(pos) if crash == Some(pos) => GpuFault::DriverCrash,
        Some(pos) if floor == Some(pos) => GpuFault::BelowFloor,
        Some(_) => GpuFault::NoVulkan,
    }
}

/// Decides what recovery action to take after a GPU fault.
pub fn gpu_action(fault: GpuFault, losses: u32, is_macos27: bool) -> GpuAction {
    if fault == GpuFault::None {
        return GpuAction::Nothing;
    }
    if is_macos27 {
        if fault != GpuFault::DeviceLost && fault != GpuFault::DriverCrash {
            return GpuAction::TellUser;
        }
        return if losses <= 3 {
            GpuAction::RestartOnGpu
        } else {
            GpuAction::StopMacos
        };
    }
    match fault {
        GpuFault::DeviceLost | GpuFault::DriverCrash => {
            if losses <= 1 {
                GpuAction::RestartOnGpu
            } else {
                GpuAction::UseCompatible
            }
        }
        GpuFault::BelowFloor => GpuAction::UseCompatible,
        GpuFault::NoVulkan => GpuAction::TellUser,
        GpuFault::None => GpuAction::Nothing,
    }
}

/// Returns true if QEMU's host RSS exceeds the safe runaway guard limit
/// (`max(8192 MiB, 45% of host physical RAM)`).
pub fn qemu_memory_runaway(rss_mib: u64, host_physical_mib: u64) -> bool {
    let limit = 8192u64.max(host_physical_mib.saturating_mul(45) / 100);
    rss_mib > limit
}

/// Reads `VmRSS:` from `/proc/<pid>/status` in MiB.
pub fn read_proc_rss_mib(pid: u32) -> Option<u64> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kb / 1024);
        }
    }
    None
}

/// Extracts top-level `graphics = "..."` from `reims-ctl`'s `vm.toml`.
pub fn toml_graphics(toml: &str) -> String {
    for raw in toml.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            break;
        }
        if let Some(rest) = line.strip_prefix("graphics") {
            let rest = rest.trim_start();
            if let Some(val) = rest.strip_prefix('=') {
                let val = val.trim();
                if let (Some(a), Some(b)) = (val.find('"'), val.rfind('"')) {
                    if b > a {
                        return val[a + 1..b].to_string();
                    }
                }
            }
        }
    }
    "reims-vgpu".to_string()
}

/// Returns true when `[logs] enabled = true` is set in `vm.toml`.
pub fn toml_logs_enabled(toml: &str) -> bool {
    let mut in_logs = false;
    for raw in toml.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_logs = line == "[logs]";
            continue;
        }
        if in_logs {
            if let Some(rest) = line.strip_prefix("enabled") {
                return rest.contains("true");
            }
        }
    }
    false
}

/// Provides a helpful BIOS/driver hint for integrated GPUs with limited dedicated VRAM.
pub fn gpu_memory_hint(vendor_id: u32, dedicated_vram_bytes: u64) -> Option<String> {
    let mb = dedicated_vram_bytes >> 20;
    if mb == 0 || mb >= 2048 {
        return None;
    }
    match vendor_id {
        0x1002 => Some(format!(
            "AMD iGPU {mb} MB VRAM algilandi. BIOS/UEFI'da 'UMA Frame Buffer Size' ayarini 2G/4G yapin."
        )),
        0x8086 => Some(format!(
            "Intel iGPU {mb} MB VRAM algilandi. BIOS/UEFI'da 'DVMT Pre-Allocated' degerini yukseltin."
        )),
        _ => None,
    }
}

/// Clips premultiplied BGRA pixels geometrically at all four corners with anti-aliased coverage.
pub fn round_window_pixels(pixels: &mut [u8], width: usize, height: usize, radius: f64) {
    if pixels.len() < width.saturating_mul(height).saturating_mul(4) || width == 0 || height == 0 {
        return;
    }
    let max_r = (width.min(height) as f64) / 2.0;
    let r = radius.clamp(0.0, max_r);
    if r < 1.0 {
        return;
    }
    let extent = r.ceil() as usize;
    for y in 0..extent {
        for x in 0..extent {
            let dx = r - x as f64 - 0.5;
            let dy = r - y as f64 - 0.5;
            let coverage = (r + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
            if coverage >= 1.0 {
                continue;
            }
            let xs = [x, width - 1 - x];
            let ys = [y, height - 1 - y];
            for yy in ys {
                for xx in xs {
                    let off = (yy * width + xx) * 4;
                    for c in 0..4 {
                        pixels[off + c] = (pixels[off + c] as f64 * coverage + 0.5) as u8;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fault_parser_picks_newest_fault() {
        let log = "info ok\nerror: (rt-device-lost)\ninfo retry\nvkCreateInstance failed\n";
        assert_eq!(gpu_fault_in_log(log), GpuFault::NoVulkan);
        assert_eq!(
            gpu_fault_in_log("reims-vgpu: exception 0xc0000005 at lib.so; the process ends"),
            GpuFault::DriverCrash
        );
        assert_eq!(
            gpu_fault_in_log("rt-refused-no-device"),
            GpuFault::BelowFloor
        );
    }

    #[test]
    fn action_policy_matches_wsm_contract() {
        assert_eq!(gpu_action(GpuFault::DeviceLost, 1, false), GpuAction::RestartOnGpu);
        assert_eq!(gpu_action(GpuFault::DeviceLost, 2, false), GpuAction::UseCompatible);
        assert_eq!(gpu_action(GpuFault::BelowFloor, 0, false), GpuAction::UseCompatible);
        assert_eq!(gpu_action(GpuFault::DeviceLost, 4, true), GpuAction::StopMacos);
        assert_eq!(gpu_action(GpuFault::BelowFloor, 0, true), GpuAction::TellUser);
    }

    #[test]
    fn runaway_memory_guard_and_toml_parsers() {
        assert!(!qemu_memory_runaway(4000, 16384));
        assert!(qemu_memory_runaway(9000, 16384));
        assert!(qemu_memory_runaway(16000, 32768));

        let toml = "graphics = \"vmware-svga\"\n[logs]\nenabled = true\n";
        assert_eq!(toml_graphics(toml), "vmware-svga");
        assert!(toml_logs_enabled(toml));
    }

    #[test]
    fn corner_clipper_zeroes_outer_corner_pixel() {
        let w = 20;
        let h = 20;
        let mut px = vec![255u8; w * h * 4];
        round_window_pixels(&mut px, w, h, 8.0);
        // Corner (0, 0) must be fully transparent.
        assert_eq!(px[3], 0);
        // Center pixel must remain opaque.
        let center = (10 * w + 10) * 4;
        assert_eq!(px[center + 3], 255);
    }
}
