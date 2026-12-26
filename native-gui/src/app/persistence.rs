use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use untamo_core::PersistedState;
use untamo_core::api::ApiClient;
use untamo_core::load_state;
use untamo_core::state::save_state_checked;

use super::UntamoApp;

#[cfg(target_os = "android")]
pub(crate) const AUDIO_EXTENSION: &str = "opus";
#[cfg(not(target_os = "android"))]
pub(crate) const AUDIO_EXTENSION: &str = "flac";

fn json_array(value: Option<&serde_json::Value>) -> Vec<serde_json::Value> {
    value
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn item_id(value: &serde_json::Value) -> Option<String> {
    value
        .get("id")
        .and_then(serde_json::Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

fn item_i64(value: &serde_json::Value, key: &str) -> i64 {
    value
        .get(key)
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0)
}

fn merge_alarm_arrays(
    base: &[serde_json::Value],
    local: &[serde_json::Value],
    disk: &[serde_json::Value],
) -> serde_json::Value {
    let base_by_id: BTreeMap<String, &serde_json::Value> = base
        .iter()
        .filter_map(|item| item_id(item).map(|id| (id, item)))
        .collect();
    let local_by_id: BTreeMap<String, &serde_json::Value> = local
        .iter()
        .filter_map(|item| item_id(item).map(|id| (id, item)))
        .collect();
    let mut merged: BTreeMap<String, serde_json::Value> = disk
        .iter()
        .filter_map(|item| item_id(item).map(|id| (id, item.clone())))
        .collect();
    for (id, local_item) in &local_by_id {
        let base_item = base_by_id.get(id).copied();
        let local_changed = base_item != Some(*local_item);
        if let Some(disk_item) = merged.get(id) {
            let disk_changed = base_item != Some(disk_item);
            let local_offline = local_item
                .get("offline")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            let take_local = match (local_changed, disk_changed) {
                (true, false) => true,
                (false, true) => false,
                _ => {
                    local_offline
                        && item_i64(local_item, "modified") >= item_i64(disk_item, "modified")
                        || item_i64(local_item, "modified") > item_i64(disk_item, "modified")
                        || (item_i64(local_item, "modified") == item_i64(disk_item, "modified")
                            && local_offline)
                }
            };
            if take_local {
                merged.insert(id.clone(), (*local_item).clone());
            }
        } else if !base_by_id.contains_key(id) {
            merged.insert(id.clone(), (*local_item).clone());
        }
    }
    serde_json::Value::Array(merged.into_values().collect())
}

fn merge_timer_arrays(
    base: &[serde_json::Value],
    local: &[serde_json::Value],
    disk: &[serde_json::Value],
) -> serde_json::Value {
    let base_by_id: BTreeMap<String, &serde_json::Value> = base
        .iter()
        .filter_map(|item| item_id(item).map(|id| (id, item)))
        .collect();
    let local_by_id: BTreeMap<String, &serde_json::Value> = local
        .iter()
        .filter_map(|item| item_id(item).map(|id| (id, item)))
        .collect();
    let mut merged: BTreeMap<String, serde_json::Value> = disk
        .iter()
        .filter_map(|item| item_id(item).map(|id| (id, item.clone())))
        .collect();
    for (id, local_item) in &local_by_id {
        let base_item = base_by_id.get(id).copied();
        let local_changed = base_item != Some(*local_item);
        if let Some(disk_item) = merged.get(id) {
            let disk_changed = base_item != Some(disk_item);
            let take_local = match (local_changed, disk_changed) {
                (true, false) => true,
                (false, true) => false,
                _ => item_i64(local_item, "updated") >= item_i64(disk_item, "updated"),
            };
            if take_local {
                merged.insert(id.clone(), (*local_item).clone());
            }
        } else if !base_by_id.contains_key(id) {
            merged.insert(id.clone(), (*local_item).clone());
        }
    }
    serde_json::Value::Array(merged.into_values().collect())
}

fn is_local_preference_key(key: &str) -> bool {
    matches!(
        key,
        "nav_bar_top"
            | "mt"
            | "mb"
            | "height"
            | "card_colors"
            | "clock24"
            | "close_task"
            | "snooze_press"
            | "is_light"
            | "volume"
            | "notification_type"
            | "theme"
            | "fingerprint"
            | "guest"
            | "guest_device_id"
            | "address"
            | "ws_address"
            | "ws_action"
            | "ws_register"
    )
}

fn merge_conflicting_state(
    base: &PersistedState,
    local: &PersistedState,
    disk: &PersistedState,
) -> PersistedState {
    let Ok(serde_json::Value::Object(base_obj)) = serde_json::to_value(base) else {
        return disk.clone();
    };
    let Ok(serde_json::Value::Object(local_obj)) = serde_json::to_value(local) else {
        return disk.clone();
    };
    let Ok(serde_json::Value::Object(disk_obj)) = serde_json::to_value(disk) else {
        return disk.clone();
    };
    let keys: BTreeSet<&String> = base_obj
        .keys()
        .chain(local_obj.keys())
        .chain(disk_obj.keys())
        .collect();
    let mut out = serde_json::Map::new();
    for key in keys {
        if key == "revision" {
            out.insert(key.clone(), serde_json::json!(disk.revision));
            continue;
        }
        let base_value = base_obj.get(key);
        let local_value = local_obj.get(key);
        let disk_value = disk_obj.get(key);
        let merged = if local_value == disk_value {
            local_value.or(disk_value).cloned()
        } else if local_value == base_value {
            disk_value.cloned()
        } else if disk_value == base_value {
            local_value.cloned()
        } else {
            match key.as_str() {
                "alarms" => Some(merge_alarm_arrays(
                    &json_array(base_value),
                    &json_array(local_value),
                    &json_array(disk_value),
                )),
                "timers" => Some(merge_timer_arrays(
                    &json_array(base_value),
                    &json_array(local_value),
                    &json_array(disk_value),
                )),
                key if is_local_preference_key(key) => local_value.cloned(),
                _ => disk_value.cloned(),
            }
        };
        if let Some(value) = merged {
            out.insert(key.clone(), value);
        }
    }
    serde_json::from_value(serde_json::Value::Object(out)).unwrap_or_else(|_| disk.clone())
}

#[cfg(target_os = "android")]
fn bundled_audio(name: &str) -> Option<&'static [u8]> {
    match name {
        "rooster" => Some(include_bytes!(
            "../../../backend/audio-resources/rooster.opus"
        )),
        "analog-watch" => Some(include_bytes!(
            "../../../backend/audio-resources/analog-watch.opus"
        )),
        _ => None,
    }
}

#[cfg(not(target_os = "android"))]
fn bundled_audio(name: &str) -> Option<&'static [u8]> {
    match name {
        "rooster" => Some(include_bytes!(
            "../../../backend/audio-resources/rooster.flac"
        )),
        "analog-watch" => Some(include_bytes!(
            "../../../backend/audio-resources/analog-watch.flac"
        )),
        _ => None,
    }
}

#[cfg(target_os = "android")]
const AUDIO_EXTENSION_PREFERENCE: &[&str] = &["opus", "flac", "wav"];
#[cfg(not(target_os = "android"))]
const AUDIO_EXTENSION_PREFERENCE: &[&str] = &["flac", "wav"];

pub(super) async fn fetch_audio_bytes(
    api: &ApiClient,
    name: &str,
) -> Result<Vec<u8>, untamo_core::ApiError> {
    #[cfg(target_os = "android")]
    {
        api.audio_file_opus(name).await
    }
    #[cfg(not(target_os = "android"))]
    {
        api.audio_file_flac(name).await
    }
}

pub(crate) fn state_path() -> PathBuf {
    std::env::var_os("UNTAMO_EGUI_STATE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::data_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("untamo-egui")
                .join("state.json")
        })
}

impl UntamoApp {
    pub(crate) fn save(&mut self) {
        let mut attempts = 0;
        loop {
            match save_state_checked(&self.state_path, &self.state) {
                Ok(revision) => {
                    self.state.revision = revision;
                    self.committed_state = self.state.clone();
                    break;
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock && attempts < 3 => {
                    let disk = load_state(&self.state_path);
                    let mut merged =
                        merge_conflicting_state(&self.committed_state, &self.state, &disk);
                    merged.revision = disk.revision;
                    self.committed_state = disk;
                    self.state = merged;
                    attempts += 1;
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    tracing::warn!("state changed repeatedly while saving; reloading disk state");
                    self.state = load_state(&self.state_path);
                    self.committed_state = self.state.clone();
                    break;
                }
                Err(err) => {
                    tracing::warn!("failed to save state: {err}");
                    break;
                }
            }
        }
        crate::platform::android_reschedule_alarm();
    }

    /// Read a cached tune from disk only when it is actually needed instead of
    /// keeping every cached track resident in memory for the whole session.
    pub(crate) fn cached_audio(&self, name: &str) -> Option<Vec<u8>> {
        AUDIO_EXTENSION_PREFERENCE
            .iter()
            .find_map(|ext| fs::read(self.audio_dir.join(format!("{name}.{ext}"))).ok())
            .or_else(|| bundled_audio(name).map(<[u8]>::to_vec))
    }

    pub(crate) fn cache_audio(&self, name: &str, bytes: &[u8]) {
        let _ = fs::create_dir_all(&self.audio_dir);
        let _ = fs::write(
            self.audio_dir.join(format!("{name}.{AUDIO_EXTENSION}")),
            bytes,
        );
    }

    /// Install the bundled alarm tunes into the shared audio cache so
    /// headless Android alarm firing also works for a local guest workspace
    /// or while the server is unreachable.
    pub(crate) fn ensure_bundled_audio_cached(&self) {
        let _ = fs::create_dir_all(&self.audio_dir);
        for name in ["rooster", "analog-watch"] {
            let path = self.audio_dir.join(format!("{name}.{AUDIO_EXTENSION}"));
            if !path.exists()
                && let Some(bytes) = bundled_audio(name)
            {
                let _ = fs::write(path, bytes);
            }
        }
    }
}
