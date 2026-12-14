//! Pure-Rust declarative `.SRCINFO` parser and static `PKGBUILD` / `.install` analyzer.
//!
//! NEVER executes Bash or `source`s untrusted AUR scripts.

use crate::ir::{validate_pkg_name, BuildSystem, ChecksumKind, PackageIr, SourceEntry};
use anyhow::{bail, Result};
use regex::Regex;
use solar_common::sha256::sha256_bytes;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Default)]
struct RawSrcInfo {
    pkgbase: String,
    pkgnames: Vec<String>,
    pkgver: String,
    pkgrel: String,
    epoch: Option<String>,
    pkgdesc: String,
    url: String,
    license: Vec<String>,
    arch: Vec<String>,
    depends: Vec<String>,
    makedepends: Vec<String>,
    optdepends: Vec<String>,
    provides: Vec<String>,
    conflicts: Vec<String>,
    validpgpkeys: Vec<String>,
    install_script: Option<String>,
    sources_common: Vec<String>,
    sources_x86_64: Vec<String>,
    sums_common: BTreeMap<String, Vec<String>>,
    sums_x86_64: BTreeMap<String, Vec<String>>,
}

fn parse_srcinfo_raw(text: &str) -> RawSrcInfo {
    let mut info = RawSrcInfo::default();
    let mut in_pkgbase = true;

    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if key == "pkgbase" {
            in_pkgbase = true;
            info.pkgbase = val.to_string();
            continue;
        }
        if key == "pkgname" {
            in_pkgbase = false;
            if !val.is_empty() && !info.pkgnames.iter().any(|n| n == val) {
                info.pkgnames.push(val.to_string());
            }
            continue;
        }

        match key {
            "pkgver" => {
                if info.pkgver.is_empty() || in_pkgbase {
                    info.pkgver = val.to_string();
                }
            }
            "pkgrel" => {
                if info.pkgrel.is_empty() || in_pkgbase {
                    info.pkgrel = val.to_string();
                }
            }
            "epoch" => {
                if !val.is_empty() {
                    info.epoch = Some(val.to_string());
                }
            }
            "pkgdesc" => {
                if info.pkgdesc.is_empty() {
                    info.pkgdesc = val.to_string();
                }
            }
            "url" => {
                if info.url.is_empty() {
                    info.url = val.to_string();
                }
            }
            "license" => push_unique(&mut info.license, val),
            "arch" => push_unique(&mut info.arch, val),
            "depends" | "depends_x86_64" => push_unique(&mut info.depends, val),
            "makedepends" | "makedepends_x86_64" => push_unique(&mut info.makedepends, val),
            "optdepends" | "optdepends_x86_64" => push_unique(&mut info.optdepends, val),
            "provides" | "provides_x86_64" => push_unique(&mut info.provides, val),
            "conflicts" | "conflicts_x86_64" => push_unique(&mut info.conflicts, val),
            "validpgpkeys" => push_unique(&mut info.validpgpkeys, val),
            "install" => {
                if !val.is_empty() {
                    info.install_script = Some(val.to_string());
                }
            }
            "source" => info.sources_common.push(val.to_string()),
            "source_x86_64" => info.sources_x86_64.push(val.to_string()),
            "sha256sums" | "sha512sums" | "b2sums" | "sha1sums" | "md5sums" => {
                info.sums_common
                    .entry(key.to_string())
                    .or_default()
                    .push(val.to_string());
            }
            "sha256sums_x86_64" | "sha512sums_x86_64" | "b2sums_x86_64" | "sha1sums_x86_64"
            | "md5sums_x86_64" => {
                let base_key = key.trim_end_matches("_x86_64").to_string();
                info.sums_x86_64
                    .entry(base_key)
                    .or_default()
                    .push(val.to_string());
            }
            _ => {}
        }
    }

    info
}

fn push_unique(vec: &mut Vec<String>, val: &str) {
    if !val.is_empty() && !vec.iter().any(|x| x == val) {
        vec.push(val.to_string());
    }
}

fn split_source_uri(raw: &str) -> (Option<String>, String) {
    // Arch syntax: "custom-name.tar.gz::https://example.com/archive.tar.gz"
    if let Some((fname, uri)) = raw.split_once("::") {
        let f = fname.trim();
        let u = uri.trim();
        if !f.is_empty() && !u.is_empty() {
            return (Some(f.to_string()), u.to_string());
        }
    }
    (None, raw.trim().to_string())
}

fn resolve_checksum_for_idx(
    sums: &BTreeMap<String, Vec<String>>,
    idx: usize,
) -> (ChecksumKind, String) {
    let order = [
        ("sha512sums", ChecksumKind::Sha512),
        ("b2sums", ChecksumKind::Blake2b),
        ("sha256sums", ChecksumKind::Sha256),
        ("sha1sums", ChecksumKind::Sha1),
        ("md5sums", ChecksumKind::Md5),
    ];
    for (key, kind) in order {
        if let Some(list) = sums.get(key) {
            if let Some(val) = list.get(idx) {
                let clean = val.trim();
                if clean.eq_ignore_ascii_case("SKIP") {
                    return (ChecksumKind::Skip, "SKIP".to_string());
                }
                if !clean.is_empty() {
                    return (kind, clean.to_ascii_lowercase());
                }
            }
        }
    }
    (ChecksumKind::Missing, String::new())
}

/// Static scalar + array extractor for `PKGBUILD` (zero Bash execution).
#[derive(Debug, Clone, Default)]
pub struct StaticPkgbuildView {
    pub scalars: BTreeMap<String, String>,
    pub arrays: BTreeMap<String, Vec<String>>,
    pub has_prepare_fn: bool,
    pub has_build_fn: bool,
    pub has_check_fn: bool,
    pub has_package_fn: bool,
}

fn unquote_bash_token(tok: &str) -> String {
    let t = tok.trim();
    if t.len() >= 2 && ((t.starts_with('\'') && t.ends_with('\'')) || (t.starts_with('"') && t.ends_with('"'))) {
        return t[1..t.len() - 1].to_string();
    }
    t.to_string()
}

fn tokenize_bash_array_body(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = body.chars().peekable();

    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == '\\' && q == '"' {
                if let Some(next_c) = chars.next() {
                    cur.push(next_c);
                }
            } else if c == q {
                quote = None;
            } else {
                cur.push(c);
            }
        } else {
            match c {
                '#' => {
                    // Comment until newline
                    for nc in chars.by_ref() {
                        if nc == '\n' {
                            break;
                        }
                    }
                    if !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                    }
                }
                '\'' | '"' => {
                    quote = Some(c);
                }
                '\\' => {
                    if let Some(next_c) = chars.next() {
                        if next_c != '\n' {
                            cur.push(next_c);
                        }
                    }
                }
                w if w.is_whitespace() => {
                    if !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                    }
                }
                _ => cur.push(c),
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn parse_pkgbuild_static(text: &str) -> StaticPkgbuildView {
    let mut view = StaticPkgbuildView::default();
    let fn_re = Regex::new(r"(?m)^\s*(?:function\s+)?(prepare|build|check|package(?:_[A-Za-z0-9@._+-]+)?)\s*\(\s*\)\s*\{").unwrap();
    for cap in fn_re.captures_iter(text) {
        let name = cap.get(1).map(|m| m.as_str()).unwrap_or("");
        if name == "prepare" {
            view.has_prepare_fn = true;
        } else if name == "build" {
            view.has_build_fn = true;
        } else if name == "check" {
            view.has_check_fn = true;
        } else if name.starts_with("package") {
            view.has_package_fn = true;
        }
    }

    // Parse top-level array assignments (`name=(...)` or `name+=(...)`) across multiple lines
    // Stop scanning top-level variables once function bodies begin when nested, by tracking brace depth.
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0usize;
    let mut brace_depth: i32 = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            i += 1;
            continue;
        }
        if brace_depth == 0 {
            if let Some((lhs_raw, rhs_raw)) = trimmed.split_once('=') {
                let is_append = lhs_raw.ends_with('+');
                let key = lhs_raw.trim_end_matches('+').trim();
                let is_ident = !key.is_empty()
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_');
                if is_ident {
                    let rhs = rhs_raw.trim_start();
                    if let Some(after_paren) = rhs.strip_prefix('(') {
                        let mut body = String::new();
                        let mut found_close = false;
                        if let Some((inside, _)) = find_unquoted_close_paren(after_paren) {
                            body.push_str(inside);
                            found_close = true;
                        } else {
                            body.push_str(after_paren);
                            body.push('\n');
                            while i + 1 < lines.len() {
                                i += 1;
                                let next_l = lines[i];
                                if let Some((inside, _)) = find_unquoted_close_paren(next_l) {
                                    body.push_str(inside);
                                    found_close = true;
                                    break;
                                }
                                body.push_str(next_l);
                                body.push('\n');
                            }
                        }
                        if found_close {
                            let items = tokenize_bash_array_body(&body);
                            let entry = view.arrays.entry(key.to_string()).or_default();
                            if !is_append {
                                entry.clear();
                            }
                            entry.extend(items);
                            i += 1;
                            continue;
                        }
                    } else {
                        // Strip inline trailing comment outside quotes
                        let cleaned = strip_unquoted_comment(rhs);
                        let val = unquote_bash_token(cleaned.trim());
                        view.scalars.insert(key.to_string(), val);
                    }
                }
            }
        }
        // Quote- and comment-aware top-level brace depth tracking so unbalanced `{`/`}`
        // inside strings or comments never corrupt global variable parsing.
        let mut quote: Option<char> = None;
        let mut escaped = false;
        for ch in trimmed.chars() {
            if escaped {
                escaped = false;
                continue;
            }
            if let Some(q) = quote {
                if ch == '\\' && q == '"' {
                    escaped = true;
                } else if ch == q {
                    quote = None;
                }
            } else {
                match ch {
                    '#' => break,
                    '\'' | '"' => quote = Some(ch),
                    '\\' => escaped = true,
                    '{' => brace_depth += 1,
                    '}' => brace_depth = (brace_depth - 1).max(0),
                    _ => {}
                }
            }
        }
        i += 1;
    }

    view
}

fn find_unquoted_close_paren(s: &str) -> Option<(&str, &str)> {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if let Some(q) = quote {
            if ch == '\\' && q == '"' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
        } else {
            match ch {
                '#' => break,
                '\'' | '"' => quote = Some(ch),
                '\\' => escaped = true,
                ')' => return Some((&s[..idx], &s[idx + 1..])),
                _ => {}
            }
        }
    }
    None
}

fn strip_unquoted_comment(s: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if let Some(q) = quote {
            if ch == '\\' && q == '"' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
        } else {
            match ch {
                '\'' | '"' => quote = Some(ch),
                '\\' => escaped = true,
                '#' => return &s[..idx],
                _ => {}
            }
        }
    }
    s
}

fn detect_build_system(
    pkgname: &str,
    sources: &[SourceEntry],
    makedepends: &[String],
    pkgbuild: Option<&str>,
    has_build_fn: bool,
) -> BuildSystem {
    let lower_name = pkgname.to_ascii_lowercase();
    let lower_pb = pkgbuild.unwrap_or("").to_ascii_lowercase();

    if lower_name.ends_with("-appimage")
        || sources
            .iter()
            .any(|s| s.uri.to_ascii_lowercase().contains(".appimage"))
    {
        return BuildSystem::AppImage;
    }

    if lower_name.ends_with("-bin") && !has_build_fn {
        return BuildSystem::PrebuiltBinary;
    }

    if lower_pb.contains("cargo build")
        || lower_pb.contains("cargo install")
        || makedepends.iter().any(|d| d == "cargo" || d == "rust")
    {
        return BuildSystem::Cargo;
    }
    if lower_pb.contains("go build") || makedepends.iter().any(|d| d == "go") {
        return BuildSystem::Go;
    }
    if lower_pb.contains("cmake ") || makedepends.iter().any(|d| d == "cmake") {
        return BuildSystem::CMake;
    }
    if lower_pb.contains("arch-meson")
        || lower_pb.contains("meson setup")
        || lower_pb.contains("meson compile")
        || makedepends.iter().any(|d| d == "meson")
    {
        return BuildSystem::Meson;
    }
    if lower_pb.contains("python -m build")
        || lower_pb.contains("python -m installer")
        || makedepends.iter().any(|d| d == "python-build")
    {
        return BuildSystem::PythonPep517;
    }
    if lower_pb.contains("./configure") || lower_pb.contains("\n  make") || lower_pb.contains("\tmake") {
        return BuildSystem::MakeAutotools;
    }
    if !has_build_fn && !sources.is_empty() {
        return BuildSystem::PrebuiltBinary;
    }
    if has_build_fn {
        return BuildSystem::ComplexBash;
    }
    BuildSystem::Unknown
}

fn expand_simple_pkgbuild_vars(s: &str, pkgname: &str, pkgver: &str, pkgrel: &str) -> String {
    s.replace("${pkgname}", pkgname)
        .replace("$pkgname", pkgname)
        .replace("${pkgver}", pkgver)
        .replace("$pkgver", pkgver)
        .replace("${pkgrel}", pkgrel)
        .replace("$pkgrel", pkgrel)
}

/// Parses `.SRCINFO` + `PKGBUILD` into a verified `PackageIr` with `.SRCINFO` <-> `PKGBUILD` drift notes.
pub fn parse_aur_recipe(srcinfo: Option<&str>, pkgbuild: Option<&str>) -> Result<PackageIr> {
    if srcinfo.is_none() && pkgbuild.is_none() {
        bail!("Neither .SRCINFO nor PKGBUILD provided");
    }

    let pb_view = pkgbuild.map(parse_pkgbuild_static).unwrap_or_default();
    let si = srcinfo.map(parse_srcinfo_raw).unwrap_or_default();

    let pkgname = if let Some(first) = si.pkgnames.first() {
        first.clone()
    } else if !si.pkgbase.is_empty() {
        si.pkgbase.clone()
    } else if let Some(s) = pb_view.scalars.get("pkgname") {
        s.clone()
    } else if let Some(arr) = pb_view.arrays.get("pkgname").and_then(|a| a.first()) {
        arr.clone()
    } else {
        bail!("Unable to determine pkgname from .SRCINFO or PKGBUILD");
    };
    validate_pkg_name(&pkgname).map_err(|e| anyhow::anyhow!(e))?;

    let pkgbase = if !si.pkgbase.is_empty() {
        si.pkgbase.clone()
    } else if let Some(s) = pb_view.scalars.get("pkgbase") {
        s.clone()
    } else {
        pkgname.clone()
    };
    validate_pkg_name(&pkgbase).map_err(|e| anyhow::anyhow!(e))?;

    let split_packages = if !si.pkgnames.is_empty() {
        si.pkgnames.clone()
    } else if let Some(arr) = pb_view.arrays.get("pkgname") {
        arr.clone()
    } else {
        vec![pkgname.clone()]
    };

    let pkgver = if !si.pkgver.is_empty() {
        si.pkgver.clone()
    } else {
        pb_view.scalars.get("pkgver").cloned().unwrap_or_default()
    };
    let pkgrel = if !si.pkgrel.is_empty() {
        si.pkgrel.clone()
    } else {
        pb_view
            .scalars
            .get("pkgrel")
            .cloned()
            .unwrap_or_else(|| "1".to_string())
    };
    let epoch = si.epoch.clone().or_else(|| pb_view.scalars.get("epoch").cloned());

    let pkgdesc = if !si.pkgdesc.is_empty() {
        si.pkgdesc.clone()
    } else {
        pb_view.scalars.get("pkgdesc").cloned().unwrap_or_default()
    };
    let url = if !si.url.is_empty() {
        si.url.clone()
    } else {
        pb_view.scalars.get("url").cloned().unwrap_or_default()
    };
    let license = if !si.license.is_empty() {
        si.license.clone()
    } else {
        pb_view.arrays.get("license").cloned().unwrap_or_default()
    };
    let arch = if !si.arch.is_empty() {
        si.arch.clone()
    } else {
        pb_view.arrays.get("arch").cloned().unwrap_or_default()
    };
    let depends = if !si.depends.is_empty() {
        si.depends.clone()
    } else {
        pb_view.arrays.get("depends").cloned().unwrap_or_default()
    };
    let makedepends = if !si.makedepends.is_empty() {
        si.makedepends.clone()
    } else {
        pb_view.arrays.get("makedepends").cloned().unwrap_or_default()
    };
    let optdepends = if !si.optdepends.is_empty() {
        si.optdepends.clone()
    } else {
        pb_view.arrays.get("optdepends").cloned().unwrap_or_default()
    };
    let provides = if !si.provides.is_empty() {
        si.provides.clone()
    } else {
        pb_view.arrays.get("provides").cloned().unwrap_or_default()
    };
    let conflicts = if !si.conflicts.is_empty() {
        si.conflicts.clone()
    } else {
        pb_view.arrays.get("conflicts").cloned().unwrap_or_default()
    };
    let validpgpkeys = if !si.validpgpkeys.is_empty() {
        si.validpgpkeys.clone()
    } else {
        pb_view.arrays.get("validpgpkeys").cloned().unwrap_or_default()
    };
    let install_script = si
        .install_script
        .clone()
        .or_else(|| pb_view.scalars.get("install").cloned())
        .filter(|s| !s.is_empty());

    // Assemble sources (common + x86_64) with matched checksums
    let mut sources = Vec::new();
    if srcinfo.is_some() {
        for (idx, raw) in si.sources_common.iter().enumerate() {
            let (filename, uri) = split_source_uri(raw);
            let (checksum_kind, checksum) = resolve_checksum_for_idx(&si.sums_common, idx);
            sources.push(SourceEntry {
                filename,
                uri,
                arch: None,
                checksum_kind,
                checksum,
            });
        }
        for (idx, raw) in si.sources_x86_64.iter().enumerate() {
            let (filename, uri) = split_source_uri(raw);
            let (checksum_kind, checksum) = resolve_checksum_for_idx(&si.sums_x86_64, idx);
            sources.push(SourceEntry {
                filename,
                uri,
                arch: Some("x86_64".to_string()),
                checksum_kind,
                checksum,
            });
        }
    } else {
        let mut pb_sums_common = BTreeMap::new();
        let mut pb_sums_x86_64 = BTreeMap::new();
        for k in ["sha512sums", "b2sums", "sha256sums", "sha1sums", "md5sums"] {
            if let Some(v) = pb_view.arrays.get(k) {
                pb_sums_common.insert(k.to_string(), v.clone());
            }
            if let Some(v) = pb_view.arrays.get(&format!("{k}_x86_64")) {
                pb_sums_x86_64.insert(k.to_string(), v.clone());
            }
        }
        if let Some(arr) = pb_view.arrays.get("source") {
            for (idx, raw) in arr.iter().enumerate() {
                let expanded = expand_simple_pkgbuild_vars(raw, &pkgname, &pkgver, &pkgrel);
                let (filename, uri) = split_source_uri(&expanded);
                let (checksum_kind, checksum) = resolve_checksum_for_idx(&pb_sums_common, idx);
                sources.push(SourceEntry {
                    filename,
                    uri,
                    arch: None,
                    checksum_kind,
                    checksum,
                });
            }
        }
        if let Some(arr) = pb_view.arrays.get("source_x86_64") {
            for (idx, raw) in arr.iter().enumerate() {
                let expanded = expand_simple_pkgbuild_vars(raw, &pkgname, &pkgver, &pkgrel);
                let (filename, uri) = split_source_uri(&expanded);
                let (checksum_kind, checksum) = resolve_checksum_for_idx(&pb_sums_x86_64, idx);
                sources.push(SourceEntry {
                    filename,
                    uri,
                    arch: Some("x86_64".to_string()),
                    checksum_kind,
                    checksum,
                });
            }
        }
    }

    // Drift detection between .SRCINFO and PKGBUILD (scalars, pkgname arrays, sources, checksums, deps, install)
    let mut drift_notes = Vec::new();
    if srcinfo.is_some() && pkgbuild.is_some() {
        if let Some(pb_ver) = pb_view.scalars.get("pkgver") {
            if !si.pkgver.is_empty() && !pb_ver.is_empty() && pb_ver != &si.pkgver && !pb_ver.contains('$') {
                drift_notes.push(format!(
                    "pkgver mismatch: .SRCINFO='{}' vs PKGBUILD='{}'",
                    si.pkgver, pb_ver
                ));
            }
        }
        if let Some(pb_rel) = pb_view.scalars.get("pkgrel") {
            if !si.pkgrel.is_empty() && !pb_rel.is_empty() && pb_rel != &si.pkgrel && !pb_rel.contains('$') {
                drift_notes.push(format!(
                    "pkgrel mismatch: .SRCINFO='{}' vs PKGBUILD='{}'",
                    si.pkgrel, pb_rel
                ));
            }
        }
        if let Some(pb_ep) = pb_view.scalars.get("epoch") {
            if si.epoch.as_deref() != Some(pb_ep.as_str()) && !pb_ep.is_empty() && !pb_ep.contains('$') {
                drift_notes.push(format!(
                    "epoch mismatch: .SRCINFO={:?} vs PKGBUILD='{}'",
                    si.epoch, pb_ep
                ));
            }
        }
        if let Some(pb_name) = pb_view.scalars.get("pkgname") {
            if !si.pkgnames.is_empty()
                && !si.pkgnames.iter().any(|n| n == pb_name)
                && !pb_name.contains('$')
            {
                drift_notes.push(format!(
                    "pkgname mismatch: .SRCINFO={:?} vs PKGBUILD='{}'",
                    si.pkgnames, pb_name
                ));
            }
        }
        if let Some(pb_names) = pb_view.arrays.get("pkgname") {
            if !si.pkgnames.is_empty() && pb_names != &si.pkgnames {
                drift_notes.push(format!(
                    "split pkgname() array mismatch: .SRCINFO={:?} vs PKGBUILD={:?}",
                    si.pkgnames, pb_names
                ));
            }
        }
        if let Some(pb_src) = pb_view.arrays.get("source") {
            if pb_src.len() != si.sources_common.len() {
                drift_notes.push(format!(
                    "source() count mismatch: .SRCINFO={} vs PKGBUILD={}",
                    si.sources_common.len(),
                    pb_src.len()
                ));
            } else {
                for (si_s, pb_s) in si.sources_common.iter().zip(pb_src.iter()) {
                    let exp = expand_simple_pkgbuild_vars(pb_s, &pkgname, &pkgver, &pkgrel);
                    if !exp.contains('$') && exp != *si_s {
                        drift_notes.push(format!(
                            "source() entry drift: .SRCINFO='{}' vs PKGBUILD='{}'",
                            si_s, exp
                        ));
                    }
                }
            }
        }
        if let Some(pb_src64) = pb_view.arrays.get("source_x86_64") {
            if pb_src64.len() != si.sources_x86_64.len() {
                drift_notes.push(format!(
                    "source_x86_64() count mismatch: .SRCINFO={} vs PKGBUILD={}",
                    si.sources_x86_64.len(),
                    pb_src64.len()
                ));
            } else {
                for (si_s, pb_s) in si.sources_x86_64.iter().zip(pb_src64.iter()) {
                    let exp = expand_simple_pkgbuild_vars(pb_s, &pkgname, &pkgver, &pkgrel);
                    if !exp.contains('$') && exp != *si_s {
                        drift_notes.push(format!(
                            "source_x86_64() entry drift: .SRCINFO='{}' vs PKGBUILD='{}'",
                            si_s, exp
                        ));
                    }
                }
            }
        }
        // Checksum arrays drift check (common & _x86_64)
        for sum_key in ["sha256sums", "sha512sums", "b2sums", "sha1sums", "md5sums"] {
            if let Some(pb_sums) = pb_view.arrays.get(sum_key) {
                let si_sums = si.sums_common.get(sum_key).cloned().unwrap_or_default();
                let pb_norm: Vec<String> = pb_sums.iter().map(|s| s.trim().to_ascii_lowercase()).collect();
                let si_norm: Vec<String> = si_sums.iter().map(|s| s.trim().to_ascii_lowercase()).collect();
                if pb_norm != si_norm {
                    drift_notes.push(format!(
                        "{sum_key}() mismatch: .SRCINFO={si_norm:?} vs PKGBUILD={pb_norm:?}"
                    ));
                }
            }
            let sum_key64 = format!("{sum_key}_x86_64");
            if let Some(pb_sums) = pb_view.arrays.get(&sum_key64) {
                let si_sums = si.sums_x86_64.get(sum_key).cloned().unwrap_or_default();
                let pb_norm: Vec<String> = pb_sums.iter().map(|s| s.trim().to_ascii_lowercase()).collect();
                let si_norm: Vec<String> = si_sums.iter().map(|s| s.trim().to_ascii_lowercase()).collect();
                if pb_norm != si_norm {
                    drift_notes.push(format!(
                        "{sum_key64}() mismatch: .SRCINFO={si_norm:?} vs PKGBUILD={pb_norm:?}"
                    ));
                }
            }
        }
        // Runtime/build dependency arrays drift check
        for (pb_key, si_list) in [
            ("depends", &si.depends),
            ("makedepends", &si.makedepends),
        ] {
            if let Some(pb_deps) = pb_view.arrays.get(pb_key) {
                for d in pb_deps {
                    if !d.contains('$') && !si_list.iter().any(|x| x == d) {
                        drift_notes.push(format!(
                            "{pb_key}() entry '{d}' in PKGBUILD is absent from .SRCINFO"
                        ));
                    }
                }
            }
        }
        if let Some(pb_inst) = pb_view.scalars.get("install") {
            if !pb_inst.is_empty() && si.install_script.is_none() {
                drift_notes.push(format!(
                    "PKGBUILD declares install='{pb_inst}' which is missing from .SRCINFO"
                ));
            }
        }
    }

    let build_system = detect_build_system(
        &pkgname,
        &sources,
        &makedepends,
        pkgbuild,
        pb_view.has_build_fn,
    );

    Ok(PackageIr {
        pkgbase,
        pkgname,
        split_packages,
        pkgver,
        pkgrel,
        epoch,
        pkgdesc,
        url,
        license,
        arch,
        depends,
        makedepends,
        optdepends,
        provides,
        conflicts,
        sources,
        validpgpkeys,
        install_script,
        build_system,
        has_prepare_fn: pb_view.has_prepare_fn,
        has_build_fn: pb_view.has_build_fn,
        has_check_fn: pb_view.has_check_fn,
        has_package_fn: pb_view.has_package_fn,
        srcinfo_present: srcinfo.is_some(),
        pkgbuild_present: pkgbuild.is_some(),
        pkgbuild_sha256: pkgbuild.map(|s| sha256_bytes(s.as_bytes())).unwrap_or_default(),
        srcinfo_sha256: srcinfo.map(|s| sha256_bytes(s.as_bytes())).unwrap_or_default(),
        drift_notes,
    })
}

/// Loads `.SRCINFO`, `PKGBUILD`, and optional `.install` script from a snapshot directory.
pub fn load_recipe_dir(dir: &Path) -> Result<(PackageIr, Option<String>, Option<String>)> {
    let srcinfo_path = dir.join(".SRCINFO");
    let pkgbuild_path = dir.join("PKGBUILD");
    let srcinfo = if srcinfo_path.is_file() {
        Some(fs::read_to_string(&srcinfo_path)?)
    } else {
        None
    };
    let pkgbuild = if pkgbuild_path.is_file() {
        Some(fs::read_to_string(&pkgbuild_path)?)
    } else {
        None
    };
    let ir = parse_aur_recipe(srcinfo.as_deref(), pkgbuild.as_deref())?;
    let install_body = ir.install_script.as_deref().and_then(|rel| {
        if rel.contains('/') || rel.contains("..") {
            return None;
        }
        fs::read_to_string(dir.join(rel)).ok()
    });
    Ok((ir, pkgbuild, install_body))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_SRCINFO: &str = r#"
pkgbase = ripgrep-bin
	pkgdesc = Fast line-oriented search tool
	pkgver = 14.1.1
	pkgrel = 1
	url = https://github.com/BurntSushi/ripgrep
	arch = x86_64
	license = MIT
	depends = glibc
	source_x86_64 = ripgrep-14.1.1.tar.gz::https://github.com/BurntSushi/ripgrep/releases/download/14.1.1/ripgrep-14.1.1-x86_64-unknown-linux-musl.tar.gz
	sha256sums_x86_64 = 4cf9f2741e6c465ffdb7c26f38056a59e2a2544b51f7cc128ef28337eeae4d8e

pkgname = ripgrep-bin
"#;

    const SAMPLE_PKGBUILD: &str = r#"
pkgname=ripgrep-bin
pkgver=14.1.1
pkgrel=1
pkgdesc="Fast line-oriented search tool"
arch=('x86_64')
url="https://github.com/BurntSushi/ripgrep"
license=('MIT')
depends=('glibc')
source_x86_64=("ripgrep-${pkgver}.tar.gz::https://github.com/BurntSushi/ripgrep/releases/download/${pkgver}/ripgrep-${pkgver}-x86_64-unknown-linux-musl.tar.gz")
sha256sums_x86_64=('4cf9f2741e6c465ffdb7c26f38056a59e2a2544b51f7cc128ef28337eeae4d8e')

package() {
  install -Dm755 rg "$pkgdir/usr/bin/rg"
}
"#;

    #[test]
    fn parses_clean_bin_recipe_with_zero_drift() {
        let ir = parse_aur_recipe(Some(SAMPLE_SRCINFO), Some(SAMPLE_PKGBUILD)).unwrap();
        assert_eq!(ir.pkgname, "ripgrep-bin");
        assert_eq!(ir.full_version(), "14.1.1-1");
        assert_eq!(ir.build_system, BuildSystem::PrebuiltBinary);
        assert_eq!(ir.sources.len(), 1);
        assert_eq!(ir.sources[0].arch.as_deref(), Some("x86_64"));
        assert_eq!(ir.sources[0].checksum_kind, ChecksumKind::Sha256);
        assert!(ir.drift_notes.is_empty(), "drift={:?}", ir.drift_notes);
    }

    #[test]
    fn detects_srcinfo_vs_pkgbuild_source_and_version_drift() {
        let tampered_pb = SAMPLE_PKGBUILD
            .replace("pkgver=14.1.1", "pkgver=14.1.2")
            .replace("github.com/BurntSushi", "evil.example/BurntSushi");
        let ir = parse_aur_recipe(Some(SAMPLE_SRCINFO), Some(&tampered_pb)).unwrap();
        assert!(
            ir.drift_notes.iter().any(|n| n.contains("pkgver mismatch")),
            "expected pkgver mismatch in {:?}",
            ir.drift_notes
        );
        assert!(
            ir.drift_notes.iter().any(|n| n.contains("source_x86_64")),
            "expected source_x86_64 drift in {:?}",
            ir.drift_notes
        );
    }

    #[test]
    fn detects_checksum_and_depends_drift_and_survives_braces_in_pkgdesc() {
        let tampered_pb = SAMPLE_PKGBUILD
            .replace(
                "pkgdesc=\"Fast line-oriented search tool\"",
                "pkgdesc=\"Fast {unbalanced brace tool\"",
            )
            .replace(
                "depends=('glibc')",
                "depends=('glibc' 'hidden-dep')",
            )
            .replace(
                "4cf9f2741e6c465ffdb7c26f38056a59e2a2544b51f7cc128ef28337eeae4d8e",
                "0000000000000000000000000000000000000000000000000000000000000000",
            );
        let ir = parse_aur_recipe(Some(SAMPLE_SRCINFO), Some(&tampered_pb)).unwrap();
        assert!(
            ir.drift_notes.iter().any(|n| n.contains("sha256sums_x86_64")),
            "expected checksum drift despite unbalanced brace in pkgdesc: {:?}",
            ir.drift_notes
        );
        assert!(
            ir.drift_notes.iter().any(|n| n.contains("hidden-dep")),
            "expected depends drift: {:?}",
            ir.drift_notes
        );
    }
}
