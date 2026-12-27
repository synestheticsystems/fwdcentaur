//! What a carried record holds once all of its new events are applied, for whoever must know before a store is
//! written whether a reader of it will find what it needs.

use std::collections::{BTreeMap, BTreeSet};

use ankurah::proto::{Event, Membership};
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
    /// What a record holds that has `events`, which stand with parents before children.
    pub fn of<'a>(events: impl IntoIterator<Item = &'a Event>) -> Self {
        let mut components = BTreeSet::new();
        // As by Ankurah's rule, the last write in this order stands.
        let mut events: Vec<&Event> = events.into_iter().collect();
        events.sort_by_cached_key(|event| (event.generation(), event.id()));
        let mut standing: BTreeMap<PropertyId, Option<Value>> = BTreeMap::new();
        let texts = Doc::new();
        for event in events {
            let operations = event.operations();
            components.extend(operations.memberships().map(|Membership::Add(component)| *component));
            standing.extend(operations.backend_operations("lww").flat_map(entries_of));
            for change in operations.backend_operations("yrs") {
                let update = Update::decode_v2(&change.diff).expect("a change that was read as it was written");
                texts.transact_mut().apply_update(update).expect("a change of a record whose events come in order");
            }
        }
        let values = standing.into_iter().filter_map(|(property, value)| Some((property, value?))).collect();
        Self { components, values, texts }
    }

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
    /// What it holds once it is carried, and before anything is added to it.
    pub fn present(&self) -> Present {
        Present::of(self.events.iter().map(|event| &event.new))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::carry::c8df01cc::made::{change, Made};
    use crate::carry::c8df01cc::shapes::{BackendOperation, Clock, Operation, PropertyId as Old, Value as OldValue};
    use crate::carry::translation::plan::Plan;
    use crate::carry::translation::Translation;

    #[test]
    fn the_last_write_stands_and_of_two_in_one_event_the_later_and_a_cleared_value_is_none() {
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
