//! PROTOTYPE, throwaway: how Virtual sources and the Monitor could look (#4).
//! Every value is made up, nothing plays sound, nothing is saved.

use std::cell::RefCell;

use gpui::{
    AnyElement, App, Context, Div, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Point, Render, Rgba, Role, Stateful, Window, anchored,
    canvas, deferred, div, fill, point, prelude::*, px, relative, size,
};

use super::mixer::{Look, Sizes, track};
use super::parts::{
    BODY, LARGE, SMALL, any, button, icon, knob, lit, panel, pressable, primary_button, said,
    toggled,
};
use super::{Cancel, Oxicaster, theme};
use crate::settings::Source;

#[derive(Clone, Copy, PartialEq)]
pub enum View {
    Effects,
    Usb1,
    Monitor,
}

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    Program(usize),
    Source(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Held {
    Source(usize),
    Monitor,
}

struct Virtual {
    name: String,
    icon: &'static str,
    level: f32,
    is_muted: bool,
    /// How loud its programs are, from 0 to 1.
    sound: f32,
}

struct Program {
    name: &'static str,
    /// `None` on a sound card of its own.
    place: Option<usize>,
    is_playing: bool,
}

/// What the pointer carries.
struct Carried(usize, &'static str);

struct Chip(&'static str);

impl Render for Chip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .h(px(26.0))
            .px_2()
            .flex()
            .items_center()
            .rounded_md()
            .border_1()
            .border_color(theme::text())
            .bg(theme::raised_pressed())
            .text_color(theme::text())
            .text_size(px(13.0))
            .font_family(super::parts::FONT)
            .child(self.0)
    }
}

pub struct Draft {
    pub view: View,
    is_on: bool,
    sources: Vec<Virtual>,
    programs: Vec<Program>,
    menu: Option<Menu>,
    /// The row of the menu the keyboard is at.
    row: usize,
    menu_focus: FocusHandle,
    chips: Vec<FocusHandle>,
    pub is_too_loud: bool,
    monitor: bool,
    monitor_level: f32,
    monitor_muted: bool,
    was_warned: bool,
    pub asks: bool,
    card: usize,
    held: Option<(Held, Pixels, f32)>,
}

/// The sound cards, and whether they are there.
const CARDS: [(&str, bool); 4] = [
    ("Speakers", true),
    ("Headphones, front panel", true),
    ("LG UltraGear (HDMI)", true),
    ("Arctis Nova 7", false),
];

const ICONS: [&str; 6] = [
    "gamepad-2",
    "message-circle",
    "music",
    "globe",
    "bell",
    "audio-lines",
];

/// Above this height, faders and programs are drawn larger.
const ROOMY: Pixels = px(340.0);

thread_local!(static ORDERS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) });

/// `draft WORDS` over the control socket, for the pictures.
#[cfg(feature = "remote")]
pub fn order(words: &str, cx: &mut App) -> Result<(), String> {
    ORDERS.with_borrow_mut(|orders| orders.push(words.to_owned()));
    cx.refresh_windows();
    Ok(())
}

impl Draft {
    pub fn new(cx: &mut App) -> Self {
        let source = |name: &str, icon, level, sound| Virtual {
            name: name.into(),
            icon,
            level,
            is_muted: false,
            sound,
        };
        let program = |name, place, is_playing| Program {
            name,
            place,
            is_playing,
        };
        let programs = vec![
            program("Hades II", Some(0), true),
            program("Steam", Some(0), false),
            program("Discord", Some(1), true),
            program("Spotify", Some(2), true),
            program("Strawberry", Some(2), false),
            program("Firefox", Some(3), true),
            program("VLC", None, true),
        ];
        Self {
            view: View::Effects,
            is_on: false,
            sources: vec![
                source("Game", "gamepad-2", 0.62, 0.8),
                source("Chat", "message-circle", 0.88, 0.6),
                source("Music", "music", 0.4, 0.75),
                source("System", "laptop", 0.7, 0.35),
            ],
            chips: programs
                .iter()
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect(),
            programs,
            menu: None,
            row: 0,
            menu_focus: cx.focus_handle(),
            is_too_loud: false,
            monitor: false,
            monitor_level: 0.55,
            monitor_muted: false,
            was_warned: false,
            asks: false,
            card: 0,
            held: None,
        }
    }

    /// Two more, before System, which stays the last.
    fn add(&mut self) {
        let (name, icon) = match self.sources.len() {
            4 => ("Browser", "globe"),
            5 => ("Alerts", "bell"),
            _ => return,
        };
        let system = self.sources.len() - 1;
        self.sources.insert(
            system,
            Virtual {
                name: name.into(),
                icon,
                level: 0.7,
                is_muted: false,
                sound: 0.0,
            },
        );
        for program in &mut self.programs {
            if program.place == Some(system) {
                program.place = Some(system + 1);
            }
        }
    }

    fn remove(&mut self, index: usize) {
        self.sources.remove(index);
        let system = self.sources.len() - 1;
        for program in &mut self.programs {
            program.place = program.place.map(|place| match place {
                p if p == index => system,
                p if p > index => p - 1,
                p => p,
            });
        }
    }

    pub fn obey(&mut self) {
        for order in ORDERS.take() {
            match order.trim() {
                "on" => self.is_on = true,
                "six" => {
                    self.add();
                    self.add();
                    if let Some(firefox) = self.programs.iter_mut().find(|p| p.name == "Firefox") {
                        firefox.place = Some(3);
                    }
                    self.sources[3].sound = 0.5;
                }
                "four" => {
                    while self.sources.len() > 4 {
                        self.remove(3);
                    }
                }
                "loud" => self.is_too_loud = true,
                "fine" => self.is_too_loud = false,
                "silent" => self.programs.iter_mut().for_each(|p| p.is_playing = false),
                "playing" => {
                    for program in &mut self.programs {
                        program.is_playing = !matches!(program.name, "Steam" | "Strawberry");
                    }
                }
                "mute" => self.sources[1].is_muted = true,
                "unmute" => self.sources[1].is_muted = false,
                "waiting" => {
                    self.monitor = true;
                    self.card = 3;
                }
                _ => {}
            }
        }
    }

    pub fn monitor_words(&self) -> (&'static str, Rgba) {
        match (self.monitor, CARDS[self.card].1) {
            (false, _) => ("Monitor off", theme::text_muted()),
            (true, true) if self.monitor_muted => ("Monitor muted", theme::alarm()),
            (true, true) => ("Monitor on", theme::text()),
            (true, false) => ("Monitor waits", theme::warning()),
        }
    }

    fn level(&mut self, held: Held) -> &mut f32 {
        match held {
            Held::Source(index) => &mut self.sources[index].level,
            Held::Monitor => &mut self.monitor_level,
        }
    }
}

fn small(words: impl Into<gpui::SharedString>, id: impl Into<gpui::SharedString>) -> Stateful<Div> {
    said(id, words)
        .text_size(px(13.0))
        .text_color(theme::text_muted())
}

/// One bar beside a fader.
fn level_bar(level: f32, color: Rgba, height: Pixels, is_big: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let cell = px(6.0);
            let count = (bounds.size.height / cell) as usize;
            for i in 0..count {
                let at = (i as f32 + 0.5) / count as f32;
                let is_lit = at < level;
                window.paint_quad(
                    fill(
                        gpui::Bounds::new(
                            point(bounds.left(), bounds.bottom() - cell * (i + 1) as f32),
                            size(bounds.size.width, cell - px(2.0)),
                        ),
                        if !is_lit {
                            theme::groove()
                        } else if at > 0.9 {
                            theme::alarm()
                        } else if at > 0.8 {
                            theme::warning()
                        } else {
                            color
                        },
                    )
                    .corner_radii(px(1.0)),
                );
            }
        },
    )
    .w(px(if is_big { 14.0 } else { 6.0 }))
    .h(height)
    .flex_none()
}

impl Oxicaster {
    pub(super) fn show_lower(&mut self, view: View, cx: &mut Context<Self>) {
        self.draft.view = if self.draft.view == view {
            View::Effects
        } else {
            view
        };
        self.draft.menu = None;
        cx.notify();
    }

    /// The name of USB 1 as a source button.
    pub(super) fn usb_1_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let color = theme::source(Source::Usb1);
        let is_chosen = self.draft.view == View::Usb1;
        let ink = if is_chosen { theme::on_light() } else { color };
        let is_loud = self.draft.is_too_loud;
        super::parts::tab("choose-usb-1", "USB 1: Virtual sources", is_chosen)
            .w_full()
            .h(px(28.0))
            .flex()
            .items_center()
            .justify_center()
            .gap_1()
            .rounded_md()
            .font_weight(FontWeight::SEMIBOLD)
            .map(|b| {
                if is_chosen {
                    lit(b, color)
                } else {
                    b.bg(theme::raised())
                        .border_color(theme::faint(color, 0.45))
                        .hover(|s| s.bg(theme::raised_hover()))
                }
            })
            .on_click(cx.listener(|this, _, _, cx| this.show_lower(View::Usb1, cx)))
            .child(if is_loud && !is_chosen {
                icon("triangle-alert", theme::warning())
            } else {
                icon("usb", ink)
            })
            .child(said("usb-1-name", "USB 1"))
    }

    pub(super) fn monitor_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let (words, ink) = self.draft.monitor_words();
        let is_chosen = self.draft.view == View::Monitor;
        super::parts::tab("choose-monitor", words, is_chosen)
            .w(px(88.0))
            .h(px(26.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .text_size(SMALL)
            .font_weight(FontWeight::MEDIUM)
            .map(|b| {
                if is_chosen {
                    b.bg(theme::text()).text_color(theme::on_light())
                } else {
                    b.bg(theme::raised())
                        .border_color(theme::edge())
                        .text_color(ink)
                        .hover(|s| s.bg(theme::raised_hover()))
                }
            })
            .on_click(cx.listener(|this, _, _, cx| this.show_lower(View::Monitor, cx)))
            .child(said("monitor-state", words))
    }

    pub(super) fn lower(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let shown = match self.draft.view {
            View::Effects => return None,
            View::Usb1 => self.virtual_sources(window, cx),
            View::Monitor => self.monitor(window, cx),
        };
        Some(
            shown
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                    if let Some((held, from, start)) = this.draft.held {
                        if event.pressed_button == Some(MouseButton::Left) {
                            let moved = (from - event.position.y) / px(120.0);
                            *this.draft.level(held) = (start + moved).clamp(0.0, 1.0);
                        } else {
                            this.draft.held = None;
                        }
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| this.draft.held = None),
                ),
        )
    }

    fn draft_switch(
        &self,
        id: &'static str,
        is_on: bool,
        color: Rgba,
        flip: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let words = if is_on { "On" } else { "Off" };
        pressable(id, Role::Switch)
            .aria_label(id)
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
            .on_click(cx.listener(move |this, _, window, cx| {
                flip(this, window, cx);
                cx.notify();
            }))
            .child(knob(is_on, color))
            .child(said(format!("{id}-text"), words))
    }

    #[allow(clippy::too_many_arguments)]
    fn draft_fader(
        &self,
        id: String,
        held: Held,
        level: f32,
        is_lit: bool,
        is_usable: bool,
        color: Rgba,
        sound: f32,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        // A large window gives the room to larger faders, not to emptiness.
        let is_big = height > ROOMY;
        let track_height = height - px(24.0);
        let look = Look {
            color: if is_lit { color } else { theme::unlit() },
            track: track_height,
            width: px(44.0),
            is_big,
            mark: None,
        };
        pressable(id.clone(), Role::Slider)
            .aria_label(id.clone())
            .aria_numeric_value(f64::from(level))
            .w(px(if is_big { 84.0 } else { 48.0 }))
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
                    let level = *this.draft.level(held);
                    this.draft.held = Some((held, event.position.y, level));
                }),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let by = match event.keystroke.key.as_str() {
                    "up" | "right" => 0.01,
                    "down" | "left" => -0.01,
                    _ => return,
                };
                let level = this.draft.level(held);
                *level = (*level + by).clamp(0.0, 1.0);
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                said(format!("{id}-text"), format!("{:.0} %", level * 100.0))
                    .h(px(20.0))
                    .text_size(if is_big { LARGE } else { BODY })
                    .font_weight(FontWeight::MEDIUM)
                    .when(!is_usable, |s| s.text_color(theme::text_muted())),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .when(is_big, |s| s.gap_2())
                    .child(track(
                        Some(level),
                        0.0,
                        px(if is_big { 22.0 } else { 14.0 }),
                        is_usable,
                        &look,
                    ))
                    .child(level_bar(sound, color, track_height, is_big)),
            )
    }

    fn mute_button(
        &self,
        id: String,
        is_muted: bool,
        flip: impl Fn(&mut Self) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        pressable(id, Role::Switch)
            .aria_label(if is_muted { "Muted" } else { "Mute" })
            .aria_toggled(toggled(is_muted))
            .size(px(26.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .border_1()
            .border_color(gpui::transparent_black())
            .hover(|s| s.bg(theme::raised_pressed()))
            .on_click(cx.listener(move |this, _, _, cx| {
                flip(this);
                cx.notify();
            }))
            .child(if is_muted {
                icon("volume-x", theme::alarm())
            } else {
                icon("volume-2", theme::text_muted())
            })
    }

    fn virtual_sources(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let sizes = Sizes::new(window);
        let color = theme::source(Source::Usb1);
        let draft = &self.draft;
        let height = sizes.tiles + sizes.effects + px(58.0);
        let muted = draft.sources.iter().find(|s| s.is_muted);
        let hint = if !draft.is_on {
            any(div())
        } else if draft.is_too_loud {
            any(div()
                .flex()
                .items_center()
                .gap_2()
                .text_color(theme::warning())
                .child(icon("triangle-alert", theme::warning()))
                .child(said("hint", "Too loud together: it distorts. Turn one down.").truncate()))
        } else if let Some(muted) = muted {
            any(small(
                format!(
                    "{} is muted here. A recording of it still has its sound.",
                    muted.name
                ),
                "hint",
            )
            .truncate())
        } else {
            any(small("Drag a program to its place, or press Enter on it.", "hint").truncate())
        };
        let own: Vec<_> = (0..draft.programs.len())
            .filter(|i| draft.programs[*i].place.is_none())
            .collect();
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
                    .child(self.draft_switch(
                        "virtual-sources",
                        draft.is_on,
                        color,
                        |this, _, _| {
                            this.draft.is_on = !this.draft.is_on;
                            this.draft.menu = None;
                        },
                        cx,
                    ))
                    .child(div().flex_1().min_w_0().child(hint))
                    .when(draft.is_on && !own.is_empty(), |row| {
                        row.child(small("On another sound card", "own").flex_none())
                            .children(own.into_iter().map(|i| self.chip(i, px(90.0), window, cx)))
                    })
                    .when(draft.is_on, |row| {
                        row.child(if draft.sources.len() < 6 {
                            any(button("add-source", "Add").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.draft.add();
                                    cx.notify();
                                },
                            )))
                        } else {
                            any(small("Six at most", "full").flex_none())
                        })
                    }),
            )
            .child(if draft.is_on {
                div().flex().gap_2().h(height).children(
                    (0..draft.sources.len()).map(|i| self.virtual_source(i, height, window, cx)),
                )
            } else {
                self.explanation(height)
            })
    }

    /// In place of the Virtual sources while they are off.
    fn explanation(&self, height: Pixels) -> Div {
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
                    .child(
                        said(
                            "what",
                            "Programs then play into one of these places, and all of them reach \
                             the Streamer X as USB 1.",
                        )
                        .text_color(theme::text_muted()),
                    )
                    .child(
                        said(
                            "consequence",
                            "Turning this on makes System the default output of this computer. \
                             Turning it off brings back the one from before.",
                        )
                        .text_color(theme::text_muted()),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .gap_2()
                    .children(self.draft.sources.iter().map(|source| {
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
                            .child(icon(source.icon, theme::text_muted()))
                            .child(said(format!("later-{}", source.name), source.name.clone()))
                    })),
            )
    }

    fn virtual_source(
        &self,
        index: usize,
        height: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let draft = &self.draft;
        let source = &draft.sources[index];
        let color = theme::source(Source::Usb1);
        let is_playing = draft
            .programs
            .iter()
            .any(|p| p.place == Some(index) && p.is_playing);
        let is_lit = !source.is_muted;
        let sound = if !is_playing || source.is_muted {
            0.0
        } else if draft.is_too_loud {
            0.97
        } else {
            source.sound * source.level.sqrt()
        };
        let programs: Vec<_> = (0..draft.programs.len())
            .filter(|i| draft.programs[*i].place == Some(index))
            .collect();
        let is_empty = programs.is_empty();
        let ink = if is_lit { color } else { theme::unlit() };
        div()
            .id(("virtual", index))
            .accessibility_id(format!("virtual-{index}"))
            .role(Role::Group)
            .aria_label(source.name.clone())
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
            .drag_over::<Carried>(move |s, _, _, _| s.border_color(color).bg(theme::raised_hover()))
            .on_drop(cx.listener(move |this, carried: &Carried, _, cx| {
                this.draft.programs[carried.0].place = Some(index);
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(26.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                pressable(format!("name-{index}"), Role::Button)
                                    .aria_label(format!("{}: name, icon, remove", source.name))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .h(px(26.0))
                                    .px_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(gpui::transparent_black())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .hover(|s| s.bg(theme::raised_pressed()))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_menu(Menu::Source(index), 0, window, cx);
                                    }))
                                    .child(icon(source.icon, ink))
                                    .child(
                                        said(format!("name-{index}-text"), source.name.clone())
                                            .min_w_0()
                                            .truncate(),
                                    ),
                            )
                            .children(self.menu(Menu::Source(index), window, cx)),
                    )
                    .child(self.mute_button(
                        format!("mute-{index}"),
                        source.is_muted,
                        move |this| {
                            let source = &mut this.draft.sources[index];
                            source.is_muted = !source.is_muted;
                        },
                        cx,
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap_2()
                    .child(self.draft_fader(
                        format!("level-{index}"),
                        Held::Source(index),
                        source.level,
                        is_lit,
                        true,
                        color,
                        sound,
                        height - px(50.0),
                        cx,
                    ))
                    .child(
                        div()
                            .id(("programs", index))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .overflow_y_scroll()
                            .map(|list| {
                                if is_empty {
                                    list.child(
                                        said(format!("empty-{index}"), "No program yet")
                                            .whitespace_normal()
                                            .text_size(SMALL)
                                            .text_color(theme::text_muted()),
                                    )
                                } else {
                                    list.children(
                                        programs
                                            .into_iter()
                                            .map(|i| self.chip(i, px(400.0), window, cx)),
                                    )
                                }
                            }),
                    ),
            )
    }

    /// A program: bright while it plays, dimmed while it is silent.
    fn chip(&self, index: usize, widest: Pixels, window: &Window, cx: &mut Context<Self>) -> Div {
        let program = &self.draft.programs[index];
        let (name, is_playing) = (program.name, program.is_playing);
        let row = program.place.unwrap_or(0);
        let sizes = Sizes::new(window);
        let is_big = program.place.is_some() && sizes.tiles + sizes.effects + px(8.0) > ROOMY;
        div()
            .flex_none()
            .max_w(widest)
            .child(
                pressable(format!("program-{index}"), Role::Button)
                    .aria_label(format!(
                        "{name}, {}",
                        if is_playing { "plays" } else { "silent" }
                    ))
                    .track_focus(&self.draft.chips[index])
                    .w_full()
                    .h(px(if is_big { 36.0 } else { 26.0 }))
                    .px(px(if is_big { 12.0 } else { 6.0 }))
                    .flex()
                    .items_center()
                    .rounded_md()
                    .border_1()
                    .text_size(if is_big { BODY } else { px(13.0) })
                    .map(|chip| {
                        if is_playing {
                            chip.bg(theme::raised_pressed())
                                .border_color(theme::raised_pressed())
                                .font_weight(FontWeight::MEDIUM)
                        } else {
                            chip.border_color(theme::line())
                                .text_color(theme::text_muted())
                        }
                    })
                    .hover(|s| s.border_color(theme::edge()))
                    .focus_visible(|s| s.border_color(theme::text()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_menu(Menu::Program(index), row, window, cx);
                    }))
                    .on_drag(Carried(index, name), |carried, _, _, cx| {
                        let name = carried.1;
                        cx.new(|_| Chip(name))
                    })
                    .child(said(format!("program-{index}-text"), name).truncate()),
            )
            .children(self.menu(Menu::Program(index), window, cx))
    }

    fn open_menu(&mut self, menu: Menu, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.menu = Some(menu);
        self.draft.row = row;
        window.focus(&self.draft.menu_focus, cx);
        cx.notify();
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Menu::Program(index)) = self.draft.menu.take() {
            window.focus(&self.draft.chips[index], cx);
        }
        cx.notify();
    }

    fn put(&mut self, program: usize, place: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.programs[program].place = Some(place);
        self.close_menu(window, cx);
    }

    fn menu(&self, menu: Menu, _: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.draft.menu != Some(menu) {
            return None;
        }
        let count = self.draft.sources.len();
        let shell = div()
            .id("menu")
            .accessibility_id("menu")
            .role(Role::Menu)
            .track_focus(&self.draft.menu_focus)
            .occlude()
            .w(px(200.0))
            .p_1()
            .flex()
            .flex_col()
            .rounded_lg()
            .border_1()
            .border_color(theme::edge())
            .bg(theme::raised())
            .text_size(BODY)
            .text_color(theme::text())
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close_menu(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_menu(window, cx)));
        let row = |id: String, is_at: bool| {
            div()
                .id(gpui::SharedString::from(id.clone()))
                .accessibility_id(id)
                .role(Role::MenuItem)
                .h(px(28.0))
                .px_2()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .rounded_md()
                .cursor_pointer()
                .when(is_at, |s| s.bg(theme::raised_pressed()))
                .hover(|s| s.bg(theme::raised_pressed()))
        };
        let filled = match menu {
            Menu::Program(program) => {
                let now = self.draft.programs[program].place;
                shell
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        match event.keystroke.key.as_str() {
                            "up" => this.draft.row = (this.draft.row + count - 1) % count,
                            "down" => this.draft.row = (this.draft.row + 1) % count,
                            "enter" | "space" => this.put(program, this.draft.row, window, cx),
                            _ => return,
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .children(self.draft.sources.iter().enumerate().map(|(i, source)| {
                        row(format!("place-{i}"), self.draft.row == i)
                            .aria_label(source.name.clone())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.put(program, i, window, cx);
                            }))
                            .child(icon(source.icon, theme::source(Source::Usb1)))
                            .child(div().flex_1().child(source.name.clone()))
                            .when(now == Some(i), |s| s.child(icon("check", theme::text())))
                    }))
            }
            Menu::Source(index) => {
                let source = &self.draft.sources[index];
                shell
                    .gap_2()
                    .child(
                        div()
                            .h(px(30.0))
                            .px_2()
                            .flex()
                            .items_center()
                            .rounded_md()
                            .border_1()
                            .border_color(theme::edge())
                            .bg(theme::groove())
                            .child(said("name-field", source.name.clone())),
                    )
                    .when(index + 1 < count, |menu| {
                        menu.child(div().flex().justify_between().children(ICONS.map(|name| {
                            let is_now = source.icon == name;
                            pressable(format!("icon-{name}"), Role::RadioButton)
                                .aria_label(name)
                                .size(px(28.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_md()
                                .border_1()
                                .border_color(if is_now {
                                    theme::source(Source::Usb1).into()
                                } else {
                                    gpui::transparent_black()
                                })
                                .hover(|s| s.bg(theme::raised_pressed()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.draft.sources[index].icon = name;
                                    cx.notify();
                                }))
                                .child(icon(name, theme::text()))
                        })))
                        .child(
                            row("remove-source".into(), false)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.close_menu(window, cx);
                                    this.draft.remove(index);
                                }))
                                .child(icon("x", theme::text_muted()))
                                .child("Remove"),
                        )
                    })
                    .when(index + 1 == count, |menu| {
                        menu.child(
                            said(
                                "system-stays",
                                "Gets every program without a place. It stays.",
                            )
                            .px_1()
                            .pb_1()
                            .text_size(SMALL)
                            .text_color(theme::text_muted()),
                        )
                    })
            }
        };
        Some(any(deferred(
            anchored()
                .snap_to_window_with_margin(px(20.0))
                .offset(Point::new(px(0.0), px(2.0)))
                .child(filled),
        )
        .with_priority(1)))
    }

    fn monitor(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let sizes = Sizes::new(window);
        let draft = &self.draft;
        let height = sizes.tiles + sizes.effects + px(58.0);
        let (card, is_there) = CARDS[draft.card];
        let is_playing = draft.monitor && is_there && !draft.monitor_muted;
        let hint = if draft.monitor && !is_there {
            said(
                "hint",
                format!("Silent until {card} is back. It never takes another sound card."),
            )
            .text_color(theme::warning())
        } else {
            small(
                "Plays the stream mix on another sound card as well.",
                "hint",
            )
        };
        panel()
            .flex_none()
            .gap(sizes.gap)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(32.0))
                    .child(said("monitor-title", "Monitor").font_weight(FontWeight::SEMIBOLD))
                    .child(self.draft_switch(
                        "monitor",
                        draft.monitor,
                        theme::text(),
                        |this, window, cx| {
                            if !this.draft.monitor && !this.draft.was_warned {
                                this.draft.asks = true;
                                window.focus(&this.dialog_focus, cx);
                            } else {
                                this.draft.monitor = !this.draft.monitor;
                            }
                        },
                        cx,
                    ))
                    .child(div().flex_1().min_w_0().truncate().child(hint)),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .h(height)
                    .child(
                        div()
                            .w(px(112.0))
                            .flex_none()
                            .p_2()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .rounded_lg()
                            .bg(theme::raised())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .h(px(26.0))
                                    .child(
                                        said("volume", "Volume").font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(self.mute_button(
                                        "monitor-mute".into(),
                                        draft.monitor_muted,
                                        |this| {
                                            this.draft.monitor_muted = !this.draft.monitor_muted;
                                        },
                                        cx,
                                    )),
                            )
                            .child(div().flex().justify_center().child(self.draft_fader(
                                "monitor-level".into(),
                                Held::Monitor,
                                draft.monitor_level,
                                is_playing,
                                draft.monitor,
                                theme::text(),
                                if is_playing { 0.55 } else { 0.0 },
                                height - px(48.0),
                                cx,
                            ))),
                    )
                    .child(
                        div()
                            .id("cards")
                            .accessibility_id("cards")
                            .role(Role::RadioGroup)
                            .aria_label("Sound card")
                            .flex_1()
                            .min_w_0()
                            .max_w(px(560.0))
                            .p_2()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .rounded_lg()
                            .bg(theme::raised())
                            .child(
                                said("cards-title", "Sound card")
                                    .h(px(26.0))
                                    .px_2()
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .children(CARDS.iter().enumerate().filter_map(|(i, (name, there))| {
                                let is_chosen = draft.card == i;
                                // One that is gone stays only while it is the chosen one.
                                (*there || is_chosen).then(|| {
                                    pressable(format!("card-{i}"), Role::RadioButton)
                                        .aria_label(*name)
                                        .aria_selected(is_chosen)
                                        .h(px(32.0))
                                        .px_2()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(if is_chosen {
                                            theme::text().into()
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .when(is_chosen, |s| s.bg(theme::raised_pressed()))
                                        .hover(|s| s.bg(theme::raised_hover()))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.draft.card = i;
                                            cx.notify();
                                        }))
                                        .child(icon(
                                            "speaker",
                                            if is_chosen {
                                                theme::text()
                                            } else {
                                                theme::text_muted()
                                            },
                                        ))
                                        .child(div().flex_1().min_w_0().truncate().child(*name))
                                        .when(!there, |s| {
                                            s.child(
                                                said("card-gone", "Not plugged in")
                                                    .text_size(px(13.0))
                                                    .text_color(theme::warning()),
                                            )
                                        })
                                })
                            })),
                    )
                    .child(
                        div()
                            .w(relative(0.32))
                            .flex_none()
                            .px_3()
                            .py_2()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .text_color(theme::text_muted())
                            .child(said(
                                "monitor-what",
                                "You hear what the computer receives: all sources of the stream \
                                 mix together, with your voice.",
                            ))
                            .child(said(
                                "monitor-late",
                                "Your voice comes late here. The headphones at the Streamer X have no \
                                 delay.",
                            )),
                    ),
            )
    }

    pub(super) fn monitor_question(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        self.draft.asks.then(|| {
            self.dialog(
                "Turn the Monitor on? Speakers near your microphone can cause feedback, because \
                 the stream mix has your voice in it. With headphones there is no such risk."
                    .into(),
                button("cancel", "Cancel").on_click(cx.listener(|this, _, _, cx| {
                    this.draft.asks = false;
                    cx.notify();
                })),
                primary_button("confirm", "Turn on").on_click(cx.listener(|this, _, _, cx| {
                    this.draft.asks = false;
                    this.draft.was_warned = true;
                    this.draft.monitor = true;
                    cx.notify();
                })),
                window,
                cx,
            )
        })
    }
}
