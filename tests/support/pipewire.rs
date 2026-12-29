//! A PipeWire of the test's own, with its session manager and made-up sound
//! cards. It lives in the scratch directory and shares nothing with the one of
//! the user: neither the socket nor the settings, D-Bus or any hardware.

use std::cell::RefCell;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::LazyLock;
use std::time::Instant;

use serde_json::Value;

use super::{Scratch, WAIT, kill, sine, tone, with_the_test};

/// No module finds hardware here. The driver keeps the time in place of a real
/// sound card.
const DAEMON: &str = r#"
context.properties = { core.daemon = true, core.name = pipewire-0, support.dbus = false }
context.spa-libs = {
    audio.convert.* = audioconvert/libspa-audioconvert
    audio.adapt = audioconvert/libspa-audioconvert
    support.* = support/libspa-support
    api.alsa.* = alsa/libspa-alsa
}
context.modules = [
    { name = libpipewire-module-protocol-native }
    { name = libpipewire-module-metadata }
    { name = libpipewire-module-spa-node-factory }
    { name = libpipewire-module-spa-device-factory }
    { name = libpipewire-module-client-node }
    { name = libpipewire-module-client-device }
    { name = libpipewire-module-access }
    { name = libpipewire-module-adapter }
    { name = libpipewire-module-link-factory }
    { name = libpipewire-module-session-manager }
]
context.objects = [
    { factory = spa-node-factory, args = {
        factory.name = support.node.driver, node.name = Dummy-Driver
        node.group = pipewire.dummy, priority.driver = 20000
    } }
]
"#;

/// WirePlumber 0.4 keeps the default devices only together with its hardware,
/// which the tests leave out.
const DEFAULTS: &str = r#"
load_module("metadata")
load_module("default-nodes", { use_persistent_storage = false, auto_echo_cancel = false })
"#;

/// A bus that is not there.
pub const NO_BUS: &str = "unix:path=/nonexistent";

/// A process that ends with its value, and with the test however that ends.
pub struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct PipeWire {
    /// Ends before the daemon.
    manager: RefCell<Process>,
    daemon: RefCell<Process>,
    dir: PathBuf,
    /// The session bus of the session manager.
    bus: String,
}

/// Sound that is being recorded.
pub struct Recording {
    _recorder: Process,
    file: PathBuf,
}

impl Recording {
    /// The peaks of all tenths of a second so far, from 0 to 1.
    pub fn peaks(&self) -> Vec<f32> {
        const HEADER: usize = 128;
        let bytes = fs::read(&self.file).unwrap();
        bytes[HEADER..]
            .as_chunks::<4>()
            .0
            .as_chunks::<9_600>()
            .0
            .iter()
            .map(|part| {
                part.iter()
                    .map(|sample| f32::from_le_bytes(*sample).abs())
                    .fold(0.0, f32::max)
            })
            .collect()
    }
}

/// A made-up sound card. What is played into it can be recorded from it, like
/// the stream mix of a Streamer X.
pub struct Card {
    _nodes: Process,
    device: Process,
}

impl Card {
    /// Puts something into its output or takes it out. PipeWire tells of it as of every
    /// other change of a sound card, such as its volume or its profile.
    pub fn change(&self, is_plugged: bool) {
        let words = if is_plugged { "plugged" } else { "unplugged" };
        let mut card = self.device.0.stdin.as_ref().unwrap();
        writeln!(card, "{words}").unwrap();
    }
}

/// The program that is a made-up card, built once for all tests of this process.
fn card_program() -> &'static Path {
    static PROGRAM: LazyLock<PathBuf> = LazyLock::new(|| {
        let flags = Command::new("pkg-config")
            .args(["--cflags", "--libs", "libpipewire-0.3"])
            .output()
            .unwrap();
        let flags = String::from_utf8(flags.stdout).unwrap();
        let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join("made-up-card");
        // Another process may run the old one.
        let new = program.with_added_extension(std::process::id().to_string());
        let built = Command::new("cc")
            .arg("-o")
            .arg(&new)
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/support/card.c"))
            .args(flags.split_whitespace())
            .status()
            .unwrap();
        assert!(built.success(), "the made-up card cannot be built");
        fs::rename(new, &program).unwrap();
        program
    });
    &PROGRAM
}

impl PipeWire {
    pub fn start(scratch: &Scratch) -> Self {
        Self::start_on(scratch, NO_BUS)
    }

    /// The same with a session bus, where the session manager finds media players.
    pub fn start_on(scratch: &Scratch, bus: &str) -> Self {
        let dir = scratch.path("pipewire");
        let defaults = dir.join("config/wireplumber/policy.lua.d");
        fs::create_dir_all(&defaults).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(defaults.join("05-defaults.lua"), DEFAULTS).unwrap();
        let config = dir.join("daemon.conf");
        fs::write(&config, DAEMON).unwrap();

        let daemon = start_daemon(&dir);
        let manager = start_manager(&dir, bus);
        Self {
            manager: RefCell::new(manager),
            daemon: RefCell::new(daemon),
            dir,
            bus: bus.to_owned(),
        }
    }

    /// Starts it again after `kill`, without any sound card.
    pub fn start_again(&self) {
        // The old one has to be gone first: it holds the socket.
        let _ = self.daemon.borrow_mut().0.wait();
        self.daemon.replace(start_daemon(&self.dir));
        self.restart_manager();
    }

    /// Ends the session manager and starts it again.
    pub fn restart_manager(&self) {
        kill(&self.manager.borrow().0.id().to_string());
        drop(self.manager.replace(start_manager(&self.dir, &self.bus)));
    }

    /// Ends it as a crash does.
    pub fn kill(&self) {
        kill(&self.daemon.borrow().0.id().to_string());
    }

    pub fn socket(&self) -> PathBuf {
        self.dir.join("pipewire-0")
    }

    /// Plugs in a card whose playback device is called `<name>-playback` and
    /// whose microphone `<name>-capture`.
    pub fn plug(&self, name: &str, vendor: &str, product: &str) -> Card {
        self.plug_with_priority(name, vendor, product, 0)
    }

    /// The same with a priority as an output: without a choice of the user, the session
    /// manager takes the highest.
    pub fn plug_with_priority(
        &self,
        name: &str,
        vendor: &str,
        product: &str,
        priority: u32,
    ) -> Card {
        let mut card = command(&self.dir, card_program().to_str().unwrap());
        card.args([name, vendor, product]).stdin(Stdio::piped());
        let device = spawn(&mut card);
        let id = until("the made-up card does not appear", || {
            self.objects()
                .iter()
                .find(|object| object["info"]["props"]["device.name"] == name)
                .map(|object| object["id"].to_string())
        });
        let node = |class: &str, kind: &str| {
            format!(
                "{{ media.class = {class}, node.name = {name}-{kind}
                    node.description = {name}, device.id = {id}
                    card.profile.device = 0
                    priority.session = {priority} }}"
            )
        };
        let nodes = spawn(command(&self.dir, "pw-loopback").args([
            "--capture-props",
            &node("Audio/Sink", "playback"),
            "--playback-props",
            &node("Audio/Source", "capture"),
        ]));
        // The session manager knows the card once it can be the default.
        until("the session manager does not take the card", || {
            self.objects()
                .iter()
                .filter_map(|object| object["metadata"].as_array())
                .flatten()
                .any(|entry| entry["key"] == "default.audio.sink")
                .then_some(())
        });
        Card {
            _nodes: nodes,
            device,
        }
    }

    /// Plays a tone with a peak of -6 dB into a device until the value is
    /// dropped or a minute is over.
    pub fn play_tone(&self, device: &str) -> Process {
        self.play(&["--target", device])
    }

    /// Plays a tone of this frequency that is fine alone, but no two of them
    /// together: its peak is -2 dB.
    pub fn play_loud_tone(&self, device: &str, frequency: f32) -> Process {
        let file = self.dir.join(format!("{frequency}.wav"));
        fs::write(&file, wav(&sine(frequency, 0.8), 60)).unwrap();
        spawn(
            command(&self.dir, "pw-cat")
                .args(["--playback", "--target", device])
                .arg(file),
        )
    }

    /// The same as a program does that leaves the choice to the system.
    pub fn play_tone_anywhere(&self) -> Process {
        self.play(&[])
    }

    /// The same as this program, by its file and its name.
    pub fn play_tone_as(&self, binary: &str, name: &str, options: &[&str]) -> Process {
        let properties = format!(
            "{{ application.process.binary = \"{binary}\", application.name = \"{name}\" }}"
        );
        self.play_with(&properties, options)
    }

    fn play(&self, options: &[&str]) -> Process {
        self.play_with("{}", options)
    }

    fn play_with(&self, properties: &str, options: &[&str]) -> Process {
        let file = self.dir.join("tone.wav");
        if !file.exists() {
            fs::write(&file, wav(&tone(), 60)).unwrap();
        }
        spawn(
            command(&self.dir, "pw-cat")
                .env("PIPEWIRE_PROPS", properties)
                .arg("--playback")
                .args(options)
                .arg(file),
        )
    }

    /// Records from a microphone until the value is dropped.
    pub fn record(&self, device: &str) -> Recording {
        self.record_with(device, "{}")
    }

    /// Records what is played into a device, as OBS does.
    pub fn record_output(&self, device: &str) -> Recording {
        self.record_with(device, "{ stream.capture.sink = true }")
    }

    fn record_with(&self, device: &str, properties: &str) -> Recording {
        let file = self.dir.join(format!("{device}.wav"));
        let _ = fs::remove_file(&file);
        let recorder = spawn(
            command(&self.dir, "pw-cat")
                .env("PIPEWIRE_PROPS", properties)
                .args(["--record", "--target", device, "--format", "f32"])
                .args(["--rate", "48000", "--channels", "2"])
                .arg(&file),
        );
        until("nothing is recorded", || {
            (fs::metadata(&file).ok()?.len() > 48_000).then_some(())
        });
        Recording {
            _recorder: recorder,
            file,
        }
    }

    /// Lets programs come and go all the time that read where the others play, until
    /// the values are dropped. While one begins to read, PipeWire tells the others
    /// nothing new.
    pub fn disturb(&self) -> [Process; 4] {
        let forever = "while :; do pw-metadata 0; done";
        [(); 4].map(|()| spawn(command(&self.dir, "sh").args(["-c", forever])))
    }

    /// The output the user chose, by name.
    pub fn chosen_output(&self) -> Option<String> {
        self.output("default.configured.audio.sink")
    }

    fn output(&self, key: &str) -> Option<String> {
        self.objects()
            .iter()
            .filter_map(|object| object["metadata"].as_array())
            .flatten()
            .find(|entry| entry["key"] == key)
            .and_then(|entry| Some(entry["value"]["name"].as_str()?.to_owned()))
    }

    /// Chooses the default output, as the settings of a desktop do, and waits until
    /// it is used.
    pub fn choose_output(&self, name: &str) {
        self.send_output(name);
        until("the output is not used", || {
            (self.output("default.audio.sink")? == name).then_some(())
        });
    }

    /// The same without waiting. Beside `disturb`, an old `pw-dump` never prints
    /// anything valid.
    pub fn send_output(&self, name: &str) {
        let value = format!("{{\"name\":\"{name}\"}}");
        let key = "default.configured.audio.sink";
        let done = command(&self.dir, "pw-metadata")
            .args(["0", key, &value, "Spa:String:JSON"])
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(done.success());
    }

    /// Sets the volume of a device, as volume keys do.
    pub fn set_volume(&self, name: &str, volume: f32) {
        let properties = format!("{{ channelVolumes = [ {volume} {volume} ] }}");
        self.set(name, &properties);
    }

    /// The same for a sound card. For a real one, PipeWire also sets the part of the
    /// volume that it applies itself.
    pub fn set_card_volume(&self, name: &str, volume: f32) {
        let sides = format!("[ {volume} {volume} ]");
        let properties = format!("{{ channelVolumes = {sides}, softVolumes = {sides} }}");
        self.set(name, &properties);
    }

    pub fn mute_card(&self, name: &str) {
        self.set(name, "{ mute = true, softMute = true }");
    }

    fn set(&self, name: &str, properties: &str) {
        let id = self.device(name).unwrap()["id"].to_string();
        let done = command(&self.dir, "pw-cli")
            .args(["set-param", &id, "Props", properties])
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(done.success());
    }

    /// The nodes of oxicaster that ask PipeWire to compute in steps of some length, and
    /// all of its nodes.
    pub fn nodes_asking_for_steps(&self) -> (Vec<String>, Vec<String>) {
        let objects = self.objects();
        let own = objects
            .iter()
            .map(|object| &object["info"]["props"])
            .filter_map(|properties| Some((properties["node.name"].as_str()?, properties)))
            .filter(|(name, _)| name.starts_with("oxicaster"));
        let names = |(name, _): (&str, _)| name.to_owned();
        let asking = own
            .clone()
            .filter(|(_, properties)| !properties["node.latency"].is_null());
        (asking.map(names).collect(), own.map(names).collect())
    }

    /// The nodes of oxicaster that others may show: the names they can show, if any.
    pub fn own_shown_names(&self) -> Vec<Option<String>> {
        let objects = self.objects();
        let own = objects
            .iter()
            .map(|object| &object["info"]["props"])
            .filter(|own| {
                let is_of = |key: &str, start| {
                    let value = own[key].as_str();
                    value.is_some_and(|value| value.starts_with(start))
                };
                // Others show no node of a class they do not know.
                is_of("node.name", "oxicaster")
                    && (is_of("media.class", "Audio/") || is_of("media.class", "Stream/"))
            });
        own.map(|own| own["node.description"].as_str().map(str::to_owned))
            .collect()
    }

    /// The devices in the menus of desktops and programs, by the name shown there.
    pub fn shown_outputs(&self) -> Vec<String> {
        let objects = self.objects();
        let properties = objects.iter().map(|object| &object["info"]["props"]);
        let mut outputs: Vec<_> = properties
            .filter(|properties| properties["media.class"] == "Audio/Sink")
            .map(|properties| {
                let name = properties["node.description"].as_str();
                name.unwrap_or_else(|| panic!("{properties}")).to_owned()
            })
            .collect();
        outputs.sort();
        outputs
    }

    /// Moves the sound of a program to a device, as the settings of a desktop do.
    pub fn move_program(&self, binary: &str, device: &str) {
        let serial = self.device(device).unwrap()["info"]["props"]["object.serial"].to_string();
        let objects = self.objects();
        let stream = objects
            .iter()
            .find(|object| object["info"]["props"]["application.process.binary"] == binary)
            .unwrap();
        let done = command(&self.dir, "pw-metadata")
            .args([
                &stream["id"].to_string(),
                "target.object",
                &serial,
                "Spa:Id",
            ])
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(done.success());
    }

    /// Takes a device away, as a fault would.
    pub fn destroy(&self, name: &str) {
        let id = self.device(name).unwrap()["id"].to_string();
        let done = command(&self.dir, "pw-cli")
            .args(["destroy", &id])
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(done.success());
    }

    /// Whether there is a device with this name.
    pub fn has(&self, name: &str) -> bool {
        self.device(name).is_some()
    }

    fn device(&self, name: &str) -> Option<Value> {
        self.objects()
            .into_iter()
            .find(|object| object["info"]["props"]["node.name"] == name)
    }

    fn objects(&self) -> Vec<Value> {
        // It prints nothing valid while something changes.
        until("pw-dump prints nothing valid", || {
            let output = command(&self.dir, "pw-dump").output().unwrap();
            serde_json::from_slice(&output.stdout).ok()
        })
    }
}

fn start_daemon(dir: &Path) -> Process {
    let daemon = spawn(
        command(dir, "pipewire")
            .arg("-c")
            .arg(dir.join("daemon.conf")),
    );
    let socket = dir.join("pipewire-0");
    until("PipeWire does not start", || {
        UnixStream::connect(&socket).ok()
    });
    daemon
}

fn start_manager(dir: &Path, bus: &str) -> Process {
    // Both choose the part without hardware.
    let version = command(dir, "wireplumber")
        .arg("--version")
        .output()
        .unwrap();
    let policy = if String::from_utf8_lossy(&version.stdout).contains("libwireplumber 0.4.") {
        ["-c", "policy.conf"]
    } else {
        ["-p", "policy"]
    };
    spawn(
        command(dir, "wireplumber")
            .env("DBUS_SESSION_BUS_ADDRESS", bus)
            .args(policy),
    )
}

/// A program that knows only the PipeWire in this directory.
fn command(dir: &Path, program: &str) -> Command {
    let mut command = with_the_test(program);
    command
        .env_remove("PIPEWIRE_CONFIG_DIR")
        .env_remove("WIREPLUMBER_CONFIG_DIR")
        .env("PIPEWIRE_REMOTE", dir.join("pipewire-0"))
        .env("PIPEWIRE_RUNTIME_DIR", dir)
        .env("XDG_RUNTIME_DIR", dir)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("HOME", dir)
        .env("DBUS_SESSION_BUS_ADDRESS", NO_BUS)
        .env("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/nonexistent")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    command
}

fn spawn(command: &mut Command) -> Process {
    Process(command.stdout(Stdio::null()).spawn().unwrap())
}

fn until<T>(why: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + WAIT;
    loop {
        if let Some(found) = ready() {
            return found;
        }
        assert!(
            Instant::now() < end,
            "{why}; are PipeWire and WirePlumber installed?"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Stereo samples as f32 at 48 kHz, some times in a row, as a WAV file.
fn wav(samples: &[u8], times: usize) -> Vec<u8> {
    let length = (samples.len() * times) as u32;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + length).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    for field in [3_u16, 2] {
        file.extend(field.to_le_bytes());
    }
    for field in [48_000_u32, 48_000 * 8] {
        file.extend(field.to_le_bytes());
    }
    for field in [8_u16, 32] {
        file.extend(field.to_le_bytes());
    }
    file.extend(b"data");
    file.extend(length.to_le_bytes());
    file.extend(samples.repeat(times));
    file
}
