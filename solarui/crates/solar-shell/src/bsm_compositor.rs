//! Native Wayland/Niri rootless macOS window compositor for BSM (`solar-shell bsm-compositor`).
//!
//! Connects to `bsmd`'s `$XDG_RUNTIME_DIR/bsm/compositor.sock` UNIX socket, renders each
//! macOS guest window as its own frameless transparent `gtk4::Window` backed by a
//! premultiplied BGRA `gdk4::MemoryTexture`, coordinates floating placement and Z-order
//! through `solar_niri::NiriClient`, and forwards keyboard, mouse, scroll, focus-loss,
//! and dropped-file events back to `bsmd`.

use blaze_bsm::guest_protocol::{
    gdk_hardware_keycode_to_qcode, read_message_sync, write_message_sync, CompositorToHost,
    HostToCompositor, WindowActionKind, WindowDescriptor,
};
use blaze_bsm::{require_non_root, BsmConfig, BsmPaths};
use gtk4::gdk::{self, MemoryFormat, MemoryTexture, ModifierType};
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Application, CssProvider, DropTarget, EventControllerKey, EventControllerMotion,
    EventControllerScroll, EventControllerScrollFlags, GestureClick, Picture, Window,
};
use niri_ipc::{Action, PositionChange, Request};
use solar_niri::NiriClient;
use std::cell::RefCell;
use std::collections::HashMap;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const COMP_CSS: &str = r#"
window.bsm-rootless {
    background: transparent;
    box-shadow: none;
    border: none;
}
"#;

const COMPOSITOR_APP_ID: &str = "tr.com.blazeos.bsm.compositor";

struct MacWindowView {
    window: Window,
    picture: Picture,
    title: String,
    width: i32,
    height: i32,
    x: i32,
    y: i32,
    niri_synced: bool,
}

enum IncomingEvent {
    Msg(HostToCompositor, Vec<u8>),
    Disconnected,
}

pub fn run_compositor(socket_override: Option<PathBuf>) {
    if let Err(msg) = require_non_root() {
        eprintln!("{msg}");
        std::process::exit(1);
    }

    let paths = match BsmPaths::from_env() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("bsm-compositor path error: {e:#}");
            std::process::exit(1);
        }
    };
    let sock_path = socket_override.unwrap_or_else(|| paths.compositor_socket.clone());
    let cfg = BsmConfig::load(&paths);
    let ctrl_as_command = cfg.ctrl_as_command;

    let app = Application::builder()
        .application_id(COMPOSITOR_APP_ID)
        .build();

    app.connect_activate(move |app| {
        let provider = CssProvider::new();
        provider.load_from_string(COMP_CSS);
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        // Hold application alive inside the async loop while waiting for macOS windows.
        let hold = app.hold();

        let (in_tx, in_rx) = async_channel::bounded::<IncomingEvent>(64);
        let writer_slot: Arc<Mutex<Option<UnixStream>>> = Arc::new(Mutex::new(None));
        let writer_bg = writer_slot.clone();
        let sock_bg = sock_path.clone();

        std::thread::spawn(move || loop {
            let Ok(stream) = UnixStream::connect(&sock_bg) else {
                std::thread::sleep(Duration::from_millis(600));
                continue;
            };
            let Ok(writer) = stream.try_clone() else {
                std::thread::sleep(Duration::from_millis(600));
                continue;
            };
            *writer_bg.lock().unwrap() = Some(writer);
            let mut reader = stream;
            loop {
                match read_message_sync::<_, HostToCompositor>(&mut reader) {
                    Ok((msg, bin)) => {
                        if in_tx.send_blocking(IncomingEvent::Msg(msg, bin)).is_err() {
                            return;
                        }
                    }
                    Err(_) => {
                        *writer_bg.lock().unwrap() = None;
                        let _ = in_tx.send_blocking(IncomingEvent::Disconnected);
                        break;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(600));
        });

        let send_host: Rc<dyn Fn(CompositorToHost)> = {
            let writer_slot = writer_slot.clone();
            Rc::new(move |msg: CompositorToHost| {
                if let Ok(mut guard) = writer_slot.lock() {
                    if let Some(ref mut w) = *guard {
                        if write_message_sync(w, &msg, &[]).is_err() {
                            *guard = None;
                        }
                    }
                }
            })
        };

        let windows: Rc<RefCell<HashMap<u64, MacWindowView>>> =
            Rc::new(RefCell::new(HashMap::new()));
        let app_weak = app.downgrade();

        glib::spawn_future_local(async move {
            let _keep_alive = hold;
            while let Ok(ev) = in_rx.recv().await {
                match ev {
                    IncomingEvent::Disconnected => {
                        let mut map = windows.borrow_mut();
                        for (_, view) in map.drain() {
                            view.window.close();
                        }
                    }
                    IncomingEvent::Msg(msg, bin) => match msg {
                        HostToCompositor::WindowUpsert { desc } => {
                            let Some(app_strong) = app_weak.upgrade() else {
                                continue;
                            };
                            upsert_window(
                                &app_strong,
                                &windows,
                                desc,
                                ctrl_as_command,
                                &send_host,
                            );
                        }
                        HostToCompositor::WindowDestroy { wid } => {
                            if let Some(view) = windows.borrow_mut().remove(&wid) {
                                view.window.close();
                            }
                        }
                        HostToCompositor::WindowFrame {
                            wid,
                            width,
                            height,
                            stride,
                            ..
                        } => {
                            let min_stride = width.checked_mul(4);
                            let needed = (stride as usize).checked_mul(height as usize);
                            if width == 0
                                || height == 0
                                || width > 8192
                                || height > 8192
                                || min_stride.is_none_or(|ms| stride < ms)
                                || needed.is_none_or(|n| bin.len() < n)
                            {
                                continue;
                            }
                            if let Some(view) = windows.borrow().get(&wid) {
                                let bytes = glib::Bytes::from_owned(bin);
                                let tex = MemoryTexture::new(
                                    width as i32,
                                    height as i32,
                                    MemoryFormat::B8g8r8a8Premultiplied,
                                    &bytes,
                                    stride as usize,
                                );
                                view.picture.set_paintable(Some(&tex));
                            }
                        }
                        HostToCompositor::SetFullscreen { wid, on } => {
                            if let Some(view) = windows.borrow().get(&wid) {
                                if on {
                                    view.window.fullscreen();
                                } else {
                                    view.window.unfullscreen();
                                }
                            }
                        }
                        HostToCompositor::Restack {
                            wids_bottom_to_top,
                            activate,
                        } => {
                            if activate {
                                if let Some(top_wid) = wids_bottom_to_top.last() {
                                    if let Some(view) = windows.borrow().get(top_wid) {
                                        view.window.present();
                                        sync_niri_focus(&view.title);
                                    }
                                }
                            }
                        }
                        HostToCompositor::SetUiScale { .. }
                        | HostToCompositor::ClipboardToHost { .. } => {}
                    },
                }
            }
        });
    });

    app.run_with_args::<&str>(&[]);
}

fn upsert_window(
    app: &Application,
    windows: &Rc<RefCell<HashMap<u64, MacWindowView>>>,
    desc: WindowDescriptor,
    ctrl_as_command: bool,
    send_host: &Rc<dyn Fn(CompositorToHost)>,
) {
    let mut map = windows.borrow_mut();
    if let Some(view) = map.get_mut(&desc.wid) {
        if view.title != desc.title {
            view.title = desc.title.clone();
            view.window.set_title(Some(&desc.title));
        }
        if view.width != desc.width || view.height != desc.height {
            view.width = desc.width;
            view.height = desc.height;
            view.window.set_default_size(desc.width, desc.height);
        }
        if !view.niri_synced || view.x != desc.x || view.y != desc.y {
            view.x = desc.x;
            view.y = desc.y;
            view.niri_synced = true;
            sync_niri_floating_rect(&view.title, desc.x, desc.y);
        }
        return;
    }

    let win = Window::builder()
        .application(app)
        .title(&desc.title)
        .decorated(false)
        .resizable(!desc.is_menu)
        .default_width(desc.width.max(32))
        .default_height(desc.height.max(24))
        .build();
    win.add_css_class("bsm-rootless");

    let picture = Picture::new();
    picture.set_can_shrink(true);
    picture.set_content_fit(gtk4::ContentFit::Fill);
    win.set_child(Some(&picture));

    let wid = desc.wid;

    // Keyboard input (evdev hardware keycode -> QEMU qcode, supporting Turkish ISO + Ctrl<->Cmd).
    let key_ctrl = EventControllerKey::new();
    {
        let tx = send_host.clone();
        key_ctrl.connect_key_pressed(move |_, _val, keycode, state| {
            if let Some(qcode) = gdk_hardware_keycode_to_qcode(keycode, ctrl_as_command) {
                tx(CompositorToHost::Key {
                    wid,
                    qcode: qcode.to_string(),
                    pressed: true,
                    modifiers: modifier_mask(state),
                });
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    {
        let tx = send_host.clone();
        key_ctrl.connect_key_released(move |_, _val, keycode, state| {
            if let Some(qcode) = gdk_hardware_keycode_to_qcode(keycode, ctrl_as_command) {
                tx(CompositorToHost::Key {
                    wid,
                    qcode: qcode.to_string(),
                    pressed: false,
                    modifiers: modifier_mask(state),
                });
            }
        });
    }
    win.add_controller(key_ctrl);

    // Pointer motion.
    let motion = EventControllerMotion::new();
    {
        let tx = send_host.clone();
        motion.connect_motion(move |_, x, y| {
            tx(CompositorToHost::MouseMove {
                wid,
                x: x.round() as i32,
                y: y.round() as i32,
            });
        });
    }
    win.add_controller(motion);

    // Mouse buttons (all buttons: 0 listens to left, middle, right).
    let click = GestureClick::new();
    click.set_button(0);
    {
        let tx = send_host.clone();
        click.connect_pressed(move |g, _n, x, y| {
            tx(CompositorToHost::MouseButton {
                wid,
                x: x.round() as i32,
                y: y.round() as i32,
                button: g.current_button().min(3) as u8,
                pressed: true,
            });
        });
    }
    {
        let tx = send_host.clone();
        click.connect_released(move |g, _n, x, y| {
            tx(CompositorToHost::MouseButton {
                wid,
                x: x.round() as i32,
                y: y.round() as i32,
                button: g.current_button().min(3) as u8,
                pressed: false,
            });
        });
    }
    win.add_controller(click);

    // Scrolling (vertical + horizontal).
    let scroll = EventControllerScroll::new(EventControllerScrollFlags::BOTH_AXES);
    {
        let tx = send_host.clone();
        scroll.connect_scroll(move |_, dx, dy| {
            tx(CompositorToHost::Scroll {
                wid,
                x: 0,
                y: 0,
                delta_x: dx as f32,
                delta_y: -dy as f32,
            });
            glib::Propagation::Stop
        });
    }
    win.add_controller(scroll);

    // Drag and drop files into macOS windows.
    let drop_target = DropTarget::new(gio::File::static_type(), gdk::DragAction::COPY);
    {
        let tx = send_host.clone();
        drop_target.connect_drop(move |_, val, _x, _y| {
            if let Ok(file) = val.get::<gio::File>() {
                if let Some(p) = file.path() {
                    tx(CompositorToHost::FilesDropped {
                        wid,
                        paths: vec![p.to_string_lossy().to_string()],
                    });
                    return true;
                }
            }
            false
        });
    }
    win.add_controller(drop_target);

    // Focus-loss safeguard prevents stuck keys in macOS guest.
    {
        let tx = send_host.clone();
        win.connect_is_active_notify(move |w| {
            if !w.is_active() {
                tx(CompositorToHost::FocusLost { wid });
            }
        });
    }

    // Forward compositor close request cleanly to macOS guest.
    {
        let tx = send_host.clone();
        win.connect_close_request(move |_| {
            tx(CompositorToHost::WindowAction {
                wid,
                action: WindowActionKind::Close,
            });
            glib::Propagation::Stop
        });
    }

    win.present();
    sync_niri_floating_rect(&desc.title, desc.x, desc.y);

    map.insert(
        desc.wid,
        MacWindowView {
            window: win,
            picture,
            title: desc.title,
            width: desc.width,
            height: desc.height,
            x: desc.x,
            y: desc.y,
            niri_synced: true,
        },
    );
}

fn modifier_mask(state: ModifierType) -> u32 {
    let mut m = 0u32;
    if state.contains(ModifierType::SHIFT_MASK) {
        m |= 1 << 0;
    }
    if state.contains(ModifierType::CONTROL_MASK) {
        m |= 1 << 1;
    }
    if state.contains(ModifierType::ALT_MASK) {
        m |= 1 << 2;
    }
    if state.contains(ModifierType::SUPER_MASK) || state.contains(ModifierType::META_MASK) {
        m |= 1 << 3;
    }
    m
}

fn sync_niri_floating_rect(title: &str, x: i32, y: i32) {
    if std::env::var_os("NIRI_SOCKET").is_none() {
        return;
    }
    let want_title = title.to_string();
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        let _ = rt.block_on(async move {
            let Ok(client) = NiriClient::new() else {
                return;
            };
            let Ok(wins) = client.get_windows().await else {
                return;
            };
            if let Some(target) = wins.into_iter().find(|w| {
                w.app_id.as_deref() == Some(COMPOSITOR_APP_ID)
                    && w.title.as_deref() == Some(&want_title)
            }) {
                let _ = client
                    .send_request(Request::Action(Action::MoveWindowToFloating {
                        id: Some(target.id),
                    }))
                    .await;
                let _ = client
                    .send_request(Request::Action(Action::MoveFloatingWindow {
                        id: Some(target.id),
                        x: PositionChange::SetFixed(x as f64),
                        y: PositionChange::SetFixed(y as f64),
                    }))
                    .await;
            }
        });
    });
}

fn sync_niri_focus(title: &str) {
    if std::env::var_os("NIRI_SOCKET").is_none() {
        return;
    }
    let want_title = title.to_string();
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        let _ = rt.block_on(async move {
            let Ok(client) = NiriClient::new() else {
                return;
            };
            let Ok(wins) = client.get_windows().await else {
                return;
            };
            if let Some(target) = wins.into_iter().find(|w| {
                w.app_id.as_deref() == Some(COMPOSITOR_APP_ID)
                    && w.title.as_deref() == Some(&want_title)
            }) {
                let _ = client.focus_window(target.id).await;
            }
        });
    });
}
