//! The effects of the chosen microphone: all as tiles, one of them large with
//! its faders.

use gpui::{
    Context, Div, FontWeight, MouseButton, MouseDownEvent, Rgba, Role, SharedString, Stateful,
    Window, div, prelude::*, px, relative, text,
};

use super::controls::{Asked, Way};
use super::graph::{self, Live, Mark, Picture};
use super::mixer::{Look, Sizes};
use super::parts::{SMALL, any, button, icon, knob, panel, pressable, said, tab, toggled};
use super::{Oxicaster, theme};
use crate::curves;
use crate::settings::{ChannelReading, Control, Effect, EffectReading, MicrophoneReading, Reading};
use crate::sound::{self, SILENCE};

/// What an effect does to the sound right now, and whether it does anything.
struct Doing {
    words: String,
    is_acting: bool,
}

impl Oxicaster {
    pub(super) fn effects(
        &self,
        channel: &ChannelReading,
        microphone: &MicrophoneReading,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let is_processing = microphone.processing.is_on();
        let color = if is_processing {
            self.chosen.color(window)
        } else {
            theme::unlit()
        };
        let chosen = microphone
            .effects
            .iter()
            .find(|reading| reading.effect == self.effect);
        let reset = microphone
            .reset
            .filter(|_| self.usable(&microphone.advanced).is_some());
        panel()
            .flex_none()
            .gap(Sizes::new(window).gap)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(
                        said(
                            "effects-title",
                            format!("Effects of {}", channel.source.name()),
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(self.switch(&microphone.processing, color, cx))
                    .child(self.switch(&microphone.advanced, color, cx))
                    .child(div().flex_1())
                    .children(reset.map(|reset| {
                        let label = if self.resetting.is_some() {
                            "Resetting"
                        } else {
                            "Reset effects"
                        };
                        button(reset.id(), label).on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.ask(Asked::Reset(reset), window, cx);
                            },
                        ))
                    })),
            )
            .child(
                div()
                    .id("effects")
                    .role(Role::TabList)
                    .flex()
                    .gap_2()
                    .children(
                        microphone
                            .effects
                            .iter()
                            .map(|effect| self.tile(effect, color, window, cx)),
                    ),
            )
            .children(
                chosen.map(|effect| self.body(channel, microphone, effect, color, window, cx)),
            )
    }

    /// A switch with its name.
    fn switch(&self, reading: &Reading, color: Rgba, cx: &mut Context<Self>) -> Stateful<Div> {
        let setting = reading.setting;
        let words = || {
            said(
                format!("{}-text", setting.id()),
                format!("{} {}", reading.label, reading.text),
            )
        };
        let Some(Control::Switch(on)) = self.usable(reading) else {
            return words().text_color(theme::text_muted());
        };
        pressable(setting.id(), Role::Switch)
            .aria_label(reading.title.clone())
            .aria_toggled(toggled(on))
            .flex()
            .items_center()
            .gap_2()
            .h(px(32.0))
            .px_2()
            .rounded_md()
            .border_1()
            .border_color(gpui::transparent_black())
            .hover(|s| s.bg(theme::raised_hover()))
            .active(|s| s.bg(theme::raised_pressed()))
            .on_click(cx.listener(move |this, _, window, cx| this.flip(setting, window, cx)))
            .child(knob(on, color))
            .child(words())
    }

    fn tile(
        &self,
        reading: &EffectReading,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let effect = reading.effect;
        let is_chosen = self.effect == effect;
        let is_on = reading.switch.is_on();
        let color = if is_on { color } else { theme::unlit() };
        let picture = self.picture(reading, window);
        let setting = reading.switch.setting;
        let switch = match self.usable(&reading.switch) {
            Some(Control::Switch(on)) => any(pressable(setting.id(), Role::Switch)
                .aria_label(reading.switch.title.clone())
                .aria_toggled(toggled(on))
                .h(px(24.0))
                .flex()
                .items_center()
                .rounded_full()
                .border_1()
                .border_color(gpui::transparent_black())
                .on_click(cx.listener(move |this, _, window, cx| {
                    // The tile below stays as it is.
                    cx.stop_propagation();
                    this.flip(setting, window, cx);
                }))
                .child(knob(on, color))),
            _ => any(said(setting.id(), reading.switch.text.clone())
                .text_size(SMALL)
                .text_color(theme::text_muted())),
        };
        tab(format!("effect-{}", effect.id()), effect.name(), is_chosen)
            .flex_1()
            .min_w_0()
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .rounded_lg()
            .bg(if is_chosen {
                theme::raised_hover()
            } else {
                theme::raised()
            })
            .border_color(if is_chosen {
                color.into()
            } else {
                gpui::transparent_black()
            })
            .hover(|s| s.bg(theme::raised_hover()))
            .active(|s| s.bg(theme::raised_pressed()))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.drag.is_none() {
                    this.effect = effect;
                    cx.notify();
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .when(!is_on, |s| s.text_color(theme::text_muted()))
                            .child(tile_name(effect)),
                    )
                    .child(switch),
            )
            .when(!Sizes::new(window).is_low, |tile| {
                tile.child(
                    div()
                        .h(px(30.0))
                        .children(picture.map(|picture| graph::draw_small(picture, color))),
                )
            })
    }

    /// The chosen effect: its picture and the faders that set it.
    fn body(
        &self,
        channel: &ChannelReading,
        microphone: &MicrophoneReading,
        reading: &EffectReading,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let is_on = reading.switch.is_on();
        let lit = if is_on { color } else { theme::unlit() };
        let sizes = Sizes::new(window);
        let track = sizes.effects;
        let picture = self.picture(reading, window);
        let gutter = graph::gutter(reading.effect);
        let offset = self.on_the_way(channel, microphone);
        let is_working = is_on && microphone.processing.is_on() && offset.is_some();
        let live = self.listening.as_ref().and_then(|listening| {
            Live::new(listening, offset, |behind| match picture {
                _ if !is_working || behind <= f64::from(SILENCE) => behind,
                Some(Picture::Compressor {
                    threshold,
                    ratio,
                    gain,
                }) => behind - gain + curves::reduction(threshold, ratio, gain, behind),
                Some(Picture::NoiseGate { threshold, range }) => {
                    curves::before_gate(threshold, range, behind)
                }
                _ => behind,
            })
        });
        let doing = self.doing(channel, microphone, reading);
        let is_simple = !microphone.is_advanced;
        let faders = if is_simple {
            &microphone.simple
        } else {
            &reading.values
        };
        let hint = if !microphone.processing.is_on() {
            Some("Processing is off: the effects do nothing.")
        } else if is_simple {
            Some("Advanced is off: Depth, Sparkle and Punch set the effects.")
        } else {
            None
        };
        div()
            .flex()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .relative()
                            .h(track + px(if is_simple { 13.0 } else { 34.0 }))
                            .children(picture.map(|picture| {
                                let area = self.picture.clone();
                                graph::draw_large(picture, lit, live, gutter, area)
                            }))
                            .child(
                                div().absolute().inset_0().p(graph::PAD).child(
                                    div()
                                        .relative()
                                        .h_full()
                                        .mr(gutter)
                                        .children(scale(reading.effect))
                                        .children(self.points(reading, lit, window, cx)),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_x_4()
                            .h(px(20.0))
                            .overflow_hidden()
                            .text_size(px(13.0))
                            .text_color(theme::text_muted())
                            .children(doing.map(|doing| {
                                let ink = if doing.is_acting {
                                    lit
                                } else {
                                    theme::text_muted()
                                };
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .text_color(ink)
                                    .child(icon("activity", ink).size(px(14.0)))
                                    .child(said("doing", doing.words))
                            }))
                            .children(hint.map(|hint| said("hint", hint))),
                    )
                    .when(is_simple, |left| {
                        // These have no faders now to read them from.
                        left.child(
                            div()
                                .flex()
                                .gap_x_4()
                                .h(px(18.0))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(13.0))
                                .children(reading.values.iter().map(|value| {
                                    said(
                                        value.setting.id(),
                                        format!("{} {}", value.label, value.text),
                                    )
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap_1()
                    .children(faders.iter().enumerate().map(|(i, value)| {
                        let look = Look {
                            color: if is_simple { color } else { lit },
                            track,
                            width: sizes.effect,
                            is_big: false,
                            mark: None,
                        };
                        self.fader(&format!("effect-{i}"), value, look, window, cx)
                    })),
            )
    }

    /// The bands of the equalizer, to be moved in its picture: to the side for
    /// the frequency, up and down for the gain. The keyboard has the faders.
    fn points(
        &self,
        reading: &EffectReading,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        if reading.effect != Effect::Equalizer {
            return Vec::new();
        }
        [
            ("eqLowShelf", "eqLowGain"),
            ("eqMidBell", "eqMidGain"),
            ("eqHighBell", "eqHighGain"),
        ]
        .into_iter()
        .filter_map(|(frequency, gain)| {
            let (frequency, gain) = (reading.value(frequency)?, reading.value(gain)?);
            let x = sound::place(self.drawn(frequency, window)? as f32);
            let y = graph::share(self.drawn(gain, window)?, -graph::GAINS, graph::GAINS);
            let is_usable = self.usable(frequency).is_some() && self.usable(gain).is_some();
            let settings = (frequency.setting, gain.setting);
            let id = SharedString::from(format!("{}-point", settings.0.id()));
            let size = px(28.0);
            Some(
                div()
                    .id(id.clone())
                    .accessibility_id(id)
                    .role(Role::Image)
                    .aria_label(format!(
                        "{} {}, {}",
                        frequency.title, frequency.text, gain.text
                    ))
                    .absolute()
                    .left(relative(x))
                    .bottom(relative(y))
                    .size(size)
                    .ml(-size / 2.0)
                    .mb(-size / 2.0)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .child(
                        div()
                            .size(px(12.0))
                            .rounded_full()
                            .bg(color)
                            .border_2()
                            .border_color(theme::text()),
                    )
                    .when(is_usable, |point| {
                        point
                            .cursor_move()
                            .hover(|s| s.bg(theme::faint(color, 0.35)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, _| {
                                    let area = this.picture.get();
                                    // The picture goes further than the gain.
                                    let (low, high) = GAIN_RANGE;
                                    let part = (high - low) / (2.0 * graph::GAINS);
                                    this.grab(
                                        &[
                                            (settings.0, Way::Pitch(area.width)),
                                            (settings.1, Way::Up(area.height * part as f32)),
                                        ],
                                        event.position,
                                    );
                                }),
                            )
                    }),
            )
        })
        .collect()
    }

    /// What a setting stands for as it is drawn: curves travel like the faders
    /// they belong to.
    fn drawn(&self, value: &Reading, window: &Window) -> Option<f64> {
        let held = self.held_at(value.setting);
        let to = held.or(value.position)?;
        let place = format!("curve-{}", value.setting.name());
        let drawn = self.motors.drive(place, to, held.is_some(), window);
        Some(value.setting.amount(drawn))
    }

    /// `None` when the device does not have the effect as expected.
    fn picture(&self, reading: &EffectReading, window: &Window) -> Option<Picture> {
        let amount = |name: &str| self.drawn(reading.value(name)?, window);
        Some(match reading.effect {
            Effect::HighPass => Picture::HighPass {
                frequency: amount("hpfFrequency")?,
                slope: amount("hpfSlope")?,
            },
            Effect::DeEsser => Picture::DeEsser {
                frequency: amount("deesserFrequency")?,
                threshold: amount("deesserThreshold")?,
            },
            Effect::NoiseGate => Picture::NoiseGate {
                threshold: amount("noiseGateThreshold")?,
                range: amount("noiseGateRange")?,
            },
            Effect::Compressor => Picture::Compressor {
                threshold: amount("compressorThreshold")?,
                ratio: amount("compressorRatio")?,
                gain: amount("compressorGain")?,
            },
            Effect::Equalizer => Picture::Equalizer {
                low: (amount("eqLowShelf")?, amount("eqLowGain")?),
                mid: (amount("eqMidBell")?, amount("eqMidGain")?),
                high: (amount("eqHighBell")?, amount("eqHighGain")?),
            },
            Effect::Exciter => Picture::Exciter {
                low: (amount("aphexBBTune")?, amount("aphexBBDrive")?),
                high: (amount("aphexAETune")?, amount("aphexAEMix")?),
            },
            Effect::Panning => Picture::Panning(amount("channelPan")?),
        })
    }

    /// What the mix level adds to the microphone on its way into the stream mix.
    /// `None` when nothing of it arrives there.
    fn on_the_way(&self, channel: &ChannelReading, microphone: &MicrophoneReading) -> Option<f64> {
        let level = channel.stream.position.filter(|level| *level > 0.0)?;
        (!microphone.is_muted()).then(|| curves::mix_level(level))
    }

    /// What the effect does to the sound now, estimated from the stream mix: the
    /// device does not tell. `None` where nothing can be said.
    fn doing(
        &self,
        channel: &ChannelReading,
        microphone: &MicrophoneReading,
        reading: &EffectReading,
    ) -> Option<Doing> {
        let now = self.listening.as_ref()?.now.as_ref()?;
        let say = |words: String, is_acting| Some(Doing { words, is_acting });
        let is_working = reading.switch.is_on() && microphone.processing.is_on();
        if !matches!(
            reading.effect,
            Effect::DeEsser | Effect::NoiseGate | Effect::Compressor
        ) || !is_working
        {
            return say("Live: the stream mix, all sources together".into(), false);
        }
        let name = channel.source.name();
        let Some(offset) = self.on_the_way(channel, microphone) else {
            return say(format!("{name} is not in the stream mix now"), false);
        };
        let amount = |name: &str| {
            let value = reading.value(name)?;
            Some(value.setting.amount(value.position?))
        };
        let level = graph::without(now.level, offset);
        match reading.effect {
            Effect::Compressor => {
                let taken = curves::reduction(
                    amount("compressorThreshold")?,
                    amount("compressorRatio")?,
                    amount("compressorGain")?,
                    level,
                );
                if taken < 0.5 {
                    say("Estimate: takes nothing away".into(), false)
                } else {
                    say(format!("Estimate: takes {taken:.0} dB away"), true)
                }
            }
            Effect::NoiseGate => {
                if level > f64::from(SILENCE) && level >= amount("noiseGateThreshold")? {
                    say("Estimate: open".into(), true)
                } else {
                    say("Estimate: closed".into(), false)
                }
            }
            _ => {
                let hiss = now.above(amount("deesserFrequency")? as f32);
                let hiss = graph::without(hiss, offset);
                if hiss > f64::from(SILENCE) && hiss >= amount("deesserThreshold")? {
                    say("Estimate: softens an S".into(), true)
                } else {
                    say("Estimate: takes nothing away".into(), false)
                }
            }
        }
    }
}

/// The gains a band of the equalizer goes to, in dB.
const GAIN_RANGE: (f64, f64) = (-12.0, 12.0);

/// The marks of the large picture of an effect.
fn scale(effect: Effect) -> impl Iterator<Item = Div> {
    let mark = |words: &'static str| {
        div()
            .absolute()
            .whitespace_nowrap()
            .text_size(SMALL)
            .line_height(relative(1.0))
            .text_color(theme::text_muted())
            .child(text!(
                id = SharedString::from(format!("scale-{words}")),
                words
            ))
    };
    graph::scale(effect)
        .into_iter()
        .flat_map(move |at| match at {
            Mark::Pitch(place, words) => {
                vec![mark(words).bottom_0().left(relative(place)).ml(px(4.0))]
            }
            Mark::Height(place, words) => {
                // In the gutter, where nothing is drawn.
                vec![
                    mark(words)
                        .left(relative(1.0))
                        .ml(px(8.0))
                        .bottom(relative(place))
                        .mb(px(-6.0)),
                ]
            }
            Mark::Ends(left, right) => vec![
                mark(left).left_0().bottom(relative(0.5)).mb(px(-6.0)),
                mark(right).right_0().bottom(relative(0.5)).mb(px(-6.0)),
            ],
        })
}

/// The name on a tile, which is narrow in a small window.
fn tile_name(effect: Effect) -> &'static str {
    match effect {
        Effect::HighPass => "High-pass",
        _ => effect.name(),
    }
}
