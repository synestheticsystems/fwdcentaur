use super::*;
use crate::carry::c8df01cc::made::Made;
use crate::carry::c8df01cc::shapes::{Clock, LwwState};
use crate::carry::c8df01cc::survey::tests::{change_state, faults_after, with_events};
use crate::carry::c8df01cc::survey::Survey;
use crate::testing::fixture;

/// A record that writes one property in two events or more, with that property.
fn written_twice(survey: &Survey) -> (&Record, PropertyId) {
    let writes = |record: &Record, property| record.writes.iter().filter(|write| write.property == property).count();
    let twice = |record: &'_ Record| record.present.keys().copied().find(|property| writes(record, *property) > 1);
    let (record, property) = survey.records.iter().find_map(|record| Some((record, twice(record)?))).unwrap();
    (record, property)
}

fn entry(state: &mut LwwState, property: PropertyId) -> &mut CommittedEntry {
    &mut state.iter_mut().find(|(key, _)| *key == property).unwrap().1
}

#[test]
fn of_two_writes_at_one_generation_the_one_with_the_greater_event_id_gives_the_present_value() {
    let mut made = Made::with_a_root();
    let (kind, word) = made.component("kind", "word");
    let mut greater_first = 0;
    for _ in 0..8 {
        let record = made.record(&[kind], &[]);
        let creation = Clock(vec![(1, record)]);
        let mut write = |value: &str| {
            made.update_after(creation.clone(), record, &[], &[(word, Some(Value::String(value.into())))])
        };
        let (first, second) = (write("first"), write("second"));
        greater_first += usize::from(first > second);
        let survey = made.survey().unwrap();
        let given = if first > second { "first" } else { "second" };
        assert_eq!(survey.record(&record).unwrap().value(&word), Some(&Value::String(given.into())));
    }
    assert!((1..8).contains(&greater_first), "both orders are met");
}

#[test]
fn an_event_is_told_those_before_it_and_the_values_it_left_without_what_is_beside_it() {
    let mut made = Made::with_a_root();
    let (kind, word) = made.component("kind", "word");
    let (_, other) = made.component("other", "other");
    let value = |text: &str| Value::String(text.into());
    let record = made.record(&[kind], &[(word, Some(value("a"))), (other, Some(value("a")))]);
    let creation = Clock(vec![(1, record)]);
    let one = made.update_after(creation.clone(), record, &[], &[(word, Some(value("b")))]);
    let after_one = made.update_after(Clock(vec![(2, one)]), record, &[], &[(word, Some(value("c")))]);
    let beside = made.update_after(creation, record, &[], &[(other, None)]);
    let joining = made.update(record, &[], &[(word, Some(value("d")))]);

    let survey = made.survey().unwrap();
    let record = survey.record(&record).unwrap();
    assert_eq!(record.before(&record.id), [].into());
    assert_eq!(record.before(&after_one), [record.id, one].into());
    assert_eq!(record.before(&beside), [record.id].into());
    assert_eq!(record.before(&joining), [record.id, one, after_one, beside].into());
    assert_eq!(record.values_after(&after_one), [(word, &value("c")), (other, &value("a"))].into());
    assert_eq!(record.values_after(&beside), [(word, &value("a"))].into());
    assert_eq!(record.values_after(&joining), [(word, &value("d"))].into());
}

#[test]
fn a_present_value_that_the_last_write_does_not_give_is_a_fault() {
    let survey = fixture::survey("migrated");
    let (record, written) = written_twice(&survey);
    let faults = faults_after(|db| {
        change_state(db, record, |present| entry(present, written).value = Some(Value::String("another".into())));
    });
    assert!(
        matches!(faults.as_slice(), [Fault::PresentValueDiffers { record: id, property }] if (*id, *property) == (record.id, written)),
        "{faults:?}"
    );
}

#[test]
fn a_present_value_that_names_an_earlier_event_as_its_writer_is_a_fault() {
    let survey = fixture::survey("migrated");
    let (record, written) = written_twice(&survey);
    let earlier = record.writes.iter().find(|write| write.property == written).unwrap();
    let rank = WriteRank { generation: earlier.generation, event_id: earlier.event };
    let faults = faults_after(|db| change_state(db, record, |present| entry(present, written).rank = rank));
    let writer_now = record.present[&written].rank.event_id;
    assert!(
        matches!(faults.as_slice(), [Fault::PresentWriterDiffers { record: id, named, writer, .. }]
            if (*id, *named, *writer) == (record.id, earlier.event, writer_now)),
        "{faults:?}"
    );
}

#[test]
fn a_present_value_that_no_event_writes_is_a_fault() {
    let survey = fixture::survey("migrated");
    let record = with_events(&survey, 2);
    let unwritten = PropertyId::EntityId(Id32([255; 32]));
    let rank = WriteRank { generation: 1, event_id: record.id };
    let faults = faults_after(|db| {
        change_state(db, record, |present| present.push((unwritten, CommittedEntry { value: None, rank })));
    });
    assert!(
        matches!(faults.as_slice(), [Fault::PresentValueNeverWritten { property, .. }] if *property == unwritten),
        "{faults:?}"
    );
}

#[test]
fn a_written_value_that_the_state_does_not_have_is_a_fault() {
    let survey = fixture::survey("migrated");
    let (record, written) = written_twice(&survey);
    let faults = faults_after(|db| {
        change_state(db, record, |present| present.retain(|(property, _)| *property != written));
    });
    assert!(
        matches!(faults.as_slice(), [Fault::WrittenValueNotPresent { property, .. }] if *property == written),
        "{faults:?}"
    );
}
