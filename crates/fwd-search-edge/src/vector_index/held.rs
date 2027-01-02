//! What the module knows of its own of the records it holds, in memory and nowhere else.
//!
//! The database answers by numbers of its own, says of most sets only by an estimate how many vectors they hold, and
//! does not say at all how many wait to be built in. So the module keeps a list: for each record its facts and the number
//! of its vector, and beside it the counts that decide whether and how a search may be answered. The numbers never leave
//! the crate.
//!
//! The database holds vectors alone. A record whose text gives none stands in the list and nowhere else.
//!
//! The list changes in the same step as the database's points, from the same change, and only after the database's
//! call held (`vector_index.rs`), so that a count of the list is a count of what the database holds.

use crate::database::store::{Building, Point};
use fwd_core::search_contract::bounds::{CandidateBounds, SearchedKind};
use fwd_core::search_contract::modules::vector_index::{
    RecordVector, VectorFacts, COMPARED_WHOLE_BELOW, MOST_BEFORE_PREPARING,
};
use std::collections::HashMap;

/// How many vectors may wait while the index is asked. A building takes in all that wait and leaves none, and the
/// database builds as soon as [`COMPARED_WHOLE_BELOW`] do, so after each [`Held::built`] fewer wait. Then comes one
/// round before the index is prepared again.
const MOST_WAITING: usize = COMPARED_WHOLE_BELOW - 1 + MOST_BEFORE_PREPARING;

/// A record that is held.
#[derive(Debug, Clone)]
pub(crate) struct HeldRecord {
    pub facts: VectorFacts,
    /// The database's number for its vector, and none where its text gives no vector.
    pub number: Option<u64>,
}

#[derive(Debug, Default)]
pub(crate) struct Held {
    records: HashMap<String, HeldRecord>,
    /// Whose vector has which number, for what the database finds.
    ids: HashMap<u64, String>,
    /// One more than the highest number that was ever given.
    next_number: u64,
    with_a_vector: WithAVector,
    /// The most vectors that can wait to be built into the graph: those put, and those whose facts were changed,
    /// which the database takes out of its graph. It is never too low. It may be too high, since a record that is
    /// changed twice counts twice, and one that is taken out still counts.
    may_wait: usize,
    a_graph_stands: bool,
}

/// How many records with a vector are held.
#[derive(Debug, Default)]
struct WithAVector {
    in_all: usize,
    by_project: HashMap<String, ByKind>,
}

/// A count for each kind, in the order of [`SearchedKind::ALL`].
type ByKind = [usize; SearchedKind::ALL.len()];

impl WithAVector {
    fn of(&mut self, facts: &VectorFacts) -> [&mut usize; 2] {
        let by_kind = self.by_project.entry(facts.project.clone()).or_default();
        [&mut self.in_all, &mut by_kind[facts.kind as usize]]
    }

    fn count(&mut self, record: &HeldRecord) {
        if record.number.is_some() {
            self.of(&record.facts).into_iter().for_each(|count| *count += 1);
        }
    }

    fn uncount(&mut self, record: &HeldRecord) {
        if record.number.is_some() {
            self.of(&record.facts).into_iter().for_each(|count| *count -= 1);
        }
    }

    fn within(&self, bounds: &CandidateBounds<'_>) -> usize {
        let of_the_kinds = |by_kind: &ByKind| -> usize {
            let named = SearchedKind::ALL.into_iter().zip(by_kind).filter(|(kind, _)| bounds.kinds.contains(kind));
            named.map(|(_, count)| count).sum()
        };
        match bounds.reach.only_project() {
            Some(project) => self.by_project.get(project).map_or(0, of_the_kinds),
            None => self.by_project.values().map(of_the_kinds).sum(),
        }
    }
}

impl Held {
    pub fn all(&self) -> impl Iterator<Item = &VectorFacts> {
        self.records.values().map(|record| &record.facts)
    }

    pub fn get(&self, record: &str) -> Option<&HeldRecord> {
        self.records.get(record)
    }

    /// The database's number for the vector of a record, and none where no such vector is held.
    pub fn number_of(&self, record: &str) -> Option<u64> {
        self.get(record)?.number
    }

    /// The record whose vector the database holds by `number`.
    pub fn of_number(&self, number: u64) -> Option<&str> {
        self.ids.get(&number).map(String::as_str)
    }

    /// How many records with a vector are within the bounds.
    pub fn with_a_vector_within(&self, bounds: &CandidateBounds<'_>) -> usize {
        self.with_a_vector.within(bounds)
    }

    /// The vectors of `made` as points, each by the number that its record's vector has already, or by a new one. No
    /// record may stand in `made` twice.
    pub fn as_points<'a>(&self, made: &[&'a RecordVector]) -> Vec<Point<'a>> {
        let mut next_number = self.next_number;
        let as_a_point = |made: &&'a RecordVector| {
            let vector = made.vector.as_ref()?;
            let number = self.number_of(&made.facts.record).unwrap_or(next_number);
            next_number = next_number.max(number + 1);
            Some(Point { number, facts: &made.facts, vector })
        };
        made.iter().filter_map(as_a_point).collect()
    }

    /// The database holds `points`.
    pub fn put(&mut self, points: &[Point<'_>]) {
        for Point { number, facts, .. } in points {
            self.may_wait += 1;
            self.hold(HeldRecord { facts: (*facts).clone(), number: Some(*number) });
        }
    }

    /// A record without a vector is held. One that it had is no longer in the database.
    pub fn put_without_a_vector(&mut self, facts: &VectorFacts) {
        self.hold(HeldRecord { facts: facts.clone(), number: None });
    }

    /// A record is held with another project or another kind, by the database too where it has a vector.
    pub fn change_facts(&mut self, record: &str, project: &str, kind: SearchedKind) {
        let Some(mut changed) = self.records.get(record).cloned() else { return };
        self.may_wait += usize::from(changed.number.is_some());
        (changed.facts.project, changed.facts.kind) = (project.to_owned(), kind);
        self.hold(changed);
    }

    /// The database holds `records` no more.
    pub fn take_out(&mut self, records: &[&str]) {
        for record in records {
            if let Some(gone) = self.records.remove(*record) {
                self.forget_the_vector_of(&gone);
            }
        }
    }

    fn hold(&mut self, record: HeldRecord) {
        if let Some(before) = self.records.remove(&record.facts.record) {
            self.forget_the_vector_of(&before);
        }
        if let Some(number) = record.number {
            self.next_number = self.next_number.max(number + 1);
            self.ids.insert(number, record.facts.record.clone());
        }
        self.with_a_vector.count(&record);
        self.records.insert(record.facts.record.clone(), record);
    }

    fn forget_the_vector_of(&mut self, record: &HeldRecord) {
        self.with_a_vector.uncount(record);
        if let Some(number) = record.number {
            self.ids.remove(&number);
        }
    }

    /// Whether the database is to be asked to build: where too many are held to compare them all, and either none is
    /// in a graph yet or enough wait that it builds.
    ///
    /// Fewer need no graph, since they may all be compared, though more may seem to wait: a record that is written
    /// again counts again, and the database itself goes by a size that takes in vectors which are gone.
    pub fn is_due_to_be_built(&self) -> bool {
        self.are_too_many_to_compare() && (!self.a_graph_stands || self.may_wait >= COMPARED_WHOLE_BELOW)
    }

    /// The database was asked to build.
    pub fn built(&mut self, building: Building) {
        let Building { built, in_a_graph } = building;
        self.a_graph_stands = in_a_graph > 0;
        self.may_wait = if built && in_a_graph == self.with_a_vector.in_all {
            0
        } else {
            // It builds as long as as many wait as are too many to be compared, so fewer are left. It can say that it
            // built and have left them: a graph that has lost many of its vectors is made anew by itself.
            self.may_wait.min(COMPARED_WHOLE_BELOW - 1)
        };
    }

    /// Why the index may not be asked, as words that follow "the vector index", and none when it may.
    pub fn not_ready(&self) -> Option<String> {
        if !self.are_too_many_to_compare() {
            return None;
        }
        // The database has its graph though every vector that it was made of may be gone or have left it since.
        if !self.a_graph_stands || self.may_wait >= self.with_a_vector.in_all {
            return Some("is being made".to_owned());
        }
        (self.may_wait > MOST_WAITING).then(|| "is taking in many vectors that were just written".to_owned())
    }

    /// Whether a search may no longer be compared with every vector that is held.
    fn are_too_many_to_compare(&self) -> bool {
        self.with_a_vector.in_all >= COMPARED_WHOLE_BELOW
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fwd_core::search_contract::bounds::SearchReach;
    use fwd_core::search_contract::modules::embedded_text::TextHash;
    use fwd_core::search_contract::modules::vector::Vector;

    fn a_record(record: &str, project: &str, kind: SearchedKind, has_vector: bool) -> RecordVector {
        let (record, project) = (record.to_owned(), project.to_owned());
        let vector = has_vector.then(|| Vector::of(vec![1.0, 0.0]).ok().flatten()).flatten();
        RecordVector { facts: VectorFacts { record, text_hash: TextHash([7; 32]), project, kind }, vector }
    }

    fn put(held: &mut Held, made: &[RecordVector]) {
        let points = held.as_points(&made.iter().collect::<Vec<_>>());
        held.put(&points);
        made.iter().filter(|made| made.vector.is_none()).for_each(|made| held.put_without_a_vector(&made.facts));
    }

    /// `count` tasks with a vector, by the numbers from `first` on.
    fn put_tasks(held: &mut Held, first: usize, count: usize) {
        let made: Vec<_> = (first..first + count)
            .map(|number| a_record(&format!("task-{number}"), "project-a", SearchedKind::Task, true))
            .collect();
        put(held, &made);
    }

    fn with_a_vector(held: &Held, project: &str, kind: SearchedKind) -> usize {
        held.with_a_vector_within(&CandidateBounds { kinds: &[kind], ..CandidateBounds::of(SearchReach::of(project)) })
    }

    #[test]
    fn the_counts_follow_every_change_and_leave_out_what_has_no_vector() {
        let (task, decision) = (SearchedKind::Task, SearchedKind::Decision);
        let mut held = Held::default();
        let counts = |held: &Held| {
            let one = |project, kind| with_a_vector(held, project, kind);
            (held.with_a_vector.in_all, [one("a", task), one("a", decision), one("b", task), one("b", decision)])
        };
        put(
            &mut held,
            &[a_record("1", "a", task, true), a_record("2", "a", task, true), a_record("3", "b", decision, false)],
        );
        assert_eq!(counts(&held), (2, [2, 0, 0, 0]));
        held.change_facts("1", "b", decision);
        held.change_facts("3", "a", decision);
        assert_eq!(counts(&held), (2, [1, 0, 0, 1]));
        // One loses its vector, one gets one.
        put(&mut held, &[a_record("2", "a", task, false), a_record("3", "a", decision, true)]);
        assert_eq!(counts(&held), (2, [0, 1, 0, 1]));
        held.take_out(&["1", "2", "not held"]);
        assert_eq!(counts(&held), (1, [0, 1, 0, 0]));
    }

    #[test]
    fn a_vector_keeps_its_number_while_it_is_held_and_no_other_ever_gets_it() {
        let mut held = Held::default();
        let task = |record, has_vector| a_record(record, "a", SearchedKind::Task, has_vector);
        put(&mut held, &[task("1", true), task("2", true)]);
        let of_the_second = held.number_of("2").expect("it is held");
        put(&mut held, &[task("3", true), task("2", true), task("4", true)]);
        assert_eq!(held.number_of("2"), Some(of_the_second));
        let highest = held.number_of("4").expect("it is held");
        let numbers: std::collections::HashSet<_> = ["1", "2", "3", "4"].map(|record| held.number_of(record)).into();
        assert_eq!(numbers.len(), 4);
        assert_eq!(held.of_number(highest), Some("4"));
        // One is taken out, and one loses its vector.
        held.take_out(&["4"]);
        put(&mut held, &[task("2", false)]);
        assert_eq!((held.of_number(highest), held.of_number(of_the_second)), (None, None));
        assert_eq!((held.number_of("2"), held.all().count()), (None, 3));
        put(&mut held, &[task("5", true), task("2", true)]);
        assert!(held.number_of("5") > Some(highest), "not that of one that was taken out");
        assert!(held.number_of("2") > Some(highest), "nor that which it had");
    }

    #[test]
    fn it_may_be_asked_while_it_holds_few_or_has_a_graph_and_not_too_many_wait() {
        let mut held = Held::default();
        put_tasks(&mut held, 0, COMPARED_WHOLE_BELOW - 1);
        assert_eq!((held.not_ready(), held.is_due_to_be_built()), (None, false));
        put_tasks(&mut held, COMPARED_WHOLE_BELOW - 1, 1);
        assert_eq!(held.not_ready().as_deref(), Some("is being made"));
        assert!(held.is_due_to_be_built());

        held.built(Building { built: true, in_a_graph: COMPARED_WHOLE_BELOW });
        assert_eq!((held.may_wait, held.not_ready(), held.is_due_to_be_built()), (0, None, false));

        // The most that may wait, of which some are there by a change of facts.
        put_tasks(&mut held, 1_000, 300);
        (0..19).for_each(|number| held.change_facts(&format!("task-{number}"), "project-b", SearchedKind::Task));
        assert_eq!((held.may_wait, held.not_ready()), (319, None));
        assert!(held.is_due_to_be_built());
        held.change_facts("task-19", "project-b", SearchedKind::Task);
        assert_eq!(held.may_wait, 320);
        assert!(held.not_ready().is_some());
    }

    #[test]
    fn it_is_being_made_where_as_many_may_wait_as_are_held_though_a_graph_stands() {
        let mut held = Held::default();
        put_tasks(&mut held, 0, 400);
        held.built(Building { built: true, in_a_graph: 400 });
        let all: Vec<String> = (0..400).map(|number| format!("task-{number}")).collect();
        held.take_out(&all.iter().map(String::as_str).collect::<Vec<_>>());
        for round in 0..3 {
            put_tasks(&mut held, 1_000 + round * 64, 64);
            assert_eq!((held.not_ready(), held.is_due_to_be_built()), (None, false), "few are compared whole");
        }
        put_tasks(&mut held, 2_000, 64);
        assert_eq!((held.may_wait, held.not_ready().as_deref()), (256, Some("is being made")));
        assert!(held.is_due_to_be_built());
        // One of them in the graph is enough for a walk to begin.
        held.built(Building { built: true, in_a_graph: 255 });
        assert_eq!((held.may_wait, held.not_ready()), (255, None));
    }

    #[test]
    fn what_may_wait_is_never_counted_too_low_after_the_database_was_asked_to_build() {
        let mut held = Held::default();
        put_tasks(&mut held, 0, 400);
        held.built(Building { built: true, in_a_graph: 400 });
        // The same record, again and again: one waits, and the count is of the most that can.
        (0..260).for_each(|_| put_tasks(&mut held, 0, 1));
        assert_eq!(held.may_wait, 260);
        held.take_out(&["task-0"]);
        assert_eq!(held.may_wait, 260, "a removal does not lower it");
        // It built nothing, since fewer than 256 waited.
        held.built(Building { built: false, in_a_graph: 400 });
        assert_eq!((held.may_wait, held.not_ready()), (255, None));
        // It made its graph anew and left out what waits.
        held.built(Building { built: true, in_a_graph: 390 });
        assert_eq!(held.may_wait, 255);
        held.built(Building { built: true, in_a_graph: 399 });
        assert_eq!(held.may_wait, 0);
    }
}
