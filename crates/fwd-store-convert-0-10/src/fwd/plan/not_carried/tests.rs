use super::*;
use crate::carry::c8df01cc::shapes::Value;
use crate::carry::translation::{CannotCarry, Refused};
use crate::testing::made_store::{id, json, number, string, MadeStore};

#[test]
fn each_reason_has_the_records_and_the_events_that_the_fixture_has_of_it() {
    let store = MadeStore::new();
    let counts = store.converted().not_carried.counts(&store.fixture);
    let expected = [
        (WhyLeft::SystemRoot, (1, 1)),
        (WhyLeft::MintedDefinition, (209, 209)),
        (WhyLeft::MintedKindOfEdge, (20, 20)),
        (WhyLeft::MovedDefinition, (36, 36)),
        (WhyLeft::UndoneSessionRecord, (1, 3)),
    ];
    assert_eq!(counts, expected.into());
}

#[test]
fn the_definitions_that_are_left_for_having_moved_are_those_of_the_eighteen_properties() {
    let store = MadeStore::new();
    let NotCarried(not_carried) = store.converted().not_carried;
    let catalog = &store.fixture.catalog;
    let left = |id: &Id32| not_carried.get(id) == Some(&WhyLeft::MovedDefinition);
    let mut properties = Vec::new();
    for declaration in catalog.declarations.iter().filter(|declaration| left(&declaration.id)) {
        assert!(left(&declaration.property), "the property of a declaration that is left");
        properties.push(format!(
            "{}.{}",
            catalog.models[&declaration.model].label, catalog.properties[&declaration.property].name
        ));
    }
    properties.sort();
    let expected = [
        "decision.title",
        "message.author",
        "message.content",
        "message.created",
        "message.edited",
        "message.edited_by",
        "message.project",
        "message.reply_to",
        "message.resolved",
        "message.resolved_by",
        "message.thread",
        "scope.title",
        "task.done_when",
        "task.labels",
        "task.priority",
        "task.title",
        "task.what",
        "task.why",
    ];
    assert_eq!(properties, expected);
}

/// The first minted kind of edge of the table.
fn edge(store: &MadeStore) -> Id32 {
    store.minted.lines.iter().find(|line| line.of == Sort::EdgeKind).unwrap().old
}

fn property(store: &MadeStore, name: &str) -> Id32 {
    match store.property(name) {
        PropertyId::EntityId(id) => id,
        built_in => panic!("{built_in}"),
    }
}

#[test]
fn a_record_that_is_not_carried_and_holds_more_than_its_creation_event_is_refused() {
    let mut store = MadeStore::new();
    let component = |label| store.minted.component(label).old;
    let (created, edited, edge) = (component("records.created"), component("records.edited"), edge(&store));
    let [title, why] = ["task.title", "task.why"].map(|name| property(&store, name));
    let declares_why = store.fixture.catalog.declarations.iter().find(|of| of.property == why).unwrap().id;
    let target = (PropertyId::System(SystemProperty::TargetModel), None);
    let optional = (PropertyId::System(SystemProperty::Optional), Some(Value::Bool(true)));
    store.made.update(created, &[], &[(PropertyId::System(SystemProperty::Name), Some(Value::String("Tide".into())))]);
    store.update(edge, &[], &[("graph.edge_kind.description", string("tide"))]);
    store.made.update(title, &[], &[target]);
    store.made.update(declares_why, &[], &[optional]);
    // Another component is more, too.
    store.update(edited, &["scope"], &[]);
    let refused: Vec<(Id32, WhyLeft)> = store
        .refused()
        .iter()
        .map(|refusal| match refusal {
            Refusal::MoreThanLeft { record, reason } => (*record, *reason),
            other => panic!("{other}"),
        })
        .collect();
    let expected = [
        (created, WhyLeft::MintedDefinition),
        (edited, WhyLeft::MintedDefinition),
        (edge, WhyLeft::MintedKindOfEdge),
        (title, WhyLeft::MovedDefinition),
        (declares_why, WhyLeft::MovedDefinition),
    ];
    assert_eq!(refused.len(), expected.len(), "{refused:?}");
    assert!(expected.iter().all(|one| refused.contains(one)), "{refused:?}");
}

#[test]
fn a_property_that_moves_and_that_the_store_calls_otherwise_is_refused() {
    let mut store = MadeStore::new();
    let why = property(&store, "task.why");
    store.made.update(why, &[], &[(PropertyId::System(SystemProperty::Name), Some(Value::String("reason".into())))]);
    let refusal = store.refusal();
    assert!(matches!(refusal, Refusal::NotDefined { component: "task", property: "why" }), "{refusal}");
}

#[test]
fn a_store_without_a_record_that_the_table_has_is_refused() {
    let mut store = MadeStore::new();
    let missing = edge(&store);
    store.made.take_out(|record| *record == missing);
    let refusal = store.refusal();
    assert!(matches!(refusal, Refusal::MintedNotInStore { id } if id == missing), "{refusal}");
}

#[test]
fn a_record_from_outside_a_node_that_the_table_does_not_have_is_refused() {
    let mut store = MadeStore::new();
    let (task, project) = (store.component("task"), store.property("task.project"));
    let record = store.made.record_from_outside(&[task], &[(project, id(store.project))]);
    let refused = store.refused();
    assert!(matches!(refused[0], Refusal::MadeOutside { record: of } if of == record), "{refused:?}");
}

#[test]
fn a_record_that_names_another_root_is_refused() {
    let mut store = MadeStore::new();
    let (task, project, another) = (store.component("task"), store.property("task.project"), Id32([5; 32]));
    let record = store.made.record_of_the_root(another, &[task], &[(project, id(store.project))]);
    let refused = store.refused();
    let of_it = matches!(refused[0], Refusal::OfAnotherRoot { record: of, root } if (of, root) == (record, another));
    assert!(of_it, "{refused:?}");
}

#[test]
fn a_root_that_is_no_plain_one_and_a_second_root_are_refused() {
    let item = |item| (PropertyId::System(SystemProperty::Item), Some(Value::String(item)));
    let mut store = MadeStore::new();
    let root = store.made.root;
    store.made.update(root, &[], &[item("tide".into())]);
    assert!(matches!(store.refused()[0], Refusal::NoPlainRoot { record } if record == root));

    let mut store = MadeStore::new();
    let system = ModelId::System(SystemModel::System);
    let second = store.made.record_from_outside(&[system], &[item("root".into())]);
    assert!(matches!(store.refused()[0], Refusal::NoPlainRoot { record } if record == second));
}

/// A session record that fwd passes over is left, and what names it would name nothing.
#[test]
fn a_record_that_names_an_undone_session_record_is_refused() {
    let mut store = MadeStore::new();
    let project = store.project;
    let values = [
        ("sessionconversation.project", id(project)),
        ("sessionconversation.first_carried", number(1)),
        ("sessionconversation.undone", number(2)),
    ];
    let undone = store.record(&["sessionconversation"], &values, &[]);
    assert_eq!(store.converted().not_carried.0[&undone], WhyLeft::UndoneSessionRecord);
    let task = store.task(&[("task.context", json(&format!(r#"{{"tide":"{undone}"}}"#)))]);
    let refusal = store.refusal();
    let Refusal::Carrying(refused) = &refusal else { panic!("{refusal}") };
    assert!(
        refused.record == task && matches!(refused.refusal, CannotCarry::NotCarried { id, .. } if id == undone),
        "{refusal}"
    );
}

#[test]
fn whatever_names_or_is_under_a_definition_that_is_not_carried_is_refused() {
    let mut store = MadeStore::new();
    let (edge, created) = (edge(&store), store.minted.component("records.created").old);
    let dropped = property(&store, "cognition.claim.title");
    let not_linked = store.minted.component("work.submission").old;
    let mut expected = Vec::new();
    // By a reference, and by an id in a value.
    for named in [edge, created] {
        expected.push((store.task(&[("task.assignee", id(named))]), named));
        expected.push((store.task(&[("task.context", json(&format!(r#"["{named}"]"#)))]), named));
    }
    // A value of a property that the Commons dropped, a cleared one too, and a component it is linked without.
    for value in [string("tide"), None] {
        expected.push((store.task(&[("cognition.claim.title", value)]), dropped));
    }
    let task = store.task(&[]);
    store.update(task, &["work.submission"], &[]);
    expected.push((task, not_linked));
    let refused: Vec<(Id32, Id32)> = store
        .refused()
        .iter()
        .map(|refusal| match refusal {
            Refusal::Carrying(Refused { record, refusal: CannotCarry::NotCarried { id, .. }, .. }) => (*record, *id),
            other => panic!("{other}"),
        })
        .collect();
    assert_eq!(refused, expected);
}
