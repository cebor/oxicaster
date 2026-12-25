//! Pictures of what an effect does, with the live sound in them.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Background, Bounds, ContentMask, PathBuilder, Pixels, Point, Rgba, Size, Window, canvas, fill,
    linear_color_stop, linear_gradient, point, prelude::*, px, quad, relative, size,
};

use super::{Listening, theme};
use crate::curves;
use crate::sound::{self, BANDS, HISTORY, SILENCE};

/// The levels the pictures of gate and compressor show, in dB.
const FLOOR: f64 = -72.0;

const POINTS: usize = 96;

/// What an effect does with its settings as they are.
#[derive(Clone, Copy)]
pub enum Picture {
    HighPass {
        frequency: f64,
        slope: f64,
    },
    Equalizer {
        low: curves::Band,
        mid: curves::Band,
        high: curves::Band,
    },
    DeEsser {
        frequency: f64,
        threshold: f64,
    },
    NoiseGate {
        threshold: f64,
        range: f64,
    },
    Compressor {
        threshold: f64,
        ratio: f64,
        gain: f64,
    },
    Exciter {
        /// Where the lows end, and how much of them there is.
        low: (f64, f64),
        /// Where the highs begin, and how much of them there is.
        high: (f64, f64),
    },
    /// From -1, left, to 1.
    Panning(f64),
    /// What high-pass filter, equalizer and exciter do together. An effect that
    /// is off is `None`, here and in `Dynamics`.
    Tone {
        /// Frequency and slope.
        cut: Option<(f64, f64)>,
        bands: Option<[curves::Band; 3]>,
        /// The exciter: where the lows end and the highs begin, and how much of
        /// each.
        glow: Option<[(f64, f64); 2]>,
    },
    /// What noise gate and compressor do, one after the other.
    Dynamics {
        /// Threshold and range.
        gate: Option<(f64, f64)>,
        /// Threshold, ratio and gain.
        compressor: Option<(f64, f64, f64)>,
    },
}

impl Picture {
    /// The space at the right of the large picture for the marks of its height.
    pub fn gutter(&self) -> Pixels {
        match self {
            Self::Exciter { .. } | Self::Panning(_) => px(0.0),
            _ => px(44.0),
        }
    }

    /// The scale of the large picture.
    pub fn scale(&self) -> Vec<Mark> {
        let pitch = || {
            [(100.0, "100 Hz"), (1000.0, "1 kHz"), (10_000.0, "10 kHz")]
                .map(|(at, words)| Mark::Pitch(sound::place(at), words))
        };
        let mut marks = Vec::new();
        match self {
            Self::HighPass { .. } => {
                marks.extend(pitch());
                for (gain, words) in [(0.0, "0 dB"), (-12.0, "-12"), (-24.0, "-24")] {
                    marks.push(Mark::Height(share(gain, PASSED.0, PASSED.1), words));
                }
            }
            Self::Equalizer { .. } => {
                marks.extend(pitch());
                for (gain, words) in [(12.0, "+12 dB"), (0.0, "0")] {
                    marks.push(Mark::Height(share(gain, -GAINS, GAINS), words));
                }
            }
            Self::DeEsser { .. } => {
                marks.extend(pitch());
                for (level, words) in [(-20.0, "-20 dB"), (-40.0, "-40"), (-60.0, "-60")] {
                    marks.push(Mark::Height(level_share(level), words));
                }
            }
            Self::NoiseGate { .. } | Self::Compressor { .. } | Self::Dynamics { .. } => {
                for (level, words) in [(-20.0, "-20 dB"), (-40.0, "-40"), (-60.0, "-60")] {
                    marks.push(Mark::Height(share(level, FLOOR, 0.0), words));
                }
            }
            Self::Exciter { .. } => marks.extend(pitch()),
            Self::Panning(_) => marks.push(Mark::Ends("Left", "Right")),
            Self::Tone { .. } => {
                let [mids, highs] = REGIONS.map(sound::place);
                marks.push(Mark::Region(0.0, "Lows"));
                marks.push(Mark::Region(mids, "Mids"));
                marks.push(Mark::Region(highs, "Highs"));
                for (gain, words) in [(6.0, "+6 dB"), (0.0, "0")] {
                    marks.push(Mark::Height(share(gain, -TONES, TONES), words));
                }
            }
        }
        marks
    }
}

/// The live sound for a picture.
#[derive(Clone)]
pub struct Live {
    bands: [f32; BANDS],
    peaks: [f32; 2],
    /// The last levels of the microphone, before and after the effect.
    before: Vec<f32>,
    after: Vec<f32>,
    /// Whether the microphone is part of what sounds.
    is_heard: bool,
}

impl Live {
    /// `offset` is what the way to the stream mix added to the microphone, `None`
    /// when nothing of it arrives there. `before` gives the level before the
    /// effect for one after it.
    pub fn new(
        listening: &Listening,
        offset: Option<f64>,
        before: impl Fn(f64) -> f64,
    ) -> Option<Self> {
        let now = listening.now.as_ref()?;
        let level = |level: f32| without(level, offset.unwrap_or(0.0));
        let after = listening.levels.iter().map(|at| level(*at));
        Some(Self {
            bands: now.bands.map(|band| level(band) as f32),
            peaks: now.peaks,
            before: after.clone().map(|at| before(at) as f32).collect(),
            after: after.map(|at| at as f32).collect(),
            is_heard: offset.is_some(),
        })
    }
}

/// A level without what the way to the stream mix added. Silence stays silence.
pub fn without(level: f32, offset: f64) -> f64 {
    if level <= SILENCE {
        f64::from(SILENCE)
    } else {
        (f64::from(level) - offset).max(f64::from(SILENCE))
    }
}

/// Around the large picture, inside its ground.
pub const PAD: Pixels = px(8.0);

/// The gains the picture of the equalizer goes to, in dB.
pub const GAINS: f64 = 15.0;

/// The gains the picture of the high-pass filter shows, in dB.
const PASSED: (f64, f64) = (-36.0, 6.0);

/// The gains the picture of the tone goes to, in dB. Depth adds 3 dB at most, too
/// little to see on the scale of the equalizer.
const TONES: f64 = 7.5;

/// The frequencies with a rule in the pictures over the pitch.
const DECADES: [f32; 3] = [100.0, 1000.0, 10_000.0];

/// Where mids and highs begin: there the bands of the equalizer meet.
const REGIONS: [f32; 2] = [200.0, 2000.0];

/// The small picture of a tile, only the shape.
pub fn draw_small(picture: Picture, color: Rgba) -> impl IntoElement {
    draw(picture, color, None, None)
}

/// The large picture. Tells `measured` its size without pad and gutter.
pub fn draw_large(
    picture: Picture,
    color: Rgba,
    live: Option<Live>,
    measured: Rc<Cell<Size<Pixels>>>,
) -> impl IntoElement {
    draw(picture, color, live, Some(measured))
}

fn draw(
    picture: Picture,
    color: Rgba,
    live: Option<Live>,
    large: Option<Rc<Cell<Size<Pixels>>>>,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let is_small = large.is_none();
            window.paint_quad(quad(
                bounds,
                px(if is_small { 4.0 } else { 6.0 }),
                theme::groove(),
                px(0.0),
                gpui::transparent_black(),
                gpui::BorderStyle::default(),
            ));
            let mut area = bounds.inset(if is_small { px(3.0) } else { PAD });
            if let Some(measured) = &large {
                area.size.width -= picture.gutter();
                measured.set(area.size);
            }
            let ink = Ink {
                area,
                color,
                is_small,
            };
            ink.picture(&picture, live.as_ref(), window);
        },
    )
    .size_full()
}

struct Ink {
    area: Bounds<Pixels>,
    color: Rgba,
    is_small: bool,
}

impl Ink {
    fn picture(&self, picture: &Picture, live: Option<&Live>, window: &mut Window) {
        match *picture {
            Picture::HighPass { frequency, slope } => {
                self.pitch(&DECADES, live, window);
                self.response(window, PASSED, |at| curves::high_pass(frequency, slope, at));
            }
            Picture::Equalizer { low, mid, high } => {
                self.pitch(&DECADES, live, window);
                self.response(window, (-GAINS, GAINS), |at| {
                    curves::equalizer(low, mid, high, at)
                });
                if !self.is_small {
                    // The curve is all bands together; a point is one of them.
                    for (frequency, gain) in [low, mid, high] {
                        let x = sound::place(frequency as f32);
                        let y = share(gain, -GAINS, GAINS);
                        self.line(window, &[self.at(x, 0.5), self.at(x, y)], self.color, 1.0);
                    }
                }
            }
            Picture::DeEsser {
                frequency,
                threshold,
            } => {
                let from = sound::place(frequency as f32);
                let top = share(threshold, f64::from(SILENCE), 0.0);
                let area = Bounds::from_corners(self.at(from, top), self.at(1.0, 0.0));
                window.paint_quad(fill(area, theme::faint(self.color, 0.16)));
                self.pitch(&DECADES, live, window);
                if let Some(live) = live.filter(|live| live.is_heard) {
                    let above = Bounds::from_corners(self.at(from, 1.0), self.at(1.0, top));
                    self.lit_inside(window, above, &self.spectrum(live));
                }
                self.stroke(
                    window,
                    &[self.at(from, 0.0), self.at(from, top), self.at(1.0, top)],
                    self.color,
                );
            }
            Picture::NoiseGate { threshold, range } => {
                self.dynamics(window, live, Some(threshold), |level| {
                    curves::gate(threshold, range, level)
                });
            }
            Picture::Compressor {
                threshold,
                ratio,
                gain,
            } => self.dynamics(window, live, Some(threshold), |level| {
                curves::compress(threshold, ratio, gain, level)
            }),
            Picture::Exciter { low, high } => {
                self.pitch(&DECADES, live, window);
                for ((frequency, much), is_low) in [(low, true), (high, false)] {
                    let edge = sound::place(frequency as f32);
                    let end = if is_low { 0.0 } else { 1.0 };
                    let much = much as f32;
                    // The device tells no shape: a ramp that begins at the edge.
                    let near = edge + (end - edge) * 0.3;
                    self.shape(
                        window,
                        &[self.at(edge, 0.0), self.at(near, much), self.at(end, much)],
                        0.0,
                    );
                }
            }
            Picture::Panning(side) => self.panning(window, side as f32, live),
            Picture::Tone { cut, bands, glow } => {
                // A light and not part of the curve: an exciter adds harmonics
                // and no gain.
                if let Some([low, high]) = glow {
                    self.glow(window, low, 0.0, 90.0);
                    self.glow(window, high, 1.0, 270.0);
                }
                self.pitch(&REGIONS, live, window);
                self.response(window, (-TONES, TONES), |at| {
                    cut.map_or(0.0, |(frequency, slope)| {
                        curves::high_pass(frequency, slope, at)
                    }) + bands.map_or(0.0, |[low, mid, high]| {
                        curves::equalizer(low, mid, high, at)
                    })
                });
            }
            Picture::Dynamics { gate, compressor } => {
                let threshold = compressor.map(|(threshold, ..)| threshold);
                self.dynamics(window, live, threshold, |level| {
                    let level = gate.map_or(level, |(threshold, range)| {
                        curves::gate(threshold, range, level)
                    });
                    compressor.map_or(level, |(threshold, ratio, gain)| {
                        curves::compress(threshold, ratio, gain, level)
                    })
                });
                if let (Some(_), Some((threshold, _))) = (live, gate) {
                    let height = share(threshold, FLOOR, 0.0);
                    self.line(
                        window,
                        &[self.at(0.0, height), self.at(1.0, height)],
                        theme::faint(self.color, 0.5).into(),
                        1.0,
                    );
                }
            }
        }
    }

    /// A point of the picture; both numbers go from 0 to 1, up is 1.
    fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        let Bounds { origin, size } = self.area;
        point(
            origin.x + size.width * x.clamp(0.0, 1.0),
            origin.y + size.height * (1.0 - y.clamp(0.0, 1.0)),
        )
    }

    /// A light from the `end` of the picture, 0 or 1, that is gone at a frequency.
    /// `angle` is the way it falls.
    fn glow(&self, window: &mut Window, (frequency, much): (f64, f64), end: f32, angle: f32) {
        let edge = sound::place(frequency as f32);
        let area = Bounds::from_corners(self.at(edge.min(end), 1.0), self.at(edge.max(end), 0.0));
        let light = linear_gradient(
            angle,
            linear_color_stop(theme::faint(self.color, 0.45 * much as f32), 0.0),
            linear_color_stop(theme::faint(self.color, 0.0), 1.0),
        );
        window.paint_quad(fill(area, light));
    }

    /// The ground of all pictures over the pitch, with rules at some frequencies
    /// and the live spectrum.
    fn pitch(&self, rules: &[f32], live: Option<&Live>, window: &mut Window) {
        if self.is_small {
            return;
        }
        for frequency in rules {
            let x = sound::place(*frequency);
            self.rule(window, self.at(x, 1.0), self.at(x, 0.0));
        }
        let Some(live) = live else { return };
        let color = self.sound_color(live);
        self.fill(
            window,
            &self.spectrum(live),
            0.0,
            linear_gradient(
                180.0,
                linear_color_stop(theme::faint(color, 0.62), 0.0),
                linear_color_stop(theme::faint(color, 0.08), 1.0),
            ),
        );
    }

    fn spectrum(&self, live: &Live) -> Vec<Point<Pixels>> {
        let step = 1.0 / (BANDS - 1) as f32;
        live.bands
            .iter()
            .enumerate()
            .map(|(i, level)| self.at(i as f32 * step, level_share(*level)))
            .collect()
    }

    /// Sound has the color of the microphone only while that is part of it.
    fn sound_color(&self, live: &Live) -> Rgba {
        if live.is_heard {
            self.color
        } else {
            theme::unlit()
        }
    }

    /// The part of a sound in `area` at full brightness: there the effect acts.
    fn lit_inside(&self, window: &mut Window, area: Bounds<Pixels>, sound: &[Point<Pixels>]) {
        window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
            self.fill(window, sound, 0.0, self.color.into());
        });
    }

    /// A gain over the pitch, between two gains in dB.
    fn response(&self, window: &mut Window, (min, max): (f64, f64), gain: impl Fn(f64) -> f64) {
        let zero = share(0.0, min, max);
        self.rule(window, self.at(0.0, zero), self.at(1.0, zero));
        let points: Vec<_> = (0..POINTS)
            .map(|i| {
                let x = i as f32 / (POINTS - 1) as f32;
                let gain = gain(f64::from(sound::frequency(x)));
                self.at(x, share(gain, min, max))
            })
            .collect();
        self.shape(window, &points, zero);
    }

    /// The last seconds: the level before an effect as a surface, the one after
    /// it as a line. Without sound, the level after it for each level before.
    fn dynamics(
        &self,
        window: &mut Window,
        live: Option<&Live>,
        threshold: Option<f64>,
        after: impl Fn(f64) -> f64,
    ) {
        let place = |level: f64| share(level, FLOOR, 0.0);
        let Some(live) = live else {
            if !self.is_small {
                // What goes in comes out.
                self.rule(window, self.at(0.0, 0.0), self.at(1.0, 1.0));
            }
            let points: Vec<_> = (0..POINTS)
                .map(|i| {
                    let x = i as f64 / (POINTS - 1) as f64;
                    self.at(x as f32, place(after(FLOOR * (1.0 - x))))
                })
                .collect();
            self.shape(window, &points, 0.0);
            return;
        };

        let step = 1.0 / (HISTORY - 1) as f32;
        let past = |levels: &[f32]| -> Vec<_> {
            let missing = HISTORY - levels.len();
            levels
                .iter()
                .enumerate()
                .map(|(i, level)| self.at((missing + i) as f32 * step, place(f64::from(*level))))
                .collect()
        };
        let before = past(&live.before);
        let color = theme::faint(self.sound_color(live), 0.34);
        self.fill(window, &before, 0.0, color.into());
        if let Some(height) = threshold.map(place) {
            if live.is_heard {
                let above = Bounds::from_corners(self.at(0.0, 1.0), self.at(1.0, height));
                self.lit_inside(window, above, &before);
            }
            self.stroke(
                window,
                &[self.at(0.0, height), self.at(1.0, height)],
                self.color,
            );
        }
        if live.is_heard {
            self.stroke(window, &past(&live.after), self.bright());
        }
    }

    /// The levels of left and right, and where the voice stands between them.
    fn panning(&self, window: &mut Window, side: f32, live: Option<&Live>) {
        self.rule(window, self.at(0.5, 1.0), self.at(0.5, 0.0));
        let middle = self.at(0.5 + side / 2.0, 0.5);
        if let Some(live) = live.filter(|_| !self.is_small) {
            for (peak, end) in live.peaks.into_iter().zip([0.0, 1.0]) {
                let reach = 0.5 + (end - 0.5) * level_share(peak);
                let (a, b) = (self.at(0.5, 0.62), self.at(reach, 0.38));
                let area = Bounds::from_corners(
                    point(a.x.min(b.x), a.y.min(b.y)),
                    point(a.x.max(b.x), a.y.max(b.y)),
                );
                window.paint_quad(fill(area, theme::faint(self.sound_color(live), 0.5)));
            }
        }
        self.stroke(window, &[self.at(0.5, 0.5), middle], self.color);
        self.dot(window, middle);
    }

    /// A line with its color faintly below it, down to `base`.
    fn shape(&self, window: &mut Window, points: &[Point<Pixels>], base: f32) {
        self.fill(window, points, base, theme::faint(self.color, 0.16).into());
        let color = if self.is_small {
            self.color
        } else {
            self.bright()
        };
        self.stroke(window, points, color);
    }

    /// The color of a line in front of the sound.
    fn bright(&self) -> Rgba {
        theme::between(self.color, theme::text(), 0.55)
    }

    fn fill(&self, window: &mut Window, points: &[Point<Pixels>], base: f32, with: Background) {
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return;
        };
        let base = self.at(0.0, base).y;
        let mut path = PathBuilder::fill();
        path.move_to(point(first.x, base));
        for at in points {
            path.line_to(*at);
        }
        path.line_to(point(last.x, base));
        path.close();
        // Fails for a shape without a surface, which needs no paint.
        if let Ok(path) = path.build() {
            window.paint_path(path, with);
        }
    }

    fn stroke(&self, window: &mut Window, points: &[Point<Pixels>], color: Rgba) {
        self.line(window, points, color, if self.is_small { 1.5 } else { 2.0 });
    }

    /// A thin line of the ground.
    fn rule(&self, window: &mut Window, from: Point<Pixels>, to: Point<Pixels>) {
        self.line(window, &[from, to], theme::line(), 1.0);
    }

    fn line(&self, window: &mut Window, points: &[Point<Pixels>], color: Rgba, width: f32) {
        let mut path = PathBuilder::stroke(px(width));
        for (i, at) in points.iter().enumerate() {
            if i == 0 {
                path.move_to(*at);
            } else {
                path.line_to(*at);
            }
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }

    fn dot(&self, window: &mut Window, at: Point<Pixels>) {
        let radius = px(if self.is_small { 2.5 } else { 4.5 });
        let around = Bounds::new(at - point(radius, radius), size(radius * 2.0, radius * 2.0));
        window.paint_quad(quad(
            around,
            radius,
            self.color,
            px(0.0),
            gpui::transparent_black(),
            gpui::BorderStyle::default(),
        ));
    }
}

/// A mark at the edge of a large picture: where it stands, from 0 to 1, and what
/// it says.
pub enum Mark {
    Pitch(f32, &'static str),
    /// Where a part of the pitch begins. At the top: the high-pass filter takes
    /// the curve down to the lower edge.
    Region(f32, &'static str),
    Height(f32, &'static str),
    /// At the left and at the right end.
    Ends(&'static str, &'static str),
}

/// Where `value` is between two others, from 0 to 1.
pub fn share(value: f64, min: f64, max: f64) -> f32 {
    ((value - min) / (max - min)) as f32
}

fn level_share(level: f32) -> f32 {
    1.0 - level / SILENCE
}

/// Two bars for left and right, made of cells like the lights of a console.
pub fn meter(peaks: Option<[f32; 2]>) -> impl IntoElement {
    /// The lowest level of the bars.
    const LOW: f32 = -60.0;
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let gap = px(3.0);
            let width = (bounds.size.width - gap) / 2.0;
            let cell = px(6.0);
            let count = (bounds.size.height / cell) as usize;
            for side in 0..2 {
                let level = peaks.map_or(SILENCE, |peaks| peaks[side]);
                for i in 0..count {
                    let at = LOW * (1.0 - (i + 1) as f32 / count as f32);
                    let lit = if at > -3.0 {
                        theme::alarm()
                    } else if at > -12.0 {
                        theme::warning()
                    } else {
                        theme::text()
                    };
                    let origin = point(
                        bounds.left() + (width + gap) * side as f32,
                        bounds.bottom() - cell * (i + 1) as f32,
                    );
                    let color = if level >= at { lit } else { theme::groove() };
                    window.paint_quad(
                        fill(Bounds::new(origin, size(width, cell - px(2.0))), color)
                            .corner_radii(px(1.0)),
                    );
                }
            }
        },
    )
    .w_full()
    .h(relative(1.0))
}
