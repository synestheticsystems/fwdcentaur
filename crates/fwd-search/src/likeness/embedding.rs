//! Calling an embedding model, and checking what it gives back before anything is done with it.
//!
//! A module of a model gives plain numbers. Too few of them, or a value that is no number, would go
//! into a vector index without a word and be compared from then on, so here they become vectors or an
//! error.

use fwd_core::search_contract::modules::embedder::{EmbedError, Embedder, Fingerprint};
use fwd_core::search_contract::modules::vector::{NotFinite, Vector};

/// Why a call to a model ended without vectors to go on with: the model's own error, or what the check of its
/// numbers found.
#[derive(Debug, thiserror::Error)]
pub enum NoVectors {
    #[error(transparent)]
    Embedder(#[from] EmbedError),

    #[error("the embedding model {model} was given {texts} texts and gave {vectors} vectors")]
    CountOfVectors { model: String, texts: usize, vectors: usize },

    #[error("the embedding model {model} gave {given} numbers for a text, where it says that it gives {says}")]
    CountOfNumbers { model: String, says: usize, given: usize },

    #[error(
        "the embedding model {model} was asked twice for a text, and each time gave numbers that cannot be compared: {source}"
    )]
    NotFinite { model: String, source: NotFinite },
}

/// The vector of a query, with the fingerprint of what made it: a vector index is asked only with one
/// that the model of its own vectors made.
#[derive(Debug, Clone, PartialEq)]
pub struct QueryVector {
    pub vector: Vector,
    pub made_by: Fingerprint,
}

/// The vector of `query`, and none when its numbers are all nothing.
pub fn embed_query(embedder: &mut dyn Embedder, query: &str) -> Result<Option<QueryVector>, NoVectors> {
    let made_by = embedder.fingerprint().clone();
    let mut numbers = || as_many_as_it_says(embedder.embed_query(query)?, &made_by);
    let vector = checked(numbers()?, numbers, &made_by)?;
    Ok(vector.map(|vector| QueryVector { vector, made_by }))
}

/// The vector of each of `texts`, in their order, and none for one whose numbers are all nothing. A text
/// that the model gives no numbers for has its own error in its place, and the others have their vectors.
pub(crate) fn embed_records(
    embedder: &mut dyn Embedder,
    texts: &[&str],
) -> Result<Vec<Result<Option<Vector>, NoVectors>>, NoVectors> {
    let made_by = embedder.fingerprint().clone();
    let given = numbers_of(embedder, texts, &made_by)?;
    let vectors = texts
        .iter()
        .zip(given)
        .map(|(text, numbers)| checked(numbers, || Ok(numbers_of(embedder, &[text], &made_by)?.concat()), &made_by));
    Ok(vectors.collect())
}

/// The numbers `embedder` gives for each of `texts`.
fn numbers_of(embedder: &mut dyn Embedder, texts: &[&str], made_by: &Fingerprint) -> Result<Vec<Vec<f32>>, NoVectors> {
    let given = embedder.embed_records(texts)?;
    if given.len() != texts.len() {
        let (model, vectors) = (made_by.model.clone(), given.len());
        return Err(NoVectors::CountOfVectors { model, texts: texts.len(), vectors });
    }
    given.into_iter().map(|numbers| as_many_as_it_says(numbers, made_by)).collect()
}

fn as_many_as_it_says(numbers: Vec<f32>, made_by: &Fingerprint) -> Result<Vec<f32>, NoVectors> {
    if numbers.len() != made_by.numbers {
        let model = made_by.model.clone();
        return Err(NoVectors::CountOfNumbers { model, says: made_by.numbers, given: numbers.len() });
    }
    Ok(numbers)
}

/// The vector of `numbers`, which a model gave for a text, or of what it gives for that text by itself,
/// `once_more`, when no vector can be made of the first.
fn checked(
    numbers: Vec<f32>,
    once_more: impl FnOnce() -> Result<Vec<f32>, NoVectors>,
    made_by: &Fingerprint,
) -> Result<Option<Vector>, NoVectors> {
    match Vector::of(numbers) {
        Ok(vector) => Ok(vector),
        Err(NotFinite) => {
            Vector::of(once_more()?).map_err(|source| NoVectors::NotFinite { model: made_by.model.clone(), source })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::Tested;
    use crate::made_up_modules::{counted, CountsWords};

    #[test]
    fn a_query_and_a_record_are_embedded_by_their_own_calls() -> Tested {
        let mut embedder = CountsWords::new("counts");
        embed_records(&mut embedder, &["Count the lanterns"])?;
        let query = embed_query(&mut embedder, "which lanterns")?.ok_or("a vector")?;
        assert_eq!(embedder.records_asked, ["Count the lanterns"]);
        assert_eq!(embedder.queries_asked, ["which lanterns"]);
        assert_eq!(query.made_by, embedder.fingerprint, "a query's vector says what made it");
        Ok(())
    }

    #[test]
    fn a_querys_numbers_are_checked_as_a_records_are() -> Tested {
        let mut embedder = CountsWords::new("counts");
        embedder.gives_next = Some(Ok(vec![vec![1.0; 7]]));
        let given = embed_query(&mut embedder, "lanterns");
        assert!(matches!(given, Err(NoVectors::CountOfNumbers { says: 8, given: 7, .. })), "{given:?}");
        embedder.gives_next = Some(Err(EmbedError::new("the model is gone").caused_by("no such file")));
        assert!(matches!(embed_query(&mut embedder, "lanterns"), Err(NoVectors::Embedder(_))));
        assert_eq!(embed_query(&mut embedder, "nothing it knows")?, None);
        Ok(())
    }

    #[test]
    fn a_query_without_numbers_is_tried_once_more_and_then_refused() -> Tested {
        let mut embedder = CountsWords::new("counts");
        embedder.gives_next = Some(Ok(vec![vec![f32::NAN; 8]]));
        assert_eq!(embed_query(&mut embedder, "lanterns")?, embed_query(&mut CountsWords::new("counts"), "lanterns")?);
        assert_eq!(embedder.queries_asked, ["lanterns"; 2]);

        embedder.no_numbers_for = Some("sail");
        assert!(matches!(embed_query(&mut embedder, "sails"), Err(NoVectors::NotFinite { .. })));
        assert_eq!(embedder.queries_asked[2..], ["sails"; 2], "twice, and no more");
        Ok(())
    }

    #[test]
    fn a_text_without_numbers_is_tried_once_more_by_itself_and_then_refused_alone() -> Tested {
        let mut embedder = CountsWords::new("counts");
        let texts = ["Count the lanterns", "Mend the sails", "Coil the ropes"];
        let sound = embed_records(&mut embedder, &texts)?.into_iter().collect::<Result<Vec<_>, _>>()?;
        embedder.records_asked.clear();

        let mut infinite = texts.map(counted);
        infinite[1][0] = f32::INFINITY;
        embedder.gives_next = Some(Ok(infinite.into()));
        let given = embed_records(&mut embedder, &texts)?.into_iter().collect::<Result<Vec<_>, _>>()?;
        assert_eq!(given, sound);
        assert_eq!(embedder.records_asked[3..], ["Mend the sails"], "the others are not asked for again");

        embedder.no_numbers_for = Some("sail");
        let given = embed_records(&mut embedder, &texts)?;
        assert!(matches!(given[1], Err(NoVectors::NotFinite { .. })), "{:?}", given[1]);
        assert_eq!([&given[0], &given[2]].map(|vector| vector.as_ref().ok()), [Some(&sound[0]), Some(&sound[2])]);
        Ok(())
    }

    #[test]
    fn a_model_that_fails_as_it_is_tried_once_more_fails_for_that_text_alone() -> Tested {
        let mut embedder = CountsWords::new("counts");
        let mut numbers = ["Count the lanterns", "Mend the sails"].map(counted);
        numbers[1][0] = f32::NAN;
        embedder.gives_next = Some(Ok(numbers.into()));
        embedder.fails_at = Some("sail");
        let given = embed_records(&mut embedder, &["Count the lanterns", "Mend the sails"])?;
        assert!(given[0].is_ok(), "{:?}", given[0]);
        assert!(matches!(given[1], Err(NoVectors::Embedder(_))), "{:?}", given[1]);
        Ok(())
    }
}
