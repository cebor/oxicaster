//! The pads: on the left the banks and the four pads of one, on the right what
//! the chosen pad does.

mod functions;

use gpui::{
    AnyElement, Context, Div, ExternalPaths, FontWeight, Pixels, Rgba, Role, SharedString,
    Stateful, Window, div, prelude::*, px, text,
};

use self::functions::{Face, short_name, summary, value_words};
use super::controls::Asked;
use super::mixer::Sizes;
use super::parts::{
    SMALL, any, button, heading, icon, lit, panel, pressable, quiet_button, said, scroll, tab,
    toggled,
};
use super::{Oxicaster, theme};
use crate::mirror::Task;
use crate::settings::{
    self, Control, Dot, Function, Group, Kind, PadReading, Play, Reading, Setting, Slot, Trigger,
    TriggerReading, VoiceReading,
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
        let dots = settings::read_dots(tree, banks);
        let slot = Slot::new(self.bank, self.position);
        let transfer = self
            .mirror
            .transfer()
            .and_then(|transfer| transfer.on(slot));
        let right = panel().id("pad-panel").flex_1().min_w_0().gap_3();
        let right = self.takes_sounds(right, slot, cx);
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(self.bank(&pads, &dots, device_bank, cx))
            .child(match (transfer, &pads[self.position]) {
                (Some(task), _) => right.child(stand_in(
                    "audio-lines",
                    "pad-hint",
                    match task {
                        Task::Load { .. } => "Loading the sound. Do not unplug the Streamer X.",
                        Task::Export { .. } => "Exporting the sound. Do not unplug the Streamer X.",
                        _ => "Clearing the pad. Do not unplug the Streamer X.",
                    },
                )),
                (None, Some(pad)) => self.pad(right, pad, device_bank, window, cx),
                (None, None) => right
                    .child(heading("Empty pad"))
                    .child(self.empty_place(tree, slot, cx)),
            })
    }

    /// Lets a file be dropped on what stands for this place, if it can get a sound.
    fn takes_sounds(
        &self,
        element: Stateful<Div>,
        slot: Slot,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if !self.mirror.can_load(slot) {
            return element;
        }
        element
            .can_drop(|dropped, _, _| {
                dropped
                    .downcast_ref::<ExternalPaths>()
                    .is_some_and(|files| files.paths().len() == 1)
            })
            .drag_over::<ExternalPaths>(|style, _, _, _| style.bg(theme::raised_hover()))
            .on_drop(cx.listener(move |this, files: &ExternalPaths, window, cx| {
                if let [path] = files.paths() {
                    this.drop_sound(slot, path, window, cx);
                }
            }))
    }

    /// What an empty place can become, or why nothing.
    fn empty_place(&self, tree: &Node, slot: Slot, cx: &mut Context<Self>) -> Div {
        let hint = |words| stand_in("layout-grid", "pad-hint", words);
        if self.mirror.is_waiting() {
            return hint("Waiting for the Streamer X.");
        }
        if let Some(why) = slot.why_closed(tree) {
            return hint(why);
        }
        if !self.mirror.may(Group::MakePads) {
            return hint("This pad is empty.");
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap_4()
            .child(said("pad-hint", "What should this pad do?").flex_none())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .w_full()
                    .max_w(px(640.0))
                    .gap_2()
                    .children(
                        Kind::ALL
                            .into_iter()
                            .filter(|kind| *kind != Kind::Sound || self.mirror.can_load(slot))
                            .map(|kind| make_tile(slot, kind, cx)),
                    ),
            )
    }

    /// The banks, and the pads of the one that is shown.
    fn bank(
        &self,
        pads: &[Option<PadReading>; 4],
        dots: &[[Option<Dot>; 4]],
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
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .child(heading("Bank"))
                    .children(device_bank.map(|bank| {
                        said("device-bank", format!("Bank {} is on the device", bank + 1))
                            .text_size(SMALL)
                            .text_color(theme::text_muted())
                    })),
            )
            .child(
                div()
                    .id("banks")
                    .role(Role::TabList)
                    .flex()
                    .flex_wrap()
                    .flex_none()
                    .gap_1()
                    .children(dots.iter().enumerate().map(|(bank, dots)| {
                        let is_chosen = bank == self.bank;
                        tab(
                            format!("bank-{}", bank + 1),
                            format!("Bank {}", bank + 1),
                            is_chosen,
                        )
                        .w(px(42.0))
                        .h(px(52.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(2.0))
                        .rounded_md()
                        .font_weight(FontWeight::MEDIUM)
                        .map(|tab| {
                            if is_chosen {
                                tab.bg(theme::raised_pressed())
                            } else {
                                tab.text_color(theme::text_muted())
                                    .hover(|s| s.bg(theme::raised()))
                                    .active(|s| s.bg(theme::raised_pressed()))
                            }
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.show_pad(bank, this.position, cx);
                        }))
                        .child(raster(dots, is_chosen))
                        .child(
                            div().relative().child((bank + 1).to_string()).when(
                                device_bank == Some(bank),
                                |number| {
                                    number.child(
                                        div()
                                            .absolute()
                                            .top(px(7.0))
                                            .right(px(-8.0))
                                            .size(px(5.0))
                                            .rounded_full()
                                            .bg(theme::text()),
                                    )
                                },
                            ),
                        )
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
        .px_2()
        .py_3()
        .flex()
        .flex_col()
        .justify_end()
        .rounded_lg()
        .on_click(cx.listener(move |this, _, _, cx| this.show_pad(bank, position, cx)));
        let button = self.takes_sounds(button, slot, cx);
        let state = |words: String| {
            said(format!("{}-state", slot.id()), words)
                .truncate()
                .text_size(SMALL)
        };
        let Some(pad) = pad else {
            return button
                .border_dashed()
                .border_color(theme::line())
                .text_color(theme::text_muted())
                .hover(|s| s.bg(theme::raised()))
                .child(state("Empty".into()));
        };
        let words = summary(pad);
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
            .children(Face::of(pad).map(|face| div().h(px(44.0)).mb_auto().child(face.draw(color))))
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
                    format!("{words}, on")
                } else {
                    words
                })
                .when(!pad.is_active, |s| s.text_color(theme::text_muted())),
            )
    }

    /// The chosen pad: what all pads have, then what its function has, then
    /// whether it can be tried out.
    fn pad(
        &self,
        panel: Stateful<Div>,
        pad: &PadReading,
        device_bank: Option<usize>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (title, trigger) = match &pad.function {
            Function::Sound { .. } => ("Sound pad", None),
            Function::Effect { trigger, .. } => ("Effect pad", Some(trigger)),
            Function::Mixer { trigger, .. } => ("Mixer pad", Some(trigger)),
            Function::Midi { trigger, .. } => ("MIDI pad", Some(trigger)),
            Function::Unknown => ("Unknown pad", None),
        };
        let panel = panel
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_4()
                    .child(self.name_field(pad, window, cx))
                    .child(self.swatches(pad, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_3()
                    .h(px(32.0))
                    .child(
                        self.kind_choice(pad.slot, cx)
                            .unwrap_or_else(|| any(heading(title).flex_none())),
                    )
                    .children(trigger.map(|trigger| self.trigger(trigger, cx))),
            );
        if let Function::Unknown = pad.function {
            let words = "oxicaster does not know this pad.";
            return panel.child(stand_in("layout-grid", "pad-hint", words));
        }
        let color = color(pad);
        panel
            .child(scroll("pad", &self.scrolls.pads, |area| {
                let area = area.flex().flex_col().gap_3();
                match &pad.function {
                    Function::Effect { voices, .. } => {
                        area.child(self.voices(voices, color, window, cx)).children(
                            voices
                                .iter()
                                .find(|reading| reading.voice == self.voice)
                                .and_then(|reading| self.voice(reading, color, window, cx)),
                        )
                    }
                    Function::Mixer { .. } => area.children(self.mixer_pad(pad, color, window, cx)),
                    Function::Sound { .. } => area.children(self.sound_pad(pad, color, cx)),
                    _ => area.children(self.midi_pad(pad, color, window, cx)),
                }
            }))
            .child(self.footer(pad, color, device_bank, cx))
    }

    /// The sound of a pad, and how it plays.
    fn sound_pad(&self, pad: &PadReading, color: Rgba, cx: &mut Context<Self>) -> Option<Div> {
        let Function::Sound {
            mode,
            play,
            repeats,
            replay,
            has_file,
        } = &pad.function
        else {
            return None;
        };
        let slot = pad.slot;
        let words = match play {
            Some(Play::Toggle) if replay.is_on() => {
                "A press starts it, the next one stops it. Then it starts from the beginning."
            }
            Some(Play::Toggle) if replay.is_off() => {
                "A press starts it, the next one stops it. Then it goes on where it stopped."
            }
            Some(Play::Toggle) => "A press starts it, the next one stops it.",
            Some(Play::Hold) => "Plays while the pad is held.",
            Some(Play::OneShot) => "A press plays it to the end, another one starts it again.",
            None => "oxicaster does not know what a press does.",
        };
        let row = || div().flex().flex_none().items_center().gap_3();
        let (can_load, can_export) = (self.mirror.can_load(slot), self.mirror.can_export(slot));
        let files = row()
            .gap_2()
            .when(can_load, |row| {
                row.child(button("load-sound", "Load sound").on_click(
                    cx.listener(move |this, _, window, cx| this.choose_sound(slot, window, cx)),
                ))
            })
            .when(can_export, |row| {
                row.child(button("export-sound", "Export").on_click(
                    cx.listener(move |this, _, window, cx| this.export_sound(slot, window, cx)),
                ))
            });
        Some(
            div()
                .flex()
                .flex_col()
                .gap_4()
                .when(can_load || can_export, |body| body.child(files))
                .child(
                    row()
                        .child(
                            div()
                                .text_size(SMALL)
                                .text_color(theme::text_muted())
                                .child(text!(id = "Press", "Press")),
                        )
                        .child(self.segments(mode, cx))
                        // It does nothing in One shot.
                        .when(*play != Some(Play::OneShot), |row| {
                            row.child(self.switch(repeats, color, cx))
                        })
                        .when(*play == Some(Play::Toggle), |row| {
                            row.child(self.switch(replay, color, cx))
                        }),
                )
                .child(note(
                    "play-note",
                    if *has_file {
                        words
                    } else {
                        "This pad has no sound yet."
                    },
                )),
        )
    }

    /// The types the pad can have. `None` when it cannot get another one now.
    fn kind_choice(&self, slot: Slot, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tree = self.mirror.tree()?;
        let now = slot.kind(tree)?;
        let is_possible = Kind::ALL
            .into_iter()
            .filter(|kind| *kind != now)
            .all(|kind| self.mirror.can_change(slot, kind));
        is_possible.then(|| {
            any(div()
                .id("pad-kind")
                .accessibility_id("pad-kind")
                .role(Role::RadioGroup)
                .aria_label("Type of the pad")
                .flex()
                .flex_none()
                .gap_1()
                .children(Kind::ALL.map(|kind| {
                    let is_chosen = kind == now;
                    let radio = pressable(format!("pad-kind-{}", kind.id()), Role::RadioButton)
                        .aria_label(kind.short())
                        .aria_toggled(toggled(is_chosen))
                        .when(!is_chosen, |radio| {
                            radio.on_click(cx.listener(move |this, _, window, cx| {
                                if kind == Kind::Sound {
                                    this.choose_sound(slot, window, cx);
                                } else {
                                    this.ask(Asked::Change(slot, kind), window, cx);
                                }
                            }))
                        });
                    let radio = segment(radio, is_chosen);
                    if is_chosen {
                        radio.child(said("pad-kind-text", kind.name()))
                    } else {
                        radio.child(kind.short())
                    }
                })))
        })
    }

    /// What a press on the pad does over time.
    fn trigger(&self, trigger: &TriggerReading, cx: &mut Context<Self>) -> Div {
        let small = || div().text_size(SMALL).text_color(theme::text_muted());
        let words = trigger.is.map(|trigger| match trigger {
            Trigger::Momentary => "On while it is held",
            Trigger::Latching => "Each press turns it on or off",
        });
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_3()
            .child(
                small()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_right()
                    .children(words.map(|words| said("trigger-note", words).truncate())),
            )
            .child(small().flex_none().child(text!("Trigger")))
            .child(self.segments(&trigger.reading, cx))
    }

    /// Whether a press on the pad is heard now, and clearing it.
    fn footer(
        &self,
        pad: &PadReading,
        color: Rgba,
        device_bank: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Div {
        let slot = pad.slot;
        let can_clear = self.mirror.can_clear(slot);
        let words = if pad.is_active {
            "On now".into()
        } else if device_bank.is_some_and(|bank| bank != slot.bank()) {
            format!(
                "Bank {} is not on the device. Switch there with its arrows to use this pad.",
                slot.bank() + 1
            )
        } else if matches!(pad.function, Function::Midi { .. }) {
            "Press the pad on the device to send it.".into()
        } else {
            "Press the pad on the device to hear it.".into()
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(32.0))
            .when(pad.is_active, |footer| {
                footer.child(div().size(px(8.0)).flex_none().rounded_full().bg(color))
            })
            .child(
                said("pad-live", words)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.0))
                    .text_color(if pad.is_active {
                        color
                    } else {
                        theme::text_muted()
                    }),
            )
            .when(can_clear, |footer| {
                footer.child(quiet_button("clear-pad", "Clear pad").on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.ask(Asked::Clear(slot), window, cx)
                    }),
                ))
            })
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
            .typing
            .as_ref()
            .filter(|typing| typing.setting == setting)
            .map_or(&pad.name.text, |typing| &typing.text);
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
    fn swatches(&self, pad: &PadReading, cx: &mut Context<Self>) -> AnyElement {
        let reading = &pad.color;
        let Some(Control::Choice(chosen)) = self.usable(reading) else {
            return any(div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .children(
                    pad.color_index()
                        .map(|index| div().size(px(16.0)).rounded(px(4.0)).bg(theme::pad(index))),
                )
                .child(locked(reading)));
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
                let radio = segment(self.radio(setting, index, name, is_chosen, cx), is_chosen);
                if is_chosen {
                    radio.child(said(format!("{}-text", setting.id()), name))
                } else {
                    radio.child(name)
                }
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

    /// All voice effects as tiles. The last three exclude each other, and are one
    /// block.
    fn voices(
        &self,
        voices: &[VoiceReading],
        color: Rgba,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut group = |is_exclusive, caption: &'static str| {
            let tiles: Vec<_> = voices
                .iter()
                .filter(|reading| reading.voice.is_exclusive() == is_exclusive)
                .map(|reading| self.voice_tile(reading, color, window, cx))
                .collect();
            let last = tiles.len().saturating_sub(1);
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
                        .child(text!(id = caption, caption)),
                )
                .child(if is_exclusive {
                    // The ground shows between the tiles as a line.
                    div()
                        .flex()
                        .gap(px(1.0))
                        .rounded_lg()
                        .bg(theme::background())
                        .children(tiles.into_iter().enumerate().map(|(i, tile)| {
                            tile.when(i == 0, |s| s.rounded_l_lg())
                                .when(i == last, |s| s.rounded_r_lg())
                        }))
                } else {
                    div()
                        .flex()
                        .gap_2()
                        .children(tiles.into_iter().map(|tile| tile.rounded_lg()))
                })
        };
        div()
            .id("voices")
            .role(Role::TabList)
            .flex()
            .flex_none()
            .gap_3()
            .child(group(false, "Can be combined"))
            .child(group(true, "Only one at a time"))
    }

    fn voice_tile(
        &self,
        reading: &VoiceReading,
        color: Rgba,
        window: &Window,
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
            .gap_1()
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
                    .truncate()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .when(!is_on, |s| s.text_color(theme::text_muted()))
                    .child(short_name(voice)),
            )
            .when(!Sizes::new(window).is_low, |tile| {
                tile.child(
                    div()
                        .h(px(30.0))
                        .children(Face::of_voice(reading).map(|face| face.draw(color))),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.tile_switch(&reading.switch, color, cx))
                    .children(value_words(reading).map(|words| {
                        said(format!("voice-{}-value", voice.id()), words)
                            .min_w_0()
                            .truncate()
                            .text_size(SMALL)
                            .text_color(theme::text_muted())
                    })),
            )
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

/// The pads of a bank, placed as on the device: down the first column, then the
/// second.
fn raster(dots: &[Option<Dot>; 4], is_chosen: bool) -> Div {
    let dot = |dot: Option<Dot>| {
        let square = div().size(px(9.0)).rounded(px(3.0));
        let Some(dot) = dot else {
            return square.border_1().border_color(if is_chosen {
                theme::edge()
            } else {
                theme::line()
            });
        };
        let color = dot.color.map_or(theme::unlit(), theme::pad);
        square.bg(theme::faint(color, if dot.is_active { 1.0 } else { 0.55 }))
    };
    let column = |places: [usize; 2]| {
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .children(places.map(|place| dot(dots[place])))
    };
    div()
        .flex()
        .gap(px(2.0))
        .child(column([0, 1]))
        .child(column([2, 3]))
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

/// Makes a pad of this kind when it is pressed.
fn make_tile(slot: Slot, kind: Kind, cx: &mut Context<Oxicaster>) -> Stateful<Div> {
    let (picture, does) = match kind {
        Kind::Sound => ("audio-lines", "Plays a WAV or MP3 file"),
        Kind::Effect => ("venetian-mask", "Changes your voice"),
        Kind::Mixer => ("activity", "Censors, fades or ducks"),
        Kind::Midi => ("piano", "Sends a MIDI message"),
    };
    let id = format!("make-{}", kind.id());
    pressable(id.clone(), Role::Button)
        .aria_label(kind.name())
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .px_2()
        .py_4()
        .rounded_lg()
        .border_1()
        .border_color(gpui::transparent_black())
        .bg(theme::raised())
        .hover(|s| s.bg(theme::raised_hover()))
        .active(|s| s.bg(theme::raised_pressed()))
        .on_click(cx.listener(move |this, _, window, cx| {
            if kind == Kind::Sound {
                this.choose_sound(slot, window, cx);
            } else {
                this.make(slot, kind, cx);
            }
        }))
        .child(icon(picture, theme::text()).size(px(40.0)).mb_2())
        .child(div().font_weight(FontWeight::SEMIBOLD).child(text!(
            id = SharedString::from(format!("{id}-name")),
            kind.name()
        )))
        .child(
            said(format!("{id}-does"), does)
                .text_size(SMALL)
                .text_color(theme::text_muted()),
        )
}

/// The look of one of a few choices, all in sight.
fn segment(radio: Stateful<Div>, is_chosen: bool) -> Stateful<Div> {
    let radio = radio
        .flex()
        .items_center()
        .h(px(32.0))
        .px_3()
        .rounded_md()
        .border_1()
        .border_color(gpui::transparent_black());
    if is_chosen {
        radio
            .bg(theme::raised_pressed())
            .font_weight(FontWeight::SEMIBOLD)
    } else {
        radio
            .bg(theme::raised())
            .text_color(theme::text_muted())
            .hover(|s| s.bg(theme::raised_hover()))
            .active(|s| s.bg(theme::raised_pressed()))
    }
}

pub(super) fn radio_group(reading: &Reading) -> Stateful<Div> {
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

/// In place of what can be set, where there is nothing.
fn stand_in(name: &str, id: &'static str, words: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(120.0))
        .items_center()
        .justify_center()
        .gap_2()
        .child(icon(name, theme::unlit()).size(px(40.0)).mb_2())
        .child(said(id, words).flex_none())
}
