//! `oxicaster dump` against a simulated Streamer X.

mod support;

use std::path::Path;
use std::process::{Child, Output, Stdio};

use serde_json::{Value, json};
use support::*;

fn start(simulate: &Path, extra: &[&str]) -> Child {
    oxicaster()
        .arg("dump")
        .arg("--simulate")
        .arg(simulate)
        .args(extra)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

/// Runs a dump against a device that does `act` after the handshake. Returns the
/// output and what the device received beyond the handshake.
fn dump(act: impl FnOnce(&mut Link)) -> (Output, Vec<u8>) {
    let scratch = Scratch::new();
    let device = SimulatedDevice::new(&scratch);
    let child = start(device.path(), &[]);
    let mut link = device.accept();
    act(&mut link);
    let output = child.wait_with_output().unwrap();
    (output, link.received_after_handshake())
}

fn failure(output: &Output) -> String {
    assert!(!output.status.success());
    assert!(output.stdout.is_empty(), "a failed dump prints no JSON");
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[test]
fn prints_the_state_tree_and_sends_only_the_handshake() {
    let (output, received) = dump(|link| link.answer(&small_tree()));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.contains("unplug"), "says how to end a freeze");
    assert_eq!(received, b"");
    let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        printed,
        json!({
            "device": "RØDE Streamer X",
            "state": {
                "name": "ROOT", "properties": {}, "children": [
                    {"name": "SYSTEM", "properties": {
                        "systemName": {"type": "string", "value": "Studio"},
                        "uptime": {"type": "int64", "value": 5_000_000_000i64},
                        "list": {"type": "array", "value": [
                            {"type": "int", "value": 1}, {"type": "bool", "value": true}]},
                        "blob": {"type": "binary", "value": "dead"},
                        "nothing": {"type": "void", "value": null},
                    }, "children": []},
                    {"name": "CHANNEL", "properties": {
                        "channelInputSource": {"type": "int", "value": 0},
                        "noiseGateOn": {"type": "bool", "value": true},
                        "compressorOn": {"type": "bool", "value": false},
                    }, "children": []},
                    {"name": "INPUTSOURCE", "properties": {
                        "inputId": {"type": "int", "value": 0},
                        "inputMicrophoneGain": {"type": "int", "value": 34},
                    }, "children": []},
                    {"name": "METER", "properties": {
                        "meterLevel": {"type": "double", "value": 0.25},
                    }, "children": []},
                    {"name": "SOUNDPADS", "properties": {}, "children": [
                        {"name": "PAD", "properties": {"padIdx": {"type": "int", "value": 0}}, "children": []},
                        {"name": "PAD", "properties": {"padIdx": {"type": "int", "value": -1}}, "children": []},
                    ]},
                ]
            }
        })
    );
}

#[test]
fn a_recording_replays_to_the_same_dump() {
    let scratch = Scratch::new();
    let device = SimulatedDevice::new(&scratch);
    let recording = scratch.path("recording");
    let child = start(device.path(), &["--raw", recording.to_str().unwrap()]);
    device.accept().answer(&small_tree());
    let live = child.wait_with_output().unwrap();
    assert!(live.status.success());

    for _ in 0..2 {
        let replayed = start(&recording, &[]).wait_with_output().unwrap();
        assert!(replayed.status.success());
        assert_eq!(replayed.stdout, live.stdout);
    }
}

/// The recording for trying the app without a device; see AGENTS.md.
#[test]
fn the_recording_in_the_repository_holds_the_small_tree() {
    let recording = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/small.reports");
    let replayed = start(&recording, &[]).wait_with_output().unwrap();
    let (live, _) = dump(|link| link.answer(&small_tree()));
    assert!(replayed.status.success());
    assert_eq!(replayed.stdout, live.stdout);
}

#[test]
fn an_existing_recording_is_not_overwritten() {
    let scratch = Scratch::new();
    let device = SimulatedDevice::new(&scratch);
    let recording = scratch.path("recording");
    std::fs::write(&recording, "keep").unwrap();
    let output = start(device.path(), &["--raw", recording.to_str().unwrap()])
        .wait_with_output()
        .unwrap();
    assert!(failure(&output).contains("exists"));
    assert_eq!(std::fs::read(&recording).unwrap(), b"keep");
    assert!(device.is_untouched());
}

#[test]
fn a_large_dump_arrives_whole() {
    let pads = (0..4000)
        .map(|i| n("PAD", vec![("padIdx", V::Int(i))], vec![]))
        .collect();
    let (output, _) = dump(|link| link.answer(&n("ROOT", vec![], pads)));
    let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
    let pads = printed["state"]["children"].as_array().unwrap();
    assert_eq!(pads.len(), 4000);
    assert_eq!(pads[3999]["properties"]["padIdx"]["value"], 3999);
}

#[test]
fn a_dump_without_its_beginning_is_an_error() {
    let mut message = reports(&full_sync(&large_tree()));
    message.remove(0);
    let (output, _) = dump(|link| link.send_reports(&message));
    assert!(failure(&output).contains("incomplete"));
}

#[test]
fn a_dump_without_its_end_is_an_error() {
    let mut message = reports(&full_sync(&large_tree()));
    message.pop();
    let (output, _) = dump(|link| link.send_reports(&message));
    assert!(failure(&output).contains("incomplete"));
}

#[test]
fn a_dump_with_a_gap_is_an_error() {
    let mut message = reports(&full_sync(&large_tree()));
    message.remove(1);
    // Later traffic fills up the missing bytes.
    message.extend(reports(&property_changed(&[2], "x", V::Int(1))));
    let (output, _) = dump(|link| link.send_reports(&message));
    assert!(failure(&output).contains("incomplete"));
}

#[test]
fn malformed_state_trees_are_errors() {
    let whole = full_sync(&small_tree());
    let mut endless = vec![2];
    for _ in 0..100_000 {
        endless.extend_from_slice(b"A\0\0\x01\x01");
    }
    let cases: [(&str, Vec<u8>); 5] = [
        ("cut inside a node", whole[..whole.len() / 2].to_vec()),
        ("bytes left over", [whole.clone(), vec![1, 2, 3]].concat()),
        (
            "two billion properties",
            b"\x02A\0\x04\xff\xff\xff\x7f".to_vec(),
        ),
        ("nested without end", endless),
        (
            "a value longer than the message",
            b"\x02A\0\x01\x01p\0\x02\xff\xff\x05".to_vec(),
        ),
    ];
    for (case, message) in cases {
        let (output, _) = dump(|link| link.send(&message));
        assert!(failure(&output).contains("incomplete"), "{case}");
        assert_eq!(output.status.code(), Some(1), "{case}: no panic");
    }
}

#[test]
fn an_oversized_message_is_refused() {
    let mut report = vec![4, 0xff, 0xff, 0xff, 0x7f];
    report.resize(256, 0);
    let (output, _) = dump(|link| link.send_reports(&[report]));
    assert!(failure(&output).contains("incomplete"));
}

#[test]
fn a_silent_device_is_an_error() {
    let (output, received) = dump(|_| {});
    assert!(failure(&output).contains("did not answer"));
    assert_eq!(received, b"");
}

#[test]
fn unplugging_during_a_dump_is_an_error() {
    let scratch = Scratch::new();
    let device = SimulatedDevice::new(&scratch);
    let child = start(device.path(), &[]);
    let mut link = device.accept();
    link.send_reports(&reports(&full_sync(&large_tree()))[..2]);
    drop(link);
    let output = child.wait_with_output().unwrap();
    assert!(failure(&output).contains("unplugged"));
}

#[test]
fn unknown_arguments_are_refused() {
    for args in [&["dmp"][..], &["dump", "--frobnicate"], &["dump", "--raw"]] {
        let output = oxicaster().args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("usage"));
    }
}

fn large_tree() -> N {
    let pads = (0..100)
        .map(|i| n("PAD", vec![("padIdx", V::Int(i))], vec![]))
        .collect();
    n("ROOT", vec![], pads)
}
