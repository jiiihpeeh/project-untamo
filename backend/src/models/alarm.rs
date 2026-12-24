use laravel::model::model;
use serde::{Deserialize, Serialize};

#[model(table = "alarms")]
pub struct Alarm {
    #[key]
    #[column("ID")]
    pub id: String,
    #[column("Occurrence")]
    pub occurrence: String,
    #[column("Time")]
    pub time: String,
    #[column("Weekdays")]
    pub weekdays: String,
    #[column("Date")]
    pub date: String,
    #[column("Label")]
    pub label: String,
    #[column("Devices")]
    pub devices: String,
    #[column("Snooze")]
    pub snooze: String,
    #[column("Tune")]
    pub tune: String,
    #[column("Active")]
    pub active: bool,
    #[column("User")]
    pub user: String,
    #[column("Modified")]
    pub modified: i64,
    #[column("Fingerprint")]
    pub fingerprint: String,
    #[column("CloseTask")]
    pub close_task: bool,
    #[column("Offline")]
    pub offline: bool,
    #[column("ClientKey")]
    pub client_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AlarmOut {
    pub id: String,
    pub occurrence: String,
    pub time: [u8; 2],
    pub weekdays: u8,
    pub date: [u16; 3],
    pub label: String,
    pub devices: Vec<String>,
    pub snooze: Vec<i64>,
    pub tune: String,
    pub active: bool,
    pub modified: i64,
    pub fingerprint: String,
    pub close_task: bool,
}

fn parse_i64(value: &str) -> i64 {
    value.trim().parse::<i64>().unwrap_or(0)
}

impl Alarm {
    pub fn pack_time(out: &AlarmOut) -> String {
        (i64::from(out.time[0]) * 100 + i64::from(out.time[1])).to_string()
    }

    pub fn pack_weekdays(out: &AlarmOut) -> String {
        out.weekdays.to_string()
    }

    pub fn pack_date(out: &AlarmOut) -> String {
        (i64::from(out.date[0]) * 10000 + i64::from(out.date[1]) * 100 + i64::from(out.date[2])).to_string()
    }

    pub fn pack_devices(out: &AlarmOut) -> String {
        serde_json::to_string(&out.devices).unwrap_or_else(|_| "[]".to_owned())
    }

    pub fn pack_snooze(out: &AlarmOut) -> String {
        serde_json::to_string(&out.snooze).unwrap_or_else(|_| "[]".to_owned())
    }

    pub fn to_out(&self) -> AlarmOut {
        let time = parse_i64(&self.time);
        let date = parse_i64(&self.date);
        AlarmOut {
            id: self.id.clone(),
            occurrence: self.occurrence.clone(),
            time: [(time / 100).clamp(0, 255) as u8, (time % 100).clamp(0, 255) as u8],
            weekdays: parse_i64(&self.weekdays).clamp(0, 255) as u8,
            date: [
                (date / 10000).clamp(0, 65535) as u16,
                ((date / 100) % 100).clamp(0, 65535) as u16,
                (date % 100).clamp(0, 65535) as u16,
            ],
            label: self.label.clone(),
            devices: serde_json::from_str(&self.devices).unwrap_or_default(),
            snooze: serde_json::from_str(&self.snooze).unwrap_or_default(),
            tune: self.tune.clone(),
            active: self.active,
            modified: self.modified,
            fingerprint: self.fingerprint.clone(),
            close_task: self.close_task,
        }
    }
}
