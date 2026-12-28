use super::bound::LIMITS;
use super::*;
use crate::carry::c8df01cc::shapes::Id32;
use crate::carry::translation::AbsentReference;
use crate::fwd::{Conversion, Refusal};
use crate::testing::converted::FIXTURE;
use crate::testing::fixture;
use crate::testing::made_store::{id, json, number, string, MadeStore};

#[test]
fn the_fixtures_new_store_is_what_is_carried_with_what_is_made() {
    let store = MadeStore::new();
    let conversion = store.converted();
    let Inventory { by_kind, .. } = &conversion.expected.inventory;
    let inventory = Inventory { by_kind: Default::default(), ..conversion.expected.inventory.clone() };
    let expected = Inventory {
        carried_records: 462,
        carried_events: 659,
        // One for each of the fourteen, and two for each of their properties.
        commons_definitions: commons::written_by_fwd().iter().map(|of| 1 + 2 * of.descriptor.properties.len()).sum(),
        mark_definitions: 0,
        former_ids: 171,
        without_a_former_id: [
            ("former ids that were there", 8),
            ("records of projects", 2),
            ("definitions that a node made", 281),
        ],
        comments_of_holds: 14,
        events_of_holds: 9,
        by_kind: Default::default(),
    };
    assert_eq!(inventory, expected);
    let without: usize = inventory.without_a_former_id.iter().map(|(_, count)| count).sum();
    assert_eq!(inventory.former_ids + without, inventory.carried_records, "each carried record is of one of the two");
    assert_eq!((inventory.records(), inventory.events()), (462 + 62 + 171 + 14, 659 + 62 + 171 + 14 + 9));

    // Every kind stands in both projects, also where there is none; one task on hold is in the second.
    assert_eq!(by_kind.len(), 2 * Kind::ALL.len());
    let of = |kind| by_kind.iter().filter(|((of, _), _)| *of == kind).map(|(_, count)| *count).collect::<Vec<_>>();
    assert_eq!((of(Kind::Message), of(Kind::FormerId)), (vec![22 + 13, 5 + 1], vec![7 + 158, 1 + 13]));
    assert_eq!((of(Kind::Task), of(Kind::Scope)), (vec![21, 1], vec![3, 0]));
}

#[test]
fn a_store_whose_catalog_has_no_mark_gets_its_three_definitions() {
    let mut store = MadeStore::new();
    store.take_out_component("migrated");
    assert_eq!(store.converted().expected.inventory.mark_definitions, 3);
}

#[test]
fn the_messages_that_hold_each_property_are_counted_with_the_comments_of_holds() {
    let mut store = MadeStore::new();
    // The fixture has none with a scope, and as many that reply as are in a thread. With these, no two of the
    // properties that only some messages hold are held by as many.
    let message = id(store.first_in("message"));
    let reply_in_a_thread = [("message.thread", message.clone()), ("message.reply_to", message)];
    store.message(&[("message.scope", id(store.first_in("scope")))]);
    store.message(&reply_in_a_thread[..1]);
    store.message(&reply_in_a_thread);
    store.message(&reply_in_a_thread);
    let messages = store.converted().expected.messages;
    assert_eq!((messages.edited, messages.closed), (2, 1));
    let counts: Vec<_> = messages.selections.counts().collect();
    let expected = [
        ("project", 27 + 4 + 14),
        ("by", 27 + 4 + 14),
        ("status", 27 + 4 + 14),
        ("context", 27 + 4 + 14),
        ("task", 12 + 14),
        ("anchor", 3),
        ("scope", 1),
        ("decision", 4),
        ("reply_to", 3 + 2),
        ("thread", 3 + 3),
    ];
    assert_eq!(counts, expected);
}

/// The fixture's new store has 41 messages, and 709 records in all. No message of it holds a value for `scope`.
#[test]
fn a_store_that_passes_what_fwd_or_one_statement_can_read_is_refused() {
    let refused = |limits| {
        let Conversion { kinds, holds, translation, .. } = &FIXTURE.conversion;
        let own = Own::of(&FIXTURE.old.catalog).unwrap();
        Expected::of(&own, kinds, holds, translation, limits).map(|_| ()).unwrap_err()
    };
    let refusals = refused(Limits { of_a_kind: 40, ..LIMITS });
    let too_many = |refusal: &Refusal| matches!(refusal, Refusal::TooManyInAll { kind: Kind::Message, count: 41 });
    assert!(refusals.iter().any(too_many), "{refusals:?}");

    let refusals = refused(Limits { in_a_statement: 708, ..LIMITS });
    let [Refusal::NoHolder { property: "scope", records: 709 }] = refusals[..] else { panic!("{refusals:?}") };
}

/// What a record held before is in its events still, and each is carried with the reference as it was.
#[test]
fn a_reference_to_a_record_that_is_not_there_is_carried_and_told_where_a_later_event_names_another() {
    let mut store = MadeStore::new();
    let nowhere = Id32([3; 32]);
    let task = store.task(&[("task.assignee", id(nowhere))]);
    store.update(task, &[], &[("task.assignee", id(store.principal))]);
    let absent = store.converted().expected.absent;
    let of_the_task = absent.iter().map(|absent| absent.reference).find(|reference| reference.record == task);
    let property = store.property("task.assignee");
    assert_eq!(of_the_task, Some(AbsentReference { record: task, event: task, property, to: nowhere }));
}

#[test]
fn a_reference_to_a_record_that_is_not_there_is_told_with_the_record_that_a_former_id_leads_to() {
    let mut store = MadeStore::new();
    let nowhere = Id32([3; 32]);
    let task = store.task(&[("task.assignee", id(nowhere))]);
    let conversion = store.converted();
    let [of_the_fixture, of_the_task] = conversion.expected.absent.as_slice() else {
        panic!("{:?}", conversion.expected.absent)
    };
    let [had_by] = of_the_fixture.had_by.as_slice() else { panic!("{of_the_fixture:?}") };
    let record = conversion.translation.records.iter().find(|record| record.new == *had_by).unwrap();
    let told = format!("the id `{}`, which a former id says `{}` had", of_the_fixture.reference.to, record.old);
    assert!(fixture::readme_of("migrated").contains(&told), "the README does not say: {told}");
    assert_eq!((of_the_task.reference.record, of_the_task.reference.to), (task, nowhere));
    assert!(of_the_task.had_by.is_empty());
}

#[test]
fn an_intention_a_quotation_and_a_repository_that_would_be_in_no_list_are_refused() {
    let mut store = MadeStore::new();
    let project = id(store.project);
    let intention = [("placement.project", project.clone()), ("cognition.intention.title", string("Ropes hold"))];
    let intention = store.record(&["placement", "cognition.intention"], &intention, &[]);
    let quotation = store.record(&["placement", "text.quotation"], &[("placement.project", project.clone())], &[]);
    // The old component of a repository names its project, so this one is in a project. What refuses it is that it
    // has no placement, and with that none that names the project.
    let repository = store.record(&["repo", "git.repository"], &[("repo.project", project)], &[]);
    let refused: Vec<(Id32, &str)> = store
        .refused()
        .iter()
        .map(|refusal| match refusal {
            Refusal::LacksComponent { record, component, .. } => (*record, *component),
            Refusal::LacksValue { record, property, .. } => (*record, *property),
            other => panic!("{other}"),
        })
        .collect();
    let expected = [(intention, "Created"), (quotation, "Created"), (repository, "placement"), (repository, "project")];
    assert_eq!(refused, expected);
}

/// The older component of a repository names its project too, and fwd does not look there.
#[test]
fn an_intention_a_quotation_and_a_repository_whose_placement_names_no_project_are_refused() {
    let mut store = MadeStore::new();
    let principal = id(store.principal);
    let named_elsewhere = [
        ("repo.project", id(store.project)),
        ("placement.project", None),
        ("records.created.created", number(1)),
        ("records.created.by", principal),
    ];
    let titled = [&named_elsewhere[..], &[("cognition.intention.title", string("Ropes hold"))]].concat();
    let intention = ["repo", "placement", "cognition.intention", "records.created"];
    let quotation = ["repo", "placement", "text.quotation", "records.created"];
    let expected = [
        (store.record(&intention, &titled, &[]), Kind::Intention),
        (store.record(&quotation, &named_elsewhere, &[]), Kind::Quotation),
        (store.record(&["repo", "placement", "git.repository"], &named_elsewhere[..2], &[]), Kind::Repository),
    ];
    let refused: Vec<(Id32, Kind)> = store
        .refused()
        .iter()
        .map(|refusal| match refusal {
            Refusal::LacksValue { record, kind, property: "project" } => (*record, *kind),
            other => panic!("{other}"),
        })
        .collect();
    assert_eq!(refused, expected);
}

#[test]
fn a_record_without_a_value_that_fwd_reads_of_each_is_refused() {
    let mut store = MadeStore::new();
    let (project, principal) = (id(store.project), id(store.principal));
    let intention = [
        ("placement.project", project.clone()),
        ("records.created.created", number(1)),
        ("records.created.by", principal),
    ];
    let without_text = store.of_a_message(&[]);
    let expected = [
        (store.task(&[("task.title", None)]), "title"),
        (store.task(&[("task.labels", None)]), "labels"),
        (store.record(&["scope"], &[("scope.project", project.clone())], &[]), "title"),
        (store.record(&["decision"], &[("decision.project", project)], &[]), "title"),
        (store.record(&["placement", "cognition.intention", "records.created"], &intention, &[]), "title"),
        (store.message(&[("message.author", None)]), "author"),
        (store.message(&[("message.created", None)]), "time"),
        (store.record(&["message"], &without_text, &[]), "text"),
    ];
    let refused: Vec<(Id32, &str)> = store
        .refused()
        .iter()
        .map(|refusal| match refusal {
            Refusal::LacksValue { record, property, .. } => (*record, *property),
            other => panic!("{other}"),
        })
        .collect();
    assert_eq!(refused, expected);
}

#[test]
fn labels_that_are_no_array_of_strings_are_refused() {
    let mut store = MadeStore::new();
    store.task(&[("task.labels", json(r#"["bug"]"#))]);
    let odd = [r#""bug""#, r#"["bug",1]"#, r#"{"bug":true}"#, "null"];
    let odd = odd.map(|labels| store.task(&[("task.labels", json(labels))]));
    let refused: Vec<Id32> = store
        .refused()
        .iter()
        .map(|refusal| match refusal {
            Refusal::LabelsAreNoStrings { record } => *record,
            other => panic!("{other}"),
        })
        .collect();
    assert_eq!(refused, odd);
}

#[test]
fn a_component_that_fwd_does_not_write_is_bound_where_a_record_is_in_it() {
    let mut store = MadeStore::new();
    let task = store.task(&[]);
    store.update(task, &["records.note"], &[]);
    let bound = store.converted().expected.inventory.commons_definitions;
    let note = commons::linked_as("records.note").unwrap();
    assert_eq!(bound, 62 + 1 + 2 * note.properties.len());
}
