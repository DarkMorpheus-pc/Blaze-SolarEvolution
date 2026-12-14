// ==============================================================================
// Blaze GameForge — AI-Assisted Per-Game Wine/Proton Compatibility Layer Engine
// ==============================================================================
// - Pure-Rust Windows PE32 / PE32+ static analyzer (architecture, DLL Import Table,
//   DirectX 8/9/10/11/12 / Vulkan / OpenGL detection, engine & anti-cheat audit).
// - Per-game declarative `.blz-game.toml` recipe + custom `dxvk.conf` generator
//   supporting DXVK, VKD3D-Proton, Linux 7.x NTSYNC, winewayland.drv, and Gamescope.
// - Instant Btrfs reflink prefix & recipe snapshotting (`cp --reflink=auto -a`)
//   before every optimization patch, enabling 1-click safe rollback.
// - Closed-loop WINEDEBUG / Proton / DXVK / VKD3D crash log diagnoser producing
//   structured patch deltas + optional Blaze AI Motion prompt synthesis.
// ==============================================================================

use serde::{Deserialize, Serialize};
use solar_common::t;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

pub const GAMEFORGE_SCHEMA_VERSION: u32 = 1;
const MAX_SNAPSHOTS_PER_GAME: usize = 5;
const MAX_PE_HEADER_READ: usize = 64 * 1024;
const MAX_PE_IMPORT_SECTION_READ: usize = 4 * 1024 * 1024;
static GAMEFORGE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeArch {
    Win32,
    Win64,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphicsApi {
    DirectX8,
    DirectX9,
    DirectX10,
    DirectX11,
    DirectX12,
    Vulkan,
    OpenGL,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranslationBackend {
    Dxvk,
    Vkd3dProton,
    NativeVulkan,
    OpenGL,
    WineD3d,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncPrimitive {
    Ntsync,
    Fsync,
    Esync,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayDriver {
    WineWayland,
    XWaylandGamescope,
    XWaylandDirect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AntiCheatStatus {
    NoneDetected,
    LinuxRuntimeSupported,
    KernelAntiCheatBlocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeFingerprint {
    pub exe_path: String,
    pub arch: PeArch,
    pub imported_dlls: Vec<String>,
    pub detected_apis: Vec<GraphicsApi>,
    pub primary_api: GraphicsApi,
    pub engine_hint: String,
    pub anti_cheat_status: AntiCheatStatus,
    pub anti_cheat_name: Option<String>,
    pub needs_vcrun: bool,
    pub needs_dotnet: bool,
    pub needs_media_foundation: bool,
    pub needs_xaudio: bool,
    pub needs_physx: bool,
    pub has_upscaler_dll: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameForgeRecipe {
    pub schema_version: u32,
    pub game_slug: String,
    pub title: String,
    pub exe_path: String,
    pub prefix_dir: String,
    pub arch: PeArch,
    pub primary_api: GraphicsApi,
    pub engine_hint: String,
    pub translation_backend: TranslationBackend,
    pub sync_primitive: SyncPrimitive,
    pub display_driver: DisplayDriver,
    pub anti_cheat_status: AntiCheatStatus,
    pub anti_cheat_advisory: String,
    pub dll_overrides: BTreeMap<String, String>,
    pub env_vars: BTreeMap<String, String>,
    pub gamescope_args: Vec<String>,
    pub winetricks_verbs: Vec<String>,
    pub dxvk_conf: String,
    pub updated_at: String,
    pub ai_rationale: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogDiagnosisFinding {
    pub code: String,
    pub severity: String,
    pub title: String,
    pub explanation: String,
    pub env_patches: BTreeMap<String, String>,
    pub dll_override_patches: BTreeMap<String, String>,
    pub winetricks_patches: Vec<String>,
    pub dxvk_conf_lines: Vec<String>,
    pub recommended_display_driver: Option<DisplayDriver>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameForgeDiagnosisReport {
    pub findings: Vec<LogDiagnosisFinding>,
    pub kernel_anticheat_blocked: bool,
    pub summary: String,
}

// ============================================================================
// Storage Paths & Slug Hygiene
// ============================================================================

pub fn gameforge_root_dir() -> PathBuf {
    let base = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
            PathBuf::from(home).join(".local/share")
        });
    base.join("blazeos").join("gameforge")
}

/// Detects hybrid dual-GPU systems combining an integrated GPU (`i915`, `xe`, `amdgpu`)
/// with a discrete NVIDIA GPU (`nvidia`), which need PRIME offload & swapchain safeguards.
pub fn detect_hybrid_nvidia_prime(sys_root: &Path) -> bool {
    let drm_dir = sys_root.join("class/drm");
    let Ok(rd) = fs::read_dir(&drm_dir) else {
        return false;
    };
    let mut has_nvidia = false;
    let mut has_igpu = false;
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let uevent_p = ent.path().join("device/uevent");
        let Ok(raw) = fs::read_to_string(&uevent_p) else {
            continue;
        };
        for line in raw.lines() {
            if let Some(drv) = line.strip_prefix("DRIVER=") {
                let d = drv.trim().to_ascii_lowercase();
                if d == "nvidia" {
                    has_nvidia = true;
                } else if matches!(d.as_str(), "i915" | "xe" | "amdgpu") {
                    has_igpu = true;
                }
            }
        }
    }
    has_nvidia && has_igpu
}

pub fn sanitize_game_slug(name: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in name.trim().chars() {
        let low = ch.to_ascii_lowercase();
        if low.is_ascii_alphanumeric() {
            slug.push(low);
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }
    let clean = slug.trim_matches('-');
    if clean.is_empty() {
        "blaze-game".to_string()
    } else {
        clean.chars().take(64).collect()
    }
}

pub fn recipe_path_in(root: &Path, slug: &str) -> PathBuf {
    root.join("recipes")
        .join(format!("{}.blz-game.toml", sanitize_game_slug(slug)))
}

pub fn prefix_dir_in(root: &Path, slug: &str) -> PathBuf {
    root.join("prefixes").join(sanitize_game_slug(slug))
}

pub fn snapshots_dir_in(root: &Path, slug: &str) -> PathBuf {
    root.join("snapshots").join(sanitize_game_slug(slug))
}

// ============================================================================
// Pure-Rust Windows PE32 / PE32+ Header & Import Table Parser
// ============================================================================

fn read_u16_le(bytes: &[u8], off: usize) -> Option<u16> {
    let sl = bytes.get(off..off + 2)?;
    Some(u16::from_le_bytes([sl[0], sl[1]]))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Option<u32> {
    let sl = bytes.get(off..off + 4)?;
    Some(u32::from_le_bytes([sl[0], sl[1], sl[2], sl[3]]))
}

fn read_cstr_ascii(bytes: &[u8], off: usize, max_len: usize) -> Option<String> {
    if off >= bytes.len() {
        return None;
    }
    let end = (off + max_len).min(bytes.len());
    let slice = &bytes[off..end];
    let nul = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    if nul == 0 {
        return None;
    }
    let s = std::str::from_utf8(&slice[..nul]).ok()?;
    if s.chars().all(|c| c.is_ascii_graphic() || c == ' ') {
        Some(s.to_string())
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy)]
struct PeSection {
    virtual_addr: u32,
    virtual_size: u32,
    raw_ptr: u32,
    raw_size: u32,
}

fn rva_to_offset(rva: u32, sections: &[PeSection]) -> Option<usize> {
    for sec in sections {
        let span = sec.virtual_size.max(sec.raw_size);
        if rva >= sec.virtual_addr && rva < sec.virtual_addr.saturating_add(span) {
            let delta = rva - sec.virtual_addr;
            if delta < sec.raw_size {
                return Some((sec.raw_ptr.saturating_add(delta)) as usize);
            }
        }
    }
    None
}

/// Parses raw bytes of a Windows PE32 / PE32+ executable to extract architecture and all
/// imported DLL names from the Import Directory Table without executing or spawning Wine.
pub fn parse_pe_imports_from_bytes(bytes: &[u8]) -> Result<(PeArch, Vec<String>), String> {
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return Err(t(
            "Geçerli bir Windows PE (.exe) dosyası değil (MZ başlığı yok).",
            "Not a valid Windows PE (.exe) binary (missing MZ header).",
        )
        .to_string());
    }
    let pe_off = read_u32_le(bytes, 0x3C).ok_or("Truncated DOS header")? as usize;
    if bytes.get(pe_off..pe_off + 4) != Some(b"PE\0\0") {
        return Err("Missing PE\\0\\0 signature".to_string());
    }

    let coff_off = pe_off + 4;
    let machine = read_u16_le(bytes, coff_off).ok_or("Truncated COFF machine")?;
    let num_sections = read_u16_le(bytes, coff_off + 2).ok_or("Truncated section count")? as usize;
    let opt_size =
        read_u16_le(bytes, coff_off + 16).ok_or("Truncated optional header size")? as usize;

    let arch = match machine {
        0x014c => PeArch::Win32,
        0x8664 | 0xAA64 => PeArch::Win64,
        _ => PeArch::Unknown,
    };

    let opt_off = coff_off + 20;
    let opt_magic = read_u16_le(bytes, opt_off).ok_or("Truncated optional header magic")?;
    let data_dir_off = match opt_magic {
        0x010b => opt_off + 96,  // PE32
        0x020b => opt_off + 112, // PE32+
        _ => return Ok((arch, Vec::new())),
    };

    // DataDirectory[1] = Import Table (each directory entry is 8 bytes: RVA u32 + Size u32)
    let import_rva = read_u32_le(bytes, data_dir_off + 8).unwrap_or(0);
    let sections_off = opt_off + opt_size;
    let mut sections = Vec::with_capacity(num_sections.min(96));
    for i in 0..num_sections.min(96) {
        let sh = sections_off + i * 40;
        if sh + 40 > bytes.len() {
            break;
        }
        sections.push(PeSection {
            virtual_size: read_u32_le(bytes, sh + 8).unwrap_or(0),
            virtual_addr: read_u32_le(bytes, sh + 12).unwrap_or(0),
            raw_size: read_u32_le(bytes, sh + 16).unwrap_or(0),
            raw_ptr: read_u32_le(bytes, sh + 20).unwrap_or(0),
        });
    }

    let mut dlls = BTreeSet::new();
    if import_rva != 0 {
        if let Some(mut desc_off) = rva_to_offset(import_rva, &sections) {
            // Walk up to 512 IMAGE_IMPORT_DESCRIPTOR entries (20 bytes each)
            for _ in 0..512 {
                if desc_off + 20 > bytes.len() {
                    break;
                }
                let orig_first = read_u32_le(bytes, desc_off).unwrap_or(0);
                let name_rva = read_u32_le(bytes, desc_off + 12).unwrap_or(0);
                let first_thunk = read_u32_le(bytes, desc_off + 16).unwrap_or(0);
                if orig_first == 0 && name_rva == 0 && first_thunk == 0 {
                    break;
                }
                if name_rva != 0 {
                    if let Some(name_off) = rva_to_offset(name_rva, &sections) {
                        if let Some(name) = read_cstr_ascii(bytes, name_off, 128) {
                            dlls.insert(name.to_ascii_lowercase());
                        }
                    }
                }
                desc_off += 20;
            }
        }
    }

    Ok((arch, dlls.into_iter().collect()))
}

fn read_exact_bounded(f: &mut File, offset: u64, len: usize) -> Result<Vec<u8>, String> {
    f.seek(SeekFrom::Start(offset))
        .map_err(|e| format!("PE seek error at {offset}: {e}"))?;
    let mut buf = vec![0u8; len];
    let mut read_total = 0usize;
    while read_total < len {
        let n = f
            .read(&mut buf[read_total..])
            .map_err(|e| format!("PE read error: {e}"))?;
        if n == 0 {
            break;
        }
        read_total += n;
    }
    buf.truncate(read_total);
    Ok(buf)
}

/// Parses a Windows PE32 / PE32+ executable on disk using bounded seeks (headers <= 64 KiB
/// plus ONLY the Import Table section capped to 4 MiB), preventing OOM on multi-GB game `.exe`s.
pub fn parse_pe_imports_from_file(exe_path: &Path) -> Result<(PeArch, Vec<String>), String> {
    let mut f = File::open(exe_path)
        .map_err(|e| format!("Could not open executable '{}': {e}", exe_path.display()))?;
    let dos = read_exact_bounded(&mut f, 0, 0x40)?;
    if dos.len() < 0x40 || &dos[0..2] != b"MZ" {
        return Err(t(
            "Geçerli bir Windows PE (.exe) dosyası değil (MZ başlığı yok).",
            "Not a valid Windows PE (.exe) binary (missing MZ header).",
        )
        .to_string());
    }
    let pe_off = read_u32_le(&dos, 0x3C).ok_or("Truncated DOS header")? as u64;
    let hdr_bytes = read_exact_bounded(&mut f, pe_off, MAX_PE_HEADER_READ)?;
    if hdr_bytes.get(0..4) != Some(b"PE\0\0") {
        return Err("Missing PE\\0\\0 signature".to_string());
    }

    let coff_off = 4usize;
    let machine = read_u16_le(&hdr_bytes, coff_off).ok_or("Truncated COFF machine")?;
    let num_sections =
        read_u16_le(&hdr_bytes, coff_off + 2).ok_or("Truncated section count")? as usize;
    let opt_size =
        read_u16_le(&hdr_bytes, coff_off + 16).ok_or("Truncated optional header size")? as usize;

    let arch = match machine {
        0x014c => PeArch::Win32,
        0x8664 | 0xAA64 => PeArch::Win64,
        _ => PeArch::Unknown,
    };

    let opt_off = coff_off + 20;
    let opt_magic = read_u16_le(&hdr_bytes, opt_off).ok_or("Truncated optional header magic")?;
    let data_dir_off = match opt_magic {
        0x010b => opt_off + 96,
        0x020b => opt_off + 112,
        _ => return Ok((arch, Vec::new())),
    };

    let import_rva = read_u32_le(&hdr_bytes, data_dir_off + 8).unwrap_or(0);
    let sections_off = opt_off + opt_size;
    let mut sections = Vec::with_capacity(num_sections.min(96));
    for i in 0..num_sections.min(96) {
        let sh = sections_off + i * 40;
        if sh + 40 > hdr_bytes.len() {
            break;
        }
        sections.push(PeSection {
            virtual_size: read_u32_le(&hdr_bytes, sh + 8).unwrap_or(0),
            virtual_addr: read_u32_le(&hdr_bytes, sh + 12).unwrap_or(0),
            raw_size: read_u32_le(&hdr_bytes, sh + 16).unwrap_or(0),
            raw_ptr: read_u32_le(&hdr_bytes, sh + 20).unwrap_or(0),
        });
    }

    let mut dlls = BTreeSet::new();
    if import_rva != 0 {
        // Locate the section holding `import_rva` and read at most MAX_PE_IMPORT_SECTION_READ bytes
        if let Some(sec) = sections.iter().find(|s| {
            let span = s.virtual_size.max(s.raw_size);
            import_rva >= s.virtual_addr && import_rva < s.virtual_addr.saturating_add(span)
        }) {
            let sec_len = (sec.raw_size as usize).min(MAX_PE_IMPORT_SECTION_READ);
            let sec_bytes = read_exact_bounded(&mut f, sec.raw_ptr as u64, sec_len)?;
            let mut desc_off = (import_rva - sec.virtual_addr) as usize;
            for _ in 0..512 {
                if desc_off + 20 > sec_bytes.len() {
                    break;
                }
                let orig_first = read_u32_le(&sec_bytes, desc_off).unwrap_or(0);
                let name_rva = read_u32_le(&sec_bytes, desc_off + 12).unwrap_or(0);
                let first_thunk = read_u32_le(&sec_bytes, desc_off + 16).unwrap_or(0);
                if orig_first == 0 && name_rva == 0 && first_thunk == 0 {
                    break;
                }
                if name_rva != 0 {
                    // Fast path: name inside same section; fallback: bounded 128-byte seek if in another section
                    let name_opt = if name_rva >= sec.virtual_addr
                        && ((name_rva - sec.virtual_addr) as usize) < sec_bytes.len()
                    {
                        read_cstr_ascii(&sec_bytes, (name_rva - sec.virtual_addr) as usize, 128)
                    } else if let Some(abs_off) = rva_to_offset(name_rva, &sections) {
                        read_exact_bounded(&mut f, abs_off as u64, 128)
                            .ok()
                            .and_then(|b| read_cstr_ascii(&b, 0, 128))
                    } else {
                        None
                    };
                    if let Some(name) = name_opt {
                        dlls.insert(name.to_ascii_lowercase());
                    }
                }
                desc_off += 20;
            }
        }
    }

    Ok((arch, dlls.into_iter().collect()))
}

/// Inspects a Windows game executable and its sibling directory to produce a complete
/// compatibility fingerprint (graphics APIs, engine, runtimes, and anti-cheat status).
pub fn inspect_pe_executable(exe_path: &Path) -> Result<PeFingerprint, String> {
    let (arch, mut imported_dlls) = parse_pe_imports_from_file(exe_path)?;

    let mut sibling_names: BTreeSet<String> = BTreeSet::new();
    if let Some(dir) = exe_path.parent() {
        if let Ok(entries) = fs::read_dir(dir) {
            for ent in entries.flatten().take(256) {
                let name = ent.file_name().to_string_lossy().to_ascii_lowercase();
                if name.ends_with(".dll") && !imported_dlls.contains(&name) {
                    sibling_names.insert(name.clone());
                } else {
                    sibling_names.insert(name);
                }
            }
        }
    }

    let mut all_tokens: BTreeSet<String> = imported_dlls.iter().cloned().collect();
    all_tokens.extend(sibling_names.iter().cloned());

    let has_any = |needles: &[&str]| -> bool {
        all_tokens
            .iter()
            .any(|tok| needles.iter().any(|n| tok.contains(n)))
    };

    let mut detected_apis = Vec::new();
    if has_any(&["d3d12.dll", "d3d12core.dll"]) {
        detected_apis.push(GraphicsApi::DirectX12);
    }
    if has_any(&["vulkan-1.dll"]) {
        detected_apis.push(GraphicsApi::Vulkan);
    }
    if has_any(&["d3d11.dll", "d3d11_"]) {
        detected_apis.push(GraphicsApi::DirectX11);
    }
    if has_any(&["d3d10.dll", "d3d10_1.dll", "d3d10core.dll"]) {
        detected_apis.push(GraphicsApi::DirectX10);
    }
    if has_any(&["d3d9.dll", "d3dx9_"]) {
        detected_apis.push(GraphicsApi::DirectX9);
    }
    if has_any(&["d3d8.dll"]) {
        detected_apis.push(GraphicsApi::DirectX8);
    }
    if has_any(&["opengl32.dll"]) {
        detected_apis.push(GraphicsApi::OpenGL);
    }
    if detected_apis.is_empty() {
        detected_apis.push(GraphicsApi::Unknown);
    }
    let primary_api = detected_apis[0];

    let engine_hint = if has_any(&["unityplayer.dll", "unitycrashhandler"]) {
        "Unity".to_string()
    } else if has_any(&["ue4", "ue5", "unreal", "engine"]) {
        "Unreal Engine".to_string()
    } else if has_any(&["tier0.dll", "vstdlib.dll", "source2"]) {
        "Source / Source 2".to_string()
    } else if has_any(&["crysystem.dll", "cryrender"]) {
        "CryEngine".to_string()
    } else if has_any(&["godot"]) {
        "Godot".to_string()
    } else {
        "Native / Custom".to_string()
    };

    let (anti_cheat_status, anti_cheat_name) = if has_any(&["vgk.sys", "vgc.exe", "vanguard"]) {
        (
            AntiCheatStatus::KernelAntiCheatBlocked,
            Some("Riot Vanguard".to_string()),
        )
    } else if has_any(&["faceit", "eaanticheat", "javelin", "ricochet"]) {
        (
            AntiCheatStatus::KernelAntiCheatBlocked,
            Some("Kernel Anti-Cheat (EA/RICOCHET/FACEIT)".to_string()),
        )
    } else if has_any(&["easyanticheat", "eac_"]) {
        (
            AntiCheatStatus::LinuxRuntimeSupported,
            Some("Easy Anti-Cheat (check developer Linux EOS toggle)".to_string()),
        )
    } else if has_any(&["battleye", "beclient", "beservice"]) {
        (
            AntiCheatStatus::LinuxRuntimeSupported,
            Some("BattlEye (requires Proton BattlEye Runtime)".to_string()),
        )
    } else {
        (AntiCheatStatus::NoneDetected, None)
    };

    let needs_vcrun = has_any(&["vcruntime140", "msvcp140", "concrt140", "ucrtbase"]);
    let needs_dotnet = has_any(&["mscoree.dll", "clr.dll", "hostfxr.dll"]);
    let needs_media_foundation = has_any(&["mfplat.dll", "mfreadwrite.dll", "evr.dll"]);
    let needs_xaudio = has_any(&["xaudio2_", "x3daudio", "xapofx"]);
    let needs_physx = has_any(&["physx", "apexframework"]);
    let has_upscaler_dll = has_any(&["nvngx_dlss", "amd_fidelityfx", "libxess"]);

    // Preserve sorted imported DLL list
    imported_dlls.sort();

    Ok(PeFingerprint {
        exe_path: exe_path.to_string_lossy().to_string(),
        arch,
        imported_dlls,
        detected_apis,
        primary_api,
        engine_hint,
        anti_cheat_status,
        anti_cheat_name,
        needs_vcrun,
        needs_dotnet,
        needs_media_foundation,
        needs_xaudio,
        needs_physx,
        has_upscaler_dll,
    })
}

// ============================================================================
// Per-Game Wine/Proton Recipe Synthesizer
// ============================================================================

pub fn host_supports_ntsync() -> bool {
    Path::new("/dev/ntsync").exists()
}

pub fn synthesize_recipe_for_fingerprint(
    fp: &PeFingerprint,
    title: &str,
    root: &Path,
    ntsync_available: bool,
) -> GameForgeRecipe {
    let clean_title = if title.trim().is_empty() {
        Path::new(&fp.exe_path)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Windows Game".to_string())
    } else {
        title.trim().to_string()
    };
    let slug = sanitize_game_slug(&clean_title);
    let prefix_dir = prefix_dir_in(root, &slug);

    let translation_backend = match fp.primary_api {
        GraphicsApi::DirectX12 => TranslationBackend::Vkd3dProton,
        GraphicsApi::DirectX8
        | GraphicsApi::DirectX9
        | GraphicsApi::DirectX10
        | GraphicsApi::DirectX11 => TranslationBackend::Dxvk,
        GraphicsApi::Vulkan => TranslationBackend::NativeVulkan,
        GraphicsApi::OpenGL => TranslationBackend::OpenGL,
        GraphicsApi::Unknown => TranslationBackend::Dxvk,
    };

    let sync_primitive = if ntsync_available {
        SyncPrimitive::Ntsync
    } else {
        SyncPrimitive::Fsync
    };

    // Use Gamescope for older DX8/DX9/Win32 titles that struggle with native Wayland cursor/resolution modes,
    // and prefer winewayland.drv for modern Win64 DX11/DX12/Vulkan titles.
    let display_driver = match (fp.arch, fp.primary_api) {
        (PeArch::Win32, _) | (_, GraphicsApi::DirectX8 | GraphicsApi::DirectX9) => {
            DisplayDriver::XWaylandGamescope
        }
        _ => DisplayDriver::WineWayland,
    };

    let mut env_vars = BTreeMap::new();
    env_vars.insert(
        "WINEPREFIX".to_string(),
        prefix_dir.to_string_lossy().to_string(),
    );
    env_vars.insert(
        "WINEARCH".to_string(),
        match fp.arch {
            PeArch::Win32 => "win32".to_string(),
            _ => "win64".to_string(),
        },
    );
    match sync_primitive {
        SyncPrimitive::Ntsync => {
            env_vars.insert("PROTON_USE_NTSYNC".to_string(), "1".to_string());
            env_vars.insert("WINE_NTSYNC".to_string(), "1".to_string());
        }
        SyncPrimitive::Fsync => {
            env_vars.insert("WINEFSYNC".to_string(), "1".to_string());
        }
        SyncPrimitive::Esync => {
            env_vars.insert("WINEESYNC".to_string(), "1".to_string());
        }
    }
    if display_driver == DisplayDriver::WineWayland {
        env_vars.insert("PROTON_ENABLE_WAYLAND".to_string(), "1".to_string());
    }

    env_vars.insert("DXVK_STATE_CACHE".to_string(), "1".to_string());
    env_vars.insert("MESA_SHADER_CACHE_MAX_SIZE".to_string(), "8G".to_string());
    if detect_hybrid_nvidia_prime(Path::new("/sys")) {
        env_vars.insert("__NV_PRIME_RENDER_OFFLOAD".to_string(), "1".to_string());
        env_vars.insert("__GLX_VENDOR_LIBRARY_NAME".to_string(), "nvidia".to_string());
        env_vars.insert("__VK_LAYER_NV_optimus".to_string(), "NVIDIA_only".to_string());
    }

    let mut dxvk_lines = vec![
        "# Generated by Blaze GameForge — per-game Vulkan/DXVK profile".to_string(),
        "dxvk.enableGraphicsPipelineLibrary = True".to_string(),
    ];

    match translation_backend {
        TranslationBackend::Vkd3dProton => {
            env_vars.insert("VKD3D_CONFIG".to_string(), "dxr11".to_string());
            env_vars.insert("VKD3D_FEATURE_LEVEL".to_string(), "12_2".to_string());
        }
        TranslationBackend::Dxvk => {
            if matches!(fp.primary_api, GraphicsApi::DirectX8 | GraphicsApi::DirectX9) {
                dxvk_lines.push("d3d9.maxFrameLatency = 1".to_string());
                dxvk_lines.push("d3d9.samplerAnisotropy = 16".to_string());
            } else {
                dxvk_lines.push("dxgi.maxFrameLatency = 1".to_string());
            }
        }
        _ => {}
    }

    if fp.has_upscaler_dll {
        env_vars.insert("PROTON_ENABLE_NVAPI".to_string(), "1".to_string());
        env_vars.insert("DXVK_ENABLE_NVAPI".to_string(), "1".to_string());
    }

    let mut dll_overrides = BTreeMap::new();
    let mut winetricks_verbs = Vec::new();
    if fp.needs_vcrun {
        winetricks_verbs.push("vcrun2022".to_string());
        dll_overrides.insert("vcruntime140".to_string(), "native,builtin".to_string());
        dll_overrides.insert("msvcp140".to_string(), "native,builtin".to_string());
    }
    if fp.needs_media_foundation {
        winetricks_verbs.push("mf".to_string());
        dll_overrides.insert("mfplat".to_string(), "native,builtin".to_string());
    }
    if fp.needs_xaudio {
        winetricks_verbs.push("xact".to_string());
        dll_overrides.insert("xaudio2_7".to_string(), "native,builtin".to_string());
    }
    if fp.needs_dotnet {
        winetricks_verbs.push("dotnet48".to_string());
    }
    if fp.needs_physx {
        winetricks_verbs.push("physx".to_string());
    }

    if !dll_overrides.is_empty() {
        let joined = dll_overrides
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(";");
        env_vars.insert("WINEDLLOVERRIDES".to_string(), joined);
    }

    let gamescope_args = if display_driver == DisplayDriver::XWaylandGamescope {
        vec![
            "-f".to_string(),
            "--adaptive-sync".to_string(),
            "--force-grab-cursor".to_string(),
        ]
    } else {
        Vec::new()
    };

    let anti_cheat_advisory = match fp.anti_cheat_status {
        AntiCheatStatus::NoneDetected => t(
            "Kernel seviyesi anti-cheat tespit edilmedi; tam uyumluluk katmanı uygulanabilir.",
            "No kernel anti-cheat detected; full compatibility tuning can be applied.",
        )
        .to_string(),
        AntiCheatStatus::LinuxRuntimeSupported => format!(
            "{}: {}",
            t("Anti-Cheat Uyarısı", "Anti-Cheat Notice"),
            fp.anti_cheat_name.as_deref().unwrap_or("EAC/BattlEye")
        ),
        AntiCheatStatus::KernelAntiCheatBlocked => format!(
            "{}: {} — {}",
            t("Kernel Anti-Cheat Engeli", "Kernel Anti-Cheat Blocked"),
            fp.anti_cheat_name.as_deref().unwrap_or("Kernel AC"),
            t(
                "Bu oyun Linux/Wine ortamında geliştirici tarafından engelleniyor; Blaze GameForge anti-cheat atlatma yapmaz.",
                "This title is blocked on Linux/Wine by its kernel anti-cheat; Blaze GameForge never attempts anti-cheat bypass."
            )
        ),
    };

    let ai_rationale = format!(
        "PE={:?}, API={:?}, Engine={}, Backend={:?}, Sync={:?}, Display={:?}",
        fp.arch, fp.primary_api, fp.engine_hint, translation_backend, sync_primitive, display_driver
    );

    GameForgeRecipe {
        schema_version: GAMEFORGE_SCHEMA_VERSION,
        game_slug: slug,
        title: clean_title,
        exe_path: fp.exe_path.clone(),
        prefix_dir: prefix_dir.to_string_lossy().to_string(),
        arch: fp.arch,
        primary_api: fp.primary_api,
        engine_hint: fp.engine_hint.clone(),
        translation_backend,
        sync_primitive,
        display_driver,
        anti_cheat_status: fp.anti_cheat_status,
        anti_cheat_advisory,
        dll_overrides,
        env_vars,
        gamescope_args,
        winetricks_verbs,
        dxvk_conf: dxvk_lines.join("\n") + "\n",
        updated_at: chrono::Local::now().to_rfc3339(),
        ai_rationale,
    }
}

// ============================================================================
// Persistence, Btrfs Reflink Snapshots & 1-Click Safe Rollback
// ============================================================================

/// Creates a lightweight Btrfs reflink snapshot (`cp --reflink=auto -a`) of an existing
/// game's recipe + WINEPREFIX before applying any optimization patch.
pub fn snapshot_game_before_patch(root: &Path, slug: &str) -> Result<Option<PathBuf>, String> {
    let clean_slug = sanitize_game_slug(slug);
    let rec_path = recipe_path_in(root, &clean_slug);
    let pref_dir = prefix_dir_in(root, &clean_slug);
    if !rec_path.exists() && !pref_dir.exists() {
        return Ok(None);
    }

    let snap_parent = snapshots_dir_in(root, &clean_slug);
    fs::create_dir_all(&snap_parent).map_err(|e| format!("snapshot mkdir failed: {e}"))?;
    let seq = GAMEFORGE_SEQ.fetch_add(1, Ordering::Relaxed);
    let ts = format!(
        "{}-{:06}",
        chrono::Local::now().format("%Y%m%d-%H%M%S-%3f"),
        seq
    );
    let snap_dir = snap_parent.join(&ts);
    fs::create_dir_all(&snap_dir).map_err(|e| format!("snapshot dir failed: {e}"))?;

    if rec_path.exists() {
        fs::copy(&rec_path, snap_dir.join("recipe.blz-game.toml"))
            .map_err(|e| format!("recipe snapshot copy failed: {e}"))?;
    }
    if pref_dir.exists() {
        let dst_pref = snap_dir.join("prefix");
        let status = Command::new("cp")
            .args(["--reflink=auto", "-a"])
            .arg(&pref_dir)
            .arg(&dst_pref)
            .status()
            .map_err(|e| format!("reflink snapshot cp failed: {e}"))?;
        if !status.success() {
            return Err("cp --reflink=auto failed while snapshotting prefix".to_string());
        }
    }

    // Prune older snapshots beyond MAX_SNAPSHOTS_PER_GAME
    let mut entries: Vec<PathBuf> = fs::read_dir(&snap_parent)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    entries.sort();
    while entries.len() > MAX_SNAPSHOTS_PER_GAME {
        let oldest = entries.remove(0);
        let _ = fs::remove_dir_all(oldest);
    }

    Ok(Some(snap_dir))
}

/// Saves a `.blz-game.toml` recipe and accompanying `dxvk.conf` atomically, automatically
/// snapshotting any prior version first so 1-click rollback is always available.
pub fn save_recipe_in(root: &Path, recipe: &GameForgeRecipe) -> Result<PathBuf, String> {
    let _ = snapshot_game_before_patch(root, &recipe.game_slug)?;

    let rec_path = recipe_path_in(root, &recipe.game_slug);
    if let Some(parent) = rec_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("recipes mkdir failed: {e}"))?;
    }
    let toml_str =
        toml::to_string_pretty(recipe).map_err(|e| format!("recipe serialize error: {e}"))?;
    let tmp = rec_path.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&tmp, toml_str.as_bytes()).map_err(|e| format!("recipe write failed: {e}"))?;
    fs::rename(&tmp, &rec_path).map_err(|e| format!("recipe rename failed: {e}"))?;

    // Write per-game dxvk.conf strictly inside the contained root/prefixes/<slug> directory
    let pref_dir = prefix_dir_in(root, &recipe.game_slug);
    fs::create_dir_all(&pref_dir).map_err(|e| format!("prefix mkdir failed: {e}"))?;
    fs::write(pref_dir.join("dxvk.conf"), recipe.dxvk_conf.as_bytes())
        .map_err(|e| format!("dxvk.conf write failed: {e}"))?;

    Ok(rec_path)
}

pub fn load_recipe_in(root: &Path, slug: &str) -> Option<GameForgeRecipe> {
    let raw = fs::read_to_string(recipe_path_in(root, slug)).ok()?;
    toml::from_str(&raw).ok()
}

pub fn list_recipes_in(root: &Path) -> Vec<GameForgeRecipe> {
    let dir = root.join("recipes");
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if p.extension().and_then(|e| e.to_str()) == Some("toml") {
                if let Ok(raw) = fs::read_to_string(&p) {
                    if let Ok(rec) = toml::from_str::<GameForgeRecipe>(&raw) {
                        out.push(rec);
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.title.cmp(&b.title));
    out
}

/// Restores the most recent snapshot of a game's `.blz-game.toml` and `WINEPREFIX`.
pub fn rollback_game_in(root: &Path, slug: &str) -> Result<PathBuf, String> {
    let clean_slug = sanitize_game_slug(slug);
    let snap_parent = snapshots_dir_in(root, &clean_slug);
    let mut entries: Vec<PathBuf> = fs::read_dir(&snap_parent)
        .map_err(|_| {
            t(
                "Bu oyun için geri alınabilecek anlık görüntü bulunamadı.",
                "No rollback snapshot found for this game.",
            )
            .to_string()
        })?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    entries.sort();
    let latest = entries.pop().ok_or_else(|| {
        t(
            "Bu oyun için geri alınabilecek anlık görüntü bulunamadı.",
            "No rollback snapshot found for this game.",
        )
        .to_string()
    })?;

    let snap_rec = latest.join("recipe.blz-game.toml");
    if snap_rec.exists() {
        let rec_path = recipe_path_in(root, &clean_slug);
        if let Some(parent) = rec_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::copy(&snap_rec, &rec_path).map_err(|e| format!("recipe rollback failed: {e}"))?;
    }

    let snap_pref = latest.join("prefix");
    if snap_pref.exists() {
        let pref_dir = prefix_dir_in(root, &clean_slug);
        let staging = pref_dir.with_extension(format!("restore.{}", std::process::id()));
        let _ = fs::remove_dir_all(&staging);
        let status = Command::new("cp")
            .args(["--reflink=auto", "-a"])
            .arg(&snap_pref)
            .arg(&staging)
            .status()
            .map_err(|e| format!("prefix restore cp failed: {e}"))?;
        if !status.success() {
            let _ = fs::remove_dir_all(&staging);
            return Err("prefix restore copy failed".to_string());
        }
        let backup_old = pref_dir.with_extension(format!("old.{}", std::process::id()));
        let _ = fs::remove_dir_all(&backup_old);
        if pref_dir.exists() {
            fs::rename(&pref_dir, &backup_old)
                .map_err(|e| format!("swap old prefix failed: {e}"))?;
        }
        if let Err(e) = fs::rename(&staging, &pref_dir) {
            // Roll back swap if final rename fails
            let _ = fs::rename(&backup_old, &pref_dir);
            return Err(format!("activate restored prefix failed: {e}"));
        }
        let _ = fs::remove_dir_all(&backup_old);
    }

    Ok(latest)
}

// ============================================================================
// Closed-Loop WINEDEBUG / DXVK / VKD3D Crash Log Diagnoser
// ============================================================================

/// Analyzes a Wine / Proton / DXVK / VKD3D crash or performance log and produces
/// deterministic, safe patch deltas (`env_vars`, `dll_overrides`, `dxvk.conf`, `winetricks`).
pub fn diagnose_wine_log(log_text: &str) -> GameForgeDiagnosisReport {
    let lower = log_text.to_ascii_lowercase();
    let mut findings = Vec::new();
    let mut kernel_anticheat_blocked = false;

    if lower.contains("vgk.sys")
        || lower.contains("bedaisy")
        || lower.contains("eaanticheat")
        || (lower.contains("easyanticheat") && lower.contains("wine"))
    {
        kernel_anticheat_blocked = true;
        findings.push(LogDiagnosisFinding {
            code: "KERNEL_ANTICHEAT".to_string(),
            severity: "blocker".to_string(),
            title: t(
                "Kernel Anti-Cheat Engeli Tespit Edildi",
                "Kernel Anti-Cheat Block Detected",
            )
            .to_string(),
            explanation: t(
                "Oyun çekirdek seviyesi anti-cheat sürücüsü nedeniyle sonlandı. Wine/Proton ayarlarıyla atlatılamaz.",
                "Game exited due to a kernel anti-cheat driver. Cannot be resolved via Wine/Proton overrides.",
            )
            .to_string(),
            env_patches: BTreeMap::new(),
            dll_override_patches: BTreeMap::new(),
            winetricks_patches: Vec::new(),
            dxvk_conf_lines: Vec::new(),
            recommended_display_driver: None,
        });
    }

    if lower.contains("mfplat") || lower.contains("mfreadwrite") || lower.contains("c00d36b4") {
        let mut dlls = BTreeMap::new();
        dlls.insert("mfplat".to_string(), "native,builtin".to_string());
        dlls.insert("mfreadwrite".to_string(), "native,builtin".to_string());
        findings.push(LogDiagnosisFinding {
            code: "MISSING_MFPLAT".to_string(),
            severity: "high".to_string(),
            title: t(
                "Media Foundation (mfplat.dll) Video Codec Hatası",
                "Media Foundation (mfplat.dll) Codec Failure",
            )
            .to_string(),
            explanation: t(
                "Oyun içi ara sahneler veya giriş videosu mfplat.dll eksikliği nedeniyle siyah ekranda takılıyor.",
                "In-game cutscenes or intro videos stall due to missing Media Foundation codecs.",
            )
            .to_string(),
            env_patches: BTreeMap::new(),
            dll_override_patches: dlls,
            winetricks_patches: vec!["mf".to_string()],
            dxvk_conf_lines: Vec::new(),
            recommended_display_driver: None,
        });
    }

    if lower.contains("vcruntime140") || lower.contains("msvcp140") || lower.contains("d3dcompiler_47") {
        let mut verbs = Vec::new();
        let mut dlls = BTreeMap::new();
        if lower.contains("vcruntime140") || lower.contains("msvcp140") {
            verbs.push("vcrun2022".to_string());
            dlls.insert("vcruntime140".to_string(), "native,builtin".to_string());
        }
        if lower.contains("d3dcompiler_47") {
            verbs.push("d3dcompiler_47".to_string());
            dlls.insert("d3dcompiler_47".to_string(), "native,builtin".to_string());
        }
        findings.push(LogDiagnosisFinding {
            code: "MISSING_NATIVE_DLL".to_string(),
            severity: "high".to_string(),
            title: t(
                "Eksik Windows Çalışma Zamanı DLL'i",
                "Missing Windows Runtime DLL",
            )
            .to_string(),
            explanation: t(
                "Günlükte eksik Visual C++ veya D3DCompiler kitaplığı raporlandı; izole önek içine kurulabilir.",
                "Log reported missing Visual C++ or D3DCompiler runtime; can be installed cleanly inside the isolated prefix.",
            )
            .to_string(),
            env_patches: BTreeMap::new(),
            dll_override_patches: dlls,
            winetricks_patches: verbs,
            dxvk_conf_lines: Vec::new(),
            recommended_display_driver: None,
        });
    }

    if lower.contains("vk_error_device_lost") || lower.contains("d3d12 device lost") {
        let mut env = BTreeMap::new();
        env.insert("VKD3D_CONFIG".to_string(), "no_upload_hvv,dxr11".to_string());
        env.insert(
            "VKD3D_DISABLE_EXTENSIONS".to_string(),
            "VK_KHR_present_wait".to_string(),
        );
        findings.push(LogDiagnosisFinding {
            code: "VKD3D_DEVICE_LOST".to_string(),
            severity: "high".to_string(),
            title: t(
                "Vulkan / VKD3D-Proton GPU Aygıt Kaybı (Device Lost)",
                "Vulkan / VKD3D-Proton GPU Device Lost",
            )
            .to_string(),
            explanation: t(
                "DirectX 12 yüklemesinde GPU bellek havuzu veya present_wait uzantısı çakıştı; güvenli VKD3D bayrakları öneriliyor.",
                "D3D12 upload heap or present_wait extension faulted; applying hardened VKD3D flags.",
            )
            .to_string(),
            env_patches: env,
            dll_override_patches: BTreeMap::new(),
            winetricks_patches: Vec::new(),
            dxvk_conf_lines: Vec::new(),
            recommended_display_driver: None,
        });
    }

    if lower.contains("dxvk") && (lower.contains("out of memory") || lower.contains("shader compilation")) {
        findings.push(LogDiagnosisFinding {
            code: "DXVK_MEMORY_OR_STUTTER".to_string(),
            severity: "medium".to_string(),
            title: t(
                "DXVK VRAM / Gölgelendirici Takılması",
                "DXVK VRAM Pressure / Shader Stutter",
            )
            .to_string(),
            explanation: t(
                "Graphics Pipeline Library ve VRAM üst sınırı etkinleştirilerek takılmalar azaltılabilir.",
                "Enabling Graphics Pipeline Library and tuning device memory budget reduces micro-stutter.",
            )
            .to_string(),
            env_patches: BTreeMap::from([("DXVK_STATE_CACHE".to_string(), "1".to_string())]),
            dll_override_patches: BTreeMap::new(),
            winetricks_patches: Vec::new(),
            dxvk_conf_lines: vec![
                "dxvk.enableGraphicsPipelineLibrary = True".to_string(),
                "dxvk.maxChunkSize = 64".to_string(),
            ],
            recommended_display_driver: None,
        });
    }

    if lower.contains("x error of failed request")
        || lower.contains("badwindow")
        || lower.contains("winewayland") && lower.contains("err:")
    {
        findings.push(LogDiagnosisFinding {
            code: "DISPLAY_DRIVER_FALLBACK".to_string(),
            severity: "medium".to_string(),
            title: t(
                "Pencere / Görüntü Sürücüsü Uyumsuzluğu",
                "Windowing / Display Driver Fault",
            )
            .to_string(),
            explanation: t(
                "Oyun doğrudan Wayland/X11 pencere olaylarında hata verdi; Gamescope sarmalayıcısına geçiş önerilir.",
                "Game hit a display driver fault; wrapping inside Gamescope isolates resolution and cursor grabs.",
            )
            .to_string(),
            env_patches: BTreeMap::new(),
            dll_override_patches: BTreeMap::new(),
            winetricks_patches: Vec::new(),
            dxvk_conf_lines: Vec::new(),
            recommended_display_driver: Some(DisplayDriver::XWaylandGamescope),
        });
    }

    if lower.contains("vk_error_out_of_date_khr")
        || lower.contains("vk_error_surface_lost_khr")
        || lower.contains("swapchain") && (lower.contains("black") || lower.contains("fail") || lower.contains("xwayland"))
        || lower.contains("beamng") && lower.contains("vulkan")
        || lower.contains("cef") && lower.contains("gpu compositing")
    {
        let mut env = BTreeMap::new();
        env.insert("__NV_PRIME_RENDER_OFFLOAD".to_string(), "1".to_string());
        env.insert("__GLX_VENDOR_LIBRARY_NAME".to_string(), "nvidia".to_string());
        env.insert("__VK_LAYER_NV_optimus".to_string(), "NVIDIA_only".to_string());
        env.insert(
            "STEAM_LAUNCH_HINT".to_string(),
            "steam -cef-disable-gpu-compositing".to_string(),
        );
        findings.push(LogDiagnosisFinding {
            code: "VULKAN_SWAPCHAIN_BLACK_SCREEN".to_string(),
            severity: "high".to_string(),
            title: t(
                "Vulkan / XWayland Siyah Ekran (Swapchain / Hibrit GPU)",
                "Vulkan / XWayland Black Screen (Swapchain / Hybrid GPU)",
            )
            .to_string(),
            explanation: t(
                "Hibrit iGPU/NVIDIA veya XWayland takas zinciri (swapchain) uyumsuzluğu saptandı. NVIDIA PRIME + Gamescope (gamescope -W 1920 -H 1080 -b -- %command%) ve Steam için 'steam -cef-disable-gpu-compositing' önerilir.",
                "Detected hybrid iGPU/NVIDIA or XWayland swapchain fault. Recommended: NVIDIA PRIME offload + Gamescope wrapper (gamescope -W 1920 -H 1080 -b -- %command%) and 'steam -cef-disable-gpu-compositing'.",
            )
            .to_string(),
            env_patches: env,
            dll_override_patches: BTreeMap::new(),
            winetricks_patches: Vec::new(),
            dxvk_conf_lines: Vec::new(),
            recommended_display_driver: Some(DisplayDriver::XWaylandGamescope),
        });
    }

    let summary = if findings.is_empty() {
        t(
            "Günlükte bilinen kritik Wine/DXVK/VKD3D hatası bulunamadı.",
            "No known critical Wine/DXVK/VKD3D failure signatures detected in log.",
        )
        .to_string()
    } else {
        format!(
            "{} {} {}",
            findings.len(),
            t("uyumluluk bulgusu tespit edildi:", "compatibility finding(s) detected:"),
            findings
                .iter()
                .map(|f| f.code.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    };

    GameForgeDiagnosisReport {
        findings,
        kernel_anticheat_blocked,
        summary,
    }
}

/// Applies all deterministic patch deltas from a `GameForgeDiagnosisReport` onto a recipe.
pub fn apply_diagnosis_patches(recipe: &mut GameForgeRecipe, report: &GameForgeDiagnosisReport) {
    for f in &report.findings {
        for (k, v) in &f.env_patches {
            recipe.env_vars.insert(k.clone(), v.clone());
        }
        for (k, v) in &f.dll_override_patches {
            recipe.dll_overrides.insert(k.clone(), v.clone());
        }
        for verb in f.winetricks_verbs() {
            if !recipe.winetricks_verbs.contains(verb) {
                recipe.winetricks_verbs.push(verb.clone());
            }
        }
        for line in &f.dxvk_conf_lines {
            if !recipe.dxvk_conf.contains(line.as_str()) {
                recipe.dxvk_conf.push_str(line);
                recipe.dxvk_conf.push('\n');
            }
        }
        if let Some(drv) = f.recommended_display_driver {
            recipe.display_driver = drv;
            if drv == DisplayDriver::XWaylandGamescope && recipe.gamescope_args.is_empty() {
                recipe.gamescope_args = vec![
                    "-f".to_string(),
                    "--adaptive-sync".to_string(),
                    "--force-grab-cursor".to_string(),
                ];
                recipe.env_vars.remove("PROTON_ENABLE_WAYLAND");
            }
        }
    }
    if !recipe.dll_overrides.is_empty() {
        let joined = recipe
            .dll_overrides
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(";");
        recipe
            .env_vars
            .insert("WINEDLLOVERRIDES".to_string(), joined);
    }
    recipe.updated_at = chrono::Local::now().to_rfc3339();
}

impl LogDiagnosisFinding {
    fn winetricks_verbs(&self) -> &[String] {
        &self.winetricks_patches
    }
}

/// Builds a concise, structured Blaze AI Motion prompt for interactive deep game tuning.
pub fn build_ai_optimization_prompt(
    fp: &PeFingerprint,
    recipe: &GameForgeRecipe,
    log_excerpt: Option<&str>,
) -> String {
    let mut s = format!(
        "Blaze GameForge Analizi — Oyun: {}\nMimari: {:?} | API: {:?} | Motor: {}\nSeçilen Katman: {:?} | Senkron: {:?} | Görüntü: {:?}\nAnti-Cheat: {:?}\nDLL İçe Aktarımları ({}): {}\n",
        recipe.title,
        fp.arch,
        fp.primary_api,
        fp.engine_hint,
        recipe.translation_backend,
        recipe.sync_primitive,
        recipe.display_driver,
        fp.anti_cheat_status,
        fp.imported_dlls.len(),
        fp.imported_dlls.iter().take(24).cloned().collect::<Vec<_>>().join(", ")
    );
    if let Some(log) = log_excerpt.map(str::trim).filter(|l| !l.is_empty()) {
        let clipped: String = log.chars().take(1800).collect();
        s.push_str(&format!("\nHata/Çökme Günlüğü Özeti:\n{}\n", clipped));
    }
    s.push_str(
        "\nBu oyun için en düşük giriş gecikmesi ve en yüksek kararlılığı verecek ek DXVK/VKD3D/Wine ince ayarlarını kısa maddeler hâlinde öner.",
    );
    s
}

// ============================================================================
// CLI Entry Point (`solar-shell gameforge <inspect|optimize|diagnose|rollback|list>`)
// ============================================================================

pub fn run_gameforge_cli(args: &[String]) -> Result<(), String> {
    let sub = args.get(2).map(|s| s.as_str()).unwrap_or("list");
    let root = gameforge_root_dir();
    match sub {
        "list" => {
            let list = list_recipes_in(&root);
            println!(
                "{}",
                serde_json::to_string_pretty(&list).unwrap_or_else(|_| "[]".to_string())
            );
            Ok(())
        }
        "inspect" => {
            let exe = args
                .get(3)
                .ok_or("Usage: solar-shell gameforge inspect <path-to-game.exe>")?;
            let fp = inspect_pe_executable(Path::new(exe))?;
            let rec = synthesize_recipe_for_fingerprint(&fp, "", &root, host_supports_ntsync());
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "fingerprint": fp,
                    "proposed_recipe": rec,
                }))
                .unwrap_or_default()
            );
            Ok(())
        }
        "optimize" => {
            let exe = args
                .get(3)
                .ok_or("Usage: solar-shell gameforge optimize <path-to-game.exe> [--title NAME] [--apply]")?;
            let title = args
                .windows(2)
                .find(|w| w[0] == "--title")
                .map(|w| w[1].as_str())
                .unwrap_or("");
            let apply = args.iter().any(|a| a == "--apply");
            let fp = inspect_pe_executable(Path::new(exe))?;
            let rec = synthesize_recipe_for_fingerprint(&fp, title, &root, host_supports_ntsync());
            if apply {
                let saved = save_recipe_in(&root, &rec)?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "status": "saved",
                        "recipe_path": saved,
                        "recipe": rec,
                    }))
                    .unwrap_or_default()
                );
            } else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "status": "dry_run",
                        "recipe": rec,
                    }))
                    .unwrap_or_default()
                );
            }
            Ok(())
        }
        "diagnose" => {
            let log_path = args
                .get(3)
                .ok_or("Usage: solar-shell gameforge diagnose <wine-log-file> [--recipe SLUG --apply]")?;
            let text = fs::read_to_string(log_path)
                .map_err(|e| format!("Could not read log '{}': {e}", log_path))?;
            let report = diagnose_wine_log(&text);
            let slug_opt = args
                .windows(2)
                .find(|w| w[0] == "--recipe")
                .map(|w| w[1].as_str());
            let apply = args.iter().any(|a| a == "--apply");
            if let (Some(slug), true) = (slug_opt, apply) {
                let mut rec = load_recipe_in(&root, slug)
                    .ok_or_else(|| format!("Recipe '{}' not found", slug))?;
                apply_diagnosis_patches(&mut rec, &report);
                let saved = save_recipe_in(&root, &rec)?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "status": "patched",
                        "recipe_path": saved,
                        "report": report,
                        "recipe": rec,
                    }))
                    .unwrap_or_default()
                );
            } else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).unwrap_or_default()
                );
            }
            Ok(())
        }
        "rollback" => {
            let slug = args
                .get(3)
                .ok_or("Usage: solar-shell gameforge rollback <game-slug>")?;
            let restored = rollback_game_in(&root, slug)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "status": "rolled_back",
                    "snapshot_used": restored,
                }))
                .unwrap_or_default()
            );
            Ok(())
        }
        other => Err(format!(
            "Unknown gameforge subcommand '{}'. Valid: list, inspect, optimize, diagnose, rollback",
            other
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Synthesizes a valid minimal PE32 or PE32+ binary with an Import Table listing `dlls`.
    fn build_synthetic_pe(is_64bit: bool, dlls: &[&str]) -> Vec<u8> {
        let mut buf = vec![0u8; 4096];
        // DOS Header
        buf[0..2].copy_from_slice(b"MZ");
        buf[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());

        // PE Signature + COFF Header at 0x80
        let pe = 0x80usize;
        buf[pe..pe + 4].copy_from_slice(b"PE\0\0");
        let machine: u16 = if is_64bit { 0x8664 } else { 0x014c };
        buf[pe + 4..pe + 6].copy_from_slice(&machine.to_le_bytes());
        buf[pe + 6..pe + 8].copy_from_slice(&1u16.to_le_bytes()); // 1 section
        let opt_size: u16 = if is_64bit { 240 } else { 224 };
        buf[pe + 20..pe + 22].copy_from_slice(&opt_size.to_le_bytes());

        // Optional Header at pe + 24
        let opt = pe + 24;
        let magic: u16 = if is_64bit { 0x020b } else { 0x010b };
        buf[opt..opt + 2].copy_from_slice(&magic.to_le_bytes());
        let data_dir = opt + if is_64bit { 112 } else { 96 };
        // DataDirectory[1] = Import Table at RVA 0x2000
        buf[data_dir + 8..data_dir + 12].copy_from_slice(&0x2000u32.to_le_bytes());
        buf[data_dir + 12..data_dir + 16].copy_from_slice(&0x400u32.to_le_bytes());

        // Section Header #0 (.idata): VA 0x2000, RawPtr 0x400, Size 0x800
        let sh = opt + opt_size as usize;
        buf[sh..sh + 6].copy_from_slice(b".idata");
        buf[sh + 8..sh + 12].copy_from_slice(&0x800u32.to_le_bytes());
        buf[sh + 12..sh + 16].copy_from_slice(&0x2000u32.to_le_bytes());
        buf[sh + 16..sh + 20].copy_from_slice(&0x800u32.to_le_bytes());
        buf[sh + 20..sh + 24].copy_from_slice(&0x400u32.to_le_bytes());

        // Write IMAGE_IMPORT_DESCRIPTOR entries at raw offset 0x400, DLL strings at raw 0x600 (RVA 0x2200)
        let mut str_raw = 0x600usize;
        for (i, dll) in dlls.iter().enumerate() {
            let desc = 0x400 + i * 20;
            let name_rva = 0x2000u32 + (str_raw - 0x400) as u32;
            buf[desc..desc + 4].copy_from_slice(&1u32.to_le_bytes()); // dummy OriginalFirstThunk
            buf[desc + 12..desc + 16].copy_from_slice(&name_rva.to_le_bytes());
            buf[str_raw..str_raw + dll.len()].copy_from_slice(dll.as_bytes());
            buf[str_raw + dll.len()] = 0;
            str_raw += dll.len() + 1;
        }
        buf
    }

    #[test]
    fn parses_synthetic_pe64_dx12_and_pe32_dx9_and_synthesizes_tailored_recipes() {
        let tmp = tempfile::tempdir().unwrap();

        // 1. Modern Win64 DX12 Unreal Engine game with DLSS + Media Foundation
        let dx12_dir = tmp.path().join("cyber_game");
        fs::create_dir_all(&dx12_dir).unwrap();
        let dx12_exe = dx12_dir.join("CyberGame-Win64-Shipping.exe");
        let pe64 = build_synthetic_pe(
            true,
            &[
                "d3d12.dll",
                "vcruntime140.dll",
                "mfplat.dll",
                "nvngx_dlss.dll",
            ],
        );
        fs::write(&dx12_exe, &pe64).unwrap();

        let fp64 = inspect_pe_executable(&dx12_exe).unwrap();
        assert_eq!(fp64.arch, PeArch::Win64);
        assert_eq!(fp64.primary_api, GraphicsApi::DirectX12);
        assert!(fp64.needs_vcrun);
        assert!(fp64.needs_media_foundation);
        assert!(fp64.has_upscaler_dll);
        assert_eq!(fp64.anti_cheat_status, AntiCheatStatus::NoneDetected);

        let rec64 = synthesize_recipe_for_fingerprint(&fp64, "Cyber Test", tmp.path(), true);
        assert_eq!(rec64.translation_backend, TranslationBackend::Vkd3dProton);
        assert_eq!(rec64.sync_primitive, SyncPrimitive::Ntsync);
        assert_eq!(rec64.display_driver, DisplayDriver::WineWayland);
        assert_eq!(
            rec64.env_vars.get("PROTON_USE_NTSYNC").map(String::as_str),
            Some("1")
        );
        assert_eq!(
            rec64.env_vars.get("PROTON_ENABLE_NVAPI").map(String::as_str),
            Some("1")
        );
        assert!(rec64.winetricks_verbs.contains(&"mf".to_string()));

        // 2. Classic Win32 DX9 Unity game with XAudio2
        let dx9_dir = tmp.path().join("classic_dx9");
        fs::create_dir_all(&dx9_dir).unwrap();
        let dx9_exe = dx9_dir.join("Classic.exe");
        let pe32 = build_synthetic_pe(false, &["d3d9.dll", "xaudio2_7.dll", "UnityPlayer.dll"]);
        fs::write(&dx9_exe, &pe32).unwrap();

        let fp32 = inspect_pe_executable(&dx9_exe).unwrap();
        assert_eq!(fp32.arch, PeArch::Win32);
        assert_eq!(fp32.primary_api, GraphicsApi::DirectX9);
        assert_eq!(fp32.engine_hint, "Unity");
        let rec32 = synthesize_recipe_for_fingerprint(&fp32, "Classic DX9", tmp.path(), false);
        assert_eq!(rec32.translation_backend, TranslationBackend::Dxvk);
        assert_eq!(rec32.sync_primitive, SyncPrimitive::Fsync);
        assert_eq!(rec32.display_driver, DisplayDriver::XWaylandGamescope);
        assert!(rec32.dxvk_conf.contains("d3d9.maxFrameLatency = 1"));
    }

    #[test]
    fn diagnoses_wine_crash_logs_applies_patches_and_rolls_back_via_reflink_snapshot() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("TestGame.exe");
        fs::write(&exe, build_synthetic_pe(true, &["d3d12.dll"])).unwrap();
        let fp = inspect_pe_executable(&exe).unwrap();
        let mut recipe = synthesize_recipe_for_fingerprint(&fp, "Test Game", tmp.path(), true);

        // Save initial v1 recipe + sentinel file in prefix
        save_recipe_in(tmp.path(), &recipe).unwrap();
        let pref_sentinel = PathBuf::from(&recipe.prefix_dir).join("user.reg");
        fs::write(&pref_sentinel, "v1-clean-registry\n").unwrap();

        // Simulate crash log with VKD3D device lost + missing mfplat + Wayland display error
        let log = "err:module:import_dll Library mfplat.dll not found\nvkd3d-proton: VK_ERROR_DEVICE_LOST on queue submit\nwinewayland: err: surface configure failed\n";
        let report = diagnose_wine_log(log);
        assert!(!report.kernel_anticheat_blocked);
        assert!(report.findings.iter().any(|f| f.code == "MISSING_MFPLAT"));
        assert!(report.findings.iter().any(|f| f.code == "VKD3D_DEVICE_LOST"));
        assert!(report
            .findings
            .iter()
            .any(|f| f.code == "DISPLAY_DRIVER_FALLBACK"));

        // Patch and save v2 (automatically snapshots v1!)
        apply_diagnosis_patches(&mut recipe, &report);
        assert_eq!(recipe.display_driver, DisplayDriver::XWaylandGamescope);
        save_recipe_in(tmp.path(), &recipe).unwrap();
        fs::write(&pref_sentinel, "v2-broken-experiment\n").unwrap();

        // 1-click rollback restores v1 recipe AND v1 prefix file cleanly
        rollback_game_in(tmp.path(), &recipe.game_slug).unwrap();
        let restored = load_recipe_in(tmp.path(), &recipe.game_slug).unwrap();
        assert_eq!(restored.display_driver, DisplayDriver::WineWayland);
        assert_eq!(
            fs::read_to_string(&pref_sentinel).unwrap(),
            "v1-clean-registry\n"
        );
    }

    #[test]
    fn kernel_anticheat_is_flagged_honestly_without_bypass() {
        let report = diagnose_wine_log("kernel driver vgk.sys failed to load under Wine");
        assert!(report.kernel_anticheat_blocked);
        assert!(report.findings.iter().any(|f| f.code == "KERNEL_ANTICHEAT"));
    }

    #[test]
    fn detects_hybrid_nvidia_prime_and_diagnoses_vulkan_swapchain_black_screen() {
        let td = tempfile::tempdir().unwrap();
        let sys = td.path();
        assert!(!detect_hybrid_nvidia_prime(sys));

        fs::create_dir_all(sys.join("class/drm/card0/device")).unwrap();
        fs::write(sys.join("class/drm/card0/device/uevent"), "DRIVER=i915\n").unwrap();
        assert!(!detect_hybrid_nvidia_prime(sys));

        fs::create_dir_all(sys.join("class/drm/card1/device")).unwrap();
        fs::write(sys.join("class/drm/card1/device/uevent"), "DRIVER=nvidia\n").unwrap();
        assert!(detect_hybrid_nvidia_prime(sys));

        let rep = diagnose_wine_log(
            "BeamNG.drive - RELEASE - Vulkan: VK_ERROR_OUT_OF_DATE_KHR swapchain recreation failed on XWayland",
        );
        let finding = rep
            .findings
            .iter()
            .find(|f| f.code == "VULKAN_SWAPCHAIN_BLACK_SCREEN")
            .expect("expected VULKAN_SWAPCHAIN_BLACK_SCREEN");
        assert_eq!(
            finding.recommended_display_driver,
            Some(DisplayDriver::XWaylandGamescope)
        );
        assert_eq!(
            finding.env_patches.get("__NV_PRIME_RENDER_OFFLOAD").map(String::as_str),
            Some("1")
        );
        assert!(finding
            .env_patches
            .get("STEAM_LAUNCH_HINT")
            .is_some_and(|s| s.contains("-cef-disable-gpu-compositing")));
    }
}
