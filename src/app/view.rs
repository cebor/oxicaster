//! How the app looks. Every text and control is in the accessibility tree.

use gpui::{
    AnyElement, Context, Div, IntoElement, Render, Role, SharedString, Stateful, Window, div,
    prelude::*, px, relative, text, uniform_list,
};

use super::{Cancel, FocusNext, FocusPrevious, Oxicaster, Row, Status, theme};
use crate::overview::{CHANNELS, Reading};
use crate::session::FREEZE_HINT;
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
            .children(self.device.clone().map(|name| text!(name)))
            .child(div().flex_1())
            .when(self.status.can_connect(), |header| {
                header.child(
                    primary_button("connect", "Connect")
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

    fn overview(&self) -> impl IntoElement {
        // At most half of the column, so that the state tree keeps its place.
        panel()
            .max_h(relative(0.5))
            .child(heading("Channels"))
            .child(
                scroll("channels")
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(CHANNELS.iter().map(|channel| {
                        let id =
                            |what: &str| SharedString::from(format!("{}-{what}", channel.name));
                        let mut values = Vec::new();
                        let mut unconfirmed = Vec::new();
                        for item in channel.items {
                            let reading = self.tree.as_ref().map_or(Reading::Unconfirmed, |tree| {
                                item.read(tree, self.options.assume_confirmed)
                            });
                            match reading {
                                Reading::Unconfirmed => unconfirmed.push(item.label),
                                Reading::Unavailable => {
                                    values.push(format!("{} unavailable", item.label))
                                }
                                Reading::Value(value) => {
                                    values.push(format!("{} {value}", item.label))
                                }
                            }
                        }
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                div()
                                    .w(px(96.0))
                                    .flex_none()
                                    .child(text!(id = id("name"), channel.name)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().flex().flex_wrap().gap_x_4().children(
                                        values.into_iter().enumerate().map(|(i, value)| {
                                            text!(id = id(&format!("value-{i}")), value)
                                        }),
                                    ))
                                    .when(!unconfirmed.is_empty(), |row| {
                                        row.child(div().text_color(theme::text_muted()).child(
                                            text!(
                                                id = id("unconfirmed"),
                                                format!(
                                                    "Not confirmed yet: {}",
                                                    unconfirmed.join(", ")
                                                )
                                            ),
                                        ))
                                    }),
                            )
                    })),
            )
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

    fn close_hint(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
                    .on_mouse_down_out(
                        cx.listener(|this, _, window, cx| this.keep_open(window, cx)),
                    )
                    .max_w(px(480.0))
                    .gap_4()
                    .border_1()
                    .border_color(theme::border())
                    .child(text!(FREEZE_HINT))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .justify_end()
                            .child(button("stay", "Keep open").on_click(
                                cx.listener(|this, _, window, cx| this.keep_open(window, cx)),
                            ))
                            .child(button("close", "Close").on_click(|_, window, _| {
                                window.remove_window();
                            })),
                    ),
            )
    }
}

impl Render for Oxicaster {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("oxicaster")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &FocusNext, window, cx| window.focus_next(cx)))
            .on_action(cx.listener(|_, _: &FocusPrevious, window, cx| window.focus_prev(cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                if this.closing {
                    this.keep_open(window, cx);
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
                            .child(self.overview())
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
                            .child(self.details())
                            .child(self.latest(cx)),
                    ),
            )
            .when(self.closing, |root| root.child(self.close_hint(cx)))
    }
}
