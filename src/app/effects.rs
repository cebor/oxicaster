//! The effects of the chosen microphone. With Advanced on: all as tiles, one of
//! them large with its faders. With Advanced off: what Depth, Sparkle and Punch
//! do, in two pictures.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, MouseButton, MouseDownEvent, Pixels, Rgba,
    Role, SharedString, Size, Stateful, Window, div, prelude::*, px, relative, text,
};

use super::controls::{Asked, Way};
use super::graph::{self, Live, Mark, Picture};
use super::mixer::{Look, Sizes};
use super::parts::{SMALL, any, button, heading, icon, knob, panel, pressable, said, tab, toggled};
use super::{Oxicaster, theme};
use crate::curves;
use crate::settings::{
    ChannelReading, Control, Effect, EffectReading, MicrophoneReading, Reading, Setting,
};
use crate::sound::{self, SILENCE};

const LIVE: &str = "Live: the stream mix, all sources together";
const PROCESSING_OFF: &str = "Processing is off: the effects do nothing.";

/// What an effect does to the sound right now, and whether it does anything.
struct Doing {
    words: String,
    is_acting: bool,
}

impl Doing {
    fn acts(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            is_acting: true,
        }
    }

    fn rests(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            is_acting: false,
        }
    }

    /// What a compressor takes away from a sound.
    fn taking(threshold: f64, ratio: f64, gain: f64, behind: f64) -> Self {
        let taken = curves::reduction(threshold, ratio, gain, behind);
        if taken < 0.5 {
            Self::rests("Estimate: takes nothing away")
        } else {
            Self::acts(format!("Estimate: takes {taken:.0} dB away"))
        }
    }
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
        let reset = microphone
            .reset
            .filter(|_| self.usable(&microphone.advanced).is_some());
        let shows_advanced = self.shows_advanced(channel, microphone);
        let hint = if shows_advanced {
            None
        } else {
            simple_hint(microphone)
        };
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
        let offset = self.on_the_way(channel, microphone);
        let is_working = is_on && microphone.processing.is_on() && offset.is_some();
        let live = self.listening.as_ref().and_then(|listening| {
            Live::new(listening, offset, |behind| match picture {
                _ if !is_working || behind <= f64::from(SILENCE) => behind,
                Some(Picture::Compressor {
                    threshold,
                    ratio,
                    gain,
                }) => curves::before_compressor(threshold, ratio, gain, behind),
                Some(Picture::NoiseGate { threshold, range }) => {
                    curves::before_gate(threshold, range, behind)
                }
                _ => behind,
            })
        });
        let doing = self.doing(channel, microphone, reading);
        let hint = microphone.processing.is_off().then_some(PROCESSING_OFF);
        let points = self.points(reading, lit, window, cx);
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
                    .child(self.large(
                        picture,
                        lit,
                        live,
                        track + px(34.0),
                        self.picture.clone(),
                        points,
                    ))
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
                            .children(doing.map(|doing| told("doing", doing, lit)))
                            .children(hint.map(|hint| said("hint", hint))),
                    ),
            )
            .child(div().flex().flex_none().gap_1().children(
                reading.values.iter().enumerate().map(|(i, value)| {
                    let look = Look {
                        color: lit,
                        track,
                        width: sizes.effect,
                        is_big: false,
                        mark: None,
                    };
                    self.fader(&format!("effect-{i}"), value, look, window, cx)
                }),
            ))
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

        let column = |label, picture, live, doing: Option<Div>| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(heading(label).h(px(20.0)).mb_2())
                .child(self.large(
                    picture,
                    color,
                    live,
                    track + px(45.0),
                    self.picture.clone(),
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
        let mut fader = |reading: &Reading, caption: &'static str| {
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
                .child(self.fader(&place, reading, look, window, cx))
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
                is_live.then(|| told("heard", Doing::rests(LIVE), color)),
            ))
            .child(fader(depth, "Fuller lows"))
            .child(fader(sparkle, "Brighter highs"))
            .child(
                column(
                    "Dynamics",
                    dynamics,
                    dynamics_live,
                    evened.map(|doing| told("doing", doing, color)),
                )
                .ml_2(),
            )
            .child(fader(punch, "Tighter, more even"))
    }

    /// The large picture of an effect, with its marks and what can be dragged in
    /// it. Without a picture only its place. `measured` gets its size.
    pub(super) fn large(
        &self,
        picture: Option<Picture>,
        color: Rgba,
        live: Option<Live>,
        height: Pixels,
        measured: Rc<Cell<Size<Pixels>>>,
        points: Vec<Stateful<Div>>,
    ) -> Div {
        div()
            .relative()
            .h(height)
            .when_some(picture, |place, picture| {
                place
                    .child(graph::draw_large(picture, color, live, measured))
                    .child(
                        div().absolute().inset_0().p(graph::PAD).child(
                            div()
                                .relative()
                                .h_full()
                                .mr(picture.gutter())
                                .children(scale(&picture))
                                .children(points),
                        ),
                    )
            })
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
                Some(Picture::NoiseGate { threshold, range }) => Some((threshold, range)),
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
            Some(self.point(
                settings.0,
                format!("{} {}, {}", frequency.title, frequency.text, gain.text),
                (x, y),
                color,
                is_usable.then_some((CursorStyle::ClosedHand, move |this: &Self| {
                    let area = this.picture.get();
                    // The picture goes further than the gain.
                    let (low, high) = GAIN_RANGE;
                    let part = (high - low) / (2.0 * graph::GAINS);
                    vec![
                        (settings.0, Way::Pitch(area.width)),
                        (settings.1, Way::Up(area.height * part as f32)),
                    ]
                })),
                cx,
            ))
        })
        .collect()
    }

    /// A point in a large picture, that belongs to `setting` and maybe another.
    /// The keyboard has the same settings elsewhere. `hand` is the cursor and what
    /// a hand moves there; without it the point only shows where they stand.
    pub(super) fn point(
        &self,
        setting: Setting,
        words: String,
        (x, y): (f32, f32),
        color: Rgba,
        hand: Option<(CursorStyle, impl Fn(&Self) -> Vec<(Setting, Way)> + 'static)>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = SharedString::from(format!("{}-point", setting.id()));
        let size = px(28.0);
        div()
            .id(id.clone())
            .accessibility_id(id)
            .role(Role::Image)
            .aria_label(words)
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
            .when_some(hand, |point, (cursor, moves)| {
                point
                    .cursor(cursor)
                    .hover(|s| s.bg(theme::faint(color, 0.35)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, _| {
                            this.grab(&moves(this), event.position);
                        }),
                    )
            })
    }

    /// What a setting stands for as it is drawn: curves travel like the faders
    /// they belong to.
    pub(super) fn drawn(&self, value: &Reading, window: &Window) -> Option<f64> {
        let held = self.held_at(value.setting);
        let to = held.or(value.position)?;
        let (min, max) = value.setting.range();
        let place = format!("curve-{}", value.setting.name());
        let to = (to - min) / (max - min);
        let drawn = self.motors.drive(place, to, held.is_some(), window);
        Some(value.setting.amount(min + drawn * (max - min)))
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
fn simple_hint(microphone: &MicrophoneReading) -> Option<String> {
    if microphone.processing.is_off() {
        return Some(PROCESSING_OFF.into());
    }
    let panning = microphone
        .effect(Effect::Panning)
        .filter(|panning| panning.switch.is_on())?;
    let pan = panning.value("channelPan")?;
    (pan.position.is_some() && pan.text != "center")
        .then(|| format!("Panned {}. Change it in Advanced.", pan.text))
}

/// The words below a picture, lit while the effect acts.
fn told(id: &'static str, doing: Doing, lit: Rgba) -> Div {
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
        .child(said(id, doing.words))
}

/// The gains a band of the equalizer goes to, in dB.
const GAIN_RANGE: (f64, f64) = (-12.0, 12.0);

/// The marks of a large picture.
fn scale(picture: &Picture) -> impl Iterator<Item = Div> + use<> {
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
    picture.scale().into_iter().flat_map(move |at| match at {
        Mark::Pitch(place, words) => {
            vec![mark(words).bottom_0().left(relative(place)).ml(px(4.0))]
        }
        // The part right of the place is empty.
        Mark::Until(place, words) => vec![
            mark(words)
                .bottom_0()
                .right(relative(1.0 - place))
                .mr(px(4.0)),
        ],
        Mark::Below(place, words) => {
            let width = px(40.0);
            vec![
                mark(words)
                    .bottom_0()
                    .left(relative(place))
                    .w(width)
                    .ml(-width / 2.0)
                    .text_center(),
            ]
        }
        Mark::Region(place, words) => {
            vec![mark(words).top_0().left(relative(place)).ml(px(4.0))]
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
