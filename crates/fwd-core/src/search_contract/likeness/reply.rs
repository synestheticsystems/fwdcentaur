//! What a search gets: ids in the order of their nearness, and what became of them.

use super::ask::LikenessAsk;
use serde::{Deserialize, Serialize};

/// The records that are nearest to the query of an ask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NearestRecords {
    /// The nearest to the query by itself, the best first. A record's place is its rank, counted from 1.
    #[serde(with = "super::ids")]
    pub plain: Vec<String>,
    /// The nearest to the query as it leans, the best first. Empty when nothing moved it.
    pub leaning: Vec<LeaningRecord>,
    /// What did lean the query, of [`LikenessAsk::lean_toward`]: the most like it first, and by their ids where
    /// two are as like. One that has no vector, or is not like the query at all, is not here. Empty when
    /// nothing moved the query.
    #[serde(with = "super::ids")]
    pub leaned_toward: Vec<String>,
    /// How many records, of every project, wait for a vector of the text they have now, so that likeness cannot
    /// find them by it yet. None while that has not been worked out, which a reply says by null. A reply
    /// that lacks the field is of another build and is refused, where serde's usual rule would read it as none.
    #[serde(deserialize_with = "Option::deserialize")]
    pub waiting: Option<usize>,
    /// How many places of `plain` stayed empty that a record in reach of the ask could have filled. It says
    /// nothing of records out of that reach.
    pub plain_short_by: u32,
    /// The same of `leaning`, and 0 when that list was not asked for.
    pub leaning_short_by: u32,
}

/// A record that is near the query as it leans.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaningRecord {
    /// The record's id.
    #[serde(with = "super::ids")]
    pub record: String,
    /// Which of [`NearestRecords::leaned_toward`] this record is most like, the first of several that it is as
    /// like, and none when it is like none of them. It is told of every record of the list: whoever answers
    /// knows neither which of them the lean brought nearer nor which will be printed.
    #[serde(with = "super::ids")]
    pub nearest_to: Option<String>,
}

/// Why a reply is not taken: it does not fit the ask it was given for. It names the field and quotes nothing of
/// what the field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReplyError {
    #[error(
        "`{list}` holds {holds} records and says that {short_by} places stayed empty, where {at_most} were asked for"
    )]
    MorePlacesThanAsked { list: &'static str, holds: usize, short_by: u32, at_most: u32 },

    #[error("`leaned_toward` holds an id that the ask did not name as one to lean toward")]
    LeanedTowardAnother,

    #[error("a `nearest_to` holds an id that is not among `leaned_toward`")]
    NearestToAnother,
}

impl NearestRecords {
    /// Refuses a reply that does not fit `ask`: a list that is longer than was asked for, by itself or with
    /// the places it says stayed empty, one that leaned the query and was not named, and a record that is
    /// nearest to something that did not lean it.
    pub fn check(&self, ask: &LikenessAsk) -> Result<(), ReplyError> {
        let at_most = ask.at_most;
        for (list, holds, short_by) in
            [("plain", self.plain.len(), self.plain_short_by), ("leaning", self.leaning.len(), self.leaning_short_by)]
        {
            if holds as u64 + u64::from(short_by) > u64::from(at_most) {
                return Err(ReplyError::MorePlacesThanAsked { list, holds, short_by, at_most });
            }
        }
        if !self.leaned_toward.iter().all(|record| ask.lean_toward.contains(record)) {
            return Err(ReplyError::LeanedTowardAnother);
        }
        if !self.leaning.iter().filter_map(|near| near.nearest_to.as_ref()).all(|to| self.leaned_toward.contains(to)) {
            return Err(ReplyError::NearestToAnother);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{a_reply, an_ask, id};
    use super::*;

    /// A list of `count` records that lean toward nothing.
    fn leaning(count: usize) -> Vec<LeaningRecord> {
        vec![LeaningRecord { record: id(1), nearest_to: None }; count]
    }

    #[test]
    fn a_reply_that_fits_its_ask_is_taken() {
        assert_eq!(a_reply().check(&an_ask()), Ok(()));
    }

    #[test]
    fn a_list_and_the_places_it_says_stayed_empty_are_no_more_than_was_asked_for() {
        let ask = LikenessAsk { at_most: 4, ..an_ask() };
        for (holds, short_by, fits) in [(4, 0, true), (5, 0, false), (3, 1, true), (3, 2, false), (0, u32::MAX, false)]
        {
            let plain = NearestRecords { plain: vec![id(1); holds], plain_short_by: short_by, ..a_reply() };
            let leaning = NearestRecords { leaning: leaning(holds), leaning_short_by: short_by, ..a_reply() };
            for (list, reply) in [("plain", plain), ("leaning", leaning)] {
                let refused = ReplyError::MorePlacesThanAsked { list, holds, short_by, at_most: 4 };
                assert_eq!(reply.check(&ask), if fits { Ok(()) } else { Err(refused) }, "{list}");
            }
        }
    }

    #[test]
    fn what_leaned_the_query_was_named_in_the_ask() {
        let mut ask = an_ask();
        ask.lean_toward = vec![id(1), id(2)];
        let reply = |leaned_toward| NearestRecords { leaned_toward, leaning: Vec::new(), ..a_reply() };
        assert_eq!(reply(vec![id(2), id(1)]).check(&ask), Ok(()));
        assert_eq!(reply(vec![id(2), id(3)]).check(&ask), Err(ReplyError::LeanedTowardAnother));
    }

    #[test]
    fn a_record_is_nearest_to_one_that_leaned_the_query_or_to_none() {
        let mut ask = an_ask();
        ask.lean_toward = vec![id(1), id(2)];
        let near = |nearest_to| {
            let leaning = vec![LeaningRecord { record: id(9), nearest_to }];
            NearestRecords { leaned_toward: vec![id(1)], leaning, ..a_reply() }.check(&ask)
        };
        assert_eq!([near(None), near(Some(id(1)))], [Ok(()), Ok(())]);
        assert_eq!(near(Some(id(2))), Err(ReplyError::NearestToAnother), "it was named and did not lean the query");
    }
}
