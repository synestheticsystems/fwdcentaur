//! The store of the fixture `migrated` with what a test adds to it: a store of fwd's that is converted, but
//! for what the test is about.

use std::collections::BTreeSet;

use crate::carry::c8df01cc::made::{add, batch, set, text, Made};
use crate::carry::c8df01cc::shapes::{Id32, ModelId, PropertyId, Value};
use crate::carry::c8df01cc::survey::{Record, Survey};
use crate::fwd::commons::table::Sort;
use crate::fwd::commons::Minted;
use crate::fwd::former::own::Own;
use crate::fwd::{Conversion, Refusal};
use crate::testing::fixture;

/// A value under a property, which is named by the old label of its component, a dot, and its own name. None
/// is a cleared one.
pub type Given<'a> = (&'a str, Option<Value>);

pub struct MadeStore {
    pub made: Made,
    /// What the fixture's store held, for the ids of its definitions.
    pub fixture: Survey,
    pub minted: Minted,
    /// A project of the store, and a principal in it.
    pub project: Id32,
    pub principal: Id32,
}

impl MadeStore {
    pub fn new() -> Self {
        let fixture = fixture::survey("migrated");
        let minted = Minted::of_the_table().unwrap_or_else(|error| panic!("{error}"));
        let mut store =
            Self { made: Made::of(&fixture), fixture, minted, project: Id32([0; 32]), principal: Id32([0; 32]) };
        store.project = store.first_in("project");
        store.principal = store.first_in("principal");
        store
    }

    /// The first record of the fixture that is in the component labelled `label`.
    pub fn first_in(&self, label: &str) -> Id32 {
        let component = self.component(label);
        self.fixture.records.iter().find(|record| record.memberships.contains(&component)).unwrap().id
    }

    /// The first record of the fixture that is in the component labelled `label` and is not `than`.
    pub fn another(&self, label: &str, than: Id32) -> Id32 {
        let component = self.component(label);
        let mut members = self.fixture.records.iter().filter(|record| record.memberships.contains(&component));
        members.find(|record| record.id != than).unwrap().id
    }

    /// The component of the old store labelled `label`: the minted one where there are two.
    pub fn component(&self, label: &str) -> ModelId {
        let minted = self.minted.lines.iter().find(|line| line.of == Sort::Component && line.label == label);
        let own = Own::of(&self.fixture.catalog).unwrap();
        ModelId::EntityId(
            minted.map(|line| line.old).or_else(|| own.component(label)).unwrap_or_else(|| panic!("{label}")),
        )
    }

    pub fn property(&self, property: &str) -> PropertyId {
        let (label, name) = property.rsplit_once('.').unwrap();
        let of_it = |line: &&_| -> bool {
            let line: &crate::fwd::commons::table::Line = line;
            line.of == Sort::Property && line.label == label && line.name == name
        };
        let own = Own::of(&self.fixture.catalog).unwrap();
        let minted = self.minted.lines.iter().find(of_it).map(|line| line.old);
        PropertyId::EntityId(minted.or_else(|| own.property(label, name)).unwrap_or_else(|| panic!("{property}")))
    }

    fn values(&self, given: &[Given]) -> Vec<(PropertyId, Option<Value>)> {
        given.iter().map(|(property, value)| (self.property(property), value.clone())).collect()
    }

    pub fn record(&mut self, components: &[&str], values: &[Given], texts: &[(&str, &str)]) -> Id32 {
        let mut operations = Vec::new();
        if !values.is_empty() {
            operations.push(set(&self.values(values)));
        }
        if !texts.is_empty() {
            let texts = texts.iter().map(|(property, string)| text(self.property(property), string));
            operations.push(batch("yrs", texts.collect()));
        }
        operations.extend(components.iter().map(|label| add(self.component(label))));
        self.made.record_of(operations)
    }

    pub fn update(&mut self, record: Id32, components: &[&str], values: &[Given]) -> Id32 {
        let components: Vec<ModelId> = components.iter().map(|label| self.component(label)).collect();
        self.made.update(record, &components, &self.values(values))
    }

    /// A task that is carried, but for what `given` says instead.
    pub fn task(&mut self, given: &[Given]) -> Id32 {
        let usual = [
            ("task.project", id(self.project)),
            ("task.title", string("Tar the ropes")),
            ("task.status", string("open")),
            ("task.labels", json("[]")),
            ("task.created_by", id(self.principal)),
            ("task.hold", None),
        ];
        self.record(&["task"], &instead(&usual, given), &[])
    }

    /// The values of a message that is carried, but for its text, and for what `given` says instead.
    pub fn of_a_message<'a>(&self, given: &[Given<'a>]) -> Vec<Given<'a>> {
        let usual = [
            ("message.project", id(self.project)),
            ("message.author", id(self.principal)),
            ("message.created", number(7)),
            ("message.priority", string("next")),
            ("message.status", string("active")),
            ("message.context", json("{}")),
            ("message.edited", None),
            ("message.edited_by", None),
            ("message.resolved", None),
            ("message.resolved_by", None),
        ];
        instead(&usual, given)
    }

    pub fn message(&mut self, given: &[Given]) -> Id32 {
        let values = self.of_a_message(given);
        self.record(&["message"], &values, &[("message.content", "The ropes are dry.")])
    }

    pub fn survey(&self) -> Survey {
        self.made.survey().unwrap_or_else(|error| panic!("{error}"))
    }

    pub fn converted(&self) -> Conversion {
        Conversion::of(&self.survey(), &self.minted).unwrap_or_else(|error| panic!("{error}"))
    }

    /// Takes out the component of fwd's own that is labelled `label`: its definitions, and every record that is
    /// in it.
    pub fn take_out_component(&mut self, label: &str) {
        let own = Own::of(&self.fixture.catalog).unwrap();
        let component = own.component(label).unwrap();
        let declarations = self.fixture.catalog.declarations.iter();
        let declarations = declarations.filter(|declaration| declaration.model == component);
        let definitions = declarations.flat_map(|declaration| [declaration.id, declaration.property]);
        let is_in_it = |record: &&Record| record.memberships.contains(&ModelId::EntityId(component));
        let members = self.fixture.records.iter().filter(is_in_it).map(|record| record.id);
        let out: BTreeSet<Id32> = definitions.chain([component]).chain(members).collect();
        self.made.take_out(|record| out.contains(record));
    }

    /// Takes out the messages of the fixture.
    pub fn take_out_messages(&mut self) {
        let message = self.component("message");
        let messages = self.fixture.records.iter().filter(|record| record.memberships.contains(&message));
        let messages: BTreeSet<Id32> = messages.map(|record| record.id).collect();
        self.made.take_out(|record| messages.contains(record));
    }

    /// Takes out the tasks on hold.
    pub fn take_out_holds(&mut self) {
        let hold = self.property("task.hold");
        let on_hold = self.fixture.records.iter().filter(|record| record.value(&hold).is_some());
        let on_hold: BTreeSet<Id32> = on_hold.map(|record| record.id).collect();
        self.made.take_out(|record| on_hold.contains(record));
    }

    /// Everything that refuses the store.
    pub fn refused(&self) -> Vec<Refusal> {
        match Conversion::of(&self.survey(), &self.minted) {
            Err(refusals) => refusals.0,
            Ok(_) => panic!("not refused"),
        }
    }

    /// What refuses the store, which is one thing.
    pub fn refusal(&self) -> Refusal {
        let mut refused = self.refused();
        assert_eq!(refused.len(), 1, "{refused:?}");
        refused.remove(0)
    }
}

fn instead<'a>(usual: &[Given<'a>], given: &[Given<'a>]) -> Vec<Given<'a>> {
    let is_given = |property: &str| given.iter().any(|(of, _)| *of == property);
    usual.iter().filter(|(property, _)| !is_given(property)).chain(given).cloned().collect()
}

pub fn string(string: &str) -> Option<Value> {
    Some(Value::String(string.into()))
}

pub fn number(number: i64) -> Option<Value> {
    Some(Value::I64(number))
}

pub fn id(id: Id32) -> Option<Value> {
    Some(Value::EntityId(id))
}

pub fn json(json: &str) -> Option<Value> {
    Some(Value::Json(json.into()))
}
