use std::collections::{BTreeMap, BTreeSet};

use super::{is_unanswerable, take, Census, MOST_OF_A_KIND, MOST_SELECTED};
use crate::findings::{Check, Findings};
use crate::store::{Component, Id, Store};
use crate::test_stores::carried::{carried, judged, own_property, partner, OLD};
use crate::test_stores::pair_of_folders::NEW;

const HARBOR: &str = "6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13";
const ORCHARD: &str = "b24e7d08-95a1-4f36-9c60-7e18d3a2f54b";

fn taken(new: &Store) -> (Census, BTreeSet<Check>, BTreeMap<String, u64>) {
    let pairing = judged(&OLD, new).2.pairing;
    let mut findings = Findings::default();
    let census = take(&OLD, new, &pairing, &mut findings);
    let (found, counts) = findings.into_parts();
    (census, found.into_iter().map(|finding| finding.check).collect(), counts)
}

fn own(label: &str) -> Component {
    Component::Defined(partner(OLD.catalog.labelled(label).next().unwrap()))
}

/// The first old record, by its id, that is in the component with this old label.
fn one_in(label: &str) -> Id {
    let component = Component::Defined(OLD.catalog.labelled(label).next().unwrap());
    *OLD.records.iter().find(|(_, record)| record.components.contains(&component)).unwrap().0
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
fn a_project_whose_records_cannot_be_counted_is_a_fault() {
    let (project, uuid) = (partner(one_in("project")), partner(own_property(&OLD, "project", "uuid")));
    // Its UUID is not there, or is empty.
    for text in [None, Some(String::new())] {
        let mut new = carried(&OLD).store();
        let texts = &mut new.records.get_mut(&project).unwrap().state.as_mut().unwrap().texts;
        texts.remove(&uuid).unwrap();
        texts.extend(text.map(|text| (uuid, text)));
        assert_eq!(taken(&new).1, [Check::ProjectWithoutUuid].into());
    }
}

#[test]
fn two_projects_with_one_uuid_are_a_fault_and_the_records_of_neither_are_counted() {
    let mut new = carried(&OLD).store();
    let states = new.records.values_mut().filter_map(|record| record.state.as_mut());
    let uuid_of_orchard = states.flat_map(|state| state.texts.values_mut()).find(|text| *text == ORCHARD);
    *uuid_of_orchard.unwrap() = HARBOR.to_owned();
    let (census, found, _) = taken(&new);
    assert_eq!(found, [Check::ProjectWithoutUuid].into());
    assert_eq!(census.by_project, [].into());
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
