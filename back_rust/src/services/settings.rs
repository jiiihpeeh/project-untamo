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
    #[serde(rename = "urlDB")]
    pub url_db: String,
    #[serde(rename = "customUri")]
    pub custom_uri: String,
    #[serde(rename = "userDb")]
    pub user_db: String,
    #[serde(rename = "useCustomUri")]
    pub use_custom_uri: bool,
    #[serde(rename = "passwordDb")]
    pub password_db: String,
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
}

impl Default for OwnerSettings {
    fn default() -> Self {
        Self {
            owner_id: String::new(),
            url_db: String::new(),
            custom_uri: String::new(),
            user_db: String::new(),
            use_custom_uri: false,
            password_db: String::new(),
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
            database_type: "sqlite".to_owned(),
        }
    }
}

pub struct Settings {
    state: RwLock<OwnerSettings>,
    path: Option<PathBuf>,
}

impl Settings {
    pub fn load(untamo: &Untamo, database_url: &str, database_connection: &str, path: Option<PathBuf>) -> Self {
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
            database_path: sqlite_path(database_url),
            database_type: if database_connection.is_empty() {
                "sqlite".to_owned()
            } else {
                database_connection.to_owned()
            },
            ..OwnerSettings::default()
        };

        if let Some(path) = path.as_deref()
            && path.exists()
            && let Ok(contents) = fs::read_to_string(path)
            && let Ok(stored) = serde_json::from_str::<OwnerSettings>(&contents)
        {
            let database_path = settings.database_path.clone();
            let database_type = settings.database_type.clone();
            settings = stored;
            settings.database_path = database_path;
            settings.database_type = database_type;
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

    pub fn update(&self, mut next: OwnerSettings) -> OwnerSettings {
        let current = self.snapshot();
        next.database_path = current.database_path.clone();
        next.database_type = current.database_type.clone();
        next.owner_id = current.owner_id.clone();
        if next.session_length <= 0 {
            next.session_length = current.session_length;
        }
        if next.email_port == 0 {
            next.email_port = current.email_port;
        }

        *self.state.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = next.clone();

        if let Some(path) = &self.path {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Ok(json) = serde_json::to_string_pretty(&next) {
                let _ = fs::write(path, json);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
                }
            }
        }

        next
    }

    pub fn set_owner_id(&self, owner_id: &str) {
        let mut state = self.state.write().unwrap_or_else(|poisoned| poisoned.into_inner());
        state.owner_id = owner_id.to_owned();
    }
}

fn sqlite_path(database_url: &str) -> String {
    if let Some(rest) = database_url.strip_prefix("sqlite://") {
        return rest.split('?').next().unwrap_or(rest).to_owned();
    }
    if let Some(rest) = database_url.strip_prefix("sqlite:") {
        return rest.split('?').next().unwrap_or(rest).to_owned();
    }
    database_url.to_owned()
}

pub fn settings_path(base_path: &Path) -> Option<PathBuf> {
    Some(base_path.join("storage/app/settings.json"))
}
