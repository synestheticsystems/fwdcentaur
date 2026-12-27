//! What becomes of the files of the projects' checkouts, in words and numbers for a person.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::PathBuf;

use crate::fwd::former::checkouts::Checkouts;

pub fn text(checkouts: &BTreeMap<PathBuf, Checkouts>) -> String {
    let mut text = String::from(
        "\nids in the file of checkouts of each project: of records, each written anew; of nothing in the store, each left:\n",
    );
    for (file, Checkouts { ids_of_records, ids_of_nothing, .. }) in checkouts {
        writeln!(text, "{ids_of_records:>8} {:>8}  {}", ids_of_nothing.len(), file.display())
            .expect("a string takes whatever is written to it");
        text.extend(ids_of_nothing.iter().map(|id| format!("  {id}\n")));
    }
    text
}
