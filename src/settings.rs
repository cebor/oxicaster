//! The settings of the channels and, in `pads`, of the pads: which there are,
//! where they are in the state tree, how their raw values read, and which of them
//! oxicaster may change.
//!
//! Everything here is confirmed on Felix's Streamer X (firmware 1.2.1) by dumps
//! and USB recordings of the RØDECaster App, of 2026-12-23, 24, 27 and 28. `SPEC.md`
//! has the evidence.
//!
//! A `Write` can only be made here, for a setting marked as `changeable`. The
//! device takes nothing else.

mod pads;
#[cfg(test)]
mod tests;

pub use pads::{
    Dot, Function, Kind, Message, MixerReading, NAME_LENGTH, PadReading, Play, STORAGE, Send, Slot,
    Trigger, TriggerReading, Voice, VoiceReading, can_be_in_name, count_banks, device_bank,
    first_voice, in_storage, read_dots, read_pads,
};

use std::mem::discriminant;

use crate::state::{Change, Node, Path, Value};

pub struct ChannelReading {
    pub source: Source,
    pub stream: Reading,
    pub headphones: Reading,
    pub link: Reading,
    /// `None` for a source that is no microphone.
    pub microphone: Option<MicrophoneReading>,
}

pub struct MicrophoneReading {
    /// `None` for an input without the jack for microphones and instruments.
    pub phantom: Option<Reading>,
    pub instrument: Option<Reading>,
    /// The gain that is in use: an instrument has its own.
    pub gain: Reading,
    /// `None` for an input the mute button leaves alone.
    pub mute: Option<Reading>,
    pub processing: Reading,
    pub advanced: Reading,
    /// Whether the single effect values are in use, and not the simple ones.
    pub is_advanced: bool,
    /// Depth, Sparkle and Punch.
    pub simple: [Reading; 3],
    pub effects: Vec<EffectReading>,
    /// `None` when the effects cannot be reset.
    pub reset: Option<Reset>,
}

impl MicrophoneReading {
    pub fn is_muted(&self) -> bool {
        self.mute.as_ref().is_some_and(|mute| mute.is_on())
    }

    pub fn is_instrument(&self) -> bool {
        self.instrument.as_ref().is_some_and(Reading::is_on)
    }

    pub fn effect(&self, effect: Effect) -> Option<&EffectReading> {
        self.effects.iter().find(|reading| reading.effect == effect)
    }
}

pub struct EffectReading {
    pub effect: Effect,
    pub switch: Reading,
    pub values: Vec<Reading>,
}

impl EffectReading {
    /// The value of a property by its name in the state tree.
    pub fn value(&self, name: &str) -> Option<&Reading> {
        self.values
            .iter()
            .find(|reading| reading.setting.property.name == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Microphone,
    Headset,
    Wireless,
    Pads,
    Usb1,
    Hdmi,
    Usb2,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Self::Microphone => "Microphone",
            Self::Headset => "Headset",
            Self::Wireless => "Wireless",
            Self::Pads => "Pads",
            Self::Usb1 => "USB 1",
            Self::Hdmi => "HDMI",
            Self::Usb2 => "USB 2",
        }
    }

    /// For the elements of the app: `usb-1`.
    pub fn id(self) -> String {
        self.name().to_lowercase().replace(' ', "-")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    HighPass,
    DeEsser,
    NoiseGate,
    Compressor,
    Equalizer,
    Exciter,
    Panning,
}

impl Effect {
    pub fn name(self) -> &'static str {
        match self {
            Self::HighPass => "High-pass filter",
            Self::DeEsser => "De-esser",
            Self::NoiseGate => "Noise gate",
            Self::Compressor => "Compressor",
            Self::Equalizer => "Equalizer",
            Self::Exciter => "Exciter",
            Self::Panning => "Panning",
        }
    }

    /// For the elements of the app: `noise-gate`.
    pub fn id(self) -> String {
        self.name().to_lowercase().replace(' ', "-")
    }
}

/// A setting as the state tree has it.
pub struct Reading {
    pub setting: Setting,
    /// The setting with its owner and effect, such as `Microphone Compressor Ratio`.
    pub title: String,
    pub label: &'static str,
    /// The value, or that the device does not have it as expected.
    pub text: String,
    /// Where a slider for it stands. `None` for any other control and for an
    /// unexpected value.
    pub position: Option<f64>,
    /// Whether a switch is on. `None` for anything else and for an unexpected value.
    pub switch: Option<bool>,
    /// Which of `Setting::choices` it is. `None` like for `switch`.
    pub choice: Option<usize>,
    /// `None` when the setting cannot be changed.
    pub control: Option<Control>,
}

impl Reading {
    /// Whether this is a switch that is on.
    pub fn is_on(&self) -> bool {
        self.switch == Some(true)
    }

    /// Whether this is a switch that is off, and not one the device does not have
    /// as expected.
    pub fn is_off(&self) -> bool {
        self.switch == Some(false)
    }
}

#[derive(Clone, Copy)]
pub enum Control {
    Switch(bool),
    Slider {
        position: f64,
        min: f64,
        max: f64,
    },
    /// Which of `Setting::choices` it is.
    Choice(usize),
    Text,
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
    Selection,
    /// What the input is set up for: phantom power, instrument.
    Input,
    Pads,
    /// Taking pads away.
    ClearPads,
    /// Making pads.
    MakePads,
    /// Loading, exporting and taking away sounds: transfer mode and the files of pads.
    Sounds,
}

impl Group {
    pub const ALL: [Self; 9] = [
        Self::MixLevels,
        Self::Gain,
        Self::Effects,
        Self::Selection,
        Self::Input,
        Self::Pads,
        Self::ClearPads,
        Self::MakePads,
        Self::Sounds,
    ];

    /// Whether its writes belong together, in their order. Some properties are
    /// written twice, and the device has to get both.
    fn is_sequence(self) -> bool {
        matches!(self, Self::MakePads | Self::Sounds)
    }
}

/// Reads all channels, the microphones first.
pub fn read(tree: &Node) -> Vec<ChannelReading> {
    let nodes = Nodes::new(tree);
    CHANNELS
        .iter()
        .map(|channel| channel.read(&nodes))
        .collect()
}

/// The property that says which microphone is selected on the device.
pub const SELECTED: &str = "systemChannelSelected";

/// The microphone that is selected on the device: the one its dial sets.
pub fn selected(tree: &Node) -> Option<Source> {
    let nodes = Nodes::new(tree);
    CHANNELS
        .iter()
        .find(|channel| {
            let selection = channel.setting(&SELECTION).control(&nodes);
            matches!(selection, Some(Control::Switch(true)))
        })
        .map(|channel| channel.source)
}

/// The write that selects a microphone on the device. `None` when the device
/// does not have the selection as expected.
pub fn select(tree: &Node, source: Source) -> Option<Write> {
    CHANNELS
        .iter()
        .find(|channel| channel.source == source)?
        .setting(&SELECTION)
        .switch(tree, true)
}

/// Leaves the files of the pads to the computer.
const TRANSFER: i32 = 2;
const NO_TRANSFER: i32 = 0;

const TRANSFER_MODE: &str = "transferModeType";
const REMOUNT: &str = "remountPadStorage";

/// The write that turns transfer mode on or off. `None` when the device does not
/// have it as expected. It takes no number: 1 and 3 mean other things on a Pro II
/// (reported: OpenStentor d3a26ac).
pub fn transfer_mode(tree: &Node, on: bool) -> Option<Write> {
    let value = Value::Int(if on { TRANSFER } else { NO_TRANSFER });
    system_write(tree, TRANSFER_MODE, value)
}

/// The write that makes the device look at the files of the pads again. It sets
/// the property back when it is done. `None` like in `transfer_mode`.
pub fn remount(tree: &Node) -> Option<Write> {
    system_write(tree, REMOUNT, Value::Bool(true))
}

pub fn is_in_transfer_mode(tree: &Node) -> bool {
    let mode = system(tree).and_then(|(_, node)| node.property(TRANSFER_MODE));
    matches!(mode, Some(Value::Int(mode)) if *mode != NO_TRANSFER)
}

/// Whether the device is done with `remount`.
pub fn is_remounted(tree: &Node) -> bool {
    system(tree).and_then(|(_, node)| node.property(REMOUNT)) == Some(&Value::Bool(false))
}

/// `None` unless there is exactly one.
fn system(tree: &Node) -> Option<(usize, &Node)> {
    let mut found = tree
        .children
        .iter()
        .enumerate()
        .filter(|(_, node)| node.name == "SYSTEM");
    found.next().filter(|_| found.next().is_none())
}

fn system_write(tree: &Node, name: &'static str, value: Value) -> Option<Write> {
    let (index, node) = system(tree)?;
    let old = node.property(name)?;
    (discriminant(old) == discriminant(&value))
        .then(|| Write::new(Group::Sounds, vec![index], Edit::Set { name, value }))
        .flatten()
}

struct Channel {
    source: Source,
    /// Its `inputId` and `channelInputSource`.
    input: i32,
    /// The range of its gain in dB. `None` for a source without a preamplifier,
    /// which has no effects either.
    gain: Option<(i32, i32)>,
    /// The same for an instrument. `None` for a source without the jack for
    /// microphones and instruments.
    instrument: Option<(i32, i32)>,
}

impl PartialEq for Channel {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}

/// In the order of the `CHANNEL` nodes; `Mixes` relies on it.
static CHANNELS: [Channel; 7] = [
    Channel {
        source: Source::Microphone,
        input: 0,
        gain: Some((0, 76)),
        instrument: Some((0, 76)),
    },
    Channel {
        source: Source::Headset,
        input: 1,
        gain: Some((0, 40)),
        instrument: None,
    },
    Channel {
        source: Source::Wireless,
        input: 2,
        gain: Some((-24, 12)),
        instrument: None,
    },
    Channel {
        source: Source::Pads,
        input: 11,
        gain: None,
        instrument: None,
    },
    Channel {
        source: Source::Usb1,
        input: 7,
        gain: None,
        instrument: None,
    },
    Channel {
        source: Source::Hdmi,
        input: 8,
        gain: None,
        instrument: None,
    },
    Channel {
        source: Source::Usb2,
        input: 9,
        gain: None,
        instrument: None,
    },
];

impl Channel {
    fn setting(&'static self, property: &'static Property) -> Setting {
        Setting {
            owner: Owner::Channel(self),
            property,
        }
    }

    fn read(&'static self, nodes: &Nodes) -> ChannelReading {
        let read = |property| self.setting(property).read(nodes, None);
        let microphone = self.gain.map(|_| MicrophoneReading {
            phantom: self.instrument.map(|_| read(&PHANTOM)),
            instrument: self.instrument.map(|_| read(&INSTRUMENT)),
            gain: read(if self.is_instrument(nodes) {
                &INSTRUMENT_GAIN
            } else {
                &GAIN
            }),
            mute: (self.source == Source::Microphone).then(|| read(&MUTE)),
            processing: read(&PROCESSING),
            advanced: read(&ADVANCED),
            is_advanced: self.is_advanced(nodes),
            simple: SIMPLE.each_ref().map(read),
            effects: EFFECTS
                .iter()
                .map(|(effect, switch, values)| EffectReading {
                    effect: *effect,
                    switch: read(switch),
                    values: values
                        .iter()
                        .map(|property| self.setting(property).read(nodes, Some(effect.name())))
                        .collect(),
                })
                .collect(),
            reset: self.reset(nodes),
        });
        ChannelReading {
            source: self.source,
            stream: read(&STREAM_MIX),
            headphones: read(&HEADPHONE_MIX),
            link: read(&LINK),
            microphone,
        }
    }

    fn reset(&'static self, nodes: &Nodes) -> Option<Reset> {
        let has_simple = SIMPLE
            .iter()
            .all(|property| matches!(self.setting(property).value(nodes), Some(Value::Double(_))));
        (self.setting(&ADVANCED).control(nodes).is_some() && has_simple)
            .then_some(Reset { channel: self })
    }

    fn is_instrument(&'static self, nodes: &Nodes) -> bool {
        self.instrument.is_some()
            && matches!(
                self.setting(&INSTRUMENT).control(nodes),
                Some(Control::Switch(true))
            )
    }

    /// Whether the single effect values are in use. While they are not, the
    /// RØDECaster App never writes them.
    fn is_advanced(&'static self, nodes: &Nodes) -> bool {
        self.setting(&ADVANCED).value(nodes) == Some(&Value::Bool(true))
    }
}

/// Brings the effects of a channel back to the defaults of the device.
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
        format!("{}-reset", self.channel.source.id())
    }

    pub fn source(self) -> Source {
        self.channel.source
    }

    /// Whether Advanced is on for the channel now.
    pub fn is_advanced(self, tree: &Node) -> bool {
        self.channel.is_advanced(&Nodes::new(tree))
    }

    pub fn question(self) -> Question {
        Question {
            text: format!(
                "This sets the effects of {} to the defaults of the device: all values, Depth, \
                 Sparkle and Punch. All effects are turned on. Your own values are lost. \
                 Advanced, Processing and Panning stay as they are.",
                self.channel.source.name()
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
        if self.is_advanced(tree) {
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

/// What a setting belongs to.
#[derive(Clone, Copy, PartialEq)]
enum Owner {
    Channel(&'static Channel),
    Pad(Slot),
}

impl Owner {
    fn id(self) -> String {
        match self {
            Self::Channel(channel) => channel.source.id(),
            Self::Pad(slot) => slot.id(),
        }
    }

    fn name(self) -> String {
        match self {
            Self::Channel(channel) => channel.source.name().to_owned(),
            Self::Pad(slot) => slot.name(),
        }
    }
}

/// One setting of one channel or pad.
#[derive(Clone, Copy)]
pub struct Setting {
    owner: Owner,
    property: &'static Property,
}

impl PartialEq for Setting {
    fn eq(&self, other: &Self) -> bool {
        self.owner == other.owner && self.property.name == other.property.name
    }
}

impl Setting {
    /// Unique, for the elements of the app: `usb-1-mixLink`.
    pub fn id(self) -> String {
        format!("{}-{}", self.owner.id(), self.property.name)
    }

    fn channel(self) -> Option<&'static Channel> {
        match self.owner {
            Owner::Channel(channel) => Some(channel),
            Owner::Pad(_) => None,
        }
    }

    /// The name of its property in the state tree, the same for all channels.
    pub fn name(self) -> &'static str {
        self.property.name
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
        match self.property.unit {
            Unit::Decibel(_) => Some(format!("{position} dB")),
            Unit::Whole { .. } => Some(position.to_string()),
            Unit::LevelText => Unit::Percent.show_raw(position),
            _ => self.property.unit.show_raw(position),
        }
        .unwrap_or_else(|| UNAVAILABLE.into())
    }

    /// What a slider at `position` stands for: dB, Hz, ms, a ratio, a part of 1,
    /// or for panning -1 (left) to 1.
    pub fn amount(self, position: f64) -> f64 {
        self.property.unit.amount(position)
    }

    /// The position of a slider that stands for an amount, the inverse of
    /// `amount`. Only for the settings with a curve.
    pub fn position_of(self, amount: f64) -> f64 {
        let Unit::Scaled {
            curve, min, max, ..
        } = &self.property.unit
        else {
            return amount;
        };
        let amount = amount.clamp(*min, *max);
        match curve {
            Curve::Linear => (amount - min) / (max - min),
            Curve::Square => ((amount - min) / (max - min)).sqrt(),
            Curve::Logarithmic => (amount / min).ln() / (max / min).ln(),
        }
    }

    /// The ends of a slider.
    pub fn range(self) -> (f64, f64) {
        match self.property.unit {
            Unit::Decibel(range) => self.channel().and_then(range),
            Unit::Whole { min, max } => Some((min, max)),
            Unit::Direct { min, max, .. } => return (min, max),
            _ => None,
        }
        .map_or((0.0, 1.0), |(min, max)| (f64::from(min), f64::from(max)))
    }

    /// Where a slider does nothing: 0 dB or the center. Its lower end where there
    /// is no such place.
    pub fn neutral(self) -> f64 {
        let (min, max) = self.range();
        match self.property.unit {
            Unit::Decibel(_) => min.max(0.0),
            Unit::Direct { .. } => 0.0_f64.clamp(min, max),
            Unit::Pan => 0.5,
            Unit::Scaled {
                curve: Curve::Linear,
                min,
                max,
                ..
            } if min < 0.0 && max > 0.0 => -min / (max - min),
            _ => min,
        }
    }

    /// The nearest position a slider can stop at.
    pub fn snap(self, position: f64) -> f64 {
        let steps = self.property.unit.steps_per_one();
        // The sum turns -0.0 into 0.0.
        (position * steps).round() / steps + 0.0
    }

    /// All positions a slider can stop at, from its lower end.
    pub fn stops(self) -> impl Iterator<Item = f64> {
        let (min, max) = self.range();
        let steps = self.property.unit.steps_per_one();
        let last = ((max - min) * steps).round() as u32;
        (0..=last).map(move |i| min + f64::from(i) / steps)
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
                (Unit::Decibel(_) | Unit::Whole { .. }, _) => Value::Int(position as i32),
                (Unit::LevelText, Value::Text(old)) => {
                    let (_, anchor) = old.split_once('|')?;
                    Value::Text(format!("{position}|{anchor}"))
                }
                // The RØDECaster App has them in single precision too.
                _ => Value::Double(f64::from(position as f32)),
            })
        })
    }

    /// Whether the default of the device is known.
    pub fn has_default(self) -> bool {
        self.property.default.is_some()
    }

    /// The write that sets the slider to the default of the device, exactly. `None`
    /// without a known one, and like in `slide`.
    pub fn restore(self, tree: &Node) -> Option<Write> {
        let default = self.property.default?;
        self.write(&Nodes::new(tree), |control, _| {
            matches!(control, Control::Slider { .. }).then(|| Value::Double(f64::from(default)))
        })
    }

    /// Where a slider stands after the level it stands for went up by so many dB.
    /// It stays where it is for a setting that is no level.
    pub fn raised(self, position: f64, by: f64) -> f64 {
        match self.property.unit {
            Unit::Range => {
                let level = (1.0 - position).max(0.0).sqrt() + by / 100.0;
                1.0 - level.clamp(0.0, 1.0).powi(2)
            }
            Unit::Scaled {
                curve: Curve::Linear,
                min,
                max,
                ..
            } => position + by / (max - min),
            _ => position,
        }
    }

    /// The write that sets the switch. `None` like in `slide`.
    pub fn switch(self, tree: &Node, on: bool) -> Option<Write> {
        self.write(&Nodes::new(tree), |control, _| {
            let Control::Switch(_) = control else {
                return None;
            };
            match self.property.unit {
                // Selecting another microphone is the only way to turn it off.
                Unit::Selected => on.then_some(Value::Int(self.channel()?.input)),
                Unit::Bypass => Some(Value::Bool(!on)),
                Unit::Coded { on: code, off } => Some(Value::Int(if on { code } else { off[0] })),
                _ => Some(Value::Bool(on)),
            }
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
        let channel = self.channel()?;
        let link = channel.setting(&LINK);
        (link.value(&Nodes::new(tree)) == Some(&Value::Bool(true))).then(|| channel.setting(other))
    }

    /// What to ask before this switch is flipped, if that has consequences
    /// beyond the switch itself.
    pub fn question(self, tree: &Node) -> Option<Question> {
        let nodes = Nodes::new(tree);
        let Control::Switch(on) = self.control(&nodes)? else {
            return None;
        };
        let Some(owner) = self.channel() else {
            return self.pad_question(on);
        };
        let channel = owner.source.name();
        if self.property.name == PHANTOM.name && !on {
            return Some(Question {
                text: format!(
                    "P48 puts 48 V on the input of {channel}. Condenser microphones need it, but \
                     it can damage ribbon microphones and devices that are not made for it. The \
                     input is silent for about 3 seconds."
                ),
                confirm: "Turn on P48",
            });
        }
        if self.property.name == INSTRUMENT.name {
            // While Advanced is on, the three set nothing.
            let effects = if owner.is_advanced(&nodes) {
                "Depth, Sparkle and Punch"
            } else {
                "Depth, Sparkle, Punch and the effect values they set"
            };
            return Some(if on {
                Question {
                    text: format!(
                        "Turning Instrument off makes the device set the gain of {channel} to \
                         25 dB and replace {effects}. Your own values are lost. Processing stays \
                         as it is."
                    ),
                    confirm: "Turn off and replace",
                }
            } else {
                Question {
                    text: format!(
                        "Turning Instrument on makes the device load its settings for \
                         instruments: it turns P48 and Processing of {channel} off, sets the gain \
                         for instruments to 20 dB and replaces {effects}. Your own values are \
                         lost; turning Instrument off does not bring them back."
                    ),
                    confirm: "Turn on and replace",
                }
            });
        }
        if self.property.name == ADVANCED.name && on {
            return Some(Question {
                text: format!(
                    "Turning Advanced off makes the device set the effects of {channel} to its \
                     defaults and turn them on. Only Processing and Panning stay as they are."
                ),
                confirm: "Turn off and reset",
            });
        }
        if self.property.name != LINK.name || on {
            return None;
        }
        // The next movement makes the two levels equal, which may be loud.
        let [stream, headphones] = [&STREAM_MIX, &HEADPHONE_MIX].map(|level| owner.setting(level));
        let [
            Control::Slider { position: a, .. },
            Control::Slider { position: b, .. },
        ] = [stream.control(&nodes)?, headphones.control(&nodes)?]
        else {
            return None;
        };
        (stream.snap(a) != headphones.snap(b)).then(|| Question {
            text: format!(
                "The two levels of {channel} differ: {} in the stream mix, {} in the headphone \
                 mix. Linking leaves them as they are, but the next time you move one, both take \
                 its value.",
                stream.show(a),
                headphones.show(b)
            ),
            confirm: "Link",
        })
    }

    fn read(self, nodes: &Nodes, effect: Option<&'static str>) -> Reading {
        let Self { owner, property } = self;
        let owner = owner.name();
        let title = match effect {
            Some(effect) => format!("{owner} {effect} {}", property.label),
            None => format!("{owner} {}", property.label),
        };
        let value = self.value(nodes);
        Reading {
            setting: self,
            title,
            label: property.label,
            text: value
                .and_then(|v| property.unit.show(v))
                .unwrap_or_else(|| UNAVAILABLE.into()),
            position: value.and_then(|v| self.position(v)),
            switch: value.and_then(|v| property.unit.switch(v)),
            choice: value.and_then(|v| property.unit.chosen(v)),
            control: self.control(nodes),
        }
    }

    /// Where a slider for this value stands. `None` when it is out of range.
    fn position(self, value: &Value) -> Option<f64> {
        let position = match (&self.property.unit, value) {
            (Unit::Decibel(_) | Unit::Whole { .. }, Value::Int(v)) => f64::from(*v),
            (Unit::LevelText, Value::Text(text)) => level(text)?,
            (
                Unit::Percent
                | Unit::Pan
                | Unit::Slope
                | Unit::Range
                | Unit::Scaled { .. }
                | Unit::Ninths
                | Unit::Direct { .. },
                Value::Double(raw),
            ) => *raw,
            _ => return None,
        };
        let (min, max) = self.range();
        (min..=max).contains(&position).then_some(position)
    }

    fn node<'a>(self, nodes: &Nodes<'a>) -> Option<(Spot, &'a Node)> {
        let channel = match self.owner {
            Owner::Channel(channel) => channel,
            Owner::Pad(slot) => return slot.node(&self.property.place, nodes),
        };
        let input = channel.input;
        let (index, node) = match self.property.place {
            Place::Input => nodes.with_id("INPUTSOURCE", "inputId", input),
            Place::Mute => nodes.named("EMERGENCYMUTE").next(),
            Place::System => nodes.named("SYSTEM").next(),
            Place::StreamMix => {
                let position = CHANNELS.iter().position(|c| c == channel)?;
                nodes.mixes.as_ref()?.stream.get(position).copied()
            }
            Place::HeadphoneMix => nodes.mixes.as_ref()?.headphones(input),
            Place::Channel => nodes.with_id("CHANNEL", "channelInputSource", input),
            Place::Pad | Place::Voice | Place::Ducker => None,
        }?;
        Some((Spot { index, child: None }, node))
    }

    fn value<'a>(self, nodes: &Nodes<'a>) -> Option<&'a Value> {
        self.node(nodes)?.1.property(self.property.name)
    }

    /// `None` when the setting is not to be changed: never, not now, or not
    /// with the value the device has.
    fn control(self, nodes: &Nodes) -> Option<Control> {
        self.property.group?;
        if let Owner::Pad(slot) = self.owner
            && !slot.is_open(nodes)
        {
            return None;
        }
        let is_usable = self.property.advanced.is_none_or(|needed| {
            self.channel()
                .is_some_and(|channel| channel.is_advanced(nodes) == needed)
        });
        if !is_usable {
            return None;
        }
        match (&self.property.unit, self.value(nodes)?) {
            (unit @ (Unit::Switch | Unit::Link | Unit::Bypass | Unit::Coded { .. }), value) => {
                unit.switch(value).map(Control::Switch)
            }
            // Only the microphones can be selected.
            (Unit::Selected, Value::Int(input)) => self
                .channel()
                .filter(|channel| channel.gain.is_some())
                .map(|channel| Control::Switch(*input == channel.input)),
            (unit @ (Unit::Choice(_) | Unit::Parts { .. }), value) => {
                unit.chosen(value).map(Control::Choice)
            }
            (Unit::Name, Value::Text(_)) => Some(Control::Text),
            (_, value) => {
                let position = self.position(value)?;
                let (min, max) = self.range();
                Some(Control::Slider { position, min, max })
            }
        }
    }

    fn write(
        self,
        nodes: &Nodes,
        new: impl FnOnce(Control, &Value) -> Option<Value>,
    ) -> Option<Write> {
        let control = self.control(nodes)?;
        let (spot, node) = self.node(nodes)?;
        let name = self.property.name;
        let value = new(control, node.property(name)?)?;
        Write::new(self.property.group?, spot.path(), Edit::Set { name, value })
    }
}

/// Where a node is: a child of the root, or a child of that.
#[derive(Clone, Copy)]
struct Spot {
    index: usize,
    child: Option<usize>,
}

impl Spot {
    fn path(self) -> Path {
        [Some(self.index), self.child]
            .into_iter()
            .flatten()
            .collect()
    }
}

/// A change of the node at a path.
#[derive(Clone)]
pub struct Write {
    group: Group,
    path: Path,
    edit: Edit,
    report: [u8; 256],
    asks_for_state: bool,
}

#[derive(Clone)]
enum Edit {
    /// A new value for a property the device has, in the type it has there, or one
    /// of a node that was just added.
    Set { name: &'static str, value: Value },
    /// Takes the child with this index away.
    Remove { index: usize },
    /// Adds an empty child with this name at this index.
    Add { index: usize, node: &'static str },
}

impl Write {
    /// `None` when it does not fit into one report.
    fn new(group: Group, path: Path, edit: Edit) -> Option<Self> {
        let message = match &edit {
            Edit::Set { name, value } => {
                let mut message = encode_start(1, &path);
                encode_text(&mut message, name);
                encode_value(&mut message, value)?;
                message
            }
            Edit::Remove { index } => {
                let mut message = encode_start(4, &path);
                encode_size(&mut message, *index);
                message
            }
            Edit::Add { index, node } => {
                let mut message = encode_start(3, &path);
                encode_size(&mut message, *index);
                encode_text(&mut message, node);
                // No properties and no children.
                encode_size(&mut message, 0);
                encode_size(&mut message, 0);
                message
            }
        };
        Some(Self {
            group,
            report: frame(&message)?,
            asks_for_state: matches!(edit, Edit::Remove { .. }),
            path,
            edit,
        })
    }

    pub fn group(&self) -> Group {
        self.group
    }

    /// The message as the RØDECaster App sends it.
    pub fn report(&self) -> &[u8; 256] {
        &self.report
    }

    /// Never true for a sequence.
    pub fn is_same_setting(&self, other: &Self) -> bool {
        if self.group.is_sequence() || other.group.is_sequence() {
            return false;
        }
        match (&self.edit, &other.edit) {
            (
                Edit::Set { name, .. },
                Edit::Set {
                    name: other_name, ..
                },
            ) => self.path == other.path && name == other_name,
            _ => false,
        }
    }

    /// Whether the device has to send its state again after it.
    pub fn asks_for_state(&self) -> bool {
        self.asks_for_state
    }

    /// Whether the state tree already has this value. Like in `is_same_setting`,
    /// never true for a sequence.
    pub fn is_in(&self, tree: &Node) -> bool {
        if self.group.is_sequence() {
            return false;
        }
        match &self.edit {
            Edit::Set { name, value } => {
                tree.at(&self.path).and_then(|node| node.property(name)) == Some(value)
            }
            Edit::Remove { .. } | Edit::Add { .. } => false,
        }
    }

    /// The same change for the state tree of the app.
    pub fn change(&self) -> (Path, Change) {
        let change = match &self.edit {
            Edit::Set { name, value } => Change::PropertySet {
                name: (*name).to_owned(),
                value: value.clone(),
            },
            Edit::Remove { index } => Change::ChildRemoved { index: *index },
            Edit::Add { index, node } => Change::ChildAdded {
                index: *index,
                node: Node {
                    name: (*node).to_owned(),
                    properties: Vec::new(),
                    children: Vec::new(),
                },
            },
        };
        (self.path.clone(), change)
    }
}

/// The start of a message of this kind about the node at this path.
fn encode_start(kind: u8, path: &[usize]) -> Vec<u8> {
    let mut message = vec![kind];
    encode_size(&mut message, path.len());
    for index in path {
        encode_size(&mut message, *index);
    }
    message
}

/// The report with this message. `None` when it needs several; no setting has
/// such a value.
fn frame(message: &[u8]) -> Option<[u8; 256]> {
    let mut report = [0; 256];
    report[0] = 3;
    report[1..5].copy_from_slice(&u32::try_from(message.len()).ok()?.to_le_bytes());
    report[5..]
        .get_mut(..message.len())?
        .copy_from_slice(message);
    Some(report)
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

    /// The children with this id of the first node with the name `parent`.
    fn all_nested(
        &self,
        parent: &'static str,
        child: &'static str,
        key: &'static str,
        id: i32,
    ) -> impl Iterator<Item = (Spot, &'a Node)> + use<'a> {
        self.named(parent)
            .next()
            .into_iter()
            .flat_map(|(index, parent)| {
                let children = parent.children.iter().enumerate();
                children.map(move |(child, node)| {
                    let child = Some(child);
                    (Spot { index, child }, node)
                })
            })
            .filter(move |(_, node)| {
                node.name == child && node.property(key) == Some(&Value::Int(id))
            })
    }

    /// The same if there is exactly one. Other devices had several nodes for one
    /// place, and a write must not guess.
    fn nested(
        &self,
        parent: &'static str,
        child: &'static str,
        key: &'static str,
        id: i32,
    ) -> Option<(Spot, &'a Node)> {
        let mut found = self.all_nested(parent, child, key, id);
        found.next().filter(|_| found.next().is_none())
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
    /// What the device resets it to, in single precision.
    default: Option<f32>,
}

/// The node a property is in.
enum Place {
    Input,
    Mute,
    System,
    StreamMix,
    HeadphoneMix,
    Channel,
    /// The `PAD` of a pad.
    Pad,
    /// The `EFFECTS_PARAMETERS` of a pad.
    Voice,
    /// One for the whole device.
    Ducker,
}

const UNAVAILABLE: &str = "unavailable";

/// The level in a text such as `0.71|-1`.
fn level(text: &str) -> Option<f64> {
    let (level, _anchor) = text.split_once('|')?;
    level.parse().ok()
}

/// How a raw value reads. From `Percent` on, all are doubles from 0 to 1.
enum Unit {
    /// A double that is the amount itself.
    Direct {
        min: f64,
        max: f64,
        show: fn(f64) -> String,
    },
    /// An int that is the number itself.
    Whole {
        min: i32,
        max: i32,
    },
    /// An int for one of several names.
    Choice(&'static [(&'static str, i32)]),
    /// A double for one of several names: its index divided by `per_one`.
    Parts {
        names: &'static [&'static str],
        per_one: f64,
    },
    /// A text.
    Name,
    /// An int that is the value in dB, and its range.
    Decibel(fn(&Channel) -> Option<(i32, i32)>),
    Switch,
    /// A switch that is an int. All of `off` mean off; the first is written.
    Coded {
        on: i32,
        off: &'static [i32],
    },
    /// A switch that is true when it is off.
    Bypass,
    /// A bool: linked or not.
    Link,
    /// The `inputId` of the selected microphone.
    Selected,
    /// A text with the level from 0 to 1 and an anchor, like `0.71|-1`.
    LevelText,
    Percent,
    /// 1 to 10.
    Ninths,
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
        show: fn(f64) -> String,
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
        show: |amount| format!("{amount:.1} dB"),
    }
}

const fn hz(curve: Curve, min: f64, max: f64) -> Unit {
    Unit::Scaled {
        curve,
        min,
        max,
        show: |amount| three_digits(amount, "Hz", "kHz"),
    }
}

const fn ms(min: f64, max: f64) -> Unit {
    Unit::Scaled {
        curve: Curve::Logarithmic,
        min,
        max,
        show: |amount| three_digits(amount, "ms", "s"),
    }
}

const fn ratio(min: f64, max: f64) -> Unit {
    Unit::Scaled {
        curve: Curve::Square,
        min,
        max,
        show: |amount| format!("{amount:.1}:1"),
    }
}

/// An amount as short as an ear needs it, from 1000 on in the larger unit.
fn three_digits(amount: f64, unit: &str, large_unit: &str) -> String {
    // 999.6 would read 1000.
    let (amount, unit) = if amount.round() >= 1000.0 {
        (amount / 1000.0, large_unit)
    } else {
        (amount, unit)
    };
    let decimals = match amount {
        ..9.995 => 2,
        ..99.95 => 1,
        _ => 0,
    };
    format!("{amount:.decimals$} {unit}")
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
        default: None,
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
        default: None,
    }
}

const fn effect(label: &'static str, name: &'static str, unit: Unit) -> Property {
    Property {
        advanced: Some(true),
        ..processing(label, name, unit)
    }
}

/// A value of an effect. `SPEC.md` 4.5 has the evidence for the defaults.
const fn value(label: &'static str, name: &'static str, unit: Unit, default: f32) -> Property {
    Property {
        default: Some(default),
        ..effect(label, name, unit)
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

/// It changes nothing else, but puts 48 V on the input.
static PHANTOM: Property = changeable(
    "P48",
    "inputPower",
    Unit::Coded { on: 1, off: &[0] },
    Place::Input,
    Group::Input,
);
/// Either way, the device loads a preset. 0 is what the first dump had; the
/// RØDECaster App turns it off with 3.
static INSTRUMENT: Property = changeable(
    "Instrument",
    "inputMicrophoneType",
    Unit::Coded {
        on: 1,
        off: &[3, 0],
    },
    Place::Input,
    Group::Input,
);
static GAIN: Property = changeable(
    "Gain",
    "inputMicrophoneGain",
    Unit::Decibel(|channel| channel.gain),
    Place::Input,
    Group::Gain,
);
static INSTRUMENT_GAIN: Property = changeable(
    "Gain",
    "inputInstrumentGain",
    Unit::Decibel(|channel| channel.instrument),
    Place::Input,
    Group::Gain,
);
/// It silences only the microphone. `CHANNEL.channelOutputMute` is something
/// else: the mute button leaves it alone.
static MUTE: Property = shown("Mute", "emergencyMuteActive", Unit::Switch, Place::Mute);
/// Selecting a microphone in the RØDECaster App sends this and nothing else.
static SELECTION: Property = changeable(
    "Selected",
    SELECTED,
    Unit::Selected,
    Place::System,
    Group::Selection,
);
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
static PROCESSING: Property = processing("Processing", "channelBypassProcessing", Unit::Bypass);
/// Turned off, it makes the device reset the effects of the channel.
static ADVANCED: Property = processing("Advanced", "channelAdvancedProcessing", Unit::Switch);

static SIMPLE: [Property; 3] = [
    simple("Depth", "channelDepth"),
    simple("Sparkle", "channelSparkle"),
    simple("Punch", "channelPunch"),
];

/// What all three were in the first dump, and still are for headset and wireless.
const SIMPLE_WHEN_NEW: f64 = 0.6;

/// Each effect with its switch and its values.
static EFFECTS: [(Effect, Property, &[Property]); 7] = [
    (
        Effect::HighPass,
        effect("High-pass filter", "hpfOn", Unit::Switch),
        &[
            value(
                "Frequency",
                "hpfFrequency",
                hz(Curve::Square, 20.0, 200.0),
                0.527_046_26,
            ),
            value("Slope", "hpfSlope", Unit::Slope, 0.333_333_34),
        ],
    ),
    (
        Effect::DeEsser,
        effect("De-esser", "deesserOn", Unit::Switch),
        &[
            value("Threshold", "deesserThreshold", db(-60.0, 0.0), 0.666_666_7),
            value("Ratio", "deesserRatio", ratio(1.0, 10.0), 0.471_404_52),
            value("Attack", "deesserAttack", ms(0.1, 10.0), 0.422_549),
            value("Release", "deesserRelease", ms(50.0, 2000.0), 0.389_029_95),
            value("Gain", "deesserGain", db(0.0, 9.0), 0.0),
            value(
                "Frequency",
                "deesserFrequency",
                hz(Curve::Logarithmic, 1000.0, 8000.0),
                0.755_928_93,
            ),
        ],
    ),
    (
        Effect::NoiseGate,
        effect("Noise gate", "noiseGateOn", Unit::Switch),
        &[
            value("Threshold", "noiseGateThreshold", db(-60.0, 0.0), 0.25),
            value("Attack", "noiseGateAttack", ms(0.1, 1000.0), 0.619_280_34),
            value("Hold", "noiseGateHold", ms(50.0, 2000.0), 0.0),
            value(
                "Release",
                "noiseGateRelease",
                ms(50.0, 2000.0),
                0.375_803_68,
            ),
            value("Range", "noiseGateRange", Unit::Range, 0.3),
            value("Hysteresis", "noiseGateHysteresis", Unit::Percent, 0.2),
        ],
    ),
    (
        Effect::Compressor,
        effect("Compressor", "compressorOn", Unit::Switch),
        &[
            value(
                "Threshold",
                "compressorThreshold",
                db(-60.0, 0.0),
                0.666_666_7,
            ),
            value("Ratio", "compressorRatio", ratio(1.5, 4.5), 0.408_248_3),
            value("Attack", "compressorAttack", ms(0.1, 10.0), 0.422_549),
            value("Release", "compressorRelease", ms(5.0, 200.0), 0.389_029_95),
            value("Gain", "compressorGain", db(0.0, 9.0), 0.222_222_22),
        ],
    ),
    (
        Effect::Equalizer,
        effect("Equalizer", "eqOn", Unit::Switch),
        &[
            value(
                "Low",
                "eqLowShelf",
                hz(Curve::Square, 20.0, 200.0),
                0.666_666_7,
            ),
            value("Low gain", "eqLowGain", db(-12.0, 12.0), 0.5),
            value(
                "Mid",
                "eqMidBell",
                hz(Curve::Square, 200.0, 2000.0),
                0.333_333_34,
            ),
            value("Mid gain", "eqMidGain", db(-12.0, 12.0), 0.5),
            value(
                "High",
                "eqHighBell",
                hz(Curve::Square, 2000.0, 12000.0),
                0.894_427_2,
            ),
            value("High gain", "eqHighGain", db(-12.0, 12.0), 0.5),
        ],
    ),
    // One switch for both parts, in the RØDECaster App too.
    (
        Effect::Exciter,
        effect("Exciter", "aphexOn", Unit::Switch),
        &[
            value(
                "Big Bottom tune",
                "aphexBBTune",
                hz(Curve::Square, 60.0, 312.0),
                0.345_032_78,
            ),
            value("Big Bottom drive", "aphexBBDrive", Unit::Percent, 0.55),
            value(
                "Aural Exciter tune",
                "aphexAETune",
                hz(Curve::Square, 600.0, 5000.0),
                0.811_844_17,
            ),
            value("Aural Exciter harmonics", "aphexAEMix", Unit::Percent, 0.55),
        ],
    ),
    (
        Effect::Panning,
        effect("Panning", "channelPanOn", Unit::Switch),
        &[value("Pan", "channelPan", Unit::Pan, 0.5)],
    ),
];

impl Unit {
    fn amount(&self, raw: f64) -> f64 {
        match self {
            Self::Pan => 2.0 * raw - 1.0,
            Self::Slope => 6.0 + 6.0 * (3.0 * raw).round(),
            Self::Range => (100.0 * (1.0 - raw).sqrt()).round() - 100.0,
            Self::Scaled {
                curve, min, max, ..
            } => match curve {
                Curve::Linear => min + (max - min) * (raw * 100.0).round() / 100.0,
                Curve::Square => min + (max - min) * raw * raw,
                Curve::Logarithmic => min * (max / min).powf(raw),
            },
            _ => raw,
        }
    }

    /// Whether a switch is on. `None` for anything else and for an unexpected value.
    fn switch(&self, value: &Value) -> Option<bool> {
        match (self, value) {
            (Self::Switch | Self::Link, Value::Bool(on)) => Some(*on),
            (Self::Bypass, Value::Bool(off)) => Some(!off),
            (Self::Coded { on, .. }, Value::Int(code)) if code == on => Some(true),
            (Self::Coded { off, .. }, Value::Int(code)) if off.contains(code) => Some(false),
            _ => None,
        }
    }

    /// How many steps of a slider make up 1 of the raw value.
    fn steps_per_one(&self) -> f64 {
        match self {
            Self::Decibel(_) | Self::Whole { .. } => 1.0,
            Self::Slope => 3.0,
            Self::Ninths => 9.0,
            Self::Direct { .. } => 10.0,
            _ => 100.0,
        }
    }

    /// `None` when the value has another type or range than expected.
    fn show(&self, value: &Value) -> Option<String> {
        if let Some(on) = self.switch(value) {
            let words = match (self, on) {
                (Self::Link, true) => "linked",
                (Self::Link, false) => "not linked",
                (_, true) => "on",
                (_, false) => "off",
            };
            return Some(words.into());
        }
        match (self, value) {
            (Self::Decibel(_), Value::Int(v)) => Some(format!("{v} dB")),
            (Self::Whole { .. }, Value::Int(v)) => Some(v.to_string()),
            (Self::Name, Value::Text(name)) => Some(name.clone()),
            (Self::Choice(_) | Self::Parts { .. }, value) => {
                self.names().nth(self.chosen(value)?).map(Into::into)
            }
            (Self::LevelText, Value::Text(text)) => Self::Percent.show_raw(level(text)?),
            (_, Value::Double(raw)) => self.show_raw(*raw),
            _ => None,
        }
    }

    fn show_raw(&self, raw: f64) -> Option<String> {
        if let Self::Direct { show, .. } = self {
            // The sum turns -0.0 into 0.0.
            let shown = (raw * 10.0).round() / 10.0 + 0.0;
            return raw.is_finite().then(|| show(shown));
        }
        if !(0.0..=1.0).contains(&raw) {
            return None;
        }
        let percent = (raw * 100.0).round();
        Some(match self {
            Self::Decibel(_)
            | Self::Switch
            | Self::Coded { .. }
            | Self::Bypass
            | Self::Link
            | Self::Selected
            | Self::LevelText
            | Self::Direct { .. }
            | Self::Whole { .. }
            | Self::Choice(_)
            | Self::Parts { .. }
            | Self::Name => return None,
            Self::Percent => format!("{percent} %"),
            Self::Ninths => format!("{}", (raw * 9.0).round() + 1.0),
            Self::Pan if percent < 50.0 => format!("left {} %", 100.0 - 2.0 * percent),
            Self::Pan if percent > 50.0 => format!("right {} %", 2.0 * percent - 100.0),
            Self::Pan => "center".into(),
            Self::Slope => format!("{} dB/Oct", self.amount(raw)),
            Self::Range => format!("{:.1} dB", self.amount(raw)),
            Self::Scaled { show, .. } => show(self.amount(raw)),
        })
    }
}
