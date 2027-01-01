//! Loopback-only authenticated async WebDAV server exposing configured host directories
//! to macOS Finder (mounted inside the guest at `http://bsm:<token>@10.0.2.2:<port>/`).
//!
//! Security & safety guarantees:
//! - Strictly binds `127.0.0.1:<port>` (QEMU user-net exposes loopback host via `10.0.2.2`).
//! - Rejects non-loopback `Host` headers (blocks DNS rebinding).
//! - Requires per-session HTTP Basic Auth token (`bsm:<token>`) when configured.
//! - Rejects symlinks (including dangling symlinks!), `..`, and NUL bytes via `symlink_metadata`.
//! - Refuses `DELETE` and `MOVE` on any share root (`path == root_canon`).
//! - Uses `O_NOFOLLOW` when copying files (`COPY`) and atomic temp-rename on `PUT`.
//! - Filters macOS metadata litter (`._*`, `.DS_Store`, `.localized`, etc.).

use crate::SharedFolderEntry;
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::fs;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_UPLOAD_BYTES: usize = 4 * 1024 * 1024 * 1024; // 4 GiB

static UPLOAD_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn is_mac_litter(name: &str) -> bool {
    name.starts_with("._")
        || matches!(
            name,
            ".DS_Store"
                | ".localized"
                | ".metadata_never_index"
                | ".Spotlight-V100"
                | ".Trashes"
                | ".fseventsd"
                | ".hidden"
        )
}

#[derive(Debug, Clone)]
pub struct WebDavServer {
    roots: Arc<Vec<SharedFolderEntry>>,
    auth_header_expected: Option<String>,
    pub port: u16,
}

impl WebDavServer {
    pub async fn start(
        port: u16,
        roots: Vec<SharedFolderEntry>,
        auth_token: Option<String>,
        mut shutdown: watch::Receiver<bool>,
    ) -> Result<(u16, tokio::task::JoinHandle<()>)> {
        let listener = TcpListener::bind(("127.0.0.1", port)).await?;
        let actual_port = listener.local_addr()?.port();
        let auth_header_expected = auth_token
            .filter(|t| !t.is_empty())
            .map(|t| format!("Basic {}", base64_encode(format!("bsm:{t}").as_bytes())));
        let server = Arc::new(Self {
            roots: Arc::new(roots),
            auth_header_expected,
            port: actual_port,
        });

        let handle = tokio::spawn(async move {
            loop {
                tokio::select! {
                    res = listener.accept() => {
                        match res {
                            Ok((stream, _)) => {
                                let srv = server.clone();
                                tokio::spawn(async move {
                                    let _ = srv.handle_conn(stream).await;
                                });
                            }
                            Err(_) => break,
                        }
                    }
                    _ = shutdown.changed() => {
                        if *shutdown.borrow() {
                            break;
                        }
                    }
                }
            }
        });
        Ok((actual_port, handle))
    }

    async fn handle_conn(&self, mut stream: TcpStream) -> Result<()> {
        let (method, raw_path, headers, initial_body) = match read_http_head(&mut stream).await {
            Ok(Some(v)) => v,
            Ok(None) => return Ok(()),
            Err(_) => {
                send_simple(&mut stream, 400, "Bad Request", "Bad Request").await?;
                return Ok(());
            }
        };

        // Block DNS rebinding by allowing only loopback / QEMU user-net Host headers.
        let host_hdr = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("host"))
            .map(|(_, v)| v.trim())
            .unwrap_or("");
        if !is_allowed_host_header(host_hdr) {
            send_simple(&mut stream, 403, "Forbidden", "Disallowed Host header").await?;
            return Ok(());
        }

        // Enforce HTTP Basic Auth token when configured (prevents other local UIDs on multi-user hosts).
        if let Some(ref expected) = self.auth_header_expected {
            let got = headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("authorization"))
                .map(|(_, v)| v.trim())
                .unwrap_or("");
            if !constant_time_eq(got.as_bytes(), expected.as_bytes()) {
                let resp = "HTTP/1.1 401 Unauthorized\r\n\
                    WWW-Authenticate: Basic realm=\"BSM WebDAV\"\r\n\
                    Content-Type: text/plain; charset=utf-8\r\n\
                    Content-Length: 12\r\n\
                    Connection: close\r\n\r\nUnauthorized";
                stream.write_all(resp.as_bytes()).await?;
                return Ok(());
            }
        }

        let transfer_encoding = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("transfer-encoding"))
            .map(|(_, v)| v.trim().to_ascii_lowercase());
        let content_len_hdr = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
            .map(|(_, v)| v.trim());
        let content_len: Option<usize> = match content_len_hdr {
            Some(raw) => match raw.parse::<usize>() {
                Ok(n) => Some(n),
                Err(_) => {
                    send_simple(&mut stream, 400, "Bad Request", "Invalid Content-Length").await?;
                    return Ok(());
                }
            },
            None => None,
        };

        if content_len.is_some_and(|n| n > MAX_UPLOAD_BYTES) {
            send_simple(&mut stream, 413, "Payload Too Large", "Too large").await?;
            return Ok(());
        }

        let decoded_path = percent_decode(raw_path.split('?').next().unwrap_or(&raw_path));
        if decoded_path.contains('\0') {
            send_simple(&mut stream, 400, "Bad Request", "Invalid path").await?;
            return Ok(());
        }

        match method.as_str() {
            "OPTIONS" => {
                let resp = "HTTP/1.1 200 OK\r\n\
                    DAV: 1, 2\r\n\
                    MS-Author-Via: DAV\r\n\
                    Allow: OPTIONS, GET, HEAD, PUT, DELETE, MKCOL, PROPFIND, COPY, MOVE, LOCK, UNLOCK\r\n\
                    Content-Length: 0\r\n\
                    Connection: close\r\n\r\n";
                stream.write_all(resp.as_bytes()).await?;
            }
            "PROPFIND" => {
                let depth = headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("depth"))
                    .map(|(_, v)| v.trim())
                    .unwrap_or("1");
                self.handle_propfind(&mut stream, &decoded_path, depth)
                    .await?;
            }
            "GET" | "HEAD" => {
                let range = headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("range"))
                    .map(|(_, v)| v.trim().to_string());
                self.handle_get(&mut stream, &decoded_path, method == "HEAD", range.as_deref())
                    .await?;
            }
            "PUT" => {
                if transfer_encoding
                    .as_deref()
                    .is_some_and(|te| te.contains("chunked"))
                {
                    send_simple(
                        &mut stream,
                        501,
                        "Not Implemented",
                        "Chunked Transfer-Encoding is not supported",
                    )
                    .await?;
                    return Ok(());
                }
                let Some(clen) = content_len else {
                    send_simple(
                        &mut stream,
                        411,
                        "Length Required",
                        "Content-Length header is required for PUT",
                    )
                    .await?;
                    return Ok(());
                };
                self.handle_put(&mut stream, &decoded_path, initial_body, clen)
                    .await?;
            }
            "MKCOL" => self.handle_mkcol(&mut stream, &decoded_path).await?,
            "DELETE" => self.handle_delete(&mut stream, &decoded_path).await?,
            "MOVE" => {
                let dest = headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("destination"))
                    .map(|(_, v)| v.trim().to_string())
                    .unwrap_or_default();
                self.handle_move(&mut stream, &decoded_path, &dest).await?;
            }
            "LOCK" => {
                let body = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
                    <D:prop xmlns:D=\"DAV:\"><D:lockdiscovery><D:activelock>\
                    <D:locktype><D:write/></D:locktype><D:lockscope><D:exclusive/></D:lockscope>\
                    <D:depth>0</D:depth><D:timeout>Second-300</D:timeout>\
                    <D:locktoken><D:href>urn:uuid:bsm-lock-0</D:href></D:locktoken>\
                    </D:activelock></D:lockdiscovery></D:prop>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/xml; charset=utf-8\r\nLock-Token: <urn:uuid:bsm-lock-0>\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(resp.as_bytes()).await?;
            }
            "UNLOCK" => {
                send_simple(&mut stream, 204, "No Content", "").await?;
            }
            "COPY" => {
                let dest = headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("destination"))
                    .map(|(_, v)| v.trim().to_string())
                    .unwrap_or_default();
                self.handle_copy(&mut stream, &decoded_path, &dest).await?;
            }
            _ => {
                send_simple(&mut stream, 405, "Method Not Allowed", "Unsupported").await?;
            }
        }
        Ok(())
    }

    fn resolve_path(&self, req_path: &str) -> Result<ResolvedPath, u16> {
        let trimmed = req_path.trim_start_matches('/');
        if trimmed.is_empty() {
            return Ok(ResolvedPath::VirtualRoot);
        }
        let (alias, rest) = match trimmed.split_once('/') {
            Some((a, r)) => (a, r),
            None => (trimmed, ""),
        };
        let entry = self
            .roots
            .iter()
            .find(|r| r.alias == alias && !r.disabled)
            .ok_or(404u16)?;
        let root_canon = std::fs::canonicalize(&entry.host_path).map_err(|_| 404u16)?;
        let mut target = root_canon.clone();
        for comp in Path::new(rest).components() {
            match comp {
                Component::Normal(seg) => {
                    target.push(seg);
                    // Reject symlinks at EVERY path segment (blocks dangling & live symlink escapes).
                    if let Ok(meta) = std::fs::symlink_metadata(&target) {
                        if meta.file_type().is_symlink() {
                            return Err(403);
                        }
                    }
                }
                Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(403);
                }
            }
        }

        let check = match std::fs::symlink_metadata(&target) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(403);
                }
                std::fs::canonicalize(&target).map_err(|_| 403u16)?
            }
            Err(_) => {
                let parent = target.parent().ok_or(403u16)?;
                let parent_canon = std::fs::canonicalize(parent).map_err(|_| 404u16)?;
                if !parent_canon.starts_with(&root_canon) {
                    return Err(403);
                }
                let name = target.file_name().ok_or(403u16)?;
                parent_canon.join(name)
            }
        };
        if !check.starts_with(&root_canon) {
            return Err(403);
        }
        Ok(ResolvedPath::Host {
            is_root: check == root_canon,
            path: check,
            readonly: entry.readonly,
        })
    }

    async fn handle_propfind(
        &self,
        stream: &mut TcpStream,
        req_path: &str,
        depth: &str,
    ) -> Result<()> {
        let mut xml =
            String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?><D:multistatus xmlns:D=\"DAV:\">");
        match self.resolve_path(req_path) {
            Err(code) => {
                send_simple(stream, code, "Forbidden", "Access denied").await?;
                return Ok(());
            }
            Ok(ResolvedPath::VirtualRoot) => {
                xml.push_str(&prop_dir_xml("/", "BlazeOS", Utc::now()));
                if depth != "0" {
                    for r in self.roots.iter().filter(|r| !r.disabled) {
                        let href = format!("/{}/", percent_encode_seg(&r.alias));
                        xml.push_str(&prop_dir_xml(&href, &r.alias, Utc::now()));
                    }
                }
            }
            Ok(ResolvedPath::Host { path, .. }) => {
                let meta = match fs::symlink_metadata(&path).await {
                    Ok(m) if !m.file_type().is_symlink() => m,
                    Ok(_) => {
                        send_simple(stream, 403, "Forbidden", "Symlinks denied").await?;
                        return Ok(());
                    }
                    Err(_) => {
                        send_simple(stream, 404, "Not Found", "Not found").await?;
                        return Ok(());
                    }
                };
                let mtime = meta
                    .modified()
                    .map(DateTime::<Utc>::from)
                    .unwrap_or_else(|_| Utc::now());
                let name = path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                let norm_href = if meta.is_dir() && !req_path.ends_with('/') {
                    format!("{req_path}/")
                } else {
                    req_path.to_string()
                };
                if meta.is_dir() {
                    xml.push_str(&prop_dir_xml(&norm_href, &name, mtime));
                    if depth != "0" {
                        if let Ok(mut rd) = fs::read_dir(&path).await {
                            while let Ok(Some(ent)) = rd.next_entry().await {
                                let cname = ent.file_name().to_string_lossy().to_string();
                                if is_mac_litter(&cname) {
                                    continue;
                                }
                                let Ok(cmeta) = fs::symlink_metadata(ent.path()).await else {
                                    continue;
                                };
                                if cmeta.file_type().is_symlink() {
                                    continue;
                                }
                                let cmtime = cmeta
                                    .modified()
                                    .map(DateTime::<Utc>::from)
                                    .unwrap_or_else(|_| Utc::now());
                                let chref = format!(
                                    "{norm_href}{}{}",
                                    percent_encode_seg(&cname),
                                    if cmeta.is_dir() { "/" } else { "" }
                                );
                                if cmeta.is_dir() {
                                    xml.push_str(&prop_dir_xml(&chref, &cname, cmtime));
                                } else {
                                    xml.push_str(&prop_file_xml(&chref, &cname, cmeta.len(), cmtime));
                                }
                            }
                        }
                    }
                } else {
                    xml.push_str(&prop_file_xml(&norm_href, &name, meta.len(), mtime));
                }
            }
        }
        xml.push_str("</D:multistatus>");
        let resp = format!(
            "HTTP/1.1 207 Multi-Status\r\nContent-Type: application/xml; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{xml}",
            xml.len()
        );
        stream.write_all(resp.as_bytes()).await?;
        Ok(())
    }

    async fn handle_get(
        &self,
        stream: &mut TcpStream,
        req_path: &str,
        head_only: bool,
        range_hdr: Option<&str>,
    ) -> Result<()> {
        let path = match self.resolve_path(req_path) {
            Ok(ResolvedPath::Host { path, .. }) => path,
            Ok(ResolvedPath::VirtualRoot) => {
                send_simple(stream, 200, "OK", "BSM WebDAV Root").await?;
                return Ok(());
            }
            Err(code) => {
                send_simple(stream, code, "Error", "Denied").await?;
                return Ok(());
            }
        };
        let meta = match fs::symlink_metadata(&path).await {
            Ok(m) if m.is_file() && !m.file_type().is_symlink() => m,
            Ok(m) if m.file_type().is_symlink() => {
                send_simple(stream, 403, "Forbidden", "Symlinks denied").await?;
                return Ok(());
            }
            _ => {
                send_simple(stream, 404, "Not Found", "Not found").await?;
                return Ok(());
            }
        };
        let total = meta.len();
        let (start, end, partial) = parse_range(range_hdr, total);
        let len = if total == 0 { 0 } else { end.saturating_sub(start) + 1 };
        let hdr = if partial {
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total}\r\nAccept-Ranges: bytes\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
            )
        } else {
            format!(
                "HTTP/1.1 200 OK\r\nAccept-Ranges: bytes\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
            )
        };
        stream.write_all(hdr.as_bytes()).await?;
        if !head_only && total > 0 {
            let mut f = fs::File::open(&path).await?;
            if start > 0 {
                f.seek(std::io::SeekFrom::Start(start)).await?;
            }
            let mut left = if partial { len } else { total };
            let mut buf = vec![0u8; 65536];
            while left > 0 {
                let take = (buf.len() as u64).min(left) as usize;
                let n = f.read(&mut buf[..take]).await?;
                if n == 0 {
                    break;
                }
                stream.write_all(&buf[..n]).await?;
                left -= n as u64;
            }
        }
        Ok(())
    }

    async fn handle_put(
        &self,
        stream: &mut TcpStream,
        req_path: &str,
        initial_body: Vec<u8>,
        content_len: usize,
    ) -> Result<()> {
        let (path, readonly, is_root) = match self.resolve_path(req_path) {
            Ok(ResolvedPath::Host {
                path,
                readonly,
                is_root,
            }) => (path, readonly, is_root),
            Ok(ResolvedPath::VirtualRoot) => {
                send_simple(stream, 403, "Forbidden", "Cannot write root").await?;
                return Ok(());
            }
            Err(code) => {
                send_simple(stream, code, "Error", "Denied").await?;
                return Ok(());
            }
        };
        if readonly || is_root {
            send_simple(stream, 403, "Forbidden", "Cannot write share root or read-only share")
                .await?;
            return Ok(());
        }
        if path
            .file_name()
            .is_some_and(|n| is_mac_litter(&n.to_string_lossy()))
        {
            send_simple(stream, 204, "No Content", "").await?;
            return Ok(());
        }
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let seq = UPLOAD_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = parent.join(format!(".bsm-upload-{}-{seq}", std::process::id()));
        let write_res: std::result::Result<usize, std::io::Error> = async {
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&tmp_path)
                .await?;
            let mut written = 0usize;
            if !initial_body.is_empty() {
                let take = initial_body.len().min(content_len);
                f.write_all(&initial_body[..take]).await?;
                written += take;
            }
            let mut buf = vec![0u8; 65536];
            while written < content_len {
                let take = buf.len().min(content_len - written);
                let n = stream.read(&mut buf[..take]).await?;
                if n == 0 {
                    break;
                }
                f.write_all(&buf[..n]).await?;
                written += n;
            }
            f.flush().await?;
            Ok(written)
        }
        .await;
        match write_res {
            Err(e) => {
                let _ = fs::remove_file(&tmp_path).await;
                let (code, reason) = if e.raw_os_error() == Some(libc::ENOSPC) {
                    (507, "Insufficient Storage")
                } else {
                    (500, "Internal Server Error")
                };
                let _ = send_simple(stream, code, reason, "Upload write failed").await;
                return Ok(());
            }
            Ok(written) if written != content_len => {
                let _ = fs::remove_file(&tmp_path).await;
                let _ = send_simple(stream, 400, "Bad Request", "Incomplete upload").await;
                return Ok(());
            }
            Ok(_) => {}
        }
        if let Err(e) = fs::rename(&tmp_path, &path).await {
            let _ = fs::remove_file(&tmp_path).await;
            let (code, reason) = if e.raw_os_error() == Some(libc::ENOSPC) {
                (507, "Insufficient Storage")
            } else {
                (500, "Internal Server Error")
            };
            let _ = send_simple(stream, code, reason, "Upload commit failed").await;
            return Ok(());
        }
        send_simple(stream, 201, "Created", "").await?;
        Ok(())
    }

    async fn handle_mkcol(&self, stream: &mut TcpStream, req_path: &str) -> Result<()> {
        let (path, readonly, is_root) = match self.resolve_path(req_path) {
            Ok(ResolvedPath::Host {
                path,
                readonly,
                is_root,
            }) => (path, readonly, is_root),
            _ => {
                send_simple(stream, 403, "Forbidden", "Denied").await?;
                return Ok(());
            }
        };
        if readonly || is_root {
            send_simple(stream, 403, "Forbidden", "Denied").await?;
            return Ok(());
        }
        if fs::create_dir(&path).await.is_ok() {
            send_simple(stream, 201, "Created", "").await?;
        } else {
            send_simple(stream, 405, "Method Not Allowed", "Exists").await?;
        }
        Ok(())
    }

    async fn handle_delete(&self, stream: &mut TcpStream, req_path: &str) -> Result<()> {
        let (path, readonly, is_root) = match self.resolve_path(req_path) {
            Ok(ResolvedPath::Host {
                path,
                readonly,
                is_root,
            }) => (path, readonly, is_root),
            _ => {
                send_simple(stream, 403, "Forbidden", "Denied").await?;
                return Ok(());
            }
        };
        if readonly || is_root {
            send_simple(stream, 403, "Forbidden", "Refusing to delete share root").await?;
            return Ok(());
        }
        match fs::symlink_metadata(&path).await {
            Ok(m) if m.file_type().is_symlink() => {
                send_simple(stream, 403, "Forbidden", "Symlinks denied").await?;
                return Ok(());
            }
            Ok(m) if m.is_dir() => fs::remove_dir_all(&path).await?,
            Ok(_) => fs::remove_file(&path).await?,
            Err(_) => {
                send_simple(stream, 404, "Not Found", "Missing").await?;
                return Ok(());
            }
        }
        send_simple(stream, 204, "No Content", "").await?;
        Ok(())
    }

    async fn handle_move(&self, stream: &mut TcpStream, src_req: &str, dest_hdr: &str) -> Result<()> {
        let dest_path_str = percent_decode(extract_url_path(dest_hdr));
        let (src, src_ro, src_root) = match self.resolve_path(src_req) {
            Ok(ResolvedPath::Host {
                path,
                readonly,
                is_root,
            }) => (path, readonly, is_root),
            _ => {
                send_simple(stream, 403, "Forbidden", "Denied").await?;
                return Ok(());
            }
        };
        let (dst, dst_ro, dst_root) = match self.resolve_path(&dest_path_str) {
            Ok(ResolvedPath::Host {
                path,
                readonly,
                is_root,
            }) => (path, readonly, is_root),
            _ => {
                send_simple(stream, 403, "Forbidden", "Denied").await?;
                return Ok(());
            }
        };
        if src_ro || dst_ro || src_root || dst_root {
            send_simple(stream, 403, "Forbidden", "Refusing to move share root").await?;
            return Ok(());
        }
        if src == dst {
            send_simple(stream, 204, "No Content", "").await?;
            return Ok(());
        }
        fs::rename(&src, &dst).await?;
        send_simple(stream, 201, "Created", "").await?;
        Ok(())
    }

    async fn handle_copy(&self, stream: &mut TcpStream, src_req: &str, dest_hdr: &str) -> Result<()> {
        let dest_path_str = percent_decode(extract_url_path(dest_hdr));
        let (src, src_root) = match self.resolve_path(src_req) {
            Ok(ResolvedPath::Host { path, is_root, .. }) => (path, is_root),
            _ => {
                send_simple(stream, 403, "Forbidden", "Denied").await?;
                return Ok(());
            }
        };
        let (dst, dst_ro, dst_root) = match self.resolve_path(&dest_path_str) {
            Ok(ResolvedPath::Host {
                path,
                readonly,
                is_root,
            }) => (path, readonly, is_root),
            _ => {
                send_simple(stream, 403, "Forbidden", "Denied").await?;
                return Ok(());
            }
        };
        if src_root || dst_root || dst_ro {
            send_simple(stream, 403, "Forbidden", "Denied").await?;
            return Ok(());
        }
        if src == dst {
            send_simple(stream, 403, "Forbidden", "Source and destination are identical").await?;
            return Ok(());
        }
        let seq = UPLOAD_SEQ.fetch_add(1, Ordering::Relaxed);
        let copy_res = tokio::task::spawn_blocking(move || -> Result<()> {
            use std::io::{copy, Write};
            use std::os::unix::fs::MetadataExt;
            let mut in_f = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&src)?;
            let in_meta = in_f.metadata()?;
            if !in_meta.is_file() {
                anyhow::bail!("source is not a regular file");
            }
            if let Ok(dst_meta) = std::fs::symlink_metadata(&dst) {
                if dst_meta.file_type().is_symlink() {
                    anyhow::bail!("destination is a symlink");
                }
                if dst_meta.dev() == in_meta.dev() && dst_meta.ino() == in_meta.ino() {
                    anyhow::bail!("source and destination refer to the same file");
                }
            }
            let parent = dst.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?;
            let tmp_dst = parent.join(format!(".bsm-copy-{}-{seq}", std::process::id()));
            let res: Result<()> = (|| {
                let mut out_f = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .custom_flags(libc::O_NOFOLLOW)
                    .open(&tmp_dst)?;
                copy(&mut in_f, &mut out_f)?;
                out_f.flush()?;
                Ok(())
            })();
            if let Err(e) = res {
                let _ = std::fs::remove_file(&tmp_dst);
                return Err(e);
            }
            if let Err(e) = std::fs::rename(&tmp_dst, &dst) {
                let _ = std::fs::remove_file(&tmp_dst);
                return Err(e.into());
            }
            Ok(())
        })
        .await?;
        match copy_res {
            Ok(()) => send_simple(stream, 201, "Created", "").await?,
            Err(_) => send_simple(stream, 403, "Forbidden", "Copy denied").await?,
        }
        Ok(())
    }
}

enum ResolvedPath {
    VirtualRoot,
    Host {
        path: PathBuf,
        readonly: bool,
        is_root: bool,
    },
}

fn is_allowed_host_header(host: &str) -> bool {
    if host.is_empty() {
        return false;
    }
    let name = if let Some(stripped) = host.strip_prefix('[') {
        stripped.split(']').next().unwrap_or("")
    } else {
        host.split(':').next().unwrap_or("")
    };
    matches!(
        name.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "10.0.2.2" | "::1"
    )
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

async fn read_http_head(
    stream: &mut TcpStream,
) -> Result<Option<(String, String, Vec<(String, String)>, Vec<u8>)>> {
    let mut buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 4096];
    let hdr_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > MAX_HEADER_BYTES {
            anyhow::bail!("header too large");
        }
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&tmp[..n]);
    };
    let head = std::str::from_utf8(&buf[..hdr_end])?;
    let mut lines = head.split("\r\n");
    let req_line = lines.next().unwrap_or_default();
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_ascii_uppercase();
    let path = parts.next().unwrap_or("/").to_string();
    let mut headers = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    let body = buf[hdr_end + 4..].to_vec();
    Ok(Some((method, path, headers, body)))
}

async fn send_simple(stream: &mut TcpStream, code: u16, reason: &str, body: &str) -> Result<()> {
    let resp = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(resp.as_bytes()).await?;
    Ok(())
}

fn parse_range(hdr: Option<&str>, total: u64) -> (u64, u64, bool) {
    if total == 0 {
        return (0, 0, false);
    }
    let Some(h) = hdr.and_then(|s| s.strip_prefix("bytes=")) else {
        return (0, total - 1, false);
    };
    let Some((a, b)) = h.split_once('-') else {
        return (0, total - 1, false);
    };
    if a.is_empty() {
        // Suffix byte range: `bytes=-N`
        let suffix: u64 = b.parse().unwrap_or(0).min(total);
        if suffix == 0 {
            return (0, total - 1, false);
        }
        return (total - suffix, total - 1, true);
    }
    let start: u64 = a.parse().unwrap_or(0).min(total - 1);
    let end: u64 = if b.is_empty() {
        total - 1
    } else {
        b.parse().unwrap_or(total - 1).min(total - 1)
    };
    if end < start {
        (0, total - 1, false)
    } else {
        (start, end, true)
    }
}

fn extract_url_path(dest: &str) -> &str {
    if let Some(after_scheme) = dest
        .strip_prefix("http://")
        .or_else(|| dest.strip_prefix("https://"))
    {
        match after_scheme.find('/') {
            Some(idx) => &after_scheme[idx..],
            None => "/",
        }
    } else {
        dest
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn prop_dir_xml(href: &str, name: &str, mtime: DateTime<Utc>) -> String {
    let dt = mtime.format("%a, %d %b %Y %H:%M:%S GMT");
    format!(
        "<D:response><D:href>{}</D:href><D:propstat><D:prop>\
         <D:displayname>{}</D:displayname><D:resourcetype><D:collection/></D:resourcetype>\
         <D:getlastmodified>{dt}</D:getlastmodified></D:prop>\
         <D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>",
        xml_escape(href),
        xml_escape(name)
    )
}

fn prop_file_xml(href: &str, name: &str, size: u64, mtime: DateTime<Utc>) -> String {
    let dt = mtime.format("%a, %d %b %Y %H:%M:%S GMT");
    format!(
        "<D:response><D:href>{}</D:href><D:propstat><D:prop>\
         <D:displayname>{}</D:displayname><D:resourcetype/>\
         <D:getcontentlength>{size}</D:getcontentlength>\
         <D:getlastmodified>{dt}</D:getlastmodified></D:prop>\
         <D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>",
        xml_escape(href),
        xml_escape(name)
    )
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_encode_seg(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn raw_http(port: u16, req: &[u8]) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s.write_all(req).await.unwrap();
        let mut resp = Vec::new();
        s.read_to_end(&mut resp).await.unwrap();
        String::from_utf8_lossy(&resp).to_string()
    }

    #[tokio::test]
    async fn webdav_put_propfind_get_move_delete_and_security_guards() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("docs");
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(root.join(".DS_Store"), "litter").unwrap();

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.join("pwned.txt"), root.join("dangling.txt"))
                .unwrap();
        }

        let token = "secret-token-123".to_string();
        let auth = format!("Basic {}", base64_encode(format!("bsm:{token}").as_bytes()));

        let (tx, rx) = watch::channel(false);
        let (port, handle) = WebDavServer::start(
            0,
            vec![SharedFolderEntry {
                alias: "Documents".into(),
                host_path: root.clone(),
                readonly: false,
                disabled: false,
            }],
            Some(token),
            rx,
        )
        .await
        .unwrap();

        // Bad Host header rejected (DNS rebinding guard)
        let bad_host = raw_http(port, b"OPTIONS / HTTP/1.1\r\nHost: evil.example\r\n\r\n").await;
        assert!(bad_host.starts_with("HTTP/1.1 403"));

        // Missing auth rejected
        let unauth = raw_http(port, b"OPTIONS / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
        assert!(unauth.starts_with("HTTP/1.1 401"));

        let opt = raw_http(
            port,
            format!("OPTIONS / HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\n\r\n")
                .as_bytes(),
        )
        .await;
        assert!(opt.contains("DAV: 1, 2"));

        let put = raw_http(
            port,
            format!("PUT /Documents/hello.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nContent-Length: 5\r\n\r\nhello")
                .as_bytes(),
        )
        .await;
        assert!(put.starts_with("HTTP/1.1 201"));

        // Suffix range `bytes=-3` returns `llo`
        let rng = raw_http(
            port,
            format!("GET /Documents/hello.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nRange: bytes=-3\r\n\r\n")
                .as_bytes(),
        )
        .await;
        assert!(rng.starts_with("HTTP/1.1 206") && rng.ends_with("llo"));

        // Dangling symlink escape via COPY is blocked!
        let copy_esc = raw_http(
            port,
            format!("COPY /Documents/hello.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nDestination: http://127.0.0.1/Documents/dangling.txt\r\n\r\n")
                .as_bytes(),
        )
        .await;
        assert!(copy_esc.starts_with("HTTP/1.1 403"));
        assert!(!outside.join("pwned.txt").exists());

        // Deleting or moving share root is blocked!
        let del_root = raw_http(
            port,
            format!("DELETE /Documents HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\n\r\n")
                .as_bytes(),
        )
        .await;
        assert!(del_root.starts_with("HTTP/1.1 403"));
        assert!(root.is_dir());

        let mv_root = raw_http(
            port,
            format!("MOVE /Documents HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nDestination: http://127.0.0.1/Documents/renamed\r\n\r\n")
                .as_bytes(),
        )
        .await;
        assert!(mv_root.starts_with("HTTP/1.1 403"));

        let pf = raw_http(
            port,
            format!("PROPFIND /Documents/ HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nDepth: 1\r\n\r\n")
                .as_bytes(),
        )
        .await;
        assert!(pf.contains("hello.txt"));
        assert!(!pf.contains(".DS_Store"));
        assert!(!pf.contains("dangling.txt"));

        let trav = raw_http(
            port,
            format!("GET /Documents/%2e%2e/etc/passwd HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\n\r\n")
                .as_bytes(),
        )
        .await;
        assert!(trav.starts_with("HTTP/1.1 403"));

        let mv = raw_http(
            port,
            format!("MOVE /Documents/hello.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nDestination: http://127.0.0.1/Documents/Hello.txt\r\n\r\n")
                .as_bytes(),
        )
        .await;
        assert!(mv.starts_with("HTTP/1.1 201"));
        assert!(root.join("Hello.txt").is_file());

        let del = raw_http(
            port,
            format!("DELETE /Documents/Hello.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\n\r\n")
                .as_bytes(),
        )
        .await;
        assert!(del.starts_with("HTTP/1.1 204"));
        assert!(!root.join("Hello.txt").exists());

        let _ = tx.send(true);
        let _ = handle.await;
    }

    #[tokio::test]
    async fn webdav_truncated_put_does_not_overwrite_existing_file() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("docs");
        std::fs::create_dir_all(&root).unwrap();
        let target = root.join("important.txt");
        std::fs::write(&target, "original-intact-content").unwrap();

        let token = "tok-put".to_string();
        let auth = format!("Basic {}", base64_encode(format!("bsm:{token}").as_bytes()));
        let (tx, rx) = watch::channel(false);
        let (port, handle) = WebDavServer::start(
            0,
            vec![SharedFolderEntry {
                alias: "Documents".into(),
                host_path: root.clone(),
                readonly: false,
                disabled: false,
            }],
            Some(token),
            rx,
        )
        .await
        .unwrap();

        // Send a PUT declaring Content-Length: 100 but only transmit 7 bytes then half-close.
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let req = format!(
            "PUT /Documents/important.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nContent-Length: 100\r\n\r\npartial"
        );
        s.write_all(req.as_bytes()).await.unwrap();
        s.shutdown().await.unwrap();
        let mut resp = Vec::new();
        let _ = s.read_to_end(&mut resp).await;
        let resp_str = String::from_utf8_lossy(&resp);
        assert!(resp_str.starts_with("HTTP/1.1 400"), "expected 400, got: {resp_str}");

        // Original file MUST remain completely untouched and no temp upload files left behind.
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "original-intact-content");
        let leftovers: Vec<_> = std::fs::read_dir(&root)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with(".bsm-upload-"))
            .collect();
        assert!(leftovers.is_empty(), "temp upload file leaked: {leftovers:?}");

        // PUT without Content-Length must return 411 and never truncate existing file.
        let no_cl = raw_http(
            port,
            format!(
                "PUT /Documents/important.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\n\r\n"
            )
            .as_bytes(),
        )
        .await;
        assert!(no_cl.starts_with("HTTP/1.1 411"), "expected 411, got: {no_cl}");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "original-intact-content");

        // Chunked PUT must return 501 and never truncate existing file.
        let chunked = raw_http(
            port,
            format!(
                "PUT /Documents/important.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
            )
            .as_bytes(),
        )
        .await;
        assert!(chunked.starts_with("HTTP/1.1 501"), "expected 501, got: {chunked}");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "original-intact-content");

        let _ = tx.send(true);
        let _ = handle.await;
    }

    #[tokio::test]
    async fn webdav_copy_same_source_and_dest_or_hardlink_is_rejected_without_truncation() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("docs");
        std::fs::create_dir_all(&root).unwrap();
        let src = root.join("keep.txt");
        let hard = root.join("keep-hardlink.txt");
        std::fs::write(&src, "do-not-zero-me").unwrap();
        std::fs::hard_link(&src, &hard).unwrap();

        let token = "tok-copy".to_string();
        let auth = format!("Basic {}", base64_encode(format!("bsm:{token}").as_bytes()));
        let (tx, rx) = watch::channel(false);
        let (port, handle) = WebDavServer::start(
            0,
            vec![SharedFolderEntry {
                alias: "Documents".into(),
                host_path: root.clone(),
                readonly: false,
                disabled: false,
            }],
            Some(token),
            rx,
        )
        .await
        .unwrap();

        // Exact same path COPY must return 403 and preserve content.
        let same = raw_http(
            port,
            format!(
                "COPY /Documents/keep.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nDestination: http://127.0.0.1/Documents/keep.txt\r\n\r\n"
            )
            .as_bytes(),
        )
        .await;
        assert!(same.starts_with("HTTP/1.1 403"), "expected 403, got: {same}");
        assert_eq!(std::fs::read_to_string(&src).unwrap(), "do-not-zero-me");

        // Hardlink COPY to same inode must also return 403 and preserve content.
        let hl = raw_http(
            port,
            format!(
                "COPY /Documents/keep.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nDestination: http://127.0.0.1/Documents/keep-hardlink.txt\r\n\r\n"
            )
            .as_bytes(),
        )
        .await;
        assert!(hl.starts_with("HTTP/1.1 403"), "expected 403, got: {hl}");
        assert_eq!(std::fs::read_to_string(&src).unwrap(), "do-not-zero-me");

        // Distinct destination COPY still works atomically.
        let ok_copy = raw_http(
            port,
            format!(
                "COPY /Documents/keep.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nDestination: http://127.0.0.1/Documents/copy.txt\r\n\r\n"
            )
            .as_bytes(),
        )
        .await;
        assert!(ok_copy.starts_with("HTTP/1.1 201"), "expected 201, got: {ok_copy}");
        assert_eq!(std::fs::read_to_string(root.join("copy.txt")).unwrap(), "do-not-zero-me");

        let _ = tx.send(true);
        let _ = handle.await;
    }

    #[tokio::test]
    async fn webdav_disabled_share_is_hidden_and_inaccessible() {
        let tmp = tempfile::tempdir().unwrap();
        let active_dir = tmp.path().join("active");
        let disabled_dir = tmp.path().join("disabled");
        std::fs::create_dir_all(&active_dir).unwrap();
        std::fs::create_dir_all(&disabled_dir).unwrap();
        std::fs::write(disabled_dir.join("secret.txt"), "hidden").unwrap();

        let token = "tok-dis".to_string();
        let auth = format!("Basic {}", base64_encode(format!("bsm:{token}").as_bytes()));
        let (tx, rx) = watch::channel(false);
        let (port, handle) = WebDavServer::start(
            0,
            vec![
                SharedFolderEntry {
                    alias: "Active".into(),
                    host_path: active_dir,
                    readonly: false,
                    disabled: false,
                },
                SharedFolderEntry {
                    alias: "DisabledShare".into(),
                    host_path: disabled_dir,
                    readonly: false,
                    disabled: true,
                },
            ],
            Some(token),
            rx,
        )
        .await
        .unwrap();

        let pf = raw_http(
            port,
            format!("PROPFIND / HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nDepth: 1\r\n\r\n")
                .as_bytes(),
        )
        .await;
        assert!(pf.contains("/Active/"));
        assert!(!pf.contains("DisabledShare"));

        let get_dis = raw_http(
            port,
            format!("GET /DisabledShare/secret.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\n\r\n")
                .as_bytes(),
        )
        .await;
        assert!(get_dis.starts_with("HTTP/1.1 404"), "expected 404, got: {get_dis}");

        let _ = tx.send(true);
        let _ = handle.await;
    }
}
