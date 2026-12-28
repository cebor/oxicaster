//! Loading, exporting and taking away the sounds of pads: transfer mode is on only
//! for the time of one such task, and ends with it, whatever happens.
//!
//! The new sound is on the device before the old one goes:
//! `docs/adr/0003-load-the-new-sound-before-the-old-one-goes.md`.

use std::path::{Path, PathBuf};

use super::{Busy, Mirror, PadTrouble};
use crate::settings::{self, Group, Kind, Slot, Write};
use crate::sounds::SoundFile;
use crate::state::Node;
use crate::storage::{Done, Job, Keep, Put, Start};

pub enum Task {
    /// Gives a place or a pad a sound.
    Load { slot: Slot, file: SoundFile },
    /// Clears a pad with a sound, and makes one of another kind there.
    Clear { slot: Slot, then: Option<Kind> },
    /// Copies the sound of a pad to the computer.
    Export { slot: Slot },
    /// Ends transfer mode that was left on.
    End,
}

impl Task {
    fn slot(&self) -> Option<Slot> {
        match self {
            Self::Load { slot, .. } | Self::Clear { slot, .. } | Self::Export { slot } => {
                Some(*slot)
            }
            Self::End => None,
        }
    }
}

/// What a transfer waits for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Stage {
    /// The drive.
    Opening,
    /// The device takes the new file.
    Remounting,
    /// The state without the old pad.
    Clearing,
    /// The state with the new pad or sound.
    Making,
    /// The drive is written and unmounted.
    Closing,
    /// The device looks at the files once more.
    Leaving,
}

pub struct Transfer {
    task: Task,
    pub(super) stage: Stage,
    /// The path of the sound the pad had.
    old: Option<String>,
    /// The color the pad had, for the one that takes its place.
    color: Option<usize>,
    /// The path of the new one.
    new: Option<String>,
    /// Whether the pad does not play the old one any more, as seen in the state.
    is_switched: bool,
    is_done: bool,
    /// Whether files were added or deleted.
    has_other_files: bool,
}

impl Transfer {
    /// What is done with this pad.
    pub fn on(&self, slot: Slot) -> Option<&Task> {
        (self.task.slot() == Some(slot)).then_some(&self.task)
    }

    /// Whether the paths in the mirror may differ from those of the device.
    pub(super) fn is_waiting_for_state(&self) -> bool {
        matches!(self.stage, Stage::Clearing | Stage::Making)
    }

    /// Whether the device has to answer, and not the drive.
    pub(super) fn is_waiting_for_device(&self) -> bool {
        !matches!(self.stage, Stage::Opening | Stage::Closing)
    }
}

impl Mirror {
    /// The transfer that is on its way.
    pub fn transfer(&self) -> Option<&Transfer> {
        match &self.busy {
            Some(Busy::Transferring(transfer)) => Some(transfer),
            _ => None,
        }
    }

    /// Where the old sounds go.
    pub fn sounds(&self) -> &Path {
        &self.sounds
    }

    /// What went wrong with the last transfer: a whole sentence.
    pub fn sound_trouble(&self) -> Option<&str> {
        self.sound_trouble.as_deref()
    }

    /// Whether the device is in transfer mode without a transfer of oxicaster.
    pub fn is_left_in_transfer_mode(&self) -> bool {
        self.is_connected()
            && self.transfer().is_none()
            && self
                .tree
                .as_ref()
                .is_some_and(settings::is_in_transfer_mode)
    }

    /// The tree, if all of these groups may be changed now.
    fn tree_for(&self, groups: &[Group]) -> Option<&Node> {
        let is_free = groups.iter().all(|group| self.may(*group));
        self.tree.as_ref().filter(|_| is_free)
    }

    /// Whether a sound can be loaded on this place now.
    pub fn can_load(&self, slot: Slot) -> bool {
        let groups: &[Group] = match self.tree.as_ref().map(|tree| slot.kind(tree)) {
            Some(Some(Kind::Sound)) => &[Group::Sounds],
            Some(None) => &[Group::Sounds, Group::MakePads],
            _ => &[Group::Sounds, Group::MakePads, Group::ClearPads],
        };
        self.tree_for(groups)
            .is_some_and(|tree| slot.can_load(tree))
    }

    pub fn can_export(&self, slot: Slot) -> bool {
        self.tree_for(&[Group::Sounds])
            .is_some_and(|tree| slot.known_file(tree).is_some())
    }

    pub fn can_clear(&self, slot: Slot) -> bool {
        let has_file = |tree: &Node| slot.file(tree).is_some();
        let groups: &[Group] = if self.tree.as_ref().is_some_and(has_file) {
            &[Group::ClearPads, Group::Sounds]
        } else {
            &[Group::ClearPads]
        };
        self.tree_for(groups)
            .is_some_and(|tree| slot.can_clear(tree))
    }

    /// Whether the pad can get this other kind now.
    pub fn can_change(&self, slot: Slot, kind: Kind) -> bool {
        let is_allowed = match kind {
            Kind::Sound => self.can_load(slot),
            _ => self.can_clear(slot) && self.may(Group::MakePads),
        };
        is_allowed
            && self
                .tree
                .as_ref()
                .is_some_and(|tree| slot.can_become(tree, kind))
    }

    /// Loads a sound. True when it began.
    pub fn load(&mut self, slot: Slot, file: SoundFile) -> bool {
        let Some(tree) = self.tree.as_ref().filter(|_| self.can_load(slot)) else {
            return false;
        };
        let old = slot.known_file(tree);
        let start = Start {
            keep: old.clone().map(|path| self.keep(slot, tree, path)),
            put: Some(Put {
                file: file.clone(),
                slot,
            }),
            export: None,
        };
        self.begin(Task::Load { slot, file }, old, start)
    }

    /// Copies the sound of a pad to the computer. True when it began.
    pub fn export(&mut self, slot: Slot, to: PathBuf) -> bool {
        let Some(tree) = self.tree.as_ref().filter(|_| self.can_export(slot)) else {
            return false;
        };
        let start = Start {
            export: slot.known_file(tree).map(|path| (path, to)),
            ..Start::default()
        };
        self.begin(Task::Export { slot }, None, start)
    }

    /// Clears a pad with a sound. True when it began.
    pub(super) fn clear_sound(&mut self, slot: Slot, then: Option<Kind>) -> bool {
        let Some(tree) = self.tree.as_ref().filter(|_| self.can_clear(slot)) else {
            return false;
        };
        let old = slot.known_file(tree);
        let start = Start {
            keep: old.clone().map(|path| self.keep(slot, tree, path)),
            ..Start::default()
        };
        self.begin(Task::Clear { slot, then }, old, start)
    }

    fn keep(&self, slot: Slot, tree: &Node, path: String) -> Keep {
        Keep {
            path,
            name: slot.called(tree).unwrap_or_else(|| "Sound".into()),
            folder: self.sounds.clone(),
        }
    }

    /// Ends transfer mode that something else left on.
    pub fn end_transfer_mode(&mut self) -> bool {
        if !self.can_end_transfer_mode() {
            return false;
        }
        self.sound_trouble = None;
        self.close(Transfer::new(Task::End, None));
        true
    }

    pub fn can_end_transfer_mode(&self) -> bool {
        self.busy.is_none() && self.is_approved(Group::Sounds) && self.is_left_in_transfer_mode()
    }

    fn begin(&mut self, task: Task, old: Option<String>, start: Start) -> bool {
        let color = match (&self.tree, task.slot()) {
            (Some(tree), Some(slot)) => slot.color(tree),
            _ => None,
        };
        if !self.write(|tree| Some(vec![settings::transfer_mode(tree, true)?])) {
            return false;
        }
        self.pad_trouble = None;
        self.sound_trouble = None;
        let transfer = Transfer {
            color,
            ..Transfer::new(task, old)
        };
        if self.tell_drive(Job::Begin(start)) {
            self.busy = Some(Busy::Transferring(transfer));
        } else {
            self.explain(&transfer, "the drive cannot be opened");
            self.leave();
        }
        true
    }

    /// False when nobody works on the drive any more.
    fn tell_drive(&self, job: Job) -> bool {
        self.jobs
            .as_ref()
            .is_some_and(|jobs| jobs.send(job).is_ok())
    }

    /// Takes the transfer out to go on with it.
    fn take_transfer(&mut self) -> Option<Transfer> {
        match self.busy.take() {
            Some(Busy::Transferring(transfer)) => Some(transfer),
            other => {
                self.busy = other;
                None
            }
        }
    }

    /// Goes on after a job on the drive.
    pub(super) fn stored(&mut self, done: Result<Done, String>) {
        let Some(mut transfer) = self.take_transfer() else {
            return;
        };
        match (transfer.stage, done) {
            (Stage::Opening, Ok(Done::Begun { placed })) => {
                transfer.has_other_files = placed.is_some();
                transfer.new = placed;
                self.opened(transfer);
            }
            (Stage::Opening, Err(why)) => {
                self.explain(&transfer, &why);
                self.close(transfer);
            }
            (Stage::Closing, Ok(Done::Ended { left })) => {
                if let Some(why) = left {
                    self.sound_trouble.get_or_insert_with(|| {
                        format!("The old sound is still on the Streamer X: {why}.")
                    });
                }
                let again = self
                    .tree
                    .as_ref()
                    .filter(|_| transfer.has_other_files && self.is_open())
                    .and_then(settings::remount);
                if again.is_some_and(|again| self.send(vec![again])) {
                    self.wait(transfer, Stage::Leaving);
                } else {
                    self.leave();
                }
            }
            // Without the drive, the device must not have its files back.
            (Stage::Closing, Err(why)) => {
                self.sound_trouble.get_or_insert_with(|| {
                    format!("The Streamer X stays in transfer mode: {why}.")
                });
            }
            (_, _) => self.busy = Some(Busy::Transferring(transfer)),
        }
    }

    fn opened(&mut self, mut transfer: Transfer) {
        let Some(tree) = self.tree.as_ref().filter(|_| self.is_open()) else {
            return self.close(transfer);
        };
        match &transfer.task {
            Task::Load { .. } => {
                let writes = settings::remount(tree).map(|write| vec![write]);
                self.go(transfer, writes, Stage::Remounting);
            }
            Task::Clear { slot, .. } => {
                let writes = slot.clear_sound(tree);
                self.go(transfer, writes, Stage::Clearing);
            }
            Task::Export { .. } | Task::End => {
                transfer.is_done = true;
                self.close(transfer);
            }
        }
    }

    /// Sends the writes of the next stage. Without them the transfer ends.
    fn go(&mut self, transfer: Transfer, writes: Option<Vec<Write>>, stage: Stage) {
        if writes.is_some_and(|writes| self.send(writes)) {
            self.wait(transfer, stage);
        } else {
            self.explain(&transfer, "the pad was changed meanwhile");
            self.close(transfer);
        }
    }

    fn wait(&mut self, mut transfer: Transfer, stage: Stage) {
        transfer.stage = stage;
        self.turns += 1;
        self.busy = Some(Busy::Transferring(transfer));
    }

    /// Goes on when the device is done with the files.
    pub(super) fn look_at_files(&mut self) {
        let is_remounted = self.tree.as_ref().is_some_and(settings::is_remounted);
        let waits =
            |transfer: &Transfer| matches!(transfer.stage, Stage::Remounting | Stage::Leaving);
        if !is_remounted || !self.is_open() || !self.transfer().is_some_and(waits) {
            return;
        }
        let Some(transfer) = self.take_transfer() else {
            return;
        };
        if transfer.stage == Stage::Leaving {
            self.leave();
            return;
        }
        let (Some(tree), Task::Load { slot, .. }) = (&self.tree, &transfer.task) else {
            return self.close(transfer);
        };
        if matches!(slot.kind(tree), None | Some(Kind::Sound)) {
            self.switch(transfer);
        } else {
            let writes = slot.clear(tree).map(|write| vec![write]);
            self.go(transfer, writes, Stage::Clearing);
        }
    }

    /// Gives the pad its new sound.
    fn switch(&mut self, transfer: Transfer) {
        let writes = match (&self.tree, &transfer.task, &transfer.new) {
            (Some(tree), Task::Load { slot, file }, Some(new)) => {
                slot.load(tree, new, &file.name, transfer.color)
            }
            _ => None,
        };
        self.go(transfer, writes, Stage::Making);
    }

    /// Goes on with the state the device sent again. `before` is what the mirror had
    /// until then: the pad as it was sent.
    pub(super) fn transfer_replaced(&mut self, mut transfer: Transfer, before: Option<&Node>) {
        let Some(slot) = transfer
            .task
            .slot()
            .filter(|_| transfer.is_waiting_for_state())
        else {
            self.busy = Some(Busy::Transferring(transfer));
            return self.look_at_files();
        };
        if transfer.stage == Stage::Making {
            self.pad_trouble = self.compare(slot, before);
            if self.pad_trouble.is_none() {
                transfer.is_switched = true;
                transfer.is_done = true;
            }
            return self.close(transfer);
        }
        if self.tree.as_ref().is_none_or(|tree| slot.is_taken(tree)) {
            self.pad_trouble = Some(PadTrouble::Kept(slot));
            return self.close(transfer);
        }
        transfer.is_switched = true;
        match &transfer.task {
            Task::Clear {
                then: Some(kind), ..
            } => {
                let color = transfer.color;
                let writes = self
                    .tree
                    .as_ref()
                    .and_then(|tree| slot.make(tree, *kind, color));
                self.go(transfer, writes, Stage::Making);
            }
            Task::Load { .. } => self.switch(transfer),
            _ => {
                transfer.is_done = true;
                self.close(transfer);
            }
        }
    }

    /// The time the device has is over. Why the mirror may differ from it now.
    pub(super) fn transfer_is_late(&mut self) -> Option<&'static str> {
        let transfer = self.take_transfer()?;
        let why = match transfer.stage {
            Stage::Clearing => {
                Some("the Streamer X did not send its state after a pad was cleared")
            }
            Stage::Making => Some("the Streamer X did not send its state after a pad was made"),
            Stage::Remounting => {
                self.explain(&transfer, "the Streamer X did not take the new file");
                self.close(transfer);
                return None;
            }
            Stage::Leaving => {
                self.leave();
                return None;
            }
            Stage::Opening | Stage::Closing => None,
        };
        self.busy = Some(Busy::Transferring(transfer));
        why
    }

    /// Ends the transfer after something went wrong with the mirror, as long as the
    /// device is there.
    pub(super) fn abandon(&mut self) {
        let Some(transfer) = self.take_transfer() else {
            return;
        };
        match transfer.stage {
            // The answer of the drive is on its way.
            Stage::Opening | Stage::Closing => self.busy = Some(Busy::Transferring(transfer)),
            Stage::Leaving => self.leave(),
            Stage::Remounting | Stage::Clearing | Stage::Making => self.close(transfer),
        }
    }

    /// Lets go of the drive, and deletes what no pad plays any more: the old sound
    /// after the pad was switched, the new one if it was not.
    fn close(&mut self, mut transfer: Transfer) {
        let mut remove = Vec::new();
        // Otherwise nobody knows what the pads play.
        if let Some(tree) = self.tree.as_ref().filter(|_| self.is_open()) {
            remove.extend(transfer.old.take().filter(|_| transfer.is_switched));
            remove.extend(transfer.new.take().filter(|_| !transfer.is_done));
            remove.retain(|path| !Slot::uses_file(tree, path));
        }
        transfer.has_other_files |= !remove.is_empty();
        transfer.stage = Stage::Closing;
        if self.tell_drive(Job::End { remove }) {
            self.busy = Some(Busy::Transferring(transfer));
        } else {
            self.sound_trouble.get_or_insert_with(|| {
                "The Streamer X stays in transfer mode: the drive cannot be closed.".into()
            });
        }
    }

    /// Turns transfer mode off. Also after trouble, unlike all other changes.
    fn leave(&mut self) {
        if !self.is_connected() || !self.access.groups.contains(&Group::Sounds) {
            return;
        }
        let off = self
            .tree
            .as_ref()
            .and_then(|tree| settings::transfer_mode(tree, false));
        if let (Some(off), Some(changes)) = (off, &self.changes) {
            let (path, change) = off.change();
            if changes.send(off).is_ok() {
                self.change(path, change);
            }
        }
    }

    /// Remembers why a transfer did not do its task.
    fn explain(&mut self, transfer: &Transfer, why: &str) {
        let what = match &transfer.task {
            Task::Clear { slot, .. } if transfer.is_switched => {
                self.pad_trouble = Some(PadTrouble::Missing(*slot));
                return;
            }
            Task::Load { .. } => "The sound was not loaded",
            Task::Export { .. } => "The sound was not exported",
            Task::Clear { .. } => "The pad was not cleared",
            Task::End => "Transfer mode was not ended",
        };
        self.sound_trouble = Some(format!("{what}: {why}."));
    }
}

impl Transfer {
    fn new(task: Task, old: Option<String>) -> Self {
        Self {
            task,
            stage: Stage::Opening,
            old,
            color: None,
            new: None,
            is_switched: false,
            is_done: false,
            has_other_files: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc;

    use super::*;
    use crate::device::Access;
    use crate::mirror::link::Update;
    use crate::samples::{EFFECT, MIDI, SOUND, add, set, streamer_x, with_pad};
    use crate::session::{Dump, Error, Event};
    use crate::state::{Change, Message, Value};

    const OLD: &str = "/Application/emmc-data/pads/10/sound.wav";
    const NEW: &str = "/Application/emmc-data/pads/10/sound-2.wav";
    const PAD: [usize; 2] = [217, 8];

    fn slot() -> Slot {
        Slot::new(2, 1)
    }

    fn text(value: &str) -> Value {
        Value::Text(value.into())
    }

    /// With a sound pad on `slot` that plays `OLD`.
    fn with_sound() -> Node {
        let mut tree = with_pad(SOUND);
        set(&mut tree, &PAD, "padFilePath", text(OLD));
        tree
    }

    fn file() -> SoundFile {
        SoundFile {
            path: "/home/new.wav".into(),
            name: "New".into(),
            extension: "wav",
        }
    }

    /// The mirror between the device, the drive and the user.
    struct Bench {
        mirror: Mirror,
        sent: mpsc::Receiver<Write>,
        jobs: mpsc::Receiver<Job>,
    }

    impl Bench {
        fn new(tree: Node) -> Self {
            let (changes, sent) = mpsc::channel();
            let (to_drive, jobs) = mpsc::channel();
            let mut mirror = Mirror::default();
            mirror.connect(changes, to_drive, PathBuf::from("/sounds"));
            mirror.take(Update::Opened(Access {
                groups: Group::ALL.to_vec(),
                unknown_release: false,
            }));
            mirror.take(Update::Dump {
                dump: Dump {
                    device: None,
                    state: tree,
                },
                backup_failed: None,
            });
            Self { mirror, sent, jobs }
        }

        /// The messages since the last call, in short.
        fn sent(&self) -> Vec<String> {
            let writes: Vec<_> = self.sent.try_iter().map(|write| write.change()).collect();
            let mut said: Vec<String> = Vec::new();
            for (path, change) in writes {
                said.push(match change {
                    Change::PropertySet { name, value } => match &name[..] {
                        "transferModeType" | "remountPadStorage" | "padFilePath" => {
                            format!("{name} {value}")
                        }
                        "padName" if value == text("New") => "padName New".into(),
                        _ => continue,
                    },
                    Change::ChildRemoved { index } => format!("remove {path:?} {index}"),
                    Change::ChildAdded { index, .. } => format!("add {path:?} {index}"),
                    _ => panic!("{path:?}"),
                });
            }
            said
        }

        #[track_caller]
        fn sends(&self, wanted: &[&str]) {
            assert_eq!(self.sent(), wanted);
        }

        #[track_caller]
        fn begins(&self) -> Start {
            match self.jobs.try_recv() {
                Ok(Job::Begin(start)) => start,
                _ => panic!("nothing begins"),
            }
        }

        /// What is deleted in the end.
        #[track_caller]
        fn ends(&self) -> Vec<String> {
            match self.jobs.try_recv() {
                Ok(Job::End { remove }) => remove,
                _ => panic!("nothing ends"),
            }
        }

        fn placed(&mut self) {
            let placed = Some(NEW.to_owned());
            self.stored(Ok(Done::Begun { placed }));
        }

        fn begun(&mut self) {
            self.stored(Ok(Done::Begun { placed: None }));
        }

        fn closed(&mut self) {
            self.stored(Ok(Done::Ended { left: None }));
        }

        fn stored(&mut self, done: Result<Done, String>) {
            self.mirror.take(Update::Storage(done));
        }

        fn remounted(&mut self) {
            let change = Change::PropertySet {
                name: "remountPadStorage".into(),
                value: Value::Bool(false),
            };
            let path = vec![15];
            let message = Message::Change { path, change };
            self.mirror.take(Update::Event(Event::Message(message)));
        }

        /// The device sends the state as the mirror has it, after this change.
        fn state(&mut self, alter: impl FnOnce(&mut Node)) {
            let mut tree = self.mirror.tree().unwrap().clone();
            alter(&mut tree);
            let message = Message::State(tree);
            self.mirror.take(Update::Event(Event::Message(message)));
        }

        fn late(&mut self) {
            let turn = self.mirror.turn().expect("waits for no answer");
            self.mirror.state_is_late(turn);
        }

        /// Whether everything can be changed again, and transfer mode is off.
        #[track_caller]
        fn is_over(&self) {
            assert!(self.mirror.transfer().is_none());
            let tree = self.mirror.tree().unwrap();
            assert!(!settings::is_in_transfer_mode(tree));
            assert!(Group::ALL.iter().all(|group| self.mirror.may(*group)));
            assert!(self.jobs.try_recv().is_err());
        }

        /// The end of a transfer that added or deleted a file.
        #[track_caller]
        fn finishes(&mut self) {
            self.closed();
            self.sends(&[REMOUNT]);
            self.remounted();
            self.sends(&[OFF]);
            self.is_over();
        }

        /// That of the old pad is 8, and the usual one of the place 9.
        #[track_caller]
        fn has_color(&self, color: usize) {
            let tree = self.mirror.tree().unwrap();
            assert_eq!(slot().color(tree), Some(color));
        }

        fn load(tree: Node) -> Self {
            let mut bench = Self::new(tree);
            assert!(bench.mirror.load(slot(), file()));
            bench.sends(&[ON]);
            bench
        }
    }

    const ON: &str = "transferModeType 2";
    const OFF: &str = "transferModeType 0";
    const REMOUNT: &str = "remountPadStorage true";
    const GONE: &str = "padFilePath \"\"";
    const PLAYS: &str = "padFilePath \"/Application/emmc-data/pads/10/sound-2.wav\"";
    const ADD: [&str; 3] = ["add [217] 8", GONE, "add [219] 2"];
    const CLEAR: &str = "remove [217] 8";

    #[test]
    fn a_sound_is_loaded_on_an_empty_place() {
        let mut bench = Bench::load(streamer_x());
        let start = bench.begins();
        assert!(start.keep.is_none() && start.export.is_none());
        assert_eq!(start.put.unwrap().file, file());
        // The pads are locked, the rest is not.
        assert!(!bench.mirror.may(Group::Pads) && bench.mirror.may(Group::Gain));
        assert!(!bench.mirror.load(Slot::new(2, 2), file()));

        bench.placed();
        bench.sends(&[REMOUNT]);
        bench.remounted();
        bench.sends(&[ADD[0], ADD[1], ADD[2], "padName New", PLAYS]);
        assert!(!bench.mirror.may(Group::Gain));
        bench.state(|_| {});
        assert_eq!(bench.ends(), [""; 0]);
        bench.finishes();
        assert_eq!(bench.mirror.pad_trouble(), None);
        assert_eq!(bench.mirror.sound_trouble(), None);
        let tree = bench.mirror.tree().unwrap();
        assert_eq!(slot().file(tree).as_deref(), Some(NEW));
        bench.has_color(9);
    }

    #[test]
    fn the_old_sound_goes_after_the_pad_plays_the_new_one() {
        let mut bench = Bench::load(with_sound());
        let keep = bench.begins().keep.unwrap();
        assert_eq!((&keep.path[..], &keep.name[..]), (OLD, "Mine"));
        assert_eq!(keep.folder, Path::new("/sounds"));
        bench.placed();
        bench.sends(&[REMOUNT]);
        bench.remounted();
        bench.sends(&[GONE, PLAYS, "padName New"]);
        assert!(bench.jobs.try_recv().is_err());
        // Somebody presses it, and it plays.
        bench.state(|tree| {
            set(tree, &PAD, "padActive", Value::Bool(true));
            set(tree, &PAD, "padProgress", Value::Double(0.5));
        });
        assert_eq!(bench.ends(), [OLD]);
        bench.finishes();
    }

    #[test]
    fn another_pad_is_cleared_after_the_file_is_there() {
        let mut bench = Bench::load(with_pad(EFFECT));
        assert!(bench.begins().keep.is_none());
        bench.placed();
        bench.sends(&[REMOUNT]);
        bench.remounted();
        bench.sends(&[CLEAR]);
        bench.state(|_| {});
        // The voice effects are still there.
        bench.sends(&[ADD[0], GONE, "padName New", PLAYS]);
        bench.state(|_| {});
        assert_eq!(bench.ends(), [""; 0]);
        bench.finishes();
        assert_eq!(bench.mirror.pad_trouble(), None);
        bench.has_color(8);
    }

    #[test]
    fn a_pad_with_a_sound_is_cleared_and_can_be_another() {
        for then in [None, Some(Kind::Midi)] {
            let mut bench = Bench::new(with_sound());
            assert!(match then {
                None => bench.mirror.clear(slot()),
                Some(kind) => bench.mirror.change_kind(slot(), kind),
            });
            bench.sends(&[ON]);
            let start = bench.begins();
            assert!(start.put.is_none() && start.keep.is_some());
            bench.begun();
            bench.sends(&[GONE, CLEAR]);
            bench.state(|_| {});
            if then.is_some() {
                bench.sends(&[ADD[0], GONE]);
                bench.state(|_| {});
            }
            assert_eq!(bench.ends(), [OLD]);
            bench.finishes();
            assert_eq!(bench.mirror.pad_trouble(), None);
            let kind = slot().kind(bench.mirror.tree().unwrap());
            assert_eq!(kind, then);
            if then.is_some() {
                bench.has_color(8);
            }
        }
    }

    #[test]
    fn an_export_changes_no_pad() {
        for is_copied in [true, false] {
            let mut bench = Bench::new(with_sound());
            assert!(bench.mirror.export(slot(), "/home/a.wav".into()));
            bench.sends(&[ON]);
            let start = bench.begins();
            let wanted = (OLD.to_owned(), PathBuf::from("/home/a.wav"));
            assert_eq!(start.export, Some(wanted));
            let why = "no room".to_owned();
            bench.stored(if is_copied {
                Ok(Done::Begun { placed: None })
            } else {
                Err(why)
            });
            assert_eq!(bench.ends(), [""; 0]);
            bench.closed();
            bench.sends(&[OFF]);
            bench.is_over();
            let trouble = (!is_copied).then_some("The sound was not exported: no room.");
            assert_eq!(bench.mirror.sound_trouble(), trouble);
        }
    }

    #[test]
    fn without_the_drive_the_pad_stays_as_it_is() {
        for (tree, trouble) in [
            (streamer_x(), "The sound was not loaded: no drive."),
            (with_sound(), "The pad was not cleared: no drive."),
        ] {
            let mut bench = Bench::new(tree);
            let is_taken = slot().is_taken(bench.mirror.tree().unwrap());
            assert!(if is_taken {
                bench.mirror.clear(slot())
            } else {
                bench.mirror.load(slot(), file())
            });
            bench.sends(&[ON]);
            bench.begins();
            bench.stored(Err("no drive".into()));
            assert_eq!(bench.ends(), [""; 0]);
            bench.closed();
            bench.sends(&[OFF]);
            bench.is_over();
            assert_eq!(bench.mirror.sound_trouble(), Some(trouble));
        }
    }

    #[test]
    fn a_file_the_device_does_not_take_goes_again() {
        let mut bench = Bench::load(with_sound());
        bench.begins();
        bench.placed();
        bench.sends(&[REMOUNT]);
        bench.late();
        assert_eq!(bench.ends(), [NEW]);
        bench.closed();
        bench.sends(&[REMOUNT]);
        // It does not answer this time either.
        bench.late();
        bench.sends(&[OFF]);
        let trouble = "The sound was not loaded: the Streamer X did not take the new file.";
        assert_eq!(bench.mirror.sound_trouble(), Some(trouble));
        assert!(bench.mirror.transfer().is_none() && bench.mirror.is_open());
    }

    #[test]
    fn a_pad_that_was_changed_meanwhile_is_left_alone() {
        let mut bench = Bench::load(with_sound());
        bench.begins();
        bench.placed();
        bench.sends(&[REMOUNT]);
        let change = Change::PropertySet {
            name: "padActive".into(),
            value: Value::Bool(true),
        };
        let path = PAD.to_vec();
        let message = Message::Change { path, change };
        bench.mirror.take(Update::Event(Event::Message(message)));
        bench.remounted();
        bench.sends(&[]);
        assert_eq!(bench.ends(), [NEW]);
        bench.finishes();
        let trouble = "The sound was not loaded: the pad was changed meanwhile.";
        assert_eq!(bench.mirror.sound_trouble(), Some(trouble));
    }

    #[test]
    fn a_pad_the_device_keeps_keeps_its_file() {
        // To another type, and to a sound pad.
        let mut bench = Bench::new(with_sound());
        assert!(bench.mirror.change_kind(slot(), Kind::Midi));
        bench.begins();
        bench.begun();
        bench.sends(&[ON, GONE, CLEAR]);
        bench.state(|tree| *tree = with_sound());
        assert_eq!(bench.mirror.pad_trouble(), Some(PadTrouble::Kept(slot())));
        assert_eq!(bench.ends(), [""; 0]);
        bench.closed();
        bench.sends(&[OFF]);
        bench.is_over();

        let mut bench = Bench::load(with_pad(MIDI));
        bench.begins();
        bench.placed();
        bench.remounted();
        bench.sends(&[REMOUNT, CLEAR]);
        bench.state(|tree| *tree = with_pad(MIDI));
        assert_eq!(bench.mirror.pad_trouble(), Some(PadTrouble::Kept(slot())));
        assert_eq!(bench.ends(), [NEW]);
        bench.finishes();
    }

    #[test]
    fn a_new_sound_is_compared_with_what_was_sent() {
        type Alter = fn(&mut Node);
        let missing: Alter = |tree: &mut Node| *tree = streamer_x();
        let kept: Alter = |tree: &mut Node| *tree = with_sound();
        let renamed: Alter = |tree: &mut Node| set(tree, &PAD, "padName", text("x"));
        for (alter, trouble, removed) in [
            (missing, PadTrouble::Missing(slot()), vec![NEW]),
            // It plays the old one.
            (kept, PadTrouble::Different(slot()), vec![NEW]),
            // It plays the new one, but nothing is certain about it.
            (renamed, PadTrouble::Different(slot()), vec![]),
        ] {
            let mut bench = Bench::load(with_sound());
            bench.begins();
            bench.placed();
            bench.remounted();
            bench.sent();
            bench.state(alter);
            assert_eq!(bench.mirror.pad_trouble(), Some(trouble));
            assert_eq!(bench.ends(), removed);
            bench.finishes();
        }
    }

    #[test]
    fn a_file_another_pad_plays_is_never_deleted() {
        let mut tree = with_sound();
        let mut other = tree.at(&PAD).unwrap().clone();
        for (name, value) in &mut other.properties {
            if name == "padIdx" {
                *value = Value::Int(10);
            }
        }
        add(&mut tree, &[217], 9, other);
        let mut bench = Bench::load(tree);
        bench.begins();
        bench.placed();
        bench.remounted();
        bench.sent();
        bench.state(|_| {});
        assert_eq!(bench.ends(), [""; 0]);
        bench.finishes();
    }

    #[test]
    fn what_is_left_over_is_told() {
        let mut bench = Bench::new(with_sound());
        assert!(bench.mirror.clear(slot()));
        bench.begins();
        bench.begun();
        bench.state(|_| {});
        bench.sent();
        bench.ends();
        bench.stored(Ok(Done::Ended {
            left: Some("read-only".into()),
        }));
        bench.sends(&[REMOUNT]);
        bench.remounted();
        bench.sends(&[OFF]);
        let trouble = "The old sound is still on the Streamer X: read-only.";
        assert_eq!(bench.mirror.sound_trouble(), Some(trouble));
        // The next one begins anew.
        assert!(bench.mirror.load(slot(), file()));
        assert_eq!(bench.mirror.sound_trouble(), None);
    }

    #[test]
    fn transfer_mode_stays_on_while_the_drive_is_in_use() {
        let mut bench = Bench::new(with_sound());
        assert!(bench.mirror.export(slot(), "/home/a.wav".into()));
        bench.begins();
        bench.begun();
        bench.ends();
        bench.stored(Err("the drive is still in use by another program".into()));
        bench.sends(&[ON]);
        let mirror = &mut bench.mirror;
        assert!(mirror.transfer().is_none() && mirror.is_left_in_transfer_mode());
        assert!(mirror.sound_trouble().unwrap().contains("still in use"));
        for group in [
            Group::Pads,
            Group::ClearPads,
            Group::MakePads,
            Group::Sounds,
        ] {
            assert!(!mirror.may(group));
        }
        assert!(mirror.may(Group::Gain));
        assert!(!mirror.load(slot(), file()));

        // The user tries it again.
        assert!(mirror.end_transfer_mode());
        assert!(!mirror.end_transfer_mode());
        assert_eq!(bench.ends(), [""; 0]);
        bench.closed();
        bench.sends(&[OFF]);
        bench.is_over();
        assert!(!bench.mirror.end_transfer_mode());
    }

    #[derive(Clone, Copy, Debug)]
    enum Step {
        Opening,
        Remounting,
        Clearing,
        Making,
        Closing,
        Leaving,
    }

    const STEPS: [Step; 6] = [
        Step::Opening,
        Step::Remounting,
        Step::Clearing,
        Step::Making,
        Step::Closing,
        Step::Leaving,
    ];

    /// A change of an effect pad to a sound pad that has come to this step.
    fn come_to(step: Step) -> Bench {
        let mut bench = Bench::load(with_pad(EFFECT));
        bench.begins();
        let steps: [fn(&mut Bench); 5] = [
            Bench::placed,
            Bench::remounted,
            |bench| bench.state(|_| {}),
            |bench| {
                bench.state(|_| {});
                bench.ends();
            },
            Bench::closed,
        ];
        for go_on in steps.into_iter().take(step as usize) {
            go_on(&mut bench);
        }
        bench.sent();
        bench
    }

    #[test]
    fn trouble_ends_every_step_without_transfer_mode() {
        for step in STEPS {
            for is_late in [true, false] {
                let mut bench = come_to(step);
                let waits_for_state = matches!(step, Step::Clearing | Step::Making);
                if !is_late {
                    let lost = Event::Unreadable("?".into());
                    bench.mirror.take(Update::Event(lost));
                } else if waits_for_state {
                    bench.late();
                } else {
                    continue;
                }
                assert!(!bench.mirror.is_open(), "{step:?}");
                match step {
                    // The answer of the drive was on its way.
                    Step::Opening => bench.placed(),
                    Step::Remounting | Step::Clearing | Step::Making => {}
                    Step::Closing | Step::Leaving => assert!(bench.jobs.try_recv().is_err()),
                }
                if !matches!(step, Step::Leaving) {
                    if !matches!(step, Step::Closing) {
                        // Nobody knows what the pads play.
                        assert_eq!(bench.ends(), [""; 0], "{step:?}");
                    }
                    assert!(!bench.mirror.can_connect());
                    bench.sends(&[]);
                    bench.closed();
                }
                bench.sends(&[OFF]);
                assert!(bench.mirror.transfer().is_none(), "{step:?}");
                assert!(bench.mirror.can_connect());
            }
        }
    }

    #[test]
    fn the_end_of_the_session_ends_every_step() {
        for step in STEPS {
            let mut bench = come_to(step);
            bench.mirror.take(Update::Ended(Error::Unplugged));
            assert!(bench.mirror.transfer().is_none(), "{step:?}");
            // This closes the drive.
            let end = bench.jobs.try_recv();
            assert!(matches!(end, Err(mpsc::TryRecvError::Disconnected)));
            bench.closed();
            bench.sends(&[]);
        }
    }

    #[test]
    fn a_change_that_cannot_be_sent_still_closes_the_drive() {
        for step in STEPS {
            let mut bench = come_to(step);
            bench.sent = mpsc::channel().1;
            bench.mirror.take(Update::WriteFailed("no".into()));
            match step {
                Step::Opening => {
                    bench.placed();
                    bench.ends();
                }
                Step::Remounting | Step::Clearing | Step::Making => drop(bench.ends()),
                Step::Closing | Step::Leaving => {}
            }
            bench.closed();
            assert!(bench.mirror.transfer().is_none(), "{step:?}");
            assert!(bench.mirror.can_connect());
        }
    }

    #[test]
    fn a_reset_waits_for_the_end_of_a_transfer() {
        let bench = &mut Bench::load(streamer_x());
        let microphone = settings::read(bench.mirror.tree().unwrap()).swap_remove(0);
        let reset = microphone.microphone.unwrap().reset.unwrap();
        assert!(!bench.mirror.reset(reset));
        assert!(bench.mirror.transfer().is_some());
    }

    #[test]
    fn a_transfer_needs_its_groups() {
        let is_open = |without: Group, tree: Node| {
            let mut bench = Bench::new(tree);
            bench.mirror.access.groups.retain(|group| *group != without);
            let can_load = bench.mirror.can_load(slot());
            assert_eq!(bench.mirror.load(slot(), file()), can_load);
            can_load
        };
        for (tree, needed) in [
            (streamer_x(), vec![Group::Sounds, Group::MakePads]),
            (with_sound(), vec![Group::Sounds]),
            (
                with_pad(EFFECT),
                vec![Group::Sounds, Group::MakePads, Group::ClearPads],
            ),
        ] {
            for group in Group::ALL {
                let is_needed = needed.contains(&group);
                assert_eq!(is_open(group, tree.clone()), !is_needed, "{group:?}");
            }
        }
        // Clearing a sound needs more than clearing another pad.
        let mut bench = Bench::new(with_sound());
        let groups = &mut bench.mirror.access.groups;
        groups.retain(|group| *group != Group::Sounds);
        assert!(!bench.mirror.can_clear(slot()) && !bench.mirror.clear(slot()));
        bench.sends(&[]);
    }
}
