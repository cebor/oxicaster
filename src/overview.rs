//! What the channel overview shows, and how sure we are of each property.

use crate::state::{Node, Value};

/// A value of the overview.
pub struct Item {
    pub label: &'static str,
    /// Where it is said to be; `None` while no source tells how to find it.
    place: Option<Place>,
    /// The dump of a Streamer X that shows the property, and the control that
    /// moved it. An item without it never shows a value.
    confirmed: Option<&'static str>,
}

/// A property of the node that has `name` and whose `key` is `id`. Positions in
/// the tree are never used: they differ between devices and firmware versions.
struct Place {
    name: &'static str,
    key: &'static str,
    id: i32,
    property: &'static str,
    unit: Unit,
}

enum Unit {
    Decibel,
    OnOff,
}

pub struct Channel {
    pub name: &'static str,
    pub items: &'static [Item],
}

pub enum Reading {
    Unconfirmed,
    /// The device does not have the property, or not with the expected type.
    Unavailable,
    Value(String),
}

impl Item {
    pub fn read(&self, tree: &Node, assume_confirmed: bool) -> Reading {
        let Some(place) = &self.place else {
            return Reading::Unconfirmed;
        };
        if self.confirmed.is_none() && !assume_confirmed {
            return Reading::Unconfirmed;
        }
        let value = tree
            .children
            .iter()
            .find(|node| {
                node.name == place.name && node.property(place.key) == Some(&Value::Int(place.id))
            })
            .and_then(|node| node.property(place.property));
        match (&place.unit, value) {
            (Unit::Decibel, Some(Value::Int(v))) => Reading::Value(format!("{v} dB")),
            (Unit::OnOff, Some(Value::Bool(v))) => {
                Reading::Value(if *v { "on" } else { "off" }.into())
            }
            _ => Reading::Unavailable,
        }
    }
}

/// Source: CasterManager c01b150, `state_manager.py`.
const fn gain(input: i32, confirmed: &'static str) -> Item {
    Item {
        label: "Gain",
        place: Some(Place {
            name: "INPUTSOURCE",
            key: "inputId",
            id: input,
            property: "inputMicrophoneGain",
            unit: Unit::Decibel,
        }),
        confirmed: Some(confirmed),
    }
}

/// Source: CasterManager c01b150, `state_manager.py`.
const fn effect(input: i32, label: &'static str, property: &'static str) -> Item {
    Item {
        label,
        place: Some(Place {
            name: "CHANNEL",
            key: "channelInputSource",
            id: input,
            property,
            unit: Unit::OnOff,
        }),
        confirmed: None,
    }
}

/// `STREAMERXSTREAMMIX.streammixmixLevel`. The sources find the node only by its
/// position (CasterManager c01b150, OpenStentor d3a26ac); a dump has to show
/// what tells the nodes apart.
const MIX_LEVEL: Item = Item {
    label: "Mix level",
    place: None,
    confirmed: None,
};

const fn voice(input: i32, gain_confirmed: &'static str) -> [Item; 8] {
    [
        gain(input, gain_confirmed),
        MIX_LEVEL,
        effect(input, "Noise gate", "noiseGateOn"),
        effect(input, "Compressor", "compressorOn"),
        effect(input, "De-esser", "deesserOn"),
        effect(input, "Equalizer", "eqOn"),
        effect(input, "High-pass filter", "hpfOn"),
        effect(input, "Aphex", "aphexOn"),
    ]
}

const MICROPHONE: [Item; 8] = voice(
    0,
    "dumps of 2026-12-23: 54 -> 46 when Felix turned the microphone down",
);
const HEADSET: [Item; 8] = voice(
    1,
    "dumps of 2026-12-23 show it; 15 -> 14 -> 15 live when Felix selected the headset and turned the gain",
);

const WIRELESS: [Item; 2] = [
    gain(
        2,
        "dumps of 2026-12-23 show it; 0 -> 12 live when Felix selected wireless and turned the gain",
    ),
    MIX_LEVEL,
];

/// `channelOutputMute` is missing on purpose: rodey reads `true` as audible,
/// CasterManager writes `true` to mute. The mute button of the Streamer X leaves
/// it alone and sets `EMERGENCYMUTE.emergencyMuteActive` (dumps of 2026-12-23).
pub static CHANNELS: [Channel; 7] = [
    Channel {
        name: "Microphone",
        items: &MICROPHONE,
    },
    Channel {
        name: "Headset",
        items: &HEADSET,
    },
    Channel {
        name: "Wireless",
        items: &WIRELESS,
    },
    Channel {
        name: "Pads",
        items: &[MIX_LEVEL],
    },
    Channel {
        name: "USB 1",
        items: &[MIX_LEVEL],
    },
    Channel {
        name: "USB 2",
        items: &[MIX_LEVEL],
    },
    Channel {
        name: "HDMI",
        items: &[MIX_LEVEL],
    },
];
