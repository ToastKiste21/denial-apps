//! How much mobile data the phone has used since the first day of the
//! user's month. The kernel counts bytes for each interface from zero after
//! every start of the phone; the `denial-data-use` service adds them up by
//! day in a ledger, and warns or switches mobile data off where the user's
//! plan says so. It also switches a hotspot off that nobody uses (`hotspot`).
//! Settings reads the ledger and writes the plan, each a file
//! in `$XDG_STATE_HOME/denial/data-use/`: neither writes the other's.

pub mod hotspot;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use denial_look::words::numeral;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// The service's name on the session bus while it counts.
pub const SERVICE: &str = "org.denialwm.DataUse";

/// Days kept: a whole month of any length, and the ones before it.
const KEPT: usize = 100;
/// Counted this often while data is connected, and more often close to what
/// the plan names.
const COUNT_EVERY: Duration = Duration::from_secs(60);
const COUNT_LEAST: Duration = Duration::from_secs(5);
/// How much may come in a second, for the time that is left: 200 Mbit.
const RATE: u64 = 25_000_000;

/// A day by the phone's calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl Date {
    /// Today; None while the clock has not been set since the phone lost
    /// its time, so that nothing is counted on a day long gone.
    pub fn today() -> Option<Self> {
        // SAFETY: time only returns the time, and localtime_r writes only
        // the tm it is given.
        let tm = unsafe {
            let now = libc::time(std::ptr::null_mut());
            let mut tm: libc::tm = std::mem::zeroed();
            libc::localtime_r(&now, &mut tm);
            tm
        };
        let today = Date {
            year: tm.tm_year + 1900,
            month: tm.tm_mon as u8 + 1,
            day: tm.tm_mday as u8,
        };
        (today.year >= 2026).then_some(today)
    }

    /// The day the user's month began that this day is in. A month too
    /// short for `first` begins on its last day.
    pub fn month_start(self, first: u8) -> Self {
        let start = |year, month| Date {
            year,
            month,
            day: first.clamp(1, days_in(year, month)),
        };
        let this = start(self.year, self.month);
        if this <= self {
            this
        } else if self.month == 1 {
            start(self.year - 1, 12)
        } else {
            start(self.year, self.month - 1)
        }
    }
}

fn days_in(year: i32, month: u8) -> u8 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl std::fmt::Display for Date {
    /// "2026-12-25".
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl From<Date> for String {
    fn from(date: Date) -> Self {
        date.to_string()
    }
}

impl TryFrom<String> for Date {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let mut parts = text.splitn(3, '-');
        let mut next = || parts.next()?.parse::<i32>().ok();
        match (next(), next(), next()) {
            (Some(year), Some(month @ 1..=12), Some(day @ 1..=31)) => Ok(Date {
                year,
                month: month as u8,
                day: day as u8,
            }),
            _ => Err(format!("no date: {text}")),
        }
    }
}

/// Bytes received and sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bytes {
    pub received: u64,
    pub sent: u64,
}

impl Bytes {
    pub fn total(self) -> u64 {
        self.received.saturating_add(self.sent)
    }

    fn plus(self, more: Bytes) -> Self {
        Bytes {
            received: self.received.saturating_add(more.received),
            sent: self.sent.saturating_add(more.sent),
        }
    }
}

/// An interface's counters when they were last read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Counter {
    /// The kernel's name for this start of the phone, which every start
    /// makes up anew.
    boot: String,
    at: Bytes,
}

/// What the user was told, so they are told once: for the month that began
/// on `month`, at `at` bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    pub month: Date,
    pub at: u64,
}

/// What was used, day by day.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ledger {
    /// The first day counted.
    pub since: Option<Date>,
    days: BTreeMap<Date, Bytes>,
    counters: BTreeMap<String, Counter>,
    pub warned: Option<Told>,
    pub stopped: Option<Told>,
}

/// What the user wants to hear of, and when their month begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    /// The day of the month data starts afresh, 1 to 31.
    pub first_day: u8,
    /// Bytes to warn at; None for never.
    pub warn: Option<u64>,
    /// Bytes to switch mobile data off at; None for never.
    pub stop: Option<u64>,
}

impl Default for Plan {
    fn default() -> Self {
        Plan {
            first_day: 1,
            warn: None,
            stop: None,
        }
    }
}

/// What the plan asks for now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    Warn(Told),
    Stop(Told),
}

impl Ledger {
    /// Takes `interface`'s counters as they are `now`, in the start of the
    /// phone called `boot`, and puts what came since the last time on
    /// `today`.
    pub fn count(&mut self, boot: &str, interface: &str, now: Bytes, today: Date) {
        let came = match self.counters.get(interface) {
            Some(last)
                if last.boot == boot
                    && last.at.received <= now.received
                    && last.at.sent <= now.sent =>
            {
                Bytes {
                    received: now.received - last.at.received,
                    sent: now.sent - last.at.sent,
                }
            }
            // The counters began at zero again: a new start, or the
            // interface was made anew.
            Some(_) => now,
            // What went through before anyone counted belongs to no day.
            None if self.since.is_none() => Bytes::default(),
            None => now,
        };
        self.counters.insert(
            interface.to_owned(),
            Counter {
                boot: boot.to_owned(),
                at: now,
            },
        );
        if came.total() > 0 {
            let day = self.days.entry(today).or_default();
            *day = day.plus(came);
            while self.days.len() > KEPT {
                self.days.pop_first();
            }
        }
    }

    /// Counts what the kernel says of the interfaces known so far, and of
    /// `interface`.
    pub fn take(&mut self, interface: Option<&str>, today: Date) {
        let Some(boot) = boot() else {
            return;
        };
        let mut interfaces: Vec<String> = self.counters.keys().cloned().collect();
        if let Some(interface) = interface.filter(|name| !name.is_empty())
            && !interfaces.iter().any(|known| known == interface)
        {
            interfaces.push(interface.to_owned());
        }
        for interface in interfaces {
            if let Some(now) = counters(&interface) {
                self.count(&boot, &interface, now, today);
            }
        }
        self.since.get_or_insert(today);
    }

    /// What was used from day `start` on.
    pub fn used(&self, start: Date) -> Bytes {
        self.days
            .range(start..)
            .fold(Bytes::default(), |sum, (_, day)| sum.plus(*day))
    }

    /// What `plan` asks for now, unless the user was told of it: once a
    /// month for each amount. Mobile data the user switched on again after
    /// the end of their plan stays on.
    pub fn due(&self, plan: &Plan, today: Date) -> Option<Due> {
        let month = today.month_start(plan.first_day);
        let used = self.used(month).total();
        let asked = |at: Option<u64>, told: Option<Told>| {
            let due = Told { month, at: at? };
            (used >= due.at && told != Some(due)).then_some(due)
        };
        asked(plan.stop, self.stopped)
            .map(Due::Stop)
            .or_else(|| asked(plan.warn, self.warned).map(Due::Warn))
    }

    /// How long until it is time to count again: less the closer the use
    /// comes to what `plan` names.
    pub fn wait(&self, plan: &Plan, today: Date) -> Duration {
        let used = self.used(today.month_start(plan.first_day)).total();
        [plan.warn, plan.stop]
            .into_iter()
            .flatten()
            .filter_map(|at| at.checked_sub(used))
            .map(|left| Duration::from_secs(left / RATE))
            .fold(COUNT_EVERY, Duration::min)
            .max(COUNT_LEAST)
    }
}

/// Bytes through `interface` since it came up.
fn counters(interface: &str) -> Option<Bytes> {
    if interface.contains('/') {
        return None;
    }
    let read = |what: &str| {
        let path = format!("/sys/class/net/{interface}/statistics/{what}");
        std::fs::read_to_string(path).ok()?.trim().parse().ok()
    };
    Some(Bytes {
        received: read("rx_bytes")?,
        sent: read("tx_bytes")?,
    })
}

fn boot() -> Option<String> {
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    Some(boot.trim().to_owned())
}

fn folder() -> Option<PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
        .map(|state| state.join("denial/data-use"))
}

/// The file `name` of the folder; its default while it is missing or cannot
/// be read.
fn load<T: DeserializeOwned + Default>(name: &str) -> T {
    folder()
        .and_then(|folder| std::fs::read(folder.join(name)).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Writes beside the file, to the disk, and renames over it: a phone that
/// goes off keeps the old one or has the new one.
fn save(name: &str, value: &impl Serialize) -> std::io::Result<()> {
    use std::io::Write;
    let folder = folder().ok_or(std::io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(&folder)?;
    let beside = folder.join(format!("{name}.new"));
    let mut file = std::fs::File::create(&beside)?;
    file.write_all(&serde_json::to_vec(value)?)?;
    file.sync_all()?;
    std::fs::rename(&beside, folder.join(name))
}

impl Ledger {
    pub fn load() -> Self {
        load("ledger.json")
    }

    pub fn save(&self) -> std::io::Result<()> {
        save("ledger.json", self)
    }
}

impl Plan {
    pub fn load() -> Self {
        load("plan.json")
    }

    pub fn save(&self) -> std::io::Result<()> {
        save("plan.json", self)
    }
}

/// "734 MB", "1.2 GB": as carriers count, in thousands.
pub fn written(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    numeral(if gb >= 100.0 {
        format!("{gb:.0} GB")
    } else if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{:.0} MB", bytes as f64 / 1e6)
    })
}

/// An amount as typed, in GB: "5", "7.5", "7,5"; None when it is none, or
/// beyond what a plan could be.
pub fn typed(text: &str) -> Option<u64> {
    let gb: f64 = text.trim().replace(',', ".").parse().ok()?;
    (0.1..=10_000.0).contains(&gb).then_some((gb * 1e9) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(text: &str) -> Date {
        Date::try_from(text.to_owned()).unwrap()
    }

    fn bytes(received: u64, sent: u64) -> Bytes {
        Bytes { received, sent }
    }

    #[test]
    fn a_month_begins_on_its_day_or_its_last() {
        let start = |day: &str, first| date(day).month_start(first).to_string();
        assert_eq!(start("2026-12-25", 1), "2026-12-01");
        assert_eq!(start("2026-12-25", 25), "2026-12-25");
        assert_eq!(start("2026-12-24", 25), "2026-11-25");
        assert_eq!(start("2027-01-03", 15), "2026-12-15");
        assert_eq!(start("2027-02-28", 31), "2027-02-28");
        assert_eq!(start("2027-02-27", 31), "2027-01-31");
        assert_eq!(start("2027-03-30", 31), "2027-02-28");
        assert_eq!(start("2028-02-29", 30), "2028-02-29");
        // A plan from a file with nonsense in it.
        assert_eq!(start("2026-12-25", 0), "2026-12-01");
    }

    #[test]
    fn a_restart_goes_on_where_the_last_count_ended() {
        let (one, two) = (date("2026-12-24"), date("2026-12-25"));
        let mut ledger = Ledger {
            since: Some(one),
            ..Ledger::default()
        };
        ledger.count("a", "ccmni0", bytes(1000, 100), one);
        ledger.count("a", "ccmni0", bytes(1500, 100), one);
        ledger.count("a", "ccmni0", bytes(1500, 150), two);
        assert_eq!(ledger.used(one), bytes(1500, 150));
        assert_eq!(ledger.used(two), bytes(0, 50));
        // The phone started again: all its counters show is new, even if
        // it is more than before.
        ledger.count("b", "ccmni0", bytes(9000, 10), two);
        assert_eq!(ledger.used(two), bytes(9000, 60));
        // The interface was made anew within one start.
        ledger.count("b", "ccmni0", bytes(5, 0), two);
        assert_eq!(ledger.used(two), bytes(9005, 60));
        // A second interface counts on its own.
        ledger.count("b", "ccmni1", bytes(7, 0), two);
        assert_eq!(ledger.used(two), bytes(9012, 60));
    }

    #[test]
    fn what_went_before_the_first_count_is_left_out() {
        let today = date("2026-12-25");
        let mut ledger = Ledger::default();
        ledger.count("a", "ccmni0", bytes(1000, 1000), today);
        ledger.since = Some(today);
        ledger.count("a", "ccmni0", bytes(1001, 1002), today);
        assert_eq!(ledger.used(today), bytes(1, 2));
    }

    #[test]
    fn old_days_go() {
        let mut ledger = Ledger {
            since: Some(date("2026-01-01")),
            ..Ledger::default()
        };
        for ix in 0..200u64 {
            let day = Date {
                year: 2026,
                month: (ix / 28) as u8 + 1,
                day: (ix % 28) as u8 + 1,
            };
            ledger.count("a", "ccmni0", bytes(ix + 1, 0), day);
        }
        assert_eq!(ledger.days.len(), KEPT);
        assert_eq!(ledger.used(date("2026-01-01")).total(), KEPT as u64);
    }

    #[test]
    fn the_user_is_told_once_a_month_for_each_amount() {
        let today = date("2026-12-25");
        let month = date("2026-12-01");
        let mut ledger = Ledger {
            since: Some(month),
            ..Ledger::default()
        };
        ledger.count("a", "ccmni0", bytes(4_000, 1_000), today);
        let mut plan = Plan::default();
        assert_eq!(ledger.due(&plan, today), None, "off unless asked for");
        plan.warn = Some(5_000);
        let told = Told { month, at: 5_000 };
        assert_eq!(ledger.due(&plan, today), Some(Due::Warn(told)));
        ledger.warned = Some(told);
        assert_eq!(ledger.due(&plan, today), None);
        // A higher amount is another one, and next month begins afresh.
        plan.warn = Some(5_001);
        assert_eq!(ledger.due(&plan, today), None, "not reached yet");
        plan.warn = Some(4_999);
        assert!(ledger.due(&plan, today).is_some());
        assert_eq!(ledger.due(&plan, date("2027-01-01")), None);
        // The end of the plan goes before its warning.
        plan.stop = Some(4_000);
        let stop = Told { month, at: 4_000 };
        assert_eq!(ledger.due(&plan, today), Some(Due::Stop(stop)));
        ledger.stopped = Some(stop);
        ledger.warned = Some(Told { month, at: 4_999 });
        assert_eq!(ledger.due(&plan, today), None, "switched on again");
    }

    #[test]
    fn it_counts_more_often_close_to_the_end() {
        let today = date("2026-12-25");
        let mut ledger = Ledger {
            since: Some(today),
            ..Ledger::default()
        };
        ledger.count("a", "ccmni0", bytes(1_000_000_000, 0), today);
        let mut plan = Plan::default();
        assert_eq!(ledger.wait(&plan, today), COUNT_EVERY);
        plan.stop = Some(1_500_000_000);
        assert_eq!(ledger.wait(&plan, today), Duration::from_secs(20));
        plan.warn = Some(1_000_000_001);
        assert_eq!(ledger.wait(&plan, today), COUNT_LEAST);
        plan = Plan {
            warn: Some(1),
            ..Plan::default()
        };
        assert_eq!(ledger.wait(&plan, today), COUNT_EVERY, "long past");
    }

    #[test]
    fn files_read_back_and_nonsense_is_a_fresh_start() {
        let today = date("2026-12-25");
        let mut ledger = Ledger {
            since: Some(today),
            ..Ledger::default()
        };
        ledger.count("a", "ccmni0", bytes(1, 2), today);
        ledger.warned = Some(Told {
            month: today,
            at: 3,
        });
        let text = serde_json::to_string(&ledger).unwrap();
        assert_eq!(serde_json::from_str::<Ledger>(&text).unwrap(), ledger);
        assert!(text.contains(r#""2026-12-25""#), "{text}");
        assert!(serde_json::from_str::<Ledger>(r#"{"days":{"gestern":{}}}"#).is_err());
        assert_eq!(serde_json::from_str::<Plan>("{}").unwrap(), Plan::default());
    }

    #[test]
    fn amounts_are_typed_with_either_point() {
        assert_eq!(typed("5"), Some(5_000_000_000));
        assert_eq!(typed(" 7,5 "), Some(7_500_000_000));
        assert_eq!(typed("7.5"), Some(7_500_000_000));
        for none in ["", "viel", "0", "-1", "1e9", "NaN"] {
            assert_eq!(typed(none), None, "{none}");
        }
        assert_eq!(written(734_003_200), "734 MB");
        assert_eq!(written(1_240_000_000), "1.2 GB");
    }
}
