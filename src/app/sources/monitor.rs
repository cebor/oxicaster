//! The Monitor: its button at the stream mix, and its panel below the mixer.

use gpui::{
    AnyElement, Context, Div, FontWeight, Rgba, Role, Stateful, Task, Window, div, prelude::*, px,
    relative,
};

use super::super::mixer::Sizes;
use super::super::parts::{BODY, SMALL, icon, lit, panel, pressable, said, tab, toggled};
use super::super::{Oxicaster, theme};
use super::{
    Lower, Mixing, Phase, RESTARTING, Strip, UNAVAILABLE, mute, percent, quiet, trouble, two_lines,
    warning,
};
use crate::mix::{self, Card, MONITOR, Missing, Order, Switched};
use crate::settings::Question;
use crate::sound::SILENCE;

/// The sound cards to choose from, as long as they are shown.
pub struct Cards {
    /// `None` until they are known. An error says why they never will be.
    now: Option<Result<Vec<Card>, String>>,
    _taking: Task<()>,
}

impl Mixing {
    /// What keeps the Monitor silent while it is on.
    fn missing(&self) -> Option<Missing> {
        self.told.as_ref()?.missing
    }

    /// What to know about the sound card when it is turned down itself.
    fn card_hint(&self) -> Option<AnyElement> {
        if self.phase(Switched::Monitor) != Phase::On {
            return None;
        }
        let level = self.told.as_ref()?.card_level?;
        let card = &self.monitor.card.as_ref()?.name;
        let place = format!("in the settings of the system: {card}.");
        if level.is_muted {
            return Some(warning(format!("Muted {place}")));
        }
        let how = percent(level.position);
        let words = format!("At {how} {place}");
        match (level.position * 100.0).round() {
            0.0 => Some(warning(words)),
            100.0.. => None,
            _ => Some(quiet(words)),
        }
    }

    /// Its state in a sentence and in a word, and the color of that word.
    fn monitor_words(&self) -> (&'static str, &'static str, Rgba) {
        match self.phase(Switched::Monitor) {
            Phase::Off => ("Monitor off", "Off", theme::text_muted()),
            Phase::Starting => ("Monitor starts", "Starts", theme::text_muted()),
            Phase::Stopping => ("Monitor stops", "Stops", theme::text_muted()),
            Phase::On if self.missing().is_some() => ("Monitor waits", "Waits", theme::warning()),
            Phase::On if self.monitor.level.is_muted => ("Monitor muted", "Muted", theme::alarm()),
            Phase::On => ("Monitor on", "On", theme::text()),
        }
    }

    /// The question before the Monitor is turned on for the first time.
    pub fn monitor_question(&self) -> Option<Question> {
        (self.phase(Switched::Monitor) == Phase::Off).then(|| Question {
            text: "Turn the Monitor on? Speakers near your microphone can cause feedback, \
                   because the stream mix has your voice in it. With headphones there is no \
                   such risk."
                .into(),
            confirm: "Turn on",
        })
    }
}

impl Oxicaster {
    /// The state of the Monitor, which shows its panel.
    pub(in super::super) fn monitor_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let (words, state, ink) = self.mixing.monitor_words();
        let is_chosen = self.lower == Lower::Monitor;
        tab("choose-monitor", words, is_chosen)
            .w_full()
            .h(px(40.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_lg()
            .map(|button| {
                if is_chosen {
                    lit(button, theme::text())
                } else {
                    button
                        .bg(theme::raised())
                        .border_color(theme::edge())
                        .hover(|s| s.bg(theme::raised_hover()))
                        .active(|s| s.bg(theme::raised_pressed()))
                }
            })
            .on_click(cx.listener(|this, _, _, cx| this.show_lower(Lower::Monitor, cx)))
            .child(
                div()
                    .id("choose-monitor-text")
                    .accessibility_id("choose-monitor-text")
                    .role(Role::Label)
                    .aria_label(words)
                    .text_center()
                    .line_height(relative(1.25))
                    .child(
                        div()
                            .text_size(BODY)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Monitor"),
                    )
                    .child(
                        div()
                            .text_size(SMALL)
                            .when(!is_chosen, |s| s.text_color(ink))
                            .child(state),
                    ),
            )
    }

    /// Looks for sound cards as long as they are shown.
    pub(super) fn watch_cards(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        if !is_shown {
            self.mixing.cards = None;
            return;
        }
        let (None, Some(place)) = (&self.mixing.cards, &self.mixing.place) else {
            return;
        };
        let found = mix::watch_cards(place);
        let taking = cx.spawn(async move |this, cx| {
            while let Ok(cards) = found.recv().await {
                let known = this.update(cx, |this, cx| {
                    if let Some(known) = &mut this.mixing.cards {
                        known.now = Some(cards);
                        cx.notify();
                    }
                });
                if known.is_err() {
                    return;
                }
            }
        });
        self.mixing.cards = Some(Cards {
            now: None,
            _taking: taking,
        });
    }

    fn choose_card(&mut self, card: Card, cx: &mut Context<Self>) {
        self.mixing.monitor.card = Some(card.clone());
        self.mixing.wants_card = Some(card);
        self.send_card(cx);
        cx.notify();
    }

    /// Has the service save the chosen sound card. It starts for that if need be, and
    /// ends again when nothing is on.
    pub(super) fn send_card(&mut self, cx: &mut Context<Self>) {
        if self.mixing.joined.is_none() {
            // It hears of the card first.
            self.need_service(cx);
        } else if let Some(card) = self.mixing.wants_card.clone() {
            self.order(Order::Choose(card), cx);
        }
    }

    pub(in super::super) fn monitor(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let sizes = Sizes::new(window);
        panel()
            .flex_none()
            .gap(sizes.gap)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(32.0))
                    .child(said("monitor-title", "Monitor").font_weight(FontWeight::SEMIBOLD))
                    .when(self.mixing.place.is_some(), |row| {
                        row.child(self.mixing_switch(Switched::Monitor, cx))
                    })
                    .child(div().flex_1().min_w_0().child(self.monitor_hint()))
                    .children(self.again_button(Switched::Monitor, cx)),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .h(sizes.lower())
                    .child(self.monitor_level(&sizes, window, cx))
                    .child(self.cards(cx))
                    .child(
                        div()
                            .w(relative(0.32))
                            .flex_none()
                            .px_3()
                            .py_2()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .whitespace_normal()
                            .text_color(theme::text_muted())
                            .child(said(
                                "monitor-what",
                                "You hear what the computer receives: all sources of the stream \
                                 mix together, with your voice.",
                            ))
                            .child(said(
                                "monitor-late",
                                "Your voice comes late here, later than in the headphones at the \
                                 Streamer X.",
                            )),
                    ),
            )
    }

    /// The most important thing to know now.
    fn monitor_hint(&self) -> AnyElement {
        let mixing = &self.mixing;
        if mixing.place.is_none() {
            return quiet(UNAVAILABLE);
        }
        if let Some(why) = &mixing.switch(Switched::Monitor).trouble {
            return trouble(why);
        }
        if mixing.rejoining.is_some() && mixing.phase(Switched::Monitor) == Phase::On {
            return warning(RESTARTING);
        }
        let missing = mixing.missing();
        match (missing, &mixing.monitor.card) {
            _ if mixing.phase(Switched::Monitor) != Phase::On => {}
            (Some(Missing::Card), None) => {
                return warning("Choose the sound card it shall play on.");
            }
            (Some(Missing::Card), Some(card)) => {
                return warning(format!(
                    "Silent until {} is back. It never takes another sound card.",
                    card.name
                ));
            }
            (Some(Missing::StreamerX), _) => {
                return warning("Silent until the Streamer X is back.");
            }
            (None, _) => {}
        }
        if let Some(hint) = mixing.card_hint() {
            return hint;
        }
        if let Some(words) = mixing.login_trouble(Switched::Monitor) {
            return two_lines(words);
        }
        quiet("Plays the stream mix on another sound card as well.")
    }

    fn monitor_level(&self, sizes: &Sizes, window: &Window, cx: &mut Context<Self>) -> Div {
        let mixing = &self.mixing;
        let phase = mixing.phase(Switched::Monitor);
        let strip = Strip {
            key: MONITOR,
            name: "Monitor",
            level: mixing.monitor.level,
            color: theme::text(),
            is_usable: phase == Phase::On,
            // Without the space around it, the line above, and the gap.
            height: sizes.lower() - px(48.0),
            is_big: !sizes.is_low,
        };
        let sound = match phase {
            Phase::Off => Some(SILENCE),
            Phase::On if mixing.missing().is_some() => Some(SILENCE),
            Phase::On => {
                let sound = mixing.sound.as_ref();
                sound.and_then(|sound| sound.levels.get(MONITOR).copied())
            }
            Phase::Starting | Phase::Stopping => None,
        };
        div()
            .w(px(if strip.is_big { 140.0 } else { 112.0 }))
            .flex_none()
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
                    .justify_between()
                    .h(px(26.0))
                    .child(said("volume", "Volume").font_weight(FontWeight::SEMIBOLD))
                    .child(mute(&strip, cx)),
            )
            .child(self.fader_and_level(&strip, sound, window, cx))
    }

    fn cards(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let found = self.mixing.cards.as_ref().and_then(|it| it.now.as_ref());
        let chosen = self.mixing.monitor.card.as_ref();
        let there = match found {
            Some(Ok(cards)) => &cards[..],
            _ => &[],
        };
        let is_there = |card: &&Card| there.iter().any(|it| it.key == card.key);
        // One that is gone stays only while it is the chosen one.
        let gone = chosen.filter(|card| !is_there(card));
        let words = match found {
            Some(Err(why)) => Some(format!("They cannot be found: {why}.")),
            Some(Ok(_)) if there.is_empty() && gone.is_none() => {
                Some("There is none besides the Streamer X.".into())
            }
            _ => None,
        };
        let rows = there
            .iter()
            .map(|card| (card, true))
            // Nothing is said about it before all are known.
            .chain(gone.map(|card| (card, !matches!(found, Some(Ok(_))))));
        div()
            .id("cards")
            .accessibility_id("cards")
            .role(Role::RadioGroup)
            .aria_label("Sound card")
            .flex_1()
            .min_w_0()
            .max_w(px(560.0))
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .rounded_lg()
            .bg(theme::raised())
            .child(
                said("cards-title", "Sound card")
                    .flex_none()
                    .h(px(26.0))
                    .px_2()
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .children(words.map(|words| {
                said("cards-trouble", words)
                    .px_2()
                    .whitespace_normal()
                    .text_color(theme::text_muted())
            }))
            .child(
                div()
                    .id("card-list")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .overflow_y_scroll()
                    .children(rows.map(|(card, is_there)| {
                        let is_chosen = chosen.is_some_and(|chosen| chosen.key == card.key);
                        card_row(card, is_chosen, is_there, cx)
                    })),
            )
    }
}

fn card_row(
    card: &Card,
    is_chosen: bool,
    is_there: bool,
    cx: &mut Context<Oxicaster>,
) -> Stateful<Div> {
    let pressed = card.clone();
    pressable(format!("card-{}", card.key), Role::RadioButton)
        .aria_label(card.name.clone())
        .aria_toggled(toggled(is_chosen))
        .h(px(32.0))
        .px_2()
        .flex()
        .items_center()
        .gap_2()
        .rounded_md()
        .border_1()
        .border_color(if is_chosen {
            theme::text().into()
        } else {
            gpui::transparent_black()
        })
        .when(is_chosen, |s| {
            s.bg(theme::raised_pressed())
                // It has the edge already that shows the keyboard elsewhere.
                .focus_visible(|s| s.border_2().border_color(theme::text()))
        })
        .when(!is_chosen, |s| s.hover(|s| s.bg(theme::raised_hover())))
        .on_click(cx.listener(move |this, _, _, cx| this.choose_card(pressed.clone(), cx)))
        .child(icon(
            "speaker",
            if is_chosen {
                theme::text()
            } else {
                theme::text_muted()
            },
        ))
        .child(
            said(format!("card-{}-text", card.key), card.name.clone())
                .flex_1()
                .min_w_0()
                .truncate(),
        )
        .when(!is_there, |row| {
            row.child(
                said("card-gone", "Not plugged in")
                    .flex_none()
                    .text_size(px(13.0))
                    .text_color(theme::warning()),
            )
        })
}
