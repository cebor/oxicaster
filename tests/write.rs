//! Changing settings in the headless app, seen from the simulated Streamer X.
//! Needs the feature `remote` and a wgpu adapter.
#![cfg(feature = "remote")]

mod support;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use support::app::*;
use support::*;

/// The double the RØDECaster App sends: in single precision.
fn level(v: f32) -> V {
    V::Double(f64::from(v))
}

fn stream(index: i32, v: f32) -> Vec<u8> {
    property_changed(&[index], "streammixmixLevel", level(v))
}

fn headphones(index: i32, v: &'static str) -> Vec<u8> {
    property_changed(&[index], "mixLevelWithAnchor", V::Text(v))
}

/// The app, connected to a device with the state tree of a real one.
fn real_tree() -> (App, Link, Scratch) {
    let scratch = Scratch::new();
    let device = SimulatedDevice::new(&scratch);
    let path = device.path().to_str().unwrap();
    let app = App::start(&scratch, &["--simulate", path]);
    app.enlarge();
    app.tap("#connect");
    let mut link = device.accept();
    link.send_reports(&streamer_x());
    app.shows("Changes go to the device at once");
    (app, link, scratch)
}

/// Clicks a slider, which only focuses it, and presses a key.
fn press(app: &App, id: &str, key: &str) {
    app.ctl(&["wait-for", id]);
    app.tap(id);
    app.ctl(&["key", key]);
}

/// The position of an element: left, top, width, height.
fn place(app: &App, id: &str) -> [f32; 4] {
    let reply = app.ctl(&["find", id]);
    let numbers: Vec<f32> = reply
        .split_whitespace()
        .filter_map(|word| word.parse().ok())
        .collect();
    numbers.try_into().unwrap()
}

fn drag(app: &App, id: &str, by: f32, steps: &str, ms: &str) {
    let [x, y, w, h] = place(app, id);
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    let to = (x + by).to_string();
    let (x, y) = (x.to_string(), y.to_string());
    app.ctl(&["drag", &x, &y, &to, &y, steps, ms]);
}

/// The messages are from the USB recording of the RØDECaster App.
#[test]
fn sends_what_the_rodecaster_app_sends() {
    let (app, mut link, _scratch) = real_tree();
    let hex = |bytes: Vec<u8>| {
        let bytes: Vec<_> = bytes.iter().map(|b| format!("{b:02x}")).collect();
        bytes.join(" ")
    };

    link.send(&stream(183, 0.70));
    app.shows("Stream mix 70 %");
    press(&app, "#usb-1-streammixmixLevel", "right");
    assert_eq!(
        hex(link.next_change()),
        "01 01 01 01 b7 73 74 72 65 61 6d 6d 69 78 6d 69 78 4c 65 76 65 6c 00 \
         01 09 04 00 00 00 e0 51 b8 e6 3f"
    );

    link.send(&headphones(59, "0.7|-1"));
    app.shows("Headphone mix 70 %");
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

    // Processing off is the property on.
    app.tap("#microphone-channelBypassProcessing");
    assert_eq!(
        hex(link.next_change()),
        "01 01 01 01 1c 63 68 61 6e 6e 65 6c 42 79 70 61 73 73 50 72 6f 63 65 73 73 69 6e 67 00 \
         01 01 02"
    );

    link.send(&property_changed(&[28], "channelPan", level(0.47)));
    app.shows("Pan left 6 %");
    press(&app, "#microphone-channelPan", "down");
    assert_eq!(
        hex(link.next_change()),
        "01 01 01 01 1c 63 68 61 6e 6e 65 6c 50 61 6e 00 01 09 04 00 00 00 e0 a3 70 dd 3f"
    );

    link.send(&property_changed(&[28], "hpfSlope", V::Double(0.0)));
    app.shows("Slope 6 dB/Oct");
    press(&app, "#microphone-hpfSlope", "right");
    assert_eq!(
        hex(link.next_change()),
        "01 01 01 01 1c 68 70 66 53 6c 6f 70 65 00 01 09 04 00 00 00 60 55 55 d5 3f"
    );
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
}

#[test]
fn every_setting_goes_to_its_own_node() {
    let (app, mut link, _scratch) = real_tree();
    // The two levels of each source move apart.
    for (id, stream_node, headphone_node) in [
        ("microphone", 179, 59),
        ("headset", 180, 69),
        ("wireless", 181, 79),
        ("pads", 182, 169),
        ("usb-1", 183, 129),
        ("hdmi", 184, 139),
        ("usb-2", 185, 149),
    ] {
        link.send(&headphones(headphone_node, "0.5|-1"));
        link.send(&stream(stream_node, 0.5));
        let link_off = property_changed(&[headphone_node], "mixLink", V::Bool(false));
        link.send(&link_off);
        app.ctl(&["wait-for", &format!("#{id}-mixLevelWithAnchor")]);
        press(&app, &format!("#{id}-streammixmixLevel"), "right");
        assert_eq!(link.next_change(), stream(stream_node, 0.51), "{id}");
        press(&app, &format!("#{id}-mixLevelWithAnchor"), "left");
        let expected = headphones(headphone_node, "0.49|-1");
        assert_eq!(link.next_change(), expected, "{id}");
    }
    for (id, node, gain) in [
        ("microphone", 191, 55),
        ("headset", 192, 16),
        ("wireless", 193, 1),
    ] {
        press(&app, &format!("#{id}-inputMicrophoneGain"), "right");
        let expected = property_changed(&[node], "inputMicrophoneGain", V::Int(gain));
        assert_eq!(link.next_change(), expected, "{id}");
    }
    for name in [
        "hpfOn",
        "deesserOn",
        "noiseGateOn",
        "compressorOn",
        "eqOn",
        "aphexOn",
        "channelPanOn",
    ] {
        link.send(&property_changed(&[28], name, V::Bool(false)));
        app.ctl(&["wait-idle"]);
        app.tap(&format!("#microphone-{name}"));
        let expected = property_changed(&[28], name, V::Bool(true));
        assert_eq!(link.next_change(), expected, "{name}");
    }
    for name in [
        "hpfFrequency",
        "deesserThreshold",
        "deesserRatio",
        "deesserAttack",
        "deesserRelease",
        "deesserGain",
        "deesserFrequency",
        "noiseGateThreshold",
        "noiseGateAttack",
        "noiseGateHold",
        "noiseGateRelease",
        "noiseGateRange",
        "noiseGateHysteresis",
        "compressorThreshold",
        "compressorRatio",
        "compressorAttack",
        "compressorRelease",
        "compressorGain",
        "eqLowShelf",
        "eqLowGain",
        "eqMidBell",
        "eqMidGain",
        "eqHighBell",
        "eqHighGain",
        "aphexBBTune",
        "aphexBBDrive",
        "aphexAETune",
        "aphexAEMix",
        "channelPan",
    ] {
        link.send(&property_changed(&[28], name, V::Double(0.5)));
        app.ctl(&["wait-idle"]);
        press(&app, &format!("#microphone-{name}"), "right");
        let expected = property_changed(&[28], name, level(0.51));
        assert_eq!(link.next_change(), expected, "{name}");
    }
    // What has side effects or is not confirmed has no control.
    let tree = app.tree();
    for id in [
        "microphone-emergencyMuteActive",
        "microphone-channelDepth",
        "microphone-channelSparkle",
        "microphone-channelPunch",
        "headset-hpfOn",
        "wireless-hpfOn",
    ] {
        assert!(!tree.contains(&format!("id={id}")), "{id} is a control");
    }
}

#[test]
fn the_gain_stops_at_the_limits_of_its_input() {
    let (app, mut link, _scratch) = real_tree();
    for (id, node, min, max) in [
        ("microphone", 191, 0, 76),
        ("headset", 192, 0, 40),
        ("wireless", 193, -24, 12),
    ] {
        let id = format!("#{id}-inputMicrophoneGain");
        let gain = |v| property_changed(&[node], "inputMicrophoneGain", V::Int(v));
        drag(&app, &id, 400.0, "4", "100");
        assert_eq!(link.changes().last(), Some(&gain(max)));
        app.ctl(&["key", "right"]);
        drag(&app, &id, -400.0, "4", "100");
        assert_eq!(link.changes().last(), Some(&gain(min)));
        app.ctl(&["key", "left"]);
        assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
    }
}

#[test]
fn a_drag_starts_where_the_slider_is_and_ends_where_the_hand_does() {
    let (app, mut link, _device, _scratch) = connected(&mix_tree());
    // The track is 140 wide; USB 2 starts at 16 percent.
    drag(&app, "#usb-2-streammixmixLevel", 70.0, "60", "600");
    app.shows("Stream mix 66 %");
    let changes = link.changes();
    assert_eq!(changes.last(), Some(&stream(16, 0.66)));
    // Heard while dragging, but not more often than every 20 ms.
    assert!((3..=40).contains(&changes.len()), "{} sent", changes.len());
}

#[test]
fn clicks_and_the_wheel_change_nothing() {
    let (app, mut link, _device, _scratch) = connected(&mix_tree());
    for id in ["#usb-2-streammixmixLevel", "#usb-2-mixLevelWithAnchor"] {
        let [x, y, w, h] = place(&app, id);
        for x in [x + 2.0, x + w - 2.0] {
            let (x, y) = (x.to_string(), (y + h - 4.0).to_string());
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
    app.shows("Frequency 70.0 Hz");
    let [x, y, w, h] = place(&app, "#microphone-hpfFrequency");
    let (x, y) = (x + w / 2.0, (y + h / 2.0).to_string());
    app.ctl(&["move", &x.to_string(), &y]);
    app.ctl(&["down"]);
    app.ctl(&["move", &(x + 30.0).to_string(), &y]);
    let moved = link.next_change();
    assert_ne!(moved, before);
    app.ctl(&["key", "esc"]);
    assert_eq!(link.next_change(), before);
    app.shows("Frequency 70.0 Hz");
    // The hand is still there, but holds nothing any more.
    app.ctl(&["move", &(x + 60.0).to_string(), &y]);
    app.ctl(&["up"]);
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
}

#[test]
fn linked_levels_take_the_same_value() {
    let (app, mut link, _device, _scratch) = connected(&mix_tree());
    // Input 0 has the first block of mixes, after 10 channels, 12 stream levels
    // and 12 inputs.
    link.send(&headphones(34, "0.10|-1"));
    app.shows("Headphone mix 10 %");
    app.tap("#microphone-mixLink");
    let linked = property_changed(&[34], "mixLink", V::Bool(true));
    assert_eq!(link.next_change(), linked);
    app.shows("Mixes linked");

    press(&app, "#microphone-streammixmixLevel", "right");
    assert_eq!(link.next_change(), stream(10, 0.11));
    assert_eq!(link.next_change(), headphones(34, "0.11|-1"));
    press(&app, "#microphone-mixLevelWithAnchor", "right");
    assert_eq!(link.next_change(), headphones(34, "0.12|-1"));
    assert_eq!(link.next_change(), stream(10, 0.12));

    // Escape brings back both.
    let [x, y, ..] = place(&app, "#microphone-streammixmixLevel");
    let (x, y) = (x + 10.0, (y + 10.0).to_string());
    app.ctl(&["move", &x.to_string(), &y]);
    app.ctl(&["down"]);
    app.ctl(&["move", &(x + 14.0).to_string(), &y]);
    app.shows("Headphone mix 22 %");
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
        app.shows_part("Stream mix 10 %, Headphone mix 20 %. Linking leaves");
        app.ctl(&no.split(' ').collect::<Vec<_>>());
        app.ctl(&["wait-gone", "#cancel"]);
    }
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());

    app.tap("#microphone-mixLink");
    app.tap_when_shown("#confirm");
    // The levels stay as they are until one is moved.
    assert_eq!(link.changes(), [linked]);
    app.shows("Stream mix 10 %");
    app.shows("Headphone mix 20 %");
    press(&app, "#microphone-streammixmixLevel", "right");
    let both = [stream(10, 0.11), headphones(34, "0.11|-1")];
    assert_eq!(link.changes(), both);
    // Apart again without a question.
    app.tap("#microphone-mixLink");
    app.shows("Mixes not linked");
}

#[test]
fn turning_advanced_off_asks_and_shows_what_the_device_resets() {
    let (app, mut link, _scratch) = real_tree();
    let advanced = |on| property_changed(&[28], "channelAdvancedProcessing", V::Bool(on));
    app.tap("#microphone-channelAdvancedProcessing");
    app.shows_part("reset the effects of Microphone");
    app.tap("#cancel");
    app.ctl(&["wait-gone", "#cancel"]);
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());

    app.tap("#microphone-channelAdvancedProcessing");
    app.tap_when_shown("#confirm");
    assert_eq!(link.changes(), [advanced(false)]);
    link.send(&property_changed(&[28], "compressorGain", V::Double(1.0)));
    app.shows("Gain 9.0 dB");
    // On again without a question: that resets nothing.
    app.tap("#microphone-channelAdvancedProcessing");
    assert_eq!(link.changes(), [advanced(true)]);
}

#[test]
fn without_advanced_depth_sparkle_and_punch_replace_the_effect_values() {
    let (app, mut link, _scratch) = real_tree();
    let advanced = |on| property_changed(&[28], "channelAdvancedProcessing", V::Bool(on));
    app.hides("id=microphone-channelDepth");
    link.send(&advanced(false));
    app.shows("Advanced is off: Depth, Sparkle and Punch set the effects below.");
    app.hides("id=microphone-hpf");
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
    // What the device computes shows up in the effects.
    link.send(&property_changed(&[28], "compressorGain", V::Double(1.0)));
    app.shows("Gain 9.0 dB");
    app.tap("#microphone-channelBypassProcessing");
    assert_eq!(link.changes().len(), 1);
    link.send(&advanced(true));
    app.ctl(&["wait-for", "#microphone-hpfOn"]);
    app.hides("id=microphone-channelDepth");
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
    app.shows("Punch 25 %");
    app.tap("#microphone-reset");
    app.shows_part("Depth, Sparkle and Punch. Your own values are lost.");
    app.tap("#cancel");
    app.ctl(&["wait-gone", "#cancel"]);
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());

    app.tap("#microphone-reset");
    app.tap_when_shown("#confirm");
    app.shows("Resetting");
    // Everything else waits.
    app.tap("#microphone-channelBypassProcessing");
    assert_eq!(link.next_change(), advanced(false));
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
    app.shows("Punch 25 %");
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
    let gone = |id: &str| app.ctl(&["wait-gone", id]);
    link.send(&property_removed(&[28], "eqOn"));
    gone("#microphone-eqOn");
    app.shows("Equalizer unavailable");
    link.send(&property_changed(&[28], "eqLowGain", V::Int(1)));
    gone("#microphone-eqLowGain");
    link.send(&property_changed(&[28], "eqMidGain", V::Double(1.5)));
    gone("#microphone-eqMidGain");
    link.send(&property_changed(&[191], "inputMicrophoneGain", V::Int(77)));
    gone("#microphone-inputMicrophoneGain");
    // Another layout locks all mix levels, but not the rest.
    link.send(&child_moved(&[], 31, 32));
    gone("#usb-2-streammixmixLevel");
    gone("#microphone-mixLink");
    app.ctl(&["wait-for", "#headset-inputMicrophoneGain"]);
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
}

#[test]
fn a_change_that_cannot_be_sent_locks_everything_until_reconnecting() {
    let (app, link, device, _scratch) = connected(&mix_tree());
    link.refuse();
    press(&app, "#usb-2-streammixmixLevel", "right");
    app.shows_part("A change could not be sent");
    app.shows("Read-only");
    app.ctl(&["wait-gone", "#usb-2-streammixmixLevel"]);

    let mut again = app.connect(&device, &mix_tree());
    app.shows("Changes go to the device at once");
    // The real value is back, and nothing was sent again.
    app.shows("Stream mix 16 %");
    assert_eq!(again.changes(), Vec::<Vec<u8>>::new());
    press(&app, "#usb-2-streammixmixLevel", "right");
    assert_eq!(again.next_change(), stream(16, 0.17));
}

#[test]
fn a_message_that_does_not_fit_locks_everything_until_reconnecting() {
    let (app, mut link, device, _scratch) = connected(&mix_tree());
    link.send(&property_changed(&[999], "x", V::Int(1)));
    app.shows_part("Unreadable messages: 1.");
    app.ctl(&["wait-gone", "#usb-2-streammixmixLevel"]);
    // Not even a new dump unlocks them.
    link.send(&full_sync(&mix_tree()));
    app.ctl(&["wait-idle"]);
    app.shows("Read-only");

    let _again = app.connect(&device, &mix_tree());
    app.ctl(&["wait-for", "#usb-2-streammixmixLevel"]);
}

#[test]
fn the_last_change_wins_but_a_held_slider_stays_with_the_hand() {
    let (app, mut link, _device, _scratch) = connected(&mix_tree());
    press(&app, "#usb-2-streammixmixLevel", "right");
    assert_eq!(link.next_change(), stream(16, 0.17));
    link.send(&stream(16, 0.9));
    app.shows("Stream mix 90 %");
    app.ctl(&["key", "left"]);
    assert_eq!(link.next_change(), stream(16, 0.89));

    let [x, y, w, h] = place(&app, "#usb-2-streammixmixLevel");
    let (x, y) = (x + w / 2.0, (y + h / 2.0).to_string());
    app.ctl(&["move", &x.to_string(), &y]);
    app.ctl(&["down"]);
    app.ctl(&["move", &(x - 14.0).to_string(), &y]);
    app.shows("Stream mix 79 %");
    link.send(&stream(16, 0.3));
    link.send(&stream(15, 0.44));
    app.shows("Stream mix 44 %");
    app.shows("Stream mix 79 %");
    app.ctl(&["up"]);
    app.shows("Stream mix 30 %");
}

#[test]
fn own_changes_are_in_the_list_of_the_latest() {
    let (app, mut link, _device, _scratch) = connected(&mix_tree());
    link.send(&headphones(34, "0.5|-1"));
    app.shows("Headphone mix 50 %");
    press(&app, "#microphone-mixLevelWithAnchor", "right");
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
    app.hides("id=usb-2-");
    assert_eq!(link.changes(), Vec::<Vec<u8>>::new());
}
