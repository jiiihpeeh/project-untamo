use laravel::model::model;
use serde::{Deserialize, Serialize};

#[model(table = "devices")]
pub struct Device {
    #[key]
    #[column("ID")]
    pub id: String,
    #[column("DeviceName")]
    pub device_name: String,
    #[column("DeviceType")]
    pub device_type: String,
    #[column("User")]
    pub user: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DevicePayload {
    pub id: String,
    #[serde(rename = "deviceName")]
    pub device_name: String,
    #[serde(rename = "type")]
    pub device_type: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceOut {
    pub id: String,
    #[serde(rename = "deviceName")]
    pub device_name: String,
    #[serde(rename = "type")]
    pub device_type: String,
}

impl Device {
    pub fn to_out(&self) -> DeviceOut {
        DeviceOut {
            id: self.id.clone(),
            device_name: self.device_name.clone(),
            device_type: self.device_type.clone(),
        }
    }
}
