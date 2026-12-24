//! Which old event became which new one. An event keeps its nonce when it is carried over, and nothing else
//! gives a nonce twice, so two events with one nonce are partners, and so are the records that two
//! partnered creation events made.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::findings::{Check, Findings, Pair, Side};
use crate::store::{Clock, Event, Id, Store};

pub struct Pairing {
    /// Each old event with its partner.
    pub events: BTreeMap<Id, Id>,
    /// Each old record with its partner.
    pub records: BTreeMap<Id, Id>,
    new_records: BTreeSet<Id>,
}

impl Pairing {
    pub fn has_new_record(&self, new: Id) -> bool {
        self.new_records.contains(&new)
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
/// one place of its history.
pub fn pair(old: &Store, new: &Store, findings: &mut Findings) -> Pairing {
    let new_by_nonce = by_nonce(new, Side::New, Check::NewNonceShared, findings);
    let old_by_nonce = by_nonce(old, Side::Old, Check::OldNonceShared, findings);
    let mut pairing = Pairing { events: BTreeMap::new(), records: BTreeMap::new(), new_records: BTreeSet::new() };
    for (nonce, event) in old_by_nonce {
        let Some(partner) = new_by_nonce.get(nonce) else { continue };
        pairing.events.insert(event.id, partner.id);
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
        if old.records[record].events.len() != new.records[partner].events.len() {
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
