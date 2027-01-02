//! Something that is tried again when it fails: when, and what the log says of it.

use super::pause::Pause;
use std::fmt::Display;
use std::time::{Duration, Instant};
use tracing::{debug, info, warn};

/// One thing of the worker's that can fail. A failure that lasts is news once, and again when its cause is another,
/// so that it does not fill the log.
pub(in crate::services::search) struct Retried {
    /// What it is, as the log names it.
    what: &'static str,
    pause: Pause,
    /// What was said of the failure that lasts, and none while it does not fail.
    said: Option<String>,
}

impl Retried {
    /// `what`, with the shortest and the longest pause after a failure.
    pub(in crate::services::search) fn new(what: &'static str, (shortest, longest): (Duration, Duration)) -> Retried {
        Retried { what, pause: Pause::between(shortest, longest), said: None }
    }

    /// It failed at `now`, for the cause `why`.
    pub(in crate::services::search) fn failed(&mut self, now: Instant, why: &dyn Display) {
        self.pause.failed(now);
        let why = why.to_string();
        if self.said.as_ref() == Some(&why) {
            debug!("{} failed again: {why}", self.what);
        } else {
            warn!("{} failed, and is tried again: {why}", self.what);
            self.said = Some(why);
        }
    }

    pub(in crate::services::search) fn succeeded(&mut self) {
        self.pause.succeeded();
        if self.said.take().is_some() {
            info!("{} is well again", self.what);
        }
    }

    pub(in crate::services::search) fn pause(&self) -> &Pause {
        &self.pause
    }
}
