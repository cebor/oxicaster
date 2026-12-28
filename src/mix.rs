//! Virtual sources, mixed by PipeWire. A service of its own process looks after
//! them, so that they outlive the window (`docs/adr/0004-mix-in-a-service-that-never-opens-the-device.md`).
//! Here is what the app and the service say to each other.

mod graph;
mod programs;
mod saved;
pub mod service;

use std::fs::{self, DirBuilder};
use std::io::{self, BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use async_channel::Receiver;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub use saved::was_on;

/// The command of the process that `start` starts. Not for users.
pub const MIX: &str = "mix";

/// Changes whenever an app and a service with different ones would not
/// understand each other.
const VERSION: u32 = 3;

/// The key of the Virtual source that is the default output. It always exists.
pub const SYSTEM: &str = "system";

/// A side that takes nothing for this long is stuck. It must not stop the other.
const PATIENCE: Duration = Duration::from_millis(500);

/// The PipeWire that is mixed in.
#[derive(Clone)]
pub enum Place {
    User,
    /// Another one, by its socket, for a simulated device.
    Private(PathBuf),
}

impl Place {
    /// Where the service of this PipeWire can be reached. Only the user can.
    fn directory(&self) -> io::Result<PathBuf> {
        let dir = match self {
            Self::Private(socket) => socket.with_added_extension("oxicaster"),
            Self::User => {
                let runtime = std::env::var_os("XDG_RUNTIME_DIR")
                    .map(PathBuf::from)
                    .filter(|path| path.is_absolute())
                    .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))?;
                match std::env::var_os("FLATPAK_ID") {
                    // The only part that all windows of a Flatpak share.
                    Some(id) => runtime.join("app").join(id).join("mix"),
                    None => runtime.join("oxicaster"),
                }
            }
        };
        DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        Ok(dir)
    }

    fn socket(&self) -> io::Result<PathBuf> {
        Ok(self.directory()?.join("mix"))
    }
}

/// How loud a Virtual source is.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Level {
    /// Where its fader stands, from 0 to 1, which is the original loudness. The
    /// volume controls of the desktops show the same number.
    pub position: f64,
    pub is_muted: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct VirtualSource {
    /// Tells it from the others and never changes.
    pub key: String,
    pub name: String,
    pub level: Level,
}

/// The Virtual sources there are at first, as loud as without oxicaster.
pub fn first_sources() -> Vec<VirtualSource> {
    [
        ("game", "Game"),
        ("chat", "Chat"),
        ("music", "Music"),
        (SYSTEM, "System"),
    ]
    .map(|(key, name)| VirtualSource {
        key: key.into(),
        name: name.into(),
        level: Level {
            position: 1.0,
            is_muted: false,
        },
    })
    .into()
}

/// A program that plays sound, or that has a place.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Program {
    /// Tells it from the others, also after a restart.
    pub key: String,
    pub name: String,
    /// The key of its Virtual source. `None` on another sound card.
    pub place: Option<String>,
    pub is_playing: bool,
}

/// What the service knows.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub sources: Vec<VirtualSource>,
    pub programs: Vec<Program>,
    /// Whether the sound reaches the Streamer X.
    pub arrives: bool,
    /// Whether the user chose another default output meanwhile.
    pub is_replaced: bool,
}

/// What the service says.
#[derive(Serialize, Deserialize)]
pub enum News {
    /// The first of all.
    Hello {
        version: u32,
    },
    State(State),
    /// It ends, as it was told to.
    Stopped,
    /// It ends because it cannot go on.
    Failed(String),
}

/// What the app wants. A Virtual source is named by its key.
#[derive(Clone, Serialize, Deserialize)]
pub enum Order {
    Slide(String, f64),
    Mute(String, bool),
    /// Puts a program, by its key, into a Virtual source.
    Assign {
        program: String,
        place: String,
    },
    /// Turns the Virtual sources off.
    Stop,
}

fn say(mut to: &UnixStream, what: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(what)?;
    line.push(b'\n');
    to.write_all(&line)
}

/// Everything that arrives until the other side is gone. What is not understood
/// is an error.
fn hear<T: DeserializeOwned>(from: UnixStream) -> impl Iterator<Item = io::Result<T>> {
    BufReader::new(from)
        .lines()
        .map(|line| Ok(serde_json::from_str(&line?)?))
}

/// The way to a running service.
pub struct Service(UnixStream);

impl Service {
    pub fn order(&self, order: Order) -> io::Result<()> {
        say(&self.0, &order)
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // Ends the thread that listens.
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

type Joined = (Service, Receiver<News>);

/// The service, if it runs.
pub fn join(place: &Place) -> io::Result<Option<Joined>> {
    match UnixStream::connect(place.socket()?) {
        Ok(stream) => listen(stream).map(Some),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// The service, which starts if it does not run. That turns the Virtual sources
/// on.
pub fn start(place: &Place) -> io::Result<Joined> {
    if let Some(joined) = join(place)? {
        return Ok(joined);
    }
    let (ours, theirs) = UnixStream::pair()?;
    // This path works even after an update has replaced the program.
    let mut command = Command::new("/proc/self/exe");
    command.arg0("oxicaster").arg(MIX);
    if let Place::Private(socket) = place {
        command.arg(socket);
    }
    let mut service = command
        // Its first connection: this way it can say why it does not start.
        .stdin(OwnedFd::from(theirs))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .current_dir("/")
        // Ctrl-C in a terminal is not for it.
        .process_group(0)
        .spawn()?;
    thread::spawn(move || service.wait());
    listen(ours)
}

/// Listens on a thread of its own until the service or `Service` is gone.
fn listen(stream: UnixStream) -> io::Result<Joined> {
    stream.set_write_timeout(Some(PATIENCE))?;
    let service = Service(stream.try_clone()?);
    let (sender, news) = async_channel::unbounded();
    thread::spawn(move || {
        for heard in hear(stream) {
            let heard = match heard {
                Ok(News::Hello { version: VERSION }) => continue,
                Ok(News::Hello { .. }) | Err(_) => Err(()),
                Ok(news) => Ok(news),
            };
            let is_last = heard.is_err();
            let news = heard.unwrap_or_else(|()| {
                News::Failed("the running service is of another version of oxicaster".into())
            });
            if sender.send_blocking(news).is_err() || is_last {
                return;
            }
        }
    });
    Ok((service, news))
}

/// Writes a file that is either the old or the new one, whatever happens.
fn replace(path: &std::path::Path, bytes: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let next = path.with_added_extension("new");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&next)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(next, path)
}
