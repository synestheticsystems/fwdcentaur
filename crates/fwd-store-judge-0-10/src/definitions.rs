//! The definitions that the Commons minted: what each one of the old store is in the new, which of
//! them the new catalog must hold, and what each says there.
//!
//! The program that carries a store over goes by the same table of ids, and a wrong line in it would bend the
//! store and the judgement alike. So every line is held against what both catalogs say.

use std::collections::BTreeSet;
use std::fmt;

use crate::store::Id;

mod check;
mod general;
mod moved;
mod projects;
mod table;
mod translation;

pub use check::{check_lines, check_required};
pub use general::GENERAL;
pub use moved::{commons_component, commons_property, moved_properties, own_component, own_property};
pub use projects::Projects;
pub use table::{DefinitionTable, DefinitionTableError, Kind, Line, Road};
pub use translation::Translation;

/// What the Commons' labels begin with in the new catalog.
pub const COMMONS: &str = "org.ankurah.commons.";

/// The label of a component that the new catalog has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Label {
    /// What stands after `COMMONS` in the label of one of the Commons'.
    Commons(&'static str),
    /// The label of one of fwd's own.
    Own(&'static str),
}

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Label::Commons(label) => write!(f, "{COMMONS}{label}"),
            Label::Own(label) => f.write_str(label),
        }
    }
}

/// The label of an intention's component in the old catalog, and the name of its description there.
pub const INTENTION: &str = "cognition.intention";
pub const DESCRIPTION: &str = "description";

/// The new ids that a definition of the Commons' mint can have in the new catalog.
pub fn minted_ids(table: &DefinitionTable) -> BTreeSet<Id> {
    let lines = table.lines().iter().filter(|line| line.kind != Kind::Edge).filter_map(|line| line.new_id);
    lines.chain(GENERAL.iter().flat_map(|component| component.ids())).collect()
}
