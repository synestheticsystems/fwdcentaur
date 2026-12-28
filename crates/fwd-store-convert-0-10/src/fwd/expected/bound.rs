//! How many records there may be. Ankurah reads what a selection finds in one statement with one bound value for
//! each record, and SQLite binds no more than 32,766: a read that finds more fails. The bound for the records of
//! a kind is lower, since a store grows from the day it is converted.

use std::collections::BTreeMap;

use crate::fwd::former::kinds::Kind;
use crate::fwd::refusal::Refusal;

pub const MOST: usize = 30_000;

/// What a store is held to.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// The most records of a kind that fwd is to read at once.
    pub of_a_kind: usize,
    /// The most records that one statement can load.
    pub in_a_statement: usize,
}

/// Those of every conversion.
pub const LIMITS: Limits = Limits { of_a_kind: MOST, in_a_statement: 32_766 };

/// The kinds of which fwd's daemon reads every record of every project before it serves.
pub const READ_OVER_ALL_PROJECTS: [Kind; 5] =
    [Kind::Message, Kind::Task, Kind::Relation, Kind::Decision, Kind::Principal];

/// The refusals of a store with `counts` records of each kind in each project, of which fwd is to read no more
/// than `most` at once.
pub fn passed(counts: &BTreeMap<(Kind, String), usize>, most: usize) -> Vec<Refusal> {
    let in_a_project = counts.iter().filter(|(_, count)| **count > most).map(|((kind, project), count)| {
        Refusal::TooManyInAProject { kind: *kind, project: project.clone(), count: *count }
    });
    let in_all = READ_OVER_ALL_PROJECTS.into_iter().map(|kind| (kind, over_all_projects(counts, kind)));
    let in_all = in_all.filter(|(_, count)| *count > most).map(|(kind, count)| Refusal::TooManyInAll { kind, count });
    in_a_project.chain(in_all).collect()
}

pub fn over_all_projects(counts: &BTreeMap<(Kind, String), usize>, kind: Kind) -> usize {
    counts.iter().filter(|((of, _), _)| *of == kind).map(|(_, count)| count).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(counts: &[(Kind, &str, usize)]) -> BTreeMap<(Kind, String), usize> {
        counts.iter().map(|(kind, project, count)| ((*kind, project.to_string()), *count)).collect()
    }

    fn refused(of: &[(Kind, &str, usize)]) -> Vec<Refusal> {
        passed(&counts(of), LIMITS.of_a_kind)
    }

    #[test]
    fn a_kind_may_have_30_000_records_in_a_project_and_no_more() {
        assert!(refused(&[(Kind::FormerId, "a", 30_000), (Kind::FormerId, "b", 30_000)]).is_empty());
        let refused = refused(&[(Kind::FormerId, "a", 30_001), (Kind::Scope, "a", 1)]);
        let [Refusal::TooManyInAProject { kind: Kind::FormerId, project, count: 30_001 }] = refused.as_slice() else {
            panic!("{refused:?}")
        };
        assert_eq!(project, "a");
    }

    #[test]
    fn a_kind_that_the_daemon_reads_over_all_projects_may_have_30_000_in_all_of_them_together() {
        for kind in READ_OVER_ALL_PROJECTS {
            assert!(refused(&[(kind, "a", 20_000), (kind, "b", 10_000)]).is_empty());
            let refused = refused(&[(kind, "a", 20_000), (kind, "b", 10_001)]);
            let [Refusal::TooManyInAll { kind: of, count: 30_001 }] = refused.as_slice() else { panic!("{refused:?}") };
            assert_eq!(*of, kind);
        }
    }
}
