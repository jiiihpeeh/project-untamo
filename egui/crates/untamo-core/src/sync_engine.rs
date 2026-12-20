use std::path::Path;

use crate::api::ApiClient;
use crate::models::{UpdateResponse, UserColors};
use crate::state::{PersistedState, load_state, merge_web_colors, save_state};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncOutcome {
    Updated { web_colors_updated: bool },
    Unauthorized,
    Error { message: String, retryable: bool },
}

impl SyncOutcome {
    pub fn to_json(&self) -> String {
        match self {
            Self::Updated { web_colors_updated } => serde_json::json!({
                "status": "updated",
                "webColorsUpdated": web_colors_updated,
            })
            .to_string(),
            Self::Unauthorized => serde_json::json!({
                "status": "unauthorized",
                "message": "Session expired",
            })
            .to_string(),
            Self::Error { message, retryable } => serde_json::json!({
                "status": "error",
                "message": message,
                "retryable": retryable,
            })
            .to_string(),
        }
    }
}

pub fn apply_update(
    state: &mut PersistedState,
    update: UpdateResponse,
    colors: Option<UserColors>,
) {
    let devices_were_empty = state.devices.is_empty();
    state.user = update.user;
    state.alarms = PersistedState::unique_alarms(update.alarms);
    state.devices = PersistedState::unique_devices(update.devices);
    if devices_were_empty {
        state.viewable_devices = state
            .devices
            .iter()
            .map(|device| device.id.clone())
            .collect();
    }
    if let Some(colors) = colors {
        state.web_colors = merge_web_colors(colors);
    }
    state
        .viewable_devices
        .retain(|id| state.devices.iter().any(|device| device.id == *id));
    if let Some(current) = state.current_device.as_deref()
        && !state.devices.iter().any(|device| device.id == current)
    {
        state.current_device = None;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlarmActionKind {
    Snooze,
    Stop,
}

impl AlarmActionKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "snooze" => Some(Self::Snooze),
            "stop" => Some(Self::Stop),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Snooze => "snooze",
            Self::Stop => "stop",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlarmActionOutcome {
    Updated { offline: bool },
    NotFound,
    Error { message: String },
}

impl AlarmActionOutcome {
    pub fn to_json(&self) -> String {
        match self {
            Self::Updated { offline } => serde_json::json!({
                "status": "updated",
                "offline": offline,
            })
            .to_string(),
            Self::NotFound => serde_json::json!({
                "status": "not_found",
                "message": "Alarm not found",
            })
            .to_string(),
            Self::Error { message } => serde_json::json!({
                "status": "error",
                "message": message,
            })
            .to_string(),
        }
    }
}

/// Applies the same snooze/reset semantics as the in-app PlayAlarm actions to
/// an alarm in a persisted state snapshot. Snooze appends the current time
/// (dropping entries older than one hour); Stop resets snooze to `[0]`.
pub fn apply_alarm_action_to_state(
    state: &mut PersistedState,
    action: AlarmActionKind,
    alarm_id: &str,
    now_ms: i64,
) -> Option<crate::models::Alarm> {
    let fingerprint = state.fingerprint.clone();
    let alarm = state.alarms.iter_mut().find(|alarm| alarm.id == alarm_id)?;
    match action {
        AlarmActionKind::Snooze => {
            alarm
                .snooze
                .retain(|snooze| *snooze > now_ms - 60 * 60 * 1000);
            alarm.snooze.push(now_ms);
        }
        AlarmActionKind::Stop => {
            alarm.snooze = vec![0];
        }
    }
    alarm.fingerprint = fingerprint;
    alarm.modified = now_ms;
    Some(alarm.clone())
}

/// Headless notification Snooze/Stop handling for a killed or backgrounded UI:
/// updates the persisted snapshot immediately and then best-effort PUTs the
/// alarm to the server (marking it offline on failure, mirroring the in-app
/// silent update path).
pub async fn apply_alarm_notification_action(
    state_path: &Path,
    action: AlarmActionKind,
    alarm_id: &str,
) -> AlarmActionOutcome {
    let now_ms = chrono::Local::now().timestamp_millis();
    let mut snapshot = load_state(state_path);
    let Some(alarm) = apply_alarm_action_to_state(&mut snapshot, action, alarm_id, now_ms) else {
        return AlarmActionOutcome::NotFound;
    };
    if let Err(error) = save_state(state_path, &snapshot) {
        return AlarmActionOutcome::Error {
            message: format!("Failed to save state: {error}"),
        };
    }
    if snapshot.token.is_empty() {
        return AlarmActionOutcome::Updated { offline: true };
    }

    let mut api = ApiClient::new(snapshot.address.clone());
    api.set_token(snapshot.token.clone());
    match api.update_alarm(&alarm).await {
        Ok(updated) => {
            let mut latest = load_state(state_path);
            if latest.token == snapshot.token
                && let Some(existing) = latest.alarms.iter_mut().find(|item| item.id == updated.id)
                && existing.modified == now_ms
            {
                *existing = updated;
                if let Err(error) = save_state(state_path, &latest) {
                    return AlarmActionOutcome::Error {
                        message: format!("Failed to save state: {error}"),
                    };
                }
            }
            AlarmActionOutcome::Updated { offline: false }
        }
        Err(_) => {
            let mut latest = load_state(state_path);
            if let Some(existing) = latest.alarms.iter_mut().find(|item| item.id == alarm.id)
                && existing.modified == now_ms
            {
                existing.offline = true;
                let _ = save_state(state_path, &latest);
            }
            AlarmActionOutcome::Updated { offline: true }
        }
    }
}

pub async fn sync_from_push(state_path: &Path) -> SyncOutcome {
    let snapshot = load_state(state_path);
    if snapshot.token.is_empty() {
        return SyncOutcome::Unauthorized;
    }

    let mut api = ApiClient::new(snapshot.address.clone());
    api.set_token(snapshot.token.clone());

    let update = match api.update().await {
        Ok(update) => update,
        Err(error) if error.is_unauthorized() => {
            return clear_if_same_session(state_path, &snapshot.token);
        }
        Err(error) => {
            return SyncOutcome::Error {
                message: error.message,
                retryable: true,
            };
        }
    };

    let (colors, colors_updated) = match api.get_web_colors().await {
        Ok(colors) => (Some(colors), true),
        Err(error) if error.is_unauthorized() => {
            return clear_if_same_session(state_path, &snapshot.token);
        }
        Err(_) => (None, false),
    };

    let mut next = load_state(state_path);
    if next.token.is_empty() {
        return SyncOutcome::Unauthorized;
    }
    apply_update(&mut next, update, colors);
    match save_state(state_path, &next) {
        Ok(()) => SyncOutcome::Updated {
            web_colors_updated: colors_updated,
        },
        Err(error) => SyncOutcome::Error {
            message: format!("Failed to save state: {error}"),
            retryable: false,
        },
    }
}

fn clear_if_same_session(state_path: &Path, used_token: &str) -> SyncOutcome {
    let mut latest = load_state(state_path);
    if latest.token == used_token {
        latest.clear_session();
        if let Err(error) = save_state(state_path, &latest) {
            return SyncOutcome::Error {
                message: format!("Failed to save state: {error}"),
                retryable: false,
            };
        }
    }
    SyncOutcome::Unauthorized
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Alarm, Device, DeviceType, UserInfo};

    fn alarm(id: &str, label: &str) -> Alarm {
        Alarm {
            id: id.to_owned(),
            occurrence: crate::models::AlarmCases::Weekly,
            time: [8, 0],
            weekdays: 0b1111111,
            date: [0, 0, 0],
            label: label.to_owned(),
            devices: vec!["dev-1".to_owned()],
            snooze: vec![0],
            tune: "rooster".to_owned(),
            active: true,
            modified: 0,
            fingerprint: String::new(),
            close_task: false,
            offline: false,
        }
    }

    fn device(id: &str, name: &str) -> Device {
        Device {
            id: id.to_owned(),
            device_name: name.to_owned(),
            device_type: DeviceType::Phone,
        }
    }

    #[test]
    fn apply_update_preserves_valid_device_selection_and_merges_colors() {
        let mut state = PersistedState {
            devices: vec![device("dev-1", "Old")],
            viewable_devices: vec!["dev-1".to_owned()],
            current_device: Some("dev-1".to_owned()),
            ..Default::default()
        };

        let mut colors = UserColors::new();
        colors.insert(
            "Custom".to_owned(),
            crate::models::CardColors {
                inactive: "#111111".to_owned(),
                even: "#222222".to_owned(),
                odd: "#333333".to_owned(),
                background: "#444444".to_owned(),
            },
        );
        apply_update(
            &mut state,
            UpdateResponse {
                user: UserInfo {
                    email: "user@example.com".to_owned(),
                    screen_name: "User".to_owned(),
                    ..Default::default()
                },
                alarms: vec![alarm("alarm-1", "Wake")],
                devices: vec![device("dev-1", "Phone"), device("dev-2", "Tablet")],
            },
            Some(colors),
        );

        assert_eq!(state.user.email, "user@example.com");
        assert_eq!(state.alarms.len(), 1);
        assert_eq!(state.alarms[0].label, "Wake");
        assert_eq!(state.current_device.as_deref(), Some("dev-1"));
        assert_eq!(state.viewable_devices, vec!["dev-1".to_owned()]);
        assert_eq!(state.web_colors["Custom"].background, "#444444");
        assert!(state.web_colors.contains_key("Light"));
    }

    #[test]
    fn apply_update_populates_viewable_devices_on_first_sync_and_clears_missing_current() {
        let mut state = PersistedState {
            current_device: Some("missing".to_owned()),
            ..Default::default()
        };
        apply_update(
            &mut state,
            UpdateResponse {
                user: UserInfo::default(),
                alarms: vec![],
                devices: vec![device("dev-1", "Phone")],
            },
            None,
        );
        assert_eq!(state.current_device, None);
        assert_eq!(state.viewable_devices, vec!["dev-1".to_owned()]);
    }

    #[tokio::test]
    async fn sync_without_session_is_unauthorized() {
        let path =
            std::env::temp_dir().join(format!("untamo-sync-test-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert_eq!(sync_from_push(&path).await, SyncOutcome::Unauthorized);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn sync_from_push_updates_snapshot_from_server() {
        let path =
            std::env::temp_dir().join(format!("untamo-sync-update-{}.json", std::process::id()));
        let mut initial = PersistedState::default();
        initial.set_address("http://127.0.0.1:9");
        initial.token = "session-token".to_owned();
        save_state(&path, &initial).unwrap();

        let update_body = serde_json::json!({
            "user": {
                "email": "sync@example.com",
                "screenName": "Sync User",
                "firstName": "Sync",
                "lastName": "User",
                "active": true
            },
            "alarms": [alarm("alarm-sync", "Synced alarm")],
            "devices": [device("dev-1", "Phone")]
        })
        .to_string();
        let colors_body = serde_json::json!({
            "Custom": {
                "inactive": "#111111",
                "even": "#222222",
                "odd": "#333333",
                "background": "#444444"
            }
        })
        .to_string();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();

        let server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let responses = [update_body, colors_body];
            for body in responses {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                let mut buffer = [0u8; 1024];
                loop {
                    let read = socket.read(&mut buffer).await.unwrap_or(0);
                    if read == 0 {
                        break;
                    }
                    request.extend_from_slice(&buffer[..read]);
                    if request.windows(4).any(|window| window == b"\r\n\r\n") {
                        break;
                    }
                }
                let request = String::from_utf8_lossy(&request);
                assert!(
                    request
                        .to_ascii_lowercase()
                        .contains("token: session-token")
                );
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(response.as_bytes()).await.unwrap();
            }
        });

        let outcome = sync_from_push(&path).await;
        assert_eq!(
            outcome,
            SyncOutcome::Updated {
                web_colors_updated: true
            }
        );
        server.await.unwrap();
        let state = load_state(&path);
        assert_eq!(state.token, "session-token");
        assert_eq!(state.user.email, "sync@example.com");
        assert_eq!(state.alarms.len(), 1);
        assert_eq!(state.alarms[0].label, "Synced alarm");
        assert_eq!(state.devices.len(), 1);
        assert_eq!(state.current_device, None);
        assert_eq!(state.web_colors["Custom"].background, "#444444");
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn sync_from_push_clears_session_on_unauthorized() {
        let path =
            std::env::temp_dir().join(format!("untamo-sync-unauth-{}.json", std::process::id()));
        let mut initial = PersistedState {
            token: "expired-token".to_owned(),
            ..Default::default()
        };
        initial.user.email = "expired@example.com".to_owned();
        save_state(&path, &initial).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();
        let server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = [0u8; 1024];
            let _ = socket.read(&mut buffer).await;
            socket
                .write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: 23\r\nConnection: close\r\n\r\n{\"message\":\"Unauthorized\"}",
                )
                .await
                .unwrap();
        });
        assert_eq!(sync_from_push(&path).await, SyncOutcome::Unauthorized);
        server.await.unwrap();
        let state = load_state(&path);
        assert!(state.token.is_empty());
        assert!(state.user.email.is_empty());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn alarm_action_snooze_and_stop_mutate_state() {
        let mut state = PersistedState {
            fingerprint: "device-fp".to_owned(),
            alarms: vec![alarm("alarm-1", "Wake"), alarm("alarm-2", "Other")],
            ..Default::default()
        };
        state.alarms[0].snooze = vec![0, 3_500_000];
        let now = 4_000_000_i64;
        let snoozed =
            apply_alarm_action_to_state(&mut state, AlarmActionKind::Snooze, "alarm-1", now)
                .expect("alarm exists");
        assert_eq!(snoozed.snooze, vec![3_500_000, now]);
        assert_eq!(snoozed.modified, now);
        assert_eq!(snoozed.fingerprint, "device-fp");
        assert_eq!(state.alarms[1].snooze, vec![0]);

        let stopped =
            apply_alarm_action_to_state(&mut state, AlarmActionKind::Stop, "alarm-1", now + 1)
                .expect("alarm exists");
        assert_eq!(stopped.snooze, vec![0]);
        assert_eq!(stopped.modified, now + 1);
        assert!(
            apply_alarm_action_to_state(&mut state, AlarmActionKind::Stop, "missing", now)
                .is_none()
        );
    }

    #[tokio::test]
    async fn alarm_action_syncs_server_and_falls_back_offline() {
        let path = std::env::temp_dir().join(format!(
            "untamo-alarm-action-sync-{}.json",
            std::process::id()
        ));
        let mut initial = PersistedState {
            token: "session-token".to_owned(),
            fingerprint: "device-fp".to_owned(),
            alarms: vec![alarm("alarm-1", "Wake")],
            ..Default::default()
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();

        let server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 4096];
            let mut content_length = 0usize;
            let mut header_end = None;
            loop {
                let read = socket.read(&mut buffer).await.unwrap_or(0);
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..read]);
                if header_end.is_none()
                    && let Some(index) = request.windows(4).position(|window| window == b"\r\n\r\n")
                {
                    header_end = Some(index + 4);
                    let headers = String::from_utf8_lossy(&request[..index]);
                    for line in headers.lines() {
                        if let Some((name, value)) = line.split_once(':')
                            && name.eq_ignore_ascii_case("content-length")
                        {
                            content_length = value.trim().parse().unwrap_or(0);
                        }
                    }
                }
                if let Some(end) = header_end
                    && request.len() >= end + content_length
                {
                    break;
                }
            }
            let end = header_end.unwrap_or(request.len());
            let headers = String::from_utf8_lossy(&request[..end]);
            assert!(headers.starts_with("PUT /api/alarm/alarm-1 "));
            assert!(
                headers
                    .to_ascii_lowercase()
                    .contains("token: session-token")
            );
            let body = String::from_utf8_lossy(&request[end..]);
            let sent: crate::models::Alarm = serde_json::from_str(&body).unwrap();
            let mut updated = sent;
            updated.offline = false;
            let response_body = serde_json::to_string(&updated).unwrap();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
                response_body.len()
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });

        let outcome =
            apply_alarm_notification_action(&path, AlarmActionKind::Snooze, "alarm-1").await;
        assert_eq!(outcome, AlarmActionOutcome::Updated { offline: false });
        server.await.unwrap();
        let state = load_state(&path);
        assert_eq!(state.alarms[0].snooze.len(), 1);
        assert!(state.alarms[0].snooze[0] > 0);
        assert!(!state.alarms[0].offline);
        assert_eq!(
            apply_alarm_notification_action(&path, AlarmActionKind::Stop, "missing").await,
            AlarmActionOutcome::NotFound
        );

        let mut offline_state = load_state(&path);
        offline_state.set_address("http://127.0.0.1:9");
        save_state(&path, &offline_state).unwrap();
        let offline =
            apply_alarm_notification_action(&path, AlarmActionKind::Stop, "alarm-1").await;
        assert_eq!(offline, AlarmActionOutcome::Updated { offline: true });
        let state = load_state(&path);
        assert_eq!(state.alarms[0].snooze, vec![0]);
        assert!(state.alarms[0].offline);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn outcome_json_matches_bridge_protocol() {
        let updated = SyncOutcome::Updated {
            web_colors_updated: true,
        };
        let value: serde_json::Value = serde_json::from_str(&updated.to_json()).unwrap();
        assert_eq!(value["status"], "updated");
        assert_eq!(value["webColorsUpdated"], true);
        let unauthorized: serde_json::Value =
            serde_json::from_str(&SyncOutcome::Unauthorized.to_json()).unwrap();
        assert_eq!(unauthorized["status"], "unauthorized");
    }
}
