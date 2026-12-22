use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn encode_cbor<T: Serialize>(value: &T) -> Vec<u8> {
    let mut out = Vec::new();
    ciborium::into_writer(value, &mut out).expect("encode CBOR");
    out
}

fn decode_cbor<T: DeserializeOwned>(response: &TestResponse) -> T {
    ciborium::from_reader(response.bytes().as_ref()).expect("decode CBOR response")
}

fn decode_cbor_bytes(response: &TestResponse) -> Vec<u8> {
    match decode_cbor::<ciborium::Value>(response) {
        ciborium::Value::Bytes(bytes) => bytes,
        other => panic!("expected CBOR byte string, got {other:?}"),
    }
}

fn assert_cbor_headers(response: &TestResponse) -> &TestResponse {
    assert_eq!(
        response.header("content-type"),
        Some("application/cbor"),
        "expected application/cbor response\n{}",
        response.text()
    );
    let vary = response
        .headers()
        .get_all("vary")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .collect::<Vec<_>>()
        .join(", ")
        .to_ascii_lowercase();
    assert!(vary.contains("accept"), "Vary missing Accept: {vary}");
    assert!(vary.contains("content-type"), "Vary missing Content-Type: {vary}");
    response
}

#[laravel::test]
async fn cbor_covers_auth_session_crud_and_binary_rest_endpoints(app: Application) -> laravel::Result<()> {
    let email = "cbor-owner@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";

    // Public auth + registration via CBOR request and response.
    let register = app
        .post("/register")
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({
            "email": email,
            "password": password,
            "firstName": "Cbor",
            "lastName": "Owner",
            "question": "",
        })))
        .await;
    assert_cbor_headers(register.assert_ok());
    assert_eq!(decode_cbor::<Value>(&register), json!({ "message": "User registered" }));

    let member_email = "cbor-member@example.com";
    app.post("/register")
        .json(json!({
            "email": member_email,
            "password": "Member-Strong-Password-66!",
            "firstName": "M",
            "lastName": "U",
            "question": ""
        }))
        .await
        .assert_ok();

    let login = app
        .post("/login")
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({ "email": email, "password": password })))
        .await;
    assert_cbor_headers(login.assert_ok());
    let login_value = decode_cbor::<Value>(&login);
    let token = login_value["token"].as_str().unwrap().to_owned();
    assert_eq!(login_value["email"], email);
    assert!(login_value["wsToken"].as_str().is_some());
    assert!(login_value["wsPair"].as_str().is_some());

    // Session/data endpoints.
    let valid = app
        .get("/api/is-session-valid")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(valid.assert_ok());
    assert_eq!(decode_cbor::<Value>(&valid), json!({ "message": "Session is valid" }));

    let user = app
        .get("/api/user")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(user.assert_ok());
    let user_value = decode_cbor::<Value>(&user);
    assert_eq!(user_value["email"], email);
    let user_id = user_value["user"].as_str().unwrap().to_owned();

    let qr_token = app
        .get("/api/qr-token")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(qr_token.assert_ok());
    let qr_token_value = decode_cbor::<Value>(&qr_token);
    let qr = qr_token_value["qrToken"].as_str().unwrap().to_owned();
    assert!(!qr.is_empty());

    let qr_login = app
        .post("/qr-login")
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({ "qrToken": qr })))
        .await;
    assert_cbor_headers(qr_login.assert_ok());
    let qr_login_value = decode_cbor::<Value>(&qr_login);
    assert_eq!(qr_login_value["email"], email);
    let qr_token = qr_login_value["token"].as_str().unwrap().to_owned();

    // WebSocket token + refresh token remain CBOR.
    let ws_token = app
        .get("/api/ws-token")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(ws_token.assert_ok());
    assert!(decode_cbor::<Value>(&ws_token)["wsToken"].as_str().is_some());

    // Devices (JSON API through CBOR request/response, plus mixed-format negotiation).
    let device_created = app
        .post("/api/device")
        .header("token", &token)
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({ "deviceName": "Phone", "type": "Phone" })))
        .await;
    assert_cbor_headers(device_created.assert_ok());
    let device = decode_cbor::<Value>(&device_created);
    let device_id = device["id"].as_str().unwrap().to_owned();
    assert_eq!(device["deviceName"], "Phone");

    let device_updated = app
        .put(format!("/api/device/{device_id}"))
        .header("token", &token)
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(
            &json!({ "id": device_id, "deviceName": "Phone 2", "type": "Phone" }),
        ))
        .await;
    assert_cbor_headers(device_updated.assert_ok());
    assert_eq!(decode_cbor::<Value>(&device_updated)["deviceName"], "Phone 2");

    let devices = app
        .get("/api/devices")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(devices.assert_ok());
    assert_eq!(decode_cbor::<Value>(&devices)[0]["id"], device_id);

    // CBOR body + JSON accept -> JSON response; JSON body + CBOR accept -> CBOR response.
    let json_response = app
        .post("/api/device")
        .header("token", &token)
        .header("content-type", "application/cbor")
        .header("accept", "application/json")
        .body(encode_cbor(&json!({ "deviceName": "Tablet", "type": "Tablet" })))
        .await;
    json_response.assert_ok();
    assert_eq!(json_response.header("content-type"), Some("application/json"));
    let tablet_id = json_response.json()["id"].as_str().unwrap().to_owned();

    let cbor_response = app
        .post("/api/device")
        .header("token", &token)
        .header("content-type", "application/json")
        .header("accept", "application/cbor")
        .body(serde_json::to_vec(&json!({ "deviceName": "Desktop", "type": "Desktop" })).unwrap())
        .await;
    assert_cbor_headers(cbor_response.assert_ok());
    let desktop_id = decode_cbor::<Value>(&cbor_response)["id"].as_str().unwrap().to_owned();

    // Alarms CRUD via CBOR.
    let alarm_created = app
        .post("/api/alarm")
        .header("token", &token)
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({
            "occurrence": "weekly",
            "time": [8, 0],
            "weekdays": 24,
            "date": [2024, 1, 1],
            "label": "Wake",
            "devices": [device_id],
            "snooze": [],
            "tune": "rooster",
            "active": true,
            "modified": 123,
            "fingerprint": "abc",
            "closeTask": false
        })))
        .await;
    assert_cbor_headers(alarm_created.assert_ok());
    let alarm = decode_cbor::<Value>(&alarm_created);
    let alarm_id = alarm["id"].as_str().unwrap().to_owned();
    assert_eq!(alarm["time"], json!([8, 0]));
    assert_eq!(alarm["date"], json!([2024, 1, 1]));

    let alarm_updated = app
        .put(format!("/api/alarm/{alarm_id}"))
        .header("token", &token)
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({
            "id": alarm_id,
            "occurrence": "weekly",
            "time": [9, 30],
            "weekdays": 24,
            "date": [0, 0, 0],
            "label": "Updated",
            "devices": [device_id],
            "snooze": [100],
            "tune": "analog-watch",
            "active": false,
            "modified": 1,
            "fingerprint": "def",
            "closeTask": true
        })))
        .await;
    assert_cbor_headers(alarm_updated.assert_ok());
    assert_eq!(decode_cbor::<Value>(&alarm_updated)["label"], "Updated");

    let alarms = app
        .get("/api/alarms")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(alarms.assert_ok());
    assert_eq!(decode_cbor::<Value>(&alarms)[0]["id"], alarm_id);

    // Timers CRUD via CBOR.
    let timer_created = app
        .post("/api/timer")
        .header("token", &token)
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({ "title": "Timer", "laps": [1000, 2000] })))
        .await;
    assert_cbor_headers(timer_created.assert_ok());
    let timer_id = decode_cbor::<Value>(&timer_created)["id"].as_str().unwrap().to_owned();

    let timers = app
        .get("/api/timers")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(timers.assert_ok());
    assert_eq!(decode_cbor::<Value>(&timers)[0]["id"], timer_id);

    // Web colors + /api/update.
    let colors_set = app
        .post("/api/web-colors")
        .header("token", &token)
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({
            "Light": { "inactive": "#000", "even": "#000", "odd": "#000", "background": "#000" },
            "Custom": { "inactive": "#111", "even": "#222", "odd": "#333", "background": "#444" }
        })))
        .await;
    assert_cbor_headers(colors_set.assert_ok());

    let colors = app
        .get("/api/web-colors")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(colors.assert_ok());
    assert_eq!(decode_cbor::<Value>(&colors)["Custom"]["odd"], "#333");

    let update = app
        .get("/api/update")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(update.assert_ok());
    let update_value = decode_cbor::<Value>(&update);
    assert_eq!(update_value["user"]["email"], email);
    assert_eq!(update_value["devices"][0]["id"], device_id);
    assert_eq!(update_value["alarms"][0]["label"], "Updated");

    // Audio list + binary audio endpoint.
    let audio_list = app
        .get("/audio-resources/resource_list.json")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(audio_list.assert_ok());
    assert_eq!(decode_cbor::<Value>(&audio_list), json!(["analog-watch", "rooster"]));

    let audio = app
        .get("/audio-resources/analog-watch.opus")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(audio.assert_ok());
    assert_eq!(
        decode_cbor_bytes(&audio),
        include_bytes!("../audio-resources/analog-watch.opus").to_vec()
    );

    // Activation captcha binary CBOR byte string.
    let captcha = app
        .get("/api/activation-captcha")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(captcha.assert_ok());
    let png = decode_cbor_bytes(&captcha);
    assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));

    // Ping: CBOR null when negotiated; empty default unchanged.
    let ping_cbor = app.get("/ping").header("accept", "application/cbor").await;
    assert_cbor_headers(ping_cbor.assert_ok());
    assert_eq!(decode_cbor::<ciborium::Value>(&ping_cbor), ciborium::Value::Null);
    let ping_default = app.get("/ping").await;
    ping_default.assert_ok();
    assert!(ping_default.bytes().is_empty());

    // Profile edit via CBOR.
    let edit = app
        .put(format!("/api/edit-user/{email}"))
        .header("token", &token)
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({
            "email": email,
            "firstName": "Cbor",
            "lastName": "Owner",
            "screenName": "CborOwner",
            "password": password,
            "changePassword": ""
        })))
        .await;
    assert_cbor_headers(edit.assert_ok());
    assert_eq!(decode_cbor::<Value>(&edit)["message"], "User updated");

    // Admin/owner endpoints.
    let admin_login = app
        .post("/api/admin")
        .header("token", &token)
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({ "password": password })))
        .await;
    assert_cbor_headers(admin_login.assert_ok());
    let admin_token = decode_cbor::<Value>(&admin_login)["adminToken"]
        .as_str()
        .unwrap()
        .to_owned();

    let admin_users = app
        .get("/admin/users")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(admin_users.assert_ok());
    let admin_users_value = decode_cbor::<Value>(&admin_users);
    assert!(
        admin_users_value
            .as_array()
            .unwrap()
            .iter()
            .any(|user| user["email"] == email)
    );
    let member_id = admin_users_value
        .as_array()
        .unwrap()
        .iter()
        .find(|user| user["email"] == member_email)
        .and_then(|user| user["user"].as_str())
        .unwrap()
        .to_owned();

    let admin_update = app
        .put(format!("/admin/user/{member_id}"))
        .header("token", &token)
        .header("adminToken", &admin_token)
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({ "active": true, "admin": false })))
        .await;
    assert_cbor_headers(admin_update.assert_ok());
    assert!(
        decode_cbor::<Value>(&admin_update)
            .as_array()
            .unwrap()
            .iter()
            .any(|user| user["email"] == member_email)
    );

    let admin_delete = app
        .delete(format!("/admin/user/{member_id}"))
        .header("token", &token)
        .header("adminToken", &admin_token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(admin_delete.assert_ok());
    assert_eq!(decode_cbor::<Value>(&admin_delete).as_array().unwrap().len(), 1);

    let owner_settings = app
        .get("/admin/owner-settings")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(owner_settings.assert_ok());
    let owner_settings_value = decode_cbor::<Value>(&owner_settings);
    assert_eq!(owner_settings_value["ownerId"], user_id);

    let owner_settings_set = app
        .post("/admin/owner-settings")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&owner_settings_value))
        .await;
    assert_cbor_headers(owner_settings_set.assert_ok());

    // App push config endpoints via CBOR (push disabled in default test app).
    let push_config = app
        .get("/api/push/config")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(push_config.assert_ok());
    assert_eq!(decode_cbor::<Value>(&push_config), json!({ "enabled": false }));

    let push_subscription = app
        .post("/api/push/subscription")
        .header("token", &token)
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({
            "provider": "autopush", "transport": "fcm", "endpoint": "https://push.example.com/wpush/v2/token",
            "uaid": "01234567-89ab-cdef-0123-456789abcdef", "channelID": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"
        })))
        .await;
    assert_cbor_headers(push_subscription.assert_status(503));
    assert_eq!(
        decode_cbor::<Value>(&push_subscription)["message"],
        "Push is not configured"
    );

    // Deletes + logout via CBOR.
    app.delete(format!("/api/timer/{timer_id}"))
        .header("token", &token)
        .header("accept", "application/cbor")
        .await
        .assert_ok();
    app.delete(format!("/api/alarm/{alarm_id}"))
        .header("token", &token)
        .header("accept", "application/cbor")
        .await
        .assert_ok();
    app.delete(format!("/api/device/{tablet_id}"))
        .header("token", &token)
        .header("accept", "application/cbor")
        .await
        .assert_ok();
    app.delete(format!("/api/device/{desktop_id}"))
        .header("token", &token)
        .header("accept", "application/cbor")
        .await
        .assert_ok();
    let logout = app
        .post("/logout")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(logout.assert_ok());

    // Refresh-token was covered by the same route group; verify it through the qr session too.
    let refresh = app
        .get("/api/refresh-token")
        .header("token", &qr_token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(refresh.assert_ok());
    assert!(decode_cbor::<Value>(&refresh)["token"].as_str().is_some());

    Ok(())
}

#[laravel::test]
async fn cbor_errors_empty_body_negotiation_and_html_routes(app: Application) -> laravel::Result<()> {
    // Malformed CBOR body -> negotiated CBOR 400.
    let malformed = app
        .post("/login")
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(vec![0xff])
        .await;
    assert_cbor_headers(malformed.assert_bad_request());
    assert_eq!(decode_cbor::<Value>(&malformed), json!({ "message": "Bad request" }));

    // Unauthorized session middleware error is CBOR.
    let unauthorized = app.get("/api/user").header("accept", "application/cbor").await;
    assert_cbor_headers(unauthorized.assert_unauthorized());
    assert_eq!(
        decode_cbor::<Value>(&unauthorized),
        json!({ "message": "Unauthorized" })
    );

    // 404 fallback is CBOR.
    let not_found = app
        .get("/definitely-not-a-route")
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(not_found.assert_not_found());
    assert_eq!(decode_cbor::<Value>(&not_found), json!({ "message": "Not found" }));

    // Accept q-values: JSON wins when it has a higher q; CBOR wins ties.
    app.post("/register")
        .json(json!({
            "email": "negotiate@example.com",
            "password": "Correct-Horse-Battery-Staple-77!",
            "firstName": "N",
            "lastName": "U",
            "question": ""
        }))
        .await
        .assert_ok();
    let login = app
        .post("/login")
        .json(json!({ "email": "negotiate@example.com", "password": "Correct-Horse-Battery-Staple-77!" }))
        .await;
    login.assert_ok();
    let token = login.json()["token"].as_str().unwrap().to_owned();

    let prefers_json = app
        .get("/api/user")
        .header("token", &token)
        .header("accept", "application/json;q=0.9, application/cbor;q=0.5")
        .await;
    prefers_json.assert_ok();
    assert_eq!(prefers_json.header("content-type"), Some("application/json"));

    let tie_prefers_cbor = app
        .get("/api/user")
        .header("token", &token)
        .header("accept", "application/json, application/cbor")
        .await;
    assert_cbor_headers(tie_prefers_cbor.assert_ok());

    let wildcard_with_json_body = app
        .post("/api/device")
        .header("token", &token)
        .header("content-type", "application/json")
        .header("accept", "*/*")
        .body(serde_json::to_vec(&json!({ "deviceName": "Wild", "type": "Other" })).unwrap())
        .await;
    wildcard_with_json_body.assert_ok();
    assert_eq!(wildcard_with_json_body.header("content-type"), Some("application/json"));

    // Content-Type CBOR with no Accept negotiates CBOR response.
    let cbor_without_accept = app
        .post("/api/device")
        .header("token", &token)
        .header("content-type", "application/cbor")
        .body(encode_cbor(&json!({ "deviceName": "NoAccept", "type": "Other" })))
        .await;
    assert_cbor_headers(cbor_without_accept.assert_ok());

    // HTML app-shell route is never transcoded.
    let html = app.get("/login").header("accept", "application/cbor").await;
    html.assert_ok();
    assert!(
        html.header("content-type").unwrap_or_default().starts_with("text/html"),
        "expected HTML content type, got {:?}",
        html.header("content-type")
    );

    // Default JSON still has no Vary requirement and remains JSON.
    let default = app.get("/api/user").header("token", &token).await;
    default.assert_ok();
    assert_eq!(default.header("content-type"), Some("application/json"));

    Ok(())
}

#[laravel::test]
async fn cbor_covers_activation_and_password_recovery_routes(app: Application) -> laravel::Result<()> {
    let password = "Another-Strong-Password-99!";
    app.post("/register")
        .json(json!({
            "email": "first-cbor@example.com",
            "password": "First-Strong-Password-55!",
            "firstName": "F",
            "lastName": "U",
            "question": ""
        }))
        .await
        .assert_ok();
    let pending = "pending-cbor@example.com";
    app.post("/register")
        .json(json!({
            "email": pending,
            "password": password,
            "firstName": "P",
            "lastName": "U",
            "question": ""
        }))
        .await
        .assert_ok();

    let login = app
        .post("/login")
        .json(json!({ "email": pending, "password": password }))
        .await;
    login.assert_ok();
    assert_eq!(login.json()["active"], false);
    let token = login.json()["token"].as_str().unwrap().to_owned();

    let resend = app
        .put(format!("/resend-activation/{pending}"))
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(resend.assert_ok());
    assert_eq!(
        decode_cbor::<Value>(&resend),
        json!({ "message": "Activation code sent" })
    );

    let captcha = app
        .get("/api/activation-captcha")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(captcha.assert_ok());
    assert!(decode_cbor_bytes(&captcha).starts_with(b"\x89PNG\r\n\x1a\n"));
    let store = app
        .resolve::<app::services::captcha_store::CaptchaStore>()
        .await;
    store.insert(token.clone(), "13579".to_owned());
    let answer = "13579";

    let row = laravel::db::query!("SELECT Activate FROM users WHERE Email = {pending}")
        .select_one()
        .await?
        .unwrap();
    let activation: String = row.try_get("Activate")?;

    let activate = app
        .post("/api/activate-account")
        .header("token", &token)
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({
            "verification": activation,
            "captcha": answer,
            "accepted": true,
        })))
        .await;
    assert_cbor_headers(activate.assert_ok());
    assert_eq!(decode_cbor::<Value>(&activate)["message"], "User activated");

    let forgot = app
        .put(format!("/forgot-password/{pending}"))
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(forgot.assert_ok());
    assert_eq!(decode_cbor::<Value>(&forgot), json!({ "message": "Reset token sent" }));

    let reset = app
        .post("/reset-password")
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({
            "email": pending,
            "passwordResetToken": "wrong",
            "password": password,
            "confirmPassword": password,
        })))
        .await;
    assert_cbor_headers(reset.assert_bad_request());
    assert_eq!(decode_cbor::<Value>(&reset)["message"], "Wrong reset token");

    let qr_missing = app
        .post("/qr-login")
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({ "qrToken": "missing" })))
        .await;
    assert_cbor_headers(qr_missing.assert_not_found());

    Ok(())
}

#[laravel::test(app = app::testing::create_push)]
async fn cbor_covers_push_bridge_and_app_push_endpoints(app: Application) -> laravel::Result<()> {
    let email = "cbor-push@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({
            "email": email,
            "password": password,
            "firstName": "P",
            "lastName": "U",
            "question": ""
        }))
        .await
        .assert_ok();
    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    login.assert_ok();
    let token = login.json()["token"].as_str().unwrap().to_owned();

    // JSON bridge callers remain default JSON.
    let json_registration = app
        .post("/v1/fcm/untamo/registration")
        .json(json!({
            "token": "fcm-token-12345",
            "key": app::testing::TEST_AUTOPUSH_VAPID_PUBLIC_KEY,
            "channelID": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
        }))
        .await;
    json_registration.assert_ok();
    assert_eq!(json_registration.header("content-type"), Some("application/json"));
    let json_registration_value = json_registration.json().clone();
    assert!(json_registration_value["uaid"].as_str().is_some());

    // CBOR registration + update/keepalive/unregister bridge routes.
    let cbor_registration = app
        .post("/v1/fcm/untamo/registration")
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({
            "token": "fcm-token-67890",
            "key": app::testing::TEST_AUTOPUSH_VAPID_PUBLIC_KEY,
            "channelID": "bbbbbbbb-cccc-dddd-eeee-ffffffffffff",
        })))
        .await;
    assert_cbor_headers(cbor_registration.assert_ok());
    let registration = decode_cbor::<Value>(&cbor_registration);
    let uaid = registration["uaid"].as_str().unwrap().to_owned();
    let secret = registration["secret"].as_str().unwrap().to_owned();
    let endpoint = registration["endpoint"].as_str().unwrap().to_owned();
    let channel_id = registration["channelID"].as_str().unwrap().to_owned();

    let keepalive = app
        .get(format!("/v1/fcm/untamo/registration/{uaid}"))
        .header("authorization", format!("Bearer {secret}"))
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(keepalive.assert_ok());
    assert_eq!(decode_cbor::<Value>(&keepalive)["uaid"], uaid);

    let update = app
        .put(format!("/v1/fcm/untamo/registration/{uaid}"))
        .header("authorization", format!("Bearer {secret}"))
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({ "token": "fcm-token-refreshed" })))
        .await;
    assert_cbor_headers(update.assert_ok());
    assert_eq!(decode_cbor::<Value>(&update), json!({}));

    // App push config/subscription route group.
    let config = app
        .get("/api/push/config")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(config.assert_ok());
    let config_value = decode_cbor::<Value>(&config);
    assert_eq!(config_value["enabled"], true);
    assert_eq!(config_value["provider"], "autopush");

    let subscribe = app
        .post("/api/push/subscription")
        .header("token", &token)
        .header("content-type", "application/cbor")
        .header("accept", "application/cbor")
        .body(encode_cbor(&json!({
            "provider": "autopush",
            "transport": "fcm",
            "endpoint": endpoint,
            "uaid": uaid,
            "channelID": channel_id,
        })))
        .await;
    assert_cbor_headers(subscribe.assert_ok());
    assert_eq!(decode_cbor::<Value>(&subscribe)["message"], "Push subscription saved");

    let unsubscribe = app
        .delete("/api/push/subscription")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(unsubscribe.assert_ok());
    assert_eq!(
        decode_cbor::<Value>(&unsubscribe)["message"],
        "Push subscription removed"
    );

    let unregister = app
        .delete(format!("/v1/fcm/untamo/registration/{uaid}"))
        .header("authorization", format!("Bearer {secret}"))
        .header("accept", "application/cbor")
        .await;
    assert_cbor_headers(unregister.assert_ok());
    assert_eq!(decode_cbor::<Value>(&unregister), json!({}));

    Ok(())
}
