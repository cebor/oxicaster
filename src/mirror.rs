//! The mirror of the device: its state tree with the changes of the app already
//! in it, and the rules for what may be changed now.
//!
//! The device does not confirm a change. While the mirror may differ from it,
//! nothing can be changed: `docs/adr/0002-read-the-state-again-after-clearing-a-pad.md`.

pub mod link;

use std::collections::VecDeque;
use std::sync::mpsc;
use std::time::Duration;

use self::link::Update;
use crate::device::Access;
use crate::session::Event;
use crate::settings::{self, Control, Group, Reset, Setting, Slot, Source, Step, Write};
use crate::state::{Change, Message, Node, Path, Shift, Value};

/// How long the device gets to change what follows from a change. In the USB
/// recording of the RØDECaster App it took up to 31 ms.
pub const SETTLE: Duration = Duration::from_millis(300);

/// How long the device gets to send its state again.
pub const STATE: Duration = Duration::from_secs(5);

#[derive(Default)]
pub enum Status {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    /// There is no state tree of the device as it is now, and why.
    Failed(String),
}

impl Status {
    pub fn can_connect(&self) -> bool {
        matches!(self, Self::Disconnected | Self::Failed(_))
    }
}

/// Why the mirror may differ from the device, or must not change it. Only
/// connecting again gets out of this.
#[derive(Default)]
pub struct Trouble {
    /// Messages that could not be read or did not fit the tree.
    pub lost: usize,
    /// Why a change could not be sent.
    pub write: Option<String>,
    /// Why there is no backup.
    pub backup: Option<String>,
}

impl Trouble {
    fn is_none(&self) -> bool {
        self.lost == 0 && self.write.is_none() && self.backup.is_none()
    }
}

/// A reset of effects on its way. Its steps flip Advanced.
pub struct Resetting {
    pub source: Source,
    /// Whether Advanced was on before.
    pub is_advanced: bool,
    steps: VecDeque<Vec<Step>>,
}

/// What has to end before other settings can be changed.
enum Busy {
    /// A pad is being cleared, and the device has not sent its state again: if it
    /// kept the pad, the pads behind it are not where the mirror has them.
    Clearing(Slot),
    Resetting(Resetting),
}

/// What happened to the state tree.
pub enum News {
    /// A new session has one.
    Started,
    /// The device sent it again.
    Replaced,
    Changed(Changed),
    /// The session is over; the tree stays as it was.
    Ended,
}

pub struct Changed {
    pub path: Path,
    /// The node as it is named in the app.
    pub node: String,
    pub is_meter: bool,
    pub what: What,
}

pub enum What {
    Property {
        name: String,
        old: Option<Value>,
        new: Option<Value>,
    },
    /// Children of the node have other places now.
    Moved(Shift),
}

#[derive(Default)]
pub struct Mirror {
    status: Status,
    device: Option<String>,
    tree: Option<Node>,
    access: Access,
    trouble: Trouble,
    kept: Option<Slot>,
    busy: Option<Busy>,
    changes: Option<mpsc::Sender<Write>>,
    news: Vec<News>,
}

impl Mirror {
    pub fn status(&self) -> &Status {
        &self.status
    }

    /// The name of the device.
    pub fn device(&self) -> Option<&str> {
        self.device.as_deref()
    }

    pub fn tree(&self) -> Option<&Node> {
        self.tree.as_ref()
    }

    pub fn trouble(&self) -> &Trouble {
        &self.trouble
    }

    /// A pad the device did not clear.
    pub fn kept(&self) -> Option<Slot> {
        self.kept
    }

    /// Whether the mix levels are locked because of the firmware.
    pub fn unknown_release(&self) -> bool {
        self.access.unknown_release
    }

    pub fn resetting(&self) -> Option<&Resetting> {
        match &self.busy {
            Some(Busy::Resetting(resetting)) => Some(resetting),
            _ => None,
        }
    }

    pub fn is_connected(&self) -> bool {
        matches!(self.status, Status::Connected)
    }

    pub fn can_connect(&self) -> bool {
        self.status.can_connect() || (self.is_connected() && !self.trouble.is_none())
    }

    /// Whether the mirror is that of the device as it is now.
    pub fn is_open(&self) -> bool {
        self.is_connected() && self.trouble.is_none()
    }

    /// Whether settings of this group may be changed now.
    pub fn may(&self, group: Group) -> bool {
        let is_free = match self.busy {
            None => true,
            // It is no part of what is reset.
            Some(Busy::Resetting(_)) => group == Group::Selection,
            Some(Busy::Clearing(_)) => false,
        };
        is_free && self.is_approved(group)
    }

    fn is_approved(&self, group: Group) -> bool {
        self.is_open() && self.access.groups.contains(&group)
    }

    /// The settings that move with this one, itself first.
    pub fn together(&self, setting: Setting) -> Vec<Setting> {
        let linked = self.tree.as_ref().and_then(|tree| setting.linked(tree));
        [Some(setting), linked].into_iter().flatten().collect()
    }

    /// What happened since the last call.
    pub fn news(&mut self) -> Vec<News> {
        std::mem::take(&mut self.news)
    }

    /// A new session begins, which takes `changes` to the device. The tree is that
    /// of the last one until the dump is here.
    pub fn connect(&mut self, changes: mpsc::Sender<Write>) {
        self.status = Status::Connecting;
        self.access = Access::default();
        self.trouble.write = None;
        self.trouble.backup = None;
        self.kept = None;
        self.busy = None;
        self.changes = Some(changes);
    }

    pub fn fail(&mut self, why: String) {
        self.status = Status::Failed(why);
    }

    /// Takes what the session tells.
    pub fn take(&mut self, update: Update) {
        match update {
            Update::Opened(access) => self.access = access,
            Update::Dump {
                dump,
                backup_failed,
            } => {
                self.device = dump.device.or(self.device.take());
                self.trouble.backup = backup_failed;
                self.trouble.lost = 0;
                self.status = Status::Connected;
                self.tree = Some(dump.state);
                self.news.push(News::Started);
            }
            Update::NoDump(why) => self.fail(why.to_string()),
            Update::Event(Event::Name(name)) => self.device = Some(name),
            // Without a dump, the tree is that of an earlier session.
            Update::Event(_) if !self.is_connected() => {}
            Update::Event(Event::Message(Message::State(tree))) => {
                if let Some(Busy::Clearing(slot)) = self.busy {
                    self.kept = Some(slot).filter(|slot| slot.is_taken(&tree));
                    self.busy = None;
                }
                self.tree = Some(tree);
                self.news.push(News::Replaced);
            }
            // The state that is on its way contains it, and until then the paths
            // of the device may differ from those of the mirror.
            Update::Event(Event::Message(Message::Change { .. }))
                if matches!(self.busy, Some(Busy::Clearing(_))) => {}
            Update::Event(Event::Message(Message::Change { path, change })) => {
                self.change(path, change);
            }
            Update::Event(Event::Unreadable(_)) => self.trouble.lost += 1,
            Update::WriteFailed(why) => self.trouble.write = Some(why),
            Update::Ended(why) => {
                self.fail(why.to_string());
                self.news.push(News::Ended);
            }
        }
        if !self.is_open() {
            self.busy = None;
        }
    }

    fn change(&mut self, path: Path, change: Change) {
        let Some(tree) = &mut self.tree else { return };
        let Some(node) = tree.at(&path) else {
            self.trouble.lost += 1;
            return;
        };
        let property = |name: &String, new| What::Property {
            name: name.clone(),
            old: node.property(name).cloned(),
            new,
        };
        let what = match &change {
            Change::PropertySet { name, value } => property(name, Some(value.clone())),
            Change::PropertyRemoved { name } => property(name, None),
            Change::ChildAdded { index, .. } => What::Moved(Shift::Added(*index)),
            Change::ChildRemoved { index } => What::Moved(Shift::Removed(*index)),
            Change::ChildMoved { from, to } => What::Moved(Shift::Moved {
                from: *from,
                to: *to,
            }),
        };
        let (node, is_meter) = (node.label(&path), node.name == "METER");
        if !tree.apply(&path, change) {
            self.trouble.lost += 1;
            return;
        }
        self.news.push(News::Changed(Changed {
            path,
            node,
            is_meter,
            what,
        }));
    }

    /// Moves a slider, and the one it is linked with.
    pub fn slide(&mut self, setting: Setting, position: f64) {
        let settings = self.together(setting);
        self.write(|tree| {
            settings
                .iter()
                .map(|setting| setting.slide(tree, position))
                .collect()
        });
    }

    /// Sets sliders to the defaults of the device.
    pub fn restore(&mut self, settings: &[Setting]) {
        self.write(|tree| {
            settings
                .iter()
                .map(|setting| setting.restore(tree))
                .collect()
        });
    }

    /// Flips a switch.
    pub fn flip(&mut self, setting: Setting) {
        self.write(|tree| {
            let Some(Control::Switch(on)) = setting.now(tree) else {
                return None;
            };
            // Off before on, like the RØDECaster App.
            let excluded = if on {
                Vec::new()
            } else {
                setting.excluded(tree)
            };
            excluded
                .into_iter()
                .map(|other| other.switch(tree, false))
                .chain([setting.switch(tree, !on)])
                .collect()
        });
    }

    /// Takes one of the choices of a setting.
    pub fn choose(&mut self, setting: Setting, index: usize) {
        self.write(|tree| Some(vec![setting.choose(tree, index)?]));
    }

    pub fn rename(&mut self, setting: Setting, name: &str) {
        self.write(|tree| Some(vec![setting.rename(tree, name)?]));
    }

    /// Selects a microphone on the device, if that is possible.
    pub fn select(&mut self, source: Source) {
        self.write(|tree| Some(vec![settings::select(tree, source)?]));
    }

    /// Brings back values from before.
    pub fn send_back(&mut self, before: Vec<Write>) {
        self.write(|_| Some(before));
    }

    /// Clears a pad. True when it was sent: then nothing can be changed until the
    /// device has sent its state again, or `state_is_late`.
    pub fn clear(&mut self, slot: Slot) -> bool {
        let is_sent = self.write(|tree| Some(vec![slot.clear(tree)?]));
        if is_sent {
            self.kept = None;
            self.busy = Some(Busy::Clearing(slot));
        }
        is_sent
    }

    /// The time for the state after clearing a pad is over.
    pub fn state_is_late(&mut self) {
        if let Some(Busy::Clearing(_)) = self.busy {
            self.busy = None;
            let why = "the Streamer X did not send its state after a pad was cleared";
            self.trouble.write = Some(why.into());
        }
    }

    /// Begins to reset effects. True when it goes on: `go_on` after `SETTLE`.
    pub fn reset(&mut self, reset: Reset) -> bool {
        let Some(tree) = self.tree.as_ref().filter(|_| self.may(Group::Effects)) else {
            return false;
        };
        self.busy = Some(Busy::Resetting(Resetting {
            source: reset.source(),
            is_advanced: reset.is_advanced(tree),
            steps: reset.steps(tree).into(),
        }));
        self.go_on()
    }

    /// Sends the next steps of the reset. False when it is over.
    pub fn go_on(&mut self) -> bool {
        let Some(Busy::Resetting(resetting)) = &mut self.busy else {
            return false;
        };
        let steps = resetting.steps.pop_front();
        let writes = steps.zip(self.tree.as_ref()).and_then(|(steps, tree)| {
            let writes = steps.iter().map(|step| step.write(tree));
            writes.collect::<Option<Vec<_>>>()
        });
        let goes_on = writes.is_some_and(|writes| self.send(writes));
        if !goes_on {
            self.busy = None;
        }
        goes_on
    }

    /// Makes all of the writes or, when one is not possible or not allowed now,
    /// none. Whether they were sent.
    fn write(&mut self, writes: impl FnOnce(&Node) -> Option<Vec<Write>>) -> bool {
        let Some(writes) = self.tree.as_ref().and_then(writes) else {
            return false;
        };
        writes.iter().all(|write| self.may(write.group())) && self.send(writes)
    }

    /// Sends changes, and puts each into the tree. Stops at the first that cannot
    /// be sent. Whether there was none.
    fn send(&mut self, writes: Vec<Write>) -> bool {
        for write in writes {
            if !self.is_approved(write.group()) {
                return false;
            }
            let (Some(tree), Some(changes)) = (&self.tree, &self.changes) else {
                return false;
            };
            if write.is_in(tree) {
                continue;
            }
            let (path, change) = write.change();
            // Fails only after an error that is on its way to the app.
            if changes.send(write).is_err() {
                return false;
            }
            self.change(path, change);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples::{EFFECT, set, streamer_x, with_pad};
    use crate::session::{Dump, Error};
    use crate::settings::{ChannelReading, Function, read, read_pads};

    /// The pad of `with_pad`.
    fn slot() -> Slot {
        Slot::new(2, 1)
    }

    fn dump(state: Node) -> Update {
        Update::Dump {
            dump: Dump {
                device: None,
                state,
            },
            backup_failed: None,
        }
    }

    fn state(tree: Node) -> Update {
        Update::Event(Event::Message(Message::State(tree)))
    }

    /// The device sets a property.
    fn report(path: &[usize], name: &str, value: Value) -> Update {
        let (path, name) = (path.to_vec(), name.to_owned());
        let change = Change::PropertySet { name, value };
        Update::Event(Event::Message(Message::Change { path, change }))
    }

    fn connect(mirror: &mut Mirror, tree: Node, groups: &[Group]) -> mpsc::Receiver<Write> {
        let (changes, sent) = mpsc::channel();
        mirror.connect(changes);
        mirror.take(Update::Opened(Access {
            groups: groups.to_vec(),
            unknown_release: false,
        }));
        mirror.take(dump(tree));
        sent
    }

    fn connected(tree: Node) -> (Mirror, mpsc::Receiver<Write>) {
        let mut mirror = Mirror::default();
        let sent = connect(&mut mirror, tree, &Group::ALL);
        mirror.news();
        (mirror, sent)
    }

    /// The properties that were sent, in their order.
    fn properties(sent: &mpsc::Receiver<Write>) -> Vec<(String, Value)> {
        sent.try_iter()
            .map(|write| match write.change() {
                (_, Change::PropertySet { name, value }) => (name, value),
                (path, change) => panic!("{path:?} {change:?}"),
            })
            .collect()
    }

    fn property(tree: &Node, path: &[usize], name: &str) -> Value {
        tree.at(path).unwrap().property(name).unwrap().clone()
    }

    /// What is in the mirror.
    fn mirrored(mirror: &Mirror, path: &[usize], name: &str) -> Value {
        property(mirror.tree().unwrap(), path, name)
    }

    /// The first one: the Microphone.
    fn microphone(mirror: &Mirror) -> ChannelReading {
        read(mirror.tree().unwrap()).swap_remove(0)
    }

    fn gain(mirror: &Mirror) -> Setting {
        microphone(mirror).microphone.unwrap().gain.setting
    }

    fn open_groups(mirror: &Mirror) -> Vec<Group> {
        let groups = Group::ALL.into_iter();
        groups.filter(|group| mirror.may(*group)).collect()
    }

    fn level(v: f32) -> Value {
        Value::Double(f64::from(v))
    }

    #[test]
    fn linked_levels_move_together() {
        for is_linked in [true, false] {
            let mut tree = streamer_x();
            let half = Value::Text("0.5|-1".into());
            set(&mut tree, &[59], "mixLevelWithAnchor", half);
            set(&mut tree, &[59], "mixLink", Value::Bool(is_linked));
            let (mut mirror, sent) = connected(tree);
            let stream = microphone(&mirror).stream.setting;
            mirror.slide(stream, 0.3);
            let headphones = ("mixLevelWithAnchor".into(), Value::Text("0.3|-1".into()));
            let mut expected = vec![("streammixmixLevel".into(), level(0.3))];
            expected.extend(is_linked.then_some(headphones));
            assert_eq!(properties(&sent), expected);
            assert_eq!(mirrored(&mirror, &[179], "streammixmixLevel"), level(0.3));
            assert_eq!(mirror.news().len(), expected.len());
        }
    }

    #[test]
    fn a_linked_level_never_moves_alone() {
        let mut tree = streamer_x();
        // The headphone level of the fixture is redacted, so it cannot be written.
        set(&mut tree, &[59], "mixLink", Value::Bool(true));
        let (mut mirror, sent) = connected(tree);
        let stream = microphone(&mirror).stream.setting;
        mirror.slide(stream, 0.3);
        assert!(properties(&sent).is_empty());
    }

    #[test]
    fn what_a_voice_effect_excludes_goes_off_first() {
        let mut tree = with_pad(EFFECT);
        set(&mut tree, &[219, 2], "robotOn", Value::Bool(true));
        let (mut mirror, sent) = connected(tree);
        let [_, Some(pad), ..] = read_pads(mirror.tree().unwrap(), 2) else {
            panic!("no pad");
        };
        let Function::Effect { voices, .. } = pad.function else {
            panic!("not an effect pad");
        };
        let mut switches = voices.iter().map(|voice| voice.switch.setting);
        let disguise = switches.find(|setting| setting.name() == "voiceDisguiseOn");
        let disguise = disguise.unwrap();
        mirror.flip(disguise);
        let expected = [
            ("robotOn".into(), Value::Bool(false)),
            ("voiceDisguiseOn".into(), Value::Bool(true)),
        ];
        assert_eq!(properties(&sent), expected);
        mirror.flip(disguise);
        let expected = [("voiceDisguiseOn".into(), Value::Bool(false))];
        assert_eq!(properties(&sent), expected);
    }

    #[test]
    fn the_value_there_is_is_not_sent() {
        let (mut mirror, sent) = connected(streamer_x());
        let gain = gain(&mirror);
        mirror.slide(gain, 54.0);
        assert!(properties(&sent).is_empty());
        assert!(mirror.news().is_empty());
        mirror.slide(gain, 55.0);
        mirror.slide(gain, 55.0);
        assert_eq!(properties(&sent).len(), 1);
    }

    #[test]
    fn a_group_that_is_not_approved_is_never_changed() {
        let mut mirror = Mirror::default();
        let sent = connect(&mut mirror, streamer_x(), &[Group::Effects]);
        assert_eq!(open_groups(&mirror), [Group::Effects]);
        let gain = gain(&mirror);
        mirror.slide(gain, 55.0);
        assert!(properties(&sent).is_empty());
        let name = "inputMicrophoneGain";
        assert_eq!(mirrored(&mirror, &[191], name), Value::Int(54));
    }

    #[test]
    fn nothing_can_be_changed_until_a_pad_is_cleared() {
        for is_kept in [false, true] {
            let (mut mirror, sent) = connected(with_pad(EFFECT));
            assert!(mirror.clear(slot()));
            assert!(sent.try_iter().all(|write| write.moves_nodes()));
            assert!(!slot().is_taken(mirror.tree().unwrap()));
            assert!(open_groups(&mirror).is_empty());
            let gain = gain(&mirror);
            mirror.slide(gain, 55.0);
            assert!(!mirror.clear(Slot::new(0, 2)));
            assert_eq!(sent.try_iter().count(), 0);

            // It has the paths of the device, which may still have the pad.
            mirror.take(report(&[191], "inputMicrophoneGain", Value::Int(60)));
            let name = "inputMicrophoneGain";
            assert_eq!(mirrored(&mirror, &[191], name), Value::Int(54));

            let tree = if is_kept {
                with_pad(EFFECT)
            } else {
                streamer_x()
            };
            mirror.take(state(tree));
            assert_eq!(open_groups(&mirror), Group::ALL);
            assert_eq!(mirror.kept(), is_kept.then(slot));
            // The time that was set for the state goes by.
            mirror.state_is_late();
            assert!(mirror.is_open());
        }
    }

    #[test]
    fn everything_stays_locked_without_the_state_after_clearing() {
        let (mut mirror, _sent) = connected(with_pad(EFFECT));
        assert!(mirror.clear(slot()));
        mirror.state_is_late();
        assert!(mirror.trouble().write.is_some());
        assert!(open_groups(&mirror).is_empty());
        assert!(mirror.can_connect());
        mirror.take(state(streamer_x()));
        assert!(open_groups(&mirror).is_empty());
    }

    #[test]
    fn a_pad_that_cannot_be_cleared_locks_nothing() {
        let mut tree = with_pad(EFFECT);
        set(&mut tree, &[217, 8], "padActive", Value::Bool(true));
        let (mut mirror, sent) = connected(tree);
        assert!(!mirror.clear(slot()));
        assert_eq!(sent.try_iter().count(), 0);
        assert_eq!(open_groups(&mirror), Group::ALL);

        let (mut mirror, sent) = connected(with_pad(EFFECT));
        drop(sent);
        assert!(!mirror.clear(slot()));
        assert!(slot().is_taken(mirror.tree().unwrap()));
        assert_eq!(open_groups(&mirror), Group::ALL);
    }

    /// Other values than those of a new device.
    fn with_simple(is_advanced: bool) -> Node {
        let mut tree = streamer_x();
        for name in ["channelDepth", "channelSparkle", "channelPunch"] {
            set(&mut tree, &[28], name, Value::Double(0.25));
        }
        let on = Value::Bool(is_advanced);
        set(&mut tree, &[28], "channelAdvancedProcessing", on);
        tree
    }

    #[test]
    fn effects_are_reset_in_steps_while_the_rest_waits() {
        let advanced = |on| {
            let name = "channelAdvancedProcessing".to_owned();
            vec![(name, Value::Bool(on))]
        };
        let simple = || {
            ["channelDepth", "channelSparkle", "channelPunch"]
                .map(|name| (name.to_owned(), level(0.6)))
                .to_vec()
        };
        for (is_advanced, steps) in [
            (
                true,
                vec![
                    advanced(false),
                    simple(),
                    advanced(true),
                    advanced(false),
                    advanced(true),
                ],
            ),
            (false, vec![simple(), advanced(true), advanced(false)]),
        ] {
            let (mut mirror, sent) = connected(with_simple(is_advanced));
            let reset = microphone(&mirror).microphone.unwrap().reset.unwrap();
            assert!(mirror.reset(reset));
            for (i, step) in steps.iter().enumerate() {
                assert_eq!(properties(&sent), *step);
                assert_eq!(open_groups(&mirror), [Group::Selection]);
                let resetting = mirror.resetting().unwrap();
                assert_eq!(resetting.source, Source::Microphone);
                assert_eq!(resetting.is_advanced, is_advanced);
                assert!(!mirror.reset(reset));
                assert_eq!(mirror.go_on(), i + 1 < steps.len());
            }
            assert!(properties(&sent).is_empty());
            assert!(mirror.resetting().is_none());
            assert_eq!(open_groups(&mirror), Group::ALL);
            assert!(!mirror.go_on());
        }
    }

    #[test]
    fn a_microphone_can_be_chosen_during_a_reset() {
        let (mut mirror, sent) = connected(with_simple(true));
        let reset = microphone(&mirror).microphone.unwrap().reset.unwrap();
        assert!(mirror.reset(reset));
        properties(&sent);
        let gain = gain(&mirror);
        mirror.slide(gain, 55.0);
        mirror.select(Source::Headset);
        let selected = [(settings::SELECTED.into(), Value::Int(1))];
        assert_eq!(properties(&sent), selected);
    }

    #[test]
    fn a_reset_ends_when_a_change_cannot_be_sent() {
        let (mut mirror, sent) = connected(with_simple(true));
        let reset = microphone(&mirror).microphone.unwrap().reset.unwrap();
        assert!(mirror.reset(reset));
        properties(&sent);
        mirror.take(Update::WriteFailed("no".into()));
        assert!(mirror.resetting().is_none());
        assert!(!mirror.go_on());
        assert!(properties(&sent).is_empty());
        assert!(open_groups(&mirror).is_empty());

        // The thread that sends is gone, and its message is still on its way.
        let (mut mirror, sent) = connected(with_simple(true));
        drop(sent);
        assert!(!mirror.reset(reset));
        assert!(mirror.resetting().is_none());
    }

    #[test]
    fn a_change_that_does_not_fit_locks_everything_until_connecting_again() {
        let (mut mirror, _sent) = connected(streamer_x());
        mirror.take(report(&[999], "x", Value::Int(1)));
        assert_eq!(mirror.trouble().lost, 1);
        assert!(open_groups(&mirror).is_empty());
        mirror.take(state(streamer_x()));
        assert!(open_groups(&mirror).is_empty());
        assert!(mirror.can_connect());

        let sent = connect(&mut mirror, streamer_x(), &Group::ALL);
        assert_eq!(open_groups(&mirror), Group::ALL);
        let gain = gain(&mirror);
        mirror.slide(gain, 55.0);
        assert_eq!(properties(&sent).len(), 1);
    }

    #[test]
    fn nothing_can_be_changed_without_a_backup() {
        let (changes, sent) = mpsc::channel();
        let mut mirror = Mirror::default();
        mirror.connect(changes);
        mirror.take(Update::Opened(Access {
            groups: Group::ALL.to_vec(),
            unknown_release: false,
        }));
        let Update::Dump { dump, .. } = dump(streamer_x()) else {
            unreachable!();
        };
        let backup_failed = Some("no room".into());
        mirror.take(Update::Dump {
            dump,
            backup_failed,
        });
        assert!(open_groups(&mirror).is_empty());
        let gain = gain(&mirror);
        mirror.slide(gain, 55.0);
        assert!(properties(&sent).is_empty());
    }

    #[test]
    fn what_was_not_sent_is_not_in_the_mirror() {
        let (mut mirror, sent) = connected(streamer_x());
        drop(sent);
        let gain = gain(&mirror);
        mirror.slide(gain, 55.0);
        let name = "inputMicrophoneGain";
        assert_eq!(mirrored(&mirror, &[191], name), Value::Int(54));
        assert!(mirror.news().is_empty());
    }

    #[test]
    fn the_tree_outlives_its_session() {
        let (mut mirror, sent) = connected(streamer_x());
        mirror.take(Update::Ended(Error::Unplugged));
        assert!(matches!(mirror.news()[..], [News::Ended]));
        assert!(matches!(mirror.status(), Status::Failed(_)));
        assert!(mirror.can_connect() && !mirror.is_open());
        // What still comes belongs to no session.
        mirror.take(report(&[191], "inputMicrophoneGain", Value::Int(60)));
        let gain = gain(&mirror);
        mirror.slide(gain, 55.0);
        assert!(properties(&sent).is_empty());
        let name = "inputMicrophoneGain";
        assert_eq!(mirrored(&mirror, &[191], name), Value::Int(54));
    }
}
