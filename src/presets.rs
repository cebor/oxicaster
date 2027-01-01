//! The mix of the sources that are no microphones: the four presets of the
//! RØDECaster App, and Custom, the user's own. The device has only the levels of
//! now, so Custom is kept on the computer while a preset is chosen.

use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::backup;
use crate::device;
use crate::settings::{self, ChannelReading, Source, Write};
use crate::state::Node;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Levels {
    pub stream: f64,
    pub headphones: f64,
    pub is_linked: bool,
}

/// The levels of the sources that are no microphones.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mix {
    pub pads: Levels,
    pub usb_1: Levels,
    pub hdmi: Levels,
    pub usb_2: Levels,
}

impl Mix {
    /// `None` when the device does not have one of them as expected.
    pub fn read(tree: &Node) -> Option<Self> {
        let channels = settings::read(tree);
        let levels = |source| {
            let channel = find(&channels, source)?;
            let (stream, headphones) = (&channel.stream, &channel.headphones);
            Some(Levels {
                stream: stream.setting.snap(stream.position?),
                headphones: headphones.setting.snap(headphones.position?),
                is_linked: channel.link.switch?,
            })
        };
        Some(Self {
            pads: levels(Source::Pads)?,
            usb_1: levels(Source::Usb1)?,
            hdmi: levels(Source::Hdmi)?,
            usb_2: levels(Source::Usb2)?,
        })
    }

    /// The writes that set all of it, in the order of the RØDECaster App. `None`
    /// like in `read`.
    pub fn writes(self, tree: &Node) -> Option<Vec<Write>> {
        let channels = settings::read(tree);
        let mut writes = Vec::with_capacity(12);
        for (source, levels) in [
            (Source::Pads, self.pads),
            (Source::Usb1, self.usb_1),
            (Source::Hdmi, self.hdmi),
            (Source::Usb2, self.usb_2),
        ] {
            let channel = find(&channels, source)?;
            writes.push(channel.link.setting.switch(tree, levels.is_linked)?);
            writes.push(channel.stream.setting.slide(tree, levels.stream)?);
            writes.push(channel.headphones.setting.slide(tree, levels.headphones)?);
        }
        Some(writes)
    }
}

fn find(channels: &[ChannelReading], source: Source) -> Option<&ChannelReading> {
    channels.iter().find(|channel| channel.source == source)
}

/// The presets of the RØDECaster App.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Preset {
    Streaming,
    Presentation,
    VideoCall,
    Gaming,
}

impl Preset {
    pub const ALL: [Self; 4] = [
        Self::Streaming,
        Self::Presentation,
        Self::VideoCall,
        Self::Gaming,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Streaming => "Streaming",
            Self::Presentation => "Presentation",
            Self::VideoCall => "Video Call",
            Self::Gaming => "Gaming",
        }
    }

    /// For the elements of the app: `video-call`.
    pub fn id(self) -> String {
        self.name().to_lowercase().replace(' ', "-")
    }

    /// What it does, in words.
    pub fn words(self) -> &'static str {
        match self {
            Self::Streaming => "Everything in the stream and in the headphones",
            Self::Presentation => "Like Streaming, but without Pads",
            Self::VideoCall => "USB 1 only in the headphones, HDMI and USB 2 silent",
            Self::Gaming => "USB 1 and HDMI only in the headphones",
        }
    }

    /// Its levels. From the USB recording of the RØDECaster App (`SPEC.md`, 4.3).
    pub fn mix(self) -> Mix {
        const BOTH: Levels = Levels {
            stream: 0.71,
            headphones: 0.71,
            is_linked: true,
        };
        const HEADPHONES: Levels = Levels {
            stream: 0.0,
            headphones: 0.71,
            is_linked: false,
        };
        const SILENT: Levels = Levels {
            stream: 0.0,
            headphones: 0.0,
            is_linked: true,
        };
        let [pads, usb_1, hdmi, usb_2] = match self {
            Self::Streaming => [BOTH, BOTH, BOTH, BOTH],
            Self::Presentation => [SILENT, BOTH, BOTH, BOTH],
            Self::VideoCall => [BOTH, HEADPHONES, SILENT, SILENT],
            Self::Gaming => [BOTH, HEADPHONES, HEADPHONES, BOTH],
        };
        Mix {
            pads,
            usb_1,
            hdmi,
            usb_2,
        }
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// `None` while Custom is chosen.
    active: Option<Preset>,
    /// Custom as it was when a preset was chosen. `None` before the first time.
    custom: Option<Mix>,
}

/// Which mix is chosen, and Custom, as the computer remembers them.
#[derive(Default)]
pub struct Presets {
    path: PathBuf,
    /// `None` when it could not be read: then presets cannot be used, and the file
    /// is left alone.
    saved: Option<Saved>,
    trouble: Option<String>,
}

impl Presets {
    pub fn read(source: &device::Source) -> Self {
        let Some(dir) = backup::directory(source) else {
            let why = "neither XDG_STATE_HOME nor HOME is set";
            return Self {
                trouble: Some(format!("Presets cannot be used: {why}.")),
                ..Self::default()
            };
        };
        let path = dir.join("presets.json");
        let saved = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::from),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Saved::default()),
            Err(e) => Err(e),
        };
        let (saved, trouble) = match saved {
            Ok(saved) => (Some(saved), None),
            Err(e) => {
                let why = format!("Presets cannot be used: {}: {e}.", path.display());
                (None, Some(why))
            }
        };
        Self {
            path,
            saved,
            trouble,
        }
    }

    pub fn is_usable(&self) -> bool {
        self.saved.is_some()
    }

    /// The chosen preset. `None` while Custom is chosen.
    pub fn active(&self) -> Option<Preset> {
        self.saved.as_ref()?.active
    }

    /// Custom as it was when a preset was chosen.
    pub fn custom(&self) -> Option<Mix> {
        self.saved.as_ref()?.custom
    }

    /// What went wrong with the file.
    pub fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }

    /// Chooses a preset while the device has the mix `now`, which is Custom if that
    /// was chosen. False when Custom is not safe: then the preset must not be sent.
    pub fn choose(&mut self, preset: Preset, now: Mix) -> bool {
        let Some(old) = &self.saved else {
            return false;
        };
        let next = Saved {
            active: Some(preset),
            custom: if old.active.is_none() {
                Some(now)
            } else {
                old.custom
            },
        };
        if next != *old
            && let Err(e) = self.write(&next)
        {
            self.trouble = Some(format!(
                "The preset was not chosen, because Custom could not be saved: {}: {e}.",
                self.path.display()
            ));
            return false;
        }
        self.saved = Some(next);
        self.trouble = None;
        true
    }

    /// Chooses Custom, which the device has again. From now on, what the faders are
    /// is Custom.
    pub fn choose_custom(&mut self) {
        let Some(saved) = &mut self.saved else {
            return;
        };
        saved.active = None;
        let next = saved.clone();
        self.trouble = self.write(&next).err().map(|e| {
            format!(
                "It could not be saved that Custom is chosen: {}: {e}.",
                self.path.display()
            )
        });
    }

    fn write(&self, saved: &Saved) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        }
        backup::replace(&self.path, &serde_json::to_vec_pretty(saved)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples::{set, streamer_x};
    use crate::state::Value;

    #[test]
    fn the_writes_of_a_preset_give_its_mix() {
        for preset in Preset::ALL {
            let mut tree = streamer_x();
            // These are redacted.
            for node in [129, 139, 149, 169] {
                let level = Value::Text("0.5|-1".into());
                set(&mut tree, &[node], "mixLevelWithAnchor", level);
            }
            for write in preset.mix().writes(&tree).unwrap() {
                let (path, change) = write.change();
                assert!(tree.apply(&path, change));
            }
            assert_eq!(Mix::read(&tree), Some(preset.mix()), "{preset:?}");
        }
    }
}
