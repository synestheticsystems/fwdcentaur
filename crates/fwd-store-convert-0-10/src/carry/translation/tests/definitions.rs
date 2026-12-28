//! The components and properties that the new store has in place of old ones.

use super::*;
use crate::carry::c8df01cc::made::{add, batch as old_batch, set};
use crate::carry::change::rekeyed;
use crate::carry::translation::plan::{Moved, NewDefinition};

const GONE: &str = "definition that another replaces";

/// `plan` with `ids` not carried.
fn without(mut plan: Plan, ids: impl IntoIterator<Item = Id32>) -> Plan {
    plan.not_carried.extend(ids.into_iter().map(|id| (id, GONE)));
    plan
}

/// `change`, whose text is under `from`, with it under `to`.
fn with_key(change: &[u8], from: old::PropertyId, to: PropertyId) -> proto::Operation {
    let diff = rekeyed(change, &[(from.to_string(), to.to_string())].into()).unwrap();
    batch("yrs", vec![proto::BackendOperation { diff }])
}

#[test]
fn what_is_under_a_mapped_definition_goes_under_the_one_in_its_place() {
    let mut made = Made::with_a_root();
    let (kind, word) = made.component("kind", "word");
    let words = made.property(kind, "words", "yrs", "string");
    let change = text(words, "some words");
    let record = made.record_of(vec![set(&[(word, string("a"))]), old_batch("yrs", vec![change.clone()]), add(kind)]);
    let definitions = [component_id(kind), id_of(word), id_of(words)];
    let survey = made.survey().unwrap();
    let declarations = survey.catalog.declarations.iter().map(|declaration| declaration.id);
    let mut plan = without(root_aside(made.root), definitions.into_iter().chain(declarations));
    plan.mapped = definitions.into_iter().zip([new_id(1), new_id(2), new_id(3)]).collect();

    let translation = Translation::of(&survey, &plan).unwrap();
    let old: Vec<Id32> = translation.records.iter().map(|record| record.old).collect();
    assert_eq!(old, [record], "no definition of them is carried");
    let expected = [
        sets([(PropertyId::EntityId(new_id(2)), new_string("a"))]),
        with_key(&change, words, PropertyId::EntityId(new_id(3))),
        adds(new_id(1)),
    ];
    assert_eq!(translation.event(&record).operations().0, expected);
}

#[test]
fn a_moved_value_goes_to_its_new_property_and_the_others_stay() {
    let mut made = Made::with_a_root();
    let (kind, title) = made.component("kind", "title");
    let word = made.property(kind, "word", "lww", "string");
    let why = made.property(kind, "why", "yrs", "string");
    let change = text(why, "because");
    let values = [(title, string("a title")), (word, string("a word"))];
    let record = made.record_of(vec![set(&values), old_batch("yrs", vec![change.clone()]), add(kind)]);
    let cleared = made.update(record, &[], &[(title, None)]);
    let mut plan = root_aside(made.root);
    plan.moved = [
        (id_of(title), Moved::To(NewDefinition::Of(new_id(1)))),
        (id_of(why), Moved::To(NewDefinition::Of(new_id(2)))),
    ]
    .into();

    let translation = carried(&made, &plan);
    let new_title = PropertyId::EntityId(new_id(1));
    let expected = [
        sets([(new_title, new_string("a title")), (translation.property(word), new_string("a word"))]),
        with_key(&change, why, PropertyId::EntityId(new_id(2))),
        translation.adds(kind),
    ];
    assert_eq!(translation.event(&record).operations().0, expected);
    assert_eq!(translation.event(&cleared).operations().0, [sets([(new_title, None)])]);
}

#[test]
fn a_component_brings_others_directly_after_it_in_the_order_of_the_plan() {
    let mut made = Made::with_a_root();
    let (kind, _) = made.component("kind", "word");
    let (other, _) = made.component("other", "word");
    let record = made.record(&[kind, other], &[]);
    let later = made.record(&[other], &[]);
    let joins = made.update(later, &[kind], &[]);
    let mut plan = root_aside(made.root);
    plan.brings = [(component_id(kind), [new_id(9), new_id(1)].map(NewDefinition::Of).into())].into();
    let translation = carried(&made, &plan);
    let with_those_it_brings = [translation.adds(kind), adds(new_id(9)), adds(new_id(1))];
    let creation = [with_those_it_brings.as_slice(), &[translation.adds(other)]].concat();
    assert_eq!(translation.event(&record).operations().0, creation);
    assert_eq!(translation.event(&later).operations().0, [translation.adds(other)]);
    assert_eq!(translation.event(&joins).operations().0, with_those_it_brings);
}

/// A store whose `kind` is to bring `place` and to give it the values of `project`, each named in the plan
/// by its old id, and a record of `kind` with such a value.
fn a_store_of_a_moved_project() -> (Made, Plan, [Id32; 5]) {
    let mut made = Made::with_a_root();
    let (kind, project) = made.component("kind", "project");
    let (place, of_place) = made.component("place", "project");
    let record = made.record(&[kind], &[(project, string("p"))]);
    let mut plan = root_aside(made.root);
    let [kind, place] = [kind, place].map(component_id);
    let [project, of_place] = [project, of_place].map(id_of);
    plan.brings = [(kind, vec![NewDefinition::InPlaceOf(place)])].into();
    plan.moved = [(project, Moved::To(NewDefinition::InPlaceOf(of_place)))].into();
    (made, plan, [record, kind, place, project, of_place])
}

#[test]
fn a_value_moves_to_what_takes_the_place_of_an_old_definition() {
    let (made, plan, [record, kind, place, _, of_place]) = a_store_of_a_moved_project();
    let translation = carried(&made, &plan);
    let new = |old| translation.record_ids[&old];
    let under_the_other = sets([(PropertyId::EntityId(new(of_place)), new_string("p"))]);
    let expected = [under_the_other, adds(new(kind)), adds(new(place))];
    assert_eq!(translation.event(&record).operations().0, expected);

    // Also where another definition is in its place.
    let declarations = made.survey().unwrap().catalog.declarations.into_iter();
    let of_those = declarations.filter(|declaration| declaration.model == place).map(|declaration| declaration.id);
    let mut plan = without(plan, of_those.chain([place, of_place]));
    plan.mapped = [(place, new_id(1)), (of_place, new_id(2))].into();
    let translation = carried(&made, &plan);
    let under_the_mapped = sets([(PropertyId::EntityId(new_id(2)), new_string("p"))]);
    let expected = [under_the_mapped, adds(translation.record_ids[&kind]), adds(new_id(1))];
    assert_eq!(translation.event(&record).operations().0, expected);
}

#[test]
fn a_target_that_the_store_does_not_define_or_that_is_not_carried_is_refused() {
    let (made, mut plan, [record, kind, place, project, of_place]) = a_store_of_a_moved_project();
    plan.brings.insert(kind, vec![NewDefinition::InPlaceOf(of_place)]);
    let role = Role::Component;
    assert_refused!(refusal(&made, &plan), record, CannotCarry::NotDefined { role: of, id } if (*of, *id) == (role, of_place));
    plan.brings.clear();
    plan.moved.insert(project, Moved::To(NewDefinition::InPlaceOf(place)));
    let role = Role::Property;
    assert_refused!(refusal(&made, &plan), record, CannotCarry::NotDefined { role: of, id } if (*of, *id) == (role, place));

    let (made, plan, [record, .., of_place]) = a_store_of_a_moved_project();
    let refused = refusals(&made.survey().unwrap(), &without(plan, [of_place]));
    let value = refused.into_iter().find(|refused| refused.record == record).unwrap();
    assert_refused!(value, record, CannotCarry::NotCarried { role: Role::Property, id, .. } if *id == of_place);
}

#[test]
fn a_creation_event_is_translated_after_the_definitions_it_goes_by() {
    // The last record of each goes by one definition that nothing else has translated before it.
    let mut in_a_component = Made::with_a_root();
    let (kind, _) = in_a_component.component("kind", "word");
    in_a_component.record(&[kind], &[]);

    let mut with_a_text = Made::with_a_root();
    let (kind, _) = with_a_text.component("kind", "word");
    let words = with_a_text.property(kind, "words", "yrs", "string");
    with_a_text.record_of(vec![old_batch("yrs", vec![text(words, "a")]), add(kind)]);

    let (moving, plan, _) = a_store_of_a_moved_project();
    let bringing = Plan { brings: plan.brings.clone(), ..root_aside(moving.root) };
    let moving_plan = Plan { moved: plan.moved.clone(), ..root_aside(moving.root) };

    let stores = [
        (&in_a_component, root_aside(in_a_component.root)),
        (&with_a_text, root_aside(with_a_text.root)),
        (&moving, bringing),
        (&moving, moving_plan),
    ];
    for (made, plan) in stores {
        let translation = Translation::of(&turned(made), &plan).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(translation.record_ids, carried(made, &plan).record_ids);
    }
}

#[test]
fn a_component_that_a_record_would_be_added_to_twice_is_refused() {
    let mut made = Made::with_a_root();
    let (kind, _) = made.component("kind", "word");
    let (other, _) = made.component("other", "word");
    let record = made.record(&[kind], &[]);
    let again = made.update(record, &[other], &[]);
    let mut plan = root_aside(made.root);
    plan.brings = [kind, other].map(|component| (component_id(component), vec![NewDefinition::Of(new_id(1))])).into();
    assert_refused!(refusal(&made, &plan), again, CannotCarry::ComponentTwice(id) if *id == new_id(1).to_string());
}

#[test]
fn two_properties_of_a_record_that_become_one_are_refused() {
    let mut made = Made::with_a_root();
    let (kind, first) = made.component("kind", "first");
    let second = made.property(kind, "second", "lww", "string");
    let record = made.record(&[kind], &[(first, string("a"))]);
    let later = made.update(record, &[], &[(second, string("b"))]);
    let of_another = made.record(&[kind], &[(second, string("c"))]);
    let mut plan = root_aside(made.root);
    plan.moved = [first, second].map(|property| (id_of(property), Moved::To(NewDefinition::Of(new_id(1))))).into();
    let refused = refusal(&made, &plan);
    assert_ne!(refused.event, Some(of_another));
    assert_refused!(refused, later, CannotCarry::TwoPropertiesBecomeOne { first: a, second: b, .. } if (*a, *b) == (first, second));
}

#[test]
fn what_is_under_a_definition_that_has_nothing_in_its_place_is_refused_with_why() {
    let mut made = Made::with_a_root();
    let (kind, word) = made.component("kind", "word");
    let in_the_component = made.record(&[kind], &[]);
    let plan = without(root_aside(made.root), [component_id(kind)]);
    let refused = refusals(&made.survey().unwrap(), &plan);
    let member = refused.into_iter().find(|refused| refused.record == in_the_component).unwrap();
    assert_refused!(member, in_the_component, CannotCarry::NotCarried { role: Role::Component, id, why: GONE } if *id == component_id(kind));

    let mut made = Made::with_a_root();
    let (kind, other_word) = made.component("kind", "word");
    assert_eq!(word, other_word);
    let with_a_value = made.record(&[kind], &[(word, None)]);
    let plan = without(root_aside(made.root), [id_of(word)]);
    let refused = refusals(&made.survey().unwrap(), &plan);
    let value = refused.into_iter().find(|refused| refused.record == with_a_value).unwrap();
    assert_refused!(value, with_a_value, CannotCarry::NotCarried { role: Role::Property, id, why: GONE } if *id == id_of(word));
}

#[test]
fn what_is_under_a_record_that_defines_nothing_is_refused() {
    let mut made = Made::with_a_root();
    let (kind, word) = made.component("kind", "word");
    let (component, property) = (old::ModelId::EntityId(id_of(word)), old::PropertyId::EntityId(component_id(kind)));
    let record = made.record(&[component], &[]);
    let plan = root_aside(made.root);
    assert_refused!(refusal(&made, &plan), record, CannotCarry::NotDefined { role: Role::Component, .. });
    let mut made = Made::with_a_root();
    let (kind, _) = made.component("kind", "word");
    let record = made.record(&[kind], &[(property, string("a"))]);
    assert_refused!(refusal(&made, &plan), record, CannotCarry::NotDefined { role: Role::Property, .. });
}

#[test]
fn a_text_under_a_key_that_is_no_property_is_refused() {
    let mut made = Made::with_a_root();
    let (kind, word) = made.component("kind", "word");
    let words = made.property(kind, "words", "yrs", "string");
    let odd = rekeyed(&text(words, "a"), &[(words.to_string(), "words".to_owned())].into()).unwrap();
    let record = made.record_of(vec![old_batch("yrs", vec![odd]), add(kind)]);
    assert_refused!(refusal(&made, &root_aside(made.root)), record, CannotCarry::Shape(old::ShapeError::Id(key)) if key == "words");
    // Nor is one of another backend.
    let mut made = Made::with_a_root();
    let (kind, _) = made.component("kind", "word");
    let record = made.record_of(vec![old_batch("yrs", vec![text(word, "a")]), add(kind)]);
    assert_refused!(refusal(&made, &root_aside(made.root)), record,
        CannotCarry::BackendNotDeclared { property, backend: "yrs" } if *property == word);
}
