//! What `fwd memory` answers, for people as text (`as_text`) and otherwise as JSON (`as_json`). A memory that
//! is not attached to the agent that reads it says so before anything else, with to whom it is or was,
//! and that it holds where it was learned.

use super::{as_json, as_text};
use crate::nudges::Nudge;
use crate::{made_json, App, Format};
use ankurah::property::PropertyAccessError;
use ankurah::EntityId;
use anyhow::{Context, Result};
use fwd_core::decision_log::date;
use fwd_core::memories::{
    self, Actor, Attached, Attachees, Detached, Made, MemoriesRead, PlacedMemory, RelationNotRead, Standing, Touch,
    Unreadable,
};
use fwd_core::model::{RelationKind, RelationView};
use fwd_core::ops;
use fwd_core::project_graph::{ProjectGraph, Whose};
use fwd_core::rules::short_id;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// What a reader is told of a memory that is not attached to them, whichever way they find it.
pub(super) const GUIDANCE: &str = "it holds where it was learned, so check that it fits before you rely on it";
/// [`GUIDANCE`], said once of a list.
const GUIDANCE_FOR_LIST: &str =
    "A memory that is not attached to you holds where it was learned, so check that it fits before you rely on it.";
/// How many of a memory's touches `show` gives, the last made first.
pub(super) const TOUCHES_SHOWN: usize = 5;

/// The sentence each of several memories is titled with, by its id, for an answer that names it.
pub(super) struct Titles(BTreeMap<EntityId, String>);

impl Titles {
    pub(super) fn read(memories: &[PlacedMemory]) -> Result<Titles, PropertyAccessError> {
        let titled = |(placement, (_, title, ..)): &PlacedMemory| Ok((placement.id(), title.title()?));
        Ok(Titles(memories.iter().map(titled).collect::<Result<_, PropertyAccessError>>()?))
    }

    fn of(&self, memory: EntityId) -> Result<&str> {
        self.0.get(&memory).map(String::as_str).context("an answer about a memory that was not given")
    }
}

/// The names of the principals that an answer may name, by id, as [`ops::handle_of`] gives them.
pub(super) struct Names(BTreeMap<EntityId, String>);

impl Names {
    /// Those of the actor's own principals, by any of which it touched a memory.
    pub(super) async fn of_actor(graph: &ProjectGraph, actor: &Actor) -> Result<Names> {
        Names::read(graph, actor.principals().iter().copied()).await
    }

    /// Those of everyone an attachment of one of `memories` names. No more of a memory is read, so that
    /// one whose ending, or whose attachment to someone else, cannot be read can still be let go.
    pub(super) async fn of_attached(graph: &ProjectGraph, memories: &[PlacedMemory]) -> Result<Names> {
        let mut attached = BTreeSet::new();
        for (placement, _) in memories {
            for r in graph.relations_from(placement.id(), Some(RelationKind::AttachedTo)).await? {
                // One that does not say to whom it is gives no name here, and `detach` judges it.
                if let Ok(principal) = r.to_id() {
                    attached.insert(principal);
                }
            }
        }
        Names::read(graph, attached).await
    }

    async fn read(graph: &ProjectGraph, principals: impl IntoIterator<Item = EntityId>) -> Result<Names> {
        let mut names = BTreeMap::new();
        for principal in principals {
            names.insert(principal, ops::handle_of(graph, principal).await?);
        }
        Ok(Names(names))
    }

    /// The name of `principal`; for one to whom the memory came only as the command ran, the start of its
    /// id, which names it too.
    fn of(&self, principal: EntityId) -> String {
        self.0.get(&principal).cloned().unwrap_or_else(|| short_id(&principal))
    }
}

/// How many of the memories `which` names (`attached to you`) could not be read, with the first of their
/// ids and the relation of it that cannot be, where that is why, or with that relation alone where it does
/// not say which memory it is of; none where each could.
fn could_not_be_read(which: &str, unreadable: &Unreadable) -> Option<String> {
    let (first, why) = unreadable.first_key_value()?;
    let first = match why {
        Some(RelationNotRead::Of { relation, .. }) => {
            format!("{} (its relation {} cannot be)", short_id(first), short_id(relation))
        }
        Some(RelationNotRead::OfNoMemory { relation, .. }) => {
            format!("known by its relation {} alone, which does not say which memory it is of", short_id(relation))
        }
        None => short_id(first),
    };
    Some(match unreadable.len() {
        1 => format!("fwd: 1 memory {which} could not be read, {first}"),
        n => format!("fwd: {n} memories {which} could not be read, the first {first}"),
    })
}

/// Prints what a command of `app`'s answers a reader, whose memories are those attached to `whose`.
pub(super) struct Printer<'a> {
    pub(super) app: &'a App,
    pub(super) whose: &'a Attachees,
}

impl Printer<'_> {
    fn for_people(&self) -> bool {
        self.app.format == Format::Text
    }

    pub(super) fn is_reader(&self, principal: EntityId) -> bool {
        self.whose.principals().contains(&principal)
    }

    pub(super) fn attached_to_reader(&self, attached: &[RelationView]) -> Result<bool, PropertyAccessError> {
        for r in attached {
            if self.is_reader(r.to_id()?) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// What `create` answers: the memory it made, or, where that cannot be read back, its id alone and a
    /// note saying so, since it was made all the same; and how many memories of the project it was not
    /// compared with. Where the writer's session has many now, it is asked to go through those it can let
    /// go, in the words it would read at a start.
    pub(super) async fn made(&self, Made { memory, not_compared, of_session }: &Made) -> Result<()> {
        if let Some(unread) = could_not_be_read("of this project", not_compared) {
            let were = if not_compared.len() == 1 { "was" } else { "were" };
            self.app.note(format!("{unread}, and {were} not compared with this one"));
        }
        let id = memory.0.id();
        let unread = |why: anyhow::Error| {
            self.app.note(format!(
                "NOTE: the memory {} was made, but it could not be read back ({why:#}); `fwd memory list` lists it",
                short_id(&id)
            ))
        };
        if self.for_people() {
            println!(
                "{}",
                self.made_text(memory).await.unwrap_or_else(|why| {
                    unread(why);
                    id.to_base64()
                })
            );
        } else {
            let made = self.made_json(memory).await.unwrap_or_else(|why| {
                unread(why);
                json!({"id": id.to_base64()})
            });
            self.app.print(made_json(made))?;
        }
        if let Some(nudge) = of_session.and_then(|held| Nudge::of_memories(held, self.whose.is_own_thread())) {
            self.app.note(format!("fwd: {}", nudge.says));
        }
        Ok(())
    }

    async fn made_text(&self, memory: &PlacedMemory) -> Result<String> {
        self.memory_text(memory, &memories::standing(self.app.graph(), memory).await?, &[]).await
    }

    async fn made_json(&self, memory: &PlacedMemory) -> Result<Value> {
        self.memory_json(memory, &Whose::This, &memories::standing(self.app.graph(), memory).await?).await
    }

    /// A memory, where it stands, and its last touches.
    pub(super) async fn shown(&self, memory: &PlacedMemory) -> Result<()> {
        let graph = self.app.graph();
        let standing = memories::standing(graph, memory).await?;
        let touches = memories::touches(graph, memory.0.id()).await?;
        if self.for_people() {
            println!("{}", self.memory_text(memory, &standing, &touches).await?);
            return Ok(());
        }
        let mut shown = self.memory_json(memory, &Whose::This, &standing).await?;
        if !self.attached_to_reader(&standing.attached)? {
            shown["guidance"] = json!(GUIDANCE);
        }
        let mut last = Vec::new();
        for touch in touches.iter().take(TOUCHES_SHOWN) {
            last.push(as_json::touch(touch, &self.handle(touch.to_id()?).await?)?);
        }
        shown["touches"] = json!({"count": touches.len(), "last": last});
        self.app.print(shown)
    }

    /// The memories attached to `whom` (`you`, `your session`).
    pub(super) async fn attached(&self, read: MemoriesRead<Attached>, whom: &str) -> Result<()> {
        let mut rows = Vec::with_capacity(read.listed.len());
        for Attached { memory, project, to } in read.listed {
            rows.push((memory, project, Standing { ended: None, attached: to, detached: Vec::new() }));
        }
        self.rows(rows, &read.unreadable, &format!("attached to {whom}")).await
    }

    /// The memories of the project the command runs in.
    pub(super) async fn project(&self, read: MemoriesRead<(PlacedMemory, Standing)>) -> Result<()> {
        let rows = read.listed.into_iter().map(|(memory, standing)| (memory, Whose::This, standing)).collect();
        self.rows(rows, &read.unreadable, "of this project").await
    }

    /// A list of `rows`, each a memory, its project and where it stands as far as the list was read,
    /// with the guidance once where one is not attached to the reader; and the count of the
    /// `unreadable`, which is said where no row is, too.
    async fn rows(
        &self,
        rows: Vec<(PlacedMemory, Whose, Standing)>,
        unreadable: &Unreadable,
        which: &str,
    ) -> Result<()> {
        if let Some(unread) = could_not_be_read(which, unreadable) {
            self.app.note(unread);
        }
        let mut every_one_attached = true;
        for (_, _, standing) in &rows {
            every_one_attached &= self.attached_to_reader(&standing.attached)?;
        }
        if self.for_people() {
            let mut lines = Vec::with_capacity(rows.len() + 1);
            if !every_one_attached {
                lines.push(GUIDANCE_FOR_LIST.to_string());
            }
            for (memory, project, standing) in &rows {
                lines.push(self.row_text(memory, project, standing).await?);
            }
            if rows.is_empty() {
                lines.push(match unreadable.is_empty() {
                    true => format!("no memory {which}"),
                    false => format!("no memory {which} can be read"),
                });
            }
            println!("{}", lines.join("\n"));
            return Ok(());
        }
        if !every_one_attached {
            self.app.note(format!("fwd: {GUIDANCE_FOR_LIST}"));
        }
        let mut listed = Vec::with_capacity(rows.len());
        for (memory, project, standing) in &rows {
            listed.push(self.memory_json(memory, project, standing).await?);
        }
        self.app.print(Value::Array(listed))
    }

    /// What `attach` answers: for each memory, the attachment that stands.
    pub(super) fn attached_now(&self, titles: &Titles, attachments: &[RelationView]) -> Result<()> {
        let mut said = Vec::with_capacity(attachments.len());
        for r in attachments {
            let (memory, since) = (r.from_id()?, date(r.created()?));
            let line = format!("{} attached to you since {since}: {}", short_id(&memory), titles.of(memory)?);
            said.push((line, made_json(ops::json_of_relation(r)?)));
        }
        self.each(said)
    }

    /// What `touch` answers: for each memory, the touch written, or the one that covers it, when
    /// it was made and what for, and that this occasion was not written.
    pub(super) fn touched(&self, titles: &Titles, names: &Names, touches: &[Touch]) -> Result<()> {
        let mut said = Vec::with_capacity(touches.len());
        for touch in touches {
            let (written, r) = match touch {
                Touch::Written(r) => (true, r),
                Touch::Covered(r) => (false, r),
            };
            let id = r.from_id()?;
            let title = titles.of(id)?;
            let line = match written {
                true => format!("{} touched: {title}", short_id(&id)),
                false => as_text::not_touched_again(id, r)?,
            };
            let answer = json!({
                "id": id.to_base64(),
                "title": title,
                "written": written,
                "touch": as_json::touch(r, &names.of(r.to_id()?))?,
            });
            said.push((line, answer));
        }
        self.each(said)
    }

    /// What `detach` answers: for each memory, whom it was taken off.
    pub(super) fn detached(&self, titles: &Titles, names: &Names, detached: &[Detached]) -> Result<()> {
        let mut said = Vec::with_capacity(detached.len());
        for Detached { memory, from } in detached {
            let title = titles.of(*memory)?;
            let (mut whom, mut listed) = (Vec::new(), Vec::new());
            for principal in from {
                let handle = names.of(*principal);
                whom.push(format!("@{handle}"));
                listed.push(json!({"id": principal.to_base64(), "handle": handle}));
            }
            let line = format!("{} detached from {}: {title}", short_id(memory), ops::and_list(&whom));
            said.push((line, json!({"id": memory.to_base64(), "title": title, "detached_from": listed})));
        }
        self.each(said)
    }

    /// An answer of one entry for each memory: its line for people, or its JSON in one list.
    fn each(&self, said: Vec<(String, Value)>) -> Result<()> {
        let (lines, answers): (Vec<String>, Vec<Value>) = said.into_iter().unzip();
        if self.for_people() {
            println!("{}", lines.join("\n"));
            return Ok(());
        }
        self.app.print(Value::Array(answers))
    }

    /// A principal's name, with its project's when that is another ([`ops::handle_of`]).
    pub(super) async fn handle(&self, principal: EntityId) -> Result<String> {
        ops::handle_of(self.app.graph(), principal).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ankurah::property::PropertyError;

    #[test]
    fn a_memory_that_could_not_be_read_for_one_of_its_relations_is_said_with_that_relation() {
        let [memory, relation, last] = [1, 2, 3].map(|n| EntityId::from_bytes([n; 32]));
        let source = Box::new(PropertyError::Missing.into());
        let mut unreadable = Unreadable::from([(memory, Some(RelationNotRead::Of { memory, relation, source }))]);
        let [of, its] = [memory, relation].map(|id| short_id(&id));
        assert_eq!(
            could_not_be_read("attached to you", &unreadable),
            Some(format!("fwd: 1 memory attached to you could not be read, {of} (its relation {its} cannot be)"))
        );
        unreadable.insert(last, None);
        assert_eq!(
            could_not_be_read("attached to you", &unreadable),
            Some(format!(
                "fwd: 2 memories attached to you could not be read, the first {of} (its relation {its} cannot be)"
            ))
        );
        assert_eq!(could_not_be_read("attached to you", &Unreadable::new()), None);
    }

    #[test]
    fn a_relation_that_does_not_say_which_memory_it_is_of_is_not_given_as_a_memorys_id() {
        let [relation, last] = [1, 2].map(|n| EntityId::from_bytes([n; 32]));
        let source = Box::new(PropertyError::Missing.into());
        let mut unreadable = Unreadable::from([(relation, Some(RelationNotRead::OfNoMemory { relation, source }))]);
        let known =
            format!("known by its relation {} alone, which does not say which memory it is of", short_id(&relation));
        assert_eq!(
            could_not_be_read("attached to you", &unreadable),
            Some(format!("fwd: 1 memory attached to you could not be read, {known}"))
        );
        unreadable.insert(last, None);
        assert_eq!(
            could_not_be_read("attached to you", &unreadable),
            Some(format!("fwd: 2 memories attached to you could not be read, the first {known}"))
        );
    }
}
