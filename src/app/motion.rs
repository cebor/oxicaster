//! Motor faders: what the hand does not move travels to its new place.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{Rgba, Window, ease_out_quint};

use super::theme;
use crate::settings::Source;

const TRAVEL: Duration = Duration::from_millis(320);

/// How long the highest level stays marked before its mark falls.
pub const HOLD: Duration = Duration::from_secs(1);

/// How much faster the mark falls with each second, in dB per second: like something
/// that was let go.
const PULL: f32 = 100.0;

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

/// Which part of its way something has done that started then, from 0 to 1.
pub fn journey(start: Instant, window: &Window) -> f32 {
    if start.elapsed() < TRAVEL {
        window.request_animation_frame();
    }
    travelled(start) as f32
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

/// The highest level of the last moment.
struct Top {
    level: f32,
    since: Instant,
    /// The level below it when it was drawn last.
    ground: f32,
    /// Whether its mark has fallen onto the level, and goes down with it.
    has_landed: bool,
}

impl Top {
    /// How long its mark has been falling.
    fn falling(&self, now: Instant) -> Duration {
        now.duration_since(self.since).saturating_sub(HOLD)
    }

    /// Where its mark is above `level` now.
    fn take(&mut self, level: f32, now: Instant) -> f32 {
        let is_louder = level > self.ground;
        self.ground = level;
        let falling = self.falling(now);
        if !self.has_landed {
            let mark = self.level - PULL / 2.0 * falling.as_secs_f32().powi(2);
            if mark > level {
                return mark;
            }
            self.has_landed = true;
        }
        // As loud as the mark that still waits: it waits from now on.
        if is_louder || falling.is_zero() {
            *self = Self::new(level, now);
        }
        level
    }

    fn new(level: f32, now: Instant) -> Self {
        Self {
            level,
            since: now,
            ground: level,
            has_landed: false,
        }
    }
}

/// The highest levels of the last moment, by the places that show them.
#[derive(Default)]
pub struct Tops {
    tops: RefCell<HashMap<String, Top>>,
}

impl Tops {
    /// The mark above `level`: it stays for `HOLD` and then falls onto the level.
    pub fn mark(&self, place: &str, level: f32, window: &Window) -> f32 {
        let now = Instant::now();
        let mut tops = self.tops.borrow_mut();
        let top = tops
            .entry(place.to_owned())
            .or_insert_with(|| Top::new(level, now));
        let mark = top.take(level, now);
        if mark > level && !top.falling(now).is_zero() {
            window.request_animation_frame();
        }
        mark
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_waits_and_then_falls_faster_and_faster_onto_the_level() {
        let start = Instant::now();
        let at = |ms: u16| start + Duration::from_millis(ms.into());
        let mut top = Top::new(-20.0, start);
        // Drawn twice at its highest.
        assert_eq!(top.take(-10.0, start), -10.0);
        assert_eq!(top.take(-10.0, start), -10.0);
        let (mut before, mut way) = (-10.0, 0.0);
        for i in 1..=80_u16 {
            let mark = top.take(-40.0, at(i * 20));
            if i <= 50 {
                assert_eq!(mark, -10.0);
            } else if mark > -40.0 {
                assert!(before - mark > way, "{before} to {mark}");
            }
            way = before - mark;
            before = mark;
        }
        assert_eq!(top.take(-40.0, at(2000)), -40.0);
        // A louder moment takes it along, and it waits again.
        assert_eq!(top.take(-20.0, at(2020)), -20.0);
        assert_eq!(top.take(-50.0, at(2900)), -20.0);
    }

    #[test]
    fn a_mark_that_lands_on_a_falling_level_goes_down_with_it() {
        let start = Instant::now();
        let mut top = Top::new(-10.0, start);
        // Slowly enough for the mark to catch up.
        for i in 1..=300_u16 {
            let level = -10.0 - 0.2 * f32::from(i);
            let mark = top.take(level, start + Duration::from_millis(u64::from(i) * 20));
            if i > 100 {
                assert_eq!(mark, level);
            }
        }
    }
}
