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
