use std::io::Read as _;

use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn decompress_brotli(bytes: &[u8]) -> Vec<u8> {
    let mut reader = brotli::Decompressor::new(bytes, 4096);
    let mut out = Vec::new();
    reader.read_to_end(&mut out).expect("decompress brotli body");
    out
}

fn vary_contains(response: &TestResponse, token: &str) -> bool {
    response
        .headers()
        .get_all("vary")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|item| item.trim().eq_ignore_ascii_case(token))
}

#[laravel::test]
async fn brotli_compresses_dynamic_json_and_cbor_messages(app: Application) -> laravel::Result<()> {
    let email = "brotli@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";

    let register = app
        .post("/register")
        .header("accept-encoding", "br")
        .json(json!({
            "email": email,
            "password": password,
            "firstName": "Brotli",
            "lastName": "User",
            "question": ""
        }))
        .await;
    register.assert_ok();
    assert_eq!(register.header("content-encoding"), Some("br"));
    assert_eq!(register.header("content-type"), Some("application/json"));
    assert!(vary_contains(&register, "accept-encoding"));
    let decoded = decompress_brotli(register.bytes());
    let value: Value = serde_json::from_slice(&decoded).expect("decompressed JSON");
    assert_eq!(value, json!({ "message": "User registered" }));

    let login = app
        .post("/login")
        .header("accept-encoding", "br")
        .json(json!({ "email": email, "password": password }))
        .await;
    login.assert_ok();
    assert_eq!(login.header("content-encoding"), Some("br"));
    let login_value: Value =
        serde_json::from_slice(&decompress_brotli(login.bytes())).expect("decompressed login JSON");
    let token = login_value["token"].as_str().unwrap().to_owned();

    // CBOR REST responses are compressed with Brotli on the fly too.
    let user = app
        .get("/api/user")
        .header("token", &token)
        .header("accept", "application/cbor")
        .header("accept-encoding", "br")
        .await;
    user.assert_ok();
    assert_eq!(user.header("content-type"), Some("application/cbor"));
    assert_eq!(user.header("content-encoding"), Some("br"));
    assert!(vary_contains(&user, "accept"));
    assert!(vary_contains(&user, "content-type"));
    assert!(vary_contains(&user, "accept-encoding"));
    let user_value: ciborium::Value =
        ciborium::from_reader(decompress_brotli(user.bytes()).as_slice()).expect("decompressed CBOR");
    let user_value: Value = user_value.deserialized().expect("deserialize CBOR");
    assert_eq!(user_value["email"], email);

    // Without Accept-Encoding: br the same message is not compressed.
    let plain = app
        .get("/api/user")
        .header("token", &token)
        .header("accept", "application/cbor")
        .await;
    plain.assert_ok();
    assert_eq!(plain.header("content-encoding"), None);
    let plain_value: ciborium::Value = ciborium::from_reader(plain.bytes().as_ref()).expect("plain CBOR");
    assert!(plain_value.deserialized::<Value>().is_ok());

    // Explicitly refusing br keeps the response uncompressed.
    let refused = app
        .get("/api/user")
        .header("token", &token)
        .header("accept-encoding", "br;q=0, identity")
        .await;
    refused.assert_ok();
    assert_eq!(refused.header("content-encoding"), None);

    // Dynamic HTML (SPA fallback `/`) is compressed on the fly.
    let html = app.get("/").header("accept-encoding", "br").await;
    html.assert_ok();
    assert_eq!(html.header("content-type"), Some("text/html; charset=utf-8"));
    assert_eq!(html.header("content-encoding"), Some("br"));
    let html_text = String::from_utf8(decompress_brotli(html.bytes())).expect("HTML after Brotli");
    assert!(html_text.to_ascii_lowercase().contains("<!doctype html>"));

    Ok(())
}

#[laravel::test]
async fn brotli_skips_precompressed_assets_and_binary_media(app: Application) -> laravel::Result<()> {
    // `/index.html` and `/style.css` are served from precompressed `.br` sidecars.
    // They must be delivered as-is (one Brotli layer), never compressed a second time.
    for (path, expected) in [("/index.html", "<!doctype html>"), ("/style.css", "body")] {
        let response = app.get(path).header("accept-encoding", "br").await;
        response.assert_ok();
        assert_eq!(response.header("content-encoding"), Some("br"), "{path}");
        assert!(vary_contains(&response, "accept-encoding"), "{path}");
        let decoded = decompress_brotli(response.bytes());
        let text = String::from_utf8(decoded).unwrap_or_else(|_| panic!("{path} appears to be double-compressed"));
        assert!(
            text.to_ascii_lowercase().contains(&expected.to_ascii_lowercase()),
            "{path} did not decompress to expected content"
        );
    }

    // Direct requests for a sidecar are binary/octet-stream and stay untouched.
    let sidecar = app.get("/style.css.br").header("accept-encoding", "br").await;
    sidecar.assert_ok();
    assert_eq!(sidecar.header("content-encoding"), None);

    // Register + login to reach an embedded binary audio asset.
    let email = "brotli-binary@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({
            "email": email,
            "password": password,
            "firstName": "Binary",
            "lastName": "User",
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

    // Already-compressed audio media is not re-compressed even when br is accepted.
    let audio = app
        .get("/audio-resources/analog-watch.opus")
        .header("token", &token)
        .header("accept-encoding", "br")
        .await;
    audio.assert_ok();
    assert_eq!(audio.header("content-type"), Some("audio/opus"));
    assert_eq!(audio.header("content-encoding"), None);
    assert!(!audio.bytes().is_empty());

    Ok(())
}
