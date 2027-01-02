//! Newer versions of oxicaster: finding, checking and installing them.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use pgp::composed::{Deserializable, DetachedSignature, SignedPublicKey};
use rustix::fs::{Access, access};
use sha2::{Digest, Sha256};
use ureq::{Agent, Body};

use crate::program::Program;

/// The key that the releases are signed with.
const KEY: &str = include_str!("../packaging/release-key.asc");

/// The largest answers that are taken.
const SMALL: u64 = 64 * 1024;
const LARGE: u64 = 200 * 1024 * 1024;

/// Where newer versions come from.
#[derive(Clone)]
pub enum Feed {
    GitHub,
    /// This URL stands in for the releases on GitHub, and brings its own key. For tests.
    At(String),
}

impl Feed {
    fn url(&self, path: &str) -> String {
        match self {
            Self::GitHub => format!("{}/releases/{path}", env!("CARGO_PKG_REPOSITORY")),
            Self::At(base) => format!("{base}/{path}"),
        }
    }

    fn agent(&self, timeout: Duration) -> Agent {
        let config = Agent::config_builder()
            .user_agent("oxicaster")
            .timeout_connect(Some(Duration::from_secs(30)))
            .timeout_per_read(Some(Duration::from_secs(60)))
            .timeout_global(Some(timeout));
        match self {
            Self::GitHub => config.https_only(true),
            Self::At(_) => config.proxy(None),
        }
        .build()
        .into()
    }

    fn get(&self, path: &str, timeout: Duration) -> Result<Body, String> {
        let answer = self.agent(timeout).get(self.url(path)).call();
        Ok(answer.map_err(|e| e.to_string())?.into_body())
    }

    /// A small text.
    fn text(&self, path: &str) -> Result<String, String> {
        let mut body = self.get(path, Duration::from_secs(60))?;
        let text = body.with_config().limit(SMALL).read_to_string();
        text.map_err(|e| e.to_string())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

impl FromStr for Version {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let mut parts = text.split('.').map(|part| {
            // A number may have a sign for Rust.
            let is_number = part.bytes().all(|b| b.is_ascii_digit());
            part.parse().ok().filter(|_| is_number).ok_or(())
        });
        let mut next = || parts.next().ok_or(())?;
        let version = Self([next()?, next()?, next()?]);
        parts.next().is_none().then_some(version).ok_or(())
    }
}

/// A version that our key has signed.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    /// The SHA-256 of its AppImage.
    sum: [u8; 32],
}

/// How a newer version takes the place of this one.
#[derive(Clone)]
pub enum Install {
    /// This AppImage is replaced.
    Replace(PathBuf),
    /// Only the user can do it.
    ByHand,
}

/// `None` for a build in the target directory of cargo, which has no releases.
pub fn how(program: &Program) -> Option<Install> {
    if !program.is_app_image {
        let mut dirs = program.path.ancestors();
        let is_build = dirs.any(|dir| dir.join("CACHEDIR.TAG").exists());
        return (!is_build).then_some(Install::ByHand);
    }
    // A link to it stays one.
    let image = fs::canonicalize(&program.path).ok()?;
    let may_write = access(image.parent()?, Access::WRITE_OK | Access::EXEC_OK).is_ok();
    Some(if may_write {
        Install::Replace(image)
    } else {
        Install::ByHand
    })
}

/// The newest release, if it is newer than this program.
pub fn newer(feed: &Feed) -> Result<Option<Release>, String> {
    // GitHub sends this on to the newest release.
    let sums = feed.text("latest/download/SHA256SUMS")?;
    let signature = feed.text("latest/download/SHA256SUMS.asc")?;
    let release = match feed {
        Feed::GitHub => signed(&sums, &signature, KEY),
        Feed::At(_) => signed(&sums, &signature, &feed.text("release-key.asc")?),
    }?;
    Ok(Some(release).filter(|release| is_newer(release.version)))
}

fn is_newer(version: Version) -> bool {
    env!("CARGO_PKG_VERSION")
        .parse()
        .is_ok_and(|this: Version| version > this)
}

/// The release with these checksums, if the key has signed them.
fn signed(sums: &str, signature: &str, key: &str) -> Result<Release, String> {
    let verified = || {
        let (signature, _) = DetachedSignature::from_string(signature)?;
        let (key, _) = SignedPublicKey::from_string(key)?;
        signature.verify(&key.primary_key, sums.as_bytes())
    };
    verified().map_err(|e| format!("the signature is not right: {e}"))?;
    sums.lines()
        .find_map(release)
        .ok_or_else(|| "the release has no AppImage".into())
}

/// Reads a line such as `<64 hex digits>  oxicaster-1.2.3-x86_64.AppImage`.
fn release(line: &str) -> Option<Release> {
    let (digits, name) = line.split_once("  ")?;
    let version = name
        .strip_prefix("oxicaster-")?
        .strip_suffix("-x86_64.AppImage")?;
    if digits.len() != 64 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut sum = [0; 32];
    for (byte, at) in sum.iter_mut().zip((0..64).step_by(2)) {
        *byte = u8::from_str_radix(&digits[at..at + 2], 16).ok()?;
    }
    Some(Release {
        version: version.parse().ok()?,
        sum,
    })
}

/// Puts the AppImage of this release in the place of `image`. That one stays as it is
/// until the new one is complete and checked, and programs that run from it go on.
pub fn install(feed: &Feed, release: &Release, image: &Path) -> Result<(), String> {
    let version = release.version;
    let path = format!("download/v{version}/oxicaster-{version}-x86_64.AppImage");
    let body = feed.get(&path, Duration::from_secs(30 * 60))?;
    let mut download = body.into_with_config().limit(LARGE).reader();

    let name = image.file_name().unwrap_or_default().to_string_lossy();
    let beside = image.with_file_name(format!(".{name}.{}", std::process::id()));
    let _ = fs::remove_file(&beside);
    let mut fetched = || {
        let mut new = File::create_new(&beside)?;
        if copy(&mut download, &mut new)? != release.sum {
            return Err(io::Error::other("the download is not the signed file"));
        }
        new.set_permissions(fs::metadata(image)?.permissions())?;
        new.sync_all()?;
        fs::rename(&beside, image)
    };
    let installed = fetched();
    if installed.is_err() {
        let _ = fs::remove_file(&beside);
    }
    installed.map_err(|e| e.to_string())
}

/// Copies everything, and gives its SHA-256.
fn copy(from: &mut impl Read, to: &mut File) -> io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    let mut part = vec![0; 64 * 1024];
    loop {
        match from.read(&mut part) {
            Ok(0) => return Ok(hash.finalize().into()),
            Ok(length) => {
                hash.update(&part[..length]);
                to.write_all(&part[..length])?;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

/// The page that tells what is new in this version.
pub fn page(version: Version) -> String {
    format!("{}/releases/tag/v{version}", env!("CARGO_PKG_REPOSITORY"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both are from the real release 0.3.1.
    const SUMS: &str = include_str!("../tests/fixtures/updates/v0.3.1/SHA256SUMS");
    const SIGNATURE: &str = include_str!("../tests/fixtures/updates/v0.3.1/SHA256SUMS.asc");

    #[test]
    fn a_real_release_is_signed_with_the_key() {
        let release = signed(SUMS, SIGNATURE, KEY).unwrap();
        assert_eq!(release.version, Version([0, 3, 1]));
        assert_eq!(release.sum[..3], [0x3e, 0xe0, 0x38]);
    }

    #[test]
    fn a_changed_byte_or_another_key_is_refused() {
        let changed = SUMS.replacen("0.3.1", "0.3.9", 1);
        assert!(signed(&changed, SIGNATURE, KEY).is_err());
        let other = include_str!("../tests/fixtures/updates/release-key.asc");
        assert!(signed(SUMS, SIGNATURE, other).is_err());
    }

    #[test]
    fn versions_compare_by_their_numbers() {
        let version = |text: &str| text.parse::<Version>();
        assert!(version("0.3.10") > version("0.3.9"));
        assert!(version("1.0.0") > version("0.9.9"));
        for text in ["1.2", "1.2.3.4", "1.2.3-rc1", "1..3", "+1.2.3", ""] {
            assert!(version(text).is_err(), "{text}");
        }
    }

    #[test]
    fn only_a_newer_version_is_offered() {
        let this: Version = env!("CARGO_PKG_VERSION").parse().unwrap();
        let Version([major, minor, patch]) = this;
        assert!(!is_newer(this));
        assert!(!is_newer(Version([0, 0, 9])));
        assert!(is_newer(Version([major, minor, patch + 1])));
    }
}
