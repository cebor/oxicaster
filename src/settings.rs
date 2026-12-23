//! The settings of the channels: which there are, where they are in the state
//! tree, how their raw values read, and which of them oxicaster may change.
//!
//! Everything here is confirmed on Felix's Streamer X (firmware 1.2.1) by dumps
//! and a USB recording of the RØDECaster App, both of 2026-12-23, except for
//! `Effects::Assumed`. `HANDOFF.md` has the evidence.
//!
//! A `Write` can only be made here, for a setting marked as `changeable`. The
//! device takes nothing else.

use crate::state::{Change, Node, Path, Value};

pub struct ChannelReading {
    pub name: &'static str,
    pub values: Vec<Reading>,
    /// `None` for a source without effects.
    pub effects: Option<EffectsReading>,
}

pub enum EffectsReading {
    Unconfirmed,
    Lines {
        /// One line for each effect.
        lines: Vec<Vec<Reading>>,
        /// Whether the single effect values are in use.
        is_advanced: bool,
        /// `None` when the effects cannot be reset.
        reset: Option<Reset>,
    },
}

/// A setting as the state tree has it.
pub struct Reading {
    pub setting: Setting,
    /// The setting with channel and effect, such as `Microphone Compressor Ratio`.
    pub title: String,
    /// The label with the value, or that the device does not have it as expected.
    pub text: String,
    /// `None` when the setting cannot be changed.
    pub control: Option<Control>,
}

#[derive(Clone, Copy)]
pub enum Control {
    Switch(bool),
    Slider { position: f64, min: f64, max: f64 },
}

pub struct Question {
    pub text: String,
    /// What the button says that goes on.
    pub confirm: &'static str,
}

/// Settings that are tested and approved together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Group {
    MixLevels,
    Gain,
    Effects,
}

impl Group {
    pub const ALL: [Self; 3] = [Self::MixLevels, Self::Gain, Self::Effects];
}

/// Reads all channels.
pub fn read(tree: &Node, assume_confirmed: bool) -> Vec<ChannelReading> {
    let nodes = Nodes::new(tree);
    CHANNELS
        .iter()
        .map(|channel| channel.read(&nodes, assume_confirmed))
        .collect()
}

pub fn channel_names() -> impl Iterator<Item = &'static str> {
    CHANNELS.iter().map(|channel| channel.name)
}

struct Channel {
    name: &'static str,
    /// Its `inputId` and `channelInputSource`.
    input: i32,
    /// The range of its gain in dB. `None` for a source without a preamplifier.
    gain: Option<(i32, i32)>,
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
        gain: Some((0, 76)),
        effects: Some(Effects::Confirmed),
    },
    Channel {
        name: "Headset",
        input: 1,
        gain: Some((0, 40)),
        effects: Some(Effects::Assumed),
    },
    Channel {
        name: "Wireless",
        input: 2,
        gain: Some((-24, 12)),
        effects: Some(Effects::Assumed),
    },
    Channel {
        name: "Pads",
        input: 11,
        gain: None,
        effects: None,
    },
    Channel {
        name: "USB 1",
        input: 7,
        gain: None,
        effects: None,
    },
    Channel {
        name: "HDMI",
        input: 8,
        gain: None,
        effects: None,
    },
    Channel {
        name: "USB 2",
        input: 9,
        gain: None,
        effects: None,
    },
];

impl Channel {
    fn setting(&'static self, property: &'static Property) -> Setting {
        Setting {
            channel: self,
            property,
        }
    }

    fn read(&'static self, nodes: &Nodes, assume_confirmed: bool) -> ChannelReading {
        let read = |property| self.setting(property).read(nodes, None);
        let mut values = Vec::new();
        if self.gain.is_some() {
            values.push(read(&GAIN));
        }
        if self.input == MICROPHONE {
            values.push(read(&MUTE));
        }
        values.extend([&STREAM_MIX, &HEADPHONE_MIX, &LINK].map(read));

        let effects = self.effects.as_ref().map(|effects| {
            if *effects == Effects::Assumed && !assume_confirmed {
                return EffectsReading::Unconfirmed;
            }
            EffectsReading::Lines {
                lines: EFFECTS
                    .iter()
                    .map(|line| {
                        line.iter()
                            .map(|property| self.setting(property).read(nodes, Some(line[0].label)))
                            .collect()
                    })
                    .collect(),
                is_advanced: self.is_advanced(nodes),
                reset: self.reset(nodes),
            }
        });
        ChannelReading {
            name: self.name,
            values,
            effects,
        }
    }

    fn reset(&'static self, nodes: &Nodes) -> Option<Reset> {
        let has_simple = SIMPLE
            .iter()
            .all(|property| matches!(self.setting(property).value(nodes), Some(Value::Double(_))));
        (self.setting(&ADVANCED).control(nodes).is_some() && has_simple)
            .then_some(Reset { channel: self })
    }

    /// Whether the single effect values are in use. While they are not, the
    /// RØDECaster App never writes them.
    fn is_advanced(&'static self, nodes: &Nodes) -> bool {
        self.setting(&ADVANCED).value(nodes) == Some(&Value::Bool(true))
    }
}

/// Brings the effects of a channel back to how they were when the device was new.
#[derive(Clone, Copy)]
pub struct Reset {
    channel: &'static Channel,
}

/// A change to make once the device has dealt with those before.
pub struct Step {
    setting: Setting,
    to: Target,
}

enum Target {
    Switch(bool),
    Slider(f64),
}

impl Step {
    /// `None` when the device does not have the setting as expected.
    pub fn write(&self, tree: &Node) -> Option<Write> {
        match self.to {
            Target::Switch(on) => self.setting.switch(tree, on),
            Target::Slider(position) => self.setting.slide(tree, position),
        }
    }
}

impl Reset {
    pub fn id(self) -> String {
        format!("{}-reset", self.channel.name.to_lowercase())
    }

    pub fn question(self) -> Question {
        Question {
            text: format!(
                "This brings the effects of {} back to how they were when the device was new: \
                 values, switches, Depth, Sparkle and Punch. Your own values are lost. \
                 Advanced, Processing and Panning stay as they are.",
                self.channel.name
            ),
            confirm: "Reset effects",
        }
    }

    /// The changes, in groups with a pause after each. The device has no reset
    /// for Depth, Sparkle and Punch, and computes effect values from them. Those
    /// it resets itself when Advanced is turned off. The first dump of Felix's
    /// Streamer X had the same values as the device has after this.
    pub fn steps(self, tree: &Node) -> Vec<Vec<Step>> {
        let step = |property, to| Step {
            setting: self.channel.setting(property),
            to,
        };
        let advanced = |on| vec![step(&ADVANCED, Target::Switch(on))];
        let simple = SIMPLE
            .iter()
            .map(|property| step(property, Target::Slider(SIMPLE_WHEN_NEW)))
            .collect();
        if self.channel.is_advanced(&Nodes::new(tree)) {
            vec![
                advanced(false),
                simple,
                advanced(true),
                advanced(false),
                advanced(true),
            ]
        } else {
            vec![simple, advanced(true), advanced(false)]
        }
    }
}

/// One setting of one channel.
#[derive(Clone, Copy)]
pub struct Setting {
    channel: &'static Channel,
    property: &'static Property,
}

impl PartialEq for Setting {
    fn eq(&self, other: &Self) -> bool {
        self.channel.input == other.channel.input && self.property.name == other.property.name
    }
}

impl Setting {
    /// Unique, for the elements of the app: `usb-1-mixLink`.
    pub fn id(self) -> String {
        let channel = self.channel.name.to_lowercase().replace(' ', "-");
        format!("{channel}-{}", self.property.name)
    }

    /// `None` when oxicaster never changes it.
    pub fn group(self) -> Option<Group> {
        self.property.group
    }

    /// The control as the state tree has it.
    pub fn now(self, tree: &Node) -> Option<Control> {
        self.control(&Nodes::new(tree))
    }

    /// How a slider at `position` reads.
    pub fn show(self, position: f64) -> String {
        let value = match self.property.unit {
            Unit::Decibel => Some(format!("{position} dB")),
            Unit::LevelText => Unit::Percent.show_raw(position),
            _ => self.property.unit.show_raw(position),
        };
        self.labelled(value)
    }

    /// The nearest position a slider can stop at.
    pub fn snap(self, position: f64) -> f64 {
        let steps = self.property.unit.steps_per_one();
        (position * steps).round() / steps
    }

    /// The next position above or below that a slider can stop at.
    pub fn step(self, position: f64, up: bool) -> f64 {
        // More than the error of a value in single precision, less than a step.
        const NEAR: f64 = 1e-3;
        let steps = self.property.unit.steps_per_one();
        let at = position * steps;
        let next = if up {
            (at + NEAR).floor() + 1.0
        } else {
            (at - NEAR).ceil() - 1.0
        };
        next / steps
    }

    /// The write that moves the slider to `position`, within its range. `None`
    /// when the device does not have the setting as expected.
    pub fn slide(self, tree: &Node, position: f64) -> Option<Write> {
        self.write(&Nodes::new(tree), |control, old| {
            let Control::Slider { min, max, .. } = control else {
                return None;
            };
            let position = self.snap(position).clamp(min, max);
            Some(match (&self.property.unit, old) {
                (Unit::Decibel, _) => Value::Int(position as i32),
                (Unit::LevelText, Value::Text(old)) => {
                    let (_, anchor) = old.split_once('|')?;
                    Value::Text(format!("{position}|{anchor}"))
                }
                // The RØDECaster App has them in single precision too.
                _ => Value::Double(f64::from(position as f32)),
            })
        })
    }

    /// The write that sets the switch. `None` like in `slide`.
    pub fn switch(self, tree: &Node, on: bool) -> Option<Write> {
        self.write(&Nodes::new(tree), |control, _| {
            let Control::Switch(_) = control else {
                return None;
            };
            Some(Value::Bool(
                on != matches!(self.property.unit, Unit::Bypass),
            ))
        })
    }

    /// The write that brings back the value the setting has now, exactly.
    pub fn keep(self, tree: &Node) -> Option<Write> {
        self.write(&Nodes::new(tree), |_, old| Some(old.clone()))
    }

    /// The other mix level of the same source, if the two move together.
    pub fn linked(self, tree: &Node) -> Option<Self> {
        let other = match self.property.place {
            Place::StreamMix => &HEADPHONE_MIX,
            Place::HeadphoneMix if self.property.name == HEADPHONE_MIX.name => &STREAM_MIX,
            _ => return None,
        };
        let link = self.channel.setting(&LINK);
        (link.value(&Nodes::new(tree)) == Some(&Value::Bool(true)))
            .then(|| self.channel.setting(other))
    }

    /// What to ask before this switch is flipped, if that has consequences
    /// beyond the switch itself.
    pub fn question(self, tree: &Node) -> Option<Question> {
        let nodes = Nodes::new(tree);
        let Control::Switch(on) = self.control(&nodes)? else {
            return None;
        };
        let channel = self.channel.name;
        if self.property.name == ADVANCED.name && on {
            return Some(Question {
                text: format!(
                    "Turning Advanced off makes the device reset the effects of {channel}, their \
                     values and switches. Only Processing and Panning stay as they are."
                ),
                confirm: "Turn off and reset",
            });
        }
        if self.property.name != LINK.name || on {
            return None;
        }
        // The next movement makes the two levels equal, which may be loud.
        let [stream, headphones] =
            [&STREAM_MIX, &HEADPHONE_MIX].map(|level| self.channel.setting(level));
        let [
            Control::Slider { position: a, .. },
            Control::Slider { position: b, .. },
        ] = [stream.control(&nodes)?, headphones.control(&nodes)?]
        else {
            return None;
        };
        (stream.snap(a) != headphones.snap(b)).then(|| Question {
            text: format!(
                "The two levels of {channel} differ: {}, {}. Linking leaves them as they are, \
                 but the next time you move one, both take its value.",
                stream.show(a),
                headphones.show(b)
            ),
            confirm: "Link",
        })
    }

    fn read(self, nodes: &Nodes, effect: Option<&str>) -> Reading {
        let Self { channel, property } = self;
        let value = self.value(nodes).and_then(|v| property.unit.show(v));
        let title = match effect {
            Some(effect) if effect != property.label => {
                format!("{} {effect} {}", channel.name, property.label)
            }
            _ => format!("{} {}", channel.name, property.label),
        };
        Reading {
            setting: self,
            title,
            text: self.labelled(value),
            control: self.control(nodes),
        }
    }

    fn labelled(self, value: Option<String>) -> String {
        let value = value.unwrap_or_else(|| "unavailable".into());
        format!("{} {value}", self.property.label)
    }

    fn node<'a>(self, nodes: &Nodes<'a>) -> Option<(usize, &'a Node)> {
        let input = self.channel.input;
        match self.property.place {
            Place::Input => nodes.with_id("INPUTSOURCE", "inputId", input),
            Place::Mute => nodes.named("EMERGENCYMUTE").next(),
            Place::StreamMix => {
                let position = CHANNELS.iter().position(|c| c.input == input)?;
                nodes.mixes.as_ref()?.stream.get(position).copied()
            }
            Place::HeadphoneMix => nodes.mixes.as_ref()?.headphones(input),
            Place::Channel => nodes.with_id("CHANNEL", "channelInputSource", input),
        }
    }

    fn value<'a>(self, nodes: &Nodes<'a>) -> Option<&'a Value> {
        self.node(nodes)?.1.property(self.property.name)
    }

    /// `None` when the setting is not to be changed: never, not now, or not
    /// with the value the device has.
    fn control(self, nodes: &Nodes) -> Option<Control> {
        match self.property.group? {
            Group::Effects => {
                let is_confirmed = self.channel.effects == Some(Effects::Confirmed);
                let is_usable = self
                    .property
                    .advanced
                    .is_none_or(|needed| needed == self.channel.is_advanced(nodes));
                if !is_confirmed || !is_usable {
                    return None;
                }
            }
            Group::MixLevels | Group::Gain => {}
        }
        let slider = |position, min, max| {
            (min..=max)
                .contains(&position)
                .then_some(Control::Slider { position, min, max })
        };
        match (&self.property.unit, self.value(nodes)?) {
            (Unit::Decibel, Value::Int(v)) => {
                let (min, max) = self.channel.gain?;
                slider(f64::from(*v), f64::from(min), f64::from(max))
            }
            (Unit::Switch | Unit::Link, Value::Bool(on)) => Some(Control::Switch(*on)),
            (Unit::Bypass, Value::Bool(off)) => Some(Control::Switch(!off)),
            (Unit::LevelText, Value::Text(text)) => slider(level(text)?, 0.0, 1.0),
            (
                Unit::Percent | Unit::Pan | Unit::Slope | Unit::Range | Unit::Scaled { .. },
                Value::Double(raw),
            ) => slider(*raw, 0.0, 1.0),
            _ => None,
        }
    }

    fn write(
        self,
        nodes: &Nodes,
        new: impl FnOnce(Control, &Value) -> Option<Value>,
    ) -> Option<Write> {
        let control = self.control(nodes)?;
        let (index, node) = self.node(nodes)?;
        let value = new(control, node.property(self.property.name)?)?;
        // "Property changed", in a child of the root.
        let mut message = vec![1];
        encode_size(&mut message, 1);
        encode_size(&mut message, index);
        encode_text(&mut message, self.property.name);
        encode_value(&mut message, &value)?;
        let mut report = [0; 256];
        report[0] = 3;
        report[1..5].copy_from_slice(&u32::try_from(message.len()).ok()?.to_le_bytes());
        // Longer ones need several reports; no setting has such a value.
        report[5..]
            .get_mut(..message.len())?
            .copy_from_slice(&message);
        Some(Write {
            group: self.property.group?,
            index,
            name: self.property.name,
            value,
            report,
        })
    }
}

/// A new value for a property the device has, in the type it has there.
#[derive(Clone)]
pub struct Write {
    group: Group,
    index: usize,
    name: &'static str,
    value: Value,
    report: [u8; 256],
}

impl Write {
    pub fn group(&self) -> Group {
        self.group
    }

    /// The message as the RØDECaster App sends it.
    pub fn report(&self) -> &[u8; 256] {
        &self.report
    }

    pub fn is_same_setting(&self, other: &Self) -> bool {
        self.index == other.index && self.name == other.name
    }

    /// Whether the state tree already has this value.
    pub fn is_in(&self, tree: &Node) -> bool {
        tree.at(&[self.index])
            .and_then(|node| node.property(self.name))
            == Some(&self.value)
    }

    /// The same change for the state tree of the app.
    pub fn change(&self) -> (Path, Change) {
        let change = Change::PropertySet {
            name: self.name.to_owned(),
            value: self.value.clone(),
        };
        (vec![self.index], change)
    }
}

/// JUCE's compressed int: the number of bytes, then the bytes, little-endian.
fn encode_size(out: &mut Vec<u8>, size: usize) {
    let bytes = size.to_le_bytes();
    let used = bytes.len() - bytes.iter().rev().take_while(|b| **b == 0).count();
    out.push(used as u8);
    out.extend_from_slice(&bytes[..used]);
}

fn encode_text(out: &mut Vec<u8>, text: &str) {
    out.extend_from_slice(text.as_bytes());
    out.push(0);
}

/// JUCE's `var`. `None` for the types no setting has.
fn encode_value(out: &mut Vec<u8>, value: &Value) -> Option<()> {
    let mut body = Vec::new();
    match value {
        Value::Int(v) => {
            body.push(1);
            body.extend_from_slice(&v.to_le_bytes());
        }
        Value::Bool(v) => body.push(if *v { 2 } else { 3 }),
        Value::Double(v) => {
            body.push(4);
            body.extend_from_slice(&v.to_le_bytes());
        }
        Value::Text(v) => {
            body.push(5);
            encode_text(&mut body, v);
        }
        _ => return None,
    }
    encode_size(out, body.len());
    out.extend_from_slice(&body);
    Some(())
}

/// The nodes below the root, each with its index.
struct Nodes<'a> {
    tree: &'a Node,
    mixes: Option<Mixes<'a>>,
}

impl<'a> Nodes<'a> {
    fn new(tree: &'a Node) -> Self {
        let mut nodes = Self { tree, mixes: None };
        nodes.mixes = Mixes::find(&nodes);
        nodes
    }

    fn named(&self, name: &'static str) -> impl Iterator<Item = (usize, &'a Node)> + use<'a> {
        self.tree
            .children
            .iter()
            .enumerate()
            .filter(move |(_, node)| node.name == name)
    }

    fn with_id(&self, name: &'static str, key: &'static str, id: i32) -> Option<(usize, &'a Node)> {
        self.named(name)
            .find(|(_, node)| node.property(key) == Some(&Value::Int(id)))
    }
}

/// The nodes with the mix levels. Nothing in them tells which source they belong
/// to, only their position among the nodes of the same name.
struct Mixes<'a> {
    stream: Vec<(usize, &'a Node)>,
    /// A block for each input, in the order of `inputId`, with a node for each
    /// mix. The first is the headphone mix.
    all: Vec<(usize, &'a Node)>,
}

const INPUTS: usize = 12;
const MIXES_PER_INPUT: usize = 10;

impl<'a> Mixes<'a> {
    /// `None` when the state tree is not laid out like the one the positions
    /// are known from, so that no level shows up at the wrong source.
    fn find(nodes: &Nodes<'a>) -> Option<Self> {
        let mixes = Self {
            stream: nodes.named("STREAMERXSTREAMMIX").collect(),
            all: nodes.named("MIX").collect(),
        };
        let mut sources = nodes
            .named("CHANNEL")
            .map(|(_, node)| node.property("channelInputSource"));
        let channels_fit = CHANNELS
            .iter()
            .all(|channel| sources.next() == Some(Some(&Value::Int(channel.input))));
        let inputs_fit = nodes
            .named("INPUTSOURCE")
            .map(|(_, node)| node.property("inputId").cloned())
            .eq((0..INPUTS as i32).map(|id| Some(Value::Int(id))));
        (channels_fit
            && inputs_fit
            && mixes.stream.len() == INPUTS
            && mixes.all.len() == INPUTS * MIXES_PER_INPUT)
            .then_some(mixes)
    }

    fn headphones(&self, input: i32) -> Option<(usize, &'a Node)> {
        let block = usize::try_from(input).ok()?;
        self.all.get(block * MIXES_PER_INPUT).copied()
    }
}

struct Property {
    label: &'static str,
    name: &'static str,
    unit: Unit,
    place: Place,
    /// `None` when oxicaster never changes it.
    group: Option<Group>,
    /// Whether Advanced has to be on or off for changing it. The RØDECaster App
    /// offers the single effect values or the three simple controls, never both.
    advanced: Option<bool>,
}

/// The node a property is in.
enum Place {
    Input,
    Mute,
    StreamMix,
    HeadphoneMix,
    Channel,
}

/// The level in a text such as `0.71|-1`.
fn level(text: &str) -> Option<f64> {
    let (level, _anchor) = text.split_once('|')?;
    level.parse().ok()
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

/// A setting that is only shown.
const fn shown(label: &'static str, name: &'static str, unit: Unit, place: Place) -> Property {
    Property {
        label,
        name,
        unit,
        place,
        group: None,
        advanced: None,
    }
}

/// A setting on the allowlist: writing it changes nothing else on the device,
/// or `Setting::question` warns of it.
const fn changeable(
    label: &'static str,
    name: &'static str,
    unit: Unit,
    place: Place,
    group: Group,
) -> Property {
    Property {
        label,
        name,
        unit,
        place,
        group: Some(group),
        advanced: None,
    }
}

const fn effect(label: &'static str, name: &'static str, unit: Unit) -> Property {
    Property {
        advanced: Some(true),
        ..processing(label, name, unit)
    }
}

/// A control the device computes effect values from. That overwrites none of
/// the user's own, because Advanced has reset them when it was turned off.
const fn simple(label: &'static str, name: &'static str) -> Property {
    Property {
        advanced: Some(false),
        ..processing(label, name, Unit::Percent)
    }
}

const fn processing(label: &'static str, name: &'static str, unit: Unit) -> Property {
    changeable(label, name, unit, Place::Channel, Group::Effects)
}

static GAIN: Property = changeable(
    "Gain",
    "inputMicrophoneGain",
    Unit::Decibel,
    Place::Input,
    Group::Gain,
);
/// It silences only the microphone. `CHANNEL.channelOutputMute` is something
/// else: the mute button leaves it alone.
static MUTE: Property = shown("Mute", "emergencyMuteActive", Unit::Switch, Place::Mute);
static STREAM_MIX: Property = changeable(
    "Stream mix",
    "streammixmixLevel",
    Unit::Percent,
    Place::StreamMix,
    Group::MixLevels,
);
static HEADPHONE_MIX: Property = changeable(
    "Headphone mix",
    "mixLevelWithAnchor",
    Unit::LevelText,
    Place::HeadphoneMix,
    Group::MixLevels,
);
static LINK: Property = changeable(
    "Mixes",
    "mixLink",
    Unit::Link,
    Place::HeadphoneMix,
    Group::MixLevels,
);
/// Turned off, it makes the device reset the effects of the channel.
const ADVANCED: Property = processing("Advanced", "channelAdvancedProcessing", Unit::Switch);

const DEPTH: Property = simple("Depth", "channelDepth");
const SPARKLE: Property = simple("Sparkle", "channelSparkle");
const PUNCH: Property = simple("Punch", "channelPunch");
static SIMPLE: [Property; 3] = [DEPTH, SPARKLE, PUNCH];

/// What all three were in the first dump, and still are for headset and wireless.
const SIMPLE_WHEN_NEW: f64 = 0.6;

static EFFECTS: [&[Property]; 8] = [
    &[
        processing("Processing", "channelBypassProcessing", Unit::Bypass),
        ADVANCED,
        DEPTH,
        SPARKLE,
        PUNCH,
    ],
    &[
        effect("High-pass filter", "hpfOn", Unit::Switch),
        effect("Frequency", "hpfFrequency", hz(Curve::Square, 20.0, 200.0)),
        effect("Slope", "hpfSlope", Unit::Slope),
    ],
    &[
        effect("De-esser", "deesserOn", Unit::Switch),
        effect("Threshold", "deesserThreshold", db(-60.0, 0.0)),
        effect("Ratio", "deesserRatio", ratio(1.0, 10.0)),
        effect("Attack", "deesserAttack", ms(0.1, 10.0)),
        effect("Release", "deesserRelease", ms(50.0, 2000.0)),
        effect("Gain", "deesserGain", db(0.0, 9.0)),
        effect(
            "Frequency",
            "deesserFrequency",
            hz(Curve::Logarithmic, 1000.0, 8000.0),
        ),
    ],
    &[
        effect("Noise gate", "noiseGateOn", Unit::Switch),
        effect("Threshold", "noiseGateThreshold", db(-60.0, 0.0)),
        effect("Attack", "noiseGateAttack", ms(0.1, 1000.0)),
        effect("Hold", "noiseGateHold", ms(50.0, 2000.0)),
        effect("Release", "noiseGateRelease", ms(50.0, 2000.0)),
        effect("Range", "noiseGateRange", Unit::Range),
        effect("Hysteresis", "noiseGateHysteresis", Unit::Percent),
    ],
    &[
        effect("Compressor", "compressorOn", Unit::Switch),
        effect("Threshold", "compressorThreshold", db(-60.0, 0.0)),
        effect("Ratio", "compressorRatio", ratio(1.5, 4.5)),
        effect("Attack", "compressorAttack", ms(0.1, 10.0)),
        effect("Release", "compressorRelease", ms(5.0, 200.0)),
        effect("Gain", "compressorGain", db(0.0, 9.0)),
    ],
    &[
        effect("Equalizer", "eqOn", Unit::Switch),
        effect("Low", "eqLowShelf", hz(Curve::Square, 20.0, 200.0)),
        effect("Low gain", "eqLowGain", db(-12.0, 12.0)),
        effect("Mid", "eqMidBell", hz(Curve::Square, 200.0, 2000.0)),
        effect("Mid gain", "eqMidGain", db(-12.0, 12.0)),
        effect("High", "eqHighBell", hz(Curve::Square, 2000.0, 12000.0)),
        effect("High gain", "eqHighGain", db(-12.0, 12.0)),
    ],
    // One switch for both parts, in the RØDECaster App too.
    &[
        effect("Exciter", "aphexOn", Unit::Switch),
        effect(
            "Big Bottom tune",
            "aphexBBTune",
            hz(Curve::Square, 60.0, 312.0),
        ),
        effect("Big Bottom drive", "aphexBBDrive", Unit::Percent),
        effect(
            "Aural Exciter tune",
            "aphexAETune",
            hz(Curve::Square, 600.0, 5000.0),
        ),
        effect("Aural Exciter harmonics", "aphexAEMix", Unit::Percent),
    ],
    &[
        effect("Panning", "channelPanOn", Unit::Switch),
        effect("Pan", "channelPan", Unit::Pan),
    ],
];

impl Unit {
    /// How many steps of a slider make up 1 of the raw value.
    fn steps_per_one(&self) -> f64 {
        match self {
            Self::Decibel => 1.0,
            Self::Slope => 3.0,
            _ => 100.0,
        }
    }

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
            (Self::LevelText, Value::Text(text)) => Self::Percent.show_raw(level(text)?),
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
