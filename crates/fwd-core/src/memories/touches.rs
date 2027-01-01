//! That a memory bore on an agent's work: a `touched_by` relation from the memory to the principal,
//! made with who, when, in which scope and what for, and never ended. An agent says so on purpose;
//! no read, list or print of a memory touches it, since being shown is no use. A touch is joined to
//! the work its words name as a message is to what its text names, so that it can be found from that
//! work. The attachments of the memory in the toucher's session keep when it was last used there, so
//! that a reader of what a session has attached reads no touch.

use super::attachments::attachments;
use super::several::{each_once, in_each_project, Act};
use super::{refuse_ended, relation_to_maker, Actor, PlacedMemory, RelationNotRead};
use crate::file_mention;
use crate::messages::{self, MessageParts};
use crate::model::{stored_json, PlacementView, RelationKind, RelationView};
use crate::ops::{self, Kind, MessageContext, NamesNothing, WRITTEN_IN_KEY};
use crate::project_graph::{Followed, ProjectGraph, ProjectTransaction};
use crate::references::{self, Found, Named, Written};
use crate::rules::short_id;
use ankurah::component::Mutable;
use ankurah::property::{PropertyAccessError, PropertyError};
use ankurah::EntityId;
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::cmp::Reverse;
use std::collections::BTreeSet;

/// The key in a touch's `via` that holds the ids of the tasks, questions and intentions its words
/// name, whole, each once and in the order named.
pub const BEARS_ON_KEY: &str = "bears_on";

/// An hour in milliseconds.
const HOUR: i64 = 3_600_000;

/// Whether a touch made at `touched` covers one at `now`, both in milliseconds since the epoch:
/// in the same hour of the clock, in UTC. By an hour counted from the touch, a memory used just
/// before an hour's end and again after it would show no use in the second hour.
fn covers(touched: i64, now: i64) -> bool {
    touched.div_euclid(HOUR) == now.div_euclid(HOUR)
}

/// What a memory is touched for.
#[derive(Debug, Clone, Copy)]
pub struct Occasion<'a> {
    /// What it bore on; the tasks, questions and intentions among it named in double brackets.
    pub words: &'a str,
    /// The scope the actor works in.
    pub scope: Option<EntityId>,
    /// When, in milliseconds since the epoch.
    pub at: i64,
}

/// What a touch of a memory came to.
#[derive(Debug)]
pub enum Touch {
    /// The touch that was written.
    Written(RelationView),
    /// The actor's last touch of the same hour, which covers this one: nothing was written.
    Covered(RelationView),
}

/// Why the words a memory is touched for are refused: what they name in double brackets ties the
/// memory to the work it bore on, so it has to be work.
#[derive(Debug, thiserror::Error)]
pub enum NotWork {
    #[error("refused: `{typed}` names nothing ({why}); correct it, or put it in backticks to keep it as text")]
    NamesNothing { typed: String, why: NamesNothing },
    #[error("refused: `{typed}` names {what}, and a touch names in double brackets the task, the question or the intention that the memory bore on; put it in backticks to keep it as text")]
    NamesAnother { typed: String, what: String },
    #[error("refused: `{typed}` names a message that cannot be read whole, so whether it asks anything is not known; put it in backticks to keep it as text")]
    MessageNotRead { typed: String },
}

/// Records that each of `memories`, attached to the actor or not, bore on the actor's work, on
/// `occasion`: what came of each, each once. One touch is kept for each memory, agent and hour of
/// the clock, by any of the agent's principals, and another where the words name work that no touch
/// of that hour names, so that each piece of work keeps its tie. All of the memories or none, within
/// a project ([`in_each_project`]), every refusal found before anything is written.
pub async fn touch(
    graph: &ProjectGraph,
    actor: &Actor,
    memories: &[PlacedMemory],
    occasion: Occasion<'_>,
) -> Result<Vec<Touch>> {
    actor.refuse_person("a memory is attached to an agent's session, and a touch says that it bore on that agent's work, so a person touches none yet")?;
    let words = occasion.words.trim();
    if words.is_empty() {
        bail!("a touch says what the memory bore on: --for cannot be blank");
    }
    let (note, work) = read_words(graph, words).await?;
    // Each with the memory's place among those given.
    let (mut came_of, mut places, mut touching) = (Vec::new(), Vec::new(), Vec::new());
    for (place, memory) in each_once(memories).into_iter().enumerate() {
        refuse_ended(graph, &memory.0, "not touched").await?;
        // Whose each touch is is read before anything else of it, as of an attachment (`attachments`).
        let of_the_hour =
            |r: &RelationView| Ok(actor.principals().contains(&r.to_id()?) && covers(r.created()?, occasion.at));
        if let Some(last) = covering(touches_that(graph, memory.0.id(), of_the_hour).await?, &work)? {
            came_of.push((place, Touch::Covered(last)));
            continue;
        }
        // Those a touch written now dates: every attachment that stands in the toucher's own session, but
        // for one used later still, since of two agents that touch at once the first to begin may write last.
        let mut dated = Vec::new();
        for r in attachments(graph, memory.0.id(), actor.session_or_self()).await? {
            let last_used = r.last_used().map_err(|unread| RelationNotRead::new(&r, unread))?;
            if last_used.is_none_or(|last| last < occasion.at) {
                dated.push(r);
            }
        }
        places.push(place);
        touching.push((memory, Touching { dated, by: actor.me, occasion, note: &note, work: &work }));
    }
    // A touch that another covers is no act: no project's transaction is opened for it, and no error says
    // that it was done.
    let written = in_each_project(graph, touching, "touched").await?.into_iter().map(Touch::Written);
    came_of.extend(places.into_iter().zip(written));
    came_of.sort_by_key(|(place, _)| *place);
    Ok(came_of.into_iter().map(|(_, touch)| touch).collect())
}

/// A touch of one memory by `by`.
struct Touching<'a> {
    /// The attachments it dates.
    dated: Vec<RelationView>,
    by: EntityId,
    occasion: Occasion<'a>,
    /// The words of the occasion as a touch keeps them, and the work they name ([`read_words`]).
    note: &'a str,
    work: &'a [EntityId],
}

impl Act for Touching<'_> {
    type Written = RelationView;

    async fn write(self, trx: &ProjectTransaction, (placement, _): &PlacedMemory) -> Result<RelationView> {
        let at = self.occasion.at;
        let mut touched = relation_to_maker(trx, self.by, RelationKind::TouchedBy, placement.id());
        touched.created = at;
        touched.note = Some(self.note.to_string());
        let mut via: Value = touched.via.into();
        if let Some(scope) = self.occasion.scope {
            via[WRITTEN_IN_KEY] = json!(scope.to_base64());
        }
        if !self.work.is_empty() {
            via[BEARS_ON_KEY] = json!(self.work.iter().map(EntityId::to_base64).collect::<Vec<_>>());
        }
        touched.via = stored_json(via);
        // Read through the transaction, the view follows the relation once it is committed.
        let written: RelationView = trx.create(&touched).await?.read()?;
        messages::write_mentions_of_new(trx, self.by, written.id(), self.work, at).await?;
        for r in &self.dated {
            trx.edit(r)?.last_used()?.set(&Some(at))?;
        }
        Ok(written)
    }
}

/// The touch that covers one the actor would make for `work`, among `touches`, the actor's of that hour,
/// the last made first: the last of them, where between them they name all of `work`. What an answer
/// gives of it is read here, before anything is written.
fn covering(touches: Vec<RelationView>, work: &[EntityId]) -> Result<Option<RelationView>, RelationNotRead> {
    let mut named = BTreeSet::new();
    for r in &touches {
        named.extend(bears_on(r)?);
    }
    let Some(last) = touches.into_iter().next().filter(|_| work.iter().all(|id| named.contains(id))) else {
        return Ok(None);
    };
    last.note().map_err(|unread| RelationNotRead::new(&last, unread))?;
    Ok(Some(last))
}

/// The ids of the work the touch `touch` bears on, as its `via` keeps them; none where it names none.
/// Anything else under the key than a list of ids is an error, and never a touch that names less.
pub fn bears_on(touch: &RelationView) -> Result<Vec<EntityId>, RelationNotRead> {
    work_kept(touch).map_err(|unread| RelationNotRead::new(touch, unread))
}

/// What [`bears_on`] reads.
fn work_kept(touch: &RelationView) -> Result<Vec<EntityId>, PropertyAccessError> {
    let via: Value = touch.via()?.into();
    let Some(kept) = via.get(BEARS_ON_KEY) else { return Ok(Vec::new()) };
    let unread = || PropertyError::InvalidValue { value: kept.to_string(), ty: "the work a touch bears on".into() };
    let ids = kept.as_array().ok_or_else(unread)?;
    let id_of = |id: &Value| id.as_str().and_then(|id| id.parse().ok()).ok_or_else(unread);
    Ok(ids.iter().map(id_of).collect::<Result<_, _>>()?)
}

/// What a touch of the memory `memory` is called on the command line where a record names it, such as the
/// mention that joins it to the work it bore on: by the start of the memory's id, which `fwd memory show`
/// takes. The session's view, which shows no id, calls it a touch of a memory (`session_view::text::cited`).
pub(crate) fn touch_named(memory: EntityId) -> String {
    format!("a touch of the memory {}", short_id(&memory))
}

/// `words` as a touch keeps them, each thing they name in double brackets by its whole id, as a
/// message's text does, and the ids of what they name, each once and in order. Refused where one
/// names nothing, what is no task, question or intention, or a message that cannot be read ([`NotWork`]).
async fn read_words(graph: &ProjectGraph, words: &str) -> Result<(String, Vec<EntityId>)> {
    let found: Vec<Found> =
        references::find(words).into_iter().filter(|f| matches!(f.written, Written::Bracketed(_))).collect();
    let (mut named, mut work) = (Vec::with_capacity(found.len()), Vec::new());
    for f in &found {
        let id = work_named(graph, &f.written).await?;
        named.push(Named::entity(id));
        if !work.contains(&id) {
            work.push(id);
        }
    }
    Ok((references::rewrite(words, &found, &named), work))
}

/// The task, the question or the intention that `written` names. That it names nothing is said only
/// where it does ([`NamesNothing`]): a start several ids share, and a read that failed, reach the
/// caller as they are.
async fn work_named(graph: &ProjectGraph, written: &Written) -> Result<EntityId> {
    let typed = written.as_typed();
    if matches!(written, Written::Bracketed(inner) if file_mention::read(inner).is_some()) {
        return Err(NotWork::NamesAnother { typed, what: "a file".into() }.into());
    }
    let id = match ops::resolve_reference(graph, written).await {
        Ok(id) => id,
        Err(refused) => {
            return Err(match refused.downcast::<NamesNothing>() {
                Ok(why) => NotWork::NamesNothing { typed, why }.into(),
                Err(other) => other,
            })
        }
    };
    let what = match ops::kind_of(graph, id).await? {
        Some(Kind::Task | Kind::Intention) => return Ok(id),
        Some(Kind::Message) => {
            // Found by the parts that name it, and not whole: whether it asks was never read.
            let Followed::Held { found, .. } = graph.follow::<(PlacementView, MessageParts)>(id).await? else {
                return Err(NotWork::MessageNotRead { typed }.into());
            };
            if MessageContext::from_view(&found)?.asks_someone() {
                return Ok(id);
            }
            "a message that asks nothing".to_string()
        }
        Some(other) => ops::one(other),
        None => return Err(NotWork::NamesNothing { typed, why: NamesNothing::Id }.into()),
    };
    Err(NotWork::NamesAnother { typed, what }.into())
}

/// Every touch of the memory `memory`, the last made first, and of two made at once the lesser id first.
/// One that does not say who made it, when or what for refuses them all ([`RelationNotRead`]).
pub async fn touches(graph: &ProjectGraph, memory: EntityId) -> Result<Vec<RelationView>> {
    touches_that(graph, memory, |r| {
        r.to_id()?;
        r.note()?;
        Ok(true)
    })
    .await
}

/// The touches of the memory `memory` that `counts` takes, in the order of [`touches`].
async fn touches_that(
    graph: &ProjectGraph,
    memory: EntityId,
    counts: impl Fn(&RelationView) -> Result<bool, PropertyAccessError>,
) -> Result<Vec<RelationView>> {
    let mut made = Vec::new();
    let at = |r: &RelationView| Ok(if counts(r)? { Some(r.created()?) } else { None });
    for r in graph.relations_from(memory, Some(RelationKind::TouchedBy)).await? {
        if let Some(at) = at(&r).map_err(|unread| RelationNotRead::new(&r, unread))? {
            made.push((at, r));
        }
    }
    made.sort_by_key(|(at, r)| (Reverse(*at), r.id()));
    Ok(made.into_iter().map(|(_, r)| r).collect())
}

#[cfg(test)]
mod tests {
    use super::covers;

    #[test]
    fn a_touch_covers_another_of_the_same_hour_of_the_clock_and_of_no_other() {
        // 2023-11-14 22:00 UTC.
        let ten = 1_699_999_200_000;
        let minutes = |m: i64| ten + m * 60_000;
        assert!(covers(ten, ten) && covers(ten, minutes(60) - 1) && covers(minutes(59), ten));
        assert!(!covers(minutes(50), minutes(70)), "twenty minutes apart, in two hours");
        assert!(!covers(minutes(60), minutes(59)) && !covers(ten, minutes(24 * 60)));
    }
}
