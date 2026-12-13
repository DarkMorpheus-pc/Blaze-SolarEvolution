// ==============================================================================
// Blaze Time-Scrubber — Btrfs Reflink Folder & Config Undo Timeline (`Mod+Shift+Z`)
// ==============================================================================
// - Instant, zero-extra-space Btrfs reflink snapshots (`cp --reflink=auto -a`)
//   for user project folders and desktop configuration directories.
// - Hard-blocks protected OS ledgers & secret vaults (`/var/lib/blaze`, `/var/log`,
//   `/var/lib/flatpak`, `/var/lib/containers`, `/var/lib/libvirt`, `.gnupg`, `.ssh`,
//   `.blaze-signing`, `blazeai_secrets.json`).
// - Takes an automatic pre-restore safety snapshot before every restore so every
//   undo is itself undoable.
// ==============================================================================

use gtk4::prelude::*;
use gtk4::{
    Application, ApplicationWindow, Box as GtkBox, Button, Entry, Label, Orientation, Scale,
    ScrolledWindow, Separator,
};
use serde::{Deserialize, Serialize};
use solar_common::t;
use std::cell::RefCell;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_TIMELINE_ENTRIES: usize = 32;
static SNAPSHOT_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TimelineEntry {
    pub id: String,
    pub label: String,
    pub source_path: String,
    pub created_at: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub is_pre_restore_guard: bool,
}

pub fn scrubber_root_dir() -> PathBuf {
    let base = std::env::var("XDG_STATE_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
            PathBuf::from(home).join(".local/state")
        });
    base.join("blazeos").join("time-scrubber")
}

const BLOCKED_SEGMENTS: &[&str] = &[
    ".gnupg",
    ".ssh",
    ".blaze-signing",
    "blazeai_secrets.json",
    "blazeai_mcp_secrets.json",
];

/// Hard safety boundary: Time-Scrubber must NEVER snapshot or overwrite OS recovery ledgers,
/// persistent container/VM stores, private secret vaults, OR any ancestor directory of those
/// paths (such as `/`, `/var`, `/var/lib`, `/etc`, or `$HOME`).
pub fn is_protected_path(path: &Path) -> bool {
    let norm_raw = path.to_string_lossy();
    let norm = norm_raw.trim_end_matches('/');
    if norm.is_empty() {
        return true; // Root directory `/` is always protected
    }
    const BLOCKED_PREFIXES: &[&str] = &[
        "/var/lib/blaze",
        "/var/log",
        "/var/lib/flatpak",
        "/var/lib/containers",
        "/var/lib/libvirt",
        "/boot",
        "/etc/shadow",
        "/proc",
        "/sys",
        "/dev",
    ];
    for p in BLOCKED_PREFIXES {
        // Block if `path` is equal to / inside `p`, OR if `path` is an ancestor of `p` (e.g. `/var`, `/var/lib`, `/etc`)
        if norm == *p
            || norm.starts_with(&format!("{p}/"))
            || p.starts_with(&format!("{norm}/"))
        {
            return true;
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let h = home.trim_end_matches('/');
        if !h.is_empty() && (norm == h || h.starts_with(&format!("{norm}/"))) {
            return true;
        }
    }
    for comp in path.components() {
        let s = comp.as_os_str().to_string_lossy();
        if BLOCKED_SEGMENTS.iter().any(|seg| s == *seg) {
            return true;
        }
    }
    false
}

/// Walks a candidate directory tree (without following symlinks) to verify it contains
/// zero protected secret vaults or signing files before allowing a snapshot or restore.
pub fn contains_protected_descendant(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    for ent in walkdir::WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if let Some(name) = ent.file_name().to_str() {
            if BLOCKED_SEGMENTS.iter().any(|seg| name == *seg) {
                return true;
            }
        }
    }
    false
}

fn dir_stats(path: &Path) -> (usize, u64) {
    let mut files = 0usize;
    let mut bytes = 0u64;
    for ent in walkdir::WalkDir::new(path).into_iter().flatten() {
        if ent.file_type().is_file() {
            files += 1;
            bytes = bytes.saturating_add(ent.metadata().map(|m| m.len()).unwrap_or(0));
        }
    }
    (files, bytes)
}

pub fn capture_snapshot_in(
    root: &Path,
    source_path: &Path,
    label: &str,
    is_pre_restore_guard: bool,
) -> Result<TimelineEntry, String> {
    capture_snapshot_in_opts(root, source_path, label, is_pre_restore_guard, true)
}

fn capture_snapshot_in_opts(
    root: &Path,
    source_path: &Path,
    label: &str,
    is_pre_restore_guard: bool,
    prune_after: bool,
) -> Result<TimelineEntry, String> {
    let meta = fs::symlink_metadata(source_path)
        .map_err(|_| format!("Source path '{}' does not exist", source_path.display()))?;
    if meta.file_type().is_symlink() {
        return Err(format!(
            "Refused to snapshot symlink source '{}'",
            source_path.display()
        ));
    }
    let canon = fs::canonicalize(source_path)
        .map_err(|e| format!("Failed to canonicalize '{}': {e}", source_path.display()))?;
    if is_protected_path(&canon) || contains_protected_descendant(&canon) {
        return Err(format!(
            "Refused to snapshot protected OS/secret path or directory containing secrets: '{}'",
            canon.display()
        ));
    }

    fs::create_dir_all(root).map_err(|e| format!("scrubber mkdir failed: {e}"))?;
    let _ = fs::set_permissions(root, fs::Permissions::from_mode(0o700));

    let seq = SNAPSHOT_SEQ.fetch_add(1, Ordering::Relaxed);
    let id = format!(
        "snap-{}-{}-{}",
        chrono::Local::now().format("%Y%m%d-%H%M%S-%3f"),
        std::process::id(),
        seq
    );
    let snap_dir = root.join(&id);
    fs::create_dir_all(&snap_dir).map_err(|e| format!("snap dir mkdir failed: {e}"))?;
    let _ = fs::set_permissions(&snap_dir, fs::Permissions::from_mode(0o700));
    let payload_dir = snap_dir.join("data");

    let status = Command::new("cp")
        .args(["--reflink=auto", "-a"])
        .arg(&canon)
        .arg(&payload_dir)
        .status()
        .map_err(|e| format!("cp --reflink=auto failed: {e}"))?;
    if !status.success() {
        let _ = fs::remove_dir_all(&snap_dir);
        return Err("Reflink snapshot copy failed".to_string());
    }

    let (file_count, total_bytes) = dir_stats(&payload_dir);
    let clean_label = if label.trim().is_empty() {
        canon
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Snapshot".to_string())
    } else {
        label.trim().chars().take(96).collect()
    };

    let entry = TimelineEntry {
        id: id.clone(),
        label: clean_label,
        source_path: canon.to_string_lossy().to_string(),
        created_at: chrono::Local::now().to_rfc3339(),
        file_count,
        total_bytes,
        is_pre_restore_guard,
    };
    let manifest_bytes =
        serde_json::to_vec_pretty(&entry).map_err(|e| format!("manifest encode failed: {e}"))?;
    let mut mf = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(snap_dir.join("manifest.json"))
        .map_err(|e| format!("manifest open failed: {e}"))?;
    mf.write_all(&manifest_bytes)
        .map_err(|e| format!("manifest write failed: {e}"))?;
    let _ = mf.sync_all();

    if prune_after {
        prune_old_snapshots_in(root, MAX_TIMELINE_ENTRIES, None);
    }
    Ok(entry)
}

fn prune_old_snapshots_in(root: &Path, keep: usize, pinned_id: Option<&str>) {
    let mut entries = list_snapshots_in(root);
    let mut idx = 0usize;
    while entries.len() > keep && idx < entries.len() {
        if pinned_id == Some(entries[idx].id.as_str()) {
            idx += 1;
            continue;
        }
        let oldest = entries.remove(idx);
        let _ = fs::remove_dir_all(root.join(&oldest.id));
    }
}

pub fn list_snapshots_in(root: &Path) -> Vec<TimelineEntry> {
    let mut out = Vec::new();
    if let Ok(read) = fs::read_dir(root) {
        for ent in read.flatten() {
            let dir_name = ent.file_name().to_string_lossy().to_string();
            if dir_name.is_empty()
                || dir_name == "."
                || dir_name == ".."
                || dir_name.contains('/')
                || dir_name.contains('\\')
            {
                continue;
            }
            let p = ent.path().join("manifest.json");
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Ok(item) = serde_json::from_str::<TimelineEntry>(&raw) {
                    if item.id == dir_name {
                        out.push(item);
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
    out
}

/// Restores a snapshot back to its original path safely by checking symlinks/protected paths,
/// taking a non-pruning pre-restore safety guard snapshot of the live target, staging via reflink,
/// atomically swapping, and only pruning old snapshots after the restore completes.
pub fn restore_snapshot_in(root: &Path, snapshot_id: &str) -> Result<TimelineEntry, String> {
    let sid = snapshot_id.trim();
    if sid.is_empty()
        || sid == "."
        || sid == ".."
        || sid.contains('/')
        || sid.contains('\\')
        || sid.contains("..")
    {
        return Err("Invalid snapshot id".to_string());
    }
    let snap_dir = root.join(sid);
    let raw = fs::read_to_string(snap_dir.join("manifest.json"))
        .map_err(|_| format!("Snapshot '{}' not found", sid))?;
    let entry: TimelineEntry =
        serde_json::from_str(&raw).map_err(|e| format!("Corrupt snapshot manifest: {e}"))?;

    let target = PathBuf::from(&entry.source_path);
    if is_protected_path(&target) {
        return Err(format!(
            "Refused to restore into protected path '{}'",
            target.display()
        ));
    }

    if let Ok(meta) = fs::symlink_metadata(&target) {
        if meta.file_type().is_symlink() {
            return Err(format!(
                "Refused to restore over symlink target '{}'",
                target.display()
            ));
        }
    }

    let raw_parent = target
        .parent()
        .ok_or_else(|| "Target has no parent directory".to_string())?;
    fs::create_dir_all(raw_parent).map_err(|e| format!("target parent mkdir failed: {e}"))?;
    let parent = fs::canonicalize(raw_parent)
        .map_err(|e| format!("canonicalize target parent failed: {e}"))?;
    let target_name = target
        .file_name()
        .ok_or_else(|| "Target has no filename".to_string())?;
    let canon_target = parent.join(target_name);
    if is_protected_path(&canon_target) || contains_protected_descendant(&canon_target) {
        return Err(format!(
            "Refused to restore over protected path or directory containing secrets: '{}'",
            canon_target.display()
        ));
    }

    let payload = snap_dir.join("data");
    if !payload.exists() {
        return Err("Snapshot payload missing".to_string());
    }
    if contains_protected_descendant(&payload) {
        return Err("Snapshot payload contains protected secret paths; restore blocked".to_string());
    }

    // Take mandatory pre-restore safety snapshot WITHOUT pruning so restoring the oldest
    // of MAX_TIMELINE_ENTRIES snapshots can never delete `snap_dir` mid-restore.
    if canon_target.exists() {
        capture_snapshot_in_opts(
            root,
            &canon_target,
            &format!("Pre-restore safety ({})", entry.label),
            true,
            false,
        )?;
    }

    let seq = SNAPSHOT_SEQ.fetch_add(1, Ordering::Relaxed);
    let staging = parent.join(format!(
        ".blaze-scrubber-stage-{}-{}",
        std::process::id(),
        seq
    ));
    let _ = fs::remove_dir_all(&staging);
    let _ = fs::remove_file(&staging);

    let status = Command::new("cp")
        .args(["--reflink=auto", "-a"])
        .arg(&payload)
        .arg(&staging)
        .status()
        .map_err(|e| format!("restore reflink copy failed: {e}"))?;
    if !status.success() {
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_file(&staging);
        return Err("Restore copy failed".to_string());
    }

    let old_swap = parent.join(format!(
        ".blaze-scrubber-old-{}-{}",
        std::process::id(),
        seq
    ));
    let had_old = canon_target.exists();
    if had_old {
        fs::rename(&canon_target, &old_swap).map_err(|e| format!("swap live target failed: {e}"))?;
    }
    if let Err(e) = fs::rename(&staging, &canon_target) {
        if had_old {
            let _ = fs::rename(&old_swap, &canon_target);
        }
        return Err(format!("activate restored target failed: {e}"));
    }
    if had_old {
        let _ = fs::remove_dir_all(&old_swap);
        let _ = fs::remove_file(&old_swap);
    }

    prune_old_snapshots_in(root, MAX_TIMELINE_ENTRIES, Some(sid));
    Ok(entry)
}

pub fn run_time_scrubber_cli(args: &[String]) -> Result<(), String> {
    let sub = args.get(2).map(|s| s.as_str()).unwrap_or("gui");
    let root = scrubber_root_dir();
    match sub {
        "gui" => {
            launch_time_scrubber_gui();
            Ok(())
        }
        "list" => {
            let list = list_snapshots_in(&root);
            println!(
                "{}",
                serde_json::to_string_pretty(&list).unwrap_or_else(|_| "[]".to_string())
            );
            Ok(())
        }
        "capture" => {
            let target = args
                .get(3)
                .ok_or("Usage: solar-shell time-scrubber capture <path> [--label TEXT]")?;
            let label = args
                .windows(2)
                .find(|w| w[0] == "--label")
                .map(|w| w[1].as_str())
                .unwrap_or("");
            let entry = capture_snapshot_in(&root, Path::new(target), label, false)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&entry).unwrap_or_default()
            );
            Ok(())
        }
        "restore" => {
            let id = args
                .get(3)
                .ok_or("Usage: solar-shell time-scrubber restore <snapshot-id>")?;
            let restored = restore_snapshot_in(&root, id)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "status": "restored",
                    "snapshot": restored,
                }))
                .unwrap_or_default()
            );
            Ok(())
        }
        other => Err(format!(
            "Unknown time-scrubber subcommand '{}'. Valid: gui, list, capture, restore",
            other
        )),
    }
}

pub fn launch_time_scrubber_gui() {
    let app = Application::builder()
        .application_id("tr.com.blazeos.TimeScrubber")
        .build();

    app.connect_activate(|app| {
        let win = ApplicationWindow::builder()
            .application(app)
            .title(t(
                "Blaze Time-Scrubber — Anlık Btrfs Zaman Çizelgesi",
                "Blaze Time-Scrubber — Instant Btrfs Timeline",
            ))
            .default_width(720)
            .default_height(460)
            .build();

        let root_box = GtkBox::new(Orientation::Vertical, 12);
        root_box.set_margin_top(18);
        root_box.set_margin_bottom(18);
        root_box.set_margin_start(18);
        root_box.set_margin_end(18);

        let hdr = Label::new(Some(t(
            "Blaze Time-Scrubber (Mod+Shift+Z)",
            "Blaze Time-Scrubber (Mod+Shift+Z)",
        )));
        hdr.set_halign(gtk4::Align::Start);
        root_box.append(&hdr);

        let sub = Label::new(Some(t(
            "Proje klasörlerin ve SolarUI ayarların için sıfır yer kaplayan Btrfs reflink zaman noktaları al ve tek tıkla geri dön. Sistem kurtarma defterleri (/var/lib/blaze, /var/log) her zaman korunur.",
            "Capture zero-copy Btrfs reflink timeline points for project folders or SolarUI configs and scrub back in one click. OS recovery ledgers (/var/lib/blaze, /var/log) remain protected.",
        )));
        sub.set_halign(gtk4::Align::Start);
        sub.set_wrap(true);
        sub.set_xalign(0.0);
        root_box.append(&sub);

        let cap_row = GtkBox::new(Orientation::Horizontal, 8);
        let path_entry = Entry::new();
        path_entry.set_hexpand(true);
        let default_proj_dir = std::env::var("HOME")
            .map(|h| PathBuf::from(h).join("Documents").to_string_lossy().to_string())
            .unwrap_or_default();
        path_entry.set_text(&default_proj_dir);
        let label_entry = Entry::new();
        label_entry.set_placeholder_text(Some(t("Etiket (isteğe bağlı)", "Label (optional)")));
        let cap_btn = Button::with_label(t("Anlık Görüntü Al", "Capture Snapshot"));
        cap_row.append(&path_entry);
        cap_row.append(&label_entry);
        cap_row.append(&cap_btn);
        root_box.append(&cap_row);

        root_box.append(&Separator::new(Orientation::Horizontal));

        let entries_state: Rc<RefCell<Vec<TimelineEntry>>> =
            Rc::new(RefCell::new(list_snapshots_in(&scrubber_root_dir())));

        let slider = Scale::with_range(Orientation::Horizontal, 0.0, 1.0, 1.0);
        slider.set_hexpand(true);
        slider.set_draw_value(false);
        root_box.append(&slider);

        let info_lbl = Label::new(None);
        info_lbl.set_halign(gtk4::Align::Start);
        info_lbl.set_valign(gtk4::Align::Start);
        info_lbl.set_wrap(true);
        info_lbl.set_xalign(0.0);
        let scroll = ScrolledWindow::builder()
            .vexpand(true)
            .child(&info_lbl)
            .build();
        root_box.append(&scroll);

        let act_row = GtkBox::new(Orientation::Horizontal, 8);
        let restore_btn = Button::with_label(t("Seçili Noktayı Geri Yükle", "Restore Selected Point"));
        let close_btn = Button::with_label(t("Kapat", "Close"));
        act_row.append(&restore_btn);
        act_row.append(&close_btn);
        root_box.append(&act_row);

        let refresh_ui = {
            let es = entries_state.clone();
            let sl = slider.clone();
            let lbl = info_lbl.clone();
            let rb = restore_btn.clone();
            Rc::new(move || {
                let list = list_snapshots_in(&scrubber_root_dir());
                let count = list.len();
                *es.borrow_mut() = list.clone();
                if count == 0 {
                    sl.set_sensitive(false);
                    rb.set_sensitive(false);
                    lbl.set_text(t(
                        "Henüz zaman çizelgesi kaydı yok. Yukarıdan ilk anlık görüntünü al.",
                        "No timeline points yet. Capture your first snapshot above.",
                    ));
                } else {
                    sl.set_sensitive(count > 1);
                    sl.set_range(0.0, (count.saturating_sub(1)).max(1) as f64);
                    sl.set_value((count - 1) as f64);
                    rb.set_sensitive(true);
                    let item = &list[count - 1];
                    lbl.set_text(&format!(
                        "[{}] {}\nKaynak: {}\nZaman: {}\nDosya Sayısı: {}  |  Boyut: {:.2} MiB",
                        item.id,
                        item.label,
                        item.source_path,
                        item.created_at,
                        item.file_count,
                        (item.total_bytes as f64) / (1024.0 * 1024.0)
                    ));
                }
            })
        };
        refresh_ui();

        {
            let es = entries_state.clone();
            let lbl = info_lbl.clone();
            slider.connect_value_changed(move |s| {
                let list = es.borrow();
                let idx = (s.value().round() as usize).min(list.len().saturating_sub(1));
                if let Some(item) = list.get(idx) {
                    lbl.set_text(&format!(
                        "[{}/{}] {}\nID: {}\nKaynak: {}\nZaman: {}\nDosya: {}  |  Boyut: {:.2} MiB",
                        idx + 1,
                        list.len(),
                        item.label,
                        item.id,
                        item.source_path,
                        item.created_at,
                        item.file_count,
                        (item.total_bytes as f64) / (1024.0 * 1024.0)
                    ));
                }
            });
        }

        {
            let pe = path_entry.clone();
            let le = label_entry.clone();
            let lbl = info_lbl.clone();
            let ref_fn = refresh_ui.clone();
            cap_btn.connect_clicked(move |_| {
                let src = pe.text().trim().to_string();
                let tag = le.text().trim().to_string();
                match capture_snapshot_in(&scrubber_root_dir(), Path::new(&src), &tag, false) {
                    Ok(_) => ref_fn(),
                    Err(e) => lbl.set_text(&format!("Hata: {e}")),
                }
            });
        }

        {
            let es = entries_state.clone();
            let sl = slider.clone();
            let lbl = info_lbl.clone();
            let ref_fn = refresh_ui.clone();
            restore_btn.connect_clicked(move |_| {
                let chosen_id = {
                    let list = es.borrow();
                    let idx = (sl.value().round() as usize).min(list.len().saturating_sub(1));
                    list.get(idx).map(|e| e.id.clone())
                };
                if let Some(id) = chosen_id {
                    match restore_snapshot_in(&scrubber_root_dir(), &id) {
                        Ok(item) => {
                            ref_fn();
                            lbl.set_text(&format!(
                                "Geri yüklendi: {} -> {} (önceki durum güvenlik yedeği olarak saklandı)",
                                item.label, item.source_path
                            ));
                        }
                        Err(e) => lbl.set_text(&format!("Geri yükleme hatası: {e}")),
                    }
                }
            });
        }

        {
            let w = win.clone();
            close_btn.connect_clicked(move |_| w.close());
        }

        win.set_child(Some(&root_box));
        win.present();
    });

    app.run_with_args::<&str>(&[]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_os_ledgers_ancestors_and_secret_vaults() {
        assert!(is_protected_path(Path::new("/")));
        assert!(is_protected_path(Path::new("/var")));
        assert!(is_protected_path(Path::new("/var/lib")));
        assert!(is_protected_path(Path::new("/etc")));
        assert!(is_protected_path(Path::new("/var/lib/blaze")));
        assert!(is_protected_path(Path::new("/var/lib/blaze/generations")));
        assert!(is_protected_path(Path::new("/var/log/journal")));
        assert!(is_protected_path(Path::new("/var/lib/flatpak")));
        assert!(is_protected_path(Path::new("/var/lib/containers")));
        assert!(is_protected_path(Path::new("/var/lib/libvirt")));
        assert!(is_protected_path(Path::new("/tmp/user/.gnupg/secring")));
        assert!(is_protected_path(Path::new("/tmp/user/.ssh")));
        assert!(is_protected_path(Path::new("/tmp/user/blazeai_secrets.json")));
        assert!(!is_protected_path(Path::new("/tmp/user/projects/myapp")));

        // Ancestor directory containing a secret file MUST be blocked before snapshotting
        let tmp = tempfile::tempdir().unwrap();
        let parent_with_secret = tmp.path().join("cfg_dir");
        fs::create_dir_all(&parent_with_secret).unwrap();
        fs::write(parent_with_secret.join("blazeai_secrets.json"), "{}").unwrap();
        assert!(contains_protected_descendant(&parent_with_secret));
        assert!(capture_snapshot_in(&tmp.path().join("store"), &parent_with_secret, "leak", false).is_err());
    }

    #[test]
    fn captures_restores_folder_and_saves_pre_restore_guard_snapshot() {
        let tmp = tempfile::tempdir().unwrap();
        let store_root = tmp.path().join("scrubber");
        let proj = tmp.path().join("my_project");
        fs::create_dir_all(&proj).unwrap();
        fs::write(proj.join("main.rs"), "fn main() { println!(\"v1\"); }\n").unwrap();

        let s1 = capture_snapshot_in(&store_root, &proj, "Clean v1", false).unwrap();
        assert_eq!(s1.file_count, 1);

        // Mutate project to broken v2
        fs::write(proj.join("main.rs"), "BROKEN SYNTAX").unwrap();
        fs::write(proj.join("junk.tmp"), "junk").unwrap();

        // Scrub back to Clean v1
        restore_snapshot_in(&store_root, &s1.id).unwrap();
        assert_eq!(
            fs::read_to_string(proj.join("main.rs")).unwrap(),
            "fn main() { println!(\"v1\"); }\n"
        );
        assert!(!proj.join("junk.tmp").exists());

        // Verify a pre-restore safety guard snapshot of v2 was saved so even undo is undoable
        let all = list_snapshots_in(&store_root);
        assert!(all.iter().any(|e| e.is_pre_restore_guard));

        // Reject invalid snapshot IDs and symlink targets
        assert!(restore_snapshot_in(&store_root, "").is_err());
        assert!(restore_snapshot_in(&store_root, ".").is_err());
        assert!(restore_snapshot_in(&store_root, "..").is_err());

        // Filling timeline to MAX_TIMELINE_ENTRIES and restoring the oldest snapshot must NOT prune it mid-restore
        let cap_store = tmp.path().join("cap_store");
        let cap_proj = tmp.path().join("cap_proj");
        fs::create_dir_all(&cap_proj).unwrap();
        fs::write(cap_proj.join("v.txt"), "oldest-v0").unwrap();
        let oldest = capture_snapshot_in(&cap_store, &cap_proj, "v0", false).unwrap();
        for i in 1..MAX_TIMELINE_ENTRIES {
            fs::write(cap_proj.join("v.txt"), format!("v{i}")).unwrap();
            capture_snapshot_in(&cap_store, &cap_proj, &format!("v{i}"), false).unwrap();
        }
        restore_snapshot_in(&cap_store, &oldest.id).unwrap();
        assert_eq!(fs::read_to_string(cap_proj.join("v.txt")).unwrap(), "oldest-v0");
    }
}
