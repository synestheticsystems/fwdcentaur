//! How long to wait before something that failed is tried again.

use std::time::{Duration, Instant};

/// The pause of one thing that can fail. It doubles with each failure up to the longest, and is the shortest again
/// after a success. It is asked and never slept through: whoever keeps several sleeps until the first ends, and can
/// be woken before.
#[derive(Debug)]
pub(in crate::services::search) struct Pause {
    shortest: Duration,
    longest: Duration,
    /// How long the next one is.
    next: Duration,
    /// When the present one ends, and none where nothing has failed since the last success.
    ends: Option<Instant>,
}

impl Pause {
    pub(in crate::services::search) fn between(shortest: Duration, longest: Duration) -> Pause {
        Pause { shortest, longest, next: shortest, ends: None }
    }

    /// It failed at `now`, and is not tried again before the pause that begins here is over.
    pub(in crate::services::search) fn failed(&mut self, now: Instant) {
        self.ends = Some(now + self.next);
        self.next = (self.next * 2).min(self.longest);
    }

    pub(in crate::services::search) fn succeeded(&mut self) {
        *self = Pause::between(self.shortest, self.longest);
    }

    /// Whether it can be tried at `now`.
    pub(in crate::services::search) fn is_over(&self, now: Instant) -> bool {
        self.ends.is_none_or(|ends| ends <= now)
    }

    /// When it can be tried again, and none where it can be tried at any time.
    pub(in crate::services::search) fn ends(&self) -> Option<Instant> {
        self.ends
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn a_pause_doubles_with_each_failure_up_to_the_longest_and_a_success_brings_back_the_shortest() {
        let began = Instant::now();
        let mut pause = Pause::between(SECOND, 5 * SECOND);
        assert!(pause.is_over(began) && pause.ends().is_none(), "nothing has failed");
        for seconds in [1, 2, 4, 5, 5] {
            pause.failed(began);
            let ends = began + seconds * SECOND;
            assert_eq!(pause.ends(), Some(ends));
            assert!(!pause.is_over(ends - Duration::from_millis(1)) && pause.is_over(ends), "{seconds} s");
        }
        pause.succeeded();
        assert!(pause.is_over(began) && pause.ends().is_none(), "what succeeded can be done at any time");
        pause.failed(began);
        assert_eq!(pause.ends(), Some(began + SECOND));
    }
}
