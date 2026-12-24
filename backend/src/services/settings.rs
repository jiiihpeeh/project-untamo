use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

use crate::config::Untamo;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnerSettings {
    #[serde(rename = "ownerId")]
    pub owner_id: String,
    pub email: String,
    #[serde(rename = "emailIdentity")]
    pub email_identity: String,
    pub password: String,
    #[serde(rename = "emailPort")]
    pub email_port: u16,
    #[serde(rename = "emailServer")]
    pub email_server: String,
    #[serde(rename = "emailPlainAuth")]
    pub email_plain_auth: bool,
    #[serde(rename = "activateAuto")]
    pub activate_auto: bool,
    #[serde(rename = "activateEmail")]
    pub activate_email: bool,
    #[serde(rename = "sessionLength")]
    pub session_length: i64,
    #[serde(rename = "databasePath")]
    pub database_path: String,
    #[serde(rename = "databaseType")]
    pub database_type: String,
    #[serde(rename = "databaseAuthConfigured")]
    pub database_auth_configured: bool,
}

impl Default for OwnerSettings {
    fn default() -> Self {
        Self {
            owner_id: String::new(),
            email: String::new(),
            email_identity: String::new(),
            password: String::new(),
            email_port: 587,
            email_server: String::new(),
            email_plain_auth: false,
            activate_auto: false,
            activate_email: false,
            session_length: 31_536_000_000,
            database_path: String::new(),
            database_type: "turso-local".to_owned(),
            database_auth_configured: false,
        }
    }
}

pub struct Settings {
    state: RwLock<OwnerSettings>,
    path: Option<PathBuf>,
}

impl Settings {
    pub fn load(untamo: &Untamo, database_url: &str, database_connection: &str, path: Option<PathBuf>) -> Self {
        let (database_type, database_path, database_auth_configured) =
            database_summary(database_url, database_connection);
        let mut settings = OwnerSettings {
            email: untamo.email.clone(),
            email_identity: untamo.email_identity.clone(),
            password: untamo.email_password.clone(),
            email_port: untamo.email_port,
            email_server: untamo.email_server.clone(),
            email_plain_auth: untamo.email_plain_auth,
            activate_auto: untamo.activate_auto,
            activate_email: untamo.activate_email,
            session_length: untamo.session_length,
            database_path,
            database_type,
            database_auth_configured,
            ..OwnerSettings::default()
        };

        if let Some(path) = path.as_deref()
            && path.exists()
            && let Ok(contents) = fs::read_to_string(path)
            && let Ok(stored) = serde_json::from_str::<OwnerSettings>(&contents)
        {
            let database_path = settings.database_path.clone();
            let database_type = settings.database_type.clone();
            let database_auth_configured = settings.database_auth_configured;
            settings = stored;
            settings.database_path = database_path;
            settings.database_type = database_type;
            settings.database_auth_configured = database_auth_configured;
            if settings.email_port == 0 {
                settings.email_port = untamo.email_port;
            }
            if settings.session_length <= 0 {
                settings.session_length = untamo.session_length;
            }
        }

        Self {
            state: RwLock::new(settings),
            path,
        }
    }

    pub fn snapshot(&self) -> OwnerSettings {
        self.state
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn write_atomic(path: &Path, settings: &OwnerSettings) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let Ok(json) = serde_json::to_string_pretty(settings) else {
            return;
        };
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(format!(".tmp.{}", std::process::id()));
        let tmp = PathBuf::from(tmp);
        if fs::write(&tmp, json).is_err() {
            return;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        if fs::rename(&tmp, path).is_err() {
            let _ = fs::remove_file(&tmp);
        }
    }

    pub fn update(&self, mut next: OwnerSettings) -> OwnerSettings {
        let mut state = self.state.write().unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = state.clone();
        next.database_path = current.database_path;
        next.database_type = current.database_type;
        next.database_auth_configured = current.database_auth_configured;
        next.owner_id = current.owner_id;
        if next.session_length <= 0 {
            next.session_length = current.session_length;
        }
        if next.email_port == 0 {
            next.email_port = current.email_port;
        }

        *state = next.clone();
        if let Some(path) = &self.path {
            Self::write_atomic(path, &next);
        }
        next
    }

    pub fn set_owner_id(&self, owner_id: &str) {
        let mut state = self.state.write().unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.owner_id == owner_id {
            return;
        }
        state.owner_id = owner_id.to_owned();
        if let Some(path) = &self.path {
            Self::write_atomic(path, &state);
        }
    }
}

fn database_summary(database_url: &str, database_connection: &str) -> (String, String, bool) {
    let is_network = database_url.starts_with("libsql://")
        || database_url.starts_with("https://")
        || database_url.starts_with("http://");
    if is_network {
        let mut has_token = false;
        let mut location = database_url.to_owned();
        if let Ok(mut parsed) = url::Url::parse(database_url) {
            let has_embedded_token = parsed.query_pairs().any(|(key, value)| {
                let key = key.as_ref();
                let token = matches!(key, "auth_token" | "authToken" | "token");
                if token && !value.is_empty() {
                    has_token = true;
                }
                token
            });
            if has_embedded_token {
                parsed.set_query(None);
            }
            let _ = parsed.set_username("");
            let _ = parsed.set_password(None);
            location = parsed.to_string();
            if location.ends_with('/') && parsed.path() == "/" && parsed.query().is_none() {
                location.pop();
            }
        }
        if !has_token && std::env::var_os("TURSO_AUTH_TOKEN").is_some() {
            has_token = true;
        }
        return ("turso-remote".to_owned(), location, has_token);
    }
    let path = if database_url.starts_with("sqlite:") || database_url.starts_with("file:") {
        database_path(database_url)
    } else if database_url.is_empty() {
        database_connection.to_owned()
    } else {
        database_url.to_owned()
    };
    ("turso-local".to_owned(), path, false)
}

fn database_path(database_url: &str) -> String {
    for prefix in ["sqlite://", "sqlite:", "file://", "file:"] {
        if let Some(rest) = database_url.strip_prefix(prefix) {
            return rest.split('?').next().unwrap_or(rest).trim().to_owned();
        }
    }
    database_url.to_owned()
}

pub fn settings_path(base_path: &Path) -> Option<PathBuf> {
    Some(base_path.join("storage/app/settings.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_summary_describes_local_turso_files() {
        let (kind, path, auth) = database_summary("sqlite://storage/app/untamo.db?mode=rwc", "sqlite");
        assert_eq!(kind, "turso-local");
        assert_eq!(path, "storage/app/untamo.db");
        assert!(!auth);

        let (kind, path, auth) = database_summary("file:/tmp/untamo.db", "sqlite");
        assert_eq!(kind, "turso-local");
        assert_eq!(path, "/tmp/untamo.db");
        assert!(!auth);
    }

    #[test]
    fn database_summary_masks_remote_turso_credentials() {
        let (kind, location, auth) = database_summary(
            "libsql://demo-user:secret@demo.turso.io/?auth_token=top-secret&mode=rw",
            "sqlite",
        );
        assert_eq!(kind, "turso-remote");
        assert_eq!(location, "libsql://demo.turso.io");
        assert!(auth);
        assert!(!location.contains("secret"));
    }
}
