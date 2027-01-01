//! How old what a session holds is to it. What a session does not use fades as the session goes on
//! working, and not while it is idle, so the age of a thing is counted in the session's active hours
//! (`crate::active_hours`) and never read off the clock (docs/DECISIONS.md, D288, "A row on the Current
//! Session page shows how fresh it is, by a small age and a subtle colour, measured in the session's active
//! hours"). The rule is here alone and reads nothing: whoever shows an age gives it the hours and the time of
//! the last use.

use crate::calendar::hour_of;
use std::collections::BTreeSet;

/// The age, in active hours, of a thing that a session last used at `last_use`, in milliseconds since the
/// epoch: how many of the session's active hours began after the hour `last_use` falls in. The hour of the
/// use counts 0, whether or not the session's agents were at work in it, and so does all the time until the
/// session's next active hour, however long that is.
///
/// `hours` are the session's active hours from that of `last_use` on, or from an earlier one on
/// (`active_hours::of_session`). The first that counts is the one after the hour of the use, so that from any
/// later one on hours that age the thing may be missing.
pub fn age(last_use: i64, hours: &BTreeSet<i64>) -> usize {
    let used_in = hour_of(last_use);
    hours.iter().rev().take_while(|hour| **hour > used_in).count()
}
