//! What a search may bring forward: the kinds of record there are to find, where a search looks, and
//! a record that was brought forward.

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

/// The six kinds of record that are searched, by fwd's words for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchedKind {
    Task,
    Decision,
    /// A message that asks someone.
    Question,
    /// Any other message: a comment, or an answer in a question's thread.
    Comment,
    Intention,
    Scope,
}

impl SearchedKind {
    /// Every kind that is searched.
    pub const ALL: [SearchedKind; 6] = [
        SearchedKind::Task,
        SearchedKind::Decision,
        SearchedKind::Question,
        SearchedKind::Comment,
        SearchedKind::Intention,
        SearchedKind::Scope,
    ];

    /// fwd's word for the kind, which the search index holds and a search prints.
    pub fn word(self) -> &'static str {
        match self {
            SearchedKind::Task => "task",
            SearchedKind::Decision => "decision",
            SearchedKind::Question => "question",
            SearchedKind::Comment => "comment",
            SearchedKind::Intention => "intention",
            SearchedKind::Scope => "scope",
        }
    }

    /// The kind fwd calls `word`, and none for a word that is no kind that is searched.
    pub fn of_word(word: &str) -> Option<SearchedKind> {
        SearchedKind::ALL.into_iter().find(|kind| kind.word() == word)
    }
}

/// By its word, so that there is one list of the words.
impl Serialize for SearchedKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.word())
    }
}

impl<'de> Deserialize<'de> for SearchedKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<SearchedKind, D::Error> {
        let word = String::deserialize(deserializer)?;
        SearchedKind::of_word(&word)
            .ok_or_else(|| de::Error::custom("a word for a kind of record names none that is searched"))
    }
}

/// Where a search looks: the records of the project it is asked from, or every project's when
/// its caller widens it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchReach<'a> {
    project: &'a str,
    every_project: bool,
}

impl<'a> SearchReach<'a> {
    /// The reach of a search asked from `project`: that project's records.
    pub fn of(project: &'a str) -> SearchReach<'a> {
        SearchReach { project, every_project: false }
    }

    /// The same search, widened to every project's records.
    pub fn widened(self) -> SearchReach<'a> {
        SearchReach { every_project: true, ..self }
    }

    /// The project the search is asked from, however wide its reach: a decision's number is one of
    /// that project.
    pub fn asked_from(&self) -> &'a str {
        self.project
    }

    /// The one project whose records are in reach, and none when every project's are.
    pub fn only_project(&self) -> Option<&'a str> {
        (!self.every_project).then_some(self.project)
    }

    /// Whether the records of `project` are in reach.
    pub fn holds(&self, project: &str) -> bool {
        self.every_project || self.project == project
    }
}

/// A record brought forward, and where it stands in the list that brought it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The record's id.
    pub record: String,
    /// Its rank in the list, the best being 1.
    pub rank: u32,
}

/// How many candidates one list may hold at the most, and how many it holds for a caller that asks for no
/// other number. It reaches well past the lines that a search prints, and a vector index that was asked for
/// more would have to walk further.
pub const MOST_CANDIDATES: u32 = 50;

/// What a list of candidates may hold: records in reach, of the kinds asked for, and so many at
/// the most.
#[derive(Debug, Clone, Copy)]
pub struct CandidateBounds<'a> {
    pub reach: SearchReach<'a>,
    pub kinds: &'a [SearchedKind],
    /// From 1 to [`MOST_CANDIDATES`].
    pub at_most: u32,
}

impl<'a> CandidateBounds<'a> {
    /// The bounds of a search in `reach` whose caller asks for nothing else: every kind of record,
    /// and as many as a list may hold.
    pub fn of(reach: SearchReach<'a>) -> CandidateBounds<'a> {
        CandidateBounds { reach, kinds: &SearchedKind::ALL, at_most: MOST_CANDIDATES }
    }

    /// Whether a record of `kind` that belongs to `project` may be a candidate.
    pub fn admit(&self, kind: SearchedKind, project: &str) -> bool {
        self.reach.holds(project) && self.kinds.contains(&kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_written_and_read_by_its_word_and_another_word_is_refused_without_being_quoted() {
        for kind in SearchedKind::ALL {
            let written = serde_json::to_string(&kind).unwrap();
            assert_eq!(written, format!("\"{}\"", kind.word()));
            assert_eq!(serde_json::from_str::<SearchedKind>(&written).unwrap(), kind);
        }
        for no_kind in ["\"Task\"", "\"ledger\""] {
            let error = serde_json::from_str::<SearchedKind>(no_kind).unwrap_err().to_string();
            assert!(!error.contains("Task") && !error.contains("ledger"), "{error}");
        }
    }

    #[test]
    fn bounds_admit_a_record_in_reach_of_a_kind_that_is_asked_for() {
        let here = SearchReach::of("project-a");
        let kinds = &[SearchedKind::Task, SearchedKind::Scope];
        for (reach, there) in [(here, false), (here.widened(), true)] {
            let bounds = CandidateBounds { kinds, ..CandidateBounds::of(reach) };
            for (kind, is_asked_for) in [(SearchedKind::Task, true), (SearchedKind::Decision, false)] {
                assert_eq!(bounds.admit(kind, "project-a"), is_asked_for);
                assert_eq!(bounds.admit(kind, "project-b"), is_asked_for && there);
            }
        }
    }
}
