//! Offers a newer version of oxicaster in the title bar, installs it, and changes to it.

use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use gpui::{
    AnyElement, Context, Div, FontWeight, Role, SharedString, Task, div, prelude::*, px, text,
};
use serde::{Deserialize, Serialize};

use super::parts::{Tip, button, icon, knob, pressable, said, toggled};
use super::{Options, Oxicaster, theme};
use crate::backup;
use crate::device::Source;
use crate::program::Program;
use crate::updates::{self, Feed, Install, Release, Version};

/// The time between two looks for a newer version.
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The environment variable that has oxicaster connect at once. No argument, because a
/// version that does not know it would not start.
pub(super) const CONNECT: &str = "OXICASTER_CONNECT";

enum State {
    None,
    Available(Release),
    Installing(Version),
    /// It starts next time.
    Installed(Version),
}

#[derive(Serialize, Deserialize)]
struct Saved {
    checks: bool,
}

pub(super) struct Updates {
    /// What was started. Asked at the start, because an update replaces it.
    program: Option<Program>,
    /// Where they come from and how they get here. `None` for no updates at all.
    way: Option<(Feed, Install)>,
    path: Option<PathBuf>,
    /// Whether the user wants to know of newer versions.
    checks: bool,
    state: State,
    trouble: Option<String>,
    checking: Option<Task<()>>,
}

impl Updates {
    pub(super) fn new(options: &Options) -> Self {
        let program = Program::this().ok();
        // Headless, nobody asked for the network.
        #[cfg(feature = "remote")]
        let is_kept_out =
            gpui_remote::is_headless() && matches!(options.updates, Some(Feed::GitHub));
        #[cfg(not(feature = "remote"))]
        let is_kept_out = false;
        let feed = options.updates.clone().filter(|_| !is_kept_out);
        let way = feed.zip(program.as_ref().and_then(updates::how));
        let dir = backup::folder(matches!(options.source, Source::Usb));
        let path = dir.map(|dir| dir.join("updates.json"));
        let checks = match path.as_ref().map(fs::read) {
            Some(Ok(bytes)) => serde_json::from_slice(&bytes).is_ok_and(|Saved { checks }| checks),
            // Who turned it off would not want it back because of a fault.
            Some(Err(e)) => e.kind() == io::ErrorKind::NotFound,
            None => true,
        };
        Self {
            program,
            way,
            path,
            checks,
            state: State::None,
            trouble: None,
            checking: None,
        }
    }

    pub(super) fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }

    fn save(&self) -> io::Result<()> {
        let path = self
            .path
            .as_ref()
            .ok_or_else(|| io::Error::other("neither XDG_STATE_HOME nor HOME is set"))?;
        if let Some(dir) = path.parent() {
            DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        }
        let saved = Saved {
            checks: self.checks,
        };
        backup::replace(path, &serde_json::to_vec(&saved)?)
    }

    /// Starts the version that is installed now like this one was.
    fn start(&self, connects: bool) -> io::Result<()> {
        let program = self
            .program
            .as_ref()
            .ok_or_else(|| io::Error::other("its place is unknown"))?;
        let mut command = Command::new(&program.path);
        command
            .args(program.options)
            .args(std::env::args_os().skip(1))
            .stdin(Stdio::null())
            // Ctrl-C in a terminal is not for it.
            .process_group(0)
            .env_remove(CONNECT);
        if connects {
            command.env(CONNECT, "1");
        }
        command.spawn().map(drop)
    }
}

impl Oxicaster {
    /// Looks for a newer version now and then once a day, as long as that is wanted.
    pub(super) fn look_for_updates(&mut self, cx: &mut Context<Self>) {
        let Some((feed, _)) = self.updates.way.as_ref().filter(|_| self.updates.checks) else {
            return;
        };
        let feed = feed.clone();
        self.updates.checking = Some(cx.spawn(async move |this, cx| {
            loop {
                let (sender, answer) = async_channel::bounded(1);
                let feed = feed.clone();
                thread::spawn(move || drop(sender.send_blocking(updates::newer(&feed))));
                // Without a network there is nothing to say.
                if let Ok(Ok(newest)) = answer.recv().await {
                    let known = this.update(cx, |this, cx| {
                        let state = &mut this.updates.state;
                        if matches!(state, State::None | State::Available(_)) {
                            *state = newest.map_or(State::None, State::Available);
                            cx.notify();
                        }
                    });
                    if known.is_err() {
                        return;
                    }
                }
                cx.background_executor().timer(DAY).await;
            }
        }));
    }

    fn flip_update_checks(&mut self, cx: &mut Context<Self>) {
        let updates = &mut self.updates;
        updates.checks = !updates.checks;
        updates.trouble = updates
            .save()
            .err()
            .map(|e| format!("The choice about updates could not be saved: {e}."));
        if updates.checks {
            self.look_for_updates(cx);
        } else {
            updates.checking = None;
            if matches!(updates.state, State::Available(_)) {
                updates.state = State::None;
            }
        }
        cx.notify();
    }

    fn press_update(&mut self, cx: &mut Context<Self>) {
        let updates = &mut self.updates;
        updates.trouble = None;
        cx.notify();
        let release = match &updates.state {
            State::Available(release) => release.clone(),
            State::Installed(_) => return self.restart(cx),
            State::None | State::Installing(_) => return,
        };
        let (feed, image) = match &updates.way {
            Some((feed, Install::Replace(image))) => (feed.clone(), image.clone()),
            _ => return cx.open_url(&updates::page(release.version)),
        };
        updates.state = State::Installing(release.version);
        let (sender, answer) = async_channel::bounded(1);
        let wanted = release.clone();
        thread::spawn(move || {
            drop(sender.send_blocking(updates::install(&feed, &wanted, &image)));
        });
        cx.spawn(async move |this, cx| {
            let Ok(installed) = answer.recv().await else {
                return;
            };
            // Fails only when the app is gone.
            let _ = this.update(cx, |this, cx| {
                let updates = &mut this.updates;
                match installed {
                    Ok(()) => updates.state = State::Installed(release.version),
                    Err(why) => {
                        updates.state = State::Available(release);
                        updates.trouble = Some(format!(
                            "oxicaster could not be updated: {why}. The version you have is \
                             unchanged."
                        ));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Changes to the installed version, after a transfer if there is one.
    fn restart(&mut self, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        self.restart = Some(!self.mirror.can_connect());
        self.closes = true;
        self.watch(cx);
    }

    /// Whether the window goes now that it may close. Starts the installed version before, if
    /// that was asked for.
    pub(super) fn goes_now(&mut self, cx: &mut Context<Self>) -> bool {
        // An earlier attempt has found out that it cannot be started.
        if !self.closes {
            return false;
        }
        let Some(connects) = self.restart.take() else {
            return true;
        };
        let started = self.updates.start(connects);
        if let Err(e) = &started {
            self.closes = false;
            self.updates.trouble = Some(format!(
                "oxicaster could not be started again: {e}. Close it and open it by hand."
            ));
            cx.notify();
        }
        started.is_ok()
    }

    /// The button in the title bar, without its word where there is no room.
    pub(super) fn update_button(
        &self,
        has_room: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let updates = &self.updates;
        let (sign, label, tip) = match &updates.state {
            State::None => return None,
            State::Installing(_) => {
                return Some(
                    div()
                        .id("update")
                        .accessibility_id("update")
                        .role(Role::Label)
                        .aria_label("Updating")
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_2()
                        .text_color(theme::text_muted())
                        .child(icon("download", theme::text_muted()))
                        .when(has_room, |shown| shown.child("Updating"))
                        .into_any_element(),
                );
            }
            State::Available(Release { version, .. }) => {
                let tip = if matches!(updates.way, Some((_, Install::Replace(_)))) {
                    format!("Get oxicaster {version}. Everything goes on meanwhile")
                } else {
                    format!("oxicaster {version} is out. Opens its page")
                };
                ("download", format!("Update {version}"), tip)
            }
            State::Installed(version) => (
                "rotate-ccw",
                "Restart".to_owned(),
                format!("oxicaster {version} is installed. Press to change to it now"),
            ),
        };
        let (label, tip) = (SharedString::from(label), SharedString::from(tip));
        Some(
            pressable("update", Role::Button)
                .aria_label(label.clone())
                // Pressing it would move the window.
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .h(px(32.0))
                .map(|button| {
                    if has_room {
                        button.px_3()
                    } else {
                        button.w(px(32.0))
                    }
                })
                .rounded_md()
                .border_1()
                .border_color(theme::edge())
                .bg(theme::raised())
                .hover(|s| s.bg(theme::raised_hover()))
                .active(|s| s.bg(theme::raised_pressed()))
                .font_weight(FontWeight::MEDIUM)
                .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone())).into())
                .on_click(cx.listener(|this, _, _, cx| this.press_update(cx)))
                .child(icon(sign, theme::text()))
                .when(has_room, |button| button.child(text!(label)))
                .into_any_element(),
        )
    }

    /// The part of the About box about them.
    pub(super) fn about_updates(&self, cx: &mut Context<Self>) -> Option<Div> {
        let updates = &self.updates;
        updates.way.as_ref()?;
        let news = match &updates.state {
            State::None => None,
            State::Available(Release { version, .. }) | State::Installing(version) => {
                Some((*version, format!("Version {version} is available.")))
            }
            State::Installed(version) => Some((
                *version,
                format!("Version {version} is installed and starts next time."),
            )),
        };
        let is_on = updates.checks;
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .children(news.map(|(version, words)| {
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(said("about-version", words))
                        .child(
                            button("about-news", "What's new")
                                .on_click(move |_, _, cx| cx.open_url(&updates::page(version))),
                        )
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div().child(text!("Check for updates")).child(
                                div().text_color(theme::text_muted()).child(text!(
                                    "Asks GitHub when the window opens and once a day."
                                )),
                            ),
                        )
                        .child(
                            pressable("update-checks", Role::Switch)
                                .aria_label("Check for updates")
                                .aria_toggled(toggled(is_on))
                                .flex()
                                .items_center()
                                .gap_2()
                                .h(px(32.0))
                                .px_2()
                                .rounded_md()
                                .border_1()
                                .border_color(gpui::transparent_black())
                                .hover(|s| s.bg(theme::raised_hover()))
                                .on_click(cx.listener(|this, _, _, cx| this.flip_update_checks(cx)))
                                .child(knob(is_on, theme::text()))
                                .child(said(
                                    "update-checks-text",
                                    if is_on { "On" } else { "Off" },
                                )),
                        ),
                ),
        )
    }
}
