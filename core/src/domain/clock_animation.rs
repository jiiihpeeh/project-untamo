//! Analytic hand choreography for the ringing alarm clock.
//!
//! `Ring` starts from random hand angles at least 25 minutes away on the
//! minute hand and between 1.8 and 4 hours away on the hour hand, then seeks
//! the live wall-clock time over [`HAND_SEEK_SECS`]. The seek is deliberately
//! cartoonish: each hand false-starts, hesitates/backtracks, sweeps past the
//! target, and settles through a decaying oscillation before tracking the
//! live time exactly.
//!
//! Both the native egui rig and the web clock use this pure function so the
//! two platforms share the same timing and amplitudes.

/// Time for the ringing clock's hands to seek from the alarm time to the
/// current wall-clock time before tracking it live.
pub const HAND_SEEK_SECS: f32 = 15.0;

/// Minimum minute-hand distance from the live time when Ring starts.
pub const RING_START_MIN_MINUTES_AWAY: f32 = 25.0;
/// Maximum minute-hand distance on the dial (30 minutes = 180 degrees).
pub const RING_START_MAX_MINUTES_AWAY: f32 = 30.0;
/// Minimum hour-hand distance from the live time when Ring starts.
pub const RING_START_MIN_HOURS_AWAY: f32 = 1.8;
/// Maximum hour-hand distance from the live time when Ring starts.
pub const RING_START_MAX_HOURS_AWAY: f32 = 4.0;

/// Minute hand: eager dash, abrupt hesitation/backtrack, then commit.
/// Values are normalized progress along the shortest path to the target.
const MINUTE_PROGRESS: &[(f32, f32)] = &[
    (0.0, 0.0),
    (0.9, 0.0),
    (2.7, 0.68),
    (3.9, 0.62),
    (5.1, 0.65),
    (7.3, 0.985),
    (8.8, 1.0),
    (HAND_SEEK_SECS, 1.0),
];

/// Minute hand: absolute-degree offset around the live target. This is not
/// scaled by the alarm-to-now delta, so the false start and overshoot remain
/// visible when the alarm rings at (almost) the current time.
const MINUTE_OFFSET: &[(f32, f32)] = &[
    (0.0, 0.0),
    (0.45, 5.5),
    (0.85, 1.2),
    (1.3, -1.2),
    (1.75, 0.0),
    (2.5, 0.0),
    (3.1, 2.6),
    (3.8, 0.6),
    (4.4, -1.8),
    (5.1, -0.4),
    (5.8, 0.0),
    (7.4, 0.0),
    (8.8, 16.0),
    (9.9, -5.5),
    (10.9, 2.1),
    (11.75, -0.85),
    (12.45, 0.36),
    (13.05, -0.16),
    (13.55, 0.075),
    (13.95, -0.035),
    (14.3, 0.016),
    (14.55, -0.007),
    (14.75, 0.003),
    (HAND_SEEK_SECS, 0.0),
];

/// Hour hand: slower/reluctant follow with a smaller backtrack.
const HOUR_PROGRESS: &[(f32, f32)] = &[
    (0.0, 0.0),
    (1.2, 0.0),
    (3.3, 0.46),
    (4.7, 0.40),
    (6.4, 0.43),
    (8.2, 0.98),
    (9.6, 1.0),
    (HAND_SEEK_SECS, 1.0),
];

/// Hour hand: delayed false start and a lazier, smaller damped settle.
const HOUR_OFFSET: &[(f32, f32)] = &[
    (0.0, 0.0),
    (0.8, 0.0),
    (1.25, 2.2),
    (1.75, 0.4),
    (2.2, -0.25),
    (2.6, 0.0),
    (3.4, 0.0),
    (4.0, 1.3),
    (4.7, 0.3),
    (5.3, -0.8),
    (5.9, -0.2),
    (6.5, 0.0),
    (7.5, 0.0),
    (9.4, 7.0),
    (10.8, -2.2),
    (12.0, 0.8),
    (12.95, -0.3),
    (13.65, 0.12),
    (14.2, -0.05),
    (14.65, 0.02),
    (HAND_SEEK_SECS, 0.0),
];

/// Analog hand angles (degrees clockwise from 12) at a precise time of day.
pub fn hand_angles_at(hour: u8, minute: u8, seconds: f32) -> (f32, f32) {
    let total_minutes =
        (hour % 12) as f32 * 60.0 + minute as f32 + seconds.clamp(0.0, 59.999) / 60.0;
    (
        (total_minutes * 0.5).rem_euclid(360.0),
        (total_minutes * 6.0).rem_euclid(360.0),
    )
}

/// Signed shortest angular movement from `start` to `target`, in `[-180, 180)`.
pub fn shortest_angle_delta(target: f32, start: f32) -> f32 {
    ((target - start + 180.0).rem_euclid(360.0)) - 180.0
}

fn unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Random starting hand angles for a new Ring animation, constrained to be
/// at least 25 minutes away on the minute hand and between 1.8 and 4 hours
/// away on the hour hand from the live `wall` angles.
///
/// `hour_rand`, `minute_rand`, and `direction_rand` are uniform values in
/// `[0, 1)` supplied by the platform RNG.
pub fn random_ring_start(
    wall: (f32, f32),
    hour_rand: f32,
    minute_rand: f32,
    direction_rand: f32,
) -> (f32, f32) {
    let hours = RING_START_MIN_HOURS_AWAY
        + unit(hour_rand) * (RING_START_MAX_HOURS_AWAY - RING_START_MIN_HOURS_AWAY);
    let minutes = RING_START_MIN_MINUTES_AWAY
        + unit(minute_rand) * (RING_START_MAX_MINUTES_AWAY - RING_START_MIN_MINUTES_AWAY);
    let direction = if unit(direction_rand) < 0.5 {
        -1.0
    } else {
        1.0
    };
    let hour_offset = hours * 30.0;
    let minute_offset = minutes * 6.0;
    (
        (wall.0 + direction * hour_offset).rem_euclid(360.0),
        (wall.1 + direction * minute_offset).rem_euclid(360.0),
    )
}

/// Native helper that fills [`random_ring_start`] from the OS RNG.
#[cfg(feature = "native")]
pub fn random_ring_start_angles(wall: (f32, f32)) -> (f32, f32) {
    let mut bytes = [0u8; 12];
    let _ = getrandom::fill(&mut bytes);
    let unit_from = |chunk: &[u8]| -> f32 {
        let value = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        value as f32 / 4_294_967_296.0
    };
    random_ring_start(
        wall,
        unit_from(&bytes[0..4]),
        unit_from(&bytes[4..8]),
        unit_from(&bytes[8..12]),
    )
}

/// Samples a keyframe curve with smoothstep between keys (zero velocity at
/// each key, which gives the hesitant stop/start motion and exact endpoints).
fn smooth_sample(elapsed: f32, keys: &[(f32, f32)]) -> f32 {
    let Some(&(first_t, first_v)) = keys.first() else {
        return 0.0;
    };
    if elapsed <= first_t {
        return first_v;
    }
    let Some(&(last_t, last_v)) = keys.last() else {
        return first_v;
    };
    if elapsed >= last_t {
        return last_v;
    }
    for pair in keys.windows(2) {
        let (t0, v0) = pair[0];
        let (t1, v1) = pair[1];
        if elapsed <= t1 {
            let u = (elapsed - t0) / (t1 - t0);
            let eased = u * u * (3.0 - 2.0 * u);
            return v0 + (v1 - v0) * eased;
        }
    }
    last_v
}

/// Unwrapped hour/minute hand angles at `elapsed` seconds into the ring.
///
/// `start` is the hand angles at the alarm's set time and `target` is the
/// current live wall-clock angles. The returned angles are not normalized to
/// `[0, 360)` so overshoot can be observed by callers; they remodulo 360.
/// At and after [`HAND_SEEK_SECS`] both hands sit exactly on `target` for the
/// sampled frame, after which callers pass the updated live target each frame.
pub fn ring_hand_angles(elapsed: f32, start: (f32, f32), target: (f32, f32)) -> (f32, f32) {
    let elapsed = if elapsed.is_finite() {
        elapsed.clamp(0.0, HAND_SEEK_SECS)
    } else {
        0.0
    };
    let hour = start.0
        + shortest_angle_delta(target.0, start.0) * smooth_sample(elapsed, HOUR_PROGRESS)
        + smooth_sample(elapsed, HOUR_OFFSET);
    let minute = start.1
        + shortest_angle_delta(target.1, start.1) * smooth_sample(elapsed, MINUTE_PROGRESS)
        + smooth_sample(elapsed, MINUTE_OFFSET);
    (hour, minute)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn hand_angles_match_wall_clock() {
        let (hour, minute) = hand_angles_at(7, 30, 0.0);
        assert!(close(hour, 225.0));
        assert!(close(minute, 180.0));
        let (hour, minute) = hand_angles_at(12, 0, 30.0);
        assert!(close(hour, 0.25));
        assert!(close(minute, 3.0));
    }

    #[test]
    fn shortest_delta_wraps_across_twelve() {
        assert!(close(shortest_angle_delta(10.0, 350.0), 20.0));
        assert!(close(shortest_angle_delta(350.0, 10.0), -20.0));
    }

    #[test]
    fn ring_hands_start_at_alarm_and_settle_exactly_at_target() {
        let start = (225.0, 180.0);
        let target = (231.0, 188.0);
        let (hour, minute) = ring_hand_angles(0.0, start, target);
        assert!(close(hour, start.0));
        assert!(close(minute, start.1));

        let (hour, minute) = ring_hand_angles(HAND_SEEK_SECS, start, target);
        assert!(close(hour, target.0));
        assert!(close(minute, target.1));

        // Past the seek window the caller's current target is returned exactly.
        let later_target = (232.0, 189.0);
        let (hour, minute) = ring_hand_angles(42.0, start, later_target);
        assert!(close(hour, later_target.0));
        assert!(close(minute, later_target.1));
    }

    #[test]
    fn ring_hands_hesitate_and_backtrack_before_committing() {
        let start = (0.0, 0.0);
        let target = (90.0, 90.0);
        let (_, dash_minute) = ring_hand_angles(2.7, start, target);
        let (_, hesitate_minute) = ring_hand_angles(3.9, start, target);
        assert!(
            hesitate_minute < dash_minute - 1.0,
            "minute should visibly backtrack: {dash_minute} -> {hesitate_minute}"
        );
        let (dash_hour, _) = ring_hand_angles(3.3, start, target);
        let (hesitate_hour, _) = ring_hand_angles(4.7, start, target);
        assert!(
            hesitate_hour < dash_hour,
            "hour should hesitate too: {dash_hour} -> {hesitate_hour}"
        );
    }

    #[test]
    fn ring_hands_overshoot_and_oscillate_to_rest() {
        let start = (0.0, 0.0);
        let target = (0.0, 0.0);
        let (_, minute_peak) = ring_hand_angles(8.8, start, target);
        assert!(
            minute_peak > 12.0,
            "minute should sweep past target: {minute_peak}"
        );
        let (_, minute_back) = ring_hand_angles(9.9, start, target);
        assert!(
            minute_back < -4.0,
            "minute should swing back past target: {minute_back}"
        );
        let (_, minute_again) = ring_hand_angles(10.9, start, target);
        assert!(
            minute_again > 1.0,
            "minute should swing back again: {minute_again}"
        );

        let (hour_peak, _) = ring_hand_angles(9.4, start, target);
        assert!(hour_peak > 5.0, "hour should overshoot: {hour_peak}");
        let (hour_back, _) = ring_hand_angles(10.8, start, target);
        assert!(hour_back < -1.5, "hour should swing back: {hour_back}");

        // Both hands still settle smoothly to zero by the end of the window.
        let (hour_end, minute_end) = ring_hand_angles(14.95, start, target);
        assert!(hour_end.abs() < 0.05);
        assert!(minute_end.abs() < 0.05);
        let (hour_end, minute_end) = ring_hand_angles(HAND_SEEK_SECS, start, target);
        assert!(close(hour_end, 0.0));
        assert!(close(minute_end, 0.0));
    }

    #[test]
    fn ring_hands_move_visibly_even_when_start_equals_target() {
        let start = (180.0, 180.0);
        let target = (180.0, 180.0);
        let mut max_hour = 0.0f32;
        let mut max_minute = 0.0f32;
        for step in 0..=300 {
            let t = step as f32 * 0.05;
            let (hour, minute) = ring_hand_angles(t, start, target);
            assert!(hour.is_finite() && minute.is_finite());
            max_hour = max_hour.max((hour - target.0).abs());
            max_minute = max_minute.max((minute - target.1).abs());
        }
        assert!(
            max_minute > 12.0,
            "minute overshoot too small: {max_minute}"
        );
        assert!(max_hour > 5.0, "hour overshoot too small: {max_hour}");
    }

    fn assert_random_start_is_far_from(wall: (f32, f32), start: (f32, f32)) {
        let minute_delta = shortest_angle_delta(start.1, wall.1).abs();
        let hour_delta = shortest_angle_delta(start.0, wall.0).abs();
        assert!(
            minute_delta >= RING_START_MIN_MINUTES_AWAY * 6.0 - 1e-2,
            "minute hand only {minute_delta} degrees from current time"
        );
        assert!(
            minute_delta <= RING_START_MAX_MINUTES_AWAY * 6.0 + 1e-2,
            "minute hand unexpectedly far: {minute_delta} degrees"
        );
        assert!(
            hour_delta >= RING_START_MIN_HOURS_AWAY * 30.0 - 1e-2,
            "hour hand only {hour_delta} degrees from current time"
        );
        assert!(
            hour_delta <= RING_START_MAX_HOURS_AWAY * 30.0 + 1e-2,
            "hour hand too far: {hour_delta} degrees"
        );
    }

    #[test]
    fn random_ring_start_respects_minimum_distance_and_direction() {
        let wall = (123.4, 234.5);
        for hour_rand in [0.0, 0.25, 0.5, 0.75, 0.999, 1.0] {
            for minute_rand in [0.0, 0.5, 0.999, 1.0] {
                for direction_rand in [0.0, 0.25, 0.5, 0.99] {
                    let start = random_ring_start(wall, hour_rand, minute_rand, direction_rand);
                    assert_random_start_is_far_from(wall, start);
                }
            }
        }

        // Direction picks either side of the dial.
        let forward = random_ring_start(wall, 0.5, 0.2, 0.75);
        let backward = random_ring_start(wall, 0.5, 0.2, 0.25);
        assert!(shortest_angle_delta(forward.1, wall.1) > 0.0);
        assert!(shortest_angle_delta(backward.1, wall.1) < 0.0);
        assert!(shortest_angle_delta(forward.0, wall.0) > 0.0);
        assert!(shortest_angle_delta(backward.0, wall.0) < 0.0);
    }

    #[cfg(feature = "native")]
    #[test]
    fn native_random_ring_start_angles_are_constrained() {
        let wall = (17.5, 305.0);
        for _ in 0..32 {
            let start = random_ring_start_angles(wall);
            assert_random_start_is_far_from(wall, start);
        }
    }

    #[test]
    fn ring_hands_leave_from_the_random_start_angles() {
        let wall = (231.0, 188.0);
        let start = random_ring_start(wall, 0.5, 0.3, 0.8);
        let (hour, minute) = ring_hand_angles(0.0, start, wall);
        assert!(close(hour, start.0));
        assert!(close(minute, start.1));
    }

    #[test]
    fn ring_hands_follow_shortest_path_without_angle_jumps() {
        let start = (10.0, 10.0);
        let target = (350.0, 350.0);
        // Shortest path is -20 degrees, not +340.
        let (hour, minute) = ring_hand_angles(8.8, start, target);
        assert!(hour < 20.0, "hour took the long way: {hour}");
        assert!(minute < 20.0, "minute took the long way: {minute}");

        let mut prev = ring_hand_angles(0.0, start, target);
        for step in 1..=1500 {
            let t = step as f32 * 0.01;
            let next = ring_hand_angles(t, start, target);
            assert!(next.0.is_finite() && next.1.is_finite());
            assert!(
                (next.0 - prev.0).abs() < 2.0 && (next.1 - prev.1).abs() < 2.0,
                "angle jump at {t}s: {prev:?} -> {next:?}"
            );
            prev = next;
        }
    }
}
