// ==============================================================================
// BlazeAI Clipboard Image Paste (Ctrl+V) & Multi-Attachment Media Pipeline
// - Captures clipboard screenshots via GTK4 `gdk::Clipboard` texture or `wl-paste` fallback
// - Supports up to 4 concurrent images + local image/code file attachments per message
// - Downscales images cleanly to <= 1600px JPEG for lightweight multimodal API calls
// ==============================================================================

use crate::voice_pipeline::{base64_encode, VisionAttachment};
use gdk_pixbuf::prelude::*;
use gdk_pixbuf::Pixbuf;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

pub const MAX_ATTACHED_IMAGES: usize = 4;
pub const MAX_RAW_IMAGE_BYTES: usize = 12 * 1024 * 1024;
pub const MAX_ATTACHED_TEXT_BYTES: usize = 48 * 1024;

#[derive(Debug, Clone)]
pub struct StagedImage {
    pub label: String,
    pub attachment: VisionAttachment,
    pub jpeg_bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct StagedTextFile {
    pub display_name: String,
    pub content: String,
}

/// Converts raw PNG/JPEG/WebP image bytes into a resized (<=1600px wide) JPEG `StagedImage`.
pub fn stage_image_from_bytes(bytes: &[u8], label: &str) -> Result<StagedImage, String> {
    if bytes.is_empty() {
        return Err("Boş görsel verisi".to_string());
    }
    if bytes.len() > MAX_RAW_IMAGE_BYTES {
        return Err("Görsel 12 MB boyut sınırını aşıyor".to_string());
    }
    let loader = gdk_pixbuf::PixbufLoader::new();
    loader
        .write(bytes)
        .map_err(|e| format!("Görsel okunamadı: {}", e))?;
    loader
        .close()
        .map_err(|e| format!("Görsel çözümlenemedi: {}", e))?;
    let mut pixbuf = loader
        .pixbuf()
        .ok_or_else(|| "Geçersiz görsel formatı".to_string())?;

    let (w, h) = (pixbuf.width(), pixbuf.height());
    if w > 1600 || h > 1600 {
        let scale = (1600.0 / (w.max(h) as f64)).min(1.0);
        let nw = ((w as f64 * scale).round() as i32).max(1);
        let nh = ((h as f64 * scale).round() as i32).max(1);
        if let Some(scaled) = pixbuf.scale_simple(nw, nh, gdk_pixbuf::InterpType::Bilinear) {
            pixbuf = scaled;
        }
    }

    let final_w = pixbuf.width();
    let final_h = pixbuf.height();
    let jpeg_bytes = pixbuf
        .save_to_bufferv("jpeg", &[("quality", "84")])
        .map_err(|e| format!("JPEG kodlama hatası: {}", e))?;

    Ok(StagedImage {
        label: label.to_string(),
        attachment: VisionAttachment {
            mime_type: "image/jpeg".to_string(),
            base64_data: base64_encode(&jpeg_bytes),
            width: final_w,
            height: final_h,
        },
        jpeg_bytes,
    })
}

/// Reads an image from a local path (`.png`, `.jpg`, `.jpeg`, `.webp`, `.bmp`).
pub fn stage_image_from_file(path: &Path) -> Result<StagedImage, String> {
    let bytes = fs::read(path).map_err(|e| format!("Görsel dosyası okunamadı: {}", e))?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("görsel");
    stage_image_from_bytes(&bytes, name)
}

/// Reads an image directly from the Wayland clipboard via `/usr/bin/wl-paste` (fallback when
/// GTK4 clipboard texture isn't available synchronously, e.g. grim/slurp screenshots).
pub fn read_wayland_clipboard_image_bytes() -> Option<Vec<u8>> {
    for mime in ["image/png", "image/jpeg", "image/webp", "image/bmp"] {
        let Ok(out) = Command::new("/usr/bin/wl-paste")
            .args(["--no-newline", "--type", mime])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        else {
            continue;
        };
        if out.status.success() && out.stdout.len() > 64 {
            return Some(out.stdout);
        }
    }
    None
}

/// Creates a small square-ish GTK `gdk::Texture` thumbnail for the composer attachment strip.
pub fn build_thumbnail_texture(jpeg_bytes: &[u8], max_edge: i32) -> Option<gtk4::gdk::Texture> {
    let loader = gdk_pixbuf::PixbufLoader::new();
    loader.write(jpeg_bytes).ok()?;
    loader.close().ok()?;
    let pb: Pixbuf = loader.pixbuf()?;
    let (w, h) = (pb.width().max(1), pb.height().max(1));
    let scale = (max_edge as f64) / (w.max(h) as f64);
    let tw = ((w as f64 * scale).round() as i32).max(16);
    let th = ((h as f64 * scale).round() as i32).max(16);
    let thumb = pb.scale_simple(tw, th, gdk_pixbuf::InterpType::Bilinear)?;
    Some(gtk4::gdk::Texture::for_pixbuf(&thumb))
}

/// Reads a UTF-8 code/text file attachment selected via `[+]` button (capped at 48 KB).
pub fn stage_text_file_from_path(path: &Path) -> Result<StagedTextFile, String> {
    if crate::workspace_agent::is_sensitive_secret_path(&path.to_string_lossy()) {
        return Err("Güvenlik kalkanı: özel anahtar/kimlik dosyası eklenemez".to_string());
    }
    let bytes = fs::read(path).map_err(|e| format!("Dosya okunamadı: {}", e))?;
    if bytes.contains(&0) {
        return Err("İkili (binary) dosya metin eki olarak eklenemez".to_string());
    }
    let slice = &bytes[..bytes.len().min(MAX_ATTACHED_TEXT_BYTES)];
    let content = String::from_utf8_lossy(slice).to_string();
    let display_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("dosya")
        .to_string();
    Ok(StagedTextFile {
        display_name,
        content,
    })
}

pub fn is_supported_image_extension(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_image_normalizes_png_to_jpeg_and_rejects_secrets_in_text_attach() {
        // Generate a real 4x4 RGB pixbuf in memory and encode to PNG bytes
        let pb = Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, false, 8, 4, 4).unwrap();
        pb.fill(0xe0573cff);
        let png_bytes = pb.save_to_bufferv("png", &[]).unwrap();

        let staged = stage_image_from_bytes(&png_bytes, "pano.png").unwrap();
        assert_eq!(staged.label, "pano.png");
        assert_eq!(staged.attachment.mime_type, "image/jpeg");
        assert_eq!(staged.attachment.width, 4);
        assert_eq!(staged.attachment.height, 4);
        assert!(!staged.attachment.base64_data.is_empty());

        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("demo.rs");
        fs::write(&src, "fn hello() {}\n").unwrap();
        let txt = stage_text_file_from_path(&src).unwrap();
        assert_eq!(txt.display_name, "demo.rs");
        assert!(txt.content.contains("fn hello"));

        let secret_like = tmp.path().join("blazeai_secrets.json");
        fs::write(&secret_like, "{}").unwrap();
        assert!(stage_text_file_from_path(&secret_like).is_err());

        assert!(is_supported_image_extension(Path::new("shot.PNG")));
        assert!(!is_supported_image_extension(Path::new("main.rs")));
    }
}
