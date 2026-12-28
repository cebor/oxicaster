//! The threads between the mirror and the device: one reads a session, another
//! sends the changes.

use std::sync::mpsc;
use std::time::Duration;

use async_channel::{Receiver, Sender};

use super::SETTLE;
use crate::backup;
use crate::device::{Access, Source, Writer};
use crate::session::{Dump, Error, Event, Session};
use crate::settings::{Group, Write};
use crate::state::Message;
use crate::storage::Done;

/// Shortest time between two values of a setting, as in the RØDECaster App.
const PACE: Duration = Duration::from_millis(20);

/// Time between two messages that make a pad or change its sound. The RØDECaster
/// App leaves 1 to 100 ms; bursts made nodes twice (reported: CasterManager
/// c01b150).
const STEP: Duration = Duration::from_millis(5);

/// What the session thread tells the app.
pub enum Update {
    /// The handshake was sent: from now on the device is read.
    Opened(Access),
    Dump {
        dump: Dump,
        /// Why there is no backup of the dump.
        backup_failed: Option<String>,
    },
    /// There was no usable dump, but the device is still read.
    NoDump(Error),
    Event(Event),
    /// A change could not be sent, and why. None is sent after it.
    WriteFailed(String),
    /// A job on the drive with the sounds is done, or why not.
    Storage(Result<Done, String>),
    Ended(Error),
}

/// Runs a session on its own thread, apart from the drawing, until the device
/// or the app is gone. `previous` ends once this session is open. `changes` are
/// sent to the device.
pub fn run_session(
    source: &Source,
    previous: Option<Receiver<Update>>,
    changes: mpsc::Receiver<Write>,
    app: &Sender<Update>,
) -> Result<(), Error> {
    let (mut session, writer) = Session::open_writable(source)?;
    drop(previous);
    // The app is gone when sending fails; the loop below notices that.
    let send = |update| drop(app.send_blocking(update));
    let access = match writer {
        Ok(writer) => {
            let access = writer.access().clone();
            let app = app.clone();
            std::thread::spawn(move || send_changes(writer, &changes, &app));
            access
        }
        Err(e) => {
            send(Update::WriteFailed(e.to_string()));
            Access::default()
        }
    };
    let start = |dump| {
        let backup_failed = backup::save(&dump, source).err();
        send(Update::Dump {
            dump,
            backup_failed,
        });
    };
    send(Update::Opened(access));
    let mut has_dump = false;
    match session.dump() {
        Ok(dump) => {
            has_dump = true;
            start(dump);
        }
        Err(e @ (Error::NoAnswer | Error::Incomplete(_))) => send(Update::NoDump(e)),
        Err(e) => return Err(e),
    }
    while !app.is_closed() {
        match session.next(Duration::from_secs(1))? {
            Some(Event::Message(Message::State(state))) if !has_dump => {
                has_dump = true;
                start(Dump {
                    device: None,
                    state,
                });
            }
            Some(event) => send(Update::Event(event)),
            None => {}
        }
    }
    Ok(())
}

/// Sends changes until the app or the session drops the other end.
fn send_changes(mut writer: Writer, changes: &mpsc::Receiver<Write>, app: &Sender<Update>) {
    while let Ok(first) = changes.recv() {
        for change in &newest(first, changes.try_iter()) {
            let sent = writer.change(change).and_then(|()| {
                if change.asks_for_state() {
                    std::thread::sleep(SETTLE);
                    writer.ask_for_state()?;
                } else if matches!(change.group(), Group::MakePads | Group::Sounds) {
                    std::thread::sleep(STEP);
                }
                Ok(())
            });
            if let Err(e) = sent {
                drop(app.send_blocking(Update::WriteFailed(e.to_string())));
                return;
            }
        }
        std::thread::sleep(PACE);
    }
}

/// Of several values for one setting that are waiting, only the newest.
fn newest(first: Write, newer: impl Iterator<Item = Write>) -> Vec<Write> {
    let mut waiting = vec![first];
    for newer in newer {
        waiting.retain(|older| !older.is_same_setting(&newer));
        waiting.push(newer);
    }
    waiting
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples::{EFFECT, with_pad};
    use crate::settings::{self, Kind, Slot};

    #[test]
    fn only_the_newest_value_of_a_setting_is_sent() {
        let tree = with_pad(EFFECT);
        let channels = settings::read(&tree);
        let [microphone, headset, ..] = &channels[..] else {
            panic!("no channels");
        };
        let level = |position| microphone.stream.setting.slide(&tree, position).unwrap();
        // The same property of another node.
        let other = |position| headset.stream.setting.slide(&tree, position).unwrap();
        let clear = || Slot::new(2, 1).clear(&tree).unwrap();
        let sent = |changes: Vec<Write>| -> Vec<_> {
            let mut changes = changes.into_iter();
            let first = changes.next().unwrap();
            let sent = newest(first, changes);
            sent.iter().map(|write| *write.report()).collect()
        };
        let reports = |changes: Vec<Write>| -> Vec<_> {
            changes.iter().map(|write| *write.report()).collect()
        };

        assert_eq!(sent(vec![level(0.1)]), reports(vec![level(0.1)]));
        assert_eq!(
            sent(vec![level(0.1), level(0.2), other(0.3), other(0.4)]),
            reports(vec![level(0.2), other(0.4)])
        );
        // The last value comes when it was set.
        assert_eq!(
            sent(vec![level(0.1), other(0.3), level(0.2)]),
            reports(vec![other(0.3), level(0.2)])
        );
        // The second takes another pad away than the first.
        assert_eq!(
            sent(vec![clear(), level(0.1), clear()]),
            reports(vec![clear(), level(0.1), clear()])
        );
        // Some properties of a new pad are written twice.
        let make = || Slot::new(2, 0).make(&tree, Kind::Effect, None).unwrap();
        assert_eq!(sent(make()), reports(make()));
    }
}
