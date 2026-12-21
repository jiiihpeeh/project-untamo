use laravel::model::model;

#[model(table = "qr")]
pub struct QrToken {
    #[key]
    #[column("ID")]
    pub id: i64,
    #[column("Token")]
    pub token: String,
    #[column("User")]
    pub user: String,
    #[column("Time")]
    pub time: i64,
}
