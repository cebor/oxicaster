//! Changing settings: what a hand on a control does. What may be changed now, and
//! what is sent for it, is decided in `mirror`.

use std::path::{Path, PathBuf};

use gpui::{Context, KeyDownEvent, MouseDownEvent, PathPromptOptions, Pixels, Point, Window};

use super::sources::Lower;
use super::{Oxicaster, typed};
use crate::mirror::{self, Mirror};
use crate::mix::Order;
use crate::presets::{Mix, Preset};
use crate::settings::{
    self, Control, Group, Kind, NAME_LENGTH, Question, Reset, Setting, Slot, Source, Voice, Write,
    can_be_in_name,
};
use crate::sound;
use crate::sounds::{self, SoundFile};

/// What the app does when its question is answered with yes.
#[derive(Clone)]
pub enum Asked {
    Flip(Setting),
    Reset(Reset),
    Clear(Slot),
    /// Gives a pad another type.
    Change(Slot, Kind),
    /// Gives a pad this sound.
    Load(Slot, SoundFile),
    /// Removes the Virtual source with this key.
    Remove(String),
    TurnMonitorOn,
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

/// The name of a file for the user.
fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

impl Oxicaster {
    /// Whether this setting may be changed now.
    fn may_change(&self, setting: Setting) -> bool {
        setting.group().is_some_and(|group| self.mirror.may(group))
    }

    /// The same, and no hand holds a fader.
    fn is_free(&self, setting: Setting) -> bool {
        self.drag.is_none() && self.may_change(setting)
    }

    /// Shows a microphone, and selects it on the device if that is possible.
    pub(super) fn choose(&mut self, source: Source, cx: &mut Context<Self>) {
        // A held fader belongs to the microphone it was grabbed at.
        if self.drag.is_some() || self.mixing.is_held() {
            return;
        }
        if source != self.chosen.source {
            self.pointed = None;
        }
        self.show_lower(Lower::Effects, cx);
        self.chosen.change(source);
        self.act(cx, |mirror| mirror.select(source));
    }

    /// Shows the microphone that is selected on the device.
    pub(super) fn follow_selection(&mut self) {
        if self.drag.is_none()
            && let Some(source) = self.mirror.tree().and_then(settings::selected)
        {
            self.chosen.change(source);
        }
    }

    /// Moves a slider to a position the user chose.
    pub(super) fn set_to(&mut self, setting: Setting, position: f64, cx: &mut Context<Self>) {
        if self.is_free(setting) {
            self.act(cx, |mirror| mirror.slide(setting, position));
        }
    }

    /// Takes a preset, or Custom for `None`. Nothing of the user's own is lost: Custom is
    /// on the disk before a preset is sent.
    pub(super) fn choose_preset(&mut self, to: Option<Preset>, cx: &mut Context<Self>) {
        if self.drag.is_some()
            || self.mixing.is_held()
            || !self.mirror.may(Group::MixLevels)
            || !self.presets.is_usable()
        {
            return;
        }
        let Some(now) = self.mirror.tree().and_then(Mix::read) else {
            return;
        };
        if let Some(preset) = to {
            if self.presets.choose(preset, now) {
                self.act(cx, |mirror| mirror.set_mix(preset.mix()));
            }
        } else if self.presets.active().is_some() {
            if let Some(custom) = self.presets.custom()
                && !self.act(cx, |mirror| mirror.set_mix(custom))
            {
                return;
            }
            self.presets.choose_custom();
        }
        cx.notify();
    }

    /// Sets sliders to the defaults of the device.
    pub(super) fn restore(&mut self, settings: &[Setting], cx: &mut Context<Self>) {
        if settings.iter().all(|setting| self.is_free(*setting)) {
            self.act(cx, |mirror| mirror.restore(settings));
        }
    }

    /// Moves a slider by one step. What was typed for it is gone.
    pub(super) fn nudge(&mut self, setting: Setting, up: bool, cx: &mut Context<Self>) {
        if !self.is_free(setting) {
            return;
        }
        self.typing.take_if(|typing| typing.setting == setting);
        if let Some(Control::Slider { position, .. }) =
            self.mirror.tree().and_then(|tree| setting.now(tree))
        {
            let next = setting.step(position, up);
            self.act(cx, |mirror| mirror.slide(setting, next));
        }
    }

    /// Flips a switch, or asks first when that has consequences.
    pub(super) fn flip(&mut self, setting: Setting, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tree) = self.mirror.tree().filter(|_| self.may_change(setting)) else {
            return;
        };
        if setting.question(tree).is_some() {
            self.ask(Asked::Flip(setting), window, cx);
        } else {
            self.act(cx, |mirror| mirror.flip(setting));
        }
    }

    /// Takes one of the choices of a setting.
    pub(super) fn pick(&mut self, setting: Setting, index: usize, cx: &mut Context<Self>) {
        if self.is_free(setting) {
            self.act(cx, |mirror| mirror.choose(setting, index));
        }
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
            .mirror
            .tree()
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
                let Some(tree) = self.mirror.tree() else {
                    return;
                };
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
                self.act(cx, |mirror| mirror.slide(setting, f64::from(number)));
            }
        } else {
            self.act(cx, |mirror| mirror.rename(setting, &text));
        }
        cx.notify();
    }

    pub(super) fn ask(&mut self, what: Asked, window: &mut Window, cx: &mut Context<Self>) {
        if self.mirror.resetting().is_none() {
            // A file dialog may answer while it is open.
            self.about = None;
            self.asking = Some(what);
            window.focus(&self.dialog_focus, cx);
            cx.notify();
        }
    }

    /// The question that is open. `None` when the state changed meanwhile, so
    /// that there is nothing to ask any more.
    pub(super) fn open_question(&self) -> Option<Question> {
        let sounds = self.mirror.sounds();
        match self.asking.as_ref()? {
            Asked::Flip(setting) => setting.question(self.mirror.tree()?),
            Asked::Reset(reset) => Some(reset.question()),
            Asked::Clear(slot) => slot.clear_question(self.mirror.tree()?, sounds),
            Asked::Change(slot, kind) => slot.change_question(self.mirror.tree()?, *kind, sounds),
            Asked::Load(slot, file) => {
                let name = file_name(&file.path);
                slot.load_question(self.mirror.tree()?, &name, sounds)
            }
            Asked::Remove(key) => self.mixing.remove_question(key),
            Asked::TurnMonitorOn => self.mixing.monitor_question(),
        }
    }

    /// Closes the open question.
    pub(super) fn answer(&mut self, go_on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let go_on = go_on && self.open_question().is_some();
        let asked = self.asking.take().filter(|_| go_on);
        window.focus(&self.focus, cx);
        cx.notify();
        match asked {
            Some(Asked::Flip(setting)) => self.act(cx, |mirror| mirror.flip(setting)),
            Some(Asked::Reset(reset)) => self.reset(reset, cx),
            Some(Asked::Clear(slot)) => {
                self.act(cx, |mirror| mirror.clear(slot));
            }
            Some(Asked::Change(slot, kind)) => self.change_kind(slot, kind, cx),
            Some(Asked::Load(slot, file)) => self.load(slot, file, cx),
            Some(Asked::Remove(key)) => self.order(Order::Remove(key), cx),
            Some(Asked::TurnMonitorOn) => self.turn_monitor_on(cx),
            None => {}
        }
    }

    /// Lets the user choose a sound for this place.
    pub(super) fn choose_sound(&mut self, slot: Slot, window: &Window, cx: &mut Context<Self>) {
        self.refused = None;
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Load".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            // It is gone without an answer when the app ends.
            let Ok(chosen) = chosen.await else { return };
            // Fails only when the window is gone.
            let _ = this.update_in(cx, |this, window, cx| match chosen {
                Ok(paths) => {
                    if let Some(path) = paths.into_iter().flatten().next() {
                        this.take_sound(slot, &path, window, cx);
                    }
                }
                Err(e) => this.refuse(format!("The file dialog does not open: {e}."), cx),
            });
        })
        .detach();
    }

    /// Takes a file that was dropped on a place, which is shown then.
    pub(super) fn drop_sound(
        &mut self,
        slot: Slot,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_pad(slot.bank(), slot.position(), cx);
        self.take_sound(slot, path, window, cx);
        // The Flatpak sees only files from its dialog.
        if let Some(why) = &mut self.refused
            && Path::new("/.flatpak-info").exists()
        {
            why.push_str(" Use Load sound instead.");
        }
    }

    /// Loads a sound, or asks first where there is something already.
    fn take_sound(&mut self, slot: Slot, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.refused = None;
        let file = match sounds::look_at(path) {
            Ok(file) => file,
            Err(why) => return self.refuse(why, cx),
        };
        let asked = Asked::Load(slot, file.clone());
        let is_taken = self.mirror.tree().is_some_and(|tree| slot.is_taken(tree));
        if is_taken && self.mirror.can_load(slot) {
            self.ask(asked, window, cx);
        } else {
            self.load(slot, file, cx);
        }
    }

    fn load(&mut self, slot: Slot, file: SoundFile, cx: &mut Context<Self>) {
        if !self.act(cx, |mirror| mirror.load(slot, file)) {
            self.refuse("No sound can be loaded on this pad now.".into(), cx);
        }
    }

    fn refuse(&mut self, why: String, cx: &mut Context<Self>) {
        self.refused = Some(why);
        cx.notify();
    }

    /// Lets the user choose where the sound of this pad is copied to.
    pub(super) fn export_sound(&mut self, slot: Slot, window: &Window, cx: &mut Context<Self>) {
        self.refused = None;
        let Some(tree) = self.mirror.tree() else {
            return;
        };
        let Some(file) = slot.known_file(tree) else {
            return;
        };
        let name = slot.called(tree).unwrap_or_else(|| "Sound".into());
        let extension = Path::new(&file).extension().unwrap_or_default();
        let name = format!("{}.{}", name.replace('/', "_"), extension.display());
        let home = std::env::var_os("HOME").map_or_else(|| "/".into(), PathBuf::from);
        let chosen = cx.prompt_for_new_path(&home, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            // It is gone without an answer when the app ends.
            let Ok(chosen) = chosen.await else { return };
            // Fails only when the window is gone.
            let _ = this.update_in(cx, |this, _, cx| match chosen {
                Ok(Some(to)) => {
                    if !this.act(cx, |mirror| mirror.export(slot, to)) {
                        this.refuse("This sound cannot be exported now.".into(), cx);
                    }
                }
                Ok(None) => {}
                Err(e) => this.refuse(format!("The file dialog does not open: {e}."), cx),
            });
        })
        .detach();
    }

    pub(super) fn make(&mut self, slot: Slot, kind: Kind, cx: &mut Context<Self>) {
        if self.act(cx, |mirror| mirror.make(slot, kind)) {
            self.voice = Voice::Reverb;
        }
    }

    fn change_kind(&mut self, slot: Slot, kind: Kind, cx: &mut Context<Self>) {
        if self.act(cx, |mirror| mirror.change_kind(slot, kind)) {
            self.voice = Voice::Reverb;
        }
    }

    fn reset(&mut self, reset: Reset, cx: &mut Context<Self>) {
        if !self.act(cx, |mirror| mirror.reset(reset)) {
            return;
        }
        self.waiting = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(mirror::SETTLE).await;
                let goes_on = this.update(cx, |this, cx| this.act(cx, Mirror::go_on));
                // Fails only when the app is gone.
                if !goes_on.unwrap_or(false) {
                    return;
                }
            }
        }));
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
        let Some(tree) = self.mirror.tree() else {
            return;
        };
        if !what.iter().all(|(setting, _)| self.may_change(*setting)) {
            return;
        }
        let held: Option<Vec<_>> = what
            .iter()
            .map(|(setting, way)| {
                let Control::Slider { position, .. } = setting.now(tree)? else {
                    return None;
                };
                Some(Held {
                    settings: self.mirror.together(*setting),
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
        self.pull_to(to.y, cx);
        let (Some(drag), Some(tree)) = (&mut self.drag, self.mirror.tree()) else {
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
            self.act(cx, |mirror| mirror.slide(setting, position));
        }
    }

    pub(super) fn let_go(&mut self, cx: &mut Context<Self>) {
        self.end_pull(cx);
        if let Some(drag) = self.drag.take() {
            self.has_moved = drag.has_moved();
            self.follow_selection();
            cx.notify();
        }
    }

    /// Ends a drag and brings back the values from before.
    pub(super) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        self.cancel_pull(cx);
        if let Some(drag) = self.drag.take() {
            self.has_moved = drag.has_moved();
            if self.has_moved {
                self.act(cx, |mirror| mirror.send_back(drag.before));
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
