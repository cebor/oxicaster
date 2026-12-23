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

/// A property of the node that has `name` and, when several share the name, the
/// property and value in `key`. Positions in the tree are never used: they
/// differ between devices and firmware versions.
struct Place {
    name: &'static str,
    key: Option<(&'static str, i32)>,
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
                node.name == place.name
                    && place
                        .key
                        .is_none_or(|(key, id)| node.property(key) == Some(&Value::Int(id)))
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
            key: Some(("inputId", input)),
            property: "inputMicrophoneGain",
            unit: Unit::Decibel,
        }),
        confirmed: Some(confirmed),
    }
}

/// Source: CasterManager c01b150, `state_manager.py`.
const fn effect(
    input: i32,
    label: &'static str,
    property: &'static str,
    confirmed: Option<&'static str>,
) -> Item {
    Item {
        label,
        place: Some(Place {
            name: "CHANNEL",
            key: Some(("channelInputSource", input)),
            property,
            unit: Unit::OnOff,
        }),
        confirmed,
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

/// The mute button of the Streamer X. It silences only the microphone.
/// `CHANNEL.channelOutputMute` stays out: the button leaves it alone, and the
/// sources contradict each other (rodey reads `true` as audible, CasterManager
/// writes `true` to mute).
const MUTE: Item = Item {
    label: "Mute",
    place: Some(Place {
        name: "EMERGENCYMUTE",
        key: None,
        property: "emergencyMuteActive",
        unit: Unit::OnOff,
    }),
    confirmed: Some(
        "dumps of 2026-12-23: false -> true -> false when Felix pressed the mute button",
    ),
};

const fn voice(
    input: i32,
    gain_confirmed: &'static str,
    effects: Option<&'static str>,
) -> [Item; 8] {
    [
        gain(input, gain_confirmed),
        MIX_LEVEL,
        effect(input, "Noise gate", "noiseGateOn", effects),
        effect(input, "Compressor", "compressorOn", effects),
        effect(input, "De-esser", "deesserOn", effects),
        effect(input, "Equalizer", "eqOn", effects),
        effect(input, "High-pass filter", "hpfOn", effects),
        effect(input, "Aphex", "aphexOn", effects),
    ]
}

const MICROPHONE: [Item; 9] = {
    let [gain, mix_level, gate, compressor, deesser, eq, hpf, aphex] = voice(
        0,
        "dumps of 2026-12-23: 54 -> 46 when Felix turned the microphone down",
        Some(
            "dumps of 2026-12-23 show them; USB recording of the same day: \
             the RØDECaster App sets them when Felix switches the effects",
        ),
    );
    [
        gain, MUTE, mix_level, gate, compressor, deesser, eq, hpf, aphex,
    ]
};
const HEADSET: [Item; 8] = voice(
    1,
    "dumps of 2026-12-23 show it; 15 -> 14 -> 15 live when Felix selected the headset and turned the gain",
    None,
);

const WIRELESS: [Item; 2] = [
    gain(
        2,
        "dumps of 2026-12-23 show it; 0 -> 12 live when Felix selected wireless and turned the gain",
    ),
    MIX_LEVEL,
];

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
