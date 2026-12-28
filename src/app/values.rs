//! A value where it can be seen: a point in a picture, and in figures below it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Context, CursorStyle, Div, FocusHandle, FontWeight, MouseButton, MouseDownEvent, Pixels, Rgba,
    Role, SharedString, Size, Stateful, Window, div, prelude::*, px, relative, text,
};

use super::controls::Way;
use super::graph::{self, Live, Mark, Picture};
use super::parts::{BODY, LARGE, SMALL, icon, said};
use super::{Oxicaster, theme};
use crate::curves;
use crate::settings::{Reading, Setting};

/// What a hand takes at a point of a picture.
pub struct Hand<'a> {
    /// In the order of the ways of the point.
    pub values: Vec<&'a Reading>,
    pub label: Option<&'static str>,
    pub cursor: CursorStyle,
}

/// What an effect does to the sound right now, and whether it does anything.
pub struct Doing {
    words: String,
    is_acting: bool,
}

impl Doing {
    pub fn acts(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            is_acting: true,
        }
    }

    pub fn rests(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            is_acting: false,
        }
    }

    /// What a compressor takes away from a sound.
    pub fn taking(threshold: f64, ratio: f64, gain: f64, behind: f64) -> Self {
        let taken = curves::reduction(threshold, ratio, gain, behind);
        if taken < 0.5 {
            Self::rests("Estimate: takes nothing away")
        } else {
            Self::acts(format!("Estimate: takes {taken:.0} dB away"))
        }
    }

    /// Lit while the effect acts.
    fn ink(&self, lit: Rgba) -> Rgba {
        if self.is_acting {
            lit
        } else {
            theme::text_muted()
        }
    }

    /// As a line below a picture.
    pub fn told(self, id: &'static str, lit: Rgba) -> Div {
        let ink = self.ink(lit);
        div()
            .flex()
            .items_center()
            .gap_2()
            .text_color(ink)
            .child(icon("activity", ink).size(px(14.0)))
            .child(said(id, self.words))
    }
}

/// The words in a large picture.
#[derive(Default)]
pub struct Notes {
    /// Which side of the effect it shows.
    pub title: Option<&'static str>,
    /// What the effect does to the sound now.
    pub status: Option<Doing>,
    /// Why there is no sound in it. In the place of the status, which needs one.
    pub missing: Option<&'static str>,
}

impl Notes {
    fn draw(self, color: Rgba) -> impl Iterator<Item = Div> {
        let is_titled = self.title.is_some();
        let words = || {
            div()
                .absolute()
                .top_0()
                .flex()
                .gap_3()
                .whitespace_nowrap()
                .text_size(SMALL)
                .line_height(relative(1.0))
                .text_color(theme::text_muted())
                // A loud sound or a high threshold is behind them.
                .bg(theme::faint(theme::groove(), 0.7))
        };
        let title = self
            .title
            .map(|title| said(format!("title-{title}"), title));
        let status = self.status.map(|doing| {
            let ink = doing.ink(color);
            said("doing", doing.words).text_color(ink)
        });
        let missing = self.missing.map(|missing| said("no-sound", missing));
        let state = status.or(missing);
        // Beside the title: at the right end is the point of the threshold.
        let (beside, apart) = if is_titled {
            (state, None)
        } else {
            (None, state)
        };
        [
            title.map(|title| words().left_0().child(title).children(beside)),
            apart.map(|state| words().right_0().child(state)),
        ]
        .into_iter()
        .flatten()
    }
}

/// The large picture of an effect, with its marks and what can be dragged in it.
/// Without a picture only its place. `measured` gets its size.
pub fn large(
    picture: Option<Picture>,
    color: Rgba,
    live: Option<Live>,
    height: Pixels,
    measured: &Rc<Cell<Size<Pixels>>>,
    notes: Notes,
    points: Vec<Stateful<Div>>,
) -> Div {
    div()
        .relative()
        .h(height)
        .when_some(picture, |place, picture| {
            place
                .child(graph::draw_large(picture, color, live, measured.clone()))
                .child(
                    div().absolute().inset_0().p(graph::PAD).child(
                        div()
                            .relative()
                            .h_full()
                            .mr(picture.gutter())
                            .children(scale(&picture))
                            .children(notes.draw(color))
                            .children(points),
                    ),
                )
        })
}

pub fn numbers(numbers: impl IntoIterator<Item = Stateful<Div>>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .children(numbers)
}

impl Oxicaster {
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

    /// The points of a large picture, for the hands that take them in the same
    /// order. `area` is its place in `pictures`.
    pub(super) fn points<'a>(
        &self,
        picture: Option<Picture>,
        area: usize,
        hands: impl IntoIterator<Item = Hand<'a>>,
        color: Rgba,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let Some(picture) = picture else {
            return Vec::new();
        };
        picture
            .handles(self.pictures[area].get())
            .into_iter()
            .zip(hands)
            .enumerate()
            .map(|(i, (handle, hand))| {
                let settings: Vec<_> = hand.values.iter().map(|value| value.setting).collect();
                let moves = move |this: &Self| {
                    // Before the first drawing, the size was not known.
                    let mut handles = picture.handles(this.pictures[area].get());
                    let ways = handles.swap_remove(i).ways;
                    settings.iter().copied().zip(ways).collect()
                };
                self.handle(hand, handle.at, color, moves, cx)
            })
            .collect()
    }

    /// A point that moves its values as `moves` tells. It is named after the first.
    /// The keyboard has them elsewhere. While one cannot be moved, the point only
    /// shows where they stand.
    fn handle(
        &self,
        hand: Hand,
        (x, y): (f32, f32),
        color: Rgba,
        moves: impl Fn(&Self) -> Vec<(Setting, Way)> + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Hand {
            values,
            label,
            cursor,
        } = hand;
        let is_usable = values.iter().all(|value| self.is_movable(value));
        let is_lit = values
            .iter()
            .any(|value| self.pointed == Some(value.setting));
        let words: Vec<_> = values
            .iter()
            .map(|value| format!("{} {}", value.title, value.text))
            .collect();
        let setting = values[0].setting;
        let id = SharedString::from(format!("{}-point", setting.id()));
        let size = px(28.0);
        let halo = theme::faint(color, 0.35);
        // Of no width, so that the words stand in the middle. Above the point, or
        // below it where there is no room.
        let label = label.map(|label| {
            let beside = size / 2.0 + px(10.0);
            div()
                .absolute()
                .flex()
                .map(|s| {
                    // At the ends of the picture, inside of it.
                    if x < 0.04 {
                        s.left_1()
                    } else if x > 0.96 {
                        s.right_1()
                    } else {
                        s.left(relative(0.5)).w(px(0.0)).justify_center()
                    }
                })
                .map(|s| {
                    if y > 0.72 {
                        s.top(beside)
                    } else {
                        s.bottom(beside)
                    }
                })
                .child(
                    said(format!("{id}-label"), label)
                        .flex_none()
                        .px_1()
                        .rounded(px(3.0))
                        .bg(theme::faint(theme::groove(), 0.7))
                        .whitespace_nowrap()
                        .text_size(SMALL)
                        .line_height(relative(1.2)),
                )
        });
        div()
            .id(id.clone())
            .accessibility_id(id)
            .role(Role::Image)
            .aria_label(words.join(", "))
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
            .when(is_lit, |point| point.bg(halo))
            .child(
                div()
                    .size(px(12.0))
                    .rounded_full()
                    .bg(color)
                    .border_2()
                    .border_color(theme::text()),
            )
            .children(label)
            .when(is_usable, |point| {
                point.cursor(cursor).hover(|s| s.bg(halo)).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.press(&moves(this), event, cx);
                    }),
                )
            })
            .when(is_usable && values.len() == 1, |point| {
                self.explains(point, setting, cx)
            })
    }

    /// Something that belongs to a value: while the pointer is on it, the value is
    /// explained, and its point and its number are lit.
    pub(super) fn explains(
        &self,
        element: Stateful<Div>,
        setting: Setting,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        element.on_hover(cx.listener(move |this, is_there: &bool, _, cx| {
            if *is_there {
                this.pointed = Some(setting);
            } else {
                this.pointed.take_if(|pointed| *pointed == setting);
            }
            cx.notify();
        }))
    }

    /// A value in figures: moved up and down like a fader, or with the arrow keys.
    /// One with a `focus` of its own can be typed too. `is_low` is for where there
    /// is little height.
    pub(super) fn number(
        &self,
        reading: &Reading,
        focus: Option<&FocusHandle>,
        is_low: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let setting = reading.setting;
        let is_usable = self.is_movable(reading);
        let typed = self
            .typing
            .as_ref()
            .filter(|typing| typing.setting == setting)
            .map(|typing| typing.text.clone());
        let has_caret = is_usable && focus.is_some_and(|focus| focus.is_focused(window));
        let is_missing = reading.position.is_none();
        let label = div()
            .text_size(SMALL)
            .line_height(relative(1.2))
            .text_color(theme::text_muted())
            .child(short(reading.label));
        let value = div()
            .flex()
            .items_center()
            .h(px(22.0))
            .child(
                said(
                    format!("{}-text", setting.id()),
                    typed.unwrap_or_else(|| self.words(reading)),
                )
                .text_size(if is_low || is_missing { BODY } else { LARGE })
                .when(!is_missing, |s| s.font_weight(FontWeight::SEMIBOLD))
                .when(!is_usable, |s| s.text_color(theme::text_muted())),
            )
            .when(has_caret, |value| {
                value.child(div().w(px(1.0)).h(px(18.0)).bg(theme::text()))
            });
        let body = self
            .slider(reading, cx)
            .flex_1()
            .min_w(px(72.0))
            .h(number_height(is_low))
            .flex()
            .map(|body| {
                if is_low {
                    body.px_2().items_center().justify_between().gap_1()
                } else {
                    body.px_3().flex_col().justify_center()
                }
            })
            .rounded_md()
            .border_1()
            .border_color(gpui::transparent_black())
            .bg(if self.pointed == Some(setting) {
                theme::raised_hover()
            } else {
                theme::raised()
            })
            .child(label)
            .child(value);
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
                    this.press(&[(setting, Way::Up(px(200.0)))], event, cx);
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
}

pub fn number_height(is_low: bool) -> Pixels {
    px(if is_low { 32.0 } else { 46.0 })
}

/// The label of a number, below a picture that says the rest.
fn short(label: &'static str) -> &'static str {
    match label {
        "Big Bottom tune" | "Aural Exciter tune" => "Tune",
        "Big Bottom drive" => "Drive",
        "Aural Exciter harmonics" => "Harmonics",
        _ => label,
    }
}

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
            mark(left).left_0().bottom_0(),
            mark(right).right_0().bottom_0(),
        ],
    })
}

#[cfg(test)]
pub mod tests {
    use gpui::{Point, point, size};

    use super::*;

    /// How far a hand goes, as a part of the picture: to the right and up.
    const BY: f32 = 0.05;

    /// How far a point goes when a hand takes it that far. `picture` makes the
    /// picture from what the values stand for.
    pub fn movement(
        picture: impl Fn(&dyn Fn(&Reading) -> Option<f64>) -> Option<Picture>,
        handle: usize,
        values: &[&Reading],
    ) -> ((f32, f32), Vec<Way>) {
        let area = size(px(600.0), px(300.0));
        let by: Point<Pixels> = point(area.width * BY, area.height * -BY);
        let amount = |value: &Reading| Some(value.setting.amount(value.position?));
        let mut before = picture(&amount).unwrap().handles(area);
        let before = before.swap_remove(handle);
        assert_eq!(before.ways.len(), values.len());
        let moved: Vec<_> = values
            .iter()
            .zip(&before.ways)
            .map(|(value, way)| {
                let (min, max) = value.setting.range();
                let to = way.moved(value.setting, value.position.unwrap(), by);
                (value.setting, to.clamp(min, max))
            })
            .collect();
        let after = picture(&|value| {
            let moved = moved.iter().find(|(setting, _)| *setting == value.setting);
            moved.map_or(amount(value), |(setting, to)| Some(setting.amount(*to)))
        });
        let after = after.unwrap().handles(area).swap_remove(handle);
        let movement = (after.at.0 - before.at.0, after.at.1 - before.at.1);
        (movement, before.ways)
    }

    /// Checks that a point stays under the hand, in the directions it can go.
    pub fn follows(
        picture: impl Fn(&dyn Fn(&Reading) -> Option<f64>) -> Option<Picture>,
        handle: usize,
        values: &[&Reading],
    ) {
        let ((right, up), ways) = movement(picture, handle, values);
        let goes = |is_there| if is_there { BY } else { 0.0 };
        let is_aside = |way: &Way| matches!(way, Way::Right(_) | Way::Pitch(_));
        let to_the_right = goes(ways.iter().any(is_aside));
        let to_the_top = goes(!ways.iter().all(is_aside));
        let title = &values[0].title;
        assert!((right - to_the_right).abs() < 0.01, "{title}: {right}");
        assert!((up - to_the_top).abs() < 0.01, "{title}: {up}");
    }
}
