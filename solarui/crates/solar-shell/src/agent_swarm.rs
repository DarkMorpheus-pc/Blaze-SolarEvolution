// ==============================================================================
// Blaze AI Motion — Multi-Agent Swarm Orchestrator (`/kadro <görev>` · `/swarm <task>`)
// Deterministic pipeline:  Persephone (Architect, read-only plan)
//                       -> Approval gate (writes pending approval stop the run)
//                       -> Stolas (Implementer)  -> Köz (Verifier, `VERDICT:` line)
// Bounded retries (`MAX_SWARM_RETRIES = 1`), cancellation between stages, and every
// role turn runs through the normal agent loop, so `/plan` read-only lock, the 4-tier
// permission policy, the Core Safety Shield, diffs and approval cards all stay in force.
// The orchestrator itself is pure (injectable turn runner) and unit-tested with mocks.
// ==============================================================================

use serde::{Deserialize, Serialize};
use solar_common::{t, CompanionCharacter};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

pub const MAX_SWARM_RETRIES: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwarmStage {
    Planning,
    AwaitingApproval,
    Implementing,
    Verifying,
    Retrying,
    Completed,
    Failed,
    Cancelled,
}

impl SwarmStage {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Planning => t("Planlıyor", "Planning"),
            Self::AwaitingApproval => t("Onay Bekliyor", "Awaiting Approval"),
            Self::Implementing => t("Uyguluyor", "Implementing"),
            Self::Verifying => t("Doğruluyor", "Verifying"),
            Self::Retrying => t("Yeniden Deniyor", "Retrying"),
            Self::Completed => t("Tamamlandı", "Completed"),
            Self::Failed => t("Başarısız", "Failed"),
            Self::Cancelled => t("İptal", "Cancelled"),
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::AwaitingApproval | Self::Completed | Self::Failed | Self::Cancelled
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwarmRole {
    Architect,
    Implementer,
    Verifier,
}

impl SwarmRole {
    pub fn character(&self) -> CompanionCharacter {
        match self {
            Self::Architect => CompanionCharacter::Persephone,
            Self::Implementer => CompanionCharacter::Stolas,
            Self::Verifier => CompanionCharacter::Koz,
        }
    }

    pub fn role_name(&self) -> &'static str {
        match self {
            Self::Architect => t("Baş Mimar", "Lead Architect"),
            Self::Implementer => t("Uygulayıcı", "Implementer"),
            Self::Verifier => t("Doğrulayıcı (QA)", "Verifier (QA)"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SwarmTaskCard {
    pub character: String,
    pub role_name: String,
    pub stage: SwarmStage,
    pub summary: String,
    pub elapsed_secs: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SwarmTurnResult {
    pub text: String,
    /// File/command proposals that still wait for the user's approval.
    pub pending_approvals: usize,
    pub changed_files: usize,
}

pub trait SwarmTurnRunner {
    fn run_turn(&mut self, role: SwarmRole, prompt: &str) -> Result<SwarmTurnResult, String>;
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SwarmOutcome {
    pub goal: String,
    pub final_stage: SwarmStage,
    pub cards: Vec<SwarmTaskCard>,
    pub plan_text: String,
    pub verdict: Option<String>,
    pub retries_used: usize,
    pub summary: String,
    pub finished_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwarmVerdict {
    Pass,
    Fail(String),
    Unknown,
}

fn starts_with_word(s: &str, word: &str) -> bool {
    if !s.starts_with(word) {
        return false;
    }
    s[word.len()..]
        .chars()
        .next()
        .map(|c| !c.is_alphanumeric())
        .unwrap_or(true)
}

/// Reads the LAST `VERDICT:` line (case-insensitive). Missing/garbled verdicts are `Unknown`
/// and are treated as NOT verified.
pub fn parse_verdict(text: &str) -> SwarmVerdict {
    for line in text.lines().rev() {
        let l = line.trim().trim_matches(|c| c == '*' || c == '`' || c == '#').trim();
        let lower = l.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("verdict:") {
            let rest = rest.trim();
            if starts_with_word(rest, "pass") {
                return SwarmVerdict::Pass;
            }
            if starts_with_word(rest, "fail") {
                let orig_rest = l["verdict:".len()..].trim();
                let reason = orig_rest["fail".len()..]
                    .trim_start_matches([':', '-', ' '])
                    .trim();
                return SwarmVerdict::Fail(if reason.is_empty() {
                    "unspecified".to_string()
                } else {
                    reason.chars().take(240).collect()
                });
            }
        }
    }
    SwarmVerdict::Unknown
}

pub fn architect_prompt(goal: &str) -> String {
    format!(
        "{}\n\nGOAL: {}",
        t(
            "SWARM ROLÜ: Baş Mimar (Persephone). SALT-OKUNUR çalış: dosya yazma, komut çalıştırma veya düzenleme etiketi ÜRETME. Yalnızca [DOSYA_OKU]/[DIZIN_LISTELE]/[KOD_ARA]/[GIT_DURUM]/[SISTEM_TESHIS] ile incele. Çıktı: numaralı uygulama adımları, değişecek dosyalar ve son satırda `DOGRULA: <tek satır test/komut>`.",
            "SWARM ROLE: Lead Architect (Persephone). Work READ-ONLY: emit NO write, edit or command tags. Inspect only with [READ_FILE]/[LIST_DIR]/[SEARCH_CODE]/[GIT_INSPECT]/[SYS_DEBUG]. Output: numbered implementation steps, files to change, and a final line `VERIFY: <single-line test/command>`.",
        ),
        goal
    )
}

pub fn implementer_prompt(goal: &str, plan: &str) -> String {
    format!(
        "{}\n\nGOAL: {}\n\nPLAN:\n{}",
        t(
            "SWARM ROLÜ: Uygulayıcı (Stolas). Aşağıdaki planı hedefli [DOSYA_DUZENLE] yamalarıyla uygula; izin kipi onay isterse onay kartı üretmen yeterli. Sonunda ne değiştirdiğini kısaca özetle.",
            "SWARM ROLE: Implementer (Stolas). Apply the plan below with surgical [EDIT_FILE] patches; approval cards are fine when the permission mode asks for them. End with a short summary of what changed.",
        ),
        goal,
        plan
    )
}

pub fn verifier_prompt(goal: &str, plan: &str, impl_summary: &str) -> String {
    format!(
        "{}\n\nGOAL: {}\n\nPLAN:\n{}\n\nIMPLEMENTER SUMMARY:\n{}",
        t(
            "SWARM ROLÜ: Doğrulayıcı (Köz). Değişiklikleri [GIT_DURUM: diff | .] ile incele, mümkünse planın doğrulama komutunu [TEST_CALISTIR] ile çalıştır ve acımasızca değerlendir. YANITIN SON SATIRI kesinlikle `VERDICT: PASS` veya `VERDICT: FAIL: <kısa neden>` olmalı.",
            "SWARM ROLE: Verifier (Köz). Inspect changes with [GIT_INSPECT: diff | .], run the plan's verification via [RUN_TESTS] when possible, and judge ruthlessly. The LAST LINE of your reply MUST be `VERDICT: PASS` or `VERDICT: FAIL: <short reason>`.",
        ),
        goal,
        plan,
        impl_summary
    )
}

pub fn retry_prompt(goal: &str, plan: &str, reason: &str) -> String {
    format!(
        "{}\n\nGOAL: {}\n\nPLAN:\n{}\n\nQA FEEDBACK: {}",
        t(
            "SWARM ROLÜ: Uygulayıcı (Stolas) — TEK yeniden deneme. Doğrulayıcının geri bildirimini gider ve yalnızca gerekli yamaları uygula.",
            "SWARM ROLE: Implementer (Stolas) — the ONE retry. Address the verifier's feedback and apply only the patches needed.",
        ),
        goal,
        plan,
        reason
    )
}

fn card(role: SwarmRole, stage: SwarmStage, summary: &str, started: &Instant) -> SwarmTaskCard {
    SwarmTaskCard {
        character: role.character().display_name().to_string(),
        role_name: role.role_name().to_string(),
        stage,
        summary: summary.chars().take(200).collect(),
        elapsed_secs: started.elapsed().as_secs(),
    }
}

fn first_line(s: &str) -> String {
    s.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .chars()
        .take(160)
        .collect()
}

pub fn run_swarm_pipeline(
    goal: &str,
    runner: &mut dyn SwarmTurnRunner,
    cancel: &AtomicBool,
    on_card: &mut dyn FnMut(&SwarmTaskCard),
) -> SwarmOutcome {
    let started = Instant::now();
    let mut cards: Vec<SwarmTaskCard> = Vec::new();
    let mut out = SwarmOutcome {
        goal: goal.to_string(),
        final_stage: SwarmStage::Planning,
        cards: Vec::new(),
        plan_text: String::new(),
        verdict: None,
        retries_used: 0,
        summary: String::new(),
        finished_at: chrono::Utc::now().to_rfc3339(),
    };

    macro_rules! push {
        ($c:expr) => {{
            let c = $c;
            on_card(&c);
            cards.push(c);
        }};
    }
    macro_rules! finish {
        ($stage:expr, $summary:expr, $role:expr) => {{
            out.final_stage = $stage;
            out.summary = $summary;
            push!(card($role, $stage, &out.summary, &started));
            out.cards = cards;
            out.finished_at = chrono::Utc::now().to_rfc3339();
            return out;
        }};
    }

    if cancel.load(Ordering::Relaxed) {
        finish!(
            SwarmStage::Cancelled,
            t("Başlamadan iptal edildi", "Cancelled before start").to_string(),
            SwarmRole::Architect
        );
    }

    // 1. Planning (read-only)
    push!(card(SwarmRole::Architect, SwarmStage::Planning, t("Plan hazırlanıyor", "Drafting plan"), &started));
    let plan = match runner.run_turn(SwarmRole::Architect, &architect_prompt(goal)) {
        Ok(r) => r,
        Err(e) => finish!(
            SwarmStage::Failed,
            format!("{}: {}", t("Planlama hatası", "Planning error"), e),
            SwarmRole::Architect
        ),
    };
    out.plan_text = plan.text.clone();

    if cancel.load(Ordering::Relaxed) {
        finish!(SwarmStage::Cancelled, t("Planlamadan sonra iptal edildi", "Cancelled after planning").to_string(), SwarmRole::Architect);
    }

    // 2. Implementation
    push!(card(SwarmRole::Implementer, SwarmStage::Implementing, &first_line(&plan.text), &started));
    let mut imp = match runner.run_turn(SwarmRole::Implementer, &implementer_prompt(goal, &plan.text)) {
        Ok(r) => r,
        Err(e) => finish!(
            SwarmStage::Failed,
            format!("{}: {}", t("Uygulama hatası", "Implementation error"), e),
            SwarmRole::Implementer
        ),
    };

    let mut attempt = 0usize;
    loop {
        // Approval gate: unapplied proposals cannot be verified; stop and hand control to the user.
        if imp.pending_approvals > 0 {
            finish!(
                SwarmStage::AwaitingApproval,
                format!(
                    "{} ({})",
                    t(
                        "Stolas önerileri onayınızı bekliyor; onayladıktan sonra /kadro ile doğrulamayı yeniden çalıştırın",
                        "Stolas proposals await your approval; re-run /kadro to verify after approving"
                    ),
                    imp.pending_approvals
                ),
                SwarmRole::Implementer
            );
        }
        if cancel.load(Ordering::Relaxed) {
            finish!(SwarmStage::Cancelled, t("Doğrulamadan önce iptal edildi", "Cancelled before verification").to_string(), SwarmRole::Verifier);
        }

        // 3. Verification
        push!(card(SwarmRole::Verifier, SwarmStage::Verifying, &first_line(&imp.text), &started));
        let ver = match runner.run_turn(SwarmRole::Verifier, &verifier_prompt(goal, &plan.text, &imp.text)) {
            Ok(r) => r,
            Err(e) => finish!(
                SwarmStage::Failed,
                format!("{}: {}", t("Doğrulama hatası", "Verification error"), e),
                SwarmRole::Verifier
            ),
        };
        match parse_verdict(&ver.text) {
            SwarmVerdict::Pass => {
                out.verdict = Some("PASS".to_string());
                finish!(
                    SwarmStage::Completed,
                    t("Köz onayladı: VERDICT PASS", "Köz approved: VERDICT PASS").to_string(),
                    SwarmRole::Verifier
                );
            }
            v => {
                let reason = match v {
                    SwarmVerdict::Fail(r) => r,
                    _ => t("Köz geçerli bir VERDICT satırı vermedi", "Köz gave no valid VERDICT line").to_string(),
                };
                out.verdict = Some(format!("FAIL: {}", reason));
                if attempt >= MAX_SWARM_RETRIES {
                    finish!(
                        SwarmStage::Failed,
                        format!("{}: {}", t("Doğrulama başarısız (yeniden deneme hakkı bitti)", "Verification failed (retry budget used)"), reason),
                        SwarmRole::Verifier
                    );
                }
                attempt += 1;
                out.retries_used = attempt;
                push!(card(SwarmRole::Implementer, SwarmStage::Retrying, &reason, &started));
                if cancel.load(Ordering::Relaxed) {
                    finish!(SwarmStage::Cancelled, t("Yeniden denemeden önce iptal edildi", "Cancelled before retry").to_string(), SwarmRole::Implementer);
                }
                imp = match runner.run_turn(SwarmRole::Implementer, &retry_prompt(goal, &plan.text, &reason)) {
                    Ok(r) => r,
                    Err(e) => finish!(
                        SwarmStage::Failed,
                        format!("{}: {}", t("Yeniden deneme hatası", "Retry error"), e),
                        SwarmRole::Implementer
                    ),
                };
            }
        }
    }
}

pub fn format_board(outcome: &SwarmOutcome) -> String {
    let mut s = format!(
        "{} {}\n",
        t("Kadro görevi:", "Swarm task:"),
        outcome.goal
    );
    for c in &outcome.cards {
        s.push_str(&format!(
            "- {} · {} — {}: {}\n",
            c.character,
            c.role_name,
            c.stage.label(),
            c.summary
        ));
    }
    s.push_str(&format!(
        "\n{}: {} | {}: {}/{}\n{}\n",
        t("Sonuç", "Result"),
        outcome.final_stage.label(),
        t("Yeniden deneme", "Retries"),
        outcome.retries_used,
        MAX_SWARM_RETRIES,
        outcome.summary
    ));
    s
}

// ============================================================================
// Persistence of the last run (`solar-shell swarm status`)
// ============================================================================

pub fn last_outcome_path() -> PathBuf {
    let base = std::env::var("XDG_STATE_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string()))
                .join(".local/state")
        });
    base.join("blazeos").join("swarm_last.json")
}

const MAX_PERSISTED_PLAN_BYTES: usize = 16 * 1024;

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = s[..end].to_string();
    out.push('…');
    out
}

fn sanitize_for_disk(outcome: &SwarmOutcome) -> SwarmOutcome {
    let redact = crate::sysdebug::redact_sensitive_diagnostics;
    SwarmOutcome {
        goal: redact(&outcome.goal),
        final_stage: outcome.final_stage,
        cards: outcome
            .cards
            .iter()
            .map(|c| SwarmTaskCard {
                character: c.character.clone(),
                role_name: c.role_name.clone(),
                stage: c.stage,
                summary: redact(&c.summary),
                elapsed_secs: c.elapsed_secs,
            })
            .collect(),
        plan_text: truncate_utf8_bytes(&redact(&outcome.plan_text), MAX_PERSISTED_PLAN_BYTES),
        verdict: outcome.verdict.as_ref().map(|v| redact(v)),
        retries_used: outcome.retries_used,
        summary: redact(&outcome.summary),
        finished_at: outcome.finished_at.clone(),
    }
}

pub fn save_outcome_to(path: &std::path::Path, outcome: &SwarmOutcome) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    if let Ok(m) = fs::symlink_metadata(path) {
        if m.file_type().is_symlink() {
            return Err("refusing to overwrite symlink".to_string());
        }
    }
    let clean = sanitize_for_disk(outcome);
    let bytes = serde_json::to_vec_pretty(&clean).map_err(|e| e.to_string())?;
    static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp{}.{}", std::process::id(), seq));
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    f.write_all(&bytes).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
    drop(f);
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

pub fn load_outcome_from(path: &std::path::Path) -> Option<SwarmOutcome> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return None;
    }
    let mut f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let mut raw = String::new();
    Read::take(&mut f, 512 * 1024).read_to_string(&mut raw).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_last_outcome(outcome: &SwarmOutcome) {
    let _ = save_outcome_to(&last_outcome_path(), outcome);
}

pub fn load_last_outcome() -> Option<SwarmOutcome> {
    load_outcome_from(&last_outcome_path())
}

pub fn run_swarm_cli(args: &[String]) -> Result<(), String> {
    let as_json = args.iter().any(|a| a == "--json");
    let sub = args
        .iter()
        .skip(2)
        .find(|a| !a.starts_with('-'))
        .map(|s| s.as_str())
        .unwrap_or("status");
    match sub {
        "status" => {
            let last = load_last_outcome();
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&last).map_err(|e| e.to_string())?
                );
            } else {
                match last {
                    Some(o) => print!("{}", format_board(&o)),
                    None => println!("{}", t("Henüz kadro çalıştırılmadı", "No swarm run recorded yet")),
                }
            }
            Ok(())
        }
        other => Err(format!("Unknown swarm subcommand '{}'. Valid: status", other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mock {
        script: Vec<Result<SwarmTurnResult, String>>,
        calls: Vec<SwarmRole>,
        prompts: Vec<String>,
    }

    impl Mock {
        fn new(script: Vec<Result<SwarmTurnResult, String>>) -> Self {
            Self { script, calls: Vec::new(), prompts: Vec::new() }
        }
    }

    impl SwarmTurnRunner for Mock {
        fn run_turn(&mut self, role: SwarmRole, prompt: &str) -> Result<SwarmTurnResult, String> {
            self.calls.push(role);
            self.prompts.push(prompt.to_string());
            if self.script.is_empty() {
                return Err("script exhausted".to_string());
            }
            self.script.remove(0)
        }
    }

    fn ok(text: &str) -> Result<SwarmTurnResult, String> {
        Ok(SwarmTurnResult { text: text.to_string(), ..Default::default() })
    }

    fn run(mock: &mut Mock) -> SwarmOutcome {
        run_swarm_pipeline("fix bug", mock, &AtomicBool::new(false), &mut |_| {})
    }

    #[test]
    fn verdict_parser_uses_last_line_and_treats_garbage_as_unknown() {
        assert_eq!(parse_verdict("ok\nVERDICT: PASS"), SwarmVerdict::Pass);
        assert_eq!(parse_verdict("**VERDICT: pass**"), SwarmVerdict::Pass);
        assert_eq!(parse_verdict("VERDICT: PASS (all green)"), SwarmVerdict::Pass);
        assert_eq!(
            parse_verdict("VERDICT: PASS\nlater\nVerdict: FAIL: tests red"),
            SwarmVerdict::Fail("tests red".to_string())
        );
        assert_eq!(
            parse_verdict("VERDICT: FAIL - clippy error"),
            SwarmVerdict::Fail("clippy error".to_string())
        );
        assert_eq!(parse_verdict("looks fine to me"), SwarmVerdict::Unknown);
        assert_eq!(parse_verdict("VERDICT: maybe"), SwarmVerdict::Unknown);
        assert_eq!(parse_verdict("VERDICT: passing"), SwarmVerdict::Unknown);
        assert_eq!(parse_verdict("VERDICT: password"), SwarmVerdict::Unknown);
        assert_eq!(parse_verdict("VERDICT: failsafe"), SwarmVerdict::Unknown);
    }

    #[test]
    fn happy_path_runs_architect_implementer_verifier_once() {
        let mut m = Mock::new(vec![ok("1. edit a.rs\nVERIFY: cargo test"), ok("patched a.rs"), ok("all good\nVERDICT: PASS")]);
        let out = run(&mut m);
        assert_eq!(out.final_stage, SwarmStage::Completed);
        assert_eq!(out.retries_used, 0);
        assert_eq!(m.calls, vec![SwarmRole::Architect, SwarmRole::Implementer, SwarmRole::Verifier]);
        assert!(m.prompts[1].contains("1. edit a.rs"));
        assert!(m.prompts[2].contains("patched a.rs"));
        assert_eq!(out.verdict.as_deref(), Some("PASS"));
        assert!(out.cards.iter().any(|c| c.stage == SwarmStage::Completed));
    }

    #[test]
    fn failed_verification_retries_exactly_once_then_passes() {
        let mut m = Mock::new(vec![
            ok("plan"),
            ok("first try"),
            ok("VERDICT: FAIL: test_x red"),
            ok("second try"),
            ok("VERDICT: PASS"),
        ]);
        let out = run(&mut m);
        assert_eq!(out.final_stage, SwarmStage::Completed);
        assert_eq!(out.retries_used, 1);
        assert!(m.prompts[3].contains("test_x red"));
        assert_eq!(m.calls.len(), 5);
    }

    #[test]
    fn retry_budget_is_hard_capped_at_one() {
        let mut m = Mock::new(vec![
            ok("plan"),
            ok("try1"),
            ok("VERDICT: FAIL: a"),
            ok("try2"),
            ok("VERDICT: FAIL: b"),
            ok("MUST NEVER BE REACHED"),
            ok("MUST NEVER BE REACHED"),
        ]);
        let out = run(&mut m);
        assert_eq!(out.final_stage, SwarmStage::Failed);
        assert_eq!(out.retries_used, MAX_SWARM_RETRIES);
        assert_eq!(m.calls.len(), 5, "no turn may run after the retry budget is spent");
        assert_eq!(out.verdict.as_deref(), Some("FAIL: b"));
    }

    #[test]
    fn missing_verdict_is_not_treated_as_success() {
        let mut m = Mock::new(vec![ok("plan"), ok("done"), ok("seems fine"), ok("done again"), ok("still fine")]);
        let out = run(&mut m);
        assert_eq!(out.final_stage, SwarmStage::Failed);
        assert_eq!(out.retries_used, 1);
    }

    #[test]
    fn pending_approvals_stop_before_verification() {
        let mut m = Mock::new(vec![
            ok("plan"),
            Ok(SwarmTurnResult { text: "proposed edit".into(), pending_approvals: 2, changed_files: 0 }),
            ok("VERDICT: PASS"),
        ]);
        let out = run(&mut m);
        assert_eq!(out.final_stage, SwarmStage::AwaitingApproval);
        assert!(!m.calls.contains(&SwarmRole::Verifier), "verifier must not judge unapplied changes");
    }

    #[test]
    fn cancellation_stops_between_stages() {
        let mut m = Mock::new(vec![ok("plan"), ok("impl"), ok("VERDICT: PASS")]);
        let cancel = AtomicBool::new(true);
        let out = run_swarm_pipeline("x", &mut m, &cancel, &mut |_| {});
        assert_eq!(out.final_stage, SwarmStage::Cancelled);
        assert!(m.calls.is_empty());

        // Cancel raised during planning is honoured before implementation starts.
        struct CancelOnPlan<'a> {
            flag: &'a AtomicBool,
            calls: usize,
        }
        impl SwarmTurnRunner for CancelOnPlan<'_> {
            fn run_turn(&mut self, _r: SwarmRole, _p: &str) -> Result<SwarmTurnResult, String> {
                self.calls += 1;
                self.flag.store(true, Ordering::Relaxed);
                Ok(SwarmTurnResult { text: "plan".into(), ..Default::default() })
            }
        }
        let flag = AtomicBool::new(false);
        let mut r = CancelOnPlan { flag: &flag, calls: 0 };
        let out = run_swarm_pipeline("x", &mut r, &flag, &mut |_| {});
        assert_eq!(out.final_stage, SwarmStage::Cancelled);
        assert_eq!(r.calls, 1);
    }

    #[test]
    fn stage_errors_fail_cleanly() {
        let mut m = Mock::new(vec![Err("model offline".into())]);
        let out = run(&mut m);
        assert_eq!(out.final_stage, SwarmStage::Failed);
        assert!(out.summary.contains("model offline"));
        let mut m = Mock::new(vec![ok("plan"), Err("boom".into())]);
        assert_eq!(run(&mut m).final_stage, SwarmStage::Failed);
    }

    #[test]
    fn outcome_persists_with_0600_and_rejects_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("state").join("swarm_last.json");
        let mut m = Mock::new(vec![ok("plan"), ok("impl"), ok("VERDICT: PASS")]);
        let out = run(&mut m);
        save_outcome_to(&path, &out).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(load_outcome_from(&path).unwrap(), out);
        assert!(format_board(&out).contains("fix bug"));

        let victim = tmp.path().join("victim.txt");
        fs::write(&victim, "keep").unwrap();
        let link = tmp.path().join("link.json");
        std::os::unix::fs::symlink(&victim, &link).unwrap();
        assert!(save_outcome_to(&link, &out).is_err());
        assert!(load_outcome_from(&link).is_none());
        assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");

        // Secret redaction & plan size cap on disk
        let mut leaky = out.clone();
        leaky.goal = "check ghp_1234567890abcdef1234567890abcdef1234".to_string();
        leaky.plan_text = format!("Bearer sk-secret-token-999999999999\n{}", "ö".repeat(20_000));
        leaky.summary = "token=ghp_1234567890abcdef1234567890abcdef1234".to_string();
        let redacted_path = tmp.path().join("state").join("redacted.json");
        save_outcome_to(&redacted_path, &leaky).unwrap();
        let raw_on_disk = fs::read_to_string(&redacted_path).unwrap();
        assert!(!raw_on_disk.contains("ghp_1234567890"), "token leaked: {raw_on_disk}");
        assert!(!raw_on_disk.contains("sk-secret-token"), "bearer leaked: {raw_on_disk}");
        let loaded = load_outcome_from(&redacted_path).unwrap();
        assert!(loaded.plan_text.len() <= MAX_PERSISTED_PLAN_BYTES + 4);
    }

    #[test]
    fn architect_prompt_forbids_writes() {
        let p = architect_prompt("g");
        assert!(p.contains("READ-ONLY") || p.contains("SALT-OKUNUR"));
    }
}
