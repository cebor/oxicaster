//! The app: what it knows about the device, and how that changes.

mod controls;
mod effects;
mod frame;
mod graph;
mod inspector;
mod mixer;
mod motion;
mod pads;
mod parts;
mod theme;
mod values;
mod view;

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};
use gpui::{
    App, Bounds, Context, FocusHandle, KeyBinding, KeyDownEvent, Pixels, ScrollHandle, Size, Task,
    TitlebarOptions, UniformListScrollHandle, Window, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowOptions, actions, prelude::*, px, size,
};

use crate::backup;
use crate::device::{Access, Source};
use crate::session::{Dump, Error, Event, Session};
use crate::settings::{self, Effect, Setting, Voice, Write};
use crate::sound::{self, Feed, Frame};
use crate::state::{Change, Message, Node, Path, Shift, Value};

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

enum Status {
    Disconnected,
    Connecting,
    Connected,
    /// There is no state tree of the device as it is now, and why.
    Failed(String),
}

impl Status {
    fn can_connect(&self) -> bool {
        matches!(self, Self::Disconnected | Self::Failed(_))
    }
}

/// What the session thread tells the app.
enum Update {
    /// The handshake was sent: from now on the device is read.
    Opened(Access),
    Dump {
        dump: Dump,
        /// Why there is no backup of the dump.
        backup_failed: Option<String>,
    },
    /// There was no usable dump, but the device is still read.
    NoDump(Error),
    Event(Event),
    /// A change could not be sent, and why. None is sent after it.
    WriteFailed(String),
    Ended(Error),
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
    changes: mpsc::Sender<Write>,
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
    chosen: motion::Chosen,
    effect: Effect,
    /// The pad that is shown: its bank, its position there and the voice effect.
    bank: usize,
    position: usize,
    voice: Voice,
    motors: motion::Motors,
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
    status: Status,
    link: Option<Link>,
    device: Option<String>,
    tree: Option<Node>,
    /// Messages that could not be read or did not fit the tree.
    lost: usize,
    access: Access,
    write_failed: Option<String>,
    backup_failed: Option<String>,
    drag: Option<controls::Drag>,
    /// Whether the last drag moved something.
    has_moved: bool,
    /// The value of an effect under the pointer.
    pointed: Option<Setting>,
    /// What was asked for, while the app asks whether to go on.
    asking: Option<controls::Asked>,
    /// Resets effects step by step. The controls wait for it.
    resetting: Option<controls::Resetting>,
    clearing: Option<controls::Clearing>,
    /// A pad the device did not clear.
    kept: Option<settings::Slot>,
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
        let name_focus = cx.focus_handle().tab_stop(true);
        let number_focus = std::array::from_fn(|_| cx.focus_handle().tab_stop(true));
        for typed in std::iter::once(&name_focus).chain(&number_focus) {
            cx.on_blur(typed, window, |this, _, cx| this.finish_typing(cx))
                .detach();
        }
        Self {
            options,
            page: Page::Mixer,
            chosen: motion::Chosen::new(settings::Source::Microphone),
            effect: Effect::Equalizer,
            bank: 0,
            position: 0,
            voice: Voice::Reverb,
            motors: motion::Motors::default(),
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
            status: Status::Disconnected,
            link: None,
            device: None,
            tree: None,
            lost: 0,
            access: Access::default(),
            write_failed: None,
            backup_failed: None,
            drag: None,
            has_moved: false,
            pointed: None,
            asking: None,
            resetting: None,
            clearing: None,
            kept: None,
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
        }
    }

    fn can_connect(&self) -> bool {
        self.status.can_connect() || (matches!(self.status, Status::Connected) && self.is_stuck())
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_connect() {
            return;
        }
        // The button goes away.
        window.focus(&self.focus, cx);
        #[cfg(feature = "remote")]
        if gpui_remote::is_headless() && matches!(self.options.source, Source::Usb) {
            self.status = Status::Failed("Headless, oxicaster needs --simulate.".into());
            cx.notify();
            return;
        }
        self.status = Status::Connecting;
        self.access = Access::default();
        self.write_failed = None;
        self.backup_failed = None;
        self.drag = None;
        self.asking = None;
        self.resetting = None;
        self.clearing = None;
        self.kept = None;
        self.typing = None;
        self.sound_failed = None;
        cx.notify();

        // A session without a dump still reads the device. It goes on until the
        // new one does, so that the device is never left unread.
        let previous = self.link.take().map(|link| link.updates);
        let (sender, updates) = async_channel::unbounded();
        let (changes, to_send) = mpsc::channel();
        let source = self.options.source.clone();
        std::thread::spawn(move || {
            if let Err(e) = run_session(&source, previous, to_send, &sender) {
                drop(sender.send_blocking(Update::Ended(e)));
            }
        });
        let taken = updates.clone();
        let taking = cx.spawn(async move |this, cx| {
            while let Ok(update) = taken.recv().await {
                let known = this.update(cx, |this, cx| {
                    this.take(update);
                    // Everything that came meanwhile is drawn at once.
                    while let Ok(update) = taken.try_recv() {
                        this.take(update);
                    }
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
            changes,
            _taking: taking,
        });
    }

    /// Listens as long as the live displays are wanted and the device is there.
    fn listen(&mut self, cx: &mut Context<Self>) {
        let is_wanted = self.wants_live
            && self.sound_failed.is_none()
            && matches!(self.status, Status::Connected);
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

    fn take(&mut self, update: Update) {
        let is_connected = matches!(self.status, Status::Connected);
        match update {
            Update::Opened(access) => self.access = access,
            Update::Dump {
                dump,
                backup_failed,
            } => {
                self.device = dump.device.or(self.device.take());
                self.backup_failed = backup_failed;
                self.start(dump.state);
            }
            Update::NoDump(why) => self.status = Status::Failed(why.to_string()),
            Update::Event(Event::Name(name)) => self.device = Some(name),
            // Without a dump, the tree is that of an earlier session.
            Update::Event(_) if !is_connected => {}
            Update::Event(Event::Message(Message::State(tree))) => {
                if let Some(clearing) = self.clearing.take() {
                    self.kept = Some(clearing.slot).filter(|slot| slot.is_taken(&tree));
                }
                self.replace_tree(tree);
            }
            // The state that is on its way contains it, and until then the paths
            // of the device may differ from those of the app.
            Update::Event(Event::Message(Message::Change { .. })) if self.clearing.is_some() => {}
            Update::Event(Event::Unreadable(_)) => self.lost += 1,
            Update::Event(Event::Message(Message::Change { path, change })) => {
                self.change(path, change);
            }
            Update::WriteFailed(why) => self.write_failed = Some(why),
            Update::Ended(why) => {
                self.status = Status::Failed(why.to_string());
                self.marked.clear();
            }
        }
        if self.is_stuck() || !matches!(self.status, Status::Connected) {
            self.drag = None;
            self.asking = None;
            self.resetting = None;
            self.clearing = None;
            self.typing = None;
        }
    }

    fn start(&mut self, tree: Node) {
        self.status = Status::Connected;
        self.lost = 0;
        self.latest.clear();
        let bank = settings::device_bank(&tree);
        self.replace_tree(tree);
        self.look_at(bank.unwrap_or(self.bank), 0);
    }

    fn replace_tree(&mut self, tree: Node) {
        self.marked.clear();
        // What it would bring back has the paths of the old tree.
        self.drag = None;
        self.expanded.retain(|path| tree.at(path).is_some());
        if tree.at(&self.selected).is_none() {
            self.selected.clear();
        }
        self.tree = Some(tree);
        self.follow_selection();
    }

    fn change(&mut self, path: Path, change: Change) {
        let Some(tree) = &mut self.tree else { return };
        let Some(node) = tree.at(&path) else {
            self.lost += 1;
            return;
        };
        let shift = change.shift();
        let property = match &change {
            Change::PropertySet { name, value } => Some((
                name.clone(),
                node.property(name).cloned(),
                Some(value.clone()),
            )),
            Change::PropertyRemoved { name } => {
                Some((name.clone(), node.property(name).cloned(), None))
            }
            _ => None,
        };
        let label = label(node, &path);
        let is_meter = node.name == "METER";
        if !tree.apply(&path, change) {
            self.lost += 1;
            return;
        }
        if let Some(shift) = shift {
            // What it would bring back may have moved to another place.
            self.drag = None;
            self.follow(&path, shift);
        }
        if let Some((property, old, new)) = property {
            if property == settings::SELECTED {
                self.follow_selection();
            }
            let show = |value: Option<Value>| value.map_or("none".into(), |v| v.to_string());
            let at = Instant::now();
            self.marked.insert((path.clone(), property.clone()), at);
            self.next_recent += 1;
            self.remember(Recent {
                id: self.next_recent,
                path,
                node: label,
                is_meter,
                property,
                old: show(old),
                new: show(new),
                at,
            });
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

/// Runs a session on its own thread, apart from the drawing, until the device
/// or the app is gone. `previous` ends once this session is open. `changes` are
/// sent to the device.
fn run_session(
    source: &Source,
    previous: Option<Receiver<Update>>,
    changes: mpsc::Receiver<Write>,
    app: &Sender<Update>,
) -> Result<(), Error> {
    let (mut session, writer) = Session::open_writable(source)?;
    drop(previous);
    // The app is gone when sending fails; the loop below notices that.
    let send = |update| drop(app.send_blocking(update));
    let access = match writer {
        Ok(writer) => {
            let access = writer.access().clone();
            let app = app.clone();
            std::thread::spawn(move || controls::send_changes(writer, &changes, &app));
            access
        }
        Err(e) => {
            send(Update::WriteFailed(e.to_string()));
            Access::default()
        }
    };
    let start = |dump| {
        let backup_failed = backup::save(&dump, source).err();
        send(Update::Dump {
            dump,
            backup_failed,
        });
    };
    send(Update::Opened(access));
    let mut has_dump = false;
    match session.dump() {
        Ok(dump) => {
            has_dump = true;
            start(dump);
        }
        Err(e @ (Error::NoAnswer | Error::Incomplete(_))) => send(Update::NoDump(e)),
        Err(e) => return Err(e),
    }
    while !app.is_closed() {
        match session.next(Duration::from_secs(1))? {
            Some(Event::Message(Message::State(state))) if !has_dump => {
                has_dump = true;
                start(Dump {
                    device: None,
                    state,
                });
            }
            Some(event) => send(Update::Event(event)),
            None => {}
        }
    }
    Ok(())
}

/// The name of a node with what tells it from others of the same name.
fn label(node: &Node, path: &[usize]) -> String {
    let id = ["inputId", "channelInputSource", "padIdx"]
        .into_iter()
        .find_map(|key| Some(format!(" {key}={}", node.property(key)?)))
        .unwrap_or_default();
    match path.last() {
        Some(index) => format!("{}{id} [{index}]", node.name),
        None => node.name.clone(),
    }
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
        if let Some(tree) = &self.tree {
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
            label: label(node, path),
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
