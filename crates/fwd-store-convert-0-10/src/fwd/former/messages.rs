//! What an old store says of its messages that bears on how they are carried.

use crate::carry::c8df01cc::shapes::PropertyId;
use crate::carry::c8df01cc::survey::{Record, Survey};
use crate::fwd::former::kinds::{Kind, Kinds, PLACEMENT, PROJECT_OF};
use crate::fwd::former::own::Own;
use crate::fwd::refusal::Refusal;

/// What stands in the way of the messages among `kinds`: a component beside fwd's own on one of them, for
/// which there is no rule, and a store that has nowhere to put their projects.
pub fn refused(survey: &Survey, own: &Own, kinds: &Kinds) -> Vec<Refusal> {
    let is_message = |record: &&Record| kinds.kind(&record.id) == Some(Kind::Message);
    let messages = || survey.records.iter().filter(is_message);
    let in_another = messages().filter(|record| record.memberships.len() > 1);
    let mut refused: Vec<_> =
        in_another.map(|record| Refusal::MessageInAnotherComponent { record: record.id }).collect();
    if own.property(PLACEMENT, PROJECT_OF).is_none() && messages().next().is_some() {
        refused.push(Refusal::MessagesAndNoPlacement);
    }
    refused
}

/// How many messages were resolved and made active again since: an event clears the time under `resolved`
/// after an earlier one set it.
pub fn made_active_again(survey: &Survey, own: &Own) -> usize {
    let Some(resolved) = own.property(Kind::Message.component(), "resolved").map(PropertyId::EntityId) else {
        return 0;
    };
    survey.records.iter().filter(|record| was_cleared(record, &resolved)).count()
}

fn was_cleared(record: &Record, property: &PropertyId) -> bool {
    let writes = || record.writes.iter().filter(|write| write.property == *property);
    writes().filter(|write| write.value.is_none()).any(|cleared| {
        let before = record.before(&cleared.event);
        writes().any(|set| set.value.is_some() && before.contains(&set.event))
    })
}

#[cfg(test)]
mod tests;
