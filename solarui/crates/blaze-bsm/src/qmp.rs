//! QMP UNIX domain socket client and USB HID input cadence controller
//! (ported from WSM `qmp_unix.cpp` and `input_batches.hpp`).

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Persistent connection to a QEMU Machine Protocol (QMP) UNIX domain socket.
pub struct QmpSession {
    primary: PathBuf,
    fallback: Option<PathBuf>,
    reader: Option<BufReader<UnixStream>>,
    writer: Option<UnixStream>,
    timeout: Duration,
}

impl QmpSession {
    pub fn new(primary: PathBuf, fallback: Option<PathBuf>) -> Self {
        Self {
            primary,
            fallback,
            reader: None,
            writer: None,
            timeout: Duration::from_secs(3),
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn disconnect(&mut self) {
        self.reader = None;
        self.writer = None;
    }

    fn connect_one(&mut self, path: &Path) -> Result<()> {
        let stream = UnixStream::connect(path)
            .with_context(|| format!("failed to connect to QMP socket {}", path.display()))?;
        stream.set_read_timeout(Some(self.timeout))?;
        stream.set_write_timeout(Some(self.timeout))?;
        let read_clone = stream.try_clone()?;
        let mut reader = BufReader::new(read_clone);
        let mut writer = stream;

        // 1. Read QMP greeting line (`{"QMP": ...}`).
        let mut greeting = String::new();
        let n = reader.read_line(&mut greeting)?;
        if n == 0 || !greeting.contains("\"QMP\"") {
            bail!("unexpected QMP greeting: {}", greeting.trim());
        }

        // 2. Negotiate capabilities (`qmp_capabilities`).
        writer.write_all(b"{\"execute\":\"qmp_capabilities\"}\n")?;
        writer.flush()?;
        let resp = read_reply_line(&mut reader)?;
        if resp.contains("\"error\"") {
            bail!("qmp_capabilities rejected: {}", resp.trim());
        }

        self.reader = Some(reader);
        self.writer = Some(writer);
        Ok(())
    }

    pub fn ensure_connected(&mut self) -> Result<()> {
        if self.reader.is_some() && self.writer.is_some() {
            return Ok(());
        }
        let primary = self.primary.clone();
        if self.connect_one(&primary).is_ok() {
            return Ok(());
        }
        if let Some(fb) = self.fallback.clone() {
            return self.connect_one(&fb);
        }
        self.connect_one(&primary)
    }

    /// Executes a raw QMP JSON command, skipping asynchronous `{"event": ...}` lines.
    pub fn execute_raw(&mut self, cmd_json: &str) -> Result<Value> {
        let mut last_err = None;
        for _attempt in 0..2 {
            if let Err(e) = self.ensure_connected() {
                last_err = Some(e);
                continue;
            }
            let send_res = (|| -> Result<String> {
                let w = self.writer.as_mut().unwrap();
                w.write_all(cmd_json.as_bytes())?;
                if !cmd_json.ends_with('\n') {
                    w.write_all(b"\n")?;
                }
                w.flush()?;
                let r = self.reader.as_mut().unwrap();
                read_reply_line(r)
            })();
            match send_res {
                Ok(line) => {
                    let v: Value = serde_json::from_str(&line)
                        .with_context(|| format!("invalid QMP reply JSON: {line}"))?;
                    if let Some(err) = v.get("error") {
                        bail!("QMP error: {err}");
                    }
                    return Ok(v);
                }
                Err(e) => {
                    self.disconnect();
                    last_err = Some(e);
                }
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow::anyhow!("QMP command failed")))
    }

    pub fn query_status(&mut self) -> Result<Value> {
        self.execute_raw("{\"execute\":\"query-status\"}")
    }

    pub fn stop_vm(&mut self) -> Result<()> {
        let _ = self.execute_raw("{\"execute\":\"stop\"}")?;
        Ok(())
    }

    pub fn cont_vm(&mut self) -> Result<()> {
        let _ = self.execute_raw("{\"execute\":\"cont\"}")?;
        Ok(())
    }

    pub fn system_powerdown(&mut self) -> Result<()> {
        let _ = self.execute_raw("{\"execute\":\"system_powerdown\"}")?;
        Ok(())
    }

    pub fn quit(&mut self) -> Result<()> {
        let _ = self.execute_raw("{\"execute\":\"quit\"}")?;
        Ok(())
    }

    pub fn screendump(&mut self, ppm_path: &Path) -> Result<()> {
        let cmd = json!({
            "execute": "screendump",
            "arguments": { "filename": ppm_path.to_string_lossy() }
        });
        let _ = self.execute_raw(&cmd.to_string())?;
        Ok(())
    }

    pub fn send_input_events(&mut self, events_json_array_body: &str) -> Result<()> {
        let cmd = format!(
            "{{\"execute\":\"input-send-event\",\"arguments\":{{\"events\":[{events_json_array_body}]}}}}"
        );
        let _ = self.execute_raw(&cmd)?;
        Ok(())
    }

    pub fn send_mouse_click(&mut self, abs_x: i32, abs_y: i32) -> Result<()> {
        let mv = format!(
            "{{\"type\":\"abs\",\"data\":{{\"axis\":\"x\",\"value\":{abs_x}}}}},{{\"type\":\"abs\",\"data\":{{\"axis\":\"y\",\"value\":{abs_y}}}}}"
        );
        self.send_input_events(&mv)?;
        self.send_input_events("{\"type\":\"btn\",\"data\":{\"down\":true,\"button\":\"left\"}}")?;
        std::thread::sleep(Duration::from_millis(25));
        self.send_input_events("{\"type\":\"btn\",\"data\":{\"down\":false,\"button\":\"left\"}}")?;
        Ok(())
    }

    pub fn type_ascii_text(&mut self, text: &str, delay_ms: u64) -> Result<()> {
        for ch in text.chars() {
            let (qcode, shift) = match ascii_char_to_qcode(ch) {
                Some(v) => v,
                None => continue,
            };
            if shift {
                self.send_input_events(
                    "{\"type\":\"key\",\"data\":{\"down\":true,\"key\":{\"type\":\"qcode\",\"data\":\"shift\"}}}",
                )?;
            }
            self.send_input_events(&format!(
                "{{\"type\":\"key\",\"data\":{{\"down\":true,\"key\":{{\"type\":\"qcode\",\"data\":\"{qcode}\"}}}}}}"
            ))?;
            std::thread::sleep(Duration::from_millis(delay_ms.max(4)));
            self.send_input_events(&format!(
                "{{\"type\":\"key\",\"data\":{{\"down\":false,\"key\":{{\"type\":\"qcode\",\"data\":\"{qcode}\"}}}}}}"
            ))?;
            if shift {
                self.send_input_events(
                    "{\"type\":\"key\",\"data\":{\"down\":false,\"key\":{\"type\":\"qcode\",\"data\":\"shift\"}}}",
                )?;
            }
            std::thread::sleep(Duration::from_millis(delay_ms.max(4)));
        }
        Ok(())
    }
}

fn read_reply_line(reader: &mut BufReader<UnixStream>) -> Result<String> {
    for _ in 0..128 {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            bail!("QMP socket closed unexpectedly");
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.contains("\"event\"") && !trimmed.contains("\"return\"") && !trimmed.contains("\"error\"") {
            continue;
        }
        return Ok(trimmed.to_string());
    }
    bail!("too many asynchronous QMP events before command reply")
}

/// Maps printable ASCII + `\n` + `\t` to QEMU `(qcode, needs_shift)` for Recovery typing.
pub fn ascii_char_to_qcode(c: char) -> Option<(&'static str, bool)> {
    match c {
        'a' => Some(("a", false)), 'A' => Some(("a", true)),
        'b' => Some(("b", false)), 'B' => Some(("b", true)),
        'c' => Some(("c", false)), 'C' => Some(("c", true)),
        'd' => Some(("d", false)), 'D' => Some(("d", true)),
        'e' => Some(("e", false)), 'E' => Some(("e", true)),
        'f' => Some(("f", false)), 'F' => Some(("f", true)),
        'g' => Some(("g", false)), 'G' => Some(("g", true)),
        'h' => Some(("h", false)), 'H' => Some(("h", true)),
        'i' => Some(("i", false)), 'I' => Some(("i", true)),
        'j' => Some(("j", false)), 'J' => Some(("j", true)),
        'k' => Some(("k", false)), 'K' => Some(("k", true)),
        'l' => Some(("l", false)), 'L' => Some(("l", true)),
        'm' => Some(("m", false)), 'M' => Some(("m", true)),
        'n' => Some(("n", false)), 'N' => Some(("n", true)),
        'o' => Some(("o", false)), 'O' => Some(("o", true)),
        'p' => Some(("p", false)), 'P' => Some(("p", true)),
        'q' => Some(("q", false)), 'Q' => Some(("q", true)),
        'r' => Some(("r", false)), 'R' => Some(("r", true)),
        's' => Some(("s", false)), 'S' => Some(("s", true)),
        't' => Some(("t", false)), 'T' => Some(("t", true)),
        'u' => Some(("u", false)), 'U' => Some(("u", true)),
        'v' => Some(("v", false)), 'V' => Some(("v", true)),
        'w' => Some(("w", false)), 'W' => Some(("w", true)),
        'x' => Some(("x", false)), 'X' => Some(("x", true)),
        'y' => Some(("y", false)), 'Y' => Some(("y", true)),
        'z' => Some(("z", false)), 'Z' => Some(("z", true)),
        '0' => Some(("0", false)), ')' => Some(("0", true)),
        '1' => Some(("1", false)), '!' => Some(("1", true)),
        '2' => Some(("2", false)), '@' => Some(("2", true)),
        '3' => Some(("3", false)), '#' => Some(("3", true)),
        '4' => Some(("4", false)), '$' => Some(("4", true)),
        '5' => Some(("5", false)), '%' => Some(("5", true)),
        '6' => Some(("6", false)), '^' => Some(("6", true)),
        '7' => Some(("7", false)), '&' => Some(("7", true)),
        '8' => Some(("8", false)), '*' => Some(("8", true)),
        '9' => Some(("9", false)), '(' => Some(("9", true)),
        ' ' => Some(("spc", false)),
        '\n' => Some(("ret", false)),
        '\t' => Some(("tab", false)),
        '-' => Some(("minus", false)), '_' => Some(("minus", true)),
        '=' => Some(("equal", false)), '+' => Some(("equal", true)),
        '[' => Some(("bracket_left", false)), '{' => Some(("bracket_left", true)),
        ']' => Some(("bracket_right", false)), '}' => Some(("bracket_right", true)),
        '\\' => Some(("backslash", false)), '|' => Some(("backslash", true)),
        ';' => Some(("semicolon", false)), ':' => Some(("semicolon", true)),
        '\'' => Some(("apostrophe", false)), '"' => Some(("apostrophe", true)),
        '`' => Some(("grave_accent", false)), '~' => Some(("grave_accent", true)),
        ',' => Some(("comma", false)), '<' => Some(("comma", true)),
        '.' => Some(("dot", false)), '>' => Some(("dot", true)),
        '/' => Some(("slash", false)), '?' => Some(("slash", true)),
        _ => None,
    }
}

/// Extracts the QEMU `qcode` value inside a serialized event JSON string, if present.
pub fn input_key_code(events: &str) -> Option<&str> {
    let qt = events.find("\"qcode\"")?;
    let data = events[qt..].find("\"data\":\"")? + qt + 8;
    let end = events[data..].find('"')? + data;
    Some(&events[data..end])
}

/// Generates QMP events releasing all mouse buttons and held/modifier keys (prevents stuck input).
pub fn released_input_events(held_keys: &BTreeSet<String>) -> String {
    let mut parts: Vec<String> = ["left", "right", "middle"]
        .into_iter()
        .map(|b| format!("{{\"type\":\"btn\",\"data\":{{\"down\":false,\"button\":\"{b}\"}}}}"))
        .collect();
    let mut keys: BTreeSet<&str> = held_keys.iter().map(String::as_str).collect();
    for k in [
        "shift", "shift_r", "ctrl", "ctrl_r", "meta_l", "meta_r", "alt", "alt_r",
    ] {
        keys.insert(k);
    }
    for k in keys {
        parts.push(format!(
            "{{\"type\":\"key\",\"data\":{{\"down\":false,\"key\":{{\"type\":\"qcode\",\"data\":\"{k}\"}}}}}}"
        ));
    }
    parts.join(",")
}

/// Input batch item mirroring WSM's `M` (move), `E` (event), and `W` (wheel) prefixes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputQueueItem {
    Move(String),
    Event(String),
    Wheel(String),
}

/// Coalesces pointer moves, keeps press/release in separate HID reports, merges Shift around
/// sideways wheel notches, and emits at most 1 wheel notch per report so macOS scrolls crisply.
pub fn synchronized_input_batches(items: &[InputQueueItem]) -> Vec<String> {
    let shift_up =
        "{\"type\":\"key\",\"data\":{\"down\":false,\"key\":{\"type\":\"qcode\",\"data\":\"shift\"}}}";
    let shift_down =
        "{\"type\":\"key\",\"data\":{\"down\":true,\"key\":{\"type\":\"qcode\",\"data\":\"shift\"}}}";

    let mut batches: Vec<String> = Vec::new();
    let mut movement: Option<&str> = None;
    let mut i = 0;

    while i < items.len() {
        match &items[i] {
            InputQueueItem::Move(m) => {
                movement = Some(m.as_str());
                i += 1;
            }
            InputQueueItem::Event(ev) => {
                if ev == shift_up
                    && i + 1 < items.len()
                    && matches!(&items[i + 1], InputQueueItem::Event(next) if next == shift_down)
                {
                    i += 2;
                    continue;
                }
                if let Some(m) = movement.take() {
                    batches.push(m.to_string());
                }
                batches.push(ev.clone());
                i += 1;
            }
            InputQueueItem::Wheel(w) => {
                if let Some(m) = movement.take() {
                    batches.push(m.to_string());
                }
                batches.push(w.clone());
                i += 1;
            }
        }
    }
    if let Some(m) = movement {
        batches.push(m.to_string());
    }
    batches
}

/// Paces bursts so QEMU's USB HID poll queue never overflows or coalesces distinct transitions.
#[derive(Debug, Default)]
pub struct InputCadence {
    pub keyboard_due_ms: i64,
    pub pointer_due_ms: i64,
    pub wheel_due_ms: i64,
}

impl InputCadence {
    pub fn interval_ms(events: &str) -> i64 {
        if let Some(key) = input_key_code(events) {
            let extended = matches!(
                key,
                "ctrl_r"
                    | "alt_r"
                    | "meta_l"
                    | "meta_r"
                    | "insert"
                    | "delete"
                    | "home"
                    | "end"
                    | "pgup"
                    | "pgdn"
                    | "left"
                    | "right"
                    | "up"
                    | "down"
                    | "kp_divide"
            );
            return if extended { 3 } else { 2 };
        }
        if Self::is_wheel(events) {
            return 4;
        }
        if events.contains("\"down\"") {
            3
        } else {
            0
        }
    }

    pub fn is_wheel(events: &str) -> bool {
        events.contains("\"wheel-")
            && input_key_code(events).is_none()
            && !events.contains("\"left\"")
            && !events.contains("\"right\"")
            && !events.contains("\"middle\"")
    }

    pub fn wait_ms(&self, events: &str, now_ms: i64) -> i64 {
        if Self::interval_ms(events) == 0 {
            return 0;
        }
        let is_key = input_key_code(events).is_some();
        let mut due = if is_key {
            self.keyboard_due_ms
        } else {
            self.pointer_due_ms
        };
        if Self::is_wheel(events) && self.keyboard_due_ms > due {
            due = self.keyboard_due_ms;
        }
        if is_key && self.wheel_due_ms > due {
            due = self.wheel_due_ms;
        }
        (due - now_ms).max(0)
    }

    pub fn delivered(&mut self, events: &str, now_ms: i64) {
        let gap = Self::interval_ms(events);
        if gap == 0 {
            return;
        }
        if input_key_code(events).is_some() {
            self.keyboard_due_ms = now_ms + gap;
        } else {
            self.pointer_due_ms = now_ms + gap;
        }
        if Self::is_wheel(events) {
            self.wheel_due_ms = now_ms + gap;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn qmp_session_handshake_skips_async_events() {
        let tmp = tempfile::tempdir().unwrap();
        let sock = tmp.path().join("qmp.sock");
        let listener = UnixListener::bind(&sock).unwrap();

        let server = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            conn.write_all(b"{\"QMP\":{\"version\":{\"qemu\":{\"major\":11}},\"capabilities\":[]}}\n")
                .unwrap();
            let mut r = BufReader::new(conn.try_clone().unwrap());
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            assert!(line.contains("qmp_capabilities"));
            conn.write_all(b"{\"return\":{}}\n").unwrap();

            line.clear();
            r.read_line(&mut line).unwrap();
            assert!(line.contains("query-status"));
            conn.write_all(b"{\"event\":\"RESUME\",\"timestamp\":{\"seconds\":1,\"microseconds\":0}}\n")
                .unwrap();
            conn.write_all(b"{\"return\":{\"running\":true,\"status\":\"running\"}}\n")
                .unwrap();
        });

        let mut sess = QmpSession::new(sock, None);
        let status = sess.query_status().unwrap();
        assert_eq!(status["return"]["running"], true);
        server.join().unwrap();
    }

    #[test]
    fn input_batches_coalesce_moves_and_merge_shift() {
        let su = "{\"type\":\"key\",\"data\":{\"down\":false,\"key\":{\"type\":\"qcode\",\"data\":\"shift\"}}}";
        let sd = "{\"type\":\"key\",\"data\":{\"down\":true,\"key\":{\"type\":\"qcode\",\"data\":\"shift\"}}}";
        let items = vec![
            InputQueueItem::Move("m1".into()),
            InputQueueItem::Move("m2".into()),
            InputQueueItem::Event(sd.into()),
            InputQueueItem::Wheel("w1".into()),
            InputQueueItem::Event(su.into()),
            InputQueueItem::Event(sd.into()),
            InputQueueItem::Wheel("w2".into()),
            InputQueueItem::Event(su.into()),
        ];
        let batches = synchronized_input_batches(&items);
        assert_eq!(batches, vec!["m2", sd, "w1", "w2", su]);
    }

    #[test]
    fn input_cadence_paces_keys_and_wheel() {
        let mut c = InputCadence::default();
        let a_ev = "{\"type\":\"key\",\"data\":{\"down\":true,\"key\":{\"type\":\"qcode\",\"data\":\"a\"}}}";
        let w_ev = "{\"type\":\"btn\",\"data\":{\"down\":true,\"button\":\"wheel-up\"}}";
        assert_eq!(InputCadence::interval_ms(a_ev), 2);
        assert_eq!(InputCadence::interval_ms(w_ev), 4);
        c.delivered(a_ev, 100);
        assert_eq!(c.wait_ms(w_ev, 101), 1);
        c.delivered(w_ev, 102);
        assert_eq!(c.wait_ms(a_ev, 103), 3);
    }
}
