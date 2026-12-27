//! What a carried record holds, beside the old one: each event, each description after the events that set it,
//! and what stands at present.

use crate::definitions::{DefinitionTable, Translation};
use crate::findings::Findings;
use crate::store::{Id, Store};

use super::added::Holds;
use super::pairing::Pairing;

mod descriptions;
mod events;
mod messages;
mod present;
mod values;

use descriptions::Descriptions;
use messages::Messages;
use values::ValueRules;
pub use values::{AbsentReference, JsonIds};

/// What was met on the way that is carried as it is, for the report.
pub struct CarriedAsItIs {
    /// References to records that the old store does not hold.
    pub absent_references: Vec<AbsentReference>,
    /// The old messages whose status alone says that they were resolved.
    pub resolved_at_no_time: Vec<Id>,
}

pub fn check(
    (old, new): (&Store, &Store),
    pairing: &Pairing,
    translation: &Translation<'_>,
    table: &DefinitionTable,
    holds: &Holds<'_>,
    findings: &mut Findings,
) -> CarriedAsItIs {
    let mut values = ValueRules::new(old, new, translation);
    let descriptions = Descriptions::of(old, table);
    let messages = Messages::of(old, table);
    events::check(old, new, pairing, translation, (&descriptions, &messages), &mut values, findings);
    descriptions.check(old, new, pairing, findings);
    let resolved_at_no_time = messages.check(old, findings);
    present::check(old, new, pairing, translation, (&descriptions, &messages, holds), &values, findings);
    CarriedAsItIs { absent_references: values.finish(findings), resolved_at_no_time }
}
