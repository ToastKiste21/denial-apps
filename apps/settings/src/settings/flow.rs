//! What the Battery page says of this moment: the watts into or out of the
//! battery, how fast that charges it, and what the phone is plugged into.
//! UPower's rate where it has one, else the drivers' (`crate::supply`),
//! read every two seconds while the page shows.

use std::time::Duration;

use denial_look::words::{numeral, tr};
use denial_look_gpui::Icon;
use gpui::{Context, Div, SharedString, Task, prelude::*};

use super::Settings;
use super::parts::{ROW_GAP, ROW_PAD, TILE};
use crate::battery::{Battery, Charge};
use crate::supply::{self, Flow, LAST_PART, Pace, Source};

const READ_EVERY: Duration = Duration::from_secs(2);
/// A phone's draw jumps with every frame: what shows is the mean of so many
/// readings.
const MEAN_OF: usize = 5;
/// Less is a gauge's noise.
const LEAST: f64 = 0.05;
/// Where a row's separator starts: after its icon tile.
const SEPARATOR: f32 = ROW_PAD + TILE + ROW_GAP;

#[derive(Default)]
pub(super) struct Reading {
    /// The last readings, the newest at the end.
    flows: Vec<Flow>,
    /// Which way the battery went meanwhile.
    charge: Option<Charge>,
    reading: Option<Task<()>>,
}

impl Reading {
    /// Takes a reading made while the battery went as `charge`: a turn
    /// starts the mean afresh.
    fn take(&mut self, flow: Flow, charge: Option<Charge>) {
        let last = self.flows.last().and_then(|last| last.source);
        if self.charge != charge || last != flow.source {
            self.flows.clear();
        }
        self.charge = charge;
        if self.flows.len() == MEAN_OF {
            self.flows.remove(0);
        }
        self.flows.push(flow);
    }

    /// The mean of the watts read; None where nothing measures them.
    fn watts(&self) -> Option<f64> {
        let watts: Vec<f64> = self.flows.iter().filter_map(|flow| flow.watts).collect();
        (!watts.is_empty()).then(|| watts.iter().sum::<f64>() / watts.len() as f64)
    }

    fn source(&self) -> Option<Source> {
        self.flows.last()?.source
    }

    /// What the page shows of it.
    fn shown(&self) -> (Option<String>, Option<Source>) {
        (self.watts().map(watts), self.source())
    }
}

/// "4.1 W", as the page shows it.
fn watts(watts: f64) -> String {
    numeral(format!("{watts:.1} W"))
}

impl Settings {
    /// Reads the battery's flow while its page shows.
    pub(super) fn follow_flow(&mut self, cx: &mut Context<Self>) {
        if !self.screen.is_page("battery") {
            self.links.flow = Reading::default();
            return;
        }
        if self.links.flow.reading.is_some() {
            return;
        }
        self.links.flow.reading = Some(cx.spawn(async move |this, cx| {
            loop {
                let flow = cx.background_spawn(async { supply::read() }).await;
                let taken = this.update(cx, |view, cx| {
                    let battery = view.power.state.as_ref().and_then(|s| s.battery.as_ref());
                    let charge = battery.map(|battery| battery.charge);
                    let before = view.links.flow.shown();
                    view.links.flow.take(flow, charge);
                    if view.links.flow.shown() != before {
                        cx.notify();
                    }
                });
                if taken.is_err() {
                    return;
                }
                cx.background_executor().timer(READ_EVERY).await;
            }
        }));
    }

    /// The Battery page's part about this moment, under its chip; nothing
    /// where nothing measures it and nothing is plugged in.
    pub(super) fn flow_island(&self, battery: &Battery) -> Vec<Div> {
        let flow = &self.links.flow;
        let measured = Some(battery.power)
            .filter(|&power| power > 0.0)
            .or_else(|| flow.watts())
            .filter(|&watts| watts >= LEAST);
        let mut rows: Vec<(Icon, &str, Option<&str>, String)> = Vec::new();
        if let Some(measured) = measured {
            let charging = battery.charge == Charge::Charging;
            let (title, detail) = match (charging, supply::pace(measured)) {
                (false, _) => ("Using", None),
                (true, _) if battery.level >= LAST_PART => {
                    ("Into the battery", Some("The last part always goes slower"))
                }
                (true, Pace::Slow) => ("Into the battery", Some("Charges slowly")),
                (true, Pace::Normal) => ("Into the battery", Some("Charges normally")),
                (true, Pace::Fast) => ("Into the battery", Some("Charges fast")),
            };
            // A battery that neither takes nor gives has no use of its own
            // to show.
            if charging || battery.charge == Charge::Draining {
                rows.push((Icon::Power, title, detail, watts(measured)));
            }
        }
        if let Some(source) = flow.source() {
            let detail = (source == Source::Computer).then_some(
                "As the charging chip takes it. On some phones a charger shows as a computer too",
            );
            rows.push((
                Icon::Battery,
                "Plugged into",
                detail,
                tr(source.label()).to_owned(),
            ));
        }
        if rows.is_empty() {
            return Vec::new();
        }
        vec![
            self.chip_row("Right now"),
            self.rows_island(
                rows.into_iter(),
                SEPARATOR,
                |(glyph, title, detail, value), ends| {
                    let detail = detail.map(|detail| SharedString::from(tr(detail)));
                    self.row(title, Some(glyph), title, detail, ends)
                        .child(self.value(value))
                },
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(watts: f64, source: Option<Source>) -> Flow {
        Flow {
            watts: Some(watts),
            source,
        }
    }

    #[test]
    fn a_turn_starts_the_mean_afresh() {
        let mut reading = Reading::default();
        assert_eq!(reading.watts(), None);
        for watts in [1.0, 2.0, 3.0] {
            reading.take(flow(watts, None), Some(Charge::Draining));
        }
        assert_eq!(reading.watts(), Some(2.0));
        // Plugged in, before UPower has said so: no mean over both.
        reading.take(flow(8.0, Some(Source::Charger)), Some(Charge::Draining));
        assert_eq!(reading.watts(), Some(8.0));
        reading.take(flow(9.0, Some(Source::Charger)), Some(Charge::Charging));
        assert_eq!(reading.watts(), Some(9.0));
        assert_eq!(reading.source(), Some(Source::Charger));
    }

    #[test]
    fn the_mean_is_of_the_last_readings() {
        let mut reading = Reading::default();
        for watts in 0..20 {
            reading.take(flow(f64::from(watts), None), Some(Charge::Draining));
        }
        assert_eq!(reading.flows.len(), MEAN_OF);
        assert_eq!(reading.watts(), Some(17.0));
    }
}
