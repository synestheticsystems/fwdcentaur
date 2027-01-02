//! The two modules a test puts in the place of a model and of a vector database, and what answers a search by
//! them.

mod shared_index;

pub(crate) use shared_index::SharedIndex;

use crate::keeping::search_index::made_up::{Tested, PROJECT};
use crate::likeness::nearest_records::{nearest_records, vector_of_query};
use fwd_core::search_contract::bounds::{Candidate, CandidateBounds, SearchedKind};
use fwd_core::search_contract::likeness::{LikenessAsk, LikenessOff, NearestRecords};
use fwd_core::search_contract::modules::embedded_text::TextHash;
use fwd_core::search_contract::modules::embedder::{EmbedError, Embedder, Fingerprint};
use fwd_core::search_contract::modules::vector::Vector;
use fwd_core::search_contract::modules::vector_index::{
    FillVectorIndex, Nearest, NearestVectors, ReadBack, RecordVector, VectorFacts, VectorIndexError, VectorIndexState,
};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

/// Tasks that two queries order alike at first: the query is of lanterns, and the tasks are of lanterns and of
/// one other thing. Which of the others a session works on decides which of them are near its work.
pub(crate) const LANTERNS_AND: [(&str, &str); 6] = [
    ("lantern", "lantern"),
    ("lantern-sail", "lantern sail sail"),
    ("lantern-rope", "lantern rope rope"),
    ("work-sail", "sail sail sail lantern"),
    ("work-rope", "rope rope rope lantern"),
    ("oil", "oil"),
];

/// The words a [`CountsWords`] knows, one for each number it gives.
const KNOWN: [&str; 8] = ["lantern", "quay", "sail", "rope", "net", "oil", "crate", "dusk"];

pub(crate) fn fingerprint(model: &str) -> Fingerprint {
    Fingerprint::of_model(model, "1", KNOWN.len())
}

/// The numbers of `text`: how often it holds each word that is known. A text that holds none gives
/// nothing but zeros.
pub(crate) fn counted(text: &str) -> Vec<f32> {
    let text = text.to_lowercase();
    KNOWN.iter().map(|word| text.matches(word).count() as f32).collect()
}

/// An embedder that counts the words it knows, and keeps what it was asked.
pub(crate) struct CountsWords {
    pub(crate) fingerprint: Fingerprint,
    pub(crate) records_asked: Vec<String>,
    pub(crate) queries_asked: Vec<String>,
    /// What it gives in place of the numbers of the next texts or the next query.
    pub(crate) gives_next: Option<Result<Vec<Vec<f32>>, EmbedError>>,
    /// A word it gives no numbers for: whatever text holds it gets values that are none.
    pub(crate) no_numbers_for: Option<&'static str>,
    /// A word it fails at, with whatever else it is asked for beside a text that holds it.
    pub(crate) fails_at: Option<&'static str>,
}

impl CountsWords {
    pub(crate) fn new(model: &str) -> CountsWords {
        let (records_asked, queries_asked) = (Vec::new(), Vec::new());
        CountsWords {
            fingerprint: fingerprint(model),
            records_asked,
            queries_asked,
            gives_next: None,
            no_numbers_for: None,
            fails_at: None,
        }
    }

    fn numbers_of(&mut self, texts: &[&str]) -> Result<Vec<Vec<f32>>, EmbedError> {
        if let Some(given) = self.gives_next.take() {
            return given;
        }
        let holds = |text: &str, word: Option<&str>| word.is_some_and(|word| text.contains(word));
        if texts.iter().any(|text| holds(text, self.fails_at)) {
            return Err(EmbedError::new("the model stopped"));
        }
        let numbers = |text: &&str| match holds(text, self.no_numbers_for) {
            true => vec![f32::NAN; KNOWN.len()],
            false => counted(text),
        };
        Ok(texts.iter().map(numbers).collect())
    }
}

impl Embedder for CountsWords {
    fn fingerprint(&self) -> &Fingerprint {
        &self.fingerprint
    }

    fn embed_records(&mut self, texts: &[&str]) -> Result<Vec<Vec<f32>>, EmbedError> {
        self.records_asked.extend(texts.iter().map(|text| text.to_string()));
        self.numbers_of(texts)
    }

    fn embed_query(&mut self, query: &str) -> Result<Vec<f32>, EmbedError> {
        self.queries_asked.push(query.to_owned());
        Ok(self.numbers_of(&[query])?.concat())
    }
}

/// A call that writes into a [`ComparesAll`], and which records it was given, or one that prepares it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Written {
    Put(Vec<String>),
    ChangedFacts(String),
    TookOut(Vec<String>),
    Prepared,
}

/// A vector index in memory that compares a query with every vector in reach, however many there are, which a
/// real one may do only where they are few (`COMPARED_WHOLE_BELOW`). So its lists are whole, whatever is left
/// out of them, unless a test has them come back short. It is filled through a reference, so that a test can ask
/// it meanwhile.
pub(crate) struct ComparesAll {
    pub(crate) fingerprint: Fingerprint,
    pub(crate) rows: RefCell<BTreeMap<String, RecordVector>>,
    pub(crate) is_prepared: Cell<bool>,
    /// What was written into it, and when it was prepared, in the order of the calls.
    pub(crate) written: RefCell<Vec<Written>>,
    /// How often every record it holds was read.
    pub(crate) read_whole: Cell<usize>,
    /// How many it was asked for at the most, each time it was asked for the nearest.
    pub(crate) asked: RefCell<Vec<u32>>,
    /// Whether it leaves records out of the nearest it has found, and not before it looks for them, as an
    /// index may whose database cannot. Its list then comes back short.
    pub(crate) comes_back_short: Cell<bool>,
    /// Whether every call fails.
    pub(crate) is_broken: Cell<bool>,
    /// How many calls it answers before it breaks, and none while nothing is to break it.
    pub(crate) breaks_after: Cell<Option<usize>>,
}

impl ComparesAll {
    pub(crate) fn new(model: &str) -> ComparesAll {
        ComparesAll::made_for(fingerprint(model))
    }

    /// One that is new and empty, for the vectors of `fingerprint`.
    pub(crate) fn made_for(fingerprint: Fingerprint) -> ComparesAll {
        ComparesAll {
            fingerprint,
            rows: RefCell::default(),
            is_prepared: Cell::new(false),
            written: RefCell::default(),
            read_whole: Cell::new(0),
            asked: RefCell::default(),
            comes_back_short: Cell::new(false),
            is_broken: Cell::new(false),
            breaks_after: Cell::new(None),
        }
    }

    /// One that holds the vector of a task for each of `tasks`, an id and a title.
    pub(crate) fn holding(tasks: &[(&str, &str)]) -> Result<ComparesAll, Box<dyn std::error::Error>> {
        let vectors = ComparesAll::new("counts");
        for (id, title) in tasks {
            vectors.hold(id, SearchedKind::Task, counted(title))?;
        }
        Ok(vectors)
    }

    /// Holds a vector of `numbers` for `record`, of the project the tests are in, and may be asked for it.
    pub(crate) fn hold(&self, record: &str, kind: SearchedKind, numbers: Vec<f32>) -> Tested {
        let (record, project) = (record.to_owned(), PROJECT.to_owned());
        let facts = VectorFacts { record, text_hash: TextHash([0; 32]), project, kind };
        let mut filling = self;
        filling.put(&[RecordVector { facts, vector: Vector::of(numbers)? }])?;
        Ok(filling.prepare()?)
    }

    /// The records it holds, by id, with whether each has a vector.
    pub(crate) fn records(&self) -> Vec<(String, bool)> {
        self.rows.borrow().values().map(|row| (row.facts.record.clone(), row.vector.is_some())).collect()
    }

    /// How often it was prepared.
    pub(crate) fn times_prepared(&self) -> usize {
        self.written.borrow().iter().filter(|written| **written == Written::Prepared).count()
    }

    fn works(&self) -> Result<(), VectorIndexError> {
        if let Some(left) = self.breaks_after.get() {
            self.is_broken.set(left == 0);
            self.breaks_after.set(left.checked_sub(1));
        }
        if self.is_broken.get() {
            return Err(VectorIndexError::failed("the vector index could not be read", "the disk is gone"));
        }
        Ok(())
    }

    fn not_ready(&self) -> Option<String> {
        (!self.is_prepared.get()).then(|| "has not been prepared yet".to_owned())
    }

    fn holds_those_of(&self, made_by: &Fingerprint) -> Result<(), VectorIndexError> {
        if *made_by != self.fingerprint {
            let (held, asked) = (Box::new(self.fingerprint.clone()), Box::new(made_by.clone()));
            return Err(VectorIndexError::AnotherModels { held, asked });
        }
        Ok(())
    }
}

impl FillVectorIndex for &ComparesAll {
    fn fingerprint(&self) -> &Fingerprint {
        &self.fingerprint
    }

    fn held(&self) -> Result<Vec<VectorFacts>, VectorIndexError> {
        self.works()?;
        self.read_whole.set(self.read_whole.get() + 1);
        Ok(self.rows.borrow().values().map(|row| row.facts.clone()).collect())
    }

    fn held_for(&self, record: &str) -> Result<Option<VectorFacts>, VectorIndexError> {
        self.works()?;
        Ok(self.rows.borrow().get(record).map(|row| row.facts.clone()))
    }

    fn put(&mut self, made: &[RecordVector]) -> Result<(), VectorIndexError> {
        self.works()?;
        self.rows.borrow_mut().extend(made.iter().map(|row| (row.facts.record.clone(), row.clone())));
        let put = made.iter().map(|row| row.facts.record.clone()).collect();
        self.written.borrow_mut().push(Written::Put(put));
        self.is_prepared.set(false);
        Ok(())
    }

    fn change_facts(&mut self, record: &str, project: &str, kind: SearchedKind) -> Result<(), VectorIndexError> {
        self.works()?;
        if let Some(row) = self.rows.borrow_mut().get_mut(record) {
            (row.facts.project, row.facts.kind) = (project.to_owned(), kind);
        }
        self.written.borrow_mut().push(Written::ChangedFacts(record.to_owned()));
        Ok(())
    }

    fn take_out(&mut self, records: &[&str]) -> Result<(), VectorIndexError> {
        self.works()?;
        self.rows.borrow_mut().retain(|id, _| !records.contains(&id.as_str()));
        let taken_out = records.iter().map(|record| record.to_string()).collect();
        self.written.borrow_mut().push(Written::TookOut(taken_out));
        Ok(())
    }

    fn prepare(&mut self) -> Result<(), VectorIndexError> {
        self.works()?;
        self.is_prepared.set(true);
        self.written.borrow_mut().push(Written::Prepared);
        Ok(())
    }
}

impl NearestVectors for ComparesAll {
    fn state(&self) -> Result<VectorIndexState, VectorIndexError> {
        self.works()?;
        Ok(VectorIndexState { not_ready: self.not_ready(), fingerprint: self.fingerprint.clone() })
    }

    fn nearest(
        &self,
        to: &Vector,
        made_by: &Fingerprint,
        within: CandidateBounds<'_>,
        left_out: &[&str],
    ) -> Result<Nearest, VectorIndexError> {
        self.works()?;
        self.asked.borrow_mut().push(within.at_most);
        if let Some(why) = self.not_ready() {
            return Err(VectorIndexError::NotReady(why));
        }
        self.holds_those_of(made_by)?;
        let rows = self.rows.borrow();
        let mut near: Vec<(f32, &str)> = rows
            .values()
            .filter(|row| within.admit(row.facts.kind, &row.facts.project))
            .filter_map(|row| Some((row.vector.as_ref()?.likeness(to), row.facts.record.as_str())))
            .collect();
        near.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
        let may_come = |near: &(f32, &str)| !left_out.contains(&near.1);
        let in_reach = near.iter().filter(|near| may_come(near)).count();
        if self.comes_back_short.get() {
            near.truncate(within.at_most as usize);
        }
        let ranked = (1..=within.at_most).zip(near.into_iter().filter(may_come));
        let candidates = ranked.map(|(rank, (_, record))| Candidate { record: record.to_owned(), rank }).collect();
        Ok(Nearest { candidates, in_reach })
    }

    fn vector_of(&self, record: &str, made_by: &Fingerprint) -> Result<Option<Vector>, VectorIndexError> {
        self.works()?;
        self.holds_those_of(made_by)?;
        Ok(self.rows.borrow().get(record).and_then(|row| row.vector.clone()))
    }

    fn read_back(&self, records: &[&str], made_by: &Fingerprint) -> Result<Vec<ReadBack>, VectorIndexError> {
        self.works()?;
        self.holds_those_of(made_by)?;
        let rows = self.rows.borrow();
        let of_one = |record: &&str| match rows.get(*record).and_then(|row| row.vector.as_ref()) {
            Some(vector) => ReadBack::of(vector.numbers().to_vec(), &self.fingerprint),
            None => ReadBack::NotHeld,
        };
        Ok(records.iter().map(of_one).collect())
    }
}

/// Answers the ask of a search by the two modules, as whoever holds them does who knows that `waiting` records
/// wait for a vector. It fails the test when the ask passes a limit, so every search of a test is seen to keep
/// to them.
pub(crate) fn likeness_by<'a>(
    embedder: &'a mut dyn Embedder,
    vector_index: &'a dyn NearestVectors,
    waiting: Option<usize>,
) -> impl FnOnce(&LikenessAsk) -> Result<NearestRecords, LikenessOff> + 'a {
    move |ask: &LikenessAsk| {
        if let Err(error) = ask.check() {
            panic!("a search made an ask that passes a limit: {error}");
        }
        let found = vector_of_query(&ask.query, embedder, vector_index)
            .and_then(|query| nearest_records(ask, &query, vector_index));
        found.map(|found| NearestRecords { waiting, ..found }).map_err(|failure| failure.word())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::likeness::embedding::{embed_query, QueryVector};
    use crate::SearchReach;

    /// The suite of the contract, on [`ComparesAll`].
    mod compares_all {
        use super::*;

        fn filled(made_by: &Fingerprint, scenario: &mut dyn FnMut(&mut dyn FillVectorIndex)) {
            scenario(&mut &ComparesAll::made_for(made_by.clone()));
        }

        fn asked(made_by: &Fingerprint, scenario: &mut dyn FnMut(&mut dyn FillVectorIndex, &dyn NearestVectors)) {
            let vectors = ComparesAll::made_for(made_by.clone());
            scenario(&mut &vectors, &vectors);
        }

        fwd_core::vector_index_suite!(filling: filled, asking: asked);
    }

    /// The asking half on one whose lists come back short. It is filled as the other is, so the filling half has
    /// nothing more to say of it.
    mod compares_all_and_comes_back_short {
        use super::*;

        fn asked(made_by: &Fingerprint, scenario: &mut dyn FnMut(&mut dyn FillVectorIndex, &dyn NearestVectors)) {
            let vectors = ComparesAll::made_for(made_by.clone());
            vectors.comes_back_short.set(true);
            scenario(&mut &vectors, &vectors);
        }

        fwd_core::vector_index_suite!(asking: asked);
    }

    const EVERY_KIND: &[SearchedKind] = &SearchedKind::ALL;
    const TASKS: &[SearchedKind] = &[SearchedKind::Task];

    fn lanterns() -> Result<QueryVector, Box<dyn std::error::Error>> {
        Ok(embed_query(&mut CountsWords::new("counts"), "lanterns")?.ok_or("a vector")?)
    }

    /// Three tasks and a decision of the tests' project and a task of another, all near lanterns, `task-a` the
    /// nearest, and a task that no vector could be made of.
    fn near_lanterns() -> Result<ComparesAll, Box<dyn std::error::Error>> {
        let vectors = ComparesAll::new("counts");
        for (record, kind, text) in [
            ("task-a", SearchedKind::Task, "lantern"),
            ("task-b", SearchedKind::Task, "lantern lantern sail"),
            ("decision-c", SearchedKind::Decision, "lantern sail"),
            ("task-d", SearchedKind::Task, "lantern sail sail"),
            ("task-elsewhere", SearchedKind::Task, "lantern sail sail sail"),
            ("task-blank", SearchedKind::Task, "nothing it knows"),
        ] {
            vectors.hold(record, kind, counted(text))?;
        }
        let mut filling = &vectors;
        filling.change_facts("task-elsewhere", "project-b", SearchedKind::Task)?;
        Ok(vectors)
    }

    fn ranked(nearest: &Nearest) -> Vec<(&str, u32)> {
        nearest.candidates.iter().map(|candidate| (candidate.record.as_str(), candidate.rank)).collect()
    }

    #[test]
    fn what_is_left_out_is_in_no_list_and_the_ranks_run_from_1_whether_or_not_the_list_comes_back_short() -> Tested {
        let (vectors, to) = (near_lanterns()?, lanterns()?);
        let two = CandidateBounds { at_most: 2, ..CandidateBounds::of(SearchReach::of(PROJECT)) };
        let left_out = ["task-a", "not-held"];
        let near = |left_out: &[&str]| vectors.nearest(&to.vector, &to.made_by, two, left_out);
        assert_eq!(ranked(&near(&[])?), [("task-a", 1), ("task-b", 2)]);
        assert_eq!(ranked(&near(&left_out)?), [("task-b", 1), ("decision-c", 2)], "it finds another in its place");
        vectors.comes_back_short.set(true);
        assert_eq!(ranked(&near(&[])?), [("task-a", 1), ("task-b", 2)]);
        assert_eq!(ranked(&near(&left_out)?), [("task-b", 1)]);
        assert_eq!(ranked(&near(&["task-a", "task-b"])?), [], "empty at the worst, with two more in reach");
        Ok(())
    }

    #[test]
    fn how_many_are_in_reach_is_counted_within_the_bounds_and_less_what_is_left_out() -> Tested {
        let (vectors, to) = (near_lanterns()?, lanterns()?);
        let here = SearchReach::of(PROJECT);
        for comes_back_short in [false, true] {
            vectors.comes_back_short.set(comes_back_short);
            let in_reach = |reach, kinds, left_out: &[&str]| {
                let bounds = CandidateBounds { reach, kinds, at_most: 1 };
                vectors.nearest(&to.vector, &to.made_by, bounds, left_out).map(|nearest| nearest.in_reach)
            };
            assert_eq!(in_reach(here.widened(), EVERY_KIND, &[])?, 5, "one without a vector is none of them");
            assert_eq!(in_reach(here, EVERY_KIND, &[])?, 4, "of a project");
            assert_eq!(in_reach(here.widened(), TASKS, &[])?, 4, "of a kind");
            assert_eq!(in_reach(here, TASKS, &[])?, 3, "of both");
            // One of the bounds, one of another kind, one of another project, one with no vector and one not held.
            let left_out = ["task-a", "decision-c", "task-elsewhere", "task-blank", "not-held"];
            assert_eq!(in_reach(here, TASKS, &left_out)?, 2);
            assert_eq!(in_reach(here.widened(), EVERY_KIND, &left_out)?, 2);
        }
        Ok(())
    }
}
