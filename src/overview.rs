//! The channel overview: which properties it shows, where they are and how
//! their raw values read.
//!
//! Everything here is confirmed on Felix's Streamer X (firmware 1.2.1) by dumps
//! and a USB recording of the RØDECaster App, both of 2026-12-23, except for
//! `Effects::Assumed`. `HANDOFF.md` has the evidence.

use crate::state::{Node, Value};

pub struct ChannelReading {
    pub name: &'static str,
    pub values: Vec<String>,
    /// `None` for a source without effects.
    pub effects: Option<EffectsReading>,
}

pub enum EffectsReading {
    Unconfirmed,
    /// One line for each effect.
    Lines(Vec<Vec<String>>),
}

/// Reads all channels. Without a state tree they have no values.
pub fn read(tree: Option<&Node>, assume_confirmed: bool) -> Vec<ChannelReading> {
    let Some(tree) = tree else {
        return CHANNELS
            .iter()
            .map(|channel| ChannelReading {
                name: channel.name,
                values: Vec::new(),
                effects: None,
            })
            .collect();
    };
    let mixes = Mixes::find(tree);
    CHANNELS
        .iter()
        .enumerate()
        .map(|(position, channel)| channel.read(tree, mixes.as_ref(), position, assume_confirmed))
        .collect()
}

struct Channel {
    name: &'static str,
    /// Its `inputId` and `channelInputSource`.
    input: i32,
    /// `None` for a source without a preamplifier.
    effects: Option<Effects>,
}

#[derive(PartialEq)]
enum Effects {
    Confirmed,
    /// The nodes look like those of the microphone, but nobody has seen them
    /// change yet.
    Assumed,
}

const MICROPHONE: i32 = 0;

/// In the order of the `CHANNEL` nodes; `Mixes` relies on it.
static CHANNELS: [Channel; 7] = [
    Channel {
        name: "Microphone",
        input: MICROPHONE,
        effects: Some(Effects::Confirmed),
    },
    Channel {
        name: "Headset",
        input: 1,
        effects: Some(Effects::Assumed),
    },
    Channel {
        name: "Wireless",
        input: 2,
        effects: Some(Effects::Assumed),
    },
    Channel {
        name: "Pads",
        input: 11,
        effects: None,
    },
    Channel {
        name: "USB 1",
        input: 7,
        effects: None,
    },
    Channel {
        name: "HDMI",
        input: 8,
        effects: None,
    },
    Channel {
        name: "USB 2",
        input: 9,
        effects: None,
    },
];

impl Channel {
    fn read(
        &self,
        tree: &Node,
        mixes: Option<&Mixes>,
        position: usize,
        assume_confirmed: bool,
    ) -> ChannelReading {
        let mut values = Vec::new();
        if self.effects.is_some() {
            values.push(GAIN.read(with_id(tree, "INPUTSOURCE", "inputId", self.input)));
        }
        if self.input == MICROPHONE {
            // It silences only the microphone. `CHANNEL.channelOutputMute` is
            // something else: the mute button leaves it alone.
            values.push(MUTE.read(named(tree, "EMERGENCYMUTE").next()));
        }
        let headphones = mixes.and_then(|mixes| mixes.headphones(self.input));
        values.push(STREAM_MIX.read(mixes.and_then(|mixes| mixes.stream(position))));
        values.push(HEADPHONE_MIX.read(headphones));
        values.push(LINK.read(headphones));

        let effects = self.effects.as_ref().map(|effects| {
            if *effects == Effects::Assumed && !assume_confirmed {
                return EffectsReading::Unconfirmed;
            }
            let node = with_id(tree, "CHANNEL", "channelInputSource", self.input);
            EffectsReading::Lines(
                EFFECTS
                    .iter()
                    .map(|line| line.iter().map(|property| property.read(node)).collect())
                    .collect(),
            )
        });
        ChannelReading {
            name: self.name,
            values,
            effects,
        }
    }
}

fn named<'a>(tree: &'a Node, name: &'static str) -> impl Iterator<Item = &'a Node> {
    tree.children.iter().filter(move |node| node.name == name)
}

fn with_id<'a>(tree: &'a Node, name: &'static str, key: &'static str, id: i32) -> Option<&'a Node> {
    named(tree, name).find(|node| node.property(key) == Some(&Value::Int(id)))
}

/// The nodes with the mix levels. Nothing in them tells which source they belong
/// to, only their position among the nodes of the same name.
struct Mixes<'a> {
    stream: Vec<&'a Node>,
    /// A block for each input, in the order of `inputId`, with a node for each
    /// mix. The first is the headphone mix.
    all: Vec<&'a Node>,
}

const INPUTS: usize = 12;
const MIXES_PER_INPUT: usize = 10;

impl<'a> Mixes<'a> {
    /// `None` when the state tree is not laid out like the one the positions
    /// are known from, so that no level shows up at the wrong source.
    fn find(tree: &'a Node) -> Option<Self> {
        let mixes = Self {
            stream: named(tree, "STREAMERXSTREAMMIX").collect(),
            all: named(tree, "MIX").collect(),
        };
        let mut sources =
            named(tree, "CHANNEL").map(|node| node.property("channelInputSource").cloned());
        let channels_fit = CHANNELS
            .iter()
            .all(|channel| sources.next() == Some(Some(Value::Int(channel.input))));
        let inputs_fit = named(tree, "INPUTSOURCE")
            .map(|node| node.property("inputId").cloned())
            .eq((0..INPUTS as i32).map(|id| Some(Value::Int(id))));
        (channels_fit
            && inputs_fit
            && mixes.stream.len() == INPUTS
            && mixes.all.len() == INPUTS * MIXES_PER_INPUT)
            .then_some(mixes)
    }

    fn stream(&self, position: usize) -> Option<&'a Node> {
        self.stream.get(position).copied()
    }

    fn headphones(&self, input: i32) -> Option<&'a Node> {
        let block = usize::try_from(input).ok()?;
        self.all.get(block * MIXES_PER_INPUT).copied()
    }
}

struct Property {
    label: &'static str,
    name: &'static str,
    unit: Unit,
}

/// How a raw value reads. All but the first five are doubles from 0 to 1.
enum Unit {
    /// An int that is the value in dB.
    Decibel,
    Switch,
    /// A switch that is true when it is off.
    Bypass,
    /// A bool: linked or not.
    Link,
    /// A text with the level from 0 to 1 and an anchor, like `0.71|-1`.
    LevelText,
    Percent,
    Pan,
    /// 6 to 24 dB per octave in steps of 6.
    Slope,
    /// 0 to -100 dB. Source of the formula: OpenStentor d3a26ac, `values.md`;
    /// it gives what the RØDECaster App showed.
    Range,
    Scaled {
        curve: Curve,
        min: f64,
        max: f64,
        decimals: usize,
        suffix: &'static str,
    },
}

enum Curve {
    /// The app rounds the raw value to hundredths first.
    Linear,
    Square,
    Logarithmic,
}

const fn db(min: f64, max: f64) -> Unit {
    Unit::Scaled {
        curve: Curve::Linear,
        min,
        max,
        decimals: 1,
        suffix: " dB",
    }
}

const fn hz(curve: Curve, min: f64, max: f64) -> Unit {
    Unit::Scaled {
        curve,
        min,
        max,
        decimals: 1,
        suffix: " Hz",
    }
}

const fn ms(min: f64, max: f64) -> Unit {
    Unit::Scaled {
        curve: Curve::Logarithmic,
        min,
        max,
        decimals: 2,
        suffix: " ms",
    }
}

const fn ratio(min: f64, max: f64) -> Unit {
    Unit::Scaled {
        curve: Curve::Square,
        min,
        max,
        decimals: 1,
        suffix: ":1",
    }
}

const fn property(label: &'static str, name: &'static str, unit: Unit) -> Property {
    Property { label, name, unit }
}

const GAIN: Property = property("Gain", "inputMicrophoneGain", Unit::Decibel);
const MUTE: Property = property("Mute", "emergencyMuteActive", Unit::Switch);
const STREAM_MIX: Property = property("Stream mix", "streammixmixLevel", Unit::Percent);
const HEADPHONE_MIX: Property = property("Headphone mix", "mixLevelWithAnchor", Unit::LevelText);
const LINK: Property = property("Mixes", "mixLink", Unit::Link);

static EFFECTS: [&[Property]; 8] = [
    &[
        property("Processing", "channelBypassProcessing", Unit::Bypass),
        property("Advanced", "channelAdvancedProcessing", Unit::Switch),
        property("Depth", "channelDepth", Unit::Percent),
        property("Sparkle", "channelSparkle", Unit::Percent),
        property("Punch", "channelPunch", Unit::Percent),
    ],
    &[
        property("High-pass filter", "hpfOn", Unit::Switch),
        property("Frequency", "hpfFrequency", hz(Curve::Square, 20.0, 200.0)),
        property("Slope", "hpfSlope", Unit::Slope),
    ],
    &[
        property("De-esser", "deesserOn", Unit::Switch),
        property("Threshold", "deesserThreshold", db(-60.0, 0.0)),
        property("Ratio", "deesserRatio", ratio(1.0, 10.0)),
        property("Attack", "deesserAttack", ms(0.1, 10.0)),
        property("Release", "deesserRelease", ms(50.0, 2000.0)),
        property("Gain", "deesserGain", db(0.0, 9.0)),
        property(
            "Frequency",
            "deesserFrequency",
            hz(Curve::Logarithmic, 1000.0, 8000.0),
        ),
    ],
    &[
        property("Noise gate", "noiseGateOn", Unit::Switch),
        property("Threshold", "noiseGateThreshold", db(-60.0, 0.0)),
        property("Attack", "noiseGateAttack", ms(0.1, 1000.0)),
        property("Hold", "noiseGateHold", ms(50.0, 2000.0)),
        property("Release", "noiseGateRelease", ms(50.0, 2000.0)),
        property("Range", "noiseGateRange", Unit::Range),
        property("Hysteresis", "noiseGateHysteresis", Unit::Percent),
    ],
    &[
        property("Compressor", "compressorOn", Unit::Switch),
        property("Threshold", "compressorThreshold", db(-60.0, 0.0)),
        property("Ratio", "compressorRatio", ratio(1.5, 4.5)),
        property("Attack", "compressorAttack", ms(0.1, 10.0)),
        property("Release", "compressorRelease", ms(5.0, 200.0)),
        property("Gain", "compressorGain", db(0.0, 9.0)),
    ],
    &[
        property("Equalizer", "eqOn", Unit::Switch),
        property("Low", "eqLowShelf", hz(Curve::Square, 20.0, 200.0)),
        property("Low gain", "eqLowGain", db(-12.0, 12.0)),
        property("Mid", "eqMidBell", hz(Curve::Square, 200.0, 2000.0)),
        property("Mid gain", "eqMidGain", db(-12.0, 12.0)),
        property("High", "eqHighBell", hz(Curve::Square, 2000.0, 12000.0)),
        property("High gain", "eqHighGain", db(-12.0, 12.0)),
    ],
    // One switch for both parts, in the RØDECaster App too.
    &[
        property("Exciter", "aphexOn", Unit::Switch),
        property(
            "Big Bottom tune",
            "aphexBBTune",
            hz(Curve::Square, 60.0, 312.0),
        ),
        property("Big Bottom drive", "aphexBBDrive", Unit::Percent),
        property(
            "Aural Exciter tune",
            "aphexAETune",
            hz(Curve::Square, 600.0, 5000.0),
        ),
        property("Aural Exciter harmonics", "aphexAEMix", Unit::Percent),
    ],
    &[
        property("Panning", "channelPanOn", Unit::Switch),
        property("Pan", "channelPan", Unit::Pan),
    ],
];

impl Property {
    /// The label with the value, or that the device does not have it as expected.
    fn read(&self, node: Option<&Node>) -> String {
        let value = node
            .and_then(|node| node.property(self.name))
            .and_then(|value| self.unit.show(value))
            .unwrap_or_else(|| "unavailable".into());
        format!("{} {value}", self.label)
    }
}

impl Unit {
    /// `None` when the value has another type or range than expected.
    fn show(&self, value: &Value) -> Option<String> {
        let switch = |on: bool| Some(if on { "on" } else { "off" }.to_owned());
        match (self, value) {
            (Self::Decibel, Value::Int(v)) => Some(format!("{v} dB")),
            (Self::Switch, Value::Bool(on)) => switch(*on),
            (Self::Bypass, Value::Bool(off)) => switch(!off),
            (Self::Link, Value::Bool(linked)) => {
                Some(if *linked { "linked" } else { "not linked" }.into())
            }
            (Self::LevelText, Value::Text(text)) => {
                let (level, _anchor) = text.split_once('|')?;
                Self::Percent.show_raw(level.parse().ok()?)
            }
            (_, Value::Double(raw)) => self.show_raw(*raw),
            _ => None,
        }
    }

    fn show_raw(&self, raw: f64) -> Option<String> {
        if !(0.0..=1.0).contains(&raw) {
            return None;
        }
        let percent = (raw * 100.0).round();
        Some(match self {
            Self::Decibel | Self::Switch | Self::Bypass | Self::Link | Self::LevelText => {
                return None;
            }
            Self::Percent => format!("{percent} %"),
            Self::Pan if percent < 50.0 => format!("left {} %", 100.0 - 2.0 * percent),
            Self::Pan if percent > 50.0 => format!("right {} %", 2.0 * percent - 100.0),
            Self::Pan => "center".into(),
            Self::Slope => format!("{} dB/Oct", 6.0 + 6.0 * (3.0 * raw).round()),
            Self::Range => format!("{:.1} dB", (100.0 * (1.0 - raw).sqrt()).round() - 100.0),
            Self::Scaled {
                curve,
                min,
                max,
                decimals,
                suffix,
            } => {
                let shown = match curve {
                    Curve::Linear => min + (max - min) * percent / 100.0,
                    Curve::Square => min + (max - min) * raw * raw,
                    Curve::Logarithmic => min * (max / min).powf(raw),
                };
                format!("{shown:.decimals$}{suffix}")
            }
        })
    }
}
