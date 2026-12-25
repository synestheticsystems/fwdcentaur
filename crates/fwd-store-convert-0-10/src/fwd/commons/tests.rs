use super::table::{lines, TABLE};
use super::*;
use crate::carry::c8df01cc::shapes::Id32;

/// What refuses the table once `alter` has changed its lines.
fn differing(alter: impl FnOnce(&mut Vec<Line>)) -> Vec<(String, String)> {
    let mut lines = lines(TABLE);
    alter(&mut lines);
    match Minted::held_to_the_commons(lines) {
        Ok(_) => Vec::new(),
        Err(OfTwoCommits(differing)) => differing.into_iter().map(|line| (line.label, line.name)).collect(),
    }
}

/// The line that is `of` a component labelled `label` and has this name.
fn line<'a>(lines: &'a mut [Line], of: Sort, label: &str, name: &str) -> &'a mut Line {
    lines.iter_mut().find(|line| line.of == of && line.label == label && line.name == name).unwrap()
}

#[test]
fn the_table_gives_the_ids_that_the_linked_commons_states() {
    let minted = Minted::of_the_table().unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(minted.component("records.created").new, Some(component::<Created>()));
    assert_eq!(minted.property("records.closed", "outcome").new, Some(property::<Closed>("outcome")));
}

#[test]
fn a_table_with_one_new_id_changed_is_refused_with_the_name_of_its_line() {
    for (of, label, name) in [
        (Sort::Component, "records.created", "Created"),
        (Sort::Component, "git.checkout_state", "CheckoutState"),
        (Sort::Property, "records.created", "by"),
        (Sort::Property, "cognition.intention", "title"),
        (Sort::Property, "cognition.intention", "description"),
    ] {
        let another = Some(EntityId::from_bytes([1; 32]));
        let refused = differing(|lines| line(lines, of, label, name).new = another);
        assert_eq!(refused, [(label.to_owned(), name.to_owned())]);
    }
}

#[test]
fn a_property_that_the_linked_commons_does_not_have_is_refused() {
    let refused = differing(|lines| line(lines, Sort::Property, "records.created", "by").name = "whom".into());
    assert_eq!(refused, [("records.created".to_owned(), "whom".to_owned())]);
}

#[test]
fn an_id_of_the_commons_that_no_line_gives_refuses_nothing() {
    let title = component::<Title>();
    assert!(lines(TABLE).iter().all(|line| line.of != Sort::Component || line.new != Some(title)));
    let without = |lines: &mut Vec<Line>| lines.retain(|line| line.label != "records.note");
    assert!(differing(without).is_empty());
}

/// The namespaces `graph` and `work` are not linked, since fwd stores nothing of them any longer.
#[test]
fn the_linked_commons_has_every_component_of_the_table_but_those_of_the_namespaces_left_out() {
    let minted = Minted::of_the_table().unwrap();
    let without: Vec<&str> = minted
        .lines
        .iter()
        .filter(|line| line.of == Sort::Component)
        .filter(|line| linked_as(&line.label).is_none())
        .map(|line| line.label.as_str())
        .collect();
    assert_eq!(without, ["graph.dyn_edge", "graph.edge_kind", "work.scope", "work.submission", "work.task"]);
}

#[test]
fn nothing_takes_the_place_of_a_definition_that_was_dropped_or_moved_or_whose_component_is_not_linked() {
    let minted = Minted::of_the_table().unwrap();
    let in_place: Vec<Id32> = minted.in_place().map(|(line, _)| line.old).collect();
    let component = |label| minted.component(label).old;
    let property = |label, name| minted.property(label, name).old;
    for id in [component("records.closed"), property("records.closed", "by"), component("cognition.claim")] {
        assert!(in_place.contains(&id));
    }
    let dropped = property("cognition.claim", "title");
    let moved = property("cognition.intention", "title");
    for id in
        [dropped, moved, component("graph.edge_kind"), property("graph.edge_kind", "name"), component("work.scope")]
    {
        assert!(!in_place.contains(&id));
    }
}

#[test]
fn the_components_that_fwd_writes_are_bound_whatever_the_records_are_in_and_another_where_one_is_in_it() {
    let labels = |bound: Vec<MintedComponent>| bound.iter().map(|of| of.descriptor.label).collect::<Vec<_>>();
    let of_none = labels(bound(&HashSet::new()));
    assert_eq!(of_none.len(), 14);
    assert!(of_none.contains(&"org.ankurah.commons.records.closed"));
    let of_two = labels(bound(&[component::<Created>(), component::<Note>()].into()));
    assert_eq!(of_two[..14], of_none);
    assert_eq!(of_two[14..], ["org.ankurah.commons.records.note"]);
}

#[test]
fn the_definitions_of_a_component_are_itself_its_properties_and_their_declarations() {
    for (component, definitions) in [
        (MintedComponent::of::<Intention>(), 1),
        (MintedComponent::of::<Title>(), 3),
        (MintedComponent::of::<Closed>(), 9),
    ] {
        assert_eq!(component.definitions().len(), definitions, "{}", component.descriptor.label);
    }
}
