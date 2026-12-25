//! What flows into or out of the battery right now, and what the phone is
//! plugged into, as the kernel's drivers say in `/sys/class/power_supply`.
//! UPower has a rate only from gauges that report one themselves: beside a
//! gauge that gives current and voltage it says 0 W forever.

use std::path::Path;

const SUPPLIES: &str = "/sys/class/power_supply";

/// What the phone is plugged into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// Something on the USB-C port that says no more.
    Port,
    /// A computer's port, or what the charging chip takes for one.
    Computer,
    /// A computer's port, or a car's, that gives more current.
    ChargingPort,
    Wireless,
    Charger,
    /// A charger that agreed on its voltage and current (USB PD).
    PowerDelivery,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Port => "USB-C",
            Source::Computer => "Computer",
            Source::ChargingPort => "Charging port",
            Source::Wireless => "Wireless charger",
            Source::Charger => "Charger",
            Source::PowerDelivery => "Charger with USB PD",
        }
    }

    /// From a supply's `type`, and its `usb_type` where the kind it found is
    /// in brackets: `Unknown [SDP] DCP CDP`.
    fn of(kind: &str, usb: Option<&str>) -> Option<Self> {
        let found = usb.and_then(|usb| {
            let (_, rest) = usb.split_once('[')?;
            rest.split_once(']').map(|(found, _)| found)
        });
        match (kind, found) {
            (_, Some("SDP")) => Some(Source::Computer),
            (_, Some("CDP")) => Some(Source::ChargingPort),
            (_, Some("DCP" | "ACA" | "BrickID")) => Some(Source::Charger),
            (_, Some("C")) => Some(Source::Port),
            (_, Some(pd)) if pd.starts_with("PD") => Some(Source::PowerDelivery),
            (_, Some(_)) => None,
            ("Mains", None) => Some(Source::Charger),
            ("Wireless", None) => Some(Source::Wireless),
            _ => None,
        }
    }
}

/// The battery's flow at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flow {
    /// Watts into or out of it, as the state of charge says which; None
    /// where no driver measures it.
    pub watts: Option<f64>,
    /// None when nothing is plugged in, or nothing says what.
    pub source: Option<Source>,
}

/// Reads the drivers; quick, but some ask the hardware: blocks.
pub fn read() -> Flow {
    read_from(Path::new(SUPPLIES))
}

fn read_from(supplies: &Path) -> Flow {
    let mut flow = Flow::default();
    let Ok(entries) = std::fs::read_dir(supplies) else {
        return flow;
    };
    for entry in entries.flatten() {
        let folder = entry.path();
        let text = |name: &str| {
            std::fs::read_to_string(folder.join(name))
                .ok()
                .map(|text| text.trim().to_owned())
        };
        let number = |name: &str| text(name)?.parse::<f64>().ok();
        // A mouse's battery is one too.
        if text("scope").as_deref() == Some("Device") {
            continue;
        }
        match text("type").as_deref() {
            Some("Battery") if text("present").as_deref() != Some("0") => {
                // Micro units, and either sign for charging.
                let watts = number("power_now")
                    .map(|power| power / 1e6)
                    .or_else(|| Some(number("current_now")? * number("voltage_now")? / 1e12));
                if let Some(watts) = watts {
                    *flow.watts.get_or_insert(0.0) += watts.abs();
                }
            }
            Some(kind) if text("online").is_some_and(|online| online != "0") => {
                // Two drivers may speak for one port: the one that knows
                // more is heard.
                flow.source = flow
                    .source
                    .max(Source::of(kind, text("usb_type").as_deref()));
            }
            _ => {}
        }
    }
    flow
}

/// How fast a battery takes its charge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    Slow,
    Normal,
    Fast,
}

/// Android's own bounds, in watts.
const SLOW_BELOW: f64 = 5.0;
const FAST_FROM: f64 = 20.0;
/// From here on, in percent, every battery takes less and less: its pace
/// says nothing about the charger any more.
pub const LAST_PART: f64 = 80.0;

pub fn pace(watts: f64) -> Pace {
    match watts {
        _ if watts < SLOW_BELOW => Pace::Slow,
        _ if watts < FAST_FROM => Pace::Normal,
        _ => Pace::Fast,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Supplies as drivers show them: a folder for each, a file for each
    /// property.
    fn supplies(name: &str, supplies: &[(&str, &[(&str, &str)])]) -> Flow {
        let root = std::env::temp_dir().join(format!(
            "denial-settings-supply-{name}-{}",
            std::process::id()
        ));
        for (supply, properties) in supplies {
            std::fs::create_dir_all(root.join(supply)).unwrap();
            for (property, value) in *properties {
                std::fs::write(root.join(supply).join(property), format!("{value}\n")).unwrap();
            }
        }
        let flow = read_from(&root);
        std::fs::remove_dir_all(&root).unwrap();
        flow
    }

    #[test]
    fn current_and_voltage_make_the_watts() {
        let flow = supplies(
            "gauge",
            &[
                (
                    "battery",
                    &[
                        ("type", "Battery"),
                        ("scope", "System"),
                        ("present", "1"),
                        ("current_now", "-250000"),
                        ("voltage_now", "4000000"),
                    ],
                ),
                (
                    "mouse",
                    &[
                        ("type", "Battery"),
                        ("scope", "Device"),
                        ("current_now", "9000000"),
                        ("voltage_now", "4000000"),
                    ],
                ),
            ],
        );
        assert_eq!(flow.watts, Some(1.0));
        assert_eq!(flow.source, None);
    }

    #[test]
    fn the_driver_that_knows_more_names_the_source() {
        let port: &[(&str, &str)] = &[
            ("type", "USB"),
            ("online", "1"),
            ("usb_type", "[C] PD PD_PPS"),
        ];
        let chip = |found: &'static str| [("type", "USB"), ("online", "1"), ("usb_type", found)];
        let source =
            |name: &str, found| supplies(name, &[("tcpm", port), ("charger", &chip(found))]).source;
        assert_eq!(
            source("sdp", "Unknown [SDP] DCP CDP"),
            Some(Source::Computer)
        );
        assert_eq!(
            source("dcp", "Unknown SDP [DCP] CDP"),
            Some(Source::Charger)
        );
        assert_eq!(source("no", "[Unknown] SDP DCP CDP"), Some(Source::Port));
        let off = supplies(
            "off",
            &[(
                "charger",
                &[("type", "USB"), ("online", "0"), ("usb_type", "SDP [DCP]")],
            )],
        );
        assert_eq!(off, Flow::default());
    }

    #[test]
    fn mains_and_pd_count_as_chargers() {
        assert_eq!(Source::of("Mains", None), Some(Source::Charger));
        assert_eq!(
            Source::of("USB", Some("C PD [PD_PPS]")),
            Some(Source::PowerDelivery)
        );
        assert_eq!(Source::of("USB", None), None);
    }

    #[test]
    fn paces_have_androids_bounds() {
        assert_eq!(pace(4.1), Pace::Slow);
        assert_eq!(pace(5.0), Pace::Normal);
        assert_eq!(pace(20.0), Pace::Fast);
    }
}
