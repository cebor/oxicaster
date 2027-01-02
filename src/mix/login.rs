//! The start of the service at each login. The app looks after it, because only a program
//! that was just opened knows where it is now.

use std::env;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::thread;

use async_channel::{Receiver, Sender};

use super::{MIX, Place};
use crate::backup::{self, replace};

/// Not the name of the app itself, which its own desktop file has.
const NAME: &str = "io.github.cebor.oxicaster.mix.desktop";

/// Has the service start at each login, or no longer, as often as it is told. Each time it
/// tells what to say about it: why it did not work, if so.
pub fn keep(place: &Place) -> (Sender<bool>, Receiver<Option<String>>) {
    let (wants, wanted) = async_channel::unbounded();
    let (sender, troubles) = async_channel::unbounded();
    // Later, an update may have replaced it.
    let program = Program::this();
    let place = place.clone();
    // The app must not wait for it.
    thread::spawn(move || {
        while let Ok(starts) = wanted.recv_blocking() {
            let done = program
                .as_ref()
                .map_err(ToString::to_string)
                .and_then(|program| set(&place, program, starts));
            if sender.send_blocking(done.err()).is_err() {
                return;
            }
        }
    });
    (wants, troubles)
}

fn not_started(why: impl std::fmt::Display) -> String {
    format!("Not started at login: {why}. Opening oxicaster starts it.")
}

fn not_removed(why: impl std::fmt::Display) -> String {
    format!("The start at login cannot be removed: {why}.")
}

/// What a login has to start.
struct Program {
    path: PathBuf,
    options: &'static [&'static str],
}

impl Program {
    /// This program, or the AppImage it is in.
    fn this() -> io::Result<Self> {
        let path = env::current_exe()?;
        // Both are also there in a program that another AppImage has started.
        if let (Some(image), Some(dir)) = (env::var_os("APPIMAGE"), env::var_os("APPDIR"))
            && let Ok(dir) = fs::canonicalize(dir)
            && path.starts_with(&dir)
        {
            // Who starts it unpacked has no FUSE, so it would not start in another way.
            let name = dir.file_name().unwrap_or_default().to_string_lossy();
            let is_unpacked = name.starts_with("appimage_extracted");
            return Ok(Self {
                path: image.into(),
                options: if is_unpacked {
                    &["--appimage-extract-and-run"]
                } else {
                    &[]
                },
            });
        }
        Ok(Self { path, options: &[] })
    }
}

fn set(place: &Place, program: &Program, starts: bool) -> Result<(), String> {
    let explain = |why: String| {
        if starts {
            not_started(why)
        } else {
            not_removed(why)
        }
    };
    let path = path(place).map_err(|e| explain(e.to_string()))?;
    let failed = |e: io::Error| explain(format!("{}: {e}", path.display()));
    let is_off = fs::read_to_string(&path).is_ok_and(|now| is_disabled(&now));
    if !starts {
        // One that the user has turned off starts nothing, and is remembered this way.
        return match (!is_off).then(|| fs::remove_file(&path)) {
            Some(Err(e)) if e.kind() != io::ErrorKind::NotFound => Err(failed(e)),
            _ => Ok(()),
        };
    }
    if is_off {
        return Err(not_started(
            "it is turned off in the settings of the desktop",
        ));
    }
    let entry = entry(place, program).map_err(not_started)?;
    // Whatever else is there is no use.
    if fs::read(&path).is_ok_and(|now| now == entry.as_bytes()) {
        return Ok(());
    }
    let written = || {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        replace(&path, entry.as_bytes())
    };
    written().map_err(failed)
}

fn path(place: &Place) -> io::Result<PathBuf> {
    let config = match place {
        Place::User => backup::base("XDG_CONFIG_HOME", ".config")
            .ok_or_else(|| io::Error::other("neither XDG_CONFIG_HOME nor HOME is set"))?,
        // No login looks there.
        Place::Private(_) => place.directory()?,
    };
    Ok(config.join("autostart").join(NAME))
}

/// What oxicaster is started with to run the service.
fn arguments(place: &Place) -> Result<Vec<&str>, String> {
    let mut arguments = vec![MIX];
    if let Place::Private(socket) = place {
        arguments.push(socket.to_str().ok_or(ODD)?);
    }
    Ok(arguments)
}

const ODD: &str = "the path is not valid UTF-8";

fn entry(place: &Place, program: &Program) -> Result<String, String> {
    let path = program.path.to_str().ok_or(ODD)?;
    if path.contains(['%', '=']) {
        // The specification forbids one, and neither systemd nor GLib finds the other.
        return Err("no desktop can start a program with % or = in its path".into());
    }
    let mut command = vec![path];
    command.extend(program.options);
    command.extend(arguments(place)?);
    let command: Vec<_> = command.into_iter().map(quoted).collect();
    // Without the program, such as after oxicaster was removed, nothing starts.
    Ok(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=oxicaster\n\
         Comment=Virtual sources and Monitor of the Streamer X\n\
         Icon=io.github.cebor.oxicaster\n\
         TryExec={}\n\
         Exec={}\n",
        escaped(path),
        escaped(&command.join(" ")),
    ))
}

/// One argument in the value of `Exec`.
fn quoted(argument: &str) -> String {
    let mut quoted = String::from('"');
    for c in argument.chars() {
        match c {
            '"' | '`' | '$' | '\\' => quoted.push('\\'),
            '%' => quoted.push('%'),
            _ => {}
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted
}

/// Text as the value of any key. This comes on top of the quotes of `Exec`.
fn escaped(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
}

/// Whether the user has turned it off outside of oxicaster.
fn is_disabled(entry: &str) -> bool {
    entry.lines().any(|line| {
        line.split_once('=').is_some_and(|(key, value)| {
            matches!(
                (key.trim(), value.trim()),
                ("Hidden", "true") | ("X-GNOME-Autostart-enabled", "false")
            )
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written by hand from the Desktop Entry Specification, "The Exec key". GLib starts it.
    #[test]
    fn a_program_with_an_odd_path_starts_too() {
        let program = Program {
            path: r#"/a b/$HOME\"x"/oxicaster"#.into(),
            options: &[],
        };
        let entry = entry(&Place::User, &program).unwrap();
        let line = |start| entry.lines().find(|line| line.starts_with(start)).unwrap();
        assert_eq!(line("TryExec="), r#"TryExec=/a b/$HOME\\"x"/oxicaster"#);
        assert_eq!(
            line("Exec="),
            r#"Exec="/a b/\\$HOME\\\\\\"x\\"/oxicaster" "mix""#
        );
    }
}
