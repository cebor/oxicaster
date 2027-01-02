//! The app: what it knows about the device, and how that changes.

mod about;
mod controls;
mod effects;
mod frame;
mod graph;
mod inspector;
mod mixer;
mod motion;
mod pads;
mod parts;
mod sources;
mod theme;
mod updates;
mod values;
mod view;

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use async_channel::Receiver;
use gpui::{
    AnyWindowHandle, App, Bounds, Context, FocusHandle, KeyBinding, KeyDownEvent, Pixels,
    ScrollHandle, Size, Task, TitlebarOptions, UniformListScrollHandle, Window,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowOptions, actions,
    prelude::*, px, size,
};

use crate::access;
use crate::device::Source;
use crate::mirror::link::{Update, run_session};
use crate::mirror::{self, Changed, Mirror, News, What};
use crate::mix;
use crate::presets::Presets;
use crate::settings::{self, Effect, Setting, Voice};
use crate::sound::{self, Feed, Frame};
use crate::sounds;
use crate::state::{Node, Path, Shift, Value};
use crate::storage::{self, Place};
use crate::updates::Feed as UpdateFeed;

actions!(
    oxicaster,
    [
        FocusNext,
        FocusPrevious,
        Cancel,
        ChooseMicrophone,
        ChooseHeadset,
        ChooseWireless
    ]
);

/// How long a changed property stays marked.
const MARK: Duration = Duration::from_secs(3);

/// Changes of a property closer together than this share a row in the list.
const SAME_TURN: Duration = Duration::from_secs(2);

const LATEST: usize = 200;

pub struct Options {
    pub source: Source,
    /// Where the live displays get the sound from. `None` for no displays.
    pub sound: Option<Feed>,
    /// Where the sounds of the pads are in transfer mode.
    pub storage: Place,
    /// The PipeWire for the Virtual sources. `None` for none.
    pub mix: Option<mix::Place>,
    /// Where newer versions come from. `None` for none.
    pub updates: Option<UpdateFeed>,
}

pub fn run(options: Options) {
    let init = move |cx: &mut App| open(options, cx);
    #[cfg(feature = "remote")]
    gpui_remote::Remote::new().run(
        |platform| gpui::Application::with_platform(platform).with_assets(parts::Assets),
        init,
    );
    #[cfg(not(feature = "remote"))]
    gpui_platform::application()
        .with_assets(parts::Assets)
        .run(init);
}

fn open(options: Options, cx: &mut App) {
    if let Err(e) = cx.text_system().add_fonts(parts::fonts()) {
        eprintln!("The font does not load: {e}");
    }
    cx.bind_keys([
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusPrevious, None),
        KeyBinding::new("escape", Cancel, None),
        KeyBinding::new("1", ChooseMicrophone, Some("Mixer")),
        KeyBinding::new("2", ChooseHeadset, Some("Mixer")),
        KeyBinding::new("3", ChooseWireless, Some("Mixer")),
    ]);
    let window = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            // With the shadow around it.
            size(
                px(1280.0) + frame::SHADOW * 2.0,
                px(800.0) + frame::SHADOW * 2.0,
            ),
            cx,
        ))),
        window_decorations: Some(WindowDecorations::Client),
        // For the shadow and the round corners.
        window_background: WindowBackgroundAppearance::Transparent,
        window_min_size: Some(size(px(960.0), px(600.0))),
        titlebar: Some(TitlebarOptions {
            title: Some("oxicaster".into()),
            ..Default::default()
        }),
        // The name of the desktop file, which gives the window its icon.
        app_id: Some("io.github.cebor.oxicaster".into()),
        ..Default::default()
    };
    cx.open_window(window, |window, cx| {
        cx.new(|cx| Oxicaster::new(options, window, cx))
    })
    .detach_and_log_err(cx);
    cx.activate(true);
}

/// A row in the list of the latest changes.
struct Recent {
    /// Stays the same while the row collects changes.
    id: u64,
    path: Path,
    node: String,
    is_meter: bool,
    property: String,
    old: String,
    new: String,
    at: Instant,
}

/// The way from the session thread to the app. The thread keeps the session
/// until the last receiver is gone or the device is.
struct Link {
    updates: Receiver<Update>,
    _taking: Task<()>,
}

/// The sound of the stream mix, as long as it is listened to.
struct Listening {
    /// `None` until there is sound.
    now: Option<Frame>,
    /// The last levels, the newest at the end.
    levels: VecDeque<f32>,
    _taking: Task<()>,
}

/// How far each area is scrolled.
struct Scrolls {
    mixer: ScrollHandle,
    pads: ScrollHandle,
    tree: UniformListScrollHandle,
    details: ScrollHandle,
    latest: ScrollHandle,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Mixer,
    Pads,
    Device,
}

pub struct Oxicaster {
    options: Options,
    page: Page,
    lower: sources::Lower,
    mixing: sources::Mixing,
    chosen: motion::Chosen,
    effect: Effect,
    /// The pad that is shown: its bank, its position there and the voice effect.
    bank: usize,
    position: usize,
    voice: Voice,
    motors: motion::Motors,
    tops: motion::Tops,
    scrolls: Scrolls,
    /// Whether the title bar is pressed, so that a movement moves the window.
    moves_window: bool,
    /// The sizes of the large pictures side by side, as drawn last.
    pictures: [Rc<Cell<Size<Pixels>>>; 3],
    /// The font feature for figures of equal width.
    figures: Arc<Vec<(String, u32)>>,
    /// Whether the live displays are turned on.
    wants_live: bool,
    listening: Option<Listening>,
    /// Why there is no sound for the live displays.
    sound_failed: Option<String>,
    mirror: Mirror,
    presets: Presets,
    link: Option<Link>,
    /// Goes on with the next steps of a reset.
    waiting: Option<Task<()>>,
    /// The wait of the mirror for the device, by its number, and the end of its time.
    turn: Option<u64>,
    patience: Option<Task<()>>,
    /// Why the last thing that was asked for, such as a sound for a pad, did not work.
    refused: Option<String>,
    /// Whether the app can set up the access to the device, which is not so while the
    /// system asks for the password.
    can_allow: bool,
    window: AnyWindowHandle,
    updates: updates::Updates,
    /// Whether the window closes when the transfer is over.
    closes: bool,
    /// Whether the installed version starts then, and if so, whether it connects.
    restart: Option<bool>,
    drag: Option<controls::Drag>,
    /// Whether the last drag moved something.
    has_moved: bool,
    /// The value of an effect under the pointer.
    pointed: Option<Setting>,
    /// What was asked for, while the app asks whether to go on.
    asking: Option<controls::Asked>,
    about: Option<about::About>,
    /// The name of a pad or one of its numbers, while it is typed.
    typing: Option<controls::Typing>,
    name_focus: FocusHandle,
    /// Those of the numbers that can be typed: a MIDI pad has four.
    number_focus: [FocusHandle; 4],
    /// Those of the values of the shown effect, and of the choice of its slope.
    effect_focus: [FocusHandle; 6],
    slope_focus: FocusHandle,
    expanded: HashSet<Path>,
    selected: Path,
    /// The window itself: holds the focus when no control does, so that keys work.
    focus: FocusHandle,
    dialog_focus: FocusHandle,
    search: String,
    search_focus: FocusHandle,
    /// Properties that changed in the last moments.
    marked: HashMap<(Path, String), Instant>,
    unmarking: bool,
    latest: VecDeque<Recent>,
    next_recent: u64,
    /// Properties that stay out of the list of changes, besides the meters.
    hidden: HashSet<String>,
    show_hidden: bool,
}

impl Oxicaster {
    fn new(options: Options, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.observe_button_layout_changed(window, |_, _, cx| cx.notify())
            .detach();
        // The faders of another microphone or effect are others.
        cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx))
            .detach();
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            // The window may close when the app is gone.
            this.update(cx, |this, cx| this.may_close(cx))
                .unwrap_or(true)
        });
        let name_focus = cx.focus_handle().tab_stop(true);
        let number_focus = std::array::from_fn(|_| cx.focus_handle().tab_stop(true));
        for typed in std::iter::once(&name_focus).chain(&number_focus) {
            cx.on_blur(typed, window, |this, _, cx| this.finish_typing(cx))
                .detach();
        }
        // Headless, nobody asked for the PipeWire of the user.
        #[cfg(feature = "remote")]
        let is_kept_out =
            gpui_remote::is_headless() && matches!(options.mix, Some(mix::Place::User));
        #[cfg(not(feature = "remote"))]
        let is_kept_out = false;
        let place = options.mix.clone().filter(|_| !is_kept_out);
        let updates = updates::Updates::new(&options);
        let mut app = Self {
            options,
            page: Page::Mixer,
            lower: sources::Lower::Effects,
            mixing: sources::Mixing::new(place, cx),
            chosen: motion::Chosen::new(settings::Source::Microphone),
            effect: Effect::Equalizer,
            bank: 0,
            position: 0,
            voice: Voice::Reverb,
            motors: motion::Motors::default(),
            tops: motion::Tops::default(),
            scrolls: Scrolls {
                mixer: ScrollHandle::new(),
                pads: ScrollHandle::new(),
                tree: UniformListScrollHandle::new(),
                details: ScrollHandle::new(),
                latest: ScrollHandle::new(),
            },
            moves_window: false,
            pictures: std::array::from_fn(|_| Rc::default()),
            figures: Arc::new(vec![("tnum".into(), 1)]),
            wants_live: true,
            listening: None,
            sound_failed: None,
            mirror: Mirror::default(),
            presets: Presets::default(),
            link: None,
            waiting: None,
            turn: None,
            patience: None,
            refused: None,
            can_allow: access::can_ask(),
            window: window.window_handle(),
            updates,
            closes: false,
            restart: None,
            drag: None,
            has_moved: false,
            pointed: None,
            asking: None,
            about: None,
            typing: None,
            name_focus,
            number_focus,
            effect_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            slope_focus: cx.focus_handle(),
            expanded: HashSet::from([Path::new()]),
            selected: Path::new(),
            focus,
            dialog_focus: cx.focus_handle(),
            search: String::new(),
            search_focus: cx.focus_handle().tab_stop(true),
            marked: HashMap::new(),
            unmarking: false,
            latest: VecDeque::new(),
            next_recent: 0,
            hidden: HashSet::new(),
            show_hidden: false,
        };
        cx.on_focus_out(&app.mixing.focuses.editor, window, |this, _, window, cx| {
            // The whole window may have lost it for a while.
            if window.is_window_active() {
                this.close_editor(true, cx);
            }
        })
        .detach();
        // Whatever decides about it makes the view draw again.
        cx.observe_self(|this, cx| this.watch_mixing(cx)).detach();
        app.resume_mixing(cx);
        app.look_for_updates(cx);
        if std::env::var_os(updates::CONNECT).is_some() {
            app.connect(window, cx);
        }
        app
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.mirror.can_connect() {
            return;
        }
        // The button goes away.
        window.focus(&self.focus, cx);
        #[cfg(feature = "remote")]
        if gpui_remote::is_headless() && matches!(self.options.source, Source::Usb) {
            self.mirror
                .fail("Headless, oxicaster needs --simulate.".into());
            cx.notify();
            return;
        }
        let (changes, to_send) = mpsc::channel();
        let (jobs, to_do) = mpsc::channel();
        // Without a folder there is no backup either, and nothing can be changed.
        let folder = sounds::folder(&self.options.source).unwrap_or_default();
        self.mirror.connect(changes, jobs, folder);
        self.presets = Presets::read(&self.options.source);
        self.waiting = None;
        self.refused = None;
        self.drag = None;
        self.asking = None;
        self.typing = None;
        self.sound_failed = None;
        cx.notify();

        // A session without a dump still reads the device. It goes on until the
        // new one does, so that the device is never left unread.
        let previous = self.link.take().map(|link| link.updates);
        let (sender, updates) = async_channel::unbounded();
        let source = self.options.source.clone();
        let (place, app) = (self.options.storage.clone(), sender.clone());
        std::thread::spawn(move || storage::run(&place, &to_do, &app));
        std::thread::spawn(move || {
            if let Err(e) = run_session(&source, previous, to_send, &sender) {
                drop(sender.send_blocking(Update::Ended(e)));
            }
        });
        let taken = updates.clone();
        let taking = cx.spawn(async move |this, cx| {
            while let Ok(update) = taken.recv().await {
                let known = this.update(cx, |this, cx| {
                    this.mirror.take(update);
                    this.catch_up();
                    // Everything that came meanwhile is drawn at once.
                    while let Ok(update) = taken.try_recv() {
                        this.mirror.take(update);
                        this.catch_up();
                    }
                    this.watch(cx);
                    this.listen(cx);
                    this.unmark_later(cx);
                    cx.notify();
                });
                if known.is_err() {
                    return;
                }
            }
        });
        self.link = Some(Link {
            updates,
            _taking: taking,
        });
    }

    /// Sets up the access to the device, and connects then.
    fn allow_access(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refused = None;
        self.can_allow = false;
        cx.notify();
        let (sender, answer) = async_channel::bounded(1);
        std::thread::spawn(move || drop(sender.send_blocking(access::allow())));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(allowed) = answer.recv().await else {
                return;
            };
            // Fails only when the window is gone.
            let _ = this.update_in(cx, |this, window, cx| {
                this.can_allow = true;
                match allowed {
                    Ok(true) => this.connect(window, cx),
                    Ok(false) => {}
                    Err(why) => {
                        this.refused = Some(format!("The access could not be set up: {why}."));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Listens as long as the live displays are wanted and the device is there.
    fn listen(&mut self, cx: &mut Context<Self>) {
        let is_wanted =
            self.wants_live && self.sound_failed.is_none() && self.mirror.is_connected();
        if !is_wanted {
            self.listening = None;
        }
        if !is_wanted || self.listening.is_some() {
            return;
        }
        let Some(feed) = self.options.sound.clone() else {
            return;
        };
        let frames = sound::listen(feed);
        let taking = cx.spawn(async move |this, cx| {
            while let Ok(frame) = frames.recv().await {
                let known = this.update(cx, |this, cx| {
                    let is_shown = this.page == Page::Mixer || frame.is_err();
                    match frame {
                        Ok(frame) => {
                            if let Some(listening) = &mut this.listening {
                                if listening.levels.len() == sound::HISTORY {
                                    listening.levels.pop_front();
                                }
                                listening.levels.push_back(frame.level);
                                listening.now = Some(frame);
                            }
                        }
                        Err(why) => {
                            this.sound_failed = Some(why.to_string());
                            this.listening = None;
                        }
                    }
                    if is_shown {
                        cx.notify();
                    }
                });
                if known.is_err() {
                    return;
                }
            }
        });
        self.listening = Some(Listening {
            now: None,
            levels: VecDeque::new(),
            _taking: taking,
        });
    }

    fn toggle_live(&mut self, cx: &mut Context<Self>) {
        self.wants_live = self.listening.is_none();
        self.sound_failed = None;
        self.listen(cx);
        cx.notify();
    }

    /// Does something with the mirror, and lets the view follow.
    fn act<R>(&mut self, cx: &mut Context<Self>, what: impl FnOnce(&mut Mirror) -> R) -> R {
        let result = what(&mut self.mirror);
        self.catch_up();
        self.watch(cx);
        self.unmark_later(cx);
        cx.notify();
        result
    }

    /// Gives the device its time for an answer, and closes the window, or changes to the
    /// installed version, when that had to wait.
    fn watch(&mut self, cx: &mut Context<Self>) {
        let turn = self.mirror.turn();
        if turn != self.turn {
            self.turn = turn;
            self.patience = turn.map(|turn| {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(mirror::STATE).await;
                    // Fails only when the app is gone.
                    let _ = this.update(cx, |this, cx| {
                        this.act(cx, |mirror| mirror.state_is_late(turn));
                    });
                })
            });
        }
        if self.closes && self.mirror.transfer().is_none() {
            let window = self.window;
            cx.spawn(async move |this, cx| {
                // The end of transfer mode is still on its way to the device.
                cx.background_executor().timer(mirror::SETTLE).await;
                if this.update(cx, Self::goes_now).unwrap_or(true) {
                    // Fails only when the window is gone.
                    let _ = window.update(cx, |_, window, _| window.remove_window());
                }
            })
            .detach();
        }
    }

    /// Whether the window may close now. During a transfer it closes after it.
    fn may_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.mirror.transfer().is_some() {
            self.closes = true;
            cx.notify();
        }
        !self.closes
    }

    /// Takes over what happened in the mirror.
    fn catch_up(&mut self) {
        for news in self.mirror.news() {
            match news {
                News::Started => {
                    self.latest.clear();
                    self.replace_tree();
                    let bank = self.mirror.tree().and_then(settings::device_bank);
                    self.look_at(bank.unwrap_or(self.bank), 0);
                }
                News::Replaced => self.replace_tree(),
                News::Changed(changed) => self.change(changed),
                News::Ended => self.marked.clear(),
            }
        }
        if !self.mirror.is_open() {
            self.drag = None;
            self.asking = None;
            self.typing = None;
        }
    }

    fn replace_tree(&mut self) {
        self.marked.clear();
        // What it would bring back has the paths of the old tree.
        self.drag = None;
        if let Some(tree) = self.mirror.tree() {
            self.expanded.retain(|path| tree.at(path).is_some());
            if tree.at(&self.selected).is_none() {
                self.selected.clear();
            }
        }
        self.follow_selection();
    }

    fn change(&mut self, changed: Changed) {
        let Changed {
            path,
            node,
            is_meter,
            what,
        } = changed;
        match what {
            What::Moved(shift) => {
                // What it would bring back may have moved to another place.
                self.drag = None;
                self.follow(&path, shift);
            }
            What::Property { name, old, new } => {
                if name == settings::SELECTED {
                    self.follow_selection();
                }
                let show = |value: Option<Value>| value.map_or("none".into(), |v| v.to_string());
                let at = Instant::now();
                self.marked.insert((path.clone(), name.clone()), at);
                self.next_recent += 1;
                self.remember(Recent {
                    id: self.next_recent,
                    path,
                    node,
                    is_meter,
                    property: name,
                    old: show(old),
                    new: show(new),
                    at,
                });
            }
        }
    }

    /// Keeps selection, open nodes and marks on their nodes when these move.
    fn follow(&mut self, parent: &[usize], shift: Shift) {
        self.selected = shift
            .follow(parent, std::mem::take(&mut self.selected))
            .unwrap_or_default();
        self.expanded = std::mem::take(&mut self.expanded)
            .into_iter()
            .filter_map(|path| shift.follow(parent, path))
            .collect();
        self.marked = std::mem::take(&mut self.marked)
            .into_iter()
            .filter_map(|((path, name), at)| Some(((shift.follow(parent, path)?, name), at)))
            .collect();
        for recent in &mut self.latest {
            let path = std::mem::take(&mut recent.path);
            recent.path = shift.follow(parent, path).unwrap_or_default();
        }
    }

    /// Puts a change on top of the list, together with the row of the same turn
    /// of a control if there is one.
    fn remember(&mut self, mut change: Recent) {
        let same = self.latest.iter().position(|recent| {
            recent.path == change.path
                && recent.property == change.property
                && change.at - recent.at < SAME_TURN
        });
        if let Some(recent) = same.and_then(|i| self.latest.remove(i)) {
            change.id = recent.id;
            change.old = recent.old;
        }
        self.latest.push_front(change);
        if self.latest.len() > LATEST {
            // Hidden rows never push out a visible one.
            let oldest_hidden = self
                .latest
                .iter()
                .rposition(|recent| self.is_hidden(recent));
            self.latest
                .remove(oldest_hidden.unwrap_or(self.latest.len() - 1));
        }
    }

    fn is_hidden(&self, change: &Recent) -> bool {
        change.is_meter || self.hidden.contains(&change.property)
    }

    fn unmark_later(&mut self, cx: &mut Context<Self>) {
        if self.unmarking || self.marked.is_empty() {
            return;
        }
        self.unmarking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let done = this.update(cx, |this, cx| {
                    let before = this.marked.len();
                    this.marked.retain(|_, at| at.elapsed() < MARK);
                    if this.marked.len() != before {
                        cx.notify();
                    }
                    this.unmarking = !this.marked.is_empty();
                    !this.unmarking
                });
                if done.unwrap_or(true) {
                    return;
                }
            }
        })
        .detach();
    }

    fn type_search(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.key == "backspace" {
            self.search.pop();
        } else if key.key == "escape" {
            self.search.clear();
        } else if let Some(text) = typed(event) {
            self.search.push_str(text);
        } else {
            return;
        }
        cx.stop_propagation();
        cx.notify();
    }
}

/// The text a key types. `None` for a key that does something else.
fn typed(event: &KeyDownEvent) -> Option<&str> {
    let key = &event.keystroke;
    let text = key.key_char.as_deref()?;
    let is_text =
        !key.modifiers.control && !key.modifiers.platform && !text.contains(char::is_control);
    is_text.then_some(text)
}

/// A row of the state tree view.
struct Row {
    path: Path,
    label: String,
    is_open: bool,
    has_children: bool,
    is_marked: bool,
}

impl Oxicaster {
    /// The visible rows: open nodes, or while searching every match with the
    /// nodes above it.
    fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        if let Some(tree) = self.mirror.tree() {
            let search = self.search.to_lowercase();
            self.collect(tree, &mut Path::new(), &search, &mut rows);
        }
        rows
    }

    /// Adds `node` and what is visible below it. False when it is no match.
    fn collect(&self, node: &Node, path: &mut Path, search: &str, rows: &mut Vec<Row>) -> bool {
        let at = rows.len();
        let searching = !search.is_empty();
        let is_open = searching || self.expanded.contains(path);
        rows.push(Row {
            path: path.clone(),
            label: node.label(path),
            is_open,
            has_children: !node.children.is_empty(),
            is_marked: self.marked.keys().any(|(marked, _)| {
                marked == path || (!is_open && marked.starts_with(path.as_slice()))
            }),
        });
        let mut found = !searching
            || node.name.to_lowercase().contains(search)
            || node
                .properties
                .iter()
                .any(|(name, _)| name.to_lowercase().contains(search));
        if is_open {
            for (index, child) in node.children.iter().enumerate() {
                path.push(index);
                found |= self.collect(child, path, search, rows);
                path.pop();
            }
        }
        if !found {
            rows.truncate(at);
        }
        found
    }
}
