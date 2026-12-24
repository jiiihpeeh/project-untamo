use std::net::SocketAddr;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn start_server(app: Application) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    app.boot().await.expect("boot test app");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test listener");
    let address = listener.local_addr().expect("listener address");
    let router = app.clone().into_router();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    (address, server)
}

async fn register_and_login(http: &reqwest::Client, base: &str, email: &str, password: &str) -> Value {
    let register = http
        .post(format!("{base}/register"))
        .json(&json!({
            "email": email,
            "password": password,
            "firstName": "Live",
            "lastName": "Client",
            "question": ""
        }))
        .send()
        .await
        .expect("register request");
    assert!(register.status().is_success(), "register failed: {}", register.status());

    let login = http
        .post(format!("{base}/login"))
        .json(&json!({ "email": email, "password": password }))
        .send()
        .await
        .expect("login request");
    assert!(login.status().is_success(), "login failed: {}", login.status());
    login.json().await.expect("login json")
}

async fn create_device(http: &reqwest::Client, base: &str, token: &str) -> String {
    let response = http
        .post(format!("{base}/api/device"))
        .header("token", token)
        .json(&json!({ "deviceName": "Phone", "type": "Phone" }))
        .send()
        .await
        .expect("device request");
    assert!(
        response.status().is_success(),
        "device create failed: {}",
        response.status()
    );
    response.json::<Value>().await.unwrap()["id"]
        .as_str()
        .expect("device id")
        .to_owned()
}

async fn create_alarm(http: &reqwest::Client, base: &str, token: &str, device_id: &str, label: &str) -> Value {
    let response = http
        .post(format!("{base}/api/alarm"))
        .header("token", token)
        .json(&json!({
            "occurrence": "daily",
            "time": [8, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": label,
            "devices": [device_id],
            "snooze": [0],
            "tune": "rooster",
            "active": true,
            "modified": 1,
            "fingerprint": "device-a",
            "closeTask": false
        }))
        .send()
        .await
        .expect("alarm create request");
    assert!(
        response.status().is_success(),
        "alarm create failed: {}",
        response.status()
    );
    response.json().await.expect("alarm json")
}

async fn update_alarm(
    http: &reqwest::Client,
    base: &str,
    token: &str,
    alarm_id: &str,
    device_id: &str,
    label: &str,
    modified: i64,
) -> reqwest::Response {
    http.put(format!("{base}/api/alarm/{alarm_id}"))
        .header("token", token)
        .json(&json!({
            "id": alarm_id,
            "occurrence": "daily",
            "time": [9, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": label,
            "devices": [device_id],
            "snooze": [0],
            "tune": "rooster",
            "active": true,
            "modified": modified,
            "fingerprint": "device-a",
            "closeTask": false
        }))
        .send()
        .await
        .expect("alarm update request")
}

async fn connect_action_result(
    address: SocketAddr,
    ws_token: &str,
    ws_pair: &str,
) -> Result<Ws, tokio_tungstenite::tungstenite::Error> {
    let url = format!("ws://{address}/action/{ws_token}");
    let (mut socket, _) = tokio_tungstenite::connect_async(url).await?;
    socket
        .send(Message::text(ws_pair.to_owned()))
        .await
        .expect("send ws pair");
    Ok(socket)
}

async fn connect_action(address: SocketAddr, ws_token: &str, ws_pair: &str) -> Ws {
    connect_action_result(address, ws_token, ws_pair)
        .await
        .expect("websocket connect")
}

fn assert_ws_unauthorized(result: Result<Ws, tokio_tungstenite::tungstenite::Error>) {
    match result {
        Err(tokio_tungstenite::tungstenite::Error::Http(response)) => {
            assert_eq!(response.status().as_u16(), 401);
        }
        Err(error) => panic!("expected websocket HTTP 401, got {error:?}"),
        Ok(_) => panic!("expected unauthorized websocket handshake to fail"),
    }
}

async fn expect_closed(socket: &mut Ws) {
    let closed = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            match socket.next().await {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return,
                Some(Ok(_)) => {}
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "expected server to close the websocket");
}

async fn recv_envelope(socket: &mut Ws) -> Value {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            match socket.next().await {
                Some(Ok(Message::Text(text))) => {
                    return serde_json::from_str(text.as_str()).expect("json envelope");
                }
                Some(Ok(Message::Binary(bytes))) => {
                    return ciborium::from_reader(bytes.as_ref()).expect("cbor envelope");
                }
                Some(Ok(Message::Ping(data))) => {
                    let _ = socket.send(Message::Pong(data)).await;
                }
                Some(Ok(Message::Pong(_))) => {}
                other => panic!("unexpected websocket message: {other:?}"),
            }
        }
    })
    .await
    .expect("timed out waiting for websocket envelope")
}

async fn snapshot_alarm(http: &reqwest::Client, base: &str, token: &str, alarm_id: &str) -> Option<Value> {
    let response = http
        .get(format!("{base}/api/update"))
        .header("token", token)
        .send()
        .await
        .expect("update request");
    assert!(response.status().is_success(), "update failed: {}", response.status());
    let body: Value = response.json().await.expect("update json");
    body["alarms"]
        .as_array()
        .expect("alarms array")
        .iter()
        .find(|alarm| alarm["id"] == alarm_id)
        .cloned()
}

#[laravel::test]
async fn live_websocket_clients_converge_after_concurrent_edits(app: Application) {
    let (address, server) = start_server(app).await;
    let base = format!("http://{address}");
    let http = reqwest::Client::new();
    let password = "Correct-Horse-Battery-Staple-77!";

    let login_a = register_and_login(&http, &base, "live-ws@example.com", password).await;
    let login_b = {
        let response = http
            .post(format!("{base}/login"))
            .json(&json!({ "email": "live-ws@example.com", "password": password }))
            .send()
            .await
            .expect("second login");
        assert!(response.status().is_success());
        response.json::<Value>().await.unwrap()
    };
    let token_a = login_a["token"].as_str().unwrap();
    let token_b = login_b["token"].as_str().unwrap();
    let device_id = create_device(&http, &base, token_a).await;
    let created = create_alarm(&http, &base, token_a, &device_id, "Initial").await;
    let alarm_id = created["id"].as_str().unwrap();
    let created_modified = created["modified"].as_i64().unwrap();

    let mut ws_a = connect_action(
        address,
        login_a["wsToken"].as_str().unwrap(),
        login_a["wsPair"].as_str().unwrap(),
    )
    .await;
    let mut ws_b = connect_action(
        address,
        login_b["wsToken"].as_str().unwrap(),
        login_b["wsPair"].as_str().unwrap(),
    )
    .await;
    // Let the hub mark both sockets paired before broadcasts are asserted.
    tokio::time::sleep(Duration::from_millis(200)).await;

    let (response_a, response_b) = tokio::join!(
        update_alarm(&http, &base, token_a, alarm_id, &device_id, "From A", 10),
        update_alarm(&http, &base, token_b, alarm_id, &device_id, "From B", 11),
    );
    assert!(response_a.status().is_success());
    assert!(response_b.status().is_success());
    let updated_a: Value = response_a.json().await.unwrap();
    let updated_b: Value = response_b.json().await.unwrap();
    let modified_a = updated_a["modified"].as_i64().unwrap();
    let modified_b = updated_b["modified"].as_i64().unwrap();
    assert!(modified_a > created_modified);
    assert!(modified_b > created_modified);
    assert_ne!(modified_a, modified_b);
    let (expected_label, expected_modified) = if modified_a > modified_b {
        ("From A", modified_a)
    } else {
        ("From B", modified_b)
    };

    // Each origin is excluded from its own broadcast and receives the other
    // client's event. Stale/duplicate events are handled by the shared sync
    // guard in core; here we assert the live events carry the authoritative shape.
    let event_for_a = recv_envelope(&mut ws_a).await;
    assert_eq!(event_for_a["type"], "alarmEdit");
    assert_eq!(event_for_a["data"]["id"], alarm_id);
    let event_for_b = recv_envelope(&mut ws_b).await;
    assert_eq!(event_for_b["type"], "alarmEdit");
    assert_eq!(event_for_b["data"]["id"], alarm_id);

    // Both clients reconcile by fetching the snapshot and converge on the same
    // highest-modified server state.
    let snapshot_a = snapshot_alarm(&http, &base, token_a, alarm_id)
        .await
        .expect("alarm for A");
    let snapshot_b = snapshot_alarm(&http, &base, token_b, alarm_id)
        .await
        .expect("alarm for B");
    assert_eq!(snapshot_a, snapshot_b);
    assert_eq!(snapshot_a["label"], expected_label);
    assert_eq!(snapshot_a["modified"], expected_modified);

    server.abort();
}

#[laravel::test]
async fn live_out_of_order_and_duplicate_alarm_events_converge(app: Application) {
    use untamo_core::Alarm;
    use untamo_core::domain::sync::apply_server_alarm;

    let (address, server) = start_server(app).await;
    let base = format!("http://{address}");
    let http = reqwest::Client::new();
    let password = "Correct-Horse-Battery-Staple-77!";
    let login = register_and_login(&http, &base, "out-of-order@example.com", password).await;
    let token = login["token"].as_str().unwrap().to_owned();
    let ws_token = login["wsToken"].as_str().unwrap().to_owned();
    let ws_pair = login["wsPair"].as_str().unwrap().to_owned();
    let login_b = {
        let response = http
            .post(format!("{base}/login"))
            .json(&json!({ "email": "out-of-order@example.com", "password": password }))
            .send()
            .await
            .expect("second login");
        assert!(response.status().is_success());
        response.json::<Value>().await.unwrap()
    };
    let token_b = login_b["token"].as_str().unwrap().to_owned();
    let device_id = create_device(&http, &base, &token).await;
    let created = create_alarm(&http, &base, &token, &device_id, "Initial").await;
    let alarm_id = created["id"].as_str().unwrap().to_owned();
    let mut local_state = vec![Alarm {
        id: alarm_id.clone(),
        occurrence: untamo_core::AlarmCases::Daily,
        time: [8, 0],
        weekdays: 0,
        date: [0, 0, 0],
        label: "Initial".to_owned(),
        devices: vec![device_id.clone()],
        snooze: vec![0],
        tune: "rooster".to_owned(),
        active: true,
        modified: created["modified"].as_i64().unwrap(),
        fingerprint: "device-a".to_owned(),
        close_task: false,
        offline: false,
    }];

    let mut ws = connect_action(address, &ws_token, &ws_pair).await;
    tokio::time::sleep(Duration::from_millis(200)).await;

    for (label, modified) in [("First edit", 10), ("Second edit", 11)] {
        let response = update_alarm(&http, &base, &token_b, &alarm_id, &device_id, label, modified).await;
        assert!(response.status().is_success());
    }
    let first_event = recv_envelope(&mut ws).await;
    let second_event = recv_envelope(&mut ws).await;
    assert_eq!(first_event["type"], "alarmEdit");
    assert_eq!(second_event["type"], "alarmEdit");
    let first_alarm: Alarm = serde_json::from_value(first_event["data"].clone()).unwrap();
    let second_alarm: Alarm = serde_json::from_value(second_event["data"].clone()).unwrap();
    assert!(second_alarm.modified > first_alarm.modified);

    // Apply live events out of order and duplicate the newest event; the
    // shared product sync guard must keep the highest modified state.
    assert!(apply_server_alarm(&mut local_state, second_alarm.clone()));
    assert!(!apply_server_alarm(&mut local_state, first_alarm));
    let before_duplicate = local_state.clone();
    apply_server_alarm(&mut local_state, second_alarm.clone());
    assert_eq!(local_state, before_duplicate);
    assert_eq!(local_state.len(), 1);
    assert_eq!(local_state[0].label, "Second edit");
    assert_eq!(local_state[0].modified, second_alarm.modified);

    let snapshot = snapshot_alarm(&http, &base, &token, &alarm_id)
        .await
        .expect("alarm snapshot");
    assert_eq!(snapshot["label"], local_state[0].label);
    assert_eq!(snapshot["modified"], local_state[0].modified);

    server.abort();
}

#[laravel::test]
async fn offline_client_reconnects_after_delete_and_converges(app: Application) {
    let (address, server) = start_server(app).await;
    let base = format!("http://{address}");
    let http = reqwest::Client::new();
    let password = "Correct-Horse-Battery-Staple-77!";

    let login_a = register_and_login(&http, &base, "delete-conflict@example.com", password).await;
    let login_b = {
        let response = http
            .post(format!("{base}/login"))
            .json(&json!({ "email": "delete-conflict@example.com", "password": password }))
            .send()
            .await
            .expect("second login");
        assert!(response.status().is_success());
        response.json::<Value>().await.unwrap()
    };
    let token_a = login_a["token"].as_str().unwrap();
    let token_b = login_b["token"].as_str().unwrap();
    let device_id = create_device(&http, &base, token_a).await;
    let created = create_alarm(&http, &base, token_a, &device_id, "Before delete").await;
    let alarm_id = created["id"].as_str().unwrap().to_owned();

    // Client B connects, then goes offline while A deletes the alarm.
    let ws_b = connect_action(
        address,
        login_b["wsToken"].as_str().unwrap(),
        login_b["wsPair"].as_str().unwrap(),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(ws_b);

    let deleted = http
        .delete(format!("{base}/api/alarm/{alarm_id}"))
        .header("token", token_a)
        .send()
        .await
        .expect("delete request");
    assert!(deleted.status().is_success());

    // B reconnects with the same session. WebSockets have no replay log, so B
    // must reconcile via /api/update rather than assume it received the delete.
    let mut ws_b = connect_action(
        address,
        login_b["wsToken"].as_str().unwrap(),
        login_b["wsPair"].as_str().unwrap(),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        tokio::time::timeout(Duration::from_millis(300), ws_b.next())
            .await
            .is_err(),
        "reconnected socket should not receive a replayed delete event"
    );

    // B's stale offline edit is rejected instead of resurrecting the alarm.
    let stale_edit = update_alarm(&http, &base, token_b, &alarm_id, &device_id, "Stale offline edit", 99).await;
    assert_eq!(stale_edit.status(), reqwest::StatusCode::NOT_FOUND);

    assert!(snapshot_alarm(&http, &base, token_a, &alarm_id).await.is_none());
    assert!(snapshot_alarm(&http, &base, token_b, &alarm_id).await.is_none());

    // A post-reconnect mutation is delivered exactly once (no replayed buffer
    // or duplicate event after the reconnect).
    let created = http
        .post(format!("{base}/api/alarm"))
        .header("token", token_a)
        .json(&json!({
            "occurrence": "daily",
            "time": [8, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": "After reconnect",
            "devices": [device_id],
            "snooze": [0],
            "tune": "rooster",
            "active": true,
            "modified": 1,
            "fingerprint": "device-a",
            "closeTask": false
        }))
        .send()
        .await
        .expect("post-reconnect alarm create");
    assert!(created.status().is_success());
    // The pair was already sent on reconnect; consume the single alarmAdd event.
    let event = recv_envelope(&mut ws_b).await;
    assert_eq!(event["type"], "alarmAdd");
    assert!(
        tokio::time::timeout(Duration::from_millis(300), ws_b.next())
            .await
            .is_err(),
        "post-reconnect mutation should not be duplicated"
    );

    server.abort();
}

#[laravel::test]
async fn live_server_restart_preserves_state_and_allows_reconnect(app: Application) {
    let (first_address, first_server) = start_server(app.clone()).await;
    let first_base = format!("http://{first_address}");
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    let password = "Correct-Horse-Battery-Staple-77!";
    let login = register_and_login(&http, &first_base, "restart-sync@example.com", password).await;
    let token = login["token"].as_str().unwrap().to_owned();
    let ws_token = login["wsToken"].as_str().unwrap().to_owned();
    let ws_pair = login["wsPair"].as_str().unwrap().to_owned();
    let device_id = create_device(&http, &first_base, &token).await;
    let created = create_alarm(&http, &first_base, &token, &device_id, "Before restart").await;
    let alarm_id = created["id"].as_str().unwrap().to_owned();
    let _ws_before = connect_action(first_address, &ws_token, &ws_pair).await;
    tokio::time::sleep(Duration::from_millis(150)).await;

    // Simulate a server restart/unavailability: stop the server and observe a
    // failed edit attempt, then start a new server instance with the same app.
    first_server.abort();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let failed_edit = http
        .put(format!("{first_base}/api/alarm/{alarm_id}"))
        .header("token", &token)
        .json(&json!({
            "id": alarm_id,
            "occurrence": "daily",
            "time": [9, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": "Retry after restart",
            "devices": [device_id],
            "snooze": [0],
            "tune": "rooster",
            "active": true,
            "modified": 42,
            "fingerprint": "device-a",
            "closeTask": false
        }))
        .send()
        .await;
    assert!(failed_edit.is_err(), "stopped server should reject edits");

    let (second_address, second_server) = start_server(app).await;
    let second_base = format!("http://{second_address}");

    // Persisted session and alarm data survive the restart.
    let snapshot = snapshot_alarm(&http, &second_base, &token, &alarm_id)
        .await
        .expect("alarm after restart");
    assert_eq!(snapshot["label"], "Before restart");

    // Retry the failed edit; it applies once and converges.
    let retried = update_alarm(
        &http,
        &second_base,
        &token,
        &alarm_id,
        &device_id,
        "Retry after restart",
        42,
    )
    .await;
    assert!(retried.status().is_success());
    let snapshot = snapshot_alarm(&http, &second_base, &token, &alarm_id)
        .await
        .expect("updated alarm after restart");
    assert_eq!(snapshot["label"], "Retry after restart");

    // Idempotent offline-create replay after restart returns the same row.
    let create_payload = json!({
        "id": "restartClientKey1",
        "occurrence": "daily",
        "time": [7, 0],
        "weekdays": 0,
        "date": [0, 0, 0],
        "label": "Offline create after restart",
        "devices": [device_id],
        "snooze": [0],
        "tune": "rooster",
        "active": true,
        "modified": 43,
        "fingerprint": "device-a",
        "closeTask": false
    });
    let first_create = http
        .post(format!("{second_base}/api/alarm"))
        .header("token", &token)
        .json(&create_payload)
        .send()
        .await
        .expect("create after restart");
    assert!(first_create.status().is_success());
    let first_id = first_create.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let replay_create = http
        .post(format!("{second_base}/api/alarm"))
        .header("token", &token)
        .json(&create_payload)
        .send()
        .await
        .expect("replayed create after restart");
    assert!(replay_create.status().is_success());
    let replay_id = replay_create.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(first_id, replay_id);

    // Reconnect with the original WebSocket token and confirm events flow.
    let mut ws_after = connect_action(second_address, &ws_token, &ws_pair).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let login_b = {
        let response = http
            .post(format!("{second_base}/login"))
            .json(&json!({ "email": "restart-sync@example.com", "password": password }))
            .send()
            .await
            .expect("second login after restart");
        assert!(response.status().is_success());
        response.json::<Value>().await.unwrap()
    };
    let token_b = login_b["token"].as_str().unwrap();
    let device = http
        .post(format!("{second_base}/api/device"))
        .header("token", token_b)
        .json(&json!({ "deviceName": "After restart", "type": "Phone" }))
        .send()
        .await
        .expect("device after restart");
    assert!(device.status().is_success());
    let event = recv_envelope(&mut ws_after).await;
    assert_eq!(event["type"], "deviceAdd");

    second_server.abort();
}

#[laravel::test]
async fn periodic_session_revalidation_closes_revoked_connection(app: Application) {
    app::services::ws_hub::set_session_check_interval_for_tests(Duration::from_millis(100));
    let (address, server) = start_server(app).await;
    let base = format!("http://{address}");
    let http = reqwest::Client::new();
    let password = "Correct-Horse-Battery-Staple-77!";
    let login = register_and_login(&http, &base, "revalidate-ws@example.com", password).await;
    let token = login["token"].as_str().unwrap().to_owned();
    let ws_token = login["wsToken"].as_str().unwrap().to_owned();
    let ws_pair = login["wsPair"].as_str().unwrap().to_owned();
    let mut ws = connect_action(address, &ws_token, &ws_pair).await;
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(
        tokio::time::timeout(Duration::from_millis(50), ws.next())
            .await
            .is_err(),
        "valid session should remain open during revalidation"
    );

    db::query!("UPDATE sessions SET Time = 0 WHERE Token = {token}")
        .update()
        .await
        .unwrap();
    expect_closed(&mut ws).await;
    assert_ws_unauthorized(connect_action_result(address, &ws_token, &ws_pair).await);

    app::services::ws_hub::set_session_check_interval_for_tests(Duration::from_secs(60));
    server.abort();
}

#[laravel::test]
async fn token_rotation_closes_active_socket_and_rejects_old_token(app: Application) {
    let (address, server) = start_server(app).await;
    let base = format!("http://{address}");
    let http = reqwest::Client::new();
    let password = "Correct-Horse-Battery-Staple-77!";

    let login_a = register_and_login(&http, &base, "rotation@example.com", password).await;
    let login_b = {
        let response = http
            .post(format!("{base}/login"))
            .json(&json!({ "email": "rotation@example.com", "password": password }))
            .send()
            .await
            .expect("second login");
        assert!(response.status().is_success());
        response.json::<Value>().await.unwrap()
    };
    let token_a = login_a["token"].as_str().unwrap().to_owned();
    let token_b = login_b["token"].as_str().unwrap().to_owned();
    let old_ws_token = login_a["wsToken"].as_str().unwrap().to_owned();
    let ws_pair = login_a["wsPair"].as_str().unwrap().to_owned();

    let mut ws_a = connect_action(address, &old_ws_token, &ws_pair).await;
    tokio::time::sleep(Duration::from_millis(200)).await;

    let rotated = http
        .get(format!("{base}/api/ws-token"))
        .header("token", &token_a)
        .send()
        .await
        .expect("ws-token request");
    assert!(rotated.status().is_success());
    let rotated_body: Value = rotated.json().await.unwrap();
    let new_ws_token = rotated_body["wsToken"].as_str().unwrap().to_owned();
    assert_ne!(new_ws_token, old_ws_token);

    expect_closed(&mut ws_a).await;
    assert_ws_unauthorized(connect_action_result(address, &old_ws_token, &ws_pair).await);

    let mut ws_new = connect_action(address, &new_ws_token, &ws_pair).await;
    tokio::time::sleep(Duration::from_millis(200)).await;

    // A broadcast from another session reaches the rotated connection.
    let device = http
        .post(format!("{base}/api/device"))
        .header("token", &token_b)
        .json(&json!({ "deviceName": "Other", "type": "Phone" }))
        .send()
        .await
        .expect("device broadcast trigger");
    assert!(device.status().is_success());
    let event = recv_envelope(&mut ws_new).await;
    assert_eq!(event["type"], "deviceAdd");

    server.abort();
}

#[laravel::test]
async fn expired_and_revoked_sessions_cannot_reconnect(app: Application) {
    let (address, server) = start_server(app).await;
    let base = format!("http://{address}");
    let http = reqwest::Client::new();
    let password = "Correct-Horse-Battery-Staple-77!";

    let login = register_and_login(&http, &base, "expired-ws@example.com", password).await;
    let token = login["token"].as_str().unwrap().to_owned();
    let ws_token = login["wsToken"].as_str().unwrap().to_owned();
    let ws_pair = login["wsPair"].as_str().unwrap().to_owned();

    db::query!("UPDATE sessions SET Time = 0 WHERE Token = {token}")
        .update()
        .await
        .unwrap();
    assert_ws_unauthorized(connect_action_result(address, &ws_token, &ws_pair).await);

    // A fresh session connects, then is revoked via logout; both the active
    // socket and any reconnect attempt are rejected.
    let login = {
        let response = http
            .post(format!("{base}/login"))
            .json(&json!({ "email": "expired-ws@example.com", "password": password }))
            .send()
            .await
            .expect("second login");
        assert!(response.status().is_success());
        response.json::<Value>().await.unwrap()
    };
    let token = login["token"].as_str().unwrap().to_owned();
    let ws_token = login["wsToken"].as_str().unwrap().to_owned();
    let ws_pair = login["wsPair"].as_str().unwrap().to_owned();
    let mut ws = connect_action(address, &ws_token, &ws_pair).await;
    tokio::time::sleep(Duration::from_millis(200)).await;

    let logout = http
        .post(format!("{base}/logout"))
        .header("token", &token)
        .json(&json!({ "msg": "smell you later" }))
        .send()
        .await
        .expect("logout request");
    assert!(logout.status().is_success());
    expect_closed(&mut ws).await;
    assert_ws_unauthorized(connect_action_result(address, &ws_token, &ws_pair).await);

    server.abort();
}
