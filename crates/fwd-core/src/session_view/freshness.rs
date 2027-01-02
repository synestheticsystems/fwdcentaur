//! How fresh a row of the view is, in three steps, by how long ago it was last touched, so that
//! whatever draws the row can set its age apart by a subtle colour and the person sees at a glance
//! what was touched in the last day, what in the last seven, and what has stood for longer. The
//! document holds no clock reading (two documents are equal when nothing they show changed), so
//! the step is no field of it: whoever draws a row asks here, with the time the row's tag gives,
//! and all of them agree.
//!
//! The measure is the clock. A row's freshness is to be measured in the session's active hours
//! (D288, "A row on the Current Session page shows how fresh it is, by a small age and a subtle
//! colour, measured in the session's active hours"), which the row gives beside that time
//! (`Row::age`): the measure is taken here alone, so that it changes in one place.

use crate::calendar::DAY_MS;

/// How fresh a row is, by how long ago it was last touched; its words are `fresh`, `recent` and
/// `old`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "snake_case")]
pub enum Freshness {
    /// Touched less than a day ago.
    Fresh,
    /// Touched less than seven days ago.
    Recent,
    /// Touched seven days ago or longer.
    Old,
}

impl Freshness {
    /// How fresh a row last touched at `touched`, in milliseconds since the epoch, is now, by this
    /// machine's clock, as `reason::ago` reads an age.
    pub fn since(touched: i64) -> Freshness {
        Freshness::of_age(crate::now_ms() - touched)
    }

    /// How fresh a row last touched `age_ms` milliseconds ago is. A time still to come, as a clock
    /// that runs behind the writer's makes one, is fresh.
    fn of_age(age_ms: i64) -> Freshness {
        match age_ms {
            ..DAY_MS => Freshness::Fresh,
            age if age < 7 * DAY_MS => Freshness::Recent,
            _ => Freshness::Old,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_fresh_for_a_day_recent_for_seven_and_old_from_then_on() {
        let steps = [
            (0, Freshness::Fresh),
            (DAY_MS - 1, Freshness::Fresh),
            (DAY_MS, Freshness::Recent),
            (7 * DAY_MS - 1, Freshness::Recent),
            (7 * DAY_MS, Freshness::Old),
            (400 * DAY_MS, Freshness::Old),
            (-5_000, Freshness::Fresh),
        ];
        for (age, step) in steps {
            assert_eq!(Freshness::of_age(age), step, "touched {age} ms ago");
        }
        let words: Vec<String> =
            [Freshness::Fresh, Freshness::Recent, Freshness::Old].map(|step| step.to_string()).into();
        assert_eq!(words, ["fresh", "recent", "old"]);
    }

    #[test]
    fn a_rows_freshness_is_read_against_this_machines_clock() {
        let now = crate::now_ms();
        assert_eq!(Freshness::since(now), Freshness::Fresh);
        assert_eq!(Freshness::since(now - 3 * DAY_MS), Freshness::Recent);
        assert_eq!(Freshness::since(now - 30 * DAY_MS), Freshness::Old);
    }
}
