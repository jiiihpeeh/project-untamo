use laravel::model::model;

#[model(table = "email")]
pub struct QueuedEmail {
    #[key]
    #[column("ID")]
    pub id: i64,
    #[column("User")]
    pub user: String,
    #[column("Success")]
    pub success: bool,
    #[column("Subject")]
    pub subject: String,
    #[column("Body")]
    pub body: String,
    #[column("Time")]
    pub time: i64,
}
