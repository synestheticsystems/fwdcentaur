//! A store of Ankurah c8df01cc as the events of Ankurah 0.10.2 that carry it, under a plan. Nothing is
//! written: this gives every record's events, the new id of every record and event, or all that refuses
//! the store.
//!
//! What the new format forces is changed, with what the plan says, and nothing else. A creation event no
//! longer names the system root, and an unknown author has another number, so every id is another; each
//! component, property, reference and parent is named by its new id. The nonce, the time, the generation,
//! the order of operations and every other value of an event are its own.

mod events;
mod findings;
mod history;
mod new_ids;
pub mod plan;
mod present;

use std::collections::HashMap;

use ankurah::proto::{self, EventId};
use ankurah::EntityId;

use self::events::Events;
use self::history::Arrivals;
use self::new_ids::NewIds;
use self::plan::Plan;
use super::c8df01cc::shapes::Id32;
use super::c8df01cc::store::StoredEvent;
use super::c8df01cc::survey::{Record, Survey};

pub use findings::cannot_carry::{AllRefused, CannotCarry, Refused, Role};
pub use findings::met::{AbsentReference, IdsInValues, Met, MissingValue, Tie};
pub use present::Present;

#[derive(Debug)]
pub struct Translation {
    /// Every carried record, in the order the old store first wrote them.
    pub records: Vec<CarriedRecord>,
    /// The new id of each carried record.
    pub record_ids: HashMap<Id32, EntityId>,
    /// The new id of each carried event.
    pub event_ids: HashMap<Id32, EventId>,
    pub met: Met,
}

#[derive(Debug, PartialEq)]
pub struct CarriedRecord {
    pub old: Id32,
    pub new: EntityId,
    /// In the order the survey has them: parents before children.
    pub events: Vec<CarriedEvent>,
}

#[derive(Debug, PartialEq)]
pub struct CarriedEvent {
    pub old: Id32,
    pub new: proto::Event,
}

#[derive(Debug, thiserror::Error)]
pub enum TranslationError {
    #[error("the store holds what cannot be carried:\n{0}")]
    Refused(AllRefused),
    #[error("record {0} was translated twice, and not alike: its id would be another at every run")]
    NotTwiceAlike(Id32),
}

impl Translation {
    /// Translates `survey` under `plan`, and once more to show that the result is a function of the two:
    /// an id is the hash of what is written, so that a second run gives every record the same one.
    pub fn of(survey: &Survey, plan: &Plan) -> Result<Self, TranslationError> {
        let first = Self::once(survey, plan).map_err(TranslationError::Refused)?;
        let second = Self::once(survey, plan).map_err(TranslationError::Refused)?;
        match first.records.iter().zip(&second.records).find(|(first, second)| first != second) {
            Some((record, _)) => Err(TranslationError::NotTwiceAlike(record.old)),
            None => Ok(first),
        }
    }

    /// The id in the new store of the record that a reference of the old one names, as references to it are
    /// carried: the same one where it names no record.
    pub fn reference(&self, old: &Id32) -> EntityId {
        self.record_ids.get(old).copied().unwrap_or(EntityId::from_bytes(old.0))
    }

    fn once(survey: &Survey, plan: &Plan) -> Result<Self, AllRefused> {
        let mut ids = NewIds::new(survey, plan);
        let mut met = Met::default();
        let mut refused = Vec::new();
        let carried: Vec<&Record> = survey.records.iter().filter(|record| ids.is_carried(&record.id)).collect();
        let mut translating: HashMap<Id32, Events> = HashMap::new();
        for record in &carried {
            refused.extend(of_the_state(record));
            refused.extend(history::strings_that_become_text(plan, record));
            let (arrivals, refused_for_them) = Arrivals::of(plan, record, &mut met);
            refused.extend(refused_for_them);
            history::ties(plan, record, &arrivals, &mut met);
            translating.insert(record.id, Events::of(record, arrivals));
        }

        let mut carry = |ids: &NewIds, record: &Record, event: &StoredEvent| {
            let events = translating.get_mut(&record.id).expect("a carried record");
            let new_id = events.carry(ids, event, &mut met);
            new_id.map_err(|refusal| refused.push(Refused { record: record.id, event: Some(event.id), refusal })).ok()
        };
        // Every creation event, and then the others, which can name any record: so what names a record finds
        // its new id, unless that record is refused.
        for nth in events::creations::in_order(&ids) {
            let record = &survey.records[nth];
            if let Some(new_id) = carry(&ids, record, record.genesis()) {
                ids.records.insert(record.id, new_id);
            }
        }
        for record in &carried {
            for event in &record.events[1..] {
                carry(&ids, record, event);
            }
        }
        refused.extend(met.ties.iter().filter_map(|tie| history::turned(tie, &translating[&tie.record].new_ids)));
        if !refused.is_empty() {
            return Err(AllRefused(refused));
        }

        let mut translation = Self { records: Vec::new(), record_ids: ids.records, event_ids: HashMap::new(), met };
        for record in carried {
            let Events { carried: events, new_ids, .. } = translating.remove(&record.id).expect("a carried record");
            translation.event_ids.extend(new_ids);
            let new = translation.record_ids[&record.id];
            translation.records.push(CarriedRecord { old: record.id, new, events });
        }
        Ok(translation)
    }
}

/// What a record's state holds beside what its events gave it. The state is worked out anew, so it would
/// be lost unsaid.
fn of_the_state(record: &Record) -> Vec<Refused> {
    let mut refusals = Vec::new();
    if !record.state.attestations.is_empty() {
        refusals.push(CannotCarry::StateAttested);
    }
    let backends = record.state.buffers.iter().map(|(backend, _)| backend);
    let other = backends.filter(|backend| !["lww", "yrs"].contains(&backend.as_str()));
    refusals.extend(other.map(|backend| CannotCarry::StateBackend(backend.clone())));
    refusals.into_iter().map(|refusal| Refused { record: record.id, event: None, refusal }).collect()
}

#[cfg(test)]
mod tests;
