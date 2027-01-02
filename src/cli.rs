//! The command line, and the `dump` command.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::app;
use crate::device::Source;
use crate::mix;
use crate::session::Session;
use crate::sound::Feed;
use crate::storage::Place;
use crate::updates;

pub const USAGE: &str = "\
usage: oxicaster [--simulate PATH [--sound FILE] [--pipewire SOCKET]
                 [--storage DIR] [--updates URL]]
       oxicaster dump [--raw FILE] [--simulate PATH]

Without a command, the app starts. `dump` prints the state tree of the
Streamer X as JSON.

  --raw FILE       also save the raw reports to a new file
  --simulate PATH  use saved reports, or a socket with a simulated device,
                   instead of the Streamer X
  --sound FILE     take the sound for the live displays from a file: stereo,
                   48 kHz, 32-bit little-endian float, without a header
  --pipewire SOCKET
                   use the PipeWire with this socket instead of none, for the
                   Virtual sources and, without --sound, the live displays
  --storage DIR    use a directory as the drive with the sounds of the pads; it
                   needs a directory `pads`
  --updates URL    look for updates at this URL instead of nowhere";

pub enum Command {
    App(app::Options),
    Dump {
        source: Source,
        raw: Option<PathBuf>,
    },
    Help,
}

pub fn parse(args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let mut args = args.peekable();
    let dump = args.next_if(|arg| arg == "dump").is_some();
    let mut simulate = None;
    let mut raw = None;
    let mut sound = None;
    let mut pipewire = None;
    let mut storage = None;
    let mut updates = None;
    while let Some(arg) = args.next() {
        let mut path = || {
            args.next()
                .map(PathBuf::from)
                .ok_or_else(|| format!("{} needs a value", arg.display()))
        };
        match arg.to_str() {
            Some("--help" | "-h") => return Ok(Command::Help),
            Some("--simulate") => simulate = Some(path()?),
            Some("--raw") if dump => raw = Some(path()?),
            Some("--sound") if !dump => sound = Some(path()?),
            Some("--pipewire") if !dump => pipewire = Some(path()?),
            Some("--storage") if !dump => storage = Some(path()?),
            Some("--updates") if !dump => updates = Some(path()?),
            _ => return Err(format!("unknown argument {}", arg.display())),
        }
    }
    if sound.is_some() && simulate.is_none() {
        return Err("--sound needs --simulate".into());
    }
    if pipewire.is_some() && simulate.is_none() {
        return Err("--pipewire needs --simulate".into());
    }
    if storage.is_some() && simulate.is_none() {
        return Err("--storage needs --simulate".into());
    }
    if updates.is_some() && simulate.is_none() {
        return Err("--updates needs --simulate".into());
    }
    // PipeWire's tools take a relative path for a name beside the user's own socket.
    let pipewire = pipewire
        .map(std::path::absolute)
        .transpose()
        .map_err(|e| format!("--pipewire: {e}"))?;
    let mix = match (&simulate, &pipewire) {
        (None, _) => Some(mix::Place::User),
        (Some(_), socket) => socket.clone().map(mix::Place::Private),
    };
    // The real sound belongs to the real device.
    let sound = match (&simulate, sound) {
        (None, _) => Some(Feed::StreamerX(None)),
        (Some(_), Some(file)) => Some(Feed::File(file)),
        (Some(_), None) => pipewire.map(|socket| Feed::StreamerX(Some(socket))),
    };
    let storage = match (&simulate, storage) {
        (None, _) => Place::Usb,
        (Some(_), Some(directory)) => Place::Directory(directory),
        (Some(_), None) => Place::None,
    };
    let updates = match (&simulate, updates) {
        (None, _) => Some(updates::Feed::GitHub),
        (Some(_), url) => url.map(|url| updates::Feed::At(url.display().to_string())),
    };
    let source = simulate.map_or(Source::Usb, Source::Simulated);
    Ok(if dump {
        Command::Dump { source, raw }
    } else {
        Command::App(app::Options {
            source,
            sound,
            storage,
            mix,
            updates,
        })
    })
}

pub fn dump(source: &Source, raw: Option<&Path>) -> Result<(), String> {
    let file = raw
        .map(|path| {
            File::create_new(path).map_err(|e| format!("Cannot create {}: {e}", path.display()))
        })
        .transpose()?;
    let mut session = Session::open(source, file).map_err(|e| {
        // Nothing was recorded; the next attempt may use the name again.
        if let Some(path) = raw {
            let _ = fs::remove_file(path);
        }
        e.to_string()
    })?;
    let dump = session.dump().map_err(|e| e.to_string())?;
    let mut out = io::stdout().lock();
    serde_json::to_writer_pretty(&mut out, &dump)
        .map_err(io::Error::from)
        .and_then(|()| writeln!(out))
        .map_err(|e| format!("Cannot print the dump: {e}"))
}
