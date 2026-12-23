use gpui::{
    App, Bounds, Context, TitlebarOptions, Window, WindowBounds, WindowOptions, div, prelude::*,
    px, rgb, size, text,
};

struct Root;

impl Render for Root {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x1e1e1e))
            .text_color(rgb(0xe0e0e0))
            .child(text!("oxicaster"))
    }
}

fn init(cx: &mut App) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(960.0), px(640.0)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some("oxicaster".into()),
            ..Default::default()
        }),
        app_id: Some("oxicaster".into()),
        ..Default::default()
    };
    cx.open_window(options, |_, cx| cx.new(|_| Root))
        .detach_and_log_err(cx);
    cx.activate(true);
}

fn main() {
    #[cfg(feature = "remote")]
    gpui_remote::Remote::new().run(gpui::Application::with_platform, init);
    #[cfg(not(feature = "remote"))]
    gpui_platform::application().run(init);
}
