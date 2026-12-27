//! The pads: on the left the banks and the four pads of one, on the right what
//! the chosen pad does.

use gpui::{
    AnyElement, Context, Div, FontWeight, Pixels, Rgba, Role, SharedString, Stateful, Window, div,
    prelude::*, px, text,
};

use super::controls::Asked;
use super::mixer::{Look, Sizes};
use super::parts::{
    SMALL, any, button, heading, lit, panel, pressable, said, scroll, tab, toggled,
};
use super::{Oxicaster, theme};
use crate::settings::{
    self, Control, Function, Group, PadReading, Reading, Setting, Slot, Voice, VoiceReading,
};
use crate::state::Node;

/// A pad with the ring around it.
const PAD: Pixels = px(136.0);

impl Oxicaster {
    pub(super) fn pads(&self, tree: &Node, window: &Window, cx: &mut Context<Self>) -> Div {
        let pads = settings::read_pads(tree, self.bank);
        let device_bank = settings::device_bank(tree);
        // The bank that is shown stays, also when its pads are cleared elsewhere.
        let banks = settings::count_banks(tree)
            .max(self.bank + 1)
            .max(device_bank.map_or(0, |bank| bank + 1));
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(self.bank(&pads, banks, device_bank, cx))
            .child(
                panel()
                    .flex_1()
                    .min_w_0()
                    .child(scroll("pad", &self.scrolls.pads, |area| {
                        let content = area.flex().flex_col().gap_3();
                        match &pads[self.position] {
                            Some(pad) => self.pad(content, pad, window, cx),
                            None => content
                                .child(heading("Empty pad"))
                                .child(hint("This pad is empty. oxicaster cannot make pads yet.")),
                        }
                    })),
            )
    }

    /// The banks, and the pads of the one that is shown.
    fn bank(
        &self,
        pads: &[Option<PadReading>; 4],
        banks: usize,
        device_bank: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Div {
        let column = |positions: [usize; 2], cx: &mut Context<Self>| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .children(positions.map(|position| {
                    let is_chosen = position == self.position;
                    ring(
                        is_chosen,
                        self.pad_button(position, pads[position].as_ref(), cx),
                    )
                    .size(PAD)
                    .p(px(3.0))
                    .border_2()
                    .rounded(px(12.0))
                }))
        };
        panel()
            .flex_none()
            .w(px(300.0))
            .child(heading("Bank"))
            .child(
                div()
                    .id("banks")
                    .role(Role::TabList)
                    .flex()
                    .flex_wrap()
                    .flex_none()
                    .gap_1()
                    .children((0..banks).map(|bank| {
                        let is_chosen = bank == self.bank;
                        tab(
                            format!("bank-{}", bank + 1),
                            format!("Bank {}", bank + 1),
                            is_chosen,
                        )
                        .relative()
                        .w(px(30.0))
                        .h(px(36.0))
                        .flex()
                        .justify_center()
                        .pt(px(4.0))
                        .rounded_md()
                        .font_weight(FontWeight::MEDIUM)
                        .map(|tab| {
                            if is_chosen {
                                tab.bg(theme::raised_pressed())
                            } else {
                                tab.text_color(theme::text_muted())
                                    .hover(|s| s.bg(theme::raised()))
                            }
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.show_pad(bank, this.position, cx);
                        }))
                        .child((bank + 1).to_string())
                        .when(device_bank == Some(bank), |tab| {
                            tab.child(
                                div()
                                    .absolute()
                                    .bottom(px(4.0))
                                    .left(px(11.5))
                                    .size(px(5.0))
                                    .rounded_full()
                                    .bg(theme::text()),
                            )
                        })
                    })),
            )
            .child(
                div()
                    .h(px(18.0))
                    .flex_none()
                    .text_size(SMALL)
                    .text_color(theme::text_muted())
                    .children(device_bank.map(|bank| {
                        said("device-bank", format!("Bank {} is on the device", bank + 1))
                    })),
            )
            .child(
                div()
                    .id("pads")
                    .role(Role::TabList)
                    .flex()
                    .flex_none()
                    .gap_1()
                    // Down the first column, then the second, as on the device.
                    .child(column([0, 1], cx))
                    .child(column([2, 3], cx)),
            )
    }

    /// Lit while the pad is active on the device.
    fn pad_button(
        &self,
        position: usize,
        pad: Option<&PadReading>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let bank = self.bank;
        let slot = Slot::new(bank, position);
        let name = pad.map_or("Empty", name);
        let button = tab(
            slot.id(),
            format!("{}: {name}", slot.name()),
            position == self.position,
        )
        .size_full()
        .p_3()
        .flex()
        .flex_col()
        .justify_end()
        .rounded_lg()
        .on_click(cx.listener(move |this, _, _, cx| this.show_pad(bank, position, cx)));
        let state = |words: String| said(format!("{}-state", slot.id()), words).text_size(SMALL);
        let Some(pad) = pad else {
            return button
                .border_dashed()
                .border_color(theme::line())
                .text_color(theme::text_muted())
                .hover(|s| s.bg(theme::raised()))
                .child(state("Empty".into()));
        };
        let kind = match pad.function {
            Function::Sound => "Sound",
            Function::Effect { .. } => "Effect",
            Function::Mixer { .. } => "Mixer",
            Function::Midi { .. } => "MIDI",
            Function::Unknown => "Unknown",
        };
        let color = color(pad);
        button
            .map(|button| {
                if pad.is_active {
                    lit(button, color)
                } else {
                    button
                        .bg(theme::raised())
                        .border_color(theme::faint(color, 0.45))
                        .hover(|s| s.bg(theme::raised_hover()))
                        .active(|s| s.bg(theme::raised_pressed()))
                }
            })
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(text!(
                        id = SharedString::from(format!("{}-name", slot.id())),
                        name.to_owned()
                    )),
            )
            .child(
                state(if pad.is_active {
                    format!("{kind}, on")
                } else {
                    kind.into()
                })
                .when(!pad.is_active, |s| s.text_color(theme::text_muted())),
            )
    }

    /// The chosen pad: what all pads have, then what its type has.
    fn pad(
        &self,
        content: Stateful<Div>,
        pad: &PadReading,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let color = color(pad);
        let (title, trigger) = match &pad.function {
            Function::Sound => ("Sound pad", None),
            Function::Effect { trigger, .. } => ("Effect pad", Some(trigger)),
            Function::Mixer { trigger, .. } => ("Mixer pad", Some(trigger)),
            Function::Midi { trigger, .. } => ("MIDI pad", Some(trigger)),
            Function::Unknown => ("Unknown pad", None),
        };
        let locked = match pad.function {
            Function::Sound => Some("Sound pads can only be looked at for now."),
            Function::Unknown => Some("oxicaster does not know this pad."),
            _ => None,
        };
        let slot = pad.slot;
        let can_clear = self.can_change(Group::ClearPads)
            && self
                .tree
                .as_ref()
                .is_some_and(|tree| slot.clear(tree).is_some());
        let content = content
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_4()
                    .child(self.name_field(pad, window, cx))
                    .child(self.swatches(&pad.color, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_4()
                    .h(px(32.0))
                    .child(heading(title).flex_1())
                    .children(trigger.map(|trigger| {
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .text_size(SMALL)
                                    .text_color(theme::text_muted())
                                    .child(text!("Trigger")),
                            )
                            .child(self.segments(trigger, cx))
                    }))
                    .when(can_clear, |row| {
                        row.child(button("clear-pad", "Clear pad").on_click(cx.listener(
                            move |this, _, window, cx| this.ask(Asked::Clear(slot), window, cx),
                        )))
                    }),
            )
            .children(locked.map(hint));
        match &pad.function {
            Function::Sound | Function::Unknown => content,
            Function::Effect { voices, .. } => {
                content.child(self.voices(voices, color, cx)).children(
                    voices
                        .iter()
                        .find(|reading| reading.voice == self.voice)
                        .map(|reading| self.voice(reading, color, window, cx)),
                )
            }
            Function::Mixer {
                mode,
                values,
                exclude,
                plays_own_sound,
                ..
            } => content
                .child(self.segments(mode, cx))
                .child(self.faders(values, color, true, window, cx))
                .children(
                    exclude
                        .as_ref()
                        .map(|exclude| div().flex().child(self.switch(exclude, color, cx))),
                )
                .when(values.iter().any(is_depth), |content| {
                    content.child(note(
                        "depth-note",
                        "Depth is the same for all ducking pads. The other sources get quieter \
                         while you speak.",
                    ))
                })
                .when(*plays_own_sound, |content| {
                    content.child(note(
                        "sound-note",
                        "This pad plays a sound of its own. oxicaster cannot change that yet.",
                    ))
                }),
            Function::Midi {
                custom,
                message,
                send,
                values,
                ..
            } => content
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .child(self.switch(custom, color, cx)),
                )
                .when(custom.is_off(), |content| {
                    content.child(note(
                        "default-note",
                        format!(
                            "Sends control change {} on channel 1: 127 when pressed, 0 when \
                             released.",
                            pad.slot.index()
                        ),
                    ))
                })
                .when(custom.is_on(), |content| {
                    content
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .flex_wrap()
                                .gap_4()
                                .child(self.segments(message, cx))
                                .child(self.segments(send, cx)),
                        )
                        .child(self.faders(values, color, true, window, cx))
                }),
        }
    }

    fn name_field(&self, pad: &PadReading, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let setting = pad.name.setting;
        if !matches!(self.usable(&pad.name), Some(Control::Text)) {
            return any(said("pad-name-text", name(pad).to_owned())
                .w(px(240.0))
                .flex_none()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD));
        }
        let typed = self
            .naming
            .as_ref()
            .filter(|naming| naming.setting == setting)
            .map_or(&pad.name.text, |naming| &naming.text);
        let is_focused = self.name_focus.is_focused(window);
        let focus = self.name_focus.clone();
        any(div()
            .id("pad-name")
            .accessibility_id("pad-name")
            .role(Role::TextInput)
            .aria_label(pad.name.title.clone())
            .aria_value(typed.clone())
            .track_focus(&self.name_focus)
            .flex()
            .flex_none()
            .items_center()
            // Keeps the end in sight, where the letters are typed.
            .justify_end()
            .overflow_hidden()
            .whitespace_nowrap()
            .w(px(240.0))
            .h(px(32.0))
            .px_2()
            .rounded_md()
            .border_1()
            .border_color(theme::edge())
            .bg(theme::background())
            .focus(|s| s.border_color(theme::text()))
            .cursor_text()
            .on_click(move |_, window, cx| window.focus(&focus, cx))
            .on_key_down(cx.listener(move |this, event, window, cx| {
                this.type_name(setting, event, window, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .mr_auto()
                    .when(typed.is_empty() && !is_focused, |s| {
                        s.text_color(theme::text_muted()).child("Name")
                    })
                    .child(typed.clone())
                    .when(is_focused, |s| {
                        s.child(div().w(px(1.0)).h(px(18.0)).bg(theme::text()))
                    }),
            ))
    }

    /// The colors a pad can have.
    fn swatches(&self, reading: &Reading, cx: &mut Context<Self>) -> AnyElement {
        let Some(Control::Choice(chosen)) = self.usable(reading) else {
            return any(locked(reading));
        };
        let setting = reading.setting;
        any(
            radio_group(reading).children(setting.choices().enumerate().map(|(index, name)| {
                let is_chosen = index == chosen;
                ring(
                    is_chosen,
                    self.radio(setting, index, name, is_chosen, cx)
                        .size_full()
                        .rounded(px(5.0))
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .bg(theme::pad(index))
                        .hover(|s| s.opacity(0.85))
                        .active(|s| s.opacity(0.7))
                        .when(is_chosen, |swatch| {
                            swatch.child(said_silently(setting, name).size_full())
                        }),
                )
                .size(px(24.0))
                .rounded(px(8.0))
            })),
        )
    }

    /// One of a few choices, all in sight.
    fn segments(&self, reading: &Reading, cx: &mut Context<Self>) -> AnyElement {
        let Some(Control::Choice(chosen)) = self.usable(reading) else {
            return any(locked(reading));
        };
        let setting = reading.setting;
        any(
            radio_group(reading).children(setting.choices().enumerate().map(|(index, name)| {
                let is_chosen = index == chosen;
                self.radio(setting, index, name, is_chosen, cx)
                    .flex()
                    .items_center()
                    .h(px(32.0))
                    .px_3()
                    .rounded_md()
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .map(|segment| {
                        if is_chosen {
                            segment
                                .bg(theme::raised_pressed())
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(said(format!("{}-text", setting.id()), name))
                        } else {
                            segment
                                .bg(theme::raised())
                                .text_color(theme::text_muted())
                                .hover(|s| s.bg(theme::raised_hover()))
                                .active(|s| s.bg(theme::raised_pressed()))
                                .child(name)
                        }
                    })
            })),
        )
    }

    fn radio(
        &self,
        setting: Setting,
        index: usize,
        name: &'static str,
        is_chosen: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        pressable(format!("{}-{index}", setting.id()), Role::RadioButton)
            .aria_label(name)
            .aria_toggled(toggled(is_chosen))
            .on_click(cx.listener(move |this, _, _, cx| this.pick(setting, index, cx)))
    }

    /// All voice effects as tiles. The last three exclude each other.
    fn voices(
        &self,
        voices: &[VoiceReading],
        color: Rgba,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut tiles = |is_exclusive| {
            let tiles: Vec<_> = voices
                .iter()
                .filter(|reading| reading.voice.is_exclusive() == is_exclusive)
                .map(|reading| self.voice_tile(reading, color, cx))
                .collect();
            div().flex().gap_2().children(tiles)
        };
        div()
            .id("voices")
            .role(Role::TabList)
            .flex()
            .flex_none()
            .items_end()
            .gap_2()
            .child(tiles(false).flex_1().min_w_0())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .border_b_1()
                            .border_color(theme::line())
                            .text_size(SMALL)
                            .text_color(theme::text_muted())
                            .child(text!("Only one of these at a time")),
                    )
                    .child(tiles(true)),
            )
    }

    fn voice_tile(
        &self,
        reading: &VoiceReading,
        color: Rgba,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let voice = reading.voice;
        let is_chosen = self.voice == voice;
        let is_on = reading.switch.is_on();
        let color = if is_on { color } else { theme::unlit() };
        tab(format!("voice-{}", voice.id()), voice.name(), is_chosen)
            .flex_1()
            .min_w_0()
            .p_2()
            .flex()
            .flex_col()
            .items_start()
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
                    this.voice = voice;
                    cx.notify();
                }
            }))
            .child(
                div()
                    .w_full()
                    .truncate()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .when(!is_on, |s| s.text_color(theme::text_muted()))
                    .child(match voice {
                        Voice::Disguise => "Disguise",
                        Voice::PitchShift => "Pitch",
                        _ => voice.name(),
                    }),
            )
            .child(self.tile_switch(&reading.switch, color, cx))
    }

    /// What the chosen voice effect can be set to, also while it is off.
    fn voice(
        &self,
        reading: &VoiceReading,
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let color = if reading.switch.is_on() {
            color
        } else {
            theme::unlit()
        };
        let (choices, amounts): (Vec<_>, Vec<_>) = reading
            .values
            .iter()
            .partition(|value| value.setting.choices().next().is_some());
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_3()
            .when(reading.values.is_empty(), |body| {
                body.child(note("voice-note", "There is nothing to set."))
            })
            .children(choices.into_iter().map(|value| self.segments(value, cx)))
            .when(!amounts.is_empty(), |body| {
                body.child(self.faders(amounts, color, false, window, cx))
            })
    }

    fn faders<'a>(
        &self,
        values: impl IntoIterator<Item = &'a Reading>,
        color: Rgba,
        is_big: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let sizes = Sizes::new(window);
        div()
            .flex()
            .flex_none()
            .gap_1()
            .children(values.into_iter().enumerate().map(|(i, value)| {
                let look = Look {
                    color,
                    track: sizes.pads,
                    width: if is_big { px(84.0) } else { sizes.effect },
                    is_big,
                    mark: None,
                };
                self.fader(&format!("pad-{i}"), value, look, window, cx)
            }))
    }
}

fn color(pad: &PadReading) -> Rgba {
    pad.color_index().map_or(theme::unlit(), theme::pad)
}

fn name(pad: &PadReading) -> &str {
    if pad.name.text.is_empty() {
        "Unnamed"
    } else {
        &pad.name.text
    }
}

fn is_depth(reading: &Reading) -> bool {
    reading.setting.name() == "duckerDepth"
}

/// White around what is chosen, apart from it, so that its color stays its own.
fn ring(is_chosen: bool, element: Stateful<Div>) -> Div {
    div()
        .flex_none()
        .p(px(1.0))
        .border_1()
        .border_color(if is_chosen {
            theme::text().into()
        } else {
            gpui::transparent_black()
        })
        .child(element)
}

fn radio_group(reading: &Reading) -> Stateful<Div> {
    let id = reading.setting.id();
    div()
        .id(id.clone())
        .accessibility_id(id)
        .role(Role::RadioGroup)
        .aria_label(reading.title.clone())
        .flex()
        .flex_none()
        .gap_1()
}

/// The choice of a setting that cannot be changed.
fn locked(reading: &Reading) -> Stateful<Div> {
    said(
        format!("{}-text", reading.setting.id()),
        reading.text.clone(),
    )
    .flex_none()
    .text_color(theme::text_muted())
}

/// The value of a setting for the accessibility tree, where a color shows it.
fn said_silently(setting: Setting, words: &'static str) -> Stateful<Div> {
    let id = format!("{}-text", setting.id());
    div()
        .id(id.clone())
        .accessibility_id(id)
        .role(Role::Label)
        .aria_label(words)
}

fn note(id: &'static str, words: impl Into<SharedString>) -> Stateful<Div> {
    said(id, words)
        .flex_none()
        .text_size(px(13.0))
        .text_color(theme::text_muted())
}

/// Why nothing of a pad can be changed.
fn hint(words: &'static str) -> Stateful<Div> {
    note("pad-hint", words)
}
