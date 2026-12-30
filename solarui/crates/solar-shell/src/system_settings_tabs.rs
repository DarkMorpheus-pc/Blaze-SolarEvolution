use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Box as GtkBox, Button, Entry, Image, Label, Orientation, PasswordEntry, Switch,
};
use solar_common::{t, ui_lang};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::process::Command;
use std::rc::Rc;

use crate::living_flow::{FluidCloud, FluidCloudTone};
use crate::settings_gui::build_page_header;

// =============================================================================
// Data Models & Pure Parsers
// =============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetworkRow {
    pub in_use: bool,
    pub ssid: String,
    pub signal: u8,
    pub security: String,
    pub bssid: String,
    pub is_saved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveConnRow {
    pub name: String,
    pub conn_type: String,
    pub device: String,
    pub state: String,
    pub ipv4: String,
}

#[derive(Debug, Clone, Default)]
pub struct WifiHardwareSnapshot {
    pub has_wifi_adapter: bool,
    pub radio_enabled: bool,
    pub wifi_device: String,
    pub active_connections: Vec<ActiveConnRow>,
    pub networks: Vec<WifiNetworkRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtDeviceRow {
    pub mac: String,
    pub name: String,
    pub paired: bool,
    pub connected: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BtControllerSnapshot {
    pub available: bool,
    pub powered: bool,
    pub alias: String,
    pub mac: String,
    pub devices: Vec<BtDeviceRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateTimeStatus {
    pub timezone: String,
    pub ntp_enabled: bool,
    pub ntp_synced: bool,
    pub local_rtc: bool,
    pub clock_24h: bool,
}

impl Default for DateTimeStatus {
    fn default() -> Self {
        Self {
            timezone: "UTC".to_string(),
            ntp_enabled: true,
            ntp_synced: false,
            local_rtc: false,
            clock_24h: true,
        }
    }
}

/// Split an `nmcli -t` terse line while preserving escaped `\:` and `\\` characters.
pub fn split_nmcli_terse(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(&next) = chars.peek() {
                if next == ':' || next == '\\' {
                    cur.push(next);
                    chars.next();
                    continue;
                }
            }
            cur.push(ch);
        } else if ch == ':' {
            fields.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    fields.push(cur);
    fields
}

/// Parse `nmcli -t -f IN-USE,SSID,SIGNAL,SECURITY,BSSID dev wifi list` output.
pub fn parse_nmcli_wifi_list(raw: &str, saved_ssids: &HashSet<String>) -> Vec<WifiNetworkRow> {
    let mut by_ssid: HashMap<String, WifiNetworkRow> = HashMap::new();

    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let parts = split_nmcli_terse(line);
        if parts.len() < 4 {
            continue;
        }
        let in_use = parts[0].trim() == "*";
        let ssid = parts[1].trim().to_string();
        if ssid.is_empty() {
            continue;
        }
        let signal = parts[2].trim().parse::<u8>().unwrap_or(0).min(100);
        let security_raw = parts[3].trim();
        let security = if security_raw == "--" {
            String::new()
        } else {
            security_raw.to_string()
        };
        let bssid = parts.get(4).map(|s| s.trim().to_string()).unwrap_or_default();
        let is_saved = in_use || saved_ssids.contains(&ssid);

        let candidate = WifiNetworkRow {
            in_use,
            ssid: ssid.clone(),
            signal,
            security,
            bssid,
            is_saved,
        };

        match by_ssid.get(&ssid) {
            Some(existing) => {
                let replace = (candidate.in_use && !existing.in_use)
                    || (candidate.in_use == existing.in_use && candidate.signal > existing.signal);
                if replace {
                    by_ssid.insert(ssid, candidate);
                }
            }
            None => {
                by_ssid.insert(ssid, candidate);
            }
        }
    }

    let mut rows: Vec<WifiNetworkRow> = by_ssid.into_values().collect();
    rows.sort_by(|a, b| {
        b.in_use
            .cmp(&a.in_use)
            .then_with(|| b.is_saved.cmp(&a.is_saved))
            .then_with(|| b.signal.cmp(&a.signal))
            .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });
    rows
}

/// Parse `nmcli -t -f NAME,TYPE,DEVICE,STATE connection show --active` output.
pub fn parse_nmcli_active_connections(raw: &str) -> Vec<ActiveConnRow> {
    let mut rows = Vec::new();
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let parts = split_nmcli_terse(line);
        if parts.len() < 4 {
            continue;
        }
        let conn_type = parts[1].trim().to_string();
        if conn_type == "loopback" || conn_type == "bridge" {
            continue;
        }
        rows.push(ActiveConnRow {
            name: parts[0].trim().to_string(),
            conn_type,
            device: parts[2].trim().to_string(),
            state: parts[3].trim().to_string(),
            ipv4: String::new(),
        });
    }
    rows
}

pub fn wifi_signal_icon(signal: u8) -> &'static str {
    if signal >= 80 {
        "network-wireless-signal-excellent-symbolic"
    } else if signal >= 55 {
        "network-wireless-signal-good-symbolic"
    } else if signal >= 30 {
        "network-wireless-signal-ok-symbolic"
    } else {
        "network-wireless-signal-weak-symbolic"
    }
}

/// Parse `bluetoothctl show` output into `(available, powered, alias, mac)`.
pub fn parse_bluetooth_controller_show(raw: &str) -> (bool, bool, String, String) {
    if raw.contains("No default controller available") {
        return (false, false, String::new(), String::new());
    }
    let mut available = false;
    let mut powered = false;
    let mut alias = String::new();
    let mut mac = String::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Controller ") {
            available = true;
            if let Some(addr) = rest.split_whitespace().next() {
                mac = addr.to_string();
            }
        } else if let Some(val) = trimmed.strip_prefix("Powered:") {
            powered = val.trim().eq_ignore_ascii_case("yes");
        } else if let Some(val) = trimmed.strip_prefix("Alias:") {
            alias = val.trim().to_string();
        } else if alias.is_empty() {
            if let Some(val) = trimmed.strip_prefix("Name:") {
                alias = val.trim().to_string();
            }
        }
    }

    (available, powered, alias, mac)
}

fn parse_bt_device_lines(raw: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Device ") {
            let mut split = rest.splitn(2, ' ');
            let mac = split.next().unwrap_or("").trim();
            let name = split.next().unwrap_or("").trim();
            if mac.len() == 17 && mac.chars().filter(|&c| c == ':').count() == 5 {
                let display_name = if name.is_empty() { mac } else { name };
                out.push((mac.to_uppercase(), display_name.to_string()));
            }
        }
    }
    out
}

/// Merge `bluetoothctl devices`, `devices Paired`, and `devices Connected` into sorted rows.
pub fn parse_bluetooth_devices(
    all_raw: &str,
    paired_raw: &str,
    connected_raw: &str,
) -> Vec<BtDeviceRow> {
    let mut map: HashMap<String, BtDeviceRow> = HashMap::new();

    for (mac, name) in parse_bt_device_lines(all_raw) {
        map.entry(mac.clone()).or_insert(BtDeviceRow {
            mac,
            name,
            paired: false,
            connected: false,
        });
    }
    for (mac, name) in parse_bt_device_lines(paired_raw) {
        let entry = map.entry(mac.clone()).or_insert(BtDeviceRow {
            mac,
            name: name.clone(),
            paired: true,
            connected: false,
        });
        entry.paired = true;
        if entry.name == entry.mac && !name.is_empty() {
            entry.name = name;
        }
    }
    for (mac, name) in parse_bt_device_lines(connected_raw) {
        let entry = map.entry(mac.clone()).or_insert(BtDeviceRow {
            mac,
            name: name.clone(),
            paired: true,
            connected: true,
        });
        entry.connected = true;
        entry.paired = true;
        if entry.name == entry.mac && !name.is_empty() {
            entry.name = name;
        }
    }

    let mut rows: Vec<BtDeviceRow> = map.into_values().collect();
    rows.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.paired.cmp(&a.paired))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    rows
}

/// Parse locale-independent `timedatectl show` KEY=VALUE output.
pub fn parse_timedatectl_show(raw: &str) -> DateTimeStatus {
    let mut st = DateTimeStatus::default();
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            match k.trim() {
                "Timezone" => {
                    if !v.trim().is_empty() {
                        st.timezone = v.trim().to_string();
                    }
                }
                "NTP" => st.ntp_enabled = v.trim().eq_ignore_ascii_case("yes"),
                "NTPSynchronized" => st.ntp_synced = v.trim().eq_ignore_ascii_case("yes"),
                "LocalRTC" => st.local_rtc = v.trim().eq_ignore_ascii_case("yes"),
                _ => {}
            }
        }
    }
    st
}

/// Fallback parser for human-readable `timedatectl status` output.
pub fn parse_timedatectl_status(raw: &str) -> DateTimeStatus {
    let mut st = DateTimeStatus::default();
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("Time zone") {
                if let Some(tz) = val.split_whitespace().next() {
                    if !tz.is_empty() {
                        st.timezone = tz.to_string();
                    }
                }
            } else if key.eq_ignore_ascii_case("NTP service") {
                st.ntp_enabled = val.eq_ignore_ascii_case("active");
            } else if key.eq_ignore_ascii_case("System clock synchronized") {
                st.ntp_synced = val.eq_ignore_ascii_case("yes");
            } else if key.eq_ignore_ascii_case("RTC in local TZ") {
                st.local_rtc = val.eq_ignore_ascii_case("yes");
            }
        }
    }
    st
}

/// Validate `YYYY-MM-DD` and `HH:MM` (or `HH:MM:SS`) manual time strings.
pub fn validate_manual_datetime(date: &str, time: &str) -> Result<String, &'static str> {
    let d = date.trim();
    let t_str = time.trim();

    let d_parts: Vec<&str> = d.split('-').collect();
    if d_parts.len() != 3 || d_parts[0].len() != 4 || d_parts[1].len() != 2 || d_parts[2].len() != 2
    {
        return Err("date_format");
    }
    let year = d_parts[0].parse::<u32>().map_err(|_| "date_format")?;
    let month = d_parts[1].parse::<u32>().map_err(|_| "date_format")?;
    let day = d_parts[2].parse::<u32>().map_err(|_| "date_format")?;
    if !(1970..=2199).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return Err("date_range");
    }

    let t_parts: Vec<&str> = t_str.split(':').collect();
    if t_parts.len() != 2 && t_parts.len() != 3 {
        return Err("time_format");
    }
    let hour = t_parts[0].parse::<u32>().map_err(|_| "time_format")?;
    let min = t_parts[1].parse::<u32>().map_err(|_| "time_format")?;
    let sec = if t_parts.len() == 3 {
        t_parts[2].parse::<u32>().map_err(|_| "time_format")?
    } else {
        0
    };
    if hour > 23 || min > 59 || sec > 59 {
        return Err("time_range");
    }

    Ok(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        year, month, day, hour, min, sec
    ))
}

// =============================================================================
// System Command Backends (Always Executed Off GTK Main Thread)
// =============================================================================

fn run_cmd_stdout(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}

pub(crate) fn run_cmd_result(program: &str, args: &[&str]) -> Result<String, String> {
    match Command::new(program).args(args).env("LC_ALL", "C").output() {
        Ok(out) if out.status.success() => Ok(String::from_utf8_lossy(&out.stdout).trim().to_string()),
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            Err(if !err.is_empty() {
                err
            } else if !stdout.is_empty() {
                stdout
            } else {
                format!("{} failed ({:?})", program, out.status.code())
            })
        }
        Err(e) => Err(e.to_string()),
    }
}

pub(crate) fn run_timedatectl_privileged(args: &[&str]) -> Result<(), String> {
    if run_cmd_result("timedatectl", args).is_ok() {
        return Ok(());
    }
    let mut pk_args = Vec::with_capacity(args.len() + 1);
    pk_args.push("timedatectl");
    pk_args.extend_from_slice(args);
    run_cmd_result("pkexec", &pk_args).map(|_| ())
}

pub(crate) fn fetch_wifi_snapshot(rescan: bool) -> WifiHardwareSnapshot {
    let mut snap = WifiHardwareSnapshot::default();

    let dev_raw = run_cmd_stdout("nmcli", &["-t", "-f", "DEVICE,TYPE,STATE", "device", "status"]);
    for line in dev_raw.lines() {
        let parts = split_nmcli_terse(line);
        if parts.len() >= 2 && parts[1].trim() == "wifi" {
            snap.has_wifi_adapter = true;
            snap.wifi_device = parts[0].trim().to_string();
            break;
        }
    }

    let radio_raw = run_cmd_stdout("nmcli", &["-t", "radio", "wifi"]);
    snap.radio_enabled = radio_raw.trim().eq_ignore_ascii_case("enabled");

    let active_raw = run_cmd_stdout(
        "nmcli",
        &["-t", "-f", "NAME,TYPE,DEVICE,STATE", "connection", "show", "--active"],
    );
    let mut active = parse_nmcli_active_connections(&active_raw);
    for conn in &mut active {
        if !conn.device.is_empty() && conn.device != "--" {
            let ip_raw = run_cmd_stdout("nmcli", &["-t", "-f", "IP4.ADDRESS", "device", "show", &conn.device]);
            for line in ip_raw.lines() {
                if let Some((_, val)) = line.split_once(':') {
                    let ip = val.trim().split('/').next().unwrap_or("").trim();
                    if !ip.is_empty() {
                        conn.ipv4 = ip.to_string();
                        break;
                    }
                }
            }
        }
    }
    snap.active_connections = active;

    if snap.has_wifi_adapter && snap.radio_enabled {
        let saved_raw = run_cmd_stdout("nmcli", &["-t", "-f", "NAME,TYPE", "connection", "show"]);
        let mut saved_ssids = HashSet::new();
        for line in saved_raw.lines() {
            let parts = split_nmcli_terse(line);
            if parts.len() >= 2 && parts[1].trim() == "802-11-wireless" {
                saved_ssids.insert(parts[0].trim().to_string());
            }
        }
        let rescan_val = if rescan { "yes" } else { "no" };
        let wifi_raw = run_cmd_stdout(
            "nmcli",
            &[
                "-t",
                "-f",
                "IN-USE,SSID,SIGNAL,SECURITY,BSSID",
                "dev",
                "wifi",
                "list",
                "--rescan",
                rescan_val,
            ],
        );
        snap.networks = parse_nmcli_wifi_list(&wifi_raw, &saved_ssids);
    }

    snap
}

fn run_cmd_stdout_timeout(timeout_secs: u64, program: &str, args: &[&str]) -> String {
    let secs_str = timeout_secs.to_string();
    let mut t_args = Vec::with_capacity(args.len() + 4);
    t_args.push("-k");
    t_args.push("1");
    t_args.push(&secs_str);
    t_args.push(program);
    t_args.extend_from_slice(args);
    Command::new("timeout")
        .args(&t_args)
        .env("LC_ALL", "C")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}

fn has_sysfs_bluetooth_adapter() -> bool {
    std::fs::read_dir("/sys/class/bluetooth")
        .map(|mut rd| rd.any(|entry| entry.is_ok()))
        .unwrap_or(false)
}

pub(crate) fn fetch_bt_snapshot() -> BtControllerSnapshot {
    if !has_sysfs_bluetooth_adapter() {
        return BtControllerSnapshot::default();
    }
    let show_raw = run_cmd_stdout_timeout(2, "bluetoothctl", &["show"]);
    let (available, powered, alias, mac) = parse_bluetooth_controller_show(&show_raw);
    if !available {
        return BtControllerSnapshot::default();
    }
    let all_raw = run_cmd_stdout_timeout(2, "bluetoothctl", &["devices"]);
    let paired_raw = run_cmd_stdout_timeout(2, "bluetoothctl", &["devices", "Paired"]);
    let connected_raw = run_cmd_stdout_timeout(2, "bluetoothctl", &["devices", "Connected"]);
    let devices = parse_bluetooth_devices(&all_raw, &paired_raw, &connected_raw);
    BtControllerSnapshot {
        available,
        powered,
        alias,
        mac,
        devices,
    }
}

pub(crate) fn fetch_datetime_status() -> DateTimeStatus {
    let show_raw = run_cmd_stdout("timedatectl", &["show"]);
    let mut st = if show_raw.contains("Timezone=") {
        parse_timedatectl_show(&show_raw)
    } else {
        let status_raw = run_cmd_stdout("timedatectl", &["status"]);
        parse_timedatectl_status(&status_raw)
    };
    let fmt_raw = run_cmd_stdout(
        "gsettings",
        &["get", "org.gnome.desktop.interface", "clock-format"],
    );
    st.clock_24h = !fmt_raw.contains("12h");
    st
}

pub(crate) fn fetch_timezones_list() -> Vec<String> {
    let raw = run_cmd_stdout("timedatectl", &["list-timezones"]);
    let mut tzs: Vec<String> = raw
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    if tzs.is_empty() {
        tzs = vec![
            "Europe/Istanbul".to_string(),
            "UTC".to_string(),
            "Europe/London".to_string(),
            "Europe/Berlin".to_string(),
            "America/New_York".to_string(),
            "America/Los_Angeles".to_string(),
            "Asia/Tokyo".to_string(),
        ];
    }
    tzs
}

fn clear_box_children(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn create_icon(name: &str, size: i32) -> Image {
    let img = Image::from_icon_name(name);
    img.set_pixel_size(size);
    img.set_valign(gtk4::Align::Center);
    img.add_css_class("settings-row-icon");
    img
}

// =============================================================================
// Tab 1: Wi-Fi & Network
// =============================================================================

pub fn build_wifi_tab(fluid_cloud: FluidCloud) -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 14);
    tab.append(&build_page_header(
        t("Wi-Fi ve Ağ", "Wi-Fi & Network"),
        t(
            "Kablosuz ağları tarayın, bağlanın ve etkin sistem bağlantılarını yönetin",
            "Scan wireless networks, connect, and manage active system connections",
        ),
    ));

    // Section 1: Radio & Active Connections
    let radio_sec = GtkBox::new(Orientation::Vertical, 12);
    radio_sec.add_css_class("section-box");

    let top_row = GtkBox::new(Orientation::Horizontal, 12);
    top_row.set_valign(gtk4::Align::Center);
    top_row.append(&create_icon("network-wireless-symbolic", 20));

    let title_col = GtkBox::new(Orientation::Vertical, 2);
    title_col.set_hexpand(true);
    let r_title = Label::new(Some(t("Wi-Fi Radyosu", "Wi-Fi Radio")));
    r_title.add_css_class("section-title");
    r_title.set_halign(gtk4::Align::Start);
    let r_sub = Label::new(Some(t(
        "Ağ bağdaştırıcıları denetleniyor...",
        "Checking network adapters...",
    )));
    r_sub.add_css_class("setting-subtext");
    r_sub.set_halign(gtk4::Align::Start);
    r_sub.set_wrap(true);
    r_sub.set_xalign(0.0);
    title_col.append(&r_title);
    title_col.append(&r_sub);
    top_row.append(&title_col);

    let scan_btn = Button::with_label(t("Ağları Tara", "Scan"));
    scan_btn.add_css_class("action-btn");
    scan_btn.set_valign(gtk4::Align::Center);
    top_row.append(&scan_btn);

    let radio_switch = Switch::new();
    radio_switch.set_valign(gtk4::Align::Center);
    top_row.append(&radio_switch);

    radio_sec.append(&top_row);

    let active_hdr = Label::new(Some(t("Etkin bağlantılar", "Active connections")));
    active_hdr.add_css_class("settings-meta");
    active_hdr.set_halign(gtk4::Align::Start);
    active_hdr.set_margin_top(4);
    radio_sec.append(&active_hdr);

    let active_box = GtkBox::new(Orientation::Vertical, 8);
    radio_sec.append(&active_box);
    tab.append(&radio_sec);

    // Section 2: Nearby Wireless Networks
    let net_sec = GtkBox::new(Orientation::Vertical, 12);
    net_sec.add_css_class("section-box");

    let net_hdr_row = GtkBox::new(Orientation::Horizontal, 8);
    let net_title = Label::new(Some(t("Yakındaki Wi-Fi ağları", "Nearby Wi-Fi networks")));
    net_title.add_css_class("section-title");
    net_title.set_halign(gtk4::Align::Start);
    net_title.set_hexpand(true);
    net_hdr_row.append(&net_title);

    let net_count_lbl = Label::new(None);
    net_count_lbl.add_css_class("settings-meta");
    net_hdr_row.append(&net_count_lbl);
    net_sec.append(&net_hdr_row);

    let networks_box = GtkBox::new(Orientation::Vertical, 8);
    net_sec.append(&networks_box);
    tab.append(&net_sec);

    let suppress_radio_signal = Rc::new(Cell::new(false));
    let refresh_fn: Rc<RefCell<Option<Rc<dyn Fn(bool)>>>> = Rc::new(RefCell::new(None));

    let do_refresh: Rc<dyn Fn(bool)> = {
        let r_sub = r_sub.clone();
        let radio_switch = radio_switch.clone();
        let scan_btn = scan_btn.clone();
        let active_box = active_box.clone();
        let networks_box = networks_box.clone();
        let net_count_lbl = net_count_lbl.clone();
        let suppress = suppress_radio_signal.clone();
        let cloud = fluid_cloud.clone();
        let refresh_holder = refresh_fn.clone();

        Rc::new(move |rescan: bool| {
            scan_btn.set_sensitive(false);
            if rescan {
                scan_btn.set_label(t("Taranıyor...", "Scanning..."));
            }
            let (tx, rx) = async_channel::bounded::<WifiHardwareSnapshot>(1);
            std::thread::spawn(move || {
                let snap = fetch_wifi_snapshot(rescan);
                let _ = tx.send_blocking(snap);
            });

            let r_sub_c = r_sub.clone();
            let sw_c = radio_switch.clone();
            let scan_c = scan_btn.clone();
            let act_c = active_box.clone();
            let net_c = networks_box.clone();
            let cnt_c = net_count_lbl.clone();
            let sup_c = suppress.clone();
            let cl_c = cloud.clone();
            let ref_h = refresh_holder.clone();

            glib::MainContext::default().spawn_local(async move {
                let Ok(snap) = rx.recv().await else {
                    scan_c.set_sensitive(true);
                    scan_c.set_label(t("Ağları Tara", "Scan"));
                    return;
                };

                scan_c.set_label(t("Ağları Tara", "Scan"));
                scan_c.set_sensitive(snap.has_wifi_adapter && snap.radio_enabled);

                sup_c.set(true);
                sw_c.set_active(snap.has_wifi_adapter && snap.radio_enabled);
                sw_c.set_sensitive(snap.has_wifi_adapter);
                sup_c.set(false);

                if !snap.has_wifi_adapter {
                    r_sub_c.set_text(t(
                        "Bu sistemde kablosuz Wi-Fi adaptörü algılanmadı",
                        "No wireless Wi-Fi adapter detected on this system",
                    ));
                } else if snap.radio_enabled {
                    let msg = if ui_lang().is_en() {
                        format!("Adapter active: {}", snap.wifi_device)
                    } else {
                        format!("Etkin bağdaştırıcı: {}", snap.wifi_device)
                    };
                    r_sub_c.set_text(&msg);
                } else {
                    r_sub_c.set_text(t("Wi-Fi radyosu kapalı", "Wi-Fi radio is off"));
                }

                // Populate active connections
                clear_box_children(&act_c);
                if snap.active_connections.is_empty() {
                    let empty = Label::new(Some(t(
                        "Etkin bir ağ bağlantısı yok",
                        "No active network connection",
                    )));
                    empty.add_css_class("setting-subtext");
                    empty.set_halign(gtk4::Align::Start);
                    act_c.append(&empty);
                } else {
                    for conn in &snap.active_connections {
                        let card = GtkBox::new(Orientation::Horizontal, 12);
                        card.add_css_class("monitor-card");
                        let icon_name = if conn.conn_type.contains("wireless") {
                            "network-wireless-symbolic"
                        } else if conn.conn_type.contains("ethernet") {
                            "network-wired-symbolic"
                        } else {
                            "network-vpn-symbolic"
                        };
                        card.append(&create_icon(icon_name, 18));

                        let col = GtkBox::new(Orientation::Vertical, 2);
                        col.set_hexpand(true);
                        let name_lbl = Label::new(Some(&conn.name));
                        name_lbl.add_css_class("monitor-name");
                        name_lbl.set_halign(gtk4::Align::Start);
                        col.append(&name_lbl);

                        let detail = if conn.ipv4.is_empty() {
                            format!("{} · {}", conn.device, conn.conn_type)
                        } else {
                            format!("{} · IPv4: {}", conn.device, conn.ipv4)
                        };
                        let det_lbl = Label::new(Some(&detail));
                        det_lbl.add_css_class("settings-meta");
                        det_lbl.set_halign(gtk4::Align::Start);
                        col.append(&det_lbl);
                        card.append(&col);

                        let badge = Label::new(Some(t("Bağlı", "Connected")));
                        badge.add_css_class("status-badge-ok");
                        badge.set_valign(gtk4::Align::Center);
                        card.append(&badge);

                        act_c.append(&card);
                    }
                }

                // Populate nearby Wi-Fi networks
                clear_box_children(&net_c);
                if !snap.has_wifi_adapter {
                    cnt_c.set_text("");
                    let info = Label::new(Some(t(
                        "Kablosuz ağ donanımı bulunamadı. Kablolu bağlantınız varsa yukarıdaki Etkin Bağlantılar kartında görüntülenir.",
                        "No wireless hardware found. Any active wired connection is shown in Active Connections above.",
                    )));
                    info.add_css_class("setting-subtext");
                    info.set_wrap(true);
                    info.set_xalign(0.0);
                    info.set_halign(gtk4::Align::Start);
                    net_c.append(&info);
                } else if !snap.radio_enabled {
                    cnt_c.set_text("");
                    let info = Label::new(Some(t(
                        "Yakındaki ağları listelemek için Wi-Fi anahtarını açın.",
                        "Turn on the Wi-Fi switch above to list nearby networks.",
                    )));
                    info.add_css_class("setting-subtext");
                    info.set_halign(gtk4::Align::Start);
                    net_c.append(&info);
                } else if snap.networks.is_empty() {
                    cnt_c.set_text("0");
                    let info = Label::new(Some(t(
                        "Yakında kablosuz ağ bulunamadı. Yeniden denemek için Ağları Tara düğmesine basın.",
                        "No wireless networks found nearby. Click Scan to search again.",
                    )));
                    info.add_css_class("setting-subtext");
                    info.set_halign(gtk4::Align::Start);
                    net_c.append(&info);
                } else {
                    let count_txt = if ui_lang().is_en() {
                        format!("{} networks", snap.networks.len())
                    } else {
                        format!("{} ağ", snap.networks.len())
                    };
                    cnt_c.set_text(&count_txt);

                    for net in snap.networks {
                        let outer = GtkBox::new(Orientation::Vertical, 8);
                        outer.add_css_class("monitor-card");

                        let row = GtkBox::new(Orientation::Horizontal, 12);
                        row.set_valign(gtk4::Align::Center);
                        row.append(&create_icon(wifi_signal_icon(net.signal), 18));

                        let info_col = GtkBox::new(Orientation::Vertical, 2);
                        info_col.set_hexpand(true);
                        let ssid_lbl = Label::new(Some(&net.ssid));
                        ssid_lbl.add_css_class("monitor-name");
                        ssid_lbl.set_halign(gtk4::Align::Start);
                        ssid_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                        info_col.append(&ssid_lbl);

                        let sec_txt = if net.security.is_empty() {
                            t("Açık", "Open").to_string()
                        } else {
                            net.security.clone()
                        };
                        let saved_tag = if net.is_saved && !net.in_use {
                            format!(" · {}", t("Kayıtlı", "Saved"))
                        } else {
                            String::new()
                        };
                        let meta_lbl = Label::new(Some(&format!(
                            "{}% · {}{}",
                            net.signal, sec_txt, saved_tag
                        )));
                        meta_lbl.add_css_class("settings-meta");
                        meta_lbl.set_halign(gtk4::Align::Start);
                        info_col.append(&meta_lbl);
                        row.append(&info_col);

                        let pw_box = GtkBox::new(Orientation::Horizontal, 8);
                        pw_box.set_visible(false);

                        if net.in_use {
                            let badge = Label::new(Some(t("Bağlı", "Connected")));
                            badge.add_css_class("status-badge-ok");
                            badge.set_valign(gtk4::Align::Center);
                            row.append(&badge);

                            let disc_btn = Button::with_label(t("Kes", "Disconnect"));
                            disc_btn.add_css_class("secondary-btn");
                            let ssid_d = net.ssid.clone();
                            let cl_d = cl_c.clone();
                            let rh_d = ref_h.clone();
                            disc_btn.connect_clicked(move |b| {
                                b.set_sensitive(false);
                                let ssid_run = ssid_d.clone();
                                let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
                                std::thread::spawn(move || {
                                    let r = run_cmd_result("nmcli", &["connection", "down", &ssid_run]);
                                    let _ = tx.send_blocking(r);
                                });
                                let cl_done = cl_d.clone();
                                let rh_done = rh_d.clone();
                                glib::MainContext::default().spawn_local(async move {
                                    if let Ok(res) = rx.recv().await {
                                        match res {
                                            Ok(_) => cl_done.pulse(
                                                t("Wi-Fi bağlantısı kesildi", "Wi-Fi disconnected"),
                                                FluidCloudTone::Info,
                                                false,
                                            ),
                                            Err(e) => cl_done.pulse(&e, FluidCloudTone::Warning, false),
                                        }
                                        if let Some(f) = rh_done.borrow().as_ref() {
                                            f(false);
                                        }
                                    }
                                });
                            });
                            row.append(&disc_btn);
                        } else {
                            let conn_btn = Button::with_label(t("Bağlan", "Connect"));
                            conn_btn.add_css_class("action-btn");
                            let needs_password = !net.is_saved && !net.security.is_empty();
                            let ssid_k = net.ssid.clone();
                            let is_saved = net.is_saved;
                            let pw_ref = pw_box.clone();
                            let cl_k = cl_c.clone();
                            let rh_k = ref_h.clone();

                            conn_btn.connect_clicked(move |b| {
                                if needs_password {
                                    pw_ref.set_visible(!pw_ref.is_visible());
                                    return;
                                }
                                b.set_sensitive(false);
                                cl_k.pulse(
                                    t("Wi-Fi ağına bağlanılıyor...", "Connecting to Wi-Fi..."),
                                    FluidCloudTone::Info,
                                    false,
                                );
                                let ssid_run = ssid_k.clone();
                                let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
                                std::thread::spawn(move || {
                                    let r = if is_saved {
                                        run_cmd_result("nmcli", &["connection", "up", &ssid_run])
                                    } else {
                                        run_cmd_result("nmcli", &["device", "wifi", "connect", &ssid_run])
                                    };
                                    let _ = tx.send_blocking(r);
                                });
                                let cl_done = cl_k.clone();
                                let rh_done = rh_k.clone();
                                glib::MainContext::default().spawn_local(async move {
                                    if let Ok(res) = rx.recv().await {
                                        match res {
                                            Ok(_) => cl_done.pulse(
                                                t("Wi-Fi ağına bağlanıldı", "Connected to Wi-Fi"),
                                                FluidCloudTone::Success,
                                                false,
                                            ),
                                            Err(e) => cl_done.pulse(&e, FluidCloudTone::Danger, false),
                                        }
                                        if let Some(f) = rh_done.borrow().as_ref() {
                                            f(false);
                                        }
                                    }
                                });
                            });
                            row.append(&conn_btn);
                        }

                        if net.is_saved {
                            let forget_btn = Button::with_label(t("Unut", "Forget"));
                            forget_btn.add_css_class("secondary-btn");
                            let ssid_f = net.ssid.clone();
                            let cl_f = cl_c.clone();
                            let rh_f = ref_h.clone();
                            forget_btn.connect_clicked(move |b| {
                                b.set_sensitive(false);
                                let ssid_run = ssid_f.clone();
                                let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
                                std::thread::spawn(move || {
                                    let r = run_cmd_result("nmcli", &["connection", "delete", &ssid_run]);
                                    let _ = tx.send_blocking(r);
                                });
                                let cl_done = cl_f.clone();
                                let rh_done = rh_f.clone();
                                glib::MainContext::default().spawn_local(async move {
                                    if let Ok(res) = rx.recv().await {
                                        match res {
                                            Ok(_) => cl_done.pulse(
                                                t("Ağ profili silindi", "Network profile forgotten"),
                                                FluidCloudTone::Info,
                                                false,
                                            ),
                                            Err(e) => cl_done.pulse(&e, FluidCloudTone::Warning, false),
                                        }
                                        if let Some(f) = rh_done.borrow().as_ref() {
                                            f(false);
                                        }
                                    }
                                });
                            });
                            row.append(&forget_btn);
                        }

                        outer.append(&row);

                        // Inline password prompt for secured unsaved networks
                        if !net.in_use && !net.is_saved && !net.security.is_empty() {
                            let pw_entry = PasswordEntry::new();
                            pw_entry.set_show_peek_icon(true);
                            pw_entry.set_hexpand(true);
                            pw_entry.set_placeholder_text(Some(t(
                                "Wi-Fi parolasını girin...",
                                "Enter Wi-Fi password...",
                            )));

                            let submit_btn = Button::with_label(t("Onayla", "Join"));
                            submit_btn.add_css_class("action-btn");
                            let cancel_btn = Button::with_label(t("İptal", "Cancel"));
                            cancel_btn.add_css_class("secondary-btn");

                            let pw_box_hide = pw_box.clone();
                            cancel_btn.connect_clicked(move |_| pw_box_hide.set_visible(false));

                            let ssid_j = net.ssid.clone();
                            let pwe_c = pw_entry.clone();
                            let cl_j = cl_c.clone();
                            let rh_j = ref_h.clone();
                            submit_btn.connect_clicked(move |b| {
                                let pass = pwe_c.text().to_string();
                                if pass.is_empty() {
                                    return;
                                }
                                b.set_sensitive(false);
                                cl_j.pulse(
                                    t("Wi-Fi ağına bağlanılıyor...", "Connecting to Wi-Fi..."),
                                    FluidCloudTone::Info,
                                    false,
                                );
                                let ssid_run = ssid_j.clone();
                                let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
                                std::thread::spawn(move || {
                                    let r = run_cmd_result(
                                        "nmcli",
                                        &[
                                            "device",
                                            "wifi",
                                            "connect",
                                            &ssid_run,
                                            "password",
                                            &pass,
                                        ],
                                    );
                                    let _ = tx.send_blocking(r);
                                });
                                let cl_done = cl_j.clone();
                                let rh_done = rh_j.clone();
                                glib::MainContext::default().spawn_local(async move {
                                    if let Ok(res) = rx.recv().await {
                                        match res {
                                            Ok(_) => cl_done.pulse(
                                                t("Wi-Fi ağına bağlanıldı", "Connected to Wi-Fi"),
                                                FluidCloudTone::Success,
                                                false,
                                            ),
                                            Err(e) => cl_done.pulse(&e, FluidCloudTone::Danger, false),
                                        }
                                        if let Some(f) = rh_done.borrow().as_ref() {
                                            f(false);
                                        }
                                    }
                                });
                            });

                            pw_box.append(&pw_entry);
                            pw_box.append(&submit_btn);
                            pw_box.append(&cancel_btn);
                            outer.append(&pw_box);
                        }

                        net_c.append(&outer);
                    }
                }
            });
        })
    };

    *refresh_fn.borrow_mut() = Some(do_refresh.clone());

    {
        let rf = do_refresh.clone();
        scan_btn.connect_clicked(move |_| rf(true));
    }

    {
        let sup = suppress_radio_signal.clone();
        let cl = fluid_cloud.clone();
        let rf = do_refresh.clone();
        radio_switch.connect_state_set(move |sw, active| {
            if sup.get() {
                return glib::Propagation::Proceed;
            }
            sw.set_sensitive(false);
            let mode = if active { "on" } else { "off" };
            let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
            std::thread::spawn(move || {
                let r = run_cmd_result("nmcli", &["radio", "wifi", mode]);
                let _ = tx.send_blocking(r);
            });
            let cl_done = cl.clone();
            let rf_done = rf.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(res) = rx.recv().await {
                    match res {
                        Ok(_) => cl_done.pulse(
                            if active {
                                t("Wi-Fi açıldı", "Wi-Fi enabled")
                            } else {
                                t("Wi-Fi kapatıldı", "Wi-Fi disabled")
                            },
                            FluidCloudTone::Info,
                            false,
                        ),
                        Err(e) => cl_done.pulse(&e, FluidCloudTone::Danger, false),
                    }
                    rf_done(active);
                }
            });
            glib::Propagation::Proceed
        });
    }

    do_refresh(false);
    tab
}

// =============================================================================
// Tab 2: Bluetooth
// =============================================================================

pub fn build_bluetooth_tab(fluid_cloud: FluidCloud) -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 14);
    tab.append(&build_page_header(
        "Bluetooth",
        t(
            "Bluetooth bağdaştırıcısını açın, eşleştirilmiş cihazları yönetin ve yakındaki aksesuarları bağlayın",
            "Toggle the Bluetooth adapter, manage paired devices, and connect nearby accessories",
        ),
    ));

    // Section 1: Controller Power & Scan
    let ctrl_sec = GtkBox::new(Orientation::Vertical, 12);
    ctrl_sec.add_css_class("section-box");

    let top_row = GtkBox::new(Orientation::Horizontal, 12);
    top_row.set_valign(gtk4::Align::Center);
    top_row.append(&create_icon("bluetooth-active-symbolic", 20));

    let title_col = GtkBox::new(Orientation::Vertical, 2);
    title_col.set_hexpand(true);
    let c_title = Label::new(Some(t("Bluetooth Bağdaştırıcısı", "Bluetooth Adapter")));
    c_title.add_css_class("section-title");
    c_title.set_halign(gtk4::Align::Start);
    let c_sub = Label::new(Some(t(
        "Bluetooth denetleyicisi denetleniyor...",
        "Checking Bluetooth controller...",
    )));
    c_sub.add_css_class("setting-subtext");
    c_sub.set_halign(gtk4::Align::Start);
    c_sub.set_wrap(true);
    c_sub.set_xalign(0.0);
    title_col.append(&c_title);
    title_col.append(&c_sub);
    top_row.append(&title_col);

    let refresh_btn = Button::with_label(t("Yenile", "Refresh"));
    refresh_btn.add_css_class("secondary-btn");
    refresh_btn.set_valign(gtk4::Align::Center);
    top_row.append(&refresh_btn);

    let scan_btn = Button::with_label(t("Cihaz Tara", "Scan Devices"));
    scan_btn.add_css_class("action-btn");
    scan_btn.set_valign(gtk4::Align::Center);
    top_row.append(&scan_btn);

    let power_switch = Switch::new();
    power_switch.set_valign(gtk4::Align::Center);
    top_row.append(&power_switch);

    ctrl_sec.append(&top_row);
    tab.append(&ctrl_sec);

    // Section 2: Paired Devices
    let paired_sec = GtkBox::new(Orientation::Vertical, 12);
    paired_sec.add_css_class("section-box");
    let paired_title = Label::new(Some(t("Eşleştirilmiş cihazlar", "Paired devices")));
    paired_title.add_css_class("section-title");
    paired_title.set_halign(gtk4::Align::Start);
    paired_sec.append(&paired_title);
    let paired_box = GtkBox::new(Orientation::Vertical, 8);
    paired_sec.append(&paired_box);
    tab.append(&paired_sec);

    // Section 3: Nearby / Unpaired Devices
    let nearby_sec = GtkBox::new(Orientation::Vertical, 12);
    nearby_sec.add_css_class("section-box");
    let nearby_title = Label::new(Some(t("Yakındaki cihazlar", "Nearby devices")));
    nearby_title.add_css_class("section-title");
    nearby_title.set_halign(gtk4::Align::Start);
    nearby_sec.append(&nearby_title);
    let nearby_box = GtkBox::new(Orientation::Vertical, 8);
    nearby_sec.append(&nearby_box);
    tab.append(&nearby_sec);

    let suppress_power = Rc::new(Cell::new(false));
    let refresh_fn: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));

    let do_refresh: Rc<dyn Fn()> = {
        let c_sub = c_sub.clone();
        let power_switch = power_switch.clone();
        let scan_btn = scan_btn.clone();
        let paired_box = paired_box.clone();
        let nearby_box = nearby_box.clone();
        let suppress = suppress_power.clone();
        let cloud = fluid_cloud.clone();
        let refresh_holder = refresh_fn.clone();

        Rc::new(move || {
            let (tx, rx) = async_channel::bounded::<BtControllerSnapshot>(1);
            std::thread::spawn(move || {
                let snap = fetch_bt_snapshot();
                let _ = tx.send_blocking(snap);
            });

            let c_sub_c = c_sub.clone();
            let sw_c = power_switch.clone();
            let scan_c = scan_btn.clone();
            let p_box = paired_box.clone();
            let n_box = nearby_box.clone();
            let sup_c = suppress.clone();
            let cl_c = cloud.clone();
            let ref_h = refresh_holder.clone();

            glib::MainContext::default().spawn_local(async move {
                let Ok(snap) = rx.recv().await else {
                    return;
                };

                sup_c.set(true);
                sw_c.set_active(snap.available && snap.powered);
                sw_c.set_sensitive(snap.available);
                sup_c.set(false);
                scan_c.set_sensitive(snap.available && snap.powered);

                if !snap.available {
                    c_sub_c.set_text(t(
                        "Bu sistemde Bluetooth donanımı algılanmadı",
                        "No Bluetooth controller detected on this system",
                    ));
                } else if snap.powered {
                    let msg = if ui_lang().is_en() {
                        format!("Active · {} ({})", snap.alias, snap.mac)
                    } else {
                        format!("Açık · {} ({})", snap.alias, snap.mac)
                    };
                    c_sub_c.set_text(&msg);
                } else {
                    let msg = if ui_lang().is_en() {
                        format!("Powered off · {}", snap.mac)
                    } else {
                        format!("Kapalı · {}", snap.mac)
                    };
                    c_sub_c.set_text(&msg);
                }

                clear_box_children(&p_box);
                clear_box_children(&n_box);

                if !snap.available {
                    let msg = Label::new(Some(t(
                        "Bluetooth adaptörü bağlı değil (USB dongle veya dahili Bluetooth kartı algılandığında otomatik görünür).",
                        "No Bluetooth adapter attached (will appear automatically when a built-in or USB controller is detected).",
                    )));
                    msg.add_css_class("setting-subtext");
                    msg.set_wrap(true);
                    msg.set_xalign(0.0);
                    msg.set_halign(gtk4::Align::Start);
                    p_box.append(&msg);

                    let n_msg = Label::new(Some(t(
                        "Tarama için etkin bir Bluetooth bağdaştırıcısı gerekir.",
                        "An active Bluetooth adapter is required to scan.",
                    )));
                    n_msg.add_css_class("setting-subtext");
                    n_msg.set_halign(gtk4::Align::Start);
                    n_box.append(&n_msg);
                    return;
                }

                let paired: Vec<BtDeviceRow> =
                    snap.devices.iter().filter(|d| d.paired).cloned().collect();
                let nearby: Vec<BtDeviceRow> =
                    snap.devices.iter().filter(|d| !d.paired).cloned().collect();

                if paired.is_empty() {
                    let empty = Label::new(Some(t(
                        "Eşleştirilmiş Bluetooth cihazı yok",
                        "No paired Bluetooth devices",
                    )));
                    empty.add_css_class("setting-subtext");
                    empty.set_halign(gtk4::Align::Start);
                    p_box.append(&empty);
                } else {
                    for dev in paired {
                        let card = GtkBox::new(Orientation::Horizontal, 12);
                        card.add_css_class("monitor-card");
                        card.append(&create_icon("bluetooth-active-symbolic", 18));

                        let col = GtkBox::new(Orientation::Vertical, 2);
                        col.set_hexpand(true);
                        let name_lbl = Label::new(Some(&dev.name));
                        name_lbl.add_css_class("monitor-name");
                        name_lbl.set_halign(gtk4::Align::Start);
                        col.append(&name_lbl);

                        let mac_lbl = Label::new(Some(&dev.mac));
                        mac_lbl.add_css_class("settings-meta");
                        mac_lbl.add_css_class("settings-mono");
                        mac_lbl.set_halign(gtk4::Align::Start);
                        col.append(&mac_lbl);
                        card.append(&col);

                        if dev.connected {
                            let badge = Label::new(Some(t("Bağlı", "Connected")));
                            badge.add_css_class("status-badge-ok");
                            badge.set_valign(gtk4::Align::Center);
                            card.append(&badge);
                        }

                        let toggle_btn = Button::with_label(if dev.connected {
                            t("Bağlantıyı Kes", "Disconnect")
                        } else {
                            t("Bağlan", "Connect")
                        });
                        toggle_btn.add_css_class(if dev.connected {
                            "secondary-btn"
                        } else {
                            "action-btn"
                        });
                        let mac_c = dev.mac.clone();
                        let was_conn = dev.connected;
                        let cl_a = cl_c.clone();
                        let rh_a = ref_h.clone();
                        toggle_btn.connect_clicked(move |b| {
                            b.set_sensitive(false);
                            let subcmd = if was_conn { "disconnect" } else { "connect" };
                            let mac_run = mac_c.clone();
                            let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
                            std::thread::spawn(move || {
                                let r = run_cmd_result("bluetoothctl", &[subcmd, &mac_run]);
                                let _ = tx.send_blocking(r);
                            });
                            let cl_done = cl_a.clone();
                            let rh_done = rh_a.clone();
                            glib::MainContext::default().spawn_local(async move {
                                if let Ok(res) = rx.recv().await {
                                    match res {
                                        Ok(_) => cl_done.pulse(
                                            if was_conn {
                                                t("Bluetooth bağlantısı kesildi", "Bluetooth disconnected")
                                            } else {
                                                t("Bluetooth cihazına bağlanıldı", "Bluetooth device connected")
                                            },
                                            FluidCloudTone::Success,
                                            false,
                                        ),
                                        Err(e) => cl_done.pulse(&e, FluidCloudTone::Warning, false),
                                    }
                                    if let Some(f) = rh_done.borrow().as_ref() {
                                        f();
                                    }
                                }
                            });
                        });
                        card.append(&toggle_btn);

                        let rm_btn = Button::with_label(t("Kaldır", "Remove"));
                        rm_btn.add_css_class("secondary-btn");
                        let mac_r = dev.mac.clone();
                        let cl_r = cl_c.clone();
                        let rh_r = ref_h.clone();
                        rm_btn.connect_clicked(move |b| {
                            b.set_sensitive(false);
                            let mac_run = mac_r.clone();
                            let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
                            std::thread::spawn(move || {
                                let r = run_cmd_result("bluetoothctl", &["remove", &mac_run]);
                                let _ = tx.send_blocking(r);
                            });
                            let cl_done = cl_r.clone();
                            let rh_done = rh_r.clone();
                            glib::MainContext::default().spawn_local(async move {
                                if let Ok(res) = rx.recv().await {
                                    match res {
                                        Ok(_) => cl_done.pulse(
                                            t("Cihaz eşleştirmesi kaldırıldı", "Device removed"),
                                            FluidCloudTone::Info,
                                            false,
                                        ),
                                        Err(e) => cl_done.pulse(&e, FluidCloudTone::Warning, false),
                                    }
                                    if let Some(f) = rh_done.borrow().as_ref() {
                                        f();
                                    }
                                }
                            });
                        });
                        card.append(&rm_btn);

                        p_box.append(&card);
                    }
                }

                if nearby.is_empty() {
                    let empty = Label::new(Some(t(
                        "Yeni cihaz bulmak için yukarıdan Cihaz Tara düğmesine basın.",
                        "Click Scan Devices above to discover nearby accessories.",
                    )));
                    empty.add_css_class("setting-subtext");
                    empty.set_halign(gtk4::Align::Start);
                    n_box.append(&empty);
                } else {
                    for dev in nearby {
                        let card = GtkBox::new(Orientation::Horizontal, 12);
                        card.add_css_class("monitor-card");
                        card.append(&create_icon("bluetooth-active-symbolic", 18));

                        let col = GtkBox::new(Orientation::Vertical, 2);
                        col.set_hexpand(true);
                        let name_lbl = Label::new(Some(&dev.name));
                        name_lbl.add_css_class("monitor-name");
                        name_lbl.set_halign(gtk4::Align::Start);
                        col.append(&name_lbl);

                        let mac_lbl = Label::new(Some(&dev.mac));
                        mac_lbl.add_css_class("settings-meta");
                        mac_lbl.add_css_class("settings-mono");
                        mac_lbl.set_halign(gtk4::Align::Start);
                        col.append(&mac_lbl);
                        card.append(&col);

                        let pair_btn = Button::with_label(t("Eşleştir ve Bağlan", "Pair & Connect"));
                        pair_btn.add_css_class("action-btn");
                        let mac_p = dev.mac.clone();
                        let cl_p = cl_c.clone();
                        let rh_p = ref_h.clone();
                        pair_btn.connect_clicked(move |b| {
                            b.set_sensitive(false);
                            cl_p.pulse(
                                t("Cihaz eşleştiriliyor...", "Pairing device..."),
                                FluidCloudTone::Info,
                                false,
                            );
                            let mac_run = mac_p.clone();
                            let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
                            std::thread::spawn(move || {
                                let _ = run_cmd_result("bluetoothctl", &["trust", &mac_run]);
                                let r = run_cmd_result("bluetoothctl", &["pair", &mac_run])
                                    .and_then(|_| run_cmd_result("bluetoothctl", &["connect", &mac_run]));
                                let _ = tx.send_blocking(r);
                            });
                            let cl_done = cl_p.clone();
                            let rh_done = rh_p.clone();
                            glib::MainContext::default().spawn_local(async move {
                                if let Ok(res) = rx.recv().await {
                                    match res {
                                        Ok(_) => cl_done.pulse(
                                            t("Cihaz eşleştirildi ve bağlandı", "Device paired and connected"),
                                            FluidCloudTone::Success,
                                            false,
                                        ),
                                        Err(e) => cl_done.pulse(&e, FluidCloudTone::Warning, false),
                                    }
                                    if let Some(f) = rh_done.borrow().as_ref() {
                                        f();
                                    }
                                }
                            });
                        });
                        card.append(&pair_btn);
                        n_box.append(&card);
                    }
                }
            });
        })
    };

    *refresh_fn.borrow_mut() = Some(do_refresh.clone());

    {
        let rf = do_refresh.clone();
        refresh_btn.connect_clicked(move |_| rf());
    }

    {
        let cl = fluid_cloud.clone();
        let rf = do_refresh.clone();
        scan_btn.connect_clicked(move |btn| {
            btn.set_sensitive(false);
            btn.set_label(t("Taranıyor (8sn)...", "Scanning (8s)..."));
            cl.pulse(
                t("Yakındaki Bluetooth cihazları taranıyor...", "Scanning for Bluetooth devices..."),
                FluidCloudTone::Info,
                false,
            );
            let (tx, rx) = async_channel::bounded::<()>(1);
            std::thread::spawn(move || {
                let _ = Command::new("bluetoothctl")
                    .args(["--timeout", "8", "scan", "on"])
                    .env("LC_ALL", "C")
                    .output();
                let _ = tx.send_blocking(());
            });
            let btn_done = btn.clone();
            let cl_done = cl.clone();
            let rf_done = rf.clone();
            glib::MainContext::default().spawn_local(async move {
                let _ = rx.recv().await;
                btn_done.set_label(t("Cihaz Tara", "Scan Devices"));
                btn_done.set_sensitive(true);
                cl_done.pulse(
                    t("Bluetooth taraması tamamlandı", "Bluetooth scan completed"),
                    FluidCloudTone::Success,
                    false,
                );
                rf_done();
            });
        });
    }

    {
        let sup = suppress_power.clone();
        let cl = fluid_cloud.clone();
        let rf = do_refresh.clone();
        power_switch.connect_state_set(move |sw, active| {
            if sup.get() {
                return glib::Propagation::Proceed;
            }
            sw.set_sensitive(false);
            let mode = if active { "on" } else { "off" };
            let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
            std::thread::spawn(move || {
                if active {
                    let _ = Command::new("rfkill").args(["unblock", "bluetooth"]).output();
                }
                let r = run_cmd_result("bluetoothctl", &["power", mode]);
                let _ = tx.send_blocking(r);
            });
            let cl_done = cl.clone();
            let rf_done = rf.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(res) = rx.recv().await {
                    match res {
                        Ok(_) => cl_done.pulse(
                            if active {
                                t("Bluetooth açıldı", "Bluetooth enabled")
                            } else {
                                t("Bluetooth kapatıldı", "Bluetooth disabled")
                            },
                            FluidCloudTone::Info,
                            false,
                        ),
                        Err(e) => cl_done.pulse(&e, FluidCloudTone::Warning, false),
                    }
                    rf_done();
                }
            });
            glib::Propagation::Proceed
        });
    }

    do_refresh();
    tab
}

// =============================================================================
// Tab 3: Date & Time
// =============================================================================

fn localized_weekday(wd: chrono::Weekday) -> &'static str {
    use chrono::Weekday::*;
    match wd {
        Mon => t("Pazartesi", "Monday"),
        Tue => t("Salı", "Tuesday"),
        Wed => t("Çarşamba", "Wednesday"),
        Thu => t("Perşembe", "Thursday"),
        Fri => t("Cuma", "Friday"),
        Sat => t("Cumartesi", "Saturday"),
        Sun => t("Pazar", "Sunday"),
    }
}

pub(crate) fn format_localized_date(now: &chrono::DateTime<chrono::Local>) -> String {
    use chrono::Datelike;
    format!(
        "{} · {}",
        now.format("%Y-%m-%d"),
        localized_weekday(now.weekday())
    )
}

pub fn build_datetime_tab(fluid_cloud: FluidCloud) -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 14);
    tab.append(&build_page_header(
        t("Tarih ve Saat", "Date & Time"),
        t(
            "Sistem saati, ağ zaman eşitlemesi (NTP), saat dilimi ve 24 saat biçimini yapılandırın",
            "Configure system clock, automatic network time (NTP), time zone, and 24-hour format",
        ),
    ));

    let use_24h = Rc::new(Cell::new(true));

    // Section 1: Live Clock & Automatic Time
    let clock_sec = GtkBox::new(Orientation::Vertical, 12);
    clock_sec.add_css_class("section-box");

    let hero_row = GtkBox::new(Orientation::Horizontal, 16);
    hero_row.set_valign(gtk4::Align::Center);
    hero_row.append(&create_icon("preferences-system-time-symbolic", 24));

    let hero_col = GtkBox::new(Orientation::Vertical, 2);
    hero_col.set_hexpand(true);
    let live_time_lbl = Label::new(Some("--:--:--"));
    live_time_lbl.add_css_class("settings-page-title");
    live_time_lbl.add_css_class("settings-mono");
    live_time_lbl.set_halign(gtk4::Align::Start);

    let live_date_lbl = Label::new(Some(""));
    live_date_lbl.add_css_class("setting-subtext");
    live_date_lbl.set_halign(gtk4::Align::Start);
    hero_col.append(&live_time_lbl);
    hero_col.append(&live_date_lbl);
    hero_row.append(&hero_col);

    let sync_badge = Label::new(Some(t("Denetleniyor...", "Checking...")));
    sync_badge.add_css_class("status-badge-info");
    sync_badge.set_valign(gtk4::Align::Center);
    hero_row.append(&sync_badge);
    clock_sec.append(&hero_row);

    // 1-second live local clock updater
    {
        let t_lbl = live_time_lbl.clone();
        let d_lbl = live_date_lbl.clone();
        let is_24 = use_24h.clone();
        let update_now = move || {
            let now = chrono::Local::now();
            if is_24.get() {
                t_lbl.set_text(&now.format("%H:%M:%S").to_string());
            } else {
                t_lbl.set_text(&now.format("%I:%M:%S %p").to_string());
            }
            d_lbl.set_text(&format_localized_date(&now));
        };
        update_now();
        let t_lbl_w = live_time_lbl.downgrade();
        let d_lbl_w = live_date_lbl.downgrade();
        let is_24_t = use_24h.clone();
        glib::timeout_add_seconds_local(1, move || {
            let (Some(tl), Some(dl)) = (t_lbl_w.upgrade(), d_lbl_w.upgrade()) else {
                return glib::ControlFlow::Break;
            };
            let now = chrono::Local::now();
            if is_24_t.get() {
                tl.set_text(&now.format("%H:%M:%S").to_string());
            } else {
                tl.set_text(&now.format("%I:%M:%S %p").to_string());
            }
            dl.set_text(&format_localized_date(&now));
            glib::ControlFlow::Continue
        });
    }

    // NTP Toggle Row
    let ntp_row = GtkBox::new(Orientation::Horizontal, 12);
    ntp_row.set_valign(gtk4::Align::Center);
    let ntp_col = GtkBox::new(Orientation::Vertical, 2);
    ntp_col.set_hexpand(true);
    let ntp_title = Label::new(Some(t(
        "Otomatik tarih ve saat (NTP)",
        "Automatic date & time (NTP)",
    )));
    ntp_title.add_css_class("monitor-name");
    ntp_title.set_halign(gtk4::Align::Start);
    let ntp_desc = Label::new(Some(t(
        "İnternet üzerinden ağ zaman sunucuları ile sistem saatini otomatik eşitler",
        "Synchronize system clock automatically over the internet using NTP",
    )));
    ntp_desc.add_css_class("setting-subtext");
    ntp_desc.set_halign(gtk4::Align::Start);
    ntp_desc.set_wrap(true);
    ntp_desc.set_xalign(0.0);
    ntp_col.append(&ntp_title);
    ntp_col.append(&ntp_desc);
    ntp_row.append(&ntp_col);

    let ntp_switch = Switch::new();
    ntp_switch.set_valign(gtk4::Align::Center);
    ntp_row.append(&ntp_switch);
    clock_sec.append(&ntp_row);

    // 24-Hour Clock Format Toggle Row
    let fmt_row = GtkBox::new(Orientation::Horizontal, 12);
    fmt_row.set_valign(gtk4::Align::Center);
    let fmt_col = GtkBox::new(Orientation::Vertical, 2);
    fmt_col.set_hexpand(true);
    let fmt_title = Label::new(Some(t("24 saat biçimi", "24-hour clock format")));
    fmt_title.add_css_class("monitor-name");
    fmt_title.set_halign(gtk4::Align::Start);
    let fmt_desc = Label::new(Some(t(
        "Üst çubuk ve sistem uygulamalarında saatleri 24 saat (14:30) veya 12 saat (2:30 PM) biçiminde göster",
        "Display clock in 24-hour (14:30) or 12-hour (2:30 PM) format across desktop apps",
    )));
    fmt_desc.add_css_class("setting-subtext");
    fmt_desc.set_halign(gtk4::Align::Start);
    fmt_desc.set_wrap(true);
    fmt_desc.set_xalign(0.0);
    fmt_col.append(&fmt_title);
    fmt_col.append(&fmt_desc);
    fmt_row.append(&fmt_col);

    let fmt_switch = Switch::new();
    fmt_switch.set_valign(gtk4::Align::Center);
    fmt_row.append(&fmt_switch);
    clock_sec.append(&fmt_row);

    tab.append(&clock_sec);

    // Section 2: Time Zone Selector
    let tz_sec = GtkBox::new(Orientation::Vertical, 12);
    tz_sec.add_css_class("section-box");

    let tz_hdr = GtkBox::new(Orientation::Horizontal, 10);
    let tz_title = Label::new(Some(t("Saat dilimi", "Time zone")));
    tz_title.add_css_class("section-title");
    tz_title.set_halign(gtk4::Align::Start);
    tz_title.set_hexpand(true);
    tz_hdr.append(&tz_title);

    let active_tz_lbl = Label::new(Some("UTC"));
    active_tz_lbl.add_css_class("status-badge-info");
    active_tz_lbl.add_css_class("settings-mono");
    tz_hdr.append(&active_tz_lbl);
    tz_sec.append(&tz_hdr);

    // Quick preset buttons
    let preset_row = GtkBox::new(Orientation::Horizontal, 8);
    let presets = [
        "Europe/Istanbul",
        "UTC",
        "Europe/London",
        "Europe/Berlin",
        "America/New_York",
        "Asia/Tokyo",
    ];
    let tz_apply_fn: Rc<RefCell<Option<Rc<dyn Fn(String)>>>> = Rc::new(RefCell::new(None));
    for tz in presets {
        let btn = Button::with_label(tz);
        btn.add_css_class("secondary-btn");
        let tz_s = tz.to_string();
        let ap_ref = tz_apply_fn.clone();
        btn.connect_clicked(move |_| {
            if let Some(f) = ap_ref.borrow().as_ref() {
                f(tz_s.clone());
            }
        });
        preset_row.append(&btn);
    }
    tz_sec.append(&preset_row);

    let tz_search = Entry::new();
    tz_search.set_placeholder_text(Some(t(
        "Saat dilimi ara... (örn. Istanbul, Berlin, Tokyo)",
        "Search time zone... (e.g. Istanbul, Berlin, Tokyo)",
    )));
    tz_sec.append(&tz_search);

    let tz_results_box = GtkBox::new(Orientation::Vertical, 6);
    tz_sec.append(&tz_results_box);
    tab.append(&tz_sec);

    // Section 3: Manual Date & Time (enabled when NTP is disabled)
    let manual_sec = GtkBox::new(Orientation::Vertical, 12);
    manual_sec.add_css_class("section-box");

    let man_title = Label::new(Some(t("Manuel tarih ve saat", "Manual date & time")));
    man_title.add_css_class("section-title");
    man_title.set_halign(gtk4::Align::Start);
    manual_sec.append(&man_title);

    let man_hint = Label::new(Some(t(
        "Manuel düzenleme için yukarıdan otomatik NTP eşitlemesini kapatın.",
        "Turn off automatic NTP sync above to set date and time manually.",
    )));
    man_hint.add_css_class("setting-subtext");
    man_hint.set_halign(gtk4::Align::Start);
    manual_sec.append(&man_hint);

    let now_init = chrono::Local::now();
    let man_row = GtkBox::new(Orientation::Horizontal, 10);
    let date_entry = Entry::new();
    date_entry.set_text(&now_init.format("%Y-%m-%d").to_string());
    date_entry.set_placeholder_text(Some("YYYY-MM-DD"));
    date_entry.set_hexpand(true);

    let time_entry = Entry::new();
    time_entry.set_text(&now_init.format("%H:%M").to_string());
    time_entry.set_placeholder_text(Some("HH:MM"));
    time_entry.set_width_chars(10);

    let apply_man_btn = Button::with_label(t("Tarih ve Saati Uygula", "Apply Date & Time"));
    apply_man_btn.add_css_class("action-btn");

    man_row.append(&date_entry);
    man_row.append(&time_entry);
    man_row.append(&apply_man_btn);
    manual_sec.append(&man_row);
    tab.append(&manual_sec);

    let suppress_switches = Rc::new(Cell::new(false));
    let all_timezones: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let refresh_fn: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));

    let do_refresh: Rc<dyn Fn()> = {
        let sync_badge = sync_badge.clone();
        let active_tz_lbl = active_tz_lbl.clone();
        let ntp_switch = ntp_switch.clone();
        let fmt_switch = fmt_switch.clone();
        let man_row = man_row.clone();
        let man_hint = man_hint.clone();
        let sup = suppress_switches.clone();
        let is_24 = use_24h.clone();

        Rc::new(move || {
            let (tx, rx) = async_channel::bounded::<DateTimeStatus>(1);
            std::thread::spawn(move || {
                let st = fetch_datetime_status();
                let _ = tx.send_blocking(st);
            });

            let badge_c = sync_badge.clone();
            let tz_c = active_tz_lbl.clone();
            let ntp_c = ntp_switch.clone();
            let fmt_c = fmt_switch.clone();
            let mr_c = man_row.clone();
            let mh_c = man_hint.clone();
            let sup_c = sup.clone();
            let u24_c = is_24.clone();

            glib::MainContext::default().spawn_local(async move {
                let Ok(st) = rx.recv().await else {
                    return;
                };

                tz_c.set_text(&st.timezone);
                u24_c.set(st.clock_24h);

                badge_c.remove_css_class("status-badge-ok");
                badge_c.remove_css_class("status-badge-info");
                if st.ntp_enabled && st.ntp_synced {
                    badge_c.set_text(t("NTP Eşitlendi", "NTP Synchronized"));
                    badge_c.add_css_class("status-badge-ok");
                } else if st.ntp_enabled {
                    badge_c.set_text(t("NTP Etkin", "NTP Active"));
                    badge_c.add_css_class("status-badge-info");
                } else {
                    badge_c.set_text(t("Manuel Saat", "Manual Clock"));
                    badge_c.add_css_class("status-badge-info");
                }

                sup_c.set(true);
                ntp_c.set_active(st.ntp_enabled);
                ntp_c.set_sensitive(true);
                fmt_c.set_active(st.clock_24h);
                sup_c.set(false);

                mr_c.set_sensitive(!st.ntp_enabled);
                mh_c.set_visible(st.ntp_enabled);
            });
        })
    };

    *refresh_fn.borrow_mut() = Some(do_refresh.clone());

    let apply_timezone: Rc<dyn Fn(String)> = {
        let cl = fluid_cloud.clone();
        let rf = do_refresh.clone();
        Rc::new(move |tz: String| {
            cl.pulse(
                t("Saat dilimi güncelleniyor...", "Updating time zone..."),
                FluidCloudTone::Info,
                false,
            );
            let tz_run = tz.clone();
            let (tx, rx) = async_channel::bounded::<Result<(), String>>(1);
            std::thread::spawn(move || {
                let r = run_timedatectl_privileged(&["set-timezone", &tz_run]);
                let _ = tx.send_blocking(r);
            });
            let cl_done = cl.clone();
            let rf_done = rf.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(res) = rx.recv().await {
                    match res {
                        Ok(()) => {
                            let msg = if ui_lang().is_en() {
                                format!("Time zone set to {}", tz)
                            } else {
                                format!("Saat dilimi ayarlandı: {}", tz)
                            };
                            cl_done.pulse(&msg, FluidCloudTone::Success, false);
                        }
                        Err(e) => cl_done.pulse(&e, FluidCloudTone::Warning, false),
                    }
                    rf_done();
                }
            });
        })
    };
    *tz_apply_fn.borrow_mut() = Some(apply_timezone.clone());

    // Load full IANA timezone list asynchronously for live search
    {
        let tz_store = all_timezones.clone();
        let (tx, rx) = async_channel::bounded::<Vec<String>>(1);
        std::thread::spawn(move || {
            let list = fetch_timezones_list();
            let _ = tx.send_blocking(list);
        });
        glib::MainContext::default().spawn_local(async move {
            if let Ok(list) = rx.recv().await {
                *tz_store.borrow_mut() = list;
            }
        });
    }

    // Live timezone search filtering (top 8 matches)
    {
        let tz_store = all_timezones.clone();
        let results_box = tz_results_box.clone();
        let apply_tz = apply_timezone.clone();
        tz_search.connect_changed(move |entry| {
            let query = entry.text().trim().to_ascii_lowercase();
            clear_box_children(&results_box);
            if query.len() < 2 {
                return;
            }
            let list = tz_store.borrow();
            let matches: Vec<&String> = list
                .iter()
                .filter(|tz| tz.to_ascii_lowercase().contains(&query))
                .take(8)
                .collect();

            if matches.is_empty() {
                let none_lbl = Label::new(Some(t(
                    "Eşleşen saat dilimi bulunamadı",
                    "No matching time zone found",
                )));
                none_lbl.add_css_class("setting-subtext");
                none_lbl.set_halign(gtk4::Align::Start);
                results_box.append(&none_lbl);
                return;
            }

            for tz in matches {
                let row = GtkBox::new(Orientation::Horizontal, 10);
                row.add_css_class("monitor-card");
                let lbl = Label::new(Some(tz));
                lbl.add_css_class("settings-mono");
                lbl.set_halign(gtk4::Align::Start);
                lbl.set_hexpand(true);
                row.append(&lbl);

                let btn = Button::with_label(t("Uygula", "Apply"));
                btn.add_css_class("secondary-btn");
                let tz_c = tz.clone();
                let ap_c = apply_tz.clone();
                btn.connect_clicked(move |_| ap_c(tz_c.clone()));
                row.append(&btn);
                results_box.append(&row);
            }
        });
    }

    // NTP switch handler
    {
        let sup = suppress_switches.clone();
        let cl = fluid_cloud.clone();
        let rf = do_refresh.clone();
        ntp_switch.connect_state_set(move |sw, active| {
            if sup.get() {
                return glib::Propagation::Proceed;
            }
            sw.set_sensitive(false);
            let val = if active { "true" } else { "false" };
            let (tx, rx) = async_channel::bounded::<Result<(), String>>(1);
            std::thread::spawn(move || {
                let r = run_timedatectl_privileged(&["set-ntp", val]);
                let _ = tx.send_blocking(r);
            });
            let cl_done = cl.clone();
            let rf_done = rf.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(res) = rx.recv().await {
                    match res {
                        Ok(()) => cl_done.pulse(
                            if active {
                                t("Otomatik NTP eşitlemesi açıldı", "Automatic NTP sync enabled")
                            } else {
                                t("Otomatik NTP kapatıldı (manuel mod)", "Automatic NTP disabled (manual mode)")
                            },
                            FluidCloudTone::Success,
                            false,
                        ),
                        Err(e) => cl_done.pulse(&e, FluidCloudTone::Warning, false),
                    }
                    rf_done();
                }
            });
            glib::Propagation::Proceed
        });
    }

    // 24-hour clock format handler
    {
        let sup = suppress_switches.clone();
        let is_24 = use_24h.clone();
        let cl = fluid_cloud.clone();
        fmt_switch.connect_state_set(move |_, active| {
            if sup.get() {
                return glib::Propagation::Proceed;
            }
            is_24.set(active);
            let mode = if active { "24h" } else { "12h" };
            std::thread::spawn(move || {
                let _ = Command::new("gsettings")
                    .args(["set", "org.gnome.desktop.interface", "clock-format", mode])
                    .status();
                let cfg = solar_common::SolarConfig::load();
                let _ = solar_common::lock_clock::write_lock_clock_state(&cfg, Some(active));
            });
            cl.pulse(
                if active {
                    t("24 saat biçimi etkinleştirildi", "24-hour clock format enabled")
                } else {
                    t("12 saat biçimi etkinleştirildi", "12-hour clock format enabled")
                },
                FluidCloudTone::Success,
                false,
            );
            glib::Propagation::Proceed
        });
    }

    // Manual date & time apply handler
    {
        let de = date_entry.clone();
        let te = time_entry.clone();
        let cl = fluid_cloud.clone();
        let rf = do_refresh.clone();
        apply_man_btn.connect_clicked(move |btn| {
            let formatted = match validate_manual_datetime(&de.text(), &te.text()) {
                Ok(v) => v,
                Err(_) => {
                    cl.pulse(
                        t(
                            "Geçersiz biçim. Tarih YYYY-AA-GG, saat SS:DD olmalıdır.",
                            "Invalid format. Use YYYY-MM-DD for date and HH:MM for time.",
                        ),
                        FluidCloudTone::Warning,
                        false,
                    );
                    return;
                }
            };
            btn.set_sensitive(false);
            let (tx, rx) = async_channel::bounded::<Result<(), String>>(1);
            std::thread::spawn(move || {
                let r = run_timedatectl_privileged(&["set-time", &formatted]);
                let _ = tx.send_blocking(r);
            });
            let btn_done = btn.clone();
            let cl_done = cl.clone();
            let rf_done = rf.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(res) = rx.recv().await {
                    btn_done.set_sensitive(true);
                    match res {
                        Ok(()) => cl_done.pulse(
                            t("Sistem tarih ve saati güncellendi", "System date and time updated"),
                            FluidCloudTone::Success,
                            false,
                        ),
                        Err(e) => cl_done.pulse(&e, FluidCloudTone::Warning, false),
                    }
                    rf_done();
                }
            });
        });
    }

    do_refresh();
    tab
}

// =============================================================================
// Unit Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_nmcli_terse_unescapes_colons_and_backslashes() {
        let line = r"*:Home\:5G\\Lab:78:WPA2 WPA3:2C\:70\:4F\:27\:CF\:AA";
        let fields = split_nmcli_terse(line);
        assert_eq!(fields.len(), 5);
        assert_eq!(fields[0], "*");
        assert_eq!(fields[1], r"Home:5G\Lab");
        assert_eq!(fields[2], "78");
        assert_eq!(fields[3], "WPA2 WPA3");
        assert_eq!(fields[4], "2C:70:4F:27:CF:AA");
    }

    #[test]
    fn parse_nmcli_wifi_list_deduplicates_skips_hidden_and_sorts_active_first() {
        let raw = "\
 :CafeGuest:35:--:11\\:22\\:33\\:44\\:55\\:66\n\
 ::88:WPA2:AA\\:BB\\:CC\\:DD\\:EE\\:FF\n\
 :OfficeNet:40:WPA2:00\\:11\\:22\\:33\\:44\\:55\n\
*:OfficeNet:72:WPA2:00\\:11\\:22\\:33\\:44\\:56\n\
 :Home\\:WiFi:64:WPA2 WPA3:99\\:88\\:77\\:66\\:55\\:44\n";
        let mut saved = HashSet::new();
        saved.insert("Home:WiFi".to_string());

        let rows = parse_nmcli_wifi_list(raw, &saved);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].ssid, "OfficeNet");
        assert!(rows[0].in_use);
        assert_eq!(rows[0].signal, 72);
        assert_eq!(rows[1].ssid, "Home:WiFi");
        assert!(rows[1].is_saved);
        assert_eq!(rows[2].ssid, "CafeGuest");
        assert!(rows[2].security.is_empty());
    }

    #[test]
    fn parse_nmcli_active_connections_filters_loopback() {
        let raw = "\
Turktelekom_BlazeOS:802-11-wireless:wlo1:activated\n\
lo:loopback:lo:activated\n\
Wired connection 1:802-3-ethernet:enp0s3:activated\n";
        let rows = parse_nmcli_active_connections(raw);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].device, "wlo1");
        assert_eq!(rows[1].device, "enp0s3");
    }

    #[test]
    fn parse_bluetooth_controller_and_devices_merges_states() {
        let show_ok = "Controller DC:41:A9:B1:FD:1D (public)\n\tAlias: blazeos\n\tPowered: yes\n";
        let (avail, pwr, alias, mac) = parse_bluetooth_controller_show(show_ok);
        assert!(avail);
        assert!(pwr);
        assert_eq!(alias, "blazeos");
        assert_eq!(mac, "DC:41:A9:B1:FD:1D");

        let (avail_no, _, _, _) = parse_bluetooth_controller_show("No default controller available\n");
        assert!(!avail_no);

        let all = "Device 8E:96:64:4E:77:97 Infinix Buds Lite\nDevice AA:BB:CC:DD:EE:FF MX Master 3S\nDevice 11:22:33:44:55:66 Nearby Speaker\n";
        let paired = "Device 8E:96:64:4E:77:97 Infinix Buds Lite\nDevice AA:BB:CC:DD:EE:FF MX Master 3S\n";
        let connected = "Device AA:BB:CC:DD:EE:FF MX Master 3S\n";
        let devs = parse_bluetooth_devices(all, paired, connected);
        assert_eq!(devs.len(), 3);
        assert_eq!(devs[0].name, "MX Master 3S");
        assert!(devs[0].connected && devs[0].paired);
        assert_eq!(devs[1].name, "Infinix Buds Lite");
        assert!(devs[1].paired && !devs[1].connected);
        assert_eq!(devs[2].name, "Nearby Speaker");
        assert!(!devs[2].paired && !devs[2].connected);
    }

    #[test]
    fn parse_timedatectl_show_and_status_extract_timezone_and_ntp() {
        let show = "Timezone=Europe/Istanbul\nLocalRTC=no\nCanNTP=yes\nNTP=yes\nNTPSynchronized=yes\n";
        let st = parse_timedatectl_show(show);
        assert_eq!(st.timezone, "Europe/Istanbul");
        assert!(st.ntp_enabled);
        assert!(st.ntp_synced);
        assert!(!st.local_rtc);

        let status = "               Local time: Sal 2026-12-01 11:41:36 EST\n                Time zone: America/New_York (EST, -0500)\nSystem clock synchronized: no\n              NTP service: inactive\n          RTC in local TZ: yes\n";
        let st2 = parse_timedatectl_status(status);
        assert_eq!(st2.timezone, "America/New_York");
        assert!(!st2.ntp_enabled);
        assert!(!st2.ntp_synced);
        assert!(st2.local_rtc);
    }

    #[test]
    fn validate_manual_datetime_accepts_valid_and_rejects_invalid() {
        assert_eq!(
            validate_manual_datetime("2026-12-01", "14:35"),
            Ok("2026-12-01 14:35:00".to_string())
        );
        assert_eq!(
            validate_manual_datetime("2026-12-01", "09:05:30"),
            Ok("2026-12-01 09:05:30".to_string())
        );
        assert!(validate_manual_datetime("2026-13-01", "14:35").is_err());
        assert!(validate_manual_datetime("2026-12-01", "25:00").is_err());
        assert!(validate_manual_datetime("bad-date", "12:00").is_err());
    }
}
