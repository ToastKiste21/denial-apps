//! What the phone took from its battery since it was unplugged, from the
//! book Phonewave's battery-statsd keeps: a line for each hour and state in
//! `/var/lib/battery-stats/hours.jsonl`, the hours not over yet in
//! `/run/battery-stats/open.json`. What flows at one moment says nothing of
//! how long the battery lasts: it is ten times as much with the screen on.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde_json::Value;

const CLOSED: &str = "/var/lib/battery-stats/hours.jsonl";
const OPEN: &str = "/run/battery-stats/open.json";
const HOUR: i64 = 3600;
/// The mean is of at least this long: less is only what one does right now.
const LEAST: f64 = 1800.0;
/// And of no more than the last day, as habits change.
const LOOK_BACK: i64 = 24 * HOUR;
/// More than a day of the book, of whose lines each is a few hundred bytes.
const TAIL: u64 = 256 << 10;

/// Mean watts since the charger was pulled; None without a book, or while
/// it says too little.
pub fn since_unplugged() -> Option<f64> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    mean(
        &tail(Path::new(CLOSED)).unwrap_or_default(),
        &std::fs::read_to_string(OPEN).unwrap_or_default(),
        now,
    )
}

/// The file's last lines. The first of them may be cut: it does not parse.
fn tail(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(TAIL)))?;
    let mut bytes = Vec::new();
    file.take(TAIL).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn mean(closed: &str, open: &str, now: i64) -> Option<f64> {
    let parts: Vec<Value> = closed
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .chain(match serde_json::from_str(open) {
            Ok(Value::Array(open)) => open,
            _ => Vec::new(),
        })
        .collect();
    let hour = |part: &Value| part["hour"].as_i64().filter(|&hour| hour <= now);
    let newest = parts.iter().filter_map(hour).max()?;
    // Nobody keeps the book any more.
    if newest < now - 2 * HOUR {
        return None;
    }
    let charged = parts
        .iter()
        .filter(|part| part["state"] == "charging")
        .filter_map(hour)
        .max();
    let from = charged.unwrap_or(i64::MIN).max(now - LOOK_BACK);
    let (seconds, wh) = parts
        .iter()
        .filter(|part| part["state"] != "charging" && hour(part).is_some_and(|hour| hour >= from))
        .filter_map(|part| Some((part["seconds"].as_f64()?, part["wh"].as_f64()?)))
        .filter(|(seconds, wh)| *seconds >= 0.0 && *wh >= 0.0)
        .fold((0.0, 0.0), |sum, part| (sum.0 + part.0, sum.1 + part.1));
    (seconds >= LEAST && wh > 0.0).then(|| wh * 3600.0 / seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_798_250_000;

    fn part(hours_ago: i64, state: &str, seconds: f64, watts: f64) -> String {
        let hour = (NOW / HOUR - hours_ago) * HOUR;
        let wh = watts * seconds / 3600.0;
        format!(r#"{{"hour":{hour},"state":"{state}","build":"7","seconds":{seconds},"wh":{wh}}}"#)
    }

    #[test]
    fn the_mean_starts_where_the_charger_was_pulled() {
        let closed = [
            part(5, "screen-on", 3600.0, 9.0),
            part(3, "charging", 3000.0, 15.0),
            part(3, "screen-off", 600.0, 0.35),
            part(2, "screen-off", 3600.0, 0.35),
            // Cut short by a crash.
            r#"{"hour":17982"#.to_owned(),
        ]
        .join("\n");
        let open = format!("[{}]", part(0, "asleep", 900.0, 0.35));
        let watts = mean(&closed, &open, NOW).unwrap();
        assert!((watts - 0.35).abs() < 1e-9, "{watts}");
    }

    #[test]
    fn too_little_or_too_old_says_nothing() {
        assert_eq!(mean("", "", NOW), None);
        assert_eq!(mean("no json", "{}", NOW), None);
        let short = format!("[{}]", part(0, "screen-on", 1700.0, 2.0));
        assert_eq!(mean("", &short, NOW), None);
        let old = part(4, "screen-off", 3600.0, 0.35);
        assert_eq!(mean(&old, "", NOW), None);
        // Just unplugged: the hour before counts no more.
        let closed = part(2, "screen-off", 3600.0, 0.35);
        let open = format!(
            "[{},{}]",
            part(0, "charging", 600.0, 9.0),
            part(0, "screen-on", 300.0, 2.0)
        );
        assert_eq!(mean(&closed, &open, NOW), None);
    }
}
