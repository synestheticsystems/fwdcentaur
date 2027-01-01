//! What the records' texts cite, named for the person: a message or a task stores each reference
//! as the id of what it names (`[[<id>]]`, `references`), and the view shows the person names, never
//! ids. Each cited record is followed wherever it is, and shown by what names it, as the inbox's
//! sentences name it (`reason`): a task by its title, a decision by its number and title, a scope by
//! its title, a highlight by its file, a message by its first words, a person or an agent by `@` and
//! its name, an intention and a memory by its title; in a Markdown block, as a link to its page where
//! the page has one. The task a question is about is followed with them, and named as its lozenge names
//! it.

use super::{markdown, plain, TITLE_LIMIT};
use crate::anchor_name::AnchorName;
use crate::model::{StoredRelationKind, TaskStatus};
use crate::project_graph::{Followed, ProjectGraph, Referent, Whose};
use crate::references::{self, Named};
use crate::route::{page_path, Route};
use crate::session_view::{About, Tone};
use ankurah::EntityId;
use anyhow::Result;
use std::collections::HashMap;
use uuid::Uuid;

/// What a reference that names nothing fwd holds is shown as.
const NOT_FOUND: &str = "something fwd cannot find";

/// What a reference to an intention whose title cannot be read is shown as.
const INTENTION_NOT_READ: &str = "an intention whose title fwd cannot read";

/// What a reference to a memory whose title cannot be read is shown as.
const MEMORY_NOT_READ: &str = "a memory whose title fwd cannot read";

/// The records the texts of one read cite, followed.
#[derive(Debug, Clone, Default)]
pub(in crate::session_view) struct Cited {
    found: HashMap<EntityId, Option<Found>>,
}

/// A cited record fwd holds: what names it, and the project it is in, by its UUID.
#[derive(Debug, Clone)]
struct Found {
    record: EntityId,
    project: Uuid,
    referent: Referent,
}

impl Cited {
    /// Follows every record `texts` cite and each of the tasks `about`, which the rows are about,
    /// through `graph`, whose project's UUID is `here`.
    pub(in crate::session_view) async fn read<'t>(
        graph: &ProjectGraph,
        here: Uuid,
        texts: impl IntoIterator<Item = &'t str>,
        about: impl IntoIterator<Item = EntityId>,
    ) -> Result<Cited> {
        let cited =
            texts.into_iter().flat_map(|text| references::stored_named(text).into_iter().map(|(_, named)| named.id));
        let mut found = HashMap::new();
        for id in cited.chain(about) {
            if found.contains_key(&id) {
                continue;
            }
            let followed = match graph.follow_any(id).await? {
                Followed::Held { record, project, found: referent } => {
                    let project = match project {
                        Whose::This => here,
                        Whose::Other(there) => there.uuid,
                    };
                    Some(Found { record, project, referent })
                }
                Followed::NotHeld => None,
            };
            found.insert(id, followed);
        }
        Ok(Cited { found })
    }

    /// The task `id` that a row is about, as its lozenge names it: by its title, as ended once it
    /// is done, cancelled or rejected, with its present id and its page. One fwd cannot find, or that is
    /// no task, is named as a reference that names nothing is, with neither.
    pub(in crate::session_view) fn about(&self, id: EntityId) -> About {
        match self.found.get(&id).and_then(Option::as_ref) {
            Some(Found { record, referent: Referent::Task { title, status }, .. }) => {
                let finished = matches!(status, TaskStatus::Done | TaskStatus::Cancelled | TaskStatus::Rejected);
                About {
                    id: Some(*record),
                    title: plain(title, TITLE_LIMIT),
                    tone: finished.then_some(Tone::Ended),
                    path: self.place(id),
                }
            }
            _ => About { id: None, title: NOT_FOUND.into(), tone: None, path: None },
        }
    }

    /// The record of the task `id` that a row is about, by the id it has now, where fwd holds it:
    /// what the view listens to for what [`Cited::about`] names of it.
    pub(in crate::session_view) fn about_record(&self, id: EntityId) -> Option<EntityId> {
        match self.found.get(&id)?.as_ref()? {
            Found { record, referent: Referent::Task { .. }, .. } => Some(*record),
            _ => None,
        }
    }

    /// `text` with each reference shown by what names it.
    pub(in crate::session_view) fn plain(&self, text: &str) -> String {
        references::render_named(text, |named| Some(self.label(named)))
    }

    /// `text` with each reference shown by what names it, as a Markdown link to its page, after
    /// `page`, where the page has one.
    pub(in crate::session_view) fn markdown(&self, text: &str, page: &str) -> String {
        references::render_named(text, |named| {
            let label = markdown::escaped(&self.label(named));
            Some(match self.place(named.id) {
                Some(path) => format!("[{label}]({page}{path})"),
                None => label,
            })
        })
    }

    /// Whether `text` cites a record that has a page, which [`Cited::markdown`] makes a link and
    /// [`Cited::plain`] only names.
    pub(in crate::session_view) fn links(&self, text: &str) -> bool {
        references::stored(text).into_iter().any(|(_, id)| self.place(id).is_some())
    }

    fn label(&self, named: &Named) -> String {
        let Some(Some(found)) = self.found.get(&named.id) else { return NOT_FOUND.into() };
        match &found.referent {
            Referent::Task { title, .. } => title.clone(),
            Referent::Decision { number, title, .. } => format!("D{number} {title}"),
            Referent::Scope { title, .. } => title.clone(),
            Referent::Message { words, .. } if words.is_empty() => "a message".into(),
            Referent::Message { words, .. } => format!("“{words}”"),
            Referent::Anchor { path, lines } => match (&named.version, lines) {
                (Some(version), _) => AnchorName::file_at(path, version).text(),
                (None, Some((start, end))) => format!("{path}:{}-{end}", start + 1),
                (None, None) => path.clone(),
            },
            Referent::Principal { handle } => format!("@{handle}"),
            Referent::Relation { kind: StoredRelationKind::Known(kind) } => {
                format!("a {} relation", kind.to_string().replace('_', " "))
            }
            Referent::Relation { kind } => kind.relation_named(),
            Referent::Touch { .. } => "a touch of a memory".into(),
            // Read where the view names it. A label cannot fail the document, so a title that
            // cannot be read is named as such.
            Referent::Intention(title) => title.title().unwrap_or_else(|_| INTENTION_NOT_READ.into()),
            Referent::Memory(title) => title.title().unwrap_or_else(|_| MEMORY_NOT_READ.into()),
        }
    }

    /// Where the page shows the cited record, after its address; none for what has no page.
    fn place(&self, id: EntityId) -> Option<String> {
        let found = self.found.get(&id)?.as_ref()?;
        let route = match found.referent {
            Referent::Task { .. } => Route::task(found.record),
            Referent::Decision { .. } => Route::decision(found.record),
            Referent::Scope { .. } => Route::scope_tasks(found.record),
            Referent::Anchor { .. } => Route::Anchor(found.record),
            Referent::Message { .. }
            | Referent::Principal { .. }
            | Referent::Relation { .. }
            | Referent::Touch { .. }
            | Referent::Intention(_)
            | Referent::Memory(_) => return None,
        };
        Some(page_path(found.project, &route))
    }
}
