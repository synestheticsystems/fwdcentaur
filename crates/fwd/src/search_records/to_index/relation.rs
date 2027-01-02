//! A stored relation, read into what the search index is handed, and the one that is not handed in.

use super::at_version::AtVersion;
use crate::search_records::not_read::{value_of, NotRead};
use ankurah::EntityId;
use fwd_core::model::{RelationKind, RelationView, StoredRelationKind};
use fwd_search::keeping::search_index::handed_in::relation::VersionedRelation;
use std::error::Error;

/// A relation as it was read from the store, at the version it had there.
#[derive(Debug)]
pub(crate) struct StoredRelation {
    id: String,
    /// The word the store holds, which may be of a kind that another build added: the search index passes over
    /// a word it does not know.
    kind: String,
    from: String,
    to: String,
    status: String,
    version: Vec<u8>,
}

impl StoredRelation {
    /// The relation as it stands, a retracted one too, since that is how what it gave goes. None for a
    /// `mention` that starts at a relation: a touch of a memory names so the work the memory bore on
    /// (`fwd_core::memories::touch`), and the search index would write a tie from a touch, which no search
    /// finds.
    ///
    /// `is_a_relation` says whether an id is that of a relation. It is asked for a `mention` alone, of what the
    /// mention starts at. A read of the store for each mention would cost a sweep thousands, and whoever fills
    /// the search index holds the relations already.
    pub(crate) fn read<E: Into<Box<dyn Error + Send + Sync>>>(
        relation: AtVersion<RelationView>,
        is_a_relation: impl FnOnce(EntityId) -> Result<bool, E>,
    ) -> Result<Option<StoredRelation>, NotRead> {
        let (view, version) = relation.into_parts();
        let id = view.id();
        let kind = value_of(id, "the kind", view.stored_kind())?;
        let from = value_of(id, "what it starts at", view.from_id())?;
        if kind == StoredRelationKind::Known(RelationKind::Mention)
            && is_a_relation(from).map_err(|e| NotRead::failed(id, "whether it starts at a relation", e))?
        {
            return Ok(None);
        }
        Ok(Some(StoredRelation {
            id: id.to_base64(),
            kind: kind.to_string(),
            from: from.to_base64(),
            to: value_of(id, "what it ends at", view.to_id())?.to_base64(),
            status: value_of(id, "the status", view.status())?.to_string(),
            version,
        }))
    }

    /// The relation as the search index is handed it.
    pub(crate) fn versioned(&self) -> VersionedRelation<'_> {
        VersionedRelation {
            id: &self.id,
            kind: &self.kind,
            from: &self.from,
            to: &self.to,
            status: &self.status,
            version: &self.version,
        }
    }
}

#[cfg(test)]
mod tests;
