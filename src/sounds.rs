//! Sound files on the computer: which of them a pad can play, and where the old
//! sounds of the pads are kept.

use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::backup;
use crate::device::Source;
use crate::settings::{NAME_LENGTH, can_be_in_name};

/// A file a pad can play.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundFile {
    pub path: PathBuf,
    /// What the pad is called: the name of the file, as far as a pad can have it.
    pub name: String,
    /// That of the content, whatever the file is called: the device goes by it
    /// (reported: AccessCaster 1dd8fe8).
    pub extension: &'static str,
}

/// Looks into a file. The error is a whole sentence.
pub fn look_at(path: &Path) -> Result<SoundFile, String> {
    let file_name = path.file_name().unwrap_or(path.as_os_str()).display();
    let extension = match kind(path) {
        Ok(Kind::Wav) => "wav",
        Ok(Kind::Mp3) => "mp3",
        Ok(Kind::CompressedWav) => {
            return Err(format!(
                "\u{201c}{file_name}\u{201d} is a compressed WAV file, which may not play. \
                 Convert it first."
            ));
        }
        Ok(Kind::Other) => {
            return Err(format!(
                "\u{201c}{file_name}\u{201d} is neither a WAV nor an MP3 file."
            ));
        }
        Err(e) => return Err(format!("Cannot read \u{201c}{file_name}\u{201d}: {e}.")),
    };
    Ok(SoundFile {
        path: path.to_owned(),
        name: name(path),
        extension,
    })
}

fn name(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name: String = stem.chars().filter(|c| can_be_in_name(*c)).collect();
    let name: String = name.trim().chars().take(NAME_LENGTH).collect();
    match name.trim_end() {
        "" => "Sound".into(),
        name => name.into(),
    }
}

enum Kind {
    Wav,
    CompressedWav,
    Mp3,
    Other,
}

fn kind(path: &Path) -> io::Result<Kind> {
    // Opening a pipe would wait for the other end.
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("it is no regular file"));
    }
    let mut file = File::open(path)?;
    let mut start = Vec::new();
    file.by_ref().take(12).read_to_end(&mut start)?;
    Ok(match start[..] {
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E'] => match format(&mut file)? {
            // Whole numbers, floats, and "extensible", which is one of them.
            Some(1 | 3 | 0xFFFE) => Kind::Wav,
            Some(_) => Kind::CompressedWav,
            None => Kind::Other,
        },
        [b'I', b'D', b'3', ..] => Kind::Mp3,
        // The start of a frame. Without a layer it is AAC.
        [0xFF, second, ..] if second & 0xE0 == 0xE0 && second & 0x06 != 0 => Kind::Mp3,
        _ => Kind::Other,
    })
}

/// The format tag of a WAV file that was read up to its first chunk. `None` when
/// it has none.
fn format(file: &mut File) -> io::Result<Option<u16>> {
    loop {
        let mut chunk = Vec::new();
        file.by_ref().take(10).read_to_end(&mut chunk)?;
        let [a, b, c, d, s0, s1, s2, s3, low, high] = chunk[..] else {
            return Ok(None);
        };
        if [a, b, c, d] == *b"fmt " {
            return Ok(Some(u16::from_le_bytes([low, high])));
        }
        let size = i64::from(u32::from_le_bytes([s0, s1, s2, s3]));
        // Chunks have an even length, and two bytes were read already.
        file.seek(SeekFrom::Current(size + size % 2 - 2))?;
    }
}

/// Where the old sounds of the pads of this device go. oxicaster never deletes
/// them.
pub fn folder(source: &Source) -> Option<PathBuf> {
    Some(backup::directory(source)?.join("sounds"))
}

/// Saves a sound under this name and today's date. Where it is now.
pub fn keep(folder: &Path, name: &str, extension: &str, from: &Path) -> io::Result<PathBuf> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    fs::set_permissions(folder, Permissions::from_mode(0o700))?;
    let clean = |text: &str| text.replace(|c: char| c == '/' || c.is_control(), "_");
    let (name, extension) = (clean(name), clean(extension));
    let today = jiff::Zoned::now().date();
    for number in 1.. {
        let number = match number {
            1 => String::new(),
            number => format!(" {number}"),
        };
        let to = folder.join(format!("{today} {name}{number}.{extension}"));
        match copy(from, &to, 0o600) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            copied => return copied.map(|()| to),
        }
    }
    unreachable!("the numbers never end")
}

/// Copies a file to a new one, and makes sure that all of it is on the drive. After
/// an error there is no new file.
pub fn copy(from: &Path, to: &Path, mode: u32) -> io::Result<()> {
    let mut old = File::open(from)?;
    let mut new = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(to)?;
    let copied = copy_all(&mut old, &mut new);
    if copied.is_err() {
        // Half a sound must not count as one.
        let _ = fs::remove_file(to);
    }
    copied
}

/// Copies the content of a file into another one, which is empty.
pub fn copy_all(old: &mut File, new: &mut File) -> io::Result<()> {
    io::copy(old, new)?;
    new.sync_all()?;
    if old.metadata()?.len() != new.metadata()?.len() {
        return Err(io::Error::other("the copy has another length"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples::{Scratch, wav};

    /// Looks at a file with this name and content.
    fn look(name: &str, content: &[u8]) -> Result<SoundFile, String> {
        let scratch = Scratch::new();
        let path = scratch.path(name);
        fs::write(&path, content).unwrap();
        look_at(&path)
    }

    #[test]
    fn the_content_decides_and_not_the_name() {
        let extension = |name, content: &[u8]| look(name, content).unwrap().extension;
        for tag in [1, 3, 0xFFFE] {
            assert_eq!(extension("a.mp3", &wav(tag)), "wav");
        }
        assert_eq!(extension("a.wav", b"ID3\x04\0\0"), "mp3");
        assert_eq!(extension("a", &[0xFF, 0xFB, 0x90, 0x00]), "mp3");

        for content in [
            &b"just some words"[..],
            b"",
            // AAC, and a WAV file that ends too early.
            &[0xFF, 0xF1, 0x50, 0x80],
            &wav(1)[..20],
        ] {
            let why = look("a.wav", content).unwrap_err();
            assert_eq!(
                why,
                "\u{201c}a.wav\u{201d} is neither a WAV nor an MP3 file."
            );
        }
        let why = look("a.wav", &wav(0x55)).unwrap_err();
        assert_eq!(
            why,
            "\u{201c}a.wav\u{201d} is a compressed WAV file, which may not play. Convert it \
             first."
        );
    }

    #[test]
    fn the_format_may_stand_behind_other_chunks() {
        let mut content = wav(1);
        // With a length that is not even.
        content.splice(12..12, *b"LIST\x03\0\0\0abc\0");
        assert_eq!(look("a.wav", &content).unwrap().extension, "wav");
    }

    #[test]
    fn only_a_file_that_can_be_read_is_a_sound() {
        let scratch = Scratch::new();
        for name in ["", "missing.wav"] {
            let why = look_at(&scratch.path(name)).unwrap_err();
            assert!(why.starts_with("Cannot read \u{201c}"), "{why}");
        }
    }

    #[test]
    fn a_pad_is_called_like_its_file() {
        for (file, name) in [
            ("Air horn.wav", "Air horn"),
            ("v1.2.wav", "v1.2"),
            (" Tür 😀 .wav", "Tür"),
            ("日本.wav", "Sound"),
            ("a\nb.wav", "ab"),
        ] {
            assert_eq!(look(file, &wav(1)).unwrap().name, name);
        }
        let long = look(&format!("{}.wav", "ä".repeat(60)), &wav(1)).unwrap();
        assert_eq!(long.name, "ä".repeat(40));
    }

    #[test]
    fn every_old_sound_is_kept() {
        let scratch = Scratch::new();
        let (from, folder) = (scratch.path("sound.wav"), scratch.path("state/sounds"));
        let mut kept = Vec::new();
        for content in ["one", "two", "three"] {
            fs::write(&from, content).unwrap();
            let path = keep(&folder, "AC/DC", "wav", &from).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), content);
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
            kept.push(path.file_name().unwrap().to_str().unwrap().to_owned());
        }
        let ends: Vec<_> = kept
            .iter()
            .map(|name| &name["2026-12-28".len()..])
            .collect();
        assert_eq!(ends, [" AC_DC.wav", " AC_DC 2.wav", " AC_DC 3.wav"]);
        let mode = fs::metadata(&folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);

        assert!(keep(&folder, "gone", "wav", &scratch.path("missing")).is_err());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);
    }
}
