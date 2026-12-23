//! The Streamer X on USB: find it, open a session, receive its reports.
//!
//! Nothing else can be sent than the two constants of the handshake. Keep it
//! that way: other bytes on report 1 start a firmware flash or update mode
//! (rodey bc3e70a, `docs/PROTOCOL.md`, seen on a RØDECaster Pro II).

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};

const VENDOR: &str = "000019F7";
const STREAMER_X: &str = "00000038";
/// Source: CasterManager c01b150, `device_monitor.py`; unconfirmed.
const STREAMER_X_MULTITRACK: &str = "00000055";
const CONTROL_INTERFACE: &str = "06";

/// The report descriptor of the control interface, read from a Streamer X
/// (bcdDevice 0x0121): vendor page 0xFF00, reports 1 out and 2 in with 63
/// bytes, 3 out and 4 in with 255 bytes.
const DESCRIPTOR: [u8; 46] = [
    0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x75, 0x08, 0x15, 0x00, 0x25, 0xff, 0x09, 0x02, 0x85,
    0x01, 0x95, 0x3f, 0x91, 0x02, 0x09, 0x03, 0x85, 0x02, 0x95, 0x3f, 0x81, 0x02, 0x09, 0x04, 0x85,
    0x03, 0x95, 0xff, 0x91, 0x02, 0x09, 0x05, 0x85, 0x04, 0x95, 0xff, 0x81, 0x02, 0xc0,
];

/// Report 1: `N`, normal mode. The device answers with its name. Source:
/// rodey bc3e70a and OpenStentor d3a26ac on a Pro II, CasterManager c01b150
/// on a Streamer X; not confirmed by a dump of our own yet.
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

const UDEV_RULE: &str = r#"KERNEL=="hidraw*", SUBSYSTEM=="hidraw", ATTRS{idVendor}=="19f7", ATTRS{idProduct}=="0038", TAG+="uaccess""#;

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
                 again:\n{UDEV_RULE}",
                node.display()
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

/// A device with an open session.
pub struct Device(Link);

enum Link {
    Hidraw(File),
    Socket(UnixStream),
    Recording(File),
}

impl Device {
    /// Opens the device and sends the handshake. It answers at once: read
    /// immediately and without pause.
    pub fn open(source: &Source) -> Result<Self, OpenError> {
        let mut link = match source {
            Source::Usb => Link::Hidraw(open_usb()?),
            Source::Simulated(path) => open_simulated(path).map_err(OpenError::Io)?,
        };
        let sent = match &mut link {
            Link::Hidraw(file) => shake_hands(file),
            Link::Socket(socket) => shake_hands(socket),
            Link::Recording(_) => Ok(()),
        };
        sent.map_err(OpenError::Io)?;
        Ok(Self(link))
    }

    /// The next input report, its id first. `None` when none came in time.
    pub fn receive(&mut self, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        match &mut self.0 {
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

fn open_usb() -> Result<File, OpenError> {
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
    Ok(file)
}

fn open_simulated(path: &Path) -> io::Result<Link> {
    Ok(if fs::metadata(path)?.file_type().is_socket() {
        Link::Socket(UnixStream::connect(path)?)
    } else {
        Link::Recording(File::open(path)?)
    })
}

fn shake_hands(link: &mut impl Write) -> io::Result<()> {
    for report in [HELLO.as_slice(), &OPEN_SESSION] {
        // Never send the rest of a report: its first byte would count as an id.
        if link.write(report)? != report.len() {
            return Err(io::Error::other("the device took only a part of a report"));
        }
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
