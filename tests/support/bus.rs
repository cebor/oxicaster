//! A session bus of the test's own, and a media player on it.

use std::fs;
use std::future::poll_fn;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::pin::Pin;
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, channel};

use zbus::MessageStream;
use zbus::export::futures_core::Stream;

use super::{WAIT, with_the_test};

/// Without any services, so that nothing of the computer starts on it.
const BUS: &str = r#"
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#;

/// A session bus on which nobody is.
pub struct Bus {
    daemon: Child,
    pub address: String,
}

impl Bus {
    pub fn new() -> Self {
        let config = Path::new(env!("CARGO_TARGET_TMPDIR")).join("bus.conf");
        // Another test may read it.
        let new = config.with_added_extension(format!("{:?}", std::thread::current().id()));
        fs::write(&new, BUS).unwrap();
        fs::rename(new, &config).unwrap();
        let mut daemon = with_the_test("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        assert!(!address.is_empty(), "is dbus-daemon installed?");
        Self {
            daemon,
            address: address.trim().to_owned(),
        }
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

/// A media player of this process and of the programs it starts, as documented at
/// <https://specifications.freedesktop.org/mpris-spec/latest/>.
pub struct Player(Receiver<()>);

impl Player {
    pub fn new(bus: &Bus) -> Self {
        let (paused, pauses) = channel();
        let (ready, is_ready) = channel();
        let there = bus.address.clone();
        std::thread::spawn(move || {
            zbus::block_on(async {
                let bus = zbus::connection::Builder::address(there.as_str())
                    .build()
                    .await
                    .unwrap();
                let mut calls = MessageStream::from(&bus);
                bus.request_name("org.mpris.MediaPlayer2.made_up")
                    .await
                    .unwrap();
                ready.send(()).unwrap();
                while let Some(Ok(call)) = poll_fn(|cx| Pin::new(&mut calls).poll_next(cx)).await {
                    let header = call.header();
                    if header.member().is_some_and(|it| it.as_str() == "Pause") {
                        bus.reply(&header, &()).await.unwrap();
                        if paused.send(()).is_err() {
                            return;
                        }
                    }
                }
            });
        });
        is_ready.recv_timeout(WAIT).unwrap();
        Self(pauses)
    }

    /// Whether it was told to pause since the last question.
    pub fn was_paused(&self) -> bool {
        self.0.try_iter().count() > 0
    }
}
