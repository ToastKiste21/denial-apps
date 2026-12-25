//! Shared data model, timezone reader, alarm scheduling math, synthesized
//! alarm tones, words, and D-Bus contracts for Denial's Clock app and its background
//! services (`denial-clockd` and `denial-clock-wake`).

pub mod audio;
pub mod dbus;
pub mod model;
pub mod schedule;
pub mod stopwatch;
pub mod tz;
pub mod words;

pub use model::{
    Alarm, AlarmTone, AlertKind, ClockSnapshot, ClockState, RingingAlert, TimerEntry, WeekdaySet,
    WorldCity,
};
