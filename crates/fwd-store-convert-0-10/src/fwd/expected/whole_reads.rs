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
                    ("project", new(own.property(PLACEMENT, PROJECT_OF))),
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
                vec![titled],
            ),
            quotation: whole(vec![placement, ("Quotation", Some(component::<Quotation>())), created], vec![]),
            repository: whole(vec![placement, ("Repository", Some(component::<Repository>()))], vec![]),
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
