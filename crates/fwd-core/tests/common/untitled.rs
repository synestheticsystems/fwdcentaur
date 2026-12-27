//! The Commons' `Title` with no title in it, for the suites that hold what is said of a record whose title
//! does not read: a read by its title finds the record, and the title's getter then fails.

use ankurah::Component;
use serde::{Deserialize, Serialize};

/// A `Title` with its property left out. It is known to a store as the Commons' by the id the Commons
/// minted it with, and by any other a read by `Title` would not find the record at all.
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
#[component(id = "MGhbUXtYtR1tf3lNLmppQYQ3iDyOjbW4JFn_K31AeWo", no_ffi)]
pub struct Title {}
