//! fwd's relation words on the kinds of edge the Commons mints (`ankurah_commons::graph`), in one
//! place: the kind an edge is written as for each word, and the word an edge of a minted kind reads
//! as. A kind is a record every node holds the same, installed with `EdgeKind`'s mint
//! (`crate::durable`), so fwd names it by the id it was minted with and never looks it up by name.

use crate::model::RelationKind;
use ankurah::property::Ref;
use ankurah::EntityId;
use ankurah_commons::graph::EdgeKind;
use strum::IntoEnumIterator;

impl RelationKind {
    /// The minted kind an edge of this word is written as: the kind of the same name. The Commons
    /// mints none for `motivated_by`, so its edges are written as `discovered_from`, which keeps
    /// where the task came from.
    pub fn edge_kind(self) -> Ref<EdgeKind> {
        Ref::new(
            EntityId::from_base64(self.minted()).expect("every minted id here decodes, as this module's tests show"),
        )
    }

    /// The word an edge of the minted kind `kind` reads as: `discovered_from` for one written for
    /// `motivated_by`, and none for a kind fwd has no word for, such as `serves`.
    pub fn of_edge_kind(kind: EntityId) -> Option<RelationKind> {
        let kind = kind.to_base64();
        RelationKind::iter().find(|word| *word != RelationKind::MotivatedBy && word.minted() == kind)
    }

    /// The id of the kind's record, as the Commons' mint states it
    /// (`component/graph/edge_kind.evpack`).
    fn minted(self) -> &'static str {
        match self {
            RelationKind::DependsOn => "wGROWxks7zYMEQvhGYpmxnwr7JT0IjYVeQgEtHEMfu8",
            RelationKind::SubtaskOf => "BBaq6087raEkk8ABMnFv4nExflCD5Yg7ibnZIysLRl0",
            RelationKind::MotivatedBy | RelationKind::DiscoveredFrom => "aCoJ8DpVM_N6qrAh0Kxs2NQM06v9hz6z2VgUfblZUsE",
            RelationKind::RelatesTo => "jYyIs7AGcF6OiJAIfOF-oHG6fj2M5TRtaIphg2-lcX4",
            RelationKind::Supersedes => "DuOw5tlxK7y0-QBlMw6n17MM323yMvDLfL8Ja-J5_Qc",
            RelationKind::Duplicates => "Kls4ElQ1gDnx9edW_W_pn9bLIsNC4wSLUv7KmYRFalQ",
            RelationKind::AnchoredAt => "tXd1151lINeVyH7qkHo2uD_nX1pDvsz1Yn32LWdxzr8",
            RelationKind::AssignedTo => "arOeXcm3Dhy0xPv7TbsL_XviXDtizr4lWcXiT2Mwr4A",
            RelationKind::Concerns => "7mV6n7UwnkKT2PH1AZFRbsE5ykwY8QTqYMzvND-yPd8",
            RelationKind::Cites => "OlzaEJvM9QzAuFLqhCUpIUpgahuByfo1x8PGm5JjoY4",
            RelationKind::WorkedIn => "9I_i63_oKX0M7SFtlHKkoGXqnkZ4ZKjsvgDxupYN64I",
            RelationKind::StepOf => "LhpyYjbGv7n-3mf4dw8SkSAokXH6-amHAR9eq7oQQgg",
            RelationKind::Mention => "-T0XxberxaUe7NjyIKZKpIYkrig5EjVTFsMQZt19V0E",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ankurah::policy::DEFAULT_CONTEXT;
    use ankurah_commons::graph::{EdgeKindView, EDGE_KINDS};
    use ankurah_storage_sqlite::SqliteStorageEngine;

    /// On a node fwd opens, each word's kind is the record of a kind the Commons
    /// lists, named as the word but for `motivated_by`, and an edge of each kind fwd writes for a
    /// word of its own reads as that word again.
    #[tokio::test]
    async fn each_word_is_written_as_a_minted_kind_and_reads_back_as_itself() -> anyhow::Result<()> {
        let node = crate::durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
        let ctx = node.context_async(DEFAULT_CONTEXT).await?;
        for word in RelationKind::iter() {
            let kind: EdgeKindView = ctx.get(*word.edge_kind()).await?;
            let name = kind.name()?;
            assert!(EDGE_KINDS.iter().any(|listed| listed.name == name), "{word} is written as {name}");
            match word {
                RelationKind::MotivatedBy => assert_eq!(name, "discovered_from"),
                _ => {
                    assert_eq!(name, word.to_string());
                    assert_eq!(RelationKind::of_edge_kind(*word.edge_kind()), Some(word));
                }
            }
        }
        let [serves]: [EdgeKindView; 1] = ctx.fetch("name = 'serves'").await?.try_into().expect("minted once");
        assert_eq!(RelationKind::of_edge_kind(serves.id()), None, "a kind fwd has no word for");
        Ok(())
    }
}
