//! The Virtual sources, below the mixer in place of the effects. The service
//! looks after them (`mix`); this shows what it says and tells it what to do.

mod editor;
mod programs;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Div, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, Pixels, Role, Stateful, Task, Window, accesskit, div, prelude::*, px, relative,
};

use super::controls::Asked;
use super::mixer::{Look, Sizes, track};
use super::parts::{BODY, LARGE, any, icon, knob, lit, panel, pressable, said, tab, toggled};
use super::{Oxicaster, Page, graph, theme};
use crate::mix::{self, Icon, Level, News, Order, Place, Sound, State, VirtualSource};
use crate::settings::Source;
use crate::sound::SILENCE;

/// What the panel below the mixer shows.
#[derive(Clone, Copy, PartialEq)]
pub enum Lower {
    Effects,
    VirtualSources,
}

#[derive(PartialEq)]
enum Phase {
    Off,
    /// The service has not said yet how it is.
    Starting,
    On(State),
    Stopping,
}

/// The fader in the hand.
struct Pull {
    /// The key of its Virtual source.
    key: String,
    from: Pixels,
    travel: Pixels,
    start: f64,
    /// Where the hand has moved it. `None` until then.
    position: Option<f64>,
}

/// What the app knows about the service.
pub struct Mixing {
    /// `None` where there is no PipeWire to mix in.
    place: Option<Place>,
    phase: Phase,
    /// The way to the service, while there is one.
    joined: Option<(mix::Service, Task<()>)>,
    /// Why the Virtual sources are off although they should not be.
    trouble: Option<String>,
    /// What they sound like now. `None` while that is not shown.
    sound: Option<Sound>,
    pull: Option<Pull>,
    /// The places a program can go to, while they are open.
    menu: Option<programs::Menu>,
    menu_focus: FocusHandle,
    /// The Virtual source that is changed or added, while that is open.
    editor: Option<editor::Editor>,
    pub focuses: editor::Focuses,
    /// Those of the names of the Virtual sources, by their keys.
    names: HashMap<String, FocusHandle>,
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
            phase: Phase::Off,
            joined: None,
            trouble: None,
            sound: None,
            pull: None,
            menu: None,
            menu_focus: cx.focus_handle(),
            editor: None,
            focuses: editor::Focuses::new(cx),
            names: HashMap::new(),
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

    fn state(&self) -> Option<&State> {
        match &self.phase {
            Phase::On(state) => Some(state),
            _ => None,
        }
    }

    /// Whether all of them together are cut off at the Streamer X now.
    fn is_too_loud(&self) -> bool {
        self.state().is_some_and(|state| state.arrives)
            && self.sound.as_ref().is_some_and(|sound| sound.is_too_loud)
    }

    fn level(&self, key: &str) -> Option<Level> {
        let sources = &self.state()?.sources;
        let source = sources.iter().find(|source| source.key == key)?;
        Some(source.level)
    }

    fn turn_on(&mut self, state: State, cx: &mut App) {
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
        self.pull.take_if(|pull| !is_there(&pull.key));
        self.editor.take_if(|editor| match &editor.key {
            Some(key) => !is_there(key),
            None => sources.len() >= mix::MOST,
        });
        for source in sources {
            if !self.names.contains_key(&source.key) {
                let focus = cx.focus_handle().tab_stop(true);
                self.names.insert(source.key.clone(), focus);
            }
        }
        self.phase = Phase::On(state);
    }

    fn turn_off(&mut self) {
        self.phase = Phase::Off;
        self.joined = None;
        self.sound = None;
        self.pull = None;
        self.close_all();
        self.pointed = None;
        self.chips.clear();
        self.names.clear();
    }

    fn fail(&mut self, why: String) {
        self.turn_off();
        self.trouble = Some(why);
    }
}

/// Faders and what the service is told move in whole percent.
fn snap(position: f64) -> f64 {
    ((position * 100.0).round() / 100.0).clamp(0.0, 1.0)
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

/// Above this height, the fader is drawn larger.
const ROOMY: Pixels = px(340.0);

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
        let joined = match mix::join(place) {
            Ok(None) if mix::was_on(place) => mix::start(place).map(Some),
            joined => joined,
        };
        match joined {
            Ok(Some(joined)) => self.follow_mixing(joined, cx),
            Ok(None) => {}
            Err(e) => self.mixing.fail(e.to_string()),
        }
    }

    fn follow_mixing(
        &mut self,
        (service, news): (mix::Service, async_channel::Receiver<News>),
        cx: &mut Context<Self>,
    ) {
        self.mixing.phase = Phase::Starting;
        self.mixing.trouble = None;
        let taking = cx.spawn(async move |this, cx| {
            loop {
                let news = news.recv().await.ok();
                let is_last = !matches!(
                    news,
                    Some(News::State(_) | News::Sound(_) | News::Hello { .. })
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
    }

    /// `None` when the service is gone without a word.
    fn take_mixing(&mut self, news: Option<News>, cx: &mut Context<Self>) {
        let mixing = &mut self.mixing;
        match news {
            // Of before it heard that it shall stop.
            Some(News::State(_)) if mixing.phase == Phase::Stopping => {}
            Some(News::State(state)) => mixing.turn_on(state, cx),
            // It may have been on its way when the display was closed.
            Some(News::Sound(sound)) => {
                if let Some(known) = &mut mixing.sound {
                    *known = sound;
                }
            }
            Some(News::Hello { .. }) => {}
            Some(News::Stopped) => {
                mixing.turn_off();
                mixing.trouble = None;
            }
            Some(News::Failed(why)) => mixing.fail(why),
            None => mixing.fail("their service ended".into()),
        }
        if let Some(Asked::Remove(key)) = &self.asking
            && self.mixing.remove_question(key).is_none()
        {
            self.asking = None;
        }
    }

    /// Has the levels measured as long as they are shown.
    pub(super) fn watch_mixing(&mut self) {
        let is_on = self.mixing.state().is_some();
        let is_shown = is_on && self.page == Page::Mixer && self.mirror.tree().is_some();
        if self.mixing.sound.is_some() != is_shown {
            self.mixing.sound = is_shown.then(Sound::default);
            // A service that ends needs no order.
            if is_on {
                self.order(Order::Watch(is_shown));
            }
        }
    }

    fn flip_mixing(&mut self, cx: &mut Context<Self>) {
        match self.mixing.phase {
            Phase::Off => {
                let Some(place) = &self.mixing.place else {
                    return;
                };
                match mix::start(place) {
                    Ok(joined) => self.follow_mixing(joined, cx),
                    Err(e) => self.mixing.fail(e.to_string()),
                }
            }
            Phase::On(_) => {
                self.close_editor(true, cx);
                self.mixing.pull = None;
                self.mixing.close_all();
                self.order(Order::Stop);
                if self.mixing.joined.is_some() {
                    self.mixing.phase = Phase::Stopping;
                }
            }
            Phase::Starting | Phase::Stopping => {}
        }
        cx.notify();
    }

    pub(super) fn order(&mut self, order: Order) {
        if let Some((service, _)) = &self.mixing.joined
            && let Err(e) = service.order(order)
        {
            self.mixing
                .fail(format!("their service does not answer: {e}"));
        }
    }

    fn slide(&mut self, key: String, position: f64, cx: &mut Context<Self>) {
        if let Phase::On(state) = &mut self.mixing.phase
            && let Some(source) = state.sources.iter_mut().find(|source| source.key == key)
        {
            // The service says the same in a moment.
            source.level.position = position;
            self.order(Order::Slide(key, position));
            cx.notify();
        }
    }

    fn flip_mute(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(level) = self.mixing.level(key) {
            self.order(Order::Mute(key.into(), !level.is_muted));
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

    /// The name of USB 1 in the mixer, which shows the Virtual sources.
    pub(super) fn usb_1_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let color = theme::source(Source::Usb1);
        let is_chosen = self.lower == Lower::VirtualSources;
        let ink = if is_chosen { theme::on_light() } else { color };
        tab("choose-usb-1", "USB 1: Virtual sources", is_chosen)
            .w_full()
            .h(px(28.0))
            .flex()
            .items_center()
            .justify_center()
            .gap_1()
            .rounded_md()
            .font_weight(FontWeight::SEMIBOLD)
            .map(|button| {
                if is_chosen {
                    lit(button, color)
                } else {
                    button
                        .bg(theme::raised())
                        .border_color(theme::faint(color, 0.45))
                        .hover(|s| s.bg(theme::raised_hover()))
                        .active(|s| s.bg(theme::raised_pressed()))
                }
            })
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
                icon("usb", ink).into_any_element()
            })
            .child(said("usb1-name", Source::Usb1.name()))
    }

    pub(super) fn virtual_sources(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let sizes = Sizes::new(window);
        // As high as the effects.
        let height = sizes.tiles + sizes.effects + px(58.0);
        let mixing = &self.mixing;
        let is_on = matches!(mixing.phase, Phase::Starting | Phase::On(_));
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
                        row.child(self.mixing_switch(is_on, cx))
                    })
                    .child(div().flex_1().min_w_0().child(self.mixing_hint(window)))
                    .children(self.elsewhere(cx))
                    .children(
                        mixing
                            .state()
                            .map(|state| self.add_source(state.sources.len(), cx)),
                    ),
            )
            .child(match &mixing.phase {
                Phase::On(state) => div().flex().gap_2().h(height).children(
                    state
                        .sources
                        .iter()
                        .map(|source| self.virtual_source(source, height, window, cx)),
                ),
                _ => explanation(height),
            })
    }

    fn mixing_switch(&self, is_on: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let words = match self.mixing.phase {
            Phase::Off => "Off",
            Phase::Starting => "Starting",
            Phase::On(_) => "On",
            Phase::Stopping => "Stopping",
        };
        pressable("virtual-sources", Role::Switch)
            .aria_label("Virtual sources")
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
            .on_click(cx.listener(|this, _, _, cx| this.flip_mixing(cx)))
            .child(knob(is_on, theme::source(Source::Usb1)))
            .child(said("virtual-sources-text", words))
    }

    /// The most important thing to know now.
    fn mixing_hint(&self, window: &Window) -> AnyElement {
        let quiet = |words: String| {
            any(said("hint", words)
                .text_size(px(13.0))
                .text_color(theme::text_muted())
                .truncate())
        };
        let warning = if self.mixing.place.is_none() {
            return quiet(
                "Unavailable: a simulated device has no PipeWire. --pipewire names one.".into(),
            );
        } else if let Some(why) = &self.mixing.trouble {
            format!("Off: {why}.")
        } else {
            match self.mixing.state() {
                Some(state) if !state.arrives => {
                    "Silent: PipeWire has no playback device of the Streamer X.".into()
                }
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
                    return match muted[..] {
                        [] if state.programs.is_empty() => {
                            quiet("Programs appear here when they play sound.".into())
                        }
                        [] => {
                            quiet("Drag a program to its place, or click it and choose one.".into())
                        }
                        [name] => quiet(format!(
                            "{name} is muted here. A recording of it still has its sound."
                        )),
                        _ => quiet(format!(
                            "Muted here: {}. Recordings of them still have their sound.",
                            muted.join(", ")
                        )),
                    };
                }
                None => return any(div()),
            }
        };
        any(said("hint", warning)
            .text_color(theme::warning())
            .truncate())
    }

    fn virtual_source(
        &self,
        source: &VirtualSource,
        height: Pixels,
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
        div()
            .id(gpui::SharedString::from(key.clone()))
            .accessibility_id(key.clone())
            .role(Role::Group)
            .aria_label(name.clone())
            .flex_1()
            .flex_basis(relative(0.0))
            .min_w_0()
            .h(height)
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
                    .child(mute(source, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap_2()
                    .child(self.level_fader(source, height - px(50.0), window, cx))
                    .child(self.level_now(source, height - px(50.0)))
                    .child(self.programs_in(key, height > ROOMY, cx)),
            )
    }

    /// How loud it is now, beside its fader.
    fn level_now(&self, source: &VirtualSource, height: Pixels) -> Stateful<Div> {
        let VirtualSource { key, name, .. } = source;
        let sound = self.mixing.sound.as_ref();
        let level = sound.and_then(|sound| sound.levels.get(key).copied());
        let words = match level {
            Some(level) if level > SILENCE => format!("{name}: {level:.0} dB"),
            Some(_) => format!("{name}: silent"),
            None => format!("{name}: no level"),
        };
        let id = format!("{key}-sound-text");
        div()
            .id(gpui::SharedString::from(id.clone()))
            .accessibility_id(id)
            .role(Role::Label)
            .aria_label(words)
            .flex_none()
            // Beside the track.
            .mt(px(25.0))
            .h(height - px(24.0))
            .w(px(if height > ROOMY { 14.0 } else { 6.0 }))
            .child(graph::level_bar(level, theme::source(Source::Usb1)))
    }

    fn level_fader(
        &self,
        source: &VirtualSource,
        height: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let VirtualSource {
            key, name, level, ..
        } = source;
        // A large window gives the room to larger faders, not to emptiness.
        let is_big = height > ROOMY;
        let color = theme::source(Source::Usb1);
        let look = Look {
            color: if level.is_muted {
                theme::unlit()
            } else {
                color
            },
            track: height - px(24.0),
            width: px(if is_big { 84.0 } else { 48.0 }),
            is_big,
            mark: None,
        };
        let cap = px(if is_big { 22.0 } else { 14.0 });
        let travel = look.track - cap;
        let pull = self.mixing.pull.as_ref().filter(|pull| pull.key == *key);
        let held = pull.and_then(|pull| pull.position);
        let position = held.unwrap_or(level.position);
        let drawn = self
            .motors
            .drive(format!("{key}-level"), position, held.is_some(), window);
        let nudge = |up| {
            let this = cx.weak_entity();
            let key = key.clone();
            move |_: Option<&accesskit::ActionData>, _: &mut Window, cx: &mut gpui::App| {
                // The app may be closing.
                let _ = this.update(cx, |this, cx| this.nudge_level(&key, up, cx));
            }
        };
        let (pressed, pulled) = (key.clone(), key.clone());
        pressable(format!("{key}-level"), Role::Slider)
            .aria_label(format!("Level of {name}"))
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(100.0)
            .aria_numeric_value((position * 100.0).round())
            .aria_numeric_value_step(1.0)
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
            .w(look.width)
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .rounded_md()
            .border_1()
            .border_color(gpui::transparent_black())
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
            .child(
                said(format!("{key}-level-text"), percent(position))
                    .h(px(20.0))
                    .text_size(if is_big { LARGE } else { BODY })
                    .font_weight(if is_big {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    }),
            )
            .child(track(Some(drawn as f32), 0.0, cap, true, &look))
    }
}

fn mute(source: &VirtualSource, cx: &mut Context<Oxicaster>) -> Stateful<Div> {
    let VirtualSource {
        key, name, level, ..
    } = source;
    let is_muted = level.is_muted;
    let pressed = key.clone();
    pressable(format!("{key}-mute"), Role::Switch)
        .aria_label(format!("Mute {name}"))
        .aria_toggled(toggled(is_muted))
        .size(px(26.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .border_1()
        .border_color(gpui::transparent_black())
        .hover(|s| s.bg(theme::raised_pressed()))
        .on_click(cx.listener(move |this, _, _, cx| this.flip_mute(&pressed, cx)))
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
