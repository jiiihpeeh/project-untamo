use laravel::config::Section;

fn default_push_ttl_seconds() -> u64 {
    300
}

fn default_fcm_base_url() -> String {
    "https://fcm.googleapis.com".to_owned()
}

fn default_bridge_ttl_days() -> u64 {
    60
}

#[derive(Debug, Clone, Section)]
pub struct Autopush {
    #[env("AUTOPUSH_ENABLED", default = false)]
    pub enabled: bool,
    #[env("AUTOPUSH_ENDPOINT_URL", default = "")]
    pub endpoint_url: String,
    #[env("AUTOPUSH_APP_ID", default = "")]
    pub app_id: String,
    #[env("AUTOPUSH_VAPID_PUBLIC_KEY", default = "")]
    pub vapid_public_key: String,
    #[env("AUTOPUSH_VAPID_PRIVATE_KEY", default = "")]
    pub vapid_private_key: String,
    #[env("AUTOPUSH_VAPID_SUBJECT", default = "")]
    pub vapid_subject: String,
    #[env("AUTOPUSH_PUSH_TTL_SECONDS", default = default_push_ttl_seconds())]
    pub push_ttl_seconds: u64,
    #[env("AUTOPUSH_FCM_CREDENTIALS", "AUTOEND__FCM__SERVER_CREDENTIALS", default = "")]
    pub fcm_credentials: String,
    #[env("AUTOPUSH_FCM_BASE_URL", default = default_fcm_base_url())]
    pub fcm_base_url: String,
    #[env("AUTOPUSH_FCM_REGISTRATION_TTL_DAYS", default = default_bridge_ttl_days())]
    pub fcm_registration_ttl_days: u64,
}
