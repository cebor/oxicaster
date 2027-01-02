//! The parts the views are made of. Each is in the accessibility tree.

use std::borrow::Cow;

use gpui::{
    AnyElement, AssetSource, Bounds, BoxShadow, Context, Div, FontWeight, Render, Rgba, Role,
    ScrollHandle, SharedString, Stateful, Svg, Toggled, Window, canvas, div, fill as fill_quad,
    linear_color_stop, linear_gradient, point, prelude::*, px, size, svg, text,
};

use super::theme;

pub const SMALL: gpui::Pixels = px(12.0);
pub const BODY: gpui::Pixels = px(14.0);
pub const LARGE: gpui::Pixels = px(17.0);
pub const TITLE: gpui::Pixels = px(20.0);

macro_rules! assets {
    ($($path:literal),* $(,)?) => {
        /// The icons, from Lucide (`assets/icons/LICENSE`).
        pub struct Assets;

        impl AssetSource for Assets {
            fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
                Ok(match path {
                    $($path => Some(Cow::Borrowed(include_bytes!(concat!("../../assets/", $path)))),)*
                    _ => None,
                })
            }

            fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
                Ok(vec![$($path.into()),*])
            }
        }
    };
}

assets![
    "icons/activity.svg",
    "icons/audio-lines.svg",
    "icons/bell.svg",
    "icons/bot.svg",
    "icons/check.svg",
    "icons/chevron-down.svg",
    "icons/chevron-right.svg",
    "icons/copy.svg",
    "icons/download.svg",
    "icons/gamepad-2.svg",
    "icons/globe.svg",
    "icons/guitar.svg",
    "icons/headset.svg",
    "icons/laptop.svg",
    "icons/layout-grid.svg",
    "icons/link.svg",
    "icons/message-circle.svg",
    "icons/mic.svg",
    "icons/mic-off.svg",
    "icons/minus.svg",
    "icons/monitor.svg",
    "icons/music.svg",
    "icons/piano.svg",
    "icons/radio.svg",
    "icons/rotate-ccw.svg",
    "icons/sliders-vertical.svg",
    "icons/speaker.svg",
    "icons/square.svg",
    "icons/triangle-alert.svg",
    "icons/unlink.svg",
    "icons/usb.svg",
    "icons/venetian-mask.svg",
    "icons/volume-2.svg",
    "icons/volume-x.svg",
    "icons/x.svg",
];

/// Barlow, under the SIL Open Font License (`assets/fonts/OFL.txt`).
pub const FONT: &str = "Barlow";

pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    vec![
        Cow::Borrowed(include_bytes!("../../assets/fonts/Barlow-Regular.ttf")),
        Cow::Borrowed(include_bytes!("../../assets/fonts/Barlow-Medium.ttf")),
        Cow::Borrowed(include_bytes!("../../assets/fonts/Barlow-SemiBold.ttf")),
    ]
}

pub fn icon(name: &str, color: Rgba) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(18.0))
        .flex_none()
        .text_color(color)
}

/// A text that can be found by its id.
pub fn said(id: impl Into<SharedString>, words: impl Into<SharedString>) -> Stateful<Div> {
    let (id, words) = (id.into(), words.into());
    div()
        .id(id.clone())
        .accessibility_id(id)
        .role(Role::Label)
        .aria_label(words.clone())
        .child(words)
}

pub fn button(id: impl Into<SharedString>, label: &'static str) -> Stateful<Div> {
    plain_button(id.into(), label)
        .bg(theme::raised())
        .border_color(theme::edge())
        .hover(|s| s.bg(theme::raised_hover()))
        .active(|s| s.bg(theme::raised_pressed()))
}

/// For what is seldom done: nothing around it until the pointer is there.
pub fn quiet_button(id: &'static str, label: &'static str) -> Stateful<Div> {
    plain_button(id.into(), label)
        .border_color(gpui::transparent_black())
        .text_color(theme::text_muted())
        .hover(|s| s.bg(theme::raised()))
        .active(|s| s.bg(theme::raised_pressed()))
}

pub fn primary_button(id: &'static str, label: &'static str) -> Stateful<Div> {
    plain_button(id.into(), label)
        .bg(theme::text())
        .border_color(theme::text())
        .text_color(theme::on_light())
        .hover(|s| s.opacity(0.9))
        .active(|s| s.opacity(0.8))
}

fn plain_button(id: SharedString, label: &'static str) -> Stateful<Div> {
    pressable(id, Role::Button)
        .aria_label(label)
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .h(px(32.0))
        .px_3()
        .rounded_md()
        .border_1()
        .font_weight(FontWeight::MEDIUM)
        .child(text!(label))
}

/// Something that takes the pointer and the keyboard.
pub fn pressable(id: impl Into<SharedString>, role: Role) -> Stateful<Div> {
    focusable(id, role).cursor_pointer()
}

pub fn focusable(id: impl Into<SharedString>, role: Role) -> Stateful<Div> {
    let id = id.into();
    div()
        .id(id.clone())
        .accessibility_id(id)
        .role(role)
        .focusable()
        .tab_stop(true)
        .flex_none()
        .whitespace_nowrap()
        .focus_visible(|s| s.border_color(theme::text()))
}

/// The moving part of a switch.
pub fn knob(on: bool, color: Rgba) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .w(px(28.0))
        .h(px(16.0))
        .px(px(2.0))
        .rounded_full()
        .bg(if on { color } else { theme::groove() })
        .border_1()
        .border_color(if on { color } else { theme::edge() })
        .when(on, |s| s.justify_end())
        .child(div().size(px(10.0)).rounded_full().bg(if on {
            theme::on_light()
        } else {
            theme::unlit()
        }))
}

pub fn toggled(on: bool) -> Toggled {
    if on { Toggled::True } else { Toggled::False }
}

/// One of several views or things, of which one is shown.
pub fn tab(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    is_chosen: bool,
) -> Stateful<Div> {
    pressable(id, Role::Tab)
        .aria_label(label)
        .aria_selected(is_chosen)
        .border_1()
        .border_color(gpui::transparent_black())
}

/// The look of one of a few choices, all in sight.
pub fn segment(radio: Stateful<Div>, is_chosen: bool) -> Stateful<Div> {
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

/// Shines like a lit pad of the Streamer X.
pub fn lit(element: Stateful<Div>, color: Rgba) -> Stateful<Div> {
    element
        .text_color(theme::on_light())
        .bg(linear_gradient(
            180.0,
            linear_color_stop(theme::between(color, theme::text(), 0.18), 0.0),
            linear_color_stop(color, 1.0),
        ))
        .shadow(vec![BoxShadow {
            color: theme::faint(color, 0.35),
            offset: point(px(0.0), px(4.0)),
            blur_radius: px(20.0),
            spread_radius: px(-2.0),
            inset: false,
        }])
}

pub fn heading(label: &'static str) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text!(id = SharedString::from(label), label))
}

pub fn panel() -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .min_h_0()
        .rounded_lg()
        .bg(theme::surface())
}

/// Scrolls what `fill` puts into it, with a bar while that is more than fits.
pub fn scroll(
    id: impl Into<SharedString>,
    handle: &ScrollHandle,
    fill: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
) -> Div {
    let id = id.into();
    let area = div()
        .id(id.clone())
        .accessibility_id(id)
        .role(Role::ScrollView)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(handle);
    scrollable(fill(area), handle)
}

/// The bar for something that scrolls by itself.
pub fn scrollable(area: impl IntoElement, handle: &ScrollHandle) -> Div {
    let handle = handle.clone();
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(area)
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| {
                    let hidden = handle.max_offset().y;
                    if hidden <= px(0.5) {
                        return;
                    }
                    let height = bounds.size.height;
                    let bar = (height * (height / (height + hidden))).max(px(24.0));
                    let top = (height - bar) * (-handle.offset().y / hidden).clamp(0.0, 1.0);
                    let area = Bounds::new(
                        point(bounds.left(), bounds.top() + top),
                        size(bounds.size.width, bar),
                    );
                    window.paint_quad(fill_quad(area, theme::edge()).corner_radii(px(2.0)));
                },
            )
            .absolute()
            .top_0()
            .bottom_0()
            // In the space around the content.
            .right(px(-8.0))
            .w(px(4.0)),
        )
}

/// A few words that follow the pointer.
pub fn slip() -> Div {
    div()
        .h(px(26.0))
        .px_2()
        .flex()
        .items_center()
        .rounded_md()
        .border_1()
        .border_color(theme::edge())
        .bg(theme::raised_pressed())
        .text_color(theme::text())
        .text_size(px(13.0))
        .font_family(FONT)
}

/// Says what something without a word is for, while the pointer rests on it.
pub struct Tip(pub SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        slip().child(said("tip", self.0.clone()))
    }
}

/// Several elements that belong into one place, in a type of their own.
pub fn any(element: impl IntoElement) -> AnyElement {
    element.into_any_element()
}
