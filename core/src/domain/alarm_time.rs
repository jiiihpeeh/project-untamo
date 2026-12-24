use chrono::{
    DateTime, Datelike, Duration, Local, LocalResult, NaiveDate, NaiveDateTime, TimeZone, Weekday,
};

use crate::domain::formatting::weekday_name;
use crate::models::{Alarm, AlarmCases};

/// Maximum lateness for which a polling watcher still fires a missed
/// occurrence instead of silently advancing to the next scheduled one.
pub const ALARM_CATCH_UP_MS: i64 = 60_000;

/// Short look-ahead so a watcher tick that lands just before the target still
/// rings the alarm.
pub const ALARM_FIRE_LEAD_MS: i64 = 500;

const SNOOZE_WINDOW_MS: i64 = 30 * 60 * 1000;
const SNOOZE_DELAY_MS: i64 = 5 * 60 * 1000;

fn resolve_local<Tz: TimeZone>(tz: &Tz, naive: NaiveDateTime) -> DateTime<Tz> {
    match tz.from_local_datetime(&naive) {
        LocalResult::Single(dt) => dt,
        LocalResult::Ambiguous(first, _) => first,
        LocalResult::None => {
            // A DST spring-forward gap: advance until the wall clock exists.
            for minutes in 1..=180 {
                let candidate = naive + Duration::minutes(minutes);
                match tz.from_local_datetime(&candidate) {
                    LocalResult::Single(dt) | LocalResult::Ambiguous(dt, _) => return dt,
                    LocalResult::None => {}
                }
            }
            tz.from_utc_datetime(&naive)
        }
    }
}

fn local_datetime<Tz: TimeZone>(
    tz: &Tz,
    date: NaiveDate,
    hour: u8,
    minute: u8,
) -> Option<DateTime<Tz>> {
    let naive = date.and_hms_opt(hour as u32, minute as u32, 0)?;
    Some(resolve_local(tz, naive))
}

fn insert_date<Tz: TimeZone>(
    now: &DateTime<Tz>,
    time: [u8; 2],
    date: [u16; 3],
) -> Option<DateTime<Tz>> {
    let tz = now.timezone();
    let mut year = date[0] as i32;
    let current_year = now.year();
    if year < current_year - 1 {
        year = current_year;
    }
    let month = if (1..=12).contains(&date[1]) {
        date[1]
    } else {
        now.month() as u16
    };
    let day = if (1..=31).contains(&date[2]) {
        date[2]
    } else {
        now.day() as u16
    };
    let naive_date = NaiveDate::from_ymd_opt(year, month as u32, day as u32)?;
    local_datetime(&tz, naive_date, time[0], time[1])
}

pub fn next_alarm_once_at<Tz: TimeZone>(
    time: [u8; 2],
    date: [u16; 3],
    now: DateTime<Tz>,
) -> DateTime<Tz> {
    insert_date(&now, time, date)
        .filter(|candidate| *candidate > now)
        .unwrap_or(now)
}

pub fn next_alarm_once(time: [u8; 2], date: [u16; 3], now: DateTime<Local>) -> DateTime<Local> {
    next_alarm_once_at(time, date, now)
}

fn next_alarm_yearly_opt<Tz: TimeZone>(
    time: [u8; 2],
    date: [u16; 3],
    now: DateTime<Tz>,
) -> Option<DateTime<Tz>> {
    let tz = now.timezone();
    let probe = insert_date(&now, time, date)?;
    let month = probe.month();
    let day = probe.day();
    for year_offset in 0..=8 {
        let Some(naive_date) = NaiveDate::from_ymd_opt(now.year() + year_offset, month, day) else {
            continue;
        };
        let Some(candidate) = local_datetime(&tz, naive_date, time[0], time[1]) else {
            continue;
        };
        if candidate > now {
            return Some(candidate);
        }
    }
    None
}

pub fn next_alarm_yearly_at<Tz: TimeZone>(
    time: [u8; 2],
    date: [u16; 3],
    now: DateTime<Tz>,
) -> DateTime<Tz> {
    next_alarm_yearly_opt(time, date, now.clone()).unwrap_or(now)
}

pub fn next_alarm_yearly(time: [u8; 2], date: [u16; 3], now: DateTime<Local>) -> DateTime<Local> {
    next_alarm_yearly_at(time, date, now)
}

fn next_alarm_daily_opt<Tz: TimeZone>(time: [u8; 2], now: DateTime<Tz>) -> Option<DateTime<Tz>> {
    let tz = now.timezone();
    let today = now.date_naive();
    let candidate = local_datetime(&tz, today, time[0], time[1])?;
    if candidate < now {
        let tomorrow = today.succ_opt()?;
        local_datetime(&tz, tomorrow, time[0], time[1])
    } else {
        Some(candidate)
    }
}

pub fn next_alarm_daily_at<Tz: TimeZone>(time: [u8; 2], now: DateTime<Tz>) -> DateTime<Tz> {
    next_alarm_daily_opt(time, now.clone()).unwrap_or(now)
}

pub fn next_alarm_daily(time: [u8; 2], now: DateTime<Local>) -> DateTime<Local> {
    next_alarm_daily_at(time, now)
}

#[derive(Clone, Debug)]
struct WeekdayTime<Tz: TimeZone> {
    date_time: DateTime<Tz>,
}

fn week_day_number_monday_based(i: usize) -> i32 {
    // TS dayContinuationDays maps i in 0..7 to i+1, with 7 -> Sunday (0).
    // nextAlarmWeekly uses dayNumber 1..7 where 7 is Sunday.
    (i + 1) as i32
}

fn js_weekday_for_monday_based_number(day_number: i32) -> Weekday {
    match day_number {
        1 => Weekday::Mon,
        2 => Weekday::Tue,
        3 => Weekday::Wed,
        4 => Weekday::Thu,
        5 => Weekday::Fri,
        6 => Weekday::Sat,
        _ => Weekday::Sun,
    }
}

fn next_alarm_weekly_opt<Tz: TimeZone>(
    time: [u8; 2],
    weekdays: u8,
    now: DateTime<Tz>,
) -> Option<DateTime<Tz>> {
    let tz = now.timezone();
    let mut day_numbers = Vec::new();
    for i in 0..7 {
        if (weekdays & (1 << i)) != 0 {
            day_numbers.push(week_day_number_monday_based(i));
        }
    }
    if day_numbers.is_empty() {
        return None;
    }
    let now_day = match now.weekday().num_days_from_sunday() as i32 {
        0 => 7, // Sunday is day 7 in the Monday-based day_numbers convention.
        day => day,
    };
    let today = now.date_naive();
    let mut comparisons: Vec<WeekdayTime<Tz>> = Vec::new();
    for day_number in day_numbers {
        let mut day_difference = day_number - now_day;
        if day_difference < 0 {
            day_difference += 7;
        }
        let mut date = today.checked_add_signed(Duration::days(day_difference as i64))?;
        let mut candidate = local_datetime(&tz, date, time[0], time[1])?;
        if day_difference == 0 && candidate < now {
            date = date.checked_add_signed(Duration::days(7))?;
            candidate = local_datetime(&tz, date, time[0], time[1])?;
        }
        comparisons.push(WeekdayTime {
            date_time: candidate,
        });
    }
    let _ = js_weekday_for_monday_based_number; // documented helper retained for clarity
    comparisons
        .into_iter()
        .min_by_key(|entry| entry.date_time.timestamp_millis())
        .map(|entry| entry.date_time)
}

pub fn next_alarm_weekly_at<Tz: TimeZone>(
    time: [u8; 2],
    weekdays: u8,
    now: DateTime<Tz>,
) -> DateTime<Tz> {
    next_alarm_weekly_opt(time, weekdays, now.clone()).unwrap_or(now)
}

pub fn next_alarm_weekly(time: [u8; 2], weekdays: u8, now: DateTime<Local>) -> DateTime<Local> {
    next_alarm_weekly_at(time, weekdays, now)
}

fn next_regular_alarm_opt<Tz: TimeZone>(
    alarm: &Alarm,
    reference: DateTime<Tz>,
) -> Option<DateTime<Tz>> {
    match alarm.occurrence {
        AlarmCases::Once => {
            let target = insert_date(&reference, alarm.time, alarm.date)?;
            (target >= reference).then_some(target)
        }
        AlarmCases::Daily => next_alarm_daily_opt(alarm.time, reference),
        AlarmCases::Weekly => next_alarm_weekly_opt(alarm.time, alarm.weekdays, reference),
        AlarmCases::Yearly => next_alarm_yearly_opt(alarm.time, alarm.date, reference),
    }
}

pub fn time_for_next_alarm(alarm: &Alarm) -> Option<DateTime<Local>> {
    let now = Local::now();
    time_for_next_alarm_at(alarm, now)
}

pub fn time_for_next_alarm_at(alarm: &Alarm, now: DateTime<Local>) -> Option<DateTime<Local>> {
    next_regular_alarm_opt(alarm, now)
}

fn snooze_due_ms(alarm: &Alarm, now_ms: i64) -> Option<i64> {
    if alarm.snooze.is_empty() {
        return None;
    }
    let min_snooze = *alarm.snooze.iter().min()?;
    let max_snooze = *alarm.snooze.iter().max()?;
    if max_snooze < min_snooze.saturating_add(SNOOZE_WINDOW_MS)
        && min_snooze > now_ms.saturating_sub(SNOOZE_WINDOW_MS)
    {
        Some(max_snooze.saturating_add(SNOOZE_DELAY_MS))
    } else {
        None
    }
}

fn time_to_next_alarm_in<Tz: TimeZone>(alarm: &Alarm, now: DateTime<Tz>) -> i64 {
    let now_ms = now.timestamp_millis();
    let snoozer = snooze_due_ms(alarm, now_ms);
    let preliminary = next_regular_alarm_opt(alarm, now)
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(now_ms);
    let time_to_alarm = preliminary.saturating_sub(now_ms);
    if let Some(snoozer) = snoozer {
        let time_to_snoozer = snoozer.saturating_sub(now_ms);
        if time_to_snoozer >= 0 {
            return time_to_alarm.min(time_to_snoozer);
        }
    }
    time_to_alarm
}

pub fn time_to_next_alarm_at(alarm: &Alarm, now: DateTime<Local>) -> i64 {
    time_to_next_alarm_in(alarm, now)
}

pub fn time_to_next_alarm(alarm: &Alarm) -> i64 {
    let now = Local::now();
    time_to_next_alarm_at(alarm, now)
}

/// Earliest scheduled timestamp (regular occurrence or snooze) strictly after
/// `now`, for scheduling the next future alarm and countdowns.
pub fn next_alarm_timestamp_at<Tz: TimeZone>(alarm: &Alarm, now: DateTime<Tz>) -> Option<i64> {
    let now_ms = now.timestamp_millis();
    let reference = now
        .clone()
        .checked_add_signed(Duration::milliseconds(1))
        .unwrap_or(now);
    let regular = next_regular_alarm_opt(alarm, reference).map(|dt| dt.timestamp_millis());
    let snooze = snooze_due_ms(alarm, now_ms).filter(|due| *due > now_ms);
    match (regular, snooze) {
        (Some(regular), Some(snooze)) => Some(regular.min(snooze)),
        (Some(regular), None) => Some(regular),
        (None, Some(snooze)) => Some(snooze),
        (None, None) => None,
    }
}

/// True when `due` is an actual scheduled occurrence for `alarm`: either the
/// regular local-time recurrence or its active snooze deadline. Used to reject
/// stale platform broadcasts after an edit, delete, snooze, or dismissal.
pub fn alarm_occurs_at<Tz: TimeZone>(alarm: &Alarm, due: DateTime<Tz>) -> bool {
    let due_ms = due.timestamp_millis();
    let tz = due.timezone();
    let regular = match alarm.occurrence {
        AlarmCases::Once | AlarmCases::Yearly => insert_date(&due, alarm.time, alarm.date)
            .is_some_and(|candidate| candidate.timestamp_millis() == due_ms),
        AlarmCases::Daily => local_datetime(&tz, due.date_naive(), alarm.time[0], alarm.time[1])
            .is_some_and(|candidate| candidate.timestamp_millis() == due_ms),
        AlarmCases::Weekly => {
            let bit = 1u8 << due.weekday().num_days_from_monday();
            alarm.weekdays & bit != 0
                && local_datetime(&tz, due.date_naive(), alarm.time[0], alarm.time[1])
                    .is_some_and(|candidate| candidate.timestamp_millis() == due_ms)
        }
    };
    if regular {
        return true;
    }
    let Some(&max_press) = alarm.snooze.iter().max() else {
        return false;
    };
    max_press.saturating_add(SNOOZE_DELAY_MS) == due_ms
        && snooze_due_ms(alarm, max_press) == Some(due_ms)
}

/// Convenience wrapper around [`alarm_occurs_at`] for platform bridges that
/// carry the due time as Unix milliseconds.
pub fn alarm_occurs_at_ms(alarm: &Alarm, due_ms: i64) -> bool {
    let Some(due) = Local.timestamp_millis_opt(due_ms).single() else {
        return false;
    };
    alarm_occurs_at(alarm, due)
}

/// Earliest due alarm timestamp inside
/// `[now - catch_up_ms, now + ALARM_FIRE_LEAD_MS]`.
///
/// Occurrences at or before `alarm.modified` are treated as already handled
/// or superseded by an edit, preventing an alarm dismissed during the catch-up
/// window from ringing twice. Snoozes are not subject to that guard because
/// their due time is later than the snooze action that created them.
pub fn next_alarm_due_ms<Tz: TimeZone>(
    alarm: &Alarm,
    now: DateTime<Tz>,
    catch_up_ms: i64,
) -> Option<i64> {
    let now_ms = now.timestamp_millis();
    let catch_up_ms = catch_up_ms.max(0);
    let window_start = now_ms.saturating_sub(catch_up_ms);
    let window_end = now_ms.saturating_add(ALARM_FIRE_LEAD_MS);
    let reference = now
        .clone()
        .checked_sub_signed(Duration::milliseconds(catch_up_ms))
        .unwrap_or(now);
    let regular = next_regular_alarm_opt(alarm, reference)
        .map(|dt| dt.timestamp_millis())
        .filter(|due| *due >= window_start && *due <= window_end)
        .filter(|due| alarm.modified < *due);
    let snooze =
        snooze_due_ms(alarm, now_ms).filter(|due| *due >= window_start && *due <= window_end);
    match (regular, snooze) {
        (Some(regular), Some(snooze)) => Some(regular.min(snooze)),
        (Some(regular), None) => Some(regular),
        (None, Some(snooze)) => Some(snooze),
        (None, None) => None,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimeUnits {
    pub days: i64,
    pub hours: i64,
    pub minutes: i64,
    pub seconds: i64,
}

pub fn time_to_units(time_seconds: i64) -> TimeUnits {
    let time = time_seconds.max(0);
    let days = time / (60 * 60 * 24);
    let hours = (time - days * 60 * 60 * 24) / (60 * 60);
    let minutes = (time - days * 60 * 60 * 24 - hours * 60 * 60) / 60;
    let seconds = time - days * 60 * 60 * 24 - hours * 60 * 60 - minutes * 60;
    TimeUnits {
        days,
        hours,
        minutes,
        seconds,
    }
}

/// Format a remaining duration for alarm-card hover text, omitting leading
/// zero day/hour units (e.g. `1 days 01:01:01`, `01:01:01`, `02:05`).
pub fn format_remaining_clock(time_seconds: i64) -> String {
    let units = time_to_units(time_seconds);
    if units.days > 0 {
        format!(
            "{} days {:02}:{:02}:{:02}",
            units.days, units.hours, units.minutes, units.seconds
        )
    } else if units.hours > 0 {
        format!(
            "{:02}:{:02}:{:02}",
            units.hours, units.minutes, units.seconds
        )
    } else {
        format!("{:02}:{:02}", units.minutes, units.seconds)
    }
}

pub fn weekday_continuation_days(days: u8) -> Vec<Vec<&'static str>> {
    let mut day_numbers: Vec<i32> = (0..7)
        .filter(|i| (days & (1 << i)) != 0)
        .map(|i| i + 1)
        .collect();
    day_numbers.sort_unstable();
    let mut groups: Vec<Vec<i32>> = Vec::new();
    for number in day_numbers {
        if let Some(last) = groups.last_mut()
            && last.last().is_some_and(|prev| *prev + 1 == number)
        {
            last.push(number);
            continue;
        }
        groups.push(vec![number]);
    }
    groups
        .into_iter()
        .map(|group| {
            let first = js_weekday_for_monday_based_number(group[0]);
            if group.len() > 1 {
                let last = js_weekday_for_monday_based_number(*group.last().unwrap_or(&group[0]));
                vec![weekday_name(first), weekday_name(last)]
            } else {
                vec![weekday_name(first)]
            }
        })
        .collect()
}

pub fn weekday_display(days: u8, date: [u16; 3]) -> String {
    let groups = weekday_continuation_days(days);
    let formatted = groups
        .into_iter()
        .map(|group| group.join("-"))
        .collect::<Vec<_>>()
        .join(", ");
    if !formatted.is_empty() {
        return formatted;
    }
    if date.len() == 3
        && date[0] > 0
        && let Some(parsed) =
            NaiveDate::from_ymd_opt(date[0] as i32, date[1] as u32, date[2] as u32)
    {
        return weekday_name(parsed.weekday()).to_owned();
    }
    String::new()
}

pub fn next_alarm_date_for(alarm: &Alarm) -> Option<DateTime<Local>> {
    time_for_next_alarm(alarm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Timelike;
    use chrono_tz::America::New_York;
    use chrono_tz::Tz;

    fn at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Local> {
        let naive = NaiveDate::from_ymd_opt(year, month, day)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap();
        resolve_local(&Local, naive)
    }

    fn tz_at(tz: Tz, year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Tz> {
        tz.with_ymd_and_hms(year, month, day, hour, minute, 0)
            .single()
            .expect("unambiguous test time")
    }

    fn alarm(occurrence: AlarmCases, time: [u8; 2]) -> Alarm {
        Alarm {
            occurrence,
            time,
            snooze: vec![0],
            active: true,
            ..Default::default()
        }
    }

    #[test]
    fn daily_next_alarm_moves_to_tomorrow_when_passed() {
        let now = at(2026, 12, 19, 10, 0);
        let next = next_alarm_daily([9, 30], now);
        assert_eq!(
            next.date_naive(),
            NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
        );
        assert_eq!(next.hour(), 9);
        assert_eq!(next.minute(), 30);
    }

    #[test]
    fn weekly_next_alarm_uses_monday_based_bits() {
        let now = at(2026, 12, 19, 10, 0); // Saturday
        // Monday bit (0)
        let next = next_alarm_weekly([8, 0], 1 << 0, now);
        assert_eq!(next.weekday(), Weekday::Mon);
        assert_eq!(
            next.date_naive(),
            NaiveDate::from_ymd_opt(2026, 12, 21).unwrap()
        );
    }

    #[test]
    fn weekly_sunday_alarm_today_before_and_after_time() {
        // 2026-12-20 is a Sunday. Bit 6 is Sunday.
        let before = at(2026, 12, 20, 7, 0);
        let next = next_alarm_weekly([8, 0], 1 << 6, before);
        assert_eq!(next.weekday(), Weekday::Sun);
        assert_eq!(
            next.date_naive(),
            NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
        );
        assert_eq!((next.hour(), next.minute()), (8, 0));

        let after = at(2026, 12, 20, 9, 0);
        let next = next_alarm_weekly([8, 0], 1 << 6, after);
        assert_eq!(next.weekday(), Weekday::Sun);
        assert_eq!(
            next.date_naive(),
            NaiveDate::from_ymd_opt(2026, 12, 27).unwrap()
        );
    }

    #[test]
    fn daily_alarm_recovers_wall_time_after_spring_forward_gap() {
        // 2026-03-08 02:30 does not exist in New York. The gap occurrence
        // resolves to 03:00, but the following day returns to 02:30 rather
        // than staying pinned at 03:00.
        let tz = New_York;
        let after_gap = tz_at(tz, 2026, 3, 8, 3, 30);
        let next = next_alarm_daily_at([2, 30], after_gap);
        assert_eq!(
            next.date_naive(),
            NaiveDate::from_ymd_opt(2026, 3, 9).unwrap()
        );
        assert_eq!((next.hour(), next.minute()), (2, 30));

        let before_gap = tz_at(tz, 2026, 3, 7, 3, 0);
        let gap_occurrence = next_alarm_daily_at([2, 30], before_gap);
        assert_eq!(
            gap_occurrence.date_naive(),
            NaiveDate::from_ymd_opt(2026, 3, 8).unwrap()
        );
        assert_eq!((gap_occurrence.hour(), gap_occurrence.minute()), (3, 0));
    }

    #[test]
    fn weekly_alarm_preserves_wall_time_across_dst() {
        let tz = New_York;
        let saturday = tz_at(tz, 2026, 3, 7, 9, 0);
        let next = next_alarm_weekly_at([8, 0], 1 << 6, saturday);
        assert_eq!(
            next.date_naive(),
            NaiveDate::from_ymd_opt(2026, 3, 8).unwrap()
        );
        assert_eq!((next.hour(), next.minute()), (8, 0));
    }

    #[test]
    fn daily_alarm_uses_first_occurrence_of_fall_back_ambiguity() {
        let tz = New_York;
        let before = tz_at(tz, 2026, 10, 31, 9, 0);
        let expected = tz
            .with_ymd_and_hms(2026, 11, 1, 1, 30, 0)
            .earliest()
            .unwrap();
        let next = next_alarm_daily_at([1, 30], before);
        assert_eq!(next, expected);
        assert_eq!((next.hour(), next.minute()), (1, 30));
    }

    #[test]
    fn due_window_catches_late_recurring_occurrence_once() {
        let tz = New_York;
        let alarm = alarm(AlarmCases::Daily, [8, 0]);
        let target = tz_at(tz, 2026, 7, 15, 8, 0).timestamp_millis();
        let late = tz_at(tz, 2026, 7, 15, 8, 0) + Duration::seconds(30);
        assert_eq!(
            next_alarm_due_ms(&alarm, late, ALARM_CATCH_UP_MS),
            Some(target)
        );
        let too_late = tz_at(tz, 2026, 7, 15, 8, 1) + Duration::seconds(1);
        assert_eq!(next_alarm_due_ms(&alarm, too_late, ALARM_CATCH_UP_MS), None);
    }

    #[test]
    fn due_window_has_short_look_ahead_and_skips_superseded_occurrence() {
        let tz = New_York;
        let target = tz_at(tz, 2026, 7, 15, 8, 0);
        let early = target - Duration::milliseconds(300);
        let mut alarm = alarm(AlarmCases::Daily, [8, 0]);
        assert_eq!(
            next_alarm_due_ms(&alarm, early, ALARM_CATCH_UP_MS),
            Some(target.timestamp_millis())
        );
        alarm.modified = target.timestamp_millis() + 10;
        let late = target + Duration::seconds(30);
        assert_eq!(next_alarm_due_ms(&alarm, late, ALARM_CATCH_UP_MS), None);
        let next = next_alarm_timestamp_at(&alarm, late).expect("next future alarm");
        assert_eq!(next, tz_at(tz, 2026, 7, 16, 8, 0).timestamp_millis());
    }

    #[test]
    fn past_once_alarm_is_not_caught_up_after_grace_window() {
        let tz = New_York;
        let mut alarm = alarm(AlarmCases::Once, [8, 0]);
        alarm.date = [2026, 7, 15];
        let target = tz_at(tz, 2026, 7, 15, 8, 0);
        let late = target + Duration::seconds(30);
        assert_eq!(
            next_alarm_due_ms(&alarm, late, ALARM_CATCH_UP_MS),
            Some(target.timestamp_millis())
        );
        let too_late = target + Duration::seconds(61);
        assert_eq!(next_alarm_due_ms(&alarm, too_late, ALARM_CATCH_UP_MS), None);
    }

    #[test]
    fn next_timestamp_is_strictly_future_at_exact_occurrence() {
        let tz = New_York;
        let alarm = alarm(AlarmCases::Daily, [8, 0]);
        let now = tz_at(tz, 2026, 7, 15, 8, 0);
        assert_eq!(
            next_alarm_timestamp_at(&alarm, now),
            Some(tz_at(tz, 2026, 7, 16, 8, 0).timestamp_millis())
        );
    }

    #[test]
    fn occurrence_validation_accepts_regular_snooze_and_dst_gap_deadlines() {
        let tz = New_York;
        let mut daily = alarm(AlarmCases::Daily, [8, 0]);
        let due = tz_at(tz, 2026, 7, 15, 8, 0);
        assert!(alarm_occurs_at(&daily, due));
        assert!(!alarm_occurs_at(&daily, due + Duration::seconds(1)));

        let sunday = tz_at(tz, 2026, 3, 8, 8, 0);
        let mut weekly = alarm(AlarmCases::Weekly, [8, 0]);
        weekly.weekdays = 1 << 6;
        assert!(alarm_occurs_at(&weekly, sunday));
        weekly.weekdays = 1 << 0;
        assert!(!alarm_occurs_at(&weekly, sunday));

        let gap = alarm(AlarmCases::Daily, [2, 30]);
        assert!(alarm_occurs_at(&gap, tz_at(tz, 2026, 3, 8, 3, 0)));

        daily.snooze = vec![due.timestamp_millis()];
        let snooze_due = due + Duration::minutes(5);
        assert!(alarm_occurs_at(&daily, snooze_due));
        assert!(!alarm_occurs_at(&daily, snooze_due + Duration::seconds(1)));
    }

    #[test]
    fn due_window_includes_upcoming_snooze() {
        let tz = New_York;
        let now = tz_at(tz, 2026, 7, 15, 10, 0);
        let now_ms = now.timestamp_millis();
        let mut alarm = alarm(AlarmCases::Daily, [12, 0]);
        alarm.snooze = vec![now_ms - 299_700];
        let due = next_alarm_due_ms(&alarm, now, ALARM_CATCH_UP_MS).expect("snooze due");
        assert_eq!(due, now_ms + 300);
    }

    #[test]
    fn weekday_continuation_formats_ranges() {
        let groups = weekday_continuation_days(0b0000_0111);
        assert_eq!(groups, vec![vec!["Monday", "Wednesday"]]);
        assert_eq!(weekday_display(0b0000_0111, [0, 0, 0]), "Monday-Wednesday");
    }

    #[test]
    fn time_units_are_whole_seconds() {
        let units = time_to_units(90061);
        assert_eq!(units.days, 1);
        assert_eq!(units.hours, 1);
        assert_eq!(units.minutes, 1);
        assert_eq!(units.seconds, 1);
    }

    #[test]
    fn remaining_clock_omits_leading_zero_units() {
        assert_eq!(format_remaining_clock(90061), "1 days 01:01:01");
        assert_eq!(format_remaining_clock(3661), "01:01:01");
        assert_eq!(format_remaining_clock(125), "02:05");
        assert_eq!(format_remaining_clock(0), "00:00");
    }

    #[test]
    fn recent_snooze_fires_after_five_minutes() {
        let now = at(2026, 12, 19, 10, 0);
        let mut alarm = Alarm {
            occurrence: AlarmCases::Daily,
            time: [12, 0],
            snooze: vec![now.timestamp_millis() - 10_000],
            ..Default::default()
        };
        let millis = time_to_next_alarm_at(&alarm, now);
        assert!((289_000..=291_000).contains(&millis));
        alarm.snooze = vec![0];
        assert!(time_to_next_alarm_at(&alarm, now) > 60 * 60 * 1000);
    }
}
