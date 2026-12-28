//! What is a run's own and not its folder's.

use std::fmt;
use std::mem;
use std::time::{Duration, Instant};

/// The programs and the stores of a run by their SHA-256, and how long each of its steps took.
#[derive(Debug)]
pub struct Run {
    files: Vec<(String, String)>,
    steps: Vec<(&'static str, Duration)>,
    since: Instant,
}

impl Run {
    pub fn begin() -> Self {
        Self { files: Vec::new(), steps: Vec::new(), since: Instant::now() }
    }

    pub fn used(&mut self, what: impl Into<String>, sha256: &str) {
        self.files.push((what.into(), sha256.to_owned()));
    }

    /// Says that the step `what` ends now, which began when the one before it ended.
    pub fn did(&mut self, what: &'static str) {
        let began = mem::replace(&mut self.since, Instant::now());
        self.steps.push((what, self.since - began));
    }
}

impl fmt::Display for Run {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "the SHA-256 of each program and of each store:")?;
        for (what, sha256) in &self.files {
            writeln!(f, "{sha256}  {what}")?;
        }
        writeln!(f, "\nhow long each step took, in seconds:")?;
        for (what, took) in &self.steps {
            writeln!(f, "{:>8.1}  {what}", took.as_secs_f64())?;
        }
        Ok(())
    }
}
