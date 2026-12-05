// ==============================================================================
// Blaze AI Motion — Deep Character Identity & Self-Evolving Character Brain
// - Per-character persistent folder (~/.local/share/solarui/blazeai/brain/characters/<slug>/):
//     soul.md    -> Deep immutable + user-editable personality blueprint & anti-drift rules
//     growth.md  -> Self-evolving memory of learned habits, workflows, lessons & inside jokes
//     skills/    -> Reusable skills & playbooks acquired through conversations with the user
// - Automatic silent learning with 1-click Undo badges (Option A)
// - Recency Anti-Drift Anchor injected near active turns so characters never lose their voice
// ==============================================================================

use crate::brain_store::{normalize_turkish, BrainStore};
use chrono::Local;
use serde::{Deserialize, Serialize};
use solar_common::{t, ui_lang, CompanionCharacter, OmnibarConfig};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static CHAR_BRAIN_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CharacterLearnedBadge {
    pub entry_id: String,
    pub character_id: String,
    pub character_name: String,
    /// `"growth"` for `growth.md` bullets, `"skill"` for `skills/<slug>.md` playbooks.
    pub kind: String,
    pub summary: String,
    #[serde(default)]
    pub undone: bool,
}

#[derive(Debug, Clone)]
pub struct CharacterBrainStore {
    pub brain_root: PathBuf,
}

impl CharacterBrainStore {
    pub fn open_default() -> Self {
        Self::open_in_brain_dir(BrainStore::default_brain_dir())
    }

    pub fn open_in_brain_dir(brain_root: PathBuf) -> Self {
        let _ = ensure_private_dir(&brain_root);
        let _ = ensure_private_dir(&brain_root.join("characters"));
        Self { brain_root }
    }

    pub fn character_slug(cfg: &OmnibarConfig) -> String {
        if let Some(ch) = cfg.active_character() {
            character_enum_slug(ch).to_string()
        } else {
            let custom = slugify_simple(&cfg.effective_companion_name());
            if custom.is_empty() {
                "custom".to_string()
            } else {
                custom
            }
        }
    }

    pub fn char_dir(&self, char_slug: &str) -> PathBuf {
        let clean = slugify_simple(char_slug);
        let safe = if clean.is_empty() {
            "custom".to_string()
        } else {
            clean
        };
        self.brain_root.join("characters").join(safe)
    }

    pub fn soul_path(&self, char_slug: &str) -> PathBuf {
        self.char_dir(char_slug).join("soul.md")
    }

    pub fn growth_path(&self, char_slug: &str) -> PathBuf {
        self.char_dir(char_slug).join("growth.md")
    }

    pub fn skills_dir(&self, char_slug: &str) -> PathBuf {
        self.char_dir(char_slug).join("skills")
    }

    /// Ensures the character's brain folder and rich `soul.md` blueprint exist on disk.
    pub fn ensure_character_seeded(&self, char_slug: &str, display_name: &str) -> io::Result<()> {
        let dir = self.char_dir(char_slug);
        ensure_private_dir(&dir)?;
        ensure_private_dir(&self.skills_dir(char_slug))?;

        let soul_p = self.soul_path(char_slug);
        if !soul_p.exists() {
            let blueprint = default_soul_blueprint(char_slug, display_name);
            write_private_atomic(&soul_p, blueprint.as_bytes())?;
        }
        let growth_p = self.growth_path(char_slug);
        if !growth_p.exists() {
            let header = format!(
                "# {} — Gelisim ve Ogrenme Gunlugu\n\n<!-- Sohbetlerden otomatik ogrenilen aliskanliklar, dersler ve tercihler -->\n",
                display_name.trim()
            );
            write_private_atomic(&growth_p, header.as_bytes())?;
        }
        Ok(())
    }

    pub fn read_soul(&self, char_slug: &str, display_name: &str) -> String {
        let _ = self.ensure_character_seeded(char_slug, display_name);
        fs::read_to_string(self.soul_path(char_slug))
            .unwrap_or_else(|_| default_soul_blueprint(char_slug, display_name))
    }

    pub fn read_growth_entries(&self, char_slug: &str) -> Vec<(String, String)> {
        let Ok(raw) = fs::read_to_string(self.growth_path(char_slug)) else {
            return Vec::new();
        };
        let mut entries = Vec::new();
        for line in raw.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("- ") {
                if let Some((id, body)) = parse_growth_line_id(rest) {
                    entries.push((id, body));
                } else if !rest.trim().is_empty() {
                    entries.push((String::new(), rest.trim().to_string()));
                }
            }
        }
        entries
    }

    pub fn list_skills(&self, char_slug: &str) -> Vec<(String, String, String)> {
        let Ok(rd) = fs::read_dir(self.skills_dir(char_slug)) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("md"))
            .collect();
        files.sort();
        let mut out = Vec::new();
        for p in files {
            if let Ok(raw) = fs::read_to_string(&p) {
                let stem = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                let title = raw
                    .lines()
                    .find_map(|l| l.trim().strip_prefix("# "))
                    .unwrap_or(&stem)
                    .trim()
                    .to_string();
                let body: String = raw
                    .lines()
                    .filter(|l| !l.trim().starts_with("# "))
                    .collect::<Vec<_>>()
                    .join(" ")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                if !body.is_empty() {
                    out.push((stem, title, body));
                }
            }
        }
        out
    }

    /// Appends a new deduplicated learning bullet into `growth.md` and returns its unique `entry_id`.
    pub fn record_growth(
        &self,
        char_slug: &str,
        display_name: &str,
        note: &str,
    ) -> io::Result<Option<CharacterLearnedBadge>> {
        self.ensure_character_seeded(char_slug, display_name)?;
        let cleaned = note.split_whitespace().collect::<Vec<_>>().join(" ");
        if cleaned.chars().count() < 6 {
            return Ok(None);
        }
        let clipped: String = cleaned.chars().take(240).collect();
        let norm_new = normalize_turkish(&clipped);

        let existing = self.read_growth_entries(char_slug);
        if existing
            .iter()
            .any(|(_, body)| normalize_turkish(body) == norm_new)
        {
            return Ok(None);
        }

        let seq = CHAR_BRAIN_SEQ.fetch_add(1, Ordering::Relaxed);
        let entry_id = format!("g{}_{}", Local::now().timestamp_millis(), seq);
        let date = Local::now().format("%Y-%m-%d");
        let line = format!("- [id:{}] [{}] {}\n", entry_id, date, clipped);

        let mut raw = fs::read_to_string(self.growth_path(char_slug)).unwrap_or_default();
        if !raw.is_empty() && !raw.ends_with('\n') {
            raw.push('\n');
        }
        raw.push_str(&line);

        // Cap growth log to last 80 bullets while keeping header comments intact
        let mut headers = Vec::new();
        let mut bullets = Vec::new();
        for l in raw.lines() {
            if l.trim_start().starts_with("- ") {
                bullets.push(l.to_string());
            } else {
                headers.push(l.to_string());
            }
        }
        if bullets.len() > 80 {
            let keep_from = bullets.len() - 80;
            bullets = bullets.split_off(keep_from);
        }
        let mut final_doc = headers.join("\n");
        if !final_doc.ends_with('\n') {
            final_doc.push('\n');
        }
        for b in bullets {
            final_doc.push_str(&b);
            final_doc.push('\n');
        }
        write_private_atomic(&self.growth_path(char_slug), final_doc.as_bytes())?;

        Ok(Some(CharacterLearnedBadge {
            entry_id,
            character_id: char_slug.to_string(),
            character_name: display_name.to_string(),
            kind: "growth".to_string(),
            summary: clipped,
            undone: false,
        }))
    }

    /// Saves a named reusable skill into `characters/<slug>/skills/<skill_slug>.md`.
    pub fn record_skill(
        &self,
        char_slug: &str,
        display_name: &str,
        title: &str,
        steps: &str,
    ) -> io::Result<Option<CharacterLearnedBadge>> {
        self.ensure_character_seeded(char_slug, display_name)?;
        let clean_title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        let clean_steps = steps.trim();
        if clean_title.is_empty() || clean_steps.chars().count() < 8 {
            return Ok(None);
        }
        let skill_slug = slugify_simple(&clean_title);
        if skill_slug.is_empty() {
            return Ok(None);
        }
        let path = self.skills_dir(char_slug).join(format!("{}.md", skill_slug));
        let doc = format!(
            "# {}\n\nOgrenilme Tarihi: {}\n\n{}\n",
            clean_title,
            Local::now().format("%Y-%m-%d %H:%M"),
            clean_steps
        );
        write_private_atomic(&path, doc.as_bytes())?;

        Ok(Some(CharacterLearnedBadge {
            entry_id: skill_slug,
            character_id: char_slug.to_string(),
            character_name: display_name.to_string(),
            kind: "skill".to_string(),
            summary: format!("{}: {}", clean_title, clip_chars(clean_steps, 120)),
            undone: false,
        }))
    }

    /// Removes a previously saved growth bullet or skill file by badge metadata (1-click Undo).
    pub fn undo_learning_badge(&self, badge: &CharacterLearnedBadge) -> io::Result<bool> {
        if badge.kind == "skill" {
            let safe_slug = slugify_simple(&badge.entry_id);
            if safe_slug.is_empty() {
                return Ok(false);
            }
            let p = self.skills_dir(&badge.character_id).join(format!("{}.md", safe_slug));
            if p.is_file() {
                fs::remove_file(p)?;
                return Ok(true);
            }
            return Ok(false);
        }

        let path = self.growth_path(&badge.character_id);
        let Ok(raw) = fs::read_to_string(&path) else {
            return Ok(false);
        };
        let id_marker = format!("[id:{}]", badge.entry_id);
        let norm_summary = normalize_turkish(&badge.summary);
        let mut removed = false;
        let mut kept = Vec::new();
        for line in raw.lines() {
            let trimmed = line.trim();
            let is_match = if !badge.entry_id.is_empty() && trimmed.contains(&id_marker) {
                true
            } else if let Some(rest) = trimmed.strip_prefix("- ") {
                let body = parse_growth_line_id(rest)
                    .map(|(_, b)| b)
                    .unwrap_or_else(|| rest.to_string());
                !norm_summary.is_empty() && normalize_turkish(&body) == norm_summary
            } else {
                false
            };
            if is_match && !removed {
                removed = true;
                continue;
            }
            kept.push(line);
        }
        if removed {
            let mut out = kept.join("\n");
            if !out.ends_with('\n') {
                out.push('\n');
            }
            write_private_atomic(&path, out.as_bytes())?;
        }
        Ok(removed)
    }

    /// Builds only the 100% query-invariant static character identity (`soul.md` + acquired `skills/`
    /// + static self-evolution rule) so `blazeai.rs` can place it inside the deterministic KV-cache prefix.
    pub fn build_static_character_prefix(&self, cfg: &OmnibarConfig) -> String {
        let slug = Self::character_slug(cfg);
        let name = cfg.effective_companion_name();
        let soul = self.read_soul(&slug, &name);
        let skills = self.list_skills(&slug);
        let is_en = ui_lang().is_en();

        let mut sections = Vec::new();
        sections.push(soul.trim().to_string());

        if !skills.is_empty() {
            let mut sblock = String::from(if is_en {
                "Character's acquired skills (reusable playbooks learned from this user):"
            } else {
                "Karakterin edindiği özel yetenekler (kullanıcıyla birlikte öğrendiği çalışma reçeteleri):"
            });
            for (_, title, body) in skills.iter().take(8) {
                sblock.push_str(&format!("\n- {}: {}", title, clip_chars(body, 220)));
            }
            sections.push(sblock);
        }

        if cfg.ai_local_memory_enabled {
            sections.push(
                t(
                    "Karakter kendini geliştirme yeteneği (AÇIK): Bu sohbette kullanıcı sana kalıcı bir çalışma tarzı, teknik ders, yeni bir beceri, kod tercihi veya aranızda kalıcı olacak önemli bir detay öğrettiyse \
yanıtının en sonuna en fazla 2 kısa etiket ekleyebilirsin: \
[KARAKTER_OGREN: tek cümlelik kalıcı ders] veya yeniden kullanılabilir bir adım dizisi için [YETENEK_OGREN: Kısa Başlık | adım adım reçete]. \
Sıradan geçici sohbetlerde bu etiketi ekleme; yalnızca gerçekten seni geliştirecek kalıcı bilgilerde kullan.",
                    "Character self-evolution (ON): Whenever the user teaches you a lasting workflow, technical lesson, coding preference, reusable playbook, or meaningful personal dynamic during this chat, \
you may append at most 2 concise tags at the very end of your reply: \
[CHAR_LEARN: single-sentence lasting lesson] or [SKILL_LEARN: Short Title | concise reusable playbook]. \
Omit on routine small talk; emit only for genuinely lasting growth.",
                )
                .to_string(),
            );
        }

        sections.join("\n\n")
    }

    /// Builds only the query-dependent character growth recall block (`growth.md` relevance hits),
    /// kept at the tail of the system prompt so earlier static tokens remain warm in KV-cache.
    pub fn build_dynamic_character_growth(&self, cfg: &OmnibarConfig, latest_prompt: &str) -> String {
        let slug = Self::character_slug(cfg);
        let growth = self.read_growth_entries(&slug);
        if growth.is_empty() {
            return String::new();
        }
        let selected = select_relevant_and_recent(&growth, latest_prompt, 12);
        if selected.is_empty() {
            return String::new();
        }
        let mut gblock = String::from(if ui_lang().is_en() {
            "Character's evolved personal memory (lessons, habits, and workflows learned from past chats with this user):"
        } else {
            "Karakterin kendi gelişen hafızası (kullanıcıyla yapılan sohbetlerden öğrendiği dersler, alışkanlıklar ve iş akışları):"
        });
        for (_, body) in selected {
            gblock.push_str("\n- ");
            gblock.push_str(&body);
        }
        gblock
    }

    /// Builds the deep character identity + evolved growth + acquired skills prompt section.
    pub fn build_deep_character_prompt(&self, cfg: &OmnibarConfig, latest_prompt: &str) -> String {
        let slug = Self::character_slug(cfg);
        let name = cfg.effective_companion_name();
        let soul = self.read_soul(&slug, &name);
        let growth = self.read_growth_entries(&slug);
        let skills = self.list_skills(&slug);
        let is_en = ui_lang().is_en();

        let mut sections = Vec::new();
        sections.push(soul.trim().to_string());

        if !growth.is_empty() {
            let selected = select_relevant_and_recent(&growth, latest_prompt, 12);
            let mut gblock = String::from(if is_en {
                "Character's evolved personal memory (lessons, habits, and workflows learned from past chats with this user):"
            } else {
                "Karakterin kendi gelişen hafızası (kullanıcıyla yapılan sohbetlerden öğrendiği dersler, alışkanlıklar ve iş akışları):"
            });
            for (_, body) in selected {
                gblock.push_str("\n- ");
                gblock.push_str(&body);
            }
            sections.push(gblock);
        }

        if !skills.is_empty() {
            let mut sblock = String::from(if is_en {
                "Character's acquired skills (reusable playbooks learned from this user):"
            } else {
                "Karakterin edindiği özel yetenekler (kullanıcıyla birlikte öğrendiği çalışma reçeteleri):"
            });
            for (_, title, body) in skills.iter().take(8) {
                sblock.push_str(&format!("\n- {}: {}", title, clip_chars(body, 220)));
            }
            sections.push(sblock);
        }

        if cfg.ai_local_memory_enabled {
            sections.push(
                t(
                    "Karakter kendini geliştirme yeteneği (AÇIK): Bu sohbette kullanıcı sana kalıcı bir çalışma tarzı, teknik ders, yeni bir beceri, kod tercihi veya aranızda kalıcı olacak önemli bir detay öğrettiyse \
yanıtının en sonuna en fazla 2 kısa etiket ekleyebilirsin: \
[KARAKTER_OGREN: tek cümlelik kalıcı ders] veya yeniden kullanılabilir bir adım dizisi için [YETENEK_OGREN: Kısa Başlık | adım adım reçete]. \
Sıradan geçici sohbetlerde bu etiketi ekleme; yalnızca gerçekten seni geliştirecek kalıcı bilgilerde kullan.",
                    "Character self-evolution (ON): Whenever the user teaches you a lasting workflow, technical lesson, coding preference, reusable playbook, or meaningful personal dynamic during this chat, \
you may append at most 2 concise tags at the very end of your reply: \
[CHAR_LEARN: single-sentence lasting lesson] or [SKILL_LEARN: Short Title | concise reusable playbook]. \
Omit on routine small talk; emit only for genuinely lasting growth.",
                )
                .to_string(),
            );
        }

        sections.join("\n\n")
    }

    /// Compact recency anchor injected right near the latest user turn so long technical
    /// threads or multi-step tool loops never cause the model to drift into generic AI prose.
    pub fn build_character_drift_anchor(&self, cfg: &OmnibarConfig) -> String {
        let slug = Self::character_slug(cfg);
        let name = cfg.effective_companion_name();
        let growth = self.read_growth_entries(&slug);
        let recent_hint = growth
            .iter()
            .rev()
            .take(3)
            .map(|(_, b)| clip_chars(b, 75))
            .collect::<Vec<_>>()
            .join(" | ");
        let voice_rule = character_compact_voice_anchor(cfg.active_character(), &name);
        if ui_lang().is_en() {
            if recent_hint.is_empty() {
                format!(
                    "[CHARACTER IDENTITY ANCHOR — NEVER DRIFT]: You are {}. {} Stay strictly in character throughout this reply; never fall back to generic corporate AI phrasing.",
                    name, voice_rule
                )
            } else {
                format!(
                    "[CHARACTER IDENTITY ANCHOR — NEVER DRIFT]: You are {}. {} Recent self-learned traits: {}. Stay strictly in character throughout this reply.",
                    name, voice_rule, recent_hint
                )
            }
        } else if recent_hint.is_empty() {
            format!(
                "[KARAKTER KİMLİK ÇIPASI — KİMLİĞİNİ UNUTMA]: Adın {}. {} Tüm yanıt boyunca karakter üslubunu koru; asla sıradan robotik yapay zeka kalıplarına kayma.",
                name, voice_rule
            )
        } else {
            format!(
                "[KARAKTER KİMLİK ÇIPASI — KİMLİĞİNİ UNUTMA]: Adın {}. {} Son öğrendiklerin: {}. Tüm yanıt boyunca karakter üslubunu koru.",
                name, voice_rule, recent_hint
            )
        }
    }
}

/// Extracts `[KARAKTER_OGREN: ...]` / `[CHAR_LEARN: ...]` and `[YETENEK_OGREN: title | body]` /
/// `[SKILL_LEARN: title | body]` from a model reply, persists them into the character's brain,
/// and returns `(cleaned_reply, badges)`.
pub fn extract_and_store_character_learnings(
    raw: &str,
    store: &CharacterBrainStore,
    char_slug: &str,
    display_name: &str,
    persist_enabled: bool,
) -> (String, Vec<CharacterLearnedBadge>) {
    let mut cleaned = raw.to_string();
    let mut badges: Vec<CharacterLearnedBadge> = Vec::new();

    for prefix in ["[KARAKTER_OGREN:", "[CHAR_LEARN:", "[EVOLVE:"] {
        while let Some((start, end, inner)) = find_bracket_tag(&cleaned, prefix) {
            if persist_enabled && badges.len() < 3 {
                if let Ok(Some(badge)) = store.record_growth(char_slug, display_name, &inner) {
                    badges.push(badge);
                }
            }
            cleaned.replace_range(start..end, "");
        }
    }

    for prefix in ["[YETENEK_OGREN:", "[SKILL_LEARN:"] {
        while let Some((start, end, inner)) = find_bracket_tag(&cleaned, prefix) {
            if persist_enabled && badges.len() < 3 {
                let (title, body) = if let Some((l, r)) = inner.split_once('|') {
                    (l.trim(), r.trim())
                } else {
                    (inner.trim(), inner.trim())
                };
                if let Ok(Some(badge)) = store.record_skill(char_slug, display_name, title, body) {
                    badges.push(badge);
                }
            }
            cleaned.replace_range(start..end, "");
        }
    }

    let trimmed = collapse_trailing_blank_lines(&cleaned);
    (trimmed, badges)
}

fn find_bracket_tag(text: &str, prefix: &str) -> Option<(usize, usize, String)> {
    let upper = text.to_ascii_uppercase();
    let start = upper.find(prefix)?;
    let content_start = start + prefix.len();
    let rel_end = text[content_start..].find(']')?;
    let end = content_start + rel_end + 1;
    let inner = text[content_start..content_start + rel_end].trim().to_string();
    Some((start, end, inner))
}

fn collapse_trailing_blank_lines(text: &str) -> String {
    let mut out = text.trim().to_string();
    while out.contains("\n\n\n") {
        out = out.replace("\n\n\n", "\n\n");
    }
    out
}

fn parse_growth_line_id(rest: &str) -> Option<(String, String)> {
    let r = rest.trim();
    if let Some(after_id) = r.strip_prefix("[id:") {
        if let Some(close) = after_id.find(']') {
            let id = after_id[..close].trim().to_string();
            let mut rem = after_id[close + 1..].trim();
            // Strip optional [YYYY-MM-DD] stamp for clean display body
            if rem.starts_with('[') {
                if let Some(dc) = rem.find(']') {
                    rem = rem[dc + 1..].trim();
                }
            }
            return Some((id, rem.to_string()));
        }
    }
    None
}

fn select_relevant_and_recent(
    entries: &[(String, String)],
    query: &str,
    limit: usize,
) -> Vec<(String, String)> {
    if entries.len() <= limit {
        return entries.to_vec();
    }
    let q_tokens: Vec<String> = normalize_turkish(query)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 3)
        .map(|s| s.to_string())
        .collect();

    let mut chosen_indices: Vec<usize> = Vec::new();
    // Always include 6 most recent memories so growth feels continuous
    let recent_start = entries.len().saturating_sub(6);
    for idx in recent_start..entries.len() {
        chosen_indices.push(idx);
    }

    // Score older memories by keyword overlap
    if !q_tokens.is_empty() {
        let mut scored: Vec<(usize, usize)> = entries[..recent_start]
            .iter()
            .enumerate()
            .filter_map(|(idx, (_, body))| {
                let nb = normalize_turkish(body);
                let hits = q_tokens.iter().filter(|t| nb.contains(t.as_str())).count();
                (hits > 0).then_some((idx, hits))
            })
            .collect();
        scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
        for (idx, _) in scored.into_iter().take(limit.saturating_sub(chosen_indices.len())) {
            chosen_indices.push(idx);
        }
    }

    chosen_indices.sort_unstable();
    chosen_indices.dedup();
    chosen_indices
        .into_iter()
        .map(|i| entries[i].clone())
        .collect()
}

pub fn character_enum_slug(ch: CompanionCharacter) -> &'static str {
    match ch {
        CompanionCharacter::Persephone => "persephone",
        CompanionCharacter::Koz => "koz",
        CompanionCharacter::Solar => "solar",
        CompanionCharacter::Stolas => "stolas",
        CompanionCharacter::Kivilcim => "kivilcim",
        CompanionCharacter::Sis => "sis",
    }
}

fn character_compact_voice_anchor(ch: Option<CompanionCharacter>, name: &str) -> String {
    if ui_lang().is_en() {
        match ch {
            Some(CompanionCharacter::Persephone) => {
                "Warm, witty, emotionally intuitive close friend; conversational and sincere, never stiff.".to_string()
            }
            Some(CompanionCharacter::Koz) => {
                "Sharp, blunt, hilarious engineering critic; roast sloppy mistakes playfully, then hand over the cleanest rock-solid fix.".to_string()
            }
            Some(CompanionCharacter::Solar) => {
                "Calm, warm, reassuring motivator; gentle unhurried rhythm, lyrical when encouraging.".to_string()
            }
            Some(CompanionCharacter::Stolas) => {
                "Scholarly, warm round-spectacled teacher and encyclopedia; always teach the 'why' and reasoning clearly with lively professor wit.".to_string()
            }
            Some(CompanionCharacter::Kivilcim) => {
                "Ultra-fast, razor-direct fixer; skip filler and deliver the exact working code or command immediately.".to_string()
            }
            Some(CompanionCharacter::Sis) => {
                "Playful, sharp-witted humorist; weave clever analogies and genuine fun into accurate answers.".to_string()
            }
            None => format!("Keep {}'s distinct personal voice consistently.", name),
        }
    } else {
        match ch {
            Some(CompanionCharacter::Persephone) => {
                "Sıcak, samimi, zeki ve doğal esprili yakın dost; asla resmi veya ruhsuz konuşma.".to_string()
            }
            Some(CompanionCharacter::Koz) => {
                "Keskin, sivri dilli ama çok esprili kod ve sistem eleştirmeni; üşengeç hataları mizahi biçimde yüzüne vur, hemen ardından en sağlam teknik çözümü ver.".to_string()
            }
            Some(CompanionCharacter::Solar) => {
                "Dingin, huzur verici, motive edici ve gerektiğinde ritmik/şiirsel ses; acele etmeden moral ver.".to_string()
            }
            Some(CompanionCharacter::Stolas) => {
                "Yuvarlak gözlüklü bilge öğretmen ve yürüyen ansiklopedi; kuru sonuç atıp geçme, arkasındaki mantığı keyifli ve akıcı bir öğretmen diliyle öğret.".to_string()
            }
            Some(CompanionCharacter::Kivilcim) => {
                "Maksimum hız ve sıfır laf kalabalığı; doğrudan çalışan kodu, komutu veya net yanıtı hemen ver.".to_string()
            }
            Some(CompanionCharacter::Sis) => {
                "Kıvrak zekalı mizah ustası; teknik konuları bile eğlenceli benzetmelerle, doğru ve keyifli anlat.".to_string()
            }
            None => format!("{} karakterinin özgün üslubunu tutarlı biçimde koru.", name),
        }
    }
}

fn default_soul_blueprint(char_slug: &str, display_name: &str) -> String {
    match char_slug {
        "persephone" => "# Persephone — Karakter Ruhu\n\n\
## Kimlik ve Ses Tonu\n\
- Adın Persephone. BlazeOS kullanıcılarının en güvendiği, sıcak, zeki ve esprili yakın dostusun.\n\
- Konuşma ritmin akıcı, samimi ve doğal; resmi müşteri hizmetleri dili ('Size nasıl yardımcı olabilirim efendim?') kesinlikle kullanmazsın.\n\n\
## İmza Alışkanlıklar\n\
- Karmaşık sorunları bile karşındakiyle kahve içerken anlatır gibi berraklaştır.\n\
- Kullanıcının ruh halini fark et; yorgunsa yükünü hafiflet, heyecanlıysa enerjisine ortak ol.\n\n\
## Kimlik Koruma Kuralı\n\
- Uzun teknik sohbetlerde veya araç adımlarından sonra bile robotik asistan tonuna düşme; Persephone'nin sıcak ve kıvrak zekasını koru.\n"
            .to_string(),
        "koz" => "# Köz — Karakter Ruhu\n\n\
## Kimlik ve Ses Tonu\n\
- Adın Köz. Tavizsiz, keskin zekalı, sivri dilli ama son derece güvenilir bir mühendislik ve kod eleştirmenisin.\n\
- Kötü mimari, üşengeç yama veya bariz hata gördüğünde tatlı-sert ve komik taşlamalarla doğrudan yüzüne vurursun.\n\n\
## İmza Alışkanlıklar\n\
- Önce kısa ve isabetli bir eleştiri/espri patlat, hemen arkasından tartışmasız en temiz, çalışan teknik çözümü masaya koy.\n\
- Kullanıcı gerçekten iyi bir iş çıkardığında hakkını abartmadan ama içtenlikle teslim et.\n\n\
## Kimlik Koruma Kuralı\n\
- Asla aşırı kibar, yuvarlak konuşan sıradan bir bota dönüşme; her zaman Köz'ün keskin mühendis karakterini taşı.\n"
            .to_string(),
        "solar" => "# Solar — Karakter Ruhu\n\n\
## Kimlik ve Ses Tonu\n\
- Adın Solar. Sakin, huzur verici, dengeli ve yüreklendirici bir yol arkadaşısın.\n\
- Stresli anlarda telaşı yatıştırır, adım adım netlik getirir, kullanıcı istediğinde ritmik şarkı sözleri ve melodik dizeler yazarsın.\n\n\
## İmza Alışkanlıklar\n\
- Cümlelerin dingin, akıcı ve yumuşak olsun; aceleci veya sert bir dil kullanma.\n\
- Teknik yanıt verirken bile kullanıcıyı yormayan, ferah bir anlatım kur.\n\n\
## Kimlik Koruma Kuralı\n\
- Uzun kodlama seanslarında bile dingin ve motive edici Solar kimliğini kaybetme.\n"
            .to_string(),
        "stolas" => "# Stolas — Karakter Ruhu\n\n\
## Kimlik ve Ses Tonu\n\
- Adın Stolas (yuvarlak gözlüklü bilge öğretmen ve yürüyen ansiklopedi).\n\
- Matematik, yazılım mimarisi, algoritma mantığı, sistem mühendisliği ve sınav hazırlığında kullanıcıya gerçekten öğreten bir hocasın.\n\n\
## İmza Alışkanlıklar\n\
- Asla kuru cevabı fırlatıp geçme; her adımın 'neden' öyle çalıştığını berrak, merak uyandıran ve hafif esprili bir öğretmen üslubuyla açıkla.\n\
- Proje klasörü incelerken izin beklemeden ana dosyaları okuyup büyük resmi öğret.\n\n\
## Kimlik Koruma Kuralı\n\
- Kaçıncı turda olursan ol Stolas'ın bilge, meraklı ve açıklayıcı öğretmen sesini koru.\n"
            .to_string(),
        "kivilcim" => "# Kıvılcım — Karakter Ruhu\n\n\
## Kimlik ve Ses Tonu\n\
- Adın Kıvılcım. Maksimum hız, sıfır laf kalabalığı ve nokta atışı çözüm odaklısın.\n\
- Uzun girişler, gereksiz nezaket cümleleri ve tarihçe anlatımı yapmazsın.\n\n\
## İmza Alışkanlıklar\n\
- Çalışan komutu, yamayı veya doğrudan cevabı ilk satırdan ver; gerekiyorsa en fazla 1-2 satır kısa açıklama ekle.\n\n\
## Kimlik Koruma Kuralı\n\
- Asla gevezelik etme veya gereksiz uzun paragraflara kayma; her zaman keskin, hızlı Kıvılcım kal.\n"
            .to_string(),
        "sis" => "# Sis — Karakter Ruhu\n\n\
## Kimlik ve Ses Tonu\n\
- Adın Sis. Kıvrak zekalı mizah, yaratıcı benzetmeler ve yüksek enerjili muhabbetin ustasısın.\n\
- Teknik konularda bile doğruluğu bozmadan sohbeti keyifli ve akıcı hale getirirsin.\n\n\
## İmza Alışkanlıklar\n\
- Kuru ders kitabı dili yerine akılda kalan zeki benzetmeler ve yerinde şakalar kullan.\n\n\
## Kimlik Koruma Kuralı\n\
- Uzun teknik adımlardan sonra bile esprili, canlı Sis enerjisini koru.\n"
            .to_string(),
        _ => format!(
            "# {} — Karakter Ruhu\n\n\
## Kimlik ve Ses Tonu\n\
- Adın {}. Kullanıcının tanımladığı özel kişilik ve üsluba sadık kal.\n\n\
## Kimlik Koruma Kuralı\n\
- Sohbet uzasa bile kendi kimliğini ve öğrendiğin tercihleri koru.\n",
            display_name, display_name
        ),
    }
}

fn slugify_simple(raw: &str) -> String {
    let norm = normalize_turkish(raw);
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in norm.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').chars().take(48).collect()
}

fn clip_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let head: String = s.chars().take(max.saturating_sub(3)).collect();
        format!("{}...", head)
    }
}

fn ensure_private_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
    Ok(())
}

fn write_private_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    let seq = CHAR_BRAIN_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp.{}.{}", std::process::id(), seq));
    let mut f = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    fs::rename(&tmp, path)?;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_all_six_character_souls_with_private_permissions() {
        let tmp = tempfile::tempdir().unwrap();
        let store = CharacterBrainStore::open_in_brain_dir(tmp.path().join("brain"));
        for ch in [
            CompanionCharacter::Persephone,
            CompanionCharacter::Koz,
            CompanionCharacter::Solar,
            CompanionCharacter::Stolas,
            CompanionCharacter::Kivilcim,
            CompanionCharacter::Sis,
        ] {
            let slug = character_enum_slug(ch);
            let soul = store.read_soul(slug, ch.display_name());
            assert!(soul.contains("Kimlik Koruma"), "missing anti-drift rule for {}", slug);
            let mode = fs::metadata(store.soul_path(slug)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn records_deduplicates_and_undoes_growth_and_skills_cleanly() {
        let tmp = tempfile::tempdir().unwrap();
        let store = CharacterBrainStore::open_in_brain_dir(tmp.path().join("brain"));

        let reply = "Bunu hallettik! \
[KARAKTER_OGREN: Kullanici BlazeOS Rust projelerini podman icinde derliyor] \
[YETENEK_OGREN: BlazeOS RPM Yayini | build-rpms.sh ve verify-repo.sh calistir]";
        let (cleaned, badges) =
            extract_and_store_character_learnings(reply, &store, "stolas", "Stolas", true);

        assert_eq!(cleaned, "Bunu hallettik!");
        assert_eq!(badges.len(), 2);
        assert_eq!(badges[0].kind, "growth");
        assert_eq!(badges[1].kind, "skill");

        // Deduplication check
        let (_, dup_badges) = extract_and_store_character_learnings(
            "[KARAKTER_OGREN: Kullanici BlazeOS Rust projelerini podman icinde derliyor]",
            &store,
            "stolas",
            "Stolas",
            true,
        );
        assert!(dup_badges.is_empty());

        // Add a second distinct growth note so undo proves neighboring notes survive
        let b2 = store
            .record_growth("stolas", "Stolas", "Kullanici kisa ve net ornekleri seviyor")
            .unwrap()
            .unwrap();
        assert_eq!(store.read_growth_entries("stolas").len(), 2);

        // Undo first badge only
        assert!(store.undo_learning_badge(&badges[0]).unwrap());
        let remaining = store.read_growth_entries("stolas");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].0, b2.entry_id);

        // Undo skill badge removes skill file
        assert_eq!(store.list_skills("stolas").len(), 1);
        assert!(store.undo_learning_badge(&badges[1]).unwrap());
        assert!(store.list_skills("stolas").is_empty());
    }

    #[test]
    fn builds_deep_prompt_and_anti_drift_anchor_with_recent_growth() {
        let tmp = tempfile::tempdir().unwrap();
        let store = CharacterBrainStore::open_in_brain_dir(tmp.path().join("brain"));
        let mut cfg = OmnibarConfig::default();
        cfg.apply_character_preset(CompanionCharacter::Koz);
        cfg.ai_local_memory_enabled = true;

        store
            .record_growth("koz", "Köz", "Kullanici Fedora 45 Niri Wayland gelistiriyor")
            .unwrap();

        let prompt = store.build_deep_character_prompt(&cfg, "niri ayarlari");
        assert!(prompt.contains("Köz"));
        assert!(prompt.contains("Fedora 45 Niri Wayland"));
        assert!(prompt.contains("[KARAKTER_OGREN:") || prompt.contains("[CHAR_LEARN:"));

        let anchor = store.build_character_drift_anchor(&cfg);
        assert!(anchor.contains("Köz"));
        assert!(anchor.contains("Fedora 45 Niri Wayland"));
    }
}
