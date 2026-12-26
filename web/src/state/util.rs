use chrono::Local;
use untamo_core::models::*;
use web_sys::window;

use super::types::{AlarmEditor, AppData, Route, TimerEditorState, WebPushState, WebState};

pub(super) fn now_ms() -> i64 {
    js_sys::Date::now() as i64
}

pub(super) fn random_alnum(len: usize) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    (0..len)
        .map(|_| {
            let idx = (js_sys::Math::random() * CHARS.len() as f64) as usize % CHARS.len();
            CHARS[idx] as char
        })
        .collect()
}

pub(super) fn generate_fingerprint() -> String {
    format!("{}{}", random_alnum(24), now_ms())
}

pub(super) fn websocket_base(server: &str) -> String {
    let server = server.trim().trim_end_matches('/');
    if let Some(rest) = server.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = server.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        server.to_owned()
    }
}

pub(super) fn default_address() -> String {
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

pub(super) fn default_editor(state: &WebState) -> AlarmEditor {
    let draft = Alarm::new_draft(state.current_device.as_deref(), Local::now());
    AlarmEditor::from_alarm(&draft)
}

pub(super) fn merge_web_colors(colors: UserColors) -> UserColors {
    let mut merged = default_web_colors();
    for (key, value) in colors {
        merged.insert(key, value);
    }
    merged
}

pub(super) fn clear_session_fields(data: &mut AppData) {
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
    data.editor = default_editor(&data.state);
    data.session_status = SessionStatus::NotValid;
    #[cfg(feature = "admin")]
    {
        data.admin_token.clear();
        data.admin_expire = 0;
        data.admin_users.clear();
        data.admin_quotas = QuotaSettings::default();
        data.owner_config = None;
    }
    data.audio_tracks.clear();
    data.ringing_alarm = None;
    data.finished_timers.clear();
    data.state.web_colors = default_web_colors();
    data.web_push_state = WebPushState::Unknown;
}

pub(super) fn validate_server_url(raw: &str) -> Result<String, String> {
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

pub(super) fn route_requires_session(route: Route) -> bool {
    match route {
        Route::Welcome | Route::Alarms | Route::Stopwatch | Route::Timers | Route::PlayAlarm => {
            true
        }
        #[cfg(feature = "admin")]
        Route::Admin | Route::Owner => true,
        _ => false,
    }
}
