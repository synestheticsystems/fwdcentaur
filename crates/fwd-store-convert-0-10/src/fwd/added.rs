//! What the conversion makes that no old event made: a former id for each record that can have been cited, a
//! comment for each hold with the status that a hold is now, and the definition of the mark that those
//! comments carry, where the old catalog has none.
//!
//! What each holds is written down here and read from no old record. A nonce is a hash of what the event is
//! about, and a time is one of the old store's, so that a second run on the same store makes the same events.
//!
//! [`refused`] and [`make`] are also called from outside this crate, by a conversion of a store that another
//! build wrote, which is kept outside this repository.

mod former_ids;
mod holds;
mod mark;
mod places;

use sha2::{Digest, Sha256};

use self::mark::Mark;
use self::places::Places;
use super::former::holds::Holds;
use super::former::kinds::Kinds;
use super::former::own::Own;
use crate::carry::added::Added;
use crate::carry::change::WriteError;
use crate::carry::translation::Translation;

pub use places::refused;

/// Makes all of it for a store that [`refused`] says nothing of. Everything but a hold's comment, which has the
/// time of the hold, bears `time`.
pub fn make(
    own: &Own,
    kinds: &Kinds,
    holds: &Holds,
    translation: &Translation,
    time: u64,
) -> Result<Added, WriteError> {
    let places = Places { own: *own, translation };
    let mark = Mark::of(&places, time)?;
    Ok(Added {
        on_carried: holds::statuses(&places, holds, time)?,
        in_order: holds::comments(&places, &mark, kinds, holds)?,
        in_any_order: former_ids::former_ids(&places, kinds, time)?,
        definitions: mark.definitions,
    })
}

/// The nonce of an event that is made. `of` is what sort of event it is, and `about` tells it from the others
/// of its sort.
fn nonce(of: &str, about: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"fwd-store-convert-0-10\0");
    hash.update(of);
    hash.update(b"\0");
    hash.update(about);
    hash.finalize().into()
}

#[cfg(test)]
mod tests;
