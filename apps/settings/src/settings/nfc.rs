//! The NFC page: the switch for Android's apps, how it stands in plain
//! words, and what it does and does not do. droidloomd is asked when the
//! page opens; after the switch it is asked until Android has followed.

use std::time::Duration;

use denial_look::words::tr;
use denial_look_gpui::{Icon, island};
use gpui::{Context, Div, SharedString, Task, prelude::*};

use super::{Layer, Screen, Settings};
use crate::catalog;
use crate::droidloom::Silence;
use crate::nfc::{self, Reason, State};

/// Android switches after droidloomd has answered: it is asked this often
/// and this many times whether it is done.
const ASK_AGAIN: Duration = Duration::from_secs(1);
const TRIES: usize = 10;

/// What the page always says, a title and the line under it.
const FACTS: [(&str, &str); 3] = [
    (
        "The screen has to be on and unlocked",
        "Only then are cards found. Hold them against the back of the phone",
    ),
    (
        "Android apps read the card",
        "Without an app for it nothing happens",
    ),
    (
        "Paying does not work",
        "The phone cannot stand in for a bank card",
    ),
];

#[derive(Default)]
pub(super) struct Nfc {
    /// None until droidloomd has been asked once.
    state: Option<State>,
    /// What the switch was put to, until Android says so.
    wanted: Option<bool>,
    asking: Option<Task<()>>,
}

impl Nfc {
    /// How NFC stands, in plain words.
    fn said(&self) -> &'static str {
        if self.wanted.is_some() {
            return "Switching…";
        }
        match self.state {
            None => "Reading…",
            Some(State::Absent) => "Not set up yet",
            Some(State::AndroidOff) => "Android is off",
            Some(State::Off) => "Off",
            Some(State::On) => "On",
            Some(State::Broken(reason)) => match reason {
                Reason::NoController => "The NFC chip does not answer. Its driver is off",
                Reason::NotSetUp => "Not set up yet: Android does not have the NFC chip",
                Reason::RestartAndroid => "Restart Android once, then it has the NFC chip",
                Reason::NoAnswer => "Android's NFC service does not answer",
            },
        }
    }

    /// Whether the switch shows and what it is on; None where there is
    /// nothing to switch.
    fn switch(&self) -> Option<bool> {
        self.wanted.or(match self.state {
            Some(State::On) => Some(true),
            Some(State::Off) => Some(false),
            _ => None,
        })
    }

    /// Whether Android's own page is where this goes on.
    fn needs_android(&self) -> bool {
        matches!(
            self.state,
            Some(State::AndroidOff | State::Broken(Reason::RestartAndroid))
        )
    }
}

impl Settings {
    /// Asks how NFC is once its page opens.
    pub(super) fn follow_nfc(&mut self, cx: &mut Context<Self>) {
        if !self.screen.is_page("nfc") {
            self.nfc = Nfc::default();
            return;
        }
        if self.nfc.asking.is_some() {
            return;
        }
        self.nfc.asking = Some(cx.spawn(async move |this, cx| {
            let state = cx.background_spawn(async { nfc::read() }).await;
            let _ = this.update(cx, |view, cx| {
                view.nfc.state = state
                    .or(view.nfc.state)
                    .or(Some(State::Broken(Reason::NoAnswer)));
                cx.notify();
            });
        }));
    }

    fn set_nfc(&mut self, on: bool, cx: &mut Context<Self>) {
        self.nfc.wanted = Some(on);
        cx.notify();
        self.nfc.asking = Some(cx.spawn(async move |this, cx| {
            let set = cx.background_spawn(async move { nfc::set(on) }).await;
            let wanted = if on { State::On } else { State::Off };
            let mut state = None;
            // One that is late may still do it.
            if matches!(set, Ok(()) | Err(Silence::Late)) {
                for _ in 0..TRIES {
                    cx.background_executor().timer(ASK_AGAIN).await;
                    let read = cx.background_spawn(async { nfc::read() }).await;
                    state = read.or(state);
                    if state == Some(wanted) {
                        break;
                    }
                }
            } else {
                state = cx.background_spawn(async { nfc::read() }).await;
            }
            let _ = this.update(cx, |view, cx| {
                view.nfc.wanted = None;
                view.nfc.state = state.or(view.nfc.state);
                if view.nfc.state != Some(wanted) {
                    if let Err(Silence::Refused(why)) = set {
                        eprintln!("settings: switching NFC: {why}");
                    }
                    view.note("NFC did not switch", cx);
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn nfc_page(&self, layer: Layer, cx: &mut Context<Self>) -> Vec<Div> {
        let nfc = &self.nfc;
        let android = catalog::page("android").filter(|_| nfc.needs_android());
        let row = self.row(
            "nfc.on",
            Some(Icon::Nfc),
            "NFC for Android apps",
            Some(SharedString::from(tr(nfc.said()))),
            (true, android.is_none()),
        );
        let state = match nfc.switch() {
            Some(on) => self.live(
                row.child(self.toggle(on)),
                layer.live() && nfc.wanted.is_none(),
                cx,
                move |this, _, cx| this.set_nfc(!on, cx),
            ),
            None => row,
        };
        let mut lead = island(&self.look).child(state);
        if let Some(page) = android {
            let row = self
                .row("nfc.android", None, page.title, None, (false, true))
                .child(self.chevron());
            lead = lead.child(self.separator(0.)).child(self.live(
                row,
                layer.live(),
                cx,
                move |this, window, cx| this.open(Screen::Page(page), window, cx),
            ));
        }
        vec![
            lead,
            self.chip_row("Good to know"),
            self.rows_island(FACTS.iter(), 0., |(title, detail), ends| {
                self.row(*title, None, *title, Some((*detail).into()), ends)
            }),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(state: State) -> Nfc {
        Nfc {
            state: Some(state),
            ..Nfc::default()
        }
    }

    #[test]
    fn there_is_a_switch_only_where_android_can_switch() {
        assert_eq!(at(State::On).switch(), Some(true));
        assert_eq!(at(State::Off).switch(), Some(false));
        assert_eq!(Nfc::default().switch(), None);
        for state in [
            State::Absent,
            State::AndroidOff,
            State::Broken(Reason::NoController),
            State::Broken(Reason::NotSetUp),
            State::Broken(Reason::RestartAndroid),
            State::Broken(Reason::NoAnswer),
        ] {
            assert_eq!(at(state).switch(), None, "{state:?}");
        }
        // While Android follows, the switch stands where it was put.
        let switching = Nfc {
            wanted: Some(true),
            ..at(State::Off)
        };
        assert_eq!(switching.switch(), Some(true));
        assert_eq!(switching.said(), "Switching…");
    }
}
