//! The tables of a conversion, in the form in which a judgment of it makes the same ones from the two stores
//! alone, so that they can be held against each other: a header, tabs between the columns, a line feed after
//! each line, and the lines in the order of their bytes.

use crate::carry::c8df01cc::shapes::Id32;
use crate::carry::c8df01cc::survey::Survey;
use crate::carry::translation::{CarriedEvent, CarriedRecord};
use crate::fwd::commons::Minted;
use crate::fwd::expected::bound::READ_OVER_ALL_PROJECTS;
use crate::fwd::Conversion;

const RECORD_MAP: &str = "record-map.tsv";
const EVENT_MAP: &str = "event-map.tsv";
const NOT_CARRIED: &str = "not-carried.tsv";
const COUNTS: &str = "counts.tsv";

/// Those that say of every old record and event what became of it.
pub const ACCOUNTS_OF_THE_RECORDS: [&str; 3] = [RECORD_MAP, EVENT_MAP, NOT_CARRIED];

pub fn of(survey: &Survey, minted: &Minted, conversion: &Conversion) -> [(&'static str, String); 4] {
    [
        (RECORD_MAP, record_map(conversion)),
        (EVENT_MAP, event_map(conversion)),
        (NOT_CARRIED, not_carried(minted, conversion)),
        (COUNTS, counts(survey, conversion)),
    ]
}

fn table(header: &str, lines: impl Iterator<Item = String>) -> String {
    let mut lines: Vec<String> = lines.collect();
    lines.sort();
    std::iter::once(header.to_owned()).chain(lines).map(|line| line + "\n").collect()
}

fn record_map(conversion: &Conversion) -> String {
    let line = |record: &CarriedRecord| format!("{}\t{}", record.old, record.new.to_base64());
    table("old record\tnew record", conversion.translation.records.iter().map(line))
}

fn event_map(conversion: &Conversion) -> String {
    let of_record = |record: &'_ CarriedRecord| {
        let ids = format!("{}\t{}", record.old, record.new.to_base64());
        let line = |event: &CarriedEvent| {
            format!("{}\t{}\t{}\t{ids}", event.old, event.new.id().to_base64(), event.new.generation())
        };
        record.events.iter().map(line).collect::<Vec<_>>()
    };
    let lines = conversion.translation.records.iter().flat_map(of_record);
    table("old event\tnew event\tgeneration\told record\tnew record", lines)
}

/// With the id that the table of the Commons' definitions gives for the old one, where it gives one.
fn not_carried(minted: &Minted, conversion: &Conversion) -> String {
    let given = |id: &Id32| minted.lines.iter().find(|line| line.old == *id).and_then(|line| line.new);
    let lines = conversion
        .not_carried
        .records()
        .map(|(id, reason)| format!("{id}\t{reason}\t{}", given(id).map_or(String::new(), |new| new.to_base64())));
    table("old record\treason\tnew id", lines)
}

fn counts(survey: &Survey, conversion: &Conversion) -> String {
    let inventory = &conversion.expected.inventory;
    let line = |count: &str, kind: &str, project: &str, number: usize| format!("{count}\t{kind}\t{project}\t{number}");
    let mut lines = Vec::new();
    for ((kind, project), number) in &inventory.by_kind {
        lines.push(line("new records", &kind.to_string(), project, *number));
    }
    for kind in READ_OVER_ALL_PROJECTS {
        let number = inventory.over_all_projects(kind);
        lines.push(line("new records over the node", &kind.to_string(), "", number));
    }
    lines.push(line("old records", "carried", "", inventory.carried_records));
    lines.push(line("old events", "carried", "", inventory.carried_events));
    for (reason, (records, events)) in conversion.not_carried.counts(survey) {
        lines.push(line("old records", reason.words(), "", records));
        lines.push(line("old events", reason.words(), "", events));
    }
    table("count\tkind\tproject\tnumber", lines.into_iter())
}
