//! The active hours of sessions from before fwd recorded any, as a project's records show them: an hour in
//! which an agent of a session wrote, by what it made, edited or ended and when. An hour in which its agents
//! only read shows in no record and is not found. [`record`] writes each once, in the project whose records
//! show it, with the mark of what a migration made (`model::Migrated`), which tells it from an hour that a
//! command opened ([`super::open`]). It knows no moment from which hours were recorded: it takes every hour
//! that the records show and the project has no record of, whenever the act was, so also one that a command
//! could not open.
//!
//! Who wrote a record and when is taken from what the record holds and never guessed. A record that carries
//! the mark of a migration is passed over, since a migration names as its writer whom another record led it
//! to; so is an edit that names no editor, and an ending taken back, which holds no time. An hour is the
//! session's that its writer is bound to now: no record says which session used the principal then, so where
//! that was another, or a person who typed its name, the hour is one that the session did not work in.

use super::recorded_under;
use crate::calendar::hour_of;
use crate::model::{
    ActiveHour, ActiveHourView, CodeAnchorView, DecisionView, Migrated, MigratedView, PlacementView, PrincipalView,
    RelationView, ScopeView, TaskView,
};
use crate::project_graph::{ProjectGraph, ProjectGraphError, RecordViews};
use crate::session_key::{self, SessionsDisagree};
use crate::subject::{Agent, Session};
use ankurah::property::{PropertyAccessError, PropertyError, Ref};
use ankurah::{EntityId, View};
use ankurah_commons::records::{ClosedView, CreatedView, EditedView};
use anyhow::{Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;

/// What the mark of an hour recorded here names as the migration that made it: a word the store holds.
const MIGRATION: &str = "past-hours";

/// The most hours one transaction records, so that a run that is cut off has recorded what came before.
pub const HOURS_PER_TRANSACTION: usize = 200;

/// The hours of the past that a project holds once [`record`] has run, by what the store holds then.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Recorded {
    /// Each session that the project holds an hour of the past of, by its key as it is now, whether or not the
    /// project's records still show one: an hour stays once it is recorded, also where the act that showed it
    /// was taken back since. An hour recorded under a conversation that is recorded for several sessions now
    /// stands under the conversation's id, so that each is counted once.
    pub sessions: BTreeMap<Session, Counts>,
    pub left_out: LeftOut,
}

/// How many hours of the past a project holds of one session.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    /// Those of `held` that the project held no record of before this run: what two readings of the store tell
    /// apart, so that an hour which another run recorded meanwhile is one of them too.
    pub written: usize,
    /// Every one the project holds, each once, whichever run recorded it. An hour that a command opened too is
    /// none of them.
    pub held: usize,
}

/// What is recorded for no session, since the conversation that an agent's principal is bound under is
/// recorded for several and fwd does not guess which it belongs to ([`SessionsDisagree`]).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LeftOut {
    pub principals: usize,
    /// The hours these principals wrote in, each counted for each principal.
    pub hours: usize,
}

/// Some of the hours that a project's records show are not recorded. Those that are stay, and the next run
/// records the rest.
#[derive(Debug, thiserror::Error)]
#[error("{missing} of the {shown} active hours that the project's records show are not recorded; the others are, and running this again records only what is missing")]
pub struct NotAllRecorded {
    pub missing: usize,
    pub shown: usize,
    /// Why the transaction that was to record the first of them was refused.
    #[source]
    pub refused: Option<ProjectGraphError>,
}

/// Records in `graph`'s project each active hour that its records show and that it has no record of yet, for
/// the session by its key as it is now. Run again it records only what the records have come to show since, and
/// after a run that was cut off what that one left; two runs at once may each record the same hour. The hours
/// it gives are counted from the store, read before it writes and after, and so is whether a transaction was
/// kept: a commit can be answered with an error although the store has it. What is left out is counted as the
/// records are read, before it writes.
pub async fn record(graph: &ProjectGraph) -> Result<Recorded> {
    let mut keys = KeysNow::default();
    let Shown { sessions, left_out } = shown(graph, &mut keys).await?;
    let before = Held::read(graph).await?;
    let of_each_before = before.of_each_session(graph, &mut keys).await?;
    let mut refused = None;
    for part in before.missing(&sessions).chunks(HOURS_PER_TRANSACTION) {
        if let Err(error) = write(graph, part).await {
            let now = Held::read(graph).await.with_context(|| format!("hours may not be recorded: {error}"))?;
            if now.missing(&sessions).iter().any(|hour| part.contains(hour)) {
                refused = Some(error);
                break;
            }
        }
    }
    let after = Held::read(graph).await?;
    let missing = after.missing(&sessions).len();
    if missing > 0 {
        let shown = sessions.iter().map(|session| session.hours.len()).sum();
        return Err(NotAllRecorded { missing, shown, refused }.into());
    }
    Ok(Recorded { sessions: counts(after.of_each_session(graph, &mut keys).await?, &of_each_before), left_out })
}

/// How many hours of the past are among those the project holds, of each session that has one, and how many of
/// them the project did not hold `before`.
fn counts(held: BTreeMap<Session, Hours>, before: &BTreeMap<Session, Hours>) -> BTreeMap<Session, Counts> {
    let mut counts = BTreeMap::new();
    for (session, hours) in held {
        let before = before.get(&session);
        let past: Vec<i64> = hours.into_iter().filter_map(|(hour, past)| past.then_some(hour)).collect();
        if !past.is_empty() {
            let written = past.iter().filter(|hour| !before.is_some_and(|before| before.contains_key(hour))).count();
            counts.insert(session, Counts { written, held: past.len() });
        }
    }
    counts
}

/// Records each of `hours` in one transaction.
async fn write(graph: &ProjectGraph, hours: &[(&Session, i64)]) -> Result<(), ProjectGraphError> {
    let trx = graph.begin();
    for (session, hour) in hours {
        let hour = ActiveHour { project: graph.project(), session: session.to_string(), hour: *hour };
        trx.create(&(hour, Migrated { migration: MIGRATION.into() })).await?;
    }
    trx.commit().await
}

/// The hours a project's records show.
struct Shown {
    sessions: Vec<OfSession>,
    left_out: LeftOut,
}

/// The hours a project's records show of one session.
struct OfSession {
    /// The session by its key as it is now.
    session: Session,
    /// What an hour of it may be recorded under ([`recorded_under`]).
    recorded_under: BTreeSet<Session>,
    hours: BTreeSet<i64>,
}

async fn shown(graph: &ProjectGraph, keys: &mut KeysNow) -> Result<Shown> {
    let mut wrote = wrote(graph).await?;
    let mut found: BTreeMap<Session, BTreeSet<i64>> = BTreeMap::new();
    let mut left_out = LeftOut::default();
    for principal in graph.all_in_parts_if_any::<PrincipalView>().await? {
        let Some(hours) = wrote.remove(&principal.id()) else { continue };
        let subject = principal.subject().with_context(|| format!("the subject of principal {}", principal.id()))?;
        let Some(agent) = subject.as_deref().and_then(Agent::read) else { continue };
        match keys.of(graph, agent.session()).await? {
            Some(session) => found.entry(session).or_default().extend(hours),
            None => {
                left_out.principals += 1;
                left_out.hours += hours.len();
            }
        }
    }
    let mut sessions = Vec::new();
    for (session, hours) in found {
        let recorded_under = recorded_under(graph, &session).await?;
        sessions.push(OfSession { session, recorded_under, hours });
    }
    Ok(Shown { sessions, left_out })
}

/// Each session that a principal's subject or the record of an hour names, by its key as it is now
/// ([`by_its_key_now`]), which is asked for once: a session has many principals, a subagent's each.
#[derive(Default)]
struct KeysNow(BTreeMap<Session, Option<Session>>);

impl KeysNow {
    async fn of(&mut self, graph: &ProjectGraph, session: &Session) -> Result<Option<Session>> {
        if let Some(now) = self.0.get(session) {
            return Ok(now.clone());
        }
        let now = by_its_key_now(graph, session).await?;
        self.0.insert(session.clone(), now.clone());
        Ok(now)
    }
}

/// `session`, as a stored record names it, by its key as it is now: where the key is the id of a conversation
/// recorded for a session since, that session's. None where the conversation is recorded for several.
async fn by_its_key_now(graph: &ProjectGraph, session: &Session) -> Result<Option<Session>> {
    match session_key::named(graph, session.key()).await {
        Ok(key) => Ok(Some(session.issuer().session(&key.id))),
        Err(error) if error.is::<SessionsDisagree>() => Ok(None),
        Err(error) => Err(error),
    }
}

/// The hours in which each principal wrote a record of the project, by who the record says did and when.
async fn wrote(graph: &ProjectGraph) -> Result<BTreeMap<EntityId, BTreeSet<i64>>> {
    let mut wrote = Wrote::default();
    // Messages, intentions, quotations and memories, which say alike who made, edited and ended them.
    for (record, made) in made_by_someone::<(PlacementView, CreatedView)>(graph).await? {
        let edited = graph.component_of::<EditedView>(&record).await?;
        let closed = graph.component_of::<ClosedView>(&record).await?;
        wrote.take(&record, || {
            let edited = edited.map(|edited| act(edited.by()?, Some(edited.edited()?.unix_millis()))).transpose()?;
            let closed = closed.map(|closed| act(closed.by()?, closed.closed()?.map(|at| at.unix_millis())));
            Ok([
                act(Some(made.by()?), Some(made.created()?.unix_millis()))?,
                edited.flatten(),
                closed.transpose()?.flatten(),
            ])
        })?;
    }
    for task in made_by_someone::<TaskView>(graph).await? {
        wrote.take(&task, || Ok([act(Some(task.created_by()?), Some(task.created()?))?]))?;
    }
    for scope in made_by_someone::<ScopeView>(graph).await? {
        wrote.take(&scope, || Ok([act(Some(scope.created_by()?), Some(scope.created()?))?]))?;
    }
    for anchor in made_by_someone::<CodeAnchorView>(graph).await? {
        wrote.take(&anchor, || Ok([act(Some(anchor.created_by()?), Some(anchor.created()?))?]))?;
    }
    for relation in made_by_someone::<RelationView>(graph).await? {
        wrote.take(&relation, || {
            let made = act(Some(relation.created_by()?), Some(relation.created()?))?;
            Ok([made, act(relation.closed_by()?, relation.closed()?)?])
        })?;
    }
    for decision in made_by_someone::<DecisionView>(graph).await? {
        // Who ruled, and when, is no act of theirs here: whoever files a ruling given before says both.
        wrote.take(&decision, || {
            let made = act(Some(decision.author()?), Some(decision.created()?))?;
            Ok([made, act(decision.closed_by()?, decision.closed()?)?])
        })?;
    }
    Ok(wrote.0)
}

/// Every record of the project read as `R`, less those a migration made.
async fn made_by_someone<R: RecordViews>(graph: &ProjectGraph) -> Result<Vec<R>> {
    let mut made = Vec::new();
    for record in graph.all_in_parts_if_any::<R>().await? {
        if graph.component_of::<MigratedView>(record.own()).await?.is_none() {
            made.push(record);
        }
    }
    Ok(made)
}

/// Who did something to a record, and when.
type Act = (EntityId, i64);

/// The act of `by` at `at`, in milliseconds since the epoch; none unless the record says both.
fn act<T>(by: Option<impl Deref<Target = Ref<T>>>, at: Option<i64>) -> Result<Option<Act>, PropertyAccessError> {
    let by = by.map(|by| by.id().map_err(PropertyError::from)).transpose()?;
    Ok(by.zip(at))
}

#[derive(Default)]
struct Wrote(BTreeMap<EntityId, BTreeSet<i64>>);

impl Wrote {
    /// Takes the hour of each of the acts that `acts` reads from `record`.
    fn take<const N: usize>(
        &mut self,
        record: &impl View,
        acts: impl FnOnce() -> Result<[Option<Act>; N], PropertyAccessError>,
    ) -> Result<()> {
        let acts = acts().with_context(|| format!("who wrote the record {} and when cannot be read", record.id()))?;
        for (by, at) in acts.into_iter().flatten() {
            self.0.entry(by).or_default().insert(hour_of(at));
        }
        Ok(())
    }
}

/// Hours that a project holds, each with whether every record of it carries the mark of the past: one that a
/// command opened as well is the command's.
type Hours = BTreeMap<i64, bool>;

/// The active hours a project holds, by what each is recorded under.
struct Held(BTreeMap<Session, Hours>);

impl Held {
    async fn read(graph: &ProjectGraph) -> Result<Held> {
        let mut held: BTreeMap<Session, Hours> = BTreeMap::new();
        for record in graph.all_in_parts_if_any::<ActiveHourView>().await? {
            let past = graph.component_of::<MigratedView>(&record).await?.is_some();
            let session = Session::read(&record.session()?)
                .with_context(|| format!("the active hour {} names no session", record.id()))?;
            take_hour(held.entry(session).or_default(), record.hour()?, past);
        }
        Ok(Held(held))
    }

    /// The hours shown of each of `sessions` that the project has no record of, under whichever of its names.
    fn missing<'a>(&self, sessions: &'a [OfSession]) -> Vec<(&'a Session, i64)> {
        let mut missing = Vec::new();
        for shown in sessions {
            let held: Vec<&Hours> = shown.recorded_under.iter().filter_map(|name| self.0.get(name)).collect();
            let not_held = shown.hours.iter().filter(|hour| !held.iter().any(|hours| hours.contains_key(hour)));
            missing.extend(not_held.map(|hour| (&shown.session, *hour)));
        }
        missing
    }

    /// Those of each session, by its key as it is now, under whichever of its names each is recorded. What is
    /// recorded under a conversation that is recorded for several sessions stays under the conversation's id.
    async fn of_each_session(&self, graph: &ProjectGraph, keys: &mut KeysNow) -> Result<BTreeMap<Session, Hours>> {
        let mut of_each: BTreeMap<Session, Hours> = BTreeMap::new();
        for (name, hours) in &self.0 {
            let session = keys.of(graph, name).await?.unwrap_or_else(|| name.clone());
            let held = of_each.entry(session).or_default();
            for (hour, past) in hours {
                take_hour(held, *hour, *past);
            }
        }
        Ok(of_each)
    }
}

/// Takes a record of `hour` into `hours`, which stays one of the past only where no other record of it is a
/// command's.
fn take_hour(hours: &mut Hours, hour: i64, past: bool) {
    hours.entry(hour).and_modify(|all| *all &= past).or_insert(past);
}
