//! A simulated Streamer X on the far side of the report channel, and the
//! message format as the device writes it. Built from the documented format,
//! independent of the decoder under test.
#![allow(dead_code)]

#[cfg(feature = "remote")]
pub mod app;
#[cfg(feature = "remote")]
pub mod bus;
#[cfg(feature = "remote")]
pub mod pipewire;
#[cfg(feature = "remote")]
pub mod releases;

use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub const WAIT: Duration = Duration::from_secs(20);

pub enum V {
    Int(i32),
    Bool(bool),
    Double(f64),
    Text(&'static str),
    Int64(i64),
    Array(Vec<V>),
    Binary(&'static [u8]),
    Void,
}

pub struct N {
    pub name: &'static str,
    pub props: Vec<(&'static str, V)>,
    pub children: Vec<N>,
}

pub fn n(name: &'static str, props: Vec<(&'static str, V)>, children: Vec<N>) -> N {
    N {
        name,
        props,
        children,
    }
}

/// A small state tree with the nodes known from other devices.
pub fn small_tree() -> N {
    n(
        "ROOT",
        vec![],
        vec![
            n(
                "SYSTEM",
                vec![
                    ("systemName", V::Text("Studio")),
                    ("uptime", V::Int64(5_000_000_000)),
                    ("list", V::Array(vec![V::Int(1), V::Bool(true)])),
                    ("blob", V::Binary(&[0xDE, 0xAD])),
                    ("nothing", V::Void),
                ],
                vec![],
            ),
            n(
                "CHANNEL",
                vec![
                    ("channelInputSource", V::Int(0)),
                    ("noiseGateOn", V::Bool(true)),
                    ("compressorOn", V::Bool(false)),
                ],
                vec![],
            ),
            n(
                "INPUTSOURCE",
                vec![("inputId", V::Int(0)), ("inputMicrophoneGain", V::Int(34))],
                vec![],
            ),
            n("METER", vec![("meterLevel", V::Double(0.25))], vec![]),
            n(
                "SOUNDPADS",
                vec![],
                vec![
                    n("PAD", vec![("padIdx", V::Int(0))], vec![]),
                    n("PAD", vec![("padIdx", V::Int(-1))], vec![]),
                ],
            ),
        ],
    )
}

/// A state tree with the mix levels, laid out like the one of a Streamer X.
/// The n-th stream level is 10 + n percent, the headphone level of input n is
/// 20 + n percent, and all other mixes are at 99 percent.
pub fn mix_tree() -> N {
    const HEADPHONES: [&str; 12] = [
        "0.20|-1", "0.21|-1", "0.22|-1", "0.23|-1", "0.24|-1", "0.25|-1", "0.26|-1", "0.27|-1",
        "0.28|-1", "0.29|-1", "0.30|-1", "0.31|-1",
    ];
    let mut children = Vec::new();
    for source in [0, 1, 2, 11, 7, 8, 9, -1, -1, 9] {
        let props = vec![("channelInputSource", V::Int(source))];
        children.push(n("CHANNEL", props, vec![]));
    }
    for position in 0..12 {
        // In single precision, like the device.
        let level = V::Double(f64::from((10 + position as u8) as f32 / 100.0));
        let props = vec![("streammixmixLevel", level)];
        children.push(n("STREAMERXSTREAMMIX", props, vec![]));
    }
    for input in 0..12 {
        children.push(n("INPUTSOURCE", vec![("inputId", V::Int(input))], vec![]));
    }
    for headphones in HEADPHONES {
        for mix in 0..10 {
            let level = if mix == 0 { headphones } else { "0.99|-1" };
            let props = vec![
                ("mixLevelWithAnchor", V::Text(level)),
                ("mixLink", V::Bool(false)),
            ];
            children.push(n("MIX", props, vec![]));
        }
    }
    n("ROOT", vec![], children)
}

fn number(out: &mut Vec<u8>, v: i32) {
    let bytes = v.unsigned_abs().to_le_bytes();
    let used = 4 - bytes.iter().rev().take_while(|b| **b == 0).count();
    out.push(used as u8 | if v < 0 { 0x80 } else { 0 });
    out.extend_from_slice(&bytes[..used]);
}

fn text(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
    out.push(0);
}

fn value(out: &mut Vec<u8>, v: &V) {
    let mut body = Vec::new();
    match v {
        V::Void => {}
        V::Int(i) => {
            body.push(1);
            body.extend_from_slice(&i.to_le_bytes());
        }
        V::Bool(b) => body.push(if *b { 2 } else { 3 }),
        V::Double(d) => {
            body.push(4);
            body.extend_from_slice(&d.to_le_bytes());
        }
        V::Text(s) => {
            body.push(5);
            text(&mut body, s);
        }
        V::Int64(i) => {
            body.push(6);
            body.extend_from_slice(&i.to_le_bytes());
        }
        V::Array(items) => {
            body.push(7);
            number(&mut body, items.len() as i32);
            for item in items {
                value(&mut body, item);
            }
        }
        V::Binary(bytes) => {
            body.push(8);
            body.extend_from_slice(bytes);
        }
    }
    number(out, body.len() as i32);
    out.extend_from_slice(&body);
}

fn node(out: &mut Vec<u8>, tree: &N) {
    text(out, tree.name);
    number(out, tree.props.len() as i32);
    for (name, v) in &tree.props {
        text(out, name);
        value(out, v);
    }
    number(out, tree.children.len() as i32);
    for child in &tree.children {
        node(out, child);
    }
}

fn message(kind: u8, path: &[i32]) -> Vec<u8> {
    let mut out = vec![kind];
    number(&mut out, path.len() as i32);
    for index in path {
        number(&mut out, *index);
    }
    out
}

pub fn full_sync(tree: &N) -> Vec<u8> {
    let mut out = vec![2];
    node(&mut out, tree);
    out
}

pub fn property_changed(path: &[i32], name: &str, v: V) -> Vec<u8> {
    let mut out = message(1, path);
    text(&mut out, name);
    value(&mut out, &v);
    out
}

/// The message that selects a microphone, in the tree of a real Streamer X.
pub fn selection(input: i32) -> Vec<u8> {
    property_changed(&[15], "systemChannelSelected", V::Int(input))
}

pub fn child_added(path: &[i32], index: i32, tree: &N) -> Vec<u8> {
    let mut out = message(3, path);
    number(&mut out, index);
    node(&mut out, tree);
    out
}

pub fn child_removed(path: &[i32], index: i32) -> Vec<u8> {
    let mut out = message(4, path);
    number(&mut out, index);
    out
}

pub fn child_moved(path: &[i32], from: i32, to: i32) -> Vec<u8> {
    let mut out = message(5, path);
    number(&mut out, from);
    number(&mut out, to);
    out
}

pub fn property_removed(path: &[i32], name: &str) -> Vec<u8> {
    let mut out = message(6, path);
    text(&mut out, name);
    out
}

/// A message as the input reports the device sends it in.
pub fn reports(message: &[u8]) -> Vec<Vec<u8>> {
    let mut framed = (message.len() as u32).to_le_bytes().to_vec();
    framed.extend_from_slice(message);
    framed
        .chunks(255)
        .map(|chunk| {
            let mut report = vec![4];
            report.extend_from_slice(chunk);
            report.resize(256, 0);
            report
        })
        .collect()
}

fn name_report() -> Vec<u8> {
    let mut report = vec![2, b'A'];
    report.extend_from_slice("RØDE Streamer X".as_bytes());
    report.resize(64, 0);
    report
}

/// What oxicaster may send, byte for byte: `N`, then the session open message.
pub fn handshake() -> Vec<u8> {
    let mut bytes = vec![0; 64 + 256];
    bytes[0] = 0x01;
    bytes[1] = 0x4E;
    bytes[64..73].copy_from_slice(&[0x03, 4, 0, 0, 0, 0xAD, 0x10, 0xA7, 0xB0]);
    bytes
}

pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("oxicaster-{}-{id}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct SimulatedDevice {
    listener: UnixListener,
    path: PathBuf,
}

/// One opened session, seen from the device.
pub struct Link(UnixStream);

impl SimulatedDevice {
    pub fn new(scratch: &Scratch) -> Self {
        let path = scratch.path("device");
        let listener = UnixListener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        Self { listener, path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Waits until oxicaster opened the device and sent the handshake.
    pub fn accept(&self) -> Link {
        let start = Instant::now();
        let mut stream = loop {
            match self.listener.accept() {
                Ok((stream, _)) => break stream,
                Err(_) if start.elapsed() < WAIT => std::thread::sleep(Duration::from_millis(5)),
                Err(e) => panic!("nobody opened the device: {e}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut received = vec![0; handshake().len()];
        stream.read_exact(&mut received).unwrap();
        assert_eq!(received, handshake());
        Link(stream)
    }

    pub fn is_untouched(&self) -> bool {
        self.listener.accept().is_err()
    }
}

impl Link {
    pub fn send_reports(&mut self, reports: &[Vec<u8>]) {
        for report in reports {
            // oxicaster may already have given up on a broken dump.
            if self.0.write_all(report).is_err() {
                return;
            }
        }
    }

    pub fn send(&mut self, message: &[u8]) {
        self.send_reports(&reports(message));
    }

    /// Whether oxicaster still takes reports. Sends more than a socket buffers,
    /// so it only returns when they are read or the session is over.
    pub fn is_read(&mut self) -> bool {
        let message = reports(&property_changed(&[0], "x", V::Int(1)));
        (0..4_000).all(|_| self.0.write_all(&message[0]).is_ok())
    }

    pub fn answer(&mut self, tree: &N) {
        self.send_reports(&[name_report()]);
        self.send(&full_sync(tree));
    }

    /// The next message that changes a setting, unpacked from its report.
    pub fn next_change(&mut self) -> Vec<u8> {
        let mut report = [0; 256];
        self.0.read_exact(&mut report).expect("no change arrived");
        assert_eq!(report[0], 3);
        let len = u32::from_le_bytes(report[1..5].try_into().unwrap()) as usize;
        let (message, padding) = report[5..].split_at(len);
        assert!(padding.iter().all(|b| *b == 0));
        message.to_vec()
    }

    /// Waits until oxicaster asks for the whole state again.
    pub fn expect_handshake(&mut self) {
        let mut received = vec![0; handshake().len()];
        self.0
            .read_exact(&mut received)
            .expect("no handshake arrived");
        assert_eq!(received, handshake());
    }

    /// The changes that arrive until there is none for a while.
    pub fn changes(&mut self) -> Vec<Vec<u8>> {
        let mut changes = Vec::new();
        let mut first = [0];
        loop {
            self.0
                .set_read_timeout(Some(Duration::from_millis(300)))
                .unwrap();
            let is_quiet = self.0.read_exact(&mut first).is_err();
            self.0.set_read_timeout(Some(WAIT)).unwrap();
            if is_quiet {
                return changes;
            }
            let mut report = vec![first[0]];
            report.resize(256, 0);
            self.0.read_exact(&mut report[1..]).unwrap();
            assert_eq!(report[0], 3);
            let len = u32::from_le_bytes(report[1..5].try_into().unwrap()) as usize;
            changes.push(report[5..5 + len].to_vec());
        }
    }

    /// From now on, sending to the device fails, while it still reports.
    pub fn refuse(&self) {
        self.0.shutdown(Shutdown::Read).unwrap();
    }

    /// Everything that arrived after the handshake, once oxicaster is gone.
    pub fn received_after_handshake(mut self) -> Vec<u8> {
        let mut rest = Vec::new();
        match self.0.read_to_end(&mut rest) {
            // It gave up on a broken dump with reports still unread.
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
            read => drop(read.unwrap()),
        }
        rest
    }
}

/// The reports of the redacted dump of a real Streamer X.
pub fn streamer_x() -> Vec<Vec<u8>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/streamer-x.reports");
    let recording = std::fs::read(path).unwrap();
    let mut rest = recording.as_slice();
    let mut reports = Vec::new();
    while let Some(id) = rest.first() {
        let (report, after) = rest.split_at(if *id == 2 { 64 } else { 256 });
        reports.push(report.to_vec());
        rest = after;
    }
    reports
}

pub fn oxicaster() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_oxicaster"));
    // Whatever a test does, it never reaches a real Streamer X.
    command.env("OXICASTER_NO_USB", "1");
    // Nor the PipeWire of the user.
    command.env("PIPEWIRE_REMOTE", "/nonexistent");
    command
}

/// A program that is killed when the thread of the test ends, also when the test
/// is interrupted.
pub fn with_the_test(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new("setpriv");
    command.args(["--pdeathsig", "KILL"]).arg(program);
    command
}

/// Ends a process as a crash does.
pub fn kill(id: &str) {
    let killed = Command::new("kill").args(["-KILL", id]).status();
    assert!(killed.unwrap().success());
}

/// One second of a tone of 1 kHz with a peak of -6 dB.
pub fn tone() -> Vec<u8> {
    sine(1000.0, 0.5)
}

/// One second of a tone: stereo, 48 kHz, f32.
pub fn sine(frequency: f32, peak: f32) -> Vec<u8> {
    (0..48_000)
        .flat_map(|i| {
            let turn = std::f32::consts::TAU * frequency * i as f32 / 48_000.0;
            let sample = (peak * turn.sin()).to_le_bytes();
            [sample, sample].concat()
        })
        .collect()
}
