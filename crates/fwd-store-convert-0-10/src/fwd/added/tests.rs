use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::mem::{discriminant, Discriminant};

use ankurah::proto::{Event, Membership, Operation};
use ankurah::{ComponentId, PropertyId, Value};

use crate::carry::added::Added;
use crate::carry::change::{entries_of, text_keys};
use crate::carry::translation::Present;
use crate::fwd::commons::Minted;
use crate::fwd::Conversion;
use crate::testing::converted::{FIXTURE, UNMARKED};
use crate::testing::fixture;

/// What two events have alike that say the same sort of thing of two records.
#[derive(Debug, PartialEq)]
pub struct Form {
    /// Each with the backend of its batch and how many changes that has, and none for a membership.
    pub operations: Vec<Option<(String, usize)>>,
    pub components: BTreeSet<ComponentId>,
    /// The kind of each last-writer-wins value, and none where it is cleared.
    pub values: BTreeMap<PropertyId, Option<Discriminant<Value>>>,
    /// The keys of the collaborative texts, each the id of its property.
    pub texts: BTreeSet<String>,
}

pub fn form(event: &Event) -> Form {
    let operations = event.operations();
    let entries = operations.backend_operations("lww").flat_map(entries_of);
    let texts = operations.backend_operations("yrs").flat_map(|change| text_keys(&change.diff).unwrap());
    Form {
        operations: operations
            .0
            .iter()
            .map(|operation| match operation {
                Operation::Backend { backend, operations } => Some((backend.clone(), operations.len())),
                Operation::Membership(_) => None,
            })
            .collect(),
        components: operations.memberships().map(|Membership::Add(component)| *component).collect(),
        values: entries.map(|(property, value)| (property, value.as_ref().map(discriminant))).collect(),
        texts: texts.collect(),
    }
}

/// The events of `added` that all bear one time: each but the comments of holds.
fn at_one_time(added: &Added) -> impl Iterator<Item = &Event> {
    added.definitions.iter().chain(added.on_carried.values()).chain(&added.in_any_order)
}

/// In the first folder that time is on a record that is not carried, so that no carried event has it.
#[test]
fn everything_but_the_comments_of_holds_bears_the_greatest_time_of_the_old_store() {
    for (name, converted) in [("migrated", &FIXTURE), ("unmarked", &UNMARKED)] {
        let Conversion { added, added_at, translation, .. } = &converted.conversion;
        assert_eq!(*added_at, fixture::latest_time_told_of(name));
        assert!(at_one_time(added).all(|event| event.timestamp() == *added_at), "{name}");
        assert!(added.in_order.iter().all(|event| event.timestamp() < *added_at), "{name}");
        let carried = translation.records.iter().flat_map(|record| &record.events);
        assert_eq!(carried.filter(|event| event.new.timestamp() == *added_at).count(), usize::from(name != "migrated"));
    }
}

#[test]
fn the_greatest_time_is_that_of_no_place_in_the_store() {
    let survey = fixture::altered(|db| {
        let ends = r#"SELECT min("rowid"), max("rowid") FROM "_ankurah_event""#;
        let (first, last): (i64, i64) = db.query_row(ends, [], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
        // The event that was stored last and the one that was stored first change places.
        for (to, from) in [(-1, last), (last, first), (first, -1)] {
            let move_it = r#"UPDATE "_ankurah_event" SET "rowid" = ? WHERE "rowid" = ?"#;
            assert_eq!(db.execute(move_it, [to, from]).unwrap(), 1);
        }
    });
    let survey = survey.unwrap_or_else(|error| panic!("{error}"));
    let events = || survey.records.iter().flat_map(|record| &record.events);
    let stored_last = events().max_by_key(|event| event.row).unwrap();
    let latest = fixture::latest_time_told_of("migrated");
    assert!(stored_last.body.timestamp() < latest);
    let conversion = Conversion::of(&survey, &Minted::of_the_table().unwrap()).unwrap();
    assert_eq!(conversion.added_at, latest);
    assert!(at_one_time(&conversion.added).all(|event| event.timestamp() == latest));
}

#[test]
fn no_two_events_of_a_new_store_have_one_nonce() {
    for converted in [&FIXTURE, &UNMARKED] {
        let Conversion { added, translation, .. } = &converted.conversion;
        let events: Vec<&Event> = translation.records.iter().flat_map(|record| added.events_of(record)).collect();
        let every = || events.iter().copied().chain(added.records());
        assert_eq!(every().map(Event::nonce).collect::<HashSet<_>>().len(), every().count());
    }
}

#[test]
fn a_second_run_makes_all_that_is_added_alike() {
    for (name, converted) in [("migrated", &FIXTURE), ("unmarked", &UNMARKED)] {
        let again = Conversion::of(&fixture::survey(name), &Minted::of_the_table().unwrap()).unwrap();
        assert!(again.added == converted.conversion.added, "{name}");
    }
}

/// A hold that is carried over is no news to anyone, so that nothing notifies of it, and nothing links what its
/// reason names.
#[test]
fn what_is_added_is_former_ids_and_comments_of_holds_and_nothing_else() {
    for converted in [&FIXTURE, &UNMARKED] {
        let added = &converted.conversion.added;
        let is_in = |event: &Event, label: &str| Present::of([event]).components.contains(&converted.own(label));
        assert!(added.in_order.iter().all(|event| is_in(event, "message")));
        assert!(added.in_any_order.iter().all(|event| is_in(event, "formerid")));
        for event in added.records() {
            assert!(!is_in(event, "notification") && !is_in(event, "relation"));
        }
        let inventory = &converted.conversion.expected.inventory;
        assert_eq!(added.in_order.len(), inventory.comments_of_holds);
        assert_eq!(added.on_carried.len(), inventory.events_of_holds);
        assert_eq!(
            (added.in_any_order.len(), added.definitions.len()),
            (inventory.former_ids, inventory.mark_definitions)
        );
    }
}
