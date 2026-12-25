//! Do not disturb's schedule on the Notifications page. Settings only keeps
//! it, in Denial's document (`notifications.schedule`); the shell turns do
//! not disturb on and off by it.

use denial_look::words::tr;
use gpui::SharedString;

use super::Settings;
use crate::catalog::{self, QUIET_DAYS};

/// The weekdays as short as a list of them takes, Monday first.
const SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// The days that are `on`, Monday first, in a few words.
fn days(on: [bool; 7]) -> String {
    const ALL: [bool; 7] = [true; 7];
    const WORK: [bool; 7] = [true, true, true, true, true, false, false];
    const REST: [bool; 7] = [false, false, false, false, false, true, true];
    match on {
        ALL => tr("Every day").to_owned(),
        WORK => tr("Monday to Friday").to_owned(),
        REST => tr("Weekend").to_owned(),
        _ => {
            let named: Vec<&str> = SHORT
                .iter()
                .zip(on)
                .filter(|(_, on)| *on)
                .map(|(day, _)| tr(day))
                .collect();
            if named.is_empty() {
                tr("No day, so never").to_owned()
            } else {
                named.join(", ")
            }
        }
    }
}

impl Settings {
    /// What a closed disclosure called `title` says at its row's end.
    pub(super) fn disclosed(&self, title: &str) -> Option<SharedString> {
        (title == QUIET_DAYS).then(|| {
            let mut on = [false; 7];
            for (on, key) in on.iter_mut().zip(catalog::QUIET_DAY_KEYS) {
                *on = catalog::find(key).is_some_and(|item| self.on(item));
            }
            days(on).into()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_said_in_a_few_words() {
        assert_eq!(days([true; 7]), "Every day");
        assert_eq!(days([false; 7]), "No day, so never");
        assert_eq!(
            days([true, true, true, true, true, false, false]),
            "Monday to Friday"
        );
        assert_eq!(
            days([false, false, false, false, false, true, true]),
            "Weekend"
        );
        assert_eq!(
            days([true, false, false, true, false, false, true]),
            "Mon, Thu, Sun"
        );
    }

    #[test]
    fn every_day_has_a_row_kept_under_its_own_name() {
        for (key, day) in catalog::QUIET_DAY_KEYS
            .iter()
            .zip(["mon", "tue", "wed", "thu", "fri", "sat", "sun"])
        {
            let item = catalog::find(key).expect(key);
            let catalog::Source::Denial(path) = item.source else {
                panic!("{key}");
            };
            assert_eq!(path, format!("notifications.schedule.days.{day}"));
        }
    }
}
