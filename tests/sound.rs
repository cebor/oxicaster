//! The headless app with a PipeWire of its own. Needs PipeWire and WirePlumber;
//! the one of the user is never touched.
#![cfg(feature = "remote")]

mod support;

use support::app::*;
use support::pipewire::PipeWire;
use support::*;

fn listening(scratch: &Scratch, device: &SimulatedDevice, pipewire: &PipeWire) -> App {
    App::start(
        scratch,
        &[
            "--simulate",
            device.path().to_str().unwrap(),
            "--pipewire",
            pipewire.socket().to_str().unwrap(),
        ],
    )
}

#[test]
fn the_live_displays_find_the_streamer_x_in_pipewire() {
    let scratch = Scratch::new();
    let pipewire = PipeWire::start(&scratch);
    let _speakers = pipewire.plug("speakers", "0x1234", "0x5678");
    let _streamer = pipewire.plug("streamer", "0x19f7", "0x0038");
    let device = SimulatedDevice::new(&scratch);
    let app = listening(&scratch, &device, &pipewire);
    let _link = app.connect(&device, &small_tree());
    app.shows("silent");
    let elsewhere = pipewire.play_tone("speakers-playback");
    std::thread::sleep(std::time::Duration::from_secs(1));
    app.shows("silent");
    drop(elsewhere);
    let _tone = pipewire.play_tone("streamer-playback");
    app.shows("-6 dB");
}

/// Also when the user has one: this is another PipeWire.
#[test]
fn a_missing_streamer_x_is_not_replaced() {
    let scratch = Scratch::new();
    let pipewire = PipeWire::start(&scratch);
    // Its video capture has other ids.
    let _video = pipewire.plug("video", "0x19f7", "0x0051");
    let device = SimulatedDevice::new(&scratch);
    let app = listening(&scratch, &device, &pipewire);
    let _link = app.connect(&device, &small_tree());
    app.shows_part("No live displays: PipeWire has no microphone of the Streamer X");
}

#[test]
fn another_pipewire_is_only_for_a_simulated_device() {
    let output = oxicaster()
        .args(["--pipewire", "/nonexistent"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--pipewire needs --simulate"));
}
