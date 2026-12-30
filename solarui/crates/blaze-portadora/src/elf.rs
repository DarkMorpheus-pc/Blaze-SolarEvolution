//! Pure-Rust bounded ELF64 Runtime Discovery Engine for Portadora.
//!
//! Reads ELF64 header (`e_machine`), `PT_INTERP`, `PT_LOAD`, and `PT_DYNAMIC`
//! (`DT_NEEDED`, `DT_RPATH`, `DT_RUNPATH` via `DT_STRTAB`) directly in Rust without external
//! crates, then compares against host `/sbin/ldconfig -p` and optional `/usr/bin/readelf -V`
//! `GLIBC_*` symbol floors vs `/usr/bin/ldd --version`.

use crate::ir::ElfBinaryReport;
use anyhow::{bail, Result};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::process::Command;

const ELF_MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];
const ELFCLASS64: u8 = 2;
const ELFDATA2LSB: u8 = 1;

const PT_LOAD: u32 = 1;
const PT_DYNAMIC: u32 = 2;
const PT_INTERP: u32 = 3;

const DT_NULL: u64 = 0;
const DT_NEEDED: u64 = 1;
const DT_STRTAB: u64 = 5;
const DT_STRSZ: u64 = 10;
const DT_RPATH: u64 = 15;
const DT_RUNPATH: u64 = 29;

const MAX_ELF_INSPECT_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedElf64 {
    pub arch: String,
    pub interp: Option<String>,
    pub needed_libs: Vec<String>,
    pub rpath: Vec<String>,
    pub runpath: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
struct LoadSeg {
    p_offset: u64,
    p_vaddr: u64,
    p_filesz: u64,
}

fn read_u16_le(data: &[u8], off: usize) -> Result<u16> {
    let slice = data.get(off..off + 2).ok_or_else(|| anyhow::anyhow!("ELF truncated u16"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(data: &[u8], off: usize) -> Result<u32> {
    let slice = data.get(off..off + 4).ok_or_else(|| anyhow::anyhow!("ELF truncated u32"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u64_le(data: &[u8], off: usize) -> Result<u64> {
    let slice = data.get(off..off + 8).ok_or_else(|| anyhow::anyhow!("ELF truncated u64"))?;
    Ok(u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

fn vaddr_to_offset(loads: &[LoadSeg], vaddr: u64) -> Option<usize> {
    for seg in loads {
        if vaddr >= seg.p_vaddr && vaddr < seg.p_vaddr.saturating_add(seg.p_filesz) {
            let delta = vaddr - seg.p_vaddr;
            return usize::try_from(seg.p_offset.saturating_add(delta)).ok();
        }
    }
    // Fallback for synthetic minimal ELF binaries where DT_STRTAB is already a direct file offset
    usize::try_from(vaddr).ok()
}

fn read_cstr_bounded(data: &[u8], off: usize, max_len: usize) -> Option<String> {
    if off >= data.len() {
        return None;
    }
    let slice = &data[off..data.len().min(off.saturating_add(max_len))];
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    std::str::from_utf8(&slice[..end]).ok().map(|s| s.to_string())
}

/// Parses an ELF64 little-endian binary strictly within buffer bounds.
pub fn parse_elf64_bytes(data: &[u8]) -> Result<ParsedElf64> {
    if data.len() < 64 || data[0..4] != ELF_MAGIC {
        bail!("Not a valid ELF binary");
    }
    if data[4] != ELFCLASS64 || data[5] != ELFDATA2LSB {
        bail!(
            "Unsupported ELF class/endianness (class={}, data={})",
            data[4],
            data[5]
        );
    }

    let e_machine = read_u16_le(data, 18)?;
    let arch = match e_machine {
        62 => "x86_64".to_string(),
        183 => "aarch64".to_string(),
        3 => "x86".to_string(),
        other => format!("machine-{other}"),
    };

    let e_phoff = usize::try_from(read_u64_le(data, 32)?)?;
    let e_phentsize = read_u16_le(data, 54)? as usize;
    let e_phnum = read_u16_le(data, 56)? as usize;

    if e_phnum > 1024 || (e_phnum > 0 && e_phentsize < 56) {
        bail!("Invalid ELF64 program header table");
    }

    let mut loads = Vec::new();
    let mut interp = None;
    let mut dyn_off: Option<usize> = None;
    let mut dyn_size: usize = 0;

    for i in 0..e_phnum {
        let ph_off = e_phoff
            .checked_add(i.checked_mul(e_phentsize).ok_or_else(|| anyhow::anyhow!("overflow"))?)
            .ok_or_else(|| anyhow::anyhow!("overflow"))?;
        if ph_off + 56 > data.len() {
            bail!("ELF64 program header out of bounds");
        }
        let p_type = read_u32_le(data, ph_off)?;
        let p_offset = read_u64_le(data, ph_off + 8)?;
        let p_vaddr = read_u64_le(data, ph_off + 16)?;
        let p_filesz = read_u64_le(data, ph_off + 32)?;

        match p_type {
            PT_LOAD => loads.push(LoadSeg {
                p_offset,
                p_vaddr,
                p_filesz,
            }),
            PT_INTERP => {
                let off = usize::try_from(p_offset)?;
                let sz = usize::try_from(p_filesz)?.min(512);
                if off.saturating_add(sz) <= data.len() {
                    interp = read_cstr_bounded(data, off, sz);
                }
            }
            PT_DYNAMIC => {
                let off = usize::try_from(p_offset)?;
                let sz = usize::try_from(p_filesz)?;
                if off.saturating_add(sz) <= data.len() {
                    dyn_off = Some(off);
                    dyn_size = sz;
                }
            }
            _ => {}
        }
    }

    let mut needed_offsets = Vec::new();
    let mut rpath_offsets = Vec::new();
    let mut runpath_offsets = Vec::new();
    let mut strtab_vaddr: Option<u64> = None;
    let mut strsz: usize = 4096;

    if let Some(off) = dyn_off {
        let mut cursor = off;
        let end = off.saturating_add(dyn_size).min(data.len());
        let mut entries_seen = 0usize;
        while cursor + 16 <= end && entries_seen < 4096 {
            let tag = read_u64_le(data, cursor)?;
            let val = read_u64_le(data, cursor + 8)?;
            cursor += 16;
            entries_seen += 1;

            match tag {
                DT_NULL => break,
                DT_NEEDED => needed_offsets.push(val),
                DT_STRTAB => strtab_vaddr = Some(val),
                DT_STRSZ => strsz = usize::try_from(val).unwrap_or(4096).min(4 * 1024 * 1024),
                DT_RPATH => rpath_offsets.push(val),
                DT_RUNPATH => runpath_offsets.push(val),
                _ => {}
            }
        }
    }

    let mut needed_libs = Vec::new();
    let mut rpath = Vec::new();
    let mut runpath = Vec::new();

    if let Some(st_va) = strtab_vaddr {
        if let Some(st_off) = vaddr_to_offset(&loads, st_va) {
            let st_end = st_off.saturating_add(strsz).min(data.len());
            if st_off < st_end {
                let strtab = &data[st_off..st_end];
                for noff in needed_offsets {
                    if let Ok(idx) = usize::try_from(noff) {
                        if let Some(s) = read_cstr_bounded(strtab, idx, 512) {
                            if !s.is_empty() && !needed_libs.iter().any(|x| x == &s) {
                                needed_libs.push(s);
                            }
                        }
                    }
                }
                for roff in rpath_offsets {
                    if let Ok(idx) = usize::try_from(roff) {
                        if let Some(s) = read_cstr_bounded(strtab, idx, 2048) {
                            for part in s.split(':').filter(|p| !p.is_empty()) {
                                rpath.push(part.to_string());
                            }
                        }
                    }
                }
                for rpoff in runpath_offsets {
                    if let Ok(idx) = usize::try_from(rpoff) {
                        if let Some(s) = read_cstr_bounded(strtab, idx, 2048) {
                            for part in s.split(':').filter(|p| !p.is_empty()) {
                                runpath.push(part.to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(ParsedElf64 {
        arch,
        interp,
        needed_libs,
        rpath,
        runpath,
    })
}

/// Checks if a file begins with the 4-byte ELF magic header.
pub fn is_elf_file(path: &Path) -> bool {
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).is_ok() && magic == ELF_MAGIC
}

/// Parses `/sbin/ldconfig -p` output into a set of available host-arch shared library SONAMEs.
pub fn query_host_ldconfig_libs() -> HashSet<String> {
    let mut set = HashSet::new();
    let out = Command::new("/sbin/ldconfig").arg("-p").output();
    let Ok(output) = out else {
        return set;
    };
    if !output.status.success() {
        return set;
    }
    let arch_tag = crate::ir::host_ldconfig_arch_tag(crate::ir::HOST_ARCH);
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some((soname, rest)) = trimmed.split_once(" (") {
            if rest.contains(arch_tag) {
                set.insert(soname.trim().to_string());
            }
        }
    }
    set
}

/// Queries host glibc version (e.g. `"2.41"`) via `/usr/bin/ldd --version`.
pub fn query_host_glibc_version() -> Option<String> {
    let out = Command::new("/usr/bin/ldd").arg("--version").output().ok()?;
    let first = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()?
        .to_string();
    first
        .split_whitespace()
        .rev()
        .find(|tok| tok.chars().next().is_some_and(|c| c.is_ascii_digit()) && tok.contains('.'))
        .map(|s| s.trim_matches(|c: char| !c.is_ascii_digit() && c != '.').to_string())
}

/// Queries maximum required `GLIBC_X.Y` version from a binary via `/usr/bin/readelf -V`.
pub fn query_binary_min_glibc(path: &Path) -> Option<String> {
    let out = Command::new("/usr/bin/readelf")
        .args(["-V", "--wide"])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut best: Option<(u32, u32, String)> = None;
    for tok in text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '.') {
        if let Some(ver) = tok.strip_prefix("GLIBC_") {
            if let Some((maj, min)) = parse_major_minor(ver) {
                if best.as_ref().map_or(true, |b| (maj, min) > (b.0, b.1)) {
                    best = Some((maj, min, ver.to_string()));
                }
            }
        }
    }
    best.map(|b| b.2)
}

pub fn parse_major_minor(ver: &str) -> Option<(u32, u32)> {
    let mut parts = ver.split('.');
    let maj = parts.next()?.parse::<u32>().ok()?;
    let min = parts.next()?.parse::<u32>().ok()?;
    Some((maj, min))
}

/// Inspects an ELF64 binary on disk against host libraries + optional bundled libraries in `bundled_libs`.
pub fn inspect_elf_binary(
    path: &Path,
    host_libs: &HashSet<String>,
    host_glibc: Option<&str>,
    bundled_libs: &HashSet<String>,
) -> Result<ElfBinaryReport> {
    inspect_elf_binary_for_arch(
        path,
        host_libs,
        host_glibc,
        bundled_libs,
        crate::ir::HOST_ARCH,
    )
}

/// Architecture-parameterized ELF64 binary inspection helper (testable across `x86_64` and `aarch64`).
pub fn inspect_elf_binary_for_arch(
    path: &Path,
    host_libs: &HashSet<String>,
    host_glibc: Option<&str>,
    bundled_libs: &HashSet<String>,
    expected_arch: &str,
) -> Result<ElfBinaryReport> {
    let meta = fs::metadata(path)?;
    if meta.len() as usize > MAX_ELF_INSPECT_BYTES {
        bail!("ELF binary exceeds inspection cap ({MAX_ELF_INSPECT_BYTES} bytes)");
    }
    let data = fs::read(path)?;
    let parsed = parse_elf64_bytes(&data)?;
    let min_glibc = query_binary_min_glibc(path);

    let mut missing_host_libs = Vec::new();
    for lib in &parsed.needed_libs {
        if !host_libs.contains(lib) && !bundled_libs.contains(lib) {
            missing_host_libs.push(lib.clone());
        }
    }

    let mut notes = Vec::new();
    let mut abi_compatible = parsed.arch == expected_arch && missing_host_libs.is_empty();
    if parsed.arch != expected_arch {
        notes.push(format!("Non-{expected_arch} ELF architecture: {}", parsed.arch));
    }
    if let (Some(req), Some(host)) = (&min_glibc, host_glibc) {
        if let (Some(r_mm), Some(h_mm)) = (parse_major_minor(req), parse_major_minor(host)) {
            if r_mm > h_mm {
                abi_compatible = false;
                notes.push(format!(
                    "Requires GLIBC_{req} newer than host glibc {host} -> Arch OCI fallback recommended"
                ));
            }
        }
    }
    if !missing_host_libs.is_empty() {
        notes.push(format!(
            "Missing host shared libraries: {}",
            missing_host_libs.join(", ")
        ));
    }

    Ok(ElfBinaryReport {
        path: path.display().to_string(),
        arch: parsed.arch,
        interp: parsed.interp,
        needed_libs: parsed.needed_libs,
        rpath: parsed.rpath,
        runpath: parsed.runpath,
        min_glibc,
        host_glibc: host_glibc.map(ToString::to_string),
        missing_host_libs,
        abi_compatible,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Constructs a minimal valid synthetic ELF64 binary for `e_machine` (`62` = x86_64, `183` = aarch64)
    /// containing PT_LOAD, PT_INTERP, PT_DYNAMIC (DT_NEEDED, DT_RUNPATH, DT_STRTAB, DT_STRSZ), and string table.
    fn make_synthetic_elf64_for_machine(e_machine: u16, interp_bytes: &[u8]) -> Vec<u8> {
        let mut buf = vec![0u8; 4096];
        // ELF64 header
        buf[0..4].copy_from_slice(&ELF_MAGIC);
        buf[4] = ELFCLASS64;
        buf[5] = ELFDATA2LSB;
        buf[6] = 1; // EV_CURRENT
        buf[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
        buf[18..20].copy_from_slice(&e_machine.to_le_bytes());
        buf[20..24].copy_from_slice(&1u32.to_le_bytes());
        buf[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff = 64
        buf[52..54].copy_from_slice(&64u16.to_le_bytes()); // e_ehsize
        buf[54..56].copy_from_slice(&56u16.to_le_bytes()); // e_phentsize
        buf[56..58].copy_from_slice(&3u16.to_le_bytes()); // e_phnum = 3

        let interp_off = 512usize;
        buf[interp_off..interp_off + interp_bytes.len()].copy_from_slice(interp_bytes);

        let strtab_off = 1024usize;
        let strtab = b"\0libc.so.6\0libssl.so.3\0$ORIGIN/../lib\0";
        buf[strtab_off..strtab_off + strtab.len()].copy_from_slice(strtab);

        let dyn_off = 1536usize;
        let dyn_entries: &[(u64, u64)] = &[
            (DT_STRTAB, strtab_off as u64),
            (DT_STRSZ, strtab.len() as u64),
            (DT_NEEDED, 1),  // libc.so.6
            (DT_NEEDED, 11), // libssl.so.3
            (DT_RUNPATH, 23), // $ORIGIN/../lib
            (DT_NULL, 0),
        ];
        for (i, (tag, val)) in dyn_entries.iter().enumerate() {
            let p = dyn_off + i * 16;
            buf[p..p + 8].copy_from_slice(&tag.to_le_bytes());
            buf[p + 8..p + 16].copy_from_slice(&val.to_le_bytes());
        }

        // Program Header 0: PT_LOAD covering whole buffer 1:1
        let ph0 = 64usize;
        buf[ph0..ph0 + 4].copy_from_slice(&PT_LOAD.to_le_bytes());
        buf[ph0 + 8..ph0 + 16].copy_from_slice(&0u64.to_le_bytes());
        buf[ph0 + 16..ph0 + 24].copy_from_slice(&0u64.to_le_bytes());
        let total_len = buf.len() as u64;
        buf[ph0 + 32..ph0 + 40].copy_from_slice(&total_len.to_le_bytes());

        // Program Header 1: PT_INTERP
        let ph1 = 64 + 56;
        buf[ph1..ph1 + 4].copy_from_slice(&PT_INTERP.to_le_bytes());
        buf[ph1 + 8..ph1 + 16].copy_from_slice(&(interp_off as u64).to_le_bytes());
        buf[ph1 + 32..ph1 + 40].copy_from_slice(&(interp_bytes.len() as u64).to_le_bytes());

        // Program Header 2: PT_DYNAMIC
        let ph2 = 64 + 112;
        buf[ph2..ph2 + 4].copy_from_slice(&PT_DYNAMIC.to_le_bytes());
        buf[ph2 + 8..ph2 + 16].copy_from_slice(&(dyn_off as u64).to_le_bytes());
        buf[ph2 + 32..ph2 + 40].copy_from_slice(&((dyn_entries.len() * 16) as u64).to_le_bytes());

        buf
    }

    fn make_synthetic_elf64() -> Vec<u8> {
        make_synthetic_elf64_for_machine(62, b"/lib64/ld-linux-x86-64.so.2\0")
    }

    #[test]
    fn parses_synthetic_elf64_interp_needed_and_runpath() {
        let elf = make_synthetic_elf64();
        let parsed = parse_elf64_bytes(&elf).unwrap();
        assert_eq!(parsed.arch, "x86_64");
        assert_eq!(
            parsed.interp.as_deref(),
            Some("/lib64/ld-linux-x86-64.so.2")
        );
        assert_eq!(parsed.needed_libs, vec!["libc.so.6", "libssl.so.3"]);
        assert_eq!(parsed.runpath, vec!["$ORIGIN/../lib"]);
    }

    #[test]
    fn inspect_elf_binary_for_arch_handles_aarch64_and_cross_arch_rejection() {
        assert_eq!(crate::ir::host_ldconfig_arch_tag("x86_64"), "x86-64");
        assert_eq!(crate::ir::host_ldconfig_arch_tag("aarch64"), "AArch64");

        let tmp = tempfile::TempDir::new().unwrap();
        let arm_path = tmp.path().join("demo-aarch64");
        let x86_path = tmp.path().join("demo-x86_64");
        fs::write(
            &arm_path,
            make_synthetic_elf64_for_machine(183, b"/lib/ld-linux-aarch64.so.1\0"),
        )
        .unwrap();
        fs::write(&x86_path, make_synthetic_elf64()).unwrap();

        let host_libs: HashSet<String> = ["libc.so.6", "libssl.so.3"]
            .into_iter()
            .map(ToString::to_string)
            .collect();
        let bundled = HashSet::new();

        let arm_on_arm =
            inspect_elf_binary_for_arch(&arm_path, &host_libs, Some("2.41"), &bundled, "aarch64")
                .unwrap();
        assert_eq!(arm_on_arm.arch, "aarch64");
        assert_eq!(
            arm_on_arm.interp.as_deref(),
            Some("/lib/ld-linux-aarch64.so.1")
        );
        assert!(arm_on_arm.abi_compatible);
        assert!(arm_on_arm.notes.is_empty());

        let arm_on_x86 =
            inspect_elf_binary_for_arch(&arm_path, &host_libs, Some("2.41"), &bundled, "x86_64")
                .unwrap();
        assert!(!arm_on_x86.abi_compatible);
        assert!(arm_on_x86
            .notes
            .iter()
            .any(|n| n.contains("Non-x86_64 ELF architecture: aarch64")));

        let x86_on_arm =
            inspect_elf_binary_for_arch(&x86_path, &host_libs, Some("2.41"), &bundled, "aarch64")
                .unwrap();
        assert!(!x86_on_arm.abi_compatible);
        assert!(x86_on_arm
            .notes
            .iter()
            .any(|n| n.contains("Non-aarch64 ELF architecture: x86_64")));
    }

    #[test]
    fn rejects_truncated_or_non_elf_gracefully() {
        assert!(parse_elf64_bytes(b"not an elf").is_err());
        assert!(parse_elf64_bytes(&[0x7f, b'E', b'L', b'F', 2, 1]).is_err());
    }
}
