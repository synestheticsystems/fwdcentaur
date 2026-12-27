//! Whose words an intention's description holds. An intention belongs to no one (D229), so it
//! carries no `Attribution`: the words as someone gave them are a quotation, a record of its own
//! beside the intention (`Quotation`, with `Created` for who recorded them and `Attribution` for
//! whose they are when someone else recorded them), placed in the intention's project and joined to
//! it by a `relates_to` relation from the quotation, which becomes `supports` once fwd's relations
//! move to the Commons' edges. Each wording given makes a quotation, so an intention reworded keeps
//! the quotations of its words before, and its latest says whose words it holds now.

use super::{at, principal_ref};
use crate::model::{Placement, PlacementView, RelationKind, RelationStatus};
use crate::ops;
use crate::project_graph::{Followed, ProjectGraph, ProjectTransaction};
use crate::rules;
use ankurah::property::{PropertyAccessError, PropertyError};
use ankurah::EntityId;
use ankurah_commons::records::{Attribution, AttributionView, Created, CreatedView};
use ankurah_commons::text::{Quotation, QuotationView};
use anyhow::Result;
use serde_json::json;

/// The components every quotation carries, which a read takes it by.
pub type Quoted = (QuotationView, CreatedView);

/// Records in `trx` that `words`, an intention's description as given, are `speaker`'s, written
/// down by `by` at `now`: a quotation placed in `trx`'s project, with an `Attribution` naming
/// `speaker` when the words are not those of whoever recorded them, joined to the intention
/// `intention` by an accepted `relates_to` relation that `by` makes. When they were said is known
/// only where `by` gives its own words.
pub(super) async fn quote_given(
    trx: &ProjectTransaction,
    intention: EntityId,
    words: String,
    speaker: EntityId,
    by: EntityId,
    now: i64,
) -> Result<()> {
    let said = (speaker == by).then(|| at(now));
    let quotation = Quotation { text: words, said, source: None };
    let created = Created { created: at(now), by: principal_ref(by) };
    let (made, _, _) = trx.create(&(Placement { project: trx.project() }, quotation, created)).await?;
    // Added before the quotation's id is first asked for, which settles the event that makes it, so
    // that one event carries the quotation whole.
    if speaker != by {
        made.add_components(Attribution { speaker: Some(principal_ref(speaker)) }).await?;
    }
    let quoted = made.id();
    let via = json!({"actor_id": by.to_base64()});
    let ends = (quoted, intention);
    let relation =
        ops::new_relation(trx.project(), by, RelationKind::RelatesTo, ends, RelationStatus::Accepted, via, None, None);
    trx.create(&relation).await?;
    Ok(())
}

/// Whose words a quotation holds: the speaker its `Attribution` names when it carries one, else
/// whoever recorded them (`created`); none when its `Attribution` names no one, the words being
/// someone else's, speaker unknown.
pub fn speaker(
    created: &CreatedView,
    attribution: Option<&AttributionView>,
) -> Result<Option<EntityId>, PropertyAccessError> {
    Ok(match attribution {
        Some(a) => a.speaker()?.map(|r| r.id().map_err(PropertyError::from)).transpose()?,
        None => Some(created.by()?.id().map_err(PropertyError::from)?),
    })
}

/// The records joined to the intention `intention` by its accepted `relates_to` relations,
/// wherever they are: its quotations, and any other record related to it. A reader that follows
/// whose words the intention holds listens to each of them, and to the relations.
pub async fn joined_to(graph: &ProjectGraph, intention: EntityId) -> Result<Vec<EntityId>> {
    let mut joined = Vec::new();
    for r in graph.relations_to(intention, Some(RelationKind::RelatesTo)).await? {
        if rules::holds(RelationKind::RelatesTo, r.status()?) {
            joined.push(r.from_id()?);
        }
    }
    Ok(joined)
}

/// The quotation that says whose words an intention holds, of the records `joined` to it
/// ([`joined_to`]): the one recorded last, by when it was recorded and then by id. None when no
/// quotation supports it: a quotation is optional (D229).
pub async fn quotation_of(graph: &ProjectGraph, joined: &[EntityId]) -> Result<Option<(PlacementView, Quoted)>> {
    let mut latest: Option<((i64, EntityId), (PlacementView, Quoted))> = None;
    for id in joined {
        // Another record related to the intention is not held as a quotation.
        let Followed::Held { found, .. } = graph.follow::<(PlacementView, Quoted)>(*id).await? else { continue };
        let recorded = (found.1 .1.created()?.unix_millis(), found.0.id());
        if latest.as_ref().is_none_or(|(last, _)| recorded > *last) {
            latest = Some((recorded, found));
        }
    }
    Ok(latest.map(|(_, quoted)| quoted))
}

/// Whose words an intention's description holds, as the latest of the quotations among the records
/// `joined` to it says ([`quotation_of`]): the speaker, none when no one knows who, with the
/// quotation's `Created`, which says who recorded the words and when. None when no quotation
/// supports it.
pub async fn whose_words_among(
    graph: &ProjectGraph,
    joined: &[EntityId],
) -> Result<Option<(Option<EntityId>, CreatedView)>> {
    let Some((placement, (_, created))) = quotation_of(graph, joined).await? else { return Ok(None) };
    let attribution = graph.component_of::<AttributionView>(&placement).await?;
    Ok(Some((speaker(&created, attribution.as_ref())?, created)))
}

/// Whose words the intention `intention`'s description holds, as the latest of its quotations says
/// ([`joined_to`], [`whose_words_among`]).
pub async fn whose_words(graph: &ProjectGraph, intention: EntityId) -> Result<Option<(Option<EntityId>, CreatedView)>> {
    whose_words_among(graph, &joined_to(graph, intention).await?).await
}
