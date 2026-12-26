use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn registration_uses_argon2_and_login_creates_a_session(app: Application) -> laravel::Result<()> {
    let email = "owner@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";

    app.post("/register")
        .json(json!({
            "email": email,
            "password": password,
            "firstName": "Owner",
            "lastName": "User",
            "question": ""
        }))
        .await
        .assert_ok()
        .assert_json(json!({ "message": "User registered" }));

    let row = db::query!("SELECT Password, Owner, Admin, Active FROM users WHERE Email = {email}")
        .select_one()
        .await?
        .unwrap();
    let hash: String = row.try_get("Password")?;
    assert!(hash.starts_with("$argon2id$v=19$m=98304,t=4,p=4$"));
    let owner: bool = row.try_get("Owner")?;
    let admin: bool = row.try_get("Admin")?;
    let active: bool = row.try_get("Active")?;
    assert!(owner && admin && active);

    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    login.assert_ok().assert_json_path("email", json!(email));
    let token = login.json()["token"].as_str().unwrap().to_owned();

    app.get("/api/is-session-valid")
        .header("token", &token)
        .await
        .assert_ok()
        .assert_json(json!({ "message": "Session is valid" }));

    app.get("/api/user")
        .header("token", &token)
        .await
        .assert_ok()
        .assert_json_path("email", json!(email));

    Ok(())
}

#[laravel::test]
async fn two_sessions_reconcile_monotonic_updates_and_idempotent_creates(app: Application) -> laravel::Result<()> {
    let email = "sessions@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "S", "lastName": "U", "question": "" }))
        .await
        .assert_ok();

    let login_a = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    login_a.assert_ok();
    let token_a = login_a.json()["token"].as_str().unwrap().to_owned();
    assert_ne!(login_a.json()["wsToken"].as_str().unwrap(), "");
    let login_b = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    login_b.assert_ok();
    let token_b = login_b.json()["token"].as_str().unwrap().to_owned();
    assert_ne!(token_a, token_b);

    let device = app
        .post("/api/device")
        .header("token", &token_a)
        .json(json!({ "deviceName": "Phone", "type": "Phone" }))
        .await;
    device.assert_ok();
    let device_id = device.json()["id"].as_str().unwrap().to_owned();

    let created = app
        .post("/api/alarm")
        .header("token", &token_a)
        .json(json!({
            "occurrence": "daily",
            "time": [8, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": "Initial",
            "devices": [device_id],
            "snooze": [0],
            "tune": "rooster",
            "active": true,
            "modified": 1,
            "fingerprint": "device-a",
            "closeTask": false
        }))
        .await;
    created.assert_ok();
    let alarm_id = created.json()["id"].as_str().unwrap().to_owned();
    let created_modified = created.json()["modified"].as_i64().unwrap();

    let update_b = app
        .put(format!("/api/alarm/{alarm_id}"))
        .header("token", &token_b)
        .json(json!({
            "id": alarm_id,
            "occurrence": "daily",
            "time": [9, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": "From B",
            "devices": [device_id],
            "snooze": [0],
            "tune": "rooster",
            "active": true,
            "modified": 2,
            "fingerprint": "device-b",
            "closeTask": false
        }))
        .await;
    update_b.assert_ok();
    let modified_b = update_b.json()["modified"].as_i64().unwrap();
    assert!(modified_b > created_modified);

    let update_a = app
        .put(format!("/api/alarm/{alarm_id}"))
        .header("token", &token_a)
        .json(json!({
            "id": alarm_id,
            "occurrence": "daily",
            "time": [10, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": "From A",
            "devices": [device_id],
            "snooze": [0],
            "tune": "rooster",
            "active": true,
            "modified": 3,
            "fingerprint": "device-a",
            "closeTask": false
        }))
        .await;
    update_a.assert_ok();
    let modified_a = update_a.json()["modified"].as_i64().unwrap();
    assert!(modified_a > modified_b);

    app.get("/api/update")
        .header("token", &token_b)
        .await
        .assert_ok()
        .assert_json_path("alarms.0.label", json!("From A"))
        .assert_json_path("alarms.0.modified", json!(modified_a));

    // Retrying an offline create with the same client id is idempotent and
    // returns the original server-created alarm.
    let first_create = app
        .post("/api/alarm")
        .header("token", &token_a)
        .json(json!({
            "id": "offlineCreateKey1",
            "occurrence": "daily",
            "time": [7, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": "Offline Created",
            "devices": [device_id],
            "snooze": [],
            "tune": "rooster",
            "active": true,
            "modified": 4,
            "fingerprint": "device-a",
            "closeTask": false
        }))
        .await;
    first_create.assert_ok();
    let offline_id = first_create.json()["id"].as_str().unwrap().to_owned();
    let replay = app
        .post("/api/alarm")
        .header("token", &token_b)
        .json(json!({
            "id": "offlineCreateKey1",
            "occurrence": "daily",
            "time": [7, 30],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": "Should not replace",
            "devices": [device_id],
            "snooze": [],
            "tune": "analog-watch",
            "active": false,
            "modified": 5,
            "fingerprint": "device-b",
            "closeTask": true
        }))
        .await;
    replay.assert_ok();
    assert_eq!(replay.json()["id"].as_str().unwrap(), offline_id);
    assert_eq!(replay.json()["label"], json!("Offline Created"));

    // Delete from one session beats a late edit from the other session.
    app.delete(format!("/api/alarm/{alarm_id}"))
        .header("token", &token_b)
        .await
        .assert_ok();
    app.put(format!("/api/alarm/{alarm_id}"))
        .header("token", &token_a)
        .json(json!({
            "id": alarm_id,
            "occurrence": "daily",
            "time": [11, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": "Late edit",
            "devices": [device_id],
            "snooze": [0],
            "tune": "rooster",
            "active": true,
            "modified": 6,
            "fingerprint": "device-a",
            "closeTask": false
        }))
        .await
        .assert_not_found();

    app.delete(format!("/api/alarm/{offline_id}"))
        .header("token", &token_a)
        .await
        .assert_ok();
    app.delete(format!("/api/device/{device_id}"))
        .header("token", &token_a)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn protected_routes_require_a_valid_session(app: Application) {
    app.get("/api/user").await.assert_unauthorized();
    app.get("/api/user")
        .header("token", "not-a-token")
        .await
        .assert_unauthorized();
    app.get("/api/is-session-valid").await.assert_unauthorized();
    app.get("/api/is-session-valid")
        .header("token", "not-a-token")
        .await
        .assert_unauthorized();
}

#[laravel::test]
async fn sessions_rotate_expire_and_revoke_cleanly(app: Application) -> laravel::Result<()> {
    let email = "sessions-security@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "S", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    login.assert_ok();
    let token1 = login.json()["token"].as_str().unwrap().to_owned();

    let refresh = app.get("/api/refresh-token").header("token", &token1).await;
    refresh.assert_ok();
    let token2 = refresh.json()["token"].as_str().unwrap().to_owned();
    assert_ne!(token1, token2);
    app.get("/api/user")
        .header("token", &token1)
        .await
        .assert_unauthorized();
    app.get("/api/user").header("token", &token2).await.assert_ok();

    db::query!("UPDATE sessions SET Time = 0 WHERE Token = {token2}")
        .update()
        .await?;
    app.get("/api/user")
        .header("token", &token2)
        .await
        .assert_unauthorized();
    app.get("/api/is-session-valid")
        .header("token", &token2)
        .await
        .assert_unauthorized();

    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    login.assert_ok();
    let token3 = login.json()["token"].as_str().unwrap().to_owned();
    app.post("/logout").header("token", &token3).await.assert_ok();
    app.get("/api/user")
        .header("token", &token3)
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn users_cannot_modify_or_delete_another_users_alarm_or_device(app: Application) -> laravel::Result<()> {
    let owner_email = "owner-isolation@example.com";
    let other_email = "other-isolation@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": owner_email, "password": password, "firstName": "O", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    app.post("/register")
        .json(json!({ "email": other_email, "password": password, "firstName": "X", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    db::query!("UPDATE users SET Active = 1 WHERE Email = {other_email}")
        .update()
        .await?;

    let owner_login = app
        .post("/login")
        .json(json!({ "email": owner_email, "password": password }))
        .await;
    owner_login.assert_ok();
    let owner_token = owner_login.json()["token"].as_str().unwrap().to_owned();
    let other_login = app
        .post("/login")
        .json(json!({ "email": other_email, "password": password }))
        .await;
    other_login.assert_ok();
    let other_token = other_login.json()["token"].as_str().unwrap().to_owned();

    let device = app
        .post("/api/device")
        .header("token", &owner_token)
        .json(json!({ "deviceName": "Owner Phone", "type": "Phone" }))
        .await;
    device.assert_ok();
    let device_id = device.json()["id"].as_str().unwrap().to_owned();
    let alarm = app
        .post("/api/alarm")
        .header("token", &owner_token)
        .json(json!({
            "occurrence": "daily",
            "time": [8, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": "Owner alarm",
            "devices": [device_id],
            "snooze": [0],
            "tune": "rooster",
            "active": true,
            "modified": 1,
            "fingerprint": "owner",
            "closeTask": false
        }))
        .await;
    alarm.assert_ok();
    let alarm_id = alarm.json()["id"].as_str().unwrap().to_owned();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let timer = app
        .post("/api/timer")
        .header("token", &owner_token)
        .json(json!({
            "title": "Owner timer",
            "kind": "countdown",
            "durationMs": 60000,
            "remainingMs": 60000,
            "running": true,
            "endsAt": now + 60000,
            "devices": [device_id]
        }))
        .await;
    timer.assert_ok();
    let timer_id = timer.json()["id"].as_str().unwrap().to_owned();
    app.post("/api/web-colors")
        .header("token", &owner_token)
        .json(json!({
            "OwnerTheme": {
                "inactive": "#111111", "even": "#222222",
                "odd": "#333333", "background": "#444444"
            }
        }))
        .await
        .assert_ok();

    app.get("/api/alarms")
        .header("token", &other_token)
        .await
        .assert_ok()
        .assert_json(json!([]));
    app.get("/api/timers")
        .header("token", &other_token)
        .await
        .assert_ok()
        .assert_json(json!([]));
    app.get("/api/web-colors")
        .header("token", &other_token)
        .await
        .assert_ok()
        .assert_json(json!({}));
    app.put(format!("/api/alarm/{alarm_id}"))
        .header("token", &other_token)
        .json(json!({
            "id": alarm_id,
            "occurrence": "daily",
            "time": [9, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": "Hijacked",
            "devices": [device_id],
            "snooze": [0],
            "tune": "rooster",
            "active": true,
            "modified": 2,
            "fingerprint": "other",
            "closeTask": false
        }))
        .await
        .assert_not_found();
    app.delete(format!("/api/alarm/{alarm_id}"))
        .header("token", &other_token)
        .await
        .assert_not_found();
    app.put(format!("/api/device/{device_id}"))
        .header("token", &other_token)
        .json(json!({ "id": device_id, "deviceName": "Hijacked", "type": "Phone" }))
        .await
        .assert_not_found();
    app.delete(format!("/api/device/{device_id}"))
        .header("token", &other_token)
        .await
        .assert_not_found();
    app.put(format!("/api/timer/{timer_id}"))
        .header("token", &other_token)
        .json(json!({
            "id": timer_id,
            "title": "Hijacked timer",
            "kind": "stopwatch",
            "laps": []
        }))
        .await
        .assert_not_found();
    app.delete(format!("/api/timer/{timer_id}"))
        .header("token", &other_token)
        .await
        .assert_not_found();

    app.get("/api/alarms")
        .header("token", &owner_token)
        .await
        .assert_ok()
        .assert_json_path("0.id", json!(alarm_id))
        .assert_json_path("0.label", json!("Owner alarm"));
    app.get("/api/timers")
        .header("token", &owner_token)
        .await
        .assert_ok()
        .assert_json_path("0.id", json!(timer_id));
    app.get("/api/web-colors")
        .header("token", &owner_token)
        .await
        .assert_ok()
        .assert_json_path("OwnerTheme.background", json!("#444444"));
    Ok(())
}

#[laravel::test]
async fn devices_alarms_timers_and_colors_work_for_session_user(app: Application) -> laravel::Result<()> {
    let email = "devices@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "D", "lastName": "U", "question": "" }))
        .await
        .assert_ok();

    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    login.assert_ok();
    let token = login.json()["token"].as_str().unwrap().to_owned();

    let device = app
        .post("/api/device")
        .header("token", &token)
        .json(json!({ "deviceName": "Phone", "type": "Phone" }))
        .await;
    device.assert_ok();
    let device_json = device.json();
    let device_id = device_json["id"].as_str().unwrap().to_owned();
    assert_eq!(device_json["deviceName"], "Phone");
    assert_eq!(device_json["type"], "Phone");

    let alarm = app
        .post("/api/alarm")
        .header("token", &token)
        .json(json!({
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
        }))
        .await;
    alarm.assert_ok();
    let alarm_json = alarm.json();
    let alarm_id = alarm_json["id"].as_str().unwrap().to_owned();
    let created_modified = alarm_json["modified"].as_i64().unwrap();
    assert_ne!(created_modified, 123);
    assert_eq!(alarm_json["time"], json!([8, 0]));
    assert_eq!(alarm_json["date"], json!([2024, 1, 1]));

    let updated = app
        .put(format!("/api/alarm/{alarm_id}"))
        .header("token", &token)
        .json(json!({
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
        }))
        .await;
    updated.assert_ok().assert_json_path("label", json!("Updated"));
    let updated_modified = updated.json()["modified"].as_i64().unwrap();
    assert!(updated_modified > created_modified);

    let replay = app
        .post("/api/alarm")
        .header("token", &token)
        .json(json!({
            "id": "replayAlarm1",
            "occurrence": "daily",
            "time": [7, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": "Replay",
            "devices": [device_id],
            "snooze": [],
            "tune": "rooster",
            "active": true,
            "modified": 1,
            "fingerprint": "replay",
            "closeTask": false
        }))
        .await;
    replay.assert_ok();
    let replay_id = replay.json()["id"].as_str().unwrap().to_owned();
    assert_ne!(replay_id, "replayAlarm1");
    let replay_again = app
        .post("/api/alarm")
        .header("token", &token)
        .json(json!({
            "id": "replayAlarm1",
            "occurrence": "daily",
            "time": [9, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": "Changed on retry",
            "devices": [device_id],
            "snooze": [],
            "tune": "analog-watch",
            "active": false,
            "modified": 2,
            "fingerprint": "replay",
            "closeTask": true
        }))
        .await;
    replay_again.assert_ok();
    assert_eq!(replay_again.json()["id"].as_str().unwrap(), replay_id.as_str());
    assert_eq!(replay_again.json()["label"], json!("Replay"));
    let alarms_after_replay = app.get("/api/alarms").header("token", &token).await;
    alarms_after_replay.assert_ok();
    assert_eq!(
        alarms_after_replay
            .json()
            .as_array()
            .unwrap()
            .iter()
            .filter(|alarm| alarm["id"] == json!(replay_id))
            .count(),
        1
    );

    let timer = app
        .post("/api/timer")
        .header("token", &token)
        .json(json!({ "title": "Timer", "laps": [1000, 2000] }))
        .await;
    timer.assert_ok();
    let timer_json = timer.json();
    let timer_id = timer_json["id"].as_str().unwrap().to_owned();
    assert_eq!(timer_json["kind"], "stopwatch");

    let countdown = app
        .post("/api/timer")
        .header("token", &token)
        .json(json!({
            "title": "Tea",
            "kind": "countdown",
            "durationMs": 120000,
            "remainingMs": 120000,
            "running": true,
            "endsAt": 4_102_444_800_000i64,
            "devices": [device_id]
        }))
        .await;
    countdown.assert_ok();
    let countdown_json = countdown.json();
    let countdown_id = countdown_json["id"].as_str().unwrap().to_owned();
    assert_eq!(countdown_json["kind"], "countdown");
    assert_eq!(countdown_json["durationMs"], 120000);
    assert_eq!(countdown_json["devices"][0], device_id);

    let paused = app
        .put(format!("/api/timer/{countdown_id}"))
        .header("token", &token)
        .json(json!({
            "id": countdown_id,
            "title": "Tea",
            "kind": "countdown",
            "durationMs": 120000,
            "remainingMs": 30000,
            "running": false,
            "endsAt": 0,
            "updated": 1
        }))
        .await;
    paused.assert_ok().assert_json_path("remainingMs", json!(30000));
    paused.assert_json_path("running", json!(false));

    let export = app.get("/api/stopwatch/export.xlsx").header("token", &token).await;
    export.assert_ok();
    assert_eq!(
        export.header("content-type"),
        Some("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")
    );
    assert!(
        export
            .header("content-disposition")
            .is_some_and(|value| value.contains("untamo-stopwatch.xlsx"))
    );
    let export_bytes = export.bytes();
    assert!(export_bytes.starts_with(b"PK\x03\x04"));
    let export_text = String::from_utf8_lossy(export_bytes);
    assert!(export_text.contains("xl/worksheets/sheet1.xml"));
    assert!(export_text.contains("Timer"));
    assert!(export_text.contains("00:02.00"));

    app.get("/api/update")
        .header("token", &token)
        .await
        .assert_ok()
        .assert_json_path("devices.0.id", json!(device_id))
        .assert_json_path("alarms.0.label", json!("Updated"));

    app.post("/api/web-colors")
        .header("token", &token)
        .json(json!({
            "Light": { "inactive": "#000", "even": "#000", "odd": "#000", "background": "#000" },
            "Custom": { "inactive": "#111", "even": "#222", "odd": "#333", "background": "#444" }
        }))
        .await
        .assert_ok();
    app.get("/api/web-colors")
        .header("token", &token)
        .await
        .assert_ok()
        .assert_json(json!({
            "Custom": { "inactive": "#111", "even": "#222", "odd": "#333", "background": "#444" }
        }));

    app.delete(format!("/api/timer/{timer_id}"))
        .header("token", &token)
        .await
        .assert_ok();
    app.delete(format!("/api/timer/{countdown_id}"))
        .header("token", &token)
        .await
        .assert_ok();
    app.delete(format!("/api/alarm/{replay_id}"))
        .header("token", &token)
        .await
        .assert_ok();
    app.delete(format!("/api/alarm/{alarm_id}"))
        .header("token", &token)
        .await
        .assert_ok();
    app.delete(format!("/api/device/{device_id}"))
        .header("token", &token)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn activation_requires_server_side_captcha_and_activates_the_user(app: Application) -> laravel::Result<()> {
    let email = "pending@example.com";
    let password = "Another-Strong-Password-99!";
    app.post("/register")
        .json(json!({ "email": "first@example.com", "password": "First-Strong-Password-55!", "firstName": "F", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "P", "lastName": "U", "question": "" }))
        .await
        .assert_ok();

    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    login.assert_ok().assert_json_path("active", json!(false));
    let token = login.json()["token"].as_str().unwrap().to_owned();

    app.get("/api/user").header("token", &token).await.assert_unauthorized();

    let row = db::query!("SELECT ID, Activate FROM users WHERE Email = {email}")
        .select_one()
        .await?
        .unwrap();
    let activate: String = row.try_get("Activate")?;

    // An empty captcha must not pass when no challenge exists for the session.
    app.post("/api/activate-account")
        .header("token", &token)
        .json(json!({ "verification": activate, "captcha": "", "accepted": true }))
        .await
        .assert_bad_request();

    let captcha_response = app.get("/api/activation-captcha").header("token", &token).await;
    captcha_response.assert_ok();
    assert!(captcha_response.bytes().starts_with(b"\x89PNG\r\n\x1a\n"));

    // Tests cannot read the random server-side answer, so inject a known
    // challenge for this session using the app's CaptchaStore.
    let store = app.resolve::<app::services::captcha_store::CaptchaStore>().await;
    store.insert(token.clone(), "24680".to_owned());

    // Expired sessions cannot request captchas or submit activation even with a
    // valid captcha challenge and activation code.
    let expired_token = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    db::query!("UPDATE sessions SET Time = 0 WHERE Token = {expired_token}")
        .update()
        .await?;
    store.insert(expired_token.clone(), "13579".to_owned());
    app.get("/api/activation-captcha")
        .header("token", &expired_token)
        .await
        .assert_unauthorized();
    app.post("/api/activate-account")
        .header("token", &expired_token)
        .json(json!({ "verification": activate, "captcha": "13579", "accepted": true }))
        .await
        .assert_unauthorized();

    app.post("/api/activate-account")
        .header("token", &token)
        .json(json!({ "verification": activate, "captcha": "24680", "accepted": true }))
        .await
        .assert_ok()
        .assert_json(json!({ "message": "User activated" }));

    app.get("/api/user")
        .header("token", &token)
        .await
        .assert_ok()
        .assert_json_path("active", json!(true));

    Ok(())
}

#[laravel::test]
async fn owner_can_manage_users_and_settings(app: Application) -> laravel::Result<()> {
    let owner_email = "owner@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": owner_email, "password": password, "firstName": "Owner", "lastName": "User", "question": "" }))
        .await
        .assert_ok();

    app.post("/register")
        .json(json!({ "email": "member@example.com", "password": "Member-Strong-Password-66!", "firstName": "M", "lastName": "U", "question": "" }))
        .await
        .assert_ok();

    let login = app
        .post("/login")
        .json(json!({ "email": owner_email, "password": password }))
        .await;
    login.assert_ok();
    let token = login.json()["token"].as_str().unwrap().to_owned();

    let admin = app
        .post("/api/admin")
        .header("token", &token)
        .json(json!({ "password": password }))
        .await;
    admin.assert_ok();
    let admin_token = admin.json()["adminToken"].as_str().unwrap().to_owned();

    let users = app
        .get("/admin/users")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .await;
    users.assert_ok();
    assert_eq!(users.json().as_array().unwrap().len(), 2);

    let member = db::query!("SELECT ID FROM users WHERE Email = 'member@example.com'")
        .select_one()
        .await?
        .unwrap();
    let member_id: String = member.try_get("ID")?;

    app.put(format!("/admin/user/{member_id}"))
        .header("token", &token)
        .header("adminToken", &admin_token)
        .json(json!({ "active": true, "admin": false }))
        .await
        .assert_ok();

    app.get("/admin/owner-settings")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .await
        .assert_ok()
        .assert_json_path("ownerId", json!(login.json()["token"].as_str().unwrap()[..26]));

    app.delete(format!("/admin/user/{member_id}"))
        .header("token", &token)
        .header("adminToken", &admin_token)
        .await
        .assert_ok();

    app.get("/admin/users")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .await
        .assert_ok()
        .assert_json(json!([{
            "email": owner_email,
            "admin": true,
            "owner": true,
            "active": true
        }]));

    Ok(())
}

#[laravel::test]
async fn admin_and_owner_routes_require_matching_admin_token(app: Application) -> laravel::Result<()> {
    let email = "admin-token@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "A", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    login.assert_ok();
    let token = login.json()["token"].as_str().unwrap().to_owned();

    app.get("/admin/users")
        .header("token", &token)
        .await
        .assert_unauthorized();

    let admin = app
        .post("/api/admin")
        .header("token", &token)
        .json(json!({ "password": password }))
        .await;
    admin.assert_ok();
    let admin_token = admin.json()["adminToken"].as_str().unwrap().to_owned();

    // Omitting adminToken or sending an empty/wrong one must not be accepted.
    app.get("/admin/users")
        .header("token", &token)
        .await
        .assert_unauthorized();
    app.get("/admin/users")
        .header("token", &token)
        .header("adminToken", "")
        .await
        .assert_unauthorized();
    app.get("/admin/users")
        .header("token", &token)
        .header("adminToken", "wrong")
        .await
        .assert_unauthorized();
    app.get("/admin/owner-settings")
        .header("token", &token)
        .await
        .assert_unauthorized();
    app.get("/admin/users")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn admin_and_owner_routes_serve_html_shells(app: Application) -> laravel::Result<()> {
    for path in ["/admin", "/owner", "/alarms", "/"] {
        let response = app.get(path).await;
        response.assert_ok();
        assert_eq!(
            response.header("content-type"),
            Some("text/html; charset=utf-8"),
            "{path}"
        );
        let html = response.text();
        assert!(html.to_ascii_lowercase().contains("<!doctype html>"), "{path}: {html}");
        assert!(html.contains("/pkg/"), "{path}: {html}");
    }
    Ok(())
}

#[laravel::test]
async fn forwarded_uri_header_cannot_inject_markup(app: Application) -> laravel::Result<()> {
    let attack = "/\"><script>alert(1)</script>";
    let response = app.get("/").header("x-forwarded-uri", attack).await;
    response.assert_ok();
    let html = response.text();
    assert!(
        !html.contains("<script>alert(1)"),
        "raw markup leaked into index: {html}"
    );

    let prefixed = app.get("/").header("x-forwarded-uri", "/untamo").await;
    prefixed.assert_ok();
    let html = prefixed.text();
    assert!(html.contains("href=\"/untamo/style.css\""), "{html}");
    assert!(html.contains("extend=\"/untamo\""), "{html}");
    Ok(())
}

#[laravel::test]
async fn login_and_recovery_do_not_enumerate_accounts(app: Application) -> laravel::Result<()> {
    let email = "enum@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "E", "lastName": "U", "question": "" }))
        .await
        .assert_ok();

    let unknown = app
        .post("/login")
        .json(json!({ "email": "missing@example.com", "password": password }))
        .await;
    unknown.assert_unauthorized();
    let wrong = app
        .post("/login")
        .json(json!({ "email": email, "password": "Wrong-Horse-Battery-Staple-77!" }))
        .await;
    wrong.assert_unauthorized();
    assert_eq!(unknown.json()["message"], wrong.json()["message"]);

    app.put("/forgot-password/missing@example.com")
        .await
        .assert_ok()
        .assert_json(json!({ "message": "Reset token sent" }));
    app.put("/resend-activation/missing@example.com")
        .await
        .assert_ok()
        .assert_json(json!({ "message": "Activation code sent" }));
    Ok(())
}

#[laravel::test]
async fn password_reset_revokes_sessions_and_qr_token_is_single_use(app: Application) -> laravel::Result<()> {
    let email = "recovery@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "R", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    let first_login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    first_login.assert_ok();
    let first_token = first_login.json()["token"].as_str().unwrap().to_owned();
    let second_login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    second_login.assert_ok();

    let qr = app.get("/api/qr-token").header("token", &first_token).await.json()["qrToken"]
        .as_str()
        .unwrap()
        .to_owned();
    app.post("/qr-login").json(json!({ "qrToken": qr })).await.assert_ok();
    app.post("/qr-login")
        .json(json!({ "qrToken": qr }))
        .await
        .assert_not_found();

    app.put(format!("/forgot-password/{email}")).await.assert_ok();
    let row = db::query!("SELECT PasswordResetToken FROM users WHERE Email = {email}")
        .select_one()
        .await?
        .unwrap();
    let reset_token: String = row.try_get("PasswordResetToken")?;
    let new_password = "Brand-New-Strong-Password-88!";
    app.post("/reset-password")
        .json(json!({
            "email": email,
            "passwordResetToken": reset_token,
            "password": new_password,
            "confirmPassword": new_password,
        }))
        .await
        .assert_ok();

    app.get("/api/user")
        .header("token", &first_token)
        .await
        .assert_unauthorized();
    let second_token = second_login.json()["token"].as_str().unwrap().to_owned();
    app.get("/api/user")
        .header("token", &second_token)
        .await
        .assert_unauthorized();
    app.post("/login")
        .json(json!({ "email": email, "password": new_password }))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn concurrent_sensitive_operations_are_atomic(app: Application) -> laravel::Result<()> {
    let email = "atomic@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "A", "lastName": "U", "question": "" }))
        .await
        .assert_ok();

    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    login.assert_ok();
    let token = login.json()["token"].as_str().unwrap().to_owned();

    // Duplicate device names are rejected server-side too, not only by clients.
    app.post("/api/device")
        .header("token", &token)
        .json(json!({ "deviceName": "Phone", "type": "Phone" }))
        .await
        .assert_ok();
    let duplicate = app
        .post("/api/device")
        .header("token", &token)
        .json(json!({ "deviceName": "  Phone  ", "type": "Phone" }))
        .await;
    duplicate.assert_status(400);

    // A password reset token can only be consumed once.
    app.put(format!("/forgot-password/{email}")).await.assert_ok();
    let row = db::query!("SELECT PasswordResetToken FROM users WHERE Email = {email}")
        .select_one()
        .await?
        .unwrap();
    let reset_token: String = row.try_get("PasswordResetToken")?;
    let new_password = "Brand-New-Strong-Password-88!";
    let reset_body = json!({
        "email": email,
        "passwordResetToken": reset_token,
        "password": new_password,
        "confirmPassword": new_password,
    });
    app.post("/reset-password").json(reset_body.clone()).await.assert_ok();
    app.post("/reset-password").json(reset_body).await.assert_status(400);

    // Only the first registered user is owner.
    let second_email = "atomic-second@example.com";
    app.post("/register")
        .json(json!({
            "email": second_email,
            "password": password,
            "firstName": "B",
            "lastName": "U",
            "question": ""
        }))
        .await
        .assert_ok();
    let row = db::query!("SELECT Owner, Admin FROM users WHERE Email = {second_email}")
        .select_one()
        .await?
        .unwrap();
    let owner: bool = row.try_get("Owner")?;
    let admin: bool = row.try_get("Admin")?;
    assert!(!owner && !admin);
    Ok(())
}

#[laravel::test]
async fn owner_can_view_aggregate_reliability_metrics(app: Application) -> laravel::Result<()> {
    let email = "metrics-owner@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "M", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    login.assert_ok();
    let token = login.json()["token"].as_str().unwrap().to_owned();

    let device = app
        .post("/api/device")
        .header("token", &token)
        .json(json!({ "deviceName": "Metrics Phone", "type": "Phone" }))
        .await;
    device.assert_ok();
    let device_id = device.json()["id"].as_str().unwrap().to_owned();
    let alarm = app
        .post("/api/alarm")
        .header("token", &token)
        .json(json!({
            "occurrence": "daily",
            "time": [8, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": "Private alarm label",
            "devices": [device_id],
            "snooze": [0],
            "tune": "rooster",
            "active": true,
            "modified": 1,
            "fingerprint": "metrics-fp",
            "closeTask": false
        }))
        .await;
    alarm.assert_ok();
    let alarm_id = alarm.json()["id"].as_str().unwrap().to_owned();
    app.get("/api/update").header("token", &token).await.assert_ok();
    app.get("/api/user")
        .header("token", "invalid-token")
        .await
        .assert_unauthorized();

    app.post("/api/alarm")
        .header("token", &token)
        .json(json!({
            "id": "bad-id!",
            "occurrence": "daily",
            "time": [8, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": "Private alarm label",
            "devices": [device_id],
            "snooze": [0],
            "tune": "rooster",
            "active": true,
            "modified": 1,
            "fingerprint": "metrics-fp",
            "closeTask": false
        }))
        .await
        .assert_bad_request();
    app.put("/api/alarm/missing")
        .header("token", &token)
        .json(json!({
            "id": "missing",
            "occurrence": "daily",
            "time": [8, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": "Private alarm label",
            "devices": [device_id],
            "snooze": [0],
            "tune": "rooster",
            "active": true,
            "modified": 1,
            "fingerprint": "metrics-fp",
            "closeTask": false
        }))
        .await
        .assert_not_found();
    app.delete("/api/alarm/missing")
        .header("token", &token)
        .await
        .assert_not_found();

    let admin = app
        .post("/api/admin")
        .header("token", &token)
        .json(json!({ "password": password }))
        .await;
    admin.assert_ok();
    let admin_token = admin.json()["adminToken"].as_str().unwrap().to_owned();
    let status = app
        .get("/admin/reliability-status")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .await;
    status.assert_ok();
    let body = status.json();
    assert!(body["authFailures"].as_u64().unwrap() >= 1);
    assert!(body["syncRequests"].as_u64().unwrap() >= 1);
    assert!(body["alarmCreates"].as_u64().unwrap() >= 1);
    assert!(body["alarmCreateFailures"].as_u64().unwrap() >= 1);
    assert!(body["alarmUpdateFailures"].as_u64().unwrap() >= 1);
    assert!(body["alarmDeleteFailures"].as_u64().unwrap() >= 1);
    assert!(body["deviceCreates"].as_u64().unwrap() >= 1);
    for counter in [
        "wsConnections",
        "wsReconnects",
        "wsClientClosed",
        "wsSlowDisconnects",
        "wsServerClosed",
        "wsSessionClosed",
    ] {
        assert!(body[counter].as_u64().is_some(), "missing counter {counter}");
    }
    let raw = serde_json::to_string(&body).unwrap();
    assert!(!raw.contains(email));
    assert!(!raw.contains(password));
    assert!(!raw.contains("Private alarm label"));
    assert!(!raw.contains(&token));

    app.delete(format!("/api/alarm/{alarm_id}"))
        .header("token", &token)
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn owner_settings_secrets_are_masked_and_preserved(app: Application) -> laravel::Result<()> {
    let email = "owner-settings@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "O", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    let token = login.json()["token"].as_str().unwrap().to_owned();
    let admin = app
        .post("/api/admin")
        .header("token", &token)
        .json(json!({ "password": password }))
        .await;
    let admin_token = admin.json()["adminToken"].as_str().unwrap().to_owned();

    let saved = app
        .post("/admin/owner-settings")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .json(json!({
            "password": "smtp-secret",
            "email": "mail@example.com"
        }))
        .await;
    saved.assert_ok();
    assert_eq!(saved.json()["password"], "");

    let fetched = app
        .get("/admin/owner-settings")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .await;
    fetched.assert_ok();
    assert_eq!(fetched.json()["password"], "");
    assert_eq!(fetched.json()["databaseType"], "turso-local");
    assert_eq!(fetched.json()["databaseAuthConfigured"], false);

    // Saving other fields with a blank password keeps the stored SMTP secret.
    app.post("/admin/owner-settings")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .json(json!({
            "password": "",
            "email": "new-mail@example.com"
        }))
        .await
        .assert_ok();
    let settings = app.resolve::<app::services::settings::Settings>().await;
    let snapshot = settings.snapshot();
    assert_eq!(snapshot.password, "smtp-secret");
    assert_eq!(snapshot.email, "new-mail@example.com");
    Ok(())
}

#[laravel::test]
async fn device_update_and_delete_report_missing_devices(app: Application) -> laravel::Result<()> {
    let email = "device404@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "D", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    let token = login.json()["token"].as_str().unwrap().to_owned();

    app.put("/api/device/missing")
        .header("token", &token)
        .json(json!({ "id": "missing", "deviceName": "Phone", "type": "Phone" }))
        .await
        .assert_not_found();
    app.delete("/api/device/missing")
        .header("token", &token)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn countdown_timers_clamp_duration_and_ends_at(app: Application) -> laravel::Result<()> {
    let email = "timerclamp@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "T", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    let token = login.json()["token"].as_str().unwrap().to_owned();

    let timer = app
        .post("/api/timer")
        .header("token", &token)
        .json(json!({
            "title": "Clamped",
            "kind": "countdown",
            "durationMs": 1000,
            "remainingMs": 1000,
            "running": true,
            "endsAt": i64::MAX
        }))
        .await;
    timer.assert_ok();
    let body = timer.json();
    assert!(body["remainingMs"].as_u64().unwrap() <= 1000);
    assert!(body["endsAt"].as_i64().unwrap() < i64::MAX);
    Ok(())
}

#[laravel::test]
async fn cors_only_echoes_allowed_origins(app: Application) -> laravel::Result<()> {
    let local = app.get("/ping").header("origin", "http://localhost:5173").await;
    local.assert_ok();
    assert_eq!(
        local.header("access-control-allow-origin"),
        Some("http://localhost:5173")
    );
    let evil = app.get("/ping").header("origin", "https://evil.example").await;
    evil.assert_ok();
    assert_eq!(evil.header("access-control-allow-origin"), None);
    Ok(())
}

#[laravel::test]
async fn sensitive_auth_and_bridge_routes_are_rate_limited(app: Application) {
    // Login: 20/minute, then 429.
    for _ in 0..20 {
        let response = app.post("/login").json(json!({})).await;
        assert_ne!(response.status().as_u16(), 429);
    }
    app.post("/login").json(json!({})).await.assert_status(429);

    // Registration: 10/minute.
    for _ in 0..10 {
        let response = app.post("/register").json(json!({})).await;
        assert_ne!(response.status().as_u16(), 429);
    }
    app.post("/register").json(json!({})).await.assert_status(429);

    // Password reset submission: 10/minute (separate from registration).
    for _ in 0..10 {
        let response = app.post("/reset-password").json(json!({})).await;
        assert_ne!(response.status().as_u16(), 429);
    }
    app.post("/reset-password").json(json!({})).await.assert_status(429);

    // Account activation: 20/minute.
    for _ in 0..20 {
        let response = app.post("/api/activate-account").json(json!({})).await;
        assert_ne!(response.status().as_u16(), 429);
    }
    app.post("/api/activate-account")
        .json(json!({}))
        .await
        .assert_status(429);

    // Resend activation: 5/minute (separate from forgot-password).
    for _ in 0..5 {
        let response = app.put("/resend-activation/rate-limit@example.com").await;
        assert_ne!(response.status().as_u16(), 429);
    }
    app.put("/resend-activation/rate-limit@example.com")
        .await
        .assert_status(429);

    // QR login: 30/minute.
    for _ in 0..30 {
        let response = app.post("/qr-login").json(json!({ "qrToken": "" })).await;
        assert_ne!(response.status().as_u16(), 429);
    }
    app.post("/qr-login")
        .json(json!({ "qrToken": "" }))
        .await
        .assert_status(429);

    // Push bridge registration: 30/minute.
    for _ in 0..30 {
        let response = app.post("/v1/fcm/untamo/registration").json(json!({})).await;
        assert_ne!(response.status().as_u16(), 429);
    }
    app.post("/v1/fcm/untamo/registration")
        .json(json!({}))
        .await
        .assert_status(429);
}

#[laravel::test]
async fn forgot_password_is_rate_limited(app: Application) -> laravel::Result<()> {
    for _ in 0..5 {
        app.put("/forgot-password/nobody@example.com").await.assert_ok();
    }
    app.put("/forgot-password/nobody@example.com").await.assert_status(429);
    Ok(())
}

#[laravel::test]
async fn trusted_proxy_headers_isolate_clients_and_rewrite_forwarded_origin(app: Application) -> laravel::Result<()> {
    for _ in 0..5 {
        app.put("/forgot-password/trusted-a@example.com")
            .with_ip([127, 0, 0, 1])
            .header("x-forwarded-for", "203.0.113.7")
            .await
            .assert_ok();
    }
    app.put("/forgot-password/trusted-a@example.com")
        .with_ip([127, 0, 0, 1])
        .header("x-forwarded-for", "203.0.113.7")
        .await
        .assert_status(429);
    app.put("/forgot-password/trusted-b@example.com")
        .with_ip([127, 0, 0, 1])
        .header("x-forwarded-for", "203.0.113.8")
        .await
        .assert_ok();

    // Untrusted peers cannot escape their own bucket by spoofing the header.
    for _ in 0..5 {
        app.put("/forgot-password/untrusted@example.com")
            .with_ip([198, 51, 100, 10])
            .header("x-forwarded-for", "203.0.113.7")
            .await
            .assert_ok();
    }
    app.put("/forgot-password/untrusted@example.com")
        .with_ip([198, 51, 100, 10])
        .header("x-forwarded-for", "203.0.113.8")
        .await
        .assert_status(429);

    let trusted_html = app
        .get("/")
        .with_ip([127, 0, 0, 1])
        .header("x-forwarded-host", "alarm.example.com")
        .header("x-forwarded-proto", "https")
        .await
        .text();
    assert!(
        trusted_html.contains("address=\"https://alarm.example.com\""),
        "{trusted_html}"
    );
    let untrusted_html = app
        .get("/")
        .with_ip([198, 51, 100, 10])
        .header("x-forwarded-host", "alarm.example.com")
        .header("x-forwarded-proto", "https")
        .await
        .text();
    assert!(
        !untrusted_html.contains("address=\"https://alarm.example.com\""),
        "{untrusted_html}"
    );
    Ok(())
}

#[laravel::test]
async fn scheduled_cleanup_preserves_shared_alarms_and_removes_orphans(app: Application) -> laravel::Result<()> {
    let email = "cleanup-alarms@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "C", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    let token = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();

    let first = app
        .post("/api/device")
        .header("token", &token)
        .json(json!({ "deviceName": "Phone", "type": "Phone" }))
        .await;
    first.assert_ok();
    let first_id = first.json()["id"].as_str().unwrap().to_owned();
    let second = app
        .post("/api/device")
        .header("token", &token)
        .json(json!({ "deviceName": "Tablet", "type": "Tablet" }))
        .await;
    second.assert_ok();
    let second_id = second.json()["id"].as_str().unwrap().to_owned();

    let make_alarm = |label: &str, devices: Vec<String>| {
        json!({
            "occurrence": "daily",
            "time": [8, 0],
            "weekdays": 0,
            "date": [0, 0, 0],
            "label": label,
            "devices": devices,
            "snooze": [0],
            "tune": "rooster",
            "active": true,
            "modified": 1,
            "fingerprint": "cleanup-test",
            "closeTask": false
        })
    };
    app.post("/api/alarm")
        .header("token", &token)
        .json(make_alarm("Shared", vec![first_id.clone(), second_id.clone()]))
        .await
        .assert_ok();
    app.post("/api/alarm")
        .header("token", &token)
        .json(make_alarm("Orphan", vec![first_id.clone()]))
        .await
        .assert_ok();
    app.delete(format!("/api/device/{first_id}"))
        .header("token", &token)
        .await
        .assert_ok();

    let hub = app.resolve::<app::services::ws_hub::WsHub>().await;
    app::tasks::cleanup_alarms_with_no_devices(&hub).await?;

    let update = app.get("/api/update").header("token", &token).await;
    update.assert_ok();
    let alarms = update.json()["alarms"].as_array().unwrap().clone();
    assert_eq!(alarms.len(), 1);
    assert_eq!(alarms[0]["label"], "Shared");
    assert_eq!(alarms[0]["devices"], json!([first_id, second_id]));
    Ok(())
}

#[laravel::test]
async fn admin_tokens_are_revoked_on_logout_and_password_change(app: Application) -> laravel::Result<()> {
    let email = "admin-revoke@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    let next_password = "Fresh-Battery-Staple-Password-88!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "A", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    let token = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let admin_token = app
        .post("/api/admin")
        .header("token", &token)
        .json(json!({ "password": password }))
        .await
        .json()["adminToken"]
        .as_str()
        .unwrap()
        .to_owned();

    app.post("/logout").header("token", &token).await.assert_ok();
    let token = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    app.get("/admin/users")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .await
        .assert_unauthorized();

    let admin_token = app
        .post("/api/admin")
        .header("token", &token)
        .json(json!({ "password": password }))
        .await
        .json()["adminToken"]
        .as_str()
        .unwrap()
        .to_owned();
    app.put(format!("/api/edit-user/{email}"))
        .header("token", &token)
        .json(json!({
            "email": email,
            "firstName": "A",
            "lastName": "U",
            "screenName": "A U",
            "password": password,
            "changePassword": next_password
        }))
        .await
        .assert_ok();
    app.get("/admin/users")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .await
        .assert_unauthorized();
    app.post("/login")
        .json(json!({ "email": email, "password": next_password }))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn password_change_invalidates_outstanding_reset_token(app: Application) -> laravel::Result<()> {
    let email = "reset-change@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    let next_password = "Fresh-Battery-Staple-Password-88!";
    let reset_password = "Reset-Battery-Staple-Password-99!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "R", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    let token = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    app.put(format!("/forgot-password/{email}")).await.assert_ok();
    let row = db::query!("SELECT PasswordResetToken FROM users WHERE Email = {email}")
        .select_one()
        .await?
        .unwrap();
    let old_reset_token: String = row.try_get("PasswordResetToken")?;
    app.put(format!("/api/edit-user/{email}"))
        .header("token", &token)
        .json(json!({
            "email": email,
            "firstName": "R",
            "lastName": "U",
            "screenName": "R U",
            "password": password,
            "changePassword": next_password
        }))
        .await
        .assert_ok();
    app.post("/reset-password")
        .json(json!({
            "email": email,
            "passwordResetToken": old_reset_token,
            "password": reset_password,
            "confirmPassword": reset_password
        }))
        .await
        .assert_bad_request();
    app.post("/login")
        .json(json!({ "email": email, "password": next_password }))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn admin_and_owner_authorization_boundaries(app: Application) -> laravel::Result<()> {
    let owner_email = "boundary-owner@example.com";
    let member_email = "boundary-member@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": owner_email, "password": password, "firstName": "Owner", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    app.post("/register")
        .json(json!({ "email": member_email, "password": password, "firstName": "Member", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    db::query!("UPDATE users SET Active = 1 WHERE Email = {member_email}")
        .update()
        .await?;

    let owner_token = app
        .post("/login")
        .json(json!({ "email": owner_email, "password": password }))
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let member_token = app
        .post("/login")
        .json(json!({ "email": member_email, "password": password }))
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let owner_admin = app
        .post("/api/admin")
        .header("token", &owner_token)
        .json(json!({ "password": password }))
        .await
        .json()["adminToken"]
        .as_str()
        .unwrap()
        .to_owned();

    // Non-admin session cannot use a valid admin elevation token.
    app.get("/admin/users")
        .header("token", &member_token)
        .header("adminToken", &owner_admin)
        .await
        .assert_unauthorized();
    app.get("/admin/owner-settings")
        .header("token", &member_token)
        .header("adminToken", &owner_admin)
        .await
        .assert_unauthorized();

    let owner_row = db::query!("SELECT ID FROM users WHERE Email = {owner_email}")
        .select_one()
        .await?
        .unwrap();
    let owner_id: String = owner_row.try_get("ID")?;
    let member_row = db::query!("SELECT ID FROM users WHERE Email = {member_email}")
        .select_one()
        .await?
        .unwrap();
    let member_id: String = member_row.try_get("ID")?;
    app.put(format!("/admin/user/{member_id}"))
        .header("token", &owner_token)
        .header("adminToken", &owner_admin)
        .json(json!({ "active": true, "admin": true }))
        .await
        .assert_ok();

    let member_admin = app
        .post("/api/admin")
        .header("token", &member_token)
        .json(json!({ "password": password }))
        .await;
    member_admin.assert_ok();
    let member_admin_token = member_admin.json()["adminToken"].as_str().unwrap().to_owned();

    app.get("/admin/users")
        .header("token", &member_token)
        .header("adminToken", &member_admin_token)
        .await
        .assert_ok();
    for path in [
        "/admin/owner-settings",
        "/admin/push-status",
        "/admin/reliability-status",
    ] {
        app.get(path)
            .header("token", &member_token)
            .header("adminToken", &member_admin_token)
            .await
            .assert_unauthorized();
    }

    // Non-owner admin cannot modify or delete the owner account.
    app.put(format!("/admin/user/{owner_id}"))
        .header("token", &member_token)
        .header("adminToken", &member_admin_token)
        .json(json!({ "active": false, "admin": false }))
        .await
        .assert_unauthorized();
    app.delete(format!("/admin/user/{owner_id}"))
        .header("token", &member_token)
        .header("adminToken", &member_admin_token)
        .await
        .assert_unauthorized();

    // Demotion revokes the elevated admin token immediately.
    app.put(format!("/admin/user/{member_id}"))
        .header("token", &owner_token)
        .header("adminToken", &owner_admin)
        .json(json!({ "active": true, "admin": false }))
        .await
        .assert_ok();
    app.get("/admin/users")
        .header("token", &member_token)
        .header("adminToken", &member_admin_token)
        .await
        .assert_unauthorized();
    app.get("/admin/reliability-status")
        .header("token", &member_token)
        .header("adminToken", &member_admin_token)
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn qr_login_rejects_expired_deleted_and_inactive_sessions(app: Application) -> laravel::Result<()> {
    let owner_email = "qr-owner@example.com";
    let member_email = "qr-member@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": owner_email, "password": password, "firstName": "Owner", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    app.post("/register")
        .json(json!({ "email": member_email, "password": password, "firstName": "Member", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    db::query!("UPDATE users SET Active = 1 WHERE Email = {member_email}")
        .update()
        .await?;
    let member_token = app
        .post("/login")
        .json(json!({ "email": member_email, "password": password }))
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();

    let expired_qr = app.get("/api/qr-token").header("token", &member_token).await.json()["qrToken"]
        .as_str()
        .unwrap()
        .to_owned();
    db::query!("UPDATE qr SET Time = 0 WHERE Token = {expired_qr}")
        .update()
        .await?;
    app.post("/qr-login")
        .json(json!({ "qrToken": expired_qr }))
        .await
        .assert_not_found();

    let inactive_qr = app.get("/api/qr-token").header("token", &member_token).await.json()["qrToken"]
        .as_str()
        .unwrap()
        .to_owned();
    db::query!("UPDATE users SET Active = 0 WHERE Email = {member_email}")
        .update()
        .await?;
    let inactive_login = app.post("/qr-login").json(json!({ "qrToken": inactive_qr })).await;
    inactive_login.assert_ok().assert_json_path("active", json!(false));
    let inactive_token = inactive_login.json()["token"].as_str().unwrap().to_owned();
    app.get("/api/is-session-valid")
        .header("token", &inactive_token)
        .await
        .assert_unauthorized();

    db::query!("UPDATE users SET Active = 1 WHERE Email = {member_email}")
        .update()
        .await?;
    let member_token = app
        .post("/login")
        .json(json!({ "email": member_email, "password": password }))
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let deleted_qr = app.get("/api/qr-token").header("token", &member_token).await.json()["qrToken"]
        .as_str()
        .unwrap()
        .to_owned();
    db::query!("DELETE FROM users WHERE Email = {member_email}")
        .delete()
        .await?;
    app.post("/qr-login")
        .json(json!({ "qrToken": deleted_qr }))
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn payload_bounds_and_record_quotas_are_enforced(app: Application) -> laravel::Result<()> {
    let email = "limits@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "L", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    login.assert_ok();
    let token = login.json()["token"].as_str().unwrap().to_owned();
    let user_id = token[..26].to_owned();

    let device = app
        .post("/api/device")
        .header("token", &token)
        .json(json!({ "deviceName": "Phone", "type": "Phone" }))
        .await;
    device.assert_ok();
    let device_id = device.json()["id"].as_str().unwrap().to_owned();

    app.post("/api/device")
        .header("token", &token)
        .json(json!({ "deviceName": "x".repeat(129), "type": "Phone" }))
        .await
        .assert_status(400);
    app.post("/api/device")
        .header("token", &token)
        .json(json!({ "deviceName": "Tablet", "type": "x".repeat(33) }))
        .await
        .assert_status(400);

    let valid_alarm = json!({
        "occurrence": "daily",
        "time": [8, 0],
        "weekdays": 0,
        "date": [0, 0, 0],
        "label": "Wake",
        "devices": [device_id],
        "snooze": [0],
        "tune": "rooster",
        "active": true,
        "modified": 1,
        "fingerprint": "limits",
        "closeTask": false
    });
    let created = app
        .post("/api/alarm")
        .header("token", &token)
        .json(valid_alarm.clone())
        .await;
    created.assert_ok();
    let alarm_id = created.json()["id"].as_str().unwrap().to_owned();

    let long_devices: Vec<String> = (0..65).map(|index| format!("device-{index}")).collect();
    let too_long_tune = "t".repeat(129);
    for body in [
        json!({
            "occurrence": "daily", "time": [8, 0], "weekdays": 0, "date": [0, 0, 0],
            "label": "x".repeat(257), "devices": [device_id], "snooze": [0],
            "tune": "rooster", "active": true, "modified": 1, "fingerprint": "limits", "closeTask": false
        }),
        json!({
            "occurrence": "daily", "time": [8, 0], "weekdays": 0, "date": [0, 0, 0],
            "label": "Wake", "devices": long_devices, "snooze": [0],
            "tune": "rooster", "active": true, "modified": 1, "fingerprint": "limits", "closeTask": false
        }),
        json!({
            "occurrence": "daily", "time": [8, 0], "weekdays": 0, "date": [0, 0, 0],
            "label": "Wake", "devices": [device_id], "snooze": vec![0i64; 257],
            "tune": "rooster", "active": true, "modified": 1, "fingerprint": "limits", "closeTask": false
        }),
        json!({
            "occurrence": "daily", "time": [8, 0], "weekdays": 0, "date": [0, 0, 0],
            "label": "Wake", "devices": [device_id], "snooze": [0],
            "tune": too_long_tune, "active": true, "modified": 1, "fingerprint": "limits", "closeTask": false
        }),
    ] {
        app.post("/api/alarm")
            .header("token", &token)
            .json(body)
            .await
            .assert_status(400);
    }
    app.put(format!("/api/alarm/{alarm_id}"))
        .header("token", &token)
        .json(json!({
            "id": alarm_id, "occurrence": "daily", "time": [8, 0], "weekdays": 0, "date": [0, 0, 0],
            "label": "x".repeat(257), "devices": [device_id], "snooze": [0],
            "tune": "rooster", "active": true, "modified": 2, "fingerprint": "limits", "closeTask": false
        }))
        .await
        .assert_status(400);

    for body in [
        json!({
            "title": "x".repeat(257), "laps": [], "kind": "countdown",
            "durationMs": 60_000, "remainingMs": 60_000, "running": false,
            "endsAt": 0, "updated": 0, "devices": []
        }),
        json!({
            "title": "Timer", "laps": [], "kind": "stopwatch",
            "durationMs": 0, "remainingMs": 0, "running": false,
            "endsAt": 0, "updated": 0, "devices": []
        }),
    ] {
        app.post("/api/timer")
            .header("token", &token)
            .json(json!({
                "title": body["title"], "laps": if body["kind"] == "stopwatch" { vec![1u64; 10_001] } else { Vec::<u64>::new() },
                "kind": body["kind"], "durationMs": body["durationMs"], "remainingMs": body["remainingMs"],
                "running": false, "endsAt": 0, "updated": 0, "devices": []
            }))
            .await
            .assert_status(400);
    }

    let long_color_name = "c".repeat(65);
    app.post("/api/web-colors")
        .header("token", &token)
        .json(json!({
            long_color_name: { "inactive": "#111", "even": "#222", "odd": "#333", "background": "#444" }
        }))
        .await
        .assert_status(400);
    app.post("/api/web-colors")
        .header("token", &token)
        .json(json!({
            "Custom": { "inactive": "x".repeat(65), "even": "#222", "odd": "#333", "background": "#444" }
        }))
        .await
        .assert_status(400);

    db::query!(
        "WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM seq WHERE n < 100) INSERT INTO alarms (ID, User) SELECT 'quota-alarm-' || n, {user_id} FROM seq"
    )
    .insert()
    .await?;
    app.post("/api/alarm")
        .header("token", &token)
        .json(valid_alarm)
        .await
        .assert_status(400);

    db::query!(
        "WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM seq WHERE n < 100) INSERT INTO timers (ID, User) SELECT 'quota-timer-' || n, {user_id} FROM seq"
    )
    .insert()
    .await?;
    app.post("/api/timer")
        .header("token", &token)
        .json(json!({
            "title": "Timer", "laps": [], "kind": "countdown",
            "durationMs": 60_000, "remainingMs": 60_000, "running": false,
            "endsAt": 0, "updated": 0, "devices": []
        }))
        .await
        .assert_status(400);

    db::query!(
        "WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM seq WHERE n < 31) INSERT INTO devices (ID, DeviceName, DeviceType, User) SELECT 'quota-device-' || n, 'Quota Phone ' || n, 'Phone', {user_id} FROM seq"
    )
    .insert()
    .await?;
    app.post("/api/device")
        .header("token", &token)
        .json(json!({ "deviceName": "One too many", "type": "Phone" }))
        .await
        .assert_status(400);

    Ok(())
}

#[laravel::test]
async fn admin_session_can_edit_quotas_and_limits_are_enforced(app: Application) -> laravel::Result<()> {
    let email = "quotas-admin@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "Q", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await;
    login.assert_ok();
    let token = login.json()["token"].as_str().unwrap().to_owned();

    app.get("/admin/quotas")
        .header("token", &token)
        .await
        .assert_unauthorized();
    app.post("/admin/quotas")
        .header("token", &token)
        .json(json!({ "maxAlarmsPerUser": 10, "maxDevicesPerUser": 10, "maxTimersPerUser": 10 }))
        .await
        .assert_unauthorized();

    let admin = app
        .post("/api/admin")
        .header("token", &token)
        .json(json!({ "password": password }))
        .await;
    admin.assert_ok();
    let admin_token = admin.json()["adminToken"].as_str().unwrap().to_owned();

    app.get("/admin/quotas")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .await
        .assert_ok()
        .assert_json(json!({
            "maxAlarmsPerUser": 100,
            "maxDevicesPerUser": 32,
            "maxTimersPerUser": 100
        }));

    app.post("/admin/quotas")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .json(json!({ "maxAlarmsPerUser": 0, "maxDevicesPerUser": 10, "maxTimersPerUser": 10 }))
        .await
        .assert_status(400);

    app.post("/admin/quotas")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .json(json!({ "maxAlarmsPerUser": 1, "maxDevicesPerUser": 1, "maxTimersPerUser": 1 }))
        .await
        .assert_ok()
        .assert_json(json!({
            "maxAlarmsPerUser": 1,
            "maxDevicesPerUser": 1,
            "maxTimersPerUser": 1
        }));

    let device = app
        .post("/api/device")
        .header("token", &token)
        .json(json!({ "deviceName": "Phone", "type": "Phone" }))
        .await;
    device.assert_ok();
    let device_id = device.json()["id"].as_str().unwrap().to_owned();
    app.post("/api/device")
        .header("token", &token)
        .json(json!({ "deviceName": "Tablet", "type": "Tablet" }))
        .await
        .assert_status(400);

    let alarm_body = json!({
        "occurrence": "daily",
        "time": [8, 0],
        "weekdays": 0,
        "date": [0, 0, 0],
        "label": "Wake",
        "devices": [device_id],
        "snooze": [0],
        "tune": "rooster",
        "active": true,
        "modified": 1,
        "fingerprint": "quotas",
        "closeTask": false
    });
    app.post("/api/alarm")
        .header("token", &token)
        .json(alarm_body.clone())
        .await
        .assert_ok();
    app.post("/api/alarm")
        .header("token", &token)
        .json(alarm_body)
        .await
        .assert_status(400);

    let timer_body = json!({
        "title": "Tea",
        "laps": [],
        "kind": "countdown",
        "durationMs": 60_000,
        "remainingMs": 60_000,
        "running": false,
        "endsAt": 0,
        "updated": 0,
        "devices": []
    });
    app.post("/api/timer")
        .header("token", &token)
        .json(timer_body.clone())
        .await
        .assert_ok();
    app.post("/api/timer")
        .header("token", &token)
        .json(timer_body)
        .await
        .assert_status(400);

    app.post("/admin/owner-settings")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .json(json!({ "sessionLength": 60_000 }))
        .await
        .assert_ok();
    app.get("/admin/quotas")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .await
        .assert_ok()
        .assert_json(json!({
            "maxAlarmsPerUser": 1,
            "maxDevicesPerUser": 1,
            "maxTimersPerUser": 1
        }));

    Ok(())
}
