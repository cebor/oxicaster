//! The service that looks after the Virtual sources and the Monitor. It works only with
//! PipeWire and never opens the control interface of the device.

use std::cell::RefCell;
use std::fs;
use std::io;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use pipewire::channel::{self, Sender};

use super::graph::{Graph, Ground};
use super::guard::first_app;
use super::programs::{self, Programs};
use super::saved::Saved;
use super::{
    MONITOR, MOST, News, Order, PATIENCE, Place, SYSTEM, Sound, State, VERSION, VirtualSource,
    check_name, hear, say,
};

/// How long PipeWire may take after something was turned on until the apps are told what
/// is missing.
const START: Duration = Duration::from_secs(1);

/// How long the programs get to move to the earlier default output before the
/// virtual devices go.
const HANDOVER: Duration = Duration::from_secs(1);

/// How long a level stays before it is saved.
const REST: Duration = Duration::from_millis(300);

/// How long until something that could not be saved is tried again.
const RETRY: Duration = Duration::from_secs(5);

/// The command that only brings the earlier default output back. Not for users.
pub const PUT_BACK: &str = "mix-put-back";

/// How the service ends when a new start would not help.
pub const FINAL: u8 = 2;

/// Why the service cannot go on.
struct Failure {
    why: String,
    /// Whether a new start would fail in the same way.
    is_final: bool,
}

impl From<String> for Failure {
    /// What PipeWire does not do now, it may do after a new start.
    fn from(why: String) -> Self {
        Self {
            why,
            is_final: false,
        }
    }
}

impl Failure {
    fn last(why: String) -> Self {
        Self {
            why,
            is_final: true,
        }
    }
}

/// What comes from the apps.
enum Call {
    Joined(UnixStream),
    /// From the app with this number.
    Order(u32, Order),
    Left(u32),
}

/// Runs until the Virtual sources and the Monitor are off. The argument is the socket
/// of another PipeWire than that of the user.
pub fn run(socket: Option<PathBuf>) -> ExitCode {
    let place = Place::from(socket);
    let mut service = Service {
        apps: Vec::new(),
        joined: 0,
        place,
        told: None,
        sound: Sound::default(),
    };
    let (calls, called) = channel::channel();
    if let Some(app) = first_app() {
        service.welcome(app, &calls);
    }
    match service.mix(&calls, called) {
        Ok(news) => {
            service.tell(&news);
            ExitCode::SUCCESS
        }
        // The guard hears it. The apps learn it from there, if it is the end.
        Err(Failure { why, is_final }) => {
            println!("{why}");
            if is_final {
                FINAL.into()
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

/// Brings the earlier default output back after the service has given up: System is gone.
pub fn put_back(socket: Option<PathBuf>) -> ExitCode {
    let place = Place::from(socket);
    let work = || {
        let saved = Saved::read(&place);
        let ground = Ground::for_good()?;
        let mut graph = Graph::open(&ground, &place)?;
        let Ok(mut saved) = saved else {
            wait_for_default(&mut graph)?;
            return hand_over(&mut graph, None);
        };
        if saved.is_claimed && wait_for_default(&mut graph)? {
            give_back(&mut graph, &mut saved)?;
            // The next start claims it again.
            saved.write(&place)?;
        }
        Ok(())
    };
    match work() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            println!("{why}");
            ExitCode::FAILURE
        }
    }
}

struct App {
    /// Tells it from the others.
    number: u32,
    stream: UnixStream,
    /// Whether it shows how loud everything is.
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
    /// Gives the last words for the apps. The guard holds the lock, so there is no other
    /// service.
    fn mix(
        &mut self,
        calls: &Sender<Call>,
        called: channel::Receiver<Call>,
    ) -> Result<News, Failure> {
        let mut saved = Saved::read(&self.place).map_err(Failure::last)?;
        let mut door = Some(Door::open(&self.place, calls.clone()).map_err(|e| e.to_string())?);

        let ground = Ground::for_good()?;
        let mut graph = Graph::open(&ground, &self.place)?;
        // Why the last changes are not saved.
        let mut unsaved_why = None;
        if saved.is_on {
            graph.turn_on(&saved.sources)?;
        } else if saved.is_claimed && wait_for_default(&mut graph)? {
            // The last service ended while it was turned off.
            give_back(&mut graph, &mut saved)?;
            unsaved_why = saved.write(&self.place).err();
        }
        graph.set_monitor(&saved.monitor)?;
        let main = graph.main.clone();
        let waiting = Rc::new(RefCell::new(Vec::new()));
        let queue = waiting.clone();
        let _called = called.attach(main.loop_(), move |call| queue.borrow_mut().push(call));

        // Until then, what is missing may only be on its way.
        let mut settles = Some(Instant::now() + START);
        let mut unsaved: Option<Instant> = None;
        let mut programs = Programs::default();
        let mut wants_turn: Option<Instant> = None;
        // Whether an app has wanted something that is to be saved.
        let mut was_asked = false;
        loop {
            if !saved.is_on
                && !saved.monitor.is_on
                && (was_asked || self.apps.is_empty())
                && waiting.borrow().is_empty()
            {
                // Nobody shall join a service that ends. Who did so in this moment is
                // welcomed first.
                if door.take().is_none() {
                    // The apps rely on hearing what became of their orders.
                    let end = saved.write(&self.place);
                    self.tell(&News::State(state(&saved, &graph, end.clone().err())));
                    end.map_err(Failure::last)?;
                    return Ok(News::Stopped);
                }
                graph.turn(Some(Duration::ZERO))?;
                continue;
            }
            // Some came while something else had to be waited for.
            let has_calls = !waiting.borrow().is_empty();
            let until = unsaved
                .map(|since| since + REST)
                .into_iter()
                .chain(has_calls.then(Instant::now))
                .chain(settles)
                .chain(wants_turn)
                .chain(graph.wants_turn())
                .min();
            graph.set_earlier(saved.before.as_ref());
            graph.turn(until.map(|until| until.saturating_duration_since(Instant::now())))?;
            settles.take_if(|settles| *settles <= Instant::now());

            let mut assigned = saved.programs.clone();
            let mut monitor = saved.monitor.clone();
            let mut is_replaced = false;
            for call in waiting.take() {
                match call {
                    Call::Joined(app) => self.welcome(app, calls),
                    Call::Left(number) => self.apps.retain(|app| app.number != number),
                    Call::Order(number, Order::Watch(watches)) => self.watch(number, watches),
                    Call::Order(_, Order::Turn(true)) => {
                        was_asked = true;
                        if !saved.is_on {
                            saved.is_on = true;
                            if let Err(why) = saved.write(&self.place) {
                                saved.is_on = false;
                                self.tell(&News::Refused(why));
                                continue;
                            }
                            graph.turn_on(&saved.sources)?;
                            settles = Some(Instant::now() + START);
                        }
                    }
                    Call::Order(_, Order::Turn(false)) => {
                        was_asked = true;
                        if saved.is_on {
                            saved.is_on = false;
                            saved.sources = graph.sources().cloned().collect();
                            saved.programs = assigned.clone();
                            // After a crash from here on, the next service goes on with it. If
                            // it fails, the next attempt is the one that counts.
                            let _ = saved.write(&self.place);
                            give_back(&mut graph, &mut saved)?;
                            unsaved = Some(Instant::now());
                            graph.turn_off()?;
                            programs = Programs::default();
                            wants_turn = None;
                        }
                    }
                    Call::Order(_, Order::TurnMonitor(is_on)) => {
                        was_asked = true;
                        monitor.is_on = is_on;
                        // The app warns before that.
                        monitor.is_warned |= is_on;
                        if is_on {
                            settles = Some(Instant::now() + START);
                        }
                    }
                    Call::Order(_, Order::Choose(card)) => {
                        was_asked = true;
                        monitor.card = Some(card);
                    }
                    Call::Order(_, Order::Slide(key, position)) => {
                        let position = position.clamp(0.0, 1.0);
                        if key == MONITOR {
                            monitor.level.position = position;
                        } else {
                            graph.change_level(&key, |level| level.position = position);
                        }
                    }
                    Call::Order(_, Order::Mute(key, is_muted)) => {
                        if key == MONITOR {
                            monitor.level.is_muted = is_muted;
                        } else {
                            graph.change_level(&key, |level| level.is_muted = is_muted);
                        }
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
                        if saved.is_on
                            && sources.len() < MOST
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
                    Call::Order(_, Order::End) => is_replaced = true,
                    Call::Order(_, Order::Assign { program, place }) => {
                        programs.assign(&mut graph, &mut assigned, &program, &place);
                    }
                }
            }
            graph.set_monitor(&monitor)?;
            if door.is_none() && (saved.is_on || monitor.is_on) {
                // Turned on again in the last moment.
                door = Some(Door::open(&self.place, calls.clone()).map_err(|e| e.to_string())?);
            }

            // Only once its sound is heard: silence would be no good default.
            if saved.is_on
                && !saved.is_claimed
                && graph.outlet().is_heard()
                && graph.knows_default()
            {
                // System itself is no choice of the user.
                if !graph.is_chosen() {
                    saved.before = graph.chosen().map(str::to_owned);
                }
                saved.is_claimed = true;
                // Before the default changes, or it could not go back.
                match saved.write(&self.place) {
                    Ok(()) => graph.choose_system(),
                    Err(why) => {
                        // The Monitor needs no default output and goes on.
                        saved.is_claimed = false;
                        saved.is_on = false;
                        saved.sources = graph.sources().cloned().collect();
                        graph.turn_off()?;
                        was_asked = true;
                        self.tell(&News::Refused(why));
                    }
                }
            }
            if !graph.knows_default() {
                // The session manager is gone, and with it where the streams were. The next
                // one may not know it: that is no choice of the user.
                programs = Programs::default();
            }
            // Like the default output: not into silence.
            if saved.is_claimed && graph.knows_default() {
                wants_turn = programs.turn(&mut graph, &mut assigned);
            }

            // While they are off, the graph has none.
            let has_new_sources = saved.is_on && !graph.sources().eq(&saved.sources);
            if has_new_sources || assigned != saved.programs || monitor != saved.monitor {
                if has_new_sources {
                    saved.sources = graph.sources().cloned().collect();
                }
                saved.programs = assigned;
                saved.monitor = monitor;
                unsaved = Some(Instant::now());
            } else if unsaved.is_some_and(|since| since.elapsed() >= REST) {
                // The sound goes on without it, and the end tries again too.
                unsaved_why = saved.write(&self.place).err();
                unsaved = unsaved_why.is_some().then(|| Instant::now() + RETRY);
            }

            if is_replaced {
                // The next one takes it from here.
                saved.write(&self.place).map_err(Failure::last)?;
                return Ok(News::Replaced);
            }

            let state = state(&saved, &graph, unsaved_why.clone());
            let is_whole = graph.knows_default()
                && (state.outlet.is_heard() || !state.is_on)
                // Nothing comes by itself while no card is chosen.
                && (state.missing.is_none() || state.monitor.card.is_none());
            if self.told.as_ref() != Some(&state) && (is_whole || settles.is_none()) {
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
            for order in hear(orders) {
                match order {
                    Ok(order) => {
                        if calls.send(Call::Order(number, order)).is_err() {
                            return;
                        }
                    }
                    // An app of another version says other things, but also `End`.
                    Err(e) if is_not_understood(&e) => {}
                    Err(_) => break,
                }
            }
            // The service may be gone too.
            let _ = calls.send(Call::Left(number));
        });
    }

    /// Begins or ends to tell an app how loud everything is.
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

/// What the apps are told.
fn state(saved: &Saved, graph: &Graph, unsaved: Option<String>) -> State {
    State {
        is_on: saved.is_on,
        sources: saved.sources.clone(),
        programs: if saved.is_on {
            programs::list(graph, &saved.programs)
        } else {
            Vec::new()
        },
        outlet: graph.outlet().clone(),
        is_replaced: saved.is_claimed && graph.knows_default() && !graph.is_chosen(),
        monitor: saved.monitor.clone(),
        missing: graph.missing(),
        card_level: graph.card_level(),
        unsaved,
    }
}

/// Whether a whole line was heard that makes no sense here.
fn is_not_understood(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
    )
}

/// Waits until PipeWire tells the default output. Says whether it did.
fn wait_for_default(graph: &mut Graph) -> Result<bool, String> {
    let end = Instant::now() + START;
    while !graph.knows_default() && Instant::now() < end {
        graph.turn(Some(end.saturating_duration_since(Instant::now())))?;
    }
    Ok(graph.knows_default())
}

/// Ends what the service did to the default output.
fn give_back(graph: &mut Graph, saved: &mut Saved) -> Result<(), String> {
    hand_over(graph, saved.before.take())?;
    saved.is_claimed = false;
    Ok(())
}

/// Brings the earlier default output back, unless the user chose another one, and
/// waits for the programs to move there.
fn hand_over(graph: &mut Graph, before: Option<String>) -> Result<(), String> {
    let end = Instant::now() + HANDOVER;
    // Nobody corrects this decision later.
    graph.read_again()?;
    while graph.is_reading() && Instant::now() < end {
        graph.turn(Some(end.saturating_duration_since(Instant::now())))?;
    }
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
