//! The app: what it knows about the device, and how that changes.

mod theme;
mod view;

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use async_channel::Sender;
use gpui::{
    App, Bounds, Context, FocusHandle, KeyBinding, KeyDownEvent, TitlebarOptions, Window,
    WindowBounds, WindowOptions, actions, prelude::*, px, size,
};

use crate::device::Source;
use crate::session::{Error, Event, Session};
use crate::state::{Change, Message, Node, Path, Value};

actions!(oxicaster, [FocusNext, FocusPrevious, Cancel]);

/// How long a changed property stays marked.
const MARK: Duration = Duration::from_secs(3);

/// Changes of a property closer together than this share a row in the list.
const SAME_TURN: Duration = Duration::from_secs(2);

const LATEST: usize = 100;

pub struct Options {
    pub source: Source,
    pub assume_confirmed: bool,
}

pub fn run(options: Options) {
    let init = move |cx: &mut App| open(options, cx);
    #[cfg(feature = "remote")]
    gpui_remote::Remote::new().run(gpui::Application::with_platform, init);
    #[cfg(not(feature = "remote"))]
    gpui_platform::application().run(init);
}

fn open(options: Options, cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusPrevious, None),
        KeyBinding::new("escape", Cancel, None),
    ]);
    let window = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1280.0), px(800.0)),
            cx,
        ))),
        window_min_size: Some(size(px(960.0), px(600.0))),
        titlebar: Some(TitlebarOptions {
            title: Some("oxicaster".into()),
            ..Default::default()
        }),
        app_id: Some("oxicaster".into()),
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
    /// No session, or the last one ended, and why.
    Failed(String),
}

/// What the session thread tells the app.
enum Update {
    Dump(Option<String>, Node),
    Event(Event),
    Ended(Error),
}

/// A row in the list of the latest changes.
struct Recent {
    /// Stays the same while the row collects changes.
    id: u64,
    path: Path,
    node: String,
    property: String,
    old: String,
    new: String,
    at: Instant,
}

pub struct Oxicaster {
    options: Options,
    status: Status,
    device: Option<String>,
    tree: Option<Node>,
    /// Messages that could not be read or did not fit the tree.
    lost: usize,
    expanded: HashSet<Path>,
    selected: Path,
    /// The window itself: holds the focus when no control does, so that keys work.
    focus: FocusHandle,
    hint_focus: FocusHandle,
    search: String,
    search_focus: FocusHandle,
    /// Properties that changed in the last moments.
    marked: HashMap<(Path, String), Instant>,
    unmarking: bool,
    latest: VecDeque<Recent>,
    next_recent: u64,
    show_meters: bool,
    closing: bool,
}

impl Oxicaster {
    fn new(options: Options, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| this.may_close(window, cx))
                .unwrap_or(true)
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            options,
            status: Status::Disconnected,
            device: None,
            tree: None,
            lost: 0,
            expanded: HashSet::from([Path::new()]),
            selected: Path::new(),
            focus,
            hint_focus: cx.focus_handle(),
            search: String::new(),
            search_focus: cx.focus_handle().tab_stop(true),
            marked: HashMap::new(),
            unmarking: false,
            latest: VecDeque::new(),
            next_recent: 0,
            show_meters: false,
            closing: false,
        }
    }

    /// Closing ends the session, so the first attempt only shows the hint.
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.closing || !matches!(self.status, Status::Connecting | Status::Connected) {
            return true;
        }
        self.closing = true;
        window.focus(&self.hint_focus, cx);
        cx.notify();
        false
    }

    fn keep_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.closing = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.status, Status::Connecting | Status::Connected) {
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
        self.closing = false;
        cx.notify();

        let (sender, updates) = async_channel::unbounded();
        let source = self.options.source.clone();
        std::thread::spawn(move || {
            if let Err(e) = follow(&source, &sender) {
                drop(sender.send_blocking(Update::Ended(e)));
            }
        });
        cx.spawn(async move |this, cx| {
            while let Ok(update) = updates.recv().await {
                let known = this.update(cx, |this, cx| {
                    this.take(update);
                    // Everything that came meanwhile is drawn at once.
                    while let Ok(update) = updates.try_recv() {
                        this.take(update);
                    }
                    this.unmark_later(cx);
                    cx.notify();
                });
                if known.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn take(&mut self, update: Update) {
        match update {
            Update::Dump(name, tree) => {
                self.status = Status::Connected;
                self.device = name;
                self.lost = 0;
                self.latest.clear();
                self.replace_tree(tree);
            }
            Update::Event(Event::Name(name)) => self.device = Some(name),
            Update::Event(Event::Unreadable(_)) => self.lost += 1,
            Update::Event(Event::Message(Message::State(tree))) => self.replace_tree(tree),
            Update::Event(Event::Message(Message::Change { path, change })) => {
                self.change(path, change);
            }
            Update::Ended(why) => {
                self.status = Status::Failed(why.to_string());
                self.marked.clear();
            }
        }
    }

    fn replace_tree(&mut self, tree: Node) {
        self.marked.clear();
        self.expanded.retain(|path| tree.at(path).is_some());
        if tree.at(&self.selected).is_none() {
            self.selected.clear();
        }
        self.tree = Some(tree);
    }

    fn change(&mut self, path: Path, change: Change) {
        let Some(tree) = &mut self.tree else { return };
        let Some(node) = tree.at(&path) else {
            self.lost += 1;
            return;
        };
        let recent = match &change {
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
        if recent.is_none() {
            self.follow(&path, &change);
        }
        let Some(tree) = &mut self.tree else { return };
        if !tree.apply(&path, change) {
            self.lost += 1;
            return;
        }
        if let Some((property, old, new)) = recent
            && (self.show_meters || !is_meter)
        {
            self.remember(path, label, property, old, new);
        }
    }

    /// Keeps selection, open nodes and marks on their nodes when these move.
    fn follow(&mut self, parent: &[usize], change: &Change) {
        self.selected = change
            .follow(parent, std::mem::take(&mut self.selected))
            .unwrap_or_default();
        self.expanded = std::mem::take(&mut self.expanded)
            .into_iter()
            .filter_map(|path| change.follow(parent, path))
            .collect();
        self.marked = std::mem::take(&mut self.marked)
            .into_iter()
            .filter_map(|((path, name), at)| Some(((change.follow(parent, path)?, name), at)))
            .collect();
        // Rows of a node that moved stay as they are, but collect no more changes.
        for recent in &mut self.latest {
            let path = std::mem::take(&mut recent.path);
            recent.path = change.follow(parent, path).unwrap_or_default();
        }
    }

    fn remember(
        &mut self,
        path: Path,
        node: String,
        property: String,
        old: Option<Value>,
        new: Option<Value>,
    ) {
        let at = Instant::now();
        let show = |value: Option<Value>| value.map_or("none".into(), |v| v.to_string());
        let same = self.latest.iter().position(|recent| {
            recent.path == path && recent.property == property && at - recent.at < SAME_TURN
        });
        let recent = match same.and_then(|i| self.latest.remove(i)) {
            Some(recent) => Recent {
                new: show(new),
                at,
                ..recent
            },
            None => {
                self.next_recent += 1;
                Recent {
                    id: self.next_recent,
                    path: path.clone(),
                    node,
                    property: property.clone(),
                    old: show(old),
                    new: show(new),
                    at,
                }
            }
        };
        self.latest.push_front(recent);
        self.latest.truncate(LATEST);
        self.marked.insert((path, property), at);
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
        } else if let Some(text) = &key.key_char
            && !key.modifiers.control
            && !key.modifiers.platform
            && !text.contains(char::is_control)
        {
            self.search.push_str(text);
        } else {
            return;
        }
        cx.stop_propagation();
        cx.notify();
    }
}

/// Runs a session on its own thread, apart from the drawing.
fn follow(source: &Source, app: &Sender<Update>) -> Result<(), Error> {
    let mut session = Session::open(source, None)?;
    let (name, tree) = session.dump()?;
    let mut alive = app.send_blocking(Update::Dump(name, tree)).is_ok();
    while alive {
        if let Some(event) = session.next(Duration::from_secs(1))? {
            alive = app.send_blocking(Update::Event(event)).is_ok();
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
