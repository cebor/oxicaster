//! The headless app against a simulated Streamer X, seen through its
//! accessibility tree. Needs the feature `remote` and a wgpu adapter.
#![cfg(feature = "remote")]

mod support;

use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};

use support::*;

struct App {
    host: Child,
    control: PathBuf,
}

impl App {
    fn start(scratch: &Scratch, args: &[&str]) -> Self {
        let control = scratch.path("control");
        let host = oxicaster()
            .args(["--headless", "--control"])
            .arg(&control)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Self { host, control }
    }

    fn simulated(scratch: &Scratch, device: &Path) -> Self {
        Self::start(scratch, &["--simulate", device.to_str().unwrap()])
    }

    fn try_ctl(&self, command: &[&str]) -> Result<String, String> {
        let output = oxicaster()
            .arg("ctl")
            .arg(&self.control)
            .args(command)
            .output()
            .unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        if output.status.success() {
            Ok(text)
        } else {
            Err(text + &String::from_utf8_lossy(&output.stderr))
        }
    }

    fn ctl(&self, command: &[&str]) -> String {
        self.try_ctl(command)
            .unwrap_or_else(|e| panic!("{command:?}: {e}\n{}", self.tree()))
    }

    fn tree(&self) -> String {
        self.try_ctl(&["tree"]).unwrap_or_else(|e| e)
    }

    /// Waits until the app shows exactly this text.
    fn shows(&self, text: &str) {
        self.ctl(&["wait-for", "--timeout", "15000", &format!("={text}")]);
    }

    fn shows_part(&self, text: &str) {
        self.ctl(&["wait-for", "--timeout", "15000", &format!("~{text}")]);
    }

    fn loses(&self, text: &str) {
        self.ctl(&["wait-gone", "--timeout", "15000", &format!("={text}")]);
    }

    /// Makes room for everything: what is scrolled out of sight is not in the
    /// accessibility tree.
    fn enlarge(&self) {
        self.ctl(&["resize", "1600", "3000"]);
    }

    fn hides(&self, text: &str) {
        let tree = self.tree();
        assert!(!tree.contains(text), "{text} is shown:\n{tree}");
    }

    fn tap(&self, id: &str) {
        self.ctl(&["tap", id]);
    }

    fn tap_when_shown(&self, id: &str) {
        self.ctl(&["wait-for", id]);
        self.tap(id);
    }

    /// Presses the close button of the window. `quit` ends the app by force when
    /// it does not close within 5 seconds.
    fn press_close(&self) -> Child {
        oxicaster()
            .arg("ctl")
            .arg(&self.control)
            .arg("quit")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    }

    fn connect(&self, device: &SimulatedDevice, tree: &N) -> Link {
        self.tap("#connect");
        let mut link = device.accept();
        link.answer(tree);
        self.shows("Connected");
        link
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

fn setup() -> (App, SimulatedDevice, Scratch) {
    let scratch = Scratch::new();
    let device = SimulatedDevice::new(&scratch);
    let app = App::simulated(&scratch, device.path());
    (app, device, scratch)
}

#[test]
fn starts_without_touching_the_device() {
    let (app, device, _scratch) = setup();
    app.shows("Disconnected");
    app.shows_part("may stop reacting");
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

#[test]
fn shows_the_device_and_browses_its_state_tree() {
    let (app, device, _scratch) = setup();
    let _link = app.connect(&device, &small_tree());
    app.shows("RØDE Streamer X");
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
    app.ctl(&["key", "tab"]);
    app.ctl(&["type", "gain"]);
    app.shows("INPUTSOURCE inputId=0 [2]");
    app.loses("SYSTEM [0]");
}

#[test]
fn searches_nodes_and_properties_in_closed_branches() {
    let (app, device, _scratch) = setup();
    let _link = app.connect(&device, &small_tree());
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

    // The device is still open, so closing warns.
    let quit = app.press_close();
    app.shows("Keep open");
    app.tap("#stay");
    app.loses("Keep open");
    drop(quit);

    // Connecting again opens a new session and then ends the old one.
    let mut again = app.connect(&device, &small_tree());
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
    app.shows("SYSTEM [0]");
}

#[test]
fn only_confirmed_properties_show_a_value() {
    let (app, device, _scratch) = setup();
    let mut tree = small_tree();
    tree.children.push(n(
        "CHANNEL",
        vec![
            ("channelInputSource", V::Int(1)),
            ("deesserOn", V::Bool(true)),
        ],
        vec![],
    ));
    app.enlarge();
    let _link = app.connect(&device, &tree);
    app.shows("Gain 34 dB");
    app.shows("Noise gate on");
    app.shows("De-esser unavailable");
    app.shows("Not confirmed yet");
    app.hides("De-esser on");
}

#[test]
fn mix_levels_show_at_their_source() {
    let (app, device, _scratch) = setup();
    let mut link = app.connect(&device, &mix_tree());
    let tree = app.tree();
    let mut rest = tree.as_str();
    for text in [
        "Microphone",
        "Stream mix 10 %",
        "Headphone mix 20 %",
        "Headset",
        "Stream mix 11 %",
        "Headphone mix 21 %",
        "Wireless",
        "Stream mix 12 %",
        "Headphone mix 22 %",
        "Pads",
        "Stream mix 13 %",
        "Headphone mix 31 %",
        "USB 1",
        "Stream mix 14 %",
        "Headphone mix 27 %",
        "HDMI",
        "Stream mix 15 %",
        "Headphone mix 28 %",
        "USB 2",
        "Stream mix 16 %",
        "Headphone mix 29 %",
    ] {
        let at = rest
            .find(text)
            .unwrap_or_else(|| panic!("{text} is missing or out of order:\n{tree}"));
        rest = &rest[at + text.len()..];
    }

    // HDMI has the sixth stream level; the ten channels come before.
    link.send(&property_changed(
        &[15],
        "streammixmixLevel",
        V::Double(1.0),
    ));
    app.shows("Stream mix 100 %");
}

#[test]
fn mix_levels_are_unavailable_when_the_layout_is_not_the_known_one() {
    let (app, device, _scratch) = setup();
    let mut link = app.connect(&device, &mix_tree());
    app.shows("Stream mix 10 %");
    link.send(&child_moved(&[], 4, 5));
    app.shows("Stream mix unavailable");
    app.hides("Stream mix 1");
    app.hides("Headphone mix 2");
}

/// The redacted dump of a real Streamer X.
#[test]
fn the_overview_reads_the_state_tree_of_a_streamer_x() {
    let scratch = Scratch::new();
    let recording = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/streamer-x.reports");
    let app = App::simulated(&scratch, &recording);
    app.enlarge();
    app.tap("#connect");
    app.shows("Gain 54 dB");
    app.shows("Gain 15 dB");
    app.shows("Gain 0 dB");
    app.shows("Mute off");
    app.shows("Stream mix 71 %");
    app.shows("Stream mix 0 %");
    // Its level is a text, and those are redacted.
    app.shows("Headphone mix unavailable");
    app.shows("Mixes not linked");
    app.shows("Mixes linked");
    // What the RØDECaster App showed for the same raw values.
    for text in [
        "Processing on",
        "Advanced on",
        "Depth 60 %",
        "Frequency 70.0 Hz",
        "Slope 12 dB/Oct",
        "Threshold -19.8 dB",
        "Ratio 3.0:1",
        "Attack 0.70 ms",
        "Release 210.00 ms",
        "Frequency 4815.8 Hz",
        "Threshold -45.0 dB",
        "Attack 30.00 ms",
        "Hold 50.00 ms",
        "Release 200.00 ms",
        "Range -16.0 dB",
        "Hysteresis 20 %",
        "Ratio 2.0:1",
        "Release 21.00 ms",
        "Gain 2.0 dB",
        "Low 100.0 Hz",
        "Mid 400.0 Hz",
        "High 10000.0 Hz",
        "High gain 0.0 dB",
        "Big Bottom tune 90.0 Hz",
        "Aural Exciter tune 3500.0 Hz",
        "Aural Exciter harmonics 55 %",
        "Pan center",
    ] {
        app.shows(text);
    }
    assert!(
        !app.tree()
            .replace("Headphone mix unavailable", "")
            .contains("unavailable")
    );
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
    app.shows("Mute off");
    link.send(&property_changed(
        &[5],
        "emergencyMuteActive",
        V::Bool(true),
    ));
    app.shows("Mute on");
}

#[test]
fn confirmed_properties_show_their_value_or_that_they_are_missing() {
    let scratch = Scratch::new();
    let device = SimulatedDevice::new(&scratch);
    let path = device.path().to_str().unwrap();
    let app = App::start(&scratch, &["--simulate", path, "--assume-confirmed"]);
    app.enlarge();
    let mut link = app.connect(&device, &small_tree());
    app.shows("Gain 34 dB");
    app.shows("Noise gate on");
    app.shows("Compressor off");
    app.shows("Exciter unavailable");
    link.send(&property_changed(&[2], "inputMicrophoneGain", V::Int(12)));
    app.shows("Gain 12 dB");
}

#[test]
fn closing_a_session_shows_the_hint_first() {
    let (mut app, device, _scratch) = setup();
    let link = app.connect(&device, &small_tree());
    let quit = app.press_close();
    app.shows("Keep open");
    app.ctl(&["key", "esc"]);
    app.loses("Keep open");
    app.shows("Connected");
    // Not closed by itself: `quit` has to end the app by force.
    let reply = quit.wait_with_output().unwrap();
    assert_eq!(String::from_utf8_lossy(&reply.stdout).trim(), "ok forced");
    let _ = app.host.wait();
    assert_eq!(link.received_after_handshake(), b"");
}

#[test]
fn nothing_but_the_handshake_is_sent_whatever_is_pressed() {
    let (mut app, device, _scratch) = setup();
    let mut link = app.connect(&device, &small_tree());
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
    let quit = app.press_close();
    app.tap_when_shown("#stay");
    app.loses("Keep open");
    drop(quit);
    let quit = app.press_close();
    app.ctl(&["wait-for", "#close"]);
    // The app may be gone before it answers.
    let _ = app.try_ctl(&["tap", "#close"]);
    let reply = quit.wait_with_output().unwrap();
    assert_eq!(String::from_utf8_lossy(&reply.stdout).trim(), "ok");
    let _ = app.host.wait();
    assert_eq!(link.received_after_handshake(), b"");
}
