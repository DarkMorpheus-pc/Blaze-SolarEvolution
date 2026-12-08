//! BootLoaderSpec (BLS) template lookup and self-contained `boot-entry.conf` rewriting.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::error::PinError;

/// Builds the canonical BLS entry identifier stored in `boot-entry.conf` and `Manifest`.
pub fn make_bls_entry_id(gen_id: &str, kver: &str) -> String {
    format!("blaze-gen-{gen_id}-{kver}")
}

/// Locates an existing host BLS entry for `kver`, ignoring rescue, debug, snapshot, and gen entries.
pub fn find_bls_template(boot_root: &Path, kver: &str) -> Option<PathBuf> {
    let entries_dir = boot_root.join("loader/entries");
    if !entries_dir.is_dir() {
        return None;
    }

    let mut files: Vec<PathBuf> = fs::read_dir(&entries_dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.ends_with(".conf")
                && !name.contains("rescue")
                && !name.contains("~debug")
                && !name.starts_with("blaze-snap-")
                && !name.starts_with("0-blaze-snap-")
                && !name.contains("-0-blaze-snap-")
                && !name.starts_with("blaze-gen-")
                && !name.starts_with("blaze-rollback-")
        })
        .collect();
    files.sort();

    // First pass: filename ends with `-{kver}.conf`
    if let Some(exact) = files.iter().find(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(&format!("-{kver}.conf")))
    }) {
        return Some(exact.clone());
    }

    // Second pass: `version <kver>` or `linux .../vmlinuz-<kver>`
    let target_vmlinuz = format!("vmlinuz-{kver}");
    for path in files {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        for line in content.lines() {
            let trimmed = line.trim();
            if let Some(ver) = trimmed.strip_prefix("version") {
                if ver.trim() == kver {
                    return Some(path);
                }
            }
            if let Some(linux_path) = trimmed.strip_prefix("linux") {
                if linux_path.trim().ends_with(&target_vmlinuz) {
                    return Some(path);
                }
            }
        }
    }

    None
}

fn detect_boot_prefix_from_linux(linux_value: &str) -> &str {
    let trimmed = linux_value.trim();
    if trimmed.starts_with("/boot/") {
        "/boot"
    } else {
        ""
    }
}

fn default_boot_prefix(target_root: &Path, boot_root: &Path) -> &'static str {
    let same_fs = match (fs::metadata(target_root), fs::metadata(boot_root)) {
        (Ok(tm), Ok(bm)) => tm.dev() == bm.dev(),
        _ => false,
    };
    if same_fs && boot_root == target_root.join("boot") {
        "/boot"
    } else {
        ""
    }
}

fn rewrite_initrd_line(raw_initrd_val: &str, new_initramfs: &str) -> String {
    let tokens: Vec<&str> = raw_initrd_val.split_whitespace().collect();
    if tokens.is_empty() {
        return new_initramfs.to_owned();
    }
    let mut out = Vec::with_capacity(tokens.len());
    let mut replaced = false;
    for (idx, tok) in tokens.iter().enumerate() {
        if tok.contains("initramfs") || (!replaced && idx + 1 == tokens.len() && !tok.contains("ucode"))
        {
            out.push(new_initramfs.to_owned());
            replaced = true;
        } else {
            out.push((*tok).to_owned());
        }
    }
    if !replaced {
        out.push(new_initramfs.to_owned());
    }
    out.join(" ")
}

/// Renders a standalone `boot-entry.conf` pointing `linux` and `initrd` into
/// `<prefix>/blaze-generations/<gen_id>/`.
pub fn render_pinned_bls_entry(
    boot_root: &Path,
    target_root: &Path,
    gen_id: &str,
    kver: &str,
) -> Result<(String, String), PinError> {
    let bls_id = make_bls_entry_id(gen_id, kver);
    let template_opt = find_bls_template(boot_root, kver);

    if let Some(tpl_path) = template_opt {
        let tpl = fs::read_to_string(&tpl_path)?;
        let prefix = tpl
            .lines()
            .find_map(|l| l.trim().strip_prefix("linux").map(detect_boot_prefix_from_linux))
            .unwrap_or_else(|| default_boot_prefix(target_root, boot_root));

        let new_linux = format!("{prefix}/blaze-generations/{gen_id}/vmlinuz-{kver}");
        let new_initrd = format!("{prefix}/blaze-generations/{gen_id}/initramfs-{kver}.img");

        let mut lines = Vec::new();
        let mut saw_id = false;
        let mut saw_title = false;
        let mut saw_linux = false;
        let mut saw_initrd = false;

        for raw in tpl.lines() {
            let trimmed = raw.trim();
            if trimmed.starts_with("id ") || trimmed.starts_with("id\t") {
                lines.push(format!("id {bls_id}"));
                saw_id = true;
            } else if let Some(rest) = trimmed.strip_prefix("title") {
                let orig = rest.trim();
                let clean_orig = orig.split(" [Blaze Generation ").next().unwrap_or(orig).trim();
                let title_body = if clean_orig.is_empty() {
                    format!("BlazeOS ({kver})")
                } else {
                    clean_orig.to_owned()
                };
                lines.push(format!("title {title_body} [Blaze Generation {gen_id}]"));
                saw_title = true;
            } else if trimmed.starts_with("linux ") || trimmed.starts_with("linux\t") {
                lines.push(format!("linux {new_linux}"));
                saw_linux = true;
            } else if let Some(rest) = trimmed.strip_prefix("initrd") {
                let rewritten = rewrite_initrd_line(rest, &new_initrd);
                lines.push(format!("initrd {rewritten}"));
                saw_initrd = true;
            } else {
                lines.push(raw.to_owned());
            }
        }

        if !saw_title {
            lines.insert(0, format!("title BlazeOS ({kver}) [Blaze Generation {gen_id}]"));
        }
        if !saw_id {
            lines.push(format!("id {bls_id}"));
        }
        if !saw_linux {
            lines.push(format!("linux {new_linux}"));
        }
        if !saw_initrd {
            lines.push(format!("initrd {new_initrd}"));
        }

        let mut out = lines.join("\n");
        out.push('\n');
        return Ok((bls_id, out));
    }

    // Fallback synthesis when host `/boot/loader/entries` has no template for `kver`.
    let prefix = default_boot_prefix(target_root, boot_root);
    let options = fs::read_to_string(target_root.join("etc/kernel/cmdline"))
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_default();

    let mut out_lines = vec![
        format!("title BlazeOS ({kver}) [Blaze Generation {gen_id}]"),
        format!("version {kver}"),
        format!("linux {prefix}/blaze-generations/{gen_id}/vmlinuz-{kver}"),
        format!("initrd {prefix}/blaze-generations/{gen_id}/initramfs-{kver}.img"),
        format!("id {bls_id}"),
    ];
    if !options.is_empty() {
        out_lines.push(format!("options {options}"));
    }
    let mut rendered = out_lines.join("\n");
    rendered.push('\n');
    Ok((bls_id, rendered))
}
