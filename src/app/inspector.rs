//! The state tree of the device and what changed in it.

use gpui::{
    AnyElement, Context, Div, IntoElement, Role, SharedString, div, prelude::*, px, text,
    uniform_list,
};

use super::parts::{button, heading, icon, panel, scroll, scrollable};
use super::{Oxicaster, Row, theme};
use crate::state::Path;

/// `0-3` for the path `[0, 3]`, `root` for the root.
fn path_id(path: &[usize]) -> String {
    if path.is_empty() {
        return "root".into();
    }
    let indices: Vec<_> = path.iter().map(usize::to_string).collect();
    indices.join("-")
}

fn changed(id: String) -> Div {
    div()
        .text_color(theme::warning())
        .child(text!(id = SharedString::from(id), "changed"))
}

impl Oxicaster {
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
            .border_color(theme::line())
            .bg(theme::background())
            .focus(|s| s.border_color(theme::text()))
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
        .track_scroll(&self.scrolls.tree)
        .size_full();
        let handle = self.scrolls.tree.0.borrow().base_handle.clone();
        panel()
            .flex_1()
            .child(heading("State tree"))
            .child(self.search(cx))
            .when(count == 0, |panel| panel.child(text!("Nothing found.")))
            .child(scrollable(
                div()
                    .id("tree")
                    .accessibility_id("tree")
                    .role(Role::ScrollView)
                    .flex_1()
                    .min_h_0()
                    .child(list),
                &handle,
            ))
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
                            .hover(|s| s.bg(theme::raised_hover()))
                            .active(|s| s.bg(theme::raised_pressed()))
                            .focus_visible(|s| s.bg(theme::raised_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle(toggle.clone());
                                cx.notify();
                            }))
                            .child(
                                icon(
                                    if row.is_open {
                                        "chevron-down"
                                    } else {
                                        "chevron-right"
                                    },
                                    theme::text_muted(),
                                )
                                .size(px(14.0)),
                            ),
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
                    .when(row.path == self.selected, |s| s.bg(theme::raised_pressed()))
                    .hover(|s| s.bg(theme::raised_hover()))
                    .active(|s| s.bg(theme::raised_pressed()))
                    .focus_visible(|s| s.bg(theme::raised_hover()))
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
            .child(scroll("details", &self.scrolls.details, |area| {
                area.children(node.into_iter().flat_map(|node| {
                    node.properties.iter().map(|(name, value)| {
                        let id = |what: &str| SharedString::from(format!("{what}-{name}"));
                        let mark = (self.selected.clone(), name.clone());
                        div()
                            .flex()
                            .gap_3()
                            .py_1()
                            .border_b_1()
                            .border_color(theme::line())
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
                }))
            }))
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
            .child(scroll("latest", &self.scrolls.latest, |area| {
                area.children(rows.map(|recent| {
                    let id = |what: &str| SharedString::from(format!("{what}-{}", recent.id));
                    let property = recent.property.clone();
                    let is_hidden = self.hidden.contains(&property);
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .py_1()
                        .border_b_1()
                        .border_color(theme::line())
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
                }))
            }))
    }

    pub(super) fn inspector(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(self.tree(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .child(self.details())
                    .child(self.latest(cx)),
            )
    }
}
