use laravel::model::model;

#[model(table = "webColors")]
pub struct WebColor {
    #[key]
    #[column("ID")]
    pub id: i64,
    #[column("USER")]
    pub user: String,
    #[column("WebColors")]
    pub web_colors: String,
}
