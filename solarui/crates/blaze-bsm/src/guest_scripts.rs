//! Embedded macOS guest scripts (from `mxhm11cr/WSM`, Apache-2.0) and pure parsers
//! for the JXA window reporter (`kWindowScript`) and BSD `ps etime`.

use serde::{Deserialize, Serialize};

pub const OFFLINE_SETUP_SH: &str = include_str!("../data/guest/wsm-offline-setup.sh");
pub const INSTALL_SH: &str = include_str!("../data/guest/wsm-install.sh");
pub const SHRINK_SH: &str = include_str!("../data/guest/wsm-shrink.sh");
pub const TRIM_SH: &str = include_str!("../data/guest/wsm-trim.sh");
pub const APP_CHECK_SH: &str = include_str!("../data/guest/wsm-app-check.sh");
pub const SIM_TUNE_SH: &str = include_str!("../data/guest/wsm-sim-tune.sh");
pub const SYSTEM_ICONS_SH: &str = include_str!("../data/guest/wsm-system-icons.sh");

/// Runtime-side JXA window & clipboard reporter executed over persistent SSH (`osascript -l JavaScript`).
/// Emits:
/// - `S <w> <h>` once on start
/// - `W wid|pid|layer|x|y|w|h|owner|bundle;...` on window change (or keepalive every ~4 s)
/// - `C <base64>` when macOS pasteboard text changes
/// - `A 0|1` when Setup Assistant is visible
/// - `K` keepalive every 50 ms
/// - `R` periodic clean restart every ~10 min to prevent JXA CoreGraphics array retention
pub const K_WINDOW_SCRIPT: &str = r#"ObjC.import('CoreGraphics'); ObjC.import('AppKit');
ObjC.bindFunction('CGWindowListCopyWindowInfo', ['id', ['unsigned int', 'unsigned int']]);
var so = $.NSFileHandle.fileHandleWithStandardOutput;
function out(s) { so.writeData($(s + "\n").dataUsingEncoding($.NSUTF8StringEncoding)); }
try {
  var dir = ObjC.unwrap($.NSHomeDirectory()) + "/Library/Application Support/WSM", png = dir + "/backdrop.png";
  var fm = $.NSFileManager.defaultManager;
  fm.createDirectoryAtPathWithIntermediateDirectoriesAttributesError(dir, true, $(), null);
  if (!fm.fileExistsAtPath(png)) {
    var rep = $.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(
      null, 8, 8, 8, 3, false, false, "NSDeviceRGBColorSpace", 0, 0);
    var c = $.NSColor.colorWithDeviceRedGreenBlueAlpha(18/255, 20/255, 22/255, 1);
    for (var y = 0; y < 8; y++) for (var x = 0; x < 8; x++) rep.setColorAtXY(c, x, y);
    rep.representationUsingTypeProperties(4, $()).writeToFileAtomically(png, true);
  }
  var u = $.NSURL.fileURLWithPath(png), ws = $.NSWorkspace.sharedWorkspace, sc = $.NSScreen.mainScreen;
  var cur = ws.desktopImageURLForScreen(sc);
  if (!cur || cur.isNil() || ObjC.unwrap(cur.path) != png) ws.setDesktopImageURLForScreenOptionsError(u, sc, $(), null);
} catch (e) {}
var f = $.NSScreen.mainScreen.frame;
out("S " + Math.round(f.size.width) + " " + Math.round(f.size.height));
var skip = {"Window Server":1,"Dock":1,"SystemUIServer":1,"Control Center":1,"Spotlight":1,
  "Notification Center":1,"NotificationCenter":1,"WindowManager":1,"Wallpaper":1,"loginwindow":1,
  "TextInputMenuAgent":1,"TextInputSwitcher":1,"universalAccessAuthWarn":1,"CursorUIViewService":1,
  "KeyboardSetupAssistant":1,"Installer Progress":1};
var bundles = {};
function bid(pid) {
  if (bundles[pid] !== undefined) return bundles[pid];
  var a = $.NSRunningApplication.runningApplicationWithProcessIdentifier(pid);
  var b = (a && a.bundleIdentifier && !a.bundleIdentifier.isNil()) ? ObjC.unwrap(a.bundleIdentifier) : "";
  if (a && a.executableURL && !a.executableURL.isNil() && ObjC.unwrap(a.executableURL.lastPathComponent) === "talagentd") b = "__BSM_RESTORE_PLACEHOLDER__";
  if (b) bundles[pid] = b; return b;
}
var last = "", n = 0, lastSetup = null, iter = 0;
var pb = $.NSPasteboard.generalPasteboard, pbKey = null, pbTick = 0;
function pbText() { var t = pb.stringForType("public.utf8-plain-text"); return (t && !t.isNil()) ? t : null; }
(function () { var t = pbText(); pbKey = t ? t.length + ":" + t.hash : ""; })();
while (true) {
  if (++pbTick % 6 == 0) {
    var t = pbText(), key = t ? t.length + ":" + t.hash : "";
    if (key != pbKey) {
      pbKey = key;
      if (t && t.length > 0 && t.length < 1000000)
        out("C " + ObjC.unwrap(t.dataUsingEncoding($.NSUTF8StringEncoding).base64EncodedStringWithOptions(0)));
    }
  }
  var info = $.CGWindowListCopyWindowInfo(1 | 16, 0), l = [];
  if (info && !info.isNil()) { l = ObjC.deepUnwrap(info) || []; info.release; }
  var r = [], setup = false;
  for (var i = l.length - 1; i >= 0; i--) {
    var w = l[i], L = w.kCGWindowLayer, o = w.kCGWindowOwnerName || "";
    if (L >= 0 && L < 500 && w.kCGWindowAlpha !== 0 &&
        (o === "Setup Assistant" || o === "SetupAssistantSpringboard")) setup = true;
    if (L < 0 || L >= 500 || L == 20 || L == 24 || L == 25) continue;
    if (skip[o] || w.kCGWindowAlpha === 0) continue;
    var b = w.kCGWindowBounds;
    if (b.Width < 24 || b.Height < 16) continue;
    if (b.Width > 2 * f.size.width || b.Height > 2 * f.size.height) continue;
    var bundle = bid(w.kCGWindowOwnerPID);
    if (bundle === "__BSM_RESTORE_PLACEHOLDER__") continue;
    r.push([w.kCGWindowNumber, w.kCGWindowOwnerPID, L, Math.round(b.X), Math.round(b.Y),
            Math.round(b.Width), Math.round(b.Height), o.replace(/[|;]/g, " "), bundle].join("|"));
  }
  if (setup !== lastSetup) { out("A " + (setup ? "1" : "0")); lastSetup = setup; }
  var s = r.join(";");
  if (s != last || ++n % 80 == 0) { out("W " + s); last = s; } else out("K");
  if (++iter >= 12000) { out("R"); break; }
  delay(0.05);
}
"#;

/// Single parsed macOS window from `K_WINDOW_SCRIPT`'s `W ...` line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuestWindow {
    pub wid: u64,
    pub pid: u32,
    pub layer: i32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub owner: String,
    pub bundle_id: String,
}

impl GuestWindow {
    pub fn is_app_layer(&self) -> bool {
        self.layer == 0
    }
}

/// Parses `wid|pid|layer|x|y|w|h|owner|bundle;...` (with or without leading `"W "`).
pub fn parse_window_list_line(line: &str) -> Vec<GuestWindow> {
    let body = line.strip_prefix("W ").unwrap_or(line).trim();
    if body.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for entry in body.split(';') {
        let parts: Vec<&str> = entry.split('|').collect();
        if parts.len() < 8 {
            continue;
        }
        let Ok(wid) = parts[0].parse::<u64>() else {
            continue;
        };
        let Ok(pid) = parts[1].parse::<u32>() else {
            continue;
        };
        let Ok(layer) = parts[2].parse::<i32>() else {
            continue;
        };
        let Ok(x) = parts[3].parse::<i32>() else {
            continue;
        };
        let Ok(y) = parts[4].parse::<i32>() else {
            continue;
        };
        let Ok(width) = parts[5].parse::<i32>() else {
            continue;
        };
        let Ok(height) = parts[6].parse::<i32>() else {
            continue;
        };
        if width <= 0 || height <= 0 || width > 8192 || height > 8192 {
            continue;
        }
        out.push(GuestWindow {
            wid,
            pid,
            layer,
            x,
            y,
            width,
            height,
            owner: parts[7].to_string(),
            bundle_id: parts.get(8).copied().unwrap_or_default().to_string(),
        });
    }
    out
}

/// Parses BSD `ps -o etime=` (`mm:ss`, `hh:mm:ss`, or `days-hh:mm:ss`).
pub fn desktop_elapsed_seconds(text: &str) -> Option<i64> {
    let s = text.trim();
    let mut days: i64 = 0;
    let mut total: i64 = 0;
    let mut value: i64 = 0;
    let mut colons = 0;
    let mut digits = false;
    let mut has_days = false;

    for b in s.bytes() {
        if b.is_ascii_digit() {
            value = value * 10 + (b - b'0') as i64;
            digits = true;
            if value > 1_000_000 {
                return None;
            }
        } else if b == b'-' && digits && !has_days && colons == 0 {
            days = value;
            value = 0;
            digits = false;
            has_days = true;
        } else if b == b':' && digits && colons < 2 {
            total = (total + value) * 60;
            value = 0;
            digits = false;
            colons += 1;
        } else {
            return None;
        }
    }
    if !digits || colons == 0 || (has_days && colons != 2) || value >= 60 {
        return None;
    }
    Some(days * 86_400 + total + value)
}

/// POSIX single-quote escaping safe for passing arbitrary app paths/names to macOS `/bin/zsh`.
pub fn guest_shell_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('\'');
    for ch in value.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Shell command executed inside macOS guest to probe desktop readiness.
pub fn desktop_probe_command() -> &'static str {
    "P=$(pgrep -x UserAccountUpdater | head -n 1); \
     if [ -n \"$P\" ]; then printf 'UAU %s ' \"$P\"; ps -p \"$P\" -o etime=; \
     elif [ \"$(stat -f %Su /dev/console)\" = wsm ]; then \
     pgrep -x Dock >/dev/null || launchctl kickstart gui/$(id -u)/com.apple.Dock.agent 2>/dev/null; \
     pgrep -x Finder >/dev/null || launchctl kickstart gui/$(id -u)/com.apple.Finder 2>/dev/null; \
     if pgrep -x Dock >/dev/null && pgrep -x Finder >/dev/null; then echo READY; else echo BOOTING; fi; \
     elif [ \"$(stat -f %Su /dev/console)\" = root ] && L=$(pgrep -x loginwindow | tail -n 1) && [ -n \"$L\" ]; then \
     printf 'LOGIN '; ps -p \"$L\" -o etime=; \
     else echo BOOTING; fi"
}

/// Shell command opening a macOS app by path, bundle identifier, or display name.
pub fn gui_open_command(app: &str) -> String {
    let trimmed = app.trim_start_matches('-');
    let safe_app = if trimmed.is_empty() { app } else { trimmed };
    let opt = if safe_app.contains('/') {
        "-- "
    } else if safe_app.contains('.') {
        "-b "
    } else {
        "-a "
    };
    format!(
        "sudo -n /bin/launchctl asuser $(id -u) /usr/bin/sudo -n -u \"$(id -un)\" /usr/bin/open {opt}{}",
        guest_shell_quote(safe_app)
    )
}

/// Bounded recovery command for a wedged macOS `UserAccountUpdater` process.
pub fn recover_runtime_account_command(pid: u32) -> String {
    let id = format!(
        "[ \"$(ps -p {pid} -o comm=)\" = /System/Library/CoreServices/UserAccountUpdater ]"
    );
    format!(
        "{id} || exit 1; M=/private/var/run/bsm-uau-{pid}.recovered; \
         [ ! -e \"$M\" ] || exit 0; sudo -n touch \"$M\" || exit 1; \
         sudo -n pkill -TERM -x IndexSettings 2>/dev/null; \
         sudo -n pkill -TERM -x languageassetd 2>/dev/null; \
         sudo -n kill -TERM {pid}; sleep 2; {id} && sudo -n kill -KILL {pid}; true"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_window_list_and_ignores_invalid_entries() {
        let line = "W 101|55|0|100|80|1200|700|Safari|com.apple.Safari;bad;202|56|101|10|10|200|300|Finder|com.apple.finder";
        let wins = parse_window_list_line(line);
        assert_eq!(wins.len(), 2);
        assert_eq!(wins[0].wid, 101);
        assert_eq!(wins[0].bundle_id, "com.apple.Safari");
        assert!(wins[0].is_app_layer());
        assert!(!wins[1].is_app_layer());
    }

    #[test]
    fn parses_bsd_etime_formats() {
        assert_eq!(desktop_elapsed_seconds("04:12"), Some(252));
        assert_eq!(desktop_elapsed_seconds("01:02:03"), Some(3723));
        assert_eq!(desktop_elapsed_seconds("2-03:04:05"), Some(183_845));
        assert_eq!(desktop_elapsed_seconds("04:99"), None);
        assert_eq!(desktop_elapsed_seconds("nope"), None);
    }

    #[test]
    fn shell_quote_and_open_command_handle_spaces_and_quotes() {
        assert_eq!(guest_shell_quote("It's App"), "'It'\\''s App'");
        assert!(gui_open_command("com.apple.Safari").contains("-b 'com.apple.Safari'"));
        assert!(gui_open_command("Xcode").contains("-a 'Xcode'"));
        assert!(gui_open_command("/Applications/My App.app").contains("'/Applications/My App.app'"));
    }
}
