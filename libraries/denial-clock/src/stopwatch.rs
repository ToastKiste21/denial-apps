//! The stopwatch as Clock keeps it on disk, so that it runs on while the
//! window is closed, asleep or not, and over a restart of the device.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::dbus::{state_path, write_file};
use crate::schedule::now_epoch_ms;

/// A moment, by the clock that nobody sets and by the one that outlives a
/// restart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moment {
    /// Which boot `boot_ms` counts from.
    boot: String,
    boot_ms: i64,
    epoch_ms: i64,
}

impl Moment {
    pub fn now() -> Self {
        let mut time = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: time is a valid timespec on the stack.
        unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut time) };
        // Asked for on every frame, and the same for all of them.
        static BOOT: LazyLock<String> = LazyLock::new(|| {
            std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
                .map(|id| id.trim().to_owned())
                .unwrap_or_default()
        });
        Self {
            boot: BOOT.clone(),
            boot_ms: time.tv_sec * 1000 + time.tv_nsec / 1_000_000,
            epoch_ms: now_epoch_ms(),
        }
    }

    /// Milliseconds since `earlier`.
    pub fn since(&self, earlier: &Self) -> u64 {
        let passed = if self.boot == earlier.boot {
            self.boot_ms - earlier.boot_ms
        } else {
            self.epoch_ms - earlier.epoch_ms
        };
        passed.max(0) as u64
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stopwatch {
    /// What it had counted when it last started or stopped.
    pub counted_ms: u64,
    /// When it started, while it runs.
    pub started: Option<Moment>,
    /// How long each lap took, the newest first.
    pub laps: Vec<u64>,
}

impl Stopwatch {
    pub fn elapsed_ms(&self, now: &Moment) -> u64 {
        let running = self.started.as_ref().map_or(0, |since| now.since(since));
        self.counted_ms.saturating_add(running)
    }

    pub fn is_reset(&self) -> bool {
        *self == Self::default()
    }

    pub fn start_or_stop(&mut self, now: Moment) {
        self.counted_ms = self.elapsed_ms(&now);
        self.started = match self.started {
            Some(_) => None,
            None => Some(now),
        };
    }

    /// Ends a lap: how long it took and what the stopwatch shows.
    pub fn lap(&mut self, now: &Moment) -> (u64, u64) {
        let total = self.elapsed_ms(now);
        let lap = total.saturating_sub(self.laps.iter().sum());
        self.laps.insert(0, lap);
        (lap, total)
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_file(path, &serde_json::to_vec(self)?)
    }
}

/// Beside the alarms: `stopwatch.json`.
pub fn stopwatch_path() -> PathBuf {
    state_path().with_file_name("stopwatch.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(boot: &str, boot_ms: i64, epoch_ms: i64) -> Moment {
        Moment {
            boot: boot.into(),
            boot_ms,
            epoch_ms,
        }
    }

    #[test]
    fn counts_across_stops_laps_and_restarts() {
        let mut watch = Stopwatch::default();
        watch.start_or_stop(at("a", 1_000, 50_000));
        assert_eq!(watch.lap(&at("a", 4_000, 53_000)), (3_000, 3_000));
        // Somebody sets the clock an hour ahead: it does not count that.
        assert_eq!(
            watch.lap(&at("a", 9_000, 58_000 + 3_600_000)),
            (5_000, 8_000)
        );
        // Closed and opened again.
        let path = std::env::temp_dir().join(format!("clock-stopwatch-{}", std::process::id()));
        watch.save(&path).unwrap();
        let mut watch = Stopwatch::load(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(watch.laps, [5_000, 3_000]);
        assert_eq!(watch.elapsed_ms(&at("a", 11_000, 0)), 10_000);
        // After a restart only the clock on the wall knows.
        assert_eq!(watch.elapsed_ms(&at("b", 20, 90_000)), 40_000);
        watch.start_or_stop(at("a", 11_000, 60_000));
        assert_eq!(watch.elapsed_ms(&at("b", 5_000_000, 90_000_000)), 10_000);
        assert!(!watch.is_reset());
        // A clock that went back costs nothing that was counted.
        watch.start_or_stop(at("b", 100, 90_000));
        assert_eq!(watch.elapsed_ms(&at("c", 100, 10_000)), 10_000);
    }

    #[test]
    fn unreadable_file_is_a_stopwatch_at_zero() {
        assert!(Stopwatch::load(Path::new("/nonexistent/stopwatch.json")).is_reset());
    }
}
