//! What a search may bring forward: the kinds of record there are to find, where a search looks, and
//! a record that was brought forward.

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

/// What a list of candidates may hold: records in reach, of the kinds asked for, and so many at
/// the most.
#[derive(Debug, Clone, Copy)]
pub struct CandidateBounds<'a> {
    pub reach: SearchReach<'a>,
    pub kinds: &'a [SearchedKind],
    pub at_most: u32,
}

impl<'a> CandidateBounds<'a> {
    /// The bounds of a search in `reach` whose caller asks for nothing else: every kind of record,
    /// and fifty at the most.
    pub fn of(reach: SearchReach<'a>) -> CandidateBounds<'a> {
        CandidateBounds { reach, kinds: &SearchedKind::ALL, at_most: 50 }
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
