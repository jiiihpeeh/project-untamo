use std::fs;
use std::io;
use std::path::Path;

use crate::state::PersistedState;

pub fn load_state(path: &Path) -> PersistedState {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<PersistedState>(&text).unwrap_or_else(|err| {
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
    let serialized = serde_json::to_vec_pretty(state)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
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
        let mode = fs::metadata(&path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        let _ = fs::remove_file(&path);
    }
}
