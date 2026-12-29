//! Renaming, adding and removing Virtual sources, and choosing their icons.

use gpui::{
    AnyElement, App, Context, Div, FocusHandle, KeyDownEvent, Role, Stateful, Window, div,
    prelude::*, px,
};

use super::super::controls::Asked;
use super::super::parts::{SMALL, any, button, icon, pressable, primary_button, said, toggled};
use super::super::{Cancel, Oxicaster, theme, typed};
use super::programs::{floating, popup};
use super::{Mixing, picture};
use crate::mix::{self, Icon, Order, VirtualSource};
use crate::settings::{Question, Source};

/// The longest name, in letters.
const LONGEST: usize = 24;

/// Those to choose from, and what they are called.
const ICONS: [(Icon, &str); 6] = [
    (Icon::Gamepad, "Game controller"),
    (Icon::Speech, "Speech bubble"),
    (Icon::Note, "Note"),
    (Icon::Globe, "Globe"),
    (Icon::Bell, "Bell"),
    (Icon::Wave, "Sound wave"),
];

/// A Virtual source while the user changes it.
pub struct Editor {
    /// Its key. `None` for one that is not added yet.
    pub key: Option<String>,
    name: String,
    icon: Icon,
    /// Whether the user wants to go on with this name.
    is_tried: bool,
}

/// What of the editor can have the focus.
pub struct Focuses {
    /// All of it.
    pub editor: FocusHandle,
    name: FocusHandle,
    add: FocusHandle,
}

impl Focuses {
    pub fn new(cx: &mut App) -> Self {
        Self {
            editor: cx.focus_handle(),
            name: cx.focus_handle().tab_stop(true),
            add: cx.focus_handle().tab_stop(true),
        }
    }
}

impl Mixing {
    /// The question before a Virtual source with programs is removed.
    pub fn remove_question(&self, key: &str) -> Option<Question> {
        /// More names would not be read.
        const NAMED: usize = 3;
        let state = self.state()?;
        let source = state.sources.iter().find(|source| source.key == key)?;
        let system = state.sources.iter().find(|it| it.key == mix::SYSTEM)?;
        let programs: Vec<_> = state
            .programs
            .iter()
            .filter(|program| program.place.as_deref() == Some(key))
            .map(|program| program.name.as_str())
            .collect();
        let mut names = programs[..programs.len().min(NAMED)].join(", ");
        if programs.len() > NAMED {
            names.push_str(&format!(" and {} more", programs.len() - NAMED));
        }
        let what_happens = if programs.is_empty() {
            String::new()
        } else {
            format!(" Its programs play on through {}: {names}.", system.name)
        };
        Some(Question {
            text: format!("Remove {}?{what_happens}", source.name),
            confirm: "Remove",
        })
    }

    /// The name that was typed, or why it cannot be used.
    fn typed_name(&self) -> Option<Result<String, String>> {
        let editor = self.editor.as_ref()?;
        let sources = &self.state()?.sources;
        Some(mix::check_name(
            sources,
            editor.key.as_deref(),
            &editor.name,
        ))
    }
}

impl Oxicaster {
    /// Adding one more, at the end of the upper line.
    pub(super) fn add_source(&self, count: usize, cx: &mut Context<Self>) -> AnyElement {
        if count >= mix::MOST {
            return any(said("full", "Six at most")
                .flex_none()
                .text_size(px(13.0))
                .text_color(theme::text_muted()));
        }
        any(div()
            .flex_none()
            .child(
                button("add-source", "Add")
                    .track_focus(&self.mixing.focuses.add)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_editor(None, window, cx);
                    })),
            )
            .children(self.editor(None, cx)))
    }

    /// Icon and name of a Virtual source, which open its editor.
    pub(super) fn source_name(
        &self,
        source: &VirtualSource,
        ink: gpui::Rgba,
        cx: &mut Context<Self>,
    ) -> Div {
        let VirtualSource { key, name, .. } = source;
        let pressed = source.clone();
        div()
            .flex_1()
            .min_w_0()
            .child(
                pressable(format!("{key}-name"), Role::Button)
                    .aria_label(format!("Change {name}"))
                    .when_some(self.mixing.names.get(key), |button, focus| {
                        button.track_focus(focus)
                    })
                    .w_full()
                    .h(px(26.0))
                    .px_1()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .rounded_md()
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .hover(|s| s.bg(theme::raised_pressed()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_editor(Some(&pressed), window, cx);
                    }))
                    .child(icon(picture(source.icon), ink))
                    .child(
                        said(format!("{key}-name-text"), name.clone())
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(gpui::FontWeight::SEMIBOLD),
                    ),
            )
            .children(self.editor(Some(source), cx))
    }

    fn open_editor(
        &mut self,
        source: Option<&VirtualSource>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.mixing.menu = None;
        self.mixing.editor = Some(Editor {
            key: source.map(|source| source.key.clone()),
            name: source.map_or_else(String::new, |source| source.name.clone()),
            icon: source.map_or(Icon::Globe, |source| source.icon),
            is_tried: false,
        });
        window.focus(&self.mixing.focuses.name, cx);
        cx.notify();
    }

    /// Closes the editor. A new name is taken if it can be used.
    pub(in super::super) fn close_editor(&mut self, takes_name: bool, cx: &mut Context<Self>) {
        let name = self.mixing.typed_name();
        let Some(editor) = self.mixing.editor.take() else {
            return;
        };
        if takes_name && let (Some(key), Some(Ok(name))) = (editor.key, name) {
            self.order(Order::Rename(key, name), cx);
        }
        cx.notify();
    }

    /// The same, and the keyboard goes back to where it was opened.
    fn leave_editor(&mut self, takes_name: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.mixing.editor else {
            return;
        };
        let origin = match &editor.key {
            Some(key) => self.mixing.names.get(key),
            None => Some(&self.mixing.focuses.add),
        };
        let origin = origin.cloned();
        self.close_editor(takes_name, cx);
        if let Some(origin) = origin {
            window.focus(&origin, cx);
        }
    }

    /// Takes the name, or says why not.
    fn finish_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.mixing.typed_name();
        let Some(editor) = &mut self.mixing.editor else {
            return;
        };
        match name {
            Some(Ok(name)) => {
                if editor.key.is_none() {
                    let icon = editor.icon;
                    self.order(Order::Add { name, icon }, cx);
                }
                self.leave_editor(true, window, cx);
            }
            _ => editor.is_tried = true,
        }
        cx.notify();
    }

    fn type_source_name(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &mut self.mixing.editor else {
            return;
        };
        match event.keystroke.key.as_str() {
            "enter" => self.finish_editor(window, cx),
            "backspace" => {
                editor.name.pop();
            }
            _ => {
                let Some(typed) = typed(event) else { return };
                let room = LONGEST.saturating_sub(editor.name.chars().count());
                editor.name.extend(typed.chars().take(room));
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn choose_icon(&mut self, icon: Icon, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.mixing.editor else {
            return;
        };
        editor.icon = icon;
        if let Some(key) = editor.key.clone() {
            self.order(Order::Draw(key, icon), cx);
        }
        cx.notify();
    }

    /// Removes a Virtual source, or asks first if it has programs.
    fn remove_source(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        self.close_editor(false, cx);
        let has_programs = self.mixing.state().is_some_and(|state| {
            let mut programs = state.programs.iter();
            programs.any(|program| program.place.as_ref() == Some(&key))
        });
        if has_programs {
            self.ask(Asked::Remove(key), window, cx);
        } else {
            window.focus(&self.focus, cx);
            self.order(Order::Remove(key), cx);
        }
    }

    /// The editor of this Virtual source or of a new one, if it is open.
    fn editor(&self, source: Option<&VirtualSource>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editor = self.mixing.editor.as_ref()?;
        if editor.key.as_ref() != source.map(|source| &source.key) {
            return None;
        }
        // Nobody has to be told that a new one has no name yet.
        let is_begun = source.is_some() || editor.is_tried || !editor.name.is_empty();
        let trouble = self
            .mixing
            .typed_name()
            .and_then(Result::err)
            .filter(|_| is_begun);
        let label = source.map_or_else(
            || "A new Virtual source".to_owned(),
            |source| format!("Change {}", source.name),
        );
        let is_system = source.is_some_and(|source| source.key == mix::SYSTEM);
        let list = popup("editor", label, Role::Group, &self.mixing.focuses.editor)
            .gap_2()
            .on_mouse_down_out(
                cx.listener(|this, _, window, cx| this.leave_editor(true, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.leave_editor(false, window, cx);
            }))
            .child(self.source_name_field(&editor.name, cx))
            .children(trouble.map(|why| {
                said("name-trouble", why)
                    .px_1()
                    .whitespace_normal()
                    .text_size(SMALL)
                    .text_color(theme::warning())
            }))
            .when(!is_system, |list| list.child(self.icons(editor.icon, cx)))
            .child(match source {
                None => any(primary_button("add-now", "Add")
                    .on_click(cx.listener(|this, _, window, cx| this.finish_editor(window, cx)))),
                Some(_) if is_system => any(said(
                    "system-stays",
                    "Gets every program without a place of its own. It cannot be removed.",
                )
                .px_1()
                .pb_1()
                .whitespace_normal()
                .text_size(SMALL)
                .text_color(theme::text_muted())),
                Some(source) => {
                    let key = source.key.clone();
                    any(pressable("remove-source", Role::Button)
                        .aria_label(format!("Remove {}", source.name))
                        .h(px(28.0))
                        .px_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .rounded_md()
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .hover(|s| s.bg(theme::raised_pressed()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.remove_source(key.clone(), window, cx);
                        }))
                        .child(icon("x", theme::text_muted()))
                        .child(said("remove-source-text", "Remove")))
                }
            });
        Some(floating(list, None))
    }

    fn source_name_field(&self, name: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let focus = self.mixing.focuses.name.clone();
        div()
            .id("source-name")
            .accessibility_id("source-name")
            .role(Role::TextInput)
            .aria_label("Name")
            .aria_value(name.to_owned())
            .track_focus(&focus)
            .flex()
            .flex_none()
            .items_center()
            // Keeps the end in sight, where the letters are typed.
            .justify_end()
            .overflow_hidden()
            .whitespace_nowrap()
            .h(px(32.0))
            .px_2()
            .rounded_md()
            .border_1()
            .border_color(theme::edge())
            .bg(theme::background())
            .focus(|s| s.border_color(theme::text()))
            .cursor_text()
            .on_click(move |_, window, cx| window.focus(&focus, cx))
            .on_key_down(cx.listener(|this, event, window, cx| {
                this.type_source_name(event, window, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .mr_auto()
                    .child(name.to_owned())
                    .child(div().w(px(1.0)).h(px(18.0)).bg(theme::text()))
                    .when(name.is_empty(), |s| {
                        s.text_color(theme::text_muted())
                            .child(said("source-name-hint", "Name"))
                    }),
            )
    }

    fn icons(&self, chosen: Icon, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("icons")
            .accessibility_id("icons")
            .role(Role::RadioGroup)
            .aria_label("Icon")
            .flex()
            .justify_between()
            .children(ICONS.map(|(it, name)| {
                let is_chosen = it == chosen;
                pressable(format!("icon-{}", picture(it)), Role::RadioButton)
                    .aria_label(name)
                    .aria_toggled(toggled(is_chosen))
                    .size(px(28.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .border_1()
                    .border_color(if is_chosen {
                        theme::source(Source::Usb1).into()
                    } else {
                        gpui::transparent_black()
                    })
                    .hover(|s| s.bg(theme::raised_pressed()))
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_icon(it, cx)))
                    .child(icon(picture(it), theme::text()))
            }))
    }
}
