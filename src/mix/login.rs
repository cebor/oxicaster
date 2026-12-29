//! The start of the service at each login. The app looks after it, because only a program
//! that was just opened knows where it is now.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::future::poll_fn;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::thread;
use std::time::Duration;

use async_channel::{Receiver, Sender};
use zbus::export::futures_core::Stream;
use zbus::message::Type;
use zbus::{MatchRule, MessageStream, OwnedVariant, Variant, connection};

use super::{MIX, Place, replace};

/// Not the name of the app itself: the Flatpak takes that one, and may be installed too.
const NAME: &str = "io.github.cebor.oxicaster.mix.desktop";

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const DESKTOP: &str = "/org/freedesktop/portal/desktop";
const BACKGROUND: &str = "org.freedesktop.portal.Background";
const REQUEST: &str = "org.freedesktop.portal.Request";

/// How long the portal may take to take a request. The user may take longer to answer it.
const ANSWER: Duration = Duration::from_secs(30);

/// What to say when the system does not do what it shall.
pub type Refusal = Option<String>;

/// Has the service start at each login, or no longer, as often as it is told.
pub fn keep(place: &Place) -> (Sender<bool>, Receiver<Refusal>) {
    let (wants, wanted) = async_channel::unbounded();
    let (sender, refusals) = async_channel::unbounded();
    // Later, an update may have replaced it.
    let program = program();
    let place = place.clone();
    let is_flatpak = env::var_os("FLATPAK_ID").is_some();
    // The app must not wait for it.
    thread::spawn(move || {
        // Who never turned anything on is not asked by the portal.
        let mut asked = false;
        while let Ok(starts) = wanted.recv_blocking() {
            let done = if !is_flatpak {
                program
                    .as_deref()
                    .map_err(ToString::to_string)
                    .and_then(|program| set(&place, program, starts))
            } else if starts != asked {
                asked = starts;
                ask(&place, starts)
            } else {
                continue;
            };
            let refusal = done.err().map(|why| {
                if starts {
                    format!("Not started at login: {why}. Opening oxicaster starts it.")
                } else {
                    format!("The start at login cannot be removed: {why}.")
                }
            });
            if sender.send_blocking(refusal).is_err() {
                return;
            }
        }
    });
    (wants, refusals)
}

/// What a login has to start: this program, or the AppImage it is in.
fn program() -> io::Result<PathBuf> {
    let program = env::current_exe()?;
    // Both are also there in a program that another AppImage has started.
    if let (Some(image), Some(dir)) = (env::var_os("APPIMAGE"), env::var_os("APPDIR"))
        && program.starts_with(fs::canonicalize(dir)?)
    {
        return Ok(image.into());
    }
    Ok(program)
}

fn set(place: &Place, program: &Path, starts: bool) -> Result<(), String> {
    let path = path(place).map_err(|e| e.to_string())?;
    let explain = |e: io::Error| format!("{}: {e}", path.display());
    if !starts {
        return match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(explain(e)),
            _ => Ok(()),
        };
    }
    let entry = entry(place, program)?;
    match fs::read_to_string(&path) {
        Ok(now) if now == entry => return Ok(()),
        Ok(now) if is_disabled(&now) => {
            return Err("it is turned off in the settings of the desktop".into());
        }
        // Whatever is there is no use.
        _ => {}
    }
    let written = || {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        replace(&path, entry.as_bytes())
    };
    written().map_err(explain)
}

/// Asks the desktop, which a Flatpak must. It may ask the user.
fn ask(place: &Place, starts: bool) -> Result<(), String> {
    let mut command = vec!["oxicaster", MIX];
    if let Place::Private(socket) = place {
        command.push(socket.to_str().ok_or("the path is not valid UTF-8")?);
    }
    let answer = zbus::block_on(request(command, starts));
    let is_set = |name| {
        let results = answer.as_ref().ok()?;
        bool::try_from(results.get(name)?.try_clone().ok()?).ok()
    };
    match &answer {
        // What it does not start now, it did not start before.
        _ if !starts => Ok(()),
        Err(_) => Err("the system has no portal for it".into()),
        Ok(_) if is_set("autostart") == Some(true) => Ok(()),
        Ok(_) if is_set("background") == Some(true) => Err("the system could not set it up".into()),
        Ok(_) => Err("the system does not allow it".into()),
    }
}

/// Gives what the portal answers.
async fn request(command: Vec<&str>, starts: bool) -> zbus::Result<HashMap<String, OwnedVariant>> {
    const TOKEN: &str = "oxicaster";
    let bus = connection::Builder::session().method_timeout(ANSWER);
    let bus = bus.build().await?;
    let name = bus.unique_name().map(ToString::to_string);
    let name = name.unwrap_or_default().replace(':', "").replace('.', "_");
    // The answer may come before the call returns.
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(REQUEST)
        .member("Response")
        .path(format!("{DESKTOP}/request/{name}/{TOKEN}"))
        .build()?;
    let mut answers = MessageStream::for_match_rule(rule, &bus, None).await?;
    let options = HashMap::from([
        ("handle_token", Variant::from(TOKEN)),
        (
            "reason",
            Variant::from("Virtual sources and Monitor go on without the window."),
        ),
        ("autostart", Variant::from(starts)),
        ("commandline", Variant::from(command)),
    ]);
    let request = (String::new(), options);
    bus.call_method(
        Some(PORTAL),
        DESKTOP,
        Some(BACKGROUND),
        "RequestBackground",
        &request,
    )
    .await?;
    let answer = poll_fn(|cx| Pin::new(&mut answers).poll_next(cx)).await;
    let answer = answer.ok_or_else(|| io::Error::from(io::ErrorKind::BrokenPipe))??;
    let (_, results): (u32, _) = answer.body().deserialize()?;
    Ok(results)
}

fn path(place: &Place) -> io::Result<PathBuf> {
    let config = match place {
        Place::User => {
            let absolute = |name| {
                env::var_os(name)
                    .map(PathBuf::from)
                    .filter(|path| path.is_absolute())
            };
            absolute("XDG_CONFIG_HOME")
                .or_else(|| absolute("HOME").map(|home| home.join(".config")))
                .ok_or_else(|| io::Error::other("neither XDG_CONFIG_HOME nor HOME is set"))?
        }
        // No login looks there.
        Place::Private(_) => place.directory()?,
    };
    Ok(config.join("autostart").join(NAME))
}

fn entry(place: &Place, program: &Path) -> Result<String, String> {
    const ODD: &str = "the path is not valid UTF-8";
    let program = program.to_str().ok_or(ODD)?;
    if program.contains('%') {
        // It could be written, but neither systemd nor GLib finds such a program.
        return Err("no desktop can start a program with % in its path".into());
    }
    let mut command = format!("{} {MIX}", quoted(program));
    if let Place::Private(socket) = place {
        command += &format!(" {}", quoted(socket.to_str().ok_or(ODD)?));
    }
    // Without the program, such as after oxicaster was removed, nothing starts.
    Ok(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=oxicaster\n\
         Comment=Virtual sources and Monitor of the Streamer X\n\
         Icon=io.github.cebor.oxicaster\n\
         TryExec={}\n\
         Exec={}\n",
        escaped(program),
        escaped(&command),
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
        let entry = entry(&Place::User, Path::new(r#"/a b/$HOME\"x"/oxicaster"#)).unwrap();
        let line = |start| entry.lines().find(|line| line.starts_with(start)).unwrap();
        assert_eq!(line("TryExec="), r#"TryExec=/a b/$HOME\\"x"/oxicaster"#);
        assert_eq!(
            line("Exec="),
            r#"Exec="/a b/\\$HOME\\\\\\"x\\"/oxicaster" mix"#
        );
    }
}
