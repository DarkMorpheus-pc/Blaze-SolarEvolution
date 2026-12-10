// ==============================================================================
// Blaze AI Motion — Local Voice Wake-Word & Speaker Verification Engine
// ==============================================================================
// - Opt-in ONLY (`wake_word_enabled: false` by default).
// - 100% local PipeWire 16 kHz mono ring-buffer listening + pure-Rust 24-dim
//   acoustic voiceprint verification (formant filterbank + autocorrelation pitch
//   + spectral shape + ZCR) BEFORE invoking local Whisper STT or waking Live Mode.
// - Privacy guarantee: NEVER persists raw audio recordings to disk. Only a tiny
//   L2-normalized numeric voiceprint centroid is stored at
//   `~/.local/state/blazeos/voice_profile.json` (`0600` inside `0700` dir).
// - Supports single-breath continuation commands:
//   "Hey Stolas, hava durumu nedir?" -> wakes Live Mode as Stolas + submits query.
// ==============================================================================

use crate::brain_store::normalize_turkish;
use crate::live_companion::{check_or_clean_stale_socket, live_socket_path, send_socket_command};
use crate::voice_pipeline::{
    compute_pcm16_rms, pywhispercpp_available, whisper_binary_path, whisper_model_path,
};
use serde::{Deserialize, Serialize};
use solar_common::{t, ui_lang, SolarConfig};
use std::f32::consts::PI;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tracing::{info, warn};

pub const WAKE_SAMPLE_RATE: u32 = 16_000;
pub const EMBEDDING_DIM: usize = 24;
const MIN_VOICED_FRAMES: usize = 8;
const FRAME_SAMPLES: usize = 400; // 25 ms @ 16 kHz
const HOP_SAMPLES: usize = 160; // 10 ms @ 16 kHz
const BAND_CENTERS_HZ: [f32; 16] = [
    130.0, 185.0, 250.0, 340.0, 460.0, 620.0, 820.0, 1080.0, 1400.0, 1800.0, 2300.0, 2900.0,
    3600.0, 4400.0, 5400.0, 6500.0,
];

static WAKE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WakePersona {
    Persephone,
    Stolas,
    Koz,
    Custom,
}

impl WakePersona {
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Persephone => "Persephone",
            Self::Stolas => "Stolas",
            Self::Koz => "Köz",
            Self::Custom => "Blaze",
        }
    }

    pub fn companion_name(&self) -> Option<&'static str> {
        match self {
            Self::Persephone => Some("Persephone"),
            Self::Stolas => Some("Stolas"),
            Self::Koz => Some("Köz"),
            Self::Custom => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct EnrollmentPrompt {
    pub step_index: usize,
    pub persona: WakePersona,
    pub prompt_tr: &'static str,
    pub prompt_en: &'static str,
    pub hint_tr: &'static str,
    pub hint_en: &'static str,
}

impl EnrollmentPrompt {
    pub fn text(&self) -> &'static str {
        if ui_lang().is_tr() {
            self.prompt_tr
        } else {
            self.prompt_en
        }
    }

    pub fn hint(&self) -> &'static str {
        if ui_lang().is_tr() {
            self.hint_tr
        } else {
            self.hint_en
        }
    }
}

/// 4 Google/Siri-style natural calibration questions covering all 3 companion personas
/// and natural Turkish/English sentence intonation.
pub const ENROLLMENT_PROMPTS: &[EnrollmentPrompt] = &[
    EnrollmentPrompt {
        step_index: 0,
        persona: WakePersona::Stolas,
        prompt_tr: "Hey Stolas, hava durumu nedir?",
        prompt_en: "Hey Stolas, what is the weather like?",
        hint_tr: "Normal konuşma tonunla, mikrofondan doğal mesafede söyle.",
        hint_en: "Speak in your natural voice at normal desk distance.",
    },
    EnrollmentPrompt {
        step_index: 1,
        persona: WakePersona::Persephone,
        prompt_tr: "Selam Persephone, FireHub'ı açar mısın?",
        prompt_en: "Hey Persephone, can you open FireHub?",
        hint_tr: "Sıcak ve akıcı biçimde; duraklamadan tek nefeste dene.",
        hint_en: "Say it smoothly in one natural breath.",
    },
    EnrollmentPrompt {
        step_index: 2,
        persona: WakePersona::Koz,
        prompt_tr: "Hey Köz, sistem sıcaklığı kaç derece?",
        prompt_en: "Hey Koz, what is the system temperature?",
        hint_tr: "Farklı bir vurgu tonu ses profilinin doğruluğunu artırır.",
        hint_en: "Slight natural variation improves voiceprint resilience.",
    },
    EnrollmentPrompt {
        step_index: 3,
        persona: WakePersona::Stolas,
        prompt_tr: "Selam Stolas, şu an ekranda ne var?",
        prompt_en: "Hey Stolas, what is on my screen right now?",
        hint_tr: "Son kalibrasyon adımı: kayıttan sonra ses imzan yalnızca yerel olarak saklanır.",
        hint_en: "Final calibration step: only a numeric voiceprint is saved locally.",
    },
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeakerEmbedding {
    pub vector: [f32; EMBEDDING_DIM],
    pub voiced_frames: usize,
    pub mean_rms: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceProfile {
    pub schema_version: u32,
    pub created_at: String,
    pub sample_count: usize,
    pub centroid: [f32; EMBEDDING_DIM],
    pub mean_intra_similarity: f32,
    pub recommended_threshold: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpeakerVerificationResult {
    pub accepted: bool,
    pub similarity: f32,
    pub threshold: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WakeMatch {
    pub matched_phrase: String,
    pub persona: WakePersona,
    pub tail_command: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WakeTestOutcome {
    pub transcript: String,
    pub speaker_result: Option<SpeakerVerificationResult>,
    pub wake_match: Option<WakeMatch>,
    pub voiced_frames: usize,
}

pub fn wake_pid_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("blaze-wake.pid")
}

pub fn voice_profile_path() -> PathBuf {
    let base = std::env::var("XDG_STATE_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
            PathBuf::from(home).join(".local/state")
        });
    base.join("blazeos").join("voice_profile.json")
}

pub fn load_voice_profile() -> Option<VoiceProfile> {
    load_voice_profile_at(&voice_profile_path())
}

pub fn load_voice_profile_at(path: &Path) -> Option<VoiceProfile> {
    let raw = fs::read_to_string(path).ok()?;
    let prof: VoiceProfile = serde_json::from_str(&raw).ok()?;
    if prof.schema_version == 1 && prof.sample_count >= 3 {
        Some(prof)
    } else {
        None
    }
}

pub fn save_voice_profile_at(path: &Path, profile: &VoiceProfile) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("voice_profile mkdir error: {e}"))?;
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    let bytes = serde_json::to_vec_pretty(profile)
        .map_err(|e| format!("voice_profile serialize error: {e}"))?;
    let seq = WAKE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp.{}.{}", std::process::id(), seq));
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&tmp)
        .map_err(|e| format!("voice_profile tmp open error: {e}"))?;
    f.write_all(&bytes)
        .map_err(|e| format!("voice_profile write error: {e}"))?;
    f.sync_all()
        .map_err(|e| format!("voice_profile sync error: {e}"))?;
    drop(f);
    fs::rename(&tmp, path).map_err(|e| format!("voice_profile atomic rename error: {e}"))?;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    Ok(())
}

pub fn delete_voice_profile() -> Result<(), String> {
    let p = voice_profile_path();
    if p.exists() {
        fs::remove_file(&p).map_err(|e| format!("voice_profile delete error: {e}"))?;
    }
    Ok(())
}

// ============================================================================
// Pure-Rust 16 kHz DSP Acoustic Speaker Embedding & Cosine Verification
// ============================================================================

fn goertzel_power(frame: &[f32], freq_hz: f32, sample_rate: f32) -> f32 {
    let n = frame.len() as f32;
    if n < 8.0 {
        return 0.0;
    }
    let omega = 2.0 * PI * freq_hz / sample_rate;
    let coeff = 2.0 * omega.cos();
    let mut s0;
    let mut s1 = 0.0_f32;
    let mut s2 = 0.0_f32;
    for &x in frame {
        s0 = x + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
    (power.max(0.0)) / (n * n)
}

fn estimate_pitch_hz(frame: &[f32], sample_rate: u32) -> Option<f32> {
    let min_lag = ((sample_rate as f32) / 380.0).round() as usize;
    let max_lag = (((sample_rate as f32) / 75.0).round() as usize).min(frame.len().saturating_sub(4));
    if min_lag >= max_lag {
        return None;
    }
    let mut energy = 0.0_f32;
    for &x in frame {
        energy += x * x;
    }
    if energy < 1e-6 {
        return None;
    }
    let mut best_lag = 0usize;
    let mut best_corr = 0.0_f32;
    for lag in min_lag..=max_lag {
        let mut dot = 0.0_f32;
        for i in 0..(frame.len() - lag) {
            dot += frame[i] * frame[i + lag];
        }
        let norm = dot / energy;
        if norm > best_corr {
            best_corr = norm;
            best_lag = lag;
        }
    }
    if best_corr >= 0.30 && best_lag > 0 {
        Some((sample_rate as f32) / (best_lag as f32))
    } else {
        None
    }
}

/// Extracts a privacy-preserving, L2-normalized 24-dimensional acoustic voiceprint from
/// 16 kHz mono s16le PCM. Returns `None` if the clip has insufficient voiced speech.
pub fn extract_speaker_embedding(
    pcm_s16le: &[i16],
    sample_rate: u32,
) -> Option<SpeakerEmbedding> {
    if sample_rate < 8_000 || pcm_s16le.len() < FRAME_SAMPLES * MIN_VOICED_FRAMES {
        return None;
    }

    let sr = sample_rate as f32;
    let mut hann = [0.0_f32; FRAME_SAMPLES];
    for (i, w) in hann.iter_mut().enumerate() {
        *w = 0.5 - 0.5 * (2.0 * PI * (i as f32) / ((FRAME_SAMPLES - 1) as f32)).cos();
    }

    // First pass: estimate frame energies to establish an adaptive VAD gate
    let mut frame_rms_list: Vec<(usize, f32)> = Vec::new();
    let mut pos = 0usize;
    while pos + FRAME_SAMPLES <= pcm_s16le.len() {
        let rms = compute_pcm16_rms(&pcm_s16le[pos..pos + FRAME_SAMPLES]);
        frame_rms_list.push((pos, rms));
        pos += HOP_SAMPLES;
    }
    if frame_rms_list.is_empty() {
        return None;
    }
    let peak_rms = frame_rms_list
        .iter()
        .map(|&(_, r)| r)
        .fold(0.0_f32, f32::max);
    if peak_rms < 0.015 {
        return None;
    }
    let vad_gate = (peak_rms * 0.22).max(0.012);

    let mut band_sum = [0.0_f64; 16];
    let mut pitches: Vec<f32> = Vec::new();
    let mut zcrs: Vec<f32> = Vec::new();
    let mut centroids: Vec<f32> = Vec::new();
    let mut rolloffs: Vec<f32> = Vec::new();
    let mut flatnesses: Vec<f32> = Vec::new();
    let mut voiced_rms_sum = 0.0_f64;
    let mut voiced_count = 0usize;
    let mut windowed = [0.0_f32; FRAME_SAMPLES];

    for (start, rms) in frame_rms_list {
        if rms < vad_gate {
            continue;
        }
        voiced_count += 1;
        voiced_rms_sum += rms as f64;

        // Pre-emphasis + Hann window + ZCR
        let mut prev = (pcm_s16le[start] as f32) / 32768.0;
        let mut zc = 0usize;
        for i in 0..FRAME_SAMPLES {
            let cur = (pcm_s16le[start + i] as f32) / 32768.0;
            if i > 0 && ((cur >= 0.0) != (prev >= 0.0)) {
                zc += 1;
            }
            let emph = cur - 0.95 * prev;
            windowed[i] = emph * hann[i];
            prev = cur;
        }
        zcrs.push((zc as f32) / (FRAME_SAMPLES as f32));

        // Pitch estimation on un-emphasized Hann frame for strong fundamental harmonic
        let mut raw_win = [0.0_f32; FRAME_SAMPLES];
        for i in 0..FRAME_SAMPLES {
            raw_win[i] = ((pcm_s16le[start + i] as f32) / 32768.0) * hann[i];
        }
        if let Some(f0) = estimate_pitch_hz(&raw_win, sample_rate) {
            pitches.push(f0);
        }

        let mut powers = [0.0_f32; 16];
        let mut total_pow = 0.0_f32;
        let mut weighted_freq = 0.0_f32;
        let mut log_pow_sum = 0.0_f32;
        for (bi, &freq) in BAND_CENTERS_HZ.iter().enumerate() {
            let p = goertzel_power(&windowed, freq, sr).max(1e-12);
            powers[bi] = p;
            total_pow += p;
            weighted_freq += p * freq;
            log_pow_sum += p.ln();
        }
        // Normalize log band energy relative to frame total power so volume changes don't skew voiceprint
        let ref_log = (total_pow / 16.0).max(1e-12).ln();
        for bi in 0..16 {
            let rel_db = (powers[bi].ln() - ref_log).clamp(-12.0, 12.0) / 12.0;
            band_sum[bi] += rel_db as f64;
        }
        centroids.push((weighted_freq / total_pow.max(1e-12)) / 4000.0);
        let mut cum = 0.0_f32;
        let mut roll_hz = BAND_CENTERS_HZ[15];
        for (bi, &p) in powers.iter().enumerate() {
            cum += p;
            if cum >= total_pow * 0.85 {
                roll_hz = BAND_CENTERS_HZ[bi];
                break;
            }
        }
        rolloffs.push(roll_hz / 6500.0);
        let geom = (log_pow_sum / 16.0).exp();
        let arith = (total_pow / 16.0).max(1e-12);
        flatnesses.push((geom / arith).clamp(0.0, 1.0));
    }

    if voiced_count < MIN_VOICED_FRAMES {
        return None;
    }

    let mean_std = |vals: &[f32]| -> (f32, f32) {
        if vals.is_empty() {
            return (0.0, 0.0);
        }
        let n = vals.len() as f32;
        let mean = vals.iter().sum::<f32>() / n;
        let var = vals.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n;
        (mean, var.sqrt())
    };

    let (pitch_mean, pitch_std) = mean_std(&pitches);
    let (zcr_mean, zcr_std) = mean_std(&zcrs);
    let (cent_mean, _) = mean_std(&centroids);
    let (roll_mean, _) = mean_std(&rolloffs);
    let (flat_mean, _) = mean_std(&flatnesses);
    let mean_rms = (voiced_rms_sum / (voiced_count as f64)) as f32;

    let mut vec = [0.0_f32; EMBEDDING_DIM];
    for bi in 0..16 {
        vec[bi] = (band_sum[bi] / (voiced_count as f64)) as f32;
    }
    // Emphasize pitch & spectral identity cues alongside vocal tract formants
    vec[16] = ((pitch_mean - 165.0) / 110.0).clamp(-1.5, 1.5) * 1.4;
    vec[17] = (pitch_std / 60.0).clamp(0.0, 1.5);
    vec[18] = (zcr_mean * 4.0).clamp(0.0, 1.5);
    vec[19] = (zcr_std * 6.0).clamp(0.0, 1.5);
    vec[20] = cent_mean.clamp(0.0, 1.5) * 1.2;
    vec[21] = roll_mean.clamp(0.0, 1.5) * 1.1;
    vec[22] = flat_mean.clamp(0.0, 1.0);
    vec[23] = (mean_rms / peak_rms.max(1e-6)).clamp(0.0, 1.0);

    let norm = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm < 1e-6 {
        return None;
    }
    for v in &mut vec {
        *v /= norm;
    }

    Some(SpeakerEmbedding {
        vector: vec,
        voiced_frames: voiced_count,
        mean_rms,
    })
}

pub fn cosine_similarity(a: &[f32; EMBEDDING_DIM], b: &[f32; EMBEDDING_DIM]) -> f32 {
    let mut dot = 0.0_f32;
    let mut na = 0.0_f32;
    let mut nb = 0.0_f32;
    for i in 0..EMBEDDING_DIM {
        dot += a[i] * b[i];
        na += a[i] * a[i];
        nb += b[i] * b[i];
    }
    let denom = (na * nb).sqrt();
    if denom < 1e-8 {
        0.0
    } else {
        (dot / denom).clamp(-1.0, 1.0)
    }
}

pub fn build_voice_profile(embeddings: &[SpeakerEmbedding]) -> Result<VoiceProfile, String> {
    if embeddings.len() < 3 {
        return Err(t(
            "Ses profili oluşturmak için en az 3 net konuşma örneği gereklidir.",
            "At least 3 clear speech samples are required to build a voice profile.",
        )
        .to_string());
    }
    let mut centroid = [0.0_f32; EMBEDDING_DIM];
    for emb in embeddings {
        for i in 0..EMBEDDING_DIM {
            centroid[i] += emb.vector[i];
        }
    }
    let norm = centroid.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm < 1e-6 {
        return Err(t(
            "Ses örneklerinden geçerli bir imza çıkarılamadı.",
            "Could not compute a valid voice signature from samples.",
        )
        .to_string());
    }
    for v in &mut centroid {
        *v /= norm;
    }

    let sims: Vec<f32> = embeddings
        .iter()
        .map(|e| cosine_similarity(&centroid, &e.vector))
        .collect();
    let mean_sim = sims.iter().sum::<f32>() / (sims.len() as f32);
    let min_sim = sims.iter().copied().fold(1.0_f32, f32::min);
    if min_sim < 0.45 {
        return Err(t(
            "Kayıtlar arasında çok fazla gürültü veya tutarsızlık var; lütfen sessiz bir ortamda tekrar dene.",
            "Too much noise or inconsistency between samples; please retry in a quieter environment.",
        )
        .to_string());
    }

    let recommended_threshold = (min_sim - 0.08).clamp(0.70, 0.86);
    Ok(VoiceProfile {
        schema_version: 1,
        created_at: chrono::Local::now().to_rfc3339(),
        sample_count: embeddings.len(),
        centroid,
        mean_intra_similarity: mean_sim,
        recommended_threshold,
    })
}

pub fn verify_speaker(
    profile: &VoiceProfile,
    candidate: &SpeakerEmbedding,
    threshold: f32,
) -> SpeakerVerificationResult {
    let eff_thr = threshold.clamp(0.55, 0.95);
    let sim = cosine_similarity(&profile.centroid, &candidate.vector);
    SpeakerVerificationResult {
        accepted: sim >= eff_thr,
        similarity: sim,
        threshold: eff_thr,
    }
}

// ============================================================================
// Wake Phrase & Single-Breath Command Parser
// ============================================================================

fn levenshtein_small(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    if a_chars.is_empty() {
        return b_chars.len();
    }
    if b_chars.is_empty() {
        return a_chars.len();
    }
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0usize; b_chars.len() + 1];
    for (i, &ca) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b_chars.iter().enumerate() {
            let cost = if ca == cb { 0 } else { 1 };
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b_chars.len()]
}

fn classify_persona_word(norm_word: &str) -> Option<WakePersona> {
    if norm_word == "persephone"
        || norm_word == "persefon"
        || norm_word == "persefone"
        || (norm_word.len() >= 7 && levenshtein_small(norm_word, "persephone") <= 2)
    {
        return Some(WakePersona::Persephone);
    }
    if norm_word == "stolas"
        || norm_word == "stola"
        || norm_word == "stolaz"
        || norm_word == "istolas"
        || (norm_word.len() >= 5 && levenshtein_small(norm_word, "stolas") <= 1)
    {
        return Some(WakePersona::Stolas);
    }
    if norm_word == "koz" || norm_word == "kooz" {
        return Some(WakePersona::Koz);
    }
    None
}

fn is_greeting_token(norm_word: &str) -> bool {
    matches!(
        norm_word,
        "hey" | "hay" | "ey" | "selam" | "salam" | "merhaba" | "hello" | "hi"
    )
}

/// Parses an offline STT transcript against configured wake phrases (`Hey/Selam Persephone|Stolas|Köz`),
/// returning the matched persona and any single-breath continuation command after the wake word.
pub fn parse_wake_utterance(transcript: &str, configured_phrases: &[String]) -> Option<WakeMatch> {
    let trimmed = transcript.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Collect tokens with their original byte spans so we preserve exact Turkish tail command casing
    let mut spans: Vec<(usize, usize, String)> = Vec::new();
    let mut idx = 0usize;
    let bytes = trimmed.as_bytes();
    while idx < bytes.len() {
        while idx < bytes.len() {
            let ch = trimmed[idx..].chars().next().unwrap();
            if ch.is_alphanumeric() {
                break;
            }
            idx += ch.len_utf8();
        }
        if idx >= bytes.len() {
            break;
        }
        let start = idx;
        while idx < bytes.len() {
            let ch = trimmed[idx..].chars().next().unwrap();
            if !ch.is_alphanumeric() && ch != '\'' && ch != '’' {
                break;
            }
            idx += ch.len_utf8();
        }
        let raw_tok = &trimmed[start..idx];
        let norm_tok = normalize_turkish(raw_tok)
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>();
        if !norm_tok.is_empty() {
            spans.push((start, idx, norm_tok));
        }
    }

    if spans.len() < 2 {
        return None;
    }

    let extract_tail = |end_byte: usize| -> Option<String> {
        let rest = trimmed[end_byte..]
            .trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, ',' | '!' | '?' | '.' | ':' | ';' | '-')
            })
            .trim();
        if rest.len() >= 2 {
            Some(rest.to_string())
        } else {
            None
        }
    };

    // 1. Check exact / phonetic configured phrases (first 4 tokens window so mid-sentence chatter doesn't misfire)
    let search_limit = spans.len().min(5);
    for phrase in configured_phrases {
        let p_words: Vec<String> = normalize_turkish(phrase)
            .split_whitespace()
            .map(|w| {
                w.chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .collect::<String>()
            })
            .filter(|w| !w.is_empty())
            .collect();
        if p_words.len() < 2 || spans.len() < p_words.len() {
            continue;
        }
        for i in 0..=search_limit.saturating_sub(p_words.len()) {
            let ok = p_words.iter().enumerate().all(|(k, pw)| {
                let got = &spans[i + k].2;
                got == pw
                    || (k == 0 && is_greeting_token(pw) && is_greeting_token(got))
                    || (pw.len() >= 5 && levenshtein_small(got, pw) <= 1)
                    || (pw == "persephone"
                        && classify_persona_word(got) == Some(WakePersona::Persephone))
                    || (pw == "stolas"
                        && classify_persona_word(got) == Some(WakePersona::Stolas))
                    || (pw == "koz" && classify_persona_word(got) == Some(WakePersona::Koz))
            });
            if ok {
                let end_byte = spans[i + p_words.len() - 1].1;
                let persona = p_words
                    .iter()
                    .find_map(|w| classify_persona_word(w))
                    .unwrap_or(WakePersona::Custom);
                return Some(WakeMatch {
                    matched_phrase: phrase.clone(),
                    persona,
                    tail_command: extract_tail(end_byte),
                });
            }
        }
    }

    // 2. Built-in fallback for greeting + canonical companion name in first 3 tokens
    for i in 0..spans.len().min(3).saturating_sub(1) {
        if is_greeting_token(&spans[i].2) {
            if let Some(persona) = classify_persona_word(&spans[i + 1].2) {
                let end_byte = spans[i + 1].1;
                return Some(WakeMatch {
                    matched_phrase: format!("{} {}", spans[i].2, persona.display_name()),
                    persona,
                    tail_command: extract_tail(end_byte),
                });
            }
        }
    }

    None
}

// ============================================================================
// PipeWire RAM Recording, Ephemeral Whisper STT & Wake Daemon
// ============================================================================

/// Spawns a 16 kHz mono s16le raw PCM PipeWire/PulseAudio capture child on Fedora 45+.
/// Prefers `parecord --raw` / `parec --raw` / `pw-cat --record --raw` because `pw-record`
/// without `--raw` fails with libsndfile when streaming to non-seekable stdout `-`.
fn spawn_raw_pcm16_capture() -> Result<std::process::Child, String> {
    let candidates: &[(&str, &[&str])] = &[
        (
            "parecord",
            &["--rate=16000", "--channels=1", "--format=s16le", "--raw"],
        ),
        (
            "parec",
            &["--rate=16000", "--channels=1", "--format=s16le", "--raw"],
        ),
        (
            "pw-cat",
            &[
                "--record",
                "--raw",
                "--rate",
                "16000",
                "--channels",
                "1",
                "--format",
                "s16",
                "-",
            ],
        ),
    ];
    let mut last_err = String::new();
    for &(bin, args) in candidates {
        match Command::new(bin)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => return Ok(child),
            Err(e) => last_err = format!("{bin}: {e}"),
        }
    }
    Err(format!(
        "{}: {last_err}",
        t(
            "PipeWire mikrofon akışı başlatılamadı (parecord/parec/pw-cat)",
            "Could not start PipeWire microphone capture (parecord/parec/pw-cat)"
        )
    ))
}

/// Converts raw little-endian s16le byte stream chunks into `i16` samples while carrying
/// any trailing odd byte across read boundaries to prevent 16-bit PCM misalignment.
pub(crate) fn decode_pcm16le_stream(bytes: &[u8], carry: &mut Option<u8>, out: &mut Vec<i16>) {
    out.clear();
    if bytes.is_empty() {
        return;
    }
    let mut slice = bytes;
    if let Some(prev) = carry.take() {
        out.push(i16::from_le_bytes([prev, slice[0]]));
        slice = &slice[1..];
    }
    for pair in slice.chunks_exact(2) {
        out.push(i16::from_le_bytes([pair[0], pair[1]]));
    }
    if slice.len() % 2 == 1 {
        *carry = Some(slice[slice.len() - 1]);
    }
}

/// Records `duration_ms` of 16 kHz mono s16le PCM directly into RAM via PipeWire.
/// NEVER writes raw audio to persistent storage.
pub fn record_pipewire_clip_pcm16(duration_ms: u64) -> Result<Vec<i16>, String> {
    let target_samples = ((WAKE_SAMPLE_RATE as u64) * duration_ms.clamp(800, 6_000) / 1000) as usize;
    let target_bytes = target_samples * 2;

    let mut child = spawn_raw_pcm16_capture()?;

    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Missing capture stdout".to_string())?;
    let mut buf = Vec::with_capacity(target_bytes);
    let mut chunk = [0u8; 3200]; // 100 ms chunks
    let deadline = std::time::Instant::now() + Duration::from_millis(duration_ms + 1_500);
    while buf.len() < target_bytes && std::time::Instant::now() < deadline {
        match stdout.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(target_bytes - buf.len());
                buf.extend_from_slice(&chunk[..take]);
            }
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();

    if buf.len() < FRAME_SAMPLES * 4 {
        return Err(t(
            "Mikrofondan yeterli ses verisi alınamadı. Mikrofon bağlantını kontrol et.",
            "Insufficient audio received from microphone. Please check your input device.",
        )
        .to_string());
    }

    let mut samples = Vec::with_capacity(buf.len() / 2);
    let mut carry = None;
    decode_pcm16le_stream(&buf, &mut carry, &mut samples);
    Ok(samples)
}

struct EphemeralFileGuard(PathBuf);
impl Drop for EphemeralFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn write_ephemeral_wav_0600(path: &Path, sample_rate: u32, samples: &[i16]) -> Result<(), String> {
    let data_bytes = (samples.len() as u32).saturating_mul(2);
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sample_rate.saturating_mul(2);
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|e| format!("ephemeral wav open error: {e}"))?;
    let mut hdr = Vec::with_capacity(44 + data_bytes as usize);
    hdr.extend_from_slice(b"RIFF");
    hdr.extend_from_slice(&riff_size.to_le_bytes());
    hdr.extend_from_slice(b"WAVEfmt ");
    hdr.extend_from_slice(&16u32.to_le_bytes());
    hdr.extend_from_slice(&1u16.to_le_bytes());
    hdr.extend_from_slice(&1u16.to_le_bytes());
    hdr.extend_from_slice(&sample_rate.to_le_bytes());
    hdr.extend_from_slice(&byte_rate.to_le_bytes());
    hdr.extend_from_slice(&2u16.to_le_bytes());
    hdr.extend_from_slice(&16u16.to_le_bytes());
    hdr.extend_from_slice(b"data");
    hdr.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        hdr.extend_from_slice(&s.to_le_bytes());
    }
    f.write_all(&hdr)
        .map_err(|e| format!("ephemeral wav write error: {e}"))?;
    Ok(())
}

/// Transcribes an in-memory 16 kHz PCM clip strictly offline using local `whisper-cli`
/// or `pywhispercpp` fallback. Uses a `0600` O_NOFOLLOW ephemeral file inside
/// `$XDG_RUNTIME_DIR/solar/tmp` that is immediately deleted on drop.
pub fn transcribe_pcm16_local(samples: &[i16], stt_model: &str) -> Result<String, String> {
    let model_path = whisper_model_path(stt_model);
    if !model_path.exists() {
        return Err(format!(
            "{}: {}",
            t("Whisper STT modeli kurulu değil", "Whisper STT model not installed"),
            model_path.display()
        ));
    }

    let tmp_dir = solar_common::get_solar_runtime_dir().join("tmp");
    let _ = fs::create_dir_all(&tmp_dir);
    let _ = fs::set_permissions(&tmp_dir, fs::Permissions::from_mode(0o700));
    let seq = WAKE_SEQ.fetch_add(1, Ordering::Relaxed);
    let wav_path = tmp_dir.join(format!("wake-{}-{}.wav", std::process::id(), seq));
    let _guard = EphemeralFileGuard(wav_path.clone());
    write_ephemeral_wav_0600(&wav_path, WAKE_SAMPLE_RATE, samples)?;

    let lang = if ui_lang().is_tr() { "tr" } else { "en" };
    if let Some(whisper_bin) = whisper_binary_path() {
        let out = Command::new(&whisper_bin)
            .args([
                "-m",
                &model_path.to_string_lossy(),
                "-f",
                &wav_path.to_string_lossy(),
                "-l",
                lang,
                "--no-timestamps",
                "-nt",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .map_err(|e| format!("whisper-cli exec error: {e}"))?;
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('[') && !l.starts_with('('))
                .collect::<Vec<_>>()
                .join(" ");
            return Ok(text.trim().to_string());
        }
    }

    if pywhispercpp_available() {
        let out = Command::new("python3")
            .args([
                "-c",
                "import sys; from pywhispercpp.model import Model; m = Model(sys.argv[1], print_realtime=False, print_progress=False); print(' '.join(s.text.strip() for s in m.transcribe(sys.argv[2], language=sys.argv[3])))",
                &model_path.to_string_lossy(),
                &wav_path.to_string_lossy(),
                lang,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .map_err(|e| format!("pywhispercpp exec error: {e}"))?;
        if out.status.success() {
            return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
        }
    }

    Err(t(
        "Yerel whisper-cli veya pywhispercpp bulunamadı (Sesli Uyandırma için çevrimdışı Whisper gerekir).",
        "Local whisper-cli or pywhispercpp not found (offline Whisper is required for Wake Word).",
    )
    .to_string())
}

/// Runs a single live verification test: checks KVKK local AI consent, records 3.5s from PipeWire,
/// verifies speaker embedding against the enrolled voiceprint (if any), transcribes offline, and
/// checks wake phrase matching.
pub fn run_interactive_wake_test(cfg: &SolarConfig) -> Result<WakeTestOutcome, String> {
    if !cfg.omnibar.allows_local_ai() {
        return Err(t(
            "Sesli uyandırma testi için önce Gizlilik & KVKK bölümünden Yerel Yapay Zeka izni vermelisin.",
            "Enable Local AI consent under Privacy & KVKK before testing voice wake-word.",
        )
        .to_string());
    }
    let samples = record_pipewire_clip_pcm16(3_500)?;
    let emb = extract_speaker_embedding(&samples, WAKE_SAMPLE_RATE).ok_or_else(|| {
        t(
            "Konuşma algılanamadı; biraz daha net ve yüksek sesle tekrar dene.",
            "No clear speech detected; please try again a little louder.",
        )
        .to_string()
    })?;
    let speaker_result = load_voice_profile().map(|prof| {
        verify_speaker(
            &prof,
            &emb,
            cfg.omnibar.effective_wake_word_threshold(),
        )
    });
    let transcript = transcribe_pcm16_local(&samples, &cfg.omnibar.ai_voice_stt_model)
        .unwrap_or_default();
    let wake_match = parse_wake_utterance(&transcript, &cfg.omnibar.wake_word_phrases);
    Ok(WakeTestOutcome {
        transcript,
        speaker_result,
        wake_match,
        voiced_frames: emb.voiced_frames,
    })
}

/// Triggers Blaze Live Companion on a verified wake-word detection, optionally switching
/// persona and forwarding any single-breath continuation command.
fn trigger_live_companion_wake(m: &WakeMatch) {
    info!(
        "Wake-word triggered: phrase='{}' persona={:?} has_tail={}",
        m.matched_phrase,
        m.persona,
        m.tail_command.is_some()
    );

    if let Some(target_name) = m.persona.companion_name() {
        let _ = SolarConfig::update(|c| {
            c.omnibar.companion_name = target_name.to_string();
        });
    }

    let sock = live_socket_path();
    if !check_or_clean_stale_socket(&sock) {
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new(exe)
                .args(["live", "--daemon"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            for _ in 0..30 {
                std::thread::sleep(Duration::from_millis(100));
                if check_or_clean_stale_socket(&sock) {
                    break;
                }
            }
        }
    }

    if check_or_clean_stale_socket(&sock) {
        if let Some(ref tail) = m.tail_command {
            let _ = send_socket_command(
                &sock,
                &serde_json::json!({ "cmd": "send_text", "text": tail }),
                Duration::from_secs(2),
            );
        } else {
            let _ = send_socket_command(
                &sock,
                &serde_json::json!({ "cmd": "bubble_state", "open": true }),
                Duration::from_secs(1),
            );
            let _ = send_socket_command(
                &sock,
                &serde_json::json!({ "cmd": "start_mic" }),
                Duration::from_secs(1),
            );
        }
    }
}

pub fn stop_wake_daemon_sync() {
    let pid_path = wake_pid_path();
    if let Ok(raw) = fs::read_to_string(&pid_path) {
        if let Ok(pid) = raw.trim().parse::<i32>() {
            if pid > 1 && pid != std::process::id() as i32 {
                let cmdline = fs::read_to_string(format!("/proc/{pid}/cmdline"))
                    .unwrap_or_default()
                    .replace('\0', " ");
                if cmdline.contains("solar-shell") && cmdline.contains("wake-listen") {
                    unsafe {
                        libc::kill(pid, libc::SIGTERM);
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
            }
        }
    }
    let _ = fs::remove_file(&pid_path);
}

pub fn ensure_wake_daemon_state(enabled: bool) {
    stop_wake_daemon_sync();
    if !enabled {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Ok(mut child) = Command::new(exe)
            .arg("wake-listen")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }
}

/// Low-CPU background PipeWire wake-word listener (`solar-shell wake-listen`).
/// Strictly refuses to run unless `omnibar.wake_word_enabled == true` and AI consent allows local AI.
pub fn run_wake_daemon() -> Result<(), String> {
    let cfg0 = SolarConfig::load();
    if !cfg0.omnibar.wake_word_enabled {
        info!("Blaze Wake-Word is disabled in config (default OFF); exiting cleanly.");
        return Ok(());
    }
    if !cfg0.omnibar.allows_local_ai() {
        info!("Blaze Wake-Word requires KVKK Local AI consent; exiting cleanly.");
        return Ok(());
    }

    stop_wake_daemon_sync();
    let pid_path = wake_pid_path();
    if let Some(parent) = pid_path.parent() {
        let _ = fs::create_dir_all(parent);
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    let _ = fs::write(&pid_path, format!("{}\n", std::process::id()));

    let stop_flag = AtomicBool::new(false);
    let mut child = spawn_raw_pcm16_capture()?;

    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "capture child missing stdout".to_string())?;

    let mut chunk = [0u8; 3200]; // 100 ms @ 16 kHz s16le
    let mut carry: Option<u8> = None;
    let mut frame: Vec<i16> = Vec::with_capacity(1601);
    let mut active_speech: Vec<i16> = Vec::with_capacity(WAKE_SAMPLE_RATE as usize * 4);
    let mut in_speech = false;
    let mut silence_chunks = 0usize;
    let mut last_trigger = std::time::Instant::now() - Duration::from_secs(10);

    info!("Blaze Wake-Word listener active (100% local PipeWire + speaker verification).");
    while !stop_flag.load(Ordering::Relaxed) {
        let n = match stdout.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };
        decode_pcm16le_stream(&chunk[..n], &mut carry, &mut frame);
        if frame.is_empty() {
            continue;
        }
        let rms = compute_pcm16_rms(&frame);

        if rms >= 0.025 {
            in_speech = true;
            silence_chunks = 0;
            if active_speech.len() < (WAKE_SAMPLE_RATE as usize) * 4 {
                active_speech.extend_from_slice(&frame);
            }
        } else if in_speech {
            silence_chunks += 1;
            active_speech.extend_from_slice(&frame);
            if silence_chunks >= 5 || active_speech.len() >= (WAKE_SAMPLE_RATE as usize) * 4 {
                // Evaluate completed utterance (0.6s .. 4.0s)
                if active_speech.len() >= (WAKE_SAMPLE_RATE as usize * 6) / 10
                    && last_trigger.elapsed() >= Duration::from_secs(3)
                {
                    let cfg = SolarConfig::load();
                    if !cfg.omnibar.wake_word_enabled || !cfg.omnibar.allows_local_ai() {
                        info!("Wake-word or local AI consent disabled live in config; stopping listener.");
                        break;
                    }
                    let mut speaker_ok = true;
                    if cfg.omnibar.wake_word_require_speaker_match {
                        if let Some(profile) = load_voice_profile() {
                            speaker_ok = extract_speaker_embedding(&active_speech, WAKE_SAMPLE_RATE)
                                .map(|emb| {
                                    verify_speaker(
                                        &profile,
                                        &emb,
                                        cfg.omnibar.effective_wake_word_threshold(),
                                    )
                                    .accepted
                                })
                                .unwrap_or(false);
                        } else {
                            // Require enrollment before honoring wake-word triggers
                            speaker_ok = false;
                        }
                    }

                    if speaker_ok {
                        match transcribe_pcm16_local(&active_speech, &cfg.omnibar.ai_voice_stt_model) {
                            Ok(transcript) if !transcript.is_empty() => {
                                if let Some(m) =
                                    parse_wake_utterance(&transcript, &cfg.omnibar.wake_word_phrases)
                                {
                                    last_trigger = std::time::Instant::now();
                                    trigger_live_companion_wake(&m);
                                }
                            }
                            Ok(_) => {}
                            Err(e) => warn!("Wake-word local STT error: {}", e),
                        }
                    }
                }
                active_speech.clear();
                in_speech = false;
                silence_chunks = 0;
            }
        }
    }

    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_file(&pid_path);
    Ok(())
}

pub fn print_wake_status() {
    let cfg = SolarConfig::load();
    let prof = load_voice_profile();
    let out = serde_json::json!({
        "enabled": cfg.omnibar.wake_word_enabled,
        "enrolled": prof.is_some(),
        "require_speaker_match": cfg.omnibar.wake_word_require_speaker_match,
        "speaker_threshold": cfg.omnibar.effective_wake_word_threshold(),
        "phrases": cfg.omnibar.wake_word_phrases,
        "profile_path": voice_profile_path().to_string_lossy(),
        "sample_count": prof.as_ref().map(|p| p.sample_count).unwrap_or(0),
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;
    use solar_common::OmnibarConfig;

    fn synth_voice(f0: f32, formants: &[(f32, f32)], dur_ms: u32, phase_offset: f32) -> Vec<i16> {
        let n = (WAKE_SAMPLE_RATE as usize) * (dur_ms as usize) / 1000;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let t = (i as f32) / (WAKE_SAMPLE_RATE as f32);
            // Slight natural syllable envelope
            let env = 0.65 + 0.35 * (2.0 * PI * 3.5 * t + phase_offset).sin().abs();
            let mut s = 0.40 * (2.0 * PI * f0 * t + phase_offset).sin();
            for &(freq, amp) in formants {
                s += amp * (2.0 * PI * freq * t + phase_offset * 0.5).sin();
            }
            out.push((s * env * 9000.0).clamp(-32000.0, 32000.0) as i16);
        }
        out
    }

    #[test]
    fn wake_word_defaults_strictly_off() {
        let cfg = OmnibarConfig::default();
        assert!(!cfg.wake_word_enabled);
        assert!(!cfg.wake_word_enrolled);
        assert!(cfg.wake_word_require_speaker_match);
        assert!(cfg.wake_word_phrases.iter().any(|p| p.contains("stolas")));
        assert!(cfg.wake_word_phrases.iter().any(|p| p.contains("persephone")));
        assert!(cfg.wake_word_phrases.iter().any(|p| p.contains("köz")));
    }

    #[test]
    fn speaker_enrollment_accepts_owner_rejects_impostor_and_persists_0600_without_pcm() {
        // Synthetic Speaker A: deeper baritone pitch (115 Hz) + low-mid formants
        let owner_samples: Vec<SpeakerEmbedding> = (0..4)
            .map(|k| {
                let pcm = synth_voice(
                    115.0 + (k as f32) * 3.0,
                    &[(350.0, 0.45), (820.0, 0.35), (1400.0, 0.22)],
                    900,
                    k as f32 * 0.4,
                );
                extract_speaker_embedding(&pcm, WAKE_SAMPLE_RATE).expect("owner embedding")
            })
            .collect();

        let profile = build_voice_profile(&owner_samples).expect("profile built");
        assert_eq!(profile.sample_count, 4);
        assert!(profile.mean_intra_similarity > 0.90);

        // Save atomically with 0600 permissions and verify zero raw audio is stored
        let tmp = std::env::temp_dir().join(format!(
            "blaze-voice-profile-test-{}.json",
            std::process::id()
        ));
        let _ = fs::remove_file(&tmp);
        save_voice_profile_at(&tmp, &profile).expect("save profile");
        let mode = fs::metadata(&tmp).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "voice_profile.json must be strictly 0600");
        let raw_json = fs::read_to_string(&tmp).unwrap();
        assert!(
            raw_json.len() < 2048,
            "profile JSON must store only compact numeric centroid, never raw PCM"
        );
        let reloaded = load_voice_profile_at(&tmp).expect("reload profile");
        let _ = fs::remove_file(&tmp);

        // New utterance from Owner A passes
        let owner_test = synth_voice(
            118.0,
            &[(360.0, 0.44), (830.0, 0.34), (1420.0, 0.20)],
            850,
            1.7,
        );
        let owner_emb = extract_speaker_embedding(&owner_test, WAKE_SAMPLE_RATE).unwrap();
        let owner_verdict = verify_speaker(&reloaded, &owner_emb, 0.78);
        assert!(
            owner_verdict.accepted,
            "Owner voice should pass verification (sim={:.3})",
            owner_verdict.similarity
        );

        // Impostor B: high soprano pitch (275 Hz) + bright high formants
        let impostor_test = synth_voice(
            275.0,
            &[(1100.0, 0.45), (2900.0, 0.42), (4400.0, 0.35), (5400.0, 0.28)],
            850,
            0.2,
        );
        let impostor_emb = extract_speaker_embedding(&impostor_test, WAKE_SAMPLE_RATE).unwrap();
        let impostor_verdict = verify_speaker(&reloaded, &impostor_emb, 0.78);
        assert!(
            !impostor_verdict.accepted,
            "Different speaker must be rejected (sim={:.3})",
            impostor_verdict.similarity
        );
    }

    #[test]
    fn parses_wake_phrases_turkish_variants_and_single_breath_tail_commands() {
        let phrases = solar_common::default_wake_word_phrases();

        let m1 = parse_wake_utterance("Hey Stolas, hava durumu nedir?", &phrases).unwrap();
        assert_eq!(m1.persona, WakePersona::Stolas);
        assert_eq!(m1.tail_command.as_deref(), Some("hava durumu nedir?"));

        let m2 = parse_wake_utterance("Selam Persephone! FireHub'ı açar mısın?", &phrases).unwrap();
        assert_eq!(m2.persona, WakePersona::Persephone);
        assert_eq!(m2.tail_command.as_deref(), Some("FireHub'ı açar mısın?"));

        let m3 = parse_wake_utterance("Hey Köz sistem sıcaklığı kaç derece?", &phrases).unwrap();
        assert_eq!(m3.persona, WakePersona::Koz);
        assert_eq!(
            m3.tail_command.as_deref(),
            Some("sistem sıcaklığı kaç derece?")
        );

        // Phonetic Whisper variants
        let m4 = parse_wake_utterance("Selam Persefon!", &phrases).unwrap();
        assert_eq!(m4.persona, WakePersona::Persephone);
        assert_eq!(m4.tail_command, None);

        let m5 = parse_wake_utterance("Hey Koz", &phrases).unwrap();
        assert_eq!(m5.persona, WakePersona::Koz);
        assert_eq!(m5.tail_command, None);

        // Regular conversation must NOT misfire
        assert_eq!(
            parse_wake_utterance("Bugün hava gerçekten çok güzel görünüyor", &phrases),
            None
        );

        // Odd-byte PCM stream chunk boundaries must carry trailing byte cleanly
        let raw = [0x01u8, 0x02, 0x03, 0x04, 0x05, 0x06];
        let mut carry = None;
        let mut out = Vec::new();
        decode_pcm16le_stream(&raw[..3], &mut carry, &mut out);
        assert_eq!(out, vec![i16::from_le_bytes([0x01, 0x02])]);
        assert_eq!(carry, Some(0x03));
        decode_pcm16le_stream(&raw[3..], &mut carry, &mut out);
        assert_eq!(
            out,
            vec![
                i16::from_le_bytes([0x03, 0x04]),
                i16::from_le_bytes([0x05, 0x06])
            ]
        );
        assert_eq!(carry, None);
    }
}
