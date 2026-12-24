use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

const DEMO_EMAIL: &str = "demo@example.com";
const DEMO_PASSWORD: &str = "Correct-Horse-Battery-Staple-77!";
const FALLBACK_APP_KEY: &str = "base64:GClszNCXjFLODk0ycLRIHmB09PD6Lt7mAzSVDuQiuc=";
const ENV_DIR_NAME: &str = ".untamo-dev";

struct Options {
    release: bool,
    reset: bool,
    test_session: bool,
    lan: bool,
    port: Option<u16>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            release: !cfg!(debug_assertions),
            reset: false,
            test_session: false,
            lan: false,
            port: None,
        }
    }
}

struct BackendGuard {
    child: Child,
}

impl Drop for BackendGuard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("untamo-dev: {error}");
        std::process::exit(1);
    }
}

fn usage() -> &'static str {
    "Usage: cargo run [--release] [-- OPTIONS]
       cargo demo [--release]

Builds and starts an isolated backend + egui test environment, then opens
the egui app already logged in as demo@example.com.

Options:
  --release       Build/use release backend and egui binaries
  --debug         Build/use debug backend and egui binaries (default)
  --reset         Delete and recreate .untamo-dev (database + app state)
  --test-session  Open the logged-in test session (prints server/user info first)
  --lan           Bind the test backend on 0.0.0.0 so LAN QR pairing works
  --port PORT     Use a fixed localhost port instead of a free port
  -h, --help      Show this help"
}

fn run() -> Result<(), String> {
    let options = parse_args()?;
    let _ = options.test_session;
    let root = find_repo_root()?;
    let env_dir = root.join(ENV_DIR_NAME);

    if options.reset && env_dir.exists() {
        fs::remove_dir_all(&env_dir)
            .map_err(|error| format!("failed to remove {}: {error}", env_dir.display()))?;
    }
    fs::create_dir_all(&env_dir)
        .map_err(|error| format!("failed to create {}: {error}", env_dir.display()))?;

    let profile = if options.release { "release" } else { "debug" };
    println!("Building backend ({profile})...");
    build_target(
        &root,
        &root.join("backend").join("Cargo.toml"),
        &[],
        options.release,
    )?;
    println!("Building egui app ({profile})...");
    build_target(
        &root,
        &root.join("native-gui").join("Cargo.toml"),
        &["--bin", "untamo"],
        options.release,
    )?;

    let backend_bin = root
        .join("backend")
        .join("target")
        .join(profile)
        .join(format!("untamo_server{}", env::consts::EXE_SUFFIX));
    let app_bin = root
        .join("native-gui")
        .join("target")
        .join(profile)
        .join(format!("untamo{}", env::consts::EXE_SUFFIX));
    if !backend_bin.is_file() {
        return Err(format!(
            "backend binary not found: {}",
            backend_bin.display()
        ));
    }
    if !app_bin.is_file() {
        return Err(format!("egui binary not found: {}", app_bin.display()));
    }

    let port = match options.port {
        Some(port) => {
            let host = if options.lan { "0.0.0.0" } else { "127.0.0.1" };
            TcpListener::bind((host, port)).map_err(|error| {
                format!("port {port} is already in use or cannot be bound: {error}")
            })?;
            port
        }
        None => free_local_port(options.lan)?,
    };
    let db_path = env_dir.join("untamo.sqlite");
    let state_path = env_dir.join("state.json");
    let log_path = env_dir.join("backend.log");
    let base_url = format!("http://127.0.0.1:{port}");
    let ws_url = format!("ws://127.0.0.1:{port}");
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());

    let log = File::create(&log_path)
        .map_err(|error| format!("failed to create {}: {error}", log_path.display()))?;
    let log_err = log
        .try_clone()
        .map_err(|error| format!("failed to clone backend log handle: {error}"))?;

    let mut backend_command = Command::new(&backend_bin);
    backend_command
        .current_dir(root.join("backend"))
        .env("APP_NAME", "Untamo")
        .env("APP_ENV", "local")
        .env("APP_KEY", app_key(&root))
        .env("APP_DEBUG", "true")
        .env("APP_URL", &base_url)
        .env("LOG_CHANNEL", "stderr")
        .env("LOG_LEVEL", "info")
        .env(
            "SERVER_HOST",
            if options.lan { "0.0.0.0" } else { "127.0.0.1" },
        )
        .env("SERVER_PORT", port.to_string())
        .env("DB_CONNECTION", "sqlite")
        .env("DATABASE_URL", &db_url)
        .env("SESSION_DRIVER", "memory")
        .env("SESSION_LIFETIME", "120")
        .env("CACHE_STORE", "memory")
        .env("QUEUE_CONNECTION", "sync")
        .env("MAIL_MAILER", "log")
        .env("BROADCAST_CONNECTION", "discard")
        .env("FILESYSTEM_DISK", "local")
        .env("INERTIA_SSR", "false")
        .env("UNTAMO_ACTIVATE_AUTO", "true")
        .env("UNTAMO_ACTIVATE_EMAIL", "false")
        .env("UNTAMO_SESSION_LENGTH", "31536000000")
        .env("UNTAMO_EMAIL", "")
        .env("UNTAMO_EMAIL_IDENTITY", "")
        .env("UNTAMO_EMAIL_PASSWORD", "")
        .env("UNTAMO_EMAIL_SERVER", "")
        .env("UNTAMO_EMAIL_PORT", "587")
        .env("UNTAMO_EMAIL_PLAIN_AUTH", "false")
        .env("AUTOPUSH_ENABLED", "false")
        .env("AUTOPUSH_FCM_CREDENTIALS", "")
        .env("RUST_LOG", "info")
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err));

    let backend = backend_command
        .spawn()
        .map_err(|error| format!("failed to start {}: {error}", backend_bin.display()))?;
    let mut backend = BackendGuard { child: backend };
    wait_for_backend(port, &mut backend, &log_path)?;

    let login = demo_login(port)?;
    seed_demo_data(port, &login)?;
    let state = build_state(&state_path, &login, port, &base_url, &ws_url)?;
    save_json_atomic(&state_path, &state)?;
    let session_info = build_session_info(&state, &base_url, &db_path, &state_path, &log_path);
    save_json_atomic(&env_dir.join("session.json"), &session_info)?;

    println!("Test environment ready:");
    print_session_info(&session_info);

    println!();
    println!("Launching egui app (close it to stop the test backend)...");
    let status = Command::new(&app_bin)
        .current_dir(&root)
        .env("UNTAMO_EGUI_STATE", &state_path)
        .status()
        .map_err(|error| format!("failed to start {}: {error}", app_bin.display()))?;
    drop(backend);
    if !status.success() {
        return Err(format!("egui app exited with {status}"));
    }
    Ok(())
}

fn parse_args() -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--release" => options.release = true,
            "--debug" => options.release = false,
            "--reset" => options.reset = true,
            "--test-session" => options.test_session = true,
            "--lan" => options.lan = true,
            "--port" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--port requires a value".to_owned())?;
                options.port = Some(
                    value
                        .parse::<u16>()
                        .map_err(|_| format!("invalid port: {value}"))?,
                );
            }
            "-h" | "--help" => {
                println!("{}", usage());
                std::process::exit(0);
            }
            other => return Err(format!("unknown option: {other}\n\n{}", usage())),
        }
    }
    Ok(options)
}

fn find_repo_root() -> Result<PathBuf, String> {
    if let Ok(exe) = env::current_exe() {
        for dir in exe.ancestors() {
            if is_repo_root(dir) {
                return Ok(dir.to_path_buf());
            }
        }
    }
    if let Ok(cwd) = env::current_dir() {
        for dir in cwd.ancestors() {
            if is_repo_root(dir) {
                return Ok(dir.to_path_buf());
            }
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if is_repo_root(&manifest_dir) {
        return Ok(manifest_dir);
    }
    Err(
        "cannot locate repository root (expected backend/Cargo.toml and native-gui/Cargo.toml)"
            .to_owned(),
    )
}

fn is_repo_root(path: &Path) -> bool {
    path.join("backend").join("Cargo.toml").is_file()
        && path.join("native-gui").join("Cargo.toml").is_file()
}

fn cargo_program() -> OsString {
    env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"))
}

fn build_target(
    root: &Path,
    manifest: &Path,
    extra_args: &[&str],
    release: bool,
) -> Result<(), String> {
    let mut command = Command::new(cargo_program());
    command.arg("build").arg("--manifest-path").arg(manifest);
    if release {
        command.arg("--release");
    }
    command.args(extra_args);
    command.current_dir(root);
    let status = command
        .status()
        .map_err(|error| format!("failed to run cargo: {error}"))?;
    if !status.success() {
        return Err(format!(
            "cargo build failed for {} with {status}",
            manifest.display()
        ));
    }
    Ok(())
}

fn app_key(root: &Path) -> String {
    let env_path = root.join("backend").join(".env");
    if let Ok(contents) = fs::read_to_string(env_path) {
        for line in contents.lines() {
            if let Some(value) = line.strip_prefix("APP_KEY=") {
                let value = value.trim();
                if !value.is_empty() {
                    return value.to_owned();
                }
            }
        }
    }
    FALLBACK_APP_KEY.to_owned()
}

fn free_local_port(lan: bool) -> Result<u16, String> {
    let host = if lan { "0.0.0.0" } else { "127.0.0.1" };
    let listener = TcpListener::bind((host, 0))
        .map_err(|error| format!("failed to reserve a localhost port: {error}"))?;
    let port = listener
        .local_addr()
        .map_err(|error| format!("failed to inspect localhost port: {error}"))?
        .port();
    drop(listener);
    Ok(port)
}

fn wait_for_backend(port: u16, backend: &mut BackendGuard, log_path: &Path) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        if let Ok(Some(status)) = backend.child.try_wait() {
            return Err(format!(
                "test backend exited early with {status}\n{}",
                tail_log(log_path)
            ));
        }
        if let Ok((status, _)) = http_request(port, "GET", "/ping", None, None)
            && status == 200
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "timed out waiting for test backend on port {port}\n{}",
                tail_log(log_path)
            ));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn tail_log(path: &Path) -> String {
    let Ok(text) = fs::read_to_string(path) else {
        return String::new();
    };
    let lines: Vec<&str> = text.lines().rev().take(12).collect();
    lines.into_iter().rev().collect::<Vec<_>>().join("\n")
}

fn http_request(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&Value>,
) -> Result<(u16, Value), String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|error| format!("cannot contact test backend on port {port}: {error}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

    let body_bytes = match body {
        Some(value) => serde_json::to_vec(value)
            .map_err(|error| format!("failed to serialize request body: {error}"))?,
        None => Vec::new(),
    };
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: application/json\r\n"
    );
    if let Some(token) = token {
        request.push_str(&format!("token: {token}\r\n"));
    }
    if body.is_some() {
        request.push_str("Content-Type: application/json\r\n");
        request.push_str(&format!("Content-Length: {}\r\n", body_bytes.len()));
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .map_err(|error| format!("failed to send request: {error}"))?;
    if !body_bytes.is_empty() {
        stream
            .write_all(&body_bytes)
            .map_err(|error| format!("failed to send request body: {error}"))?;
    }
    stream
        .flush()
        .map_err(|error| format!("failed to flush request: {error}"))?;

    let mut response = Vec::new();
    stream
        .read_to_end(&mut response)
        .map_err(|error| format!("failed to read response: {error}"))?;
    let text = String::from_utf8_lossy(&response);
    let (head, raw_body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response from test backend".to_owned())?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| "missing HTTP status from test backend".to_owned())?;
    let chunked = head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked");
    let body_text = if chunked {
        decode_chunked(raw_body)?
    } else {
        raw_body.to_owned()
    };
    let value = if body_text.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&body_text).unwrap_or(Value::String(body_text))
    };
    Ok((status, value))
}

fn decode_chunked(text: &str) -> Result<String, String> {
    let mut output = String::new();
    let mut rest = text;
    while let Some((size_line, after_size)) = rest.split_once("\r\n") {
        let size_text = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| format!("invalid chunk size: {size_text}"))?;
        if size == 0 {
            break;
        }
        if after_size.len() < size {
            return Err("truncated chunked response".to_owned());
        }
        output.push_str(&after_size[..size]);
        rest = after_size[size..].strip_prefix("\r\n").unwrap_or("");
    }
    Ok(output)
}

fn error_message(value: &Value) -> String {
    value
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("unknown error")
        .to_owned()
}

fn demo_login(port: u16) -> Result<Value, String> {
    let credentials = json!({
        "email": DEMO_EMAIL,
        "password": DEMO_PASSWORD,
    });
    let (status, login) = http_request(port, "POST", "/login", None, Some(&credentials))?;
    let login = if status == 200 {
        login
    } else {
        let register = json!({
            "email": DEMO_EMAIL,
            "password": DEMO_PASSWORD,
            "firstName": "Demo",
            "lastName": "User",
            "question": "",
        });
        let (register_status, register_response) =
            http_request(port, "POST", "/register", None, Some(&register))?;
        if !(200..300).contains(&register_status)
            && !error_message(&register_response).contains("already in use")
        {
            return Err(format!(
                "failed to register demo user: {}",
                error_message(&register_response)
            ));
        }
        let (retry_status, retry) = http_request(port, "POST", "/login", None, Some(&credentials))?;
        if retry_status != 200 {
            return Err(format!(
                "failed to log in demo user: {}",
                error_message(&retry)
            ));
        }
        retry
    };
    if login.get("active").and_then(Value::as_bool) == Some(false) {
        return Err(format!(
            "demo user {DEMO_EMAIL} is inactive; rerun with --reset to recreate the test database"
        ));
    }
    if login
        .get("token")
        .and_then(Value::as_str)
        .is_none_or(str::is_empty)
    {
        return Err("login response did not contain a token".to_owned());
    }
    Ok(login)
}

fn seed_demo_data(port: u16, login: &Value) -> Result<(), String> {
    let token = login["token"]
        .as_str()
        .ok_or_else(|| "login response missing token".to_owned())?;
    let (status, mut update) = http_request(port, "GET", "/api/update", Some(token), None)?;
    if status != 200 {
        return Err(format!(
            "failed to read demo data: {}",
            error_message(&update)
        ));
    }

    let device_count = update["devices"].as_array().map_or(0, Vec::len);
    if device_count == 0 {
        for (name, device_type) in [("Desktop", "Desktop"), ("Phone", "Phone")] {
            let payload = json!({
                "id": "",
                "deviceName": name,
                "type": device_type,
            });
            let (status, response) =
                http_request(port, "POST", "/api/device", Some(token), Some(&payload))?;
            if status != 200 {
                return Err(format!(
                    "failed to seed device {name}: {}",
                    error_message(&response)
                ));
            }
        }
        let (status, refreshed) = http_request(port, "GET", "/api/update", Some(token), None)?;
        if status != 200 {
            return Err(format!(
                "failed to reload demo data: {}",
                error_message(&refreshed)
            ));
        }
        update = refreshed;
    }

    let device_ids: Vec<String> = update["devices"]
        .as_array()
        .map(|devices| {
            devices
                .iter()
                .filter_map(|device| device["id"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let Some(primary_device) = device_ids.first().cloned() else {
        return Err("test backend has no devices after seeding".to_owned());
    };

    let alarm_count = update["alarms"].as_array().map_or(0, Vec::len);
    if alarm_count == 0 {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0);
        let alarms = [
            json!({
                "id": "",
                "occurrence": "daily",
                "time": [7, 30],
                "weekdays": 0,
                "date": [0, 0, 0],
                "label": "Morning alarm",
                "devices": [primary_device],
                "snooze": [0],
                "tune": "rooster",
                "active": true,
                "modified": now_ms,
                "fingerprint": "untamo-dev",
                "closeTask": false,
            }),
            json!({
                "id": "",
                "occurrence": "weekly",
                "time": [9, 0],
                "weekdays": 96,
                "date": [0, 0, 0],
                "label": "Weekend alarm",
                "devices": device_ids,
                "snooze": [0],
                "tune": "analog-watch",
                "active": true,
                "modified": now_ms,
                "fingerprint": "untamo-dev",
                "closeTask": false,
            }),
        ];
        for payload in alarms {
            let (status, response) =
                http_request(port, "POST", "/api/alarm", Some(token), Some(&payload))?;
            if status != 200 {
                return Err(format!(
                    "failed to seed alarm: {}",
                    error_message(&response)
                ));
            }
        }
    }
    Ok(())
}

fn build_state(
    state_path: &Path,
    login: &Value,
    port: u16,
    base_url: &str,
    ws_url: &str,
) -> Result<Value, String> {
    let token = login["token"]
        .as_str()
        .ok_or_else(|| "login response missing token".to_owned())?;
    let (status, update) = http_request(port, "GET", "/api/update", Some(token), None)?;
    if status != 200 {
        return Err(format!(
            "failed to read state data from test backend: {}",
            error_message(&update)
        ));
    }

    let mut state = fs::read_to_string(state_path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let object = state
        .as_object_mut()
        .ok_or_else(|| "state file is not a JSON object".to_owned())?;

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0);
    let device_ids: Vec<String> = update["devices"]
        .as_array()
        .map(|devices| {
            devices
                .iter()
                .filter_map(|device| device["id"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();

    object.insert("token".to_owned(), json!(login["token"]));
    object.insert("ws_token".to_owned(), json!(login["wsToken"]));
    object.insert("ws_pair".to_owned(), json!(login["wsPair"]));
    object.insert("expire".to_owned(), json!(login["time"]));
    object.insert("signed_in".to_owned(), json!(now_ms));
    object.insert("token_time".to_owned(), json!(now_ms));
    object.insert("user".to_owned(), update["user"].clone());
    object.insert("devices".to_owned(), update["devices"].clone());
    object.insert("alarms".to_owned(), update["alarms"].clone());
    object.insert("address".to_owned(), json!(base_url));
    object.insert("ws_address".to_owned(), json!(ws_url));
    object.insert("ws_action".to_owned(), json!(format!("{ws_url}/action")));
    object.insert(
        "ws_register".to_owned(),
        json!(format!("{ws_url}/register-check")),
    );

    let viewable: Vec<String> = object
        .get("viewable_devices")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .filter(|id| device_ids.iter().any(|device| device == id))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .filter(|items| !items.is_empty())
        .unwrap_or_else(|| device_ids.clone());
    object.insert("viewable_devices".to_owned(), json!(viewable));

    let current_ok = object
        .get("current_device")
        .and_then(Value::as_str)
        .is_some_and(|id| device_ids.iter().any(|device| device == id));
    if !current_ok {
        object.insert("current_device".to_owned(), json!(device_ids.first()));
    }
    if object
        .get("fingerprint")
        .and_then(Value::as_str)
        .is_none_or(str::is_empty)
    {
        object.insert(
            "fingerprint".to_owned(),
            json!(format!("untamo-dev-{now_ms}")),
        );
    }
    Ok(state)
}

fn build_session_info(
    state: &Value,
    base_url: &str,
    db_path: &Path,
    state_path: &Path,
    log_path: &Path,
) -> Value {
    let mut user = state.get("user").cloned().unwrap_or_else(|| json!({}));
    if let Some(object) = user.as_object_mut() {
        object.insert("email".to_owned(), json!(DEMO_EMAIL));
        object.insert("password".to_owned(), json!(DEMO_PASSWORD));
    }
    json!({
        "server": {
            "url": base_url,
            "database": db_path.display().to_string(),
            "state": state_path.display().to_string(),
            "log": log_path.display().to_string(),
        },
        "users": [user],
        "devices": state.get("devices").cloned().unwrap_or_else(|| json!([])),
        "alarms": state.get("alarms").cloned().unwrap_or_else(|| json!([])),
    })
}

fn print_session_info(info: &Value) {
    let server = &info["server"];
    println!("  Server URL: {}", server["url"].as_str().unwrap_or(""));
    println!(
        "  Database:   {}",
        server["database"].as_str().unwrap_or("")
    );
    println!("  State:      {}", server["state"].as_str().unwrap_or(""));
    println!("  Log:        {}", server["log"].as_str().unwrap_or(""));
    println!("  Users:");
    for user in info["users"].as_array().into_iter().flatten() {
        println!("    Email:    {}", user["email"].as_str().unwrap_or(""));
        println!("    Password: {}", user["password"].as_str().unwrap_or(""));
        println!("    ID:       {}", user["user"].as_str().unwrap_or(""));
        println!(
            "    Name:     {} {}",
            user["firstName"].as_str().unwrap_or(""),
            user["lastName"].as_str().unwrap_or("")
        );
        println!(
            "    Screen:   {}",
            user["screenName"].as_str().unwrap_or("")
        );
        println!(
            "    Flags:    admin={} owner={} active={}",
            user["admin"].as_bool().unwrap_or(false),
            user["owner"].as_bool().unwrap_or(false),
            user["active"].as_bool().unwrap_or(false)
        );
    }
    let devices: Vec<String> = info["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|device| {
            format!(
                "{} ({}, {})",
                device["deviceName"].as_str().unwrap_or(""),
                device["type"].as_str().unwrap_or(""),
                device["id"].as_str().unwrap_or("")
            )
        })
        .collect();
    println!("  Devices:    {}", devices.join(", "));
    let alarms: Vec<String> = info["alarms"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|alarm| {
            let hour = alarm["time"].get(0).and_then(Value::as_u64).unwrap_or(0);
            let minute = alarm["time"].get(1).and_then(Value::as_u64).unwrap_or(0);
            format!(
                "{} ({:02}:{:02}, {}, id={})",
                alarm["label"].as_str().unwrap_or(""),
                hour,
                minute,
                alarm["occurrence"].as_str().unwrap_or(""),
                alarm["id"].as_str().unwrap_or("")
            )
        })
        .collect();
    println!("  Alarms:     {}", alarms.join("; "));
}

fn save_json_atomic(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
    }
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|error| format!("failed to serialize state: {error}"))?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("state.json");
    let tmp = path.with_file_name(format!(".{file_name}.tmp"));
    fs::write(&tmp, bytes)
        .map_err(|error| format!("failed to write {}: {error}", tmp.display()))?;
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("failed to replace {}: {error}", path.display()));
    }
    Ok(())
}
