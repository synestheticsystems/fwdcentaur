use super::*;
use crate::carry::c8df01cc::survey::PropertyDef;
use crate::fwd::commons::Minted;
use crate::testing::converted::FIXTURE;
use crate::testing::made_store::MadeStore;

/// What refuses the fixture's store once `alter` has changed its definition of `place`, or once it has none.
fn refused_with(place: &Place, alter: Option<fn(&mut PropertyDef)>) -> Vec<Refusal> {
    let mut catalog = FIXTURE.old.catalog.clone();
    let property = Own::of(&catalog).unwrap().property(place.component, place.property).unwrap();
    match alter {
        Some(alter) => alter(catalog.properties.get_mut(&property).unwrap()),
        None => catalog.declarations.retain(|declaration| declaration.property != property),
    }
    refused(&Own::of(&catalog).unwrap(), &FIXTURE.conversion.kinds, &FIXTURE.conversion.holds)
}

#[test]
fn a_store_without_one_of_the_properties_or_with_one_of_another_kind_is_refused_with_its_name() {
    for place in OF_A_FORMER_ID.iter().chain(&OF_A_HOLDS_COMMENT) {
        let missing = refused_with(place, None);
        let of_another_kind = refused_with(place, Some(|property| property.value_type = "i64".into()));
        let of_another_backend = refused_with(place, Some(|property| property.backend = "a third".into()));
        for refused in [missing, of_another_kind, of_another_backend] {
            let [Refusal::NoPlaceFor { component, property, .. }] = refused[..] else { panic!("{refused:?}") };
            assert_eq!((component, property), (place.component, place.property));
        }
    }
}

#[test]
fn a_store_in_which_nothing_needs_a_place_is_not_asked_for_one() {
    let mut catalog = FIXTURE.old.catalog.clone();
    catalog.declarations.clear();
    let kinds = Kinds::of(&FIXTURE.old, &Minted::of_the_table().unwrap(), |_| false).0;
    // Its mark is another too, without a property.
    let refused = refused(&Own::of(&catalog).unwrap(), &kinds, &Holds::default());
    assert!(matches!(refused[..], [Refusal::AnotherMark { .. }]), "{refused:?}");
}

#[test]
fn a_store_that_never_had_a_former_id_is_refused_for_each_property_of_one() {
    let mut store = MadeStore::new();
    store.take_out_component("formerid");
    let refused = store.refused();
    assert_eq!(refused.len(), 3, "{refused:?}");
    assert!(refused.iter().all(|refusal| matches!(refusal, Refusal::NoPlaceFor { component: "formerid", .. })));
}

/// The comment of a hold is a message, whose project the placement names.
#[test]
fn a_store_that_holds_a_hold_and_no_placement_is_refused_and_one_without_either_is_not() {
    let mut store = MadeStore::new();
    store.take_out_component("placement");
    store.take_out_messages();
    let refusal = store.refusal();
    assert!(matches!(refusal, Refusal::NoPlaceFor { component: "placement", property: "project", .. }), "{refusal}");

    store.take_out_holds();
    store.converted();
}

#[test]
fn a_component_that_has_the_label_of_the_mark_and_another_shape_is_refused() {
    let mut store = MadeStore::new();
    let mark = store.component(MIGRATED);
    store.made.property(mark, "who", "lww", "string");
    let refusal = store.refusal();
    assert!(matches!(refusal, Refusal::AnotherMark { .. }), "{refusal}");

    let refused = refused_with(&OF_THE_MARK, Some(|property| property.value_type = "json".into()));
    assert!(matches!(refused[..], [Refusal::AnotherMark { .. }]), "{refused:?}");
}
