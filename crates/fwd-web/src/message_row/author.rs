//! Who wrote a message, as every place of the page that shows one with its author names them, so that a
//! message a migration made says so wherever it is shown: its author may never have written its words
//! (`fwd_core::messages::migrated`). A render cannot wait to read the mark of the message it draws, so
//! the page asks its standing read of the messages that carry it (`store::is_migrated`).

use crate::empty::LOADING;
use crate::followed::Answer;
use crate::store;
use ankurah::EntityId;
use fwd_core::messages::migrated;
use fwd_core::messages::MessageParts;
use fwd_core::model::PlacementView;

/// The author of `m` as `store::handle_of` names a principal, with what the page knows of the mark
/// after the name; nothing where the author cannot be read. Read inside a closure, which then runs
/// again when either changes.
pub fn author(m: &(PlacementView, MessageParts)) -> String {
    named(m, store::handle_of)
}

/// The author of `m` where the message is named with its project (`store::handle_beside`), as
/// [`author`] says it.
pub fn author_beside(m: &(PlacementView, MessageParts)) -> String {
    let (placement, _) = m;
    named(m, |author| store::handle_beside(author, placement))
}

fn named(
    (placement, (_, written, _)): &(PlacementView, MessageParts),
    name: impl FnOnce(EntityId) -> String,
) -> String {
    let author = written.by().ok().and_then(|author| author.id().ok()).map(name);
    author.map(|author| line(&author, store::is_migrated(placement.id()), store::migrated_answer)).unwrap_or_default()
}

/// `author`, the name of whoever a message says wrote it, alone only where the page knows that no
/// migration made the message: for one a migration made (`migrated`), with the words that say so; and
/// otherwise by what the page can say of a message it has not found to be one (`answer`), that it is
/// still loading, or that it could not be read.
fn line(author: &str, migrated: bool, answer: impl FnOnce() -> Answer) -> String {
    if migrated {
        return migrated::author_line(author, true);
    }
    match answer() {
        Answer::NotHeld => migrated::author_line(author, false),
        Answer::Waiting => format!("{author}, {LOADING}"),
        Answer::Failed(_) => format!("{author}, whether {} could not be read", migrated::CARRIED_OVER),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_author_is_named_alone_only_once_the_page_knows_that_no_migration_made_the_message() {
        let failed = || Answer::Failed("too many SQL variables".into());
        assert_eq!(line("alice", false, || Answer::NotHeld), "alice");
        assert_eq!(line("alice", true, || Answer::NotHeld), "alice, carried over at the migration");
        assert_eq!(line("alice", true, failed), "alice, carried over at the migration", "it holds the mark");
        assert_eq!(line("alice", false, || Answer::Waiting), "alice, loading…");
        assert_eq!(line("alice", false, failed), "alice, whether carried over at the migration could not be read");
    }
}
