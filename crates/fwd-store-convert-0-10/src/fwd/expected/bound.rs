//! How many records of a kind there may be. Ankurah reads what a selection finds in one statement with one
//! bound value for each record, and SQLite binds no more than 32,766: a read that finds more fails. The
//! bound here is lower, since a store grows from the day it is converted.

use std::collections::BTreeMap;

use crate::fwd::former::kinds::Kind;
use crate::fwd::refusal::Refusal;

pub const MOST: usize = 30_000;

/// The kinds of which fwd's daemon reads every record of every project before it serves.
pub const READ_OVER_ALL_PROJECTS: [Kind; 5] =
    [Kind::Message, Kind::Task, Kind::Relation, Kind::Decision, Kind::Principal];

/// The refusals of a store with `counts` records of each kind in each project.
pub fn passed(counts: &BTreeMap<(Kind, String), usize>) -> Vec<Refusal> {
    let in_a_project = counts.iter().filter(|(_, count)| **count > MOST).map(|((kind, project), count)| {
        Refusal::TooManyInAProject { kind: *kind, project: project.clone(), count: *count }
    });
    let in_all = READ_OVER_ALL_PROJECTS.into_iter().map(|kind| (kind, over_all_projects(counts, kind)));
    let in_all = in_all.filter(|(_, count)| *count > MOST).map(|(kind, count)| Refusal::TooManyInAll { kind, count });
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

    #[test]
    fn a_kind_may_have_30_000_records_in_a_project_and_no_more() {
        assert!(passed(&counts(&[(Kind::FormerId, "a", 30_000), (Kind::FormerId, "b", 30_000)])).is_empty());
        let refused = passed(&counts(&[(Kind::FormerId, "a", 30_001), (Kind::Scope, "a", 1)]));
        let [Refusal::TooManyInAProject { kind: Kind::FormerId, project, count: 30_001 }] = refused.as_slice() else {
            panic!("{refused:?}")
        };
        assert_eq!(project, "a");
    }

    #[test]
    fn a_kind_that_the_daemon_reads_over_all_projects_may_have_30_000_in_all_of_them_together() {
        for kind in READ_OVER_ALL_PROJECTS {
            assert!(passed(&counts(&[(kind, "a", 20_000), (kind, "b", 10_000)])).is_empty());
            let refused = passed(&counts(&[(kind, "a", 20_000), (kind, "b", 10_001)]));
            let [Refusal::TooManyInAll { kind: of, count: 30_001 }] = refused.as_slice() else { panic!("{refused:?}") };
            assert_eq!(*of, kind);
        }
    }
}
