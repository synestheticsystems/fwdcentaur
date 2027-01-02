//! One whole search, from who asks to the printed lines.

use super::file_of_words::{FileOfWords, Found, Waits};
use super::former_ids::formerly;
use super::who::{who_searches, WhoSearches};
use super::words_keeper::WordsKeeper;
use super::SearchArgs;
use crate::search_records::to_print::reader::{with_reader, GraphReader};
use crate::App;
use anyhow::Result;
use fwd_core::search_contract::likeness::LikenessOff;
use fwd_search::search::{check_query, lines, SearchError, SearchOptions};
use fwd_search::SearchedKind;
use std::sync::Arc;

/// The answer to what `app`'s caller `asked`, as the lines that are printed, from the search index that `daemon` keeps.
/// An error is why there is none: an [`Ended`](super::ended::Ended), what is wrong with the query, or a read of the
/// store that failed.
///
/// It is the one way to an answer, whoever asks and from wherever, so that the same searcher never gets two.
///
/// What is wrong with the query is told before anything is read or waited for: it is no better for a search index that
/// is there.
///
/// The search and its printing are done on one blocking thread, since both wait there for reads. They write nothing,
/// neither into the search index nor into the store.
pub(super) async fn answer(app: &App, daemon: &impl WordsKeeper, asked: &SearchArgs) -> Result<String> {
    check_query(&asked.query)?;
    let file = FileOfWords::kept_by(daemon, &app.paths, Waits::OF_A_SEARCH)?;
    let graph = app.graph();
    let (who, formerly) = tokio::try_join!(who_searches(app), formerly(graph, &asked.query))?;
    let asking = Arc::new(Asking { who, formerly, asked: asked.clone() });
    file.searched(|found| {
        let asking = Arc::clone(&asking);
        async move { with_reader(graph, move |reader| asking.answered(&found, reader)).await? }
    })
    .await
}

/// A search that is asked, with all that it needs of the store before it begins.
struct Asking {
    who: WhoSearches,
    /// The words of the query that name a record by an id it had before, each with the id it has now.
    formerly: Vec<(String, String)>,
    asked: SearchArgs,
}

impl Asking {
    /// The printed lines. What the crate says of the file or of the query is told apart from a record that could not
    /// be read to be printed.
    fn answered(&self, found: &Found, reader: &GraphReader) -> Result<Result<String, SearchError>> {
        let formerly: Vec<(&str, &str)> = self.formerly.iter().map(|(word, now)| (&**word, &**now)).collect();
        let SearchArgs { query, explain, .. } = &self.asked;
        // Nothing here embeds the query, so there is never a record by likeness, and the first line says so.
        let likeness = |_: &_| Err(LikenessOff::NoEmbedder);
        let answer = self.who.with_searcher(|searcher| {
            found.index.search(query, &formerly, &found.kept(), searcher, &self.options(), likeness)
        });
        Ok(match answer {
            Ok(answer) => Ok(lines::printed(&answer, reader, *explain)?),
            Err(error) => Err(error),
        })
    }

    fn options(&self) -> SearchOptions<'_> {
        let SearchArgs { limit, kinds, all_projects, .. } = &self.asked;
        let kinds: &[SearchedKind] = if kinds.is_empty() { &SearchedKind::ALL } else { kinds };
        SearchOptions { every_project: *all_projects, kinds, limit: *limit, ..Default::default() }
    }
}

#[cfg(test)]
mod tests;
