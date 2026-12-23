//! Changing settings: what a hand on a control sends to the device.

use std::sync::mpsc;
use std::time::Duration;

use async_channel::Sender;
use gpui::{Context, Pixels, Window};

use super::{Oxicaster, Status, Update};
use crate::device::Writer;
use crate::settings::{Control, Group, Setting, Write};

/// How far a slider moves from one end to the other.
pub const TRACK: Pixels = gpui::px(140.0);

/// Shortest time between two values of a setting, as in the RØDECaster App.
const PACE: Duration = Duration::from_millis(20);

/// A slider held by the pointer.
pub struct Drag {
    /// The slider, and the other one of the source if the two are linked.
    settings: Vec<Setting>,
    from: Pixels,
    start: f64,
    /// Where the hand has moved it. `None` until then.
    position: Option<f64>,
    /// Brings back the values from before.
    before: Vec<Write>,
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
            if let Err(e) = writer.change(change) {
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

    fn slide(&mut self, setting: Setting, position: f64, cx: &mut Context<Self>) {
        let Some(tree) = &self.tree else { return };
        let writes: Option<Vec<_>> = [Some(setting), setting.linked(tree)]
            .into_iter()
            .flatten()
            .map(|setting| setting.slide(tree, position))
            .collect();
        self.write(writes.unwrap_or_default(), cx);
    }

    /// Moves a slider by one step.
    pub(super) fn nudge(&mut self, setting: Setting, up: bool, cx: &mut Context<Self>) {
        if self.drag.is_some() {
            return;
        }
        if let Some(Control::Slider { position, .. }) =
            self.tree.as_ref().and_then(|tree| setting.now(tree))
        {
            self.slide(setting, setting.step(position, up), cx);
        }
    }

    /// Flips a switch, or asks first when that has consequences.
    pub(super) fn flip(&mut self, setting: Setting, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tree) = &self.tree else { return };
        if setting.question(tree).is_some() {
            self.asking = Some(setting);
            window.focus(&self.hint_focus, cx);
            cx.notify();
        } else {
            self.flip_now(setting, cx);
        }
    }

    fn flip_now(&mut self, setting: Setting, cx: &mut Context<Self>) {
        let Some(tree) = &self.tree else { return };
        if let Some(Control::Switch(on)) = setting.now(tree) {
            let write = setting.switch(tree, !on);
            self.write(write.into_iter().collect(), cx);
        }
    }

    /// Closes the question that `flip` asked.
    pub(super) fn answer(&mut self, go_on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let asked = self.asking.take();
        window.focus(&self.focus, cx);
        cx.notify();
        // Without the question any more, the switch changed meanwhile.
        if go_on
            && let (Some(setting), Some(tree)) = (asked, &self.tree)
            && setting.question(tree).is_some()
        {
            self.flip_now(setting, cx);
        }
    }

    pub(super) fn grab(&mut self, setting: Setting, from: Pixels) {
        let Some(tree) = &self.tree else { return };
        let Some(Control::Slider { position, .. }) = setting.now(tree) else {
            return;
        };
        let settings: Vec<_> = [Some(setting), setting.linked(tree)]
            .into_iter()
            .flatten()
            .collect();
        self.drag = Some(Drag {
            before: settings.iter().filter_map(|s| s.keep(tree)).collect(),
            settings,
            from,
            start: position,
            position: None,
        });
    }

    pub(super) fn drag_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let (Some(drag), Some(tree)) = (&mut self.drag, &self.tree) else {
            return;
        };
        let setting = drag.settings[0];
        let Some(Control::Slider { min, max, .. }) = setting.now(tree) else {
            return;
        };
        let moved = f64::from((x - drag.from) / TRACK) * (max - min);
        let position = setting.snap(drag.start + moved).clamp(min, max);
        // A click that trembles changes nothing.
        if drag.position.is_none() && position == setting.snap(drag.start) {
            return;
        }
        if drag.position != Some(position) {
            drag.position = Some(position);
            self.slide(setting, position, cx);
        }
    }

    pub(super) fn let_go(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    /// Ends a drag and brings back the values from before.
    pub(super) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take()
            && drag.position.is_some()
        {
            self.write(drag.before, cx);
        }
        cx.notify();
    }

    /// Where the hand holds this slider, whatever the device reports meanwhile.
    pub(super) fn held_at(&self, setting: Setting) -> Option<f64> {
        let drag = self.drag.as_ref()?;
        drag.position.filter(|_| drag.settings.contains(&setting))
    }
}
