use laravel::model::model;

#[model(table = "admin")]
pub struct Admin {
    #[key]
    #[column("ID")]
    pub id: i64,
    #[column("Token")]
    pub token: String,
    #[column("UserId")]
    pub user_id: String,
    #[column("Time")]
    pub time: i64,
}

#[derive(Debug, Clone, Default)]
pub struct AdminSession {
    pub token: String,
    pub user_id: String,
    pub time: i64,
}
