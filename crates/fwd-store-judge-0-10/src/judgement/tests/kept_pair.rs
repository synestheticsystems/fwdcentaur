//! The judgement on the fixture's folder and the one that was made of it: that it passes, and which checks do not
//! hold once one thing in its store is wrong.

use std::collections::BTreeMap;

use crate::findings::Check;
use crate::store::{Component, Id, Operation, Property, Value};
use crate::test_stores::carried::{component_name, entries, general, own_property, record, OLD};
use crate::test_stores::pair_of_folders::{became, faults_after, run_sql, PairOfFolders, NEW};

mod added;
mod events;
mod kinds;
mod messages;
mod not_carried;
mod rows;

/// What fwd's own component with this label has become.
fn new_component(label: &str) -> Component {
    Component::Defined(became(OLD.catalog.labelled(label).next().unwrap()))
}

/// What one of fwd's own properties that did not move has become.
fn new_property(label: &str, name: &str) -> Property {
    Property::Defined(became(own_property(&OLD, label, name)))
}

/// A message of the fixture that was never edited and never resolved.
const PLAIN: &str = "Does anyone have the old log?";

/// The fixture's message that begins with these words.
fn message(words: &str) -> Id {
    let content = own_property(&OLD, "message", "content");
    let says = |id: &&Id| {
        let state = OLD.records[id].state.as_ref().unwrap();
        state.texts.get(&content).is_some_and(|text| text.starts_with(words))
    };
    *OLD.records.keys().find(says).unwrap()
}

fn counts_of_the_fixture() -> BTreeMap<String, u64> {
    let mut counts = BTreeMap::new();
    let mut count = |what: &str, number: u64| assert!(counts.insert(what.to_owned(), number).is_none(), "{what}");
    for (what, number) in [
        ("old records", 729),
        ("old events", 928),
        ("new records", 709),
        ("new events", 915),
        ("pairs of records", 462),
        ("pairs of events", 659),
        ("new records without a partner: definitions of the Commons' mint", 62),
        ("former ids: carried", 8),
        ("former ids: added", 171),
        ("new records without a partner: comments of holds", 14),
        ("new events without a partner in carried records: a task put on hold", 9),
        ("entries of last-writer-wins changes compared", 3388),
        ("entries under a task's hold", 41),
        ("edits of texts compared", 58),
        ("descriptions compared after the event that set them", 12),
        ("present last-writer-wins values compared", 3095),
        ("present texts compared", 59),
        ("logs of edits compared", 45),
        ("references to records that the old store does not hold", 1),
        ("strings of an id's shape that name no old record: notification.originator", 1),
        ("messages of the old store that were edited", 2),
        ("messages of the new store in org.ankurah.commons.records.edited", 2),
        ("messages of the old store that were resolved", 1),
        ("messages of the new store in org.ankurah.commons.records.closed", 1),
        ("records of the new store that are placed in a project", 64),
        ("old files of anchors, which are not carried", 1),
    ] {
        count(what, number);
    }
    for property in ["edited", "edited_by", "resolved", "resolved_by"] {
        count(&format!("cleared entries that said a message had none, left out: message.{property}"), 27);
    }
    for (kind, number) in [
        ("task", 22),
        ("scope", 3),
        ("decision", 4),
        ("message", 41),
        ("relation", 47),
        ("notification", 26),
        ("principal", 12),
        ("codeanchor", 5),
        ("formerid", 179),
        ("sessionconversation", 2),
        ("intention", 9),
        ("quotation", 12),
        ("repository", 2),
    ] {
        count(&format!("records of the new store by their mark: {kind}"), number);
        count(&format!("records of the new store by a whole read: {kind}"), number);
    }
    for (property, number) in [
        ("placement.project", 41),
        ("org.ankurah.commons.records.created.by", 41),
        ("message.status", 41),
        ("message.context", 41),
        ("message.task", 26),
        ("message.anchor", 3),
        ("message.scope", 0),
        ("message.decision", 4),
        ("org.ankurah.commons.messaging.message.reply_to", 3),
        ("org.ankurah.commons.messaging.message.thread", 3),
    ] {
        count(&format!("messages of the new store with a value: {property}"), number);
    }
    counts
}

#[test]
fn the_kept_pair_passes_with_the_counts_of_the_fixture() {
    let judgement = PairOfFolders::copied().judged();
    let report = judgement.to_string();
    assert!(judgement.passes(), "{report}");
    assert_eq!(judgement.counts, counts_of_the_fixture());
    let became_of_them = [
        "462\t659\tcarried",
        "1\t1\tsystem root",
        "209\t209\tminted definition",
        "20\t20\tminted kind of edge",
        "36\t36\tmoved definition",
        "1\t3\tundone session record",
    ];
    for line in became_of_them {
        assert!(report.contains(&format!("  {line}\n")), "{line}: {report}");
    }
    let comparison = judgement.comparison.unwrap();
    assert!(comparison.carried_as_it_is.absent_references[0].known_by_a_former_id);
    assert_eq!(comparison.row_order.len(), 29);
    for order in &comparison.row_order {
        assert_eq!((&order.out_of_place, order.added_before.as_ref().map_or(0, Vec::len)), (&vec![], 0), "{report}");
    }
}

#[test]
fn memberships_that_stand_in_another_order_among_themselves_are_no_fault() {
    let found = faults_after(|new| {
        let operations = &mut new.event(became(record("Sweep the pier"))).operations;
        let first = operations.iter().position(|does| matches!(does, Operation::Membership(_))).unwrap();
        operations[first..].reverse();
    });
    assert_eq!(found, [].into());
}

#[test]
fn two_rows_exchanged_are_listed_under_their_table_and_fail_nothing() {
    let pair = PairOfFolders::copied();
    // The first two of the table's rows.
    run_sql(
        &pair.new_store(),
        r#"UPDATE "notification" SET "rowid" = -1 WHERE "rowid" = 27;
           UPDATE "notification" SET "rowid" = 27 WHERE "rowid" = 28;
           UPDATE "notification" SET "rowid" = 28 WHERE "rowid" = -1"#,
    );
    let judgement = pair.judged();
    assert!(judgement.passes(), "{judgement}");
    let order = judgement.comparison.unwrap().row_order;
    let moved = order.iter().filter(|order| !order.out_of_place.is_empty());
    let moved: BTreeMap<&String, usize> = moved.map(|order| (&order.component, order.out_of_place.len())).collect();
    assert_eq!(moved, [(&component_name("notification"), 1)].into());
}

#[test]
fn a_comment_of_a_hold_put_before_every_message_is_listed_and_fails_nothing() {
    let pair = PairOfFolders::copied();
    let messages = &NEW.tables[&new_component("message")];
    let comment = messages.ids.last().unwrap();
    run_sql(&pair.new_store(), &format!(r#"UPDATE "{}" SET "rowid" = 1 WHERE "id" = '{comment}'"#, messages.name));
    let judgement = pair.judged();
    assert!(judgement.passes(), "{judgement}");
    let order = judgement.comparison.unwrap().row_order;
    let before = order.iter().filter_map(|order| Some((&order.component, order.added_before.as_ref()?)));
    let before: BTreeMap<&String, &Vec<Id>> = before.collect();
    assert_eq!(before, [(&component_name("formerid"), &vec![]), (&component_name("message"), &vec![*comment])].into());
}

#[test]
fn two_faults_are_both_named_and_no_value_is_said() {
    let pair = PairOfFolders::copied();
    let title = Property::Defined(general("title").1);
    let task = became(record("Sweep the pier"));
    pair.change_new(|new| {
        entries(new.event(task)).insert(title, Some(Value::Text("Sweep the other pier".to_owned()))).unwrap();
    });
    run_sql(&pair.new_store(), r#"CREATE TABLE "stray" ("id" TEXT)"#);
    let judgement = pair.judged();
    let report = judgement.to_string();
    let failed = judgement.failed_checks();
    assert_eq!(failed, [(Check::TableOfNoComponent, 1), (Check::ValueDiffers, 1)].into(), "{report}");
    assert!(!report.contains("Sweep the other pier"), "{report}");
    let mut said = 0;
    for state in OLD.records.values().filter_map(|record| record.state.as_ref()) {
        let values = state.values.values().filter_map(|written| written.value.as_ref()?.as_text());
        for text in values.chain(state.texts.values().map(String::as_str)).filter(|text| text.contains(' ')) {
            said += 1;
            assert!(!report.contains(text), "the report says {text:?}");
        }
    }
    assert!(said > 100, "{said}");
    assert_eq!(pair.judged().to_string(), report, "two runs on one pair write two reports");
}
