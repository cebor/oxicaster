//! The connection of the service to PipeWire: what is there, the virtual device,
//! its wires to the Streamer X, and the default output. PipeWire does the mixing;
//! no sound passes through here.
//!
//! All that is made here belongs to this connection and is gone with it.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::time::Duration;

use pipewire::core::{CoreRc, Listener as CoreListener};
use pipewire::device::{Device, DeviceListener};
use pipewire::keys;
use pipewire::link::Link;
use pipewire::loop_::Timeout;
use pipewire::main_loop::MainLoopRc;
use pipewire::metadata::{Metadata, MetadataListener};
use pipewire::node::{Node, NodeListener};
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

use super::{Level, Place};

/// The name of the virtual device for the system. Settings of the desktop refer
/// to it, so it never changes.
const SYSTEM: &str = "oxicaster.system";

/// The output the user chose, and the one in use now.
const CHOSEN: &str = "default.configured.audio.sink";
const USED: &str = "default.audio.sink";

const CORE: u32 = 0;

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
    /// The volume of the virtual device: the loudest side, and mute.
    Volume(Option<f32>, Option<bool>),
    /// Everything that was asked for before this has been told.
    Done(AsyncSeq),
    Ended(String),
}

type Events = Rc<RefCell<VecDeque<Event>>>;

enum Found {
    Device(Device, DeviceListener),
    Node(Seen),
    Port(Port),
    Defaults(Metadata, MetadataListener),
}

struct Seen {
    name: String,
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

pub struct Graph {
    // The listeners end before what they listen to, and all of it before the loop.
    _heard: (RegistryListener, CoreListener),
    links: HashMap<(u32, u32), Link>,
    defaults: Option<(u32, MetadataListener, Metadata)>,
    /// What says that the values of `defaults` are known. `None` once it came.
    asked: Option<AsyncSeq>,
    devices: HashMap<u32, (DeviceListener, Device)>,
    _volume: NodeListener,
    system: Node,
    streamers: HashSet<u32>,
    nodes: BTreeMap<u32, Seen>,
    ports: BTreeMap<u32, Port>,
    chosen: Option<String>,
    used: Option<String>,
    level: Level,
    events: Events,
    _registry: RegistryRc,
    core: CoreRc,
    pub main: MainLoopRc,
}

impl Graph {
    /// Connects, and makes the virtual device with this level.
    pub fn open(place: &Place, level: Level) -> Result<Self, String> {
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

        let made = core.create_object(
            "adapter",
            &properties! {
                *keys::FACTORY_NAME => "support.null-audio-sink",
                *keys::NODE_NAME => SYSTEM,
                *keys::NODE_DESCRIPTION => "System",
                *keys::MEDIA_CLASS => "Audio/Sink",
                "audio.position" => "FL,FR",
                // What is wired on is as loud as the device is set.
                "monitor.channel-volumes" => "true",
            },
        );
        let system: Node = made.map_err(broken)?;
        let volume = events.clone();
        let volume_listener = system
            .add_listener_local()
            .param(move |_, _, _, _, pod| {
                if let Some((level, is_muted)) = pod.and_then(read_volume) {
                    let event = Event::Volume(level, is_muted);
                    volume.borrow_mut().push_back(event);
                }
            })
            .register();
        let graph = Self {
            _heard: (registry_listener, core_listener),
            links: HashMap::new(),
            defaults: None,
            asked: None,
            devices: HashMap::new(),
            _volume: volume_listener,
            system,
            streamers: HashSet::new(),
            nodes: BTreeMap::new(),
            ports: BTreeMap::new(),
            chosen: None,
            used: None,
            level,
            events,
            _registry: registry,
            core,
            main,
        };
        graph.send_level();
        graph.system.subscribe_params(&[ParamType::Props]);
        Ok(graph)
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
        Ok(())
    }

    fn take(&mut self, event: Event) -> Result<(), String> {
        match event {
            Event::Appeared(id, Found::Device(device, listener)) => {
                self.devices.insert(id, (listener, device));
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
                self.devices.remove(&id);
                self.streamers.remove(&id);
                self.nodes.remove(&id);
                self.ports.remove(&id);
                self.defaults.take_if(|(defaults, ..)| *defaults == id);
            }
            Event::Default { key, name } => match key.as_str() {
                CHOSEN => self.chosen = name,
                USED => self.used = name,
                _ => {}
            },
            Event::Volume(volume, is_muted) => {
                if let Some(volume) = volume {
                    self.level.position = f64::from(volume).cbrt();
                }
                if let Some(is_muted) = is_muted {
                    self.level.is_muted = is_muted;
                }
                if self.level.position > 1.0 {
                    // Nothing is amplified, whatever the desktop allows.
                    self.level.position = 1.0;
                    self.send_level();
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

    /// Wires the virtual device to the Streamer X, also when that is back.
    fn wire(&mut self) {
        let find = |is_it: &dyn Fn(&Seen) -> bool| {
            let found = self.nodes.iter().find(|(_, node)| is_it(node));
            found.map(|(id, _)| *id)
        };
        let system = find(&|node| node.name == SYSTEM);
        let streamer = find(&|node| {
            let device = node.device;
            node.is_output && device.is_some_and(|device| self.streamers.contains(&device))
        });
        let wanted: Vec<_> = match (system, streamer) {
            (Some(system), Some(streamer)) => self
                .ports(system, true)
                .into_iter()
                .zip(self.ports(streamer, false))
                // Left and right.
                .take(2)
                .collect(),
            _ => Vec::new(),
        };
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
    }

    /// Whether the sound reaches the Streamer X.
    pub fn arrives(&self) -> bool {
        self.links.len() == 2
    }

    pub fn level(&self) -> Level {
        self.level
    }

    /// Sets the volume of the virtual device. PipeWire tells the new one.
    pub fn set_level(&mut self, level: Level) {
        self.level = level;
        self.send_level();
    }

    fn send_level(&self) {
        // The scale of the volume controls of the desktops.
        let volume = self.level.position.clamp(0.0, 1.0).powi(3) as f32;
        let properties = vec![
            Property::new(
                spa::SPA_PROP_channelVolumes,
                Value::ValueArray(ValueArray::Float(vec![volume; 2])),
            ),
            Property::new(spa::SPA_PROP_mute, Value::Bool(self.level.is_muted)),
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
            self.system.set_param(ParamType::Props, 0, pod);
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
        self.chosen() == Some(SYSTEM)
    }

    /// Whether System is the default output in use.
    pub fn is_used(&self) -> bool {
        self.used.as_deref() == Some(SYSTEM)
    }

    /// Makes System the default output.
    pub fn choose_system(&mut self) {
        self.choose(Some(SYSTEM.into()));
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
        ObjectType::Node => Some(Found::Node(Seen {
            name: get(*keys::NODE_NAME)?.to_owned(),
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
                    if let Some(key) = key.filter(|_| subject == CORE) {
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
