//! A session bus of the test's own with the Background portal of a desktop, as documented at
//! <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Background.html>.

use std::collections::HashMap;
use std::future::poll_fn;
use std::io::{BufRead, BufReader};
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

pub struct Desktop {
    bus: Child,
    pub address: String,
    wishes: Receiver<Wish>,
}

impl Desktop {
    pub fn new(allows: bool) -> Self {
        let mut bus = with_the_test("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut address = String::new();
        BufReader::new(bus.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        let address = address.trim().to_owned();
        let (wished, wishes) = channel();
        let (ready, is_ready) = channel();
        let there = address.clone();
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
        Self {
            bus,
            address,
            wishes,
        }
    }

    pub fn next_wish(&self) -> Wish {
        self.wishes.recv_timeout(WAIT).unwrap()
    }

    pub fn has_no_wish(&self) -> bool {
        self.wishes.try_recv().is_err()
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.bus.kill();
        let _ = self.bus.wait();
    }
}
