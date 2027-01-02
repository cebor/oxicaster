//! What was started: this program, or the AppImage it is in.

use std::env;
use std::fs;
use std::io;
use std::path::PathBuf;

/// What has to be started for oxicaster to run again.
pub struct Program {
    pub path: PathBuf,
    pub options: &'static [&'static str],
    pub is_app_image: bool,
}

impl Program {
    /// Ask early: later, an update may have replaced it.
    pub fn this() -> io::Result<Self> {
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
                is_app_image: true,
            });
        }
        Ok(Self {
            path,
            options: &[],
            is_app_image: false,
        })
    }
}
