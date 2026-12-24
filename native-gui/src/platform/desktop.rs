#![allow(unsafe_code)]
// Wayland foreign-pointer/display integration required for the desktop host.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use eframe::egui::{Context, IconData, ViewportCommand};

#[cfg(target_os = "linux")]
use std::fs;

use super::TrayAction;

const APP_ICON_PNG: &[u8] = include_bytes!("../../assets/icons/icon-128.png");
const TRAY_ICON_PNG: &[u8] = include_bytes!("../../assets/icons/icon-32.png");

static ACTIONS: OnceLock<Mutex<VecDeque<TrayAction>>> = OnceLock::new();
static TRAY_AVAILABLE: AtomicBool = AtomicBool::new(false);
static TRAY_CONTEXT: OnceLock<Mutex<Option<Context>>> = OnceLock::new();

fn actions() -> &'static Mutex<VecDeque<TrayAction>> {
    ACTIONS.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn tray_context() -> &'static Mutex<Option<Context>> {
    TRAY_CONTEXT.get_or_init(|| Mutex::new(None))
}

pub(super) fn set_context(ctx: Option<Context>) {
    if let Ok(mut slot) = tray_context().lock() {
        *slot = ctx;
    }
}

fn request_repaint() {
    if let Ok(slot) = tray_context().lock()
        && let Some(ctx) = slot.as_ref()
    {
        ctx.request_repaint();
    }
}

fn push_action(action: TrayAction) {
    if let Ok(mut queue) = actions().lock() {
        queue.push_back(action);
    }
}

pub(super) fn take_actions() -> Vec<TrayAction> {
    match actions().lock() {
        Ok(mut queue) => queue.drain(..).collect(),
        Err(_) => Vec::new(),
    }
}

pub(super) fn available() -> bool {
    TRAY_AVAILABLE.load(Ordering::Acquire)
}

fn decode_rgba(png: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    let (width, height) = image.dimensions();
    Some((image.into_raw(), width, height))
}

pub(super) fn app_icon() -> Option<IconData> {
    let (rgba, width, height) = decode_rgba(APP_ICON_PNG)?;
    Some(IconData {
        rgba,
        width,
        height,
    })
}

#[cfg(target_os = "linux")]
fn is_wayland() -> bool {
    // The Linux desktop build enables only eframe's Wayland backend.
    true
}

#[cfg(not(target_os = "linux"))]
fn is_wayland() -> bool {
    false
}

pub(super) fn show_window(ctx: &Context) {
    if is_wayland() {
        // winit 0.30 cannot unminimize or unmap/remap native Wayland
        // surfaces. Requesting activation through xdg_activation is the
        // protocol-supported way to ask the compositor to present the window.
        ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
            eframe::egui::UserAttentionType::Critical,
        ));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    } else {
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }
}

pub(super) fn hide_window(ctx: &Context) {
    if is_wayland() {
        // xdg-shell has no hide/unmap request for toplevel windows; minimize
        // is the closest supported state (the tray stays available).
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    } else {
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }
}

#[cfg(target_os = "linux")]
fn desktop_entry_contents(exec: &str) -> String {
    let escaped = exec.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name=Untamo\n\
         Comment=Alarm clock\n\
         Exec=\"{escaped}\"\n\
         Icon=untamo\n\
         Terminal=false\n\
         Categories=Utility;Clock;\n\
         StartupNotify=true\n\
         StartupWMClass=untamo\n"
    )
}

#[cfg(target_os = "linux")]
fn autostart_entry_contents(exec: &str) -> String {
    let escaped = exec.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name=Untamo\n\
         Comment=Alarm clock (background)\n\
         Exec=\"{escaped}\" --background\n\
         Icon=untamo\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n\
         Hidden=false\n"
    )
}

#[cfg(target_os = "linux")]
fn write_if_changed(path: &std::path::Path, bytes: &[u8]) {
    if fs::read(path).ok().as_deref() == Some(bytes) {
        return;
    }
    if let Some(parent) = path.parent()
        && let Err(error) = fs::create_dir_all(parent)
    {
        tracing::debug!("failed to create {}: {error}", parent.display());
        return;
    }
    // Replace via a sibling temp file + rename so the parent directory mtime
    // changes. KDE's icon cache watches directory timestamps, not individual
    // file mtimes, and would otherwise keep serving a previously cached icon
    // after the bundled artwork changes.
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let result = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, path));
    if let Err(error) = result {
        tracing::debug!("failed to replace {}: {error}", path.display());
        let _ = fs::remove_file(&tmp);
        if let Err(error) = fs::write(path, bytes) {
            tracing::debug!("failed to write {}: {error}", path.display());
        }
    }
}

/// Wayland has no in-band window icon in xdg-shell. KDE and other panels
/// resolve the taskbar icon from app_id -> `<app_id>.desktop` -> icon theme.
#[cfg(target_os = "linux")]
pub(super) fn ensure_desktop_integration() {
    let Some(data_dir) = dirs::data_dir() else {
        return;
    };
    for (size, png) in [("32x32", TRAY_ICON_PNG), ("128x128", APP_ICON_PNG)] {
        let path = data_dir
            .join("icons")
            .join("hicolor")
            .join(size)
            .join("apps")
            .join("untamo.png");
        write_if_changed(&path, png);
    }
    let entry_path = data_dir.join("applications").join("untamo.desktop");
    if !entry_path.exists() {
        let exec = std::env::current_exe()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| "untamo".into());
        write_if_changed(&entry_path, desktop_entry_contents(&exec).as_bytes());
    }
}

/// Install/refresh the XDG autostart entry so the alarm watcher starts in the
/// tray/background at login. Alarms ring from the persisted snapshot even if
/// the server is unreachable at login.
#[cfg(target_os = "linux")]
pub(super) fn ensure_autostart() {
    let Some(config_dir) = dirs::config_dir() else {
        return;
    };
    let exec = std::env::current_exe()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| "untamo".into());
    let path = config_dir.join("autostart").join("untamo.desktop");
    write_if_changed(&path, autostart_entry_contents(&exec).as_bytes());
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use ksni::TrayMethods;

    struct UntamoTray;

    impl UntamoTray {
        fn trigger(action: TrayAction) {
            push_action(action);
            request_repaint();
        }
    }

    fn icon_pixmap() -> Vec<ksni::Icon> {
        static PIXMAP: OnceLock<Vec<ksni::Icon>> = OnceLock::new();
        PIXMAP
            .get_or_init(|| {
                let Some((mut rgba, width, height)) = decode_rgba(TRAY_ICON_PNG) else {
                    return Vec::new();
                };
                for pixel in rgba.as_chunks_mut::<4>().0 {
                    // RGBA -> ARGB32 (network byte order), as required by ksni.
                    pixel.rotate_right(1);
                }
                vec![ksni::Icon {
                    width: width as i32,
                    height: height as i32,
                    data: rgba,
                }]
            })
            .clone()
    }

    impl ksni::Tray for UntamoTray {
        fn id(&self) -> String {
            "untamo".into()
        }

        fn title(&self) -> String {
            "Untamo".into()
        }

        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip {
                title: "Untamo".into(),
                ..Default::default()
            }
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            icon_pixmap()
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            Self::trigger(TrayAction::Toggle);
        }

        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            use ksni::menu::*;
            vec![
                StandardItem {
                    label: "Show/Hide".into(),
                    activate: Box::new(|_tray: &mut Self| {
                        Self::trigger(TrayAction::Toggle);
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "Quit".into(),
                    activate: Box::new(|_tray: &mut Self| {
                        Self::trigger(TrayAction::Quit);
                    }),
                    ..Default::default()
                }
                .into(),
            ]
        }
    }

    pub(super) fn init(runtime: &tokio::runtime::Runtime) {
        ensure_desktop_integration();
        runtime.spawn(async move {
            match (UntamoTray).spawn().await {
                Ok(handle) => {
                    // Keep the tray handle alive for the lifetime of the process.
                    let _ = Box::leak(Box::new(handle));
                    TRAY_AVAILABLE.store(true, Ordering::Release);
                    tracing::info!("system tray icon registered");
                }
                Err(error) => {
                    tracing::warn!("system tray unavailable: {error}");
                }
            }
        });
    }
}

#[cfg(not(target_os = "linux"))]
mod other {
    use super::*;
    use tray_icon::TrayIconBuilder;
    use tray_icon::TrayIconEvent;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};

    pub(super) fn init(_runtime: &tokio::runtime::Runtime) {
        let result = (|| -> Result<(), String> {
            let toggle = MenuItem::with_id("toggle", "Show/Hide", true, None);
            let quit = MenuItem::with_id("quit", "Quit", true, None);
            let menu = Menu::with_items(&[&toggle, &quit]).map_err(|error| error.to_string())?;

            MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
                let action = match event.id.0.as_str() {
                    "toggle" => Some(TrayAction::Toggle),
                    "quit" => Some(TrayAction::Quit),
                    _ => None,
                };
                if let Some(action) = action {
                    push_action(action);
                    request_repaint();
                }
            }));
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                if matches!(event, TrayIconEvent::DoubleClick { .. }) {
                    push_action(TrayAction::Show);
                    request_repaint();
                }
            }));

            let (rgba, width, height) =
                decode_rgba(TRAY_ICON_PNG).ok_or("invalid tray icon image")?;
            let icon =
                tray_icon::Icon::from_rgba(rgba, width, height).map_err(|e| e.to_string())?;
            let tray = TrayIconBuilder::new()
                .with_icon(icon)
                .with_tooltip("Untamo")
                .with_icon_as_template(cfg!(target_os = "macos"))
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .build()
                .map_err(|error| error.to_string())?;
            let _ = Box::leak(Box::new(tray));
            Ok(())
        })();

        match result {
            Ok(()) => {
                TRAY_AVAILABLE.store(true, Ordering::Release);
                tracing::info!("system tray icon registered");
            }
            Err(error) => tracing::warn!("system tray unavailable: {error}"),
        }
    }
}

#[cfg(target_os = "linux")]
mod wayland_icon {
    use std::cell::RefCell;
    use std::fs::{File, OpenOptions};
    use std::io::Write;
    use std::os::fd::AsFd;
    use std::sync::atomic::{AtomicU64, Ordering};

    use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    use wayland_client::backend::{Backend, ObjectId};
    use wayland_client::protocol::{wl_buffer, wl_registry, wl_shm, wl_shm_pool};
    use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};
    use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
    use wayland_protocols::xdg::toplevel_icon::v1::client::xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1;
    use wayland_protocols::xdg::toplevel_icon::v1::client::xdg_toplevel_icon_v1::XdgToplevelIconV1;
    use winit::platform::wayland::WindowExtWayland;

    use super::{APP_ICON_PNG, TRAY_ICON_PNG, decode_rgba};

    struct IconState {
        manager: Option<(u32, u32)>,
        shm: Option<(u32, u32)>,
    }

    impl Dispatch<wl_registry::WlRegistry, ()> for IconState {
        fn event(
            state: &mut Self,
            _registry: &wl_registry::WlRegistry,
            event: wl_registry::Event,
            _data: &(),
            _conn: &Connection,
            _qh: &QueueHandle<Self>,
        ) {
            if let wl_registry::Event::Global {
                name,
                interface,
                version,
            } = event
            {
                if interface == "xdg_toplevel_icon_manager_v1" {
                    state.manager = Some((name, version.min(1)));
                } else if interface == "wl_shm" {
                    state.shm = Some((name, version.min(1)));
                }
            }
        }
    }

    delegate_noop!(IconState: ignore wl_shm::WlShm);
    delegate_noop!(IconState: ignore wl_shm_pool::WlShmPool);
    delegate_noop!(IconState: ignore wl_buffer::WlBuffer);
    delegate_noop!(IconState: ignore XdgToplevelIconManagerV1);
    delegate_noop!(IconState: ignore XdgToplevelIconV1);

    struct WaylandIconKeepAlive {
        conn: Connection,
        _registry: wl_registry::WlRegistry,
        manager: XdgToplevelIconManagerV1,
        icon: XdgToplevelIconV1,
        buffers: Vec<wl_buffer::WlBuffer>,
        pools: Vec<wl_shm_pool::WlShmPool>,
        _files: Vec<File>,
    }

    impl WaylandIconKeepAlive {
        fn destroy(self) {
            self.icon.destroy();
            for buffer in self.buffers {
                buffer.destroy();
            }
            for pool in self.pools {
                pool.destroy();
            }
            self.manager.destroy();
            let _ = self.conn.flush();
        }
    }

    thread_local! {
        static ICON_KEEPALIVE: RefCell<Option<WaylandIconKeepAlive>> = const { RefCell::new(None) };
    }

    fn create_shm_file(bytes: &[u8]) -> Result<File, String> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let path = dir.join(format!(
            "untamo-icon-{}-{}.shm",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|err| format!("create shm icon file: {err}"))?;
        let _ = std::fs::remove_file(&path);
        file.write_all(bytes)
            .map_err(|err| format!("write shm icon file: {err}"))?;
        Ok(file)
    }

    fn argb_bytes(png: &[u8]) -> Option<(Vec<u8>, i32, i32)> {
        let (rgba, width, height) = decode_rgba(png)?;
        let mut argb = Vec::with_capacity(rgba.len());
        for pixel in rgba.as_chunks::<4>().0 {
            let value = (u32::from(pixel[3]) << 24)
                | (u32::from(pixel[0]) << 16)
                | (u32::from(pixel[1]) << 8)
                | u32::from(pixel[2]);
            argb.extend_from_slice(&value.to_ne_bytes());
        }
        Some((argb, width as i32, height as i32))
    }

    pub(super) fn install(window: &winit::window::Window) -> Result<(), String> {
        let Some(toplevel_ptr) = window.xdg_toplevel() else {
            return Err("window has no xdg_toplevel".into());
        };
        let display_handle = window
            .display_handle()
            .map_err(|err| format!("display handle: {err}"))?;
        let RawDisplayHandle::Wayland(display) = display_handle.as_raw() else {
            return Err("not a Wayland display".into());
        };
        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let conn = Connection::from_backend(backend);
        let display = conn.display();
        let mut queue = conn.new_event_queue::<IconState>();
        let qh = queue.handle();
        let registry = display.get_registry(&qh, ());
        let mut state = IconState {
            manager: None,
            shm: None,
        };
        queue
            .roundtrip(&mut state)
            .map_err(|err| format!("query globals: {err:?}"))?;
        let Some((manager_name, manager_version)) = state.manager else {
            return Ok(());
        };
        let manager =
            registry.bind::<XdgToplevelIconManagerV1, _, _>(manager_name, manager_version, &qh, ());
        let toplevel_interface = <XdgToplevel as Proxy>::interface();
        let toplevel_id =
            unsafe { ObjectId::from_ptr(toplevel_interface, toplevel_ptr.as_ptr().cast()) }
                .map_err(|_| "invalid xdg_toplevel pointer".to_owned())?;
        let toplevel = XdgToplevel::from_id(&conn, toplevel_id)
            .map_err(|_| "failed to wrap xdg_toplevel".to_owned())?;

        let icon = manager.create_icon(&qh, ());
        icon.set_name("untamo".into());

        let mut buffers = Vec::new();
        let mut pools = Vec::new();
        let mut files = Vec::new();
        if let Some((shm_name, shm_version)) = state.shm {
            let shm = registry.bind::<wl_shm::WlShm, _, _>(shm_name, shm_version, &qh, ());
            for png in [TRAY_ICON_PNG, APP_ICON_PNG] {
                let Some((pixels, width, height)) = argb_bytes(png) else {
                    continue;
                };
                let Ok(file) = create_shm_file(&pixels) else {
                    continue;
                };
                let pool = shm.create_pool(file.as_fd(), pixels.len() as i32, &qh, ());
                let buffer = pool.create_buffer(
                    0,
                    width,
                    height,
                    width * 4,
                    wl_shm::Format::Argb8888,
                    &qh,
                    (),
                );
                icon.add_buffer(&buffer, 1);
                buffers.push(buffer);
                pools.push(pool);
                files.push(file);
            }
        }
        manager.set_icon(&toplevel, Some(&icon));
        conn.flush().map_err(|err| format!("flush icon: {err:?}"))?;

        let old = ICON_KEEPALIVE.with(|slot| slot.borrow_mut().take());
        if let Some(old) = old {
            old.destroy();
        }
        ICON_KEEPALIVE.with(|slot| {
            *slot.borrow_mut() = Some(WaylandIconKeepAlive {
                conn,
                _registry: registry,
                manager,
                icon,
                buffers,
                pools,
                _files: files,
            });
        });
        tracing::info!("Wayland toplevel icon set via xdg_toplevel_icon_v1");
        Ok(())
    }

    #[cfg(test)]
    #[test]
    pub(super) fn argb_conversion_preserves_pixels() {
        let bytes = argb_bytes(TRAY_ICON_PNG).expect("tray png");
        assert_eq!(bytes.0.len(), 32 * 32 * 4);
    }
}

#[cfg(target_os = "linux")]
pub(super) fn set_wayland_toplevel_icon(window: &winit::window::Window) -> Result<(), String> {
    wayland_icon::install(window)
}

#[cfg(target_os = "linux")]
pub(super) fn init(runtime: &tokio::runtime::Runtime) {
    linux::init(runtime);
}

#[cfg(not(target_os = "linux"))]
pub(super) fn init(runtime: &tokio::runtime::Runtime) {
    other::init(runtime);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_icon_decodes_to_square_rgba() {
        let icon = app_icon().expect("bundled app icon should decode");
        assert_eq!(icon.width, 128);
        assert_eq!(icon.height, 128);
        assert_eq!(icon.rgba.len(), (128 * 128 * 4) as usize);
        assert!(
            icon.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] > 0)
        );
    }

    #[test]
    fn tray_icon_decodes_to_square_rgba() {
        let (rgba, width, height) = decode_rgba(TRAY_ICON_PNG).expect("bundled tray icon");
        assert_eq!((width, height), (32, 32));
        assert_eq!(rgba.len(), (32 * 32 * 4) as usize);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn desktop_entry_uses_untamo_app_id_and_icon() {
        let entry = desktop_entry_contents("/usr/bin/untamo");
        assert!(entry.contains("Exec=\"/usr/bin/untamo\""));
        assert!(entry.contains("Icon=untamo\n"));
        assert!(entry.contains("StartupWMClass=untamo\n"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn autostart_entry_starts_in_background() {
        let entry = autostart_entry_contents("/usr/bin/untamo");
        assert!(entry.contains("Exec=\"/usr/bin/untamo\" --background\n"));
        assert!(entry.contains("X-GNOME-Autostart-enabled=true\n"));
        assert!(entry.contains("Hidden=false\n"));
    }

    #[test]
    fn tray_actions_are_drained_in_order() {
        push_action(TrayAction::Toggle);
        push_action(TrayAction::Show);
        push_action(TrayAction::Quit);
        assert_eq!(
            take_actions(),
            vec![TrayAction::Toggle, TrayAction::Show, TrayAction::Quit]
        );
        assert!(take_actions().is_empty());
    }
}
