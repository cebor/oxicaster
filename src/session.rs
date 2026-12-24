//! A session with the device: the handshake, one dump, then every change.
//!
//! Source of the framing and the name reply: OpenStentor d3a26ac
//! (`crates/protocol/src/usb.rs`), from a RØDECaster Pro II. Our own dumps of
//! 2026-12-23 confirm the framing on a Streamer X; it never sent the name.

use std::fmt;
use std::fs::File;
use std::io::{self, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use serde::ser::{Serialize, SerializeMap, Serializer};

use crate::device::{Device, OpenError, Source, Writer, is_unplugged};
use crate::state::{Message, Node};

/// What to know about closing a session.
pub const FREEZE_HINT: &str = "After oxicaster is closed, the Streamer X may stop reacting to its \
     controls. If it does, unplug it and plug it in again.";

/// The dump of a Pro II is about 140 KB (rodey bc3e70a).
const MAX_MESSAGE: usize = 4 * 1024 * 1024;

/// Longest silence of the device while it owes an answer or the rest of a message.
const SILENCE: Duration = Duration::from_secs(3);

/// Longest time a dump may take in all.
const DUMP: Duration = Duration::from_secs(10);

pub enum Event {
    Name(String),
    Message(Message),
    /// A message that could not be read, and why. The state tree may be out of step.
    Unreadable(String),
}

#[derive(Debug)]
pub enum Error {
    Open(OpenError),
    Unplugged,
    Read(io::Error),
    /// The raw reports could not be saved.
    Save(io::Error),
    NoAnswer,
    Incomplete(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open(e) => e.fmt(f),
            Self::Unplugged => f.write_str("The Streamer X was unplugged."),
            Self::Read(e) => write!(f, "Cannot read from the device: {e}"),
            Self::Save(e) => write!(f, "Cannot save the raw reports: {e}"),
            Self::NoAnswer => f.write_str("The Streamer X did not answer."),
            Self::Incomplete(why) => write!(f, "The dump is incomplete: {why}."),
        }
    }
}

/// The state of the device at the start of a session.
pub struct Dump {
    pub device: Option<String>,
    pub state: Node,
}

impl Serialize for Dump {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("device", &self.device)?;
        map.serialize_entry("state", &self.state)?;
        map.end()
    }
}

pub struct Session {
    reports: Receiver<io::Result<Vec<u8>>>,
    message: Assembler,
    raw: Option<File>,
    last_report: Option<Instant>,
}

impl Session {
    /// Opens the device and reads it without pause on a thread of its own, for
    /// as long as the session is kept. Keep it while the device is plugged in:
    /// unread reports may freeze it. Every report is also saved to `raw`.
    pub fn open(source: &Source, raw: Option<File>) -> Result<Self, Error> {
        Ok(Self::start(Device::open(source).map_err(Error::Open)?, raw))
    }

    /// Like `open`, and with the way to change settings. The writer stays usable
    /// for as long as the device is plugged in; drop it with the session.
    pub fn open_writable(source: &Source) -> Result<(Self, io::Result<Writer>), Error> {
        let device = Device::open(source).map_err(Error::Open)?;
        let writer = device.writer();
        Ok((Self::start(device, None), writer))
    }

    fn start(mut device: Device, raw: Option<File>) -> Self {
        let (sender, reports) = mpsc::channel();
        thread::spawn(move || {
            loop {
                match device.receive(Duration::from_secs(1)) {
                    Ok(Some(report)) => {
                        if sender.send(Ok(report)).is_err() {
                            return;
                        }
                    }
                    Ok(None) => {}
                    Err(e) => {
                        drop(sender.send(Err(e)));
                        return;
                    }
                }
            }
        });
        Self {
            reports,
            message: Assembler::default(),
            raw,
            last_report: None,
        }
    }

    /// Waits for the dump at the start of the session.
    pub fn dump(&mut self) -> Result<Dump, Error> {
        let start = Instant::now();
        let mut device = None;
        while start.elapsed() < DUMP && self.last_report.unwrap_or(start).elapsed() < SILENCE {
            match self.next(Duration::from_millis(100))? {
                Some(Event::Name(name)) => device = Some(name),
                Some(Event::Message(Message::State(state))) => {
                    return Ok(Dump { device, state });
                }
                // A change before the dump is contained in it.
                Some(Event::Message(Message::Change { .. })) => {}
                Some(Event::Unreadable(why)) => return Err(Error::Incomplete(why)),
                None => {}
            }
        }
        if self.last_report.is_none() {
            return Err(Error::NoAnswer);
        }
        Err(Error::Incomplete(
            self.message
                .give_up()
                .unwrap_or_else(|| "the device sent no state tree".into()),
        ))
    }

    /// The next event. `None` when there was none within `timeout`.
    pub fn next(&mut self, timeout: Duration) -> Result<Option<Event>, Error> {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let report = match self.reports.recv_timeout(left) {
                Ok(Ok(report)) => report,
                Ok(Err(e)) if is_unplugged(&e) => return Err(Error::Unplugged),
                Ok(Err(e)) => return Err(Error::Read(e)),
                Err(RecvTimeoutError::Disconnected) => return Err(Error::Unplugged),
                Err(RecvTimeoutError::Timeout) => {
                    let silent = self.last_report.is_some_and(|at| at.elapsed() >= SILENCE);
                    return Ok(silent
                        .then(|| self.message.give_up())
                        .flatten()
                        .map(Event::Unreadable));
                }
            };
            self.last_report = Some(Instant::now());
            if let Some(raw) = &mut self.raw {
                raw.write_all(&report).map_err(Error::Save)?;
            }
            match report.split_first() {
                Some((2, answer)) => {
                    if let Some(name) = answer.strip_prefix(b"A") {
                        let name = name.split(|b| *b == 0).next().unwrap_or_default();
                        let name = String::from_utf8_lossy(name).into_owned();
                        return Ok(Some(Event::Name(name)));
                    }
                }
                Some((4, chunk)) => match self.message.push(chunk) {
                    Ok(None) => {}
                    Ok(Some(bytes)) => {
                        return Ok(Some(match Message::decode(&bytes) {
                            Ok(message) => Event::Message(message),
                            Err(e) => Event::Unreadable(e.to_string()),
                        }));
                    }
                    Err(why) => return Ok(Some(Event::Unreadable(why))),
                },
                _ => {}
            }
        }
    }
}

/// Puts messages together from the chunks of report 4: a little-endian length,
/// then the content. A message starts with a new report, the last one is padded.
#[derive(Default)]
struct Assembler {
    /// Length and the bytes so far of the message being received.
    current: Option<(usize, Vec<u8>)>,
}

impl Assembler {
    fn push(&mut self, chunk: &[u8]) -> Result<Option<Vec<u8>>, String> {
        let (len, mut bytes) = match self.current.take() {
            Some((len, mut bytes)) => {
                bytes.extend_from_slice(chunk);
                (len, bytes)
            }
            None => {
                let (len, rest) = chunk
                    .split_first_chunk()
                    .ok_or("a report is too short to start a message")?;
                match u32::from_le_bytes(*len) as usize {
                    0 => return Ok(None),
                    len if len > MAX_MESSAGE => {
                        return Err("a report does not start a message".into());
                    }
                    len => (len, rest.to_vec()),
                }
            }
        };
        if bytes.len() < len {
            self.current = Some((len, bytes));
            return Ok(None);
        }
        bytes.truncate(len);
        Ok(Some(bytes))
    }

    /// Drops a message whose rest did not come.
    fn give_up(&mut self) -> Option<String> {
        let (len, bytes) = self.current.take()?;
        Some(format!(
            "a message stopped after {} of {len} bytes",
            bytes.len()
        ))
    }
}
