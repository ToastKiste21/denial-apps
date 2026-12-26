//! The home screen: the pages in one island per group, each group's name
//! inside its island, and what search finds (`crate::search`).

use denial_look::INSET;
use denial_look::words::fill;
use denial_look_gpui::say;
use denial_look_gpui::{Icon, control_fill, icon, island, solid};
use gpui::{Context, Div, SharedString, div, prelude::*, px};

use super::parts::{ICON, ROW_GAP, TILE};
use super::{Layer, Screen, Settings};
use crate::battery::Charge;
use crate::catalog::{self, Content, GROUPS, Page};
use crate::location::{self, Gps};
use crate::mobile::{self, Calls};
use crate::search::{Hit, Index, Row};

/// A row's tile where the list is the whole window; beside a page it is
/// `TILE`, which leaves the names more of the list's width.
const HOME_TILE: f32 = 40.0;

impl Settings {
    /// The home screen's islands, top to bottom: the groups, or what search
    /// finds.
    pub(super) fn home(
        &self,
        selected: Option<&str>,
        layer: Layer,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        // Beside a page the search field is always there.
        if (self.searching || self.wide) && self.index.is_some() {
            return self.found(selected, layer, cx);
        }
        let alert = self.storage_warning(layer, cx);
        let groups = GROUPS.iter().filter_map(|group| {
            let pages: Vec<&'static Page> = group
                .pages
                .iter()
                .filter(|page| catalog::shown(page))
                .collect();
            // A group this machine has nothing of is not listed.
            if pages.is_empty() {
                return None;
            }
            let count = pages.len();
            let rows = pages.into_iter().enumerate().map(|(ix, page)| {
                let summary = match page.content {
                    Content::Wifi => self.wifi_summary(),
                    Content::Mobile => self.mobile_summary(),
                    Content::Location => self.location_summary(),
                    Content::Bluetooth => self.bluetooth_summary(),
                    Content::Hotspot => self.hotspot_summary(),
                    Content::Battery => self.battery_summary(),
                    Content::About => self.about_summary(),
                    Content::Storage => self.storage_summary(),
                    Content::Plugins => self.plugins_summary(),
                    Content::Developer => self.developer_summary(),
                    Content::Android(_) => Some(self.android_summary()),
                    Content::Monitor(_) => self.monitor_summary(),
                    Content::Settings(_)
                    | Content::Apps(_)
                    | Content::AboutDenial
                    | Content::Nfc
                    | Content::Lights
                    | Content::Color
                    | Content::Display
                    | Content::OutputConfiguration
                    | Content::Input
                    | Content::Permissions
                    | Content::Profile
                    | Content::Environment
                    | Content::Shortcuts
                    | Content::Hidden(_)
                    | Content::Unavailable => None,
                };
                // Beside a page a row says only what it found: the
                // page's own description does not fit the list there.
                let summary = if self.wide {
                    summary
                } else {
                    Some(summary.unwrap_or(catalog::summary(page).into()))
                };
                self.page_row(
                    page,
                    summary,
                    (self.wide && ix == 0, ix + 1 == count),
                    selected == Some(page.id),
                    layer,
                    cx,
                )
            });
            Some(self.group(group.title, rows))
        });
        // First, where it is seen without looking for it.
        alert.into_iter().chain(groups).collect()
    }

    /// A row that opens Storage, while it is running out.
    fn storage_warning(&self, layer: Layer, cx: &mut Context<Self>) -> Option<Div> {
        let (title, detail) = self.storage_alert()?;
        let page = catalog::page("storage")?;
        let row = self.nav_row(
            "storage-alert",
            Icon::Alert,
            title,
            Some(detail.into()),
            (true, true),
        );
        let row = if layer.live() {
            self.tappable(row, cx, move |this, window, cx| {
                this.open(Screen::Page(page), window, cx)
            })
        } else {
            row
        };
        Some(island(&self.look).child(row))
    }

    /// `rows` in an island named `label`. Where the list is the whole
    /// window the name is inside its island; beside a page it is a chip
    /// over the island, as the page names its sections.
    fn group(
        &self,
        label: impl Into<SharedString>,
        rows: impl Iterator<Item = impl IntoElement>,
    ) -> Div {
        if self.wide {
            div()
                .flex()
                .flex_col()
                .gap(px(INSET))
                .child(self.chip_row(label).pl(px(self.nav_side())))
                .child(self.rows(island(&self.look), rows))
        } else {
            self.rows(self.labelled(label), rows)
        }
    }

    /// `rows` in `island`, a hairline between each two.
    fn rows(&self, island: Div, rows: impl Iterator<Item = impl IntoElement>) -> Div {
        rows.enumerate().fold(island, |island, (ix, row)| {
            island
                .when(ix > 0, |island| {
                    island.child(self.separator(self.nav_side() + self.home_tile() + ROW_GAP))
                })
                .child(row)
        })
    }

    /// How large a row's tile is here; its separator starts after it.
    pub(super) fn home_tile(&self) -> f32 {
        if self.wide { TILE } else { HOME_TILE }
    }

    /// A row that opens `page`, saying `detail` under its title; faint and
    /// still when the page is not on the phone yet.
    fn page_row(
        &self,
        page: &'static Page,
        detail: Option<SharedString>,
        (first, last): (bool, bool),
        selected: bool,
        layer: Layer,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        // The shown page's row is filled and marked in the accent; both
        // fade from the row the selection leaves to the one it goes to.
        let (fill, accent) = (control_fill(&self.look), solid(self.look.accent));
        let radius = px(self.look.group_radius());
        let pad = self.nav_side();
        // Only the list beside a page selects a row; a phone's list never
        // does, and leaves the mark out.
        let mark = self.wide.then(|| {
            self.eased("selected", selected, move |at| {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .when(first, |mark| mark.rounded_t(radius))
                    .when(last, |mark| mark.rounded_b(radius))
                    .bg(fill)
                    .opacity(at)
                    .child(
                        div()
                            .absolute()
                            .left(px(4.))
                            .top(px(pad))
                            .bottom(px(pad))
                            .w(px(3.))
                            .rounded_full()
                            .bg(accent),
                    )
            })
        });
        let row = self
            .nav_row(page.id, page.icon, page.title, detail, (first, last))
            .relative()
            .children(mark);
        if matches!(page.content, Content::Unavailable) {
            row.opacity(0.5)
        } else if layer.live() {
            let row = self.tappable(row, cx, move |this, window, cx| {
                this.open(Screen::Page(page), window, cx)
            });
            if selected { row } else { self.hovered(row) }
        } else {
            row
        }
    }

    /// Looks up what is typed in the search field, for `found` to show.
    /// What there is to find is gathered anew for each search, and when the
    /// language changes.
    pub(super) fn look_up(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).text().trim().to_owned();
        if query.is_empty() {
            self.index = None;
            self.hits = Vec::new();
        } else {
            if self.index.as_ref().is_none_or(|index| !index.stands()) {
                self.index = Some(Index::new());
            }
            self.hits = self
                .index
                .as_ref()
                .map(|index| index.find(&query))
                .unwrap_or_default();
        }
        cx.notify();
    }

    /// Whether a row that its page draws itself is there, as far as is known
    /// before the page opens.
    fn drawn(&self, row: &Row) -> bool {
        let power = self.power.state.as_ref();
        let battery = power.and_then(|state| state.battery.as_ref());
        let calls = self.mobile.state.calls;
        match (row.page, row.title) {
            ("battery", "Charging options") => {
                power.is_some_and(|state| !state.charge_limits.is_empty() || state.can_hold)
            }
            ("battery", "Health") => battery.is_some_and(|battery| battery.health.is_some()),
            ("battery", "Charge cycles") => battery.is_some_and(|battery| battery.cycles.is_some()),
            ("battery", "Temperature") => {
                battery.is_some_and(|battery| battery.temperature.is_some())
            }
            ("battery", "Charging at") => {
                battery.is_some_and(|battery| battery.charge == Charge::Charging)
            }
            ("battery", "Using") => {
                battery.is_some_and(|battery| battery.charge == Charge::Draining)
            }
            ("battery", "Plugged into") => power.is_some_and(|state| state.plugged),
            ("display", "Shell size") => self.shell_grows(),
            ("wifi", "Private address for new networks") => self.offers_private_address(),
            // Of the network the phone is on.
            ("wifi", "Show as a QR code") => {
                let wifi = &self.wifi;
                wifi.link
                    .as_ref()
                    .is_some_and(|link| link.hosts().is_some())
                    && wifi.state.current.is_some()
            }
            ("bluetooth", "Visible to others") => {
                let adapter = self.bluetooth.state.adapter.as_ref();
                adapter.is_some_and(|adapter| adapter.powered)
            }
            ("hotspot", title) => {
                let hotspot = self.wifi.state.hotspot.as_ref();
                hotspot.is_some_and(|hotspot| match title {
                    "Band" => hotspot.five,
                    "Show as a QR code" => hotspot.saved.is_some(),
                    _ => true,
                })
            }
            ("location", "Locate this device") => {
                self.location.link.is_some() && self.location.state.gps != Gps::Unavailable
            }
            ("location", "Wi-Fi location") => {
                self.location.state.wifi.is_some() && location::geoclue()
            }
            ("mobile", "Modem lock") => self.links.modem.is_some(),
            // Without dmail the page says why, and nothing else.
            ("mobile", _) if self.mobile.link.is_none() => false,
            ("mobile", "Calls do not work on this phone yet") => {
                matches!(calls, Calls::Unproven | Calls::Silent)
            }
            ("mobile", "Emergency calls: never tested") => {
                calls != Calls::Unsaid && self.mobile.state.emergency_untested
            }
            ("mobile", "First day of the month" | "Warn at" | "Switch off at") => {
                self.links.data_use.counted != Some(false)
            }
            ("mobile", "Address" | "DNS" | "MTU" | "Data link" | "Connected for") => {
                self.mobile.state.data == mobile::Data::Connected
            }
            ("mobile", "Last refusal") => self.mobile.state.last_reject.1 > 0,
            ("mobile", "Last drop") => self.mobile.state.last_failure.1 > 0,
            _ => true,
        }
    }

    /// What search found: pages, then settings and the rows pages draw
    /// themselves, each opening its page, then what is not in Settings, with
    /// where it is.
    fn found(&self, selected: Option<&str>, layer: Layer, cx: &mut Context<Self>) -> Vec<Div> {
        let mut pages: Vec<&'static Page> = Vec::new();
        let mut rows = Vec::new();
        let mut places = Vec::new();
        for hit in &self.hits {
            match hit {
                Hit::Page(page) if catalog::shown(page) => pages.push(page),
                Hit::Setting(page, section, item) if catalog::shown(page) && self.applies(item) => {
                    let place = match catalog::heading(section) {
                        Some(section) => format!("{} · {}", say(page.title), say(section)),
                        None => say(page.title).to_string(),
                    };
                    rows.push((*page, item.title, place, section.disclosure));
                }
                Hit::Row(page, row) if catalog::shown(page) && self.drawn(row) => {
                    rows.push((*page, row.title, say(page.title).to_string(), None));
                }
                Hit::Place(place, said) => places.push((*place, said.clone())),
                _ => {}
            }
        }
        if pages.is_empty() && rows.is_empty() && places.is_empty() {
            return vec![self.notice_row("Nothing found")];
        }
        let mut islands = Vec::new();
        if !pages.is_empty() {
            let count = pages.len();
            let rows = pages.iter().enumerate().map(|(ix, page)| {
                self.page_row(
                    page,
                    Some(catalog::summary(page).into()),
                    (self.wide && ix == 0, ix + 1 == count),
                    selected == Some(page.id),
                    layer,
                    cx,
                )
            });
            islands.push(self.group(
                fill("Pages · {count}", &[("count", &count.to_string())]),
                rows,
            ));
        }
        if !rows.is_empty() {
            let count = rows.len();
            let rows =
                rows.into_iter()
                    .enumerate()
                    .map(|(ix, (page, title, place, disclosure))| {
                        let row = self.nav_row(
                            ("found", ix),
                            page.icon,
                            title,
                            Some(place.into()),
                            (self.wide && ix == 0, ix + 1 == count),
                        );
                        self.live(row, layer.live(), cx, move |this, window, cx| {
                            if let Some(title) = disclosure
                                && this.expanded_sections.insert(title)
                            {
                                cx.notify();
                            }
                            this.open(Screen::Page(page), window, cx)
                        })
                    });
            islands.push(self.group(
                fill("Settings · {count}", &[("count", &count.to_string())]),
                rows,
            ));
        }
        if !places.is_empty() {
            let count = places.len();
            let rows = places.into_iter().enumerate().map(|(ix, (place, said))| {
                let row = self.nav_row(
                    ("elsewhere", ix),
                    place.icon,
                    place.title,
                    Some(said),
                    (self.wide && ix == 0, ix + 1 == count),
                );
                match place.opens.and_then(catalog::page) {
                    Some(page) => self.live(row, layer.live(), cx, move |this, window, cx| {
                        this.open(Screen::Page(page), window, cx)
                    }),
                    None => row,
                }
            });
            islands.push(self.group(
                fill(
                    "Not in Settings · {count}",
                    &[("count", &count.to_string())],
                ),
                rows,
            ));
        }
        islands
    }

    /// The home screen's top group: the title and Search; while searching,
    /// the search field and a button that ends it. Beside a page the field
    /// is always there, over the list, and the button shows once it holds
    /// text.
    pub(super) fn home_top(&self, layer: Layer, cx: &mut Context<Self>) -> Div {
        let live = layer.live();
        if self.wide {
            let typed = !self.search.read(cx).text().is_empty();
            let field = self
                .field(
                    icon(Icon::Search, px(ICON), solid(self.look.palette.secondary)),
                    &self.search,
                )
                .h(px(40.));
            return self.top_row().px_0().child(field).children(typed.then(|| {
                self.icon_button("end-search", Icon::Close, live, cx, |this, window, cx| {
                    this.end_search(window, cx)
                })
            }));
        }
        if self.searching {
            return self
                .top_row()
                .child(self.field(
                    icon(Icon::Search, px(ICON), solid(self.look.palette.secondary)),
                    &self.search,
                ))
                .child(self.icon_button(
                    "end-search",
                    Icon::Close,
                    live,
                    cx,
                    |this, window, cx| this.end_search(window, cx),
                ));
        }
        self.top_row()
            .pl(px(17.))
            .child(self.title("Settings"))
            .child(
                self.icon_button("search", Icon::Search, live, cx, |this, window, cx| {
                    this.start_search(window, cx)
                }),
            )
    }
}
