//! Motor faders: what the hand does not move travels to its new place.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{Rgba, Window, ease_out_quint};

use super::theme;
use crate::settings::Source;

const TRAVEL: Duration = Duration::from_millis(320);

/// How long the highest level stays marked.
pub const HOLD: Duration = Duration::from_secs(1);

/// Shorter ways than this are not worth a journey: the steps of a hand.
const STEP: f64 = 0.03;

struct Motor {
    from: f64,
    to: f64,
    start: Instant,
}

impl Motor {
    fn now(&self) -> f64 {
        self.from + (self.to - self.from) * travelled(self.start)
    }
}

/// Which part of the way is done after a start.
fn travelled(start: Instant) -> f64 {
    let part = start.elapsed().as_secs_f32() / TRAVEL.as_secs_f32();
    f64::from(ease_out_quint()(part.min(1.0)))
}

/// The places in the window that show a position, each with a motor.
#[derive(Default)]
pub struct Motors {
    motors: RefCell<HashMap<String, Motor>>,
}

impl Motors {
    /// Where the fader at `place` is drawn, on its way to `to`, both from 0 to 1.
    /// One that is held is there.
    pub fn drive(&self, place: String, to: f64, is_held: bool, window: &Window) -> f64 {
        let mut motors = self.motors.borrow_mut();
        let motor = motors.entry(place).or_insert_with(|| Motor {
            from: to,
            to,
            start: Instant::now(),
        });
        if motor.to != to {
            let from = motor.now();
            *motor = Motor {
                from: if is_held || (from - to).abs() <= STEP {
                    to
                } else {
                    from
                },
                to,
                start: Instant::now(),
            };
        }
        if motor.from != motor.to && motor.start.elapsed() < TRAVEL {
            window.request_animation_frame();
        }
        motor.now()
    }
}

/// The highest levels of the last moment, by the places that show them.
#[derive(Default)]
pub struct Tops {
    tops: RefCell<HashMap<String, (f32, Instant)>>,
}

impl Tops {
    /// The mark above `level`, which stays for `HOLD` and is then at the level again.
    pub fn hold(&self, place: &str, level: f32) -> f32 {
        let mut tops = self.tops.borrow_mut();
        match tops.get_mut(place) {
            Some((top, since)) if level < *top && since.elapsed() < HOLD => *top,
            Some(known) => {
                *known = (level, Instant::now());
                level
            }
            None => {
                tops.insert(place.to_owned(), (level, Instant::now()));
                level
            }
        }
    }
}

/// The microphone whose faders are shown.
pub struct Chosen {
    pub source: Source,
    before: Source,
    since: Instant,
}

impl Chosen {
    pub fn new(source: Source) -> Self {
        Self {
            source,
            before: source,
            since: Instant::now(),
        }
    }

    pub fn change(&mut self, source: Source) {
        if source != self.source {
            *self = Self {
                source,
                before: self.source,
                since: Instant::now(),
            };
        }
    }

    /// Its color, which changes along with the faders.
    pub fn color(&self, window: &Window) -> Rgba {
        if self.before != self.source && self.since.elapsed() < TRAVEL {
            window.request_animation_frame();
        }
        theme::around(
            theme::source(self.before),
            theme::source(self.source),
            travelled(self.since) as f32,
        )
    }
}
