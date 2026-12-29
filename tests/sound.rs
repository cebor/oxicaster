//! The headless app with a PipeWire of its own. Needs PipeWire and WirePlumber;
//! the one of the user is never touched.
#![cfg(feature = "remote")]

mod support;

use support::app::*;
use support::pipewire::{NO_BUS, PipeWire};
use support::portal::{Bus, Desktop, Player, Wish};
use support::*;

fn listening(scratch: &Scratch, device: &SimulatedDevice, pipewire: &PipeWire) -> App {
    listening_in(&[], scratch, device, pipewire)
}

fn listening_in(
    desktop: &[(&str, &str)],
    scratch: &Scratch,
    device: &SimulatedDevice,
    pipewire: &PipeWire,
) -> App {
    App::start_in(
        scratch,
        &[
            "--simulate",
            device.path().to_str().unwrap(),
            "--pipewire",
            pipewire.socket().to_str().unwrap(),
        ],
        desktop,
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

/// Otherwise PipeWire computes the sound of all in other steps while oxicaster runs. When
/// they get smaller, some programs fall silent for good before PipeWire 1.2.7.
#[test]
fn the_steps_of_pipewire_stay_as_the_programs_want_them() {
    let studio = Studio::new();
    studio.app.shows("silent");
    studio.turn_on();
    studio.app.reads("game-sound", "Game: silent");
    let (asking, own) = studio.pipewire.nodes_asking_for_steps();
    assert!(own.iter().any(|name| name == "oxicaster"), "{own:?}");
    assert!(own.iter().any(|name| name == SYSTEM), "{own:?}");
    assert!(asking.is_empty(), "{asking:?}");
}

/// Some programs list every node of a known class to choose from, also the recording of
/// the live displays (cpal 0.18.2 does, and calls those without a description "unknown").
#[test]
fn everything_that_others_list_has_a_name() {
    let studio = Studio::new();
    studio.app.shows("silent");
    studio.turn_on();
    turn_monitor_on(&studio.app);
    let mut names = studio.pipewire.own_shown_names();
    names.sort();
    let known = ["Chat", "Game", "Music", "System", "oxicaster"];
    assert_eq!(names, known.map(|name| Some(name.to_owned())));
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

/// The name of System among the devices of PipeWire.
const SYSTEM: &str = "oxicaster.system";

/// A Streamer X and speakers, which are the output the user chose, and the app
/// that shows its Virtual sources.
struct Studio {
    // Ends first, as the app would without its device.
    app: App,
    link: Link,
    speakers: Option<support::pipewire::Card>,
    streamer: Option<support::pipewire::Card>,
    pipewire: PipeWire,
    device: SimulatedDevice,
    scratch: Scratch,
}

/// The same without the app.
struct Closed {
    speakers: Option<support::pipewire::Card>,
    streamer: Option<support::pipewire::Card>,
    pipewire: PipeWire,
    device: SimulatedDevice,
    scratch: Scratch,
}

impl Closed {
    fn open(self) -> Studio {
        self.open_in(&[])
    }

    fn open_in(self, desktop: &[(&str, &str)]) -> Studio {
        let (app, link) = Studio::open(desktop, &self.scratch, &self.device, &self.pipewire);
        Studio {
            app,
            link,
            speakers: self.speakers,
            streamer: self.streamer,
            pipewire: self.pipewire,
            device: self.device,
            scratch: self.scratch,
        }
    }

    /// Where the app and the service meet.
    fn meeting_place(&self) -> std::path::PathBuf {
        self.pipewire.socket().with_added_extension("oxicaster")
    }
}

impl Studio {
    /// Ends the app as a crash does.
    fn close(self) -> Closed {
        drop((self.app, self.link));
        Closed {
            speakers: self.speakers,
            streamer: self.streamer,
            pipewire: self.pipewire,
            device: self.device,
            scratch: self.scratch,
        }
    }

    fn unplug_all(&mut self) {
        self.speakers = None;
        self.streamer = None;
    }

    fn plug_all(&mut self) {
        self.speakers = Some(self.pipewire.plug("speakers", "0x1234", "0x5678"));
        self.streamer = Some(self.pipewire.plug("streamer", "0x19f7", "0x0038"));
    }

    fn new() -> Self {
        Self::new_on(NO_BUS)
    }

    /// The same with this session bus for the session manager.
    fn new_on(bus: &str) -> Self {
        let scratch = Scratch::new();
        let pipewire = PipeWire::start_on(&scratch, bus);
        let speakers = pipewire.plug("speakers", "0x1234", "0x5678");
        let streamer = pipewire.plug("streamer", "0x19f7", "0x0038");
        pipewire.choose_output("speakers-playback");
        let device = SimulatedDevice::new(&scratch);
        let (app, link) = Self::open(&[], &scratch, &device, &pipewire);
        Self {
            app,
            link,
            speakers: Some(speakers),
            streamer: Some(streamer),
            pipewire,
            device,
            scratch,
        }
    }

    fn open(
        desktop: &[(&str, &str)],
        scratch: &Scratch,
        device: &SimulatedDevice,
        pipewire: &PipeWire,
    ) -> (App, Link) {
        let app = listening_in(desktop, scratch, device, pipewire);
        app.enlarge();
        app.tap("#connect");
        let mut link = device.accept();
        link.send_reports(&streamer_x());
        app.tap_when_shown("#choose-usb-1");
        (app, link)
    }

    fn turn_on(&self) {
        self.app.tap("#virtual-sources");
        self.app.reads("virtual-sources", "On");
        // It is there before it is the default.
        self.app.reads("system-level", "100 %");
        assert!(self.pipewire.has(SYSTEM));
        wait_until(|| self.pipewire.chosen_output().as_deref() == Some(SYSTEM));
    }

    fn turn_off(&self) {
        self.app.tap("#virtual-sources");
        self.app.reads("virtual-sources", "Off");
        wait_until(|| self.services().is_empty());
    }

    /// The processes of the service for this PipeWire: what does the work, and what starts
    /// it again.
    fn services(&self) -> Vec<String> {
        let mut services = self.processes("mix");
        services.extend(self.workers());
        services
    }

    /// Starts another one, as a login does.
    fn start_service(&self) -> Service {
        Service(
            with_the_test(oxicaster().get_program())
                .envs(oxicaster().get_envs().filter_map(|(k, v)| Some((k, v?))))
                .arg("mix")
                .arg(self.pipewire.socket())
                .env("XDG_STATE_HOME", self.scratch.path("state"))
                .stdin(std::process::Stdio::null())
                .spawn()
                .unwrap(),
        )
    }

    /// What the desktop starts at each login.
    fn start_entry(&self) -> std::path::PathBuf {
        self.pipewire
            .socket()
            .with_added_extension("oxicaster")
            .join("autostart/io.github.cebor.oxicaster.mix.desktop")
    }

    /// Starts what a login does. A shell understands a command there as a desktop does.
    fn log_in(&self) -> Service {
        let entry = std::fs::read_to_string(self.start_entry()).unwrap();
        let mut lines = entry.lines();
        let command = lines.find_map(|line| line.strip_prefix("Exec=")).unwrap();
        Service(
            with_the_test("sh")
                .envs(oxicaster().get_envs().filter_map(|(k, v)| Some((k, v?))))
                .args(["-c", &format!("exec {command}")])
                .env("XDG_STATE_HOME", self.scratch.path("state"))
                .stdin(std::process::Stdio::null())
                .spawn()
                .unwrap(),
        )
    }

    /// What does the work.
    fn workers(&self) -> Vec<String> {
        self.processes("mix-work")
    }

    fn processes(&self, command: &str) -> Vec<String> {
        let command = format!(
            "(^|/)oxicaster {command} {}$",
            self.pipewire.socket().display()
        );
        let output = std::process::Command::new("pgrep")
            .args(["-f", &command])
            .output()
            .unwrap();
        let found = String::from_utf8(output.stdout).unwrap();
        found.lines().map(str::to_owned).collect()
    }

    /// Ends all of it, so that nothing starts it again.
    fn kill_service(&self) {
        for id in self.services() {
            kill(&id);
        }
        wait_until(|| self.services().is_empty());
    }

    /// Ends what does the work, as a crash does.
    fn crash(&self) {
        wait_until(|| self.workers().len() == 1);
        let worker = self.workers();
        kill(&worker[0]);
        wait_until(|| self.workers() != worker);
    }

    /// What the service remembers.
    fn settings(&self) -> std::path::PathBuf {
        let state = self.scratch.path("state");
        let mut found = Vec::new();
        find_file(&state, "virtual-sources.json", &mut found);
        found.pop().expect("nothing was saved")
    }
}

fn find_file(dir: &std::path::Path, name: &str, found: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            find_file(&path, name, found);
        } else if path.ends_with(name) {
            found.push(path);
        }
    }
}

struct Service(std::process::Child);

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[track_caller]
fn wait_until(is_so: impl Fn() -> bool) {
    let end = std::time::Instant::now() + WAIT;
    while !is_so() {
        assert!(std::time::Instant::now() < end, "it does not become so");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn a_moment() {
    std::thread::sleep(std::time::Duration::from_secs(1));
}

#[test]
fn programs_reach_the_streamer_x_through_system() {
    let studio = Studio::new();
    let app = &studio.app;
    let _program = studio.pipewire.play_tone_anywhere();
    a_moment();
    app.shows("silent");
    app.reads("virtual-sources", "Off");
    assert!(studio.services().is_empty());
    assert!(!studio.pipewire.has(SYSTEM));

    studio.turn_on();
    assert_eq!(studio.workers().len(), 1);
    // As loud as it was played.
    app.shows("-6 dB");
    // The device gets nothing for it.
    let Studio { app, link, .. } = studio;
    drop(app);
    assert!(link.received_after_handshake().is_empty());
}

#[test]
fn fader_and_mute_of_system_change_what_arrives() {
    let studio = Studio::new();
    let app = &studio.app;
    let _program = studio.pipewire.play_tone_anywhere();
    studio.turn_on();
    app.shows("-6 dB");
    // The volume controls of the desktops use this scale too: 90 % is -2.7 dB.
    for _ in 0..10 {
        press(app, "#system-level", "down");
    }
    app.reads("system-level", "90 %");
    app.shows("-9 dB");
    app.tap("#system-mute");
    app.reads("system-mute", "Muted");
    app.shows("silent");
    app.tap("#system-mute");
    app.shows("-9 dB");

    // Volume keys do this.
    studio.pipewire.set_volume(SYSTEM, 0.512);
    app.reads("system-level", "80 %");
    app.shows("-12 dB");
    // Desktops can go beyond the original loudness, oxicaster does not.
    studio.pipewire.set_volume(SYSTEM, 3.0);
    app.reads("system-level", "100 %");
    app.shows("-6 dB");
}

#[test]
fn the_fader_of_system_follows_the_hand() {
    let studio = Studio::new();
    let app = &studio.app;
    studio.turn_on();
    // A click changes nothing.
    app.tap("#system-level");
    app.reads("system-level", "100 %");
    drag(app, "#system-level", -60.0, "4", "100");
    wait_until(|| level_of(app) < 100);
    app.reads("game-level", "100 %");
    let [x, y, w, h] = place(app, "#system-level");
    let (x, y) = ((x + w / 2.0).to_string(), y + h / 2.0);
    let before = level_of(app);
    app.ctl(&["move", &x, &y.to_string()]);
    app.ctl(&["down"]);
    app.ctl(&["move", &x, &(y + 40.0).to_string()]);
    assert!(level_of(app) < before);
    app.ctl(&["key", "esc"]);
    app.ctl(&["up"]);
    app.reads("system-level", &format!("{before} %"));
}

fn level_of(app: &App) -> u32 {
    let tree = app.tree();
    let line = tree.lines().find(|l| l.contains("id=system-level-text "));
    let (_, words) = line.unwrap().split_once("text=\"").unwrap();
    words.split(' ').next().unwrap().parse().unwrap()
}

#[test]
fn each_virtual_source_has_its_own_fader_and_mute() {
    let studio = Studio::new();
    let app = &studio.app;
    studio.turn_on();
    // Only what can be used is shown to other programs.
    assert_eq!(
        studio.pipewire.shown_outputs(),
        ["Chat", "Game", "Music", "System", "speakers", "streamer"]
    );
    let _program = studio.pipewire.play_tone("oxicaster.game");
    app.shows("-6 dB");
    for _ in 0..10 {
        press(app, "#game-level", "down");
        press(app, "#chat-level", "down");
        press(app, "#chat-level", "down");
    }
    app.reads("game-level", "90 %");
    app.reads("chat-level", "80 %");
    app.reads("music-level", "100 %");
    app.reads("system-level", "100 %");
    app.shows("-9 dB");
    app.tap("#chat-mute");
    app.shows("Chat is muted here. A recording of it still has its sound.");
    app.reads("game-mute", "Not muted");
    a_moment();
    app.shows("-9 dB");
    app.tap("#game-mute");
    app.shows("Muted here: Game, Chat. Recordings of them still have their sound.");
    app.shows("silent");

    let is_as_before = || {
        app.reads("game-level", "90 %");
        app.reads("chat-level", "80 %");
        app.reads("system-level", "100 %");
        app.reads("game-mute", "Muted");
        app.reads("music-mute", "Not muted");
    };
    studio.turn_off();
    studio.turn_on();
    is_as_before();
    app.tap("#music-mute");
    app.reads("music-mute", "Muted");
    app.tap("#music-mute");
    app.reads("music-mute", "Not muted");
    a_moment();
    studio.kill_service();
    app.reads("virtual-sources", "Off");
    studio.turn_on();
    is_as_before();
}

#[test]
fn a_recording_has_one_virtual_source_whatever_its_fader_says() {
    let studio = Studio::new();
    let app = &studio.app;
    studio.turn_on();
    let _program = studio.pipewire.play_tone("oxicaster.music");
    app.shows("-6 dB");
    let music = studio.pipewire.record_output("oxicaster.music");
    let game = studio.pipewire.record_output("oxicaster.game");
    a_moment();
    for _ in 0..10 {
        press(app, "#music-level", "down");
    }
    app.shows("-9 dB");
    app.tap("#music-mute");
    app.shows("silent");
    a_moment();
    let peaks = music.peaks();
    assert!(peaks.len() > 20, "{peaks:?}");
    assert!(
        peaks[2..].iter().all(|peak| (0.49..0.51).contains(peak)),
        "{peaks:?}"
    );
    assert!(game.peaks().iter().all(|peak| *peak == 0.0));
}

#[test]
fn a_virtual_source_shows_how_loud_it_is_now() {
    let studio = Studio::new();
    let app = &studio.app;
    studio.turn_on();
    app.reads("game-sound", "Game: silent");
    let program = studio.pipewire.play_tone("oxicaster.game");
    app.reads("game-sound", "Game: -6 dB");
    app.reads("chat-sound", "Chat: silent");
    // After the fader and mute, unlike a recording of it.
    for _ in 0..10 {
        press(app, "#game-level", "down");
    }
    app.reads("game-sound", "Game: -9 dB");
    app.tap("#game-mute");
    app.reads("game-sound", "Game: silent");
    app.tap("#game-mute");
    app.reads("game-sound", "Game: -9 dB");
    drop(program);
    app.reads("game-sound", "Game: silent");
}

const TOO_LOUD: &str = "Too loud together: it distorts. Turn one down.";

/// The highest sample of the last moment of a recording.
fn highest(recording: &support::pipewire::Recording) -> f32 {
    let peaks = recording.peaks();
    peaks[peaks.len().saturating_sub(5)..]
        .iter()
        .copied()
        .fold(0.0, f32::max)
}

#[test]
fn the_app_warns_when_they_are_too_loud_together() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    studio.turn_on();
    let arrives = pipewire.record("streamer-capture");
    let _game = pipewire.play_loud_tone("oxicaster.game", 1000.0);
    app.reads("game-sound", "Game: -2 dB");
    a_moment();
    app.hides(TOO_LOUD);
    let _music = pipewire.play_loud_tone("oxicaster.music", 1100.0);
    app.shows(TOO_LOUD);
    // Nothing is held back.
    a_moment();
    assert!(highest(&arrives) > 1.5, "{:?}", arrives.peaks());
    // USB 1 tells it while the effects are shown.
    app.tap("#choose-headset");
    app.loses(TOO_LOUD);
    app.shows("USB 1 is too loud");
    app.tap("#choose-usb-1");
    app.shows(TOO_LOUD);
    app.loses("USB 1 is too loud");

    for _ in 0..40 {
        press(app, "#music-level", "down");
    }
    app.loses(TOO_LOUD);
    app.reads("game-sound", "Game: -2 dB");
    app.reads("music-level", "60 %");
    press(app, "#music-level", "up");
    for _ in 0..39 {
        app.ctl(&["key", "up"]);
    }
    app.shows(TOO_LOUD);
    // Turning the Streamer X itself down is enough too.
    pipewire.set_card_volume("streamer-playback", 0.5);
    app.loses(TOO_LOUD);
    pipewire.set_card_volume("streamer-playback", 1.0);
    app.shows(TOO_LOUD);
    pipewire.mute_card("streamer-playback");
    app.loses(TOO_LOUD);
    app.reads("music-sound", "Music: -2 dB");
}

#[test]
fn levels_are_measured_only_while_they_are_shown() {
    const LEVELS: &str = "oxicaster.levels";
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    studio.turn_on();
    let _program = pipewire.play_tone("oxicaster.game");
    app.reads("game-sound", "Game: -6 dB");
    let arrives = pipewire.record("streamer-capture");
    a_moment();
    assert!(pipewire.has(LEVELS));
    app.tap("#page-pads");
    wait_until(|| !pipewire.has(LEVELS));
    app.tap("#page-mixer");
    app.reads("game-sound", "Game: -6 dB");
    a_moment();

    // A missing level is no silence.
    pipewire.destroy(LEVELS);
    app.reads("game-sound", "Game: no level");
    app.reads("chat-sound", "Chat: no level");
    app.tap("#page-pads");
    app.tap("#page-mixer");
    app.reads("game-sound", "Game: -6 dB");
    app.reads("chat-sound", "Chat: silent");
    a_moment();
    // Nobody hears any of this.
    assert_eq!(longest_gap(&arrives), 0, "{:?}", arrives.peaks());
    // Also when the window goes without a word. The rest goes on.
    let services = studio.services();
    studio.app.kill();
    // PipeWire tells nothing at all while something changes.
    wait_until(|| pipewire.has(SYSTEM) && !pipewire.has(LEVELS));
    a_moment();
    assert_eq!(studio.services(), services);
    assert_eq!(longest_gap(&arrives), 0, "{:?}", arrives.peaks());
}

/// Whether a program is shown in this Virtual source.
fn is_in(app: &App, program: &str, source: &str) -> bool {
    let middle = |id: &str| {
        let reply = app.try_ctl(&["find", id]).ok()?;
        let numbers: Vec<f32> = reply
            .split_whitespace()
            .filter_map(|word| word.parse().ok())
            .collect();
        <[f32; 4]>::try_from(numbers).ok()
    };
    let (Some([x, y, w, h]), Some([left, top, width, height])) = (
        middle(&format!("#program-{program}")),
        middle(&format!("#{source}")),
    ) else {
        return false;
    };
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    (left..left + width).contains(&x) && (top..top + height).contains(&y)
}

fn drag_program(app: &App, program: &str, source: &str) {
    let middle = |id: String| {
        let [x, y, w, h] = place(app, &id);
        ((x + w / 2.0).to_string(), (y + h / 2.0).to_string())
    };
    let (x, y) = middle(format!("#program-{program}"));
    let (to_x, to_y) = middle(format!("#{source}"));
    app.ctl(&["drag", &x, &y, &to_x, &to_y, "6", "100"]);
}

#[test]
fn a_program_plays_where_the_user_drags_it() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    studio.turn_on();
    app.shows("Programs appear here when they play sound.");
    let window = pipewire.play_tone_as("firefox", "Firefox", &[]);
    wait_until(|| is_in(app, "firefox", "system"));
    app.shows("Firefox, plays");
    app.shows("-6 dB");

    drag_program(app, "firefox", "chat");
    wait_until(|| is_in(app, "firefox", "chat"));
    app.tap("#chat-mute");
    app.shows("silent");
    // Another window is the same program.
    let another = pipewire.play_tone_as("firefox", "Firefox", &[]);
    a_moment();
    app.shows("silent");
    assert!(is_in(app, "firefox", "chat"));
    app.tap("#chat-mute");
    app.loses("silent");

    // It stays in sight, and can be moved meanwhile.
    drop((window, another));
    app.shows("Firefox, silent");
    drag_program(app, "firefox", "game");
    wait_until(|| is_in(app, "firefox", "game"));
    let _window = pipewire.play_tone_as("firefox", "Firefox", &[]);
    app.shows("Firefox, plays");
    app.shows("-6 dB");
    app.tap("#game-mute");
    app.shows("silent");
    app.tap("#game-mute");
    app.shows("-6 dB");
}

#[test]
fn the_keyboard_moves_a_program() {
    let studio = Studio::new();
    let app = &studio.app;
    let _program = studio.pipewire.play_tone_as("firefox", "Firefox", &[]);
    studio.turn_on();
    wait_until(|| is_in(app, "firefox", "system"));
    app.tap("#program-firefox");
    app.ctl(&["wait-for", "#menu"]);
    app.ctl(&["key", "esc"]);
    app.hides("id=menu ");
    // The program has the focus again.
    app.ctl(&["key", "enter"]);
    app.ctl(&["wait-for", "#menu"]);
    app.ctl(&["key", "up"]);
    app.ctl(&["key", "enter"]);
    app.hides("id=menu ");
    wait_until(|| is_in(app, "firefox", "music"));
    app.tap("#music-mute");
    app.shows("silent");
}

#[test]
fn a_place_outlives_the_service_and_the_program() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    studio.turn_on();
    let window = pipewire.play_tone_as("firefox", "Firefox", &[]);
    wait_until(|| is_in(app, "firefox", "system"));
    drag_program(app, "firefox", "game");
    wait_until(|| is_in(app, "firefox", "game"));
    // Every change is saved a moment later.
    a_moment();
    studio.kill_service();
    app.reads("virtual-sources", "Off");
    studio.turn_on();
    wait_until(|| is_in(app, "firefox", "game"));
    app.tap("#game-mute");
    app.shows("silent");
    drop(window);
    studio.turn_off();
    studio.turn_on();
    app.shows("Firefox, silent");
    assert!(is_in(app, "firefox", "game"));
    let _window = pipewire.play_tone_as("firefox", "Firefox", &[]);
    app.shows("Firefox, plays");
    a_moment();
    app.shows("silent");
    app.tap("#game-mute");
    app.shows("-6 dB");
}

/// The session manager takes programs of the same name for one, and would put
/// the second where the first one was.
#[test]
fn a_program_without_a_place_goes_to_system() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    studio.turn_on();
    let first = pipewire.play_tone_as("slack", "Chromium", &[]);
    wait_until(|| is_in(app, "slack", "system"));
    drag_program(app, "slack", "chat");
    wait_until(|| is_in(app, "slack", "chat"));
    a_moment();
    drop(first);
    app.shows("slack, silent");
    app.tap("#chat-mute");
    let _second = pipewire.play_tone_as("chromium", "Chromium", &[]);
    wait_until(|| is_in(app, "chromium", "system"));
    app.shows("-6 dB");
}

#[test]
fn programs_reach_system_while_others_connect() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    studio.turn_on();
    let first = pipewire.play_tone_as("slack", "Chromium", &[]);
    wait_until(|| is_in(app, "slack", "system"));
    drag_program(app, "slack", "chat");
    wait_until(|| is_in(app, "slack", "chat"));
    app.tap("#chat-mute");
    a_moment();
    drop(first);
    let _others = pipewire.disturb();
    for _ in 0..6 {
        app.shows("slack, silent");
        // The session manager takes it for the other one, and moves it to Chat.
        let second = pipewire.play_tone_as("chromium", "Chromium", &[]);
        app.shows("-6 dB");
        assert!(is_in(app, "chromium", "system"));
        drop(second);
        app.loses("-6 dB");
        let _first = pipewire.play_tone_as("slack", "Chromium", &[]);
        app.shows("slack, plays");
        a_moment();
    }
}

#[test]
fn a_program_on_another_sound_card_is_left_there() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    studio.turn_on();
    let speakers = ["--target", "speakers-playback"];
    let program = pipewire.play_tone_as("vlc", "VLC", &speakers);
    app.shows("VLC, plays");
    app.shows("On another sound card");
    a_moment();
    app.shows("silent");
    drag_program(app, "vlc", "music");
    wait_until(|| is_in(app, "vlc", "music"));
    app.shows("-6 dB");
    app.loses("On another sound card");
    // Also although it asks for the other one again.
    drop(program);
    app.shows("VLC, silent");
    let program = pipewire.play_tone_as("vlc", "VLC", &speakers);
    app.shows("-6 dB");
    a_moment();

    // The settings of the desktop count too.
    pipewire.move_program("vlc", "speakers-playback");
    app.shows("On another sound card");
    app.shows("silent");
    pipewire.move_program("vlc", "oxicaster.game");
    wait_until(|| is_in(app, "vlc", "game"));
    app.shows("-6 dB");
    // It counts once it stays.
    a_moment();
    drop(program);
    app.shows("VLC, silent");
    assert!(is_in(app, "vlc", "game"));
}

/// Types another name in place of this one, in the open editor.
fn type_over(app: &App, old: &str, new: &str) {
    for _ in old.chars() {
        app.ctl(&["key", "backspace"]);
    }
    if !new.is_empty() {
        app.ctl(&["type", new]);
    }
}

fn rename(app: &App, key: &str, old: &str, new: &str) {
    app.tap(&format!("#{key}-name"));
    app.ctl(&["wait-for", "#editor"]);
    type_over(app, old, new);
    app.ctl(&["key", "enter"]);
    app.ctl(&["wait-gone", "#editor"]);
}

fn add(app: &App, name: &str) {
    app.tap_when_shown("#add-source");
    app.ctl(&["wait-for", "#editor"]);
    app.ctl(&["type", name]);
    app.ctl(&["key", "enter"]);
    app.ctl(&["wait-gone", "#editor"]);
    app.shows(name);
}

/// How long the longest silence of a recording is, in tenths of a second,
/// without its start.
fn longest_gap(recording: &support::pipewire::Recording) -> usize {
    let peaks = recording.peaks();
    assert!(peaks.len() > 15, "{peaks:?}");
    let parts = peaks[2..].split(|peak| *peak > 0.1);
    parts.map(<[f32]>::len).max().unwrap()
}

#[test]
fn a_new_name_keeps_everything_else() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _program = pipewire.play_tone_as("firefox", "Firefox", &[]);
    studio.turn_on();
    wait_until(|| is_in(app, "firefox", "system"));
    drag_program(app, "firefox", "chat");
    wait_until(|| is_in(app, "firefox", "chat"));
    for _ in 0..10 {
        press(app, "#chat-level", "down");
    }
    app.shows("-9 dB");
    a_moment();
    let heard = pipewire.record("streamer-capture");
    let own = pipewire.record_output("oxicaster.chat");
    a_moment();
    // The digit does not choose a microphone.
    rename(app, "chat", "Chat", "Voice 2");
    app.reads("chat-name", "Voice 2");
    let outputs = ["Game", "Music", "System", "Voice 2", "speakers", "streamer"];
    wait_until(|| pipewire.shown_outputs() == outputs);
    a_moment();
    a_moment();
    app.reads("chat-level", "90 %");
    app.reads("chat-sound", "Voice 2: -9 dB");
    app.shows("-9 dB");
    assert!(is_in(app, "firefox", "chat"));
    // The session manager puts the recorder to the new device once the old one
    // is gone.
    for recording in [&heard, &own] {
        assert!(longest_gap(recording) < 5, "{:?}", recording.peaks());
        assert!(*recording.peaks().last().unwrap() > 0.1);
    }
    // The fader belongs to the new device.
    app.tap("#chat-mute");
    app.shows("silent");
    app.tap("#chat-mute");
    a_moment();
    studio.kill_service();
    app.reads("virtual-sources", "Off");
    studio.turn_on();
    app.reads("chat-name", "Voice 2");
    app.reads("chat-level", "90 %");
    wait_until(|| is_in(app, "firefox", "chat"));
}

#[test]
fn system_with_another_name_stays_the_default_output() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _program = pipewire.play_tone_as("firefox", "Firefox", &[]);
    studio.turn_on();
    app.shows("-6 dB");
    let heard = pipewire.record("streamer-capture");
    a_moment();
    app.tap("#system-name");
    app.ctl(&["wait-for", "#system-stays"]);
    app.hides("id=remove-source ");
    type_over(app, "System", "Rest");
    app.ctl(&["key", "enter"]);
    app.reads("system-name", "Rest");
    let outputs = ["Chat", "Game", "Music", "Rest", "speakers", "streamer"];
    wait_until(|| pipewire.shown_outputs() == outputs);
    a_moment();
    a_moment();
    assert_eq!(pipewire.chosen_output().as_deref(), Some(SYSTEM));
    assert!(is_in(app, "firefox", "system"));
    app.shows("-6 dB");
    assert!(longest_gap(&heard) < 5, "{:?}", heard.peaks());
}

#[test]
fn a_name_that_cannot_be_used_is_not_taken() {
    let studio = Studio::new();
    let app = &studio.app;
    studio.turn_on();
    app.tap("#game-name");
    app.ctl(&["wait-for", "#editor"]);
    type_over(app, "Game", "chat");
    app.shows("There is Chat already.");
    app.ctl(&["key", "enter"]);
    app.shows("There is Chat already.");
    type_over(app, "chat", "");
    app.shows("It needs a name.");
    // Leaving it is no way around that.
    app.tap("#virtual-title");
    app.ctl(&["wait-gone", "#editor"]);
    app.reads("game-name", "Game");
    // Escape takes back what was typed, and the name has the focus again.
    app.tap("#game-name");
    app.ctl(&["wait-for", "#editor"]);
    app.ctl(&["type", "s"]);
    app.ctl(&["key", "esc"]);
    app.ctl(&["wait-gone", "#editor"]);
    a_moment();
    app.reads("game-name", "Game");
    // Leaving it with the keyboard takes the name.
    app.ctl(&["key", "enter"]);
    app.ctl(&["wait-for", "#editor"]);
    app.ctl(&["type", "s"]);
    app.ctl(&["key", "shift+tab"]);
    app.ctl(&["wait-gone", "#editor"]);
    app.reads("game-name", "Games");
}

#[test]
fn there_are_six_virtual_sources_at_most() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    studio.turn_on();
    app.tap("#add-source");
    app.ctl(&["wait-for", "#editor"]);
    app.tap("#add-now");
    app.shows("It needs a name.");
    app.ctl(&["key", "esc"]);
    add(app, "Browser");
    add(app, "Alerts");
    app.shows("Six at most");
    app.hides("id=add-source ");
    wait_until(|| pipewire.shown_outputs().len() == 8);
    let program = pipewire.play_tone_as("firefox", "Firefox", &[]);
    wait_until(|| is_in(app, "firefox", "system"));
    drag_program(app, "firefox", "source-2");
    wait_until(|| is_in(app, "firefox", "source-2"));
    app.shows("-6 dB");
    app.reads("source-2-sound", "Alerts: -6 dB");
    app.reads("source-1-sound", "Browser: silent");
    app.tap("#source-2-mute");
    app.shows("silent");
    a_moment();

    // Without programs, it goes at once. The next one does not take its place.
    app.tap("#source-1-name");
    app.tap_when_shown("#remove-source");
    app.ctl(&["wait-gone", "#source-1"]);
    wait_until(|| !pipewire.has("oxicaster.source-1"));
    add(app, "Browser");
    app.ctl(&["wait-for", "#source-3"]);
    a_moment();
    studio.turn_off();
    studio.turn_on();
    app.ctl(&["wait-for", "#source-3"]);
    app.reads("source-2-mute", "Muted");
    wait_until(|| is_in(app, "firefox", "source-2"));
    drop(program);
}

#[test]
fn the_programs_of_a_removed_virtual_source_go_to_system() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _program = pipewire.play_tone_as("firefox", "Firefox", &[]);
    studio.turn_on();
    wait_until(|| is_in(app, "firefox", "system"));
    drag_program(app, "firefox", "chat");
    wait_until(|| is_in(app, "firefox", "chat"));
    app.tap("#chat-mute");
    app.shows("silent");
    a_moment();
    let question = "Remove Chat? Its programs play on through System: Firefox.";
    app.tap("#chat-name");
    app.tap_when_shown("#remove-source");
    app.shows(question);
    app.tap("#cancel");
    app.loses(question);
    assert!(is_in(app, "firefox", "chat"));

    app.tap("#chat-name");
    app.tap_when_shown("#remove-source");
    app.shows(question);
    app.tap("#confirm");
    app.ctl(&["wait-gone", "#chat"]);
    wait_until(|| is_in(app, "firefox", "system"));
    app.shows("-6 dB");
    wait_until(|| !pipewire.has("oxicaster.chat"));
    a_moment();
    app.shows("-6 dB");
    assert!(is_in(app, "firefox", "system"));
    app.loses("On another sound card");
}

/// Also one that chose it by itself, which nobody has assigned.
#[test]
fn a_program_that_chose_a_removed_virtual_source_goes_to_system() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    studio.turn_on();
    // System does not get it by itself then.
    pipewire.choose_output("speakers-playback");
    let _program = pipewire.play_tone_as("vlc", "VLC", &["--target", "oxicaster.chat"]);
    wait_until(|| is_in(app, "vlc", "chat"));
    app.shows("-6 dB");
    app.tap("#chat-name");
    app.tap_when_shown("#remove-source");
    app.shows("Remove Chat? Its programs play on through System: VLC.");
    app.tap("#confirm");
    app.ctl(&["wait-gone", "#chat"]);
    wait_until(|| is_in(app, "vlc", "system"));
    wait_until(|| !pipewire.has("oxicaster.chat"));
    a_moment();
    app.reads("system-sound", "System: -6 dB");
}

#[test]
fn the_sound_goes_on_without_the_window() {
    let studio = Studio::new();
    let _program = studio.pipewire.play_tone_anywhere();
    studio.turn_on();
    press(&studio.app, "#system-level", "down");
    studio.app.reads("system-level", "99 %");
    studio.app.shows("-6 dB");
    let recording = studio.pipewire.record("streamer-capture");
    a_moment();
    let mut studio = studio;
    studio.app.press_close().wait().unwrap();
    studio.app.host.wait().unwrap();
    let closed = studio.close();
    a_moment();
    let peaks = recording.peaks();
    let quietest = peaks[2..].iter().copied().fold(1.0, f32::min);
    assert!(peaks.len() > 15, "{peaks:?}");
    assert!(quietest > 0.4, "the sound was interrupted: {peaks:?}");

    let studio = closed.open();
    studio.app.reads("virtual-sources", "On");
    studio.app.reads("system-level", "99 %");
}

#[test]
fn turning_it_off_brings_everything_back() {
    let studio = Studio::new();
    let _program = studio.pipewire.play_tone_anywhere();
    studio.turn_on();
    studio.app.shows("-6 dB");
    studio.turn_off();
    studio.app.shows("silent");
    assert_eq!(
        studio.pipewire.chosen_output().as_deref(),
        Some("speakers-playback")
    );
    assert!(!studio.pipewire.has(SYSTEM));
    // The program plays on.
    let recording = studio.pipewire.record("speakers-capture");
    a_moment();
    let peaks = recording.peaks();
    assert!(peaks[2..].iter().all(|peak| *peak > 0.4), "{peaks:?}");
}

/// WirePlumber pauses media players when a device they play into goes away.
/// Older versions never do.
#[test]
fn media_players_play_on_when_a_virtual_source_goes() {
    let bus = Bus::new();
    let player = Player::new(&bus);
    let studio = Studio::new_on(&bus.address);
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _program = pipewire.play_tone_as("firefox", "Firefox", &[]);
    let _other = pipewire.play_tone_as("vlc", "VLC", &[]);
    studio.turn_on();
    wait_until(|| is_in(app, "firefox", "system"));
    drag_program(app, "firefox", "chat");
    wait_until(|| is_in(app, "firefox", "chat"));
    a_moment();

    rename(app, "chat", "Chat", "Voice");
    app.reads("chat-name", "Voice");
    a_moment();
    a_moment();
    assert!(!player.was_paused(), "by the new name");

    app.tap("#chat-name");
    app.tap_when_shown("#remove-source");
    app.tap_when_shown("#confirm");
    wait_until(|| !pipewire.has("oxicaster.chat"));
    a_moment();
    assert!(!player.was_paused(), "by removing it");

    drag_program(app, "firefox", "music");
    wait_until(|| is_in(app, "firefox", "music"));
    a_moment();
    studio.turn_off();
    a_moment();
    assert!(!player.was_paused(), "by turning them off");
}

#[test]
fn media_players_without_a_place_play_on_when_system_is_renamed() {
    let bus = Bus::new();
    let player = Player::new(&bus);
    let studio = Studio::new_on(&bus.address);
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _program = pipewire.play_tone_as("firefox", "Firefox", &[]);
    studio.turn_on();
    wait_until(|| is_in(app, "firefox", "system"));
    a_moment();
    rename(app, "system", "System", "Rest");
    app.reads("system-name", "Rest");
    a_moment();
    a_moment();
    assert!(!player.was_paused());
    app.shows("-6 dB");
}

/// Its own wish outlives every choice of others that is only taken back.
#[test]
fn media_players_that_chose_a_virtual_source_themselves_play_on() {
    let bus = Bus::new();
    let player = Player::new(&bus);
    let studio = Studio::new_on(&bus.address);
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    studio.turn_on();
    let _program = pipewire.play_tone_as("vlc", "VLC", &["--target", "oxicaster.chat"]);
    wait_until(|| is_in(app, "vlc", "chat"));
    a_moment();
    let heard = pipewire.record("speakers-capture");
    studio.turn_off();
    a_moment();
    assert!(!player.was_paused());
    assert!(is_heard(&heard, 0.5));
    // From now on it follows the default output, as after every device that went away.
    studio.turn_on();
    wait_until(|| is_in(app, "vlc", "system"));
    app.reads("system-sound", "System: -6 dB");
}

#[test]
fn another_output_is_noticed_while_others_connect() {
    let studio = Studio::new();
    studio.turn_on();
    let _others = studio.pipewire.disturb();
    let words = "System does not get the other programs: another default output is chosen.";
    for _ in 0..20 {
        studio.pipewire.send_output("streamer-playback");
        studio.app.shows(words);
        studio.pipewire.send_output(SYSTEM);
        studio.app.loses(words);
    }
}

#[test]
fn another_output_the_user_chooses_stays() {
    let studio = Studio::new();
    studio.turn_on();
    studio.pipewire.choose_output("streamer-playback");
    let words = "System does not get the other programs: another default output is chosen.";
    studio.app.shows(words);
    studio.turn_off();
    assert_eq!(
        studio.pipewire.chosen_output().as_deref(),
        Some("streamer-playback")
    );
    // The next time is a new choice.
    studio.turn_on();
    studio.app.loses(words);
}

#[test]
fn the_earlier_output_survives_a_crash_of_the_service() {
    let studio = Studio::new();
    studio.turn_on();
    studio.kill_service();
    studio.app.shows("Off: the service ended.");
    studio.app.reads("virtual-sources", "Off");
    assert!(!studio.pipewire.has(SYSTEM));
    studio.turn_on();
    studio.turn_off();
    assert_eq!(
        studio.pipewire.chosen_output().as_deref(),
        Some("speakers-playback")
    );
}

const GAVE_UP: &str = "Off: the service crashed again and again (signal 9).";

#[test]
fn after_a_crash_everything_is_as_before() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _voice = pipewire.play_tone_as("firefox", "Firefox", &[]);
    studio.turn_on();
    wait_until(|| is_in(app, "firefox", "system"));
    drag_program(app, "firefox", "game");
    wait_until(|| is_in(app, "firefox", "game"));
    press(app, "#game-level", "down");
    app.reads("game-level", "99 %");
    turn_monitor_on(app);
    app.tap("#choose-usb-1");
    a_moment();
    let before = studio.workers();
    studio.crash();
    wait_until(|| studio.workers().len() == 1);
    assert_ne!(studio.workers(), before);
    wait_until(|| pipewire.has("oxicaster.game"));
    assert_eq!(pipewire.chosen_output().as_deref(), Some(SYSTEM));
    // The app joins the new one by itself.
    press(app, "#game-level", "up");
    app.reads("game-level", "100 %");
    app.reads("virtual-sources", "On");
    app.reads("choose-monitor", "Monitor on");
    wait_until(|| is_in(app, "firefox", "game"));
    app.shows("-6 dB");
    app.tap("#game-mute");
    app.shows("silent");
}

#[test]
fn until_the_service_is_back_programs_play_elsewhere_and_changes_wait() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _window = pipewire.play_tone_as("firefox", "Firefox", &[]);
    studio.turn_on();
    wait_until(|| is_in(app, "firefox", "system"));
    drag_program(app, "firefox", "game");
    wait_until(|| is_in(app, "firefox", "game"));
    a_moment();
    // After the fourth crash it waits for 4 s, longer than ever.
    for _ in 0..4 {
        studio.crash();
    }
    app.shows("The service starts again. Until then, programs play through another sound card.");
    press(app, "#chat-level", "down");
    app.reads("chat-level", "99 %");
    app.tap("#music-mute");
    assert!(studio.workers().is_empty());
    assert!(!pipewire.has(SYSTEM) && !pipewire.has("oxicaster.game"));
    let cards = ["speakers-capture", "streamer-capture"].map(|card| pipewire.record(card));
    wait_until(|| cards.iter().any(|card| is_heard(card, 0.5)));
    wait_until(|| studio.workers().len() == 1);
    app.loses("The service starts again. Until then, programs play through another sound card.");
    app.reads("music-mute", "Muted");
    app.reads("chat-level", "99 %");
    assert!(is_in(app, "firefox", "game"));
}

#[test]
fn what_is_turned_off_stays_off_when_the_service_gives_up() {
    let mut studio = Studio::new();
    studio.turn_on();
    turn_monitor_on(&studio.app);
    a_moment();
    studio.pipewire.kill();
    studio.unplug_all();
    // This moves the button.
    studio.app.shows_part("No live displays");
    studio.app.tap("#choose-usb-1");
    studio
        .app
        .shows("The service starts again. Until then, programs play through another sound card.");
    studio.app.tap("#virtual-sources");
    studio.app.reads("virtual-sources", "Off");
    studio
        .app
        .shows("The Monitor is off: PipeWire does not answer.");
    studio.app.hides("Off: PipeWire does not answer.");
    wait_until(|| studio.services().is_empty());
    studio.pipewire.start_again();
    studio.plug_all();
    let studio = studio.close().open();
    studio.app.reads("choose-monitor", "Monitor on");
    studio.app.reads("virtual-sources", "Off");
    assert!(!studio.pipewire.has(SYSTEM));
    // It exists no more.
    wait_until(|| studio.pipewire.chosen_output().as_deref() != Some(SYSTEM));
}

#[test]
fn an_app_opened_while_pipewire_is_gone_waits_with_the_service() {
    let mut studio = Studio::new();
    studio.turn_on();
    a_moment();
    let mut closed = studio.close();
    closed.speakers = None;
    closed.streamer = None;
    closed.pipewire.kill();
    studio = closed.open();
    std::thread::sleep(std::time::Duration::from_secs(3));
    studio.pipewire.start_again();
    studio.plug_all();
    studio.app.reads("virtual-sources", "On");
    assert_eq!(studio.workers().len(), 1);
    wait_until(|| studio.pipewire.chosen_output().as_deref() == Some(SYSTEM));
    studio.turn_off();
}

#[test]
fn a_service_that_crashes_again_and_again_gives_up() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _program = pipewire.play_tone_anywhere();
    studio.turn_on();
    for _ in 0..5 {
        studio.crash();
    }
    app.shows(GAVE_UP);
    app.reads("virtual-sources", "Off");
    wait_until(|| studio.services().is_empty());
    assert_eq!(
        pipewire.chosen_output().as_deref(),
        Some("speakers-playback")
    );
    assert!(!pipewire.has(SYSTEM));
    let speakers = pipewire.record("speakers-capture");
    wait_until(|| is_heard(&speakers, 0.5));
    // Also where the Virtual sources are not shown.
    app.tap("#choose-usb-1");
    app.shows("Virtual sources are off: the service crashed again and again (signal 9).");
    app.tap("#choose-usb-1");
    app.tap("#virtual-sources-again");
    app.reads("virtual-sources", "On");
    app.loses(GAVE_UP);
    wait_until(|| pipewire.chosen_output().as_deref() == Some(SYSTEM));
    studio.turn_off();
    assert_eq!(
        pipewire.chosen_output().as_deref(),
        Some("speakers-playback")
    );
}

/// Only what starts it again is gone.
#[test]
fn the_sound_does_not_depend_on_the_guard() {
    let studio = Studio::new();
    studio.turn_on();
    let worker = studio.workers();
    for id in studio.processes("mix") {
        kill(&id);
    }
    a_moment();
    assert_eq!(studio.services(), worker);
    studio.app.reads("virtual-sources", "On");
    // Another one does not begin beside it.
    let _second = studio.start_service();
    a_moment();
    assert_eq!(studio.workers(), worker);
    studio.turn_off();
}

#[test]
fn a_login_brings_the_virtual_sources_back_without_the_window() {
    let studio = Studio::new();
    let _program = studio.pipewire.play_tone_anywhere();
    a_moment();
    assert!(!studio.start_entry().exists());
    studio.turn_on();
    wait_until(|| studio.start_entry().exists());
    studio.app.kill();
    studio.kill_service();

    let _service = studio.log_in();
    wait_until(|| studio.pipewire.has(SYSTEM));
    let heard = studio.pipewire.record("streamer-capture");
    wait_until(|| is_heard(&heard, 0.5));
}

#[test]
fn nothing_starts_at_login_once_both_are_off() {
    let studio = Studio::new();
    studio.turn_on();
    turn_monitor_on(&studio.app);
    wait_until(|| studio.start_entry().exists());
    studio.app.tap("#choose-usb-1");
    studio.app.tap("#virtual-sources");
    studio.app.reads("virtual-sources", "Off");
    a_moment();
    assert!(studio.start_entry().exists());
    studio.app.tap("#choose-monitor");
    studio.app.tap("#monitor");
    studio.app.reads("monitor", "Off");
    wait_until(|| !studio.start_entry().exists());
}

/// Such as an AppImage that was moved, or whose new version has another name.
#[test]
fn an_app_that_is_opened_repairs_the_start_at_login() {
    let studio = Studio::new();
    studio.turn_on();
    let entry = studio.start_entry();
    wait_until(|| entry.exists());
    let good = std::fs::read(&entry).unwrap();
    std::fs::write(&entry, "[Desktop Entry]\nExec=/gone/oxicaster mix\n").unwrap();
    let studio = studio.close().open();
    wait_until(|| std::fs::read(&entry).unwrap() == good);

    // One that was left behind goes, too.
    studio.turn_off();
    wait_until(|| !entry.exists());
    let closed = studio.close();
    std::fs::write(&entry, &good).unwrap();
    let _studio = closed.open();
    wait_until(|| !entry.exists());
}

#[test]
fn what_the_desktop_turned_off_stays_off() {
    let studio = Studio::new();
    studio.turn_on();
    let entry = studio.start_entry();
    wait_until(|| entry.exists());
    let off = std::fs::read_to_string(&entry).unwrap() + "Hidden=true\n";
    let closed = studio.close();
    std::fs::write(&entry, &off).unwrap();
    let studio = closed.open();
    studio.app.shows(
        "Not started at login: it is turned off in the settings of the desktop. \
         Opening oxicaster starts it.",
    );
    assert_eq!(std::fs::read_to_string(&entry).unwrap(), off);
    // Also when it is turned off and on here.
    studio.turn_off();
    studio.turn_on();
    studio
        .app
        .shows_part("Not started at login: it is turned off");
    assert_eq!(std::fs::read_to_string(&entry).unwrap(), off);
}

/// WirePlumber remembers volumes as well, but may have lost them, or never had any.
#[test]
fn the_levels_are_those_that_oxicaster_saved() {
    let closed = Studio::new().close();
    let dir = closed.scratch.path("state").join("oxicaster/simulated");
    std::fs::create_dir_all(&dir).unwrap();
    let saved = r#"{ "is_on": true, "sources": [
        { "key": "chat", "name": "Chat", "level": { "position": 0.7, "is_muted": false } },
        { "key": "system", "name": "System", "level": { "position": 0.4, "is_muted": true } }
    ] }"#;
    std::fs::write(dir.join("virtual-sources.json"), saved).unwrap();
    let studio = closed.open();
    studio.app.reads("virtual-sources", "On");
    a_moment();
    studio.app.reads("chat-level", "70 %");
    studio.app.reads("system-level", "40 %");
    studio.app.reads("system-mute", "Muted");
}

/// Such as on a computer with another sound server.
#[test]
fn what_never_started_does_not_start_at_login() {
    let studio = Studio::new();
    studio.pipewire.kill();
    // This moves the switch.
    studio.app.shows_part("No live displays");
    studio.app.tap("#virtual-sources");
    studio.app.shows("Off: PipeWire does not answer.");
    a_moment();
    assert!(!studio.start_entry().exists());
}

#[test]
fn without_a_start_at_login_opening_the_app_starts_it() {
    let studio = Studio::new();
    let autostart = studio.start_entry().parent().unwrap().to_owned();
    std::fs::write(&autostart, "in the way").unwrap();
    studio.turn_on();
    studio.app.shows_part("Not started at login: ");
    studio.app.shows_part("Opening oxicaster starts it.");
    turn_monitor_on(&studio.app);
    studio.app.shows_part("Not started at login: ");
    studio.app.kill();
    studio.kill_service();

    let studio = studio.close().open();
    studio.app.reads("virtual-sources", "On");
    studio.app.shows_part("Not started at login: ");
    assert!(studio.pipewire.has(SYSTEM));
    std::fs::remove_file(&autostart).unwrap();
    let studio = studio.close().open();
    wait_until(|| studio.start_entry().exists());
    studio.app.reads("virtual-sources", "On");
    studio.app.hides("Not started at login");
}

/// The app in a Flatpak, on the desktop with this address.
fn in_a_flatpak(studio: Studio, desktop: &str) -> Studio {
    let variables = [
        ("FLATPAK_ID", "io.github.cebor.oxicaster"),
        ("DBUS_SESSION_BUS_ADDRESS", desktop),
    ];
    studio.close().open_in(&variables)
}

#[test]
fn a_flatpak_asks_the_desktop_for_the_start_at_login() {
    let desktop = Desktop::new(true);
    let studio = in_a_flatpak(Studio::new(), &desktop.bus.address);
    a_moment();
    // Who does not use it is not asked.
    assert!(desktop.has_no_wish());
    studio.turn_on();
    let socket = studio.pipewire.socket().to_str().unwrap().to_owned();
    let command = vec!["oxicaster".to_owned(), "mix".into(), socket];
    let wish = |starts_at_login| Wish {
        starts_at_login,
        command: command.clone(),
    };
    assert_eq!(desktop.next_wish(), wish(true));
    turn_monitor_on(&studio.app);
    a_moment();
    // Once is enough, because it may show a question each time.
    assert!(desktop.has_no_wish());
    studio.app.hides("Not started at login");

    // The desktop may have changed its mind meanwhile.
    let studio = in_a_flatpak(studio, &desktop.bus.address);
    assert_eq!(desktop.next_wish(), wish(true));
    studio.app.reads("virtual-sources", "On");
    studio.app.tap("#virtual-sources");
    studio.app.reads("virtual-sources", "Off");
    studio.app.tap("#choose-monitor");
    studio.app.tap("#monitor");
    assert_eq!(desktop.next_wish(), wish(false));
    // The desktop does it, not the app.
    assert!(!studio.start_entry().exists());
}

#[test]
fn a_flatpak_says_when_the_desktop_refuses() {
    let desktop = Desktop::new(false);
    let studio = in_a_flatpak(Studio::new(), &desktop.bus.address);
    studio.turn_on();
    assert!(desktop.next_wish().starts_at_login);
    studio
        .app
        .shows("The system does not let oxicaster run in the background: this may end with the window, and does not start at login.");
    studio.app.kill();
    studio.kill_service();
    let studio = in_a_flatpak(studio, &desktop.bus.address);
    studio.app.reads("virtual-sources", "On");
    assert!(studio.pipewire.has(SYSTEM));
}

#[test]
fn a_flatpak_says_when_there_is_no_portal() {
    let bus = Bus::new();
    for desktop in [NO_BUS, &bus.address] {
        says_that_there_is_no_portal(desktop);
    }
}

fn says_that_there_is_no_portal(desktop: &str) {
    let studio = in_a_flatpak(Studio::new(), desktop);
    studio.turn_on();
    studio.app.shows(
        "Not started at login: the system has no portal for it. Opening oxicaster starts it.",
    );
}

#[test]
fn a_flatpak_takes_the_start_at_login_back_later_if_need_be() {
    let desktop = Desktop::new(true);
    let studio = in_a_flatpak(Studio::new(), &desktop.bus.address);
    studio.turn_on();
    assert!(desktop.next_wish().starts_at_login);
    let studio = in_a_flatpak(studio, NO_BUS);
    studio.app.reads("virtual-sources", "On");
    studio.turn_off();
    studio
        .app
        .shows("The start at login cannot be removed: the system has no portal for it.");
    let studio = in_a_flatpak(studio, &desktop.bus.address);
    assert!(!desktop.next_wish().starts_at_login);
    studio.app.hides("The start at login cannot be removed");
    let _studio = in_a_flatpak(studio, &desktop.bus.address);
    a_moment();
    assert!(desktop.has_no_wish());
}

#[test]
fn there_is_only_one_service() {
    let studio = Studio::new();
    studio.turn_on();
    a_moment();
    studio.kill_service();
    let _many = [(); 6].map(|()| studio.start_service());
    studio.app.tap("#virtual-sources-again");
    studio.app.reads("virtual-sources", "On");
    wait_until(|| studio.services().len() == 2);
    a_moment();
    assert_eq!(studio.workers().len(), 1);
    studio.turn_off();
}

#[test]
fn a_restart_of_pipewire_changes_nothing() {
    let mut studio = Studio::new();
    studio.turn_on();
    let window = studio.pipewire.play_tone_as("firefox", "Firefox", &[]);
    wait_until(|| is_in(&studio.app, "firefox", "system"));
    drag_program(&studio.app, "firefox", "game");
    wait_until(|| is_in(&studio.app, "firefox", "game"));
    a_moment();
    studio.pipewire.kill();
    drop(window);
    studio.unplug_all();
    studio.pipewire.start_again();
    studio.plug_all();
    let pipewire = &studio.pipewire;
    wait_until(|| pipewire.chosen_output().as_deref() == Some(SYSTEM));
    let _window = pipewire.play_tone_as("firefox", "Firefox", &[]);
    wait_until(|| is_in(&studio.app, "firefox", "game"));
    let heard = pipewire.record("streamer-capture");
    wait_until(|| is_heard(&heard, 0.5));
    studio.app.reads("virtual-sources", "On");
    studio.turn_off();
    assert_eq!(
        pipewire.chosen_output().as_deref(),
        Some("speakers-playback")
    );
}

#[test]
fn a_restart_of_the_session_manager_moves_nothing() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    studio.turn_on();
    let _window = pipewire.play_tone_as("firefox", "Firefox", &[]);
    wait_until(|| is_in(app, "firefox", "system"));
    drag_program(app, "firefox", "game");
    wait_until(|| is_in(app, "firefox", "game"));
    a_moment();
    let workers = studio.workers();
    pipewire.restart_manager();
    // Longer than it takes to believe that the user moved it.
    a_moment();
    a_moment();
    wait_until(|| pipewire.chosen_output().as_deref() == Some(SYSTEM));
    assert!(is_in(app, "firefox", "game"));
    app.loses("System does not get the other programs: another default output is chosen.");
    assert_eq!(studio.workers(), workers);
    studio.turn_off();
}

/// WirePlumber 0.4.13 connects no program any more after its restart in this PipeWire,
/// also without oxicaster.
#[test]
fn a_restart_of_the_session_manager_brings_the_sound_back() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    studio.turn_on();
    let _window = pipewire.play_tone_as("firefox", "Firefox", &[]);
    wait_until(|| is_in(app, "firefox", "system"));
    drag_program(app, "firefox", "game");
    wait_until(|| is_in(app, "firefox", "game"));
    app.shows("-6 dB");
    a_moment();
    pipewire.restart_manager();
    a_moment();
    a_moment();
    app.tap("#game-mute");
    app.shows("silent");
    app.tap("#game-mute");
    app.shows("-6 dB");
}

/// An app says this to every service of another version, whatever else changes.
const END: &[u8] = b"\"End\"\n";

/// A service of another version, which can be reached only after some time. Gives what it
/// heard until it was told to end.
fn old_service(closed: &Closed, pause: std::time::Duration) -> std::thread::JoinHandle<Vec<u8>> {
    use std::io::{BufRead, Write};
    let dir = closed.meeting_place();
    let lock = std::fs::File::create(dir.join("lock")).unwrap();
    lock.try_lock().unwrap();
    std::thread::spawn(move || {
        std::thread::sleep(pause);
        let socket = dir.join("mix");
        let _ = std::fs::remove_file(&socket);
        let door = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let (mut app, _) = door.accept().unwrap();
        app.write_all(b"{\"Hello\":{\"version\":1}}\n{\"Older\":[]}\n")
            .unwrap();
        let mut heard = Vec::new();
        std::io::BufReader::new(app.try_clone().unwrap())
            .read_until(b'\n', &mut heard)
            .unwrap();
        std::fs::remove_file(socket).unwrap();
        drop((app, door));
        // Its process takes a moment to end.
        a_moment();
        drop(lock);
        heard
    })
}

#[test]
fn an_app_replaces_a_service_of_another_version() {
    // The second one is just starting again after a crash.
    for pause in [0, 3] {
        let studio = Studio::new();
        studio.turn_on();
        press(&studio.app, "#game-level", "down");
        studio.app.reads("game-level", "99 %");
        a_moment();
        studio.kill_service();
        let closed = studio.close();
        let old = old_service(&closed, std::time::Duration::from_secs(pause));
        let studio = closed.open();
        studio.app.reads("virtual-sources", "On");
        assert_eq!(old.join().unwrap(), END);
        studio.app.reads("game-level", "99 %");
        assert_eq!(studio.workers().len(), 1);
        studio.turn_off();
    }
}

#[test]
fn a_service_makes_room_for_another_version() {
    use std::io::Write;
    let studio = Studio::new();
    studio.turn_on();
    press(&studio.app, "#game-level", "down");
    studio.app.reads("game-level", "99 %");
    let dir = studio.pipewire.socket().with_added_extension("oxicaster");
    // At once: the level is not saved yet.
    let mut newer = std::os::unix::net::UnixStream::connect(dir.join("mix")).unwrap();
    // It may say other things before.
    newer.write_all(b"{\"Newer\":[]}\n").unwrap();
    newer.write_all(END).unwrap();
    studio
        .app
        .shows("Off: another version of oxicaster took over. Close this window and open it again.");
    // It would only find the other one again.
    studio.app.hides("virtual-sources-again");
    wait_until(|| studio.services().is_empty());
    assert!(!studio.pipewire.has(SYSTEM));
    let lock = std::fs::File::open(dir.join("lock")).unwrap();
    lock.try_lock().unwrap();
    drop(lock);
    let saved = std::fs::read_to_string(studio.settings()).unwrap();
    assert!(saved.contains("0.99"), "{saved}");
}

#[test]
fn settings_that_cannot_be_read_are_kept() {
    let studio = Studio::new();
    let _program = studio.pipewire.play_tone_anywhere();
    studio.turn_on();
    press(&studio.app, "#game-level", "down");
    studio.app.reads("game-level", "99 %");
    a_moment();
    studio.kill_service();
    let settings = studio.settings();
    let good = std::fs::read(&settings).unwrap();
    std::fs::write(&settings, "{ broken").unwrap();
    // The app says so without being asked, and so does the service.
    let studio = studio.close().open();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    app.shows_part("Off: the settings cannot be read");
    // System is gone, so it is no default output.
    wait_until(|| pipewire.chosen_output().as_deref() != Some(SYSTEM));
    app.tap("#virtual-sources");
    app.reads("virtual-sources", "Off");
    app.shows_part("Off: the settings cannot be read");
    assert_eq!(std::fs::read(&settings).unwrap(), b"{ broken");
    let heard = ["speakers-capture", "streamer-capture"].map(|card| pipewire.record(card));
    wait_until(|| heard.iter().any(|card| is_heard(card, 0.5)));

    std::fs::write(&settings, good).unwrap();
    app.tap("#virtual-sources-again");
    app.reads("virtual-sources", "On");
    app.reads("game-level", "99 %");
    app.reads("choose-monitor", "Monitor off");
}

#[test]
fn the_monitor_goes_on_when_nothing_can_be_saved() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _voice = pipewire.play_tone("streamer-playback");
    turn_monitor_on(app);
    a_moment();
    // Where the next version of the file would be written.
    let next = studio.settings().with_added_extension("new");
    std::fs::create_dir(&next).unwrap();
    let heard = pipewire.record("speakers-capture");
    let workers = studio.workers();
    app.tap("#choose-usb-1");
    app.tap("#virtual-sources");
    app.shows_part("Off: the settings cannot be saved");
    app.reads("virtual-sources", "Off");
    app.reads("choose-monitor", "Monitor on");
    a_moment();
    assert_eq!(studio.workers(), workers);
    assert!(!pipewire.has(SYSTEM));
    assert!(heard.peaks()[2..].iter().all(|peak| *peak > 0.05));
    std::fs::remove_dir(next).unwrap();
    app.tap("#virtual-sources-again");
    app.reads("virtual-sources", "On");
}

#[test]
fn turning_off_is_saved_as_soon_as_it_can_be() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    studio.turn_on();
    turn_monitor_on(app);
    app.tap("#choose-usb-1");
    a_moment();
    let next = studio.settings().with_added_extension("new");
    std::fs::create_dir(&next).unwrap();
    app.tap("#virtual-sources");
    app.reads("virtual-sources", "Off");
    app.shows_part("Virtual sources and Monitor: the settings cannot be saved");
    assert_eq!(
        pipewire.chosen_output().as_deref(),
        Some("speakers-playback")
    );
    std::fs::remove_dir(next).unwrap();
    wait_until(|| !app.tree().contains("the settings cannot be saved"));
    studio.crash();
    wait_until(|| studio.workers().len() == 1);
    a_moment();
    app.reads("virtual-sources", "Off");
    app.reads("choose-monitor", "Monitor on");
    assert!(!pipewire.has(SYSTEM));
}

#[test]
fn the_last_change_that_cannot_be_saved_is_reported() {
    let studio = Studio::new();
    studio.turn_on();
    a_moment();
    std::fs::create_dir(studio.settings().with_added_extension("new")).unwrap();
    studio.app.tap("#virtual-sources");
    studio.app.reads("virtual-sources", "Off");
    studio
        .app
        .shows_part("Virtual sources and Monitor: the settings cannot be saved");
    wait_until(|| studio.services().is_empty());
}

#[test]
fn a_crash_while_turning_off_leaves_no_default_output_behind() {
    let studio = Studio::new();
    studio.turn_on();
    turn_monitor_on(&studio.app);
    a_moment();
    studio.kill_service();
    // What was saved until then.
    let settings = studio.settings();
    let saved = std::fs::read(&settings).unwrap();
    let mut saved: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    saved["is_on"] = false.into();
    std::fs::write(&settings, saved.to_string()).unwrap();
    let studio = studio.close().open();
    studio.app.reads("choose-monitor", "Monitor on");
    wait_until(|| studio.pipewire.chosen_output().as_deref() == Some("speakers-playback"));
    studio.app.reads("virtual-sources", "Off");
}

#[test]
fn without_pipewire_the_service_gives_up() {
    let studio = Studio::new();
    studio.turn_on();
    studio.pipewire.kill();
    studio.app.shows("Off: PipeWire does not answer.");
    wait_until(|| studio.services().is_empty());
}

const NO_OUTLET: &str = "Silent until the Streamer X or another sound card is there.";

/// Silence would be no good default output.
#[test]
fn without_any_sound_card_the_default_output_stays() {
    let scratch = Scratch::new();
    let pipewire = PipeWire::start(&scratch);
    let speakers = pipewire.plug("speakers", "0x1234", "0x5678");
    pipewire.choose_output("speakers-playback");
    drop(speakers);
    let device = SimulatedDevice::new(&scratch);
    let (app, _link) = Studio::open(&[], &scratch, &device, &pipewire);
    app.tap("#virtual-sources");
    app.shows(NO_OUTLET);
    let chosen = || pipewire.chosen_output();
    assert_eq!(chosen().as_deref(), Some("speakers-playback"));
    // It is wired as soon as it is there.
    let _streamer = pipewire.plug("streamer", "0x19f7", "0x0038");
    wait_until(|| chosen().as_deref() == Some(SYSTEM));
    app.loses(NO_OUTLET);
}

const ON_SPEAKERS: &str = "Plays on speakers until the Streamer X is back.";

/// Whether this is what a recording has now, give or take what a sample misses.
fn is_heard(recording: &support::pipewire::Recording, peak: f32) -> bool {
    (highest(recording) - peak).abs() < 0.01
}

#[test]
fn the_sound_goes_to_another_sound_card_while_the_streamer_x_is_gone() {
    let mut studio = Studio::new();
    let _headset = studio.pipewire.plug("headset", "0x1111", "0x2222");
    let _program = studio.pipewire.play_tone_as("firefox", "Firefox", &[]);
    studio.turn_on();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    wait_until(|| is_in(app, "firefox", "system"));
    drag_program(app, "firefox", "chat");
    wait_until(|| is_in(app, "firefox", "chat"));
    for _ in 0..10 {
        press(app, "#chat-level", "down");
    }
    app.shows("-9 dB");
    a_moment();
    let speakers = pipewire.record("speakers-capture");
    let headset = pipewire.record("headset-capture");
    for _ in 0..3 {
        studio.streamer = None;
        app.shows(ON_SPEAKERS);
        // 0.5 * 0.9^3
        wait_until(|| is_heard(&speakers, 0.3645));
        app.reads("chat-sound", "Chat: -9 dB");
        assert_eq!(pipewire.chosen_output().as_deref(), Some(SYSTEM));

        studio.streamer = Some(pipewire.plug("streamer", "0x19f7", "0x0038"));
        app.loses(ON_SPEAKERS);
        let arrives = pipewire.record("streamer-capture");
        wait_until(|| is_heard(&arrives, 0.3645));
        wait_until(|| highest(&speakers) == 0.0);
        app.reads("chat-level", "90 %");
        assert!(is_in(app, "firefox", "chat"));
    }
    // It was the earlier default output that played.
    assert!(headset.peaks().iter().all(|peak| *peak == 0.0));
    studio.turn_off();
    assert_eq!(
        studio.pipewire.chosen_output().as_deref(),
        Some("speakers-playback")
    );
}

/// Every real sound card tells of changes, such as its volume.
#[test]
fn a_change_of_the_streamer_x_does_not_replace_it() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _program = pipewire.play_tone_anywhere();
    studio.turn_on();
    app.shows("-6 dB");
    let speakers = pipewire.record("speakers-capture");
    let arrives = pipewire.record("streamer-capture");
    studio.streamer.as_ref().unwrap().change(true);
    a_moment();
    a_moment();
    app.hides(ON_SPEAKERS);
    assert!(is_heard(&arrives, 0.5), "{:?}", arrives.peaks());
    assert!(speakers.peaks().iter().all(|peak| *peak == 0.0));
}

#[test]
fn every_virtual_source_is_heard_on_the_other_sound_card() {
    let mut studio = Studio::new();
    studio.turn_on();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let speakers = pipewire.record("speakers-capture");
    // The levels before the Streamer X goes: 0.5 * 0.9^3 and so on.
    let sources = [
        ("game", 0, 0.5),
        ("chat", 10, 0.3645),
        ("music", 20, 0.256),
        ("system", 30, 0.1715),
    ];
    for (key, steps, _) in sources {
        for _ in 0..steps {
            press(app, &format!("#{key}-level"), "down");
        }
    }
    app.reads("system-level", "70 %");
    studio.streamer = None;
    app.shows(ON_SPEAKERS);
    let each_is_heard = |card| {
        for (key, _, peak) in sources {
            let _program = pipewire.play_tone(&format!("oxicaster.{key}"));
            wait_until(|| is_heard(card, peak));
        }
    };
    each_is_heard(&speakers);
    // Faders and mute work there too.
    let _program = pipewire.play_tone("oxicaster.game");
    wait_until(|| is_heard(&speakers, 0.5));
    app.tap("#game-mute");
    wait_until(|| highest(&speakers) == 0.0);
    drop(_program);
    studio.streamer = Some(pipewire.plug("streamer", "0x19f7", "0x0038"));
    app.loses(ON_SPEAKERS);
    app.tap("#game-mute");
    let before = speakers.peaks().len();
    each_is_heard(&pipewire.record("streamer-capture"));
    assert!(speakers.peaks()[before..].iter().all(|peak| *peak == 0.0));
}

#[test]
fn programs_do_not_stop_without_any_sound_card() {
    let mut studio = Studio::new();
    let _program = studio.pipewire.play_tone_as("firefox", "Firefox", &[]);
    studio.turn_on();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    wait_until(|| is_in(app, "firefox", "system"));
    app.shows("-6 dB");
    a_moment();
    // What the program plays, wherever that goes.
    let own = pipewire.record_output(SYSTEM);
    studio.speakers = None;
    studio.streamer = None;
    app.shows(NO_OUTLET);
    let before = own.peaks().len();
    a_moment();
    a_moment();
    let peaks = own.peaks();
    assert!(peaks.len() > before + 15, "{peaks:?}");
    assert!(longest_gap(&own) < 5, "{peaks:?}");
    app.shows("Firefox, plays");

    studio.streamer = Some(pipewire.plug("streamer", "0x19f7", "0x0038"));
    app.loses(NO_OUTLET);
    let arrives = pipewire.record("streamer-capture");
    wait_until(|| is_heard(&arrives, 0.5));
    assert!(is_in(app, "firefox", "system"));
}

#[test]
fn the_service_starts_without_the_streamer_x() {
    let mut studio = Studio::new();
    let _program = studio.pipewire.play_tone_as("firefox", "Firefox", &[]);
    // Their end would be told above the switch and move it.
    studio.app.tap("#live");
    studio.streamer = None;
    studio.turn_on();
    studio.app.shows(ON_SPEAKERS);
    let speakers = studio.pipewire.record("speakers-capture");
    wait_until(|| is_heard(&speakers, 0.5));
    drag_program(&studio.app, "firefox", "game");
    wait_until(|| is_in(&studio.app, "firefox", "game"));
    a_moment();
    // Also when they were on before, as after a restart of the computer.
    studio.kill_service();
    studio.app.shows("Off: the service ended.");
    studio.turn_on();
    studio.app.shows(ON_SPEAKERS);
    wait_until(|| is_in(&studio.app, "firefox", "game"));
    wait_until(|| is_heard(&speakers, 0.5));

    studio.streamer = Some(studio.pipewire.plug("streamer", "0x19f7", "0x0038"));
    studio.app.loses(ON_SPEAKERS);
    let arrives = studio.pipewire.record("streamer-capture");
    wait_until(|| is_heard(&arrives, 0.5));
    wait_until(|| highest(&speakers) == 0.0);
    studio.turn_off();
    assert_eq!(
        studio.pipewire.chosen_output().as_deref(),
        Some("speakers-playback")
    );
}

/// Not even for a moment, while PipeWire still tells the service what is there.
#[test]
fn a_start_with_the_streamer_x_in_place_takes_no_other_sound_card() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _program = pipewire.play_tone_as("firefox", "Firefox", &[]);
    studio.turn_on();
    wait_until(|| is_in(app, "firefox", "system"));
    drag_program(app, "firefox", "game");
    wait_until(|| is_in(app, "firefox", "game"));
    a_moment();
    for _ in 0..3 {
        studio.kill_service();
        app.shows("Off: the service ended.");
        // Without the service, the program shall not play on the speakers either.
        pipewire.choose_output("streamer-playback");
        let speakers = pipewire.record("speakers-capture");
        wait_until(|| highest(&speakers) == 0.0);
        a_moment();
        let before = speakers.peaks().len();
        app.tap("#virtual-sources");
        app.reads("game-sound", "Game: -6 dB");
        a_moment();
        let peaks = speakers.peaks();
        assert!(peaks[before..].iter().all(|peak| *peak == 0.0), "{peaks:?}");
    }
}

#[test]
fn a_sound_card_with_nothing_plugged_in_does_not_stand_in() {
    let mut studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let screen = pipewire.plug("screen", "0x1111", "0x2222");
    let _program = pipewire.play_tone_anywhere();
    studio.speakers.as_ref().unwrap().change(false);
    studio.turn_on();
    studio.streamer = None;
    // Although the speakers were the default output.
    let on_screen = "Plays on screen until the Streamer X is back.";
    app.shows(on_screen);
    let heard = pipewire.record("screen-capture");
    wait_until(|| is_heard(&heard, 0.5));
    for _ in 0..3 {
        // Quick changes, as of a plug that goes in.
        for is_plugged in [true, false, true] {
            studio.speakers.as_ref().unwrap().change(is_plugged);
        }
        app.shows(ON_SPEAKERS);
        studio.speakers.as_ref().unwrap().change(false);
        app.shows(on_screen);
    }
    screen.change(false);
    app.shows(NO_OUTLET);
    screen.change(true);
    app.shows(on_screen);
}

/// The usual case: the Streamer X was the default output before.
#[test]
fn without_an_earlier_output_the_best_sound_card_stands_in() {
    let mut studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _screen = pipewire.plug_with_priority("screen", "0x1111", "0x2222", 600);
    let _headset = pipewire.plug_with_priority("headset", "0x3333", "0x4444", 1000);
    pipewire.choose_output("streamer-playback");
    let _program = pipewire.play_tone_anywhere();
    studio.turn_on();
    studio.streamer = None;
    app.shows("Plays on headset until the Streamer X is back.");
    let headset = pipewire.record("headset-capture");
    let screen = pipewire.record("screen-capture");
    wait_until(|| is_heard(&headset, 0.5));
    a_moment();
    assert!(screen.peaks().iter().all(|peak| *peak == 0.0));
    // The next one takes over when that one goes too.
    drop((headset, _headset));
    app.shows("Plays on screen until the Streamer X is back.");
    wait_until(|| is_heard(&screen, 0.5));
}

#[test]
fn the_monitor_pauses_while_the_virtual_sources_use_its_sound_card() {
    let mut studio = Studio::new();
    let _program = studio.pipewire.play_tone_anywhere();
    studio.turn_on();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let speakers = pipewire.record("speakers-capture");
    turn_monitor_on(app);
    wait_until(|| AT_FIRST.contains(&highest(&speakers)));
    for _ in 0..2 {
        studio.streamer = None;
        app.shows("Silent until the Streamer X is back.");
        // The programs alone.
        wait_until(|| is_heard(&speakers, 0.5));
        a_moment();
        assert!(is_heard(&speakers, 0.5));
        studio.streamer = Some(pipewire.plug("streamer", "0x19f7", "0x0038"));
        app.reads("choose-monitor", "Monitor on");
        wait_until(|| AT_FIRST.contains(&highest(&speakers)));
    }
}

#[test]
fn an_app_without_the_streamer_x_says_where_the_sound_goes() {
    let mut studio = Studio::new();
    studio.turn_on();
    studio.streamer = None;
    // The device itself is gone too.
    drop(studio.link);
    studio.app.shows("Not connected");
    studio.app.shows(ON_SPEAKERS);
    let words = format!("Virtual sources: {ON_SPEAKERS}");
    studio.app.hides(&words);
    // Also where they are not shown.
    studio.app.tap("#choose-headset");
    studio.app.shows(&words);
    studio.app.tap("#page-pads");
    studio.app.shows(&words);
    drop(studio.app);
    let app = listening(&studio.scratch, &studio.device, &studio.pipewire);
    app.shows("Connect your Streamer X");
    app.shows(&words);
    let _streamer = studio.pipewire.plug("streamer", "0x19f7", "0x0038");
    app.loses(&words);
}

/// What the made-up speakers play, and what the Monitor makes of a tone of -6 dB at
/// the volume it has at first: 50 % is -18 dB.
const AT_FIRST: std::ops::Range<f32> = 0.06..0.065;

/// Turns the Monitor on for the first time and lets it play on the speakers.
fn turn_monitor_on(app: &App) {
    app.tap("#choose-monitor");
    app.tap_when_shown("#monitor");
    app.tap_when_shown("#confirm");
    app.reads("monitor", "On");
    app.tap_when_shown("#card-speakers-playback");
    app.reads("choose-monitor", "Monitor on");
}

#[test]
fn the_monitor_plays_the_stream_mix_on_the_chosen_sound_card_only() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _headset = pipewire.plug("headset", "0x1111", "0x2222");
    let _voice = pipewire.play_tone("streamer-playback");
    let speakers = pipewire.record("speakers-capture");
    let headset = pipewire.record("headset-capture");
    app.shows("-6 dB");
    app.reads("choose-monitor", "Monitor off");
    app.tap("#choose-monitor");
    app.ctl(&["wait-for", "#card-speakers-playback"]);
    app.ctl(&["wait-for", "#card-headset-playback"]);
    app.hides("id=card-streamer-playback");
    app.reads("monitor", "Off");
    assert!(studio.services().is_empty());

    // Speakers can feed back into the microphone.
    let warning = "Speakers near your microphone can cause feedback";
    app.tap("#monitor");
    app.shows_part(warning);
    app.tap("#cancel");
    app.ctl(&["wait-gone", "#confirm"]);
    app.reads("monitor", "Off");
    app.tap("#monitor");
    app.tap_when_shown("#confirm");
    app.reads("monitor", "On");
    // It takes none by itself.
    app.shows("Choose the sound card it shall play on.");
    app.reads("choose-monitor", "Monitor waits");
    a_moment();
    assert_eq!(highest(&speakers), 0.0);
    assert_eq!(highest(&headset), 0.0);

    app.tap("#card-speakers-playback");
    app.reads("choose-monitor", "Monitor on");
    wait_until(|| AT_FIRST.contains(&highest(&speakers)));
    a_moment();
    assert!(headset.peaks().iter().all(|peak| *peak == 0.0));
    app.reads("monitor-sound", "Monitor: -24 dB");
    // The Virtual sources stay off.
    assert!(!pipewire.has(SYSTEM));
    assert_eq!(
        pipewire.chosen_output().as_deref(),
        Some("speakers-playback")
    );

    app.tap("#card-headset-playback");
    wait_until(|| AT_FIRST.contains(&highest(&headset)));
    wait_until(|| highest(&speakers) == 0.0);

    // Only the first time.
    app.tap("#monitor");
    app.reads("monitor", "Off");
    wait_until(|| studio.services().is_empty());
    app.tap("#monitor");
    app.reads("choose-monitor", "Monitor on");
    wait_until(|| AT_FIRST.contains(&highest(&headset)));
}

#[test]
fn volume_and_mute_change_only_the_monitor() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _voice = pipewire.play_tone("streamer-playback");
    let heard = pipewire.record("speakers-capture");
    app.tap("#choose-monitor");
    // Nothing to change while it is off.
    app.tap("#monitor-level");
    app.ctl(&["key", "up"]);
    app.reads("monitor-level", "50 %");
    app.tap("#choose-monitor");
    turn_monitor_on(app);
    wait_until(|| AT_FIRST.contains(&highest(&heard)));
    for _ in 0..40 {
        press(app, "#monitor-level", "up");
    }
    app.reads("monitor-level", "90 %");
    // 0.5 * 0.9^3
    wait_until(|| (0.36..0.37).contains(&highest(&heard)));
    app.reads("monitor-sound", "Monitor: -9 dB");
    drag(app, "#monitor-level", -60.0, "4", "100");
    wait_until(|| highest(&heard) < 0.3);
    app.tap("#monitor-mute");
    app.reads("monitor-mute", "Muted");
    app.reads("choose-monitor", "Monitor muted");
    app.reads("monitor-sound", "Monitor: silent");
    wait_until(|| highest(&heard) == 0.0);
    app.shows("-6 dB");
    app.tap("#monitor-mute");
    wait_until(|| highest(&heard) > 0.0);
    app.shows("-6 dB");
}

#[test]
fn the_monitor_goes_on_without_the_window() {
    let studio = Studio::new();
    let _voice = studio.pipewire.play_tone("streamer-playback");
    turn_monitor_on(&studio.app);
    press(&studio.app, "#monitor-level", "up");
    studio.app.reads("monitor-level", "51 %");
    let heard = studio.pipewire.record("speakers-capture");
    a_moment();
    let mut studio = studio;
    studio.app.press_close().wait().unwrap();
    studio.app.host.wait().unwrap();
    let closed = studio.close();
    a_moment();
    let peaks = heard.peaks();
    assert!(peaks.len() > 15, "{peaks:?}");
    assert!(peaks[2..].iter().all(|peak| *peak > 0.05), "{peaks:?}");

    let studio = closed.open();
    let app = &studio.app;
    app.reads("choose-monitor", "Monitor on");
    app.reads("virtual-sources", "Off");
    app.tap("#choose-monitor");
    app.reads("monitor-level", "51 %");
    // As after a restart of the computer.
    studio.kill_service();
    app.shows("Off: the service ended.");
    app.tap("#choose-usb-1");
    // They were off anyway.
    app.loses("Off: the service ended.");
    app.reads("virtual-sources", "Off");
    app.tap("#choose-monitor");
    app.tap("#monitor");
    app.reads("choose-monitor", "Monitor on");
    app.reads("monitor-level", "51 %");
    wait_until(|| highest(&heard) > 0.05);
    // The device gets nothing for all this.
    let Studio { app, link, .. } = studio;
    drop(app);
    assert!(link.received_after_handshake().is_empty());
}

#[test]
fn the_service_runs_while_either_switch_is_on() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _program = pipewire.play_tone_as("firefox", "Firefox", &[]);
    studio.turn_on();
    wait_until(|| is_in(app, "firefox", "system"));
    drag_program(app, "firefox", "chat");
    wait_until(|| is_in(app, "firefox", "chat"));
    let service = studio.services();
    turn_monitor_on(app);
    let heard = pipewire.record("speakers-capture");
    wait_until(|| AT_FIRST.contains(&highest(&heard)));
    assert_eq!(studio.services(), service);
    // They would play into the stream mix.
    app.hides("id=card-oxicaster");

    // Without the Virtual sources, the program plays into the speakers itself.
    app.tap("#choose-usb-1");
    app.tap("#virtual-sources");
    app.reads("virtual-sources", "Off");
    wait_until(|| !pipewire.has(SYSTEM));
    assert_eq!(
        pipewire.chosen_output().as_deref(),
        Some("speakers-playback")
    );
    app.reads("choose-monitor", "Monitor on");
    a_moment();
    assert_eq!(studio.services(), service);

    // Everything is where it was.
    studio.turn_on();
    assert_eq!(studio.services(), service);
    wait_until(|| is_in(app, "firefox", "chat"));
    app.shows("-6 dB");
    wait_until(|| AT_FIRST.contains(&highest(&heard)));

    app.tap("#choose-monitor");
    app.tap("#monitor");
    app.reads("monitor", "Off");
    wait_until(|| highest(&heard) == 0.0);
    app.tap("#choose-usb-1");
    app.reads("virtual-sources", "On");
    assert_eq!(studio.services(), service);
    studio.turn_off();
}

#[test]
fn the_monitor_says_when_its_sound_card_is_turned_down_itself() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    turn_monitor_on(app);
    let tip = "Plays the stream mix on another sound card as well.";
    app.shows(tip);
    // 40 % in the volume controls of the desktops.
    pipewire.set_card_volume("speakers-playback", 0.064);
    app.shows("At 40 % in the settings of the system: speakers.");
    pipewire.mute_card("speakers-playback");
    let muted = "Muted in the settings of the system: speakers.";
    app.shows(muted);
    // Only the chosen one counts.
    let _headset = pipewire.plug("headset", "0x1111", "0x2222");
    app.tap_when_shown("#card-headset-playback");
    app.shows(tip);
    app.tap("#card-speakers-playback");
    app.shows(muted);
    app.tap("#monitor");
    app.reads("monitor", "Off");
    app.shows(tip);
}

#[test]
fn the_monitor_waits_for_its_sound_card() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _voice = pipewire.play_tone("streamer-playback");
    let speakers = pipewire.record("speakers-capture");
    turn_monitor_on(app);
    let headset = pipewire.plug("headset", "0x1111", "0x2222");
    app.tap_when_shown("#card-headset-playback");
    let heard = pipewire.record("headset-capture");
    wait_until(|| AT_FIRST.contains(&highest(&heard)));
    wait_until(|| highest(&speakers) == 0.0);
    let before = speakers.peaks().len();

    drop((heard, headset));
    let words = "Silent until headset is back. It never takes another sound card.";
    app.shows(words);
    app.shows("Not plugged in");
    app.reads("choose-monitor", "Monitor waits");
    a_moment();
    a_moment();
    assert!(speakers.peaks()[before..].iter().all(|peak| *peak == 0.0));
    // Also when the service starts without it.
    studio.kill_service();
    app.shows("Off: the service ended.");
    app.tap("#monitor");
    app.shows(words);

    let _headset = pipewire.plug("headset", "0x1111", "0x2222");
    app.reads("choose-monitor", "Monitor on");
    app.loses("Not plugged in");
    let heard = pipewire.record("headset-capture");
    wait_until(|| AT_FIRST.contains(&highest(&heard)));
    assert!(speakers.peaks()[before..].iter().all(|peak| *peak == 0.0));
}

#[test]
fn a_sound_card_chosen_while_the_monitor_is_off_counts() {
    let studio = Studio::new();
    let (app, pipewire) = (&studio.app, &studio.pipewire);
    let _headset = pipewire.plug("headset", "0x1111", "0x2222");
    let _voice = pipewire.play_tone("streamer-playback");
    turn_monitor_on(app);
    app.tap("#monitor");
    app.reads("monitor", "Off");
    wait_until(|| studio.services().is_empty());
    let speakers = pipewire.record("speakers-capture");
    let headset = pipewire.record("headset-capture");
    app.tap("#card-headset-playback");
    a_moment();
    // Nothing runs for it.
    assert!(studio.services().is_empty());
    app.reads("choose-monitor", "Monitor off");

    // Also when the Virtual sources are what starts the service.
    app.tap("#choose-usb-1");
    studio.turn_on();
    app.tap("#choose-monitor");
    app.tap("#monitor");
    app.reads("choose-monitor", "Monitor on");
    wait_until(|| AT_FIRST.contains(&highest(&headset)));
    assert!(speakers.peaks().iter().all(|peak| *peak == 0.0));
}

/// The voice of the user shall not come out of speakers that were not turned on.
#[test]
fn after_giving_up_a_switch_turns_on_only_what_it_belongs_to() {
    let studio = Studio::new();
    let app = &studio.app;
    studio.turn_on();
    turn_monitor_on(app);
    a_moment();
    studio.kill_service();
    app.shows("Off: the service ended.");
    app.tap("#choose-usb-1");
    app.tap("#virtual-sources");
    app.reads("virtual-sources", "On");
    a_moment();
    app.reads("choose-monitor", "Monitor off");
}

#[test]
fn what_is_on_again_no_longer_says_why_it_was_off() {
    let studio = Studio::new();
    let app = &studio.app;
    studio.turn_on();
    turn_monitor_on(app);
    a_moment();
    studio.kill_service();
    app.shows("Off: the service ended.");
    app.tap("#monitor-again");
    app.reads("choose-monitor", "Monitor on");
    app.tap("#choose-usb-1");
    app.reads("virtual-sources", "On");
    app.loses("Off: the service ended.");
}

#[test]
fn the_monitor_never_takes_another_microphone() {
    let scratch = Scratch::new();
    let pipewire = PipeWire::start(&scratch);
    let _speakers = pipewire.plug("speakers", "0x1234", "0x5678");
    let _webcam = pipewire.plug("webcam", "0x1111", "0x2222");
    let streamer = pipewire.plug("streamer", "0x19f7", "0x0038");
    pipewire.choose_output("speakers-playback");
    let _room = pipewire.play_tone("webcam-playback");
    let heard = pipewire.record("speakers-capture");
    let device = SimulatedDevice::new(&scratch);
    let (app, _link) = Studio::open(&[], &scratch, &device, &pipewire);
    turn_monitor_on(&app);
    a_moment();
    drop(streamer);
    app.shows("Silent until the Streamer X is back.");
    app.reads("choose-monitor", "Monitor waits");
    a_moment();
    a_moment();
    let peaks = heard.peaks();
    assert!(peaks.iter().all(|peak| *peak == 0.0), "{peaks:?}");

    let _streamer = pipewire.plug("streamer", "0x19f7", "0x0038");
    app.reads("choose-monitor", "Monitor on");
    let _voice = pipewire.play_tone("streamer-playback");
    wait_until(|| AT_FIRST.contains(&highest(&heard)));
}

#[test]
fn a_simulated_device_alone_has_no_virtual_sources() {
    let (app, _link, _scratch) = real_tree();
    app.tap("#choose-usb-1");
    app.shows_part("Unavailable: a simulated device has no PipeWire.");
    app.hides("id=virtual-sources ");
    // A microphone brings its effects back.
    app.hides("Effects of");
    app.tap("#choose-headset");
    app.shows("Effects of Headset");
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

/// No test: for `docs/images/take.sh`, a PipeWire with sound cards and programs. Writes its
/// socket into the file `OXICASTER_PICTURES` and lasts until the end of its input.
#[test]
#[ignore = "only for docs/images/take.sh"]
fn a_studio_for_pictures() {
    let scratch = Scratch::new();
    let pipewire = PipeWire::start(&scratch);
    let _cards = [
        pipewire.plug("Speakers", "0x1234", "0x5678"),
        pipewire.plug("Headphones", "0x1111", "0x2222"),
        pipewire.plug("streamer", "0x19f7", "0x0038"),
    ];
    pipewire.choose_output("streamer-playback");
    let _programs = [
        ("supertuxkart", "SuperTuxKart"),
        ("mumble", "Mumble"),
        ("strawberry", "Strawberry"),
        ("firefox", "Firefox"),
    ]
    .map(|(binary, name)| pipewire.play_tone_as(binary, name, &[]));
    let file = std::env::var_os("OXICASTER_PICTURES").expect("run docs/images/take.sh");
    std::fs::write(file, pipewire.socket().to_str().unwrap()).unwrap();
    std::io::copy(&mut std::io::stdin(), &mut std::io::sink()).unwrap();
}
