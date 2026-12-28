use super::*;
use crate::carry::c8df01cc::made::{add, batch, change, set, text};
use crate::carry::c8df01cc::shapes::{Operation, Value};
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

fn component(store: &MadeStore, label: &str) -> Id32 {
    match store.component(label) {
        ModelId::EntityId(id) => id,
        built_in => panic!("{built_in:?}"),
    }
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
    let [created, edited] = ["records.created", "records.edited"].map(|label| component(&store, label));
    let edge = edge(&store);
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

/// What the creation event of a definition has beside what makes it one.
#[derive(Clone, Default)]
struct More {
    /// In the change that has the definition's own values, each instead of the one it has under that property.
    values: Vec<(PropertyId, Option<Value>)>,
    /// In the batch of that change.
    changes: Vec<Vec<u8>>,
    operations: Vec<Operation>,
}

/// The store of the fixture with the component `scope` made anew, whose one property that moves is its title,
/// and with the ids of what defines the title and of what declares it, which have `defines` and `declares` too.
fn with_another_title_of_a_scope(defines: More, declares: More) -> (MadeStore, [Id32; 2]) {
    use SystemProperty::*;
    let string = |string: &str| Some(Value::String(string.into()));
    let mut store = MadeStore::new();
    store.take_out_component("scope");
    let mut made = |values: &[(SystemProperty, Option<Value>)], more: More, model| {
        let values = values.iter().map(|(of, value)| (PropertyId::System(*of), value.clone()));
        let of_its_own = values.filter(|(of, _)| !more.values.iter().any(|(given, _)| given == of));
        let values: Vec<_> = of_its_own.chain(more.values.clone()).collect();
        let values = batch("lww", [vec![change(&values)], more.changes].concat());
        store.made.record_of([vec![values, add(ModelId::System(model))], more.operations].concat())
    };
    let scope = made(&[(Label, string("scope")), (Name, string("scope"))], More::default(), SystemModel::Model);
    let title = [
        (Name, string("title")),
        (MintedFor, id(scope)),
        (Backend, string("lww")),
        (ValueType, string("string")),
        (TargetModel, None),
    ];
    let title = made(&title, defines, SystemModel::Property);
    let declared = [(Model, id(scope)), (Property, id(title)), (Optional, Some(Value::Bool(false)))];
    let declared = made(&declared, declares, SystemModel::ModelProperty);
    (store, [title, declared])
}

/// What refuses `store`, which is that `left` holds more than it is left for, which is `why`.
fn assert_more_than_left(store: &MadeStore, left: Id32, why: WhyLeft) {
    let refusal = store.refusal();
    let is_it = matches!(refusal, Refusal::MoreThanLeft { record, reason } if (record, reason) == (left, why));
    assert!(is_it, "{refusal}");
}

#[test]
fn a_moved_definition_that_says_more_in_its_creation_event_is_refused() {
    let (store, moved) = with_another_title_of_a_scope(More::default(), More::default());
    let not_carried = store.converted().not_carried;
    assert!(moved.iter().all(|id| not_carried.0[id] == WhyLeft::MovedDefinition));

    let (what, content) = (store.property("task.what"), store.property("message.content"));
    let label = PropertyId::System(SystemProperty::Label);
    let name = PropertyId::System(SystemProperty::Name);
    let more = [
        More { values: vec![(what, string("tide"))], ..More::default() },
        More { values: vec![(what, None)], ..More::default() },
        // Neither a property nor a declaration has a label.
        More { values: vec![(label, string("tide"))], ..More::default() },
        More { changes: vec![change(&[(name, string("title"))])], ..More::default() },
        More { operations: vec![batch("yrs", vec![text(content, "tide")])], ..More::default() },
        More { operations: vec![batch("a third", vec![vec![7]])], ..More::default() },
    ];
    for more in more {
        let (store, [title, _]) = with_another_title_of_a_scope(more.clone(), More::default());
        assert_more_than_left(&store, title, WhyLeft::MovedDefinition);
        let (store, [_, declared]) = with_another_title_of_a_scope(More::default(), more);
        assert_more_than_left(&store, declared, WhyLeft::MovedDefinition);
    }

    // What the other kind of definition has.
    let optional = PropertyId::System(SystemProperty::Optional);
    let of_a_declaration = More { values: vec![(optional, Some(Value::Bool(true)))], ..More::default() };
    let (store, [title, _]) = with_another_title_of_a_scope(of_a_declaration, More::default());
    assert_more_than_left(&store, title, WhyLeft::MovedDefinition);
    let of_a_property = More { values: vec![(name, string("title"))], ..More::default() };
    let (store, [_, declared]) = with_another_title_of_a_scope(More::default(), of_a_property);
    assert_more_than_left(&store, declared, WhyLeft::MovedDefinition);
}

#[test]
fn a_component_whose_property_that_moves_was_made_for_another_or_for_none_is_refused() {
    let minted_for = PropertyId::System(SystemProperty::MintedFor);
    let task = component(&MadeStore::new(), "task");
    for made_for in [id(task), None] {
        let made_so = More { values: vec![(minted_for, made_for)], ..More::default() };
        let (store, [_, declared]) = with_another_title_of_a_scope(made_so, More::default());
        assert_more_than_left(&store, declared, WhyLeft::MovedDefinition);
    }
}

/// The store of the fixture with one record more, which declares that a task has `of_another` too.
fn with_a_task_that_declares(of_another: &str) -> (MadeStore, Id32) {
    use SystemProperty::*;
    let mut store = MadeStore::new();
    let task = component(&store, "task");
    let of_another = property(&store, of_another);
    let values = [(Model, id(task)), (Property, id(of_another)), (Optional, Some(Value::Bool(false)))];
    let values = values.map(|(of, value)| (PropertyId::System(of), value));
    let declared = store.made.record(&[ModelId::System(SystemModel::ModelProperty)], &values);
    (store, declared)
}

#[test]
fn a_component_that_declares_another_s_property_is_carried_so_unless_that_property_moves() {
    let (store, declared) = with_a_task_that_declares("sessionconversation.undone");
    assert!(store.converted().translation.record_ids.contains_key(&declared));

    let (store, declared) = with_a_task_that_declares("message.content");
    let refusal = store.refusal();
    let Refusal::Carrying(Refused { record, refusal: CannotCarry::NotCarried { id, .. }, .. }) = &refusal else {
        panic!("{refusal}")
    };
    assert_eq!((*record, *id), (declared, property(&store, "message.content")));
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

/// A conversation that was undone, as fwd writes one but for its texts.
fn undone_conversation(store: &mut MadeStore) -> Id32 {
    let project = id(store.project);
    let values = [("sessionconversation.project", project), ("sessionconversation.undone", number(2))];
    store.record(&["sessionconversation"], &values, &[])
}

#[test]
fn an_undone_conversation_that_is_something_else_too_is_refused() {
    let mut store = MadeStore::new();
    let task = store.task(&[("sessionconversation.undone", number(2))]);
    store.update(task, &["sessionconversation"], &[]);
    assert_more_than_left(&store, task, WhyLeft::UndoneSessionRecord);

    // In another component, and with nothing under it.
    let mut store = MadeStore::new();
    let undone = undone_conversation(&mut store);
    store.update(undone, &["scope"], &[]);
    assert_more_than_left(&store, undone, WhyLeft::UndoneSessionRecord);
}

#[test]
fn a_record_that_has_the_time_of_an_undoing_and_is_no_conversation_is_carried() {
    let mut store = MadeStore::new();
    let task = store.task(&[("sessionconversation.undone", number(2))]);
    let conversion = store.converted();
    assert!(!conversion.not_carried.contains(&task));
    assert_eq!(conversion.kinds.kind(&task), Some(Kind::Task));
}

#[test]
fn an_undone_conversation_with_an_event_that_writes_what_was_not_made_for_one_is_refused() {
    let store = MadeStore::new();
    let [title, content] = ["task.title", "message.content"].map(|name| store.property(name));
    let more = [
        set(&[(title, string("tide"))]),
        set(&[(title, None)]),
        set(&[(PropertyId::System(SystemProperty::Name), string("tide"))]),
        batch("yrs", vec![text(content, "tide")]),
        batch("yrs", vec![vec![7]]),
        batch("a third", vec![vec![7]]),
    ];
    for more in more {
        let mut store = MadeStore::new();
        let undone = undone_conversation(&mut store);
        store.made.update_of(undone, vec![more]);
        assert_more_than_left(&store, undone, WhyLeft::UndoneSessionRecord);
    }
}

/// A session record that fwd passes over is left, and what names it would name nothing.
#[test]
fn a_record_that_names_an_undone_session_record_is_refused() {
    let mut store = MadeStore::new();
    let undone = undone_conversation(&mut store);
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
