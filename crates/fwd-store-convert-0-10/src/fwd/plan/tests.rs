//! The plan that the fixture gives, entry by entry.

use std::collections::{BTreeMap, BTreeSet};

use ankurah::{EntityId, Value as New};
use ankurah_commons::cognition::Intention;
use ankurah_commons::messaging::Message;
use ankurah_commons::records::{
    AcceptanceCriteria, Closed, Created, Description, Edited, Labels, Priority, Reason, Title,
};

use super::*;
use crate::carry::c8df01cc::shapes::{ModelId, PropertyId, Value};
use crate::carry::translation::plan::{Moved, NewDefinition};
use crate::fwd::commons::{component, property};
use crate::testing::fixture;
use crate::testing::made_store::MadeStore;

fn plan_of(store: &MadeStore) -> Plan {
    let own = Own::of(&store.fixture.catalog).unwrap();
    let (not_carried, refused) = NotCarried::of(&store.fixture, &own, &store.minted);
    assert!(refused.is_empty(), "{refused:?}");
    plan(&store.fixture, &own, &store.minted, &not_carried)
}

fn of(store: &MadeStore, name: &str) -> Id32 {
    match store.property(name) {
        PropertyId::EntityId(id) => id,
        built_in => panic!("{built_in}"),
    }
}

fn component_of(store: &MadeStore, label: &str) -> Id32 {
    match store.component(label) {
        ModelId::EntityId(id) => id,
        ModelId::System(built_in) => panic!("{built_in:?}"),
    }
}

#[test]
fn twenty_properties_move_each_to_the_one_that_takes_its_values() {
    let store = MadeStore::new();
    let to = |id: EntityId| Moved::To(NewDefinition::Of(id));
    let expected = [
        ("task.title", to(property::<Title>("title"))),
        ("task.what", to(property::<Description>("description"))),
        ("task.why", to(property::<Reason>("reason"))),
        ("task.done_when", to(property::<AcceptanceCriteria>("criteria"))),
        ("task.priority", to(property::<Priority>("priority"))),
        ("task.labels", to(property::<Labels>("labels"))),
        ("scope.title", to(property::<Title>("title"))),
        ("decision.title", to(property::<Title>("title"))),
        ("message.project", Moved::To(NewDefinition::InPlaceOf(of(&store, "placement.project")))),
        ("message.author", to(property::<Created>("by"))),
        ("message.created", to(property::<Created>("created"))),
        ("message.content", to(property::<Message>("content"))),
        ("message.reply_to", to(property::<Message>("reply_to"))),
        ("message.thread", to(property::<Message>("thread"))),
        ("message.edited", to(property::<Edited>("edited"))),
        ("message.edited_by", to(property::<Edited>("by"))),
        ("message.resolved", to(property::<Closed>("closed"))),
        ("message.resolved_by", to(property::<Closed>("by"))),
        ("cognition.intention.title", to(property::<Title>("title"))),
        ("cognition.intention.description", Moved::ToText(NewDefinition::Of(property::<Description>("description")))),
    ];
    assert_eq!(plan_of(&store).moved, expected.map(|(name, to)| (of(&store, name), to)).into());
}

#[test]
fn five_components_bring_others_in_their_order() {
    let store = MadeStore::new();
    let commons = |ids: &[EntityId]| ids.iter().copied().map(NewDefinition::Of).collect::<Vec<_>>();
    let title = component::<Title>();
    let of_a_task = [
        title,
        component::<Description>(),
        component::<Reason>(),
        component::<AcceptanceCriteria>(),
        component::<Priority>(),
        component::<Labels>(),
    ];
    let mut of_a_message = vec![NewDefinition::InPlaceOf(component_of(&store, "placement"))];
    of_a_message.extend(commons(&[component::<Message>(), component::<Created>()]));
    let expected = [
        ("task", commons(&of_a_task)),
        ("scope", commons(&[title])),
        ("decision", commons(&[title])),
        ("cognition.intention", commons(&[title, component::<Description>()])),
        ("message", of_a_message),
    ];
    assert_eq!(plan_of(&store).brings, expected.map(|(label, brings)| (component_of(&store, label), brings)).into());
}

#[test]
fn a_message_comes_into_edited_and_closed_with_the_times_of_an_edit_and_of_a_resolving() {
    let store = MadeStore::new();
    let plan = plan_of(&store);
    let [edited, closed] = plan.comes_with.as_slice() else { panic!("{:?}", plan.comes_with) };
    assert_eq!(edited.component, NewDefinition::Of(component::<Edited>()));
    assert_eq!((edited.value, &edited.beside), (of(&store, "message.edited"), &vec![of(&store, "message.edited_by")]));
    assert!(edited.constant.is_none() && !edited.can_be_cleared && edited.only_where.is_none());

    assert_eq!(closed.component, NewDefinition::Of(component::<Closed>()));
    assert_eq!(
        (closed.value, &closed.beside),
        (of(&store, "message.resolved"), &vec![of(&store, "message.resolved_by")])
    );
    assert!(closed.can_be_cleared);
    let outcome = closed.constant.as_ref().unwrap();
    assert_eq!(outcome.property, NewDefinition::Of(property::<Closed>("outcome")));
    assert_eq!(outcome.value, New::String("resolved".into()));
    let status = (of(&store, "message.status"), Value::String("resolved".into()));
    assert_eq!(closed.only_where, Some(status));
}

#[test]
fn the_rest_of_the_plan_names_what_holds_ids_what_is_mapped_and_what_is_not_there() {
    let store = MadeStore::new();
    let plan = plan_of(&store);
    assert!(matches!(plan.holds_ids[&of(&store, "principal.serves")], HoldsIds::JsonAsText));
    assert!(matches!(plan.holds_ids[&of(&store, "codeanchor.anchor_key")], HoldsIds::WorkedOut(_)));
    assert_eq!(plan.holds_ids.len(), 2);

    let created = component_of(&store, "records.created");
    assert_eq!(plan.mapped[&created], component::<Created>());
    assert_eq!(plan.mapped[&of(&store, "records.created.by")], property::<Created>("by"));
    assert_eq!(plan.mapped[&component_of(&store, "cognition.intention")], component::<Intention>());
    assert!(plan.mapped.keys().all(|id| plan.not_carried.contains_key(id)));

    let [absent] = plan.absent.iter().collect::<Vec<_>>()[..] else { panic!("{:?}", plan.absent) };
    assert!(fixture::readme_of("migrated").contains(&format!("holds in `to_id` the id `{absent}`")));

    let mut reasons: BTreeMap<&str, usize> = BTreeMap::new();
    plan.not_carried.values().for_each(|reason| *reasons.entry(reason).or_default() += 1);
    assert_eq!(
        reasons.keys().copied().collect::<BTreeSet<_>>(),
        not_carried::WhyLeft::ALL.map(|reason| reason.words()).into()
    );
    assert_eq!(plan.not_carried.len(), 267);
}
