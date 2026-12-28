//! What every setting reads and writes, without a window. The messages are put
//! together by hand here, so that a mistake of the encoder shows.

use std::path::Path;

use super::{
    ChannelReading, Control, Effect, Function, Kind, MicrophoneReading, MixerReading, PadReading,
    Reading, STORAGE, Setting, Slot, Source, Write, in_storage, is_in_transfer_mode, is_remounted,
    read, read_pads, remount, select, transfer_mode,
};
use crate::samples::{EFFECT, MIDI, MIXER, SOUND, add, pad, set, streamer_x, voices, with_pad};
use crate::state::{Change, Message, Node, Value};

/// The message of a write, unpacked from its report.
#[track_caller]
fn sent(write: Option<Write>) -> Vec<u8> {
    let write = write.expect("nothing to write");
    let report = write.report();
    assert_eq!(report[0], 3);
    let length = u32::from_le_bytes(report[1..5].try_into().unwrap()) as usize;
    let (message, padding) = report[5..].split_at(length);
    assert!(padding.iter().all(|byte| *byte == 0));
    message.to_vec()
}

/// The message that sets a property.
fn expected(path: &[u8], name: &str, value: &Value) -> Vec<u8> {
    let mut message = vec![1, 1, path.len() as u8];
    for index in path {
        match index {
            0 => message.push(0),
            index => message.extend([1, *index]),
        }
    }
    message.extend(name.as_bytes());
    message.push(0);
    let content = match value {
        Value::Int(v) => [&[1][..], &v.to_le_bytes()].concat(),
        Value::Bool(true) => vec![2],
        Value::Bool(false) => vec![3],
        Value::Double(v) => [&[4][..], &v.to_le_bytes()].concat(),
        Value::Text(v) => [&[5][..], v.as_bytes(), &[0]].concat(),
        _ => panic!("no setting has {value:?}"),
    };
    message.extend([1, content.len() as u8]);
    message.extend(content);
    message
}

/// The double the RØDECaster App sends: in single precision.
fn level(v: f32) -> Value {
    Value::Double(f64::from(v))
}

fn text(v: &str) -> Value {
    Value::Text(v.to_owned())
}

/// Source, stream level, headphone level and link.
const MIXES: [(Source, u8, u8); 7] = [
    (Source::Microphone, 179, 59),
    (Source::Headset, 180, 69),
    (Source::Wireless, 181, 79),
    (Source::Pads, 182, 169),
    (Source::Usb1, 183, 129),
    (Source::Hdmi, 184, 139),
    (Source::Usb2, 185, 149),
];

/// Source, `CHANNEL` and `INPUTSOURCE`.
const MICROPHONES: [(Source, u8, u8); 3] = [
    (Source::Microphone, 28, 191),
    (Source::Headset, 29, 192),
    (Source::Wireless, 30, 193),
];

/// Each effect with its switch and its values.
const EFFECTS: [(Effect, &str, &[&str]); 7] = [
    (Effect::HighPass, "hpfOn", &["hpfFrequency", "hpfSlope"]),
    (
        Effect::DeEsser,
        "deesserOn",
        &[
            "deesserThreshold",
            "deesserRatio",
            "deesserAttack",
            "deesserRelease",
            "deesserGain",
            "deesserFrequency",
        ],
    ),
    (
        Effect::NoiseGate,
        "noiseGateOn",
        &[
            "noiseGateThreshold",
            "noiseGateAttack",
            "noiseGateHold",
            "noiseGateRelease",
            "noiseGateRange",
            "noiseGateHysteresis",
        ],
    ),
    (
        Effect::Compressor,
        "compressorOn",
        &[
            "compressorThreshold",
            "compressorRatio",
            "compressorAttack",
            "compressorRelease",
            "compressorGain",
        ],
    ),
    (
        Effect::Equalizer,
        "eqOn",
        &[
            "eqLowShelf",
            "eqLowGain",
            "eqMidBell",
            "eqMidGain",
            "eqHighBell",
            "eqHighGain",
        ],
    ),
    (
        Effect::Exciter,
        "aphexOn",
        &["aphexBBTune", "aphexBBDrive", "aphexAETune", "aphexAEMix"],
    ),
    (Effect::Panning, "channelPanOn", &["channelPan"]),
];

fn channel(tree: &Node, source: Source) -> ChannelReading {
    let mut channels = read(tree).into_iter();
    channels.find(|channel| channel.source == source).unwrap()
}

fn microphone(tree: &Node, source: Source) -> MicrophoneReading {
    channel(tree, source).microphone.unwrap()
}

/// The setting of a microphone with this property, for an effect.
fn effect_setting(tree: &Node, source: Source, name: &str) -> Setting {
    let effects = microphone(tree, source).effects;
    let mut settings = effects
        .iter()
        .flat_map(|effect| std::iter::once(&effect.switch).chain(&effect.values))
        .map(|reading| reading.setting);
    settings.find(|setting| setting.name() == name).unwrap()
}

/// Advanced on and all effect values in the middle, for the three microphones.
fn advanced() -> Node {
    let mut tree = streamer_x();
    for (_, node, _) in MICROPHONES {
        let path = [usize::from(node)];
        let on = Value::Bool(true);
        set(&mut tree, &path, "channelAdvancedProcessing", on);
        for name in EFFECTS.iter().flat_map(|(.., values)| *values) {
            set(&mut tree, &path, name, Value::Double(0.5));
        }
    }
    tree
}

/// The levels of all sources in the middle, and not linked.
fn unlinked() -> Node {
    let mut tree = streamer_x();
    for (_, stream, headphones) in MIXES {
        let (stream, headphones) = ([usize::from(stream)], [usize::from(headphones)]);
        set(&mut tree, &stream, "streammixmixLevel", Value::Double(0.5));
        let half = text("0.5|-1");
        set(&mut tree, &headphones, "mixLevelWithAnchor", half);
        set(&mut tree, &headphones, "mixLink", Value::Bool(false));
    }
    tree
}

#[test]
fn every_setting_of_a_channel_goes_to_its_own_node() {
    let tree = unlinked();
    for (source, stream, headphones) in MIXES {
        let reading = channel(&tree, source);
        assert_eq!(
            sent(reading.stream.setting.slide(&tree, 0.51)),
            expected(&[stream], "streammixmixLevel", &level(0.51))
        );
        assert_eq!(
            sent(reading.headphones.setting.slide(&tree, 0.49)),
            expected(&[headphones], "mixLevelWithAnchor", &text("0.49|-1"))
        );
        assert_eq!(
            sent(reading.link.setting.switch(&tree, true)),
            expected(&[headphones], "mixLink", &Value::Bool(true))
        );
    }

    let tree = advanced();
    for ((source, node, input), gain) in MICROPHONES.into_iter().zip([54, 15, 0]) {
        let reading = microphone(&tree, source);
        assert_eq!(
            sent(reading.gain.setting.slide(&tree, f64::from(gain + 1))),
            expected(&[input], "inputMicrophoneGain", &Value::Int(gain + 1))
        );
        assert_eq!(
            sent(reading.processing.setting.switch(&tree, false)),
            expected(&[node], "channelBypassProcessing", &Value::Bool(true))
        );
        assert_eq!(
            sent(reading.advanced.setting.switch(&tree, false)),
            expected(&[node], "channelAdvancedProcessing", &Value::Bool(false))
        );

        assert_eq!(reading.effects.len(), EFFECTS.len());
        for (effect, (kind, switch, values)) in reading.effects.iter().zip(EFFECTS) {
            assert_eq!(effect.effect, kind);
            assert_eq!(
                sent(effect.switch.setting.switch(&tree, true)),
                expected(&[node], switch, &Value::Bool(true))
            );
            let names: Vec<_> = effect.values.iter().map(|v| v.setting.name()).collect();
            assert_eq!(names, values);
            for value in &effect.values {
                let name = value.setting.name();
                let (to, written) = match name {
                    "hpfSlope" => (1.0 / 3.0, level(1.0_f32 / 3.0)),
                    _ => (0.51, level(0.51)),
                };
                assert_eq!(
                    sent(value.setting.slide(&tree, to)),
                    expected(&[node], name, &written)
                );
            }
        }

        // Only one input has the jack for microphones and instruments.
        let has_jack = source == Source::Microphone;
        assert_eq!(reading.phantom.is_some(), has_jack);
        assert_eq!(reading.instrument.is_some(), has_jack);
        for (switch, name) in [
            (reading.phantom, "inputPower"),
            (reading.instrument, "inputMicrophoneType"),
        ] {
            let Some(switch) = switch else { continue };
            assert_eq!(
                sent(switch.setting.switch(&tree, true)),
                expected(&[input], name, &Value::Int(1))
            );
        }
    }
}

#[test]
fn select_writes_the_input_of_the_microphone() {
    let tree = streamer_x();
    assert_eq!(
        sent(select(&tree, Source::Headset)),
        expected(&[15], "systemChannelSelected", &Value::Int(1))
    );
    assert!(select(&tree, Source::Pads).is_none());
}

/// Whether a slider stops at these values.
#[track_caller]
fn stops_at(tree: &Node, setting: Setting, path: &[u8], ends: [Value; 2]) {
    for (to, end) in [-1000.0, 1000.0].into_iter().zip(ends) {
        let wanted = expected(path, setting.name(), &end);
        assert_eq!(sent(setting.slide(tree, to)), wanted, "{}", setting.id());
    }
}

#[test]
fn sliders_stop_at_their_ends() {
    let mut tree = advanced();
    for ((source, node, input), (min, max)) in
        MICROPHONES.into_iter().zip([(0, 76), (0, 40), (-24, 12)])
    {
        let reading = microphone(&tree, source);
        let ends = [Value::Int(min), Value::Int(max)];
        stops_at(&tree, reading.gain.setting, &[input], ends);
        for value in reading.effects.iter().flat_map(|effect| &effect.values) {
            let ends = [Value::Double(0.0), Value::Double(1.0)];
            stops_at(&tree, value.setting, &[node], ends);
        }
    }
    for (source, _, headphones) in MIXES {
        let path = usize::from(headphones);
        set(&mut tree, &[path], "mixLevelWithAnchor", text("0.5|-1"));
        let setting = channel(&tree, source).headphones.setting;
        let ends = [text("0|-1"), text("1|-1")];
        stops_at(&tree, setting, &[headphones], ends);
    }

    set(&mut tree, &[191], "inputMicrophoneType", Value::Int(1));
    let gain = microphone(&tree, Source::Microphone).gain.setting;
    assert_eq!(gain.name(), "inputInstrumentGain");
    stops_at(&tree, gain, &[191], [Value::Int(0), Value::Int(76)]);
}

#[test]
fn the_anchor_of_a_headphone_level_stays() {
    let mut tree = streamer_x();
    set(&mut tree, &[59], "mixLevelWithAnchor", text("0.7|3"));
    let setting = channel(&tree, Source::Microphone).headphones.setting;
    assert_eq!(
        sent(setting.slide(&tree, 0.71)),
        expected(&[59], "mixLevelWithAnchor", &text("0.71|3"))
    );
}

fn is_locked(tree: &Node, reading: &Reading) -> bool {
    let setting = reading.setting;
    let writes = [
        setting.keep(tree),
        setting.restore(tree),
        setting.slide(tree, 0.5),
        setting.switch(tree, true),
        setting.switch(tree, false),
        setting.choose(tree, 0),
        setting.rename(tree, "x"),
    ];
    let is_locked = reading.control.is_none();
    let any = writes.iter().any(Option::is_some);
    assert_eq!(is_locked, !any, "{}", reading.title);
    is_locked
}

#[test]
fn only_the_allowlist_is_written() {
    let tree = streamer_x();
    let mute = microphone(&tree, Source::Microphone).mute.unwrap();
    assert_eq!(mute.text, "off");
    assert!(is_locked(&tree, &mute));
}

#[test]
fn advanced_decides_which_effect_settings_are_open() {
    let mut tree = advanced();
    for is_advanced in [true, false] {
        let on = Value::Bool(is_advanced);
        set(&mut tree, &[28], "channelAdvancedProcessing", on);
        let reading = microphone(&tree, Source::Microphone);
        for simple in &reading.simple {
            assert_eq!(is_locked(&tree, simple), is_advanced, "{}", simple.title);
        }
        for effect in &reading.effects {
            for reading in std::iter::once(&effect.switch).chain(&effect.values) {
                assert_eq!(is_locked(&tree, reading), !is_advanced, "{}", reading.title);
            }
        }
    }
}

#[test]
fn an_unexpected_value_is_never_written() {
    let mut tree = advanced();
    set(&mut tree, &[28], "eqLowGain", Value::Int(1));
    set(&mut tree, &[28], "eqMidGain", Value::Double(1.5));
    set(&mut tree, &[191], "inputMicrophoneGain", Value::Int(77));
    set(&mut tree, &[191], "inputPower", Value::Int(-1));
    set(&mut tree, &[191], "inputMicrophoneType", Value::Int(5));
    let reading = microphone(&tree, Source::Microphone);
    let equalizer = reading.effect(Effect::Equalizer).unwrap();
    for (reading, shown) in [
        (equalizer.value("eqLowGain").unwrap(), "unavailable"),
        (equalizer.value("eqMidGain").unwrap(), "unavailable"),
        (&reading.gain, "77 dB"),
        (reading.phantom.as_ref().unwrap(), "unavailable"),
        (reading.instrument.as_ref().unwrap(), "unavailable"),
    ] {
        assert_eq!(reading.text, shown, "{}", reading.title);
        assert!(is_locked(&tree, reading), "{}", reading.title);
    }
}

#[test]
fn another_layout_locks_the_mix_levels_only() {
    let mut tree = streamer_x();
    assert!(tree.apply(&[], Change::ChildMoved { from: 31, to: 32 }));
    for channel in read(&tree) {
        for mix in [&channel.stream, &channel.headphones, &channel.link] {
            assert_eq!(mix.text, "unavailable", "{}", mix.title);
            assert!(is_locked(&tree, mix), "{}", mix.title);
        }
    }
    let gain = microphone(&tree, Source::Microphone).gain.setting;
    assert_eq!(
        sent(gain.slide(&tree, 55.0)),
        expected(&[191], "inputMicrophoneGain", &Value::Int(55))
    );
}

#[test]
fn restore_brings_back_the_exact_default() {
    let new = streamer_x();
    for name in EFFECTS.iter().flat_map(|(.., values)| *values) {
        let mut tree = new.clone();
        set(&mut tree, &[28], name, Value::Double(0.9));
        let setting = effect_setting(&tree, Source::Microphone, name);
        let default = new.at(&[28]).unwrap().property(name).unwrap();
        assert_eq!(
            sent(setting.restore(&tree)),
            expected(&[28], name, default),
            "{name}"
        );
    }
}

const PAD: [u8; 2] = [217, 8];
const VOICES: [u8; 2] = [219, 2];

/// The pad of `with_pad`.
fn read_pad(tree: &Node) -> PadReading {
    let [_, pad, ..] = read_pads(tree, 2);
    pad.unwrap()
}

/// All settings of the pad of `with_pad`.
fn pad_readings(tree: &Node) -> Vec<Reading> {
    let pad = read_pad(tree);
    let mut readings = vec![pad.name, pad.color];
    match pad.function {
        Function::Effect { trigger, voices } => {
            readings.push(trigger.reading);
            for voice in voices {
                readings.push(voice.switch);
                readings.extend(voice.values);
            }
        }
        Function::Mixer {
            trigger,
            mode,
            does,
        } => {
            readings.extend([trigger.reading, mode]);
            match does {
                Some(MixerReading::Censor { trim, .. }) => readings.push(trim),
                Some(MixerReading::Fade { out, into, exclude }) => {
                    readings.extend([out, into, exclude]);
                }
                Some(MixerReading::Ducking { depth }) => readings.push(depth),
                None => {}
            }
        }
        Function::Midi {
            trigger,
            custom,
            message,
            send,
            values,
            ..
        } => {
            readings.extend([trigger.reading, custom, message, send]);
            readings.extend(values);
        }
        Function::Sound {
            mode,
            repeats,
            replay,
            ..
        } => readings.extend([mode, repeats, replay]),
        Function::Unknown => {}
    }
    readings
}

#[track_caller]
fn pad_setting(tree: &Node, name: &str) -> Setting {
    let readings = pad_readings(tree);
    let mut settings = readings.iter().map(|reading| reading.setting);
    settings.find(|setting| setting.name() == name).unwrap()
}

/// A pad with this function: censor 0, fade 2, ducking 4.
fn with_mode(mode: i32) -> Node {
    let mut tree = with_pad(MIXER);
    set(&mut tree, &[217, 8], "padMixerMode", Value::Int(mode));
    tree
}

#[test]
fn every_choice_of_a_pad_has_its_code() {
    let colors: Vec<_> = (0..12).collect();
    for (kind, name, codes) in [
        (EFFECT, "padColourIndex", &colors[..]),
        (EFFECT, "padEffectTriggerMode", &[0, 1]),
        (MIXER, "padMixerTriggerMode", &[0, 1]),
        (MIXER, "padMixerMode", &[0, 2, 4]),
        (MIDI, "padTriggerMode", &[0, 1]),
        (MIDI, "padTriggerSend", &[2, 0, 1]),
        (MIDI, "padTriggerType", &[0, 1]),
        (SOUND, "padPlayMode", &[0, 1, 2]),
    ] {
        let tree = with_pad(kind);
        let setting = pad_setting(&tree, name);
        assert_eq!(setting.choices().count(), codes.len(), "{name}");
        for (index, code) in codes.iter().enumerate() {
            assert_eq!(
                sent(setting.choose(&tree, index)),
                expected(&PAD, name, &Value::Int(*code))
            );
        }
        assert!(setting.choose(&tree, codes.len()).is_none(), "{name}");
    }

    let tree = with_pad(EFFECT);
    for (name, count, per_one) in [("reverbModel", 5, 5.0_f32), ("robotMix", 3, 3.0)] {
        let setting = pad_setting(&tree, name);
        assert_eq!(setting.choices().count(), count, "{name}");
        for index in 0..count {
            assert_eq!(
                sent(setting.choose(&tree, index)),
                expected(&VOICES, name, &level(index as f32 / per_one))
            );
        }
        assert!(setting.choose(&tree, count).is_none(), "{name}");
    }

    // The pictures in `app/pads/functions.rs` rely on this order.
    let rooms: Vec<_> = pad_setting(&tree, "reverbModel").choices().collect();
    assert_eq!(
        rooms,
        [
            "Small room",
            "Medium room",
            "Large room",
            "Small hall",
            "Large hall"
        ]
    );
    let modes: Vec<_> = pad_setting(&with_pad(MIXER), "padMixerMode")
        .choices()
        .collect();
    assert_eq!(modes, ["Censor", "Fade in/out", "Ducking"]);
}

#[test]
fn every_value_of_a_pad_goes_to_its_own_property() {
    let tree = with_pad(EFFECT);
    for name in [
        "reverbMix",
        "reverbLowCut",
        "reverbHighCut",
        "echoMix",
        "echoLowCut",
        "echoHighCut",
        "echoDelay",
        "echoDecay",
    ] {
        assert_eq!(
            sent(pad_setting(&tree, name).slide(&tree, 0.51)),
            expected(&VOICES, name, &level(0.51))
        );
    }
    for (name, to, written) in [
        ("pitchShiftSemitones", 3.1, level(3.1)),
        ("distortionIntensity", 4.0 / 9.0, level(4.0 / 9.0)),
    ] {
        assert_eq!(
            sent(pad_setting(&tree, name).slide(&tree, to)),
            expected(&VOICES, name, &written)
        );
    }
    for name in [
        "reverbOn",
        "echoOn",
        "distortionOn",
        "robotOn",
        "voiceDisguiseOn",
        "pitchShiftOn",
    ] {
        assert_eq!(
            sent(pad_setting(&tree, name).switch(&tree, true)),
            expected(&VOICES, name, &Value::Bool(true))
        );
    }

    for (mode, path, name) in [(0, &PAD[..], "padGain"), (4, &[1][..], "duckerDepth")] {
        let tree = with_mode(mode);
        assert_eq!(
            sent(pad_setting(&tree, name).slide(&tree, -5.9)),
            expected(path, name, &level(-5.9))
        );
    }
    let tree = with_mode(2);
    for name in ["padMixerFadeOutSeconds", "padMixerFadeInSeconds"] {
        assert_eq!(
            sent(pad_setting(&tree, name).slide(&tree, 1.6)),
            expected(&PAD, name, &level(1.6))
        );
    }
    let exclude = "padMixerFadeExcludeHost";
    assert_eq!(
        sent(pad_setting(&tree, exclude).switch(&tree, true)),
        expected(&PAD, exclude, &Value::Bool(true))
    );

    let tree = with_pad(SOUND);
    for name in ["padLoop", "padReplay"] {
        assert_eq!(
            sent(pad_setting(&tree, name).switch(&tree, true)),
            expected(&PAD, name, &Value::Bool(true))
        );
    }

    let mut tree = with_pad(MIDI);
    let custom = "padTriggerCustom";
    assert_eq!(
        sent(pad_setting(&tree, custom).switch(&tree, true)),
        expected(&PAD, custom, &Value::Bool(true))
    );
    // Control or note: the property is the same.
    for message in [0, 1] {
        set(&mut tree, &[217, 8], "padTriggerType", Value::Int(message));
        for name in [
            "padTriggerControl",
            "padTriggerChannel",
            "padTriggerOn",
            "padTriggerOff",
        ] {
            assert_eq!(
                sent(pad_setting(&tree, name).slide(&tree, 7.0)),
                expected(&PAD, name, &Value::Int(7))
            );
        }
    }
}

#[test]
fn values_of_a_pad_stop_at_their_ends() {
    let double = |min, max| [Value::Double(min), Value::Double(max)];
    let int = |min, max| [Value::Int(min), Value::Int(max)];
    let effect = with_pad(EFFECT);
    let midi = with_pad(MIDI);
    let seven_bits = || int(0, 127);
    for (tree, path, name, ends) in [
        (
            &effect,
            &VOICES[..],
            "pitchShiftSemitones",
            double(-12.0, 12.0),
        ),
        (&with_mode(0), &PAD, "padGain", double(-24.0, 0.0)),
        (
            &with_mode(2),
            &PAD,
            "padMixerFadeOutSeconds",
            double(0.0, 3.0),
        ),
        (
            &with_mode(2),
            &PAD,
            "padMixerFadeInSeconds",
            double(0.0, 3.0),
        ),
        (&with_mode(4), &[1], "duckerDepth", double(-12.0, 0.0)),
        (&midi, &PAD, "padTriggerControl", seven_bits()),
        (&midi, &PAD, "padTriggerOn", seven_bits()),
        (&midi, &PAD, "padTriggerOff", seven_bits()),
        (&midi, &PAD, "padTriggerChannel", int(1, 16)),
    ] {
        stops_at(tree, pad_setting(tree, name), path, ends);
    }
}

#[test]
fn a_pad_is_found_by_its_index() {
    let mut tree = with_pad(MIXER);
    add(&mut tree, &[217], 0, pad(8, MIXER));
    assert_eq!(
        sent(pad_setting(&tree, "padGain").slide(&tree, -5.9)),
        expected(&[217, 9], "padGain", &level(-5.9))
    );
}

#[test]
fn two_nodes_for_one_place_are_locked() {
    let mut tree = with_pad(EFFECT);
    add(&mut tree, &[219], 3, voices(9));
    for reading in pad_readings(&tree) {
        // Only the voice effects are there twice: the pad itself can be changed.
        let is_of_pad = reading.setting.name().starts_with("pad");
        assert_eq!(is_locked(&tree, &reading), !is_of_pad, "{}", reading.title);
    }

    add(&mut tree, &[217], 9, pad(9, EFFECT));
    assert!(matches!(read_pad(&tree).function, Function::Unknown));
    for reading in pad_readings(&tree) {
        assert!(is_locked(&tree, &reading), "{}", reading.title);
    }
}

#[test]
fn the_back_channel_is_never_offered() {
    for code in [1, 3] {
        let tree = with_mode(code);
        let readings = pad_readings(&tree);
        let mode = readings
            .iter()
            .find(|reading| reading.setting.name() == "padMixerMode")
            .unwrap();
        assert_eq!(mode.text, "unavailable");
        assert!(is_locked(&tree, mode));
        for index in 0..4 {
            assert!(mode.setting.choose(&tree, index).is_none());
        }
    }
}

#[test]
fn a_name_has_a_limit() {
    let tree = with_pad(EFFECT);
    let name = read_pad(&tree).name;
    assert!(matches!(name.control, Some(Control::Text)));
    let longest = "é".repeat(40);
    assert_eq!(
        sent(name.setting.rename(&tree, &longest)),
        expected(&PAD, "padName", &text(&longest))
    );
    assert!(name.setting.rename(&tree, &"x".repeat(41)).is_none());
    assert!(name.setting.rename(&tree, "a\nb").is_none());
}

#[test]
fn clearing_takes_only_pads_that_are_off() {
    let slot = Slot::new(2, 1);
    for kind in [SOUND, EFFECT, MIXER, MIDI] {
        let clear = slot.clear(&with_pad(kind));
        assert_eq!(sent(clear), [4, 1, 1, 1, 0xd9, 1, 8]);
    }
    for name in ["padActive", "padMixerCensorCustom"] {
        let mut tree = with_pad(EFFECT);
        set(&mut tree, &[217, 8], name, Value::Bool(true));
        assert!(slot.clear(&tree).is_none(), "{name}");
    }
    // The file has to go too.
    assert!(slot.clear(&with_sound()).is_none());
    assert!(slot.clear(&streamer_x()).is_none());
    let mut tree = with_pad(EFFECT);
    add(&mut tree, &[217], 9, pad(9, EFFECT));
    assert!(slot.clear(&tree).is_none());
}

#[test]
fn robot_disguise_and_pitch_exclude_each_other() {
    const EXCLUSIVE: [&str; 3] = ["robotOn", "voiceDisguiseOn", "pitchShiftOn"];
    const OTHERS: [&str; 3] = ["reverbOn", "echoOn", "distortionOn"];
    let mut tree = with_pad(EFFECT);
    for name in EXCLUSIVE {
        assert!(pad_setting(&tree, name).excluded(&tree).is_empty());
    }
    for name in OTHERS.into_iter().chain(EXCLUSIVE) {
        set(&mut tree, &[219, 2], name, Value::Bool(true));
    }
    let excluded = |name| -> Vec<_> {
        let excluded = pad_setting(&tree, name).excluded(&tree);
        excluded.iter().map(|setting| setting.name()).collect()
    };
    assert_eq!(excluded("robotOn"), ["voiceDisguiseOn", "pitchShiftOn"]);
    assert_eq!(excluded("voiceDisguiseOn"), ["robotOn", "pitchShiftOn"]);
    assert_eq!(excluded("pitchShiftOn"), ["robotOn", "voiceDisguiseOn"]);
    for name in OTHERS {
        assert!(excluded(name).is_empty(), "{name}");
    }
}

#[test]
fn a_locked_switch_or_choice_can_still_be_read() {
    let mut tree = streamer_x();
    set(&mut tree, &[28], "hpfOn", Value::Bool(true));
    let advanced = "channelAdvancedProcessing";
    set(&mut tree, &[28], advanced, Value::Bool(false));
    let reading = microphone(&tree, Source::Microphone);
    let high_pass = &reading.effect(Effect::HighPass).unwrap().switch;
    assert!(high_pass.control.is_none());
    assert_eq!(high_pass.switch, Some(true));
    // The property is true while it is off.
    let bypass = "channelBypassProcessing";
    set(&mut tree, &[28], bypass, Value::Bool(true));
    assert!(microphone(&tree, Source::Microphone).processing.is_off());

    let mut tree = with_pad(SOUND);
    set(&mut tree, &[217, 8], "padType", Value::Int(5));
    let color = read_pad(&tree).color;
    assert!(color.control.is_none());
    assert_eq!(color.choice, Some(8));
}

#[test]
fn an_unexpected_switch_or_choice_is_neither() {
    let mut tree = streamer_x();
    set(&mut tree, &[28], "hpfOn", Value::Int(1));
    set(&mut tree, &[191], "inputPower", Value::Int(2));
    let reading = microphone(&tree, Source::Microphone);
    let high_pass = &reading.effect(Effect::HighPass).unwrap().switch;
    for switch in [high_pass, reading.phantom.as_ref().unwrap()] {
        assert_eq!(switch.switch, None, "{}", switch.title);
        assert!(!switch.is_on() && !switch.is_off(), "{}", switch.title);
    }
    // A number is neither, whatever it is.
    assert_eq!((reading.gain.switch, reading.gain.choice), (None, None));

    let mut tree = with_pad(SOUND);
    set(&mut tree, &[217, 8], "padColourIndex", Value::Int(12));
    assert_eq!(read_pad(&tree).color.choice, None);
}

#[test]
fn a_slope_has_four_stops() {
    let slope = effect_setting(&streamer_x(), Source::Microphone, "hpfSlope");
    let shown: Vec<_> = slope.stops().map(|stop| slope.show(stop)).collect();
    assert_eq!(shown, ["6 dB/Oct", "12 dB/Oct", "18 dB/Oct", "24 dB/Oct"]);
    assert!(slope.stops().all(|stop| slope.snap(stop) == stop));
}

/// Bottom left on bank 3: empty on Felix's device.
fn place() -> Slot {
    Slot::new(2, 1)
}

/// The new pad on `place`, in the order of the USB recording of the RØDECaster App.
fn recorded_pad() -> Vec<(&'static str, Value)> {
    let (int, double) = (Value::Int, Value::Double);
    let (off, empty) = (|| Value::Bool(false), || text(""));
    vec![
        ("padColourIndex", int(0)),
        ("padActive", off()),
        ("padLoop", off()),
        ("padReplay", off()),
        ("padType", int(0)),
        ("padName", empty()),
        ("padProgress", double(0.0)),
        ("padFilePath", empty()),
        ("padPlayMode", int(0)),
        ("padEnvStart", double(0.0)),
        ("padEnvFadeIn", double(0.0)),
        ("padEnvFadeOut", double(0.0)),
        ("padEnvStop", double(0.0)),
        ("padMixerMode", int(0)),
        ("padMixerTriggerMode", int(0)),
        ("padMixerCensorCustom", off()),
        ("padMixerCensorFilePath", empty()),
        ("padMixerFadeInSeconds", double(0.0)),
        ("padMixerFadeOutSeconds", double(0.0)),
        ("padMixerFadeExcludeHost", off()),
        ("padMixerBackChannelMic2", off()),
        ("padMixerBackChannelMic3", off()),
        ("padMixerBackChannelMic4", off()),
        ("padMixerBackChannelUsb1Comms", off()),
        ("padMixerBackChannelUsb2Main", off()),
        ("padMixerBackChannelBluetooth", off()),
        ("padMixerBackChannelCallMe1", off()),
        ("padMixerBackChannelCallMe2", off()),
        ("padMixerBackChannelCallMe3", off()),
        ("padRCVSyncPadType", int(0)),
        ("padEffectInput", int(0)),
        ("padEffectTriggerMode", int(0)),
        ("padSIPPhoneBookEntry", int(0)),
        ("padSIPCallSlot", int(0)),
        ("padSIPFlashState", int(0)),
        ("padSIPQdLock", off()),
        ("padTriggerMode", int(1)),
        ("padTriggerSend", int(2)),
        ("padTriggerType", int(0)),
        ("padTriggerCustom", off()),
        ("padTriggerControl", int(9)),
        ("padTriggerChannel", int(1)),
        ("padTriggerOn", int(127)),
        ("padTriggerOff", int(0)),
        ("padIsInternal", off()),
        ("padGain", double(-12.0)),
        ("padIdx", int(9)),
    ]
}

/// Its voice effects.
fn recorded_voices() -> Vec<(&'static str, Value)> {
    let off = || Value::Bool(false);
    vec![
        ("reverbOn", off()),
        ("reverbMix", level(0.5)),
        ("reverbLowCut", Value::Double(0.6661456227302551)),
        ("reverbHighCut", Value::Double(0.3333245515823364)),
        ("reverbModel", level(0.6)),
        ("echoOn", off()),
        ("echoLowCut", level(0.5)),
        ("echoHighCut", level(0.5)),
        ("echoDelay", level(0.165)),
        ("echoMix", level(0.5)),
        ("echoDecay", level(0.5)),
        ("pitchShiftOn", off()),
        ("pitchShiftSemitones", level(7.0)),
        ("distortionOn", off()),
        ("distortionIntensity", level(0.7)),
        ("robotOn", off()),
        ("robotMix", level(0.0)),
        ("robotLevel", level(0.0)),
        ("voiceDisguiseOn", off()),
        ("effectsIdx", Value::Int(9)),
    ]
}

const ADD_PAD: &[u8] = b"\x03\x01\x01\x01\xd9\x01\x08PAD\0\0\0";
const ADD_VOICES: &[u8] = b"\x03\x01\x01\x01\xdb\x01\x02EFFECTS_PARAMETERS\0\0\0";

/// The messages that set these properties.
fn sets(path: &[u8], properties: &[(&str, Value)]) -> Vec<Vec<u8>> {
    properties
        .iter()
        .map(|(name, value)| expected(path, name, value))
        .collect()
}

/// The kinds that need no file.
const MADE: [Kind; 3] = [Kind::Effect, Kind::Mixer, Kind::Midi];

/// The messages that make a pad on `place`.
#[track_caller]
fn made(tree: &Node, kind: Kind) -> Vec<Vec<u8>> {
    let writes = place().make(tree, kind, None).expect("cannot be made");
    let asking = writes.iter().position(Write::asks_for_state);
    assert_eq!(asking, Some(writes.len() - 1));
    writes.into_iter().map(|write| sent(Some(write))).collect()
}

#[test]
fn a_pad_is_made_like_in_the_rodecaster_app() {
    let own = |code, name| {
        vec![
            ("padType", Value::Int(code)),
            ("padName", text(name)),
            ("padColourIndex", Value::Int(9)),
        ]
    };
    let mut effect = vec![
        ("padEffectInput", Value::Int(7)),
        ("padEffectTriggerMode", Value::Int(1)),
    ];
    effect.extend(own(EFFECT, "Effect10"));
    for (kind, own, count) in [
        (Kind::Effect, effect, 74),
        (Kind::Mixer, own(MIXER, "Mixer10"), 72),
        (Kind::Midi, own(MIDI, "MIDI10"), 72),
    ] {
        let messages = made(&streamer_x(), kind);
        let mut wanted = vec![ADD_PAD.to_vec()];
        wanted.extend(sets(&PAD, &recorded_pad()));
        wanted.push(ADD_VOICES.to_vec());
        wanted.extend(sets(&VOICES, &recorded_voices()));
        wanted.extend(sets(&PAD, &own));
        assert_eq!(messages, wanted, "{kind:?}");
        assert_eq!(messages.len(), count);
        // As they were recorded, byte for byte.
        assert_eq!(
            messages[1],
            b"\x01\x01\x02\x01\xd9\x01\x08padColourIndex\0\x01\x05\x01\0\0\0\0"
        );
        assert_eq!(
            messages[2],
            b"\x01\x01\x02\x01\xd9\x01\x08padActive\0\x01\x01\x03"
        );
    }
}

/// What the device would have after these messages.
fn after(mut tree: Node, messages: &[Vec<u8>]) -> Node {
    for message in messages {
        let Ok(Message::Change { path, change }) = Message::decode(message) else {
            panic!("{message:?}");
        };
        assert!(tree.apply(&path, change));
    }
    tree
}

#[test]
fn a_new_pad_has_the_properties_of_the_others() {
    let shape = |node: &Node| {
        let mut shape: Vec<_> = node
            .properties
            .iter()
            .map(|(name, value)| (name.clone(), std::mem::discriminant(value)))
            .collect();
        shape.sort_by(|a, b| a.0.cmp(&b.0));
        shape
    };
    let tree = after(streamer_x(), &made(&streamer_x(), Kind::Effect));
    for (new, old) in [([217, 8], [217, 0]), ([219, 2], [219, 0])] {
        let (new, old) = (tree.at(&new).unwrap(), tree.at(&old).unwrap());
        assert_eq!(new.name, old.name);
        assert_eq!(shape(new), shape(old));
    }
    assert!(matches!(read_pad(&tree).function, Function::Effect { .. }));
}

/// The place is empty, but an earlier pad left its voice effects.
fn with_left_voices() -> Node {
    let mut tree = streamer_x();
    add(&mut tree, &[219], 2, voices(9));
    set(&mut tree, &[219, 2], "reverbOn", Value::Bool(true));
    tree
}

#[test]
fn left_voice_effects_are_set_to_their_defaults_first() {
    let tree = with_left_voices();
    for kind in MADE {
        let messages = made(&tree, kind);
        let left = [
            ("reverbOn", Value::Bool(false)),
            ("reverbLowCut", Value::Double(0.6661456227302551)),
            ("reverbHighCut", Value::Double(0.3333245515823364)),
            ("reverbModel", level(0.6)),
            ("echoDelay", level(0.165)),
            ("pitchShiftSemitones", level(7.0)),
            ("distortionIntensity", level(0.7)),
        ];
        assert_eq!(messages[..left.len()], sets(&VOICES, &left));
        assert_eq!(messages[left.len()], ADD_PAD);
        assert!(!messages.iter().any(|message| message == ADD_VOICES));

        let tree = after(tree.clone(), &messages);
        let block = tree.at(&[219, 2]).unwrap();
        for (name, value) in recorded_voices() {
            assert_eq!(block.property(name), Some(&value), "{name}");
        }
        assert_eq!(tree.at(&[219]).unwrap().children.len(), 3);
    }
}

#[test]
fn a_pad_is_only_made_where_everything_is_as_expected() {
    let is_open = |tree: &Node, slot: Slot| {
        let is_open = slot.can_make(tree);
        for kind in Kind::ALL {
            let is_made = slot.make(tree, kind, None).is_some();
            assert_eq!(is_made, is_open && kind != Kind::Sound);
        }
        let new = slot
            .load(tree, NEW, "New", None)
            .filter(|_| !slot.is_taken(tree));
        assert_eq!(new.is_some(), is_open);
        is_open
    };
    let empty = {
        let mut tree = streamer_x();
        for node in [217, 219] {
            while !tree.at(&[node]).unwrap().children.is_empty() {
                assert!(tree.apply(&[node], Change::ChildRemoved { index: 0 }));
            }
        }
        tree
    };
    for bank in 0..5 {
        for position in 0..4 {
            let slot = Slot::new(bank, position);
            assert!(is_open(&empty, slot), "{}", slot.name());
        }
    }

    assert!(!is_open(&with_pad(EFFECT), place()));

    let mut tree = streamer_x();
    let mut nameless = pad(9, EFFECT);
    nameless.properties.retain(|(name, _)| name != "padIdx");
    add(&mut tree, &[217], 8, nameless);
    assert!(!is_open(&tree, place()));

    let mut tree = with_left_voices();
    assert!(is_open(&tree, place()));
    add(&mut tree, &[219], 3, voices(9));
    assert!(!is_open(&tree, place()));

    let mut tree = streamer_x();
    let mut block = voices(9);
    block.properties.retain(|(name, _)| name != "robotMix");
    add(&mut tree, &[219], 2, block);
    assert!(!is_open(&tree, place()));
    set(&mut tree, &[219, 2], "robotMix", Value::Int(0));
    assert!(!is_open(&tree, place()));
    set(&mut tree, &[219, 2], "robotMix", Value::Double(0.0));
    assert!(is_open(&tree, place()));
}

#[test]
fn only_a_pad_that_can_be_cleared_and_made_changes_its_type() {
    let folder = Path::new("/sounds");
    let codes = [SOUND, EFFECT, MIXER, MIDI];
    for (now, code) in Kind::ALL.into_iter().zip(codes) {
        let tree = with_pad(code);
        for kind in Kind::ALL {
            let can_become = place().can_become(&tree, kind);
            assert_eq!(can_become, kind != now, "{now:?} to {kind:?}");
            let question = place().change_question(&tree, kind, folder);
            // That one has a file in it.
            assert_eq!(question.is_some(), can_become && kind != Kind::Sound);
        }
    }
    let is_locked = |tree: &Node, slot: Slot| {
        let mut kinds = Kind::ALL.into_iter();
        kinds.all(|kind| !slot.can_become(tree, kind))
    };
    for name in ["padActive", "padMixerCensorCustom"] {
        let mut tree = with_pad(MIXER);
        set(&mut tree, &[217, 8], name, Value::Bool(true));
        assert!(is_locked(&tree, place()), "{name}");
    }
    // Two blocks of voice effects: it can be cleared, but no new one made.
    let mut tree = with_pad(EFFECT);
    add(&mut tree, &[219], 3, voices(9));
    assert!(place().clear(&tree).is_some());
    assert!(is_locked(&tree, place()));
}

const OLD: &str = "/Application/emmc-data/pads/10/sound.wav";
const NEW: &str = "/Application/emmc-data/pads/10/sound-2.wav";

/// A sound pad on `place` that plays `OLD`.
fn with_sound() -> Node {
    let mut tree = with_pad(SOUND);
    set(&mut tree, &PAD_PATH, "padFilePath", text(OLD));
    tree
}

const PAD_PATH: [usize; 2] = [217, 8];

fn messages(writes: Vec<Write>) -> Vec<Vec<u8>> {
    writes.into_iter().map(|write| sent(Some(write))).collect()
}

/// Whether only the last of the writes asks for the state.
fn asks_at_the_end(writes: &[Write]) -> bool {
    writes.iter().position(Write::asks_for_state) == Some(writes.len() - 1)
}

#[test]
fn transfer_mode_is_written_like_in_the_rodecaster_app() {
    let mut tree = streamer_x();
    let mode = |mode| expected(&[15], "transferModeType", &Value::Int(mode));
    assert_eq!(sent(transfer_mode(&tree, true)), mode(2));
    assert_eq!(sent(transfer_mode(&tree, false)), mode(0));
    let again = expected(&[15], "remountPadStorage", &Value::Bool(true));
    assert_eq!(sent(remount(&tree)), again);

    assert!(!is_in_transfer_mode(&tree) && is_remounted(&tree));
    for mode in [1, 2, 3] {
        set(&mut tree, &[15], "transferModeType", Value::Int(mode));
        assert!(is_in_transfer_mode(&tree));
    }
    set(&mut tree, &[15], "remountPadStorage", Value::Bool(true));
    assert!(!is_remounted(&tree));

    // Another type, and two nodes.
    set(&mut tree, &[15], "transferModeType", Value::Bool(true));
    set(&mut tree, &[15], "remountPadStorage", Value::Int(0));
    assert!(transfer_mode(&tree, false).is_none() && remount(&tree).is_none());
    let mut tree = streamer_x();
    let system = tree.at(&[15]).unwrap().clone();
    add(&mut tree, &[], 16, system);
    assert!(transfer_mode(&tree, true).is_none() && remount(&tree).is_none());
}

#[test]
fn a_sound_pad_is_made_like_in_the_rodecaster_app() {
    let writes = place().load(&streamer_x(), NEW, "Alarm01", None).unwrap();
    assert!(asks_at_the_end(&writes));
    let messages = messages(writes);
    let mut wanted = vec![ADD_PAD.to_vec()];
    wanted.extend(sets(&PAD, &recorded_pad()));
    wanted.push(ADD_VOICES.to_vec());
    wanted.extend(sets(&VOICES, &recorded_voices()));
    // With the name and the file at once, which the other app sets later.
    let own = [
        ("padType", Value::Int(SOUND)),
        ("padEnvStop", Value::Double(1.0)),
        ("padEnvFadeOut", Value::Double(1.0)),
        ("padName", text("Alarm01")),
        ("padColourIndex", Value::Int(9)),
        ("padFilePath", text(NEW)),
    ];
    wanted.extend(sets(&PAD, &own));
    assert_eq!(messages, wanted);

    let tree = after(streamer_x(), &messages);
    let pad = read_pad(&tree);
    assert!(matches!(
        pad.function,
        Function::Sound { has_file: true, .. }
    ));
    assert_eq!(place().file(&tree).as_deref(), Some(NEW));
}

#[test]
fn a_sound_is_replaced_in_three_writes() {
    let sets = |name, value| expected(&PAD, name, &text(value));
    let wanted = [
        sets("padFilePath", ""),
        sets("padFilePath", NEW),
        sets("padName", "Ring01"),
    ];
    // With and without a sound before.
    for tree in [with_sound(), with_pad(SOUND)] {
        let writes = place().load(&tree, NEW, "Ring01", None).unwrap();
        assert!(asks_at_the_end(&writes));
        assert_eq!(messages(writes), wanted);
    }
    // Another pad is cleared first.
    assert!(place().can_load(&with_pad(MIDI)));
    assert!(place().load(&with_pad(MIDI), NEW, "Ring01", None).is_none());
    assert!(
        place()
            .load(&with_sound(), "/etc/passwd", "x", None)
            .is_none()
    );
}

#[test]
fn a_pad_with_a_sound_is_cleared_without_its_file() {
    let writes = place().clear_sound(&with_sound()).unwrap();
    assert!(asks_at_the_end(&writes));
    let wanted = [
        expected(&PAD, "padFilePath", &text("")),
        vec![4, 1, 1, 1, 0xd9, 1, 8],
    ];
    assert_eq!(messages(writes), wanted);
    assert!(place().clear_sound(&with_pad(SOUND)).is_none());
}

#[test]
fn a_sound_in_an_unexpected_place_is_left_alone() {
    let is_open = |tree: &Node| {
        let can_load = place().can_load(tree);
        assert_eq!(place().load(tree, NEW, "New", None).is_some(), can_load);
        assert_eq!(place().clear_sound(tree).is_some(), can_load);
        assert_eq!(place().can_clear(tree), can_load);
        can_load
    };
    assert!(is_open(&with_sound()));
    for (name, value) in [
        ("padActive", Value::Bool(true)),
        ("padIsInternal", Value::Bool(true)),
        ("padFilePath", text("redacted")),
        ("padFilePath", text("/Application/emmc-data/sound.wav")),
        ("padFilePath", text("/Application/emmc-data/pads/../a.wav")),
        ("padFilePath", text("/Application/emmc-data/pads/10/..")),
        ("padFilePath", text("/Application/emmc-data/pads/10/a/b")),
        ("padFilePath", text("/Application/emmc-data/pads/a.wav")),
    ] {
        let mut tree = with_sound();
        set(&mut tree, &PAD_PATH, name, value.clone());
        assert!(!is_open(&tree), "{name} {value}");
    }
    assert_eq!(in_storage(OLD), Some("10/sound.wav"));
    assert_eq!(in_storage(STORAGE), None);
}

#[test]
fn a_file_is_in_use_whatever_its_letters() {
    let mut tree = with_sound();
    assert!(Slot::uses_file(&tree, &OLD.to_uppercase()));
    assert!(!Slot::uses_file(&tree, NEW));
    set(&mut tree, &[217, 0], "padMixerCensorFilePath", text(NEW));
    assert!(Slot::uses_file(&tree, NEW));
}

#[test]
fn questions_name_where_the_old_sound_goes() {
    let folder = Path::new("/state/sounds");
    let saved = " Its sound is saved in /state/sounds first.";
    let slot = place();
    let (sound, midi) = (with_sound(), with_pad(MIDI));
    let load = |tree: &Node| slot.load_question(tree, "a.wav", folder);
    for (question, start, is_saved) in [
        (
            load(&sound),
            "Replace the sound of \u{201c}Mine\u{201d} on bank 3 with \u{201c}a.wav\u{201d}?",
            true,
        ),
        (
            load(&with_pad(SOUND)),
            "Replace the sound of \u{201c}Mine\u{201d} on bank 3 with \u{201c}a.wav\u{201d}?",
            false,
        ),
        (
            load(&midi),
            "Change \u{201c}Mine\u{201d} on bank 3 to a sound pad with \u{201c}a.wav\u{201d}?",
            false,
        ),
        (
            slot.clear_question(&sound, folder),
            "Clear \u{201c}Mine\u{201d} on bank 3?",
            true,
        ),
        (
            slot.clear_question(&midi, folder),
            "Clear \u{201c}Mine\u{201d} on bank 3?",
            false,
        ),
        (
            slot.change_question(&sound, Kind::Midi, folder),
            "Change \u{201c}Mine\u{201d} on bank 3 to a MIDI pad?",
            true,
        ),
    ] {
        let text = question.unwrap().text;
        assert!(text.starts_with(start), "{text}");
        assert_eq!(text.ends_with(saved), is_saved, "{text}");
    }
    assert!(load(&streamer_x()).is_none());
}

#[test]
fn a_sound_that_is_not_toggled_starts_from_its_beginning() {
    let mut tree = with_pad(SOUND);
    let follows = |tree: &Node| {
        let mode = pad_setting(tree, "padPlayMode");
        [0, 1, 2].map(|index| mode.follows(tree, index).map(|write| sent(Some(write))))
    };
    let replay = expected(&PAD, "padReplay", &Value::Bool(true));
    assert_eq!(follows(&tree), [None, Some(replay.clone()), Some(replay)]);
    set(&mut tree, &PAD_PATH, "padReplay", Value::Bool(true));
    assert_eq!(follows(&tree), [None, None, None]);
    // Only this choice.
    let trigger = pad_setting(&with_pad(MIDI), "padTriggerMode");
    assert!(trigger.follows(&with_pad(MIDI), 1).is_none());
}

#[test]
fn the_colors_of_new_pads_start_again_after_the_last() {
    for (bank, position, color) in [(0, 0, 0), (2, 3, 11), (3, 0, 0), (4, 1, 5)] {
        let slot = Slot::new(bank, position);
        let mut tree = streamer_x();
        while !tree.at(&[217]).unwrap().children.is_empty() {
            assert!(tree.apply(&[217], Change::ChildRemoved { index: 0 }));
        }
        let writes = slot.make(&tree, Kind::Mixer, None).unwrap();
        assert_eq!(
            sent(writes.last().cloned()),
            expected(&[217, 0], "padColourIndex", &Value::Int(color))
        );
    }
}
