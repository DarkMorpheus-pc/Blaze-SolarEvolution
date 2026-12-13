// ==============================================================================
// Blaze AI Motion — Real-Time SSE/NDJSON Token Streaming & Background Task Runner
// - Live token streaming via `/usr/bin/curl -sSN` across Gemini, OpenAI, Anthropic, Ollama
// - Smart LiveTagStreamFilter suppresses raw internal protocol tags during live typing
// - Thread-safe BgTaskRegistry streams live stdout/stderr for running & completed commands
// ==============================================================================

use crate::agent_tools::validate_safe_command_proposal;
use crate::blazeai::ChatCompletionOutcome;
use crate::workspace_agent::{
    localize_safety_shield_reason, AgentToolStepLog, ChangedFileDiff,
};
use chrono::Local;
use solar_common::{t, BlazeAiProvider};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX_TASK_OUTPUT_LINES: usize = 280;
const MAX_TASK_HISTORY: usize = 24;
const MAX_CMD_OUTPUT_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BgTaskSnapshot {
    pub id: u64,
    pub title: String,
    pub command: String,
    pub cwd: String,
    pub running: bool,
    pub exit_code: Option<i32>,
    pub started_at: String,
    pub elapsed_secs: u64,
    pub output_lines: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum LiveTurnEvent {
    PhaseChanged(String),
    ThinkingDelta(String),
    AnswerDelta(String),
    AnswerReset,
    StepUpdated(AgentToolStepLog),
    FileChanged(ChangedFileDiff),
    BgTaskUpdated(BgTaskSnapshot),
    Completed(Result<ChatCompletionOutcome, String>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamChunk {
    pub answer_delta: String,
    pub thinking_delta: String,
    pub done: bool,
    pub error: Option<String>,
}

struct BgTaskRecord {
    id: u64,
    title: String,
    command: String,
    cwd: String,
    running: bool,
    exit_code: Option<i32>,
    started_at: String,
    started_instant: Instant,
    finished_elapsed_secs: Option<u64>,
    output_lines: VecDeque<String>,
    cancel_flag: Arc<AtomicBool>,
}

impl BgTaskRecord {
    fn snapshot(&self) -> BgTaskSnapshot {
        let elapsed_secs = self
            .finished_elapsed_secs
            .unwrap_or_else(|| self.started_instant.elapsed().as_secs());
        BgTaskSnapshot {
            id: self.id,
            title: self.title.clone(),
            command: self.command.clone(),
            cwd: self.cwd.clone(),
            running: self.running,
            exit_code: self.exit_code,
            started_at: self.started_at.clone(),
            elapsed_secs,
            output_lines: self.output_lines.iter().cloned().collect(),
        }
    }
}

pub struct BgTaskRegistry {
    next_id: AtomicU64,
    tasks: Mutex<VecDeque<BgTaskRecord>>,
}

impl BgTaskRegistry {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            tasks: Mutex::new(VecDeque::new()),
        }
    }

    pub fn list_snapshots(&self) -> Vec<BgTaskSnapshot> {
        let guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        guard.iter().map(BgTaskRecord::snapshot).collect()
    }

    pub fn running_count(&self) -> usize {
        let guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        guard.iter().filter(|t| t.running).count()
    }

    pub fn cancel_task(&self, id: u64) -> bool {
        let guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(rec) = guard.iter().find(|t| t.id == id && t.running) {
            rec.cancel_flag.store(true, Ordering::Relaxed);
            return true;
        }
        false
    }

    fn start_record(&self, title: &str, command: &str, cwd: &Path) -> (u64, Arc<AtomicBool>, BgTaskSnapshot) {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let rec = BgTaskRecord {
            id,
            title: title.trim().to_string(),
            command: command.trim().to_string(),
            cwd: cwd.display().to_string(),
            running: true,
            exit_code: None,
            started_at: Local::now().format("%H:%M:%S").to_string(),
            started_instant: Instant::now(),
            finished_elapsed_secs: None,
            output_lines: VecDeque::new(),
            cancel_flag: cancel_flag.clone(),
        };
        let snap = rec.snapshot();
        let mut guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        guard.push_front(rec);
        while guard.len() > MAX_TASK_HISTORY {
            guard.pop_back();
        }
        (id, cancel_flag, snap)
    }

    fn append_line(&self, id: u64, line: String) -> Option<BgTaskSnapshot> {
        let mut guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        let rec = guard.iter_mut().find(|t| t.id == id)?;
        rec.output_lines.push_back(line);
        while rec.output_lines.len() > MAX_TASK_OUTPUT_LINES {
            rec.output_lines.pop_front();
        }
        Some(rec.snapshot())
    }

    fn finish_record(&self, id: u64, exit_code: Option<i32>) -> Option<BgTaskSnapshot> {
        let mut guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        let rec = guard.iter_mut().find(|t| t.id == id)?;
        rec.running = false;
        rec.exit_code = exit_code;
        rec.finished_elapsed_secs = Some(rec.started_instant.elapsed().as_secs());
        Some(rec.snapshot())
    }

    /// Runs a command with live line-by-line output streaming into the registry,
    /// wall-clock timeout enforcement, and user cancel support.
    pub fn run_tracked_command(
        &self,
        title: &str,
        command: &str,
        cwd: &Path,
        timeout_secs: u64,
        on_update: Option<&(dyn Fn(BgTaskSnapshot) + Send + Sync)>,
    ) -> Result<String, String> {
        validate_safe_command_proposal(command).map_err(localize_safety_shield_reason)?;
        let (task_id, cancel_flag, start_snap) = self.start_record(title, command, cwd);
        if let Some(cb) = on_update {
            cb(start_snap);
        }

        // Merge stderr into stdout via `2>&1` so output preserves natural chronological order
        let wrapped = format!("({}) 2>&1", command);
        let mut child = match Command::new("/usr/bin/bash")
            .args(["-lc", &wrapped])
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                if let Some(s) = self.finish_record(task_id, Some(-1)) {
                    if let Some(cb) = on_update {
                        cb(s);
                    }
                }
                return Err(format!(
                    "{}: {}",
                    t("Komut başlatılamadı", "Could not start command"),
                    e
                ));
            }
        };

        let stdout = child.stdout.take();
        let collected = Arc::new(Mutex::new(String::new()));
        let collected_bg = collected.clone();
        let reader_handle = stdout.map(|out| {
            let registry_ptr = self as *const BgTaskRegistry as usize;
            // Safety: reader thread is strictly joined before `run_tracked_command` returns.
            std::thread::spawn(move || {
                let reader = BufReader::new(out);
                for line in reader.lines().map_while(Result::ok) {
                    let reg = unsafe { &*(registry_ptr as *const BgTaskRegistry) };
                    let _ = reg.append_line(task_id, line.clone());
                    let mut buf = collected_bg.lock().unwrap_or_else(|e| e.into_inner());
                    if buf.len() < MAX_CMD_OUTPUT_BYTES {
                        if !buf.is_empty() {
                            buf.push('\n');
                        }
                        buf.push_str(&line);
                    }
                }
            })
        });

        let start = Instant::now();
        let timeout = Duration::from_secs(timeout_secs.max(1));
        let mut last_emit = Instant::now();
        let mut timed_out = false;
        let mut cancelled = false;

        let exit_status = loop {
            if cancel_flag.load(Ordering::Relaxed) {
                cancelled = true;
                let _ = child.kill();
                break child.wait().ok();
            }
            match child.try_wait() {
                Ok(Some(st)) => break Some(st),
                Ok(None) => {
                    if start.elapsed() >= timeout {
                        timed_out = true;
                        let _ = child.kill();
                        break child.wait().ok();
                    }
                    if last_emit.elapsed() >= Duration::from_millis(220) {
                        if let Some(cb) = on_update {
                            if let Some(snap) = self
                                .list_snapshots()
                                .into_iter()
                                .find(|s| s.id == task_id)
                            {
                                cb(snap);
                            }
                        }
                        last_emit = Instant::now();
                    }
                    std::thread::sleep(Duration::from_millis(35));
                }
                Err(_) => break None,
            }
        };

        if let Some(h) = reader_handle {
            let _ = h.join();
        }

        let rc = exit_status.and_then(|s| s.code()).unwrap_or(-1);
        if let Some(done_snap) = self.finish_record(task_id, Some(rc)) {
            if let Some(cb) = on_update {
                cb(done_snap);
            }
        }

        if cancelled {
            return Err(t(
                "Komut kullanıcı tarafından durduruldu",
                "Command was stopped by the user",
            )
            .to_string());
        }
        if timed_out {
            return Err(format!(
                "{} ({}s)",
                t("Komut zaman aşımına uğradı", "Command timed out"),
                timeout_secs
            ));
        }

        let raw_combined = collected.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let (combined, _) =
            crate::sysdebug::truncate_utf8_capped(&raw_combined, MAX_CMD_OUTPUT_BYTES);
        Ok(format!(
            "{}: {}\n{}",
            t("Çıkış kodu", "Exit code"),
            rc,
            combined
        ))
    }
}

static GLOBAL_BG_TASKS: OnceLock<BgTaskRegistry> = OnceLock::new();

pub fn global_bg_tasks() -> &'static BgTaskRegistry {
    GLOBAL_BG_TASKS.get_or_init(BgTaskRegistry::new)
}

// =============================================================================
// Provider SSE / NDJSON Stream Line Parsers
// =============================================================================

pub fn parse_stream_line(provider: BlazeAiProvider, raw_line: &str) -> Option<StreamChunk> {
    match provider {
        BlazeAiProvider::Gemini => parse_gemini_sse_line(raw_line),
        BlazeAiProvider::OpenAi | BlazeAiProvider::OpenAiCompatible => {
            parse_openai_sse_line(raw_line)
        }
        BlazeAiProvider::Anthropic => parse_anthropic_sse_line(raw_line),
        BlazeAiProvider::Ollama => parse_ollama_ndjson_line(raw_line),
    }
}

pub fn parse_gemini_sse_line(raw_line: &str) -> Option<StreamChunk> {
    let trimmed = raw_line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') {
        return None;
    }
    let payload = trimmed.strip_prefix("data:").map(|s| s.trim()).unwrap_or(trimmed);
    if payload == "[DONE]" {
        return Some(StreamChunk {
            done: true,
            ..Default::default()
        });
    }
    let val: serde_json::Value = serde_json::from_str(payload).ok()?;
    if let Some(err) = val
        .get("error")
        .and_then(|e| e.get("message").or(Some(e)))
        .and_then(|m| m.as_str())
    {
        return Some(StreamChunk {
            error: Some(err.to_string()),
            done: true,
            ..Default::default()
        });
    }
    let parts = val
        .get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())?;

    let mut chunk = StreamChunk::default();
    for p in parts {
        let Some(txt) = p.get("text").and_then(|t| t.as_str()) else {
            continue;
        };
        if p.get("thought").and_then(|v| v.as_bool()).unwrap_or(false) {
            chunk.thinking_delta.push_str(txt);
        } else {
            chunk.answer_delta.push_str(txt);
        }
    }
    if chunk.answer_delta.is_empty() && chunk.thinking_delta.is_empty() {
        return None;
    }
    Some(chunk)
}

pub fn parse_openai_sse_line(raw_line: &str) -> Option<StreamChunk> {
    let trimmed = raw_line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') {
        return None;
    }
    let payload = trimmed.strip_prefix("data:")?.trim();
    if payload == "[DONE]" {
        return Some(StreamChunk {
            done: true,
            ..Default::default()
        });
    }
    let val: serde_json::Value = serde_json::from_str(payload).ok()?;
    if let Some(err) = val
        .get("error")
        .and_then(|e| e.get("message").or(Some(e)))
        .and_then(|m| m.as_str())
    {
        return Some(StreamChunk {
            error: Some(err.to_string()),
            done: true,
            ..Default::default()
        });
    }
    let delta = val
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .and_then(|c| c.get("delta"))?;

    let mut chunk = StreamChunk::default();
    if let Some(r) = delta
        .get("reasoning_content")
        .or_else(|| delta.get("reasoning"))
        .and_then(|v| v.as_str())
    {
        chunk.thinking_delta.push_str(r);
    }
    if let Some(c) = delta.get("content").and_then(|v| v.as_str()) {
        chunk.answer_delta.push_str(c);
    }
    if chunk.answer_delta.is_empty() && chunk.thinking_delta.is_empty() {
        return None;
    }
    Some(chunk)
}

pub fn parse_anthropic_sse_line(raw_line: &str) -> Option<StreamChunk> {
    let trimmed = raw_line.trim();
    if trimmed.is_empty() || trimmed.starts_with("event:") || trimmed.starts_with(':') {
        return None;
    }
    let payload = trimmed.strip_prefix("data:")?.trim();
    let val: serde_json::Value = serde_json::from_str(payload).ok()?;
    let ev_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if ev_type == "message_stop" {
        return Some(StreamChunk {
            done: true,
            ..Default::default()
        });
    }
    if ev_type == "error" {
        let msg = val
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("Anthropic stream error");
        return Some(StreamChunk {
            error: Some(msg.to_string()),
            done: true,
            ..Default::default()
        });
    }
    if ev_type == "content_block_delta" {
        let delta = val.get("delta")?;
        let d_type = delta.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let mut chunk = StreamChunk::default();
        if d_type == "text_delta" {
            if let Some(txt) = delta.get("text").and_then(|t| t.as_str()) {
                chunk.answer_delta.push_str(txt);
            }
        } else if d_type == "thinking_delta" {
            if let Some(txt) = delta.get("thinking").and_then(|t| t.as_str()) {
                chunk.thinking_delta.push_str(txt);
            }
        }
        if !chunk.answer_delta.is_empty() || !chunk.thinking_delta.is_empty() {
            return Some(chunk);
        }
    }
    None
}

pub fn parse_ollama_ndjson_line(raw_line: &str) -> Option<StreamChunk> {
    let trimmed = raw_line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let val: serde_json::Value = serde_json::from_str(trimmed).ok()?;
    if let Some(err) = val.get("error").and_then(|e| e.as_str()) {
        return Some(StreamChunk {
            error: Some(err.to_string()),
            done: true,
            ..Default::default()
        });
    }
    let mut chunk = StreamChunk {
        done: val.get("done").and_then(|d| d.as_bool()).unwrap_or(false),
        ..Default::default()
    };
    if let Some(msg) = val.get("message") {
        if let Some(th) = msg.get("thinking").and_then(|v| v.as_str()) {
            chunk.thinking_delta.push_str(th);
        }
        if let Some(txt) = msg.get("content").and_then(|v| v.as_str()) {
            chunk.answer_delta.push_str(txt);
        }
    }
    if chunk.answer_delta.is_empty() && chunk.thinking_delta.is_empty() && !chunk.done {
        return None;
    }
    Some(chunk)
}

// =============================================================================
// Live Tag Stream Filter (Hides Raw Internal Protocol Tags While Typing Live)
// =============================================================================

const INTERNAL_STREAM_TAG_PREFIXES: &[&str] = &[
    "[DOSYA_OKU:",
    "[DOSYA_YAZ:",
    "[DOSYA_DUZENLE:",
    "[DIZIN_LISTELE:",
    "[KOD_ARA:",
    "[KOMUT_CALISTIR:",
    "[KOMUT_ONER:",
    "[TARAYICI:",
    "[WEB_OKU:",
    "[WEB_ARA:",
    "[WEB_SEARCH:",
    "[SORU_SOR:",
    "[GRILL_ME:",
    "[ASK_QUESTION:",
    "[PLAN_OLUSTUR:",
    "[OGREN:",
    "[KARAKTER_OGREN:",
    "[CHAR_LEARN:",
    "[EVOLVE:",
    "[YETENEK_OGREN:",
    "[SKILL_LEARN:",
    "[HAFIZA:",
    "[MEMORY:",
    "[SOHBET_ARA:",
    "[CHAT_SEARCH:",
    "[READ_FILE:",
    "[WRITE_FILE:",
    "[EDIT_FILE:",
    "[LIST_DIR:",
    "[SEARCH_CODE:",
    "[RUN_COMMAND:",
    "[BROWSER:",
    "[LINK:",
    "[SISTEM_TESHIS:",
    "[SYS_DEBUG:",
    "[GIT_DURUM:",
    "[GIT_INSPECT:",
    "[TEST_CALISTIR:",
    "[RUN_TESTS:",
    "[MCP_ARAC:",
    "[MCP_TOOL:",
    "[AJAN_DELEGE:",
    "[DELEGATE_AGENT:",
];

const BLOCK_CLOSE_TAGS: &[(&str, &str)] = &[
    ("[DOSYA_YAZ:", "[/DOSYA_YAZ]"),
    ("[WRITE_FILE:", "[/WRITE_FILE]"),
    ("[DOSYA_DUZENLE:", "[/DOSYA_DUZENLE]"),
    ("[EDIT_FILE:", "[/EDIT_FILE]"),
    ("[KOMUT_CALISTIR:", "[/KOMUT_CALISTIR]"),
    ("[RUN_COMMAND:", "[/RUN_COMMAND]"),
    ("[SORU_SOR:", "[/SORU_SOR]"),
    ("[GRILL_ME:", "[/GRILL_ME]"),
    ("[ASK_QUESTION:", "[/ASK_QUESTION]"),
    ("[PLAN_OLUSTUR:", "[/PLAN_OLUSTUR]"),
];

/// Incrementally filters streaming tokens so internal `[TAG: ...]` protocol markers
/// never flicker on screen while normal prose types smoothly word-by-word.
#[derive(Debug, Default)]
pub struct LiveTagStreamFilter {
    pending: String,
    suppress_until_close: Option<&'static str>,
}

impl LiveTagStreamFilter {
    pub fn push(&mut self, delta: &str) -> String {
        self.pending.push_str(delta);
        let mut visible = String::new();

        loop {
            if let Some(close_tag) = self.suppress_until_close {
                let upper = self.pending.to_ascii_uppercase();
                if let Some(pos) = upper.find(close_tag) {
                    self.pending.drain(..pos + close_tag.len());
                    self.suppress_until_close = None;
                    continue;
                }
                // Keep only tail enough to detect split close tag
                if self.pending.len() > close_tag.len() + 8 {
                    let mut drain_to = self.pending.len() - close_tag.len();
                    while drain_to > 0 && !self.pending.is_char_boundary(drain_to) {
                        drain_to -= 1;
                    }
                    self.pending.drain(..drain_to);
                }
                break;
            }

            let Some(br_idx) = self.pending.find('[') else {
                visible.push_str(&self.pending);
                self.pending.clear();
                break;
            };

            if br_idx > 0 {
                visible.push_str(&self.pending[..br_idx]);
                self.pending.drain(..br_idx);
            }

            let upper = self.pending.to_ascii_uppercase();
            // Check if this starts a multi-line block tag
            if let Some((_, close_tag)) = BLOCK_CLOSE_TAGS
                .iter()
                .find(|(open, _)| upper.starts_with(open))
            {
                self.suppress_until_close = Some(close_tag);
                continue;
            }

            // Check if this starts a single-bracket internal tag
            if INTERNAL_STREAM_TAG_PREFIXES
                .iter()
                .any(|p| upper.starts_with(p))
            {
                if let Some(end_br) = self.pending.find(']') {
                    self.pending.drain(..=end_br);
                    continue;
                }
                // Wait for closing `]`
                break;
            }

            // Check if `self.pending` could still be a prefix of any internal tag
            let maybe_tag = INTERNAL_STREAM_TAG_PREFIXES
                .iter()
                .any(|p| p.starts_with(&upper));
            if maybe_tag && self.pending.len() < 20 {
                break;
            }

            // Ordinary bracket (e.g. markdown `[link](url)` or array `[0]`) -> emit `[` and continue
            visible.push('[');
            self.pending.drain(..1);
        }

        visible
    }

    pub fn flush(&mut self) -> String {
        if self.suppress_until_close.is_some() {
            self.pending.clear();
            self.suppress_until_close = None;
            return String::new();
        }
        let upper = self.pending.to_ascii_uppercase();
        if INTERNAL_STREAM_TAG_PREFIXES
            .iter()
            .any(|p| upper.starts_with(p))
        {
            self.pending.clear();
            return String::new();
        }
        std::mem::take(&mut self.pending)
    }
}

/// Executes a streaming HTTP POST using `/usr/bin/curl -sSN -K -` and invokes `on_chunk`
/// incrementally for every parsed SSE/NDJSON event. Returns `(http_status, answer, thinking, raw_err_body)`.
pub fn execute_curl_stream_post(
    provider: BlazeAiProvider,
    curl_config_stdin: &str,
    timeout_secs: &str,
    mut on_chunk: impl FnMut(&StreamChunk),
) -> Result<(u16, String, String, String), String> {
    let mut curl_args: Vec<&str> = vec!["-sSN", "--connect-timeout", "10"];
    if provider == BlazeAiProvider::Ollama {
        // Local models stream tokens while thinking/generating; abort only if the stream stalls
        // completely for 90s (speed-time) or exceeds the generous total ceiling.
        curl_args.extend(["--speed-time", "90", "--speed-limit", "1", "--max-time", timeout_secs]);
    } else {
        curl_args.extend(["--max-time", timeout_secs]);
    }
    curl_args.extend(["-K", "-"]);

    let mut child = Command::new("/usr/bin/curl")
        .args(&curl_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {}", t("curl başlatılamadı", "Failed to start curl"), e))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(curl_config_stdin.as_bytes());
    }

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "curl stdout pipe unavailable".to_string())?;
    let reader = BufReader::new(stdout);

    let mut answer_acc = String::new();
    let mut thinking_acc = String::new();
    let mut raw_lines = String::new();
    let mut status_code: u16 = 0;

    for line in reader.lines().map_while(Result::ok) {
        if let Some(code_str) = line.trim().strip_prefix("__BLAZEAI_HTTP_STATUS:") {
            status_code = code_str.trim().parse::<u16>().unwrap_or(0);
            continue;
        }
        if raw_lines.len() < 16384 {
            raw_lines.push_str(&line);
            raw_lines.push('\n');
        }
        if let Some(chunk) = parse_stream_line(provider, &line) {
            if !chunk.thinking_delta.is_empty() {
                thinking_acc.push_str(&chunk.thinking_delta);
            }
            if !chunk.answer_delta.is_empty() {
                answer_acc.push_str(&chunk.answer_delta);
            }
            on_chunk(&chunk);
        }
    }

    let out = child
        .wait_with_output()
        .map_err(|e| format!("{}: {}", t("API bağlantı hatası", "API connection error"), e))?;
    if !out.status.success() && status_code == 0 {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("curl exit {:?}", out.status.code())
        } else {
            stderr
        });
    }

    Ok((status_code, answer_acc, thinking_acc, raw_lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_four_provider_stream_formats() {
        let g = parse_gemini_sse_line(
            r#"data: {"candidates":[{"content":{"parts":[{"text":"Merhaba ","thought":false}]}}]}"#,
        )
        .unwrap();
        assert_eq!(g.answer_delta, "Merhaba ");
        assert!(g.thinking_delta.is_empty());

        let g_th = parse_gemini_sse_line(
            r#"data: {"candidates":[{"content":{"parts":[{"text":"analiz...","thought":true}]}}]}"#,
        )
        .unwrap();
        assert_eq!(g_th.thinking_delta, "analiz...");

        let o = parse_openai_sse_line(
            r#"data: {"choices":[{"delta":{"content":"dunya","reasoning_content":"dus"}}]}"#,
        )
        .unwrap();
        assert_eq!(o.answer_delta, "dunya");
        assert_eq!(o.thinking_delta, "dus");
        assert!(parse_openai_sse_line("data: [DONE]").unwrap().done);

        let a = parse_anthropic_sse_line(
            r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"selam"}}"#,
        )
        .unwrap();
        assert_eq!(a.answer_delta, "selam");

        let ol = parse_ollama_ndjson_line(
            r#"{"message":{"role":"assistant","content":"Blaze","thinking":"hmm"},"done":false}"#,
        )
        .unwrap();
        assert_eq!(ol.answer_delta, "Blaze");
        assert_eq!(ol.thinking_delta, "hmm");
        assert!(!ol.done);
    }

    #[test]
    fn live_tag_filter_suppresses_internal_tags_and_preserves_markdown_brackets() {
        let mut f = LiveTagStreamFilter::default();
        let mut out = String::new();
        for tok in [
            "Tamam, ",
            "[DOSYA",
            "_OKU: Cargo.toml]",
            " inceledim [link](https://x) ve ",
            "[SORU_SOR: Test]\nSoru: A mi?\n- A\n[/SORU_",
            "SOR] bitti.",
        ] {
            out.push_str(&f.push(tok));
        }
        out.push_str(&f.flush());
        assert_eq!(out, "Tamam,  inceledim [link](https://x) ve  bitti.");
    }

    #[test]
    fn bg_task_registry_tracks_live_command_output_and_history() {
        let reg = BgTaskRegistry::new();
        let tmp = tempfile::tempdir().unwrap();
        let updates = Arc::new(Mutex::new(Vec::<BgTaskSnapshot>::new()));
        let updates_c = updates.clone();
        let cb = move |snap: BgTaskSnapshot| {
            updates_c.lock().unwrap().push(snap);
        };

        let out = reg
            .run_tracked_command(
                "Echo Test",
                "echo line_one && echo line_two",
                tmp.path(),
                10,
                Some(&cb),
            )
            .unwrap();
        assert!(out.contains("line_one"));
        assert!(out.contains("line_two"));
        assert_eq!(reg.running_count(), 0);

        let snaps = reg.list_snapshots();
        assert_eq!(snaps.len(), 1);
        assert_eq!(snaps[0].title, "Echo Test");
        assert!(!snaps[0].running);
        assert_eq!(snaps[0].exit_code, Some(0));
        assert!(snaps[0].output_lines.iter().any(|l| l.contains("line_one")));
        assert!(updates.lock().unwrap().len() >= 2);

        // Odd ASCII prefix + 2-byte Turkish chars forces byte 16384 to land mid-character
        let utf8_out = reg
            .run_tracked_command(
                "UTF-8 Cap Test",
                "python3 -c 'print(\"A\" + \"Şğüöçıİ\" * 4000)'",
                tmp.path(),
                10,
                None,
            )
            .unwrap();
        assert!(utf8_out.contains("[output truncated"));
    }
}
