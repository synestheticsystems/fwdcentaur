//! When a record comes into the components that come with a value. The old store wrote a cleared entry
//! for every field that was none, so nearly every record clears such a value before it has one; the new
//! one says the same by the component's absence.

use std::collections::HashSet;

use crate::carry::c8df01cc::shapes::{Id32, PropertyId, Value};
use crate::carry::c8df01cc::survey::{Record, Write};
use crate::carry::translation::findings::cannot_carry::{CannotCarry, Refused};
use crate::carry::translation::findings::met::{Met, MissingValue};
use crate::carry::translation::plan::{ComesWith, Constant, NewDefinition, Plan};

/// For one record, every component of the plan that comes with a value, in the plan's order.
#[derive(Debug)]
pub struct Arrivals<'a>(Vec<Arrival<'a>>);

#[derive(Debug)]
struct Arrival<'a> {
    of: &'a ComesWith,
    /// The event that first gives the value and so adds the component; none where no event does.
    event: Option<Id32>,
    /// The events that write of the value before it was there.
    too_early: HashSet<Id32>,
}

impl<'a> Arrivals<'a> {
    /// With everything that refuses `record` for the sake of such a component.
    pub fn of(plan: &'a Plan, record: &Record, met: &mut Met) -> (Self, Vec<Refused>) {
        let mut refused = Vec::new();
        let mut arrivals = Vec::new();
        for of in &plan.comes_with {
            let refusal = beside_its_condition(of, record, met);
            refused.extend(refusal.map(|refusal| Refused { record: record.id, event: None, refusal }));
            arrivals.push(Arrival::of(of, record, met, &mut refused));
        }
        (Self(arrivals), refused)
    }

    /// The components that `event` adds the record to with the value it gives.
    pub fn at<'b>(&'b self, event: &'b Id32) -> impl Iterator<Item = &'a NewDefinition> + 'b {
        self.0.iter().filter(move |arrival| arrival.event == Some(*event)).map(|arrival| &arrival.of.component)
    }

    /// Whether `event` writes `property` where there is no value that it could say something of.
    pub fn leave_out(&self, property: &PropertyId, event: &Id32) -> bool {
        self.0.iter().any(|arrival| is_of(arrival.of, property) && arrival.too_early.contains(event))
    }

    /// What is written wherever `property` is.
    pub fn constant_beside(&self, property: &PropertyId) -> Option<&'a Constant> {
        self.0.iter().find(|arrival| is(&arrival.of.value, property))?.of.constant.as_ref()
    }
}

/// Where a write stands to the event that first gives the value.
enum Place {
    /// Before it, or in a record that never has the value.
    Before,
    /// In that event or after it.
    FromThenOn,
    /// On another branch than that event, whose id this is. Even a cleared value cannot be left out there: of
    /// a later generation it stood over the first one.
    Beside(Id32),
}

impl<'a> Arrival<'a> {
    fn of(of: &'a ComesWith, record: &Record, met: &mut Met, refused: &mut Vec<Refused>) -> Self {
        let writes = || record.writes.iter().filter(|write| is_of(of, &write.property));
        // An event has a greater generation than those before it, so the first of the writes is before no
        // other that gives the value.
        let first = writes().find(|write| is(&of.value, &write.property) && write.value.is_some());
        let event = first.map(|write| write.event);
        let before_first = event.map(|event| record.before(&event)).unwrap_or_default();
        let place = |of_write: &Id32| match &event {
            None => Place::Before,
            Some(first) if of_write == first || record.before(of_write).contains(first) => Place::FromThenOn,
            Some(_) if before_first.contains(of_write) => Place::Before,
            Some(first) => Place::Beside(*first),
        };
        let mut too_early = HashSet::new();
        for Write { property, value, event: of_write, .. } in writes() {
            let property = *property;
            let refusal = match (place(of_write), value) {
                (Place::Before, None) => {
                    *met.cleared_before_a_value.entry(property).or_default() += 1;
                    too_early.insert(*of_write);
                    continue;
                }
                (Place::Before, Some(_)) => {
                    CannotCarry::NoValueToSayMoreOf { property, value: PropertyId::EntityId(of.value) }
                }
                (Place::FromThenOn, None) if is(&of.value, &property) && !of.can_be_cleared => {
                    CannotCarry::ValueCleared { property }
                }
                (Place::FromThenOn, _) => continue,
                (Place::Beside(first), _) => CannotCarry::BesideTheFirstValue { property, first },
            };
            refused.push(Refused { record: record.id, event: Some(*of_write), refusal });
        }
        Self { of, event, too_early }
    }
}

/// A present value is refused where the other property is not what it must be beside one. The other way
/// round nothing is wrong: the record is carried without the component, and is listed.
fn beside_its_condition(of: &ComesWith, record: &Record, met: &mut Met) -> Option<CannotCarry> {
    let (other, must_be): &(Id32, Value) = of.only_where.as_ref()?;
    let [value, other] = [of.value, *other].map(PropertyId::EntityId);
    match (record.value(&value).is_some(), record.value(&other) == Some(must_be)) {
        (true, false) => Some(CannotCarry::ValueWithoutItsCondition { property: value, other }),
        (false, true) => {
            met.missing_values.push(MissingValue { record: record.id, property: value });
            None
        }
        (true, true) | (false, false) => None,
    }
}

fn is(id: &Id32, property: &PropertyId) -> bool {
    PropertyId::EntityId(*id) == *property
}

/// Whether `property` is the value that `of` comes with, or one that says more of it.
fn is_of(of: &ComesWith, property: &PropertyId) -> bool {
    std::iter::once(&of.value).chain(&of.beside).any(|id| is(id, property))
}
