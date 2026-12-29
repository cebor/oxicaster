//! A session bus of the test's own with the Background portal of a desktop, as documented at
//! <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Background.html>,
//! and a media player.

use std::collections::HashMap;
use std::fs;
use std::future::poll_fn;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::pin::Pin;
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, channel};

use zbus::export::futures_core::Stream;
use zbus::{MessageStream, OwnedVariant, Variant};

use super::{WAIT, with_the_test};

/// What an app has asked for.
#[derive(Debug, PartialEq)]
pub struct Wish {
    pub starts_at_login: bool,
    pub command: Vec<String>,
}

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

pub struct Desktop {
    pub bus: Bus,
    wishes: Receiver<Wish>,
}

impl Desktop {
    pub fn new(allows: bool) -> Self {
        let bus = Bus::new();
        let (wished, wishes) = channel();
        let (ready, is_ready) = channel();
        let there = bus.address.clone();
        std::thread::spawn(move || {
            zbus::block_on(async {
                let bus = zbus::connection::Builder::address(there.as_str())
                    .build()
                    .await
                    .unwrap();
                let mut calls = MessageStream::from(&bus);
                bus.request_name("org.freedesktop.portal.Desktop")
                    .await
                    .unwrap();
                ready.send(()).unwrap();
                while let Some(Ok(call)) = poll_fn(|cx| Pin::new(&mut calls).poll_next(cx)).await {
                    let header = call.header();
                    if header
                        .member()
                        .is_none_or(|it| it.as_str() != "RequestBackground")
                    {
                        continue;
                    }
                    assert_eq!(
                        header.interface().unwrap().as_str(),
                        "org.freedesktop.portal.Background"
                    );
                    assert_eq!(
                        header.path().unwrap().as_str(),
                        "/org/freedesktop/portal/desktop"
                    );
                    let body = call.body();
                    let (_, mut options): (String, HashMap<String, OwnedVariant>) =
                        body.deserialize().unwrap();
                    let mut take = |name| options.remove(name).unwrap();
                    let token = String::try_from(take("handle_token")).unwrap();
                    let starts_at_login = bool::try_from(take("autostart")).unwrap();
                    let command = Vec::<String>::try_from(take("commandline")).unwrap();
                    let sender = header.sender().unwrap();
                    let name = sender.as_str().trim_start_matches(':').replace('.', "_");
                    let request = format!("/org/freedesktop/portal/desktop/request/{name}/{token}");
                    let path = zbus::ObjectPath::try_from(request.as_str()).unwrap();
                    bus.reply(&header, &path).await.unwrap();
                    let results = HashMap::from([
                        ("background", Variant::from(allows)),
                        ("autostart", Variant::from(allows && starts_at_login)),
                    ]);
                    let code = if allows { 0_u32 } else { 1 };
                    bus.emit_signal(
                        Some(sender.as_str()),
                        request.as_str(),
                        "org.freedesktop.portal.Request",
                        "Response",
                        &(code, results),
                    )
                    .await
                    .unwrap();
                    if wished
                        .send(Wish {
                            starts_at_login,
                            command,
                        })
                        .is_err()
                    {
                        return;
                    }
                }
            });
        });
        is_ready.recv_timeout(WAIT).unwrap();
        Self { bus, wishes }
    }

    pub fn next_wish(&self) -> Wish {
        self.wishes.recv_timeout(WAIT).unwrap()
    }

    pub fn has_no_wish(&self) -> bool {
        self.wishes.try_recv().is_err()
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
