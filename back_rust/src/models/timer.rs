use laravel::model::model;
use serde::{Deserialize, Serialize};

#[model(table = "timers")]
pub struct Timer {
    #[key]
    #[column("ID")]
    pub id: String,
    #[column("Title")]
    pub title: String,
    #[column("Laps")]
    pub laps: String,
    #[column("User")]
    pub user: String,
    #[column("Created")]
    pub created: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TimerOut {
    pub id: String,
    pub title: String,
    pub laps: Vec<u64>,
    pub created: i64,
}

impl Timer {
    pub fn to_out(&self) -> TimerOut {
        TimerOut {
            id: self.id.clone(),
            title: self.title.clone(),
            laps: serde_json::from_str(&self.laps).unwrap_or_default(),
            created: self.created,
        }
    }
}
