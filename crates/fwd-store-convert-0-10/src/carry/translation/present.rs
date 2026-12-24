//! What a carried record holds once all of its new events are applied, for whoever must know before a store is
//! written whether a reader of it will find what it needs.

use std::collections::{BTreeMap, BTreeSet};

use ankurah::proto::{EventId, Membership};
use ankurah::{ComponentId, PropertyId, Value};
use yrs::updates::decoder::Decode;
use yrs::{Doc, GetString, ReadTxn, Transact, Update};

use super::CarriedRecord;
use crate::carry::change::entries_of;

#[derive(Debug)]
pub struct Present {
    pub components: BTreeSet<ComponentId>,
    /// The last-writer-wins values. A cleared one is not among them.
    pub values: BTreeMap<PropertyId, Value>,
    texts: Doc,
}

impl Present {
    pub fn value(&self, property: &PropertyId) -> Option<&Value> {
        self.values.get(property)
    }

    /// The text of `property`: none where nothing was ever written into it, and empty where all of it was
    /// deleted.
    pub fn text(&self, property: &PropertyId) -> Option<String> {
        let read = self.texts.transact();
        read.get_text(property.to_string().as_str()).map(|text| text.get_string(&read))
    }
}

impl CarriedRecord {
    pub fn present(&self) -> Present {
        let mut components = BTreeSet::new();
        // By Ankurah's rule: the highest generation stands, and then the highest event id; of two writes in
        // one event, the later.
        let mut standing: BTreeMap<PropertyId, ((u32, EventId), Option<Value>)> = BTreeMap::new();
        let texts = Doc::new();
        for event in self.events.iter().map(|event| &event.new) {
            let operations = event.operations();
            components.extend(operations.memberships().map(|Membership::Add(component)| *component));
            let rank = (event.generation(), event.id());
            for (property, value) in operations.backend_operations("lww").flat_map(entries_of) {
                if standing.get(&property).is_none_or(|(last, _)| *last <= rank) {
                    standing.insert(property, (rank.clone(), value));
                }
            }
            for change in operations.backend_operations("yrs") {
                let update = Update::decode_v2(&change.diff).expect("a change that was read as it was written");
                texts.transact_mut().apply_update(update).expect("a change of a record whose events come in order");
            }
        }
        let values = standing.into_iter().filter_map(|(property, (_, value))| Some((property, value?))).collect();
        Present { components, values, texts }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::carry::c8df01cc::made::{change, Made};
    use crate::carry::c8df01cc::shapes::{BackendOperation, Clock, Operation, PropertyId as Old, Value as OldValue};
    use crate::carry::plan::Plan;
    use crate::carry::translation::Translation;

    #[test]
    fn the_later_generation_stands_and_in_one_event_the_later_change_and_a_cleared_value_is_none() {
        let mut made = Made::with_a_root();
        let (kind, a) = made.component("kind", "a");
        let [b, c] = ["b", "c"].map(|name| made.property(kind, name, "lww", "string"));
        let string = |string: &str| Some(OldValue::String(string.into()));
        let record = made.record(&[kind], &[(a, string("first")), (b, string("first")), (c, string("first"))]);
        let twice = [change(&[(b, string("second"))]), change(&[(b, string("third"))])];
        let operations = twice.map(|diff| BackendOperation { diff }).into();
        let second = made.update_of(record, vec![Operation::Backend { backend: "lww".into(), operations }]);
        // It does not know of the second, and is of the same generation as that and of a lower one than the last.
        made.update_after(Clock(vec![(1, record)]), record, &[], &[(a, string("beside"))]);
        made.update_after(Clock(vec![(2, second)]), record, &[], &[(a, string("last")), (c, None)]);

        let plan = Plan { not_carried: [(made.root, "system root")].into(), ..Plan::default() };
        let translation = Translation::of(&made.survey().unwrap(), &plan).unwrap();
        let new = |property| {
            let Old::EntityId(id) = property else { panic!("a property of Ankurah's own") };
            PropertyId::EntityId(translation.record_ids[&id])
        };
        let present = translation.records.iter().find(|carried| carried.old == record).unwrap().present();
        let expected = [(new(a), Value::String("last".into())), (new(b), Value::String("third".into()))];
        assert_eq!(present.values, expected.into());
        assert_eq!(present.components.len(), 1);
        assert_eq!(present.text(&new(a)), None);
    }
}
