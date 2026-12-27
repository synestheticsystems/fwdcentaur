//! What fwd reads of every record of a kind. It lists a kind by a read of several components, which finds
//! the records that are in every one of them and says nothing of the others: a record that lacks one is
//! missing from every list, and nobody is told.

use ankurah::{ComponentId, EntityId, PropertyId, Value};
use ankurah_commons::cognition::Intention;
use ankurah_commons::git::Repository;
use ankurah_commons::messaging::Message;
use ankurah_commons::records::{AcceptanceCriteria, Created, Description, Labels, Priority, Reason, Title};
use ankurah_commons::text::Quotation;

use crate::carry::c8df01cc::shapes::Id32;
use crate::carry::translation::{Present, Translation};
use crate::fwd::commons::{component, property};
use crate::fwd::former::kinds::{Kind, PLACEMENT, PROJECT_OF};
use crate::fwd::former::own::Own;
use crate::fwd::refusal::Refusal;

/// A component or a property of the new store, as a person names it. None where the store does not define
/// it, so that no record is in it.
type Named = (&'static str, Option<EntityId>);

/// What a record of each kind must have. Those of fwd's own component alone need no more than that, which
/// is what makes them of their kind.
pub struct WholeReads {
    task: Whole,
    scope: Whole,
    decision: Whole,
    message: Whole,
    intention: Whole,
    quotation: Whole,
    repository: Whole,
    labels: PropertyId,
}

struct Whole {
    components: Vec<Named>,
    values: Vec<Named>,
    texts: Vec<Named>,
}

impl WholeReads {
    pub fn of(own: &Own, translation: &Translation) -> Self {
        let new = |old: Option<Id32>| old.and_then(|old| translation.record_ids.get(&old).copied());
        let fwds = |kind: Kind| (kind.component(), new(own.component(kind.component())));
        let placement = (PLACEMENT, new(own.component(PLACEMENT)));
        // By this value alone fwd finds a message, an intention, a quotation and a repository in a project,
        // whatever another component of the record says.
        let placed_in = ("project", new(own.property(PLACEMENT, PROJECT_OF)));
        let title = ("Title", Some(component::<Title>()));
        let titled = ("title", Some(property::<Title>("title")));
        let created = ("Created", Some(component::<Created>()));
        let labels = property::<Labels>("labels");
        let whole = |components, values| Whole { components, values, texts: Vec::new() };
        Self {
            task: whole(
                vec![
                    fwds(Kind::Task),
                    title,
                    ("Description", Some(component::<Description>())),
                    ("Reason", Some(component::<Reason>())),
                    ("AcceptanceCriteria", Some(component::<AcceptanceCriteria>())),
                    ("Priority", Some(component::<Priority>())),
                    ("Labels", Some(component::<Labels>())),
                ],
                vec![titled, ("labels", Some(labels))],
            ),
            scope: whole(vec![fwds(Kind::Scope), title], vec![titled]),
            decision: whole(vec![fwds(Kind::Decision), title], vec![titled]),
            message: Whole {
                components: vec![placement, fwds(Kind::Message), ("Message", Some(component::<Message>())), created],
                values: vec![
                    placed_in,
                    ("time", Some(property::<Created>("created"))),
                    ("author", Some(property::<Created>("by"))),
                ],
                texts: vec![("text", Some(property::<Message>("content")))],
            },
            intention: whole(
                vec![
                    placement,
                    ("Intention", Some(component::<Intention>())),
                    title,
                    ("Description", Some(component::<Description>())),
                    created,
                ],
                vec![placed_in, titled],
            ),
            quotation: whole(vec![placement, ("Quotation", Some(component::<Quotation>())), created], vec![placed_in]),
            repository: whole(vec![placement, ("Repository", Some(component::<Repository>()))], vec![placed_in]),
            labels: PropertyId::EntityId(labels),
        }
    }

    /// What the record that was `record` lacks of what fwd reads of each of its kind.
    pub fn lacking(&self, kind: Kind, record: Id32, present: &Present) -> Vec<Refusal> {
        let whole = match kind {
            Kind::Task => &self.task,
            Kind::Scope => &self.scope,
            Kind::Decision => &self.decision,
            Kind::Message => &self.message,
            Kind::Intention => &self.intention,
            Kind::Quotation => &self.quotation,
            Kind::Repository => &self.repository,
            Kind::Relation
            | Kind::Notification
            | Kind::Principal
            | Kind::CodeAnchor
            | Kind::FormerId
            | Kind::SessionConversation => return Vec::new(),
        };
        let mut lacking = Vec::new();
        for (component, id) in &whole.components {
            if !id.is_some_and(|id| present.components.contains(&ComponentId::EntityId(id))) {
                lacking.push(Refusal::LacksComponent { kind, record, component });
            }
        }
        let has_value = |id: EntityId| present.value(&PropertyId::EntityId(id)).is_some();
        let has_text = |id: EntityId| present.text(&PropertyId::EntityId(id)).is_some();
        let values = whole.values.iter().filter(|(_, id)| !id.is_some_and(has_value));
        let texts = whole.texts.iter().filter(|(_, id)| !id.is_some_and(has_text));
        lacking.extend(values.chain(texts).map(|(property, _)| Refusal::LacksValue { kind, record, property }));
        if kind == Kind::Task && present.value(&self.labels).is_some_and(|labels| !is_array_of_strings(labels)) {
            lacking.push(Refusal::LabelsAreNoStrings { record });
        }
        lacking
    }
}

fn is_array_of_strings(value: &Value) -> bool {
    let Value::Json(serde_json::Value::Array(items)) = value else { return false };
    items.iter().all(serde_json::Value::is_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::converted::FIXTURE;

    /// The plan has each record brought into all of them. This is what would tell if it no longer did.
    #[test]
    fn a_record_is_told_of_for_each_component_that_a_read_of_its_kind_asks_for_and_it_lacks() {
        let own = Own::of(&FIXTURE.old.catalog).unwrap();
        let translation = &FIXTURE.conversion.translation;
        let reads = WholeReads::of(&own, translation);
        for (kind, asked_for) in [
            (Kind::Task, 7),
            (Kind::Scope, 2),
            (Kind::Decision, 2),
            (Kind::Message, 4),
            (Kind::Intention, 5),
            (Kind::Quotation, 3),
            (Kind::Repository, 2),
        ] {
            let of_the_kind = |old: &Id32| FIXTURE.conversion.kinds.kind(old) == Some(kind);
            let record = translation.records.iter().find(|record| of_the_kind(&record.old)).unwrap();
            assert!(reads.lacking(kind, record.old, &record.present()).is_empty(), "{kind}");
            let mut told = 0;
            for component in record.present().components {
                let mut without = record.present();
                without.components.remove(&component);
                let lacking = reads.lacking(kind, record.old, &without);
                assert!(matches!(lacking[..], [] | [Refusal::LacksComponent { .. }]), "{kind}: {lacking:?}");
                told += lacking.len();
            }
            assert_eq!(told, asked_for, "{kind}");
        }
    }
}
