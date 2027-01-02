//! Newer versions of oxicaster, from a server of the test's own, and the access to the
//! device. Nothing here reaches GitHub.
#![cfg(feature = "remote")]

mod support;

use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::time::Duration;

use support::app::*;
use support::releases::{self, IMAGE, OLD, Releases, SUMS, file, files, image, started};
use support::*;

const NEW: &str = "oxicaster-99.0.0-x86_64.AppImage";

/// Long enough for what must not happen.
fn a_moment() {
    std::thread::sleep(Duration::from_secs(1));
}

/// The app as an AppImage with a newer version, and a device.
fn setup() -> (App, Releases, SimulatedDevice, Scratch) {
    let (scratch, releases) = (Scratch::new(), Releases::new());
    let device = SimulatedDevice::new(&scratch);
    let app = open(&releases, &device, &scratch);
    (app, releases, device, scratch)
}

fn open(releases: &Releases, device: &SimulatedDevice, scratch: &Scratch) -> App {
    let args = ["--simulate", device.path().to_str().unwrap()];
    releases::start(releases, scratch, &args)
}

fn is_old(scratch: &Scratch) -> bool {
    std::fs::read(image(scratch)).unwrap() == OLD.as_bytes() && files(scratch) == ["my.AppImage"]
}

#[test]
fn a_press_replaces_the_appimage() {
    let (app, releases, _device, scratch) = setup();
    app.shows("Update 99.0.0");
    assert!(is_old(&scratch));
    releases.hold(IMAGE);
    app.tap("#update");
    app.shows("Updating");
    assert_eq!(
        std::fs::read(image(&scratch)).unwrap(),
        OLD.as_bytes(),
        "it must stay until the new one is complete"
    );
    releases.go_on();
    app.shows("Restart");
    let image = image(&scratch);
    assert_eq!(std::fs::read(&image).unwrap(), file(NEW));
    let mode = std::fs::metadata(&image).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o710);
    assert_eq!(files(&scratch), ["my.AppImage"]);
}

#[test]
fn a_restart_connects_again_if_it_was_connected() {
    let (mut app, _releases, device, scratch) = setup();
    let _link = app.connect(&device, &small_tree());
    app.tap_when_shown("#update");
    app.shows("Restart");
    // The app may be gone before it answers.
    let _ = app.try_ctl(&["tap", "#update"]);
    assert!(app.host.wait().unwrap().success());
    let started = started(&scratch);
    assert_eq!(started[0], "connect=1");
    let path = device.path().to_str().unwrap();
    assert!(started.windows(2).any(|it| it == ["--simulate", path]));
    assert!(started.contains(&"--updates".to_owned()));
}

#[test]
fn a_restart_does_not_connect_otherwise() {
    let (mut app, _releases, device, scratch) = setup();
    app.tap_when_shown("#update");
    app.shows("Restart");
    let _ = app.try_ctl(&["tap", "#update"]);
    assert!(app.host.wait().unwrap().success());
    assert_eq!(started(&scratch)[0], "connect=");
    assert!(device.is_untouched());
}

#[test]
fn the_app_stays_when_the_new_version_does_not_start() {
    let (app, _releases, device, scratch) = setup();
    let _link = app.connect(&device, &small_tree());
    app.tap_when_shown("#update");
    app.shows("Restart");
    std::fs::remove_file(image(&scratch)).unwrap();
    app.tap("#update");
    app.shows_part("oxicaster could not be started again: ");
    a_moment();
    app.shows("Connected");
    std::fs::write(image(&scratch), file(NEW)).unwrap();
    std::fs::set_permissions(image(&scratch), PermissionsExt::from_mode(0o700)).unwrap();
    let _ = app.try_ctl(&["tap", "#update"]);
    assert_eq!(started(&scratch)[0], "connect=1");
}

#[test]
fn a_changed_download_is_not_installed() {
    let (app, releases, _device, scratch) = setup();
    releases.serve(IMAGE, b"something else".to_vec());
    app.tap_when_shown("#update");
    app.shows(
        "oxicaster could not be updated: the download is not the signed file. The version you \
         have is unchanged.",
    );
    app.shows("Update 99.0.0");
    assert!(is_old(&scratch));

    releases.serve(IMAGE, file(NEW));
    app.tap("#update");
    app.shows("Restart");
    app.hides("could not be updated");
    assert_eq!(std::fs::read(image(&scratch)).unwrap(), file(NEW));
}

#[test]
fn what_is_not_signed_is_not_offered() {
    let (scratch, releases) = (Scratch::new(), Releases::new());
    let device = SimulatedDevice::new(&scratch);
    let sums = String::from_utf8(file("SHA256SUMS")).unwrap();
    releases.serve(SUMS, sums.replace("99.0.0", "98.0.0").into());
    let app = open(&releases, &device, &scratch);
    releases.wait_for("release-key.asc");
    a_moment();
    app.hides("id=update ");
    app.hides("id=notice");
}

#[test]
fn without_a_network_nothing_is_said() {
    let (scratch, mut releases) = (Scratch::new(), Releases::new());
    let device = SimulatedDevice::new(&scratch);
    releases.url = "http://127.0.0.1:1".into();
    let app = open(&releases, &device, &scratch);
    a_moment();
    app.hides("id=update ");
    app.hides("id=notice");
}

#[test]
fn an_appimage_in_a_locked_folder_is_left_to_the_user() {
    let (scratch, releases) = (Scratch::new(), Releases::new());
    let device = SimulatedDevice::new(&scratch);
    let folder = image(&scratch).parent().unwrap().to_owned();
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(image(&scratch), OLD).unwrap();
    std::fs::set_permissions(&folder, PermissionsExt::from_mode(0o500)).unwrap();
    let app = open(&releases, &device, &scratch);
    app.tap_when_shown("#update");
    a_moment();
    app.shows("Update 99.0.0");
    app.hides("id=notice");
    std::fs::set_permissions(&folder, PermissionsExt::from_mode(0o700)).unwrap();
    assert!(is_old(&scratch));
}

/// As from the tar.gz.
#[test]
fn an_installed_program_is_left_to_the_user() {
    let (scratch, releases) = (Scratch::new(), Releases::new());
    let program = scratch.path("oxicaster");
    // Not by this process: a program cannot start while somebody has it open for writing.
    let copied = Command::new("cp")
        .arg(env!("CARGO_BIN_EXE_oxicaster"))
        .arg(&program)
        .status();
    assert!(copied.unwrap().success());
    let device = SimulatedDevice::new(&scratch);
    let simulated = device.path().to_str().unwrap();
    let args = ["--simulate", simulated, "--updates", &releases.url];
    let app = App::start_program(&program, &scratch, &args, &[]);
    app.tap_when_shown("#update");
    a_moment();
    app.shows("Update 99.0.0");
    app.hides("id=notice");
    let size = |path: &std::path::Path| std::fs::metadata(path).unwrap().len();
    assert_eq!(
        size(&program),
        size(env!("CARGO_BIN_EXE_oxicaster").as_ref())
    );
}

#[test]
fn a_build_of_cargo_looks_for_nothing() {
    let (scratch, releases) = (Scratch::new(), Releases::new());
    let device = SimulatedDevice::new(&scratch);
    let simulated = device.path().to_str().unwrap();
    let app = App::start(
        &scratch,
        &["--simulate", simulated, "--updates", &releases.url],
    );
    a_moment();
    assert_eq!(releases.requests(), 0);
    app.tap("#about-open");
    app.ctl(&["wait-for", "#about"]);
    app.hides("id=update-checks ");
}

#[test]
fn who_turns_it_off_is_left_alone() {
    let (app, releases, device, scratch) = setup();
    app.shows("Update 99.0.0");
    app.tap("#about-open");
    app.shows("Version 99.0.0 is available.");
    app.reads("update-checks", "On");
    app.tap("#update-checks");
    app.reads("update-checks", "Off");
    app.hides("Version 99.0.0");
    app.hides("id=update ");
    drop(app);

    let before = releases.requests();
    let app = open(&releases, &device, &scratch);
    a_moment();
    assert_eq!(releases.requests(), before);
    app.hides("id=update ");
    app.tap("#about-open");
    app.ctl(&["wait-for", "#update-checks"]);
    app.reads("update-checks", "Off");
    app.tap("#update-checks");
    app.shows("Version 99.0.0 is available.");
}

#[test]
fn a_choice_that_cannot_be_read_counts_as_off() {
    let (scratch, releases) = (Scratch::new(), Releases::new());
    let dir = scratch.path("state/oxicaster/simulated");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("updates.json"), "{").unwrap();
    let device = SimulatedDevice::new(&scratch);
    let app = open(&releases, &device, &scratch);
    a_moment();
    assert_eq!(releases.requests(), 0);
    app.tap("#about-open");
    app.ctl(&["wait-for", "#update-checks"]);
    app.reads("update-checks", "Off");
}

#[test]
fn a_restarted_app_connects_by_itself() {
    let (scratch, releases) = (Scratch::new(), Releases::new());
    let device = SimulatedDevice::new(&scratch);
    let args = ["--simulate", device.path().to_str().unwrap()];
    let app = releases::start_in(&releases, &scratch, &args, &[("OXICASTER_CONNECT", "1")]);
    let mut link = device.accept();
    link.answer(&small_tree());
    app.shows("Connected");
}
