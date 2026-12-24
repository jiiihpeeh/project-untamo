use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::Local;
#[cfg(not(test))]
use chrono::Timelike;
use eframe::egui::{
    self, Align2, Color32, Context, Id, Layout, Margin, Order, RichText, ScrollArea, Ui,
};
use tokio::runtime::Runtime;
use tokio::sync::{mpsc, watch};

use untamo_core::api::{ActionEvent, ApiClient};
use untamo_core::domain::sync::{apply_alarm_response, apply_server_alarm};
use untamo_core::models::*;
use untamo_core::state::save_state_checked;
use untamo_core::{PersistedState, load_state, merge_server_alarms};

use crate::audio::AudioHandle;
use crate::ui::state::*;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets;

#[cfg(target_os = "android")]
pub(crate) const AUDIO_EXTENSION: &str = "opus";
#[cfg(not(target_os = "android"))]
pub(crate) const AUDIO_EXTENSION: &str = "wav";

fn json_array(value: Option<&serde_json::Value>) -> Vec<serde_json::Value> {
    value
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn item_id(value: &serde_json::Value) -> Option<String> {
    value
        .get("id")
        .and_then(serde_json::Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

fn item_i64(value: &serde_json::Value, key: &str) -> i64 {
    value
        .get(key)
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0)
}

fn merge_alarm_arrays(
    base: &[serde_json::Value],
    local: &[serde_json::Value],
    disk: &[serde_json::Value],
) -> serde_json::Value {
    let base_by_id: BTreeMap<String, &serde_json::Value> = base
        .iter()
        .filter_map(|item| item_id(item).map(|id| (id, item)))
        .collect();
    let local_by_id: BTreeMap<String, &serde_json::Value> = local
        .iter()
        .filter_map(|item| item_id(item).map(|id| (id, item)))
        .collect();
    let mut merged: BTreeMap<String, serde_json::Value> = disk
        .iter()
        .filter_map(|item| item_id(item).map(|id| (id, item.clone())))
        .collect();
    for (id, local_item) in &local_by_id {
        let base_item = base_by_id.get(id).copied();
        let local_changed = base_item != Some(*local_item);
        if let Some(disk_item) = merged.get(id) {
            let disk_changed = base_item != Some(disk_item);
            let local_offline = local_item
                .get("offline")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            let take_local = match (local_changed, disk_changed) {
                (true, false) => true,
                (false, true) => false,
                _ => {
                    local_offline
                        && item_i64(local_item, "modified") >= item_i64(disk_item, "modified")
                        || item_i64(local_item, "modified") > item_i64(disk_item, "modified")
                        || (item_i64(local_item, "modified") == item_i64(disk_item, "modified")
                            && local_offline)
                }
            };
            if take_local {
                merged.insert(id.clone(), (*local_item).clone());
            }
        } else if !base_by_id.contains_key(id) {
            merged.insert(id.clone(), (*local_item).clone());
        }
    }
    serde_json::Value::Array(merged.into_values().collect())
}

fn merge_timer_arrays(
    base: &[serde_json::Value],
    local: &[serde_json::Value],
    disk: &[serde_json::Value],
) -> serde_json::Value {
    let base_by_id: BTreeMap<String, &serde_json::Value> = base
        .iter()
        .filter_map(|item| item_id(item).map(|id| (id, item)))
        .collect();
    let local_by_id: BTreeMap<String, &serde_json::Value> = local
        .iter()
        .filter_map(|item| item_id(item).map(|id| (id, item)))
        .collect();
    let mut merged: BTreeMap<String, serde_json::Value> = disk
        .iter()
        .filter_map(|item| item_id(item).map(|id| (id, item.clone())))
        .collect();
    for (id, local_item) in &local_by_id {
        let base_item = base_by_id.get(id).copied();
        let local_changed = base_item != Some(*local_item);
        if let Some(disk_item) = merged.get(id) {
            let disk_changed = base_item != Some(disk_item);
            let take_local = match (local_changed, disk_changed) {
                (true, false) => true,
                (false, true) => false,
                _ => item_i64(local_item, "updated") >= item_i64(disk_item, "updated"),
            };
            if take_local {
                merged.insert(id.clone(), (*local_item).clone());
            }
        } else if !base_by_id.contains_key(id) {
            merged.insert(id.clone(), (*local_item).clone());
        }
    }
    serde_json::Value::Array(merged.into_values().collect())
}

fn is_local_preference_key(key: &str) -> bool {
    matches!(
        key,
        "nav_bar_top"
            | "mt"
            | "mb"
            | "height"
            | "card_colors"
            | "clock24"
            | "close_task"
            | "snooze_press"
            | "is_light"
            | "volume"
            | "notification_type"
            | "theme"
            | "fingerprint"
            | "guest"
            | "guest_device_id"
            | "address"
            | "ws_address"
            | "ws_action"
            | "ws_register"
    )
}

fn merge_conflicting_state(
    base: &PersistedState,
    local: &PersistedState,
    disk: &PersistedState,
) -> PersistedState {
    let Ok(serde_json::Value::Object(base_obj)) = serde_json::to_value(base) else {
        return disk.clone();
    };
    let Ok(serde_json::Value::Object(local_obj)) = serde_json::to_value(local) else {
        return disk.clone();
    };
    let Ok(serde_json::Value::Object(disk_obj)) = serde_json::to_value(disk) else {
        return disk.clone();
    };
    let keys: BTreeSet<&String> = base_obj
        .keys()
        .chain(local_obj.keys())
        .chain(disk_obj.keys())
        .collect();
    let mut out = serde_json::Map::new();
    for key in keys {
        if key == "revision" {
            out.insert(key.clone(), serde_json::json!(disk.revision));
            continue;
        }
        let base_value = base_obj.get(key);
        let local_value = local_obj.get(key);
        let disk_value = disk_obj.get(key);
        let merged = if local_value == disk_value {
            local_value.or(disk_value).cloned()
        } else if local_value == base_value {
            disk_value.cloned()
        } else if disk_value == base_value {
            local_value.cloned()
        } else {
            match key.as_str() {
                "alarms" => Some(merge_alarm_arrays(
                    &json_array(base_value),
                    &json_array(local_value),
                    &json_array(disk_value),
                )),
                "timers" => Some(merge_timer_arrays(
                    &json_array(base_value),
                    &json_array(local_value),
                    &json_array(disk_value),
                )),
                key if is_local_preference_key(key) => local_value.cloned(),
                _ => disk_value.cloned(),
            }
        };
        if let Some(value) = merged {
            out.insert(key.clone(), value);
        }
    }
    serde_json::from_value(serde_json::Value::Object(out)).unwrap_or_else(|_| disk.clone())
}

#[cfg(target_os = "android")]
fn bundled_audio(name: &str) -> Option<&'static [u8]> {
    match name {
        "rooster" => Some(include_bytes!("../../backend/audio-resources/rooster.opus")),
        "analog-watch" => Some(include_bytes!(
            "../../backend/audio-resources/analog-watch.opus"
        )),
        _ => None,
    }
}

#[cfg(not(target_os = "android"))]
fn bundled_audio(name: &str) -> Option<&'static [u8]> {
    match name {
        "rooster" => Some(include_bytes!("../../backend/audio-resources/rooster.wav")),
        "analog-watch" => Some(include_bytes!(
            "../../backend/audio-resources/analog-watch.wav"
        )),
        _ => None,
    }
}

async fn fetch_audio_bytes(api: &ApiClient, name: &str) -> Result<Vec<u8>, untamo_core::ApiError> {
    #[cfg(target_os = "android")]
    {
        api.audio_file_opus(name).await
    }
    #[cfg(not(target_os = "android"))]
    {
        api.audio_file_wav(name).await
    }
}

pub(crate) fn state_path() -> PathBuf {
    std::env::var_os("UNTAMO_EGUI_STATE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::data_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("untamo-egui")
                .join("state.json")
        })
}

pub enum AppEvent {
    Login {
        generation: u64,
        result: Result<LoginResponse, untamo_core::ApiError>,
    },
    SessionChecked {
        generation: u64,
        result: Result<(), untamo_core::ApiError>,
    },
    Updated {
        generation: u64,
        result: Result<UpdateResponse, untamo_core::ApiError>,
    },
    WebColors(Result<UserColors, untamo_core::ApiError>),
    WebColorsSaved(Result<ApiMessage, untamo_core::ApiError>),
    RegisterCheck {
        seq: u64,
        result: Result<RegisterCheckResponse, untamo_core::ApiError>,
    },
    Registered(Result<ApiMessage, untamo_core::ApiError>),
    Captcha(Result<Vec<u8>, untamo_core::ApiError>),
    Activated(Result<ApiMessage, untamo_core::ApiError>),
    LoggedOut(Result<ApiMessage, untamo_core::ApiError>),
    DeviceCreated(Result<Device, untamo_core::ApiError>),
    DeviceUpdated(Result<Device, untamo_core::ApiError>),
    DeviceDeleted {
        id: String,
        result: Result<ApiMessage, untamo_core::ApiError>,
    },
    AlarmCreated {
        alarm: Alarm,
        result: Result<Alarm, untamo_core::ApiError>,
    },
    AlarmUpdated {
        alarm: Alarm,
        result: Result<Alarm, untamo_core::ApiError>,
        from_toggle: bool,
    },
    AlarmDeleted {
        id: String,
        result: Result<ApiMessage, untamo_core::ApiError>,
    },
    TimerCreated {
        timer: Timer,
        result: Result<Timer, untamo_core::ApiError>,
    },
    TimerUpdated {
        timer: Timer,
        result: Result<Timer, untamo_core::ApiError>,
    },
    TimerDeleted {
        id: String,
        result: Result<ApiMessage, untamo_core::ApiError>,
    },
    OfflineAlarmInserted {
        local_id: String,
        result: Result<Alarm, untamo_core::ApiError>,
    },
    OfflineAlarmEdited {
        alarm: Alarm,
        result: Result<Alarm, untamo_core::ApiError>,
    },
    Refresh {
        generation: u64,
        result: Result<RefreshTokenResponse, untamo_core::ApiError>,
    },
    Action(ActionEvent),
    Forgot(Result<ApiMessage, untamo_core::ApiError>),
    ResetPassword(Result<ApiMessage, untamo_core::ApiError>),
    Resend(Result<ApiMessage, untamo_core::ApiError>),
    Ping {
        address: String,
        result: Result<(), untamo_core::ApiError>,
    },
    EditProfile {
        request: EditUserRequest,
        result: Result<ApiMessage, untamo_core::ApiError>,
    },
    AudioList(Result<Vec<String>, untamo_core::ApiError>),
    AudioLoaded {
        name: String,
        result: Result<Vec<u8>, untamo_core::ApiError>,
    },
    AudioPlaying(bool),
    AlarmSynced {
        alarm: Alarm,
        result: Result<Alarm, untamo_core::ApiError>,
    },
    QrToken(Result<QrTokenResponse, untamo_core::ApiError>),
    QrLogin {
        generation: u64,
        server: Option<String>,
        result: Result<LoginResponse, untamo_core::ApiError>,
    },
    CameraPreview {
        generation: u64,
        width: usize,
        height: usize,
        rgba: Vec<u8>,
    },
    CameraZoomRange {
        generation: u64,
        max_zoom: f32,
    },
    CameraCode {
        generation: u64,
        code: String,
    },
    CameraStopped {
        generation: u64,
        error: Option<String>,
    },
    AdminLogin {
        request_id: u64,
        result: Result<AdminLoginResponse, untamo_core::ApiError>,
    },
    AdminUsers(Result<Vec<AdminUser>, untamo_core::ApiError>),
    AdminAction(Result<Vec<AdminUser>, untamo_core::ApiError>),
    OwnerLoaded(Result<OwnerConfig, untamo_core::ApiError>),
    OwnerSaved(Result<OwnerConfig, untamo_core::ApiError>),
    PushConfig(Result<PushConfig, untamo_core::ApiError>),
}

#[derive(Clone)]
pub struct EventSender {
    tx: mpsc::UnboundedSender<AppEvent>,
    ctx: Arc<RwLock<Context>>,
}

impl EventSender {
    pub fn send(&self, event: AppEvent) {
        let _ = self.tx.send(event);
        if let Ok(ctx) = self.ctx.read() {
            ctx.request_repaint();
        }
    }

    pub(crate) fn set_context(&self, ctx: Context) {
        if let Ok(mut slot) = self.ctx.write() {
            *slot = ctx;
        }
    }
}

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
        let mut state = load_state(&state_path);
        if state.fingerprint.is_empty() {
            state.fingerprint = untamo_core::state::generate_fingerprint();
        }
        let mut api = ApiClient::new(state.address.clone());
        if !state.token.is_empty() {
            api.set_token(state.token.clone());
        }

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(2)
            .build()
            .expect("failed to create tokio runtime");
        crate::platform::init_desktop_tray(&cc.egui_ctx, &runtime);
        let (tx, rx) = mpsc::unbounded_channel();
        let events = EventSender {
            tx,
            ctx: Arc::new(RwLock::new(cc.egui_ctx.clone())),
        };
        let audio = AudioHandle::spawn(events.clone());
        let audio_dir = state_path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join("audio");
        let initial_light = match state.theme {
            ColorMode::Light => true,
            ColorMode::Dark => false,
            ColorMode::System => !matches!(cc.egui_ctx.system_theme(), Some(egui::Theme::Dark)),
        };
        state.is_light = initial_light;
        theme::apply_theme(&cc.egui_ctx, initial_light);

        let committed_state = state.clone();
        let mut app = Self {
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
            emoji_search: crate::ui::emoji::EmojiSearch::new(&cc.egui_ctx),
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
        };
        app.restore_initial_session();
        app
    }

    pub(crate) fn restore_initial_session(&mut self) {
        self.ensure_bundled_audio_cached();
        if !self.state.token.is_empty() {
            // A persisted session is usable immediately from the cached
            // snapshot. Validate in the background and only log out on an
            // explicit 401; an unreachable server must not block the app.
            self.session = SessionStatus::Valid;
            self.session_offline = false;
            self.route = cached_session_route(&self.state);
            self.last_session_retry_ms = Local::now().timestamp_millis();
            self.spawn_validate_session();
        } else if self.state.guest {
            self.ensure_guest_workspace();
            self.session = SessionStatus::Guest;
            self.route = Route::Alarms;
            self.save();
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

    pub(crate) fn save(&mut self) {
        let mut attempts = 0;
        loop {
            match save_state_checked(&self.state_path, &self.state) {
                Ok(revision) => {
                    self.state.revision = revision;
                    self.committed_state = self.state.clone();
                    break;
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock && attempts < 3 => {
                    let disk = load_state(&self.state_path);
                    let mut merged =
                        merge_conflicting_state(&self.committed_state, &self.state, &disk);
                    merged.revision = disk.revision;
                    self.committed_state = disk;
                    self.state = merged;
                    attempts += 1;
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    tracing::warn!("state changed repeatedly while saving; reloading disk state");
                    self.state = load_state(&self.state_path);
                    self.committed_state = self.state.clone();
                    break;
                }
                Err(err) => {
                    tracing::warn!("failed to save state: {err}");
                    break;
                }
            }
        }
        crate::platform::android_reschedule_alarm();
    }

    /// Read a cached tune from disk only when it is actually needed instead of
    /// keeping every cached track resident in memory for the whole session.
    pub(crate) fn cached_audio(&self, name: &str) -> Option<Vec<u8>> {
        fs::read(self.audio_dir.join(format!("{name}.{AUDIO_EXTENSION}")))
            .ok()
            .or_else(|| bundled_audio(name).map(<[u8]>::to_vec))
    }

    pub(crate) fn cache_audio(&self, name: &str, bytes: &[u8]) {
        let _ = fs::create_dir_all(&self.audio_dir);
        let _ = fs::write(
            self.audio_dir.join(format!("{name}.{AUDIO_EXTENSION}")),
            bytes,
        );
    }

    /// Install the bundled alarm tunes into the shared audio cache so
    /// headless Android alarm firing also works for a local guest workspace
    /// or while the server is unreachable.
    pub(crate) fn ensure_bundled_audio_cached(&self) {
        let _ = fs::create_dir_all(&self.audio_dir);
        for name in ["rooster", "analog-watch"] {
            let path = self.audio_dir.join(format!("{name}.{AUDIO_EXTENSION}"));
            if !path.exists()
                && let Some(bytes) = bundled_audio(name)
            {
                let _ = fs::write(path, bytes);
            }
        }
    }

    pub(crate) fn notify(
        &mut self,
        kind: ToastKind,
        title: impl Into<String>,
        description: impl Into<String>,
    ) {
        use untamo_core::models::NotificationType;
        if self.state.notification_type == NotificationType::None {
            return;
        }
        let title = title.into();
        let description = description.into();

        let show_os = matches!(
            self.state.notification_type,
            NotificationType::Desktop | NotificationType::Both
        );
        let show_toast = matches!(
            self.state.notification_type,
            NotificationType::Toast | NotificationType::Both
        );
        let os_shown = show_os && crate::platform::desktop_notify(&title, &description);
        if show_toast || (show_os && !os_shown) {
            self.push_toast(kind, title, description);
        }
    }

    pub(crate) fn push_toast(&mut self, kind: ToastKind, title: String, description: String) {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        self.toasts.push(Toast {
            id,
            kind,
            title,
            description,
            expires_at: Local::now().timestamp_millis() + 4000,
        });
    }

    pub(crate) fn navigate(&mut self, route: Route) {
        if route == self.route {
            return;
        }
        self.history.push(self.route);
        if self.history.len() > 64 {
            self.history.remove(0);
        }
        self.route = route;
        self.alarm_pop = false;
        self.admin.show_pop = false;
    }

    pub(crate) fn redirect(&mut self, route: Route) {
        self.route = route;
        self.alarm_pop = false;
        self.admin.show_pop = false;
    }

    pub(crate) fn go_back(&mut self) -> bool {
        if self.emoji.picker_open {
            self.emoji.picker_open = false;
            self.emoji.target = None;
            self.emoji.anchor = None;
            return true;
        }
        if self.qr.pair_open {
            self.qr.pair_open = false;
            self.qr.fetching = false;
            return true;
        }
        if self.qr.login_open {
            self.stop_qr_camera();
            self.qr.login_open = false;
            self.qr.login_error = None;
            return true;
        }
        if self.delete_alarm.open {
            self.delete_alarm.open = false;
            return true;
        }
        if self.alarm_editor.timepicker_open {
            self.alarm_editor.timepicker_open = false;
            return true;
        }
        if self.alarm_editor.open {
            self.alarm_editor.open = false;
            return true;
        }
        if self.delete_device.open {
            self.delete_device.open = false;
            return true;
        }
        if self.edit_device.open {
            self.edit_device.open = false;
            return true;
        }
        if self.add_device.open {
            self.add_device.open = false;
            return true;
        }
        if self.show_device_menu {
            self.show_device_menu = false;
            return true;
        }
        if self.alarm_pop {
            self.alarm_pop = false;
            return true;
        }
        if self.show_server {
            self.show_server = false;
            return true;
        }
        if self.show_forgot {
            self.show_forgot = false;
            return true;
        }
        if self.show_resend {
            self.show_resend = false;
            return true;
        }
        if self.settings.show {
            self.settings.show = false;
            return true;
        }
        if self.colors.open {
            self.colors.open = false;
            return true;
        }
        if self.profile.open {
            self.profile.open = false;
            return true;
        }
        if self.user_menu.show {
            self.user_menu.show = false;
            return true;
        }
        if let Some(previous) = self.history.pop() {
            self.route = previous;
            return true;
        }
        false
    }

    pub(crate) fn reset_push_on_session_end(&mut self) {
        if crate::platform::push_supported() {
            crate::platform::android_request_push_disable();
        }
        crate::platform::android_cancel_baseline_sync();
        self.settings.push = PushUi::default();
    }

    pub(crate) fn apply_android_push_status(&mut self, status: AndroidPushStatus) {
        let previous = self
            .settings
            .push
            .android
            .as_ref()
            .map(|current| (current.state.clone(), current.enabled));
        let state = status.state.clone();
        let enabled = status.enabled;
        let message = status.message.clone();
        self.settings.push.android = Some(status);
        if let Some((previous_state, _)) = previous {
            if previous_state == "enabling" && state == "on" && enabled {
                self.notify(
                    ToastKind::Success,
                    "Background sync",
                    "Background sync enabled",
                );
            } else if previous_state == "enabling" && state == "error" {
                self.notify(
                    ToastKind::Error,
                    "Background sync",
                    if message.is_empty() {
                        "Could not enable background sync".to_owned()
                    } else {
                        message
                    },
                );
            }
        }
    }

    pub(crate) fn poll_android_push(&mut self) {
        if !crate::platform::push_supported() {
            return;
        }
        if let Some(json) = crate::push_bridge::latest_push_status()
            && let Ok(status) = serde_json::from_str::<AndroidPushStatus>(&json)
        {
            self.apply_android_push_status(status);
        }
        if self.settings.show {
            let now = Local::now().timestamp_millis();
            if now - self.settings.push.last_status_poll_ms >= 750 {
                self.settings.push.last_status_poll_ms = now;
                crate::platform::android_request_push_status();
            }
            if self.session == SessionStatus::Valid
                && !self.settings.push.config_loading
                && !self.settings.push.config_loaded
                && self.settings.push.config_error.is_none()
            {
                self.settings.push.config_loading = true;
                self.spawn_push_config();
            }
        }
    }

    pub(crate) fn handle_push_sync_event(&mut self, ctx: &Context) {
        let Some((event, token)) = crate::push_bridge::take_push_sync_event() else {
            return;
        };
        if token != self.state.token || token.is_empty() {
            return;
        }
        match event {
            crate::push_bridge::PushSyncEvent::Updated => {
                if self.session == SessionStatus::Valid && !self.state.token.is_empty() {
                    let persisted = untamo_core::load_state(&self.state_path);
                    if persisted.token == self.state.token {
                        self.state = persisted;
                        self.api.set_token(self.state.token.clone());
                        self.save();
                    } else {
                        self.spawn_update();
                        self.spawn_web_colors();
                    }
                }
            }
            crate::push_bridge::PushSyncEvent::Unauthorized
                if self.session == SessionStatus::Valid || !self.state.token.is_empty() =>
            {
                self.bump_auth_generation();
                self.clear_client_auth();
                self.stop_ws();
                self.stop_audio();
                let _ = fs::remove_dir_all(&self.audio_dir);
                self.scheduled_alarm = None;
                self.last_rung_alarms.clear();
                self.ringing_alarm = None;
                self.finished_timers.clear();
                self.task = TaskUi::default();
                self.stop_qr_camera();
                self.qr = QrUi::default();
                self.emoji.picker_open = false;
                self.emoji.target = None;
                self.emoji.anchor = None;
                self.state.clear_session();
                self.session = SessionStatus::NotValid;
                self.session_offline = false;
                self.reset_push_on_session_end();
                self.save();
                self.route = Route::Login;
                self.history.clear();
                self.settings.show = false;
                self.colors.open = false;
                self.user_menu.show = false;
                self.profile.open = false;
                self.expanded_alarm = None;
                self.notify(ToastKind::Error, "Session", "Session invalid.");
            }
            crate::push_bridge::PushSyncEvent::Unauthorized => {}
        }
        let _ = ctx;
    }

    pub(crate) fn logout_local(&mut self, ctx: &Context, notify_failure: bool) {
        self.bump_auth_generation();
        self.clear_client_auth();
        self.stop_ws();
        self.stop_audio();
        let _ = fs::remove_dir_all(&self.audio_dir);
        self.scheduled_alarm = None;
        self.last_rung_alarms.clear();
        self.ringing_alarm = None;
        self.finished_timers.clear();
        self.task = TaskUi::default();
        self.stop_qr_camera();
        self.qr = QrUi::default();
        self.emoji.picker_open = false;
        self.emoji.target = None;
        self.emoji.anchor = None;
        self.state.clear_session();
        self.session = SessionStatus::NotValid;
        self.session_offline = false;
        self.reset_push_on_session_end();
        self.save();
        self.route = Route::Login;
        self.history.clear();
        self.settings.show = false;
        self.colors.open = false;
        self.user_menu.show = false;
        self.profile.open = false;
        self.expanded_alarm = None;
        if notify_failure {
            self.notify(ToastKind::Info, "Logged out", "Logged out");
        } else {
            let _ = ctx;
        }
    }

    pub(crate) fn stop_ws(&mut self) {
        if let Some(stop) = self.ws_stop.take() {
            let _ = stop.send(true);
        }
        self.ws_connected = false;
    }

    pub(crate) fn start_ws(&mut self) {
        self.stop_ws();
        if self.session != SessionStatus::Valid
            || self.state.ws_token.len() < 10
            || self.state.ws_pair.is_empty()
        {
            return;
        }
        let (ws_tx, mut ws_rx) = mpsc::unbounded_channel::<ActionEvent>();
        let (stop_tx, stop_rx) = watch::channel(false);
        let base = self.api.base().to_owned();
        let ws_token = self.state.ws_token.clone();
        let ws_pair = self.state.ws_pair.clone();
        self.runtime.spawn(untamo_core::action_socket_loop(
            base, ws_token, ws_pair, ws_tx, stop_rx,
        ));
        let events = self.events.clone();
        self.runtime.spawn(async move {
            while let Some(event) = ws_rx.recv().await {
                events.send(AppEvent::Action(event));
            }
        });
        self.ws_stop = Some(stop_tx);
    }

    pub(crate) fn bump_auth_generation(&mut self) -> u64 {
        self.auth_generation = self.auth_generation.wrapping_add(1);
        self.auth_generation
    }

    pub(crate) fn clear_client_auth(&mut self) {
        self.api.set_token("");
        self.api.set_admin_token("");
        self.admin = AdminUi::default();
        self.owner = OwnerUi::default();
    }

    pub(crate) fn set_server_address(&mut self, address: String) -> Result<(), String> {
        let address = crate::ui::qr::validate_server_address(&address)?;
        let current = self.state.address.trim().trim_end_matches('/').to_owned();
        if current == address {
            return Ok(());
        }
        self.bump_auth_generation();
        self.clear_client_auth();
        self.stop_ws();
        self.stop_audio();
        self.state.clear_session();
        self.state.set_address(address.clone());
        self.api.set_base(address);
        self.api.set_token("");
        self.session = SessionStatus::NotValid;
        self.session_offline = false;
        self.last_rung_alarms.clear();
        self.finished_timers.clear();
        self.ringing_alarm = None;
        self.reset_push_on_session_end();
        self.save();
        Ok(())
    }

    pub(crate) fn spawn_validate_session(&mut self) {
        let api = self.api.clone();
        let events = self.events.clone();
        let generation = self.auth_generation;
        self.runtime.spawn(async move {
            let result = api.is_session_valid().await.map(|_| ());
            events.send(AppEvent::SessionChecked { generation, result });
        });
    }

    pub(crate) fn spawn_update(&mut self) {
        let api = self.api.clone();
        let events = self.events.clone();
        let generation = self.auth_generation;
        self.runtime.spawn(async move {
            let result = api.update().await;
            events.send(AppEvent::Updated { generation, result });
        });
    }

    pub(crate) fn spawn_web_colors(&mut self) {
        let api = self.api.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = api.get_web_colors().await;
            events.send(AppEvent::WebColors(result));
        });
    }

    pub(crate) fn spawn_push_config(&mut self) {
        let api = self.api.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = api.push_config().await;
            events.send(AppEvent::PushConfig(result));
        });
    }

    pub(crate) fn spawn_audio_list(&mut self) {
        let api = self.api.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = api.audio_list().await;
            if let Ok(list) = &result {
                for name in list {
                    if name.trim().is_empty() {
                        continue;
                    }
                    match fetch_audio_bytes(&api, name).await {
                        Ok(bytes) => events.send(AppEvent::AudioLoaded {
                            name: name.clone(),
                            result: Ok(bytes),
                        }),
                        Err(err) => events.send(AppEvent::AudioLoaded {
                            name: name.clone(),
                            result: Err(err),
                        }),
                    }
                }
            }
            events.send(AppEvent::AudioList(result));
        });
    }

    pub(crate) fn spawn_audio_fetch(&mut self, name: String) {
        let api = self.api.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = fetch_audio_bytes(&api, &name).await;
            events.send(AppEvent::AudioLoaded { name, result });
        });
    }

    pub(crate) fn spawn_silent_alarm_update(&mut self, alarm: Alarm) {
        if self.session == SessionStatus::Guest {
            return;
        }
        let api = self.api.clone();
        let events = self.events.clone();
        let attempted = alarm.clone();
        self.runtime.spawn(async move {
            let result = api.update_alarm(&alarm).await;
            events.send(AppEvent::AlarmSynced {
                alarm: attempted,
                result,
            });
        });
    }

    fn spawn_offline_alarm_insert(&mut self, local_id: String, mut alarm: Alarm) {
        let api = self.api.clone();
        let events = self.events.clone();
        alarm.offline = false;
        self.runtime.spawn(async move {
            let result = api.create_alarm(&alarm).await;
            events.send(AppEvent::OfflineAlarmInserted { local_id, result });
        });
    }

    fn spawn_offline_alarm_edit(&mut self, alarm: Alarm) {
        let api = self.api.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = api.update_alarm(&alarm).await;
            events.send(AppEvent::OfflineAlarmEdited { alarm, result });
        });
    }

    pub(crate) fn mark_session_offline(&mut self, notify: bool) {
        let already_offline = self.session_offline;
        self.session_offline = true;
        self.last_session_retry_ms = Local::now().timestamp_millis();
        if notify && !already_offline {
            self.notify(
                ToastKind::Warning,
                "Offline",
                "Can not contact server. Using cached data.",
            );
        }
    }

    fn ensure_guest_workspace(&mut self) {
        if self.state.fingerprint.is_empty() {
            self.state.fingerprint = untamo_core::state::generate_fingerprint();
        }
        let device_id = if self.state.guest_device_id.is_empty() {
            format!("guest-device-{}", self.state.fingerprint)
        } else {
            self.state.guest_device_id.clone()
        };
        let device_type = if cfg!(target_os = "android") {
            DeviceType::Phone
        } else {
            DeviceType::Desktop
        };
        self.state.guest = true;
        self.state.guest_device_id = device_id.clone();
        if !self
            .state
            .devices
            .iter()
            .any(|device| device.id == device_id)
        {
            self.state.devices.insert(
                0,
                Device {
                    id: device_id.clone(),
                    device_name: "This device".to_owned(),
                    device_type,
                },
            );
        }
        if !self.state.viewable_devices.contains(&device_id) {
            self.state.viewable_devices.push(device_id.clone());
        }
        self.state.current_device = Some(device_id);
    }

    pub(crate) fn enter_guest_mode(&mut self) {
        self.stop_ws();
        self.ensure_bundled_audio_cached();
        self.session_offline = false;
        self.ensure_guest_workspace();
        self.session = SessionStatus::Guest;
        self.route = Route::Alarms;
        self.history.clear();
        self.save();
    }

    /// Erase the local guest workspace when a login succeeds. Guest alarms,
    /// timers and saved stopwatch sessions are intentionally not imported.
    pub(crate) fn discard_guest_workspace_for_login(&mut self) {
        if !self.state.guest {
            return;
        }
        self.state.guest = false;
        self.state.guest_device_id.clear();
        self.state.alarms.clear();
        self.last_rung_alarms.clear();
        self.state.timers.clear();
        self.state.devices.clear();
        self.state.viewable_devices.clear();
        self.state.current_device = None;
        self.stopwatch.reset();
        self.finished_timers.clear();
        self.stop_audio();
    }

    /// Saves an alarm to the local snapshot without network access. Logged-in
    /// offline edits remain queued for server sync; guest edits stay local
    /// until imported after login.
    pub(crate) fn save_alarm_offline(&mut self, mut alarm: Alarm, editing_id: Option<String>) {
        let offline = self.session != SessionStatus::Guest;
        alarm.offline = offline;
        if let Some(id) = editing_id {
            alarm.id = id;
            if let Some(existing) = self
                .state
                .alarms
                .iter_mut()
                .find(|item| item.id == alarm.id)
            {
                *existing = alarm;
            } else {
                self.state.alarms.push(alarm);
            }
        } else if offline {
            alarm.id = format!("{}OFFLINE", untamo_core::state::generate_fingerprint());
            self.state.alarms.push(alarm);
        } else {
            alarm.id = format!("{}GUEST", untamo_core::state::generate_fingerprint());
            self.state.alarms.push(alarm);
        }
        self.save();
        if offline {
            self.notify(
                ToastKind::Warning,
                "Offline",
                "Alarm saved offline. It will sync when the server is reachable.",
            );
        } else {
            self.notify(
                ToastKind::Success,
                "Alarm",
                "Alarm saved on this device. Sign in to sync it.",
            );
        }
    }

    pub(crate) fn spawn_captcha(&mut self) {
        if self.activate.fetching_captcha || self.activate.captcha_loaded {
            return;
        }
        self.activate.fetching_captcha = true;
        let api = self.api.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = api.activation_captcha().await;
            events.send(AppEvent::Captcha(result));
        });
    }

    pub(crate) fn spawn_login(&mut self) {
        let api = self.api.clone();
        let events = self.events.clone();
        let email = self.login.email.trim().to_owned();
        let password = self.login.password.clone();
        let generation = self.bump_auth_generation();
        self.session = SessionStatus::Validating;
        self.session_offline = false;
        self.runtime.spawn(async move {
            let result = api.login(&email, &password).await;
            events.send(AppEvent::Login { generation, result });
        });
    }

    pub(crate) fn spawn_register_check(&mut self) {
        let password = self.register.password.clone();
        let email = self.register.email.clone();
        if password.chars().count() <= 4 || email.chars().count() <= 3 {
            self.register.checking = false;
            self.register.form_pass = false;
            return;
        }
        self.register.check_seq += 1;
        let seq = self.register.check_seq;
        let request = RegisterRequest {
            email,
            password,
            first_name: self.register.first_name.clone(),
            last_name: self.register.last_name.clone(),
            question: self.register.question.clone(),
        };
        let base = self.api.base().to_owned();
        let events = self.events.clone();
        self.register.checking = true;
        self.runtime.spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let result = untamo_core::check_password_strength(&base, &request).await;
            events.send(AppEvent::RegisterCheck { seq, result });
        });
    }

    pub(crate) fn spawn_register_ui(&mut self) {
        self.spawn_register();
    }

    pub(crate) fn spawn_activate_ui(&mut self) {
        self.spawn_activate();
    }

    pub(crate) fn spawn_reset_password_ui(&mut self) {
        self.spawn_reset_password();
    }

    pub(crate) fn spawn_forgot_ui(&mut self, email: String) {
        self.spawn_forgot(email);
    }

    pub(crate) fn spawn_resend_ui(&mut self, email: String) {
        self.spawn_resend(email);
    }

    pub(crate) fn spawn_ping_ui(&mut self, address: String) {
        self.spawn_ping(address);
    }

    pub(crate) fn spawn_logout_ui(&mut self) {
        self.spawn_logout();
    }

    pub(crate) fn spawn_edit_profile_ui(&mut self) {
        self.spawn_edit_profile();
    }

    fn spawn_register(&mut self) {
        let api = self.api.clone();
        let events = self.events.clone();
        let request = RegisterRequest {
            email: self.register.email.trim().to_owned(),
            password: self.register.password.clone(),
            first_name: self.register.first_name.trim().to_owned(),
            last_name: self.register.last_name.trim().to_owned(),
            question: self.register.question.clone(),
        };
        self.runtime.spawn(async move {
            let result = api.register(&request).await;
            events.send(AppEvent::Registered(result));
        });
    }

    fn spawn_activate(&mut self) {
        let api = self.api.clone();
        let events = self.events.clone();
        let verification = self.activate.verification.trim().to_owned();
        let captcha = self.activate.captcha.trim().to_owned();
        if verification.is_empty() {
            self.notify(ToastKind::Error, "Activate", "Enter the activation code");
            return;
        }
        if captcha.len() < 4 {
            self.notify(ToastKind::Error, "Activate", "Enter the captcha code");
            return;
        }
        self.runtime.spawn(async move {
            let result = api.activate_account(&verification, &captcha, true).await;
            events.send(AppEvent::Activated(result));
        });
    }

    fn spawn_forgot(&mut self, email: String) {
        let email = email.trim().to_owned();
        let api = self.api.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = api.forgot_password(&email).await;
            events.send(AppEvent::Forgot(result));
        });
    }

    fn spawn_reset_password(&mut self) {
        let api = self.api.clone();
        let events = self.events.clone();
        let request = ResetPasswordRequest {
            email: self.reset.email.trim().to_owned(),
            password: self.reset.password.clone(),
            confirm_password: self.reset.confirm_password.clone(),
            password_reset_token: self.reset.token.trim().to_owned(),
        };
        self.runtime.spawn(async move {
            let result = api.reset_password(&request).await;
            events.send(AppEvent::ResetPassword(result));
        });
    }

    fn spawn_resend(&mut self, email: String) {
        let email = email.trim().to_owned();
        let api = self.api.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = api.resend_activation(&email).await;
            events.send(AppEvent::Resend(result));
        });
    }

    fn spawn_logout(&mut self) {
        let api = self.api.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = api.logout().await;
            events.send(AppEvent::LoggedOut(result));
        });
    }

    pub(crate) fn spawn_refresh(&mut self) {
        let api = self.api.clone();
        let events = self.events.clone();
        let generation = self.auth_generation;
        self.runtime.spawn(async move {
            let result = api.refresh_token().await;
            events.send(AppEvent::Refresh { generation, result });
        });
    }

    fn spawn_ping(&mut self, address: String) {
        let events = self.events.clone();
        self.server.testing = true;
        self.runtime.spawn(async move {
            let result = ApiClient::ping(&address).await;
            events.send(AppEvent::Ping { address, result });
        });
    }

    fn spawn_edit_profile(&mut self) {
        let api = self.api.clone();
        let events = self.events.clone();
        let request = EditUserRequest {
            email: self.profile.email.trim().to_owned(),
            first_name: self.profile.first_name.trim().to_owned(),
            last_name: self.profile.last_name.trim().to_owned(),
            screen_name: self.profile.screen_name.trim().to_owned(),
            password: self.profile.password.clone(),
            change_password: if self.profile.change_password_enabled {
                Some(self.profile.change_password.clone())
            } else {
                None
            },
        };
        let path_email = self.state.user.email.clone();
        self.runtime.spawn(async move {
            let result = api.edit_user(&path_email, &request).await;
            events.send(AppEvent::EditProfile { request, result });
        });
    }

    fn invalidate_session(&mut self) {
        self.bump_auth_generation();
        self.clear_client_auth();
        self.session = SessionStatus::NotValid;
        self.session_offline = false;
        self.state.clear_session();
        self.last_rung_alarms.clear();
        self.stop_ws();
        self.finished_timers.clear();
        self.reset_push_on_session_end();
        self.save();
        self.redirect(Route::Login);
        self.notify(ToastKind::Error, "Session", "Session invalid.");
    }

    fn handle_action(&mut self, event: ActionEvent) {
        match event {
            ActionEvent::Connected => {
                self.ws_connected = true;
                self.spawn_update();
            }
            ActionEvent::Disconnected => {
                self.ws_connected = false;
            }
            ActionEvent::Unauthorized => {
                self.invalidate_session();
            }
            ActionEvent::Envelope(envelope) => match envelope.kind.as_str() {
                "alarmAdd" | "alarmEdit" => {
                    if let Ok(alarm) = serde_json::from_value::<Alarm>(envelope.data) {
                        let applied = apply_server_alarm(&mut self.state.alarms, alarm.clone());
                        if applied {
                            if self.route == Route::PlayAlarm
                                && self.ringing_alarm.as_deref() == Some(alarm.id.as_str())
                            {
                                self.stop_audio();
                                self.ringing_alarm = None;
                                self.ring_started_at = None;
                                self.ring_start_angles = None;
                                self.task = TaskUi::default();
                                self.redirect(Route::Alarms);
                            }
                            self.save();
                        }
                    }
                }
                "alarmDelete" => {
                    if let Ok(id) = serde_json::from_value::<String>(envelope.data) {
                        self.state.alarms.retain(|alarm| alarm.id != id);
                        if self.ringing_alarm.as_deref() == Some(id.as_str()) {
                            self.stop_audio();
                            self.ringing_alarm = None;
                            self.ring_started_at = None;
                            self.ring_start_angles = None;
                            self.task = TaskUi::default();
                            if self.route == Route::PlayAlarm {
                                self.redirect(Route::Alarms);
                            }
                        }
                        self.save();
                    }
                }
                "deviceAdd" => {
                    if let Ok(device) = serde_json::from_value::<Device>(envelope.data) {
                        let id = device.id.clone();
                        self.state.devices = PersistedState::unique_devices(
                            self.state
                                .devices
                                .iter()
                                .cloned()
                                .chain(std::iter::once(device))
                                .collect(),
                        );
                        if !self.state.viewable_devices.contains(&id) {
                            self.state.viewable_devices.push(id);
                        }
                        self.save();
                    }
                }
                "deviceEdit" => {
                    if let Ok(device) = serde_json::from_value::<Device>(envelope.data) {
                        let id = device.id.clone();
                        self.state.devices = PersistedState::unique_devices(
                            self.state
                                .devices
                                .iter()
                                .cloned()
                                .chain(std::iter::once(device))
                                .collect(),
                        );
                        let _ = id;
                        self.save();
                    }
                }
                "deviceDelete" => {
                    if let Ok(id) = serde_json::from_value::<String>(envelope.data) {
                        self.state.devices.retain(|device| device.id != id);
                        self.state
                            .viewable_devices
                            .retain(|viewable| viewable != &id);
                        if self.state.current_device.as_deref() == Some(id.as_str()) {
                            self.state.current_device = None;
                            if self.route == Route::Alarms || self.route == Route::PlayAlarm {
                                self.stop_audio();
                                self.ringing_alarm = None;
                                self.ring_started_at = None;
                                self.ring_start_angles = None;
                                self.task = TaskUi::default();
                                self.redirect(Route::Welcome);
                            }
                        }
                        self.save();
                    }
                }
                "userEdit" => {
                    if let Ok(user) = serde_json::from_value::<UserInfo>(envelope.data) {
                        self.state.user = user;
                        self.save();
                    }
                }
                "webColors" => {
                    if let Ok(colors) = serde_json::from_value::<UserColors>(envelope.data) {
                        self.state.web_colors = untamo_core::merge_web_colors(colors);
                        self.save();
                    }
                }
                "timerAdd" | "timerUpdate" | "timerEdit" => {
                    if let Ok(timer) = serde_json::from_value::<Timer>(envelope.data) {
                        if let Some(existing) = self
                            .state
                            .timers
                            .iter_mut()
                            .find(|item| item.id == timer.id)
                        {
                            *existing = timer;
                        } else {
                            self.state.timers.push(timer);
                        }
                        self.save();
                    }
                }
                "timerDelete" => {
                    if let Ok(id) = serde_json::from_value::<String>(envelope.data) {
                        self.state.timers.retain(|timer| timer.id != id);
                        self.finished_timers.retain(|timer| timer.id != id);
                        self.save();
                    }
                }
                _ => {}
            },
        }
    }

    fn handle_event(&mut self, ctx: &Context, event: AppEvent) {
        match event {
            AppEvent::Login { generation, result } => {
                if generation != self.auth_generation {
                    return;
                }
                match result {
                    Ok(response) => self.apply_login_response(response),
                    Err(_) => {
                        self.session = SessionStatus::NotValid;
                        self.session_offline = false;
                        self.notify(ToastKind::Error, "Log In", "Log In Failed");
                    }
                }
            }
            AppEvent::SessionChecked { generation, result } => {
                if generation != self.auth_generation {
                    return;
                }
                match result {
                    Ok(()) => {
                        let was_offline = self.session_offline;
                        self.session = SessionStatus::Valid;
                        self.session_offline = false;
                        self.last_background_sync_ms = Local::now().timestamp_millis();
                        crate::platform::android_ensure_baseline_sync();
                        self.notify(
                            ToastKind::Info,
                            "Session",
                            if was_offline {
                                "Connection restored. Synced cached data."
                            } else {
                                "Continuing session."
                            },
                        );
                        if self.ringing_alarm.is_none() && self.route != Route::PlayAlarm {
                            self.redirect(if self.state.current_device.is_some() {
                                Route::Alarms
                            } else {
                                Route::Welcome
                            });
                        }
                        self.start_ws();
                        self.spawn_update();
                        self.spawn_web_colors();
                        self.spawn_audio_list();
                    }
                    Err(err) if err.is_unauthorized() => {
                        self.invalidate_session();
                    }
                    Err(_) => {
                        if !self.state.token.is_empty() {
                            // Keep the persisted session usable offline. Only an
                            // explicit 401 (above) may invalidate it.
                            self.session = SessionStatus::Valid;
                            self.mark_session_offline(true);
                            if matches!(self.route, Route::Login | Route::Register) {
                                self.redirect(cached_session_route(&self.state));
                            }
                        } else {
                            let already_unknown = self.session == SessionStatus::Unknown;
                            self.session = SessionStatus::Unknown;
                            self.session_offline = false;
                            if !already_unknown {
                                self.redirect(Route::Login);
                                self.notify(
                                    ToastKind::Warning,
                                    "Session",
                                    "Can not contact server.",
                                );
                            }
                        }
                    }
                }
            }
            AppEvent::Updated { generation, result } => {
                if generation != self.auth_generation {
                    return;
                }
                match result {
                    Ok(update) => {
                        self.session_offline = false;
                        let old_devices = self.state.devices.clone();
                        self.state.user = update.user;
                        let local_alarms = std::mem::take(&mut self.state.alarms);
                        let merged = merge_server_alarms(local_alarms, update.alarms);
                        let offline_inserts = merged.offline_inserts;
                        let offline_edits = merged.offline_edits;
                        self.state.alarms = merged.alarms;
                        self.state.devices = PersistedState::unique_devices(update.devices);
                        let local_timers = std::mem::take(&mut self.state.timers);
                        let mut retry_timers = Vec::new();
                        self.state.timers = update
                            .timers
                            .into_iter()
                            .map(|server_timer| {
                                if let Some(local) = local_timers
                                    .iter()
                                    .find(|timer| timer.id == server_timer.id)
                                    && local.is_countdown()
                                    && !local.running
                                    && local.ends_at == 0
                                    && local.remaining_ms == 0
                                    && server_timer.running
                                    && local.updated > server_timer.updated
                                {
                                    retry_timers.push(local.clone());
                                    local.clone()
                                } else {
                                    server_timer
                                }
                            })
                            .collect();
                        if old_devices.is_empty() {
                            self.state.viewable_devices = self
                                .state
                                .devices
                                .iter()
                                .map(|device| device.id.clone())
                                .collect();
                        }
                        if self.session == SessionStatus::Valid {
                            if self.route == Route::Welcome && self.state.current_device.is_some() {
                                self.redirect(Route::Alarms);
                            } else if self.route == Route::Alarms
                                && self.state.current_device.is_none()
                            {
                                self.redirect(Route::Welcome);
                            } else if self.route == Route::Login || self.route == Route::Register {
                                self.redirect(if self.state.current_device.is_some() {
                                    Route::Alarms
                                } else {
                                    Route::Welcome
                                });
                            }
                        }
                        self.save();
                        for timer in retry_timers {
                            self.spawn_update_timer(timer);
                        }
                        for offline in offline_inserts {
                            let local_id = offline.id.clone();
                            self.spawn_offline_alarm_insert(local_id, offline);
                        }
                        for offline in offline_edits {
                            self.spawn_offline_alarm_edit(offline);
                        }
                    }
                    Err(err) if err.is_unauthorized() => {
                        self.invalidate_session();
                    }
                    Err(err) if err.status.is_none() && !self.state.token.is_empty() => {
                        self.mark_session_offline(true);
                    }
                    Err(_) => {
                        self.notify(ToastKind::Error, "Update", "Update failed");
                    }
                }
            }
            AppEvent::WebColors(result) => match result {
                Ok(colors) => {
                    self.state.web_colors = untamo_core::merge_web_colors(colors);
                    self.save();
                }
                Err(_) => self.notify(ToastKind::Error, "Web Colors", "Failed to get web colors"),
            },
            AppEvent::WebColorsSaved(result) => {
                if result.is_err() {
                    self.notify(ToastKind::Error, "Web Colors", "Failed to save web colors");
                }
            }
            AppEvent::RegisterCheck { seq, result } => {
                if seq == self.register.check_seq {
                    self.register.checking = false;
                    match result {
                        Ok(response) => {
                            self.register.form_pass = response.form_pass;
                            self.register.feedback = response.feed_back;
                        }
                        Err(_) => {
                            self.register.form_pass = false;
                            self.register.feedback = vec!["Password check unavailable".to_owned()];
                        }
                    }
                }
            }
            AppEvent::Registered(result) => match result {
                Ok(_) => {
                    self.register = RegisterUi::default();
                    self.notify(ToastKind::Success, "Registration", "User was registered");
                    self.redirect(Route::Login);
                }
                Err(err) => self.notify(
                    ToastKind::Error,
                    "Registration",
                    format!("Registration failed: {}", err.message),
                ),
            },
            AppEvent::Captcha(result) => {
                self.activate.fetching_captcha = false;
                match result {
                    Ok(bytes) => {
                        self.activate.captcha_image = bytes;
                        self.activate.captcha.clear();
                        self.activate.captcha_loaded = true;
                    }
                    Err(_) => {
                        self.activate.captcha_image.clear();
                        self.activate.captcha_loaded = false;
                    }
                }
            }
            AppEvent::Activated(result) => match result {
                Ok(_) => {
                    self.state.user.active = true;
                    self.session = SessionStatus::Valid;
                    self.session_offline = false;
                    crate::platform::android_ensure_baseline_sync();
                    self.notify(ToastKind::Info, "Activate", "Account activated");
                    self.redirect(Route::Welcome);
                    self.start_ws();
                    self.spawn_update();
                    self.spawn_web_colors();
                    self.spawn_audio_list();
                    self.save();
                }
                Err(_) => {
                    self.notify(ToastKind::Error, "Activate", "Account activation failed");
                    self.activate.captcha_loaded = false;
                    self.activate.captcha.clear();
                    self.activate.captcha_image.clear();
                    self.spawn_captcha();
                }
            },
            AppEvent::LoggedOut(result) => {
                if result.is_err() {
                    self.notify(ToastKind::Error, "Logged out", "Failed to clear user info");
                } else {
                    self.notify(ToastKind::Info, "Logged out", "Logged out");
                }
            }
            AppEvent::DeviceCreated(result) => match result {
                Ok(device) => {
                    let id = device.id.clone();
                    if self.state.devices.is_empty() && self.state.current_device.is_none() {
                        self.state.current_device = Some(id.clone());
                    }
                    self.state.devices = PersistedState::unique_devices(
                        self.state
                            .devices
                            .iter()
                            .cloned()
                            .chain(std::iter::once(device))
                            .collect(),
                    );
                    if !self.state.viewable_devices.contains(&id) {
                        self.state.viewable_devices.push(id);
                    }
                    self.add_device = DeviceEditorUi::default();
                    self.save();
                    self.notify(ToastKind::Success, "Device", "A new device was added");
                }
                Err(_) => self.notify(ToastKind::Error, "Device", "Failed to add a device"),
            },
            AppEvent::DeviceUpdated(result) => match result {
                Ok(device) => {
                    self.state.devices = PersistedState::unique_devices(
                        self.state
                            .devices
                            .iter()
                            .cloned()
                            .chain(std::iter::once(device))
                            .collect(),
                    );
                    self.edit_device = DeviceEditorUi::default();
                    self.save();
                    self.notify(ToastKind::Success, "Device", "A device was updated");
                }
                Err(_) => self.notify(ToastKind::Error, "Device", "Failed to update a device"),
            },
            AppEvent::DeviceDeleted { id, result } => match result {
                Ok(_) => {
                    self.state.devices.retain(|device| device.id != id);
                    self.state
                        .viewable_devices
                        .retain(|viewable| viewable != &id);
                    if self.state.current_device.as_deref() == Some(id.as_str()) {
                        self.state.current_device = None;
                        if self.route == Route::Alarms {
                            self.redirect(Route::Welcome);
                        }
                    }
                    self.delete_device = DeleteDeviceUi::default();
                    self.save();
                }
                Err(_) => self.notify(ToastKind::Error, "Device", "Can not delete device"),
            },
            AppEvent::AlarmCreated { alarm, result } => match result {
                Ok(alarm) => {
                    apply_server_alarm(&mut self.state.alarms, alarm);
                    self.alarm_editor = AlarmEditorUi::default();
                    self.save();
                    self.notify(ToastKind::Success, "Alarm", "Alarm inserted");
                }
                Err(_) => {
                    let mut offline = alarm;
                    offline.id = format!("{}OFFLINE", untamo_core::state::generate_fingerprint());
                    offline.offline = true;
                    self.state.alarms.push(offline);
                    self.alarm_editor = AlarmEditorUi::default();
                    self.save();
                    self.notify(
                        ToastKind::Error,
                        "Edit Alarm",
                        "Alarm edit save failed (offline mode)",
                    );
                }
            },
            AppEvent::AlarmUpdated {
                alarm,
                result,
                from_toggle,
            } => match result {
                Ok(saved) => {
                    let applied =
                        apply_alarm_response(&mut self.state.alarms, saved, alarm.modified);
                    if !from_toggle {
                        self.alarm_editor = AlarmEditorUi::default();
                    }
                    self.save();
                    if applied {
                        self.notify(ToastKind::Success, "Edit Alarm", "Alarm modified");
                    } else {
                        self.notify(
                            ToastKind::Info,
                            "Edit Alarm",
                            "Alarm was modified on another device",
                        );
                    }
                }
                Err(_) => {
                    let mut offline = alarm;
                    offline.offline = true;
                    if let Some(existing) =
                        self.state.alarms.iter_mut().find(|a| a.id == offline.id)
                    {
                        *existing = offline;
                    } else {
                        self.state.alarms.push(offline);
                    }
                    if !from_toggle {
                        self.alarm_editor = AlarmEditorUi::default();
                    }
                    self.save();
                    self.notify(
                        ToastKind::Error,
                        "Edit Alarm",
                        if from_toggle {
                            "Alarm edit save failed (using offline)"
                        } else {
                            "Alarm edit save failed (offline mode)"
                        },
                    );
                }
            },
            AppEvent::OfflineAlarmInserted { local_id, result } => match result {
                Ok(alarm) => {
                    self.state.alarms.retain(|a| a.id != local_id);
                    apply_server_alarm(&mut self.state.alarms, alarm);
                    self.save();
                    self.notify(
                        ToastKind::Success,
                        "Alarm",
                        "Offline Alarm inserted to an online database",
                    );
                }
                Err(_) => self.notify(
                    ToastKind::Error,
                    "Edit Alarm",
                    " Offline Alarm save failed ",
                ),
            },
            AppEvent::OfflineAlarmEdited { alarm, result } => match result {
                Ok(server_alarm) => {
                    apply_alarm_response(&mut self.state.alarms, server_alarm, alarm.modified);
                    self.save();
                    self.notify(
                        ToastKind::Success,
                        "Edit Alarm",
                        "Offline edited Alarm updated online",
                    );
                }
                Err(_) => self.notify(
                    ToastKind::Error,
                    "Edit Alarm",
                    "Offline alarm edit save failed",
                ),
            },
            AppEvent::AlarmDeleted { id, result } => match result {
                Ok(_) => {
                    self.state.alarms.retain(|alarm| alarm.id != id);
                    self.delete_alarm = DeleteAlarmUi::default();
                    self.save();
                    self.notify(ToastKind::Success, "Delete Alarm", "Alarm removed");
                }
                Err(_) => self.notify(
                    ToastKind::Error,
                    "Delete alarm",
                    "Delete alarm failed not supported offline",
                ),
            },
            AppEvent::TimerCreated { timer, result } => match result {
                Ok(saved) => {
                    if let Some(existing) = self
                        .state
                        .timers
                        .iter_mut()
                        .find(|item| item.id == saved.id)
                    {
                        *existing = saved;
                    } else {
                        self.state.timers.push(saved);
                    }
                    self.save();
                    self.notify(ToastKind::Success, "Timer", "Timer saved");
                }
                Err(_) => {
                    self.notify(
                        ToastKind::Error,
                        "Timer",
                        format!("Could not save timer {}", timer.title),
                    );
                }
            },
            AppEvent::TimerUpdated { timer, result } => match result {
                Ok(saved) => {
                    if let Some(existing) = self
                        .state
                        .timers
                        .iter_mut()
                        .find(|item| item.id == saved.id)
                    {
                        *existing = saved;
                    } else {
                        self.state.timers.push(saved);
                    }
                    self.save();
                }
                Err(_) => {
                    self.notify(
                        ToastKind::Error,
                        "Timer",
                        format!("Could not update timer {}", timer.title),
                    );
                }
            },
            AppEvent::TimerDeleted { id, result } => match result {
                Ok(_) => {
                    self.state.timers.retain(|timer| timer.id != id);
                    self.finished_timers.retain(|timer| timer.id != id);
                    if self.finished_timers.is_empty() {
                        self.stop_audio();
                    }
                    self.save();
                    self.notify(ToastKind::Success, "Timer", "Timer deleted");
                }
                Err(_) => self.notify(ToastKind::Error, "Timer", "Could not delete timer"),
            },
            AppEvent::Refresh { generation, result } => {
                if generation != self.auth_generation {
                    return;
                }
                match result {
                    Ok(response) => {
                        self.state.token = response.token;
                        self.state.expire = response.time;
                        self.state.ws_token = response.ws_token;
                        self.state.ws_pair = response.ws_pair;
                        self.state.token_time = Local::now().timestamp_millis();
                        self.api.set_token(self.state.token.clone());
                        self.save();
                        self.start_ws();
                        self.spawn_update();
                    }
                    Err(err) if err.is_unauthorized() => {
                        self.invalidate_session();
                    }
                    Err(_) if self.session == SessionStatus::Valid => {
                        self.notify(ToastKind::Error, "Session", "Failed to update token.");
                    }
                    Err(_) => {}
                }
            }
            AppEvent::Action(action) => self.handle_action(action),
            AppEvent::Forgot(result) => match result {
                Ok(_) => self.notify(
                    ToastKind::Success,
                    "Reset Password",
                    "Reset code for password was sent to email address",
                ),
                Err(_) => self.notify(ToastKind::Error, "Reset Password", "Password reset failed"),
            },
            AppEvent::ResetPassword(result) => match result {
                Ok(_) => {
                    self.notify(
                        ToastKind::Success,
                        "Reset Password",
                        "Password reset successful",
                    );
                    self.reset = ResetUi::default();
                    self.redirect(Route::Login);
                }
                Err(err) => self.notify(
                    ToastKind::Error,
                    "Reset Password",
                    format!("Password reset failed: {}", err.message),
                ),
            },
            AppEvent::Resend(result) => match result {
                Ok(_) => self.notify(
                    ToastKind::Success,
                    "Resend Activation",
                    "Activation code was sent to email address",
                ),
                Err(_) => self.notify(
                    ToastKind::Error,
                    "Resend Activation",
                    "Activation resend failed",
                ),
            },
            AppEvent::Ping { address, result } => {
                self.server.testing = false;
                match result {
                    Ok(()) => {
                        self.server.address = address;
                        self.notify(ToastKind::Success, "Server Ping", "Server is online");
                    }
                    Err(_) => {
                        self.notify(ToastKind::Error, "Server Ping", "Server is not responding")
                    }
                }
            }
            AppEvent::EditProfile { request, result } => match result {
                Ok(_) => {
                    self.state.user.email = request.email;
                    self.state.user.first_name = request.first_name;
                    self.state.user.last_name = request.last_name;
                    self.state.user.screen_name = request.screen_name;
                    self.profile.open = false;
                    self.save();
                    self.notify(
                        ToastKind::Success,
                        "Edit Profile",
                        "User information modified",
                    );
                }
                Err(err) => self.notify(
                    ToastKind::Error,
                    "Edit Profile",
                    format!("Profile save failed: {}", err.message),
                ),
            },
            AppEvent::AudioList(result) => {
                if let Ok(tracks) = result
                    && !tracks.is_empty()
                {
                    self.tracks = tracks;
                }
            }
            AppEvent::AudioLoaded { name, result } => match result {
                Ok(bytes) => {
                    self.cache_audio(&name, &bytes);
                    if self.route == Route::PlayAlarm && !self.audio_playing {
                        let should_play = self
                            .ringing_alarm
                            .as_ref()
                            .and_then(|id| self.state.alarms.iter().find(|a| &a.id == id))
                            .is_some_and(|alarm| alarm.tune == name);
                        if should_play {
                            self.play_alarm_tune(&name);
                        }
                    }
                }
                Err(_) => {
                    if self.session == SessionStatus::Valid {
                        self.notify(
                            ToastKind::Error,
                            "Audio File",
                            format!("Couldn't download a file {name}"),
                        );
                    }
                }
            },
            AppEvent::AudioPlaying(playing) => {
                self.audio_playing = playing;
                if !playing {
                    self.audio_repeat = false;
                }
            }
            AppEvent::AlarmSynced { alarm, result } => match result {
                Ok(saved) => {
                    if apply_alarm_response(&mut self.state.alarms, saved, alarm.modified) {
                        self.save();
                    }
                }
                Err(_) => {
                    let mut offline = alarm;
                    offline.offline = true;
                    if let Some(existing) =
                        self.state.alarms.iter_mut().find(|a| a.id == offline.id)
                    {
                        *existing = offline;
                    } else {
                        self.state.alarms.push(offline);
                    }
                    self.save();
                }
            },
            AppEvent::QrToken(result) => {
                self.qr.fetching = false;
                match result {
                    Ok(response) => {
                        self.qr.token = response.qr_token;
                        self.qr.pair_server = response.server;
                        self.qr.last_fetch_ms = Local::now().timestamp_millis();
                        self.qr.texture = None;
                    }
                    Err(_) => {
                        if self.qr.pair_open && self.session == SessionStatus::Valid {
                            self.notify(ToastKind::Error, "QR", "Failed to fetch QR code");
                        }
                    }
                }
            }
            AppEvent::QrLogin {
                generation,
                server,
                result,
            } => {
                if generation != self.auth_generation {
                    return;
                }
                match result {
                    Ok(response) => {
                        if let Some(server) = server
                            && let Err(error) = self.set_server_address(server)
                        {
                            self.notify(ToastKind::Error, "Log In", error);
                            return;
                        }
                        self.apply_login_response(response);
                    }
                    Err(_) => {
                        self.notify(ToastKind::Error, "Log In", "Log In Failed");
                    }
                }
            }
            AppEvent::CameraPreview {
                generation,
                width,
                height,
                rgba,
            } => {
                if self.qr.login_open && generation == self.qr.camera_generation {
                    let image = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                    match &mut self.qr.camera_texture {
                        Some(texture) if texture.resolution() == [width, height] => {
                            texture.set(image, egui::TextureOptions::LINEAR);
                        }
                        _ => {
                            self.qr.camera_texture = Some(ctx.load_texture(
                                "qr-camera-preview",
                                image,
                                egui::TextureOptions::LINEAR,
                            ));
                        }
                    }
                    self.qr.camera_starting = false;
                    self.qr.camera_active = true;
                    self.qr.camera_error = None;
                }
            }
            AppEvent::CameraZoomRange {
                generation,
                max_zoom,
            } => {
                if self.qr.login_open && generation == self.qr.camera_generation {
                    self.qr.camera_zoom_max = max_zoom.clamp(
                        crate::qr_camera::MIN_CAMERA_ZOOM,
                        crate::qr_camera::MAX_CAMERA_ZOOM,
                    );
                    if self.qr.camera_zoom > self.qr.camera_zoom_max {
                        self.qr.camera_zoom = self.qr.camera_zoom_max;
                        if let Some(tx) = &self.qr.camera_zoom_tx {
                            let _ = tx.send(self.qr.camera_zoom);
                        }
                    }
                }
            }
            AppEvent::CameraCode { generation, code } => {
                if self.qr.login_open && generation == self.qr.camera_generation {
                    self.stop_qr_camera();
                    if let Err(error) = self.submit_qr_login(&code) {
                        self.qr.login_error = Some(error);
                    }
                }
            }
            AppEvent::CameraStopped { generation, error } => {
                if generation == self.qr.camera_generation {
                    self.qr.camera_starting = false;
                    self.qr.camera_active = false;
                    self.qr.camera_stop = None;
                    self.qr.camera_texture = None;
                    if let Some(error) = error
                        && self.qr.login_open
                    {
                        self.qr.camera_error = Some(error.clone());
                        self.notify(ToastKind::Error, "QR Scanner", error);
                    }
                }
            }
            AppEvent::AdminLogin { request_id, result } => {
                if request_id == self.user_menu.admin_request_seq {
                    self.user_menu.admin_pending = false;
                    match result {
                        Ok(response) => {
                            self.admin.token = response.admin_token;
                            self.admin.time = response.time;
                            self.admin.show_pop = false;
                            self.admin.users_loaded = false;
                            self.admin_request_succeeded();
                            self.api.set_admin_token(self.admin.token.clone());
                            self.notify(ToastKind::Success, "Admin", "Admin rights granted");
                            self.navigate(Route::Admin);
                            self.spawn_admin_users();
                            self.admin.users_loaded = true;
                        }
                        Err(err) => {
                            let message = if err.is_unauthorized() {
                                "Incorrect password. Enter your current account password to get admin rights."
                                    .to_owned()
                            } else {
                                err.message
                            };
                            self.user_menu.admin_error = Some(message.clone());
                            self.notify(ToastKind::Error, "Admin", message);
                        }
                    }
                }
            }
            AppEvent::AdminUsers(result) => match result {
                Ok(users) => {
                    self.admin.users = users;
                    self.admin.users_loaded = true;
                }
                Err(err) => {
                    self.admin.users_loaded = true;
                    if err.is_unauthorized() {
                        self.admin.token.clear();
                        self.admin.time = 0;
                        self.notify(ToastKind::Error, "Admin", "Admin session expired");
                        self.redirect(Route::Alarms);
                    }
                }
            },
            AppEvent::AdminAction(result) => match result {
                Ok(users) => {
                    self.admin.users = users;
                    self.admin.confirm = None;
                    self.notify(ToastKind::Success, "Change", "Changed user");
                }
                Err(err) => {
                    self.notify(
                        ToastKind::Error,
                        "Change",
                        format!("Change failed: {}", err.message),
                    );
                    self.admin.confirm = None;
                    self.spawn_admin_users();
                }
            },
            AppEvent::OwnerLoaded(result) => match result {
                Ok(config) => {
                    self.owner.timing =
                        crate::ui::state::OwnerTiming::from_ms(config.session_length);
                    self.owner.port_text = config.email_port.to_string();
                    self.owner.config = Some(config);
                    self.owner.error = None;
                }
                Err(err) => {
                    self.owner.error = Some(err.message);
                    self.notify(
                        ToastKind::Error,
                        "Owner Config",
                        "Failed to load owner config",
                    );
                }
            },
            AppEvent::OwnerSaved(result) => match result {
                Ok(config) => {
                    self.owner.timing =
                        crate::ui::state::OwnerTiming::from_ms(config.session_length);
                    self.owner.port_text = config.email_port.to_string();
                    self.owner.config = Some(config);
                    self.notify(
                        ToastKind::Success,
                        "Owner Config",
                        "Owner config was changed",
                    );
                    self.redirect(Route::Admin);
                }
                Err(_) => {
                    self.notify(
                        ToastKind::Error,
                        "Owner Config",
                        "Owner config change failed",
                    );
                    self.spawn_owner_config();
                }
            },
            AppEvent::PushConfig(result) => {
                self.settings.push.config_loading = false;
                match result {
                    Ok(config) => {
                        self.settings.push.config = Some(config);
                        self.settings.push.config_loaded = true;
                        self.settings.push.config_error = None;
                    }
                    Err(error) => {
                        self.settings.push.config_loaded = false;
                        self.settings.push.config_error = Some(error.message);
                    }
                }
            }
        }
    }

    pub(crate) fn spawn_admin_users(&mut self) {
        let api = self.api.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = api.admin_users().await;
            events.send(AppEvent::AdminUsers(result));
        });
    }

    pub(crate) fn spawn_admin_action(&mut self, confirm: AdminConfirm) {
        let api = self.api.clone();
        let events = self.events.clone();
        let action = match &confirm {
            AdminConfirm::Delete(id) => AdminRequest::Delete(id.clone()),
            AdminConfirm::ToggleActive(id) => {
                let active = self
                    .admin
                    .users
                    .iter()
                    .find(|u| u.user == *id)
                    .map(|u| !u.active)
                    .unwrap_or(false);
                let admin = self
                    .admin
                    .users
                    .iter()
                    .find(|u| u.user == *id)
                    .map(|u| u.admin)
                    .unwrap_or(false);
                AdminRequest::Update {
                    id: id.clone(),
                    active,
                    admin,
                }
            }
            AdminConfirm::ToggleAdmin(id) => {
                let active = self
                    .admin
                    .users
                    .iter()
                    .find(|u| u.user == *id)
                    .map(|u| u.active)
                    .unwrap_or(false);
                let admin = self
                    .admin
                    .users
                    .iter()
                    .find(|u| u.user == *id)
                    .map(|u| !u.admin)
                    .unwrap_or(false);
                AdminRequest::Update {
                    id: id.clone(),
                    active,
                    admin,
                }
            }
        };
        self.runtime.spawn(async move {
            let result = match action {
                AdminRequest::Delete(id) => api.admin_delete_user(&id).await,
                AdminRequest::Update { id, active, admin } => {
                    api.admin_update_user(&id, active, admin).await
                }
            };
            events.send(AppEvent::AdminAction(result));
        });
    }

    pub(crate) fn spawn_owner_config(&mut self) {
        let api = self.api.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = api.owner_settings().await;
            events.send(AppEvent::OwnerLoaded(result));
        });
    }

    pub(crate) fn spawn_owner_save(&mut self, mut config: OwnerConfig) {
        let api = self.api.clone();
        let events = self.events.clone();
        config.owner_id = config.owner_id.trim().to_owned();
        config.email = config.email.trim().to_owned();
        config.email_identity = config.email_identity.trim().to_owned();
        config.email_server = config.email_server.trim().to_owned();
        config.database_path = config.database_path.trim().to_owned();
        config.database_type = config.database_type.trim().to_owned();
        let config_for_save = config.clone();
        self.runtime.spawn(async move {
            let result = api.set_owner_settings(&config_for_save).await;
            events.send(AppEvent::OwnerSaved(result));
        });
    }

    fn draw_toasts(&mut self, ctx: &Context, p: &Palette) {
        let now = Local::now().timestamp_millis();
        self.toasts.retain(|toast| toast.expires_at > now);
        if self.toasts.is_empty() {
            return;
        }
        let mut dismiss = Vec::new();
        let insets = crate::platform::system_insets();
        let toast_width =
            (ctx.viewport_rect().width() - insets.left.max(0.0) - insets.right.max(0.0) - 48.0)
                .clamp(180.0, 340.0);
        egui::Area::new(Id::unique("toasts"))
            .anchor(
                Align2::RIGHT_TOP,
                [-12.0 - insets.right.max(0.0), 12.0 + insets.top.max(0.0)],
            )
            .order(Order::Foreground)
            .show(ctx, |ui| {
                ui.with_layout(Layout::top_down(egui::Align::Max), |ui| {
                    for toast in self.toasts.iter().rev().take(5) {
                        let bg = match toast.kind {
                            ToastKind::Success => p.success,
                            ToastKind::Error => p.error,
                            ToastKind::Warning => p.warning,
                            ToastKind::Info => p.info,
                        };
                        let fg = match toast.kind {
                            ToastKind::Success => p.success_content,
                            ToastKind::Error => p.error_content,
                            ToastKind::Warning => p.warning_content,
                            ToastKind::Info => p.info_content,
                        };
                        let frame = egui::Frame::new()
                            .fill(bg)
                            .corner_radius(8)
                            .inner_margin(Margin::symmetric(14, 10))
                            .shadow(egui::epaint::Shadow {
                                offset: [0, 4],
                                blur: 12,
                                spread: 0,
                                color: Color32::from_black_alpha(50),
                            });
                        let response = frame.show(ui, |ui| {
                            ui.set_max_width(toast_width);
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(&toast.title)
                                            .font(theme::semibold_font(14.0))
                                            .color(fg),
                                    );
                                    if !toast.description.is_empty() {
                                        ui.label(
                                            RichText::new(&toast.description)
                                                .font(theme::regular_font(12.0))
                                                .color(fg.gamma_multiply(0.85)),
                                        );
                                    }
                                });
                                if widgets::icon_button(
                                    ui,
                                    p,
                                    crate::ui::icons::Icon::Close,
                                    widgets::ButtonVariant::Ghost,
                                    widgets::ButtonSize::Xs,
                                )
                                .clicked()
                                {
                                    dismiss.push(toast.id);
                                }
                            });
                        });
                        let _ = response;
                    }
                });
            });
        self.toasts.retain(|toast| !dismiss.contains(&toast.id));
    }

    fn draw_navbar(&mut self, ui: &mut Ui, p: &Palette) {
        let height = self.state.height.max(32) as f32;
        let rect = ui.max_rect();
        paint_navbar_gradient(ui.painter(), rect);
        self.alarm_link_rect = None;

        let insets = crate::platform::system_insets();
        let nav_top_pad = if self.state.nav_bar_top {
            insets.top.max(0.0)
        } else {
            0.0
        };
        let nav_bottom_pad = if self.state.nav_bar_top {
            0.0
        } else {
            insets.bottom.max(insets.ime).max(0.0)
        };
        let content_rect = egui::Rect::from_min_max(
            egui::pos2(
                rect.left() + 8.0 + insets.left.max(0.0),
                rect.top() + nav_top_pad,
            ),
            egui::pos2(
                rect.right() - 8.0 - insets.right.max(0.0),
                rect.bottom() - nav_bottom_pad,
            ),
        );
        let viewport = ui.ctx().viewport_rect();
        let is_mobile = crate::platform::push_supported() || viewport.width() < 600.0;
        let show_brand = !is_mobile || viewport.width() > viewport.height();
        let now_time = ui.input(|input| input.time) as f32;

        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(content_rect)
                .layout(Layout::left_to_right(egui::Align::Center)),
            |ui| {
                // Brand button (narrow clock logo + optional "Untamo" label).
                let logo_height = height * 0.9;
                // The logo SVG's viewBox is 222.62 x 303.61; keep its natural
                // aspect ratio instead of stretching it into a square.
                let logo_width = logo_height * (222.62 / 303.61);
                let brand_galley = ui.painter().layout_no_wrap(
                    "Untamo".to_owned(),
                    theme::bold_font(16.0),
                    p.base_content,
                );
                let brand_gap = 8.0;
                let brand_pad_x = 8.0;
                let brand_border = 1.0;
                let brand_content_w = logo_width
                    + if show_brand {
                        brand_gap + brand_galley.size().x
                    } else {
                        0.0
                    };
                let brand_width = brand_content_w + (brand_pad_x + brand_border) * 2.0;
                let (brand_rect, brand_resp) = ui.allocate_exact_size(
                    egui::vec2(brand_width, content_rect.height()),
                    egui::Sense::click(),
                );
                brand_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Open settings")
                });
                let motion = animations_enabled();
                if brand_resp.hovered() && motion {
                    if self.logo_anim_start.is_none()
                        || self.logo_anim_until.is_none_or(|until| now_time >= until)
                    {
                        self.logo_anim_start = Some(now_time);
                    }
                    self.logo_anim_until = Some(now_time + 2.0);
                }
                let animate = motion
                    && self.logo_anim_start.is_some()
                    && self.logo_anim_until.is_some_and(|until| now_time < until);
                let elapsed = if animate {
                    now_time - self.logo_anim_start.unwrap_or(now_time)
                } else {
                    0.0
                };
                let logo_center = egui::pos2(
                    brand_rect.left() + brand_border + brand_pad_x + logo_width / 2.0,
                    brand_rect.center().y,
                );
                let logo_rect =
                    egui::Rect::from_center_size(logo_center, egui::vec2(logo_width, logo_height));
                if ui.is_rect_visible(logo_rect) {
                    crate::ui::alarm_clock::paint(
                        ui.ctx(),
                        ui.painter(),
                        logo_rect,
                        crate::ui::alarm_clock::ClockSlot::Header,
                        if animate {
                            crate::ui::alarm_clock::ClockMode::Hello
                        } else {
                            crate::ui::alarm_clock::ClockMode::Idle
                        },
                        elapsed,
                        Some(toolbar_clock_time()),
                        None,
                        None,
                    );
                }
                if show_brand {
                    let text_x =
                        brand_rect.left() + brand_border + brand_pad_x + logo_width + brand_gap;
                    let text_pos =
                        egui::pos2(text_x, brand_rect.center().y - brand_galley.size().y / 2.0);
                    ui.painter().galley(text_pos, brand_galley, p.base_content);
                }
                if brand_resp.clicked() {
                    self.settings.show = !self.settings.show;
                    if motion {
                        self.logo_anim_start = Some(now_time);
                        self.logo_anim_until = Some(now_time + 2.0);
                    }
                }
                if brand_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }

                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let pointing_icon = if self.state.nav_bar_top {
                        crate::ui::icons::Icon::ChevronDown
                    } else {
                        crate::ui::icons::Icon::ChevronUp
                    };

                    // Avatar sits at the far right (with an extra 4px left
                    // margin, matching `ml-1` on the reference avatar).
                    if self.session == SessionStatus::Valid
                        || self.session == SessionStatus::Activate
                    {
                        let initials = self.state.user.initials();
                        let avatar_size = if height < 30.0 {
                            18.0
                        } else if height < 35.0 {
                            24.0
                        } else if height < 51.0 {
                            32.0
                        } else if height < 68.0 {
                            40.0
                        } else {
                            48.0
                        };
                        let (avatar_rect, avatar_resp) = ui.allocate_exact_size(
                            egui::vec2(avatar_size, avatar_size),
                            egui::Sense::click(),
                        );
                        avatar_resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                ui.is_enabled(),
                                "User menu",
                            )
                        });
                        ui.painter().circle_filled(
                            avatar_rect.center(),
                            avatar_size / 2.0,
                            p.primary,
                        );
                        ui.painter().text(
                            avatar_rect.center(),
                            Align2::CENTER_CENTER,
                            initials,
                            theme::bold_font(avatar_size * 0.4),
                            p.primary_content,
                        );
                        if avatar_resp.clicked() {
                            self.user_menu.show = !self.user_menu.show;
                        }
                        if avatar_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        ui.add_space(4.0);
                    } else if self.session == SessionStatus::Guest {
                        let avatar_size = if height < 30.0 {
                            18.0
                        } else if height < 35.0 {
                            24.0
                        } else if height < 51.0 {
                            32.0
                        } else if height < 68.0 {
                            40.0
                        } else {
                            48.0
                        };
                        let (avatar_rect, avatar_resp) = ui.allocate_exact_size(
                            egui::vec2(avatar_size, avatar_size),
                            egui::Sense::click(),
                        );
                        avatar_resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                ui.is_enabled(),
                                "Guest menu",
                            )
                        });
                        let painter = ui.painter();
                        painter.circle_filled(avatar_rect.center(), avatar_size / 2.0, p.base_300);
                        painter.circle_stroke(
                            avatar_rect.center(),
                            avatar_size / 2.0 - 0.5,
                            egui::Stroke::new(1.5, p.muted_text()),
                        );
                        let icon_rect = egui::Rect::from_center_size(
                            avatar_rect.center(),
                            egui::Vec2::splat(avatar_size * 0.58),
                        );
                        crate::ui::icons::paint(
                            ui.painter(),
                            ui.ctx(),
                            icon_rect,
                            crate::ui::icons::Icon::Smile,
                            p.base_content,
                        );
                        if avatar_resp.clicked() {
                            self.user_menu.show = !self.user_menu.show;
                        }
                        if avatar_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        ui.add_space(4.0);
                    }

                    if self.session == SessionStatus::Valid
                        && self.admin.time > Local::now().timestamp_millis()
                    {
                        let remaining =
                            (self.admin.time - Local::now().timestamp_millis()).max(0) / 1000;
                        let label = format!("Admin ({:02}:{:02})", remaining / 60, remaining % 60);
                        let resp =
                            widgets::nav_link(ui, p, &label, p.error, &[(pointing_icon, 2.0)]);
                        if resp.clicked() {
                            if self.route == Route::Admin {
                                self.admin.show_pop = !self.admin.show_pop;
                            } else {
                                self.navigate(Route::Admin);
                            }
                        }
                    }

                    match self.session {
                        SessionStatus::Valid => {
                            if widgets::nav_link(ui, p, "Devices", p.base_content, &[]).clicked() {
                                self.show_device_menu = !self.show_device_menu;
                            }
                            if widgets::nav_link(ui, p, "Timers", p.base_content, &[]).clicked() {
                                self.navigate(Route::Timers);
                            }
                            if widgets::nav_link(ui, p, "Stopwatch", p.base_content, &[]).clicked()
                            {
                                self.navigate(Route::Stopwatch);
                            }
                            let mut trailing = Vec::new();
                            if self.audio_playing {
                                trailing.push((crate::ui::icons::Icon::Play, 4.0));
                            }
                            if self.route == Route::Alarms {
                                trailing.push((pointing_icon, 2.0));
                            }
                            let alarm_link =
                                widgets::nav_link(ui, p, "Alarms", p.base_content, &trailing);
                            self.alarm_link_rect = Some(alarm_link.rect);
                            if alarm_link.clicked() {
                                if self.route == Route::Alarms {
                                    self.alarm_pop = !self.alarm_pop;
                                } else {
                                    self.navigate(Route::Alarms);
                                }
                            }
                        }
                        SessionStatus::Guest => {
                            if widgets::nav_link(ui, p, "Timers", p.base_content, &[]).clicked() {
                                self.navigate(Route::Timers);
                            }
                            if widgets::nav_link(ui, p, "Stopwatch", p.base_content, &[]).clicked()
                            {
                                self.navigate(Route::Stopwatch);
                            }
                            let mut trailing = Vec::new();
                            if self.audio_playing {
                                trailing.push((crate::ui::icons::Icon::Play, 4.0));
                            }
                            if self.route == Route::Alarms {
                                trailing.push((pointing_icon, 2.0));
                            }
                            let alarm_link =
                                widgets::nav_link(ui, p, "Alarms", p.base_content, &trailing);
                            self.alarm_link_rect = Some(alarm_link.rect);
                            if alarm_link.clicked() {
                                if self.route == Route::Alarms {
                                    self.alarm_pop = !self.alarm_pop;
                                } else {
                                    self.navigate(Route::Alarms);
                                }
                            }
                        }
                        SessionStatus::Activate => {}
                        _ => {
                            if widgets::nav_link(ui, p, "About", p.base_content, &[]).clicked() {
                                self.user_menu.show_about = true;
                            }
                            let server_label = if crate::platform::push_supported() {
                                "Server"
                            } else {
                                "Server Location"
                            };
                            if widgets::nav_link(ui, p, server_label, p.base_content, &[]).clicked()
                            {
                                self.server.address = self.state.address.clone();
                                self.show_server = true;
                            }
                            if self.route == Route::Login {
                                if widgets::nav_link(ui, p, "Register", p.base_content, &[])
                                    .clicked()
                                {
                                    self.redirect(Route::Register);
                                }
                            } else if widgets::nav_link(ui, p, "LogIn", p.base_content, &[])
                                .clicked()
                            {
                                self.redirect(Route::Login);
                            }
                        }
                    }
                });
            },
        );
    }

    fn draw_page(&mut self, ui: &mut Ui, p: &Palette) {
        match self.route {
            Route::Login => self.page_login(ui, p),
            Route::Register => self.page_register(ui, p),
            Route::Welcome => self.page_welcome(ui, p),
            Route::Alarms => self.page_alarms(ui, p),
            Route::Stopwatch => self.page_stopwatch(ui, p),
            Route::Timers => self.page_timers(ui, p),
            Route::Activate => self.page_activate(ui, p),
            Route::ResetPassword => self.page_reset_password(ui, p),
            Route::Clueless => {
                ui.label(
                    RichText::new("We have no idea how you ended up here. Just click any of the links above.. or not.")
                        .font(theme::regular_font(16.0))
                        .color(p.base_content),
                );
            }
            Route::Admin => self.page_admin(ui, p),
            Route::Owner => self.page_owner(ui, p),
            Route::PlayAlarm => self.page_play_alarm(ui, p),
        }
    }

    fn draw_overlays(&mut self, ctx: &Context, p: &Palette) {
        self.show_alarm_pop(ctx, p);
        self.show_timer_finished_pop(ctx, p);
        self.show_admin_pop(ctx, p);
        self.show_settings_modal(ctx, p);
        self.show_color_modal(ctx, p);
        self.show_user_menu_modal(ctx, p);
        self.show_guest_login_confirm_modal(ctx, p);
        self.show_profile_modal(ctx, p);
        self.show_server_modal(ctx, p);
        self.show_about_modal(ctx, p);
        self.show_logout_modal(ctx, p);
        self.show_clear_settings_modal(ctx, p);
        self.show_change_colors_modal(ctx, p);
        self.show_admin_login_modal(ctx, p);
        self.show_device_menu_modal(ctx, p);
        self.show_add_device_modal(ctx, p);
        self.show_edit_device_modal(ctx, p);
        self.show_delete_device_modal(ctx, p);
        self.show_qr_pairing_modal(ctx, p);
        self.show_qr_login_modal(ctx, p);
        self.show_timer_picker_modal(ctx, p);
        self.show_emoji_picker_modal(ctx, p);
    }
}

enum AdminRequest {
    Delete(String),
    Update {
        id: String,
        active: bool,
        admin: bool,
    },
}

/// Paints the navbar's radial blue wash. The CSS reference is
/// `radial-gradient(circle, rgba(52,124,228,0.57) 50%, rgba(157,182,225,0) 100%)`
/// (interpolated premultiplied, so the un-premultiplied color stays constant
/// while alpha fades to zero at the farthest corner).
fn paint_navbar_gradient(painter: &egui::Painter, rect: egui::Rect) {
    use egui::epaint::Mesh;
    let w = rect.width();
    let h = rect.height();
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let center = rect.center();
    let radius = ((w * 0.5).powi(2) + (h * 0.5).powi(2)).sqrt().max(1.0);
    let color_at = |pos: egui::Pos2| -> Color32 {
        let dist = pos.distance(center) / radius;
        let mut alpha = 0.570_448_3_f32;
        if dist > 0.5 {
            alpha *= ((1.0 - dist) / 0.5).clamp(0.0, 1.0);
        }
        Color32::from_rgba_unmultiplied(52, 124, 228, (alpha * 255.0).round() as u8)
    };
    let cols = ((w / 10.0).ceil() as usize).clamp(16, 128);
    let rows = 4usize;
    let mut mesh = Mesh::default();
    for row in 0..=rows {
        let y = rect.top() + h * row as f32 / rows as f32;
        for col in 0..=cols {
            let x = rect.left() + w * col as f32 / cols as f32;
            let pos = egui::pos2(x, y);
            mesh.colored_vertex(pos, color_at(pos));
        }
    }
    let stride = (cols + 1) as u32;
    for row in 0..rows as u32 {
        for col in 0..cols as u32 {
            let tl = row * stride + col;
            let tr = tl + 1;
            let bl = tl + stride;
            let br = bl + 1;
            mesh.add_triangle(tl, bl, tr);
            mesh.add_triangle(tr, bl, br);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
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
    pub(crate) fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = self.palette(&ctx);

        // Backspace/Escape navigation when no modal handles it
        if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && !self.any_modal_open()
            && !self.go_back()
            && self.route == Route::Login
        {
            // nothing
        }

        // Background
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, p.base_100);

        let insets = crate::platform::system_insets();
        let inset = |value: f32| value.max(0.0).round().clamp(0.0, 120.0) as i8;
        let safe_top = insets.top.max(0.0);
        let safe_bottom = insets.bottom.max(insets.ime).max(0.0);
        let safe_left = insets.left.max(0.0);
        let safe_right = insets.right.max(0.0);
        let nav_height = self.state.height.max(32) as f32;
        let nav_frame = egui::Frame::new().fill(Color32::TRANSPARENT);
        if self.state.nav_bar_top {
            egui::Panel::top("navbar")
                .exact_size(nav_height + safe_top)
                .frame(nav_frame)
                .show(ui, |ui| self.draw_navbar(ui, &p));
        } else {
            egui::Panel::bottom("navbar")
                .exact_size(nav_height + safe_bottom)
                .frame(nav_frame)
                .show(ui, |ui| self.draw_navbar(ui, &p));
        }

        let content_margin = if self.state.nav_bar_top {
            Margin {
                left: inset(16.0 + safe_left),
                right: inset(16.0 + safe_right),
                top: inset(16.0),
                bottom: inset(16.0 + safe_bottom),
            }
        } else {
            Margin {
                left: inset(16.0 + safe_left),
                right: inset(16.0 + safe_right),
                top: inset(16.0 + safe_top),
                bottom: inset(16.0),
            }
        };
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.base_100)
                    .inner_margin(content_margin),
            )
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("page_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.draw_page(ui, &p);
                    });
            });

        // Navigation redirects
        if !matches!(
            self.session,
            SessionStatus::Valid | SessionStatus::Activate | SessionStatus::Guest
        ) && self.route == Route::Alarms
        {
            self.redirect(Route::Login);
        }

        self.draw_overlays(&ctx, &p);
        self.draw_toasts(&ctx, &p);

        let anim_time = ui.input(|input| input.time) as f32;
        if self.logo_anim_until.is_some_and(|until| anim_time < until) {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if self.logo_anim_until.is_some() {
            self.logo_anim_until = None;
            self.logo_anim_start = None;
        }
        if self.route == Route::PlayAlarm
            || self.task.show
            || self.any_modal_open()
            || self.timer_running()
        {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else if !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if matches!(
            self.session,
            SessionStatus::Valid | SessionStatus::Activate | SessionStatus::Guest
        ) {
            let now_ms = Local::now().timestamp_millis();
            let until_minute = (60_000 - now_ms.rem_euclid(60_000)).max(25) as u64;
            let mut repaint_ms = 1000.min(until_minute);
            if let Some((_, due)) = self.scheduled_alarm {
                let remaining = (due - now_ms).max(0) as u64;
                repaint_ms = repaint_ms.min(remaining.max(25));
            }
            ctx.request_repaint_after(Duration::from_millis(repaint_ms));
        } else {
            // Keep the toolbar clock hands in sync with local time even on
            // signed-out screens (login/register/activation).
            let now_ms = Local::now().timestamp_millis();
            let until_minute = (60_000 - now_ms.rem_euclid(60_000)).max(25) as u64;
            ctx.request_repaint_after(Duration::from_millis(until_minute));
        }
    }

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
        let mut api = ApiClient::new(state.address.clone());
        if !state.token.is_empty() {
            api.set_token(state.token.clone());
        }
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(1)
            .build()
            .expect("failed to create tokio runtime");
        let (tx, rx) = mpsc::unbounded_channel();
        let events = EventSender {
            tx,
            ctx: Arc::new(RwLock::new(ctx.clone())),
        };
        let audio = AudioHandle::spawn(events.clone());
        let audio_dir = std::env::temp_dir().join("untamo-kittest-audio");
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
}

impl UntamoApp {
    pub(crate) fn handle_notification_route(&mut self) {
        if let Some((route_name, _reminder_id)) = crate::platform::take_notification_route()
            && let Some(route) = notification_route_from_name(&route_name)
        {
            self.pending_notification_route = Some(route);
        }
        let Some(route) = self.pending_notification_route else {
            return;
        };
        if self.state.token.is_empty() && !self.state.guest {
            self.pending_notification_route = None;
            return;
        }
        if matches!(self.session, SessionStatus::Valid | SessionStatus::Guest) {
            self.pending_notification_route = None;
            self.navigate(route);
        }
    }

    pub(crate) fn handle_launch_ring_alarm(&mut self, ctx: &Context) {
        let Some(alarm_id) = self.launch_ring_alarm.take() else {
            return;
        };
        let current_device = self.state.current_device.clone();
        let Some(alarm) = self
            .state
            .alarms
            .iter()
            .find(|alarm| {
                alarm.id == alarm_id
                    && alarm.active
                    && current_device
                        .as_ref()
                        .is_some_and(|device| alarm.devices.contains(device))
            })
            .cloned()
        else {
            return;
        };
        self.start_ringing(ctx, alarm);
    }

    pub(crate) fn tick_background(&mut self, ctx: &Context) {
        self.poll_emoji_search();
        self.tick_emoji_prewarm(ctx);
        while let Ok(event) = self.rx.try_recv() {
            self.handle_event(ctx, event);
        }
        self.handle_push_sync_event(ctx);
        self.poll_android_push();
        if crate::platform::take_back_request() && !self.go_back() {
            crate::platform::move_task_to_back();
        }
        if self.qr.login_open
            && self.qr.camera_waiting_permission
            && let Some(granted) = crate::platform::take_camera_permission_result()
        {
            self.qr.camera_waiting_permission = false;
            self.qr.camera_starting = false;
            if granted {
                self.start_qr_camera();
            } else {
                let message = "Camera permission was denied. Allow camera access in system settings and try again.".to_owned();
                self.qr.camera_error = Some(message.clone());
                self.notify(ToastKind::Error, "QR Scanner", message);
            }
        }
        if let Some(action) = crate::platform::take_android_alarm_action() {
            self.handle_android_alarm_action(ctx, action);
        }
        if let Some(max_zoom) = crate::platform::take_android_qr_started()
            && self.qr.login_open
            && (self.qr.camera_starting || self.qr.camera_active)
        {
            self.qr.camera_starting = false;
            self.qr.camera_active = true;
            self.qr.camera_error = None;
            self.qr.camera_zoom_max = max_zoom.clamp(
                crate::qr_camera::MIN_CAMERA_ZOOM,
                crate::qr_camera::MAX_CAMERA_ZOOM,
            );
            self.qr.camera_zoom = self
                .qr
                .camera_zoom
                .clamp(crate::qr_camera::MIN_CAMERA_ZOOM, self.qr.camera_zoom_max);
        }
        if let Some(error) = crate::platform::take_android_qr_error()
            && self.qr.login_open
            && (self.qr.camera_starting || self.qr.camera_active)
        {
            self.stop_qr_camera();
            self.qr.camera_error = Some(error.clone());
            self.notify(ToastKind::Error, "QR Scanner", error);
        }
        if let Some((zoom, max_zoom)) = crate::platform::take_android_qr_zoom()
            && self.qr.login_open
            && (self.qr.camera_active || self.qr.camera_starting)
        {
            self.qr.camera_zoom_max = max_zoom.clamp(
                crate::qr_camera::MIN_CAMERA_ZOOM,
                crate::qr_camera::MAX_CAMERA_ZOOM,
            );
            self.qr.camera_zoom =
                zoom.clamp(crate::qr_camera::MIN_CAMERA_ZOOM, self.qr.camera_zoom_max);
        }
        if let Some(code) = crate::platform::take_android_qr_code()
            && self.qr.login_open
            && (self.qr.camera_active || self.qr.camera_starting)
        {
            self.stop_qr_camera();
            if let Err(error) = self.submit_qr_login(&code) {
                self.qr.login_error = Some(error);
            }
        }
        if let Some(outcome) = crate::platform::take_save_export_result() {
            self.handle_save_export_result(outcome);
        }
        if let Some(alarm_id) = crate::platform::take_launch_alarm()
            && (!self.state.token.is_empty() || self.state.guest)
            && self.session != SessionStatus::NotValid
            && self.ringing_alarm.as_deref() != Some(alarm_id.as_str())
            && let Some(alarm) = self
                .state
                .alarms
                .iter()
                .find(|alarm| alarm.id == alarm_id)
                .cloned()
        {
            self.start_ringing(ctx, alarm);
        }
        self.handle_launch_ring_alarm(ctx);
        self.handle_notification_route();

        self.tick_desktop_window(ctx);

        // Resolve system theme changes for System mode (only while a window
        // exists; reopening recomputes the current system theme).
        if !self.desktop_window_detached {
            let light = self.light(ctx);
            if self.applied_light != Some(light) {
                self.applied_light = Some(light);
                self.state.is_light = light;
                theme::apply_theme(ctx, light);
            } else if self.state.is_light != light {
                self.state.is_light = light;
            }
        }

        // Admin session expiry
        let now_ms = Local::now().timestamp_millis();
        if self.admin.time > 0 && self.admin.time <= now_ms {
            self.admin.time = 0;
            self.admin.token.clear();
            self.admin.users.clear();
            self.api.set_admin_token("");
            if self.route == Route::Admin || self.route == Route::Owner {
                self.redirect(Route::Alarms);
            }
        }

        // Retry an unreachable server while a persisted session is still
        // present, and periodically refresh a valid snapshot as a fallback for
        // missed WebSocket broadcasts (including while hidden in the tray).
        if !self.state.token.is_empty() {
            let now = Local::now().timestamp_millis();
            match self.session {
                SessionStatus::Unknown if now - self.last_session_retry_ms >= 30_000 => {
                    self.last_session_retry_ms = now;
                    self.spawn_validate_session();
                }
                SessionStatus::Valid if self.session_offline => {
                    if now - self.last_session_retry_ms >= 30_000 {
                        self.last_session_retry_ms = now;
                        self.spawn_validate_session();
                    }
                }
                SessionStatus::Valid if now - self.last_background_sync_ms >= 5 * 60 * 1000 => {
                    self.last_background_sync_ms = now;
                    self.spawn_update();
                    self.spawn_web_colors();
                }
                _ => {}
            }
        }

        self.tick_alarm_watcher(ctx);
        self.tick_timers();
        if !self.desktop_window_detached {
            self.schedule_background_repaint(ctx);
        }
    }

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

    fn tick_desktop_window(&mut self, ctx: &Context) {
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

    fn schedule_background_repaint(&self, ctx: &Context) {
        if self.route == Route::PlayAlarm
            || self.task.show
            || self.any_modal_open()
            || self.timer_running()
        {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else if !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if matches!(
            self.session,
            SessionStatus::Valid | SessionStatus::Activate | SessionStatus::Guest
        ) {
            let mut repaint_ms = 1000;
            if let Some((_, due)) = self.scheduled_alarm {
                let remaining = (due - Local::now().timestamp_millis()).max(0) as u64;
                repaint_ms = repaint_ms.min(remaining.max(25));
            }
            ctx.request_repaint_after(Duration::from_millis(repaint_ms));
        } else if crate::platform::desktop_tray_available()
            && crate::platform::desktop_window_hide_supported()
        {
            // Poll the viewport minimized state even on screens without an
            // active alarm/session repaint loop, so minimize-to-tray reacts.
            ctx.request_repaint_after(Duration::from_millis(1000));
        }
    }

    fn any_modal_open(&self) -> bool {
        self.settings.show
            || self.colors.open
            || self.profile.open
            || self.user_menu.show
            || self.user_menu.show_about
            || self.user_menu.show_logout
            || self.user_menu.show_clear_settings
            || self.user_menu.show_guest_login_confirm
            || self.user_menu.show_change_colors
            || self.user_menu.show_admin_login
            || self.show_server
            || self.show_forgot
            || self.show_resend
            || self.show_device_menu
            || self.add_device.open
            || self.edit_device.open
            || self.delete_device.open
            || self.alarm_editor.open
            || self.delete_alarm.open
            || self.qr.pair_open
            || self.qr.login_open
            || self.emoji.picker_open
            || self.task.show
    }
}

pub(crate) fn animations_enabled() -> bool {
    !matches!(
        std::env::var("UNTAMO_REDUCED_MOTION").as_deref(),
        Ok("1" | "true" | "TRUE" | "yes" | "on")
    )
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

fn find_repo_root() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        for dir in exe.ancestors() {
            if dir.join("backend").join("Cargo.toml").is_file()
                && dir.join("native-gui").join("Cargo.toml").is_file()
            {
                return Some(dir.to_path_buf());
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for dir in cwd.ancestors() {
            if dir.join("backend").join("Cargo.toml").is_file()
                && dir.join("native-gui").join("Cargo.toml").is_file()
            {
                return Some(dir.to_path_buf());
            }
        }
    }
    None
}

/// `untamo --test-session`: delegate to the repository-root `untamo` launcher,
/// which starts the isolated backend, prints server/user/password/device/alarm
/// information, and opens this egui app already logged in for that session.
pub fn launch_test_session() -> Result<(), String> {
    let Some(root) = find_repo_root() else {
        return Err(
            "cannot locate repository root; run `cargo demo --test-session` from the repo root"
                .to_owned(),
        );
    };
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = std::process::Command::new(cargo);
    command.current_dir(&root).arg("run").arg("--quiet");
    if !cfg!(debug_assertions) {
        command.arg("--release");
    }
    command.args(["--bin", "untamo", "--", "--test-session"]);
    let status = command
        .status()
        .map_err(|error| format!("failed to launch test session: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("test session exited with {status}"))
    }
}

fn parse_ring_alarm<I: IntoIterator<Item = String>>(args: I) -> Option<String> {
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--ring" {
            return args.next().filter(|value| !value.is_empty());
        }
        if let Some(value) = arg.strip_prefix("--ring=") {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

fn cached_session_route(state: &PersistedState) -> Route {
    if state.current_device.is_some() {
        Route::Alarms
    } else {
        Route::Welcome
    }
}

fn notification_route_from_name(name: &str) -> Option<Route> {
    match name.trim().to_ascii_lowercase().as_str() {
        "alarms" => Some(Route::Alarms),
        "timers" => Some(Route::Timers),
        "stopwatch" => Some(Route::Stopwatch),
        _ => None,
    }
}

fn ring_alarm_from_args() -> Option<String> {
    parse_ring_alarm(std::env::args().skip(1))
}

/// Local wall-clock hour/minute shown by the toolbar logo's hands.
/// Unit tests pin 12:00 so snapshot goldens stay time-independent.
fn toolbar_clock_time() -> (u8, u8) {
    #[cfg(test)]
    {
        (12, 0)
    }
    #[cfg(not(test))]
    {
        let now = Local::now();
        (now.hour() as u8, now.minute() as u8)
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

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
pub fn run_android(app: winit::platform::android::activity::AndroidApp) {
    use std::sync::OnceLock;
    use tracing_subscriber::prelude::*;

    static LOGGING: OnceLock<()> = OnceLock::new();
    LOGGING.get_or_init(|| {
        let filter = tracing_subscriber::EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,wgpu_hal=warn"));
        let android_layer = paranoid_android::layer(env!("CARGO_PKG_NAME"))
            .with_ansi(false)
            .with_thread_names(true);
        tracing_subscriber::registry()
            .with(filter)
            .with(android_layer)
            .init();
    });

    let previous_panic_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|location| {
                format!(
                    "{}:{}:{}",
                    location.file(),
                    location.line(),
                    location.column()
                )
            })
            .unwrap_or_else(|| "unknown".to_owned());
        tracing::error!(location = %location, "untamo panicked: {info}");
        previous_panic_hook(info);
    }));

    // SAFETY: android_main runs before eframe/wgpu spawn threads for this
    // process and this is the only place that sets these process env vars.
    unsafe {
        std::env::set_var("RUST_BACKTRACE", "full");
        // Android emulators (and some vendor Vulkan drivers) report
        // conformance version 0 even though they work for egui; wgpu hides
        // those adapters unless explicitly allowed.
        std::env::set_var("WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER", "1");
        if std::env::var_os("UNTAMO_EGUI_STATE").is_none()
            && let Some(dir) = app.internal_data_path()
        {
            let path = dir.join("untamo-egui").join("state.json");
            std::env::set_var("UNTAMO_EGUI_STATE", path);
        }
    }

    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
    use eframe::wgpu;
    let wgpu_backends = {
        let base = WgpuSetupCreateNew::without_display_handle();
        let probe = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            flags: wgpu::InstanceFlags::from_build_config().with_env(),
            ..base.instance_descriptor
        });
        let adapters = tokio::runtime::Builder::new_current_thread()
            .build()
            .map(|runtime| runtime.block_on(probe.enumerate_adapters(wgpu::Backends::VULKAN)))
            .unwrap_or_default();
        if adapters
            .iter()
            .any(|adapter| adapter.limits().max_buffer_size > 0)
        {
            wgpu::Backends::VULKAN
        } else {
            // Some Android emulator/vendor Vulkan drivers report unusable
            // adapter limits (for example max_buffer_size = 0). Fall back to
            // wgpu's GLES backend rather than leaving the app unable to start.
            wgpu::Backends::GL
        }
    };
    tracing::info!(?wgpu_backends, "Untamo Android startup");
    let mut wgpu_setup = WgpuSetupCreateNew::without_display_handle();
    wgpu_setup.instance_descriptor.backends = wgpu_backends;
    wgpu_setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, surface| {
        adapters
            .iter()
            .filter(|adapter| adapter.limits().max_buffer_size > 0)
            .filter(|adapter| {
                surface.is_none_or(|surface| !surface.get_capabilities(adapter).formats.is_empty())
            })
            .max_by_key(|adapter| {
                (
                    adapter.get_info().backend == wgpu::Backend::Vulkan,
                    adapter.limits().max_buffer_size,
                )
            })
            .cloned()
            .ok_or_else(|| {
                format!(
                    "no usable wgpu adapter found ({} enumerated)",
                    adapters.len()
                )
            })
    }));
    wgpu_setup.device_descriptor = std::sync::Arc::new(|adapter| {
        let supported = adapter.limits();
        let base = if adapter.get_info().backend == wgpu::Backend::Gl {
            wgpu::Limits::downlevel_webgl2_defaults()
        } else {
            wgpu::Limits::default()
        };
        let required_limits = wgpu::Limits {
            max_texture_dimension_2d: 8192,
            ..base
        }
        .or_worse_values_from(&supported);
        wgpu::DeviceDescriptor {
            label: Some("egui wgpu device"),
            required_limits,
            ..Default::default()
        }
    });
    let wgpu_options = WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(wgpu_setup),
        ..Default::default()
    };
    let platform_app = app.clone();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Untamo"),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options,
        android_app: Some(app),
        ..Default::default()
    };
    if let Err(err) = eframe::run_native(
        "Untamo",
        options,
        Box::new(move |cc| {
            crate::platform::init_android(platform_app, cc.egui_ctx.clone());
            Ok(Box::new(UntamoApp::new(cc)))
        }),
    ) {
        tracing::error!("Android eframe run failed: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_alarm(id: &str, modified: i64, offline: bool) -> Alarm {
        let mut alarm = Alarm::new_draft(Some("dev-1"), Local::now());
        alarm.id = id.to_owned();
        alarm.modified = modified;
        alarm.offline = offline;
        alarm
    }

    #[test]
    fn merges_offline_alarms_and_edits_against_server_snapshot() {
        let original = test_alarm("a", 100, false);
        let local_edit = test_alarm("a", 200, true);
        let stale_local_edit = test_alarm("b", 50, true);
        let server_b = test_alarm("b", 100, false);
        let local_new = test_alarm("newOFFLINE", 300, true);
        let deleted_server = test_alarm("gone", 10, true);

        let result = merge_server_alarms(
            vec![
                local_edit.clone(),
                stale_local_edit,
                local_new.clone(),
                deleted_server,
            ],
            vec![original, server_b],
        );
        assert_eq!(result.alarms.len(), 3);
        let a = result.alarms.iter().find(|a| a.id == "a").unwrap();
        assert!(a.offline);
        assert_eq!(a.modified, 200);
        let b = result.alarms.iter().find(|b| b.id == "b").unwrap();
        assert!(!b.offline);
        assert_eq!(b.modified, 100);
        assert!(result.alarms.iter().any(|a| a.id == "newOFFLINE"));
        assert!(!result.alarms.iter().any(|a| a.id == "gone"));
        assert_eq!(result.offline_edits.len(), 1);
        assert_eq!(result.offline_edits[0].id, "a");
        assert_eq!(result.offline_inserts.len(), 1);
        assert_eq!(result.offline_inserts[0].id, local_new.id);
    }

    #[test]
    fn tray_toggle_shows_hidden_minimized_or_wayland_windows() {
        assert!(tray_toggle_shows_window(true, true, false));
        assert!(tray_toggle_shows_window(true, false, true));
        assert!(!tray_toggle_shows_window(true, false, false));
        assert!(tray_toggle_shows_window(false, false, false));
    }

    #[test]
    fn timezone_change_recomputes_scheduled_alarm() {
        let ctx = Context::default();
        let mut state = PersistedState {
            token: "persisted-session".to_owned(),
            current_device: Some("dev-1".to_owned()),
            devices: vec![Device {
                id: "dev-1".to_owned(),
                device_name: "Desktop".to_owned(),
                device_type: DeviceType::Desktop,
            }],
            ..Default::default()
        };
        let mut alarm = Alarm::new_draft(Some("dev-1"), Local::now());
        alarm.id = "alarm-1".to_owned();
        alarm.occurrence = AlarmCases::Daily;
        state.alarms = vec![alarm];
        let mut app = UntamoApp::new_for_test(&ctx, state);
        app.session = SessionStatus::Valid;
        let far_future = Local::now().timestamp_millis() + 30 * 24 * 60 * 60 * 1000;
        app.scheduled_alarm = Some(("alarm-1".to_owned(), far_future));
        let offset = Local::now().offset().local_minus_utc();
        app.last_utc_offset = Some(offset + 3600);
        app.tick_alarm_watcher(&ctx);
        let (id, due) = app.scheduled_alarm.clone().expect("rescheduled alarm");
        assert_eq!(id, "alarm-1");
        assert!(due < far_future);
    }

    #[test]
    fn concurrent_gui_save_merges_background_state_changes() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let state = PersistedState {
            token: "merge-token".to_owned(),
            fingerprint: format!("merge-test-{unique}"),
            ..Default::default()
        };
        let ctx = Context::default();
        let mut app = UntamoApp::new_for_test(&ctx, state);
        let _ = std::fs::remove_file(&app.state_path);
        app.save();

        let mut disk = untamo_core::load_state(&app.state_path);
        disk.alarms.push(test_alarm("remote-alarm", 10, false));
        disk.volume = 0.9;
        untamo_core::save_state(&app.state_path, &disk).unwrap();

        app.state.volume = 0.2;
        app.state.alarms.push(test_alarm("localOFFLINE", 20, true));
        app.save();

        let saved = untamo_core::load_state(&app.state_path);
        assert_eq!(saved.volume, 0.2);
        assert!(saved.alarms.iter().any(|alarm| alarm.id == "remote-alarm"));
        assert!(
            saved
                .alarms
                .iter()
                .any(|alarm| alarm.id == "localOFFLINE" && alarm.offline)
        );
        assert!(
            app.state
                .alarms
                .iter()
                .any(|alarm| alarm.id == "remote-alarm")
        );
        assert!(saved.revision > disk.revision);
        let _ = std::fs::remove_file(&app.state_path);
    }

    #[test]
    fn stale_auth_event_after_transition_is_ignored() {
        let ctx = Context::default();
        let state = PersistedState {
            token: "session-b".to_owned(),
            ..Default::default()
        };
        let mut app = UntamoApp::new_for_test(&ctx, state);
        app.session = SessionStatus::Valid;
        let stale_generation = app.auth_generation;
        app.bump_auth_generation();
        app.handle_event(
            &ctx,
            AppEvent::Updated {
                generation: stale_generation,
                result: Ok(UpdateResponse {
                    user: UserInfo {
                        email: "old@example.com".to_owned(),
                        ..Default::default()
                    },
                    alarms: vec![test_alarm("stale", 1, false)],
                    devices: vec![],
                    timers: vec![],
                }),
            },
        );
        assert!(app.state.alarms.is_empty());
        assert_ne!(app.state.user.email, "old@example.com");
        assert_eq!(app.session, SessionStatus::Valid);
    }

    #[test]
    fn logout_clears_client_tokens_and_admin_state() {
        let ctx = Context::default();
        let state = PersistedState {
            token: "session-token".to_owned(),
            ..Default::default()
        };
        let mut app = UntamoApp::new_for_test(&ctx, state);
        app.session = SessionStatus::Valid;
        app.api.set_admin_token("admin-token");
        app.admin.token = "admin-token".to_owned();
        app.logout_local(&ctx, false);
        assert!(app.api.token().is_empty());
        assert!(app.api.admin_token().is_empty());
        assert!(app.admin.token.is_empty());
        assert_eq!(app.session, SessionStatus::NotValid);
    }

    #[test]
    fn unreachable_server_keeps_cached_session_usable_offline() {
        let ctx = Context::default();
        let mut state = PersistedState {
            token: "persisted-session".to_owned(),
            current_device: Some("dev-1".to_owned()),
            devices: vec![Device {
                id: "dev-1".to_owned(),
                device_name: "Phone".to_owned(),
                device_type: DeviceType::Phone,
            }],
            ..Default::default()
        };
        let mut alarm = test_alarm("cached-alarm", 1, false);
        alarm.devices = vec!["dev-1".to_owned()];
        state.alarms = vec![alarm];
        let mut app = UntamoApp::new_for_test(&ctx, state);
        app.session = SessionStatus::Valid;
        app.route = Route::Alarms;
        let generation = app.auth_generation;
        app.handle_event(
            &ctx,
            AppEvent::SessionChecked {
                generation,
                result: Err(untamo_core::ApiError::network("offline")),
            },
        );
        assert_eq!(app.session, SessionStatus::Valid);
        assert!(app.session_offline);
        assert_eq!(app.route, Route::Alarms);
        assert_eq!(app.state.token, "persisted-session");
        assert_eq!(app.state.alarms.len(), 1);

        // A later collapsed validation failure keeps the session usable and
        // shows no repeated offline toast.
        let toasts = app.toasts.len();
        app.handle_event(
            &ctx,
            AppEvent::SessionChecked {
                generation,
                result: Err(untamo_core::ApiError::network("offline")),
            },
        );
        assert_eq!(app.session, SessionStatus::Valid);
        assert_eq!(app.route, Route::Alarms);
        assert_eq!(app.toasts.len(), toasts);
    }

    #[test]
    fn unauthorized_session_still_clears_cached_state() {
        let ctx = Context::default();
        let state = PersistedState {
            token: "expired-session".to_owned(),
            current_device: Some("dev-1".to_owned()),
            devices: vec![Device {
                id: "dev-1".to_owned(),
                device_name: "Phone".to_owned(),
                device_type: DeviceType::Phone,
            }],
            ..Default::default()
        };
        let mut app = UntamoApp::new_for_test(&ctx, state);
        app.session = SessionStatus::Valid;
        app.route = Route::Alarms;
        let generation = app.auth_generation;
        app.handle_event(
            &ctx,
            AppEvent::SessionChecked {
                generation,
                result: Err(untamo_core::ApiError::status(401, "Unauthorized")),
            },
        );
        assert_eq!(app.session, SessionStatus::NotValid);
        assert!(!app.session_offline);
        assert!(app.state.token.is_empty());
        assert_eq!(app.route, Route::Login);
    }

    #[test]
    fn offline_refresh_failure_preserves_cached_session_and_pending_changes() {
        let ctx = Context::default();
        let pending = test_alarm("pendingOFFLINE", 300, true);
        let state = PersistedState {
            token: "persisted-session".to_owned(),
            current_device: Some("dev-1".to_owned()),
            alarms: vec![pending.clone()],
            ..Default::default()
        };
        let mut app = UntamoApp::new_for_test(&ctx, state);
        app.session = SessionStatus::Valid;
        app.route = Route::Alarms;
        let generation = app.auth_generation;
        app.handle_event(
            &ctx,
            AppEvent::Refresh {
                generation,
                result: Err(untamo_core::ApiError::network("offline")),
            },
        );
        assert_eq!(app.session, SessionStatus::Valid);
        assert_eq!(app.state.token, "persisted-session");
        assert_eq!(app.state.alarms.len(), 1);
        assert!(app.state.alarms[0].offline);
        assert_eq!(app.state.alarms[0].id, pending.id);
    }

    #[test]
    fn unauthorized_refresh_clears_cached_session() {
        let ctx = Context::default();
        let state = PersistedState {
            token: "expired-session".to_owned(),
            current_device: Some("dev-1".to_owned()),
            ..Default::default()
        };
        let mut app = UntamoApp::new_for_test(&ctx, state);
        app.session = SessionStatus::Valid;
        app.route = Route::Alarms;
        let generation = app.auth_generation;
        app.handle_event(
            &ctx,
            AppEvent::Refresh {
                generation,
                result: Err(untamo_core::ApiError::status(401, "Unauthorized")),
            },
        );
        assert_eq!(app.session, SessionStatus::NotValid);
        assert!(app.state.token.is_empty());
        assert_eq!(app.route, Route::Login);
    }

    #[test]
    fn offline_alarm_save_queues_without_network() {
        let ctx = Context::default();
        let state = PersistedState {
            token: "persisted-session".to_owned(),
            current_device: Some("dev-1".to_owned()),
            ..Default::default()
        };
        let mut app = UntamoApp::new_for_test(&ctx, state);
        let mut new_alarm = test_alarm("draft", 1, false);
        new_alarm.id.clear();
        app.save_alarm_offline(new_alarm.clone(), None);
        assert_eq!(app.state.alarms.len(), 1);
        assert!(app.state.alarms[0].offline);
        assert!(app.state.alarms[0].id.ends_with("OFFLINE"));

        let mut edit_alarm = test_alarm("existing", 2, false);
        app.state.alarms.push(edit_alarm.clone());
        edit_alarm.label = "Edited offline".to_owned();
        app.save_alarm_offline(edit_alarm, Some("existing".to_owned()));
        let saved = app
            .state
            .alarms
            .iter()
            .find(|alarm| alarm.id == "existing")
            .expect("edited alarm");
        assert!(saved.offline);
        assert_eq!(saved.label, "Edited offline");
    }

    #[test]
    fn cached_session_route_uses_current_device_when_available() {
        let state = PersistedState::default();
        assert_eq!(cached_session_route(&state), Route::Welcome);
        let state = PersistedState {
            current_device: Some("dev-1".to_owned()),
            ..Default::default()
        };
        assert_eq!(cached_session_route(&state), Route::Alarms);
    }

    #[test]
    fn guest_mode_creates_local_workspace_and_restores() {
        let ctx = Context::default();
        let mut app = UntamoApp::new_for_test(&ctx, PersistedState::default());
        app.enter_guest_mode();
        assert_eq!(app.session, SessionStatus::Guest);
        assert!(app.state.guest);
        assert_eq!(app.route, Route::Alarms);
        let device_id = app.state.current_device.clone().expect("guest device");
        assert_eq!(app.state.guest_device_id, device_id);
        assert_eq!(app.state.devices.len(), 1);
        assert_eq!(app.state.devices[0].device_name, "This device");
        assert!(app.state.viewable_devices.contains(&device_id));

        let mut restored = UntamoApp::new_for_test(&ctx, app.state.clone());
        assert_eq!(restored.session, SessionStatus::NotValid);
        restored.restore_initial_session();
        assert_eq!(restored.session, SessionStatus::Guest);
        assert_eq!(restored.route, Route::Alarms);
        assert_eq!(restored.state.guest_device_id, device_id);
    }

    #[test]
    fn guest_alarm_and_timer_operations_stay_local() {
        let ctx = Context::default();
        let mut app = UntamoApp::new_for_test(&ctx, PersistedState::default());
        app.enter_guest_mode();
        let device_id = app.state.current_device.clone().unwrap();
        let mut alarm = test_alarm("draft", 1, false);
        alarm.id.clear();
        alarm.devices = vec![device_id.clone()];
        app.save_alarm_offline(alarm, None);
        assert_eq!(app.state.alarms.len(), 1);
        let saved = &app.state.alarms[0];
        assert!(saved.id.ends_with("GUEST"));
        assert!(!saved.offline);
        let alarm_id = saved.id.clone();
        let mut edited = saved.clone();
        edited.label = "Guest edited".to_owned();
        app.save_alarm_offline(edited, Some(alarm_id.clone()));
        assert_eq!(app.state.alarms.len(), 1);
        assert_eq!(app.state.alarms[0].label, "Guest edited");

        let timer = Timer::new_countdown("Guest timer", 60_000, true, 1_000);
        app.spawn_create_timer(timer);
        assert_eq!(app.state.timers.len(), 1);
        assert!(app.state.timers[0].id.ends_with("GUEST"));
        assert_eq!(app.state.timers[0].devices, vec![device_id]);
        let timer_id = app.state.timers[0].id.clone();
        app.spawn_delete_timer(timer_id);
        assert!(app.state.timers.is_empty());
    }

    #[test]
    fn guest_login_discards_local_workspace() {
        let ctx = Context::default();
        let mut app = UntamoApp::new_for_test(&ctx, PersistedState::default());
        app.enter_guest_mode();
        let device_id = app.state.current_device.clone().unwrap();
        let mut alarm = test_alarm("draft", 1, false);
        alarm.id = "guest-alarm".to_owned();
        alarm.devices = vec![device_id];
        app.state.alarms.push(alarm);
        app.state
            .timers
            .push(Timer::new_countdown("Guest timer", 60_000, false, 1_000));
        app.discard_guest_workspace_for_login();
        assert!(!app.state.guest);
        assert!(app.state.guest_device_id.is_empty());
        assert!(app.state.devices.is_empty());
        assert!(app.state.viewable_devices.is_empty());
        assert!(app.state.current_device.is_none());
        assert!(app.state.alarms.is_empty());
        assert!(app.state.timers.is_empty());
    }

    #[test]
    fn offline_persisted_alarm_rings_while_session_is_not_valid() {
        let ctx = Context::default();
        let mut state = PersistedState {
            token: "persisted-session".to_owned(),
            current_device: Some("dev-1".to_owned()),
            devices: vec![Device {
                id: "dev-1".to_owned(),
                device_name: "Desktop".to_owned(),
                device_type: DeviceType::Desktop,
            }],
            ..Default::default()
        };
        let mut alarm = Alarm::new_draft(Some("dev-1"), Local::now());
        alarm.id = "offline-alarm".to_owned();
        state.alarms = vec![alarm];
        let mut app = UntamoApp::new_for_test(&ctx, state);
        app.session = SessionStatus::NotValid;
        app.scheduled_alarm = Some((
            "offline-alarm".to_owned(),
            Local::now().timestamp_millis() - 100,
        ));
        app.tick_alarm_watcher(&ctx);
        assert_eq!(app.ringing_alarm.as_deref(), Some("offline-alarm"));
    }

    #[test]
    fn parse_ring_alarm_supports_split_and_equals_flags() {
        assert_eq!(
            parse_ring_alarm(["--ring".to_owned(), "alarm-1".to_owned()]),
            Some("alarm-1".to_owned())
        );
        assert_eq!(
            parse_ring_alarm(["--ring=alarm-2".to_owned()]),
            Some("alarm-2".to_owned())
        );
        assert_eq!(parse_ring_alarm(["--ring".to_owned()]), None);
        assert_eq!(parse_ring_alarm(["--background".to_owned()]), None);
    }

    #[test]
    fn notification_route_names_are_allowlisted() {
        assert_eq!(notification_route_from_name("timers"), Some(Route::Timers));
        assert_eq!(
            notification_route_from_name(" Stopwatch "),
            Some(Route::Stopwatch)
        );
        assert_eq!(notification_route_from_name("alarms"), Some(Route::Alarms));
        assert_eq!(notification_route_from_name("settings"), None);
        assert_eq!(notification_route_from_name(""), None);
    }

    #[test]
    fn pending_notification_route_navigates_after_session_is_valid() {
        let ctx = Context::default();
        let state = PersistedState {
            token: "persisted-session".to_owned(),
            current_device: Some("dev-1".to_owned()),
            devices: vec![Device {
                id: "dev-1".to_owned(),
                device_name: "Desktop".to_owned(),
                device_type: DeviceType::Desktop,
            }],
            ..Default::default()
        };
        let mut app = UntamoApp::new_for_test(&ctx, state);
        app.pending_notification_route = Some(Route::Timers);
        app.session = SessionStatus::Validating;
        app.handle_notification_route();
        assert_eq!(app.pending_notification_route, Some(Route::Timers));
        app.session = SessionStatus::Valid;
        app.handle_notification_route();
        assert_eq!(app.route, Route::Timers);
        assert_eq!(app.pending_notification_route, None);
    }

    #[test]
    fn launch_ring_alarm_opens_play_alarm_on_first_tick() {
        let ctx = Context::default();
        let mut state = PersistedState {
            token: "persisted-session".to_owned(),
            current_device: Some("dev-1".to_owned()),
            devices: vec![Device {
                id: "dev-1".to_owned(),
                device_name: "Desktop".to_owned(),
                device_type: DeviceType::Desktop,
            }],
            ..Default::default()
        };
        let mut alarm = Alarm::new_draft(Some("dev-1"), Local::now());
        alarm.id = "ring-alarm".to_owned();
        state.alarms = vec![alarm];
        let mut app = UntamoApp::new_for_test(&ctx, state);
        app.launch_ring_alarm = Some("ring-alarm".to_owned());
        app.handle_launch_ring_alarm(&ctx);
        assert_eq!(app.route, Route::PlayAlarm);
        assert_eq!(app.ringing_alarm.as_deref(), Some("ring-alarm"));
        assert!(app.launch_ring_alarm.is_none());
    }

    #[test]
    fn launch_ring_alarm_ignores_inactive_alarm() {
        let ctx = Context::default();
        let mut state = PersistedState {
            token: "persisted-session".to_owned(),
            current_device: Some("dev-1".to_owned()),
            devices: vec![Device {
                id: "dev-1".to_owned(),
                device_name: "Desktop".to_owned(),
                device_type: DeviceType::Desktop,
            }],
            ..Default::default()
        };
        let mut alarm = Alarm::new_draft(Some("dev-1"), Local::now());
        alarm.id = "inactive-alarm".to_owned();
        alarm.active = false;
        state.alarms = vec![alarm];
        let mut app = UntamoApp::new_for_test(&ctx, state);
        app.launch_ring_alarm = Some("inactive-alarm".to_owned());
        app.handle_launch_ring_alarm(&ctx);
        assert_eq!(app.ringing_alarm, None);
        assert_ne!(app.route, Route::PlayAlarm);
        assert!(app.launch_ring_alarm.is_none());
    }
}
