//! How the app looks. Every text and control is in the accessibility tree.

use gpui::{
    AnyElement, Context, DispatchPhase, Div, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render, Role, SharedString, Stateful, Toggled,
    Window, accesskit, canvas, div, prelude::*, px, relative, text, uniform_list,
};

use super::controls::{Asked, TRACK};
use super::{Cancel, FocusNext, FocusPrevious, Oxicaster, Row, Status, theme};
use crate::session::FREEZE_HINT;
use crate::settings::{self, Control, EffectsReading, Group, Reading};
use crate::state::Path;

/// `0-3` for the path `[0, 3]`, `root` for the root.
fn path_id(path: &[usize]) -> String {
    if path.is_empty() {
        return "root".into();
    }
    let indices: Vec<_> = path.iter().map(usize::to_string).collect();
    indices.join("-")
}

fn button(id: impl Into<SharedString>, label: &'static str) -> Stateful<Div> {
    plain_button(id.into(), label)
        .bg(theme::surface())
        .hover(|s| s.bg(theme::surface_hover()))
        .active(|s| s.bg(theme::surface_pressed()))
}

fn primary_button(id: &'static str, label: &'static str) -> Stateful<Div> {
    plain_button(id.into(), label)
        .bg(theme::accent())
        .text_color(theme::on_accent())
        .hover(|s| s.bg(theme::accent_hover()))
        .active(|s| s.bg(theme::accent_pressed()))
}

fn plain_button(id: SharedString, label: &'static str) -> Stateful<Div> {
    div()
        .id(id.clone())
        .accessibility_id(id)
        .role(Role::Button)
        .aria_label(label)
        .focusable()
        .tab_stop(true)
        .px_3()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(theme::border())
        .focus_visible(|s| s.border_color(theme::text()))
        .cursor_pointer()
        .child(text!(label))
}

fn heading(label: &'static str) -> Div {
    div()
        .text_color(theme::text_muted())
        .child(text!(id = SharedString::from(label), label))
}

fn panel() -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .min_h_0()
        .rounded_md()
        .bg(theme::surface())
}

fn scroll(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .accessibility_id(id)
        .role(Role::ScrollView)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
}

/// The frame of a control for a setting.
fn control(id: SharedString, role: Role, title: String) -> Stateful<Div> {
    div()
        .id(id.clone())
        .accessibility_id(id)
        .role(role)
        .aria_label(title)
        .focusable()
        .tab_stop(true)
        .flex_none()
        .whitespace_nowrap()
        .rounded_md()
        .border_1()
        .border_color(theme::border())
        .focus_visible(|s| s.border_color(theme::text()))
}

fn changed(id: String) -> Div {
    div()
        .text_color(theme::warning())
        .child(text!(id = SharedString::from(id), "changed"))
}

impl Oxicaster {
    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let status = match &self.status {
            Status::Disconnected => "Disconnected",
            Status::Connecting => "Connecting",
            Status::Connected => "Connected",
            Status::Failed(_) => "Not connected",
        };
        div()
            .flex()
            .items_center()
            .gap_4()
            .child(div().text_xl().child(text!("oxicaster")))
            .child(text!(status))
            .when(matches!(self.status, Status::Connected), |header| {
                let can_change = Group::ALL.into_iter().any(|group| self.can_change(group));
                header.child(
                    div()
                        .text_color(theme::text_muted())
                        .child(text!(if can_change {
                            "Changes go to the device at once"
                        } else {
                            "Read-only"
                        })),
                )
            })
            .children(self.device.clone().map(|name| text!(name)))
            .child(div().flex_1())
            .when(self.can_connect(), |header| {
                let label = if self.status.can_connect() {
                    "Connect"
                } else {
                    "Reconnect"
                };
                header.child(
                    primary_button("connect", label)
                        .on_click(cx.listener(|this, _, window, cx| this.connect(window, cx))),
                )
            })
    }

    fn notices(&self) -> impl IntoElement {
        let failed = match &self.status {
            Status::Failed(why) => Some(why.clone()),
            _ => None,
        };
        let stale = self.tree.is_some() && !matches!(self.status, Status::Connected);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .text_color(theme::warning())
            .children(failed.map(|why| text!(why)))
            .when(stale, |notices| {
                notices.child(text!("These are the last known values, not live ones."))
            })
            .when(self.lost > 0, |notices| {
                notices.child(text!(format!(
                    "Unreadable messages: {}. The state tree may be out of step.",
                    self.lost
                )))
            })
            .children(self.write_failed.as_ref().map(|why| {
                text!(format!(
                    "A change could not be sent: {why}. The device may have other values than shown."
                ))
            }))
            .children(self.backup_failed.as_ref().map(|why| {
                text!(format!(
                    "Nothing can be changed without a backup, and it could not be saved: {why}"
                ))
            }))
            .when(self.access.unknown_release, |notices| {
                notices.child(text!(
                    "The mix levels are read-only: oxicaster does not know this firmware."
                ))
            })
            .when(self.options.assume_confirmed, |notices| {
                notices.child(text!("The channel overview shows unconfirmed values."))
            })
            .when(self.status.can_connect(), |notices| {
                notices.child(
                    div()
                        .text_color(theme::text_muted())
                        .child(text!(FREEZE_HINT)),
                )
            })
    }

    /// The channels, and the effects of those that have some.
    fn overview(&self, cx: &mut Context<Self>) -> (Div, Option<Div>) {
        let row = |name: &'static str| {
            div().flex().gap_3().child(
                div()
                    .w(px(96.0))
                    .flex_none()
                    .child(text!(id = SharedString::from(format!("{name}-name")), name)),
            )
        };
        let mut channels = Vec::new();
        let mut effects = Vec::new();
        match &self.tree {
            None => channels.extend(settings::channel_names().map(row)),
            Some(tree) => {
                for channel in settings::read(tree, self.options.assume_confirmed) {
                    channels.push(
                        row(channel.name)
                            .child(self.values(&channel.values, cx).flex_1().min_w_0()),
                    );
                    effects.extend(
                        channel
                            .effects
                            .map(|reading| self.effects(channel.name, &reading, cx)),
                    );
                }
            }
        }
        // Limited, so that the panels below keep their place.
        let panel = |title, id, rows: Vec<Div>| {
            panel()
                .max_h(relative(0.5))
                .child(heading(title))
                .child(scroll(id).flex().flex_col().gap_2().children(rows))
        };
        let has_effects = !effects.is_empty();
        (
            panel("Channels", "channels", channels),
            has_effects.then(|| panel("Effects", "effects", effects)),
        )
    }

    fn effects(
        &self,
        channel: &'static str,
        reading: &EffectsReading,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = |what: &str| SharedString::from(format!("{channel}-{what}"));
        let muted = || div().text_color(theme::text_muted());
        let title = muted().child(text!(id = id("effects"), channel));
        let reset = match reading {
            EffectsReading::Lines {
                reset: Some(reset), ..
            } if self.can_change(Group::Effects) => Some(*reset),
            _ => None,
        };
        let section = div().flex().flex_col().gap_1().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(title)
                .children(reset.map(|reset| {
                    let label = if self.resetting.is_some() {
                        "Resetting"
                    } else {
                        "Reset effects"
                    };
                    button(reset.id(), label).on_click(cx.listener(move |this, _, window, cx| {
                        this.ask(Asked::Reset(reset), window, cx);
                    }))
                })),
        );
        match reading {
            EffectsReading::Unconfirmed => {
                section.child(muted().child(text!(id = id("unconfirmed"), "Not confirmed yet")))
            }
            EffectsReading::Lines {
                lines, is_advanced, ..
            } => section
                .when(!is_advanced && self.can_change(Group::Effects), |section| {
                    section.child(muted().child(text!(
                        id = id("locked"),
                        "Advanced is off: Depth, Sparkle and Punch set the effects below."
                    )))
                })
                .children(lines.iter().map(|line| self.values(line, cx))),
        }
    }

    /// Settings side by side, wrapping where the line ends. Those that can be
    /// changed are controls, the others text.
    fn values(&self, readings: &[Reading], cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_4()
            .gap_y_1()
            .children(readings.iter().map(|reading| {
                let can_change = reading.setting.group().is_some_and(|g| self.can_change(g));
                match reading.control.filter(|_| can_change) {
                    Some(Control::Switch(on)) => Self::switch(reading, on, cx).into_any_element(),
                    Some(Control::Slider { position, min, max }) => self
                        .slider(reading, position, min, max, cx)
                        .into_any_element(),
                    None => text!(
                        id = SharedString::from(reading.setting.id()),
                        reading.text.clone()
                    )
                    .into_any_element(),
                }
            }))
    }

    fn switch(reading: &Reading, on: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let setting = reading.setting;
        let id = SharedString::from(setting.id());
        control(id.clone(), Role::Switch, reading.title.clone())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .px_2()
            .cursor_pointer()
            .bg(if on {
                theme::selected()
            } else {
                theme::background()
            })
            .hover(|s| s.bg(theme::surface_hover()))
            .active(|s| s.bg(theme::surface_pressed()))
            .on_click(cx.listener(move |this, _, window, cx| this.flip(setting, window, cx)))
            .child(text!(
                id = SharedString::from(format!("{id}-text")),
                reading.text.clone()
            ))
    }

    /// Moves with the pointer from where it is; a click on it changes nothing.
    fn slider(
        &self,
        reading: &Reading,
        position: f64,
        min: f64,
        max: f64,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let setting = reading.setting;
        let id = SharedString::from(setting.id());
        let (position, shown) = match self.held_at(setting) {
            Some(held) => (held, setting.show(held)),
            None => (position, reading.text.clone()),
        };
        let part = ((position - min) / (max - min)) as f32;
        let nudge = |up| {
            let this = cx.weak_entity();
            move |_: Option<&accesskit::ActionData>, _: &mut Window, cx: &mut gpui::App| {
                // The app may be closing.
                let _ = this.update(cx, |this, cx| this.nudge(setting, up, cx));
            }
        };
        let (raise, lower) = (nudge(true), nudge(false));
        control(id.clone(), Role::Slider, reading.title.clone())
            .aria_numeric_value(position)
            .aria_min_numeric_value(min)
            .aria_max_numeric_value(max)
            .aria_numeric_value_step((setting.step(min, true) - min).abs())
            .on_a11y_action(accesskit::Action::Increment, raise)
            .on_a11y_action(accesskit::Action::Decrement, lower)
            .px_1()
            .cursor_ew_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, _| {
                    this.grab(setting, event.position.x);
                }),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let up = match event.keystroke.key.as_str() {
                    "right" | "up" => true,
                    "left" | "down" => false,
                    _ => return,
                };
                if !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    this.nudge(setting, up, cx);
                }
            }))
            .child(text!(id = SharedString::from(format!("{id}-text")), shown))
            .child(
                div()
                    .w(TRACK)
                    .h(px(6.0))
                    .mb_1()
                    .rounded_full()
                    .bg(theme::border())
                    .child(
                        div()
                            .w(relative(part))
                            .h_full()
                            .rounded_full()
                            .bg(theme::accent()),
                    ),
            )
    }

    /// Follows the pointer wherever it goes while it holds a slider.
    fn drag_listener(cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                let moving = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        moving.update(cx, |this, cx| {
                            if event.pressed_button == Some(MouseButton::Left) {
                                this.drag_to(event.position.x, cx);
                            } else {
                                this.let_go(cx);
                            }
                        });
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        this.update(cx, |this, cx| {
                            this.drag_to(event.position.x, cx);
                            this.let_go(cx);
                        });
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    fn search(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.search.is_empty();
        let shown = if empty {
            "Search nodes and properties".to_owned()
        } else {
            self.search.clone()
        };
        let focus = self.search_focus.clone();
        div()
            .id("search")
            .accessibility_id("search")
            .role(Role::TextInput)
            .aria_label("Search nodes and properties")
            .aria_value(self.search.clone())
            .track_focus(&self.search_focus)
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(theme::border())
            .bg(theme::background())
            .focus(|s| s.border_color(theme::accent()))
            .cursor_text()
            .when(empty, |s| s.text_color(theme::text_muted()))
            .on_click(move |_, window, cx| window.focus(&focus, cx))
            .on_key_down(cx.listener(|this, event, _, cx| this.type_search(event, cx)))
            .child(shown)
    }

    fn tree(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows();
        let count = rows.len();
        let list = uniform_list(
            "nodes",
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                rows[range]
                    .iter()
                    .map(|row| this.row(row, cx).into_any_element())
                    .collect::<Vec<AnyElement>>()
            }),
        )
        .size_full();
        panel()
            .flex_1()
            .child(heading("State tree"))
            .child(self.search(cx))
            .when(self.tree.is_none(), |panel| {
                panel.child(text!("Connect to read the state tree."))
            })
            .when(self.tree.is_some() && count == 0, |panel| {
                panel.child(text!("Nothing found."))
            })
            .child(
                div()
                    .id("tree")
                    .accessibility_id("tree")
                    .role(Role::ScrollView)
                    .flex_1()
                    .min_h_0()
                    .child(list),
            )
    }

    fn row(&self, row: &Row, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = path_id(&row.path);
        let select = row.path.clone();
        let toggle = row.path.clone();
        let toggle_id = SharedString::from(format!("toggle-{id}"));
        let node_id = SharedString::from(format!("node-{id}"));
        div()
            .flex()
            .items_center()
            .w_full()
            .h(px(28.0))
            .pl(px(16.0 * row.path.len() as f32))
            .child(div().w(px(28.0)).flex_none().when(
                row.has_children && self.search.is_empty(),
                |slot| {
                    slot.child(
                        div()
                            .id(toggle_id.clone())
                            .accessibility_id(toggle_id)
                            .role(Role::Button)
                            .aria_label(if row.is_open { "Collapse" } else { "Expand" })
                            .aria_expanded(row.is_open)
                            .focusable()
                            .tab_stop(true)
                            .size(px(24.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_sm()
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::surface_hover()))
                            .active(|s| s.bg(theme::surface_pressed()))
                            .focus_visible(|s| s.bg(theme::surface_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle(toggle.clone());
                                cx.notify();
                            }))
                            .child(if row.is_open { "-" } else { "+" }),
                    )
                },
            ))
            .child(
                div()
                    .id(node_id.clone())
                    .accessibility_id(node_id)
                    .role(Role::Button)
                    .aria_label(row.label.clone())
                    .focusable()
                    .tab_stop(true)
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .rounded_sm()
                    .cursor_pointer()
                    .whitespace_nowrap()
                    .when(row.path == self.selected, |s| s.bg(theme::selected()))
                    .hover(|s| s.bg(theme::surface_hover()))
                    .active(|s| s.bg(theme::surface_pressed()))
                    .focus_visible(|s| s.bg(theme::surface_hover()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected.clone_from(&select);
                        cx.notify();
                    }))
                    .child(text!(
                        id = SharedString::from(format!("label-{id}")),
                        row.label.clone()
                    )),
            )
            .when(row.is_marked, |r| {
                r.child(changed(format!("node-changed-{id}")))
            })
    }

    fn toggle(&mut self, path: Path) {
        if !self.expanded.remove(&path) {
            self.expanded.insert(path);
        }
    }

    fn details(&self) -> impl IntoElement {
        let node = self.tree.as_ref().and_then(|tree| tree.at(&self.selected));
        panel()
            .flex_1()
            .child(heading("Details"))
            .children(node.map(|node| {
                div()
                    .text_lg()
                    .child(text!(super::label(node, &self.selected)))
            }))
            .child(
                scroll("details").children(node.into_iter().flat_map(|node| {
                    node.properties.iter().map(|(name, value)| {
                        let id = |what: &str| SharedString::from(format!("{what}-{name}"));
                        let mark = (self.selected.clone(), name.clone());
                        div()
                            .flex()
                            .gap_3()
                            .py_1()
                            .border_b_1()
                            .border_color(theme::border())
                            .child(
                                div()
                                    .w(px(240.0))
                                    .flex_none()
                                    .child(text!(id = id("name"), name.clone())),
                            )
                            .child(
                                div()
                                    .w(px(64.0))
                                    .flex_none()
                                    .text_color(theme::text_muted())
                                    .child(text!(id = id("type"), value.kind())),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(text!(id = id("value"), value.to_string())),
                            )
                            .when(self.marked.contains_key(&mark), |row| {
                                row.child(changed(format!("property-changed-{name}")))
                            })
                    })
                })),
            )
    }

    fn latest(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let hidden = if self.show_hidden {
            "Hide meters and hidden"
        } else {
            "Show meters and hidden"
        };
        let rows = self
            .latest
            .iter()
            .filter(|change| self.show_hidden || !self.is_hidden(change));
        panel()
            .flex_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(heading("Latest changes"))
                    .child(
                        button("hidden", hidden).on_click(cx.listener(|this, _, _, cx| {
                            this.show_hidden = !this.show_hidden;
                            cx.notify();
                        })),
                    ),
            )
            .child(scroll("latest").children(rows.map(|recent| {
                let id = |what: &str| SharedString::from(format!("{what}-{}", recent.id));
                let property = recent.property.clone();
                let is_hidden = self.hidden.contains(&property);
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .py_1()
                    .border_b_1()
                    .border_color(theme::border())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_wrap()
                            .gap_x_3()
                            .child(
                                div()
                                    .text_color(theme::text_muted())
                                    .child(text!(id = id("node"), recent.node.clone())),
                            )
                            .child(text!(id = id("property"), recent.property.clone()))
                            .child(text!(
                                id = id("values"),
                                format!("{} to {}", recent.old, recent.new)
                            )),
                    )
                    .when(!recent.is_meter, |row| {
                        let label = if is_hidden { "Unhide" } else { "Hide" };
                        row.child(button(id("hide"), label).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if !this.hidden.remove(&property) {
                                    this.hidden.insert(property.clone());
                                }
                                cx.notify();
                            },
                        )))
                    })
            })))
    }

    /// A box over the window. A press beside it is like `dismiss`.
    fn dialog(
        &self,
        what: String,
        dismiss: Stateful<Div>,
        go_on: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .track_focus(&self.hint_focus)
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::scrim())
            .child(
                panel()
                    .on_mouse_down_out(cx.listener(|this, _, window, cx| this.dismiss(window, cx)))
                    .max_w(px(480.0))
                    .gap_4()
                    .border_1()
                    .border_color(theme::border())
                    .child(text!(what))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .justify_end()
                            .child(dismiss)
                            .child(go_on),
                    ),
            )
    }

    fn close_hint(&self, cx: &mut Context<Self>) -> Div {
        self.dialog(
            FREEZE_HINT.to_owned(),
            button("stay", "Keep open")
                .on_click(cx.listener(|this, _, window, cx| this.dismiss(window, cx))),
            button("close", "Close").on_click(|_, window, _| window.remove_window()),
            cx,
        )
    }

    fn question(&self, cx: &mut Context<Self>) -> Option<Div> {
        let question = self.open_question()?;
        Some(
            self.dialog(
                question.text,
                button("cancel", "Cancel")
                    .on_click(cx.listener(|this, _, window, cx| this.dismiss(window, cx))),
                button("confirm", question.confirm)
                    .on_click(cx.listener(|this, _, window, cx| this.answer(true, window, cx))),
                cx,
            ),
        )
    }

    /// Closes the open dialog without doing what it asks.
    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing {
            self.keep_open(window, cx);
        } else {
            self.answer(false, window, cx);
        }
    }
}

impl Render for Oxicaster {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (channels, effects) = self.overview(cx);
        div()
            .id("oxicaster")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &FocusNext, window, cx| window.focus_next(cx)))
            .on_action(cx.listener(|_, _: &FocusPrevious, window, cx| window.focus_prev(cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                if this.drag.is_some() {
                    this.cancel_drag(cx);
                } else if this.closing || this.asking.is_some() {
                    this.dismiss(window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(theme::background())
            .text_color(theme::text())
            .text_size(px(14.0))
            .child(self.header(cx))
            .child(self.notices())
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .gap_3()
                            .child(channels)
                            .child(self.tree(cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .gap_3()
                            .children(effects)
                            .child(self.details())
                            .child(self.latest(cx)),
                    ),
            )
            .child(Self::drag_listener(cx))
            .children(self.question(cx))
            .when(self.closing, |root| root.child(self.close_hint(cx)))
    }
}
