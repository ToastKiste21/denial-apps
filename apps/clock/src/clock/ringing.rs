//! Full-screen ringing alert view for alarms and finished timers.
//!
//! Works over the mobile lock screen when Denial shows Clock above the lock
//! layer, and full-window on desktop. Owns its own entity so the subtle
//! breathing pulse animation only redraws this view.

use std::rc::Rc;
use std::time::Instant;

use denial_clock::model::{AlertKind, RingingAlert};
use denial_clock::schedule::{format_time, now_epoch_secs};
use denial_clock::tz::local_datetime;
use denial_look::mobile::{GESTURE_INSET, TOUCH};
use denial_look::words::{fill, tr};
use denial_look::{Look, Tween, decelerate, motion as look_motion, palette};
use denial_look_gpui::{Icon, backing, control_fill, icon, island, motion, solid};
use gpui::{Context, EventEmitter, FontWeight, Window, canvas, div, prelude::*, px};

use super::parts::ink;
use crate::draw;

const SNOOZE: f32 = 62.0;
const DISMISS: f32 = 66.0;
const GAP: f32 = 14.0;
const BADGE: f32 = 44.0;
/// The time, at its largest.
const TIME: f32 = 76.0;
const TIME_LINE: f32 = 1.2;
const DATE: f32 = 26.0;

/// How the parts are placed, so that every button is in the window whatever
/// its size: large interfaces and a phone on its side leave little height.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    /// The time on the left, the buttons on the right.
    beside: bool,
    top: f32,
    bottom: f32,
    /// Text size of the time.
    time: f32,
}

impl Shape {
    fn new(width: f32, height: f32, status: f32, more: bool, letters: usize) -> Self {
        let buttons = Self::buttons(more);
        let (top, bottom) = (status + 36.0, GESTURE_INSET + 28.0);
        let read = |time: f32| BADGE + GAP + time * TIME_LINE + DATE;
        // The largest time the width has room for, a digit being about 0.62
        // of its height.
        let by_width = |width: f32| (width / (letters.max(1) as f32 * 0.62)).clamp(28.0, TIME);
        if top + read(by_width(width - 48.0)) + 24.0 + buttons + bottom <= height {
            return Self {
                beside: false,
                top,
                bottom,
                time: by_width(width - 48.0),
            };
        }
        // Upright but low, and too narrow for two columns: smaller, and
        // closer to the edges.
        let (top, bottom) = (status + 10.0, GESTURE_INSET + 8.0);
        let room = |under: f32| {
            ((height - top - bottom - under - BADGE - GAP - DATE) / TIME_LINE).max(0.0)
        };
        let beside = width > height;
        let time = if beside {
            by_width((width - 72.0) / 2.0).min(room(0.0))
        } else {
            by_width(width - 48.0).min(room(buttons + 12.0))
        };
        Self {
            beside,
            top,
            bottom,
            time,
        }
    }

    fn buttons(more: bool) -> f32 {
        SNOOZE + GAP + DISMISS + if more { GAP + TOUCH } else { 0.0 }
    }

    /// What the parts take in height.
    #[cfg(test)]
    fn height(self, more: bool) -> f32 {
        let read = BADGE + GAP + self.time * TIME_LINE + DATE;
        let buttons = Self::buttons(more);
        let parts = if self.beside {
            read.max(buttons)
        } else {
            read + buttons
        };
        self.top + parts + self.bottom
    }
}

pub enum RingingEvent {
    Snooze(String),
    AddMinute(String),
    Dismiss(String),
    DismissAll,
}

pub struct RingingView {
    pub look: Rc<Look>,
    pub twenty_four: bool,
    pub locked: bool,
    pub status_top: f32,
    pub alerts: Vec<RingingAlert>,
    started: Instant,
    entered: Tween,
}

impl EventEmitter<RingingEvent> for RingingView {}

impl RingingView {
    pub fn new(look: Rc<Look>, twenty_four: bool) -> Self {
        let entered = look.tween(look_motion::IN);
        Self {
            look,
            twenty_four,
            locked: false,
            status_top: 0.0,
            alerts: Vec::new(),
            started: Instant::now(),
            entered,
        }
    }

    pub fn set_alerts(&mut self, alerts: Vec<RingingAlert>, cx: &mut Context<Self>) {
        if self.alerts != alerts {
            if self.alerts.is_empty() && !alerts.is_empty() {
                self.started = Instant::now();
                self.entered = self.look.tween(look_motion::IN);
            }
            self.alerts = alerts;
            cx.notify();
        }
    }
}

impl Render for RingingView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = self.look.clone();
        let Some(alert) = self.alerts.first().cloned() else {
            return div().size_full();
        };

        let now_instant = Instant::now();
        let animated = !look.reduced_motion();
        let elapsed = self.started.elapsed().as_secs_f32();
        let phase = if animated {
            (elapsed / 2.6).fract()
        } else {
            0.35
        };
        let enter = decelerate(self.entered.progress(now_instant));
        let rise = look_motion::IN_RISE * (1.0 - enter);
        motion::drive(window, animated || self.entered.running(now_instant));

        let now = local_datetime(now_epoch_secs());
        let big_time = match alert.kind {
            AlertKind::Alarm => format_time(alert.hour, alert.minute, self.twenty_four),
            AlertKind::Timer => format_time(now.hour, now.minute, self.twenty_four),
        };
        let title: String = match alert.kind {
            AlertKind::Alarm => {
                if alert.label.is_empty() {
                    tr("Alarm").to_owned()
                } else {
                    alert.label.clone()
                }
            }
            AlertKind::Timer => {
                if alert.label.is_empty() {
                    tr("Timer finished").to_owned()
                } else {
                    format!("{} · {}", tr("Timer finished"), alert.label)
                }
            }
        };
        let glyph = match alert.kind {
            AlertKind::Alarm => Icon::Bell,
            AlertKind::Timer => Icon::Timer,
        };

        let draw_ink = ink(&look);
        let id_primary = alert.id.clone();
        let id_dismiss = alert.id.clone();
        let extra_count = self.alerts.len().saturating_sub(1);

        let snooze_label = match alert.kind {
            AlertKind::Alarm => fill(
                "Snooze ({min} min)",
                &[("min", &alert.snooze_minutes.max(1).to_string())],
            ),
            AlertKind::Timer => tr("+1 min").to_owned(),
        };

        let primary_action = div()
            .id("ringing-snooze")
            .w_full()
            .max_w(px(340.))
            .h(px(SNOOZE))
            .rounded_full()
            .bg(control_fill(&look))
            .border_1()
            .border_color(solid(look.palette.foreground).opacity(0.14))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(18.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(solid(look.palette.foreground))
            .cursor_pointer()
            .active(|s| s.opacity(0.75))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                match alert.kind {
                    AlertKind::Alarm => cx.emit(RingingEvent::Snooze(id_primary.clone())),
                    AlertKind::Timer => cx.emit(RingingEvent::AddMinute(id_primary.clone())),
                }
            }))
            .child(snooze_label);

        let dismiss_action = div()
            .id("ringing-dismiss")
            .w_full()
            .max_w(px(340.))
            .h(px(DISMISS))
            .rounded_full()
            .bg(solid(look.accent))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(19.))
            .font_weight(FontWeight::BOLD)
            .text_color(solid(look.on_accent))
            .cursor_pointer()
            .active(|s| s.opacity(0.8))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(RingingEvent::Dismiss(id_dismiss.clone()));
            }))
            .child(tr("Dismiss"));

        let dismiss_all = (extra_count > 0).then(|| {
            div()
                .id("ringing-dismiss-all")
                .h(px(TOUCH))
                .px(px(20.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(solid(palette::DESTRUCTIVE))
                .cursor_pointer()
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(RingingEvent::DismissAll);
                }))
                .child(format!("{} (+{extra_count})", tr("Dismiss all")))
        });

        let viewport = window.viewport_size();
        let shape = Shape::new(
            f32::from(viewport.width),
            f32::from(viewport.height),
            self.status_top,
            extra_count > 0,
            big_time.chars().count(),
        );

        // Top badge.
        let badge = div()
            .relative()
            .top(px(-rise))
            .opacity(enter)
            .max_w_full()
            .child(
                island(&look)
                    .h(px(BADGE))
                    .max_w_full()
                    .px(px(18.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icon(glyph, px(20.), solid(look.accent_text)))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(solid(look.palette.foreground))
                            .child(title),
                    ),
            );
        // Center huge time display.
        let time = div()
            .relative()
            .top(px(rise * 0.6))
            .opacity(enter)
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .text_size(px(shape.time))
                    .line_height(px(shape.time * TIME_LINE))
                    .whitespace_nowrap()
                    .font_weight(FontWeight::BOLD)
                    .text_color(solid(look.palette.foreground))
                    .child(big_time),
            )
            .child(
                div()
                    .text_size(px(16.))
                    .line_height(px(DATE))
                    .text_color(solid(look.palette.secondary))
                    .child(now.date_text()),
            );
        // Bottom action stack.
        let actions = div()
            .relative()
            .top(px(look_motion::BOTTOM_TRAVEL * (1.0 - enter)))
            .opacity(enter)
            .flex()
            .flex_col()
            .items_center()
            .gap(px(GAP))
            .child(primary_action)
            .child(dismiss_action)
            .children(dismiss_all);

        let screen = div()
            .size_full()
            .relative()
            .bg(backing(&look))
            .flex()
            .items_center()
            .pt(px(shape.top))
            .pb(px(shape.bottom))
            .px(px(24.))
            .child(
                // Ambient breathing wave rings behind the clock readout.
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, window, _| {
                                draw::ringing_waves(bounds, phase, draw_ink, window);
                            },
                        )
                        .size(px(420.)),
                    ),
            );
        if shape.beside {
            screen
                .gap(px(24.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(GAP))
                        .child(badge)
                        .child(time),
                )
                .child(actions.flex_1().min_w_0())
        } else {
            screen
                .flex_col()
                .justify_between()
                .child(badge)
                .child(time)
                .child(actions.w_full())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_button_is_in_the_window() {
        // Upright and on its side, from the usual size up to 200 %.
        for (width, height, status) in [
            (548.0, 1218.0, 36.0),
            (457.0, 1016.0, 36.0),
            (343.0, 762.0, 36.0),
            (762.0, 343.0, 0.0),
            (1016.0, 457.0, 0.0),
            (762.0, 343.0, 36.0),
        ] {
            for more in [false, true] {
                for letters in ["05:30".len(), "12:30 PM".len()] {
                    let shape = Shape::new(width, height, status, more, letters);
                    assert!(shape.height(more) <= height, "{width}x{height} {shape:?}");
                    assert!(shape.time >= 44.0, "{width}x{height} {shape:?}");
                    assert!(if height < 400.0 {
                        shape.beside
                    } else {
                        !shape.beside || width > height
                    });
                }
            }
        }
    }

    #[test]
    fn with_room_enough_nothing_changes() {
        let shape = Shape::new(548.0, 1218.0, 36.0, true, 5);
        assert_eq!((shape.beside, shape.time, shape.top), (false, TIME, 72.0));
    }
}
