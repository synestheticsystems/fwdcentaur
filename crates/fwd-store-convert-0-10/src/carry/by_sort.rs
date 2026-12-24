//! Printing what was found wrong with a store.

use std::fmt::{self, Display};

/// One line for each sort of `found`, with the first met and how many more there are: a store can have
/// one for every event it holds. A line begins a new one but for the first.
pub(super) fn write_by_sort<T: Display>(
    f: &mut fmt::Formatter<'_>,
    found: &[T],
    of_one_sort: impl Fn(&T, &T) -> bool,
) -> fmt::Result {
    let mut sorts: Vec<(&T, usize)> = Vec::new();
    for one in found {
        match sorts.iter_mut().find(|(first, _)| of_one_sort(first, one)) {
            Some((_, met)) => *met += 1,
            None => sorts.push((one, 1)),
        }
    }
    for (i, (first, met)) in sorts.into_iter().enumerate() {
        let line_end = if i == 0 { "" } else { "\n" };
        match met {
            1 => write!(f, "{line_end}  {first}")?,
            _ => write!(f, "{line_end}  {first}, and {} more such", met - 1)?,
        }
    }
    Ok(())
}
