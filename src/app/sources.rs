//! The Virtual sources and the Monitor, below the mixer in place of the effects. The
//! service looks after them (`mix`); this shows what it says and tells it what to do.

mod editor;
mod monitor;
mod programs;

use programs::Shelf;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::{self, ErrorKind};
use std::rc::Rc;
use std::time::{Duration, Instant};

use async_channel::Sender;
use gpui::{
    AnyElement, App, Context, Div, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, Pixels, Rgba, Role, ScrollHandle, SharedString, Stateful, Task, Window,
    accesskit, div, prelude::*, px, relative,
};

use super::controls::Asked;
use super::mixer::{Look, Sizes, track};
use super::parts::{
    BODY, LARGE, Tip, any, button, focusable, icon, knob, panel, pressable, said, tab, toggled,
};
use super::{Oxicaster, Page, graph, motion, theme};
use crate::mix::{
    self, Card, Icon, Level, MONITOR, Monitor, News, Next, Order, Outlet, Place, Saved, Sound,
    State, Switched, VirtualSource, login,
};
use crate::settings::Source;
use crate::sound::SILENCE;

/// What the panel below the mixer shows.
#[derive(Clone, Copy, PartialEq)]
pub enum Lower {
    Effects,
    VirtualSources,
    Monitor,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Off,
    /// The service has not said yet that it is on.
    Starting,
    On,
    Stopping,
}

#[derive(Default)]
struct Switch {
    /// What the service was asked for and has not said yet.
    wants: Option<bool>,
    /// Why it is off although it should not be.
    trouble: Option<String>,
}

/// The fader in the hand.
struct Pull {
    /// The key of its Virtual source, or `MONITOR`.
    key: String,
    from: Pixels,
    travel: Pixels,
    start: f64,
    /// Where the hand has moved it. `None` until then.
    position: Option<f64>,
}

/// How often the next service is looked for.
const LOOK: Duration = Duration::from_millis(50);

/// How long it is looked for. The guard needs less for all its attempts.
const LOOK_AT_MOST: Duration = Duration::from_secs(20);

const REPLACED: &str =
    "another version of oxicaster took over. Close this window and open it again";

/// What the app knows about the service.
pub struct Mixing {
    /// `None` where there is no PipeWire to mix in.
    place: Option<Place>,
    /// The way to the service, while there is one.
    joined: Option<(mix::Service, Task<()>)>,
    /// What the service said last.
    told: Option<State>,
    /// Whether it has not said yet what was on before the app was opened.
    is_resuming: bool,
    /// Whether it is of another version and was told to end.
    is_replacing: bool,
    /// The search for the next service, after one that is gone without a word, until that
    /// one says something. All stays as it was meanwhile.
    rejoining: Option<Task<()>>,
    /// Whether the service has not said anything about its state yet.
    is_new: bool,
    /// What was ordered while there was no service.
    unsent: Vec<Order>,
    /// Why the last changes are not saved.
    unsaved: Option<String>,
    /// Has the service start at each login or not, and takes what there is to say about it.
    login: Option<(Sender<bool>, Task<()>)>,
    /// Why it does not start at each login although it should, or the other way round.
    login_trouble: Option<String>,
    /// Whether the settings could not be read when the app was opened.
    is_unreadable: bool,
    sources_switch: Switch,
    monitor_switch: Switch,
    /// The settings of the Monitor, also while there is no service. Whether it is on
    /// is said by `phase`.
    monitor: Monitor,
    /// The sound card that was chosen, until the service says that it knows it.
    wants_card: Option<Card>,
    cards: Option<monitor::Cards>,
    /// How loud everything is now. `None` while that is not shown.
    sound: Option<Sound>,
    /// Draws again when the last marks begin to fall.
    settles: Option<Task<()>>,
    pull: Option<Pull>,
    /// The places a program can go to, while they are open.
    menu: Option<programs::Menu>,
    menu_focus: FocusHandle,
    /// The Virtual source that is changed or added, while that is open.
    editor: Option<editor::Editor>,
    pub focuses: editor::Focuses,
    /// Those of the names of the Virtual sources, by their keys.
    names: HashMap<String, FocusHandle>,
    /// How far the programs of the Virtual sources are scrolled, by their keys.
    shelves: HashMap<String, ScrollHandle>,
    /// Those of the shown programs, by their keys.
    chips: HashMap<String, FocusHandle>,
    /// The key of the program under the pointer.
    pointed: Option<String>,
    /// The keys of the programs whose names did not fit when they were drawn.
    cut: Rc<RefCell<HashSet<String>>>,
}

impl Mixing {
    pub fn new(place: Option<Place>, cx: &mut App) -> Self {
        Self {
            place,
            joined: None,
            told: None,
            is_resuming: false,
            is_replacing: false,
            rejoining: None,
            is_new: false,
            unsent: Vec::new(),
            unsaved: None,
            login: None,
            login_trouble: None,
            is_unreadable: false,
            sources_switch: Switch::default(),
            monitor_switch: Switch::default(),
            monitor: Monitor::default(),
            wants_card: None,
            cards: None,
            sound: None,
            settles: None,
            pull: None,
            menu: None,
            menu_focus: cx.focus_handle(),
            editor: None,
            focuses: editor::Focuses::new(cx),
            names: HashMap::new(),
            shelves: HashMap::new(),
            chips: HashMap::new(),
            pointed: None,
            cut: Rc::default(),
        }
    }

    pub fn is_held(&self) -> bool {
        self.pull.is_some()
    }

    /// Whether keys go into a name.
    pub fn is_typing(&self) -> bool {
        self.editor.is_some()
    }

    fn close_all(&mut self) {
        self.menu = None;
        self.editor = None;
    }

    fn switch(&self, which: Switched) -> &Switch {
        match which {
            Switched::VirtualSources => &self.sources_switch,
            Switched::Monitor => &self.monitor_switch,
        }
    }

    fn switch_mut(&mut self, which: Switched) -> &mut Switch {
        match which {
            Switched::VirtualSources => &mut self.sources_switch,
            Switched::Monitor => &mut self.monitor_switch,
        }
    }

    fn phase(&self, which: Switched) -> Phase {
        let is_on = self.told.as_ref().is_some_and(|state| match which {
            Switched::VirtualSources => state.is_on,
            Switched::Monitor => state.monitor.is_on,
        });
        match self.switch(which).wants {
            Some(true) => Phase::Starting,
            Some(false) => Phase::Stopping,
            None if is_on => Phase::On,
            None => Phase::Off,
        }
    }

    /// The same, if it matters to this.
    fn login_trouble(&self, which: Switched) -> Option<String> {
        let is_off = |which| self.phase(which) == Phase::Off;
        let matters = !is_off(which) || is_off(which.other());
        self.login_trouble.clone().filter(|_| matters)
    }

    /// What the service said, while the Virtual sources are on.
    fn state(&self) -> Option<&State> {
        let is_on = self.phase(Switched::VirtualSources) == Phase::On;
        self.told.as_ref().filter(|_| is_on)
    }

    fn state_mut(&mut self) -> Option<&mut State> {
        let is_on = self.phase(Switched::VirtualSources) == Phase::On;
        self.told.as_mut().filter(|_| is_on)
    }

    /// Whether all of them together are cut off at the Streamer X now.
    fn is_too_loud(&self) -> bool {
        self.state()
            .is_some_and(|state| state.outlet == Outlet::StreamerX)
            && self.sound.as_ref().is_some_and(|sound| sound.is_too_loud)
    }

    /// The level of a Virtual source or of the Monitor, while that is on.
    fn level(&self, key: &str) -> Option<Level> {
        if key == MONITOR {
            let is_on = self.phase(Switched::Monitor) == Phase::On;
            return is_on.then_some(self.monitor.level);
        }
        let sources = &self.state()?.sources;
        let source = sources.iter().find(|source| source.key == key)?;
        Some(source.level)
    }

    fn level_mut(&mut self, key: &str) -> Option<&mut Level> {
        if key == MONITOR {
            let is_on = self.phase(Switched::Monitor) == Phase::On;
            return is_on.then_some(&mut self.monitor.level);
        }
        let mut sources = self.state_mut()?.sources.iter_mut();
        let source = sources.find(|source| source.key == key)?;
        Some(&mut source.level)
    }

    fn take(&mut self, state: State, cx: &mut App) {
        let is_first = std::mem::take(&mut self.is_resuming);
        self.rejoining = None;
        if std::mem::take(&mut self.is_unreadable) {
            // The service could read them.
            self.sources_switch.trouble = None;
            self.monitor_switch.trouble = None;
        }
        self.unsaved.clone_from(&state.unsaved);
        for (switch, is_on) in [
            (&mut self.sources_switch, state.is_on),
            (&mut self.monitor_switch, state.monitor.is_on),
        ] {
            // Another answer is of before it heard what is wanted.
            switch.wants.take_if(|wants| is_first || *wants == is_on);
            if is_on {
                switch.trouble = None;
            }
        }
        self.monitor = state.monitor.clone();
        self.wants_card
            .take_if(|card| self.monitor.card.as_ref() == Some(card));
        if self.wants_card.is_some() {
            self.monitor.card.clone_from(&self.wants_card);
        }
        self.told = Some(state);
        self.tidy(cx);
    }

    /// Lets go of what belongs to something that is gone, and gives the new ones
    /// what they need.
    fn tidy(&mut self, cx: &mut App) {
        if self.level(MONITOR).is_none() {
            self.pull.take_if(|pull| pull.key == MONITOR);
        }
        let is_on = self.phase(Switched::VirtualSources) == Phase::On;
        let Some(state) = self.told.as_ref().filter(|_| is_on) else {
            self.pull.take_if(|pull| pull.key != MONITOR);
            self.close_all();
            self.pointed = None;
            self.chips.clear();
            self.names.clear();
            self.shelves.clear();
            return;
        };
        let is_there = |key: &String| state.programs.iter().any(|program| program.key == *key);
        self.chips.retain(|key, _| is_there(key));
        self.pointed.take_if(|key| !is_there(key));
        self.menu.take_if(|menu| !is_there(&menu.program));
        for program in &state.programs {
            if !self.chips.contains_key(&program.key) {
                let focus = cx.focus_handle().tab_stop(true);
                self.chips.insert(program.key.clone(), focus);
            }
        }
        let sources = &state.sources;
        let is_there = |key: &String| sources.iter().any(|source| source.key == *key);
        self.names.retain(|key, _| is_there(key));
        self.shelves.retain(|key, _| is_there(key));
        self.pull
            .take_if(|pull| pull.key != MONITOR && !is_there(&pull.key));
        self.editor.take_if(|editor| match &editor.key {
            Some(key) => !is_there(key),
            None => sources.len() >= mix::MOST,
        });
        for source in sources {
            if !self.names.contains_key(&source.key) {
                let focus = cx.focus_handle().tab_stop(true);
                self.names.insert(source.key.clone(), focus);
            }
            if !self.shelves.contains_key(&source.key) {
                self.shelves.insert(source.key.clone(), ScrollHandle::new());
            }
        }
    }

    /// Goes on without a service.
    fn leave(&mut self, cx: &mut App) {
        self.joined = None;
        self.told = None;
        self.is_resuming = false;
        self.is_replacing = false;
        self.rejoining = None;
        self.unsent.clear();
        self.sources_switch.wants = None;
        self.monitor_switch.wants = None;
        self.sound = None;
        self.settles = None;
        self.tidy(cx);
    }

    /// The same, and what was on says why it no longer is.
    fn fail(&mut self, why: &str, cx: &mut App) {
        for which in Switched::ALL {
            if self.phase(which) != Phase::Off {
                self.switch_mut(which).trouble = Some(why.to_owned());
            }
        }
        self.leave(cx);
    }
}

/// Faders and what the service is told move in whole percent.
fn snap(position: f64) -> f64 {
    ((position * 100.0).round() / 100.0).clamp(0.0, 1.0)
}

/// The service, which starts if there is none.
fn begin(place: &Place) -> io::Result<Next> {
    match mix::look(place)? {
        Next::Never(_) => mix::start(place).map(Next::Joined),
        next => Ok(next),
    }
}

fn percent(position: f64) -> String {
    format!("{:.0} %", position * 100.0)
}

fn picture(icon: Icon) -> &'static str {
    match icon {
        Icon::Gamepad => "gamepad-2",
        Icon::Speech => "message-circle",
        Icon::Note => "music",
        Icon::Globe => "globe",
        Icon::Bell => "bell",
        Icon::Wave => "audio-lines",
        Icon::Computer => "laptop",
    }
}

impl Oxicaster {
    pub(super) fn show_lower(&mut self, lower: Lower, cx: &mut Context<Self>) {
        self.lower = if self.lower == lower {
            Lower::Effects
        } else {
            lower
        };
        self.close_editor(true, cx);
        self.mixing.close_all();
        self.mixing.pointed = None;
        cx.notify();
    }

    /// Joins the running service, or starts it again if it should run.
    pub(super) fn resume_mixing(&mut self, cx: &mut Context<Self>) {
        let Some(place) = &self.mixing.place else {
            return;
        };
        let read = Saved::read(place);
        let trouble = read.as_ref().err().cloned();
        let saved = read.unwrap_or_default();
        // Without settings, the service only brings the default output back.
        let was_on = trouble.is_some() || saved.is_on || saved.monitor.is_on;
        let next = if was_on {
            begin(place).map(Some)
        } else {
            mix::join(place).map(|joined| joined.map(Next::Joined))
        };
        let mixing = &mut self.mixing;
        mixing.is_unreadable = trouble.is_some();
        for which in Switched::ALL {
            mixing.switch_mut(which).trouble.clone_from(&trouble);
        }
        mixing.sources_switch.wants = saved.is_on.then_some(true);
        mixing.monitor_switch.wants = saved.monitor.is_on.then_some(true);
        mixing.monitor = saved.monitor;
        if trouble.is_none() {
            self.keep_login(was_on, cx);
        }
        let mixing = &mut self.mixing;
        match next {
            Ok(Some(next)) => {
                mixing.is_resuming = true;
                self.go_on_with(next, cx);
            }
            Ok(None) => {}
            Err(e) => mixing.fail(&e.to_string(), cx),
        }
    }

    /// Has the service start at each login, or no longer.
    fn keep_login(&mut self, starts: bool, cx: &mut Context<Self>) {
        let mixing = &mut self.mixing;
        let Some(place) = &mixing.place else { return };
        let (wants, _) = mixing.login.get_or_insert_with(|| {
            let (wants, troubles) = login::keep(place);
            let taking = cx.spawn(async move |this, cx| {
                while let Ok(trouble) = troubles.recv().await {
                    let known = this.update(cx, |this, cx| {
                        this.mixing.login_trouble = trouble;
                        cx.notify();
                    });
                    if known.is_err() {
                        return;
                    }
                }
            });
            (wants, taking)
        });
        // It listens as long as there is a way to it.
        let _ = wants.try_send(starts);
    }

    fn follow_mixing(
        &mut self,
        (service, news): (mix::Service, async_channel::Receiver<News>),
        cx: &mut Context<Self>,
    ) {
        let taking = cx.spawn(async move |this, cx| {
            loop {
                let news = news.recv().await.ok();
                let is_last = !matches!(
                    news,
                    Some(
                        News::State(_)
                            | News::Sound(_)
                            | News::Hello { .. }
                            | News::Refused(_)
                            | News::Foreign
                    )
                );
                let known = this.update(cx, |this, cx| {
                    this.take_mixing(news, cx);
                    cx.notify();
                });
                if known.is_err() || is_last {
                    return;
                }
            }
        });
        self.mixing.joined = Some((service, taking));
        self.mixing.is_new = true;
    }

    /// `None` when the service is gone without a word.
    fn take_mixing(&mut self, news: Option<News>, cx: &mut Context<Self>) {
        let mixing = &mut self.mixing;
        match news {
            Some(News::State(state)) => {
                let is_new = std::mem::take(&mut mixing.is_new);
                let is_on = |state: &State| state.is_on || state.monitor.is_on;
                let starts = is_on(&state);
                let was_on = mixing.told.as_ref().is_some_and(is_on);
                let is_first = mixing.is_resuming;
                let wanted = Switched::ALL.map(|which| mixing.switch(which).wants);
                mixing.take(state, cx);
                let wants = Switched::ALL.map(|which| self.mixing.switch(which).wants);
                // Other windows look after what is turned on there. Two that turn something
                // off at the same time only see here that nothing is left.
                if starts && !is_first && wanted != wants || was_on && !starts {
                    self.keep_login(starts, cx);
                }
                if is_new {
                    self.say_again(cx);
                }
            }
            // It may have been on its way when the display was closed.
            Some(News::Sound(sound)) => {
                if let Some(known) = &mut mixing.sound {
                    *known = sound;
                    // Nothing is said while the levels stay the same.
                    mixing.settles = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(motion::HOLD).await;
                        // The app may be closing.
                        let _ = this.update(cx, |_, cx| cx.notify());
                    }));
                }
            }
            Some(News::Hello { .. }) => {}
            Some(News::Stopped) => {
                let wanted = Switched::ALL.map(|which| (which, mixing.switch(which).wants));
                mixing.leave(cx);
                // What it had not heard of before it ended.
                if self.mixing.wants_card.is_some() {
                    self.send_card(cx);
                }
                for (which, wants) in wanted {
                    if wants == Some(true) {
                        self.turn(which, true, cx);
                    }
                }
            }
            Some(News::Refused(why)) => {
                mixing.sources_switch.wants = None;
                mixing.sources_switch.trouble = Some(why);
            }
            // Only a window that was just opened is surely the newest one.
            Some(News::Foreign) if mixing.is_resuming => {
                mixing.is_replacing = true;
                self.order(Order::End, cx);
            }
            Some(News::Foreign | News::Replaced) => mixing.fail(REPLACED, cx),
            Some(News::Failed(why)) => mixing.fail(&why, cx),
            None if mixing.is_replacing => {
                mixing.is_replacing = false;
                // Until now it may have been the search that led here.
                mixing.rejoining = None;
                let Some(place) = &mixing.place else { return };
                match mix::start(place) {
                    Ok(joined) => self.follow_mixing(joined, cx),
                    Err(e) => mixing.fail(&e.to_string(), cx),
                }
            }
            None => self.rejoin(cx),
        }
        if let Some(Asked::Remove(key)) = &self.asking
            && self.mixing.remove_question(key).is_none()
        {
            self.asking = None;
        }
    }

    /// Looks for the service that starts again, or finds out why none does.
    fn rejoin(&mut self, cx: &mut Context<Self>) {
        self.mixing.joined = None;
        if let Some(sound) = &mut self.mixing.sound {
            // Nobody measures it now.
            *sound = Sound::default();
        }
        let Some(place) = self.mixing.place.clone() else {
            return;
        };
        self.mixing.rejoining = Some(cx.spawn(async move |this, cx| {
            let end = Instant::now() + LOOK_AT_MOST;
            let next = loop {
                match mix::look(&place) {
                    Ok(Next::Soon) if Instant::now() < end => {
                        cx.background_executor().timer(LOOK).await;
                    }
                    next => break next,
                }
            };
            // The app may be closing.
            let _ = this.update(cx, |this, cx| {
                match next {
                    Ok(Next::Joined(joined)) => this.follow_mixing(joined, cx),
                    Ok(Next::Soon) => this.mixing.fail(mix::STILL_RUNNING, cx),
                    Ok(Next::Never(why)) => {
                        this.save_off(cx);
                        this.mixing.fail(&why, cx);
                    }
                    Err(e) => this.mixing.fail(&e.to_string(), cx),
                }
                cx.notify();
            });
        }));
    }

    /// Goes on with the service, or waits for it.
    fn go_on_with(&mut self, next: Next, cx: &mut Context<Self>) {
        match next {
            Next::Joined(joined) => self.follow_mixing(joined, cx),
            Next::Soon => self.rejoin(cx),
            Next::Never(why) => self.mixing.fail(&why, cx),
        }
    }

    /// Saves what was turned off when no service comes any more that could do it.
    fn save_off(&mut self, cx: &mut Context<Self>) {
        let mixing = &mut self.mixing;
        let Some(place) = &mixing.place else { return };
        for which in Switched::ALL {
            if mixing.phase(which) != Phase::Stopping {
                continue;
            }
            match Saved::turn_off(place, which) {
                Ok(_) => {
                    if let Some(state) = &mut mixing.told {
                        match which {
                            Switched::VirtualSources => state.is_on = false,
                            Switched::Monitor => state.monitor.is_on = false,
                        }
                    }
                }
                Err(why) => mixing.unsaved = Some(why),
            }
            mixing
                .sources_switch
                .wants
                .take_if(|_| which == Switched::VirtualSources);
            mixing
                .monitor_switch
                .wants
                .take_if(|_| which == Switched::Monitor);
        }
        mixing.tidy(cx);
    }

    /// Tells a new service what no one before it has heard.
    fn say_again(&mut self, cx: &mut Context<Self>) {
        let mixing = &mut self.mixing;
        let unsent = std::mem::take(&mut mixing.unsent);
        let turns = [
            mixing.sources_switch.wants.map(Order::Turn),
            mixing.monitor_switch.wants.map(Order::TurnMonitor),
        ];
        let card = mixing.wants_card.clone().map(Order::Choose);
        let watch = mixing.sound.is_some().then_some(Order::Watch(true));
        let turns = turns.into_iter().flatten();
        for order in unsent.into_iter().chain(turns).chain(card).chain(watch) {
            self.order(order, cx);
        }
    }

    /// Turns on again what is off although it should not be.
    fn try_again(&mut self, cx: &mut Context<Self>) {
        if self.mixing.is_unreadable {
            // What was on is known only once they can be read.
            self.resume_mixing(cx);
            cx.notify();
            return;
        }
        let off = Switched::ALL.map(|which| self.mixing.switch(which).trouble.is_some());
        for (which, is_off) in Switched::ALL.into_iter().zip(off) {
            if is_off {
                self.turn(which, true, cx);
            }
        }
    }

    /// Has the levels measured and the sound cards looked for as long as they are shown.
    pub(super) fn watch_mixing(&mut self, cx: &mut Context<Self>) {
        let is_mixer = self.page == Page::Mixer && self.mirror.tree().is_some();
        self.watch_cards(is_mixer && self.lower == Lower::Monitor, cx);
        let is_on = Switched::ALL.map(|which| self.mixing.phase(which) == Phase::On);
        let is_shown = is_mixer && is_on.contains(&true);
        if self.mixing.sound.is_some() != is_shown {
            self.mixing.sound = is_shown.then(Sound::default);
            self.order(Order::Watch(is_shown), cx);
        }
    }

    fn flip_mixing(&mut self, which: Switched, window: &mut Window, cx: &mut Context<Self>) {
        match self.mixing.phase(which) {
            Phase::Off if which == Switched::Monitor && !self.mixing.monitor.is_warned => {
                self.ask(Asked::TurnMonitorOn, window, cx);
            }
            Phase::Off => self.turn_on(which, cx),
            Phase::On => {
                self.close_editor(true, cx);
                self.turn(which, false, cx);
            }
            Phase::Starting | Phase::Stopping => {}
        }
    }

    pub(super) fn turn_monitor_on(&mut self, cx: &mut Context<Self>) {
        self.turn_on(Switched::Monitor, cx);
    }

    /// Turns on only this. The other one is saved as on if the service gave up.
    fn turn_on(&mut self, which: Switched, cx: &mut Context<Self>) {
        let mixing = &mut self.mixing;
        let other = which.other();
        if let (None, None, Some(place)) = (&mixing.joined, &mixing.rejoining, &mixing.place)
            && mixing.phase(other) == Phase::Off
        {
            let stays = match Saved::turn_off(place, other) {
                Ok(stays) => stays,
                Err(why) => {
                    mixing.switch_mut(which).trouble = Some(why);
                    cx.notify();
                    return;
                }
            };
            mixing.switch_mut(other).trouble = None;
            if !stays {
                self.keep_login(false, cx);
            }
        }
        self.turn(which, true, cx);
    }

    /// Turns something on or off, with the service that it needs.
    fn turn(&mut self, which: Switched, on: bool, cx: &mut Context<Self>) {
        let switch = self.mixing.switch_mut(which);
        switch.wants = Some(on);
        switch.trouble = None;
        let is_on = |which| matches!(self.mixing.phase(which), Phase::Starting | Phase::On);
        if !Switched::ALL.into_iter().any(is_on) {
            // The window may close before the service answers. That something is on counts
            // only then, because it may fail.
            self.keep_login(false, cx);
        }
        self.need_service(cx);
        self.order(
            match which {
                Switched::VirtualSources => Order::Turn(on),
                Switched::Monitor => Order::TurnMonitor(on),
            },
            cx,
        );
        self.mixing.tidy(cx);
        cx.notify();
    }

    /// Starts the service if there is none.
    fn need_service(&mut self, cx: &mut Context<Self>) {
        // The next one is told what is wanted.
        let (None, None, Some(place)) = (
            &self.mixing.joined,
            &self.mixing.rejoining,
            &self.mixing.place,
        ) else {
            return;
        };
        match begin(place) {
            Ok(next) => {
                self.go_on_with(next, cx);
                // The last one may have failed before it heard of it.
                if let Some(card) = self.mixing.wants_card.clone() {
                    self.order(Order::Choose(card), cx);
                }
            }
            Err(e) => self.mixing.fail(&e.to_string(), cx),
        }
    }

    pub(super) fn order(&mut self, order: Order, cx: &mut Context<Self>) {
        let mixing = &mut self.mixing;
        let sent = match &mixing.joined {
            Some((service, _)) => service.order(&order),
            None if mixing.rejoining.is_some() => Err(ErrorKind::BrokenPipe.into()),
            None => return,
        };
        match sent {
            Ok(()) => {}
            // Its end is heard of in a moment, and the next one is told instead.
            Err(e) if matches!(e.kind(), ErrorKind::BrokenPipe | ErrorKind::ConnectionReset) => {
                if let (Order::Slide(key, _), Some(Order::Slide(last, _))) =
                    (&order, mixing.unsent.last())
                    && key == last
                {
                    mixing.unsent.pop();
                }
                mixing.unsent.push(order);
            }
            Err(e) => mixing.fail(&format!("the service does not answer: {e}"), cx),
        }
    }

    fn slide(&mut self, key: String, position: f64, cx: &mut Context<Self>) {
        if let Some(level) = self.mixing.level_mut(&key) {
            // The service says the same in a moment.
            level.position = position;
            self.order(Order::Slide(key, position), cx);
            cx.notify();
        }
    }

    fn flip_mute(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(level) = self.mixing.level(key) {
            self.order(Order::Mute(key.into(), !level.is_muted), cx);
            cx.notify();
        }
    }

    fn nudge_level(&mut self, key: &str, up: bool, cx: &mut Context<Self>) {
        if self.mixing.pull.is_none()
            && let Some(level) = self.mixing.level(key)
        {
            let by = if up { 0.01 } else { -0.01 };
            self.slide(key.into(), snap(snap(level.position) + by), cx);
        }
    }

    /// Moves the held fader. Its way starts where the cap is, so a click changes
    /// nothing.
    pub(super) fn pull_to(&mut self, to: Pixels, cx: &mut Context<Self>) {
        let Some(pull) = &mut self.mixing.pull else {
            return;
        };
        let position = snap(pull.start + f64::from((pull.from - to) / pull.travel));
        if pull.position.unwrap_or_else(|| snap(pull.start)) != position {
            pull.position = Some(position);
            let key = pull.key.clone();
            self.slide(key, position, cx);
        }
    }

    pub(super) fn end_pull(&mut self, cx: &mut Context<Self>) {
        if self.mixing.pull.take().is_some() {
            cx.notify();
        }
    }

    /// Ends it and brings back the level from before.
    pub(super) fn cancel_pull(&mut self, cx: &mut Context<Self>) {
        if let Some(pull) = self.mixing.pull.take() {
            if pull.position.is_some() {
                self.slide(pull.key, pull.start, cx);
            }
            cx.notify();
        }
    }

    /// Shows the Virtual sources. It stands beside the link of USB 1.
    pub(super) fn virtual_sources_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let color = theme::source(Source::Usb1);
        let is_chosen = self.lower == Lower::VirtualSources;
        let is_on = matches!(
            self.mixing.phase(Switched::VirtualSources),
            Phase::Starting | Phase::On
        );
        let ink = if is_chosen {
            theme::on_light()
        } else if is_on {
            color
        } else {
            theme::text_muted()
        };
        tab("choose-usb-1", "USB 1: Virtual sources", is_chosen)
            .w(px(40.0))
            .h(px(26.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .map(|button| {
                if is_chosen {
                    button
                        .bg(color)
                        .border_color(color)
                        .hover(|s| s.opacity(0.9))
                        .active(|s| s.opacity(0.8))
                        // White alone is hard to see around the color.
                        .focus_visible(|s| s.border_2().border_color(theme::text()))
                } else {
                    button
                        .border_color(if is_on {
                            theme::faint(color, 0.6)
                        } else {
                            theme::edge().into()
                        })
                        .hover(|s| s.bg(theme::raised_hover()))
                        .active(|s| s.bg(theme::raised_pressed()))
                }
            })
            .tooltip(|_, cx| cx.new(|_| Tip("Virtual sources".into())).into())
            .on_click(cx.listener(|this, _, _, cx| this.show_lower(Lower::VirtualSources, cx)))
            .child(if self.mixing.is_too_loud() && !is_chosen {
                div()
                    .id("usb1-too-loud")
                    .accessibility_id("usb1-too-loud")
                    .role(Role::Label)
                    .aria_label("USB 1 is too loud")
                    .child(icon("triangle-alert", theme::warning()))
                    .into_any_element()
            } else {
                icon("sliders-vertical", ink).into_any_element()
            })
    }

    pub(super) fn virtual_sources(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let sizes = Sizes::new(window);
        let height = sizes.lower();
        let mixing = &self.mixing;
        panel()
            .flex_none()
            .gap(sizes.gap)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(32.0))
                    .child(
                        said("virtual-title", "Virtual sources").font_weight(FontWeight::SEMIBOLD),
                    )
                    .when(mixing.place.is_some(), |row| {
                        row.child(self.mixing_switch(Switched::VirtualSources, cx))
                    })
                    .child(div().flex_1().min_w_0().child(self.mixing_hint(window)))
                    .children(self.again_button(Switched::VirtualSources, cx))
                    .children(self.elsewhere(cx))
                    .children(
                        mixing
                            .state()
                            .map(|state| self.add_source(state.sources.len(), cx)),
                    ),
            )
            .child(match mixing.state() {
                Some(state) => {
                    let shelf = Shelf::new(&sizes, state.sources.len(), window);
                    let sources = state.sources.iter();
                    div().flex().gap_2().h(height).children(
                        sources
                            .map(|source| self.virtual_source(source, &sizes, &shelf, window, cx)),
                    )
                }
                None => explanation(height),
            })
    }

    fn mixing_switch(&self, which: Switched, cx: &mut Context<Self>) -> Stateful<Div> {
        let (words, is_on) = match self.mixing.phase(which) {
            Phase::Off => ("Off", false),
            Phase::Starting => ("Starting", true),
            Phase::On => ("On", true),
            Phase::Stopping => ("Stopping", false),
        };
        let (id, label, color) = match which {
            Switched::VirtualSources => (
                "virtual-sources",
                "Virtual sources",
                theme::source(Source::Usb1),
            ),
            Switched::Monitor => ("monitor", "Monitor", theme::text()),
        };
        pressable(id, Role::Switch)
            .aria_label(label)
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
            .on_click(cx.listener(move |this, _, window, cx| this.flip_mixing(which, window, cx)))
            .child(knob(is_on, color))
            .child(said(format!("{id}-text"), words))
    }

    /// The most important thing to know now.
    fn mixing_hint(&self, window: &Window) -> AnyElement {
        let mixing = &self.mixing;
        let state = mixing.state();
        warning(if mixing.place.is_none() {
            return quiet(UNAVAILABLE);
        } else if let Some(why) = &mixing.sources_switch.trouble {
            return trouble(why);
        } else if mixing.rejoining.is_some() && state.is_some() {
            format!("{RESTARTING} Until then, programs play through another sound card.")
        } else if let Some(words) = state.and_then(|state| without_streamer(&state.outlet)) {
            words
        } else {
            match state {
                Some(_) if self.mixing.is_too_loud() => {
                    "Too loud together: it distorts. Turn one down.".into()
                }
                Some(state) if state.is_replaced => {
                    let mut sources = state.sources.iter();
                    let system = sources.find(|source| source.key == mix::SYSTEM);
                    format!(
                        "{} does not get the other programs: another default output is chosen.",
                        system.map_or("System", |system| &system.name)
                    )
                }
                Some(state) => {
                    if let Some(name) = self.cut_name(state, window) {
                        return quiet(name);
                    }
                    let muted: Vec<_> = state
                        .sources
                        .iter()
                        .filter(|source| source.level.is_muted)
                        .map(|source| source.name.as_str())
                        .collect();
                    if muted.is_empty()
                        && let Some(words) = self.mixing.login_trouble(Switched::VirtualSources)
                    {
                        return two_lines(words);
                    }
                    return match muted[..] {
                        [] if state.programs.is_empty() => {
                            quiet("Programs appear here when they play sound.")
                        }
                        [] => quiet("Drag a program to its place, or click it and choose one."),
                        [name] => quiet(format!(
                            "{name} is muted here. A recording of it still has its sound."
                        )),
                        _ => quiet(format!(
                            "Muted here: {}. Recordings of them still have their sound.",
                            muted.join(", ")
                        )),
                    };
                }
                None => {
                    let trouble = self.mixing.login_trouble(Switched::VirtualSources);
                    return trouble.map_or_else(|| any(div()), two_lines);
                }
            }
        })
    }

    fn again_button(&self, which: Switched, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let trouble = self.mixing.switch(which).trouble.as_ref()?;
        if trouble == REPLACED {
            // Only a new window helps.
            return None;
        }
        let id = match which {
            Switched::VirtualSources => "virtual-sources-again",
            Switched::Monitor => "monitor-again",
        };
        let button = button(id, "Try again");
        Some(button.on_click(cx.listener(|this, _, _, cx| this.try_again(cx))))
    }

    /// Whether the panel of this is in sight.
    fn is_shown(&self, which: Switched) -> bool {
        let lower = match which {
            Switched::VirtualSources => Lower::VirtualSources,
            Switched::Monitor => Lower::Monitor,
        };
        self.page == Page::Mixer && self.lower == lower && self.mirror.tree().is_some()
    }

    /// That changes may be lost, on every page.
    pub(super) fn mixing_unsaved(&self) -> Option<String> {
        let why = self.mixing.unsaved.as_ref()?;
        Some(format!(
            "Virtual sources and Monitor: {why}. The last changes may be lost."
        ))
    }

    /// Why something is off, for every place where it is not shown.
    pub(super) fn mixing_trouble(&self) -> Option<String> {
        let why = |which| self.mixing.switch(which).trouble.as_ref();
        let whys = Switched::ALL.map(why);
        let shown = Switched::ALL.into_iter().find(|it| self.is_shown(*it));
        let shown = shown.and_then(why);
        let (who, why) = match whys {
            [Some(why), other] if Some(why) == other => ("Virtual sources and Monitor are", why),
            [Some(why), _] if shown != Some(why) => ("Virtual sources are", why),
            [_, Some(why)] => ("The Monitor is", why),
            _ => return None,
        };
        (shown != Some(why)).then(|| format!("{who} off: {why}."))
    }

    /// Where the sound goes without the Streamer X, for every place where the Virtual
    /// sources are not shown.
    pub(super) fn sound_meanwhile(&self) -> Option<String> {
        let is_shown = self.is_shown(Switched::VirtualSources);
        let state = self.mixing.state().filter(|_| !is_shown)?;
        let words = without_streamer(&state.outlet)?;
        Some(format!("Virtual sources: {words}"))
    }

    fn virtual_source(
        &self,
        source: &VirtualSource,
        sizes: &Sizes,
        shelf: &Shelf,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let VirtualSource {
            key, name, level, ..
        } = source;
        let color = theme::source(Source::Usb1);
        let ink = if level.is_muted {
            theme::unlit()
        } else {
            color
        };
        let strip = Strip {
            key,
            name,
            level: *level,
            color,
            is_usable: true,
            // Without the edge and the space around it, the line above, and the gaps.
            height: sizes.lower() - px(56.0) - shelf.height(),
            is_big: !sizes.is_low,
        };
        let sound = self.mixing.sound.as_ref();
        let sound = sound.and_then(|sound| sound.levels.get(key).copied());
        div()
            .id(SharedString::from(key.clone()))
            .accessibility_id(key.clone())
            .role(Role::Group)
            .aria_label(name.clone())
            .flex_1()
            .flex_basis(relative(0.0))
            .min_w_0()
            .h(sizes.lower())
            .p_2()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .rounded_lg()
            .border_1()
            .border_color(gpui::transparent_black())
            .bg(theme::raised())
            .map(|panel| self.takes_programs(panel, key.clone(), cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(26.0))
                    .child(self.source_name(source, ink, cx))
                    .child(mute(&strip, cx)),
            )
            .child(self.fader_and_level(&strip, sound, window, cx))
            .child(self.programs_in(key, shelf, cx))
    }

    /// A fader with its level bar, in the middle of what is around them.
    fn fader_and_level(
        &self,
        strip: &Strip,
        sound: Option<f32>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_none()
            .justify_center()
            .gap_1()
            .child(self.level_fader(strip, window, cx))
            .child(
                self.level_now(strip, sound, window)
                    // As much as the fader has on the other side of its cap.
                    .mr(px(if strip.is_big { 18.0 } else { 9.0 })),
            )
    }

    /// How loud it is now, beside its fader.
    fn level_now(&self, strip: &Strip, level: Option<f32>, window: &Window) -> Stateful<Div> {
        let &Strip { key, name, .. } = strip;
        let words = match level {
            Some(level) if level > SILENCE => format!("{name}: {level:.0} dB"),
            Some(_) => format!("{name}: silent"),
            None => format!("{name}: no level"),
        };
        let id = format!("{key}-sound-text");
        div()
            .id(SharedString::from(id.clone()))
            .accessibility_id(id)
            .role(Role::Label)
            .aria_label(words)
            .flex_none()
            // Beside the track.
            .mt(px(25.0))
            .h(strip.height - px(26.0))
            .w(px(if strip.is_big { 18.0 } else { 12.0 }))
            .child(graph::level_bar(
                level.map(|level| (level, self.tops.mark(key, level, window))),
                strip.color,
            ))
    }

    fn level_fader(&self, strip: &Strip, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let &Strip {
            key,
            name,
            level,
            color,
            is_usable,
            height,
            is_big,
        } = strip;
        let look = Look {
            color: if level.is_muted {
                theme::unlit()
            } else {
                color
            },
            // Without its edge, the value above it, and the gap.
            track: height - px(26.0),
            width: px(if is_big { 84.0 } else { 48.0 }),
            is_big,
            mark: None,
        };
        let cap = px(if is_big { 22.0 } else { 14.0 });
        let travel = look.track - cap;
        let pull = self.mixing.pull.as_ref().filter(|pull| pull.key == key);
        let held = pull.and_then(|pull| pull.position);
        let position = held.unwrap_or(level.position);
        let drawn = self
            .motors
            .drive(format!("{key}-level"), position, held.is_some(), window);
        let role = if is_usable { Role::Slider } else { Role::Meter };
        let body = focusable(format!("{key}-level"), role)
            .aria_label(format!("Level of {name}"))
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(100.0)
            .aria_numeric_value((position * 100.0).round())
            .w(look.width)
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .rounded_md()
            .border_1()
            .border_color(gpui::transparent_black())
            .child(
                said(format!("{key}-level-text"), percent(position))
                    .h(px(20.0))
                    .text_size(if is_big { LARGE } else { BODY })
                    .font_weight(if is_big {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .when(!is_usable, |s| s.text_color(theme::text_muted())),
            )
            .child(track(Some(drawn as f32), 0.0, cap, is_usable, &look));
        if !is_usable {
            return body.tab_stop(false);
        }
        let nudge = |up| {
            let this = cx.weak_entity();
            let key = key.to_owned();
            move |_: Option<&accesskit::ActionData>, _: &mut Window, cx: &mut gpui::App| {
                // The app may be closing.
                let _ = this.update(cx, |this, cx| this.nudge_level(&key, up, cx));
            }
        };
        let (pressed, pulled) = (key.to_owned(), key.to_owned());
        body.aria_numeric_value_step(1.0)
            .aria_orientation(accesskit::Orientation::Vertical)
            .on_a11y_action(accesskit::Action::Increment, nudge(true))
            .on_a11y_action(accesskit::Action::Decrement, nudge(false))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let up = match event.keystroke.key.as_str() {
                    "right" | "up" => true,
                    "left" | "down" => false,
                    _ => return,
                };
                if !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    this.nudge_level(&pressed, up, cx);
                }
            }))
            .cursor_ns_resize()
            .hover(|s| s.bg(theme::raised_hover()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, _| {
                    if let Some(level) = this.mixing.level(&pulled) {
                        this.mixing.pull = Some(Pull {
                            key: pulled.clone(),
                            from: event.position.y,
                            travel,
                            start: level.position,
                            position: None,
                        });
                    }
                }),
            )
    }
}

/// What a fader, its mute and its level bar belong to.
struct Strip<'a> {
    key: &'a str,
    name: &'a str,
    level: Level,
    color: Rgba,
    is_usable: bool,
    /// Of the fader with its value above.
    height: Pixels,
    is_big: bool,
}

/// What happens to the sound while the Streamer X is gone.
fn without_streamer(outlet: &Outlet) -> Option<String> {
    match outlet {
        Outlet::StreamerX => None,
        Outlet::Nowhere => {
            Some("Silent until the Streamer X or another sound card is there.".into())
        }
        Outlet::Card(name) => Some(format!("Plays on {name} until the Streamer X is back.")),
    }
}

const RESTARTING: &str = "The service starts again.";

const UNAVAILABLE: &str = "Unavailable: a simulated device has no PipeWire. --pipewire names one.";

fn quiet(words: impl Into<SharedString>) -> AnyElement {
    any(said("hint", words)
        .text_size(px(13.0))
        .text_color(theme::text_muted())
        .truncate())
}

fn warning(words: impl Into<SharedString>) -> AnyElement {
    any(said("hint", words).text_color(theme::warning()).truncate())
}

/// Why something is off. It may name a file, which needs a second line.
fn trouble(why: &str) -> AnyElement {
    two_lines(format!("Off: {why}."))
}

fn two_lines(words: impl Into<SharedString>) -> AnyElement {
    any(said("hint", words)
        .text_color(theme::warning())
        .text_size(px(13.0))
        .line_height(px(16.0))
        .whitespace_normal()
        .line_clamp(2))
}

fn mute(strip: &Strip, cx: &mut Context<Oxicaster>) -> Stateful<Div> {
    let &Strip { key, name, .. } = strip;
    let is_muted = strip.level.is_muted;
    let id = format!("{key}-mute");
    let shape = if strip.is_usable {
        let pressed = key.to_owned();
        pressable(id, Role::Switch)
            .aria_label(format!("Mute {name}"))
            .aria_toggled(toggled(is_muted))
            .hover(|s| s.bg(theme::raised_pressed()))
            .on_click(cx.listener(move |this, _, _, cx| this.flip_mute(&pressed, cx)))
    } else {
        div().id(SharedString::from(id))
    };
    shape
        .size(px(26.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .border_1()
        .border_color(gpui::transparent_black())
        .child(
            div()
                .id("face")
                .accessibility_id(format!("{key}-mute-text"))
                .role(Role::Label)
                .aria_label(if is_muted { "Muted" } else { "Not muted" })
                .child(if is_muted {
                    icon("volume-x", theme::alarm())
                } else {
                    icon("volume-2", theme::text_muted())
                }),
        )
}

/// In place of the Virtual sources while they are off.
fn explanation(height: Pixels) -> Div {
    let muted = |id: &'static str, words: &'static str| {
        said(id, words)
            .whitespace_normal()
            .text_color(theme::text_muted())
    };
    div()
        .flex()
        .gap_4()
        .h(height)
        .child(
            div()
                .w(relative(0.42))
                .flex_none()
                .flex()
                .flex_col()
                .justify_center()
                .gap_2()
                .child(
                    said("why", "A fader each for games, chat and music")
                        .text_size(LARGE)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(muted(
                    "what",
                    "Programs then play into one of these places, and all of them reach the \
                     Streamer X as USB 1. That goes on when this window is closed.",
                ))
                .child(muted(
                    "consequence",
                    "Turning this on makes System the default output of this computer. \
                     Turning it off brings back the one from before.",
                )),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .gap_2()
                .children(mix::first_sources().into_iter().map(|source| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .rounded_lg()
                        .border_1()
                        .border_dashed()
                        .border_color(theme::edge())
                        .text_color(theme::text_muted())
                        .child(icon(picture(source.icon), theme::text_muted()))
                        .child(said(format!("later-{}", source.key), source.name))
                })),
        )
}
