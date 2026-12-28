//! The connection of the service to PipeWire: what is there, the virtual devices,
//! their wires to the Streamer X, and the default output. PipeWire does the mixing;
//! no sound passes through here.
//!
//! All that is made here belongs to this connection and is gone with it.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::time::Duration;

use pipewire::client::{Client, ClientChangeMask, ClientListener};
use pipewire::core::{CoreRc, Listener as CoreListener};
use pipewire::device::{Device, DeviceListener};
use pipewire::keys;
use pipewire::link::Link;
use pipewire::loop_::Timeout;
use pipewire::main_loop::MainLoopRc;
use pipewire::metadata::{Metadata, MetadataListener};
use pipewire::node::{Node, NodeChangeMask, NodeListener, NodeState};
use pipewire::properties::properties;
use pipewire::registry::{Listener as RegistryListener, RegistryRc};
use pipewire::spa::param::ParamType;
use pipewire::spa::pod::deserialize::PodDeserializer;
use pipewire::spa::pod::serialize::PodSerializer;
use pipewire::spa::pod::{Object, Pod, Property, Value, ValueArray};
use pipewire::spa::sys as spa;
use pipewire::spa::utils::dict::DictRef;
use pipewire::spa::utils::result::AsyncSeq;
use pipewire::types::ObjectType;

use super::programs::{Identity, PROPERTIES, Target, identify};
use super::{Level, Place, SYSTEM, VirtualSource};

/// The output the user chose, and the one in use now.
const CHOSEN: &str = "default.configured.audio.sink";
const USED: &str = "default.audio.sink";

/// Where a stream was moved to: the serial number or the name of a device.
const MOVED: &str = "target.object";

const CORE: u32 = 0;

/// Left and right.
const SIDES: usize = 2;

/// The name of the device programs play into. Settings of the desktop and of
/// programs refer to it, so it never changes.
fn device_name(key: &str) -> String {
    format!("oxicaster.{key}")
}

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
    /// The volume of the virtual device at this position: the loudest side, and
    /// mute.
    Volume(usize, Option<f32>, Option<bool>),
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
    Defaults(Metadata, MetadataListener),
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
}

struct Port {
    node: u32,
    /// Whether sound comes out of it.
    is_source: bool,
    /// Its place among those of the node, such as left and right.
    place: u32,
}

/// The two devices of a Virtual source. Programs play into the first one, and
/// others record from it before its volume counts. The second one is not shown to
/// anybody and passes the sound on, as loud as the first one is set.
struct Pair {
    source: VirtualSource,
    // Ends before what it listens to.
    _volume: NodeListener,
    shown: Node,
    fader: Node,
}

pub struct Graph {
    // The listeners end before what they listen to, and all of it before the loop.
    _heard: (RegistryListener, CoreListener),
    links: HashMap<(u32, u32), Link>,
    defaults: Option<(u32, MetadataListener, Metadata)>,
    /// What says that the values of `defaults` are known. `None` once it came.
    asked: Option<AsyncSeq>,
    devices: HashMap<u32, (DeviceListener, Device)>,
    /// The clients, and what is known about them.
    clients: HashMap<u32, (ClientListener, Client, Option<Properties>)>,
    streams: BTreeMap<u32, Stream>,
    moved: HashMap<u32, String>,
    pairs: Vec<Pair>,
    /// Whether all wires are there.
    arrives: bool,
    streamers: HashSet<u32>,
    nodes: BTreeMap<u32, Seen>,
    ports: BTreeMap<u32, Port>,
    chosen: Option<String>,
    used: Option<String>,
    events: Events,
    _registry: RegistryRc,
    core: CoreRc,
    pub main: MainLoopRc,
}

impl Graph {
    /// Connects, and makes the devices of these Virtual sources.
    pub fn open(place: &Place, sources: &[VirtualSource]) -> Result<Self, String> {
        let broken = |e: pipewire::Error| format!("PipeWire: {e}");
        pipewire::init();
        let main = MainLoopRc::new(None).map_err(broken)?;
        let context = pipewire::context::ContextRc::new(&main, None).map_err(broken)?;
        let properties = Some(properties! {
            *keys::APP_NAME => "oxicaster",
            // Without it, a Flatpak may make no devices and move no programs.
            *keys::MEDIA_CATEGORY => "Manager",
        });
        let connected = match place {
            Place::User => context.connect_rc(properties).ok(),
            // Never by name: the environment could put that of the user in its place.
            Place::Private(socket) => UnixStream::connect(socket)
                .ok()
                .and_then(|stream| context.connect_fd_rc(stream.into(), properties).ok()),
        };
        let core = connected.ok_or("PipeWire does not answer")?;
        let events = Events::default();
        let (ended, done) = (events.clone(), events.clone());
        let core_listener = core
            .add_listener_local()
            .done(move |_, seq| done.borrow_mut().push_back(Event::Done(seq)))
            .error(move |id, _, _, message| {
                // The others are about single objects that are gone already.
                if id == CORE {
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

        let pairs = sources
            .iter()
            .enumerate()
            .map(|(at, source)| make(&core, at, source, &events))
            .collect::<Result<_, _>>()
            .map_err(broken)?;
        Ok(Self {
            _heard: (registry_listener, core_listener),
            links: HashMap::new(),
            defaults: None,
            asked: None,
            devices: HashMap::new(),
            clients: HashMap::new(),
            streams: BTreeMap::new(),
            moved: HashMap::new(),
            pairs,
            arrives: false,
            streamers: HashSet::new(),
            nodes: BTreeMap::new(),
            ports: BTreeMap::new(),
            chosen: None,
            used: None,
            events,
            _registry: registry,
            core,
            main,
        })
    }

    /// Lets PipeWire tell what is new, for at most this long, and wires what can
    /// be wired. An error means that the connection is gone.
    pub fn turn(&mut self, timeout: Option<Duration>) -> Result<(), String> {
        let timeout = timeout.map_or(Timeout::Infinite, Timeout::Finite);
        self.main.loop_().iterate(timeout);
        loop {
            // Not held while an event is handled: that may tell the next one.
            let event = self.events.borrow_mut().pop_front();
            match event {
                Some(event) => self.take(event)?,
                None => break,
            }
        }
        self.wire();
        self.recognize();
        Ok(())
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
            Event::Moved(id, Some(target)) => {
                self.moved.insert(id, target);
            }
            Event::Moved(id, None) => {
                self.moved.remove(&id);
            }
            Event::Appeared(id, Found::Node(node)) => {
                self.nodes.insert(id, node);
            }
            Event::Appeared(id, Found::Port(port)) => {
                self.ports.insert(id, port);
            }
            Event::Appeared(id, Found::Defaults(defaults, listener)) => {
                self.defaults = Some((id, listener, defaults));
                let asked = self.core.sync(0);
                self.asked = Some(asked.map_err(|e| format!("PipeWire: {e}"))?);
            }
            Event::Done(seq) => {
                self.asked.take_if(|asked| *asked == seq);
            }
            Event::StreamerX(id) => {
                self.streamers.insert(id);
            }
            Event::Gone(id) => {
                self.clients.remove(&id);
                self.streams.remove(&id);
                self.moved.remove(&id);
                self.devices.remove(&id);
                self.streamers.remove(&id);
                self.nodes.remove(&id);
                self.ports.remove(&id);
                if self
                    .defaults
                    .take_if(|(defaults, ..)| *defaults == id)
                    .is_some()
                {
                    self.moved.clear();
                }
            }
            Event::Default { key, name } => match key.as_str() {
                CHOSEN => self.chosen = name,
                USED => self.used = name,
                _ => {}
            },
            Event::Volume(at, volume, is_muted) => {
                let pair = &mut self.pairs[at];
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

    /// Wires the virtual devices to the Streamer X, also when that is back.
    fn wire(&mut self) {
        let find = |is_it: &dyn Fn(&Seen) -> bool| {
            let found = self.nodes.iter().find(|(_, node)| is_it(node));
            found.map(|(id, _)| *id)
        };
        let streamer = find(&|node| {
            let device = node.device;
            node.is_output && device.is_some_and(|device| self.streamers.contains(&device))
        });
        let mut wanted = Vec::new();
        for pair in &self.pairs {
            let name = device_name(&pair.source.key);
            let shown = find(&|node| node.name == name);
            let fader = find(&|node| node.name.strip_suffix(FADER) == Some(&name));
            for (from, to) in [(shown, fader), (fader, streamer)] {
                if let (Some(from), Some(to)) = (from, to) {
                    let from = self.ports(from, true);
                    wanted.extend(from.into_iter().zip(self.ports(to, false)).take(SIDES));
                }
            }
        }
        self.links.retain(|wire, _| wanted.contains(wire));
        for (from, to) in wanted {
            if self.links.contains_key(&(from, to)) {
                continue;
            }
            let link = self.core.create_object::<Link>(
                "link-factory",
                &properties! {
                    *keys::LINK_OUTPUT_PORT => from.to_string(),
                    *keys::LINK_INPUT_PORT => to.to_string(),
                },
            );
            if let Ok(link) = link {
                self.links.insert((from, to), link);
            }
        }
        // To the fader and from there, for each side.
        self.arrives = self.links.len() == self.pairs.len() * 2 * SIDES;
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
        self.moved.contains_key(&stream)
    }

    /// Where a stream shall play. A device that is gone counts as no choice.
    pub fn target(&self, stream: u32) -> Target {
        let asked = || {
            let properties = self.streams.get(&stream)?.properties.as_ref()?;
            ASKED.iter().find_map(|key| properties.get(key))
        };
        let Some(target) = self.moved.get(&stream).or_else(asked) else {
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
            None => Target::Elsewhere(node.name.clone()),
        }
    }

    /// Moves a stream.
    pub fn aim(&mut self, stream: u32, to: &Target) {
        let Some((_, _, defaults)) = &self.defaults else {
            return;
        };
        let name = match to {
            Target::Default => {
                defaults.set_property(stream, MOVED, None, None);
                self.moved.remove(&stream);
                return;
            }
            Target::Source(key) => &device_name(key),
            Target::Elsewhere(name) => name,
        };
        let device = self
            .nodes
            .values()
            .find(|node| node.is_output && node.name == *name);
        if let Some(serial) = device.and_then(|node| node.serial.clone()) {
            defaults.set_property(stream, MOVED, Some("Spa:Id"), Some(&serial));
            self.moved.insert(stream, serial);
        }
    }

    /// Changes the level of a Virtual source. PipeWire tells the new one.
    pub fn change_level(&mut self, key: &str, change: impl FnOnce(&mut Level)) {
        if let Some(pair) = self.pairs.iter_mut().find(|pair| pair.source.key == key) {
            change(&mut pair.source.level);
            send_level(&pair.shown, pair.source.level);
        }
    }

    /// Whether the default output can be read and set.
    pub fn knows_default(&self) -> bool {
        self.defaults.is_some() && self.asked.is_none()
    }

    /// The default output the user chose. `None` without a choice.
    pub fn chosen(&self) -> Option<&str> {
        self.chosen.as_deref()
    }

    /// Whether System is the chosen default output.
    pub fn is_chosen(&self) -> bool {
        self.chosen.as_ref() == Some(&device_name(SYSTEM))
    }

    /// Whether System is the default output in use.
    pub fn is_used(&self) -> bool {
        self.used.as_ref() == Some(&device_name(SYSTEM))
    }

    /// Makes System the default output.
    pub fn choose_system(&mut self) {
        self.choose(Some(device_name(SYSTEM)));
    }

    /// Chooses a default output by name, or none.
    pub fn choose(&mut self, name: Option<String>) {
        if let Some((_, _, defaults)) = &self.defaults {
            let value = name
                .as_ref()
                .map(|name| serde_json::json!({ "name": name }).to_string());
            let kind = value.as_ref().map(|_| "Spa:String:JSON");
            defaults.set_property(CORE, CHOSEN, kind, value.as_deref());
            self.chosen = name;
        }
    }
}

/// What the name of the second device of a Virtual source ends with.
const FADER: &str = ".fader";

/// Makes the devices of a Virtual source, at its level.
fn make(
    core: &CoreRc,
    at: usize,
    source: &VirtualSource,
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
    let volume = events.clone();
    let listener = shown
        .add_listener_local()
        .param(move |_, _, _, _, pod| {
            if let Some((level, is_muted)) = pod.and_then(read_volume) {
                let event = Event::Volume(at, level, is_muted);
                volume.borrow_mut().push_back(event);
            }
        })
        .register();
    send_level(&fader, source.level);
    send_level(&shown, source.level);
    shown.subscribe_params(&[ParamType::Props]);
    Ok(Pair {
        source: source.clone(),
        _volume: listener,
        shown,
        fader,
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

/// Takes what matters here, and listens to it.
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
        ObjectType::Node => Some(Found::Node(Seen {
            name: get(*keys::NODE_NAME)?.to_owned(),
            serial: get("object.serial").map(str::to_owned),
            is_output: get(*keys::MEDIA_CLASS) == Some("Audio/Sink"),
            device: number(*keys::DEVICE_ID),
        })),
        ObjectType::Port => Some(Found::Port(Port {
            node: number(*keys::NODE_ID)?,
            is_source: get(*keys::PORT_DIRECTION) == Some("out"),
            place: number(*keys::PORT_ID)?,
        })),
        ObjectType::Metadata if get("metadata.name") == Some("default") => {
            let defaults: Metadata = registry.bind(global).ok()?;
            let listener = defaults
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
            Some(Found::Defaults(defaults, listener))
        }
        _ => None,
    }
}

/// Keeps what tells which program it is and where it wants to play.
fn pick(properties: &DictRef) -> Properties {
    PROPERTIES
        .into_iter()
        .chain(ASKED)
        .filter_map(|key| Some((key, properties.get(key)?.to_owned())))
        .collect()
}

/// The volume and mute in the properties of a node.
fn read_volume(pod: &Pod) -> Option<(Option<f32>, Option<bool>)> {
    let (_, value) = PodDeserializer::deserialize_any_from(pod.as_bytes()).ok()?;
    let Value::Object(object) = value else {
        return None;
    };
    let get = |key| {
        let found = object.properties.iter().find(|p| p.key == key);
        found.map(|property| &property.value)
    };
    let volume = match get(spa::SPA_PROP_channelVolumes) {
        Some(Value::ValueArray(ValueArray::Float(sides))) => sides.iter().copied().reduce(f32::max),
        _ => None,
    };
    let is_muted = match get(spa::SPA_PROP_mute) {
        Some(Value::Bool(is_muted)) => Some(*is_muted),
        _ => None,
    };
    Some((volume, is_muted))
}
