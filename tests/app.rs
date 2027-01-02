//! The headless app against a simulated Streamer X, seen through its
//! accessibility tree. Needs the feature `remote` and a wgpu adapter.
#![cfg(feature = "remote")]

mod support;

use std::path::Path;

use support::app::*;
use support::*;

#[test]
fn starts_without_touching_the_device() {
    let (app, device, _scratch) = setup();
    app.shows("Disconnected");
    app.ctl(&["wait-idle"]);
    assert!(device.is_untouched());
}

#[test]
fn a_headless_app_without_a_simulated_device_refuses_to_connect() {
    let scratch = Scratch::new();
    let app = App::start(&scratch, &[]);
    app.tap("#connect");
    app.shows("Headless, oxicaster needs --simulate.");
}

/// The app with a recording that the user may not open, and with this script for the
/// `pkexec` of the system, if it has one.
fn locked_out(pkexec: Option<&str>) -> (App, Scratch) {
    let scratch = Scratch::new();
    let recording = scratch.path("recording");
    std::fs::copy("tests/fixtures/small.reports", &recording).unwrap();
    set_mode(&recording, 0o000);
    let programs = scratch.path("programs");
    std::fs::create_dir(&programs).unwrap();
    // The test starts the app with it.
    std::os::unix::fs::symlink("/usr/bin/setpriv", programs.join("setpriv")).unwrap();
    if let Some(script) = pkexec {
        answer_with(&scratch, script);
    }
    let desktop = [("PATH", programs.to_str().unwrap())];
    let args = ["--simulate", recording.to_str().unwrap()];
    let app = App::start_in(&scratch, &args, &desktop);
    app.tap("#connect");
    app.shows_part("No access to ");
    (app, scratch)
}

/// Replaces the made-up `pkexec`. Its script runs in the scratch directory.
fn answer_with(scratch: &Scratch, script: &str) {
    let (new, program) = (scratch.path("new"), scratch.path("programs/pkexec"));
    let folder = scratch.path("").display().to_string();
    let script = format!("#!/bin/sh\nPATH=/usr/bin:/bin\ncd '{folder}'\n{script}\n");
    std::fs::write(&new, script).unwrap();
    set_mode(&new, 0o755);
    std::fs::rename(new, program).unwrap();
}

fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, PermissionsExt::from_mode(mode)).unwrap();
}

#[test]
fn the_access_can_be_set_up_from_the_app() {
    let allows = "printf '%s\\n' \"$@\" > asked; chmod 644 recording";
    let (app, scratch) = locked_out(Some(allows));
    app.tap("#allow-access");
    app.shows("Connected");
    app.hides("id=allow-access ");
    app.hides("No access to");
    let asked = std::fs::read_to_string(scratch.path("asked")).unwrap();
    assert!(asked.starts_with("/bin/sh\n-c\n"), "{asked}");
    let rule = std::fs::read_to_string("packaging/70-oxicaster.rules").unwrap();
    assert!(asked.trim_end().ends_with(rule.trim_end()), "{asked}");
}

#[test]
fn the_access_can_be_tried_again() {
    // Until it is answered, there is no second question.
    let (app, scratch) = locked_out(Some("until [ -e go-on ]; do sleep 0.05; done; exit 126"));
    app.tap("#allow-access");
    app.ctl(&["wait-gone", "#allow-access"]);
    std::fs::write(scratch.path("go-on"), "").unwrap();
    app.ctl(&["wait-for", "#allow-access"]);
    app.hides("could not be set up");

    answer_with(
        &scratch,
        "printf 'Not authorized\\n\\nThis incident has been reported.\\n' >&2; exit 127",
    );
    app.tap("#allow-access");
    app.shows("The access could not be set up: Not authorized.");

    answer_with(&scratch, "chmod 644 recording");
    app.tap_when_shown("#allow-access");
    app.shows("Connected");
    app.hides("could not be set up");
}

#[test]
fn without_a_way_to_ask_for_the_password_there_is_no_button() {
    let (app, _scratch) = locked_out(None);
    app.hides("id=allow-access ");
}

#[test]
fn shows_the_device_and_browses_its_state_tree() {
    let (app, device, _scratch) = setup();
    let _link = app.connect(&device, &small_tree());
    app.shows("RØDE Streamer X");
    app.tap("#page-device");
    app.shows("SOUNDPADS [4]");
    app.hides("PAD padIdx=0 [0]");
    app.tap("#toggle-4");
    app.shows("PAD padIdx=0 [0]");
    app.tap("#toggle-4");
    app.loses("PAD padIdx=0 [0]");

    app.tap("#node-2");
    app.shows("inputMicrophoneGain");
    app.shows("34");
    app.shows("int");
}

#[test]
fn the_keyboard_works_after_connecting() {
    let (app, device, _scratch) = setup();
    app.shows("Disconnected");
    app.ctl(&["key", "tab"]);
    app.ctl(&["key", "enter"]);
    let mut link = device.accept();
    link.answer(&small_tree());
    app.shows("Connected");
    // The three pages and the three microphones come first, then the gain.
    for _ in 0..7 {
        app.ctl(&["key", "tab"]);
    }
    app.ctl(&["key", "up"]);
    app.reads("microphone-inputMicrophoneGain", "35 dB");
    app.tap("#page-device");
    app.tap("#search");
    app.ctl(&["type", "gain"]);
    app.shows("INPUTSOURCE inputId=0 [2]");
    app.loses("SYSTEM [0]");
}

#[test]
fn the_name_in_the_title_bar_opens_the_about_box() {
    let (app, device, _scratch) = setup();
    app.tap("#about-open");
    app.shows(concat!("Version ", env!("CARGO_PKG_VERSION")));
    // A build from source has no file with them.
    app.hides("about-licenses");
    app.ctl(&["key", "escape"]);
    app.ctl(&["wait-gone", "#about"]);
    app.tap("#about-open");
    app.tap_when_shown("#about-close");
    app.ctl(&["wait-gone", "#about"]);

    app.tap("#connect");
    let mut link = device.accept();
    link.send_reports(&streamer_x());
    app.shows("Connected");
    app.tap("#about-open");
    app.ctl(&["wait-for", "#about"]);
    app.ctl(&["key", "2"]);
    assert!(link.changes().is_empty());
    app.ctl(&["key", "escape"]);
    app.ctl(&["wait-gone", "#about"]);
    app.ctl(&["key", "2"]);
    assert_eq!(link.changes().len(), 1);
}

#[test]
fn the_about_box_shows_the_installed_licenses() {
    let installed = Path::new(env!("CARGO_TARGET_TMPDIR")).join("about");
    let (programs, docs) = (installed.join("bin"), installed.join("share/doc/oxicaster"));
    std::fs::create_dir_all(&programs).unwrap();
    std::fs::create_dir_all(&docs).unwrap();
    let program = programs.join("oxicaster");
    let _ = std::fs::remove_file(&program);
    std::fs::hard_link(env!("CARGO_BIN_EXE_oxicaster"), &program).unwrap();
    let lines: String = (1..=500).map(|i| format!("line {i}\n")).collect();
    std::fs::write(docs.join("LICENSES.txt"), lines).unwrap();

    let scratch = Scratch::new();
    let app = App::start_program(&program, &scratch, &[], &[]);
    app.tap("#about-open");
    app.tap_when_shown("#about-licenses");
    app.shows("line 1");
    app.hides("line 500");
    app.tap("#licenses");
    app.ctl(&["key", "end"]);
    app.shows("line 500");
    app.ctl(&["key", "home"]);
    app.shows("line 1");
    app.tap("#about-back");
    app.shows(concat!("Version ", env!("CARGO_PKG_VERSION")));
}

#[test]
fn searches_nodes_and_properties_in_closed_branches() {
    let (app, device, _scratch) = setup();
    let _link = app.connect(&device, &small_tree());
    app.tap("#page-device");
    app.tap("#search");
    app.ctl(&["type", "PADIDX"]);
    app.shows("PAD padIdx=-1 [1]");
    app.loses("SYSTEM [0]");
    app.ctl(&["key", "esc"]);
    app.shows("SYSTEM [0]");
    app.ctl(&["type", "meterx"]);
    app.shows("Nothing found.");
    app.ctl(&["key", "backspace"]);
    app.shows("METER [3]");
}

#[test]
fn follows_every_kind_of_change() {
    let (app, device, _scratch) = setup();
    let mut link = app.connect(&device, &small_tree());
    app.tap("#page-device");
    app.tap("#node-2");

    link.send(&property_changed(&[2], "inputMicrophoneGain", V::Int(35)));
    app.shows("35");
    app.shows("34 to 35");
    app.shows("changed");
    app.loses("changed");

    link.send(&property_changed(&[2], "added", V::Bool(true)));
    app.shows("none to true");
    link.send(&property_removed(&[2], "added"));
    app.shows("none to none");

    // The selection stays on its node while the tree changes around it.
    link.send(&child_added(&[], 0, &n("NEW", vec![], vec![])));
    app.shows("NEW [0]");
    app.shows("INPUTSOURCE inputId=0 [3]");
    link.send(&child_moved(&[], 3, 1));
    app.shows("INPUTSOURCE inputId=0 [1]");
    link.send(&child_removed(&[], 0));
    app.shows("INPUTSOURCE inputId=0 [0]");
    app.loses("NEW [0]");
    app.shows("inputMicrophoneGain");

    link.send(&full_sync(&n(
        "ROOT",
        vec![],
        vec![n("ONLY", vec![], vec![])],
    )));
    app.shows("ONLY [0]");
}

#[test]
fn a_turned_dial_takes_one_row_and_meters_stay_out() {
    let (app, device, _scratch) = setup();
    let mut link = app.connect(&device, &small_tree());
    app.tap("#page-device");
    for gain in 35..=60 {
        link.send(&property_changed(
            &[3],
            "meterLevel",
            V::Double(f64::from(gain)),
        ));
        link.send(&property_changed(&[2], "inputMicrophoneGain", V::Int(gain)));
    }
    app.shows("34 to 60");
    app.hides("to 59");
    app.hides("meterLevel");
    app.tap("#hidden");
    app.shows("0.25 to 60");
    app.tap("#hidden");
    app.loses("0.25 to 60");

    // A meter that is looked at is marked like everything else.
    app.loses("changed");
    app.tap("#node-3");
    link.send(&property_changed(&[3], "meterLevel", V::Double(0.5)));
    app.shows("changed");
}

#[test]
fn a_property_that_keeps_changing_can_be_hidden() {
    let (app, device, _scratch) = setup();
    let mut link = app.connect(&device, &small_tree());
    app.tap("#page-device");
    link.send(&property_changed(&[0], "uptime", V::Int(1)));
    app.shows("5000000000 to 1");
    app.tap("#hide-1");
    app.loses("5000000000 to 1");
    link.send(&property_changed(&[0], "uptime", V::Int(2)));
    link.send(&property_changed(&[2], "inputMicrophoneGain", V::Int(35)));
    app.shows("34 to 35");
    app.hides("uptime");
    app.tap("#hidden");
    app.shows("uptime");
    app.ctl(&["tap", "--nth", "1", "Unhide"]);
    app.tap("#hidden");
    app.shows("uptime");
}

#[test]
fn counts_messages_it_cannot_follow() {
    let (app, device, _scratch) = setup();
    let mut link = app.connect(&device, &small_tree());
    app.tap("#page-device");
    link.send(&[99, 0]);
    app.shows_part("Unreadable messages: 1.");
    link.send(&property_changed(&[77], "x", V::Int(1)));
    app.shows_part("Unreadable messages: 2.");
    link.send(&child_removed(&[], 77));
    app.shows_part("Unreadable messages: 3.");
    // A move that does not fit leaves the selection where it is.
    app.tap("#node-2");
    link.send(&child_moved(&[], 2, 77));
    app.shows_part("Unreadable messages: 4.");
    app.shows("inputMicrophoneGain");
    // Later messages still arrive.
    link.send(&property_changed(&[2], "inputMicrophoneGain", V::Int(1)));
    app.shows("34 to 1");
}

#[test]
fn a_message_that_stops_midway_does_not_swallow_the_next() {
    let (app, device, _scratch) = setup();
    let mut link = app.connect(&device, &small_tree());
    app.tap("#page-device");
    let mut cut = reports(&full_sync(&small_tree()));
    cut.pop();
    assert!(!cut.is_empty());
    link.send_reports(&cut);
    app.shows_part("Unreadable messages: 1.");
    link.send(&property_changed(&[2], "inputMicrophoneGain", V::Int(1)));
    app.shows("34 to 1");
}

#[test]
fn unplugging_marks_the_values_as_old_and_connecting_again_works() {
    let (app, device, _scratch) = setup();
    drop(app.connect(&device, &small_tree()));
    app.shows("The Streamer X was unplugged.");
    app.shows_part("not live");

    let _link = app.connect(&device, &small_tree());
    app.loses("The Streamer X was unplugged.");
    app.tap("#page-device");
    app.shows("SYSTEM [0]");
}

#[test]
fn a_broken_dump_is_reported_and_the_device_still_read() {
    let (app, device, _scratch) = setup();
    app.tap("#connect");
    let mut link = device.accept();
    link.send(&[2, 0]);
    app.shows_part("The dump is incomplete");
    assert!(link.is_read());

    // Connecting again opens a new session and then ends the old one.
    let mut again = app.connect(&device, &small_tree());
    app.tap("#page-device");
    app.shows("SYSTEM [0]");
    assert!(!link.is_read());
    assert!(again.is_read());
}

#[test]
fn a_dump_that_comes_late_is_still_shown() {
    let (app, device, _scratch) = setup();
    app.tap("#connect");
    let mut link = device.accept();
    app.shows("The Streamer X did not answer.");
    link.answer(&small_tree());
    app.shows("Connected");
    app.tap("#page-device");
    app.shows("SYSTEM [0]");
}

#[test]
fn a_microphone_brings_its_own_faders_and_effects() {
    let (app, mut link, _scratch) = real_tree();
    app.reads("microphone-inputMicrophoneGain", "54 dB");
    app.shows("Effects of Microphone");
    app.hides("id=headset-inputMicrophoneGain");

    app.tap("#choose-headset");
    app.reads("headset-inputMicrophoneGain", "15 dB");
    app.shows("Effects of Headset");
    app.hides("id=microphone-inputMicrophoneGain");
    app.hides("id=microphone-hpfOn");
    // A source button shows the gain of its microphone whichever is chosen.
    link.send(&property_changed(&[191], "inputMicrophoneGain", V::Int(40)));
    app.shows("40 dB");

    app.ctl(&["key", "3"]);
    app.reads("wireless-inputMicrophoneGain", "0 dB");
    app.ctl(&["key", "1"]);
    app.reads("microphone-inputMicrophoneGain", "40 dB");
    assert_eq!(link.changes().last(), Some(&selection(0)));

    // The keys are letters elsewhere.
    app.tap("#page-device");
    app.tap("#search");
    app.ctl(&["type", "2"]);
    app.tap("#page-mixer");
    app.reads("microphone-inputMicrophoneGain", "40 dB");
}

/// The sound is a tone, far louder than all thresholds.
#[test]
fn the_live_displays_follow_the_sound() {
    let scratch = Scratch::new();
    let sound = scratch.path("sound.f32");
    std::fs::write(&sound, tone()).unwrap();
    let device = SimulatedDevice::new(&scratch);
    let app = App::start(
        &scratch,
        &[
            "--simulate",
            device.path().to_str().unwrap(),
            "--sound",
            sound.to_str().unwrap(),
        ],
    );
    app.enlarge();
    app.tap("#connect");
    let mut link = device.accept();
    link.send_reports(&streamer_x());
    app.shows("-6 dB");
    app.tap("#effect-compressor");
    // 0.5 is -6 dB at its peak, so -9 dB in power: 8.8 above the threshold with
    // its gain of 2, at 2:1.
    app.shows("Estimate: takes 9 dB away");
    app.tap("#effect-noise-gate");
    app.shows("Estimate: open");
    app.tap("#effect-de-esser");
    app.shows("Estimate: takes nothing away");

    // Without Advanced, gate and compressor are told together.
    let advanced = |on| property_changed(&[28], "channelAdvancedProcessing", V::Bool(on));
    link.send(&advanced(false));
    app.shows("Estimate: takes 9 dB away");
    link.send(&property_changed(
        &[28],
        "noiseGateThreshold",
        V::Double(1.0),
    ));
    app.shows("Estimate: turns the pause down");
    link.send(&advanced(true));

    // Nothing is said about a microphone that is not in the sound.
    link.send(&property_changed(
        &[179],
        "streammixmixLevel",
        V::Double(0.0),
    ));
    app.shows("Microphone is not in the stream mix now");

    app.tap("#live");
    app.shows("off");
    app.hides("id=doing");
    app.tap("#effect-noise-gate");
    app.shows("Turn on Live to see your voice");
    app.tap("#live");
    app.shows("-6 dB");
    drop(link);
    app.shows("The Streamer X was unplugged.");
    app.shows("off");
}

#[test]
fn the_keyboard_survives_that_a_focused_fader_goes_away() {
    let (app, mut link, _scratch) = real_tree();
    app.tap("#microphone-inputMicrophoneGain");
    app.ctl(&["key", "2"]);
    app.reads("headset-inputMicrophoneGain", "15 dB");
    app.ctl(&["key", "3"]);
    app.reads("wireless-inputMicrophoneGain", "0 dB");
    for _ in 0..7 {
        app.ctl(&["key", "tab"]);
    }
    app.ctl(&["key", "up"]);
    app.reads("wireless-inputMicrophoneGain", "1 dB");
    let gain = property_changed(&[193], "inputMicrophoneGain", V::Int(1));
    assert_eq!(link.changes().last(), Some(&gain));
}

#[test]
fn silence_is_never_an_open_gate() {
    let scratch = Scratch::new();
    let sound = scratch.path("sound.f32");
    std::fs::write(&sound, vec![0; 48_000]).unwrap();
    let device = SimulatedDevice::new(&scratch);
    let app = App::start(
        &scratch,
        &[
            "--simulate",
            device.path().to_str().unwrap(),
            "--sound",
            sound.to_str().unwrap(),
        ],
    );
    app.enlarge();
    app.tap("#connect");
    let mut link = device.accept();
    link.send_reports(&streamer_x());
    // As low as this, the mix level takes more off than the gate leaves.
    link.send(&property_changed(
        &[179],
        "streammixmixLevel",
        V::Double(0.1),
    ));
    app.reads("microphone-streammixmixLevel", "10 %");
    app.tap("#effect-noise-gate");
    app.shows("Estimate: closed");
    for name in ["compressorThreshold", "deesserThreshold"] {
        link.send(&property_changed(&[28], name, V::Double(0.05)));
    }
    for effect in ["compressor", "de-esser"] {
        app.tap(&format!("#effect-{effect}"));
        app.shows("Estimate: takes nothing away");
    }
}

#[test]
fn silence_is_told_from_no_sound() {
    let scratch = Scratch::new();
    let sound = scratch.path("sound.f32");
    std::fs::write(&sound, vec![0; 48_000]).unwrap();
    let device = SimulatedDevice::new(&scratch);
    let app = App::start(
        &scratch,
        &[
            "--simulate",
            device.path().to_str().unwrap(),
            "--sound",
            sound.to_str().unwrap(),
        ],
    );
    let _link = app.connect(&device, &small_tree());
    app.shows("silent");
}

#[test]
fn a_sound_that_cannot_be_read_is_reported() {
    let scratch = Scratch::new();
    let device = SimulatedDevice::new(&scratch);
    let app = App::start(
        &scratch,
        &[
            "--simulate",
            device.path().to_str().unwrap(),
            "--sound",
            scratch.path("missing").to_str().unwrap(),
        ],
    );
    let _link = app.connect(&device, &small_tree());
    app.shows_part("No live displays: the sound cannot be read");
}

#[test]
fn mix_levels_show_at_their_source() {
    let (app, device, _scratch) = setup();
    app.enlarge();
    let mut link = app.connect(&device, &mix_tree());
    for (id, stream, headphones) in [
        ("microphone", 10, 20),
        ("headset", 11, 21),
        ("wireless", 12, 22),
        ("pads", 13, 31),
        ("usb-1", 14, 27),
        ("hdmi", 15, 28),
        ("usb-2", 16, 29),
    ] {
        if stream < 13 {
            app.tap(&format!("#choose-{id}"));
        }
        app.reads(&format!("{id}-streammixmixLevel"), &format!("{stream} %"));
        app.reads(
            &format!("{id}-mixLevelWithAnchor"),
            &format!("{headphones} %"),
        );
    }

    // HDMI has the sixth stream level; the ten channels come before.
    link.send(&property_changed(
        &[15],
        "streammixmixLevel",
        V::Double(1.0),
    ));
    app.reads("hdmi-streammixmixLevel", "100 %");
}

#[test]
fn mix_levels_are_unavailable_when_the_layout_is_not_the_known_one() {
    let (app, device, _scratch) = setup();
    let mut link = app.connect(&device, &mix_tree());
    app.reads("usb-2-streammixmixLevel", "16 %");
    link.send(&child_moved(&[], 4, 5));
    for id in ["microphone", "pads", "usb-1", "hdmi", "usb-2"] {
        app.reads(&format!("{id}-streammixmixLevel"), "unavailable");
        app.reads(&format!("{id}-mixLevelWithAnchor"), "unavailable");
    }
}

/// The redacted dump of a real Streamer X.
#[test]
fn the_mixer_reads_the_state_tree_of_a_streamer_x() {
    let scratch = Scratch::new();
    let recording = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/streamer-x.reports");
    let app = App::simulated(&scratch, &recording);
    app.enlarge();
    app.tap("#connect");
    app.reads("microphone-inputMicrophoneGain", "54 dB");
    app.reads("microphone-streammixmixLevel", "71 %");
    app.reads("usb-1-streammixmixLevel", "0 %");
    // Its level is a text, and those are redacted.
    app.reads("microphone-mixLevelWithAnchor", "unavailable");
    app.reads("microphone-mixLink", "not linked");
    app.reads("pads-mixLink", "linked");
    app.reads("microphone-channelBypassProcessing", "Processing on");
    app.reads("microphone-channelAdvancedProcessing", "Advanced on");
    // The amounts the RØDECaster App showed for the same raw values.
    for (effect, values) in [
        (
            "high-pass-filter",
            &[("hpfFrequency", "70.0 Hz"), ("hpfSlope", "12 dB/Oct")][..],
        ),
        (
            "de-esser",
            &[
                ("deesserThreshold", "-19.8 dB"),
                ("deesserRatio", "3.0:1"),
                ("deesserAttack", "0.70 ms"),
                ("deesserRelease", "210 ms"),
                ("deesserGain", "0.0 dB"),
                ("deesserFrequency", "4.82 kHz"),
            ],
        ),
        (
            "noise-gate",
            &[
                ("noiseGateThreshold", "-45.0 dB"),
                ("noiseGateAttack", "30.0 ms"),
                ("noiseGateHold", "50.0 ms"),
                ("noiseGateRelease", "200 ms"),
                ("noiseGateRange", "-16.0 dB"),
                ("noiseGateHysteresis", "20 %"),
            ],
        ),
        (
            "compressor",
            &[
                ("compressorThreshold", "-19.8 dB"),
                ("compressorRatio", "2.0:1"),
                ("compressorAttack", "0.70 ms"),
                ("compressorRelease", "21.0 ms"),
                ("compressorGain", "2.0 dB"),
            ],
        ),
        (
            "equalizer",
            &[
                ("eqLowShelf", "100 Hz"),
                ("eqLowGain", "0.0 dB"),
                ("eqMidBell", "400 Hz"),
                ("eqMidGain", "0.0 dB"),
                ("eqHighBell", "10.0 kHz"),
                ("eqHighGain", "0.0 dB"),
            ],
        ),
        (
            "exciter",
            &[
                ("aphexBBTune", "90.0 Hz"),
                ("aphexBBDrive", "55 %"),
                ("aphexAETune", "3.50 kHz"),
                ("aphexAEMix", "55 %"),
            ],
        ),
        ("panning", &[("channelPan", "center")]),
    ] {
        app.tap(&format!("#effect-{effect}"));
        for (name, value) in values {
            app.reads(&format!("microphone-{name}"), value);
        }
    }
}

#[test]
fn mute_follows_the_mute_button() {
    let (app, device, _scratch) = setup();
    let mut tree = small_tree();
    tree.children.push(n(
        "EMERGENCYMUTE",
        vec![("emergencyMuteActive", V::Bool(false))],
        vec![],
    ));
    let mut link = app.connect(&device, &tree);
    app.hides("Muted");
    link.send(&property_changed(
        &[5],
        "emergencyMuteActive",
        V::Bool(true),
    ));
    app.shows("Muted");
}

#[test]
fn settings_show_that_they_are_missing() {
    let (app, device, _scratch) = setup();
    let mut link = app.connect(&device, &small_tree());
    app.reads("microphone-inputMicrophoneGain", "34 dB");
    app.reads("microphone-streammixmixLevel", "unavailable");
    app.reads(
        "microphone-channelBypassProcessing",
        "Processing unavailable",
    );
    app.hides("Processing is off");
    link.send(&property_changed(&[2], "inputMicrophoneGain", V::Int(12)));
    app.reads("microphone-inputMicrophoneGain", "12 dB");
}

#[test]
fn the_close_button_closes_the_window_at_once() {
    let (mut app, device, _scratch) = setup();
    let link = app.connect(&device, &small_tree());
    // The app may be gone before it answers.
    let _ = app.try_ctl(&["tap", "#window-close"]);
    assert!(app.host.wait().unwrap().success());
    assert_eq!(link.received_after_handshake(), b"");

    let (mut app, _device, _scratch) = setup();
    app.shows("Disconnected");
    let _ = app.try_ctl(&["tap", "#window-close"]);
    assert!(app.host.wait().unwrap().success());
}

#[test]
fn nothing_but_the_handshake_is_sent_whatever_is_pressed() {
    let (mut app, device, _scratch) = setup();
    let mut link = app.connect(&device, &small_tree());
    for id in [
        "#choose-headset",
        "#choose-microphone",
        "#microphone-channelDepth",
        "#microphone-inputMicrophoneGain",
        "#page-device",
    ] {
        app.tap(id);
    }
    link.send(&property_changed(&[2], "inputMicrophoneGain", V::Int(35)));
    app.shows("34 to 35");
    for id in [
        "#hide-1",
        "#toggle-4",
        "#node-4-0",
        "#node-1",
        "#hidden",
        "#search",
    ] {
        app.tap(id);
    }
    app.ctl(&["type", "gain"]);
    app.ctl(&["key", "enter"]);
    app.ctl(&["key", "tab"]);
    app.ctl(&["key", "enter"]);
    let reply = app.press_close().wait_with_output().unwrap();
    assert_eq!(String::from_utf8_lossy(&reply.stdout).trim(), "ok");
    let _ = app.host.wait();
    assert_eq!(link.received_after_handshake(), b"");
}

#[test]
fn a_value_is_explained_under_the_pointer_and_for_the_keyboard() {
    let (app, mut link, _scratch) = real_tree();
    app.tap("#effect-noise-gate");
    app.shows("Turns pauses down by 16 dB");
    app.ctl(&["hover", "#microphone-noiseGateHold"]);
    app.shows("Hold: how long the gate stays open after you stop");
    app.ctl(&["move", "10", "10"]);
    app.shows("Turns pauses down by 16 dB");
    app.tap("#microphone-noiseGateThreshold");
    app.shows("Threshold: the gate opens when you are louder");
    // The pointer is still there, but the keyboard is in use.
    app.ctl(&["key", "tab"]);
    app.shows("Hysteresis: keeps the gate open for quiet endings");
    app.ctl(&["move", "10", "10"]);
    link.send(&property_changed(&[28], "noiseGateRange", V::Double(0.0)));
    app.shows("Range is 0 dB: pauses stay as they are");
    link.send(&property_changed(&[28], "noiseGateOn", V::Bool(false)));
    app.shows("Noise gate is off: it changes nothing");

    app.tap("#effect-high-pass-filter");
    app.ctl(&["hover", "#microphone-hpfSlope-3"]);
    app.shows("Slope: how steeply the lows fall away");
}

#[test]
fn no_effect_needs_scrolling() {
    let (app, mut link, _scratch) = real_tree();
    let fits = |what: &str| {
        for (width, height) in [("984", "624"), ("1304", "824")] {
            app.ctl(&["resize", width, height]);
            app.ctl(&["wait-idle"]);
            let tree = app.tree();
            let line = tree.lines().find(|l| l.contains(" id=mixer ")).unwrap();
            let words: Vec<_> = line.split_whitespace().collect();
            let after = |word| &words[words.iter().position(|w| *w == word).unwrap() + 1..];
            let box_height: f32 = after("box")[3].parse().unwrap();
            let content = after("content")[0].split_once('x').unwrap().1;
            let content: f32 = content.parse().unwrap();
            assert!(content <= box_height, "{what} at {width}x{height}: {line}");
        }
    };
    for effect in [
        "high-pass-filter",
        "de-esser",
        "noise-gate",
        "compressor",
        "equalizer",
        "exciter",
        "panning",
    ] {
        app.tap(&format!("#effect-{effect}"));
        fits(effect);
    }
    let advanced = property_changed(&[28], "channelAdvancedProcessing", V::Bool(false));
    link.send(&advanced);
    app.shows("Fuller lows");
    fits("Advanced off");
}
