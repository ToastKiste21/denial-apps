//! The Hotspot page: the switch and who is on it, then the name, password
//! and band guests need. The hotspot is one saved connection of
//! NetworkManager's (`crate::hotspot`), made when it is first switched on or
//! changed here; what changes comes back as a fresh `wifi::State`.

use std::rc::Rc;
use std::time::Duration;

use denial_data_use::hotspot::Rest;
use denial_look::words::{fill, tr};
use denial_look_gpui::{Icon, island, say, solid};
use gpui::{Context, Div, Focusable, SharedString, Stateful, Task, Window, div, prelude::*, px};

use super::data_use::counted;
use super::networks::refused;
use super::parts::{ROW_GAP, ROW_PAD, TILE};
use super::{Dialog, Layer, Settings};
use crate::hotspot::{self, Band, Phase, Setup};
use crate::wifi::Failure;

/// How often the page counts who is on the hotspot while it shows.
const COUNT_EVERY: Duration = Duration::from_secs(3);
/// Where a row's separator starts: after its icon tile.
const SEPARATOR: f32 = ROW_PAD + TILE + ROW_GAP;

/// How long it may stay on without a guest.
const RESTS: [(Option<u32>, &str); 5] = [
    (Some(5), "5 minutes"),
    (Some(10), "10 minutes"),
    (Some(30), "30 minutes"),
    (Some(60), "1 hour"),
    (None, "Never"),
];

const BANDS: [(Band, &str); 2] = [(Band::Two, "2.4 GHz"), (Band::Five, "5 GHz")];

#[derive(Default)]
pub(super) struct HotspotPage {
    /// The name and password suggested until it is set up, made up once.
    suggested: Option<Setup>,
    /// A change on its way: the switch waits for it.
    busy: bool,
    /// Why it did not start last, until it is tried again.
    failed: Option<&'static str>,
    /// NetworkManager can give guests their addresses.
    dnsmasq: bool,
    /// How many devices are on it, where the driver says.
    guests: Option<usize>,
    counting: Option<Task<()>>,
    /// How long it stays on without a guest; None while the service that
    /// switches it off does not run.
    rest: Option<Rest>,
    /// The change on its way.
    changing: Option<Task<()>>,
}

impl Settings {
    /// Counts the hotspot's guests while its page shows.
    pub(super) fn follow_hotspot(&mut self, cx: &mut Context<Self>) {
        if !self.screen.is_page("hotspot") {
            self.links.hotspot.counting = None;
            return;
        }
        self.links.hotspot.dnsmasq = hotspot::dnsmasq();
        if self.links.hotspot.suggested.is_none() {
            self.links.hotspot.suggested = hotspot::suggested_password().map(|password| Setup {
                name: hotspot::suggested_name(self.phone_name().as_deref()),
                password,
                band: Band::Two,
            });
        }
        if self.links.hotspot.counting.is_some() {
            return;
        }
        self.links.hotspot.counting = Some(cx.spawn(async move |this, cx| {
            let rest = cx
                .background_spawn(async { counted().await.then(Rest::load) })
                .await;
            let shown = this.update(cx, |view, cx| {
                view.links.hotspot.rest = rest;
                cx.notify();
            });
            if shown.is_err() {
                return;
            }
            loop {
                let Ok(interface) = this.update(cx, |view, _| {
                    let state = view.wifi.state.hotspot.as_ref()?;
                    (state.phase == Some(Phase::On)).then(|| state.interface.clone())
                }) else {
                    return;
                };
                let guests = match interface {
                    Some(interface) => {
                        cx.background_spawn(async move { hotspot::guests(&interface) })
                            .await
                    }
                    None => None,
                };
                let taken = this.update(cx, |view, cx| {
                    if view.links.hotspot.guests != guests {
                        view.links.hotspot.guests = guests;
                        cx.notify();
                    }
                });
                if taken.is_err() {
                    return;
                }
                cx.background_executor().timer(COUNT_EVERY).await;
            }
        }));
    }

    /// The Hotspot page's islands, top to bottom: what keeps it from
    /// working, the switch and what it means for the phone, and what guests
    /// need.
    pub(super) fn hotspot_page(&self, layer: Layer, cx: &mut Context<Self>) -> Vec<Div> {
        let wifi = &self.wifi;
        if !wifi.read {
            return Vec::new();
        }
        let page = &self.links.hotspot;
        let Some(state) = &wifi.state.hotspot else {
            return vec![self.missing(
                Icon::Hotspot,
                "Hotspot is not available",
                "This Wi-Fi hardware, or its manager, offers none",
            )];
        };
        let live = layer.live();
        let on = matches!(state.phase, Some(Phase::Starting | Phase::On));
        let moving = page.busy || matches!(state.phase, Some(Phase::Starting | Phase::Stopping));
        // It can always be switched off, whatever else is amiss.
        let possible = on || (!moving && page.dnsmasq && !wifi.state.blocked);

        let mut parts = Vec::new();
        if !page.dnsmasq {
            parts.push(self.missing(
                Icon::Alert,
                "The program dnsmasq is missing",
                "Guests get their addresses from it. The hotspot works once the package dnsmasq is installed",
            ));
        }
        let said: SharedString = if moving {
            tr("Switching…").into()
        } else if on {
            self.hotspot_guests()
        } else if wifi.state.blocked {
            tr("Off by airplane mode or a hardware switch").into()
        } else if let Some(why) = page.failed {
            say(why)
        } else if state.saved.is_none() {
            tr("Not set up yet").into()
        } else {
            tr("Off").into()
        };
        let switch = self
            .row(
                "hotspot-on",
                Some(Icon::Hotspot),
                "Use the hotspot",
                Some(said),
                (true, page.rest.is_none()),
            )
            .child(self.toggle(on));
        let switch = if possible {
            self.live(switch, live, cx, move |this, _, cx| {
                this.set_hotspot(!on, cx)
            })
        } else {
            switch.opacity(0.5)
        };
        let rest = page.rest.map(|rest| self.rest_row(rest, live, cx));
        parts.push(island(&self.look).child(switch).children(rest));
        parts.push(self.remark(
            "While it is on, this phone leaves its own Wi-Fi network. Guests use your mobile data.",
        ));
        if self.mobile.link.is_some() && !self.mobile.state.data_enabled {
            parts.push(self.remark("Mobile data is off: guests get no internet."));
        }

        parts.push(self.chip_row("For your guests"));
        parts.push(self.hotspot_setup(state, live && !moving, cx));
        if let Some(saved) = &state.saved {
            let live = live && !moving;
            parts.push(self.share_island(&saved.id, &saved.ssid, false, true, live, cx));
        }
        parts
    }

    /// The row for how long the hotspot stays on without a guest.
    fn rest_row(&self, rest: Rest, live: bool, cx: &mut Context<Self>) -> Div {
        let picked = RESTS.iter().position(|(each, _)| *each == rest.minutes);
        let shown: SharedString = match (picked, rest.minutes) {
            (Some(picked), _) => RESTS[picked].1.into(),
            (None, minutes) => fill(
                "{count} minutes",
                &[("count", &minutes.unwrap_or_default().to_string())],
            )
            .into(),
        };
        let row = self
            .row(
                "hotspot-rest",
                None,
                "Turn off without guests",
                Some(tr("Once no device has been on it for this long").into()),
                (false, true),
            )
            .child(self.value(shown))
            .child(self.chevron());
        let row = self.live(row, live, cx, move |this, _, cx| {
            this.show(
                Dialog::Pick {
                    title: "Turn off without guests".into(),
                    options: RESTS.iter().map(|(_, label)| (*label).into()).collect(),
                    picked: picked.unwrap_or(RESTS.len()),
                    pick: Rc::new(|this, option, _, cx| {
                        this.set_rest(
                            Rest {
                                minutes: RESTS[option].0,
                            },
                            cx,
                        )
                    }),
                },
                cx,
            )
        });
        div().child(self.separator(0.)).child(row)
    }

    /// Keeps `rest` for the service, which reads it with its next count.
    fn set_rest(&mut self, rest: Rest, cx: &mut Context<Self>) {
        match rest.save() {
            Ok(()) => self.links.hotspot.rest = Some(rest),
            Err(error) => {
                eprintln!("settings: saving the hotspot's rest: {error}");
                self.note(
                    fill(
                        "Could not change it: {why}",
                        &[("why", &say("it did not work"))],
                    ),
                    cx,
                );
            }
        }
        cx.notify();
    }

    /// The rows guests' devices ask about: the name, the password, the band.
    fn hotspot_setup(&self, state: &hotspot::State, live: bool, cx: &mut Context<Self>) -> Div {
        let (name, band) = self.hotspot_shown();
        let mut rows: Vec<Stateful<Div>> = Vec::new();
        let row = self
            .row(
                "hotspot-name",
                Some(Icon::Wifi),
                "Network name",
                None,
                (true, false),
            )
            .child(self.value(name))
            .child(self.chevron());
        rows.push(self.live(row, live, cx, |this, window, cx| {
            this.ask_hotspot_name(window, cx)
        }));
        let row = self
            .row(
                "hotspot-password",
                Some(Icon::Key),
                "Password",
                Some(tr("Tap to see or change it").into()),
                (false, !state.five),
            )
            .child(self.chevron());
        rows.push(self.live(row, live, cx, |this, window, cx| {
            this.ask_hotspot_password(window, cx)
        }));
        if state.five {
            let picked = BANDS
                .iter()
                .position(|(each, _)| *each == band)
                .unwrap_or(0);
            let row = self
                .row(
                    "hotspot-band",
                    Some(Icon::Network),
                    "Band",
                    Some(tr("2.4 GHz reaches further, 5 GHz is faster").into()),
                    (false, true),
                )
                .child(self.value(BANDS[picked].1))
                .child(self.chevron());
            rows.push(self.live(row, live, cx, move |this, _, cx| {
                this.show(
                    Dialog::Pick {
                        title: "Band".into(),
                        options: BANDS.iter().map(|(_, label)| (*label).into()).collect(),
                        picked,
                        pick: Rc::new(|this, option, _, cx| {
                            this.change_hotspot(move |setup| setup.band = BANDS[option].0, cx)
                        }),
                    },
                    cx,
                )
            }));
        }
        self.rows_island(rows.into_iter(), SEPARATOR, |row, _| row)
    }

    /// Who is on the hotspot, as its switch says while it is on.
    fn hotspot_guests(&self) -> SharedString {
        match self.links.hotspot.guests {
            None => tr("On").into(),
            Some(0) => tr("On, no device connected").into(),
            Some(1) => tr("1 device connected").into(),
            Some(count) => fill(
                "{count} devices connected",
                &[("count", &count.to_string())],
            )
            .into(),
        }
    }

    /// The hotspot's name and band: as it is kept, else as suggested.
    fn hotspot_shown(&self) -> (String, Band) {
        let saved = (self.wifi.state.hotspot.as_ref()).and_then(|state| state.saved.as_ref());
        match (saved, &self.links.hotspot.suggested) {
            (Some(saved), _) => (saved.name(), saved.band),
            (None, Some(suggested)) => (suggested.name.clone(), suggested.band),
            (None, None) => Default::default(),
        }
    }

    /// Text between islands that says what a switch means.
    pub(super) fn remark(&self, text: &'static str) -> Div {
        div()
            .px(px(ROW_PAD))
            .text_size(px(14.))
            .text_color(solid(self.look.palette.secondary))
            .child(say(text))
    }

    /// Hotspot's line under its title on the home screen.
    pub(super) fn hotspot_summary(&self) -> Option<SharedString> {
        let state = self.wifi.state.hotspot.as_ref()?;
        Some(match state.phase {
            Some(Phase::On) => tr("On").into(),
            Some(_) => tr("Switching…").into(),
            None if state.saved.is_some() => tr("Off").into(),
            None => return None,
        })
    }

    /// The hotspot's settings with its password: as NetworkManager keeps
    /// them, else as suggested.
    fn hotspot_now(&self) -> impl Future<Output = Result<Setup, &'static str>> + use<> {
        let link = self.wifi.link.clone();
        let saved = (self.wifi.state.hotspot.as_ref()).and_then(|state| state.saved.clone());
        let suggested = self.links.hotspot.suggested.clone();
        async move {
            let Some(saved) = saved else {
                return suggested.ok_or("no password could be made up");
            };
            let nm = link.as_ref().and_then(|link| link.hosts());
            let nm = nm.ok_or("NetworkManager stopped")?;
            match nm.password(&saved.id).await {
                Ok(password) => Ok(Setup {
                    name: saved.name(),
                    password: password.unwrap_or_default(),
                    band: saved.band,
                }),
                Err(error) => Err(refused(&error)),
            }
        }
    }

    fn ask_hotspot_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (name, _) = self.hotspot_shown();
        self.output_field
            .update(cx, |field, cx| field.set_text(name, cx));
        self.show(
            Dialog::TextEdit {
                title: "Network name".into(),
                detail: "What your guests' devices list. Up to 32 characters",
                valid: Rc::new(|name| hotspot::valid_name(name.trim())),
                save: Rc::new(|this, name, cx| {
                    this.change_hotspot(move |setup| setup.name = name.trim().to_owned(), cx)
                }),
            },
            cx,
        );
        window.focus(&self.output_field.focus_handle(cx), cx);
    }

    /// Shows the password in a field to read or change: NetworkManager is
    /// asked for it only now.
    fn ask_hotspot_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.hotspot_now();
        self.links.hotspot.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let now = now.await;
            let _ = this.update_in(cx, |view, window, cx| {
                let password = match now {
                    Ok(setup) => setup.password,
                    Err(why) => {
                        return view.note(
                            fill("Could not read the password: {why}", &[("why", &say(why))]),
                            cx,
                        );
                    }
                };
                view.output_field
                    .update(cx, |field, cx| field.set_text(password, cx));
                view.show(
                    Dialog::TextEdit {
                        title: "Password".into(),
                        detail: "8 to 63 letters, digits or signs, no umlauts. After a change your guests join again",
                        valid: Rc::new(hotspot::valid_password),
                        save: Rc::new(|this, password, cx| {
                            this.change_hotspot(move |setup| setup.password = password, cx)
                        }),
                    },
                    cx,
                );
                window.focus(&view.output_field.focus_handle(cx), cx);
            });
        }));
    }

    /// Changes the hotspot as `edit` does and has NetworkManager keep it;
    /// one that runs starts again with the change.
    fn change_hotspot(&mut self, edit: impl FnOnce(&mut Setup) + 'static, cx: &mut Context<Self>) {
        let Some((link, device)) = self.wifi_link() else {
            return;
        };
        let state = self.wifi.state.hotspot.clone().unwrap_or_default();
        let now = self.hotspot_now();
        // Its code would no longer join it.
        self.hide_shared(cx);
        self.links.hotspot.busy = true;
        self.links.hotspot.failed = None;
        cx.notify();
        self.links.hotspot.changing = Some(cx.spawn(async move |this, cx| {
            let changed = async {
                let nm = link.hosts().ok_or("NetworkManager stopped")?;
                let mut setup = now.await?;
                let before = setup.clone();
                edit(&mut setup);
                let kept = match &state.saved {
                    Some(_) if setup == before => return Ok(()),
                    Some(saved) => nm.change_hotspot(&saved.id, &setup).await,
                    None => match nm.kept_hotspot().await {
                        Ok(Some(id)) => nm.change_hotspot(&id, &setup).await,
                        Ok(None) => nm.add_hotspot(&setup).await.map(drop),
                        Err(error) => Err(error),
                    },
                };
                kept.map_err(|error| refused(&error))?;
                if let (Some(saved), Some(Phase::Starting | Phase::On)) =
                    (&state.saved, state.phase)
                {
                    nm.start_hotspot(&saved.id, &device).await.map_err(why)?;
                }
                Ok(())
            }
            .await;
            let _ = this.update(cx, |view, cx| {
                view.links.hotspot.busy = false;
                if let Err(why) = changed {
                    let why: &'static str = why;
                    view.note(
                        fill("Could not change it: {why}", &[("why", &say(why))]),
                        cx,
                    );
                }
                cx.notify();
            });
        }));
    }

    /// Switches the hotspot on, set up as suggested when it never was, or
    /// off.
    fn set_hotspot(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some((link, device)) = self.wifi_link() else {
            return;
        };
        let state = self.wifi.state.hotspot.clone().unwrap_or_default();
        let suggested = self.links.hotspot.suggested.clone();
        self.links.hotspot.busy = true;
        self.links.hotspot.failed = None;
        cx.notify();
        self.links.hotspot.changing = Some(cx.spawn(async move |this, cx| {
            let switched = async {
                let nm = link.hosts().ok_or("NetworkManager stopped")?;
                if !on {
                    return match &state.active {
                        Some(active) => {
                            (nm.stop_hotspot(active).await).map_err(|error| refused(&error))
                        }
                        None => Ok(()),
                    };
                }
                let id = match (&state.saved, &suggested) {
                    (Some(saved), _) => saved.id.clone(),
                    (None, Some(setup)) => {
                        let kept = nm.kept_hotspot().await;
                        match kept.map_err(|error| refused(&error))? {
                            // One made a moment ago, which did not start.
                            Some(id) => id,
                            None => {
                                (nm.add_hotspot(setup).await).map_err(|error| refused(&error))?
                            }
                        }
                    }
                    (None, None) => return Err("no password could be made up"),
                };
                nm.start_hotspot(&id, &device).await.map_err(why)
            }
            .await;
            let _ = this.update(cx, |view, cx| {
                view.links.hotspot.busy = false;
                if let Err(why) = switched {
                    if on {
                        view.links.hotspot.failed = Some(why);
                    }
                    let failed = if on {
                        "Could not turn the hotspot on: {why}"
                    } else {
                        "Could not turn the hotspot off: {why}"
                    };
                    view.note(fill(failed, &[("why", &say(why))]), cx);
                }
                cx.notify();
            });
        }));
    }
}

/// Why the hotspot did not start, for a note.
fn why(failure: Failure) -> &'static str {
    failure.label()
}
