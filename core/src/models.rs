use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
#[cfg(feature = "native")]
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ColorMode {
    pub const ALL: [ColorMode; 3] = [ColorMode::System, ColorMode::Light, ColorMode::Dark];

    pub fn as_str(self) -> &'static str {
        match self {
            ColorMode::System => "system",
            ColorMode::Light => "light",
            ColorMode::Dark => "dark",
        }
    }
}

impl fmt::Display for ColorMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ColorMode {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "system" => Ok(Self::System),
            "light" => Ok(Self::Light),
            "dark" => Ok(Self::Dark),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionStatus {
    #[default]
    Unknown,
    Validating,
    Valid,
    #[serde(rename = "not-valid")]
    NotValid,
    Activate,
    Guest,
}

impl SessionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            SessionStatus::Unknown => "unknown",
            SessionStatus::Validating => "validating",
            SessionStatus::Valid => "valid",
            SessionStatus::NotValid => "not-valid",
            SessionStatus::Activate => "activate",
            SessionStatus::Guest => "guest",
        }
    }
}

impl fmt::Display for SessionStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UserInfo {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub user: String,
    pub email: String,
    pub screen_name: String,
    pub first_name: String,
    pub last_name: String,
    pub admin: bool,
    pub owner: bool,
    pub active: bool,
}

impl UserInfo {
    pub fn initials(&self) -> String {
        if self.screen_name.trim().is_empty() {
            return "?".to_owned();
        }
        self.screen_name
            .split_whitespace()
            .filter_map(|part| part.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase()
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginResponse {
    pub token: String,
    #[serde(default)]
    pub ws_token: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub screen_name: String,
    #[serde(default)]
    pub first_name: String,
    #[serde(default)]
    pub last_name: String,
    #[serde(default)]
    pub admin: bool,
    #[serde(default)]
    pub owner: bool,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub time: i64,
    #[serde(default)]
    pub ws_pair: String,
}

impl LoginResponse {
    pub fn user_info(&self) -> UserInfo {
        UserInfo {
            user: String::new(),
            email: self.email.clone(),
            screen_name: self.screen_name.clone(),
            first_name: self.first_name.clone(),
            last_name: self.last_name.clone(),
            admin: self.admin,
            owner: self.owner,
            active: self.active,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct RefreshTokenResponse {
    pub token: String,
    pub time: i64,
    #[serde(rename = "wsToken", default)]
    pub ws_token: String,
    #[serde(rename = "wsPair", default)]
    pub ws_pair: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
    #[serde(rename = "firstName")]
    pub first_name: String,
    #[serde(rename = "lastName")]
    pub last_name: String,
    pub question: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterCheckResponse {
    #[serde(default)]
    pub form_pass: bool,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub guesses: f64,
    #[serde(default)]
    pub score: u8,
    #[serde(default)]
    pub server_minimum: f64,
    #[serde(default)]
    pub feed_back: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ActivationRequest {
    pub verification: String,
    pub accepted: bool,
    pub captcha: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetPasswordRequest {
    pub password_reset_token: String,
    pub email: String,
    pub password: String,
    pub confirm_password: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct QrTokenRequest {
    #[serde(rename = "qrToken")]
    pub qr_token: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct QrTokenResponse {
    #[serde(rename = "qrToken", default)]
    pub qr_token: String,
    #[serde(default)]
    pub server: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimerKind {
    #[default]
    Stopwatch,
    Countdown,
}

impl TimerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stopwatch => "stopwatch",
            Self::Countdown => "countdown",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Timer {
    pub id: String,
    pub title: String,
    pub laps: Vec<u64>,
    pub created: i64,
    pub kind: TimerKind,
    pub duration_ms: u64,
    pub remaining_ms: u64,
    pub running: bool,
    pub ends_at: i64,
    pub updated: i64,
    #[serde(default)]
    pub devices: Vec<String>,
}

impl Timer {
    pub fn new_stopwatch(title: impl Into<String>, laps: Vec<u64>, now_ms: i64) -> Self {
        Self {
            title: title.into(),
            laps,
            created: now_ms,
            updated: now_ms,
            kind: TimerKind::Stopwatch,
            ..Self::default()
        }
    }

    pub fn new_countdown(
        title: impl Into<String>,
        duration_ms: u64,
        running: bool,
        now_ms: i64,
    ) -> Self {
        Self {
            title: title.into(),
            created: now_ms,
            updated: now_ms,
            kind: TimerKind::Countdown,
            duration_ms,
            remaining_ms: duration_ms,
            running,
            ends_at: if running {
                now_ms.saturating_add(duration_ms as i64)
            } else {
                0
            },
            ..Self::default()
        }
    }

    pub fn is_countdown(&self) -> bool {
        self.kind == TimerKind::Countdown
    }

    pub fn applies_to(&self, current_device: Option<&str>) -> bool {
        self.devices.is_empty()
            || current_device.is_some_and(|id| self.devices.iter().any(|device| device == id))
    }

    pub fn remaining_at(&self, now_ms: i64) -> u64 {
        if !self.is_countdown() {
            return 0;
        }
        if self.running {
            self.ends_at.saturating_sub(now_ms).max(0) as u64
        } else {
            self.remaining_ms
        }
    }

    pub fn pause_at(&mut self, now_ms: i64) {
        if !self.is_countdown() {
            return;
        }
        self.remaining_ms = self.remaining_at(now_ms).min(self.duration_ms);
        self.running = false;
        self.ends_at = 0;
        self.updated = now_ms;
    }

    pub fn resume_at(&mut self, now_ms: i64) {
        if !self.is_countdown() || self.remaining_ms == 0 {
            return;
        }
        self.running = true;
        self.ends_at = now_ms.saturating_add(self.remaining_ms as i64);
        self.updated = now_ms;
    }

    pub fn reset_at(&mut self, now_ms: i64) {
        if !self.is_countdown() {
            return;
        }
        self.running = false;
        self.remaining_ms = self.duration_ms;
        self.ends_at = 0;
        self.updated = now_ms;
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateResponse {
    #[serde(default)]
    pub user: UserInfo,
    #[serde(default)]
    pub alarms: Vec<Alarm>,
    #[serde(default)]
    pub devices: Vec<Device>,
    #[serde(default)]
    pub timers: Vec<Timer>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceType {
    #[default]
    Browser,
    IoT,
    Phone,
    Tablet,
    Desktop,
    Other,
}

impl DeviceType {
    pub const ALL: [DeviceType; 6] = [
        DeviceType::Browser,
        DeviceType::IoT,
        DeviceType::Phone,
        DeviceType::Tablet,
        DeviceType::Desktop,
        DeviceType::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            DeviceType::Browser => "Browser",
            DeviceType::IoT => "IoT",
            DeviceType::Phone => "Phone",
            DeviceType::Tablet => "Tablet",
            DeviceType::Desktop => "Desktop",
            DeviceType::Other => "Other",
        }
    }
}

impl fmt::Display for DeviceType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DeviceType {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "Browser" => Ok(Self::Browser),
            "IoT" => Ok(Self::IoT),
            "Phone" => Ok(Self::Phone),
            "Tablet" => Ok(Self::Tablet),
            "Desktop" => Ok(Self::Desktop),
            "Other" => Ok(Self::Other),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Device {
    pub id: String,
    #[serde(rename = "deviceName")]
    pub device_name: String,
    #[serde(rename = "type")]
    pub device_type: DeviceType,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DevicePayload {
    pub id: String,
    #[serde(rename = "deviceName")]
    pub device_name: String,
    #[serde(rename = "type")]
    pub device_type: DeviceType,
}

impl DevicePayload {
    pub fn from_device(device: &Device) -> Self {
        Self {
            id: device.id.clone(),
            device_name: device.device_name.clone(),
            device_type: device.device_type,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlarmCases {
    #[default]
    Once,
    Daily,
    Weekly,
    Yearly,
}

impl AlarmCases {
    pub const ALL: [AlarmCases; 4] = [
        AlarmCases::Once,
        AlarmCases::Daily,
        AlarmCases::Weekly,
        AlarmCases::Yearly,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            AlarmCases::Once => "once",
            AlarmCases::Daily => "daily",
            AlarmCases::Weekly => "weekly",
            AlarmCases::Yearly => "yearly",
        }
    }
}

impl fmt::Display for AlarmCases {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for AlarmCases {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "once" => Ok(Self::Once),
            "daily" => Ok(Self::Daily),
            "weekly" => Ok(Self::Weekly),
            "yearly" => Ok(Self::Yearly),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Alarm {
    pub id: String,
    pub occurrence: AlarmCases,
    pub time: [u8; 2],
    pub weekdays: u8,
    pub date: [u16; 3],
    pub label: String,
    pub devices: Vec<String>,
    pub snooze: Vec<i64>,
    pub tune: String,
    pub active: bool,
    pub modified: i64,
    pub fingerprint: String,
    pub close_task: bool,
    #[serde(default)]
    pub offline: bool,
}

impl Alarm {
    pub fn new_draft(current_device: Option<&str>, now: chrono::DateTime<chrono::Local>) -> Self {
        use chrono::{Datelike, Timelike};
        let target = now + chrono::Duration::hours(2);
        let weekday_index = now.weekday().num_days_from_monday(); // 0 = Monday
        Self {
            id: String::new(),
            occurrence: AlarmCases::Weekly,
            time: [target.hour() as u8, target.minute() as u8],
            weekdays: 1u8 << weekday_index,
            date: [now.year() as u16, now.month() as u16, now.day() as u16],
            label: "Alarm".to_owned(),
            devices: current_device
                .map(|id| vec![id.to_owned()])
                .unwrap_or_default(),
            snooze: vec![0],
            tune: "rooster".to_owned(),
            active: true,
            modified: 0,
            fingerprint: String::new(),
            close_task: false,
            offline: false,
        }
    }

    pub fn normalize_for_save(&mut self) {
        match self.occurrence {
            AlarmCases::Weekly => self.date = [0, 0, 0],
            AlarmCases::Daily => {
                self.date = [0, 0, 0];
                self.weekdays = 0;
            }
            AlarmCases::Once | AlarmCases::Yearly => self.weekdays = 0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CardColors {
    pub inactive: String,
    pub even: String,
    pub odd: String,
    pub background: String,
}

impl CardColors {
    pub fn get(&self, key: &str) -> &str {
        match key {
            "inactive" => &self.inactive,
            "even" => &self.even,
            "odd" => &self.odd,
            "background" => &self.background,
            _ => "",
        }
    }
}

pub type UserColors = BTreeMap<String, CardColors>;

pub fn default_card_light() -> CardColors {
    CardColors {
        inactive: "#ececec".to_owned(),
        even: "#c4ffff".to_owned(),
        odd: "#ffff9d".to_owned(),
        background: "#ffffff".to_owned(),
    }
}

pub fn default_card_dark() -> CardColors {
    CardColors {
        inactive: "#717171".to_owned(),
        even: "#00e7e7".to_owned(),
        odd: "#ea9200".to_owned(),
        background: "#000000".to_owned(),
    }
}

pub fn default_web_colors() -> UserColors {
    let mut colors = UserColors::new();
    colors.insert("Light".to_owned(), default_card_light());
    colors.insert("Dark".to_owned(), default_card_dark());
    colors
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloseTask {
    #[default]
    Obey,
    Ignore,
    Force,
}

impl CloseTask {
    pub const ALL: [CloseTask; 3] = [CloseTask::Obey, CloseTask::Ignore, CloseTask::Force];

    pub fn as_str(self) -> &'static str {
        match self {
            CloseTask::Obey => "obey",
            CloseTask::Ignore => "ignore",
            CloseTask::Force => "force",
        }
    }
}

impl fmt::Display for CloseTask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CloseTask {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "obey" => Ok(Self::Obey),
            "ignore" => Ok(Self::Ignore),
            "force" => Ok(Self::Force),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotificationType {
    #[default]
    Desktop,
    Toast,
    Both,
    None,
}

impl NotificationType {
    pub const ALL: [NotificationType; 4] = [
        NotificationType::Desktop,
        NotificationType::Toast,
        NotificationType::Both,
        NotificationType::None,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            NotificationType::Desktop => "desktop",
            NotificationType::Toast => "toast",
            NotificationType::Both => "both",
            NotificationType::None => "none",
        }
    }
}

impl fmt::Display for NotificationType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for NotificationType {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "desktop" => Ok(Self::Desktop),
            "toast" => Ok(Self::Toast),
            "both" => Ok(Self::Both),
            "none" => Ok(Self::None),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EditUserRequest {
    pub email: String,
    pub first_name: String,
    pub last_name: String,
    pub screen_name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub password: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change_password: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ApiMessage {
    #[serde(default)]
    pub message: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OwnerConfig {
    pub owner_id: String,
    pub email: String,
    pub email_identity: String,
    pub password: String,
    pub email_port: u16,
    pub email_server: String,
    pub email_plain_auth: bool,
    pub activate_auto: bool,
    pub activate_email: bool,
    pub session_length: i64,
    pub database_path: String,
    pub database_type: String,
    pub database_auth_configured: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QuotaSettings {
    pub max_alarms_per_user: u32,
    pub max_devices_per_user: u32,
    pub max_timers_per_user: u32,
}

impl Default for QuotaSettings {
    fn default() -> Self {
        Self {
            max_alarms_per_user: 100,
            max_devices_per_user: 32,
            max_timers_per_user: 100,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct AdminLoginResponse {
    #[serde(rename = "adminToken", default)]
    pub admin_token: String,
    #[serde(default)]
    pub time: i64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct WsTokenResponse {
    #[serde(rename = "wsToken", default)]
    pub ws_token: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct AdminUser {
    pub user: String,
    pub email: String,
    pub active: bool,
    pub admin: bool,
    pub owner: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct AdminUserUpdate {
    pub active: bool,
    pub admin: bool,
}

/// Raw websocket broadcast envelope used by `/action/{token}`.
#[cfg(feature = "native")]
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ActionEnvelope {
    #[serde(rename = "type")]
    pub kind: String,
    pub data: Value,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ErrorBody {
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PushConfig {
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint_base: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vapid_public_key: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PushSubscriptionRequest {
    pub provider: String,
    pub transport: String,
    pub endpoint: String,
    pub uaid: String,
    #[serde(rename = "channelID")]
    pub channel_id: String,
}

pub const QR_LOGIN_PAYLOAD_PREFIX: &str = "c";

/// Pairing/login payload encoded into the QR code. The CBOR message is prefixed
/// with `c` and wrapped in URL-safe, unpadded base64 so QR scanners can return
/// it as text. Legacy JSON payloads use a `j` prefix.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QrLoginPayload {
    pub token: String,
    pub server: String,
}

impl QrLoginPayload {
    pub fn encode(&self) -> Option<String> {
        let mut bytes = Vec::new();
        ciborium::into_writer(self, &mut bytes).ok()?;
        Some(format!(
            "{QR_LOGIN_PAYLOAD_PREFIX}{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
        ))
    }

    pub fn decode(payload: &str) -> Option<Self> {
        let encoded = payload.trim().strip_prefix(QR_LOGIN_PAYLOAD_PREFIX)?;
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(encoded)
            .ok()?;
        ciborium::from_reader(bytes.as_slice()).ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioFormat {
    Opus,
    Flac,
    Wav,
}

impl AudioFormat {
    pub const ALL: [Self; 3] = [Self::Opus, Self::Flac, Self::Wav];

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Opus => "opus",
            Self::Flac => "flac",
            Self::Wav => "wav",
        }
    }

    pub const fn playback_mime_type(self) -> &'static str {
        match self {
            Self::Opus => "audio/ogg",
            Self::Flac => "audio/flac",
            Self::Wav => "audio/wav",
        }
    }

    pub const fn web_can_play_type(self) -> &'static str {
        match self {
            Self::Opus => "audio/ogg; codecs=\"opus\"",
            Self::Flac => "audio/flac",
            Self::Wav => "audio/wav",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AudioFormat, QR_LOGIN_PAYLOAD_PREFIX, QrLoginPayload};

    #[test]
    fn qr_login_payload_roundtrips_cbor_text_envelope() {
        let payload = QrLoginPayload {
            token: "qr-token".to_owned(),
            server: "https://untamo.example".to_owned(),
        };
        let encoded = payload.encode().expect("encode QR payload");
        assert!(encoded.starts_with(QR_LOGIN_PAYLOAD_PREFIX));
        assert!(!encoded.contains('{'));
        assert_eq!(QrLoginPayload::decode(&encoded), Some(payload));
        assert_eq!(QrLoginPayload::decode("raw-token"), None);
        assert_eq!(QrLoginPayload::decode("cnot-base64!"), None);
    }

    #[test]
    fn audio_formats_expose_extensions_and_mime_types() {
        assert_eq!(AudioFormat::Opus.extension(), "opus");
        assert_eq!(AudioFormat::Flac.extension(), "flac");
        assert_eq!(AudioFormat::Wav.extension(), "wav");
        assert_eq!(AudioFormat::Opus.playback_mime_type(), "audio/ogg");
        assert_eq!(AudioFormat::Flac.playback_mime_type(), "audio/flac");
        assert_eq!(AudioFormat::Wav.playback_mime_type(), "audio/wav");
        assert!(AudioFormat::Opus.web_can_play_type().contains("opus"));
    }
}
