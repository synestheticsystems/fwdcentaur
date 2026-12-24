//! Which old event became which new one. An event keeps its nonce when it is carried over, and nothing else
//! gives a nonce twice, so two events with one nonce are partners, and so are the records that two
//! partnered creation events made.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::findings::{Check, Findings, Pair, Side};
use crate::store::{Clock, Event, Id, Store};

#[derive(Default)]
pub struct Pairing {
    /// Each old event with its partner.
    pub events: BTreeMap<Id, Id>,
    /// Each old record with its partner.
    pub records: BTreeMap<Id, Id>,
    new_events: BTreeSet<Id>,
    new_records: BTreeSet<Id>,
}

/// An old event and its partner, with the records they are events of.
pub struct EventPair {
    pub old: Id,
    pub new: Id,
    /// The generation that the new event stands at.
    pub generation: u32,
    pub old_record: Id,
    pub new_record: Id,
}

impl EventPair {
    pub fn of((old, new): (&Event, &Event)) -> Self {
        Self { old: old.id, new: new.id, generation: new.generation(), old_record: old.record, new_record: new.record }
    }
}

impl Pairing {
    pub fn has_new_record(&self, new: Id) -> bool {
        self.new_records.contains(&new)
    }

    /// The events of a new record that no old event became, in the order of its history.
    pub fn added_events<'a>(&'a self, new: &'a Store, record: Id) -> impl Iterator<Item = &'a Event> {
        new.events_of(&new.records[&record]).filter(|event| !self.new_events.contains(&event.id))
    }

    /// Every pair of events, in the order the old ones were stored.
    pub fn of_events<'a>(&'a self, old: &'a Store, new: &'a Store) -> impl Iterator<Item = (&'a Event, &'a Event)> {
        old.events.iter().filter_map(|event| Some((event, new.event(*self.events.get(&event.id)?)?)))
    }

    /// The partners of the events in an old clock, at the same generations, or `None` where one has none.
    pub fn clock(&self, old: &Clock) -> Option<Clock> {
        let partner = |(generation, event): &(u32, Id)| Some((*generation, *self.events.get(event)?));
        let mut clock: Clock = old.iter().map(partner).collect::<Option<_>>()?;
        clock.sort_unstable_by_key(|(_, event)| *event);
        Some(clock)
    }
}

/// Makes the pairs, and checks that what is paired is one kind of event of one record at one time and in
/// one place of its history. A new record has as many events as the old one, and one more where `has_one_more`
/// says so of the old one.
pub fn pair(old: &Store, new: &Store, has_one_more: impl Fn(Id) -> bool, findings: &mut Findings) -> Pairing {
    let new_by_nonce = by_nonce(new, Side::New, Check::NewNonceShared, findings);
    let old_by_nonce = by_nonce(old, Side::Old, Check::OldNonceShared, findings);
    let mut pairing = Pairing::default();
    for (nonce, event) in old_by_nonce {
        let Some(partner) = new_by_nonce.get(nonce) else { continue };
        pairing.events.insert(event.id, partner.id);
        pairing.new_events.insert(partner.id);
        if event.is_creation() && partner.is_creation() {
            pairing.records.insert(event.record, partner.record);
            pairing.new_records.insert(partner.record);
        }
    }
    for (event, partner) in pairing.of_events(old, new) {
        let mut differs = |check| findings.between(check, Pair { old: event.id, new: partner.id });
        if event.is_creation() != partner.is_creation() {
            differs(Check::PartnersOfDifferentKinds);
        }
        if event.timestamp != partner.timestamp {
            differs(Check::TimestampsDiffer);
        }
        if pairing.records.get(&event.record) != Some(&partner.record) {
            differs(Check::RecordsNotPartners);
        }
        if pairing.clock(&event.parents).as_ref() != Some(&partner.parents) {
            differs(Check::ParentsNotPartners);
        }
    }
    for (record, partner) in &pairing.records {
        if old.records[record].events.len() + usize::from(has_one_more(*record)) != new.records[partner].events.len() {
            findings.between(Check::NumberOfEventsDiffers, Pair { old: *record, new: *partner });
        }
    }
    findings.count("pairs of events", pairing.events.len() as u64);
    findings.count("pairs of records", pairing.records.len() as u64);
    pairing
}

/// The store's events by their nonces; of two with one nonce, the first that was stored.
fn by_nonce<'a>(
    store: &'a Store,
    side: Side,
    shared: Check,
    findings: &mut Findings,
) -> HashMap<&'a [u8; 32], &'a Event> {
    let mut by_nonce = HashMap::with_capacity(store.events.len());
    for event in &store.events {
        if by_nonce.contains_key(&event.nonce) {
            findings.in_store(shared, side, Some(event.id), None);
        } else {
            by_nonce.insert(&event.nonce, event);
        }
    }
    by_nonce
}

#[cfg(test)]
mod tests;
