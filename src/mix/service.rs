//! The service that looks after the Virtual sources. It works only with PipeWire
//! and never opens the control interface of the device.

use std::cell::RefCell;
use std::fs::{self, File};
use std::io::{self, IsTerminal};
use std::os::fd::AsFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use pipewire::channel::{self, Sender};

use super::graph::Graph;
use super::programs::{self, Programs};
use super::saved::Saved;
use super::{
    MOST, News, Order, PATIENCE, Place, SYSTEM, Sound, State, VERSION, VirtualSource, check_name,
    hear, say,
};

/// How long PipeWire may take until something is said about it.
const START: Duration = Duration::from_secs(1);

/// How long the programs get to move to the earlier default output before the
/// virtual devices go.
const HANDOVER: Duration = Duration::from_secs(1);

/// How long a level stays before it is saved.
const REST: Duration = Duration::from_millis(300);

/// What comes from the apps.
enum Call {
    Joined(UnixStream),
    /// From the app with this number.
    Order(u32, Order),
    Left(u32),
}

/// Runs until the Virtual sources are turned off. The argument is the socket of
/// another PipeWire than that of the user.
pub fn run(socket: Option<PathBuf>) -> Result<(), ()> {
    let place = socket.map_or(Place::User, Place::Private);
    // The app that started it. Without one, as after a login, there is none.
    let first = (!io::stdin().is_terminal())
        .then(|| io::stdin().as_fd().try_clone_to_owned().ok())
        .flatten()
        .map(UnixStream::from)
        .filter(|stream| stream.peer_addr().is_ok());
    let mut service = Service {
        apps: Vec::new(),
        joined: 0,
        place,
        told: None,
        sound: Sound::default(),
    };
    let (calls, called) = channel::channel();
    if let Some(app) = first {
        service.welcome(app, &calls);
    }
    let end = service.mix(&calls, called);
    let is_fine = end.is_ok();
    service.tell(&end.map_or_else(News::Failed, |()| News::Stopped));
    if is_fine { Ok(()) } else { Err(()) }
}

struct App {
    /// Tells it from the others.
    number: u32,
    stream: UnixStream,
    /// Whether it shows what the Virtual sources sound like.
    watches: bool,
}

struct Service {
    apps: Vec<App>,
    /// How many apps have joined.
    joined: u32,
    place: Place,
    /// What the apps know.
    told: Option<State>,
    /// What those that watch know.
    sound: Sound,
}

impl Service {
    fn mix(&mut self, calls: &Sender<Call>, called: channel::Receiver<Call>) -> Result<(), String> {
        let dir = self.place.directory().map_err(|e| e.to_string())?;
        // Goes with the process, however that ends.
        let lock = File::create(dir.join("lock")).map_err(|e| e.to_string())?;
        lock.try_lock()
            .map_err(|_| "another service of oxicaster is still running".to_owned())?;
        let mut saved = Saved::read(&self.place)?;
        if !saved.is_on {
            saved.is_on = true;
            saved.write(&self.place)?;
        }
        let door = Door::open(&self.place, calls.clone()).map_err(|e| e.to_string())?;

        let mut graph = Graph::open(&self.place, &saved.sources)?;
        let main = graph.main.clone();
        let waiting = Rc::new(RefCell::new(Vec::new()));
        let queue = waiting.clone();
        let _called = called.attach(main.loop_(), move |call| queue.borrow_mut().push(call));

        let start = Instant::now();
        let mut unsaved: Option<Instant> = None;
        let mut programs = Programs::default();
        let mut wants_turn: Option<Instant> = None;
        loop {
            let is_starting = self.told.is_none();
            let until = unsaved
                .map(|since| since + REST)
                .into_iter()
                .chain(is_starting.then_some(start + START))
                .chain(wants_turn)
                .chain(graph.wants_turn())
                .min();
            graph.turn(until.map(|until| until.saturating_duration_since(Instant::now())))?;

            let mut assigned = saved.programs.clone();
            for call in waiting.take() {
                match call {
                    Call::Joined(app) => self.welcome(app, calls),
                    Call::Left(number) => self.apps.retain(|app| app.number != number),
                    Call::Order(number, Order::Watch(watches)) => self.watch(number, watches),
                    Call::Order(_, Order::Slide(key, position)) => {
                        graph.change_level(&key, |level| level.position = position.clamp(0.0, 1.0));
                    }
                    Call::Order(_, Order::Mute(key, is_muted)) => {
                        graph.change_level(&key, |level| level.is_muted = is_muted);
                    }
                    Call::Order(_, Order::Rename(key, name)) => {
                        let sources: Vec<_> = graph.sources().cloned().collect();
                        if let Ok(name) = check_name(&sources, Some(&key), &name) {
                            graph.rename(&key, name)?;
                        }
                    }
                    Call::Order(_, Order::Draw(key, icon)) => graph.change_icon(&key, icon),
                    Call::Order(_, Order::Add { name, icon }) => {
                        let sources: Vec<_> = graph.sources().cloned().collect();
                        if sources.len() < MOST
                            && let Ok(name) = check_name(&sources, None, &name)
                        {
                            saved.added += 1;
                            let key = format!("source-{}", saved.added);
                            graph.add(VirtualSource::new(key, name, icon))?;
                        }
                    }
                    Call::Order(_, Order::Remove(key)) => {
                        if key != SYSTEM {
                            programs.move_to_system(&mut graph, &mut assigned, &key);
                            graph.remove(&key);
                        }
                    }
                    Call::Order(_, Order::Assign { program, place }) => {
                        programs.assign(&mut graph, &mut assigned, &program, &place);
                    }
                    Call::Order(_, Order::Stop) => {
                        // Nobody shall join a service that ends.
                        drop(door);
                        saved.is_on = false;
                        saved.is_claimed = false;
                        saved.sources = graph.sources().cloned().collect();
                        saved.programs = assigned;
                        let written = saved.write(&self.place);
                        hand_over(&mut graph, saved.before.take())?;
                        return written;
                    }
                }
            }

            // Only once its sound is heard: silence would be no good default.
            if !saved.is_claimed && graph.arrives() && graph.knows_default() {
                // System itself is no choice of the user.
                if !graph.is_chosen() {
                    saved.before = graph.chosen().map(str::to_owned);
                }
                saved.is_claimed = true;
                // Before the default changes, or it could not go back.
                saved.write(&self.place)?;
                graph.choose_system();
            }
            // Like the default output: not into silence.
            if saved.is_claimed && graph.knows_default() {
                wants_turn = programs.turn(&mut graph, &mut assigned);
            }

            if !graph.sources().eq(&saved.sources) || assigned != saved.programs {
                saved.sources = graph.sources().cloned().collect();
                saved.programs = assigned;
                unsaved = Some(Instant::now());
            } else if unsaved.is_some_and(|since| since.elapsed() >= REST) {
                unsaved = None;
                // The sound goes on without it, and the end tries again.
                let _ = saved.write(&self.place);
            }

            let state = State {
                sources: saved.sources.clone(),
                programs: programs::list(&graph, &saved.programs),
                arrives: graph.arrives(),
                is_replaced: saved.is_claimed && graph.knows_default() && !graph.is_chosen(),
            };
            let is_settled = state.arrives && graph.knows_default() || start.elapsed() >= START;
            if self.told.as_ref() != Some(&state) && (is_settled || self.told.is_some()) {
                self.told = Some(state.clone());
                self.tell(&News::State(state));
            }

            graph.watch(self.apps.iter().any(|app| app.watches));
            let sound = graph.sound();
            if self.sound != sound {
                self.sound = sound.clone();
                let news = News::Sound(sound);
                self.apps
                    .retain(|app| !app.watches || say(&app.stream, &news).is_ok());
            }
        }
    }

    /// Takes a new app, which listens and gives orders from now on.
    fn welcome(&mut self, app: UnixStream, calls: &Sender<Call>) {
        let begins = || {
            app.set_write_timeout(Some(PATIENCE))?;
            say(&app, &News::Hello { version: VERSION })?;
            if let Some(state) = &self.told {
                say(&app, &News::State(state.clone()))?;
            }
            app.try_clone()
        };
        // It is gone already if this fails.
        let Ok(orders) = begins() else { return };
        self.joined += 1;
        let number = self.joined;
        self.apps.push(App {
            number,
            stream: app,
            watches: false,
        });
        let calls = calls.clone();
        thread::spawn(move || {
            for order in hear(orders).map_while(io::Result::ok) {
                if calls.send(Call::Order(number, order)).is_err() {
                    return;
                }
            }
            // The service may be gone too.
            let _ = calls.send(Call::Left(number));
        });
    }

    /// Begins or ends to tell an app what the Virtual sources sound like.
    fn watch(&mut self, number: u32, watches: bool) {
        let news = News::Sound(self.sound.clone());
        self.apps.retain_mut(|app| {
            if app.number != number {
                return true;
            }
            app.watches = watches;
            // The others are told only what is new.
            !watches || say(&app.stream, &news).is_ok()
        });
    }

    fn tell(&mut self, news: &News) {
        self.apps.retain(|app| say(&app.stream, news).is_ok());
    }
}

/// Brings the earlier default output back, unless the user chose another one, and
/// waits for the programs to move there.
fn hand_over(graph: &mut Graph, before: Option<String>) -> Result<(), String> {
    if !graph.is_chosen() {
        return Ok(());
    }
    graph.choose(before);
    let end = Instant::now() + HANDOVER;
    // The default in use may still be the one from before System: that alone does
    // not say that PipeWire has heard of the choice.
    while (graph.is_choosing() || graph.is_used()) && Instant::now() < end {
        graph.turn(Some(end.saturating_duration_since(Instant::now())))?;
    }
    Ok(())
}

/// The socket where apps join. It is gone with this value.
struct Door(PathBuf);

impl Door {
    fn open(place: &Place, calls: Sender<Call>) -> io::Result<Self> {
        let path = place.socket()?;
        // One left by a service that was killed: the lock says that none runs.
        match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let listener = UnixListener::bind(&path)?;
        thread::spawn(move || {
            for app in listener.incoming().map_while(io::Result::ok) {
                if calls.send(Call::Joined(app)).is_err() {
                    return;
                }
            }
        });
        Ok(Self(path))
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
