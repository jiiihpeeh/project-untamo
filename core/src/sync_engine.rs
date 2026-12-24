use std::path::Path;
use std::time::Instant;

use crate::api::ApiClient;
use crate::domain::reminder::{TimerReminder, timer_reminder_due, timer_reminder_title};
use crate::domain::sync::{merge_server_alarms, reconcile_offline_alarms_for_devices};
use crate::models::{Timer, UpdateResponse, UserColors};
use crate::state::{PersistedState, load_state, merge_web_colors, save_state};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncOutcome {
    Updated { web_colors_updated: bool },
    Unauthorized,
    Error { message: String, retryable: bool },
}

impl SyncOutcome {
    pub fn to_json(&self) -> String {
        match self {
            Self::Updated { web_colors_updated } => serde_json::json!({
                "status": "updated",
                "webColorsUpdated": web_colors_updated,
            })
            .to_string(),
            Self::Unauthorized => serde_json::json!({
                "status": "unauthorized",
                "message": "Session expired",
            })
            .to_string(),
            Self::Error { message, retryable } => serde_json::json!({
                "status": "error",
                "message": message,
                "retryable": retryable,
            })
            .to_string(),
        }
    }
}

pub fn apply_update(
    state: &mut PersistedState,
    update: UpdateResponse,
    colors: Option<UserColors>,
) {
    let devices_were_empty = state.devices.is_empty();
    state.user = update.user;
    state.alarms = PersistedState::unique_alarms(update.alarms);
    state.devices = PersistedState::unique_devices(update.devices);
    state.timers = update.timers;
    if devices_were_empty {
        state.viewable_devices = state
            .devices
            .iter()
            .map(|device| device.id.clone())
            .collect();
    }
    if let Some(colors) = colors {
        state.web_colors = merge_web_colors(colors);
    }
    state
        .viewable_devices
        .retain(|id| state.devices.iter().any(|device| device.id == *id));
    if let Some(current) = state.current_device.as_deref()
        && !state.devices.iter().any(|device| device.id == current)
    {
        state.current_device = None;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlarmActionKind {
    Snooze,
    Stop,
}

impl AlarmActionKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "snooze" => Some(Self::Snooze),
            "stop" => Some(Self::Stop),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Snooze => "snooze",
            Self::Stop => "stop",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlarmActionOutcome {
    Updated { offline: bool },
    NotFound,
    Error { message: String },
}

impl AlarmActionOutcome {
    pub fn to_json(&self) -> String {
        match self {
            Self::Updated { offline } => serde_json::json!({
                "status": "updated",
                "offline": offline,
            })
            .to_string(),
            Self::NotFound => serde_json::json!({
                "status": "not_found",
                "message": "Alarm not found",
            })
            .to_string(),
            Self::Error { message } => serde_json::json!({
                "status": "error",
                "message": message,
            })
            .to_string(),
        }
    }
}

/// Applies the same snooze/reset semantics as the in-app PlayAlarm actions to
/// an alarm in a persisted state snapshot. Snooze appends the current time
/// (dropping entries older than one hour); Stop resets snooze to `[0]`.
pub fn apply_alarm_action_to_state(
    state: &mut PersistedState,
    action: AlarmActionKind,
    alarm_id: &str,
    now_ms: i64,
) -> Option<crate::models::Alarm> {
    let fingerprint = state.fingerprint.clone();
    let alarm = state.alarms.iter_mut().find(|alarm| alarm.id == alarm_id)?;
    match action {
        AlarmActionKind::Snooze => {
            alarm
                .snooze
                .retain(|snooze| *snooze > now_ms - 60 * 60 * 1000);
            alarm.snooze.push(now_ms);
        }
        AlarmActionKind::Stop => {
            alarm.snooze = vec![0];
        }
    }
    alarm.fingerprint = fingerprint;
    alarm.modified = now_ms;
    Some(alarm.clone())
}

/// Headless notification Snooze/Stop handling for a killed or backgrounded UI:
/// updates the persisted snapshot immediately and then best-effort PUTs the
/// alarm to the server (marking it offline on failure, mirroring the in-app
/// silent update path).
/// Applies a notification Snooze/Stop action to the persisted snapshot without
/// waiting for network I/O. The alarm is marked offline so the next baseline
/// sync flushes it to the server.
pub fn apply_alarm_notification_action_local(
    state_path: &Path,
    action: AlarmActionKind,
    alarm_id: &str,
) -> AlarmActionOutcome {
    let now_ms = chrono::Local::now().timestamp_millis();
    let mut snapshot = load_state(state_path);
    let Some(alarm) = apply_alarm_action_to_state(&mut snapshot, action, alarm_id, now_ms) else {
        return AlarmActionOutcome::NotFound;
    };
    if let Some(existing) = snapshot.alarms.iter_mut().find(|item| item.id == alarm.id) {
        existing.offline = true;
    }
    if let Err(error) = save_state(state_path, &snapshot) {
        return AlarmActionOutcome::Error {
            message: format!("Failed to save state: {error}"),
        };
    }
    AlarmActionOutcome::Updated { offline: true }
}

pub async fn apply_alarm_notification_action(
    state_path: &Path,
    action: AlarmActionKind,
    alarm_id: &str,
) -> AlarmActionOutcome {
    let now_ms = chrono::Local::now().timestamp_millis();
    let mut snapshot = load_state(state_path);
    let Some(alarm) = apply_alarm_action_to_state(&mut snapshot, action, alarm_id, now_ms) else {
        return AlarmActionOutcome::NotFound;
    };
    if let Err(error) = save_state(state_path, &snapshot) {
        return AlarmActionOutcome::Error {
            message: format!("Failed to save state: {error}"),
        };
    }
    if snapshot.token.is_empty() {
        return AlarmActionOutcome::Updated { offline: true };
    }

    let mut api = ApiClient::new(snapshot.address.clone());
    api.set_token(snapshot.token.clone());
    match api.update_alarm(&alarm).await {
        Ok(updated) => {
            let mut latest = load_state(state_path);
            if latest.token == snapshot.token
                && let Some(existing) = latest.alarms.iter_mut().find(|item| item.id == updated.id)
                && existing.modified == now_ms
            {
                *existing = updated;
                if let Err(error) = save_state(state_path, &latest) {
                    return AlarmActionOutcome::Error {
                        message: format!("Failed to save state: {error}"),
                    };
                }
            }
            AlarmActionOutcome::Updated { offline: false }
        }
        Err(_) => {
            let mut latest = load_state(state_path);
            if let Some(existing) = latest.alarms.iter_mut().find(|item| item.id == alarm.id)
                && existing.modified == now_ms
            {
                existing.offline = true;
                let _ = save_state(state_path, &latest);
            }
            AlarmActionOutcome::Updated { offline: true }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimerReminderOutcome {
    Completed { offline: bool },
    NotFound,
    NotDue,
    Error { message: String },
}

impl TimerReminderOutcome {
    pub fn to_json(&self) -> String {
        match self {
            Self::Completed { offline } => serde_json::json!({
                "status": "completed",
                "offline": offline,
            })
            .to_string(),
            Self::NotFound => serde_json::json!({
                "status": "not_found",
                "message": "Timer not found",
            })
            .to_string(),
            Self::NotDue => serde_json::json!({
                "status": "not_due",
                "message": "Timer is not due",
            })
            .to_string(),
            Self::Error { message } => serde_json::json!({
                "status": "error",
                "message": message,
            })
            .to_string(),
        }
    }
}

/// Marks a due countdown timer finished in the persisted snapshot. Returns
/// `NotDue` for stale reminder broadcasts (paused, deleted, foreign-device, or
/// rescheduled timers) so notifications are only posted for live reminders.
pub fn apply_timer_reminder_completion_to_state(
    state: &mut PersistedState,
    timer_id: &str,
    now_ms: i64,
) -> Result<Timer, TimerReminderOutcome> {
    let current_device = state.current_device.clone();
    let Some(index) = state.timers.iter().position(|timer| timer.id == timer_id) else {
        return Err(TimerReminderOutcome::NotFound);
    };
    if !timer_reminder_due(&state.timers[index], current_device.as_deref(), now_ms) {
        return Err(TimerReminderOutcome::NotDue);
    }
    let timer = &mut state.timers[index];
    timer.running = false;
    timer.remaining_ms = 0;
    timer.ends_at = 0;
    timer.updated = now_ms;
    Ok(timer.clone())
}

/// Completes a due countdown timer locally without waiting for network I/O.
/// Baseline sync preserves and uploads the newer finished timer state.
pub fn complete_timer_reminder_local(state_path: &Path, timer_id: &str) -> TimerReminderOutcome {
    let now_ms = chrono::Local::now().timestamp_millis();
    let mut snapshot = load_state(state_path);
    if let Err(outcome) = apply_timer_reminder_completion_to_state(&mut snapshot, timer_id, now_ms)
    {
        return outcome;
    }
    if let Err(error) = save_state(state_path, &snapshot) {
        return TimerReminderOutcome::Error {
            message: format!("Failed to save state: {error}"),
        };
    }
    TimerReminderOutcome::Completed { offline: true }
}

/// Completes every countdown timer currently due for the current device and
/// returns the reminders that should be posted by a headless caller.
pub fn complete_due_timer_reminders_local(state_path: &Path, now_ms: i64) -> Vec<TimerReminder> {
    let mut snapshot = load_state(state_path);
    if snapshot.token.is_empty() && !snapshot.guest {
        return Vec::new();
    }
    let current_device = snapshot.current_device.clone();
    let due: Vec<(String, String, i64)> = snapshot
        .timers
        .iter()
        .filter(|timer| timer_reminder_due(timer, current_device.as_deref(), now_ms))
        .map(|timer| (timer.id.clone(), timer_reminder_title(timer), timer.ends_at))
        .collect();
    if due.is_empty() {
        return Vec::new();
    }
    let mut reminders = Vec::with_capacity(due.len());
    for (id, title, due_at) in due {
        if apply_timer_reminder_completion_to_state(&mut snapshot, &id, now_ms).is_ok() {
            reminders.push(TimerReminder { id, title, due_at });
        }
    }
    if !reminders.is_empty() && save_state(state_path, &snapshot).is_err() {
        return Vec::new();
    }
    reminders
}

/// Headless timer-reminder completion for a backgrounded/killed UI: validates
/// the timer is still due, persists the finished state, and best-effort PUTs it
/// to the server.
pub async fn complete_timer_reminder(state_path: &Path, timer_id: &str) -> TimerReminderOutcome {
    let now_ms = chrono::Local::now().timestamp_millis();
    let mut snapshot = load_state(state_path);
    let timer = match apply_timer_reminder_completion_to_state(&mut snapshot, timer_id, now_ms) {
        Ok(timer) => timer,
        Err(outcome) => return outcome,
    };
    if let Err(error) = save_state(state_path, &snapshot) {
        return TimerReminderOutcome::Error {
            message: format!("Failed to save state: {error}"),
        };
    }
    if snapshot.token.is_empty() {
        return TimerReminderOutcome::Completed { offline: true };
    }

    let mut api = ApiClient::new(snapshot.address.clone());
    api.set_token(snapshot.token.clone());
    match api.update_timer(&timer).await {
        Ok(updated) => {
            let mut latest = load_state(state_path);
            if latest.token == snapshot.token
                && let Some(existing) = latest.timers.iter_mut().find(|item| item.id == updated.id)
                && existing.updated == now_ms
            {
                *existing = updated;
                if let Err(error) = save_state(state_path, &latest) {
                    return TimerReminderOutcome::Error {
                        message: format!("Failed to save state: {error}"),
                    };
                }
            }
            TimerReminderOutcome::Completed { offline: false }
        }
        Err(_) => TimerReminderOutcome::Completed { offline: true },
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BaselineSyncOutcome {
    Updated {
        web_colors_updated: bool,
        flushed: usize,
        pending: usize,
    },
    NoSession,
    Unauthorized,
    Error {
        message: String,
        retryable: bool,
    },
}

impl BaselineSyncOutcome {
    pub fn to_json(&self) -> String {
        match self {
            Self::Updated {
                web_colors_updated,
                flushed,
                pending,
            } => serde_json::json!({
                "status": "updated",
                "webColorsUpdated": web_colors_updated,
                "flushed": flushed,
                "pending": pending,
            })
            .to_string(),
            Self::NoSession => serde_json::json!({
                "status": "no_session",
            })
            .to_string(),
            Self::Unauthorized => serde_json::json!({
                "status": "unauthorized",
                "message": "Session expired",
            })
            .to_string(),
            Self::Error { message, retryable } => serde_json::json!({
                "status": "error",
                "message": message,
                "retryable": retryable,
            })
            .to_string(),
        }
    }
}

struct SyncReport {
    web_colors_updated: bool,
    flushed: usize,
    pending: usize,
}

enum SyncFailure {
    NoSession,
    Unauthorized,
    SessionChanged,
    Error { message: String, retryable: bool },
}

fn clear_session_for_sync(state_path: &Path, used_token: &str) -> SyncFailure {
    let mut latest = load_state(state_path);
    if latest.token != used_token {
        return SyncFailure::SessionChanged;
    }
    let pending_discarded = latest.alarms.iter().filter(|alarm| alarm.offline).count();
    latest.clear_session();
    if pending_discarded > 0 {
        tracing::info!(
            target: "untamo_reliability",
            event = "sync_session_expired",
            outcome = "pending_offline_changes_discarded",
            pending_discarded,
            "session expired during queued sync; pending offline changes discarded"
        );
    }
    if let Err(error) = save_state(state_path, &latest) {
        return SyncFailure::Error {
            message: format!("Failed to save state: {error}"),
            retryable: false,
        };
    }
    SyncFailure::Unauthorized
}

fn error_is_retryable(error: &crate::api::ApiError) -> bool {
    match error.status {
        None => true,
        Some(408 | 429) => true,
        Some(status) if status >= 500 => true,
        Some(_) => false,
    }
}

async fn sync_snapshot(state_path: &Path) -> Result<SyncReport, SyncFailure> {
    let snapshot = load_state(state_path);
    if snapshot.token.is_empty() {
        return Err(SyncFailure::NoSession);
    }

    let mut api = ApiClient::new(snapshot.address.clone());
    api.set_token(snapshot.token.clone());

    let update = match api.update().await {
        Ok(update) => update,
        Err(error) if error.is_unauthorized() => {
            return Err(clear_session_for_sync(state_path, &snapshot.token));
        }
        Err(error) => {
            return Err(SyncFailure::Error {
                message: error.message,
                retryable: true,
            });
        }
    };

    let (colors, colors_updated) = match api.get_web_colors().await {
        Ok(colors) => (Some(colors), true),
        Err(error) if error.is_unauthorized() => {
            return Err(clear_session_for_sync(state_path, &snapshot.token));
        }
        Err(_) => (None, false),
    };

    let mut next = load_state(state_path);
    if next.token.is_empty() {
        return Err(SyncFailure::NoSession);
    }
    if next.token != snapshot.token {
        return Err(SyncFailure::SessionChanged);
    }

    let local_alarms = std::mem::take(&mut next.alarms);
    let local_timers = std::mem::take(&mut next.timers);
    let UpdateResponse {
        user,
        alarms: server_alarms,
        devices,
        timers,
    } = update;
    let server_device_ids: Vec<String> = devices.iter().map(|device| device.id.clone()).collect();
    let (local_alarms, removed_devices) =
        reconcile_offline_alarms_for_devices(local_alarms, &server_device_ids);
    if removed_devices.dropped_inserts > 0
        || removed_devices.dropped_edits > 0
        || removed_devices.filtered_alarms > 0
    {
        tracing::info!(
            target: "untamo_reliability",
            event = "sync_conflict",
            outcome = "removed_device_pending_changes_reconciled",
            dropped_inserts = removed_devices.dropped_inserts,
            dropped_edits = removed_devices.dropped_edits,
            filtered_alarms = removed_devices.filtered_alarms,
            "pending offline alarm changes reconciled against removed devices"
        );
    }
    let merged = merge_server_alarms(local_alarms, server_alarms);
    apply_update(
        &mut next,
        UpdateResponse {
            user,
            alarms: Vec::new(),
            devices,
            timers,
        },
        colors,
    );
    next.alarms = merged.alarms;
    let mut pending_timers = Vec::new();
    next.timers = next
        .timers
        .into_iter()
        .map(|server_timer| {
            if let Some(local) = local_timers
                .iter()
                .find(|timer| timer.id == server_timer.id)
                && local.is_countdown()
                && !local.running
                && local.ends_at == 0
                && local.remaining_ms == 0
                && server_timer.running
                && local.updated > server_timer.updated
            {
                pending_timers.push(local.clone());
                local.clone()
            } else {
                server_timer
            }
        })
        .collect();
    next.last_sync_ms = chrono::Local::now().timestamp_millis();
    if let Err(error) = save_state(state_path, &next) {
        return Err(SyncFailure::Error {
            message: format!("Failed to save state: {error}"),
            retryable: false,
        });
    }

    let mut flushed = 0usize;
    let mut pending = 0usize;

    for timer in pending_timers {
        match api.update_timer(&timer).await {
            Ok(updated) => {
                flushed += 1;
                let mut latest = load_state(state_path);
                if latest.token == snapshot.token
                    && let Some(existing) =
                        latest.timers.iter_mut().find(|item| item.id == updated.id)
                    && existing.updated == timer.updated
                {
                    *existing = updated;
                    if let Err(error) = save_state(state_path, &latest) {
                        return Err(SyncFailure::Error {
                            message: format!("Failed to save state: {error}"),
                            retryable: false,
                        });
                    }
                }
            }
            Err(error) if error.is_unauthorized() => {
                return Err(clear_session_for_sync(state_path, &snapshot.token));
            }
            Err(error) if !error_is_retryable(&error) => {
                return Err(SyncFailure::Error {
                    message: error.message,
                    retryable: false,
                });
            }
            Err(_) => pending += 1,
        }
    }

    for offline in merged.offline_edits {
        match api.update_alarm(&offline).await {
            Ok(server_alarm) => {
                flushed += 1;
                let mut latest = load_state(state_path);
                if latest.token == snapshot.token
                    && let Some(existing) = latest
                        .alarms
                        .iter_mut()
                        .find(|alarm| alarm.id == server_alarm.id)
                    && existing.offline
                    && existing.modified == offline.modified
                {
                    *existing = server_alarm;
                    if let Err(error) = save_state(state_path, &latest) {
                        return Err(SyncFailure::Error {
                            message: format!("Failed to save state: {error}"),
                            retryable: false,
                        });
                    }
                }
            }
            Err(error) if error.is_unauthorized() => {
                return Err(clear_session_for_sync(state_path, &snapshot.token));
            }
            Err(error) if !error_is_retryable(&error) => {
                return Err(SyncFailure::Error {
                    message: error.message,
                    retryable: false,
                });
            }
            Err(_) => pending += 1,
        }
    }

    for offline in merged.offline_inserts {
        let mut payload = offline.clone();
        payload.offline = false;
        match api.create_alarm(&payload).await {
            Ok(server_alarm) => {
                flushed += 1;
                let mut latest = load_state(state_path);
                if latest.token == snapshot.token
                    && latest.alarms.iter().any(|alarm| alarm.id == offline.id)
                {
                    latest.alarms.retain(|alarm| alarm.id != offline.id);
                    if let Some(existing) = latest
                        .alarms
                        .iter_mut()
                        .find(|alarm| alarm.id == server_alarm.id)
                    {
                        *existing = server_alarm;
                    } else {
                        latest.alarms.push(server_alarm);
                    }
                    if let Err(error) = save_state(state_path, &latest) {
                        return Err(SyncFailure::Error {
                            message: format!("Failed to save state: {error}"),
                            retryable: false,
                        });
                    }
                }
            }
            Err(error) if error.is_unauthorized() => {
                return Err(clear_session_for_sync(state_path, &snapshot.token));
            }
            Err(error) if !error_is_retryable(&error) => {
                return Err(SyncFailure::Error {
                    message: error.message,
                    retryable: false,
                });
            }
            Err(_) => pending += 1,
        }
    }

    Ok(SyncReport {
        web_colors_updated: colors_updated,
        flushed,
        pending,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SyncStateMetrics {
    pending_offline: usize,
    oldest_pending_age_ms: i64,
    last_sync_age_ms: Option<i64>,
}

fn sync_metrics_for_state(state: &PersistedState, now_ms: i64) -> SyncStateMetrics {
    let mut pending_offline = 0usize;
    let mut oldest_modified: Option<i64> = None;
    for alarm in &state.alarms {
        if alarm.offline {
            pending_offline += 1;
            oldest_modified =
                Some(oldest_modified.map_or(alarm.modified, |oldest| oldest.min(alarm.modified)));
        }
    }
    let oldest_pending_age_ms = oldest_modified
        .map(|modified| now_ms.saturating_sub(modified).max(0))
        .unwrap_or(0);
    let last_sync_age_ms =
        (state.last_sync_ms > 0).then(|| now_ms.saturating_sub(state.last_sync_ms).max(0));
    SyncStateMetrics {
        pending_offline,
        oldest_pending_age_ms,
        last_sync_age_ms,
    }
}

fn sync_metrics(state_path: &Path) -> SyncStateMetrics {
    let state = load_state(state_path);
    sync_metrics_for_state(&state, chrono::Local::now().timestamp_millis())
}

pub async fn sync_from_push(state_path: &Path) -> SyncOutcome {
    let started = Instant::now();
    let attempt_metrics = sync_metrics(state_path);
    tracing::info!(
        target: "untamo_reliability",
        event = "sync_attempt",
        trigger = "push",
        pending_offline = attempt_metrics.pending_offline,
        oldest_pending_age_ms = attempt_metrics.oldest_pending_age_ms,
        last_sync_age_ms = attempt_metrics.last_sync_age_ms.unwrap_or(-1),
        "sync attempt"
    );
    let outcome = match sync_snapshot(state_path).await {
        Ok(report) => SyncOutcome::Updated {
            web_colors_updated: report.web_colors_updated,
        },
        Err(SyncFailure::NoSession | SyncFailure::Unauthorized) => SyncOutcome::Unauthorized,
        Err(SyncFailure::SessionChanged) => SyncOutcome::Error {
            message: "Session changed during sync".to_owned(),
            retryable: true,
        },
        Err(SyncFailure::Error { message, retryable }) => SyncOutcome::Error { message, retryable },
    };
    let duration_ms = started.elapsed().as_millis() as u64;
    let result_metrics = sync_metrics(state_path);
    match &outcome {
        SyncOutcome::Updated { web_colors_updated } => tracing::info!(
            target: "untamo_reliability",
            event = "sync_result",
            trigger = "push",
            outcome = "updated",
            duration_ms,
            web_colors_updated,
            pending_offline = result_metrics.pending_offline,
            oldest_pending_age_ms = result_metrics.oldest_pending_age_ms,
            last_sync_age_ms = result_metrics.last_sync_age_ms.unwrap_or(-1),
            "sync result"
        ),
        SyncOutcome::Unauthorized => tracing::info!(
            target: "untamo_reliability",
            event = "sync_result",
            trigger = "push",
            outcome = "unauthorized",
            duration_ms,
            pending_offline = result_metrics.pending_offline,
            oldest_pending_age_ms = result_metrics.oldest_pending_age_ms,
            last_sync_age_ms = result_metrics.last_sync_age_ms.unwrap_or(-1),
            "sync result"
        ),
        SyncOutcome::Error { retryable, .. } => tracing::info!(
            target: "untamo_reliability",
            event = "sync_result",
            trigger = "push",
            outcome = "error",
            retryable,
            duration_ms,
            pending_offline = result_metrics.pending_offline,
            oldest_pending_age_ms = result_metrics.oldest_pending_age_ms,
            last_sync_age_ms = result_metrics.last_sync_age_ms.unwrap_or(-1),
            "sync result"
        ),
    }
    outcome
}

pub async fn sync_baseline(state_path: &Path) -> BaselineSyncOutcome {
    let started = Instant::now();
    let attempt_metrics = sync_metrics(state_path);
    tracing::info!(
        target: "untamo_reliability",
        event = "sync_attempt",
        trigger = "baseline",
        pending_offline = attempt_metrics.pending_offline,
        oldest_pending_age_ms = attempt_metrics.oldest_pending_age_ms,
        last_sync_age_ms = attempt_metrics.last_sync_age_ms.unwrap_or(-1),
        "sync attempt"
    );
    let outcome = match sync_snapshot(state_path).await {
        Ok(report) => BaselineSyncOutcome::Updated {
            web_colors_updated: report.web_colors_updated,
            flushed: report.flushed,
            pending: report.pending,
        },
        Err(SyncFailure::NoSession) => BaselineSyncOutcome::NoSession,
        Err(SyncFailure::Unauthorized) => BaselineSyncOutcome::Unauthorized,
        Err(SyncFailure::SessionChanged) => BaselineSyncOutcome::Error {
            message: "Session changed during sync".to_owned(),
            retryable: true,
        },
        Err(SyncFailure::Error { message, retryable }) => {
            BaselineSyncOutcome::Error { message, retryable }
        }
    };
    let duration_ms = started.elapsed().as_millis() as u64;
    let result_metrics = sync_metrics(state_path);
    match &outcome {
        BaselineSyncOutcome::Updated {
            web_colors_updated,
            flushed,
            pending,
        } => tracing::info!(
            target: "untamo_reliability",
            event = "sync_result",
            trigger = "baseline",
            outcome = "updated",
            duration_ms,
            web_colors_updated,
            flushed,
            pending,
            pending_offline = result_metrics.pending_offline,
            oldest_pending_age_ms = result_metrics.oldest_pending_age_ms,
            last_sync_age_ms = result_metrics.last_sync_age_ms.unwrap_or(-1),
            "sync result"
        ),
        BaselineSyncOutcome::NoSession => tracing::info!(
            target: "untamo_reliability",
            event = "sync_result",
            trigger = "baseline",
            outcome = "no_session",
            duration_ms,
            pending_offline = result_metrics.pending_offline,
            oldest_pending_age_ms = result_metrics.oldest_pending_age_ms,
            last_sync_age_ms = result_metrics.last_sync_age_ms.unwrap_or(-1),
            "sync result"
        ),
        BaselineSyncOutcome::Unauthorized => tracing::info!(
            target: "untamo_reliability",
            event = "sync_result",
            trigger = "baseline",
            outcome = "unauthorized",
            duration_ms,
            pending_offline = result_metrics.pending_offline,
            oldest_pending_age_ms = result_metrics.oldest_pending_age_ms,
            last_sync_age_ms = result_metrics.last_sync_age_ms.unwrap_or(-1),
            "sync result"
        ),
        BaselineSyncOutcome::Error { retryable, .. } => tracing::info!(
            target: "untamo_reliability",
            event = "sync_result",
            trigger = "baseline",
            outcome = "error",
            retryable,
            duration_ms,
            pending_offline = result_metrics.pending_offline,
            oldest_pending_age_ms = result_metrics.oldest_pending_age_ms,
            last_sync_age_ms = result_metrics.last_sync_age_ms.unwrap_or(-1),
            "sync result"
        ),
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Alarm, Device, DeviceType, Timer, TimerKind, UserInfo};

    fn alarm(id: &str, label: &str) -> Alarm {
        Alarm {
            id: id.to_owned(),
            occurrence: crate::models::AlarmCases::Weekly,
            time: [8, 0],
            weekdays: 0b1111111,
            date: [0, 0, 0],
            label: label.to_owned(),
            devices: vec!["dev-1".to_owned()],
            snooze: vec![0],
            tune: "rooster".to_owned(),
            active: true,
            modified: 0,
            fingerprint: String::new(),
            close_task: false,
            offline: false,
        }
    }

    fn device(id: &str, name: &str) -> Device {
        Device {
            id: id.to_owned(),
            device_name: name.to_owned(),
            device_type: DeviceType::Phone,
        }
    }

    #[test]
    fn apply_update_preserves_valid_device_selection_and_merges_colors() {
        let mut state = PersistedState {
            devices: vec![device("dev-1", "Old")],
            viewable_devices: vec!["dev-1".to_owned()],
            current_device: Some("dev-1".to_owned()),
            ..Default::default()
        };

        let mut colors = UserColors::new();
        colors.insert(
            "Custom".to_owned(),
            crate::models::CardColors {
                inactive: "#111111".to_owned(),
                even: "#222222".to_owned(),
                odd: "#333333".to_owned(),
                background: "#444444".to_owned(),
            },
        );
        apply_update(
            &mut state,
            UpdateResponse {
                user: UserInfo {
                    email: "user@example.com".to_owned(),
                    screen_name: "User".to_owned(),
                    ..Default::default()
                },
                alarms: vec![alarm("alarm-1", "Wake")],
                devices: vec![device("dev-1", "Phone"), device("dev-2", "Tablet")],
                timers: vec![],
            },
            Some(colors),
        );

        assert_eq!(state.user.email, "user@example.com");
        assert_eq!(state.alarms.len(), 1);
        assert_eq!(state.alarms[0].label, "Wake");
        assert_eq!(state.current_device.as_deref(), Some("dev-1"));
        assert_eq!(state.viewable_devices, vec!["dev-1".to_owned()]);
        assert_eq!(state.web_colors["Custom"].background, "#444444");
        assert!(state.web_colors.contains_key("Light"));
    }

    #[test]
    fn apply_update_populates_viewable_devices_on_first_sync_and_clears_missing_current() {
        let mut state = PersistedState {
            current_device: Some("missing".to_owned()),
            ..Default::default()
        };
        apply_update(
            &mut state,
            UpdateResponse {
                user: UserInfo::default(),
                alarms: vec![],
                devices: vec![device("dev-1", "Phone")],
                timers: vec![],
            },
            None,
        );
        assert_eq!(state.current_device, None);
        assert_eq!(state.viewable_devices, vec!["dev-1".to_owned()]);
    }

    #[test]
    fn sync_metrics_report_pending_offline_age_and_last_sync_age() {
        let mut pending_old = alarm("old", "Old");
        pending_old.offline = true;
        pending_old.modified = 500;
        let mut pending_new = alarm("new", "New");
        pending_new.offline = true;
        pending_new.modified = 800;
        let synced = alarm("synced", "Synced");
        let state = PersistedState {
            alarms: vec![pending_old, pending_new, synced],
            last_sync_ms: 1_000,
            ..Default::default()
        };
        assert_eq!(
            sync_metrics_for_state(&state, 2_000),
            SyncStateMetrics {
                pending_offline: 2,
                oldest_pending_age_ms: 1_500,
                last_sync_age_ms: Some(1_000),
            }
        );
        let never_synced = PersistedState::default();
        assert_eq!(
            sync_metrics_for_state(&never_synced, 2_000),
            SyncStateMetrics {
                pending_offline: 0,
                oldest_pending_age_ms: 0,
                last_sync_age_ms: None,
            }
        );
    }

    #[tokio::test]
    async fn sync_logs_redact_tokens_emails_and_alarm_content() {
        let (logs, _guard) = crate::test_support::capture_tracing();
        let path =
            std::env::temp_dir().join(format!("untamo-sync-redaction-{}.json", std::process::id()));
        let secret_token = "secret-session-token";
        let secret_email = "private@example.com";
        let secret_label = "Secret alarm label";
        let secret_device = "Secret phone name";
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut initial = PersistedState {
            token: secret_token.to_owned(),
            ..Default::default()
        };
        initial.user.email = secret_email.to_owned();
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();

        let update_body = serde_json::json!({
            "user": { "email": secret_email, "screenName": "Secret User" },
            "alarms": [alarm("alarm-secret", secret_label)],
            "devices": [device("dev-1", secret_device)]
        })
        .to_string();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/update "));
            write_http_response(&mut socket, "200 OK", &update_body).await;
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/web-colors "));
            write_http_response(&mut socket, "200 OK", "{}").await;
        });

        assert_eq!(
            sync_from_push(&path).await,
            SyncOutcome::Updated {
                web_colors_updated: true,
            }
        );
        server.await.unwrap();
        let combined = logs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .join("\n");
        assert!(combined.contains("sync_attempt"));
        assert!(combined.contains("sync_result"));
        for secret in [secret_token, secret_email, secret_label, secret_device] {
            assert!(
                !combined.contains(secret),
                "reliability logs leaked {secret}: {combined}"
            );
        }
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn expired_session_log_redacts_secrets_and_reports_pending_count() {
        let (logs, _guard) = crate::test_support::capture_tracing();
        let path = std::env::temp_dir().join(format!(
            "untamo-sync-redaction-expired-{}.json",
            std::process::id()
        ));
        let secret_token = "secret-expired-token";
        let secret_email = "secret-expired@example.com";
        let secret_label = "Secret pending label";
        let mut pending = alarm("pending", secret_label);
        pending.offline = true;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut initial = PersistedState {
            token: secret_token.to_owned(),
            alarms: vec![pending],
            ..Default::default()
        };
        initial.user.email = secret_email.to_owned();
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();
        let server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = [0u8; 1024];
            let _ = socket.read(&mut buffer).await;
            socket
                .write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: 23\r\nConnection: close\r\n\r\n{\"message\":\"Unauthorized\"}",
                )
                .await
                .unwrap();
        });

        assert_eq!(sync_from_push(&path).await, SyncOutcome::Unauthorized);
        server.await.unwrap();
        let combined = logs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .join("\n");
        assert!(combined.contains("sync_session_expired"));
        assert!(combined.contains("pending_discarded=1"));
        for secret in [secret_token, secret_email, secret_label] {
            assert!(
                !combined.contains(secret),
                "expiry logs leaked {secret}: {combined}"
            );
        }
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn sync_without_session_is_unauthorized() {
        let path =
            std::env::temp_dir().join(format!("untamo-sync-test-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert_eq!(sync_from_push(&path).await, SyncOutcome::Unauthorized);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn sync_from_push_updates_snapshot_from_server() {
        let path =
            std::env::temp_dir().join(format!("untamo-sync-update-{}.json", std::process::id()));
        let mut initial = PersistedState::default();
        initial.set_address("http://127.0.0.1:9");
        initial.token = "session-token".to_owned();
        save_state(&path, &initial).unwrap();

        let update_body = serde_json::json!({
            "user": {
                "email": "sync@example.com",
                "screenName": "Sync User",
                "firstName": "Sync",
                "lastName": "User",
                "active": true
            },
            "alarms": [alarm("alarm-sync", "Synced alarm")],
            "devices": [device("dev-1", "Phone")]
        })
        .to_string();
        let colors_body = serde_json::json!({
            "Custom": {
                "inactive": "#111111",
                "even": "#222222",
                "odd": "#333333",
                "background": "#444444"
            }
        })
        .to_string();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();

        let server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let responses = [update_body, colors_body];
            for body in responses {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                let mut buffer = [0u8; 1024];
                loop {
                    let read = socket.read(&mut buffer).await.unwrap_or(0);
                    if read == 0 {
                        break;
                    }
                    request.extend_from_slice(&buffer[..read]);
                    if request.windows(4).any(|window| window == b"\r\n\r\n") {
                        break;
                    }
                }
                let request = String::from_utf8_lossy(&request);
                assert!(
                    request
                        .to_ascii_lowercase()
                        .contains("token: session-token")
                );
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(response.as_bytes()).await.unwrap();
            }
        });

        let outcome = sync_from_push(&path).await;
        assert_eq!(
            outcome,
            SyncOutcome::Updated {
                web_colors_updated: true
            }
        );
        server.await.unwrap();
        let state = load_state(&path);
        assert_eq!(state.token, "session-token");
        assert!(state.last_sync_ms > 0);
        assert_eq!(state.user.email, "sync@example.com");
        assert_eq!(state.alarms.len(), 1);
        assert_eq!(state.alarms[0].label, "Synced alarm");
        assert_eq!(state.devices.len(), 1);
        assert_eq!(state.current_device, None);
        assert_eq!(state.web_colors["Custom"].background, "#444444");
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn sync_from_push_clears_session_on_unauthorized() {
        let path =
            std::env::temp_dir().join(format!("untamo-sync-unauth-{}.json", std::process::id()));
        let mut pending = alarm("pending-offline", "Pending offline edit");
        pending.offline = true;
        let mut initial = PersistedState {
            token: "expired-token".to_owned(),
            alarms: vec![pending],
            last_sync_ms: 1234,
            ..Default::default()
        };
        initial.user.email = "expired@example.com".to_owned();
        save_state(&path, &initial).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();
        let server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = [0u8; 1024];
            let _ = socket.read(&mut buffer).await;
            socket
                .write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: 23\r\nConnection: close\r\n\r\n{\"message\":\"Unauthorized\"}",
                )
                .await
                .unwrap();
        });
        assert_eq!(sync_from_push(&path).await, SyncOutcome::Unauthorized);
        server.await.unwrap();
        let state = load_state(&path);
        assert!(state.token.is_empty());
        assert!(state.user.email.is_empty());
        assert_eq!(state.last_sync_ms, 0);
        assert!(
            state.alarms.is_empty(),
            "expired-session sync must explicitly discard pending offline edits"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn unauthorized_sync_after_token_rotation_is_retryable_not_logout() {
        let path = std::env::temp_dir().join(format!(
            "untamo-sync-session-changed-{}.json",
            std::process::id()
        ));
        let mut pending = alarm("pending", "Pending offline edit");
        pending.offline = true;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut initial = PersistedState {
            token: "old-token".to_owned(),
            alarms: vec![pending],
            ..Default::default()
        };
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();
        let server_path = path.clone();
        let server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = [0u8; 1024];
            let _ = socket.read(&mut buffer).await;
            let mut rotated = load_state(&server_path);
            rotated.token = "new-token".to_owned();
            save_state(&server_path, &rotated).unwrap();
            socket
                .write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: 23\r\nConnection: close\r\n\r\n{\"message\":\"Unauthorized\"}",
                )
                .await
                .unwrap();
        });
        assert_eq!(
            sync_from_push(&path).await,
            SyncOutcome::Error {
                message: "Session changed during sync".to_owned(),
                retryable: true,
            }
        );
        server.await.unwrap();
        let state = load_state(&path);
        assert_eq!(state.token, "new-token");
        assert!(
            state
                .alarms
                .iter()
                .any(|item| item.id == "pending" && item.offline)
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn sync_http_error_retryability_classification() {
        assert!(error_is_retryable(&crate::api::ApiError::network(
            "offline"
        )));
        assert!(error_is_retryable(&crate::api::ApiError::status(
            503,
            "unavailable"
        )));
        assert!(error_is_retryable(&crate::api::ApiError::status(
            429,
            "throttled"
        )));
        assert!(!error_is_retryable(&crate::api::ApiError::status(
            400,
            "bad request"
        )));
        assert!(!error_is_retryable(&crate::api::ApiError::status(
            404, "missing"
        )));
    }

    #[test]
    fn alarm_action_snooze_and_stop_mutate_state() {
        let mut state = PersistedState {
            fingerprint: "device-fp".to_owned(),
            alarms: vec![alarm("alarm-1", "Wake"), alarm("alarm-2", "Other")],
            ..Default::default()
        };
        state.alarms[0].snooze = vec![0, 3_500_000];
        let now = 4_000_000_i64;
        let snoozed =
            apply_alarm_action_to_state(&mut state, AlarmActionKind::Snooze, "alarm-1", now)
                .expect("alarm exists");
        assert_eq!(snoozed.snooze, vec![3_500_000, now]);
        assert_eq!(snoozed.modified, now);
        assert_eq!(snoozed.fingerprint, "device-fp");
        assert_eq!(state.alarms[1].snooze, vec![0]);

        let stopped =
            apply_alarm_action_to_state(&mut state, AlarmActionKind::Stop, "alarm-1", now + 1)
                .expect("alarm exists");
        assert_eq!(stopped.snooze, vec![0]);
        assert_eq!(stopped.modified, now + 1);
        assert!(
            apply_alarm_action_to_state(&mut state, AlarmActionKind::Stop, "missing", now)
                .is_none()
        );
    }

    #[tokio::test]
    async fn alarm_action_syncs_server_and_falls_back_offline() {
        let path = std::env::temp_dir().join(format!(
            "untamo-alarm-action-sync-{}.json",
            std::process::id()
        ));
        let mut initial = PersistedState {
            token: "session-token".to_owned(),
            fingerprint: "device-fp".to_owned(),
            alarms: vec![alarm("alarm-1", "Wake")],
            ..Default::default()
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();

        let server = tokio::spawn(async move {
            use tokio::io::AsyncReadExt;
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 4096];
            let mut content_length = 0usize;
            let mut header_end = None;
            loop {
                let read = socket.read(&mut buffer).await.unwrap_or(0);
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..read]);
                if header_end.is_none()
                    && let Some(index) = request.windows(4).position(|window| window == b"\r\n\r\n")
                {
                    header_end = Some(index + 4);
                    let headers = String::from_utf8_lossy(&request[..index]);
                    for line in headers.lines() {
                        if let Some((name, value)) = line.split_once(':')
                            && name.eq_ignore_ascii_case("content-length")
                        {
                            content_length = value.trim().parse().unwrap_or(0);
                        }
                    }
                }
                if let Some(end) = header_end
                    && request.len() >= end + content_length
                {
                    break;
                }
            }
            let end = header_end.unwrap_or(request.len());
            let headers = String::from_utf8_lossy(&request[..end]);
            assert!(headers.starts_with("PUT /api/alarm/alarm-1 "));
            assert!(
                headers
                    .to_ascii_lowercase()
                    .contains("token: session-token")
            );
            let sent: crate::models::Alarm = decode_request_body(&headers[..end], &request[end..]);
            let mut updated = sent;
            updated.offline = false;
            write_cbor_response(&mut socket, "200 OK", &updated).await;
        });

        let outcome =
            apply_alarm_notification_action(&path, AlarmActionKind::Snooze, "alarm-1").await;
        assert_eq!(outcome, AlarmActionOutcome::Updated { offline: false });
        server.await.unwrap();
        let state = load_state(&path);
        assert_eq!(state.alarms[0].snooze.len(), 1);
        assert!(state.alarms[0].snooze[0] > 0);
        assert!(!state.alarms[0].offline);
        assert_eq!(
            apply_alarm_notification_action(&path, AlarmActionKind::Stop, "missing").await,
            AlarmActionOutcome::NotFound
        );

        let mut offline_state = load_state(&path);
        offline_state.set_address("http://127.0.0.1:9");
        save_state(&path, &offline_state).unwrap();
        let offline =
            apply_alarm_notification_action(&path, AlarmActionKind::Stop, "alarm-1").await;
        assert_eq!(offline, AlarmActionOutcome::Updated { offline: true });
        let state = load_state(&path);
        assert_eq!(state.alarms[0].snooze, vec![0]);
        assert!(state.alarms[0].offline);
        let _ = std::fs::remove_file(&path);
    }

    fn timer_reminder(id: &str, ends_at: i64, devices: Vec<&str>) -> Timer {
        Timer {
            id: id.to_owned(),
            title: format!("Timer {id}"),
            kind: TimerKind::Countdown,
            duration_ms: 10_000,
            remaining_ms: 5_000,
            running: true,
            ends_at,
            devices: devices.into_iter().map(str::to_owned).collect(),
            ..Timer::default()
        }
    }

    #[test]
    fn local_due_reminders_complete_and_report() {
        let path = std::env::temp_dir().join(format!(
            "untamo-local-due-reminders-{}.json",
            std::process::id()
        ));
        let now = chrono::Local::now().timestamp_millis();
        let state = PersistedState {
            token: "session-token".to_owned(),
            current_device: Some("dev-1".to_owned()),
            timers: vec![
                timer_reminder("due", now - 1_000, vec!["dev-1"]),
                timer_reminder("future", now + 60_000, vec!["dev-1"]),
                timer_reminder("foreign", now - 1_000, vec!["dev-2"]),
            ],
            ..Default::default()
        };
        save_state(&path, &state).unwrap();
        let reminders = complete_due_timer_reminders_local(&path, now);
        assert_eq!(reminders.len(), 1);
        assert_eq!(reminders[0].id, "due");
        assert_eq!(reminders[0].title, "Timer due");
        let saved = load_state(&path);
        let due = saved.timers.iter().find(|timer| timer.id == "due").unwrap();
        assert!(!due.running);
        assert_eq!(due.ends_at, 0);
        assert!(complete_due_timer_reminders_local(&path, now).is_empty());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn timer_reminder_completion_validates_and_mutates_state() {
        let now = 5_000_000_i64;
        let mut state = PersistedState {
            current_device: Some("dev-1".to_owned()),
            timers: vec![
                timer_reminder("due", now - 1000, vec!["dev-1"]),
                timer_reminder("future", now + 10_000, vec!["dev-1"]),
                timer_reminder("foreign", now - 1000, vec!["dev-2"]),
            ],
            ..Default::default()
        };
        assert_eq!(
            apply_timer_reminder_completion_to_state(&mut state, "missing", now),
            Err(TimerReminderOutcome::NotFound)
        );
        assert_eq!(
            apply_timer_reminder_completion_to_state(&mut state, "future", now),
            Err(TimerReminderOutcome::NotDue)
        );
        assert_eq!(
            apply_timer_reminder_completion_to_state(&mut state, "foreign", now),
            Err(TimerReminderOutcome::NotDue)
        );
        let completed = apply_timer_reminder_completion_to_state(&mut state, "due", now)
            .expect("due timer completes");
        assert!(!completed.running);
        assert_eq!(completed.remaining_ms, 0);
        assert_eq!(completed.ends_at, 0);
        assert_eq!(completed.updated, now);
        assert_eq!(
            apply_timer_reminder_completion_to_state(&mut state, "due", now),
            Err(TimerReminderOutcome::NotDue)
        );
    }

    #[tokio::test]
    async fn timer_reminder_syncs_server_and_falls_back_offline() {
        let path = std::env::temp_dir().join(format!(
            "untamo-timer-reminder-sync-{}.json",
            std::process::id()
        ));
        let now = chrono::Local::now().timestamp_millis();
        let mut initial = PersistedState {
            token: "session-token".to_owned(),
            current_device: Some("dev-1".to_owned()),
            timers: vec![timer_reminder("timer-1", now - 1000, vec!["dev-1"])],
            ..Default::default()
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, body) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("PUT /api/timer/timer-1 "));
            assert!(
                headers
                    .to_ascii_lowercase()
                    .contains("token: session-token")
            );
            let sent: Timer = decode_request_body(&headers, &body);
            assert!(!sent.running);
            assert_eq!(sent.ends_at, 0);
            write_cbor_response(&mut socket, "200 OK", &sent).await;
        });

        assert_eq!(
            complete_timer_reminder(&path, "timer-1").await,
            TimerReminderOutcome::Completed { offline: false }
        );
        server.await.unwrap();
        let state = load_state(&path);
        assert!(!state.timers[0].running);
        assert_eq!(state.timers[0].ends_at, 0);
        assert_eq!(
            complete_timer_reminder(&path, "missing").await,
            TimerReminderOutcome::NotFound
        );
        assert_eq!(
            complete_timer_reminder(&path, "timer-1").await,
            TimerReminderOutcome::NotDue
        );

        let mut offline_state = load_state(&path);
        offline_state.set_address("http://127.0.0.1:9");
        offline_state.timers[0] = timer_reminder("timer-1", now - 1000, vec!["dev-1"]);
        save_state(&path, &offline_state).unwrap();
        assert_eq!(
            complete_timer_reminder(&path, "timer-1").await,
            TimerReminderOutcome::Completed { offline: true }
        );
        let state = load_state(&path);
        assert!(!state.timers[0].running);
        let _ = std::fs::remove_file(&path);
    }

    async fn read_http_request(socket: &mut tokio::net::TcpStream) -> (String, Vec<u8>) {
        use tokio::io::AsyncReadExt;
        let mut request = Vec::new();
        let mut buffer = [0u8; 4096];
        let mut header_end = None;
        let mut content_length = 0usize;
        loop {
            let read = socket.read(&mut buffer).await.unwrap_or(0);
            if read == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..read]);
            if header_end.is_none()
                && let Some(index) = request.windows(4).position(|window| window == b"\r\n\r\n")
            {
                header_end = Some(index + 4);
                let headers = String::from_utf8_lossy(&request[..index]);
                for line in headers.lines() {
                    if let Some((name, value)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        content_length = value.trim().parse().unwrap_or(0);
                    }
                }
            }
            if let Some(end) = header_end
                && request.len() >= end + content_length
            {
                break;
            }
        }
        let end = header_end.unwrap_or(request.len());
        let headers = String::from_utf8_lossy(&request[..end]).into_owned();
        let body = request[end..].to_vec();
        (headers, body)
    }

    fn decode_request_body<T: serde::de::DeserializeOwned>(headers: &str, body: &[u8]) -> T {
        let brotli = headers.lines().any(|line| {
            line.split_once(':').is_some_and(|(name, value)| {
                name.trim().eq_ignore_ascii_case("content-encoding")
                    && value.trim().eq_ignore_ascii_case("br")
            })
        });
        let decoded;
        let body = if brotli {
            decoded = crate::api::wire::decompress_brotli(body).expect("valid Brotli request body");
            decoded.as_slice()
        } else {
            body
        };
        let cbor = headers.lines().any(|line| {
            line.split_once(':').is_some_and(|(name, value)| {
                name.trim().eq_ignore_ascii_case("content-type")
                    && value.to_ascii_lowercase().contains("application/cbor")
            })
        });
        if cbor {
            ciborium::from_reader(body).expect("valid CBOR request body")
        } else {
            serde_json::from_slice(body).expect("valid JSON request body")
        }
    }

    async fn write_http_response(socket: &mut tokio::net::TcpStream, status: &str, body: &str) {
        use tokio::io::AsyncWriteExt;
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = socket.write_all(response.as_bytes()).await;
    }

    async fn write_cbor_response<T: serde::Serialize>(
        socket: &mut tokio::net::TcpStream,
        status: &str,
        value: &T,
    ) {
        use tokio::io::AsyncWriteExt;
        let mut body = Vec::new();
        ciborium::into_writer(value, &mut body).expect("encode CBOR response");
        let mut response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/cbor\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        response.extend(body);
        let _ = socket.write_all(&response).await;
    }

    #[tokio::test]
    async fn baseline_sync_without_session_returns_no_session() {
        let path = std::env::temp_dir().join(format!(
            "untamo-baseline-no-session-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        assert_eq!(sync_baseline(&path).await, BaselineSyncOutcome::NoSession);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn baseline_sync_preserves_and_flushes_offline_alarms() {
        let path =
            std::env::temp_dir().join(format!("untamo-baseline-flush-{}.json", std::process::id()));
        let mut local_edit = alarm("alarm-a", "Local edit");
        local_edit.modified = 200;
        local_edit.offline = true;
        let mut local_new = alarm("newOFFLINE", "Offline new");
        local_new.modified = 300;
        local_new.offline = true;
        let server_a = alarm("alarm-a", "Server old");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let initial = PersistedState {
            token: "session-token".to_owned(),
            fingerprint: "device-fp".to_owned(),
            alarms: vec![local_edit.clone(), local_new.clone()],
            ..Default::default()
        };
        let mut initial = initial;
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();

        let update_body = serde_json::json!({
            "user": { "email": "sync@example.com", "screenName": "Sync User" },
            "alarms": [server_a],
            "devices": [device("dev-1", "Phone")]
        })
        .to_string();
        let colors_body = serde_json::json!({
            "Custom": {
                "inactive": "#111111",
                "even": "#222222",
                "odd": "#333333",
                "background": "#444444"
            }
        })
        .to_string();
        let server = tokio::spawn(async move {
            // GET /api/update
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/update "));
            assert!(
                headers
                    .to_ascii_lowercase()
                    .contains("token: session-token")
            );
            write_http_response(&mut socket, "200 OK", &update_body).await;
            // GET /api/web-colors
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/web-colors "));
            write_http_response(&mut socket, "200 OK", &colors_body).await;
            // PUT offline edit
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, body) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("PUT /api/alarm/alarm-a "));
            let mut updated: crate::models::Alarm = decode_request_body(&headers, &body);
            assert_eq!(updated.label, "Local edit");
            updated.offline = false;
            write_cbor_response(&mut socket, "200 OK", &updated).await;
            // POST offline insert
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, body) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("POST /api/alarm "));
            let mut created: crate::models::Alarm = decode_request_body(&headers, &body);
            assert_eq!(created.id, "newOFFLINE");
            assert!(!created.offline);
            created.id = "server-new".to_owned();
            write_cbor_response(&mut socket, "201 Created", &created).await;
        });

        let outcome = sync_baseline(&path).await;
        assert_eq!(
            outcome,
            BaselineSyncOutcome::Updated {
                web_colors_updated: true,
                flushed: 2,
                pending: 0,
            }
        );
        server.await.unwrap();
        let state = load_state(&path);
        let a = state
            .alarms
            .iter()
            .find(|alarm| alarm.id == "alarm-a")
            .unwrap();
        assert!(!a.offline);
        assert_eq!(a.label, "Local edit");
        assert!(!state.alarms.iter().any(|alarm| alarm.id == "newOFFLINE"));
        let created = state
            .alarms
            .iter()
            .find(|alarm| alarm.id == "server-new")
            .unwrap();
        assert_eq!(created.label, "Offline new");
        assert!(!created.offline);
        assert_eq!(state.web_colors["Custom"].background, "#444444");
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn baseline_sync_reconciles_removed_device_pending_changes() {
        let path = std::env::temp_dir().join(format!(
            "untamo-baseline-removed-device-{}.json",
            std::process::id()
        ));
        let mut shared_edit = alarm("alarm-shared", "Edited shared");
        shared_edit.modified = 200;
        shared_edit.offline = true;
        shared_edit.devices = vec!["dev-1".to_owned(), "dev-2".to_owned()];
        let mut removed_only_edit = alarm("alarm-removed", "Edited removed");
        removed_only_edit.modified = 200;
        removed_only_edit.offline = true;
        removed_only_edit.devices = vec!["dev-1".to_owned()];
        let mut dropped_insert = alarm("goneOFFLINE", "Dropped insert");
        dropped_insert.modified = 300;
        dropped_insert.offline = true;
        dropped_insert.devices = vec!["dev-1".to_owned()];
        let mut kept_insert = alarm("keepOFFLINE", "Kept insert");
        kept_insert.modified = 300;
        kept_insert.offline = true;
        kept_insert.devices = vec!["dev-1".to_owned(), "dev-2".to_owned()];

        let mut server_shared = alarm("alarm-shared", "Server shared");
        server_shared.modified = 100;
        server_shared.devices = vec!["dev-1".to_owned(), "dev-2".to_owned()];
        let mut server_removed = alarm("alarm-removed", "Server removed");
        server_removed.modified = 100;
        server_removed.devices = vec!["dev-1".to_owned()];

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut initial = PersistedState {
            token: "session-token".to_owned(),
            fingerprint: "device-fp".to_owned(),
            alarms: vec![shared_edit, removed_only_edit, dropped_insert, kept_insert],
            devices: vec![
                device("dev-1", "Removed Phone"),
                device("dev-2", "Kept Phone"),
            ],
            viewable_devices: vec!["dev-1".to_owned(), "dev-2".to_owned()],
            current_device: Some("dev-1".to_owned()),
            ..Default::default()
        };
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();

        let update_body = serde_json::json!({
            "user": { "email": "sync@example.com", "screenName": "Sync User" },
            "alarms": [server_shared, server_removed],
            "devices": [device("dev-2", "Kept Phone")]
        })
        .to_string();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/update "));
            write_http_response(&mut socket, "200 OK", &update_body).await;

            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/web-colors "));
            write_http_response(&mut socket, "200 OK", "{}").await;

            // The removed device is stripped from the shared edit before flush.
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, body) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("PUT /api/alarm/alarm-shared "));
            let mut updated: crate::models::Alarm = decode_request_body(&headers, &body);
            assert_eq!(updated.label, "Edited shared");
            assert_eq!(updated.devices, vec!["dev-2".to_owned()]);
            updated.offline = false;
            updated.modified = 500;
            write_cbor_response(&mut socket, "200 OK", &updated).await;

            // The removed-device-only edit and insert are not sent; only the
            // shared insert is flushed with surviving devices.
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, body) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("POST /api/alarm "));
            let mut created: crate::models::Alarm = decode_request_body(&headers, &body);
            assert_eq!(created.id, "keepOFFLINE");
            assert_eq!(created.devices, vec!["dev-2".to_owned()]);
            assert!(!created.offline);
            created.id = "server-kept".to_owned();
            created.modified = 600;
            write_cbor_response(&mut socket, "201 Created", &created).await;
        });

        let outcome = sync_baseline(&path).await;
        assert_eq!(
            outcome,
            BaselineSyncOutcome::Updated {
                web_colors_updated: true,
                flushed: 2,
                pending: 0,
            }
        );
        server.await.unwrap();
        let state = load_state(&path);
        assert_eq!(state.current_device, None);
        assert_eq!(state.devices.len(), 1);
        assert_eq!(state.devices[0].id, "dev-2");
        let shared = state
            .alarms
            .iter()
            .find(|item| item.id == "alarm-shared")
            .unwrap();
        assert_eq!(shared.label, "Edited shared");
        assert_eq!(shared.devices, vec!["dev-2".to_owned()]);
        assert!(!shared.offline);
        let removed = state
            .alarms
            .iter()
            .find(|item| item.id == "alarm-removed")
            .unwrap();
        assert_eq!(removed.label, "Server removed");
        assert!(!removed.offline);
        assert!(state.alarms.iter().any(|item| item.id == "server-kept"));
        assert!(!state.alarms.iter().any(|item| item.id == "goneOFFLINE"));
        assert!(!state.alarms.iter().any(|item| item.id == "keepOFFLINE"));
        assert!(
            !state
                .alarms
                .iter()
                .any(|item| item.id == "alarm-removed" && item.offline)
        );
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn baseline_sync_converges_after_long_offline_period() {
        let path = std::env::temp_dir().join(format!(
            "untamo-baseline-long-offline-{}.json",
            std::process::id()
        ));
        let mut older_edit = alarm("alarm-older", "Old offline edit");
        older_edit.modified = 100;
        older_edit.offline = true;
        let mut deleted_edit = alarm("alarm-deleted", "Edit of deleted");
        deleted_edit.modified = 900;
        deleted_edit.offline = true;
        let mut pending_insert = alarm("longOFFLINE", "Long offline new");
        pending_insert.modified = 950;
        pending_insert.offline = true;

        let mut server_older = alarm("alarm-older", "Newer server");
        server_older.modified = 500;
        let mut server_new = alarm("alarm-new", "New server alarm");
        server_new.modified = 600;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut initial = PersistedState {
            token: "session-token".to_owned(),
            fingerprint: "device-fp".to_owned(),
            alarms: vec![older_edit, deleted_edit, pending_insert],
            devices: vec![device("dev-1", "Old Phone Name")],
            viewable_devices: vec!["dev-1".to_owned()],
            current_device: Some("dev-1".to_owned()),
            ..Default::default()
        };
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();

        let update_body = serde_json::json!({
            "user": { "email": "long@example.com", "screenName": "Long Offline" },
            "alarms": [server_older, server_new],
            "devices": [device("dev-1", "Renamed Phone")]
        })
        .to_string();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/update "));
            write_http_response(&mut socket, "200 OK", &update_body).await;

            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/web-colors "));
            write_http_response(&mut socket, "200 OK", "{}").await;

            // Older/deleted pending edits are not sent; the pending insert is.
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, body) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("POST /api/alarm "));
            let mut created: crate::models::Alarm = decode_request_body(&headers, &body);
            assert_eq!(created.id, "longOFFLINE");
            assert_eq!(created.label, "Long offline new");
            created.id = "server-long".to_owned();
            created.modified = 1000;
            write_cbor_response(&mut socket, "201 Created", &created).await;
        });

        let outcome = sync_baseline(&path).await;
        assert_eq!(
            outcome,
            BaselineSyncOutcome::Updated {
                web_colors_updated: true,
                flushed: 1,
                pending: 0,
            }
        );
        server.await.unwrap();
        let state = load_state(&path);
        assert_eq!(state.current_device.as_deref(), Some("dev-1"));
        assert_eq!(state.devices[0].device_name, "Renamed Phone");
        let older = state
            .alarms
            .iter()
            .find(|item| item.id == "alarm-older")
            .unwrap();
        assert_eq!(older.label, "Newer server");
        assert!(!older.offline);
        assert!(state.alarms.iter().any(|item| item.id == "alarm-new"));
        assert!(state.alarms.iter().any(|item| item.id == "server-long"));
        assert!(!state.alarms.iter().any(|item| item.id == "alarm-deleted"));
        assert!(!state.alarms.iter().any(|item| item.id == "longOFFLINE"));
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn baseline_sync_retries_after_connection_drop_during_update() {
        let path = std::env::temp_dir().join(format!(
            "untamo-baseline-server-restart-{}.json",
            std::process::id()
        ));
        let mut pending = alarm("retryOFFLINE", "Pending before restart");
        pending.offline = true;
        pending.modified = 100;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut initial = PersistedState {
            token: "session-token".to_owned(),
            fingerprint: "device-fp".to_owned(),
            alarms: vec![pending],
            ..Default::default()
        };
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();

        let update_body = serde_json::json!({
            "user": { "email": "restart@example.com", "screenName": "Restart User" },
            "alarms": [],
            "devices": [device("dev-1", "Phone")]
        })
        .to_string();
        let server = tokio::spawn(async move {
            // First attempt: the server drops the connection mid-sync.
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/update "));
            drop(socket);

            // Retry after restart: fetch snapshot and flush the preserved insert.
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/update "));
            write_http_response(&mut socket, "200 OK", &update_body).await;

            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/web-colors "));
            write_http_response(&mut socket, "200 OK", "{}").await;

            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, body) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("POST /api/alarm "));
            let mut created: crate::models::Alarm = decode_request_body(&headers, &body);
            assert_eq!(created.id, "retryOFFLINE");
            created.id = "server-after-restart".to_owned();
            created.offline = false;
            created.modified = 700;
            write_cbor_response(&mut socket, "201 Created", &created).await;
        });

        let first = sync_baseline(&path).await;
        assert!(matches!(
            first,
            BaselineSyncOutcome::Error {
                retryable: true,
                ..
            }
        ));
        let after_failure = load_state(&path);
        assert!(after_failure.token == "session-token");
        assert!(
            after_failure
                .alarms
                .iter()
                .any(|item| item.id == "retryOFFLINE" && item.offline)
        );

        let second = sync_baseline(&path).await;
        assert_eq!(
            second,
            BaselineSyncOutcome::Updated {
                web_colors_updated: true,
                flushed: 1,
                pending: 0,
            }
        );
        server.await.unwrap();
        let state = load_state(&path);
        assert_eq!(state.alarms.len(), 1);
        assert_eq!(state.alarms[0].id, "server-after-restart");
        assert!(!state.alarms[0].offline);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn baseline_sync_recovers_offline_create_after_lost_response() {
        let path = std::env::temp_dir().join(format!(
            "untamo-baseline-lost-response-{}.json",
            std::process::id()
        ));
        let mut local_new = alarm("newOFFLINE", "Offline new");
        local_new.modified = 300;
        local_new.offline = true;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut initial = PersistedState {
            token: "session-token".to_owned(),
            fingerprint: "device-fp".to_owned(),
            alarms: vec![local_new],
            ..Default::default()
        };
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();

        let update_empty = serde_json::json!({
            "user": { "email": "sync@example.com", "screenName": "Sync User" },
            "alarms": [],
            "devices": [device("dev-1", "Phone")]
        })
        .to_string();
        let mut created = alarm("server-created", "Offline new");
        created.modified = 500;
        let update_created = serde_json::json!({
            "user": { "email": "sync@example.com", "screenName": "Sync User" },
            "alarms": [created],
            "devices": [device("dev-1", "Phone")]
        })
        .to_string();
        let server = tokio::spawn(async move {
            // First sync: update, colors, POST whose 201 response is lost.
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/update "));
            write_http_response(&mut socket, "200 OK", &update_empty).await;
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/web-colors "));
            write_http_response(&mut socket, "200 OK", "{}").await;
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, body) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("POST /api/alarm "));
            let sent: crate::models::Alarm = decode_request_body(&headers, &body);
            assert_eq!(sent.id, "newOFFLINE");
            // Simulate server commit followed by a dropped response.
            drop(socket);

            // Second sync: the server already has the alarm and the retry
            // reuses the same client idempotency key.
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/update "));
            write_http_response(&mut socket, "200 OK", &update_created).await;
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/web-colors "));
            write_http_response(&mut socket, "200 OK", "{}").await;
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, body) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("POST /api/alarm "));
            let sent: crate::models::Alarm = decode_request_body(&headers, &body);
            assert_eq!(sent.id, "newOFFLINE");
            write_cbor_response(&mut socket, "200 OK", &created).await;
        });

        let first = sync_baseline(&path).await;
        assert_eq!(
            first,
            BaselineSyncOutcome::Updated {
                web_colors_updated: true,
                flushed: 0,
                pending: 1,
            }
        );
        let after_first = load_state(&path);
        assert!(
            after_first
                .alarms
                .iter()
                .any(|item| item.id == "newOFFLINE")
        );
        assert_eq!(after_first.alarms.len(), 1);

        let second = sync_baseline(&path).await;
        assert_eq!(
            second,
            BaselineSyncOutcome::Updated {
                web_colors_updated: true,
                flushed: 1,
                pending: 0,
            }
        );
        server.await.unwrap();
        let state = load_state(&path);
        assert_eq!(state.alarms.len(), 1);
        assert_eq!(state.alarms[0].id, "server-created");
        assert!(!state.alarms[0].offline);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn baseline_sync_keeps_pending_offline_alarms_on_flush_failure() {
        let path = std::env::temp_dir().join(format!(
            "untamo-baseline-pending-{}.json",
            std::process::id()
        ));
        let mut local_edit = alarm("alarm-a", "Local edit");
        local_edit.modified = 200;
        local_edit.offline = true;
        let mut local_new = alarm("newOFFLINE", "Offline new");
        local_new.modified = 300;
        local_new.offline = true;
        let server_a = alarm("alarm-a", "Server old");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut initial = PersistedState {
            token: "session-token".to_owned(),
            alarms: vec![local_edit, local_new],
            ..Default::default()
        };
        initial.set_address(format!("http://{address}"));
        save_state(&path, &initial).unwrap();

        let update_body = serde_json::json!({
            "user": { "email": "sync@example.com", "screenName": "Sync User" },
            "alarms": [server_a],
            "devices": [device("dev-1", "Phone")]
        })
        .to_string();
        let colors_body = "{}".to_owned();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/update "));
            write_http_response(&mut socket, "200 OK", &update_body).await;
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("GET /api/web-colors "));
            write_http_response(&mut socket, "200 OK", &colors_body).await;
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("PUT /api/alarm/alarm-a "));
            write_http_response(&mut socket, "500 Internal Server Error", "{}").await;
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut socket).await;
            assert!(headers.starts_with("POST /api/alarm "));
            write_http_response(&mut socket, "500 Internal Server Error", "{}").await;
        });

        let outcome = sync_baseline(&path).await;
        assert_eq!(
            outcome,
            BaselineSyncOutcome::Updated {
                web_colors_updated: true,
                flushed: 0,
                pending: 2,
            }
        );
        server.await.unwrap();
        let state = load_state(&path);
        let a = state
            .alarms
            .iter()
            .find(|alarm| alarm.id == "alarm-a")
            .unwrap();
        assert!(a.offline);
        assert_eq!(a.label, "Local edit");
        assert!(state.alarms.iter().any(|alarm| alarm.id == "newOFFLINE"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn outcome_json_matches_bridge_protocol() {
        let updated = SyncOutcome::Updated {
            web_colors_updated: true,
        };
        let value: serde_json::Value = serde_json::from_str(&updated.to_json()).unwrap();
        assert_eq!(value["status"], "updated");
        assert_eq!(value["webColorsUpdated"], true);
        let unauthorized: serde_json::Value =
            serde_json::from_str(&SyncOutcome::Unauthorized.to_json()).unwrap();
        assert_eq!(unauthorized["status"], "unauthorized");
    }
}
