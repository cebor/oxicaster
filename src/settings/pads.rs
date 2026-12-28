//! The settings of the pads, clearing them, making them and giving them sounds. A
//! pad never gets another `padType`: to change its type, it is cleared and a new
//! one is made.
//!
//! Source: the USB recordings of the RØDECaster App of 2026-12-27 and 28, see
//! `SPEC.md` 4.7. A pad and its voice effects are found by `padIdx` and
//! `effectsIdx`.

use std::mem::discriminant;
use std::path::Path;

use super::{
    Control, Edit, Group, Nodes, Owner, Place, Property, Question, Reading, Setting, Spot, Unit,
    Write, changeable,
};
use crate::state::{Node, Value};

/// The most banks there can be, according to the release notes of firmware 1.1.5.
const BANKS: usize = 16;
const PADS_PER_BANK: usize = 4;

const SOUND: i32 = 1;
const EFFECT: i32 = 2;
const MIXER: i32 = 3;
const MIDI: i32 = 4;

const CENSOR: i32 = 0;
const FADE: i32 = 2;
const DUCKING: i32 = 4;

const MOMENTARY: i32 = 0;
const LATCHING: i32 = 1;

const CONTROL_CHANGE: i32 = 0;
const NOTE_MESSAGE: i32 = 1;

const PRESS: i32 = 0;
const RELEASE: i32 = 1;
const BOTH: i32 = 2;

/// Where the device has the files of the pads. In transfer mode, the computer sees
/// it as the folder `pads` of a drive.
pub const STORAGE: &str = "/Application/emmc-data/pads/";

const FILE: &str = "padFilePath";

/// The part of a path below `STORAGE`, such as `9/sound.wav`. `None` when the path
/// is not that of a file in a folder there.
pub fn in_storage(path: &str) -> Option<&str> {
    let below = path.strip_prefix(STORAGE)?;
    let is_name = |name: &str| !matches!(name, "" | "." | "..") && !name.contains('/');
    let (folder, file) = below.split_once('/')?;
    (is_name(folder) && is_name(file)).then_some(below)
}

/// The most characters a name was seen with.
pub const NAME_LENGTH: usize = 40;

/// Whether a character may be typed into a name. The recording has only those of
/// up to two bytes.
pub fn can_be_in_name(c: char) -> bool {
    !c.is_control() && c.len_utf8() <= 2
}

/// What a pad can be made as.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// It needs a file: `Slot::load`.
    Sound,
    Effect,
    Mixer,
    Midi,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Sound, Self::Effect, Self::Mixer, Self::Midi];

    pub fn name(self) -> &'static str {
        match self {
            Self::Sound => "Sound pad",
            Self::Effect => "Effect pad",
            Self::Mixer => "Mixer pad",
            Self::Midi => "MIDI pad",
        }
    }

    /// Also the word in the name of a new pad.
    pub fn short(self) -> &'static str {
        match self {
            Self::Sound => "Sound",
            Self::Effect => "Effect",
            Self::Mixer => "Mixer",
            Self::Midi => "MIDI",
        }
    }

    /// For the elements of the app.
    pub fn id(self) -> &'static str {
        match self {
            Self::Sound => "sound",
            Self::Effect => "effect",
            Self::Mixer => "mixer",
            Self::Midi => "midi",
        }
    }

    fn code(self) -> i32 {
        match self {
            Self::Sound => SOUND,
            Self::Effect => EFFECT,
            Self::Mixer => MIXER,
            Self::Midi => MIDI,
        }
    }
}

/// The properties of a new pad, in the order of the RØDECaster App.
fn new_pad(index: i32) -> Vec<(&'static str, Value)> {
    use Value::{Bool, Double, Int};
    let text = || Value::Text(String::new());
    vec![
        ("padColourIndex", Int(0)),
        ("padActive", Bool(false)),
        ("padLoop", Bool(false)),
        ("padReplay", Bool(false)),
        ("padType", Int(0)),
        ("padName", text()),
        ("padProgress", Double(0.0)),
        ("padFilePath", text()),
        ("padPlayMode", Int(0)),
        ("padEnvStart", Double(0.0)),
        ("padEnvFadeIn", Double(0.0)),
        ("padEnvFadeOut", Double(0.0)),
        ("padEnvStop", Double(0.0)),
        ("padMixerMode", Int(CENSOR)),
        ("padMixerTriggerMode", Int(MOMENTARY)),
        ("padMixerCensorCustom", Bool(false)),
        ("padMixerCensorFilePath", text()),
        ("padMixerFadeInSeconds", Double(0.0)),
        ("padMixerFadeOutSeconds", Double(0.0)),
        ("padMixerFadeExcludeHost", Bool(false)),
        ("padMixerBackChannelMic2", Bool(false)),
        ("padMixerBackChannelMic3", Bool(false)),
        ("padMixerBackChannelMic4", Bool(false)),
        ("padMixerBackChannelUsb1Comms", Bool(false)),
        ("padMixerBackChannelUsb2Main", Bool(false)),
        ("padMixerBackChannelBluetooth", Bool(false)),
        ("padMixerBackChannelCallMe1", Bool(false)),
        ("padMixerBackChannelCallMe2", Bool(false)),
        ("padMixerBackChannelCallMe3", Bool(false)),
        ("padRCVSyncPadType", Int(0)),
        ("padEffectInput", Int(0)),
        ("padEffectTriggerMode", Int(MOMENTARY)),
        ("padSIPPhoneBookEntry", Int(0)),
        ("padSIPCallSlot", Int(0)),
        ("padSIPFlashState", Int(0)),
        ("padSIPQdLock", Bool(false)),
        ("padTriggerMode", Int(LATCHING)),
        ("padTriggerSend", Int(BOTH)),
        ("padTriggerType", Int(CONTROL_CHANGE)),
        ("padTriggerCustom", Bool(false)),
        ("padTriggerControl", Int(index)),
        ("padTriggerChannel", Int(1)),
        ("padTriggerOn", Int(127)),
        ("padTriggerOff", Int(0)),
        ("padIsInternal", Bool(false)),
        ("padGain", Double(-12.0)),
        ("padIdx", Int(index)),
    ]
}

/// The voice effects of a new pad, in the order of the RØDECaster App.
fn new_voices(index: i32) -> Vec<(&'static str, Value)> {
    use Value::{Bool, Double, Int};
    vec![
        ("reverbOn", Bool(false)),
        ("reverbMix", Double(0.5)),
        ("reverbLowCut", Double(0.6661456227302551)),
        ("reverbHighCut", Double(0.3333245515823364)),
        ("reverbModel", Double(0.6000000238418579)),
        ("echoOn", Bool(false)),
        ("echoLowCut", Double(0.5)),
        ("echoHighCut", Double(0.5)),
        ("echoDelay", Double(0.16500000655651093)),
        ("echoMix", Double(0.5)),
        ("echoDecay", Double(0.5)),
        ("pitchShiftOn", Bool(false)),
        (SEMITONES, Double(7.0)),
        ("distortionOn", Bool(false)),
        ("distortionIntensity", Double(0.699999988079071)),
        ("robotOn", Bool(false)),
        ("robotMix", Double(0.0)),
        ("robotLevel", Double(0.0)),
        ("voiceDisguiseOn", Bool(false)),
        ("effectsIdx", Int(index)),
    ]
}

/// Where a new pad goes.
struct Room<'a> {
    pads: (usize, &'a Node),
    voices: (usize, &'a Node),
    /// The voice effects an earlier pad left at this place, and their path.
    left: Option<(Spot, &'a Node)>,
}

/// The place of a pad, its `padIdx`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot(usize);

impl Slot {
    /// Both from 0. `position` runs down the first column, then down the second.
    pub fn new(bank: usize, position: usize) -> Self {
        Self(bank * PADS_PER_BANK + position)
    }

    pub fn bank(self) -> usize {
        self.0 / PADS_PER_BANK
    }

    pub fn position(self) -> usize {
        self.0 % PADS_PER_BANK
    }

    pub fn index(self) -> usize {
        self.0
    }

    /// For the elements of the app: `pad-9`.
    pub fn id(self) -> String {
        format!("pad-{}", self.0)
    }

    /// Such as `Bank 3, bottom left`.
    pub fn name(self) -> String {
        let position = match self.position() {
            0 => "top left",
            1 => "bottom left",
            2 => "top right",
            _ => "bottom right",
        };
        format!("Bank {}, {position}", self.bank() + 1)
    }

    fn setting(self, property: &'static Property) -> Setting {
        Setting {
            owner: Owner::Pad(self),
            property,
        }
    }

    /// The `PAD` nodes with this `padIdx`. There should be one or none.
    fn pads<'a>(self, nodes: &Nodes<'a>) -> impl Iterator<Item = &'a Node> + use<'a> {
        nodes
            .all_nested("SOUNDPADS", "PAD", "padIdx", self.0 as i32)
            .map(|(_, node)| node)
    }

    pub(super) fn node<'a>(self, place: &Place, nodes: &Nodes<'a>) -> Option<(Spot, &'a Node)> {
        let id = self.0 as i32;
        match place {
            Place::Pad => nodes.nested("SOUNDPADS", "PAD", "padIdx", id),
            Place::Voice => nodes.nested("PADEFFECTS", "EFFECTS_PARAMETERS", "effectsIdx", id),
            Place::Ducker => nodes
                .named("DUCKER")
                .next()
                .map(|(index, node)| (Spot { index, child: None }, node)),
            _ => None,
        }
    }

    /// A number of the pad itself, not checked any further.
    fn code(self, name: &str, nodes: &Nodes) -> Option<i32> {
        match self.node(&Place::Pad, nodes)?.1.property(name)? {
            Value::Int(code) => Some(*code),
            _ => None,
        }
    }

    /// Whether anything of the pad may be changed.
    pub(super) fn is_open(self, nodes: &Nodes) -> bool {
        matches!(
            self.code("padType", nodes),
            Some(SOUND | EFFECT | MIXER | MIDI)
        )
    }

    /// The path of the sound of a sound pad on the device. `None` when it has none.
    pub fn file(self, tree: &Node) -> Option<String> {
        let nodes = Nodes::new(tree);
        let (_, node) = self.node(&Place::Pad, &nodes)?;
        let is_sound = node.property("padType") == Some(&Value::Int(SOUND));
        match node.property(FILE)? {
            Value::Text(path) if is_sound && !path.is_empty() => Some(path.clone()),
            _ => None,
        }
    }

    /// The same if the computer sees the file in transfer mode.
    pub fn known_file(self, tree: &Node) -> Option<String> {
        self.file(tree).filter(|_| self.has_known_file(tree))
    }

    /// Whether the sound of the pad is where the computer sees it, if it has one.
    fn has_known_file(self, tree: &Node) -> bool {
        let nodes = Nodes::new(tree);
        let is_internal = self
            .node(&Place::Pad, &nodes)
            .is_some_and(|(_, node)| node.property("padIsInternal") == Some(&Value::Bool(true)));
        !is_internal
            && self
                .file(tree)
                .is_none_or(|path| in_storage(&path).is_some())
    }

    /// The write that takes the pad away: its node goes away, the voice effects
    /// stay, like in the RØDECaster App. `None` for a pad that cannot be changed,
    /// and where the recording shows no such case: a pad that is active, or a mixer
    /// pad that plays a sound of its own.
    fn take_away(self, tree: &Node) -> Option<Write> {
        let nodes = Nodes::new(tree);
        let (spot, node) = self.node(&Place::Pad, &nodes)?;
        let is_off = |name| node.property(name) == Some(&Value::Bool(false));
        if !self.is_open(&nodes) || !is_off("padActive") || !is_off("padMixerCensorCustom") {
            return None;
        }
        let index = spot.child?;
        Write::new(Group::ClearPads, vec![spot.index], Edit::Remove { index })
    }

    /// The write that clears the pad. `None` also for one with a sound, whose file
    /// has to go too: `clear_sound`.
    pub fn clear(self, tree: &Node) -> Option<Write> {
        self.take_away(tree).filter(|_| self.file(tree).is_none())
    }

    /// The writes that clear a pad with a sound. They leave the file. `None` when
    /// the file is not where it is expected, and like in `clear`.
    pub fn clear_sound(self, tree: &Node) -> Option<Vec<Write>> {
        self.known_file(tree)?;
        let clear = self.take_away(tree)?;
        Some(vec![self.set_text(tree, FILE, "")?, clear])
    }

    /// Whether the pad can be cleared, with or without a sound.
    pub fn can_clear(self, tree: &Node) -> bool {
        self.clear(tree).is_some() || self.clear_sound(tree).is_some()
    }

    /// The write that sets a text of a sound pad. `None` when it has no such text.
    fn set_text(self, tree: &Node, name: &'static str, text: &str) -> Option<Write> {
        let (spot, node) = self.node(&Place::Pad, &Nodes::new(tree))?;
        let Some(Value::Text(_)) = node.property(name) else {
            return None;
        };
        let value = Value::Text(text.to_owned());
        Write::new(Group::Sounds, spot.path(), Edit::Set { name, value })
    }

    /// What to ask before the pad is cleared. Its sound goes to `folder`.
    pub fn clear_question(self, tree: &Node, folder: &Path) -> Option<Question> {
        self.can_clear(tree).then_some(())?;
        Some(Question {
            text: format!(
                "Clear {} on bank {}? Its name, color and values are lost. oxicaster cannot \
                 bring them back.{}",
                self.quoted(tree),
                self.bank() + 1,
                self.keeping(tree, folder)
            ),
            confirm: "Clear pad",
        })
    }

    /// The end of a question about a pad whose sound goes away.
    fn keeping(self, tree: &Node, folder: &Path) -> String {
        self.file(tree)
            .map(|_| format!(" Its sound is saved in {} first.", folder.display()))
            .unwrap_or_default()
    }

    /// Whether a sound can be loaded here: on an empty place, or on a pad, which may
    /// become a sound pad by that.
    pub fn can_load(self, tree: &Node) -> bool {
        match self.kind(tree) {
            None => self.can_make(tree),
            Some(Kind::Sound) => self.replace_sound(tree, "", "").is_some(),
            Some(_) => self.clear(tree).is_some() && self.why_closed(tree).is_none(),
        }
    }

    /// The writes that give an empty place or a sound pad the file with this path on
    /// the device. `None` where that is not possible; other pads are cleared first.
    /// `color` is like in `make`; a sound pad keeps its own.
    pub fn load(
        self,
        tree: &Node,
        path: &str,
        name: &str,
        color: Option<usize>,
    ) -> Option<Vec<Write>> {
        in_storage(path)?;
        if self.is_taken(tree) {
            return self.replace_sound(tree, path, name);
        }
        self.add_pad(
            tree,
            vec![
                ("padType", Value::Int(SOUND)),
                ("padEnvStop", Value::Double(1.0)),
                ("padEnvFadeOut", Value::Double(1.0)),
                (NAME.name, Value::Text(name.to_owned())),
                (COLOR.name, self.new_color(color)),
                (FILE, Value::Text(path.to_owned())),
            ],
        )
    }

    fn replace_sound(self, tree: &Node, path: &str, name: &str) -> Option<Vec<Write>> {
        let (_, node) = self.node(&Place::Pad, &Nodes::new(tree))?;
        let can_change = self.kind(tree) == Some(Kind::Sound)
            && node.property("padActive") == Some(&Value::Bool(false))
            && self.has_known_file(tree);
        if !can_change {
            return None;
        }
        let mut writes = vec![
            self.set_text(tree, FILE, "")?,
            self.set_text(tree, FILE, path)?,
            self.set_text(tree, NAME.name, name)?,
        ];
        writes.last_mut()?.asks_for_state = true;
        Some(writes)
    }

    /// What to ask before `file` replaces what the pad has. `None` on an empty
    /// place, and where nothing can be loaded.
    pub fn load_question(self, tree: &Node, file: &str, folder: &Path) -> Option<Question> {
        let kind = self.kind(tree).filter(|_| self.can_load(tree))?;
        let called = self.quoted(tree);
        let bank = self.bank() + 1;
        Some(if kind == Kind::Sound {
            Question {
                text: format!(
                    "Replace the sound of {called} on bank {bank} with \u{201c}{file}\u{201d}? \
                     It gets the name of the file.{}",
                    self.keeping(tree, folder)
                ),
                confirm: "Replace sound",
            }
        } else {
            Question {
                text: format!(
                    "Change {called} on bank {bank} to a sound pad with \
                     \u{201c}{file}\u{201d}? It keeps its color. Its name and values are lost; \
                     oxicaster cannot bring them back."
                ),
                confirm: "Change pad",
            }
        })
    }

    /// Whether any pad plays this file. The drive makes no difference between small
    /// and capital letters.
    pub fn uses_file(tree: &Node, path: &str) -> bool {
        let path = path.to_lowercase();
        Nodes::new(tree)
            .named("SOUNDPADS")
            .flat_map(|(_, pads)| &pads.children)
            .flat_map(|pad| [FILE, "padMixerCensorFilePath"].map(|name| pad.property(name)))
            .any(|used| matches!(used, Some(Value::Text(used)) if used.to_lowercase() == path))
    }

    /// The name of the pad. `None` when it has none.
    pub fn called(self, tree: &Node) -> Option<String> {
        self.setting(&NAME)
            .text(tree)
            .filter(|name| !name.is_empty())
    }

    /// The pad in a question: its name in quotes, if it has one.
    fn quoted(self, tree: &Node) -> String {
        self.called(tree)
            .map_or("this pad".into(), |name| format!("\u{201c}{name}\u{201d}"))
    }

    /// What the pad is, if it is one that can be made.
    pub fn kind(self, tree: &Node) -> Option<Kind> {
        let code = self.code("padType", &Nodes::new(tree))?;
        Kind::ALL.into_iter().find(|kind| kind.code() == code)
    }

    /// `None` when the pads in the state tree are not laid out as expected.
    fn room<'a>(self, nodes: &Nodes<'a>) -> Option<Room<'a>> {
        let only = |name| {
            let mut found = nodes.named(name);
            found.next().filter(|_| found.next().is_none())
        };
        let (pads, voices) = (only("SOUNDPADS")?, only("PADEFFECTS")?);
        let all_are = |parent: &Node, name: &str, key: &str| {
            parent
                .children
                .iter()
                .all(|node| node.name == name && matches!(node.property(key), Some(Value::Int(_))))
        };
        if !all_are(pads.1, "PAD", "padIdx")
            || !all_are(voices.1, "EFFECTS_PARAMETERS", "effectsIdx")
        {
            return None;
        }
        let id = self.0 as i32;
        let mut blocks = nodes.all_nested("PADEFFECTS", "EFFECTS_PARAMETERS", "effectsIdx", id);
        let left = blocks.next();
        if blocks.next().is_some() {
            return None;
        }
        let is_known = left.is_none_or(|(_, block)| {
            new_voices(id).iter().all(|(name, new)| {
                block
                    .property(name)
                    .is_some_and(|old| discriminant(old) == discriminant(new))
            })
        });
        is_known.then_some(Room { pads, voices, left })
    }

    /// Why no pad can be made here, whether or not there is one.
    pub fn why_closed(self, tree: &Node) -> Option<&'static str> {
        self.room(&Nodes::new(tree))
            .is_none()
            .then_some("The pads on the device are not as oxicaster knows them, so it makes none.")
    }

    pub fn can_make(self, tree: &Node) -> bool {
        !self.is_taken(tree) && self.why_closed(tree).is_none()
    }

    /// The writes that make a pad on this empty place, in the order of the
    /// RØDECaster App. `None` where none can be made, and for a sound pad. `color` is
    /// that of the pad it replaces; without one, it gets the usual one of the place.
    pub fn make(self, tree: &Node, kind: Kind, color: Option<usize>) -> Option<Vec<Write>> {
        let mut own = match kind {
            Kind::Sound => return None,
            Kind::Effect => vec![
                ("padEffectInput", Value::Int(7)),
                (EFFECT_TRIGGER.name, Value::Int(LATCHING)),
            ],
            Kind::Mixer | Kind::Midi => Vec::new(),
        };
        let name = format!("{}{}", kind.short(), self.0 + 1);
        own.extend([
            ("padType", Value::Int(kind.code())),
            (NAME.name, Value::Text(name)),
            (COLOR.name, self.new_color(color)),
        ]);
        self.add_pad(tree, own)
    }

    fn new_color(self, color: Option<usize>) -> Value {
        Value::Int(color.unwrap_or(self.0 % 12) as i32)
    }

    /// Which of the colors the pad has. `None` for an unexpected one.
    pub fn color(self, tree: &Node) -> Option<usize> {
        let (_, node) = self.node(&Place::Pad, &Nodes::new(tree))?;
        COLOR.unit.chosen(node.property(COLOR.name)?)
    }

    /// The writes that add a pad on this empty place: what all new pads have, then
    /// its own properties.
    fn add_pad(self, tree: &Node, own: Vec<(&'static str, Value)>) -> Option<Vec<Write>> {
        if !self.can_make(tree) {
            return None;
        }
        let index = self.0 as i32;
        let Room { pads, voices, left } = self.room(&Nodes::new(tree))?;
        let write = |path, edit| Write::new(Group::MakePads, path, edit);
        let set = |path: &[usize], (name, value)| write(path.to_vec(), Edit::Set { name, value });
        // A new last child of this node, with its properties.
        let add = |(parent, node): (usize, &Node), name, properties: Vec<_>| {
            let child = node.children.len();
            let edit = Edit::Add {
                index: child,
                node: name,
            };
            let path = [parent, child];
            std::iter::once(write(vec![parent], edit))
                .chain(properties.into_iter().map(|property| set(&path, property)))
                .collect::<Option<Vec<_>>>()
        };

        let mut writes = Vec::new();
        if let Some((spot, block)) = left {
            for (name, value) in new_voices(index) {
                if block.property(name) != Some(&value) {
                    writes.push(set(&spot.path(), (name, value))?);
                }
            }
        }
        writes.extend(add(pads, "PAD", new_pad(index))?);
        if left.is_none() {
            writes.extend(add(voices, "EFFECTS_PARAMETERS", new_voices(index))?);
        }

        let pad = [pads.0, pads.1.children.len()];
        for property in own {
            writes.push(set(&pad, property)?);
        }
        writes.last_mut()?.asks_for_state = true;
        Some(writes)
    }

    /// Whether the pad can be replaced by a new one of this other kind.
    pub fn can_become(self, tree: &Node, kind: Kind) -> bool {
        self.kind(tree).is_some_and(|now| now != kind)
            && match kind {
                Kind::Sound => self.can_load(tree),
                _ => self.can_clear(tree) && self.why_closed(tree).is_none(),
            }
    }

    /// What to ask before the pad is replaced by a new one of this kind. `None`
    /// where that cannot be done, and for a sound pad: `load_question`.
    pub fn change_question(self, tree: &Node, kind: Kind, folder: &Path) -> Option<Question> {
        self.can_become(tree, kind).then_some(())?;
        let new = match kind {
            Kind::Sound => return None,
            Kind::Effect => "an effect pad",
            Kind::Mixer => "a mixer pad",
            Kind::Midi => "a MIDI pad",
        };
        Some(Question {
            text: format!(
                "Change {} on bank {} to {new}? It keeps its color. Its name and values are lost; \
                 oxicaster cannot bring them back.{}",
                self.quoted(tree),
                self.bank() + 1,
                self.keeping(tree, folder)
            ),
            confirm: "Change pad",
        })
    }

    /// Whether `tree` has the pad and its voice effects with the values they have
    /// in `made`. Somebody may be pressing the pad, so what that changes does not
    /// count.
    pub fn is_as_made(self, made: &Node, tree: &Node) -> bool {
        let (made, tree) = (Nodes::new(made), Nodes::new(tree));
        [Place::Pad, Place::Voice].iter().all(|place| {
            let (made, node) = match (self.node(place, &made), self.node(place, &tree)) {
                (Some((_, made)), Some((_, node))) => (made, node),
                // The sound pads the device comes with have no voice effects.
                (None, None) => return matches!(place, Place::Voice),
                _ => return false,
            };
            made.properties
                .iter()
                .filter(|(name, _)| !["padActive", "padProgress"].contains(&name.as_str()))
                .all(|(name, value)| node.property(name) == Some(value))
        })
    }

    /// Whether the place has a pad.
    pub fn is_taken(self, tree: &Node) -> bool {
        self.pads(&Nodes::new(tree)).next().is_some()
    }
}

/// What an effect pad does to a voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Voice {
    Reverb,
    Echo,
    Megaphone,
    Robot,
    Disguise,
    PitchShift,
}

impl Voice {
    pub fn name(self) -> &'static str {
        match self {
            Self::Reverb => "Reverb",
            Self::Echo => "Echo",
            Self::Megaphone => "Megaphone",
            Self::Robot => "Robot",
            Self::Disguise => "Voice disguise",
            Self::PitchShift => "Pitch shift",
        }
    }

    /// For the elements of the app: `pitch-shift`.
    pub fn id(self) -> String {
        self.name().to_lowercase().replace(' ', "-")
    }

    /// Whether it excludes the others for which this is true too.
    pub fn is_exclusive(self) -> bool {
        matches!(self, Self::Robot | Self::Disguise | Self::PitchShift)
    }
}

pub struct PadReading {
    pub slot: Slot,
    pub name: Reading,
    pub color: Reading,
    /// Whether the pad is on right now.
    pub is_active: bool,
    pub function: Function,
}

impl PadReading {
    /// Which of the colors it has. `None` for an unexpected one.
    pub fn color_index(&self) -> Option<usize> {
        self.color.choice
    }
}

/// What a press on a pad does over time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trigger {
    /// On while it is held.
    Momentary,
    /// Each press turns it on or off.
    Latching,
}

pub struct TriggerReading {
    pub reading: Reading,
    /// `None` for an unexpected value.
    pub is: Option<Trigger>,
}

#[expect(
    clippy::large_enum_variant,
    reason = "there are four pads at most, for one frame"
)]
pub enum Function {
    Sound {
        mode: Reading,
        /// What `mode` stands for. `None` for an unexpected value.
        play: Option<Play>,
        repeats: Reading,
        /// Whether the sound starts from its beginning again. Counts only in Toggle.
        replay: Reading,
        has_file: bool,
    },
    Effect {
        trigger: TriggerReading,
        voices: Vec<VoiceReading>,
    },
    Mixer {
        trigger: TriggerReading,
        mode: Reading,
        /// `None` for an unexpected mode.
        does: Option<MixerReading>,
    },
    Midi {
        trigger: TriggerReading,
        custom: Reading,
        message: Reading,
        send: Reading,
        /// What `message` and `send` stand for. `None` for an unexpected value.
        sends: Option<Message>,
        when: Option<Send>,
        /// Control or note, channel, on, off.
        values: [Reading; 4],
    },
    /// Another `padType`, or several nodes for one pad.
    Unknown,
}

/// What a mixer pad does, with the values it has for that.
#[expect(
    clippy::large_enum_variant,
    reason = "there are four pads at most, for one frame"
)]
pub enum MixerReading {
    Censor {
        trim: Reading,
        /// Whether it has another sound than the usual one.
        plays_own_sound: bool,
    },
    Fade {
        out: Reading,
        into: Reading,
        /// Whether the Microphone stays as it is.
        exclude: Reading,
    },
    Ducking {
        depth: Reading,
    },
}

/// What a press does to the sound of a pad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Play {
    Toggle,
    Hold,
    OneShot,
}

/// What a MIDI pad sends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Message {
    ControlChange,
    Note,
}

/// When a MIDI pad sends it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Send {
    PressAndRelease,
    Press,
    Release,
}

pub struct VoiceReading {
    pub voice: Voice,
    pub switch: Reading,
    pub values: Vec<Reading>,
}

impl VoiceReading {
    /// The value of a property by its name in the state tree.
    pub fn value(&self, name: &str) -> Option<&Reading> {
        self.values
            .iter()
            .find(|reading| reading.setting.property.name == name)
    }
}

/// A pad as seen from afar.
#[derive(Clone, Copy)]
pub struct Dot {
    /// Which of the colors it has. `None` for an unexpected one.
    pub color: Option<usize>,
    /// Whether the pad is on right now.
    pub is_active: bool,
}

/// The pads of a bank by position. `None` for an empty one.
pub fn read_pads(tree: &Node, bank: usize) -> [Option<PadReading>; PADS_PER_BANK] {
    let nodes = Nodes::new(tree);
    std::array::from_fn(|position| read_pad(&nodes, Slot::new(bank, position)))
}

/// The pads of the first `banks` by position, all in one go. `None` for an empty
/// place.
pub fn read_dots(tree: &Node, banks: usize) -> Vec<[Option<Dot>; PADS_PER_BANK]> {
    let mut dots = vec![[None; PADS_PER_BANK]; banks];
    let pads = Nodes::new(tree)
        .named("SOUNDPADS")
        .next()
        .into_iter()
        .flat_map(|(_, pads)| &pads.children)
        .filter(|pad| pad.name == "PAD");
    for pad in pads {
        let Some(Value::Int(index)) = pad.property("padIdx") else {
            continue;
        };
        let Ok(slot) = usize::try_from(*index).map(Slot) else {
            continue;
        };
        let Some(bank) = dots.get_mut(slot.bank()) else {
            continue;
        };
        // Like in `read_pad`, the first of several counts.
        bank[slot.position()].get_or_insert(Dot {
            color: pad
                .property(COLOR.name)
                .and_then(|color| COLOR.unit.chosen(color)),
            is_active: pad.property("padActive") == Some(&Value::Bool(true)),
        });
    }
    dots
}

fn read_pad(nodes: &Nodes, slot: Slot) -> Option<PadReading> {
    let node = slot.pads(nodes).next()?;
    let read = |property| slot.setting(property).read(nodes, None);
    let is_true = |name| node.property(name) == Some(&Value::Bool(true));
    let trigger = |property: &'static Property| TriggerReading {
        reading: read(property),
        is: match slot.code(property.name, nodes) {
            Some(MOMENTARY) => Some(Trigger::Momentary),
            Some(LATCHING) => Some(Trigger::Latching),
            _ => None,
        },
    };
    let function = match slot.code("padType", nodes) {
        Some(SOUND) => Function::Sound {
            mode: read(&PLAY_MODE),
            play: match slot.code(PLAY_MODE.name, nodes) {
                Some(TOGGLE) => Some(Play::Toggle),
                Some(HOLD) => Some(Play::Hold),
                Some(ONE_SHOT) => Some(Play::OneShot),
                _ => None,
            },
            repeats: read(&LOOP),
            replay: read(&REPLAY),
            has_file: matches!(node.property(FILE), Some(Value::Text(path)) if !path.is_empty()),
        },
        Some(EFFECT) => Function::Effect {
            trigger: trigger(&EFFECT_TRIGGER),
            voices: VOICES
                .iter()
                .map(|(voice, switch, values)| VoiceReading {
                    voice: *voice,
                    switch: read(switch),
                    values: values
                        .iter()
                        .map(|property| slot.setting(property).read(nodes, Some(voice.name())))
                        .collect(),
                })
                .collect(),
        },
        Some(MIXER) => Function::Mixer {
            trigger: trigger(&MIXER_TRIGGER),
            mode: read(&MODE),
            does: match slot.code(MODE.name, nodes) {
                Some(CENSOR) => Some(MixerReading::Censor {
                    trim: read(&TRIM),
                    plays_own_sound: is_true("padMixerCensorCustom"),
                }),
                Some(FADE) => Some(MixerReading::Fade {
                    out: read(&FADE_OUT),
                    into: read(&FADE_IN),
                    exclude: read(&EXCLUDE),
                }),
                Some(DUCKING) => Some(MixerReading::Ducking {
                    depth: read(&DEPTH),
                }),
                _ => None,
            },
        },
        Some(MIDI) => {
            let sends = match slot.code(MESSAGE.name, nodes) {
                Some(CONTROL_CHANGE) => Some(Message::ControlChange),
                Some(NOTE_MESSAGE) => Some(Message::Note),
                _ => None,
            };
            Function::Midi {
                trigger: trigger(&MIDI_TRIGGER),
                custom: read(&CUSTOM),
                message: read(&MESSAGE),
                send: read(&SEND),
                sends,
                when: match slot.code(SEND.name, nodes) {
                    Some(BOTH) => Some(Send::PressAndRelease),
                    Some(PRESS) => Some(Send::Press),
                    Some(RELEASE) => Some(Send::Release),
                    _ => None,
                },
                values: [
                    read(if sends == Some(Message::Note) {
                        &NOTE
                    } else {
                        &CONTROL
                    }),
                    read(&CHANNEL),
                    read(&ON),
                    read(&OFF),
                ],
            }
        }
        _ => Function::Unknown,
    };
    Some(PadReading {
        slot,
        name: read(&NAME),
        color: read(&COLOR),
        is_active: is_true("padActive"),
        function,
    })
}

/// The first voice effect of an effect pad that is on.
pub fn first_voice(tree: &Node, slot: Slot) -> Option<Voice> {
    let nodes = Nodes::new(tree);
    VOICES
        .iter()
        .find(|(_, switch, _)| slot.setting(switch).value(&nodes) == Some(&Value::Bool(true)))
        .map(|(voice, ..)| *voice)
}

/// How many banks the device goes through: those with pads, and an empty one.
pub fn count_banks(tree: &Node) -> usize {
    let last = Nodes::new(tree)
        .named("SOUNDPADS")
        .flat_map(|(_, pads)| &pads.children)
        .filter(|pad| pad.name == "PAD")
        .filter_map(|pad| match pad.property("padIdx") {
            Some(Value::Int(index)) => usize::try_from(*index).ok(),
            _ => None,
        })
        .max();
    last.map_or(1, |index| Slot(index).bank() + 2).min(BANKS)
}

/// The bank the buttons of the device show, from 0.
pub fn device_bank(tree: &Node) -> Option<usize> {
    match Nodes::new(tree)
        .named("GUI")
        .next()?
        .1
        .property("selectedBank")?
    {
        Value::Int(bank) => usize::try_from(*bank).ok().filter(|bank| *bank < BANKS),
        _ => None,
    }
}

impl Setting {
    /// The nearest position a hand can drag it to: a pitch goes in whole
    /// semitones, while the arrow keys take the steps between them.
    pub fn snap_by_hand(self, position: f64) -> f64 {
        if self.property.name == SEMITONES {
            // The sum turns -0.0 into 0.0.
            position.round() + 0.0
        } else {
            self.snap(position)
        }
    }

    /// Whether it is a number that can be typed.
    pub fn is_typed(self) -> bool {
        matches!(self.property.unit, Unit::Whole { .. })
    }

    /// The names it can be set to, in the order of `choose`.
    pub fn choices(self) -> impl Iterator<Item = &'static str> {
        self.property.unit.names()
    }

    /// The write that takes one of the choices. `None` when there is no such one,
    /// or the device does not have the setting as expected.
    pub fn choose(self, tree: &Node, index: usize) -> Option<Write> {
        self.write(&Nodes::new(tree), |_, _| match &self.property.unit {
            Unit::Choice(choices) => Some(Value::Int(choices.get(index)?.1)),
            Unit::Parts { names, per_one } => (index < names.len())
                .then(|| Value::Double(f64::from((index as f64 / per_one) as f32))),
            _ => None,
        })
    }

    /// The write that follows after one of the choices was taken: like the RØDECaster
    /// App, a sound that is not toggled always starts from its beginning.
    pub fn follows(self, tree: &Node, index: usize) -> Option<Write> {
        let Owner::Pad(slot) = self.owner else {
            return None;
        };
        let Unit::Choice(choices) = &self.property.unit else {
            return None;
        };
        if self.property.name != PLAY_MODE.name || choices.get(index)?.1 == TOGGLE {
            return None;
        }
        let replay = slot.setting(&REPLAY);
        (replay.value(&Nodes::new(tree)) == Some(&Value::Bool(false)))
            .then(|| replay.switch(tree, true))
            .flatten()
    }

    /// A name as the state tree has it.
    pub fn text(self, tree: &Node) -> Option<String> {
        match self.value(&Nodes::new(tree))? {
            Value::Text(text) => Some(text.clone()),
            _ => None,
        }
    }

    /// The write that sets a name. `None` for one that is too long, or like in
    /// `choose`.
    pub fn rename(self, tree: &Node, name: &str) -> Option<Write> {
        self.write(&Nodes::new(tree), |control, _| {
            let is_fine = matches!(control, Control::Text)
                && name.chars().count() <= NAME_LENGTH
                && !name.contains(char::is_control);
            is_fine.then(|| Value::Text(name.to_owned()))
        })
    }

    /// What has to be turned off before this voice effect is turned on.
    pub fn excluded(self, tree: &Node) -> Vec<Self> {
        let Owner::Pad(slot) = self.owner else {
            return Vec::new();
        };
        let is_exclusive = VOICES
            .iter()
            .any(|(voice, switch, _)| voice.is_exclusive() && switch.name == self.property.name);
        if !is_exclusive {
            return Vec::new();
        }
        let nodes = Nodes::new(tree);
        VOICES
            .iter()
            .filter(|(voice, ..)| voice.is_exclusive())
            .map(|(_, switch, _)| slot.setting(switch))
            .filter(|setting| *setting != self)
            .filter(|setting| setting.value(&nodes) == Some(&Value::Bool(true)))
            .collect()
    }

    /// `question` for a switch of a pad. The loss of the values is in the dumps
    /// around the test of 2026-12-27.
    pub(super) fn pad_question(self, is_on: bool) -> Option<Question> {
        (self.property.name == CUSTOM.name && is_on).then(|| Question {
            text: "Turning Custom off makes the device set the message of this pad to its \
                   default. Your own values are lost."
                .into(),
            confirm: "Turn off and reset",
        })
    }
}

impl Unit {
    pub(super) fn names(&self) -> impl Iterator<Item = &'static str> + use<> {
        let (choices, parts): (&'static [(&str, i32)], &'static [&str]) = match self {
            Self::Choice(choices) => (choices, &[]),
            Self::Parts { names, .. } => (&[], names),
            _ => (&[], &[]),
        };
        let choices = choices.iter().map(|(name, _)| *name);
        choices.chain(parts.iter().copied())
    }

    /// Which of the names this value stands for.
    pub(super) fn chosen(&self, value: &Value) -> Option<usize> {
        match (self, value) {
            (Self::Choice(choices), Value::Int(code)) => {
                choices.iter().position(|(_, known)| known == code)
            }
            (Self::Parts { names, per_one }, Value::Double(raw)) => {
                (0..names.len()).find(|index| (raw * per_one - *index as f64).abs() < 1e-3)
            }
            _ => None,
        }
    }
}

const fn pad(label: &'static str, name: &'static str, unit: Unit) -> Property {
    changeable(label, name, unit, Place::Pad, Group::Pads)
}

const fn voice(label: &'static str, name: &'static str, unit: Unit) -> Property {
    changeable(label, name, unit, Place::Voice, Group::Pads)
}

const fn db(min: f64, max: f64) -> Unit {
    Unit::Direct {
        min,
        max,
        show: |amount| format!("{amount:.1} dB"),
    }
}

/// The app of RØDE never sends more than 3 s, though it shows up to 5.
const SECONDS: Unit = Unit::Direct {
    min: 0.0,
    max: 3.0,
    show: |amount| format!("{amount:.1} s"),
};

/// What a control or a note of MIDI can be.
const SEVEN_BITS: Unit = Unit::Whole { min: 0, max: 127 };

const TOGGLE: i32 = 0;
const HOLD: i32 = 1;
const ONE_SHOT: i32 = 2;

/// Of a sound pad, like the next two.
static PLAY_MODE: Property = pad(
    "Press",
    "padPlayMode",
    Unit::Choice(&[("Toggle", TOGGLE), ("Hold", HOLD), ("One shot", ONE_SHOT)]),
);
static LOOP: Property = pad("Loop", "padLoop", Unit::Switch);
static REPLAY: Property = pad("Replay", "padReplay", Unit::Switch);

const TRIGGER: Unit = Unit::Choice(&[("Momentary", MOMENTARY), ("Latching", LATCHING)]);

static NAME: Property = pad("Name", "padName", Unit::Name);
static COLOR: Property = pad(
    "Color",
    "padColourIndex",
    Unit::Choice(&[
        ("Red", 0),
        ("Orange", 1),
        ("Amber", 2),
        ("Yellow", 3),
        ("Lime", 4),
        ("Green", 5),
        ("Turquoise", 6),
        ("Cyan", 7),
        ("Blue", 8),
        ("Violet", 9),
        ("Purple", 10),
        ("Pink", 11),
    ]),
);
static EFFECT_TRIGGER: Property = pad("Trigger", "padEffectTriggerMode", TRIGGER);
static MIXER_TRIGGER: Property = pad("Trigger", "padMixerTriggerMode", TRIGGER);
static MIDI_TRIGGER: Property = pad("Trigger", "padTriggerMode", TRIGGER);

/// Never list 1 or 3: 3, the back channel, reset a Streamer X (reported:
/// CasterManager c01b150), and 1 is unknown.
static MODE: Property = pad(
    "Function",
    "padMixerMode",
    Unit::Choice(&[
        ("Censor", CENSOR),
        ("Fade in/out", FADE),
        ("Ducking", DUCKING),
    ]),
);
static TRIM: Property = pad("Trim", "padGain", db(-24.0, 0.0));
static FADE_OUT: Property = pad("Fade out", "padMixerFadeOutSeconds", SECONDS);
static FADE_IN: Property = pad("Fade in", "padMixerFadeInSeconds", SECONDS);
static EXCLUDE: Property = pad(
    "Exclude Microphone",
    "padMixerFadeExcludeHost",
    Unit::Switch,
);
/// The same for all ducking pads.
static DEPTH: Property = changeable(
    "Depth",
    "duckerDepth",
    db(-12.0, 0.0),
    Place::Ducker,
    Group::Pads,
);

static CUSTOM: Property = pad("Custom", "padTriggerCustom", Unit::Switch);
static MESSAGE: Property = pad(
    "Message",
    "padTriggerType",
    Unit::Choice(&[("Control change", CONTROL_CHANGE), ("Note", NOTE_MESSAGE)]),
);
static SEND: Property = pad(
    "Send",
    "padTriggerSend",
    Unit::Choice(&[
        ("Press and release", BOTH),
        ("Press", PRESS),
        ("Release", RELEASE),
    ]),
);
static CONTROL: Property = pad("Control", "padTriggerControl", SEVEN_BITS);
static NOTE: Property = pad("Note", "padTriggerControl", SEVEN_BITS);
static CHANNEL: Property = pad(
    "Channel",
    "padTriggerChannel",
    Unit::Whole { min: 1, max: 16 },
);
static ON: Property = pad("On", "padTriggerOn", SEVEN_BITS);
static OFF: Property = pad("Off", "padTriggerOff", SEVEN_BITS);

const SEMITONES: &str = "pitchShiftSemitones";

/// Each voice effect with its switch and its values. How the cuts, the delay and
/// the decay convert between their ends is unknown.
static VOICES: [(Voice, Property, &[Property]); 6] = [
    (
        Voice::Reverb,
        voice("Reverb", "reverbOn", Unit::Switch),
        &[
            voice(
                "Size",
                "reverbModel",
                Unit::Parts {
                    names: &[
                        "Small room",
                        "Medium room",
                        "Large room",
                        "Small hall",
                        "Large hall",
                    ],
                    per_one: 5.0,
                },
            ),
            voice("Level", "reverbMix", Unit::Percent),
            voice("Low cut", "reverbLowCut", Unit::Percent),
            voice("High cut", "reverbHighCut", Unit::Percent),
        ],
    ),
    (
        Voice::Echo,
        voice("Echo", "echoOn", Unit::Switch),
        &[
            voice("Level", "echoMix", Unit::Percent),
            voice("Low cut", "echoLowCut", Unit::Percent),
            voice("High cut", "echoHighCut", Unit::Percent),
            voice("Delay", "echoDelay", Unit::Percent),
            voice("Decay", "echoDecay", Unit::Percent),
        ],
    ),
    (
        Voice::Megaphone,
        voice("Megaphone", "distortionOn", Unit::Switch),
        &[voice("Intensity", "distortionIntensity", Unit::Ninths)],
    ),
    (
        Voice::Robot,
        voice("Robot", "robotOn", Unit::Switch),
        &[voice(
            "Voice",
            "robotMix",
            Unit::Parts {
                names: &["Voice 1", "Voice 2", "Voice 3"],
                per_one: 3.0,
            },
        )],
    ),
    (
        Voice::Disguise,
        voice("Voice disguise", "voiceDisguiseOn", Unit::Switch),
        &[],
    ),
    (
        Voice::PitchShift,
        voice("Pitch shift", "pitchShiftOn", Unit::Switch),
        &[voice(
            "Semitones",
            SEMITONES,
            Unit::Direct {
                min: -12.0,
                max: 12.0,
                show: |amount| {
                    if amount == 0.0 {
                        "0.0".into()
                    } else {
                        format!("{amount:+.1}")
                    }
                },
            },
        )],
    ),
];
