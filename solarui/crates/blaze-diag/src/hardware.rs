//! Read-only, deterministic hardware health telemetry (`HW-001`..`HW-004`) for `blaze-diag`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use blaze_layout::mountinfo::{find_covering_mount, parse_mountinfo};
use serde::{Deserialize, Serialize};

use crate::catalog::explain_rule;
use crate::context::{is_live_root, DiagContext};
use crate::model::{CheckFinding, DiagCategory, Lang, Severity};

fn hw_title(check_id: &str, lang: Lang, fallback: &str) -> String {
    explain_rule(check_id, lang)
        .map(|e| e.title)
        .unwrap_or_else(|_| fallback.to_owned())
}

fn read_safe_string(path: &Path) -> Option<String> {
    if path.is_symlink() || !path.is_file() {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn read_safe_u64(path: &Path) -> Option<u64> {
    read_safe_string(path).and_then(|s| s.trim().parse::<u64>().ok())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BtrfsDeviceStats {
    pub device: String,
    pub write_io_errs: u64,
    pub read_io_errs: u64,
    pub flush_io_errs: u64,
    pub corruption_errs: u64,
    pub generation_errs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageHealthDevice {
    pub device: String,
    pub kind: String,
    pub model: Option<String>,
    pub smart_passed: Option<bool>,
    pub temperature_c: Option<i64>,
    pub available_spare_pct: Option<u64>,
    pub available_spare_threshold_pct: Option<u64>,
    pub percentage_used: Option<u64>,
    pub media_errors: Option<u64>,
    pub reallocated_sectors: Option<u64>,
    pub pending_sectors: Option<u64>,
    pub uncorrectable_sectors: Option<u64>,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThermalSensorReading {
    pub sensor: String,
    pub temp_c: f64,
    pub crit_c: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ThermalTelemetry {
    pub sensors: Vec<ThermalSensorReading>,
    pub max_temp_c: Option<f64>,
    pub package_throttle_events: u64,
    pub core_throttle_events: u64,
    pub gpu_throttle_events: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZramDeviceTelemetry {
    pub device: String,
    pub disksize_bytes: u64,
    pub orig_data_bytes: u64,
    pub compr_data_bytes: u64,
    pub mem_used_total_bytes: u64,
    pub compression_ratio: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PsiDomainMetrics {
    pub some_avg10: f64,
    pub some_avg60: f64,
    pub full_avg10: Option<f64>,
    pub full_avg60: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PsiMetrics {
    pub cpu: Option<PsiDomainMetrics>,
    pub memory: Option<PsiDomainMetrics>,
    pub io: Option<PsiDomainMetrics>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MemorySwapTelemetry {
    pub mem_total_mib: u64,
    pub mem_available_mib: u64,
    pub swap_total_mib: u64,
    pub swap_used_mib: u64,
    pub zram_devices: Vec<ZramDeviceTelemetry>,
    pub psi: PsiMetrics,
}

/// Structured hardware telemetry payload emitted when `DiagCategory::Hardware` runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct HardwareTelemetry {
    pub btrfs_devices: Vec<BtrfsDeviceStats>,
    pub storage_devices: Vec<StorageHealthDevice>,
    pub thermal: ThermalTelemetry,
    pub memory_swap: MemorySwapTelemetry,
}

pub fn parse_btrfs_device_stats_output(stdout: &str) -> Vec<BtrfsDeviceStats> {
    let mut grouped: BTreeMap<String, BtrfsDeviceStats> = BTreeMap::new();
    for raw in stdout.lines() {
        let line = raw.trim();
        if !line.starts_with('[') {
            continue;
        }
        let Some(rest) = line.strip_prefix('[') else {
            continue;
        };
        let Some((dev, field_and_val)) = rest.split_once("].") else {
            continue;
        };
        let mut parts = field_and_val.split_whitespace();
        let Some(metric) = parts.next() else {
            continue;
        };
        let Some(val) = parts.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        let entry = grouped.entry(dev.to_owned()).or_insert_with(|| BtrfsDeviceStats {
            device: dev.to_owned(),
            write_io_errs: 0,
            read_io_errs: 0,
            flush_io_errs: 0,
            corruption_errs: 0,
            generation_errs: 0,
        });
        match metric {
            "write_io_errs" => entry.write_io_errs = val,
            "read_io_errs" => entry.read_io_errs = val,
            "flush_io_errs" => entry.flush_io_errs = val,
            "corruption_errs" => entry.corruption_errs = val,
            "generation_errs" => entry.generation_errs = val,
            _ => {}
        }
    }
    grouped.into_values().collect()
}

fn check_hw_001(ctx: &DiagContext) -> (CheckFinding, Vec<BtrfsDeviceStats>) {
    let lang = ctx.lang;
    let title = hw_title("HW-001", lang, "Btrfs device error counters");
    if !is_live_root(&ctx.target_root) && !ctx.allow_offline_hardware_probes {
        return (
            CheckFinding {
                check_id: "HW-001".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Skip,
                title,
                summary: lang.pick(
                    "Cevrimdisi `--target-root` modunda canli Btrfs aygit sayaclari atlandi.",
                    "Skipped live Btrfs device stats check in offline --target-root mode.",
                ),
                root_cause: None,
                evidence: vec![format!("target_root={}", ctx.target_root.display())],
                remediation_id: None,
                safe_autofix: false,
                manual_steps: Vec::new(),
            },
            Vec::new(),
        );
    }

    let mountinfo_path = ctx.resolve_mountinfo_path();
    let mount_point = match fs::read_to_string(&mountinfo_path)
        .ok()
        .and_then(|raw| parse_mountinfo(&raw).ok())
    {
        Some(entries) => {
            let lookup =
                fs::canonicalize(&ctx.target_root).unwrap_or_else(|_| ctx.target_root.clone());
            match find_covering_mount(&entries, &lookup) {
                Some(entry) if entry.fstype == "btrfs" => entry.mount_point.clone(),
                Some(entry) => {
                    return (
                        CheckFinding {
                            check_id: "HW-001".into(),
                            category: DiagCategory::Hardware,
                            severity: Severity::Info,
                            title,
                            summary: lang.pick(
                                "Kok dosya sistemi Btrfs degil; Btrfs aygit sayaclari atlandi.",
                                "Root filesystem is not Btrfs; Btrfs device stats not applicable.",
                            ),
                            root_cause: None,
                            evidence: vec![format!("root_fstype={}", entry.fstype)],
                            remediation_id: None,
                            safe_autofix: false,
                            manual_steps: Vec::new(),
                        },
                        Vec::new(),
                    );
                }
                None => {
                    if !is_live_root(&ctx.target_root) {
                        return (
                            CheckFinding {
                                check_id: "HW-001".into(),
                                category: DiagCategory::Hardware,
                                severity: Severity::Skip,
                                title,
                                summary: lang.pick(
                                    "Cevrimdisi hedefte covering mount bulunamadigi icin Btrfs aygit sayaclari atlandi.",
                                    "Skipped Btrfs device stats check because no mount entry covers offline target root.",
                                ),
                                root_cause: None,
                                evidence: vec![format!("target_root={}", ctx.target_root.display())],
                                remediation_id: None,
                                safe_autofix: false,
                                manual_steps: Vec::new(),
                            },
                            Vec::new(),
                        );
                    }
                    "/".to_owned()
                }
            }
        }
        None => {
            if !is_live_root(&ctx.target_root) {
                return (
                    CheckFinding {
                        check_id: "HW-001".into(),
                        category: DiagCategory::Hardware,
                        severity: Severity::Skip,
                        title,
                        summary: lang.pick(
                            "Cevrimdisi hedefte mountinfo okunamadigi icin Btrfs aygit sayaclari atlandi.",
                            "Skipped Btrfs device stats check because mountinfo could not be read for offline target.",
                        ),
                        root_cause: None,
                        evidence: vec![format!("mountinfo={}", mountinfo_path.display())],
                        remediation_id: None,
                        safe_autofix: false,
                        manual_steps: Vec::new(),
                    },
                    Vec::new(),
                );
            }
            "/".to_owned()
        }
    };

    let out = match ctx.runner.run("btrfs", &["device", "stats", &mount_point]) {
        Ok(o) => o,
        Err(err) => {
            return (
                CheckFinding {
                    check_id: "HW-001".into(),
                    category: DiagCategory::Hardware,
                    severity: Severity::Skip,
                    title,
                    summary: lang.pick(
                        "`btrfs device stats` calistirilamadi; kontrol atlandi.",
                        "Could not run `btrfs device stats`; check skipped.",
                    ),
                    root_cause: Some(err.to_string()),
                    evidence: vec![format!("mount_point={mount_point}")],
                    remediation_id: None,
                    safe_autofix: false,
                    manual_steps: Vec::new(),
                },
                Vec::new(),
            );
        }
    };

    if out.status_code != 0 && out.stdout.trim().is_empty() {
        return (
            CheckFinding {
                check_id: "HW-001".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Skip,
                title,
                summary: lang.pick(
                    "`btrfs device stats` yetki veya aygit nedeniyle okunamadi.",
                    "Could not read `btrfs device stats` (insufficient privileges or unsupported mount).",
                ),
                root_cause: Some(out.stderr.trim().to_owned()),
                evidence: vec![format!("mount_point={mount_point}")],
                remediation_id: None,
                safe_autofix: false,
                manual_steps: Vec::new(),
            },
            Vec::new(),
        );
    }

    let stats = parse_btrfs_device_stats_output(&out.stdout);
    if stats.is_empty() {
        return (
            CheckFinding {
                check_id: "HW-001".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Skip,
                title,
                summary: lang.pick(
                    "`btrfs device stats` ciktisindan aygit sayaci ayristirilamadi.",
                    "No Btrfs device counters parsed from `btrfs device stats`.",
                ),
                root_cause: None,
                evidence: vec![format!("mount_point={mount_point}")],
                remediation_id: None,
                safe_autofix: false,
                manual_steps: Vec::new(),
            },
            stats,
        );
    }

    let mut io_or_corruption = Vec::new();
    let mut generation_warnings = Vec::new();
    let mut evidence = Vec::new();
    for s in &stats {
        evidence.push(format!(
            "{}: write={} read={} flush={} corruption={} generation={}",
            s.device,
            s.write_io_errs,
            s.read_io_errs,
            s.flush_io_errs,
            s.corruption_errs,
            s.generation_errs
        ));
        if s.write_io_errs > 0 || s.read_io_errs > 0 || s.flush_io_errs > 0 || s.corruption_errs > 0
        {
            io_or_corruption.push(s.device.clone());
        } else if s.generation_errs > 0 {
            generation_warnings.push(s.device.clone());
        }
    }

    if !io_or_corruption.is_empty() {
        return (
            CheckFinding {
                check_id: "HW-001".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Fail,
                title,
                summary: lang.pick(
                    &format!(
                        "{} Btrfs aygitinda I/O veya bozulma hata sayaci (>0) tespit edildi.",
                        io_or_corruption.join(", ")
                    ),
                    &format!(
                        "Non-zero Btrfs I/O or corruption error counters detected on {}.",
                        io_or_corruption.join(", ")
                    ),
                ),
                root_cause: Some(format!("btrfs_error_devices={}", io_or_corruption.join(","))),
                evidence,
                remediation_id: None,
                safe_autofix: false,
                manual_steps: vec![lang.pick(
                    "Verileri yedekleyin, `sudo btrfs scrub start /` ile butunluk taramasi yapin ve disk SMART durumunu inceleyin.",
                    "Back up data immediately, run `sudo btrfs scrub start /`, and inspect disk SMART health.",
                )],
            },
            stats,
        );
    }

    if !generation_warnings.is_empty() {
        return (
            CheckFinding {
                check_id: "HW-001".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Warn,
                title,
                summary: lang.pick(
                    &format!(
                        "{} aygitinda Btrfs generation_errs > 0 tespit edildi.",
                        generation_warnings.join(", ")
                    ),
                    &format!(
                        "Btrfs generation_errs > 0 detected on {}.",
                        generation_warnings.join(", ")
                    ),
                ),
                root_cause: Some(format!(
                    "btrfs_generation_warn_devices={}",
                    generation_warnings.join(",")
                )),
                evidence,
                remediation_id: None,
                safe_autofix: false,
                manual_steps: vec![lang.pick(
                    "Disk kablolama/guc durumunu kontrol edin ve `sudo btrfs scrub start /` calistirin.",
                    "Verify storage power/cabling and run `sudo btrfs scrub start /`.",
                )],
            },
            stats,
        );
    }

    (
        CheckFinding {
            check_id: "HW-001".into(),
            category: DiagCategory::Hardware,
            severity: Severity::Ok,
            title,
            summary: lang.pick(
                "Tum Btrfs aygit hata sayaclari sifir.",
                "All Btrfs device error counters are zero.",
            ),
            root_cause: None,
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        },
        stats,
    )
}

fn is_physical_block_name(name: &str) -> bool {
    if name.starts_with("loop")
        || name.starts_with("zram")
        || name.starts_with("ram")
        || name.starts_with("dm-")
        || name.starts_with("sr")
        || name.starts_with("fd")
        || name.starts_with("md")
    {
        return false;
    }
    name.starts_with("nvme")
        || name.starts_with("sd")
        || name.starts_with("vd")
        || name.starts_with("hd")
        || (name.starts_with("mmcblk") && !name.contains("boot") && !name.contains("rpmb"))
}

fn classify_block_kind(name: &str) -> &'static str {
    if name.starts_with("nvme") {
        "nvme"
    } else if name.starts_with("vd") {
        "virtio"
    } else if name.starts_with("mmcblk") {
        "mmc"
    } else {
        "sata"
    }
}

fn parse_smartctl_json(dev_path: &str, name: &str, raw: &str) -> Option<StorageHealthDevice> {
    let val: serde_json::Value = serde_json::from_str(raw).ok()?;
    let model = val
        .get("model_name")
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    let smart_passed = val.pointer("/smart_status/passed").and_then(|v| v.as_bool());
    let mut temp_c = val.pointer("/temperature/current").and_then(|v| v.as_i64());

    let nvme_log = val.get("nvme_smart_health_information_log");
    let available_spare_pct = nvme_log
        .and_then(|n| n.get("available_spare"))
        .and_then(|v| v.as_u64());
    let available_spare_threshold_pct = nvme_log
        .and_then(|n| n.get("available_spare_threshold"))
        .and_then(|v| v.as_u64());
    let percentage_used = nvme_log
        .and_then(|n| n.get("percentage_used"))
        .and_then(|v| v.as_u64());
    let media_errors = nvme_log
        .and_then(|n| n.get("media_errors"))
        .and_then(|v| v.as_u64());
    if temp_c.is_none() {
        temp_c = nvme_log
            .and_then(|n| n.get("temperature"))
            .and_then(|v| v.as_i64());
    }

    let mut reallocated_sectors = None;
    let mut pending_sectors = None;
    let mut uncorrectable_sectors = None;
    let mut ata_wear_used = percentage_used;

    if let Some(table) = val
        .pointer("/ata_smart_attributes/table")
        .and_then(|v| v.as_array())
    {
        for attr in table {
            let id = attr.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
            let raw_val = attr.pointer("/raw/value").and_then(|v| v.as_u64());
            let norm_val = attr.get("value").and_then(|v| v.as_u64());
            match id {
                5 => reallocated_sectors = raw_val,
                197 => pending_sectors = raw_val,
                198 => uncorrectable_sectors = raw_val,
                190 | 194 if temp_c.is_none() => {
                    temp_c = raw_val.map(|v| (v & 0xff) as i64);
                }
                177 | 231 | 233 if ata_wear_used.is_none() => {
                    if let Some(n) = norm_val {
                        if n <= 100 {
                            ata_wear_used = Some(100 - n);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if smart_passed.is_none()
        && nvme_log.is_none()
        && reallocated_sectors.is_none()
        && temp_c.is_none()
    {
        return None;
    }

    Some(StorageHealthDevice {
        device: dev_path.to_owned(),
        kind: classify_block_kind(name).to_owned(),
        model,
        smart_passed,
        temperature_c: temp_c,
        available_spare_pct,
        available_spare_threshold_pct,
        percentage_used: ata_wear_used,
        media_errors,
        reallocated_sectors,
        pending_sectors,
        uncorrectable_sectors,
        source: "smartctl".into(),
    })
}

fn read_block_sysfs_fallback(dev_dir: &Path, name: &str) -> Option<StorageHealthDevice> {
    let model = read_safe_string(&dev_dir.join("device/model")).map(|s| s.trim().to_owned());
    let mut temp_c = None;
    if let Ok(rd) = fs::read_dir(dev_dir.join("device/hwmon")) {
        for entry in rd.flatten() {
            if let Some(mdeg) = read_safe_string(&entry.path().join("temp1_input"))
                .and_then(|s| s.trim().parse::<i64>().ok())
            {
                let c = mdeg / 1000;
                if (-40..=200).contains(&c) {
                    temp_c = Some(c);
                    break;
                }
            }
        }
    }
    let has_device_dir = dev_dir.join("device").exists();
    if !has_device_dir && temp_c.is_none() && model.is_none() {
        return None;
    }
    Some(StorageHealthDevice {
        device: format!("/dev/{name}"),
        kind: classify_block_kind(name).to_owned(),
        model,
        smart_passed: None,
        temperature_c: temp_c,
        available_spare_pct: None,
        available_spare_threshold_pct: None,
        percentage_used: None,
        media_errors: None,
        reallocated_sectors: None,
        pending_sectors: None,
        uncorrectable_sectors: None,
        source: "sysfs".into(),
    })
}

fn check_hw_002(ctx: &DiagContext) -> (CheckFinding, Vec<StorageHealthDevice>) {
    let lang = ctx.lang;
    let title = hw_title("HW-002", lang, "NVMe and SATA disk SMART health");
    if !is_live_root(&ctx.target_root) && !ctx.allow_offline_hardware_probes {
        return (
            CheckFinding {
                check_id: "HW-002".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Skip,
                title,
                summary: lang.pick(
                    "Cevrimdisi `--target-root` modunda SMART aygit yoklamasi atlandi.",
                    "Skipped SMART disk probe in offline --target-root mode.",
                ),
                root_cause: None,
                evidence: vec![format!("target_root={}", ctx.target_root.display())],
                remediation_id: None,
                safe_autofix: false,
                manual_steps: Vec::new(),
            },
            Vec::new(),
        );
    }

    let sys_block = ctx.resolve_sys_root().join("block");
    let Ok(rd) = fs::read_dir(&sys_block) else {
        return (
            CheckFinding {
                check_id: "HW-002".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Skip,
                title,
                summary: lang.pick(
                    "/sys/block dizini okunamadigi icin disk saglik denetimi atlandi.",
                    "Could not read /sys/block; SMART disk health check skipped.",
                ),
                root_cause: None,
                evidence: vec![format!("sys_block={}", sys_block.display())],
                remediation_id: None,
                safe_autofix: false,
                manual_steps: Vec::new(),
            },
            Vec::new(),
        );
    };

    let mut names: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            is_physical_block_name(&n).then_some(n)
        })
        .collect();
    names.sort();

    if names.is_empty() {
        return (
            CheckFinding {
                check_id: "HW-002".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Skip,
                title,
                summary: lang.pick(
                    "Denetlenecek fiziksel disk aygiti bulunamadi.",
                    "No physical block storage devices found to probe.",
                ),
                root_cause: None,
                evidence: Vec::new(),
                remediation_id: None,
                safe_autofix: false,
                manual_steps: Vec::new(),
            },
            Vec::new(),
        );
    }

    let mut devices = Vec::new();
    let mut smart_checked = 0usize;
    let mut non_virt_without_smart = 0usize;

    for name in &names {
        let dev_path = format!("/dev/{name}");
        let mut parsed = None;
        if !name.starts_with("vd") {
            if let Ok(out) = ctx
                .runner
                .run("smartctl", &["-H", "-A", "-i", "--json=c", &dev_path])
            {
                parsed = parse_smartctl_json(&dev_path, name, &out.stdout);
            }
        }
        if let Some(d) = parsed {
            smart_checked += 1;
            devices.push(d);
        } else {
            if !name.starts_with("vd") {
                non_virt_without_smart += 1;
            }
            if let Some(fallback) = read_block_sysfs_fallback(&sys_block.join(name), name) {
                devices.push(fallback);
            }
        }
    }

    let mut fails = Vec::new();
    let mut warns = Vec::new();
    let mut evidence = Vec::new();

    for d in &devices {
        evidence.push(format!(
            "{} ({}, src={}): passed={:?} temp_c={:?} spare={:?}% used={:?}% media_err={:?} realloc={:?} pending={:?}",
            d.device,
            d.kind,
            d.source,
            d.smart_passed,
            d.temperature_c,
            d.available_spare_pct,
            d.percentage_used,
            d.media_errors,
            d.reallocated_sectors,
            d.pending_sectors
        ));

        let spare_crit = d.available_spare_pct.is_some_and(|s| {
            let thr = d.available_spare_threshold_pct.unwrap_or(10).max(10);
            s < thr
        });
        if d.smart_passed == Some(false)
            || d.media_errors.is_some_and(|m| m > 0)
            || d.uncorrectable_sectors.is_some_and(|u| u > 0)
            || spare_crit
            || d.temperature_c.is_some_and(|t| t >= 80)
        {
            fails.push(d.device.clone());
        } else if d.percentage_used.is_some_and(|u| u >= 90)
            || d.available_spare_pct.is_some_and(|s| s < 20)
            || d.reallocated_sectors.is_some_and(|r| r > 0)
            || d.pending_sectors.is_some_and(|p| p > 0)
            || d.temperature_c.is_some_and(|t| t >= 70)
        {
            warns.push(d.device.clone());
        }
    }

    if !fails.is_empty() {
        return (
            CheckFinding {
                check_id: "HW-002".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Fail,
                title,
                summary: lang.pick(
                    &format!("{} diskinde kritik SMART/medya veya yuksek sicaklik uyarisi var.", fails.join(", ")),
                    &format!("Critical SMART health, media error, or high temperature reported on {}.", fails.join(", ")),
                ),
                root_cause: Some(format!("smart_critical_devices={}", fails.join(","))),
                evidence,
                remediation_id: None,
                safe_autofix: false,
                manual_steps: vec![lang.pick(
                    "Kritik verileri derhal yedekleyin ve `sudo smartctl -a <disk>` ile ayrintilari inceleyin.",
                    "Back up important data immediately and inspect full attributes with `sudo smartctl -a <device>`.",
                )],
            },
            devices,
        );
    }

    if !warns.is_empty() {
        return (
            CheckFinding {
                check_id: "HW-002".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Warn,
                title,
                summary: lang.pick(
                    &format!("{} diskinde asinma, yedek blok veya sicaklik uyarisi tespit edildi.", warns.join(", ")),
                    &format!("Disk wear, pending/reallocated sectors, or thermal warning on {}.", warns.join(", ")),
                ),
                root_cause: Some(format!("smart_warn_devices={}", warns.join(","))),
                evidence,
                remediation_id: None,
                safe_autofix: false,
                manual_steps: vec![lang.pick(
                    "Yedek almayi ihmal etmeyin ve disk sagligini periyodik izleyin.",
                    "Maintain current backups and monitor disk SMART wear trends.",
                )],
            },
            devices,
        );
    }

    if smart_checked == 0 {
        let virt_only = non_virt_without_smart == 0 && devices.iter().all(|d| d.kind == "virtio");
        return (
            CheckFinding {
                check_id: "HW-002".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Info,
                title,
                summary: if virt_only {
                    lang.pick(
                        "Yalnizca sanal blok aygitlari (virtio) bulundu; donanim SMART telemetrisi yok.",
                        "Only virtual block devices detected; hardware SMART telemetry is not applicable.",
                    )
                } else {
                    lang.pick(
                        "SMART verisi yetki veya smartmontools eksikligi nedeniyle alinamadi; sysfs özeti raporlandi.",
                        "SMART attributes unavailable (requires root or smartmontools); reported sysfs inventory.",
                    )
                },
                root_cause: None,
                evidence,
                remediation_id: None,
                safe_autofix: false,
                manual_steps: Vec::new(),
            },
            devices,
        );
    }

    (
        CheckFinding {
            check_id: "HW-002".into(),
            category: DiagCategory::Hardware,
            severity: Severity::Ok,
            title,
            summary: lang.pick(
                &format!("{smart_checked} fiziksel disk SMART saglik kontrolunden gecti."),
                &format!("{smart_checked} physical storage device(s) passed SMART health checks."),
            ),
            root_cause: None,
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        },
        devices,
    )
}

fn check_hw_003(ctx: &DiagContext) -> (CheckFinding, ThermalTelemetry) {
    let lang = ctx.lang;
    let title = hw_title("HW-003", lang, "Thermal sensors and CPU/GPU throttling");
    let sys_root = ctx.resolve_sys_root();
    let canon_sys_root = fs::canonicalize(&sys_root).ok();
    let mut telemetry = ThermalTelemetry::default();

    let hwmon_dir = sys_root.join("class/hwmon");
    if let Ok(rd) = fs::read_dir(&hwmon_dir) {
        let mut hwmons: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        hwmons.sort();
        for raw_dir in hwmons {
            // Real Linux /sys/class/hwmon/hwmon* entries are symlinks to /sys/devices/...;
            // resolve them while keeping strict confinement under canon_sys_root.
            let dir = if let Some(ref base) = canon_sys_root {
                match fs::canonicalize(&raw_dir) {
                    Ok(c) if c.starts_with(base) && c.is_dir() => c,
                    _ => continue,
                }
            } else if !raw_dir.is_symlink() && raw_dir.is_dir() {
                raw_dir.clone()
            } else {
                continue;
            };
            let chip = read_safe_string(&dir.join("name"))
                .map(|s| s.trim().to_owned())
                .unwrap_or_else(|| {
                    raw_dir
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                });
            let Ok(files) = fs::read_dir(&dir) else {
                continue;
            };
            let mut inputs: Vec<_> = files
                .flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    (n.starts_with("temp") && n.ends_with("_input")).then_some(n)
                })
                .collect();
            inputs.sort();
            for input_name in inputs {
                let prefix = input_name.trim_end_matches("_input");
                let Some(mdeg) = read_safe_string(&dir.join(&input_name))
                    .and_then(|s| s.trim().parse::<i64>().ok())
                else {
                    continue;
                };
                let temp_c = (mdeg as f64) / 1000.0;
                if temp_c <= -40.0 || temp_c >= 200.0 {
                    continue;
                }
                let label = read_safe_string(&dir.join(format!("{prefix}_label")))
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty());
                let crit_c = read_safe_string(&dir.join(format!("{prefix}_crit")))
                    .and_then(|s| s.trim().parse::<i64>().ok())
                    .map(|m| (m as f64) / 1000.0)
                    .filter(|&c| c > 0.0 && c < 200.0);
                let sensor = match label {
                    Some(l) => format!("{chip}:{l}"),
                    None => format!("{chip}:{prefix}"),
                };
                telemetry.sensors.push(ThermalSensorReading {
                    sensor,
                    temp_c,
                    crit_c,
                });
            }
        }
    }

    if telemetry.sensors.is_empty() {
        let tz_dir = sys_root.join("class/thermal");
        if let Ok(rd) = fs::read_dir(&tz_dir) {
            let mut zones: Vec<_> = rd.flatten().map(|e| e.path()).collect();
            zones.sort();
            for raw_z in zones {
                let zname = raw_z.file_name().unwrap_or_default().to_string_lossy();
                if !zname.starts_with("thermal_zone") {
                    continue;
                }
                let z = if let Some(ref base) = canon_sys_root {
                    match fs::canonicalize(&raw_z) {
                        Ok(c) if c.starts_with(base) && c.is_dir() => c,
                        _ => continue,
                    }
                } else if !raw_z.is_symlink() && raw_z.is_dir() {
                    raw_z.clone()
                } else {
                    continue;
                };
                let Some(mdeg) = read_safe_string(&z.join("temp"))
                    .and_then(|s| s.trim().parse::<i64>().ok())
                else {
                    continue;
                };
                let temp_c = (mdeg as f64) / 1000.0;
                if temp_c <= -40.0 || temp_c >= 200.0 {
                    continue;
                }
                let ttype = read_safe_string(&z.join("type"))
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| zname.into_owned());
                telemetry.sensors.push(ThermalSensorReading {
                    sensor: ttype,
                    temp_c,
                    crit_c: None,
                });
            }
        }
    }

    telemetry.max_temp_c = telemetry
        .sensors
        .iter()
        .map(|s| s.temp_c)
        .reduce(f64::max);

    let cpu_dir = sys_root.join("devices/system/cpu");
    let mut cpu_throttle_dir_seen = false;
    if let Ok(rd) = fs::read_dir(&cpu_dir) {
        let mut max_pkg = 0u64;
        for entry in rd.flatten() {
            let n = entry.file_name().to_string_lossy().into_owned();
            if !n.starts_with("cpu") || !n[3..].bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let th_dir = entry.path().join("thermal_throttle");
            if th_dir.is_dir() {
                cpu_throttle_dir_seen = true;
                if let Some(pkg) = read_safe_u64(&th_dir.join("package_throttle_count")) {
                    max_pkg = max_pkg.max(pkg);
                }
                if let Some(core) = read_safe_u64(&th_dir.join("core_throttle_count")) {
                    telemetry.core_throttle_events = telemetry.core_throttle_events.saturating_add(core);
                }
            }
        }
        telemetry.package_throttle_events = max_pkg;
    }

    let drm_dir = sys_root.join("class/drm");
    if let Ok(rd) = fs::read_dir(&drm_dir) {
        for entry in rd.flatten() {
            let n = entry.file_name().to_string_lossy().into_owned();
            if !n.starts_with("card") || n.contains('-') {
                continue;
            }
            if let Some(cnt) = read_safe_u64(&entry.path().join("gt_throttle_reason_status")) {
                if cnt > 0 {
                    telemetry.gpu_throttle_events = telemetry.gpu_throttle_events.saturating_add(1);
                }
            }
        }
    }

    if telemetry.sensors.is_empty() && !cpu_throttle_dir_seen {
        let severity = if !is_live_root(&ctx.target_root) && !ctx.allow_offline_hardware_probes {
            Severity::Skip
        } else {
            Severity::Info
        };
        return (
            CheckFinding {
                check_id: "HW-003".into(),
                category: DiagCategory::Hardware,
                severity,
                title,
                summary: lang.pick(
                    "Bu donanim veya sanal ortamda termal/throttle sensoru bulunmuyor.",
                    "No thermal sensors or throttle counters exposed in this hardware/VM environment.",
                ),
                root_cause: None,
                evidence: vec![format!("sys_root={}", sys_root.display())],
                remediation_id: None,
                safe_autofix: false,
                manual_steps: Vec::new(),
            },
            telemetry,
        );
    }

    let mut evidence: Vec<String> = telemetry
        .sensors
        .iter()
        .take(8)
        .map(|s| match s.crit_c {
            Some(c) => format!("{}={:.1}C (crit={:.1}C)", s.sensor, s.temp_c, c),
            None => format!("{}={:.1}C", s.sensor, s.temp_c),
        })
        .collect();
    evidence.push(format!(
        "throttle: pkg={} core={} gpu={}",
        telemetry.package_throttle_events,
        telemetry.core_throttle_events,
        telemetry.gpu_throttle_events
    ));

    let crit_breach = telemetry
        .sensors
        .iter()
        .any(|s| s.temp_c >= 95.0 || s.crit_c.is_some_and(|c| c >= 70.0 && s.temp_c >= c - 3.0));
    if crit_breach {
        return (
            CheckFinding {
                check_id: "HW-003".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Fail,
                title,
                summary: lang.pick(
                    &format!(
                        "Kritik termal esik asildi (maks {:.1} C).",
                        telemetry.max_temp_c.unwrap_or(0.0)
                    ),
                    &format!(
                        "Critical thermal threshold exceeded (max {:.1} C).",
                        telemetry.max_temp_c.unwrap_or(0.0)
                    ),
                ),
                root_cause: Some(format!(
                    "max_temp_c={:.1}",
                    telemetry.max_temp_c.unwrap_or(0.0)
                )),
                evidence,
                remediation_id: None,
                safe_autofix: false,
                manual_steps: vec![lang.pick(
                    "Fan egrisini, hava akisini ve yuksek CPU/GPU tuketen surecleri kontrol edin.",
                    "Inspect fan curves, airflow, and high CPU/GPU load processes.",
                )],
            },
            telemetry,
        );
    }

    let warm_or_throttled = telemetry.max_temp_c.is_some_and(|t| t >= 85.0)
        || telemetry.package_throttle_events > 0
        || telemetry.core_throttle_events > 0
        || telemetry.gpu_throttle_events > 0;
    if warm_or_throttled {
        return (
            CheckFinding {
                check_id: "HW-003".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Warn,
                title,
                summary: lang.pick(
                    "Yuksek sicaklik (>=85 C) veya termal frekans kisitlamasi (throttling) gozlendi.",
                    "Elevated temperature (>=85 C) or thermal throttling events detected.",
                ),
                root_cause: Some(format!(
                    "max_temp_c={:?}, pkg_throttle={}, core_throttle={}",
                    telemetry.max_temp_c,
                    telemetry.package_throttle_events,
                    telemetry.core_throttle_events
                )),
                evidence,
                remediation_id: None,
                safe_autofix: false,
                manual_steps: vec![lang.pick(
                    "Sogutma ve guc profilini (`blaze-optimize balanced` veya `powersave`) kontrol edin.",
                    "Check cooling performance and consider `blaze-optimize balanced` or `powersave`.",
                )],
            },
            telemetry,
        );
    }

    (
        CheckFinding {
            check_id: "HW-003".into(),
            category: DiagCategory::Hardware,
            severity: Severity::Ok,
            title,
            summary: lang.pick(
                &format!(
                    "Termal degerler normal (maks {:.1} C, throttle=0).",
                    telemetry.max_temp_c.unwrap_or(0.0)
                ),
                &format!(
                    "Thermals healthy (max {:.1} C, zero throttle events).",
                    telemetry.max_temp_c.unwrap_or(0.0)
                ),
            ),
            root_cause: None,
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        },
        telemetry,
    )
}

fn parse_psi_file(path: &Path) -> Option<PsiDomainMetrics> {
    let raw = read_safe_string(path)?;
    let mut some_avg10 = None;
    let mut some_avg60 = None;
    let mut full_avg10 = None;
    let mut full_avg60 = None;

    for line in raw.lines() {
        let mut parts = line.split_whitespace();
        let Some(kind) = parts.next() else {
            continue;
        };
        let mut a10 = None;
        let mut a60 = None;
        for tok in parts {
            if let Some(v) = tok.strip_prefix("avg10=").and_then(|s| s.parse::<f64>().ok()) {
                a10 = Some(v);
            } else if let Some(v) = tok.strip_prefix("avg60=").and_then(|s| s.parse::<f64>().ok()) {
                a60 = Some(v);
            }
        }
        match kind {
            "some" => {
                some_avg10 = a10;
                some_avg60 = a60;
            }
            "full" => {
                full_avg10 = a10;
                full_avg60 = a60;
            }
            _ => {}
        }
    }

    Some(PsiDomainMetrics {
        some_avg10: some_avg10?,
        some_avg60: some_avg60.unwrap_or(0.0),
        full_avg10,
        full_avg60,
    })
}

fn check_hw_004(ctx: &DiagContext) -> (CheckFinding, MemorySwapTelemetry) {
    let lang = ctx.lang;
    let title = hw_title("HW-004", lang, "ZRAM compression and Linux PSI pressure");
    let proc_root = &ctx.proc_root;
    let sys_root = ctx.resolve_sys_root();

    if !is_live_root(&ctx.target_root)
        && !ctx.allow_offline_hardware_probes
        && proc_root == Path::new("/proc")
    {
        return (
            CheckFinding {
                check_id: "HW-004".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Skip,
                title,
                summary: lang.pick(
                    "Cevrimdisi `--target-root` modunda canli ZRAM/PSI denetimi atlandi.",
                    "Skipped live ZRAM and PSI probe in offline --target-root mode.",
                ),
                root_cause: None,
                evidence: vec![format!("target_root={}", ctx.target_root.display())],
                remediation_id: None,
                safe_autofix: false,
                manual_steps: Vec::new(),
            },
            MemorySwapTelemetry::default(),
        );
    }

    let meminfo_path = proc_root.join("meminfo");
    let meminfo_raw = read_safe_string(&meminfo_path);
    let psi_cpu = parse_psi_file(&proc_root.join("pressure/cpu"));
    let psi_mem = parse_psi_file(&proc_root.join("pressure/memory"));
    let psi_io = parse_psi_file(&proc_root.join("pressure/io"));

    if meminfo_raw.is_none() && psi_mem.is_none() && psi_io.is_none() && psi_cpu.is_none() {
        return (
            CheckFinding {
                check_id: "HW-004".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Skip,
                title,
                summary: lang.pick(
                    "`/proc/meminfo` ve `/proc/pressure` okunamadi; ZRAM/PSI denetimi atlandi.",
                    "Neither `/proc/meminfo` nor `/proc/pressure` could be read; ZRAM/PSI check skipped.",
                ),
                root_cause: None,
                evidence: vec![format!("proc_root={}", proc_root.display())],
                remediation_id: None,
                safe_autofix: false,
                manual_steps: Vec::new(),
            },
            MemorySwapTelemetry::default(),
        );
    }

    let mut telemetry = MemorySwapTelemetry::default();
    if let Some(ref raw) = meminfo_raw {
        let mut mem_total_kb = 0u64;
        let mut mem_avail_kb = 0u64;
        let mut swap_total_kb = 0u64;
        let mut swap_free_kb = 0u64;
        for line in raw.lines() {
            let mut it = line.split_whitespace();
            let Some(k) = it.next() else {
                continue;
            };
            let Some(v) = it.next().and_then(|s| s.parse::<u64>().ok()) else {
                continue;
            };
            match k {
                "MemTotal:" => mem_total_kb = v,
                "MemAvailable:" => mem_avail_kb = v,
                "SwapTotal:" => swap_total_kb = v,
                "SwapFree:" => swap_free_kb = v,
                _ => {}
            }
        }
        telemetry.mem_total_mib = mem_total_kb / 1024;
        telemetry.mem_available_mib = mem_avail_kb / 1024;
        telemetry.swap_total_mib = swap_total_kb / 1024;
        telemetry.swap_used_mib = swap_total_kb.saturating_sub(swap_free_kb) / 1024;
    }

    let sys_block = sys_root.join("block");
    if let Ok(rd) = fs::read_dir(&sys_block) {
        let mut zrams: Vec<_> = rd
            .flatten()
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                n.starts_with("zram").then_some((n, e.path()))
            })
            .collect();
        zrams.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, path) in zrams {
            let disksize_bytes = read_safe_u64(&path.join("disksize")).unwrap_or(0);
            if disksize_bytes == 0 {
                continue;
            }
            let mm_stat = read_safe_string(&path.join("mm_stat")).unwrap_or_default();
            let nums: Vec<u64> = mm_stat
                .split_whitespace()
                .filter_map(|s| s.parse::<u64>().ok())
                .collect();
            let orig_data_bytes = nums.first().copied().unwrap_or(0);
            let compr_data_bytes = nums.get(1).copied().unwrap_or(0);
            let mem_used_total_bytes = nums.get(2).copied().unwrap_or(0);
            let compression_ratio = if compr_data_bytes > 0 {
                Some((orig_data_bytes as f64) / (compr_data_bytes as f64))
            } else {
                None
            };
            telemetry.zram_devices.push(ZramDeviceTelemetry {
                device: format!("/dev/{name}"),
                disksize_bytes,
                orig_data_bytes,
                compr_data_bytes,
                mem_used_total_bytes,
                compression_ratio,
            });
        }
    }

    telemetry.psi = PsiMetrics {
        cpu: psi_cpu.clone(),
        memory: psi_mem.clone(),
        io: psi_io.clone(),
    };

    let mut evidence = vec![format!(
        "mem_avail={}MiB/{}MiB swap_used={}MiB/{}MiB",
        telemetry.mem_available_mib,
        telemetry.mem_total_mib,
        telemetry.swap_used_mib,
        telemetry.swap_total_mib
    )];
    for z in &telemetry.zram_devices {
        evidence.push(format!(
            "{}: disk={}MiB ratio={}",
            z.device,
            z.disksize_bytes / (1024 * 1024),
            z.compression_ratio
                .map(|r| format!("{r:.2}x"))
                .unwrap_or_else(|| "idle".into())
        ));
    }
    if let Some(ref m) = telemetry.psi.memory {
        evidence.push(format!(
            "psi_mem: some_avg10={:.2} full_avg10={:.2}",
            m.some_avg10,
            m.full_avg10.unwrap_or(0.0)
        ));
    }
    if let Some(ref i) = telemetry.psi.io {
        evidence.push(format!(
            "psi_io: some_avg10={:.2} full_avg10={:.2}",
            i.some_avg10,
            i.full_avg10.unwrap_or(0.0)
        ));
    }
    if let Some(ref c) = telemetry.psi.cpu {
        evidence.push(format!("psi_cpu: some_avg10={:.2}", c.some_avg10));
    }

    let low_avail_critical = telemetry.mem_total_mib > 0
        && telemetry.mem_available_mib.saturating_mul(100) / telemetry.mem_total_mib < 5
        && telemetry.swap_total_mib > 0
        && telemetry.swap_used_mib.saturating_mul(100) / telemetry.swap_total_mib >= 90;
    let mem_full_crit = psi_mem
        .as_ref()
        .and_then(|m| m.full_avg10)
        .is_some_and(|v| v >= 25.0);

    if mem_full_crit || low_avail_critical {
        return (
            CheckFinding {
                check_id: "HW-004".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Fail,
                title,
                summary: lang.pick(
                    "Kritik bellek/takas baskisi (PSI full veya kritik dusuk MemAvailable).",
                    "Critical memory/swap thrashing pressure detected (PSI memory full or near-OOM).",
                ),
                root_cause: Some("critical_memory_psi_or_swap_exhaustion".into()),
                evidence,
                remediation_id: None,
                safe_autofix: false,
                manual_steps: vec![lang.pick(
                    "Yuksek bellek tuketen uygulamalari kapatin ve `/usr/libexec/blazeos-mglru-policy status` ciktisini inceleyin.",
                    "Close high-memory workloads and inspect `/usr/libexec/blazeos-mglru-policy status`.",
                )],
            },
            telemetry,
        );
    }

    let swap_high = telemetry.swap_total_mib > 0
        && telemetry.swap_used_mib.saturating_mul(100) / telemetry.swap_total_mib >= 80;
    let psi_warn = psi_mem
        .as_ref()
        .is_some_and(|m| m.some_avg10 >= 15.0 || m.full_avg10.is_some_and(|f| f >= 5.0))
        || psi_io
            .as_ref()
            .and_then(|i| i.full_avg10)
            .is_some_and(|f| f >= 25.0)
        || psi_cpu.as_ref().is_some_and(|c| c.some_avg10 >= 60.0);

    if psi_warn || swap_high {
        return (
            CheckFinding {
                check_id: "HW-004".into(),
                category: DiagCategory::Hardware,
                severity: Severity::Warn,
                title,
                summary: lang.pick(
                    "Yuksek Linux PSI baskisi veya yuksek ZRAM/takas kullanimi tespit edildi.",
                    "Elevated Linux PSI pressure or >=80% ZRAM/swap usage detected.",
                ),
                root_cause: Some("elevated_psi_or_swap_usage".into()),
                evidence,
                remediation_id: None,
                safe_autofix: false,
                manual_steps: vec![lang.pick(
                    "Arka plan bellek tuketimini ve MGLRU geri cekilme durumunu kontrol edin.",
                    "Review background memory usage and MGLRU backoff state.",
                )],
            },
            telemetry,
        );
    }

    (
        CheckFinding {
            check_id: "HW-004".into(),
            category: DiagCategory::Hardware,
            severity: Severity::Ok,
            title,
            summary: lang.pick(
                "ZRAM ve Linux PSI bellek/G-C baskisi normal aralikta.",
                "ZRAM and Linux PSI CPU/memory/I/O pressure are within healthy limits.",
            ),
            root_cause: None,
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        },
        telemetry,
    )
}

/// Evaluates all four hardware health rules (`HW-001`..`HW-004`) and returns structured telemetry.
pub fn evaluate_hardware_category(ctx: &DiagContext) -> (Vec<CheckFinding>, HardwareTelemetry) {
    let (f1, btrfs_devices) = check_hw_001(ctx);
    let (f2, storage_devices) = check_hw_002(ctx);
    let (f3, thermal) = check_hw_003(ctx);
    let (f4, memory_swap) = check_hw_004(ctx);

    let telemetry = HardwareTelemetry {
        btrfs_devices,
        storage_devices,
        thermal,
        memory_swap,
    };

    (
        vec![
            f1.sanitized(),
            f2.sanitized(),
            f3.sanitized(),
            f4.sanitized(),
        ],
        telemetry,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_arm64_mmcblk_devices_and_excludes_boot_rpmb_partitions() {
        assert!(is_physical_block_name("mmcblk0"));
        assert!(is_physical_block_name("mmcblk1"));
        assert!(!is_physical_block_name("mmcblk0boot0"));
        assert!(!is_physical_block_name("mmcblk0boot1"));
        assert!(!is_physical_block_name("mmcblk0rpmb"));
        assert!(is_physical_block_name("nvme0n1"));
        assert!(is_physical_block_name("vda"));
        assert!(is_physical_block_name("sda"));
        assert!(!is_physical_block_name("loop0"));
        assert!(!is_physical_block_name("zram0"));
        assert!(!is_physical_block_name("dm-0"));

        assert_eq!(classify_block_kind("mmcblk0"), "mmc");
        assert_eq!(classify_block_kind("nvme0n1"), "nvme");
        assert_eq!(classify_block_kind("vda"), "virtio");
        assert_eq!(classify_block_kind("sda"), "sata");
    }
}
