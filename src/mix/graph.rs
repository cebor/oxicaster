//! The connection of the service to PipeWire: what is there, the virtual devices,
//! their wires to the Streamer X or what stands in for it, and the default output. PipeWire does the mixing;
//! no sound passes through here, only a copy to measure its level.
//!
//! All that is made here belongs to this connection and is gone with it.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::{self, Cursor, ErrorKind};
use std::mem::ManuallyDrop;
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::time::{Duration, Instant};

use pipewire::client::{Client, ClientChangeMask, ClientListener};
use pipewire::context::ContextRc;
use pipewire::core::{CoreRc, Listener as CoreListener};
use pipewire::device::{Device, DeviceChangeMask, DeviceListener};
use pipewire::keys;
use pipewire::link::Link;
use pipewire::loop_::Timeout;
use pipewire::main_loop::MainLoopRc;
use pipewire::metadata::{Metadata, MetadataListener};
use pipewire::node::{Node, NodeChangeMask, NodeListener, NodeState};
use pipewire::properties::{PropertiesBox, properties};
use pipewire::registry::{GlobalObject, Listener as RegistryListener, RegistryRc};
use pipewire::spa::param::ParamType;
use pipewire::spa::pod::deserialize::PodDeserializer;
use pipewire::spa::pod::serialize::PodSerializer;
use pipewire::spa::pod::{Object, Pod, Property, Value, ValueArray};
use pipewire::spa::sys as spa;
use pipewire::spa::utils::Id;
use pipewire::spa::utils::dict::DictRef;
use pipewire::spa::utils::result::AsyncSeq;
use pipewire::types::ObjectType;

use super::levels::{self, Levels};
use super::programs::{Identity, PROPERTIES, Target, identify};
use super::{
    Card, Icon, Level, MONITOR, MOST, Missing, Monitor, Outlet, Place, SYSTEM, Sound, VirtualSource,
};

/// The output the user chose, and the one in use now.
const CHOSEN: &str = "default.configured.audio.sink";
const USED: &str = "default.audio.sink";

/// Where a stream was moved to: the serial number or the name of a device.
const MOVED: &str = "target.object";

/// Stands there for the default output, whatever the stream itself asks for.
const NO_CHOICE: &str = "-1";

const CORE: u32 = 0;

/// Left and right.
pub const SIDES: usize = 2;

/// The name of the device programs play into. Settings of the desktop and of
/// programs refer to it, so it never changes.
fn device_name(key: &str) -> String {
    format!("{OURS}{key}")
}

/// What the names of our devices begin with.
const OURS: &str = "oxicaster.";

/// How long the old devices of a Virtual source stay beside the new ones, so
/// that the sound moves over without a gap.
const OVERLAP: Duration = Duration::from_millis(300);

/// How long after a new client everything in `Defaults` is read again. By then it has
/// read them itself. Shorter than the time a new stream belongs to the session manager.
const READ_AGAIN: Duration = Duration::from_millis(400);

/// What PipeWire tells. It is kept until the loop has turned, so that nothing
/// changes while something is being told.
enum Event {
    Appeared(u32, Found),
    /// What a sound card turned out to be.
    Card(u32, Hardware),
    Gone(u32),
    Default {
        key: String,
        name: Option<String>,
    },
    /// A stream was moved. `None` when that was taken back.
    Moved(u32, Option<String>),
    /// What a client is.
    Client(u32, Properties),
    /// What a stream is, if that is new, and whether it plays.
    Stream(u32, Option<Properties>, bool),
    /// What is plugged into a sound card may have changed.
    Plugs(u32),
    /// Nothing is plugged into this one of the outputs of a sound card.
    Unplugged(u32, i32),
    /// Which of the outputs of its sound card a device is.
    Output(u32, i32),
    /// The volume of the pair with this number: the loudest side, and mute.
    Volume(u32, Option<f32>, Option<bool>),
    /// What a sound card does to the sound before it cuts off what is too loud, 0 when
    /// it is muted; and how it is set in the settings of the system.
    CardVolume(u32, Option<f32>, Option<Level>),
    /// The ids of the devices of the pair with this number, one at a time.
    Made(u32, Half, u32),
    /// The id of the device of the Monitor.
    MonitorMade(u32),
    /// Everything that was asked for before this has been told.
    Done(AsyncSeq),
    Ended(String),
}

type Events = Rc<RefCell<VecDeque<Event>>>;

/// Those of `PROPERTIES` there are, and `ASKED`.
type Properties = HashMap<&'static str, String>;

/// Where a program itself wants to play.
const ASKED: [&str; 2] = [MOVED, "node.target"];

#[derive(Clone, Copy, PartialEq)]
enum Hardware {
    StreamerX,
    /// Something else that belongs to it. Its video capture has the product id 0051
    /// (`SPEC.md`, 3.1). In multitrack mode the device is said to have 0055 (CasterManager
    /// c01b150, `device_monitor.py`; unconfirmed).
    PartOfIt,
    Other,
}

enum Found {
    Client(Client, ClientListener),
    Stream(Stream),
    Device(SoundCard),
    Node(Seen),
    Port(Port),
    Defaults(Defaults),
}

struct SoundCard {
    // Ends before what it listens to.
    _listener: DeviceListener,
    device: Device,
    /// `None` until it is known.
    hardware: Option<Hardware>,
    /// The outputs into which nothing is plugged, by their numbers there. `None` until
    /// they were read.
    unplugged: Option<HashSet<i32>>,
    /// What takes the place of `unplugged` once all of it was told, and what says so.
    reading: Option<(AsyncSeq, HashSet<i32>)>,
    /// Whether they changed while they were read.
    is_outdated: bool,
}

impl SoundCard {
    /// Reads what is plugged in. PipeWire does not tell all of it by itself.
    fn read_plugs(&mut self, core: &CoreRc) -> Result<(), String> {
        self.is_outdated = self.reading.is_some();
        if !self.is_outdated {
            self.device
                .enum_params(0, Some(ParamType::Route), 0, u32::MAX);
            let told = core.sync(0).map_err(|e| format!("PipeWire: {e}"))?;
            self.reading = Some((told, HashSet::new()));
        }
        Ok(())
    }
}

/// Where PipeWire keeps the default output and where streams were moved to.
///
/// While a client begins to read it, PipeWire tells the others nothing of what
/// changes in that moment, not even later (`impl->pending` in its
/// `module-metadata/metadata.c`). So it is read again after each new client.
struct Defaults {
    // Ends before what it listens to.
    _listener: MetadataListener,
    metadata: Metadata,
    global: GlobalObject<PropertiesBox>,
}

/// What `Defaults` says.
#[derive(Default)]
struct Known {
    chosen: Option<String>,
    used: Option<String>,
    moved: HashMap<u32, String>,
}

/// The sound of a program.
struct Stream {
    // Ends before what it listens to.
    _listener: NodeListener,
    _node: Node,
    client: Option<u32>,
    properties: Option<Properties>,
    is_playing: bool,
    /// `None` until enough is known.
    program: Option<Identity>,
}

struct Seen {
    name: String,
    /// The name for people.
    description: Option<String>,
    /// Its number, which is never used again.
    serial: Option<String>,
    is_output: bool,
    is_microphone: bool,
    /// The sound card it belongs to.
    device: Option<u32>,
    /// Which of the outputs of that sound card it is, if PipeWire says so.
    output: Option<i32>,
    /// How much the session manager likes it as the default output.
    priority: i32,
    /// What tells `CardVolume` and `Output`, for an output of a sound card. The listener ends
    /// before what it listens to.
    _heard: Option<(NodeListener, Node)>,
    soft_volume: f32,
    /// How a sound card is set in the settings of the system, once that is known.
    level: Option<Level>,
}

struct Port {
    node: u32,
    /// Whether sound comes out of it.
    is_source: bool,
    /// Its place among those of the node, such as left and right.
    place: u32,
}

#[derive(Clone, Copy)]
enum Half {
    Shown,
    Fader,
}

/// The two devices of a Virtual source. Programs play into the first one, and
/// others record from it before its volume counts. The second one is not shown to
/// anybody and passes the sound on, as loud as the first one is set.
struct Pair {
    /// Tells it from the others, also of the same Virtual source.
    number: u32,
    /// Its place in `Levels`. New devices of the same Virtual source keep it.
    slot: usize,
    source: VirtualSource,
    // End before what they listen to.
    _listeners: [NodeListener; 2],
    shown: Node,
    fader: Node,
    /// `None` until PipeWire has made them.
    shown_id: Option<u32>,
    fader_id: Option<u32>,
}

/// The device the stream mix passes through on its way to another sound card. Like
/// the fader of a Virtual source, it is shown to nobody.
struct MonitorFader {
    // Ends before what it listens to.
    _listener: NodeListener,
    node: Node,
    /// `None` until PipeWire has made it.
    id: Option<u32>,
    level: Level,
    /// The name of the sound card it plays on.
    card: Option<String>,
}

/// Devices that go, because the Virtual source was removed or has new ones.
struct Retired {
    pair: Pair,
    /// `None` until the new ones can take over.
    until: Option<Instant>,
}

/// A stream that is kept in the new device until the old one with the same name is gone.
struct Held {
    /// The number of the new device.
    device: String,
    /// What `Known::moved` said before.
    before: Option<String>,
}

pub struct Graph {
    // The listeners end before what they listen to, and all of it before the loop.
    _heard: (RegistryListener, CoreListener),
    /// Only while somebody watches.
    levels: Option<Levels>,
    links: HashMap<(u32, u32), Link>,
    defaults: Option<Defaults>,
    known: Known,
    /// Whether `known` is whole.
    is_known: bool,
    /// What takes the place of `known` once all of it was told, and what says so.
    reading: Option<(AsyncSeq, Known)>,
    read_again: Option<Instant>,
    /// What says that PipeWire has got the default output that was chosen here.
    choosing: Option<AsyncSeq>,
    devices: HashMap<u32, SoundCard>,
    /// The clients, and what is known about them.
    clients: HashMap<u32, (ClientListener, Client, Option<Properties>)>,
    streams: BTreeMap<u32, Stream>,
    pairs: Vec<Pair>,
    retired: Vec<Retired>,
    /// Streams that nobody chose a device for by its number.
    held: HashMap<u32, Held>,
    /// `None` while the Monitor is off.
    monitor: Option<MonitorFader>,
    /// How many pairs were made.
    made: u32,
    /// Where the wires of System lead.
    outlet: Outlet,
    /// The default output from before System, by its name.
    earlier: Option<String>,
    nodes: BTreeMap<u32, Seen>,
    ports: BTreeMap<u32, Port>,
    events: Events,
    registry: RegistryRc,
    core: CoreRc,
    context: ContextRc,
    place: Place,
    pub main: MainLoopRc,
}

/// What a connection to PipeWire needs in this process. One is enough for many
/// connections, one after the other.
pub struct Ground {
    context: ContextRc,
    main: MainLoopRc,
}

impl Ground {
    pub fn new() -> Result<Self, String> {
        let broken = |e: pipewire::Error| format!("PipeWire: {e}");
        pipewire::init();
        let main = MainLoopRc::new(None).map_err(broken)?;
        let context = ContextRc::new(&main, None).map_err(broken)?;
        Ok(Self { context, main })
    }

    /// The same for a process that ends with its connection. The end of the process cleans
    /// up: libpipewire 0.3.65 waits for its own thread when it does, and sometimes does so
    /// forever (2 of 40000 starts without a PipeWire).
    pub fn for_good() -> Result<ManuallyDrop<Self>, String> {
        Self::new().map(ManuallyDrop::new)
    }
}

fn connect(context: &ContextRc, place: &Place) -> Option<CoreRc> {
    let properties = Some(properties! {
        *keys::APP_NAME => "oxicaster",
        // Without it, a Flatpak may make no devices and move no programs.
        *keys::MEDIA_CATEGORY => "Manager",
    });
    match place {
        Place::User => context.connect_rc(properties).ok(),
        // Never by name: the environment could put that of the user in its place.
        Place::Private(socket) => UnixStream::connect(socket)
            .ok()
            .and_then(|stream| context.connect_fd_rc(stream.into(), properties).ok()),
    }
}

impl Graph {
    pub fn open(ground: &Ground, place: &Place) -> Result<Self, String> {
        let broken = |e: pipewire::Error| format!("PipeWire: {e}");
        let context = ground.context.clone();
        let main = ground.main.clone();
        let core = connect(&context, place).ok_or("PipeWire does not answer")?;
        let events = Events::default();
        let (ended, done) = (events.clone(), events.clone());
        let core_listener = core
            .add_listener_local()
            .done(move |_, seq| done.borrow_mut().push_back(Event::Done(seq)))
            .error(move |id, _, code, message| {
                let error = io::Error::from_raw_os_error(-code).kind();
                // The others are about single objects that are gone already.
                if id == CORE && matches!(error, ErrorKind::BrokenPipe | ErrorKind::ConnectionReset)
                {
                    let ended_with = Event::Ended(message.to_owned());
                    ended.borrow_mut().push_back(ended_with);
                }
            })
            .register();
        let registry = core.get_registry_rc().map_err(broken)?;
        let (appeared, gone) = (events.clone(), events.clone());
        let bound = registry.clone();
        let registry_listener = registry
            .add_listener_local()
            .global(move |global| {
                if let Some(found) = find(&bound, global, &appeared) {
                    let event = Event::Appeared(global.id, found);
                    appeared.borrow_mut().push_back(event);
                }
            })
            .global_remove(move |id| gone.borrow_mut().push_back(Event::Gone(id)))
            .register();
        Ok(Self {
            _heard: (registry_listener, core_listener),
            levels: None,
            links: HashMap::new(),
            defaults: None,
            known: Known::default(),
            is_known: false,
            reading: None,
            read_again: None,
            choosing: None,
            devices: HashMap::new(),
            clients: HashMap::new(),
            streams: BTreeMap::new(),
            made: 0,
            pairs: Vec::new(),
            retired: Vec::new(),
            held: HashMap::new(),
            monitor: None,
            outlet: Outlet::default(),
            earlier: None,
            nodes: BTreeMap::new(),
            ports: BTreeMap::new(),
            events,
            registry,
            core,
            context,
            place: place.clone(),
            main,
        })
    }

    /// Lets PipeWire tell what is new, for at most this long, and wires what can
    /// be wired. An error means that the connection is gone.
    pub fn turn(&mut self, timeout: Option<Duration>) -> Result<(), String> {
        // PipeWire counts whole milliseconds: less than one would be no wait at all.
        let whole =
            |time: Duration| Duration::from_millis(time.as_nanos().div_ceil(1_000_000) as u64);
        let timeout = timeout.map_or(Timeout::Infinite, |time| Timeout::Finite(whole(time)));
        self.main.loop_().iterate(timeout);
        loop {
            // Not held while an event is handled: that may tell the next one.
            let event = self.events.borrow_mut().pop_front();
            match event {
                Some(event) => self.take(event)?,
                None => break,
            }
        }
        if self.read_again.is_some_and(|at| at <= Instant::now()) {
            self.read_again()?;
        }
        self.wire();
        self.retire();
        self.recognize();
        let streamer = self.streamer().and_then(|id| self.nodes.get(&id));
        let volume = streamer.map_or(1.0, |streamer| streamer.soft_volume);
        if let Some(levels) = &mut self.levels {
            levels.turn(volume);
        }
        Ok(())
    }

    /// When `turn` has to come at the latest.
    pub fn wants_turn(&self) -> Option<Instant> {
        let retired = self.retired.iter().filter_map(|old| old.until);
        retired
            .chain(self.levels.as_ref().map(Levels::next))
            .chain(self.read_again)
            .min()
    }

    /// Whether `defaults` is being read.
    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }

    /// Begins to read `defaults` anew: something may have been missed.
    pub fn read_again(&mut self) -> Result<(), String> {
        self.read_again = None;
        let Some(old) = self.defaults.take() else {
            return Ok(());
        };
        let new = read_defaults(&self.registry, old.global, &self.events);
        self.listen_to(new.ok_or("PipeWire does not tell the default output")?)
    }

    fn listen_to(&mut self, defaults: Defaults) -> Result<(), String> {
        self.defaults = Some(defaults);
        let told = self.core.sync(0).map_err(|e| format!("PipeWire: {e}"))?;
        self.reading = Some((told, Known::default()));
        Ok(())
    }

    /// Takes something new that `defaults` says, or what is sent there from here.
    fn learn(&mut self, change: impl Fn(&mut Known)) {
        change(&mut self.known);
        if let Some((_, known)) = &mut self.reading {
            change(known);
        }
    }

    /// Sends where a stream shall play: the serial number of a device, or no choice.
    fn send_target(&mut self, stream: u32, serial: Option<String>) {
        if let Some(defaults) = &self.defaults {
            let kind = serial.as_ref().map(|_| "Spa:Id");
            let metadata = &defaults.metadata;
            metadata.set_property(stream, MOVED, kind, serial.as_deref());
            self.learn(|known| known.set_target(stream, serial.clone()));
        }
    }

    /// Measures from now on, or no longer.
    pub fn watch(&mut self, is_watched: bool) {
        if !is_watched {
            self.levels = None;
        } else if self.levels.is_none() {
            // Without it, the levels are missing, and the sound goes on.
            let core = connect(&self.context, &self.place);
            self.levels = core.and_then(|core| Levels::new(core).ok());
        }
    }

    /// What it sounds like now.
    pub fn sound(&self) -> Sound {
        let Some(levels) = &self.levels else {
            return Sound::default();
        };
        let is_wired = |fader: Option<u32>| {
            let is_from = |id: &u32| {
                let port = self.ports.get(id);
                port.is_some_and(|port| Some(port.node) == fader)
            };
            let is_to = |id: &u32| {
                let port = self.ports.get(id);
                port.is_some_and(|port| port.node == levels.id())
            };
            let wires = self.links.keys();
            wires
                .filter(|(from, to)| is_from(from) && is_to(to))
                .count()
                == SIDES
        };
        // Adding 0 leaves no -0.
        let level = |slot| levels.now(slot).round() + 0.0;
        let sources = self.pairs.iter();
        let sources = sources.map(|pair| (pair.source.key.as_str(), pair.fader_id, pair.slot));
        let monitor = self.monitor.iter();
        let monitor = monitor.map(|monitor| (MONITOR, monitor.id, levels::MONITOR));
        Sound {
            levels: sources
                .chain(monitor)
                .filter(|(_, fader, _)| is_wired(*fader))
                .map(|(key, _, slot)| (key.to_owned(), level(slot)))
                .collect(),
            is_too_loud: levels.is_too_loud(),
        }
    }

    /// Lets new devices take over from the old ones, and removes those.
    fn retire(&mut self) {
        let has_outlet = self.playback().is_some();
        let mut moves = Vec::new();
        for old in self.retired.iter_mut().filter(|old| old.until.is_none()) {
            let key = &old.pair.source.key;
            let new = self.pairs.iter().find(|pair| pair.source.key == *key);
            let is_wired = |pair: &Pair| {
                let is_out = |node: Option<u32>| {
                    self.links.keys().any(|(from, _)| {
                        let port = self.ports.get(from);
                        port.is_some_and(|port| Some(port.node) == node)
                    })
                };
                is_out(pair.shown_id) && (is_out(pair.fader_id) || !has_outlet)
            };
            // It may have been removed meanwhile.
            if new.is_none_or(is_wired) {
                old.until = Some(Instant::now() + OVERLAP);
                moves.extend(new.map(|new| (key.clone(), old.pair.shown_id, new.shown_id)));
            }
        }
        for (key, from, to) in moves {
            self.redirect(&key, from, to);
        }
        let now = Instant::now();
        self.retired
            .retain(|old| old.until.is_none_or(|until| now < until));
        if self.retired.is_empty() {
            for (id, held) in std::mem::take(&mut self.held) {
                // The user may have moved it meanwhile.
                if self.known.moved.get(&id) == Some(&held.device) {
                    self.send_target(id, held.before);
                }
            }
        }
    }

    /// Moves everything that shall play into or record from the old device of a Virtual
    /// source to the new one.
    fn redirect(&mut self, key: &str, from: Option<u32>, to: Option<u32>) {
        let serial = |id: Option<u32>| self.nodes.get(&id?)?.serial.clone();
        let (Some(from), Some(to)) = (serial(from), serial(to)) else {
            return;
        };
        let asks = |stream: &Stream| {
            let properties = stream.properties.as_ref();
            properties.is_some_and(|own| ASKED.iter().any(|key| own.get(key) == Some(&from)))
        };
        let all_moved = &self.known.moved;
        let moved = all_moved
            .iter()
            .filter(|(id, target)| **target == from && !self.held.contains_key(id));
        let asking = self
            .streams
            .iter()
            .filter(|(id, stream)| !all_moved.contains_key(id) && asks(stream));
        let ids: Vec<_> = moved
            .map(|(id, _)| *id)
            .chain(asking.map(|(id, _)| *id))
            .collect();
        // The others are there because of its name, which both devices have.
        let is_default = key == SYSTEM && self.is_used();
        let named: Vec<_> = self
            .streams
            .keys()
            .copied()
            .filter(|id| !ids.contains(id))
            .filter(|id| match self.target(*id) {
                Target::Source(place) => place == key,
                Target::Default => is_default,
                Target::Elsewhere(_) => false,
            })
            .collect();
        for id in named {
            let before = match self.held.remove(&id) {
                Some(held) => held.before,
                None => self.known.moved.get(&id).cloned(),
            };
            let device = to.clone();
            self.held.insert(id, Held { device, before });
            self.send_target(id, Some(to.clone()));
        }
        for id in ids {
            self.send_target(id, Some(to.clone()));
        }
    }

    /// Finds out which programs the new streams belong to.
    fn recognize(&mut self) {
        for stream in self.streams.values_mut() {
            let (None, Some(own)) = (&stream.program, &stream.properties) else {
                continue;
            };
            let client = stream.client.and_then(|id| self.clients.get(&id));
            let client = match client {
                // It tells in a moment.
                Some((_, _, None)) => continue,
                Some((_, _, client)) => client.as_ref(),
                None => None,
            };
            stream.program = identify(|key| {
                let found = own.get(key).or_else(|| client?.get(key));
                found.map(String::as_str)
            });
        }
    }

    fn take(&mut self, event: Event) -> Result<(), String> {
        match event {
            Event::Appeared(id, Found::Device(card)) => {
                self.devices.insert(id, card);
            }
            Event::Appeared(id, Found::Client(client, listener)) => {
                self.clients.insert(id, (listener, client, None));
                self.read_again
                    .get_or_insert_with(|| Instant::now() + READ_AGAIN);
            }
            Event::Client(id, properties) => {
                if let Some((_, _, known)) = self.clients.get_mut(&id) {
                    *known = Some(properties);
                }
            }
            Event::Appeared(id, Found::Stream(stream)) => {
                self.streams.insert(id, stream);
            }
            Event::Stream(id, properties, is_playing) => {
                if let Some(stream) = self.streams.get_mut(&id) {
                    stream.is_playing = is_playing;
                    if properties.is_some() {
                        stream.properties = properties;
                    }
                }
            }
            Event::Moved(id, target) => {
                self.learn(|known| known.set_target(id, target.clone()));
            }
            Event::Appeared(id, Found::Node(node)) => {
                self.nodes.insert(id, node);
            }
            Event::Appeared(id, Found::Port(port)) => {
                self.ports.insert(id, port);
            }
            Event::Appeared(_, Found::Defaults(defaults)) => self.listen_to(defaults)?,
            Event::Done(seq) => {
                if let Some((_, known)) = self.reading.take_if(|(told, _)| *told == seq) {
                    self.known = known;
                    self.is_known = true;
                }
                self.choosing.take_if(|choosing| *choosing == seq);
                for card in self.devices.values_mut() {
                    if let Some((_, unplugged)) = card.reading.take_if(|(told, _)| *told == seq) {
                        card.unplugged = Some(unplugged);
                        if card.is_outdated {
                            card.read_plugs(&self.core)?;
                        }
                    }
                }
            }
            Event::Card(id, hardware) => {
                if let Some(card) = self.devices.get_mut(&id) {
                    card.hardware = Some(hardware);
                }
            }
            Event::Plugs(id) => {
                if let Some(card) = self.devices.get_mut(&id) {
                    card.read_plugs(&self.core)?;
                }
            }
            Event::Unplugged(id, output) => {
                let card = self.devices.get_mut(&id);
                if let Some((_, unplugged)) = card.and_then(|card| card.reading.as_mut()) {
                    unplugged.insert(output);
                }
            }
            Event::Output(id, output) => {
                if let Some(node) = self.nodes.get_mut(&id) {
                    node.output = Some(output);
                }
            }
            Event::MonitorMade(id) => {
                if let Some(monitor) = &mut self.monitor {
                    monitor.id = Some(id);
                }
            }
            Event::Gone(id) => {
                self.clients.remove(&id);
                self.streams.remove(&id);
                self.held.remove(&id);
                self.learn(|known| known.set_target(id, None));
                self.devices.remove(&id);
                self.nodes.remove(&id);
                self.ports.remove(&id);
                let gone = self.defaults.take_if(|defaults| defaults.global.id == id);
                if gone.is_some() {
                    self.known.moved.clear();
                    self.is_known = false;
                    self.reading = None;
                }
            }
            Event::Default { key, name } => match key.as_str() {
                CHOSEN => self.learn(|known| known.chosen = name.clone()),
                USED => self.learn(|known| known.used = name.clone()),
                _ => {}
            },
            Event::Made(number, half, id) => {
                let retired = self.retired.iter_mut().map(|old| &mut old.pair);
                let mut pairs = self.pairs.iter_mut().chain(retired);
                if let Some(pair) = pairs.find(|pair| pair.number == number) {
                    match half {
                        Half::Shown => pair.shown_id = Some(id),
                        Half::Fader => pair.fader_id = Some(id),
                    }
                }
            }
            Event::Volume(number, volume, is_muted) => {
                let found = self.pairs.iter_mut().find(|pair| pair.number == number);
                let Some(pair) = found else { return Ok(()) };
                let level = &mut pair.source.level;
                if let Some(volume) = volume {
                    level.position = f64::from(volume).cbrt();
                }
                if let Some(is_muted) = is_muted {
                    level.is_muted = is_muted;
                }
                if level.position > 1.0 {
                    // Nothing is amplified, whatever the desktop allows.
                    level.position = 1.0;
                    send_level(&pair.shown, *level);
                }
                // Only here, so that both go through the same levels in the same order.
                send_level(&pair.fader, *level);
            }
            Event::CardVolume(id, soft_volume, level) => {
                if let Some(node) = self.nodes.get_mut(&id) {
                    node.soft_volume = soft_volume.unwrap_or(node.soft_volume);
                    node.level = level.or(node.level);
                }
            }
            Event::Ended(why) => return Err(format!("PipeWire is gone: {why}")),
        }
        Ok(())
    }

    /// The ports of a node in one direction, in their order.
    fn ports(&self, node: u32, is_source: bool) -> Vec<u32> {
        let mut ports: Vec<_> = self
            .ports
            .iter()
            .filter(|(_, port)| port.node == node && port.is_source == is_source)
            .map(|(id, port)| (port.place, *id))
            .collect();
        ports.sort_unstable();
        ports.into_iter().map(|(_, id)| id).collect()
    }

    fn hardware(&self, node: &Seen) -> Option<Hardware> {
        self.devices.get(&node.device?)?.hardware
    }

    /// The playback device of the Streamer X.
    fn streamer(&self) -> Option<u32> {
        self.of_streamer_x(|node| node.is_output)
    }

    /// The microphone that is the stream mix.
    fn stream_mix(&self) -> Option<u32> {
        self.of_streamer_x(|node| node.is_microphone)
    }

    fn of_streamer_x(&self, is_it: impl Fn(&Seen) -> bool) -> Option<u32> {
        let is_there = |node| self.hardware(node) == Some(Hardware::StreamerX) && is_it(node);
        let found = self.nodes.iter().find(|(_, node)| is_there(node));
        found.map(|(id, _)| *id)
    }

    /// What the Virtual sources play into: the Streamer X, or another sound card while it
    /// is gone.
    fn playback(&self) -> Option<u32> {
        // While it comes back, its ports are missing for a moment.
        let streamer = self
            .streamer()
            .filter(|id| !self.ports(*id, false).is_empty());
        streamer.or_else(|| self.stand_in())
    }

    /// The sound card that stands in for the Streamer X: the one the user chose as the
    /// default output, or else the one the session manager would take.
    fn stand_in(&self) -> Option<u32> {
        let is_known = |card: &SoundCard| {
            card.hardware.is_some() && (card.unplugged.is_some() || card.reading.is_none())
        };
        // Before that, the Streamer X may be there already.
        if !self.is_known || !self.devices.values().all(is_known) {
            return None;
        }
        self.outputs()
            .filter(|(id, node)| self.is_plugged(node) && !self.ports(*id, false).is_empty())
            .max_by_key(|(id, node)| {
                let is = |name: &Option<String>| name.as_ref() == Some(&node.name);
                (
                    is(&self.known.chosen),
                    is(&self.earlier),
                    node.priority,
                    Reverse(*id),
                )
            })
            .map(|(id, _)| id)
    }

    /// Whether something can be heard there: not at an HDMI output without a screen.
    fn is_plugged(&self, node: &Seen) -> bool {
        let card = node.device.and_then(|id| self.devices.get(&id));
        let unplugged = card.and_then(|card| card.unplugged.as_ref());
        let output = unplugged.zip(node.output);
        output.is_none_or(|(unplugged, output)| !unplugged.contains(&output))
    }

    /// Takes the name of the default output from before System.
    pub fn set_earlier(&mut self, name: Option<&String>) {
        if self.earlier.as_ref() != name {
            self.earlier = name.cloned();
        }
    }

    /// The outputs of the other sound cards. The Streamer X would be a loop for the
    /// Monitor, and so could be every output that is no sound card, because it plays on
    /// elsewhere.
    fn outputs(&self) -> impl Iterator<Item = (u32, &Seen)> {
        self.nodes
            .iter()
            .filter(|(_, node)| node.is_output && self.hardware(node) == Some(Hardware::Other))
            .map(|(id, node)| (*id, node))
    }

    /// The sound cards the Monitor can play on, by name.
    pub fn cards(&self) -> Vec<Card> {
        let mut cards: Vec<_> = self
            .outputs()
            .map(|(_, node)| Card {
                key: node.name.clone(),
                name: node.shown_name().to_owned(),
            })
            .collect();
        cards.sort_by_cached_key(|card| (card.name.to_lowercase(), card.key.clone()));
        cards
    }

    /// The chosen sound card of the Monitor, while that is on.
    fn monitor_card(&self) -> Option<(u32, &Seen)> {
        let name = self.monitor.as_ref()?.card.as_ref()?;
        self.outputs().find(|(_, node)| node.name == *name)
    }

    /// How the sound card of the Monitor is set itself.
    pub fn card_level(&self) -> Option<Level> {
        self.monitor_card()?.1.level
    }

    /// The ports the Monitor takes the stream mix from, and those it plays into.
    fn ends(&self) -> (Vec<u32>, Vec<u32>) {
        let ports = |node: Option<u32>, is_source| {
            node.map_or_else(Vec::new, |node| self.ports(node, is_source))
        };
        (
            ports(self.stream_mix(), true),
            ports(self.monitor_card().map(|(id, _)| id), false),
        )
    }

    /// What the Monitor waits for while it is on.
    pub fn missing(&self) -> Option<Missing> {
        self.monitor.as_ref()?;
        match self.ends() {
            (_, card) if card.is_empty() => Some(Missing::Card),
            (mix, _) if mix.is_empty() => Some(Missing::StreamerX),
            _ => None,
        }
    }

    /// Turns the Monitor on or off and gives it its volume and its sound card.
    pub fn set_monitor(&mut self, wanted: &Monitor) -> Result<(), String> {
        if !wanted.is_on {
            self.monitor = None;
            return Ok(());
        }
        let card = wanted.card.as_ref().map(|card| &card.key);
        match &mut self.monitor {
            Some(monitor) => {
                if monitor.level != wanted.level {
                    monitor.level = wanted.level;
                    send_level(&monitor.node, wanted.level);
                }
                if monitor.card.as_ref() != card {
                    monitor.card = card.cloned();
                }
            }
            None => {
                let name = device_name(MONITOR);
                let (node, listener) =
                    make_fader(&self.core, &name, wanted.level, &self.events, |id| {
                        Event::MonitorMade(id)
                    })
                    .map_err(|e| format!("PipeWire: {e}"))?;
                self.monitor = Some(MonitorFader {
                    _listener: listener,
                    node,
                    id: None,
                    level: wanted.level,
                    card: card.cloned(),
                });
            }
        }
        Ok(())
    }

    /// The wires from a fader into the ports of a sound card: both sides into one that has
    /// only one.
    fn wires_to_card(
        &self,
        fader: u32,
        card: Vec<u32>,
    ) -> impl Iterator<Item = (u32, u32)> + use<> {
        let sides = self.ports(fader, true).into_iter();
        sides.zip(card.into_iter().cycle()).take(SIDES)
    }

    /// Wires the virtual devices to the Streamer X, also when that is back, and to
    /// another sound card meanwhile.
    fn wire(&mut self) {
        let playback = self.playback();
        let mut wanted = Vec::new();
        let mut arrives = false;
        let retired = self.retired.iter().map(|old| &old.pair);
        for pair in self.pairs.iter().chain(retired) {
            let before = wanted.len();
            if let (Some(shown), Some(fader)) = (pair.shown_id, pair.fader_id) {
                let to_fader = self.ports(fader, false);
                wanted.extend(
                    self.ports(shown, true)
                        .into_iter()
                        .zip(to_fader)
                        .take(SIDES),
                );
                if let Some(playback) = playback {
                    wanted.extend(self.wires_to_card(fader, self.ports(playback, false)));
                }
            }
            // To the fader and from there, for each side.
            let is_whole = wanted.len() - before == 2 * SIDES;
            arrives |= is_whole && pair.source.key == SYSTEM;
            if let (Some(levels), Some(fader)) = (&self.levels, pair.fader_id) {
                let to = self.ports(levels.id(), false);
                let to = to.into_iter().skip(pair.slot * SIDES);
                wanted.extend(self.ports(fader, true).into_iter().zip(to).take(SIDES));
            }
        }
        if let Some(fader) = self.monitor.as_ref().and_then(|monitor| monitor.id) {
            let (mix, card) = self.ends();
            // Without a sound card, nothing is recorded either.
            if !mix.is_empty() && !card.is_empty() {
                wanted.extend(mix.into_iter().zip(self.ports(fader, false)).take(SIDES));
                wanted.extend(self.wires_to_card(fader, card));
                if let Some(levels) = &self.levels {
                    let to = self.ports(levels.id(), false);
                    let to = to.into_iter().skip(levels::MONITOR * SIDES);
                    wanted.extend(self.ports(fader, true).into_iter().zip(to).take(SIDES));
                }
            }
        }
        self.links.retain(|wire, _| wanted.contains(wire));
        for (from, to) in wanted {
            if self.links.contains_key(&(from, to)) {
                continue;
            }
            let node = self.ports.get(&to).map(|port| port.node);
            let is_measuring = node.is_some() && node == self.levels.as_ref().map(Levels::id);
            let link = self.core.create_object::<Link>(
                "link-factory",
                &properties! {
                    *keys::LINK_OUTPUT_PORT => from.to_string(),
                    *keys::LINK_INPUT_PORT => to.to_string(),
                    // Measuring keeps nothing awake that could rest.
                    *keys::LINK_PASSIVE => is_measuring.to_string(),
                },
            );
            if let Ok(link) = link {
                self.links.insert((from, to), link);
            }
        }
        let card = playback
            .filter(|_| arrives)
            .and_then(|id| self.nodes.get(&id));
        self.outlet = match card {
            None => Outlet::Nowhere,
            Some(card) if self.hardware(card) == Some(Hardware::StreamerX) => Outlet::StreamerX,
            Some(card) => Outlet::Card(card.shown_name().to_owned()),
        };
    }

    /// Where the sound of the Virtual sources comes out.
    pub fn outlet(&self) -> &Outlet {
        &self.outlet
    }

    pub fn sources(&self) -> impl Iterator<Item = &VirtualSource> {
        self.pairs.iter().map(|pair| &pair.source)
    }

    /// The streams whose program is known, and whether they play.
    pub fn streams(&self) -> impl Iterator<Item = (u32, &Identity, bool)> {
        self.streams
            .iter()
            .filter_map(|(id, stream)| Some((*id, stream.program.as_ref()?, stream.is_playing)))
    }

    /// Whether something else than the program itself chose its target.
    pub fn is_moved(&self, stream: u32) -> bool {
        self.known.moved.contains_key(&stream)
    }

    /// Where a stream shall play. A device that is gone counts as no choice.
    pub fn target(&self, stream: u32) -> Target {
        let asked = || {
            let properties = self.streams.get(&stream)?.properties.as_ref()?;
            ASKED.iter().find_map(|key| properties.get(key))
        };
        let mut moved = self.known.moved.get(&stream);
        if let Some(held) = self.held.get(&stream)
            && moved == Some(&held.device)
        {
            // Only for the moment, and no choice.
            moved = held.before.as_ref();
        }
        let Some(target) = moved.or_else(asked) else {
            return Target::Default;
        };
        let found = self.nodes.values().find(|node| {
            node.is_output && (node.serial.as_ref() == Some(target) || node.name == *target)
        });
        let Some(node) = found else {
            return Target::Default;
        };
        let source = self
            .sources()
            .find(|source| device_name(&source.key) == node.name);
        match source {
            Some(source) => Target::Source(source.key.clone()),
            // Of a Virtual source that was removed: it is gone in a moment.
            None if node.name.starts_with(OURS) => Target::Default,
            None => Target::Elsewhere(node.name.clone()),
        }
    }

    /// Moves a stream.
    pub fn aim(&mut self, stream: u32, to: &Target) {
        let device = match to {
            Target::Default => return self.send_target(stream, None),
            Target::Source(key) => {
                // The old device until the new one is there.
                let retired = self.retired.iter().map(|old| &old.pair);
                let mut pairs = self.pairs.iter().chain(retired);
                pairs.find_map(|pair| {
                    let id = pair.shown_id.filter(|_| pair.source.key == *key)?;
                    self.nodes.get(&id)
                })
            }
            Target::Elsewhere(name) => self
                .nodes
                .values()
                .find(|node| node.is_output && node.name == *name),
        };
        if let Some(serial) = device.and_then(|node| node.serial.clone()) {
            self.send_target(stream, Some(serial));
        }
    }

    /// Changes the level of a Virtual source. PipeWire tells the new one.
    pub fn change_level(&mut self, key: &str, change: impl FnOnce(&mut Level)) {
        if let Some(pair) = self.pairs.iter_mut().find(|pair| pair.source.key == key) {
            change(&mut pair.source.level);
            send_level(&pair.shown, pair.source.level);
        }
    }

    /// Gives a Virtual source another name. PipeWire names a device only when it
    /// makes it, so there is a new one, and the sound moves over.
    pub fn rename(&mut self, key: &str, name: String) -> Result<(), String> {
        let found = self.pairs.iter().position(|pair| pair.source.key == key);
        let Some(at) = found.filter(|at| self.pairs[*at].source.name != name) else {
            return Ok(());
        };
        let source = VirtualSource {
            name,
            ..self.pairs[at].source.clone()
        };
        let new = self.make(self.pairs[at].slot, source)?;
        let pair = std::mem::replace(&mut self.pairs[at], new);
        self.retired.push(Retired { pair, until: None });
        Ok(())
    }

    pub fn change_icon(&mut self, key: &str, icon: Icon) {
        if let Some(pair) = self.pairs.iter_mut().find(|pair| pair.source.key == key) {
            pair.source.icon = icon;
        }
    }

    /// Makes the devices of all Virtual sources.
    pub fn turn_on(&mut self, sources: &[VirtualSource]) -> Result<(), String> {
        for (slot, source) in sources.iter().enumerate() {
            let pair = self.make(slot, source.clone())?;
            self.pairs.push(pair);
        }
        Ok(())
    }

    /// Takes away the devices of all Virtual sources. The programs move to the default
    /// output first: the session manager pauses a media player whose device goes away.
    pub fn turn_off(&mut self) -> Result<(), String> {
        self.held.clear();
        let end = Instant::now() + OVERLAP;
        while Instant::now() < end {
            let ids = self.streams.keys().copied();
            let inside = ids.filter(|id| matches!(self.target(*id), Target::Source(_)));
            for id in inside.collect::<Vec<_>>() {
                self.send_target(id, Some(NO_CHOICE.into()));
            }
            self.turn(Some(end.saturating_duration_since(Instant::now())))?;
        }
        self.pairs.clear();
        self.retired.clear();
        Ok(())
    }

    /// Adds a Virtual source before System, which stays the last.
    pub fn add(&mut self, source: VirtualSource) -> Result<(), String> {
        let is_free = |slot: &usize| self.pairs.iter().all(|pair| pair.slot != *slot);
        let slot = (0..).find(is_free).unwrap_or(MOST);
        let new = self.make(slot, source)?;
        let system = self.pairs.iter().position(|p| p.source.key == SYSTEM);
        self.pairs.insert(system.unwrap_or(self.pairs.len()), new);
        Ok(())
    }

    pub fn remove(&mut self, key: &str) {
        if let Some(at) = self.pairs.iter().position(|pair| pair.source.key == key) {
            let pair = self.pairs.remove(at);
            let until = Some(Instant::now() + OVERLAP);
            self.retired.push(Retired { pair, until });
        }
    }

    fn make(&mut self, slot: usize, source: VirtualSource) -> Result<Pair, String> {
        self.made += 1;
        make(&self.core, self.made, slot, source, &self.events)
            .map_err(|e| format!("PipeWire: {e}"))
    }

    /// Whether the default output can be read and set.
    pub fn knows_default(&self) -> bool {
        self.is_known
    }

    /// The default output the user chose. `None` without a choice.
    pub fn chosen(&self) -> Option<&str> {
        self.known.chosen.as_deref()
    }

    /// Whether System is the chosen default output.
    pub fn is_chosen(&self) -> bool {
        self.known.chosen.as_ref() == Some(&device_name(SYSTEM))
    }

    /// Whether System is the default output in use.
    pub fn is_used(&self) -> bool {
        self.known.used.as_ref() == Some(&device_name(SYSTEM))
    }

    /// Makes System the default output.
    pub fn choose_system(&mut self) {
        self.choose(Some(device_name(SYSTEM)));
    }

    /// Chooses a default output by name, or none.
    pub fn choose(&mut self, name: Option<String>) {
        if let Some(defaults) = &self.defaults {
            let value = name
                .as_ref()
                .map(|name| serde_json::json!({ "name": name }).to_string());
            let kind = value.as_ref().map(|_| "Spa:String:JSON");
            let metadata = &defaults.metadata;
            metadata.set_property(CORE, CHOSEN, kind, value.as_deref());
            self.learn(|known| known.chosen = name.clone());
            // Fails only when the connection is gone.
            self.choosing = self.core.sync(0).ok();
        }
    }

    /// Whether PipeWire has not got the last choice yet.
    pub fn is_choosing(&self) -> bool {
        self.choosing.is_some()
    }
}

impl Seen {
    /// The name for people.
    fn shown_name(&self) -> &str {
        self.description.as_ref().unwrap_or(&self.name)
    }
}

impl Known {
    fn set_target(&mut self, stream: u32, target: Option<String>) {
        match target {
            Some(target) => self.moved.insert(stream, target),
            None => self.moved.remove(&stream),
        };
    }
}

/// What the name of the second device of a Virtual source ends with.
const FADER: &str = ".fader";

/// Makes the devices of a Virtual source, at its level.
fn make(
    core: &CoreRc,
    number: u32,
    slot: usize,
    source: VirtualSource,
    events: &Events,
) -> Result<Pair, pipewire::Error> {
    let name = device_name(&source.key);
    let shown: Node = core.create_object(
        "adapter",
        &properties! {
            *keys::FACTORY_NAME => "support.null-audio-sink",
            *keys::NODE_NAME => name.as_str(),
            *keys::NODE_DESCRIPTION => source.name.as_str(),
            *keys::MEDIA_CLASS => "Audio/Sink",
            "audio.position" => "FL,FR",
            // Recordings are before the volume and mute.
            "monitor.channel-volumes" => "false",
            // Or the session manager sets the volume it remembers, or 100 %.
            "state.restore-props" => "false",
        },
    )?;
    let (fader, fader_listener) = make_fader(
        core,
        &format!("{name}{FADER}"),
        source.level,
        events,
        move |id| Event::Made(number, Half::Fader, id),
    )?;
    let (volume, shown_made) = (events.clone(), events.clone());
    let shown_listener = shown
        .add_listener_local()
        .info(move |info| {
            let event = Event::Made(number, Half::Shown, info.id());
            shown_made.borrow_mut().push_back(event);
        })
        .param(move |_, _, _, _, pod| {
            if let Some(properties) = pod.and_then(read) {
                let level = loudest_side(&properties, spa::SPA_PROP_channelVolumes);
                let is_muted = read_switch(&properties, spa::SPA_PROP_mute);
                let event = Event::Volume(number, level, is_muted);
                volume.borrow_mut().push_back(event);
            }
        })
        .register();
    send_level(&shown, source.level);
    shown.subscribe_params(&[ParamType::Props]);
    Ok(Pair {
        number,
        slot,
        source,
        _listeners: [shown_listener, fader_listener],
        shown,
        fader,
        shown_id: None,
        fader_id: None,
    })
}

/// Makes a device that passes sound on at a level and is shown to nobody. `made`
/// tells its id.
fn make_fader(
    core: &CoreRc,
    name: &str,
    level: Level,
    events: &Events,
    made: impl Fn(u32) -> Event + 'static,
) -> Result<(Node, NodeListener), pipewire::Error> {
    let fader: Node = core.create_object(
        "adapter",
        &properties! {
            *keys::FACTORY_NAME => "support.null-audio-sink",
            *keys::NODE_NAME => name,
            // PipeWire would make it a normal output. With a class that nobody
            // knows, the session manager and the desktops leave it alone.
            *keys::MEDIA_CLASS => "oxicaster/Fader",
            "audio.channels" => SIDES.to_string(),
            "audio.position" => "FL,FR",
            "monitor.channel-volumes" => "true",
        },
    )?;
    let events = events.clone();
    let listener = fader
        .add_listener_local()
        .info(move |info| events.borrow_mut().push_back(made(info.id())))
        .register();
    ask_for_ports(&fader);
    send_level(&fader, level);
    Ok((fader, listener))
}

/// Gives a device a port for each side, and one to hear it again after its volume. For
/// others the session manager does this. The property `adapter.auto-port-config` would do
/// the same, but not in PipeWire 1.4.2.
fn ask_for_ports(node: &Node) {
    let id = |id| Value::Id(Id(id));
    let sides = vec![Id(spa::SPA_AUDIO_CHANNEL_FL), Id(spa::SPA_AUDIO_CHANNEL_FR)];
    let format = [
        (spa::SPA_FORMAT_mediaType, id(spa::SPA_MEDIA_TYPE_audio)),
        (spa::SPA_FORMAT_mediaSubtype, id(spa::SPA_MEDIA_SUBTYPE_raw)),
        (spa::SPA_FORMAT_AUDIO_format, id(spa::SPA_AUDIO_FORMAT_F32P)),
        // Any will do: it is not kept, but PipeWire 1.4 refuses a format without one.
        (spa::SPA_FORMAT_AUDIO_rate, Value::Int(48_000)),
        (spa::SPA_FORMAT_AUDIO_channels, Value::Int(SIDES as i32)),
        (
            spa::SPA_FORMAT_AUDIO_position,
            Value::ValueArray(ValueArray::Id(sides)),
        ),
    ];
    let format = Value::Object(Object {
        type_: spa::SPA_TYPE_OBJECT_Format,
        id: spa::SPA_PARAM_Format,
        properties: format.map(|(key, value)| Property::new(key, value)).into(),
    });
    let ports = [
        (
            spa::SPA_PARAM_PORT_CONFIG_direction,
            id(spa::SPA_DIRECTION_INPUT),
        ),
        (
            spa::SPA_PARAM_PORT_CONFIG_mode,
            id(spa::SPA_PARAM_PORT_CONFIG_MODE_dsp),
        ),
        (spa::SPA_PARAM_PORT_CONFIG_monitor, Value::Bool(true)),
        (spa::SPA_PARAM_PORT_CONFIG_format, format),
    ];
    let ports = Object {
        type_: spa::SPA_TYPE_OBJECT_ParamPortConfig,
        id: spa::SPA_PARAM_PortConfig,
        properties: ports.map(|(key, value)| Property::new(key, value)).into(),
    };
    set(node, ParamType::PortConfig, ports);
}

/// Sets the volume and mute of a device.
fn send_level(node: &Node, level: Level) {
    // The scale of the volume controls of the desktops.
    let volume = level.position.clamp(0.0, 1.0).powi(3) as f32;
    let properties = vec![
        Property::new(
            spa::SPA_PROP_channelVolumes,
            Value::ValueArray(ValueArray::Float(vec![volume; SIDES])),
        ),
        Property::new(spa::SPA_PROP_mute, Value::Bool(level.is_muted)),
    ];
    let object = Object {
        type_: spa::SPA_TYPE_OBJECT_Props,
        id: spa::SPA_PARAM_Props,
        properties,
    };
    set(node, ParamType::Props, object);
}

fn set(node: &Node, what: ParamType, object: Object) {
    let object = Value::Object(object);
    let Ok((written, _)) = PodSerializer::serialize(Cursor::new(Vec::new()), &object) else {
        return;
    };
    if let Some(pod) = Pod::from_bytes(&written.into_inner()) {
        node.set_param(what, 0, pod);
    }
}

/// Takes what matters here, and listens to it. The device that measures gets its
/// ports at once.
fn find(
    registry: &RegistryRc,
    global: &pipewire::registry::GlobalObject<&DictRef>,
    events: &Events,
) -> Option<Found> {
    let properties = global.props?;
    let get = |key: &str| properties.get(key);
    let number = |key: &str| get(key)?.parse::<u32>().ok();
    let events = events.clone();
    match global.type_ {
        ObjectType::Device if get(*keys::MEDIA_CLASS) == Some("Audio/Device") => {
            let device: Device = registry.bind(global).ok()?;
            let id = global.id;
            let unplugged = events.clone();
            // The registry does not tell the USB ids.
            let listener = device
                .add_listener_local()
                .info(move |info| {
                    let change = info.change_mask();
                    let has_plugs = || info.params().iter().any(|it| it.id() == ParamType::Route);
                    if change.contains(DeviceChangeMask::PARAMS) && has_plugs() {
                        events.borrow_mut().push_back(Event::Plugs(id));
                    }
                    // Empty when they did not change.
                    let is_new = change.contains(DeviceChangeMask::PROPS);
                    let Some(properties) = info.props().filter(|_| is_new) else {
                        return;
                    };
                    let ids = ["device.vendor.id", "device.product.id"];
                    let hardware = match ids.map(|key| properties.get(key)) {
                        [Some("0x19f7"), Some("0x0038")] => Hardware::StreamerX,
                        [Some("0x19f7"), Some("0x0051" | "0x0055")] => Hardware::PartOfIt,
                        _ => Hardware::Other,
                    };
                    events.borrow_mut().push_back(Event::Card(id, hardware));
                })
                .param(move |_, _, _, _, pod| {
                    let Some(route) = pod.and_then(read) else {
                        return;
                    };
                    let available = property(&route, spa::SPA_PARAM_ROUTE_available);
                    let output = property(&route, spa::SPA_PARAM_ROUTE_device);
                    if let (Some(Value::Id(available)), Some(Value::Int(output))) =
                        (available, output)
                        && available.0 == spa::SPA_PARAM_AVAILABILITY_no
                    {
                        let event = Event::Unplugged(id, *output);
                        unplugged.borrow_mut().push_back(event);
                    }
                })
                .register();
            Some(Found::Device(SoundCard {
                _listener: listener,
                device,
                hardware: None,
                unplugged: None,
                reading: None,
                is_outdated: false,
            }))
        }
        ObjectType::Client => {
            let client: Client = registry.bind(global).ok()?;
            let id = global.id;
            let listener = client
                .add_listener_local()
                .info(move |info| {
                    // Empty when they did not change.
                    let is_new = info.change_mask().contains(ClientChangeMask::PROPS);
                    if let Some(properties) = info.props().filter(|_| is_new) {
                        let event = Event::Client(id, pick(properties));
                        events.borrow_mut().push_back(event);
                    }
                })
                .register();
            Some(Found::Client(client, listener))
        }
        ObjectType::Node if get(*keys::MEDIA_CLASS) == Some("Stream/Output/Audio") => {
            // Part of a chain, such as an equalizer, and no program.
            if get("node.link-group").is_some() {
                return None;
            }
            let node: Node = registry.bind(global).ok()?;
            let id = global.id;
            let listener = node
                .add_listener_local()
                .info(move |info| {
                    let is_playing = matches!(info.state(), NodeState::Running);
                    // Empty when they did not change.
                    let is_new = info.change_mask().contains(NodeChangeMask::PROPS);
                    let properties = info.props().filter(|_| is_new).map(pick);
                    let event = Event::Stream(id, properties, is_playing);
                    events.borrow_mut().push_back(event);
                })
                .register();
            Some(Found::Stream(Stream {
                _listener: listener,
                _node: node,
                client: number(*keys::CLIENT_ID),
                properties: None,
                is_playing: false,
                program: None,
            }))
        }
        ObjectType::Node => {
            let name = get(*keys::NODE_NAME)?.to_owned();
            let is_output = get(*keys::MEDIA_CLASS) == Some("Audio/Sink");
            let is_microphone = get(*keys::MEDIA_CLASS) == Some("Audio/Source");
            let device = number(*keys::DEVICE_ID);
            let id = global.id;
            if name == levels::NAME {
                levels::open_ports(&registry.bind(global).ok()?);
            }
            let heard = (is_output && device.is_some()).then(|| {
                let node: Node = registry.bind(global).ok()?;
                let outputs = events.clone();
                let listener = node
                    .add_listener_local()
                    .info(move |info| {
                        // The registry does not tell it.
                        let output = info.props().and_then(|own| own.get("card.profile.device"));
                        if let Some(output) = output.and_then(|output| output.parse().ok()) {
                            outputs.borrow_mut().push_back(Event::Output(id, output));
                        }
                    })
                    .param(move |_, _, _, _, pod| {
                        let Some(properties) = pod.and_then(read) else {
                            return;
                        };
                        let is_on = |key| read_switch(&properties, key) == Some(true);
                        let soft_volume = if is_on(spa::SPA_PROP_softMute) {
                            Some(0.0)
                        } else {
                            loudest_side(&properties, spa::SPA_PROP_softVolumes)
                        };
                        let volume = loudest_side(&properties, spa::SPA_PROP_channelVolumes);
                        let level = volume.map(|volume| Level {
                            position: f64::from(volume).cbrt(),
                            is_muted: is_on(spa::SPA_PROP_mute),
                        });
                        let event = Event::CardVolume(id, soft_volume, level);
                        events.borrow_mut().push_back(event);
                    })
                    .register();
                node.subscribe_params(&[ParamType::Props]);
                Some((listener, node))
            });
            Some(Found::Node(Seen {
                name,
                description: get(*keys::NODE_DESCRIPTION).map(str::to_owned),
                serial: get("object.serial").map(str::to_owned),
                is_output,
                is_microphone,
                device,
                output: None,
                priority: get("priority.session")
                    .and_then(|priority| priority.parse().ok())
                    .unwrap_or(0),
                _heard: heard.flatten(),
                soft_volume: 1.0,
                level: None,
            }))
        }
        ObjectType::Port => Some(Found::Port(Port {
            node: number(*keys::NODE_ID)?,
            is_source: get(*keys::PORT_DIRECTION) == Some("out"),
            place: number(*keys::PORT_ID)?,
        })),
        ObjectType::Metadata if get("metadata.name") == Some("default") => {
            read_defaults(registry, global.to_owned(), &events).map(Found::Defaults)
        }
        _ => None,
    }
}

/// Listens to all that is there now, and to what changes.
fn read_defaults(
    registry: &RegistryRc,
    global: GlobalObject<PropertiesBox>,
    events: &Events,
) -> Option<Defaults> {
    let metadata: Metadata = registry.bind(&global).ok()?;
    let events = events.clone();
    let listener = metadata
        .add_listener_local()
        .property(move |subject, key, _, value| {
            if subject != CORE {
                // Without a key, all of them are taken back.
                if key.is_none_or(|key| key == MOVED) {
                    let target = value.map(str::to_owned);
                    events.borrow_mut().push_back(Event::Moved(subject, target));
                }
            } else if let Some(key) = key {
                let name = value
                    .and_then(|value| serde_json::from_str(value).ok())
                    .and_then(|value: serde_json::Value| {
                        Some(value.get("name")?.as_str()?.to_owned())
                    });
                let key = key.to_owned();
                events.borrow_mut().push_back(Event::Default { key, name });
            }
            0
        })
        .register();
    Some(Defaults {
        _listener: listener,
        metadata,
        global,
    })
}

/// Keeps what tells which program it is and where it wants to play.
fn pick(properties: &DictRef) -> Properties {
    PROPERTIES
        .into_iter()
        .chain(ASKED)
        .filter_map(|key| Some((key, properties.get(key)?.to_owned())))
        .collect()
}

/// The properties of a node.
fn read(pod: &Pod) -> Option<Object> {
    match PodDeserializer::deserialize_any_from(pod.as_bytes()) {
        Ok((_, Value::Object(object))) => Some(object),
        _ => None,
    }
}

fn property(object: &Object, key: u32) -> Option<&Value> {
    let found = object.properties.iter().find(|p| p.key == key);
    found.map(|property| &property.value)
}

/// The highest of the volumes in this property.
fn loudest_side(properties: &Object, key: u32) -> Option<f32> {
    match property(properties, key)? {
        Value::ValueArray(ValueArray::Float(sides)) => sides.iter().copied().reduce(f32::max),
        _ => None,
    }
}

fn read_switch(properties: &Object, key: u32) -> Option<bool> {
    match property(properties, key)? {
        Value::Bool(is_on) => Some(*is_on),
        _ => None,
    }
}
