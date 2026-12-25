use std::collections::{BTreeMap, BTreeSet};

use super::{is_unanswerable, take, Census, MOST_OF_A_KIND, MOST_SELECTED};
use crate::carried::{carried, commons_component, creation, general, judged, partner, record, Events, OLD};
use crate::findings::{Check, Findings};
use crate::kept_pair::NEW;
use crate::store::{Component, Id, Operation, Store};

const HARBOR: &str = "6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13";
const ORCHARD: &str = "b24e7d08-95a1-4f36-9c60-7e18d3a2f54b";

fn taken(new: &Store) -> (Census, BTreeSet<Check>, BTreeMap<String, u64>) {
    let pairing = judged(&OLD, new).2.pairing;
    let mut findings = Findings::default();
    let census = take(&OLD, new, &pairing, &mut findings);
    let (found, counts) = findings.into_parts();
    (census, found.into_iter().map(|finding| finding.check).collect(), counts)
}

fn faults_after(change: impl FnOnce(&mut Events)) -> BTreeSet<Check> {
    let mut new = carried(&OLD);
    change(&mut new);
    taken(&new.store()).1
}

fn own(label: &str) -> Component {
    Component::Defined(partner(OLD.catalog.labelled(label).next().unwrap()))
}

fn of_the_commons(label: &str) -> Component {
    Component::Defined(commons_component(label))
}

/// The first old record, by its id, that is in the component with this old label.
fn one_in(label: &str) -> Id {
    let component = Component::Defined(OLD.catalog.labelled(label).next().unwrap());
    *OLD.records.iter().find(|(_, record)| record.components.contains(&component)).unwrap().0
}

/// Takes the new record that `old` became out of the component, in whichever event it came to be in it.
fn take_out(new: &mut Events, old: Id, component: Component) {
    let is_it = |does: &Operation| matches!(does, Operation::Membership(added) if *added == component);
    let of_the_record = new.events.iter_mut().filter(|event| event.record == partner(old));
    let mut taken = 0;
    for event in of_the_record {
        let before = event.operations.len();
        event.operations.retain(|does| !is_it(does));
        taken += before - event.operations.len();
    }
    assert_eq!(taken, 1);
}

#[test]
fn the_fixture_has_its_known_number_of_records_of_every_kind_in_each_project() {
    let known = [
        ("principal", 11, 1),
        ("scope", 3, 0),
        ("task", 21, 1),
        // A comment for each of the fourteen holds, one of which is on a task of orchard's.
        ("message", 22 + 13, 5 + 1),
        ("relation", 45, 2),
        ("notification", 26, 0),
        ("decision", 4, 0),
        ("codeanchor", 2, 3),
        // One of the three was undone.
        ("sessionconversation", 2, 0),
        // One for every other record of the project, beside those that were there.
        ("formerid", 7 + 158, 1 + 13),
        ("intention", 9, 0),
        ("quotation", 12, 0),
        ("repository", 1, 1),
    ];
    let known: BTreeMap<_, _> = known
        .iter()
        .flat_map(|(kind, harbor, orchard)| {
            [((*kind, HARBOR.to_owned()), *harbor), ((*kind, ORCHARD.to_owned()), *orchard)]
        })
        .collect();
    let whole = [("decision", 4), ("message", 41), ("principal", 12), ("relation", 47), ("task", 22)];
    for new in [&carried(&OLD).store(), &*NEW] {
        let (census, found, counts) = taken(new);
        assert_eq!(found, [].into());
        assert_eq!(census.by_project, known);
        assert_eq!(census.over_the_node, whole.into());
        for (what, number) in [
            ("records of the new store by their mark: task", 22),
            ("records of the new store by a whole read: task", 22),
            ("records of the new store that are placed in a project", 9 + 12 + 2 + 41),
            ("messages of the old store that were edited", 2),
            ("messages of the new store in org.ankurah.commons.records.edited", 2),
            ("messages of the old store that were resolved", 1),
            ("messages of the new store in org.ankurah.commons.records.closed", 1),
            ("messages of the new store with a value: placement.project", 41),
            ("messages of the new store with a value: message.scope", 0),
        ] {
            assert_eq!(counts.get(what), Some(&number), "{what}");
        }
    }
}

#[test]
fn a_record_out_of_a_component_that_its_kind_is_read_by_is_a_fault() {
    let message = one_in("message");
    for (old, component) in [
        (record("Sweep the pier"), Component::Defined(general("reason").0)),
        (record("A board survives a storm"), Component::Defined(general("description").0)),
        (one_in("text.quotation"), of_the_commons("records.created")),
        (message, own("message")),
        (message, own("placement")),
        (message, of_the_commons("messaging.message")),
        (message, of_the_commons("records.created")),
    ] {
        let found = faults_after(|new| take_out(new, old, component));
        assert!(found.contains(&Check::NotInEveryComponentOfItsKind), "{old} {component:?} {found:?}");
    }
}

#[test]
fn a_record_without_a_row_in_the_table_that_a_read_goes_by_is_a_fault() {
    let mut new = carried(&OLD).store();
    let title = new.tables.get_mut(&Component::Defined(general("title").0)).unwrap();
    title.ids.retain(|id| *id != partner(record("Sweep the pier")));
    assert_eq!(taken(&new).1, [Check::NotInEveryComponentOfItsKind].into());
}

#[test]
fn a_record_that_is_placed_and_is_of_no_kind_that_is_placed_is_a_fault() {
    let found = faults_after(|new| {
        let mut event = creation(Id([9; 32]));
        event.operations.push(Operation::Membership(own("placement")));
        new.events.push(event);
    });
    assert_eq!(found, [Check::NotInEveryComponentOfItsKind].into());
}

#[test]
fn a_project_whose_records_cannot_be_counted_is_a_fault() {
    let mut new = carried(&OLD).store();
    let project = partner(one_in("project"));
    new.records.get_mut(&project).unwrap().state.as_mut().unwrap().texts.clear();
    assert_eq!(taken(&new).1, [Check::ProjectWithoutUuid].into());
}

#[test]
fn a_message_in_what_says_it_was_edited_or_resolved_that_was_not_is_a_fault() {
    for label in ["records.edited", "records.closed"] {
        let message = partner(record_of_an_active_message());
        let found = faults_after(|new| {
            new.event(message).operations.push(Operation::Membership(of_the_commons(label)));
        });
        assert_eq!(found, [Check::EditedOrResolvedDiffer].into(), "{label}");
    }
}

/// A message that has its creation event alone, and so was neither edited nor resolved.
fn record_of_an_active_message() -> Id {
    let message = Component::Defined(OLD.catalog.labelled("message").next().unwrap());
    let mut messages = OLD.records.iter().filter(|(_, record)| record.components.contains(&message));
    *messages.find(|(_, record)| record.events.len() == 1).unwrap().0
}

#[test]
fn as_many_records_of_a_kind_as_fwd_reads_pass_and_one_more_does_not() {
    let census = |by_project: [u64; 2], whole| {
        let by_project = [HARBOR, ORCHARD].into_iter().zip(by_project);
        Census {
            by_project: by_project.map(|(project, number)| (("formerid", project.to_owned()), number)).collect(),
            over_the_node: [("message", whole)].into(),
        }
    };
    assert_eq!(MOST_OF_A_KIND, 30_000);
    assert!(census([30_000, 30_000], 30_000).past_the_bound().is_empty());
    assert_eq!(census([30_001, 1], 1).past_the_bound(), [format!("formerid in {HARBOR}")]);
    // Every project by itself is within it.
    assert_eq!(census([20_000, 20_000], 40_000).past_the_bound(), ["message in every project together"]);
}

/// Fills the store up with records that hold nothing until it has `number`, and gives their ids.
fn fill(new: &mut Store, number: u32) -> Vec<Id> {
    let there = u32::try_from(new.records.len()).unwrap();
    let ids = (there..number).map(|at| Id([at.to_be_bytes(), [0xEE; 4]].concat().repeat(4).try_into().unwrap()));
    let ids: Vec<Id> = ids.collect();
    new.records.extend(ids.iter().map(|id| (*id, Default::default())));
    ids
}

#[test]
fn a_store_past_what_fwd_reads_at_once_is_a_fault() {
    let mut new = carried(&OLD).store();
    fill(&mut new, 32_766);
    assert_eq!(taken(&new).1, [].into());
    // The scope of a message is a property that none of the fixture's has a value of.
    fill(&mut new, 32_767);
    assert_eq!(taken(&new).1, [Check::SelectedByNothing].into());

    let mut new = carried(&OLD).store();
    let relations = fill(&mut new, 32_000);
    new.memberships.get_mut(&own("relation")).unwrap().extend(&relations);
    new.tables.get_mut(&own("relation")).unwrap().ids.extend(&relations);
    assert_eq!(taken(&new).1, [Check::TooManyOfAKind].into());
}

#[test]
fn a_property_that_no_message_has_a_value_of_is_a_fault_only_where_the_store_cannot_be_loaded_whole() {
    assert_eq!(MOST_SELECTED, 32_766);
    assert!(!is_unanswerable(32_766, 0));
    assert!(is_unanswerable(32_767, 0));
    assert!(!is_unanswerable(32_767, 1));
}
