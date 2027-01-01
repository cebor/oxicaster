//! Changing settings in the headless app, seen from the simulated Streamer X.
//! Needs the feature `remote` and a wgpu adapter.
#![cfg(feature = "remote")]

mod support;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use support::app::*;
use support::*;

fn stream(index: i32, v: f32) -> Vec<u8> {
    property_changed(&[index], "streammixmixLevel", level(v))
}

fn headphones(index: i32, v: &'static str) -> Vec<u8> {
    property_changed(&[index], "mixLevelWithAnchor", V::Text(v))
}

/// The effects with the names of their values.
const EFFECTS: [(&str, &[&str]); 7] = [
    ("high-pass-filter", &["hpfFrequency"]),
    (
        "de-esser",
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
        "noise-gate",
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
        "compressor",
        &[
            "compressorThreshold",
            "compressorRatio",
            "compressorAttack",
            "compressorRelease",
            "compressorGain",
        ],
    ),
    (
        "equalizer",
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
        "exciter",
        &["aphexBBTune", "aphexBBDrive", "aphexAETune", "aphexAEMix"],
    ),
    ("panning", &["channelPan"]),
];

/// Chooses a microphone, which selects it on the device if it was not yet.
fn choose(app: &App, link: &mut Link, id: &str) {
    app.tap(&format!("#choose-{id}"));
    let input = match id {
        "microphone" => 0,
        "headset" => 1,
        _ => 2,
    };
    for change in link.changes() {
        assert_eq!(change, selection(input));
    }
}

/// How far the faders of the other sources travel in the large window.
const TRAVEL: f32 = 440.0 - 14.0;

/// The messages are from the USB recording of the RØDECaster App.
#[test]
fn sends_what_the_rodecaster_app_sends() {
    let (app, mut link, _scratch) = real_tree();
    let hex = |bytes: Vec<u8>| {
        let bytes: Vec<_> = bytes.iter().map(|b| format!("{b:02x}")).collect();
        bytes.join(" ")
    };

    link.send(&stream(183, 0.70));
    app.reads("usb-1-streammixmixLevel", "70 %");
    press(&app, "#usb-1-streammixmixLevel", "right");
    assert_eq!(
        hex(link.next_change()),
        "01 01 01 01 b7 73 74 72 65 61 6d 6d 69 78 6d 69 78 4c 65 76 65 6c 00 \
         01 09 04 00 00 00 e0 51 b8 e6 3f"
    );

    link.send(&headphones(59, "0.7|-1"));
    app.reads("microphone-mixLevelWithAnchor", "70 %");
    press(&app, "#microphone-mixLevelWithAnchor", "up");
    assert_eq!(
        hex(link.next_change()),
        "01 01 01 01 3b 6d 69 78 4c 65 76 65 6c 57 69 74 68 41 6e 63 68 6f 72 00 \
         01 09 05 30 2e 37 31 7c 2d 31 00"
    );

    app.tap("#pads-mixLink");
    assert_eq!(
        hex(link.next_change()),
        "01 01 01 01 a9 6d 69 78 4c 69 6e 6b 00 01 01 03"
    );

    press(&app, "#microphone-inputMicrophoneGain", "left");
    assert_eq!(
        hex(link.next_change()),
        "01 01 01 01 bf 69 6e 70 75 74 4d 69 63 72 6f 70 68 6f 6e 65 47 61 69 6e 00 \
         01 05 01 35 00 00 00"
    );

    app.tap("#microphone-hpfOn");
    assert_eq!(
        hex(link.next_change()),
        "01 01 01 01 1c 68 70 66 4f 6e 00 01 01 03"
    );

    app.tap("#microphone-inputPower");
    app.tap_when_shown("#confirm");
    assert_eq!(
        hex(link.next_change()),
        "01 01 01 01 bf 69 6e 70 75 74 50 6f 77 65 72 00 01 05 01 01 00 00 00"
    );

    app.tap("#microphone-inputMicrophoneType");
    app.tap_when_shown("#confirm");
    assert_eq!(
        hex(link.next_change()),
        "01 01 01 01 bf 69 6e 70 75 74 4d 69 63 72 6f 70 68 6f 6e 65 54 79 70 65 00 \
         01 05 01 01 00 00 00"
    );

    // Processing off is the property on.
    app.tap("#microphone-channelBypassProcessing");
    assert_eq!(
        hex(link.next_change()),
        "01 01 01 01 1c 63 68 61 6e 6e 65 6c 42 79 70 61 73 73 50 72 6f 63 65 73 73 69 6e 67 00 \
         01 01 02"
    );

    app.tap("#effect-panning");
    link.send(&property_changed(&[28], "channelPan", level(0.47)));
    app.reads("microphone-channelPan", "left 6 %");
    press(&app, "#microphone-channelPan", "down");
    assert_eq!(
        hex(link.next_change()),
        "01 01 01 01 1c 63 68 61 6e 6e 65 6c 50 61 6e 00 01 09 04 00 00 00 e0 a3 70 dd 3f"
    );

    app.tap("#effect-high-pass-filter");
    link.send(&property_changed(&[28], "hpfSlope", V::Double(0.0)));
    app.reads("microphone-hpfSlope", "6 dB/Oct");
    app.tap("#microphone-hpfSlope-1");
    assert_eq!(
        hex(link.next_change()),
        "01 01 01 01 1c 68 70 66 53 6c 6f 70 65 00 01 09 04 00 00 00 60 55 55 d5 3f"
    );
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
}

#[test]
fn a_drag_starts_where_the_slider_is_and_ends_where_the_hand_does() {
    let (app, mut link, _device, _scratch) = connected(&mix_tree());
    // USB 2 starts at 16 percent.
    drag(&app, "#usb-2-streammixmixLevel", TRAVEL / 2.0, "60", "600");
    app.reads("usb-2-streammixmixLevel", "66 %");
    let changes = link.changes();
    assert_eq!(changes.last(), Some(&stream(16, 0.66)));
    // Heard while dragging, but not more often than every 20 ms.
    assert!((3..=40).contains(&changes.len()), "{} sent", changes.len());
}

#[test]
fn a_point_of_the_equalizer_follows_the_hand_in_both_directions() {
    let (app, mut link, _scratch) = real_tree();
    app.reads("microphone-eqMidBell", "400 Hz");
    let point = "#microphone-eqMidBell-point";
    app.ctl(&["wait-idle"]);
    let center = |app: &App| {
        let [x, y, w, h] = place(app, point);
        (x + w / 2.0, y + h / 2.0)
    };
    let (x, y) = center(&app);
    let (to_x, to_y) = (x + 60.0, y - 50.0);
    let [from_x, from_y, x2, y2] = [x, y, to_x, to_y].map(|v| v.to_string());
    app.ctl(&["drag", &from_x, &from_y, &x2, &y2, "12", "200"]);
    app.ctl(&["wait-idle"]);
    // Within one step of a hundredth of the range.
    let (x, y) = center(&app);
    assert!((x - to_x).abs() < 6.0, "{x} is not {to_x}");
    assert!((y - to_y).abs() < 4.0, "{y} is not {to_y}");
    assert!(link.changes().len() >= 2);

    // It stops at the ends of its band.
    let [x, y] = [x, y].map(|v| v.to_string());
    app.ctl(&["drag", &x, &y, "0", "2999", "6", "100"]);
    app.reads("microphone-eqMidBell", "200 Hz");
    app.reads("microphone-eqMidGain", "-12.0 dB");
}

#[test]
fn clicks_and_the_wheel_change_nothing() {
    let (app, mut link, _device, _scratch) = connected(&mix_tree());
    for id in ["#usb-2-streammixmixLevel", "#usb-2-mixLevelWithAnchor"] {
        let [x, y, w, h] = place(&app, id);
        for y in [y + 4.0, y + h / 2.0, y + h - 4.0] {
            let (x, y) = ((x + w / 2.0).to_string(), y.to_string());
            app.ctl(&["click", &x, &y]);
            app.ctl(&["dblclick", &x, &y]);
            app.ctl(&["scroll", &x, &y, "3"]);
            app.ctl(&["scroll", &x, &y, "-3"]);
        }
        // Without a button held, the pointer moves nothing.
        app.ctl(&["move", "10", "10"]);
    }
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
}

#[test]
fn escape_brings_back_the_exact_value() {
    let (app, mut link, _scratch) = real_tree();
    let exact = 0.527_046_263_217_926;
    let before = property_changed(&[28], "hpfFrequency", V::Double(exact));
    link.send(&before);
    app.tap("#effect-high-pass-filter");
    app.reads("microphone-hpfFrequency", "70.0 Hz");
    // A point of the equalizer holds two settings.
    app.tap("#effect-equalizer");
    app.reads("microphone-eqMidBell", "400 Hz");
    let [x, y, w, h] = place(&app, "#microphone-eqMidBell-point");
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    app.ctl(&["click", &x.to_string(), &y.to_string()]);
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
    app.ctl(&["move", &x.to_string(), &y.to_string()]);
    app.ctl(&["down"]);
    app.ctl(&["move", &(x + 60.0).to_string(), &(y - 40.0).to_string()]);
    let moved = link.changes();
    assert_eq!(moved.len(), 2);
    app.ctl(&["key", "esc"]);
    let back = [
        property_changed(&[28], "eqMidBell", V::Double(f64::from(1.0_f32 / 3.0))),
        property_changed(&[28], "eqMidGain", V::Double(0.5)),
    ];
    assert_eq!(link.changes(), back);
    app.ctl(&["up"]);

    app.tap("#effect-high-pass-filter");
    let [x, y, w, h] = place(&app, "#microphone-hpfFrequency");
    let (x, y) = ((x + w / 2.0).to_string(), y + h / 2.0);
    app.ctl(&["move", &x, &y.to_string()]);
    app.ctl(&["down"]);
    app.ctl(&["move", &x, &(y - 30.0).to_string()]);
    let moved = link.next_change();
    assert_ne!(moved, before);
    app.ctl(&["key", "esc"]);
    assert_eq!(link.next_change(), before);
    app.reads("microphone-hpfFrequency", "70.0 Hz");
    // The hand is still there, but holds nothing any more.
    app.ctl(&["move", &x, &(y - 60.0).to_string()]);
    app.ctl(&["up"]);
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
}

#[test]
fn linked_levels_take_the_same_value() {
    let (app, mut link, _device, _scratch) = connected(&mix_tree());
    // Input 0 has the first block of mixes, after 10 channels, 12 stream levels
    // and 12 inputs.
    link.send(&headphones(34, "0.10|-1"));
    app.reads("microphone-mixLevelWithAnchor", "10 %");
    app.tap("#microphone-mixLink");
    let linked = property_changed(&[34], "mixLink", V::Bool(true));
    assert_eq!(link.next_change(), linked);
    app.reads("microphone-mixLink", "linked");

    press(&app, "#microphone-streammixmixLevel", "right");
    assert_eq!(link.next_change(), stream(10, 0.11));
    assert_eq!(link.next_change(), headphones(34, "0.11|-1"));
    press(&app, "#microphone-mixLevelWithAnchor", "right");
    assert_eq!(link.next_change(), headphones(34, "0.12|-1"));
    assert_eq!(link.next_change(), stream(10, 0.12));

    // Escape brings back both.
    let [x, y, ..] = place(&app, "#microphone-streammixmixLevel");
    let (x, y) = ((x + 10.0).to_string(), y + 200.0);
    app.ctl(&["move", &x, &y.to_string()]);
    app.ctl(&["down"]);
    app.ctl(&["move", &x, &(y - 0.1 * (440.0 - 22.0)).to_string()]);
    app.reads("microphone-mixLevelWithAnchor", "22 %");
    link.changes();
    app.ctl(&["key", "esc"]);
    app.ctl(&["up"]);
    let back = link.changes();
    assert_eq!(back, [stream(10, 0.12), headphones(34, "0.12|-1")]);
}

#[test]
fn asks_before_it_links_unequal_levels() {
    let (app, mut link, _device, _scratch) = connected(&mix_tree());
    let linked = property_changed(&[34], "mixLink", V::Bool(true));
    for no in ["tap #cancel", "key esc"] {
        app.tap("#microphone-mixLink");
        app.shows_part("10 % in the stream mix, 20 % in the headphone mix. Linking leaves");
        app.ctl(&no.split(' ').collect::<Vec<_>>());
        app.ctl(&["wait-gone", "#cancel"]);
    }
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());

    app.tap("#microphone-mixLink");
    app.tap_when_shown("#confirm");
    // The levels stay as they are until one is moved.
    assert_eq!(link.changes(), [linked]);
    app.reads("microphone-streammixmixLevel", "10 %");
    app.reads("microphone-mixLevelWithAnchor", "20 %");
    press(&app, "#microphone-streammixmixLevel", "right");
    let both = [stream(10, 0.11), headphones(34, "0.11|-1")];
    assert_eq!(link.changes(), both);
    // Apart again without a question.
    app.tap("#microphone-mixLink");
    app.reads("microphone-mixLink", "not linked");
}

#[test]
fn phantom_power_asks_before_it_is_turned_on() {
    let (app, mut link, _scratch) = real_tree();
    let power = |v| property_changed(&[191], "inputPower", V::Int(v));
    app.reads("microphone-inputPower", "P48 off");
    app.tap("#microphone-inputPower");
    app.shows_part("P48 puts 48 V on the input of Microphone.");
    app.tap("#cancel");
    app.ctl(&["wait-gone", "#cancel"]);
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());

    app.tap("#microphone-inputPower");
    app.tap_when_shown("#confirm");
    assert_eq!(link.changes(), [power(1)]);
    app.reads("microphone-inputPower", "P48 on");
    app.tap("#microphone-inputPower");
    assert_eq!(link.changes(), [power(0)]);
    app.reads("microphone-inputPower", "P48 off");
}

#[test]
fn instrument_asks_and_brings_its_own_gain() {
    let (app, mut link, _scratch) = real_tree();
    let kind = |v| property_changed(&[191], "inputMicrophoneType", V::Int(v));
    let gain = |v| property_changed(&[191], "inputInstrumentGain", V::Int(v));
    let switch = "#microphone-inputMicrophoneType";
    app.reads("microphone-inputMicrophoneType", "Instrument off");
    app.tap(switch);
    // While Advanced is on, the device leaves the effect values alone.
    app.shows_part("to 20 dB and replaces Depth, Sparkle and Punch. Your own values");
    app.tap("#cancel");
    app.ctl(&["wait-gone", "#cancel"]);
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());

    app.tap(switch);
    app.tap_when_shown("#confirm");
    assert_eq!(link.changes(), [kind(1)]);
    app.reads("microphone-inputMicrophoneType", "Instrument on");
    link.send(&gain(20));
    app.reads("microphone-inputInstrumentGain", "20 dB");
    app.hides("id=microphone-inputMicrophoneGain");
    press(&app, "#microphone-inputInstrumentGain", "right");
    assert_eq!(link.changes(), [gain(21)]);

    app.tap(switch);
    app.shows_part("set the gain of Microphone to 25 dB");
    app.tap_when_shown("#confirm");
    assert_eq!(link.changes(), [kind(3)]);
    app.reads("microphone-inputMicrophoneGain", "54 dB");

    // Switched on the device. It had 0 before the RØDECaster App wrote 3.
    link.send(&kind(1));
    app.reads("microphone-inputInstrumentGain", "21 dB");
    app.reads("microphone-inputMicrophoneType", "Instrument on");
    link.send(&kind(0));
    app.reads("microphone-inputMicrophoneGain", "54 dB");
    app.reads("microphone-inputMicrophoneType", "Instrument off");

    let advanced = property_changed(&[28], "channelAdvancedProcessing", V::Bool(false));
    link.send(&advanced);
    app.reads("microphone-channelAdvancedProcessing", "Advanced off");
    app.tap(switch);
    app.shows_part("Depth, Sparkle, Punch and the effect values they set.");
}

#[test]
fn turning_advanced_off_asks_and_shows_what_the_device_resets() {
    let (app, mut link, _scratch) = real_tree();
    let advanced = |on| property_changed(&[28], "channelAdvancedProcessing", V::Bool(on));
    app.tap("#microphone-channelAdvancedProcessing");
    app.shows_part("set the effects of Microphone to its defaults");
    app.tap("#cancel");
    app.ctl(&["wait-gone", "#cancel"]);
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());

    app.tap("#microphone-channelAdvancedProcessing");
    app.tap_when_shown("#confirm");
    assert_eq!(link.changes(), [advanced(false)]);
    app.ctl(&["wait-gone", "#effect-compressor"]);
    link.send(&property_changed(&[28], "compressorGain", V::Double(1.0)));
    // On again without a question: that resets nothing.
    app.tap("#microphone-channelAdvancedProcessing");
    assert_eq!(link.changes(), [advanced(true)]);
    app.tap_when_shown("#effect-compressor");
    app.reads("microphone-compressorGain", "9.0 dB");
}

#[test]
fn without_advanced_depth_sparkle_and_punch_replace_the_effect_values() {
    let (app, mut link, _scratch) = real_tree();
    let advanced = |on| property_changed(&[28], "channelAdvancedProcessing", V::Bool(on));
    app.hides("id=microphone-channelDepth");
    app.tap("#effect-compressor");
    link.send(&advanced(false));
    for caption in ["Fuller lows", "Brighter highs", "Tighter, more even"] {
        app.shows(caption);
    }
    // Nothing of the single effects is left.
    app.ctl(&["wait-gone", "#effect-compressor"]);
    app.hides("compressorOn");
    app.hides("compressorGain");
    press(&app, "#microphone-channelDepth", "right");
    // As in the USB recording of the RØDECaster App.
    let message = [
        &[1, 1, 1, 1, 0x1c][..],
        b"channelDepth\0",
        &[1, 9, 4, 0, 0, 0, 0xc0, 0x1e, 0x85, 0xe3, 0x3f],
    ];
    assert_eq!(link.next_change(), message.concat());
    for name in ["channelSparkle", "channelPunch"] {
        press(&app, &format!("#microphone-{name}"), "left");
        let expected = property_changed(&[28], name, level(0.59));
        assert_eq!(link.next_change(), expected);
    }
    link.send(&property_changed(&[28], "compressorGain", V::Double(1.0)));
    app.tap("#microphone-channelBypassProcessing");
    assert_eq!(link.changes().len(), 1);
    link.send(&advanced(true));
    // What the device computed shows up in the effects.
    app.reads("microphone-compressorGain", "9.0 dB");
    app.hides("id=microphone-channelDepth");
}

#[test]
fn without_advanced_a_panning_is_told() {
    let (app, mut link, _scratch) = real_tree();
    let set = |name, v| property_changed(&[28], name, v);
    let told = "Panned left 30 %. Change it in Advanced.";
    link.send(&set("channelPan", V::Double(0.35)));
    link.send(&set("channelAdvancedProcessing", V::Bool(false)));
    app.shows(told);
    link.send(&set("channelPan", V::Double(0.5)));
    app.loses(told);
    link.send(&set("channelPan", V::Double(0.35)));
    app.shows(told);
    link.send(&set("channelPanOn", V::Bool(false)));
    app.loses(told);
    link.send(&set("channelBypassProcessing", V::Bool(true)));
    app.shows("Processing is off: the effects do nothing.");
}

#[test]
fn the_effects_are_reset_in_steps_and_advanced_stays_as_it_was() {
    let (app, mut link, _scratch) = real_tree();
    let set = |name, v| property_changed(&[28], name, v);
    let advanced = |on| set("channelAdvancedProcessing", V::Bool(on));
    let simple = ["channelDepth", "channelSparkle", "channelPunch"];
    for name in simple {
        link.send(&set(name, V::Double(0.25)));
    }
    app.tap("#microphone-reset");
    app.shows_part("all values, Depth, Sparkle and Punch.");
    app.tap("#cancel");
    app.ctl(&["wait-gone", "#cancel"]);
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());

    app.tap("#microphone-reset");
    app.tap_when_shown("#confirm");
    app.shows("Resetting");
    // Everything else waits, and looks like it.
    app.hides("id=microphone-channelBypassProcessing ");
    app.tap("#microphone-channelBypassProcessing-text");
    assert_eq!(link.next_change(), advanced(false));
    // The view does not follow the steps.
    app.hides("id=microphone-channelDepth");
    for name in simple {
        assert_eq!(link.next_change(), set(name, level(0.6)));
    }
    assert_eq!(link.next_change(), advanced(true));
    assert_eq!(link.next_change(), advanced(false));
    assert_eq!(link.next_change(), advanced(true));
    app.shows("Reset effects");
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());

    link.send(&advanced(false));
    link.send(&set("channelPunch", V::Double(0.25)));
    app.reads("microphone-channelPunch", "25 %");
    app.tap("#microphone-reset");
    app.tap_when_shown("#confirm");
    assert_eq!(link.next_change(), set("channelPunch", level(0.6)));
    assert_eq!(link.next_change(), advanced(true));
    assert_eq!(link.next_change(), advanced(false));
    app.shows("Reset effects");
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
}

#[test]
fn a_reset_stops_when_a_change_cannot_be_sent() {
    let (app, link, _scratch) = real_tree();
    link.refuse();
    app.tap("#microphone-reset");
    app.tap_when_shown("#confirm");
    app.shows_part("A change could not be sent");
    app.loses("Resetting");
    app.shows("Read-only");
}

#[test]
fn a_setting_the_device_does_not_have_as_expected_is_locked() {
    let (app, mut link, _scratch) = real_tree();
    link.send(&property_removed(&[28], "eqOn"));
    app.shows("unavailable");
    app.tap("#microphone-eqOn");
    link.send(&property_changed(&[28], "eqLowGain", V::Int(1)));
    link.send(&property_changed(&[28], "eqMidGain", V::Double(1.5)));
    link.send(&property_changed(&[191], "inputMicrophoneGain", V::Int(77)));
    link.send(&property_changed(&[191], "inputPower", V::Int(-1)));
    link.send(&property_changed(&[191], "inputMicrophoneType", V::Int(5)));
    app.reads("microphone-inputPower", "P48 unavailable");
    app.reads("microphone-inputMicrophoneType", "Instrument unavailable");
    for id in ["inputPower", "inputMicrophoneType"] {
        app.tap(&format!("#microphone-{id}-text"));
    }
    app.hides("id=confirm");
    // Another layout locks all mix levels, but not the rest.
    link.send(&child_moved(&[], 31, 32));
    for (id, value) in [
        ("microphone-eqLowGain", "unavailable"),
        ("microphone-eqMidGain", "unavailable"),
        ("microphone-inputMicrophoneGain", "77 dB"),
        ("usb-2-streammixmixLevel", "unavailable"),
    ] {
        app.reads(id, value);
        press(&app, &format!("#{id}"), "right");
        drag(&app, &format!("#{id}"), 40.0, "4", "50");
    }
    app.tap("#microphone-mixLink");
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
    choose(&app, &mut link, "headset");
    press(&app, "#headset-inputMicrophoneGain", "right");
    assert_eq!(link.changes().len(), 1);
}

#[test]
fn app_and_device_have_the_same_microphone_selected() {
    let (app, mut link, _scratch) = real_tree();
    app.tap("#choose-microphone");
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
    app.tap("#choose-headset");
    // From the USB recording of the RØDECaster App.
    let recorded = b"\x01\x01\x01\x01\x0fsystemChannelSelected\0\x01\x05\x01\x01\0\0\0";
    assert_eq!(link.changes(), [recorded.to_vec()]);

    link.send(&selection(2));
    app.reads("wireless-inputMicrophoneGain", "0 dB");
    // Nothing is sent back, and a selection oxicaster does not know changes nothing.
    link.send(&selection(7));
    app.ctl(&["wait-idle"]);
    app.reads("wireless-inputMicrophoneGain", "0 dB");
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
    app.ctl(&["key", "1"]);
    app.reads("microphone-inputMicrophoneGain", "54 dB");
    assert_eq!(link.changes(), [selection(0)]);

    // A held fader stays until the hand lets go.
    let [x, y, w, h] = place(&app, "#microphone-inputMicrophoneGain");
    let (x, y) = ((x + w / 2.0).to_string(), (y + h / 2.0).to_string());
    app.ctl(&["move", &x, &y]);
    app.ctl(&["down"]);
    link.send(&selection(1));
    app.ctl(&["wait-idle"]);
    app.reads("microphone-inputMicrophoneGain", "54 dB");
    app.ctl(&["up"]);
    app.reads("headset-inputMicrophoneGain", "15 dB");
}

#[test]
fn without_a_known_selection_choosing_only_shows_the_microphone() {
    let (app, mut link, _scratch) = real_tree();
    link.send(&property_removed(&[15], "systemChannelSelected"));
    app.ctl(&["wait-idle"]);
    app.tap("#choose-headset");
    app.reads("headset-inputMicrophoneGain", "15 dB");
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
}

#[test]
fn a_change_that_cannot_be_sent_locks_everything_until_reconnecting() {
    let (app, link, device, _scratch) = connected(&mix_tree());
    link.refuse();
    press(&app, "#usb-2-streammixmixLevel", "right");
    app.shows_part("A change could not be sent");
    app.shows("Read-only");
    app.reads("preset", "Custom");
    app.hides("id=preset-gaming");
    press(&app, "#usb-2-streammixmixLevel", "right");
    app.reads("usb-2-streammixmixLevel", "17 %");

    let mut again = app.connect(&device, &mix_tree());
    app.loses("Read-only");
    // The real value is back, and nothing was sent again.
    app.reads("usb-2-streammixmixLevel", "16 %");
    assert_eq!(again.changes(), Vec::<Vec<u8>>::new());
    press(&app, "#usb-2-streammixmixLevel", "right");
    assert_eq!(again.next_change(), stream(16, 0.17));
}

#[test]
fn a_message_that_does_not_fit_locks_everything_until_reconnecting() {
    let (app, mut link, device, _scratch) = connected(&mix_tree());
    link.send(&property_changed(&[999], "x", V::Int(1)));
    app.shows_part("Unreadable messages: 1.");
    app.shows("Read-only");
    // Not even a new dump unlocks them.
    link.send(&full_sync(&mix_tree()));
    app.ctl(&["wait-idle"]);
    app.shows("Read-only");
    press(&app, "#usb-2-streammixmixLevel", "right");
    drag(&app, "#usb-2-streammixmixLevel", 40.0, "4", "50");
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());

    let mut again = app.connect(&device, &mix_tree());
    app.loses("Read-only");
    press(&app, "#usb-2-streammixmixLevel", "right");
    assert_eq!(again.next_change(), stream(16, 0.17));
}

#[test]
fn the_last_change_wins_but_a_held_slider_stays_with_the_hand() {
    let (app, mut link, _device, _scratch) = connected(&mix_tree());
    press(&app, "#usb-2-streammixmixLevel", "right");
    assert_eq!(link.next_change(), stream(16, 0.17));
    link.send(&stream(16, 0.9));
    app.reads("usb-2-streammixmixLevel", "90 %");
    app.ctl(&["key", "left"]);
    assert_eq!(link.next_change(), stream(16, 0.89));

    let [x, y, w, h] = place(&app, "#usb-2-streammixmixLevel");
    let (x, y) = ((x + w / 2.0).to_string(), y + h / 2.0);
    app.ctl(&["move", &x, &y.to_string()]);
    app.ctl(&["down"]);
    app.ctl(&["move", &x, &(y + TRAVEL / 10.0).to_string()]);
    app.reads("usb-2-streammixmixLevel", "79 %");
    link.send(&stream(16, 0.3));
    link.send(&stream(15, 0.44));
    app.reads("hdmi-streammixmixLevel", "44 %");
    app.reads("usb-2-streammixmixLevel", "79 %");
    app.ctl(&["up"]);
    app.reads("usb-2-streammixmixLevel", "30 %");
}

#[test]
fn own_changes_are_in_the_list_of_the_latest() {
    let (app, mut link, _device, _scratch) = connected(&mix_tree());
    link.send(&headphones(34, "0.5|-1"));
    app.reads("microphone-mixLevelWithAnchor", "50 %");
    press(&app, "#microphone-mixLevelWithAnchor", "right");
    app.tap("#page-device");
    app.shows_part("to \"0.51|-1\"");
}

fn mode(path: &Path) -> u32 {
    path.metadata().unwrap().permissions().mode() & 0o777
}

#[test]
fn every_connect_makes_a_backup_and_the_last_ten_stay() {
    let scratch = Scratch::new();
    let backups = scratch.path("state/oxicaster/simulated");
    std::fs::create_dir_all(&backups).unwrap();
    for old in 0..12 {
        std::fs::write(backups.join(format!("dump-{old:013}.json")), "old").unwrap();
    }
    std::fs::write(backups.join("notes.txt"), "mine").unwrap();
    let device = SimulatedDevice::new(&scratch);
    let path = device.path().to_str().unwrap();
    let app = App::start(&scratch, &["--simulate", path]);
    let _link = app.connect(&device, &mix_tree());

    assert_eq!(mode(&backups), 0o700);
    let mut files: Vec<_> = std::fs::read_dir(&backups)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    assert!(files.pop().unwrap().ends_with("notes.txt"));
    assert_eq!(files.len(), 10);
    assert!(files[0].ends_with("dump-0000000000003.json"));
    let newest = files.last().unwrap();
    assert_eq!(mode(newest), 0o600);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(newest).unwrap()).unwrap();
    assert_eq!(saved["device"], "RØDE Streamer X");
    assert_eq!(saved["state"]["children"].as_array().unwrap().len(), 154);
}

#[test]
fn nothing_can_be_changed_without_a_backup() {
    let scratch = Scratch::new();
    std::fs::write(scratch.path("state"), "not a directory").unwrap();
    let device = SimulatedDevice::new(&scratch);
    let path = device.path().to_str().unwrap();
    let app = App::start(&scratch, &["--simulate", path]);
    app.enlarge();
    let mut link = app.connect(&device, &mix_tree());
    app.shows_part("Nothing can be changed without a backup");
    app.shows("Read-only");
    press(&app, "#usb-2-streammixmixLevel", "right");
    app.tap("#usb-2-mixLink");
    app.reads("usb-2-streammixmixLevel", "16 %");
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
}

/// The middle of an element.
fn center(app: &App, id: &str) -> (f32, f32) {
    let [x, y, w, h] = place(app, id);
    (x + w / 2.0, y + h / 2.0)
}

fn click(app: &App, command: &str, id: &str) {
    let (x, y) = center(app, id);
    app.ctl(&[command, &x.to_string(), &y.to_string()]);
}

/// Where a point goes for higher raw values.
#[derive(Clone, Copy)]
enum Toward {
    Up,
    Down,
    Right,
    UpAndRight,
}

#[test]
fn every_point_moves_its_values_to_their_ends_and_a_click_moves_none() {
    use Toward::*;
    let (app, mut link, _scratch) = real_tree();
    for (effect, points) in [
        ("high-pass-filter", &[(&["hpfFrequency"][..], Right)][..]),
        (
            "de-esser",
            &[
                (&["deesserFrequency", "deesserThreshold"], UpAndRight),
                (&["deesserGain"], Up),
                (&["deesserRatio"], Down),
                (&["deesserAttack"], Right),
                (&["deesserRelease"], Right),
            ],
        ),
        (
            "noise-gate",
            &[
                (&["noiseGateThreshold"], Up),
                (&["noiseGateHysteresis"], Down),
                (&["noiseGateRange"], Down),
                (&["noiseGateAttack"], Right),
                (&["noiseGateHold"], Right),
                (&["noiseGateRelease"], Right),
            ],
        ),
        (
            "compressor",
            &[
                (&["compressorThreshold"], Up),
                (&["compressorGain"], Up),
                (&["compressorRatio"], Down),
                (&["compressorAttack"], Right),
                (&["compressorRelease"], Right),
            ],
        ),
        (
            "equalizer",
            &[
                (&["eqLowShelf", "eqLowGain"], UpAndRight),
                (&["eqMidBell", "eqMidGain"], UpAndRight),
                (&["eqHighBell", "eqHighGain"], UpAndRight),
            ],
        ),
        (
            "exciter",
            &[
                (&["aphexBBTune", "aphexBBDrive"], UpAndRight),
                (&["aphexAETune", "aphexAEMix"], UpAndRight),
            ],
        ),
        ("panning", &[(&["channelPan"], Right)]),
    ] {
        app.tap(&format!("#effect-{effect}"));
        for (names, toward) in points {
            app.ctl(&["wait-idle"]);
            let point = format!("#microphone-{}-point", names[0]);
            click(&app, "click", &point);
            assert_eq!(link.changes(), Vec::<Vec<u8>>::new(), "{point}");
            let (x, y) = center(&app, &point);
            let (to_x, to_y) = match toward {
                Up => (x, 0.0),
                Down => (x, 2999.0),
                Right => (1599.0, y),
                UpAndRight => (1599.0, 0.0),
            };
            let [x, y, to_x, to_y] = [x, y, to_x, to_y].map(|v| v.to_string());
            app.ctl(&["drag", &x, &y, &to_x, &to_y, "6", "100"]);
            let changes = link.changes();
            for name in *names {
                let last = changes.iter().rev().find(|change| {
                    change
                        .windows(name.len())
                        .any(|part| part == name.as_bytes())
                });
                let end = property_changed(&[28], name, level(1.0));
                assert_eq!(last, Some(&end), "{name}");
            }
        }
    }
}

/// What the effects of a new microphone have.
fn defaults() -> serde_json::Value {
    let recording = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/streamer-x.reports");
    let output = oxicaster()
        .args(["dump", "--simulate"])
        .arg(recording)
        .output()
        .unwrap();
    let dump: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    dump["state"]["children"][28]["properties"].clone()
}

#[test]
fn a_double_click_and_delete_bring_back_the_exact_default() {
    let (app, mut link, _scratch) = real_tree();
    let defaults = defaults();
    let set = |name: &str, v: f64| property_changed(&[28], name, V::Double(v));
    let default = |name: &str| set(name, defaults[name]["value"].as_f64().unwrap());
    for (effect, names) in EFFECTS {
        app.tap(&format!("#effect-{effect}"));
        for name in names {
            let id = format!("#microphone-{name}");
            link.send(&set(name, 0.9));
            app.ctl(&["wait-idle"]);
            click(&app, "dblclick", &id);
            assert_eq!(link.next_change(), default(name), "{name}");
            link.send(&set(name, 0.9));
            app.ctl(&["wait-idle"]);
            press(&app, &id, "delete");
            assert_eq!(link.next_change(), default(name), "{name}");
        }
    }

    app.tap("#effect-equalizer");
    link.send(&set("eqMidBell", 0.9));
    link.send(&set("eqMidGain", 0.9));
    app.ctl(&["wait-idle"]);
    click(&app, "dblclick", "#microphone-eqMidBell-point");
    let both = [default("eqMidBell"), default("eqMidGain")];
    assert_eq!(link.changes(), both);

    app.tap("#effect-high-pass-filter");
    link.send(&set("hpfSlope", 1.0));
    app.reads("microphone-hpfSlope", "24 dB/Oct");
    press(&app, "#microphone-hpfSlope-3", "delete");
    assert_eq!(link.changes(), [default("hpfSlope")]);
}

#[test]
fn a_double_click_and_delete_leave_gain_and_mix_levels_alone() {
    let (app, mut link, _scratch) = real_tree();
    for id in [
        "#microphone-inputMicrophoneGain",
        "#microphone-streammixmixLevel",
        "#usb-1-streammixmixLevel",
    ] {
        click(&app, "dblclick", id);
        app.ctl(&["key", "delete"]);
    }
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
}

fn link_of(index: i32, on: bool) -> Vec<u8> {
    property_changed(&[index], "mixLink", V::Bool(on))
}

/// What Gaming sends to a device with `mix_tree`.
fn gaming() -> [Vec<u8>; 10] {
    [
        link_of(144, true),
        stream(13, 0.71),
        headphones(144, "0.71|-1"),
        stream(14, 0.0),
        headphones(104, "0.71|-1"),
        stream(15, 0.0),
        headphones(114, "0.71|-1"),
        link_of(124, true),
        stream(16, 0.71),
        headphones(124, "0.71|-1"),
    ]
}

#[test]
fn a_preset_sets_its_levels_and_custom_brings_back_the_own_ones() {
    let (app, mut link, _device, _scratch) = connected(&mix_tree());
    app.reads("preset", "Custom");
    app.tap("#preset-gaming");
    assert_eq!(link.changes(), gaming());
    app.reads("preset", "Gaming");

    app.tap("#preset-custom");
    let back = [
        link_of(144, false),
        stream(13, 0.13),
        headphones(144, "0.31|-1"),
        stream(14, 0.14),
        headphones(104, "0.27|-1"),
        stream(15, 0.15),
        headphones(114, "0.28|-1"),
        link_of(124, false),
        stream(16, 0.16),
        headphones(124, "0.29|-1"),
    ];
    assert_eq!(link.changes(), back);
    app.reads("preset", "Custom");
}

#[test]
fn a_changed_preset_says_so_and_leaves_custom_alone() {
    let (app, mut link, _device, _scratch) = connected(&mix_tree());
    app.tap("#preset-gaming");
    link.changes();
    press(&app, "#hdmi-streammixmixLevel", "right");
    assert_eq!(link.changes(), [stream(15, 0.01)]);
    app.reads("preset", "Gaming, changed");
    app.tap("#preset-gaming");
    assert_eq!(link.changes(), [stream(15, 0.0)]);
    app.reads("preset", "Gaming");

    press(&app, "#hdmi-streammixmixLevel", "right");
    app.reads("preset", "Gaming, changed");
    // From one preset to another, Custom stays too.
    app.tap("#preset-video-call");
    app.reads("preset", "Video Call");
    app.tap("#preset-custom");
    app.reads("hdmi-streammixmixLevel", "15 %");
    app.reads("preset", "Custom");
}

#[test]
fn custom_outlives_the_session() {
    let (app, mut link, device, _scratch) = connected(&mix_tree());
    app.tap("#preset-gaming");
    assert_eq!(link.changes(), gaming());
    drop(link);
    app.shows("Not connected");

    let mut link = app.connect(&device, &mix_tree());
    app.reads("preset", "Gaming, changed");
    link.send(&stream(15, 0.5));
    app.reads("hdmi-streammixmixLevel", "50 %");
    app.tap("#preset-custom");
    assert_eq!(link.changes(), [stream(15, 0.15)]);
    app.reads("preset", "Custom");
}

#[test]
fn no_preset_without_saving_custom() {
    let (app, mut link, _device, scratch) = connected(&mix_tree());
    let in_the_way = scratch.path("state/oxicaster/simulated/presets.json.new");
    std::fs::create_dir(&in_the_way).unwrap();
    app.tap("#preset-gaming");
    app.shows_part("The preset was not chosen");
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
    app.reads("preset", "Custom");

    std::fs::remove_dir(&in_the_way).unwrap();
    app.tap("#preset-gaming");
    assert_eq!(link.changes(), gaming());
    app.reads("preset", "Gaming");
    app.hides("The preset was not chosen");
}

#[test]
fn presets_that_cannot_be_read_are_kept() {
    let scratch = Scratch::new();
    let dir = scratch.path("state/oxicaster/simulated");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("presets.json");
    std::fs::write(&file, "{ broken").unwrap();
    let device = SimulatedDevice::new(&scratch);
    let app = App::simulated(&scratch, device.path());
    app.enlarge();
    let _link = app.connect(&device, &mix_tree());
    app.shows_part("Presets cannot be used");
    app.hides("id=preset-gaming");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");
}

#[test]
fn the_title_bar_fits_the_smallest_window() {
    let (app, _link, _device, _scratch) = connected(&mix_tree());
    app.tap("#preset-gaming");
    press(&app, "#hdmi-streammixmixLevel", "right");
    app.reads("preset", "Gaming, changed");
    // 960x600 with the shadow around it.
    app.ctl(&["resize", "984", "624"]);
    app.ctl(&["wait-idle"]);
    let [custom, _, custom_width, _] = place(&app, "#preset-custom");
    let [close, _, close_width, _] = place(&app, "#window-close");
    assert!(
        custom + custom_width < close,
        "{custom} {custom_width} {close}"
    );
    assert!(close + close_width <= 972.0, "{close} {close_width}");
}
