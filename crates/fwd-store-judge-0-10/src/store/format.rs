//! Reads a store's file into the judge's own shape. What the two stored formats have in common is
//! here; how each encodes an event, a value and a key is in a module of its own. Whatever is stored must
//! decode and must encode back to the very bytes that stand there.

use std::collections::{BTreeMap, BTreeSet};

use serde::de::DeserializeOwned;
use serde::Serialize;

use super::file::{
    name_of_row, EventRow, FileError, StateRow, StoreFile, COMPONENT_TABLES, EVENTS, MEMBERSHIPS, RECORDS,
};
use super::{Clock, Component, ComponentTable, Edit, Event, Id, State, Store, TextError, Values};
use crate::findings::{Check, Findings, Side};

mod new;
mod old;
#[cfg(test)]
mod writing;

#[cfg(test)]
pub use new::column_key;
pub use new::{property_of_column, NewFormat};
pub use old::OldFormat;
#[cfg(test)]
pub use writing::{clock_text, nothing_attested, Writing};

/// The names both formats write their two ways of keeping values by.
const LAST_WRITER_WINS: &str = "lww";
const TEXT: &str = "yrs";

/// The version of a last-writer-wins change and of a state of such values, the same in both formats.
const CHANGE_VERSION: u8 = 2;
const STATE_VERSION: u8 = 0xA2;

/// Why something stored cannot be read. No message says anything of a value.
#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("it is not of its shape")]
    Shape,
    #[error("its bytes are not those that writing it again gives")]
    NotAsWritten,
    #[error("an id in it is none")]
    Id,
    #[error("it is of a version that this format does not have")]
    Version,
    #[error("it holds a value under the id of the record itself")]
    IdSet,
    #[error("it keeps values in a way that this format does not have")]
    Backend,
    #[error("it holds a kind of reference that nothing of fwd's writes")]
    Reference,
    #[error(transparent)]
    Text(#[from] TextError),
}

/// How a stored format encodes what a store holds.
pub trait Format {
    fn event(row: &EventRow) -> Result<Event, DecodeError>;
    fn clock(text: &str) -> Result<Clock, DecodeError>;
    fn values(buffer: &[u8]) -> Result<Values, DecodeError>;
    fn texts(buffer: &[u8]) -> Result<BTreeMap<Id, String>, DecodeError>;
    /// A component as the engine's tables name it.
    fn component(key: &[u8]) -> Result<Component, DecodeError>;
}

/// Reads the store in `file`. What does not decode is a finding and is left out.
pub fn read<F: Format>(file: &StoreFile, side: Side, findings: &mut Findings) -> Result<Store, FileError> {
    let mut unreadable = |id: &str, what: String, error: DecodeError| {
        findings.in_store(Check::Undecodable, side, Id::from_text(id), Some(format!("{what}: {error}")));
    };
    // What a second row would replace unseen: the record it is of, what it is, and the component, where it is of one.
    // It is kept once however often the row stands there, and so is the name that is made for it.
    let mut twice = BTreeSet::new();
    let mut events = Vec::new();
    for (place, row) in (1..).zip(file.events()?) {
        match F::event(&row) {
            Ok(event) => events.push(event),
            Err(error) => unreadable(&row.id, name_of_row(EVENTS, place), error),
        }
    }
    let mut states = BTreeMap::new();
    for (place, row) in (1..).zip(file.states()?) {
        match state::<F>(&row) {
            Ok((id, state)) => {
                if states.insert(id, state).is_some() {
                    twice.insert((Some(id), "a state", None));
                }
            }
            Err(error) => unreadable(&row.id, name_of_row(RECORDS, place), error),
        }
    }
    let mut tables = BTreeMap::new();
    let present = file.other_tables(side)?;
    for (place, (key, name)) in (1..).zip(file.component_tables()?) {
        let component = match F::component(&key) {
            Ok(component) => component,
            Err(error) => {
                let what = format!("{}, the key of the table {name}", name_of_row(COMPONENT_TABLES, place));
                unreadable("", what, error);
                continue;
            }
        };
        let mut ids = Vec::new();
        // The engine names a component's table before it makes it, so a table can be missing.
        let listed = if present.contains(&name) { file.ids_in(&name)? } else { Vec::new() };
        for (place, id) in (1..).zip(listed) {
            match Id::from_text(&id) {
                Some(id) => ids.push(id),
                None => unreadable("", name_of_row(&name, place), DecodeError::Id),
            }
        }
        if tables.insert(component, ComponentTable { name, ids }).is_some() {
            twice.insert((None, "the table of", Some(component)));
        }
    }
    let mut memberships: BTreeMap<Component, BTreeSet<Id>> = BTreeMap::new();
    for (place, (id, key)) in (1..).zip(file.memberships()?) {
        match (Id::from_text(&id), F::component(&key)) {
            (Some(record), Ok(component)) => {
                if !memberships.entry(component).or_default().insert(record) {
                    twice.insert((Some(record), "a membership in", Some(component)));
                }
            }
            (None, _) => unreadable(&id, name_of_row(MEMBERSHIPS, place), DecodeError::Id),
            (_, Err(error)) => unreadable(&id, name_of_row(MEMBERSHIPS, place), error),
        }
    }
    let store = Store::new(events, states, tables, memberships);
    for (record, what, component) in twice {
        let name = match component {
            Some(component) => format!("{what} {}", store.catalog.name_of_component(component)),
            None => what.to_owned(),
        };
        findings.in_store(Check::RecordedTwice, side, record, Some(name));
    }
    Ok(store)
}

fn state<F: Format>(row: &StateRow) -> Result<(Id, State), DecodeError> {
    let id = Id::from_text(&row.id).ok_or(DecodeError::Id)?;
    let mut state = State { head: F::clock(&row.head)?, attested: attested(&row.attestations)?, ..State::default() };
    for (backend, buffer) in decode::<BTreeMap<String, Vec<u8>>>(&row.buffers)? {
        match backend.as_str() {
            LAST_WRITER_WINS => state.values = F::values(&buffer)?,
            TEXT => {
                state.texts = F::texts(&buffer)?;
                state.edit = Edit::read(&buffer)?;
                state.text_bytes = buffer;
            }
            _ => return Err(DecodeError::Backend),
        }
    }
    Ok((id, state))
}

/// Whether anything is attested in `bytes`: a list of attestations, each a run of bytes.
fn attested(bytes: &[u8]) -> Result<bool, DecodeError> {
    Ok(!decode::<Vec<Vec<u8>>>(bytes)?.is_empty())
}

/// What `bytes` encode, which must be all of them and the only way to write it.
fn decode<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Result<T, DecodeError> {
    let decoded: T = bincode::deserialize(bytes).map_err(|_| DecodeError::Shape)?;
    if encode(&decoded)? != bytes {
        return Err(DecodeError::NotAsWritten);
    }
    Ok(decoded)
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>, DecodeError> {
    bincode::serialize(value).map_err(|_| DecodeError::Shape)
}

/// The values of a state buffer after its first byte, which says its version.
fn state_values(buffer: &[u8]) -> Result<&[u8], DecodeError> {
    match buffer.split_first() {
        Some((&STATE_VERSION, values)) => Ok(values),
        _ => Err(DecodeError::Version),
    }
}

/// The entries of a last-writer-wins change, which stand in it as bytes beside their version.
fn change_entries(bytes: &[u8]) -> Result<Vec<u8>, DecodeError> {
    match decode::<(u8, Vec<u8>)>(bytes)? {
        (CHANGE_VERSION, entries) => Ok(entries),
        _ => Err(DecodeError::Version),
    }
}

#[cfg(test)]
mod tests;
