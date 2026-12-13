// ==============================================================================
// Blaze AI Motion — External Coding Agents Bridge
// Backends (each runs under the user's OWN installed binary + OWN login session;
// Blaze never scrapes, spoofs, or bypasses authentication):
//   * Claude Code  : `claude -p` + stdin prompt, `--output-format stream-json`
//   * OpenCode     : `opencode acp` (Agent Client Protocol, JSON-RPC 2.0 over stdio,
//                    interactive `session/request_permission` bridged to approvals)
//   * Codex CLI    : `codex exec --json --sandbox <read-only|workspace-write> -`
//   * Cursor CLI   : `cursor-agent -p --output-format stream-json` (`--force` only when writes allowed)
//   * Antigravity  : no documented headless mode -> interactive terminal only (honest)
// Safety: process-group isolation (setsid), SIGTERM->SIGKILL reaping, idle + hard
// timeouts, bounded output, secret redaction, fixed argv (never `sh -c`), conservative
// permission mapping (read-only unless the caller explicitly allows writes).
// ==============================================================================

use crate::sysdebug::redact_sensitive_diagnostics;
use serde::{Deserialize, Serialize};
use solar_common::t;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

pub const DEFAULT_IDLE_TIMEOUT_SECS: u64 = 120;
pub const DEFAULT_HARD_TIMEOUT_SECS: u64 = 600;
const MAX_TRANSCRIPT_BYTES: usize = 256 * 1024;
const MAX_LINE_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalAgentKind {
    ClaudeCode,
    OpenCodeAcp,
    CodexCli,
    CursorCli,
    Antigravity,
}

impl ExternalAgentKind {
    pub const ALL: [ExternalAgentKind; 5] = [
        ExternalAgentKind::ClaudeCode,
        ExternalAgentKind::OpenCodeAcp,
        ExternalAgentKind::CodexCli,
        ExternalAgentKind::CursorCli,
        ExternalAgentKind::Antigravity,
    ];

    pub fn id(&self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::OpenCodeAcp => "opencode",
            Self::CodexCli => "codex",
            Self::CursorCli => "cursor",
            Self::Antigravity => "agy",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::OpenCodeAcp => "OpenCode",
            Self::CodexCli => "Codex CLI",
            Self::CursorCli => "Cursor CLI",
            Self::Antigravity => "Antigravity",
        }
    }

    pub fn protocol_label(&self) -> &'static str {
        match self {
            Self::ClaudeCode => "Stream JSON",
            Self::OpenCodeAcp => "ACP JSON-RPC",
            Self::CodexCli => "JSON Sandbox",
            Self::CursorCli => "Stream JSON",
            Self::Antigravity => "Terminal",
        }
    }

    pub fn binary_candidates(&self) -> &'static [&'static str] {
        match self {
            Self::ClaudeCode => &["claude"],
            Self::OpenCodeAcp => &["opencode"],
            Self::CodexCli => &["codex"],
            Self::CursorCli => &["cursor-agent", "agent"],
            Self::Antigravity => &["agy"],
        }
    }

    pub fn login_hint(&self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::OpenCodeAcp => "opencode auth login",
            Self::CodexCli => "codex login",
            Self::CursorCli => "cursor-agent login",
            Self::Antigravity => "agy",
        }
    }

    /// Whether Blaze can drive this agent non-interactively with a documented interface.
    pub fn headless_supported(&self) -> bool {
        !matches!(self, Self::Antigravity)
    }

    pub fn parse_backend(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" | "claudecode" => Some(Self::ClaudeCode),
            "opencode" | "open-code" | "acp" => Some(Self::OpenCodeAcp),
            "codex" | "codex-cli" => Some(Self::CodexCli),
            "cursor" | "cursor-agent" | "cursor-cli" => Some(Self::CursorCli),
            "agy" | "antigravity" => Some(Self::Antigravity),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DetectedExternalAgent {
    pub kind: ExternalAgentKind,
    pub display_name: String,
    pub protocol: String,
    pub binary_path: Option<PathBuf>,
    pub version: Option<String>,
    pub available: bool,
    pub headless: bool,
    pub login_hint: String,
}

fn default_search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(path) = std::env::var("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    if let Ok(home) = std::env::var("HOME") {
        let h = PathBuf::from(home);
        for sub in [".local/bin", ".opencode/bin", ".npm-global/bin", ".cargo/bin", "bin"] {
            dirs.push(h.join(sub));
        }
    }
    dirs.push(PathBuf::from("/usr/local/bin"));
    dirs
}

fn find_binary_in(candidates: &[&str], dirs: &[PathBuf]) -> Option<PathBuf> {
    for name in candidates {
        for d in dirs {
            let p = d.join(name);
            if let Ok(meta) = std::fs::metadata(&p) {
                if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn probe_version(bin: &Path) -> Option<String> {
    let mut child = Command::new(bin)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() > Duration::from_secs(3) {
                    kill_group(&child, libc::SIGKILL);
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => return None,
        }
    }
    let mut buf = String::new();
    let _ = Read::take(&mut out, 512).read_to_string(&mut buf);
    let line = buf.lines().next()?.trim().to_string();
    if line.is_empty() {
        None
    } else {
        Some(line.chars().take(80).collect())
    }
}

pub fn detect_installed_agents_in(dirs: &[PathBuf]) -> Vec<DetectedExternalAgent> {
    ExternalAgentKind::ALL
        .iter()
        .map(|&kind| {
            let bin = find_binary_in(kind.binary_candidates(), dirs);
            let version = bin.as_deref().and_then(probe_version);
            DetectedExternalAgent {
                kind,
                display_name: kind.display_name().to_string(),
                protocol: kind.protocol_label().to_string(),
                available: bin.is_some(),
                binary_path: bin,
                version,
                headless: kind.headless_supported(),
                login_hint: kind.login_hint().to_string(),
            }
        })
        .collect()
}

pub fn detect_installed_agents() -> Vec<DetectedExternalAgent> {
    detect_installed_agents_in(&default_search_dirs())
}

// ============================================================================
// Argv mapping (conservative: read-only unless writes explicitly allowed)
// ============================================================================

/// Returns `(argv, stdin_prompt)`. Prompts travel on stdin where the CLI supports it;
/// otherwise they are prefixed so they can never be parsed as a flag.
pub fn build_argv(
    kind: ExternalAgentKind,
    prompt: &str,
    write_allowed: bool,
) -> (Vec<String>, Option<String>) {
    let s = |v: &str| v.to_string();
    match kind {
        ExternalAgentKind::ClaudeCode => (
            vec![
                s("-p"),
                s("--output-format"),
                s("stream-json"),
                s("--verbose"),
                s("--permission-mode"),
                s(if write_allowed { "acceptEdits" } else { "plan" }),
            ],
            Some(prompt.to_string()),
        ),
        ExternalAgentKind::CodexCli => (
            vec![
                s("exec"),
                s("--json"),
                s("--sandbox"),
                s(if write_allowed { "workspace-write" } else { "read-only" }),
                s("-"),
            ],
            Some(prompt.to_string()),
        ),
        ExternalAgentKind::CursorCli => {
            let mut a = vec![
                s("-p"),
                s("--output-format"),
                s("stream-json"),
            ];
            if write_allowed {
                a.push(s("--force"));
            }
            a.push(format!("Task: {}", prompt));
            (a, None)
        }
        ExternalAgentKind::OpenCodeAcp => (vec![s("acp")], None),
        ExternalAgentKind::Antigravity => (Vec::new(), None),
    }
}

// ============================================================================
// Events, request, outcome
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeEvent {
    Text(String),
    Tool(String),
    Phase(String),
}

#[derive(Debug, Clone)]
pub struct BridgeRunRequest {
    pub kind: ExternalAgentKind,
    pub prompt: String,
    pub cwd: PathBuf,
    /// `true` only when the caller's permission tier allows workspace writes AND `/plan` is off.
    pub write_allowed: bool,
    pub idle_timeout_secs: u64,
    pub hard_timeout_secs: u64,
    pub binary_override: Option<PathBuf>,
}

impl BridgeRunRequest {
    pub fn new(kind: ExternalAgentKind, prompt: &str, cwd: PathBuf, write_allowed: bool) -> Self {
        Self {
            kind,
            prompt: prompt.to_string(),
            cwd,
            write_allowed,
            idle_timeout_secs: DEFAULT_IDLE_TIMEOUT_SECS,
            hard_timeout_secs: DEFAULT_HARD_TIMEOUT_SECS,
            binary_override: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeRunOutcome {
    pub final_text: String,
    pub exit_code: Option<i32>,
    pub cancelled: bool,
    pub timed_out: Option<String>,
    pub stop_reason: Option<String>,
    pub stderr_tail: String,
}

// ============================================================================
// NDJSON stream parsers (Claude / Cursor / Codex)
// ============================================================================

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ParsedLine {
    pub events: Vec<BridgeEvent>,
    /// Authoritative final answer when the CLI provides one (`result`).
    pub final_result: Option<String>,
    pub is_error: bool,
}

pub fn parse_claude_like_line(line: &str) -> ParsedLine {
    let mut out = ParsedLine::default();
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
        return out;
    };
    match v.get("type").and_then(|x| x.as_str()).unwrap_or("") {
        "assistant" => {
            if let Some(arr) = v.pointer("/message/content").and_then(|c| c.as_array()) {
                for item in arr {
                    match item.get("type").and_then(|x| x.as_str()) {
                        Some("text") => {
                            if let Some(tx) = item.get("text").and_then(|x| x.as_str()) {
                                out.events.push(BridgeEvent::Text(tx.to_string()));
                            }
                        }
                        Some("tool_use") => {
                            let name = item.get("name").and_then(|x| x.as_str()).unwrap_or("tool");
                            out.events.push(BridgeEvent::Tool(name.to_string()));
                        }
                        _ => {}
                    }
                }
            }
        }
        "result" => {
            out.is_error = v.get("is_error").and_then(|x| x.as_bool()).unwrap_or(false);
            if let Some(r) = v.get("result").and_then(|x| x.as_str()) {
                out.final_result = Some(r.to_string());
            }
        }
        _ => {}
    }
    out
}

pub fn parse_codex_line(line: &str) -> ParsedLine {
    let mut out = ParsedLine::default();
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
        return out;
    };
    let ty = v.get("type").and_then(|x| x.as_str()).unwrap_or("");
    match ty {
        "item.completed" | "item.started" => {
            let item = v.get("item");
            let it = item.and_then(|i| i.get("type")).and_then(|x| x.as_str()).unwrap_or("");
            if it == "agent_message" && ty == "item.completed" {
                if let Some(tx) = item.and_then(|i| i.get("text")).and_then(|x| x.as_str()) {
                    out.events.push(BridgeEvent::Text(tx.to_string()));
                }
            } else if it == "command_execution" && ty == "item.started" {
                if let Some(c) = item.and_then(|i| i.get("command")).and_then(|x| x.as_str()) {
                    out.events.push(BridgeEvent::Tool(c.chars().take(120).collect()));
                }
            }
        }
        "error" | "turn.failed" => {
            out.is_error = true;
            let msg = v
                .get("message")
                .or_else(|| v.pointer("/error/message"))
                .and_then(|x| x.as_str())
                .unwrap_or("agent error");
            out.events.push(BridgeEvent::Text(format!("[error] {}", msg)));
        }
        _ => {}
    }
    out
}

pub fn parse_stream_line(kind: ExternalAgentKind, line: &str) -> ParsedLine {
    match kind {
        ExternalAgentKind::ClaudeCode | ExternalAgentKind::CursorCli => parse_claude_like_line(line),
        ExternalAgentKind::CodexCli => parse_codex_line(line),
        _ => ParsedLine::default(),
    }
}

// ============================================================================
// ACP (Agent Client Protocol) JSON-RPC 2.0 client state machine
// ============================================================================

fn pick_permission_option(options: &[serde_json::Value], allow: bool) -> Option<String> {
    let want_prefix = if allow { "allow" } else { "reject" };
    // Prefer the narrowest "once" option.
    let mut fallback: Option<String> = None;
    for o in options {
        let kind = o.get("kind").and_then(|x| x.as_str()).unwrap_or("");
        let id = o.get("optionId").and_then(|x| x.as_str()).unwrap_or("");
        if id.is_empty() || !kind.starts_with(want_prefix) {
            continue;
        }
        if kind.ends_with("_once") {
            return Some(id.to_string());
        }
        if fallback.is_none() {
            fallback = Some(id.to_string());
        }
    }
    if allow {
        fallback
    } else {
        fallback
    }
}

struct AcpState {
    cwd: PathBuf,
    prompt: String,
    write_allowed: bool,
    session_id: Option<String>,
    prompt_req_id: u64,
    stop_reason: Option<String>,
    error: Option<String>,
    done: bool,
}

fn acp_send(stdin: &mut ChildStdin, v: &serde_json::Value) -> Result<(), String> {
    let mut s = serde_json::to_string(v).map_err(|e| e.to_string())?;
    s.push('\n');
    stdin
        .write_all(s.as_bytes())
        .and_then(|_| stdin.flush())
        .map_err(|e| format!("ACP write failed: {e}"))
}

impl AcpState {
    fn start(&self, stdin: &mut ChildStdin) -> Result<(), String> {
        acp_send(
            stdin,
            &serde_json::json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": { "protocolVersion": 1, "clientCapabilities": {} }
            }),
        )
    }

    fn handle_line(
        &mut self,
        line: &str,
        stdin: &mut ChildStdin,
        on_event: &mut dyn FnMut(BridgeEvent),
        on_permission: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(), String> {
        let Ok(msg) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
            return Ok(());
        };
        let method = msg.get("method").and_then(|m| m.as_str());
        let id = msg.get("id").cloned();

        match (method, id) {
            // Response to one of our requests
            (None, Some(idv)) => {
                if let Some(e) = msg.get("error") {
                    let m = e.get("message").and_then(|x| x.as_str()).unwrap_or("ACP error");
                    self.error = Some(m.to_string());
                    self.done = true;
                    return Ok(());
                }
                match idv.as_u64() {
                    Some(1) => acp_send(
                        stdin,
                        &serde_json::json!({
                            "jsonrpc": "2.0", "id": 2, "method": "session/new",
                            "params": { "cwd": self.cwd.to_string_lossy(), "mcpServers": [] }
                        }),
                    )?,
                    Some(2) => {
                        let sid = msg
                            .pointer("/result/sessionId")
                            .and_then(|x| x.as_str())
                            .ok_or_else(|| "ACP session/new returned no sessionId".to_string())?
                            .to_string();
                        self.session_id = Some(sid.clone());
                        self.prompt_req_id = 3;
                        on_event(BridgeEvent::Phase("ACP session ready".to_string()));
                        acp_send(
                            stdin,
                            &serde_json::json!({
                                "jsonrpc": "2.0", "id": 3, "method": "session/prompt",
                                "params": {
                                    "sessionId": sid,
                                    "prompt": [ { "type": "text", "text": self.prompt } ]
                                }
                            }),
                        )?;
                    }
                    Some(3) => {
                        self.stop_reason = msg
                            .pointer("/result/stopReason")
                            .and_then(|x| x.as_str())
                            .map(|s| s.to_string());
                        self.done = true;
                    }
                    _ => {}
                }
            }
            // Notification from agent
            (Some("session/update"), None) => {
                let upd = msg.pointer("/params/update");
                let kind = upd
                    .and_then(|u| u.get("sessionUpdate"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("");
                match kind {
                    "agent_message_chunk" => {
                        if let Some(tx) = upd
                            .and_then(|u| u.pointer("/content/text"))
                            .and_then(|x| x.as_str())
                        {
                            on_event(BridgeEvent::Text(tx.to_string()));
                        }
                    }
                    "tool_call" => {
                        let title = upd
                            .and_then(|u| u.get("title"))
                            .and_then(|x| x.as_str())
                            .unwrap_or("tool");
                        on_event(BridgeEvent::Tool(title.to_string()));
                    }
                    _ => {}
                }
            }
            // Request from agent
            (Some(m), Some(idv)) => {
                if m == "session/request_permission" {
                    let title = msg
                        .pointer("/params/toolCall/title")
                        .and_then(|x| x.as_str())
                        .unwrap_or("action");
                    let options = msg
                        .pointer("/params/options")
                        .and_then(|x| x.as_array())
                        .cloned()
                        .unwrap_or_default();
                    // Writes are impossible in read-only mode; never even ask.
                    let allow = self.write_allowed && on_permission(title);
                    let outcome = match pick_permission_option(&options, allow) {
                        Some(opt) => serde_json::json!({ "outcome": "selected", "optionId": opt }),
                        None => serde_json::json!({ "outcome": "cancelled" }),
                    };
                    acp_send(
                        stdin,
                        &serde_json::json!({
                            "jsonrpc": "2.0", "id": idv, "result": { "outcome": outcome }
                        }),
                    )?;
                } else {
                    // We advertise no client capabilities (no fs/terminal): refuse politely.
                    acp_send(
                        stdin,
                        &serde_json::json!({
                            "jsonrpc": "2.0", "id": idv,
                            "error": { "code": -32601, "message": "method not supported by Blaze AI Motion" }
                        }),
                    )?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

// ============================================================================
// Process-group lifecycle
// ============================================================================

fn kill_group(child: &Child, sig: libc::c_int) {
    let pid = child.id() as libc::pid_t;
    if pid > 1 {
        unsafe {
            libc::killpg(pid, sig);
        }
    }
}

fn terminate_group(child: &mut Child) {
    kill_group(child, libc::SIGTERM);
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(1500) {
        if matches!(child.try_wait(), Ok(Some(_))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    // Always SIGKILL the whole group: descendants that ignore SIGTERM must not outlive the leader.
    kill_group(child, libc::SIGKILL);
    let _ = child.wait();
}

fn push_capped(transcript: &mut String, text: &str) {
    if transcript.len() >= MAX_TRANSCRIPT_BYTES {
        return;
    }
    if !transcript.is_empty() && !transcript.ends_with('\n') {
        transcript.push('\n');
    }
    let room = MAX_TRANSCRIPT_BYTES - transcript.len();
    if text.len() <= room {
        transcript.push_str(text);
    } else {
        let mut cut = room;
        while cut > 0 && !text.is_char_boundary(cut) {
            cut -= 1;
        }
        transcript.push_str(&text[..cut]);
        transcript.push_str("\n... [agent output truncated at 256 KiB]");
    }
}

pub fn run_external_agent_stream(
    req: &BridgeRunRequest,
    cancel: &AtomicBool,
    on_event: &mut dyn FnMut(BridgeEvent),
    on_permission: &mut dyn FnMut(&str) -> bool,
) -> Result<BridgeRunOutcome, String> {
    if !req.kind.headless_supported() {
        return Err(t(
            "Bu ajan için belgelenmiş bir arka plan (headless) arayüzü yok; terminalde etkileşimli açın",
            "This agent has no documented headless interface; open it interactively in a terminal",
        )
        .to_string());
    }
    if !req.cwd.is_dir() {
        return Err(format!(
            "{}: {}",
            t("Çalışma dizini bulunamadı", "Working directory not found"),
            req.cwd.display()
        ));
    }
    if req.prompt.trim().is_empty() {
        return Err(t("Boş görev gönderilemez", "Cannot delegate an empty task").to_string());
    }
    let bin = match &req.binary_override {
        Some(p) => p.clone(),
        None => find_binary_in(req.kind.binary_candidates(), &default_search_dirs()).ok_or_else(
            || {
                format!(
                    "{} {}",
                    req.kind.display_name(),
                    t("bu sistemde kurulu değil", "is not installed on this system")
                )
            },
        )?,
    };

    let (argv, stdin_prompt) = build_argv(req.kind, &req.prompt, req.write_allowed);
    let mut cmd = Command::new(&bin);
    cmd.args(&argv)
        .current_dir(&req.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Own session + process group so cancellation reaps the whole tree.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("{} ({}): {}", t("Ajan başlatılamadı", "Could not start agent"), bin.display(), e))?;

    let mut stdin = child.stdin.take().ok_or("agent stdin unavailable")?;
    let stdout = child.stdout.take().ok_or("agent stdout unavailable")?;
    let stderr = child.stderr.take();

    let (tx, rx) = mpsc::channel::<String>();
    let reader = std::thread::spawn(move || {
        let mut br = BufReader::new(stdout);
        loop {
            let mut buf = Vec::new();
            match Read::take(&mut br, MAX_LINE_BYTES as u64).read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if tx.send(String::from_utf8_lossy(&buf).to_string()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    let err_reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        if let Some(mut s) = stderr {
            let _ = Read::take(&mut s, 16 * 1024).read_to_end(&mut b);
        }
        String::from_utf8_lossy(&b).to_string()
    });

    let is_acp = req.kind == ExternalAgentKind::OpenCodeAcp;
    let mut acp = AcpState {
        cwd: req.cwd.clone(),
        prompt: req.prompt.clone(),
        write_allowed: req.write_allowed,
        session_id: None,
        prompt_req_id: 0,
        stop_reason: None,
        error: None,
        done: false,
    };

    let mut stdin_opt: Option<ChildStdin> = None;
    if is_acp {
        if let Err(e) = acp.start(&mut stdin) {
            terminate_group(&mut child);
            return Err(e);
        }
        stdin_opt = Some(stdin);
    } else {
        if let Some(p) = stdin_prompt {
            let _ = stdin.write_all(p.as_bytes());
        }
        drop(stdin); // EOF so CLIs reading the prompt from stdin proceed
    }

    let started = Instant::now();
    let mut last_activity = Instant::now();
    let idle = Duration::from_secs(req.idle_timeout_secs.max(1));
    let hard = Duration::from_secs(req.hard_timeout_secs.max(1));
    let mut transcript = String::new();
    let mut final_result: Option<String> = None;
    let mut cli_error = false;
    let mut outcome = BridgeRunOutcome::default();

    let emit = |ev: BridgeEvent, transcript: &mut String, on_event: &mut dyn FnMut(BridgeEvent)| {
        let ev = match ev {
            BridgeEvent::Text(s) => {
                let r = redact_sensitive_diagnostics(&s);
                push_capped(transcript, &r);
                BridgeEvent::Text(r)
            }
            BridgeEvent::Tool(s) => BridgeEvent::Tool(redact_sensitive_diagnostics(&s)),
            other => other,
        };
        on_event(ev);
    };

    loop {
        if cancel.load(Ordering::Relaxed) {
            outcome.cancelled = true;
            break;
        }
        if started.elapsed() >= hard {
            outcome.timed_out = Some(format!("hard timeout {}s", req.hard_timeout_secs));
            break;
        }
        if last_activity.elapsed() >= idle {
            outcome.timed_out = Some(format!("idle timeout {}s", req.idle_timeout_secs));
            break;
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => {
                last_activity = Instant::now();
                if is_acp {
                    let Some(si) = stdin_opt.as_mut() else { break };
                    let mut evs: Vec<BridgeEvent> = Vec::new();
                    let res = acp.handle_line(
                        &line,
                        si,
                        &mut |e| evs.push(e),
                        on_permission,
                    );
                    for e in evs {
                        emit(e, &mut transcript, on_event);
                    }
                    if let Err(e) = res {
                        terminate_group(&mut child);
                        let _ = reader.join();
                        return Err(e);
                    }
                    if acp.done {
                        break;
                    }
                } else {
                    let p = parse_stream_line(req.kind, &line);
                    cli_error |= p.is_error;
                    for e in p.events {
                        emit(e, &mut transcript, on_event);
                    }
                    if let Some(r) = p.final_result {
                        final_result = Some(redact_sensitive_diagnostics(&r));
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    let abnormal = outcome.cancelled || outcome.timed_out.is_some() || is_acp;
    if abnormal {
        drop(stdin_opt);
        terminate_group(&mut child);
        outcome.exit_code = child.try_wait().ok().flatten().and_then(|s| s.code());
    } else {
        // Normal path: wait for the CLI to exit (bounded).
        let w = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(st)) => {
                    outcome.exit_code = st.code();
                    break;
                }
                Ok(None) if w.elapsed() < Duration::from_secs(5) => {
                    std::thread::sleep(Duration::from_millis(30));
                }
                _ => {
                    terminate_group(&mut child);
                    break;
                }
            }
        }
    }
    let _ = reader.join();
    outcome.stderr_tail = redact_sensitive_diagnostics(err_reader.join().unwrap_or_default().trim());

    if is_acp {
        outcome.stop_reason = acp.stop_reason.clone();
        if let Some(e) = acp.error {
            return Err(format!("ACP: {}", redact_sensitive_diagnostics(&e)));
        }
    }
    outcome.final_text = final_result.unwrap_or(transcript);
    if cli_error && outcome.exit_code.unwrap_or(0) == 0 {
        outcome.exit_code = Some(1);
    }
    Ok(outcome)
}

/// Convenience wrapper for the CLI / headless callers.
pub fn run_external_agent_collect(
    req: &BridgeRunRequest,
    cancel: &AtomicBool,
) -> Result<BridgeRunOutcome, String> {
    run_external_agent_stream(req, cancel, &mut |_| {}, &mut |_| false)
}

// ============================================================================
// CLI: solar-shell coding-bridge [detect|run <backend> [--cwd DIR] [--write] <prompt>] [--json]
// ============================================================================

pub fn run_coding_bridge_cli(args: &[String]) -> Result<(), String> {
    let as_json = args.iter().any(|a| a == "--json");
    let write = args.iter().any(|a| a == "--write");
    let cwd = args
        .windows(2)
        .find(|w| w[0] == "--cwd")
        .map(|w| PathBuf::from(&w[1]));
    let mut pos: Vec<&str> = Vec::new();
    let mut skip = false;
    for a in args.iter().skip(2) {
        if skip {
            skip = false;
            continue;
        }
        if a == "--cwd" {
            skip = true;
            continue;
        }
        if a.starts_with("--") {
            continue;
        }
        pos.push(a.as_str());
    }
    match pos.first().copied().unwrap_or("detect") {
        "detect" => {
            let list = detect_installed_agents();
            if as_json {
                println!("{}", serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?);
            } else {
                for a in list {
                    println!(
                        "{:<14} {:<14} {:<10} {} {}",
                        a.display_name,
                        a.protocol,
                        if a.available { "installed" } else { "missing" },
                        a.version.unwrap_or_default(),
                        a.binary_path.map(|p| p.display().to_string()).unwrap_or_default()
                    );
                }
            }
            Ok(())
        }
        "run" => {
            let backend = pos.get(1).ok_or("Usage: coding-bridge run <backend> [--cwd DIR] [--write] <prompt>")?;
            let kind = ExternalAgentKind::parse_backend(backend)
                .ok_or_else(|| format!("Unknown backend '{}'", backend))?;
            let prompt = pos[2..].join(" ");
            let dir = cwd.unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            let req = BridgeRunRequest::new(kind, &prompt, dir, write);
            let cancel = AtomicBool::new(false);
            let out = run_external_agent_stream(
                &req,
                &cancel,
                &mut |e| {
                    if !as_json {
                        match e {
                            BridgeEvent::Text(s) => println!("{}", s),
                            BridgeEvent::Tool(s) => eprintln!("[tool] {}", s),
                            BridgeEvent::Phase(s) => eprintln!("[{}]", s),
                        }
                    }
                },
                &mut |title| {
                    eprintln!(
                        "[permission denied by CLI policy] {}",
                        redact_sensitive_diagnostics(title)
                    );
                    false
                },
            )?;
            if as_json {
                println!(
                    "{}",
                    serde_json::json!({
                        "final_text": out.final_text, "exit_code": out.exit_code,
                        "cancelled": out.cancelled, "timed_out": out.timed_out,
                        "stop_reason": out.stop_reason
                    })
                );
            }
            Ok(())
        }
        other => Err(format!("Unknown coding-bridge subcommand '{}'. Valid: detect, run", other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write_exec(dir: &Path, name: &str, body: &str) -> PathBuf {
        let p = dir.join(name);
        fs::write(&p, body).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    /// Alive = exists and is not a zombie (orphans may stay zombies when PID 1 never reaps).
    fn pid_alive(pid: i32) -> bool {
        match fs::read_to_string(format!("/proc/{}/stat", pid)) {
            Ok(st) => {
                let after = st.rsplit(')').next().unwrap_or("");
                !after.trim_start().starts_with('Z')
            }
            Err(_) => false,
        }
    }

    #[test]
    fn argv_mapping_is_read_only_by_default_and_prompt_is_never_a_flag() {
        let (a, stdin) = build_argv(ExternalAgentKind::ClaudeCode, "--dangerous", false);
        assert!(a.windows(2).any(|w| w[0] == "--permission-mode" && w[1] == "plan"));
        assert_eq!(stdin.as_deref(), Some("--dangerous"));
        assert!(!a.iter().any(|x| x.contains("dangerous")));
        let (a, _) = build_argv(ExternalAgentKind::ClaudeCode, "x", true);
        assert!(a.iter().any(|x| x == "acceptEdits"));

        let (a, _) = build_argv(ExternalAgentKind::CodexCli, "x", false);
        assert!(a.windows(2).any(|w| w[0] == "--sandbox" && w[1] == "read-only"));
        let (a, _) = build_argv(ExternalAgentKind::CodexCli, "x", true);
        assert!(a.iter().any(|x| x == "workspace-write"));
        assert!(!a.iter().any(|x| x.contains("danger")));

        let (a, _) = build_argv(ExternalAgentKind::CursorCli, "--force", false);
        assert!(!a.iter().any(|x| x == "--force"));
        assert!(a.last().unwrap().starts_with("Task: "));
        let (a, _) = build_argv(ExternalAgentKind::CursorCli, "x", true);
        assert!(a.iter().any(|x| x == "--force"));

        assert!(!ExternalAgentKind::Antigravity.headless_supported());
        assert_eq!(ExternalAgentKind::parse_backend("Cursor-Agent"), Some(ExternalAgentKind::CursorCli));
        assert_eq!(ExternalAgentKind::parse_backend("nope"), None);
    }

    #[test]
    fn ndjson_parsers_handle_claude_cursor_and_codex_streams() {
        let p = parse_claude_like_line(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Merhaba"},{"type":"tool_use","name":"Edit"}]}}"#,
        );
        assert_eq!(
            p.events,
            vec![BridgeEvent::Text("Merhaba".into()), BridgeEvent::Tool("Edit".into())]
        );
        let r = parse_claude_like_line(r#"{"type":"result","result":"bitti","is_error":false}"#);
        assert_eq!(r.final_result.as_deref(), Some("bitti"));
        assert!(!r.is_error);
        assert!(parse_claude_like_line("garbage").events.is_empty());

        let c = parse_codex_line(r#"{"type":"item.completed","item":{"type":"agent_message","text":"hi"}}"#);
        assert_eq!(c.events, vec![BridgeEvent::Text("hi".into())]);
        let c = parse_codex_line(r#"{"type":"item.started","item":{"type":"command_execution","command":"ls"}}"#);
        assert_eq!(c.events, vec![BridgeEvent::Tool("ls".into())]);
        assert!(parse_codex_line(r#"{"type":"error","message":"boom"}"#).is_error);
    }

    #[test]
    fn detection_finds_executables_and_reports_versions_and_missing() {
        let tmp = tempfile::tempdir().unwrap();
        write_exec(tmp.path(), "claude", "#!/bin/sh\necho 'claude 9.9.9'\n");
        let list = detect_installed_agents_in(&[tmp.path().to_path_buf()]);
        let c = list.iter().find(|a| a.kind == ExternalAgentKind::ClaudeCode).unwrap();
        assert!(c.available);
        assert_eq!(c.version.as_deref(), Some("claude 9.9.9"));
        let o = list.iter().find(|a| a.kind == ExternalAgentKind::OpenCodeAcp).unwrap();
        assert!(!o.available && o.version.is_none());
        let agy = list.iter().find(|a| a.kind == ExternalAgentKind::Antigravity).unwrap();
        assert!(!agy.headless);
    }

    #[test]
    fn claude_stream_runs_with_stdin_prompt_redacts_secrets_and_uses_result() {
        let tmp = tempfile::tempdir().unwrap();
        let argv_file = tmp.path().join("argv.txt");
        let stdin_file = tmp.path().join("stdin.txt");
        let body = format!(
            "#!/bin/sh\necho \"$@\" > {}\ncat > {}\n\
             echo '{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"token ghp_abcdefghijklmnop1234 ok\"}}]}}}}'\n\
             echo '{{\"type\":\"result\",\"result\":\"FINAL ANSWER\",\"is_error\":false}}'\n",
            argv_file.display(),
            stdin_file.display()
        );
        let bin = write_exec(tmp.path(), "fake-claude", &body);
        let mut req = BridgeRunRequest::new(ExternalAgentKind::ClaudeCode, "fix the bug", tmp.path().to_path_buf(), false);
        req.binary_override = Some(bin);
        let cancel = AtomicBool::new(false);
        let mut texts = Vec::new();
        let out = run_external_agent_stream(
            &req,
            &cancel,
            &mut |e| {
                if let BridgeEvent::Text(s) = e {
                    texts.push(s)
                }
            },
            &mut |_| false,
        )
        .unwrap();
        assert_eq!(out.final_text, "FINAL ANSWER");
        assert_eq!(out.exit_code, Some(0));
        assert!(texts[0].contains("[REDACTED_TOKEN]") && !texts[0].contains("ghp_abcdefgh"));
        assert_eq!(fs::read_to_string(&stdin_file).unwrap(), "fix the bug");
        let argv = fs::read_to_string(&argv_file).unwrap();
        assert!(argv.contains("--permission-mode plan"));
        assert!(!argv.contains("fix the bug"));
    }

    #[test]
    fn codex_stream_accumulates_agent_messages() {
        let tmp = tempfile::tempdir().unwrap();
        let body = "#!/bin/sh\ncat >/dev/null\n\
            echo '{\"type\":\"item.started\",\"item\":{\"type\":\"command_execution\",\"command\":\"cargo test\"}}'\n\
            echo '{\"type\":\"item.completed\",\"item\":{\"type\":\"agent_message\",\"text\":\"Testler gecti\"}}'\n\
            echo '{\"type\":\"turn.completed\"}'\n";
        let bin = write_exec(tmp.path(), "fake-codex", body);
        let mut req = BridgeRunRequest::new(ExternalAgentKind::CodexCli, "run tests", tmp.path().to_path_buf(), true);
        req.binary_override = Some(bin);
        let mut tools = Vec::new();
        let out = run_external_agent_stream(
            &req,
            &AtomicBool::new(false),
            &mut |e| {
                if let BridgeEvent::Tool(s) = e {
                    tools.push(s)
                }
            },
            &mut |_| false,
        )
        .unwrap();
        assert_eq!(out.final_text, "Testler gecti");
        assert_eq!(tools, vec!["cargo test".to_string()]);
    }

    const FAKE_ACP: &str = r#"#!/usr/bin/python3
import sys, json
def send(o):
    sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
prompt_id = None
for line in sys.stdin:
    m = json.loads(line)
    meth = m.get("method")
    if meth == "initialize":
        send({"jsonrpc":"2.0","id":m["id"],"result":{"protocolVersion":1,"agentCapabilities":{}}})
    elif meth == "session/new":
        send({"jsonrpc":"2.0","id":m["id"],"result":{"sessionId":"s1"}})
    elif meth == "session/prompt":
        prompt_id = m["id"]
        send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hello "}}}})
        send({"jsonrpc":"2.0","id":99,"method":"session/request_permission","params":{"sessionId":"s1","toolCall":{"title":"Edit main.rs"},"options":[{"optionId":"a1","kind":"allow_once","name":"Allow"},{"optionId":"r1","kind":"reject_once","name":"Reject"}]}})
    elif m.get("id") == 99 and "result" in m:
        o = m["result"]["outcome"]
        send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"chosen=%s" % o.get("optionId")}}}})
        send({"jsonrpc":"2.0","id":prompt_id,"result":{"stopReason":"end_turn"}})
        break
"#;

    fn run_acp(write_allowed: bool, approve: bool) -> (BridgeRunOutcome, Vec<String>) {
        let tmp = tempfile::tempdir().unwrap();
        let bin = write_exec(tmp.path(), "fake-opencode", FAKE_ACP);
        let mut req = BridgeRunRequest::new(ExternalAgentKind::OpenCodeAcp, "refactor", tmp.path().to_path_buf(), write_allowed);
        req.binary_override = Some(bin);
        let mut asked = Vec::new();
        let out = run_external_agent_stream(
            &req,
            &AtomicBool::new(false),
            &mut |_| {},
            &mut |title| {
                asked.push(title.to_string());
                approve
            },
        )
        .unwrap();
        (out, asked)
    }

    #[test]
    fn acp_permission_request_is_approved_denied_or_never_asked_in_read_only() {
        let (out, asked) = run_acp(true, true);
        assert_eq!(out.final_text, "hello \nchosen=a1");
        assert_eq!(out.stop_reason.as_deref(), Some("end_turn"));
        assert_eq!(asked, vec!["Edit main.rs".to_string()]);

        let (out, asked) = run_acp(true, false);
        assert!(out.final_text.contains("chosen=r1"));
        assert_eq!(asked.len(), 1);

        // Read-only / plan mode: the user is never even asked and the write is rejected.
        let (out, asked) = run_acp(false, true);
        assert!(out.final_text.contains("chosen=r1"));
        assert!(asked.is_empty());
    }

    #[test]
    fn cancellation_kills_the_whole_process_group() {
        let tmp = tempfile::tempdir().unwrap();
        let pidfile = tmp.path().join("child.pid");
        let body = format!(
            "#!/bin/sh\ncat >/dev/null &\nsleep 60 &\necho $! > {}\nwait\n",
            pidfile.display()
        );
        let bin = write_exec(tmp.path(), "fake-hang", &body);
        let mut req = BridgeRunRequest::new(ExternalAgentKind::CodexCli, "x", tmp.path().to_path_buf(), false);
        req.binary_override = Some(bin);
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            c2.store(true, Ordering::Relaxed);
        });
        let t0 = Instant::now();
        let out = run_external_agent_stream(&req, &cancel, &mut |_| {}, &mut |_| false).unwrap();
        assert!(out.cancelled);
        assert!(t0.elapsed() < Duration::from_secs(6), "cancel must be prompt");
        let pid: i32 = fs::read_to_string(&pidfile).unwrap().trim().parse().unwrap();
        let mut dead = false;
        for _ in 0..60 {
            if !pid_alive(pid) {
                dead = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(dead, "background child of the agent must be reaped");
    }

    #[test]
    fn idle_timeout_stops_a_silent_agent() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = write_exec(tmp.path(), "fake-silent", "#!/bin/sh\nsleep 30\n");
        let mut req = BridgeRunRequest::new(ExternalAgentKind::ClaudeCode, "x", tmp.path().to_path_buf(), false);
        req.binary_override = Some(bin);
        req.idle_timeout_secs = 1;
        let t0 = Instant::now();
        let out = run_external_agent_collect(&req, &AtomicBool::new(false)).unwrap();
        assert!(out.timed_out.as_deref().unwrap_or("").contains("idle"));
        assert!(t0.elapsed() < Duration::from_secs(8));
    }

    #[test]
    fn login_hints_are_plain_commands_without_shell_metacharacters() {
        for k in ExternalAgentKind::ALL {
            let h = k.login_hint();
            assert!(
                !h.contains(['(', ')', ';', '&', '|', '$', '`']),
                "login hint for {:?} must be a bare shell-safe command: {}",
                k,
                h
            );
        }
    }

    #[test]
    fn invalid_requests_fail_cleanly() {
        let tmp = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let agy = BridgeRunRequest::new(ExternalAgentKind::Antigravity, "x", tmp.path().to_path_buf(), false);
        assert!(run_external_agent_collect(&agy, &cancel).is_err());
        let bad_dir = BridgeRunRequest::new(ExternalAgentKind::CodexCli, "x", tmp.path().join("nope"), false);
        assert!(run_external_agent_collect(&bad_dir, &cancel).is_err());
        let empty = BridgeRunRequest::new(ExternalAgentKind::CodexCli, "   ", tmp.path().to_path_buf(), false);
        assert!(run_external_agent_collect(&empty, &cancel).is_err());
    }
}
