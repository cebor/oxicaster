//! What a pad does: for each function a picture of it with points to drag, and
//! below it the values as numbers, which the keyboard has too. The same pictures
//! are small on the pads and tiles.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Context, CursorStyle, Div, FocusHandle, FontWeight, MouseButton, MouseDownEvent,
    Pixels, Rgba, Role, SharedString, Size, Stateful, Window, div, prelude::*, px, relative, text,
};

use super::super::controls::Way;
use super::super::graph::{self, Picture};
use super::super::mixer::Sizes;
use super::super::parts::{BODY, LARGE, SMALL, TITLE, any, icon, said, toggled};
use super::super::{Oxicaster, theme};
use super::{locked, note, radio_group, stand_in};
use crate::settings::{Control, Function, PadReading, Reading, Setting, Slot, Voice, VoiceReading};
use crate::sound;

const ESTIMATE: &str = "Estimate: the device does not tell the exact curve.";

/// What a hand moves at a point.
type Moves = Vec<(Setting, Way)>;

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
        Voice::Reverb => {
            let size = reading.value("reverbModel")?;
            Picture::Reverb {
                level: amount("reverbMix")?,
                size: size.setting.choices().position(|name| name == size.text)?,
            }
        }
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
        values,
        exclude,
        ..
    } = function
    else {
        return None;
    };
    Some(match (values.as_slice(), exclude) {
        ([out, into], Some(exclude)) => Picture::Fade {
            out: amount(out)?,
            into: amount(into)?,
            keeps_microphone: exclude.is_on(),
            is_latching: is_latching(trigger),
        },
        ([depth], _) if is_depth(depth) => Picture::Ducking(amount(depth)?),
        ([trim], _) => Picture::Censor(amount(trim)?),
        _ => return None,
    })
}

fn is_latching(trigger: &Reading) -> bool {
    trigger.text == "Latching"
}

fn is_depth(reading: &Reading) -> bool {
    reading.setting.name() == "duckerDepth"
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
        Function::Mixer { mode, values, .. } => match values.as_slice() {
            [out, into] => format!("Fade {} / {}", out.text, into.text),
            [value] => format!("{} {}", mode.text, value.text),
            _ => "Mixer".into(),
        },
        Function::Midi {
            custom,
            message,
            values,
            ..
        } => {
            if custom.is_off() {
                return format!("CC {}", pad.slot.index());
            }
            let number = values.first().filter(|number| number.position.is_some());
            match (message.text.as_str(), number) {
                ("Note", Some(number)) => format!("Note {}", number.text),
                ("Control change", Some(number)) => format!("CC {}", number.text),
                _ => "MIDI".into(),
            }
        }
    }
}

/// What a MIDI pad sends with a message of its own. `None` when a part of it is
/// unavailable.
fn message_words(message: &Reading, send: &Reading, values: &[Reading]) -> Option<String> {
    let [number, channel, on, off] = values else {
        return None;
    };
    if values.iter().any(|value| value.position.is_none()) {
        return None;
    }
    let message = match message.text.as_str() {
        "Note" => "note",
        "Control change" => "control change",
        _ => return None,
    };
    let when = match send.text.as_str() {
        "Press and release" => "when pressed and released",
        "Press" => "when pressed",
        "Release" => "when released",
        _ => return None,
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
                        .child(numbers([self.number(intensity, None, window, cx)])),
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
        let moves = move |this: &Self| vec![(setting, Way::Up(this.picture.get().height * 0.9))];
        let points = handles(picture)
            .first()
            .map(|at| self.handle(&[level], *at, color, up, moves, cx));
        let numbers = numbers([self.number(level, None, window, cx)]);
        Some(self.pictured(picture, color, &self.picture, points, numbers, window))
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
                color,
                CursorStyle::ClosedHand,
                move |this| {
                    let area = this.picture.get();
                    vec![
                        (settings.0, Way::Right(area.width * 0.24)),
                        (settings.1, Way::Up(area.height * 0.9)),
                    ]
                },
                cx,
            ));
            // It is as high as the first at most. A quiet one would jump.
            let reach = 0.81 * level.position.unwrap_or(1.0).max(0.25) as f32;
            points.push(self.handle(
                &[decay],
                second,
                color,
                CursorStyle::ResizeUpDown,
                move |this| vec![(settings.2, Way::Up(this.picture.get().height * reach))],
                cx,
            ));
        }
        let numbers =
            numbers([level, delay, decay].map(|value| self.number(value, None, window, cx)));
        Some(self.pictured(picture, color, &self.picture, points, numbers, window))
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
                let moves =
                    move |this: &Self| vec![(setting, Way::Right(this.cuts.get().width * way))];
                self.handle(&[value], at, color, CursorStyle::ResizeLeftRight, moves, cx)
            })
            .collect();
        let numbers = numbers([low, high].map(|value| self.number(value, None, window, cx)));
        self.pictured(picture, color, &self.cuts, points, numbers, window)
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
                    vec![(setting, Way::Right(this.picture.get().width * graph::PITCH))]
                };
                let cursor = CursorStyle::ResizeLeftRight;
                [
                    words,
                    self.handle(&[value], (x, y), color, cursor, moves, cx),
                ]
            })
            .collect();
        let numbers = numbers([self.number(value, None, window, cx)]);
        Some(self.pictured(picture, color, &self.picture, points, numbers, window))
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
        let Function::Mixer {
            mode,
            values,
            exclude,
            plays_own_sound,
            ..
        } = &pad.function
        else {
            return None;
        };
        let picture = mixer_picture(&pad.function, |value| self.drawn(value, window));
        let is_fade = exclude.is_some();
        let points: Vec<_> = handles(picture)
            .into_iter()
            .zip(values)
            .map(|(at, value)| {
                let setting = value.setting;
                let moves = move |this: &Self| {
                    let area = this.picture.get();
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
                self.handle(&[value], at, color, cursor, moves, cx)
            })
            .collect();
        let numbers = numbers(
            values
                .iter()
                .map(|value| self.number(value, None, window, cx)),
        )
        .children(
            exclude
                .as_ref()
                .map(|exclude| self.switch(exclude, color, cx)),
        );
        let words = match values.as_slice() {
            [_, _] => Some(ESTIMATE),
            [depth] if is_depth(depth) => Some(ESTIMATE),
            [_] => Some("Trim is how loud the tone is."),
            _ => None,
        };
        Some(
            function()
                .child(self.choices(mode, example, color, window, cx))
                .when(!values.is_empty(), |body| {
                    body.child(self.pictured(
                        picture,
                        color,
                        &self.picture,
                        points,
                        numbers,
                        window,
                    ))
                })
                .children(words.map(caption))
                .when(values.iter().any(is_depth), |body| {
                    body.child(note(
                        "depth-note",
                        "Depth is the same for all ducking pads. The other sources get quieter \
                         while you speak.",
                    ))
                })
                .when(*plays_own_sound, |body| {
                    body.child(note(
                        "sound-note",
                        "This pad plays a sound of its own. oxicaster cannot change that yet.",
                    ))
                }),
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
            values,
            ..
        } = &pad.function
        else {
            return None;
        };
        let words = if custom.is_off() {
            Some(("default-note", default_words(pad.slot)))
        } else if custom.is_on() {
            message_words(message, send, values).map(|words| ("message-note", words))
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
                        values
                            .iter()
                            .zip(&self.number_focus)
                            .map(|(value, focus)| self.number(value, Some(focus), window, cx)),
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
            .child(self.large(picture, color, None, height, measured.clone(), points))
            .child(numbers)
    }

    /// A point that moves these values. It is named after the first.
    fn handle(
        &self,
        values: &[&Reading],
        at: (f32, f32),
        color: Rgba,
        cursor: CursorStyle,
        moves: impl Fn(&Self) -> Moves + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let is_usable = values
            .iter()
            .all(|value| matches!(self.usable(value), Some(Control::Slider { .. })));
        let words: Vec<_> = values
            .iter()
            .map(|value| format!("{} {}", value.title, value.text))
            .collect();
        let hand = is_usable.then_some((cursor, moves));
        self.point(values[0].setting, words.join(", "), at, color, hand, cx)
    }

    /// A value in figures: moved up and down like a fader, or with the arrow keys.
    /// One with a `focus` of its own can be typed too.
    fn number(
        &self,
        reading: &Reading,
        focus: Option<&FocusHandle>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let setting = reading.setting;
        let is_usable = matches!(self.usable(reading), Some(Control::Slider { .. }));
        let typed = self
            .typing
            .as_ref()
            .filter(|typing| typing.setting == setting)
            .map(|typing| typing.text.clone());
        let has_caret = is_usable && focus.is_some_and(|focus| focus.is_focused(window));
        let is_missing = reading.position.is_none();
        let body = self
            .slider(reading, cx)
            .flex_1()
            .min_w(px(72.0))
            .h(px(46.0))
            .px_3()
            .flex()
            .flex_col()
            .justify_center()
            .rounded_md()
            .border_1()
            .border_color(gpui::transparent_black())
            .bg(theme::raised())
            .child(
                div()
                    .text_size(SMALL)
                    .line_height(relative(1.2))
                    .text_color(theme::text_muted())
                    .child(reading.label),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(22.0))
                    .child(
                        said(
                            format!("{}-text", setting.id()),
                            typed.unwrap_or_else(|| self.words(reading)),
                        )
                        .map(|value| {
                            if is_missing {
                                value.text_size(BODY)
                            } else {
                                value.text_size(LARGE).font_weight(FontWeight::SEMIBOLD)
                            }
                        })
                        .when(!is_usable, |s| s.text_color(theme::text_muted())),
                    )
                    .when(has_caret, |value| {
                        value.child(div().w(px(1.0)).h(px(18.0)).bg(theme::text()))
                    }),
            );
        if !is_usable {
            return body;
        }
        body.cursor_ns_resize()
            .hover(|s| s.bg(theme::raised_hover()))
            .active(|s| s.bg(theme::raised_pressed()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.finish_typing(cx);
                    this.grab(&[(setting, Way::Up(px(200.0)))], event.position);
                }),
            )
            .when_some(focus, |body, focus| {
                body.track_focus(focus)
                    .cursor_text()
                    .on_key_down(cx.listener(move |this, event, _, cx| {
                        this.type_number(setting, event, cx);
                    }))
            })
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

fn numbers(numbers: impl IntoIterator<Item = Stateful<Div>>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .children(numbers)
}

fn caption(words: &'static str) -> Stateful<Div> {
    said("caption", words)
        .flex_none()
        .text_size(SMALL)
        .text_color(theme::text_muted())
}

fn handles(picture: Option<Picture>) -> Vec<(f32, f32)> {
    picture.map_or(Vec::new(), |picture| picture.handles())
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
