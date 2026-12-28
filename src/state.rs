//! The state tree of the device: a JUCE `ValueTree` and the messages of
//! `ValueTreeSynchroniser` that carry it. Decoding only: what oxicaster sends is
//! made in `settings`.
//!
//! Source of the format: OpenStentor d3a26ac (`crates/protocol`) and rodey
//! bc3e70a (`docs/PROTOCOL.md`), both from a RØDECaster Pro II. `SPEC.md` 3.3
//! says which parts are confirmed on a Streamer X.

use std::fmt;

use serde::ser::{Serialize, SerializeMap, Serializer};

const MAX_DEPTH: usize = 64;

/// Child indices from the root to a node.
pub type Path = Vec<usize>;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Void,
    Undefined,
    Int(i32),
    Int64(i64),
    Bool(bool),
    Double(f64),
    Text(String),
    Array(Vec<Value>),
    Binary(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub name: String,
    pub properties: Vec<(String, Value)>,
    pub children: Vec<Node>,
}

/// One message of the device.
#[derive(Debug)]
pub enum Message {
    State(Node),
    Change { path: Path, change: Change },
}

#[derive(Debug)]
pub enum Change {
    PropertySet { name: String, value: Value },
    PropertyRemoved { name: String },
    ChildAdded { index: usize, node: Node },
    ChildRemoved { index: usize },
    ChildMoved { from: usize, to: usize },
}

impl Message {
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut input = Input(bytes);
        let kind = input.byte()?;
        let message = if kind == 2 {
            Self::State(input.node(0)?)
        } else {
            let depth = input.count()?;
            if depth > MAX_DEPTH {
                return Err(DecodeError("a path is too deep"));
            }
            let path = (0..depth)
                .map(|_| input.index())
                .collect::<Result<_, _>>()?;
            let change = match kind {
                1 => Change::PropertySet {
                    name: input.text()?,
                    value: input.value(0)?,
                },
                3 => Change::ChildAdded {
                    index: input.index()?,
                    node: input.node(0)?,
                },
                4 => Change::ChildRemoved {
                    index: input.index()?,
                },
                5 => Change::ChildMoved {
                    from: input.index()?,
                    to: input.index()?,
                },
                6 => Change::PropertyRemoved {
                    name: input.text()?,
                },
                _ => return Err(DecodeError("unknown kind of message")),
            };
            Self::Change { path, change }
        };
        if !input.0.is_empty() {
            return Err(DecodeError("bytes left over after a message"));
        }
        Ok(message)
    }
}

impl Node {
    pub fn at(&self, path: &[usize]) -> Option<&Node> {
        path.iter()
            .try_fold(self, |node, index| node.children.get(*index))
    }

    fn at_mut(&mut self, path: &[usize]) -> Option<&mut Node> {
        path.iter()
            .try_fold(self, |node, index| node.children.get_mut(*index))
    }

    pub fn property(&self, name: &str) -> Option<&Value> {
        self.properties
            .iter()
            .find_map(|(n, value)| (n == name).then_some(value))
    }

    /// The name of this node, which is at `path`, with what tells it from others of
    /// the same name.
    pub fn label(&self, path: &[usize]) -> String {
        let id = ["inputId", "channelInputSource", "padIdx"]
            .into_iter()
            .find_map(|key| Some(format!(" {key}={}", self.property(key)?)))
            .unwrap_or_default();
        match path.last() {
            Some(index) => format!("{}{id} [{index}]", self.name),
            None => self.name.clone(),
        }
    }

    /// Applies a change below this node. False when it does not fit the tree,
    /// which is then unchanged.
    #[must_use]
    pub fn apply(&mut self, path: &[usize], change: Change) -> bool {
        let Some(node) = self.at_mut(path) else {
            return false;
        };
        let children = node.children.len();
        match change {
            Change::PropertySet { name, value } => {
                match node.properties.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, old)) => *old = value,
                    None => node.properties.push((name, value)),
                }
            }
            Change::PropertyRemoved { name } => {
                let Some(at) = node.properties.iter().position(|(n, _)| *n == name) else {
                    return false;
                };
                node.properties.remove(at);
            }
            Change::ChildAdded { index, node: child } if index <= children => {
                node.children.insert(index, child);
            }
            Change::ChildRemoved { index } if index < children => {
                node.children.remove(index);
            }
            Change::ChildMoved { from, to } if from < children && to < children => {
                let child = node.children.remove(from);
                node.children.insert(to, child);
            }
            _ => return false,
        }
        true
    }
}

/// How a change moves the children of a node.
#[derive(Clone, Copy)]
pub enum Shift {
    Added(usize),
    Removed(usize),
    Moved { from: usize, to: usize },
}

impl Shift {
    /// Where the node that was at `path` is after the children of `parent`
    /// shifted; `None` when it is gone.
    pub fn follow(self, parent: &[usize], mut path: Path) -> Option<Path> {
        let level = parent.len();
        if path.len() <= level || !path.starts_with(parent) {
            return Some(path);
        }
        let at = path[level];
        path[level] = match self {
            Self::Added(index) if index <= at => at + 1,
            Self::Removed(index) if index == at => return None,
            Self::Removed(index) if index < at => at - 1,
            Self::Moved { from, to } if from == at => to,
            Self::Moved { from, to } if from < at && at <= to => at - 1,
            Self::Moved { from, to } if to <= at && at < from => at + 1,
            _ => at,
        };
        Some(path)
    }
}

#[derive(Debug)]
pub struct DecodeError(&'static str);

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// The bytes not decoded yet. They come from the device and are not trusted.
struct Input<'a>(&'a [u8]);

impl<'a> Input<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], DecodeError> {
        let (taken, rest) = self
            .0
            .split_at_checked(len)
            .ok_or(DecodeError("a message ends too early"))?;
        self.0 = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let (taken, rest) = self
            .0
            .split_first_chunk()
            .ok_or(DecodeError("a message ends too early"))?;
        self.0 = rest;
        Ok(*taken)
    }

    fn byte(&mut self) -> Result<u8, DecodeError> {
        Ok(self.array::<1>()?[0])
    }

    /// JUCE's compressed int, where it must not be negative: a byte with the
    /// number of bytes and the sign in its top bit, then little-endian bytes.
    fn index(&mut self) -> Result<usize, DecodeError> {
        let len = usize::from(self.byte()?);
        if len > 4 {
            return Err(DecodeError("not a valid count"));
        }
        let mut bytes = [0; 4];
        bytes[..len].copy_from_slice(self.take(len)?);
        Ok(u32::from_le_bytes(bytes) as usize)
    }

    /// A number of items that follow. Each takes at least a byte, so a larger
    /// number than bytes left is wrong, and never reserves memory.
    fn count(&mut self) -> Result<usize, DecodeError> {
        let count = self.index()?;
        if count > self.0.len() {
            return Err(DecodeError("a message ends too early"));
        }
        Ok(count)
    }

    fn text(&mut self) -> Result<String, DecodeError> {
        let end = self
            .0
            .iter()
            .position(|b| *b == 0)
            .ok_or(DecodeError("a text has no end"))?;
        let text = String::from_utf8_lossy(self.take(end)?).into_owned();
        self.byte()?;
        Ok(text)
    }

    fn node(&mut self, depth: usize) -> Result<Node, DecodeError> {
        if depth > MAX_DEPTH {
            return Err(DecodeError("the state tree is too deep"));
        }
        let name = self.text()?;
        if name.is_empty() {
            return Err(DecodeError("a node has no name"));
        }
        let properties = (0..self.count()?)
            .map(|_| Ok((self.text()?, self.value(0)?)))
            .collect::<Result<_, _>>()?;
        let children = (0..self.count()?)
            .map(|_| self.node(depth + 1))
            .collect::<Result<_, _>>()?;
        Ok(Node {
            name,
            properties,
            children,
        })
    }

    /// JUCE's `var`: its size in bytes, a type marker, the content.
    fn value(&mut self, depth: usize) -> Result<Value, DecodeError> {
        if depth > MAX_DEPTH {
            return Err(DecodeError("a value is nested too deep"));
        }
        let size = self.count()?;
        if size == 0 {
            return Ok(Value::Void);
        }
        let mut body = Input(self.take(size)?);
        let value = match body.byte()? {
            1 => Value::Int(i32::from_le_bytes(body.array()?)),
            2 => Value::Bool(true),
            3 => Value::Bool(false),
            4 => Value::Double(f64::from_le_bytes(body.array()?)),
            5 => Value::Text(body.text()?),
            6 => Value::Int64(i64::from_le_bytes(body.array()?)),
            7 => Value::Array(
                (0..body.count()?)
                    .map(|_| body.value(depth + 1))
                    .collect::<Result<_, _>>()?,
            ),
            8 => Value::Binary(body.take(body.0.len())?.to_vec()),
            9 => Value::Undefined,
            _ => return Err(DecodeError("unknown type of value")),
        };
        if !body.0.is_empty() {
            return Err(DecodeError("a value is longer than its type"));
        }
        Ok(value)
    }
}

impl Value {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Void => "void",
            Self::Undefined => "undefined",
            Self::Int(_) => "int",
            Self::Int64(_) => "int64",
            Self::Bool(_) => "bool",
            Self::Double(_) => "double",
            Self::Text(_) => "string",
            Self::Array(_) => "array",
            Self::Binary(_) => "binary",
        }
    }
}

struct Hex<'a>(&'a [u8]);

impl fmt::Display for Hex<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

/// The value as the app shows it.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Void | Self::Undefined => f.write_str("-"),
            Self::Int(v) => v.fmt(f),
            Self::Int64(v) => v.fmt(f),
            Self::Bool(v) => v.fmt(f),
            Self::Double(v) => v.fmt(f),
            Self::Text(v) => write!(f, "{v:?}"),
            Self::Array(items) => {
                f.write_str("[")?;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    item.fmt(f)?;
                }
                f.write_str("]")
            }
            Self::Binary(bytes) => Hex(bytes).fmt(f),
        }
    }
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("type", self.kind())?;
        map.serialize_key("value")?;
        match self {
            Self::Void | Self::Undefined => map.serialize_value(&())?,
            Self::Int(v) => map.serialize_value(v)?,
            Self::Int64(v) => map.serialize_value(v)?,
            Self::Bool(v) => map.serialize_value(v)?,
            // JSON has no NaN and no infinity.
            Self::Double(v) if !v.is_finite() => map.serialize_value(&v.to_string())?,
            Self::Double(v) => map.serialize_value(v)?,
            Self::Text(v) => map.serialize_value(v)?,
            Self::Array(v) => map.serialize_value(v)?,
            Self::Binary(v) => map.serialize_value(&Hex(v).to_string())?,
        }
        map.end()
    }
}

/// Properties keep the order of the device, so that two dumps compare line by line.
struct Properties<'a>(&'a [(String, Value)]);

impl Serialize for Properties<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(name, value)| (name, value)))
    }
}

impl Serialize for Node {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(3))?;
        map.serialize_entry("name", &self.name)?;
        map.serialize_entry("properties", &Properties(&self.properties))?;
        map.serialize_entry("children", &self.children)?;
        map.end()
    }
}
