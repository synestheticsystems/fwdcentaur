//! What a node of Ankurah 0.10.2 finds in the new store, by the names and the values by which fwd selects.

use std::collections::BTreeSet;

use ankurah::property::{PropertyAccessError, PropertyError};
use ankurah::{ComponentId, Context, Entity, EntityId, View};
use ankurah_commons::cognition::Intention;
use ankurah_commons::messaging::Message;
use ankurah_commons::records::{
    AcceptanceCriteria, Closed, Created, Description, Edited, Labels, Priority, Reason, Title,
};

use crate::carry::c8df01cc::shapes::{Id32, Value};
use crate::carry::c8df01cc::store::open_immutable;
use crate::carry::c8df01cc::survey::Record;
use crate::converted::{column, components, through_a_node, Converted, FIXTURE};
use crate::fwd::commons::{self, component, NAMESPACE};
use crate::fwd::former::kinds::{Kind, PLACEMENT, PROJECT_OF};
use crate::fwd::made_store::MadeStore;

/// The carried records of the fixture that are in the component labelled `label`.
fn members(names: &MadeStore, label: &str) -> Vec<&'static Record> {
    let component = names.component(label);
    let carried = |record: &&Record| FIXTURE.conversion.translation.record_ids.contains_key(&record.id);
    FIXTURE.old.records.iter().filter(carried).filter(|record| record.memberships.contains(&component)).collect()
}

/// The new ids of those of `records` whose value under `property` is the id `is`.
fn having(names: &MadeStore, records: &[&Record], property: &str, is: Id32) -> BTreeSet<EntityId> {
    let property = names.property(property);
    let has_it = records.iter().filter(|record| record.value(&property) == Some(&Value::EntityId(is)));
    has_it.map(|record| FIXTURE.new_id(&record.id)).collect()
}

/// A text as fwd reads it: one that nothing was ever written into is an empty one.
fn text(read: Result<String, PropertyAccessError>) -> String {
    match read {
        Err(PropertyAccessError::Property(PropertyError::Missing)) => String::new(),
        read => read.unwrap(),
    }
}

async fn ids(context: &Context, selection: &str) -> BTreeSet<EntityId> {
    let found = context.fetch::<Entity>(selection).await;
    found.unwrap_or_else(|error| panic!("{selection}: {error}")).iter().map(View::id).collect()
}

/// The label that a component has in the new store.
fn new_label(kind: Kind) -> String {
    match kind.is_placed() {
        true => format!("{NAMESPACE}{}", kind.component()),
        false => kind.component().to_owned(),
    }
}

#[test]
fn a_node_finds_the_records_of_every_component_by_its_label() {
    let of_component = components(&FIXTURE.store());
    let store = open_immutable(&FIXTURE.store()).unwrap();
    let labels = column(&store, r#"SELECT "label" FROM "_ankurah_model" ORDER BY "label""#);
    let every: Vec<ComponentId> = column(&store, r#"SELECT "id" FROM "_ankurah_model" ORDER BY "label""#)
        .iter()
        .map(|id| ComponentId::EntityId(EntityId::from_base64(id).unwrap()))
        .collect();
    assert_eq!((labels.len(), labels.iter().collect::<BTreeSet<_>>().len()), (14 + 19, 14 + 19));
    through_a_node(&FIXTURE.store(), |context| async move {
        for (label, component) in labels.iter().zip(every) {
            let members = of_component.iter().filter(|(_, of)| of.contains(&component)).map(|(record, _)| *record);
            assert_eq!(ids(&context, &format!("memberof('{label}')")).await, members.collect(), "{label}");
        }
    });
}

#[test]
fn a_selection_of_each_kind_in_a_project_gives_its_records_in_the_former_store() {
    let names = MadeStore::new();
    let projects = members(&names, "project");
    assert_eq!(projects.len(), 2);
    through_a_node(&FIXTURE.store(), |context| async move {
        for kind in Kind::ALL {
            let records = members(&names, kind.component());
            let owner = if kind.is_placed() { PLACEMENT } else { kind.component() };
            // A message's project is named where a record of the Commons' components has it named.
            let placed = if kind.is_placed() || kind == Kind::Message { "memberof('placement') AND " } else { "" };
            let mut found = 0;
            for project in &projects {
                let selection = format!(
                    "{placed}memberof('{}') AND {PROJECT_OF} = '{}'",
                    new_label(kind),
                    FIXTURE.new_id(&project.id).to_base64()
                );
                let expected = having(&names, &records, &format!("{owner}.{PROJECT_OF}"), project.id);
                found += expected.len();
                assert_eq!(ids(&context, &selection).await, expected, "{kind}");
            }
            assert_eq!(found, records.len(), "{kind}");
        }
    });
}

/// A read of several components passes over a record that lacks one of them, so each task is in all of them,
/// whatever was ever written of it.
#[test]
fn a_read_of_a_task_whole_gives_every_task_with_one_that_has_no_text_and_one_whose_priority_was_cleared() {
    let names = MadeStore::new();
    let tasks = members(&names, "task");
    let texts = ["task.what", "task.why", "task.done_when"];
    let has_none = |task: &&Record| texts.iter().all(|text| task.text(&names.property(text)).unwrap().is_none());
    let without_a_text: Vec<&Record> = tasks.iter().copied().filter(has_none).collect();
    let priority = names.property("task.priority");
    let is_cleared = |task: &&Record| matches!(task.present.get(&priority), Some(entry) if entry.value.is_none());
    let cleared: Vec<&Record> = tasks.iter().copied().filter(is_cleared).collect();
    assert!(!without_a_text.is_empty() && !cleared.is_empty(), "{} {}", without_a_text.len(), cleared.len());
    through_a_node(&FIXTURE.store(), |context| async move {
        type Whole = (Title, Description, Reason, AcceptanceCriteria, Priority, Labels);
        let found = context.fetch::<Whole>("memberof('task')").await.unwrap();
        let of = |record: &Record| found.iter().find(|(title, ..)| title.id() == FIXTURE.new_id(&record.id)).unwrap();
        assert_eq!(found.len(), tasks.len());
        for task in &without_a_text {
            let (_, what, why, done_when, ..) = of(task);
            assert_eq!([text(what.description()), text(why.reason()), text(done_when.criteria())], [""; 3]);
        }
        for task in &cleared {
            assert_eq!(of(task).4.priority().unwrap(), None);
        }
    });
}

#[test]
fn a_selection_of_messages_by_their_thread_and_by_their_author_gives_those_of_the_former_store() {
    let names = MadeStore::new();
    let messages = members(&names, "message");
    let named = |property: &str| -> BTreeSet<Id32> {
        let property = names.property(property);
        let values = messages.iter().filter_map(|message| message.value(&property));
        values.map(|value| if let Value::EntityId(id) = value { *id } else { panic!("{value:?}") }).collect()
    };
    let (threads, authors) = (named("message.thread"), named("message.author"));
    assert!(!threads.is_empty() && authors.len() > 1);
    through_a_node(&FIXTURE.store(), |context| async move {
        for (name, property, values) in [("thread", "message.thread", threads), ("by", "message.author", authors)] {
            for value in values {
                let selection = format!("{name} = '{}'", FIXTURE.new_id(&value).to_base64());
                let found = context.fetch::<(Message, Created)>(selection.as_str()).await.unwrap();
                let found: BTreeSet<EntityId> = found.iter().map(|(message, _)| message.id()).collect();
                assert_eq!(found, having(&names, &messages, property, value), "{selection}");
            }
        }
    });
}

#[test]
fn a_description_reads_as_the_text_that_its_string_was() {
    let names = MadeStore::new();
    let intentions = members(&names, "cognition.intention");
    let property = names.property("cognition.intention.description");
    through_a_node(&FIXTURE.store(), |context| async move {
        let found = context.fetch::<(Intention, Description)>("true").await.unwrap();
        assert_eq!(found.len(), intentions.len());
        for (_, description) in found {
            let old = intentions.iter().find(|old| FIXTURE.new_id(&old.id) == description.id()).unwrap();
            let Some(Value::String(string)) = old.value(&property) else { panic!("an intention without one") };
            assert_eq!(text(description.description()), *string);
        }
    });
}

#[test]
fn a_record_is_in_the_components_in_the_place_of_its_former_ones_and_in_those_that_take_what_moved() {
    let names = MadeStore::new();
    let stored = components(&FIXTURE.store());
    let is_in = |record: &Record, label: &str| record.memberships.contains(&names.component(label));
    let has = |record: &Record, property: &str| record.value(&names.property(property)).is_some();
    let mut of_messages = BTreeSet::new();
    let carried = |record: &&Record| FIXTURE.conversion.translation.record_ids.contains_key(&record.id);
    for record in FIXTURE.old.records.iter().filter(carried).filter(|record| record.system_model().is_none()) {
        let mut expected: BTreeSet<ComponentId> = record.memberships.iter().map(|old| FIXTURE.component(old)).collect();
        let mut add = |components: &[EntityId]| expected.extend(components.iter().copied().map(ComponentId::EntityId));
        if is_in(record, "task") {
            add(&[component::<Title>(), component::<Description>(), component::<Reason>()]);
            add(&[component::<AcceptanceCriteria>(), component::<Priority>(), component::<Labels>()]);
        }
        if is_in(record, "scope") || is_in(record, "decision") {
            add(&[component::<Title>()]);
        }
        if is_in(record, "cognition.intention") {
            add(&[component::<Title>(), component::<Description>()]);
        }
        if is_in(record, "message") {
            add(&[component::<Message>(), component::<Created>()]);
            // Those of the fixture that were ever edited or resolved still are.
            if has(record, "message.edited") {
                add(&[component::<Edited>()]);
            }
            if has(record, "message.resolved") {
                add(&[component::<Closed>()]);
            }
            expected.insert(FIXTURE.component(&names.component(PLACEMENT)));
            of_messages.insert(expected.len());
        }
        assert_eq!(stored[&FIXTURE.new_id(&record.id)], expected, "{}", record.id);
    }
    assert_eq!(of_messages, [4, 5].into());
}

/// A component whose definition is not there when its first record comes is named by its id for good. So the
/// store has every one that fwd writes, also those that no record of the former store calls for.
#[test]
fn a_store_without_messages_in_which_nothing_was_closed_or_edited_has_the_components_of_those_all_the_same() {
    let mut store = MadeStore::new();
    let of = ["message", "records.closed", "records.edited"].map(|label| store.component(label));
    let is_out: BTreeSet<Id32> = store
        .fixture
        .records
        .iter()
        .filter(|record| record.memberships.iter().any(|component| of.contains(component)))
        .map(|record| record.id)
        .collect();
    store.made.take_out(|record| is_out.contains(record));
    let converted = Converted::of(store.survey());
    let new = open_immutable(&converted.store()).unwrap();
    let labels = column(&new, r#"SELECT "label" FROM "_ankurah_model""#);
    for component in commons::written_by_fwd() {
        let label = component.descriptor.label;
        assert_eq!(labels.iter().filter(|of| *of == label).count(), 1, "{label}");
    }
    let names = [
        column(&new, r#"SELECT "materialization_table_name" FROM "_ankurah_sqlite_model_map""#),
        column(&new, r#"SELECT "column_name" FROM "_ankurah_sqlite_column_map""#),
    ];
    assert!(names.concat().iter().all(|name| !name.starts_with("m_") && !name.starts_with("p_")), "{names:?}");
    let messages = through_a_node(&converted.store(), |context| async move {
        context.fetch::<(Message, Closed)>("true").await.unwrap().len()
    });
    assert_eq!(messages, 0);
}
