use leptos::prelude::*;
use serde::{Deserialize, Serialize};
use untamo_core::models::*;

use super::util::{default_address, generate_fingerprint, websocket_base};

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
    #[cfg(feature = "admin")]
    Admin,
    #[cfg(feature = "admin")]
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
            #[cfg(feature = "admin")]
            Self::Admin => "/admin",
            #[cfg(feature = "admin")]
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
            #[cfg(feature = "admin")]
            "admin" => Self::Admin,
            #[cfg(feature = "admin")]
            "owner" => Self::Owner,
            #[cfg(not(feature = "admin"))]
            "admin" | "owner" => Self::Clueless,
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
    #[cfg(feature = "admin")]
    AdminLogin,
    UserMenu,
    #[cfg(feature = "admin")]
    AdminConfirm(AdminAction, AdminUser),
    ForgotPassword,
    ResendActivation,
    QrLogin,
    QrPairing,
    Task,
    #[cfg(feature = "admin")]
    AdminPop,
    ChangeAlarmColors,
}

#[cfg(feature = "admin")]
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
pub(super) struct StoredEnvelope {
    #[serde(default)]
    pub(super) state: WebState,
    #[serde(default)]
    pub(super) version: u32,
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
    #[cfg(feature = "admin")]
    pub admin_token: String,
    #[cfg(feature = "admin")]
    pub admin_expire: i64,
    #[cfg(feature = "admin")]
    pub admin_users: Vec<AdminUser>,
    #[cfg(feature = "admin")]
    pub admin_quotas: QuotaSettings,
    #[cfg(feature = "admin")]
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
