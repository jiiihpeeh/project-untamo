use std::time::Instant;

use untamo_core::models::*;

use super::color_picker::PickerState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Login,
    Register,
    Welcome,
    Alarms,
    Stopwatch,
    Timers,
    Activate,
    Admin,
    Owner,
    ResetPassword,
    PlayAlarm,
    Clueless,
}

impl Route {
    pub fn path(self) -> &'static str {
        match self {
            Route::Login => "/login",
            Route::Register => "/register",
            Route::Welcome => "/welcome",
            Route::Alarms => "/alarms",
            Route::Stopwatch => "/stopwatch",
            Route::Timers => "/timers",
            Route::Activate => "/activate",
            Route::Admin => "/admin",
            Route::Owner => "/owner",
            Route::ResetPassword => "/reset-password",
            Route::PlayAlarm => "/play-alarm",
            Route::Clueless => "/clueless",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
    Warning,
    Info,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub description: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, Default)]
pub struct LoginUi {
    pub email: String,
    pub password: String,
}

#[derive(Clone, Debug, Default)]
pub struct RegisterUi {
    pub first_name: String,
    pub last_name: String,
    pub email: String,
    pub password: String,
    pub confirm_password: String,
    pub question: String,
    pub form_pass: bool,
    pub feedback: Vec<String>,
    pub checking: bool,
    pub check_seq: u64,
    pub last_check_key: String,
}

#[derive(Clone, Debug, Default)]
pub struct ActivateUi {
    pub verification: String,
    pub captcha: String,
    pub captcha_image: Vec<u8>,
    pub captcha_loaded: bool,
    pub fetching_captcha: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ResetUi {
    pub email: String,
    pub password: String,
    pub confirm_password: String,
    pub token: String,
}

#[derive(Clone, Debug, Default)]
pub struct ServerUi {
    pub address: String,
    pub testing: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ForgotUi {
    pub email: String,
}

#[derive(Clone, Debug, Default)]
pub struct ResendUi {
    pub email: String,
}

#[derive(Clone, Debug, Default)]
pub struct DeviceEditorUi {
    pub open: bool,
    pub editing_id: Option<String>,
    pub name: String,
    pub device_type: DeviceType,
}

#[derive(Clone, Debug, Default)]
pub struct DeleteDeviceUi {
    pub open: bool,
    pub id: Option<String>,
}

/// One accepted mouse-wheel step for the alarm editor time field.
///
/// Mirrors the reference `TimeSelector` wheel behaviour: events are debounced
/// to at most one every 20 ms, and rapid events within a rolling 150 ms window
/// escalate the step size (3x after 4 previous events, 4x after 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeWheelStep {
    pub decrease: bool,
    pub multiplier: i32,
}

#[derive(Clone, Debug, Default)]
pub struct TimeWheelState {
    last_input_ms: Option<f64>,
    recent_ms: Vec<f64>,
}

impl TimeWheelState {
    /// Feed one raw wheel event. `delta_y` is in egui's scroll convention
    /// (positive = wheel up / content moving down), the inverse of DOM
    /// `deltaY`; the reference decreases the time when DOM `deltaY > 0`.
    pub fn on_wheel(&mut self, now_secs: f64, delta_y: f32) -> Option<TimeWheelStep> {
        self.on_wheel_ms(now_secs * 1000.0, delta_y)
    }

    /// Feed all raw wheel events collected in one egui frame. egui does not
    /// attach per-event timestamps, so spread a multi-event frame over the
    /// reference's minimum 20 ms event spacing ending at the frame time. This
    /// keeps a burst delivered while a frame was rendering from collapsing
    /// into a single debounced step.
    pub fn on_wheels(&mut self, now_secs: f64, deltas: &[f32]) -> Vec<TimeWheelStep> {
        let filtered: Vec<f32> = deltas
            .iter()
            .copied()
            .filter(|delta| *delta != 0.0)
            .collect();
        if filtered.is_empty() {
            return Vec::new();
        }
        let frame_ms = now_secs * 1000.0;
        let count = filtered.len();
        let mut steps = Vec::new();
        for (index, delta_y) in filtered.into_iter().enumerate() {
            let back = (count - 1 - index) as f64 * 20.0;
            if let Some(step) = self.on_wheel_ms((frame_ms - back).max(0.0), delta_y) {
                steps.push(step);
            }
        }
        steps
    }

    fn on_wheel_ms(&mut self, now_ms: f64, delta_y: f32) -> Option<TimeWheelStep> {
        if delta_y == 0.0 {
            return None;
        }
        if let Some(last) = self.last_input_ms
            && now_ms - last < 20.0 - 1e-6
        {
            return None;
        }
        self.last_input_ms = Some(now_ms);
        self.recent_ms.retain(|time| now_ms - *time < 150.0);
        let previous = self.recent_ms.len();
        self.recent_ms.push(now_ms);
        let multiplier = if previous > 4 {
            4
        } else if previous > 3 {
            3
        } else {
            1
        };
        Some(TimeWheelStep {
            decrease: delta_y < 0.0,
            multiplier,
        })
    }
}

/// Apply an accepted wheel step to a 24h `[hour, minute]` pair. The reference
/// left half steps hours (60 minutes) and the right half steps minutes, with
/// wrap-around through local midnight.
pub fn apply_time_wheel_step(time: &mut [u8; 2], on_hours: bool, step: TimeWheelStep) {
    let unit = if on_hours { 60 } else { 1 };
    let delta = unit * step.multiplier;
    let current = time[0] as i32 * 60 + time[1] as i32;
    let next = if step.decrease {
        current - delta
    } else {
        current + delta
    }
    .rem_euclid(24 * 60);
    time[0] = (next / 60) as u8;
    time[1] = (next % 60) as u8;
}

#[derive(Clone, Debug, Default)]
pub struct AlarmEditorUi {
    pub open: bool,
    pub editing_id: Option<String>,
    pub alarm: Alarm,
    pub date_text: String,
    pub timepicker_open: bool,
    pub picker_hours: f32,
    pub picker_minutes: f32,
    pub time_wheel: TimeWheelState,
}

impl AlarmEditorUi {
    pub fn for_alarm(editing_id: Option<String>, alarm: Alarm) -> Self {
        let date_text = untamo_core::domain::stringify_date_arr(alarm.date);
        Self {
            open: true,
            editing_id,
            alarm,
            date_text,
            timepicker_open: false,
            picker_hours: 0.0,
            picker_minutes: 0.0,
            time_wheel: TimeWheelState::default(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct DeleteAlarmUi {
    pub open: bool,
    pub id: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ProfileUi {
    pub open: bool,
    pub screen_name: String,
    pub first_name: String,
    pub last_name: String,
    pub email: String,
    pub password: String,
    pub change_password: String,
    pub confirm_password: String,
    pub change_password_enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SettingsUi {
    pub show: bool,
    pub dialog_size: u8,
    pub push: PushUi,
    pub last_permission_poll_ms: i64,
}

#[derive(Clone, Debug, Default)]
pub struct PushUi {
    pub config_loading: bool,
    pub config_loaded: bool,
    pub config: Option<PushConfig>,
    pub config_error: Option<String>,
    pub android: Option<AndroidPushStatus>,
    pub last_status_poll_ms: i64,
}

#[derive(Clone, Debug, Default)]
pub struct StopwatchUi {
    pub running: bool,
    pub started_at: Option<Instant>,
    pub elapsed_ms: u64,
    pub laps: Vec<u64>,
    pub title: String,
    pub export_modal_open: bool,
}

impl StopwatchUi {
    pub fn elapsed_ms(&self) -> u64 {
        self.elapsed_ms
            + self
                .started_at
                .map(|started| started.elapsed().as_millis() as u64)
                .unwrap_or(0)
    }

    pub fn start(&mut self) {
        if !self.running {
            self.running = true;
            self.started_at = Some(Instant::now());
        }
    }

    pub fn stop(&mut self) {
        if self.running {
            self.elapsed_ms = self.elapsed_ms();
            self.running = false;
            self.started_at = None;
        }
    }

    pub fn lap(&mut self) {
        let elapsed = self.elapsed_ms();
        if elapsed > 0 {
            self.laps.push(elapsed);
        }
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.started_at = None;
        self.elapsed_ms = 0;
        self.laps.clear();
        self.title.clear();
    }

    pub fn load(&mut self, timer: &Timer) {
        self.running = false;
        self.started_at = None;
        self.elapsed_ms = timer.laps.last().copied().unwrap_or(0);
        self.laps = timer.laps.clone();
        self.title = timer.title.clone();
    }
}

#[derive(Clone, Debug)]
pub struct TimerEditorUi {
    pub title: String,
    pub hours: u64,
    pub minutes: u64,
    pub seconds: u64,
    pub devices: Vec<String>,
    pub devices_initialized: bool,
    pub picker_open: bool,
    pub picker_hours: f32,
    pub picker_minutes: f32,
    pub picker_seconds: f32,
    pub picker_focus: u8,
    pub picker_digits: String,
    pub picker_digits_at: f64,
}

impl Default for TimerEditorUi {
    fn default() -> Self {
        Self {
            title: String::new(),
            hours: 0,
            minutes: 5,
            seconds: 0,
            devices: Vec::new(),
            devices_initialized: false,
            picker_open: false,
            picker_hours: 0.0,
            picker_minutes: 0.0,
            picker_seconds: 0.0,
            picker_focus: 0,
            picker_digits: String::new(),
            picker_digits_at: 0.0,
        }
    }
}

impl TimerEditorUi {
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

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AndroidPushStatus {
    pub available: bool,
    pub enabled: bool,
    pub state: String,
    pub message: String,
    pub last_synced_at: i64,
    pub cleanup_pending: bool,
}

#[derive(Clone)]
pub struct ColorEditorUi {
    pub open: bool,
    pub target: usize,
    pub colors: CardColors,
    pub scheme_name: String,
    pub show_save: bool,
    pub show_load: bool,
    pub picker: PickerState,
}

impl Default for ColorEditorUi {
    fn default() -> Self {
        Self {
            open: false,
            target: 0, // odd
            colors: default_card_light(),
            scheme_name: String::new(),
            show_save: false,
            show_load: false,
            picker: PickerState::default(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct UserMenuUi {
    pub show: bool,
    pub show_about: bool,
    pub show_logout: bool,
    pub show_clear_settings: bool,
    pub show_guest_login_confirm: bool,
    pub show_change_colors: bool,
    pub change_colors_scheme: String,
    pub admin_password: String,
    pub show_admin_login: bool,
    pub admin_error: Option<String>,
    pub admin_pending: bool,
    pub admin_focus: bool,
    pub admin_request_seq: u64,
}

#[derive(Clone, Debug, Default)]
pub struct OwnerUi {
    pub config: Option<OwnerConfig>,
    pub error: Option<String>,
    pub timing: OwnerTiming,
    pub port_text: String,
    pub show_owner_id: bool,
    pub show_password_email: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OwnerTiming {
    pub years: i64,
    pub months: i64,
    pub days: i64,
    pub hours: i64,
    pub minutes: i64,
}

impl OwnerTiming {
    pub fn from_ms(ms: i64) -> Self {
        let years = ms / 31_536_000_000;
        let rem = ms % 31_536_000_000;
        let months = rem / 2_592_000_000;
        let rem = rem % 2_592_000_000;
        let days = rem / 86_400_000;
        let rem = rem % 86_400_000;
        let hours = rem / 3_600_000;
        let rem = rem % 3_600_000;
        let minutes = rem / 60_000;
        Self {
            years,
            months,
            days,
            hours,
            minutes,
        }
    }

    pub fn to_ms(self) -> i64 {
        self.years * 31_536_000_000
            + self.months * 2_592_000_000
            + self.days * 86_400_000
            + self.hours * 3_600_000
            + self.minutes * 60_000
    }
}

#[derive(Clone, Debug, Default)]
pub struct AdminUi {
    pub time: i64,
    pub token: String,
    pub users: Vec<AdminUser>,
    pub users_loaded: bool,
    pub quotas: Option<QuotaSettings>,
    pub quotas_loaded: bool,
    pub max_alarms_text: String,
    pub max_devices_text: String,
    pub max_timers_text: String,
    pub confirm: Option<AdminConfirm>,
    pub show_pop: bool,
}

#[derive(Clone, Debug)]
pub enum AdminConfirm {
    Delete(String),
    ToggleActive(String),
    ToggleAdmin(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmojiTarget {
    AlarmLabel,
    DeviceAddName,
    DeviceEditName,
}

#[derive(Clone, Debug, Default)]
pub struct EmojiUi {
    pub picker_open: bool,
    pub target: Option<EmojiTarget>,
    pub anchor: Option<egui::Rect>,
    pub search: String,
    pub category: usize,
    pub results: Vec<usize>,
    pub results_key: Option<(usize, String)>,
    pub search_request_key: Option<(usize, String)>,
    pub search_request_id: u64,
}

#[derive(Clone, Default)]
pub struct QrUi {
    pub login_open: bool,
    pub login_input: String,
    pub login_error: Option<String>,
    pub pair_open: bool,
    pub token: String,
    pub pair_server: String,
    pub fetching: bool,
    pub last_fetch_ms: i64,
    pub texture: Option<(String, eframe::egui::TextureHandle)>,
    pub camera_generation: u64,
    pub camera_starting: bool,
    pub camera_waiting_permission: bool,
    pub camera_active: bool,
    pub camera_error: Option<String>,
    pub camera_texture: Option<eframe::egui::TextureHandle>,
    pub camera_stop: Option<tokio::sync::watch::Sender<bool>>,
    pub camera_zoom: f32,
    pub camera_zoom_max: f32,
    pub camera_zoom_tx: Option<tokio::sync::watch::Sender<f32>>,
    pub camera_touches: Vec<(u64, egui::Pos2)>,
    pub camera_pinch_distance: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct AlarmPopUi {
    pub show: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TaskUi {
    pub show: bool,
    pub calc: Option<TaskCalc>,
    pub input: String,
    pub status: Option<bool>,
    pub solved_until: Option<i64>,
    pub press_start: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct TaskCalc {
    pub a: i32,
    pub b: i32,
    pub op: char,
    pub result: i32,
}

impl TaskCalc {
    pub fn generate() -> Self {
        let id = uuid::Uuid::new_v4();
        let bytes = id.as_bytes();
        let a = (bytes[0] as i32) % 20;
        let b = (bytes[1] as i32) % 20;
        let (op, result) = match bytes[2] % 3 {
            0 => ('*', a * b),
            1 => ('+', a + b),
            _ => ('-', a - b),
        };
        Self { a, b, op, result }
    }

    pub fn expression(&self) -> String {
        match self.op {
            '*' => format!("{} · {}", self.a, self.b),
            other => format!("{} {} {}", self.a, other, self.b),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RegisterState {
    pub tracks: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_calculation_expression_and_result_match() {
        let multiply = TaskCalc {
            a: 3,
            b: 4,
            op: '*',
            result: 12,
        };
        assert_eq!(multiply.expression(), "3 · 4");
        let subtract = TaskCalc {
            a: 9,
            b: 2,
            op: '-',
            result: 7,
        };
        assert_eq!(subtract.expression(), "9 - 2");
        let add = TaskCalc {
            a: 5,
            b: 6,
            op: '+',
            result: 11,
        };
        assert_eq!(add.expression(), "5 + 6");
        for _ in 0..20 {
            let generated = TaskCalc::generate();
            assert!((0..20).contains(&generated.a));
            assert!((0..20).contains(&generated.b));
            let expected = match generated.op {
                '*' => generated.a * generated.b,
                '+' => generated.a + generated.b,
                _ => generated.a - generated.b,
            };
            assert_eq!(generated.result, expected);
        }
    }

    #[test]
    fn time_wheel_debounces_and_accelerates_like_reference() {
        let mut wheel = TimeWheelState::default();
        // First event accepted; another 10 ms later is debounced.
        let first = wheel.on_wheel(1.0, 1.0).unwrap();
        assert_eq!(
            first,
            TimeWheelStep {
                decrease: false,
                multiplier: 1
            }
        );
        assert!(wheel.on_wheel(1.010, 1.0).is_none());

        // 25 ms apart: 4 previous events still use 1x, the 5th uses 3x,
        // and the 6th (5 previous events within 150 ms) uses 4x.
        let times = [1.025, 1.050, 1.075, 1.100, 1.125, 1.150];
        let multipliers: Vec<i32> = times
            .iter()
            .map(|time| wheel.on_wheel(*time, -1.0).unwrap().multiplier)
            .collect();
        assert_eq!(multipliers, vec![1, 1, 1, 3, 4, 4]);
        assert!(wheel.on_wheel(1.140, -1.0).is_none());

        // Long pause: the rolling 150 ms window has cleared, so it resets.
        let later = wheel.on_wheel(2.0, 1.0).unwrap();
        assert_eq!(
            later,
            TimeWheelStep {
                decrease: false,
                multiplier: 1
            }
        );
    }

    #[test]
    fn time_wheel_batch_spreads_events_at_reference_minimum_spacing() {
        let mut wheel = TimeWheelState::default();
        let steps = wheel.on_wheels(1.0, &[1.0, 1.0, 1.0, 1.0, 1.0, 1.0]);
        let multipliers: Vec<i32> = steps.iter().map(|step| step.multiplier).collect();
        assert_eq!(multipliers, vec![1, 1, 1, 1, 3, 4]);
        assert!(steps.iter().all(|step| !step.decrease));
        // A second frame immediately afterwards is debounced.
        assert!(wheel.on_wheels(1.005, &[1.0]).is_empty());
    }

    #[test]
    fn time_wheel_steps_hours_or_minutes_and_wraps_midnight() {
        let mut time = [10, 30];
        apply_time_wheel_step(
            &mut time,
            false,
            TimeWheelStep {
                decrease: false,
                multiplier: 1,
            },
        );
        assert_eq!(time, [10, 31]);
        apply_time_wheel_step(
            &mut time,
            false,
            TimeWheelStep {
                decrease: true,
                multiplier: 3,
            },
        );
        assert_eq!(time, [10, 28]);
        apply_time_wheel_step(
            &mut time,
            true,
            TimeWheelStep {
                decrease: true,
                multiplier: 1,
            },
        );
        assert_eq!(time, [9, 28]);
        time = [0, 15];
        apply_time_wheel_step(
            &mut time,
            true,
            TimeWheelStep {
                decrease: true,
                multiplier: 1,
            },
        );
        assert_eq!(time, [23, 15]);
        time = [23, 59];
        apply_time_wheel_step(
            &mut time,
            false,
            TimeWheelStep {
                decrease: false,
                multiplier: 4,
            },
        );
        assert_eq!(time, [0, 3]);
        time = [0, 2];
        apply_time_wheel_step(
            &mut time,
            false,
            TimeWheelStep {
                decrease: true,
                multiplier: 4,
            },
        );
        assert_eq!(time, [23, 58]);
    }
}
