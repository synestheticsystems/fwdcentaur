//! Writes of one property that do not know of each other.

use std::collections::BTreeSet;
use std::ops::ControlFlow;

use old::{Clock, ModelId, PropertyId as Old};

use super::*;

/// A record that two events of one generation each gave another word, in a store of its own.
struct Parted {
    made: Made,
    kind: ModelId,
    word: Old,
    record: Id32,
    /// The events, the first written first.
    events: [Id32; 2],
}

impl Parted {
    /// Each `nth` gives the events other ids.
    fn new(nth: u8) -> Self {
        let mut made = Made::with_a_root();
        let (kind, word) = made.component("kind", "word");
        let record = made.record(&[kind], &[(word, string("before"))]);
        let creation = made.head(&record);
        let words = [format!("one {nth}"), format!("other {nth}")];
        let events = words.map(|word_of_it| {
            let values = [(word, string(&word_of_it))];
            made.update_after(creation.clone(), record, &[], &values)
        });
        Self { made, kind, word, record, events }
    }

    /// The tie as it is told, with the event that has the greater id, which stands.
    fn tie(&self) -> Tie {
        let mut events = self.events;
        events.sort();
        Tie {
            record: self.record,
            property: self.word,
            between: events.map(|event| (2, event)).into(),
            stands: events[1],
        }
    }
}

fn present(translation: &Translation, record: Id32, property: Old) -> Option<Value> {
    let carried = translation.records.iter().find(|carried| carried.old == record).unwrap();
    carried.present().value(&translation.property(property)).cloned()
}

/// The new ids fall as they fall: of these stores some keep which of two is the greater, and some do not.
#[test]
fn a_value_that_stands_by_its_events_id_is_carried_where_it_stands_by_the_new_ids_too_and_refused_elsewhere() {
    let mut orders_carried = BTreeSet::new();
    let mut refused_for = BTreeSet::new();
    for nth in 0..16 {
        let parted = Parted::new(nth);
        let survey = parted.made.survey().unwrap();
        let tie = parted.tie();
        let [lower, stands] = [tie.between[0].1, tie.stands];
        match Translation::of(&survey, &root_aside(parted.made.root)) {
            Ok(translation) => {
                assert!(translation.event_ids[&lower] < translation.event_ids[&stands]);
                let word = survey.record(&parted.record).unwrap().value(&parted.word).unwrap();
                let old::Value::String(word) = word else { panic!("no string: {word:?}") };
                assert_eq!(present(&translation, parted.record, parted.word), new_string(word));
                assert_eq!(translation.met.ties, [tie]);
                orders_carried.insert(stands == parted.events[0]);
            }
            Err(TranslationError::Refused(AllRefused(refused))) => {
                let [Refused { record, event: None, refusal: CannotCarry::ValueTurns { property, stands: named, over } }] =
                    refused[..]
                else {
                    panic!("{refused:?}")
                };
                assert_eq!((record, property, named, over), (parted.record, parted.word, stands, lower));
                refused_for.insert(stands == parted.events[0]);
            }
            Err(error) => panic!("{error}"),
        }
    }
    // The one that stands was written first in some, and last in others.
    assert_eq!((orders_carried.len(), refused_for.len()), (2, 2));
}

/// The first of the stores that is carried, once `add` has added to it.
fn carried_with(add: impl Fn(&mut Parted)) -> (Parted, Translation) {
    let found = (0..64).try_for_each(|nth| {
        let mut parted = Parted::new(nth);
        add(&mut parted);
        match Translation::of(&parted.made.survey().unwrap(), &root_aside(parted.made.root)) {
            Ok(translation) => ControlFlow::Break((parted, translation)),
            Err(_) => ControlFlow::Continue(()),
        }
    });
    found.break_value().expect("one of so many that keeps the order")
}

#[test]
fn a_tie_is_told_though_an_event_followed_both_that_wrote_something_else() {
    let (parted, translation) = carried_with(|parted| {
        let other = parted.made.property(parted.kind, "other", "lww", "string");
        parted.made.update(parted.record, &[], &[(other, string("later"))]);
    });
    assert_eq!(translation.met.ties, [parted.tie()]);
}

#[test]
fn a_tie_between_two_generations_is_told_and_the_later_one_stands_whatever_the_ids_are() {
    for nth in 0..8 {
        let mut parted = Parted::new(nth);
        let [first, second] = parted.events;
        let third =
            parted.made.update_after(Clock(vec![(2, second)]), parted.record, &[], &[(parted.word, string("last"))]);
        let translation = carried(&parted.made, &root_aside(parted.made.root));
        let between = vec![(2, first), (3, third)];
        let tie = Tie { record: parted.record, property: parted.word, between, stands: third };
        assert_eq!(translation.met.ties, [tie]);
        assert_eq!(translation.met.settled_ties, 0);
        assert_eq!(present(&translation, parted.record, parted.word), new_string("last"));
    }
}

#[test]
fn two_events_that_did_not_know_of_each_other_and_write_properties_of_their_own_are_no_tie() {
    let mut made = Made::with_a_root();
    let (kind, word) = made.component("kind", "word");
    let other = made.property(kind, "other", "lww", "string");
    let record = made.record(&[kind], &[(word, string("a")), (other, string("a"))]);
    let creation = made.head(&record);
    made.update_after(creation.clone(), record, &[], &[(word, string("b"))]);
    made.update_after(creation, record, &[], &[(other, string("c"))]);
    let translation = carried(&made, &root_aside(made.root));
    assert_eq!((translation.met.settled_ties, &translation.met.ties), (0, &vec![]));
    let now = [word, other].map(|property| present(&translation, record, property));
    assert_eq!(now, ["b", "c"].map(new_string));
}
