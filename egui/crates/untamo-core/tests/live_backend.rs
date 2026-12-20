use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::{mpsc, watch};
use untamo_core::models::{DeviceType, RegisterRequest};
use untamo_core::{ActionEvent, ApiClient, action_socket_loop, check_password_strength};

/// Manual end-to-end smoke test against a running `back_rust` server:
///
/// ```sh
/// UNTAMO_LIVE_SERVER=http://127.0.0.1:3001 \
///   cargo test --offline -p untamo-core --test live_backend -- --ignored --nocapture
/// ```
#[tokio::test]
#[ignore = "requires UNTAMO_LIVE_SERVER pointing at a running back_rust instance"]
async fn live_backend_cbor_smoke() {
    let base = std::env::var("UNTAMO_LIVE_SERVER")
        .expect("set UNTAMO_LIVE_SERVER to a running back_rust URL");
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let email = format!("cbor-live-{suffix}@example.com");
    let password = "Correct-Horse-Battery-Staple-77!";

    ApiClient::ping(&base).await.expect("ping");
    let mut client = ApiClient::new(&base);
    let register = RegisterRequest {
        email: email.clone(),
        password: password.to_owned(),
        first_name: "Cbor".to_owned(),
        last_name: "Live".to_owned(),
        question: String::new(),
    };
    client.register(&register).await.expect("CBOR register");
    let login = client.login(&email, password).await.expect("CBOR login");
    assert_eq!(login.email, email);
    assert!(!login.ws_token.is_empty());
    assert!(!login.ws_pair.is_empty());
    client.set_token(&login.token);

    let user = client.get_user().await.expect("CBOR /api/user");
    assert_eq!(user.email, email);
    let device = client
        .create_device("Live Phone", DeviceType::Phone)
        .await
        .expect("CBOR device create");
    assert_eq!(device.device_name, "Live Phone");
    let devices = client.devices().await.expect("CBOR devices");
    assert!(devices.iter().any(|item| item.id == device.id));
    let update = client.update().await.expect("CBOR /api/update");
    assert_eq!(update.user.email, email);
    assert!(update.devices.iter().any(|item| item.id == device.id));

    let audio_list = client.audio_list().await.expect("CBOR audio list");
    assert!(!audio_list.is_empty());
    let audio = client
        .audio_file("analog-watch")
        .await
        .expect("CBOR audio bytes");
    assert!(!audio.is_empty());

    let check = check_password_strength(
        &base,
        &RegisterRequest {
            email: format!("cbor-check-{suffix}@example.com"),
            password: password.to_owned(),
            ..RegisterRequest::default()
        },
    )
    .await
    .expect("CBOR register-check websocket");
    assert!(check.form_pass);
    assert!(check.score >= 3);

    // Second session receives broadcasts from mutations made by the first session.
    let mut broadcaster = ApiClient::new(&base);
    let second_login = broadcaster
        .login(&email, password)
        .await
        .expect("second login");
    broadcaster.set_token(&second_login.token);

    let (tx, mut rx) = mpsc::unbounded_channel();
    let (stop_tx, stop_rx) = watch::channel(false);
    let loop_task = tokio::spawn(action_socket_loop(
        base.clone(),
        login.ws_token.clone(),
        login.ws_pair.clone(),
        tx,
        stop_rx,
    ));

    let connected = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match rx.recv().await {
                Some(ActionEvent::Connected) => break true,
                Some(_) => continue,
                None => break false,
            }
        }
    })
    .await
    .expect("connect timeout");
    assert!(connected, "action socket did not connect");

    // The worker waits 1s before sending ws_pair; broadcasts only reach paired sessions.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let created = broadcaster
        .create_device("Broadcast Phone", DeviceType::Phone)
        .await
        .expect("broadcast mutation");
    let envelope = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match rx.recv().await {
                Some(ActionEvent::Envelope(envelope)) if envelope.kind == "deviceAdd" => {
                    break envelope;
                }
                Some(other) => eprintln!("ignored action event: {other:?}"),
                None => panic!("action socket ended before receiving broadcast"),
            }
        }
    })
    .await
    .expect("expected CBOR deviceAdd broadcast");
    assert_eq!(envelope.data["id"], created.id);
    assert_eq!(envelope.data["deviceName"], "Broadcast Phone");

    stop_tx.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(5), loop_task)
        .await
        .expect("action loop shutdown timeout")
        .expect("action loop task");
}
