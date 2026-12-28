//! The effects of the chosen microphone. With Advanced on: all as tiles, one of
//! them large, in pictures in which its values are set. With Advanced off: what
//! Depth, Sparkle and Punch do, in two pictures.

use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, KeyDownEvent, Pixels, Rgba, Role, Size,
    Stateful, Window, div, prelude::*, px, relative,
};

use super::controls::{Asked, Way};
use super::graph::{self, Live, Picture};
use super::mixer::{Look, Sizes};
use super::pads::radio_group;
use super::parts::{SMALL, any, button, heading, knob, panel, pressable, said, tab, toggled};
use super::values::{self, Doing, Notes, handles, large, numbers};
use super::{Oxicaster, Status, theme};
use crate::curves;
use crate::settings::{ChannelReading, Control, Effect, EffectReading, MicrophoneReading, Reading};
use crate::sound::SILENCE;

const LIVE: &str = "Live: the stream mix, all sources together";
const PROCESSING_OFF: &str = "Processing is off: the effects do nothing.";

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
        let reset = microphone
            .reset
            .filter(|_| self.usable(&microphone.advanced).is_some());
        let shows_advanced = self.shows_advanced(channel, microphone);
        let hint = self.hint(microphone, shows_advanced, window, cx);
        let gap = Sizes::new(window).gap;
        panel()
            .flex_none()
            .gap(gap)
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
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.0))
                            .text_color(theme::text_muted())
                            .children(hint.map(|hint| said("hint", hint))),
                    )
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
            .map(|panel| {
                if !shows_advanced {
                    return panel.child(self.simple(channel, microphone, color, window, cx));
                }
                let tiles = microphone
                    .effects
                    .iter()
                    .map(|effect| self.tile(effect, color, window, cx));
                panel
                    .child(
                        div()
                            .id("effects")
                            .role(Role::TabList)
                            .flex()
                            .gap_2()
                            .children(tiles),
                    )
                    .children(
                        microphone.effect(self.effect).map(|effect| {
                            self.body(channel, microphone, effect, color, window, cx)
                        }),
                    )
            })
    }

    /// Whether the single effects are shown: with Advanced on, or on before a
    /// reset that flips it.
    fn shows_advanced(&self, channel: &ChannelReading, microphone: &MicrophoneReading) -> bool {
        self.resetting
            .as_ref()
            .filter(|resetting| resetting.source == channel.source)
            .map_or(microphone.is_advanced, |resetting| resetting.is_advanced)
    }

    /// A switch with its name.
    pub(super) fn switch(
        &self,
        reading: &Reading,
        color: Rgba,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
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

    /// The switch on a tile, which works without choosing the tile.
    pub(super) fn tile_switch(
        &self,
        reading: &Reading,
        color: Rgba,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let setting = reading.setting;
        match self.usable(reading) {
            Some(Control::Switch(on)) => any(pressable(setting.id(), Role::Switch)
                .aria_label(reading.title.clone())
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
            _ => any(said(setting.id(), reading.text.clone())
                .text_size(SMALL)
                .text_color(theme::text_muted())),
        }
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
        let switch = self.tile_switch(&reading.switch, color, cx);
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
                    this.pointed = None;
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

    /// The chosen effect: pictures of what it does, side by side, with the values
    /// that are set in each.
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
        let picture = self.picture(reading, window);
        let offset = self.on_the_way(channel, microphone);
        let is_working = is_on && microphone.processing.is_on() && offset.is_some();
        let mut live = self.listening.as_ref().and_then(|listening| {
            Live::new(listening, offset, |behind| match picture {
                _ if !is_working || behind <= f64::from(SILENCE) => behind,
                Some(Picture::Compressor {
                    threshold,
                    ratio,
                    gain,
                }) => curves::before_compressor(threshold, ratio, gain, behind),
                Some(Picture::NoiseGate {
                    threshold, range, ..
                }) => curves::before_gate(threshold, range, behind),
                _ => behind,
            })
        });
        let mut doing = self.doing(channel, microphone, reading);
        // Of several pictures, the first shows levels and is empty without sound.
        let mut missing = self.missing().filter(|_| stages(reading.effect).len() > 1);
        let numbers_height = values::number_height(sizes.is_low);
        let height = sizes.effects + px(58.0) - numbers_height - px(8.0);
        div()
            .flex()
            .gap_3()
            .children(stages(reading.effect).iter().enumerate().map(|(i, stage)| {
                let picture = if i == 0 {
                    picture
                } else {
                    self.side(reading, i, window)
                };
                let notes = Notes {
                    title: stage.title,
                    status: doing.take(),
                    missing: missing.take(),
                };
                let points = handles(picture)
                    .into_iter()
                    .zip(stage.points)
                    .filter_map(|(at, hand)| {
                        self.hand(reading, (i, hand), at, lit, sizes.is_low, cx)
                    })
                    .collect();
                let numbers = numbers(
                    stage
                        .numbers
                        .iter()
                        .filter_map(|name| self.figure(reading, name, lit, window, cx)),
                );
                div()
                    .flex()
                    .flex_col()
                    .flex_basis(relative(0.0))
                    .flex_grow(stage.share)
                    .min_w_0()
                    .gap_2()
                    .child(large(
                        picture,
                        lit,
                        live.take(),
                        height,
                        &self.pictures[i],
                        notes,
                        points,
                    ))
                    .child(numbers)
            }))
    }

    /// The second or third picture of an effect.
    fn side(&self, reading: &EffectReading, stage: usize, window: &Window) -> Option<Picture> {
        let amount = |name: &str| self.drawn(reading.value(name)?, window);
        let position = |name: &str| {
            let value = reading.value(name)?;
            Some(value.setting.position_of(self.drawn(value, window)?))
        };
        Some(match (reading.effect, stage) {
            (Effect::NoiseGate, 1) => Picture::Pause(amount("noiseGateRange")?),
            (Effect::NoiseGate, 2) => Picture::Times {
                attack: position("noiseGateAttack")?,
                hold: Some(position("noiseGateHold")?),
                release: position("noiseGateRelease")?,
            },
            (Effect::Compressor, 1) => Picture::Even {
                threshold: amount("compressorThreshold")?,
                ratio: amount("compressorRatio")?,
                gain: amount("compressorGain")?,
            },
            (Effect::Compressor, 2) => Picture::Times {
                attack: position("compressorAttack")?,
                hold: None,
                release: position("compressorRelease")?,
            },
            (Effect::DeEsser, 1) => Picture::Even {
                threshold: amount("deesserThreshold")?,
                ratio: amount("deesserRatio")?,
                gain: amount("deesserGain")?,
            },
            (Effect::DeEsser, 2) => Picture::Times {
                attack: position("deesserAttack")?,
                hold: None,
                release: position("deesserRelease")?,
            },
            _ => return None,
        })
    }

    /// A point in the picture of a stage.
    fn hand(
        &self,
        reading: &EffectReading,
        (stage, hand): (usize, &'static Hand),
        at: (f32, f32),
        color: Rgba,
        is_low: bool,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let values: Option<Vec<_>> = hand
            .moves
            .iter()
            .map(|(name, _)| reading.value(name))
            .collect();
        let values = values?;
        let settings: Vec<_> = values.iter().map(|value| value.setting).collect();
        // The points of the times come too close to each other in a low window, and
        // to the title. The numbers below name them.
        let label = hand.label.filter(|_| stage < 2 || !is_low);
        let moves = move |this: &Self| {
            let area = this.pictures[stage].get();
            let travels = hand.moves.iter().map(|(_, travel)| travel(area));
            settings.iter().copied().zip(travels).collect()
        };
        Some(self.handle(&values, at, label, color, (hand.cursor, moves), cx))
    }

    /// A value of an effect below its picture.
    fn figure(
        &self,
        reading: &EffectReading,
        name: &str,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let i = reading
            .values
            .iter()
            .position(|value| value.setting.name() == name)?;
        let value = &reading.values[i];
        if name == "hpfSlope" && self.is_movable(value) {
            return Some(self.slope(value, color, window, cx));
        }
        let number = self.number(value, None, Sizes::new(window).is_low, window, cx);
        Some(self.known(number, i, value, cx).map(|number| match name {
            "hpfFrequency" | "channelPan" => number.flex_none().w(px(240.0)),
            // Apart from those of the other part of the exciter.
            "aphexAETune" => number.ml_2(),
            _ => number,
        }))
    }

    /// The number or the fader of a value of the shown effect, counted from 0:
    /// explained while the pointer is on it or the keyboard is there.
    fn known(
        &self,
        element: Stateful<Div>,
        i: usize,
        value: &Reading,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.explains(element, value.setting, cx)
            .when(self.is_movable(value), |element| {
                element.track_focus(&self.effect_focus[i])
            })
    }

    /// The four slopes of the high-pass filter.
    fn slope(
        &self,
        reading: &Reading,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let setting = reading.setting;
        let id = setting.id();
        let height = values::number_height(Sizes::new(window).is_low);
        let chosen = reading.position.map(|position| setting.snap(position));
        self.explains(radio_group(reading), setting, cx)
            .flex_1()
            .min_w_0()
            .gap_2()
            .track_focus(&self.slope_focus)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let keystroke = &event.keystroke;
                if keystroke.key == "delete" && !keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    this.restore(&[setting], cx);
                }
            }))
            .children(setting.stops().enumerate().map(|(i, stop)| {
                let is_chosen = chosen == Some(stop);
                let ink = if is_chosen { color } else { theme::unlit() };
                let words = setting.show(stop);
                let shape = Picture::HighPass {
                    frequency: 100.0,
                    slope: setting.amount(stop),
                };
                pressable(format!("{id}-{i}"), Role::RadioButton)
                    .aria_label(words.clone())
                    .aria_toggled(toggled(is_chosen))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_to(setting, stop, cx);
                    }))
                    .flex_1()
                    .min_w_0()
                    .h(height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .rounded_md()
                    .border_1()
                    .child(
                        div()
                            .flex_none()
                            .w(px(36.0))
                            .h(px(18.0))
                            .child(graph::draw_small(shape, ink)),
                    )
                    .map(|choice| {
                        if is_chosen {
                            choice
                                .bg(theme::raised_pressed())
                                .border_color(color)
                                .focus_visible(|s| s.border_color(theme::text()))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(said(format!("{id}-text"), words))
                        } else {
                            choice
                                .bg(theme::raised())
                                .border_color(gpui::transparent_black())
                                .text_color(theme::text_muted())
                                .hover(|s| s.bg(theme::raised_hover()))
                                .active(|s| s.bg(theme::raised_pressed()))
                                .child(words)
                        }
                    })
            }))
    }

    /// Why there is no sound in the pictures. `None` while there is.
    fn missing(&self) -> Option<&'static str> {
        let has_sound = self
            .listening
            .as_ref()
            .is_some_and(|listening| listening.now.is_some());
        if has_sound {
            return None;
        }
        let can_listen = self.options.sound.is_some()
            && self.sound_failed.is_none()
            && matches!(self.status, Status::Connected);
        Some(if !can_listen {
            "There is no live sound"
        } else if self.wants_live {
            "Waiting for sound"
        } else {
            "Turn on Live to see your voice"
        })
    }

    /// The line above the effects: what the value under the pointer or the one with
    /// the keyboard is for, or else what the effect does. While a value is dragged,
    /// it says what comes of that.
    fn hint(
        &self,
        microphone: &MicrophoneReading,
        shows_advanced: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<String> {
        let effect = microphone.effect(self.effect).filter(|_| shows_advanced);
        let values = match effect {
            Some(effect) => &effect.values[..],
            None if shows_advanced => &[],
            None => &microphone.simple[..],
        };
        let explained = if self.drag.is_some() {
            None
        } else if window.last_input_was_keyboard() {
            values
                .iter()
                .zip(&self.effect_focus)
                .find(|(value, focus)| {
                    if value.setting.name() == "hpfSlope" {
                        self.slope_focus.contains_focused(window, cx)
                    } else {
                        focus.is_focused(window)
                    }
                })
        } else {
            values
                .iter()
                .zip(&self.effect_focus)
                .find(|(value, _)| self.pointed == Some(value.setting))
        };
        if let Some((value, _)) = explained {
            return explanation(value.setting.name()).map(Into::into);
        }
        if microphone.processing.is_off() {
            return Some(PROCESSING_OFF.into());
        }
        if shows_advanced {
            self.sentence(effect?)
        } else {
            panned(microphone)
        }
    }

    /// What an effect does with its values. `None` when one it needs is
    /// unavailable.
    fn sentence(&self, reading: &EffectReading) -> Option<String> {
        if reading.switch.is_off() {
            return Some(format!(
                "{} is off: it changes nothing",
                reading.effect.name()
            ));
        }
        let amount = |name: &str| {
            let value = reading.value(name)?;
            let position = value.position?;
            let position = self.held_at(value.setting).unwrap_or(position);
            Some(value.setting.amount(position))
        };
        let words = |name: &str| {
            let value = reading.value(name)?;
            value.position.map(|_| self.words(value))
        };
        Some(match reading.effect {
            Effect::HighPass => format!("Takes rumble below {} away", words("hpfFrequency")?),
            Effect::DeEsser => format!("Softens S sounds above {}", words("deesserFrequency")?),
            Effect::NoiseGate => {
                let range = -amount("noiseGateRange")?;
                if range > 0.0 {
                    format!("Turns pauses down by {range} dB")
                } else {
                    "Range is 0 dB: pauses stay as they are".into()
                }
            }
            Effect::Compressor => format!(
                "Evens out what is louder than {}",
                words("compressorThreshold")?
            ),
            Effect::Equalizer => {
                let gains = [
                    amount("eqLowGain")?,
                    amount("eqMidGain")?,
                    amount("eqHighGain")?,
                ];
                let is_flat = |gain: f64| gain.abs() < 0.05;
                if gains.into_iter().all(is_flat) {
                    return Some("All bands are at 0 dB: nothing changes".into());
                }
                let [low, mid, high] = gains.map(|gain| {
                    if is_flat(gain) {
                        "0 dB".into()
                    } else {
                        format!("{gain:+.1} dB")
                    }
                });
                format!("Lows {low}, mids {mid}, highs {high}")
            }
            Effect::Exciter => {
                let (low, high) = (words("aphexBBDrive")?, words("aphexAEMix")?);
                let is_none = |amount: f64| (amount * 100.0).round() == 0.0;
                if is_none(amount("aphexBBDrive")?) && is_none(amount("aphexAEMix")?) {
                    "Adds nothing: Drive and Harmonics are at 0 %".into()
                } else {
                    format!("Adds harmonics: {low} in the lows, {high} in the highs")
                }
            }
            Effect::Panning => {
                let side = (amount("channelPan")? * 100.0).round();
                match side {
                    ..0.0 => format!("The voice is {} % to the left", -side),
                    0.0 => "The voice is in the center".into(),
                    _ => format!("The voice is {side} % to the right"),
                }
            }
        })
    }

    /// Depth, Sparkle and Punch, each beside a picture of what it does. As high
    /// as the tiles and the body together.
    fn simple(
        &self,
        channel: &ChannelReading,
        microphone: &MicrophoneReading,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let sizes = Sizes::new(window);
        let track = sizes.effects + sizes.tiles - px(39.0);
        let offset = self.on_the_way(channel, microphone);
        let listening = self.listening.as_ref();
        let is_live = listening.is_some_and(|listening| listening.now.is_some());

        let tone = self.tone(microphone, window);
        let tone_live = listening.and_then(|listening| Live::new(listening, offset, |level| level));
        let dynamics = self.dynamics(microphone, window);
        let is_working = microphone.processing.is_on() && offset.is_some();
        let dynamics_live = listening.and_then(|listening| {
            Live::new(listening, offset, |behind| match dynamics {
                Some(Picture::Dynamics { gate, compressor })
                    if is_working && behind > f64::from(SILENCE) =>
                {
                    let inside = before_compressor(compressor, behind);
                    gate.map_or(inside, |(threshold, range)| {
                        curves::before_gate(threshold, range, inside)
                    })
                }
                _ => behind,
            })
        });
        let evened = self.evened(channel, microphone, dynamics, offset);

        let column = |label, picture, live, missing, doing: Option<Div>| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(heading(label).h(px(20.0)).mb_2())
                .child(large(
                    picture,
                    color,
                    live,
                    track + px(45.0),
                    &self.pictures[0],
                    Notes {
                        missing,
                        ..Default::default()
                    },
                    Vec::new(),
                ))
                .child(
                    div()
                        .mt_1()
                        .h(px(20.0))
                        .overflow_hidden()
                        .text_size(px(13.0))
                        .children(doing),
                )
        };
        let mut fader = |i, reading: &Reading, caption: &'static str| {
            let setting = reading.setting;
            let look = Look {
                color,
                track,
                width: px(108.0),
                is_big: true,
                mark: None,
            };
            let place = format!("simple-{}", setting.name());
            div()
                .flex()
                .flex_col()
                .flex_none()
                .items_center()
                .gap(px(2.0))
                // Beside the picture, not beside its heading.
                .mt(px(28.0))
                .child({
                    let fader = self.fader(&place, reading, look, window, cx);
                    self.known(fader, i, reading, cx)
                })
                .child(
                    said(format!("{}-caption", setting.id()), caption)
                        .text_size(SMALL)
                        .line_height(relative(1.2))
                        .whitespace_nowrap()
                        .text_color(theme::text_muted()),
                )
        };
        let [depth, sparkle, punch] = &microphone.simple;
        div()
            .flex()
            .gap_2()
            .child(column(
                "Tone",
                tone,
                tone_live,
                None,
                is_live.then(|| Doing::rests(LIVE).told("heard", color)),
            ))
            .child(fader(0, depth, "Fuller lows"))
            .child(fader(1, sparkle, "Brighter highs"))
            .child(
                column(
                    "Dynamics",
                    dynamics,
                    dynamics_live,
                    self.missing(),
                    evened.map(|doing| doing.told("doing", color)),
                )
                .ml_2(),
            )
            .child(fader(2, punch, "Tighter, more even"))
    }

    /// The picture of an effect that acts, `Some(None)` for one that is off, and
    /// `None` when the device does not have it as expected.
    fn acting(
        &self,
        microphone: &MicrophoneReading,
        effect: Effect,
        window: &Window,
    ) -> Option<Option<Picture>> {
        let reading = microphone.effect(effect)?;
        if reading.switch.is_on() {
            self.picture(reading, window).map(Some)
        } else {
            reading.switch.is_off().then_some(None)
        }
    }

    /// What Depth and Sparkle set. `None` when a part is missing: the picture
    /// would be wrong.
    fn tone(&self, microphone: &MicrophoneReading, window: &Window) -> Option<Picture> {
        let acting = |effect| self.acting(microphone, effect, window);
        Some(Picture::Tone {
            cut: match acting(Effect::HighPass)? {
                Some(Picture::HighPass { frequency, slope }) => Some((frequency, slope)),
                _ => None,
            },
            bands: match acting(Effect::Equalizer)? {
                Some(Picture::Equalizer { low, mid, high }) => Some([low, mid, high]),
                _ => None,
            },
            glow: match acting(Effect::Exciter)? {
                Some(Picture::Exciter { low, high }) => Some([low, high]),
                _ => None,
            },
        })
    }

    /// What Punch sets, but for the de-esser. `None` when a part is missing.
    fn dynamics(&self, microphone: &MicrophoneReading, window: &Window) -> Option<Picture> {
        let acting = |effect| self.acting(microphone, effect, window);
        Some(Picture::Dynamics {
            gate: match acting(Effect::NoiseGate)? {
                Some(Picture::NoiseGate {
                    threshold, range, ..
                }) => Some((threshold, range)),
                _ => None,
            },
            compressor: match acting(Effect::Compressor)? {
                Some(Picture::Compressor {
                    threshold,
                    ratio,
                    gain,
                }) => Some((threshold, ratio, gain)),
                _ => None,
            },
        })
    }

    /// What gate and compressor do to the sound now, as `doing` says it for one
    /// effect.
    fn evened(
        &self,
        channel: &ChannelReading,
        microphone: &MicrophoneReading,
        dynamics: Option<Picture>,
        offset: Option<f64>,
    ) -> Option<Doing> {
        let now = self.listening.as_ref()?.now.as_ref()?;
        let Some(Picture::Dynamics { gate, compressor }) = dynamics else {
            return None;
        };
        if !microphone.processing.is_on() || (gate.is_none() && compressor.is_none()) {
            return None;
        }
        let Some(offset) = offset else {
            return Some(Doing::rests(not_heard(channel)));
        };
        let level = graph::without(now.level, offset);
        if level <= f64::from(SILENCE) {
            return Some(Doing::rests("Estimate: takes nothing away"));
        }
        let inside = before_compressor(compressor, level);
        if gate.is_some_and(|(threshold, _)| inside < threshold) {
            return Some(Doing::acts("Estimate: turns the pause down"));
        }
        Some(match compressor {
            Some((threshold, ratio, gain)) => Doing::taking(threshold, ratio, gain, level),
            None => Doing::rests("Estimate: takes nothing away"),
        })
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
                hysteresis: amount("noiseGateHysteresis")?,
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
        let is_working = reading.switch.is_on() && microphone.processing.is_on();
        if !matches!(
            reading.effect,
            Effect::DeEsser | Effect::NoiseGate | Effect::Compressor
        ) || !is_working
        {
            return Some(Doing::rests(LIVE));
        }
        let Some(offset) = self.on_the_way(channel, microphone) else {
            return Some(Doing::rests(not_heard(channel)));
        };
        let amount = |name: &str| {
            let value = reading.value(name)?;
            Some(value.setting.amount(value.position?))
        };
        let level = graph::without(now.level, offset);
        Some(match reading.effect {
            Effect::Compressor => Doing::taking(
                amount("compressorThreshold")?,
                amount("compressorRatio")?,
                amount("compressorGain")?,
                level,
            ),
            Effect::NoiseGate => {
                if level > f64::from(SILENCE) && level >= amount("noiseGateThreshold")? {
                    Doing::acts("Estimate: open")
                } else {
                    Doing::rests("Estimate: closed")
                }
            }
            _ => {
                let hiss = now.above(amount("deesserFrequency")? as f32);
                let hiss = graph::without(hiss, offset);
                if hiss > f64::from(SILENCE) && hiss >= amount("deesserThreshold")? {
                    Doing::acts("Estimate: softens an S")
                } else {
                    Doing::rests("Estimate: takes nothing away")
                }
            }
        })
    }
}

fn not_heard(channel: &ChannelReading) -> String {
    format!("{} is not in the stream mix now", channel.source.name())
}

/// The level before a compressor, if there is one.
fn before_compressor(compressor: Option<(f64, f64, f64)>, behind: f64) -> f64 {
    compressor.map_or(behind, |(threshold, ratio, gain)| {
        curves::before_compressor(threshold, ratio, gain, behind)
    })
}

/// What the view without Advanced does not show, but is heard.
fn panned(microphone: &MicrophoneReading) -> Option<String> {
    let panning = microphone
        .effect(Effect::Panning)
        .filter(|panning| panning.switch.is_on())?;
    let pan = panning.value("channelPan")?;
    let side = pan.setting.snap(pan.position?);
    (side != pan.setting.neutral()).then(|| format!("Panned {}. Change it in Advanced.", pan.text))
}

/// One picture of an effect, with the values that are set in it.
struct Stage {
    title: Option<&'static str>,
    /// Its part of the width.
    share: f32,
    /// In the order of `Picture::handles`.
    points: &'static [Hand],
    numbers: &'static [&'static str],
}

/// A point, and what a hand moves there.
struct Hand {
    label: Option<&'static str>,
    cursor: CursorStyle,
    moves: &'static [Move],
}

/// A value, and how it follows the hand in a picture of this size.
type Move = (&'static str, fn(Size<Pixels>) -> Way);

const fn hand(label: &'static str, cursor: CursorStyle, moves: &'static [Move]) -> Hand {
    Hand {
        label: Some(label),
        cursor,
        moves,
    }
}

const UP: CursorStyle = CursorStyle::ResizeUpDown;
const ASIDE: CursorStyle = CursorStyle::ResizeLeftRight;
const BOTH: CursorStyle = CursorStyle::ClosedHand;

/// A level in the pictures of the last seconds.
const LEVEL: fn(Size<Pixels>) -> Way = |area| Way::Level(area.height / -graph::FLOOR as f32);
/// A level behind a compressor.
const BEHIND: fn(Size<Pixels>) -> Way =
    |area| Way::Level(area.height / (graph::LOUDEST - graph::FLOOR) as f32);
/// The whole range of a ratio is only a few dB in the picture, too little for a
/// hand: the point moves slower than that.
const RATIO: fn(Size<Pixels>) -> Way = |area| Way::Up(area.height * -0.6);
/// The gain of a band: the picture goes further than the band.
const BAND: fn(Size<Pixels>) -> Way = |area| {
    const RANGE: f64 = 24.0;
    Way::Up(area.height * (RANGE / (2.0 * graph::GAINS)) as f32)
};
const PITCH: fn(Size<Pixels>) -> Way = |area| Way::Pitch(area.width);
/// The point of the exciter stands on the ramp, which gets shorter on its way.
const EDGE: fn(Size<Pixels>) -> Way = |area| Way::Pitch(area.width * (1.0 - graph::RAMP));
const HARMONICS: fn(Size<Pixels>) -> Way = |area| Way::Up(area.height * graph::HARMONICS);
const ATTACK: fn(Size<Pixels>) -> Way = |area| Way::Right(area.width * graph::TIMES[0]);
const RELEASE: fn(Size<Pixels>) -> Way = |area| Way::Right(area.width * graph::TIMES[1]);

static HIGH_PASS: [Stage; 1] = [Stage {
    title: None,
    share: 1.0,
    points: &[hand("Frequency", ASIDE, &[("hpfFrequency", PITCH)])],
    numbers: &["hpfFrequency", "hpfSlope"],
}];

static DE_ESSER: [Stage; 3] = [
    Stage {
        title: Some("When"),
        share: 40.0,
        points: &[hand(
            "S sounds",
            BOTH,
            &[
                ("deesserFrequency", PITCH),
                ("deesserThreshold", |area| {
                    Way::Level(area.height / -SILENCE)
                }),
            ],
        )],
        numbers: &["deesserThreshold", "deesserFrequency"],
    },
    Stage {
        title: Some("How much"),
        share: 30.0,
        points: &[
            hand("Gain", UP, &[("deesserGain", BEHIND)]),
            hand("Ratio", UP, &[("deesserRatio", RATIO)]),
        ],
        numbers: &["deesserRatio", "deesserGain"],
    },
    Stage {
        title: Some("How fast"),
        share: 30.0,
        points: &[
            hand("Attack", ASIDE, &[("deesserAttack", ATTACK)]),
            hand("Release", ASIDE, &[("deesserRelease", RELEASE)]),
        ],
        numbers: &["deesserAttack", "deesserRelease"],
    },
];

static NOISE_GATE: [Stage; 3] = [
    Stage {
        title: Some("When"),
        share: 40.0,
        points: &[
            hand("Threshold", UP, &[("noiseGateThreshold", LEVEL)]),
            hand(
                "Estimate: closes here",
                UP,
                &[("noiseGateHysteresis", |area| {
                    Way::Up(area.height * (graph::HYSTERESIS / graph::FLOOR) as f32)
                })],
            ),
        ],
        numbers: &["noiseGateThreshold", "noiseGateHysteresis"],
    },
    Stage {
        title: Some("How much"),
        share: 20.0,
        points: &[hand(
            "Range",
            UP,
            &[("noiseGateRange", |area| {
                Way::Level(area.height * graph::PAUSES / 100.0)
            })],
        )],
        numbers: &["noiseGateRange"],
    },
    Stage {
        title: Some("How fast"),
        share: 40.0,
        points: &[
            hand(
                "Attack",
                ASIDE,
                &[("noiseGateAttack", |area| {
                    Way::Right(area.width * graph::GATE_TIMES[0])
                })],
            ),
            hand(
                "Hold",
                ASIDE,
                &[("noiseGateHold", |area| {
                    Way::Right(area.width * graph::GATE_TIMES[1])
                })],
            ),
            hand(
                "Release",
                ASIDE,
                &[("noiseGateRelease", |area| {
                    Way::Right(area.width * graph::GATE_TIMES[2])
                })],
            ),
        ],
        numbers: &["noiseGateAttack", "noiseGateHold", "noiseGateRelease"],
    },
];

static COMPRESSOR: [Stage; 3] = [
    Stage {
        title: Some("When"),
        share: 44.0,
        points: &[hand("Threshold", UP, &[("compressorThreshold", LEVEL)])],
        numbers: &["compressorThreshold"],
    },
    Stage {
        title: Some("How much"),
        share: 28.0,
        points: &[
            hand("Gain", UP, &[("compressorGain", BEHIND)]),
            hand("Ratio", UP, &[("compressorRatio", RATIO)]),
        ],
        numbers: &["compressorRatio", "compressorGain"],
    },
    Stage {
        title: Some("How fast"),
        share: 28.0,
        points: &[
            hand("Attack", ASIDE, &[("compressorAttack", ATTACK)]),
            hand("Release", ASIDE, &[("compressorRelease", RELEASE)]),
        ],
        numbers: &["compressorAttack", "compressorRelease"],
    },
];

static EQUALIZER: [Stage; 1] = [Stage {
    title: None,
    share: 1.0,
    points: &[
        hand("Low", BOTH, &[("eqLowShelf", PITCH), ("eqLowGain", BAND)]),
        hand("Mid", BOTH, &[("eqMidBell", PITCH), ("eqMidGain", BAND)]),
        hand("High", BOTH, &[("eqHighBell", PITCH), ("eqHighGain", BAND)]),
    ],
    numbers: &[
        "eqLowShelf",
        "eqLowGain",
        "eqMidBell",
        "eqMidGain",
        "eqHighBell",
        "eqHighGain",
    ],
}];

static EXCITER: [Stage; 1] = [Stage {
    title: None,
    share: 1.0,
    points: &[
        hand(
            "Big Bottom",
            BOTH,
            &[("aphexBBTune", EDGE), ("aphexBBDrive", HARMONICS)],
        ),
        hand(
            "Aural Exciter",
            BOTH,
            &[("aphexAETune", EDGE), ("aphexAEMix", HARMONICS)],
        ),
    ],
    numbers: &["aphexBBTune", "aphexBBDrive", "aphexAETune", "aphexAEMix"],
}];

static PANNING: [Stage; 1] = [Stage {
    title: None,
    share: 1.0,
    points: &[Hand {
        label: None,
        cursor: ASIDE,
        moves: &[("channelPan", |area| Way::Right(area.width))],
    }],
    numbers: &["channelPan"],
}];

fn stages(effect: Effect) -> &'static [Stage] {
    match effect {
        Effect::HighPass => &HIGH_PASS,
        Effect::DeEsser => &DE_ESSER,
        Effect::NoiseGate => &NOISE_GATE,
        Effect::Compressor => &COMPRESSOR,
        Effect::Equalizer => &EQUALIZER,
        Effect::Exciter => &EXCITER,
        Effect::Panning => &PANNING,
    }
}

/// What a value is for, by its property.
fn explanation(name: &str) -> Option<&'static str> {
    Some(match name {
        "hpfFrequency" => "Frequency: lower sounds are taken away",
        "hpfSlope" => "Slope: how steeply the lows fall away",
        "deesserThreshold" => "Threshold: how loud an S has to be to get softer",
        "deesserFrequency" => "Frequency: only higher sounds are softened",
        "deesserRatio" => "Ratio: how much an S is softened",
        "deesserGain" => "Gain: makes the result louder",
        "deesserAttack" => "Attack: how fast it gets hold of an S",
        "deesserRelease" => "Release: how fast it lets go after an S",
        "noiseGateThreshold" => "Threshold: the gate opens when you are louder",
        "noiseGateHysteresis" => "Hysteresis: keeps the gate open for quiet endings",
        "noiseGateRange" => "Range: how much quieter a pause gets",
        "noiseGateAttack" => "Attack: how fast the gate opens",
        "noiseGateHold" => "Hold: how long the gate stays open after you stop",
        "noiseGateRelease" => "Release: how fast the gate closes",
        "compressorThreshold" => "Threshold: louder sounds are turned down",
        "compressorRatio" => "Ratio: how strongly loud sounds are turned down",
        "compressorGain" => "Gain: makes everything louder again",
        "compressorAttack" => "Attack: how fast loud sounds are turned down",
        "compressorRelease" => "Release: how fast the loudness comes back",
        "eqLowShelf" => "Low: lower sounds than this are changed",
        "eqMidBell" => "Mid: the center of the mids that are changed",
        "eqHighBell" => "High: the center of the highs that are changed",
        "eqLowGain" => "Low gain: how much louder or quieter the lows get",
        "eqMidGain" => "Mid gain: how much louder or quieter the mids get",
        "eqHighGain" => "High gain: how much louder or quieter the highs get",
        "aphexBBTune" | "aphexAETune" => "Tune: around which pitch harmonics are added",
        "aphexBBDrive" => "Drive: how many harmonics the lows get",
        "aphexAEMix" => "Harmonics: how many harmonics the highs get",
        "channelPan" => "Pan: where the voice is between left and right",
        "channelDepth" => "Depth: fuller lows with more harmonics",
        "channelSparkle" => "Sparkle: more harmonics in the highs",
        "channelPunch" => "Punch: a more even voice and quieter pauses",
        _ => return None,
    })
}

/// The name on a tile, which is narrow in a small window.
fn tile_name(effect: Effect) -> &'static str {
    match effect {
        Effect::HighPass => "High-pass",
        _ => effect.name(),
    }
}
