//! The headless app, driven through its control socket.

use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};

use super::*;

pub struct App {
    pub host: Child,
    control: PathBuf,
}

impl App {
    pub fn start(scratch: &Scratch, args: &[&str]) -> Self {
        Self::start_in(scratch, args, &[])
    }

    /// The same with these variables, as in another desktop.
    pub fn start_in(scratch: &Scratch, args: &[&str], desktop: &[(&str, &str)]) -> Self {
        let program = Path::new(env!("CARGO_BIN_EXE_oxicaster"));
        Self::start_program(program, scratch, args, desktop)
    }

    /// The same with oxicaster at another place, as if it was installed there.
    pub fn start_program(
        program: &Path,
        scratch: &Scratch,
        args: &[&str],
        desktop: &[(&str, &str)],
    ) -> Self {
        let control = scratch.path("control");
        let host = with_the_test(program)
            .envs(oxicaster().get_envs().filter_map(|(k, v)| Some((k, v?))))
            .args(["--headless", "--control"])
            .arg(&control)
            .args(args)
            // Backups stay in the scratch directory too.
            .env("XDG_STATE_HOME", scratch.path("state"))
            .envs(desktop.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let app = Self { host, control };
        // `ctl` alone waits 5 s, too short for the first start on a machine that
        // draws without a GPU.
        app.ctl(&["--wait", "60000", "info"]);
        app
    }

    pub fn simulated(scratch: &Scratch, device: &Path) -> Self {
        Self::start(scratch, &["--simulate", device.to_str().unwrap()])
    }

    pub fn try_ctl(&self, command: &[&str]) -> Result<String, String> {
        // Options of `ctl` come before the socket.
        let (options, command) = match command {
            ["--wait", ms, command @ ..] => (vec!["--wait", *ms], command),
            _ => (Vec::new(), command),
        };
        let output = oxicaster()
            .arg("ctl")
            .args(options)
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

    pub fn ctl(&self, command: &[&str]) -> String {
        self.try_ctl(command)
            .unwrap_or_else(|e| panic!("{command:?}: {e}\n{}", self.tree()))
    }

    pub fn tree(&self) -> String {
        self.try_ctl(&["tree"]).unwrap_or_else(|e| e)
    }

    /// Waits until the app shows exactly this text.
    pub fn shows(&self, text: &str) {
        self.ctl(&["wait-for", "--timeout", "15000", &format!("={text}")]);
    }

    pub fn shows_part(&self, text: &str) {
        self.ctl(&["wait-for", "--timeout", "15000", &format!("~{text}")]);
    }

    /// Waits until a setting reads like this.
    pub fn reads(&self, setting: &str, value: &str) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
        let line = format!("id={setting}-text ");
        let value = format!("text=\"{value}\"");
        loop {
            let tree = self.tree();
            if tree
                .lines()
                .any(|l| l.contains(&line) && l.ends_with(&value))
            {
                return;
            }
            assert!(
                std::time::Instant::now() < end,
                "{setting} does not read {value}:\n{tree}"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    pub fn loses(&self, text: &str) {
        self.ctl(&["wait-gone", "--timeout", "15000", &format!("={text}")]);
    }

    /// Makes room for everything: what is scrolled out of sight is not in the
    /// accessibility tree.
    pub fn enlarge(&self) {
        self.ctl(&["resize", "1600", "3000"]);
    }

    pub fn hides(&self, text: &str) {
        let tree = self.tree();
        assert!(!tree.contains(text), "{text} is shown:\n{tree}");
    }

    pub fn tap(&self, id: &str) {
        self.ctl(&["tap", id]);
    }

    pub fn tap_when_shown(&self, id: &str) {
        self.ctl(&["wait-for", id]);
        self.tap(id);
    }

    /// Ends it as a crash does.
    pub fn kill(&self) {
        kill(&self.host.id().to_string());
    }

    /// Presses the close button of the window. `quit` ends the app by force when
    /// it does not close within 5 seconds.
    pub fn press_close(&self) -> Child {
        oxicaster()
            .arg("ctl")
            .arg(&self.control)
            .arg("quit")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    }

    pub fn connect(&self, device: &SimulatedDevice, tree: &N) -> Link {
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

pub fn setup() -> (App, SimulatedDevice, Scratch) {
    let scratch = Scratch::new();
    let device = SimulatedDevice::new(&scratch);
    let app = App::simulated(&scratch, device.path());
    (app, device, scratch)
}

/// The app, connected to a device with the state tree of a real one.
pub fn real_tree() -> (App, Link, Scratch) {
    let scratch = Scratch::new();
    let device = SimulatedDevice::new(&scratch);
    let path = device.path().to_str().unwrap();
    let app = App::start(&scratch, &["--simulate", path]);
    app.enlarge();
    app.tap("#connect");
    let mut link = device.accept();
    link.send_reports(&streamer_x());
    app.shows("Connected");
    (app, link, scratch)
}

/// The app, large enough to show everything, connected to a device with this tree.
pub fn connected(tree: &N) -> (App, Link, SimulatedDevice, Scratch) {
    let scratch = Scratch::new();
    let device = SimulatedDevice::new(&scratch);
    let path = device.path().to_str().unwrap();
    let app = App::start(&scratch, &["--simulate", path]);
    app.enlarge();
    let link = app.connect(&device, tree);
    (app, link, device, scratch)
}

/// The double the RØDECaster App sends: in single precision.
pub fn level(v: f32) -> V {
    V::Double(f64::from(v))
}

/// Clicks a slider, which only focuses it, and presses a key.
pub fn press(app: &App, id: &str, key: &str) {
    app.ctl(&["wait-for", id]);
    app.tap(id);
    app.ctl(&["key", key]);
}

/// The position of an element: left, top, width, height.
pub fn place(app: &App, id: &str) -> [f32; 4] {
    let reply = app.ctl(&["find", id]);
    let numbers: Vec<f32> = reply
        .split_whitespace()
        .filter_map(|word| word.parse().ok())
        .collect();
    numbers.try_into().unwrap()
}

/// Drags a fader up.
pub fn drag(app: &App, id: &str, by: f32, steps: &str, ms: &str) {
    let [x, y, w, h] = place(app, id);
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    let to = (y - by).to_string();
    let (x, y) = (x.to_string(), y.to_string());
    app.ctl(&["drag", &x, &y, &x, &to, steps, ms]);
}

/// Drags a point to the right.
pub fn drag_right(app: &App, id: &str, by: f32) {
    let [x, y, w, h] = place(app, id);
    let (x, y) = (x + w / 2.0, (y + h / 2.0).to_string());
    let (from, to) = (x.to_string(), (x + by).to_string());
    app.ctl(&["drag", &from, &y, &to, &y, "4", "100"]);
}
