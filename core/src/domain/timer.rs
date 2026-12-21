/// Format a stopwatch duration as `MM:SS.cc` or `HH:MM:SS.cc`.
pub fn format_stopwatch(ms: u64) -> String {
    let hours = ms / 3_600_000;
    let minutes = (ms / 60_000) % 60;
    let seconds = (ms / 1000) % 60;
    let centiseconds = (ms % 1000) / 10;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}.{centiseconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}.{centiseconds:02}")
    }
}

/// Format a countdown duration as `MM:SS` or `HH:MM:SS` (rounding up partial seconds).
pub fn format_countdown(ms: u64) -> String {
    let seconds = ms.saturating_add(999) / 1000;
    let hours = seconds / 3600;
    let minutes = (seconds / 60) % 60;
    let seconds = seconds % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// Split for lap `index` in a cumulative lap list.
pub fn lap_split(laps: &[u64], index: usize) -> u64 {
    let previous = if index == 0 { 0 } else { laps[index - 1] };
    laps[index].saturating_sub(previous)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_stopwatch_and_countdown_durations() {
        assert_eq!(format_stopwatch(0), "00:00.00");
        assert_eq!(format_stopwatch(61_234), "01:01.23");
        assert_eq!(format_stopwatch(3_661_000), "01:01:01.00");
        assert_eq!(format_countdown(0), "00:00");
        assert_eq!(format_countdown(999), "00:01");
        assert_eq!(format_countdown(61_000), "01:01");
        assert_eq!(format_countdown(3_661_000), "01:01:01");
        assert_eq!(lap_split(&[1000, 2500, 4000], 0), 1000);
        assert_eq!(lap_split(&[1000, 2500, 4000], 2), 1500);
    }
}
