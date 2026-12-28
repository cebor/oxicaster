//! The Virtual sources, below the mixer in place of the effects. The service
//! looks after them (`mix`); this shows what it says and tells it what to do.

use gpui::{
    AnyElement, Context, Div, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Role,
    Stateful, Task, Window, accesskit, div, prelude::*, px, relative,
};

use super::mixer::{Look, Sizes, track};
use super::parts::{
    BODY, LARGE, SMALL, any, icon, knob, lit, panel, pressable, said, tab, toggled,
};
use super::{Oxicaster, theme};
use crate::mix::{self, Level, News, Order, Place, State};
use crate::settings::Source;

/// What the panel below the mixer shows.
#[derive(Clone, Copy, PartialEq)]
pub enum Lower {
    Effects,
    VirtualSources,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Off,
    /// The service has not said yet how it is.
    Starting,
    On(State),
    Stopping,
}

/// The fader in the hand.
struct Pull {
    from: Pixels,
    travel: Pixels,
    start: f64,
    /// Where the hand has moved it. `None` until then.
    position: Option<f64>,
}

/// What the app knows about the service.
pub struct Mixing {
    /// `None` where there is no PipeWire to mix in.
    place: Option<Place>,
    phase: Phase,
    /// The way to the service, while there is one.
    joined: Option<(mix::Service, Task<()>)>,
    /// Why the Virtual sources are off although they should not be.
    trouble: Option<String>,
    pull: Option<Pull>,
}

impl Mixing {
    pub fn new(place: Option<Place>) -> Self {
        Self {
            place,
            phase: Phase::Off,
            joined: None,
            trouble: None,
            pull: None,
        }
    }

    pub fn is_held(&self) -> bool {
        self.pull.is_some()
    }

    fn state(&self) -> Option<State> {
        match self.phase {
            Phase::On(state) => Some(state),
            _ => None,
        }
    }

    fn fail(&mut self, why: String) {
        self.phase = Phase::Off;
        self.joined = None;
        self.pull = None;
        self.trouble = Some(why);
    }
}

/// Faders and what the service is told move in whole percent.
fn snap(position: f64) -> f64 {
    ((position * 100.0).round() / 100.0).clamp(0.0, 1.0)
}

fn percent(position: f64) -> String {
    format!("{:.0} %", position * 100.0)
}

/// Above this height, the fader is drawn larger.
const ROOMY: Pixels = px(340.0);

impl Oxicaster {
    pub(super) fn show_lower(&mut self, lower: Lower, cx: &mut Context<Self>) {
        self.lower = if self.lower == lower {
            Lower::Effects
        } else {
            lower
        };
        cx.notify();
    }

    /// Joins the running service, or starts it again if it should run.
    pub(super) fn resume_mixing(&mut self, cx: &mut Context<Self>) {
        let Some(place) = &self.mixing.place else {
            return;
        };
        let joined = match mix::join(place) {
            Ok(None) if mix::was_on(place) => mix::start(place).map(Some),
            joined => joined,
        };
        match joined {
            Ok(Some(joined)) => self.follow_mixing(joined, cx),
            Ok(None) => {}
            Err(e) => self.mixing.fail(e.to_string()),
        }
    }

    fn follow_mixing(
        &mut self,
        (service, news): (mix::Service, async_channel::Receiver<News>),
        cx: &mut Context<Self>,
    ) {
        self.mixing.phase = Phase::Starting;
        self.mixing.trouble = None;
        let taking = cx.spawn(async move |this, cx| {
            loop {
                let news = news.recv().await.ok();
                let is_last = !matches!(news, Some(News::State(_) | News::Hello { .. }));
                let known = this.update(cx, |this, cx| {
                    this.take_mixing(news);
                    cx.notify();
                });
                if known.is_err() || is_last {
                    return;
                }
            }
        });
        self.mixing.joined = Some((service, taking));
    }

    /// `None` when the service is gone without a word.
    fn take_mixing(&mut self, news: Option<News>) {
        let mixing = &mut self.mixing;
        match news {
            // Of before it heard that it shall stop.
            Some(News::State(_)) if mixing.phase == Phase::Stopping => {}
            Some(News::State(state)) => mixing.phase = Phase::On(state),
            Some(News::Hello { .. }) => {}
            Some(News::Stopped) => {
                *mixing = Mixing::new(mixing.place.take());
            }
            Some(News::Failed(why)) => mixing.fail(why),
            None => mixing.fail("their service ended".into()),
        }
    }

    fn flip_mixing(&mut self, cx: &mut Context<Self>) {
        match self.mixing.phase {
            Phase::Off => {
                let Some(place) = &self.mixing.place else {
                    return;
                };
                match mix::start(place) {
                    Ok(joined) => self.follow_mixing(joined, cx),
                    Err(e) => self.mixing.fail(e.to_string()),
                }
            }
            Phase::On(_) => {
                self.mixing.pull = None;
                self.order(Order::Stop);
                if self.mixing.joined.is_some() {
                    self.mixing.phase = Phase::Stopping;
                }
            }
            Phase::Starting | Phase::Stopping => {}
        }
        cx.notify();
    }

    fn order(&mut self, order: Order) {
        if let Some((service, _)) = &self.mixing.joined
            && let Err(e) = service.order(order)
        {
            self.mixing
                .fail(format!("their service does not answer: {e}"));
        }
    }

    fn slide_system(&mut self, position: f64, cx: &mut Context<Self>) {
        if let Phase::On(state) = &mut self.mixing.phase {
            // It says the same in a moment.
            state.system.position = position;
            self.order(Order::Slide(position));
            cx.notify();
        }
    }

    fn mute_system(&mut self, cx: &mut Context<Self>) {
        if let Some(state) = self.mixing.state() {
            self.order(Order::Mute(!state.system.is_muted));
            cx.notify();
        }
    }

    fn nudge_system(&mut self, up: bool, cx: &mut Context<Self>) {
        if let Some(state) = self.mixing.state().filter(|_| self.mixing.pull.is_none()) {
            let by = if up { 0.01 } else { -0.01 };
            self.slide_system(snap(snap(state.system.position) + by), cx);
        }
    }

    /// Moves the held fader. Its way starts where the cap is, so a click changes
    /// nothing.
    pub(super) fn pull_to(&mut self, to: Pixels, cx: &mut Context<Self>) {
        let Some(pull) = &mut self.mixing.pull else {
            return;
        };
        let position = snap(pull.start + f64::from((pull.from - to) / pull.travel));
        if pull.position.unwrap_or_else(|| snap(pull.start)) != position {
            pull.position = Some(position);
            self.slide_system(position, cx);
        }
    }

    pub(super) fn end_pull(&mut self, cx: &mut Context<Self>) {
        if self.mixing.pull.take().is_some() {
            cx.notify();
        }
    }

    /// Ends it and brings back the level from before.
    pub(super) fn cancel_pull(&mut self, cx: &mut Context<Self>) {
        if let Some(pull) = self.mixing.pull.take() {
            if pull.position.is_some() {
                self.slide_system(pull.start, cx);
            }
            cx.notify();
        }
    }

    /// The name of USB 1 in the mixer, which shows the Virtual sources.
    pub(super) fn usb_1_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let color = theme::source(Source::Usb1);
        let is_chosen = self.lower == Lower::VirtualSources;
        let ink = if is_chosen { theme::on_light() } else { color };
        tab("choose-usb-1", "USB 1: Virtual sources", is_chosen)
            .w_full()
            .h(px(28.0))
            .flex()
            .items_center()
            .justify_center()
            .gap_1()
            .rounded_md()
            .font_weight(FontWeight::SEMIBOLD)
            .map(|button| {
                if is_chosen {
                    lit(button, color)
                } else {
                    button
                        .bg(theme::raised())
                        .border_color(theme::faint(color, 0.45))
                        .hover(|s| s.bg(theme::raised_hover()))
                        .active(|s| s.bg(theme::raised_pressed()))
                }
            })
            .on_click(cx.listener(|this, _, _, cx| this.show_lower(Lower::VirtualSources, cx)))
            .child(icon("usb", ink))
            .child(said("usb1-name", Source::Usb1.name()))
    }

    pub(super) fn virtual_sources(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let sizes = Sizes::new(window);
        // As high as the effects.
        let height = sizes.tiles + sizes.effects + px(58.0);
        let mixing = &self.mixing;
        let is_on = matches!(mixing.phase, Phase::Starting | Phase::On(_));
        panel()
            .flex_none()
            .gap(sizes.gap)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(32.0))
                    .child(
                        said("virtual-title", "Virtual sources").font_weight(FontWeight::SEMIBOLD),
                    )
                    .when(mixing.place.is_some(), |row| {
                        row.child(self.mixing_switch(is_on, cx))
                    })
                    .child(div().flex_1().min_w_0().child(self.mixing_hint())),
            )
            .child(match mixing.phase {
                Phase::On(state) => div().flex().gap_2().h(height).child(self.system(
                    state.system,
                    height,
                    window,
                    cx,
                )),
                _ => explanation(height),
            })
    }

    fn mixing_switch(&self, is_on: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let words = match self.mixing.phase {
            Phase::Off => "Off",
            Phase::Starting => "Starting",
            Phase::On(_) => "On",
            Phase::Stopping => "Stopping",
        };
        pressable("virtual-sources", Role::Switch)
            .aria_label("Virtual sources")
            .aria_toggled(toggled(is_on))
            .flex()
            .items_center()
            .gap_2()
            .h(px(32.0))
            .px_2()
            .rounded_md()
            .border_1()
            .border_color(gpui::transparent_black())
            .hover(|s| s.bg(theme::raised_hover()))
            .on_click(cx.listener(|this, _, _, cx| this.flip_mixing(cx)))
            .child(knob(is_on, theme::source(Source::Usb1)))
            .child(said("virtual-sources-text", words))
    }

    /// The most important thing to know now.
    fn mixing_hint(&self) -> AnyElement {
        let warning = if self.mixing.place.is_none() {
            return any(said(
                "hint",
                "Unavailable: a simulated device has no PipeWire. --pipewire names one.",
            )
            .text_size(px(13.0))
            .text_color(theme::text_muted())
            .truncate());
        } else if let Some(why) = &self.mixing.trouble {
            format!("Off: {why}.")
        } else {
            match self.mixing.state() {
                Some(state) if !state.arrives => {
                    "Silent: PipeWire has no playback device of the Streamer X.".into()
                }
                Some(state) if state.is_replaced => {
                    "System does not get the other programs: another default output is chosen."
                        .into()
                }
                _ => return any(div()),
            }
        };
        any(said("hint", warning)
            .text_color(theme::warning())
            .truncate())
    }

    fn system(
        &self,
        level: Level,
        height: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let color = theme::source(Source::Usb1);
        let ink = if level.is_muted {
            theme::unlit()
        } else {
            color
        };
        div()
            .id("system")
            .accessibility_id("system")
            .role(Role::Group)
            .aria_label("System")
            .w(relative(0.25))
            .flex_none()
            .h(height)
            .p_2()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .rounded_lg()
            .bg(theme::raised())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .h(px(26.0))
                    .px_1()
                    .child(icon("laptop", ink))
                    .child(
                        said("system-name", "System")
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(self.system_mute(level.is_muted, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap_2()
                    .child(self.system_fader(level, height - px(50.0), window, cx))
                    .child(
                        said(
                            "system-what",
                            "Gets every program that has no sound card of its own.",
                        )
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .text_size(SMALL)
                        .text_color(theme::text_muted()),
                    ),
            )
    }

    fn system_mute(&self, is_muted: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        pressable("system-mute", Role::Switch)
            .aria_label("Mute System")
            .aria_toggled(toggled(is_muted))
            .size(px(26.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .border_1()
            .border_color(gpui::transparent_black())
            .hover(|s| s.bg(theme::raised_pressed()))
            .on_click(cx.listener(|this, _, _, cx| this.mute_system(cx)))
            .child(
                div()
                    .id("face")
                    .accessibility_id("system-mute-text")
                    .role(Role::Label)
                    .aria_label(if is_muted { "Muted" } else { "Not muted" })
                    .child(if is_muted {
                        icon("volume-x", theme::alarm())
                    } else {
                        icon("volume-2", theme::text_muted())
                    }),
            )
    }

    fn system_fader(
        &self,
        level: Level,
        height: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        // A large window gives the room to a larger fader, not to emptiness.
        let is_big = height > ROOMY;
        let color = theme::source(Source::Usb1);
        let look = Look {
            color: if level.is_muted {
                theme::unlit()
            } else {
                color
            },
            track: height - px(24.0),
            width: px(if is_big { 84.0 } else { 48.0 }),
            is_big,
            mark: None,
        };
        let cap = px(if is_big { 22.0 } else { 14.0 });
        let travel = look.track - cap;
        let held = self.mixing.pull.as_ref().and_then(|pull| pull.position);
        let position = held.unwrap_or(level.position);
        let drawn = self
            .motors
            .drive("system-level".into(), position, held.is_some(), window);
        let nudge = |up| {
            let this = cx.weak_entity();
            move |_: Option<&accesskit::ActionData>, _: &mut Window, cx: &mut gpui::App| {
                // The app may be closing.
                let _ = this.update(cx, |this, cx| this.nudge_system(up, cx));
            }
        };
        pressable("system-level", Role::Slider)
            .aria_label("Level of System")
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(100.0)
            .aria_numeric_value((position * 100.0).round())
            .aria_numeric_value_step(1.0)
            .aria_orientation(accesskit::Orientation::Vertical)
            .on_a11y_action(accesskit::Action::Increment, nudge(true))
            .on_a11y_action(accesskit::Action::Decrement, nudge(false))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let up = match event.keystroke.key.as_str() {
                    "right" | "up" => true,
                    "left" | "down" => false,
                    _ => return,
                };
                if !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    this.nudge_system(up, cx);
                }
            }))
            .w(look.width)
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .rounded_md()
            .border_1()
            .border_color(gpui::transparent_black())
            .cursor_ns_resize()
            .hover(|s| s.bg(theme::raised_hover()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, _| {
                    if let Some(state) = this.mixing.state() {
                        this.mixing.pull = Some(Pull {
                            from: event.position.y,
                            travel,
                            start: state.system.position,
                            position: None,
                        });
                    }
                }),
            )
            .child(
                said("system-level-text", percent(position))
                    .h(px(20.0))
                    .text_size(if is_big { LARGE } else { BODY })
                    .font_weight(if is_big {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    }),
            )
            .child(track(Some(drawn as f32), 0.0, cap, true, &look))
    }
}

/// In place of the Virtual sources while they are off.
fn explanation(height: Pixels) -> Div {
    let muted = |id: &'static str, words: &'static str| {
        said(id, words)
            .whitespace_normal()
            .text_color(theme::text_muted())
    };
    div()
        .flex()
        .gap_4()
        .h(height)
        .child(
            div()
                .w(relative(0.42))
                .flex_none()
                .flex()
                .flex_col()
                .justify_center()
                .gap_2()
                .child(
                    said("why", "A fader for what this computer plays")
                        .text_size(LARGE)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(muted(
                    "what",
                    "Programs then play into System, and it reaches the Streamer X as USB 1. \
                     That goes on when this window is closed.",
                ))
                .child(muted(
                    "consequence",
                    "Turning this on makes System the default output of this computer. \
                     Turning it off brings back the one from before.",
                )),
        )
        .child(
            div()
                .w(relative(0.25))
                .flex_none()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .rounded_lg()
                .border_1()
                .border_dashed()
                .border_color(theme::edge())
                .text_color(theme::text_muted())
                .child(icon("laptop", theme::text_muted()))
                .child(said("later-system", "System")),
        )
}
