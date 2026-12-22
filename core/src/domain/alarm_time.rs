use chrono::{
    DateTime, Datelike, Duration, Local, LocalResult, NaiveDate, NaiveDateTime, TimeZone, Timelike,
    Weekday,
};

use crate::domain::formatting::weekday_name;
use crate::models::{Alarm, AlarmCases};

fn resolve_local(naive: NaiveDateTime) -> DateTime<Local> {
    match Local.from_local_datetime(&naive) {
        LocalResult::Single(dt) => dt,
        LocalResult::Ambiguous(first, _) => first,
        LocalResult::None => {
            // A DST spring-forward gap: advance until the wall clock exists.
            for minutes in 1..=180 {
                let candidate = naive + Duration::minutes(minutes);
                if let LocalResult::Single(dt) | LocalResult::Ambiguous(dt, _) =
                    Local.from_local_datetime(&candidate)
                {
                    return dt;
                }
            }
            Local.from_utc_datetime(&naive)
        }
    }
}

fn local_datetime(date: NaiveDate, hour: u8, minute: u8) -> Option<DateTime<Local>> {
    let naive = date.and_hms_opt(hour as u32, minute as u32, 0)?;
    Some(resolve_local(naive))
}

fn init_alarm_date(time: [u8; 2], now: DateTime<Local>) -> DateTime<Local> {
    let date = now.date_naive();
    local_datetime(date, time[0], time[1]).unwrap_or(now)
}

fn insert_date(now: DateTime<Local>, time: [u8; 2], date: [u16; 3]) -> Option<DateTime<Local>> {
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
    local_datetime(naive_date, time[0], time[1])
}

fn add_days(date: DateTime<Local>, count: i64) -> DateTime<Local> {
    let mut calculated = date + Duration::days(count);
    let calculated_hours = calculated.hour();
    let date_hours = date.hour();
    if calculated_hours > date_hours {
        calculated -= Duration::hours(1);
    } else if calculated_hours < date_hours {
        calculated += Duration::hours(1);
    }
    calculated
}

pub fn next_alarm_once(time: [u8; 2], date: [u16; 3], now: DateTime<Local>) -> DateTime<Local> {
    insert_date(now, time, date)
        .filter(|candidate| *candidate > now)
        .unwrap_or(now)
}

pub fn next_alarm_yearly(time: [u8; 2], date: [u16; 3], now: DateTime<Local>) -> DateTime<Local> {
    let Some(with_date) = insert_date(now, time, date) else {
        return now;
    };
    let year = now.year();
    let candidate = with_date.with_year(year).unwrap_or(with_date);
    if candidate > now {
        candidate
    } else {
        candidate.with_year(year + 1).unwrap_or(candidate)
    }
}

pub fn next_alarm_daily(time: [u8; 2], now: DateTime<Local>) -> DateTime<Local> {
    let time_compare = init_alarm_date(time, now);
    if time_compare < now {
        add_days(time_compare, 1)
    } else {
        time_compare
    }
}

#[derive(Clone, Debug)]
struct WeekdayTime {
    date_time: DateTime<Local>,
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

pub fn next_alarm_weekly(time: [u8; 2], weekdays: u8, now: DateTime<Local>) -> DateTime<Local> {
    let time_compare = init_alarm_date(time, now);
    let mut day_numbers = Vec::new();
    for i in 0..7 {
        if (weekdays & (1 << i)) != 0 {
            day_numbers.push(week_day_number_monday_based(i));
        }
    }
    if day_numbers.is_empty() {
        return now;
    }
    let now_day = match now.weekday().num_days_from_sunday() as i32 {
        0 => 7, // Sunday is day 7 in the Monday-based day_numbers convention.
        day => day,
    };
    let mut comparisons: Vec<WeekdayTime> = Vec::new();
    for day_number in day_numbers {
        let mut day_difference = day_number - now_day;
        if day_difference < 0 {
            day_difference += 7;
        }
        let comparison = if day_difference == 0 {
            if time_compare < now {
                add_days(time_compare, 7)
            } else {
                time_compare
            }
        } else {
            add_days(time_compare, day_difference as i64)
        };
        comparisons.push(WeekdayTime {
            date_time: comparison,
        });
    }
    let _ = js_weekday_for_monday_based_number; // documented helper retained for clarity
    comparisons
        .into_iter()
        .min_by_key(|entry| entry.date_time.timestamp_millis())
        .map(|entry| entry.date_time)
        .unwrap_or(now)
}

pub fn time_for_next_alarm(alarm: &Alarm) -> Option<DateTime<Local>> {
    let now = Local::now();
    time_for_next_alarm_at(alarm, now)
}

pub fn time_for_next_alarm_at(alarm: &Alarm, now: DateTime<Local>) -> Option<DateTime<Local>> {
    match alarm.occurrence {
        AlarmCases::Once => Some(next_alarm_once(alarm.time, alarm.date, now)),
        AlarmCases::Daily => Some(next_alarm_daily(alarm.time, now)),
        AlarmCases::Weekly => Some(next_alarm_weekly(alarm.time, alarm.weekdays, now)),
        AlarmCases::Yearly => Some(next_alarm_yearly(alarm.time, alarm.date, now)),
    }
}

pub fn time_to_next_alarm_at(alarm: &Alarm, now: DateTime<Local>) -> i64 {
    let now_ms = now.timestamp_millis();
    let snoozed = &alarm.snooze;
    let mut snoozer = i64::MAX;
    if !snoozed.is_empty() {
        let min_snooze = *snoozed.iter().min().unwrap_or(&0);
        let max_snooze = *snoozed.iter().max().unwrap_or(&0);
        let snooze_max = min_snooze + 30 * 60 * 1000;
        let snooze_min = now_ms - 30 * 60 * 1000;
        if max_snooze < snooze_max && min_snooze > snooze_min {
            snoozer = max_snooze + 5 * 60 * 1000;
        }
    }
    let preliminary = time_for_next_alarm_at(alarm, now)
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(now_ms);
    let time_to_alarm = preliminary - now_ms;
    if snoozer != i64::MAX {
        let time_to_snoozer = snoozer - now_ms;
        if time_to_snoozer >= 0 {
            return time_to_alarm.min(time_to_snoozer);
        }
    }
    time_to_alarm
}

pub fn time_to_next_alarm(alarm: &Alarm) -> i64 {
    time_to_next_alarm_at(alarm, Local::now())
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

    fn at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Local> {
        let naive = NaiveDate::from_ymd_opt(year, month, day)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap();
        resolve_local(naive)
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
