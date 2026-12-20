//! Framed IPC protocol between `bsmd` and `bsm-compositor` (`compositor.sock`),
//! plus Linux evdev keycode -> QEMU `qcode` translation (supporting Turkish ISO keyboards
//! and optional `Ctrl <-> Command` remapping).

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub const BSM_COMP_MAGIC: [u8; 4] = *b"BSMC";
pub const MAX_FRAME_JSON_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_FRAME_PIXEL_BYTES: usize = 64 * 1024 * 1024; // 4K+ RGBA safety cap

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WindowDescriptor {
    pub wid: u64,
    pub pid: u32,
    pub layer: i32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale_factor: f32,
    pub visible: bool,
    pub focused: bool,
    pub is_menu: bool,
    pub title: String,
    pub owner: String,
    pub bundle_id: String,
    pub app_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindowActionKind {
    Close,
    Minimize,
    Maximize,
    Fullscreen,
    Focus,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostToCompositor {
    WindowUpsert {
        desc: WindowDescriptor,
    },
    WindowDestroy {
        wid: u64,
    },
    /// Followed immediately by `bgra_len` raw premultiplied BGRA bytes on the wire.
    WindowFrame {
        wid: u64,
        width: u32,
        height: u32,
        stride: u32,
        dirty_x: u32,
        dirty_y: u32,
        dirty_w: u32,
        dirty_h: u32,
        bgra_len: u32,
    },
    Restack {
        wids_bottom_to_top: Vec<u64>,
        activate: bool,
    },
    SetUiScale {
        scale: f32,
    },
    SetFullscreen {
        wid: u64,
        on: bool,
    },
    ClipboardToHost {
        text: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CompositorToHost {
    Key {
        wid: u64,
        qcode: String,
        pressed: bool,
        modifiers: u32,
    },
    MouseMove {
        wid: u64,
        x: i32,
        y: i32,
    },
    MouseButton {
        wid: u64,
        x: i32,
        y: i32,
        button: u8,
        pressed: bool,
    },
    Scroll {
        wid: u64,
        x: i32,
        y: i32,
        delta_x: f32,
        delta_y: f32,
    },
    Resize {
        wid: u64,
        phase: u8,
        edge: u8,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    WindowAction {
        wid: u64,
        action: WindowActionKind,
    },
    FocusLost {
        wid: u64,
    },
    FilesDropped {
        wid: u64,
        paths: Vec<String>,
    },
    ClipboardFromHost {
        text: String,
    },
}

/// Wire format: `[magic: 4][json_len: u32 LE][bin_len: u32 LE][json][bin]`.
pub fn write_message_sync<W: Write, T: Serialize>(
    w: &mut W,
    msg: &T,
    bin: &[u8],
) -> Result<()> {
    let json = serde_json::to_vec(msg)?;
    if json.len() > MAX_FRAME_JSON_BYTES || bin.len() > MAX_FRAME_PIXEL_BYTES {
        bail!("frame payload exceeds protocol limit");
    }
    w.write_all(&BSM_COMP_MAGIC)?;
    w.write_all(&(json.len() as u32).to_le_bytes())?;
    w.write_all(&(bin.len() as u32).to_le_bytes())?;
    w.write_all(&json)?;
    if !bin.is_empty() {
        w.write_all(bin)?;
    }
    w.flush()?;
    Ok(())
}

pub fn read_message_sync<R: Read, T: for<'de> Deserialize<'de>>(
    r: &mut R,
) -> Result<(T, Vec<u8>)> {
    let mut hdr = [0u8; 12];
    r.read_exact(&mut hdr)?;
    if hdr[0..4] != BSM_COMP_MAGIC {
        bail!("invalid compositor frame magic");
    }
    let jlen = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
    let blen = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]) as usize;
    if jlen > MAX_FRAME_JSON_BYTES || blen > MAX_FRAME_PIXEL_BYTES {
        bail!("incoming frame exceeds protocol limit (json={jlen}, bin={blen})");
    }
    let mut jbuf = vec![0u8; jlen];
    r.read_exact(&mut jbuf)?;
    let mut bbuf = vec![0u8; blen];
    if blen > 0 {
        r.read_exact(&mut bbuf)?;
    }
    let msg: T = serde_json::from_slice(&jbuf)?;
    Ok((msg, bbuf))
}

pub async fn write_message_async<W: AsyncWriteExt + Unpin, T: Serialize>(
    w: &mut W,
    msg: &T,
    bin: &[u8],
) -> Result<()> {
    let json = serde_json::to_vec(msg)?;
    if json.len() > MAX_FRAME_JSON_BYTES || bin.len() > MAX_FRAME_PIXEL_BYTES {
        bail!("frame payload exceeds protocol limit");
    }
    w.write_all(&BSM_COMP_MAGIC).await?;
    w.write_all(&(json.len() as u32).to_le_bytes()).await?;
    w.write_all(&(bin.len() as u32).to_le_bytes()).await?;
    w.write_all(&json).await?;
    if !bin.is_empty() {
        w.write_all(bin).await?;
    }
    w.flush().await?;
    Ok(())
}

pub async fn read_message_async<R: AsyncReadExt + Unpin, T: for<'de> Deserialize<'de>>(
    r: &mut R,
) -> Result<(T, Vec<u8>)> {
    let mut hdr = [0u8; 12];
    r.read_exact(&mut hdr).await?;
    if hdr[0..4] != BSM_COMP_MAGIC {
        bail!("invalid compositor frame magic");
    }
    let jlen = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
    let blen = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]) as usize;
    if jlen > MAX_FRAME_JSON_BYTES || blen > MAX_FRAME_PIXEL_BYTES {
        bail!("incoming frame exceeds protocol limit (json={jlen}, bin={blen})");
    }
    let mut jbuf = vec![0u8; jlen];
    r.read_exact(&mut jbuf).await?;
    let mut bbuf = vec![0u8; blen];
    if blen > 0 {
        r.read_exact(&mut bbuf).await?;
    }
    let msg: T = serde_json::from_slice(&jbuf)?;
    Ok((msg, bbuf))
}

/// Converts a Linux evdev keycode (`KEY_*`, i.e., `gdk_hardware_keycode - 8`) into a QEMU `qcode`.
/// When `ctrl_as_command` is true, Linux Ctrl acts as macOS Command (`meta_l`/`meta_r`) and
/// Linux Super acts as macOS Control (`ctrl`/`ctrl_r`), matching WSM ergonomic shortcuts.
pub fn evdev_keycode_to_qcode(evdev: u32, ctrl_as_command: bool) -> Option<&'static str> {
    match evdev {
        1 => Some("esc"),
        2 => Some("1"),
        3 => Some("2"),
        4 => Some("3"),
        5 => Some("4"),
        6 => Some("5"),
        7 => Some("6"),
        8 => Some("7"),
        9 => Some("8"),
        10 => Some("9"),
        11 => Some("0"),
        12 => Some("minus"),
        13 => Some("equal"),
        14 => Some("backspace"),
        15 => Some("tab"),
        16 => Some("q"),
        17 => Some("w"),
        18 => Some("e"),
        19 => Some("r"),
        20 => Some("t"),
        21 => Some("y"),
        22 => Some("u"),
        23 => Some("i"),
        24 => Some("o"),
        25 => Some("p"),
        26 => Some("bracket_left"),
        27 => Some("bracket_right"),
        28 => Some("ret"),
        29 => Some(if ctrl_as_command { "meta_l" } else { "ctrl" }),
        30 => Some("a"),
        31 => Some("s"),
        32 => Some("d"),
        33 => Some("f"),
        34 => Some("g"),
        35 => Some("h"),
        36 => Some("j"),
        37 => Some("k"),
        38 => Some("l"),
        39 => Some("semicolon"),
        40 => Some("apostrophe"),
        41 => Some("grave_accent"),
        42 => Some("shift"),
        43 => Some("backslash"),
        44 => Some("z"),
        45 => Some("x"),
        46 => Some("c"),
        47 => Some("v"),
        48 => Some("b"),
        49 => Some("n"),
        50 => Some("m"),
        51 => Some("comma"),
        52 => Some("dot"),
        53 => Some("slash"),
        54 => Some("shift_r"),
        55 => Some("kp_multiply"),
        56 => Some("alt"),
        57 => Some("spc"),
        58 => Some("caps_lock"),
        59 => Some("f1"),
        60 => Some("f2"),
        61 => Some("f3"),
        62 => Some("f4"),
        63 => Some("f5"),
        64 => Some("f6"),
        65 => Some("f7"),
        66 => Some("f8"),
        67 => Some("f9"),
        68 => Some("f10"),
        69 => Some("num_lock"),
        71 => Some("kp_7"),
        72 => Some("kp_8"),
        73 => Some("kp_9"),
        74 => Some("kp_subtract"),
        75 => Some("kp_4"),
        76 => Some("kp_5"),
        77 => Some("kp_6"),
        78 => Some("kp_add"),
        79 => Some("kp_1"),
        80 => Some("kp_2"),
        81 => Some("kp_3"),
        82 => Some("kp_0"),
        83 => Some("kp_decimal"),
        86 => Some("less"), // KEY_102ND (ISO / Turkish Q & F keyboards)
        87 => Some("f11"),
        88 => Some("f12"),
        96 => Some("kp_enter"),
        97 => Some(if ctrl_as_command { "meta_r" } else { "ctrl_r" }),
        98 => Some("kp_divide"),
        100 => Some("alt_r"), // AltGr on Turkish keyboards
        102 => Some("home"),
        103 => Some("up"),
        104 => Some("pgup"),
        105 => Some("left"),
        106 => Some("right"),
        107 => Some("end"),
        108 => Some("down"),
        109 => Some("pgdn"),
        110 => Some("insert"),
        111 => Some("delete"),
        125 => Some(if ctrl_as_command { "ctrl" } else { "meta_l" }),
        126 => Some(if ctrl_as_command { "ctrl_r" } else { "meta_r" }),
        _ => None,
    }
}

/// Converts a GTK/XKB hardware keycode (`evdev + 8`) into a QEMU `qcode`.
pub fn gdk_hardware_keycode_to_qcode(keycode: u32, ctrl_as_command: bool) -> Option<&'static str> {
    if keycode < 8 {
        return None;
    }
    evdev_keycode_to_qcode(keycode - 8, ctrl_as_command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn evdev_mapping_supports_ctrl_swap_and_turkish_iso_keys() {
        assert_eq!(evdev_keycode_to_qcode(29, true), Some("meta_l"));
        assert_eq!(evdev_keycode_to_qcode(125, true), Some("ctrl"));
        assert_eq!(evdev_keycode_to_qcode(29, false), Some("ctrl"));
        assert_eq!(evdev_keycode_to_qcode(125, false), Some("meta_l"));
        assert_eq!(evdev_keycode_to_qcode(86, true), Some("less"));
        assert_eq!(evdev_keycode_to_qcode(100, true), Some("alt_r"));
        assert_eq!(gdk_hardware_keycode_to_qcode(38, true), Some("a"));
    }

    #[test]
    fn frame_wire_roundtrip_with_pixels() {
        let mut buf = Vec::new();
        let msg = HostToCompositor::WindowFrame {
            wid: 99,
            width: 2,
            height: 2,
            stride: 8,
            dirty_x: 0,
            dirty_y: 0,
            dirty_w: 2,
            dirty_h: 2,
            bgra_len: 16,
        };
        let px = vec![0x42u8; 16];
        write_message_sync(&mut buf, &msg, &px).unwrap();
        let (decoded, out_px): (HostToCompositor, Vec<u8>) =
            read_message_sync(&mut Cursor::new(buf)).unwrap();
        assert_eq!(decoded, msg);
        assert_eq!(out_px, px);
    }
}
