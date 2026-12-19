use laravel::model::model;

#[model(table = "push_subscriptions")]
pub struct PushSubscription {
    #[key]
    #[column("ID")]
    pub id: i64,
    #[column("UserID")]
    pub user_id: String,
    #[column("SessionID")]
    pub session_id: String,
    #[column("Provider")]
    pub provider: String,
    #[column("Transport")]
    pub transport: String,
    #[column("Endpoint")]
    pub endpoint: String,
    #[column("UAID")]
    pub uaid: String,
    #[column("ChannelID")]
    pub channel_id: String,
    #[column("CreatedAt")]
    pub created: i64,
    #[column("LastSuccessAt")]
    pub last_success: i64,
    #[column("FailureCount")]
    pub failures: i64,
}
