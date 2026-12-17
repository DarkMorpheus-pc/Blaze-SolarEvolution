// ==============================================================================
// Blaze AI Studio — Perchance-Style Art-Director Image Generator
// - Turns short Turkish or English user prompts (e.g. "yağmurlu gecede siberpunk kedi")
//   into detailed studio diffusion prompts via automatic Art-Director expansion +
//   6 Style Presets (Cinematic, Anime, 3D Render, Photo, Cyberpunk, Pixel Art) +
//   curated hidden Negative Prompts — while locking 100% of the user's subject!
// - Hybrid 3-Tier Backend:
//   1. Local offline diffusion auto-detection (127.0.0.1:7860 Forge/A1111 or :8080)
//   2. Configured Cloud Image API (OpenAI / OpenAI-compatible / Gemini Imagen)
//   3. Zero-setup free instant FLUX/Turbo synthesis (works out of the box with no key)
// ==============================================================================

use crate::blazeai::{
    execute_single_model_call, probe_ollama_models, url_encode_query, BlazeAiSecrets, ChatMessage,
    ChatRole, LocalMemoryStore,
};
use crate::brain_store::normalize_turkish;
use serde::{Deserialize, Serialize};
use solar_common::{
    t, BlazeAiProvider, ImageBackendPref, ImageStylePreset, OmnibarConfig,
};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GeneratedImageItem {
    pub file_path: String,
    pub original_prompt: String,
    pub enhanced_prompt: String,
    pub negative_prompt: String,
    pub style_label: String,
    pub backend_used: String,
    pub seed: u64,
}

pub const DEFAULT_NEGATIVE_PROMPT: &str = "blurry, low quality, worst quality, out of focus, deformed hands, extra fingers, mutated limbs, bad anatomy, watermark, signature, text overlay, logo, jpeg artifacts, cropped, oversaturated";

/// Positive style modifiers inspired by Perchance style LoRAs / presets.
pub fn style_positive_modifiers(style: ImageStylePreset) -> &'static str {
    match style {
        ImageStylePreset::Cinematic => {
            "cinematic film still, shot on 35mm anamorphic lens, dramatic volumetric lighting, rich color grading, atmospheric depth, fine film grain, 8k ultra detailed, sharp focus"
        }
        ImageStylePreset::Anime => {
            "masterpiece anime key visual, studio quality cel shading, expressive crisp linework, vibrant atmospheric lighting, luminous sky and reflections, Makoto Shinkai and ufotable aesthetic, ultra detailed"
        }
        ImageStylePreset::Render3D => {
            "Unreal Engine 5 and Octane 3D render, physically based materials, global illumination, subsurface scattering, studio rim lighting, raytraced reflections, 8k micro-detail, sharp focus"
        }
        ImageStylePreset::Photorealistic => {
            "RAW DSLR photograph, 85mm f/1.8 prime lens, authentic natural lighting, realistic surface micro-textures, crisp depth of field, high dynamic range, editorial photography"
        }
        ImageStylePreset::Cyberpunk => {
            "futuristic cyberpunk aesthetic, wet neon-lit streets, glowing holographic reflections in puddles, volumetric night fog, high contrast cyan and magenta rim lighting, ultra detailed, 8k"
        }
        ImageStylePreset::PixelArt => {
            "masterpiece 32-bit HD-2D pixel art, crisp pixel grid, rich atmospheric lighting, hand-crafted dithering, vibrant cohesive color palette, clean sharp edges"
        }
    }
}

/// Parses `/gorsel <prompt>`, `/imagine <prompt>`, `/resim <prompt>`, or `/draw <prompt>`.
pub fn parse_image_slash_command(prompt: &str) -> Option<String> {
    let trimmed = prompt.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    let (head, rest) = match trimmed.split_once(char::is_whitespace) {
        Some((h, r)) => (h.trim(), r.trim()),
        None => (trimmed, ""),
    };
    match normalize_turkish(head).as_str() {
        "/gorsel" | "/imagine" | "/resim" | "/draw" | "/ciz" => Some(rest.to_string()),
        _ => None,
    }
}

/// Detects natural Turkish or English requests to generate/draw an AI image (while carefully
/// ignoring screenshot capture requests like "ekran görüntüsü al").
pub fn wants_image_generation(prompt: &str) -> bool {
    if parse_image_slash_command(prompt).is_some() {
        return true;
    }
    let norm = normalize_turkish(prompt);
    if norm.contains("ekran goruntusu") || norm.contains("screenshot") || norm.contains("grim") {
        return false;
    }
    const IMG_VERBS: &[&str] = &[
        "gorsel olustur",
        "gorseli olustur",
        "gorsel uret",
        "gorseli uret",
        "resim olustur",
        "resmi olustur",
        "resim ciz",
        "resmini ciz",
        "gorsel ciz",
        "illustrasyon yap",
        "generate an image",
        "generate image",
        "create an image",
        "draw a picture",
        "draw an image",
    ];
    IMG_VERBS.iter().any(|v| norm.contains(v))
}

/// Strips conversational wrapper verbs ("bana ... görseli oluştur") while preserving 100% of
/// the actual visual subject description.
pub fn clean_visual_subject(raw: &str) -> String {
    if let Some(slash_body) = parse_image_slash_command(raw) {
        if !slash_body.is_empty() {
            return slash_body;
        }
    }
    let mut s = raw.trim().to_string();
    for suffix in [
        "görseli oluştururmusun",
        "görseli oluşturur musun",
        "görseli oluştur",
        "görsel oluştur",
        "görseli üret",
        "görsel üret",
        "resmini çiz",
        "resmi çiz",
        "resim çiz",
        "resim oluştur",
    ] {
        if let Some(idx) = s.to_lowercase().rfind(suffix) {
            if idx > 3 {
                s = s[..idx].trim().to_string();
                break;
            }
        }
    }
    for prefix in [
        "bana ",
        "lütfen ",
        "şimdi ",
        "generate an image of ",
        "create an image of ",
        "draw an image of ",
        "draw ",
    ] {
        if s.to_lowercase().starts_with(prefix) && s.len() > prefix.len() + 3 {
            s = s[prefix.len()..].trim().to_string();
        }
    }
    s.trim_matches(|c: char| matches!(c, '"' | '\'' | '.' | '?' | '!')).trim().to_string()
}

/// Deterministic offline fallback expander so Turkish short prompts still map cleanly to rich
/// English diffusion keywords even when no LLM key or Ollama model is running.
pub fn expand_visual_prompt_offline(subject: &str, style: ImageStylePreset) -> String {
    let mut translated = subject.to_lowercase();
    const LEXICON: &[(&str, &str)] = &[
        ("yağmurlu", "rainy wet"),
        ("yagmurlu", "rainy wet"),
        ("gecede", "at night"),
        ("gece", "night"),
        ("siberpunk", "cyberpunk"),
        ("kedi", "cat"),
        ("köpek", "dog"),
        ("kopek", "dog"),
        ("kurt", "wolf"),
        ("ejderha", "dragon"),
        ("şövalye", "armored knight"),
        ("sovalye", "armored knight"),
        ("uzay", "deep cosmos space"),
        ("astronot", "astronaut"),
        ("orman", "ancient misty forest"),
        ("dağ", "majestic mountain peak"),
        ("dag", "majestic mountain peak"),
        ("deniz", "ocean waves"),
        ("gün batımı", "golden hour sunset"),
        ("gun batimi", "golden hour sunset"),
        ("şehir", "detailed cityscape"),
        ("sehir", "detailed cityscape"),
        ("sokak", "street"),
        ("araba", "sports car"),
        ("robot", "futuristic mecha robot"),
        ("portre", "expressive portrait"),
        ("kale", "medieval castle"),
    ];
    for (tr_w, en_w) in LEXICON {
        if translated.contains(tr_w) {
            translated = translated.replace(tr_w, en_w);
        }
    }
    format!(
        "{}, {}, intricate composition, balanced framing, masterpiece",
        translated.trim(),
        style_positive_modifiers(style)
    )
}

/// Perchance-style Art-Director prompt expansion: uses the active LLM (if reachable) to expand
/// a short prompt into vivid diffusion descriptors while strictly locking every subject/detail
/// from the user's original prompt, then layers the chosen `ImageStylePreset`.
pub fn expand_image_prompt_art_director(
    cfg: &OmnibarConfig,
    secrets: &BlazeAiSecrets,
    raw_user_prompt: &str,
    style: ImageStylePreset,
) -> (String, String) {
    let clean_subj = clean_visual_subject(raw_user_prompt);
    let base_subject = if clean_subj.is_empty() {
        raw_user_prompt.trim().to_string()
    } else {
        clean_subj
    };

    let can_call_llm = crate::ai_privacy::ensure_ai_request_allowed(cfg).is_ok()
        && if cfg.ai_provider == BlazeAiProvider::Ollama {
            probe_ollama_models(&cfg.effective_ai_base_url()).is_ok()
        } else {
            secrets.has_key_for(cfg.ai_provider)
        };

    if can_call_llm {
        let mut art_cfg = cfg.clone();
        art_cfg.ai_thinking_mode = false;
        let sys = "You are an expert diffusion Art Director. Rewrite the user's short visual description into a vivid, faithful English image generation prompt (35-60 words). \
CRITICAL RULE: Preserve 100% of the user's exact subjects, objects, colors, actions, and mood—never change or omit what they asked for. Add lighting, environment texture, composition, and camera detail. Output ONLY the raw English prompt text, no quotes, no markdown, no explanation.";
        let hist = vec![ChatMessage {
            role: ChatRole::User,
            content: format!("User visual prompt: {}\nTarget style: {}", base_subject, style.label()),
            timestamp: String::new(),
            speaker_name: "User".to_string(),
            character_id: None,
            model_tag: String::new(),
            suggested_actions: Vec::new(),
            thinking_text: String::new(),
            file_proposals: Vec::new(),
            web_links: Vec::new(),
            command_proposals: Vec::new(),
            tool_steps: Vec::new(),
            plan_cards: Vec::new(),
            subagent_steps: Vec::new(),
            generated_images: Vec::new(),
            attached_image_count: 0,
            changed_files: Vec::new(),
            grill_cards: Vec::new(),
            character_learnings: Vec::new(),
            duration_secs: 0,
            cyber_findings: Vec::new(),
            cyber_audit_summary: String::new(),
            cyber_evidence_count: 0,
        }];
        if let Ok((expanded, _)) = execute_single_model_call(&art_cfg, secrets, sys, &hist, &[], &[]) {
            let one_line = expanded
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
                .trim_matches('"')
                .trim()
                .to_string();
            if one_line.len() >= 12 {
                let full = format!("{}, {}", one_line, style_positive_modifiers(style));
                return (full, DEFAULT_NEGATIVE_PROMPT.to_string());
            }
        }
    }

    (
        expand_visual_prompt_offline(&base_subject, style),
        DEFAULT_NEGATIVE_PROMPT.to_string(),
    )
}

fn detect_image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 16 {
        return None;
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

pub fn generated_images_dir() -> PathBuf {
    let dir = LocalMemoryStore::default_data_dir().join("generated_images");
    let _ = fs::create_dir_all(&dir);
    let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    dir
}

fn save_generated_image_bytes(bytes: &[u8], seed: u64) -> Result<PathBuf, String> {
    let ext = detect_image_extension(bytes).ok_or_else(|| {
        t(
            "Görsel servisi geçerli bir PNG/JPEG/WebP döndürmedi",
            "Image service did not return a valid PNG/JPEG/WebP image",
        )
        .to_string()
    })?;
    let dir = generated_images_dir();
    let ts = chrono::Local::now().timestamp_millis();
    let out_path = dir.join(format!("blaze-art-{}-{}.{}", ts, seed % 100_000, ext));
    let mut f = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&out_path)
        .map_err(|e| format!("{}: {}", t("Görsel kaydedilemedi", "Could not save image"), e))?;
    f.write_all(bytes)
        .map_err(|e| format!("{}: {}", t("Görsel yazılamadı", "Could not write image"), e))?;
    Ok(out_path)
}

fn decode_base64_simple(b64: &str) -> Option<Vec<u8>> {
    // Use coreutils `base64 -d` or pure Rust table decode (zero extra crate needed!)
    const LUT: [u8; 256] = {
        let mut t = [255u8; 256];
        let mut i = 0u8;
        while i < 26 {
            t[(b'A' + i) as usize] = i;
            t[(b'a' + i) as usize] = i + 26;
            i += 1;
        }
        let mut d = 0u8;
        while d < 10 {
            t[(b'0' + d) as usize] = d + 52;
            d += 1;
        }
        t[b'+' as usize] = 62;
        t[b'/' as usize] = 63;
        t[b'-' as usize] = 62;
        t[b'_' as usize] = 63;
        t
    };
    let mut out = Vec::with_capacity(b64.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for &b in b64.as_bytes() {
        if b == b'=' || b.is_ascii_whitespace() {
            continue;
        }
        let val = LUT[b as usize];
        if val == 255 {
            return None;
        }
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

/// Attempts local offline Stable Diffusion (Automatic1111 / Forge `127.0.0.1:7860` or
/// `sd-server` / LocalAI `127.0.0.1:8080`).
fn try_local_diffusion_server(
    enhanced_prompt: &str,
    negative_prompt: &str,
    seed: u64,
) -> Option<(Vec<u8>, String)> {
    // 1. Automatic1111 / Forge WebUI API (`127.0.0.1:7860/sdapi/v1/txt2img`)
    let a1111_payload = serde_json::json!({
        "prompt": enhanced_prompt,
        "negative_prompt": negative_prompt,
        "steps": 20,
        "width": 768,
        "height": 768,
        "cfg_scale": 6.5,
        "seed": seed
    })
    .to_string();
    if let Ok(out) = Command::new("/usr/bin/curl")
        .args([
            "-fsS",
            "--connect-timeout",
            "1",
            "--max-time",
            "90",
            "-X",
            "POST",
            "-H",
            "Content-Type: application/json",
            "-d",
            &a1111_payload,
            "http://127.0.0.1:7860/sdapi/v1/txt2img",
        ])
        .output()
    {
        if out.status.success() {
            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                if let Some(b64) = val
                    .get("images")
                    .and_then(|arr| arr.as_array())
                    .and_then(|arr| arr.first())
                    .and_then(|v| v.as_str())
                {
                    let raw_b64 = b64.split(',').next_back().unwrap_or(b64);
                    if let Some(bytes) = decode_base64_simple(raw_b64) {
                        if detect_image_extension(&bytes).is_some() {
                            return Some((bytes, "Local SD WebUI (127.0.0.1:7860)".to_string()));
                        }
                    }
                }
            }
        }
    }

    // 2. LocalAI / stable-diffusion.cpp server (`127.0.0.1:8080/v1/images/generations`)
    let oai_local = serde_json::json!({
        "prompt": enhanced_prompt,
        "size": "1024x1024",
        "response_format": "b64_json"
    })
    .to_string();
    if let Ok(out) = Command::new("/usr/bin/curl")
        .args([
            "-fsS",
            "--connect-timeout",
            "1",
            "--max-time",
            "90",
            "-X",
            "POST",
            "-H",
            "Content-Type: application/json",
            "-d",
            &oai_local,
            "http://127.0.0.1:8080/v1/images/generations",
        ])
        .output()
    {
        if out.status.success() {
            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                if let Some(b64) = val["data"][0]["b64_json"].as_str() {
                    if let Some(bytes) = decode_base64_simple(b64) {
                        if detect_image_extension(&bytes).is_some() {
                            return Some((bytes, "Local sd-server (127.0.0.1:8080)".to_string()));
                        }
                    }
                }
            }
        }
    }
    None
}

/// Attempts cloud API image generation via configured OpenAI or Gemini API key (passing headers via stdin).
fn try_cloud_api_image(
    cfg: &OmnibarConfig,
    secrets: &BlazeAiSecrets,
    enhanced_prompt: &str,
) -> Option<(Vec<u8>, String)> {
    // OpenAI DALL-E 3 (`b64_json`)
    let oai_key = secrets.key_for(BlazeAiProvider::OpenAi);
    if !oai_key.trim().is_empty() {
        let payload = serde_json::json!({
            "model": "dall-e-3",
            "prompt": enhanced_prompt,
            "n": 1,
            "size": "1024x1024",
            "response_format": "b64_json"
        })
        .to_string();
        let curl_cfg = format!(
            "url = \"https://api.openai.com/v1/images/generations\"\nheader = \"Content-Type: application/json\"\nheader = \"Authorization: Bearer {}\"\n",
            oai_key.trim().replace('"', "")
        );
        if let Ok(mut child) = Command::new("/usr/bin/curl")
            .args(["-fsS", "--connect-timeout", "8", "--max-time", "45", "-X", "POST", "-d", &payload, "-K", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(curl_cfg.as_bytes());
            }
            if let Ok(out) = child.wait_with_output() {
                if out.status.success() {
                    if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                        if let Some(b64) = val["data"][0]["b64_json"].as_str() {
                            if let Some(bytes) = decode_base64_simple(b64) {
                                if detect_image_extension(&bytes).is_some() {
                                    return Some((bytes, "OpenAI DALL-E 3".to_string()));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Google Gemini Imagen 3 (`imagen-3.0-generate-002:predict`)
    let gem_key = secrets.key_for(BlazeAiProvider::Gemini);
    if !gem_key.trim().is_empty() && cfg.ai_image_backend == ImageBackendPref::CloudApi {
        let payload = serde_json::json!({
            "instances": [{ "prompt": enhanced_prompt }],
            "parameters": { "sampleCount": 1 }
        })
        .to_string();
        let curl_cfg = format!(
            "url = \"https://generativelanguage.googleapis.com/v1beta/models/imagen-3.0-generate-002:predict\"\nheader = \"Content-Type: application/json\"\nheader = \"x-goog-api-key: {}\"\n",
            gem_key.trim().replace('"', "")
        );
        if let Ok(mut child) = Command::new("/usr/bin/curl")
            .args(["-fsS", "--connect-timeout", "8", "--max-time", "45", "-X", "POST", "-d", &payload, "-K", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(curl_cfg.as_bytes());
            }
            if let Ok(out) = child.wait_with_output() {
                if out.status.success() {
                    if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                        if let Some(b64) = val["predictions"][0]["bytesBase64Encoded"].as_str() {
                            if let Some(bytes) = decode_base64_simple(b64) {
                                if detect_image_extension(&bytes).is_some() {
                                    return Some((bytes, "Google Imagen 3".to_string()));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// Free zero-key FLUX / SDXL-Turbo synthesis endpoint (Perchance-style instant accessibility).
fn try_free_flux_synthesis(enhanced_prompt: &str, negative_prompt: &str, seed: u64) -> Result<(Vec<u8>, String), String> {
    let encoded_p = url_encode_query(enhanced_prompt);
    let encoded_neg = url_encode_query(negative_prompt);
    for (model_id, label) in [("flux", "FLUX Schnell (Free)"), ("turbo", "SDXL-Turbo (Free)")] {
        let url = format!(
            "https://image.pollinations.ai/prompt/{}?width=1024&height=1024&seed={}&nologo=true&enhance=false&model={}&negative_prompt={}",
            encoded_p, seed, model_id, encoded_neg
        );
        if let Ok(out) = Command::new("/usr/bin/curl")
            .args([
                "-fsSL",
                "--connect-timeout",
                "8",
                "--max-time",
                "45",
                "-A",
                "BlazeOS-AI-Studio/5.05",
                &url,
            ])
            .output()
        {
            if out.status.success() && detect_image_extension(&out.stdout).is_some() {
                return Ok((out.stdout, label.to_string()));
            }
        }
    }
    Err(t(
        "Görsel oluşturma servisine ulaşılamadı (ağ bağlantısını veya yerel difüzyon sunucusunu kontrol edin)",
        "Could not reach image generation service (check network connection or local diffusion server)",
    )
    .to_string())
}

/// End-to-end Perchance-style image generation pipeline:
/// 1. Expands short user prompt via Art-Director + `ImageStylePreset` + Negative Prompt
/// 2. Dispatches across Hybrid backends (Local Diffusion -> Cloud API -> Free FLUX/Turbo)
/// 3. Validates image header & writes `0600` file into `~/.local/share/solarui/blazeai/generated_images/`
pub fn generate_studio_image(
    cfg: &OmnibarConfig,
    secrets: &BlazeAiSecrets,
    raw_user_prompt: &str,
    style: ImageStylePreset,
    seed_override: Option<u64>,
) -> Result<GeneratedImageItem, String> {
    crate::ai_privacy::ensure_ai_request_allowed(cfg)?;
    let subject = clean_visual_subject(raw_user_prompt);
    if subject.is_empty() {
        return Err(t(
            "Lütfen oluşturmak istediğiniz görseli kısaca tarif edin (ör. /gorsel yağmurlu gecede siberpunk kedi)",
            "Please describe the image you want to create (e.g. /imagine cyberpunk cat on a rainy night)",
        )
        .to_string());
    }

    let seed = seed_override.unwrap_or_else(|| {
        let ns = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u64 ^ d.as_secs())
            .unwrap_or(42);
        (ns % 999_999_937).max(1)
    });

    let (enhanced_prompt, negative_prompt) =
        expand_image_prompt_art_director(cfg, secrets, &subject, style);

    let (bytes, backend_used) = match cfg.ai_image_backend {
        ImageBackendPref::LocalDiffusion => try_local_diffusion_server(&enhanced_prompt, &negative_prompt, seed)
            .ok_or_else(|| {
                t(
                    "Yerel difüzyon sunucusu (127.0.0.1:7860 veya :8080) bulunamadı",
                    "Local diffusion server (127.0.0.1:7860 or :8080) is not running",
                )
                .to_string()
            })?,
        ImageBackendPref::CloudApi => {
            crate::ai_privacy::ensure_cloud_feature_allowed(
                cfg,
                "Bulut görsel üretimi",
                "Cloud image generation",
            )?;
            try_cloud_api_image(cfg, secrets, &enhanced_prompt)
                .or_else(|| try_free_flux_synthesis(&enhanced_prompt, &negative_prompt, seed).ok())
                .ok_or_else(|| {
                    t(
                        "Kayıtlı bulut görsel API anahtarı bulunamadı veya yanıt vermedi",
                        "Configured cloud image API key was not found or did not respond",
                    )
                    .to_string()
                })?
        }
        ImageBackendPref::FreeFlux => {
            crate::ai_privacy::ensure_cloud_feature_allowed(
                cfg,
                "Çevrimiçi FLUX görsel üretimi",
                "Online FLUX image generation",
            )?;
            try_free_flux_synthesis(&enhanced_prompt, &negative_prompt, seed)?
        }
        ImageBackendPref::AutoHybrid => {
            if let Some(local_hit) = try_local_diffusion_server(&enhanced_prompt, &negative_prompt, seed) {
                local_hit
            } else if !cfg.allows_cloud_ai() {
                return Err(t(
                    "Yalnızca Yerel gizlilik modu etkin: yerel difüzyon sunucusu (127.0.0.1:7860/:8080) bulunamadı ve çevrimiçi bulut/FLUX görsel üretimi engellendi.",
                    "Local-Only privacy mode is active: no local diffusion server (127.0.0.1:7860/:8080) was found and cloud/FLUX image synthesis is blocked.",
                )
                .to_string());
            } else if let Ok(free_hit) = try_free_flux_synthesis(&enhanced_prompt, &negative_prompt, seed) {
                free_hit
            } else if let Some(cloud_hit) = try_cloud_api_image(cfg, secrets, &enhanced_prompt) {
                cloud_hit
            } else {
                return Err(t(
                    "Görsel üretilemedi: ne yerel difüzyon ne de çevrimiçi FLUX servisine erişilebildi",
                    "Could not generate image: neither local diffusion nor online FLUX service was reachable",
                )
                .to_string());
            }
        }
    };

    let saved_path = save_generated_image_bytes(&bytes, seed)?;
    Ok(GeneratedImageItem {
        file_path: saved_path.to_string_lossy().to_string(),
        original_prompt: subject,
        enhanced_prompt,
        negative_prompt,
        style_label: style.label().to_string(),
        backend_used,
        seed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_image_commands_cleans_turkish_subject_and_expands_offline_styles() {
        assert_eq!(
            parse_image_slash_command("/gorsel yağmurlu gecede siberpunk kedi"),
            Some("yağmurlu gecede siberpunk kedi".to_string())
        );
        assert_eq!(
            parse_image_slash_command("/imagine neon samurai"),
            Some("neon samurai".to_string())
        );
        assert!(wants_image_generation("bana yağmurlu gecede siberpunk kedi görseli oluştur"));
        assert!(!wants_image_generation("ekran görüntüsü alıp hataya bak"));

        let cleaned = clean_visual_subject("bana yağmurlu gecede siberpunk kedi görseli oluştur");
        assert_eq!(cleaned, "yağmurlu gecede siberpunk kedi");

        let expanded = expand_visual_prompt_offline(&cleaned, ImageStylePreset::Cyberpunk);
        assert!(expanded.contains("rainy wet"));
        assert!(expanded.contains("cyberpunk"));
        assert!(expanded.contains("cat"));
        assert!(expanded.contains("neon-lit"));

        // Verify base64 + PNG magic detection
        let png_hdr_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJ";
        let decoded = decode_base64_simple(png_hdr_b64).unwrap();
        assert_eq!(detect_image_extension(&decoded), Some("png"));
    }

    #[test]
    fn generate_studio_image_enforces_kvkk_consent_and_blocks_cloud_fallback_in_local_only() {
        let mut cfg = OmnibarConfig::default();
        let secrets = BlazeAiSecrets::default();
        let err_missing = generate_studio_image(
            &cfg,
            &secrets,
            "siberpunk kedi",
            ImageStylePreset::Cyberpunk,
            Some(7),
        )
        .unwrap_err();
        assert!(
            err_missing.contains("KVKK") || err_missing.contains("consent") || err_missing.contains("gizlilik"),
            "Expected consent error, got: {}",
            err_missing
        );

        cfg.grant_ai_privacy_consent(
            solar_common::AiPrivacyConsentScope::LocalOnly,
            "2026-12-05T17:30:00Z",
        );
        cfg.ai_image_backend = ImageBackendPref::FreeFlux;
        let err_flux = generate_studio_image(
            &cfg,
            &secrets,
            "siberpunk kedi",
            ImageStylePreset::Cyberpunk,
            Some(7),
        )
        .unwrap_err();
        assert!(
            err_flux.contains("Yerel") || err_flux.contains("Local-Only"),
            "Expected LocalOnly block for FreeFlux, got: {}",
            err_flux
        );

        cfg.ai_image_backend = ImageBackendPref::CloudApi;
        let err_cloud = generate_studio_image(
            &cfg,
            &secrets,
            "siberpunk kedi",
            ImageStylePreset::Cyberpunk,
            Some(7),
        )
        .unwrap_err();
        assert!(
            err_cloud.contains("Yerel") || err_cloud.contains("Local-Only"),
            "Expected LocalOnly block for CloudApi, got: {}",
            err_cloud
        );
    }
}
