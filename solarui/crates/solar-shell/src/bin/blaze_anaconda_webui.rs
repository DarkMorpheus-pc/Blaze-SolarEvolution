//! Pure-Rust WebKitGTK 6.0 Host for Customized Stock Anaconda Cockpit WebUI.
//!
//! Replaces heavy Firefox 158 (~435–457 MB PSS, 5 processes) for the BlazeOS Live ISO
//! installer while keeping 100% of Fedora 45 Anaconda's official Cockpit WebUI, D-Bus
//! backend, Blivet storage engine, and BlazeOS customizations intact:
//! - Enforces `ROOT_EXECUTION_BLOCKED` on `euid == 0`.
//! - Confines in-WebView navigation strictly to loopback (`127.0.0.1` / `localhost` / `[::1]`)
//!   and Cockpit-internal `about:` / `blob:` / `data:` frames.
//! - Routes `extlink:` and external `http(s)` links safely to `xdg-open`, and
//!   `anaconda-gnome-control-center:` to `solar-settings`.
//! - Sets `WEBKIT_CACHE_MODEL_DOCUMENT_VIEWER` (0) and disables developer extras for minimal RAM.
//! - Identifies to Wayland/Niri as `app_id = "liveinst"` with dark GTK4 preference so
//!   Niri floating rules and PatternFly dark theme work identically across BIOS/UEFI.
//! - Retries transient `load-failed` events while `cockpit-ws` finishes starting, and exits
//!   with code `2` if `libwebkitgtk-6.0.so.4` is unavailable so `webui-desktop` can seamlessly
//!   fall back to Firefox.

use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const DEFAULT_WEBUI_URL: &str = "http://127.0.0.1/cockpit/@localhost/anaconda-webui/index.html";
const DEFAULT_TITLE: &str = "Blaze SolarEvolution Kurulum";
const MAX_LOAD_RETRIES: u32 = 30;
const LOAD_RETRY_DELAY_MS: u64 = 350;

#[derive(Clone, Debug, PartialEq, Eq)]
struct CliOptions {
    url: String,
    title: String,
    show_help: bool,
}

fn parse_cli_args(args: &[String]) -> Result<CliOptions, String> {
    let mut url = DEFAULT_WEBUI_URL.to_string();
    let mut title = DEFAULT_TITLE.to_string();
    let mut show_help = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                show_help = true;
            }
            "--url" => {
                let Some(val) = args.get(i + 1) else {
                    return Err("--url requires a value".to_string());
                };
                url = val.clone();
                i += 1;
            }
            "--title" => {
                let Some(val) = args.get(i + 1) else {
                    return Err("--title requires a value".to_string());
                };
                title = val.clone();
                i += 1;
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option: {other}"));
            }
            positional => {
                url = positional.to_string();
            }
        }
        i += 1;
    }

    if !show_help && !is_allowed_loopback_url(&url) {
        return Err(format!(
            "refusing non-loopback Anaconda WebUI URL (must be http://127.0.0.1 or http://localhost): {url}"
        ));
    }

    Ok(CliOptions {
        url,
        title,
        show_help,
    })
}

fn extract_scheme_and_host(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme_l = scheme.to_ascii_lowercase();
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    if authority.starts_with('[') {
        let end = authority.find(']')?;
        let host = authority[1..end].to_ascii_lowercase();
        if host.is_empty() {
            return None;
        }
        if let Some(after) = authority.get(end + 1..) {
            if !after.is_empty() {
                let port = after.strip_prefix(':')?;
                if port.parse::<u16>().is_err() {
                    return None;
                }
            }
        }
        return Some((scheme_l, host));
    }
    if let Some((host, port)) = authority.rsplit_once(':') {
        if host.is_empty() || port.parse::<u16>().is_err() {
            return None;
        }
        Some((scheme_l, host.to_ascii_lowercase()))
    } else {
        Some((scheme_l, authority.to_ascii_lowercase()))
    }
}

fn is_allowed_loopback_url(url: &str) -> bool {
    let Some((scheme, host)) = extract_scheme_and_host(url) else {
        return false;
    };
    scheme == "http" && matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1")
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum NavPolicy {
    AllowInWebView,
    OpenExternal(String),
    OpenSystemSettings,
    Ignore,
}

fn classify_navigation_uri(uri: &str, is_new_window: bool) -> NavPolicy {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return NavPolicy::Ignore;
    }
    let lower = trimmed.to_ascii_lowercase();

    // Anaconda WebUI custom protocol links
    if lower.starts_with("anaconda-gnome-control-center:") {
        return NavPolicy::OpenSystemSettings;
    }
    if lower.starts_with("extlink:") {
        let inner = trimmed[8..].trim();
        if let Some((scheme, host)) = extract_scheme_and_host(inner) {
            if matches!(scheme.as_str(), "http" | "https") && !host.is_empty() {
                return NavPolicy::OpenExternal(inner.to_string());
            }
        }
        return NavPolicy::Ignore;
    }

    if !is_new_window {
        if lower == "about:blank"
            || lower.starts_with("about:srcdoc")
            || lower.starts_with("data:")
            || (lower.starts_with("blob:") && is_allowed_loopback_url(&trimmed[5..]))
        {
            return NavPolicy::AllowInWebView;
        }
        if is_allowed_loopback_url(trimmed) {
            return NavPolicy::AllowInWebView;
        }
    }

    // External http(s) links (documentation, release notes) open in desktop browser instead of kiosk
    if let Some((scheme, host)) = extract_scheme_and_host(trimmed) {
        if matches!(scheme.as_str(), "http" | "https")
            && !host.is_empty()
            && !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1")
        {
            return NavPolicy::OpenExternal(trimmed.to_string());
        }
    }

    NavPolicy::Ignore
}

fn spawn_detached_reaped(program: &Path, args: &[&str]) {
    if !program.is_file() {
        return;
    }
    let prog = program.to_path_buf();
    let owned_args: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    std::thread::spawn(move || {
        if let Ok(mut child) = Command::new(&prog)
            .args(&owned_args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            let _ = child.wait();
        }
    });
}

// ---------------------------------------------------------------------------
// Dynamic FFI to libwebkitgtk-6.0.so.4 (zero extra crates, zero Python)
// ---------------------------------------------------------------------------

#[repr(C)]
struct GdkRgbaFfi {
    red: f32,
    green: f32,
    blue: f32,
    alpha: f32,
}

struct WebKitApi {
    web_view_new: unsafe extern "C" fn() -> *mut c_void,
    web_view_load_uri: unsafe extern "C" fn(*mut c_void, *const c_char),
    web_view_get_settings: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    web_view_get_context: Option<unsafe extern "C" fn(*mut c_void) -> *mut c_void>,
    web_context_set_cache_model: Option<unsafe extern "C" fn(*mut c_void, c_int)>,
    web_view_set_background_color: unsafe extern "C" fn(*mut c_void, *const GdkRgbaFfi),
    settings_set_dev_extras: unsafe extern "C" fn(*mut c_void, c_int),
    settings_set_smooth_scrolling: Option<unsafe extern "C" fn(*mut c_void, c_int)>,
    policy_decision_ignore: unsafe extern "C" fn(*mut c_void),
    nav_decision_get_action: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    nav_action_get_request: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    uri_request_get_uri: unsafe extern "C" fn(*mut c_void) -> *const c_char,
}

static WEBKIT_API: OnceLock<Option<WebKitApi>> = OnceLock::new();
static TARGET_URL: OnceLock<String> = OnceLock::new();
static LOAD_TRACKER: OnceLock<Mutex<LoadTracker>> = OnceLock::new();
static WEB_PROCESS_CRASH_RECOVERIES: AtomicU32 = AtomicU32::new(0);

fn load_tracker() -> &'static Mutex<LoadTracker> {
    LOAD_TRACKER.get_or_init(|| Mutex::new(LoadTracker::default()))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct LoadTracker {
    initial_load_completed: bool,
    current_load_committed: bool,
    current_load_failed: bool,
    retry_pending: bool,
    retry_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoadFailAction {
    ScheduleRetry,
    SuppressAlreadyQueued,
    ShowErrorPage,
}

impl LoadTracker {
    fn on_load_failed(&mut self, is_loopback_uri: bool) -> LoadFailAction {
        self.current_load_failed = true;
        if self.initial_load_completed || !is_loopback_uri {
            return LoadFailAction::ShowErrorPage;
        }
        if self.retry_pending {
            return LoadFailAction::SuppressAlreadyQueued;
        }
        if self.retry_count >= MAX_LOAD_RETRIES {
            return LoadFailAction::ShowErrorPage;
        }
        self.retry_count += 1;
        self.retry_pending = true;
        LoadFailAction::ScheduleRetry
    }

    fn on_retry_timer_fired(&mut self) -> bool {
        self.retry_pending = false;
        !self.initial_load_completed
    }

    // WebKitLoadEvent: 0 = STARTED, 1 = REDIRECTED, 2 = COMMITTED, 3 = FINISHED
    fn on_load_changed(&mut self, load_event: c_int) {
        match load_event {
            0 => {
                self.current_load_committed = false;
                self.current_load_failed = false;
            }
            2 => {
                self.current_load_committed = true;
            }
            3 => {
                if self.current_load_committed && !self.current_load_failed && !self.retry_pending {
                    self.initial_load_completed = true;
                    self.retry_count = 0;
                }
            }
            _ => {}
        }
    }

    fn on_web_process_recovery(&mut self) {
        self.initial_load_completed = false;
        self.current_load_committed = false;
        self.current_load_failed = false;
        self.retry_pending = false;
    }
}

fn load_webkit_api() -> Option<&'static WebKitApi> {
    WEBKIT_API
        .get_or_init(|| unsafe {
            let lib_name = CString::new("libwebkitgtk-6.0.so.4").ok()?;
            let handle = libc::dlopen(lib_name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
            if handle.is_null() {
                return None;
            }
            macro_rules! sym {
                ($name:literal) => {{
                    let Ok(cs) = CString::new($name) else {
                        libc::dlclose(handle);
                        return None;
                    };
                    let ptr = libc::dlsym(handle, cs.as_ptr());
                    if ptr.is_null() {
                        libc::dlclose(handle);
                        return None;
                    }
                    std::mem::transmute(ptr)
                }};
            }
            macro_rules! opt_sym {
                ($name:literal) => {{
                    CString::new($name).ok().and_then(|cs| {
                        let ptr = libc::dlsym(handle, cs.as_ptr());
                        if ptr.is_null() {
                            None
                        } else {
                            Some(std::mem::transmute(ptr))
                        }
                    })
                }};
            }
            Some(WebKitApi {
                web_view_new: sym!("webkit_web_view_new"),
                web_view_load_uri: sym!("webkit_web_view_load_uri"),
                web_view_get_settings: sym!("webkit_web_view_get_settings"),
                web_view_get_context: opt_sym!("webkit_web_view_get_context"),
                web_context_set_cache_model: opt_sym!("webkit_web_context_set_cache_model"),
                web_view_set_background_color: sym!("webkit_web_view_set_background_color"),
                settings_set_dev_extras: sym!("webkit_settings_set_enable_developer_extras"),
                settings_set_smooth_scrolling: opt_sym!("webkit_settings_set_enable_smooth_scrolling"),
                policy_decision_ignore: sym!("webkit_policy_decision_ignore"),
                nav_decision_get_action: sym!(
                    "webkit_navigation_policy_decision_get_navigation_action"
                ),
                nav_action_get_request: sym!("webkit_navigation_action_get_request"),
                uri_request_get_uri: sym!("webkit_uri_request_get_uri"),
            })
        })
        .as_ref()
}

// WebKitPolicyDecisionType:
// 0 = WEBKIT_POLICY_DECISION_TYPE_NAVIGATION_ACTION
// 1 = WEBKIT_POLICY_DECISION_TYPE_NEW_WINDOW_ACTION
// 2 = WEBKIT_POLICY_DECISION_TYPE_RESPONSE
unsafe extern "C" fn on_decide_policy(
    _web_view: *mut c_void,
    decision: *mut c_void,
    decision_type: c_int,
    _user_data: *mut c_void,
) -> c_int {
    if decision.is_null() || (decision_type != 0 && decision_type != 1) {
        return 0;
    }
    let Some(api) = load_webkit_api() else {
        return 0;
    };
    let action = (api.nav_decision_get_action)(decision);
    if action.is_null() {
        (api.policy_decision_ignore)(decision);
        return 1;
    }
    let req = (api.nav_action_get_request)(action);
    if req.is_null() {
        (api.policy_decision_ignore)(decision);
        return 1;
    }
    let uri_ptr = (api.uri_request_get_uri)(req);
    if uri_ptr.is_null() {
        (api.policy_decision_ignore)(decision);
        return 1;
    }
    let uri = CStr::from_ptr(uri_ptr).to_string_lossy();
    match classify_navigation_uri(&uri, decision_type == 1) {
        NavPolicy::AllowInWebView => 0,
        NavPolicy::OpenExternal(url) => {
            (api.policy_decision_ignore)(decision);
            spawn_detached_reaped(Path::new("/usr/bin/xdg-open"), &[&url]);
            1
        }
        NavPolicy::OpenSystemSettings => {
            (api.policy_decision_ignore)(decision);
            spawn_detached_reaped(Path::new("/usr/bin/solar-settings"), &[]);
            1
        }
        NavPolicy::Ignore => {
            (api.policy_decision_ignore)(decision);
            1
        }
    }
}

// Handles transient connection failures ONLY during initial Cockpit warmup on loopback URIs.
// Never reloads an already-loaded installer SPA or stacks overlapping retry timers.
unsafe extern "C" fn on_load_failed(
    web_view: *mut c_void,
    _load_event: c_int,
    failing_uri: *const c_char,
    _error: *mut c_void,
    _user_data: *mut c_void,
) -> c_int {
    let is_loopback_uri = if failing_uri.is_null() {
        true
    } else {
        let uri = CStr::from_ptr(failing_uri).to_string_lossy();
        is_allowed_loopback_url(&uri)
    };

    let action = {
        let mut tracker = load_tracker().lock().unwrap_or_else(|e| e.into_inner());
        tracker.on_load_failed(is_loopback_uri)
    };

    match action {
        LoadFailAction::ShowErrorPage => 0,
        LoadFailAction::SuppressAlreadyQueued => 1,
        LoadFailAction::ScheduleRetry => {
            let wv_addr = web_view as usize;
            // Keep WebView alive while retry timer is pending
            glib::gobject_ffi::g_object_ref(web_view as *mut glib::gobject_ffi::GObject);
            glib::timeout_add_local_once(Duration::from_millis(LOAD_RETRY_DELAY_MS), move || {
                let should_reload = {
                    let mut tracker = load_tracker().lock().unwrap_or_else(|e| e.into_inner());
                    tracker.on_retry_timer_fired()
                };
                let ptr = wv_addr as *mut c_void;
                if should_reload {
                    if let (Some(api), Some(url)) = (load_webkit_api(), TARGET_URL.get()) {
                        if let Ok(c_uri) = CString::new(url.as_str()) {
                            (api.web_view_load_uri)(ptr, c_uri.as_ptr());
                        }
                    }
                }
                glib::gobject_ffi::g_object_unref(ptr as *mut glib::gobject_ffi::GObject);
            });
            1 // TRUE: suppress transient error page during Cockpit warmup
        }
    }
}

// Track committed/failed state across WebKitLoadEvent transitions so the FINISHED event
// emitted after a suppressed load-failed does NOT falsely mark initial load complete.
// WebKitLoadEvent: 0 = STARTED, 2 = COMMITTED, 3 = FINISHED
unsafe extern "C" fn on_load_changed(
    _web_view: *mut c_void,
    load_event: c_int,
    _user_data: *mut c_void,
) {
    let mut tracker = load_tracker().lock().unwrap_or_else(|e| e.into_inner());
    tracker.on_load_changed(load_event);
}

// Recover once on WebProcess crash; exit with code 2 on repeated crash so webui-desktop can fall back.
// WebKitWebProcessTerminationReason: 0 = CRASHED, 1 = EXCEEDED_MEMORY_LIMIT
unsafe extern "C" fn on_web_process_terminated(
    web_view: *mut c_void,
    reason: c_int,
    _user_data: *mut c_void,
) {
    let prev = WEB_PROCESS_CRASH_RECOVERIES.fetch_add(1, Ordering::Relaxed);
    eprintln!(
        "blaze-anaconda-webui: WebKitWebProcess terminated (reason={reason}, recovery={prev})"
    );
    if prev == 0 {
        {
            let mut tracker = load_tracker().lock().unwrap_or_else(|e| e.into_inner());
            tracker.on_web_process_recovery();
        }
        if let (Some(api), Some(url)) = (load_webkit_api(), TARGET_URL.get()) {
            if let Ok(c_uri) = CString::new(url.as_str()) {
                (api.web_view_load_uri)(web_view, c_uri.as_ptr());
                return;
            }
        }
    }
    std::process::exit(2);
}

// Defer closing the GTK4 window to the next main-loop tick so WebKitWebView finishes emitting
// its "close" signal before its parent window destroys it.
unsafe extern "C" fn on_web_view_close(_web_view: *mut c_void, user_data: *mut c_void) {
    if user_data.is_null() {
        return;
    }
    let weak = &*(user_data as *const glib::WeakRef<gtk4::ApplicationWindow>);
    if let Some(win) = weak.upgrade() {
        glib::idle_add_local_once(move || {
            win.close();
        });
    }
}

unsafe extern "C" fn drop_window_weak_ref(user_data: *mut c_void, _closure: *mut glib::gobject_ffi::GClosure) {
    if !user_data.is_null() {
        drop(Box::from_raw(
            user_data as *mut glib::WeakRef<gtk4::ApplicationWindow>,
        ));
    }
}

fn launch_window(opts: CliOptions) -> i32 {
    let Some(api) = load_webkit_api() else {
        eprintln!("blaze-anaconda-webui: libwebkitgtk-6.0.so.4 not available");
        return 2;
    };
    let _ = TARGET_URL.set(opts.url.clone());

    // Wayland app_id MUST be "liveinst" so Niri's floating rule and E2E window gate match cleanly.
    glib::set_prgname(Some("liveinst"));

    let app = gtk4::Application::builder()
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();

    let url = opts.url;
    let title = opts.title;

    app.connect_activate(move |gtk_app| {
        if let Some(settings) = gtk4::Settings::default() {
            // Ensure PatternFly / Cockpit Anaconda WebUI renders in its native dark theme
            settings.set_gtk_application_prefer_dark_theme(true);
        }

        let provider = gtk4::CssProvider::new();
        provider.load_from_string(
            "window.anaconda-webui-win { background: #292929; color: #f0f0f0; }\n\
             .anaconda-drag-strip { background: transparent; }",
        );
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        // Borderless floating kiosk window matching Fedora's anaconda-webui live theme:
        // PatternFly's blue top masthead starts directly at y=0 (no duplicate titlebar),
        // while a slim top-center WindowHandle allows dragging the window cleanly in Niri.
        let win = gtk4::ApplicationWindow::builder()
            .application(gtk_app)
            .title(&title)
            .default_width(1050)
            .default_height(656)
            .decorated(false)
            .icon_name("org.fedoraproject.AnacondaInstaller")
            .build();
        win.add_css_class("anaconda-webui-win");

        unsafe {
            let wv_ptr = (api.web_view_new)();
            if wv_ptr.is_null() {
                eprintln!("blaze-anaconda-webui: webkit_web_view_new returned null");
                std::process::exit(2);
            }

            // Minimal-RAM document viewer cache model (0 = WEBKIT_CACHE_MODEL_DOCUMENT_VIEWER)
            if let (Some(get_ctx), Some(set_cache)) =
                (api.web_view_get_context, api.web_context_set_cache_model)
            {
                let ctx = get_ctx(wv_ptr);
                if !ctx.is_null() {
                    set_cache(ctx, 0);
                }
            }

            let settings = (api.web_view_get_settings)(wv_ptr);
            if !settings.is_null() {
                (api.settings_set_dev_extras)(settings, 0);
                if let Some(set_smooth) = api.settings_set_smooth_scrolling {
                    set_smooth(settings, 1);
                }
            }

            // Cockpit PatternFly dark surface (#292929) eliminates white flash on startup
            let bg = GdkRgbaFfi {
                red: 41.0 / 255.0,
                green: 41.0 / 255.0,
                blue: 41.0 / 255.0,
                alpha: 1.0,
            };
            (api.web_view_set_background_color)(wv_ptr, &bg);

            if let Ok(sig) = CString::new("decide-policy") {
                glib::gobject_ffi::g_signal_connect_data(
                    wv_ptr as *mut glib::gobject_ffi::GObject,
                    sig.as_ptr(),
                    Some(std::mem::transmute::<
                        unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, *mut c_void) -> c_int,
                        unsafe extern "C" fn(),
                    >(on_decide_policy)),
                    std::ptr::null_mut(),
                    None,
                    0,
                );
            }
            if let Ok(sig) = CString::new("load-failed") {
                glib::gobject_ffi::g_signal_connect_data(
                    wv_ptr as *mut glib::gobject_ffi::GObject,
                    sig.as_ptr(),
                    Some(std::mem::transmute::<
                        unsafe extern "C" fn(
                            *mut c_void,
                            c_int,
                            *const c_char,
                            *mut c_void,
                            *mut c_void,
                        ) -> c_int,
                        unsafe extern "C" fn(),
                    >(on_load_failed)),
                    std::ptr::null_mut(),
                    None,
                    0,
                );
            }
            if let Ok(sig) = CString::new("load-changed") {
                glib::gobject_ffi::g_signal_connect_data(
                    wv_ptr as *mut glib::gobject_ffi::GObject,
                    sig.as_ptr(),
                    Some(std::mem::transmute::<
                        unsafe extern "C" fn(*mut c_void, c_int, *mut c_void),
                        unsafe extern "C" fn(),
                    >(on_load_changed)),
                    std::ptr::null_mut(),
                    None,
                    0,
                );
            }
            if let Ok(sig) = CString::new("web-process-terminated") {
                glib::gobject_ffi::g_signal_connect_data(
                    wv_ptr as *mut glib::gobject_ffi::GObject,
                    sig.as_ptr(),
                    Some(std::mem::transmute::<
                        unsafe extern "C" fn(*mut c_void, c_int, *mut c_void),
                        unsafe extern "C" fn(),
                    >(on_web_process_terminated)),
                    std::ptr::null_mut(),
                    None,
                    0,
                );
            }

            if let Ok(sig) = CString::new("close") {
                let raw_weak = Box::into_raw(Box::new(win.downgrade()));
                let handler_id = glib::gobject_ffi::g_signal_connect_data(
                    wv_ptr as *mut glib::gobject_ffi::GObject,
                    sig.as_ptr(),
                    Some(std::mem::transmute::<
                        unsafe extern "C" fn(*mut c_void, *mut c_void),
                        unsafe extern "C" fn(),
                    >(on_web_view_close)),
                    raw_weak as *mut c_void,
                    Some(drop_window_weak_ref),
                    0,
                );
                if handler_id == 0 {
                    drop(Box::from_raw(raw_weak));
                }
            }

            if let Ok(c_uri) = CString::new(url.as_str()) {
                (api.web_view_load_uri)(wv_ptr, c_uri.as_ptr());
            }

            let widget: gtk4::Widget =
                glib::translate::from_glib_none(wv_ptr as *mut gtk4::ffi::GtkWidget);
            widget.set_vexpand(true);
            widget.set_hexpand(true);

            let overlay = gtk4::Overlay::new();
            overlay.set_child(Some(&widget));

            // Narrow top-center drag handle leaves left brand area and right kebab menu untouched
            let drag_handle = gtk4::WindowHandle::new();
            drag_handle.add_css_class("anaconda-drag-strip");
            drag_handle.set_halign(gtk4::Align::Center);
            drag_handle.set_valign(gtk4::Align::Start);
            drag_handle.set_size_request(360, 12);
            overlay.add_overlay(&drag_handle);

            win.set_child(Some(&overlay));
        }

        win.present();
    });

    app.run_with_args::<&str>(&[]).into()
}

fn main() {
    if unsafe { libc::geteuid() } == 0 {
        eprintln!(
            "blaze-anaconda-webui: ROOT_EXECUTION_BLOCKED — run as desktop user (not root)."
        );
        std::process::exit(1);
    }

    let args: Vec<String> = std::env::args().collect();
    let opts = match parse_cli_args(&args) {
        Ok(o) => o,
        Err(err) => {
            eprintln!("blaze-anaconda-webui: {err}");
            std::process::exit(1);
        }
    };

    if opts.show_help {
        println!(
            "Usage: blaze-anaconda-webui [--url <loopback-url>] [--title <title>] [loopback-url]\n\
             Pure-Rust WebKitGTK 6.0 host for BlazeOS customized Anaconda Cockpit WebUI."
        );
        return;
    }

    std::process::exit(launch_window(opts));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parser_accepts_default_and_positional_loopback_urls() {
        let def = parse_cli_args(&["blaze-anaconda-webui".into()]).unwrap();
        assert_eq!(def.url, DEFAULT_WEBUI_URL);
        assert!(!def.show_help);

        let pos = parse_cli_args(&[
            "blaze-anaconda-webui".into(),
            "http://127.0.0.1/cockpit/@localhost/anaconda-webui/index.html".into(),
        ])
        .unwrap();
        assert_eq!(
            pos.url,
            "http://127.0.0.1/cockpit/@localhost/anaconda-webui/index.html"
        );

        let flag = parse_cli_args(&[
            "blaze-anaconda-webui".into(),
            "--url".into(),
            "http://localhost:9090/cockpit/@localhost/anaconda-webui/index.html".into(),
            "--title".into(),
            "BlazeOS".into(),
        ])
        .unwrap();
        assert_eq!(flag.title, "BlazeOS");
    }

    #[test]
    fn cli_parser_rejects_remote_or_file_urls() {
        assert!(parse_cli_args(&[
            "blaze-anaconda-webui".into(),
            "https://example.com/evil".into(),
        ])
        .is_err());
        assert!(parse_cli_args(&[
            "blaze-anaconda-webui".into(),
            "file:///etc/passwd".into(),
        ])
        .is_err());
        assert!(parse_cli_args(&[
            "blaze-anaconda-webui".into(),
            "http://127.0.0.1@evil.com/".into(),
        ])
        .is_err());
    }

    #[test]
    fn navigation_policy_confines_webview_and_routes_anaconda_protocols() {
        assert_eq!(
            classify_navigation_uri(
                "http://127.0.0.1/cockpit/@localhost/anaconda-webui/index.html",
                false
            ),
            NavPolicy::AllowInWebView
        );
        assert_eq!(
            classify_navigation_uri("http://localhost/cockpit/@localhost/storage/index.html", false),
            NavPolicy::AllowInWebView
        );
        assert_eq!(
            classify_navigation_uri("about:blank", false),
            NavPolicy::AllowInWebView
        );
        assert_eq!(
            classify_navigation_uri("blob:http://127.0.0.1/1234-5678", false),
            NavPolicy::AllowInWebView
        );
        assert_eq!(
            classify_navigation_uri("blob:http://[::1]/1234-5678", false),
            NavPolicy::AllowInWebView
        );
        // Reject blob: lookalike host/userinfo bypasses and empty-host URLs
        assert_eq!(
            classify_navigation_uri("blob:http://localhost.evil.com/1234", false),
            NavPolicy::Ignore
        );
        assert_eq!(
            classify_navigation_uri("blob:http://127.0.0.1@evil.com/1234", false),
            NavPolicy::Ignore
        );
        assert_eq!(
            classify_navigation_uri("http://:80/empty-host", false),
            NavPolicy::Ignore
        );
        assert_eq!(
            classify_navigation_uri("http://[]:80/empty-v6", false),
            NavPolicy::Ignore
        );
        assert_eq!(
            classify_navigation_uri("extlink:https://docs.fedoraproject.org/en-US/fedora/", false),
            NavPolicy::OpenExternal("https://docs.fedoraproject.org/en-US/fedora/".into())
        );
        assert_eq!(
            classify_navigation_uri("anaconda-gnome-control-center:wifi", false),
            NavPolicy::OpenSystemSettings
        );
        assert_eq!(
            classify_navigation_uri("https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution", true),
            NavPolicy::OpenExternal(
                "https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution".into()
            )
        );
        // Never allow local file:// or javascript: navigation or new-window loopback popups
        assert_eq!(
            classify_navigation_uri("file:///etc/shadow", false),
            NavPolicy::Ignore
        );
        assert_eq!(
            classify_navigation_uri("javascript:alert(1)", false),
            NavPolicy::Ignore
        );
        assert_eq!(
            classify_navigation_uri("extlink:file:///etc/passwd", false),
            NavPolicy::Ignore
        );
    }

    #[test]
    fn load_tracker_handles_warmup_failure_retry_commit_finish_and_crash_recovery() {
        let mut st = LoadTracker::default();

        // 1. Initial load starts, fails transiently before commit, WebKitGTK still emits FINISHED (3)
        st.on_load_changed(0);
        assert_eq!(st.on_load_failed(true), LoadFailAction::ScheduleRetry);
        // Duplicate failure while retry is pending must not stack timers
        assert_eq!(st.on_load_failed(true), LoadFailAction::SuppressAlreadyQueued);
        // WebKitGTK emits FINISHED (3) immediately after load-failed returns TRUE:
        // must NOT mark initial load completed or cancel the retry!
        st.on_load_changed(3);
        assert!(!st.initial_load_completed);
        assert!(st.retry_pending);

        // 2. Retry timer fires -> MUST proceed to reload TARGET_URL
        assert!(st.on_retry_timer_fired());
        assert!(!st.retry_pending);

        // 3. Reload succeeds: STARTED (0) -> COMMITTED (2) -> FINISHED (3)
        st.on_load_changed(0);
        assert!(!st.current_load_committed && !st.current_load_failed);
        st.on_load_changed(2);
        assert!(st.current_load_committed);
        st.on_load_changed(3);
        assert!(st.initial_load_completed);
        assert_eq!(st.retry_count, 0);

        // 4. Subsequent cancelled/failed navigation after SPA is loaded must NOT reload TARGET_URL
        assert_eq!(st.on_load_failed(true), LoadFailAction::ShowErrorPage);
        assert!(st.initial_load_completed);

        // 5. WebProcess crash recovery resets tracker cleanly for retry
        st.on_web_process_recovery();
        assert!(!st.initial_load_completed);
        assert!(!st.current_load_committed);
        assert!(!st.current_load_failed);
        assert!(!st.retry_pending);
        assert_eq!(st.on_load_failed(true), LoadFailAction::ScheduleRetry);
    }
}
