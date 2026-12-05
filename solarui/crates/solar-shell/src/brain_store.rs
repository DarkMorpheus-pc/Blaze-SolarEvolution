// ==============================================================================
// BlazeAI Local Brain Folder (Antigravity-Style Persistent Local Memory)
// - Directory layout (~/.local/share/solarui/blazeai/brain/, 0700/0600):
//     memory.md    -> Human-editable persistent preferences & rules
//     tasks/       -> Timestamped completed action & task summaries
//     knowledge/   -> User-pinned project & system notes
// - Seamless lossless migration from legacy memory.json into memory.md
// - Fast pure-Rust Turkish-normalized full-text relevance recall (zero RAM bloat)
// ==============================================================================

use crate::blazeai::{LocalMemoryStore, MemoryFact};
use chrono::Local;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static BRAIN_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrainSearchHit {
    pub source: String,
    pub snippet: String,
    pub score: usize,
}

#[derive(Debug, Clone)]
pub struct BrainStore {
    pub root_dir: PathBuf,
}

impl BrainStore {
    pub fn default_brain_dir() -> PathBuf {
        LocalMemoryStore::default_data_dir().join("brain")
    }

    pub fn open_default() -> Self {
        Self::open_in_dir(Self::default_brain_dir())
    }

    pub fn open_in_dir(root_dir: PathBuf) -> Self {
        let _ = ensure_private_dir(&root_dir);
        let _ = ensure_private_dir(&root_dir.join("tasks"));
        let _ = ensure_private_dir(&root_dir.join("knowledge"));
        let _ = ensure_private_dir(&root_dir.join("raw"));
        let _ = ensure_private_dir(&root_dir.join("wiki"));
        let _ = ensure_private_dir(&root_dir.join("wiki").join("concepts"));
        let _ = ensure_private_dir(&root_dir.join("wiki").join("decisions"));
        let _ = ensure_private_dir(&root_dir.join("wiki").join("projects"));
        let _ = ensure_private_dir(&root_dir.join("state"));
        let store = Self { root_dir };
        if !store.memory_md_path().exists() {
            let _ = write_private_atomic(
                &store.memory_md_path(),
                b"# BlazeAI Yerel Hafiza\n\n<!-- Kalici tercihler, kurallar ve sistem notlari -->\n",
            );
        }
        store
    }

    pub fn memory_md_path(&self) -> PathBuf {
        self.root_dir.join("memory.md")
    }

    pub fn tasks_dir(&self) -> PathBuf {
        self.root_dir.join("tasks")
    }

    pub fn knowledge_dir(&self) -> PathBuf {
        self.root_dir.join("knowledge")
    }

    pub fn raw_dir(&self) -> PathBuf {
        self.root_dir.join("raw")
    }

    pub fn wiki_dir(&self) -> PathBuf {
        self.root_dir.join("wiki")
    }

    pub fn state_dir(&self) -> PathBuf {
        self.root_dir.join("state")
    }

    /// Saves an immutable ground-truth source capture under `brain/raw/` (`0600`, never overwrites).
    pub fn save_immutable_raw_source(&self, title: &str, content: &str) -> io::Result<PathBuf> {
        ensure_private_dir(&self.raw_dir())?;
        let ts = Local::now().format("%Y%m%d-%H%M%S");
        let seq = BRAIN_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let slug = slugify(title);
        let path = self.raw_dir().join(format!("{}-{}-{}.md", ts, seq, slug));
        let full = format!("# {}\n\n{}\n", title.trim(), content.trim());
        write_private_atomic(&path, full.as_bytes())?;
        Ok(path)
    }

    /// Compiles/updates an LLM-Wiki Markdown page under `brain/wiki/<category>/<slug>.md` (`0600`)
    /// and automatically regenerates `brain/wiki/index.md` with `[[slug]]` cross-links.
    pub fn save_wiki_page(&self, category: &str, title: &str, content: &str) -> io::Result<PathBuf> {
        let cat = match category.trim().to_ascii_lowercase().as_str() {
            "decisions" | "decision" | "adr" => "decisions",
            "projects" | "project" => "projects",
            _ => "concepts",
        };
        let dir = self.wiki_dir().join(cat);
        ensure_private_dir(&dir)?;
        let slug = slugify(title);
        let path = dir.join(format!("{}.md", slug));
        let body = if content.trim_start().starts_with('#') {
            format!("{}\n", content.trim())
        } else {
            format!("# {}\n\n{}\n", title.trim(), content.trim())
        };
        write_private_atomic(&path, body.as_bytes())?;
        let _ = self.rebuild_wiki_index();
        Ok(path)
    }

    /// Safely reads `brain/wiki/index.md` via `O_NOFOLLOW` and truncates to `max_chars`.
    pub fn read_wiki_index_preview(&self, max_chars: usize) -> String {
        read_private_file(&self.wiki_dir().join("index.md"))
            .map(|s| s.chars().take(max_chars).collect())
            .unwrap_or_else(|_| String::from("(brain/wiki/index.md henuz bos)"))
    }

    /// Rebuilds `brain/wiki/index.md` from all compiled pages under `concepts/`, `decisions/`, `projects/`.
    pub fn rebuild_wiki_index(&self) -> io::Result<PathBuf> {
        ensure_private_dir(&self.wiki_dir())?;
        let mut out = String::from(
            "# Blaze LLM-Wiki Ana Indeksi\n\n> Degismez ham kaynaklar `../raw/` altindadir.\n",
        );
        for (heading, sub) in [
            ("Kavramlar (`concepts/`)", "concepts"),
            ("Mimari Kararlar (`decisions/`)", "decisions"),
            ("Projeler (`projects/`)", "projects"),
        ] {
            let sub_dir = self.wiki_dir().join(sub);
            let Ok(entries) = fs::read_dir(&sub_dir) else {
                continue;
            };
            let mut items: Vec<(String, String)> = Vec::new();
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) != Some("md") {
                    continue;
                }
                let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                if stem == "index" {
                    continue;
                }
                let text = read_private_file(&p).unwrap_or_default();
                let title_line = text
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or(stem)
                    .trim_start_matches('#')
                    .trim()
                    .to_string();
                items.push((stem.to_string(), title_line));
            }
            if !items.is_empty() {
                items.sort_by(|a, b| a.0.cmp(&b.0));
                out.push_str(&format!("\n## {}\n", heading));
                for (slug, ttl) in items {
                    out.push_str(&format!("- [[{}]] — {}\n", slug, ttl));
                }
            }
        }
        let idx_path = self.wiki_dir().join("index.md");
        write_private_atomic(&idx_path, out.as_bytes())?;
        Ok(idx_path)
    }

    /// Appends a Trust Harness telemetry record (`PreToolBlocked`, `PostToolWrite`, `PostToolError`)
    /// into `brain/state/harness_trace.jsonl` (`0600`, `O_NOFOLLOW`).
    pub fn append_harness_trace(
        &self,
        event: &str,
        tool: &str,
        target: &str,
        detail: &str,
    ) -> io::Result<()> {
        ensure_private_dir(&self.state_dir())?;
        let trace_path = self.state_dir().join("harness_trace.jsonl");
        reject_if_symlink(&trace_path)?;
        let record = serde_json::json!({
            "ts": Local::now().to_rfc3339(),
            "event": event,
            "tool": tool,
            "target": target.chars().take(180).collect::<String>(),
            "detail": detail.chars().take(200).collect::<String>(),
        });
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&trace_path)?;
        f.set_permissions(fs::Permissions::from_mode(0o600))?;
        writeln!(f, "{}", record)?;
        Ok(())
    }

    /// Layer 06 Retrospective Analyzer (`/retro`): summarizes `harness_trace.jsonl` into actionable
    /// reliability stats, blocked violations, and high-mutation Phoenix regeneration candidates.
    pub fn build_harness_retro_report(&self) -> String {
        let trace_path = self.state_dir().join("harness_trace.jsonl");
        let Ok(raw) = read_private_file(&trace_path) else {
            return String::from(
                "Blaze Trust Harness Retro: Henuz kayitli arac izi (harness_trace.jsonl) bulunmuyor.",
            );
        };
        let mut total_writes = 0usize;
        let mut blocked = Vec::new();
        let mut errors = Vec::new();
        let mut file_touches: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();

        for line in raw.lines() {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            let ev = v.get("event").and_then(|s| s.as_str()).unwrap_or("");
            let target = v.get("target").and_then(|s| s.as_str()).unwrap_or("");
            let detail = v.get("detail").and_then(|s| s.as_str()).unwrap_or("");
            match ev {
                "PreToolBlocked" => blocked.push(format!("{} ({})", target, detail)),
                "PostToolError" => errors.push(format!("{} ({})", target, detail)),
                "PostToolWrite" => {
                    total_writes += 1;
                    if !target.is_empty() {
                        *file_touches.entry(target.to_string()).or_insert(0) += 1;
                    }
                }
                _ => {}
            }
        }

        let mut phoenix_candidates: Vec<(String, usize)> = file_touches
            .into_iter()
            .filter(|(_, c)| *c >= 4)
            .collect();
        phoenix_candidates.sort_by(|a, b| b.1.cmp(&a.1));

        let mut out = format!(
            "[BLAZE TRUST HARNESS RETRO OZETI]\n- Toplam yazma/duzenleme adimi: {}\n- PreTool tarafindan engellenen ihlaller: {}\n- Arac hatalari: {}",
            total_writes,
            blocked.len(),
            errors.len()
        );
        if !phoenix_candidates.is_empty() {
            out.push_str("\n- Yuksek mutasyonlu dosyalar (/phoenix ile yeniden uretim adaylari):");
            for (f, c) in phoenix_candidates.into_iter().take(5) {
                out.push_str(&format!("\n  * {} ({} duzenleme)", f, c));
            }
        }
        if !blocked.is_empty() {
            out.push_str("\n- Son engellenen guvenlik/kisit ihlalleri:");
            for b in blocked.into_iter().rev().take(5) {
                out.push_str(&format!("\n  * {}", b));
            }
        }
        out
    }

    /// Synchronizes `LocalMemoryStore` facts bidirectionally with `brain/memory.md`
    /// so existing `memory.json` users migrate seamlessly and manual edits to `memory.md` are honored.
    pub fn sync_with_memory_facts(&self, facts: &[MemoryFact]) -> io::Result<()> {
        let existing = read_private_file(&self.memory_md_path()).unwrap_or_default();
        let mut lines: Vec<String> = existing
            .lines()
            .filter(|l| l.trim_start().starts_with("- "))
            .map(|l| l.trim_start().trim_start_matches("- ").trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();

        for fact in facts {
            let clean = fact.text.trim();
            if clean.is_empty() {
                continue;
            }
            let norm = normalize_turkish(clean);
            if !lines.iter().any(|l| normalize_turkish(l) == norm) {
                lines.push(clean.to_string());
            }
        }

        let mut out = String::from(
            "# BlazeAI Yerel Hafiza\n\n<!-- Kalici tercihler, kurallar ve sistem notlari -->\n\n",
        );
        for item in &lines {
            out.push_str("- ");
            out.push_str(item);
            out.push('\n');
        }
        write_private_atomic(&self.memory_md_path(), out.as_bytes())
    }

    pub fn append_memory_note(&self, note: &str) -> io::Result<bool> {
        let cleaned = note.split_whitespace().collect::<Vec<_>>().join(" ");
        if cleaned.is_empty() {
            return Ok(false);
        }
        let existing = read_private_file(&self.memory_md_path()).unwrap_or_default();
        let norm_new = normalize_turkish(&cleaned);
        if existing
            .lines()
            .filter_map(|l| l.trim_start().strip_prefix("- "))
            .any(|l| normalize_turkish(l) == norm_new)
        {
            return Ok(false);
        }
        let mut updated = existing;
        if !updated.ends_with('\n') && !updated.is_empty() {
            updated.push('\n');
        }
        updated.push_str("- ");
        updated.push_str(&cleaned);
        updated.push('\n');
        write_private_atomic(&self.memory_md_path(), updated.as_bytes())?;
        Ok(true)
    }

    pub fn record_task_summary(&self, title: &str, details: &str) -> io::Result<PathBuf> {
        let slug = slugify(title);
        let stamp = Local::now().format("%Y-%m-%d_%H%M%S");
        let path = self.tasks_dir().join(format!("{}_{}.md", stamp, slug));
        let content = format!(
            "# {}\n\nTarih: {}\n\n{}\n",
            title.trim(),
            Local::now().to_rfc3339(),
            details.trim()
        );
        write_private_atomic(&path, content.as_bytes())?;
        Ok(path)
    }

    pub fn save_knowledge_note(&self, title: &str, content: &str) -> io::Result<PathBuf> {
        let slug = slugify(title);
        let path = self.knowledge_dir().join(format!("{}.md", slug));
        let body = format!("# {}\n\n{}\n", title.trim(), content.trim());
        write_private_atomic(&path, body.as_bytes())?;
        Ok(path)
    }

    pub fn read_memory_bullets(&self) -> Vec<String> {
        let Ok(raw) = read_private_file(&self.memory_md_path()) else {
            return Vec::new();
        };
        raw.lines()
            .filter_map(|l| l.trim_start().strip_prefix("- "))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }

    pub fn recent_task_summaries(&self, max_count: usize) -> Vec<(String, String)> {
        let Ok(entries) = fs::read_dir(self.tasks_dir()) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("md"))
            .collect();
        files.sort();
        files.reverse();
        let mut out = Vec::new();
        for p in files.into_iter().take(max_count) {
            if let Ok(txt) = read_private_file(&p) {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let preview: String = txt.chars().take(260).collect();
                out.push((name, preview.replace('\n', " ").trim().to_string()));
            }
        }
        out
    }

    /// Searches `memory.md`, `tasks/*.md`, and `knowledge/*.md` with Turkish-aware tokenization.
    pub fn search_brain(&self, query: &str, max_hits: usize) -> Vec<BrainSearchHit> {
        let tokens = tokenize_turkish(query);
        if tokens.is_empty() {
            return Vec::new();
        }
        let mut hits: Vec<BrainSearchHit> = Vec::new();

        // 1. memory.md lines
        for bullet in self.read_memory_bullets() {
            let score = score_text_against_tokens(&bullet, &tokens);
            if score > 0 {
                hits.push(BrainSearchHit {
                    source: "brain/memory.md".to_string(),
                    snippet: bullet,
                    score: score + 1,
                });
            }
        }

        // 2. Compiled LLM-Wiki pages (boosted +2 so synthesized truth ranks above raw logs),
        //    plus tasks/ and knowledge/ markdown files.
        for (dir_label, dir_path, bonus) in [
            ("brain/wiki/concepts", self.wiki_dir().join("concepts"), 2usize),
            ("brain/wiki/decisions", self.wiki_dir().join("decisions"), 2usize),
            ("brain/wiki/projects", self.wiki_dir().join("projects"), 2usize),
            ("brain/knowledge", self.knowledge_dir(), 1usize),
            ("brain/tasks", self.tasks_dir(), 0usize),
        ] {
            let Ok(entries) = fs::read_dir(&dir_path) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("md") {
                    continue;
                }
                let Ok(content) = read_private_file(&path) else {
                    continue;
                };
                let score = score_text_against_tokens(&content, &tokens);
                if score > 0 {
                    let fname = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let snippet: String = content
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(260)
                        .collect();
                    hits.push(BrainSearchHit {
                        source: format!("{}/{}", dir_label, fname),
                        snippet,
                        score: score + bonus,
                    });
                }
            }
        }

        hits.sort_by(|a, b| b.score.cmp(&a.score));
        hits.truncate(max_hits);
        hits
    }

    /// Builds a compact context block for system-prompt injection combining recent task logs
    /// and relevant knowledge/memory hits for the active user prompt.
    pub fn build_brain_context_block(&self, latest_prompt: &str) -> String {
        let mut sections: Vec<String> = Vec::new();
        let recent = self.recent_task_summaries(3);
        if !recent.is_empty() {
            let mut block = String::from("Son yerel beyin görev kayıtları:");
            for (name, prev) in recent {
                block.push_str(&format!("\n- [{}] {}", name, prev));
            }
            sections.push(block);
        }
        let hits = self.search_brain(latest_prompt, 3);
        let extra_hits: Vec<BrainSearchHit> = hits
            .into_iter()
            .filter(|h| h.source != "brain/memory.md")
            .collect();
        if !extra_hits.is_empty() {
            let mut block = String::from("İlgili yerel beyin notları:");
            for h in extra_hits {
                block.push_str(&format!("\n- ({}) {}", h.source, h.snippet));
            }
            sections.push(block);
        }
        sections.join("\n\n")
    }
}

pub fn normalize_turkish(s: &str) -> String {
    s.to_lowercase()
        .replace("i\u{307}", "i")
        .replace('ı', "i")
        .replace('ğ', "g")
        .replace('ü', "u")
        .replace('ş', "s")
        .replace('ö', "o")
        .replace('ç', "c")
}

fn tokenize_turkish(s: &str) -> Vec<String> {
    normalize_turkish(s)
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() >= 2)
        .map(|w| w.to_string())
        .collect()
}

fn score_text_against_tokens(text: &str, tokens: &[String]) -> usize {
    let norm = normalize_turkish(text);
    tokens.iter().filter(|tok| norm.contains(tok.as_str())).count()
}

fn slugify(raw: &str) -> String {
    let norm = normalize_turkish(raw);
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in norm.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
        if slug.len() >= 36 {
            break;
        }
    }
    let clean = slug.trim_matches('-').to_string();
    if clean.is_empty() {
        "gorev".to_string()
    } else {
        clean
    }
}

fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

fn reject_if_symlink(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Refusing symlink for private BlazeAI brain file",
        )),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn read_private_file(path: &Path) -> io::Result<String> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    let mut content = String::new();
    file.read_to_string(&mut content)?;
    Ok(content)
}

fn write_private_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    reject_if_symlink(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing parent directory"))?;
    ensure_private_dir(parent)?;

    let seq = BRAIN_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(".tmp.brain.{}.{}", std::process::id(), seq));
    let write_res = (|| -> io::Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&tmp_path)?;
        f.set_permissions(fs::Permissions::from_mode(0o600))?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brain_store_migrates_facts_logs_tasks_and_searches_turkish() {
        let tmp = tempfile::tempdir().unwrap();
        let brain = BrainStore::open_in_dir(tmp.path().join("brain"));

        let legacy_facts = vec![MemoryFact {
            id: "1".to_string(),
            text: "Kullanıcı Btrfs dosya sistemi ve Ptyxis terminali seviyor".to_string(),
            created_at: "2026-11-27".to_string(),
        }];
        brain.sync_with_memory_facts(&legacy_facts).unwrap();
        assert!(brain.append_memory_note("Rust projelerinde Fedora 45 konteyneri kullan").unwrap());
        assert!(!brain.append_memory_note("Rust projelerinde Fedora 45 konteyneri kullan").unwrap());

        let task_path = brain
            .record_task_summary("RTX 4000 Sürücü Notu", "Quadro RTX 4000 için akmod-nvidia kurulumu planlandı.")
            .unwrap();
        assert!(task_path.is_file());
        let mode = fs::metadata(&task_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        brain
            .save_knowledge_note("BlazeOS Mimari", "SolarUI Niri üzerinde çalışır ve Noctalia varsayılan kabuktur.")
            .unwrap();

        let hits = brain.search_brain("rtx 4000 surucu", 5);
        assert!(!hits.is_empty());
        assert!(hits[0].source.starts_with("brain/tasks/"));

        let ctx = brain.build_brain_context_block("Niri Noctalia kabuk nedir?");
        assert!(ctx.contains("Noctalia"));

        // Two-layer LLM-Wiki & Layer 06 Harness Retro checks
        let raw_p = brain
            .save_immutable_raw_source("DevFest Izmir Notu", "Phoenix mimarisi ve llm-d notlari")
            .unwrap();
        assert!(raw_p.is_file());
        let wiki_p = brain
            .save_wiki_page(
                "concepts",
                "Phoenix Mimarisi",
                "Kod tuketilebilir bir ciktidir; specs ve evals kalicidir. Bkz: [[agent-harness]].",
            )
            .unwrap();
        assert!(wiki_p.is_file());
        let idx = fs::read_to_string(brain.wiki_dir().join("index.md")).unwrap();
        assert!(idx.contains("[[phoenix-mimarisi]]"));

        let wiki_hits = brain.search_brain("Phoenix mimarisi evals", 5);
        assert!(!wiki_hits.is_empty());
        assert!(wiki_hits[0].source.starts_with("brain/wiki/concepts/"));

        for _ in 0..4 {
            brain
                .append_harness_trace("PostToolWrite", "write_file", "src/legacy.rs", "+12 -4")
                .unwrap();
        }
        brain
            .append_harness_trace("PreToolBlocked", "write_file", ".blaze-signing", "secret guard")
            .unwrap();
        let retro = brain.build_harness_retro_report();
        assert!(retro.contains("src/legacy.rs"));
        assert!(retro.contains(".blaze-signing"));
    }
}
