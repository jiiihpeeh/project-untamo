use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use chrono::{DateTime, Local};
use untamo_core::domain::alarm_time::{
    ALARM_CATCH_UP_MS, next_alarm_due_ms, next_alarm_timestamp_at,
};
use untamo_core::domain::reminder::{due_timer_reminder_at, next_timer_reminder_at};
use untamo_core::{BaselineSyncOutcome, PersistedState, load_state};

const SYNC_INTERVAL_MS: i64 = 5 * 60 * 1000;
const SYNC_RETRY_MS: i64 = 30 * 1000;
const MAX_TICK_MS: u64 = 1000;
const LOG_ROTATE_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ScheduledAlarm {
    alarm: untamo_core::models::Alarm,
    due_ms: i64,
}

fn lock_path(state_path: &Path, name: &str) -> PathBuf {
    state_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join(name)
}

fn gui_lock_path(state_path: &Path) -> PathBuf {
    lock_path(state_path, ".untamo-gui.lock")
}

fn scheduler_lock_path(state_path: &Path) -> PathBuf {
    lock_path(state_path, ".untamo-scheduler.lock")
}

fn try_acquire_lock(path: &Path) -> io::Result<Option<File>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(error)) => Err(error),
    }
}

/// Hold this lock for the lifetime of the foreground GUI so a detached
/// scheduler can detect that the app is running again and exit.
pub(crate) fn acquire_gui_lock(state_path: &Path) -> Option<File> {
    match try_acquire_lock(&gui_lock_path(state_path)) {
        Ok(lock) => lock,
        Err(error) => {
            tracing::debug!("could not acquire desktop GUI lock: {error}");
            None
        }
    }
}

fn gui_running(state_path: &Path) -> bool {
    match try_acquire_lock(&gui_lock_path(state_path)) {
        Ok(Some(lock)) => {
            drop(lock);
            false
        }
        Ok(None) => true,
        Err(error) => {
            tracing::debug!("could not check desktop GUI lock: {error}");
            false
        }
    }
}

fn next_scheduled_alarm(state: &PersistedState, now: DateTime<Local>) -> Option<ScheduledAlarm> {
    let current_device = state.current_device.as_deref()?;
    let mut earliest: Option<ScheduledAlarm> = None;
    for alarm in &state.alarms {
        if !alarm.active || !alarm.devices.iter().any(|device| device == current_device) {
            continue;
        }
        let Some(due_ms) = next_alarm_due_ms(alarm, now, ALARM_CATCH_UP_MS)
            .or_else(|| next_alarm_timestamp_at(alarm, now))
        else {
            continue;
        };
        if earliest
            .as_ref()
            .is_none_or(|current| due_ms < current.due_ms)
        {
            earliest = Some(ScheduledAlarm {
                alarm: alarm.clone(),
                due_ms,
            });
        }
    }
    earliest
}

fn scheduled_alarm_is_current(
    scheduled: &ScheduledAlarm,
    state: &PersistedState,
    current_device: Option<&str>,
) -> bool {
    let Some(current_device) = current_device else {
        return false;
    };
    state.alarms.iter().any(|alarm| {
        alarm == &scheduled.alarm
            && alarm.active
            && alarm.devices.iter().any(|device| device == current_device)
    })
}

fn rotated_log_path(log_path: &Path) -> PathBuf {
    let mut name = log_path.as_os_str().to_os_string();
    name.push(".1");
    PathBuf::from(name)
}

fn rotate_log_if_needed(log_path: &Path, max_bytes: u64) -> io::Result<()> {
    let metadata = match fs::metadata(log_path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if metadata.len() < max_bytes {
        return Ok(());
    }
    let rotated = rotated_log_path(log_path);
    let _ = fs::remove_file(&rotated);
    fs::rename(log_path, rotated)
}

/// Copy-and-truncate rotation for a log file that may already be held open by
/// an append-mode stderr handle. Truncating in place keeps that handle valid
/// while preserving the previous contents in `.1`.
fn rotate_log_in_place_if_needed(log_path: &Path, max_bytes: u64) -> io::Result<()> {
    let metadata = match fs::metadata(log_path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if metadata.len() < max_bytes {
        return Ok(());
    }
    let rotated = rotated_log_path(log_path);
    if let Ok(mut source) = File::open(log_path)
        && let Ok(mut destination) = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&rotated)
    {
        let _ = io::copy(&mut source, &mut destination);
    }
    OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(log_path)?;
    Ok(())
}

/// Start a lightweight background watcher when this process's logs are
/// redirected to a detached log file.
pub(crate) fn spawn_log_rotation_watcher() {
    let Ok(path) = std::env::var("UNTAMO_LOG_PATH") else {
        return;
    };
    let path = PathBuf::from(path);
    let _ = std::thread::Builder::new()
        .name("untamo-log-rotate".to_owned())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(30));
                let _ = rotate_log_in_place_if_needed(&path, LOG_ROTATE_BYTES);
            }
        });
}

#[allow(unsafe_code)]
fn configure_detached(command: &mut Command, state_path: &Path, log_name: &str) {
    command.env("UNTAMO_EGUI_STATE", state_path);
    command.stdin(Stdio::null()).stdout(Stdio::null());
    let log_path = lock_path(state_path, log_name);
    if let Some(parent) = log_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = rotate_log_if_needed(&log_path, LOG_ROTATE_BYTES);
    command.env("UNTAMO_LOG_PATH", &log_path);
    let stderr = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map(Stdio::from)
        .unwrap_or_else(|_| Stdio::null());
    command.stderr(stderr);
    #[cfg(all(unix, not(target_os = "android")))]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: setsid is async-signal-safe and only called in the child
        // between fork and exec.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
}

fn spawn_foreground(state_path: &Path, ring_alarm: Option<&str>) -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("failed to resolve current executable: {error}"))?;
    let mut command = Command::new(exe);
    if let Some(alarm_id) = ring_alarm {
        command.arg("--ring").arg(alarm_id);
    }
    configure_detached(&mut command, state_path, "app.log");
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("failed to launch foreground app: {error}"))
}

/// Start the detached headless scheduler after the foreground app quits.
/// It shares the persisted snapshot, performs periodic syncs, and launches the
/// foreground app when an alarm or countdown timer is due.
pub(crate) fn spawn_after_quit(state_path: &Path) {
    let state = load_state(state_path);
    if state.token.is_empty() && !state.guest {
        return;
    }
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(error) => {
            tracing::warn!("could not resolve executable for background scheduler: {error}");
            return;
        }
    };
    let mut command = Command::new(exe);
    command.arg("--scheduler");
    configure_detached(&mut command, state_path, "scheduler.log");
    if let Err(error) = command.spawn() {
        tracing::error!(
            target: "untamo_reliability",
            event = "alarm_scheduling_failure",
            platform = "linux-desktop",
            stage = "background_scheduler_spawn",
            %error,
            "failed to start background scheduler"
        );
    }
}

async fn scheduler_loop(state_path: PathBuf) -> Result<(), String> {
    let mut last_tick_ms = 0i64;
    let mut last_utc_offset = None;
    let mut scheduled_alarm: Option<ScheduledAlarm> = None;
    let mut next_sync_ms = 0i64;
    let mut sync_task: Option<tokio::task::JoinHandle<BaselineSyncOutcome>> = None;

    loop {
        if gui_running(&state_path) {
            tracing::info!("foreground app detected; background scheduler exiting");
            return Ok(());
        }
        if sync_task.as_ref().is_some_and(|task| task.is_finished()) {
            let task = sync_task.take().expect("sync task exists");
            let now = Local::now().timestamp_millis();
            match task.await {
                Ok(BaselineSyncOutcome::Updated { .. }) => {
                    tracing::info!("background sync updated persisted state");
                    next_sync_ms = now + SYNC_INTERVAL_MS;
                }
                Ok(outcome) => {
                    tracing::debug!("background sync did not update state: {outcome:?}");
                    next_sync_ms = now + SYNC_RETRY_MS;
                }
                Err(error) => {
                    tracing::warn!("background sync task failed: {error}");
                    next_sync_ms = now + SYNC_RETRY_MS;
                }
            }
        }

        let state = load_state(&state_path);
        let now_dt = Local::now();
        let now = now_dt.timestamp_millis();
        if state.token.is_empty() && !state.guest {
            tracing::info!("no persisted session; background scheduler exiting");
            return Ok(());
        }

        let utc_offset = now_dt.offset().local_minus_utc();
        let jumped_backward = last_tick_ms > 0 && now + 6000 < last_tick_ms;
        let offset_changed = last_utc_offset.is_some_and(|previous| previous != utc_offset);
        last_tick_ms = now;
        last_utc_offset = Some(utc_offset);
        if jumped_backward || offset_changed {
            scheduled_alarm = None;
            tracing::info!(
                target: "untamo_reliability",
                event = "alarm_rescheduled",
                platform = "linux-desktop",
                reason = if jumped_backward { "clock_change" } else { "timezone_change" },
                "alarm rescheduled"
            );
        }

        let current_device = state.current_device.clone();
        let mut due_alarm_id = None;
        let mut due_lateness_ms = 0i64;
        if let Some(scheduled) = scheduled_alarm.clone() {
            if !scheduled_alarm_is_current(&scheduled, &state, current_device.as_deref()) {
                scheduled_alarm = None;
            } else if now >= scheduled.due_ms {
                scheduled_alarm = None;
                due_lateness_ms = now.saturating_sub(scheduled.due_ms);
                due_alarm_id = Some(scheduled.alarm.id.clone());
            }
        }
        if due_alarm_id.is_none() {
            match next_scheduled_alarm(&state, now_dt) {
                Some(candidate)
                    if scheduled_alarm
                        .as_ref()
                        .is_none_or(|current| candidate.due_ms < current.due_ms) =>
                {
                    tracing::info!(
                        target: "untamo_reliability",
                        event = "alarm_scheduled",
                        platform = "linux-desktop",
                        source = "scheduler",
                        occurrence = candidate.alarm.occurrence.as_str(),
                        "alarm scheduled"
                    );
                    scheduled_alarm = Some(candidate);
                }
                None if scheduled_alarm.is_none() => {}
                _ => {}
            }
        }
        if let Some(alarm_id) = due_alarm_id {
            tracing::info!(
                target: "untamo_reliability",
                event = "alarm_fired",
                platform = "linux-desktop",
                wake_source = "scheduler",
                lateness_ms = due_lateness_ms,
                "alarm due; launching foreground app"
            );
            if let Err(error) = spawn_foreground(&state_path, Some(&alarm_id)) {
                tracing::error!(
                    target: "untamo_reliability",
                    event = "alarm_scheduling_failure",
                    platform = "linux-desktop",
                    stage = "alarm_foreground_spawn",
                    %error,
                    "failed to launch alarm foreground app"
                );
                return Err(error);
            }
            return Ok(());
        }

        if let Some(reminder) = due_timer_reminder_at(&state.timers, current_device.as_deref(), now)
        {
            tracing::info!(timer = %reminder.id, "timer due; launching foreground app");
            if let Err(error) = spawn_foreground(&state_path, None) {
                tracing::error!(
                    target: "untamo_reliability",
                    event = "reminder_scheduling_failure",
                    platform = "linux-desktop",
                    stage = "reminder_foreground_spawn",
                    %error,
                    "failed to launch timer reminder foreground app"
                );
                return Err(error);
            }
            return Ok(());
        }

        if !state.token.is_empty() && sync_task.is_none() && now >= next_sync_ms {
            let path = state_path.clone();
            sync_task = Some(tokio::spawn(async move {
                untamo_core::sync_baseline(&path).await
            }));
        }

        let mut wait_ms = MAX_TICK_MS;
        if let Some(scheduled) = &scheduled_alarm {
            wait_ms = wait_ms.min((scheduled.due_ms - now).max(0) as u64);
        }
        if let Some(reminder) =
            next_timer_reminder_at(&state.timers, current_device.as_deref(), now)
        {
            wait_ms = wait_ms.min((reminder.due_at - now).max(0) as u64);
        }
        if !state.token.is_empty() && sync_task.is_none() {
            wait_ms = wait_ms.min((next_sync_ms - now).max(0) as u64);
        }
        let wait_ms = wait_ms.clamp(25, MAX_TICK_MS);
        tracing::debug!(
            now,
            wait_ms,
            scheduled_alarm = ?scheduled_alarm
                .as_ref()
                .map(|alarm| (alarm.alarm.id.clone(), alarm.due_ms)),
            "scheduler tick"
        );
        tokio::time::sleep(Duration::from_millis(wait_ms)).await;
    }
}

/// Entry point for `untamo --scheduler`.
pub fn run() -> Result<(), String> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();
    spawn_log_rotation_watcher();

    let state_path = crate::app::state_path();
    let scheduler_lock = try_acquire_lock(&scheduler_lock_path(&state_path))
        .map_err(|error| format!("failed to lock background scheduler: {error}"))?;
    let Some(_scheduler_lock) = scheduler_lock else {
        tracing::info!("another background scheduler is already running");
        return Ok(());
    };

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("failed to start scheduler runtime: {error}"))?;
    runtime.block_on(scheduler_loop(state_path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, Duration as ChronoDuration, TimeZone};
    use untamo_core::models::{Alarm, AlarmCases, Device, DeviceType};

    fn temp_state_path(label: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "untamo-scheduler-{label}-{}-{unique}.json",
            std::process::id()
        ))
    }

    fn test_alarm(id: &str, day_offset: i64, time: [u8; 2], devices: Vec<&str>) -> Alarm {
        let date = (Local::now() + ChronoDuration::days(day_offset)).date_naive();
        Alarm {
            id: id.to_owned(),
            occurrence: AlarmCases::Once,
            time,
            weekdays: 0,
            date: [date.year() as u16, date.month() as u16, date.day() as u16],
            label: id.to_owned(),
            devices: devices.into_iter().map(str::to_owned).collect(),
            snooze: vec![0],
            tune: "rooster".to_owned(),
            active: true,
            modified: 1,
            fingerprint: String::new(),
            close_task: false,
            offline: false,
        }
    }

    fn test_state(alarms: Vec<Alarm>) -> PersistedState {
        PersistedState {
            token: "session".to_owned(),
            current_device: Some("dev-1".to_owned()),
            devices: vec![Device {
                id: "dev-1".to_owned(),
                device_name: "Desktop".to_owned(),
                device_type: DeviceType::Desktop,
            }],
            alarms,
            ..PersistedState::default()
        }
    }

    #[test]
    fn next_alarm_prefers_earliest_active_alarm_for_current_device() {
        let mut alarms = vec![
            test_alarm("later", 2, [7, 30], vec!["dev-1"]),
            test_alarm("earlier", 1, [6, 15], vec!["dev-1"]),
            test_alarm("inactive", 1, [5, 0], vec!["dev-1"]),
            test_alarm("other-device", 1, [4, 0], vec!["dev-2"]),
        ];
        alarms[2].active = false;
        let state = test_state(alarms);
        let scheduled = next_scheduled_alarm(&state, Local::now()).expect("scheduled alarm");
        assert_eq!(scheduled.alarm.id, "earlier");
        assert!(scheduled.due_ms > Local::now().timestamp_millis());
    }

    #[test]
    fn scheduled_alarm_is_invalidated_when_alarm_changes_or_device_changes() {
        let mut state = test_state(vec![test_alarm("alarm-1", 1, [7, 30], vec!["dev-1"])]);
        let mut scheduled = next_scheduled_alarm(&state, Local::now()).expect("scheduled alarm");
        assert!(scheduled_alarm_is_current(
            &scheduled,
            &state,
            state.current_device.as_deref()
        ));
        scheduled.alarm.modified += 1;
        assert!(!scheduled_alarm_is_current(
            &scheduled,
            &state,
            state.current_device.as_deref()
        ));
        let scheduled = next_scheduled_alarm(&state, Local::now()).expect("scheduled alarm");
        state.alarms[0].active = false;
        assert!(!scheduled_alarm_is_current(
            &scheduled,
            &state,
            state.current_device.as_deref()
        ));
    }

    #[test]
    fn recent_missed_alarm_is_selected_for_catch_up() {
        let now = Local
            .with_ymd_and_hms(2026, 7, 15, 8, 0, 30)
            .single()
            .expect("local test time");
        let target = Local
            .with_ymd_and_hms(2026, 7, 15, 8, 0, 0)
            .single()
            .expect("local target");
        let mut alarm = test_alarm("caught-up", 0, [8, 0], vec!["dev-1"]);
        alarm.date = [2026, 7, 15];
        alarm.modified = 0;
        let state = test_state(vec![alarm]);
        let scheduled = next_scheduled_alarm(&state, now).expect("caught-up alarm");
        assert_eq!(scheduled.alarm.id, "caught-up");
        assert_eq!(scheduled.due_ms, target.timestamp_millis());
        assert!(scheduled.due_ms < now.timestamp_millis());
    }

    #[test]
    fn snoozed_alarm_due_soon_is_scheduled() {
        let now = Local::now();
        let now_ms = now.timestamp_millis();
        let mut alarm = test_alarm("snoozed", 1, [7, 30], vec!["dev-1"]);
        alarm.occurrence = AlarmCases::Daily;
        alarm.snooze = vec![now_ms - 299_000];
        let state = test_state(vec![alarm]);
        let scheduled = next_scheduled_alarm(&state, now).expect("scheduled snooze");
        assert_eq!(scheduled.alarm.id, "snoozed");
        let wait = scheduled.due_ms - now_ms;
        assert!((0..=2000).contains(&wait), "unexpected snooze wait: {wait}");
    }

    #[test]
    fn gui_lock_is_visible_to_scheduler_and_released_on_drop() {
        let state_path = temp_state_path("gui-lock");
        let dir = state_path.parent().expect("temp dir").to_path_buf();
        let lock = acquire_gui_lock(&state_path).expect("acquire gui lock");
        assert!(gui_running(&state_path));
        assert!(
            try_acquire_lock(&gui_lock_path(&state_path))
                .unwrap()
                .is_none()
        );
        drop(lock);
        assert!(!gui_running(&state_path));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn oversized_detached_logs_rotate_once_and_keep_latest_file() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "untamo-scheduler-log-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        let log_path = dir.join("app.log");
        fs::write(&log_path, b"old-content-beyond-limit").unwrap();
        rotate_log_if_needed(&log_path, 8).unwrap();
        assert!(!log_path.exists());
        let rotated = rotated_log_path(&log_path);
        assert_eq!(rotated, dir.join("app.log.1"));
        assert_eq!(fs::read(&rotated).unwrap(), b"old-content-beyond-limit");

        fs::write(&log_path, b"small").unwrap();
        rotate_log_if_needed(&log_path, 8).unwrap();
        assert!(log_path.exists());
        assert_eq!(fs::read(&rotated).unwrap(), b"old-content-beyond-limit");

        fs::write(&log_path, b"new-rotation-content").unwrap();
        rotate_log_if_needed(&log_path, 8).unwrap();
        assert!(!log_path.exists());
        assert_eq!(fs::read(&rotated).unwrap(), b"new-rotation-content");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn live_log_rotation_preserves_old_content_and_open_append_handle() {
        use std::io::Write as _;
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("untamo-live-log-{}-{unique}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let log_path = dir.join("app.log");
        let mut writer = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .unwrap();
        writer.write_all(b"old-content-beyond-limit").unwrap();
        rotate_log_in_place_if_needed(&log_path, 8).unwrap();
        assert_eq!(fs::metadata(&log_path).unwrap().len(), 0);
        assert_eq!(
            fs::read(rotated_log_path(&log_path)).unwrap(),
            b"old-content-beyond-limit"
        );
        writer.write_all(b"new-log-entry").unwrap();
        drop(writer);
        assert_eq!(fs::read(&log_path).unwrap(), b"new-log-entry");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn scheduler_lock_prevents_duplicate_instances() {
        let state_path = temp_state_path("scheduler-lock");
        let dir = state_path.parent().expect("temp dir").to_path_buf();
        let lock_path = scheduler_lock_path(&state_path);
        let first = try_acquire_lock(&lock_path)
            .expect("lock file")
            .expect("first lock");
        assert!(try_acquire_lock(&lock_path).unwrap().is_none());
        drop(first);
        assert!(try_acquire_lock(&lock_path).unwrap().is_some());
        let _ = fs::remove_dir_all(dir);
    }
}
