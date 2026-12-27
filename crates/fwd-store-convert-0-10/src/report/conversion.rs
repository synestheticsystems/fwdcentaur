//! What a store becomes, in words and numbers for a person.

use std::collections::BTreeMap;
use std::fmt::{self, Write};

use crate::carry::c8df01cc::shapes::{ModelId, PropertyId};
use crate::carry::c8df01cc::survey::Survey;
use crate::carry::new_store::row_order::{Contradicted, RowOrder};
use crate::carry::translation::{IdsInValues, Met};
use crate::fwd::expected::bound::{MOST, READ_OVER_ALL_PROJECTS};
use crate::fwd::expected::inventory::carried_by_kind;
use crate::fwd::former::holds::{Hold, Holds};
use crate::fwd::Conversion;
use crate::report::parted;

pub fn text(survey: &Survey, conversion: &Conversion) -> String {
    let mut text = String::new();
    write(&mut text, survey, conversion).expect("a string takes whatever is written to it");
    text
}

fn write(f: &mut String, survey: &Survey, conversion: &Conversion) -> fmt::Result {
    write_carried(f, survey, conversion)?;
    write_kinds(f, conversion)?;
    write_new_store(f, conversion)?;
    write_holds(f, &conversion.holds)?;
    write_messages(f, conversion)?;
    write_ids(f, survey, conversion)?;
    write_events(f, survey, &conversion.translation.met)?;
    parted::write(f, survey, conversion)?;
    write_row_order(f, survey, &conversion.row_order)
}

fn write_carried(f: &mut String, survey: &Survey, conversion: &Conversion) -> fmt::Result {
    let inventory = &conversion.expected.inventory;
    writeln!(f, "\nwhat is carried and what is not, in records and in events:")?;
    let mut rows = vec![("carried", (inventory.carried_records, inventory.carried_events))];
    rows.extend(conversion.not_carried.counts(survey).into_iter().map(|(reason, counts)| (reason.words(), counts)));
    let (records, events) = rows.iter().fold((0, 0), |(records, events), (_, of)| (records + of.0, events + of.1));
    rows.push(("together", (records, events)));
    rows.push(("the store", (survey.records.len(), survey.event_count())));
    for (what, (records, events)) in rows {
        writeln!(f, "{records:>8} {events:>8}  {what}")?;
    }
    Ok(())
}

fn write_kinds(f: &mut String, conversion: &Conversion) -> fmt::Result {
    let inventory = &conversion.expected.inventory;
    writeln!(f, "\nrecords of each kind in each project, old and new, where there are any:")?;
    let old = carried_by_kind(&conversion.kinds);
    for ((kind, project), new) in inventory.by_kind.iter().filter(|(_, new)| **new > 0) {
        writeln!(f, "{:>8} {new:>8}  {kind}, {project}", old[&(*kind, project.clone())])?;
    }
    writeln!(f, "\nrecords of each kind that fwd reads over all projects at once, new, of at most {MOST}:")?;
    for kind in READ_OVER_ALL_PROJECTS {
        writeln!(f, "{:>8}  {kind}", inventory.over_all_projects(kind))?;
    }
    Ok(())
}

fn write_new_store(f: &mut String, conversion: &Conversion) -> fmt::Result {
    let inventory = &conversion.expected.inventory;
    writeln!(f, "\nthe new store: {} records, {} events", inventory.records(), inventory.events())?;
    for (count, what) in [
        (inventory.carried_records, "records carried"),
        (inventory.commons_definitions, "definitions of the Commons"),
        (inventory.mark_definitions, "definitions of the mark of what the conversion makes"),
        (inventory.former_ids, "former ids, one for each old id that a person can have cited"),
        (inventory.comments_of_holds, "comments that say why a task is on hold"),
        (inventory.events_of_holds, "events that set the status on hold, on records carried"),
    ] {
        writeln!(f, "{count:>8}  {what}")?;
    }
    writeln!(
        f,
        "time of what is made, in milliseconds: {}, the greatest that an old event bears; of a comment, that of its hold",
        conversion.added_at
    )?;
    writeln!(f, "records carried that get no former id:")?;
    for (what, count) in &inventory.without_a_former_id {
        writeln!(f, "{count:>8}  {what}")?;
    }
    Ok(())
}

fn write_holds(f: &mut String, holds: &Holds) -> fmt::Result {
    let mut by_status: BTreeMap<&str, usize> = BTreeMap::new();
    for Hold { status, .. } in &holds.standing {
        *by_status.entry(status).or_default() += 1;
    }
    writeln!(f, "\ntasks on hold: {}, by the status they kept:", holds.standing.len())?;
    for (status, tasks) in by_status {
        writeln!(f, "{tasks:>8}  {status}")?;
    }
    writeln!(f, "entries under `hold`, each carried: {}", holds.entries)?;
    writeln!(
        f,
        "reasons that stand in such an entry alone: {} of holds that ended, {} that another replaced",
        holds.ended, holds.replaced
    )
}

fn write_messages(f: &mut String, conversion: &Conversion) -> fmt::Result {
    let messages = &conversion.expected.messages;
    writeln!(f, "\nmessages:")?;
    writeln!(f, "{:>8}  edited", messages.edited)?;
    writeln!(f, "{:>8}  resolved once, now or before", messages.closed)?;
    writeln!(f, "{:>8}  resolved and made active again since", conversion.made_active_again)?;
    writeln!(f, "messages that hold a value for each property by which fwd selects them:")?;
    for (property, count) in messages.selections.counts() {
        writeln!(f, "{count:>8}  {property}")?;
    }
    Ok(())
}

fn write_ids(f: &mut String, survey: &Survey, conversion: &Conversion) -> fmt::Result {
    let label = |property: &PropertyId| survey.catalog.property_label(property);
    let translation = &conversion.translation;
    let met = &translation.met;
    writeln!(
        f,
        "\nids inside values, in all events: of records, each written anew; of events; of nothing in the store:"
    )?;
    for (property, IdsInValues { of_records, of_events, of_nothing }) in &met.ids_in_values {
        writeln!(f, "{of_records:>8} {of_events:>8} {of_nothing:>8}  {}", label(property))?;
    }
    write_by_property(f, survey, "strings that are the id of a record, each carried as it is", &met.ids_as_strings)?;
    write_by_property(f, survey, "texts that should be JSON and are not, each carried as it is", &met.no_json)?;

    writeln!(
        f,
        "references to a record that is not there, each carried as it is: {}",
        conversion.expected.absent.len()
    )?;
    for absent in &conversion.expected.absent {
        let reference = &absent.reference;
        write!(
            f,
            "  record {}, event {}, {}: {}",
            reference.record,
            reference.event,
            label(&reference.property),
            reference.to
        )?;
        if absent.had_by.is_empty() {
            write!(f, ", which no former id has")?;
        }
        for new in &absent.had_by {
            let had = translation.records.iter().find(|record| record.new == *new);
            let old = had.map_or("a record that is not there either".to_owned(), |record| record.old.to_base64());
            write!(f, ", which a former id says {old} had, now {}", new.to_base64())?;
        }
        writeln!(f)?;
    }
    Ok(())
}

fn write_events(f: &mut String, survey: &Survey, met: &Met) -> fmt::Result {
    let label = |property: &PropertyId| survey.catalog.property_label(property);
    writeln!(f)?;
    let what = "entries that cleared what never was, each left out";
    write_by_property(f, survey, what, &met.cleared_before_a_value)?;
    writeln!(
        f,
        "records whose status says that a value is there which is not, each carried without: {}",
        met.missing_values.len()
    )?;
    for missing in &met.missing_values {
        writeln!(f, "  record {}, {}", missing.record, label(&missing.property))?;
    }
    for (count, what) in [
        (met.events_with_several_parents, "events with several parents"),
        (met.events_with_several_batches_of_a_backend, "events with several batches of one backend"),
        (met.batches_of_several_changes, "batches of several changes"),
        (met.settled_ties, "ties between writes that a later write settled"),
    ] {
        writeln!(f, "{count:>8}  {what}")?;
    }
    Ok(())
}

fn write_row_order(f: &mut String, survey: &Survey, row_order: &RowOrder) -> fmt::Result {
    let labels = |components: &[ModelId]| {
        let labels: Vec<String> = components.iter().map(|component| survey.catalog.model_label(component)).collect();
        labels.join(", ")
    };
    writeln!(
        f,
        "records placed by their last event, since the rows of two tables contradict each other: {}",
        row_order.contradicted.len()
    )?;
    for Contradicted { record, tables, left } in &row_order.contradicted {
        writeln!(f, "  record {record}, in the tables of {}; out of the order of {}", labels(tables), labels(left))?;
    }
    Ok(())
}

fn write_by_property(f: &mut String, survey: &Survey, what: &str, counts: &BTreeMap<PropertyId, usize>) -> fmt::Result {
    writeln!(f, "{what}: {}", counts.values().sum::<usize>())?;
    for (property, count) in counts {
        writeln!(f, "{count:>8}  {}", survey.catalog.property_label(property))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fwd::made_store::{json, number, string, MadeStore};

    /// In the fixture's own store each of these is as many as another beside it, or none.
    #[test]
    fn what_was_resolved_is_told_from_what_is_active_again_and_an_events_id_from_that_of_nothing() {
        let mut store = MadeStore::new();
        let resolved = [("message.status", string("resolved")), ("message.resolved", number(8))];
        let active = [("message.status", string("active")), ("message.resolved", None)];
        let messages = [0, 1, 2].map(|_| store.message(&resolved));
        let event = store.update(messages[0], &[], &active);
        store.update(messages[1], &[], &active);
        let nothing = ["A", "E"].map(|letter| letter.repeat(43));
        let context = format!(r#"{{"ids":["{event}","{}","{}"]}}"#, nothing[0], nothing[1]);
        store.message(&[("message.context", json(&context))]);

        let text = text(&store.survey(), &store.converted());
        // One message of the fixture's is resolved, and its messages name seven records.
        for line in [
            "       4  resolved once, now or before",
            "       2  resolved and made active again since",
            &format!(
                "       7        1        2  {}",
                store.fixture.catalog.property_label(&store.property("message.context"))
            ),
        ] {
            assert!(text.contains(&format!("\n{line}\n")), "{line:?} in {text}");
        }
    }
}
