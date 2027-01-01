//! A row whose text the page says elsewhere, as a closed ruling's panel gives the reason of its closing move
//! above the comments: the row keeps its place, its author and its controls, and says only what it is, so
//! that the text is read once.

use ankurah::EntityId;

/// The row whose text the page says elsewhere, and what it says instead (`thread::Hooks::retold`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retold {
    /// The row's entity.
    pub id: EntityId,
    /// What the row says in place of its text.
    pub says: String,
}

impl Retold {
    /// What the row of `id` says in place of its text; none for any other row than this one.
    pub fn in_row(&self, id: EntityId) -> Option<String> {
        (self.id == id).then(|| self.says.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_row_it_names_says_something_in_place_of_its_text() {
        let [closing, remark] = [1, 2].map(|n| EntityId::from_bytes([n; 32]));
        let retold = Retold { id: closing, says: "superseded this decision".into() };
        assert_eq!(retold.in_row(closing).as_deref(), Some("superseded this decision"));
        assert_eq!(retold.in_row(remark), None);
    }
}
