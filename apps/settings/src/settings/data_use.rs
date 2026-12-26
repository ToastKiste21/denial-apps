//! What Mobile network shows of the data used this month, and what the user
//! wants done about it: the day their month begins, an amount to be told
//! at, and one to switch mobile data off at. `denial-data-use` counts and
//! acts; Settings reads its ledger and writes its plan
//! (`denial_data_use`). Without the service nothing is counted, and the
//! page says that in place of settings that would do nothing.

use std::rc::Rc;
use std::time::Duration;

use denial_data_use::{Date, Ledger, Plan, SERVICE, typed, written};
use denial_look::words::{fill, tr};
use denial_look_gpui::{Icon, say};
use gpui::{Context, Div, Focusable, SharedString, Stateful, Task, Window, prelude::*};

use super::parts::{ROW_GAP, ROW_PAD, TILE};
use super::{Dialog, Settings};
use crate::clock;

const READ_EVERY: Duration = Duration::from_secs(2);
/// The service is asked for this many readings apart.
const ASK_EVERY: usize = 5;
/// Where a row's separator starts: after its icon tile.
const SEPARATOR: f32 = ROW_PAD + TILE + ROW_GAP;

#[derive(Default)]
pub(super) struct DataUse {
    ledger: Ledger,
    plan: Plan,
    /// The service counts; None until asked.
    pub counted: Option<bool>,
    reading: Option<Task<()>>,
}

/// Which amount of the plan a row sets.
#[derive(Clone, Copy)]
enum Amount {
    Warn,
    Stop,
}

impl Amount {
    fn of(self, plan: &mut Plan) -> &mut Option<u64> {
        match self {
            Amount::Warn => &mut plan.warn,
            Amount::Stop => &mut plan.stop,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Amount::Warn => "Warn at",
            Amount::Stop => "Switch off at",
        }
    }
}

/// Whether the service has its name on the session bus.
pub(super) async fn counted() -> bool {
    let asked = async {
        let bus = zbus::Connection::session().await?;
        let name = SERVICE.try_into()?;
        zbus::fdo::DBusProxy::new(&bus)
            .await?
            .name_has_owner(name)
            .await
            .map_err(zbus::Error::from)
    };
    asked.await.unwrap_or(false)
}

impl Settings {
    /// Reads what was used while Mobile network shows: the ledger, and what
    /// came since the service last wrote it.
    pub(super) fn follow_data_use(&mut self, cx: &mut Context<Self>) {
        if !self.screen.shows_mobile() {
            self.links.data_use.reading = None;
            return;
        }
        if self.links.data_use.reading.is_some() {
            return;
        }
        self.links.data_use.plan = Plan::load();
        self.links.data_use.reading = Some(cx.spawn(async move |this, cx| {
            for reading in 0usize.. {
                let Ok(interface) = this.update(cx, |view, _| view.mobile.state.interface.clone())
                else {
                    return;
                };
                let ledger = cx
                    .background_spawn(async move {
                        let mut ledger = Ledger::load();
                        if let Some(today) = Date::today().filter(|_| ledger.since.is_some()) {
                            ledger.take(Some(&interface), today);
                        }
                        ledger
                    })
                    .await;
                let asked = match reading % ASK_EVERY {
                    0 => Some(cx.background_spawn(counted()).await),
                    _ => None,
                };
                let taken = this.update(cx, |view, cx| {
                    let page = &mut view.links.data_use;
                    let counted = asked.or(page.counted);
                    if page.ledger != ledger || page.counted != counted {
                        (page.ledger, page.counted) = (ledger, counted);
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

    /// The data used, under its chip; nothing until the service was asked
    /// for.
    pub(super) fn data_use_island(&self, live: bool, cx: &mut Context<Self>) -> Vec<Div> {
        let page = &self.links.data_use;
        let (Some(counted), Some(today)) = (page.counted, Date::today()) else {
            return Vec::new();
        };
        let mut rows: Vec<Stateful<Div>> = Vec::new();
        if let Some(since) = page.ledger.since {
            let start = today.month_start(page.plan.first_day);
            let used = page.ledger.used(start);
            let since = clock::day_named(&since.max(start).to_string());
            let detail = fill(
                "Received {received}, sent {sent}. Your provider may count a little differently",
                &[
                    ("received", &written(used.received)),
                    ("sent", &written(used.sent)),
                ],
            );
            rows.push(
                self.row(
                    "data-used",
                    Some(Icon::Network),
                    fill("Used since {day}", &[("day", &since)]),
                    Some(detail.into()),
                    (true, false),
                )
                .child(self.value(written(used.total()))),
            );
        }
        if counted {
            rows.push(self.first_day_row(live, cx));
            rows.push(self.amount_row(Amount::Warn, "A notification, once a month", live, cx));
            rows.push(self.amount_row(
                Amount::Stop,
                "Mobile data goes off by itself. You can turn it on again",
                live,
                cx,
            ));
        } else {
            rows.push(self.row(
                "data-uncounted",
                Some(Icon::Alert),
                "Data is not being counted",
                Some(tr("The service denial-data-use does not run").into()),
                (false, false),
            ));
        }
        // The first and the last row are rounded as the island is.
        let count = rows.len();
        let radius = self.row_radius();
        let rows = rows.into_iter().enumerate().map(|(ix, row)| {
            row.when(ix == 0, |row| row.rounded_t(radius))
                .when(ix + 1 == count, |row| row.rounded_b(radius))
        });
        vec![
            self.chip_row("Data used"),
            self.rows_island(rows, SEPARATOR, |row, _| row),
        ]
    }

    fn first_day_row(&self, live: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let first = self.links.data_use.plan.first_day.clamp(1, 31);
        let row = self
            .row(
                "data-first-day",
                Some(Icon::Recent),
                "First day of the month",
                Some(tr("When your plan's data starts afresh").into()),
                (false, false),
            )
            .child(self.value(first.to_string()))
            .child(self.chevron());
        self.live(row, live, cx, move |this, _, cx| {
            this.show(
                Dialog::Pick {
                    title: "First day of the month".into(),
                    options: (1..=31).map(|day| day.to_string().into()).collect(),
                    picked: usize::from(first - 1),
                    pick: Rc::new(|this, option, _, cx| {
                        this.change_plan(|plan| plan.first_day = option as u8 + 1, cx)
                    }),
                },
                cx,
            )
        })
    }

    fn amount_row(
        &self,
        amount: Amount,
        detail: &'static str,
        live: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut plan = self.links.data_use.plan;
        let set: SharedString = match *amount.of(&mut plan) {
            Some(bytes) => written(bytes).into(),
            None => say("Off"),
        };
        let glyph = match amount {
            Amount::Warn => Icon::Bell,
            Amount::Stop => Icon::Power,
        };
        let row = self
            .row(
                amount.title(),
                Some(glyph),
                amount.title(),
                Some(tr(detail).into()),
                (false, false),
            )
            .child(self.value(set))
            .child(self.chevron());
        self.live(row, live, cx, move |this, window, cx| {
            this.ask_amount(amount, window, cx)
        })
    }

    /// Asks for an amount in GB; none switches it off.
    fn ask_amount(&mut self, amount: Amount, window: &mut Window, cx: &mut Context<Self>) {
        let mut plan = self.links.data_use.plan;
        let set = amount.of(&mut plan).map_or(String::new(), |bytes| {
            denial_look::words::numeral((bytes as f64 / 1e9).to_string())
        });
        self.output_field
            .update(cx, |field, cx| field.set_text(set, cx));
        self.show(
            Dialog::TextEdit {
                title: amount.title().into(),
                detail: "In GB, such as 5 or 7.5. Leave it empty to switch this off",
                valid: Rc::new(|text| text.trim().is_empty() || typed(text).is_some()),
                save: Rc::new(move |this, text, cx| {
                    this.change_plan(|plan| *amount.of(plan) = typed(&text), cx)
                }),
            },
            cx,
        );
        window.focus(&self.output_field.focus_handle(cx), cx);
    }

    /// Changes the plan as `edit` does; the service reads it with its next
    /// count. What cannot be written goes back.
    fn change_plan(&mut self, edit: impl FnOnce(&mut Plan), cx: &mut Context<Self>) {
        let before = self.links.data_use.plan;
        edit(&mut self.links.data_use.plan);
        if let Err(error) = self.links.data_use.plan.save() {
            eprintln!("settings: saving the data plan: {error}");
            self.links.data_use.plan = before;
            self.note(
                fill(
                    "Could not change it: {why}",
                    &[("why", &say("it did not work"))],
                ),
                cx,
            );
        }
        cx.notify();
    }
}
