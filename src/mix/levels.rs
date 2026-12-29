//! Measures how loud the Virtual sources and the Monitor are. A device that nobody is
//! shown gets a copy of their sound behind the faders. Only its peaks are kept.
//!
//! The device has a connection of its own. PipeWire lets a connection that sets up a
//! device wait until that has answered, so nobody can do it for himself.

use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use pipewire::core::CoreRc;
use pipewire::keys;
use pipewire::node::Node;
use pipewire::properties::properties;
use pipewire::spa::param::ParamType;
use pipewire::spa::param::audio::{AudioFormat, AudioInfoRaw};
use pipewire::spa::pod::serialize::GenError;
use pipewire::spa::pod::serialize::PodSerializer;
use pipewire::spa::pod::{Object, Pod, Property, Value};
use pipewire::spa::sys as spa;
use pipewire::spa::utils::Direction;
use pipewire::stream::{StreamFlags, StreamListener, StreamRc};

use super::MOST;
use super::graph::SIDES;
use crate::sound::{SILENCE, falling};

/// The time between two levels: 30 a second, like the other live displays.
const PACE: Duration = Duration::from_nanos(1_000_000_000 / 30);

/// How long too loud a moment is told, so that it can be read.
const HOLD: Duration = Duration::from_secs(2);

/// The slot of the Monitor, behind those of the Virtual sources.
pub const MONITOR: usize = MOST;

const SLOTS: usize = MOST + 1;

const CHANNELS: usize = SLOTS * SIDES;

/// The highest samples since they were taken last, from 0. The thread of the sound
/// writes them and must never wait. For such numbers, the order of the bits is
/// that of the numbers.
#[derive(Default)]
struct Peaks {
    slots: [AtomicU32; SLOTS],
    /// Of all Virtual sources together.
    sum: AtomicU32,
}

impl Peaks {
    fn add(&self, sound: &[u8]) {
        let mut slots = [0.0_f32; SLOTS];
        let mut highest = 0.0_f32;
        for frame in sound.as_chunks::<4>().0.as_chunks::<CHANNELS>().0 {
            let mut sum = [0.0; SIDES];
            let sounds = frame.as_chunks::<SIDES>().0;
            for (i, (slot, sides)) in slots.iter_mut().zip(sounds).enumerate() {
                for (sum, sample) in sum.iter_mut().zip(sides) {
                    let sample = f32::from_le_bytes(*sample);
                    // Leaves out what is not a number.
                    *slot = slot.max(sample.abs());
                    if i != MONITOR {
                        *sum += sample;
                    }
                }
            }
            highest = sum
                .iter()
                .fold(highest, |highest, sum| highest.max(sum.abs()));
        }
        for (kept, new) in self.slots.iter().zip(slots) {
            kept.fetch_max(new.to_bits(), Ordering::Relaxed);
        }
        self.sum.fetch_max(highest.to_bits(), Ordering::Relaxed);
    }
}

fn take(peak: &AtomicU32) -> f32 {
    f32::from_bits(peak.swap(0, Ordering::Relaxed))
}

/// The name of the device in PipeWire.
pub const NAME: &str = "oxicaster.levels";

/// A sample for each side of each slot.
fn sound(format: AudioFormat) -> AudioInfoRaw {
    let mut sound = AudioInfoRaw::new();
    sound.set_format(format);
    sound.set_channels(CHANNELS as u32);
    // None of them is left or right of anything, or they would be mixed.
    let mut positions = [0; spa::SPA_AUDIO_MAX_CHANNELS as usize];
    let names = spa::SPA_AUDIO_CHANNEL_AUX0..;
    for (position, name) in positions.iter_mut().zip(names).take(CHANNELS) {
        *position = name;
    }
    sound.set_position(positions);
    sound
}

fn format(sound: AudioInfoRaw, id: ParamType) -> Object {
    Object {
        type_: spa::SPA_TYPE_OBJECT_Format,
        id: id.as_raw(),
        properties: sound.into(),
    }
}

fn written(object: Object) -> Result<Vec<u8>, GenError> {
    let (written, _) = PodSerializer::serialize(Cursor::new(Vec::new()), &Value::Object(object))?;
    Ok(written.into_inner())
}

/// Gives the device its ports, from another connection than its own. The session
/// manager does that for normal ones.
pub fn open_ports(device: &Node) {
    let mut sound = sound(AudioFormat::F32P);
    // The ports have the rate of PipeWire whatever stands here, but 0.3 wants one.
    sound.set_rate(48_000);
    let id = |key, id| Property::new(key, Value::Id(pipewire::spa::utils::Id(id)));
    let config = Object {
        type_: spa::SPA_TYPE_OBJECT_ParamPortConfig,
        id: ParamType::PortConfig.as_raw(),
        properties: vec![
            id(
                spa::SPA_PARAM_PORT_CONFIG_direction,
                spa::SPA_DIRECTION_INPUT,
            ),
            id(
                spa::SPA_PARAM_PORT_CONFIG_mode,
                spa::SPA_PARAM_PORT_CONFIG_MODE_dsp,
            ),
            Property::new(
                spa::SPA_PARAM_PORT_CONFIG_format,
                Value::Object(format(sound, ParamType::Format)),
            ),
        ],
    };
    if let Ok(config) = written(config)
        && let Some(config) = Pod::from_bytes(&config)
    {
        device.set_param(ParamType::PortConfig, 0, config);
    }
}

pub struct Levels {
    _listener: StreamListener<()>,
    stream: StreamRc,
    peaks: Arc<Peaks>,
    /// In dBFS, by slot.
    now: [f32; SLOTS],
    too_loud_until: Option<Instant>,
    next: Instant,
}

impl Levels {
    /// Makes the device. Each fader is wired to the two ports of its slot.
    pub fn new(core: CoreRc) -> Result<Self, pipewire::Error> {
        let properties = properties! {
            *keys::NODE_NAME => NAME,
            // As with the faders, a class that nobody knows: with that of a recording,
            // desktops would say that oxicaster listens.
            *keys::MEDIA_CLASS => "oxicaster/Levels",
        };
        let stream = StreamRc::new(core, NAME, properties)?;
        let peaks = Arc::new(Peaks::default());
        let heard = peaks.clone();
        let listener = stream
            .add_local_listener::<()>()
            .process(move |stream, ()| {
                let Some(mut buffer) = stream.dequeue_buffer() else {
                    return;
                };
                let Some(data) = buffer.datas_mut().first_mut() else {
                    return;
                };
                let chunk = data.chunk();
                let from = chunk.offset() as usize;
                let to = from + chunk.size() as usize;
                if let Some(sound) = data.data().and_then(|data| data.get(from..to)) {
                    heard.add(sound);
                }
            })
            .register()?;

        let format = written(format(sound(AudioFormat::F32LE), ParamType::EnumFormat))
            .map_err(|_| pipewire::Error::CreationFailed)?;
        let format = Pod::from_bytes(&format).ok_or(pipewire::Error::CreationFailed)?;
        stream.connect(
            Direction::Input,
            None,
            StreamFlags::MAP_BUFFERS | StreamFlags::RT_PROCESS,
            &mut [format],
        )?;
        Ok(Self {
            _listener: listener,
            stream,
            peaks,
            now: [SILENCE; SLOTS],
            too_loud_until: None,
            next: Instant::now(),
        })
    }

    /// Its id in PipeWire, once that has made it.
    pub fn id(&self) -> u32 {
        self.stream.node_id()
    }

    /// When `turn` has to come.
    pub fn next(&self) -> Instant {
        self.next
    }

    /// Takes the new levels when it is time. `volume` is that of the device all Virtual
    /// sources play into, which counts before the sound is cut off.
    pub fn turn(&mut self, volume: f32) {
        let time = Instant::now();
        if time < self.next {
            return;
        }
        self.next = time + PACE;
        for (now, peak) in self.now.iter_mut().zip(&self.peaks.slots) {
            *now = falling(take(peak), *now);
        }
        if take(&self.peaks.sum) * volume > 1.0 {
            self.too_loud_until = Some(time + HOLD);
        }
        self.too_loud_until.take_if(|until| time >= *until);
    }

    pub fn now(&self, slot: usize) -> f32 {
        self.now[slot]
    }

    pub fn is_too_loud(&self) -> bool {
        self.too_loud_until.is_some()
    }
}

impl Drop for Levels {
    fn drop(&mut self) {
        // Ends what the thread of the sound does, before the listener goes.
        let _ = self.stream.disconnect();
    }
}
