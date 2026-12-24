use laravel::config::Section;

fn default_session_length() -> i64 {
    31_536_000_000
}

fn default_email_port() -> u16 {
    587
}

#[derive(Debug, Clone, Section)]
pub struct Untamo {
    #[env("UNTAMO_TRUSTED_PROXIES", default = "")]
    pub trusted_proxies: String,
    #[env("UNTAMO_ACTIVATE_AUTO", default = false)]
    pub activate_auto: bool,
    #[env("UNTAMO_ACTIVATE_EMAIL", default = false)]
    pub activate_email: bool,
    #[env("UNTAMO_SESSION_LENGTH", default = default_session_length())]
    pub session_length: i64,
    #[env("UNTAMO_EMAIL", default = "")]
    pub email: String,
    #[env("UNTAMO_EMAIL_IDENTITY", default = "")]
    pub email_identity: String,
    #[env("UNTAMO_EMAIL_PASSWORD", default = "")]
    pub email_password: String,
    #[env("UNTAMO_EMAIL_SERVER", default = "")]
    pub email_server: String,
    #[env("UNTAMO_EMAIL_PORT", default = default_email_port())]
    pub email_port: u16,
    #[env("UNTAMO_EMAIL_PLAIN_AUTH", default = false)]
    pub email_plain_auth: bool,
}
