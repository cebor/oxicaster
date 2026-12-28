//! State trees for the tests in the crate.

use std::path::Path;
use std::sync::LazyLock;

use crate::device::Source;
use crate::session::Session;
use crate::state::{Change, Node, Value};

pub const SOUND: i32 = 1;
pub const EFFECT: i32 = 2;
pub const MIXER: i32 = 3;
pub const MIDI: i32 = 4;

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
        ("padType", Value::Int(kind)),
        ("padName", Value::Text("Mine".into())),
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
