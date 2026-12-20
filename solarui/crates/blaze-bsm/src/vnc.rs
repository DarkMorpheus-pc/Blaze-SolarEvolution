//! Pure-Rust RFB 3.8 (VNC) client targeting QEMU's localhost framebuffer server,
//! plus PPM P6 screendump reader for Recovery verdict detection and fallback capture.

use anyhow::{bail, Context, Result};
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;

/// Live BGRX framebuffer updated atomically from QEMU RFB rectangles.
#[derive(Debug, Clone, Default)]
pub struct Framebuffer {
    pub width: u32,
    pub height: u32,
    /// Tightly packed little-endian `B, G, R, X` pixels (`width * height * 4` bytes).
    pub bgrx: Vec<u8>,
    pub seq: u64,
    pub dirty: Option<(u32, u32, u32, u32)>,
}

impl Framebuffer {
    pub fn mark_dirty(&mut self, x: u32, y: u32, w: u32, h: u32) {
        if w == 0 || h == 0 {
            return;
        }
        let x1 = x.saturating_add(w);
        let y1 = y.saturating_add(h);
        self.dirty = Some(match self.dirty {
            None => (x, y, x1, y1),
            Some((ox0, oy0, ox1, oy1)) => (ox0.min(x), oy0.min(y), ox1.max(x1), oy1.max(y1)),
        });
    }

    pub fn take_dirty(&mut self) -> Option<(u32, u32, u32, u32)> {
        self.dirty.take()
    }

    /// Crops a window rectangle `[x, y, w, h]` into tightly packed premultiplied BGRA (`A=255`).
    pub fn crop_bgra(&self, x: i32, y: i32, w: i32, h: i32) -> Option<Vec<u8>> {
        if w <= 0 || h <= 0 || w > 8192 || h > 8192 || self.width == 0 || self.height == 0 {
            return None;
        }
        let uw = w as usize;
        let uh = h as usize;
        let total = uw.checked_mul(uh)?.checked_mul(4)?;
        let fw = self.width as i32;
        let fh = self.height as i32;
        let mut out = vec![0u8; total];
        for row in 0..h {
            let sy = y + row;
            if sy < 0 || sy >= fh {
                continue;
            }
            for col in 0..w {
                let sx = x + col;
                if sx < 0 || sx >= fw {
                    continue;
                }
                let src = ((sy as usize) * (self.width as usize) + (sx as usize)) * 4;
                let dst = ((row as usize) * uw + (col as usize)) * 4;
                if src + 4 <= self.bgrx.len() {
                    out[dst] = self.bgrx[src];
                    out[dst + 1] = self.bgrx[src + 1];
                    out[dst + 2] = self.bgrx[src + 2];
                    out[dst + 3] = 255;
                }
            }
        }
        Some(out)
    }
}

pub struct VncClient {
    stream: TcpStream,
    pub width: u32,
    pub height: u32,
}

impl VncClient {
    /// Connects to `127.0.0.1:<port>` and performs the RFB 3.8 handshake requesting
    /// 32bpp little-endian BGRX pixels with `Raw` + `DesktopSize` encodings.
    pub fn connect_localhost(port: u16, timeout: Duration) -> Result<Self> {
        let addr: SocketAddr = format!("127.0.0.1:{port}").parse()?;
        let stream = TcpStream::connect_timeout(&addr, timeout)
            .with_context(|| format!("failed to connect to QEMU VNC on {addr}"))?;
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

        let mut client = Self {
            stream,
            width: 0,
            height: 0,
        };
        client.handshake()?;
        Ok(client)
    }

    fn handshake(&mut self) -> Result<()> {
        let mut banner = [0u8; 12];
        self.stream.read_exact(&mut banner)?;
        if !banner.starts_with(b"RFB ") {
            bail!("not an RFB server");
        }
        self.stream.write_all(b"RFB 003.008\n")?;

        // Security types list (localhost-only server uses None = 1).
        let mut n_types = [0u8; 1];
        self.stream.read_exact(&mut n_types)?;
        if n_types[0] == 0 {
            bail!("RFB server offered zero security types");
        }
        let mut types = vec![0u8; n_types[0] as usize];
        self.stream.read_exact(&mut types)?;
        if !types.contains(&1) {
            bail!("RFB server does not support SecurityType None on localhost");
        }
        self.stream.write_all(&[1u8])?;

        let mut sec_res = [0u8; 4];
        self.stream.read_exact(&mut sec_res)?;
        if u32::from_be_bytes(sec_res) != 0 {
            bail!("RFB security handshake failed");
        }

        // ClientInit: shared = 1
        self.stream.write_all(&[1u8])?;

        // ServerInit: w(2) h(2) pixel_format(16) name_len(4)
        let mut init = [0u8; 24];
        self.stream.read_exact(&mut init)?;
        let w = u16::from_be_bytes([init[0], init[1]]) as u32;
        let h = u16::from_be_bytes([init[2], init[3]]) as u32;
        let name_len = u32::from_be_bytes([init[20], init[21], init[22], init[23]]) as usize;
        if name_len > 4096 {
            bail!("RFB desktop name too long ({name_len})");
        }
        if name_len > 0 {
            let mut name = vec![0u8; name_len];
            self.stream.read_exact(&mut name)?;
        }
        if w == 0 || h == 0 || w > 8192 || h > 8192 {
            bail!("invalid RFB screen size {w}x{h}");
        }
        self.width = w;
        self.height = h;

        // SetPixelFormat: 32bpp, depth 24, little-endian, true color, R<<16 G<<8 B<<0 (BGRX)
        let set_fmt: [u8; 20] = [
            0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0,
        ];
        self.stream.write_all(&set_fmt)?;

        // SetEncodings: Raw (0) + DesktopSize (-223 = 0xFFFFFF21)
        let set_enc: [u8; 12] = [2, 0, 0, 2, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0x21];
        self.stream.write_all(&set_enc)?;
        self.stream.flush()?;
        Ok(())
    }

    pub fn request_update(&mut self, incremental: bool) -> Result<()> {
        let w = self.width as u16;
        let h = self.height as u16;
        let req: [u8; 10] = [
            3,
            if incremental { 1 } else { 0 },
            0,
            0,
            0,
            0,
            (w >> 8) as u8,
            w as u8,
            (h >> 8) as u8,
            h as u8,
        ];
        self.stream.write_all(&req)?;
        self.stream.flush()?;
        Ok(())
    }

    /// Reads one RFB server message and updates `fb`. Returns `Ok(true)` if pixels changed.
    pub fn read_message(&mut self, fb: &mut Framebuffer) -> Result<bool> {
        let mut msg_type = [0u8; 1];
        match self.stream.read_exact(&mut msg_type) {
            Ok(()) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                return Ok(false);
            }
            Err(e) => return Err(e.into()),
        }

        match msg_type[0] {
            0 => {
                // FramebufferUpdate
                let mut hdr = [0u8; 3];
                self.stream.read_exact(&mut hdr)?;
                let rects = u16::from_be_bytes([hdr[1], hdr[2]]) as usize;
                let mut updated = false;
                for _ in 0..rects {
                    let mut rh = [0u8; 12];
                    self.stream.read_exact(&mut rh)?;
                    let rx = u16::from_be_bytes([rh[0], rh[1]]) as u32;
                    let ry = u16::from_be_bytes([rh[2], rh[3]]) as u32;
                    let rw = u16::from_be_bytes([rh[4], rh[5]]) as u32;
                    let rht = u16::from_be_bytes([rh[6], rh[7]]) as u32;
                    let enc = i32::from_be_bytes([rh[8], rh[9], rh[10], rh[11]]);
                    if enc == 0 {
                        if rw == 0
                            || rht == 0
                            || rx.saturating_add(rw) > self.width
                            || ry.saturating_add(rht) > self.height
                        {
                            bail!("RFB raw rect out of bounds: ({rx},{ry},{rw},{rht})");
                        }
                        let stride = (rw as usize) * 4;
                        let mut rect_buf = vec![0u8; stride * (rht as usize)];
                        self.stream.read_exact(&mut rect_buf)?;
                        if fb.width != self.width || fb.height != self.height {
                            fb.width = self.width;
                            fb.height = self.height;
                            fb.bgrx = vec![0u8; (self.width as usize) * (self.height as usize) * 4];
                        }
                        for row in 0..(rht as usize) {
                            let dst_off =
                                ((ry as usize + row) * (self.width as usize) + (rx as usize)) * 4;
                            let src_off = row * stride;
                            fb.bgrx[dst_off..dst_off + stride]
                                .copy_from_slice(&rect_buf[src_off..src_off + stride]);
                        }
                        fb.mark_dirty(rx, ry, rw, rht);
                        updated = true;
                    } else if enc == -223 {
                        if rw == 0 || rht == 0 || rw > 8192 || rht > 8192 {
                            bail!("invalid DesktopSize {rw}x{rht}");
                        }
                        self.width = rw;
                        self.height = rht;
                        fb.width = rw;
                        fb.height = rht;
                        fb.bgrx = vec![0u8; (rw as usize) * (rht as usize) * 4];
                        fb.mark_dirty(0, 0, rw, rht);
                        updated = true;
                    } else {
                        bail!("unexpected RFB encoding: {enc}");
                    }
                }
                if updated {
                    fb.seq = fb.seq.wrapping_add(1);
                }
                self.request_update(true)?;
                Ok(updated)
            }
            1 => {
                // SetColourMapEntries (unused in true-color mode)
                let mut hdr = [0u8; 5];
                self.stream.read_exact(&mut hdr)?;
                let count = u16::from_be_bytes([hdr[3], hdr[4]]) as usize;
                skip_bytes(&mut self.stream, count * 6)?;
                Ok(false)
            }
            2 => Ok(false), // Bell
            3 => {
                // ServerCutText — skip safely in bounded chunks (never allocate attacker-controlled size).
                let mut hdr = [0u8; 7];
                self.stream.read_exact(&mut hdr)?;
                let len = u32::from_be_bytes([hdr[3], hdr[4], hdr[5], hdr[6]]) as usize;
                skip_bytes(&mut self.stream, len)?;
                Ok(false)
            }
            other => bail!("unsupported RFB server message type: {other}"),
        }
    }
}

fn skip_bytes<R: Read>(r: &mut R, mut remaining: usize) -> Result<()> {
    let mut scratch = [0u8; 4096];
    while remaining > 0 {
        let take = remaining.min(scratch.len());
        r.read_exact(&mut scratch[..take])?;
        remaining -= take;
    }
    Ok(())
}

/// Reads a binary PPM (`P6`) image produced by QEMU `screendump`.
pub fn read_ppm_p6(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let mut f = BufReader::new(File::open(path)?);
    let mut tokens = Vec::new();
    let mut cur = Vec::new();
    let mut byte = [0u8; 1];

    while tokens.len() < 4 {
        f.read_exact(&mut byte)?;
        let b = byte[0];
        if b == b'#' && cur.is_empty() {
            loop {
                f.read_exact(&mut byte)?;
                if byte[0] == b'\n' {
                    break;
                }
            }
            continue;
        }
        if b.is_ascii_whitespace() {
            if !cur.is_empty() {
                tokens.push(String::from_utf8(std::mem::take(&mut cur))?);
            }
        } else {
            cur.push(b);
        }
    }

    if tokens[0] != "P6" {
        bail!("unsupported PPM magic: {}", tokens[0]);
    }
    let w: u32 = tokens[1].parse()?;
    let h: u32 = tokens[2].parse()?;
    let max_val: u32 = tokens[3].parse()?;
    if max_val != 255 || w == 0 || h == 0 || w > 8192 || h > 8192 {
        bail!("invalid PPM header: {w}x{h} max={max_val}");
    }
    let mut rgb = vec![0u8; (w as usize) * (h as usize) * 3];
    f.read_exact(&mut rgb)?;
    Ok((w, h, rgb))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn vnc_handshake_raw_rect_and_desktop_resize() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.write_all(b"RFB 003.008\n").unwrap();
            let mut buf = [0u8; 32];
            s.read_exact(&mut buf[..12]).unwrap();
            s.write_all(&[1, 1]).unwrap(); // 1 security type: None
            s.read_exact(&mut buf[..1]).unwrap();
            s.write_all(&0u32.to_be_bytes()).unwrap();
            s.read_exact(&mut buf[..1]).unwrap(); // shared
            let mut init = [0u8; 24];
            init[0..2].copy_from_slice(&4u16.to_be_bytes());
            init[2..4].copy_from_slice(&4u16.to_be_bytes());
            init[20..24].copy_from_slice(&3u32.to_be_bytes());
            s.write_all(&init).unwrap();
            s.write_all(b"BSM").unwrap();
            s.read_exact(&mut buf[..20]).unwrap(); // SetPixelFormat
            s.read_exact(&mut buf[..12]).unwrap(); // SetEncodings
            s.read_exact(&mut buf[..10]).unwrap(); // UpdateRequest

            // Send 1 raw 2x2 rect at (1, 1) filled with blue (B=255, G=0, R=0, X=0).
            let mut upd = vec![0u8, 0, 0, 1];
            upd.extend_from_slice(&1u16.to_be_bytes());
            upd.extend_from_slice(&1u16.to_be_bytes());
            upd.extend_from_slice(&2u16.to_be_bytes());
            upd.extend_from_slice(&2u16.to_be_bytes());
            upd.extend_from_slice(&0i32.to_be_bytes());
            for _ in 0..4 {
                upd.extend_from_slice(&[255, 0, 0, 0]);
            }
            s.write_all(&upd).unwrap();
            s.read_exact(&mut buf[..10]).unwrap(); // incremental request

            // Send DesktopSize resize to 8x6.
            let mut rsz = vec![0u8, 0, 0, 1];
            rsz.extend_from_slice(&0u16.to_be_bytes());
            rsz.extend_from_slice(&0u16.to_be_bytes());
            rsz.extend_from_slice(&8u16.to_be_bytes());
            rsz.extend_from_slice(&6u16.to_be_bytes());
            rsz.extend_from_slice(&(-223i32).to_be_bytes());
            s.write_all(&rsz).unwrap();
        });

        let mut client = VncClient::connect_localhost(port, Duration::from_secs(2)).unwrap();
        assert_eq!((client.width, client.height), (4, 4));
        client.request_update(false).unwrap();
        let mut fb = Framebuffer::default();
        assert!(client.read_message(&mut fb).unwrap());
        let crop = fb.crop_bgra(1, 1, 2, 2).unwrap();
        assert_eq!(&crop[0..4], &[255, 0, 0, 255]);
        assert!(client.read_message(&mut fb).unwrap());
        assert_eq!((fb.width, fb.height), (8, 6));
        server.join().unwrap();
    }

    #[test]
    fn ppm_p6_reader_parses_header_and_comments() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("shot.ppm");
        let mut data = b"P6\n# test comment\n2 1\n255\n".to_vec();
        data.extend_from_slice(&[10, 20, 30, 40, 50, 60]);
        std::fs::write(&p, data).unwrap();
        let (w, h, rgb) = read_ppm_p6(&p).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(rgb, vec![10, 20, 30, 40, 50, 60]);
    }
}
