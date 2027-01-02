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
    Group::MakePads,
    Group::Sounds,
];

const VENDOR: &str = "000019F7";
const STREAMER_X: &str = "00000038";
/// Source: CasterManager c01b150, `device_monitor.py`; unconfirmed.
const STREAMER_X_MULTITRACK: &str = "00000055";
/// Its video and HDMI audio, a USB device of its own (`SPEC.md`, 3.1).
const VIDEO: &str = "00000051";
const CONTROL_INTERFACE: &str = "06";

/// The `bcdDevice` of the release on which the positions of the mix levels were
/// confirmed (`docs/adr/0001-write-mix-levels-by-position.md`), and from which the
/// properties of a new pad are known.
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

/// The rule that gives the user access.
pub const UDEV_RULE: &str = include_str!("../packaging/70-oxicaster.rules");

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
    /// Only `VIDEO` is there.
    Partial,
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
            Self::Partial => f.write_str(
                "The Streamer X has not started completely. If it stays like this, pull out \
                 all of its cables, also the power supply, and plug them in again. That can \
                 take a few tries.",
            ),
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
                "No access to {}. Put these lines into /etc/udev/rules.d/70-oxicaster.rules, \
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

/// The USB device of the plugged in Streamer X, a directory in `/sys`. `None` also
/// when `NO_USB` is set.
pub fn usb_device() -> Option<PathBuf> {
    if std::env::var_os(NO_USB).is_some() {
        return None;
    }
    find().ok()?.usb_device().map(Path::to_owned)
}

/// The control interface of a plugged in Streamer X.
#[derive(Debug, PartialEq)]
struct Found {
    node: PathBuf,
    /// The kernel's name for this plug, such as `0003:19F7:0038.000D`; never used twice.
    plug: PathBuf,
    is_known_release: bool,
}

impl Found {
    /// It is above the interface, which is above the plug.
    fn usb_device(&self) -> Option<&Path> {
        self.plug.parent()?.parent()
    }
}

fn find() -> Result<Found, OpenError> {
    find_in(Path::new("/sys/class/hidraw"))
}

fn find_in(hidraw: &Path) -> Result<Found, OpenError> {
    let mut problem = OpenError::NotConnected;
    for entry in fs::read_dir(hidraw).map_err(OpenError::Io)?.flatten() {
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
        if product == VIDEO && matches!(problem, OpenError::NotConnected) {
            problem = OpenError::Partial;
        }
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
            is_known_release: release(&plug).as_deref() == Some(KNOWN_RELEASE),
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
    /// Mix levels, new pads or sounds are approved, but not for the firmware of this
    /// device.
    pub unknown_release: bool,
}

impl Access {
    fn new(approved: &[Group], is_known_release: bool) -> Self {
        let is_usable = |group: &Group| {
            let needs_known_release =
                matches!(group, Group::MixLevels | Group::MakePads | Group::Sounds);
            is_known_release || !needs_known_release
        };
        Self {
            groups: approved.iter().copied().filter(is_usable).collect(),
            unknown_release: !approved.iter().all(is_usable),
        }
    }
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
            Source::Simulated(path) => (open_simulated(path)?, true),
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
        Ok(Writer {
            link,
            access: Access::new(approved, self.is_known_release),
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
    Ok((file, found.is_known_release))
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

fn open_simulated(path: &Path) -> Result<Link, OpenError> {
    let open = || {
        Ok(if fs::metadata(path)?.file_type().is_socket() {
            Link::Socket(UnixStream::connect(path)?)
        } else {
            Link::Recording(File::open(path)?)
        })
    };
    open().map_err(|e: io::Error| match e.kind() {
        io::ErrorKind::PermissionDenied => OpenError::NoAccess(path.to_owned()),
        _ => OpenError::Io(e),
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

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::samples;
    use crate::settings::{self, Source as Channel};

    /// What the kernel shows of one HID device. `None` for a file that is missing.
    #[derive(Clone, Copy)]
    struct Hid {
        ids: &'static str,
        interface: Option<&'static str>,
        release: Option<&'static str>,
        descriptor: &'static [u8],
    }

    /// The control interface of Felix's Streamer X.
    const CONTROL: Hid = Hid {
        ids: "000019F7:00000038",
        interface: Some("06\n"),
        release: Some("0121\n"),
        descriptor: &DESCRIPTOR,
    };

    /// A directory laid out like `/sys`.
    struct Sys(PathBuf);

    impl Sys {
        fn new(hids: &[Hid]) -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("oxicaster-sys-{}-{id}", std::process::id());
            let sys = Self(std::env::temp_dir().join(name));
            fs::create_dir_all(sys.hidraw()).unwrap();
            for (i, hid) in hids.iter().enumerate() {
                let usb = sys.0.join(format!("devices/1-{i}"));
                let interface = usb.join(format!("1-{i}:1.6"));
                let plug = interface.join(format!("0003:19F7:0038.000{i}"));
                let class = sys.hidraw().join(format!("hidraw{i}"));
                fs::create_dir_all(&plug).unwrap();
                fs::create_dir_all(&class).unwrap();
                symlink(&plug, class.join("device")).unwrap();
                let uevent = format!("DRIVER=hid-generic\nHID_ID=0003:{}\n", hid.ids);
                fs::write(plug.join("uevent"), uevent).unwrap();
                fs::write(plug.join("report_descriptor"), hid.descriptor).unwrap();
                if let Some(number) = hid.interface {
                    fs::write(interface.join("bInterfaceNumber"), number).unwrap();
                }
                if let Some(release) = hid.release {
                    fs::write(usb.join("bcdDevice"), release).unwrap();
                }
            }
            sys
        }

        fn hidraw(&self) -> PathBuf {
            self.0.join("class/hidraw")
        }

        fn find(&self) -> Result<Found, OpenError> {
            find_in(&self.hidraw())
        }
    }

    impl Drop for Sys {
        fn drop(&mut self) {
            // Only a directory is left behind if this fails.
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn finds_the_control_interface_of_the_known_release() {
        // Another interface of the same device, and another device before it.
        let other = Hid {
            ids: "0000046D:0000C52B",
            ..CONTROL
        };
        let sound = Hid {
            interface: Some("05\n"),
            ..CONTROL
        };
        let found = Sys::new(&[other, sound, CONTROL]).find().unwrap();
        assert_eq!(found.node, Path::new("/dev/hidraw2"));
        assert!(found.plug.ends_with("0003:19F7:0038.0002"));
        assert!(found.usb_device().unwrap().ends_with("devices/1-2"));
        assert!(found.is_known_release);
    }

    #[test]
    fn another_or_a_missing_release_is_not_the_known_one() {
        for release in [Some("0122\n"), None] {
            let found = Sys::new(&[Hid { release, ..CONTROL }]).find().unwrap();
            assert!(!found.is_known_release, "{release:?}");
        }
    }

    #[test]
    fn everything_else_stays_closed() {
        assert!(matches!(Sys::new(&[]).find(), Err(OpenError::NotConnected)));
        let multitrack = Hid {
            ids: "000019F7:00000055",
            ..CONTROL
        };
        assert!(matches!(
            Sys::new(&[multitrack]).find(),
            Err(OpenError::Multitrack)
        ));
        let video = Hid {
            ids: "000019F7:00000051",
            interface: Some("07\n"),
            ..CONTROL
        };
        assert!(matches!(Sys::new(&[video]).find(), Err(OpenError::Partial)));
        // It says nothing beside something that says more.
        for hids in [[video, multitrack], [multitrack, video]] {
            assert!(matches!(Sys::new(&hids).find(), Err(OpenError::Multitrack)));
        }
        assert!(Sys::new(&[video, CONTROL]).find().is_ok());
        let changed = Hid {
            descriptor: &DESCRIPTOR[..45],
            ..CONTROL
        };
        assert!(matches!(
            Sys::new(&[changed]).find(),
            Err(OpenError::UnknownInterface)
        ));
        for hid in [
            Hid {
                interface: Some("05\n"),
                ..CONTROL
            },
            Hid {
                interface: None,
                ..CONTROL
            },
            // Another device of RØDE, and one of somebody else.
            Hid {
                ids: "000019F7:00000030",
                ..CONTROL
            },
            Hid {
                ids: "0000046D:00000038",
                ..CONTROL
            },
        ] {
            assert!(matches!(
                Sys::new(&[hid]).find(),
                Err(OpenError::NotConnected)
            ));
        }
    }

    #[test]
    fn an_unknown_release_locks_mix_levels_new_pads_and_sounds() {
        let known = Access::new(APPROVED, true);
        assert_eq!(known.groups, APPROVED);
        assert!(!known.unknown_release);

        let unknown = Access::new(APPROVED, false);
        let others: Vec<_> = APPROVED
            .iter()
            .copied()
            .filter(|group| ![Group::MixLevels, Group::MakePads, Group::Sounds].contains(group))
            .collect();
        assert_eq!(unknown.groups, others);
        assert!(unknown.unknown_release);

        // Nothing is lost with it.
        let access = Access::new(&[Group::Gain], false);
        assert_eq!(access.groups, [Group::Gain]);
        assert!(!access.unknown_release);
    }

    #[test]
    fn only_approved_settings_reach_the_device() {
        let tree = samples::streamer_x();
        let channels = settings::read(&tree);
        let microphone = channels
            .iter()
            .find(|channel| channel.source == Channel::Microphone)
            .and_then(|channel| channel.microphone.as_ref())
            .unwrap();
        let gain = microphone.gain.setting.slide(&tree, 55.0).unwrap();
        let (ours, mut device) = UnixStream::pair().unwrap();
        device.set_nonblocking(true).unwrap();
        let mut writer = Writer {
            link: Link::Socket(ours),
            access: Access::new(&[Group::Effects], true),
        };
        let mut received = [0; 512];
        assert!(writer.change(&gain).is_err());
        let nothing = device.read(&mut received).unwrap_err();
        assert_eq!(nothing.kind(), io::ErrorKind::WouldBlock);

        writer.access = Access::new(&[Group::Gain], true);
        writer.change(&gain).unwrap();
        let length = device.read(&mut received).unwrap();
        assert_eq!(&received[..length], gain.report());
    }
}
