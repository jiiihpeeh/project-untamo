use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{
    ErrorResponse, Request as WsRequest, Response as WsResponse,
};
use untamo_core::api::wire::{CBOR_MEDIA_TYPE, CBOR_WS_SUBPROTOCOL, JSON_MEDIA_TYPE, WireMode};
use untamo_core::models::{
    ActionEnvelope, Device, DeviceType, RegisterCheckResponse, RegisterRequest, UserInfo,
};
use untamo_core::{ActionEvent, ApiClient, action_socket_loop, check_password_strength};

#[derive(Debug)]
struct CapturedHttp {
    head: String,
    body: Vec<u8>,
}

impl CapturedHttp {
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            if key.trim().eq_ignore_ascii_case(name) {
                Some(value.trim().to_owned())
            } else {
                None
            }
        })
    }

    fn content_type(&self) -> Option<String> {
        self.header("content-type").map(|value| {
            value
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
    }

    fn body_json(&self) -> Value {
        let body = if self
            .header("content-encoding")
            .is_some_and(|value| value.eq_ignore_ascii_case("br"))
        {
            untamo_core::api::wire::decompress_brotli(&self.body)
                .expect("valid Brotli request body")
        } else {
            self.body.clone()
        };
        match self.content_type().as_deref() {
            Some(CBOR_MEDIA_TYPE) => {
                ciborium::from_reader::<Value, _>(body.as_slice()).expect("valid CBOR body")
            }
            _ => serde_json::from_slice(&body).expect("valid JSON body"),
        }
    }
}

async fn read_http_request(socket: &mut TcpStream) -> CapturedHttp {
    let mut request = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let read = socket.read(&mut buffer).await.unwrap_or(0);
        if read == 0 {
            break;
        }
        request.extend_from_slice(&buffer[..read]);
        let Some(head_end) = request.windows(4).position(|window| window == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&request[..head_end]).to_string();
        let content_length = head
            .lines()
            .skip(1)
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                if name.trim().eq_ignore_ascii_case("content-length") {
                    value.trim().parse::<usize>().ok()
                } else {
                    None
                }
            })
            .unwrap_or(0);
        let body_start = head_end + 4;
        if request.len() >= body_start + content_length {
            return CapturedHttp {
                head,
                body: request[body_start..body_start + content_length].to_vec(),
            };
        }
    }
    panic!("connection ended before a full HTTP request was read");
}

fn cbor_http(status: &str, value: &impl Serialize) -> Vec<u8> {
    let mut body = Vec::new();
    ciborium::into_writer(value, &mut body).expect("encode CBOR response");
    raw_http(status, CBOR_MEDIA_TYPE, &body)
}

fn json_http(status: &str, body: &str) -> Vec<u8> {
    raw_http(status, JSON_MEDIA_TYPE, body.as_bytes())
}

fn raw_http(status: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
    let mut response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    response
}

async fn spawn_http_server<F>(
    count: usize,
    respond: F,
) -> (String, tokio::task::JoinHandle<Vec<CapturedHttp>>)
where
    F: Fn(usize, &CapturedHttp) -> Vec<u8> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let mut captured = Vec::with_capacity(count);
        for index in 0..count {
            let (mut socket, _) = listener.accept().await.unwrap();
            let request = read_http_request(&mut socket).await;
            let response = respond(index, &request);
            captured.push(request);
            let _ = socket.write_all(&response).await;
            let _ = socket.shutdown().await;
        }
        captured
    });
    (format!("http://{address}"), task)
}

#[tokio::test]
async fn api_client_roundtrips_cbor_and_decodes_cbor_errors() {
    let (base, server) = spawn_http_server(3, |index, _request| match index {
        0 => cbor_http(
            "200 OK",
            &json!({
                "email": "cbor@example.com",
                "screenName": "Cbor User",
                "firstName": "Cbor",
                "lastName": "User",
                "active": true,
                "admin": false,
                "owner": true,
            }),
        ),
        1 => cbor_http(
            "201 Created",
            &json!({ "id": "dev-1", "deviceName": "Phone", "type": "Phone" }),
        ),
        _ => cbor_http("401 Unauthorized", &json!({ "message": "Session expired" })),
    })
    .await;

    let mut client = ApiClient::new(&base);
    client.set_token("session-token");

    let user: UserInfo = client.get_user().await.expect("CBOR user response");
    assert_eq!(user.email, "cbor@example.com");
    assert_eq!(user.screen_name, "Cbor User");
    assert!(user.active && user.owner);

    let device: Device = client
        .create_device("Phone", DeviceType::Phone)
        .await
        .expect("CBOR device response");
    assert_eq!(device.id, "dev-1");
    assert_eq!(device.device_name, "Phone");

    let error = client.get_user().await.expect_err("CBOR 401 error");
    assert!(error.is_unauthorized());
    assert_eq!(error.message, "Session expired");

    let requests = server.await.unwrap();
    assert_eq!(requests.len(), 3);
    assert_eq!(
        requests[0].header("accept").as_deref(),
        Some(CBOR_MEDIA_TYPE)
    );
    assert_eq!(
        requests[0].header("token").as_deref(),
        Some("session-token")
    );
    assert_eq!(requests[1].content_type().as_deref(), Some(CBOR_MEDIA_TYPE));
    assert_eq!(
        requests[1].header("content-encoding").as_deref(),
        Some("br")
    );
    assert_eq!(
        requests[1].header("accept").as_deref(),
        Some(CBOR_MEDIA_TYPE)
    );
    assert_eq!(
        requests[1].body_json(),
        json!({ "id": "", "deviceName": "Phone", "type": "Phone" })
    );
    assert_eq!(
        requests[2].header("accept").as_deref(),
        Some(CBOR_MEDIA_TYPE)
    );
}

#[tokio::test]
async fn api_client_decodes_json_and_caches_legacy_json_fallback() {
    let (base, server) = spawn_http_server(4, |index, request| match index {
        0 => json_http(
            "200 OK",
            &json!({
                "email": "legacy@example.com",
                "screenName": "Legacy User",
                "active": true,
            })
            .to_string(),
        ),
        1 => json_http("400 Bad Request", r#"{"message":"Bad request"}"#),
        2 => match request.content_type().as_deref() {
            Some(JSON_MEDIA_TYPE) => json_http(
                "200 OK",
                &json!({ "id": "dev-json", "deviceName": "Phone", "type": "Phone" }).to_string(),
            ),
            _ => json_http("400 Bad Request", r#"{"message":"Not JSON"}"#),
        },
        _ => json_http(
            "201 Created",
            &json!({ "id": "dev-json-2", "deviceName": "Tablet", "type": "Tablet" }).to_string(),
        ),
    })
    .await;

    let mut client = ApiClient::new(&base);
    client.set_token("session-token");

    // GET responses are decoded by response Content-Type, so JSON from a legacy server works.
    let user = client.get_user().await.expect("JSON user response");
    assert_eq!(user.email, "legacy@example.com");

    // A CBOR body against a legacy server gets a JSON 400; retry once as JSON succeeds.
    let device = client
        .create_device("Phone", DeviceType::Phone)
        .await
        .expect("JSON fallback retry");
    assert_eq!(device.id, "dev-json");

    // The fallback is cached, so the next body request goes straight to JSON.
    let device2 = client
        .create_device("Tablet", DeviceType::Tablet)
        .await
        .expect("cached JSON fallback");
    assert_eq!(device2.id, "dev-json-2");

    let requests = server.await.unwrap();
    assert_eq!(requests.len(), 4);
    assert_eq!(
        requests[0].header("accept").as_deref(),
        Some(CBOR_MEDIA_TYPE)
    );
    assert!(requests[0].body.is_empty());
    assert_eq!(requests[1].content_type().as_deref(), Some(CBOR_MEDIA_TYPE));
    assert_eq!(
        requests[1].header("accept").as_deref(),
        Some(CBOR_MEDIA_TYPE)
    );
    assert_eq!(
        requests[1].body_json(),
        json!({ "id": "", "deviceName": "Phone", "type": "Phone" })
    );
    assert_eq!(requests[2].content_type().as_deref(), Some(JSON_MEDIA_TYPE));
    assert_eq!(
        requests[2].header("accept").as_deref(),
        Some(JSON_MEDIA_TYPE)
    );
    assert_eq!(
        requests[2].body_json(),
        json!({ "id": "", "deviceName": "Phone", "type": "Phone" })
    );
    assert_eq!(requests[3].content_type().as_deref(), Some(JSON_MEDIA_TYPE));
    assert_eq!(
        requests[3].body_json(),
        json!({ "id": "", "deviceName": "Tablet", "type": "Tablet" })
    );
}

#[tokio::test]
async fn api_client_reads_cbor_byte_strings_and_raw_binary_fallback() {
    let png = vec![0x89, b'P', b'N', b'G', 1, 2, 3];
    let raw_audio = b"OggS-raw-opus".to_vec();
    let png_for_server = png.clone();
    let audio_for_server = raw_audio.clone();
    let (base, server) = spawn_http_server(2, move |index, _request| match index {
        0 => {
            let mut body = Vec::new();
            ciborium::into_writer(&ciborium::Value::Bytes(png_for_server.clone()), &mut body)
                .unwrap();
            raw_http("200 OK", CBOR_MEDIA_TYPE, &body)
        }
        _ => raw_http("200 OK", "audio/opus", &audio_for_server),
    })
    .await;

    let mut client = ApiClient::new(&base);
    client.set_token("session-token");
    assert_eq!(client.activation_captcha().await.unwrap(), png);
    assert_eq!(client.audio_file("analog-watch").await.unwrap(), raw_audio);

    let requests = server.await.unwrap();
    assert_eq!(
        requests[0].header("accept").as_deref(),
        Some(CBOR_MEDIA_TYPE)
    );
    assert_eq!(
        requests[1].header("accept").as_deref(),
        Some(CBOR_MEDIA_TYPE)
    );
}

#[tokio::test]
async fn explicit_wire_modes_override_auto_negotiation() {
    let (base, server) = spawn_http_server(2, |index, request| match index {
        0 => {
            assert_eq!(request.header("accept").as_deref(), Some(JSON_MEDIA_TYPE));
            json_http("200 OK", r#"{"message":"json mode"}"#)
        }
        _ => {
            assert_eq!(request.header("accept").as_deref(), Some(CBOR_MEDIA_TYPE));
            cbor_http("200 OK", &json!({ "message": "cbor mode" }))
        }
    })
    .await;

    let json_client = ApiClient::with_wire_mode(&base, WireMode::Json);
    assert_eq!(
        json_client.is_session_valid().await.unwrap().message,
        "json mode"
    );
    let cbor_client = ApiClient::with_wire_mode(&base, WireMode::Cbor);
    assert_eq!(
        cbor_client.is_session_valid().await.unwrap().message,
        "cbor mode"
    );
    server.await.unwrap();
}

fn is_cbor_protocol_request(request: &WsRequest) -> bool {
    request
        .headers()
        .get("sec-websocket-protocol")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(',')
                .any(|protocol| protocol.trim() == CBOR_WS_SUBPROTOCOL)
        })
}

async fn accept_echo_cbor(stream: TcpStream) -> tokio_tungstenite::WebSocketStream<TcpStream> {
    tokio_tungstenite::accept_hdr_async(stream, |request: &WsRequest, mut response: WsResponse| {
        if is_cbor_protocol_request(request) {
            response.headers_mut().insert(
                "sec-websocket-protocol",
                CBOR_WS_SUBPROTOCOL.parse().expect("valid subprotocol"),
            );
        }
        Ok::<WsResponse, ErrorResponse>(response)
    })
    .await
    .expect("accept CBOR WebSocket")
}

#[tokio::test]
async fn password_check_websocket_negotiates_cbor_binary_frames() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = accept_echo_cbor(stream).await;
        let request = match socket.next().await.unwrap().unwrap() {
            Message::Binary(bytes) => ciborium::from_reader::<RegisterRequest, _>(bytes.as_ref())
                .expect("CBOR register request"),
            other => panic!("expected binary CBOR request, got {other:?}"),
        };
        assert_eq!(request.email, "cbor@example.com");
        assert_eq!(request.password, "Correct-Horse-Battery-Staple-77!");
        let response = RegisterCheckResponse {
            form_pass: true,
            guesses: 42.0,
            score: 4,
            server_minimum: 1_000_000_000.0,
            feed_back: vec!["ok".to_owned()],
            ..Default::default()
        };
        let mut bytes = Vec::new();
        ciborium::into_writer(&response, &mut bytes).unwrap();
        socket.send(Message::Binary(bytes.into())).await.unwrap();
    });

    let base = format!("http://{address}");
    let request = RegisterRequest {
        email: "cbor@example.com".to_owned(),
        password: "Correct-Horse-Battery-Staple-77!".to_owned(),
        first_name: "Cbor".to_owned(),
        last_name: "User".to_owned(),
        question: String::new(),
    };
    let response = check_password_strength(&base, &request)
        .await
        .expect("CBOR password check response");
    assert!(response.form_pass);
    assert_eq!(response.score, 4);
    assert_eq!(response.feed_back, vec!["ok"]);
    server.await.unwrap();
}

#[tokio::test]
async fn password_check_websocket_falls_back_to_json_when_subprotocol_not_selected() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        // First handshake offers CBOR but the server doesn't select it. The client rejects it
        // and reconnects without the subprotocol.
        let (stream, _) = listener.accept().await.unwrap();
        let mut first = tokio_tungstenite::accept_async(stream).await.unwrap();
        let _ = tokio::time::timeout(Duration::from_millis(200), first.next()).await;

        // Second handshake is plain JSON.
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        let request = match socket.next().await.unwrap().unwrap() {
            Message::Text(text) => {
                serde_json::from_str::<RegisterRequest>(text.as_str()).expect("JSON request")
            }
            other => panic!("expected text JSON request, got {other:?}"),
        };
        assert_eq!(request.email, "legacy@example.com");
        let response = RegisterCheckResponse {
            form_pass: true,
            guesses: 7.0,
            score: 3,
            ..Default::default()
        };
        socket
            .send(Message::Text(
                serde_json::to_string(&response).unwrap().into(),
            ))
            .await
            .unwrap();
    });

    let base = format!("http://{address}");
    let request = RegisterRequest {
        email: "legacy@example.com".to_owned(),
        password: "Correct-Horse-Battery-Staple-77!".to_owned(),
        ..Default::default()
    };
    let response = check_password_strength(&base, &request)
        .await
        .expect("JSON fallback response");
    assert!(response.form_pass);
    assert_eq!(response.score, 3);
    server.await.unwrap();
}

#[tokio::test]
async fn action_socket_receives_cbor_binary_envelopes_and_answers_heartbeats() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = accept_echo_cbor(stream).await;
        let pair = match socket.next().await.unwrap().unwrap() {
            Message::Text(text) => text.to_string(),
            other => panic!("expected text pair frame, got {other:?}"),
        };
        assert_eq!(pair, "pair-secret");
        let envelope = json!({
            "type": "alarmAdd",
            "data": {
                "id": "alarm-1",
                "occurrence": "weekly",
                "time": [8, 0],
                "weekdays": 24,
                "date": [2024, 1, 1],
                "label": "Wake",
                "devices": ["dev-1"],
                "snooze": [],
                "tune": "rooster",
                "active": true,
                "modified": 1,
                "fingerprint": "fp",
                "closeTask": false,
                "offline": false,
            }
        });
        let mut bytes = Vec::new();
        ciborium::into_writer(&envelope, &mut bytes).unwrap();
        socket.send(Message::Binary(bytes.into())).await.unwrap();
        // Wait for the client's heartbeat ack, then keep reading until the client closes.
        while let Some(message) = socket.next().await {
            match message {
                Ok(Message::Text(text)) if text.as_str() == "." => {}
                Ok(Message::Close(_)) | Err(_) => break,
                _ => {}
            }
        }
    });

    let (tx, mut rx) = mpsc::unbounded_channel();
    let (stop_tx, stop_rx) = watch::channel(false);
    let base = format!("http://{address}");
    let client = tokio::spawn(action_socket_loop(
        base,
        "ws-token-1234567890".to_owned(),
        "pair-secret".to_owned(),
        tx,
        stop_rx,
    ));

    let first = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap()
        .expect("connected event");
    assert!(matches!(first, ActionEvent::Connected));
    let second = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap()
        .expect("envelope event");
    match second {
        ActionEvent::Envelope(ActionEnvelope { kind, data }) => {
            assert_eq!(kind, "alarmAdd");
            assert_eq!(data["id"], "alarm-1");
            assert_eq!(data["time"], json!([8, 0]));
        }
        other => panic!("expected CBOR envelope, got {other:?}"),
    }

    stop_tx.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(5), client)
        .await
        .expect("action loop stops")
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .expect("mock server ends")
        .unwrap();
}

#[tokio::test]
async fn action_socket_decodes_json_text_envelopes_from_legacy_server() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        // First connection offers CBOR but the legacy server doesn't select it.
        let (stream, _) = listener.accept().await.unwrap();
        let mut first = tokio_tungstenite::accept_async(stream).await.unwrap();
        let _ = tokio::time::timeout(Duration::from_millis(200), first.next()).await;

        // Fallback connection has no subprotocol and uses JSON text frames.
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        let pair = match socket.next().await.unwrap().unwrap() {
            Message::Text(text) => text.to_string(),
            other => panic!("expected text pair frame, got {other:?}"),
        };
        assert_eq!(pair, "pair-secret");
        socket
            .send(Message::Text(
                json!({ "type": "deviceAdd", "data": { "id": "dev-1", "deviceName": "Phone", "type": "Phone" } })
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        while let Some(message) = socket.next().await {
            match message {
                Ok(Message::Text(text)) if text.as_str() == "." => {}
                Ok(Message::Close(_)) | Err(_) => break,
                _ => {}
            }
        }
    });

    let (tx, mut rx) = mpsc::unbounded_channel();
    let (stop_tx, stop_rx) = watch::channel(false);
    let base = format!("http://{address}");
    let client = tokio::spawn(action_socket_loop(
        base,
        "ws-token-1234567890".to_owned(),
        "pair-secret".to_owned(),
        tx,
        stop_rx,
    ));

    let first = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(first, ActionEvent::Connected));
    let second = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap()
        .unwrap();
    match second {
        ActionEvent::Envelope(ActionEnvelope { kind, data }) => {
            assert_eq!(kind, "deviceAdd");
            assert_eq!(data["deviceName"], "Phone");
        }
        other => panic!("expected JSON envelope, got {other:?}"),
    }

    stop_tx.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(5), client)
        .await
        .expect("action loop stops")
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .expect("mock server ends")
        .unwrap();
}
