use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::state::PersistedState;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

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

fn sidecar_path(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(".");
    name.push(
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("state.json"),
    );
    name.push(suffix);
    path.with_file_name(name)
}

fn backup_path(path: &Path) -> PathBuf {
    sidecar_path(path, ".bak")
}

fn lock_path(path: &Path) -> PathBuf {
    sidecar_path(path, ".lock")
}

fn decode_file(path: &Path) -> Result<PersistedState, String> {
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    decode_state(&text).map_err(|error| error.to_string())
}

pub fn load_state(path: &Path) -> PersistedState {
    let backup = backup_path(path);
    if !path.exists() && !backup.exists() {
        return PersistedState::default();
    }

    match decode_file(path) {
        Ok(state) => state,
        Err(error) => {
            tracing::warn!("failed to read state at {}: {error}", path.display());
            match decode_file(&backup) {
                Ok(state) => {
                    tracing::warn!("recovered state from backup at {}", backup.display());
                    state
                }
                Err(_) => PersistedState::default(),
            }
        }
    }
}

fn state_revision(path: &Path) -> u64 {
    if let Ok(state) = decode_file(path) {
        return state.revision;
    }
    decode_file(&backup_path(path))
        .map(|state| state.revision)
        .unwrap_or(0)
}

fn write_state_locked(path: &Path, state: &PersistedState, revision: u64) -> io::Result<()> {
    let mut next = state.clone();
    next.revision = revision;
    let serialized =
        encode_state(&next).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    let sequence = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_path = sidecar_path(path, &format!(".tmp.{}.{}", std::process::id(), sequence));
    if let Err(error) = write_private_file(&tmp_path, &serialized) {
        let _ = fs::remove_file(&tmp_path);
        return Err(error);
    }
    if path.exists() && decode_file(path).is_ok() {
        let backup = backup_path(path);
        if let Err(error) = fs::copy(path, &backup).and_then(|_| set_private_permissions(&backup)) {
            let _ = fs::remove_file(&tmp_path);
            return Err(error);
        }
    }
    if let Err(error) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(error);
    }
    sync_parent(path);
    Ok(())
}

pub fn save_state(path: &Path, state: &PersistedState) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // Serialize concurrent writers (for example the Android UI process and a
    // WorkManager sync worker) before touching the temporary/backup files.
    let _write_lock = acquire_write_lock(path)?;
    let current = state_revision(path);
    let revision = current.max(state.revision).saturating_add(1);
    write_state_locked(path, state, revision)
}

/// Saves only when the caller's revision still matches the on-disk revision.
/// Returns the new revision on success, or `ErrorKind::WouldBlock` when another
/// writer committed in the meantime.
pub fn save_state_checked(path: &Path, state: &PersistedState) -> io::Result<u64> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let _write_lock = acquire_write_lock(path)?;
    let current = state_revision(path);
    if state.revision != current {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "state changed on disk",
        ));
    }
    let revision = current.saturating_add(1);
    write_state_locked(path, state, revision)?;
    Ok(revision)
}

fn acquire_write_lock(path: &Path) -> io::Result<fs::File> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path(path))?;
    file.lock()?;
    Ok(file)
}

fn sync_parent(path: &Path) {
    #[cfg(unix)]
    if let Some(parent) = path.parent()
        && let Ok(directory) = fs::File::open(parent)
    {
        let _ = directory.sync_all();
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn set_private_permissions(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = path;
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
        let _ = fs::remove_file(backup_path(&path));
        let _ = fs::remove_file(lock_path(&path));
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
        let _ = fs::remove_file(backup_path(&path));
        let _ = fs::remove_file(lock_path(&path));
    }

    #[test]
    fn load_recovers_previous_state_when_primary_is_corrupt() {
        let path = std::env::temp_dir().join(format!(
            "untamo-state-backup-recovery-{}.json",
            std::process::id()
        ));
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(backup_path(&path));
        let _ = fs::remove_file(lock_path(&path));

        let first = PersistedState {
            token: "first-token".to_owned(),
            ..PersistedState::default()
        };
        save_state(&path, &first).expect("save first");
        let second = PersistedState {
            token: "second-token".to_owned(),
            ..PersistedState::default()
        };
        save_state(&path, &second).expect("save second");
        fs::write(&path, b"{not valid json").expect("corrupt primary");

        let recovered = load_state(&path);
        assert_eq!(recovered.token, "first-token");

        let third = PersistedState {
            token: "third-token".to_owned(),
            ..PersistedState::default()
        };
        save_state(&path, &third).expect("save after recovery");
        let backup_raw = fs::read_to_string(backup_path(&path)).expect("read backup");
        let backup: PersistedState =
            serde_json::from_str(&backup_raw).expect("backup remains valid");
        assert_eq!(backup.token, "first-token");
        assert_eq!(load_state(&path).token, "third-token");
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(backup_path(&path));
        let _ = fs::remove_file(lock_path(&path));
    }

    #[test]
    fn checked_save_rejects_stale_revision() {
        let path =
            std::env::temp_dir().join(format!("untamo-state-cas-{}.json", std::process::id()));
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(backup_path(&path));
        let _ = fs::remove_file(lock_path(&path));

        let mut first = PersistedState {
            token: "first".to_owned(),
            ..Default::default()
        };
        save_state(&path, &first).expect("initial save");
        first = load_state(&path);
        assert_eq!(first.revision, 1);
        let revision = save_state_checked(&path, &first).expect("checked save");
        assert_eq!(revision, 2);
        let mut stale = first;
        assert_eq!(
            save_state_checked(&path, &stale)
                .expect_err("stale writer must be rejected")
                .kind(),
            io::ErrorKind::WouldBlock
        );
        stale = load_state(&path);
        assert_eq!(stale.revision, 2);
        stale.token = "updated".to_owned();
        assert_eq!(save_state_checked(&path, &stale).expect("fresh save"), 3);
        assert_eq!(load_state(&path).token, "updated");
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(backup_path(&path));
        let _ = fs::remove_file(lock_path(&path));
    }

    #[test]
    fn concurrent_saves_do_not_corrupt_state() {
        let path = std::env::temp_dir().join(format!(
            "untamo-state-concurrent-{}.json",
            std::process::id()
        ));
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(backup_path(&path));
        let _ = fs::remove_file(lock_path(&path));

        let mut handles = Vec::new();
        for index in 0..8 {
            let thread_path = path.clone();
            handles.push(std::thread::spawn(move || {
                let state = PersistedState {
                    token: format!("token-{index}"),
                    ..PersistedState::default()
                };
                save_state(&thread_path, &state).expect("concurrent save");
            }));
        }
        for handle in handles {
            handle.join().expect("save thread");
        }
        let loaded = load_state(&path);
        assert!(loaded.token.starts_with("token-"));
        let raw = fs::read_to_string(&path).expect("read state");
        serde_json::from_str::<PersistedState>(&raw).expect("valid JSON after concurrent saves");
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(backup_path(&path));
        let _ = fs::remove_file(lock_path(&path));
    }
}
