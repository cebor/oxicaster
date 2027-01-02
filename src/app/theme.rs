//! The colors of the app: black and white, and a color for each source and each
//! pad. Only what belongs to one has its color.

use gpui::{Hsla, Rgba, rgb, rgba};

use crate::settings::Source;

pub fn background() -> Rgba {
    rgb(0x0c0c0c)
}

pub fn surface() -> Rgba {
    rgb(0x171717)
}

/// On a surface: buttons and tiles.
pub fn raised() -> Rgba {
    rgb(0x242424)
}

pub fn raised_hover() -> Rgba {
    rgb(0x303030)
}

pub fn raised_pressed() -> Rgba {
    rgb(0x3d3d3d)
}

/// Below a surface: the track of a fader, the ground of a graph.
pub fn groove() -> Rgba {
    rgb(0x090909)
}

/// Lines that only divide.
pub fn line() -> Rgba {
    rgb(0x2e2e2e)
}

/// The edge of something that can be pressed.
pub fn edge() -> Rgba {
    rgb(0x6c6c6c)
}

pub fn text() -> Rgba {
    rgb(0xf3f3f3)
}

pub fn text_muted() -> Rgba {
    rgb(0xa8a8a8)
}

/// On white and on the color of a source.
pub fn on_light() -> Rgba {
    rgb(0x0c0c0c)
}

/// What a source has instead of its color while it does nothing.
pub fn unlit() -> Rgba {
    rgb(0x7b7b7b)
}

/// The body of the app's icon, at its top and its bottom.
pub fn icon_body() -> [Rgba; 2] {
    [rgb(0x333333), rgb(0x0f0f0f)]
}

/// Over the window, behind a dialog.
pub fn scrim() -> Rgba {
    rgba(0x000000b3)
}

pub fn warning() -> Rgba {
    rgb(0xffc24d)
}

/// Too loud, or silenced.
pub fn alarm() -> Rgba {
    rgb(0xff5a4f)
}

/// The colors the Streamer X itself has for its sources (`inputColour` in the
/// dumps), as bright as its lit pads are.
pub fn source(source: Source) -> Rgba {
    match source {
        // d43580
        Source::Microphone => rgb(0xff4fa0),
        // 59dd20
        Source::Headset => rgb(0x7bf03e),
        // 00c0e0
        Source::Wireless => rgb(0x1fd6f7),
        // dd1919
        Source::Pads => rgb(0xff4b45),
        // ff7a00
        Source::Usb1 => rgb(0xff9124),
        // 00b800
        Source::Hdmi => rgb(0x1fd65c),
        // 7000ff
        Source::Usb2 => rgb(0xa473ff),
    }
}

/// The color of a pad by its `padColourIndex`, as bright as the lit pad is.
pub fn pad(index: usize) -> Rgba {
    // The base colors are sampled from the RØDECaster App.
    match index {
        // dd1919
        0 => rgb(0xff4b45),
        // ff7a00
        1 => rgb(0xff9124),
        // ffb800
        2 => rgb(0xffb800),
        // ffe600
        3 => rgb(0xffe600),
        // 7ecc00
        4 => rgb(0x8fdd1f),
        // 00b800
        5 => rgb(0x1fd65c),
        // 00daa6
        6 => rgb(0x1fe0b0),
        // 00cbf8
        7 => rgb(0x1fd6f7),
        // 0047ff
        8 => rgb(0x4a80ff),
        // 7000ff
        9 => rgb(0x9468ff),
        // ad00ff
        10 => rgb(0xcb5cff),
        // ff00e5
        11 => rgb(0xff4fe6),
        _ => unlit(),
    }
}

pub fn faint(color: Rgba, alpha: f32) -> Hsla {
    Hsla::from(color).opacity(alpha)
}

/// `part` of the way from one color to another around the color wheel, so that
/// it is as bright on the way.
pub fn around(from: Rgba, to: Rgba, part: f32) -> Rgba {
    let (from, to) = (Hsla::from(from), Hsla::from(to));
    let mix = |a: f32, b: f32| a + (b - a) * part;
    let turn = (to.h - from.h + 1.5).rem_euclid(1.0) - 0.5;
    Rgba::from(Hsla {
        h: (from.h + turn * part).rem_euclid(1.0),
        s: mix(from.s, to.s),
        l: mix(from.l, to.l),
        a: mix(from.a, to.a),
    })
}

/// `part` of the way from one color to another.
pub fn between(from: Rgba, to: Rgba, part: f32) -> Rgba {
    let mix = |a: f32, b: f32| a + (b - a) * part;
    Rgba {
        r: mix(from.r, to.r),
        g: mix(from.g, to.g),
        b: mix(from.b, to.b),
        a: mix(from.a, to.a),
    }
}
