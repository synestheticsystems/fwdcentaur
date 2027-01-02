//! How fresh a row of the view is, in three steps, by its age in the session's active hours (D288, "A
//! row on the Current Session page shows how fresh it is, by a small age and a subtle colour, measured in
//! the session's active hours"), so that whatever draws the row can set its age apart by a subtle colour
//! and the person sees at a glance what the session used lately and what it has worked on without. The step
//! is no field of the document: whoever draws a row asks here, with the age the row gives (`Row::age`), and
//! all of them agree. The ages at which one step passes into the next are `fading`'s.

use crate::fading::{FRESH_TO, RECENT_TO};

/// How fresh a row is, by its age in the session's active hours; its words are `fresh`, `recent` and
/// `old`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "snake_case")]
pub enum Freshness {
    Fresh,
    Recent,
    Old,
}

impl Freshness {
    /// How fresh a row is that is `active_hours` of the session old.
    pub fn of_age(active_hours: usize) -> Freshness {
        if active_hours <= FRESH_TO {
            Freshness::Fresh
        } else if active_hours <= RECENT_TO {
            Freshness::Recent
        } else {
            Freshness::Old
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_fresh_up_to_eight_active_hours_recent_up_to_twenty_four_and_old_beyond() {
        let mut steps: Vec<_> = (0..200).map(|age| (age, Freshness::of_age(age).to_string())).collect();
        steps.dedup_by(|(_, next), (_, step)| next == step);
        let begins = |age, step: &str| (age, step.to_string());
        assert_eq!(steps, [begins(0, "fresh"), begins(9, "recent"), begins(25, "old")]);
    }
}
