//! Persistent-data compatibility checks across root upgrades/rollbacks
//! for `/var/lib/flatpak`, `/var/lib/containers`, and `/var/lib/libvirt`.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::LayoutError;

/// Compatibility status level for one persistent data store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompatSeverity {
    Ok,
    Warning,
    BlockingDrift,
}

/// Diagnostic finding for a single persistent data store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatFinding {
    pub component: String,
    pub severity: CompatSeverity,
    pub summary: String,
    pub detail: Option<String>,
}

/// Aggregated persistent-data compatibility report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatReport {
    pub blocking_drift_detected: bool,
    pub findings: Vec<CompatFinding>,
}

fn parse_ini_key(content: &str, section: &str, key: &str) -> Option<String> {
    let mut in_section = false;
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_section = line[1..line.len() - 1].trim() == section;
            continue;
        }
        if in_section {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == key {
                    return Some(v.trim().trim_matches('"').to_owned());
                }
            }
        }
    }
    None
}

fn check_flatpak(target_root: &Path) -> CompatFinding {
    let cfg = target_root.join("var/lib/flatpak/repo/config");
    if !cfg.is_file() {
        return CompatFinding {
            component: "flatpak".into(),
            severity: CompatSeverity::Ok,
            summary: "no system Flatpak OSTree repository initialized".into(),
            detail: None,
        };
    }
    match fs::read_to_string(&cfg) {
        Ok(text) => match parse_ini_key(&text, "core", "repo_version") {
            Some(ver) if ver == "1" => CompatFinding {
                component: "flatpak".into(),
                severity: CompatSeverity::Ok,
                summary: "Flatpak OSTree repository schema matches version 1".into(),
                detail: None,
            },
            Some(other) => CompatFinding {
                component: "flatpak".into(),
                severity: CompatSeverity::BlockingDrift,
                summary: format!("unsupported Flatpak repo_version '{other}' (expected 1)"),
                detail: Some(cfg.display().to_string()),
            },
            None => CompatFinding {
                component: "flatpak".into(),
                severity: CompatSeverity::Warning,
                summary: "Flatpak repo/config missing core.repo_version".into(),
                detail: Some(cfg.display().to_string()),
            },
        },
        Err(err) => CompatFinding {
            component: "flatpak".into(),
            severity: CompatSeverity::BlockingDrift,
            summary: format!("unreadable Flatpak repo/config: {err}"),
            detail: None,
        },
    }
}

fn parse_storage_driver(storage_conf: &str) -> Option<String> {
    parse_ini_key(storage_conf, "storage", "driver")
}

fn check_containers(target_root: &Path) -> CompatFinding {
    let storage_root = target_root.join("var/lib/containers/storage");
    if !storage_root.is_dir() {
        return CompatFinding {
            component: "containers".into(),
            severity: CompatSeverity::Ok,
            summary: "no Podman container storage initialized".into(),
            detail: None,
        };
    }

    let has_overlay = storage_root.join("overlay-images").is_dir()
        || storage_root.join("overlay").is_dir();
    let has_btrfs = storage_root.join("btrfs").is_dir()
        || storage_root.join("btrfs-images").is_dir();

    let conf_path = target_root.join("etc/containers/storage.conf");
    let configured_driver = fs::read_to_string(&conf_path)
        .ok()
        .and_then(|s| parse_storage_driver(&s));

    match (configured_driver.as_deref(), has_overlay, has_btrfs) {
        (Some("overlay"), false, true) => CompatFinding {
            component: "containers".into(),
            severity: CompatSeverity::BlockingDrift,
            summary: "/etc/containers/storage.conf specifies driver 'overlay' while persistent data uses 'btrfs'".into(),
            detail: Some(conf_path.display().to_string()),
        },
        (Some("btrfs"), true, false) => CompatFinding {
            component: "containers".into(),
            severity: CompatSeverity::BlockingDrift,
            summary: "/etc/containers/storage.conf specifies driver 'btrfs' while persistent data uses 'overlay'".into(),
            detail: Some(conf_path.display().to_string()),
        },
        (driver, true, true) => CompatFinding {
            component: "containers".into(),
            severity: CompatSeverity::Warning,
            summary: format!(
                "both overlay and btrfs directories exist under container storage (configured={})",
                driver.unwrap_or("default"),
            ),
            detail: Some(storage_root.display().to_string()),
        },
        (driver, _, _) => CompatFinding {
            component: "containers".into(),
            severity: CompatSeverity::Ok,
            summary: format!(
                "container storage driver compatible (configured={}, overlay={}, btrfs={})",
                driver.unwrap_or("default"),
                has_overlay,
                has_btrfs
            ),
            detail: None,
        },
    }
}

fn check_libvirt(target_root: &Path) -> CompatFinding {
    let data_dir = target_root.join("var/lib/libvirt");
    let etc_qemu = target_root.join("etc/libvirt/qemu");
    if !data_dir.is_dir() {
        return CompatFinding {
            component: "libvirt".into(),
            severity: CompatSeverity::Ok,
            summary: "no Libvirt persistent VM state initialized".into(),
            detail: None,
        };
    }

    if etc_qemu.is_dir() {
        if let Ok(entries) = fs::read_dir(&etc_qemu) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("xml") {
                    if let Ok(xml) = fs::read_to_string(&p) {
                        if !xml.contains("<domain") {
                            return CompatFinding {
                                component: "libvirt".into(),
                                severity: CompatSeverity::BlockingDrift,
                                summary: format!(
                                    "malformed libvirt domain XML in {}: missing <domain>",
                                    p.display()
                                ),
                                detail: None,
                            };
                        }
                    }
                }
            }
        }
    }

    CompatFinding {
        component: "libvirt".into(),
        severity: CompatSeverity::Ok,
        summary: "Libvirt persistent images and /etc/libvirt domains are consistent".into(),
        detail: None,
    }
}

/// Inspects Flatpak, Containers, and Libvirt persistent data vs `/etc` configurations.
pub fn check_persistent_compat(target_root: &Path) -> Result<CompatReport, LayoutError> {
    let findings = vec![
        check_flatpak(target_root),
        check_containers(target_root),
        check_libvirt(target_root),
    ];
    let blocking_drift_detected = findings
        .iter()
        .any(|f| f.severity == CompatSeverity::BlockingDrift);
    Ok(CompatReport {
        blocking_drift_detected,
        findings,
    })
}
