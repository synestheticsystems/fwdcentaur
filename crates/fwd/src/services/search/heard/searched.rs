//! The standing queries whose records are searched, and a record or a relation as one of them gives it.

use ankurah::EntityId;
use std::fmt;

/// A standing query whose records are searched (`crate::services::standing_queries`). There is none for principals,
/// of which the search index holds no row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::services::search) enum SearchedQuery {
    Messages,
    Tasks,
    Relations,
    Decisions,
    Scopes,
    Intentions,
}

impl SearchedQuery {
    pub(in crate::services::search) const ALL: [SearchedQuery; 6] = [
        SearchedQuery::Messages,
        SearchedQuery::Tasks,
        SearchedQuery::Relations,
        SearchedQuery::Decisions,
        SearchedQuery::Scopes,
        SearchedQuery::Intentions,
    ];
}

/// One of the queries that are there for search alone, without which the daemon starts where it must
/// (`crate::services::standing_queries`). Every other holds its rows in any daemon that runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::services::search) enum OwnQuery {
    Scopes,
    Intentions,
}

impl OwnQuery {
    pub(in crate::services::search) const ALL: [OwnQuery; 2] = [OwnQuery::Scopes, OwnQuery::Intentions];
}

impl From<OwnQuery> for SearchedQuery {
    fn from(own: OwnQuery) -> SearchedQuery {
        match own {
            OwnQuery::Scopes => SearchedQuery::Scopes,
            OwnQuery::Intentions => SearchedQuery::Intentions,
        }
    }
}

/// By what its records are called.
impl fmt::Display for SearchedQuery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SearchedQuery::Messages => "messages",
            SearchedQuery::Tasks => "tasks",
            SearchedQuery::Relations => "relations",
            SearchedQuery::Decisions => "decisions",
            SearchedQuery::Scopes => "scopes",
            SearchedQuery::Intentions => "intentions",
        })
    }
}

/// A record or a relation, by its id and by the query that gave it. The query is needed to read it, since an id
/// does not say of what kind its record is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::services::search) struct SearchedId {
    pub(in crate::services::search) of: SearchedQuery,
    pub(in crate::services::search) id: EntityId,
}
