//! What an event is, and its place among the others.

use old::{AuthorId, Clock, ModelId, SystemModel, SystemProperty};

use super::*;
use crate::carry::c8df01cc::made::{add, batch as old_batch, change, set};

/// A store with one component, `kind`, and its one property, `word`.
fn a_kind() -> (Made, ModelId, old::PropertyId) {
    let mut made = Made::with_a_root();
    let (kind, word) = made.component("kind", "word");
    (made, kind, word)
}

#[test]
fn an_event_is_carried_with_its_operations_in_their_order() {
    let (mut made, kind, word) = a_kind();
    let (other, _) = made.component("other", "word");
    let record = made.record_of(vec![add(other), set(&[(word, string("first"))]), add(kind)]);
    let cleared = made.update(record, &[], &[(word, None)]);
    let translation = carried(&made, &root_aside(made.root));
    let key = translation.property(word);
    let creation = [translation.adds(other), sets([(key, new_string("first"))]), translation.adds(kind)];
    assert_eq!(translation.event(&record).operations().0, creation);
    assert_eq!(translation.event(&cleared).operations().0, [sets([(key, None)])]);
}

#[test]
fn a_definition_is_carried_as_the_record_it_is_under_ankurahs_own_new_numbers() {
    let (made, kind, word) = a_kind();
    let translation = carried(&made, &root_aside(made.root));
    let key = |property| PropertyId::System(property);
    let label = sets([
        (key(proto::SystemProperty::Label), new_string("kind")),
        (key(proto::SystemProperty::Name), new_string("kind")),
    ]);
    let added = |component| proto::Operation::Membership(proto::Membership::Add(ComponentId::System(component)));
    assert_eq!(translation.event(&component_id(kind)).operations().0, [label, added(proto::SystemComponent::Model)]);

    let reference = |id| Some(Value::Ref(translation.record_ids[&id]));
    let property = sets([
        (key(proto::SystemProperty::Name), new_string("word")),
        (key(proto::SystemProperty::MintedFor), reference(component_id(kind))),
        (key(proto::SystemProperty::Backend), new_string("lww")),
        (key(proto::SystemProperty::ValueType), new_string("string")),
    ]);
    let expected = [property, added(proto::SystemComponent::Property)];
    assert_eq!(translation.event(&id_of(word)).operations().0, expected);
    let declared = sets([
        (key(proto::SystemProperty::Model), reference(component_id(kind))),
        (key(proto::SystemProperty::Property), reference(id_of(word))),
        (key(proto::SystemProperty::Optional), Some(Value::Bool(false))),
    ]);
    let declaration = made.survey().unwrap().catalog.declarations[0].id;
    let expected = [declared, added(proto::SystemComponent::ModelProperty)];
    assert_eq!(translation.event(&declaration).operations().0, expected);
}

#[test]
fn an_event_after_two_that_did_not_know_of_each_other_follows_both() {
    let (mut made, kind, word) = a_kind();
    let record = made.record(&[kind], &[]);
    let creation = Clock(vec![(1, record)]);
    made.update_after(creation.clone(), record, &[], &[(word, string("one"))]);
    made.update_after(creation, record, &[], &[(word, string("other"))]);
    let tips = made.head(&record);
    assert_eq!(tips.0.len(), 2);
    let joining = made.update(record, &[], &[(word, string("both"))]);

    let translation = carried(&made, &root_aside(made.root));
    let new = translation.event(&joining);
    let mut parents: Vec<_> = tips.0.iter().map(|(at, id)| (*at, translation.event_ids[id].clone())).collect();
    parents.sort_by(|(_, a), (_, b)| a.cmp(b));
    assert_eq!((new.parent.entries(), new.generation()), (parents.as_slice(), 3));
    assert_eq!((translation.met.events_with_several_parents, translation.met.settled_ties), (1, 1));
}

#[test]
fn several_batches_of_one_backend_and_several_changes_in_one_are_carried_as_they_stand() {
    let (mut made, kind, word) = a_kind();
    let values = |text| [(word, string(text))];
    let two_changes = old_batch("lww", vec![change(&values("a")), change(&values("b"))]);
    let record = made.record_of(vec![two_changes, set(&values("c")), add(kind)]);
    let translation = carried(&made, &root_aside(made.root));
    let key = translation.property(word);
    let written = |text| last_writer_wins(&[(key, new_string(text))].into()).unwrap();
    let expected =
        [batch("lww", vec![written("a"), written("b")]), batch("lww", vec![written("c")]), translation.adds(kind)];
    assert_eq!(translation.event(&record).operations().0, expected);
    let met = &translation.met;
    assert_eq!((met.events_with_several_batches_of_a_backend, met.batches_of_several_changes), (1, 1));
}

#[test]
fn an_attested_event_is_refused() {
    let (mut made, kind, _) = a_kind();
    made.attestations = vec![vec![1]];
    let record = made.record(&[kind], &[]);
    assert_refused!(refusal(&made, &root_aside(made.root)), record, CannotCarry::Attested);
}

#[test]
fn an_event_with_an_author_is_refused() {
    let (mut made, kind, _) = a_kind();
    let named = Id32([3; 32]);
    made.author = AuthorId::Id(named);
    let record = made.record(&[kind], &[]);
    assert_refused!(refusal(&made, &root_aside(made.root)), record, CannotCarry::AuthorIsNamed(id) if *id == named);
}

#[test]
fn an_event_whose_author_is_the_root_is_refused() {
    let (mut made, kind, _) = a_kind();
    made.author = AuthorId::Root;
    let record = made.record(&[kind], &[]);
    assert_refused!(refusal(&made, &root_aside(made.root)), record, CannotCarry::AuthorIsRoot);
}

#[test]
fn a_record_in_the_system_component_is_refused_where_the_plan_carries_it() {
    let (mut made, ..) = a_kind();
    let record = made.record(&[ModelId::System(SystemModel::System)], &[]);
    assert_refused!(refusal(&made, &root_aside(made.root)), record, CannotCarry::SystemComponent);
}

#[test]
fn a_value_under_the_item_of_a_root_or_under_the_id_is_refused() {
    let (mut made, kind, _) = a_kind();
    let item = made.record(&[kind], &[(old::PropertyId::System(SystemProperty::Item), string("a"))]);
    assert_refused!(refusal(&made, &root_aside(made.root)), item, CannotCarry::ItemProperty);
    let (mut made, kind, _) = a_kind();
    let id = made.record(&[kind], &[(old::PropertyId::Id, string("a"))]);
    assert_refused!(refusal(&made, &root_aside(made.root)), id, CannotCarry::IdProperty);
}

#[test]
fn a_change_of_an_unknown_backend_is_refused() {
    let (mut made, kind, _) = a_kind();
    let record = made.record_of(vec![old_batch("pn_counter", vec![vec![1]]), add(kind)]);
    assert_refused!(refusal(&made, &root_aside(made.root)), record, CannotCarry::Backend(name) if name == "pn_counter");
}

#[test]
fn a_change_of_another_backend_than_the_propertys_is_refused() {
    let (mut made, kind, _) = a_kind();
    let text = made.property(kind, "text", "yrs", "string");
    let record = made.record(&[kind], &[(text, string("a"))]);
    assert_refused!(refusal(&made, &root_aside(made.root)), record,
        CannotCarry::BackendNotDeclared { property, backend: "lww" } if *property == text);
}

#[test]
fn a_value_of_another_kind_than_the_propertys_is_refused() {
    let (mut made, kind, word) = a_kind();
    let record = made.record(&[kind], &[(word, Some(old::Value::I64(1)))]);
    assert_refused!(refusal(&made, &root_aside(made.root)), record,
        CannotCarry::KindNotDeclared { property, declared } if (*property, declared.as_str()) == (word, "string"));
}

#[test]
fn a_change_of_nothing_is_refused() {
    let (mut made, kind, _) = a_kind();
    let record = made.record_of(vec![set(&[]), add(kind)]);
    assert_refused!(refusal(&made, &root_aside(made.root)), record, CannotCarry::EmptyChange);
}

#[test]
fn a_creation_event_that_adds_no_component_is_refused() {
    let (mut made, _, word) = a_kind();
    let record = made.record(&[], &[(word, string("a"))]);
    assert_refused!(refusal(&made, &root_aside(made.root)), record, CannotCarry::CreationWithoutComponent);
}

#[test]
fn an_event_that_does_nothing_is_refused() {
    let (mut made, kind, _) = a_kind();
    let record = made.record(&[kind], &[]);
    let empty = made.update(record, &[], &[]);
    assert_refused!(refusal(&made, &root_aside(made.root)), empty, CannotCarry::NothingLeft);
}

#[test]
fn an_event_whose_parent_is_not_carried_is_refused() {
    let (mut made, kind, word) = a_kind();
    let record = made.record(&[kind], &[]);
    let child = made.update(record, &[], &[(word, string("a"))]);
    let mut survey = made.survey().unwrap();
    let elsewhere = component_id(kind);
    let nth = survey.index[&record];
    survey.records[nth].events[1].parent = Clock(vec![(1, Id32([8; 32]))]);
    let mut refused = refusals(&survey, &root_aside(made.root));
    assert_refused!(refused.remove(0), child, CannotCarry::ParentNotCarried(id) if *id == Id32([8; 32]));
    // An event of another record is no parent either.
    survey.records[nth].events[1].parent = Clock(vec![(1, elsewhere)]);
    let mut refused = refusals(&survey, &root_aside(made.root));
    assert_refused!(refused.remove(0), child, CannotCarry::ParentNotCarried(id) if *id == elsewhere);
}

#[test]
fn what_names_a_refused_record_or_event_is_refused_for_that_and_one_refused_for_itself_says_so() {
    let (mut made, kind, _) = a_kind();
    let to = made.property(kind, "to", "lww", "entityid");
    let refused = made.record(&[kind], &[(old::PropertyId::Id, string("a"))]);
    let names_it = made.record(&[kind], &[(to, Some(old::Value::EntityId(refused)))]);
    let after_it = made.update(refused, &[], &[(to, None)]);
    let of_its_own = made.update(refused, &[], &[]);
    let found = refusals(&made.survey().unwrap(), &root_aside(made.root));
    let of = |event| &found.iter().find(|refused| refused.event == Some(event)).unwrap().refusal;
    assert_eq!(found.len(), 4);
    assert!(matches!(of(refused), CannotCarry::IdProperty));
    assert!(matches!(of(names_it), CannotCarry::NamesRefused { role: Role::Reference, id } if *id == refused));
    assert!(matches!(of(after_it), CannotCarry::ParentNotCarried(id) if *id == refused));
    assert!(matches!(of(of_its_own), CannotCarry::NothingLeft));
}

#[test]
fn a_state_that_holds_more_than_its_events_gave_it_is_refused() {
    let (mut made, kind, _) = a_kind();
    let record = made.record(&[kind], &[]);
    let mut survey = made.survey().unwrap();
    let nth = survey.index[&record];
    survey.records[nth].state.attestations.push(vec![1]);
    survey.records[nth].state.buffers.push(("pn_counter".into(), vec![1]));
    let refused = refusals(&survey, &root_aside(made.root));
    assert!(refused.iter().all(|refused| (refused.record, refused.event) == (record, None)));
    let refusals: Vec<_> = refused.iter().map(|refused| &refused.refusal).collect();
    assert!(
        matches!(refusals.as_slice(), [CannotCarry::StateAttested, CannotCarry::StateBackend(name)] if name == "pn_counter"),
        "{refusals:?}"
    );
}

#[test]
fn a_refusal_of_a_store_names_each_sort_once_with_how_many_more_there_are() {
    let (mut made, kind, _) = a_kind();
    made.author = AuthorId::Root;
    let first = made.record(&[kind], &[]);
    made.record(&[kind], &[]);
    let error = Translation::of(&made.survey().unwrap(), &root_aside(made.root)).unwrap_err().to_string();
    let line = format!("  event {first} of record {first}: its author is the system root, which Ankurah 0.10 does not have, and 1 more such");
    assert_eq!(error, format!("the store holds what cannot be carried:\n{line}"));
}
