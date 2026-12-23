//! The mixer: a pad for each microphone, the faders of the chosen one, the other
//! sources, and the stream mix.

use gpui::{
    AnyElement, BoxShadow, Context, DispatchPhase, Div, FontWeight, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Rgba, Role, Stateful,
    Window, accesskit, canvas, div, linear_color_stop, linear_gradient, point, prelude::*, px,
    relative, text,
};

use super::controls::Way;
use super::parts::{
    BODY, LARGE, SMALL, focusable, icon, knob, panel, pressable, said, tab, toggled,
};
use super::{Oxicaster, frame, graph, theme};
use crate::settings::{ChannelReading, Control, MicrophoneReading, Reading, Source};
use crate::sound::SILENCE;

/// How large the faders are in this window.
#[derive(Clone, Copy)]
pub struct Sizes {
    /// The tracks of the mixer and of the effects.
    pub mixer: Pixels,
    pub effects: Pixels,
    /// The columns of the mix levels of a source, and those of an effect.
    pub strip: Pixels,
    pub effect: Pixels,
    /// Between the gain and the mix levels of a microphone.
    apart: Pixels,
    /// Between the panels, and around them.
    pub gap: Pixels,
    pub edge: Pixels,
    /// Whether there is no height for more than what is needed.
    pub is_low: bool,
}

impl Sizes {
    pub fn new(window: &Window) -> Self {
        let size = frame::content_size(window);
        let is_low = size.height < px(696.0);
        // What the window needs besides the tracks.
        let free = size.height - px(if is_low { 396.0 } else { 454.0 });
        // 0 at the smallest width of the window, 1 at a wide one.
        let room = ((size.width - px(960.0)) / px(960.0)).clamp(0.0, 1.0);
        Self {
            mixer: (free * 0.56).clamp(px(115.0), px(440.0)),
            effects: (free * 0.44).clamp(px(90.0), px(340.0)),
            strip: px(40.0 + 56.0 * room),
            effect: px(66.0 + 34.0 * room),
            apart: px(20.0 + 100.0 * room),
            gap: px(if is_low { 8.0 } else { 12.0 }),
            edge: px(if is_low { 12.0 } else { 16.0 }),
            is_low,
        }
    }
}

/// How a fader looks where it stands.
pub struct Look {
    pub color: Rgba,
    pub track: Pixels,
    pub width: Pixels,
    pub is_big: bool,
    /// A mark on the track, from 0 to 1.
    pub mark: Option<f32>,
}

/// The level at which a source is as loud as it comes in. The RØDECaster App
/// marks it too.
const UNITY: f32 = 0.71;

fn picture(source: Source) -> &'static str {
    match source {
        Source::Microphone => "mic",
        Source::Headset => "headset",
        Source::Wireless => "radio",
        Source::Pads => "layout-grid",
        Source::Usb1 | Source::Usb2 => "usb",
        Source::Hdmi => "monitor",
    }
}

impl Oxicaster {
    pub(super) fn mixer(
        &self,
        channels: &[ChannelReading],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_none()
            .gap_3()
            .child(self.stage(channels, window, cx))
            .child(
                panel().p_3().child(
                    div().flex().gap_4().children(
                        channels
                            .iter()
                            .filter(|channel| channel.microphone.is_none())
                            .map(|channel| self.strip(channel, window, cx)),
                    ),
                ),
            )
            .child(self.stream_mix(window, cx))
    }

    /// The pads of the microphones and the faders of the chosen one.
    fn stage(&self, channels: &[ChannelReading], window: &Window, cx: &mut Context<Self>) -> Div {
        let chosen = channels
            .iter()
            .find(|channel| channel.source == self.chosen.source);
        let sizes = Sizes::new(window);
        let color = self.chosen.color(window);
        // Nothing of a muted microphone is in the mixes.
        let is_silent = chosen
            .and_then(|channel| channel.microphone.as_ref())
            .is_some_and(MicrophoneReading::is_muted);
        let look = |mark: Option<f32>| Look {
            color: if is_silent && mark.is_some() {
                theme::unlit()
            } else {
                color
            },
            track: sizes.mixer,
            width: px(84.0),
            is_big: true,
            mark,
        };
        panel()
            .flex_1()
            .min_w_0()
            .gap_4()
            .child(
                div()
                    .id("microphones")
                    .role(Role::TabList)
                    .flex()
                    .gap_2()
                    .children(channels.iter().filter_map(|channel| {
                        Some(self.pad(channel, channel.microphone.as_ref()?, cx))
                    })),
            )
            .children(chosen.and_then(|channel| {
                let microphone = channel.microphone.as_ref()?;
                Some(
                    div()
                        .flex()
                        .justify_center()
                        .items_center()
                        .child(self.fader("gain", &microphone.gain, look(None), window, cx))
                        .child(div().w(sizes.apart))
                        .child(self.fader("stream", &channel.stream, look(Some(UNITY)), window, cx))
                        .child(self.fader(
                            "headphones",
                            &channel.headphones,
                            look(Some(UNITY)),
                            window,
                            cx,
                        ))
                        .child(self.link(channel, color, cx)),
                )
            }))
    }

    /// Lit like a pad of the Streamer X while its microphone is chosen.
    fn pad(
        &self,
        channel: &ChannelReading,
        microphone: &MicrophoneReading,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let source = channel.source;
        let color = theme::source(source);
        let is_chosen = self.chosen.source == source;
        let is_muted = microphone.is_muted();
        let ink = if is_chosen { theme::on_light() } else { color };
        let words = if is_muted {
            "Muted".to_owned()
        } else {
            microphone.gain.text.clone()
        };
        tab(format!("choose-{}", source.id()), source.name(), is_chosen)
            .flex_1()
            .min_w_0()
            .h(px(56.0))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .rounded_lg()
            .map(|pad| {
                if is_chosen {
                    pad.text_color(theme::on_light())
                        .bg(linear_gradient(
                            180.0,
                            linear_color_stop(theme::between(color, theme::text(), 0.18), 0.0),
                            linear_color_stop(color, 1.0),
                        ))
                        .shadow(vec![BoxShadow {
                            color: theme::faint(color, 0.35),
                            offset: point(px(0.0), px(4.0)),
                            blur_radius: px(20.0),
                            spread_radius: px(-2.0),
                            inset: false,
                        }])
                } else {
                    pad.bg(theme::raised())
                        .border_color(theme::faint(color, 0.45))
                        .hover(|s| s.bg(theme::raised_hover()))
                        .active(|s| s.bg(theme::raised_pressed()))
                }
            })
            .on_click(cx.listener(move |this, _, _, cx| this.choose(source, cx)))
            .child(icon(
                if is_muted { "mic-off" } else { picture(source) },
                ink,
            ))
            .child(
                div()
                    .min_w_0()
                    .line_height(relative(1.25))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(source.name()),
                    )
                    .child(
                        said(format!("{}-state", source.id()), words)
                            .text_size(SMALL)
                            .when(!is_chosen, |s| s.text_color(theme::text_muted()))
                            .when(is_muted && !is_chosen, |s| s.text_color(theme::alarm())),
                    ),
            )
    }

    pub(super) fn choose(&mut self, source: Source, cx: &mut Context<Self>) {
        // A held fader belongs to the microphone it was grabbed at.
        if self.drag.is_none() {
            self.chosen.change(source);
            cx.notify();
        }
    }

    fn strip(&self, channel: &ChannelReading, window: &Window, cx: &mut Context<Self>) -> Div {
        let source = channel.source;
        let color = theme::source(source);
        let sizes = Sizes::new(window);
        let look = || Look {
            color,
            track: sizes.mixer,
            width: sizes.strip,
            is_big: false,
            mark: Some(UNITY),
        };
        let place = |what| format!("{}-{what}", source.id());
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_4()
            .child(
                div()
                    .h(px(56.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(icon(picture(source), color))
                            .child(text!(
                                id = gpui::SharedString::from(place("name")),
                                source.name()
                            )),
                    )
                    .child(self.link(channel, color, cx)),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(self.fader(&place("stream"), &channel.stream, look(), window, cx))
                    .child(self.fader(
                        &place("headphones"),
                        &channel.headphones,
                        look(),
                        window,
                        cx,
                    )),
            )
    }

    /// Whether the two mix levels of a source move together.
    fn link(&self, channel: &ChannelReading, color: Rgba, cx: &mut Context<Self>) -> AnyElement {
        let reading = &channel.link;
        let setting = reading.setting;
        let on = match self.usable(reading) {
            Some(Control::Switch(on)) => on,
            _ => {
                return said(setting.id(), reading.text.clone())
                    .text_size(SMALL)
                    .text_color(theme::text_muted())
                    .into_any_element();
            }
        };
        let ink = if on { color } else { theme::text_muted() };
        pressable(setting.id(), Role::Switch)
            .aria_label(reading.title.clone())
            .aria_toggled(toggled(on))
            .flex()
            .items_center()
            .justify_center()
            .gap_1()
            .h(px(26.0))
            // Wide enough for both of its words.
            .w(px(74.0))
            .rounded_md()
            .border_1()
            .border_color(if on {
                theme::faint(color, 0.6)
            } else {
                theme::edge().into()
            })
            .text_size(SMALL)
            .text_color(ink)
            .hover(|s| s.bg(theme::raised_hover()))
            .active(|s| s.bg(theme::raised_pressed()))
            .on_click(cx.listener(move |this, _, window, cx| this.flip(setting, window, cx)))
            .child(icon("link", ink).size(px(14.0)))
            .child(said(
                format!("{}-text", setting.id()),
                if on { "Linked" } else { "Link" },
            ))
            .into_any_element()
    }

    /// What the computer receives, and the switch of the live displays.
    fn stream_mix(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let peaks = self
            .listening
            .as_ref()
            .and_then(|listening| Some(listening.now.as_ref()?.peaks));
        let is_on = self.listening.is_some();
        let loudest = peaks.map(|[left, right]| left.max(right));
        let words = match loudest {
            Some(level) if level > SILENCE => format!("{level:.0} dB"),
            Some(_) => "silent".into(),
            None if is_on => "waiting".into(),
            None => "off".into(),
        };
        panel()
            .flex_none()
            .w(px(100.0))
            .gap_4()
            .child(
                div()
                    .h(px(56.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(text!("Stream mix")),
                    )
                    .child(if self.options.sound.is_some() {
                        pressable("live", Role::Switch)
                            .aria_label("Live displays")
                            .aria_toggled(toggled(is_on))
                            .flex()
                            .items_center()
                            .gap_2()
                            .h(px(26.0))
                            .px_2()
                            .rounded_md()
                            .border_1()
                            .border_color(gpui::transparent_black())
                            .text_size(SMALL)
                            .hover(|s| s.bg(theme::raised_hover()))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_live(cx)))
                            .child(text!("Live"))
                            .child(knob(is_on, theme::text()))
                            .into_any_element()
                    } else {
                        div()
                            .text_size(SMALL)
                            .text_color(theme::text_muted())
                            .child(text!("No sound"))
                            .into_any_element()
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(
                        said("stream-mix-level", words)
                            .h(px(20.0))
                            .text_size(BODY)
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(
                        div()
                            .h(Sizes::new(window).mixer)
                            .w(px(40.0))
                            .child(graph::meter(peaks)),
                    )
                    .child(
                        div()
                            .text_size(SMALL)
                            .text_color(theme::text_muted())
                            .child(text!("Peak")),
                    ),
            )
    }

    /// The control of a setting, unless nothing may be changed now.
    pub(super) fn usable(&self, reading: &Reading) -> Option<Control> {
        let group = reading.setting.group()?;
        reading.control.filter(|_| self.can_change(group))
    }

    /// Moves with the pointer from where it is; a click on it changes nothing.
    /// `place` names where it stands: it travels there when its setting changes.
    pub(super) fn fader(
        &self,
        place: &str,
        reading: &Reading,
        look: Look,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let setting = reading.setting;
        let id = setting.id();
        let (min, max) = setting.range();
        let share = |position: f64| (position - min) / (max - min);
        let held = self.held_at(setting);
        let words = held.map_or_else(|| reading.text.clone(), |held| setting.show(held));
        let position = held.or(reading.position);
        let is_usable = matches!(self.usable(reading), Some(Control::Slider { .. }));
        let drawn = position.map(|position| {
            self.motors
                .drive(place.to_owned(), share(position), held.is_some(), window) as f32
        });
        let cap = px(if look.is_big { 22.0 } else { 14.0 });
        let travel = look.track - cap;
        let label = short(reading.label);

        let body = focusable(
            id.clone(),
            if is_usable { Role::Slider } else { Role::Meter },
        )
        .aria_label(reading.title.clone())
        .aria_min_numeric_value(min)
        .aria_max_numeric_value(max)
        .when_some(position, |s, position| s.aria_numeric_value(position))
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .w(look.width)
        .rounded_md()
        .border_1()
        .border_color(gpui::transparent_black())
        .child(
            said(format!("{id}-text"), words)
                .h(px(20.0))
                .text_size(if look.is_big { LARGE } else { BODY })
                .font_weight(if look.is_big {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .when(!is_usable, |s| s.text_color(theme::text_muted())),
        )
        .child(track(
            drawn,
            share(setting.neutral()) as f32,
            cap,
            is_usable,
            &look,
        ))
        .child(
            div()
                .text_size(SMALL)
                .line_height(relative(1.2))
                .text_color(theme::text_muted())
                .text_center()
                .when(label.contains(' '), |s| s.whitespace_normal())
                .child(label),
        );
        if !is_usable {
            return body.tab_stop(false);
        }

        let nudge = |up| {
            let this = cx.weak_entity();
            move |_: Option<&accesskit::ActionData>, _: &mut Window, cx: &mut gpui::App| {
                // The app may be closing.
                let _ = this.update(cx, |this, cx| this.nudge(setting, up, cx));
            }
        };
        body.aria_numeric_value_step((setting.step(min, true) - min).abs())
            .aria_orientation(accesskit::Orientation::Vertical)
            .on_a11y_action(accesskit::Action::Increment, nudge(true))
            .on_a11y_action(accesskit::Action::Decrement, nudge(false))
            .cursor_ns_resize()
            .hover(|s| s.bg(theme::raised()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, _| {
                    this.grab(&[(setting, Way::Up(travel))], event.position);
                }),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let up = match event.keystroke.key.as_str() {
                    "right" | "up" => true,
                    "left" | "down" => false,
                    _ => return,
                };
                if !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    this.nudge(setting, up, cx);
                }
            }))
    }

    /// Follows the pointer wherever it goes while it holds a fader.
    pub(super) fn drag_listener(cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                let moving = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        moving.update(cx, |this, cx| {
                            if event.pressed_button == Some(MouseButton::Left) {
                                this.drag_to(event.position, cx);
                            } else {
                                this.let_go(cx);
                            }
                        });
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        this.update(cx, |this, cx| {
                            this.drag_to(event.position, cx);
                            this.let_go(cx);
                        });
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
}

/// The label below a fader, where the panel around it already says the rest.
fn short(label: &'static str) -> &'static str {
    match label {
        "Stream mix" => "Stream",
        "Headphone mix" => "Phones",
        _ => label,
    }
}

/// The track of a fader. `drawn` is where its cap stands and `neutral` where it
/// does nothing, both from 0 to 1.
fn track(drawn: Option<f32>, neutral: f32, cap: Pixels, is_usable: bool, look: &Look) -> Div {
    let travel = look.track - cap;
    let center = |share: f32| travel * share + cap / 2.0;
    let color = if is_usable {
        look.color
    } else {
        theme::unlit()
    };
    let groove = px(if look.is_big { 10.0 } else { 6.0 });
    let slot = || {
        div()
            .absolute()
            .left(relative(0.5))
            .ml(-groove / 2.0)
            .w(groove)
            .rounded_full()
    };
    let width = px(if look.is_big { 48.0 } else { 30.0 });
    div()
        .relative()
        .flex_none()
        .w(width)
        .h(look.track)
        .children(look.mark.map(|mark| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(center(mark))
                .h(px(1.0))
                .bg(theme::edge())
        }))
        .child(
            slot()
                .top_0()
                .bottom_0()
                .bg(theme::groove())
                .border_1()
                .border_color(theme::line()),
        )
        .children(drawn.map(|drawn| {
            let (low, high) = (drawn.min(neutral), drawn.max(neutral));
            // From the end of the track where the neutral place is there.
            let from = if low == 0.0 { px(0.0) } else { center(low) };
            slot().bottom(from).h(center(high) - from).bg(color)
        }))
        .children(drawn.map(|drawn| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(travel * drawn)
                .h(cap)
                .flex()
                .items_center()
                .rounded(px(if look.is_big { 5.0 } else { 4.0 }))
                .map(|s| {
                    if is_usable {
                        s.bg(linear_gradient(
                            180.0,
                            linear_color_stop(theme::text(), 0.0),
                            linear_color_stop(theme::text_muted(), 1.0),
                        ))
                        .shadow(vec![BoxShadow {
                            color: gpui::black().opacity(0.6),
                            offset: point(px(0.0), px(3.0)),
                            blur_radius: px(6.0),
                            spread_radius: px(0.0),
                            inset: false,
                        }])
                    } else {
                        s.bg(theme::raised_pressed())
                    }
                })
                .child(div().w_full().h(px(2.0)).bg(if is_usable {
                    theme::on_light()
                } else {
                    color
                }))
        }))
}
