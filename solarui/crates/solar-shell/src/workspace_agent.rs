// ==============================================================================
// BlazeAI Workspace Agent Engine, 4-Tier Permission Policy, Slash Modes & @Mentions
// - Antigravity-style 4-tier Local Permissions (`RequestReview`, `Default`, `Auto`, `Turbo`)
//   with an immutable Core Safety Shield active in ALL tiers
// - Multi-step local codebase inspection & execution tools:
//     [DOSYA_OKU: path]                 -> numbered source read (32 KiB cap, O_NOFOLLOW)
//     [DIZIN_LISTELE: path]             -> clean directory tree (skips .git/target/node_modules)
//     [KOD_ARA: query | path]           -> fast pure-Rust grep across project source files
//     [KOMUT_CALISTIR: title | cmd]     -> permission-gated command execution or approval card
//     [DOSYA_YAZ: path]...[/DOSYA_YAZ]  -> permission-gated file write or approval card
//     [PLAN_OLUSTUR: title]...[/PLAN_OLUSTUR] -> /plan artifact in brain/plans/ + approval card
//     [OGREN: title | rule]             -> /learn persistent rule in brain/knowledge + memory.md
// - Built-in slash modes (/plan, /learn, /browser, /incele, /temizle) + dynamic loader for
//   user-defined commands in `~/.local/share/solarui/blazeai/brain/commands/*.md`
// ==============================================================================

use crate::agent_tools::{
    apply_approved_file_proposal, validate_safe_command_proposal, validate_safe_user_path,
    PendingCommandProposal, PendingFileProposal,
};
use crate::brain_store::{normalize_turkish, BrainStore};
use chrono::Local;
use serde::{Deserialize, Serialize};
use solar_common::{t, ui_lang, AgentPermissionMode};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const MAX_READ_FILE_BYTES: usize = 32 * 1024;
pub const MAX_CMD_OUTPUT_BYTES: usize = 16 * 1024;
pub const MAX_AGENT_TOOL_STEPS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolActionKind {
    ReadOnly,
    WorkspaceWrite,
    SafeShellCommand,
    SensitiveShellCommand,
    BrowserRead,
    BrowserInteract,
    McpRead,
    McpMutation,
    ExternalAgentDelegate,
    SystemRepair,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionDecision {
    AllowAuto,
    RequireApproval(String),
    Deny(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentToolStepLog {
    pub tool: String,
    pub target: String,
    pub status: String,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PendingPlanCard {
    pub title: String,
    pub path: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChangedFileDiff {
    pub path: String,
    pub added: usize,
    pub removed: usize,
    pub is_new: bool,
    pub unified_diff: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GrillOptionItem {
    pub label: String,
    #[serde(default)]
    pub recommended: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GrillQuestionItem {
    pub question: String,
    pub options: Vec<GrillOptionItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GrillQuestionCard {
    pub title: String,
    pub questions: Vec<GrillQuestionItem>,
    #[serde(default)]
    pub answered: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCommandDef {
    pub command: String,
    pub title_tr: String,
    pub description_tr: String,
    pub prompt_directive: String,
    pub is_custom: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedSlashInvocation {
    Plan(String),
    GrillMe(String),
    Learn(String),
    Browser(String),
    Review(String),
    ClearChat,
    UseBrain {
        mode: solar_common::AiBrainMode,
        rest: String,
    },
    AgentLoop(String),
    DelegateAgent { backend: String, prompt: String },
    Swarm(String),
    ImageGen(String),
    Custom {
        name: String,
        directive: String,
        rest: String,
    },
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentToolCall {
    ReadFile { path: String },
    ListDir { path: String },
    SearchCode { query: String, path: String },
    RunCommand { title: String, command: String },
    WriteFile { path: String, content: String },
    EditFile { path: String, search: String, replace: String },
    Browser { action: String, arg: String },
    FetchUrl { url: String },
    WebSearch { query: String },
    SysDebug { probe: String },
    GitInspect { subcommand: String, path: String },
    RunTests { title: String, command: String },
    McpTool {
        server_id: String,
        tool: String,
        args_json: String,
    },
    DelegateExternalAgent { backend: String, prompt: String },
}

/// Returns the localized display name for an `AgentPermissionMode` tier.
pub fn permission_mode_title(mode: AgentPermissionMode) -> &'static str {
    match mode {
        AgentPermissionMode::RequestReview => t("İnceleme İste", "Request Review"),
        AgentPermissionMode::Default => t("Varsayılan", "Default"),
        AgentPermissionMode::Auto => t("Otomatik", "Auto"),
        AgentPermissionMode::Turbo => t("Turbo", "Turbo"),
    }
}

/// Returns the localized description for an `AgentPermissionMode` tier.
pub fn permission_mode_description(mode: AgentPermissionMode) -> &'static str {
    match mode {
        AgentPermissionMode::RequestReview => t(
            "Her komut ve yazma işlemi onay gerektirir.",
            "Every command and write action requires your approval.",
        ),
        AgentPermissionMode::Default => t(
            "Hassas işlemlerden ve yazmalardan önce sorar.",
            "Asks before sensitive actions and file writes.",
        ),
        AgentPermissionMode::Auto => t(
            "Güvenli araç ve komutları otomatik karar vererek çalıştırır.",
            "Automatically runs safe tools and commands with smart checks.",
        ),
        AgentPermissionMode::Turbo => t(
            "Çekirdek güvenlik kalkanı hariç tüm komutları kısıtsız çalıştırır.",
            "Runs all commands without friction except Core Safety Shield blocks.",
        ),
    }
}

/// Localizes Core Safety Shield command block reasons returned by `validate_safe_command_proposal`.
pub fn localize_safety_shield_reason(reason: String) -> String {
    if ui_lang().is_tr() {
        return reason;
    }
    match reason.as_str() {
        "Geçersiz veya çok satırlı komut formatı" => {
            "Invalid or multi-line command format".to_string()
        }
        "Komut güvenlik sınırı olan 600 karakteri aşıyor" => {
            "Command exceeds the 600-character safety limit".to_string()
        }
        "Kök dizin silme deseni engellendi" => {
            "Core Safety Shield: root filesystem deletion pattern blocked".to_string()
        }
        "Ev dizini silme deseni engellendi" => {
            "Core Safety Shield: home directory deletion pattern blocked".to_string()
        }
        "Disk biçimlendirme (mkfs) komutu engellendi" => {
            "Core Safety Shield: disk formatting (mkfs) command blocked".to_string()
        }
        "Disk silme (wipefs) komutu engellendi" => {
            "Core Safety Shield: disk wipe (wipefs) command blocked".to_string()
        }
        "Ham disk yazma (dd) komutu engellendi" => {
            "Core Safety Shield: raw disk write (dd) command blocked".to_string()
        }
        "Doğrudan aygıt yazma engellendi" => {
            "Core Safety Shield: direct device write blocked".to_string()
        }
        "Doğrudan disk yazma engellendi" => {
            "Core Safety Shield: direct disk write blocked".to_string()
        }
        "Fork bomb deseni engellendi" => {
            "Core Safety Shield: fork bomb pattern blocked".to_string()
        }
        "Sistem izinlerini bozan komut engellendi" => {
            "Core Safety Shield: command corrupting system permissions blocked".to_string()
        }
        "İnternetten doğrulamasız borulu betik (| sh) engellendi" => {
            "Core Safety Shield: unverified piped shell script (| sh) blocked".to_string()
        }
        "İnternetten doğrulamasız borulu betik (| bash) engellendi" => {
            "Core Safety Shield: unverified piped shell script (| bash) blocked".to_string()
        }
        "İnternetten doğrulamasız borulu betik (|sh) engellendi" => {
            "Core Safety Shield: unverified piped shell script (|sh) blocked".to_string()
        }
        "İnternetten doğrulamasız borulu betik (|bash) engellendi" => {
            "Core Safety Shield: unverified piped shell script (|bash) blocked".to_string()
        }
        "Gizlenmiş komut borusu engellendi" => {
            "Core Safety Shield: obfuscated command pipeline blocked".to_string()
        }
        "Dinamik eval yürütmesi engellendi" => {
            "Core Safety Shield: dynamic eval execution blocked".to_string()
        }
        _ => reason,
    }
}

fn is_mutating_tool_action(kind: ToolActionKind) -> bool {
    matches!(
        kind,
        ToolActionKind::WorkspaceWrite
            | ToolActionKind::SafeShellCommand
            | ToolActionKind::SensitiveShellCommand
            | ToolActionKind::BrowserInteract
            | ToolActionKind::McpMutation
            | ToolActionKind::ExternalAgentDelegate
            | ToolActionKind::SystemRepair
    )
}

/// Evaluates tool permissions enforcing both the `/plan` hard read-only lock and Cyber Mode's
/// mandatory host-mutation approval lock (forcing `RequireApproval` even under `Auto`/`Turbo`).
pub fn evaluate_permission_with_cyber(
    mode: AgentPermissionMode,
    kind: ToolActionKind,
    target_detail: &str,
    within_project: bool,
    is_plan_mode: bool,
    cyber_mode_enabled: bool,
) -> PermissionDecision {
    if is_plan_mode && is_mutating_tool_action(kind) {
        return PermissionDecision::Deny(
            t(
                "/plan modu kilitli: plan onaylanmadan hiçbir dosyaya veya komuta dokunulamaz",
                "/plan mode read-only lock: no files or commands may be modified until the plan is approved",
            )
            .to_string(),
        );
    }
    let base = evaluate_permission(mode, kind, target_detail, within_project);
    if cyber_mode_enabled && is_mutating_tool_action(kind) {
        match base {
            PermissionDecision::Deny(reason) => PermissionDecision::Deny(reason),
            PermissionDecision::AllowAuto | PermissionDecision::RequireApproval(_) => {
                PermissionDecision::RequireApproval(
                    t(
                        "Siber Güvenlik Modu kilidi: host dosya yazma, düzenleme ve komut yürütme işlemleri her zaman açık kullanıcı onayı gerektirir",
                        "Cyber Security Mode lock: host writes, edits, and command execution always require explicit user approval",
                    )
                    .to_string(),
                )
            }
        }
    } else {
        base
    }
}

/// Evaluates tool permissions with an immutable hard read-only lock when `/plan` is active.
pub fn evaluate_permission_with_plan(
    mode: AgentPermissionMode,
    kind: ToolActionKind,
    target_detail: &str,
    within_project: bool,
    is_plan_mode: bool,
) -> PermissionDecision {
    evaluate_permission_with_cyber(
        mode,
        kind,
        target_detail,
        within_project,
        is_plan_mode,
        false,
    )
}

/// Evaluates whether a tool action can run automatically under the active Antigravity permission
/// tier (`RequestReview` / `Default` / `Auto` / `Turbo`) while always enforcing core guardrails.
pub fn evaluate_permission(
    mode: AgentPermissionMode,
    kind: ToolActionKind,
    target_detail: &str,
    within_project: bool,
) -> PermissionDecision {
    match kind {
        ToolActionKind::SafeShellCommand
        | ToolActionKind::SensitiveShellCommand
        | ToolActionKind::SystemRepair => {
            if let Err(reason) = validate_safe_command_proposal(target_detail) {
                return PermissionDecision::Deny(localize_safety_shield_reason(reason));
            }
        }
        ToolActionKind::WorkspaceWrite | ToolActionKind::ReadOnly => {
            if is_sensitive_secret_path(target_detail) {
                return PermissionDecision::Deny(
                    t(
                        "Güvenlik kalkanı: özel anahtar/kimlik dosyalarına erişim engellendi",
                        "Core Safety Shield: access to private keys/credentials is blocked",
                    )
                    .to_string(),
                );
            }
        }
        ToolActionKind::BrowserRead
        | ToolActionKind::BrowserInteract
        | ToolActionKind::McpRead
        | ToolActionKind::McpMutation
        | ToolActionKind::ExternalAgentDelegate => {}
    }

    match mode {
        AgentPermissionMode::RequestReview => PermissionDecision::RequireApproval(
            t(
                "İnceleme İste modu: kullanıcı onayı gerekli",
                "Request Review mode: user approval required",
            )
            .to_string(),
        ),
        AgentPermissionMode::Default => match kind {
            ToolActionKind::ReadOnly | ToolActionKind::BrowserRead | ToolActionKind::McpRead => {
                PermissionDecision::AllowAuto
            }
            ToolActionKind::WorkspaceWrite
            | ToolActionKind::SafeShellCommand
            | ToolActionKind::SensitiveShellCommand
            | ToolActionKind::BrowserInteract
            | ToolActionKind::McpMutation
            | ToolActionKind::ExternalAgentDelegate
            | ToolActionKind::SystemRepair => PermissionDecision::RequireApproval(
                t(
                    "Varsayılan mod: hassas/yazma işlemi için onay gerekli",
                    "Default mode: approval required for sensitive/write actions",
                )
                .to_string(),
            ),
        },
        AgentPermissionMode::Auto => match kind {
            ToolActionKind::ReadOnly
            | ToolActionKind::BrowserRead
            | ToolActionKind::BrowserInteract
            | ToolActionKind::McpRead
            | ToolActionKind::ExternalAgentDelegate => PermissionDecision::AllowAuto,
            ToolActionKind::WorkspaceWrite => {
                if within_project {
                    PermissionDecision::AllowAuto
                } else {
                    PermissionDecision::RequireApproval(
                        t(
                            "Otomatik mod: proje dışı dosya yazma işlemi onay gerektirir",
                            "Auto mode: writing files outside the project requires approval",
                        )
                        .to_string(),
                    )
                }
            }
            ToolActionKind::SafeShellCommand => {
                if is_destructive_or_elevated_command(target_detail) {
                    PermissionDecision::RequireApproval(
                        t(
                            "Otomatik mod: silme veya yönetici yetkili komut onay gerektirir",
                            "Auto mode: destructive or elevated command requires approval",
                        )
                        .to_string(),
                    )
                } else {
                    PermissionDecision::AllowAuto
                }
            }
            ToolActionKind::SensitiveShellCommand | ToolActionKind::SystemRepair => {
                PermissionDecision::RequireApproval(
                    t(
                        "Otomatik mod: sistem onarımı veya yönetici yetkili komut onay gerektirir",
                        "Auto mode: system repair or elevated command requires approval",
                    )
                    .to_string(),
                )
            }
            ToolActionKind::McpMutation => PermissionDecision::RequireApproval(
                t(
                    "Otomatik mod: harici MCP yazma/değişiklik işlemi onay gerektirir",
                    "Auto mode: mutating external MCP action requires approval",
                )
                .to_string(),
            ),
        },
        AgentPermissionMode::Turbo => {
            // Even in Turbo mode, system repairs and sudo/pkexec commands MUST require explicit
            // user approval so OS-level mutations never happen silently without visibility.
            if matches!(kind, ToolActionKind::SystemRepair) {
                PermissionDecision::RequireApproval(
                    t(
                        "Turbo mod: sistem onarım işlemleri her zaman kullanıcı onayı gerektirir",
                        "Turbo mode: system repair actions always require user approval",
                    )
                    .to_string(),
                )
            } else if matches!(kind, ToolActionKind::SensitiveShellCommand)
                && command_requires_sudo(target_detail)
            {
                PermissionDecision::RequireApproval(
                    t(
                        "Turbo mod: sudo/pkexec için etkileşimli terminal onayı gerekir",
                        "Turbo mode: interactive terminal approval required for sudo/pkexec",
                    )
                    .to_string(),
                )
            } else {
                PermissionDecision::AllowAuto
            }
        }
    }
}

pub fn command_requires_sudo(cmd: &str) -> bool {
    let lower = cmd.trim().to_ascii_lowercase();
    for seg in lower.split(|c: char| matches!(c, ';' | '&' | '|' | '\n' | '(' | ')' | '`')) {
        let mut tokens = seg.split_whitespace();
        while let Some(tok) = tokens.next() {
            // Skip leading env assignments (FOO=bar)
            if tok.contains('=') && !tok.starts_with('/') && !tok.starts_with('.') {
                continue;
            }
            let base = tok.rsplit('/').next().unwrap_or(tok);
            if matches!(base, "sudo" | "pkexec" | "doas" | "su") {
                return true;
            }
            if matches!(base, "env" | "command" | "nohup" | "nice" | "ionice" | "timeout") {
                continue;
            }
            break;
        }
    }
    false
}

fn is_destructive_or_elevated_command(cmd: &str) -> bool {
    if command_requires_sudo(cmd) {
        return true;
    }
    let lower = cmd.trim().to_ascii_lowercase();
    let cautious = [
        "rm ",
        "rm\t",
        "rmdir ",
        "mv ",
        "chmod ",
        "chown ",
        "kill ",
        "pkill ",
        "systemctl ",
        "dnf ",
        "dnf5 ",
        "rpm ",
        "flatpak uninstall",
        "git reset --hard",
        "git push --force",
        "git push -f",
    ];
    cautious.iter().any(|p| lower.contains(p))
}

/// Core Safety Shield for sensitive credential / private key paths (active even in Turbo mode).
pub fn is_sensitive_secret_path(raw: &str) -> bool {
    let norm = raw.replace('\\', "/").to_ascii_lowercase();
    const DENIED: &[&str] = &[
        "/.blaze-signing",
        ".blaze-signing/",
        "blazeai_secrets.json",
        "blazeai_mcp_secrets.json",
        "/.ssh/",
        "/.gnupg/",
        "/etc/shadow",
        "/etc/gshadow",
        "/etc/sudoers",
        ".aws/credentials",
        ".netrc",
    ];
    DENIED.iter().any(|d| norm.contains(d))
}

/// Resolves a user/model path relative to `active_project_dir` (or `$HOME` if no project is set),
/// rejecting NUL bytes, path traversal escaping `$HOME`, and sensitive secret files.
pub fn resolve_safe_workspace_path(
    raw_path: &str,
    project_dir: Option<&Path>,
    home_dir: &Path,
) -> Result<(PathBuf, bool), String> {
    let trimmed = raw_path
        .trim()
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | '*'))
        .trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(t("Geçersiz boş dosya yolu", "Invalid empty file path").to_string());
    }
    let candidate = if let Some(rest) = trimmed.strip_prefix("~/") {
        home_dir.join(rest)
    } else if trimmed == "~" {
        home_dir.to_path_buf()
    } else if Path::new(trimmed).is_absolute() {
        PathBuf::from(trimmed)
    } else if let Some(proj) = project_dir {
        proj.join(trimmed)
    } else {
        home_dir.join(trimmed)
    };

    // Normalize `.` and `..` lexically before canonical checks
    let mut normalized = PathBuf::new();
    for comp in candidate.components() {
        match comp {
            Component::Prefix(p) => normalized.push(p.as_os_str()),
            Component::RootDir => normalized.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Normal(s) => normalized.push(s),
        }
    }

    if is_sensitive_secret_path(&normalized.to_string_lossy()) {
        return Err(
            t(
                "Güvenlik kalkanı: özel anahtar veya kimlik dosyasına erişilemez",
                "Core Safety Shield: private keys or credential files cannot be accessed",
            )
            .to_string(),
        );
    }

    // Read operations may inspect anywhere under $HOME (or /etc/os-release, /usr/share/solarui);
    // check whether path sits strictly inside active project_dir.
    let home_norm = fs::canonicalize(home_dir).unwrap_or_else(|_| home_dir.to_path_buf());
    let resolved_for_check = if normalized.exists() {
        fs::canonicalize(&normalized).unwrap_or_else(|_| normalized.clone())
    } else if let Some(parent) = normalized.parent() {
        let p_canon = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
        if let Some(fname) = normalized.file_name() {
            p_canon.join(fname)
        } else {
            p_canon
        }
    } else {
        normalized.clone()
    };

    if is_sensitive_secret_path(&resolved_for_check.to_string_lossy()) {
        return Err(
            t(
                "Güvenlik kalkanı: özel anahtar veya kimlik dosyasına erişilemez",
                "Core Safety Shield: private keys or credential files cannot be accessed",
            )
            .to_string(),
        );
    }

    let in_home = resolved_for_check.starts_with(&home_norm);
    let in_project = project_dir
        .map(|p| {
            let p_canon = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            resolved_for_check.starts_with(&p_canon)
        })
        .unwrap_or(false);

    if !in_home && !in_project {
        return Err(
            t(
                "Güvenlik sınırı: yalnızca ev dizini (~) veya seçili proje klasörü içindeki dosyalara erişilebilir",
                "Security boundary: only files inside the home directory (~) or selected project folder can be accessed",
            )
            .to_string(),
        );
    }

    Ok((resolved_for_check, in_project))
}

/// Reads a UTF-8 source/text file safely (`O_NOFOLLOW`, capped at `MAX_READ_FILE_BYTES`) with line numbers.
/// Also supports batch multi-file reads separated by `|` (up to 4 files in one step).
pub fn tool_read_file(
    raw_path: &str,
    project_dir: Option<&Path>,
    home_dir: &Path,
) -> Result<String, String> {
    if raw_path.contains('|') {
        let mut combined = Vec::new();
        for sub in raw_path.split('|').map(str::trim).filter(|s| !s.is_empty()).take(4) {
            match read_single_file_numbered(sub, project_dir, home_dir) {
                Ok(content) => combined.push(format!("=== {} ===\n{}", sub, content)),
                Err(e) => combined.push(format!("=== {} (HATA) ===\n{}", sub, e)),
            }
        }
        if combined.is_empty() {
            return Err(t("Geçersiz boş dosya yolu", "Invalid empty file path").to_string());
        }
        return Ok(combined.join("\n\n"));
    }
    read_single_file_numbered(raw_path, project_dir, home_dir)
}

fn read_single_file_numbered(
    raw_path: &str,
    project_dir: Option<&Path>,
    home_dir: &Path,
) -> Result<String, String> {
    let (path, _) = resolve_safe_workspace_path(raw_path, project_dir, home_dir)?;
    let mut f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)
        .map_err(|e| {
            format!(
                "{} ({}): {}",
                t("Dosya açılamadı", "Could not open file"),
                path.display(),
                e
            )
        })?;
    let mut buf = vec![0u8; MAX_READ_FILE_BYTES + 1];
    let n = f
        .read(&mut buf)
        .map_err(|e| format!("{}: {}", t("Dosya okunamadı", "Could not read file"), e))?;
    let truncated = n > MAX_READ_FILE_BYTES;
    let slice = &buf[..n.min(MAX_READ_FILE_BYTES)];
    if slice.contains(&0) {
        return Err(format!(
            "{}: {}",
            t(
                "İkili (binary) dosya metin olarak okunamaz",
                "Binary file cannot be read as text"
            ),
            path.display()
        ));
    }
    let text = String::from_utf8_lossy(slice);
    let mut numbered = String::new();
    for (idx, line) in text.lines().enumerate() {
        numbered.push_str(&format!("{:>4} | {}\n", idx + 1, line));
    }
    if truncated {
        numbered.push_str(t(
            "\n... [dosya 32 KB sınırında kısaltıldı]\n",
            "\n... [file truncated at 32 KB limit]\n",
        ));
    }
    Ok(numbered)
}

/// Detects an explicit existing folder path under `$HOME` (`~/...` or `/home/...`) mentioned in
/// `prompt` or recent messages so users can point the assistant at a directory naturally in chat
/// even before selecting it in the Project dropdown.
pub fn detect_folder_path_in_text(text: &str, home_dir: &Path) -> Option<PathBuf> {
    for tok in text.split_whitespace() {
        let clean = tok
            .trim_start_matches('@')
            .trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | ',' | ';' | ':' | ')' | '(' | ']' | '['));
        if !(clean.starts_with("~/") || clean.starts_with("/home/")) {
            continue;
        }
        if let Ok((resolved, _)) = resolve_safe_workspace_path(clean, None, home_dir) {
            if resolved.is_dir() {
                return Some(resolved);
            }
            if resolved.is_file() {
                if let Some(parent) = resolved.parent() {
                    if parent.is_dir() && parent != home_dir {
                        return Some(parent.to_path_buf());
                    }
                }
            }
        }
    }
    None
}

/// Builds an autonomous, token-efficient Smart Project Bundle (manifest + README + key entrypoints)
/// so even compact 1.5B–8B models immediately comprehend the project's purpose and architecture
/// on Turn 1 without asking "Should we read Cargo.toml?".
pub fn build_smart_project_bundle(proj_dir: &Path, home_dir: &Path) -> String {
    let mut sections: Vec<String> = Vec::new();
    let mut total_chars = 0usize;
    const MAX_BUNDLE_CHARS: usize = 6800;

    let candidates = [
        "Cargo.toml",
        "package.json",
        "pyproject.toml",
        "CMakeLists.txt",
        "meson.build",
        "go.mod",
        "README.md",
        "README",
        "src/main.rs",
        "src/lib.rs",
        "main.py",
        "app.py",
        "src/index.ts",
        "src/main.ts",
        "src/App.tsx",
    ];

    for rel in candidates {
        if total_chars >= MAX_BUNDLE_CHARS {
            break;
        }
        let full = proj_dir.join(rel);
        if !full.is_file() {
            continue;
        }
        if let Ok(content) = read_single_file_numbered(rel, Some(proj_dir), home_dir) {
            let cap = (MAX_BUNDLE_CHARS - total_chars).min(2200);
            let snippet: String = content.chars().take(cap).collect();
            total_chars += snippet.len();
            sections.push(format!("[OTOMATİK PROJE DOSYASI: {}]\n{}", rel, snippet));
        }
    }

    // Also discover up to 3 workspace sub-crate manifests (`crates/*/Cargo.toml` or `packages/*/package.json`)
    for sub_root in ["crates", "packages", "apps"] {
        if total_chars >= MAX_BUNDLE_CHARS {
            break;
        }
        let sub_dir = proj_dir.join(sub_root);
        if let Ok(entries) = fs::read_dir(&sub_dir) {
            let mut dirs: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            dirs.sort();
            for d in dirs.into_iter().take(3) {
                for mf in ["Cargo.toml", "package.json", "src/lib.rs", "src/main.rs"] {
                    if total_chars >= MAX_BUNDLE_CHARS {
                        break;
                    }
                    let candidate = d.join(mf);
                    if candidate.is_file() {
                        if let Ok(rel_p) = candidate.strip_prefix(proj_dir) {
                            let rel_s = rel_p.to_string_lossy().to_string();
                            if let Ok(content) = read_single_file_numbered(&rel_s, Some(proj_dir), home_dir) {
                                let cap = (MAX_BUNDLE_CHARS - total_chars).min(1200);
                                let snippet: String = content.chars().take(cap).collect();
                                total_chars += snippet.len();
                                sections.push(format!(
                                    "[OTOMATİK ALT MODÜL DOSYASI: {}]\n{}",
                                    rel_s, snippet
                                ));
                            }
                        }
                    }
                }
            }
        }
    }

    sections.join("\n\n")
}

const SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "__pycache__",
    ".venv",
    "venv",
    "dist",
    "build",
    "work_f45",
    "f45_base",
    ".cache",
];

/// Lists files and subdirectories in `raw_path` cleanly (max 120 entries, skips build artifacts).
pub fn tool_list_dir(
    raw_path: &str,
    project_dir: Option<&Path>,
    home_dir: &Path,
) -> Result<String, String> {
    let effective = if raw_path.trim().is_empty() || raw_path.trim() == "." {
        project_dir
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "~".to_string())
    } else {
        raw_path.trim().to_string()
    };
    let (dir_path, _) = resolve_safe_workspace_path(&effective, project_dir, home_dir)?;
    let entries = fs::read_dir(&dir_path).map_err(|e| {
        format!(
            "{} ({}): {}",
            t("Klasör okunamadı", "Could not read directory"),
            dir_path.display(),
            e
        )
    })?;
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for ent in entries.flatten() {
        let name = ent.file_name().to_string_lossy().to_string();
        if SKIP_DIRS.contains(&name.as_str()) {
            continue;
        }
        let p = ent.path();
        if is_sensitive_secret_path(&p.to_string_lossy()) {
            continue;
        }
        if p.is_dir() {
            dirs.push(format!("{}/", name));
        } else {
            let sz = ent.metadata().map(|m| m.len()).unwrap_or(0);
            files.push(format!("{} ({} B)", name, sz));
        }
    }
    dirs.sort();
    files.sort();
    let mut out = format!("{}: {}\n", t("Dizin", "Directory"), dir_path.display());
    for d in dirs.into_iter().take(60) {
        out.push_str("  [D] ");
        out.push_str(&d);
        out.push('\n');
    }
    for f in files.into_iter().take(80) {
        out.push_str("  [F] ");
        out.push_str(&f);
        out.push('\n');
    }
    Ok(out)
}

/// Fast pure-Rust text search across source files inside a project/folder (max 40 hits).
pub fn tool_search_code(
    query: &str,
    raw_path: &str,
    project_dir: Option<&Path>,
    home_dir: &Path,
) -> Result<String, String> {
    let q = query.trim();
    if q.len() < 2 {
        return Err(t(
            "Arama sorgusu en az 2 karakter olmalıdır",
            "Search query must be at least 2 characters",
        )
        .to_string());
    }
    let effective = if raw_path.trim().is_empty() || raw_path.trim() == "." {
        project_dir
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "~".to_string())
    } else {
        raw_path.trim().to_string()
    };
    let (root, _) = resolve_safe_workspace_path(&effective, project_dir, home_dir)?;
    let q_lower = q.to_lowercase();
    let mut hits: Vec<String> = Vec::new();
    let mut visited_files = 0usize;

    for entry in walkdir::WalkDir::new(&root)
        .max_depth(6)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            let name = e.file_name().to_string_lossy();
            !SKIP_DIRS.contains(&name.as_ref())
        })
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        visited_files += 1;
        if visited_files > 1200 || hits.len() >= 40 {
            break;
        }
        let path = entry.path();
        if is_sensitive_secret_path(&path.to_string_lossy()) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > 512 * 1024 {
            continue;
        }
        let Ok(bytes) = fs::read(path) else {
            continue;
        };
        if bytes.contains(&0) {
            continue;
        }
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .to_string_lossy()
            .to_string();
        let text = String::from_utf8_lossy(&bytes);
        for (line_no, line) in text.lines().enumerate() {
            if line.to_lowercase().contains(&q_lower) {
                let snippet: String = line.trim().chars().take(140).collect();
                hits.push(format!("{}:{}: {}", rel, line_no + 1, snippet));
                if hits.len() >= 40 {
                    break;
                }
            }
        }
    }

    if hits.is_empty() {
        if ui_lang().is_en() {
            Ok(format!(
                "Search result ('{}' @ {}): no matches found ({} files scanned).",
                q,
                root.display(),
                visited_files
            ))
        } else {
            Ok(format!(
                "Arama sonucu ('{}' @ {}): eşleşme bulunamadı ({} dosya tarandı).",
                q,
                root.display(),
                visited_files
            ))
        }
    } else if ui_lang().is_en() {
        Ok(format!(
            "Search results ('{}' @ {}, {} matches):\n{}",
            q,
            root.display(),
            hits.len(),
            hits.join("\n")
        ))
    } else {
        Ok(format!(
            "Arama sonuçları ('{}' @ {}, {} eşleşme):\n{}",
            q,
            root.display(),
            hits.len(),
            hits.join("\n")
        ))
    }
}

/// Runs a strictly allowlisted read-only `/usr/bin/git` inspection subcommand inside a safe
/// workspace directory (`status`, `diff`, `diff-patch`, `log`, `branch`, `rev-parse`).
/// Zero shell interpolation, 15s wall-clock timeout, 16 KiB cap, and mandatory secret redaction.
pub fn tool_git_inspect(
    subcommand: &str,
    raw_path: &str,
    project_dir: Option<&Path>,
    home_dir: &Path,
) -> Result<String, String> {
    let sub_norm = subcommand.trim().to_ascii_lowercase();
    let argv: &[&str] = match sub_norm.as_str() {
        "status" => &["status", "--short", "--branch"],
        "diff" | "diff-stat" => &["diff", "--stat", "--no-ext-diff"],
        "diff-patch" | "patch" => &["diff", "--no-ext-diff"],
        "log" => &["log", "-n", "15", "--oneline", "--decorate"],
        "branch" => &["branch", "-vv"],
        "rev-parse" | "head" => &["rev-parse", "--abbrev-ref", "HEAD"],
        _ => {
            return Err(format!(
                "{}: '{}' (izinli: status, diff, diff-patch, log, branch, rev-parse)",
                t("İzin verilmeyen git inceleme alt komutu", "Disallowed read-only git subcommand"),
                subcommand.trim()
            ));
        }
    };

    let target = if raw_path.trim().is_empty() {
        "."
    } else {
        raw_path.trim()
    };
    let (resolved, _) = resolve_safe_workspace_path(target, project_dir, home_dir)?;
    let cwd = if resolved.is_file() {
        resolved.parent().unwrap_or(&resolved).to_path_buf()
    } else if resolved.is_dir() {
        resolved
    } else {
        return Err(format!(
            "{}: {}",
            t("Git çalışma dizini bulunamadı", "Git working directory not found"),
            target
        ));
    };

    let git_bin = if Path::new("/usr/bin/git").is_file() {
        "/usr/bin/git"
    } else {
        "git"
    };

    let mut child = Command::new(git_bin)
        .args(argv)
        .current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {}", t("git başlatılamadı", "failed to start git"), e))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let cap = (MAX_CMD_OUTPUT_BYTES + 2048) as u64;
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
            let _ = s.by_ref().take(cap).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });

    let start = Instant::now();
    let timeout = Duration::from_secs(15);
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    timed_out = true;
                    let _ = child.kill();
                    break child.wait().ok();
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => break None,
        }
    };

    let out_txt = h_out.join().unwrap_or_default();
    let err_txt = h_err.join().unwrap_or_default();
    if timed_out {
        return Err(t("git inceleme komutu zaman aşımına uğradı (15s)", "git inspect timed out (15s)").to_string());
    }
    let mut combined = out_txt;
    if !err_txt.trim().is_empty() {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str(&err_txt);
    }
    let redacted = crate::sysdebug::redact_sensitive_diagnostics(combined.trim());
    let (capped, _) = crate::sysdebug::truncate_utf8_capped(&redacted, MAX_CMD_OUTPUT_BYTES);
    let rc = status.and_then(|s| s.code()).unwrap_or(-1);
    if rc != 0 {
        return Err(format!("git {} (rc={}): {}", sub_norm, rc, capped));
    }
    if capped.trim().is_empty() {
        Ok(format!(
            "git {} ({}): {}",
            sub_norm,
            cwd.display(),
            t("(değişiklik yok / temiz)", "(clean / no output)")
        ))
    } else {
        Ok(format!("git {} @ {}\n{}", sub_norm, cwd.display(), capped))
    }
}

/// Lists relative project paths for the live `@` file/folder autocomplete popover.
pub fn list_workspace_files_for_mention(
    project_dir: &Path,
    filter: &str,
    max_items: usize,
) -> Vec<(String, bool)> {
    if !project_dir.is_dir() {
        return Vec::new();
    }
    let filter_norm = normalize_turkish(filter.trim());
    let mut results: Vec<(String, bool)> = Vec::new();
    let mut scanned = 0usize;
    for entry in walkdir::WalkDir::new(project_dir)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            let name = e.file_name().to_string_lossy();
            !SKIP_DIRS.contains(&name.as_ref()) && !name.starts_with('.')
        })
        .flatten()
    {
        if entry.depth() == 0 {
            continue;
        }
        scanned += 1;
        if scanned > 900 {
            break;
        }
        let Ok(rel) = entry.path().strip_prefix(project_dir) else {
            continue;
        };
        let rel_str = rel.to_string_lossy().to_string();
        if is_sensitive_secret_path(&rel_str) {
            continue;
        }
        if !filter_norm.is_empty() && !normalize_turkish(&rel_str).contains(&filter_norm) {
            continue;
        }
        results.push((rel_str, entry.file_type().is_dir()));
        if results.len() >= max_items {
            break;
        }
    }
    results.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    results
}

/// Runs a permitted non-interactive command inside `cwd` with a strict 15-second wall timeout
/// and capped stdout/stderr capture (never allows catastrophic patterns).
pub fn tool_run_command_captured(command: &str, cwd: &Path) -> Result<String, String> {
    validate_safe_command_proposal(command).map_err(localize_safety_shield_reason)?;
    let mut child = Command::new("/usr/bin/bash")
        .args(["-lc", command])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {}", t("Komut başlatılamadı", "Could not start command"), e))?;

    let start = Instant::now();
    let timeout = Duration::from_secs(15);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(t(
                        "Komut 15 saniye zaman aşımına uğradı",
                        "Command timed out after 15 seconds",
                    )
                    .to_string());
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(e) => {
                return Err(format!(
                    "{}: {}",
                    t("Komut beklenemedi", "Could not wait for command"),
                    e
                ))
            }
        }
    }

    let out = child.wait_with_output().map_err(|e| {
        format!(
            "{}: {}",
            t("Komut çıktısı alınamadı", "Could not capture command output"),
            e
        )
    })?;
    let rc = out.status.code().unwrap_or(-1);
    let mut combined = String::new();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !stdout.trim().is_empty() {
        combined.push_str(stdout.trim());
    }
    if !stderr.trim().is_empty() {
        if !combined.is_empty() {
            combined.push_str("\n[stderr]\n");
        }
        combined.push_str(stderr.trim());
    }
    let (capped, _) = crate::sysdebug::truncate_utf8_capped(&combined, MAX_CMD_OUTPUT_BYTES);
    Ok(format!("{}: {}\n{}", t("Çıkış kodu", "Exit code"), rc, capped))
}

/// Computes a clean unified diff with exact `+added` / `-removed` line counts.
pub fn compute_file_diff(
    display_path: &str,
    old_text: Option<&str>,
    new_text: &str,
) -> ChangedFileDiff {
    let is_new = old_text.is_none();
    let old_lines: Vec<&str> = old_text.map(|s| s.lines().collect()).unwrap_or_default();
    let new_lines: Vec<&str> = new_text.lines().collect();

    if is_new {
        let added = new_lines.len();
        let mut out = format!("--- /dev/null\n+++ {}\n@@ -0,0 +1,{} @@\n", display_path, added);
        for line in new_lines.iter().take(180) {
            out.push('+');
            out.push_str(line);
            out.push('\n');
        }
        if added > 180 {
            out.push_str(&format!("... (+{} more lines)\n", added - 180));
        }
        return ChangedFileDiff {
            path: display_path.to_string(),
            added,
            removed: 0,
            is_new: true,
            unified_diff: out,
        };
    }

    // Fast common prefix/suffix trim before bounded LCS table (keeps memory tiny even on big files)
    let mut prefix = 0usize;
    let min_len = old_lines.len().min(new_lines.len());
    while prefix < min_len && old_lines[prefix] == new_lines[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < (min_len - prefix)
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mid_old = &old_lines[prefix..old_lines.len() - suffix];
    let mid_new = &new_lines[prefix..new_lines.len() - suffix];

    let mut ops: Vec<(char, &str)> = Vec::new();
    let mut added = 0usize;
    let mut removed = 0usize;

    // Context before hunk (up to 2 lines)
    let ctx_start = prefix.saturating_sub(2);
    for l in &old_lines[ctx_start..prefix] {
        ops.push((' ', l));
    }

    if mid_old.len() * mid_new.len() <= 250_000 {
        let m = mid_old.len();
        let n = mid_new.len();
        let mut dp = vec![0u32; (m + 1) * (n + 1)];
        let stride = n + 1;
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i * stride + j] = if mid_old[i] == mid_new[j] {
                    dp[(i + 1) * stride + (j + 1)] + 1
                } else {
                    dp[(i + 1) * stride + j].max(dp[i * stride + (j + 1)])
                };
            }
        }
        let (mut i, mut j) = (0usize, 0usize);
        while i < m && j < n {
            if mid_old[i] == mid_new[j] {
                ops.push((' ', mid_old[i]));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * stride + j] >= dp[i * stride + (j + 1)] {
                ops.push(('-', mid_old[i]));
                removed += 1;
                i += 1;
            } else {
                ops.push(('+', mid_new[j]));
                added += 1;
                j += 1;
            }
        }
        while i < m {
            ops.push(('-', mid_old[i]));
            removed += 1;
            i += 1;
        }
        while j < n {
            ops.push(('+', mid_new[j]));
            added += 1;
            j += 1;
        }
    } else {
        for l in mid_old {
            ops.push(('-', l));
            removed += 1;
        }
        for l in mid_new {
            ops.push(('+', l));
            added += 1;
        }
    }

    // Context after hunk (up to 2 lines)
    let ctx_end = (old_lines.len() - suffix + 2).min(old_lines.len());
    for l in &old_lines[old_lines.len() - suffix..ctx_end] {
        ops.push((' ', l));
    }

    let mut out = format!(
        "--- a/{}\n+++ b/{}\n@@ -{},{} +{},{} @@\n",
        display_path,
        display_path,
        ctx_start + 1,
        mid_old.len() + (prefix - ctx_start) + (ctx_end - (old_lines.len() - suffix)),
        ctx_start + 1,
        mid_new.len() + (prefix - ctx_start) + (ctx_end - (old_lines.len() - suffix)),
    );
    for (sig, line) in ops.iter().take(200) {
        out.push(*sig);
        out.push_str(line);
        out.push('\n');
    }
    if ops.len() > 200 {
        out.push_str(&format!("... ({} more diff lines)\n", ops.len() - 200));
    }

    ChangedFileDiff {
        path: display_path.to_string(),
        added,
        removed,
        is_new: false,
        unified_diff: out,
    }
}

fn read_invariants_file_nofollow(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return None;
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let mut buf = String::new();
    file.take(16 * 1024).read_to_string(&mut buf).ok()?;
    Some(buf)
}

/// Validates Trust Harness pre-write invariants (`PreTool` layer):
/// 1. Protects `.blaze-invariants.md` itself against agent modification or deletion of rules.
/// 2. Blocks hardcoded developer `$HOME` paths inside distributable OS sources (`solarui/crates/`, `packaging/specs/`, `blazeos_custom_apps/`).
/// 3. Enforces `FORBID: <pattern>` rules declared in `<project_dir>/.blaze-invariants.md` (or ancestor up to `home_dir`).
pub fn validate_project_invariants_pre_write(
    target_path: &Path,
    new_content: &str,
    project_dir: Option<&Path>,
    home_dir: &Path,
) -> Result<(), String> {
    if target_path.file_name().and_then(|n| n.to_str()) == Some(".blaze-invariants.md") {
        return Err(t(
            "Trust Harness kilidi: .blaze-invariants.md dosyasi ajan tarafindan degistirilemez",
            "Trust Harness lock: .blaze-invariants.md is write-protected against agent mutation",
        )
        .to_string());
    }

    let target_str = target_path.to_string_lossy();
    let home_prefix = format!("{}/", home_dir.to_string_lossy().trim_end_matches('/'));
    let is_distro_src = target_str.contains("/solarui/crates/")
        || target_str.contains("/packaging/specs/")
        || target_str.contains("/blazeos_custom_apps/");
    if is_distro_src && home_prefix.len() > 4 && new_content.contains(&home_prefix) {
        return Err(t(
            "Trust Harness kisiti: dagitilabilir paket/kaynak dosyasina sabit ev dizini yolu yazilamaz",
            "Trust Harness invariant: hardcoded developer home directory path is forbidden in distributable sources",
        )
        .to_string());
    }

    let mut candidate_dirs: Vec<PathBuf> = Vec::new();
    if let Some(proj) = project_dir {
        candidate_dirs.push(proj.to_path_buf());
    }
    let mut cur = target_path.parent();
    while let Some(dir) = cur {
        if !candidate_dirs.iter().any(|d| d == dir) {
            candidate_dirs.push(dir.to_path_buf());
        }
        if dir == home_dir {
            break;
        }
        cur = dir.parent();
    }

    for dir in candidate_dirs {
        let inv_file = dir.join(".blaze-invariants.md");
        if let Some(inv_raw) = read_invariants_file_nofollow(&inv_file) {
            for line in inv_raw.lines() {
                if let Some(pat) = line.trim().strip_prefix("FORBID:") {
                    let pat = pat.trim();
                    if !pat.is_empty() && new_content.contains(pat) {
                        return Err(format!(
                            "{}: '{}'",
                            t(
                                ".blaze-invariants.md tarafindan yasaklanan desen tespit edildi",
                                "Forbidden pattern blocked by .blaze-invariants.md"
                            ),
                            pat
                        ));
                    }
                }
            }
            break;
        }
    }
    Ok(())
}

/// Writes an auto-approved file cleanly using existing `validate_safe_user_path` + `O_NOFOLLOW`,
/// returning both the canonical written path and a unified `ChangedFileDiff`.
pub fn tool_write_file_auto_with_diff(
    raw_path: &str,
    content: &str,
    project_dir: Option<&Path>,
    home_dir: &Path,
) -> Result<(PathBuf, ChangedFileDiff), String> {
    let display = if !Path::new(raw_path.trim()).is_absolute() && !raw_path.trim().starts_with('~') {
        if let Some(proj) = project_dir {
            proj.join(raw_path.trim()).to_string_lossy().to_string()
        } else {
            raw_path.trim().to_string()
        }
    } else {
        raw_path.trim().to_string()
    };
    let prop = PendingFileProposal {
        display_path: display,
        content: content.to_string(),
        applied: false,
    };
    let validated = validate_safe_user_path(&prop.display_path, home_dir)?;
    if let Err(reason) =
        validate_project_invariants_pre_write(&validated, content, project_dir, home_dir)
    {
        let _ = BrainStore::open_default().append_harness_trace(
            "PreToolBlocked",
            "write_file",
            raw_path.trim(),
            &reason,
        );
        return Err(reason);
    }
    let old_text = fs::read_to_string(&validated).ok();
    let saved = apply_approved_file_proposal(&prop, home_dir)?;
    let short_label = project_dir
        .and_then(|p| saved.strip_prefix(p).ok())
        .map(|r| r.to_string_lossy().to_string())
        .unwrap_or_else(|| raw_path.trim().to_string());
    let diff = compute_file_diff(&short_label, old_text.as_deref(), content);
    let _ = BrainStore::open_default().append_harness_trace(
        "PostToolWrite",
        "write_file",
        &short_label,
        &format!("+{} -{}", diff.added, diff.removed),
    );
    Ok((saved, diff))
}

/// Applies a surgical search-and-replace edit to an existing workspace file and returns its diff.
pub fn tool_edit_file_auto(
    raw_path: &str,
    search: &str,
    replace: &str,
    project_dir: Option<&Path>,
    home_dir: &Path,
) -> Result<(PathBuf, ChangedFileDiff), String> {
    if search.is_empty() {
        return Err(t(
            "Düzenleme için aranan (ESKI) metin boş olamaz",
            "Search block for file edit cannot be empty",
        )
        .to_string());
    }
    let (resolved, _) = resolve_safe_workspace_path(raw_path, project_dir, home_dir)?;
    if !resolved.is_file() {
        return Err(format!(
            "{}: {}",
            t("Düzenlenecek dosya bulunamadı", "Target file to edit does not exist"),
            raw_path
        ));
    }
    let old_text = fs::read_to_string(&resolved).map_err(|e| {
        format!(
            "{}: {}",
            t("Dosya okunamadı", "Could not read file"),
            e
        )
    })?;
    let match_count = old_text.matches(search).count();
    if match_count == 0 {
        let _ = BrainStore::open_default().append_harness_trace(
            "PostToolError",
            "edit_file",
            raw_path.trim(),
            "target block not found",
        );
        return Err(format!(
            "{} ({})",
            t(
                "Aranan kod bloğu dosyada birebir bulunamadı; önce [DOSYA_OKU] ile güncel satırları kontrol et",
                "Exact target block was not found in file; inspect current lines with [READ_FILE] first"
            ),
            raw_path
        ));
    }
    let updated = old_text.replacen(search, replace, 1);
    if let Err(reason) =
        validate_project_invariants_pre_write(&resolved, &updated, project_dir, home_dir)
    {
        let _ = BrainStore::open_default().append_harness_trace(
            "PreToolBlocked",
            "edit_file",
            raw_path.trim(),
            &reason,
        );
        return Err(reason);
    }
    let prop = PendingFileProposal {
        display_path: resolved.to_string_lossy().to_string(),
        content: updated.clone(),
        applied: false,
    };
    let saved = apply_approved_file_proposal(&prop, home_dir)?;
    let short_label = project_dir
        .and_then(|p| saved.strip_prefix(p).ok())
        .map(|r| r.to_string_lossy().to_string())
        .unwrap_or_else(|| raw_path.trim().to_string());
    let diff = compute_file_diff(&short_label, Some(&old_text), &updated);
    let _ = BrainStore::open_default().append_harness_trace(
        "PostToolWrite",
        "edit_file",
        &short_label,
        &format!("+{} -{}", diff.added, diff.removed),
    );
    Ok((saved, diff))
}

/// Writes an auto-approved file cleanly using existing `validate_safe_user_path` + `O_NOFOLLOW`.
pub fn tool_write_file_auto(
    raw_path: &str,
    content: &str,
    project_dir: Option<&Path>,
    home_dir: &Path,
) -> Result<PathBuf, String> {
    tool_write_file_auto_with_diff(raw_path, content, project_dir, home_dir).map(|(p, _)| p)
}

/// Saves a `/plan` implementation plan artifact into `brain/plans/<timestamp>_<slug>.md` (`0600`).
pub fn save_plan_artifact(brain: &BrainStore, title: &str, body: &str) -> io::Result<PathBuf> {
    let plans_dir = brain.root_dir.join("plans");
    fs::create_dir_all(&plans_dir)?;
    fs::set_permissions(&plans_dir, fs::Permissions::from_mode(0o700))?;
    let slug = slugify_simple(title);
    let stamp = Local::now().format("%Y-%m-%d_%H%M%S");
    let path = plans_dir.join(format!("{}_{}.md", stamp, slug));
    let full = format!(
        "# {}\n\n{}: {}\n\n{}\n",
        title.trim(),
        t("Oluşturulma", "Created"),
        Local::now().to_rfc3339(),
        body.trim()
    );
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)?;
    f.set_permissions(fs::Permissions::from_mode(0o600))?;
    f.write_all(full.as_bytes())?;
    Ok(path)
}

/// Saves a `/learn` persistent rule or custom slash command into `brain/knowledge/` + `memory.md`.
pub fn save_learned_knowledge(
    brain: &BrainStore,
    title: &str,
    rule_body: &str,
    as_custom_command: bool,
) -> io::Result<PathBuf> {
    let note_line = format!("{}: {}", title.trim(), rule_body.trim());
    let _ = brain.append_memory_note(&note_line);
    let saved = brain.save_knowledge_note(title, rule_body)?;
    if as_custom_command {
        let cmd_dir = brain.root_dir.join("commands");
        fs::create_dir_all(&cmd_dir)?;
        fs::set_permissions(&cmd_dir, fs::Permissions::from_mode(0o700))?;
        let slug = slugify_simple(title);
        let cmd_path = cmd_dir.join(format!("{}.md", slug));
        let body = format!("# {}\n\n{}\n", title.trim(), rule_body.trim());
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&cmd_path)?;
        f.set_permissions(fs::Permissions::from_mode(0o600))?;
        f.write_all(body.as_bytes())?;
    }
    Ok(saved)
}

fn slugify_simple(raw: &str) -> String {
    let norm = normalize_turkish(raw);
    let mut s = String::new();
    let mut prev_dash = false;
    for ch in norm.chars() {
        if ch.is_ascii_alphanumeric() {
            s.push(ch);
            prev_dash = false;
        } else if !prev_dash && !s.is_empty() {
            s.push('-');
            prev_dash = true;
        }
        if s.len() >= 32 {
            break;
        }
    }
    let clean = s.trim_matches('-').to_string();
    if clean.is_empty() {
        "gorev".to_string()
    } else {
        clean
    }
}

/// Returns all built-in slash commands plus any user-defined commands in `brain/commands/*.md`.
pub fn available_slash_commands(brain: &BrainStore) -> Vec<SlashCommandDef> {
    let mut cmds = vec![
        SlashCommandDef {
            command: "/plan".to_string(),
            title_tr: t("Plan Oluştur", "Create Plan").to_string(),
            description_tr: t(
                "Kodlamadan önce adım adım onaylanabilir uygulama planı çıkarır",
                "Drafts an approvable step-by-step implementation plan before coding",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/grill-me".to_string(),
            title_tr: t("Etkileşimli Netleştirme (/grill-me)", "Interactive Clarification (/grill-me)").to_string(),
            description_tr: t(
                "Kararları ve gereksinimleri tıklanabilir seçeneklerle adım adım netleştirip promptu güçlendirir",
                "Clarifies requirements and design trade-offs with clickable options to enrich your prompt",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/learn".to_string(),
            title_tr: t("Kalıcı Öğren", "Learn Permanently").to_string(),
            description_tr: t(
                "Kural, tercih veya iş akışını yerel beyin klasörüne kalıcı kaydeder",
                "Permanently saves a rule, preference, or workflow into the local brain",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/browser".to_string(),
            title_tr: t(
                "Tarayıcı Kontrol (Chrome CDP)",
                "Browser Control (Chrome CDP)",
            )
            .to_string(),
            description_tr: t(
                "Google Chrome'da sayfa açar, DOM/konsol hatalarını inceler, ekran görüntüsü alır",
                "Opens pages in Google Chrome, inspects DOM/console errors, and captures screenshots",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/incele".to_string(),
            title_tr: t("Kod ve Proje İncele", "Review Code & Project").to_string(),
            description_tr: t(
                "Seçili proje klasörünü ve kaynak kodlarını tarayıp teknik analiz yapar",
                "Scans the selected project folder and source files for technical review",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/temizle".to_string(),
            title_tr: t("Yeni Sohbet", "New Chat").to_string(),
            description_tr: t(
                "Mevcut sohbeti arşivleyip temiz yeni sohbet başlatır",
                "Archives the current conversation and starts a fresh chat",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/usemimobrain".to_string(),
            title_tr: t("Xiaomi MiMo Beyni", "Xiaomi MiMo Brain").to_string(),
            description_tr: t(
                "Temiz kod yazımı ve algoritmik çözüm için MiMo kodlayıcı beynine geçer",
                "Switches to the MiMo coder brain for clean code and algorithmic solutions",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/usedeepseekbrain".to_string(),
            title_tr: t("DeepSeek Eleştirmen Beyni", "DeepSeek Critic Brain").to_string(),
            description_tr: t(
                "Derin adım adım mantık yürütme ve kod eleştirisi için DeepSeek-R1 beynine geçer",
                "Switches to DeepSeek-R1 brain for deep step-by-step reasoning and code auditing",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/usehybridbrain".to_string(),
            title_tr: t("Hibrit Beyin (MiMo + DeepSeek)", "Hybrid Brain (MiMo + DeepSeek)").to_string(),
            description_tr: t(
                "MiMo kod üretimi ile DeepSeek eleştirel doğrulamasını (veya Multi-LoRA) birleştirir",
                "Combines MiMo coding with DeepSeek critical verification (or llama-server Multi-LoRA)",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/useqwenbrain".to_string(),
            title_tr: t("Qwen Kontrolcü Beyni", "Qwen Orchestrator Brain").to_string(),
            description_tr: t(
                "Hızlı genel sohbet ve Türkçe koordinasyon için Qwen kontrolcü beynine geçer",
                "Switches to Qwen orchestrator brain for fast general chat and coordination",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/usemathbrain".to_string(),
            title_tr: t("DeepSeek Matematik Beyni", "DeepSeek Math Brain").to_string(),
            description_tr: t(
                "Sembolik ispat, integral ve denklem çözümleri için DeepSeek-Math beynini kullanır",
                "Uses DeepSeek-Math brain for symbolic proofs, calculus, and equation solving",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/agentloop".to_string(),
            title_tr: t("Alt Ajan Döngüsü", "Subagent Loop").to_string(),
            description_tr: t(
                "Kod Yazıcı (MiMo) -> Eleştirmen (DeepSeek) -> Onaylı Çözüm döngüsünü zorlar",
                "Forces a full Coder (MiMo) -> Critic (DeepSeek) -> Verified Fix loop",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/kadro".to_string(),
            title_tr: t("Kadro (Persephone · Stolas · Köz)", "Swarm (Persephone · Stolas · Köz)").to_string(),
            description_tr: t(
                "/kadro <görev> — Persephone planlar, Stolas uygular, Köz doğrular (en fazla 1 yeniden deneme)",
                "/kadro <task> — Persephone plans, Stolas implements, Köz verifies (max 1 retry)",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/ajan".to_string(),
            title_tr: t("Harici Kodlama Ajanına Devret", "Delegate to External Coding Agent").to_string(),
            description_tr: t(
                "/ajan <claude|opencode|codex|cursor> <görev> — görevi kurulu harici ajana devreder",
                "/ajan <claude|opencode|codex|cursor> <task> — delegates the task to an installed external agent",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/gorsel".to_string(),
            title_tr: t("Görsel Oluştur (Sanat Yönetmeni)", "Generate Image (Art Director)").to_string(),
            description_tr: t(
                "Kısa açıklamayı stil ve ışıklandırmayla zenginleştirip hibrit motorla görsel üretir",
                "Expands your short description with style & lighting and generates an AI image",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/wiki".to_string(),
            title_tr: t("LLM-Wiki Derleyici", "LLM-Wiki Compiler").to_string(),
            description_tr: t(
                "Ham notları ve görevleri brain/wiki/ altında bağlantılı Markdown sayfalarına derler",
                "Compiles raw notes and tasks into interlinked Markdown pages under brain/wiki/",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/phoenix".to_string(),
            title_tr: t("Phoenix Yeniden Üretim Modu", "Phoenix Regeneration Mode").to_string(),
            description_tr: t(
                "Yamama yerine specs/, invariants ve evals üzerinden temiz modül yeniden üretir",
                "Regenerates a module cleanly from specs/, invariants, and eval contracts",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/caveman".to_string(),
            title_tr: t("Caveman Yoğun Çıktı Modu", "Caveman Dense Output Mode").to_string(),
            description_tr: t(
                "Dolgu kelimeleri keserek %65 daha az token ile yoğun teknik yanıt üretir",
                "Cuts conversational filler for ~65% lower output tokens and maximum density",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
        SlashCommandDef {
            command: "/retro".to_string(),
            title_tr: t("Trust Harness Retro Raporu", "Trust Harness Retro Report").to_string(),
            description_tr: t(
                "Engellenen ihlalleri, araç hatalarını ve yüksek mutasyonlu Phoenix adaylarını analiz eder",
                "Analyzes blocked hazards, tool errors, and high-mutation Phoenix candidates",
            )
            .to_string(),
            prompt_directive: String::new(),
            is_custom: false,
        },
    ];

    let cmd_dir = brain.root_dir.join("commands");
    if let Ok(entries) = fs::read_dir(&cmd_dir) {
        let mut custom_paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("md"))
            .collect();
        custom_paths.sort();
        for path in custom_paths.into_iter().take(24) {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let first_line = content
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or(stem)
                .trim_start_matches('#')
                .trim();
            cmds.push(SlashCommandDef {
                command: format!("/{}", stem.to_ascii_lowercase()),
                title_tr: first_line.chars().take(36).collect(),
                description_tr: t(
                    "Özel beyin komutu (brain/commands)",
                    "Custom brain command (brain/commands)",
                )
                .to_string(),
                prompt_directive: content.chars().take(1200).collect(),
                is_custom: true,
            });
        }
    }
    cmds
}

/// Parses a leading `/plan`, `/learn`, `/browser`, `/incele`, `/temizle`, or custom `/command`.
pub fn parse_slash_invocation(prompt: &str, brain: &BrainStore) -> ParsedSlashInvocation {
    let trimmed = prompt.trim();
    if !trimmed.starts_with('/') {
        return ParsedSlashInvocation::None;
    }
    let (head, rest) = match trimmed.split_once(char::is_whitespace) {
        Some((h, r)) => (h.trim(), r.trim().to_string()),
        None => (trimmed, String::new()),
    };
    let head_norm = normalize_turkish(head);
    match head_norm.as_str() {
        "/plan" => ParsedSlashInvocation::Plan(rest),
        "/grill-me" | "/grill" | "/sorustur" | "/netlestir" => ParsedSlashInvocation::GrillMe(rest),
        "/learn" | "/ogren" => ParsedSlashInvocation::Learn(rest),
        "/browser" | "/tarayici" => ParsedSlashInvocation::Browser(rest),
        "/incele" | "/review" | "/code" | "/kod" => ParsedSlashInvocation::Review(rest),
        "/temizle" | "/clear" => ParsedSlashInvocation::ClearChat,
        "/usemimobrain" | "/mimo" => ParsedSlashInvocation::UseBrain {
            mode: solar_common::AiBrainMode::MiMo,
            rest,
        },
        "/usedeepseekbrain" | "/deepseek" => ParsedSlashInvocation::UseBrain {
            mode: solar_common::AiBrainMode::DeepSeek,
            rest,
        },
        "/usehybridbrain" | "/hybrid" | "/hibrit" => ParsedSlashInvocation::UseBrain {
            mode: solar_common::AiBrainMode::Hybrid,
            rest,
        },
        "/useqwenbrain" | "/qwen" => ParsedSlashInvocation::UseBrain {
            mode: solar_common::AiBrainMode::Qwen,
            rest,
        },
        "/usemathbrain" | "/math" | "/matematik" => ParsedSlashInvocation::UseBrain {
            mode: solar_common::AiBrainMode::Math,
            rest,
        },
        "/useautobrain" | "/auto" | "/oto" => ParsedSlashInvocation::UseBrain {
            mode: solar_common::AiBrainMode::Auto,
            rest,
        },
        "/agentloop" | "/altajan" | "/subagents" => ParsedSlashInvocation::AgentLoop(rest),
        "/kadro" | "/swarm" => ParsedSlashInvocation::Swarm(rest),
        "/ajan" | "/agent" | "/delege" => {
            let (backend, prompt) = rest
                .split_once(char::is_whitespace)
                .map(|(b, p)| (b.trim().to_string(), p.trim().to_string()))
                .unwrap_or((rest.trim().to_string(), String::new()));
            ParsedSlashInvocation::DelegateAgent { backend, prompt }
        }
        "/gorsel" | "/imagine" | "/resim" | "/draw" | "/ciz" => {
            ParsedSlashInvocation::ImageGen(rest)
        }
        "/caveman" | "/yogun" | "/ters" => ParsedSlashInvocation::Custom {
            name: "/caveman".to_string(),
            directive: crate::prompt_enhancer::caveman_surface_directive().to_string(),
            rest,
        },
        "/phoenix" | "/regenerate" => ParsedSlashInvocation::Custom {
            name: "/phoenix".to_string(),
            directive: t(
                "AKTİF MOD — /phoenix (Phoenix Yeniden Üretim Mimarisi): Kodu yerinde yamamak (mutation) yerine önce modülün specs/, contracts/, invariants.md (.blaze-invariants.md) ve evals/ (test) dosyalarını oku. Davranış kontratını eksiksiz koruyacak temiz yeniden üretim planını veya kodunu yaz ve mutlaka eval/test komutuyla doğrula.",
                "ACTIVE MODE — /phoenix (Phoenix Regenerative Architecture): Instead of patching code in place, first inspect specs/, contracts/, invariants.md (.blaze-invariants.md), and evals/. Synthesize a clean replacement strictly honoring every contract and verify against executable evals/tests.",
            )
            .to_string(),
            rest,
        },
        "/wiki" | "/wiki-derle" | "/llm-wiki" => {
            let idx_preview = brain.read_wiki_index_preview(1200);
            let dir_text = format!(
                "{}\n\nMevcut Wiki İndeksi:\n{}",
                t(
                    "AKTİF MOD — /wiki (Karpathy İki Katmanlı LLM-Wiki Derleyici): brain/raw/ altındaki değişmez kaynaklara dokunmadan, yeni bilgileri ve mimari kararları [WIKI_YAZ: concepts | Başlık]\\n...[[baglanti]]...\\n[/WIKI_YAZ] (kategori: concepts, decisions veya projects) etiketiyle doğrudan derle.",
                    "ACTIVE MODE — /wiki (Karpathy Two-Layer LLM-Wiki Compiler): Keep brain/raw/ immutable while compiling synthesized pages via [WIKI_YAZ: concepts | Title]\\n...[[slug]]...\\n[/WIKI_YAZ] (category: concepts, decisions, or projects).",
                ),
                idx_preview
            );
            ParsedSlashInvocation::Custom {
                name: "/wiki".to_string(),
                directive: dir_text,
                rest,
            }
        }
        "/retro" | "/harness-retro" => {
            let report = brain.build_harness_retro_report();
            let dir_text = format!(
                "{}\n\n{}",
                t(
                    "AKTİF MOD — /retro (Katman 06 Trust Harness Retrospektifi): Aşağıdaki yerel araç izi raporunu analiz et; engellenen ihlalleri, sık değişen Phoenix adayı dosyaları ve eklenecek yeni .blaze-invariants.md / hafıza kurallarını somut maddelerle öner.",
                    "ACTIVE MODE — /retro (Layer 06 Trust Harness Retrospective): Analyze the local harness trace summary below; highlight blocked violations, high-mutation Phoenix candidates, and concrete .blaze-invariants.md rule improvements.",
                ),
                report
            );
            ParsedSlashInvocation::Custom {
                name: "/retro".to_string(),
                directive: dir_text,
                rest,
            }
        }
        _ => {
            for cmd in available_slash_commands(brain) {
                if cmd.is_custom && normalize_turkish(&cmd.command) == head_norm {
                    return ParsedSlashInvocation::Custom {
                        name: cmd.command,
                        directive: cmd.prompt_directive,
                        rest,
                    };
                }
            }
            ParsedSlashInvocation::None
        }
    }
}

/// Extracts `@relative/path` file mentions from a user prompt and resolves existing files inside
/// `project_dir` so their contents are automatically injected into the turn context.
pub fn extract_at_file_mentions(prompt: &str, project_dir: Option<&Path>, home_dir: &Path) -> String {
    let mut blocks: Vec<String> = Vec::new();
    for token in prompt.split_whitespace() {
        let Some(raw) = token.strip_prefix('@') else {
            continue;
        };
        let cleaned = raw.trim_matches(|c: char| matches!(c, ',' | '.' | ';' | ':' | ')' | ']'));
        if cleaned.is_empty() || cleaned.contains('@') {
            continue;
        }
        if let Ok((resolved, _)) = resolve_safe_workspace_path(cleaned, project_dir, home_dir) {
            if resolved.is_file() {
                if let Ok(content) = tool_read_file(cleaned, project_dir, home_dir) {
                    let capped: String = content.chars().take(6000).collect();
                    blocks.push(format!(
                        "[@{} {}]\n{}",
                        cleaned,
                        t("dosya içeriği", "file contents"),
                        capped
                    ));
                }
            } else if resolved.is_dir() {
                if let Ok(listing) = tool_list_dir(cleaned, project_dir, home_dir) {
                    blocks.push(format!(
                        "[@{} {}]\n{}",
                        cleaned,
                        t("klasör içeriği", "directory contents"),
                        listing
                    ));
                }
            }
        }
        if blocks.len() >= 4 {
            break;
        }
    }
    blocks.join("\n\n")
}

/// Finds the matching closing `]` for a tool tag starting at `open_idx` (`[`), properly ignoring
/// nested `[...]` and any `]` inside shell single/double quotes (with backslash escapes) while
/// not being tripped up by Turkish apostrophes inside words (e.g. `GitHub'dan`, `BlazeOS'un`).
pub fn find_matching_tool_bracket(s: &str, open_idx: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if bytes.get(open_idx) != Some(&b'[') {
        return None;
    }
    let mut depth = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;

    for (offset, &b) in bytes[open_idx..].iter().enumerate() {
        let idx = open_idx + offset;
        if escaped {
            escaped = false;
            continue;
        }
        if in_single {
            if b == b'\'' {
                in_single = false;
            }
            continue;
        }
        if in_double {
            if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_double = false;
            }
            continue;
        }
        match b {
            b'\\' => escaped = true,
            b'\'' => {
                // Only treat `'` as opening a shell quote when not attached to a preceding letter/digit
                let prev_is_word = idx > open_idx && {
                    let prev = bytes[idx - 1];
                    prev >= 0x80 || prev.is_ascii_alphanumeric()
                };
                if !prev_is_word {
                    in_single = true;
                }
            }
            b'"' => in_double = true,
            b'[' => depth += 1,
            b']' => {
                if depth > 0 {
                    depth -= 1;
                    if depth == 0 {
                        return Some(idx);
                    }
                }
            }
            _ => {}
        }
    }

    // Fallback when quotes inside the tag were unbalanced: match by pure bracket depth
    let mut fallback_depth = 0usize;
    for (offset, &b) in bytes[open_idx..].iter().enumerate() {
        match b {
            b'[' => fallback_depth += 1,
            b']' => {
                if fallback_depth > 0 {
                    fallback_depth -= 1;
                    if fallback_depth == 0 {
                        return Some(open_idx + offset);
                    }
                }
            }
            _ => {}
        }
    }
    s[open_idx + 1..].find(']').map(|rel| open_idx + 1 + rel)
}

/// Extracts the FIRST executable agent tool call emitted by the LLM in a turn so the multi-step
/// agent loop can execute it (or gate it behind approval) and feed the real result back.
pub fn extract_next_agent_tool_call(reply: &str) -> Option<AgentToolCall> {
    let mut cursor = 0;
    while let Some(open_rel) = reply[cursor..].find('[') {
        let open_idx = cursor + open_rel;
        let Some(close_idx) = find_matching_tool_bracket(reply, open_idx) else {
            break;
        };
        let inner = &reply[open_idx + 1..close_idx];
        if let Some((tag_raw, rest_raw)) = inner.trim().split_once(':') {
            let tag = normalize_turkish(tag_raw.trim());
            let rest = rest_raw.trim();
            match tag.as_str() {
                "dosya_oku" | "read_file" if !rest.is_empty() => {
                    return Some(AgentToolCall::ReadFile {
                        path: rest.to_string(),
                    });
                }
                "dizin_listele" | "list_dir" => {
                    return Some(AgentToolCall::ListDir {
                        path: rest.to_string(),
                    });
                }
                "kod_ara" | "search_code" if !rest.is_empty() => {
                    let (q, p) = rest
                        .split_once('|')
                        .map(|(a, b)| (a.trim().to_string(), b.trim().to_string()))
                        .unwrap_or_else(|| (rest.to_string(), ".".to_string()));
                    if !q.is_empty() {
                        return Some(AgentToolCall::SearchCode { query: q, path: p });
                    }
                }
                "komut_calistir" | "run_command" if !rest.is_empty() => {
                    if let Some((a, b)) = rest.split_once('|') {
                        let title = a.trim().to_string();
                        let cmd = b.trim().to_string();
                        if !cmd.is_empty() {
                            return Some(AgentToolCall::RunCommand {
                                title: if title.is_empty() {
                                    t("Komut çalıştır", "Run command").to_string()
                                } else {
                                    title
                                },
                                command: cmd,
                            });
                        }
                    } else {
                        let body_start = close_idx + 1;
                        let end_tag = if tag == "komut_calistir" {
                            "[/KOMUT_CALISTIR]"
                        } else {
                            "[/RUN_COMMAND]"
                        };
                        if let Some(end_rel) = reply[body_start..].find(end_tag) {
                            let cmd = reply[body_start..body_start + end_rel].trim().to_string();
                            if !cmd.is_empty() {
                                return Some(AgentToolCall::RunCommand {
                                    title: rest.to_string(),
                                    command: cmd,
                                });
                            }
                        } else {
                            return Some(AgentToolCall::RunCommand {
                                title: t("Komut çalıştır", "Run command").to_string(),
                                command: rest.to_string(),
                            });
                        }
                    }
                }
                "dosya_yaz" | "write_file" if !rest.is_empty() => {
                    let body_start = close_idx + 1;
                    let end_tag = if tag == "dosya_yaz" {
                        "[/DOSYA_YAZ]"
                    } else {
                        "[/WRITE_FILE]"
                    };
                    if let Some(end_rel) = reply[body_start..].find(end_tag) {
                        let content = reply[body_start..body_start + end_rel]
                            .trim_matches('\n')
                            .to_string();
                        return Some(AgentToolCall::WriteFile {
                            path: rest.to_string(),
                            content,
                        });
                    }
                }
                "dosya_duzenle" | "edit_file" if !rest.is_empty() => {
                    let body_start = close_idx + 1;
                    let close_candidates = ["[/DOSYA_DUZENLE]", "[/EDIT_FILE]"];
                    if let Some(end_rel) = close_candidates
                        .iter()
                        .filter_map(|ct| reply[body_start..].find(ct))
                        .min()
                    {
                        let body = &reply[body_start..body_start + end_rel];
                        if let Some((search, replace)) = parse_edit_search_replace_block(body) {
                            return Some(AgentToolCall::EditFile {
                                path: rest.to_string(),
                                search,
                                replace,
                            });
                        }
                    }
                }
                "tarayici" | "browser" if !rest.is_empty() => {
                    let (action, arg) = rest
                        .split_once('|')
                        .map(|(a, b)| (a.trim().to_string(), b.trim().to_string()))
                        .unwrap_or_else(|| (rest.to_string(), String::new()));
                    return Some(AgentToolCall::Browser { action, arg });
                }
                "web_oku" | "fetch_url" | "sayfa_oku" | "github_oku" if !rest.is_empty() => {
                    return Some(AgentToolCall::FetchUrl {
                        url: rest.trim_matches('`').trim().to_string(),
                    });
                }
                "web_ara" | "web_search" | "internet_ara" if !rest.is_empty() => {
                    return Some(AgentToolCall::WebSearch {
                        query: rest.trim_matches('`').trim_matches('"').trim().to_string(),
                    });
                }
                "sistem_teshis" | "sys_debug" | "sysdoctor" => {
                    let probe = if rest.is_empty() {
                        "full_report".to_string()
                    } else {
                        rest.trim_matches('`').trim().to_string()
                    };
                    return Some(AgentToolCall::SysDebug { probe });
                }
                "git_durum" | "git_inspect" if !rest.is_empty() => {
                    let (sub, p) = rest
                        .split_once('|')
                        .map(|(a, b)| (a.trim().to_string(), b.trim().to_string()))
                        .unwrap_or_else(|| (rest.trim().to_string(), ".".to_string()));
                    if !sub.is_empty() {
                        return Some(AgentToolCall::GitInspect {
                            subcommand: sub,
                            path: if p.is_empty() { ".".to_string() } else { p },
                        });
                    }
                }
                "test_calistir" | "run_tests" if !rest.is_empty() => {
                    let (title, cmd) = rest
                        .split_once('|')
                        .map(|(a, b)| (a.trim().to_string(), b.trim().to_string()))
                        .unwrap_or_else(|| {
                            (
                                t("Test çalıştır", "Run tests").to_string(),
                                rest.trim().to_string(),
                            )
                        });
                    if !cmd.is_empty() {
                        return Some(AgentToolCall::RunTests {
                            title: if title.is_empty() {
                                t("Test çalıştır", "Run tests").to_string()
                            } else {
                                title
                            },
                            command: cmd,
                        });
                    }
                }
                "ajan_delege" | "delegate_agent" if !rest.is_empty() => {
                    if let Some((b, p)) = rest.split_once('|') {
                        let (b, p) = (b.trim(), p.trim());
                        if !b.is_empty() && !p.is_empty() {
                            return Some(AgentToolCall::DelegateExternalAgent {
                                backend: b.to_string(),
                                prompt: p.to_string(),
                            });
                        }
                    }
                }
                "mcp_arac" | "mcp_tool" if !rest.is_empty() => {
                    let parts: Vec<&str> = rest.splitn(3, '|').map(|s| s.trim()).collect();
                    if parts.len() >= 2 && !parts[0].is_empty() && !parts[1].is_empty() {
                        let args_json = parts
                            .get(2)
                            .copied()
                            .filter(|s| !s.is_empty())
                            .unwrap_or("{}")
                            .to_string();
                        return Some(AgentToolCall::McpTool {
                            server_id: parts[0].to_string(),
                            tool: parts[1].to_string(),
                            args_json,
                        });
                    }
                }
                _ => {}
            }
        }
        cursor = open_idx + 1;
    }
    None
}

/// Extracts `[PLAN_OLUSTUR: title]\n...\n[/PLAN_OLUSTUR]` blocks for `/plan` mode.
pub fn extract_plan_cards_from_reply(
    reply: &str,
    brain: &BrainStore,
) -> (String, Vec<PendingPlanCard>) {
    let mut cleaned = String::with_capacity(reply.len());
    let mut cards = Vec::new();
    let mut cursor = 0;

    while let Some(rel) = reply[cursor..].find("[PLAN_OLUSTUR:") {
        let start = cursor + rel;
        let Some(hdr_end_rel) = reply[start..].find(']') else {
            break;
        };
        let hdr_end = start + hdr_end_rel;
        let title = reply[start + "[PLAN_OLUSTUR:".len()..hdr_end].trim();
        let body_start = hdr_end + 1;
        let Some(close_rel) = reply[body_start..].find("[/PLAN_OLUSTUR]") else {
            break;
        };
        let close_idx = body_start + close_rel;
        let content = reply[body_start..close_idx].trim().to_string();
        cleaned.push_str(&reply[cursor..start]);
        if !content.is_empty() {
            let final_title = if title.is_empty() {
                t("Uygulama Planı", "Implementation Plan")
            } else {
                title
            };
            let saved_path = save_plan_artifact(brain, final_title, &content)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            cards.push(PendingPlanCard {
                title: final_title.to_string(),
                path: saved_path,
                content,
            });
        }
        cursor = close_idx + "[/PLAN_OLUSTUR]".len();
    }
    cleaned.push_str(&reply[cursor..]);
    (cleaned.trim().to_string(), cards)
}

/// Extracts `[OGREN: başlık | kalıcı kural]` tags emitted in `/learn` mode and persists them.
pub fn extract_learned_tags_from_reply(
    reply: &str,
    brain: &BrainStore,
) -> (String, Vec<String>) {
    let mut cleaned = String::with_capacity(reply.len());
    let mut saved_notes = Vec::new();
    let mut cursor = 0;

    while let Some(rel) = reply[cursor..].find("[OGREN:") {
        let start = cursor + rel;
        let Some(end_rel) = reply[start..].find(']') else {
            break;
        };
        let end_idx = start + end_rel;
        let inner = reply[start + "[OGREN:".len()..end_idx].trim();
        cleaned.push_str(&reply[cursor..start]);
        if !inner.is_empty() {
            let default_title = t("Öğrenilen Kural", "Learned Rule");
            let (title, body) = inner
                .split_once('|')
                .map(|(a, b)| (a.trim(), b.trim()))
                .unwrap_or((default_title, inner));
            if !body.is_empty() && save_learned_knowledge(brain, title, body, false).is_ok() {
                saved_notes.push(format!("{}: {}", title, body));
            }
        }
        cursor = end_idx + 1;
    }
    cleaned.push_str(&reply[cursor..]);
    let (cleaned2, wiki_saved) = extract_wiki_tags_from_reply(&cleaned, brain);
    saved_notes.extend(wiki_saved);
    (cleaned2.trim().to_string(), saved_notes)
}

/// Extracts `[WIKI_YAZ: category | title]\n...\n[/WIKI_YAZ]` blocks emitted in `/wiki` mode,
/// persists them via `BrainStore::save_wiki_page`, and refreshes `brain/wiki/index.md`.
pub fn extract_wiki_tags_from_reply(reply: &str, brain: &BrainStore) -> (String, Vec<String>) {
    let mut cleaned = String::with_capacity(reply.len());
    let mut saved_pages = Vec::new();
    let mut cursor = 0;

    while let Some(rel) = reply[cursor..].find("[WIKI_YAZ:") {
        let start = cursor + rel;
        let Some(hdr_end_rel) = reply[start..].find(']') else {
            break;
        };
        let hdr_end = start + hdr_end_rel;
        let header = reply[start + "[WIKI_YAZ:".len()..hdr_end].trim();
        let body_start = hdr_end + 1;
        let Some(close_rel) = reply[body_start..].find("[/WIKI_YAZ]") else {
            break;
        };
        let close_idx = body_start + close_rel;
        let body = reply[body_start..close_idx].trim();
        cleaned.push_str(&reply[cursor..start]);

        let (cat, title) = header
            .split_once('|')
            .map(|(c, t)| (c.trim(), t.trim()))
            .unwrap_or(("concepts", header));
        if !title.is_empty() && !body.is_empty() {
            if let Ok(path) = brain.save_wiki_page(cat, title, body) {
                saved_pages.push(format!("wiki: {}", path.file_name().unwrap_or_default().to_string_lossy()));
            }
        }
        cursor = close_idx + "[/WIKI_YAZ]".len();
    }
    cleaned.push_str(&reply[cursor..]);
    (cleaned, saved_pages)
}

fn parse_edit_search_replace_block(body: &str) -> Option<(String, String)> {
    let mut in_search = false;
    let mut in_replace = false;
    let mut search_lines: Vec<&str> = Vec::new();
    let mut replace_lines: Vec<&str> = Vec::new();

    for line in body.lines() {
        let trimmed = line.trim();
        let upper = trimmed.to_ascii_uppercase();
        if upper.starts_with("<<<ESKI")
            || upper.starts_with("<<<OLD")
            || upper.starts_with("<<<SEARCH")
        {
            in_search = true;
            in_replace = false;
            continue;
        }
        if trimmed == "===" || trimmed == "=======" {
            if in_search {
                in_search = false;
                in_replace = true;
                continue;
            }
        }
        if upper.starts_with(">>>YENI")
            || upper.starts_with(">>>NEW")
            || upper.starts_with(">>>REPLACE")
        {
            break;
        }
        if in_search {
            search_lines.push(line);
        } else if in_replace {
            replace_lines.push(line);
        }
    }

    let search = search_lines.join("\n");
    if search.is_empty() {
        return None;
    }
    Some((search, replace_lines.join("\n")))
}

/// Extracts interactive `[SORU_SOR: Title]...[/SORU_SOR]` or `[GRILL_ME: Title]...[/GRILL_ME]`
/// clarification cards emitted either in `/grill-me` mode or autonomously by the model.
pub fn extract_grill_cards_from_reply(reply: &str) -> (String, Vec<GrillQuestionCard>) {
    let mut cleaned = reply.to_string();
    let mut cards: Vec<GrillQuestionCard> = Vec::new();

    for (open_pref, close_tag) in [
        ("[SORU_SOR:", "[/SORU_SOR]"),
        ("[GRILL_ME:", "[/GRILL_ME]"),
        ("[ASK_QUESTION:", "[/ASK_QUESTION]"),
    ] {
        loop {
            let upper = cleaned.to_ascii_uppercase();
            let Some(start) = upper.find(open_pref) else {
                break;
            };
            let Some(hdr_rel) = cleaned[start..].find(']') else {
                break;
            };
            let hdr_end = start + hdr_rel;
            let title = cleaned[start + open_pref.len()..hdr_end].trim().to_string();
            let body_start = hdr_end + 1;
            let Some(close_rel) = upper[body_start..].find(close_tag) else {
                break;
            };
            let close_idx = body_start + close_rel;
            let body = cleaned[body_start..close_idx].trim().to_string();
            cleaned.replace_range(start..close_idx + close_tag.len(), "");

            let questions = parse_grill_questions_body(&body);
            if !questions.is_empty() {
                cards.push(GrillQuestionCard {
                    title: if title.is_empty() {
                        t("Kararı Birlikte Netleştirelim", "Let's Clarify Together").to_string()
                    } else {
                        title
                    },
                    questions,
                    answered: false,
                });
            }
        }
    }

    (cleaned.trim().to_string(), cards)
}

fn parse_grill_questions_body(body: &str) -> Vec<GrillQuestionItem> {
    let mut items: Vec<GrillQuestionItem> = Vec::new();
    let mut current_q: Option<String> = None;
    let mut current_opts: Vec<GrillOptionItem> = Vec::new();

    let flush = |q: &mut Option<String>,
                 opts: &mut Vec<GrillOptionItem>,
                 out: &mut Vec<GrillQuestionItem>| {
        if let Some(q_text) = q.take() {
            if !opts.is_empty() {
                out.push(GrillQuestionItem {
                    question: q_text,
                    options: std::mem::take(opts),
                });
            }
        }
        opts.clear();
    };

    for raw_line in body.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        let is_opt = line.starts_with("- ")
            || line.starts_with("* ")
            || (line.len() > 3
                && line.as_bytes()[0].is_ascii_digit()
                && (line.as_bytes()[1] == b')' || line.as_bytes()[1] == b'.')
                && line.as_bytes()[2] == b' ');

        if lower.starts_with("soru:")
            || lower.starts_with("question:")
            || lower.starts_with("q:")
            || (line.ends_with('?') && !is_opt)
        {
            flush(&mut current_q, &mut current_opts, &mut items);
            let q_clean = line
                .split_once(':')
                .filter(|(k, _)| {
                    matches!(
                        k.trim().to_ascii_lowercase().as_str(),
                        "soru" | "question" | "q"
                    )
                })
                .map(|(_, v)| v.trim())
                .unwrap_or(line)
                .to_string();
            current_q = Some(q_clean);
        } else if is_opt {
            let mut opt_text = line
                .trim_start_matches("- ")
                .trim_start_matches("* ")
                .trim();
            if opt_text.len() > 3
                && opt_text.as_bytes()[0].is_ascii_digit()
                && (opt_text.as_bytes()[1] == b')' || opt_text.as_bytes()[1] == b'.')
                && opt_text.as_bytes()[2] == b' '
            {
                opt_text = opt_text[3..].trim();
            }
            let opt_lower = normalize_turkish(opt_text);
            let recommended = opt_lower.contains("(onerilen)")
                || opt_lower.contains("(recommended)")
                || opt_lower.starts_with("onerilen:");
            let label = opt_text
                .replace("(Önerilen)", "")
                .replace("(Onerilen)", "")
                .replace("(önerilen)", "")
                .replace("(Recommended)", "")
                .replace("(recommended)", "")
                .trim()
                .to_string();
            if !label.is_empty() {
                if current_q.is_none() {
                    current_q = Some(
                        t("Hangi yönü tercih edersin?", "Which direction do you prefer?")
                            .to_string(),
                    );
                }
                current_opts.push(GrillOptionItem { label, recommended });
            }
        } else if current_q.is_none() {
            current_q = Some(line.to_string());
        }
    }
    flush(&mut current_q, &mut current_opts, &mut items);
    items
}

/// Strips any stray internal agent tool tags so raw protocol markers never leak to chat bubbles.
pub fn strip_internal_agent_tags(reply: &str) -> String {
    let mut text = reply.to_string();
    // Strip block tags first
    for (open_pref, close_tag) in [
        ("[DOSYA_YAZ:", "[/DOSYA_YAZ]"),
        ("[WRITE_FILE:", "[/WRITE_FILE]"),
        ("[DOSYA_DUZENLE:", "[/DOSYA_DUZENLE]"),
        ("[EDIT_FILE:", "[/EDIT_FILE]"),
        ("[KOMUT_CALISTIR:", "[/KOMUT_CALISTIR]"),
        ("[RUN_COMMAND:", "[/RUN_COMMAND]"),
        ("[SORU_SOR:", "[/SORU_SOR]"),
        ("[GRILL_ME:", "[/GRILL_ME]"),
        ("[ASK_QUESTION:", "[/ASK_QUESTION]"),
    ] {
        while let Some(start) = text.find(open_pref) {
            if let Some(end_rel) = text[start..].find(close_tag) {
                text.replace_range(start..start + end_rel + close_tag.len(), "");
            } else {
                break;
            }
        }
    }
    let prefixes = [
        "[DOSYA_OKU:",
        "[DIZIN_LISTELE:",
        "[KOD_ARA:",
        "[KOMUT_CALISTIR:",
        "[TARAYICI:",
        "[WEB_OKU:",
        "[WEB_ARA:",
        "[WEB_SEARCH:",
        "[INTERNET_ARA:",
        "[FETCH_URL:",
        "[SAYFA_OKU:",
        "[GITHUB_OKU:",
        "[READ_FILE:",
        "[LIST_DIR:",
        "[SEARCH_CODE:",
        "[RUN_COMMAND:",
        "[BROWSER:",
        "[SISTEM_TESHIS:",
        "[SYS_DEBUG:",
        "[SYSDOCTOR:",
        "[GIT_DURUM:",
        "[GIT_INSPECT:",
        "[TEST_CALISTIR:",
        "[RUN_TESTS:",
        "[MCP_ARAC:",
        "[MCP_TOOL:",
        "[AJAN_DELEGE:",
        "[DELEGATE_AGENT:",
    ];
    for pref in prefixes {
        loop {
            let found = text
                .to_ascii_uppercase()
                .find(&pref.to_ascii_uppercase());
            let Some(start) = found else {
                break;
            };
            if let Some(end_idx) = find_matching_tool_bracket(&text, start) {
                text.replace_range(start..end_idx + 1, "");
            } else {
                break;
            }
        }
    }
    text.trim().to_string()
}

/// Returns true if `reply` contained an internal tool tag at the tail (or anywhere unexecuted)
/// so `blazeai.rs` knows that stripping the tag left an incomplete lead-in fragment (e.g.
/// `"Tamam bakalım, Cargo.toml'a koyalım, projenin temel [DOSYA_OKU: Cargo.toml]"`) and MUST
/// run a final synthesis pass instead of returning the cut-off half-sentence!
pub fn reply_ended_with_stripped_tool_tag(raw_reply: &str) -> bool {
    let trimmed = raw_reply.trim_end();
    if !trimmed.ends_with(']') {
        return extract_next_agent_tool_call(raw_reply).is_some();
    }
    extract_next_agent_tool_call(raw_reply).is_some()
        || strip_internal_agent_tags(trimmed).len() + 6 < trimmed.len()
}

pub fn build_command_approval_proposal(title: &str, command: &str) -> PendingCommandProposal {
    let (needs_sudo, blocked_reason) = match validate_safe_command_proposal(command) {
        Ok(sudo) => (sudo, None),
        Err(reason) => (false, Some(localize_safety_shield_reason(reason))),
    };
    PendingCommandProposal {
        title: title.to_string(),
        command: command.to_string(),
        needs_sudo,
        blocked_reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use solar_common::OmnibarConfig;

    #[test]
    fn permission_matrix_and_core_safety_shield_work_across_all_4_tiers() {
        // Default mode is `Default`
        let cfg = OmnibarConfig::default();
        assert_eq!(cfg.ai_permission_mode, AgentPermissionMode::Default);

        // RequestReview requires approval even for read-only
        assert!(matches!(
            evaluate_permission(
                AgentPermissionMode::RequestReview,
                ToolActionKind::ReadOnly,
                "src/main.rs",
                true
            ),
            PermissionDecision::RequireApproval(_)
        ));

        // Default allows read-only automatically, requires approval for writes & shell
        assert_eq!(
            evaluate_permission(
                AgentPermissionMode::Default,
                ToolActionKind::ReadOnly,
                "src/main.rs",
                true
            ),
            PermissionDecision::AllowAuto
        );
        assert!(matches!(
            evaluate_permission(
                AgentPermissionMode::Default,
                ToolActionKind::SafeShellCommand,
                "cargo check",
                true
            ),
            PermissionDecision::RequireApproval(_)
        ));

        // Auto allows safe commands and in-project writes, gates sudo/rm & out-of-project writes
        assert_eq!(
            evaluate_permission(
                AgentPermissionMode::Auto,
                ToolActionKind::SafeShellCommand,
                "cargo check",
                true
            ),
            PermissionDecision::AllowAuto
        );
        assert!(matches!(
            evaluate_permission(
                AgentPermissionMode::Auto,
                ToolActionKind::SafeShellCommand,
                "rm -rf build_dir",
                true
            ),
            PermissionDecision::RequireApproval(_)
        ));
        assert!(matches!(
            evaluate_permission(
                AgentPermissionMode::Auto,
                ToolActionKind::WorkspaceWrite,
                "/tmp/outside.txt",
                false
            ),
            PermissionDecision::RequireApproval(_)
        ));

        // Turbo allows non-sudo commands & writes, yet Core Safety Shield ALWAYS blocks catastrophic cmds & secrets!
        assert_eq!(
            evaluate_permission(
                AgentPermissionMode::Turbo,
                ToolActionKind::SafeShellCommand,
                "cargo test",
                true
            ),
            PermissionDecision::AllowAuto
        );
        assert!(matches!(
            evaluate_permission(
                AgentPermissionMode::Turbo,
                ToolActionKind::SafeShellCommand,
                "rm -rf /",
                true
            ),
            PermissionDecision::Deny(_)
        ));
        assert!(matches!(
            evaluate_permission(
                AgentPermissionMode::Turbo,
                ToolActionKind::ReadOnly,
                "/home/user/.blaze-signing/key.gpg",
                true
            ),
            PermissionDecision::Deny(_)
        ));
        assert!(matches!(
            evaluate_permission(
                AgentPermissionMode::Turbo,
                ToolActionKind::ReadOnly,
                "/home/user/.config/solarui/blazeai_secrets.json",
                true
            ),
            PermissionDecision::Deny(_)
        ));
    }

    #[test]
    fn workspace_tools_slash_commands_mentions_plan_and_learn_work() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let proj = home.join("my_app");
        fs::create_dir_all(proj.join("src")).unwrap();
        fs::write(
            proj.join("src/main.rs"),
            "fn main() {\n    println!(\"Merhaba BlazeOS\");\n}\n",
        )
        .unwrap();

        let read_out = tool_read_file("src/main.rs", Some(&proj), &home).unwrap();
        assert!(read_out.contains("Merhaba BlazeOS"));
        assert!(read_out.contains("   1 | fn main()"));

        let list_out = tool_list_dir(".", Some(&proj), &home).unwrap();
        assert!(list_out.contains("[D] src/"));

        let search_out = tool_search_code("BlazeOS", ".", Some(&proj), &home).unwrap();
        assert!(search_out.contains("src/main.rs:2"));

        let mentions = list_workspace_files_for_mention(&proj, "main", 10);
        assert!(mentions.iter().any(|(p, is_dir)| p == "src/main.rs" && !is_dir));

        let at_ctx = extract_at_file_mentions("Şu @src/main.rs dosyasını incele", Some(&proj), &home);
        assert!(at_ctx.contains("Merhaba BlazeOS"));

        // Slash commands + /plan + /learn + custom brain/commands/*.md
        let brain = BrainStore::open_in_dir(tmp.path().join("brain"));
        assert_eq!(
            parse_slash_invocation("/plan Yeni modül tasarla", &brain),
            ParsedSlashInvocation::Plan("Yeni modül tasarla".to_string())
        );
        assert_eq!(
            parse_slash_invocation("/browser https://example.com aç", &brain),
            ParsedSlashInvocation::Browser("https://example.com aç".to_string())
        );

        save_learned_knowledge(&brain, "Rust Kuralı", "Her zaman cargo test çalıştır", true).unwrap();
        let cmds = available_slash_commands(&brain);
        assert!(cmds.iter().any(|c| c.command == "/rust-kurali" && c.is_custom));

        let (clean_p, plans) = extract_plan_cards_from_reply(
            "Hazırladım.\n[PLAN_OLUSTUR: Örnek Plan]\n1. Adım bir\n2. Adım iki\n[/PLAN_OLUSTUR]",
            &brain,
        );
        assert_eq!(clean_p, "Hazırladım.");
        assert_eq!(plans.len(), 1);
        assert!(Path::new(&plans[0].path).is_file());

        let (clean_l, learned) = extract_learned_tags_from_reply(
            "Not ettim. [OGREN: Fedora | dnf5 kullan]",
            &brain,
        );
        assert_eq!(clean_l, "Not ettim.");
        assert_eq!(learned.len(), 1);

        assert_eq!(
            extract_next_agent_tool_call("Bakıyorum [DOSYA_OKU: src/main.rs]"),
            Some(AgentToolCall::ReadFile {
                path: "src/main.rs".to_string()
            })
        );
        assert_eq!(
            extract_next_agent_tool_call("[TARAYICI: ac | https://example.com]"),
            Some(AgentToolCall::Browser {
                action: "ac".to_string(),
                arg: "https://example.com".to_string()
            })
        );
        assert_eq!(
            extract_next_agent_tool_call("[WEB_OKU: https://github.com/ProjectBlaze-Staging]"),
            Some(AgentToolCall::FetchUrl {
                url: "https://github.com/ProjectBlaze-Staging".to_string()
            })
        );
        // Nested brackets inside quotes AND Turkish apostrophe in title must NOT truncate command
        let complex_cmd = "[KOMUT_CALISTIR: GitHub'dan çek | python3 -c 'import json; print(d[\"name\"][:5])']";
        assert_eq!(
            extract_next_agent_tool_call(complex_cmd),
            Some(AgentToolCall::RunCommand {
                title: "GitHub'dan çek".to_string(),
                command: "python3 -c 'import json; print(d[\"name\"][:5])'".to_string()
            })
        );
        assert_eq!(
            strip_internal_agent_tags(&format!("Ön yazı {} son yazı", complex_cmd)),
            "Ön yazı  son yazı"
        );
        assert_eq!(
            strip_internal_agent_tags("Bakıyorum [WEB_OKU: https://github.com/ProjectBlaze-Staging]"),
            "Bakıyorum"
        );
    }

    #[test]
    fn bilingual_permissions_safety_shield_and_slash_commands_work() {
        let _lang_guard = crate::blazeai::UiLangTestGuard::set(solar_common::UiLang::En);
        assert_eq!(permission_mode_title(AgentPermissionMode::RequestReview), "Request Review");
        assert_eq!(permission_mode_title(AgentPermissionMode::Default), "Default");
        assert_eq!(permission_mode_title(AgentPermissionMode::Auto), "Auto");
        assert_eq!(permission_mode_title(AgentPermissionMode::Turbo), "Turbo");
        assert!(permission_mode_description(AgentPermissionMode::Turbo).contains("Core Safety Shield"));

        match evaluate_permission(
            AgentPermissionMode::Turbo,
            ToolActionKind::SafeShellCommand,
            "rm -rf /",
            true,
        ) {
            PermissionDecision::Deny(reason) => assert!(reason.contains("Core Safety Shield")),
            other => panic!("Expected Deny, got {:?}", other),
        }

        match evaluate_permission(
            AgentPermissionMode::RequestReview,
            ToolActionKind::ReadOnly,
            "src/main.rs",
            true,
        ) {
            PermissionDecision::RequireApproval(reason) => {
                assert!(reason.contains("Request Review mode"));
            }
            other => panic!("Expected RequireApproval, got {:?}", other),
        }

        let tmp = tempfile::tempdir().unwrap();
        let brain = BrainStore::open_in_dir(tmp.path().join("brain"));
        let cmds = available_slash_commands(&brain);
        let plan = cmds.iter().find(|c| c.command == "/plan").unwrap();
        assert_eq!(plan.title_tr, "Create Plan");
        assert!(plan.description_tr.contains("implementation plan"));
        assert_eq!(
            parse_slash_invocation("/review src/main.rs", &brain),
            ParsedSlashInvocation::Review("src/main.rs".to_string())
        );
    }

    #[test]
    fn plan_mode_hard_denies_writes_and_commands_even_in_turbo() {
        assert!(matches!(
            evaluate_permission_with_plan(
                AgentPermissionMode::Turbo,
                ToolActionKind::WorkspaceWrite,
                "src/main.rs",
                true,
                true
            ),
            PermissionDecision::Deny(_)
        ));
        assert!(matches!(
            evaluate_permission_with_plan(
                AgentPermissionMode::Turbo,
                ToolActionKind::SafeShellCommand,
                "cargo build",
                true,
                true
            ),
            PermissionDecision::Deny(_)
        ));
        // ReadOnly remains permitted during /plan in Turbo
        assert_eq!(
            evaluate_permission_with_plan(
                AgentPermissionMode::Turbo,
                ToolActionKind::ReadOnly,
                "src/main.rs",
                true,
                true
            ),
            PermissionDecision::AllowAuto
        );
    }

    #[test]
    fn surgical_edit_tool_parses_applies_and_computes_exact_diff() {
        let reply = "Duzenliyorum:\n[DOSYA_DUZENLE: app.rs]\n<<<ESKI\nlet port = 3000;\n===\nlet port = 8080;\nlet host = \"127.0.0.1\";\n>>>YENI\n[/DOSYA_DUZENLE]";
        let call = extract_next_agent_tool_call(reply).expect("EditFile call");
        match call {
            AgentToolCall::EditFile {
                path,
                search,
                replace,
            } => {
                assert_eq!(path, "app.rs");
                let tmp = tempfile::tempdir().unwrap();
                let proj = tmp.path().join("proj");
                fs::create_dir_all(&proj).unwrap();
                fs::write(proj.join("app.rs"), "fn main() {\nlet port = 3000;\n}\n").unwrap();

                let (_, diff) =
                    tool_edit_file_auto(&path, &search, &replace, Some(&proj), tmp.path()).unwrap();
                assert_eq!(diff.path, "app.rs");
                assert_eq!(diff.added, 2);
                assert_eq!(diff.removed, 1);
                assert!(diff.unified_diff.contains("-let port = 3000;"));
                assert!(diff.unified_diff.contains("+let port = 8080;"));

                // Missing block errors cleanly without modifying file
                assert!(
                    tool_edit_file_auto(&path, "nonexistent_line", "x", Some(&proj), tmp.path())
                        .is_err()
                );
            }
            other => panic!("Expected EditFile, got {:?}", other),
        }
    }

    #[test]
    fn grill_me_slash_command_and_question_cards_parse_cleanly() {
        let tmp = tempfile::tempdir().unwrap();
        let brain = BrainStore::open_in_dir(tmp.path().join("brain"));
        assert_eq!(
            parse_slash_invocation("/grill-me Yeni tema motoru", &brain),
            ParsedSlashInvocation::GrillMe("Yeni tema motoru".to_string())
        );

        let reply = "Baslamadan once iki kucuk karar:\n\
[SORU_SOR: Mimari Secimi]\n\
Soru: Veritabani olarak hangisini kullanalim?\n\
- (Önerilen) SQLite yerel dosya\n\
- PostgreSQL konteyner\n\
Soru: Arayuz modu ne olsun?\n\
- Minimal koyu tema\n\
- Buzlu cam\n\
[/SORU_SOR]";
        let (cleaned, cards) = extract_grill_cards_from_reply(reply);
        assert_eq!(cleaned, "Baslamadan once iki kucuk karar:");
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].title, "Mimari Secimi");
        assert_eq!(cards[0].questions.len(), 2);
        assert!(cards[0].questions[0].options[0].recommended);
        assert_eq!(cards[0].questions[0].options[0].label, "SQLite yerel dosya");
        assert!(!cards[0].questions[0].options[1].recommended);
    }

    #[test]
    fn trust_harness_invariants_and_devfest_slash_modes_work() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home_user");
        let proj = home.join("Proj");
        fs::create_dir_all(&proj).unwrap();
        fs::write(proj.join(".blaze-invariants.md"), "FORBID: unsafe_legacy_api(\n").unwrap();

        // 1. .blaze-invariants.md FORBID pattern blocks write before touching disk
        let err = validate_project_invariants_pre_write(
            &proj.join("src/lib.rs"),
            "fn run() { unsafe_legacy_api(); }",
            Some(&proj),
            &home,
        )
        .unwrap_err();
        assert!(err.contains("unsafe_legacy_api("));

        // 1b. .blaze-invariants.md itself is write-protected against agent tampering
        assert!(validate_project_invariants_pre_write(
            &proj.join(".blaze-invariants.md"),
            "# wiped",
            Some(&proj),
            &home,
        )
        .is_err());

        // 1c. Approval-card path (`apply_approved_file_proposal`, used in Default/RequestReview) also enforces invariants
        let bad_prop = PendingFileProposal {
            display_path: proj.join("src/bypass.rs").to_string_lossy().to_string(),
            content: "fn x() { unsafe_legacy_api(); }".to_string(),
            applied: false,
        };
        assert!(apply_approved_file_proposal(&bad_prop, &home).is_err());

        // 2. Hardcoded developer $HOME blocked inside distributable solarui/crates/ path
        let distro_file = home.join("BlazeFedora/solarui/crates/solar-shell/src/demo.rs");
        let bad_code = format!("let p = \"{}/secret.txt\";", home.display());
        assert!(validate_project_invariants_pre_write(
            &distro_file,
            &bad_code,
            Some(&proj),
            &home
        )
        .is_err());

        // 3. /wiki, /phoenix, /caveman, and /retro slash invocations resolve cleanly
        let brain = BrainStore::open_in_dir(tmp.path().join("brain"));
        assert!(matches!(
            parse_slash_invocation("/phoenix odeme modulu", &brain),
            ParsedSlashInvocation::Custom { ref name, .. } if name == "/phoenix"
        ));
        assert!(matches!(
            parse_slash_invocation("/wiki yeni mimari notlar", &brain),
            ParsedSlashInvocation::Custom { ref name, .. } if name == "/wiki"
        ));
        assert!(matches!(
            parse_slash_invocation("/caveman kisa ozet", &brain),
            ParsedSlashInvocation::Custom { ref name, .. } if name == "/caveman"
        ));
        assert!(matches!(
            parse_slash_invocation("/retro", &brain),
            ParsedSlashInvocation::Custom { ref name, .. } if name == "/retro"
        ));

        // 4. [WIKI_YAZ] block compiles directly into brain/wiki/ and updates index.md
        let wiki_reply = "Derlendi:\n[WIKI_YAZ: decisions | ADR Test Karari]\nBaglanti: [[phoenix]]\n[/WIKI_YAZ]";
        let (clean_w, saved_w) = extract_learned_tags_from_reply(wiki_reply, &brain);
        assert_eq!(clean_w, "Derlendi:");
        assert_eq!(saved_w.len(), 1);
        assert!(brain.read_wiki_index_preview(500).contains("[[adr-test-karari]]"));
    }

    #[test]
    fn phase1_agent_hub_permissions_secret_shield_and_git_inspect() {
        // 1. Secret shield blocks blazeai_mcp_secrets.json even in Turbo mode
        assert!(is_sensitive_secret_path("~/.config/solarui/blazeai_mcp_secrets.json"));
        assert!(matches!(
            evaluate_permission_with_plan(
                AgentPermissionMode::Turbo,
                ToolActionKind::ReadOnly,
                "/tmp/user/.config/solarui/blazeai_mcp_secrets.json",
                true,
                false,
            ),
            PermissionDecision::Deny(_)
        ));

        // 2. /plan mode hard read-only lock denies McpMutation, ExternalAgentDelegate, SystemRepair
        // while still allowing McpRead and ReadOnly
        assert!(matches!(
            evaluate_permission_with_plan(
                AgentPermissionMode::Turbo,
                ToolActionKind::McpMutation,
                "github.delete_repo",
                true,
                true,
            ),
            PermissionDecision::Deny(_)
        ));
        assert!(matches!(
            evaluate_permission_with_plan(
                AgentPermissionMode::Turbo,
                ToolActionKind::ExternalAgentDelegate,
                "claude",
                true,
                true,
            ),
            PermissionDecision::Deny(_)
        ));
        assert!(matches!(
            evaluate_permission_with_plan(
                AgentPermissionMode::Turbo,
                ToolActionKind::SystemRepair,
                "systemctl --user restart pipewire.service",
                true,
                true,
            ),
            PermissionDecision::Deny(_)
        ));
        assert!(matches!(
            evaluate_permission_with_plan(
                AgentPermissionMode::Default,
                ToolActionKind::McpRead,
                "github.list_issues",
                true,
                true,
            ),
            PermissionDecision::AllowAuto
        ));

        // 3. Even in Auto mode, McpMutation and SystemRepair require explicit user approval
        assert!(matches!(
            evaluate_permission(
                AgentPermissionMode::Auto,
                ToolActionKind::McpMutation,
                "cloudflare.deploy",
                true,
            ),
            PermissionDecision::RequireApproval(_)
        ));
        assert!(matches!(
            evaluate_permission(
                AgentPermissionMode::Auto,
                ToolActionKind::SystemRepair,
                "blaze-doctor fix --all-safe --dry-run",
                true,
            ),
            PermissionDecision::RequireApproval(_)
        ));
        // Even in Turbo mode, non-sudo SystemRepair still requires explicit user approval
        assert!(matches!(
            evaluate_permission(
                AgentPermissionMode::Turbo,
                ToolActionKind::SystemRepair,
                "systemctl --user restart pipewire.service",
                true,
            ),
            PermissionDecision::RequireApproval(_)
        ));
        // Core Safety Shield blocks destructive SystemRepair even in Turbo mode
        assert!(matches!(
            evaluate_permission(
                AgentPermissionMode::Turbo,
                ToolActionKind::SystemRepair,
                "rm -rf /",
                true,
            ),
            PermissionDecision::Deny(_)
        ));

        // 4. New Phase 1 tool tag extraction + stripping
        assert_eq!(
            extract_next_agent_tool_call("Kontrol ediyorum [SISTEM_TESHIS: doctor]"),
            Some(AgentToolCall::SysDebug {
                probe: "doctor".to_string()
            })
        );
        assert_eq!(
            extract_next_agent_tool_call("[GIT_DURUM: status | .]"),
            Some(AgentToolCall::GitInspect {
                subcommand: "status".to_string(),
                path: ".".to_string()
            })
        );
        assert_eq!(
            extract_next_agent_tool_call("[TEST_CALISTIR: Unit Tests | cargo test --lib]"),
            Some(AgentToolCall::RunTests {
                title: "Unit Tests".to_string(),
                command: "cargo test --lib".to_string()
            })
        );
        assert_eq!(
            strip_internal_agent_tags("Hazir [SISTEM_TESHIS: boot_state] [GIT_DURUM: log | .] bitti."),
            "Hazir   bitti."
        );
        assert_eq!(
            extract_next_agent_tool_call(
                r#"Kontrol ediyorum [MCP_ARAC: github | list_repos | {"owner":"DarkMorpheus-pc"}]"#
            ),
            Some(AgentToolCall::McpTool {
                server_id: "github".to_string(),
                tool: "list_repos".to_string(),
                args_json: r#"{"owner":"DarkMorpheus-pc"}"#.to_string(),
            })
        );
        assert_eq!(
            strip_internal_agent_tags(r#"Sonuc [MCP_ARAC: figma | get_file | {}] tamam."#),
            "Sonuc  tamam."
        );

        // 5. tool_git_inspect strictly enforces allowlist and works on a real temp git repo
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let repo = home.join("demo_repo");
        fs::create_dir_all(&repo).unwrap();
        let init_ok = Command::new("/usr/bin/git")
            .args(["init", "-q"])
            .current_dir(&repo)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if init_ok {
            fs::write(repo.join("README.md"), "# Demo\n").unwrap();
            let status_out = tool_git_inspect("status", ".", Some(&repo), home).unwrap();
            assert!(status_out.contains("README.md"));
            assert!(tool_git_inspect("push", ".", Some(&repo), home).is_err());
            assert!(tool_git_inspect("status; rm -rf /", ".", Some(&repo), home).is_err());
        }
    }

    #[test]
    fn cyber_mode_forces_approval_on_host_mutations_even_in_turbo() {
        for mode in [AgentPermissionMode::Auto, AgentPermissionMode::Turbo] {
            for (kind, detail) in [
                (ToolActionKind::WorkspaceWrite, "src/main.rs"),
                (ToolActionKind::SafeShellCommand, "cargo test"),
                (ToolActionKind::SensitiveShellCommand, "sudo dnf5 check"),
                (ToolActionKind::BrowserInteract, "click"),
                (ToolActionKind::McpMutation, "github.create_issue"),
                (ToolActionKind::ExternalAgentDelegate, "claude"),
                (ToolActionKind::SystemRepair, "systemctl --user restart pipewire.service"),
            ] {
                let decision = evaluate_permission_with_cyber(
                    mode,
                    kind,
                    detail,
                    true,  // within_project
                    false, // is_plan_mode
                    true,  // cyber_mode_enabled
                );
                assert!(
                    matches!(decision, PermissionDecision::RequireApproval(_)),
                    "expected RequireApproval in Cyber Mode for {:?} under {:?}, got {:?}",
                    kind,
                    mode,
                    decision
                );
            }

            // Read-only actions stay AutoAllowed in Auto/Turbo when Cyber Mode is active
            for (kind, detail) in [
                (ToolActionKind::ReadOnly, "src/lib.rs"),
                (ToolActionKind::BrowserRead, "https://osv.dev"),
                (ToolActionKind::McpRead, "github.list_issues"),
            ] {
                assert_eq!(
                    evaluate_permission_with_cyber(mode, kind, detail, true, false, true),
                    PermissionDecision::AllowAuto
                );
            }
        }

        // /plan hard-deny still takes precedence over Cyber Mode RequireApproval
        assert!(matches!(
            evaluate_permission_with_cyber(
                AgentPermissionMode::Turbo,
                ToolActionKind::WorkspaceWrite,
                "src/main.rs",
                true,
                true, // is_plan_mode
                true, // cyber_mode_enabled
            ),
            PermissionDecision::Deny(_)
        ));

        // Core Safety Shield & secret shield still hard-deny even in Cyber Mode
        assert!(matches!(
            evaluate_permission_with_cyber(
                AgentPermissionMode::Turbo,
                ToolActionKind::SafeShellCommand,
                "rm -rf /",
                true,
                false,
                true,
            ),
            PermissionDecision::Deny(_)
        ));
        assert!(matches!(
            evaluate_permission_with_cyber(
                AgentPermissionMode::Turbo,
                ToolActionKind::ReadOnly,
                "~/.config/solarui/blazeai_secrets.json",
                true,
                false,
                true,
            ),
            PermissionDecision::Deny(_)
        ));

        // evaluate_permission_with_plan continues delegating with cyber_mode_enabled=false
        assert_eq!(
            evaluate_permission_with_plan(
                AgentPermissionMode::Turbo,
                ToolActionKind::WorkspaceWrite,
                "src/main.rs",
                true,
                false,
            ),
            PermissionDecision::AllowAuto
        );
    }
}
