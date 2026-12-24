use std::fmt;
use std::sync::{Arc, Mutex};

use laravel::testing::prelude::*;
use serde_json::json;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

#[derive(Clone, Default)]
struct CaptureSubscriber(Arc<Mutex<Vec<String>>>);

struct CaptureVisitor(Vec<String>);

impl Visit for CaptureVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.0.push(format!("{}={:?}", field.name(), value));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.push(format!("{}={}", field.name(), value));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.0.push(format!("{}={}", field.name(), value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.0.push(format!("{}={}", field.name(), value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.0.push(format!("{}={}", field.name(), value));
    }
}

impl fmt::Debug for CaptureSubscriber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CaptureSubscriber").finish_non_exhaustive()
    }
}

impl Subscriber for CaptureSubscriber {
    fn enabled(&self, _metadata: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _span: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _span: &Id, _values: &Record<'_>) {}

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut visitor = CaptureVisitor(Vec::new());
        event.record(&mut visitor);
        let metadata = event.metadata();
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(format!(
                "{} {} {}",
                metadata.target(),
                metadata.level(),
                visitor.0.join(" ")
            ));
    }

    fn enter(&self, _span: &Id) {}

    fn exit(&self, _span: &Id) {}
}

fn capture_tracing() -> (Arc<Mutex<Vec<String>>>, tracing::subscriber::DefaultGuard) {
    let subscriber = CaptureSubscriber::default();
    let events = Arc::clone(&subscriber.0);
    let guard = tracing::subscriber::set_default(subscriber);
    (events, guard)
}

#[laravel::test]
async fn backend_logs_do_not_expose_credentials_tokens_or_qr_payloads(app: Application) {
    let (logs, _guard) = capture_tracing();
    let email = "log-redaction@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({
            "email": email,
            "password": password,
            "firstName": "Log",
            "lastName": "Redaction",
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
    let ws_token = login.json()["wsToken"].as_str().unwrap().to_owned();
    let ws_pair = login.json()["wsPair"].as_str().unwrap().to_owned();

    let qr_secret = "secret-qr-token-value-that-must-not-log";
    app.post("/qr-login")
        .json(json!({ "qrToken": qr_secret }))
        .await
        .assert_not_found();
    let invalid_token = "secret-invalid-session-token";
    app.get("/api/update")
        .header("token", invalid_token)
        .await
        .assert_unauthorized();
    app.get("/api/update").header("token", &token).await.assert_ok();

    let combined = logs.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).join("\n");
    assert!(
        combined.contains("untamo_qr"),
        "expected captured QR log event, got: {combined}"
    );
    for secret in [email, password, &token, &ws_token, &ws_pair, qr_secret, invalid_token] {
        assert!(
            !combined.contains(secret),
            "backend logs leaked secret {secret}: {combined}"
        );
    }
}
