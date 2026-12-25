//! Alarm occurrence calculations, earliest wake selection, and time formatting.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use denial_look::words::{fill, numeral, tr};

use crate::model::{Alarm, TimerEntry, WeekdaySet};
use crate::tz::{self, LocalDateTime};

/// How long an alarm or timer rings before it counts as missed. One that
/// comes to light this late, after a restart or a change of the clock, still
/// rings: it would be ringing had nothing come between.
pub const RING_SECS: i64 = 15 * 60;
/// How far back a missed alarm is worth a word: a little over a week, for
/// the alarms of one weekday.
pub const MISSED_SECS: i64 = 8 * 24 * 3600;

/// Current UTC Unix timestamp in seconds.
pub fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Current UTC Unix timestamp in milliseconds.
pub fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Computes the next UTC epoch second at which `alarm` should ring, using the
/// system local timezone. Includes active snooze deadlines.
pub fn next_alarm_fire(alarm: &Alarm, now_epoch: i64) -> Option<i64> {
    next_alarm_fire_with(alarm, now_epoch, tz::local_datetime, tz::local_to_epoch)
}

/// Computes the next regular (non-snoozed) UTC epoch second for `alarm` if enabled.
pub fn next_regular_fire(alarm: &Alarm, now_epoch: i64) -> Option<i64> {
    if !alarm.enabled {
        return None;
    }
    next_regular_fire_with(alarm, now_epoch, tz::local_datetime, tz::local_to_epoch)
}

/// Generic version parameterized by timezone conversion functions for deterministic
/// unit testing across DST and midnight boundaries.
pub fn next_alarm_fire_with<FNow, FToEpoch>(
    alarm: &Alarm,
    now_epoch: i64,
    to_local: FNow,
    to_epoch: FToEpoch,
) -> Option<i64>
where
    FNow: Fn(i64) -> LocalDateTime,
    FToEpoch: Fn(i32, u8, u8, u8, u8, u8) -> i64,
{
    let snooze = alarm.snoozed_until.filter(|&ts| ts > now_epoch);
    let regular = if alarm.enabled {
        next_regular_fire_with(alarm, now_epoch, to_local, to_epoch)
    } else {
        None
    };
    match (snooze, regular) {
        (Some(s), Some(r)) => Some(s.min(r)),
        (Some(s), None) => Some(s),
        (None, Some(r)) => Some(r),
        (None, None) => None,
    }
}

fn next_regular_fire_with<FNow, FToEpoch>(
    alarm: &Alarm,
    now_epoch: i64,
    to_local: FNow,
    to_epoch: FToEpoch,
) -> Option<i64>
where
    FNow: Fn(i64) -> LocalDateTime,
    FToEpoch: Fn(i32, u8, u8, u8, u8, u8) -> i64,
{
    let now_local = to_local(now_epoch);
    let base_days = now_local.date_days();
    let repeat = WeekdaySet::new(alarm.days);

    // Search today through 8 days ahead (handles repeating on the same weekday
    // next week as well as DST edge cases).
    for offset_days in 0..=8i64 {
        let day_num = base_days + offset_days;
        let (year, month, day) = tz::civil_from_days(day_num);
        let weekday_mon0 = (day_num + 3).rem_euclid(7) as u8;
        if !repeat.is_empty() && !repeat.contains(weekday_mon0) {
            continue;
        }
        let candidate = to_epoch(year, month as u8, day as u8, alarm.hour, alarm.minute, 0);
        if candidate > now_epoch {
            return Some(candidate);
        }
    }
    None
}

/// What an alarm is to do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    /// Nothing, until its next time.
    No,
    /// Ring, for this time.
    Ring(i64),
    /// This time passed while nothing could ring.
    Missed(i64),
    /// It was last dealt with too long ago to say what became of it.
    Forgotten,
}

/// What `alarm` is to do at `now`, by the times that passed since it was
/// last dealt with, using the system's local timezone.
pub fn alarm_due(alarm: &Alarm, now: i64) -> Due {
    alarm_due_with(alarm, now, tz::local_datetime, tz::local_to_epoch)
}

/// `alarm_due` in any timezone, for the tests.
pub fn alarm_due_with<FNow, FToEpoch>(
    alarm: &Alarm,
    now: i64,
    to_local: FNow,
    to_epoch: FToEpoch,
) -> Due
where
    FNow: Fn(i64) -> LocalDateTime,
    FToEpoch: Fn(i32, u8, u8, u8, u8, u8) -> i64,
{
    let snooze = alarm.snoozed_until.filter(|&snooze| snooze <= now);
    if let Some(snooze) = snooze.filter(|snooze| now - snooze < RING_SECS) {
        return Due::Ring(snooze);
    }
    let passed_since = |from: i64| {
        next_regular_fire_with(alarm, from, &to_local, &to_epoch)
            .filter(|&time| alarm.enabled && time <= now)
    };
    let since = alarm.handled_until.min(now);
    if let Some(time) = passed_since(since.max(now - RING_SECS)) {
        return Due::Ring(time);
    }
    if let Some(snooze) = snooze {
        return Due::Missed(snooze);
    }
    if alarm.enabled && now - since > MISSED_SECS {
        return Due::Forgotten;
    }
    passed_since(since).map_or(Due::No, Due::Missed)
}

/// Finds the soonest upcoming alarm `(alarm_id, epoch_secs)` across `alarms`.
pub fn next_upcoming_alarm(alarms: &[Alarm], now_epoch: i64) -> Option<(String, i64)> {
    alarms
        .iter()
        .filter_map(|alarm| next_alarm_fire(alarm, now_epoch).map(|ts| (alarm.id.clone(), ts)))
        .min_by_key(|(_, ts)| *ts)
}

/// Earliest UTC Unix second that should wake the system from `s2idle`, covering
/// both active/snoozed alarms and running countdown timers.
pub fn earliest_wake_epoch(alarms: &[Alarm], timers: &[TimerEntry], now_epoch: i64) -> Option<i64> {
    let alarm_ts = alarms
        .iter()
        .filter_map(|alarm| next_alarm_fire(alarm, now_epoch))
        .min();
    let timer_ts = timers
        .iter()
        .filter(|t| t.running)
        .filter_map(|t| t.end_epoch_ms)
        .map(|ms| ms.div_euclid(1000))
        .filter(|&ts| ts > now_epoch)
        .min();
    match (alarm_ts, timer_ts) {
        (Some(a), Some(t)) => Some(a.min(t)),
        (Some(a), None) => Some(a),
        (None, Some(t)) => Some(t),
        (None, None) => None,
    }
}

/// Formats `hour:minute` in 24-hour (`"07:05"`) or 12-hour (`"7:05 AM"`).
pub fn format_time(hour: u8, minute: u8, twenty_four: bool) -> String {
    let hour = hour % 24;
    let minute = minute % 60;
    if twenty_four {
        format!("{hour:02}:{minute:02}")
    } else {
        let (h12, suffix) = to_12h(hour);
        format!("{h12}:{minute:02} {suffix}")
    }
}

/// Splits `hour` (0..=23) into `(1..=12, "AM" | "PM")`.
pub const fn to_12h(hour: u8) -> (u8, &'static str) {
    let h = hour % 24;
    let suffix = if h < 12 { "AM" } else { "PM" };
    let h12 = match h % 12 {
        0 => 12,
        v => v,
    };
    (h12, suffix)
}

/// Formats `hour:minute:second` in 24-hour (`"07:05:09"`) or 12-hour (`"7:05:09 AM"`).
pub fn format_time_with_seconds(hour: u8, minute: u8, second: u8, twenty_four: bool) -> String {
    let hour = hour % 24;
    let minute = minute % 60;
    let second = second % 60;
    if twenty_four {
        format!("{hour:02}:{minute:02}:{second:02}")
    } else {
        let (h12, suffix) = to_12h(hour);
        format!("{h12}:{minute:02}:{second:02} {suffix}")
    }
}

/// Formats remaining time until an alarm (e.g. `"in 7h 14m"`, `"in 42 min"`),
/// as the app's language writes it.
pub fn format_countdown(delta_secs: i64) -> String {
    if delta_secs <= 0 {
        return tr("now").to_owned();
    }
    if delta_secs < 60 {
        return tr("in less than a minute").to_owned();
    }
    // A started minute counts whole, so an alarm set 1 min from now reads
    // "in 1 min" until it is less than that.
    let total_mins = (delta_secs + 59) / 60;
    let days = total_mins / (24 * 60);
    let hours = (total_mins % (24 * 60)) / 60;
    let (days_text, hours_text, min_text) = (
        days.to_string(),
        hours.to_string(),
        (total_mins % 60).to_string(),
    );
    let values = [
        ("days", days_text.as_str()),
        ("hours", hours_text.as_str()),
        ("min", min_text.as_str()),
    ];
    // One day has a sentence of its own: `fill`'s form for one could not
    // tell it from one hour.
    let sentence = match (days, hours, total_mins % 60) {
        (0, 0, _) => "in {min} min",
        (0, _, 0) => "in {hours}h",
        (0, _, _) => "in {hours}h {min}m",
        (1, 1.., _) => "in 1d {hours}h",
        (_, 0, _) => return fill("in {days}d", &values[..1]),
        _ => "in {days}d {hours}h",
    };
    fill(sentence, &values)
}

/// Formats a timer duration in milliseconds (`"05:00"` or `"1:05:30"`).
pub fn format_duration_ms(ms: u64) -> String {
    let total_secs = ms.div_ceil(1000);
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

/// Formats a stopwatch elapsed duration in milliseconds (`"01:23.45"` or
/// `"1:01:23.45"`), in German with a comma.
pub fn format_stopwatch_ms(ms: u64) -> String {
    let centis = (ms / 10) % 100;
    let total_secs = ms / 1000;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    numeral(if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}.{centis:02}")
    } else {
        format!("{mins:02}:{secs:02}.{centis:02}")
    })
}

/// Reads Denial's `localization.twentyFourHourClock` setting (defaults to true).
pub fn read_twenty_four_hour_clock() -> bool {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("denial/settings.json"));
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|dir| dir.join("denial/settings.json"));
    for path in [runtime, config].into_iter().flatten() {
        if let Ok(bytes) = std::fs::read(path)
            && let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes)
            && let Some(flag) = json["localization"]["twentyFourHourClock"].as_bool()
        {
            return flag;
        }
    }
    true
}

/// Reads Denial's `sound.vibration` / `sound.vibrationStrength` settings (0..=200).
pub fn read_vibration_strength() -> u8 {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("denial/settings.json"));
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|dir| dir.join("denial/settings.json"));
    for path in [runtime, config].into_iter().flatten() {
        if let Ok(bytes) = std::fs::read(path)
            && let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes)
        {
            let sound = &json["sound"];
            if sound["vibration"].as_bool() == Some(false) {
                return 0;
            }
            if let Some(strength) = sound["vibrationStrength"].as_f64()
                && strength.is_finite()
            {
                return (strength.clamp(0.0, 2.0) * 100.0).round() as u8;
            }
            return 100;
        }
    }
    100
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tz::{datetime_with_offset, days_from_civil};

    fn utc_local(epoch: i64) -> LocalDateTime {
        datetime_with_offset(epoch, 0, false)
    }

    fn utc_epoch(y: i32, m: u8, d: u8, h: u8, min: u8, s: u8) -> i64 {
        days_from_civil(y, m as u32, d as u32) * 86_400
            + i64::from(h) * 3600
            + i64::from(min) * 60
            + i64::from(s)
    }

    #[test]
    fn oneshot_alarm_fires_today_or_tomorrow() {
        // 2026-12-22 10:00:00 UTC (Tuesday)
        let now = utc_epoch(2026, 12, 22, 10, 0, 0);

        let later_today = Alarm::new("1".into(), 14, 30);
        assert_eq!(
            next_alarm_fire_with(&later_today, now, utc_local, utc_epoch),
            Some(utc_epoch(2026, 12, 22, 14, 30, 0))
        );

        let already_passed = Alarm::new("2".into(), 7, 0);
        assert_eq!(
            next_alarm_fire_with(&already_passed, now, utc_local, utc_epoch),
            Some(utc_epoch(2026, 12, 23, 7, 0, 0))
        );

        // Exact current second must roll to tomorrow so we never double-fire.
        let exact_now = Alarm::new("3".into(), 10, 0);
        assert_eq!(
            next_alarm_fire_with(&exact_now, now, utc_local, utc_epoch),
            Some(utc_epoch(2026, 12, 23, 10, 0, 0))
        );
    }

    #[test]
    fn repeating_alarm_picks_matching_weekday() {
        // 2026-12-22 is Tuesday (weekday_mon0 = 1), 10:00 UTC.
        let now = utc_epoch(2026, 12, 22, 10, 0, 0);
        let mut alarm = Alarm::new("1".into(), 7, 0);
        // Monday (bit 0) and Friday (bit 4).
        alarm.days = (1 << 0) | (1 << 4);
        // Next matching is Friday 2026-12-25 07:00.
        assert_eq!(
            next_alarm_fire_with(&alarm, now, utc_local, utc_epoch),
            Some(utc_epoch(2026, 12, 25, 7, 0, 0))
        );

        // If only Tuesday and already passed at 10:00, next is next Tuesday Dec 29.
        alarm.days = 1 << 1;
        assert_eq!(
            next_alarm_fire_with(&alarm, now, utc_local, utc_epoch),
            Some(utc_epoch(2026, 12, 29, 7, 0, 0))
        );
    }

    /// Every day for a year, an alarm rings once and at its time, also in the
    /// two nights the clocks change.
    #[test]
    fn daily_alarm_rings_once_a_day_over_the_clock_changes() {
        let berlin = |epoch| tz::zone_datetime("Europe/Berlin", epoch);
        let to_epoch = |y, m, d, h, min, s| tz::civil_to_epoch(berlin, y, m, d, h, min, s);
        let start = utc_epoch(2026, 6, 1, 0, 0, 0);
        if berlin(start).utc_offset_secs != 7200 {
            return; // No timezone data here.
        }
        for (hour, minute) in [(2u8, 30u8), (7, 0)] {
            let mut alarm = Alarm::new("1".into(), hour, minute);
            alarm.days = WeekdaySet::EVERY_DAY.0;
            let mut last = start;
            let mut odd = Vec::new();
            for day in 1..=365 {
                let next = next_alarm_fire_with(&alarm, last, berlin, to_epoch).unwrap();
                let shown = berlin(next);
                assert_eq!(shown.date_days(), berlin(start).date_days() + day - 1);
                if (shown.hour, shown.minute) != (hour, minute) {
                    odd.push(format_time(shown.hour, shown.minute, true));
                }
                last = next;
            }
            // Only the time the clocks leave out in March moves.
            let expected: &[&str] = if hour == 2 { &["03:30"] } else { &[] };
            assert_eq!(odd, expected);
        }
    }

    #[test]
    fn snoozed_alarm_takes_precedence() {
        let now = utc_epoch(2026, 12, 22, 7, 0, 0);
        let mut alarm = Alarm::new("1".into(), 7, 0);
        alarm.snoozed_until = Some(now + 540);
        assert_eq!(
            next_alarm_fire_with(&alarm, now, utc_local, utc_epoch),
            Some(now + 540)
        );

        // Disabled alarm with active snooze still fires its snooze.
        alarm.enabled = false;
        assert_eq!(
            next_alarm_fire_with(&alarm, now, utc_local, utc_epoch),
            Some(now + 540)
        );
    }

    #[test]
    fn alarm_that_came_while_nothing_ran_rings_or_is_missed() {
        let due = |alarm: &Alarm, now| alarm_due_with(alarm, now, utc_local, utc_epoch);
        let set = utc_epoch(2026, 12, 21, 22, 0, 0);
        let seven = utc_epoch(2026, 12, 22, 7, 0, 0);
        let mut alarm = Alarm::new("1".into(), 7, 0);
        alarm.handled_until = set;
        assert_eq!(due(&alarm, seven - 1), Due::No);
        assert_eq!(due(&alarm, seven), Due::Ring(seven));
        // The phone was off at seven and came up within the quarter hour.
        assert_eq!(due(&alarm, seven + 600), Due::Ring(seven));
        assert_eq!(due(&alarm, seven + 2 * 3600), Due::Missed(seven));
        // It rang: not again before tomorrow, whatever restarts.
        alarm.handled_until = seven;
        assert_eq!(due(&alarm, seven + 60), Due::No);
        assert_eq!(due(&alarm, seven + 86_400), Due::Ring(seven + 86_400));
        // Set at three past seven, for tomorrow.
        alarm.handled_until = seven + 180;
        assert_eq!(due(&alarm, seven + 181), Due::No);
        // An older one, missed and never dealt with, still rings today.
        alarm.handled_until = set - 86_400;
        assert_eq!(due(&alarm, seven), Due::Ring(seven));
        // Off for weeks: nobody waits for that alarm any more.
        assert_eq!(due(&alarm, seven + 30 * 86_400 + 3600), Due::Forgotten);
        // Handled in a future the clock has left again: no alarm of the past.
        alarm.handled_until = seven + 86_400;
        assert_eq!(due(&alarm, seven - 3600), Due::No);
        alarm.enabled = false;
        assert_eq!(due(&alarm, seven + 86_400), Due::No);
    }

    #[test]
    fn alarm_of_one_weekday_rings_every_week() {
        let mut alarm = Alarm::new("1".into(), 7, 0);
        alarm.days = 1 << 1; // Tuesday
        let first = utc_epoch(2026, 12, 22, 7, 0, 0);
        for week in 0..4 {
            let time = first + week * 7 * 86_400;
            alarm.handled_until = time - 7 * 86_400;
            assert_eq!(
                alarm_due_with(&alarm, time, utc_local, utc_epoch),
                Due::Ring(time)
            );
        }
    }

    #[test]
    fn snooze_rings_late_or_is_missed() {
        let due = |alarm: &Alarm, now| alarm_due_with(alarm, now, utc_local, utc_epoch);
        let seven = utc_epoch(2026, 12, 22, 7, 0, 0);
        let mut alarm = Alarm::new("1".into(), 7, 0);
        alarm.handled_until = seven;
        alarm.snoozed_until = Some(seven + 540);
        assert_eq!(due(&alarm, seven + 539), Due::No);
        assert_eq!(due(&alarm, seven + 540), Due::Ring(seven + 540));
        assert_eq!(due(&alarm, seven + 1200), Due::Ring(seven + 540));
        assert_eq!(due(&alarm, seven + 3600), Due::Missed(seven + 540));
        // A missed snooze does not hold up the next morning.
        let next = seven + 86_400;
        assert_eq!(due(&alarm, next), Due::Ring(next));
    }

    /// The phone flies: an alarm rings at its time on the new clock, and one
    /// that time skips is missed, not silent.
    #[test]
    fn timezone_change_moves_the_alarm() {
        let zone = |hours: i32| move |epoch| datetime_with_offset(epoch, hours * 3600, false);
        let to_epoch = |hours: i32| {
            move |y, m, d, h, min, s| tz::civil_to_epoch(zone(hours), y, m, d, h, min, s)
        };
        let set = utc_epoch(2026, 12, 21, 21, 0, 0);
        let mut alarm = Alarm::new("1".into(), 7, 0);
        alarm.handled_until = set;
        // In Berlin at 06:00 UTC, in London an hour later.
        let berlin = utc_epoch(2026, 12, 22, 6, 0, 0);
        let due =
            |alarm: &Alarm, now, hours| alarm_due_with(alarm, now, zone(hours), to_epoch(hours));
        assert_eq!(due(&alarm, berlin, 1), Due::Ring(berlin));
        assert_eq!(due(&alarm, berlin, 0), Due::No);
        assert_eq!(due(&alarm, berlin + 3600, 0), Due::Ring(berlin + 3600));
        // At 05:30 UTC on to Helsinki, where it is 07:30.
        assert_eq!(due(&alarm, berlin - 1800, 2), Due::Missed(berlin - 3600));
        assert_eq!(due(&alarm, berlin - 3000, 2), Due::Ring(berlin - 3600));
    }

    #[test]
    fn formatting_helpers() {
        assert_eq!(format_time(0, 5, true), "00:05");
        assert_eq!(format_time(0, 5, false), "12:05 AM");
        assert_eq!(format_time(13, 45, false), "1:45 PM");
        assert_eq!(format_countdown(30), "in less than a minute");
        assert_eq!(format_countdown(60), "in 1 min");
        assert_eq!(format_countdown(3600 * 7 + 60 * 14), "in 7h 14m");
        assert_eq!(format_duration_ms(300_000), "05:00");
        assert_eq!(format_duration_ms(3_665_000), "1:01:05");
        assert_eq!(format_stopwatch_ms(83_450), "01:23.45");
    }
}
