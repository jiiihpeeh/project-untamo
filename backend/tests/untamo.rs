use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use sha2::{Digest, Sha512};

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
async fn protected_routes_require_a_valid_session(app: Application) {
    app.get("/api/user").await.assert_unauthorized();
    app.get("/api/user")
        .header("token", "not-a-token")
        .await
        .assert_unauthorized();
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
    assert_eq!(alarm_json["time"], json!([8, 0]));
    assert_eq!(alarm_json["date"], json!([2024, 1, 1]));

    app.put(format!("/api/alarm/{alarm_id}"))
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
        .await
        .assert_ok()
        .assert_json_path("label", json!("Updated"));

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
async fn activation_checks_the_captcha_hash_and_activates_the_user(app: Application) -> laravel::Result<()> {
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

    let captcha = app.get("/api/activation-captcha").header("token", &token).await;
    captcha.assert_ok();
    let digest = hex::encode(Sha512::digest(captcha.bytes()));
    let answer = &digest[5..9];

    let row = db::query!("SELECT ID, Activate FROM users WHERE Email = {email}")
        .select_one()
        .await?
        .unwrap();
    let activate: String = row.try_get("Activate")?;

    app.post("/api/activate-account")
        .header("token", &token)
        .json(json!({ "verification": activate, "captcha": answer, "accepted": true }))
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
