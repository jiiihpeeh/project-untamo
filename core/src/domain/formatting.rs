use chrono::{Datelike, Local, NaiveDate};

pub fn time_padding(number: i64, digits: usize) -> String {
    let negative = number < 0;
    let mut value = number.unsigned_abs().to_string();
    while value.len() < digits {
        value.insert(0, '0');
    }
    if negative { format!("-{value}") } else { value }
}

pub fn h24_to_h12(n: i64) -> i64 {
    let m = n.rem_euclid(12);
    if m == 0 { 12 } else { m }
}

pub fn time24h_to_time12h(time: [u8; 2]) -> ([u8; 2], &'static str) {
    let hour = time[0] as i64;
    let converted = [h24_to_h12(hour) as u8, time[1]];
    let suffix = if (12..24).contains(&hour) { "PM" } else { "AM" };
    (converted, suffix)
}

pub fn capitalize(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

pub fn stringify_time(time: [u8; 2]) -> String {
    format!(
        "{}:{}",
        time_padding(time[0] as i64, 2),
        time_padding(time[1] as i64, 2)
    )
}

pub fn stringify_date_arr(date: [u16; 3]) -> String {
    format!(
        "{}-{}-{}",
        time_padding(date[0] as i64, 4),
        time_padding(date[1] as i64, 2),
        time_padding(date[2] as i64, 2)
    )
}

pub fn stringify_date(date: NaiveDate) -> String {
    format!(
        "{}-{}-{}",
        time_padding(date.year() as i64, 4),
        time_padding(date.month() as i64, 2),
        time_padding(date.day() as i64, 2)
    )
}

pub fn weekday_name(weekday: chrono::Weekday) -> &'static str {
    match weekday {
        chrono::Weekday::Mon => "Monday",
        chrono::Weekday::Tue => "Tuesday",
        chrono::Weekday::Wed => "Wednesday",
        chrono::Weekday::Thu => "Thursday",
        chrono::Weekday::Fri => "Friday",
        chrono::Weekday::Sat => "Saturday",
        chrono::Weekday::Sun => "Sunday",
    }
}

pub fn weekday_abbrev(weekday: chrono::Weekday) -> &'static str {
    match weekday {
        chrono::Weekday::Mon => "Mon",
        chrono::Weekday::Tue => "Tue",
        chrono::Weekday::Wed => "Wed",
        chrono::Weekday::Thu => "Thu",
        chrono::Weekday::Fri => "Fri",
        chrono::Weekday::Sat => "Sat",
        chrono::Weekday::Sun => "Sun",
    }
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

pub fn now_ms() -> i64 {
    Local::now().timestamp_millis()
}
