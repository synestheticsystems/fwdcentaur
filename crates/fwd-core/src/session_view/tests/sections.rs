//! The sections of what the session's principals hold: which stand and in what order, which record
//! stands in each, what its row says, when it holds more than it should, and what the pane's
//! document leaves out of it.

mod agents;
mod lists;
mod pane;
mod questions;
mod retired;
mod tasks;
mod threshold;

use super::*;
