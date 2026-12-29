//! Starts the service again when it crashes. This process does nothing else, so that
//! nothing in it can fail (`docs/adr/0005-guard-the-service-with-a-process-of-its-own.md`).

use std::fs::{self, File};
use std::io::{self, IsTerminal, Read};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use super::service::{FINAL, PUT_BACK};
use super::{News, Place, WORK, replace, say};

/// How long to wait before each new start. After one failure more, it gives up.
const PAUSES: [Duration; 4] = [
    Duration::ZERO,
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];

/// A service that ran for this long was fine: the failures before it no longer count.
const FINE: Duration = Duration::from_secs(60);

/// How long another service may take to end.
const PATIENCE: Duration = Duration::from_secs(5);

const PAUSE: Duration = Duration::from_millis(50);

/// Runs as long as the service does, or until that has failed too often. The argument is
/// the socket of another PipeWire than that of the user.
pub fn run(socket: Option<PathBuf>) -> Result<(), ()> {
    let place = socket.map_or(Place::User, Place::Private);
    let lock = match lock(&place) {
        Ok(Some(lock)) => lock,
        // The app that started this one finds the other by itself.
        Ok(None) => return Ok(()),
        Err(why) => {
            if let Some(app) = first_app() {
                // It may be gone already.
                let _ = say(&app, &News::Failed(why));
            }
            return Err(());
        }
    };
    let end = watch(&place);
    // Only now may another one start, which the apps take as a sign to read the reason.
    drop(lock);
    end
}

/// Makes this the only service, or finds out that there is another one already.
fn lock(place: &Place) -> Result<Option<File>, String> {
    let lock = place.lock().map_err(|e| e.to_string())?;
    let end = Instant::now() + PATIENCE;
    while lock.try_lock().is_err() {
        if place.connect().is_ok_and(|service| service.is_some()) {
            return Ok(None);
        }
        if Instant::now() >= end {
            return Err("another service of oxicaster is still running".into());
        }
        thread::sleep(PAUSE);
    }
    // The service keeps it too: if only this process is gone, no second one starts.
    rustix::io::fcntl_setfd(&lock, rustix::io::FdFlags::empty()).map_err(|e| e.to_string())?;
    Ok(Some(lock))
}

fn watch(place: &Place) -> Result<(), ()> {
    // Of the last time. Nothing depends on it.
    let _ = place.reason().map(fs::remove_file);
    // The app that started this process is that of the first service.
    let mut first = Some(Stdio::inherit());
    let mut failures = 0;
    loop {
        let start = Instant::now();
        let end = work(place, WORK, first.take().unwrap_or_else(Stdio::null));
        // An app sees the end of the service only once nobody else has its connection.
        let _ = File::open("/dev/null").map(rustix::stdio::dup2_stdin);
        let (why, is_final) = match end {
            Ok((status, _)) if status.success() => return Ok(()),
            Ok((status, why)) => (explain(status, why), status.code() == Some(FINAL.into())),
            Err(e) => (format!("the service does not start: {e}"), false),
        };
        if start.elapsed() >= FINE {
            failures = 0;
        }
        match PAUSES.get(failures).filter(|_| !is_final) {
            Some(pause) => thread::sleep(*pause),
            None => {
                // Without PipeWire this fails, and then there is no default output either.
                let _ = work(place, PUT_BACK, Stdio::null());
                if let Ok(path) = place.reason() {
                    // The app says less without it.
                    let _ = replace(&path, why.as_bytes());
                }
                return Err(());
            }
        }
        failures += 1;
    }
}

/// Runs a command of this program to its end. Gives the reason it says, if any.
fn work(place: &Place, what: &str, first: Stdio) -> io::Result<(ExitStatus, String)> {
    // This path works even after an update has replaced the program.
    let mut command = Command::new("/proc/self/exe");
    command.arg0("oxicaster").arg(what);
    if let Place::Private(socket) = place {
        command.arg(socket);
    }
    let mut process = command
        .stdin(first)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut why = Vec::new();
    if let Some(mut said) = process.stdout.take() {
        // What it says only explains the end.
        let _ = said.read_to_end(&mut why);
    }
    let status = process.wait()?;
    Ok((status, String::from_utf8_lossy(&why).trim().to_owned()))
}

fn explain(status: ExitStatus, why: String) -> String {
    match status.signal() {
        _ if !why.is_empty() => why,
        Some(signal) => format!("the service crashed again and again (signal {signal})"),
        None => "the service crashed again and again".into(),
    }
}

/// The app that started this process. Without one, as after a login, there is none.
pub fn first_app() -> Option<UnixStream> {
    let input = io::stdin();
    if input.is_terminal() {
        return None;
    }
    let app = UnixStream::from(input.as_fd().try_clone_to_owned().ok()?);
    app.peer_addr().is_ok().then_some(app)
}
