//! A server with a made-up release, and oxicaster as the AppImage that it replaces.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, Once};

use super::app::App;
use super::{Scratch, WAIT};

/// The release has this version. Its AppImage writes down how it was started.
pub const IMAGE: &str = "download/v99.0.0/oxicaster-99.0.0-x86_64.AppImage";
pub const SUMS: &str = "latest/download/SHA256SUMS";

const FILES: [(&str, &str); 4] = [
    (SUMS, "SHA256SUMS"),
    ("latest/download/SHA256SUMS.asc", "SHA256SUMS.asc"),
    ("release-key.asc", "release-key.asc"),
    (IMAGE, "oxicaster-99.0.0-x86_64.AppImage"),
];

/// A file of the release as it is meant to be.
pub fn file(name: &str) -> Vec<u8> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/updates");
    std::fs::read(dir.join(name)).unwrap()
}

#[derive(Default)]
struct Served {
    files: HashMap<String, Vec<u8>>,
    asked: Vec<String>,
    /// The path whose answer waits.
    held: Option<String>,
}

#[derive(Default)]
struct Shared {
    served: Mutex<Served>,
    changed: Condvar,
}

/// Serves the release until the test ends.
pub struct Releases {
    shared: Arc<Shared>,
    pub url: String,
}

impl Releases {
    pub fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let shared = Arc::new(Shared::default());
        let releases = Self { shared, url };
        for (path, name) in FILES {
            releases.serve(path, file(name));
        }
        let shared = releases.shared.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = shared.clone();
                // The app may go away at any time.
                std::thread::spawn(move || drop(answer(&shared, stream)));
            }
        });
        releases
    }

    pub fn serve(&self, path: &str, content: Vec<u8>) {
        let mut served = self.shared.served.lock().unwrap();
        served.files.insert(path.into(), content);
    }

    /// Lets this path wait for its answer until `go_on`.
    pub fn hold(&self, path: &str) {
        self.shared.served.lock().unwrap().held = Some(path.into());
    }

    pub fn go_on(&self) {
        self.shared.served.lock().unwrap().held = None;
        self.shared.changed.notify_all();
    }

    /// How often anything was asked for.
    pub fn requests(&self) -> usize {
        self.shared.served.lock().unwrap().asked.len()
    }

    #[track_caller]
    pub fn wait_for(&self, path: &str) {
        let served = self.shared.served.lock().unwrap();
        let is_missing = |served: &mut Served| !served.asked.iter().any(|it| it == path);
        let (_served, waited) = self
            .shared
            .changed
            .wait_timeout_while(served, WAIT, is_missing)
            .unwrap();
        assert!(!waited.timed_out(), "nobody asked for {path}");
    }
}

fn answer(shared: &Shared, mut stream: TcpStream) -> std::io::Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    let request = lines.next().unwrap_or_else(|| Ok(String::new()))?;
    while lines.next().transpose()?.is_some_and(|it| !it.is_empty()) {}
    let path = request.split(' ').nth(1).unwrap_or_default();
    let path = path.trim_start_matches('/').to_owned();

    let mut served = shared.served.lock().unwrap();
    served.asked.push(path.clone());
    shared.changed.notify_all();
    let served = shared
        .changed
        .wait_while(served, |served| served.held.as_ref() == Some(&path))
        .unwrap();
    let content = served.files.get(&path).cloned();
    drop(served);
    let (status, content) = content.map_or(("404 Not Found", Vec::new()), |it| ("200 OK", it));
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        content.len()
    )?;
    stream.write_all(&content)
}

/// What is in the place of the running AppImage.
pub const OLD: &str = "the old version";

/// The AppImage of an app in this scratch directory.
pub fn image(scratch: &Scratch) -> PathBuf {
    scratch.path("applications/my.AppImage")
}

/// oxicaster as it runs from an AppImage, that gets its updates here.
pub fn start(releases: &Releases, scratch: &Scratch, args: &[&str]) -> App {
    start_in(releases, scratch, args, &[])
}

pub fn start_in(
    releases: &Releases,
    scratch: &Scratch,
    args: &[&str],
    desktop: &[(&str, &str)],
) -> App {
    let image = image(scratch);
    if !image.exists() {
        std::fs::create_dir_all(image.parent().unwrap()).unwrap();
        std::fs::write(&image, OLD).unwrap();
        // Not the permissions that a new file gets.
        std::fs::set_permissions(&image, PermissionsExt::from_mode(0o710)).unwrap();
    }
    let unpacked = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("AppDir")
        .join(env!("CARGO_CRATE_NAME"));
    let program = unpacked.join("usr/bin/oxicaster");
    static UNPACK: Once = Once::new();
    UNPACK.call_once(|| {
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        let _ = std::fs::remove_file(&program);
        std::fs::hard_link(env!("CARGO_BIN_EXE_oxicaster"), &program).unwrap();
    });
    let mut variables = vec![
        ("APPDIR", unpacked.to_str().unwrap()),
        ("APPIMAGE", image.to_str().unwrap()),
    ];
    variables.extend(desktop);
    let args = [args, &["--updates", &releases.url]].concat();
    App::start_program(&program, scratch, &args, &variables)
}

/// Waits until the new version has run, and gives how it was started: whether it shall
/// connect, and its arguments.
#[track_caller]
pub fn started(scratch: &Scratch) -> Vec<String> {
    let note = image(scratch).with_added_extension("started");
    let end = std::time::Instant::now() + WAIT;
    loop {
        let text = std::fs::read_to_string(&note).unwrap_or_default();
        if !text.is_empty() {
            return text.lines().map(str::to_owned).collect();
        }
        assert!(std::time::Instant::now() < end, "it was not started");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// The names of the files beside the AppImage.
pub fn files(scratch: &Scratch) -> Vec<String> {
    let entries = std::fs::read_dir(image(scratch).parent().unwrap()).unwrap();
    entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}
