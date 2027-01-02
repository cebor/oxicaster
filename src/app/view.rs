//! The window: its header, its pages and its dialogs. Every text and control is
//! in the accessibility tree.

use gpui::{
    AnyElement, Context, Div, FontFeatures, FontWeight, IntoElement, Render, Role, SharedString,
    Stateful, Window, div, prelude::*, px, relative, text,
};

use super::mixer::Sizes;
use super::parts::{
    BODY, FONT, SMALL, TITLE, Tip, any, button, panel, pressable, primary_button, scroll, segment,
    tab, toggled,
};
use super::sources::Lower;
use super::{
    Cancel, ChooseHeadset, ChooseMicrophone, ChooseWireless, FocusNext, FocusPrevious, Oxicaster,
    Page, frame, theme,
};
use crate::mirror::{Mirror, PadTrouble, Status};
use crate::presets::{Mix, Preset};
use crate::settings::{self, Group, Source};
use crate::state::Node;

/// Whether the title bar has room for the presets only in a smaller form.
fn is_narrow(window: &Window) -> bool {
    frame::content_size(window).width < px(1140.0)
}

impl Oxicaster {
    fn header(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = match self.mirror.status() {
            Status::Disconnected => "Disconnected",
            Status::Connecting => "Connecting",
            Status::Connected => "Connected",
            Status::Failed(_) => "Not connected",
        };
        let presets = self.preset_buttons(window, cx);
        let has_room = presets.is_none() || !is_narrow(window);
        let can_change = Group::ALL.into_iter().any(|group| self.mirror.may(group));
        let update = self.update_button(has_room, cx);
        // The word for the usual state gives way first.
        let has_status = has_room || update.is_none() || !self.mirror.is_connected();
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap_4()
            .h(px(32.0))
            .children(self.title_bar(window, cx))
            .children(self.window_buttons(true, window, cx))
            .child(
                pressable("about-open", Role::Button)
                    .aria_label("About oxicaster")
                    // Behind everything else: the first is what one came for.
                    .tab_index(1)
                    // Pressing it would move the window.
                    .occlude()
                    .flex()
                    .items_center()
                    .h(px(32.0))
                    .px_2()
                    // The word stands as if it had no space and no edge around it.
                    .mx(px(-9.0))
                    .rounded_md()
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .hover(|s| s.bg(theme::raised()))
                    .active(|s| s.bg(theme::raised_pressed()))
                    .text_size(TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .tooltip(|_, cx| cx.new(|_| Tip("About oxicaster".into())).into())
                    .on_click(cx.listener(|this, _, window, cx| this.open_about(window, cx)))
                    .child(text!("oxicaster")),
            )
            .when(self.mirror.tree().is_some(), |header| {
                header.child(self.pages(cx))
            })
            .child(div().flex_1())
            .children(presets)
            .child(div().flex_1())
            .children(
                self.mirror
                    .device()
                    .filter(|_| has_room)
                    .map(|name| text!(name.to_owned())),
            )
            .children(update)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_color(theme::text_muted())
                    .when(has_status, |shown| shown.child(text!(status)))
                    .when(self.mirror.is_connected() && !can_change, |status| {
                        status.child(text!("Read-only"))
                    }),
            )
            .when(
                self.mirror.can_connect() && self.mirror.tree().is_some(),
                |header| header.child(self.connect_button(cx).occlude()),
            )
            .children(self.window_buttons(false, window, cx))
    }

    fn pages(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("pages")
            .role(Role::TabList)
            .occlude()
            .flex()
            .gap_1()
            .p(px(2.0))
            .rounded_lg()
            .bg(theme::surface())
            .children(
                [
                    (Page::Mixer, "page-mixer", "Mixer"),
                    (Page::Pads, "page-pads", "Pads"),
                    (Page::Device, "page-device", "Device"),
                ]
                .map(|(page, id, label)| {
                    let is_chosen = self.page == page;
                    tab(id, label, is_chosen)
                        .h(px(28.0))
                        .px_3()
                        .flex()
                        .items_center()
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
                            this.finish_typing(cx);
                            this.page = page;
                            cx.notify();
                        }))
                        .child(label)
                }),
            )
    }

    /// The presets and Custom side by side. Only the chosen one in words while none
    /// can be chosen in this session.
    fn preset_buttons(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.page != Page::Mixer || !self.presets.is_usable() {
            return None;
        }
        let now = Mix::read(self.mirror.tree()?)?;
        let active = self.presets.active();
        let is_changed = active.is_some_and(|preset| now != preset.mix());
        let chosen = active.map_or("Custom", Preset::name);
        let word = |shown: SharedString| {
            div()
                .id("preset-text")
                .accessibility_id("preset-text")
                .role(Role::Label)
                .aria_label(if is_changed {
                    format!("{chosen}, changed")
                } else {
                    chosen.to_owned()
                })
                .flex_none()
                .child(shown)
        };
        if !self.mirror.is_approved(Group::MixLevels) {
            let mark = if is_changed { "*" } else { "" };
            let word = word(format!("{chosen}{mark}").into());
            return Some(any(word.text_color(theme::text_muted())));
        }
        let is_narrow = is_narrow(window);
        let buttons = Preset::ALL.map(Some).into_iter().chain([None]).map(|to| {
            let is_chosen = to == active;
            let (id, name, words) = match to {
                Some(preset) => (preset.id(), preset.name(), preset.words()),
                None => (
                    "custom".into(),
                    "Custom",
                    "Your own mix. Presets leave it as it is",
                ),
            };
            let is_changed = is_chosen && is_changed;
            let tip: SharedString = if is_changed {
                format!("{name} was changed. Press to bring it back").into()
            } else {
                words.into()
            };
            let radio = pressable(format!("preset-{id}"), Role::RadioButton)
                .aria_label(name)
                .aria_toggled(toggled(is_chosen));
            segment(radio, is_chosen)
                .relative()
                .when(is_narrow, |button| button.px(px(6.0)).text_size(SMALL))
                .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone())).into())
                .on_click(cx.listener(move |this, _, _, cx| this.choose_preset(to, cx)))
                .child(if is_chosen {
                    any(word(name.into()))
                } else {
                    any(name)
                })
                // In the space beside the name, so that no button moves.
                .when(is_changed, |button| {
                    button.child(div().absolute().right(px(1.0)).child("*"))
                })
        });
        Some(any(div()
            .id("preset")
            .accessibility_id("preset")
            .role(Role::RadioGroup)
            .aria_label("Preset")
            .flex()
            .flex_none()
            .gap_1()
            // Pressing it would move the window.
            .occlude()
            .children(buttons)))
    }

    fn connect_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let label = if self.mirror.status().can_connect() {
            "Connect"
        } else {
            "Reconnect"
        };
        primary_button("connect", label)
            .on_click(cx.listener(|this, _, window, cx| this.connect(window, cx)))
    }

    fn notices(&self, cx: &mut Context<Self>) -> Option<Div> {
        let failed = match self.mirror.status() {
            Status::Failed(why) => Some(why.clone()),
            _ => None,
        };
        let trouble = self.mirror.trouble();
        let stale = self.mirror.tree().is_some() && !self.mirror.is_connected();
        let notices: Vec<_> = [
            failed,
            stale.then(|| "These are the last known values, not live ones.".into()),
            (trouble.lost > 0).then(|| {
                format!(
                    "Unreadable messages: {}. The state tree may be out of step.",
                    trouble.lost
                )
            }),
            trouble.write.as_ref().map(|why| {
                format!(
                    "A change could not be sent: {why}. The device may have other values than shown."
                )
            }),
            self.mirror.pad_trouble().map(|trouble| match trouble {
                PadTrouble::Kept(slot) => {
                    format!("The Streamer X did not clear the pad: {}.", slot.name())
                }
                PadTrouble::Missing(slot) => {
                    format!("The Streamer X did not make the pad: {}.", slot.name())
                }
                PadTrouble::Different(slot) => format!(
                    "The new pad is not as oxicaster made it: {}. Clear it, or look at it in the \
                     RØDECaster App.",
                    slot.name()
                ),
            }),
            self.mirror.sound_trouble().map(Into::into),
            self.sound_meanwhile(),
            self.mixing_trouble(),
            self.mixing_unsaved(),
            self.presets.trouble().map(Into::into),
            self.refused.clone(),
            self.updates.trouble().map(Into::into),
            (self.closes && self.mirror.transfer().is_some()).then(|| {
                let what = self.restart.map_or("closes", |_| "restarts");
                format!("oxicaster {what} when the transfer is over.")
            }),
            trouble.backup.as_ref().map(|why| {
                format!("Nothing can be changed without a backup, and it could not be saved: {why}")
            }),
            self.mirror.unknown_release().then(|| {
                "The mix levels are read-only, and pads cannot be made or get sounds: oxicaster \
                 does not know this firmware."
                    .into()
            }),
            self.sound_failed
                .as_ref()
                // Without a device there is no sound to try again.
                .filter(|_| self.mirror.is_connected())
                .map(|why| format!("No live displays: {why}. Turn Live on to try again.")),
        ]
        .into_iter()
        .flatten()
        .collect();
        let is_left = self.mirror.is_left_in_transfer_mode();
        (is_left || !notices.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap_1()
                .text_color(theme::warning())
                .children(
                    notices
                        .into_iter()
                        .enumerate()
                        .map(|(i, words)| text!(id = ("notice", i), words)),
                )
                .when(self.mirror.needs_access() && self.can_allow, |notices| {
                    notices.child(
                        div().flex().child(
                            button("allow-access", "Allow access")
                                .text_color(theme::text())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.allow_access(window, cx);
                                })),
                        ),
                    )
                })
                .when(is_left, |notices| {
                    notices.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(text!(
                                "The Streamer X is in transfer mode, so its pads are locked. \
                                 Another program may be using it."
                            ))
                            .when(self.mirror.can_end_transfer_mode(), |notice| {
                                notice.child(
                                    button("end-transfer", "End transfer mode")
                                        .text_color(theme::text())
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.act(cx, Mirror::end_transfer_mode);
                                        })),
                                )
                            }),
                    )
                })
        })
    }

    /// Before the first state tree.
    fn start_page(&self, cx: &mut Context<Self>) -> Div {
        let is_connecting = matches!(self.mirror.status(), Status::Connecting);
        div().flex_1().flex().items_center().justify_center().child(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap_4()
                .max_w(px(440.0))
                .child(
                    // The colors of the sources, not lit yet.
                    div().flex().gap_2().children(
                        [
                            Source::Microphone,
                            Source::Headset,
                            Source::Wireless,
                            Source::Pads,
                            Source::Usb1,
                            Source::Hdmi,
                            Source::Usb2,
                        ]
                        .map(|source| {
                            let alpha = if is_connecting { 1.0 } else { 0.45 };
                            div()
                                .size(px(24.0))
                                .rounded_md()
                                .bg(theme::faint(theme::source(source), alpha))
                        }),
                    ),
                )
                .child(
                    div()
                        .text_size(TITLE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(text!(if is_connecting {
                            "Reading the Streamer X"
                        } else {
                            "Connect your Streamer X"
                        })),
                )
                .when(self.mirror.can_connect(), |page| {
                    page.child(text!("Plug it in over USB, then press Connect."))
                        .child(self.connect_button(cx))
                }),
        )
    }

    fn console(&self, tree: &Node, window: &Window, cx: &mut Context<Self>) -> Div {
        let channels = settings::read(tree);
        let lower = match self.lower {
            Lower::VirtualSources => Some(self.virtual_sources(window, cx)),
            Lower::Monitor => Some(self.monitor(window, cx)),
            Lower::Effects => channels
                .iter()
                .find(|channel| channel.source == self.chosen.source)
                .and_then(|channel| Some((channel, channel.microphone.as_ref()?)))
                .map(|(channel, microphone)| self.effects(channel, microphone, window, cx)),
        };
        scroll("mixer", &self.scrolls.mixer, |area| {
            area.flex()
                .flex_col()
                .gap(Sizes::new(window).gap)
                .child(self.mixer(&channels, window, cx))
                .children(lower)
        })
    }

    /// Puts something over the window, which nothing below it can be pressed through.
    pub(super) fn over(&self, panel: impl IntoElement, window: &Window) -> Div {
        frame::round(div(), window)
            .track_focus(&self.dialog_focus)
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::scrim())
            .child(panel)
    }

    /// A box over the window. A press beside it is like `dismiss`.
    fn dialog(
        &self,
        what: String,
        dismiss: Stateful<Div>,
        go_on: Stateful<Div>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let panel = panel()
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.dismiss(window, cx)))
            .max_w(px(480.0))
            .p_4()
            .gap_4()
            .border_1()
            .border_color(theme::edge())
            .child(text!(what))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .justify_end()
                    .child(dismiss)
                    .child(go_on),
            );
        self.over(panel, window)
    }

    fn question(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let question = self.open_question()?;
        Some(
            self.dialog(
                question.text,
                button("cancel", "Cancel")
                    .on_click(cx.listener(|this, _, window, cx| this.dismiss(window, cx))),
                primary_button("confirm", question.confirm)
                    .on_click(cx.listener(|this, _, window, cx| this.answer(true, window, cx))),
                window,
                cx,
            ),
        )
    }

    /// Closes the open dialog without doing what it asks.
    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.answer(false, window, cx);
    }
}

impl Render for Oxicaster {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_mixer = self.page == Page::Mixer && self.mirror.tree().is_some();
        let page = match (self.mirror.tree(), self.page) {
            (None, _) => self.start_page(cx).into_any_element(),
            (Some(tree), Page::Mixer) => self.console(tree, window, cx).into_any_element(),
            (Some(tree), Page::Pads) => self.pads(tree, window, cx).into_any_element(),
            (Some(_), Page::Device) => self.inspector(cx).into_any_element(),
        };
        let has_dialog = self.asking.is_some() || self.about.is_some();
        let content = div()
            .id("oxicaster")
            .track_focus(&self.focus)
            // Digits belong into the name while one is typed.
            .when(
                is_mixer && !has_dialog && !self.mixing.is_typing(),
                |root| root.key_context("Mixer"),
            )
            .on_action(cx.listener(|_, _: &FocusNext, window, cx| window.focus_next(cx)))
            .on_action(cx.listener(|_, _: &FocusPrevious, window, cx| window.focus_prev(cx)))
            .on_action(cx.listener(|this, _: &ChooseMicrophone, _, cx| {
                this.choose(Source::Microphone, cx);
            }))
            .on_action(cx.listener(|this, _: &ChooseHeadset, _, cx| {
                this.choose(Source::Headset, cx);
            }))
            .on_action(cx.listener(|this, _: &ChooseWireless, _, cx| {
                this.choose(Source::Wireless, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                if this.drag.is_some() || this.mixing.is_held() {
                    this.cancel_drag(cx);
                } else if cx.stop_active_drag(window) {
                    // The program stays where it is.
                } else if this.about.is_some() {
                    this.close_about(window, cx);
                } else if this.asking.is_some() {
                    this.dismiss(window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap(Sizes::new(window).gap)
            .p(Sizes::new(window).edge)
            .bg(theme::background())
            .font_family(FONT)
            // Figures of equal width: values change in place.
            .font_features(FontFeatures(self.figures.clone()))
            .text_color(theme::text())
            .text_size(BODY)
            .line_height(relative(1.4))
            .child(self.header(window, cx))
            .children(self.notices(cx))
            .child(page)
            .child(Self::drag_listener(cx))
            .children(self.question(window, cx))
            .children(self.about_box(window, cx));
        frame::around(content, window)
    }
}
