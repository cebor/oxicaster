//! The Streamer X on USB: find it, open a session, receive its reports, change
//! its settings.
//!
//! Nothing else can be sent than the two constants of the handshake and a
//! `Write`, which only `settings` can make. Keep it that way: other bytes on
//! report 1 start a firmware flash or update mode (rodey bc3e70a,
//! `docs/PROTOCOL.md`, seen on a RØDECaster Pro II).

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};

use crate::settings::{Group, Write as Change};

/// The groups of settings Felix has approved for the real device. Add one only
/// on his word.
const APPROVED: &[Group] = &[
    Group::MixLevels,
    Group::Gain,
    Group::Effects,
    Group::Selection,
    Group::Input,
    Group::Pads,
    Group::ClearPads,
];

const VENDOR: &str = "000019F7";
const STREAMER_X: &str = "00000038";
/// Source: CasterManager c01b150, `device_monitor.py`; unconfirmed.
const STREAMER_X_MULTITRACK: &str = "00000055";
const CONTROL_INTERFACE: &str = "06";

/// The `bcdDevice` of the release on which the positions of the mix levels were
/// confirmed (`docs/adr/0001-write-mix-levels-by-position.md`).
const KNOWN_RELEASE: &str = "0121";

/// The report descriptor of the control interface, read from a Streamer X
/// (bcdDevice 0x0121): vendor page 0xFF00, reports 1 out and 2 in with 63
/// bytes, 3 out and 4 in with 255 bytes.
const DESCRIPTOR: [u8; 46] = [
    0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x75, 0x08, 0x15, 0x00, 0x25, 0xff, 0x09, 0x02, 0x85,
    0x01, 0x95, 0x3f, 0x91, 0x02, 0x09, 0x03, 0x85, 0x02, 0x95, 0x3f, 0x81, 0x02, 0x09, 0x04, 0x85,
    0x03, 0x95, 0xff, 0x91, 0x02, 0x09, 0x05, 0x85, 0x04, 0x95, 0xff, 0x81, 0x02, 0xc0,
];

/// Report 1: `N`, normal mode. Source: rodey bc3e70a and OpenStentor d3a26ac
/// on a Pro II, CasterManager c01b150 on a Streamer X; confirmed by our own
/// dumps and the recording of the RØDECaster App, both of 2026-12-23. A Pro II
/// answers with its name, our Streamer X never did.
const HELLO: [u8; 64] = {
    let mut report = [0; 64];
    report[0] = 0x01;
    report[1] = 0x4E;
    report
};

/// Report 3: the framed message that opens the session. Same sources.
const OPEN_SESSION: [u8; 256] = {
    let mut report = [0; 256];
    report[0] = 0x03;
    report[1] = 4;
    report[5] = 0xAD;
    report[6] = 0x10;
    report[7] = 0xA7;
    report[8] = 0xB0;
    report
};

/// The rule the packages install.
const UDEV_RULE: &str = include_str!("../packaging/70-oxicaster.rules");

/// The environment variable that keeps oxicaster away from the real device. The
/// tests set it, so that no mistake in a test or in the app can reach it.
const NO_USB: &str = "OXICASTER_NO_USB";

/// Where the reports come from.
#[derive(Clone, Debug)]
pub enum Source {
    Usb,
    /// A recording of input reports, or a socket with a simulated device behind it.
    Simulated(PathBuf),
}

#[derive(Debug)]
pub enum OpenError {
    NotConnected,
    Multitrack,
    /// The interface is not the one the protocol notes describe.
    UnknownInterface,
    NoAccess(PathBuf),
    /// Another device took its place while it was opened.
    Replaced,
    /// `NO_USB` is set.
    SwitchedOff,
    Io(io::Error),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotConnected => f.write_str("No Streamer X found. Is it plugged in?"),
            Self::Multitrack => f.write_str(
                "The Streamer X is in multitrack mode, which oxicaster does not support. \
                 Switch it back to stereo mode.",
            ),
            Self::UnknownInterface => f.write_str(
                "The control interface of this Streamer X is not the known one. \
                 Nothing was sent to it.",
            ),
            Self::NoAccess(node) => write!(
                f,
                "No access to {}. Put this line into /etc/udev/rules.d/70-oxicaster.rules, \
                 run `sudo udevadm control --reload`, then unplug the device and plug it in \
                 again:\n{}",
                node.display(),
                UDEV_RULE.trim_end()
            ),
            Self::Replaced => {
                f.write_str("The device changed while it was opened. Nothing was sent to it.")
            }
            Self::SwitchedOff => write!(f, "{NO_USB} is set, so the device stays closed."),
            Self::Io(e) => write!(f, "Cannot open the device: {e}"),
        }
    }
}

/// The control interface of a plugged in Streamer X.
#[derive(Debug, PartialEq)]
struct Found {
    node: PathBuf,
    /// The kernel's name for this plug, such as `0003:19F7:0038.000D`; never used twice.
    plug: PathBuf,
}

fn find() -> Result<Found, OpenError> {
    let mut problem = OpenError::NotConnected;
    for entry in fs::read_dir("/sys/class/hidraw")
        .map_err(OpenError::Io)?
        .flatten()
    {
        let Ok(plug) = fs::canonicalize(entry.path().join("device")) else {
            continue;
        };
        let Ok(uevent) = fs::read_to_string(plug.join("uevent")) else {
            continue;
        };
        let Some((VENDOR, product)) = uevent
            .lines()
            .find_map(|line| line.strip_prefix("HID_ID=0003:"))
            .and_then(|ids| ids.split_once(':'))
        else {
            continue;
        };
        if product == STREAMER_X_MULTITRACK {
            problem = OpenError::Multitrack;
        }
        if product != STREAMER_X || interface(&plug).as_deref() != Some(CONTROL_INTERFACE) {
            continue;
        }
        if fs::read(plug.join("report_descriptor")).ok().as_deref() != Some(&DESCRIPTOR) {
            problem = OpenError::UnknownInterface;
            continue;
        }
        return Ok(Found {
            node: Path::new("/dev").join(entry.file_name()),
            plug,
        });
    }
    Err(problem)
}

/// The number of the USB interface a HID device belongs to.
fn interface(plug: &Path) -> Option<String> {
    let number = fs::read_to_string(plug.parent()?.join("bInterfaceNumber")).ok()?;
    Some(number.trim().to_owned())
}

/// The `bcdDevice` of the USB device a HID device belongs to.
fn release(plug: &Path) -> Option<String> {
    let release = fs::read_to_string(plug.parent()?.parent()?.join("bcdDevice")).ok()?;
    Some(release.trim().to_owned())
}

/// A device with an open session.
pub struct Device {
    link: Link,
    is_known_release: bool,
}

/// Which settings may be changed.
#[derive(Clone, Debug, Default)]
pub struct Access {
    pub groups: Vec<Group>,
    /// The mix levels are approved, but not for the firmware of this device.
    pub unknown_release: bool,
}

/// The way to change settings of a device while another thread reads it.
pub struct Writer {
    link: Link,
    access: Access,
}

impl Writer {
    pub fn access(&self) -> &Access {
        &self.access
    }

    /// Changes one setting. The device does not confirm it. After an error,
    /// nothing is known about its value; it is not sent again.
    pub fn change(&mut self, change: &Change) -> io::Result<()> {
        if !self.access.groups.contains(&change.group()) {
            return Err(io::Error::other("this setting is not approved"));
        }
        match &mut self.link {
            Link::Hidraw(file) => send(file, change.report()),
            Link::Socket(socket) => send(socket, change.report()),
            Link::Recording(_) => Ok(()),
        }
    }

    /// Makes the device send its whole state again, with the handshake that every
    /// session starts with.
    pub fn ask_for_state(&mut self) -> io::Result<()> {
        match &mut self.link {
            Link::Hidraw(file) => shake_hands(file),
            Link::Socket(socket) => shake_hands(socket),
            // The reading thread shares the position in the file.
            Link::Recording(file) => file.rewind(),
        }
    }
}

enum Link {
    Hidraw(File),
    Socket(UnixStream),
    Recording(File),
}

impl Device {
    /// Opens the device and sends the handshake. It answers at once: read
    /// immediately and without pause.
    pub fn open(source: &Source) -> Result<Self, OpenError> {
        let (mut link, is_known_release) = match source {
            Source::Usb => {
                let (file, is_known_release) = open_usb()?;
                (Link::Hidraw(file), is_known_release)
            }
            Source::Simulated(path) => (open_simulated(path).map_err(OpenError::Io)?, true),
        };
        let sent = match &mut link {
            Link::Hidraw(file) => shake_hands(file),
            Link::Socket(socket) => shake_hands(socket),
            Link::Recording(_) => Ok(()),
        };
        sent.map_err(OpenError::Io)?;
        Ok(Self {
            link,
            is_known_release,
        })
    }

    pub fn writer(&self) -> io::Result<Writer> {
        let (link, approved) = match &self.link {
            Link::Hidraw(file) => (Link::Hidraw(file.try_clone()?), APPROVED),
            Link::Socket(socket) => (Link::Socket(socket.try_clone()?), Group::ALL.as_slice()),
            Link::Recording(file) => (Link::Recording(file.try_clone()?), Group::ALL.as_slice()),
        };
        let is_usable = |group: &Group| self.is_known_release || *group != Group::MixLevels;
        Ok(Writer {
            link,
            access: Access {
                groups: approved.iter().copied().filter(is_usable).collect(),
                unknown_release: !approved.iter().all(is_usable),
            },
        })
    }

    /// The next input report, its id first. `None` when none came in time.
    pub fn receive(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        match &mut self.link {
            Link::Hidraw(file) => {
                if !readable(&*file, timeout)? {
                    return Ok(None);
                }
                // hidraw returns one whole report per read.
                let mut report = vec![0; 256];
                let len = file.read(&mut report)?;
                report.truncate(len);
                Ok(Some(report))
            }
            Link::Socket(socket) => {
                if !readable(&*socket, timeout)? {
                    return Ok(None);
                }
                read_report(socket)?
                    .map(Some)
                    .ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
            }
            Link::Recording(file) => {
                let report = read_report(file)?;
                if report.is_none() {
                    // A device that has nothing more to say.
                    std::thread::sleep(timeout);
                }
                Ok(report)
            }
        }
    }
}

/// Whether a read or write failed because the device is gone.
pub fn is_unplugged(e: &io::Error) -> bool {
    const EIO: i32 = 5;
    const ENODEV: i32 = 19;
    matches!(
        e.kind(),
        io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset
    ) || matches!(e.raw_os_error(), Some(EIO | ENODEV))
}

/// The device, and whether its release is the known one.
fn open_usb() -> Result<(File, bool), OpenError> {
    if std::env::var_os(NO_USB).is_some() {
        return Err(OpenError::SwitchedOff);
    }
    let found = find()?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&found.node)
        .map_err(|e| match e.kind() {
            io::ErrorKind::PermissionDenied => OpenError::NoAccess(found.node.clone()),
            io::ErrorKind::NotFound => OpenError::NotConnected,
            _ => OpenError::Io(e),
        })?;
    if find()? != found {
        return Err(OpenError::Replaced);
    }
    keep_open(&file).map_err(OpenError::Io)?;
    let is_known_release = release(&found.plug).as_deref() == Some(KNOWN_RELEASE);
    Ok((file, is_known_release))
}

/// The command of the process that `keep_open` starts. Not for users.
pub const HOLD: &str = "hold";

/// Keeps the device open after oxicaster has ended, however it ends, until the
/// device is unplugged. The kernel fetches the reports of a device only while it
/// is open, and the Streamer X freezes when nobody fetches them (`SPEC.md` 3.6).
fn keep_open(device: &File) -> io::Result<()> {
    // The process shares the lock, so an earlier one still holds it.
    match device.try_lock() {
        Ok(()) => {}
        Err(fs::TryLockError::WouldBlock) => return Ok(()),
        Err(fs::TryLockError::Error(e)) => return Err(e),
    }
    // This path works even after an update has replaced the program.
    let mut holder = Command::new("/proc/self/exe")
        .arg0("oxicaster")
        .arg(HOLD)
        .stdin(device.try_clone()?)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .current_dir("/")
        // Ctrl-C in a terminal is not for it.
        .process_group(0)
        .spawn()?;
    thread::spawn(move || holder.wait());
    Ok(())
}

/// Waits until the device at the standard input is gone. Reads nothing: it would
/// take the reports away from the session, and the kernel drops what is too much.
pub fn hold() -> io::Result<()> {
    let device = io::stdin();
    loop {
        // Without any flag, only the end of the device counts.
        match poll(&mut [PollFd::new(&device, PollFlags::empty())], None) {
            Ok(_) => return Ok(()),
            Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
    }
}

fn open_simulated(path: &Path) -> io::Result<Link> {
    Ok(if fs::metadata(path)?.file_type().is_socket() {
        Link::Socket(UnixStream::connect(path)?)
    } else {
        Link::Recording(File::open(path)?)
    })
}

fn shake_hands(link: &mut impl Write) -> io::Result<()> {
    send(link, &HELLO)?;
    send(link, &OPEN_SESSION)
}

/// Sends one whole report. Never the rest of one: its first byte would count as
/// an id.
fn send(link: &mut impl Write, report: &[u8]) -> io::Result<()> {
    if link.write(report)? != report.len() {
        return Err(io::Error::other("the device took only a part of a report"));
    }
    Ok(())
}

fn readable(link: &impl AsFd, timeout: Duration) -> io::Result<bool> {
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let left = Timespec::try_from(left).map_err(io::Error::other)?;
        match poll(&mut [PollFd::new(link, PollFlags::IN)], Some(&left)) {
            Ok(ready) => return Ok(ready > 0),
            Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
    }
}

/// One report of a byte stream; `None` at its end.
fn read_report(stream: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut id = [0];
    if stream.read(&mut id)? == 0 {
        return Ok(None);
    }
    let size = match id[0] {
        2 => 64,
        4 => 256,
        other => return Err(io::Error::other(format!("not a recording: report {other}"))),
    };
    let mut report = vec![0; size];
    report[0] = id[0];
    stream.read_exact(&mut report[1..])?;
    Ok(Some(report))
}
