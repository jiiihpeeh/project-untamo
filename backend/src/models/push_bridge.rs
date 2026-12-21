use laravel::model::model;

#[model(table = "push_bridge_users")]
pub struct PushBridgeUser {
    #[key]
    #[column("UAID")]
    pub uaid: String,
    #[column("AppID")]
    pub app_id: String,
    #[column("FCMToken")]
    pub fcm_token: String,
    #[column("SecretHash")]
    pub secret_hash: String,
    #[column("CreatedAt")]
    pub created: i64,
    #[column("LastSeenAt")]
    pub last_seen: i64,
}

#[model(table = "push_bridge_channels")]
pub struct PushBridgeChannel {
    #[key]
    #[column("ChannelID")]
    pub channel_id: String,
    #[column("UAID")]
    pub uaid: String,
    #[column("EndpointToken")]
    pub endpoint_token: String,
    #[column("CreatedAt")]
    pub created: i64,
}
