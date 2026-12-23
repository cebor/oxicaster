//! The colors of the app.

use gpui::{Rgba, rgb, rgba};

pub fn background() -> Rgba {
    rgb(0x17191c)
}

pub fn surface() -> Rgba {
    rgb(0x202327)
}

pub fn surface_hover() -> Rgba {
    rgb(0x2c3036)
}

pub fn surface_pressed() -> Rgba {
    rgb(0x383d45)
}

pub fn selected() -> Rgba {
    rgb(0x34404f)
}

pub fn border() -> Rgba {
    rgb(0x3a3f46)
}

pub fn text() -> Rgba {
    rgb(0xe4e6e9)
}

pub fn text_muted() -> Rgba {
    rgb(0xa3a9b2)
}

pub fn accent() -> Rgba {
    rgb(0x8ab8f0)
}

pub fn accent_hover() -> Rgba {
    rgb(0xa3c8f5)
}

pub fn accent_pressed() -> Rgba {
    rgb(0x6fa3e0)
}

pub fn on_accent() -> Rgba {
    rgb(0x10151c)
}

/// Over the window, behind a dialog.
pub fn scrim() -> Rgba {
    rgba(0x00000099)
}

pub fn warning() -> Rgba {
    rgb(0xe8b75a)
}
