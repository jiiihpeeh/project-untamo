use std::fs;
use std::io;
use std::path::Path;

use crate::state::PersistedState;

#[cfg(target_os = "android")]
type SecretCodec = fn(&str) -> Option<String>;

#[cfg(target_os = "android")]
static ANDROID_SECRET_CODEC: std::sync::Mutex<Option<(SecretCodec, SecretCodec)>> =
    std::sync::Mutex::new(None);

/// Registers Android Keystore-backed encrypt/decrypt callbacks used to protect
/// session tokens in `state.json` at rest. If no codec is registered (or a
/// call fails), the state remains readable as plaintext JSON for compatibility.
#[cfg(target_os = "android")]
pub fn set_android_secret_codec(encrypt: SecretCodec, decrypt: SecretCodec) {
    if let Ok(mut slot) = ANDROID_SECRET_CODEC.lock() {
        *slot = Some((encrypt, decrypt));
    }
}

#[cfg(target_os = "android")]
const ENCRYPTED_PREFIX: &str = "enc:";

#[cfg(target_os = "android")]
fn encrypt_secret_value(value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    let codec = ANDROID_SECRET_CODEC
        .lock()
        .ok()
        .and_then(|slot| slot.map(|(encrypt, _)| encrypt));
    if let Some(encrypt) = codec
        && let Some(encrypted) = encrypt(value)
    {
        return format!("{ENCRYPTED_PREFIX}{encrypted}");
    }
    value.to_owned()
}

#[cfg(target_os = "android")]
fn decrypt_secret_value(value: &str) -> String {
    let Some(encrypted) = value.strip_prefix(ENCRYPTED_PREFIX) else {
        return value.to_owned();
    };
    let codec = ANDROID_SECRET_CODEC
        .lock()
        .ok()
        .and_then(|slot| slot.map(|(_, decrypt)| decrypt));
    codec
        .and_then(|decrypt| decrypt(encrypted))
        .unwrap_or_default()
}

#[cfg(target_os = "android")]
fn decode_state(text: &str) -> Result<PersistedState, serde_json::Error> {
    let mut value: serde_json::Value = serde_json::from_str(text)?;
    for field in ["token", "ws_token", "ws_pair"] {
        if let Some(serde_json::Value::String(secret)) = value.get_mut(field) {
            *secret = decrypt_secret_value(secret);
        }
    }
    serde_json::from_value(value)
}

#[cfg(not(target_os = "android"))]
fn decode_state(text: &str) -> Result<PersistedState, serde_json::Error> {
    serde_json::from_str(text)
}

#[cfg(target_os = "android")]
fn encode_state(state: &PersistedState) -> Result<Vec<u8>, serde_json::Error> {
    let mut value = serde_json::to_value(state)?;
    for field in ["token", "ws_token", "ws_pair"] {
        if let Some(serde_json::Value::String(secret)) = value.get_mut(field) {
            *secret = encrypt_secret_value(secret);
        }
    }
    serde_json::to_vec_pretty(&value)
}

#[cfg(not(target_os = "android"))]
fn encode_state(state: &PersistedState) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec_pretty(state)
}

pub fn load_state(path: &Path) -> PersistedState {
    match fs::read_to_string(path) {
        Ok(text) => decode_state(&text).unwrap_or_else(|err| {
            tracing::warn!("failed to parse state at {}: {err}", path.display());
            PersistedState::default()
        }),
        Err(err) if err.kind() == io::ErrorKind::NotFound => PersistedState::default(),
        Err(err) => {
            tracing::warn!("failed to read state at {}: {err}", path.display());
            PersistedState::default()
        }
    }
}

pub fn save_state(path: &Path, state: &PersistedState) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let serialized =
        encode_state(state).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("state.json");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp"));
    write_private_file(&tmp_path, &serialized)?;
    fs::rename(&tmp_path, path)?;
    Ok(())
}

#[cfg(unix)]
fn write_private_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    use std::os::unix::fs::PermissionsExt as _;

    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[cfg(not(unix))]
fn write_private_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_roundtrips_atomically() {
        let path =
            std::env::temp_dir().join(format!("untamo-state-test-{}.json", std::process::id()));
        let mut state = PersistedState::default();
        state.set_address("https://example.test/");
        state.token = "secret-token".to_owned();
        state.set_nav_bar_top(false);
        state.set_panel_size(72);
        save_state(&path, &state).expect("save state");
        let loaded = load_state(&path);
        assert_eq!(loaded.address, "https://example.test");
        assert_eq!(loaded.ws_action, "wss://example.test/action");
        assert_eq!(loaded.token, "secret-token");
        assert!(!loaded.nav_bar_top);
        assert_eq!(loaded.mb, 72);
        assert_eq!(loaded.mt, 0);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(path.with_file_name(".untamo-state-test.tmp"));
    }

    #[test]
    fn missing_file_returns_default_state() {
        let path = std::env::temp_dir().join("untamo-state-does-not-exist-xyz.json");
        let _ = fs::remove_file(&path);
        let state = load_state(&path);
        assert_eq!(state.address, crate::state::DEFAULT_SERVER);
        assert!(!state.fingerprint.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn state_file_is_private() {
        use std::os::unix::fs::PermissionsExt;

        let path = std::env::temp_dir().join(format!(
            "untamo-state-permissions-test-{}.json",
            std::process::id()
        ));
        let state = PersistedState::default();
        save_state(&path, &state).expect("save state");
        let mode = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = fs::remove_file(&path);
    }
}
