// ==============================================================================
// BlazeAI Hybrid Chrome DevTools Protocol (CDP) Browser Controller
// - Zero external crate dependencies: pure-Rust RFC 6455 WebSocket + SHA-1 over 127.0.0.1
// - Smart Hybrid Connection (127.0.0.1:9222):
//     1) Attaches directly if an existing Chrome debugging session is listening on port 9222
//     2) Otherwise launches Google Chrome with an isolated, persistent BlazeAI profile
//        (`~/.local/share/solarui/blazeai/chrome-profile`) so main Chrome passwords/cookies stay safe
// - Actions: open (`ac`), inspect DOM & console errors (`incele`), click (`tikla`),
//   type (`yaz`), JS eval (`js`), live screenshot (`ekran`), list tabs (`sekmeler`)
// - Strict Guardrails: loopback-only, http/https navigation only, automatic pause & handoff
//   to user on login/payment/CAPTCHA/anti-bot pages (NEVER bypasses CAPTCHAs or submits payments)
// ==============================================================================

use crate::blazeai::LocalMemoryStore;
use crate::voice_pipeline::{base64_encode, VisionAttachment};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub const CDP_DEFAULT_PORT: u16 = 9222;
static CDP_MSG_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
pub struct BrowserActionOutcome {
    pub summary: String,
    pub screenshot: Option<VisionAttachment>,
    pub paused_for_user: bool,
}

#[derive(Debug, Clone)]
pub struct CdpTabTarget {
    pub id: String,
    pub title: String,
    pub url: String,
    pub ws_debugger_url: String,
}

pub fn blazeai_chrome_profile_dir() -> PathBuf {
    LocalMemoryStore::default_data_dir().join("chrome-profile")
}

pub fn find_chrome_binary() -> Option<&'static str> {
    for bin in [
        "/usr/bin/google-chrome",
        "/usr/bin/google-chrome-stable",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/usr/bin/brave-browser",
    ] {
        if std::path::Path::new(bin).is_file() {
            return Some(bin);
        }
    }
    None
}

/// Checks if a page URL or DOM snippet indicates login, payment, or a CAPTCHA/anti-bot gate
/// where the browser agent MUST pause and let the user act directly in Chrome.
pub fn detect_sensitive_or_captcha_page(url: &str, dom_text: &str) -> Option<&'static str> {
    let u = url.to_ascii_lowercase();
    let d = dom_text.to_ascii_lowercase();
    if u.contains("checkout")
        || u.contains("payment")
        || u.contains("stripe.com")
        || u.contains("paypal.com")
        || u.contains("iyzico")
        || u.contains("paytr")
        || d.contains("kredi kart")
        || d.contains("card number")
        || d.contains("cvv")
    {
        return Some("Ödeme / kart bilgisi sayfası tespit edildi; güvenlik gereği işlemi tarayıcıda kendin tamamla.");
    }
    if d.contains("recaptcha")
        || d.contains("hcaptcha")
        || d.contains("cf-turnstile")
        || d.contains("verify you are human")
        || d.contains("insan olduğunuzu doğrulayın")
        || d.contains("robot olmadığınızı")
        || d.contains("just a moment")
    {
        return Some("CAPTCHA / insan doğrulaması tespit edildi; lütfen Chrome penceresinden doğrulamayı kendin tamamla.");
    }
    if u.contains("accounts.google.com")
        || u.contains("/login")
        || u.contains("/signin")
        || u.contains("oauth/authorize")
    {
        return Some("Oturum açma sayfası tespit edildi; kimlik bilgilerini doğrudan Chrome penceresinden girip devam et.");
    }
    None
}

pub fn validate_browser_navigation_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Geçersiz tarayıcı adresi".to_string());
    }
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if trimmed.starts_with("localhost") || trimmed.starts_with("127.0.0.1") {
        format!("http://{}", trimmed)
    } else if !trimmed.contains("://") && trimmed.contains('.') {
        format!("https://{}", trimmed)
    } else {
        return Err("Yalnızca http:// ve https:// web adreslerine gidilebilir".to_string());
    };
    Ok(with_scheme)
}

fn cdp_http_get(port: u16, path: &str) -> Result<String, String> {
    let mut stream = TcpStream::connect_timeout(
        &format!("127.0.0.1:{}", port)
            .parse()
            .map_err(|_| "Geçersiz loopback adresi".to_string())?,
        Duration::from_millis(900),
    )
    .map_err(|e| format!("CDP bağlantısı kurulamadı (127.0.0.1:{}): {}", port, e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let req = format!(
        "GET {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
        path, port
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("CDP HTTP yazma hatası: {}", e))?;

    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw);
    let Some((_, body)) = text.split_once("\r\n\r\n") else {
        return Err("Geçersiz CDP HTTP yanıtı".to_string());
    };
    Ok(body.trim().to_string())
}

pub fn list_cdp_tabs(port: u16) -> Result<Vec<CdpTabTarget>, String> {
    let body = cdp_http_get(port, "/json/list")?;
    let val: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("CDP sekme listesi çözülemedi: {}", e))?;
    let Some(arr) = val.as_array() else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in arr {
        if item.get("type").and_then(|t| t.as_str()) != Some("page") {
            continue;
        }
        let ws = item
            .get("webSocketDebuggerUrl")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string();
        if ws.is_empty() {
            continue;
        }
        let url = item
            .get("url")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string();
        if url.starts_with("devtools://") || url.starts_with("chrome-extension://") {
            continue;
        }
        out.push(CdpTabTarget {
            id: item
                .get("id")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            title: item
                .get("title")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            url,
            ws_debugger_url: ws,
        });
    }
    Ok(out)
}

/// Ensures Chrome CDP is reachable on `127.0.0.1:port`.
/// Attaches to an already running debug Chrome first; otherwise launches an isolated persistent
/// BlazeAI Chrome profile (`~/.local/share/solarui/blazeai/chrome-profile`).
pub fn ensure_cdp_chrome_ready(port: u16) -> Result<Vec<CdpTabTarget>, String> {
    if let Ok(tabs) = list_cdp_tabs(port) {
        if !tabs.is_empty() {
            return Ok(tabs);
        }
    }

    let Some(chrome_bin) = find_chrome_binary() else {
        return Err(
            "Google Chrome veya Chromium bulunamadı (/usr/bin/google-chrome). FireHub veya dnf5 ile kurabilirsin."
                .to_string(),
        );
    };

    let profile_dir = blazeai_chrome_profile_dir();
    let _ = fs::create_dir_all(&profile_dir);
    let _ = fs::set_permissions(&profile_dir, fs::Permissions::from_mode(0o700));

    Command::new(chrome_bin)
        .args([
            &format!("--remote-debugging-port={}", port),
            "--remote-debugging-address=127.0.0.1",
            &format!("--user-data-dir={}", profile_dir.to_string_lossy()),
            "--no-first-run",
            "--no-default-browser-check",
            "--new-window",
            "about:blank",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Chrome hata ayıklama penceresi başlatılamadı: {}", e))?;

    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(250));
        if let Ok(tabs) = list_cdp_tabs(port) {
            if !tabs.is_empty() {
                return Ok(tabs);
            }
        }
    }
    Err(format!(
        "Chrome 127.0.0.1:{} hata ayıklama portunu 6 saniye içinde açmadı",
        port
    ))
}

// ==============================================================================
// Pure-Rust Loopback RFC 6455 WebSocket Client (Zero External Dependencies)
// ==============================================================================

pub struct LoopbackWsClient {
    stream: TcpStream,
}

impl LoopbackWsClient {
    pub fn connect(ws_url: &str) -> Result<Self, String> {
        let rest = ws_url
            .strip_prefix("ws://")
            .ok_or_else(|| "Yalnızca yerel ws:// CDP bağlantıları desteklenir".to_string())?;
        let (host_port, path) = match rest.split_once('/') {
            Some((hp, p)) => (hp, format!("/{}", p)),
            None => (rest, "/".to_string()),
        };
        if !(host_port.starts_with("127.0.0.1:") || host_port.starts_with("localhost:")) {
            return Err("Güvenlik sınırı: yalnızca 127.0.0.1 yerel CDP soketlerine bağlanılabilir".to_string());
        }
        let mut stream = TcpStream::connect_timeout(
            &host_port
                .replace("localhost:", "127.0.0.1:")
                .parse()
                .map_err(|_| "Geçersiz WebSocket adresi".to_string())?,
            Duration::from_secs(3),
        )
        .map_err(|e| format!("CDP WebSocket bağlantısı başarısız: {}", e))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(6)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

        let key_seed = format!(
            "blaze-{:010}",
            CDP_MSG_ID.fetch_add(1, Ordering::Relaxed)
        );
        let ws_key = base64_encode(key_seed.as_bytes());
        let expected_accept = compute_ws_accept_key(&ws_key);

        let handshake = format!(
            "GET {path} HTTP/1.1\r\n\
             Host: {host_port}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {ws_key}\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n"
        );
        stream
            .write_all(handshake.as_bytes())
            .map_err(|e| format!("WebSocket el sıkışma yazma hatası: {}", e))?;

        let mut hdr = Vec::new();
        let mut b = [0u8; 1];
        while hdr.len() < 8192 {
            stream
                .read_exact(&mut b)
                .map_err(|e| format!("WebSocket el sıkışma okuma hatası: {}", e))?;
            hdr.push(b[0]);
            if hdr.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        let hdr_text = String::from_utf8_lossy(&hdr);
        if !hdr_text.starts_with("HTTP/1.1 101") || !hdr_text.contains(&expected_accept) {
            return Err("CDP WebSocket el sıkışması reddedildi".to_string());
        }
        Ok(Self { stream })
    }

    pub fn send_text(&mut self, text: &str) -> Result<(), String> {
        let payload = text.as_bytes();
        let mut frame = Vec::with_capacity(payload.len() + 14);
        frame.push(0x81); // FIN + text frame
        let len = payload.len();
        if len <= 125 {
            frame.push(0x80 | (len as u8));
        } else if len <= 65535 {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(len as u64).to_be_bytes());
        }
        let mask: [u8; 4] = [0x42, 0x6c, 0x7a, 0x35];
        frame.extend_from_slice(&mask);
        for (i, byte) in payload.iter().enumerate() {
            frame.push(byte ^ mask[i % 4]);
        }
        self.stream
            .write_all(&frame)
            .map_err(|e| format!("WebSocket veri gönderme hatası: {}", e))
    }

    pub fn read_text_frame(&mut self) -> Result<String, String> {
        loop {
            let mut head = [0u8; 2];
            self.stream
                .read_exact(&mut head)
                .map_err(|e| format!("WebSocket okuma hatası: {}", e))?;
            let opcode = head[0] & 0x0F;
            let masked = (head[1] & 0x80) != 0;
            let mut len = (head[1] & 0x7F) as u64;
            if len == 126 {
                let mut ext = [0u8; 2];
                self.stream
                    .read_exact(&mut ext)
                    .map_err(|e| format!("WebSocket uzunluk okuma hatası: {}", e))?;
                len = u16::from_be_bytes(ext) as u64;
            } else if len == 127 {
                let mut ext = [0u8; 8];
                self.stream
                    .read_exact(&mut ext)
                    .map_err(|e| format!("WebSocket uzunluk okuma hatası: {}", e))?;
                len = u64::from_be_bytes(ext);
            }
            if len > 16 * 1024 * 1024 {
                return Err("CDP yanıtı 16 MB güvenlik sınırını aştı".to_string());
            }
            let mask_key = if masked {
                let mut mk = [0u8; 4];
                self.stream
                    .read_exact(&mut mk)
                    .map_err(|e| format!("WebSocket mask okuma hatası: {}", e))?;
                Some(mk)
            } else {
                None
            };
            let mut data = vec![0u8; len as usize];
            if len > 0 {
                self.stream
                    .read_exact(&mut data)
                    .map_err(|e| format!("WebSocket gövde okuma hatası: {}", e))?;
            }
            if let Some(mk) = mask_key {
                for (i, b) in data.iter_mut().enumerate() {
                    *b ^= mk[i % 4];
                }
            }
            match opcode {
                0x1 => return Ok(String::from_utf8_lossy(&data).to_string()),
                0x8 => return Err("CDP WebSocket bağlantısı kapatıldı".to_string()),
                0x9 => {
                    // Reply to Ping with masked Pong
                    let mut pong = vec![0x8A, 0x80, 0x00, 0x00, 0x00, 0x00];
                    let _ = self.stream.write_all(&mut pong);
                }
                _ => continue,
            }
        }
    }

    pub fn call_cdp(
        &mut self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let id = CDP_MSG_ID.fetch_add(1, Ordering::Relaxed);
        let msg = serde_json::json!({
            "id": id,
            "method": method,
            "params": params
        })
        .to_string();
        self.send_text(&msg)?;

        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            let txt = self.read_text_frame()?;
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) else {
                continue;
            };
            if val.get("id").and_then(|v| v.as_u64()) == Some(id) {
                if let Some(err) = val.get("error") {
                    let emsg = err
                        .get("message")
                        .and_then(|m| m.as_str())
                        .unwrap_or("CDP metod hatası");
                    return Err(format!("CDP hatası ({}): {}", method, emsg));
                }
                return Ok(val.get("result").cloned().unwrap_or(serde_json::Value::Null));
            }
        }
        Err(format!("CDP yanıt zaman aşımı ({})", method))
    }
}

/// Minimal FIPS 180-4 SHA-1 implementation solely for RFC 6455 `Sec-WebSocket-Accept`.
pub fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn compute_ws_accept_key(sec_ws_key: &str) -> String {
    let combined = format!("{}258EAFA5-E914-47DA-95CA-C5AB0DC85B11", sec_ws_key.trim());
    base64_encode(&sha1_digest(combined.as_bytes()))
}

// ==============================================================================
// High-Level Browser Actions for `/browser` and `[TARAYICI: action | arg]`
// ==============================================================================

pub fn execute_browser_cdp_action(action: &str, arg: &str) -> Result<BrowserActionOutcome, String> {
    let act = crate::brain_store::normalize_turkish(action.trim());
    let tabs = ensure_cdp_chrome_ready(CDP_DEFAULT_PORT)?;

    if matches!(act.as_str(), "sekmeler" | "tabs" | "list") {
        let mut lines = Vec::new();
        for (i, t) in tabs.iter().enumerate() {
            lines.push(format!("{}. {} ({})", i + 1, t.title, t.url));
        }
        return Ok(BrowserActionOutcome {
            summary: format!("Açık Chrome sekmeleri ({}):\n{}", tabs.len(), lines.join("\n")),
            screenshot: None,
            paused_for_user: false,
        });
    }

    let active_tab = tabs
        .iter()
        .find(|t| !t.url.starts_with("chrome://"))
        .or_else(|| tabs.first())
        .ok_or_else(|| "Chrome'da etkin sekme bulunamadı".to_string())?;
    let mut ws = LoopbackWsClient::connect(&active_tab.ws_debugger_url)?;
    let _ = ws.call_cdp("Page.enable", serde_json::json!({}));
    let _ = ws.call_cdp("Runtime.enable", serde_json::json!({}));

    match act.as_str() {
        "ac" | "open" | "git" | "navigate" => {
            let url = validate_browser_navigation_url(arg)?;
            ws.call_cdp("Page.navigate", serde_json::json!({ "url": url }))?;
            std::thread::sleep(Duration::from_millis(600));
            let load_deadline = Instant::now() + Duration::from_millis(4500);
            while Instant::now() < load_deadline {
                if let Ok(state) = eval_js_string(
                    &mut ws,
                    "document.readyState + '|' + (location.href || '')",
                ) {
                    if let Some((rs, href)) = state.split_once('|') {
                        if rs == "complete" && !href.is_empty() && href != "about:blank" {
                            break;
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(300));
            }
            std::thread::sleep(Duration::from_millis(350));
            inspect_active_page(&mut ws)
        }
        "incele" | "inspect" | "oku" | "konsol" => inspect_active_page(&mut ws),
        "ekran" | "screenshot" => {
            let inspect = inspect_active_page(&mut ws)?;
            let shot = ws.call_cdp(
                "Page.captureScreenshot",
                serde_json::json!({ "format": "jpeg", "quality": 78 }),
            )?;
            let b64 = shot
                .get("data")
                .and_then(|d| d.as_str())
                .unwrap_or("")
                .to_string();
            let att = if b64.is_empty() {
                None
            } else {
                Some(VisionAttachment {
                    mime_type: "image/jpeg".to_string(),
                    base64_data: b64,
                    width: 1280,
                    height: 720,
                })
            };
            Ok(BrowserActionOutcome {
                summary: format!("Tarayıcı ekran görüntüsü alındı.\n{}", inspect.summary),
                screenshot: att,
                paused_for_user: inspect.paused_for_user,
            })
        }
        "tikla" | "click" => {
            let cur = inspect_active_page(&mut ws)?;
            if cur.paused_for_user {
                return Ok(cur);
            }
            let target_json = serde_json::to_string(arg.trim()).unwrap_or_else(|_| "\"\"".into());
            let expr = format!(
                r#"(() => {{
                    const q = {target_json};
                    let el = null;
                    try {{ el = document.querySelector(q); }} catch(_) {{}}
                    if (!el) {{
                        const low = q.toLowerCase();
                        el = Array.from(document.querySelectorAll('a,button,[role=button],input[type=submit]'))
                            .find(n => (n.innerText || n.value || n.getAttribute('aria-label') || '').toLowerCase().includes(low));
                    }}
                    if (!el) return 'BULUNAMADI: ' + q;
                    el.scrollIntoView({{block:'center'}});
                    el.click();
                    return 'TIKLANDI: ' + (el.innerText || el.tagName).slice(0, 80);
                }})()"#
            );
            let eval_res = eval_js_string(&mut ws, &expr)?;
            std::thread::sleep(Duration::from_millis(650));
            let after = inspect_active_page(&mut ws)?;
            Ok(BrowserActionOutcome {
                summary: format!("{}\n{}", eval_res, after.summary),
                screenshot: None,
                paused_for_user: after.paused_for_user,
            })
        }
        "yaz" | "type" | "doldur" => {
            let cur = inspect_active_page(&mut ws)?;
            if cur.paused_for_user {
                return Ok(cur);
            }
            let Some((sel, val)) = arg.split_once('|') else {
                return Err("Kullanım: [TARAYICI: yaz | css_secici | metin]".to_string());
            };
            let sel_j = serde_json::to_string(sel.trim()).unwrap_or_else(|_| "\"\"".into());
            let val_j = serde_json::to_string(val.trim()).unwrap_or_else(|_| "\"\"".into());
            let expr = format!(
                r#"(() => {{
                    const el = document.querySelector({sel_j});
                    if (!el) return 'ALAN BULUNAMADI';
                    if ((el.type || '').toLowerCase() === 'password') return 'GUVENLIK: parola alanina otomatik yazilmaz';
                    el.focus();
                    el.value = {val_j};
                    el.dispatchEvent(new Event('input', {{bubbles:true}}));
                    el.dispatchEvent(new Event('change', {{bubbles:true}}));
                    return 'YAZILDI: ' + {sel_j};
                }})()"#
            );
            let eval_res = eval_js_string(&mut ws, &expr)?;
            Ok(BrowserActionOutcome {
                summary: eval_res,
                screenshot: None,
                paused_for_user: false,
            })
        }
        "js" | "eval" => {
            let cur = inspect_active_page(&mut ws)?;
            if cur.paused_for_user {
                return Ok(cur);
            }
            let val = eval_js_string(&mut ws, arg.trim())?;
            Ok(BrowserActionOutcome {
                summary: format!("JS sonucu: {}", val),
                screenshot: None,
                paused_for_user: false,
            })
        }
        other => Err(format!(
            "Bilinmeyen tarayıcı komutu '{}'. Kullanılabilir: ac, incele, ekran, tikla, yaz, js, sekmeler",
            other
        )),
    }
}

fn eval_js_string(ws: &mut LoopbackWsClient, expression: &str) -> Result<String, String> {
    let res = ws.call_cdp(
        "Runtime.evaluate",
        serde_json::json!({
            "expression": expression,
            "returnByValue": true,
            "awaitPromise": true
        }),
    )?;
    if let Some(exc) = res.get("exceptionDetails") {
        let txt = exc
            .get("text")
            .and_then(|t| t.as_str())
            .unwrap_or("JS istisnası");
        return Err(format!("Tarayıcı JS hatası: {}", txt));
    }
    let val = res
        .get("result")
        .and_then(|r| r.get("value"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    Ok(match val {
        serde_json::Value::String(s) => s,
        serde_json::Value::Null => "(null)".to_string(),
        other => other.to_string(),
    })
}

fn inspect_active_page(ws: &mut LoopbackWsClient) -> Result<BrowserActionOutcome, String> {
    // Install lightweight error ring buffer & read URL, title, visible text, controls, and errors
    let js = r#"(() => {
        if (!window.__blazeErrHooked) {
            window.__blazeErrs = [];
            window.addEventListener('error', e => window.__blazeErrs.push('ERR: ' + (e.message || e.error)));
            window.addEventListener('unhandledrejection', e => window.__blazeErrs.push('REJ: ' + e.reason));
            const origErr = console.error;
            console.error = function(...a) {
                try { window.__blazeErrs.push('console.error: ' + a.map(String).join(' ').slice(0,160)); } catch(_) {}
                return origErr.apply(console, a);
            };
            window.__blazeErrHooked = true;
        }
        const controls = Array.from(document.querySelectorAll('a,button,input,textarea,select'))
            .slice(0, 24)
            .map(el => {
                const tag = el.tagName.toLowerCase();
                const id = el.id ? '#' + el.id : '';
                const txt = (el.innerText || el.placeholder || el.getAttribute('aria-label') || el.name || '').trim().slice(0, 48);
                return tag + id + (txt ? ' ("' + txt + '")' : '');
            });
        return JSON.stringify({
            url: location.href,
            title: document.title,
            text: (document.body ? document.body.innerText : '').replace(/\s+/g, ' ').trim().slice(0, 2200),
            controls: controls,
            errors: (window.__blazeErrs || []).slice(-10)
        });
    })()"#;

    let raw = eval_js_string(ws, js)?;
    let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    let url = parsed.get("url").and_then(|v| v.as_str()).unwrap_or("");
    let title = parsed.get("title").and_then(|v| v.as_str()).unwrap_or("");
    let text = parsed.get("text").and_then(|v| v.as_str()).unwrap_or("");
    let controls: Vec<String> = parsed
        .get("controls")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let errors: Vec<String> = parsed
        .get("errors")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    let pause_reason = detect_sensitive_or_captcha_page(url, text);
    let mut summary = format!("URL: {}\nBaşlık: {}\n", url, title);
    if let Some(reason) = pause_reason {
        summary.push_str(&format!("DURAKLATILDI (Kullanıcı Onayı): {}\n", reason));
    }
    if !errors.is_empty() {
        summary.push_str(&format!("Konsol/Sayfa Hataları:\n- {}\n", errors.join("\n- ")));
    }
    if !controls.is_empty() {
        summary.push_str(&format!("Etkileşimli Öğeler: {}\n", controls.join(", ")));
    }
    if !text.is_empty() {
        summary.push_str(&format!("Sayfa Metni: {}", text));
    }

    Ok(BrowserActionOutcome {
        summary,
        screenshot: None,
        paused_for_user: pause_reason.is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn rfc6455_sha1_accept_key_url_validation_and_captcha_guards_work() {
        // RFC 6455 Section 1.3 canonical test vector
        assert_eq!(
            compute_ws_accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );

        assert_eq!(
            validate_browser_navigation_url("example.com").unwrap(),
            "https://example.com"
        );
        assert_eq!(
            validate_browser_navigation_url("localhost:5173").unwrap(),
            "http://localhost:5173"
        );
        assert!(validate_browser_navigation_url("file:///etc/passwd").is_err());
        assert!(validate_browser_navigation_url("chrome://settings/passwords").is_err());

        assert!(detect_sensitive_or_captcha_page("https://checkout.stripe.com/pay", "").is_some());
        assert!(detect_sensitive_or_captcha_page("https://site.com", "Verify you are human Cloudflare Turnstile").is_some());
        assert!(detect_sensitive_or_captcha_page("https://accounts.google.com/v3/signin", "").is_some());
        assert!(detect_sensitive_or_captcha_page("https://docs.rs/gtk4", "GTK4 documentation").is_none());
    }

    #[test]
    fn loopback_websocket_client_completes_handshake_and_cdp_json_rpc() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut req_buf = [0u8; 2048];
            let n = s.read(&mut req_buf).unwrap();
            let req = String::from_utf8_lossy(&req_buf[..n]);
            let key = req
                .lines()
                .find_map(|l| l.strip_prefix("Sec-WebSocket-Key:").map(|v| v.trim().to_string()))
                .unwrap();
            let accept = compute_ws_accept_key(&key);
            let resp = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                accept
            );
            s.write_all(resp.as_bytes()).unwrap();

            // Read 1 masked client text frame
            let mut h = [0u8; 2];
            s.read_exact(&mut h).unwrap();
            let mut plen = (h[1] & 0x7F) as usize;
            if plen == 126 {
                let mut e = [0u8; 2];
                s.read_exact(&mut e).unwrap();
                plen = u16::from_be_bytes(e) as usize;
            }
            let mut mask = [0u8; 4];
            s.read_exact(&mut mask).unwrap();
            let mut data = vec![0u8; plen];
            s.read_exact(&mut data).unwrap();
            for (i, b) in data.iter_mut().enumerate() {
                *b ^= mask[i % 4];
            }
            let v: serde_json::Value = serde_json::from_slice(&data).unwrap();
            let id = v["id"].as_u64().unwrap();
            let reply = serde_json::json!({
                "id": id,
                "result": { "result": { "value": "BlazeOS OK" } }
            })
            .to_string();
            let rbytes = reply.as_bytes();
            let mut frame = vec![0x81, rbytes.len() as u8];
            frame.extend_from_slice(rbytes);
            s.write_all(&frame).unwrap();
        });

        let mut ws = LoopbackWsClient::connect(&format!("ws://127.0.0.1:{}/devtools/page/1", port))
            .unwrap();
        let val = eval_js_string(&mut ws, "1+1").unwrap();
        assert_eq!(val, "BlazeOS OK");
        srv.join().unwrap();
    }
}
