//! The connection of the service to PipeWire: what is there, the virtual devices,
//! their wires to the Streamer X, and the default output. PipeWire does the mixing;
//! no sound passes through here, only a copy to measure its level.
//!
//! All that is made here belongs to this connection and is gone with it.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::{self, Cursor, ErrorKind};
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::time::{Duration, Instant};

use pipewire::client::{Client, ClientChangeMask, ClientListener};
use pipewire::context::ContextRc;
use pipewire::core::{CoreRc, Listener as CoreListener};
use pipewire::device::{Device, DeviceListener};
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
use pipewire::spa::utils::dict::DictRef;
use pipewire::spa::utils::result::AsyncSeq;
use pipewire::types::ObjectType;

use super::levels::{self, Levels};
use super::programs::{Identity, PROPERTIES, Target, identify};
use super::{Icon, Level, MOST, Place, SYSTEM, Sound, VirtualSource};

/// The output the user chose, and the one in use now.
const CHOSEN: &str = "default.configured.audio.sink";
const USED: &str = "default.audio.sink";

/// Where a stream was moved to: the serial number or the name of a device.
const MOVED: &str = "target.object";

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
    /// A device turned out to be the Streamer X.
    StreamerX(u32),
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
    /// The volume of the pair with this number: the loudest side, and mute.
    Volume(u32, Option<f32>, Option<bool>),
    /// What a sound card does to the sound before it cuts off what is too loud. 0 when
    /// it is muted.
    SoftVolume(u32, f32),
    /// The ids of the devices of the pair with this number, one at a time.
    Made(u32, Half, u32),
    /// Everything that was asked for before this has been told.
    Done(AsyncSeq),
    Ended(String),
}

type Events = Rc<RefCell<VecDeque<Event>>>;

/// Those of `PROPERTIES` there are, and `ASKED`.
type Properties = HashMap<&'static str, String>;

/// Where a program itself wants to play.
const ASKED: [&str; 2] = [MOVED, "node.target"];

enum Found {
    Client(Client, ClientListener),
    Stream(Stream),
    Device(Device, DeviceListener),
    Node(Seen),
    Port(Port),
    Defaults(Defaults),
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
    /// Its number, which is never used again.
    serial: Option<String>,
    is_output: bool,
    /// The sound card it belongs to.
    device: Option<u32>,
    /// What tells `SoftVolume`, for an output of a sound card. The listener ends
    /// before what it listens to.
    _heard: Option<(NodeListener, Node)>,
    soft_volume: f32,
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

/// Devices that go, because the Virtual source was removed or has new ones.
struct Retired {
    pair: Pair,
    /// `None` until the new ones can take over.
    until: Option<Instant>,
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
    devices: HashMap<u32, (DeviceListener, Device)>,
    /// The clients, and what is known about them.
    clients: HashMap<u32, (ClientListener, Client, Option<Properties>)>,
    streams: BTreeMap<u32, Stream>,
    pairs: Vec<Pair>,
    retired: Vec<Retired>,
    /// How many pairs were made.
    made: u32,
    /// Whether the wires of System are there.
    arrives: bool,
    streamers: HashSet<u32>,
    nodes: BTreeMap<u32, Seen>,
    ports: BTreeMap<u32, Port>,
    events: Events,
    registry: RegistryRc,
    core: CoreRc,
    context: ContextRc,
    place: Place,
    pub main: MainLoopRc,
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
    /// Connects, and makes the devices of these Virtual sources.
    pub fn open(place: &Place, sources: &[VirtualSource]) -> Result<Self, String> {
        let broken = |e: pipewire::Error| format!("PipeWire: {e}");
        pipewire::init();
        let main = MainLoopRc::new(None).map_err(broken)?;
        let context = ContextRc::new(&main, None).map_err(broken)?;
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

        let pairs = (0..)
            .zip(sources)
            .map(|(number, source)| make(&core, number, number as usize, source.clone(), &events))
            .collect::<Result<Vec<_>, _>>()
            .map_err(broken)?;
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
            made: pairs.len() as u32,
            pairs,
            retired: Vec::new(),
            arrives: false,
            streamers: HashSet::new(),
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

    /// Begins to read `defaults` anew.
    fn read_again(&mut self) -> Result<(), String> {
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
        let is_wired = |pair: &&Pair| {
            let is_from = |id: &u32| {
                let port = self.ports.get(id);
                port.is_some_and(|port| Some(port.node) == pair.fader_id)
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
        let level = |pair: &Pair| (pair.source.key.clone(), levels.now(pair.slot).round() + 0.0);
        Sound {
            levels: self.pairs.iter().filter(is_wired).map(level).collect(),
            is_too_loud: levels.is_too_loud(),
        }
    }

    /// Lets new devices take over from the old ones, and removes those.
    fn retire(&mut self) {
        let has_streamer = self.streamer().is_some();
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
                is_out(pair.shown_id) && (is_out(pair.fader_id) || !has_streamer)
            };
            // It may have been removed meanwhile.
            if new.is_none_or(is_wired) {
                old.until = Some(Instant::now() + OVERLAP);
                moves.extend(new.map(|new| (old.pair.shown_id, new.shown_id)));
            }
        }
        for (from, to) in moves {
            self.redirect(from, to);
        }
        let now = Instant::now();
        self.retired
            .retain(|old| old.until.is_none_or(|until| now < until));
    }

    /// Moves everything that shall play into or record from one device to another.
    fn redirect(&mut self, from: Option<u32>, to: Option<u32>) {
        let serial = |id: Option<u32>| self.nodes.get(&id?)?.serial.clone();
        let (Some(from), Some(to)) = (serial(from), serial(to)) else {
            return;
        };
        let asks = |stream: &Stream| {
            let properties = stream.properties.as_ref();
            properties.is_some_and(|own| ASKED.iter().any(|key| own.get(key) == Some(&from)))
        };
        let all_moved = &self.known.moved;
        let moved = all_moved.iter().filter(|(_, target)| **target == from);
        let asking = self
            .streams
            .iter()
            .filter(|(id, stream)| !all_moved.contains_key(id) && asks(stream));
        let ids: Vec<_> = moved
            .map(|(id, _)| *id)
            .chain(asking.map(|(id, _)| *id))
            .collect();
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
            Event::Appeared(id, Found::Device(device, listener)) => {
                self.devices.insert(id, (listener, device));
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
            }
            Event::StreamerX(id) => {
                self.streamers.insert(id);
            }
            Event::Gone(id) => {
                self.clients.remove(&id);
                self.streams.remove(&id);
                self.learn(|known| known.set_target(id, None));
                self.devices.remove(&id);
                self.streamers.remove(&id);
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
            Event::SoftVolume(id, volume) => {
                if let Some(node) = self.nodes.get_mut(&id) {
                    node.soft_volume = volume;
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

    /// The playback device of the Streamer X.
    fn streamer(&self) -> Option<u32> {
        let found = self.nodes.iter().find(|(_, node)| {
            let device = node.device;
            node.is_output && device.is_some_and(|device| self.streamers.contains(&device))
        });
        found.map(|(id, _)| *id)
    }

    /// Wires the virtual devices to the Streamer X, also when that is back.
    fn wire(&mut self) {
        let streamer = self.streamer();
        let mut wanted = Vec::new();
        let mut arrives = false;
        let retired = self.retired.iter().map(|old| &old.pair);
        for pair in self.pairs.iter().chain(retired) {
            let before = wanted.len();
            for (from, to) in [(pair.shown_id, pair.fader_id), (pair.fader_id, streamer)] {
                if let (Some(from), Some(to)) = (from, to) {
                    let from = self.ports(from, true);
                    wanted.extend(from.into_iter().zip(self.ports(to, false)).take(SIDES));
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
        self.arrives = arrives;
    }

    /// Whether the sound reaches the Streamer X.
    pub fn arrives(&self) -> bool {
        self.arrives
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
        let Some(target) = self.known.moved.get(&stream).or_else(asked) else {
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
        },
    )?;
    let fader: Node = core.create_object(
        "adapter",
        &properties! {
            *keys::FACTORY_NAME => "support.null-audio-sink",
            *keys::NODE_NAME => format!("{name}{FADER}"),
            // PipeWire would make it a normal output. With a class that nobody
            // knows, the session manager and the desktops leave it alone, so its
            // ports have to be asked for here.
            *keys::MEDIA_CLASS => "oxicaster/Fader",
            "adapter.auto-port-config" => "{ mode = dsp, monitor = true, position = preserve }",
            "audio.channels" => SIDES.to_string(),
            "audio.position" => "FL,FR",
            "monitor.channel-volumes" => "true",
        },
    )?;
    let (volume, shown_made, fader_made) = (events.clone(), events.clone(), events.clone());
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
    let fader_listener = fader
        .add_listener_local()
        .info(move |info| {
            let event = Event::Made(number, Half::Fader, info.id());
            fader_made.borrow_mut().push_back(event);
        })
        .register();
    send_level(&fader, source.level);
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
    let object = Value::Object(Object {
        type_: spa::SPA_TYPE_OBJECT_Props,
        id: spa::SPA_PARAM_Props,
        properties,
    });
    let Ok((written, _)) = PodSerializer::serialize(Cursor::new(Vec::new()), &object) else {
        return;
    };
    if let Some(pod) = Pod::from_bytes(&written.into_inner()) {
        node.set_param(ParamType::Props, 0, pod);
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
            // The registry does not tell the USB ids.
            let listener = device
                .add_listener_local()
                .info(move |info| {
                    let is_id = |key: &str, id: &str| {
                        info.props().and_then(|properties| properties.get(key)) == Some(id)
                    };
                    if is_id("device.vendor.id", "0x19f7") && is_id("device.product.id", "0x0038") {
                        events.borrow_mut().push_back(Event::StreamerX(id));
                    }
                })
                .register();
            Some(Found::Device(device, listener))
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
            let device = number(*keys::DEVICE_ID);
            let id = global.id;
            if name == levels::NAME {
                levels::open_ports(&registry.bind(global).ok()?);
            }
            let heard = (is_output && device.is_some()).then(|| {
                let node: Node = registry.bind(global).ok()?;
                let listener = node
                    .add_listener_local()
                    .param(move |_, _, _, _, pod| {
                        let volume = pod.and_then(read).and_then(|properties| {
                            if read_switch(&properties, spa::SPA_PROP_softMute) == Some(true) {
                                return Some(0.0);
                            }
                            loudest_side(&properties, spa::SPA_PROP_softVolumes)
                        });
                        if let Some(volume) = volume {
                            let event = Event::SoftVolume(id, volume);
                            events.borrow_mut().push_back(event);
                        }
                    })
                    .register();
                node.subscribe_params(&[ParamType::Props]);
                Some((listener, node))
            });
            Some(Found::Node(Seen {
                name,
                serial: get("object.serial").map(str::to_owned),
                is_output,
                device,
                _heard: heard.flatten(),
                soft_volume: 1.0,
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
                    // "-1" stands for no choice.
                    let target = value.filter(|value| *value != "-1").map(str::to_owned);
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
