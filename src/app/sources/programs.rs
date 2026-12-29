//! The programs in the Virtual sources, and the ways to move them: with the
//! pointer, or with a menu of all places.

use gpui::{
    Anchor, AnyElement, Context, Div, FocusHandle, FontWeight, KeyDownEvent, MouseButton, Pixels,
    Render, Role, Stateful, Window, anchored, canvas, deferred, div, point, prelude::*, px,
    relative,
};

use super::super::mixer::Sizes;
use super::super::parts::{BODY, SMALL, any, icon, pressable, said, scroll, slip};
use super::super::{Cancel, FocusNext, FocusPrevious, Oxicaster, frame, theme};
use super::picture;
use crate::mix::{self, Order, Program, State};
use crate::settings::Source;

/// The places a program can go to.
pub struct Menu {
    /// The key of the program.
    pub program: String,
    /// The row the keyboard is at.
    row: usize,
}

/// A program in the hand.
struct Carried(Program);

impl Render for Carried {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        slip()
            .border_color(theme::text())
            .child(self.0.name.clone())
    }
}

/// The height of a program.
fn chip_height(is_big: bool) -> Pixels {
    px(if is_big { 36.0 } else { 26.0 })
}

/// The room for the programs below the fader, the same in all Virtual sources.
pub struct Shelf {
    is_big: bool,
    /// As many as there is room for, not as many as there are: the faders above do not
    /// move when a program comes or goes.
    rows: usize,
    columns: usize,
}

impl Shelf {
    /// With `count` Virtual sources side by side.
    pub fn new(sizes: &Sizes, count: usize, window: &Window) -> Self {
        let is_big = sizes.lower() >= px(420.0);
        let rows = if sizes.is_low {
            1
        } else if is_big {
            3
        } else {
            2
        };
        let count = count.max(1) as f32;
        // Without the edges of the window and of the panel, and the gaps between them.
        let all = frame::content_size(window).width
            - sizes.edge * 2.0
            - px(24.0)
            - px(8.0) * (count - 1.0);
        let inside = all / count - px(18.0);
        Self {
            is_big,
            rows,
            columns: if inside >= px(200.0) { 2 } else { 1 },
        }
    }

    pub fn height(&self) -> Pixels {
        chip_height(self.is_big) * self.rows as f32 + px(4.0) * (self.rows - 1) as f32
    }
}

/// What opens beside something that was pressed.
pub fn popup(id: &'static str, label: String, role: Role, focus: &FocusHandle) -> Stateful<Div> {
    div()
        .id(id)
        .accessibility_id(id)
        .role(role)
        .aria_label(label)
        .track_focus(focus)
        .occlude()
        .w(px(200.0))
        .p_1()
        .flex()
        .flex_col()
        .rounded_lg()
        .border_1()
        .border_color(theme::edge())
        .bg(theme::raised())
        .text_size(BODY)
        .text_color(theme::text())
        .font_weight(FontWeight::NORMAL)
        .shadow_lg()
}

/// Puts it in front of everything else, and inside the window: below what was pressed, or
/// above it if that is at the bottom and has this height.
pub fn floating(popup: Stateful<Div>, above: Option<Pixels>) -> AnyElement {
    let gap = px(2.0);
    let (anchor, down) = match above {
        None => (Anchor::TopLeft, gap),
        Some(height) => (Anchor::BottomLeft, -(height + gap)),
    };
    any(deferred(
        anchored()
            .snap_to_window_with_margin(px(20.0))
            .anchor(anchor)
            .offset(point(px(0.0), down))
            .child(popup),
    )
    .with_priority(1))
}

impl Oxicaster {
    /// Lets a program be dropped on what stands for this Virtual source.
    pub(super) fn takes_programs(
        &self,
        panel: Stateful<Div>,
        place: String,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        panel
            .drag_over::<Program>(|s, _, _, _| {
                s.border_color(theme::source(Source::Usb1))
                    .bg(theme::raised_hover())
            })
            .on_drop(cx.listener(move |this, program: &Program, _, cx| {
                this.put(&program.key, place.clone(), cx);
            }))
    }

    /// The programs in a Virtual source.
    pub(super) fn programs_in(&self, place: &str, shelf: &Shelf, cx: &mut Context<Self>) -> Div {
        let programs = self.mixing.state().map_or(&[][..], |state| &state.programs);
        let programs: Vec<_> = programs
            .iter()
            .filter(|program| program.place.as_deref() == Some(place))
            .collect();
        let rows = programs.chunks(shelf.columns);
        let fits = rows.len() <= shelf.rows;
        let handle = self.mixing.shelves.get(place).cloned().unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .h(shelf.height())
            .child(scroll(format!("{place}-programs"), &handle, |list| {
                list.flex()
                    .flex_col()
                    .gap_1()
                    // Otherwise the first one could not be scrolled to.
                    .when(fits, |list| list.justify_center())
                    .when(programs.is_empty(), |list| {
                        list.child(empty_place(place, shelf))
                    })
                    .children(rows.map(|row| {
                        div()
                            .flex()
                            .flex_none()
                            .gap_1()
                            .children(row.iter().map(|program| {
                                self.chip(program, shelf.is_big, cx)
                                    .flex_1()
                                    .flex_basis(relative(0.0))
                                    .min_w_0()
                            }))
                    }))
            }))
    }

    /// The programs on another sound card.
    pub(super) fn elsewhere(&self, cx: &mut Context<Self>) -> Option<Div> {
        let programs = &self.mixing.state()?.programs;
        let chips: Vec<_> = programs
            .iter()
            .filter(|program| program.place.is_none())
            .map(|program| self.chip(program, false, cx).max_w(px(90.0)))
            .collect();
        (!chips.is_empty()).then(|| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .min_w_0()
                .child(
                    said("elsewhere", "On another sound card")
                        .flex_none()
                        .text_size(px(13.0))
                        .text_color(theme::text_muted()),
                )
                .child(
                    div()
                        .id("elsewhere-programs")
                        .max_w(px(280.0))
                        .flex()
                        .gap_2()
                        .overflow_x_scroll()
                        .children(chips),
                )
        })
    }

    /// The name of the pointed or focused program, if it is shown cut off.
    pub(super) fn cut_name(&self, state: &State, window: &Window) -> Option<String> {
        let mixing = &self.mixing;
        let is_focused = |program: &&Program| {
            let focus = mixing.chips.get(&program.key);
            focus.is_some_and(|focus| focus.is_focused(window))
        };
        let is_pointed = |program: &&Program| mixing.pointed.as_ref() == Some(&program.key);
        let programs = &state.programs;
        let program = programs
            .iter()
            .find(is_pointed)
            .or_else(|| programs.iter().find(is_focused))?;
        let is_cut = mixing.cut.borrow().contains(&program.key);
        is_cut.then(|| program.name.clone())
    }

    /// A program: bright while it plays, dimmed while it is silent.
    fn chip(&self, program: &Program, is_big: bool, cx: &mut Context<Self>) -> Div {
        let Program {
            key,
            name,
            is_playing,
            ..
        } = program;
        let id = format!("program-{key}");
        let (clicked, right_clicked, hovered) = (key.clone(), key.clone(), key.clone());
        let chip = pressable(id.clone(), Role::Button)
            .aria_label(format!(
                "{name}, {}",
                if *is_playing { "plays" } else { "silent" }
            ))
            .when_some(self.mixing.chips.get(key), |chip, focus| {
                chip.track_focus(focus)
            })
            .w_full()
            .h(chip_height(is_big))
            .px(px(if is_big { 12.0 } else { 6.0 }))
            .flex()
            .items_center()
            .rounded_md()
            .border_1()
            .text_size(if is_big { BODY } else { px(13.0) })
            .map(|chip| {
                if *is_playing {
                    chip.bg(theme::raised_pressed())
                        .border_color(theme::raised_pressed())
                        .font_weight(FontWeight::MEDIUM)
                } else {
                    chip.border_color(theme::line())
                        .text_color(theme::text_muted())
                }
            })
            .hover(|s| s.border_color(theme::edge()))
            .focus_visible(|s| s.border_color(theme::text()))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_menu(clicked.clone(), window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    this.open_menu(right_clicked.clone(), window, cx);
                }),
            )
            .on_hover(cx.listener(move |this, is_there: &bool, _, cx| {
                let pointed = &mut this.mixing.pointed;
                if *is_there {
                    *pointed = Some(hovered.clone());
                } else {
                    pointed.take_if(|key| *key == hovered);
                }
                cx.notify();
            }))
            .on_drag(program.clone(), |program, _, _, cx| {
                let program = program.clone();
                cx.new(|_| Carried(program))
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .text_center()
                    .child(said(format!("{id}-text"), name.clone()).truncate())
                    .child(self.measure(program)),
            );
        div()
            .flex_none()
            .child(chip)
            .children(self.places(program, chip_height(is_big), cx))
    }

    /// Finds out whether the name fits.
    fn measure(&self, program: &Program) -> impl IntoElement + use<> {
        let cut = self.mixing.cut.clone();
        let Program { key, name, .. } = program.clone();
        canvas(
            move |bounds, window, _| {
                let style = window.text_style();
                let size = style.font_size.to_pixels(window.rem_size());
                let runs = [style.to_run(name.len())];
                let line = window
                    .text_system()
                    .shape_line(name.into(), size, &runs, None);
                let mut cut = cut.borrow_mut();
                if line.width() > bounds.size.width + px(0.5) {
                    cut.insert(key);
                } else {
                    cut.remove(&key);
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
        .top_0()
        .left_0()
    }

    fn open_menu(&mut self, program: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.mixing.state() else {
            return;
        };
        let place = state
            .programs
            .iter()
            .find(|found| found.key == program)
            .and_then(|found| found.place.as_ref());
        let row = state
            .sources
            .iter()
            .position(|source| Some(&source.key) == place)
            .unwrap_or(0);
        self.close_editor(true, cx);
        self.mixing.menu = Some(Menu { program, row });
        window.focus(&self.mixing.menu_focus, cx);
        cx.notify();
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.mixing.menu.take() {
            if let Some(chip) = self.mixing.chips.get(&menu.program) {
                window.focus(chip, cx);
            }
            cx.notify();
        }
    }

    /// Moves a program to a Virtual source.
    fn put(&mut self, key: &str, place: String, cx: &mut Context<Self>) {
        if let Some(state) = self.mixing.state_mut()
            && let Some(program) = state.programs.iter_mut().find(|found| found.key == key)
            && program.place.as_ref() != Some(&place)
        {
            // The service says the same in a moment.
            program.place = Some(place.clone());
            let program = key.into();
            self.order(Order::Assign { program, place }, cx);
            cx.notify();
        }
    }

    /// The menu of this program, which is as high as `height`, if it is open.
    fn places(
        &self,
        program: &Program,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.mixing.menu.as_ref()?;
        if menu.program != program.key {
            return None;
        }
        let sources = &self.mixing.state()?.sources;
        let count = sources.len();
        let rows = sources.iter().enumerate().map(|(i, source)| {
            let is_now = program.place.as_ref() == Some(&source.key);
            let id = format!("place-{}", source.key);
            div()
                .id(gpui::SharedString::from(id.clone()))
                .accessibility_id(id)
                .role(Role::MenuItem)
                .aria_label(source.name.clone())
                .aria_selected(is_now)
                .h(px(28.0))
                .px_2()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .rounded_md()
                .cursor_pointer()
                .when(menu.row == i, |s| s.bg(theme::raised_pressed()))
                .hover(|s| s.bg(theme::raised_pressed()))
                .on_click(cx.listener(move |this, _, window, cx| this.take_row(i, window, cx)))
                .child(icon(picture(source.icon), theme::source(Source::Usb1)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(source.name.clone()),
                )
                .when(is_now, |s| s.child(icon("check", theme::text())))
        });
        let label = format!("Place of {}", program.name);
        let list = popup("menu", label, Role::Menu, &self.mixing.menu_focus)
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close_menu(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_menu(window, cx)))
            // The keyboard does not leave it open behind.
            .on_action(cx.listener(|this, _: &FocusNext, window, cx| this.close_menu(window, cx)))
            .on_action(
                cx.listener(|this, _: &FocusPrevious, window, cx| this.close_menu(window, cx)),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let Some(menu) = &mut this.mixing.menu else {
                    return;
                };
                match event.keystroke.key.as_str() {
                    "up" => menu.row = (menu.row + count - 1) % count,
                    "down" => menu.row = (menu.row + 1) % count,
                    "enter" | "space" => {
                        let row = menu.row;
                        this.take_row(row, window, cx);
                    }
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .children(rows);
        // Those on another sound card stand in the line above the Virtual sources.
        let above = program.place.is_some().then_some(height);
        Some(floating(list, above))
    }

    /// Takes a row of the open menu.
    fn take_row(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let program = self.mixing.menu.as_ref().map(|menu| menu.program.clone());
        let place = self
            .mixing
            .state()
            .and_then(|state| Some(state.sources.get(row)?.key.clone()));
        self.close_menu(window, cx);
        if let (Some(program), Some(place)) = (program, place) {
            self.put(&program, place, cx);
        }
    }
}

/// Where a program could be.
fn empty_place(place: &str, shelf: &Shelf) -> Div {
    let words = if place == mix::SYSTEM {
        "All other programs"
    } else {
        "No program yet"
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(chip_height(shelf.is_big))
        .px_1()
        .rounded_md()
        .border_1()
        .border_dashed()
        .border_color(theme::edge())
        .child(
            said(format!("{place}-empty"), words)
                .min_w_0()
                .truncate()
                .text_size(SMALL)
                .text_color(theme::text_muted()),
        )
}
