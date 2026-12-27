//! What a reader is told of a message a migration made (`model::Migrated`). A migration that turns what
//! one record held into a comment of its own names as the comment's author whom the record leads it to,
//! who may never have written the words, so wherever such a comment is shown with its author the
//! author's name is followed by [`CARRIED_OVER`]. Its text is shown as any comment's is.

use crate::model::{MessageRoutingView, MigratedView, PlacementView};
use crate::project_graph::{ProjectGraph, ProjectGraphError};
use ankurah::View;

/// A message that carries the mark, as a read of such messages alone takes it, with the routing that says
/// it is a message.
pub type MarkedMessage = (PlacementView, (MessageRoutingView, MigratedView));

/// What follows the author's name of a message that carries the mark.
pub const CARRIED_OVER: &str = "carried over at the migration";

/// The migration that made the record `record` is a view of, by its name; none for a record someone
/// made.
pub async fn migration_of(graph: &ProjectGraph, record: &impl View) -> Result<Option<String>, ProjectGraphError> {
    let mark = graph.component_of::<MigratedView>(record).await?;
    Ok(mark.map(|mark| mark.migration()).transpose()?)
}

/// `author`, the name of whoever a message says wrote it, as a line that shows the message names them:
/// alone, and for one a migration made (`carried_over`) with the words that say so.
pub fn author_line(author: &str, carried_over: bool) -> String {
    if carried_over {
        format!("{author}, {CARRIED_OVER}")
    } else {
        author.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::author_line;

    #[test]
    fn a_message_a_migration_made_says_so_after_its_authors_name_and_any_other_names_its_author_alone() {
        assert_eq!(author_line("alice", true), "alice, carried over at the migration");
        assert_eq!(author_line("alice", false), "alice");
    }
}
