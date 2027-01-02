//! Which records the lean brought nearer, by where the two lists have them.

use fwd_core::search_contract::bounds::Candidate;
use std::collections::{HashMap, HashSet};

/// Which records of the list `leaning` the lean brought nearer: those that rank better in it than in
/// `plain`. What was `left_out` of `leaning` is not counted in `plain`, or every record below one of those
/// would gain a rank whatever the lean did. One that `plain` does not hold stands beyond its end, no one
/// knows how far.
pub(super) fn brought_nearer(
    plain: &[Candidate],
    leaning: &[Candidate],
    left_out: &HashSet<String>,
) -> HashSet<String> {
    let may_be_in_both = plain.iter().map(|candidate| candidate.record.as_str()).filter(|id| !left_out.contains(*id));
    let ranks: HashMap<&str, u32> = may_be_in_both.zip(1..).collect();
    let rank_of = |record: &str| ranks.get(record).copied().unwrap_or(ranks.len() as u32 + 1);
    let nearer = leaning.iter().filter(|candidate| candidate.rank < rank_of(&candidate.record));
    nearer.map(|candidate| candidate.record.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_is_brought_nearer_when_it_ranks_better_among_what_both_lists_may_hold() {
        let list = crate::search::made_up::ranked;
        let nearer = |plain: &[&str], leaning: &[&str], left_out: &[&str]| -> Vec<String> {
            let left_out = left_out.iter().map(|record| record.to_string()).collect();
            let mut nearer: Vec<String> = brought_nearer(&list(plain), &list(leaning), &left_out).into_iter().collect();
            nearer.sort();
            nearer
        };
        assert_eq!(nearer(&["a", "b", "c"], &["b", "a", "c"], &[]), ["b"]);
        assert_eq!(nearer(&["mine", "a", "b"], &["a", "b"], &["mine"]), [""; 0], "each only takes the place of mine");
        assert_eq!(nearer(&["mine", "a", "b"], &["b", "a"], &["mine"]), ["b"]);
        assert_eq!(nearer(&["a", "b"], &["new", "a"], &[]), ["new"]);
        assert_eq!(nearer(&["mine", "a"], &["a", "new"], &["mine"]), [""; 0], "it may have stood right behind a");
    }
}
