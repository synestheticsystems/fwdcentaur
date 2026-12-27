//! The records whose events parted and did not come together again, and the values that writes on two branches
//! left between them. A record's next event names all of its last ones, and its next write of a property
//! settles that one, so what stands here says where a store was left in between.

use std::collections::BTreeSet;
use std::fmt::{self, Write};

use crate::carry::c8df01cc::shapes::{Operation, PropertyId};
use crate::carry::c8df01cc::store::StoredEvent;
use crate::carry::c8df01cc::survey::{Record, Survey};
use crate::carry::change::text_keys;
use crate::carry::translation::Tie;
use crate::fwd::Conversion;

pub fn write(f: &mut String, survey: &Survey, conversion: &Conversion) -> fmt::Result {
    let several: Vec<&Record> = survey.records.iter().filter(|record| record.state.head.0.len() > 1).collect();
    writeln!(f, "{:>8}  records whose last events are several", several.len())?;
    for record in several {
        writeln!(f, "  record {}, {}:", record.id, kind(survey, conversion, record))?;
        for (generation, id) in &record.state.head.0 {
            let event = record.events.iter().find(|event| event.id == *id).expect("a head of the record's events");
            writeln!(f, "    event {id}, of generation {generation}, writes {}", written_by(survey, record, event))?;
        }
    }
    let ties = &conversion.translation.met.ties;
    writeln!(f, "{:>8}  ties between writes that nothing settled, each kept as the old store has it", ties.len())?;
    for Tie { record, property, between, stands } in ties {
        let kind = kind(survey, conversion, survey.record(record).expect("a record of the store"));
        writeln!(f, "  record {record}, {kind}, {}:", survey.catalog.property_label(property))?;
        for (generation, event) in between {
            let stands = if event == stands { ", whose value stands" } else { "" };
            writeln!(f, "    event {event}, of generation {generation}{stands}")?;
        }
    }
    Ok(())
}

/// What `record` is: the kind that fwd has it for, or for a project and a definition its components.
fn kind(survey: &Survey, conversion: &Conversion, record: &Record) -> String {
    let labels = || record.memberships.iter().map(|component| survey.catalog.model_label(component));
    let kind = conversion.kinds.kind(&record.id).map(|kind| kind.to_string());
    kind.unwrap_or_else(|| labels().collect::<Vec<_>>().join(", "))
}

/// The properties under which `event` writes, by component and name.
fn written_by(survey: &Survey, record: &Record, event: &StoredEvent) -> String {
    let values = record.writes.iter().filter(|write| write.event == event.id).map(|write| write.property);
    let mut properties: BTreeSet<PropertyId> = values.collect();
    let mut in_texts_that_it_does_not_name = false;
    for operation in event.body.operations() {
        let Operation::Backend { backend, operations } = operation else { continue };
        for change in operations.iter().filter(|_| backend == "yrs") {
            let keys = text_keys(&change.diff).expect("a change that was carried");
            in_texts_that_it_does_not_name |= keys.is_empty();
            properties.extend(keys.iter().map(|key| PropertyId::parse(key).expect("a key that was carried")));
        }
    }
    let mut written: Vec<String> = properties.iter().map(|property| survey.catalog.property_label(property)).collect();
    if in_texts_that_it_does_not_name {
        written.push("in a text that its change does not name".to_owned());
    }
    match written.is_empty() {
        true => "nothing".to_owned(),
        false => written.join(", "),
    }
}

#[cfg(test)]
mod tests {
    use ankurah::core::property::backend::{PropertyBackend, YrsBackend};

    use super::*;
    use crate::carry::c8df01cc::made::{add, batch, set, text};
    use crate::carry::c8df01cc::shapes::Id32;
    use crate::fwd::Refusal;
    use crate::testing::made_store::{string, MadeStore};

    fn told(store: &MadeStore) -> Option<String> {
        let survey = store.survey();
        let conversion = match Conversion::of(&survey, &store.minted) {
            Ok(conversion) => conversion,
            Err(refusals) => {
                let [Refusal::Carrying(_)] = refusals.0.as_slice() else { panic!("{refusals}") };
                return None;
            }
        };
        let mut told = String::new();
        write(&mut told, &survey, &conversion).unwrap();
        Some(told)
    }

    /// The lines on `record`, below the one that names it.
    fn of_record<'a>(told: &'a str, record: &Id32) -> Vec<&'a str> {
        let mut lines = told.lines().skip_while(|line| !line.starts_with(&format!("  record {record}, ")));
        let first = lines.next().unwrap_or_else(|| panic!("no {record} in {told}"));
        std::iter::once(first).chain(lines.take_while(|line| line.starts_with("    event "))).collect()
    }

    /// The label of `property` as the report has it.
    fn label(store: &MadeStore, property: &str) -> String {
        let label = store.fixture.catalog.property_label(&store.property(property));
        assert!(label.starts_with(&format!("{property} (")), "{label}");
        label
    }

    /// The lines of `events`, each at the second generation, in the order in which they are told.
    fn at_the_second<const N: usize>(mut events: [(Id32, String); N]) -> Vec<String> {
        events.sort();
        events.map(|(event, says)| format!("    event {event}, of generation 2{says}")).into()
    }

    #[test]
    fn a_record_whose_last_events_are_several_is_told_with_the_properties_that_each_writes() {
        let mut store = MadeStore::new();
        let task = store.task(&[]);
        let creation = store.made.head(&task);
        let values = [("task.title", string("Coil the ropes")), ("task.status", string("done"))];
        let of_two = store.update(task, &[], &values);
        let of_none = store.made.update_after(creation, task, &[store.component("migrated")], &[]);

        let told = told(&store).unwrap();
        assert!(told.starts_with("       2  records whose last events are several\n"), "{told}");
        assert!(told.contains("\n       0  ties between writes that nothing settled"), "{told}");
        let mut properties = ["task.status", "task.title"].map(|name| (store.property(name), label(&store, name)));
        properties.sort();
        let of_two = (of_two, format!(", writes {}, {}", properties[0].1, properties[1].1));
        let told = of_record(&told, &task);
        assert_eq!(told[0], format!("  record {task}, task:"));
        assert_eq!(told[1..], at_the_second([of_two, (of_none, ", writes nothing".to_owned())]));
    }

    /// A change that adds to what is there names what it stands beside, and not its text.
    #[test]
    fn a_text_that_a_last_event_writes_in_is_told_where_its_change_names_it_and_else_that_there_is_one() {
        let mut store = MadeStore::new();
        let content = store.property("message.content");
        let texts = YrsBackend::new();
        let typed = |at: u32, words: &str| {
            texts.insert(&content.to_string().parse().unwrap(), at, words).unwrap();
            texts.to_operations().unwrap().unwrap().remove(0).diff
        };
        let [first, second] = [typed(0, "The ropes"), typed(9, " are dry.")];
        let given = store.of_a_message(&[]);
        let values: Vec<_> = given.iter().map(|(name, value)| (store.property(name), value.clone())).collect();
        let message =
            store.made.record_of(vec![set(&values), batch("yrs", vec![first]), add(store.component("message"))]);
        let creation = store.made.head(&message);
        let in_it = store.made.update_of(message, vec![batch("yrs", vec![second])]);
        let anew = store.made.follow(creation, message, vec![batch("yrs", vec![text(content, "Dry them.")])]);

        let told = told(&store).unwrap();
        let named = format!(", writes {}", label(&store, "message.content"));
        let unnamed = ", writes in a text that its change does not name".to_owned();
        assert_eq!(of_record(&told, &message)[1..], at_the_second([(in_it, unnamed), (anew, named)]));
    }

    #[test]
    fn a_tie_that_nothing_settled_is_told_with_the_event_whose_value_stands_and_without_the_value() {
        // Of such stores some are refused, by how the new ids fall.
        let (store, task, events, told) = (0..32)
            .find_map(|nth| {
                let mut store = MadeStore::new();
                let task = store.task(&[]);
                let creation = store.made.head(&task);
                let title = store.property("task.title");
                let events = ["Coil", "Mend"].map(|verb| {
                    let words = string(&format!("{verb} {nth} ropes"));
                    store.made.update_after(creation.clone(), task, &[], &[(title, words)])
                });
                let told = told(&store)?;
                Some((store, task, events, told))
            })
            .expect("one of so many that is carried");
        assert!(!told.contains("ropes"), "{told}");
        let title = label(&store, "task.title");
        let (_, ties) = told.split_once("\n       1  ties between writes that nothing settled").unwrap();
        let ties = of_record(ties, &task);
        assert_eq!(ties[0], format!("  record {task}, task, {title}:"));
        let stands = *events.iter().max().unwrap();
        let says = |event| if event == stands { ", whose value stands" } else { "" };
        assert_eq!(ties[1..], at_the_second(events.map(|event| (event, says(event).to_owned()))));
    }
}
