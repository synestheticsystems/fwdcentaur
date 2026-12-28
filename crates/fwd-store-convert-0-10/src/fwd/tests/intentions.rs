//! What fwd reads of an intention, whose title and description have moved to components of their own.

use ankurah::EntityId;
use fwd_core::intentions::IntentionParts;
use fwd_core::model::PlacementView;
use fwd_core::project_graph::{text, Followed};

use super::*;
use crate::testing::converted::{through_fwd, FIXTURE};

type Intention = (PlacementView, IntentionParts);

fn said((_, (_, title, description, _)): &Intention) -> (String, String) {
    (text(title.title()).unwrap(), text(description.description()).unwrap())
}

#[test]
fn fwd_reads_each_intention_whole_by_a_list_by_its_id_and_followed_from_an_id_it_had() {
    let names = MadeStore::new();
    let [title, description] =
        ["title", "description"].map(|name| names.property(&format!("cognition.intention.{name}")));
    let mut expected: BTreeMap<EntityId, (String, String)> = BTreeMap::new();
    let mut of_the_former_shape = 0;
    for old in &FIXTURE.old.records {
        if !old.memberships.contains(&names.component("cognition.intention")) {
            continue;
        }
        let string = |property| match old.value(property) {
            Some(OldValue::String(string)) => string.clone(),
            other => panic!("{}: {other:?}", old.id),
        };
        expected.insert(FIXTURE.new_id(&old.id), (string(&title), string(&description)));
        of_the_former_shape += usize::from(old.memberships.contains(&names.component("intention-graph.intention")));
    }
    assert_eq!((expected.len(), of_the_former_shape), (9, 3));

    through_fwd(&FIXTURE.store(), |projects| async move {
        let mut listed = BTreeMap::new();
        for project in &projects {
            for intention in project.all::<Intention>().await.unwrap() {
                let id = intention.0.id();
                assert_eq!(said(&project.get::<Intention>(id).await.unwrap()), said(&intention));
                let old = FIXTURE.conversion.translation.records.iter().find(|record| record.new == id).unwrap().old;
                let old = EntityId::from_base64(old.to_base64()).unwrap();
                for id in [id, old] {
                    let Followed::Held { found, .. } = project.follow::<Intention>(id).await.unwrap() else {
                        panic!("{id} leads nowhere")
                    };
                    assert_eq!((found.0.id(), said(&found)), (intention.0.id(), said(&intention)));
                }
                listed.insert(id, said(&intention));
            }
        }
        assert_eq!(listed, expected);
    });
}
