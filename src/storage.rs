//! The drive with the sounds of the pads, which the Streamer X shows in transfer
//! mode, and what is done with its files. The desktop mounts it through UDisks2,
//! which allows that without a password.
//!
//! Source: the USB recording of 2026-12-28 (`SPEC.md` 4.7): FAT32 on the whole
//! drive, and in it a folder `pads` with a folder for each pad.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use async_channel::Sender;
use zbus::{OwnedVariant, Variant};

use crate::device;
use crate::mirror::link::Update;
use crate::settings::{STORAGE, Slot, in_storage};
use crate::sounds::{self, SoundFile};

/// How long the drive gets to appear. In the recording it took up to 0.8 s, but
/// Linux looks only every 2 s.
const APPEARS: Duration = Duration::from_secs(20);

const LOOK_AGAIN: Duration = Duration::from_millis(200);

/// How often, and after which time, it is tried again to let go of the drive while
/// another program uses it.
const TRIES: usize = 10;
const TRY_AGAIN: Duration = Duration::from_millis(500);

/// How long UDisks2 gets for an answer. Unmounting writes out what is waiting.
const ANSWER: Duration = Duration::from_secs(60);

/// What stays free on the drive.
const SPARE: u64 = 1 << 20;

/// Where the drive is.
#[derive(Clone)]
pub enum Place {
    Usb,
    /// A directory in its place.
    Directory(PathBuf),
    /// A simulated device without one.
    None,
}

/// The drive while it is open.
pub struct Drive {
    root: PathBuf,
    /// `None` for a directory.
    mounted: Option<(Disks, String)>,
}

impl Drive {
    /// Waits for the drive and mounts it, if the desktop was not faster.
    pub fn open(place: &Place, read_only: bool) -> Result<Self, String> {
        let drive = match place {
            Place::Usb => Self::open_usb(read_only)?,
            Place::Directory(root) => Self {
                root: root.clone(),
                mounted: None,
            },
            Place::None => return Err("there is no simulated pad storage".into()),
        };
        if drive.root.join("pads").is_dir() {
            return Ok(drive);
        }
        // It is not ours; what counts is that nothing was done with it.
        drop(drive.close());
        Err("the drive that appeared is not the pad storage".into())
    }

    fn open_usb(read_only: bool) -> Result<Self, String> {
        let disks = Disks::find()?;
        let start = Instant::now();
        let mut problem = None;
        loop {
            match disks.mount(read_only) {
                Ok(Some((disk, root))) => {
                    return Ok(Self {
                        root,
                        mounted: Some((disks, disk)),
                    });
                }
                Ok(None) => {}
                // UDisks2 may still have the drive as it was the last time.
                Err(e) => problem = Some(e),
            }
            if start.elapsed() >= APPEARS {
                let why = problem.map(|e| format!(" ({e})")).unwrap_or_default();
                return Err(format!("the pad storage did not appear{why}"));
            }
            thread::sleep(LOOK_AGAIN);
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Writes out everything and unmounts the drive.
    pub fn close(self) -> Result<(), String> {
        // Unmounting does this too, but then UDisks2 may take long to answer.
        let _ = sync(&self.root);
        match &self.mounted {
            Some((disks, disk)) => disks.unmount(disk),
            None => Ok(()),
        }
    }

    /// The file with this path on the device.
    fn file(&self, path: &str) -> Result<PathBuf, String> {
        let below = in_storage(path).ok_or("its file is not in the pad storage")?;
        Ok(self.root.join("pads").join(below))
    }
}

fn sync(root: &Path) -> io::Result<()> {
    Ok(rustix::fs::syncfs(File::open(root)?)?)
}

/// The drives of the Streamer X, as UDisks2 has them.
struct Disks {
    bus: zbus::Connection,
    /// The USB device they belong to.
    usb: PathBuf,
}

const UDISKS: &str = "org.freedesktop.UDisks2";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";

impl Disks {
    fn find() -> Result<Self, String> {
        let usb = device::usb_device().ok_or("there is no Streamer X")?;
        let bus = zbus::connection::Builder::system()
            .method_timeout(ANSWER)
            .build();
        let bus = zbus::block_on(bus).map_err(|e| format!("there is no system bus: {e}"))?;
        // Also starts it.
        let ping = bus.call_method(
            Some(UDISKS),
            "/org/freedesktop/UDisks2",
            Some("org.freedesktop.DBus.Peer"),
            "Ping",
            &(),
        );
        zbus::block_on(ping).map_err(|_| "UDisks2 is not running")?;
        Ok(Self { bus, usb })
    }

    fn names(&self) -> Vec<String> {
        names_below(Path::new("/sys/class/block"), &self.usb)
    }

    /// Mounts the drive, unless it is mounted already. Its name and where it is, or
    /// `None` when it has not appeared.
    fn mount(&self, read_only: bool) -> zbus::Result<Option<(String, PathBuf)>> {
        let mut problem = None;
        for disk in self.names() {
            match self.is_fat(&disk) {
                Ok(true) => {}
                Ok(false) => continue,
                // UDisks2 may not know this one yet; another may be the right one.
                Err(e) => {
                    problem = Some(e);
                    continue;
                }
            }
            if let Some(root) = self.root_of(&disk)? {
                return Ok(Some((disk, root)));
            }
            let mut options = quietly();
            if read_only {
                options.insert("options", Variant::from("ro"));
            }
            let reply = self.call(&disk, FILESYSTEM, "Mount", &(options,))?;
            let root = reply.body().deserialize::<String>()?;
            return Ok(Some((disk, root.into())));
        }
        problem.map_or(Ok(None), Err)
    }

    /// Unmounts a drive, if it is mounted.
    fn unmount(&self, disk: &str) -> Result<(), String> {
        for _ in 0..=TRIES {
            // It may be gone together with the device.
            if !self.names().iter().any(|name| name == disk) {
                return Ok(());
            }
            let is_mounted = self
                .is_fat(disk)
                .and_then(|is_fat| Ok(is_fat && self.root_of(disk)?.is_some()));
            let done = match is_mounted {
                Ok(false) => return Ok(()),
                Ok(true) => self
                    .call(disk, FILESYSTEM, "Unmount", &(quietly(),))
                    .map(drop),
                Err(e) => Err(e),
            };
            // It may be mounted at another place too, so that is asked again.
            if done.is_err() {
                thread::sleep(TRY_AGAIN);
            }
        }
        Err("the drive is still in use by another program".into())
    }

    /// Whether there is a medium in the drive, and it is one like the pad storage.
    fn is_fat(&self, disk: &str) -> zbus::Result<bool> {
        let kind = String::try_from(self.property(disk, BLOCK, "IdType")?)?;
        Ok(kind == "vfat")
    }

    /// Where the drive is mounted.
    fn root_of(&self, disk: &str) -> zbus::Result<Option<PathBuf>> {
        let points = self.property(disk, FILESYSTEM, "MountPoints")?;
        let points = Vec::<Vec<u8>>::try_from(points)?;
        Ok(points.into_iter().next().map(|mut path| {
            path.pop_if(|end| *end == 0);
            OsString::from_vec(path).into()
        }))
    }

    fn property(&self, disk: &str, interface: &str, name: &str) -> zbus::Result<OwnedVariant> {
        let properties = "org.freedesktop.DBus.Properties";
        self.call(disk, properties, "Get", &(interface, name))?
            .body()
            .deserialize()
    }

    fn call(
        &self,
        disk: &str,
        interface: &str,
        method: &str,
        body: &(impl serde::Serialize + zbus::DynamicType),
    ) -> zbus::Result<zbus::Message> {
        let object = format!("/org/freedesktop/UDisks2/block_devices/{disk}");
        let call = self
            .bus
            .call_method(Some(UDISKS), object, Some(interface), method, body);
        zbus::block_on(call)
    }
}

/// The options of UDisks2 for never asking for a password.
fn quietly() -> HashMap<&'static str, Variant<'static>> {
    HashMap::from([("auth.no_user_interaction", Variant::from(true))])
}

/// The names of the drives and partitions that belong to this USB device.
fn names_below(class: &Path, usb: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(class) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| fs::canonicalize(entry.path()).is_ok_and(|path| path.starts_with(usb)))
        .filter_map(|entry| entry.file_name().into_string().ok())
        // Others are written in another way in the name of the object.
        .filter(|name| name.chars().all(|c| c.is_ascii_alphanumeric()))
        .collect()
}

/// What is done with the drive. It stays open from `Begin` to `End`.
pub enum Job {
    Begin(Start),
    /// Deletes these files, given by their paths on the device, and closes the
    /// drive. Without `Begin`, it unmounts a drive that was left mounted.
    End {
        remove: Vec<String>,
    },
}

/// What is done in this order once the drive is there.
#[derive(Default)]
pub struct Start {
    pub keep: Option<Keep>,
    pub put: Option<Put>,
    /// The path of a sound on the device, and where to on the computer.
    pub export: Option<(String, PathBuf)>,
}

/// Saves a sound of the device on the computer.
pub struct Keep {
    /// On the device.
    pub path: String,
    /// The name of the pad.
    pub name: String,
    pub folder: PathBuf,
}

/// Puts a sound beside those the pad has.
pub struct Put {
    pub file: SoundFile,
    pub slot: Slot,
}

#[derive(Debug, PartialEq)]
pub enum Done {
    Begun {
        /// The path of the new sound on the device.
        placed: Option<String>,
    },
    Ended {
        /// Why a file could not be deleted.
        left: Option<String>,
    },
}

/// Does the jobs one after the other, and answers each. When there will be no more,
/// it closes the drive.
pub fn run(place: &Place, jobs: &mpsc::Receiver<Job>, app: &Sender<Update>) {
    let mut drive = None;
    while let Ok(job) = jobs.recv() {
        let done = match job {
            Job::Begin(start) => begin(place, &start, &mut drive),
            Job::End { remove } => end(place, &remove, drive.take()),
        };
        // The app is gone when this fails, and then the jobs end too.
        drop(app.send_blocking(Update::Storage(done)));
    }
    if let Some(drive) = drive {
        // There is nobody left to tell.
        drop(drive.close());
    }
}

fn begin(place: &Place, start: &Start, open: &mut Option<Drive>) -> Result<Done, String> {
    let read_only = start.put.is_none() && start.keep.is_none();
    // It stays open after an error, for the end.
    let drive = open.insert(Drive::open(place, read_only)?);
    if let Some(sound) = &start.keep {
        keep(drive, sound)?;
    }
    let placed = start.put.as_ref().map(|new| put(drive, new)).transpose()?;
    if let Some((path, to)) = &start.export {
        let from = drive.file(path)?;
        export(&from, to).map_err(|e| format!("it cannot be copied: {e}"))?;
    }
    Ok(Done::Begun { placed })
}

fn end(place: &Place, remove: &[String], drive: Option<Drive>) -> Result<Done, String> {
    let Some(drive) = drive else {
        if let Place::Usb = place
            // Without the device or UDisks2, there is nothing to unmount.
            && let Ok(disks) = Disks::find()
        {
            for disk in disks.names() {
                disks.unmount(&disk)?;
            }
        }
        return Ok(Done::Ended { left: None });
    };
    let mut left = None;
    for path in remove {
        if let Err(why) = delete(&drive, path) {
            left = Some(why);
        }
    }
    drive.close()?;
    Ok(Done::Ended { left })
}

fn keep(drive: &Drive, sound: &Keep) -> Result<(), String> {
    let from = drive.file(&sound.path)?;
    let why = |e| format!("the old sound could not be saved: {e}");
    if !from.try_exists().map_err(why)? {
        return Ok(());
    }
    let extension = from.extension().unwrap_or_default().to_string_lossy();
    sounds::keep(&sound.folder, &sound.name, &extension, &from).map_err(why)?;
    Ok(())
}

/// Copies a sound into the folder of the pad. Its path on the device.
fn put(drive: &Drive, new: &Put) -> Result<String, String> {
    let why = |e: io::Error| format!("it cannot be copied: {e}");
    let size = fs::metadata(&new.file.path).map_err(why)?.len();
    let space = rustix::fs::statvfs(drive.root()).map_err(|e| why(e.into()))?;
    let (needed, free) = (size + SPARE, space.f_bavail * space.f_frsize);
    if needed > free {
        const MB: u64 = 1_000_000;
        return Err(format!(
            "it needs {} MB, and only {} MB are free",
            needed.div_ceil(MB),
            free / MB
        ));
    }

    let number = (new.slot.index() + 1).to_string();
    let folder = drive.root().join("pads").join(&number);
    let is_new = !folder.try_exists().map_err(why)?;
    if is_new {
        fs::create_dir(&folder).map_err(why)?;
    }
    let placed = put_into(&folder, &new.file).and_then(|name| {
        sync(drive.root())?;
        Ok(format!("{STORAGE}{number}/{name}"))
    });
    if placed.is_err() && is_new {
        // Does nothing if there is something in it.
        let _ = fs::remove_dir(&folder);
    }
    placed.map_err(why)
}

/// Copies a sound to a free name in this folder. The drive makes no difference
/// between small and capital letters.
fn put_into(folder: &Path, file: &SoundFile) -> io::Result<String> {
    let taken: Vec<_> = fs::read_dir(folder)?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().to_lowercase()))
        .collect::<io::Result<_>>()?;
    let mut name = format!("sound.{}", file.extension);
    let mut number = 1;
    while taken.contains(&name) {
        number += 1;
        name = format!("sound-{number}.{}", file.extension);
    }
    sounds::copy(&file.path, &folder.join(&name), 0o666)?;
    Ok(name)
}

/// Copies a sound to a place the user chose, where a file may be already. That
/// stays as it is until the copy is there.
fn export(from: &Path, to: &Path) -> io::Result<()> {
    let mut old = File::open(from)?;
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let beside = to.with_file_name(format!(".{name}.{}", std::process::id()));
    let Ok(mut new) = File::create_new(&beside) else {
        // In the Flatpak, only the chosen file itself can be written.
        return sounds::copy_all(&mut old, &mut File::create(to)?);
    };
    let copied = sounds::copy_all(&mut old, &mut new).and_then(|()| fs::rename(&beside, to));
    if copied.is_err() {
        let _ = fs::remove_file(&beside);
    }
    copied
}

/// Deletes a sound, and its folder if nothing else is in it.
fn delete(drive: &Drive, path: &str) -> Result<(), String> {
    let file = drive.file(path)?;
    match fs::remove_file(&file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.to_string()),
        _ => {}
    }
    if let Some(folder) = file.parent() {
        // Does nothing if there is something in it.
        let _ = fs::remove_dir(folder);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::samples::Scratch;

    /// The storage of a device with a sound on the pad bottom left on bank 3, and
    /// the thread that works on it.
    struct Storage {
        scratch: Scratch,
        jobs: mpsc::Sender<Job>,
        updates: async_channel::Receiver<Update>,
    }

    const OLD: &str = "/Application/emmc-data/pads/10/sound.wav";

    impl Storage {
        fn new() -> Self {
            let scratch = Scratch::new();
            fs::create_dir_all(scratch.path("drive/pads/10")).unwrap();
            fs::write(scratch.path("drive/pads/10/sound.wav"), "old").unwrap();
            fs::write(scratch.path("new.wav"), "new").unwrap();
            let (jobs, to_do) = mpsc::channel();
            let (sender, updates) = async_channel::unbounded();
            let place = Place::Directory(scratch.path("drive"));
            thread::spawn(move || run(&place, &to_do, &sender));
            Self {
                scratch,
                jobs,
                updates,
            }
        }

        fn answer(&self, job: Job) -> Result<Done, String> {
            self.jobs.send(job).unwrap();
            match self.updates.recv_blocking().unwrap() {
                Update::Storage(done) => done,
                _ => panic!("another update"),
            }
        }

        fn put(&self, slot: Slot, extension: &'static str) -> Result<Option<String>, String> {
            let file = SoundFile {
                path: self.scratch.path("new.wav"),
                name: "New".into(),
                extension,
            };
            let start = Start {
                put: Some(Put { file, slot }),
                ..Start::default()
            };
            self.answer(Job::Begin(start)).map(|done| match done {
                Done::Begun { placed } => placed,
                done @ Done::Ended { .. } => panic!("{done:?}"),
            })
        }

        fn end(&self, remove: &[&str]) -> Result<Done, String> {
            let remove = remove.iter().map(|path| (*path).to_owned()).collect();
            self.answer(Job::End { remove })
        }

        fn read(&self, name: &str) -> Option<String> {
            fs::read_to_string(self.scratch.path(name)).ok()
        }

        /// The files and folders in this folder of the drive.
        fn names(&self, folder: &str) -> Vec<String> {
            let entries = fs::read_dir(self.scratch.path("drive").join(folder)).unwrap();
            let mut names: Vec<_> = entries
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    const ENDED: Result<Done, String> = Ok(Done::Ended { left: None });

    #[test]
    fn a_new_sound_goes_beside_the_old_one() {
        let storage = Storage::new();
        let new = |name| Ok(Some(format!("{STORAGE}{name}")));
        let slot = Slot::new(2, 1);
        assert_eq!(storage.put(slot, "wav"), new("10/sound-2.wav"));
        assert_eq!(storage.read("drive/pads/10/sound.wav").unwrap(), "old");
        assert_eq!(storage.read("drive/pads/10/sound-2.wav").unwrap(), "new");
        assert_eq!(storage.end(&[OLD]), ENDED);
        assert_eq!(storage.names("pads/10"), ["sound-2.wav"]);

        assert_eq!(storage.put(slot, "wav"), new("10/sound.wav"));
        assert_eq!(storage.put(slot, "wav"), new("10/sound-3.wav"));
        fs::write(storage.scratch.path("drive/pads/10/Sound.MP3"), "").unwrap();
        assert_eq!(storage.put(slot, "mp3"), new("10/sound-2.mp3"));
        // A place that never had a sound.
        assert_eq!(storage.put(Slot::new(2, 2), "wav"), new("11/sound.wav"));
        assert_eq!(storage.end(&[]), ENDED);
        assert_eq!(storage.names("pads"), ["10", "11"]);
    }

    #[test]
    fn a_failed_copy_leaves_nothing() {
        let storage = Storage::new();
        let new = storage.scratch.path("new.wav");
        fs::remove_file(&new).unwrap();
        // It can be opened, but not read.
        fs::create_dir(&new).unwrap();
        for slot in [Slot::new(2, 1), Slot::new(2, 2)] {
            let why = storage.put(slot, "wav").unwrap_err();
            assert!(why.starts_with("it cannot be copied: "), "{why}");
        }
        assert_eq!(storage.names("pads"), ["10"]);
        assert_eq!(storage.names("pads/10"), ["sound.wav"]);
        assert_eq!(storage.end(&[]), ENDED);
    }

    #[test]
    fn a_sound_is_kept_before_anything_else() {
        let storage = Storage::new();
        let folder = storage.scratch.path("sounds");
        let keep = |path: &str| {
            let keep = Keep {
                path: path.into(),
                name: "Horn".into(),
                folder: folder.clone(),
            };
            let start = Start {
                keep: Some(keep),
                ..Start::default()
            };
            storage.answer(Job::Begin(start))
        };
        let begun = Ok(Done::Begun { placed: None });
        assert_eq!(keep(OLD), begun);
        assert_eq!(keep(OLD), begun);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        // A sound that is not there cannot be lost.
        assert_eq!(keep("/Application/emmc-data/pads/10/other.wav"), begun);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        assert!(keep("/etc/passwd").is_err());

        fs::remove_dir_all(&folder).unwrap();
        fs::write(&folder, "").unwrap();
        let why = keep(OLD).unwrap_err();
        assert!(
            why.starts_with("the old sound could not be saved: "),
            "{why}"
        );
        assert_eq!(storage.end(&[]), ENDED);
    }

    #[test]
    fn only_sounds_are_deleted() {
        let storage = Storage::new();
        let other = storage.scratch.path("drive/other");
        fs::write(&other, "").unwrap();
        for path in [
            "/Application/emmc-data/pads/10/../../other",
            "/Application/emmc-data/pads/../other",
            "/Application/emmc-data/pads/10",
            "/Application/emmc-data/other",
            "other",
        ] {
            storage.put(Slot::new(2, 1), "wav").unwrap();
            let Ok(Done::Ended { left: Some(why) }) = storage.end(&[path]) else {
                panic!("{path}");
            };
            assert_eq!(why, "its file is not in the pad storage");
        }
        assert!(other.exists());
        assert_eq!(storage.names("pads/10").len(), 6);

        // One that is gone already is no trouble.
        storage.put(Slot::new(2, 2), "wav").unwrap();
        let gone = format!("{STORAGE}11/gone.wav");
        let new = format!("{STORAGE}11/sound.wav");
        assert_eq!(storage.end(&[&gone, &new]), ENDED);
        assert_eq!(storage.names("pads"), ["10"]);
    }

    #[test]
    fn a_sound_is_exported_to_the_place_that_was_chosen() {
        let storage = Storage::new();
        let export = |to: &str| {
            let start = Start {
                export: Some((OLD.into(), storage.scratch.path(to))),
                ..Start::default()
            };
            storage.answer(Job::Begin(start))
        };
        // Over the file that is there.
        assert_eq!(export("new.wav"), Ok(Done::Begun { placed: None }));
        assert_eq!(storage.read("new.wav").unwrap(), "old");
        assert!(export("missing/new.wav").is_err());
        assert_eq!(storage.end(&[]), ENDED);
        // The drive, and the copy.
        assert_eq!(fs::read_dir(storage.scratch.path("")).unwrap().count(), 2);
    }

    #[test]
    fn only_the_pad_storage_is_opened() {
        let scratch = Scratch::new();
        let place = Place::Directory(scratch.path(""));
        let why = Drive::open(&place, true).err().unwrap();
        assert_eq!(why, "the drive that appeared is not the pad storage");
        let why = Drive::open(&Place::None, true).err().unwrap();
        assert_eq!(why, "there is no simulated pad storage");
        // Nothing was begun.
        let ended = end(&Place::None, &[], None);
        assert_eq!(ended, ENDED);
    }

    #[test]
    fn a_drive_belongs_to_its_usb_device() {
        let scratch = Scratch::new();
        let class = scratch.path("class");
        fs::create_dir(&class).unwrap();
        for (name, path) in [
            ("sda", "usb/8-1/8-1:1.5/block/sda"),
            ("sda1", "usb/8-1/8-1:1.5/block/sda/sda1"),
            ("sdb", "usb/8-10/8-10:1.0/block/sdb"),
            ("odd-name", "usb/8-1/8-1:1.5/block/odd-name"),
        ] {
            let path = scratch.path(path);
            fs::create_dir_all(&path).unwrap();
            symlink(path, class.join(name)).unwrap();
        }
        let usb = fs::canonicalize(scratch.path("usb/8-1")).unwrap();
        let mut names = names_below(&class, &usb);
        names.sort();
        assert_eq!(names, ["sda", "sda1"]);
        assert!(names_below(&scratch.path("missing"), &usb).is_empty());
    }
}
