//! Pictures of what an effect does, with the live sound in them.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Background, BorderStyle, Bounds, ContentMask, Corners, Hsla, PathBuilder, Pixels, Point, Rgba,
    Size, Window, canvas, fill, linear_color_stop, linear_gradient, outline, point, prelude::*, px,
    quad, size,
};

use super::controls::Way;
use super::{Listening, theme};
use crate::curves;
use crate::sound::{self, BANDS, HISTORY, SILENCE};

/// The levels the pictures of gate and compressor show, in dB.
const FLOOR: f64 = -72.0;

/// How far the gate closes below its threshold with 100 % hysteresis, in dB. The
/// device tells no dB. In RØDE's help for the RØDECaster Pro II (help.rode.com,
/// article 17366175928207) the line is 4.4 dB lower at 20 %; between the two, it
/// is assumed to be linear.
const HYSTERESIS: f64 = 22.0;

/// The highest level behind a compressor in the picture of how much it takes.
const LOUDEST: f64 = 9.0;

/// The heights of a pause in dB, from the lowest level to 0 dB.
const PAUSE: (f32, f32) = (0.2, 0.78);
const LOWEST: f64 = -100.0;
/// The part of the picture a pause travels.
const PAUSES: f32 = PAUSE.1 - PAUSE.0;

/// The levels in the picture of the times.
const OPEN: f32 = 0.64;
const SHUT: f32 = 0.18;
/// The parts of the picture attack, hold and release of a gate travel, and attack
/// and release of a compressor.
const GATE_TIMES: [f32; 3] = [0.22, 0.20, 0.26];
const TIMES: [f32; 2] = [0.32, 0.28];

/// The height of 100 % harmonics, and how far from the edge they are reached.
const HARMONICS: f32 = 0.85;
const RAMP: f32 = 0.3;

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
        /// From 0 to 1.
        hysteresis: f64,
    },
    Compressor {
        threshold: f64,
        ratio: f64,
        gain: f64,
    },
    /// How much a compressor or a de-esser takes: the level behind it for each
    /// level before it.
    Even {
        threshold: f64,
        ratio: f64,
        gain: f64,
    },
    /// The level of a pause behind the gate, in dB.
    Pause(f64),
    /// How fast a gate opens and closes, or a compressor takes hold and lets go:
    /// the positions of the settings from 0 to 1. Only a gate has a hold.
    Times {
        attack: f64,
        hold: Option<f64>,
        release: f64,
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
    Dynamics(curves::Dynamics),
    /// The voice and what comes back of it, over the time. All from 0 to 1.
    Echo {
        level: f64,
        delay: f64,
        decay: f64,
    },
    /// The voice and the room after it. `size` is one of `ROOMS`.
    Reverb {
        level: f64,
        size: usize,
    },
    /// What is left between the cuts of reverb and echo, both from 0 to 1.
    Cuts {
        low: f64,
        high: f64,
    },
    /// Semitones.
    Pitch(f64),
    /// How many of `LIGHTS` are lit.
    Steps(usize),
    /// The level of the mix over the time. Both fades in seconds.
    Fade {
        out: f64,
        into: f64,
        keeps_microphone: bool,
        /// Whether a second press ends it, and not letting go.
        is_latching: bool,
    },
    /// The level of the other sources while there is a voice, in dB.
    Ducking(f64),
    /// The tone in place of a word, in dB.
    Censor(f64),
}

/// The ranges of the cuts in Hz, with 0 and 1 at their ends.
const LOW_CUT: (f32, f32) = (20.0, 500.0);
const HIGH_CUT: (f32, f32) = (1000.0, 20_000.0);

/// How many lights the megaphone has.
pub const LIGHTS: usize = 10;

/// The part of the height a voice has.
const VOICE: f32 = 0.9;
/// Where the voice begins, and how wide it and its repeats are.
const VOICE_AT: f32 = 0.03;
const BAR: f32 = 0.035;
/// How much further apart the repeats of an echo are with the longest delay, and
/// what is left of one in the next with the longest decay.
const APART: f32 = 0.24;
const FADING: f32 = 0.9;

/// How long the rooms sound, the smallest first.
const ROOMS: [f32; 5] = [0.3, 0.42, 0.55, 0.7, 0.9];
const ROOM_AT: f32 = 0.08;

/// The level of the mix as it is, and when it is faded out.
const LOUD: f32 = 0.72;
const QUIET: f32 = 0.08;
/// Where the two fades begin, how long the longest is, and its seconds.
const FADES: [f32; 2] = [0.08, 0.58];
const FADE: f32 = 0.34;
const LONGEST: f64 = 3.0;

/// The semitones a pitch goes up and down, and the place of its scale.
const OCTAVE: f64 = 12.0;
const PITCHES: (f32, f32) = (0.04, 0.96);
/// The part of the picture all semitones take, and how far the longest ticks go.
const PITCH: f32 = PITCHES.1 - PITCHES.0;
pub const TICK: f32 = 0.14;
const PITCH_AT: f32 = 0.45;

/// The heights of a level in dB, from its lowest to 0 dB.
const LEVELS: (f32, f32) = (0.12, 0.8);
const DEEPEST: f64 = -12.0;
const FAINTEST: f64 = -24.0;

/// The height of what is left between the cuts, and the width of its sides.
const CUTS: f32 = 0.85;
const SIDE: f32 = 0.1;

/// While there is a voice.
const SPEAKING: (f32, f32) = (0.3, 0.72);

/// The part of the picture a level travels, from its lowest to 0 dB.
const LEVEL: f32 = LEVELS.1 - LEVELS.0;

fn cut_place(range: (f32, f32), at: f64) -> f32 {
    let (from, to) = (sound::place(range.0), sound::place(range.1));
    from + (to - from) * at as f32
}

fn pitch_place(semitones: f64) -> f32 {
    PITCHES.0 + PITCH * share(semitones, -OCTAVE, OCTAVE)
}

/// The point of a band of the equalizer.
fn band_point((frequency, gain): curves::Band) -> (f32, f32) {
    (sound::place(frequency as f32), share(gain, -GAINS, GAINS))
}

fn pause_height(range: f64) -> f32 {
    PAUSE.0 + PAUSES * share(range, LOWEST, 0.0)
}

/// Where the parts of the picture of the times end: attack, hold and release. A
/// compressor holds for a fixed time.
fn times(attack: f64, hold: Option<f64>, release: f64) -> [(f32, f32); 3] {
    let after = |from: f32, least: f32, travel: f32, at: f64| from + least + travel * at as f32;
    if let Some(hold) = hold {
        let [a, h, r] = GATE_TIMES;
        let attack = after(0.06, 0.04, a, attack);
        let hold = after(attack, 0.09, h, hold);
        let release = after(hold, 0.08, r, release);
        [(attack, OPEN), (hold, OPEN), (release, SHUT)]
    } else {
        let [a, r] = TIMES;
        let attack = after(0.08, 0.05, a, attack);
        let hold = attack + 0.12;
        let release = after(hold, 0.08, r, release);
        [(attack, SHUT), (hold, SHUT), (release, OPEN)]
    }
}

/// The plateau of the harmonics on one side of the exciter.
fn harmonics((frequency, much): (f64, f64), end: f32) -> (f32, f32) {
    let edge = sound::place(frequency as f32);
    (edge + (end - edge) * RAMP, HARMONICS * much as f32)
}

fn level_height(level: f64, lowest: f64) -> f32 {
    LEVELS.0 + LEVEL * share(level, lowest, 0.0)
}

/// Where the two fades end.
fn fades(out: f64, into: f64) -> [(f32, f32); 2] {
    let end = |from, seconds| from + FADE * share(seconds, 0.0, LONGEST);
    [(end(FADES[0], out), QUIET), (end(FADES[1], into), LOUD)]
}

/// The left edge and the height of a repeat of an echo, counted from 1.
fn repeat(level: f64, delay: f64, decay: f64, n: u8) -> (f32, f32) {
    let apart = 0.06 + APART * delay as f32;
    let height = VOICE * level as f32 * (FADING * decay as f32).powi(i32::from(n) - 1);
    (VOICE_AT + f32::from(n) * apart, height)
}

/// A point in a picture, and how a hand moves the values that are set there.
pub struct Handle {
    /// As parts of the area, up is 1.
    pub at: (f32, f32),
    /// One for each value of the point, in the order `Picture::handles` tells.
    pub ways: Vec<Way>,
}

impl Picture {
    /// The space at the right of the large picture for the marks of its height.
    pub fn gutter(&self) -> Pixels {
        match self {
            Self::Even { .. }
            | Self::Pause(_)
            | Self::Times { .. }
            | Self::Exciter { .. }
            | Self::Panning(_)
            | Self::Echo { .. }
            | Self::Reverb { .. }
            | Self::Cuts { .. }
            | Self::Pitch(_)
            | Self::Steps(_)
            | Self::Fade { .. } => px(0.0),
            _ => px(44.0),
        }
    }

    /// The points in the picture when its area has this size. Each value moves so
    /// that its point stays under the hand.
    pub fn handles(&self, area: Size<Pixels>) -> Vec<Handle> {
        let Size { width, height } = area;
        let handle = |(x, y): (f32, f32), ways| Handle {
            at: (x, y.clamp(0.0, 1.0)),
            ways,
        };
        match *self {
            // The frequency of a filter is where it takes 3 dB.
            Self::HighPass { frequency, .. } => vec![handle(
                (
                    sound::place(frequency as f32),
                    share(-3.0, PASSED.0, PASSED.1),
                ),
                vec![Way::Pitch(width)],
            )],
            // Frequency and gain of each band.
            Self::Equalizer { low, mid, high } => [low, mid, high]
                .map(|band| {
                    let gain = Way::Level(height / (2.0 * GAINS) as f32);
                    handle(band_point(band), vec![Way::Pitch(width), gain])
                })
                .into(),
            // Frequency and threshold.
            Self::DeEsser {
                frequency,
                threshold,
            } => vec![handle(
                (
                    sound::place(frequency as f32),
                    level_share(threshold as f32),
                ),
                vec![Way::Pitch(width), Way::Level(height / -SILENCE)],
            )],
            // Threshold, then hysteresis.
            Self::NoiseGate {
                threshold,
                hysteresis,
                ..
            } => vec![
                handle(
                    (0.88, share(threshold, FLOOR, 0.0)),
                    vec![Way::Level(height / -FLOOR as f32)],
                ),
                handle(
                    (0.5, share(threshold - hysteresis * HYSTERESIS, FLOOR, 0.0)),
                    vec![Way::Up(height * (HYSTERESIS / FLOOR) as f32)],
                ),
            ],
            Self::Compressor { threshold, .. } => vec![handle(
                (0.88, share(threshold, FLOOR, 0.0)),
                vec![Way::Level(height / -FLOOR as f32)],
            )],
            // The gain where nothing is taken away, the ratio where most is. The
            // whole range of a ratio is only a few dB in the picture, too little
            // for a hand: the point moves slower than that.
            Self::Even {
                threshold,
                ratio,
                gain,
            } => [
                (
                    f64::midpoint(FLOOR, threshold),
                    Way::Level(height / (LOUDEST - FLOOR) as f32),
                ),
                (FLOOR * 0.05, Way::Up(height * -0.6)),
            ]
            .map(|(level, way)| {
                let behind = curves::compress(threshold, ratio, gain, level);
                let at = (share(level, FLOOR, 0.0), share(behind, FLOOR, LOUDEST));
                handle(at, vec![way])
            })
            .into(),
            Self::Pause(range) => vec![handle(
                (0.79, pause_height(range)),
                vec![Way::Level(height * PAUSES / -LOWEST as f32)],
            )],
            // Attack, hold if there is one, release.
            Self::Times {
                attack,
                hold,
                release,
            } => {
                let [first, second, last] = times(attack, hold, release);
                let handles = |ends: &[(f32, f32)], travels: &[f32]| {
                    ends.iter()
                        .zip(travels)
                        .map(|(at, travel)| handle(*at, vec![Way::Right(width * *travel)]))
                        .collect()
                };
                if hold.is_some() {
                    handles(&[first, second, last], &GATE_TIMES)
                } else {
                    handles(&[first, last], &TIMES)
                }
            }
            // Where each side begins, and how much of it there is. The point stands
            // on the ramp, which gets shorter on its way.
            Self::Exciter { low, high } => [(low, 0.0), (high, 1.0)]
                .map(|(side, end)| {
                    let edge = Way::Pitch(width * (1.0 - RAMP));
                    handle(
                        harmonics(side, end),
                        vec![edge, Way::Up(height * HARMONICS)],
                    )
                })
                .into(),
            Self::Panning(side) => {
                vec![handle(
                    (0.5 + side as f32 / 2.0, 0.5),
                    vec![Way::Right(width)],
                )]
            }
            // Delay and level, then decay.
            Self::Echo {
                level,
                delay,
                decay,
            } => {
                let place = |n| {
                    let (left, height) = repeat(level, delay, decay, n);
                    (left + BAR / 2.0, height)
                };
                // It is as high as the first at most. A quiet one would jump.
                let reach = VOICE * FADING * level.max(0.25) as f32;
                vec![
                    handle(
                        place(1),
                        vec![Way::Right(width * APART), Way::Up(height * VOICE)],
                    ),
                    handle(place(2), vec![Way::Up(height * reach)]),
                ]
            }
            Self::Reverb { level, .. } => vec![handle(
                (ROOM_AT, VOICE * level as f32),
                vec![Way::Up(height * VOICE)],
            )],
            Self::Cuts { low, high } => [(LOW_CUT, low), (HIGH_CUT, high)]
                .map(|(range, at)| {
                    let travel = cut_place(range, 1.0) - cut_place(range, 0.0);
                    handle(
                        (cut_place(range, at), CUTS / 2.0),
                        vec![Way::Right(width * travel)],
                    )
                })
                .into(),
            Self::Pitch(semitones) => vec![handle(
                (pitch_place(semitones), PITCH_AT),
                vec![Way::Right(width * PITCH)],
            )],
            Self::Fade { out, into, .. } => fades(out, into)
                .map(|end| handle(end, vec![Way::Right(width * FADE)]))
                .into(),
            Self::Ducking(depth) => vec![handle(
                (0.53, level_height(depth, DEEPEST)),
                vec![Way::Up(height * LEVEL)],
            )],
            Self::Censor(trim) => vec![handle(
                (0.5, level_height(trim, FAINTEST)),
                vec![Way::Up(height * LEVEL)],
            )],
            Self::Tone { .. } | Self::Dynamics(_) | Self::Steps(_) => Vec::new(),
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
            Self::NoiseGate { .. } | Self::Compressor { .. } | Self::Dynamics(_) => {
                for (level, words) in [(-20.0, "-20 dB"), (-40.0, "-40"), (-60.0, "-60")] {
                    marks.push(Mark::Height(share(level, FLOOR, 0.0), words));
                }
            }
            Self::Pause(_) => {
                marks.push(Mark::Below(0.21, "Open"));
                marks.push(Mark::Below(0.79, "Pause"));
            }
            Self::Times { .. } => marks.push(Mark::Until(1.0, "Not to scale")),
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
            Self::Cuts { .. } => {
                for ((from, to), [low, high]) in [
                    (LOW_CUT, ["20 Hz", "500 Hz"]),
                    (HIGH_CUT, ["1 kHz", "20 kHz"]),
                ] {
                    marks.push(Mark::Pitch(sound::place(from), low));
                    marks.push(Mark::Until(sound::place(to), high));
                }
            }
            Self::Pitch(_) => {
                for (semitones, words) in [(-OCTAVE, "-12"), (0.0, "0"), (OCTAVE, "+12")] {
                    marks.push(Mark::Below(pitch_place(semitones), words));
                }
            }
            Self::Fade { is_latching, .. } => {
                let words = if *is_latching {
                    ["First press", "Second press"]
                } else {
                    ["Press", "Release"]
                };
                for (at, words) in FADES.into_iter().zip(words) {
                    marks.push(Mark::Region(at, words));
                }
            }
            Self::Ducking(_) => {
                for (level, words) in [(0.0, "0 dB"), (-6.0, "-6"), (-12.0, "-12")] {
                    marks.push(Mark::Height(level_height(level, DEEPEST), words));
                }
                marks.push(Mark::Region(SPEAKING.0, "Voice"));
            }
            Self::Censor(_) => {
                for (level, words) in [(0.0, "0 dB"), (-12.0, "-12"), (-24.0, "-24")] {
                    marks.push(Mark::Height(level_height(level, FAINTEST), words));
                }
            }
            Self::Even { .. } | Self::Echo { .. } | Self::Reverb { .. } | Self::Steps(_) => {}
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
        let level = |level: f32| curves::without(level, offset.unwrap_or(0.0));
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

/// Around the large picture, inside its ground.
pub const PAD: Pixels = px(8.0);

/// The gains the picture of the equalizer goes to, in dB.
const GAINS: f64 = 15.0;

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
                    for (x, y) in [low, mid, high].map(band_point) {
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
            Picture::NoiseGate {
                threshold,
                range,
                hysteresis,
            } => {
                if !self.is_small {
                    // An open gate stays open down to here.
                    let height = |level| share(level, FLOOR, 0.0);
                    let closes = height(threshold - hysteresis * HYSTERESIS);
                    let (from, to) = (self.at(0.0, height(threshold)), self.at(1.0, closes));
                    let band = Bounds::from_corners(from, to);
                    window.paint_quad(fill(band, theme::faint(self.color, 0.12)));
                    let edge = [self.at(0.0, closes), to];
                    self.line(window, &edge, theme::faint(self.color, 0.5).into(), 1.0);
                }
                let gate = curves::Dynamics {
                    gate: Some((threshold, range)),
                    ..Default::default()
                };
                self.dynamics(window, live, Some(threshold), |level| gate.behind(level));
            }
            Picture::Compressor {
                threshold,
                ratio,
                gain,
            } => self.dynamics(window, live, Some(threshold), |level| {
                curves::compress(threshold, ratio, gain, level)
            }),
            Picture::Even {
                threshold,
                ratio,
                gain,
            } => {
                let place = |level: f64| share(level, FLOOR, LOUDEST);
                // What goes in comes out.
                self.rule(window, self.at(0.0, 0.0), self.at(1.0, place(0.0)));
                let points = [FLOOR, threshold, 0.0].map(|level| {
                    let behind = curves::compress(threshold, ratio, gain, level);
                    self.at(share(level, FLOOR, 0.0), place(behind))
                });
                self.shape(window, &points, 0.0);
            }
            Picture::Pause(range) => {
                let (open, closed) = (PAUSE.1, pause_height(range));
                self.shape(
                    window,
                    &[
                        self.at(0.0, open),
                        self.at(0.42, open),
                        self.at(0.58, closed),
                        self.at(1.0, closed),
                    ],
                    0.0,
                );
            }
            Picture::Times {
                attack,
                hold,
                release,
            } => {
                let (rest, begin) = if hold.is_some() {
                    (SHUT, 0.06)
                } else {
                    (OPEN, 0.08)
                };
                let mut points = vec![self.at(0.0, rest), self.at(begin, rest)];
                points.extend(times(attack, hold, release).map(|(x, y)| self.at(x, y)));
                points.push(self.at(1.0, rest));
                self.shape(window, &points, 0.0);
            }
            Picture::Exciter { low, high } => {
                self.pitch(&DECADES, live, window);
                for (side, end) in [(low, 0.0), (high, 1.0)] {
                    let edge = sound::place(side.0 as f32);
                    // The device tells no shape: a ramp that begins at the edge.
                    let (near, much) = harmonics(side, end);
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
            Picture::Dynamics(dynamics) => {
                let threshold = dynamics.compressor.map(|(threshold, ..)| threshold);
                self.dynamics(window, live, threshold, |level| dynamics.behind(level));
                if let Some((threshold, _)) = dynamics.gate.filter(|_| !self.is_small) {
                    let height = share(threshold, FLOOR, 0.0);
                    self.line(
                        window,
                        &[self.at(0.0, height), self.at(1.0, height)],
                        theme::faint(self.color, 0.5).into(),
                        1.0,
                    );
                }
            }
            Picture::Echo {
                level,
                delay,
                decay,
            } => {
                self.voice(window, (VOICE_AT, VOICE_AT + BAR), VOICE);
                for n in 1..=u8::MAX {
                    let (left, height) = repeat(level, delay, decay, n);
                    if left + BAR > 0.97 || height < 0.01 {
                        break;
                    }
                    // Fades as it gets quieter.
                    let alpha = 0.35 + 0.65 * (FADING * decay as f32).powi(i32::from(n) - 1);
                    let color = theme::faint(self.color, alpha);
                    self.block(window, (left, left + BAR), height, color);
                }
            }
            Picture::Reverb { level, size } => {
                self.voice(window, (VOICE_AT, VOICE_AT + BAR), VOICE);
                let long = ROOMS[size.min(ROOMS.len() - 1)];
                let points: Vec<_> = (0..POINTS)
                    .map(|i| {
                        let after = (1.0 - ROOM_AT) * i as f32 / (POINTS - 1) as f32;
                        let height = VOICE * level as f32 * (-3.0 * after / long).exp();
                        self.at(ROOM_AT + after, height)
                    })
                    .collect();
                self.shape(window, &points, 0.0);
            }
            Picture::Cuts { low, high } => {
                self.pitch(&[LOW_CUT.1, HIGH_CUT.0], None, window);
                let (low, high) = (cut_place(LOW_CUT, low), cut_place(HIGH_CUT, high));
                let half = SIDE / 2.0;
                let points = [
                    self.anywhere(low - half, 0.0),
                    self.anywhere(low + half, CUTS),
                    self.anywhere(high - half, CUTS),
                    self.anywhere(high + half, 0.0),
                ];
                // A side at the end of the pitch goes on beyond it.
                window.with_content_mask(Some(ContentMask { bounds: self.area }), |window| {
                    self.shape(window, &points, 0.0);
                });
            }
            Picture::Pitch(semitones) => self.semitones(window, semitones),
            Picture::Steps(lit) => {
                let step = 1.0 / LIGHTS as f32;
                for i in 0..LIGHTS {
                    let color = if i < lit {
                        self.color
                    } else {
                        theme::raised_pressed()
                    };
                    let left = i as f32 * step;
                    self.block(window, (left, left + step * 0.7), rising(i), color.into());
                }
            }
            Picture::Fade {
                out,
                into,
                keeps_microphone,
                ..
            } => {
                if keeps_microphone {
                    let color = theme::faint(theme::text(), 0.6);
                    let ends = [self.at(0.0, LOUD), self.at(1.0, LOUD)];
                    self.line(window, &ends, color.into(), 1.5);
                }
                let mut points = vec![self.at(0.0, LOUD)];
                for (from, (end, height)) in FADES.into_iter().zip(fades(out, into)) {
                    // The one before it is over: it begins at the other level.
                    points.push(self.at(from, LOUD + QUIET - height));
                    points.push(self.at(end, height));
                }
                points.push(self.at(1.0, LOUD));
                self.shape(window, &points, 0.0);
            }
            Picture::Ducking(depth) => {
                self.voice(window, SPEAKING, 0.08);
                let (as_is, ducked) = (LEVELS.1, level_height(depth, DEEPEST));
                self.shape(
                    window,
                    &[
                        self.at(0.0, as_is),
                        self.at(0.26, as_is),
                        self.at(0.34, ducked),
                        self.at(SPEAKING.1, ducked),
                        self.at(0.82, as_is),
                        self.at(1.0, as_is),
                    ],
                    0.0,
                );
            }
            Picture::Censor(trim) => {
                self.voice(window, (0.04, 0.33), 0.3);
                self.voice(window, (0.67, 0.96), 0.3);
                let height = level_height(trim, FAINTEST);
                self.block(window, (0.35, 0.65), height, self.color.into());
            }
        }
    }

    /// A scale of semitones, and the way from 0 to one of them.
    fn semitones(&self, window: &mut Window, semitones: f64) {
        self.rule(
            window,
            self.at(PITCHES.0, PITCH_AT),
            self.at(PITCHES.1, PITCH_AT),
        );
        if !self.is_small {
            let last = OCTAVE as i32;
            for tick in -last..=last {
                let x = pitch_place(f64::from(tick));
                let half = if tick % last == 0 { TICK } else { 0.05 };
                self.rule(
                    window,
                    self.at(x, PITCH_AT + half),
                    self.at(x, PITCH_AT - half),
                );
            }
        }
        let to = self.at(pitch_place(semitones), PITCH_AT);
        let from = self.at(pitch_place(0.0), PITCH_AT);
        let width = if self.is_small { 3.0 } else { 6.0 };
        self.line(window, &[from, to], self.color, width);
        if self.is_small {
            self.dot(window, to);
        }
    }

    /// A surface from the ground up, between two places.
    fn block(&self, window: &mut Window, (left, right): (f32, f32), top: f32, color: Hsla) {
        let area = Bounds::from_corners(self.at(left, top), self.at(right, 0.0));
        let corner = px(if self.is_small { 1.0 } else { 3.0 }).min(area.size.height / 2.0);
        window.paint_quad(fill(area, color).corner_radii(Corners {
            top_left: corner,
            top_right: corner,
            ..Default::default()
        }));
    }

    /// The voice as it is, which has no color of its own.
    fn voice(&self, window: &mut Window, sides: (f32, f32), top: f32) {
        self.block(window, sides, top, theme::faint(theme::text(), 0.35));
    }

    /// A point of the picture; both numbers go from 0 to 1, up is 1.
    fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        self.anywhere(x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))
    }

    /// Like `at`, also beyond the ends.
    fn anywhere(&self, x: f32, y: f32) -> Point<Pixels> {
        let Bounds { origin, size } = self.area;
        point(
            origin.x + size.width * x,
            origin.y + size.height * (1.0 - y),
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
    /// it as a line. Without sound only the threshold. The small picture is the
    /// level after it for each level before.
    fn dynamics(
        &self,
        window: &mut Window,
        live: Option<&Live>,
        threshold: Option<f64>,
        after: impl Fn(f64) -> f64,
    ) {
        let place = |level: f64| share(level, FLOOR, 0.0);
        if self.is_small {
            let points: Vec<_> = (0..POINTS)
                .map(|i| {
                    let x = i as f64 / (POINTS - 1) as f64;
                    self.at(x as f32, place(after(FLOOR * (1.0 - x))))
                })
                .collect();
            self.shape(window, &points, 0.0);
            return;
        }
        let threshold = threshold.map(place);
        let line = |window: &mut Window| {
            if let Some(height) = threshold {
                let ends = [self.at(0.0, height), self.at(1.0, height)];
                self.stroke(window, &ends, self.color);
            }
        };
        let Some(live) = live else {
            line(window);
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
        if let Some(height) = threshold.filter(|_| live.is_heard) {
            let above = Bounds::from_corners(self.at(0.0, 1.0), self.at(1.0, height));
            self.lit_inside(window, above, &before);
        }
        line(window);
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
        // The large picture has a point there.
        if self.is_small {
            self.dot(window, middle);
        }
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
    /// Like `Pitch`, but ends there.
    Until(f32, &'static str),
    /// In the middle below its place.
    Below(f32, &'static str),
    /// Where a part of the pitch begins. At the top: the high-pass filter takes
    /// the curve down to the lower edge.
    Region(f32, &'static str),
    Height(f32, &'static str),
    /// At the lower corners.
    Ends(&'static str, &'static str),
}

/// The height of one of `LIGHTS`, counted from 0. The last is as high as it gets.
pub fn rising(light: usize) -> f32 {
    0.3 + 0.7 * light as f32 / (LIGHTS - 1) as f32
}

/// Where `value` is between two others, from 0 to 1.
pub fn share(value: f64, min: f64, max: f64) -> f32 {
    ((value - min) / (max - min)) as f32
}

fn level_share(level: f32) -> f32 {
    1.0 - level / SILENCE
}

/// A level in the color of a source: the ground of a track, filled up to `level`, and a
/// line at `top`, the highest of the last moment. Without a level it is only an outline.
pub fn level_bar(level: Option<(f32, f32)>, color: Rgba) -> impl IntoElement {
    /// The lowest level of the bar.
    const LOW: f32 = -60.0;
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let round = px(3.0);
            let Some((level, top)) = level else {
                let edge = outline(bounds, theme::unlit(), BorderStyle::Solid);
                window.paint_quad(edge.corner_radii(round));
                return;
            };
            window.paint_quad(quad(
                bounds,
                round,
                theme::groove(),
                px(1.0),
                theme::line(),
                BorderStyle::Solid,
            ));
            let inner = bounds.inset(px(1.0));
            let height = |level: f32| {
                let share = (1.0 - level / LOW).clamp(0.0, 1.0);
                inner.bottom() - inner.size.height * share
            };
            let zones = [
                (LOW, -12.0, color, px(2.0)),
                (-12.0, -3.0, theme::warning(), px(0.0)),
                (-3.0, 0.0, theme::alarm(), px(0.0)),
            ];
            for (from, to, color, round) in zones {
                if level > from {
                    let area = Bounds::from_corners(
                        point(inner.left(), height(level.min(to))),
                        point(inner.right(), height(from)),
                    );
                    window.paint_quad(fill(area, color).corner_radii(Corners {
                        bottom_left: round,
                        bottom_right: round,
                        ..Corners::default()
                    }));
                }
            }
            let zone = zones.iter().rfind(|(from, ..)| top > *from);
            if let Some((_, _, color, _)) = zone {
                let thick = px(2.0);
                let at = height(top).min(inner.bottom() - thick);
                let line = Bounds::new(point(inner.left(), at), size(inner.size.width, thick));
                window.paint_quad(fill(line, *color));
            }
        },
    )
    .size_full()
}
