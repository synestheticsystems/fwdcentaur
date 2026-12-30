//! What becomes of the fixture's records under fwd's plan.

mod by_fwd;
mod found;
mod messages;

use std::collections::{BTreeMap, BTreeSet};

use ankurah::{PropertyId, Value};

use super::*;
use crate::carry::c8df01cc::shapes::{Id32, PropertyId as Old, Value as OldValue};
use crate::carry::c8df01cc::survey::Record;
use crate::carry::change::entries_of;
use crate::carry::translation::CarriedRecord;
use crate::fwd::former::kinds::Kind;
use crate::testing::converted::FIXTURE;
use crate::testing::fixture;
use crate::testing::made_store::MadeStore;

/// The carried records of the fixture that are in the component labelled `label`.
fn members(names: &MadeStore, label: &str) -> Vec<&'static Record> {
    let component = names.component(label);
    let carried = |record: &&Record| FIXTURE.conversion.translation.record_ids.contains_key(&record.id);
    FIXTURE.old.records.iter().filter(carried).filter(|record| record.memberships.contains(&component)).collect()
}

/// A store with its conversion.
struct MadeConversion {
    store: MadeStore,
    conversion: Conversion,
}

impl MadeConversion {
    fn of(store: MadeStore) -> Self {
        Self { conversion: store.converted(), store }
    }

    fn record(&self, old: Id32) -> &CarriedRecord {
        self.conversion.translation.records.iter().find(|record| record.old == old).expect("a carried record")
    }

    /// The property in whose place the one that `name` names is, where its values did not move.
    fn property(&self, name: &str) -> PropertyId {
        let Old::EntityId(old) = self.store.property(name) else { unreachable!() };
        PropertyId::EntityId(self.conversion.translation.record_ids[&old])
    }
}

#[test]
fn every_entry_under_hold_stays_in_its_event_and_so_do_the_reasons_that_stand_nowhere_else() {
    let converted = MadeConversion::of(MadeStore::new());
    let hold = converted.property("task.hold");
    let old_hold = converted.store.property("task.hold");
    let mut entries = 0;
    let mut reasons: BTreeMap<Id32, Vec<String>> = BTreeMap::new();
    for record in &converted.store.fixture.records {
        for write in record.writes.iter().filter(|write| write.property == old_hold) {
            let carried = converted.record(record.id).events.iter().find(|event| event.old == write.event).unwrap();
            let mut new = carried.new.operations().backend_operations("lww").flat_map(entries_of);
            let value = new.find(|(property, _)| *property == hold).expect("an entry under `hold`").1;
            let expected = write.value.as_ref().map(|value| match value {
                OldValue::String(reason) => reason.clone(),
                other => panic!("{other:?}"),
            });
            assert_eq!(value, expected.clone().map(Value::String));
            reasons.entry(record.id).or_default().extend(expected);
            entries += 1;
        }
    }
    assert_eq!(entries, 41);
    let over = fixture::past_holds_told_of("migrated");
    assert_eq!(over.len(), 3);
    for hold in over {
        assert!(reasons[&hold.task].contains(&hold.reason), "{}", hold.task);
    }
}

#[test]
fn a_task_a_scope_a_decision_and_an_intention_are_in_every_component_of_their_kind() {
    let converted = MadeConversion::of(MadeStore::new());
    let translation = &converted.conversion.translation;
    let mut kinds: BTreeMap<Kind, BTreeSet<usize>> = BTreeMap::new();
    for record in &translation.records {
        if let Some(kind) = converted.conversion.kinds.kind(&record.old) {
            kinds.entry(kind).or_default().insert(record.present().components.len());
        }
    }
    let one_count = |kind| kinds[&kind].iter().copied().collect::<Vec<_>>();
    assert_eq!((one_count(Kind::Task), one_count(Kind::Scope), one_count(Kind::Decision)), (vec![7], vec![2], vec![2]));
    // One that was never reworded and never closed is in five; those have one more for each, and the older
    // shape's beside.
    assert_eq!(one_count(Kind::Intention).first(), Some(&5));
    assert_eq!(one_count(Kind::Message), [4, 5]);
}

#[test]
fn a_store_that_fwd_admin_migrate_would_still_change_is_refused() {
    let survey = fixture::survey("unmigrated");
    let minted = Minted::of_the_table().unwrap();
    let refusals = Conversion::of(&survey, &minted).expect_err("a store that is refused");
    let told = refusals.to_string();
    assert!(told.contains(r#"2 record(s) hold "supervisor" under principal.agent_role"#), "{told}");
    assert!(told.contains("is of no kind that fwd writes, and 3 more such"), "{told}");
}
