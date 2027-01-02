//! What oxicaster is, and the licenses of what it contains.

use std::time::Instant;

use gpui::{
    AnyElement, BoxShadow, Context, Div, FontWeight, IntoElement, KeyDownEvent, Pixels, Role,
    SharedString, Stateful, UniformListScrollHandle, Window, div, linear_color_stop,
    linear_gradient, point, prelude::*, px, relative, text, uniform_list,
};

use super::parts::{SMALL, TITLE, button, heading, panel, primary_button, scrollable};
use super::{Oxicaster, motion, theme};
use crate::settings::Source;

/// The height of a line of the licenses.
const LINE: Pixels = px(17.0);

/// The size of the logo.
const LOGO: f32 = 80.0;

/// The About box while it is open.
pub struct About {
    since: Instant,
    /// The lines of `LICENSES.txt`. Empty where it is not installed.
    licenses: Vec<SharedString>,
    shows_licenses: bool,
    scroll: UniformListScrollHandle,
}

/// The licenses that the package has installed beside the program. A build from source has
/// none, and a distribution may leave them out.
fn licenses() -> Vec<SharedString> {
    let text = std::env::current_exe().ok().and_then(|program| {
        let installed = program.parent()?.parent()?;
        std::fs::read(installed.join("share/doc/oxicaster/LICENSES.txt")).ok()
    });
    String::from_utf8_lossy(&text.unwrap_or_default())
        .lines()
        .map(|line| SharedString::from(line.to_owned()))
        .collect()
}

/// A length in the icon, which is 442 units wide there.
fn units(length: f32) -> Pixels {
    px(length * LOGO / 442.0)
}

/// An area of the icon, by its coordinates in `packaging/io.github.cebor.oxicaster.svg`.
fn part(x: f32, y: f32, width: f32, height: f32) -> Div {
    div()
        .absolute()
        .left(units(x - 35.0))
        .top(units(y - 35.0))
        .w(units(width))
        .h(units(height))
}

/// The icon of the app. Its fader is at the lower end and its voice silent at 0, and both
/// are as in the icon at 1.
fn logo(risen: f32) -> Div {
    let color = theme::source(Source::Microphone);
    let [top, bottom] = theme::icon_body();
    let voice = [
        (82.0, 206.0, 100.0),
        (157.0, 128.0, 242.0),
        (307.0, 150.0, 246.0),
        (382.0, 214.0, 108.0),
    ];
    let cap = 342.0 - 171.0 * risen;
    let center = cap + 43.0;
    div()
        .relative()
        .flex_none()
        .size(px(LOGO))
        .child(
            part(35.0, 35.0, 442.0, 442.0)
                .rounded(units(104.0))
                .border_1()
                .border_color(theme::edge())
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(top, 0.0),
                    linear_color_stop(bottom, 1.0),
                )),
        )
        .children(voice.map(|(x, y, height)| {
            let drawn = 48.0 + (height - 48.0) * risen;
            part(x, y + (height - drawn) / 2.0, 48.0, drawn)
                .rounded_full()
                .bg(color)
        }))
        .child(
            part(232.0, 84.0, 48.0, 344.0)
                .rounded_full()
                .bg(theme::groove()),
        )
        .child(
            part(232.0, center, 48.0, 428.0 - center)
                .rounded_full()
                .bg(color),
        )
        .child(
            part(180.0, cap, 152.0, 86.0)
                .rounded(units(21.0))
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(theme::text(), 0.0),
                    linear_color_stop(theme::text_muted(), 1.0),
                ))
                .shadow(vec![BoxShadow {
                    color: gpui::black().opacity(0.6),
                    offset: point(px(0.0), px(2.0)),
                    blur_radius: px(4.0),
                    spread_radius: px(0.0),
                    inset: false,
                }]),
        )
        .child(part(180.0, cap + 37.0, 152.0, 12.0).bg(theme::on_light()))
}

impl Oxicaster {
    pub(super) fn open_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.drag.is_some() || self.mixing.is_held() || self.asking.is_some() {
            return;
        }
        self.finish_typing(cx);
        self.about = Some(About {
            since: Instant::now(),
            licenses: licenses(),
            shows_licenses: false,
            scroll: UniformListScrollHandle::new(),
        });
        window.focus(&self.dialog_focus, cx);
        cx.notify();
    }

    pub(super) fn close_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.about = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn show_licenses(&mut self, shows: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(about) = &mut self.about {
            about.shows_licenses = shows;
            // The button that was pressed goes away.
            window.focus(&self.dialog_focus, cx);
            cx.notify();
        }
    }

    pub(super) fn about_box(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let about = self.about.as_ref()?;
        let panel = panel()
            .id("about")
            .accessibility_id("about")
            .role(Role::Dialog)
            .aria_label("About oxicaster")
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close_about(window, cx)))
            .max_w(relative(0.9))
            .max_h(relative(0.9))
            .p_4()
            .gap_4()
            .border_1()
            .border_color(theme::edge());
        let panel = if about.shows_licenses {
            license_view(panel, about, cx)
        } else {
            first_view(panel, about, self.about_updates(cx), window, cx)
        };
        Some(self.over(panel, window))
    }

    fn scroll_licenses(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(about) = &self.about else { return };
        let handle = about.scroll.0.borrow().base_handle.clone();
        let (now, page) = (handle.offset(), handle.bounds().size.height);
        let end = -handle.max_offset().y;
        let to = match event.keystroke.key.as_str() {
            "up" => now.y + LINE,
            "down" => now.y - LINE,
            "pageup" => now.y + page,
            "pagedown" => now.y - page,
            "home" => px(0.0),
            "end" => end,
            _ => return,
        };
        handle.set_offset(point(now.x, to.clamp(end, px(0.0))));
        cx.stop_propagation();
        cx.notify();
    }
}

fn buttons() -> Div {
    div().flex().flex_none().gap_2().justify_end()
}

fn close_button(cx: &mut Context<Oxicaster>) -> Stateful<Div> {
    primary_button("about-close", "Close")
        .on_click(cx.listener(|this, _, window, cx| this.close_about(window, cx)))
}

fn first_view(
    panel: Stateful<Div>,
    about: &About,
    updates: Option<Div>,
    window: &Window,
    cx: &mut Context<Oxicaster>,
) -> Stateful<Div> {
    panel
        .w(px(480.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap_4()
                .child(logo(motion::journey(about.since, window)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(TITLE)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(text!("oxicaster")),
                        )
                        .child(
                            div()
                                .text_color(theme::text_muted())
                                .child(text!(concat!("Version ", env!("CARGO_PKG_VERSION")))),
                        )
                        .child(text!(env!("CARGO_PKG_DESCRIPTION"))),
                ),
        )
        .children(updates)
        .child(text!(
            "Not affiliated with, endorsed by or supported by RØDE."
        ))
        .child(text!(
            "© 2026 Felix Itzenplitz. Licensed under MIT or Apache-2.0, at your option."
        ))
        .child(div().text_color(theme::text_muted()).child(text!(
            "Drawn with GPUI, in the typeface Barlow and with icons from Lucide."
        )))
        .child(
            buttons()
                .child(
                    button("about-source", "Source code")
                        .on_click(|_, _, cx| cx.open_url(env!("CARGO_PKG_REPOSITORY"))),
                )
                .when(!about.licenses.is_empty(), |buttons| {
                    buttons.child(button("about-licenses", "Licenses").on_click(
                        cx.listener(|this, _, window, cx| this.show_licenses(true, window, cx)),
                    ))
                })
                .child(close_button(cx)),
        )
}

fn license_view(panel: Stateful<Div>, about: &About, cx: &mut Context<Oxicaster>) -> Stateful<Div> {
    let list = uniform_list(
        "license-lines",
        about.licenses.len(),
        cx.processor(|this, range: std::ops::Range<usize>, _, _| {
            let Some(about) = &this.about else {
                return Vec::new();
            };
            range
                .map(|index| {
                    let line = &about.licenses[index];
                    div()
                        .w_full()
                        .h(LINE)
                        .text_size(SMALL)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .when(!line.is_empty(), |row| {
                            row.child(text!(id = ("license", index), line.clone()))
                        })
                        .into_any_element()
                })
                .collect::<Vec<AnyElement>>()
        }),
    )
    .track_scroll(&about.scroll)
    .size_full();
    let handle = about.scroll.0.borrow().base_handle.clone();
    panel
        .w(px(760.0))
        .h(px(520.0))
        .child(heading("Licenses"))
        .child(scrollable(
            div()
                .id("licenses")
                .accessibility_id("licenses")
                .role(Role::ScrollView)
                .aria_label("Licenses")
                .focusable()
                .tab_stop(true)
                .flex_1()
                .min_h_0()
                // Room between the text and the edge, which reaches beside the heading.
                .px_2()
                .ml(px(-9.0))
                .rounded_sm()
                .border_1()
                .border_color(gpui::transparent_black())
                .focus_visible(|s| s.border_color(theme::text()))
                .on_key_down(cx.listener(|this, event, _, cx| this.scroll_licenses(event, cx)))
                .child(list),
            &handle,
        ))
        .child(
            buttons()
                .child(button("about-back", "Back").on_click(
                    cx.listener(|this, _, window, cx| this.show_licenses(false, window, cx)),
                ))
                .child(close_button(cx)),
        )
}
