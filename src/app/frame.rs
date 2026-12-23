//! The frame of the window: its shadow, its edges to resize it, and the buttons
//! of its title bar. GNOME draws none of this for an app.

use gpui::{
    AnyElement, App, BoxShadow, Context, CursorStyle, Decorations, Div, MouseButton,
    MouseDownEvent, Pixels, ResizeEdge, Role, Size, Tiling, Window, WindowButton,
    WindowButtonLayout, div, point, prelude::*, px,
};

use super::parts::{focusable, icon};
use super::{Oxicaster, theme};

/// The space around the window for its shadow, where the pointer resizes it.
pub const SHADOW: Pixels = px(12.0);

const CORNER: Pixels = px(12.0);

/// The sides at which the window touches something and has no shadow. `None` when
/// the desktop draws the frame.
fn tiling(window: &Window) -> Option<Tiling> {
    // Headless there is no desktop: shows what GNOME does.
    #[cfg(feature = "remote")]
    if gpui_remote::is_headless() {
        return Some(Tiling::default());
    }
    match window.window_decorations() {
        Decorations::Server => None,
        Decorations::Client { tiling } => Some(tiling),
    }
}

/// The size of the window without its shadow.
pub fn content_size(window: &Window) -> Size<Pixels> {
    let mut size = window.viewport_size();
    if let Some(tiling) = tiling(window) {
        let inset = |is_tiled| if is_tiled { px(0.0) } else { SHADOW };
        size.width -= inset(tiling.left) + inset(tiling.right);
        size.height -= inset(tiling.top) + inset(tiling.bottom);
    }
    size
}

/// Rounds the corners that are free.
pub fn round<E: Styled + FluentBuilder>(element: E, window: &Window) -> E {
    let Some(tiling) = tiling(window) else {
        return element;
    };
    element
        .when(!(tiling.top || tiling.left), |e| e.rounded_tl(CORNER))
        .when(!(tiling.top || tiling.right), |e| e.rounded_tr(CORNER))
        .when(!(tiling.bottom || tiling.left), |e| e.rounded_bl(CORNER))
        .when(!(tiling.bottom || tiling.right), |e| e.rounded_br(CORNER))
}

/// Puts the frame around the content of the window.
pub fn around(content: impl IntoElement + Styled + FluentBuilder, window: &mut Window) -> Div {
    let outside = div().relative().size_full();
    let Some(tiling) = tiling(window) else {
        return outside.child(content);
    };
    window.set_client_inset(SHADOW);
    let content = round(content, window)
        .border_1()
        .border_color(theme::line())
        .when(!tiling.is_tiled(), |content| {
            content.shadow(vec![BoxShadow {
                color: gpui::black().opacity(0.55),
                offset: point(px(0.0), px(2.0)),
                blur_radius: SHADOW - px(2.0),
                spread_radius: px(0.0),
                inset: false,
            }])
        });
    outside
        .when(!tiling.top, |s| s.pt(SHADOW))
        .when(!tiling.bottom, |s| s.pb(SHADOW))
        .when(!tiling.left, |s| s.pl(SHADOW))
        .when(!tiling.right, |s| s.pr(SHADOW))
        .child(content)
        .children(edges(tiling))
}

/// What the pointer resizes the window with. The corners come last, on top.
fn edges(tiling: Tiling) -> impl Iterator<Item = Div> {
    let edge = |is_free: bool, edge, cursor| {
        is_free.then(|| {
            div()
                .absolute()
                .cursor(cursor)
                .on_mouse_down(MouseButton::Left, move |_, window, _| {
                    window.start_window_resize(edge);
                })
        })
    };
    let (top, bottom) = (!tiling.top, !tiling.bottom);
    let (left, right) = (!tiling.left, !tiling.right);
    let up_down = CursorStyle::ResizeUpDown;
    let left_right = CursorStyle::ResizeLeftRight;
    let falling = CursorStyle::ResizeUpLeftDownRight;
    let rising = CursorStyle::ResizeUpRightDownLeft;
    [
        edge(top, ResizeEdge::Top, up_down).map(|e| e.top_0().left_0().right_0().h(SHADOW)),
        edge(bottom, ResizeEdge::Bottom, up_down)
            .map(|e| e.bottom_0().left_0().right_0().h(SHADOW)),
        edge(left, ResizeEdge::Left, left_right).map(|e| e.left_0().top_0().bottom_0().w(SHADOW)),
        edge(right, ResizeEdge::Right, left_right)
            .map(|e| e.right_0().top_0().bottom_0().w(SHADOW)),
        edge(top && left, ResizeEdge::TopLeft, falling)
            .map(|e| e.top_0().left_0().size(SHADOW).occlude()),
        edge(top && right, ResizeEdge::TopRight, rising)
            .map(|e| e.top_0().right_0().size(SHADOW).occlude()),
        edge(bottom && left, ResizeEdge::BottomLeft, rising)
            .map(|e| e.bottom_0().left_0().size(SHADOW).occlude()),
        edge(bottom && right, ResizeEdge::BottomRight, falling)
            .map(|e| e.bottom_0().right_0().size(SHADOW).occlude()),
    ]
    .into_iter()
    .flatten()
}

/// The buttons left and right in the title bar, as the desktop is set up.
fn layout(cx: &App) -> WindowButtonLayout {
    cx.button_layout()
        .unwrap_or_else(WindowButtonLayout::linux_default)
}

impl Oxicaster {
    /// The ground of the title bar, which moves the window. Controls on it need
    /// `occlude`.
    pub(super) fn title_bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        tiling(window)?;
        Some(
            div()
                .absolute()
                .inset_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, window, _| {
                        this.moves_window = event.click_count == 1;
                        if event.click_count == 2 && window.window_controls().maximize {
                            window.zoom_window();
                        }
                    }),
                )
                // Not on the press: the desktop takes over then, and a double
                // click would never arrive.
                .on_mouse_move(cx.listener(|this, _, window, _| {
                    if std::mem::take(&mut this.moves_window) {
                        window.start_window_move();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| this.moves_window = false),
                )
                .on_mouse_down(MouseButton::Right, |event, window, _| {
                    window.show_window_menu(event.position);
                }),
        )
    }

    /// The buttons at one side of the title bar.
    pub(super) fn window_buttons(
        &self,
        is_left: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        tiling(window)?;
        let layout = layout(cx);
        let can = window.window_controls();
        let buttons: Vec<_> = if is_left { layout.left } else { layout.right }
            .into_iter()
            .flatten()
            .filter(|button| match button {
                WindowButton::Minimize => can.minimize,
                WindowButton::Maximize => can.maximize,
                WindowButton::Close => true,
            })
            .map(|button| {
                let (id, label, picture) = match button {
                    WindowButton::Minimize => ("window-minimize", "Minimize", "minus"),
                    WindowButton::Maximize if window.is_maximized() => {
                        ("window-maximize", "Restore", "copy")
                    }
                    WindowButton::Maximize => ("window-maximize", "Maximize", "square"),
                    WindowButton::Close => ("window-close", "Close window", "x"),
                };
                focusable(id, Role::Button)
                    // The desktop has keys for these.
                    .tab_stop(false)
                    .aria_label(label)
                    .size(px(32.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .hover(|s| s.bg(theme::raised_hover()))
                    .active(|s| s.bg(theme::raised_pressed()))
                    .on_click(cx.listener(move |this, _, window, cx| match button {
                        WindowButton::Minimize => window.minimize_window(),
                        WindowButton::Maximize => window.zoom_window(),
                        WindowButton::Close => {
                            if this.may_close(window, cx) {
                                window.remove_window();
                            }
                        }
                    }))
                    .child(icon(picture, theme::text()).size(px(16.0)))
            })
            .collect();
        (!buttons.is_empty()).then(|| {
            div()
                .flex()
                .flex_none()
                .gap_1()
                .occlude()
                .children(buttons)
                .into_any_element()
        })
    }
}
