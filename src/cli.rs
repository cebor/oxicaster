//! The command line, and the `dump` command.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::ser::{Serialize, SerializeMap, Serializer};

use crate::app;
use crate::device::Source;
use crate::session::{FREEZE_HINT, Session};
use crate::state::Node;

pub const USAGE: &str = "\
usage: oxicaster [--simulate PATH [--assume-confirmed]]
       oxicaster dump [--raw FILE] [--simulate PATH]

Without a command, the app starts. `dump` prints the state tree of the
Streamer X as JSON.

  --raw FILE          also save the raw reports to a new file
  --simulate PATH     use saved reports, or a socket with a simulated device,
                      instead of the Streamer X
  --assume-confirmed  show unconfirmed properties in the channel overview";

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
    let mut assume_confirmed = false;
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
            Some("--assume-confirmed") if !dump => assume_confirmed = true,
            _ => return Err(format!("unknown argument {}", arg.display())),
        }
    }
    if assume_confirmed && simulate.is_none() {
        return Err("--assume-confirmed needs --simulate".into());
    }
    let source = simulate.map_or(Source::Usb, Source::Simulated);
    Ok(if dump {
        Command::Dump { source, raw }
    } else {
        Command::App(app::Options {
            source,
            assume_confirmed,
        })
    })
}

struct Dump {
    device: Option<String>,
    state: Node,
}

impl Serialize for Dump {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("device", &self.device)?;
        map.serialize_entry("state", &self.state)?;
        map.end()
    }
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
    let dump = session.dump();
    eprintln!("{FREEZE_HINT}");
    let (device, state) = dump.map_err(|e| e.to_string())?;
    let mut out = io::stdout().lock();
    serde_json::to_writer_pretty(&mut out, &Dump { device, state })
        .map_err(io::Error::from)
        .and_then(|()| writeln!(out))
        .map_err(|e| format!("Cannot print the dump: {e}"))
}
