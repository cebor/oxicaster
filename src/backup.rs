//! Backups of all settings, made before oxicaster may change any. They contain
//! the serial number of the device, so only the user can read them. Also where
//! oxicaster keeps its files, and how it replaces one.

use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{self, BufWriter, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::device::Source;
use crate::session::Dump;

const KEPT: usize = 10;

/// Saves a dump and removes the oldest beyond the last ten.
pub fn save(dump: &Dump, source: &Source) -> Result<(), String> {
    let dir = directory(source).ok_or("neither XDG_STATE_HOME nor HOME is set")?;
    write(dump, &dir).map_err(|e| format!("{}: {e}", dir.display()))
}

/// Where the backups of this device go.
pub fn directory(source: &Source) -> Option<PathBuf> {
    folder(matches!(source, Source::Usb))
}

/// A directory of the user, by the variable that names it or its place below HOME.
pub fn base(name: &str, below_home: &str) -> Option<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    absolute(name).or_else(|| absolute("HOME").map(|home| home.join(below_home)))
}

/// Where oxicaster keeps what belongs to the real device, or to simulated ones.
pub fn folder(is_real: bool) -> Option<PathBuf> {
    let dir = base("XDG_STATE_HOME", ".local/state")?.join("oxicaster");
    Some(if is_real {
        dir
    } else {
        // Kept apart, so that they never push out a real one.
        dir.join("simulated")
    })
}

/// Writes a file that is either the old or the new one, whatever happens.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let next = path.with_added_extension("new");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&next)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(next, path)
}

fn write(dump: &Dump, dir: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    fs::set_permissions(dir, Permissions::from_mode(0o700))?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?;
    let path = dir.join(format!("dump-{:013}.json", now.as_millis()));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    let mut out = BufWriter::new(file);
    let written = serde_json::to_writer_pretty(&mut out, dump)
        .map_err(io::Error::from)
        .and_then(|()| out.flush())
        .and_then(|()| out.get_ref().sync_all());
    if let Err(e) = written {
        // Half a backup must not count as one.
        let _ = fs::remove_file(&path);
        return Err(e);
    }

    let mut backups: Vec<_> = fs::read_dir(dir)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("dump-") && name.ends_with(".json"))
        })
        .collect();
    backups.sort();
    for old in &backups[..backups.len().saturating_sub(KEPT)] {
        fs::remove_file(old)?;
    }
    Ok(())
}
