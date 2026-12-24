use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use chrono::{Local, TimeZone};
use gloo_timers::callback::{Interval, Timeout};
use js_sys::{ArrayBuffer, Uint8Array};
use leptos::prelude::*;
use serde::{Deserialize, Serialize};
use untamo_core::domain::alarm_time::{ALARM_CATCH_UP_MS, next_alarm_due_ms, time_for_next_alarm};
use untamo_core::domain::sync::{apply_alarm_response, apply_server_alarm, merge_server_alarms};
use untamo_core::models::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{BinaryType, HtmlAudioElement, MessageEvent, WebSocket, window};

use crate::api::{
    ApiError, CBOR_WS_SUBPROTOCOL, WebClient, check_password_strength, websocket_url,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Login,
    Register,
    Activate,
    ResetPassword,
    Welcome,
    Alarms,
    Stopwatch,
    Timers,
    Admin,
    Owner,
    PlayAlarm,
    Clueless,
}

impl Route {
    pub fn path(self) -> &'static str {
        match self {
            Self::Login => "/login",
            Self::Register => "/register",
            Self::Activate => "/activate",
            Self::ResetPassword => "/reset-password",
            Self::Welcome => "/welcome",
            Self::Alarms => "/alarms",
            Self::Stopwatch => "/stopwatch",
            Self::Timers => "/timers",
            Self::Admin => "/admin",
            Self::Owner => "/owner",
            Self::PlayAlarm => "/play-alarm",
            Self::Clueless => "/clueless",
        }
    }

    pub fn from_path(path: &str) -> Self {
        match path.trim_matches('/') {
            "" | "login" => Self::Login,
            "register" => Self::Register,
            "activate" => Self::Activate,
            "reset-password" => Self::ResetPassword,
            "welcome" => Self::Welcome,
            "alarms" => Self::Alarms,
            "stopwatch" => Self::Stopwatch,
            "timers" => Self::Timers,
            "admin" => Self::Admin,
            "owner" => Self::Owner,
            "play-alarm" => Self::PlayAlarm,
            "clueless" => Self::Clueless,
            _ => Self::Login,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Modal {
    AddDevice,
    EditDevice(Device),
    DeleteDevice(Device),
    DeviceMenu,
    AddAlarm,
    EditAlarm,
    DeleteAlarm(String),
    Settings,
    AlarmColors,
    SaveColorScheme,
    ClearSettings,
    About,
    ServerLocation,
    Profile,
    AdminLogin,
    UserMenu,
    AdminConfirm(AdminAction, AdminUser),
    ForgotPassword,
    ResendActivation,
    QrLogin,
    QrPairing,
    Task,
    AdminPop,
    ChangeAlarmColors,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdminAction {
    Activity,
    Admin,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
    Warning,
    Info,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub description: String,
}

#[derive(Clone, Debug)]
pub struct AlarmEditor {
    pub id: Option<String>,
    pub occurrence: AlarmCases,
    pub time: [u8; 2],
    pub date: [u16; 3],
    pub label: String,
    pub devices: Vec<String>,
    pub weekdays: u8,
    pub snooze: Vec<i64>,
    pub tune: String,
    pub active: bool,
    pub modified: i64,
    pub fingerprint: String,
    pub close_task: bool,
    pub offline: bool,
}

impl AlarmEditor {
    pub fn from_alarm(alarm: &Alarm) -> Self {
        Self {
            id: (!alarm.id.is_empty()).then(|| alarm.id.clone()),
            occurrence: alarm.occurrence,
            time: alarm.time,
            date: alarm.date,
            label: alarm.label.clone(),
            devices: alarm.devices.clone(),
            weekdays: alarm.weekdays,
            snooze: alarm.snooze.clone(),
            tune: alarm.tune.clone(),
            active: alarm.active,
            modified: alarm.modified,
            fingerprint: alarm.fingerprint.clone(),
            close_task: alarm.close_task,
            offline: alarm.offline,
        }
    }

    pub fn to_alarm(&self) -> Alarm {
        let mut alarm = Alarm {
            id: self.id.clone().unwrap_or_default(),
            occurrence: self.occurrence,
            time: self.time,
            weekdays: self.weekdays,
            date: self.date,
            label: self.label.trim().to_owned(),
            devices: self.devices.clone(),
            snooze: self.snooze.clone(),
            tune: self.tune.clone(),
            active: self.active,
            modified: self.modified,
            fingerprint: self.fingerprint.clone(),
            close_task: self.close_task,
            offline: self.offline,
        };
        alarm.normalize_for_save();
        alarm
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WebState {
    pub alarms: Vec<Alarm>,
    pub devices: Vec<Device>,
    pub timers: Vec<Timer>,
    pub viewable_devices: Vec<String>,
    pub current_device: Option<String>,
    pub ws_token: String,
    pub token: String,
    pub signed_in: i64,
    pub user: UserInfo,
    pub expire: i64,
    pub token_time: i64,
    pub ws_pair: String,
    pub fingerprint: String,
    pub nav_bar_top: bool,
    pub mt: i64,
    pub mb: i64,
    pub height: i64,
    pub card_colors: CardColors,
    pub clock24: bool,
    pub close_task: CloseTask,
    pub snooze_press: i64,
    pub is_light: bool,
    pub volume: f64,
    pub notification_type: NotificationType,
    pub color_mode: ColorMode,
    pub web_colors: UserColors,
    pub address: String,
    pub ws_address: String,
    pub ws_action: String,
    pub ws_register: String,
}

impl Default for WebState {
    fn default() -> Self {
        let address = default_address();
        let ws_address = websocket_base(&address);
        Self {
            alarms: Vec::new(),
            devices: Vec::new(),
            timers: Vec::new(),
            viewable_devices: Vec::new(),
            current_device: None,
            ws_token: String::new(),
            token: String::new(),
            signed_in: -1,
            user: UserInfo::default(),
            expire: -1,
            token_time: -1,
            ws_pair: String::new(),
            fingerprint: generate_fingerprint(),
            nav_bar_top: true,
            mt: 56,
            mb: 0,
            height: 56,
            card_colors: default_card_light(),
            clock24: true,
            close_task: CloseTask::Obey,
            snooze_press: 200,
            is_light: true,
            volume: 0.9,
            notification_type: NotificationType::Desktop,
            color_mode: ColorMode::Light,
            web_colors: default_web_colors(),
            address: address.clone(),
            ws_address: ws_address.clone(),
            ws_action: format!("{ws_address}/action"),
            ws_register: format!("{ws_address}/register-check"),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct StoredEnvelope {
    #[serde(default)]
    state: WebState,
    #[serde(default)]
    version: u32,
}

#[derive(Clone, Debug, Default)]
pub struct StopwatchState {
    pub running: bool,
    pub started_at_ms: Option<i64>,
    pub elapsed_ms: u64,
    pub laps: Vec<u64>,
    pub title: String,
}

impl StopwatchState {
    pub fn elapsed_ms(&self, now: i64) -> u64 {
        self.elapsed_ms
            + self
                .started_at_ms
                .map(|started| (now - started).max(0) as u64)
                .unwrap_or(0)
    }

    pub fn start(&mut self, now: i64) {
        if !self.running {
            self.running = true;
            self.started_at_ms = Some(now);
        }
    }

    pub fn stop(&mut self, now: i64) {
        if self.running {
            self.elapsed_ms = self.elapsed_ms(now);
            self.running = false;
            self.started_at_ms = None;
        }
    }

    pub fn lap(&mut self, now: i64) {
        let elapsed = self.elapsed_ms(now);
        if elapsed > 0 {
            self.laps.push(elapsed);
        }
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.started_at_ms = None;
        self.elapsed_ms = 0;
        self.laps.clear();
        self.title.clear();
    }

    pub fn load(&mut self, timer: &Timer) {
        self.running = false;
        self.started_at_ms = None;
        self.elapsed_ms = timer.laps.last().copied().unwrap_or(0);
        self.laps = timer.laps.clone();
        self.title = timer.title.clone();
    }
}

#[derive(Clone, Debug)]
pub struct TimerEditorState {
    pub title: String,
    pub hours: u64,
    pub minutes: u64,
    pub seconds: u64,
    pub devices: Vec<String>,
    pub devices_initialized: bool,
}

impl Default for TimerEditorState {
    fn default() -> Self {
        Self {
            title: String::new(),
            hours: 0,
            minutes: 5,
            seconds: 0,
            devices: Vec::new(),
            devices_initialized: false,
        }
    }
}

impl TimerEditorState {
    pub fn duration_ms(&self) -> u64 {
        (self.hours.saturating_mul(3600) + self.minutes.saturating_mul(60) + self.seconds)
            .saturating_mul(1000)
    }

    pub fn init_devices(&mut self, current_device: Option<&str>) {
        if !self.devices_initialized
            && let Some(id) = current_device
        {
            self.devices_initialized = true;
            self.devices.push(id.to_owned());
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum WebPushState {
    #[default]
    Unknown,
    Unsupported,
    Unavailable,
    Off,
    Enabling,
    On,
    Error(String),
}

#[derive(Clone, Debug)]
pub struct AppData {
    pub state: WebState,
    pub stopwatch: StopwatchState,
    pub timer_editor: TimerEditorState,
    pub session_status: SessionStatus,
    pub toasts: Vec<Toast>,
    pub editor: AlarmEditor,
    pub admin_token: String,
    pub admin_expire: i64,
    pub admin_users: Vec<AdminUser>,
    pub owner_config: Option<OwnerConfig>,
    pub audio_tracks: Vec<String>,
    pub ringing_alarm: Option<Alarm>,
    pub finished_timers: Vec<Timer>,
    pub now: i64,
    pub toast_seq: u64,
    pub web_push_state: WebPushState,
}

#[derive(Clone, Copy)]
pub struct Store {
    pub data: RwSignal<AppData>,
    pub fast_now: RwSignal<i64>,
    pub route: RwSignal<Route>,
    pub modal: RwSignal<Option<Modal>>,
    pub alarm_pop_open: RwSignal<bool>,
}

fn now_ms() -> i64 {
    js_sys::Date::now() as i64
}

fn download_bytes(filename: &str, content_type: &str, bytes: &[u8]) {
    let Some(window) = window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    let parts = js_sys::Array::new();
    let data = Uint8Array::from(bytes);
    parts.push(&JsValue::from(data));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(content_type);
    let Ok(blob) = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options) else {
        return;
    };
    let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else {
        return;
    };
    if let Ok(element) = document.create_element("a")
        && let Ok(anchor) = element.dyn_into::<web_sys::HtmlAnchorElement>()
    {
        anchor.set_href(&url);
        anchor.set_download(filename);
        if let Some(body) = document.body() {
            let _ = body.append_child(&anchor);
        }
        anchor.click();
        anchor.remove();
    }
    let _ = web_sys::Url::revoke_object_url(&url);
}

enum SaveTarget {
    Picker(JsValue),
    Fallback,
}

async fn open_save_target(
    filename: &str,
    content_type: &str,
) -> Result<Option<SaveTarget>, String> {
    let picker = js_sys::Function::new_with_args(
        "filename, mime",
        r#"return (async () => {
            if (typeof window.showSaveFilePicker !== 'function') return 'fallback';
            try {
                const dot = filename.lastIndexOf('.');
                const ext = dot >= 0 ? filename.slice(dot) : '';
                const options = { suggestedName: filename };
                if (ext) {
                    options.types = [{ description: 'Export', accept: { [mime]: [ext] } }];
                }
                return await window.showSaveFilePicker(options);
            } catch (err) {
                if (err && err.name === 'AbortError') return 'cancelled';
                return 'fallback';
            }
        })()"#,
    );
    let value = picker
        .call2(
            &JsValue::UNDEFINED,
            &JsValue::from_str(filename),
            &JsValue::from_str(content_type),
        )
        .map_err(|err| crate::api::js_error(&err))?;
    let promise: js_sys::Promise = value
        .dyn_into()
        .map_err(|_| "Save dialog did not return a promise".to_owned())?;
    let result = JsFuture::from(promise)
        .await
        .map_err(|err| crate::api::js_error(&err))?;
    if let Some(text) = result.as_string() {
        match text.as_str() {
            "cancelled" => return Ok(None),
            "fallback" => return Ok(Some(SaveTarget::Fallback)),
            _ => {}
        }
    }
    Ok(Some(SaveTarget::Picker(result)))
}

async fn write_save_target(
    target: SaveTarget,
    filename: &str,
    content_type: &str,
    bytes: &[u8],
) -> Result<(), String> {
    match target {
        SaveTarget::Fallback => {
            download_bytes(filename, content_type, bytes);
            Ok(())
        }
        SaveTarget::Picker(handle) => {
            let writer = js_sys::Function::new_with_args(
                "handle, bytes, mime",
                r#"return (async () => {
                    const writable = await handle.createWritable();
                    await writable.write(new Blob([bytes], { type: mime }));
                    await writable.close();
                })()"#,
            );
            let data = Uint8Array::from(bytes);
            let value = writer
                .call3(
                    &JsValue::UNDEFINED,
                    &handle,
                    &JsValue::from(data),
                    &JsValue::from_str(content_type),
                )
                .map_err(|err| crate::api::js_error(&err))?;
            let promise: js_sys::Promise = value
                .dyn_into()
                .map_err(|_| "Save writer did not return a promise".to_owned())?;
            JsFuture::from(promise)
                .await
                .map_err(|err| crate::api::js_error(&err))?;
            Ok(())
        }
    }
}

fn random_alnum(len: usize) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    (0..len)
        .map(|_| {
            let idx = (js_sys::Math::random() * CHARS.len() as f64) as usize % CHARS.len();
            CHARS[idx] as char
        })
        .collect()
}

fn generate_fingerprint() -> String {
    format!("{}{}", random_alnum(24), now_ms())
}

fn websocket_base(server: &str) -> String {
    let server = server.trim().trim_end_matches('/');
    if let Some(rest) = server.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = server.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        server.to_owned()
    }
}

fn default_address() -> String {
    if let Some(document) = window().and_then(|w| w.document()) {
        if let Ok(Some(meta)) = document.query_selector("meta[property~=server]")
            && let Some(value) = meta.get_attribute("address")
            && !value.is_empty()
        {
            return value.trim_end_matches('/').to_owned();
        }
        if let Ok(location) = window().unwrap().location().origin()
            && location.starts_with("http")
            && !location.contains(":5173")
        {
            return location.trim_end_matches('/').to_owned();
        }
    }
    "http://localhost:3001".to_owned()
}

fn default_editor(state: &WebState) -> AlarmEditor {
    let draft = Alarm::new_draft(state.current_device.as_deref(), Local::now());
    AlarmEditor::from_alarm(&draft)
}

fn storage() -> Option<web_sys::Storage> {
    window()?.local_storage().ok().flatten()
}

fn load_state() -> WebState {
    let Some(storage) = storage() else {
        return WebState::default();
    };
    let mut state = storage
        .get_item("store")
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<StoredEnvelope>(&raw).ok())
        .map(|envelope| envelope.state)
        .unwrap_or_default();
    if let Ok(Some(theme)) = storage.get_item("ui-theme")
        && let Some(mode) = match theme.as_str() {
            "light" => Some(ColorMode::Light),
            "dark" => Some(ColorMode::Dark),
            "system" => Some(ColorMode::System),
            _ => None,
        }
    {
        state.color_mode = mode;
    }
    state.is_light = resolve_light(&state.color_mode);
    state
}

fn resolve_light(mode: &ColorMode) -> bool {
    match mode {
        ColorMode::Light => true,
        ColorMode::Dark => false,
        ColorMode::System => window()
            .and_then(|w| w.match_media("(prefers-color-scheme: dark)").ok())
            .flatten()
            .map(|mq| !mq.matches())
            .unwrap_or(true),
    }
}

fn apply_theme(state: &WebState) {
    let Some(document) = window().and_then(|w| w.document()) else {
        return;
    };
    let dark = !resolve_light(&state.color_mode);
    if let Some(root) = document.document_element() {
        let _ = root.class_list().toggle_with_force("dark", dark);
        let _ = root.set_attribute("data-theme", if dark { "dark" } else { "light" });
        if let Ok(root) = root.dyn_into::<web_sys::HtmlElement>() {
            let _ = root
                .style()
                .set_property("background-color", &state.card_colors.background);
            let _ = root
                .style()
                .set_property("--root-bg", &state.card_colors.background);
        }
    }
    if let Some(body) = document.body() {
        let _ = body.class_list().toggle_with_force("dark", dark);
        let _ = body
            .style()
            .set_property("background-color", &state.card_colors.background);
    }
}

fn persist(store: Store) {
    let state = store.data.with_untracked(|data| data.state.clone());
    if let Some(storage) = storage() {
        let envelope = StoredEnvelope {
            state: state.clone(),
            version: 0,
        };
        if let Ok(raw) = serde_json::to_string(&envelope) {
            let _ = storage.set_item("store", &raw);
        }
        let theme = match state.color_mode {
            ColorMode::Light => "light",
            ColorMode::Dark => "dark",
            ColorMode::System => "system",
        };
        let _ = storage.set_item("ui-theme", theme);
    }
    apply_theme(&state);
}

fn merge_web_colors(colors: UserColors) -> UserColors {
    let mut merged = default_web_colors();
    for (key, value) in colors {
        merged.insert(key, value);
    }
    merged
}

thread_local! {
    static ACTION_SOCKET: RefCell<Option<WebSocket>> = const { RefCell::new(None) };
    static ACTION_SOCKET_GENERATION: Cell<u64> = const { Cell::new(0) };
    static AUDIO: RefCell<Option<HtmlAudioElement>> = const { RefCell::new(None) };
    static REFRESHING: RefCell<bool> = const { RefCell::new(false) };
    static ACTION_JSON_FALLBACK: RefCell<bool> = const { RefCell::new(false) };
    static BACKGROUND_REFRESHING: Cell<bool> = const { Cell::new(false) };
    static LAST_BACKGROUND_REFRESH_MS: Cell<i64> = const { Cell::new(0) };
    static LAST_SESSION_RETRY_MS: Cell<i64> = const { Cell::new(0) };
    static LAST_REFRESH_ATTEMPT_MS: Cell<i64> = const { Cell::new(0) };
    static LAST_RUNG_DUE: RefCell<HashMap<String, i64>> = RefCell::new(HashMap::new());
}

fn was_rung(alarm_id: &str, due_ms: i64) -> bool {
    LAST_RUNG_DUE.with(|last| last.borrow().get(alarm_id) == Some(&due_ms))
}

fn mark_rung(alarm_id: &str, due_ms: i64) {
    LAST_RUNG_DUE.with(|last| {
        last.borrow_mut().insert(alarm_id.to_owned(), due_ms);
    });
}

fn clear_rung_history() {
    LAST_RUNG_DUE.with(|last| last.borrow_mut().clear());
}

fn clear_session_fields(data: &mut AppData) {
    data.state.user = UserInfo::default();
    data.state.token.clear();
    data.state.ws_token.clear();
    data.state.ws_pair.clear();
    data.state.signed_in = -1;
    data.state.expire = -1;
    data.state.token_time = -1;
    data.state.alarms.clear();
    data.state.devices.clear();
    data.state.timers.clear();
    data.stopwatch.reset();
    data.timer_editor = TimerEditorState::default();
    data.state.viewable_devices.clear();
    data.state.current_device = None;
    data.session_status = SessionStatus::NotValid;
    data.admin_token.clear();
    data.admin_expire = 0;
    data.admin_users.clear();
    data.owner_config = None;
    data.audio_tracks.clear();
    data.ringing_alarm = None;
    data.finished_timers.clear();
    data.state.web_colors = default_web_colors();
    data.web_push_state = WebPushState::Unknown;
}

fn validate_server_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Server address is empty".to_owned());
    }
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err("Server address must start with http:// or https://".to_owned());
    }
    if trimmed.chars().any(|character| {
        character.is_whitespace()
            || character.is_control()
            || matches!(character, '"' | '\'' | '\\')
    }) {
        return Err("Server address contains invalid characters".to_owned());
    }
    let Some((_, rest)) = trimmed.split_once("://") else {
        return Err("Invalid server address".to_owned());
    };
    let host = rest.split('/').next().unwrap_or_default();
    if host.is_empty() || host.starts_with(':') {
        return Err("Server address has no host".to_owned());
    }
    Ok(trimmed.to_owned())
}

fn route_requires_session(route: Route) -> bool {
    matches!(
        route,
        Route::Welcome
            | Route::Alarms
            | Route::Stopwatch
            | Route::Timers
            | Route::Admin
            | Route::Owner
            | Route::PlayAlarm
    )
}

fn service_worker_container() -> Option<web_sys::ServiceWorkerContainer> {
    let win = web_sys::window()?;
    let navigator = win.navigator();
    if !js_sys::Reflect::has(&navigator, &JsValue::from_str("serviceWorker")).unwrap_or(false) {
        return None;
    }
    Some(web_sys::Navigator::service_worker(&navigator))
}

fn web_push_supported() -> bool {
    let Some(win) = web_sys::window() else {
        return false;
    };
    js_sys::Reflect::has(&win, &JsValue::from_str("PushManager")).unwrap_or(false)
        && service_worker_container().is_some()
}

fn post_worker_message(message: &JsValue) {
    let Some(container) = service_worker_container() else {
        return;
    };
    let Ok(ready) = container.ready() else {
        return;
    };
    let message = message.clone();
    spawn_local(async move {
        let Ok(value) = JsFuture::from(ready).await else {
            return;
        };
        let Ok(registration) = value.dyn_into::<web_sys::ServiceWorkerRegistration>() else {
            return;
        };
        if let Some(worker) = registration
            .active()
            .or_else(|| registration.waiting())
            .or_else(|| registration.installing())
        {
            let _ = worker.post_message(&message);
        }
    });
}

fn worker_message(kind: &str, address: Option<&str>, token: Option<&str>) {
    let message = js_sys::Object::new();
    let _ = js_sys::Reflect::set(
        &message,
        &JsValue::from_str("type"),
        &JsValue::from_str(kind),
    );
    if let Some(address) = address {
        let _ = js_sys::Reflect::set(
            &message,
            &JsValue::from_str("address"),
            &JsValue::from_str(address),
        );
    }
    if let Some(token) = token {
        let _ = js_sys::Reflect::set(
            &message,
            &JsValue::from_str("token"),
            &JsValue::from_str(token),
        );
    }
    post_worker_message(&message.into());
}

fn secure_notifications(address: &str) -> bool {
    address.trim().starts_with("https://")
}

fn spawn_browser_notification(title: String, description: String) {
    use wasm_bindgen::JsValue;
    use web_sys::{Notification, NotificationOptions, NotificationPermission};

    let options = NotificationOptions::new();
    options.set_body(&description);
    options.set_icon("/logo.svg");
    match Notification::permission() {
        NotificationPermission::Granted => {
            let _ = Notification::new_with_options(&title, &options);
        }
        NotificationPermission::Denied => {}
        NotificationPermission::Default => {
            if let Ok(promise) = Notification::request_permission() {
                spawn_local(async move {
                    let granted = wasm_bindgen_futures::JsFuture::from(promise)
                        .await
                        .ok()
                        .and_then(|value| value.as_string())
                        .is_some_and(|value| value == "granted");
                    if granted {
                        let _ = Notification::new_with_options(&title, &options);
                    }
                });
            }
        }
        _ => {}
    }
    let _ = JsValue::NULL;
}

fn audio_cache_key(name: &str) -> String {
    format!("untamo-audio:{name}")
}

const AUDIO_DB_OPEN: &str = "const db = await new Promise((resolve, reject) => { const req = indexedDB.open('untamo-audio', 1); req.onupgradeneeded = () => { const db = req.result; if (!db.objectStoreNames.contains('tracks')) db.createObjectStore('tracks'); }; req.onsuccess = () => resolve(req.result); req.onerror = () => reject(req.error); });";

async fn audio_db_get(name: &str) -> Result<JsValue, JsValue> {
    let function = js_sys::Function::new_with_args(
        "name",
        &format!(
            "return (async () => {{ {AUDIO_DB_OPEN} const result = await new Promise((resolve, reject) => {{ const tx = db.transaction('tracks', 'readonly'); const req = tx.objectStore('tracks').get(name); req.onsuccess = () => resolve(req.result ? new Uint8Array(req.result) : null); req.onerror = () => reject(req.error); }}); db.close(); return result; }})()"
        ),
    );
    let promise: js_sys::Promise = function
        .call1(&JsValue::UNDEFINED, &JsValue::from_str(name))?
        .dyn_into()?;
    JsFuture::from(promise).await
}

async fn audio_db_put(name: &str, bytes: &[u8]) -> Result<(), JsValue> {
    let function = js_sys::Function::new_with_args(
        "name, bytes",
        &format!(
            "return (async () => {{ {AUDIO_DB_OPEN} await new Promise((resolve, reject) => {{ const tx = db.transaction('tracks', 'readwrite'); const req = tx.objectStore('tracks').put(bytes, name); req.onsuccess = () => resolve(); req.onerror = () => reject(req.error); }}); db.close(); }})()"
        ),
    );
    let array = Uint8Array::from(bytes);
    let promise: js_sys::Promise = function
        .call2(&JsValue::UNDEFINED, &JsValue::from_str(name), &array.into())?
        .dyn_into()?;
    JsFuture::from(promise).await?;
    Ok(())
}

async fn audio_db_clear() -> Result<(), JsValue> {
    let function = js_sys::Function::new_with_args(
        "",
        "return (async () => { for (let i = localStorage.length - 1; i >= 0; i--) { const key = localStorage.key(i); if (key && key.startsWith('untamo-audio:')) localStorage.removeItem(key); } await new Promise((resolve) => { const req = indexedDB.deleteDatabase('untamo-audio'); req.onsuccess = req.onerror = req.onblocked = () => resolve(); }); })()",
    );
    let promise: js_sys::Promise = function.call0(&JsValue::UNDEFINED)?.dyn_into()?;
    JsFuture::from(promise).await?;
    Ok(())
}

async fn cached_audio_bytes(name: &str) -> Option<Vec<u8>> {
    if let Ok(value) = audio_db_get(name).await
        && !value.is_null()
        && !value.is_undefined()
        && let Ok(array) = value.dyn_into::<Uint8Array>()
    {
        return Some(array.to_vec());
    }
    use base64::Engine as _;
    let storage = storage()?;
    let raw = storage.get_item(&audio_cache_key(name)).ok().flatten()?;
    base64::engine::general_purpose::STANDARD.decode(raw).ok()
}

async fn cache_audio_bytes(name: &str, bytes: &[u8]) {
    if audio_db_put(name, bytes).await.is_ok() {
        return;
    }
    use base64::Engine as _;
    if let Some(storage) = storage() {
        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
        let _ = storage.set_item(&audio_cache_key(name), &encoded);
    }
}

async fn load_audio_bytes(client: &WebClient, name: &str) -> Vec<u8> {
    if let Some(bytes) = cached_audio_bytes(name).await {
        return bytes;
    }
    match client.audio_file_wav(name).await {
        Ok(bytes) => {
            cache_audio_bytes(name, &bytes).await;
            bytes
        }
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod wasm_tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn local_storage_state_roundtrips_on_wasm() {
        let mut state = WebState::default();
        state.token = "wasm-token".to_owned();
        state.address = "https://example.test".to_owned();
        let envelope = StoredEnvelope { state, version: 0 };
        storage()
            .expect("localStorage")
            .set_item("store", &serde_json::to_string(&envelope).unwrap())
            .unwrap();
        storage()
            .expect("localStorage")
            .set_item("ui-theme", "dark")
            .unwrap();
        let loaded = load_state();
        assert_eq!(loaded.token, "wasm-token");
        assert_eq!(loaded.address, "https://example.test");
        assert_eq!(loaded.color_mode, ColorMode::Dark);
        let storage = storage().expect("localStorage");
        let _ = storage.remove_item("store");
        let _ = storage.remove_item("ui-theme");
    }

    #[wasm_bindgen_test]
    fn due_window_recovers_late_recurring_alarm_once() {
        let target = Local
            .with_ymd_and_hms(2026, 7, 15, 12, 0, 0)
            .single()
            .expect("local test time");
        let target_ms = target.timestamp_millis();
        let mut alarm = Alarm {
            id: "daily".to_owned(),
            occurrence: AlarmCases::Daily,
            time: [12, 0],
            active: true,
            ..Default::default()
        };
        let late = target_ms + 30_000;
        assert_eq!(next_due_ms(&alarm, late), Some(target_ms));
        assert!(!was_rung(&alarm.id, target_ms));
        mark_rung(&alarm.id, target_ms);
        assert!(was_rung(&alarm.id, target_ms));

        alarm.modified = target_ms + 10_000;
        assert_eq!(next_due_ms(&alarm, late), None);
        clear_rung_history();
        assert!(!was_rung(&alarm.id, target_ms));
    }

    #[wasm_bindgen_test]
    fn validates_server_urls_and_guards_authenticated_routes() {
        assert_eq!(
            validate_server_url(" https://untamo.example/ ").unwrap(),
            "https://untamo.example"
        );
        assert!(validate_server_url("").is_err());
        assert!(validate_server_url("ftp://untamo.example").is_err());
        assert!(validate_server_url("https://untamo.example/\"bad").is_err());
        assert!(validate_server_url("http://").is_err());
        assert!(route_requires_session(Route::Alarms));
        assert!(route_requires_session(Route::PlayAlarm));
        assert!(!route_requires_session(Route::Login));
        assert!(!route_requires_session(Route::Register));
    }

    #[wasm_bindgen_test]
    async fn audio_cache_roundtrips_in_indexeddb() {
        let _ = audio_db_clear().await;
        assert!(cached_audio_bytes("wasm-test-tune").await.is_none());
        cache_audio_bytes("wasm-test-tune", b"tune-bytes").await;
        assert_eq!(
            cached_audio_bytes("wasm-test-tune").await,
            Some(b"tune-bytes".to_vec())
        );
        audio_db_clear().await.expect("clear audio cache");
        assert!(cached_audio_bytes("wasm-test-tune").await.is_none());
    }
}

fn next_due_ms(alarm: &Alarm, now: i64) -> Option<i64> {
    let now = Local.timestamp_millis_opt(now).single()?;
    next_alarm_due_ms(alarm, now, ALARM_CATCH_UP_MS)
}

impl Store {
    pub fn new() -> Self {
        let state = load_state();
        apply_theme(&state);
        let route = window()
            .and_then(|w| w.location().pathname().ok())
            .map(|path| Route::from_path(&path))
            .unwrap_or(Route::Login);
        let session_status = if state.token.is_empty() {
            SessionStatus::NotValid
        } else {
            SessionStatus::Validating
        };
        let editor = default_editor(&state);
        let mut timer_editor = TimerEditorState::default();
        timer_editor.init_devices(state.current_device.as_deref());
        let data = RwSignal::new(AppData {
            state,
            stopwatch: StopwatchState::default(),
            timer_editor,
            session_status,
            toasts: Vec::new(),
            editor,
            admin_token: String::new(),
            admin_expire: 0,
            admin_users: Vec::new(),
            owner_config: None,
            audio_tracks: Vec::new(),
            ringing_alarm: None,
            finished_timers: Vec::new(),
            now: now_ms(),
            toast_seq: 0,
            web_push_state: WebPushState::Unknown,
        });
        let store = Self {
            data,
            fast_now: RwSignal::new(now_ms()),
            route: RwSignal::new(route),
            modal: RwSignal::new(None),
            alarm_pop_open: RwSignal::new(false),
        };
        store.start();
        store
    }

    pub fn client(&self) -> WebClient {
        let (base, token, admin_token) = self.data.with_untracked(|data| {
            (
                data.state.address.clone(),
                data.state.token.clone(),
                data.admin_token.clone(),
            )
        });
        WebClient {
            base,
            token,
            admin_token,
        }
    }

    fn start(&self) {
        let store = *self;
        spawn_local(async move {
            store.boot_async().await;
        });
        let tick_store = *self;
        Interval::new(1000, move || {
            tick_store.tick();
        })
        .forget();
        let fast_store = *self;
        Interval::new(33, move || {
            fast_store.fast_tick();
        })
        .forget();
        let resize_store = *self;
        if let Some(window) = window() {
            let callback = Closure::<dyn FnMut()>::new(move || {
                resize_store.data.update(|data| data.now = now_ms());
            });
            let _ = window
                .add_event_listener_with_callback("resize", callback.as_ref().unchecked_ref());
            callback.forget();
            if let Some(container) = service_worker_container() {
                let listener_store = *self;
                let listener = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(
                    move |event: web_sys::MessageEvent| {
                        let data = event.data();
                        let kind = js_sys::Reflect::get(&data, &JsValue::from_str("type"))
                            .ok()
                            .and_then(|value| value.as_string());
                        if kind.as_deref() == Some("untamo-push-sync") {
                            listener_store.background_refresh_force();
                        } else if kind.as_deref() == Some("untamo-push-subscription-change") {
                            listener_store.check_web_push_status();
                        }
                    },
                );
                let _ = container
                    .add_event_listener_with_callback("message", listener.as_ref().unchecked_ref());
                listener.forget();
                let controller_store = *self;
                let controller_change = Closure::<dyn FnMut()>::new(move || {
                    controller_store.update_web_push_auth();
                    controller_store.check_web_push_status();
                });
                let _ = container.add_event_listener_with_callback(
                    "controllerchange",
                    controller_change.as_ref().unchecked_ref(),
                );
                controller_change.forget();
            }
            for event_name in ["online", "focus"] {
                let refresh_store = *self;
                let refresh = Closure::<dyn FnMut()>::new(move || {
                    refresh_store.background_refresh_now();
                });
                let _ = window
                    .add_event_listener_with_callback(event_name, refresh.as_ref().unchecked_ref());
                refresh.forget();
            }
            let visibility_store = *self;
            let visibility = Closure::<dyn FnMut()>::new(move || {
                let visible = web_sys::window()
                    .and_then(|win| win.document())
                    .is_some_and(|document| !document.hidden());
                if visible {
                    visibility_store.background_refresh_now();
                }
            });
            let _ = window.add_event_listener_with_callback(
                "visibilitychange",
                visibility.as_ref().unchecked_ref(),
            );
            visibility.forget();
            if let Ok(Some(query)) = window.match_media("(prefers-color-scheme: dark)") {
                let media_store = *self;
                let listener = Closure::<dyn FnMut()>::new(move || {
                    let is_system = media_store
                        .data
                        .with_untracked(|data| data.state.color_mode == ColorMode::System);
                    if is_system {
                        media_store.data.update(|data| {
                            data.state.is_light = resolve_light(&ColorMode::System);
                        });
                        persist(media_store);
                    }
                });
                let _ = query
                    .add_event_listener_with_callback("change", listener.as_ref().unchecked_ref());
                listener.forget();
            }
        }
        self.update_web_push_auth();
        self.check_web_push_status();
    }

    async fn boot_async(&self) {
        if self.data.with_untracked(|data| data.state.token.is_empty()) {
            self.data
                .update(|data| data.session_status = SessionStatus::NotValid);
            if matches!(
                self.route.get_untracked(),
                Route::Alarms | Route::Stopwatch | Route::Timers
            ) {
                self.navigate(Route::Login);
            }
            return;
        }
        apply_cached_push_update(*self).await;
        let client = self.client();
        match client.is_session_valid().await {
            Ok(_) => {
                self.data
                    .update(|data| data.session_status = SessionStatus::Valid);
                self.refresh_data().await;
                if matches!(self.route.get_untracked(), Route::Login | Route::Register) {
                    let has_device = self.data.with_untracked(|data| {
                        !data.state.devices.is_empty() && data.state.current_device.is_some()
                    });
                    self.navigate(if has_device {
                        Route::Alarms
                    } else {
                        Route::Welcome
                    });
                }
                self.connect_action_socket();
                self.update_web_push_auth();
            }
            Err(error) if error.is_unauthorized() => {
                self.clear_session();
                self.toast(ToastKind::Error, "Session", "Session invalid.");
                self.navigate(Route::Login);
            }
            Err(_) => {
                self.data
                    .update(|data| data.session_status = SessionStatus::NotValid);
                self.toast(ToastKind::Warning, "Session", "Can not contact server.");
                self.navigate(Route::Login);
            }
        }
    }

    pub fn navigate(&self, route: Route) {
        self.alarm_pop_open.set(false);
        if let Some(window) = window()
            && let Ok(history) = window.history()
        {
            let _ =
                history.push_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(route.path()));
        }
        self.route.set(route);
        if let Some(window) = window() {
            window.scroll_to_with_x_and_y(0.0, 0.0);
        }
    }

    pub fn open_modal(&self, modal: Modal) {
        self.alarm_pop_open.set(false);
        self.modal.set(Some(modal));
    }

    pub fn close_modal(&self) {
        self.modal.set(None);
    }

    pub fn toast(&self, kind: ToastKind, title: impl Into<String>, description: impl Into<String>) {
        let title = title.into();
        let description = description.into();
        let (notification_type, address) = self
            .data
            .with_untracked(|data| (data.state.notification_type, data.state.address.clone()));
        if notification_type == NotificationType::None {
            return;
        }
        let secure = secure_notifications(&address);
        let wants_desktop = matches!(
            notification_type,
            NotificationType::Desktop | NotificationType::Both
        );
        let wants_toast = matches!(
            notification_type,
            NotificationType::Toast | NotificationType::Both
        );
        if secure && wants_desktop {
            spawn_browser_notification(title.clone(), description.clone());
        }
        if !secure || wants_toast {
            let mut id = 0u64;
            self.data.update(|data| {
                data.toast_seq += 1;
                id = data.toast_seq;
            });
            let toast = Toast {
                id,
                kind,
                title,
                description,
            };
            self.data.update(|data| data.toasts.push(toast));
            let store = *self;
            Timeout::new(3500, move || {
                store
                    .data
                    .update(|data| data.toasts.retain(|toast| toast.id != id));
            })
            .forget();
        }
    }

    pub fn dismiss_toast(&self, id: u64) {
        self.data
            .update(|data| data.toasts.retain(|toast| toast.id != id));
    }

    fn reset_account_state(&self) {
        self.disconnect_action_socket();
        ACTION_JSON_FALLBACK.with(|flag| *flag.borrow_mut() = false);
        clear_rung_history();
        worker_message("untamo-signout", None, None);
        stop_audio();
        spawn_local(async {
            let _ = audio_db_clear().await;
        });
        self.data.update(clear_session_fields);
        persist(*self);
    }

    fn apply_server_address(&self, address: String) -> Result<(), String> {
        let address = validate_server_url(&address)?;
        let current = self.data.with_untracked(|data| data.state.address.clone());
        if current == address {
            return Ok(());
        }
        self.reset_account_state();
        let ws = websocket_base(&address);
        self.data.update(|data| {
            data.state.address = address.clone();
            data.state.ws_address = ws.clone();
            data.state.ws_action = format!("{ws}/action");
            data.state.ws_register = format!("{ws}/register-check");
        });
        persist(*self);
        self.update_web_push_auth();
        if route_requires_session(self.route.get_untracked()) {
            self.navigate(Route::Login);
        }
        Ok(())
    }

    pub fn set_address(&self, address: String) -> bool {
        match self.apply_server_address(address) {
            Ok(()) => true,
            Err(error) => {
                self.toast(ToastKind::Error, "Server", error);
                false
            }
        }
    }

    fn prefetch_alarm_audio(&self) {
        let tunes: Vec<String> = self.data.with_untracked(|data| {
            data.state
                .alarms
                .iter()
                .filter(|alarm| alarm.active)
                .map(|alarm| alarm.tune.clone())
                .collect()
        });
        if tunes.is_empty() || self.data.with_untracked(|data| data.state.token.is_empty()) {
            return;
        }
        let store = *self;
        spawn_local(async move {
            let client = store.client();
            let mut seen = std::collections::HashSet::new();
            for tune in tunes {
                if tune.is_empty() || !seen.insert(tune.clone()) {
                    continue;
                }
                let _ = load_audio_bytes(&client, &tune).await;
            }
        });
    }

    pub fn update_state(&self, update: UpdateResponse) {
        let previous_devices_empty = self
            .data
            .with_untracked(|data| data.state.devices.is_empty());
        let local_timers = self.data.with_untracked(|data| data.state.timers.clone());
        let mut retry_timers = Vec::new();
        self.data.update(|data| {
            data.state.user = update.user;
            let local_alarms = std::mem::take(&mut data.state.alarms);
            data.state.alarms = merge_server_alarms(local_alarms, update.alarms).alarms;
            data.state.devices = update.devices;
            data.state.timers = update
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
            if previous_devices_empty {
                data.state.viewable_devices =
                    data.state.devices.iter().map(|d| d.id.clone()).collect();
            }
            let ids: Vec<String> = data.state.devices.iter().map(|d| d.id.clone()).collect();
            data.state.viewable_devices.retain(|id| ids.contains(id));
            if let Some(current) = data.state.current_device.clone()
                && !ids.contains(&current)
            {
                data.state.current_device = None;
            }
            data.timer_editor
                .init_devices(data.state.current_device.as_deref());
        });
        persist(*self);
        self.prefetch_alarm_audio();
        for timer in retry_timers {
            self.update_timer(timer);
        }
    }

    pub async fn refresh_data(&self) {
        self.refresh_data_inner(true).await;
    }

    async fn refresh_data_inner(&self, notify_errors: bool) {
        let client = self.client();
        self.flush_offline_alarms(&client).await;
        match client.update().await {
            Ok(update) => self.update_state(update),
            Err(error) => {
                if error.is_unauthorized() {
                    self.clear_session();
                    self.navigate(Route::Login);
                } else if notify_errors {
                    self.toast(ToastKind::Error, "Update", "Update failed");
                }
            }
        }
        if let Ok(colors) = client.get_web_colors().await {
            self.data.update(|data| {
                data.state.web_colors = merge_web_colors(colors);
            });
            persist(*self);
        }
        if let Ok(tracks) = client.audio_list().await {
            self.data.update(|data| data.audio_tracks = tracks);
        }
    }

    fn background_refresh_now(&self) {
        let (token_empty, status) = self
            .data
            .with_untracked(|data| (data.state.token.is_empty(), data.session_status));
        if token_empty {
            return;
        }
        if BACKGROUND_REFRESHING.with(|flag| flag.get()) {
            return;
        }
        match status {
            SessionStatus::Valid => {
                let now = now_ms();
                if now - LAST_BACKGROUND_REFRESH_MS.with(|last| last.get()) < 30_000 {
                    return;
                }
                LAST_BACKGROUND_REFRESH_MS.with(|last| last.set(now));
                BACKGROUND_REFRESHING.with(|flag| flag.set(true));
                let store = *self;
                spawn_local(async move {
                    store.refresh_data_inner(false).await;
                    BACKGROUND_REFRESHING.with(|flag| flag.set(false));
                });
            }
            SessionStatus::NotValid | SessionStatus::Unknown => {
                let now = now_ms();
                if now - LAST_SESSION_RETRY_MS.with(|last| last.get()) < 10_000 {
                    return;
                }
                LAST_SESSION_RETRY_MS.with(|last| last.set(now));
                BACKGROUND_REFRESHING.with(|flag| flag.set(true));
                let store = *self;
                spawn_local(async move {
                    let result = store.client().is_session_valid().await;
                    match result {
                        Ok(_) => {
                            store
                                .data
                                .update(|data| data.session_status = SessionStatus::Valid);
                            store.refresh_data_inner(false).await;
                            if matches!(store.route.get_untracked(), Route::Login | Route::Register)
                            {
                                let has_device = store.data.with_untracked(|data| {
                                    !data.state.devices.is_empty()
                                        && data.state.current_device.is_some()
                                });
                                store.navigate(if has_device {
                                    Route::Alarms
                                } else {
                                    Route::Welcome
                                });
                            }
                            store.connect_action_socket();
                            store.update_web_push_auth();
                        }
                        Err(error) if error.is_unauthorized() => {
                            store.clear_session();
                            store.toast(ToastKind::Error, "Session", "Session invalid.");
                            store.navigate(Route::Login);
                        }
                        Err(_) => {}
                    }
                    BACKGROUND_REFRESHING.with(|flag| flag.set(false));
                });
            }
            SessionStatus::Validating | SessionStatus::Activate | SessionStatus::Guest => {}
        }
    }

    async fn flush_offline_alarms(&self, client: &WebClient) {
        let offline = self.data.with_untracked(|data| {
            data.state
                .alarms
                .iter()
                .filter(|alarm| alarm.offline)
                .cloned()
                .collect::<Vec<_>>()
        });
        if offline.is_empty() {
            return;
        }
        let mut changed = false;
        for alarm in offline {
            if alarm.id.ends_with("OFFLINE") {
                let mut payload = alarm.clone();
                payload.offline = false;
                if let Ok(saved) = client.create_alarm(&payload).await {
                    self.data.update(|data| {
                        data.state.alarms.retain(|item| item.id != alarm.id);
                        apply_server_alarm(&mut data.state.alarms, saved.clone());
                    });
                    changed = true;
                }
            } else if let Ok(saved) = client.update_alarm(&alarm).await {
                self.data.update(|data| {
                    apply_alarm_response(&mut data.state.alarms, saved, alarm.modified);
                });
                changed = true;
            }
        }
        if changed {
            persist(*self);
        }
    }

    fn background_refresh_force(&self) {
        LAST_BACKGROUND_REFRESH_MS.with(|last| last.set(0));
        LAST_SESSION_RETRY_MS.with(|last| last.set(0));
        self.background_refresh_now();
    }

    pub fn update_web_push_auth(&self) {
        let (address, token) = self
            .data
            .with_untracked(|data| (data.state.address.clone(), data.state.token.clone()));
        if token.is_empty() {
            worker_message("untamo-signout", None, None);
        } else {
            worker_message("untamo-auth", Some(&address), Some(&token));
        }
    }

    pub fn check_web_push_status(&self) {
        let store = *self;
        if matches!(
            store
                .data
                .with_untracked(|data| data.web_push_state.clone()),
            WebPushState::Enabling
        ) {
            return;
        }
        if store
            .data
            .with_untracked(|data| data.state.token.is_empty())
        {
            store
                .data
                .update(|data| data.web_push_state = WebPushState::Unknown);
            return;
        }
        spawn_local(async move {
            if !web_push_supported() {
                store
                    .data
                    .update(|data| data.web_push_state = WebPushState::Unsupported);
                return;
            }
            let Some(container) = service_worker_container() else {
                store
                    .data
                    .update(|data| data.web_push_state = WebPushState::Unsupported);
                return;
            };
            let Ok(ready) = container.ready() else {
                store
                    .data
                    .update(|data| data.web_push_state = WebPushState::Unsupported);
                return;
            };
            let Ok(value) = JsFuture::from(ready).await else {
                store
                    .data
                    .update(|data| data.web_push_state = WebPushState::Unsupported);
                return;
            };
            let Ok(registration) = value.dyn_into::<web_sys::ServiceWorkerRegistration>() else {
                store
                    .data
                    .update(|data| data.web_push_state = WebPushState::Unsupported);
                return;
            };
            let Ok(manager) = registration.push_manager() else {
                store
                    .data
                    .update(|data| data.web_push_state = WebPushState::Unsupported);
                return;
            };
            let Ok(promise) = manager.get_subscription() else {
                store
                    .data
                    .update(|data| data.web_push_state = WebPushState::Unsupported);
                return;
            };
            let Ok(existing) = JsFuture::from(promise).await else {
                store
                    .data
                    .update(|data| data.web_push_state = WebPushState::Unsupported);
                return;
            };
            let has_subscription = !existing.is_null() && !existing.is_undefined();
            if !has_subscription {
                store
                    .data
                    .update(|data| data.web_push_state = WebPushState::Off);
                return;
            }
            store.update_web_push_auth();
            match register_existing_push_subscription(store, existing).await {
                Ok(()) => {
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::On);
                }
                Err(WebPushEnableError::Unavailable) => {
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::Unavailable);
                }
                Err(WebPushEnableError::Message(message)) => {
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::Error(message));
                }
            }
        });
    }

    pub fn enable_web_push(&self) {
        let store = *self;
        if matches!(
            store
                .data
                .with_untracked(|data| data.web_push_state.clone()),
            WebPushState::Enabling
        ) {
            return;
        }
        store
            .data
            .update(|data| data.web_push_state = WebPushState::Enabling);
        let permission_promise = if web_push_supported()
            && web_sys::Notification::permission() == web_sys::NotificationPermission::Default
        {
            web_sys::Notification::request_permission().ok()
        } else {
            None
        };
        spawn_local(async move {
            match enable_web_push_async(store, permission_promise).await {
                Ok(()) => {
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::On);
                    store.update_web_push_auth();
                    store.toast(
                        ToastKind::Success,
                        "Background sync",
                        "Background sync enabled",
                    );
                }
                Err(error) => {
                    let (state, message) = match error {
                        WebPushEnableError::Unavailable => (
                            WebPushState::Unavailable,
                            "Server push is not configured".to_owned(),
                        ),
                        WebPushEnableError::Message(message) => {
                            (WebPushState::Error(message.clone()), message)
                        }
                    };
                    store.data.update(|data| data.web_push_state = state);
                    store.toast(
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
        });
    }

    pub fn disable_web_push(&self) {
        let store = *self;
        if matches!(
            store
                .data
                .with_untracked(|data| data.web_push_state.clone()),
            WebPushState::Enabling
        ) {
            return;
        }
        spawn_local(async move {
            let client = store.client();
            let _ = client.delete_push_subscription().await;
            if let Some(container) = service_worker_container()
                && let Ok(ready) = container.ready()
                && let Ok(value) = JsFuture::from(ready).await
                && let Ok(registration) = value.dyn_into::<web_sys::ServiceWorkerRegistration>()
                && let Ok(manager) = registration.push_manager()
                && let Ok(promise) = manager.get_subscription()
                && let Ok(existing) = JsFuture::from(promise).await
                && !existing.is_null()
                && !existing.is_undefined()
                && let Ok(subscription) = existing.dyn_into::<web_sys::PushSubscription>()
                && let Ok(unsubscribe) = subscription.unsubscribe()
            {
                let _ = JsFuture::from(unsubscribe).await;
            }
            worker_message("untamo-signout", None, None);
            store
                .data
                .update(|data| data.web_push_state = WebPushState::Off);
            store.toast(
                ToastKind::Info,
                "Background sync",
                "Background sync disabled",
            );
        });
    }

    pub fn clear_session(&self) {
        self.reset_account_state();
    }

    pub fn login(&self, email: String, password: String) {
        let email = email.trim().to_owned();
        let store = *self;
        spawn_local(async move {
            store
                .data
                .update(|data| data.session_status = SessionStatus::Validating);
            let client = store.client();
            match client.login(&email, &password).await {
                Ok(response) => {
                    store.reset_account_state();
                    let now = now_ms();
                    store.data.update(|data| {
                        data.state.user = UserInfo {
                            user: String::new(),
                            email: response.email.clone(),
                            screen_name: response.screen_name.clone(),
                            first_name: response.first_name.clone(),
                            last_name: response.last_name.clone(),
                            admin: response.admin,
                            owner: response.owner,
                            active: response.active,
                        };
                        data.state.token = response.token.clone();
                        data.state.ws_token = response.ws_token.clone();
                        data.state.ws_pair = response.ws_pair.clone();
                        data.state.expire = response.time;
                        data.state.signed_in = now;
                        data.state.token_time = now;
                        data.state.fingerprint = generate_fingerprint();
                        data.session_status = if response.active {
                            SessionStatus::Valid
                        } else {
                            SessionStatus::Activate
                        };
                    });
                    persist(store);
                    store.toast(ToastKind::Success, "Logged In", "Successfully logged in");
                    if !response.active {
                        store.navigate(Route::Activate);
                        return;
                    }
                    store.refresh_data().await;
                    let has_device = store.data.with_untracked(|data| {
                        !data.state.devices.is_empty() && data.state.current_device.is_some()
                    });
                    store.navigate(if has_device {
                        Route::Alarms
                    } else {
                        Route::Welcome
                    });
                    store.connect_action_socket();
                    store.update_web_push_auth();
                    store.check_web_push_status();
                }
                Err(_) => {
                    store
                        .data
                        .update(|data| data.session_status = SessionStatus::NotValid);
                    store.toast(ToastKind::Error, "Log In", "Log In Failed");
                }
            }
        });
    }

    pub fn login_with_qr(&self, server: String, token: String) {
        let token = token.trim().to_owned();
        let store = *self;
        spawn_local(async move {
            let requested_server = server.trim().trim_end_matches('/').to_owned();
            let base = if requested_server.is_empty() {
                store.data.with_untracked(|data| data.state.address.clone())
            } else {
                match validate_server_url(&requested_server) {
                    Ok(address) => address,
                    Err(error) => {
                        store.toast(ToastKind::Error, "QR Login", error);
                        return;
                    }
                }
            };
            match WebClient::new(&base).qr_login(&token).await {
                Ok(response) => {
                    if !requested_server.is_empty()
                        && let Err(error) = store.apply_server_address(base)
                    {
                        store.toast(ToastKind::Error, "QR Login", error);
                        return;
                    }
                    store.reset_account_state();
                    let now = now_ms();
                    store.data.update(|data| {
                        data.state.user = response.user_info();
                        data.state.token = response.token.clone();
                        data.state.ws_token = response.ws_token.clone();
                        data.state.ws_pair = response.ws_pair.clone();
                        data.state.expire = response.time;
                        data.state.signed_in = now;
                        data.state.token_time = now;
                        data.state.fingerprint = generate_fingerprint();
                        data.session_status = if response.active {
                            SessionStatus::Valid
                        } else {
                            SessionStatus::Activate
                        };
                    });
                    persist(store);
                    store.close_modal();
                    store.toast(ToastKind::Success, "Logged In", "Successfully logged in");
                    if !response.active {
                        store.navigate(Route::Activate);
                        return;
                    }
                    store.refresh_data().await;
                    let has_device = store.data.with_untracked(|data| {
                        !data.state.devices.is_empty() && data.state.current_device.is_some()
                    });
                    store.navigate(if has_device {
                        Route::Alarms
                    } else {
                        Route::Welcome
                    });
                    store.connect_action_socket();
                    store.update_web_push_auth();
                    store.check_web_push_status();
                }
                Err(error) => {
                    store.toast(ToastKind::Error, "QR Login", error.message);
                }
            }
        });
    }

    pub fn logout(&self) {
        let store = *self;
        spawn_local(async move {
            let client = store.client();
            let _ = client.logout().await;
            store.clear_session();
            store.toast(ToastKind::Info, "Logged out", "Logged out");
            store.navigate(Route::Login);
        });
    }

    pub fn clear_settings_logout(&self) {
        let store = *self;
        spawn_local(async move {
            let client = store.client();
            let _ = client.logout().await;
            if let Some(storage) = storage() {
                let _ = storage.remove_item("store");
                let _ = storage.remove_item("ui-theme");
            }
            store.data.update(|data| {
                let address = data.state.address.clone();
                clear_session_fields(data);
                let fingerprint = data.state.fingerprint.clone();
                data.state = WebState::default();
                data.state.fingerprint = fingerprint;
                data.state.address = address.clone();
                data.state.ws_address = websocket_base(&address);
                data.state.ws_action = format!("{}/action", data.state.ws_address);
                data.state.ws_register = format!("{}/register-check", data.state.ws_address);
            });
            store.modal.set(None);
            store.disconnect_action_socket();
            worker_message("untamo-signout", None, None);
            let _ = audio_db_clear().await;
            stop_audio();
            persist(store);
            store.navigate(Route::Login);
        });
    }

    pub fn register(&self, mut request: RegisterRequest) {
        request.email = request.email.trim().to_owned();
        let store = *self;
        spawn_local(async move {
            let client = store.client();
            match client.register(&request).await {
                Ok(_) => {
                    store.toast(ToastKind::Success, "Registration", "User was registered");
                    store.navigate(Route::Login);
                }
                Err(error) => {
                    store.toast(ToastKind::Error, "Registration", error.message);
                }
            }
        });
    }

    pub async fn check_password(&self, request: &RegisterRequest) -> Result<bool, ApiError> {
        let base = self.data.with_untracked(|data| data.state.address.clone());
        let mut request = request.clone();
        request.email = request.email.trim().to_owned();
        check_password_strength(&base, &request)
            .await
            .map(|response| response.form_pass)
    }

    pub fn activate(&self, verification: String, captcha: String, accepted: bool) {
        let verification = verification.trim().to_owned();
        let captcha = captcha.trim().to_owned();
        let store = *self;
        spawn_local(async move {
            let client = store.client();
            match client
                .activate_account(&verification, &captcha, accepted)
                .await
            {
                Ok(_) => {
                    store.data.update(|data| {
                        data.state.user.active = true;
                        data.session_status = SessionStatus::Valid;
                    });
                    persist(store);
                    store.toast(ToastKind::Info, "Activate", "Account activated");
                    store.refresh_data().await;
                    store.navigate(Route::Welcome);
                    store.connect_action_socket();
                    store.update_web_push_auth();
                }
                Err(_) => store.toast(ToastKind::Error, "Activate", "Account activation failed"),
            }
        });
    }

    pub fn forgot_password(&self, email: String) {
        let email = email.trim().to_owned();
        let store = *self;
        spawn_local(async move {
            match store.client().forgot_password(&email).await {
                Ok(_) => store.toast(
                    ToastKind::Success,
                    "Reset Password",
                    "Reset code for password was sent to email address",
                ),
                Err(_) => store.toast(ToastKind::Error, "Reset Password", "Password reset failed"),
            }
        });
    }

    pub fn resend_activation(&self, email: String) {
        let email = email.trim().to_owned();
        let store = *self;
        spawn_local(async move {
            match store.client().resend_activation(&email).await {
                Ok(_) => store.toast(
                    ToastKind::Success,
                    "Resend Activation",
                    "Activation code was sent to email address",
                ),
                Err(_) => store.toast(
                    ToastKind::Error,
                    "Resend Activation",
                    "Activation resend failed",
                ),
            }
        });
    }

    pub fn reset_password(&self, mut request: ResetPasswordRequest) {
        request.email = request.email.trim().to_owned();
        request.password_reset_token = request.password_reset_token.trim().to_owned();
        let store = *self;
        spawn_local(async move {
            match store.client().reset_password(&request).await {
                Ok(_) => {
                    store.toast(
                        ToastKind::Success,
                        "Reset Password",
                        "Password reset successful",
                    );
                    store.navigate(Route::Login);
                }
                Err(error) => store.toast(
                    ToastKind::Error,
                    "Reset Password",
                    format!("Password reset failed: {}", error.message),
                ),
            }
        });
    }

    pub fn edit_profile(&self, mut request: EditUserRequest, change_password: bool) {
        request.email = request.email.trim().to_owned();
        request.first_name = request.first_name.trim().to_owned();
        request.last_name = request.last_name.trim().to_owned();
        request.screen_name = request.screen_name.trim().to_owned();
        let store = *self;
        spawn_local(async move {
            let current_email = store
                .data
                .with_untracked(|data| data.state.user.email.clone());
            let email = if current_email.is_empty() {
                request.email.clone()
            } else {
                current_email
            };
            let mut request = request;
            if !change_password {
                request.change_password = None;
            }
            match store.client().edit_user(&email, &request).await {
                Ok(_) => {
                    store.data.update(|data| {
                        data.state.user.email = request.email.clone();
                        data.state.user.screen_name = request.screen_name.clone();
                        data.state.user.first_name = request.first_name.clone();
                        data.state.user.last_name = request.last_name.clone();
                    });
                    persist(store);
                    store.toast(
                        ToastKind::Success,
                        "Edit Profile",
                        "User information modified",
                    );
                }
                Err(error) => store.toast(
                    ToastKind::Error,
                    "Edit Profile",
                    format!("Profile save failed: {}", error.message),
                ),
            }
        });
    }

    pub fn set_clock24(&self, value: bool) {
        self.data.update(|data| data.state.clock24 = value);
        persist(*self);
    }

    pub fn set_color_mode(&self, mode: ColorMode) {
        let previous = self.data.with_untracked(|data| data.state.color_mode);
        self.data.update(|data| {
            data.state.color_mode = mode;
            data.state.is_light = resolve_light(&mode);
        });
        persist(*self);
        if previous != mode {
            self.open_modal(Modal::ChangeAlarmColors);
        }
    }

    pub fn set_nav_bar_top(&self, top: bool) {
        self.data.update(|data| {
            data.state.nav_bar_top = top;
            if top {
                data.state.mt = data.state.height;
                data.state.mb = 0;
            } else {
                data.state.mt = 0;
                data.state.mb = data.state.height;
            }
        });
        persist(*self);
    }

    pub fn set_panel_size(&self, size: i64) {
        let size = size.clamp(25, 80);
        self.data.update(|data| {
            data.state.height = size;
            if data.state.mt > 0 {
                data.state.mt = size;
            }
            if data.state.mb > 0 {
                data.state.mb = size;
            }
        });
        persist(*self);
    }

    pub fn set_card_colors(&self, colors: CardColors) {
        self.data.update(|data| data.state.card_colors = colors);
        persist(*self);
    }

    pub fn set_card_color_field(&self, field: &str, value: String) {
        self.data.update(|data| match field {
            "even" => data.state.card_colors.even = value,
            "odd" => data.state.card_colors.odd = value,
            "inactive" => data.state.card_colors.inactive = value,
            _ => data.state.card_colors.background = value,
        });
        persist(*self);
    }

    pub fn set_default_card_colors(&self) {
        let is_light = self.data.with_untracked(|data| data.state.is_light);
        let colors = if is_light {
            default_card_light()
        } else {
            default_card_dark()
        };
        self.set_card_colors(colors);
    }

    pub fn load_color_scheme(&self, name: &str) {
        let colors = self
            .data
            .with_untracked(|data| data.state.web_colors.get(name).cloned());
        if let Some(colors) = colors {
            self.set_card_colors(colors);
        }
    }

    pub fn delete_color_scheme(&self, name: String) {
        if name == "Light" || name == "Dark" {
            return;
        }
        self.data.update(|data| {
            data.state.web_colors.remove(&name);
        });
        persist(*self);
        let all = self
            .data
            .with_untracked(|data| data.state.web_colors.clone());
        let store = *self;
        spawn_local(async move {
            match store.client().set_web_colors(&all).await {
                Ok(_) => store.toast(ToastKind::Success, "Web Colors", "Color scheme deleted"),
                Err(_) => store.toast(ToastKind::Error, "Web Colors", "Failed to save web colors"),
            }
        });
    }

    pub fn save_color_scheme(&self, name: String) {
        let colors = self
            .data
            .with_untracked(|data| data.state.card_colors.clone());
        self.data.update(|data| {
            data.state.web_colors.insert(name, colors);
        });
        let all = self
            .data
            .with_untracked(|data| data.state.web_colors.clone());
        let store = *self;
        spawn_local(async move {
            match store.client().set_web_colors(&all).await {
                Ok(_) => store.toast(ToastKind::Success, "Web Colors", "Web colors saved"),
                Err(_) => store.toast(ToastKind::Error, "Web Colors", "Failed to save web colors"),
            }
        });
    }

    pub fn set_volume(&self, value: f64) {
        self.data.update(|data| data.state.volume = value);
        persist(*self);
    }

    pub fn set_snooze_press(&self, value: i64) {
        self.data.update(|data| data.state.snooze_press = value);
        persist(*self);
    }

    pub fn set_close_task(&self, value: CloseTask) {
        self.data.update(|data| data.state.close_task = value);
        persist(*self);
    }

    pub fn set_notification_type(&self, value: NotificationType) {
        self.data
            .update(|data| data.state.notification_type = value);
        persist(*self);
    }

    pub fn set_current_device(&self, id: String) {
        self.data.update(|data| {
            data.state.current_device = Some(id);
            let current = data.state.current_device.clone();
            data.timer_editor.init_devices(current.as_deref());
        });
        persist(*self);
        if self.route.get_untracked() != Route::Alarms {
            self.navigate(Route::Alarms);
        }
    }

    pub fn toggle_viewable_device(&self, id: &str) {
        self.data.update(|data| {
            if let Some(index) = data
                .state
                .viewable_devices
                .iter()
                .position(|item| item == id)
            {
                data.state.viewable_devices.remove(index);
            } else {
                data.state.viewable_devices.push(id.to_owned());
            }
        });
        persist(*self);
    }

    pub fn add_device(&self, name: String, device_type: DeviceType) {
        let name = name.trim().to_owned();
        let store = *self;
        spawn_local(async move {
            let duplicate = store.data.with_untracked(|data| {
                data.state
                    .devices
                    .iter()
                    .any(|device| device.device_name == name)
            });
            if name.is_empty() || duplicate {
                store.toast(ToastKind::Error, "Device", "Name taken or too short");
                return;
            }
            match store.client().create_device(&name, device_type).await {
                Ok(device) => {
                    store.data.update(|data| {
                        if data.state.devices.is_empty() {
                            data.state.current_device = Some(device.id.clone());
                        }
                        let current = data.state.current_device.clone();
                        data.timer_editor.init_devices(current.as_deref());
                        data.state.devices.push(device.clone());
                        if !data.state.viewable_devices.contains(&device.id) {
                            data.state.viewable_devices.push(device.id.clone());
                        }
                    });
                    persist(store);
                    store.toast(ToastKind::Success, "Device", "A new device was added");
                    store.close_modal();
                    let has_current = store
                        .data
                        .with_untracked(|data| data.state.current_device.is_some());
                    if has_current && store.route.get_untracked() != Route::Alarms {
                        store.navigate(Route::Alarms);
                    }
                }
                Err(_) => store.toast(ToastKind::Error, "Device", "Failed to add a device"),
            }
        });
    }

    pub fn edit_device(&self, mut device: Device) {
        device.device_name = device.device_name.trim().to_owned();
        let store = *self;
        spawn_local(async move {
            if device.device_name.is_empty() {
                store.toast(ToastKind::Error, "Device", "Name too short");
                return;
            }
            match store.client().update_device(&device).await {
                Ok(updated) => {
                    store.data.update(|data| {
                        if let Some(existing) = data
                            .state
                            .devices
                            .iter_mut()
                            .find(|item| item.id == updated.id)
                        {
                            *existing = updated.clone();
                        }
                    });
                    persist(store);
                    store.toast(ToastKind::Success, "Device", "A device was updated");
                    store.close_modal();
                }
                Err(_) => store.toast(ToastKind::Error, "Device", "Failed to update a device"),
            }
        });
    }

    pub fn delete_device(&self, id: String) {
        let store = *self;
        spawn_local(async move {
            match store.client().delete_device(&id).await {
                Ok(_) => {
                    store.data.update(|data| {
                        data.state.devices.retain(|device| device.id != id);
                        data.state.viewable_devices.retain(|item| item != &id);
                        if data.state.current_device.as_deref() == Some(id.as_str()) {
                            data.state.current_device = None;
                        }
                    });
                    persist(store);
                    store.close_modal();
                    if store
                        .data
                        .with_untracked(|data| data.state.current_device.is_none())
                    {
                        store.navigate(Route::Welcome);
                    }
                }
                Err(_) => store.toast(ToastKind::Error, "Device", "Can not delete device"),
            }
        });
    }

    pub fn open_add_alarm(&self) {
        let editor = default_editor(&self.data.with_untracked(|data| data.state.clone()));
        self.data.update(|data| data.editor = editor);
        self.modal.set(Some(Modal::AddAlarm));
    }

    pub fn open_edit_alarm(&self, id: String) {
        let alarm = self
            .data
            .with_untracked(|data| data.state.alarms.iter().find(|a| a.id == id).cloned());
        if let Some(alarm) = alarm {
            self.data
                .update(|data| data.editor = AlarmEditor::from_alarm(&alarm));
            self.modal.set(Some(Modal::EditAlarm));
        }
    }

    pub fn save_editor(&self) {
        let editing_id = self.data.with_untracked(|data| data.editor.id.clone());
        let state = self.data.with_untracked(|data| data.state.clone());
        let mut alarm = self.data.with_untracked(|data| data.editor.to_alarm());
        alarm.fingerprint = state.fingerprint.clone();
        alarm.modified = now_ms();
        if alarm.devices.is_empty() {
            self.toast(ToastKind::Error, "Add alarm", "No devices set");
            return;
        }
        if alarm.occurrence == AlarmCases::Weekly && alarm.weekdays == 0 {
            self.toast(ToastKind::Error, "Add alarm", "No weekdays set");
            return;
        }
        let store = *self;
        spawn_local(async move {
            if let Some(id) = editing_id {
                alarm.id = id;
                match store.client().update_alarm(&alarm).await {
                    Ok(saved) => {
                        let mut applied = false;
                        store.data.update(|data| {
                            applied = apply_alarm_response(
                                &mut data.state.alarms,
                                saved.clone(),
                                alarm.modified,
                            );
                        });
                        if applied {
                            store.toast(ToastKind::Success, "Edit Alarm", "Alarm modified");
                        } else {
                            store.toast(
                                ToastKind::Info,
                                "Edit Alarm",
                                "Alarm was modified on another device",
                            );
                        }
                    }
                    Err(_) => {
                        alarm.offline = true;
                        store.data.update(|data| {
                            data.state.alarms.retain(|item| item.id != alarm.id);
                            data.state.alarms.push(alarm.clone());
                        });
                        store.toast(
                            ToastKind::Error,
                            "Edit Alarm",
                            "Alarm edit save failed (offline mode)",
                        );
                    }
                }
            } else {
                match store.client().create_alarm(&alarm).await {
                    Ok(saved) => {
                        store.data.update(|data| data.state.alarms.push(saved));
                        store.toast(ToastKind::Success, "Alarm", "Alarm inserted");
                    }
                    Err(_) => {
                        let mut offline = alarm.clone();
                        offline.id = format!("{}{}OFFLINE", random_alnum(10), now_ms());
                        offline.offline = true;
                        store.data.update(|data| data.state.alarms.push(offline));
                        store.toast(
                            ToastKind::Error,
                            "Edit Alarm",
                            "Alarm edit save failed (offline mode)",
                        );
                    }
                }
            }
            persist(store);
            store.prefetch_alarm_audio();
            store.close_modal();
        });
    }

    pub fn toggle_alarm(&self, id: String) {
        let store = *self;
        spawn_local(async move {
            let alarm = store.data.with_untracked(|data| {
                data.state
                    .alarms
                    .iter()
                    .find(|alarm| alarm.id == id)
                    .cloned()
            });
            let Some(mut alarm) = alarm else {
                return;
            };
            alarm.active = !alarm.active;
            alarm.modified = now_ms();
            alarm.fingerprint = store
                .data
                .with_untracked(|data| data.state.fingerprint.clone());
            if id.ends_with("OFFLINE") {
                alarm.offline = true;
                store.data.update(|data| {
                    if let Some(existing) = data
                        .state
                        .alarms
                        .iter_mut()
                        .find(|item| item.id == alarm.id)
                    {
                        *existing = alarm.clone();
                    }
                });
                persist(store);
                return;
            }
            match store.client().update_alarm(&alarm).await {
                Ok(saved) => {
                    let mut applied = false;
                    store.data.update(|data| {
                        applied = apply_alarm_response(
                            &mut data.state.alarms,
                            saved.clone(),
                            alarm.modified,
                        );
                    });
                    if applied {
                        store.toast(ToastKind::Success, "Edit Alarm", "Alarm modified");
                    } else {
                        store.toast(
                            ToastKind::Info,
                            "Edit Alarm",
                            "Alarm was modified on another device",
                        );
                    }
                }
                Err(_) => {
                    alarm.offline = true;
                    store.data.update(|data| {
                        if let Some(existing) = data
                            .state
                            .alarms
                            .iter_mut()
                            .find(|item| item.id == alarm.id)
                        {
                            *existing = alarm.clone();
                        }
                    });
                    store.toast(
                        ToastKind::Error,
                        "Edit Alarm",
                        "Alarm edit save failed (using offline)",
                    );
                }
            }
            persist(store);
        });
    }

    pub fn delete_alarm(&self, id: String) {
        let store = *self;
        spawn_local(async move {
            if id.ends_with("OFFLINE") {
                store
                    .data
                    .update(|data| data.state.alarms.retain(|alarm| alarm.id != id));
                persist(store);
                store.close_modal();
                return;
            }
            match store.client().delete_alarm(&id).await {
                Ok(_) => {
                    store
                        .data
                        .update(|data| data.state.alarms.retain(|alarm| alarm.id != id));
                    persist(store);
                    store.toast(ToastKind::Success, "Delete Alarm", "Alarm removed");
                    store.close_modal();
                }
                Err(_) => store.toast(
                    ToastKind::Error,
                    "Delete alarm",
                    "Delete alarm failed not supported offline",
                ),
            }
        });
    }

    pub fn snooze_alarm(&self) {
        self.modal.set(None);
        let store = *self;
        spawn_local(async move {
            let alarm = store.data.with_untracked(|data| data.ringing_alarm.clone());
            let Some(mut alarm) = alarm else {
                return;
            };
            let now = now_ms();
            alarm.snooze.retain(|stamp| *stamp > now - 3_600_000);
            alarm.snooze.push(now);
            alarm.modified = now;
            alarm.fingerprint = store
                .data
                .with_untracked(|data| data.state.fingerprint.clone());
            match store.client().update_alarm(&alarm).await {
                Ok(saved) => {
                    store.data.update(|data| {
                        apply_alarm_response(&mut data.state.alarms, saved, alarm.modified);
                        data.ringing_alarm = None;
                    });
                }
                Err(_) => {
                    alarm.offline = true;
                    store.data.update(|data| {
                        if let Some(existing) = data
                            .state
                            .alarms
                            .iter_mut()
                            .find(|item| item.id == alarm.id)
                        {
                            *existing = alarm.clone();
                        }
                        data.ringing_alarm = None;
                    });
                }
            }
            stop_audio();
            persist(store);
            store.navigate(Route::Alarms);
        });
    }

    pub fn reset_snooze(&self, id: String) {
        let store = *self;
        spawn_local(async move {
            let alarm = store.data.with_untracked(|data| {
                data.state
                    .alarms
                    .iter()
                    .find(|alarm| alarm.id == id)
                    .cloned()
            });
            let Some(mut alarm) = alarm else {
                return;
            };
            alarm.snooze = vec![0];
            alarm.modified = now_ms();
            alarm.fingerprint = store
                .data
                .with_untracked(|data| data.state.fingerprint.clone());
            if id.ends_with("OFFLINE") {
                alarm.offline = true;
                store.data.update(|data| {
                    if let Some(existing) = data
                        .state
                        .alarms
                        .iter_mut()
                        .find(|item| item.id == alarm.id)
                    {
                        *existing = alarm.clone();
                    }
                });
                persist(store);
                return;
            }
            match store.client().update_alarm(&alarm).await {
                Ok(saved) => {
                    store.data.update(|data| {
                        apply_alarm_response(&mut data.state.alarms, saved, alarm.modified);
                    });
                }
                Err(_) => {
                    alarm.offline = true;
                    store.data.update(|data| {
                        if let Some(existing) = data
                            .state
                            .alarms
                            .iter_mut()
                            .find(|item| item.id == alarm.id)
                        {
                            *existing = alarm.clone();
                        }
                    });
                }
            }
            persist(store);
        });
    }

    pub fn attempt_turn_off_alarm(&self) {
        let (setting, alarm) = self
            .data
            .with_untracked(|data| (data.state.close_task, data.ringing_alarm.clone()));
        let needs_task = match setting {
            CloseTask::Force => true,
            CloseTask::Ignore => false,
            CloseTask::Obey => alarm.is_some_and(|alarm| alarm.close_task),
        };
        if needs_task {
            self.open_modal(Modal::Task);
        } else {
            self.turn_off_alarm();
        }
    }

    pub fn turn_off_alarm(&self) {
        let store = *self;
        spawn_local(async move {
            let alarm = store.data.with_untracked(|data| data.ringing_alarm.clone());
            if let Some(mut alarm) = alarm {
                alarm.snooze = vec![0];
                if alarm.occurrence == AlarmCases::Once {
                    alarm.active = false;
                }
                alarm.modified = now_ms();
                alarm.fingerprint = store
                    .data
                    .with_untracked(|data| data.state.fingerprint.clone());
                if alarm.id.ends_with("OFFLINE") {
                    alarm.offline = true;
                    store.data.update(|data| {
                        if let Some(existing) = data
                            .state
                            .alarms
                            .iter_mut()
                            .find(|item| item.id == alarm.id)
                        {
                            *existing = alarm.clone();
                        }
                    });
                    persist(store);
                } else {
                    match store.client().update_alarm(&alarm).await {
                        Ok(saved) => {
                            store.data.update(|data| {
                                apply_alarm_response(&mut data.state.alarms, saved, alarm.modified);
                            });
                        }
                        Err(_) => {
                            alarm.offline = true;
                            store.data.update(|data| {
                                if let Some(existing) = data
                                    .state
                                    .alarms
                                    .iter_mut()
                                    .find(|item| item.id == alarm.id)
                                {
                                    *existing = alarm.clone();
                                }
                            });
                        }
                    }
                    persist(store);
                }
            }
            stop_audio();
            store.modal.set(None);
            store.data.update(|data| data.ringing_alarm = None);
            store.navigate(Route::Alarms);
        });
    }

    pub fn admin_end_session(&self) {
        self.data.update(|data| {
            data.admin_token.clear();
            data.admin_expire = 0;
            data.admin_users.clear();
        });
        self.close_modal();
        if self.route.get_untracked() == Route::Admin {
            self.navigate(Route::Alarms);
        }
    }

    pub fn admin_login(&self, password: String) {
        let store = *self;
        spawn_local(async move {
            match store.client().admin_login(&password).await {
                Ok(response) => {
                    let client = WebClient {
                        base: store.data.with_untracked(|data| data.state.address.clone()),
                        token: store.data.with_untracked(|data| data.state.token.clone()),
                        admin_token: response.admin_token.clone(),
                    };
                    store.data.update(|data| {
                        data.admin_token = response.admin_token.clone();
                        data.admin_expire = response.time;
                    });
                    match client.admin_users().await {
                        Ok(users) => {
                            store.data.update(|data| data.admin_users = users);
                            store.close_modal();
                            store.toast(ToastKind::Success, "Admin", "Admin rights granted");
                            store.navigate(Route::Admin);
                        }
                        Err(error) => store.toast(ToastKind::Error, "Admin", error.message),
                    }
                }
                Err(error) => store.toast(ToastKind::Error, "Admin", error.message),
            }
        });
    }

    pub fn admin_refresh_users(&self) {
        let store = *self;
        spawn_local(async move {
            match store.client().admin_users().await {
                Ok(users) => store.data.update(|data| data.admin_users = users),
                Err(error) => store.toast(ToastKind::Error, "Admin", error.message),
            }
        });
    }

    pub fn admin_update_user(&self, id: String, active: bool, admin: bool) {
        let store = *self;
        spawn_local(async move {
            match store.client().admin_update_user(&id, active, admin).await {
                Ok(users) => {
                    store.data.update(|data| data.admin_users = users);
                    store.close_modal();
                    store.toast(ToastKind::Success, "Admin", format!("Changed user: {id}"));
                }
                Err(error) => store.toast(ToastKind::Error, "Admin", error.message),
            }
        });
    }

    pub fn admin_delete_user(&self, id: String) {
        let store = *self;
        spawn_local(async move {
            match store.client().admin_delete_user(&id).await {
                Ok(users) => {
                    store.data.update(|data| data.admin_users = users);
                    store.close_modal();
                    store.toast(ToastKind::Success, "Admin", format!("Deleted user: {id}"));
                }
                Err(error) => store.toast(ToastKind::Error, "Admin", error.message),
            }
        });
    }

    pub fn owner_refresh(&self) {
        let store = *self;
        spawn_local(async move {
            match store.client().owner_settings().await {
                Ok(config) => store.data.update(|data| data.owner_config = Some(config)),
                Err(error) => store.toast(ToastKind::Error, "Owner", error.message),
            }
        });
    }

    pub fn owner_save(&self, mut config: OwnerConfig) {
        config.owner_id = config.owner_id.trim().to_owned();
        config.email = config.email.trim().to_owned();
        config.email_identity = config.email_identity.trim().to_owned();
        config.email_server = config.email_server.trim().to_owned();
        config.database_path = config.database_path.trim().to_owned();
        config.database_type = config.database_type.trim().to_owned();
        let store = *self;
        spawn_local(async move {
            match store.client().set_owner_settings(&config).await {
                Ok(saved) => {
                    store.data.update(|data| data.owner_config = Some(saved));
                    store.toast(ToastKind::Success, "Owner", "Settings saved");
                }
                Err(error) => store.toast(ToastKind::Error, "Owner", error.message),
            }
        });
    }

    fn connect_action_socket(&self) {
        self.disconnect_action_socket();
        let generation = ACTION_SOCKET_GENERATION.get();
        let (base, ws_token, ws_pair, token) = self.data.with_untracked(|data| {
            (
                data.state.address.clone(),
                data.state.ws_token.clone(),
                data.state.ws_pair.clone(),
                data.state.token.clone(),
            )
        });
        if token.len() < 10 || ws_token.len() < 10 || ws_pair.is_empty() {
            return;
        }
        let use_json = crate::api::force_json_fallback_requested()
            || ACTION_JSON_FALLBACK.with(|flag| *flag.borrow());
        let url = websocket_url(&base, &format!("/action/{ws_token}"));
        let ws = if use_json {
            WebSocket::new(&url)
        } else {
            WebSocket::new_with_str(&url, CBOR_WS_SUBPROTOCOL)
        };
        let Ok(ws) = ws else {
            return;
        };
        ws.set_binary_type(BinaryType::Arraybuffer);
        let store = *self;
        let opened = Rc::new(Cell::new(false));

        let ws_open = ws.clone();
        let pair = ws_pair.clone();
        let opened_open = opened.clone();
        let on_open = Closure::<dyn FnMut()>::new(move || {
            if ACTION_SOCKET_GENERATION.get() != generation {
                return;
            }
            opened_open.set(true);
            let use_cbor = ws_open.protocol() == CBOR_WS_SUBPROTOCOL;
            if cfg!(debug_assertions) {
                web_sys::console::log_1(
                    &format!(
                        "[wire] WS connect route=/action format={} subprotocol={}",
                        if use_cbor { "cbor" } else { "json" },
                        if use_cbor {
                            CBOR_WS_SUBPROTOCOL
                        } else {
                            "none"
                        }
                    )
                    .into(),
                );
            }
            let ws_send = ws_open.clone();
            let pair = pair.clone();
            Timeout::new(1000, move || {
                if ACTION_SOCKET_GENERATION.get() != generation {
                    return;
                }
                if cfg!(debug_assertions) {
                    web_sys::console::log_1(
                        &format!("[wire] WS /action send=pair bytes={}", pair.len()).into(),
                    );
                }
                let _ = ws_send.send_with_str(&pair);
                store.data.update(|data| data.now = now_ms());
            })
            .forget();
        });
        ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        on_open.forget();

        let ws_msg = ws.clone();
        let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            if ACTION_SOCKET_GENERATION.get() != generation {
                return;
            }
            let data = event.data();
            let envelope = if let Some(text) = data.as_string() {
                if cfg!(debug_assertions) {
                    web_sys::console::log_1(
                        &format!("[wire] WS /action recv=json bytes={}", text.len()).into(),
                    );
                }
                serde_json::from_str::<ActionEnvelope>(&text).ok()
            } else if let Ok(buffer) = data.dyn_into::<ArrayBuffer>() {
                let bytes = Uint8Array::new(&buffer).to_vec();
                let use_cbor = ws_msg.protocol() == CBOR_WS_SUBPROTOCOL;
                let decoded = if use_cbor {
                    ciborium::from_reader::<ActionEnvelope, _>(bytes.as_slice()).ok()
                } else {
                    serde_json::from_slice::<ActionEnvelope>(&bytes)
                        .ok()
                        .or_else(|| {
                            ciborium::from_reader::<ActionEnvelope, _>(bytes.as_slice()).ok()
                        })
                };
                if cfg!(debug_assertions)
                    && let Some(envelope) = &decoded
                {
                    web_sys::console::log_1(
                        &format!(
                            "[wire] WS /action recv={} type={} bytes={}",
                            if use_cbor { "cbor" } else { "json-binary" },
                            envelope.kind,
                            bytes.len()
                        )
                        .into(),
                    );
                }
                decoded
            } else {
                None
            };
            let _ = ws_msg.send_with_str(".");
            if let Some(envelope) = envelope {
                store.handle_envelope(envelope);
            }
        });
        ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        on_message.forget();

        let store_close = *self;
        let ws_close = ws.clone();
        let opened_close = opened.clone();
        let on_close = Closure::<dyn FnMut()>::new(move || {
            let _ = ws_close;
            if ACTION_SOCKET_GENERATION.get() != generation {
                return;
            }
            ACTION_SOCKET.with(|slot| {
                *slot.borrow_mut() = None;
            });
            let token = store_close
                .data
                .with_untracked(|data| data.state.token.clone());
            if token.is_empty() {
                return;
            }
            if !opened_close.get()
                && !crate::api::force_json_fallback_requested()
                && !ACTION_JSON_FALLBACK.with(|flag| *flag.borrow())
            {
                ACTION_JSON_FALLBACK.with(|flag| *flag.borrow_mut() = true);
                if cfg!(debug_assertions) {
                    web_sys::console::log_1(&JsValue::from_str(
                        "[wire] WS /action cbor handshake failed; falling back to json",
                    ));
                }
                Timeout::new(100, move || {
                    if ACTION_SOCKET_GENERATION.get() == generation
                        && !store_close
                            .data
                            .with_untracked(|data| data.state.token.is_empty())
                    {
                        store_close.connect_action_socket();
                    }
                })
                .forget();
                return;
            }
            Timeout::new(15000, move || {
                if ACTION_SOCKET_GENERATION.get() == generation
                    && !store_close
                        .data
                        .with_untracked(|data| data.state.token.is_empty())
                {
                    store_close.connect_action_socket();
                }
            })
            .forget();
        });
        ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        on_close.forget();

        let ws_err = ws.clone();
        let on_error = Closure::<dyn FnMut()>::new(move || {
            let _ = ws_err.close();
        });
        ws.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        on_error.forget();

        ACTION_SOCKET.with(|slot| {
            *slot.borrow_mut() = Some(ws);
        });
    }

    fn disconnect_action_socket(&self) {
        ACTION_SOCKET_GENERATION.set(ACTION_SOCKET_GENERATION.get().wrapping_add(1));
        ACTION_SOCKET.with(|slot| {
            if let Some(ws) = slot.borrow_mut().take() {
                let _ = ws.close();
            }
        });
    }

    fn handle_envelope(&self, envelope: ActionEnvelope) {
        match envelope.kind.as_str() {
            "alarmAdd" | "alarmEdit" => {
                if let Ok(alarm) = serde_json::from_value::<Alarm>(envelope.data) {
                    let ringing = self
                        .data
                        .with_untracked(|data| data.ringing_alarm.as_ref().map(|a| a.id.clone()));
                    let mut applied = false;
                    self.data.update(|data| {
                        applied = apply_server_alarm(&mut data.state.alarms, alarm.clone());
                    });
                    if applied {
                        if ringing.as_deref() == Some(alarm.id.as_str()) {
                            self.stop_ringing();
                        }
                        persist(*self);
                    }
                }
            }
            "alarmDelete" => {
                if let Ok(id) = serde_json::from_value::<String>(envelope.data) {
                    if self.data.with_untracked(|data| {
                        data.ringing_alarm.as_ref().is_some_and(|a| a.id == id)
                    }) {
                        self.stop_ringing();
                    }
                    self.data
                        .update(|data| data.state.alarms.retain(|alarm| alarm.id != id));
                    persist(*self);
                }
            }
            "deviceAdd" | "deviceEdit" => {
                if let Ok(device) = serde_json::from_value::<Device>(envelope.data) {
                    self.data.update(|data| {
                        if let Some(existing) = data
                            .state
                            .devices
                            .iter_mut()
                            .find(|item| item.id == device.id)
                        {
                            *existing = device.clone();
                        } else {
                            data.state.devices.push(device.clone());
                            data.state.viewable_devices.push(device.id.clone());
                        }
                    });
                    persist(*self);
                }
            }
            "deviceDelete" => {
                if let Ok(id) = serde_json::from_value::<String>(envelope.data) {
                    self.data.update(|data| {
                        data.state.devices.retain(|device| device.id != id);
                        data.state.viewable_devices.retain(|item| item != &id);
                        if data.state.current_device.as_deref() == Some(id.as_str()) {
                            data.state.current_device = None;
                        }
                    });
                    persist(*self);
                }
            }
            "userEdit" => {
                if let Ok(user) = serde_json::from_value::<UserInfo>(envelope.data) {
                    self.data.update(|data| data.state.user = user);
                    persist(*self);
                }
            }
            "webColors" => {
                if let Ok(colors) = serde_json::from_value::<UserColors>(envelope.data) {
                    self.data
                        .update(|data| data.state.web_colors = merge_web_colors(colors));
                    persist(*self);
                }
            }
            "timerAdd" | "timerUpdate" | "timerEdit" => {
                if let Ok(timer) = serde_json::from_value::<Timer>(envelope.data) {
                    self.upsert_timer(timer);
                }
            }
            "timerDelete" => {
                if let Ok(id) = serde_json::from_value::<String>(envelope.data) {
                    self.data.update(|data| {
                        data.state.timers.retain(|timer| timer.id != id);
                        data.finished_timers.retain(|timer| timer.id != id);
                    });
                    if self
                        .data
                        .with_untracked(|data| data.finished_timers.is_empty())
                    {
                        stop_audio();
                    }
                    persist(*self);
                }
            }
            _ => {}
        }
    }

    pub fn stopwatch_start(&self) {
        let now = now_ms();
        self.data.update(|data| data.stopwatch.start(now));
    }

    pub fn stopwatch_stop(&self) {
        let now = now_ms();
        self.data.update(|data| data.stopwatch.stop(now));
    }

    pub fn stopwatch_lap(&self) {
        let now = now_ms();
        self.data.update(|data| data.stopwatch.lap(now));
    }

    pub fn stopwatch_reset(&self) {
        self.data.update(|data| data.stopwatch.reset());
    }

    pub fn stopwatch_load(&self, timer: &Timer) {
        self.data.update(|data| data.stopwatch.load(timer));
    }

    fn upsert_timer(&self, timer: Timer) {
        self.data.update(|data| {
            if let Some(existing) = data
                .state
                .timers
                .iter_mut()
                .find(|item| item.id == timer.id)
            {
                *existing = timer.clone();
            } else {
                data.state.timers.push(timer.clone());
            }
        });
        persist(*self);
    }

    pub fn create_timer(&self, mut timer: Timer) {
        timer.title = timer.title.trim().to_owned();
        let store = *self;
        spawn_local(async move {
            match store.client().create_timer(&timer).await {
                Ok(saved) => {
                    store.upsert_timer(saved);
                    store.toast(ToastKind::Success, "Timer", "Timer saved");
                }
                Err(error) => store.toast(
                    ToastKind::Error,
                    "Timer",
                    format!("Could not save timer: {}", error.message),
                ),
            }
        });
    }

    pub fn update_timer(&self, timer: Timer) {
        self.upsert_timer(timer.clone());
        let store = *self;
        spawn_local(async move {
            match store.client().update_timer(&timer).await {
                Ok(saved) => store.upsert_timer(saved),
                Err(error) => store.toast(
                    ToastKind::Error,
                    "Timer",
                    format!("Could not update timer: {}", error.message),
                ),
            }
        });
    }

    pub fn delete_timer(&self, id: String) {
        self.data.update(|data| {
            data.state.timers.retain(|timer| timer.id != id);
            data.finished_timers.retain(|timer| timer.id != id);
        });
        if self
            .data
            .with_untracked(|data| data.finished_timers.is_empty())
        {
            stop_audio();
        }
        persist(*self);
        let store = *self;
        spawn_local(async move {
            if let Err(error) = store.client().delete_timer(&id).await {
                store.toast(
                    ToastKind::Error,
                    "Timer",
                    format!("Could not delete timer: {}", error.message),
                );
            }
        });
    }

    pub fn export_stopwatch_csv(&self) {
        let store = *self;
        let timers = self.data.with_untracked(|data| data.state.timers.clone());
        let csv = untamo_core::domain::stopwatch_csv(&timers);
        spawn_local(async move {
            let content_type = "text/csv";
            let target = match open_save_target("untamo-stopwatch.csv", content_type).await {
                Ok(Some(target)) => target,
                Ok(None) => return,
                Err(error) => {
                    store.toast(
                        ToastKind::Error,
                        "Stopwatch",
                        format!("CSV export failed: {error}"),
                    );
                    return;
                }
            };
            match write_save_target(target, "untamo-stopwatch.csv", content_type, csv.as_bytes())
                .await
            {
                Ok(()) => store.toast(ToastKind::Success, "Stopwatch", "CSV export saved"),
                Err(error) => store.toast(
                    ToastKind::Error,
                    "Stopwatch",
                    format!("CSV export failed: {error}"),
                ),
            }
        });
    }

    pub fn export_stopwatch_xlsx(&self) {
        let store = *self;
        spawn_local(async move {
            let content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
            let target = match open_save_target("untamo-stopwatch.xlsx", content_type).await {
                Ok(Some(target)) => target,
                Ok(None) => return,
                Err(error) => {
                    store.toast(
                        ToastKind::Error,
                        "Stopwatch",
                        format!("XLSX export failed: {error}"),
                    );
                    return;
                }
            };
            match store.client().export_stopwatch_xlsx().await {
                Ok(bytes) => {
                    match write_save_target(target, "untamo-stopwatch.xlsx", content_type, &bytes)
                        .await
                    {
                        Ok(()) => store.toast(ToastKind::Success, "Stopwatch", "XLSX export saved"),
                        Err(error) => store.toast(
                            ToastKind::Error,
                            "Stopwatch",
                            format!("XLSX export failed: {error}"),
                        ),
                    }
                }
                Err(error) => store.toast(
                    ToastKind::Error,
                    "Stopwatch",
                    format!("XLSX export failed: {}", error.message),
                ),
            }
        });
    }

    fn tick_timers(&self) {
        let now = now_ms();
        let due: Vec<String> = self.data.with_untracked(|data| {
            data.state
                .timers
                .iter()
                .filter(|timer| {
                    timer.is_countdown()
                        && timer.running
                        && timer.ends_at > 0
                        && timer.ends_at <= now
                })
                .map(|timer| timer.id.clone())
                .collect()
        });
        if due.is_empty() {
            return;
        }
        let mut finished = Vec::new();
        self.data.update(|data| {
            for timer in &mut data.state.timers {
                if due.contains(&timer.id) && timer.running && timer.ends_at <= now {
                    timer.running = false;
                    timer.remaining_ms = 0;
                    timer.ends_at = 0;
                    timer.updated = now;
                    finished.push(timer.clone());
                }
            }
        });
        let current_device = self
            .data
            .with_untracked(|data| data.state.current_device.clone());
        let mut play_sound = false;
        for timer in finished {
            persist(*self);
            self.update_timer(timer.clone());
            if timer.applies_to(current_device.as_deref()) {
                let title = if timer.title.trim().is_empty() {
                    "Timer".to_owned()
                } else {
                    timer.title.clone()
                };
                self.toast(ToastKind::Info, "Timer", format!("{title} finished"));
                let already_queued = self.data.with_untracked(|data| {
                    data.finished_timers.iter().any(|item| item.id == timer.id)
                });
                if !already_queued {
                    let was_empty = self
                        .data
                        .with_untracked(|data| data.finished_timers.is_empty());
                    self.data
                        .update(|data| data.finished_timers.push(timer.clone()));
                    play_sound |= was_empty;
                }
            }
        }
        if play_sound {
            self.preview_tune("rooster".to_owned());
        }
    }

    pub fn dismiss_finished_timer(&self) {
        self.data.update(|data| {
            if !data.finished_timers.is_empty() {
                data.finished_timers.remove(0);
            }
        });
        if self
            .data
            .with_untracked(|data| data.finished_timers.is_empty())
        {
            stop_audio();
        }
    }

    pub fn restart_finished_timer(&self) {
        let Some(mut timer) = self
            .data
            .with_untracked(|data| data.finished_timers.first().cloned())
        else {
            return;
        };
        let now = now_ms();
        timer.reset_at(now);
        timer.resume_at(now);
        self.data.update(|data| {
            if !data.finished_timers.is_empty() {
                data.finished_timers.remove(0);
            }
        });
        if self
            .data
            .with_untracked(|data| data.finished_timers.is_empty())
        {
            stop_audio();
        }
        self.update_timer(timer);
    }

    fn fast_tick(&self) {
        let active = self.data.with_untracked(|data| {
            data.stopwatch.running
                || data
                    .state
                    .timers
                    .iter()
                    .any(|timer| timer.is_countdown() && timer.running)
                || data.ringing_alarm.is_some()
        });
        if !active {
            return;
        }
        self.fast_now.set(now_ms());
        self.tick_timers();
    }

    fn tick(&self) {
        let now = now_ms();
        self.data.update(|data| data.now = now);
        let needs_refresh = self.data.with_untracked(|data| {
            data.session_status == SessionStatus::Valid
                && !data.state.token.is_empty()
                && data.state.token_time > 0
                && now - data.state.token_time >= 2 * 60 * 60 * 1000
        }) && now - LAST_REFRESH_ATTEMPT_MS.with(|last| last.get()) >= 60_000;
        if needs_refresh {
            self.refresh_session(false);
        }
        if self.data.with_untracked(|data| {
            data.session_status == SessionStatus::Valid && !data.state.token.is_empty()
        }) {
            let now = now_ms();
            if now - LAST_BACKGROUND_REFRESH_MS.with(|last| last.get()) >= 5 * 60 * 1000 {
                LAST_BACKGROUND_REFRESH_MS.with(|last| last.set(now));
                if !BACKGROUND_REFRESHING.with(|flag| flag.get()) {
                    BACKGROUND_REFRESHING.with(|flag| flag.set(true));
                    let store = *self;
                    spawn_local(async move {
                        store.refresh_data_inner(false).await;
                        BACKGROUND_REFRESHING.with(|flag| flag.set(false));
                    });
                }
            }
        } else if self.data.with_untracked(|data| {
            data.session_status == SessionStatus::NotValid && !data.state.token.is_empty()
        }) {
            let now = now_ms();
            if now - LAST_SESSION_RETRY_MS.with(|last| last.get()) >= 30_000 {
                self.background_refresh_now();
            }
        }
        let admin_expired = self.data.with_untracked(|data| {
            !data.admin_token.is_empty() && data.admin_expire > 0 && data.admin_expire <= now
        });
        if admin_expired {
            self.admin_end_session();
            self.toast(ToastKind::Info, "Admin", "Admin session expired");
        }
        let ringing = self.data.with_untracked(|data| data.ringing_alarm.clone());
        if ringing.is_some() {
            return;
        }
        let candidate = self.data.with_untracked(|data| {
            let viewable = &data.state.viewable_devices;
            let current = data.state.current_device.as_deref();
            data.state
                .alarms
                .iter()
                .filter(|alarm| alarm.active)
                .filter(|alarm| {
                    if let Some(current) = current {
                        alarm.devices.contains(&current.to_owned())
                    } else {
                        alarm.devices.iter().any(|id| viewable.contains(id))
                    }
                })
                .filter_map(|alarm| next_due_ms(alarm, now).map(|time| (time, alarm.clone())))
                .filter(|(time, alarm)| !was_rung(&alarm.id, *time))
                .min_by_key(|(time, _)| *time)
        });
        if let Some((due_ms, alarm)) = candidate {
            mark_rung(&alarm.id, due_ms);
            let store = *self;
            let tune = alarm.tune.clone();
            let label = alarm.label.clone();
            let volume = self.data.with_untracked(|data| data.state.volume);
            self.data.update(|data| data.ringing_alarm = Some(alarm));
            self.navigate(Route::PlayAlarm);
            self.toast(ToastKind::Info, label, "Alarm ringing");
            spawn_local(async move {
                let client = store.client();
                let bytes = load_audio_bytes(&client, &tune).await;
                if !bytes.is_empty() {
                    play_audio(&bytes, volume);
                } else {
                    store.toast(
                        ToastKind::Error,
                        "Alarm audio",
                        "Alarm sound is not available offline",
                    );
                }
            });
        }
    }

    pub fn stop_ringing(&self) {
        stop_audio();
        self.data.update(|data| data.ringing_alarm = None);
    }

    pub fn preview_tune(&self, name: String) {
        let store = *self;
        spawn_local(async move {
            let bytes = store.audio_bytes(&name).await;
            if !bytes.is_empty() {
                let volume = store.data.with_untracked(|data| data.state.volume);
                play_audio(&bytes, volume);
            }
        });
    }

    pub fn stop_audio(&self) {
        stop_audio();
    }

    pub async fn audio_bytes(&self, name: &str) -> Vec<u8> {
        let client = self.client();
        load_audio_bytes(&client, name).await
    }

    pub fn refresh_audio_tracks(&self) {
        let store = *self;
        spawn_local(async move {
            if let Ok(tracks) = store.client().audio_list().await {
                store.data.update(|data| data.audio_tracks = tracks);
            }
        });
    }

    pub fn refresh_session(&self, notify: bool) {
        if REFRESHING.with(|flag| *flag.borrow()) {
            return;
        }
        REFRESHING.with(|flag| *flag.borrow_mut() = true);
        LAST_REFRESH_ATTEMPT_MS.with(|last| last.set(now_ms()));
        let store = *self;
        spawn_local(async move {
            let result = store.client().refresh_token().await;
            REFRESHING.with(|flag| *flag.borrow_mut() = false);
            match result {
                Ok(response) => {
                    store.data.update(|data| {
                        data.state.token = response.token;
                        data.state.expire = response.time;
                        data.state.token_time = now_ms();
                        if !response.ws_token.is_empty() {
                            data.state.ws_token = response.ws_token;
                        }
                        if !response.ws_pair.is_empty() {
                            data.state.ws_pair = response.ws_pair;
                        }
                    });
                    persist(store);
                    store.refresh_data().await;
                    store.connect_action_socket();
                    store.update_web_push_auth();
                    if notify {
                        store.toast(ToastKind::Success, "Session", "Session refreshed");
                    }
                }
                Err(error) => {
                    if error.is_unauthorized() {
                        store.clear_session();
                        store.toast(ToastKind::Error, "Session", "Session invalid.");
                        store.navigate(Route::Login);
                    } else if notify {
                        store.toast(
                            ToastKind::Warning,
                            "Session",
                            format!("Failed to update token: {}", error.message),
                        );
                    }
                }
            }
        });
    }

    pub fn force_update(&self) {
        self.refresh_session(true);
    }
}

async fn apply_cached_push_update(store: Store) {
    let Some(win) = window() else {
        return;
    };
    let Ok(caches) = win.caches() else {
        return;
    };
    let open = caches.open("untamo-runtime-v1");
    let Ok(cache_value) = JsFuture::from(open).await else {
        return;
    };
    let Ok(cache) = cache_value.dyn_into::<web_sys::Cache>() else {
        return;
    };
    let match_promise = cache.match_with_str("/__untamo_update");
    let Ok(response_value) = JsFuture::from(match_promise).await else {
        return;
    };
    if response_value.is_null() || response_value.is_undefined() {
        return;
    }
    let Ok(response) = response_value.dyn_into::<web_sys::Response>() else {
        return;
    };
    let Ok(json_promise) = response.json() else {
        return;
    };
    let Ok(json_value) = JsFuture::from(json_promise).await else {
        return;
    };
    let Ok(text) = js_sys::JSON::stringify(&json_value) else {
        return;
    };
    let Some(text) = text.as_string() else {
        return;
    };
    let Ok(payload) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    let stored_token = payload
        .get("token")
        .and_then(|value| value.as_str())
        .unwrap_or_default();
    let current_token = store.data.with_untracked(|data| data.state.token.clone());
    if stored_token.is_empty() || stored_token != current_token {
        return;
    }
    let Some(update_value) = payload.get("update").cloned() else {
        return;
    };
    let Ok(update) = serde_json::from_value::<UpdateResponse>(update_value) else {
        return;
    };
    store.update_state(update);
    let delete = cache.delete_with_str("/__untamo_update");
    let _ = JsFuture::from(delete).await;
}

enum WebPushEnableError {
    Unavailable,
    Message(String),
}

impl From<String> for WebPushEnableError {
    fn from(message: String) -> Self {
        Self::Message(message)
    }
}

fn push_subscription_request(
    subscription: &web_sys::PushSubscription,
) -> Result<PushSubscriptionRequest, WebPushEnableError> {
    let endpoint = subscription.endpoint();
    if endpoint.is_empty() {
        return Err("Browser returned an empty push endpoint".to_owned().into());
    }
    Ok(PushSubscriptionRequest {
        provider: "webpush".to_owned(),
        transport: "webpush".to_owned(),
        endpoint,
        uaid: String::new(),
        channel_id: String::new(),
    })
}

async fn register_existing_push_subscription(
    store: Store,
    existing: JsValue,
) -> Result<(), WebPushEnableError> {
    let client = store.client();
    if client.token.is_empty() {
        return Err("Not signed in".to_owned().into());
    }
    let config = client.push_config().await.map_err(|error| error.message)?;
    if !config.enabled {
        return Err(WebPushEnableError::Unavailable);
    }
    let subscription = existing
        .dyn_into::<web_sys::PushSubscription>()
        .map_err(|_| "Browser returned an invalid push subscription".to_owned())?;
    let request = push_subscription_request(&subscription)?;
    client
        .register_push_subscription(&request)
        .await
        .map_err(|error| error.message)?;
    Ok(())
}

async fn enable_web_push_async(
    store: Store,
    permission_promise: Option<js_sys::Promise>,
) -> Result<(), WebPushEnableError> {
    use base64::Engine as _;

    if !web_push_supported() {
        return Err("Push is not supported in this browser".to_owned().into());
    }
    if let Some(promise) = permission_promise {
        JsFuture::from(promise)
            .await
            .map_err(|error| crate::api::js_error(&error))?;
    }
    let permission = web_sys::Notification::permission();
    if permission != web_sys::NotificationPermission::Granted {
        return Err("Notification permission was denied".to_owned().into());
    }

    let client = store.client();
    let config = client.push_config().await.map_err(|error| error.message)?;
    if !config.enabled {
        return Err(WebPushEnableError::Unavailable);
    }
    let Some(vapid_public_key) = config.vapid_public_key else {
        return Err("Server push has no VAPID public key".to_owned().into());
    };

    let container =
        service_worker_container().ok_or_else(|| "Service workers are unavailable".to_owned())?;
    let ready = container
        .ready()
        .map_err(|error| crate::api::js_error(&error))?;
    let value = JsFuture::from(ready)
        .await
        .map_err(|error| crate::api::js_error(&error))?;
    let registration = value
        .dyn_into::<web_sys::ServiceWorkerRegistration>()
        .map_err(|_| "Service worker registration is unavailable".to_owned())?;
    let manager = registration
        .push_manager()
        .map_err(|error| crate::api::js_error(&error))?;
    let existing_promise = manager
        .get_subscription()
        .map_err(|error| crate::api::js_error(&error))?;
    let existing = JsFuture::from(existing_promise)
        .await
        .map_err(|error| crate::api::js_error(&error))?;
    let subscription = if !existing.is_null() && !existing.is_undefined() {
        existing
            .dyn_into::<web_sys::PushSubscription>()
            .map_err(|_| "Browser returned an invalid push subscription".to_owned())?
    } else {
        let key_bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(vapid_public_key.trim().trim_end_matches('='))
            .map_err(|_| "Server VAPID public key is invalid".to_owned())?;
        let key = Uint8Array::from(key_bytes.as_slice());
        let options = web_sys::PushSubscriptionOptionsInit::new();
        options.set_user_visible_only(true);
        options.set_application_server_key_opt_u8_array(Some(&key));
        let promise = manager
            .subscribe_with_options(&options)
            .map_err(|error| crate::api::js_error(&error))?;
        let value = JsFuture::from(promise)
            .await
            .map_err(|error| crate::api::js_error(&error))?;
        value
            .dyn_into::<web_sys::PushSubscription>()
            .map_err(|_| "Browser returned an invalid push subscription".to_owned())?
    };
    let request = push_subscription_request(&subscription)?;
    client
        .register_push_subscription(&request)
        .await
        .map_err(|error| error.message)?;
    Ok(())
}

fn play_audio(bytes: &[u8], volume: f64) {
    use base64::Engine as _;
    stop_audio();
    let Ok(audio) = HtmlAudioElement::new() else {
        return;
    };
    let src = format!(
        "data:audio/wav;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    );
    audio.set_src(&src);
    audio.set_loop(true);
    audio.set_volume(volume.clamp(0.0, 1.0));
    let _ = audio.play();
    AUDIO.with(|slot| *slot.borrow_mut() = Some(audio));
}

fn stop_audio() {
    AUDIO.with(|slot| {
        if let Some(audio) = slot.borrow_mut().take() {
            let _ = audio.pause();
            audio.set_src("");
        }
    });
}

pub fn map_devices(devices: &[Device], ids: &[String]) -> String {
    devices
        .iter()
        .filter(|device| ids.contains(&device.id))
        .map(|device| device.device_name.clone())
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn alarm_weekday_label(alarm: &Alarm) -> String {
    use untamo_core::domain::alarm_time::weekday_display;
    if alarm.occurrence == AlarmCases::Weekly || alarm.occurrence == AlarmCases::Daily {
        let days = if alarm.occurrence == AlarmCases::Daily {
            127
        } else {
            alarm.weekdays
        };
        let formatted = weekday_display(days, alarm.date);
        if formatted.is_empty() {
            "—".to_owned()
        } else {
            formatted
        }
    } else {
        let date = format!(
            "{:04}-{:02}-{:02}",
            alarm.date[0], alarm.date[1], alarm.date[2]
        );
        let weekday = weekday_display(0, alarm.date);
        if weekday.is_empty() {
            date
        } else {
            format!("{date} {weekday}")
        }
    }
}

pub fn alarm_time_label(alarm: &Alarm, clock24: bool) -> String {
    if clock24 {
        format!("{:02}:{:02}", alarm.time[0], alarm.time[1])
    } else {
        let (time, suffix) = untamo_core::domain::formatting::time24h_to_time12h(alarm.time);
        format!("{:02}:{:02} {}", time[0], time[1], suffix)
    }
}

pub fn sorted_visible_alarms(state: &WebState) -> Vec<Alarm> {
    let mut alarms: Vec<Alarm> = state
        .alarms
        .iter()
        .filter(|alarm| {
            alarm
                .devices
                .iter()
                .any(|device| state.viewable_devices.contains(device))
        })
        .cloned()
        .collect();
    alarms.sort_by_key(|alarm| {
        time_for_next_alarm(alarm)
            .map(|time| time.timestamp_millis())
            .unwrap_or(i64::MAX)
    });
    alarms
}

pub fn format_countdown(target_ms: i64, now: i64) -> String {
    let remaining = (target_ms - now).max(0) / 1000;
    let days = remaining / 86400;
    let hours = (remaining % 86400) / 3600;
    let minutes = (remaining % 3600) / 60;
    let seconds = remaining % 60;
    if days > 0 {
        format!("{days}d {hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    }
}

pub fn init_browser_navigation(store: Store) {
    if let Some(win) = window() {
        let callback = Closure::<dyn FnMut()>::new(move || {
            let path = window()
                .and_then(|w| w.location().pathname().ok())
                .unwrap_or_default();
            let requested = Route::from_path(&path);
            let token_empty = store
                .data
                .with_untracked(|data| data.state.token.is_empty());
            let guarded = if token_empty && route_requires_session(requested) {
                Route::Login
            } else {
                requested
            };
            store.modal.set(None);
            store.alarm_pop_open.set(false);
            if guarded != requested
                && let Some(window) = window()
                && let Ok(history) = window.history()
            {
                let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(guarded.path()));
            }
            store.route.set(guarded);
            if let Some(window) = window() {
                window.scroll_to_with_x_and_y(0.0, 0.0);
            }
        });
        let _ = win.add_event_listener_with_callback("popstate", callback.as_ref().unchecked_ref());
        callback.forget();
        let key_callback = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
            move |event: web_sys::KeyboardEvent| {
                if event.key() != "Escape" {
                    return;
                }
                if store.modal.get_untracked().is_some() {
                    store.modal.set(None);
                    event.prevent_default();
                } else if store.alarm_pop_open.get_untracked() {
                    store.alarm_pop_open.set(false);
                    event.prevent_default();
                }
            },
        );
        let _ =
            win.add_event_listener_with_callback("keydown", key_callback.as_ref().unchecked_ref());
        key_callback.forget();
    }
}
