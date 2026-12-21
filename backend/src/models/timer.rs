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
    #[column("Kind")]
    pub kind: String,
    #[column("DurationMs")]
    pub duration_ms: i64,
    #[column("RemainingMs")]
    pub remaining_ms: i64,
    #[column("Running")]
    pub running: bool,
    #[column("EndsAt")]
    pub ends_at: i64,
    #[column("Updated")]
    pub updated: i64,
    #[column("Devices")]
    pub devices: String,
}

pub fn default_timer_kind() -> String {
    "stopwatch".to_owned()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TimerOut {
    pub id: String,
    pub title: String,
    pub laps: Vec<u64>,
    pub created: i64,
    #[serde(default = "default_timer_kind")]
    pub kind: String,
    pub duration_ms: u64,
    pub remaining_ms: u64,
    pub running: bool,
    pub ends_at: i64,
    pub updated: i64,
    pub devices: Vec<String>,
}

impl Timer {
    pub fn to_out(&self) -> TimerOut {
        TimerOut {
            id: self.id.clone(),
            title: self.title.clone(),
            laps: serde_json::from_str(&self.laps).unwrap_or_default(),
            created: self.created,
            kind: if self.kind.is_empty() {
                default_timer_kind()
            } else {
                self.kind.clone()
            },
            duration_ms: self.duration_ms.max(0) as u64,
            remaining_ms: self.remaining_ms.max(0) as u64,
            running: self.running,
            ends_at: self.ends_at,
            updated: self.updated,
            devices: serde_json::from_str(&self.devices).unwrap_or_default(),
        }
    }
}
