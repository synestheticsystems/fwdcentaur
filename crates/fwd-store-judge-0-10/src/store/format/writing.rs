//! Writes what the judge holds in its own shape as a format stores it, for the tests that make a store.

use serde::Serialize;

use super::{encode, Format, CHANGE_VERSION, STATE_VERSION};
use crate::store::file::EventRow;
use crate::store::{Clock, Component, Event, Values};

pub trait Writing: Format {
    /// The event as it is stored, under the id that the format's rule gives it, whatever id it has here.
    fn event_row(event: &Event) -> EventRow;
    fn values_buffer(values: &Values) -> Vec<u8>;
    fn component_key(component: Component) -> Vec<u8>;
}

/// A clock as both formats write it.
pub fn clock_text(clock: &Clock) -> String {
    let named: Vec<(u32, String)> = clock.iter().map(|(generation, id)| (*generation, id.to_string())).collect();
    serde_json::to_string(&named).unwrap()
}

pub fn nothing_attested() -> Vec<u8> {
    encode(&Vec::<Vec<u8>>::new()).unwrap()
}

pub(super) fn change_of(entries: &impl Serialize) -> Vec<u8> {
    encode(&(CHANGE_VERSION, encode(entries).unwrap())).unwrap()
}

pub(super) fn state_of(values: &impl Serialize) -> Vec<u8> {
    let mut buffer = vec![STATE_VERSION];
    buffer.extend(encode(values).unwrap());
    buffer
}
