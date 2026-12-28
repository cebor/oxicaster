//! What a pad does: for each function a picture of it with points to drag, and
//! below it the values as numbers, which the keyboard has too. The same pictures
//! are small on the pads and tiles.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, Pixels, Rgba, Role, SharedString, Size,
    Stateful, Window, div, prelude::*, px, relative, text,
};

use super::super::controls::Way;
use super::super::graph::{self, Picture};
use super::super::mixer::Sizes;
use super::super::parts::{SMALL, TITLE, any, icon, said, toggled};
use super::super::values::{Notes, handles, large, numbers};
use super::super::{Oxicaster, theme};
use super::{locked, note, radio_group, stand_in};
use crate::settings::{
    Control, Function, Message, MixerReading, PadReading, Reading, Send, Slot, Trigger, Voice,
    VoiceReading,
};
use crate::sound;

const ESTIMATE: &str = "Estimate: the device does not tell the exact curve.";

/// What a pad does, small.
pub enum Face {
    Picture(Picture),
    Icon(&'static str),
}

impl Face {
    pub fn of(pad: &PadReading) -> Option<Self> {
        match &pad.function {
            Function::Effect { voices, .. } => {
                Self::of_voice(voices.iter().find(|voice| voice.switch.is_on())?)
            }
            Function::Mixer { .. } => mixer_picture(&pad.function, amount).map(Self::Picture),
            Function::Midi { .. } => Some(Self::Icon("piano")),
            Function::Sound => Some(Self::Icon("audio-lines")),
            Function::Unknown => None,
        }
    }

    pub fn of_voice(reading: &VoiceReading) -> Option<Self> {
        match reading.voice {
            Voice::Robot => Some(Self::Icon("bot")),
            Voice::Disguise => Some(Self::Icon("venetian-mask")),
            _ => voice_picture(reading, amount).map(Self::Picture),
        }
    }

    pub fn draw(self, color: Rgba) -> AnyElement {
        match self {
            Self::Picture(picture) => any(graph::draw_small(picture, color)),
            Self::Icon(name) => any(div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .bg(theme::groove())
                .child(icon(name, color))),
        }
    }
}

/// What a setting stands for, as it is.
fn amount(reading: &Reading) -> Option<f64> {
    Some(reading.setting.amount(reading.position?))
}

/// `None` for an effect without a picture, and when the device does not have it
/// as expected.
fn voice_picture(
    reading: &VoiceReading,
    amount: impl Fn(&Reading) -> Option<f64>,
) -> Option<Picture> {
    let amount = |name| amount(reading.value(name)?);
    Some(match reading.voice {
        Voice::Reverb => Picture::Reverb {
            level: amount("reverbMix")?,
            size: reading.value("reverbModel")?.choice?,
        },
        Voice::Echo => Picture::Echo {
            level: amount("echoMix")?,
            delay: amount("echoDelay")?,
            decay: amount("echoDecay")?,
        },
        Voice::Megaphone => Picture::Steps(lit(amount("distortionIntensity")?)),
        Voice::PitchShift => Picture::Pitch(amount("pitchShiftSemitones")?),
        Voice::Robot | Voice::Disguise => return None,
    })
}

/// How many lights stand for an intensity from 0 to 1. One is always lit.
fn lit(intensity: f64) -> usize {
    (intensity * (graph::LIGHTS - 1) as f64).round() as usize + 1
}

/// `None` when the device does not have the function as expected.
fn mixer_picture(function: &Function, amount: impl Fn(&Reading) -> Option<f64>) -> Option<Picture> {
    let Function::Mixer {
        trigger,
        does: Some(does),
        ..
    } = function
    else {
        return None;
    };
    Some(match does {
        MixerReading::Fade { out, into, exclude } => Picture::Fade {
            out: amount(out)?,
            into: amount(into)?,
            keeps_microphone: exclude.is_on(),
            is_latching: trigger.is == Some(Trigger::Latching),
        },
        MixerReading::Ducking { depth } => Picture::Ducking(amount(depth)?),
        MixerReading::Censor { trim, .. } => Picture::Censor(amount(trim)?),
    })
}

/// The name of a voice effect where there is little room.
pub fn short_name(voice: Voice) -> &'static str {
    match voice {
        Voice::Disguise => "Disguise",
        Voice::PitchShift => "Pitch",
        _ => voice.name(),
    }
}

/// The value that tells most about a voice effect, such as `+7`.
pub fn value_words(reading: &VoiceReading) -> Option<String> {
    let value = match reading.voice {
        Voice::Reverb => "reverbMix",
        Voice::Echo => "echoMix",
        Voice::Megaphone => "distortionIntensity",
        Voice::Robot => "robotMix",
        Voice::PitchShift => "pitchShiftSemitones",
        Voice::Disguise => return None,
    };
    let value = &reading.value(value)?.text;
    Some(match reading.voice {
        Voice::Robot => value.to_lowercase(),
        _ => value.strip_suffix(".0").unwrap_or(value).to_owned(),
    })
}

/// What a pad does, in a few words.
pub fn summary(pad: &PadReading) -> String {
    match &pad.function {
        Function::Sound => "Sound".into(),
        Function::Unknown => "Unknown".into(),
        Function::Effect { voices, .. } => {
            let on: Vec<_> = voices
                .iter()
                .filter(|reading| reading.switch.is_on())
                .collect();
            match on[..] {
                [] => "No effects".into(),
                [only] => {
                    let name = short_name(only.voice);
                    value_words(only).map_or(name.into(), |value| format!("{name} {value}"))
                }
                _ => {
                    let names: Vec<_> = on.iter().map(|on| short_name(on.voice)).collect();
                    names.join(" + ")
                }
            }
        }
        Function::Mixer { mode, does, .. } => match does {
            Some(MixerReading::Fade { out, into, .. }) => {
                format!("Fade {} / {}", out.text, into.text)
            }
            Some(
                MixerReading::Censor { trim: value, .. } | MixerReading::Ducking { depth: value },
            ) => format!("{} {}", mode.text, value.text),
            None => "Mixer".into(),
        },
        Function::Midi {
            custom,
            sends,
            values: [number, ..],
            ..
        } => {
            if custom.is_off() {
                return format!("CC {}", pad.slot.index());
            }
            match sends.filter(|_| number.position.is_some()) {
                Some(Message::Note) => format!("Note {}", number.text),
                Some(Message::ControlChange) => format!("CC {}", number.text),
                None => "MIDI".into(),
            }
        }
    }
}

/// What a MIDI pad sends with a message of its own. `None` when a part of it is
/// unavailable.
fn message_words(
    sends: Option<Message>,
    when: Option<Send>,
    values: &[Reading; 4],
) -> Option<String> {
    if values.iter().any(|value| value.position.is_none()) {
        return None;
    }
    let [number, channel, on, off] = values;
    let message = match sends? {
        Message::Note => "note",
        Message::ControlChange => "control change",
    };
    let when = match when? {
        Send::PressAndRelease => "when pressed and released",
        Send::Press => "when pressed",
        Send::Release => "when released",
    };
    Some(format!(
        "Sends {message} {} on channel {} {when}. On is {}, off is {}.",
        number.text, channel.text, on.text, off.text
    ))
}

impl Oxicaster {
    /// What a voice effect can be set to, also while it is off.
    pub(super) fn voice(
        &self,
        reading: &VoiceReading,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let color = if reading.switch.is_on() {
            color
        } else {
            theme::unlit()
        };
        let body = function();
        let stages = || div().flex().flex_none().gap_3();
        Some(match reading.voice {
            Voice::Reverb => body
                .child(self.choices(reading.value("reverbModel")?, room, color, window, cx))
                .child(
                    stages()
                        .child(self.reverb(reading, color, window, cx)?)
                        .child(self.cuts(
                            reading.value("reverbLowCut")?,
                            reading.value("reverbHighCut")?,
                            color,
                            window,
                            cx,
                        )),
                )
                .child(caption(ESTIMATE)),
            Voice::Echo => body
                .child(
                    stages()
                        .child(self.echo(reading, color, window, cx)?)
                        .child(self.cuts(
                            reading.value("echoLowCut")?,
                            reading.value("echoHighCut")?,
                            color,
                            window,
                            cx,
                        )),
                )
                .child(caption(ESTIMATE)),
            Voice::Megaphone => {
                let intensity = reading.value("distortionIntensity")?;
                body.child(
                    column()
                        .child(self.lights(intensity, color, window, cx))
                        .child(numbers([self.number(intensity, None, false, window, cx)])),
                )
            }
            Voice::Robot => {
                body.child(self.choices(reading.value("robotMix")?, |_, _| None, color, window, cx))
            }
            Voice::Disguise => body.flex_1().child(stand_in(
                "venetian-mask",
                "voice-note",
                "There is nothing to set.",
            )),
            Voice::PitchShift => body.child(self.pitch_shift(reading, color, window, cx)?),
        })
    }

    fn reverb(
        &self,
        reading: &VoiceReading,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let level = reading.value("reverbMix")?;
        let picture = voice_picture(reading, |value| self.drawn(value, window));
        let up = CursorStyle::ResizeUpDown;
        let setting = level.setting;
        let moves =
            move |this: &Self| vec![(setting, Way::Up(this.pictures[0].get().height * 0.9))];
        let points = handles(picture)
            .first()
            .map(|at| self.handle(&[level], *at, None, color, (up, moves), cx));
        let numbers = numbers([self.number(level, None, false, window, cx)]);
        Some(self.pictured(picture, color, &self.pictures[0], points, numbers, window))
    }

    fn echo(
        &self,
        reading: &VoiceReading,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let values = ["echoMix", "echoDelay", "echoDecay"].map(|name| reading.value(name));
        let [Some(level), Some(delay), Some(decay)] = values else {
            return None;
        };
        let picture = voice_picture(reading, |value| self.drawn(value, window));
        let mut points = Vec::new();
        if let [first, second] = handles(picture)[..] {
            let settings = (delay.setting, level.setting, decay.setting);
            points.push(self.handle(
                &[delay, level],
                first,
                None,
                color,
                (CursorStyle::ClosedHand, move |this| {
                    let area = this.pictures[0].get();
                    vec![
                        (settings.0, Way::Right(area.width * 0.24)),
                        (settings.1, Way::Up(area.height * 0.9)),
                    ]
                }),
                cx,
            ));
            // It is as high as the first at most. A quiet one would jump.
            let reach = 0.81 * level.position.unwrap_or(1.0).max(0.25) as f32;
            points.push(self.handle(
                &[decay],
                second,
                None,
                color,
                (CursorStyle::ResizeUpDown, move |this| {
                    vec![(settings.2, Way::Up(this.pictures[0].get().height * reach))]
                }),
                cx,
            ));
        }
        let numbers =
            numbers([level, delay, decay].map(|value| self.number(value, None, false, window, cx)));
        Some(self.pictured(picture, color, &self.pictures[0], points, numbers, window))
    }

    /// What reverb and echo let through.
    fn cuts(
        &self,
        low: &Reading,
        high: &Reading,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let drawn = |value| self.drawn(value, window);
        let picture = drawn(low)
            .zip(drawn(high))
            .map(|(low, high)| Picture::Cuts { low, high });
        let ends = [(low, graph::LOW_CUT), (high, graph::HIGH_CUT)];
        let points: Vec<_> = handles(picture)
            .into_iter()
            .zip(ends)
            .map(|(at, (value, (from, to)))| {
                let setting = value.setting;
                let way = sound::place(to) - sound::place(from);
                let moves = move |this: &Self| {
                    vec![(setting, Way::Right(this.pictures[1].get().width * way))]
                };
                let hand = (CursorStyle::ResizeLeftRight, moves);
                self.handle(&[value], at, None, color, hand, cx)
            })
            .collect();
        let numbers = numbers([low, high].map(|value| self.number(value, None, false, window, cx)));
        self.pictured(picture, color, &self.pictures[1], points, numbers, window)
    }

    fn pitch_shift(
        &self,
        reading: &VoiceReading,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let value = reading.value("pitchShiftSemitones")?;
        let setting = value.setting;
        let picture = voice_picture(reading, |value| self.drawn(value, window));
        let points: Vec<_> = handles(picture)
            .into_iter()
            .flat_map(|(x, y)| {
                let width = px(80.0);
                let words = div()
                    .id("semitones")
                    .absolute()
                    .left(relative(x))
                    .bottom(relative(y + graph::TICK))
                    .w(width)
                    .ml(-width / 2.0)
                    .mb(px(4.0))
                    .text_center()
                    .text_size(TITLE)
                    .line_height(relative(1.2))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(text!(self.words(value)));
                let moves = move |this: &Self| {
                    vec![(
                        setting,
                        Way::Right(this.pictures[0].get().width * graph::PITCH),
                    )]
                };
                let cursor = CursorStyle::ResizeLeftRight;
                [
                    words,
                    self.handle(&[value], (x, y), None, color, (cursor, moves), cx),
                ]
            })
            .collect();
        let numbers = numbers([self.number(value, None, false, window, cx)]);
        Some(self.pictured(picture, color, &self.pictures[0], points, numbers, window))
    }

    /// The intensity as lights, as many as there are steps.
    fn lights(
        &self,
        intensity: &Reading,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let setting = intensity.setting;
        let is_usable = matches!(self.usable(intensity), Some(Control::Slider { .. }));
        let lit = self.held_at(setting).or(intensity.position).map_or(0, lit);
        div()
            .id("lights")
            .role(Role::RadioGroup)
            .aria_label(intensity.title.clone())
            .flex()
            .h(Sizes::new(window).pads)
            .p(graph::PAD)
            .rounded_md()
            .bg(theme::groove())
            .children((0..graph::LIGHTS).map(|i| {
                let id = SharedString::from(format!("{}-{i}", setting.id()));
                div()
                    .id(id.clone())
                    .accessibility_id(id.clone())
                    .role(Role::RadioButton)
                    .aria_label((i + 1).to_string())
                    .aria_toggled(toggled(i + 1 == lit))
                    .group(id.clone())
                    .flex()
                    .flex_1()
                    .items_end()
                    .h_full()
                    .px(px(3.0))
                    .child(
                        div()
                            .w_full()
                            .h(relative(graph::rising(i)))
                            .rounded_sm()
                            .bg(if i < lit {
                                color
                            } else {
                                theme::raised_pressed()
                            })
                            .when(is_usable, |light| {
                                light.group_hover(id, |s| {
                                    if i < lit {
                                        s.opacity(0.85)
                                    } else {
                                        s.bg(theme::edge())
                                    }
                                })
                            }),
                    )
                    .when(is_usable, |light| {
                        light
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_to(setting, i as f64 / (graph::LIGHTS - 1) as f64, cx);
                            }))
                    })
            }))
    }

    pub(super) fn mixer_pad(
        &self,
        pad: &PadReading,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let Function::Mixer { mode, does, .. } = &pad.function else {
            return None;
        };
        let body = function().child(self.choices(mode, example, color, window, cx));
        let Some(does) = does else {
            return Some(body);
        };
        let picture = mixer_picture(&pad.function, |value| self.drawn(value, window));
        let (values, exclude, words) = match does {
            MixerReading::Censor { trim, .. } => {
                (vec![trim], None, "Trim is how loud the tone is.")
            }
            MixerReading::Fade { out, into, exclude } => (vec![out, into], Some(exclude), ESTIMATE),
            MixerReading::Ducking { depth } => (vec![depth], None, ESTIMATE),
        };
        let is_fade = matches!(does, MixerReading::Fade { .. });
        let points: Vec<_> = handles(picture)
            .into_iter()
            .zip(&values)
            .map(|(at, value)| {
                let setting = value.setting;
                let moves = move |this: &Self| {
                    let area = this.pictures[0].get();
                    vec![(
                        setting,
                        if is_fade {
                            Way::Right(area.width * graph::FADE)
                        } else {
                            Way::Up(area.height * graph::LEVEL)
                        },
                    )]
                };
                let cursor = if is_fade {
                    CursorStyle::ResizeLeftRight
                } else {
                    CursorStyle::ResizeUpDown
                };
                self.handle(&[value], at, None, color, (cursor, moves), cx)
            })
            .collect();
        let numbers = numbers(
            values
                .iter()
                .map(|value| self.number(value, None, false, window, cx)),
        )
        .children(exclude.map(|exclude| self.switch(exclude, color, cx)));
        let note = match does {
            MixerReading::Ducking { .. } => Some(note(
                "depth-note",
                "Depth is the same for all ducking pads. The other sources get quieter while you \
                 speak.",
            )),
            MixerReading::Censor {
                plays_own_sound: true,
                ..
            } => Some(note(
                "sound-note",
                "This pad plays a sound of its own. oxicaster cannot change that yet.",
            )),
            _ => None,
        };
        Some(
            body.child(self.pictured(picture, color, &self.pictures[0], points, numbers, window))
                .child(caption(words))
                .children(note),
        )
    }

    pub(super) fn midi_pad(
        &self,
        pad: &PadReading,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let Function::Midi {
            custom,
            message,
            send,
            sends,
            when,
            values,
            ..
        } = &pad.function
        else {
            return None;
        };
        let words = if custom.is_off() {
            Some(("default-note", default_words(pad.slot)))
        } else if custom.is_on() {
            message_words(*sends, *when, values).map(|words| ("message-note", words))
        } else {
            None
        };
        let named = |label: &'static str, segments| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .text_size(SMALL)
                        .text_color(theme::text_muted())
                        .child(text!(id = label, label)),
                )
                .child(segments)
        };
        Some(
            function()
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .child(self.switch(custom, color, cx)),
                )
                .when(custom.is_on(), |body| {
                    body.child(
                        div()
                            .flex()
                            .flex_none()
                            .flex_wrap()
                            .gap_x_4()
                            .gap_y_2()
                            .child(named("Message", self.segments(message, cx)))
                            .child(named("Send", self.segments(send, cx))),
                    )
                    .child(numbers(
                        values.iter().zip(&self.number_focus).map(|(value, focus)| {
                            self.number(value, Some(focus), false, window, cx)
                        }),
                    ))
                })
                .children(words.map(|(id, words)| {
                    div()
                        .flex_none()
                        .p_4()
                        .rounded_md()
                        .bg(theme::groove())
                        .child(said(id, words))
                })),
        )
    }

    /// A large picture with its points, and the numbers below it.
    fn pictured(
        &self,
        picture: Option<Picture>,
        color: Rgba,
        measured: &Rc<Cell<Size<Pixels>>>,
        points: impl IntoIterator<Item = Stateful<Div>>,
        numbers: Div,
        window: &Window,
    ) -> Div {
        let height = Sizes::new(window).pads;
        let points = points.into_iter().collect();
        column()
            .child(large(
                picture,
                color,
                None,
                height,
                measured,
                Notes::default(),
                points,
            ))
            .child(numbers)
    }

    /// A few choices side by side over the whole width, each with a face: `face`
    /// gets its place in the list and a color.
    fn choices(
        &self,
        reading: &Reading,
        face: impl Fn(usize, Rgba) -> Option<AnyElement>,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(Control::Choice(chosen)) = self.usable(reading) else {
            return any(locked(reading));
        };
        let setting = reading.setting;
        let is_low = Sizes::new(window).is_low;
        any(radio_group(reading)
            .gap_2()
            .children(setting.choices().enumerate().map(|(index, name)| {
                let is_chosen = index == chosen;
                let ink = if is_chosen { color } else { theme::unlit() };
                self.radio(setting, index, name, is_chosen, cx)
                    .flex_1()
                    .min_w_0()
                    .h(px(if is_low { 52.0 } else { 64.0 }))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .when(!is_low, |choice| choice.gap_1())
                    .rounded_lg()
                    .border_1()
                    .children(face(index, ink).map(|face| {
                        div()
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(face)
                    }))
                    .map(|choice| {
                        if is_chosen {
                            choice
                                .bg(theme::raised_pressed())
                                .border_color(color)
                                .focus_visible(|s| s.border_color(theme::text()))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(said(format!("{}-text", setting.id()), name))
                        } else {
                            choice
                                .bg(theme::raised())
                                .border_color(gpui::transparent_black())
                                .text_color(theme::text_muted())
                                .hover(|s| s.bg(theme::raised_hover()))
                                .active(|s| s.bg(theme::raised_pressed()))
                                .child(name)
                        }
                    })
            })))
    }
}

fn default_words(slot: Slot) -> String {
    format!(
        "Sends control change {} on channel 1: 127 when pressed, 0 when released.",
        slot.index()
    )
}

/// The parts of a function, one below the other.
fn function() -> Div {
    div().flex().flex_col().flex_none().gap_3()
}

fn column() -> Div {
    div().flex().flex_col().flex_1().min_w_0().gap_2()
}

fn caption(words: &'static str) -> Stateful<Div> {
    said("caption", words)
        .flex_none()
        .text_size(SMALL)
        .text_color(theme::text_muted())
}

/// The outline of a room.
fn room(size: usize, color: Rgba) -> Option<AnyElement> {
    let (width, height) = *[
        (14.0, 14.0),
        (18.0, 18.0),
        (22.0, 22.0),
        (30.0, 18.0),
        (38.0, 22.0),
    ]
    .get(size)?;
    Some(any(div()
        .w(px(width))
        .h(px(height))
        .border_2()
        .border_color(color)))
}

/// A mixer function with values it usually has.
fn example(mode: usize, color: Rgba) -> Option<AnyElement> {
    let picture = *[
        Picture::Censor(-12.0),
        Picture::Fade {
            out: 1.5,
            into: 1.5,
            keeps_microphone: false,
            is_latching: false,
        },
        Picture::Ducking(-9.0),
    ]
    .get(mode)?;
    Some(any(div()
        .w(px(72.0))
        .h(px(26.0))
        .child(graph::draw_small(picture, color))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples::{EFFECT, MIDI, MIXER, set, with_pad};
    use crate::settings::read_pads;
    use crate::state::{Node, Value};

    fn read(tree: &Node) -> PadReading {
        let [_, pad, ..] = read_pads(tree, 2);
        pad.unwrap()
    }

    /// A pad with other values than usual.
    fn pad_with(kind: i32, values: &[(&str, Value)]) -> PadReading {
        let mut tree = with_pad(kind);
        for (name, value) in values {
            set(&mut tree, &[217, 8], name, value.clone());
        }
        read(&tree)
    }

    #[test]
    fn a_summary_tells_what_a_pad_does() {
        let mut tree = with_pad(EFFECT);
        assert_eq!(summary(&read(&tree)), "No effects");
        set(&mut tree, &[219, 2], "robotOn", Value::Bool(true));
        assert_eq!(summary(&read(&tree)), "Robot voice 1");
        set(&mut tree, &[219, 2], "echoOn", Value::Bool(true));
        assert_eq!(summary(&read(&tree)), "Echo + Robot");

        for (mode, words) in [
            (0, "Censor -12.0 dB"),
            (2, "Fade 1.5 s / 1.5 s"),
            (3, "Mixer"),
            (4, "Ducking -9.0 dB"),
        ] {
            let pad = pad_with(MIXER, &[("padMixerMode", Value::Int(mode))]);
            assert_eq!(summary(&pad), words);
        }

        let number = ("padTriggerControl", Value::Int(60));
        // Without a message of its own, the number does not count.
        assert_eq!(summary(&pad_with(MIDI, &[number])), "CC 9");
        for (kind, number, words) in [
            (0, 60, "CC 60"),
            (1, 60, "Note 60"),
            (1, 128, "MIDI"),
            (2, 60, "MIDI"),
        ] {
            let pad = pad_with(
                MIDI,
                &[
                    ("padTriggerCustom", Value::Bool(true)),
                    ("padTriggerControl", Value::Int(number)),
                    ("padTriggerType", Value::Int(kind)),
                ],
            );
            assert_eq!(summary(&pad), words);
        }
    }

    #[test]
    fn a_message_is_told_only_as_a_whole() {
        let told = |name, value| {
            let Function::Midi {
                sends,
                when,
                values,
                ..
            } = pad_with(MIDI, &[(name, Value::Int(value))]).function
            else {
                panic!("not a MIDI pad");
            };
            message_words(sends, when, &values)
        };
        for (send, when) in [
            (0, "when pressed"),
            (1, "when released"),
            (2, "when pressed and released"),
        ] {
            let words = format!("Sends control change 9 on channel 1 {when}. On is 127, off is 0.");
            assert_eq!(told("padTriggerSend", send), Some(words));
        }
        let note = told("padTriggerType", 1).unwrap();
        assert!(note.starts_with("Sends note 9 on channel 1 "), "{note}");
        for (name, value) in [
            ("padTriggerSend", 3),
            ("padTriggerType", 2),
            ("padTriggerChannel", 17),
            ("padTriggerOff", -1),
        ] {
            assert_eq!(told(name, value), None, "{name}");
        }
    }

    #[test]
    fn a_mixer_pad_has_the_picture_of_its_function() {
        let picture = |mode, trigger| {
            let values = [
                ("padMixerMode", Value::Int(mode)),
                ("padMixerTriggerMode", Value::Int(trigger)),
                ("padMixerFadeOutSeconds", Value::Double(0.5)),
                ("padMixerFadeExcludeHost", Value::Bool(true)),
            ];
            mixer_picture(&pad_with(MIXER, &values).function, amount)
        };
        assert!(matches!(picture(0, 0), Some(Picture::Censor(-12.0))));
        assert!(matches!(picture(4, 0), Some(Picture::Ducking(-9.0))));
        for (trigger, latches) in [(0, false), (1, true)] {
            let Some(Picture::Fade {
                out,
                into,
                keeps_microphone: true,
                is_latching,
            }) = picture(2, trigger)
            else {
                panic!("not a fade");
            };
            assert_eq!((out, into, is_latching), (0.5, 1.5, latches));
        }
        assert!(picture(3, 0).is_none());
    }
}
