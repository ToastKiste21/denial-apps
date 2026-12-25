//! Shared Islands UI primitives used across Clock screens.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use denial_look::mobile::TOUCH;
use denial_look::{HOVER_FILL, Look, PRESSED_FILL, lerp, lerp_rgb, palette};
use denial_look_gpui::{Icon, color, control_fill, control_radius, icon, solid};
use gpui::{
    AnimationExt, AnyElement, ClickEvent, Context, Div, ElementId, FontWeight, HitboxBehavior,
    Hsla, LongPressEvent, SpringAnimation, SpringConfig, Stateful, TouchPhase, Window, canvas, div,
    prelude::*, px,
};

use crate::assets::{ClockIcon, clock_icon};
use crate::draw::Ink;

pub fn ink(look: &Look) -> Ink {
    Ink {
        foreground: solid(look.palette.foreground),
        secondary: solid(look.palette.secondary),
        control: control_fill(look),
        accent: solid(look.accent),
    }
}

pub fn secondary(look: &Look) -> Hsla {
    solid(look.palette.secondary)
}

pub fn spring_config(look: &Look) -> Option<SpringConfig> {
    denial_look_gpui::motion::spring_control(look)
}

/// Applies pointer hover fill only in wide (desktop) mode; touchscreens avoid
/// sticky hover states.
pub fn hoverable(element: Stateful<Div>, look: &Look, wide: bool) -> Stateful<Div> {
    let hover = color(look.palette.foreground, HOVER_FILL);
    let pressed = color(look.palette.foreground, PRESSED_FILL);
    element
        .cursor_pointer()
        .when(wide, |el| el.hover(move |s| s.bg(hover)))
        .active(move |s| s.bg(pressed))
}

/// Spring-animated toggle switch matching Denial Settings.
pub fn toggle<V: 'static>(
    id: impl Into<ElementId>,
    look: &Look,
    on: bool,
    wide: bool,
    cx: &mut Context<V>,
    action: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
) -> Stateful<Div> {
    let id = id.into();
    let (track_w, track_h, pad) = if wide {
        (44.0f32, 26.0f32, 3.0f32)
    } else {
        (50.0f32, 30.0f32, 3.0f32)
    };
    let knob = track_h - 2.0 * pad;
    let travel = track_w - track_h;
    let accent = look.accent;
    let on_accent = look.on_accent;
    let fg = look.palette.foreground;
    let control = control_fill(look);
    let target = if on { 1.0 } else { 0.0 };

    let draw_switch = move |t: f32| {
        let t = t.clamp(0.0, 1.0);
        let track_bg = if t <= 0.01 {
            control
        } else {
            let a = control.to_rgb();
            let b = solid(accent).to_rgb();
            gpui::Rgba {
                r: lerp(a.r, b.r, t),
                g: lerp(a.g, b.g, t),
                b: lerp(a.b, b.b, t),
                a: lerp(a.a, b.a, t),
            }
            .into()
        };
        let knob_rgb = lerp_rgb(fg, on_accent, t);
        div()
            .w(px(track_w))
            .h(px(track_h))
            .rounded_full()
            .bg(track_bg)
            .relative()
            .child(
                div()
                    .absolute()
                    .top(px(pad))
                    .left(px(pad + travel * t))
                    .size(px(knob))
                    .rounded_full()
                    .bg(solid(knob_rgb)),
            )
    };

    let inner: AnyElement = match spring_config(look) {
        None => draw_switch(target).into_any_element(),
        Some(spring) => div()
            .with_spring(
                (id.clone(), "spring"),
                SpringAnimation::new(spring).to(target),
                move |_, t: f32| draw_switch(t),
            )
            .into_any_element(),
    };

    div()
        .id(id)
        .flex_none()
        .min_w(px(TOUCH))
        .min_h(px(TOUCH))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            action(view, window, cx);
        }))
        .child(inner)
}

/// The least a dialog keeps from the window's edges, and in a low window.
const DIALOG_MARGIN: f32 = 24.0;
const LOW_MARGIN: f32 = 8.0;
/// A window this low is a phone on its side.
const LOW: f32 = 480.0;
/// With less than this over the keyboard a dialog stays under it: neither
/// would be of use.
const OVER_KEYBOARD: f32 = 320.0;

/// Where a dialog can be: never taller than what the window shows, so its
/// buttons stay in reach, and over the keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Room {
    /// The most a dialog is tall.
    pub height: f32,
    /// What the keyboard covers under it.
    pub under: f32,
    /// What a dialog in the window's middle keeps from its edges.
    pub margin: f32,
}

impl Room {
    /// In a window `height` tall, `keyboard` of it covered: a dialog in the
    /// middle, or, without `top`, what stays free over a sheet.
    pub fn new(height: f32, keyboard: f32, top: Option<f32>) -> Self {
        let under = if height - keyboard >= OVER_KEYBOARD {
            keyboard
        } else {
            0.0
        };
        let margin = if height < LOW {
            LOW_MARGIN
        } else {
            DIALOG_MARGIN
        };
        let kept = top.map_or(2.0 * margin, |top| top + margin);
        Self {
            height: (height - under - kept).max(0.0),
            under,
            margin,
        }
    }
}

/// How fast a held button counts.
const COUNTS_EVERY: Duration = Duration::from_millis(110);
/// A button not drawn for so many steps is gone, and the finger's lifting
/// may never be heard.
const UNSEEN: u32 = 8;

/// A finger resting on a button that counts: it counts on until the finger
/// lifts. One for the buttons of a view.
#[derive(Clone, Default)]
pub struct Hold(Rc<Held>);

#[derive(Default)]
struct Held {
    /// Goes up with every hold and every end of one.
    turn: Cell<u32>,
    drawn: Cell<bool>,
}

impl Hold {
    fn begin(&self) -> u32 {
        self.end();
        self.0.turn.get()
    }

    fn end(&self) {
        self.0.turn.set(self.0.turn.get().wrapping_add(1));
    }

    /// Whether the hold `turn` is due a step: none once it ended or its
    /// button is gone, and no step while the last one is not to be seen.
    fn step(&self, turn: u32, unseen: &mut u32) -> Option<bool> {
        if self.0.turn.get() != turn {
            return None;
        }
        if self.0.drawn.replace(false) {
            *unseen = 0;
            return Some(true);
        }
        *unseen += 1;
        (*unseen < UNSEEN).then_some(false)
    }

    /// Runs `action` again and again while a finger rests on `button`. The
    /// long press claims the touch: it ends in no tap and scrolls nothing.
    pub fn counts<V: 'static>(
        &self,
        button: Stateful<Div>,
        cx: &mut Context<V>,
        action: impl Fn(&mut V, &mut Context<V>) + Clone + 'static,
    ) -> Stateful<Div> {
        let view = cx.weak_entity();
        let hold = self.clone();
        button.relative().child(
            canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                move |_, hitbox, window, _| {
                    hold.0.drawn.set(true);
                    window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        match event.phase {
                            TouchPhase::Started if hitbox.is_hovered(window) => {
                                window.prevent_default();
                                cx.stop_propagation();
                                let (hold, action) = (hold.clone(), action.clone());
                                let turn = hold.begin();
                                let _ = view.update(cx, |_, cx| {
                                    cx.spawn(async move |this, cx| {
                                        let mut unseen = 0;
                                        while let Some(due) = hold.step(turn, &mut unseen) {
                                            if due
                                                && this
                                                    .update(cx, |view, cx| action(view, cx))
                                                    .is_err()
                                            {
                                                return;
                                            }
                                            cx.background_executor().timer(COUNTS_EVERY).await;
                                        }
                                    })
                                    .detach();
                                });
                            }
                            TouchPhase::Ended | TouchPhase::Cancelled => hold.end(),
                            _ => {}
                        }
                    });
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonTone {
    Control,
    Accent,
    Destructive,
    Clear,
}

/// Tactile button with text label.
#[allow(clippy::too_many_arguments)]
pub fn text_button<V: 'static>(
    id: impl Into<ElementId>,
    look: &Look,
    label: impl Into<gpui::SharedString>,
    tone: ButtonTone,
    enabled: bool,
    wide: bool,
    cx: &mut Context<V>,
    action: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
) -> Stateful<Div> {
    let (bg, fg) = match tone {
        ButtonTone::Control => (control_fill(look), solid(look.palette.foreground)),
        ButtonTone::Accent => (solid(look.accent), solid(look.on_accent)),
        ButtonTone::Destructive => (solid(palette::DESTRUCTIVE), solid(0xFFFFFF)),
        ButtonTone::Clear => (color(0x000000, 0.0), solid(look.palette.foreground)),
    };
    let h = if wide { 38.0 } else { TOUCH };
    let mut btn = div()
        .id(id)
        .flex_none()
        .h(px(h))
        .px(px(16.))
        .rounded(control_radius(look))
        .bg(bg)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .when(!enabled, |el| el.opacity(0.4))
        .child(label.into());

    if enabled {
        let pressed = color(look.palette.foreground, PRESSED_FILL);
        btn = btn
            .cursor_pointer()
            .when(
                wide && matches!(tone, ButtonTone::Control | ButtonTone::Clear),
                |el| {
                    let hover = color(look.palette.foreground, HOVER_FILL);
                    el.hover(move |s| s.bg(hover))
                },
            )
            .active(move |s| {
                if matches!(tone, ButtonTone::Control | ButtonTone::Clear) {
                    s.bg(pressed)
                } else {
                    s.opacity(0.84)
                }
            })
            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                action(view, window, cx);
            }));
    }
    btn
}

#[derive(Clone, Copy)]
pub enum Glyph {
    Std(Icon),
    Clock(ClockIcon),
}

pub fn render_glyph(glyph: Glyph, size: f32, col: Hsla) -> AnyElement {
    match glyph {
        Glyph::Std(i) => icon(i, px(size), col).into_any_element(),
        Glyph::Clock(i) => clock_icon(i, px(size), col).into_any_element(),
    }
}

/// Square / round icon button sized for comfortable touch targets.
#[allow(clippy::too_many_arguments)]
pub fn icon_button<V: 'static>(
    id: impl Into<ElementId>,
    look: &Look,
    glyph: Glyph,
    tone: ButtonTone,
    round: bool,
    wide: bool,
    cx: &mut Context<V>,
    action: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
) -> Stateful<Div> {
    let size = if wide { 40.0 } else { TOUCH };
    let (bg, fg) = match tone {
        ButtonTone::Control => (control_fill(look), solid(look.palette.foreground)),
        ButtonTone::Accent => (solid(look.accent), solid(look.on_accent)),
        ButtonTone::Destructive => (solid(palette::DESTRUCTIVE), solid(0xFFFFFF)),
        ButtonTone::Clear => (color(0x000000, 0.0), solid(look.palette.foreground)),
    };
    let btn = div()
        .id(id)
        .flex_none()
        .size(px(size))
        .when(round, |el| el.rounded_full())
        .when(!round, |el| el.rounded(control_radius(look)))
        .bg(bg)
        .flex()
        .items_center()
        .justify_center()
        .child(render_glyph(glyph, 20.0, fg));

    let pressed = color(look.palette.foreground, PRESSED_FILL);
    btn.cursor_pointer()
        .when(
            wide && matches!(tone, ButtonTone::Control | ButtonTone::Clear),
            |el| {
                let hover = color(look.palette.foreground, HOVER_FILL);
                el.hover(move |s| s.bg(hover))
            },
        )
        .active(move |s| {
            if matches!(tone, ButtonTone::Control | ButtonTone::Clear) {
                s.bg(pressed)
            } else {
                s.opacity(0.84)
            }
        })
        .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            action(view, window, cx);
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dialog_fits_the_window_and_stays_over_the_keyboard() {
        // A phone upright, its app size at 125 %, and with the keyboard.
        let upright = Room::new(876.0, 0.0, Some(48.0));
        assert_eq!((upright.height, upright.under), (804.0, 0.0));
        let typing = Room::new(876.0, 300.0, Some(48.0));
        assert_eq!((typing.height, typing.under), (504.0, 300.0));
        // On its side there is no room for both.
        for height in [394.0, 328.0] {
            let side = Room::new(height, 0.0, None);
            assert!(side.height <= height && side.height > 300.0);
            assert_eq!(Room::new(height, 200.0, None), side);
        }
        assert_eq!(Room::new(10.0, 0.0, None).height, 0.0);
    }

    #[test]
    fn a_held_button_counts_until_the_finger_lifts() {
        let hold = Hold::default();
        let mut unseen = 0;
        hold.0.drawn.set(true);
        let turn = hold.begin();
        assert_eq!(hold.step(turn, &mut unseen), Some(true));
        // Not drawn since: it waits, and goes on once it is.
        assert_eq!(hold.step(turn, &mut unseen), Some(false));
        hold.0.drawn.set(true);
        assert_eq!(hold.step(turn, &mut unseen), Some(true));
        hold.0.drawn.set(true);
        hold.end();
        assert_eq!(hold.step(turn, &mut unseen), None);
        // Another button takes over from one whose end was not heard.
        let first = hold.begin();
        let second = hold.begin();
        assert_eq!(hold.step(first, &mut unseen), None);
        assert_eq!(hold.step(second, &mut unseen), Some(true));
    }

    #[test]
    fn a_button_that_is_gone_stops_counting() {
        let hold = Hold::default();
        let turn = hold.begin();
        let mut unseen = 0;
        let waits = std::iter::from_fn(|| hold.step(turn, &mut unseen)).count();
        assert_eq!(waits as u32, UNSEEN - 1);
    }
}
