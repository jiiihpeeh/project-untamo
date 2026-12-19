use laravel::model::model;

#[model(table = "sessions")]
pub struct Session {
    #[key]
    #[column("ID")]
    pub id: String,
    #[column("UserId")]
    pub user_id: String,
    #[column("Token")]
    pub token: String,
    #[column("WsToken")]
    pub ws_token: String,
    #[column("Time")]
    pub time: i64,
    #[column("WsPair")]
    pub ws_pair: String,
}

impl Session {
    pub fn is_expired(&self, now_ms: i64) -> bool {
        self.time < now_ms
    }
}
