//! Changing settings: what a hand on a control sends to the device.

use std::sync::mpsc;
use std::time::Duration;

use async_channel::Sender;
use gpui::{Context, KeyDownEvent, MouseDownEvent, Pixels, Point, Task, Window};

use super::{Oxicaster, Status, Update, typed};
use crate::device::Writer;
use crate::settings::{
    self, Control, Group, NAME_LENGTH, Question, Reset, Setting, Slot, Source, Voice, Write,
    can_be_in_name,
};
use crate::sound;

/// Shortest time between two values of a setting, as in the RØDECaster App.
const PACE: Duration = Duration::from_millis(20);

/// How long the device gets to change what follows from a change. In the USB
/// recording of the RØDECaster App it took up to 31 ms.
const SETTLE: Duration = Duration::from_millis(300);

/// How long the device gets to send its state again.
const STATE: Duration = Duration::from_secs(5);

/// What the app does when its question is answered with yes.
#[derive(Clone, Copy)]
pub enum Asked {
    Flip(Setting),
    Reset(Reset),
    Clear(Slot),
}

/// A pad that is being cleared. Nothing can be changed until the device has sent
/// its state again: if it kept the pad, the pads behind it are not where the app
/// would expect them.
pub struct Clearing {
    pub slot: Slot,
    _timeout: Task<()>,
}

/// A reset on its way. Its steps flip Advanced; the view stays as it was.
pub struct Resetting {
    pub source: Source,
    pub is_advanced: bool,
    _steps: Task<()>,
}

/// The name of a pad or a number while it is typed.
pub struct Typing {
    pub setting: Setting,
    pub text: String,
}

/// What the pointer holds: a fader, or a point with a setting for each of its
/// directions.
pub struct Drag {
    from: Point<Pixels>,
    held: Vec<Held>,
    /// Brings back the values from before.
    before: Vec<Write>,
}

impl Drag {
    fn has_moved(&self) -> bool {
        self.held.iter().any(|held| held.position.is_some())
    }
}

struct Held {
    /// The setting, and the other one of the source if the two are linked.
    settings: Vec<Setting>,
    way: Way,
    start: f64,
    /// Where the hand has moved it. `None` until then.
    position: Option<f64>,
}

/// How a movement of the pointer moves a setting.
#[derive(Clone, Copy)]
pub enum Way {
    /// Up, from one end to the other in this distance. A negative one goes down.
    Up(Pixels),
    /// Up, this far for each dB.
    Level(Pixels),
    /// To the right, from one end to the other in this distance.
    Right(Pixels),
    /// To the right on the scale of pitch, which is this wide.
    Pitch(Pixels),
}

impl Way {
    /// Where a slider is that was at `start` before the hand moved `by`. This may
    /// be beyond its ends.
    pub fn moved(self, setting: Setting, start: f64, by: Point<Pixels>) -> f64 {
        let (min, max) = setting.range();
        match self {
            Self::Up(travel) => start + f64::from(-by.y / travel) * (max - min),
            Self::Level(per_db) => setting.raised(start, f64::from(-by.y / per_db)),
            Self::Right(travel) => start + f64::from(by.x / travel) * (max - min),
            Self::Pitch(width) => {
                let place = sound::place(setting.amount(start) as f32);
                let frequency = sound::frequency(place + by.x / width);
                setting.position_of(f64::from(frequency))
            }
        }
    }
}

/// Sends changes until the app or the session drops the other end. Of several
/// values for one setting that are waiting, only the newest is sent.
pub fn send_changes(mut writer: Writer, changes: &mpsc::Receiver<Write>, app: &Sender<Update>) {
    while let Ok(first) = changes.recv() {
        let mut waiting = vec![first];
        for newer in changes.try_iter() {
            waiting.retain(|older| !older.is_same_setting(&newer));
            waiting.push(newer);
        }
        for change in &waiting {
            let sent = writer.change(change).and_then(|()| {
                if change.moves_nodes() {
                    std::thread::sleep(SETTLE);
                    writer.ask_for_state()?;
                }
                Ok(())
            });
            if let Err(e) = sent {
                drop(app.send_blocking(Update::WriteFailed(e.to_string())));
                return;
            }
        }
        std::thread::sleep(PACE);
    }
}

impl Oxicaster {
    /// Whether the shown state may differ from that of the device, or there is
    /// no backup of it. Only connecting again gets out of this.
    pub(super) fn is_stuck(&self) -> bool {
        self.lost > 0 || self.write_failed.is_some() || self.backup_failed.is_some()
    }

    pub(super) fn can_change(&self, group: Group) -> bool {
        matches!(self.status, Status::Connected)
            && !self.is_stuck()
            && self.clearing.is_none()
            && self.access.groups.contains(&group)
    }

    fn write(&mut self, writes: Vec<Write>, cx: &mut Context<Self>) {
        for write in writes {
            let (Some(tree), Some(link)) = (&self.tree, &self.link) else {
                return;
            };
            if !self.can_change(write.group()) {
                return;
            }
            if write.is_in(tree) {
                continue;
            }
            let (path, change) = write.change();
            // Fails only after an error that is on its way to the app.
            if link.changes.send(write).is_err() {
                return;
            }
            self.change(path, change);
        }
        self.unmark_later(cx);
        cx.notify();
    }

    /// Shows a microphone, and selects it on the device if that is possible.
    pub(super) fn choose(&mut self, source: Source, cx: &mut Context<Self>) {
        // A held fader belongs to the microphone it was grabbed at.
        if self.drag.is_some() {
            return;
        }
        if source != self.chosen.source {
            self.pointed = None;
        }
        self.chosen.change(source);
        let select = self
            .tree
            .as_ref()
            .and_then(|tree| settings::select(tree, source));
        self.write(select.into_iter().collect(), cx);
        cx.notify();
    }

    /// Shows the microphone that is selected on the device.
    pub(super) fn follow_selection(&mut self) {
        if self.drag.is_none()
            && let Some(source) = self.tree.as_ref().and_then(settings::selected)
        {
            self.chosen.change(source);
        }
    }

    fn slide(&mut self, setting: Setting, position: f64, cx: &mut Context<Self>) {
        let Some(tree) = &self.tree else { return };
        let writes: Option<Vec<_>> = [Some(setting), setting.linked(tree)]
            .into_iter()
            .flatten()
            .map(|setting| setting.slide(tree, position))
            .collect();
        self.write(writes.unwrap_or_default(), cx);
    }

    /// Moves a slider to a position the user chose.
    pub(super) fn set_to(&mut self, setting: Setting, position: f64, cx: &mut Context<Self>) {
        if self.drag.is_none() && self.resetting.is_none() {
            self.slide(setting, position, cx);
        }
    }

    /// Sets sliders to the defaults of the device.
    pub(super) fn restore(&mut self, settings: &[Setting], cx: &mut Context<Self>) {
        let Some(tree) = &self.tree else { return };
        if self.drag.is_some() || self.resetting.is_some() {
            return;
        }
        let writes: Option<Vec<_>> = settings
            .iter()
            .map(|setting| setting.restore(tree))
            .collect();
        self.write(writes.unwrap_or_default(), cx);
    }

    /// Moves a slider by one step. What was typed for it is gone.
    pub(super) fn nudge(&mut self, setting: Setting, up: bool, cx: &mut Context<Self>) {
        if self.drag.is_some() || self.resetting.is_some() {
            return;
        }
        self.typing.take_if(|typing| typing.setting == setting);
        if let Some(Control::Slider { position, .. }) =
            self.tree.as_ref().and_then(|tree| setting.now(tree))
        {
            self.slide(setting, setting.step(position, up), cx);
        }
    }

    /// Flips a switch, or asks first when that has consequences.
    pub(super) fn flip(&mut self, setting: Setting, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tree) = &self.tree else { return };
        if self.resetting.is_some() {
            return;
        }
        if setting.question(tree).is_some() {
            self.ask(Asked::Flip(setting), window, cx);
        } else {
            self.flip_now(setting, cx);
        }
    }

    fn flip_now(&mut self, setting: Setting, cx: &mut Context<Self>) {
        let Some(tree) = &self.tree else { return };
        if let Some(Control::Switch(on)) = setting.now(tree) {
            // Off before on, like the RØDECaster App.
            let excluded = if on {
                Vec::new()
            } else {
                setting.excluded(tree)
            };
            let writes: Option<Vec<_>> = excluded
                .into_iter()
                .map(|other| other.switch(tree, false))
                .chain([setting.switch(tree, !on)])
                .collect();
            self.write(writes.unwrap_or_default(), cx);
        }
    }

    /// Takes one of the choices of a setting.
    pub(super) fn pick(&mut self, setting: Setting, index: usize, cx: &mut Context<Self>) {
        if self.drag.is_some() || self.resetting.is_some() {
            return;
        }
        let write = self
            .tree
            .as_ref()
            .and_then(|tree| setting.choose(tree, index));
        self.write(write.into_iter().collect(), cx);
    }

    /// Shows a pad. The device stays at its own bank, and an effect pad stays off.
    pub(super) fn show_pad(&mut self, bank: usize, position: usize, cx: &mut Context<Self>) {
        // A held fader belongs to the pad it was grabbed at.
        if self.drag.is_some() {
            return;
        }
        self.finish_typing(cx);
        self.look_at(bank, position);
        cx.notify();
    }

    /// Turns to a pad, and to its first voice effect that is on.
    pub(super) fn look_at(&mut self, bank: usize, position: usize) {
        self.bank = bank;
        self.position = position;
        let on = self
            .tree
            .as_ref()
            .and_then(|tree| settings::first_voice(tree, Slot::new(bank, position)));
        self.voice = on.unwrap_or(Voice::Reverb);
    }

    /// Takes a key for the name of a pad.
    pub(super) fn type_name(
        &mut self,
        setting: Setting,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.keystroke.key.as_str() {
            "enter" => {
                self.finish_typing(cx);
                window.focus(&self.focus, cx);
            }
            "escape" => self.typing = None,
            key => {
                let typed = typed(event);
                if key != "backspace" && typed.is_none() {
                    return;
                }
                let Some(tree) = &self.tree else { return };
                let typing = self.typing.get_or_insert_with(|| Typing {
                    setting,
                    text: setting.text(tree).unwrap_or_default(),
                });
                if key == "backspace" {
                    typing.text.pop();
                } else {
                    let room = NAME_LENGTH.saturating_sub(typing.text.chars().count());
                    let typed = typed.unwrap_or_default().chars();
                    typing
                        .text
                        .extend(typed.filter(|c| can_be_in_name(*c)).take(room));
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Takes a key for a number of a MIDI pad. The first digit replaces it.
    pub(super) fn type_number(
        &mut self,
        setting: Setting,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        /// No number has more digits.
        const LENGTH: usize = 3;
        match event.keystroke.key.as_str() {
            "enter" => self.finish_typing(cx),
            "escape" => self.typing = None,
            "backspace" => {
                if let Some(typing) = &mut self.typing {
                    typing.text.pop();
                }
            }
            _ => {
                let digit = typed(event).filter(|typed| typed.chars().all(|c| c.is_ascii_digit()));
                let Some(digit) = digit else { return };
                let typing = self.typing.get_or_insert_with(|| Typing {
                    setting,
                    text: String::new(),
                });
                if typing.text.len() < LENGTH {
                    typing.text.push_str(digit);
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Sends the name or the number that was typed, once. No digits are no number.
    pub(super) fn finish_typing(&mut self, cx: &mut Context<Self>) {
        let Some(Typing { setting, text }) = self.typing.take() else {
            return;
        };
        if setting.is_typed() {
            if let Ok(number) = text.parse::<u16>() {
                self.slide(setting, f64::from(number), cx);
            }
        } else {
            let write = self
                .tree
                .as_ref()
                .and_then(|tree| setting.rename(tree, &text));
            self.write(write.into_iter().collect(), cx);
        }
        cx.notify();
    }

    pub(super) fn ask(&mut self, what: Asked, window: &mut Window, cx: &mut Context<Self>) {
        if self.resetting.is_none() {
            self.asking = Some(what);
            window.focus(&self.dialog_focus, cx);
            cx.notify();
        }
    }

    /// The question that is open. `None` when the state changed meanwhile, so
    /// that there is nothing to ask any more.
    pub(super) fn open_question(&self) -> Option<Question> {
        match self.asking? {
            Asked::Flip(setting) => setting.question(self.tree.as_ref()?),
            Asked::Reset(reset) => Some(reset.question()),
            Asked::Clear(slot) => slot.clear_question(self.tree.as_ref()?),
        }
    }

    /// Closes the open question.
    pub(super) fn answer(&mut self, go_on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let go_on = go_on && self.open_question().is_some();
        let asked = self.asking.take().filter(|_| go_on);
        window.focus(&self.focus, cx);
        cx.notify();
        match asked {
            Some(Asked::Flip(setting)) => self.flip_now(setting, cx),
            Some(Asked::Reset(reset)) => self.reset(reset, cx),
            Some(Asked::Clear(slot)) => self.clear(slot, cx),
            None => {}
        }
    }

    fn clear(&mut self, slot: Slot, cx: &mut Context<Self>) {
        let Some(write) = self.tree.as_ref().and_then(|tree| slot.clear(tree)) else {
            return;
        };
        self.write(vec![write], cx);
        let timeout = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STATE).await;
            // Fails only when the app is gone.
            let _ = this.update(cx, |this, cx| {
                if this.clearing.take().is_some() {
                    this.write_failed = Some(
                        "the Streamer X did not send its state after a pad was cleared".into(),
                    );
                    cx.notify();
                }
            });
        });
        self.kept = None;
        self.clearing = Some(Clearing {
            slot,
            _timeout: timeout,
        });
    }

    fn reset(&mut self, reset: Reset, cx: &mut Context<Self>) {
        let Some(tree) = &self.tree else { return };
        let steps = reset.steps(tree);
        let is_advanced = reset.is_advanced(tree);
        let steps = cx.spawn(async move |this, cx| {
            for step in steps {
                let went_on = this.update(cx, |this, cx| {
                    let writes: Option<Vec<_>> = this
                        .tree
                        .as_ref()
                        .and_then(|tree| step.iter().map(|step| step.write(tree)).collect());
                    let went_on = writes.is_some();
                    this.write(writes.unwrap_or_default(), cx);
                    went_on
                });
                if !went_on.unwrap_or(false) {
                    break;
                }
                cx.background_executor().timer(SETTLE).await;
            }
            // Fails only when the app is gone.
            let _ = this.update(cx, |this, cx| {
                this.resetting = None;
                cx.notify();
            });
        });
        self.resetting = Some(Resetting {
            source: reset.source(),
            is_advanced,
            _steps: steps,
        });
    }

    /// Takes a press on values that a double click sets to their defaults. The
    /// second of two quick drags is no double click.
    pub(super) fn press(
        &mut self,
        what: &[(Setting, Way)],
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let settings: Vec<_> = what.iter().map(|(setting, _)| *setting).collect();
        let is_double = event.click_count == 2 && !self.has_moved;
        if is_double && settings.iter().all(|setting| setting.has_default()) {
            self.restore(&settings, cx);
        } else {
            self.grab(what, event.position);
        }
    }

    pub(super) fn grab(&mut self, what: &[(Setting, Way)], from: Point<Pixels>) {
        let Some(tree) = &self.tree else { return };
        if self.resetting.is_some() {
            return;
        }
        let held: Option<Vec<_>> = what
            .iter()
            .map(|(setting, way)| {
                let Control::Slider { position, .. } = setting.now(tree)? else {
                    return None;
                };
                Some(Held {
                    settings: [Some(*setting), setting.linked(tree)]
                        .into_iter()
                        .flatten()
                        .collect(),
                    way: *way,
                    start: position,
                    position: None,
                })
            })
            .collect();
        let Some(held) = held else { return };
        self.drag = Some(Drag {
            from,
            before: held
                .iter()
                .flat_map(|held| &held.settings)
                .filter_map(|setting| setting.keep(tree))
                .collect(),
            held,
        });
    }

    pub(super) fn drag_to(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        let (Some(drag), Some(tree)) = (&mut self.drag, &self.tree) else {
            return;
        };
        let mut moves = Vec::new();
        for held in &mut drag.held {
            let setting = held.settings[0];
            let Some(Control::Slider { min, max, .. }) = setting.now(tree) else {
                continue;
            };
            let position = held.way.moved(setting, held.start, to - drag.from);
            let position = setting.snap_by_hand(position).clamp(min, max);
            // A click that trembles changes nothing.
            if held.position.is_none() && position == setting.snap_by_hand(held.start) {
                continue;
            }
            if held.position != Some(position) {
                held.position = Some(position);
                moves.push((setting, position));
            }
        }
        for (setting, position) in moves {
            self.slide(setting, position, cx);
        }
    }

    pub(super) fn let_go(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            self.has_moved = drag.has_moved();
            self.follow_selection();
            cx.notify();
        }
    }

    /// Ends a drag and brings back the values from before.
    pub(super) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            self.has_moved = drag.has_moved();
            if self.has_moved {
                self.write(drag.before, cx);
            }
            self.follow_selection();
        }
        cx.notify();
    }

    /// Where the hand holds this slider, whatever the device reports meanwhile.
    pub(super) fn held_at(&self, setting: Setting) -> Option<f64> {
        let drag = self.drag.as_ref()?;
        let held = drag
            .held
            .iter()
            .find(|held| held.settings.contains(&setting))?;
        held.position
    }
}
