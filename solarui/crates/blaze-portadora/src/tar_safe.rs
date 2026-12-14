//! Pure-Rust bounded USTAR/PAX tar reader & safe extractor for untrusted AUR snapshots.
//!
//! Security guarantees:
//! - Hard maximum uncompressed byte cap (`MAX_SNAPSHOT_BYTES = 16 MiB` for AUR snapshots)
//!   and entry count cap (`512`).
//! - Parses PAX `path=` and `size=` overrides cleanly within strict byte caps.
//! - Strictly rejects absolute paths, `..` traversal components, NUL bytes, drive prefixes,
//!   symlinks (`'2'`), hardlinks (`'1'`), char/block devices (`'3'`, `'4'`), and FIFOs (`'6'`).
//! - Verifies every intermediate path component against pre-existing symlinks BEFORE creating
//!   any directory or file, and opens output files with `O_NOFOLLOW` + `0o644` (stripping SUID/SGID).

use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

pub const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_SNAPSHOT_ENTRIES: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafeTarEntry {
    pub rel_path: PathBuf,
    pub is_dir: bool,
    pub contents: Vec<u8>,
}

/// Runs a decompressor tool (`/usr/bin/gzip`, `/usr/bin/xz`, `/usr/bin/zstd`) with a hard Rust output cap.
pub fn decompress_bounded(
    tool: &str,
    args: &[&str],
    compressed_bytes: &[u8],
    max_uncompressed: usize,
) -> Result<Vec<u8>> {
    let mut child = Command::new(tool)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("failed to spawn {tool}"))?;

    let mut stdin = child.stdin.take().context("missing decompressor stdin")?;
    let input = compressed_bytes.to_vec();
    let writer = std::thread::spawn(move || -> std::io::Result<()> {
        stdin.write_all(&input)?;
        Ok(())
    });

    let mut stdout = child.stdout.take().context("missing decompressor stdout")?;
    let mut out = Vec::new();
    let mut buf = [0u8; 32768];
    loop {
        let n = std::io::Read::read(&mut stdout, &mut buf)?;
        if n == 0 {
            break;
        }
        if out.len().saturating_add(n) > max_uncompressed {
            let _ = child.kill();
            let _ = child.wait();
            let _ = writer.join();
            bail!(
                "Decompressed archive exceeded safety cap of {} bytes (possible decompression bomb)",
                max_uncompressed
            );
        }
        out.extend_from_slice(&buf[..n]);
    }

    let _ = writer.join();
    let status = child.wait()?;
    if !status.success() {
        bail!("{tool} decompression failed with status {status}");
    }
    Ok(out)
}

/// Decompresses a `.tar.gz` byte buffer using `/usr/bin/gzip -dc` with a hard Rust output cap.
pub fn gunzip_bounded(gz_bytes: &[u8], max_uncompressed: usize) -> Result<Vec<u8>> {
    decompress_bounded("/usr/bin/gzip", &["-dc"], gz_bytes, max_uncompressed)
}

pub fn unxz_bounded(xz_bytes: &[u8], max_uncompressed: usize) -> Result<Vec<u8>> {
    decompress_bounded("/usr/bin/xz", &["-dc"], xz_bytes, max_uncompressed)
}

pub fn unzstd_bounded(zst_bytes: &[u8], max_uncompressed: usize) -> Result<Vec<u8>> {
    decompress_bounded("/usr/bin/zstd", &["-dc"], zst_bytes, max_uncompressed)
}

fn parse_octal_field(field: &[u8]) -> Result<u64> {
    if field.first().copied().unwrap_or(0) & 0x80 != 0 {
        bail!("Unsupported GNU base-256 numeric tar header");
    }
    let s = std::str::from_utf8(field)
        .context("Non-UTF-8 numeric field in tar header")?
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if s.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(s, 8).with_context(|| format!("Invalid octal tar field '{s}'"))
}

fn parse_cstr_field(field: &[u8]) -> Result<String> {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    let s = std::str::from_utf8(&field[..end]).context("Non-UTF-8 filename in tar header")?;
    Ok(s.to_string())
}

fn verify_header_checksum(hdr: &[u8; 512]) -> Result<()> {
    let expected = parse_octal_field(&hdr[148..156])?;
    let mut unsigned_sum: u64 = 0;
    let mut signed_sum: i64 = 0;
    for (idx, &b) in hdr.iter().enumerate() {
        let val = if (148..156).contains(&idx) { b' ' } else { b };
        unsigned_sum += val as u64;
        signed_sum += (val as i8) as i64;
    }
    if expected != unsigned_sum && expected as i64 != signed_sum {
        bail!("Corrupt tar header checksum (expected {expected}, got {unsigned_sum})");
    }
    Ok(())
}

fn parse_pax_records(data: &[u8]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut idx = 0usize;
    while idx < data.len() {
        let Some(sp_rel) = data[idx..].iter().position(|&b| b == b' ') else {
            break;
        };
        let len_str = match std::str::from_utf8(&data[idx..idx + sp_rel]) {
            Ok(s) => s,
            Err(_) => break,
        };
        let Ok(rec_len) = len_str.parse::<usize>() else {
            break;
        };
        if rec_len == 0 || idx + rec_len > data.len() {
            break;
        }
        let body = &data[idx + sp_rel + 1..idx + rec_len];
        if let Ok(line) = std::str::from_utf8(body) {
            let trimmed = line.trim_end_matches('\n');
            if let Some((k, v)) = trimmed.split_once('=') {
                map.insert(k.to_string(), v.to_string());
            }
        }
        idx += rec_len;
    }
    map
}

pub fn sanitize_tar_rel_path(raw: &str) -> Result<PathBuf> {
    if raw.is_empty() || raw.contains('\0') {
        bail!("Empty or NUL-containing tar entry path");
    }
    if raw.starts_with('/') || raw.starts_with('\\') {
        bail!("Rejected absolute tar entry path: '{raw}'");
    }
    let mut clean = PathBuf::new();
    for comp in Path::new(raw).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.is_empty() || s.contains('\0') || s.contains('\\') {
                    bail!("Unsafe path component in tar entry: '{raw}'");
                }
                clean.push(seg);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("Rejected path traversal in tar entry: '{raw}'");
            }
        }
    }
    if clean.as_os_str().is_empty() {
        bail!("Tar entry normalized to empty path: '{raw}'");
    }
    Ok(clean)
}

/// Parses an uncompressed USTAR/PAX tar stream purely in Rust with configurable byte/entry caps.
pub fn parse_safe_tar_with_limit(
    tar_bytes: &[u8],
    max_total_bytes: usize,
    max_entries: usize,
) -> Result<Vec<SafeTarEntry>> {
    if tar_bytes.len() > max_total_bytes {
        bail!(
            "Tar payload exceeds safety limit ({} > {} bytes)",
            tar_bytes.len(),
            max_total_bytes
        );
    }

    let mut entries = Vec::new();
    let mut offset = 0usize;
    let mut next_pax_path: Option<String> = None;
    let mut next_pax_size: Option<usize> = None;
    let mut next_gnu_longname: Option<String> = None;

    while offset + 512 <= tar_bytes.len() {
        let hdr: &[u8; 512] = tar_bytes[offset..offset + 512].try_into().unwrap();
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        verify_header_checksum(hdr)?;

        let hdr_size = parse_octal_field(&hdr[124..136])? as usize;
        let typeflag = hdr[156];
        let size = if matches!(typeflag, b'x' | b'g' | b'L') {
            hdr_size
        } else {
            next_pax_size.take().unwrap_or(hdr_size)
        };
        if size > max_total_bytes {
            bail!("Tar entry size ({size}) exceeds safety cap ({max_total_bytes})");
        }
        offset += 512;

        let padded_size = size
            .checked_add(511)
            .map(|v| (v / 512) * 512)
            .context("Tar entry size overflow")?;
        if offset
            .checked_add(padded_size)
            .map_or(true, |end| end > tar_bytes.len())
        {
            bail!("Truncated tar entry payload (size={size})");
        }
        let payload = &tar_bytes[offset..offset + size];
        offset += padded_size;

        match typeflag {
            b'x' => {
                let pax = parse_pax_records(payload);
                if let Some(p) = pax.get("path") {
                    next_pax_path = Some(p.clone());
                }
                if let Some(sz_str) = pax.get("size") {
                    let parsed_sz = sz_str
                        .parse::<usize>()
                        .with_context(|| format!("Invalid PAX size override '{sz_str}'"))?;
                    if parsed_sz > max_total_bytes {
                        bail!("PAX size override ({parsed_sz}) exceeds safety cap ({max_total_bytes})");
                    }
                    next_pax_size = Some(parsed_sz);
                }
                continue;
            }
            b'g' => continue,
            b'L' => {
                let s = parse_cstr_field(payload)?;
                next_gnu_longname = Some(s);
                continue;
            }
            b'0' | 0 | b'5' => {
                if entries.len() >= max_entries {
                    bail!("Tar archive exceeded max entry cap ({max_entries})");
                }
                let raw_name = if let Some(p) = next_pax_path.take() {
                    next_gnu_longname.take();
                    p
                } else if let Some(p) = next_gnu_longname.take() {
                    p
                } else {
                    let name = parse_cstr_field(&hdr[0..100])?;
                    let prefix = parse_cstr_field(&hdr[345..500])?;
                    if prefix.is_empty() {
                        name
                    } else {
                        format!("{prefix}/{name}")
                    }
                };
                let rel_path = sanitize_tar_rel_path(&raw_name)?;
                let is_dir = typeflag == b'5' || raw_name.ends_with('/');
                entries.push(SafeTarEntry {
                    rel_path,
                    is_dir,
                    contents: if is_dir { Vec::new() } else { payload.to_vec() },
                });
            }
            b'1' => bail!("Rejected hardlink entry in untrusted archive"),
            b'2' => bail!("Rejected symlink entry in untrusted archive"),
            b'3' | b'4' | b'6' => {
                bail!("Rejected device/FIFO special node (type '{typeflag}') in untrusted archive")
            }
            other => bail!("Rejected unsupported tar entry typeflag 0x{other:02x}"),
        }
    }

    Ok(entries)
}

/// Parses an AUR snapshot tar stream with default strict snapshot limits (16 MiB, 512 entries).
pub fn parse_safe_tar(tar_bytes: &[u8]) -> Result<Vec<SafeTarEntry>> {
    parse_safe_tar_with_limit(tar_bytes, MAX_SNAPSHOT_BYTES, MAX_SNAPSHOT_ENTRIES)
}

/// Ensures every directory component along `rel_dir` under `canonical_dest` exists as a real
/// non-symlink directory contained strictly inside `canonical_dest` BEFORE creation/write.
fn ensure_confined_dir(canonical_dest: &Path, rel_dir: &Path) -> Result<PathBuf> {
    let mut cur = canonical_dest.to_path_buf();
    for comp in rel_dir.components() {
        let Component::Normal(seg) = comp else {
            bail!("Invalid relative component in extraction path: {}", rel_dir.display());
        };
        cur.push(seg);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    bail!(
                        "Refusing to traverse pre-existing symlink during extraction: {}",
                        cur.display()
                    );
                }
                if !meta.is_dir() {
                    bail!(
                        "Path collision with non-directory during extraction: {}",
                        cur.display()
                    );
                }
            }
            Err(_) => {
                fs::create_dir(&cur)?;
                fs::set_permissions(&cur, fs::Permissions::from_mode(0o755))?;
            }
        }
        let canon_cur = fs::canonicalize(&cur)?;
        if !canon_cur.starts_with(canonical_dest) {
            bail!("Directory creation escaped destination root: {}", cur.display());
        }
    }
    Ok(cur)
}

/// Safely extracts parsed entries into `dest_dir` with component-wise symlink verification,
/// `0o755` dirs, and `0o644` regular files (`O_NOFOLLOW`).
pub fn extract_safe_tar_entries(entries: &[SafeTarEntry], dest_dir: &Path) -> Result<Vec<PathBuf>> {
    fs::create_dir_all(dest_dir)?;
    let canonical_dest = fs::canonicalize(dest_dir)?;
    let mut written = Vec::new();

    for entry in entries {
        if entry.is_dir {
            ensure_confined_dir(&canonical_dest, &entry.rel_path)?;
            continue;
        }
        let parent_dir = if let Some(parent_rel) = entry.rel_path.parent() {
            if !parent_rel.as_os_str().is_empty() {
                ensure_confined_dir(&canonical_dest, parent_rel)?
            } else {
                canonical_dest.clone()
            }
        } else {
            canonical_dest.clone()
        };
        let fname = entry
            .rel_path
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("Missing filename in tar entry"))?;
        let target = parent_dir.join(fname);

        if let Ok(meta) = fs::symlink_metadata(&target) {
            if meta.file_type().is_symlink() {
                bail!(
                    "Refusing to overwrite pre-existing symlink during extraction: {}",
                    target.display()
                );
            }
            fs::remove_file(&target)?;
        }
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .custom_flags(libc::O_NOFOLLOW)
            .mode(0o644)
            .open(&target)
            .with_context(|| format!("failed to write extracted file {}", target.display()))?;
        f.write_all(&entry.contents)?;
        written.push(target);
    }

    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_ustar_entry(name: &str, typeflag: u8, data: &[u8]) -> Vec<u8> {
        let mut hdr = [0u8; 512];
        let name_bytes = name.as_bytes();
        hdr[..name_bytes.len().min(100)].copy_from_slice(&name_bytes[..name_bytes.len().min(100)]);
        hdr[100..108].copy_from_slice(b"0000644\0");
        hdr[108..116].copy_from_slice(b"0001000\0");
        hdr[116..124].copy_from_slice(b"0001000\0");
        let size_oct = format!("{:011o}\0", data.len());
        hdr[124..136].copy_from_slice(size_oct.as_bytes());
        hdr[136..148].copy_from_slice(b"00000000000\0");
        for b in &mut hdr[148..156] {
            *b = b' ';
        }
        hdr[156] = typeflag;
        hdr[257..263].copy_from_slice(b"ustar\0");
        hdr[263..265].copy_from_slice(b"00");
        let csum: u32 = hdr.iter().map(|&b| b as u32).sum();
        let csum_str = format!("{:06o}\0 ", csum);
        hdr[148..156].copy_from_slice(csum_str.as_bytes());

        let mut out = hdr.to_vec();
        out.extend_from_slice(data);
        let rem = data.len() % 512;
        if rem != 0 {
            out.resize(out.len() + (512 - rem), 0);
        }
        out
    }

    fn finish_tar(mut raw: Vec<u8>) -> Vec<u8> {
        raw.extend_from_slice(&[0u8; 1024]);
        raw
    }

    #[test]
    fn parses_and_extracts_clean_aur_snapshot() {
        let mut tar = Vec::new();
        tar.extend_from_slice(&build_ustar_entry("demo-pkg/", b'5', b""));
        tar.extend_from_slice(&build_ustar_entry("demo-pkg/PKGBUILD", b'0', b"pkgname=demo-pkg\n"));
        tar.extend_from_slice(&build_ustar_entry("demo-pkg/.SRCINFO", b'0', b"pkgbase = demo-pkg\n"));
        let entries = parse_safe_tar(&finish_tar(tar)).unwrap();
        assert_eq!(entries.len(), 3);

        let dir = tempfile::TempDir::new().unwrap();
        let files = extract_safe_tar_entries(&entries, dir.path()).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(
            fs::read_to_string(dir.path().join("demo-pkg/PKGBUILD")).unwrap(),
            "pkgname=demo-pkg\n"
        );
    }

    #[test]
    fn honors_pax_size_override_and_blocks_preexisting_symlink_dir_escape() {
        // PAX extended header with explicit size=11 while ustar header claims 0
        let pax_rec = "11 size=11\n";
        let mut tar = Vec::new();
        tar.extend_from_slice(&build_ustar_entry("PaxHeader/x", b'x', pax_rec.as_bytes()));
        let mut file_hdr = build_ustar_entry("demo/hi.txt", b'0', b"");
        // Append 512-byte payload block for 11 bytes ("hello world")
        let mut data_blk = vec![0u8; 512];
        data_blk[..11].copy_from_slice(b"hello world");
        file_hdr.extend_from_slice(&data_blk);
        tar.extend_from_slice(&file_hdr);
        let entries = parse_safe_tar(&finish_tar(tar)).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].contents, b"hello world");

        // Pre-existing symlink directory inside dest_dir must be rejected BEFORE creating subdirs/files
        let dir = tempfile::TempDir::new().unwrap();
        let outside = tempfile::TempDir::new().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("demo")).unwrap();
        assert!(extract_safe_tar_entries(&entries, dir.path()).is_err());
        assert!(!outside.path().join("hi.txt").exists());
    }

    #[test]
    fn rejects_path_traversal_absolute_symlink_hardlink_and_fifo() {
        let traversal = finish_tar(build_ustar_entry("../evil.sh", b'0', b"pwn"));
        assert!(parse_safe_tar(&traversal).is_err());

        let abs = finish_tar(build_ustar_entry("/etc/shadow", b'0', b"pwn"));
        assert!(parse_safe_tar(&abs).is_err());

        let symlink = finish_tar(build_ustar_entry("demo/link", b'2', b""));
        assert!(parse_safe_tar(&symlink).is_err());

        let hardlink = finish_tar(build_ustar_entry("demo/hard", b'1', b""));
        assert!(parse_safe_tar(&hardlink).is_err());

        let fifo = finish_tar(build_ustar_entry("demo/pipe", b'6', b""));
        assert!(parse_safe_tar(&fifo).is_err());
    }
}
