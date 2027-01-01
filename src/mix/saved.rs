//! What the Virtual sources and the Monitor remember. Only who holds the lock writes it: the
//! service, or an app while there is none.

use std::fs;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::programs::Assignments;
use super::{Monitor, Place, Switched, VirtualSource, first_sources};
use crate::backup::replace;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// Whether the Virtual sources are on.
    pub is_on: bool,
    /// Whether System was made the default output since it was turned on. Another
    /// one after that is the choice of the user.
    pub is_claimed: bool,
    /// The default output the user had chosen before that, by name. `None` when
    /// there was no choice.
    pub before: Option<String>,
    pub sources: Vec<VirtualSource>,
    pub programs: Assignments,
    /// How many Virtual sources were added so far. Their keys count on, so that
    /// nothing outside takes a new one for one that was removed.
    pub added: u32,
    pub monitor: Monitor,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            is_on: false,
            is_claimed: false,
            before: None,
            sources: first_sources(),
            programs: Assignments::new(),
            added: 0,
            monitor: Monitor::default(),
        }
    }
}

fn path(place: &Place) -> io::Result<PathBuf> {
    Ok(place.settings()?.join("virtual-sources.json"))
}

impl Saved {
    /// What was saved. The first time it is the default.
    pub fn read(place: &Place) -> Result<Self, String> {
        let path = path(place).map_err(|e| e.to_string())?;
        let explain =
            |e: io::Error| format!("the settings cannot be read: {}: {e}", path.display());
        match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| explain(e.into())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(explain(e)),
        }
    }

    /// Turns something off while no service runs. A running one is told instead. Gives whether
    /// anything is still on.
    pub fn turn_off(place: &Place, which: Switched) -> Result<bool, String> {
        let lock = place.lock().map_err(|e| e.to_string())?;
        if lock.try_lock().is_err() {
            return Ok(true);
        }
        let mut saved = Self::read(place)?;
        let is_on = match which {
            Switched::VirtualSources => &mut saved.is_on,
            Switched::Monitor => &mut saved.monitor.is_on,
        };
        if std::mem::take(is_on) {
            saved.write(place)?;
        }
        Ok(saved.is_on || saved.monitor.is_on)
    }

    pub fn write(&self, place: &Place) -> Result<(), String> {
        let path = path(place).map_err(|e| e.to_string())?;
        let written = || {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            replace(&path, &serde_json::to_vec_pretty(self)?)
        };
        written().map_err(|e| format!("the settings cannot be saved: {}: {e}", path.display()))
    }
}
