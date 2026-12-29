// ==============================================================================
// BlazeAI Turkish Voice Gallery (Piper TTS + whisper.cpp + Gemini Audio STT) & Vision
// - 6 selectable Gemini/Siri/Grok-style Turkish Voice Profiles backed by all 3
//   verified HuggingFace `v1.0.0` neural ONNX voices (`dfki`, `fahrettin`, `fettah`)
// - Proper Piper `--output_raw`, `--espeak_data`, `LD_LIBRARY_PATH`, and acoustic
//   length/noise/silence tuning with live `[Dinle]` sample preview & instant Barge-in
// - Resumable curl downloads (`--retry 3 -C -`) with real stderr reporting & size checks
// - Offline PipeWire `pw-record` -> `whisper-cli` STT + automatic Gemini audio fallback
// - Explicit user-triggered Wayland Vision capture via `/usr/bin/grim` + Base64
// ==============================================================================

use crate::blazeai::LocalMemoryStore;
use solar_common::{t, ui_lang};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

static VOICE_SEQ: AtomicU64 = AtomicU64::new(1);

pub const PIPER_VOICE_PERSEPHONE: &str = "tr_TR-dfki-medium";
pub const PIPER_VOICE_KOZ: &str = "tr_TR-fahrettin-medium";
pub const PIPER_VOICE_FETTAH: &str = "tr_TR-fettah-medium";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceProfile {
    pub id: &'static str,
    pub display_name: &'static str,
    pub tone_tr: &'static str,
    pub sample_text_tr: &'static str,
    pub onnx_voice_id: &'static str,
    pub length_scale: f32,
    pub noise_scale: f32,
    pub sentence_silence: f32,
}

impl VoiceProfile {
    /// Returns the localized tone / mood label for this voice profile.
    pub fn tone(&self) -> &'static str {
        match self.id {
            "aura" => t("Sıcak & Dengeli", "Warm & Balanced"),
            "poyraz" => t("Derin & Kararlı", "Deep & Steady"),
            "atlas" => t("Akıcı & Öğretici", "Clear & Instructive"),
            "lira" => t("Dingin & Huzurlu", "Calm & Soothing"),
            "vega" => t("Çevik & Hızlı", "Brisk & Agile"),
            "mika" => t("Canlı & Esprili", "Lively & Witty"),
            _ => self.tone_tr,
        }
    }

    /// Returns the localized short description for this voice profile.
    pub fn description(&self) -> &'static str {
        match self.id {
            "aura" => t(
                "Günlük sohbet ve genel asistan kullanımı için doğal ve sıcak ton.",
                "Natural, warm voice tuned for everyday chat and assistant guidance.",
            ),
            "poyraz" => t(
                "Doğrudan ve kararlı anlatım için tok erkek sesi.",
                "Resonant, firm voice tailored for direct and decisive feedback.",
            ),
            "atlas" => t(
                "Ders anlatımı, kod inceleme ve adım adım açıklamalar için net diksiyon.",
                "Articulate, measured voice built for tutorials and step-by-step explanations.",
            ),
            "lira" => t(
                "Sakinleştirici tempo ve yumuşak vurgularla dingin ses profili.",
                "Unrushed pacing and gentle cadence for a calm, reassuring presence.",
            ),
            "vega" => t(
                "Hızlı yanıtlar ve seri çalışma temposu için çevik konuşma ritmi.",
                "Snappy delivery tuned for fast answers and rapid-fire workflows.",
            ),
            "mika" => t(
                "Eğlenceli sohbetler ve mizahi yanıtlar için dinamik ses tonu.",
                "Expressive, upbeat delivery crafted for playful banter and humor.",
            ),
            _ => self.tone_tr,
        }
    }

    /// Returns the localized single-word mood tag for this voice profile.
    pub fn mood_tag(&self) -> &'static str {
        match self.id {
            "aura" => t("Dengeli", "Balanced"),
            "poyraz" => t("Kararlı", "Decisive"),
            "atlas" => t("Öğretici", "Scholarly"),
            "lira" => t("Dingin", "Calm"),
            "vega" => t("Hızlı", "Fast"),
            "mika" => t("Enerjik", "Upbeat"),
            _ => self.tone_tr,
        }
    }

    /// Returns the localized preview text for this voice profile.
    pub fn sample_text(&self) -> &'static str {
        match self.id {
            "aura" => t(
                "Merhaba, ben Aura. Sıcak ve dengeli tonumla BlazeOS masaüstünde yanındayım.",
                "Hello, I am Aura. I am right here on your BlazeOS desktop with a warm, balanced voice.",
            ),
            "poyraz" => t(
                "Merhaba, ben Poyraz. Net, tok ve doğrudan konuşurum.",
                "Hello, I am Poyraz. I speak clearly, firmly, and straight to the point.",
            ),
            "atlas" => t(
                "Merhaba, ben Atlas. Konuları adım adım ve anlaşılır biçimde anlatırım.",
                "Hello, I am Atlas. I explain topics clearly and step by step.",
            ),
            "lira" => t(
                "Merhaba, ben Lira. Sakin bir tempoyla seni dinlemeye ve motive etmeye hazırım.",
                "Hello, I am Lira. I am ready to listen and encourage you at a calm pace.",
            ),
            "vega" => t(
                "Selam, ben Vega. Zaman kaybetmeden doğrudan çözüme giderim.",
                "Hey, I am Vega. No wasted time—straight to the solution.",
            ),
            "mika" => t(
                "Selam, ben Mika! Enerjik ve keyifli bir sohbete hazır mısın?",
                "Hey, I am Mika! Ready for an energetic, fun conversation?",
            ),
            _ => self.sample_text_tr,
        }
    }
}

/// 6 selectable Turkish neural voice profiles (Gemini / Siri / Grok Voice Gallery style)
/// powered by all 3 verified official `rhasspy/piper-voices` `v1.0.0` Turkish ONNX models.
pub const VOICE_PROFILES: &[VoiceProfile] = &[
    VoiceProfile {
        id: "aura",
        display_name: "Aura",
        tone_tr: "Sıcak & Dengeli",
        sample_text_tr: "Merhaba, ben Aura. Sıcak ve dengeli tonumla BlazeOS masaüstünde yanındayım.",
        onnx_voice_id: PIPER_VOICE_PERSEPHONE,
        length_scale: 1.00,
        noise_scale: 0.667,
        sentence_silence: 0.20,
    },
    VoiceProfile {
        id: "poyraz",
        display_name: "Poyraz",
        tone_tr: "Derin & Kararlı",
        sample_text_tr: "Merhaba, ben Poyraz. Net, tok ve doğrudan konuşurum.",
        onnx_voice_id: PIPER_VOICE_KOZ,
        length_scale: 1.02,
        noise_scale: 0.62,
        sentence_silence: 0.22,
    },
    VoiceProfile {
        id: "atlas",
        display_name: "Atlas",
        tone_tr: "Akıcı & Öğretici",
        sample_text_tr: "Merhaba, ben Atlas. Konuları adım adım ve anlaşılır biçimde anlatırım.",
        onnx_voice_id: PIPER_VOICE_FETTAH,
        length_scale: 1.05,
        noise_scale: 0.60,
        sentence_silence: 0.28,
    },
    VoiceProfile {
        id: "lira",
        display_name: "Lira",
        tone_tr: "Dingin & Huzurlu",
        sample_text_tr: "Merhaba, ben Lira. Sakin bir tempoyla seni dinlemeye ve motive etmeye hazırım.",
        onnx_voice_id: PIPER_VOICE_PERSEPHONE,
        length_scale: 1.14,
        noise_scale: 0.55,
        sentence_silence: 0.34,
    },
    VoiceProfile {
        id: "vega",
        display_name: "Vega",
        tone_tr: "Çevik & Hızlı",
        sample_text_tr: "Selam, ben Vega. Zaman kaybetmeden doğrudan çözüme giderim.",
        onnx_voice_id: PIPER_VOICE_FETTAH,
        length_scale: 0.86,
        noise_scale: 0.68,
        sentence_silence: 0.12,
    },
    VoiceProfile {
        id: "mika",
        display_name: "Mika",
        tone_tr: "Canlı & Esprili",
        sample_text_tr: "Selam, ben Mika! Enerjik ve keyifli bir sohbete hazır mısın?",
        onnx_voice_id: PIPER_VOICE_PERSEPHONE,
        length_scale: 0.92,
        noise_scale: 0.82,
        sentence_silence: 0.15,
    },
];

pub fn resolve_voice_profile(voice_id_or_legacy: &str) -> &'static VoiceProfile {
    let key = voice_id_or_legacy.trim().to_ascii_lowercase();
    if let Some(found) = VOICE_PROFILES.iter().find(|p| p.id == key) {
        return found;
    }
    match voice_id_or_legacy.trim() {
        PIPER_VOICE_KOZ => &VOICE_PROFILES[1],
        PIPER_VOICE_FETTAH => &VOICE_PROFILES[2],
        _ => &VOICE_PROFILES[0],
    }
}

pub fn voice_root_dir() -> PathBuf {
    LocalMemoryStore::default_data_dir().join("voice")
}

pub fn piper_binary_path() -> Option<PathBuf> {
    let user_bin = voice_root_dir().join("piper/piper");
    if user_bin.is_file() {
        return Some(user_bin);
    }
    for sys in ["/usr/bin/piper", "/usr/local/bin/piper", "/usr/bin/piper-tts"] {
        let p = PathBuf::from(sys);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn whisper_binary_path() -> Option<PathBuf> {
    let user_bin = voice_root_dir().join("bin/whisper-cli");
    if user_bin.is_file() {
        return Some(user_bin);
    }
    for sys in [
        "/usr/bin/whisper-cli",
        "/usr/local/bin/whisper-cli",
        "/usr/bin/whisper-cpp",
        "/usr/bin/whisper",
    ] {
        let p = PathBuf::from(sys);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn pywhispercpp_available() -> bool {
    Command::new("/usr/bin/python3")
        .args(["-c", "import pywhispercpp"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn transcribe_wav_via_pywhispercpp(
    wav_path: &Path,
    model_path: &Path,
    lang_arg: &str,
) -> Result<String, String> {
    const PY_SCRIPT: &str = r#"
import sys
from pywhispercpp.model import Model
model_path, wav_path, lang = sys.argv[1], sys.argv[2], sys.argv[3]
kw = {"n_threads": 4}
if lang and lang != "auto":
    kw["language"] = lang
m = Model(model_path, print_realtime=False, print_progress=False)
segs = m.transcribe(wav_path, **kw)
print(" ".join(getattr(s, "text", "").strip() for s in segs if getattr(s, "text", "").strip()))
"#;
    let out = Command::new("/usr/bin/python3")
        .args(["-c", PY_SCRIPT])
        .arg(model_path)
        .arg(wav_path)
        .arg(lang_arg)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("pywhispercpp failed to start: {}", e))?;
    if !out.status.success() {
        return Err(t(
            "Yerel Whisper (pywhispercpp) sesi metne dönüştüremedi",
            "Local Whisper (pywhispercpp) could not transcribe audio",
        )
        .to_string());
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.is_empty() {
        Err(t("Ses algılanamadı", "No speech detected").to_string())
    } else {
        Ok(text)
    }
}

pub fn piper_voice_model_path(voice_id: &str) -> PathBuf {
    let safe = sanitize_onnx_voice_id(voice_id);
    voice_root_dir().join(format!("voices/{}.onnx", safe))
}

pub fn whisper_model_path(model_file: &str) -> PathBuf {
    let safe = model_file
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect::<String>();
    let name = if safe.ends_with(".bin") {
        safe
    } else {
        "ggml-base.bin".to_string()
    };
    voice_root_dir().join("models").join(name)
}

fn sanitize_onnx_voice_id(voice_id: &str) -> &'static str {
    let trimmed = voice_id.trim();
    match trimmed {
        PIPER_VOICE_KOZ | "poyraz" => PIPER_VOICE_KOZ,
        PIPER_VOICE_FETTAH | "atlas" | "vega" => PIPER_VOICE_FETTAH,
        _ => PIPER_VOICE_PERSEPHONE,
    }
}

fn is_valid_downloaded_file(path: &Path, min_bytes: u64) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && m.len() >= min_bytes)
        .unwrap_or(false)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoicePackStatus {
    pub piper_ready: bool,
    pub persephone_voice_ready: bool,
    pub koz_voice_ready: bool,
    pub fettah_voice_ready: bool,
    pub whisper_ready: bool,
    pub whisper_model_ready: bool,
}

impl VoicePackStatus {
    pub fn probe(stt_model: &str) -> Self {
        Self {
            piper_ready: piper_binary_path().is_some(),
            persephone_voice_ready: is_valid_downloaded_file(
                &piper_voice_model_path(PIPER_VOICE_PERSEPHONE),
                1_000_000,
            ),
            koz_voice_ready: is_valid_downloaded_file(
                &piper_voice_model_path(PIPER_VOICE_KOZ),
                1_000_000,
            ),
            fettah_voice_ready: is_valid_downloaded_file(
                &piper_voice_model_path(PIPER_VOICE_FETTAH),
                1_000_000,
            ),
            whisper_ready: whisper_binary_path().is_some() || pywhispercpp_available(),
            whisper_model_ready: is_valid_downloaded_file(&whisper_model_path(stt_model), 1_000_000),
        }
    }

    pub fn ready_onnx_voice_count(&self) -> usize {
        [
            self.persephone_voice_ready,
            self.koz_voice_ready,
            self.fettah_voice_ready,
        ]
        .into_iter()
        .filter(|b| *b)
        .count()
    }

    pub fn tts_ready_for(&self, voice_id: &str) -> bool {
        let prof = resolve_voice_profile(voice_id);
        self.piper_ready && is_valid_downloaded_file(&piper_voice_model_path(prof.onnx_voice_id), 1_000_000)
    }

    pub fn stt_ready(&self) -> bool {
        self.whisper_ready && self.whisper_model_ready
    }

    /// Returns a concise localized status summary for TTS and offline STT readiness.
    pub fn status_summary(&self) -> String {
        let voice_count = self.ready_onnx_voice_count();
        let tts = if self.piper_ready && voice_count > 0 {
            format!("{} ({}/3)", t("TTS hazır", "TTS ready"), voice_count)
        } else {
            t("TTS kurulu değil", "TTS not installed").to_string()
        };
        let stt = if self.stt_ready() {
            t("Çevrimdışı STT hazır", "Offline STT ready")
        } else if self.whisper_ready {
            t("Whisper modeli eksik", "Whisper model missing")
        } else {
            t("whisper-cpp kurulu değil", "whisper-cpp not installed")
        };
        format!("{} · {}", tts, stt)
    }
}

fn download_file_cancelable(
    url: &str,
    dest: &Path,
    min_bytes: u64,
    cancel: &AtomicBool,
) -> Result<(), String> {
    if !(url.starts_with("https://github.com/")
        || url.starts_with("https://huggingface.co/"))
    {
        return Err(t(
            "Yalnızca resmi GitHub veya HuggingFace kaynaklarına izin verilir",
            "Only official GitHub or HuggingFace sources are allowed",
        )
        .to_string());
    }
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    let tmp = dest.with_extension("download.tmp");

    let mut child = Command::new("/usr/bin/curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "15",
            "--retry",
            "3",
            "--retry-delay",
            "2",
            "--max-time",
            "600",
            "-C",
            "-",
            "-o",
        ])
        .arg(&tmp)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {}", t("İndirme başlatılamadı", "Failed to start download"), e))?;

    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&tmp);
            return Err(t("İndirme iptal edildi", "Download canceled").to_string());
        }
        match child.try_wait() {
            Ok(Some(st)) => {
                if !st.success() {
                    let mut err_buf = String::new();
                    if let Some(mut stderr) = child.stderr.take() {
                        use std::io::Read;
                        let _ = stderr.read_to_string(&mut err_buf);
                    }
                    let _ = fs::remove_file(&tmp);
                    let detail = err_buf.trim();
                    return Err(if detail.is_empty() {
                        format!("{} ({})", t("Dosya indirilemedi", "Could not download file"), url)
                    } else {
                        format!("{}: {}", t("İndirme hatası", "Download error"), detail)
                    });
                }
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(180)),
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                return Err(format!("{}: {}", t("İndirme hatası", "Download error"), e));
            }
        }
    }

    if !is_valid_downloaded_file(&tmp, min_bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(t(
            "İndirilen dosya eksik veya bozuk; lütfen tekrar deneyin",
            "Downloaded file is incomplete or corrupted; please try again",
        )
        .to_string());
    }

    fs::rename(&tmp, dest)
        .map_err(|e| format!("{}: {}", t("Dosya kaydedilemedi", "Could not save file"), e))?;
    Ok(())
}

/// Official verified HuggingFace `v1.0.0` URLs for all 3 Turkish Piper neural voices.
pub fn turkish_piper_voice_urls() -> [(&'static str, &'static str, &'static str, &'static str); 3] {
    [
        (
            PIPER_VOICE_PERSEPHONE,
            "https://huggingface.co/rhasspy/piper-voices/resolve/v1.0.0/tr/tr_TR/dfki/medium/tr_TR-dfki-medium.onnx",
            "https://huggingface.co/rhasspy/piper-voices/resolve/v1.0.0/tr/tr_TR/dfki/medium/tr_TR-dfki-medium.onnx.json",
            t(
                "Aura / Lira / Mika Türkçe sesi indiriliyor (dfki)...",
                "Downloading Aura / Lira / Mika Turkish voice (dfki)...",
            ),
        ),
        (
            PIPER_VOICE_KOZ,
            "https://huggingface.co/rhasspy/piper-voices/resolve/v1.0.0/tr/tr_TR/fahrettin/medium/tr_TR-fahrettin-medium.onnx",
            "https://huggingface.co/rhasspy/piper-voices/resolve/v1.0.0/tr/tr_TR/fahrettin/medium/tr_TR-fahrettin-medium.onnx.json",
            t(
                "Poyraz Türkçe sesi indiriliyor (fahrettin)...",
                "Downloading Poyraz Turkish voice (fahrettin)...",
            ),
        ),
        (
            PIPER_VOICE_FETTAH,
            "https://huggingface.co/rhasspy/piper-voices/resolve/v1.0.0/tr/tr_TR/fettah/medium/tr_TR-fettah-medium.onnx",
            "https://huggingface.co/rhasspy/piper-voices/resolve/v1.0.0/tr/tr_TR/fettah/medium/tr_TR-fettah-medium.onnx.json",
            t(
                "Atlas / Vega Türkçe sesi indiriliyor (fettah)...",
                "Downloading Atlas / Vega Turkish voice (fettah)...",
            ),
        ),
    ]
}

/// Resolves the official rhasspy/piper Linux release archive name for the target architecture.
pub fn piper_archive_name_for_arch(arch: &str) -> &'static str {
    match arch {
        "aarch64" | "arm64" => "piper_linux_aarch64.tar.gz",
        _ => "piper_linux_x86_64.tar.gz",
    }
}

/// Downloads Piper TTS native Linux binary and all 3 verified `v1.0.0` official Turkish
/// ONNX voices (`dfki`, `fahrettin`, `fettah`) powering the 6-profile Voice Gallery.
pub fn install_turkish_tts_pack<F>(cancel: &AtomicBool, on_status: F) -> Result<(), String>
where
    F: Fn(&str),
{
    let root = voice_root_dir();
    let _ = fs::create_dir_all(&root);
    let _ = fs::set_permissions(&root, fs::Permissions::from_mode(0o700));

    if piper_binary_path().is_none() {
        on_status(t(
            "Piper TTS motoru indiriliyor (~25 MB)...",
            "Downloading Piper TTS engine (~25 MB)...",
        ));
        let archive_name = piper_archive_name_for_arch(std::env::consts::ARCH);
        let tar_path = root.join(archive_name);
        let download_url = format!(
            "https://github.com/rhasspy/piper/releases/latest/download/{}",
            archive_name
        );
        download_file_cancelable(&download_url, &tar_path, 1_000_000, cancel)?;
        on_status(t("Piper TTS açılıyor...", "Extracting Piper TTS..."));
        let st = Command::new("/usr/bin/tar")
            .args(["-xzf"])
            .arg(&tar_path)
            .arg("-C")
            .arg(&root)
            .status()
            .map_err(|e| format!("{}: {}", t("tar hatası", "tar error"), e))?;
        let _ = fs::remove_file(&tar_path);
        if !st.success() {
            return Err(t(
                "Piper TTS arşivi açılamadı",
                "Could not extract Piper TTS archive",
            )
            .to_string());
        }
    }

    for (vid, onnx_url, json_url, msg) in turkish_piper_voice_urls() {
        let onnx_dest = piper_voice_model_path(vid);
        let json_dest = onnx_dest.with_extension("onnx.json");
        if !is_valid_downloaded_file(&onnx_dest, 1_000_000) {
            on_status(msg);
            download_file_cancelable(onnx_url, &onnx_dest, 1_000_000, cancel)?;
        }
        if !is_valid_downloaded_file(&json_dest, 256) {
            download_file_cancelable(json_url, &json_dest, 256, cancel)?;
        }
    }
    on_status(t(
        "Tüm Türkçe ses profilleri (6 ses) hazır",
        "All Turkish voice profiles (6 voices) ready",
    ));
    Ok(())
}

/// Downloads Whisper `ggml-base.bin` model for offline Turkish speech-to-text.
pub fn install_whisper_stt_model<F>(
    stt_model: &str,
    cancel: &AtomicBool,
    on_status: F,
) -> Result<(), String>
where
    F: Fn(&str),
{
    let dest = whisper_model_path(stt_model);
    if is_valid_downloaded_file(&dest, 1_000_000) {
        on_status(t(
            "Whisper ses tanıma modeli zaten hazır",
            "Whisper speech recognition model is already ready",
        ));
        return Ok(());
    }
    let fname = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "ggml-base.bin".to_string());
    let url = format!(
        "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{}",
        fname
    );
    on_status(&format!(
        "{} ({})...",
        t(
            "Whisper Türkçe dinleme modeli indiriliyor",
            "Downloading Whisper speech recognition model"
        ),
        fname
    ));
    download_file_cancelable(&url, &dest, 1_000_000, cancel)?;
    on_status(t(
        "Whisper ses tanıma modeli hazır",
        "Whisper speech recognition model ready",
    ));
    Ok(())
}

/// Opens BlazeOS's interactive terminal so the user can explicitly approve installing
/// Fedora 45's native `whisper-cpp` RPM for 100% offline speech recognition.
pub fn launch_install_whisper_cpp_in_terminal() -> Result<(), String> {
    let script = t(
        "echo '=== BlazeAI Çevrimdışı Ses Tanıma (whisper-cpp + pywhispercpp) Kurulumu ==='; \
sudo dnf5 install -y whisper-cpp python3-pywhispercpp; \
echo ''; read -r -p 'Kurulum tamamlandı. Kapatmak için Enter tuşuna basın...' _",
        "echo '=== BlazeAI Offline Speech Recognition (whisper-cpp + pywhispercpp) Setup ==='; \
sudo dnf5 install -y whisper-cpp python3-pywhispercpp; \
echo ''; read -r -p 'Installation complete. Press Enter to close...' _",
    );
    for (term, args) in [
        ("ptyxis", vec!["--", "bash", "-lc", script]),
        ("kitty", vec!["bash", "-lc", script]),
        ("alacritty", vec!["-e", "bash", "-lc", script]),
    ] {
        if Command::new(term).args(&args).spawn().is_ok() {
            return Ok(());
        }
    }
    Err(t(
        "Terminal başlatılamadı (ptyxis/kitty bulunamadı)",
        "Could not launch terminal (ptyxis/kitty not found)",
    )
    .to_string())
}

/// Cleans markdown markup and splits text into natural sentences for low-latency TTS streaming.
pub fn split_into_speakable_sentences(text: &str) -> Vec<String> {
    let mut clean = String::with_capacity(text.len());
    let mut in_code_fence = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("```") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence {
            continue;
        }
        let stripped = t
            .trim_start_matches('#')
            .trim_start_matches('-')
            .trim_start_matches('*')
            .replace("**", "")
            .replace("__", "")
            .replace('`', "");
        if !stripped.trim().is_empty() {
            clean.push_str(stripped.trim());
            clean.push('\n');
        }
    }

    let mut sentences = Vec::new();
    let mut buf = String::new();
    for ch in clean.chars() {
        buf.push(ch);
        if matches!(ch, '.' | '!' | '?' | '\n') && buf.trim().chars().count() >= 12 {
            let s = buf.split_whitespace().collect::<Vec<_>>().join(" ");
            if !s.is_empty() {
                sentences.push(s);
            }
            buf.clear();
        }
    }
    let rem = buf.split_whitespace().collect::<Vec<_>>().join(" ");
    if !rem.is_empty() {
        sentences.push(rem);
    }
    sentences
}

#[derive(Clone)]
pub struct VoiceSpeaker {
    cancel: Arc<AtomicBool>,
    active_pids: Arc<Mutex<Vec<u32>>>,
}

impl Default for VoiceSpeaker {
    fn default() -> Self {
        Self::new()
    }
}

impl VoiceSpeaker {
    pub fn new() -> Self {
        Self {
            cancel: Arc::new(AtomicBool::new(false)),
            active_pids: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Instant barge-in: immediately halts any ongoing Piper TTS + PipeWire playback.
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        if let Ok(mut pids) = self.active_pids.lock() {
            for pid in pids.drain(..) {
                unsafe {
                    libc::kill(pid as i32, libc::SIGTERM);
                }
            }
        }
    }

    pub fn speak_async(
        &self,
        text: String,
        voice_id: String,
        on_done: impl FnOnce() + Send + 'static,
    ) -> Result<(), String> {
        let Some(piper_bin) = piper_binary_path() else {
            return Err(t(
                "Piper TTS kurulu değil (Ayarlar -> Ses & Beyin bölümünden indirin)",
                "Piper TTS is not installed (download it from Settings -> Voice & Brain)",
            )
            .to_string());
        };
        let profile = resolve_voice_profile(&voice_id);
        let mut model_path = piper_voice_model_path(profile.onnx_voice_id);
        if !is_valid_downloaded_file(&model_path, 1_000_000) {
            // Fall back to any installed Turkish voice if the chosen voice wasn't downloaded yet
            let fallback = [PIPER_VOICE_PERSEPHONE, PIPER_VOICE_KOZ, PIPER_VOICE_FETTAH]
                .into_iter()
                .map(piper_voice_model_path)
                .find(|p| is_valid_downloaded_file(p, 1_000_000));
            if let Some(fb) = fallback {
                model_path = fb;
            } else {
                return Err(format!(
                    "{} ({}); {}",
                    t("Türkçe ses modeli bulunamadı", "Turkish voice model not found"),
                    profile.display_name,
                    t(
                        "Ayarlar -> Ses & Beyin bölümünden indirin",
                        "download it from Settings -> Voice & Brain"
                    )
                ));
            }
        }

        self.stop();
        self.cancel.store(false, Ordering::SeqCst);
        let shared_cancel = self.cancel.clone();
        let pids_arc = self.active_pids.clone();
        let sentences = split_into_speakable_sentences(&text);
        let piper_dir = piper_bin.parent().map(Path::to_path_buf);
        let length_scale_s = format!("{:.3}", profile.length_scale);
        let noise_scale_s = format!("{:.3}", profile.noise_scale);
        let silence_s = format!("{:.2}", profile.sentence_silence);

        std::thread::spawn(move || {
            for sentence in sentences {
                if shared_cancel.load(Ordering::SeqCst) {
                    break;
                }
                let mut cmd = Command::new(&piper_bin);
                cmd.args(["--model"])
                    .arg(&model_path)
                    .args([
                        "--output_raw",
                        "--length_scale",
                        &length_scale_s,
                        "--noise_scale",
                        &noise_scale_s,
                        "--sentence_silence",
                        &silence_s,
                    ]);
                if let Some(ref pdir) = piper_dir {
                    let espeak_dir = pdir.join("espeak-ng-data");
                    if espeak_dir.is_dir() {
                        cmd.args(["--espeak_data"]).arg(&espeak_dir);
                    }
                    let existing_ld = std::env::var("LD_LIBRARY_PATH").unwrap_or_default();
                    let new_ld = if existing_ld.is_empty() {
                        pdir.to_string_lossy().to_string()
                    } else {
                        format!("{}:{}", pdir.to_string_lossy(), existing_ld)
                    };
                    cmd.env("LD_LIBRARY_PATH", new_ld);
                }

                let Ok(mut piper) = cmd
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                else {
                    break;
                };
                let piper_pid = piper.id();
                let Some(piper_stdout) = piper.stdout.take() else {
                    let _ = piper.kill();
                    break;
                };
                // Prefer `paplay --raw` (PipeWire-Pulse), falling back to `pw-cat --playback --raw`.
                // Note: `pw-play` uses libsndfile and rejects raw headerless PCM from Piper on stdin.
                let play_res = if Path::new("/usr/bin/paplay").is_file() {
                    Command::new("/usr/bin/paplay")
                        .args(["--raw", "--rate=22050", "--channels=1", "--format=s16le"])
                        .stdin(Stdio::from(piper_stdout))
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                } else {
                    Command::new("/usr/bin/pw-cat")
                        .args([
                            "--playback",
                            "--raw",
                            "--rate",
                            "22050",
                            "--channels",
                            "1",
                            "--format",
                            "s16",
                            "-",
                        ])
                        .stdin(Stdio::from(piper_stdout))
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                };
                let Ok(mut play) = play_res else {
                    let _ = piper.kill();
                    break;
                };
                let play_pid = play.id();
                if let Ok(mut guard) = pids_arc.lock() {
                    guard.push(piper_pid);
                    guard.push(play_pid);
                }
                if let Some(mut stdin) = piper.stdin.take() {
                    let _ = stdin.write_all(sentence.as_bytes());
                    let _ = stdin.write_all(b"\n");
                }
                let _ = piper.wait();
                let _ = play.wait();
                if let Ok(mut guard) = pids_arc.lock() {
                    guard.retain(|p| *p != piper_pid && *p != play_pid);
                }
            }
            on_done();
        });
        Ok(())
    }
}

/// Computes normalized RMS amplitude (`0.0..=1.0`) for signed 16-bit mono PCM samples.
pub fn compute_pcm16_rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let norm = (s as f64) / 32768.0;
            norm * norm
        })
        .sum();
    (sum_sq / (samples.len() as f64)).sqrt().clamp(0.0, 1.0) as f32
}

/// Writes raw mono s16le PCM bytes wrapped in a valid 44-byte RIFF/WAVE header (0600 mode).
pub fn write_pcm16_mono_wav(path: &Path, sample_rate: u32, pcm_bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    let data_len = pcm_bytes.len().min(u32::MAX as usize - 36) as u32;
    let riff_chunk_size = 36u32.saturating_add(data_len);
    let byte_rate = sample_rate.saturating_mul(2);
    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&riff_chunk_size.to_le_bytes());
    header.extend_from_slice(b"WAVE");
    header.extend_from_slice(b"fmt ");
    header.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    header.extend_from_slice(&1u16.to_le_bytes()); // AudioFormat = 1 (PCM)
    header.extend_from_slice(&1u16.to_le_bytes()); // NumChannels = 1 (mono)
    header.extend_from_slice(&sample_rate.to_le_bytes());
    header.extend_from_slice(&byte_rate.to_le_bytes());
    header.extend_from_slice(&2u16.to_le_bytes()); // BlockAlign = 2 bytes
    header.extend_from_slice(&16u16.to_le_bytes()); // BitsPerSample = 16
    header.extend_from_slice(b"data");
    header.extend_from_slice(&data_len.to_le_bytes());

    let mut file = fs::File::create(path)
        .map_err(|e| format!("{}: {}", t("WAV dosyası oluşturulamadı", "Could not create WAV file"), e))?;
    let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
    file.write_all(&header)
        .and_then(|_| file.write_all(&pcm_bytes[..data_len as usize]))
        .map_err(|e| format!("{}: {}", t("WAV verisi yazılamadı", "Could not write WAV data"), e))?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VadDecision {
    Continue,
    AutoEndpoint,
}

/// Adaptive Voice Activity Detector (250ms ambient noise-floor calibration, speech onset,
/// 1.4s trailing-silence auto-endpointing in Hands-Free mode, and 45s safety cap).
#[derive(Debug, Clone)]
pub struct VadTracker {
    pub hands_free: bool,
    pub calibration_ms: u32,
    pub silence_endpoint_ms: u32,
    pub max_duration_ms: u32,
    elapsed_ms: u32,
    noise_floor_sum: f64,
    noise_floor_frames: u32,
    noise_floor: f32,
    speech_detected: bool,
    trailing_silence_ms: u32,
}

impl VadTracker {
    pub fn new(hands_free: bool) -> Self {
        Self {
            hands_free,
            calibration_ms: 250,
            silence_endpoint_ms: 1400,
            max_duration_ms: 45_000,
            elapsed_ms: 0,
            noise_floor_sum: 0.0,
            noise_floor_frames: 0,
            noise_floor: 0.012,
            speech_detected: false,
            trailing_silence_ms: 0,
        }
    }

    pub fn noise_floor(&self) -> f32 {
        self.noise_floor
    }

    pub fn speech_detected(&self) -> bool {
        self.speech_detected
    }

    pub fn push_frame(&mut self, rms: f32, frame_ms: u32) -> VadDecision {
        self.elapsed_ms = self.elapsed_ms.saturating_add(frame_ms);
        if self.elapsed_ms >= self.max_duration_ms {
            return VadDecision::AutoEndpoint;
        }
        if self.elapsed_ms <= self.calibration_ms {
            self.noise_floor_sum += rms.clamp(0.0, 1.0) as f64;
            self.noise_floor_frames = self.noise_floor_frames.saturating_add(1);
            if self.noise_floor_frames > 0 {
                self.noise_floor = ((self.noise_floor_sum / self.noise_floor_frames as f64) as f32)
                    .clamp(0.004, 0.08);
            }
            return VadDecision::Continue;
        }

        let onset_threshold = (self.noise_floor * 2.2).max(0.015);
        if rms >= onset_threshold {
            self.speech_detected = true;
            self.trailing_silence_ms = 0;
            return VadDecision::Continue;
        }

        if self.speech_detected {
            self.trailing_silence_ms = self.trailing_silence_ms.saturating_add(frame_ms);
            if self.hands_free && self.trailing_silence_ms >= self.silence_endpoint_ms {
                return VadDecision::AutoEndpoint;
            }
        }
        VadDecision::Continue
    }
}

pub struct ActiveRecording {
    child: Child,
    wav_path: PathBuf,
    stop_flag: Option<Arc<AtomicBool>>,
    reader_handle: Option<std::thread::JoinHandle<()>>,
}

impl ActiveRecording {
    /// Begins 16 kHz mono s16 PipeWire capture into a private `0600` runtime WAV file.
    pub fn start() -> Result<Self, String> {
        let rt_dir = solar_common::get_solar_runtime_dir().join("blazeai");
        let _ = fs::create_dir_all(&rt_dir);
        let _ = fs::set_permissions(&rt_dir, fs::Permissions::from_mode(0o700));
        let seq = VOICE_SEQ.fetch_add(1, Ordering::Relaxed);
        let wav_path = rt_dir.join(format!("rec-{}-{}.wav", std::process::id(), seq));

        // Prefer `parecord --file-format=wav` (PipeWire-Pulse), falling back to `pw-record`.
        let child = if Path::new("/usr/bin/parecord").is_file() {
            Command::new("/usr/bin/parecord")
                .args(["--file-format=wav", "--rate=16000", "--channels=1", "--format=s16le"])
                .arg(&wav_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        } else {
            Command::new("/usr/bin/pw-record")
                .args(["--rate", "16000", "--channels", "1", "--format", "s16"])
                .arg(&wav_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        }
        .map_err(|e| {
            format!(
                "{}: {}",
                t(
                    "Mikrofon kaydı (parecord) başlatılamadı",
                    "Could not start microphone recording (parecord)"
                ),
                e
            )
        })?;

        Ok(Self {
            child,
            wav_path,
            stop_flag: None,
            reader_handle: None,
        })
    }

    /// Starts streaming 16 kHz mono s16le PCM capture from PipeWire `pw-record -`,
    /// publishing real-time RMS (`f32::to_bits`) for the reactive waveform UI and firing
    /// `vad_rx` when Hands-Free VAD detects end-of-utterance (or 45s safety cap).
    pub fn start_streaming_with_vad(
        hands_free: bool,
    ) -> Result<(Self, Arc<AtomicU32>, async_channel::Receiver<()>), String> {
        let rt_dir = solar_common::get_solar_runtime_dir().join("blazeai");
        let _ = fs::create_dir_all(&rt_dir);
        let _ = fs::set_permissions(&rt_dir, fs::Permissions::from_mode(0o700));
        let seq = VOICE_SEQ.fetch_add(1, Ordering::Relaxed);
        let wav_path = rt_dir.join(format!("rec-vad-{}-{}.wav", std::process::id(), seq));

        // Prefer `parecord --raw` (clean s16le PCM from frame 0, zero header / zero wake pop).
        // Fall back to `pw-cat --record --raw` with a 320ms wake-up transient skip!
        let (mut child, warmup_ms): (Child, u32) = if Path::new("/usr/bin/parecord").is_file() {
            let c = Command::new("/usr/bin/parecord")
                .args(["--raw", "--rate=16000", "--channels=1", "--format=s16le"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| {
                    format!(
                        "{}: {}",
                        t(
                            "Mikrofon kaydı (parecord) başlatılamadı",
                            "Could not start microphone recording (parecord)"
                        ),
                        e
                    )
                })?;
            (c, 0)
        } else {
            let c = Command::new("/usr/bin/pw-cat")
                .args([
                    "--record",
                    "--raw",
                    "--rate",
                    "16000",
                    "--channels",
                    "1",
                    "--format",
                    "s16",
                    "-",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| {
                    format!(
                        "{}: {}",
                        t(
                            "Mikrofon kaydı (pw-cat) başlatılamadı",
                            "Could not start microphone recording (pw-cat)"
                        ),
                        e
                    )
                })?;
            (c, 320)
        };

        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(t(
                "Mikrofon ses akışı açılamadı",
                "Could not open microphone audio stream",
            )
            .to_string());
        };

        let rms_atomic = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let (vad_tx, vad_rx) = async_channel::bounded::<()>(1);

        let rms_thr = rms_atomic.clone();
        let stop_thr = stop_flag.clone();
        let wav_thr = wav_path.clone();

        let reader_handle = std::thread::spawn(move || {
            // 20ms @ 16kHz mono s16le = 320 samples = 640 bytes
            const CHUNK_BYTES: usize = 640;
            const MAX_PCM_BYTES: usize = 16000 * 2 * 45;
            let mut pcm_buf: Vec<u8> = Vec::with_capacity(16000 * 2 * 6);
            let mut chunk = [0u8; CHUNK_BYTES];
            let mut samples = [0i16; CHUNK_BYTES / 2];
            let mut vad = VadTracker::new(hands_free);
            let mut discarded_warmup_ms: u32 = 0;

            while !stop_thr.load(Ordering::Relaxed) {
                let mut read_total = 0usize;
                while read_total < CHUNK_BYTES {
                    match stdout.read(&mut chunk[read_total..]) {
                        Ok(0) => break,
                        Ok(n) => read_total += n,
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => {
                            read_total = 0;
                            break;
                        }
                    }
                }
                if read_total < 2 {
                    break;
                }
                let aligned = read_total - (read_total % 2);
                let sample_count = aligned / 2;
                let frame_ms = ((sample_count as u32) * 1000 / 16000).max(1);
                if discarded_warmup_ms < warmup_ms {
                    discarded_warmup_ms = discarded_warmup_ms.saturating_add(frame_ms);
                    continue;
                }
                if pcm_buf.len() + aligned <= MAX_PCM_BYTES {
                    pcm_buf.extend_from_slice(&chunk[..aligned]);
                }
                for i in 0..sample_count {
                    samples[i] = i16::from_le_bytes([chunk[2 * i], chunk[2 * i + 1]]);
                }
                let rms = compute_pcm16_rms(&samples[..sample_count]);
                rms_thr.store(rms.to_bits(), Ordering::Relaxed);

                if vad.push_frame(rms, frame_ms) == VadDecision::AutoEndpoint {
                    stop_thr.store(true, Ordering::SeqCst);
                    let _ = vad_tx.try_send(());
                    break;
                }
            }

            rms_thr.store(0.0f32.to_bits(), Ordering::Relaxed);
            if !pcm_buf.is_empty() {
                let _ = write_pcm16_mono_wav(&wav_thr, 16000, &pcm_buf);
            }
        });

        Ok((
            Self {
                child,
                wav_path,
                stop_flag: Some(stop_flag),
                reader_handle: Some(reader_handle),
            },
            rms_atomic,
            vad_rx,
        ))
    }

    pub fn stop_and_transcribe(self, stt_model: &str) -> Result<String, String> {
        self.stop_and_transcribe_with_fallback(stt_model, "")
    }

    /// Privacy-enforced stop & transcribe entry point: always stops capture and deletes the temp WAV,
    /// re-checks KVKK/Privacy consent (blocking mid-recording revocations before even local Whisper),
    /// and permits Gemini audio cloud fallback strictly when `cfg.allows_cloud_ai()` is true.
    pub fn stop_and_transcribe_for_cfg(
        self,
        cfg: &solar_common::OmnibarConfig,
        secrets: &crate::blazeai::BlazeAiSecrets,
    ) -> Result<String, String> {
        if let Err(err) = crate::ai_privacy::ensure_ai_request_allowed(cfg) {
            self.cancel();
            return Err(err);
        }
        let stt_model = cfg.ai_voice_stt_model.clone();
        let gemini_key = crate::ai_privacy::effective_gemini_stt_key(cfg, secrets);
        let allow_cloud = cfg.allows_cloud_ai();
        self.stop_and_transcribe_internal(&stt_model, &gemini_key, allow_cloud)
    }

    /// Transcribes recorded 16kHz audio offline via `whisper-cli` + `ggml-base.bin`,
    /// or transparently falls back to Gemini native audio STT when `whisper-cli` is not yet
    /// installed and a Gemini API key is configured. Temp WAV is always deleted immediately.
    pub fn stop_and_transcribe_with_fallback(
        self,
        stt_model: &str,
        gemini_api_key: &str,
    ) -> Result<String, String> {
        let cfg = solar_common::SolarConfig::load().omnibar;
        if let Err(err) = crate::ai_privacy::ensure_ai_request_allowed(&cfg) {
            self.cancel();
            return Err(err);
        }
        let allowed_key = if cfg.allows_cloud_ai() {
            gemini_api_key
        } else {
            ""
        };
        self.stop_and_transcribe_internal(stt_model, allowed_key, cfg.allows_cloud_ai())
    }

    fn stop_and_transcribe_internal(
        mut self,
        stt_model: &str,
        gemini_api_key: &str,
        allow_cloud_fallback: bool,
    ) -> Result<String, String> {
        if let Some(ref flag) = self.stop_flag {
            flag.store(true, Ordering::SeqCst);
        }
        let pid = self.child.id() as i32;
        unsafe {
            libc::kill(pid, libc::SIGINT);
        }
        std::thread::sleep(Duration::from_millis(120));
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(handle) = self.reader_handle.take() {
            let _ = handle.join();
        }

        let wav = self.wav_path.clone();
        let cleanup = || {
            let _ = fs::remove_file(&wav);
        };

        let model = whisper_model_path(stt_model);
        let lang_arg = if ui_lang().is_en() { "auto" } else { "tr" };
        if is_valid_downloaded_file(&model, 1_000_000) {
            if let Some(whisper_bin) = whisper_binary_path() {
                let out = Command::new(&whisper_bin)
                    .args(["-m"])
                    .arg(&model)
                    .args(["-f"])
                    .arg(&wav)
                    .args(["-l", lang_arg, "--no-timestamps"])
                    .output()
                    .map_err(|e| {
                        cleanup();
                        format!(
                            "{}: {}",
                            t("whisper-cli çalıştırılamadı", "Could not run whisper-cli"),
                            e
                        )
                    })?;
                cleanup();

                if !out.status.success() {
                    return Err(t(
                        "Yerel Whisper sesi metne dönüştüremedi",
                        "Local Whisper could not transcribe audio",
                    )
                    .to_string());
                }
                let text = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .map(|l| l.trim())
                    .filter(|l| !l.is_empty() && !l.starts_with('['))
                    .collect::<Vec<_>>()
                    .join(" ");
                return if text.is_empty() {
                    Err(t("Ses algılanamadı", "No speech detected").to_string())
                } else {
                    Ok(text)
                };
            }
            if pywhispercpp_available() && is_valid_downloaded_file(&wav, 1600) {
                let res = transcribe_wav_via_pywhispercpp(&wav, &model, lang_arg);
                cleanup();
                return res;
            }
        }

        // Fallback: native Gemini audio transcription strictly when Cloud consent is granted
        let clean_key = if allow_cloud_fallback {
            gemini_api_key.trim().replace(['\r', '\n'], "")
        } else {
            String::new()
        };
        if !clean_key.is_empty() && is_valid_downloaded_file(&wav, 2000) {
            let res = transcribe_wav_via_gemini(&wav, &clean_key);
            cleanup();
            return res;
        }

        cleanup();
        if whisper_binary_path().is_none() && !pywhispercpp_available() {
            if allow_cloud_fallback {
                Err(t(
                    "Çevrimdışı dinleme için Ses & Beyin sekmesinden 'whisper-cpp kur' veya Gemini API anahtarı ekleyin",
                    "Install 'whisper-cpp' in the Voice & Brain tab or add a Gemini API key for speech recognition",
                )
                .to_string())
            } else {
                Err(t(
                    "Yalnızca Yerel gizlilik modunda çevrimdışı dinleme için Ses & Beyin sekmesinden 'whisper-cpp kur' seçeneğini kullanın (bulut ses dökümü kapalı)",
                    "In Local-Only privacy mode, install 'whisper-cpp' in the Voice & Brain tab for offline speech recognition (cloud audio fallback is disabled)",
                )
                .to_string())
            }
        } else {
            Err(t(
                "Whisper Türkçe modeli indirilmemiş (Ses & Beyin sekmesinden indirin)",
                "Whisper speech model is not downloaded (download it in the Voice & Brain tab)",
            )
            .to_string())
        }
    }

    pub fn cancel(mut self) {
        if let Some(ref flag) = self.stop_flag {
            flag.store(true, Ordering::SeqCst);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(handle) = self.reader_handle.take() {
            let _ = handle.join();
        }
        let _ = fs::remove_file(&self.wav_path);
    }
}

fn transcribe_wav_via_gemini(wav_path: &Path, api_key: &str) -> Result<String, String> {
    let bytes = fs::read(wav_path).map_err(|e| {
        format!(
            "{}: {}",
            t("Ses kaydı okunamadı", "Could not read audio recording"),
            e
        )
    })?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(t(
            "Ses kaydı 8 MB sınırını aştı",
            "Audio recording exceeded the 8 MB limit",
        )
        .to_string());
    }
    let b64 = base64_encode(&bytes);
    let stt_prompt = t(
        "Bu ses kaydında konuşulanları yalnızca ham metin olarak yazıya dök. Başka hiçbir yorum veya açıklama ekleme.",
        "Transcribe the speech in this audio recording as plain text only. Do not add any commentary or explanation.",
    );
    let payload = serde_json::json!({
        "contents": [{
            "role": "user",
            "parts": [
                { "text": stt_prompt },
                { "inline_data": { "mime_type": "audio/wav", "data": b64 } }
            ]
        }],
        "generationConfig": { "temperature": 0.0 }
    });
    let payload_bytes = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
    let rt_dir = solar_common::get_solar_runtime_dir().join("blazeai");
    let _ = fs::create_dir_all(&rt_dir);
    let _ = fs::set_permissions(&rt_dir, fs::Permissions::from_mode(0o700));
    let seq = VOICE_SEQ.fetch_add(1, Ordering::Relaxed);
    let req_path = rt_dir.join(format!("stt-req-{}-{}.json", std::process::id(), seq));
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(&req_path)
        .and_then(|mut f| f.write_all(&payload_bytes))
        .map_err(|e| {
            format!(
                "{}: {}",
                t("Ses isteği yazılamadı", "Could not write audio request"),
                e
            )
        })?;

    let mut last_err = t("Ses metne dönüştürülemedi", "Could not transcribe audio").to_string();
    for model_id in ["gemini-3.8-flash", "gemini-2.5-flash", "gemini-3.5-flash-lite"] {
        let cfg_stdin = format!(
            "url = \"https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent\"\n\
header = \"Content-Type: application/json\"\n\
header = \"x-goog-api-key: {}\"\n\
data-binary = \"@{}\"\n",
            model_id,
            api_key.replace('\\', "\\\\").replace('"', "\\\""),
            req_path.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"")
        );

        let Ok(mut child) = Command::new("/usr/bin/curl")
            .args([
                "-sS",
                "-w",
                "\n__HTTP_CODE:%{http_code}",
                "--connect-timeout",
                "8",
                "--max-time",
                "18",
                "-K",
                "-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        else {
            let _ = fs::remove_file(&req_path);
            return Err(t(
                "Ses çözme isteği başlatılamadı",
                "Could not start audio transcription request",
            )
            .to_string());
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(cfg_stdin.as_bytes());
        }
        let Ok(out) = child.wait_with_output() else {
            last_err = t("Ses çözme isteği başarısız", "Audio transcription request failed").to_string();
            continue;
        };
        let raw_stdout = String::from_utf8_lossy(&out.stdout);
        let (body, http_code) = raw_stdout
            .rsplit_once("\n__HTTP_CODE:")
            .map(|(b, c)| (b, c.trim().parse::<u16>().unwrap_or(0)))
            .unwrap_or((raw_stdout.as_ref(), if out.status.success() { 200 } else { 0 }));

        if !out.status.success() || http_code >= 400 {
            if matches!(http_code, 404 | 400 | 429 | 500 | 503) {
                last_err = format!("Gemini STT HTTP {} ({})", http_code, model_id);
                continue;
            }
            let _ = fs::remove_file(&req_path);
            return Err(format!("Gemini STT HTTP {}", http_code));
        }

        let Ok(val) = serde_json::from_str::<serde_json::Value>(body) else {
            last_err = t("Geçersiz ses tanıma yanıtı", "Invalid speech recognition response").to_string();
            continue;
        };
        let text = val
            .get("candidates")
            .and_then(|c| c.as_array())
            .and_then(|a| a.first())
            .and_then(|c| c.get("content"))
            .and_then(|c| c.get("parts"))
            .and_then(|p| p.as_array())
            .map(|parts| {
                parts
                    .iter()
                    .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default()
            .trim()
            .to_string();
        let _ = fs::remove_file(&req_path);
        return if text.is_empty() {
            Err(t("Ses algılanamadı", "No speech detected").to_string())
        } else {
            Ok(text)
        };
    }
    let _ = fs::remove_file(&req_path);
    Err(last_err)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisionAttachment {
    pub mime_type: String,
    pub base64_data: String,
    pub width: i32,
    pub height: i32,
}

/// Captures a single explicit Wayland screenshot via `/usr/bin/grim`, downscales to <= 1280px wide,
/// encodes to Base64, and immediately deletes the temporary file from disk.
pub fn capture_wayland_screen_for_vision() -> Result<VisionAttachment, String> {
    let rt_dir = solar_common::get_solar_runtime_dir().join("blazeai");
    let _ = fs::create_dir_all(&rt_dir);
    let _ = fs::set_permissions(&rt_dir, fs::Permissions::from_mode(0o700));
    let seq = VOICE_SEQ.fetch_add(1, Ordering::Relaxed);
    let raw_png = rt_dir.join(format!("vision-{}-{}.png", std::process::id(), seq));

    let st = Command::new("/usr/bin/grim")
        .arg(&raw_png)
        .status()
        .map_err(|e| {
            format!(
                "{}: {}",
                t(
                    "Ekran yakalama (grim) başlatılamadı",
                    "Could not start screen capture (grim)"
                ),
                e
            )
        })?;
    if !st.success() || !raw_png.is_file() {
        let _ = fs::remove_file(&raw_png);
        return Err(t(
            "Wayland ekran görüntüsü yakalanamadı",
            "Could not capture Wayland screenshot",
        )
        .to_string());
    }

    let res = (|| -> Result<VisionAttachment, String> {
        let pixbuf = gdk_pixbuf::Pixbuf::from_file_at_scale(&raw_png, 1280, 720, true).map_err(
            |e| {
                format!(
                    "{}: {}",
                    t("Ekran görüntüsü ölçeklenemedi", "Could not scale screenshot"),
                    e
                )
            },
        )?;
        let width = pixbuf.width();
        let height = pixbuf.height();
        let jpeg_bytes = pixbuf.save_to_bufferv("jpeg", &[("quality", "82")]).map_err(|e| {
            format!(
                "{}: {}",
                t("JPEG kodlama hatası", "JPEG encoding error"),
                e
            )
        })?;
        Ok(VisionAttachment {
            mime_type: "image/jpeg".to_string(),
            base64_data: base64_encode(&jpeg_bytes),
            width,
            height,
        })
    })();
    let _ = fs::remove_file(&raw_png);
    res
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentence_splitter_cleans_markdown_and_skips_code_blocks() {
        let sample = "## Özet\n**BlazeOS** hazır. Şimdi test edebilirsin!\n```bash\necho gizli\n```\nHarika görünüyor?";
        let parts = split_into_speakable_sentences(sample);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0], "Özet BlazeOS hazır.");
        assert_eq!(parts[1], "Şimdi test edebilirsin!");
        assert_eq!(parts[2], "Harika görünüyor?");
        assert!(!parts.iter().any(|s| s.contains("echo gizli")));
    }

    #[test]
    fn base64_encoder_matches_rfc4648_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"BlazeOS"), "QmxhemVPUw==");
    }

    #[test]
    fn voice_gallery_profiles_and_v1_turkish_urls_are_valid() {
        assert_eq!(VOICE_PROFILES.len(), 6);
        for p in VOICE_PROFILES {
            assert_eq!(resolve_voice_profile(p.id).id, p.id);
            assert!(!p.display_name.is_empty());
            assert!(!p.sample_text_tr.is_empty());
        }
        assert_eq!(resolve_voice_profile(PIPER_VOICE_KOZ).id, "poyraz");
        assert_eq!(resolve_voice_profile(PIPER_VOICE_FETTAH).id, "atlas");

        let urls = turkish_piper_voice_urls();
        assert_eq!(urls.len(), 3);
        for (_, onnx, json, _) in urls {
            assert!(onnx.contains("/resolve/v1.0.0/tr/tr_TR/"));
            assert!(json.ends_with(".onnx.json"));
        }
    }

    #[test]
    fn voice_gallery_and_status_strings_localize_to_english() {
        let _lang_guard = crate::blazeai::UiLangTestGuard::set(solar_common::UiLang::En);
        let aura = resolve_voice_profile("aura");
        assert_eq!(aura.tone(), "Warm & Balanced");
        assert_eq!(aura.mood_tag(), "Balanced");
        assert!(aura.description().contains("Natural, warm voice"));
        assert!(aura.sample_text().contains("Hello, I am Aura"));

        let urls = turkish_piper_voice_urls();
        assert!(urls[0].3.contains("Downloading Aura"));

        let status = VoicePackStatus {
            piper_ready: true,
            persephone_voice_ready: true,
            koz_voice_ready: true,
            fettah_voice_ready: false,
            whisper_ready: true,
            whisper_model_ready: true,
        };
        assert_eq!(status.status_summary(), "TTS ready (2/3) · Offline STT ready");
    }

    #[test]
    fn pcm16_rms_and_wav_header_writer_produce_valid_output() {
        assert_eq!(compute_pcm16_rms(&[]), 0.0);
        assert_eq!(compute_pcm16_rms(&[0, 0, 0, 0]), 0.0);
        let half_scale = vec![16384i16; 320];
        let rms = compute_pcm16_rms(&half_scale);
        assert!((rms - 0.5).abs() < 0.01, "expected ~0.5 RMS, got {}", rms);

        let tmp = tempfile::tempdir().unwrap();
        let wav_path = tmp.path().join("test.wav");
        let pcm = vec![0u8; 640];
        write_pcm16_mono_wav(&wav_path, 16000, &pcm).unwrap();
        let bytes = fs::read(&wav_path).unwrap();
        assert_eq!(bytes.len(), 44 + 640);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(&bytes[36..40], b"data");
        let data_sz = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]);
        assert_eq!(data_sz, 640);
    }

    #[test]
    fn vad_tracker_calibrates_noise_floor_detects_speech_and_endpoints_after_1400ms_silence() {
        let mut vad = VadTracker::new(true);
        // 260ms of low ambient noise (13 x 20ms frames)
        for _ in 0..13 {
            assert_eq!(vad.push_frame(0.010, 20), VadDecision::Continue);
        }
        assert!(!vad.speech_detected());
        assert!((vad.noise_floor() - 0.010).abs() < 0.002);

        // 400ms of clear speech
        for _ in 0..20 {
            assert_eq!(vad.push_frame(0.18, 20), VadDecision::Continue);
        }
        assert!(vad.speech_detected());

        // 1380ms of trailing silence (69 x 20ms) -> still Continue
        for _ in 0..69 {
            assert_eq!(vad.push_frame(0.009, 20), VadDecision::Continue);
        }
        // 1400ms frame -> AutoEndpoint!
        assert_eq!(vad.push_frame(0.009, 20), VadDecision::AutoEndpoint);
    }

    #[test]
    fn vad_tracker_ignores_silence_only_and_enforces_45s_safety_cap() {
        let mut vad = VadTracker::new(true);
        // 10 seconds of pure ambient silence must NEVER falsely endpoint
        for _ in 0..500 {
            assert_eq!(vad.push_frame(0.008, 20), VadDecision::Continue);
        }
        assert!(!vad.speech_detected());

        // Push up to 45s cap (remaining 35s = 1750 frames)
        let mut hit_cap = false;
        for _ in 0..1760 {
            if vad.push_frame(0.008, 20) == VadDecision::AutoEndpoint {
                hit_cap = true;
                break;
            }
        }
        assert!(hit_cap, "VAD must enforce 45s safety cap");
    }

    #[test]
    fn vad_tracker_detects_quiet_laptop_mic_speech() {
        let mut vad = VadTracker::new(true);
        // 260ms of quiet laptop noise floor (0.003 -> clamped to 0.004, threshold 0.015)
        for _ in 0..13 {
            assert_eq!(vad.push_frame(0.003, 20), VadDecision::Continue);
        }
        assert!(!vad.speech_detected());
        // Quiet spoken syllable at 0.020 RMS triggers speech cleanly
        assert_eq!(vad.push_frame(0.020, 20), VadDecision::Continue);
        assert!(vad.speech_detected());
    }

    #[test]
    fn piper_archive_name_matches_target_arch() {
        assert_eq!(piper_archive_name_for_arch("x86_64"), "piper_linux_x86_64.tar.gz");
        assert_eq!(piper_archive_name_for_arch("aarch64"), "piper_linux_aarch64.tar.gz");
        assert_eq!(piper_archive_name_for_arch("arm64"), "piper_linux_aarch64.tar.gz");
    }
}
