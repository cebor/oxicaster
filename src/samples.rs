//! State trees for the tests in the crate.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::device::Source;
use crate::session::Session;
use crate::state::{Change, Node, Value};

pub const SOUND: i32 = 1;
pub const EFFECT: i32 = 2;
pub const MIXER: i32 = 3;
pub const MIDI: i32 = 4;

/// A directory that goes away with the test.
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("oxicaster-unit-{}-{id}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // Only a directory is left behind if this fails.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A short WAV file with this format tag: 1 is not compressed.
pub fn wav(tag: u16) -> Vec<u8> {
    let mut file = b"RIFF\x2c\0\0\0WAVEfmt \x10\0\0\0".to_vec();
    file.extend(tag.to_le_bytes());
    // Mono, 44.1 kHz, 16 bits.
    file.extend(b"\x01\0\x44\xac\0\0\x88\x58\x01\0\x02\0\x10\0");
    file.extend(b"data\x08\0\0\0\0\0\0\x10\0\0\0\xf0");
    file
}

/// Read only once: the thread that reads a recording never ends.
static TREE: LazyLock<Node> = LazyLock::new(|| {
    let recording = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/streamer-x.reports");
    let session = Session::open(&Source::Simulated(recording), None);
    let mut session = session.unwrap_or_else(|e| panic!("{e}"));
    session.dump().unwrap_or_else(|e| panic!("{e}")).state
});

/// The state tree of Felix's Streamer X, from the redacted dump. The headphone
/// levels are redacted too, so they read as unavailable.
pub fn streamer_x() -> Node {
    TREE.clone()
}

pub fn set(tree: &mut Node, path: &[usize], name: &str, value: Value) {
    let name = name.to_owned();
    assert!(tree.apply(path, Change::PropertySet { name, value }));
}

pub fn add(tree: &mut Node, path: &[usize], index: usize, node: Node) {
    assert!(tree.apply(path, Change::ChildAdded { index, node }));
}

/// The same with a pad bottom left on bank 3, at `[217, 8]`, and its voice
/// effects, at `[219, 2]`: added last, they are where they were in the USB
/// recording of the RØDECaster App.
pub fn with_pad(kind: i32) -> Node {
    let mut tree = streamer_x();
    add(&mut tree, &[217], 8, pad(9, kind));
    add(&mut tree, &[219], 2, voices(9));
    tree
}

fn node(name: &str, properties: Vec<(&str, Value)>) -> Node {
    Node {
        name: name.to_owned(),
        properties: properties
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
        children: Vec::new(),
    }
}

pub fn pad(index: i32, kind: i32) -> Node {
    let properties = vec![
        ("padColourIndex", Value::Int(8)),
        ("padActive", Value::Bool(false)),
        ("padLoop", Value::Bool(false)),
        ("padReplay", Value::Bool(false)),
        ("padType", Value::Int(kind)),
        ("padName", Value::Text("Mine".into())),
        ("padProgress", Value::Double(0.0)),
        ("padFilePath", Value::Text(String::new())),
        ("padPlayMode", Value::Int(0)),
        ("padMixerCensorFilePath", Value::Text(String::new())),
        ("padIsInternal", Value::Bool(false)),
        ("padMixerMode", Value::Int(0)),
        ("padMixerTriggerMode", Value::Int(0)),
        ("padMixerCensorCustom", Value::Bool(false)),
        ("padMixerFadeInSeconds", Value::Double(1.5)),
        ("padMixerFadeOutSeconds", Value::Double(1.5)),
        ("padMixerFadeExcludeHost", Value::Bool(false)),
        ("padEffectInput", Value::Int(7)),
        ("padEffectTriggerMode", Value::Int(1)),
        ("padTriggerMode", Value::Int(1)),
        ("padTriggerSend", Value::Int(2)),
        ("padTriggerType", Value::Int(0)),
        ("padTriggerCustom", Value::Bool(false)),
        ("padTriggerControl", Value::Int(index)),
        ("padTriggerChannel", Value::Int(1)),
        ("padTriggerOn", Value::Int(127)),
        ("padTriggerOff", Value::Int(0)),
        ("padGain", Value::Double(-12.0)),
        ("padIdx", Value::Int(index)),
    ];
    node("PAD", properties)
}

pub fn voices(index: i32) -> Node {
    let switches = [
        "reverbOn",
        "echoOn",
        "pitchShiftOn",
        "distortionOn",
        "robotOn",
        "voiceDisguiseOn",
    ];
    let halves = [
        "reverbMix",
        "reverbLowCut",
        "reverbHighCut",
        "echoMix",
        "echoLowCut",
        "echoHighCut",
        "echoDelay",
        "echoDecay",
    ];
    let mut properties: Vec<_> = switches
        .into_iter()
        .map(|name| (name, Value::Bool(false)))
        .chain(halves.into_iter().map(|name| (name, Value::Double(0.5))))
        .collect();
    properties.extend([
        ("reverbModel", Value::Double(0.0)),
        ("pitchShiftSemitones", Value::Double(0.0)),
        ("distortionIntensity", Value::Double(1.0 / 3.0)),
        ("robotMix", Value::Double(0.0)),
        ("robotLevel", Value::Double(0.0)),
        ("effectsIdx", Value::Int(index)),
    ]);
    node("EFFECTS_PARAMETERS", properties)
}
