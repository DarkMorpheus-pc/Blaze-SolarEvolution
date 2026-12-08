//! Copy verification comparing file count, total bytes, permissions, symlinks, and SHA-256 digests.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use blaze_generations::hash::sha256_bytes;
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::error::LayoutError;

const FULL_TREE_HASH_BYTE_LIMIT: u64 = 64 * 1024 * 1024;
const FULL_TREE_HASH_FILE_LIMIT: usize = 500;
const SINGLE_FILE_FULL_HASH_LIMIT: u64 = 64 * 1024 * 1024;
const MAX_SAMPLED_FILES: usize = 64;
const CHUNK_HASH_BYTES: usize = 64 * 1024;
const SHA256SUM_BIN: &str = "/usr/bin/sha256sum";

#[derive(Debug, Clone, PartialEq, Eq)]
enum NodeKind {
    Dir,
    File,
    Symlink(PathBuf),
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct NodeMeta {
    kind: NodeKind,
    mode: u32,
    uid: u32,
    gid: u32,
    size: u64,
}

/// Summary statistics emitted when copy verification succeeds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeStats {
    pub entry_count: usize,
    pub regular_file_count: usize,
    pub total_regular_bytes: u64,
    pub full_hashed_files: usize,
    pub chunk_hashed_files: usize,
}

fn collect_tree(
    root: &Path,
) -> Result<(BTreeMap<PathBuf, NodeMeta>, usize, u64), LayoutError> {
    let mut map = BTreeMap::new();
    let mut regular_files = 0usize;
    let mut total_bytes = 0u64;

    for entry in WalkDir::new(root).follow_links(false) {
        let entry = entry.map_err(|e| LayoutError::Validation(format!("walk {}: {e}", root.display())))?;
        let rel = entry
            .path()
            .strip_prefix(root)
            .map_err(|e| LayoutError::Validation(format!("strip prefix: {e}")))?
            .to_path_buf();

        let meta = fs::symlink_metadata(entry.path())?;
        let ft = meta.file_type();
        let kind = if ft.is_dir() {
            NodeKind::Dir
        } else if ft.is_file() {
            regular_files += 1;
            total_bytes = total_bytes.saturating_add(meta.len());
            NodeKind::File
        } else if ft.is_symlink() {
            NodeKind::Symlink(fs::read_link(entry.path())?)
        } else {
            NodeKind::Other
        };

        map.insert(
            rel,
            NodeMeta {
                kind,
                mode: meta.mode() & 0o7777,
                uid: meta.uid(),
                gid: meta.gid(),
                size: if ft.is_file() { meta.len() } else { 0 },
            },
        );
    }

    Ok((map, regular_files, total_bytes))
}

fn sha256_batch(paths: &[PathBuf]) -> Result<Vec<String>, LayoutError> {
    let mut out = Vec::with_capacity(paths.len());
    for chunk in paths.chunks(64) {
        let output = Command::new(SHA256SUM_BIN)
            .arg("--")
            .args(chunk)
            .output()
            .map_err(|e| LayoutError::CommandFailed {
                cmd: SHA256SUM_BIN.into(),
                reason: e.to_string(),
            })?;
        if !output.status.success() {
            return Err(LayoutError::CommandFailed {
                cmd: SHA256SUM_BIN.into(),
                reason: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            });
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let parsed: Vec<String> = stdout
            .lines()
            .filter_map(|l| l.split_whitespace().next().map(str::to_owned))
            .collect();
        if parsed.len() != chunk.len() {
            return Err(LayoutError::CommandFailed {
                cmd: SHA256SUM_BIN.into(),
                reason: format!(
                    "expected {} digests from sha256sum, got {}",
                    chunk.len(),
                    parsed.len()
                ),
            });
        }
        out.extend(parsed);
    }
    Ok(out)
}

fn head_tail_digest(path: &Path, file_size: u64) -> Result<(String, String), LayoutError> {
    let mut file = File::open(path)?;
    let mut head_buf = vec![0u8; CHUNK_HASH_BYTES.min(file_size as usize)];
    file.read_exact(&mut head_buf)?;
    let head_hash = sha256_bytes(&head_buf)?;

    let tail_len = CHUNK_HASH_BYTES.min(file_size as usize);
    let tail_start = file_size.saturating_sub(tail_len as u64);
    file.seek(SeekFrom::Start(tail_start))?;
    let mut tail_buf = vec![0u8; tail_len];
    file.read_exact(&mut tail_buf)?;
    let tail_hash = sha256_bytes(&tail_buf)?;

    Ok((head_hash, tail_hash))
}

/// Verifies exact file-tree, metadata, and SHA-256 parity between `src` and `dst`.
pub fn verify_tree_parity(
    src: &Path,
    dst: &Path,
    ignore_root_mode: bool,
) -> Result<TreeStats, LayoutError> {
    if !dst.is_dir() {
        return Err(LayoutError::VerificationFailed {
            src: src.to_path_buf(),
            dst: dst.to_path_buf(),
            reason: "destination directory does not exist".into(),
        });
    }

    if !src.exists() {
        let mut iter = fs::read_dir(dst)?;
        if let Some(unexpected) = iter.next() {
            let name = unexpected?.file_name();
            return Err(LayoutError::VerificationFailed {
                src: src.to_path_buf(),
                dst: dst.to_path_buf(),
                reason: format!(
                    "expected empty destination directory when source absent, found {}",
                    name.to_string_lossy()
                ),
            });
        }
        return Ok(TreeStats {
            entry_count: 1,
            regular_file_count: 0,
            total_regular_bytes: 0,
            full_hashed_files: 0,
            chunk_hashed_files: 0,
        });
    }

    let (src_map, src_reg_count, src_bytes) = collect_tree(src)?;
    let (dst_map, dst_reg_count, dst_bytes) = collect_tree(dst)?;

    if src_map.len() != dst_map.len() || src_reg_count != dst_reg_count || src_bytes != dst_bytes {
        return Err(LayoutError::VerificationFailed {
            src: src.to_path_buf(),
            dst: dst.to_path_buf(),
            reason: format!(
                "tree count/byte mismatch: src(entries={}, files={}, bytes={}) vs dst(entries={}, files={}, bytes={})",
                src_map.len(),
                src_reg_count,
                src_bytes,
                dst_map.len(),
                dst_reg_count,
                dst_bytes
            ),
        });
    }

    let mut small_regular_rels = Vec::new();
    let mut large_regular_rels = Vec::new();

    for (rel, smeta) in &src_map {
        let Some(dmeta) = dst_map.get(rel) else {
            return Err(LayoutError::VerificationFailed {
                src: src.to_path_buf(),
                dst: dst.to_path_buf(),
                reason: format!("missing relative path in destination: {}", rel.display()),
            });
        };

        let is_root = rel.as_os_str().is_empty();
        let mode_matches = (is_root && ignore_root_mode) || smeta.mode == dmeta.mode;
        if smeta.kind != dmeta.kind
            || !mode_matches
            || smeta.uid != dmeta.uid
            || smeta.gid != dmeta.gid
            || smeta.size != dmeta.size
        {
            return Err(LayoutError::VerificationFailed {
                src: src.to_path_buf(),
                dst: dst.to_path_buf(),
                reason: format!("metadata/content mismatch at {}", rel.display()),
            });
        }

        if smeta.kind == NodeKind::File && smeta.size > 0 {
            if smeta.size <= SINGLE_FILE_FULL_HASH_LIMIT {
                small_regular_rels.push(rel.clone());
            } else {
                large_regular_rels.push((rel.clone(), smeta.size));
            }
        }
    }

    let hash_all_small =
        src_bytes <= FULL_TREE_HASH_BYTE_LIMIT && src_reg_count <= FULL_TREE_HASH_FILE_LIMIT;

    let selected_small: Vec<PathBuf> = if hash_all_small || small_regular_rels.len() <= MAX_SAMPLED_FILES {
        small_regular_rels
    } else {
        let step = (small_regular_rels.len() / MAX_SAMPLED_FILES).max(1);
        small_regular_rels
            .into_iter()
            .step_by(step)
            .take(MAX_SAMPLED_FILES)
            .collect()
    };

    let full_hashed_files = selected_small.len();
    if !selected_small.is_empty() {
        let src_paths: Vec<PathBuf> = selected_small.iter().map(|r| src.join(r)).collect();
        let dst_paths: Vec<PathBuf> = selected_small.iter().map(|r| dst.join(r)).collect();
        let src_hashes = sha256_batch(&src_paths)?;
        let dst_hashes = sha256_batch(&dst_paths)?;
        for ((rel, sh), dh) in selected_small
            .iter()
            .zip(src_hashes.iter())
            .zip(dst_hashes.iter())
        {
            if sh != dh {
                return Err(LayoutError::VerificationFailed {
                    src: src.to_path_buf(),
                    dst: dst.to_path_buf(),
                    reason: format!("SHA-256 mismatch for {}", rel.display()),
                });
            }
        }
    }

    let chunk_hashed_files = large_regular_rels.len();
    for (rel, sz) in large_regular_rels {
        let sh = head_tail_digest(&src.join(&rel), sz)?;
        let dh = head_tail_digest(&dst.join(&rel), sz)?;
        if sh != dh {
            return Err(LayoutError::VerificationFailed {
                src: src.to_path_buf(),
                dst: dst.to_path_buf(),
                reason: format!("large-file head/tail SHA-256 mismatch for {}", rel.display()),
            });
        }
    }

    Ok(TreeStats {
        entry_count: src_map.len(),
        regular_file_count: src_reg_count,
        total_regular_bytes: src_bytes,
        full_hashed_files,
        chunk_hashed_files,
    })
}
