#[cfg(feature = "native")]
pub mod api;
pub mod domain;
pub mod models;
#[cfg(feature = "native")]
pub mod push;
#[cfg(feature = "native")]
pub mod state;
#[cfg(feature = "native")]
pub mod sync_engine;

#[cfg(feature = "native")]
pub use api::{ActionEvent, ApiClient, ApiError, action_socket_loop, check_password_strength};
pub use domain::sync::{
    AlarmMerge, RemovedDeviceReconciliation, merge_server_alarms,
    reconcile_offline_alarms_for_devices,
};
pub use models::*;
#[cfg(feature = "native")]
pub use state::{PersistedState, load_state, merge_web_colors, save_state};
#[cfg(feature = "native")]
pub use sync_engine::{
    BaselineSyncOutcome, SyncOutcome, apply_update, sync_baseline, sync_from_push,
};

#[cfg(all(test, feature = "native"))]
mod test_support;
