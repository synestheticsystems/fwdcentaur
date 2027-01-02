//! What became of a decision that was replaced: it yields its line to the one in force, where one is.

use crate::{SearchIndex, SearchIndexError};

/// What became of a decision that was replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Replaced {
    /// The decision in force in its place, at the end of its chain of replacements. It may have been repealed
    /// since: the search index holds no state of a decision, and the line shows the one that its reader has.
    By(String),
    /// None is, since the chain comes back on itself. fwd replaces no decision by one that was replaced, so
    /// only two supersessions that race, or a store mended by hand, make such a chain. It ends no search: each
    /// decision of it keeps its own line, which says so.
    GoesRound,
}

/// What became of `decision`, and none for one that was not replaced.
pub(super) fn what_became_of(index: &SearchIndex, decision: &str) -> Result<Option<Replaced>, SearchIndexError> {
    let mut chain = vec![decision.to_owned()];
    while let Some(newer) = index.replacement_of(&chain[chain.len() - 1])? {
        if chain.contains(&newer) {
            return Ok(Some(Replaced::GoesRound));
        }
        chain.push(newer);
    }
    Ok(chain.into_iter().skip(1).last().map(Replaced::By))
}
