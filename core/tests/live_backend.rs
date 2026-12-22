use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::Local;
use tokio::sync::{mpsc, watch};
use untamo_core::models::{
    Alarm, DeviceType, EditUserRequest, RegisterRequest, Timer, default_card_light,
};
use untamo_core::{ActionEvent, ApiClient, action_socket_loop, check_password_strength};

/// Manual end-to-end smoke test against a running `backend` server:
///
/// ```sh
/// UNTAMO_LIVE_SERVER=http://127.0.0.1:3001 \
///   cargo test --offline -p untamo-core --test live_backend -- --ignored --nocapture
/// ```
#[tokio::test]
#[ignore = "requires UNTAMO_LIVE_SERVER pointing at a running backend instance"]
async fn live_backend_cbor_smoke() {
    let base = std::env::var("UNTAMO_LIVE_SERVER")
        .expect("set UNTAMO_LIVE_SERVER to a running backend URL");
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

    // Alarm, timer, web-color, profile, QR, refresh, admin/owner, push, and
    // logout flows over the negotiated CBOR transport.
    let mut alarm = Alarm::new_draft(Some(&device.id), Local::now());
    alarm.label = "Live alarm".to_owned();
    let alarm = client
        .create_alarm(&alarm)
        .await
        .expect("CBOR alarm create");
    assert_eq!(alarm.label, "Live alarm");
    assert!(
        client
            .alarms()
            .await
            .expect("CBOR alarms")
            .iter()
            .any(|item| item.id == alarm.id)
    );
    let mut edited_alarm = alarm.clone();
    edited_alarm.label = "Edited live alarm".to_owned();
    let edited_alarm = client
        .update_alarm(&edited_alarm)
        .await
        .expect("CBOR alarm update");
    assert_eq!(edited_alarm.label, "Edited live alarm");

    let now_ms = Local::now().timestamp_millis();
    let mut timer = Timer::new_countdown("Live timer", 60_000, false, now_ms);
    timer.devices = vec![device.id.clone()];
    let timer = client
        .create_timer(&timer)
        .await
        .expect("CBOR timer create");
    assert_eq!(timer.title, "Live timer");
    let mut edited_timer = timer.clone();
    edited_timer.title = "Edited live timer".to_owned();
    let edited_timer = client
        .update_timer(&edited_timer)
        .await
        .expect("CBOR timer update");
    assert_eq!(edited_timer.title, "Edited live timer");
    assert!(
        client
            .timers()
            .await
            .expect("CBOR timers")
            .iter()
            .any(|item| item.id == timer.id)
    );

    let mut colors = client.get_web_colors().await.expect("CBOR web colors");
    colors.insert("Live".to_owned(), default_card_light());
    client
        .set_web_colors(&colors)
        .await
        .expect("CBOR set web colors");
    let colors = client
        .get_web_colors()
        .await
        .expect("CBOR web colors reload");
    assert!(colors.contains_key("Live"));

    client
        .edit_user(
            &email,
            &EditUserRequest {
                email: email.clone(),
                first_name: "Cbor".to_owned(),
                last_name: "Live".to_owned(),
                screen_name: "Live Tester".to_owned(),
                password: String::new(),
                change_password: None,
            },
        )
        .await
        .expect("CBOR edit user");
    let user = client.get_user().await.expect("CBOR edited user");
    assert_eq!(user.screen_name, "Live Tester");

    let qr = client.qr_token().await.expect("CBOR qr token");
    assert!(!qr.qr_token.is_empty());
    let qr_client = ApiClient::new(&base);
    let qr_login = qr_client
        .qr_login(&qr.qr_token)
        .await
        .expect("CBOR qr login");
    assert_eq!(qr_login.email, email);
    assert!(!qr_login.token.is_empty());

    let ws_token = client
        .update_ws_token()
        .await
        .expect("CBOR ws token refresh");
    assert!(!ws_token.ws_token.is_empty());
    let refreshed = client.refresh_token().await.expect("CBOR token refresh");
    assert!(!refreshed.token.is_empty());
    client.set_token(refreshed.token);
    client
        .is_session_valid()
        .await
        .expect("CBOR session valid after refresh");

    let captcha = client
        .activation_captcha()
        .await
        .expect("CBOR activation captcha bytes");
    assert!(!captcha.is_empty());
    let wav = client
        .audio_file_wav("rooster")
        .await
        .expect("CBOR WAV audio bytes");
    assert!(!wav.is_empty());
    let emoji = client.emoji_data().await.expect("CBOR/JSON emoji data");
    assert!(emoji.is_object());

    if user.owner {
        let admin = client
            .admin_login(password)
            .await
            .expect("CBOR admin login");
        assert!(!admin.admin_token.is_empty());
        client.set_admin_token(admin.admin_token);
        let users = client.admin_users().await.expect("CBOR admin users");
        assert!(users.iter().any(|item| item.email == email));
        let owner_settings = client.owner_settings().await.expect("CBOR owner settings");
        assert!(!owner_settings.database_type.is_empty());
    }

    let push_config = client.push_config().await.expect("CBOR push config");
    let _ = push_config.enabled;

    client
        .delete_alarm(&alarm.id)
        .await
        .expect("CBOR alarm delete");
    client
        .delete_timer(&timer.id)
        .await
        .expect("CBOR timer delete");
    client
        .delete_device(&device.id)
        .await
        .expect("CBOR device delete");
    client.logout().await.expect("CBOR logout");
    let error = client
        .is_session_valid()
        .await
        .expect_err("session invalid after logout");
    assert!(error.is_unauthorized());
}
