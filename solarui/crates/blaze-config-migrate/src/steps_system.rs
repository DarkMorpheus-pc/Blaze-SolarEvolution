//! Numbered, idempotent system-scope migrations replacing non-reversible RPM scriptlets.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use solar_common::persistence::atomic_write;

use crate::error::MigrateError;
use crate::ledger::safe_join_regular;

#[derive(Debug, Clone)]
pub struct PlannedMutation {
    pub rel_path: PathBuf,
    pub new_content: Option<Vec<u8>>, // None means remove regular file cleanly
    pub mode: u32,
}

#[derive(Debug, Clone)]
pub enum StepCheck {
    AlreadySatisfied,
    NeedsApply {
        summary: String,
        mutations: Vec<PlannedMutation>,
    },
}

pub trait MigrationStepDef {
    fn id(&self) -> &'static str;
    fn number(&self) -> u32;
    fn description(&self) -> &'static str;
    fn plan(&self, root: &Path) -> Result<StepCheck, MigrateError>;
    fn post_apply_hook(&self, _root: &Path) -> Result<(), MigrateError> {
        Ok(())
    }
    fn post_rollback_hook(&self, _root: &Path) -> Result<(), MigrateError> {
        Ok(())
    }
}

pub fn execute_mutations(root: &Path, mutations: &[PlannedMutation]) -> Result<Vec<String>, MigrateError> {
    let mut changed = Vec::with_capacity(mutations.len());
    for mut_op in mutations {
        let abs = safe_join_regular(root, &mut_op.rel_path)?;
        match &mut_op.new_content {
            Some(bytes) => {
                atomic_write(&abs, bytes)?;
                fs::set_permissions(&abs, fs::Permissions::from_mode(mut_op.mode))?;
            }
            None => {
                if let Ok(meta) = fs::symlink_metadata(&abs) {
                    if meta.file_type().is_file() {
                        fs::remove_file(&abs)?;
                    }
                }
            }
        }
        changed.push(mut_op.rel_path.to_string_lossy().to_string());
    }
    Ok(changed)
}

fn read_regular_if_exists(root: &Path, rel: &str) -> Result<Option<(String, u32)>, MigrateError> {
    let abs = safe_join_regular(root, Path::new(rel))?;
    match fs::symlink_metadata(&abs) {
        Ok(meta) => {
            if !meta.file_type().is_file() {
                return Err(MigrateError::UnsafePath(format!(
                    "expected regular file at {}",
                    abs.display()
                )));
            }
            let mode = meta.permissions().mode() & 0o7777;
            let text = fs::read_to_string(&abs)?;
            Ok(Some((text, mode)))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(MigrateError::Io(e)),
    }
}

/// 0001: Ensure `/etc/xdg/mimeapps.list` registers Nautilus for `inode/directory` under `[Default Applications]`.
struct Step0001Mimeapps;

impl MigrationStepDef for Step0001Mimeapps {
    fn id(&self) -> &'static str {
        "0001_xdg_mimeapps_nautilus"
    }
    fn number(&self) -> u32 {
        1
    }
    fn description(&self) -> &'static str {
        "Register org.gnome.Nautilus.desktop for inode/directory in /etc/xdg/mimeapps.list"
    }

    fn plan(&self, root: &Path) -> Result<StepCheck, MigrateError> {
        let rel = "etc/xdg/mimeapps.list";
        let Some((text, mode)) = read_regular_if_exists(root, rel)? else {
            return Ok(StepCheck::AlreadySatisfied);
        };

        let mut in_default_apps = false;
        let mut has_section = false;
        let mut has_inode_dir = false;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                in_default_apps = trimmed == "[Default Applications]";
                if in_default_apps {
                    has_section = true;
                }
            } else if in_default_apps && trimmed.starts_with("inode/directory=") {
                has_inode_dir = true;
                break;
            }
        }

        if !has_section || has_inode_dir {
            return Ok(StepCheck::AlreadySatisfied);
        }

        let mut out = String::with_capacity(text.len() + 48);
        let mut inserted = false;
        for line in text.lines() {
            out.push_str(line);
            out.push('\n');
            if !inserted && line.trim() == "[Default Applications]" {
                out.push_str("inode/directory=org.gnome.Nautilus.desktop\n");
                inserted = true;
            }
        }
        if !text.ends_with('\n') && out.ends_with('\n') && !inserted {
            out.pop();
        }

        Ok(StepCheck::NeedsApply {
            summary: "Add inode/directory=org.gnome.Nautilus.desktop".to_string(),
            mutations: vec![PlannedMutation {
                rel_path: PathBuf::from(rel),
                new_content: Some(out.into_bytes()),
                mode,
            }],
        })
    }
}

/// 0002: Migrate legacy maldives/weston SDDM entries to Pixie and Niri greeter compositor.
struct Step0002SddmPixie;

impl MigrationStepDef for Step0002SddmPixie {
    fn id(&self) -> &'static str {
        "0002_sddm_pixie_niri_greeter"
    }
    fn number(&self) -> u32 {
        2
    }
    fn description(&self) -> &'static str {
        "Migrate legacy maldives/weston SDDM settings to Pixie and blazeos-sddm-compositor"
    }

    fn plan(&self, root: &Path) -> Result<StepCheck, MigrateError> {
        let mut mutations = Vec::new();

        if let Some((text, mode)) = read_regular_if_exists(root, "etc/sddm.conf")? {
            let has_active_cursor_theme = text
                .lines()
                .any(|l| l.trim_start().starts_with("CursorTheme="));
            let mut changed = false;
            let mut out = String::with_capacity(text.len() + 32);
            for line in text.lines() {
                if line == "Current=maldives" {
                    out.push_str("Current=pixie\n");
                    changed = true;
                } else if !has_active_cursor_theme && line.starts_with("#CursorTheme=") {
                    out.push_str("CursorTheme=Moga-Cursor\nCursorSize=32\n");
                    changed = true;
                } else {
                    out.push_str(line);
                    out.push('\n');
                }
            }
            if changed {
                mutations.push(PlannedMutation {
                    rel_path: PathBuf::from("etc/sddm.conf"),
                    new_content: Some(out.into_bytes()),
                    mode,
                });
            }
        }

        if let Some((text, mode)) = read_regular_if_exists(root, "etc/sddm.conf.d/10-blaze-theme.conf")?
        {
            let mut changed = false;
            let mut out = String::with_capacity(text.len() + 32);
            for line in text.lines() {
                if line.starts_with("CompositorCommand=weston") {
                    out.push_str("CompositorCommand=/usr/libexec/blazeos-sddm-compositor\n");
                    changed = true;
                } else {
                    out.push_str(line);
                    out.push('\n');
                }
            }
            if changed {
                mutations.push(PlannedMutation {
                    rel_path: PathBuf::from("etc/sddm.conf.d/10-blaze-theme.conf"),
                    new_content: Some(out.into_bytes()),
                    mode,
                });
            }
        }

        if mutations.is_empty() {
            Ok(StepCheck::AlreadySatisfied)
        } else {
            Ok(StepCheck::NeedsApply {
                summary: "Upgrade legacy SDDM maldives/weston settings".to_string(),
                mutations,
            })
        }
    }
}

/// 0003: Ensure `/etc/plymouth/plymouthd.conf` sets KMS wait parameters cleanly under `[Daemon]`.
struct Step0003PlymouthKms;

impl MigrationStepDef for Step0003PlymouthKms {
    fn id(&self) -> &'static str {
        "0003_plymouth_kms_splash"
    }
    fn number(&self) -> u32 {
        3
    }
    fn description(&self) -> &'static str {
        "Set DeviceTimeout=4, UseSimpledrm=0, UseSimpledrmNoLuks=0 in /etc/plymouth/plymouthd.conf"
    }

    fn plan(&self, root: &Path) -> Result<StepCheck, MigrateError> {
        let rel = "etc/plymouth/plymouthd.conf";
        let Some((text, mode)) = read_regular_if_exists(root, rel)? else {
            return Ok(StepCheck::AlreadySatisfied);
        };

        let mut in_daemon = false;
        let mut has_daemon = false;
        let mut theme_val: Option<String> = None;
        let mut has_dt = false;
        let mut has_sdrm = false;
        let mut has_sdrm_nl = false;

        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                in_daemon = trimmed == "[Daemon]";
                if in_daemon {
                    has_daemon = true;
                }
                continue;
            }
            if !in_daemon || trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                match k.trim() {
                    "Theme" => theme_val = Some(v.trim().to_string()),
                    "DeviceTimeout" => has_dt = v.trim() == "4",
                    "UseSimpledrm" => has_sdrm = v.trim() == "0",
                    "UseSimpledrmNoLuks" => has_sdrm_nl = v.trim() == "0",
                    _ => {}
                }
            }
        }

        if !has_daemon || (has_dt && has_sdrm && has_sdrm_nl) {
            return Ok(StepCheck::AlreadySatisfied);
        }
        if let Some(t) = theme_val.as_deref() {
            if t != "blazeos" {
                // Respect non-blazeos admin theme choices.
                return Ok(StepCheck::AlreadySatisfied);
            }
        }

        let mut lines_out = Vec::new();
        let mut cur_daemon = false;
        let mut saw_dt = false;
        let mut saw_sdrm = false;
        let mut saw_sdrm_nl = false;

        let flush_missing = |dst: &mut Vec<String>, dt: &mut bool, s1: &mut bool, s2: &mut bool| {
            if !*dt {
                dst.push("DeviceTimeout=4".to_string());
                *dt = true;
            }
            if !*s1 {
                dst.push("UseSimpledrm=0".to_string());
                *s1 = true;
            }
            if !*s2 {
                dst.push("UseSimpledrmNoLuks=0".to_string());
                *s2 = true;
            }
        };

        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                if cur_daemon {
                    flush_missing(&mut lines_out, &mut saw_dt, &mut saw_sdrm, &mut saw_sdrm_nl);
                }
                cur_daemon = trimmed == "[Daemon]";
                lines_out.push(line.to_string());
                continue;
            }
            if cur_daemon && !trimmed.starts_with('#') {
                if let Some((k, _)) = trimmed.split_once('=') {
                    match k.trim() {
                        "DeviceTimeout" => {
                            lines_out.push("DeviceTimeout=4".to_string());
                            saw_dt = true;
                            continue;
                        }
                        "UseSimpledrm" => {
                            lines_out.push("UseSimpledrm=0".to_string());
                            saw_sdrm = true;
                            continue;
                        }
                        "UseSimpledrmNoLuks" => {
                            lines_out.push("UseSimpledrmNoLuks=0".to_string());
                            saw_sdrm_nl = true;
                            continue;
                        }
                        _ => {}
                    }
                }
            }
            lines_out.push(line.to_string());
        }
        if cur_daemon {
            flush_missing(&mut lines_out, &mut saw_dt, &mut saw_sdrm, &mut saw_sdrm_nl);
        }

        let rendered = lines_out.join("\n") + "\n";
        if rendered == text {
            return Ok(StepCheck::AlreadySatisfied);
        }

        Ok(StepCheck::NeedsApply {
            summary: "Set Plymouth KMS DeviceTimeout=4 and UseSimpledrm=0".to_string(),
            mutations: vec![PlannedMutation {
                rel_path: PathBuf::from(rel),
                new_content: Some(rendered.into_bytes()),
                mode,
            }],
        })
    }
}

/// 0004: Replace obsolete `Papirus-Dark` dconf icon-theme baseline when Papirus-Dark is absent.
struct Step0004DconfIconTheme;

impl MigrationStepDef for Step0004DconfIconTheme {
    fn id(&self) -> &'static str {
        "0004_dconf_legacy_papirus_icon_theme"
    }
    fn number(&self) -> u32 {
        4
    }
    fn description(&self) -> &'static str {
        "Migrate uninstalled Papirus-Dark in /etc/dconf/db/local.d/00-blaze-theme to Colloid-Grey-Dark or Adwaita"
    }

    fn plan(&self, root: &Path) -> Result<StepCheck, MigrateError> {
        let rel = "etc/dconf/db/local.d/00-blaze-theme";
        let Some((text, mode)) = read_regular_if_exists(root, rel)? else {
            return Ok(StepCheck::AlreadySatisfied);
        };
        let papirus = safe_join_regular(root, Path::new("usr/share/icons/Papirus-Dark/index.theme"))?;
        if papirus.exists() || !text.contains("icon-theme='Papirus-Dark'") {
            return Ok(StepCheck::AlreadySatisfied);
        }

        let colloid =
            safe_join_regular(root, Path::new("usr/share/icons/Colloid-Grey-Dark/index.theme"))?;
        let target_theme = if colloid.exists() {
            "icon-theme='Colloid-Grey-Dark'"
        } else {
            "icon-theme='Adwaita'"
        };
        let updated = text.replace("icon-theme='Papirus-Dark'", target_theme);

        Ok(StepCheck::NeedsApply {
            summary: format!("Replace Papirus-Dark with {target_theme}"),
            mutations: vec![PlannedMutation {
                rel_path: PathBuf::from(rel),
                new_content: Some(updated.into_bytes()),
                mode,
            }],
        })
    }

    fn post_apply_hook(&self, root: &Path) -> Result<(), MigrateError> {
        if root == Path::new("/") {
            let _ = Command::new("dconf").arg("update").status();
        }
        Ok(())
    }

    fn post_rollback_hook(&self, root: &Path) -> Result<(), MigrateError> {
        if root == Path::new("/") {
            let _ = Command::new("dconf").arg("update").status();
        }
        Ok(())
    }
}

/// 0005: Remove stale `fedora-workstation.conf` DNF protection when GNOME shell is absent.
struct Step0005UnprotectWorkstation;

impl MigrationStepDef for Step0005UnprotectWorkstation {
    fn id(&self) -> &'static str {
        "0005_unprotect_removed_workstation"
    }
    fn number(&self) -> u32 {
        5
    }
    fn description(&self) -> &'static str {
        "Remove /etc/dnf/protected.d/fedora-workstation.conf when /usr/bin/gnome-shell is not installed"
    }

    fn plan(&self, root: &Path) -> Result<StepCheck, MigrateError> {
        let gnome_shell = safe_join_regular(root, Path::new("usr/bin/gnome-shell"))?;
        if gnome_shell.exists() {
            return Ok(StepCheck::AlreadySatisfied);
        }
        let rel = "etc/dnf/protected.d/fedora-workstation.conf";
        if read_regular_if_exists(root, rel)?.is_none() {
            return Ok(StepCheck::AlreadySatisfied);
        }
        Ok(StepCheck::NeedsApply {
            summary: "Remove stale fedora-workstation.conf protected package rule".to_string(),
            mutations: vec![PlannedMutation {
                rel_path: PathBuf::from(rel),
                new_content: None,
                mode: 0o644,
            }],
        })
    }
}

/// 0006: Upgrade Btrfs `/` and `/home` entries in `/etc/fstab` from `relatime` (or default) to `noatime`
/// to eliminate Btrfs CoW metadata writes on file reads while remaining 100% rollback-safe.
struct Step0006BtrfsNoatimeFstab;

impl MigrationStepDef for Step0006BtrfsNoatimeFstab {
    fn id(&self) -> &'static str {
        "0006_btrfs_noatime_fstab"
    }
    fn number(&self) -> u32 {
        6
    }
    fn description(&self) -> &'static str {
        "Ensure Btrfs / and /home entries in /etc/fstab include noatime to avoid CoW read-metadata writes"
    }

    fn plan(&self, root: &Path) -> Result<StepCheck, MigrateError> {
        let rel = "etc/fstab";
        let Some((text, mode)) = read_regular_if_exists(root, rel)? else {
            return Ok(StepCheck::AlreadySatisfied);
        };

        let mut changed = false;
        let mut out_lines = Vec::new();
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                out_lines.push(line.to_string());
                continue;
            }
            let cols: Vec<&str> = trimmed.split_whitespace().collect();
            if cols.len() >= 4 && cols[2] == "btrfs" && (cols[1] == "/" || cols[1] == "/home") {
                let opts: Vec<&str> = cols[3].split(',').collect();
                let has_noatime = opts.contains(&"noatime");
                let has_explicit_atime = opts.contains(&"atime") || opts.contains(&"strictatime");
                if !has_noatime && !has_explicit_atime {
                    let mut new_opts: Vec<String> = Vec::with_capacity(opts.len() + 1);
                    let mut inserted = false;
                    for o in opts {
                        if o == "relatime" {
                            if !inserted {
                                new_opts.push("noatime".to_string());
                                inserted = true;
                            }
                        } else if o == "defaults" {
                            new_opts.push("noatime".to_string());
                            inserted = true;
                        } else {
                            new_opts.push(o.to_string());
                        }
                    }
                    if !inserted {
                        new_opts.insert(0, "noatime".to_string());
                    }
                    let mut rebuilt = format!("{}\t{}\t{}\t{}", cols[0], cols[1], cols[2], new_opts.join(","));
                    if cols.len() > 4 {
                        for extra in &cols[4..] {
                            rebuilt.push('\t');
                            rebuilt.push_str(extra);
                        }
                    }
                    out_lines.push(rebuilt);
                    changed = true;
                    continue;
                }
            }
            out_lines.push(line.to_string());
        }

        if !changed {
            return Ok(StepCheck::AlreadySatisfied);
        }

        let rendered = out_lines.join("\n") + if text.ends_with('\n') { "\n" } else { "" };
        Ok(StepCheck::NeedsApply {
            summary: "Upgrade Btrfs / and /home mount options to noatime in /etc/fstab".to_string(),
            mutations: vec![PlannedMutation {
                rel_path: PathBuf::from(rel),
                new_content: Some(rendered.into_bytes()),
                mode,
            }],
        })
    }
}

/// 0007: Upgrade legacy `/etc/sysctl.d/99-blaze-optimization.conf` (%config(noreplace)) with 5.16.0
/// kernel hardening (`kptr_restrict = 2`, `bpf_jit_harden = 2`, `ldisc_autoload = 0`,
/// `unprivileged_userfaultfd = 0`, `sysrq = 176`, `sched_autogroup_enabled = 1`) when unmodified by user.
struct Step0007Sysctl516Hardening;

impl MigrationStepDef for Step0007Sysctl516Hardening {
    fn id(&self) -> &'static str {
        "0007_sysctl_516_hardening"
    }
    fn number(&self) -> u32 {
        7
    }
    fn description(&self) -> &'static str {
        "Ensure /etc/sysctl.d/99-blaze-optimization.conf includes 5.16.0 kernel hardening and scheduler keys"
    }

    fn plan(&self, root: &Path) -> Result<StepCheck, MigrateError> {
        let rel = "etc/sysctl.d/99-blaze-optimization.conf";
        let Some((text, mode)) = read_regular_if_exists(root, rel)? else {
            return Ok(StepCheck::AlreadySatisfied);
        };
        if !text.contains("BlazeOS Kernel and Virtual Memory Tuning") {
            return Ok(StepCheck::AlreadySatisfied);
        }

        let has_key = |k: &str| {
            text.lines().any(|l| {
                let t = l.trim();
                !t.starts_with('#') && t.split('=').next().map(|lhs| lhs.trim()) == Some(k)
            })
        };

        let mut changed = false;
        let mut out_lines: Vec<String> = Vec::new();
        for line in text.lines() {
            let t = line.trim();
            if !t.starts_with('#')
                && t.split('=').next().map(|lhs| lhs.trim()) == Some("kernel.kptr_restrict")
                && t.split('=').nth(1).map(|rhs| rhs.trim()) == Some("1")
            {
                out_lines.push("kernel.kptr_restrict = 2".to_string());
                changed = true;
            } else {
                out_lines.push(line.to_string());
            }
        }

        let required_additions = [
            ("kernel.sched_autogroup_enabled", "kernel.sched_autogroup_enabled = 1"),
            ("net.core.bpf_jit_harden", "net.core.bpf_jit_harden = 2"),
            ("dev.tty.ldisc_autoload", "dev.tty.ldisc_autoload = 0"),
            ("vm.unprivileged_userfaultfd", "vm.unprivileged_userfaultfd = 0"),
            ("kernel.sysrq", "kernel.sysrq = 176"),
        ];
        for (k, kv) in required_additions {
            if !has_key(k) {
                out_lines.push(kv.to_string());
                changed = true;
            }
        }

        if !changed {
            return Ok(StepCheck::AlreadySatisfied);
        }

        let rendered = out_lines.join("\n") + "\n";
        Ok(StepCheck::NeedsApply {
            summary: "Upgrade 99-blaze-optimization.conf with 5.16.0 kernel hardening keys".to_string(),
            mutations: vec![PlannedMutation {
                rel_path: PathBuf::from(rel),
                new_content: Some(rendered.into_bytes()),
                mode,
            }],
        })
    }

    fn post_apply_hook(&self, root: &Path) -> Result<(), MigrateError> {
        if root == Path::new("/") {
            let _ = Command::new("sysctl")
                .args(["-p", "/etc/sysctl.d/99-blaze-optimization.conf"])
                .status();
        }
        Ok(())
    }
}

pub fn all_system_steps() -> Vec<Box<dyn MigrationStepDef>> {
    vec![
        Box::new(Step0001Mimeapps),
        Box::new(Step0002SddmPixie),
        Box::new(Step0003PlymouthKms),
        Box::new(Step0004DconfIconTheme),
        Box::new(Step0005UnprotectWorkstation),
        Box::new(Step0006BtrfsNoatimeFstab),
        Box::new(Step0007Sysctl516Hardening),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn step_0006_upgrades_btrfs_relatime_to_noatime_idempotently() {
        let dir = TempDir::new().unwrap();
        let etc = dir.path().join("etc");
        fs::create_dir_all(&etc).unwrap();
        let fstab = etc.join("fstab");
        fs::write(
            &fstab,
            "UUID=1111 /\tbtrfs\tsubvol=root,relatime,compress=zstd:1\t0 0\n\
             UUID=1111 /home\tbtrfs\tsubvol=home,defaults\t0 0\n\
             UUID=2222 /boot/efi\tvfat\tumask=0077\t0 2\n",
        )
        .unwrap();

        let step = Step0006BtrfsNoatimeFstab;
        match step.plan(dir.path()).unwrap() {
            StepCheck::NeedsApply { mutations, .. } => {
                execute_mutations(dir.path(), &mutations).unwrap();
            }
            StepCheck::AlreadySatisfied => panic!("expected fstab migration"),
        }
        let updated = fs::read_to_string(&fstab).unwrap();
        assert!(updated.contains("subvol=root,noatime,compress=zstd:1"));
        assert!(updated.contains("subvol=home,noatime"));
        assert!(updated.contains("/boot/efi\tvfat\tumask=0077"));
        assert!(matches!(
            step.plan(dir.path()).unwrap(),
            StepCheck::AlreadySatisfied
        ));
    }

    #[test]
    fn step_0007_upgrades_legacy_sysctl_hardening_keys() {
        let dir = TempDir::new().unwrap();
        let sysctl_dir = dir.path().join("etc/sysctl.d");
        fs::create_dir_all(&sysctl_dir).unwrap();
        let conf = sysctl_dir.join("99-blaze-optimization.conf");
        fs::write(
            &conf,
            "# BlazeOS Kernel and Virtual Memory Tuning (SolarEvolution 5.15.4)\n\
             kernel.kptr_restrict = 1\n\
             kernel.dmesg_restrict = 1\n",
        )
        .unwrap();

        let step = Step0007Sysctl516Hardening;
        match step.plan(dir.path()).unwrap() {
            StepCheck::NeedsApply { mutations, .. } => {
                execute_mutations(dir.path(), &mutations).unwrap();
            }
            StepCheck::AlreadySatisfied => panic!("expected sysctl migration"),
        }
        let updated = fs::read_to_string(&conf).unwrap();
        assert!(updated.contains("kernel.kptr_restrict = 2"));
        assert!(updated.contains("net.core.bpf_jit_harden = 2"));
        assert!(updated.contains("dev.tty.ldisc_autoload = 0"));
        assert!(updated.contains("vm.unprivileged_userfaultfd = 0"));
        assert!(updated.contains("kernel.sysrq = 176"));
        assert!(matches!(
            step.plan(dir.path()).unwrap(),
            StepCheck::AlreadySatisfied
        ));
    }
}
