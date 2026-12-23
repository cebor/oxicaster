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
        let control = scratch.path("control");
        let host = oxicaster()
            .args(["--headless", "--control"])
            .arg(&control)
            .args(args)
            // Backups stay in the scratch directory too.
            .env("XDG_STATE_HOME", scratch.path("state"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Self { host, control }
    }

    pub fn simulated(scratch: &Scratch, device: &Path) -> Self {
        Self::start(scratch, &["--simulate", device.to_str().unwrap()])
    }

    pub fn try_ctl(&self, command: &[&str]) -> Result<String, String> {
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
    app.shows("Changes go to the device at once");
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
