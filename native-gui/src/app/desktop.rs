use std::sync::Arc;
use std::time::Duration;

use chrono::Local;
use eframe::egui::{self, Context, Ui};

use crate::app::UntamoApp;
use crate::app::cli::ring_alarm_from_args;
use crate::app::state_path;
use crate::ui::theme;

impl UntamoApp {
    pub(crate) fn on_window_reopened(&mut self, ctx: &Context) {
        theme::install_fonts(ctx);
        egui_extras::install_image_loaders(ctx);
        self.events.set_context(ctx.clone());
        let light = self.light(ctx);
        self.applied_light = Some(light);
        self.state.is_light = light;
        theme::apply_theme(ctx, light);
        self.desktop_hidden = false;
        self.desktop_minimized_prev = false;
        self.desktop_window_detached = false;
        self.desktop_show_requested = false;
        self.desktop_start_hidden_pending = false;
    }

    pub(crate) fn enter_hidden_mode(&mut self, ctx: &Context) {
        self.stop_qr_camera();
        self.qr.texture = None;
        self.colors.picker.clear_textures();
        self.events.set_context(ctx.clone());
        self.desktop_window_detached = true;
        self.desktop_show_requested = false;
        self.desktop_minimized_prev = false;
        self.applied_light = None;
    }

    /// Sleep duration for the windowless tray loop: wake for the next alarm or
    /// running countdown timer, otherwise poll tray/network events at 4 Hz
    /// instead of spinning at 20 Hz.
    pub(crate) fn hidden_sleep_duration(&self) -> Duration {
        let now = Local::now().timestamp_millis();
        let mut wait_ms = 250u64;
        if let Some((_, due)) = self.scheduled_alarm {
            let remaining = (due - now).max(0) as u64;
            wait_ms = wait_ms.min(remaining.max(25));
        }
        for timer in &self.state.timers {
            if timer.is_countdown() && timer.running && timer.ends_at > 0 {
                let remaining = (timer.ends_at - now).max(0) as u64;
                wait_ms = wait_ms.min(remaining.max(25));
            }
        }
        Duration::from_millis(wait_ms)
    }

    pub(super) fn tick_desktop_window(&mut self, ctx: &Context) {
        if self.desktop_start_hidden_pending {
            // Autostarted instances stay in the tray/background until the
            // user opens them or an alarm fires.
            self.desktop_start_hidden_pending = false;
            self.desktop_hidden = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let (close_requested, minimized) = ctx.input(|input| {
            let viewport = input.viewport();
            (viewport.close_requested(), viewport.minimized == Some(true))
        });
        let tray_ready = crate::platform::desktop_tray_available();
        let recreate = crate::platform::desktop_window_recreate_required();
        let actions = crate::platform::take_desktop_tray_actions();
        if self.desktop_window_detached {
            for action in actions {
                match action {
                    crate::platform::TrayAction::Toggle | crate::platform::TrayAction::Show => {
                        self.show_desktop_window(ctx)
                    }
                    crate::platform::TrayAction::Quit => {
                        self.save();
                        self.desktop_quit_requested = true;
                    }
                }
            }
            return;
        }
        if tray_ready {
            if close_requested && !self.desktop_quit_requested {
                if recreate {
                    // Let the window close so it disappears from the taskbar
                    // and alt-tab list; run_desktop keeps the app alive and
                    // opens a fresh window on tray/alarm activation.
                    self.desktop_hidden = true;
                } else {
                    self.hide_desktop_window(ctx);
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
            }
            if !recreate && minimized && !self.desktop_minimized_prev && !self.desktop_hidden {
                self.hide_desktop_window(ctx);
            }
            for action in actions {
                match action {
                    crate::platform::TrayAction::Toggle => {
                        if tray_toggle_shows_window(true, self.desktop_hidden, minimized) {
                            self.show_desktop_window(ctx);
                        } else {
                            self.hide_desktop_window(ctx);
                        }
                    }
                    crate::platform::TrayAction::Show => self.show_desktop_window(ctx),
                    crate::platform::TrayAction::Quit => {
                        self.save();
                        self.desktop_quit_requested = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        }
        self.desktop_minimized_prev = minimized;
    }

    pub(crate) fn show_desktop_window(&mut self, ctx: &Context) {
        if self.desktop_window_detached {
            self.desktop_show_requested = true;
            return;
        }
        self.desktop_hidden = false;
        crate::platform::show_desktop_window(ctx);
    }

    pub(crate) fn hide_desktop_window(&mut self, ctx: &Context) {
        if self.desktop_window_detached {
            return;
        }
        self.desktop_hidden = true;
        if crate::platform::desktop_window_recreate_required() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            crate::platform::hide_desktop_window(ctx);
        }
    }
}

pub(crate) fn tray_toggle_shows_window(
    hide_supported: bool,
    hidden: bool,
    minimized: bool,
) -> bool {
    !hide_supported || hidden || minimized
}

struct SharedAppWindow {
    app: Arc<std::sync::Mutex<UntamoApp>>,
}

fn lock_app(app: &Arc<std::sync::Mutex<UntamoApp>>) -> std::sync::MutexGuard<'_, UntamoApp> {
    app.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl eframe::App for SharedAppWindow {
    fn logic(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        let mut app = lock_app(&self.app);
        <UntamoApp as eframe::App>::logic(&mut app, ctx, frame);
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let mut app = lock_app(&self.app);
        <UntamoApp as eframe::App>::ui(&mut app, ui, frame);
    }
}

pub fn run_desktop() -> eframe::Result {
    use std::cell::RefCell;
    use std::rc::Rc;

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    crate::scheduler::spawn_log_rotation_watcher();
    crate::platform::ensure_desktop_integration();
    let state_path = state_path();
    let Some(gui_lock) = crate::scheduler::acquire_gui_lock(&state_path) else {
        eprintln!("Untamo is already running.");
        return Ok(());
    };
    let ring_alarm = ring_alarm_from_args();
    let start_hidden = std::env::args()
        .skip(1)
        .any(|arg| arg == "--background" || arg == "--hidden");
    if !start_hidden
        && std::env::var_os("UNTAMO_EGUI_STATE").is_none()
        && std::env::var_os("UNTAMO_DISABLE_AUTOSTART").is_none()
    {
        crate::platform::ensure_desktop_autostart();
    }
    let app_cell: Rc<RefCell<Option<Arc<std::sync::Mutex<UntamoApp>>>>> =
        Rc::new(RefCell::new(None));
    loop {
        let initial_launch = app_cell.borrow().is_none();
        let hide_initial = start_hidden && initial_launch;
        let initial_ring = ring_alarm.clone();
        let mut viewport = egui::ViewportBuilder::default()
            .with_title("Untamo")
            .with_app_id("untamo")
            .with_visible(!hide_initial)
            .with_inner_size([1000.0, 800.0])
            .with_min_inner_size([410.0, 600.0]);
        if let Some(icon) = crate::platform::desktop_app_icon() {
            viewport = viewport.with_icon(icon);
        }
        let options = eframe::NativeOptions {
            viewport,
            renderer: eframe::Renderer::Wgpu,
            ..Default::default()
        };
        let cell = app_cell.clone();
        let result = eframe::run_native(
            "Untamo",
            options,
            Box::new(move |cc| {
                crate::platform::set_desktop_tray_context(Some(cc.egui_ctx.clone()));
                let existing = cell.borrow().clone();
                let app = if let Some(existing) = existing {
                    {
                        let mut guard = lock_app(&existing);
                        guard.on_window_reopened(&cc.egui_ctx);
                    }
                    existing
                } else {
                    let app = Arc::new(std::sync::Mutex::new(UntamoApp::new(cc)));
                    {
                        let mut guard = lock_app(&app);
                        if hide_initial {
                            guard.desktop_start_hidden_pending = true;
                        }
                        if let Some(alarm_id) = initial_ring.clone() {
                            guard.launch_ring_alarm = Some(alarm_id);
                        }
                    }
                    *cell.borrow_mut() = Some(app.clone());
                    app
                };
                #[cfg(target_os = "linux")]
                if let Some(window) = cc.winit_window()
                    && let Err(err) = crate::platform::apply_desktop_window_icon(window)
                {
                    tracing::debug!("Wayland toplevel icon not set: {err}");
                }
                Ok(Box::new(SharedAppWindow { app }))
            }),
        );
        result?;
        let Some(shared) = app_cell.borrow().clone() else {
            return Ok(());
        };
        let (should_hide, quit_requested) = {
            let guard = lock_app(&shared);
            (guard.desktop_hidden, guard.desktop_quit_requested)
        };
        if quit_requested {
            drop(gui_lock);
            crate::scheduler::spawn_after_quit(&state_path);
            return Ok(());
        }
        if !should_hide {
            drop(gui_lock);
            crate::scheduler::spawn_after_quit(&state_path);
            return Ok(());
        }

        // The window has been destroyed so the app is no longer in the
        // taskbar/alt-tab list. Keep background logic, audio, alarms and the
        // tray alive until Show or an alarm requests a fresh window.
        let dummy_ctx = egui::Context::default();
        {
            let mut guard = lock_app(&shared);
            guard.enter_hidden_mode(&dummy_ctx);
        }
        crate::platform::set_desktop_tray_context(None);
        loop {
            let (wait, show_requested, quit_requested) = {
                let mut guard = lock_app(&shared);
                guard.tick_background(&dummy_ctx);
                (
                    guard.hidden_sleep_duration(),
                    guard.desktop_show_requested,
                    guard.desktop_quit_requested,
                )
            };
            if quit_requested {
                drop(gui_lock);
                crate::scheduler::spawn_after_quit(&state_path);
                return Ok(());
            }
            if show_requested {
                break;
            }
            std::thread::sleep(wait);
        }
    }
}
