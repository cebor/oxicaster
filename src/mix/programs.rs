//! Which programs there are, and where each one plays. A program may have many
//! streams, one for each window or tab; all of them play in the same place.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::graph::Graph;
use super::{Program, SYSTEM};

/// What of a stream or its client tells which program it is.
pub const PROPERTIES: [&str; 5] = [
    BINARY,
    NAME,
    "pipewire.access.portal.app_id",
    "application.id",
    "node.name",
];
const BINARY: &str = "application.process.binary";
const NAME: &str = "application.name";

/// How long a new stream belongs to the session manager. It remembers where a
/// program played, but takes some programs for the same, so that is no choice
/// of the user.
const SETTLING: Duration = Duration::from_secs(1);

/// How long a new target stays before it counts. The end of a stream takes its
/// target away first, which is no choice either.
const PAUSE: Duration = Duration::from_millis(200);

/// A program as it is recognized.
#[derive(Clone, Debug, PartialEq)]
pub struct Identity {
    /// The same after a restart, whatever it plays.
    pub key: String,
    pub name: String,
}

/// Recognizes the program of a stream by its properties.
pub fn identify<'a>(get: impl Fn(&str) -> Option<&'a str>) -> Option<Identity> {
    let get = |key| get(key).map(str::trim).filter(|value| !value.is_empty());
    let binary = get(BINARY).map(|path| path.rsplit('/').next().unwrap_or(path));
    let name = get(NAME);
    let key = match (binary, name) {
        // The same file runs different programs.
        (Some(binary), Some(name)) if is_runtime(binary) => format!("{binary}:{name}"),
        (Some(binary), _) => binary.to_owned(),
        _ => PROPERTIES[2..]
            .iter()
            .find_map(|key| get(key))
            .or(name)?
            .to_owned(),
    };
    let shown = name
        .filter(|name| !binary.is_some_and(|binary| is_of_a_library(name, binary)))
        .or(binary)
        .unwrap_or(&key);
    let end = shown.len().saturating_sub(4);
    let shown = match (shown.get(..end), shown.get(end..)) {
        (Some(start), Some(end)) if !start.is_empty() && end.eq_ignore_ascii_case(".exe") => start,
        _ => shown,
    };
    Some(Identity {
        // In one line.
        name: shown.split_whitespace().collect::<Vec<_>>().join(" "),
        key,
    })
}

fn is_runtime(binary: &str) -> bool {
    ["wine", "python", "electron"]
        .iter()
        .any(|runtime| binary.starts_with(runtime))
        || ["java", "mono"].contains(&binary)
}

/// Whether the name is that of the part that plays the sound, not of the program.
fn is_of_a_library(name: &str, binary: &str) -> bool {
    name == "WEBRTC VoiceEngine"
        || name == "SDL Application"
        || name.starts_with("ALSA plug-in")
        || name.starts_with("PipeWire ALSA")
        || name == "Chromium" && !binary.contains("chrom")
}

/// Where a stream shall play.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// Nobody chose anything: the default output.
    Default,
    /// A Virtual source, by its key.
    Source(String),
    /// Another device, by its name.
    Elsewhere(String),
}

/// The place the user chose for a program, by the key of the program.
pub type Assignments = BTreeMap<String, Assignment>;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Assignment {
    /// To show the program while it does not run.
    name: String,
    /// The key of the Virtual source.
    place: String,
}

enum Watched {
    New {
        until: Instant,
    },
    Settled {
        target: Target,
        /// When it was found somewhere else.
        moved: Option<Instant>,
    },
}

/// Keeps the streams where they belong, and learns when the user moves them with
/// something else than oxicaster.
#[derive(Default)]
pub struct Programs {
    streams: HashMap<u32, Watched>,
}

impl Programs {
    /// Puts streams in their places. Gives the time when it wants to look again.
    pub fn turn(&mut self, graph: &mut Graph, assigned: &mut Assignments) -> Option<Instant> {
        let now = Instant::now();
        let found: Vec<_> = graph
            .streams()
            .map(|(id, program, _)| (id, program.clone()))
            .collect();
        self.streams
            .retain(|id, _| found.iter().any(|(found, _)| found == id));
        for (id, program) in &found {
            let target = graph.target(*id);
            let watched = self.streams.entry(*id).or_insert(Watched::New {
                until: now + SETTLING,
            });
            match watched {
                Watched::New { until } => {
                    let wanted = match assigned.get(&program.key) {
                        Some(assignment) => Target::Source(assignment.place.clone()),
                        // Not what the program itself asks for: that is a choice.
                        None if matches!(target, Target::Source(_)) && graph.is_moved(*id) => {
                            Target::Default
                        }
                        None => target.clone(),
                    };
                    if wanted != target {
                        graph.aim(*id, &wanted);
                    }
                    if now >= *until {
                        *watched = Watched::Settled {
                            target: wanted,
                            moved: None,
                        };
                    }
                }
                Watched::Settled {
                    target: known,
                    moved,
                } => {
                    if target == *known {
                        *moved = None;
                    } else if now.duration_since(*moved.get_or_insert(now)) >= PAUSE {
                        match &target {
                            Target::Source(place) => assign(assigned, program, place),
                            Target::Default if assigned.contains_key(&program.key) => {
                                assign(assigned, program, SYSTEM);
                            }
                            Target::Default => {}
                            Target::Elsewhere(_) => {
                                assigned.remove(&program.key);
                            }
                        }
                        self.aim_all(graph, &program.key, &target);
                    }
                }
            }
        }
        self.streams
            .values()
            .filter_map(|watched| match watched {
                Watched::New { until } => Some(*until),
                Watched::Settled { moved, .. } => moved.map(|moved| moved + PAUSE),
            })
            .min()
    }

    /// Puts a program in a place, because the user wants it there.
    pub fn assign(
        &mut self,
        graph: &mut Graph,
        assigned: &mut Assignments,
        key: &str,
        place: &str,
    ) {
        if !graph.sources().any(|source| source.key == place) {
            return;
        }
        let running = graph
            .streams()
            .map(|(_, program, _)| program)
            .find(|program| program.key == key)
            .cloned();
        if let Some(program) = running {
            assign(assigned, &program, place);
            self.aim_all(graph, key, &Target::Source(place.into()));
        } else if let Some(assignment) = assigned.get_mut(key) {
            assignment.place = place.into();
        }
    }

    /// Puts the programs of a place that goes into System.
    pub fn move_to_system(&mut self, graph: &mut Graph, assigned: &mut Assignments, place: &str) {
        let here = Target::Source(place.into());
        // Those that chose it by themselves.
        let others = graph
            .streams()
            .filter(|(id, program, _)| {
                !assigned.contains_key(&program.key) && graph.target(*id) == here
            })
            .map(|(_, program, _)| program.key.clone());
        let programs: Vec<_> = assigned
            .iter()
            .filter(|(_, assignment)| assignment.place == place)
            .map(|(key, _)| key.clone())
            .chain(others)
            .collect();
        for program in programs {
            self.assign(graph, assigned, &program, SYSTEM);
        }
    }

    /// Moves all streams of a program. Those that are not watched yet move later.
    fn aim_all(&mut self, graph: &mut Graph, key: &str, to: &Target) {
        let streams: Vec<_> = graph
            .streams()
            .filter(|(_, program, _)| program.key == key)
            .map(|(id, ..)| id)
            .collect();
        for id in streams {
            if let Some(Watched::Settled { target, moved }) = self.streams.get_mut(&id) {
                *target = to.clone();
                *moved = None;
                if graph.target(id) != *to {
                    graph.aim(id, to);
                }
            }
        }
    }
}

fn assign(assigned: &mut Assignments, program: &Identity, place: &str) {
    let assignment = Assignment {
        name: program.name.clone(),
        place: place.into(),
    };
    assigned.insert(program.key.clone(), assignment);
}

/// The programs that have a stream or a place, by name.
pub fn list(graph: &Graph, assigned: &Assignments) -> Vec<Program> {
    let mut programs: BTreeMap<_, _> = assigned
        .iter()
        .map(|(key, assignment)| {
            let program = Program {
                key: key.clone(),
                name: assignment.name.clone(),
                place: Some(assignment.place.clone()),
                is_playing: false,
            };
            (key.clone(), program)
        })
        .collect();
    for (id, program, is_playing) in graph.streams() {
        programs
            .entry(program.key.clone())
            .or_insert_with(|| Program {
                key: program.key.clone(),
                name: program.name.clone(),
                place: match graph.target(id) {
                    Target::Source(place) => Some(place),
                    Target::Default => graph.is_chosen().then(|| SYSTEM.into()),
                    Target::Elsewhere(_) => None,
                },
                is_playing: false,
            })
            .is_playing |= is_playing;
    }
    let mut programs: Vec<_> = programs.into_values().collect();
    programs.sort_by_cached_key(|program| (program.name.to_lowercase(), program.key.clone()));
    programs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(properties: &[(&str, &str)]) -> Option<(String, String)> {
        let get = |key: &str| {
            let property = properties.iter().find(|(name, _)| *name == key);
            property.map(|(_, value)| *value)
        };
        identify(get).map(|program| (program.key, program.name))
    }

    fn some(key: &str, name: &str) -> Option<(String, String)> {
        Some((key.into(), name.into()))
    }

    #[test]
    fn a_program_is_the_same_whatever_it_plays() {
        let firefox = |title| {
            found(&[
                (BINARY, "firefox"),
                (NAME, "Firefox"),
                ("media.name", title),
                ("node.name", title),
            ])
        };
        assert_eq!(firefox("A video"), some("firefox", "Firefox"));
        assert_eq!(firefox("A video"), firefox("Another tab"));
        assert_eq!(
            found(&[(BINARY, "/usr/lib/firefox/firefox"), (NAME, "Firefox")]),
            firefox("A video")
        );
    }

    #[test]
    fn games_in_wine_are_told_apart() {
        let game = |name| found(&[(BINARY, "wine64-preloader"), (NAME, name)]);
        assert_eq!(
            game("Hades2.exe"),
            some("wine64-preloader:Hades2.exe", "Hades2")
        );
        assert_ne!(game("Hades2.exe"), game("Celeste.exe"));
        assert_eq!(
            found(&[(BINARY, "java"), (NAME, "Minecraft")]),
            some("java:Minecraft", "Minecraft")
        );
    }

    #[test]
    fn the_name_is_not_that_of_a_library() {
        let discord = some("Discord", "Discord");
        for name in ["WEBRTC VoiceEngine", "Chromium"] {
            assert_eq!(found(&[(BINARY, "Discord"), (NAME, name)]), discord);
        }
        assert_eq!(
            found(&[(BINARY, "chromium"), (NAME, "Chromium")]),
            some("chromium", "Chromium")
        );
        assert_eq!(
            found(&[(BINARY, "aplay"), (NAME, "ALSA plug-in [aplay]")]),
            some("aplay", "aplay")
        );
    }

    #[test]
    fn what_says_little_is_still_found() {
        assert_eq!(
            found(&[(NAME, "Music"), ("application.id", "org.example.Music")]),
            some("org.example.Music", "Music")
        );
        assert_eq!(
            found(&[(BINARY, " "), ("node.name", "tone")]),
            some("tone", "tone")
        );
        assert_eq!(found(&[(BINARY, "tool")]), some("tool", "tool"));
        assert_eq!(found(&[(BINARY, "ö"), (NAME, ".exe")]), some("ö", ".exe"));
        assert_eq!(found(&[]), None);
    }
}
