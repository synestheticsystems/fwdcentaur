//! Which events of a record come before one of them.

use std::collections::{HashMap, HashSet};

use super::Record;
use crate::carry::c8df01cc::shapes::{Clock, Id32};

/// The events that one event of a record follows, whatever stands between them.
#[derive(Debug)]
pub enum Before<'a> {
    /// All those of a generation below that of the event.
    InLine {
        generations: &'a HashMap<Id32, u32>,
        generation: u32,
    },
    Among(HashSet<Id32>),
}

impl Before<'_> {
    pub fn contains(&self, event: &Id32) -> bool {
        match self {
            Self::InLine { generations, generation } => generations.get(event).is_some_and(|of| of < generation),
            Self::Among(events) => events.contains(event),
        }
    }
}

impl Record {
    /// The events of the record that `event` follows. Where the record has branches its generations do not tell:
    /// of two events on different ones one can have the lower generation and not come before. So the parents are
    /// walked there, and there alone, since a walk from each event of a long history costs the square of it.
    pub fn before(&self, event: &Id32) -> Before<'_> {
        if self.in_line {
            return Before::InLine { generations: &self.generations, generation: self.generations[event] };
        }
        let parents: HashMap<&Id32, &Clock> = self.events.iter().map(|event| (&event.id, &event.parent)).collect();
        let mut before = HashSet::new();
        let mut open = vec![event];
        while let Some(event) = open.pop() {
            open.extend(parents[event].0.iter().map(|(_, parent)| parent).filter(|parent| before.insert(**parent)));
        }
        Before::Among(before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::carry::c8df01cc::made::Made;

    /// The events of `record` that `event` is told to follow.
    fn before(record: &Record, event: Id32) -> Vec<Id32> {
        let before = record.before(&event);
        record.events.iter().map(|event| event.id).filter(|event| before.contains(event)).collect()
    }

    #[test]
    fn an_event_follows_all_that_its_parents_lead_to_and_nothing_that_is_beside_it() {
        let mut made = Made::with_a_root();
        let (kind, _) = made.component("kind", "word");
        let record = made.record(&[kind], &[]);
        let creation = Clock(vec![(1, record)]);
        let one = made.update_after(creation.clone(), record, &[], &[]);
        let after_one = made.update_after(Clock(vec![(2, one)]), record, &[], &[]);
        let beside = made.update_after(creation, record, &[], &[]);
        let joining = made.update(record, &[], &[]);

        let survey = made.survey().unwrap();
        let record = survey.record(&record).unwrap();
        assert!(!record.in_line);
        assert_eq!(before(record, record.id), []);
        assert_eq!(before(record, after_one), [record.id, one]);
        assert_eq!(before(record, beside), [record.id], "`one` is of its generation, and `after_one` of a later one");
        assert_eq!(before(record, joining), [record.id, one, beside, after_one]);
    }

    #[test]
    fn an_event_of_a_record_without_branches_follows_all_those_before_it_and_no_parents_are_walked_for_that() {
        let mut made = Made::with_a_root();
        let (kind, _) = made.component("kind", "word");
        let record = made.record(&[kind], &[]);
        let [second, third] = [0; 2].map(|_| made.update(record, &[], &[]));

        let survey = made.survey().unwrap();
        let record = survey.record(&record).unwrap();
        assert!(matches!(record.before(&third), Before::InLine { .. }));
        assert_eq!(before(record, record.id), []);
        assert_eq!(before(record, second), [record.id]);
        assert_eq!(before(record, third), [record.id, second]);
    }
}
