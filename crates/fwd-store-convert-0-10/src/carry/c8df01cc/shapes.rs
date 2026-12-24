//! The stored shapes of Ankurah c8df01cc, written by hand from its sources, since no crate of that
//! revision is linked: a second Ankurah in one program would tie the tool to a git revision that fwd
//! has left. What keeps them right is that every store proves them anew: a blob must encode back to
//! its bytes, and an event's id must be the hash of what was decoded.
//!
//! Each shape names the file of that revision it copies. Binary shapes are bincode 1.3 with its
//! default options (fixed-width integers, little endian, a `u32` variant index, a `u64` length),
//! which is what `bincode::serialize` wrote there.

use std::fmt;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// `proto/src/data.rs:12`; the same bytes in 0.10.2.
pub const GENESIS_TAG: &[u8] = b"org.ankurah.genesis.v0";
/// `proto/src/data.rs:15`; the same bytes in 0.10.2.
pub const EVENT_TAG: &[u8] = b"org.ankurah.event.v0";

/// `core/src/property/backend/lww.rs:18`.
pub const LWW_DIFF_VERSION: u8 = 2;
/// `core/src/property/backend/lww.rs:20`.
pub const LWW_STATE_VERSION: u8 = 0xA2;

/// The 32 bytes of an entity id or an event id. Both are written as 32 raw bytes in binary and
/// as unpadded URL-safe base64 in text (`core-types/src/entity_id.rs:191-210`,
/// `proto/src/data.rs:123-149`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Id32(pub [u8; 32]);

impl Id32 {
    pub fn to_base64(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0)
    }

    pub fn from_base64(text: &str) -> Result<Self, ShapeError> {
        let not_an_id = || ShapeError::Id(text.to_owned());
        // This decoder takes no second spelling of the same bytes, which is not an id Ankurah wrote.
        let bytes = URL_SAFE_NO_PAD.decode(text).map_err(|_| not_an_id())?;
        Ok(Self(bytes.try_into().map_err(|_| not_an_id())?))
    }
}

impl fmt::Debug for Id32 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_base64())
    }
}

impl fmt::Display for Id32 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_base64())
    }
}

/// `proto/src/author.rs:17-25`. 0.10.2 has no `Root`, so `Unknown` is 2 here and 1 there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AuthorId {
    Id(Id32),
    Root,
    Unknown,
}

/// `core-types/src/model_id.rs:9-18`. 0.10.2 has no `System`, so each later variant is one lower there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SystemModel {
    System,
    Model,
    Property,
    ModelProperty,
}

/// `core-types/src/model_id.rs:47-55`. Its hand-written binary form is variant index
/// and payload (`:63-67`), which is what the derive writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ModelId {
    EntityId(Id32),
    System(SystemModel),
}

/// `core-types/src/property_id.rs:10-32`. 0.10.2 has no `Item`, so each later variant is one lower there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SystemProperty {
    Item,
    Label,
    Name,
    MintedFor,
    Backend,
    ValueType,
    TargetModel,
    Model,
    Property,
    Optional,
}

impl SystemProperty {
    /// `core-types/src/property_id.rs:36-49`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Item => "item",
            Self::Label => "label",
            Self::Name => "name",
            Self::MintedFor => "minted_for",
            Self::Backend => "backend",
            Self::ValueType => "value_type",
            Self::TargetModel => "target_model",
            Self::Model => "model",
            Self::Property => "property",
            Self::Optional => "optional",
        }
    }

    pub const ALL: [Self; 10] = [
        Self::Item,
        Self::Label,
        Self::Name,
        Self::MintedFor,
        Self::Backend,
        Self::ValueType,
        Self::TargetModel,
        Self::Model,
        Self::Property,
        Self::Optional,
    ];
}

/// `core-types/src/property_id.rs:75-83`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PropertyId {
    Id,
    EntityId(Id32),
    System(SystemProperty),
}

impl PropertyId {
    /// The inverse of [`fmt::Display`], as `core-types/src/property_id.rs:99-111`. A
    /// collaborative text keys each text by this spelling (`core/src/property/backend/yrs.rs:42-46`).
    pub fn parse(text: &str) -> Result<Self, ShapeError> {
        if text == "id" {
            return Ok(Self::Id);
        }
        if let Some(system) = SystemProperty::ALL.into_iter().find(|p| p.as_str() == text) {
            return Ok(Self::System(system));
        }
        Id32::from_base64(text).map(Self::EntityId)
    }
}

impl fmt::Display for PropertyId {
    /// `core-types/src/property_id.rs:85-93`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Id => f.write_str("id"),
            Self::EntityId(id) => fmt::Display::fmt(id, f),
            Self::System(property) => f.write_str(property.as_str()),
        }
    }
}

/// `core-types/src/value.rs:23-46`. `Json` is kept as the bytes Ankurah stored (it
/// wrote `serde_json::to_vec` of the value as a byte vector, `:8-20`), so that decoding and
/// encoding again gives the stored bytes whatever they hold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Value {
    I16(i16),
    I32(i32),
    I64(i64),
    F64(f64),
    Bool(bool),
    String(String),
    EntityId(Id32),
    Object(Vec<u8>),
    Binary(Vec<u8>),
    Json(Vec<u8>),
}

/// `proto/src/data.rs:461-466`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendOperation {
    pub diff: Vec<u8>,
}

/// `proto/src/data.rs:455-459`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Membership {
    Add(ModelId),
}

/// `proto/src/data.rs:437-448`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    Backend { backend: String, operations: Vec<BackendOperation> },
    Membership(Membership),
}

/// `proto/src/data.rs:174-206`. 0.10.2's creation event has no `system`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventBody {
    Genesis { system: Option<Id32>, nonce: [u8; 32], timestamp: u64, author: AuthorId, operations: Vec<Operation> },
    Update { nonce: [u8; 32], timestamp: u64, author: AuthorId, operations: Vec<Operation> },
}

impl EventBody {
    pub fn is_genesis(&self) -> bool {
        matches!(self, Self::Genesis { .. })
    }

    pub fn nonce(&self) -> &[u8; 32] {
        match self {
            Self::Genesis { nonce, .. } | Self::Update { nonce, .. } => nonce,
        }
    }

    pub fn timestamp(&self) -> u64 {
        match self {
            Self::Genesis { timestamp, .. } | Self::Update { timestamp, .. } => *timestamp,
        }
    }

    pub fn author(&self) -> AuthorId {
        match self {
            Self::Genesis { author, .. } | Self::Update { author, .. } => *author,
        }
    }

    pub fn operations(&self) -> &[Operation] {
        match self {
            Self::Genesis { operations, .. } | Self::Update { operations, .. } => operations,
        }
    }
}

/// A causal frontier as Ankurah stored it in text: `[[generation, "event id"], …]`
/// (`proto/src/clock.rs:8-12, 92-94`; the SQLite engine writes it with `serde_json`,
/// `storage/sqlite/src/engine/transaction.rs:37, 183`). Entries are ordered by event id.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Clock(pub Vec<(u32, Id32)>);

impl Clock {
    pub fn from_json(text: &str) -> Result<Self, ShapeError> {
        let raw: Vec<(u32, String)> =
            serde_json::from_str(text).map_err(|error| ShapeError::Clock { text: text.to_owned(), error })?;
        let entries = raw
            .into_iter()
            .map(|(generation, id)| Ok((generation, Id32::from_base64(&id)?)))
            .collect::<Result<Vec<_>, ShapeError>>()?;
        let clock = Self(entries);
        // Ankurah sorts by event id, refuses generation 0 and refuses an id twice (`clock.rs:78-90`).
        if clock.0.iter().any(|(generation, _)| *generation == 0) {
            return Err(ShapeError::ClockGeneration(text.to_owned()));
        }
        if !clock.0.windows(2).all(|pair| pair[0].1 < pair[1].1) {
            return Err(ShapeError::ClockOrder(text.to_owned()));
        }
        if clock.to_json() != text {
            return Err(ShapeError::ClockSpelling(text.to_owned()));
        }
        Ok(clock)
    }

    pub fn to_json(&self) -> String {
        let raw: Vec<(u32, String)> = self.0.iter().map(|(generation, id)| (*generation, id.to_base64())).collect();
        serde_json::to_string(&raw).expect("a list of numbers and strings")
    }

    /// One above the greatest generation named; 1 when empty (`proto/src/clock.rs:47`).
    pub fn child_generation(&self) -> u32 {
        self.0.iter().map(|(generation, _)| *generation).max().unwrap_or(0).saturating_add(1)
    }
}

/// The id of an event, by that revision's own rule (`proto/src/data.rs:28-66, 288-297`). For a
/// creation event this is also the record's id.
pub fn event_id(entity_id: &Id32, parent: &Clock, body: &EventBody) -> Id32 {
    let mut hasher = Sha256::new();
    match body {
        EventBody::Genesis { system, nonce, timestamp, author, operations } => {
            hasher.update(GENESIS_TAG);
            hasher.update(bin(system));
            hasher.update(bin(nonce));
            hasher.update(bin(timestamp));
            hasher.update(bin(author));
            hasher.update(bin(operations));
        }
        EventBody::Update { nonce, timestamp, author, operations } => {
            hasher.update(EVENT_TAG);
            hasher.update(bin(entity_id));
            hasher.update(bin(author));
            hasher.update(bin(nonce));
            hasher.update(bin(timestamp));
            hasher.update(bin(operations));
            hasher.update(bin(&parent.0));
        }
    }
    Id32(hasher.finalize().into())
}

/// Bincode of one hashed field.
fn bin<T: Serialize>(value: &T) -> Vec<u8> {
    bincode::serialize(value).expect("a stored shape encodes")
}

/// The wrapper around a last-writer-wins change (`core/src/property/backend/lww.rs:100-104`;
/// the same in 0.10.2). Its fields are private there: nothing promises this shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LwwDiff {
    pub version: u8,
    pub data: Vec<u8>,
}

/// What `LwwDiff::data` holds: a map from property to its new value, `None` for cleared
/// (`lww.rs:112-122`). Kept as the list of pairs the map was written as, so that its stored
/// order can be checked.
pub type LwwChanges = Vec<(PropertyId, Option<Value>)>;

/// `core/src/property/backend/lww.rs:45-49`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteRank {
    pub generation: u32,
    pub event_id: Id32,
}

/// `core/src/property/backend/lww.rs:106-110`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommittedEntry {
    pub value: Option<Value>,
    pub rank: WriteRank,
}

/// A last-writer-wins state buffer after its version byte (`lww.rs:189-190`): each property's
/// present value and the write that set it.
pub type LwwState = Vec<(PropertyId, CommittedEntry)>;

/// A record's state buffers by backend name (`proto/src/data.rs:485-486`).
pub type StateBuffers = Vec<(String, Vec<u8>)>;

/// The attestations beside an event or a state (`proto/src/auth.rs`): a list of byte strings.
pub type AttestationSet = Vec<Vec<u8>>;

/// Why stored bytes or text are not what Ankurah c8df01cc wrote.
#[derive(Debug, thiserror::Error)]
pub enum ShapeError {
    #[error("{what} does not decode: {error}")]
    Decode { what: &'static str, error: bincode::Error },
    #[error("{what} decodes, but encodes back to other bytes")]
    NotExact { what: &'static str },
    #[error("{0:?} is not an id: 32 bytes in unpadded URL-safe base64, in its one canonical spelling")]
    Id(String),
    #[error("{text:?} is not a clock: {error}")]
    Clock { text: String, error: serde_json::Error },
    #[error("the clock {0:?} names generation 0")]
    ClockGeneration(String),
    #[error("the clock {0:?} is not in strictly rising order of event ids")]
    ClockOrder(String),
    #[error("the clock {0:?} is not spelled as Ankurah spells one")]
    ClockSpelling(String),
    #[error("a last-writer-wins change of version {0}, where only {LWW_DIFF_VERSION} is known")]
    ChangeVersion(u8),
    #[error("a last-writer-wins state with no byte in it")]
    EmptyState,
    #[error("a last-writer-wins state of version {0:#04x}, where only {LWW_STATE_VERSION:#04x} is known")]
    StateVersion(u8),
    #[error("the properties of a last-writer-wins map are not in strictly rising order")]
    PropertyOrder,
}

/// Decode `bytes` and require that encoding the result gives the same bytes. Bincode's plain
/// `deserialize` accepts trailing bytes; this does not.
pub fn decode_exact<T: DeserializeOwned + Serialize>(what: &'static str, bytes: &[u8]) -> Result<T, ShapeError> {
    let value: T = bincode::deserialize(bytes).map_err(|error| ShapeError::Decode { what, error })?;
    let back = bincode::serialize(&value).map_err(|error| ShapeError::Decode { what, error })?;
    if back != bytes {
        return Err(ShapeError::NotExact { what });
    }
    Ok(value)
}

/// Decode one last-writer-wins change of an event.
pub fn decode_lww_diff(diff: &[u8]) -> Result<LwwChanges, ShapeError> {
    let LwwDiff { version, data } = decode_exact("a last-writer-wins change", diff)?;
    if version != LWW_DIFF_VERSION {
        return Err(ShapeError::ChangeVersion(version));
    }
    let changes: LwwChanges = decode_exact("the map of a last-writer-wins change", &data)?;
    require_map_order(changes.iter().map(|(property, _)| property))?;
    Ok(changes)
}

/// Decode a last-writer-wins state buffer.
pub fn decode_lww_state(buffer: &[u8]) -> Result<LwwState, ShapeError> {
    let (version, payload) = buffer.split_first().ok_or(ShapeError::EmptyState)?;
    if *version != LWW_STATE_VERSION {
        return Err(ShapeError::StateVersion(*version));
    }
    let state: LwwState = decode_exact("a last-writer-wins state", payload)?;
    require_map_order(state.iter().map(|(property, _)| property))?;
    Ok(state)
}

/// Ankurah wrote these lists from a `BTreeMap`, so their keys rise strictly.
fn require_map_order<'a>(keys: impl Iterator<Item = &'a PropertyId>) -> Result<(), ShapeError> {
    let keys: Vec<&PropertyId> = keys.collect();
    if keys.windows(2).all(|pair| pair[0] < pair[1]) {
        Ok(())
    } else {
        Err(ShapeError::PropertyOrder)
    }
}

#[cfg(test)]
mod tests;
