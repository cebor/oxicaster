//! What the effects do to a sound, computed from their settings.
//!
//! The Streamer X tells nothing about its filters beyond their settings. The
//! formulas are the usual ones, so the curves are close to what it does, but not
//! measured. Levels are in dB.

use std::f64::consts::TAU;

const RATE: f64 = 48_000.0;

/// The widths of the bands of the equalizer, which no app offers to change. The
/// dumps have `eqLowQ`, `eqMidQ` and `eqHighQ` at 0.0202, 0.0404 and 0.0202; the
/// scale from 0.1 to 10 is from AccessCaster 1dd8fe8 (`desk_labels.py`), for a
/// Pro II.
const LOW_Q: f64 = 0.3;
const MID_Q: f64 = 0.5;
const HIGH_Q: f64 = 0.3;

/// The gain of a high-pass filter with a slope in dB per octave.
pub fn high_pass(cutoff: f64, slope: f64, frequency: f64) -> f64 {
    let order = slope / 6.0;
    -10.0 * (1.0 + (cutoff / frequency).powf(2.0 * order)).log10()
}

/// A band of the equalizer: its frequency and its gain.
pub type Band = (f64, f64);

/// The gain of the equalizer: a shelf for the lows and two bells.
pub fn equalizer(low: Band, mid: Band, high: Band, frequency: f64) -> f64 {
    shelf(low, LOW_Q, frequency) + bell(mid, MID_Q, frequency) + bell(high, HIGH_Q, frequency)
}

/// Source of both filters: Robert Bristow-Johnson, Audio EQ Cookbook.
fn shelf((corner, gain): Band, q: f64, frequency: f64) -> f64 {
    let a = 10_f64.powf(gain / 40.0);
    let (sin, cos) = (TAU * corner / RATE).sin_cos();
    let slope = 2.0 * a.sqrt() * sin / (2.0 * q);
    response(
        [
            a * ((a + 1.0) - (a - 1.0) * cos + slope),
            2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
            a * ((a + 1.0) - (a - 1.0) * cos - slope),
        ],
        [
            (a + 1.0) + (a - 1.0) * cos + slope,
            -2.0 * ((a - 1.0) + (a + 1.0) * cos),
            (a + 1.0) + (a - 1.0) * cos - slope,
        ],
        frequency,
    )
}

fn bell((center, gain): Band, q: f64, frequency: f64) -> f64 {
    let a = 10_f64.powf(gain / 40.0);
    let (sin, cos) = (TAU * center / RATE).sin_cos();
    let width = sin / (2.0 * q);
    response(
        [1.0 + width * a, -2.0 * cos, 1.0 - width * a],
        [1.0 + width / a, -2.0 * cos, 1.0 - width / a],
        frequency,
    )
}

/// The gain of a filter with these coefficients at a frequency.
fn response(b: [f64; 3], a: [f64; 3], frequency: f64) -> f64 {
    let turn = TAU * frequency / RATE;
    let size = |c: [f64; 3]| {
        let real = c[0] + c[1] * turn.cos() + c[2] * (2.0 * turn).cos();
        let imaginary = c[1] * turn.sin() + c[2] * (2.0 * turn).sin();
        real.hypot(imaginary)
    };
    20.0 * (size(b) / size(a)).log10()
}

/// The level behind a compressor for a level before it.
pub fn compress(threshold: f64, ratio: f64, gain: f64, level: f64) -> f64 {
    let over = (level - threshold).max(0.0);
    level - over + over / ratio + gain
}

/// What a compressor takes away, estimated from the level behind it.
pub fn reduction(threshold: f64, ratio: f64, gain: f64, behind: f64) -> f64 {
    let over = (behind - gain - threshold).max(0.0);
    over * (ratio - 1.0)
}

/// The level before a compressor, estimated from the one behind it.
pub fn before_compressor(threshold: f64, ratio: f64, gain: f64, behind: f64) -> f64 {
    behind - gain + reduction(threshold, ratio, gain, behind)
}

/// The level behind a noise gate that has come to rest. `range` is negative.
pub fn gate(threshold: f64, range: f64, level: f64) -> f64 {
    if level < threshold {
        level + range
    } else {
        level
    }
}

/// The level before a noise gate, estimated from the one behind it.
pub fn before_gate(threshold: f64, range: f64, behind: f64) -> f64 {
    if behind < threshold {
        // Louder than the threshold, it would have opened the gate.
        (behind - range).min(threshold)
    } else {
        behind
    }
}

/// What a mix level adds to the sound, in dB. Source: OpenStentor d3a26ac,
/// `values.md` 4.1, measured on a Pro II; not confirmed on a Streamer X.
pub fn mix_level(position: f64) -> f64 {
    const POINTS: [(f64, f64); 24] = [
        (0.01, -59.0),
        (0.05, -54.0),
        (0.10, -48.0),
        (0.15, -36.0),
        (0.20, -24.0),
        (0.25, -21.0),
        (0.30, -18.0),
        (0.35, -15.0),
        (0.40, -12.0),
        (0.45, -9.0),
        (0.50, -6.0),
        (0.55, -4.5),
        (0.60, -3.0),
        (0.61, -2.5),
        (0.62, -2.0),
        (0.63, -1.5),
        (0.65, -0.5),
        (0.66, 0.0),
        (0.74, 0.0),
        (0.80, 1.5),
        (0.85, 2.25),
        (0.90, 3.0),
        (0.95, 4.5),
        (1.00, 6.0),
    ];
    let after = POINTS.partition_point(|(at, _)| *at < position);
    match (after.checked_sub(1).map(|i| POINTS[i]), POINTS.get(after)) {
        (Some((from, low)), Some((to, high))) => {
            low + (high - low) * (position - from) / (to - from)
        }
        (None, _) => POINTS[0].1,
        (Some((_, highest)), None) => highest,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 0.1, "{a} is not {b}");
    }

    #[test]
    fn filters_have_their_gain_where_they_are_set() {
        near(high_pass(100.0, 12.0, 100.0), -3.0);
        near(high_pass(100.0, 12.0, 50.0), -12.3);
        near(high_pass(100.0, 24.0, 5000.0), 0.0);
        let flat = |at| (at, 0.0);
        near(
            equalizer(flat(100.0), (400.0, 6.0), flat(9000.0), 400.0),
            6.0,
        );
        near(
            equalizer((100.0, -9.0), flat(400.0), flat(9000.0), 1.0),
            -9.0,
        );
        near(
            equalizer((100.0, -9.0), flat(400.0), flat(9000.0), 100.0),
            -4.5,
        );
        near(
            equalizer((100.0, -9.0), flat(400.0), flat(9000.0), 20_000.0),
            0.0,
        );
        near(
            equalizer(flat(100.0), flat(400.0), (9000.0, 12.0), 9000.0),
            12.0,
        );
    }

    #[test]
    fn the_reduction_is_what_the_compressor_took() {
        for level in [-50.0, -20.0, -8.0, 0.0] {
            let behind = compress(-20.0, 3.0, 2.0, level);
            near(reduction(-20.0, 3.0, 2.0, behind), level + 2.0 - behind);
        }
    }

    #[test]
    fn the_level_before_the_gate_is_the_one_that_went_in() {
        for level in [-80.0, -50.0, -40.0, -10.0] {
            let behind = gate(-40.0, -16.0, level);
            near(before_gate(-40.0, -16.0, behind), level);
        }
        // On its way from open to closed.
        near(before_gate(-40.0, -16.0, -45.0), -40.0);
    }

    #[test]
    fn the_level_before_gate_and_compressor_is_the_one_that_went_in() {
        for level in [-80.0, -50.0, -30.0, -10.0] {
            let behind = compress(-20.0, 2.0, 2.0, gate(-45.0, -16.0, level));
            let between = before_compressor(-20.0, 2.0, 2.0, behind);
            near(before_gate(-45.0, -16.0, between), level);
        }
    }

    #[test]
    fn mix_levels_follow_the_table() {
        near(mix_level(0.71), 0.0);
        near(mix_level(0.0), -59.0);
        near(mix_level(0.425), -10.5);
        near(mix_level(1.0), 6.0);
    }
}
