//! The two modules a test puts in the place of a model and of a vector database.

use crate::search_index::made_up::{Tested, PROJECT};
use fwd_core::search_contract::bounds::{Candidate, CandidateBounds, SearchedKind};
use fwd_core::search_contract::embedded_text::TextHash;
use fwd_core::search_contract::embedder::{EmbedError, Embedder, Fingerprint};
use fwd_core::search_contract::vector::Vector;
use fwd_core::search_contract::vector_index::{
    FillVectorIndex, NearestVectors, RecordVector, VectorFacts, VectorIndexError, VectorIndexState,
};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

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

/// A vector index in memory that compares a query with every vector, however many it holds, which a real
/// one may do only while they are few. It is filled through a reference, so that a test can ask it
/// meanwhile.
pub(crate) struct ComparesAll {
    pub(crate) fingerprint: Fingerprint,
    pub(crate) rows: RefCell<BTreeMap<String, RecordVector>>,
    pub(crate) is_prepared: Cell<bool>,
    /// How often every record it holds was read, and how often it was asked for the nearest.
    pub(crate) read_whole: Cell<usize>,
    pub(crate) asked: Cell<usize>,
    /// Whether every call fails.
    pub(crate) is_broken: Cell<bool>,
    /// How many calls it answers before it breaks, and none while nothing is to break it.
    pub(crate) breaks_after: Cell<Option<usize>>,
}

impl ComparesAll {
    pub(crate) fn new(model: &str) -> ComparesAll {
        ComparesAll {
            fingerprint: fingerprint(model),
            rows: RefCell::default(),
            is_prepared: Cell::new(false),
            read_whole: Cell::new(0),
            asked: Cell::new(0),
            is_broken: Cell::new(false),
            breaks_after: Cell::new(None),
        }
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
        self.is_prepared.set(false);
        Ok(())
    }

    fn change_facts(&mut self, record: &str, project: &str, kind: SearchedKind) -> Result<(), VectorIndexError> {
        self.works()?;
        if let Some(row) = self.rows.borrow_mut().get_mut(record) {
            (row.facts.project, row.facts.kind) = (project.to_owned(), kind);
        }
        Ok(())
    }

    fn take_out(&mut self, records: &[&str]) -> Result<(), VectorIndexError> {
        self.works()?;
        self.rows.borrow_mut().retain(|id, _| !records.contains(&id.as_str()));
        Ok(())
    }

    fn prepare(&mut self) -> Result<(), VectorIndexError> {
        self.works()?;
        self.is_prepared.set(true);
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
    ) -> Result<Vec<Candidate>, VectorIndexError> {
        self.works()?;
        self.asked.set(self.asked.get() + 1);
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
        let ranked = (1..=within.at_most).zip(near);
        Ok(ranked.map(|(rank, (_, record))| Candidate { record: record.to_owned(), rank }).collect())
    }

    fn vector_of(&self, record: &str, made_by: &Fingerprint) -> Result<Option<Vector>, VectorIndexError> {
        self.works()?;
        self.holds_those_of(made_by)?;
        Ok(self.rows.borrow().get(record).and_then(|row| row.vector.clone()))
    }
}
