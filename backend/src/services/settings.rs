use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

use crate::config::Untamo;

pub const MAX_QUOTA_LIMIT: u32 = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QuotaSettings {
    pub max_alarms_per_user: u32,
    pub max_devices_per_user: u32,
    pub max_timers_per_user: u32,
}

impl Default for QuotaSettings {
    fn default() -> Self {
        Self {
            max_alarms_per_user: 100,
            max_devices_per_user: 32,
            max_timers_per_user: 100,
        }
    }
}

impl QuotaSettings {
    pub fn is_valid(&self) -> bool {
        [
            self.max_alarms_per_user,
            self.max_devices_per_user,
            self.max_timers_per_user,
        ]
        .into_iter()
        .all(|limit| (1..=MAX_QUOTA_LIMIT).contains(&limit))
    }

    fn sanitized(mut self) -> Self {
        let default = Self::default();
        if self.max_alarms_per_user == 0 || self.max_alarms_per_user > MAX_QUOTA_LIMIT {
            self.max_alarms_per_user = default.max_alarms_per_user;
        }
        if self.max_devices_per_user == 0 || self.max_devices_per_user > MAX_QUOTA_LIMIT {
            self.max_devices_per_user = default.max_devices_per_user;
        }
        if self.max_timers_per_user == 0 || self.max_timers_per_user > MAX_QUOTA_LIMIT {
            self.max_timers_per_user = default.max_timers_per_user;
        }
        self
    }
}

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
    #[serde(default)]
    pub quotas: QuotaSettings,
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
            quotas: QuotaSettings::default(),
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
        settings.quotas = settings.quotas.sanitized();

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
            settings.quotas = settings.quotas.sanitized();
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

    fn write_atomic(path: &Path, settings: &OwnerSettings) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(settings)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(format!(".tmp.{}", std::process::id()));
        let tmp = PathBuf::from(tmp);
        let write_result = (|| -> io::Result<()> {
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                use std::os::unix::fs::PermissionsExt as _;
                let mut file = fs::OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .mode(0o600)
                    .open(&tmp)?;
                file.write_all(json.as_bytes())?;
                file.sync_all()?;
                fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
            }
            #[cfg(not(unix))]
            {
                fs::write(&tmp, json.as_bytes())?;
            }
            Ok(())
        })();
        if let Err(error) = write_result {
            let _ = fs::remove_file(&tmp);
            return Err(error);
        }
        if let Err(error) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(error);
        }
        #[cfg(unix)]
        if let Some(parent) = path.parent()
            && let Ok(directory) = fs::File::open(parent)
        {
            let _ = directory.sync_all();
        }
        Ok(())
    }

    pub fn update(&self, mut next: OwnerSettings) -> Result<OwnerSettings, String> {
        let mut state = self.state.write().unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = state.clone();
        next.database_path = current.database_path;
        next.database_type = current.database_type;
        next.database_auth_configured = current.database_auth_configured;
        next.owner_id = current.owner_id;
        next.quotas = current.quotas.clone();
        if next.session_length <= 0 {
            next.session_length = current.session_length;
        }
        if next.email_port == 0 {
            next.email_port = current.email_port;
        }

        if let Some(path) = &self.path {
            Self::write_atomic(path, &next).map_err(|error| error.to_string())?;
        }
        *state = next.clone();
        Ok(next)
    }

    pub fn update_quotas(&self, quotas: QuotaSettings) -> Result<QuotaSettings, String> {
        let mut state = self.state.write().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut next = state.clone();
        next.quotas = quotas.sanitized();
        if let Some(path) = &self.path {
            Self::write_atomic(path, &next).map_err(|error| error.to_string())?;
        }
        let saved = next.quotas.clone();
        *state = next;
        Ok(saved)
    }

    pub fn set_owner_id(&self, owner_id: &str) {
        let mut state = self.state.write().unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.owner_id == owner_id {
            return;
        }
        let mut next = state.clone();
        next.owner_id = owner_id.to_owned();
        if let Some(path) = &self.path
            && let Err(error) = Self::write_atomic(path, &next)
        {
            tracing::warn!(%error, "failed to persist owner id");
            return;
        }
        *state = next;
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

    #[test]
    fn update_quotas_persists_and_owner_update_preserves_them() {
        let temp = std::env::temp_dir().join(format!("untamo-settings-quotas-{}", std::process::id()));
        let _ = fs::remove_file(&temp);
        let path = temp.join("settings.json");
        let settings = Settings {
            state: RwLock::new(OwnerSettings::default()),
            path: Some(path.clone()),
        };
        let quotas = QuotaSettings {
            max_alarms_per_user: 7,
            max_devices_per_user: 3,
            max_timers_per_user: 5,
        };
        assert_eq!(settings.update_quotas(quotas.clone()).unwrap(), quotas);
        let mut next = settings.snapshot();
        next.session_length = 60_000;
        next.quotas = QuotaSettings::default();
        let updated = settings.update(next).unwrap();
        assert_eq!(updated.quotas, quotas);
        assert_eq!(settings.snapshot().quotas, quotas);
        let loaded = Settings::load(
            &Untamo {
                trusted_proxies: String::new(),
                activate_auto: false,
                activate_email: false,
                session_length: 31_536_000_000,
                email: String::new(),
                email_identity: String::new(),
                email_password: String::new(),
                email_server: String::new(),
                email_port: 587,
                email_plain_auth: false,
            },
            "",
            "local",
            Some(path.clone()),
        );
        assert_eq!(loaded.snapshot().quotas, quotas);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn write_atomic_reports_io_errors() {
        let temp = std::env::temp_dir().join(format!("untamo-settings-write-error-{}", std::process::id()));
        let _ = fs::remove_file(&temp);
        let _ = fs::remove_dir_all(&temp);
        fs::write(&temp, b"not a directory").expect("create blocker file");
        let path = temp.join("settings.json");
        let error = Settings::write_atomic(&path, &OwnerSettings::default())
            .expect_err("writing under a regular file must fail");
        assert!(error.kind() == io::ErrorKind::AlreadyExists || error.kind() == io::ErrorKind::NotADirectory);
        let _ = fs::remove_file(&temp);
    }
}
