//! The order in which creation events are translated. A record's new id is the hash of its translated
//! creation event, and that event names other records by their new ids, so those come first.

use std::collections::HashSet;

use super::value::records_named;
use crate::carry::c8df01cc::shapes::{ModelId, Operation, PropertyId, Value};
use crate::carry::c8df01cc::survey::{memberships_of, Record};
use crate::carry::change::text_keys;
use crate::carry::translation::new_ids::NewIds;
use crate::carry::translation::plan::NewDefinition;

/// The records, by their place in the survey, whose new ids the creation event of `record` needs. What
/// cannot be told is left out: the translation of the event refuses it.
fn needs(ids: &NewIds, record: &Record) -> Vec<usize> {
    let creation = record.genesis();
    let mut needs = Vec::new();
    for component in memberships_of(&creation.body) {
        if let ModelId::EntityId(id) = component {
            needs.push(id);
            needs.extend(ids.plan.brings.get(&id).into_iter().flatten().filter_map(NewDefinition::old));
        }
    }
    let needs_property = |property: &PropertyId, needs: &mut Vec<_>| {
        if let PropertyId::EntityId(id) = property {
            needs.push(*id);
            needs.extend(ids.plan.moved.get(id).and_then(|moved| moved.to().old()));
            for coming in ids.plan.comes_with.iter().filter(|coming| coming.value == *id) {
                needs.extend(coming.component.old());
                needs.extend(coming.constant.as_ref().and_then(|constant| constant.property.old()));
            }
        }
    };
    for write in record.writes.iter().filter(|write| write.event == creation.id) {
        needs_property(&write.property, &mut needs);
        match &write.value {
            Some(Value::EntityId(id)) => needs.push(*id),
            Some(value) => needs.extend(records_named(ids, &write.property, value)),
            None => {}
        }
    }
    for operation in creation.body.operations() {
        let Operation::Backend { backend, operations } = operation else { continue };
        if backend != "yrs" {
            continue;
        }
        for key in operations.iter().filter_map(|change| text_keys(&change.diff).ok()).flatten() {
            if let Ok(property) = PropertyId::parse(&key) {
                needs_property(&property, &mut needs);
            }
        }
    }
    needs.iter().filter(|id| ids.is_carried(id)).filter_map(|id| ids.survey.index.get(id).copied()).collect()
}

/// The carried records by their place in the survey, each after those its creation event needs.
pub(in crate::carry::translation) fn in_order(ids: &NewIds) -> Vec<usize> {
    let carried = (0..ids.survey.records.len()).filter(|nth| ids.is_carried(&ids.survey.records[*nth].id));
    each_after_its_needs(carried, |nth| needs(ids, &ids.survey.records[nth]))
}

/// `all`, each after what it needs. Two that need each other come in some order: no creation events do,
/// since each would hold a hash of the other.
fn each_after_its_needs(all: impl Iterator<Item = usize>, needs: impl Fn(usize) -> Vec<usize>) -> Vec<usize> {
    let mut order = Vec::new();
    let mut met = HashSet::new();
    for one in all {
        if !met.insert(one) {
            continue;
        }
        // Not by recursion: a chain of records of which each names the next can be as long as the store.
        let mut open = vec![(one, needs(one).into_iter())];
        while let Some((_, needed)) = open.last_mut() {
            match needed.next() {
                Some(next) if met.insert(next) => open.push((next, needs(next).into_iter())),
                Some(_) => {}
                None => order.extend(open.pop().map(|(done, _)| done)),
            }
        }
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_comes_after_all_it_needs_however_long_the_chain() {
        let needs = |nth: usize| match nth {
            0 => vec![100_000, 3],
            1 => vec![0, 2],
            2 | 3 => vec![],
            nth => vec![nth - 1],
        };
        let order = each_after_its_needs(0..100_001, needs);
        assert_eq!(order.len(), 100_001);
        let mut place = vec![0; order.len()];
        order.iter().enumerate().for_each(|(at, nth)| place[*nth] = at);
        for nth in 0..order.len() {
            assert!(needs(nth).into_iter().all(|need| place[need] < place[nth]), "{nth} comes before one it needs");
        }
    }

    #[test]
    fn two_that_need_each_other_are_not_waited_for_without_end() {
        assert_eq!(each_after_its_needs(0..2, |nth| vec![1 - nth]), [1, 0]);
    }
}
