//! Virtual sources and the Monitor, mixed by PipeWire. A service of its own process looks
//! after them, so that they outlive the window (`docs/adr/0004-mix-in-a-service-that-never-opens-the-device.md`).
//! Here is what the app and the service say to each other.

mod graph;
pub mod guard;
mod levels;
pub mod login;
mod programs;
mod saved;
pub mod service;

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, File};
use std::io::{self, BufRead, BufReader, Read, Write};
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

use crate::backup;
use graph::{Graph, Ground};
pub use saved::Saved;

/// The command of the process that `start` starts, which starts the service and starts it
/// again after a crash. Not for users.
pub const MIX: &str = "mix";

/// The command of the service itself. Not for users.
pub const WORK: &str = "mix-work";

/// Changes whenever an app and a service with different ones would not
/// understand each other.
const VERSION: u32 = 9;

/// The key of the Virtual source that is the default output. It always exists.
pub const SYSTEM: &str = "system";

/// The key of the Monitor among the levels. No Virtual source has it.
pub const MONITOR: &str = "monitor";

/// How many Virtual sources there can be, with System.
pub const MOST: usize = 6;

/// A side that takes nothing for this long is stuck. It must not stop the other.
const PATIENCE: Duration = Duration::from_millis(500);

/// How long a service may take to make room for another one.
const REPLACING: Duration = Duration::from_secs(5);

/// How long a service may take to say `Hello`. It may have to wait for another one first.
const GREETING: Duration = Duration::from_secs(10);

pub const STILL_RUNNING: &str = "another service of oxicaster is still running";

/// The PipeWire that is mixed in.
#[derive(Clone)]
pub enum Place {
    User,
    /// Another one, by its socket, for a simulated device.
    Private(PathBuf),
}

/// What can be turned on and off by itself.
#[derive(Clone, Copy, PartialEq)]
pub enum Switched {
    VirtualSources,
    Monitor,
}

impl Switched {
    pub const ALL: [Self; 2] = [Self::VirtualSources, Self::Monitor];

    pub fn other(self) -> Self {
        match self {
            Self::VirtualSources => Self::Monitor,
            Self::Monitor => Self::VirtualSources,
        }
    }
}

impl From<Option<PathBuf>> for Place {
    /// From the argument of the service, which is only there for another PipeWire.
    fn from(socket: Option<PathBuf>) -> Self {
        socket.map_or(Self::User, Self::Private)
    }
}

impl Place {
    /// This program, to do something for this PipeWire. The path works even after an update
    /// has replaced the program.
    fn command(&self, what: &str) -> Command {
        let mut command = Command::new("/proc/self/exe");
        command.arg0("oxicaster").arg(what);
        if let Self::Private(socket) = self {
            command.arg(socket);
        }
        command
    }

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

    /// Where it is remembered what belongs to this PipeWire.
    fn settings(&self) -> io::Result<PathBuf> {
        backup::folder(matches!(self, Self::User))
            .ok_or_else(|| io::Error::other("neither XDG_STATE_HOME nor HOME is set"))
    }

    fn socket(&self) -> io::Result<PathBuf> {
        Ok(self.directory()?.join("mix"))
    }

    /// Who runs the service holds the lock on this file. It goes with the process,
    /// however that ends.
    fn lock(&self) -> io::Result<File> {
        File::create(self.directory()?.join("lock"))
    }

    /// Where it is written why the service has given up.
    fn reason(&self) -> io::Result<PathBuf> {
        Ok(self.directory()?.join("reason"))
    }

    /// The way to the service, if it can be reached now.
    fn connect(&self) -> io::Result<Option<UnixStream>> {
        match UnixStream::connect(self.socket()?) {
            Ok(stream) => Ok(Some(stream)),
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
}

/// How loud a Virtual source is.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Level {
    /// Where its fader stands, from 0 to 1, which is the original loudness. The
    /// volume controls of the desktops show the same number.
    pub position: f64,
    pub is_muted: bool,
}

/// A sound card the Monitor can play on.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Card {
    /// Tells it from the others, also when it was unplugged meanwhile.
    pub key: String,
    pub name: String,
}

/// The stream mix on another sound card.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Monitor {
    pub is_on: bool,
    /// `None` until the user has chosen one.
    pub card: Option<Card>,
    pub level: Level,
    /// Whether the user was warned of feedback.
    pub is_warned: bool,
}

impl Default for Monitor {
    fn default() -> Self {
        Self {
            is_on: false,
            card: None,
            // Speakers that begin loud could feed back at once.
            level: Level {
                position: 0.5,
                is_muted: false,
            },
            is_warned: false,
        }
    }
}

/// What the Monitor waits for.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Missing {
    /// The chosen sound card. None may be chosen yet.
    Card,
    StreamerX,
}

/// Where the sound of the Virtual sources comes out.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum Outlet {
    #[default]
    Nowhere,
    StreamerX,
    /// Another sound card, by its name for people, while the Streamer X is gone.
    Card(String),
}

impl Outlet {
    pub fn is_heard(&self) -> bool {
        *self != Self::Nowhere
    }
}

/// The picture of a Virtual source.
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Icon {
    Gamepad,
    Speech,
    Note,
    Globe,
    Bell,
    Wave,
    #[default]
    Computer,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct VirtualSource {
    /// Tells it from the others and never changes.
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub icon: Icon,
    pub level: Level,
}

/// The Virtual sources there are at first, as loud as without oxicaster.
pub fn first_sources() -> Vec<VirtualSource> {
    [
        ("game", "Game", Icon::Gamepad),
        ("chat", "Chat", Icon::Speech),
        ("music", "Music", Icon::Note),
        (SYSTEM, "System", Icon::Computer),
    ]
    .map(|(key, name, icon)| VirtualSource::new(key.into(), name.into(), icon))
    .into()
}

impl VirtualSource {
    /// As loud as without oxicaster.
    fn new(key: String, name: String, icon: Icon) -> Self {
        Self {
            key,
            name,
            icon,
            level: Level {
                position: 1.0,
                is_muted: false,
            },
        }
    }
}

/// The name as it is used, or why it cannot be. `key` is that of the Virtual
/// source it is for, unless that is a new one.
pub fn check_name(
    sources: &[VirtualSource],
    key: Option<&str>,
    typed: &str,
) -> Result<String, String> {
    let name = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err("It needs a name.".into());
    }
    let is_same = |source: &&VirtualSource| {
        Some(source.key.as_str()) != key && source.name.to_lowercase() == name.to_lowercase()
    };
    match sources.iter().find(is_same) {
        Some(other) => Err(format!("There is {} already.", other.name)),
        None => Ok(name),
    }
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
    /// Whether the Virtual sources are on.
    pub is_on: bool,
    pub sources: Vec<VirtualSource>,
    pub programs: Vec<Program>,
    pub outlet: Outlet,
    /// Whether the user chose another default output meanwhile.
    pub is_replaced: bool,
    pub monitor: Monitor,
    /// What keeps the Monitor silent while it is on.
    pub missing: Option<Missing>,
    /// How the sound card of the Monitor is set itself, in the settings of the system.
    /// `None` while the Monitor is off, or when it is not known.
    pub card_level: Option<Level>,
    /// Why the last changes are not saved.
    pub unsaved: Option<String>,
}

/// What the Virtual sources and the Monitor sound like now, for the displays.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    /// The peaks after fader and mute in whole dBFS, by the keys. One that is not
    /// known is missing.
    pub levels: BTreeMap<String, f32>,
    /// Whether all of them together are cut off at the Streamer X.
    pub is_too_loud: bool,
}

/// What an app hears from the service.
#[derive(Serialize, Deserialize)]
pub enum News {
    /// The first of all that the service says. Every version says it in this form.
    Hello {
        version: u32,
    },
    State(State),
    /// Only for who watches.
    Sound(Sound),
    /// The Virtual sources could not be turned on, or not stay on.
    Refused(String),
    /// It ends, as it was told to.
    Stopped,
    /// It ends because an app of another version has one of its own.
    Replaced,
    /// It is of another version. This side finds it out.
    #[serde(skip)]
    Foreign,
    /// There is none. The guard says it, or this side finds it out.
    Failed(String),
}

/// What the app wants. A Virtual source is named by its key, and for its level the
/// Monitor too.
#[derive(Clone, Serialize, Deserialize)]
pub enum Order {
    /// Turns the Virtual sources on or off.
    Turn(bool),
    TurnMonitor(bool),
    /// Where the Monitor shall play.
    Choose(Card),
    Slide(String, f64),
    Mute(String, bool),
    Rename(String, String),
    Draw(String, Icon),
    Add {
        name: String,
        icon: Icon,
    },
    /// Its programs go to System.
    Remove(String),
    /// Puts a program, by its key, into a Virtual source.
    Assign {
        program: String,
        place: String,
    },
    /// Whether this app shows what they sound like.
    Watch(bool),
    /// Makes room for a service of another version. Every version says it in this form, and
    /// skips what it does not understand before it.
    End,
}

fn say(mut to: &UnixStream, what: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(what)?;
    line.push(b'\n');
    to.write_all(&line)
}

/// Everything that arrives until the other side is gone. What is not understood
/// is an error.
fn hear<T: DeserializeOwned>(from: impl Read) -> impl Iterator<Item = io::Result<T>> {
    BufReader::new(from)
        .lines()
        .map(|line| Ok(serde_json::from_str(&line?)?))
}

/// The way to a running service.
pub struct Service(UnixStream);

impl Service {
    pub fn order(&self, order: &Order) -> io::Result<()> {
        say(&self.0, order)
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // Ends the thread that listens.
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

pub type Joined = (Service, Receiver<News>);

/// The service, if it runs.
pub fn join(place: &Place) -> io::Result<Option<Joined>> {
    place.connect()?.map(listen).transpose()
}

/// What is known about the service.
pub enum Next {
    Joined(Joined),
    /// It is about to start.
    Soon,
    /// There is none. After one that is gone without a word, this is why.
    Never(String),
}

pub fn look(place: &Place) -> io::Result<Next> {
    if let Some(joined) = join(place)? {
        return Ok(Next::Joined(joined));
    }
    if place.lock()?.try_lock().is_err() {
        return Ok(Next::Soon);
    }
    // Written before the lock was gone.
    let why = fs::read_to_string(place.reason()?);
    Ok(Next::Never(
        why.unwrap_or_else(|_| "the service ended".into()),
    ))
}

/// Starts the service, which waits for one that is about to end. If all was off, it waits
/// for an order to turn something on.
pub fn start(place: &Place) -> io::Result<Joined> {
    let (ours, theirs) = UnixStream::pair()?;
    let mut service = place
        .command(MIX)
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
    stream.set_read_timeout(Some(GREETING))?;
    let service = Service(stream.try_clone()?);
    let (sender, news) = async_channel::unbounded();
    thread::spawn(move || {
        let mut is_foreign = false;
        for heard in hear(&stream) {
            let news = match heard {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    let why = if is_foreign {
                        STILL_RUNNING
                    } else {
                        "the service does not answer"
                    };
                    // Fails only when nobody listens.
                    let _ = sender.send_blocking(News::Failed(why.into()));
                    return;
                }
                // Nothing else it says can be understood. Only its end counts.
                _ if is_foreign => continue,
                Ok(News::Hello { version: VERSION }) => {
                    // From now on it speaks only when there is something new.
                    if stream.set_read_timeout(None).is_err() {
                        return;
                    }
                    continue;
                }
                Ok(News::Hello { .. }) => {
                    is_foreign = true;
                    // Fails only for a wrong time.
                    let _ = stream.set_read_timeout(Some(REPLACING));
                    News::Foreign
                }
                Ok(news) => news,
                // It is gone, or says nothing that makes sense.
                Err(_) => return,
            };
            if sender.send_blocking(news).is_err() {
                return;
            }
        }
    });
    Ok((service, news))
}

/// Tells which sound cards the Monitor can play on, whenever that changes, until the
/// receiver is dropped. The service need not run.
pub fn watch_cards(place: &Place) -> Receiver<Result<Vec<Card>, String>> {
    /// How long it takes to notice that nobody listens any more.
    const PAUSE: Duration = Duration::from_millis(500);
    let place = place.clone();
    let (sender, cards) = async_channel::unbounded();
    thread::spawn(move || {
        let watch = |ground: &Ground| {
            let mut graph = Graph::open(ground, &place)?;
            let mut told = None;
            while !sender.is_closed() {
                graph.turn(Some(PAUSE))?;
                // Before that, some may be missing.
                let now = graph.knows_default().then(|| graph.cards());
                if now.is_some() && now != told {
                    told.clone_from(&now);
                    // Fails only when nobody listens.
                    let _ = sender.send_blocking(Ok(now.unwrap_or_default()));
                }
            }
            Ok(())
        };
        let ground = match Ground::new() {
            Ok(ground) => ground,
            Err(why) => {
                // Fails only when nobody listens.
                let _ = sender.send_blocking(Err(why));
                return;
            }
        };
        // PipeWire may be there again a moment later.
        while let Err(why) = watch(&ground) {
            if sender.send_blocking(Err(why)).is_err() {
                return;
            }
            thread::sleep(PAUSE);
        }
    });
    cards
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_belongs_to_one_virtual_source() {
        let sources = first_sources();
        let check = |key, typed| check_name(&sources, key, typed);
        assert_eq!(check(None, "  Web \t radio ").as_deref(), Ok("Web radio"));
        assert!(check(None, "  ").is_err());
        assert_eq!(check(None, "chat ").unwrap_err(), "There is Chat already.");
        assert!(check(Some("game"), "SYSTEM").is_err());
        // Its own name in other letters.
        assert_eq!(check(Some("chat"), "CHAT").as_deref(), Ok("CHAT"));
    }
}
