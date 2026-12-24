use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use chrono::Local;
use eframe::egui::{self, Context, Ui};
use tokio::runtime::Runtime;
use tokio::sync::{mpsc, watch};

use untamo_core::api::ApiClient;
use untamo_core::models::*;
use untamo_core::{PersistedState, load_state};

use crate::audio::AudioHandle;
use crate::ui::state::*;
use crate::ui::theme::{self, Palette};

#[cfg(target_os = "android")]
mod android;
mod cli;
mod desktop;
mod events;
mod handlers;
mod lifecycle;
mod navigation;
mod notifications;
mod persistence;
mod push;
mod session;
mod sync;
mod tasks;
pub(crate) use crate::ui::shell::animations_enabled;
#[cfg(target_os = "android")]
pub use android::run_android;
pub use cli::launch_test_session;
#[cfg(test)]
pub(crate) use cli::parse_ring_alarm;
pub use desktop::run_desktop;
#[cfg(test)]
pub(crate) use desktop::tray_toggle_shows_window;
pub use events::{AppEvent, EventSender};
#[cfg(test)]
pub(crate) use navigation::cached_session_route;
#[cfg(test)]
pub(crate) use navigation::notification_route_from_name;
pub(crate) use persistence::state_path;

pub struct UntamoApp {
    pub(crate) runtime: Runtime,
    pub(crate) api: ApiClient,
    pub(crate) state: PersistedState,
    committed_state: PersistedState,
    pub(crate) state_path: PathBuf,
    pub(crate) session: SessionStatus,
    /// The cached session remains usable while the server is unreachable.
    pub(crate) session_offline: bool,
    pub(crate) auth_generation: u64,
    pub(crate) route: Route,
    pub(crate) history: Vec<Route>,
    pub(crate) events: EventSender,
    rx: mpsc::UnboundedReceiver<AppEvent>,
    pub(crate) toasts: Vec<Toast>,
    next_toast_id: u64,
    pub(crate) applied_light: Option<bool>,
    pub(crate) tracks: Vec<String>,
    pub(crate) audio: AudioHandle,
    pub(crate) audio_dir: PathBuf,
    pub(crate) audio_playing: bool,
    pub(crate) audio_track: String,
    pub(crate) audio_repeat: bool,
    pub(crate) scheduled_alarm: Option<(String, i64)>,
    pub(crate) last_rung_alarms: HashMap<String, i64>,
    pub(crate) ringing_alarm: Option<String>,
    pub(crate) ring_started_at: Option<i64>,
    pub(crate) ring_start_angles: Option<(f32, f32)>,
    pub(crate) play_press_start: Option<i64>,
    pub(crate) turn_off_toggle: bool,
    pub(crate) task: TaskUi,
    pub(crate) last_tick_ms: i64,
    pub(crate) last_utc_offset: Option<i32>,
    pub(crate) last_session_retry_ms: i64,
    pub(crate) last_background_sync_ms: i64,
    pub(crate) qr: QrUi,
    pub(crate) emoji: EmojiUi,
    pub(crate) emoji_search: crate::ui::emoji::EmojiSearch,
    pub(crate) emoji_warm_next: usize,
    pub(crate) ws_stop: Option<watch::Sender<bool>>,
    pub(crate) ws_connected: bool,
    pub(crate) login: LoginUi,
    pub(crate) register: RegisterUi,
    pub(crate) activate: ActivateUi,
    pub(crate) reset: ResetUi,
    pub(crate) server: ServerUi,
    pub(crate) show_server: bool,
    pub(crate) show_forgot: bool,
    pub(crate) forgot: ForgotUi,
    pub(crate) show_resend: bool,
    pub(crate) resend: ResendUi,
    pub(crate) show_device_menu: bool,
    pub(crate) add_device: DeviceEditorUi,
    pub(crate) edit_device: DeviceEditorUi,
    pub(crate) delete_device: DeleteDeviceUi,
    pub(crate) alarm_editor: AlarmEditorUi,
    pub(crate) delete_alarm: DeleteAlarmUi,
    pub(crate) expanded_alarm: Option<String>,
    pub(crate) settings: SettingsUi,
    pub(crate) colors: ColorEditorUi,
    pub(crate) user_menu: UserMenuUi,
    pub(crate) profile: ProfileUi,
    pub(crate) admin: AdminUi,
    pub(crate) owner: OwnerUi,
    pub(crate) alarm_pop: bool,
    pub(crate) stopwatch: StopwatchUi,
    pub(crate) timer_editor: TimerEditorUi,
    pub(crate) finished_timers: Vec<Timer>,
    pub(crate) alarm_link_rect: Option<egui::Rect>,
    pub(crate) logo_anim_until: Option<f32>,
    pub(crate) logo_anim_start: Option<f32>,
    pub(crate) desktop_hidden: bool,
    pub(crate) desktop_minimized_prev: bool,
    pub(crate) desktop_window_detached: bool,
    pub(crate) desktop_show_requested: bool,
    pub(crate) desktop_start_hidden_pending: bool,
    pub(crate) desktop_quit_requested: bool,
    pub(crate) launch_ring_alarm: Option<String>,
    pub(crate) pending_notification_route: Option<Route>,
}

impl UntamoApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);

        let state_path = state_path();
        let state = load_state(&state_path);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(2)
            .build()
            .expect("failed to create tokio runtime");
        crate::platform::init_desktop_tray(&cc.egui_ctx, &runtime);
        let audio_dir = state_path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join("audio");
        let mut app = Self::build(&cc.egui_ctx, state, state_path, runtime, audio_dir);
        app.restore_initial_session();
        app
    }

    fn build(
        ctx: &Context,
        mut state: PersistedState,
        state_path: PathBuf,
        runtime: Runtime,
        audio_dir: PathBuf,
    ) -> Self {
        if state.fingerprint.is_empty() {
            state.fingerprint = untamo_core::state::generate_fingerprint();
        }
        let mut api = ApiClient::new(state.address.clone());
        if !state.token.is_empty() {
            api.set_token(state.token.clone());
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let events = EventSender::new(tx, Arc::new(RwLock::new(ctx.clone())));
        let audio = AudioHandle::spawn(events.clone());
        let initial_light = match state.theme {
            ColorMode::Light => true,
            ColorMode::Dark => false,
            ColorMode::System => !matches!(ctx.system_theme(), Some(egui::Theme::Dark)),
        };
        state.is_light = initial_light;
        theme::apply_theme(ctx, initial_light);
        let committed_state = state.clone();
        Self {
            runtime,
            api,
            state,
            committed_state,
            state_path,
            session: SessionStatus::NotValid,
            session_offline: false,
            auth_generation: 0,
            route: Route::Login,
            history: Vec::new(),
            events,
            rx,
            toasts: Vec::new(),
            next_toast_id: 1,
            applied_light: Some(initial_light),
            tracks: vec!["rooster".to_owned()],
            audio,
            audio_dir,
            audio_playing: false,
            audio_track: String::new(),
            audio_repeat: false,
            scheduled_alarm: None,
            last_rung_alarms: HashMap::new(),
            ringing_alarm: None,
            ring_started_at: None,
            ring_start_angles: None,
            play_press_start: None,
            turn_off_toggle: false,
            task: TaskUi::default(),
            last_tick_ms: 0,
            last_utc_offset: None,
            last_session_retry_ms: 0,
            last_background_sync_ms: Local::now().timestamp_millis(),
            qr: QrUi::default(),
            emoji: EmojiUi::default(),
            emoji_search: crate::ui::emoji::EmojiSearch::new(ctx),
            emoji_warm_next: 0,
            ws_stop: None,
            ws_connected: false,
            login: LoginUi::default(),
            register: RegisterUi::default(),
            activate: ActivateUi::default(),
            reset: ResetUi::default(),
            server: ServerUi::default(),
            show_server: false,
            show_forgot: false,
            forgot: ForgotUi::default(),
            show_resend: false,
            resend: ResendUi::default(),
            show_device_menu: false,
            add_device: DeviceEditorUi::default(),
            edit_device: DeviceEditorUi::default(),
            delete_device: DeleteDeviceUi::default(),
            alarm_editor: AlarmEditorUi::default(),
            delete_alarm: DeleteAlarmUi::default(),
            expanded_alarm: None,
            settings: SettingsUi::default(),
            colors: ColorEditorUi::default(),
            user_menu: UserMenuUi::default(),
            profile: ProfileUi::default(),
            admin: AdminUi::default(),
            owner: OwnerUi::default(),
            alarm_pop: false,
            stopwatch: StopwatchUi::default(),
            timer_editor: TimerEditorUi::default(),
            finished_timers: Vec::new(),
            alarm_link_rect: None,
            logo_anim_until: None,
            logo_anim_start: None,
            desktop_hidden: false,
            desktop_minimized_prev: false,
            desktop_window_detached: false,
            desktop_show_requested: false,
            desktop_start_hidden_pending: false,
            desktop_quit_requested: false,
            launch_ring_alarm: None,
            pending_notification_route: None,
        }
    }

    pub(crate) fn light(&self, ctx: &Context) -> bool {
        match self.state.theme {
            ColorMode::Light => true,
            ColorMode::Dark => false,
            ColorMode::System => !matches!(ctx.system_theme(), Some(egui::Theme::Dark)),
        }
    }

    pub(crate) fn palette(&self, ctx: &Context) -> Palette {
        Palette::new(self.light(ctx))
    }
}

impl eframe::App for UntamoApp {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.tick_background(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

impl UntamoApp {
    #[cfg(test)]
    pub(crate) fn new_for_test(ctx: &Context, mut state: PersistedState) -> Self {
        if state.fingerprint.is_empty() {
            state.fingerprint = untamo_core::state::generate_fingerprint();
        }
        let state_path = std::env::temp_dir().join(format!(
            "untamo-kittest-{}-{}.json",
            std::process::id(),
            state.fingerprint
        ));
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(1)
            .build()
            .expect("failed to create tokio runtime");
        let audio_dir = std::env::temp_dir().join("untamo-kittest-audio");
        Self::build(ctx, state, state_path, runtime, audio_dir)
    }
}

#[cfg(test)]
mod tests;
