//! What the stream mix sounds like now, for the live displays.
//!
//! The control interface reports no levels: 37 minutes of USB recording had
//! none, and OpenStentor d3a26ac found the same on a Pro II. So this listens to
//! the stream mix, which the computer receives from the Streamer X as a
//! microphone, through PipeWire. Nothing of it is kept.

use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};
use realfft::{RealFftPlanner, RealToComplex};
use rustix::event::{PollFd, PollFlags, poll};

const RATE: usize = 48_000;
const CHANNELS: usize = 2;

/// New samples in each `Frame`: 30 frames a second.
const HOP: usize = RATE / 30;

/// Samples the spectrum is computed from.
const WINDOW: usize = 4096;

/// How fast a display falls after a loud moment, in dB per frame.
const FALL: f32 = 1.0;

/// The level of silence in dBFS.
pub const SILENCE: f32 = -90.0;

/// How many levels the displays look back: 5 seconds.
pub const HISTORY: usize = 150;

pub const BANDS: usize = 72;
pub const LOWEST: f32 = 20.0;
pub const HIGHEST: f32 = 20_000.0;

/// All levels in dBFS, from `SILENCE` to 0.
#[derive(Clone, PartialEq)]
pub struct Frame {
    /// The peaks of left and right.
    pub peaks: [f32; CHANNELS],
    /// The mean power of both sides.
    pub level: f32,
    /// The spectrum, from `LOWEST` to `HIGHEST` in equal steps of pitch.
    pub bands: [f32; BANDS],
}

impl Frame {
    const SILENT: Self = Self {
        peaks: [SILENCE; CHANNELS],
        level: SILENCE,
        bands: [SILENCE; BANDS],
    };

    /// The loudest band above `frequency`.
    pub fn above(&self, frequency: f32) -> f32 {
        let from = (place(frequency) * (BANDS - 1) as f32).max(0.0) as usize;
        self.bands[from.min(BANDS - 1)..]
            .iter()
            .copied()
            .fold(SILENCE, f32::max)
    }
}

/// Where a frequency is on the scale of pitch: 0 is `LOWEST`, 1 is `HIGHEST`.
pub fn place(frequency: f32) -> f32 {
    (frequency / LOWEST).ln() / (HIGHEST / LOWEST).ln()
}

/// The frequency at a place, the inverse of `place`.
pub fn frequency(place: f32) -> f32 {
    LOWEST * (HIGHEST / LOWEST).powf(place)
}

#[derive(Clone)]
pub enum Feed {
    /// The microphone PipeWire has for the Streamer X. The path is the socket of
    /// another PipeWire than that of the user.
    StreamerX(Option<PathBuf>),
    /// Stereo samples as little-endian f32 at 48 kHz, played in a loop.
    File(PathBuf),
}

pub enum Error {
    /// PipeWire's command line tools do not run.
    Tools(&'static str, io::Error),
    NotFound,
    Ended,
    Read(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tools(tool, e) => write!(f, "{tool} of PipeWire does not run: {e}"),
            Self::NotFound => f.write_str("PipeWire has no microphone of the Streamer X"),
            Self::Ended => f.write_str("the sound from PipeWire ended"),
            Self::Read(e) => write!(f, "the sound cannot be read: {e}"),
        }
    }
}

/// Listens on a thread of its own until the receiver is dropped. An error is the
/// last message.
pub fn listen(feed: Feed) -> Receiver<Result<Frame, Error>> {
    // Whoever draws too slowly misses frames instead of falling behind.
    let (sender, frames) = async_channel::bounded(2);
    thread::spawn(move || {
        if let Err(e) = run(&feed, &sender) {
            drop(sender.send_blocking(Err(e)));
        }
    });
    frames
}

fn run(feed: &Feed, frames: &Sender<Result<Frame, Error>>) -> Result<(), Error> {
    match feed {
        Feed::StreamerX(pipewire) => {
            let pipewire = pipewire.as_deref();
            let mut recorder = Recorder(record(&find(pipewire)?, pipewire)?);
            let sound = recorder.0.stdout.take().ok_or(Error::Ended)?;
            analyze(sound.into(), None, frames)
        }
        Feed::File(path) => {
            let samples = std::fs::read(path).map_err(Error::Read)?;
            if samples.len() < HOP * CHANNELS * size_of::<f32>() {
                return Err(Error::Ended);
            }
            let (read, mut write) = io::pipe().map_err(Error::Read)?;
            // Ends when the other side of the pipe is closed.
            thread::spawn(move || while io::Write::write_all(&mut write, &samples).is_ok() {});
            let pace = Duration::from_secs(1) * HOP as u32 / RATE as u32;
            analyze(read.into(), Some(pace), frames)
        }
    }
}

/// Ends the recording with the thread.
struct Recorder(Child);

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A command line tool of PipeWire, connected to the one with this socket.
fn tool(name: &str, pipewire: Option<&Path>) -> Command {
    let mut command = Command::new(name);
    if let Some(socket) = pipewire {
        command.env("PIPEWIRE_REMOTE", socket);
    }
    command
}

/// The name of the microphone PipeWire has for the Streamer X. Its video
/// capture is another USB device with a microphone of its own.
fn find(pipewire: Option<&Path>) -> Result<String, Error> {
    let output = tool("pw-dump", pipewire)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| Error::Tools("pw-dump", e))?;
    let objects: Vec<serde_json::Value> =
        serde_json::from_slice(&output.stdout).map_err(|e| Error::Tools("pw-dump", e.into()))?;
    let props = |object: &serde_json::Value| object["info"]["props"].clone();
    let device = objects
        .iter()
        .find(|object| {
            let props = props(object);
            props["media.class"] == "Audio/Device"
                && props["device.vendor.id"] == "0x19f7"
                && props["device.product.id"] == "0x0038"
        })
        .ok_or(Error::NotFound)?;
    objects
        .iter()
        .map(props)
        .find(|props| props["media.class"] == "Audio/Source" && props["device.id"] == device["id"])
        .and_then(|props| Some(props["node.name"].as_str()?.to_owned()))
        .ok_or(Error::NotFound)
}

fn record(node: &str, pipewire: Option<&Path>) -> Result<Child, Error> {
    // Without --raw, the pw-cat of PipeWire 1.4 writes a header first. That of
    // 1.0 does not know the option and writes none.
    let help = Command::new("pw-cat")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Error::Tools("pw-cat", e))?;
    let raw = String::from_utf8_lossy(&help.stdout).contains("--raw");
    tool("pw-cat", pipewire)
        .args(["--record", "--format", "f32"])
        .args(raw.then_some("--raw"))
        .args(["--rate", &RATE.to_string()])
        .args(["--channels", &CHANNELS.to_string()])
        // Without --latency: with it, PipeWire computes the sound of others in other steps
        // too while this runs. Before 1.2.7, such a change can leave a program silent for
        // good.
        .args(["--target", node])
        // Never another microphone when this one is gone. WirePlumber 0.4 knows
        // only the second, which counts once the recording runs.
        .args([
            "--properties",
            // Some programs list recordings as well, by their description.
            "{ node.name = oxicaster node.description = oxicaster node.dont-fallback = true \
             node.dont-reconnect = true }",
        ])
        .arg("-")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| Error::Tools("pw-cat", e))
}

/// Makes frames of the sound until nobody takes them any more. `pace` is the
/// time between two frames when the sound itself does not take that time.
fn analyze(
    sound: std::os::fd::OwnedFd,
    pace: Option<Duration>,
    frames: &Sender<Result<Frame, Error>>,
) -> Result<(), Error> {
    let mut sound = File::from(sound);
    let mut analyzer = Analyzer::new();
    let mut bytes = vec![0; HOP * CHANNELS * size_of::<f32>()];
    let mut filled = 0;
    let mut next = Instant::now();
    let mut last = Frame::SILENT;
    let mut silent = 0;
    while !frames.is_closed() {
        let mut waiting = [PollFd::new(&sound, PollFlags::IN)];
        let timeout = rustix::event::Timespec {
            tv_sec: 1,
            tv_nsec: 0,
        };
        match poll(&mut waiting, Some(&timeout)) {
            Ok(0) | Err(rustix::io::Errno::INTR) => continue,
            Ok(_) => {}
            Err(e) => return Err(Error::Read(e.into())),
        }
        match sound.read(&mut bytes[filled..]) {
            Ok(0) => return Err(Error::Ended),
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Error::Read(e)),
        }
        if filled < bytes.len() {
            continue;
        }
        filled = 0;
        if let Some(pace) = pace {
            next += pace;
            thread::sleep(next.saturating_duration_since(Instant::now()));
        }
        last = analyzer.next(&bytes, &last);
        // Silence is told until it is all the displays look back to.
        if last != Frame::SILENT {
            silent = 0;
        } else if silent == HISTORY {
            continue;
        }
        if frames.try_send(Ok(last.clone())).is_ok() {
            silent += 1;
        }
    }
    Ok(())
}

struct Analyzer {
    fft: Arc<dyn RealToComplex<f32>>,
    shape: Vec<f32>,
    /// The newest samples, both sides together.
    recent: Vec<f32>,
}

impl Analyzer {
    fn new() -> Self {
        let shape = (0..WINDOW)
            .map(|i| {
                let turn = std::f32::consts::TAU * i as f32 / WINDOW as f32;
                0.5 - 0.5 * turn.cos()
            })
            .collect();
        Self {
            fft: RealFftPlanner::new().plan_fft_forward(WINDOW),
            shape,
            recent: vec![0.0; WINDOW],
        }
    }

    fn next(&mut self, bytes: &[u8], last: &Frame) -> Frame {
        let mut peaks = [0.0_f32; CHANNELS];
        let mut power = 0.0;
        self.recent.drain(..HOP);
        let (samples, _) = bytes.as_chunks::<4>();
        for pair in samples.as_chunks::<CHANNELS>().0 {
            let pair = [f32::from_le_bytes(pair[0]), f32::from_le_bytes(pair[1])];
            for (peak, sample) in peaks.iter_mut().zip(pair) {
                *peak = peak.max(sample.abs());
                power += sample * sample;
            }
            self.recent.push(f32::midpoint(pair[0], pair[1]));
        }
        let mut windowed: Vec<f32> = self
            .recent
            .iter()
            .zip(&self.shape)
            .map(|(sample, shape)| sample * shape)
            .collect();
        let mut spectrum = self.fft.make_output_vec();
        // Fails only when the lengths differ.
        let _ = self.fft.process(&mut windowed, &mut spectrum);
        // A full sine reads 0 dBFS: half of it is at negative frequencies, and
        // the window halves the rest.
        let sizes: Vec<f32> = spectrum
            .iter()
            .map(|bin| bin.norm() * 4.0 / WINDOW as f32)
            .collect();
        let mut bands = [SILENCE; BANDS];
        for (i, band) in bands.iter_mut().enumerate() {
            let edge = |at: f32| frequency(at / (BANDS - 1) as f32) * WINDOW as f32 / RATE as f32;
            let (from, to) = (edge(i as f32 - 0.5), edge(i as f32 + 0.5));
            // Low bands are narrower than a bin and lie between two.
            let between = |at: f32| {
                let low = at.floor();
                let part = at - low;
                let bin = |i: f32| sizes.get(i as usize).copied().unwrap_or(0.0);
                bin(low) * (1.0 - part) + bin(low + 1.0) * part
            };
            let inside = (from.ceil() as usize..=to.floor() as usize)
                .filter_map(|bin| sizes.get(bin).copied())
                .fold(0.0, f32::max);
            *band = falling(inside.max(between(f32::midpoint(from, to))), last.bands[i]);
        }
        Frame {
            peaks: std::array::from_fn(|side| falling(peaks[side], last.peaks[side])),
            // Not slowed down: the effects react faster than an eye.
            level: decibels((power / (HOP * CHANNELS) as f32).sqrt()),
            bands,
        }
    }
}

/// The level of a display for a new peak, which falls slowly.
pub fn falling(peak: f32, before: f32) -> f32 {
    decibels(peak).max(before - FALL).max(SILENCE)
}

fn decibels(size: f32) -> f32 {
    // Not a number, which a broken stream may contain, is silence.
    (20.0 * size.log10()).clamp(SILENCE, 0.0).max(SILENCE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(frequency: f32, size: f32) -> Vec<u8> {
        (0..HOP * 4)
            .flat_map(|i| {
                let turn = std::f32::consts::TAU * frequency * i as f32 / RATE as f32;
                let sample = (size * turn.sin()).to_le_bytes();
                [sample, sample].concat()
            })
            .collect()
    }

    fn last_frame(sound: &[u8]) -> Frame {
        let mut analyzer = Analyzer::new();
        sound
            .as_chunks::<{ HOP * CHANNELS * 4 }>()
            .0
            .iter()
            .fold(Frame::SILENT, |last, hop| analyzer.next(hop, &last))
    }

    #[test]
    fn a_sine_reads_its_level_at_its_frequency() {
        for tone in [100.0, 1000.0, 7900.0] {
            let frame = last_frame(&sine(tone, 0.5));
            assert!((frame.peaks[0] + 6.0).abs() < 0.2, "{}", frame.peaks[0]);
            assert!((frame.level + 9.0).abs() < 0.2, "{}", frame.level);
            let loudest = (0..BANDS)
                .max_by(|a, b| frame.bands[*a].total_cmp(&frame.bands[*b]))
                .unwrap();
            let expected = place(tone) * (BANDS - 1) as f32;
            assert!(
                (loudest as f32 - expected).abs() <= 1.0,
                "{tone}: {loudest}"
            );
            assert!((frame.bands[loudest] + 6.0).abs() < 1.5);
        }
    }

    #[test]
    fn broken_samples_are_silence() {
        let sound = [f32::NAN.to_le_bytes(); HOP * CHANNELS].concat();
        assert!(last_frame(&sound) == Frame::SILENT);
    }
}
