use std::time::Duration;

use app::testing::{TEST_AUTOPUSH_VAPID_PRIVATE_KEY, TEST_AUTOPUSH_VAPID_PUBLIC_KEY};
use laravel::db;
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const PASSWORD: &str = "Correct-Horse-Battery-Staple-77!";
const UAID: &str = "01234567-89ab-cdef-0123-456789abcdef";
const CHANNEL_ID: &str = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
const ENDPOINT: &str = "https://push.example.com/wpush/v2/session-one-token";
const CHANNEL_TWO: &str = "11111111-2222-3333-4444-555555555555";

fn subscription_body(endpoint: &str, uaid: &str, channel_id: &str) -> Value {
    json!({
        "provider": "autopush",
        "transport": "fcm",
        "endpoint": endpoint,
        "uaid": uaid,
        "channelID": channel_id,
    })
}

async fn register_and_login(app: &Application, email: &str) -> laravel::Result<String> {
    app.post("/register")
        .json(json!({
            "email": email,
            "password": PASSWORD,
            "firstName": "Push",
            "lastName": "Tester",
            "question": ""
        }))
        .await
        .assert_ok();

    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": PASSWORD }))
        .await;
    login.assert_ok();
    Ok(login.json()["token"].as_str().unwrap().to_owned())
}

async fn login(app: &Application, email: &str) -> String {
    let login = app
        .post("/login")
        .json(json!({ "email": email, "password": PASSWORD }))
        .await;
    login.assert_ok();
    login.json()["token"].as_str().unwrap().to_owned()
}

async fn register_bridge(app: &Application, fcm_token: &str, channel_id: &str) -> Value {
    let response = app
        .post("/v1/fcm/untamo/registration")
        .json(json!({
            "token": fcm_token,
            "key": TEST_AUTOPUSH_VAPID_PUBLIC_KEY,
            "channelID": channel_id,
        }))
        .await;
    response.assert_ok();
    response.json().clone()
}

async fn subscribe_bridge(app: &Application, token: &str, registration: &Value) {
    app.post("/api/push/subscription")
        .header("token", token)
        .json(json!({
            "provider": "autopush",
            "transport": "fcm",
            "endpoint": registration["endpoint"],
            "uaid": registration["uaid"],
            "channelID": registration["channelID"],
        }))
        .await
        .assert_ok()
        .assert_json(json!({ "message": "Push subscription saved" }));
}

async fn subscription_count() -> laravel::Result<i64> {
    let row = db::query!("SELECT COUNT(*) AS count FROM push_subscriptions")
        .select_one()
        .await?
        .unwrap();
    row.try_get("count")
}

async fn admin_token(app: &Application, token: &str) -> String {
    let admin = app
        .post("/api/admin")
        .header("token", token)
        .json(json!({ "password": PASSWORD }))
        .await;
    admin.assert_ok();
    admin.json()["adminToken"].as_str().unwrap().to_owned()
}

fn fcm_token_response() -> Value {
    json!({
        "access_token": "test-access-token",
        "expires_in": 3600,
        "token_type": "Bearer",
    })
}

fn fcm_requests(http: &laravel::http::client::HttpFake) -> Vec<laravel::http::client::Request> {
    http.sent()
        .into_iter()
        .filter(|request| request.url().starts_with("https://fcm.googleapis.com/"))
        .collect()
}

#[laravel::test]
async fn push_config_is_disabled_by_default(app: Application) -> laravel::Result<()> {
    let token = register_and_login(&app, "push-disabled@example.com").await?;

    app.get("/api/push/config")
        .header("token", &token)
        .await
        .assert_ok()
        .assert_exact_json(json!({ "enabled": false }));

    app.post("/api/push/subscription")
        .header("token", &token)
        .json(subscription_body(ENDPOINT, UAID, CHANNEL_ID))
        .await
        .assert_server_error()
        .assert_json(json!({ "message": "Push is not configured" }));

    app.post("/v1/fcm/untamo/registration")
        .json(json!({ "token": "fcm-token-12345" }))
        .await
        .assert_server_error()
        .assert_json(json!({ "message": "Push is not configured" }));

    app.get("/api/push/config").await.assert_unauthorized();
    app.post("/api/push/subscription")
        .json(subscription_body(ENDPOINT, UAID, CHANNEL_ID))
        .await
        .assert_unauthorized();
    app.delete("/api/push/subscription").await.assert_unauthorized();

    Ok(())
}

#[laravel::test(app = app::testing::create_push)]
async fn push_config_and_subscription_lifecycle(app: Application) -> laravel::Result<()> {
    let token = register_and_login(&app, "push-lifecycle@example.com").await?;

    app.get("/api/push/config")
        .header("token", &token)
        .await
        .assert_ok()
        .assert_exact_json(json!({
            "enabled": true,
            "provider": "autopush",
            "endpointBase": "https://push.example.com",
            "appId": "untamo",
            "vapidPublicKey": TEST_AUTOPUSH_VAPID_PUBLIC_KEY,
        }));

    let invalid = [
        json!({
            "provider": "other", "transport": "fcm", "endpoint": ENDPOINT,
            "uaid": UAID, "channelID": CHANNEL_ID
        }),
        json!({
            "provider": "autopush", "transport": "apns", "endpoint": ENDPOINT,
            "uaid": UAID, "channelID": CHANNEL_ID
        }),
        json!({
            "provider": "autopush", "transport": "fcm", "endpoint": "https://evil.example/wpush/v2/token",
            "uaid": UAID, "channelID": CHANNEL_ID
        }),
        json!({
            "provider": "autopush", "transport": "fcm", "endpoint": "https://push.example.com/wpush/v1/token",
            "uaid": UAID, "channelID": CHANNEL_ID
        }),
        json!({
            "provider": "autopush", "transport": "fcm", "endpoint": ENDPOINT,
            "uaid": "not-a-uuid", "channelID": CHANNEL_ID
        }),
        json!({
            "provider": "autopush", "transport": "fcm", "endpoint": ENDPOINT,
            "uaid": UAID, "channelID": "not-a-uuid"
        }),
    ];
    for body in invalid {
        app.post("/api/push/subscription")
            .header("token", &token)
            .json(body)
            .await
            .assert_bad_request();
    }
    assert_eq!(subscription_count().await?, 0);

    app.post("/api/push/subscription")
        .header("token", &token)
        .json(subscription_body(ENDPOINT, UAID, CHANNEL_ID))
        .await
        .assert_ok()
        .assert_json(json!({ "message": "Push subscription saved" }));
    let row = db::query!("SELECT UserID, Endpoint, UAID, ChannelID, FailureCount FROM push_subscriptions")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<String>("UserID")?.len(), 26);
    assert_eq!(row.try_get::<String>("Endpoint")?, ENDPOINT);
    assert_eq!(row.try_get::<String>("UAID")?, UAID);
    assert_eq!(row.try_get::<String>("ChannelID")?, CHANNEL_ID);
    assert_eq!(row.try_get::<i64>("FailureCount")?, 0);

    let updated_endpoint = "https://push.example.com/wpush/v2/updated-token";
    app.post("/api/push/subscription")
        .header("token", &token)
        .json(subscription_body(updated_endpoint, UAID, CHANNEL_TWO))
        .await
        .assert_ok();
    assert_eq!(subscription_count().await?, 1);
    let row = db::query!("SELECT Endpoint, ChannelID FROM push_subscriptions")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<String>("Endpoint")?, updated_endpoint);
    assert_eq!(row.try_get::<String>("ChannelID")?, CHANNEL_TWO);

    app.delete("/api/push/subscription")
        .header("token", &token)
        .await
        .assert_ok()
        .assert_json(json!({ "message": "Push subscription removed" }));
    assert_eq!(subscription_count().await?, 0);

    app.post("/api/push/subscription")
        .header("token", &token)
        .json(subscription_body(ENDPOINT, UAID, CHANNEL_ID))
        .await
        .assert_ok();
    app.post("/logout").header("token", &token).await.assert_ok();
    assert_eq!(subscription_count().await?, 0);

    // Keep the test constants used by the test module honest.
    assert_ne!(TEST_AUTOPUSH_VAPID_PRIVATE_KEY, TEST_AUTOPUSH_VAPID_PUBLIC_KEY);

    Ok(())
}

#[laravel::test(app = app::testing::create_push)]
async fn push_bridge_registration_token_refresh_keepalive_and_unregister(app: Application) -> laravel::Result<()> {
    app.post("/v1/fcm/other/registration")
        .json(json!({ "token": "fcm-token-12345" }))
        .await
        .assert_not_found();
    app.post("/v1/fcm/untamo/registration")
        .json(json!({ "token": "short" }))
        .await
        .assert_bad_request();
    app.post("/v1/fcm/untamo/registration")
        .json(json!({
            "token": "fcm-token-12345",
            "key": "wrong-key",
        }))
        .await
        .assert_bad_request();
    app.post("/v1/fcm/untamo/registration")
        .json(json!({
            "token": "fcm-token-12345",
            "channelID": "not-a-uuid",
        }))
        .await
        .assert_bad_request();

    let registration = register_bridge(&app, "fcm-token-12345", CHANNEL_ID).await;
    let uaid = registration["uaid"].as_str().unwrap().to_owned();
    assert_eq!(registration["channelID"], CHANNEL_ID);
    let endpoint = registration["endpoint"].as_str().unwrap();
    assert!(endpoint.starts_with("https://push.example.com/wpush/v2/"), "{endpoint}");
    let secret = registration["secret"].as_str().unwrap().to_owned();
    assert!(secret.len() >= 32);

    let row = db::query!("SELECT FCMToken, SecretHash FROM push_bridge_users WHERE UAID = {uaid}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<String>("FCMToken")?, "fcm-token-12345");
    assert_ne!(row.try_get::<String>("SecretHash")?, secret);
    assert_eq!(row.try_get::<String>("SecretHash")?.len(), 64);

    let path = format!("/v1/fcm/untamo/registration/{uaid}");
    app.get(&path).await.assert_unauthorized();
    app.get(&path)
        .header("authorization", "Bearer wrong-secret")
        .await
        .assert_unauthorized();
    app.get(&path)
        .header("authorization", format!("Bearer {secret}"))
        .await
        .assert_ok()
        .assert_json_path("channelIDs.0", json!(CHANNEL_ID));

    app.put(&path)
        .header("authorization", format!("Bearer {secret}"))
        .json(json!({ "token": "fcm-token-refreshed" }))
        .await
        .assert_ok();
    let row = db::query!("SELECT FCMToken FROM push_bridge_users WHERE UAID = {uaid}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<String>("FCMToken")?, "fcm-token-refreshed");

    app.delete(&path)
        .header("authorization", "Bearer wrong-secret")
        .await
        .assert_unauthorized();
    app.delete(&path)
        .header("authorization", format!("Bearer {secret}"))
        .await
        .assert_ok();
    app.get(&path)
        .header("authorization", format!("Bearer {secret}"))
        .await
        .assert_not_found();
    let row = db::query!("SELECT COUNT(*) AS count FROM push_bridge_channels")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<i64>("count")?, 0);

    Ok(())
}

#[laravel::test(app = app::testing::create_push)]
async fn mutations_wake_other_sessions_via_fcm_and_coalesce(app: Application) -> laravel::Result<()> {
    let first_token = register_and_login(&app, "push-trigger@example.com").await?;
    let second_token = login(&app, "push-trigger@example.com").await;

    let first_registration = register_bridge(&app, "fcm-token-first", CHANNEL_ID).await;
    let second_registration = register_bridge(&app, "fcm-token-second", CHANNEL_TWO).await;
    subscribe_bridge(&app, &first_token, &first_registration).await;
    subscribe_bridge(&app, &second_token, &second_registration).await;
    let second_endpoint = second_registration["endpoint"].as_str().unwrap();

    let http = client::fake()
        .prevent_stray_requests()
        .with(
            "oauth2.googleapis.com/token",
            client::response().json(fcm_token_response()),
        )
        .with(
            "fcm.googleapis.com/*",
            client::response().json(json!({"name": "projects/untamo-test/messages/test"})),
        );

    // Two mutations from one session should coalesce into one wake-up for the other session.
    for title in ["First timer", "Second timer"] {
        app.post("/api/timer")
            .header("token", &first_token)
            .json(json!({ "title": title, "laps": [] }))
            .await
            .assert_ok();
    }

    tokio::time::sleep(Duration::from_millis(600)).await;

    let sent = http.sent();
    let fcm = fcm_requests(&http);
    assert_eq!(fcm.len(), 1, "expected one coalesced FCM delivery, sent: {sent:?}");
    let token_request = sent
        .iter()
        .find(|request| request.url().starts_with("https://oauth2.googleapis.com/token"))
        .expect("oauth token request");
    let token_body = String::from_utf8_lossy(token_request.body());
    assert!(token_body.contains("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer"));
    assert!(token_body.contains("assertion="));
    let request = &fcm[0];
    assert_eq!(request.method(), "POST");
    assert!(request.url().ends_with("/v1/projects/untamo-test/messages:send"));
    assert_eq!(request.header("authorization"), Some("Bearer test-access-token"));
    let body: Value = request.json().unwrap();
    assert_eq!(body["message"]["token"], "fcm-token-second");
    assert_eq!(body["message"]["android"]["data"]["chid"], CHANNEL_TWO);
    assert_eq!(body["message"]["android"]["ttl"], "300s");
    assert_eq!(body["message"].get("notification"), None);
    assert!(body["message"].get("data").is_none());

    let row =
        db::query!("SELECT LastSuccessAt, FailureCount FROM push_subscriptions WHERE Endpoint = {second_endpoint}")
            .select_one()
            .await?
            .unwrap();
    assert!(row.try_get::<i64>("LastSuccessAt")? > 0);
    assert_eq!(row.try_get::<i64>("FailureCount")?, 0);

    Ok(())
}

#[laravel::test(app = app::testing::create_push)]
async fn push_delivery_prunes_gone_and_does_not_retry_bad_requests(app: Application) -> laravel::Result<()> {
    let token = register_and_login(&app, "push-errors@example.com").await?;
    let registration = register_bridge(&app, "fcm-token-errors", CHANNEL_ID).await;
    subscribe_bridge(&app, &token, &registration).await;
    let origin_token = login(&app, "push-errors@example.com").await;

    let http = client::fake()
        .prevent_stray_requests()
        .with(
            "oauth2.googleapis.com/token",
            client::response().json(fcm_token_response()),
        )
        .with("fcm.googleapis.com/*", client::response().status(403));
    app.post("/api/timer")
        .header("token", &origin_token)
        .json(json!({ "title": "Trigger bad request", "laps": [] }))
        .await
        .assert_ok();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(fcm_requests(&http).len(), 1);
    assert_eq!(subscription_count().await?, 1);

    let row = db::query!("SELECT FailureCount FROM push_subscriptions")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<i64>("FailureCount")?, 1);

    drop(http);
    let http = client::fake()
        .prevent_stray_requests()
        .with("fcm.googleapis.com/*", client::response().status(404));
    app.post("/api/timer")
        .header("token", &origin_token)
        .json(json!({ "title": "Trigger gone", "laps": [] }))
        .await
        .assert_ok();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(fcm_requests(&http).len(), 1);
    assert_eq!(subscription_count().await?, 0);
    let row = db::query!("SELECT COUNT(*) AS count FROM push_bridge_users")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<i64>("count")?, 0);

    Ok(())
}

#[laravel::test(app = app::testing::create_push)]
async fn web_push_subscription_validates_and_delivers_bodyless_wake(app: Application) -> laravel::Result<()> {
    let token = register_and_login(&app, "webpush@example.com").await?;
    let origin_token = login(&app, "webpush@example.com").await;

    let invalid = [
        "https://evil.example/fcm/send/token",
        "https://fcm.googleapis.com/not-a-push-path",
        "http://fcm.googleapis.com/fcm/send/token",
        "https://fcm.googleapis.com:8443/fcm/send/token",
        "https://user@fcm.googleapis.com/fcm/send/token",
        "https://fcm.googleapis.com/fcm/send/",
    ];
    for endpoint in invalid {
        app.post("/api/push/subscription")
            .header("token", &token)
            .json(json!({
                "provider": "webpush",
                "transport": "webpush",
                "endpoint": endpoint,
            }))
            .await
            .assert_bad_request();
    }
    assert_eq!(subscription_count().await?, 0);

    let endpoint = "https://fcm.googleapis.com/fcm/send/web-token-123";
    app.post("/api/push/subscription")
        .header("token", &token)
        .json(json!({
            "provider": "webpush",
            "transport": "webpush",
            "endpoint": endpoint,
        }))
        .await
        .assert_ok()
        .assert_json(json!({ "message": "Push subscription saved" }));
    let row = db::query!("SELECT Provider, Transport, Endpoint, UAID, ChannelID FROM push_subscriptions")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<String>("Provider")?, "webpush");
    assert_eq!(row.try_get::<String>("Transport")?, "webpush");
    assert_eq!(row.try_get::<String>("Endpoint")?, endpoint);
    assert_eq!(row.try_get::<String>("UAID")?, "");
    assert_eq!(row.try_get::<String>("ChannelID")?, "");

    let http = client::fake()
        .prevent_stray_requests()
        .with("fcm.googleapis.com/fcm/send/*", client::response().status(201));
    app.post("/api/timer")
        .header("token", &origin_token)
        .json(json!({ "title": "Wake web", "laps": [] }))
        .await
        .assert_ok();
    tokio::time::sleep(Duration::from_millis(500)).await;

    let sent = http.sent();
    assert_eq!(sent.len(), 1, "expected one web push request, sent: {sent:?}");
    let request = &sent[0];
    assert_eq!(request.method(), "POST");
    assert_eq!(request.url(), endpoint);
    assert_eq!(request.header("ttl"), Some("300"));
    assert_eq!(request.header("topic"), Some("untamo-sync"));
    assert!(request.body().is_empty());
    let authorization = request.header("authorization").expect("vapid authorization");
    let token_part = authorization
        .strip_prefix("vapid t=")
        .and_then(|rest| rest.split(',').next())
        .expect("vapid token");
    let claims_part = token_part.split('.').nth(1).expect("jwt claims");
    use base64::Engine as _;
    let claims: Value = serde_json::from_slice(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(claims_part)
            .expect("decode claims"),
    )
    .expect("claims json");
    assert_eq!(claims["aud"], "https://fcm.googleapis.com");
    assert_eq!(claims["sub"], "mailto:admin@example.com");

    app.get("/admin/push-status")
        .header("token", &token)
        .await
        .assert_unauthorized();
    let admin_token = admin_token(&app, &token).await;
    let status = app
        .get("/admin/push-status")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .await;
    status.assert_ok();
    let status = status.json().clone();
    assert_eq!(status["enabled"], true);
    assert_eq!(status["provider"], "autopush");
    assert_eq!(status["integratedFcm"], true);
    assert_eq!(status["subscriptions"], 1);
    assert_eq!(status["webPushSubscriptions"], 1);
    assert_eq!(status["autopushSubscriptions"], 0);
    assert_eq!(status["deliveryAttempts"], 1);
    assert_eq!(status["deliverySuccesses"], 1);
    assert_eq!(status["deliveryFailures"], 0);
    assert_eq!(status["deliveryRetries"], 0);
    assert!(status["lastSuccessAt"].as_u64().unwrap() > 0);
    assert!(status["lastDeliveryLatencyMs"].as_u64().is_some());
    assert!(status["maxDeliveryLatencyMs"].as_u64().is_some());
    assert!(status["averageDeliveryLatencyMs"].as_u64().is_some());
    assert_eq!(status["lastFailureAt"], 0);
    assert!(status["lastError"].is_null());

    Ok(())
}

#[laravel::test(app = app::testing::create_push)]
async fn web_push_prunes_gone_subscription_and_reports_status(app: Application) -> laravel::Result<()> {
    let token = register_and_login(&app, "webpush-prune@example.com").await?;
    let origin_token = login(&app, "webpush-prune@example.com").await;
    let endpoint = "https://fcm.googleapis.com/fcm/send/web-token-prune";
    app.post("/api/push/subscription")
        .header("token", &token)
        .json(json!({
            "provider": "webpush",
            "transport": "webpush",
            "endpoint": endpoint,
        }))
        .await
        .assert_ok();
    let admin_token = admin_token(&app, &token).await;

    let http = client::fake()
        .prevent_stray_requests()
        .with("fcm.googleapis.com/fcm/send/*", client::response().status(410));
    app.post("/api/timer")
        .header("token", &origin_token)
        .json(json!({ "title": "Prune web push", "laps": [] }))
        .await
        .assert_ok();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(http.sent().len(), 1);
    assert_eq!(subscription_count().await?, 0);

    let status = app
        .get("/admin/push-status")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .await;
    status.assert_ok();
    let status = status.json().clone();
    assert_eq!(status["deliveryAttempts"], 1);
    assert_eq!(status["deliveryPruned"], 1);
    assert_eq!(status["subscriptions"], 0);
    assert_eq!(status["webPushSubscriptions"], 0);
    assert_eq!(status["deliveryFailures"], 0);
    assert_eq!(status["configErrors"], 0);

    Ok(())
}

#[laravel::test(app = app::testing::create_push)]
async fn web_push_config_errors_and_retries_update_health_metrics(app: Application) -> laravel::Result<()> {
    let token = register_and_login(&app, "webpush-health@example.com").await?;
    let origin_token = login(&app, "webpush-health@example.com").await;
    let endpoint = "https://fcm.googleapis.com/fcm/send/web-token-health";
    app.post("/api/push/subscription")
        .header("token", &token)
        .json(json!({
            "provider": "webpush",
            "transport": "webpush",
            "endpoint": endpoint,
        }))
        .await
        .assert_ok();
    let admin_token = admin_token(&app, &token).await;

    let http = client::fake()
        .prevent_stray_requests()
        .with("fcm.googleapis.com/fcm/send/*", client::response().status(403));
    app.post("/api/timer")
        .header("token", &origin_token)
        .json(json!({ "title": "Trigger config error", "laps": [] }))
        .await
        .assert_ok();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(http.sent().len(), 1);
    drop(http);

    let status = app
        .get("/admin/push-status")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .await;
    status.assert_ok();
    let status = status.json().clone();
    assert_eq!(status["deliveryAttempts"], 1);
    assert_eq!(status["deliverySuccesses"], 0);
    assert_eq!(status["configErrors"], 1);
    assert_eq!(status["subscriptions"], 1);
    assert!(status["lastFailureAt"].as_u64().unwrap() > 0);
    assert!(status["lastError"].as_str().unwrap().contains("VAPID"));

    let http = client::fake().prevent_stray_requests().with(
        "fcm.googleapis.com/fcm/send/*",
        client::sequence()
            .push(client::response().status(503))
            .push(client::response().status(503))
            .push(client::response().status(503)),
    );
    app.post("/api/timer")
        .header("token", &origin_token)
        .json(json!({ "title": "Trigger retry failure", "laps": [] }))
        .await
        .assert_ok();
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert_eq!(http.sent().len(), 3);
    drop(http);

    let status = app
        .get("/admin/push-status")
        .header("token", &token)
        .header("adminToken", &admin_token)
        .await;
    status.assert_ok();
    let status = status.json().clone();
    assert_eq!(status["deliveryAttempts"], 4);
    assert_eq!(status["deliveryRetries"], 2);
    assert_eq!(status["deliveryFailures"], 1);
    assert_eq!(status["configErrors"], 1);
    assert_eq!(status["subscriptions"], 1);
    assert!(status["lastError"].as_str().unwrap().contains("failed after retries"));
    let row = db::query!("SELECT FailureCount FROM push_subscriptions")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<i64>("FailureCount")?, 2);

    Ok(())
}

#[laravel::test(app = app::testing::create_push)]
async fn transient_push_failures_retry_then_mark_success(app: Application) -> laravel::Result<()> {
    let token = register_and_login(&app, "push-retry@example.com").await?;
    let registration = register_bridge(&app, "fcm-token-retry", CHANNEL_ID).await;
    subscribe_bridge(&app, &token, &registration).await;
    let origin_token = login(&app, "push-retry@example.com").await;

    let http = client::fake()
        .prevent_stray_requests()
        .with(
            "oauth2.googleapis.com/token",
            client::response().json(fcm_token_response()),
        )
        .with(
            "fcm.googleapis.com/*",
            client::sequence()
                .push(client::response().status(503))
                .push(client::response().json(json!({"name": "projects/untamo-test/messages/test"}))),
        );
    app.post("/api/timer")
        .header("token", &origin_token)
        .json(json!({ "title": "Trigger retry", "laps": [] }))
        .await
        .assert_ok();
    tokio::time::sleep(Duration::from_millis(1_000)).await;
    assert_eq!(fcm_requests(&http).len(), 2);

    let row = db::query!("SELECT LastSuccessAt, FailureCount FROM push_subscriptions")
        .select_one()
        .await?
        .unwrap();
    assert!(row.try_get::<i64>("LastSuccessAt")? > 0);
    assert_eq!(row.try_get::<i64>("FailureCount")?, 0);

    Ok(())
}
