//! What the new store will hold, with what the conversion adds to what it carries, and whether fwd can read
//! it. All of it is known before the store is begun.

mod absent;
pub mod bound;
pub mod inventory;
mod messages;
mod selections;
mod whole_reads;

use ankurah::ComponentId;

pub use self::absent::Absent;
use self::absent::FormerIds;
use self::bound::Limits;
use self::inventory::{Beside, Inventory};
pub use self::messages::Messages;
use self::whole_reads::WholeReads;
use super::commons;
use super::former::holds::Holds;
use super::former::kinds::{Kind, Kinds};
use super::former::known::MIGRATED;
use super::former::own::Own;
use super::refusal::Refusal;
use crate::carry::new_store::MintedComponent;
use crate::carry::translation::Translation;

#[derive(Debug)]
pub struct Expected {
    /// The components of the Commons that are bound in the new store.
    pub commons: Vec<MintedComponent>,
    pub inventory: Inventory,
    pub messages: Messages,
    pub absent: Vec<Absent>,
}

impl Expected {
    /// What the new store holds, or everything that fwd would miss in it where it can read no more than `limits`.
    pub fn of(
        own: &Own,
        kinds: &Kinds,
        holds: &Holds,
        translation: &Translation,
        limits: Limits,
    ) -> Result<Self, Vec<Refusal>> {
        let mut refused = Vec::new();
        let reads = WholeReads::of(own, translation);
        let mut messages = Messages::of(own, translation);
        let mut former_ids = FormerIds::of(own, translation);
        for record in &translation.records {
            let Some(kind) = kinds.kind(&record.old) else { continue };
            let present = record.present();
            refused.extend(reads.lacking(kind, record.old, &present));
            match kind {
                Kind::Message => messages.count(&present),
                Kind::FormerId => former_ids.add(&present),
                _ => {}
            }
        }
        messages.selections.count_comments_of_holds(holds.standing.len());

        let members = translation.records.iter().flat_map(|record| &record.events);
        let members = members.flat_map(|event| event.new.operations().memberships());
        let members = members.filter_map(|ankurah::proto::Membership::Add(component)| match component {
            ComponentId::EntityId(id) => Some(*id),
            ComponentId::System(_) => None,
        });
        let commons = commons::bound(&members.collect());
        let beside = Beside {
            carried_records: translation.records.len(),
            carried_events: translation.event_ids.len(),
            commons_definitions: commons.iter().map(|component| component.definitions().len()).sum(),
            has_the_mark: own.component(MIGRATED).is_some(),
        };
        let inventory = Inventory::of(kinds, holds, beside);
        refused.extend(bound::passed(&inventory.by_kind, limits.of_a_kind));
        refused.extend(messages.selections.without_a_holder(inventory.records(), limits.in_a_statement));
        match refused.is_empty() {
            true => Ok(Self {
                commons,
                inventory,
                messages,
                absent: former_ids.of_each(&translation.met.absent_references),
            }),
            false => Err(refused),
        }
    }
}

#[cfg(test)]
mod tests;
