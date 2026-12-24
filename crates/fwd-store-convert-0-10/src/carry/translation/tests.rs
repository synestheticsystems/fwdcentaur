//! Stores written row by row, and the fixture's, translated under plans written by hand.

mod arrivals;
mod definitions;
mod events;
mod texts;
mod values;
mod whole;

use std::collections::BTreeMap;

use ankurah::core::property::backend::{PropertyBackend, YrsBackend};
use ankurah::proto;
use ankurah::{ComponentId, EntityId, PropertyId, Value};

use super::*;
use crate::carry::c8df01cc::made::Made;
use crate::carry::c8df01cc::shapes as old;
use crate::carry::change::last_writer_wins;
use crate::carry::plan::Plan;

/// A plan that says no more than that the system root is not carried.
fn root_aside(root: Id32) -> Plan {
    Plan { not_carried: [(root, "system root")].into(), ..Plan::default() }
}

/// The store of `made` under `plan`, which carries it.
fn carried(made: &Made, plan: &Plan) -> Translation {
    Translation::of(&made.survey().unwrap(), plan).unwrap_or_else(|error| panic!("{error}"))
}

/// The store of `made` read with its records in the other order. Ankurah promises none among them, and so
/// each stands before those that it names.
fn turned(made: &Made) -> Survey {
    let mut survey = made.survey().unwrap();
    survey.records.reverse();
    survey.index = survey.records.iter().enumerate().map(|(nth, record)| (record.id, nth)).collect();
    survey
}

/// What refuses `survey` under `plan`.
fn refusals(survey: &Survey, plan: &Plan) -> Vec<Refused> {
    match Translation::of(survey, plan) {
        Err(TranslationError::Refused(refusals)) => refusals.0,
        other => panic!("not refused: {:?}", other.map(|translation| translation.met)),
    }
}

/// What refuses the store of `made` under `plan`, of which there is one thing.
fn refusal(made: &Made, plan: &Plan) -> Refused {
    let mut refused = refusals(&made.survey().unwrap(), plan);
    assert_eq!(refused.len(), 1, "{refused:?}");
    refused.remove(0)
}

macro_rules! assert_refused {
    ($refused:expr, $event:expr, $($refusal:tt)+) => {{
        let refused = $refused;
        assert_eq!(refused.event, Some($event));
        assert!(matches!(&refused.refusal, $($refusal)+), "{refused}");
    }};
}
use assert_refused;

impl Translation {
    /// The new event for the event `old`.
    fn event(&self, old: &Id32) -> &proto::Event {
        let mut events = self.records.iter().flat_map(|record| &record.events);
        &events.find(|event| event.old == *old).expect("a carried event").new
    }

    /// The property that stands for `old`, a property that a node made.
    fn property(&self, old: old::PropertyId) -> PropertyId {
        let old::PropertyId::EntityId(id) = old else { panic!("a property of Ankurah's own") };
        PropertyId::EntityId(self.record_ids[&id])
    }

    /// Adds a record to the component that stands for `old`, one that a node made.
    fn adds(&self, old: old::ModelId) -> proto::Operation {
        let old::ModelId::EntityId(id) = old else { panic!("a component of Ankurah's own") };
        adds(self.record_ids[&id])
    }
}

/// An id of the new store that stands for nothing of the old one.
fn new_id(byte: u8) -> EntityId {
    EntityId::from_bytes([byte; 32])
}

fn id_of(property: old::PropertyId) -> Id32 {
    let old::PropertyId::EntityId(id) = property else { panic!("a property of Ankurah's own") };
    id
}

fn component_id(component: old::ModelId) -> Id32 {
    let old::ModelId::EntityId(id) = component else { panic!("a component of Ankurah's own") };
    id
}

fn adds(component: EntityId) -> proto::Operation {
    proto::Operation::Membership(proto::Membership::Add(ComponentId::EntityId(component)))
}

fn sets<const N: usize>(entries: [(PropertyId, Option<Value>); N]) -> proto::Operation {
    batch("lww", vec![last_writer_wins(&BTreeMap::from(entries)).unwrap()])
}

fn batch(backend: &str, operations: Vec<proto::BackendOperation>) -> proto::Operation {
    proto::Operation::Backend { backend: backend.into(), operations }
}

/// The change that writes `text` under `property`, as Ankurah wrote it into the old store.
fn text(property: old::PropertyId, text: &str) -> Vec<u8> {
    let backend = YrsBackend::new();
    backend.insert(&PropertyId::EntityId(EntityId::from_bytes(id_of(property).0)), 0, text).unwrap();
    backend.to_operations().unwrap().unwrap().remove(0).diff
}

fn string(string: &str) -> Option<old::Value> {
    Some(old::Value::String(string.into()))
}

fn new_string(string: &str) -> Option<Value> {
    Some(Value::String(string.into()))
}
