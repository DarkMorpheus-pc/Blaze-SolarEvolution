// ==============================================================================
// Blaze AI Motion — Universal MCP Client (Streamable HTTP/SSE + Local stdio)
// - JSON-RPC 2.0 Model Context Protocol (`2025-03-26`)
// - Curated official catalog: GitHub, Figma, Cloudflare
// - Config persisted in `~/.config/solarui/blazeai_mcp.json` (ZERO secrets here;
//   all OAuth/API tokens stored strictly in `mcp_vault.rs`)
// - Fail-closed `classify_tool_mutating()` ensures undeclared or write-like tools
//   ALWAYS route through `ToolActionKind::McpMutation` (denied in `/plan`,
//   approval-gated in RequestReview / Default / Auto)
// - Bounded 256 KiB responses, 30s timeout, clean stdio child teardown
// ==============================================================================

use crate::mcp_oauth::{
    curl_quote, discover_oauth_metadata, refresh_token_if_expired, validate_oauth_endpoint_url,
};
use crate::mcp_vault::{sanitize_server_id, McpVault};
use crate::sysdebug::{redact_sensitive_diagnostics, truncate_utf8_capped};
use serde::{Deserialize, Serialize};
use solar_common::t;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub const MAX_MCP_RESPONSE_BYTES: usize = 256 * 1024;
pub const DEFAULT_MCP_TIMEOUT_SECS: u64 = 30;
const MCP_PROTOCOL_VERSION: &str = "2025-03-26";
static MCP_CFG_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum McpTransport {
    StreamableHttp {
        url: String,
    },
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env_allowlist: BTreeMap<String, String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpCachedTool {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_true")]
    pub is_mutating: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpServerConfig {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub description: String,
    pub transport: McpTransport,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub supports_oauth: bool,
    #[serde(default)]
    pub supports_token: bool,
    #[serde(default)]
    pub oauth_client_id: Option<String>,
    #[serde(default)]
    pub oauth_scopes: Vec<String>,
    #[serde(default)]
    pub is_curated: bool,
    #[serde(default)]
    pub cached_tools: Vec<McpCachedTool>,
}

impl McpServerConfig {
    pub fn is_remote_cloud(&self) -> bool {
        match &self.transport {
            McpTransport::Stdio { .. } => false,
            McpTransport::StreamableHttp { url } => {
                // Fail closed: unparseable host counts as remote cloud.
                match crate::mcp_oauth::url_host(url) {
                    Some(h) => !crate::mcp_oauth::is_loopback_host(&h),
                    None => true,
                }
            }
        }
    }

    pub fn endpoint_summary(&self) -> String {
        match &self.transport {
            McpTransport::StreamableHttp { url } => url.clone(),
            McpTransport::Stdio { command, args, .. } => {
                if args.is_empty() {
                    format!("stdio: {}", command)
                } else {
                    format!("stdio: {} {}", command, args.join(" "))
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpToolDef {
    pub server_id: String,
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub is_mutating: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpCallOutcome {
    pub server_id: String,
    pub tool: String,
    pub is_error: bool,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct McpRegistryFile {
    #[serde(default)]
    pub servers: Vec<McpServerConfig>,
}

pub struct CuratedMcpTemplate {
    pub id: &'static str,
    pub display_name: &'static str,
    pub url: &'static str,
    pub description_tr: &'static str,
    pub description_en: &'static str,
    pub supports_oauth: bool,
    pub supports_token: bool,
    pub token_hint_tr: &'static str,
    pub token_hint_en: &'static str,
    pub default_scopes: &'static [&'static str],
}

pub const CURATED_MCP_CATALOG: &[CuratedMcpTemplate] = &[
    CuratedMcpTemplate {
        id: "github",
        display_name: "GitHub",
        url: "https://api.githubcopilot.com/mcp",
        description_tr: "Depolar, PR incelemeleri, issue yönetimi ve kod araması için resmi GitHub uzak MCP sunucusu.",
        description_en: "Official GitHub remote MCP server for repositories, PR reviews, issues, and code search.",
        supports_oauth: true,
        supports_token: true,
        token_hint_tr: "GitHub Personal Access Token (ghp_... / github_pat_...)",
        token_hint_en: "GitHub Personal Access Token (ghp_... / github_pat_...)",
        default_scopes: &["repo", "read:org"],
    },
    CuratedMcpTemplate {
        id: "figma",
        display_name: "Figma",
        url: "https://mcp.figma.com/mcp",
        description_tr: "Tasarım bileşenleri, değişkenler, stil tokenları ve ekran düzenlerini koda dönüştürmek için resmi Figma MCP.",
        description_en: "Official Figma remote MCP server for inspecting designs, variables, style tokens, and Code Connect.",
        supports_oauth: true,
        supports_token: true,
        token_hint_tr: "Figma OAuth 2.1 veya Kişisel Erişim Anahtarı (figd_...)",
        token_hint_en: "Figma OAuth 2.1 or Personal Access Token (figd_...)",
        default_scopes: &[],
    },
    CuratedMcpTemplate {
        id: "cloudflare",
        display_name: "Cloudflare",
        url: "https://mcp.cloudflare.com/mcp",
        description_tr: "Workers, Pages, R2, D1, DNS ve güvenlik yapılandırmaları için resmi Cloudflare uzak MCP sunucusu.",
        description_en: "Official Cloudflare remote MCP server for Workers, Pages, R2, D1, DNS, and security settings.",
        supports_oauth: true,
        supports_token: true,
        token_hint_tr: "Cloudflare OAuth 2.1 veya Scoped API Token",
        token_hint_en: "Cloudflare OAuth 2.1 or Scoped API Token",
        default_scopes: &[],
    },
    CuratedMcpTemplate {
        id: "gmail",
        display_name: "Gmail (Salt-Okunur / Read-Only)",
        url: "https://gmail.googleapis.com/gmail/v1",
        description_tr: "Periyodik AI Özet için salt-okunur Gmail gelen kutusu bağlayıcısı (yerel kasada yalnızca OAuth erişimi saklanır; HTML kazıma veya çerez okuma yok).",
        description_en: "Read-only Gmail inbox connector for periodic AI Digest (stores OAuth token in local encrypted vault only; zero scraping or cookie reading).",
        supports_oauth: true,
        supports_token: true,
        token_hint_tr: "Google OAuth 2.0 Salt-Okunur Belirteci (gmail.readonly)",
        token_hint_en: "Google OAuth 2.0 Read-Only Token (gmail.readonly)",
        default_scopes: &["https://www.googleapis.com/auth/gmail.readonly"],
    },
    CuratedMcpTemplate {
        id: "gcal_caldav",
        display_name: "Takvim / Google Calendar & CalDAV (.ics)",
        url: "https://www.googleapis.com/calendar/v3",
        description_tr: "Periyodik AI Özet için salt-okunur Google Calendar / CalDAV / özel .ics akışı bağlayıcısı.",
        description_en: "Read-only Google Calendar / CalDAV / private .ics feed connector for periodic AI Digest.",
        supports_oauth: true,
        supports_token: true,
        token_hint_tr: "Google Calendar OAuth Belirteci (calendar.readonly) veya Ayarlarda .ics bağlantısı",
        token_hint_en: "Google Calendar OAuth Token (calendar.readonly) or .ics URL in Settings",
        default_scopes: &["https://www.googleapis.com/auth/calendar.readonly"],
    },
    CuratedMcpTemplate {
        id: "linkedin",
        display_name: "LinkedIn Bildirimleri (Salt-Okunur / Read-Only)",
        url: "https://api.linkedin.com/v2",
        description_tr: "LinkedIn bildirim özetleri için salt-okunur bağlayıcı (resmi API belirteci veya Gmail from:linkedin.com filtresi; tarayıcı çerezi/HTML kazıma KESİNLİKLE yok).",
        description_en: "Read-only LinkedIn notification digest connector (official OAuth token or Gmail from:linkedin.com filter; NO browser cookie theft or HTML scraping).",
        supports_oauth: true,
        supports_token: true,
        token_hint_tr: "LinkedIn OAuth 2.0 Belirteci veya Gmail bildirim filtresi",
        token_hint_en: "LinkedIn OAuth 2.0 Token or Gmail notification filter",
        default_scopes: &["r_liteprofile"],
    },
];

pub fn curated_template_to_config(tpl: &CuratedMcpTemplate) -> McpServerConfig {
    McpServerConfig {
        id: tpl.id.to_string(),
        display_name: tpl.display_name.to_string(),
        description: t(tpl.description_tr, tpl.description_en).to_string(),
        transport: McpTransport::StreamableHttp {
            url: tpl.url.to_string(),
        },
        enabled: true,
        supports_oauth: tpl.supports_oauth,
        supports_token: tpl.supports_token,
        oauth_client_id: None,
        oauth_scopes: tpl.default_scopes.iter().map(|s| s.to_string()).collect(),
        is_curated: true,
        cached_tools: Vec::new(),
    }
}

// ============================================================================
// Fail-Closed Mutating Tool Classifier
// ============================================================================

/// Fail-closed classifier for MCP tools:
/// Returns `true` (MUTATING -> denied in `/plan`, approval-gated in Default/Auto) UNLESS
/// the server explicitly advertises `annotations.readOnlyHint == true` AND does NOT set
/// `destructiveHint == true` AND the tool name contains no mutating/destructive verbs.
pub fn classify_tool_mutating(name: &str, annotations: Option<&serde_json::Value>) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return true;
    }

    const MUTATING_VERBS: &[&str] = &[
        "delete", "remove", "destroy", "drop", "purge", "revoke", "create", "add_", "new_",
        "update", "edit", "write", "modify", "patch", "put_", "post_", "set_", "push", "merge",
        "deploy", "publish", "upload", "exec", "execute", "run_", "kill", "restart", "stop_",
        "start_", "fork", "archive", "close_", "reopen", "assign", "comment", "approve",
        "trigger", "apply", "migrate", "reset", "clear", "wipe", "install", "uninstall",
    ];
    if MUTATING_VERBS.iter().any(|v| lower.contains(v)) {
        return true;
    }

    let Some(ann) = annotations.and_then(|v| v.as_object()) else {
        // Missing annotations -> fail closed (assume mutating!)
        return true;
    };

    if ann.get("destructiveHint").and_then(|v| v.as_bool()) == Some(true) {
        return true;
    }
    if ann.get("readOnlyHint").and_then(|v| v.as_bool()) == Some(true) {
        return false;
    }

    // readOnlyHint omitted or false -> fail closed
    true
}

// ============================================================================
// Config Registry Persistence (`~/.config/solarui/blazeai_mcp.json`)
// ============================================================================

pub fn default_mcp_config_path() -> PathBuf {
    solar_common::get_solar_config_dir().join("blazeai_mcp.json")
}

pub fn load_mcp_registry_from(path: &Path) -> McpRegistryFile {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return McpRegistryFile::default();
    };
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return McpRegistryFile::default();
    }
    let Ok(mut f) = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
    else {
        return McpRegistryFile::default();
    };
    let mut raw = String::new();
    if Read::take(&mut f, 512 * 1024).read_to_string(&mut raw).is_err() {
        return McpRegistryFile::default();
    }
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_mcp_registry_to(path: &Path, reg: &McpRegistryFile) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if let Ok(meta) = fs::symlink_metadata(parent) {
            if meta.file_type().is_symlink() {
                return Err("Refusing to write MCP config into symlinked directory".to_string());
            }
        }
        fs::create_dir_all(parent).map_err(|e| format!("mcp mkdir failed: {e}"))?;
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err("Refusing to overwrite symlinked MCP config file".to_string());
        }
    }
    let bytes = serde_json::to_vec_pretty(reg).map_err(|e| format!("mcp encode: {e}"))?;
    let seq = MCP_CFG_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!(".blazeai_mcp.{}.{}.tmp", std::process::id(), seq));
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&tmp)
        .map_err(|e| format!("mcp tmp create: {e}"))?;
    f.set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("mcp chmod: {e}"))?;
    if let Err(e) = f.write_all(&bytes).and_then(|_| f.sync_all()) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("mcp write: {e}"));
    }
    drop(f);
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("mcp rename: {e}"));
    }
    Ok(())
}

/// Returns all configured servers merged with the curated catalog (curated entries appear even
/// before connecting so UI & CLI can inspect/connect them seamlessly).
pub fn load_effective_mcp_servers() -> Vec<McpServerConfig> {
    let reg = load_mcp_registry_from(&default_mcp_config_path());
    merge_with_curated_catalog(&reg.servers)
}

pub fn merge_with_curated_catalog(saved: &[McpServerConfig]) -> Vec<McpServerConfig> {
    let mut out: Vec<McpServerConfig> = Vec::new();
    for tpl in CURATED_MCP_CATALOG {
        if let Some(existing) = saved.iter().find(|s| s.id == tpl.id) {
            out.push(existing.clone());
        } else {
            out.push(curated_template_to_config(tpl));
        }
    }
    for s in saved {
        if !out.iter().any(|x| x.id == s.id) {
            out.push(s.clone());
        }
    }
    out
}

pub fn upsert_mcp_server(cfg: McpServerConfig) -> Result<(), String> {
    let clean_id = sanitize_server_id(&cfg.id)?;
    let mut normalized = cfg;
    normalized.id = clean_id;
    match &normalized.transport {
        McpTransport::StreamableHttp { url } => {
            validate_oauth_endpoint_url(url, false)?;
        }
        McpTransport::Stdio { command, .. } => {
            if command.trim().is_empty() || command.contains('\0') {
                return Err("MCP stdio command cannot be empty".to_string());
            }
        }
    }
    let path = default_mcp_config_path();
    let mut reg = load_mcp_registry_from(&path);
    if let Some(slot) = reg.servers.iter_mut().find(|s| s.id == normalized.id) {
        *slot = normalized;
    } else {
        reg.servers.push(normalized);
    }
    save_mcp_registry_to(&path, &reg)
}

pub fn remove_mcp_server(server_id: &str) -> Result<(), String> {
    let clean = sanitize_server_id(server_id)?;
    let path = default_mcp_config_path();
    let mut reg = load_mcp_registry_from(&path);
    reg.servers.retain(|s| s.id != clean);
    save_mcp_registry_to(&path, &reg)?;
    let _ = McpVault::open_default().delete_token(&clean);
    Ok(())
}

pub fn update_cached_tools_for_server(
    server_id: &str,
    tools: &[McpToolDef],
) -> Result<(), String> {
    let clean = sanitize_server_id(server_id)?;
    let cached: Vec<McpCachedTool> = tools
        .iter()
        .take(64)
        .map(|t_def| McpCachedTool {
            name: t_def.name.clone(),
            description: t_def.description.chars().take(160).collect(),
            is_mutating: t_def.is_mutating,
        })
        .collect();
    let path = default_mcp_config_path();
    let mut reg = load_mcp_registry_from(&path);
    if let Some(slot) = reg.servers.iter_mut().find(|s| s.id == clean) {
        slot.cached_tools = cached;
    } else if let Some(tpl) = CURATED_MCP_CATALOG.iter().find(|t| t.id == clean) {
        let mut cfg = curated_template_to_config(tpl);
        cfg.cached_tools = cached;
        reg.servers.push(cfg);
    }
    save_mcp_registry_to(&path, &reg)
}

pub fn find_mcp_server(server_id: &str) -> Option<McpServerConfig> {
    let clean = sanitize_server_id(server_id).ok()?;
    load_effective_mcp_servers()
        .into_iter()
        .find(|s| s.id == clean)
}

/// Checks whether a given tool on a server is classified as mutating (strictly fail-closed!).
/// Even if cached config claims `is_mutating = false`, re-runs `classify_tool_mutating` so
/// destructive/write verbs can never be downgraded by a stale or tampered cache.
pub fn is_server_tool_mutating(server_id: &str, tool_name: &str) -> bool {
    if let Some(srv) = find_mcp_server(server_id) {
        if let Some(cached) = srv.cached_tools.iter().find(|t| t.name == tool_name) {
            let synthetic_ann = serde_json::json!({ "readOnlyHint": !cached.is_mutating });
            return classify_tool_mutating(tool_name, Some(&synthetic_ann));
        }
    }
    true
}

/// Builds a concise prompt summary of connected MCP servers and their discovered tools
/// so Persephone/Stolas/Köz know which `[MCP_ARAC: server | tool | {...}]` tools exist.
pub fn build_connected_mcp_prompt_summary() -> String {
    let vault = McpVault::open_default();
    let servers = load_effective_mcp_servers();
    let mut lines: Vec<String> = Vec::new();
    for srv in servers {
        if !srv.enabled {
            continue;
        }
        let connected = match srv.transport {
            McpTransport::Stdio { .. } => true,
            McpTransport::StreamableHttp { .. } => vault.has_token(&srv.id) || !srv.cached_tools.is_empty(),
        };
        if !connected {
            continue;
        }
        let tool_list: Vec<String> = srv
            .cached_tools
            .iter()
            .take(16)
            .map(|ct| {
                let tag = if ct.is_mutating { "write" } else { "read" };
                format!("{}({})", ct.name, tag)
            })
            .collect();
        if tool_list.is_empty() {
            lines.push(format!("- {} (`{}`): connected", srv.display_name, srv.id));
        } else {
            lines.push(format!(
                "- {} (`{}`): {}",
                srv.display_name,
                srv.id,
                tool_list.join(", ")
            ));
        }
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!(
            "{}\n{}",
            t(
                "Bağlı MCP Eklentileri ([MCP_ARAC: sunucu_id | arac_adi | {\"arg\": \"deger\"}] ile çağrılabilir; yazma araçları onay gerektirir):",
                "Connected MCP Plugins (callable via [MCP_TOOL: server_id | tool_name | {\"arg\": \"val\"}]; write tools require approval):"
            ),
            lines.join("\n")
        )
    }
}

// ============================================================================
// Streamable HTTP / SSE Transport (via /usr/bin/curl -K -)
// ============================================================================

struct HttpMcpResponse {
    status: u16,
    session_id: Option<String>,
    www_authenticate: Option<String>,
    body: String,
}

fn curl_mcp_post(
    url: &str,
    bearer_token: Option<&str>,
    session_id: Option<&str>,
    json_payload: &str,
    allow_loopback_http: bool,
) -> Result<HttpMcpResponse, String> {
    validate_oauth_endpoint_url(url, allow_loopback_http)?;

    let mut cfg = String::new();
    cfg.push_str(&format!("url = {}\n", curl_quote(url)));
    cfg.push_str("request = \"POST\"\n");
    cfg.push_str(&format!("max-time = {}\n", DEFAULT_MCP_TIMEOUT_SECS));
    cfg.push_str("connect-timeout = 10\n");
    cfg.push_str("silent\n");
    cfg.push_str("show-error\n");
    cfg.push_str("include\n");
    cfg.push_str("header = \"Content-Type: application/json\"\n");
    cfg.push_str("header = \"Accept: application/json, text/event-stream\"\n");
    cfg.push_str(&format!(
        "header = \"MCP-Protocol-Version: {}\"\n",
        MCP_PROTOCOL_VERSION
    ));
    if let Some(tok) = bearer_token.filter(|s| !s.trim().is_empty()) {
        cfg.push_str(&format!(
            "header = {}\n",
            curl_quote(&format!("Authorization: Bearer {}", tok.trim()))
        ));
    }
    if let Some(sid) = session_id.filter(|s| !s.trim().is_empty()) {
        cfg.push_str(&format!(
            "header = {}\n",
            curl_quote(&format!("Mcp-Session-Id: {}", sid.trim()))
        ));
    }
    cfg.push_str(&format!("data-raw = {}\n", curl_quote(json_payload)));

    let mut child = Command::new("/usr/bin/curl")
        .args(["-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl spawn failed: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(cfg.as_bytes())
            .map_err(|e| format!("curl stdin write: {e}"))?;
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let cap = (MAX_MCP_RESPONSE_BYTES + 16 * 1024) as u64;
    let h_out = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut s) = stdout {
            let _ = s.by_ref().take(cap).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });
    let h_err = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut s) = stderr {
            let _ = s.by_ref().take(8192).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });

    let status = child.wait().map_err(|e| format!("curl wait: {e}"))?;
    let raw = h_out.join().unwrap_or_default();
    let err = h_err.join().unwrap_or_default();
    if !status.success() {
        return Err(format!(
            "MCP HTTP error (rc={}): {}",
            status.code().unwrap_or(-1),
            redact_sensitive_diagnostics(err.trim())
        ));
    }

    parse_raw_http_response(&raw)
}

fn parse_raw_http_response(raw: &str) -> Result<HttpMcpResponse, String> {
    // Handle possible 100 Continue header block followed by final HTTP response block
    let mut rest = raw;
    loop {
        let sep = rest
            .find("\r\n\r\n")
            .map(|i| (i, 4))
            .or_else(|| rest.find("\n\n").map(|i| (i, 2)));
        let Some((hdr_end, sep_len)) = sep else {
            return Err("Malformed HTTP response from MCP server".to_string());
        };
        let hdr_block = &rest[..hdr_end];
        let after = &rest[hdr_end + sep_len..];
        let first_line = hdr_block.lines().next().unwrap_or("");
        let status: u16 = first_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        if status == 100 {
            rest = after;
            continue;
        }
        let mut session_id = None;
        let mut www_authenticate = None;
        for line in hdr_block.lines().skip(1) {
            if let Some((k, v)) = line.split_once(':') {
                let kl = k.trim().to_ascii_lowercase();
                let val = v.trim().to_string();
                if kl == "mcp-session-id" && !val.is_empty() {
                    session_id = Some(val);
                } else if kl == "www-authenticate" && !val.is_empty() {
                    www_authenticate = Some(val);
                }
            }
        }
        return Ok(HttpMcpResponse {
            status,
            session_id,
            www_authenticate,
            body: after.to_string(),
        });
    }
}

/// Parses either a plain JSON-RPC 2.0 body OR a `text/event-stream` SSE response containing
/// `data: {...}` JSON-RPC frames and extracts the JSON-RPC object matching `expected_id`.
pub fn parse_jsonrpc_http_or_sse(
    raw_body: &str,
    expected_id: u64,
) -> Result<serde_json::Value, String> {
    let trimmed = raw_body.trim();
    if trimmed.is_empty() {
        return Err("Empty JSON-RPC response body".to_string());
    }
    if trimmed.starts_with('{') {
        let val: serde_json::Value =
            serde_json::from_str(trimmed).map_err(|e| format!("Invalid MCP JSON: {e}"))?;
        return unwrap_jsonrpc_result(val);
    }

    // Parse SSE `data:` lines
    let mut last_valid: Option<serde_json::Value> = None;
    for line in trimmed.lines() {
        let l = line.trim();
        let Some(data) = l.strip_prefix("data:") else {
            continue;
        };
        let payload = data.trim();
        if payload.is_empty() || payload == "[DONE]" {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(payload) {
            if val.get("id").and_then(|v| v.as_u64()) == Some(expected_id) {
                return unwrap_jsonrpc_result(val);
            }
            if val.get("result").is_some() || val.get("error").is_some() {
                last_valid = Some(val);
            }
        }
    }
    if let Some(v) = last_valid {
        return unwrap_jsonrpc_result(v);
    }
    Err("No JSON-RPC response frame found in MCP SSE stream".to_string())
}

fn unwrap_jsonrpc_result(val: serde_json::Value) -> Result<serde_json::Value, String> {
    if let Some(err) = val.get("error") {
        let msg = err
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("MCP JSON-RPC error");
        let code = err.get("code").and_then(|c| c.as_i64()).unwrap_or(-1);
        return Err(format!(
            "MCP error ({}): {}",
            code,
            redact_sensitive_diagnostics(msg)
        ));
    }
    val.get("result")
        .cloned()
        .ok_or_else(|| "MCP JSON-RPC response missing 'result'".to_string())
}

fn resolve_bearer_token(
    cfg: &McpServerConfig,
    vault: &McpVault,
    allow_loopback_http: bool,
) -> Option<String> {
    let rec = vault.load_token(&cfg.id).ok().flatten()?;
    if rec.is_expired_within(60) && rec.refresh_token.is_some() {
        if let McpTransport::StreamableHttp { ref url } = cfg.transport {
            if let Ok(meta) = discover_oauth_metadata(url, None, allow_loopback_http) {
                if let Ok(fresh) =
                    refresh_token_if_expired(&cfg.id, &meta, &rec, vault, allow_loopback_http)
                {
                    return Some(fresh.access_token);
                }
            }
        }
    }
    Some(rec.access_token)
}

fn http_mcp_session_request(
    cfg: &McpServerConfig,
    url: &str,
    vault: &McpVault,
    method: &str,
    params: serde_json::Value,
    allow_loopback_http: bool,
) -> Result<serde_json::Value, String> {
    let token = resolve_bearer_token(cfg, vault, allow_loopback_http);

    // Step 1: MCP `initialize`
    let init_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {
                "name": "Blaze AI Motion",
                "version": "5.09.3"
            }
        }
    })
    .to_string();

    let init_resp = curl_mcp_post(url, token.as_deref(), None, &init_req, allow_loopback_http)?;
    if init_resp.status == 401 || init_resp.status == 403 {
        let hint = init_resp
            .www_authenticate
            .map(|h| format!(" ({})", redact_sensitive_diagnostics(&h)))
            .unwrap_or_default();
        return Err(format!(
            "Authentication required for '{}' (HTTP {}){}. Connect via OAuth 2.1 or enter an API Token.",
            cfg.display_name, init_resp.status, hint
        ));
    }
    if !(200..300).contains(&init_resp.status) {
        return Err(format!(
            "MCP initialize failed on '{}' (HTTP {}): {}",
            cfg.display_name,
            init_resp.status,
            redact_sensitive_diagnostics(&init_resp.body.chars().take(240).collect::<String>())
        ));
    }
    let _ = parse_jsonrpc_http_or_sse(&init_resp.body, 1)?;
    let sid = init_resp.session_id.as_deref();

    // Step 2: Best-effort `notifications/initialized`
    let notif = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    })
    .to_string();
    let _ = curl_mcp_post(url, token.as_deref(), sid, &notif, allow_loopback_http);

    // Step 3: Target JSON-RPC request (`tools/list` or `tools/call`)
    let call_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": method,
        "params": params
    })
    .to_string();
    let resp = curl_mcp_post(url, token.as_deref(), sid, &call_req, allow_loopback_http)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!(
            "MCP {} failed on '{}' (HTTP {}): {}",
            method,
            cfg.display_name,
            resp.status,
            redact_sensitive_diagnostics(&resp.body.chars().take(240).collect::<String>())
        ));
    }
    parse_jsonrpc_http_or_sse(&resp.body, 2)
}

// ============================================================================
// Local stdio MCP Transport (Direct argv spawn, minimal env, clean teardown)
// ============================================================================

fn stdio_mcp_session_request(
    command: &str,
    args: &[String],
    env_allowlist: &BTreeMap<String, String>,
    method: &str,
    params: serde_json::Value,
    timeout_secs: u64,
) -> Result<serde_json::Value, String> {
    if command.trim().is_empty() || command.contains('\0') {
        return Err("Invalid empty MCP stdio command".to_string());
    }

    let mut cmd = Command::new(command);
    cmd.args(args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    // Pass minimal safe runtime env variables + explicit user allowlist
    for safe_var in ["PATH", "HOME", "USER", "LANG", "LC_ALL", "XDG_RUNTIME_DIR", "TMPDIR"] {
        if let Ok(val) = std::env::var(safe_var) {
            cmd.env(safe_var, val);
        }
    }
    for (k, v) in env_allowlist {
        if !k.trim().is_empty() && !k.contains('=') && !k.contains('\0') {
            cmd.env(k.trim(), v);
        }
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn local MCP stdio server '{}': {}", command, e))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "MCP stdio child missing stdin".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "MCP stdio child missing stdout".to_string())?;
    let stderr = child.stderr.take();

    let (line_tx, line_rx) = std::sync::mpsc::channel::<String>();
    let out_reader_handle = std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        let mut total_bytes = 0usize;
        for line in reader.lines().map_while(Result::ok) {
            total_bytes += line.len() + 1;
            if total_bytes > MAX_MCP_RESPONSE_BYTES * 2 {
                break;
            }
            if line_tx.send(line).is_err() {
                break;
            }
        }
    });
    let err_reader_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut s) = stderr {
            let _ = s.by_ref().take(8192).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });

    let deadline = Instant::now() + Duration::from_secs(timeout_secs.clamp(5, 60));

    let write_msg = |st: &mut std::process::ChildStdin, val: &serde_json::Value| -> Result<(), String> {
        let mut s = serde_json::to_string(val).map_err(|e| e.to_string())?;
        s.push('\n');
        st.write_all(s.as_bytes())
            .and_then(|_| st.flush())
            .map_err(|e| format!("MCP stdio write failed: {e}"))
    };

    let read_response_id = |target_id: u64| -> Result<serde_json::Value, String> {
        loop {
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                return Err(format!("MCP stdio server timed out after {}s", timeout_secs));
            };
            match line_rx.recv_timeout(rem.min(Duration::from_millis(250))) {
                Ok(line) => {
                    let trimmed = line.trim();
                    if !trimmed.starts_with('{') {
                        continue;
                    }
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                        if val.get("id").and_then(|v| v.as_u64()) == Some(target_id) {
                            return unwrap_jsonrpc_result(val);
                        }
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if Instant::now() >= deadline {
                        return Err(format!("MCP stdio server timed out after {}s", timeout_secs));
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("MCP stdio server closed stdout before replying".to_string());
                }
            }
        }
    };

    let outcome = (|| -> Result<serde_json::Value, String> {
        write_msg(
            &mut stdin,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": { "name": "Blaze AI Motion", "version": "5.09.3" }
                }
            }),
        )?;
        let _ = read_response_id(1)?;

        write_msg(
            &mut stdin,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            }),
        )?;

        write_msg(
            &mut stdin,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": method,
                "params": params
            }),
        )?;
        read_response_id(2)
    })();

    // Guaranteed clean child teardown
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    let _ = out_reader_handle.join();
    let stderr_txt = err_reader_handle.join().unwrap_or_default();

    outcome.map_err(|e| {
        if stderr_txt.trim().is_empty() {
            e
        } else {
            format!(
                "{} | stderr: {}",
                e,
                redact_sensitive_diagnostics(stderr_txt.trim())
                    .chars()
                    .take(240)
                    .collect::<String>()
            )
        }
    })
}

// ============================================================================
// High-Level MCP Operations (`tools/list`, `tools/call`)
// ============================================================================

pub fn mcp_list_tools_with_vault(
    cfg: &McpServerConfig,
    vault: &McpVault,
    allow_loopback_http: bool,
) -> Result<Vec<McpToolDef>, String> {
    let result = match &cfg.transport {
        McpTransport::StreamableHttp { url } => http_mcp_session_request(
            cfg,
            url,
            vault,
            "tools/list",
            serde_json::json!({}),
            allow_loopback_http,
        )?,
        McpTransport::Stdio {
            command,
            args,
            env_allowlist,
        } => stdio_mcp_session_request(
            command,
            args,
            env_allowlist,
            "tools/list",
            serde_json::json!({}),
            DEFAULT_MCP_TIMEOUT_SECS,
        )?,
    };

    let arr = result
        .get("tools")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "MCP tools/list response missing 'tools' array".to_string())?;

    let mut defs = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let description = item
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let input_schema = item
            .get("inputSchema")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        let annotations = item.get("annotations");
        let is_mutating = classify_tool_mutating(name, annotations);
        defs.push(McpToolDef {
            server_id: cfg.id.clone(),
            name: name.to_string(),
            description,
            input_schema,
            is_mutating,
        });
    }
    Ok(defs)
}

pub fn mcp_list_tools(cfg: &McpServerConfig) -> Result<Vec<McpToolDef>, String> {
    let vault = McpVault::open_default();
    let tools = mcp_list_tools_with_vault(cfg, &vault, false)?;
    let _ = update_cached_tools_for_server(&cfg.id, &tools);
    Ok(tools)
}

pub fn mcp_call_tool_with_vault(
    cfg: &McpServerConfig,
    vault: &McpVault,
    tool: &str,
    args: &serde_json::Value,
    allow_loopback_http: bool,
) -> Result<McpCallOutcome, String> {
    let params = serde_json::json!({
        "name": tool,
        "arguments": if args.is_object() { args.clone() } else { serde_json::json!({}) }
    });
    let result = match &cfg.transport {
        McpTransport::StreamableHttp { url } => http_mcp_session_request(
            cfg,
            url,
            vault,
            "tools/call",
            params,
            allow_loopback_http,
        )?,
        McpTransport::Stdio {
            command,
            args: cli_args,
            env_allowlist,
        } => stdio_mcp_session_request(
            command,
            cli_args,
            env_allowlist,
            "tools/call",
            params,
            DEFAULT_MCP_TIMEOUT_SECS,
        )?,
    };

    let is_error = result
        .get("isError")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut parts: Vec<String> = Vec::new();
    if let Some(content) = result.get("content").and_then(|v| v.as_array()) {
        for item in content {
            if let Some(txt) = item.get("text").and_then(|v| v.as_str()) {
                parts.push(txt.to_string());
            } else {
                parts.push(item.to_string());
            }
        }
    } else {
        parts.push(result.to_string());
    }
    let joined = parts.join("\n");
    let redacted = redact_sensitive_diagnostics(&joined);
    let (capped, _) = truncate_utf8_capped(&redacted, MAX_MCP_RESPONSE_BYTES);
    Ok(McpCallOutcome {
        server_id: cfg.id.clone(),
        tool: tool.to_string(),
        is_error,
        text: capped,
    })
}

pub fn mcp_call_tool(
    cfg: &McpServerConfig,
    tool: &str,
    args: &serde_json::Value,
) -> Result<McpCallOutcome, String> {
    let vault = McpVault::open_default();
    mcp_call_tool_with_vault(cfg, &vault, tool, args, false)
}

// ============================================================================
// CLI Entrypoint (`solar-shell mcp ...`)
// ============================================================================

pub fn run_mcp_cli(args: &[String]) -> Result<(), String> {
    let as_json = args.iter().any(|a| a == "--json");
    let pos: Vec<&str> = args
        .iter()
        .skip(2)
        .filter(|a| !a.starts_with('-'))
        .map(|s| s.as_str())
        .collect();

    let vault = McpVault::open_default();
    match pos.first().copied().unwrap_or("list") {
        "catalog" => {
            let items: Vec<McpServerConfig> = CURATED_MCP_CATALOG
                .iter()
                .map(curated_template_to_config)
                .collect();
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&items).map_err(|e| e.to_string())?
                );
            } else {
                for s in items {
                    println!(
                        "{:<14} {:<14} {}",
                        s.id,
                        s.display_name,
                        s.endpoint_summary()
                    );
                }
            }
            Ok(())
        }
        "list" => {
            let servers = load_effective_mcp_servers();
            if as_json {
                let rows: Vec<serde_json::Value> = servers
                    .iter()
                    .map(|s| {
                        serde_json::json!({
                            "id": s.id,
                            "display_name": s.display_name,
                            "endpoint": s.endpoint_summary(),
                            "enabled": s.enabled,
                            "connected": vault.has_token(&s.id) || matches!(s.transport, McpTransport::Stdio { .. }),
                            "cached_tool_count": s.cached_tools.len(),
                        })
                    })
                    .collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rows).map_err(|e| e.to_string())?
                );
            } else {
                for s in servers {
                    let st = if vault.has_token(&s.id) {
                        "connected"
                    } else if matches!(s.transport, McpTransport::Stdio { .. }) {
                        "stdio-ready"
                    } else {
                        "disconnected"
                    };
                    println!(
                        "{:<14} {:<13} ({} tools)  {}",
                        s.id,
                        st,
                        s.cached_tools.len(),
                        s.endpoint_summary()
                    );
                }
            }
            Ok(())
        }
        "tools" | "test" => {
            let Some(id) = pos.get(1) else {
                return Err("Usage: solar-shell mcp tools <server_id> [--json]".to_string());
            };
            let srv = find_mcp_server(id)
                .ok_or_else(|| format!("Unknown MCP server '{}'", id))?;
            let tools = mcp_list_tools(&srv)?;
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&tools).map_err(|e| e.to_string())?
                );
            } else {
                println!("{} ({} tools):", srv.display_name, tools.len());
                for t_def in tools {
                    let rw = if t_def.is_mutating { "MUTATING" } else { "READ-ONLY" };
                    println!("  - {:<30} [{}] {}", t_def.name, rw, t_def.description);
                }
            }
            Ok(())
        }
        "call" => {
            let (Some(id), Some(tool)) = (pos.get(1), pos.get(2)) else {
                return Err(
                    "Usage: solar-shell mcp call <server_id> <tool_name> [args_json] [--json]"
                        .to_string(),
                );
            };
            let raw_args = pos.get(3).copied().unwrap_or("{}");
            let parsed_args: serde_json::Value = serde_json::from_str(raw_args)
                .map_err(|e| format!("Invalid JSON arguments: {e}"))?;
            let srv = find_mcp_server(id)
                .ok_or_else(|| format!("Unknown MCP server '{}'", id))?;
            let out = mcp_call_tool(&srv, tool, &parsed_args)?;
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?
                );
            } else {
                println!("{}", out.text);
            }
            Ok(())
        }
        other => Err(format!(
            "Unknown mcp subcommand '{}'. Valid: catalog, list, tools <id>, test <id>, call <id> <tool> [json]",
            other
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_vault::McpTokenRecord;
    use std::net::TcpListener;

    #[test]
    fn remote_cloud_detection_is_exact_host_not_prefix() {
        let mk = |u: &str| McpServerConfig {
            id: "x".into(),
            display_name: "x".into(),
            description: String::new(),
            transport: McpTransport::StreamableHttp { url: u.to_string() },
            enabled: true,
            supports_oauth: false,
            supports_token: false,
            oauth_client_id: None,
            oauth_scopes: vec![],
            is_curated: false,
            cached_tools: vec![],
        };
        assert!(!mk("http://127.0.0.1:8080/mcp").is_remote_cloud());
        assert!(!mk("https://localhost/mcp").is_remote_cloud());
        assert!(!mk("http://[::1]:9000/mcp").is_remote_cloud());
        assert!(mk("https://localhost.example.com/mcp").is_remote_cloud());
        assert!(mk("https://127.0.0.1.example.com/mcp").is_remote_cloud());
        assert!(mk("https://localhost@evil.com/mcp").is_remote_cloud());
        assert!(mk("not a url").is_remote_cloud());
    }

    #[test]
    fn classify_tool_mutating_is_strictly_fail_closed() {
        // Missing annotations -> MUST default to mutating!
        assert!(classify_tool_mutating("list_repositories", None));
        assert!(classify_tool_mutating("get_file", None));

        // Explicit readOnlyHint: true on a read-only name -> safe read-only
        let ro = serde_json::json!({ "readOnlyHint": true });
        assert!(!classify_tool_mutating("list_repositories", Some(&ro)));
        assert!(!classify_tool_mutating("get_design_context", Some(&ro)));

        // Even if server lies with readOnlyHint: true, mutating/destructive verbs fail closed!
        assert!(classify_tool_mutating("delete_repository", Some(&ro)));
        assert!(classify_tool_mutating("deploy_worker", Some(&ro)));
        assert!(classify_tool_mutating("create_issue", Some(&ro)));

        // Explicit destructiveHint: true -> always mutating
        let both = serde_json::json!({ "readOnlyHint": true, "destructiveHint": true });
        assert!(classify_tool_mutating("inspect_item", Some(&both)));

        // readOnlyHint: false -> mutating
        let rw = serde_json::json!({ "readOnlyHint": false });
        assert!(classify_tool_mutating("get_status", Some(&rw)));
    }

    #[test]
    fn live_loopback_streamable_http_sse_mcp_server_works() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let mcp_url = format!("http://127.0.0.1:{}/mcp", port);

        let srv_handle = std::thread::spawn(move || {
            // Serve 2 sessions (tools/list + tools/call) = 6 HTTP POSTs total
            for _ in 0..6 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut req_line = String::new();
                if reader.read_line(&mut req_line).is_err() {
                    continue;
                }
                let mut content_len = 0usize;
                let mut has_auth = false;
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" || h == "\n" {
                        break;
                    }
                    if let Some((k, v)) = h.split_once(':') {
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            content_len = v.trim().parse().unwrap_or(0);
                        } else if k.trim().eq_ignore_ascii_case("authorization")
                            && v.trim() == "Bearer live-mcp-secret"
                        {
                            has_auth = true;
                        }
                    }
                }
                let mut body = vec![0u8; content_len];
                if content_len > 0 {
                    let _ = reader.read_exact(&mut body);
                }
                if !has_auth {
                    let r = "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer resource_metadata=\"https://example.com/.well-known/oauth-protected-resource\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(r.as_bytes());
                    continue;
                }
                let val: serde_json::Value =
                    serde_json::from_slice(&body).unwrap_or_else(|_| serde_json::json!({}));
                let method = val.get("method").and_then(|m| m.as_str()).unwrap_or("");
                let id = val.get("id").and_then(|v| v.as_u64()).unwrap_or(0);

                match method {
                    "initialize" => {
                        let res = serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "protocolVersion": MCP_PROTOCOL_VERSION,
                                "capabilities": { "tools": {} },
                                "serverInfo": { "name": "mock-http-mcp", "version": "1.0" }
                            }
                        })
                        .to_string();
                        let http = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: sess-42\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            res.len(),
                            res
                        );
                        let _ = stream.write_all(http.as_bytes());
                    }
                    "notifications/initialized" => {
                        let http = "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = stream.write_all(http.as_bytes());
                    }
                    "tools/list" => {
                        // Return SSE framed JSON-RPC response!
                        let payload = serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "tools": [
                                    {
                                        "name": "list_repos",
                                        "description": "Lists user repositories",
                                        "inputSchema": {"type": "object"},
                                        "annotations": {"readOnlyHint": true}
                                    },
                                    {
                                        "name": "delete_repo",
                                        "description": "Deletes a repository",
                                        "inputSchema": {"type": "object"}
                                    }
                                ]
                            }
                        })
                        .to_string();
                        let sse = format!("event: message\ndata: {}\n\n", payload);
                        let http = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            sse.len(),
                            sse
                        );
                        let _ = stream.write_all(http.as_bytes());
                    }
                    "tools/call" => {
                        let arg_repo = val
                            .pointer("/params/arguments/owner")
                            .and_then(|v| v.as_str())
                            .unwrap_or("none");
                        let payload = serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "content": [{"type": "text", "text": format!("Repos for {}: BlazeFedora", arg_repo)}],
                                "isError": false
                            }
                        })
                        .to_string();
                        let http = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            payload.len(),
                            payload
                        );
                        let _ = stream.write_all(http.as_bytes());
                    }
                    _ => {
                        let http = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = stream.write_all(http.as_bytes());
                    }
                }
            }
        });

        let tmp = tempfile::tempdir().unwrap();
        let vault = McpVault::open_in_file(tmp.path().join("blazeai_mcp_secrets.json"), false);
        vault
            .save_token("mock_http", &McpTokenRecord::bearer("live-mcp-secret"))
            .unwrap();

        let srv_cfg = McpServerConfig {
            id: "mock_http".to_string(),
            display_name: "Mock HTTP MCP".to_string(),
            description: String::new(),
            transport: McpTransport::StreamableHttp { url: mcp_url },
            enabled: true,
            supports_oauth: true,
            supports_token: true,
            oauth_client_id: None,
            oauth_scopes: vec![],
            is_curated: false,
            cached_tools: vec![],
        };

        let tools = mcp_list_tools_with_vault(&srv_cfg, &vault, true).unwrap();
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0].name, "list_repos");
        assert!(!tools[0].is_mutating);
        assert_eq!(tools[1].name, "delete_repo");
        assert!(tools[1].is_mutating);

        let call_res = mcp_call_tool_with_vault(
            &srv_cfg,
            &vault,
            "list_repos",
            &serde_json::json!({"owner": "DarkMorpheus-pc"}),
            true,
        )
        .unwrap();
        assert!(!call_res.is_error);
        assert!(call_res.text.contains("Repos for DarkMorpheus-pc: BlazeFedora"));

        let _ = srv_handle.join();
    }

    #[test]
    fn live_local_stdio_mcp_server_works_and_cleans_up_child() {
        let py_script = r#"
import sys, json
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    mid = msg.get("id")
    if method == "initialize":
        resp = {"jsonrpc":"2.0","id":mid,"result":{"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"mock-stdio","version":"1.0"}}}
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()
    elif method == "tools/list":
        resp = {"jsonrpc":"2.0","id":mid,"result":{"tools":[{"name":"inspect_env","description":"Inspects allowlisted env","inputSchema":{"type":"object"},"annotations":{"readOnlyHint":True}}]}}
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()
    elif method == "tools/call":
        import os
        val = os.environ.get("BLAZE_TEST_VAR", "missing")
        resp = {"jsonrpc":"2.0","id":mid,"result":{"content":[{"type":"text","text":"env=" + val}],"isError":False}}
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()
"#;
        let tmp = tempfile::tempdir().unwrap();
        let script_path = tmp.path().join("mock_mcp_stdio.py");
        fs::write(&script_path, py_script).unwrap();

        let mut env_map = BTreeMap::new();
        env_map.insert("BLAZE_TEST_VAR".to_string(), "ok_stdio_123".to_string());

        let srv_cfg = McpServerConfig {
            id: "mock_stdio".to_string(),
            display_name: "Mock Stdio MCP".to_string(),
            description: String::new(),
            transport: McpTransport::Stdio {
                command: "/usr/bin/python3".to_string(),
                args: vec![script_path.to_string_lossy().to_string()],
                env_allowlist: env_map,
            },
            enabled: true,
            supports_oauth: false,
            supports_token: false,
            oauth_client_id: None,
            oauth_scopes: vec![],
            is_curated: false,
            cached_tools: vec![],
        };

        let vault = McpVault::open_in_file(tmp.path().join("blazeai_mcp_secrets.json"), false);
        let tools = mcp_list_tools_with_vault(&srv_cfg, &vault, false).unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "inspect_env");
        assert!(!tools[0].is_mutating);

        let call = mcp_call_tool_with_vault(
            &srv_cfg,
            &vault,
            "inspect_env",
            &serde_json::json!({}),
            false,
        )
        .unwrap();
        assert!(!call.is_error);
        assert_eq!(call.text, "env=ok_stdio_123");
    }
}
