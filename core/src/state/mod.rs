use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::models::*;

pub mod storage;
pub use storage::{load_state, save_state, save_state_checked};

#[cfg(not(target_os = "android"))]
pub const DEFAULT_SERVER: &str = "http://localhost:3001";

#[cfg(target_os = "android")]
pub const DEFAULT_SERVER: &str = "http://10.0.2.2:3001";

fn random_alnum(len: usize) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut bytes = vec![0u8; len];
    let _ = getrandom::fill(&mut bytes);
    bytes
        .into_iter()
        .map(|byte| CHARS[(byte as usize) % CHARS.len()] as char)
        .collect()
}

pub fn generate_fingerprint() -> String {
    format!("{}{}", random_alnum(24), Local::now().timestamp_millis())
}

fn websocket_address(server: &str) -> String {
    let server = server.trim_end_matches('/');
    if let Some(rest) = server.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = server.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        server.to_owned()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedState {
    // Alarms / devices (partialized TS store fields)
    pub alarms: Vec<Alarm>,
    pub devices: Vec<Device>,
    pub timers: Vec<Timer>,
    pub viewable_devices: Vec<String>,
    pub current_device: Option<String>,
    // Session
    pub ws_token: String,
    pub token: String,
    pub signed_in: i64,
    pub user: UserInfo,
    pub expire: i64,
    pub token_time: i64,
    pub ws_pair: String,
    pub fingerprint: String,
    pub last_sync_ms: i64,
    // Local guest workspace (usable without signing in)
    pub guest: bool,
    pub guest_device_id: String,
    // Settings
    pub nav_bar_top: bool,
    pub mt: i64,
    pub mb: i64,
    pub height: i64,
    pub card_colors: CardColors,
    pub clock24: bool,
    pub close_task: CloseTask,
    pub snooze_press: i64,
    pub is_light: bool,
    pub volume: f32,
    pub notification_type: NotificationType,
    pub theme: ColorMode,
    pub web_colors: UserColors,
    // Server
    pub address: String,
    pub ws_address: String,
    pub ws_action: String,
    pub ws_register: String,
    pub extended: String,
    #[serde(default)]
    pub revision: u64,
}

impl Default for PersistedState {
    fn default() -> Self {
        let address = DEFAULT_SERVER.to_owned();
        let ws_address = websocket_address(&address);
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
            last_sync_ms: 0,
            guest: false,
            guest_device_id: String::new(),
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
            theme: ColorMode::System,
            web_colors: default_web_colors(),
            ws_action: format!("{ws_address}/action"),
            ws_register: format!("{ws_address}/register-check"),
            ws_address,
            address,
            extended: String::new(),
            revision: 0,
        }
    }
}

impl PersistedState {
    pub fn set_address(&mut self, address: impl Into<String>) {
        self.address = address.into().trim().trim_end_matches('/').to_owned();
        let ws_address = websocket_address(&self.address);
        self.ws_action = format!("{ws_address}/action");
        self.ws_register = format!("{ws_address}/register-check");
        self.ws_address = ws_address;
    }

    pub fn set_nav_bar_top(&mut self, top: bool) {
        self.nav_bar_top = top;
        if top {
            self.mt = self.height;
            self.mb = 0;
        } else {
            self.mt = 0;
            self.mb = self.height;
        }
    }

    pub fn set_panel_size(&mut self, size: i64) {
        let size = size.clamp(25, 80);
        self.height = size;
        if self.mt > 0 {
            self.mt = size;
        }
        if self.mb > 0 {
            self.mb = size;
        }
    }

    pub fn current_device_record(&self) -> Option<&Device> {
        let id = self.current_device.as_deref()?;
        self.devices.iter().find(|device| device.id == id)
    }

    pub fn current_device_name(&self) -> String {
        self.current_device_record()
            .map(|device| device.device_name.clone())
            .unwrap_or_default()
    }

    pub fn clear_session(&mut self) {
        self.user = UserInfo::default();
        self.signed_in = -1;
        self.expire = -1;
        self.token_time = -1;
        self.token.clear();
        self.ws_token.clear();
        self.ws_pair.clear();
        self.last_sync_ms = 0;
        self.alarms.clear();
        self.devices.clear();
        self.timers.clear();
        self.viewable_devices.clear();
        self.current_device = None;
        self.web_colors = default_web_colors();
    }

    pub fn clear_all_settings(&mut self) {
        let fingerprint = std::mem::take(&mut self.fingerprint);
        let address = std::mem::take(&mut self.address);
        let extended = std::mem::take(&mut self.extended);
        *self = Self::default();
        if !fingerprint.is_empty() {
            self.fingerprint = fingerprint;
        }
        if !address.is_empty() {
            self.set_address(address);
        }
        self.extended = extended;
    }

    pub fn unique_alarms(alarms: Vec<Alarm>) -> Vec<Alarm> {
        let mut unique: Vec<Alarm> = Vec::with_capacity(alarms.len());
        for alarm in alarms {
            if let Some(existing) = unique.iter_mut().find(|item| item.id == alarm.id) {
                *existing = alarm;
            } else {
                unique.push(alarm);
            }
        }
        unique
    }

    pub fn unique_devices(devices: Vec<Device>) -> Vec<Device> {
        let mut unique: Vec<Device> = Vec::with_capacity(devices.len());
        for device in devices {
            if let Some(existing) = unique.iter_mut().find(|item| item.id == device.id) {
                *existing = device;
            } else {
                unique.push(device);
            }
        }
        unique
    }

    pub fn display_colors(&self) -> CardColors {
        if self.is_light {
            self.web_colors
                .get("Light")
                .cloned()
                .unwrap_or_else(default_card_light)
        } else {
            self.web_colors
                .get("Dark")
                .cloned()
                .unwrap_or_else(default_card_dark)
        }
    }
}

pub fn merge_web_colors(remote: UserColors) -> UserColors {
    let mut colors = default_web_colors();
    for (name, value) in remote {
        colors.insert(name, value);
    }
    colors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merging_web_colors_keeps_light_and_dark_defaults() {
        let mut remote = UserColors::new();
        remote.insert(
            "Custom".to_owned(),
            CardColors {
                inactive: "#111111".to_owned(),
                even: "#222222".to_owned(),
                odd: "#333333".to_owned(),
                background: "#444444".to_owned(),
            },
        );
        let merged = merge_web_colors(remote);
        assert!(merged.contains_key("Light"));
        assert!(merged.contains_key("Dark"));
        assert_eq!(merged["Custom"].background, "#444444");
    }

    #[test]
    fn panel_and_navbar_settings_update_margins_together() {
        let mut state = PersistedState::default();
        state.set_panel_size(40);
        assert_eq!(state.mt, 40);
        state.set_nav_bar_top(false);
        assert_eq!(state.mt, 0);
        assert_eq!(state.mb, 40);
        state.set_panel_size(64);
        assert_eq!(state.mb, 64);
        assert_eq!(state.mt, 0);
    }

    #[test]
    fn clear_session_resets_account_scoped_web_colors() {
        let mut state = PersistedState {
            token: "token".to_owned(),
            ..Default::default()
        };
        state.alarms.push(Alarm::default());
        let custom = CardColors {
            background: "#123456".to_owned(),
            ..Default::default()
        };
        state.web_colors.insert("Custom".to_owned(), custom);
        state.clear_session();
        assert!(state.token.is_empty());
        assert!(state.alarms.is_empty());
        assert!(!state.web_colors.contains_key("Custom"));
        assert_eq!(state.web_colors, default_web_colors());
    }
}
