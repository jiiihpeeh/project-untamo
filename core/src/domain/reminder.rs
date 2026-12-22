use crate::models::Timer;

/// A non-alarm timer reminder that should notify the user instead of ringing
/// like an alarm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimerReminder {
    pub id: String,
    pub title: String,
    pub due_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReminderValidationError {
    NotCountdown,
    NotRunning,
    ZeroDuration,
    InvalidDueAt,
    AlreadyDue,
    OtherDevice,
}

pub fn timer_reminder_title(timer: &Timer) -> String {
    let trimmed = timer.title.trim();
    if trimmed.is_empty() {
        "Timer".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Validates that a timer is a live, future-due reminder for the current
/// device and returns the normalized reminder snapshot.
pub fn validate_timer_reminder(
    timer: &Timer,
    current_device: Option<&str>,
    now_ms: i64,
) -> Result<TimerReminder, ReminderValidationError> {
    if !timer.is_countdown() {
        return Err(ReminderValidationError::NotCountdown);
    }
    if !timer.running {
        return Err(ReminderValidationError::NotRunning);
    }
    if timer.duration_ms == 0 {
        return Err(ReminderValidationError::ZeroDuration);
    }
    if timer.ends_at <= 0 {
        return Err(ReminderValidationError::InvalidDueAt);
    }
    if !timer.applies_to(current_device) {
        return Err(ReminderValidationError::OtherDevice);
    }
    if timer.ends_at <= now_ms {
        return Err(ReminderValidationError::AlreadyDue);
    }
    Ok(TimerReminder {
        id: timer.id.clone(),
        title: timer_reminder_title(timer),
        due_at: timer.ends_at,
    })
}

/// True when a running countdown timer for the current device has reached its
/// due time and should fire a non-alarm reminder notification.
pub fn timer_reminder_due(timer: &Timer, current_device: Option<&str>, now_ms: i64) -> bool {
    timer.is_countdown()
        && timer.running
        && timer.duration_ms > 0
        && timer.ends_at > 0
        && timer.ends_at <= now_ms
        && timer.applies_to(current_device)
}

/// Earliest future reminder for the current device.
pub fn next_timer_reminder_at(
    timers: &[Timer],
    current_device: Option<&str>,
    now_ms: i64,
) -> Option<TimerReminder> {
    timers
        .iter()
        .filter_map(|timer| validate_timer_reminder(timer, current_device, now_ms).ok())
        .min_by_key(|reminder| reminder.due_at)
}

/// Earliest already-due reminder for the current device.
pub fn due_timer_reminder_at(
    timers: &[Timer],
    current_device: Option<&str>,
    now_ms: i64,
) -> Option<TimerReminder> {
    timers
        .iter()
        .filter(|timer| timer_reminder_due(timer, current_device, now_ms))
        .map(|timer| TimerReminder {
            id: timer.id.clone(),
            title: timer_reminder_title(timer),
            due_at: timer.ends_at,
        })
        .min_by_key(|reminder| reminder.due_at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::TimerKind;

    fn timer(id: &str, ends_at: i64, devices: Vec<&str>) -> Timer {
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
    fn validates_live_countdown_reminder() {
        let now = 1_000_000;
        let valid = timer("valid", now + 5_000, vec!["dev-1"]);
        let reminder = validate_timer_reminder(&valid, Some("dev-1"), now).expect("valid reminder");
        assert_eq!(reminder.id, "valid");
        assert_eq!(reminder.title, "Timer valid");
        assert_eq!(reminder.due_at, now + 5_000);

        let blank_title = Timer {
            title: "   ".to_owned(),
            ..valid.clone()
        };
        assert_eq!(
            validate_timer_reminder(&blank_title, Some("dev-1"), now)
                .expect("blank title reminder")
                .title,
            "Timer"
        );

        let mut paused = valid.clone();
        paused.running = false;
        assert_eq!(
            validate_timer_reminder(&paused, Some("dev-1"), now),
            Err(ReminderValidationError::NotRunning)
        );

        let mut stopwatch = valid.clone();
        stopwatch.kind = TimerKind::Stopwatch;
        assert_eq!(
            validate_timer_reminder(&stopwatch, Some("dev-1"), now),
            Err(ReminderValidationError::NotCountdown)
        );

        let mut zero = valid.clone();
        zero.duration_ms = 0;
        assert_eq!(
            validate_timer_reminder(&zero, Some("dev-1"), now),
            Err(ReminderValidationError::ZeroDuration)
        );

        let mut invalid_due = valid.clone();
        invalid_due.ends_at = 0;
        assert_eq!(
            validate_timer_reminder(&invalid_due, Some("dev-1"), now),
            Err(ReminderValidationError::InvalidDueAt)
        );

        let foreign = timer("foreign", now + 5_000, vec!["dev-2"]);
        assert_eq!(
            validate_timer_reminder(&foreign, Some("dev-1"), now),
            Err(ReminderValidationError::OtherDevice)
        );

        let due = timer("due", now, vec!["dev-1"]);
        assert_eq!(
            validate_timer_reminder(&due, Some("dev-1"), now),
            Err(ReminderValidationError::AlreadyDue)
        );
        assert!(timer_reminder_due(&due, Some("dev-1"), now));
    }

    #[test]
    fn selects_earliest_future_and_due_reminders() {
        let now = 2_000_000;
        let timers = vec![
            timer("later", now + 8_000, vec!["dev-1"]),
            timer("earlier", now + 3_000, vec!["dev-1"]),
            timer("other-device", now - 500, vec!["dev-2"]),
            timer("due", now - 1_000, vec!["dev-1"]),
        ];
        let next = next_timer_reminder_at(&timers, Some("dev-1"), now).expect("next reminder");
        assert_eq!(next.id, "earlier");
        assert_eq!(next.due_at, now + 3_000);
        let due = due_timer_reminder_at(&timers, Some("dev-1"), now).expect("due reminder");
        assert_eq!(due.id, "due");
        let foreign_due = due_timer_reminder_at(&timers, Some("dev-2"), now).expect("foreign due");
        assert_eq!(foreign_due.id, "other-device");
    }
}
