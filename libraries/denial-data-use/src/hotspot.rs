//! The phone's hotspot, for as long as nobody uses it: it holds the Wi-Fi
//! radio awake and keeps the phone off its own network, so
//! `denial-data-use`, which counts its guests' data anyway, switches it off
//! once no device has been on it for the time the user chose in Settings.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// The UUID of the hotspot's saved connection in NetworkManager, the same on
/// every phone. The shell's tile looks for it, so it never changes.
pub const UUID: &str = "9be0f6ac-9b3e-4512-a1ef-4696351a993e";

/// How long the hotspot stays on without a guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rest {
    /// Minutes; None for as long as it takes.
    pub minutes: Option<u32>,
}

impl Default for Rest {
    fn default() -> Self {
        Rest { minutes: Some(10) }
    }
}

impl Rest {
    pub fn load() -> Self {
        super::load("hotspot.json")
    }

    pub fn save(&self) -> std::io::Result<()> {
        super::save("hotspot.json", self)
    }

    /// A file with a zero in it does not switch a hotspot off at once.
    fn time(self) -> Option<Duration> {
        (self.minutes).map(|minutes| Duration::from_secs(u64::from(minutes.max(1)) * 60))
    }
}

/// How long the hotspot has had no guest.
#[derive(Debug, Default)]
pub struct Idle {
    /// NetworkManager's name for the hotspot as it runs, and since when it
    /// has been without a guest: another run counts anew.
    since: Option<(String, Instant)>,
}

impl Idle {
    /// Takes the `guests` on the hotspot that runs as `active`, counted
    /// `now`. True once there was none for as long as `rest` says. What
    /// could not be counted may be a guest.
    pub fn over(&mut self, active: &str, guests: Option<usize>, rest: Rest, now: Instant) -> bool {
        if guests != Some(0) {
            self.since = None;
            return false;
        }
        let since = match &self.since {
            Some((run, since)) if run == active => *since,
            _ => {
                self.since = Some((active.to_owned(), now));
                now
            }
        };
        rest.time()
            .is_some_and(|time| now.saturating_duration_since(since) >= time)
    }
}

/// How many devices are on the hotspot, as the driver tells `iw`; None when
/// either does not say. Blocks.
pub fn guests(interface: &str) -> Option<usize> {
    if interface.is_empty() {
        return None;
    }
    let output = std::process::Command::new("iw")
        .args(["dev", interface, "station", "dump"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    (output.status.success()).then(|| stations(&String::from_utf8_lossy(&output.stdout)))
}

/// The stations in what `iw dev … station dump` prints.
fn stations(dump: &str) -> usize {
    dump.lines()
        .filter(|line| line.starts_with("Station "))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn ten_minutes_without_a_guest_are_enough() {
        let start = Instant::now();
        let mut idle = Idle::default();
        let mut over =
            |guests, minute: u32| idle.over("/1", guests, Rest::default(), start + MINUTE * minute);
        assert!(!over(Some(0), 0));
        assert!(!over(Some(0), 9));
        // One came and went: the time begins with the last one gone.
        assert!(!over(Some(1), 9));
        assert!(!over(Some(0), 12));
        assert!(!over(Some(0), 21));
        assert!(over(Some(0), 22));
    }

    #[test]
    fn what_cannot_be_counted_stays_on() {
        let start = Instant::now();
        let mut idle = Idle::default();
        let mut over =
            |guests, minute: u32| idle.over("/1", guests, Rest::default(), start + MINUTE * minute);
        assert!(!over(None, 0));
        assert!(!over(None, 60));
        assert!(!over(Some(0), 61));
        assert!(!over(None, 70));
        assert!(!over(Some(0), 72));
        assert!(over(Some(0), 82));
    }

    #[test]
    fn a_new_run_and_never_count_anew() {
        let start = Instant::now();
        let mut idle = Idle::default();
        let never = Rest { minutes: None };
        assert!(!idle.over("/1", Some(0), never, start));
        assert!(!idle.over("/1", Some(0), never, start + MINUTE * 600));
        // Switched on again by the user.
        assert!(!idle.over("/2", Some(0), Rest::default(), start + MINUTE * 601));
        assert!(idle.over("/2", Some(0), Rest::default(), start + MINUTE * 611));
    }

    #[test]
    fn ten_minutes_unless_chosen_otherwise() {
        let read = |text| serde_json::from_str::<Rest>(text).unwrap();
        assert_eq!(read("{}").minutes, Some(10));
        assert_eq!(read(r#"{"minutes":null}"#).minutes, None);
        assert_eq!(read(r#"{"minutes":0}"#).time(), Some(MINUTE));
    }

    #[test]
    fn stations_are_counted_from_iw() {
        let dump = "Station 02:00:00:00:00:01 (on wlan0)\n\tinactive time:\t30 ms\n\
                    Station 02:00:00:00:00:02 (on wlan0)\n\trx bytes:\t1\n";
        assert_eq!(stations(dump), 2);
        assert_eq!(stations(""), 0);
    }
}
