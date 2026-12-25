//! What Android's apps may do, from the Permissions and the Privacy page:
//! a row that opens Android's own list of permissions with the apps that
//! have each, and whether Android shows a password's letters for a moment as
//! they are typed. Both go through droidloomd; Android keeps them.

use std::time::Duration;

use gpui::{Context, SharedString, Task, Window, prelude::*};

use super::{Screen, Settings};
use crate::catalog::{self, Item};
use crate::droidloom::{self, Cell, Silence};

/// How soon Android is looked at again while it is not ready.
const LOOK_AGAIN: Duration = Duration::from_secs(2);

/// Android, as far as these rows need it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Android {
    #[default]
    Unread,
    Off,
    Starting,
    Ready,
}

/// Whether Android shows letters as they are typed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Letters {
    #[default]
    Unread,
    /// This Droidloom does not know the setting.
    Unknown,
    Shown(bool),
}

#[derive(Default)]
pub(super) struct Rights {
    android: Android,
    letters: Letters,
    reading: Option<Task<()>>,
}

impl Rights {
    /// What is in the way of these rows: Android is not there.
    fn obstacle(&self) -> Option<&'static str> {
        match self.android {
            Android::Off => Some("Android is off"),
            Android::Starting => Some("Android is starting"),
            Android::Unread | Android::Ready => None,
        }
    }
}

impl Settings {
    /// Reads Android's side once it is ready, while one of the two pages
    /// shows.
    pub(super) fn follow_rights(&mut self, cx: &mut Context<Self>) {
        let shown = self.screen.is_page("permissions") || self.screen.is_page("privacy");
        if !shown || !droidloom::installed() {
            self.rights = Rights::default();
            return;
        }
        if self.rights.reading.is_some() {
            return;
        }
        self.rights.reading = Some(cx.spawn(async move |this, cx| {
            loop {
                let (android, letters) = cx
                    .background_spawn(async {
                        match droidloom::cell() {
                            Cell::Running(stats) if stats.ready => (
                                Android::Ready,
                                match droidloom::show_password() {
                                    Ok(shown) => Letters::Shown(shown),
                                    Err(Silence::Refused(_)) => Letters::Unknown,
                                    Err(Silence::Gone | Silence::Late) => Letters::Unread,
                                },
                            ),
                            Cell::Running(_) => (Android::Starting, Letters::Unread),
                            Cell::Stopped(_) | Cell::Absent => (Android::Off, Letters::Unread),
                        }
                    })
                    .await;
                let taken = this.update(cx, |view, cx| {
                    let rights = &mut view.rights;
                    if (rights.android, rights.letters) != (android, letters) {
                        (rights.android, rights.letters) = (android, letters);
                        cx.notify();
                    }
                });
                if taken.is_err() || (android == Android::Ready && letters != Letters::Unread) {
                    return;
                }
                cx.background_executor().timer(LOOK_AGAIN).await;
            }
        }));
    }

    /// Whether a row of these shows; None for other rows.
    pub(super) fn rights_apply(&self, key: &str) -> Option<bool> {
        match key {
            "permissions.android" | "privacy.android" => Some(droidloom::installed()),
            "privacy.reveal" => {
                Some(droidloom::installed() && self.rights.letters != Letters::Unknown)
            }
            _ => None,
        }
    }

    /// Whether `item` cannot be changed until Android has answered.
    pub(super) fn held(&self, item: &Item) -> bool {
        self.held_opaque(item)
            || (item.key == "privacy.reveal" && !matches!(self.rights.letters, Letters::Shown(_)))
    }

    /// What the row that opens Android's permissions says under its title.
    pub(super) fn rights_shown(&self) -> SharedString {
        self.rights
            .obstacle()
            .unwrap_or("Camera, microphone, location, contacts")
            .into()
    }

    /// Why the letters cannot be changed now, instead of what they are for.
    pub(super) fn letters_held(&self) -> Option<SharedString> {
        self.rights.obstacle().map(SharedString::from)
    }

    pub(super) fn letters_on(&self) -> bool {
        self.rights.letters == Letters::Shown(true)
    }

    pub(super) fn flip_letters(&mut self, cx: &mut Context<Self>) {
        let on = !self.letters_on();
        self.rights.letters = Letters::Shown(on);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let set = cx
                .background_spawn(async move { droidloom::set_show_password(on) })
                .await;
            let _ = this.update(cx, |view, cx| {
                if let Err(silence) = set {
                    eprintln!("settings: showing letters as they are typed: {silence:?}");
                    if view.rights.letters == Letters::Shown(on) {
                        view.rights.letters = Letters::Shown(!on);
                    }
                    view.note("Android did not take the change", cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens Android's list of permissions. Without Android the page that
    /// starts it; where Droidloom cannot open the list, the page with the
    /// apps, which each lead to their own permissions.
    pub(super) fn open_rights(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rights.obstacle().is_some() {
            return self.open_android_page(window, cx);
        }
        cx.spawn_in(window, async move |this, cx| {
            let opened = cx
                .background_spawn(async { droidloom::open_permissions() })
                .await;
            let _ = this.update_in(cx, |view, window, cx| match opened {
                // One that is late may still open it.
                Ok(()) | Err(Silence::Late) => {}
                Err(silence) => {
                    eprintln!("settings: opening Android's permissions: {silence:?}");
                    view.open_android_page(window, cx);
                    view.note("Pick an app here, then In Android's settings", cx);
                }
            });
        })
        .detach();
    }

    fn open_android_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = catalog::page("android") {
            self.open(Screen::Page(page), window, cx);
        }
    }
}
