//! One record's events, each become one event of Ankurah 0.10.2.

pub(super) mod creations;
mod value;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ankurah::proto::{self, BackendOperation, EventId};
use ankurah::{ComponentId, EntityId, PropertyId, Value};

use self::value::Values;
use super::findings::cannot_carry::CannotCarry;
use super::findings::met::Met;
use super::history::Arrivals;
use super::new_ids::{is_of, NewIds, Target, To};
use super::CarriedEvent;
use crate::carry::c8df01cc::shapes::{self as old, decode_lww_diff, Id32};
use crate::carry::c8df01cc::store::StoredEvent;
use crate::carry::c8df01cc::survey::Record;
use crate::carry::change::{batch, last_writer_wins, rekeyed, text_keys, WrittenText};
use crate::carry::translation::plan::Constant;

/// A record whose events are being translated, and what those translated so far have made of it.
pub(super) struct Events<'a> {
    pub record: &'a Record,
    pub carried: Vec<CarriedEvent>,
    /// The new id of each event that is carried so far.
    pub new_ids: HashMap<Id32, EventId>,
    arrivals: Arrivals<'a>,
    components: BTreeSet<ComponentId>,
    /// Each new property that an event wrote under, with the old one it stands for.
    properties: BTreeMap<PropertyId, old::PropertyId>,
    /// The strings that become texts.
    texts: Option<WrittenText>,
}

impl<'a> Events<'a> {
    pub fn of(record: &'a Record, arrivals: Arrivals<'a>) -> Self {
        Self {
            record,
            carried: Vec::new(),
            new_ids: HashMap::new(),
            arrivals,
            components: BTreeSet::new(),
            properties: BTreeMap::new(),
            texts: None,
        }
    }

    /// Carries `event`, the parents of which come first, and gives the new id of the record.
    pub fn carry(&mut self, ids: &NewIds, event: &StoredEvent, met: &mut Met) -> Result<EntityId, CannotCarry> {
        let new = self.translate(ids, event, met)?;
        let record = new.entity_id;
        self.new_ids.insert(event.id, new.id());
        self.carried.push(CarriedEvent { old: event.id, new });
        Ok(record)
    }

    /// The new event for `event`, with its own nonce and its own time.
    fn translate(&mut self, ids: &NewIds, event: &StoredEvent, met: &mut Met) -> Result<proto::Event, CannotCarry> {
        if !event.attestations.is_empty() {
            return Err(CannotCarry::Attested);
        }
        // Ankurah numbers this case anew, and it has no root any longer.
        let author = match event.body.author() {
            old::AuthorId::Unknown => proto::AuthorId::Unknown,
            old::AuthorId::Root => return Err(CannotCarry::AuthorIsRoot),
            old::AuthorId::Id(id) => return Err(CannotCarry::AuthorIsNamed(id)),
        };
        let operations = self.operations(ids, event, met)?;
        match &event.body {
            old::EventBody::Genesis { system: _, nonce, timestamp, .. } => {
                if operations.memberships().next().is_none() {
                    return Err(CannotCarry::CreationWithoutComponent);
                }
                Ok(proto::Event::genesis_from_parts(*nonce, *timestamp, author, operations))
            }
            old::EventBody::Update { nonce, timestamp, .. } => {
                if operations.is_empty() {
                    return Err(CannotCarry::NothingLeft);
                }
                let parent = |(generation, id): &(u32, Id32)| match self.new_ids.get(id) {
                    Some(new) => Ok((*generation, new.clone())),
                    None => Err(CannotCarry::ParentNotCarried(*id)),
                };
                let parents = event.parent.0.iter().map(parent).collect::<Result<Vec<_>, _>>()?;
                met.events_with_several_parents += usize::from(parents.len() > 1);
                Ok(proto::Event {
                    entity_id: *ids
                        .records
                        .get(&self.record.id)
                        .ok_or(CannotCarry::ParentNotCarried(self.record.id))?,
                    parent: proto::Clock::new(parents).expect("a clock as old as the generations it was read with"),
                    body: proto::EventBody::Update { nonce: *nonce, timestamp: *timestamp, author, operations },
                })
            }
        }
    }

    /// The same operations in the same order, one for one, but for what a component brings, for a string
    /// that becomes a text, and for a component that comes with a value, which is added last.
    fn operations(
        &mut self,
        ids: &NewIds,
        event: &StoredEvent,
        met: &mut Met,
    ) -> Result<proto::OperationSet, CannotCarry> {
        let mut new = Vec::new();
        let mut backends: Vec<&str> = Vec::new();
        for operation in event.body.operations() {
            match operation {
                old::Operation::Membership(old::Membership::Add(component)) => {
                    for component in ids.components(component)? {
                        new.push(self.add_to(component)?);
                    }
                }
                old::Operation::Backend { backend, operations } => {
                    backends.push(backend);
                    met.batches_of_several_changes += usize::from(operations.len() > 1);
                    match backend.as_str() {
                        "lww" => new.extend(self.last_writer_wins_batch(ids, event, operations, met)?),
                        "yrs" => new.push(self.text_batch(ids, operations)?),
                        other => return Err(CannotCarry::Backend(other.to_owned())),
                    }
                }
            }
        }
        let arriving: Vec<_> = self.arrivals.at(&event.id).collect();
        for component in arriving {
            new.push(self.add_to(ComponentId::EntityId(ids.new_component(component)?))?);
        }
        backends.sort();
        met.events_with_several_batches_of_a_backend += usize::from(backends.windows(2).any(|two| two[0] == two[1]));
        Ok(proto::OperationSet(new))
    }

    fn add_to(&mut self, component: ComponentId) -> Result<proto::Operation, CannotCarry> {
        match self.components.insert(component) {
            true => Ok(proto::Operation::Membership(proto::Membership::Add(component))),
            false => Err(CannotCarry::ComponentTwice(component.to_string())),
        }
    }

    /// The batch for `changes`, and directly after it the one that writes a string of theirs as text. One
    /// that nothing is left in is left out.
    fn last_writer_wins_batch(
        &mut self,
        ids: &NewIds,
        event: &StoredEvent,
        changes: &[old::BackendOperation],
        met: &mut Met,
    ) -> Result<Vec<proto::Operation>, CannotCarry> {
        let mut new = Vec::new();
        let mut written = Vec::new();
        for change in changes {
            let old_entries = decode_lww_diff(&change.diff)?;
            if old_entries.is_empty() {
                return Err(CannotCarry::EmptyChange);
            }
            let mut entries: BTreeMap<PropertyId, Option<Value>> = BTreeMap::new();
            for (property, value) in &old_entries {
                let Target { to, backend, value_type } = ids.target(property)?;
                if backend != "lww" {
                    return Err(CannotCarry::BackendNotDeclared { property: *property, backend: "lww" });
                }
                if self.arrivals.leave_out(property, &event.id) {
                    continue;
                }
                let mut values = Values { ids, record: self.record, event: event.id, met };
                let value = value.as_ref().map(|value| values.translate(property, value)).transpose()?;
                if value.as_ref().is_some_and(|value| !is_of(value, value_type)) {
                    return Err(CannotCarry::KindNotDeclared { property: *property, declared: value_type.to_owned() });
                }
                if let Some(Constant { property: beside, value: constant }) = self.arrivals.constant_beside(property) {
                    let beside = ids.new_property(beside)?;
                    self.stands_for(beside, *property)?;
                    entries.insert(beside, value.is_some().then(|| constant.clone()));
                }
                match to {
                    To::Property(to) => {
                        self.stands_for(to, *property)?;
                        entries.insert(to, value);
                    }
                    To::Text(to) => {
                        self.stands_for(to, *property)?;
                        written.extend(self.string_as_text(property, &to, value)?);
                    }
                }
            }
            if !entries.is_empty() {
                new.push(last_writer_wins(&entries)?);
            }
        }
        Ok([("lww", new), ("yrs", written)]
            .into_iter()
            .filter(|(_, changes)| !changes.is_empty())
            .map(|(backend, changes)| batch(backend, changes))
            .collect())
    }

    /// The change that makes `value`, a string or none, the text of `to`; none where that is its text.
    fn string_as_text(
        &mut self,
        property: &old::PropertyId,
        to: &PropertyId,
        value: Option<Value>,
    ) -> Result<Option<BackendOperation>, CannotCarry> {
        let string = match value {
            Some(Value::String(string)) => string,
            Some(_) => return Err(CannotCarry::NoStringForText(*property)),
            None => String::new(),
        };
        let texts = self.texts.get_or_insert_default();
        let change = texts.replace(to, &string);
        match texts.text(to) == string {
            true => Ok(change),
            false => Err(CannotCarry::TextIsNotTheString(*property)),
        }
    }

    fn text_batch(&mut self, ids: &NewIds, changes: &[old::BackendOperation]) -> Result<proto::Operation, CannotCarry> {
        let mut new = Vec::new();
        for change in changes {
            let mut keys = BTreeMap::new();
            for key in text_keys(&change.diff)? {
                let property = old::PropertyId::parse(&key)?;
                match ids.target(&property)? {
                    Target { to: To::Property(to), backend: "yrs", .. } => {
                        self.stands_for(to, property)?;
                        keys.insert(key, to.to_string());
                    }
                    _ => return Err(CannotCarry::BackendNotDeclared { property, backend: "yrs" }),
                }
            }
            new.push(BackendOperation { diff: rekeyed(&change.diff, &keys)? });
        }
        Ok(batch("yrs", new))
    }

    /// Two old properties of one record must not become one new one: each would write over the other.
    fn stands_for(&mut self, new: PropertyId, old: old::PropertyId) -> Result<(), CannotCarry> {
        let first = *self.properties.entry(new).or_insert(old);
        match first == old {
            true => Ok(()),
            false => Err(CannotCarry::TwoPropertiesBecomeOne { first, second: old, new }),
        }
    }
}
