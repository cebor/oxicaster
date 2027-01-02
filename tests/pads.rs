//! The pads in the headless app, seen from the simulated Streamer X. Needs the
//! feature `remote` and a wgpu adapter.
#![cfg(feature = "remote")]

mod support;

use support::app::*;
use support::releases::{self, Releases};
use support::*;

const EFFECT: i32 = 2;
const MIXER: i32 = 3;
const MIDI: i32 = 4;

/// Bottom left on bank 3, and its voice effects: added last, they are where they
/// were in the USB recording of the RØDECaster App.
const PAD: [i32; 2] = [217, 8];
const VOICES: [i32; 2] = [219, 2];

fn pad(index: i32, kind: i32) -> N {
    let props = vec![
        ("padColourIndex", V::Int(8)),
        ("padActive", V::Bool(false)),
        ("padLoop", V::Bool(false)),
        ("padReplay", V::Bool(false)),
        ("padType", V::Int(kind)),
        ("padName", V::Text("Mine")),
        ("padProgress", V::Double(0.0)),
        ("padFilePath", V::Text("")),
        ("padPlayMode", V::Int(0)),
        ("padMixerCensorFilePath", V::Text("")),
        ("padIsInternal", V::Bool(false)),
        ("padMixerMode", V::Int(0)),
        ("padMixerTriggerMode", V::Int(0)),
        ("padMixerCensorCustom", V::Bool(false)),
        ("padMixerFadeInSeconds", V::Double(1.5)),
        ("padMixerFadeOutSeconds", V::Double(1.5)),
        ("padMixerFadeExcludeHost", V::Bool(false)),
        ("padEffectInput", V::Int(7)),
        ("padEffectTriggerMode", V::Int(1)),
        ("padTriggerMode", V::Int(1)),
        ("padTriggerSend", V::Int(2)),
        ("padTriggerType", V::Int(0)),
        ("padTriggerCustom", V::Bool(false)),
        ("padTriggerControl", V::Int(index)),
        ("padTriggerChannel", V::Int(1)),
        ("padTriggerOn", V::Int(127)),
        ("padTriggerOff", V::Int(0)),
        ("padGain", V::Double(-12.0)),
        ("padIdx", V::Int(index)),
    ];
    n("PAD", props, vec![])
}

fn voices(index: i32) -> N {
    let mut props = Vec::new();
    for name in [
        "reverbOn",
        "echoOn",
        "pitchShiftOn",
        "distortionOn",
        "robotOn",
        "voiceDisguiseOn",
    ] {
        props.push((name, V::Bool(false)));
    }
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
        props.push((name, V::Double(0.5)));
    }
    props.push(("reverbModel", V::Double(0.0)));
    props.push(("pitchShiftSemitones", V::Double(0.0)));
    props.push(("distortionIntensity", V::Double(1.0 / 3.0)));
    props.push(("robotMix", V::Double(0.0)));
    props.push(("robotLevel", V::Double(0.0)));
    props.push(("effectsIdx", V::Int(index)));
    n("EFFECTS_PARAMETERS", props, vec![])
}

/// The app with this pad bottom left on bank 3, and open.
fn with_pad(kind: i32) -> (App, Link, Scratch) {
    let (app, mut link, scratch) = real_tree();
    link.send(&child_added(&[217], 8, &pad(9, kind)));
    link.send(&child_added(&[219], 2, &voices(9)));
    app.tap("#page-pads");
    app.tap("#bank-3");
    app.tap("#pad-9");
    app.shows(match kind {
        1 => "Sound pad",
        EFFECT => "Effect pad",
        MIXER => "Mixer pad",
        _ => "MIDI pad",
    });
    (app, link, scratch)
}

fn set(name: &str, v: V) -> Vec<u8> {
    property_changed(&PAD, name, v)
}

fn voice(name: &str, v: V) -> Vec<u8> {
    property_changed(&VOICES, name, v)
}

const NOTHING: Vec<Vec<u8>> = Vec::new();

fn hex(bytes: &[u8]) -> String {
    let bytes: Vec<_> = bytes.iter().map(|b| format!("{b:02x}")).collect();
    bytes.join(" ")
}

/// A message as it was recorded: the path of the node, the name of the property,
/// then the value.
fn recorded(path: &str, name: &str, value: &str) -> String {
    format!("01 {path} {} 00 {value}", hex(name.as_bytes()))
}

fn recorded_pad(name: &str, value: &str) -> String {
    recorded("01 02 01 d9 01 08", name, value)
}

fn recorded_voice(name: &str, value: &str) -> String {
    recorded("01 02 01 db 01 02", name, value)
}

/// The messages are from the USB recording of the RØDECaster App.
#[test]
fn sends_what_the_rodecaster_app_sends() {
    let (app, mut link, _scratch) = with_pad(EFFECT);
    link.send(&voice("reverbMix", level(0.25)));
    app.reads("pad-9-reverbMix", "25 %");
    press(&app, "#pad-9-reverbMix", "right");
    assert_eq!(
        hex(&link.next_change()),
        recorded_voice("reverbMix", "01 09 04 00 00 00 00 d7 a3 d0 3f")
    );
    app.tap("#pad-9-reverbModel-4");
    assert_eq!(
        hex(&link.next_change()),
        recorded_voice("reverbModel", "01 09 04 00 00 00 a0 99 99 e9 3f")
    );
    app.reads("pad-9-reverbModel", "Large hall");

    app.tap("#voice-megaphone");
    app.reads("pad-9-distortionIntensity", "4");
    press(&app, "#pad-9-distortionIntensity", "right");
    assert_eq!(
        hex(&link.next_change()),
        recorded_voice("distortionIntensity", "01 09 04 00 00 00 20 c7 71 dc 3f")
    );
    app.reads("pad-9-distortionIntensity", "5");

    app.tap("#voice-pitch-shift");
    link.send(&voice("pitchShiftSemitones", V::Double(6.9)));
    app.reads("pad-9-pitchShiftSemitones", "+6.9");
    press(&app, "#pad-9-pitchShiftSemitones", "right");
    assert_eq!(
        hex(&link.next_change()),
        recorded_voice("pitchShiftSemitones", "01 09 04 00 00 00 00 00 00 1c 40")
    );

    app.tap("#voice-robot");
    app.tap_when_shown("#pad-9-robotMix-2");
    assert_eq!(
        hex(&link.next_change()),
        recorded_voice("robotMix", "01 09 04 00 00 00 60 55 55 e5 3f")
    );

    app.tap("#pad-9-padColourIndex-3");
    assert_eq!(
        hex(&link.next_change()),
        recorded_pad("padColourIndex", "01 05 01 03 00 00 00")
    );
    app.reads("pad-9-padColourIndex", "Yellow");

    // It starts from the name there is.
    app.tap("#pad-name");
    for _ in "Mine".chars() {
        app.ctl(&["key", "backspace"]);
    }
    app.ctl(&["type", "Testpad"]);
    app.ctl(&["key", "enter"]);
    assert_eq!(
        hex(&link.next_change()),
        recorded_pad("padName", "01 09 05 54 65 73 74 70 61 64 00")
    );
    app.shows("Testpad");
    link.send(&set("padName", V::Text("")));
    app.shows("Unnamed");
    app.tap("#pad-name");
    app.ctl(&["type", "ÄÖÜ ß é"]);
    app.ctl(&["key", "enter"]);
    assert_eq!(
        hex(&link.next_change()),
        recorded_pad("padName", "01 0e 05 c3 84 c3 96 c3 9c 20 c3 9f 20 c3 a9 00")
    );

    link.send(&set("padType", V::Int(MIXER)));
    app.shows("Mixer pad");
    link.send(&set("padGain", V::Double(-12.1)));
    app.reads("pad-9-padGain", "-12.1 dB");
    press(&app, "#pad-9-padGain", "right");
    assert_eq!(
        hex(&link.next_change()),
        recorded_pad("padGain", "01 09 04 00 00 00 00 00 00 28 c0")
    );
    app.tap("#pad-9-padMixerMode-1");
    assert_eq!(
        hex(&link.next_change()),
        recorded_pad("padMixerMode", "01 05 01 02 00 00 00")
    );
    app.reads("pad-9-padMixerMode", "Fade in/out");
    app.tap("#pad-9-padMixerFadeExcludeHost");
    assert_eq!(
        hex(&link.next_change()),
        recorded_pad("padMixerFadeExcludeHost", "01 01 02")
    );

    link.send(&set("padMixerMode", V::Int(4)));
    let depth = property_changed(&[1], "duckerDepth", V::Double(-9.1));
    link.send(&depth);
    app.reads("pad-9-duckerDepth", "-9.1 dB");
    press(&app, "#pad-9-duckerDepth", "right");
    assert_eq!(
        hex(&link.next_change()),
        "01 01 01 01 01 64 75 63 6b 65 72 44 65 70 74 68 00 01 09 04 00 00 00 00 00 00 22 c0"
    );

    link.send(&set("padType", V::Int(MIDI)));
    app.shows("Sends control change 9 on channel 1: 127 when pressed, 0 when released.");
    link.send(&set("padTriggerChannel", V::Int(15)));
    link.send(&set("padTriggerCustom", V::Bool(true)));
    app.reads("pad-9-padTriggerChannel", "15");
    press(&app, "#pad-9-padTriggerChannel", "right");
    assert_eq!(
        hex(&link.next_change()),
        recorded_pad("padTriggerChannel", "01 05 01 10 00 00 00")
    );
    assert_eq!(link.changes(), NOTHING);
}

#[test]
fn robot_disguise_and_pitch_exclude_each_other() {
    let (app, mut link, _scratch) = with_pad(EFFECT);
    let on = |name| voice(name, V::Bool(true));
    let off = |name| voice(name, V::Bool(false));
    app.tap("#pad-9-robotOn");
    assert_eq!(link.changes(), [on("robotOn")]);
    app.tap("#pad-9-voiceDisguiseOn");
    assert_eq!(link.changes(), [off("robotOn"), on("voiceDisguiseOn")]);
    app.tap("#pad-9-pitchShiftOn");
    assert_eq!(link.changes(), [off("voiceDisguiseOn"), on("pitchShiftOn")]);
    // The others can be on together.
    app.tap("#pad-9-reverbOn");
    app.tap("#pad-9-echoOn");
    app.tap("#pad-9-distortionOn");
    let all = [on("reverbOn"), on("echoOn"), on("distortionOn")];
    assert_eq!(link.changes(), all);
    app.tap("#pad-9-pitchShiftOn");
    assert_eq!(link.changes(), [off("pitchShiftOn")]);

    app.tap("#voice-voice-disguise");
    app.shows("There is nothing to set.");
    // A pad opens with the first effect that is on.
    link.send(&off("reverbOn"));
    app.ctl(&["wait-idle"]);
    app.tap("#pad-8");
    app.tap("#pad-9");
    app.reads("pad-9-echoDelay", "50 %");
}

#[test]
fn pads_of_other_banks_change_their_own_nodes() {
    let (app, mut link, _scratch) = real_tree();
    app.tap("#page-pads");
    app.shows("Bank 1 is on the device");
    app.reads("pad-0-padColourIndex", "Red");
    app.tap("#pad-2");
    app.reads("pad-2-pitchShiftSemitones", "+7.0");
    press(&app, "#pad-2-pitchShiftSemitones", "right");
    app.tap("#pad-2-padColourIndex-3");
    // Its place among the children is not its `padIdx`.
    let expected = [
        property_changed(&[219, 0], "pitchShiftSemitones", level(7.1)),
        property_changed(&[217, 1], "padColourIndex", V::Int(3)),
    ];
    assert_eq!(link.changes(), expected);
}

#[test]
fn shows_the_banks_with_pads_and_an_empty_one() {
    let (app, mut link, _scratch) = real_tree();
    app.tap("#page-pads");
    app.ctl(&["wait-for", "#bank-3"]);
    app.hides("id=bank-4 ");
    // A pad on bank 3 brings the empty bank 4.
    link.send(&child_added(&[217], 8, &pad(9, EFFECT)));
    app.ctl(&["wait-for", "#bank-4"]);
    app.hides("id=bank-5 ");
    app.tap("#bank-4");
    app.shows("Empty pad");
    // The bank that is shown stays.
    link.send(&child_removed(&[217], 8));
    app.ctl(&["wait-idle"]);
    app.ctl(&["wait-for", "#bank-4"]);
    app.tap("#bank-1");
    app.ctl(&["wait-gone", "#bank-4"]);
    // So does the one of the device.
    link.send(&property_changed(&[7], "selectedBank", V::Int(3)));
    app.ctl(&["wait-for", "#bank-4"]);
    assert_eq!(link.changes(), NOTHING);
}

#[test]
fn a_sound_where_the_computer_cannot_see_it_stays() {
    let (app, mut link, _scratch) = with_pad(1);
    app.shows("This pad has no sound yet.");
    app.ctl(&["wait-for", "#clear-pad"]);
    app.ctl(&["wait-for", "#load-sound"]);
    app.hides("id=export-sound ");
    link.send(&set("padFilePath", V::Text("redacted")));
    app.ctl(&["wait-gone", "#clear-pad"]);
    for id in ["load-sound", "export-sound", "pad-kind"] {
        app.hides(&format!("id={id} "));
    }
    // How it looks and plays can be set.
    app.tap("#pad-9-padColourIndex-3");
    app.tap("#pad-9-padLoop");
    let changes = [
        set("padColourIndex", V::Int(3)),
        set("padLoop", V::Bool(true)),
    ];
    assert_eq!(link.changes(), changes);
}

#[test]
fn two_nodes_for_one_place_are_locked() {
    let (app, mut link, _scratch) = with_pad(EFFECT);
    // Only the voice effects are there twice: the pad itself can be changed.
    link.send(&child_added(&[219], 3, &voices(9)));
    app.reads("pad-9-reverbMix", "unavailable");
    app.tap("#pad-9-reverbOn");
    press(&app, "#pad-9-reverbMix", "right");
    assert_eq!(link.changes(), NOTHING);

    link.send(&child_added(&[217], 9, &pad(9, EFFECT)));
    app.shows("Unknown pad");
    app.shows("oxicaster does not know this pad.");
    app.hides("id=pad-9-padColourIndex-0 ");
    app.hides("id=pad-name ");
    assert_eq!(link.changes(), NOTHING);
}

#[test]
fn looking_at_pads_leaves_the_device_alone() {
    let (app, mut link, _scratch) = with_pad(EFFECT);
    app.shows("Bank 1 is on the device");
    link.send(&property_changed(&[7], "selectedBank", V::Int(4)));
    app.shows("Bank 5 is on the device");
    app.shows("Effect pad");
    for id in [
        "#bank-1", "#pad-3", "#pad-0", "#bank-3", "#pad-10", "#pad-9",
    ] {
        app.tap(id);
    }
    app.shows("Bank 5 is on the device");
    app.shows("Effect pad");
    // One it does not know.
    link.send(&property_changed(&[7], "selectedBank", V::Int(16)));
    app.loses("Bank 5 is on the device");

    link.send(&set("padActive", V::Bool(true)));
    app.shows("No effects, on");
    link.send(&set("padActive", V::Bool(false)));
    app.loses("No effects, on");
    assert_eq!(link.changes(), NOTHING);
}

/// Two pads on bank 3 of the small tree: the effect pad 9, and behind it the
/// mixer pad 10.
fn two_pads(first: bool) -> N {
    let mut pads = Vec::new();
    if first {
        pads.push(pad(9, EFFECT));
    }
    pads.push(pad(10, MIXER));
    n(
        "ROOT",
        vec![],
        vec![
            n("GUI", vec![("selectedBank", V::Int(2))], vec![]),
            n("SOUNDPADS", vec![], pads),
            n("PADEFFECTS", vec![], vec![voices(9)]),
        ],
    )
}

fn clearing() -> (App, Link, SimulatedDevice, Scratch) {
    let (app, link, device, scratch) = connected(&two_pads(true));
    app.tap("#page-pads");
    app.tap("#pad-9");
    app.shows("Effect pad");
    (app, link, device, scratch)
}

#[test]
fn clears_a_pad_and_reads_the_state_again() {
    let (app, mut link, _device, _scratch) = clearing();
    app.tap("#clear-pad");
    app.shows_part("on bank 3? Its name, color and values are lost.");
    app.tap("#cancel");
    app.ctl(&["wait-gone", "#cancel"]);
    assert_eq!(link.changes(), NOTHING);

    app.tap("#clear-pad");
    app.tap_when_shown("#confirm");
    assert_eq!(link.next_change(), child_removed(&[1], 0));
    link.expect_handshake();
    app.shows("Empty pad");
    // Until the state is here, nothing can be changed, and what the device
    // reports meanwhile does not count.
    app.tap("#pad-10");
    app.reads("pad-10-padGain", "-12.0 dB");
    app.hides("id=clear-pad ");
    app.tap("#pad-10-padGain");
    app.ctl(&["key", "right"]);
    link.send(&property_changed(&[1, 1], "padGain", V::Double(-6.0)));
    assert_eq!(link.changes(), NOTHING);

    link.send(&full_sync(&two_pads(false)));
    app.ctl(&["wait-for", "#clear-pad"]);
    press(&app, "#pad-10-padGain", "right");
    let trim = property_changed(&[1, 0], "padGain", level(-11.9));
    assert_eq!(link.changes(), [trim]);
    app.hides("did not clear");
}

/// The pad oxicaster makes bottom left on bank 3.
fn new_pad(kind: i32, name: &'static str) -> N {
    let mut props = vec![
        ("padColourIndex", V::Int(9)),
        ("padType", V::Int(kind)),
        ("padName", V::Text(name)),
        ("padTriggerMode", V::Int(1)),
        ("padTriggerSend", V::Int(2)),
        ("padTriggerControl", V::Int(9)),
        ("padTriggerChannel", V::Int(1)),
        ("padTriggerOn", V::Int(127)),
        ("padGain", V::Double(-12.0)),
        ("padIdx", V::Int(9)),
    ];
    for name in [
        "padPlayMode",
        "padMixerMode",
        "padMixerTriggerMode",
        "padRCVSyncPadType",
        "padEffectInput",
        "padEffectTriggerMode",
        "padSIPPhoneBookEntry",
        "padSIPCallSlot",
        "padSIPFlashState",
        "padTriggerType",
        "padTriggerOff",
    ] {
        props.push((name, V::Int(0)));
    }
    for name in [
        "padProgress",
        "padEnvStart",
        "padEnvFadeIn",
        "padEnvFadeOut",
        "padEnvStop",
        "padMixerFadeInSeconds",
        "padMixerFadeOutSeconds",
    ] {
        props.push((name, V::Double(0.0)));
    }
    for name in ["padFilePath", "padMixerCensorFilePath"] {
        props.push((name, V::Text("")));
    }
    for name in [
        "padActive",
        "padLoop",
        "padReplay",
        "padMixerCensorCustom",
        "padMixerFadeExcludeHost",
        "padMixerBackChannelMic2",
        "padMixerBackChannelMic3",
        "padMixerBackChannelMic4",
        "padMixerBackChannelUsb1Comms",
        "padMixerBackChannelUsb2Main",
        "padMixerBackChannelBluetooth",
        "padMixerBackChannelCallMe1",
        "padMixerBackChannelCallMe2",
        "padMixerBackChannelCallMe3",
        "padSIPQdLock",
        "padTriggerCustom",
        "padIsInternal",
    ] {
        props.push((name, V::Bool(false)));
    }
    n("PAD", props, vec![])
}

/// What the device has after a new pad was made in `two_pads(false)`.
fn with_new_pad(kind: i32, name: &'static str) -> N {
    let mut tree = two_pads(false);
    tree.children[1].children.push(new_pad(kind, name));
    let block = &mut tree.children[2].children[0];
    for (name, value) in &mut block.props {
        *value = match *name {
            "reverbLowCut" => V::Double(0.6661456227302551),
            "reverbHighCut" => V::Double(0.3333245515823364),
            "reverbModel" => level(0.6),
            "echoDelay" => level(0.165),
            "pitchShiftSemitones" => V::Double(7.0),
            "distortionIntensity" => level(0.7),
            _ => continue,
        };
    }
    tree
}

/// The same with another color of the new pad.
fn colored(mut tree: N, color: i32) -> N {
    let pad = tree.children[1].children.last_mut().unwrap();
    for (name, value) in &mut pad.props {
        if *name == "padColourIndex" {
            *value = V::Int(color);
        }
    }
    tree
}

/// Takes the messages that make a pad in `two_pads(false)`, and the question for
/// the state after them.
fn expect_new_pad(link: &mut Link, kind: i32, name: &'static str, color: i32) {
    let set = |name, v| property_changed(&[1, 1], name, v);
    // The voice effects that are not at their defaults.
    for _ in 0..6 {
        let message = link.next_change();
        assert_eq!(message[..7], [1, 1, 2, 1, 2, 0, message[6]]);
    }
    assert_eq!(
        link.next_change(),
        child_added(&[1], 1, &n("PAD", vec![], vec![]))
    );
    let messages: Vec<_> = (0..50).map(|_| link.next_change()).collect();
    assert_eq!(messages[46], set("padIdx", V::Int(9)));
    assert_eq!(
        messages[47..],
        [
            set("padType", V::Int(kind)),
            set("padName", V::Text(name)),
            set("padColourIndex", V::Int(color)),
        ]
    );
    link.expect_handshake();
}

#[test]
fn makes_a_pad_and_reads_the_state_again() {
    for is_made in [true, false] {
        let (app, mut link, _device, _scratch) = connected(&two_pads(false));
        app.tap("#page-pads");
        app.tap("#pad-9");
        app.shows("What should this pad do?");
        app.tap("#make-mixer");
        expect_new_pad(&mut link, MIXER, "Mixer10", 9);
        app.tap("#pad-8");
        app.shows("Waiting for the Streamer X.");
        app.hides("id=make-mixer ");
        app.tap("#pad-9");
        app.hides("id=clear-pad ");
        app.hides("id=pad-kind-midi ");
        assert_eq!(link.changes(), NOTHING);

        if is_made {
            link.send(&full_sync(&with_new_pad(MIXER, "Mixer10")));
            app.ctl(&["wait-for", "#clear-pad"]);
            app.shows("Mixer pad");
            app.shows("Mixer10");
            app.hides("did not make");
            app.hides("not as oxicaster made it");
        } else {
            link.send(&full_sync(&two_pads(false)));
            app.shows("The Streamer X did not make the pad: Bank 3, bottom left.");
            app.shows("What should this pad do?");
        }
        assert_eq!(link.changes(), NOTHING);
    }
}

#[test]
fn a_pad_changes_its_type() {
    let (app, mut link, _device, _scratch) = clearing();
    app.tap("#pad-kind-effect");
    app.hides("id=confirm ");
    app.tap("#pad-kind-midi");
    app.shows_part("on bank 3 to a MIDI pad? It keeps its color. Its name and values are lost;");
    app.tap("#cancel");
    app.ctl(&["wait-gone", "#cancel"]);
    assert_eq!(link.changes(), NOTHING);

    app.tap("#pad-kind-midi");
    app.tap_when_shown("#confirm");
    assert_eq!(link.next_change(), child_removed(&[1], 0));
    link.expect_handshake();
    assert_eq!(link.changes(), NOTHING);
    link.send(&full_sync(&two_pads(false)));
    expect_new_pad(&mut link, MIDI, "MIDI10", 8);
    link.send(&full_sync(&colored(with_new_pad(MIDI, "MIDI10"), 8)));
    app.ctl(&["wait-for", "#clear-pad"]);
    app.shows("MIDI pad");
    app.shows("MIDI10");
    app.hides("did not make");
    app.hides("not as oxicaster made it");
    assert_eq!(link.changes(), NOTHING);
}

#[test]
fn pads_are_made_on_every_bank_with_known_pads() {
    let (app, mut link, _device, _scratch) = connected(&two_pads(true));
    app.tap("#page-pads");
    for bank in ["#bank-1", "#bank-4"] {
        app.tap(bank);
        app.ctl(&["wait-for", "#make-effect"]);
    }
    link.send(&child_added(&[1], 2, &n("PAD", vec![], vec![])));
    app.shows("The pads on the device are not as oxicaster knows them, so it makes none.");
    app.hides("id=make-");
    assert_eq!(link.changes(), NOTHING);
}

/// What the RØDECaster App sent when it cleared the pad.
#[test]
fn clears_like_the_rodecaster_app() {
    let (app, mut link, _scratch) = with_pad(EFFECT);
    app.tap("#clear-pad");
    app.tap_when_shown("#confirm");
    assert_eq!(hex(&link.next_change()), "04 01 01 01 d9 01 08");
}

#[test]
fn a_pad_the_device_keeps_stays() {
    let (app, mut link, _device, _scratch) = clearing();
    app.tap("#clear-pad");
    app.tap_when_shown("#confirm");
    link.next_change();
    link.expect_handshake();
    link.send(&full_sync(&two_pads(true)));
    app.shows("The Streamer X did not clear the pad: Bank 3, bottom left.");
    app.shows("Effect pad");
    // The pads behind it are written where they are.
    app.tap("#pad-10");
    press(&app, "#pad-10-padGain", "right");
    let trim = property_changed(&[1, 1], "padGain", level(-11.9));
    assert_eq!(link.changes(), [trim]);
}

#[test]
fn no_state_after_clearing_locks_everything() {
    let (app, mut link, _device, _scratch) = clearing();
    app.tap("#clear-pad");
    app.tap_when_shown("#confirm");
    link.next_change();
    link.expect_handshake();
    app.shows_part("did not send its state after a pad was cleared");
    app.shows("Reconnect");
    app.tap("#pad-10");
    app.tap("#pad-10-padGain");
    app.ctl(&["key", "right"]);
    assert_eq!(link.changes(), NOTHING);
}

#[test]
fn only_pads_that_are_off_and_can_be_changed_are_cleared() {
    let (app, mut link, _scratch) = with_pad(EFFECT);
    app.ctl(&["wait-for", "#clear-pad"]);
    // It turns on while the app asks.
    app.tap("#clear-pad");
    app.ctl(&["wait-for", "#confirm"]);
    link.send(&set("padActive", V::Bool(true)));
    app.ctl(&["wait-gone", "#confirm"]);
    app.ctl(&["wait-gone", "#clear-pad"]);
    link.send(&set("padActive", V::Bool(false)));
    link.send(&set("padMixerCensorCustom", V::Bool(true)));
    app.ctl(&["wait-idle"]);
    app.hides("id=clear-pad ");
    link.send(&set("padMixerCensorCustom", V::Bool(false)));
    app.ctl(&["wait-for", "#clear-pad"]);
    link.send(&set("padType", V::Int(5)));
    app.ctl(&["wait-gone", "#clear-pad"]);
    link.send(&set("padType", V::Int(EFFECT)));
    app.ctl(&["wait-for", "#clear-pad"]);
    link.send(&child_added(&[217], 9, &pad(9, EFFECT)));
    app.ctl(&["wait-gone", "#clear-pad"]);
    assert_eq!(link.changes(), NOTHING);
}

#[test]
fn a_held_fader_is_dropped_when_the_pads_move() {
    let (app, mut link, _scratch) = with_pad(MIXER);
    app.ctl(&["wait-idle"]);
    let [x, y, w, h] = place(&app, "#pad-9-padGain");
    let (x, y) = ((x + w / 2.0).to_string(), y + h / 2.0);
    app.ctl(&["move", &x, &y.to_string()]);
    app.ctl(&["down"]);
    app.ctl(&["move", &x, &(y - 40.0).to_string()]);
    assert!(!link.changes().is_empty());
    link.send(&child_removed(&[217], 0));
    app.ctl(&["wait-idle"]);
    app.ctl(&["move", &x, &(y - 80.0).to_string()]);
    app.ctl(&["key", "esc"]);
    app.ctl(&["up"]);
    assert_eq!(link.changes(), NOTHING);
}

#[test]
fn the_back_channel_is_never_offered() {
    let (app, mut link, _scratch) = with_pad(MIXER);
    app.reads("pad-9-padMixerMode", "Censor");
    app.ctl(&["wait-for", "#pad-9-padMixerMode-2"]);
    app.hides("id=pad-9-padMixerMode-3 ");
    for mode in [1, 3] {
        link.send(&set("padMixerMode", V::Int(mode)));
        app.reads("pad-9-padMixerMode", "unavailable");
        app.tap("#pad-9-padMixerMode-text");
        app.hides("id=pad-9-padMixerMode-0 ");
        link.send(&set("padMixerMode", V::Int(0)));
        app.reads("pad-9-padMixerMode", "Censor");
    }
    assert_eq!(link.changes(), NOTHING);
}

#[test]
fn what_the_device_sets_with_the_function_shows_up() {
    let (app, mut link, _scratch) = with_pad(MIXER);
    app.tap("#pad-9-padMixerMode-1");
    assert_eq!(link.changes(), [set("padMixerMode", V::Int(2))]);
    link.send(&set("padMixerTriggerMode", V::Int(1)));
    link.send(&set("padMixerFadeInSeconds", V::Double(3.0)));
    link.send(&set("padMixerFadeOutSeconds", V::Double(3.0)));
    app.reads("pad-9-padMixerTriggerMode", "Latching");
    app.reads("pad-9-padMixerFadeInSeconds", "3.0 s");
    app.reads("pad-9-padMixerFadeOutSeconds", "3.0 s");
    link.send(&set("padMixerMode", V::Int(0)));
    link.send(&set("padMixerCensorCustom", V::Bool(true)));
    app.shows_part("This pad plays a sound of its own.");
    assert_eq!(link.changes(), NOTHING);
}

#[test]
fn turning_custom_off_asks() {
    let (app, mut link, _scratch) = with_pad(MIDI);
    let custom = |on| set("padTriggerCustom", V::Bool(on));
    app.tap("#pad-9-padTriggerCustom");
    assert_eq!(link.changes(), [custom(true)]);
    app.tap("#pad-9-padTriggerCustom");
    app.shows_part("set the message of this pad to its default. Your own values are lost.");
    app.tap("#cancel");
    app.ctl(&["wait-gone", "#cancel"]);
    assert_eq!(link.changes(), NOTHING);
    app.tap("#pad-9-padTriggerCustom");
    app.tap_when_shown("#confirm");
    assert_eq!(link.changes(), [custom(false)]);
    app.shows_part("Sends control change 9 on channel 1");
}

#[test]
fn a_name_is_sent_once_and_to_the_pad_it_was_typed_for() {
    let (app, mut link, _scratch) = with_pad(EFFECT);
    link.send(&child_added(&[217], 9, &pad(10, EFFECT)));
    let first = "abcdefghijklmnopqrstuvwxyz0123456789";
    app.tap("#pad-name");
    app.ctl(&["type", "x"]);
    app.ctl(&["key", "esc"]);
    app.ctl(&["key", "enter"]);
    // Typed and taken back.
    app.tap("#pad-name");
    app.ctl(&["type", "x"]);
    app.ctl(&["key", "backspace"]);
    app.ctl(&["key", "enter"]);
    assert_eq!(link.changes(), NOTHING);

    // Nothing more fits after 40, and no other script is typed at all.
    app.tap("#pad-name");
    app.ctl(&["type", "€"]);
    app.ctl(&["type", first]);
    app.ctl(&["type", "z"]);
    assert_eq!(link.changes(), NOTHING);
    app.tap("#pad-10");
    let long = set(
        "padName",
        V::Text("Mineabcdefghijklmnopqrstuvwxyz0123456789"),
    );
    assert_eq!(link.changes(), [long]);
    app.reads("pad-10-padColourIndex", "Blue");

    // Leaving the page takes the name too.
    app.tap("#pad-name");
    app.ctl(&["type", "2"]);
    app.tap("#page-mixer");
    let second = property_changed(&[217, 9], "padName", V::Text("Mine2"));
    assert_eq!(link.changes(), [second]);
}

/// `two_pads`, with what transfer mode needs at `SYSTEM`.
fn with_transfer_mode(mut tree: N, mode: i32) -> N {
    let props = vec![
        ("transferModeType", V::Int(mode)),
        ("remountPadStorage", V::Bool(false)),
    ];
    tree.children.push(n("SYSTEM", props, vec![]));
    tree
}

const SYSTEM: [i32; 1] = [3];
const OLD: &str = "/Application/emmc-data/pads/10/sound.wav";
const NEW: &str = "/Application/emmc-data/pads/10/sound-2.wav";

fn transfer_mode(mode: i32) -> Vec<u8> {
    property_changed(&SYSTEM, "transferModeType", V::Int(mode))
}

/// A short WAV file: mono, 44.1 kHz, 16 bits.
const WAV: &[u8] = b"RIFF\x2c\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x44\xac\0\0\x88\x58\x01\0\
    \x02\0\x10\0data\x08\0\0\0\0\0\0\x10\0\0\0\xf0";

/// The app with this tree on the pads, a drive with the old sound of pad 9, and a
/// new sound on the computer.
struct Studio {
    app: App,
    link: Link,
    _device: SimulatedDevice,
    scratch: Scratch,
}

impl Studio {
    fn new(tree: &N) -> Self {
        Self::start(tree, App::start)
    }

    fn start(tree: &N, start: impl FnOnce(&Scratch, &[&str]) -> App) -> Self {
        let scratch = Scratch::new();
        let device = SimulatedDevice::new(&scratch);
        std::fs::create_dir_all(scratch.path("drive/pads/10")).unwrap();
        std::fs::write(scratch.path("drive/pads/10/sound.wav"), "old").unwrap();
        std::fs::write(scratch.path("Air horn.wav"), WAV).unwrap();
        let path = |name: &str| scratch.path(name).to_str().unwrap().to_owned();
        let simulated = device.path().to_str().unwrap().to_owned();
        let args = ["--simulate", &simulated, "--storage", &path("drive")];
        let app = start(&scratch, &args);
        app.enlarge();
        let link = app.connect(&device, tree);
        app.tap("#page-pads");
        app.tap("#pad-9");
        app.ctl(&["wait-idle"]);
        Self {
            app,
            link,
            _device: device,
            scratch,
        }
    }

    /// Drops a file on the pad 9.
    fn drops(&self, name: &str) {
        self.app.tap("#pad-9");
        let path = self.scratch.path(name);
        self.app.ctl(&["drop", path.to_str().unwrap()]);
    }

    fn expects(&mut self, message: Vec<u8>) {
        assert_eq!(self.link.next_change(), message);
    }

    /// The device looks at the files again.
    fn remounts(&mut self) {
        let again = |on| property_changed(&SYSTEM, "remountPadStorage", V::Bool(on));
        self.expects(again(true));
        self.link.send(&again(false));
    }

    /// The end of every transfer that changed files.
    fn ends(&mut self) {
        self.remounts();
        self.expects(transfer_mode(0));
        self.app.ctl(&["wait-gone", "~Do not unplug"]);
        assert_eq!(self.link.changes(), NOTHING);
    }

    fn drive(&self, folder: &str) -> Vec<String> {
        names(&self.scratch.path("drive").join(folder))
    }

    fn kept(&self) -> Vec<String> {
        names(&self.scratch.path("state/oxicaster/simulated/sounds"))
    }
}

fn names(folder: &std::path::Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// `two_pads(true)`, but the pad 9 plays this sound.
fn with_sound(path: &'static str, name: &'static str) -> N {
    let mut tree = with_transfer_mode(two_pads(true), 2);
    for (property, value) in &mut tree.children[1].children[0].props {
        match *property {
            "padType" => *value = V::Int(1),
            "padFilePath" => *value = V::Text(path),
            "padName" => *value = V::Text(name),
            _ => {}
        }
    }
    tree
}

/// The same outside transfer mode.
fn at_rest(mut tree: N) -> N {
    tree.children[3].props[0].1 = V::Int(0);
    tree
}

/// The state with the sound pad oxicaster makes in `two_pads(false)`.
fn with_new_sound(path: &'static str) -> N {
    let mut tree = with_transfer_mode(with_new_pad(1, "Air horn"), 2);
    for (property, value) in &mut tree.children[1].children[1].props {
        match *property {
            "padFilePath" => *value = V::Text(path),
            "padEnvStop" | "padEnvFadeOut" => *value = V::Double(1.0),
            _ => {}
        }
    }
    tree
}

/// Takes the messages that make a sound pad in `two_pads(false)`.
fn expect_new_sound(link: &mut Link, path: &'static str) {
    let set = |name, v| property_changed(&[1, 1], name, v);
    // Voice effects, the node and its 47 properties.
    for _ in 0..54 {
        link.next_change();
    }
    for message in [
        set("padType", V::Int(1)),
        set("padEnvStop", V::Double(1.0)),
        set("padEnvFadeOut", V::Double(1.0)),
        set("padName", V::Text("Air horn")),
        set("padColourIndex", V::Int(9)),
        set("padFilePath", V::Text(path)),
    ] {
        assert_eq!(link.next_change(), message);
    }
    link.expect_handshake();
}

#[test]
fn a_sound_is_dropped_on_an_empty_place() {
    let mut studio = Studio::new(&with_transfer_mode(two_pads(false), 0));
    for kind in ["sound", "effect", "mixer", "midi"] {
        studio.app.ctl(&["wait-for", &format!("#make-{kind}")]);
    }
    // No sound.
    studio.drops("drive/pads/10/sound.wav");
    studio
        .app
        .shows("\u{201c}sound.wav\u{201d} is neither a WAV nor an MP3 file.");
    assert_eq!(studio.link.changes(), NOTHING);

    std::fs::remove_dir_all(studio.scratch.path("drive/pads/10")).unwrap();
    studio.drops("Air horn.wav");
    studio.expects(transfer_mode(2));
    studio
        .app
        .shows("Loading the sound. Do not unplug the Streamer X.");
    studio.app.hides("is neither a WAV");
    studio.remounts();
    expect_new_sound(&mut studio.link, OLD);
    studio.link.send(&full_sync(&with_new_sound(OLD)));
    studio.ends();
    studio.app.shows("Sound pad");
    studio.app.shows("Air horn");
    studio.app.hides("not as oxicaster made it");
    let on_drive = std::fs::read(studio.scratch.path("drive/pads/10/sound.wav"));
    assert_eq!(on_drive.unwrap(), WAV);
    assert_eq!(studio.kept(), [""; 0]);
}

#[test]
fn a_dropped_sound_replaces_the_old_one() {
    let mut studio = Studio::new(&at_rest(with_sound(OLD, "Mine")));
    studio.drops("Air horn.wav");
    studio.app.shows_part("Replace the sound of");
    studio
        .app
        .shows_part("state/oxicaster/simulated/sounds first.");
    studio.app.tap("#cancel");
    studio.app.ctl(&["wait-gone", "#cancel"]);
    assert_eq!(studio.link.changes(), NOTHING);

    studio.drops("Air horn.wav");
    studio.app.tap_when_shown("#confirm");
    studio.expects(transfer_mode(2));
    studio.remounts();
    let set = |name, v| property_changed(&[1, 0], name, V::Text(v));
    studio.expects(set("padFilePath", ""));
    studio.expects(set("padFilePath", NEW));
    studio.expects(set("padName", "Air horn"));
    studio.link.expect_handshake();
    // The old one is there until the pad plays the new one.
    assert_eq!(studio.drive("pads/10"), ["sound-2.wav", "sound.wav"]);
    studio.link.send(&full_sync(&with_sound(NEW, "Air horn")));
    studio.ends();
    assert_eq!(studio.drive("pads/10"), ["sound-2.wav"]);
    let kept = studio.kept();
    assert!(
        kept.len() == 1 && kept[0].ends_with(" Mine.wav"),
        "{kept:?}"
    );
}

#[test]
fn a_sound_pad_is_cleared_with_its_file() {
    let mut studio = Studio::new(&at_rest(with_sound(OLD, "Mine")));
    studio.app.ctl(&["wait-for", "#export-sound"]);
    studio.app.tap("#clear-pad");
    studio.app.shows_part("simulated/sounds first.");
    studio.app.tap("#confirm");
    studio.expects(transfer_mode(2));
    studio.expects(property_changed(&[1, 0], "padFilePath", V::Text("")));
    studio.expects(child_removed(&[1], 0));
    studio.link.expect_handshake();
    let cleared = with_transfer_mode(two_pads(false), 2);
    studio.link.send(&full_sync(&cleared));
    studio.ends();
    studio.app.shows("Empty pad");
    assert_eq!(studio.drive("pads"), [""; 0]);
    assert_eq!(studio.kept().len(), 1);
}

#[test]
fn pads_change_from_and_to_sounds() {
    let mut studio = Studio::new(&at_rest(with_sound(OLD, "Mine")));
    studio.app.tap("#pad-kind-midi");
    studio.app.tap_when_shown("#confirm");
    studio.expects(transfer_mode(2));
    studio.expects(property_changed(&[1, 0], "padFilePath", V::Text("")));
    studio.expects(child_removed(&[1], 0));
    studio.link.expect_handshake();
    let cleared = with_transfer_mode(two_pads(false), 2);
    studio.link.send(&full_sync(&cleared));
    expect_new_pad(&mut studio.link, MIDI, "MIDI10", 8);
    let made = with_transfer_mode(colored(with_new_pad(MIDI, "MIDI10"), 8), 2);
    studio.link.send(&full_sync(&made));
    studio.ends();
    studio.app.shows("MIDI pad");
    assert_eq!(studio.drive("pads"), [""; 0]);

    // Now the pad is behind the other one, and its voice effects are the defaults.
    studio.drops("Air horn.wav");
    studio
        .app
        .shows_part("to a sound pad with \u{201c}Air horn.wav\u{201d}?");
    studio.app.tap("#confirm");
    studio.expects(transfer_mode(2));
    studio.remounts();
    studio.expects(child_removed(&[1], 1));
    studio.link.expect_handshake();
    let mut cleared = with_transfer_mode(with_new_pad(MIDI, "MIDI10"), 2);
    cleared.children[1].children.pop();
    studio.link.send(&full_sync(&cleared));
    let writes = studio.link.next_change();
    assert_eq!(writes, child_added(&[1], 1, &n("PAD", vec![], vec![])));
    for _ in 0..53 {
        studio.link.next_change();
    }
    studio.link.expect_handshake();
    studio
        .link
        .send(&full_sync(&colored(with_new_sound(OLD), 8)));
    studio.ends();
    studio.app.shows("Sound pad");
    studio.app.reads("pad-9-padColourIndex", "Blue");
    studio.app.hides("not as oxicaster made it");
}

#[test]
fn a_press_on_a_sound_pad_can_be_set() {
    let mut studio = Studio::new(&at_rest(with_sound(OLD, "Mine")));
    let set = |name, v| property_changed(&[1, 0], name, v);
    let on = |name| set(name, V::Bool(true));
    studio
        .app
        .shows("A press starts it, the next one stops it. Then it goes on where it stopped.");
    studio.app.tap("#pad-9-padPlayMode-1");
    let hold = [set("padPlayMode", V::Int(1)), on("padReplay")];
    assert_eq!(studio.link.changes(), hold);
    studio.app.shows("Plays while the pad is held.");
    studio.app.hides("id=pad-9-padReplay ");
    studio.app.tap("#pad-9-padLoop");
    assert_eq!(studio.link.changes(), [on("padLoop")]);
    studio.app.tap("#pad-9-padPlayMode-2");
    assert_eq!(studio.link.changes(), [set("padPlayMode", V::Int(2))]);
    studio
        .app
        .shows("A press plays it to the end, another one starts it again.");
    studio.app.hides("id=pad-9-padLoop ");
    studio.app.tap("#pad-9-padPlayMode-0");
    assert_eq!(studio.link.changes(), [set("padPlayMode", V::Int(0))]);
    studio
        .app
        .shows("A press starts it, the next one stops it. Then it starts from the beginning.");
}

#[test]
fn transfer_mode_that_was_left_on_is_ended_by_the_user() {
    let mut studio = Studio::new(&with_sound(OLD, "Mine"));
    studio
        .app
        .shows_part("The Streamer X is in transfer mode, so its pads are locked.");
    studio.app.hides("id=pad-name ");
    studio.app.hides("id=clear-pad ");
    studio.app.hides("id=load-sound ");
    studio.drops("Air horn.wav");
    studio.app.hides("id=confirm ");
    assert_eq!(studio.link.changes(), NOTHING);
    studio.app.tap("#end-transfer");
    assert_eq!(studio.link.changes(), [transfer_mode(0)]);
    studio.app.ctl(&["wait-gone", "#end-transfer"]);
    studio.app.ctl(&["wait-for", "#clear-pad"]);
}

#[test]
fn the_window_closes_after_the_transfer() {
    let mut studio = Studio::new(&at_rest(with_sound(OLD, "Mine")));
    studio.app.tap("#clear-pad");
    studio.app.tap_when_shown("#confirm");
    studio.expects(transfer_mode(2));
    studio.expects(property_changed(&[1, 0], "padFilePath", V::Text("")));
    studio.expects(child_removed(&[1], 0));
    studio.link.expect_handshake();
    let mut quit = studio.app.press_close();
    studio
        .app
        .shows("oxicaster closes when the transfer is over.");
    assert!(studio.app.host.try_wait().unwrap().is_none());
    let cleared = with_transfer_mode(two_pads(false), 2);
    studio.link.send(&full_sync(&cleared));
    studio.remounts();
    studio.expects(transfer_mode(0));
    quit.wait().unwrap();
    assert!(studio.app.host.wait().unwrap().success());
    assert_eq!(studio.kept().len(), 1);
}

#[test]
fn a_new_version_starts_after_the_transfer() {
    let releases = Releases::new();
    let mut studio = Studio::start(&at_rest(with_sound(OLD, "Mine")), |scratch, args| {
        releases::start(&releases, scratch, args)
    });
    studio.app.tap_when_shown("#update");
    studio.app.shows("Restart");
    studio.app.tap("#clear-pad");
    studio.app.tap_when_shown("#confirm");
    studio.expects(transfer_mode(2));
    studio.expects(property_changed(&[1, 0], "padFilePath", V::Text("")));
    studio.expects(child_removed(&[1], 0));
    studio.link.expect_handshake();
    studio.app.tap("#update");
    studio
        .app
        .shows("oxicaster restarts when the transfer is over.");
    assert!(studio.app.host.try_wait().unwrap().is_none());
    assert_eq!(releases::files(&studio.scratch), ["my.AppImage"]);
    let cleared = with_transfer_mode(two_pads(false), 2);
    studio.link.send(&full_sync(&cleared));
    studio.remounts();
    studio.expects(transfer_mode(0));
    assert!(studio.app.host.wait().unwrap().success());
    assert_eq!(releases::started(&studio.scratch)[0], "connect=1");
    assert_eq!(studio.kept().len(), 1);
}

/// Clicks a point, which changes nothing, then drags it. The changes it sent.
fn pull(app: &App, link: &mut Link, name: &str, right: f32, up: f32) -> Vec<Vec<u8>> {
    let id = format!("#pad-9-{name}-point");
    app.ctl(&["wait-for", &id]);
    app.ctl(&["wait-idle"]);
    app.tap(&id);
    assert_eq!(link.changes(), NOTHING, "{name}");
    if right == 0.0 {
        drag(app, &id, up, "4", "100");
    } else {
        drag_right(app, &id, right);
    }
    link.changes()
}

#[test]
fn points_set_what_they_show() {
    const FAR: f32 = 2000.0;
    let (app, mut link, _scratch) = with_pad(EFFECT);
    let top = |name| voice(name, level(1.0));
    app.tap("#voice-echo");
    let changes = pull(&app, &mut link, "echoDelay", FAR, 0.0);
    assert_eq!(changes.last(), Some(&top("echoDelay")));
    // To the side it does not touch the level.
    let level_name = b"echoMix";
    assert!(
        !changes
            .iter()
            .any(|change| change.windows(level_name.len()).any(|w| w == level_name))
    );
    for (name, sets, right, up) in [
        ("echoDelay", "echoMix", 0.0, FAR),
        ("echoDecay", "echoDecay", 0.0, FAR),
        ("echoLowCut", "echoLowCut", FAR, 0.0),
        ("echoHighCut", "echoHighCut", FAR, 0.0),
    ] {
        let changes = pull(&app, &mut link, name, right, up);
        assert_eq!(changes.last(), Some(&top(sets)), "{name}");
    }
    app.tap("#voice-reverb");
    for (name, right, up) in [
        ("reverbMix", 0.0, FAR),
        ("reverbLowCut", FAR, 0.0),
        ("reverbHighCut", FAR, 0.0),
    ] {
        let changes = pull(&app, &mut link, name, right, up);
        assert_eq!(changes.last(), Some(&top(name)), "{name}");
    }

    link.send(&set("padType", V::Int(MIXER)));
    let changes = pull(&app, &mut link, "padGain", 0.0, FAR);
    assert_eq!(changes.last(), Some(&set("padGain", V::Double(0.0))));
    link.send(&set("padMixerMode", V::Int(2)));
    for name in ["padMixerFadeOutSeconds", "padMixerFadeInSeconds"] {
        for (right, end) in [(FAR, 3.0), (-FAR, 0.0)] {
            let changes = pull(&app, &mut link, name, right, 0.0);
            assert_eq!(changes.last(), Some(&set(name, V::Double(end))), "{name}");
        }
    }
    link.send(&set("padMixerMode", V::Int(4)));
    let changes = pull(&app, &mut link, "duckerDepth", 0.0, FAR);
    let depth = property_changed(&[1], "duckerDepth", V::Double(0.0));
    assert_eq!(changes.last(), Some(&depth));
}

#[test]
fn pitch_is_dragged_in_whole_semitones() {
    let (app, mut link, _scratch) = with_pad(EFFECT);
    let name = "pitchShiftSemitones";
    app.tap("#voice-pitch-shift");
    link.send(&voice(name, V::Double(6.9)));
    app.reads("pad-9-pitchShiftSemitones", "+6.9");
    app.tap("#pad-9-pitchShiftSemitones");
    let whole: Vec<_> = (-12..=12)
        .map(|semitones| voice(name, V::Double(f64::from(semitones))))
        .collect();
    let by_point = pull(&app, &mut link, name, -300.0, 0.0);
    drag(&app, "#pad-9-pitchShiftSemitones", 60.0, "8", "100");
    let by_number = link.changes();
    for changes in [by_point, by_number] {
        assert!(!changes.is_empty());
        assert!(changes.iter().all(|change| whole.contains(change)));
    }

    link.send(&voice(name, V::Double(3.0)));
    app.reads("pad-9-pitchShiftSemitones", "+3.0");
    press(&app, "#pad-9-pitchShiftSemitones", "right");
    assert_eq!(link.next_change(), voice(name, level(3.1)));
}

#[test]
fn midi_numbers_can_be_typed() {
    let (app, mut link, _scratch) = with_pad(MIDI);
    link.send(&set("padTriggerCustom", V::Bool(true)));
    link.send(&set("padTriggerChannel", V::Int(15)));
    app.reads("pad-9-padTriggerChannel", "15");
    let type_into = |name: &str, digits: &str, key: &str| {
        app.tap(&format!("#pad-9-{name}"));
        app.ctl(&["type", digits]);
        app.reads(&format!("pad-9-{name}"), digits);
        app.ctl(&["key", key]);
    };
    type_into("padTriggerControl", "60", "enter");
    assert_eq!(link.changes(), [set("padTriggerControl", V::Int(60))]);
    // Enter keeps the focus.
    app.ctl(&["type", "200"]);
    app.ctl(&["key", "enter"]);
    assert_eq!(link.changes(), [set("padTriggerControl", V::Int(127))]);
    type_into("padTriggerChannel", "0", "enter");
    assert_eq!(link.changes(), [set("padTriggerChannel", V::Int(1))]);

    type_into("padTriggerOff", "5", "esc");
    app.reads("pad-9-padTriggerOff", "0");
    // Nothing is left of the digits.
    type_into("padTriggerOff", "5", "backspace");
    app.ctl(&["type", "x"]);
    app.ctl(&["key", "enter"]);
    app.reads("pad-9-padTriggerOff", "0");
    assert_eq!(link.changes(), NOTHING);
    type_into("padTriggerOff", "7", "tab");
    assert_eq!(link.changes(), [set("padTriggerOff", V::Int(7))]);
    // An arrow key goes on from the value and not from the digits.
    type_into("padTriggerOff", "9", "right");
    assert_eq!(link.changes(), [set("padTriggerOff", V::Int(8))]);
}

#[test]
fn lights_set_the_megaphone() {
    let (app, mut link, _scratch) = with_pad(EFFECT);
    app.tap("#voice-megaphone");
    app.tap_when_shown("#pad-9-distortionIntensity-7");
    let intensity = level((7.0_f64 / 9.0) as f32);
    assert_eq!(link.changes(), [voice("distortionIntensity", intensity)]);
    app.reads("pad-9-distortionIntensity", "8");
}

#[test]
fn pads_say_what_they_do() {
    let (app, mut link, _scratch) = with_pad(EFFECT);
    app.shows("No effects");
    link.send(&voice("pitchShiftOn", V::Bool(true)));
    app.shows("Pitch 0");
    link.send(&voice("echoOn", V::Bool(true)));
    app.shows("Echo + Pitch");
    link.send(&set("padType", V::Int(MIXER)));
    app.shows("Censor -12.0 dB");
    link.send(&set("padMixerMode", V::Int(2)));
    app.shows("Fade 1.5 s / 1.5 s");
    link.send(&set("padMixerMode", V::Int(3)));
    app.shows("Mixer");
    link.send(&set("padType", V::Int(MIDI)));
    app.shows("CC 9");
    link.send(&set("padTriggerControl", V::Int(60)));
    link.send(&set("padTriggerType", V::Int(1)));
    link.send(&set("padTriggerCustom", V::Bool(true)));
    app.shows("Note 60");
    app.shows("Sends note 60 on channel 1 when pressed and released. On is 127, off is 0.");
    app.shows("Bank 3 is not on the device. Switch there with its arrows to use this pad.");
    app.tap("#bank-1");
    app.shows("Pitch +7");
}

/// Whether the settings of the pad are all in sight.
fn fits(app: &App, what: &str) {
    app.ctl(&["wait-idle"]);
    let tree = app.tree();
    let line = tree.lines().find(|line| line.contains(" id=pad ")).unwrap();
    let words: Vec<_> = line.split_whitespace().collect();
    let after = |word: &str| words.iter().position(|w| *w == word).unwrap() + 1;
    let height: f32 = words[after("box") + 3].parse().unwrap();
    let (_, content) = words[after("content")].split_once('x').unwrap();
    let content: f32 = content.parse().unwrap();
    assert!(content <= height, "{what}: {content} of {height}");
}

#[test]
fn the_pads_fit_the_smallest_window() {
    let (app, mut link, _scratch) = with_pad(EFFECT);
    app.ctl(&["resize", "984", "624"]);
    for voice in [
        "reverb",
        "echo",
        "megaphone",
        "robot",
        "voice-disguise",
        "pitch-shift",
    ] {
        app.tap(&format!("#voice-{voice}"));
        fits(&app, voice);
    }
    link.send(&set("padType", V::Int(MIXER)));
    app.shows("Mixer pad");
    for mode in 0..3 {
        app.tap_when_shown(&format!("#pad-9-padMixerMode-{mode}"));
        fits(&app, &format!("mode {mode}"));
    }
    link.send(&set("padType", V::Int(MIDI)));
    link.send(&set("padTriggerCustom", V::Bool(true)));
    app.ctl(&["wait-for", "#pad-9-padTriggerOff"]);
    fits(&app, "MIDI");
    link.send(&set("padType", V::Int(1)));
    link.send(&set("padFilePath", V::Text(OLD)));
    app.ctl(&["wait-for", "#export-sound"]);
    for mode in 0..3 {
        app.tap(&format!("#pad-9-padPlayMode-{mode}"));
        fits(&app, &format!("play mode {mode}"));
    }
    // The four tiles of an empty place are in the window.
    app.tap("#pad-8");
    app.ctl(&["wait-for", "#make-midi"]);
    let [x, _, width, _] = place(&app, "#make-midi");
    assert!(x + width <= 984.0 - 12.0);
}
