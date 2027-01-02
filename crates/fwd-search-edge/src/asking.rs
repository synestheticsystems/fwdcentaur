//! Asking the index: the half of the contract that any number of searches share, by one handle.

use crate::question::InReach;
use crate::reason::Reason;
use crate::vector_index::{Kept, VectorIndex, LET_GO};
use fwd_core::search_contract::bounds::{Candidate, CandidateBounds};
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector::Vector;
use fwd_core::search_contract::modules::vector_index::{
    Nearest, NearestVectors, ReadBack, VectorIndexError, VectorIndexState,
};
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// The handle by which a vector index is asked. It stays open for as long as this lives, though the handle that fills
/// it be gone.
///
/// After a fault that made its database useless the ask that met it is an error, and every one after it is told that
/// the index is not ready, until the index was dropped with all its handles and opened anew.
pub struct AskedIndex {
    index: Arc<VectorIndex>,
}

impl AskedIndex {
    pub(crate) fn of(index: Arc<VectorIndex>) -> AskedIndex {
        AskedIndex { index }
    }
}

impl NearestVectors for AskedIndex {
    fn state(&self) -> Result<VectorIndexState, VectorIndexError> {
        let not_ready = match &*self.index.read()? {
            Kept::Open { held, .. } => held.not_ready(),
            Kept::LetGo => Some(LET_GO.to_owned()),
        };
        Ok(VectorIndexState { not_ready, fingerprint: self.index.holds.clone() })
    }

    fn nearest(
        &self,
        to: &Vector,
        made_by: &Fingerprint,
        within: CandidateBounds<'_>,
        left_out: &[&str],
    ) -> Result<Nearest, VectorIndexError> {
        self.index.ask(|store, held| {
            if let Some(why) = held.not_ready() {
                return Err(VectorIndexError::NotReady(why).into());
            }
            self.refuse_vectors_of_another_model(made_by)?;
            self.refuse_a_vector_of_another_length(to)?;

            let InReach { count, left_out, question } = InReach::of(held, &within, left_out);
            let found = match question {
                Some(question) => store.nearest(to, &question)?,
                None => Vec::new(),
            };
            let may_come = found.into_iter().filter(|number| left_out.binary_search(number).is_err());
            let as_a_candidate = |(rank, number)| match held.of_number(number) {
                Some(record) => Ok(Candidate { record: record.to_owned(), rank }),
                None => Err(VectorIndexError::Failed {
                    what: "the vector index found a record that is not among those it holds".to_owned(),
                    cause: None,
                }),
            };
            let candidates = (1..).zip(may_come).map(as_a_candidate).collect::<Result<_, _>>()?;
            Ok(Nearest { candidates, in_reach: count })
        })
    }

    /// It is given while the index is being made too: to read one vector takes no graph.
    fn vector_of(&self, record: &str, made_by: &Fingerprint) -> Result<Option<Vector>, VectorIndexError> {
        self.index.ask(|store, held| {
            self.refuse_vectors_of_another_model(made_by)?;
            match held.get(record).filter(|record| record.has_vector) {
                Some(record) => Ok(Some(store.vector_of(record.number)?)),
                None => Ok(None),
            }
        })
    }

    /// Writes wait until the whole list is read, so whoever compares much gives it in parts.
    fn read_back(&self, records: &[&str], made_by: &Fingerprint) -> Result<Vec<ReadBack>, VectorIndexError> {
        self.index.ask(|store, held| {
            self.refuse_vectors_of_another_model(made_by)?;
            let of_one = |record: &&str| {
                let Some(record) = held.get(record).filter(|record| record.has_vector) else {
                    return Ok(ReadBack::NotHeld);
                };
                match store.numbers_of(record.number) {
                    Ok(Some(numbers)) => Ok(ReadBack::of(numbers, &self.index.holds)),
                    Ok(None) => Ok(ReadBack::CannotBeRead("its database has none".to_owned())),
                    // The store is of no use any more, and so are the others that stand in it.
                    Err(fault) if fault.is_panic => Err(fault.into()),
                    // The database says so of the one that it was asked for.
                    Err(fault) => match fault.reason() {
                        Reason::Unknown => Ok(ReadBack::CannotBeRead(fault.to_string())),
                        Reason::NoRoom | Reason::TheSystem => Err(fault.into()),
                    },
                }
            };
            records.iter().map(of_one).collect()
        })
    }
}

impl AskedIndex {
    fn refuse_vectors_of_another_model(&self, made_by: &Fingerprint) -> Result<(), VectorIndexError> {
        let holds = &self.index.holds;
        if made_by == holds {
            return Ok(());
        }
        Err(VectorIndexError::AnotherModels { held: Box::new(holds.clone()), asked: Box::new(made_by.clone()) })
    }

    /// Its fingerprint says how long a query's vector is. One of another length has to come from a mistake of the
    /// caller, and the database is not asked what it makes of it.
    fn refuse_a_vector_of_another_length(&self, to: &Vector) -> Result<(), VectorIndexError> {
        let (holds, numbers) = (&self.index.holds, to.numbers().len());
        if numbers == holds.numbers {
            return Ok(());
        }
        let what = format!("the query's vector has {numbers} numbers, and the vector index holds those of {holds}");
        Err(VectorIndexError::Failed { what, cause: None })
    }
}
