use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

static AUTH_FAILURES: AtomicU64 = AtomicU64::new(0);
static SYNC_REQUESTS: AtomicU64 = AtomicU64::new(0);
static SYNC_FAILURES: AtomicU64 = AtomicU64::new(0);
static ALARM_CREATES: AtomicU64 = AtomicU64::new(0);
static ALARM_UPDATES: AtomicU64 = AtomicU64::new(0);
static ALARM_DELETES: AtomicU64 = AtomicU64::new(0);
static ALARM_CREATE_FAILURES: AtomicU64 = AtomicU64::new(0);
static ALARM_UPDATE_FAILURES: AtomicU64 = AtomicU64::new(0);
static ALARM_DELETE_FAILURES: AtomicU64 = AtomicU64::new(0);
static DEVICE_CREATES: AtomicU64 = AtomicU64::new(0);
static DEVICE_UPDATES: AtomicU64 = AtomicU64::new(0);
static DEVICE_DELETES: AtomicU64 = AtomicU64::new(0);
static TIMER_CREATES: AtomicU64 = AtomicU64::new(0);
static TIMER_UPDATES: AtomicU64 = AtomicU64::new(0);
static TIMER_DELETES: AtomicU64 = AtomicU64::new(0);
static WS_CONNECTIONS: AtomicU64 = AtomicU64::new(0);
static WS_RECONNECTS: AtomicU64 = AtomicU64::new(0);
static WS_AUTH_FAILURES: AtomicU64 = AtomicU64::new(0);
static WS_CLIENT_CLOSED: AtomicU64 = AtomicU64::new(0);
static WS_SLOW_DISCONNECTS: AtomicU64 = AtomicU64::new(0);
static WS_SERVER_CLOSED: AtomicU64 = AtomicU64::new(0);
static WS_SESSION_CLOSED: AtomicU64 = AtomicU64::new(0);

fn bump(counter: &AtomicU64) {
    let _ = counter.fetch_add(1, Ordering::Relaxed);
}

/// Aggregate, process-local reliability counters exposed to owners. No user,
/// alarm, device, or token identifiers are included.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReliabilitySnapshot {
    pub auth_failures: u64,
    pub sync_requests: u64,
    pub sync_failures: u64,
    pub alarm_creates: u64,
    pub alarm_updates: u64,
    pub alarm_deletes: u64,
    pub alarm_create_failures: u64,
    pub alarm_update_failures: u64,
    pub alarm_delete_failures: u64,
    pub device_creates: u64,
    pub device_updates: u64,
    pub device_deletes: u64,
    pub timer_creates: u64,
    pub timer_updates: u64,
    pub timer_deletes: u64,
    pub ws_connections: u64,
    pub ws_reconnects: u64,
    pub ws_auth_failures: u64,
    pub ws_client_closed: u64,
    pub ws_slow_disconnects: u64,
    pub ws_server_closed: u64,
    pub ws_session_closed: u64,
}

pub fn snapshot() -> ReliabilitySnapshot {
    ReliabilitySnapshot {
        auth_failures: AUTH_FAILURES.load(Ordering::Relaxed),
        sync_requests: SYNC_REQUESTS.load(Ordering::Relaxed),
        sync_failures: SYNC_FAILURES.load(Ordering::Relaxed),
        alarm_creates: ALARM_CREATES.load(Ordering::Relaxed),
        alarm_updates: ALARM_UPDATES.load(Ordering::Relaxed),
        alarm_deletes: ALARM_DELETES.load(Ordering::Relaxed),
        alarm_create_failures: ALARM_CREATE_FAILURES.load(Ordering::Relaxed),
        alarm_update_failures: ALARM_UPDATE_FAILURES.load(Ordering::Relaxed),
        alarm_delete_failures: ALARM_DELETE_FAILURES.load(Ordering::Relaxed),
        device_creates: DEVICE_CREATES.load(Ordering::Relaxed),
        device_updates: DEVICE_UPDATES.load(Ordering::Relaxed),
        device_deletes: DEVICE_DELETES.load(Ordering::Relaxed),
        timer_creates: TIMER_CREATES.load(Ordering::Relaxed),
        timer_updates: TIMER_UPDATES.load(Ordering::Relaxed),
        timer_deletes: TIMER_DELETES.load(Ordering::Relaxed),
        ws_connections: WS_CONNECTIONS.load(Ordering::Relaxed),
        ws_reconnects: WS_RECONNECTS.load(Ordering::Relaxed),
        ws_auth_failures: WS_AUTH_FAILURES.load(Ordering::Relaxed),
        ws_client_closed: WS_CLIENT_CLOSED.load(Ordering::Relaxed),
        ws_slow_disconnects: WS_SLOW_DISCONNECTS.load(Ordering::Relaxed),
        ws_server_closed: WS_SERVER_CLOSED.load(Ordering::Relaxed),
        ws_session_closed: WS_SESSION_CLOSED.load(Ordering::Relaxed),
    }
}

pub fn record_auth_failure() {
    bump(&AUTH_FAILURES);
}
pub fn record_sync_request() {
    bump(&SYNC_REQUESTS);
}
pub fn record_sync_failure() {
    bump(&SYNC_FAILURES);
}
pub fn record_alarm_create() {
    bump(&ALARM_CREATES);
}
pub fn record_alarm_update() {
    bump(&ALARM_UPDATES);
}
pub fn record_alarm_delete() {
    bump(&ALARM_DELETES);
}
pub fn record_alarm_create_failure() {
    bump(&ALARM_CREATE_FAILURES);
}
pub fn record_alarm_update_failure() {
    bump(&ALARM_UPDATE_FAILURES);
}
pub fn record_alarm_delete_failure() {
    bump(&ALARM_DELETE_FAILURES);
}
pub fn record_device_create() {
    bump(&DEVICE_CREATES);
}
pub fn record_device_update() {
    bump(&DEVICE_UPDATES);
}
pub fn record_device_delete() {
    bump(&DEVICE_DELETES);
}
pub fn record_timer_create() {
    bump(&TIMER_CREATES);
}
pub fn record_timer_update() {
    bump(&TIMER_UPDATES);
}
pub fn record_timer_delete() {
    bump(&TIMER_DELETES);
}
pub fn record_ws_connection() {
    bump(&WS_CONNECTIONS);
}
pub fn record_ws_reconnect() {
    bump(&WS_RECONNECTS);
}
pub fn record_ws_auth_failure() {
    bump(&WS_AUTH_FAILURES);
}
pub fn record_ws_client_closed() {
    bump(&WS_CLIENT_CLOSED);
}
pub fn record_ws_slow_disconnect() {
    bump(&WS_SLOW_DISCONNECTS);
}
pub fn record_ws_server_closed() {
    bump(&WS_SERVER_CLOSED);
}
pub fn record_ws_session_closed() {
    bump(&WS_SESSION_CLOSED);
}
