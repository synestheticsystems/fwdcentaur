//! What two sessions hold and how they use it, written out by hand where the time matters, since fwd's own
//! operations date what they write by the clock.

use super::*;
use ankurah_commons::cognition::Intention;
use ankurah_commons::messaging::Message;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::{Created, Description, Reason, Title};

/// One project in which a person, two agents of the session `s1`, its own thread and a subagent, and one of
/// the session `s2` work; and another in which the own thread of `s1` has a principal too.
pub(crate) struct Team {
    /// The node's context, through which a test writes what fwd's own writes never make.
    pub(crate) node: ankurah::Context,
    pub(crate) graph: ProjectGraph,
    pub(crate) s1: Session,
    pub(crate) s2: Session,
    pub(crate) person: EntityId,
    pub(crate) lead: EntityId,
    pub(crate) their_lead: EntityId,
    pub(crate) sub: EntityId,
    pub(crate) other: EntityId,
}

pub(crate) async fn team() -> Result<Team> {
    team_over(SqliteStorageEngine::open_in_memory().await?).await
}

pub(crate) async fn team_over(store: SqliteStorageEngine) -> Result<Team> {
    let ctx = durable::open(store).await?.context_async(DEFAULT_CONTEXT).await?;
    let graph = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "alpha").await?;
    let elsewhere = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "beta").await?;
    let (s1, s2) = (ISSUER.session("s1"), ISSUER.session("s2"));
    let agent = async |graph: &ProjectGraph, name: &str, session: &Session, id: &str| {
        let subject = format!("{session}/{id}");
        ops::add_principal(graph, name, Some(AgentRole::Implementer), None, None, None, Some(&subject)).await
    };
    Ok(Team {
        person: ops::ensure_principal(&graph, "ines", "ines", PrincipalKind::Human, None).await?,
        lead: agent(&graph, "lead-sam", &s1, MAIN).await?,
        their_lead: agent(&elsewhere, "lead-sam", &s1, MAIN).await?,
        sub: agent(&graph, "impl-sam", &s1, "a1").await?,
        other: agent(&graph, "lead-tide", &s2, MAIN).await?,
        graph,
        node: ctx,
        s1,
        s2,
    })
}

/// What a message of a test says beside who says it and when.
#[derive(Default, Clone)]
pub(crate) struct Saying {
    /// The message it replies to, which opens its thread.
    pub(crate) answers: Option<EntityId>,
    pub(crate) on_task: Option<EntityId>,
    pub(crate) asks: bool,
}

/// What asks the project.
pub(crate) const ASKING: Saying = Saying { answers: None, on_task: None, asks: true };

impl Team {
    pub(crate) async fn make<R: NewRecord>(&self, record: R) -> Result<EntityId> {
        Ok(self.make_all([record]).await?[0])
    }

    /// Makes `records` in one transaction, and gives the id of each in their order.
    pub(crate) async fn make_all<R: NewRecord>(&self, records: impl IntoIterator<Item = R>) -> Result<Vec<EntityId>> {
        let (trx, mut made) = (self.graph.begin(), Vec::new());
        for record in records {
            made.push(R::record(&trx.create(&record).await?).id());
        }
        trx.commit().await?;
        Ok(made)
    }

    /// The parts of a message by `by` at `at`.
    pub(crate) fn message(&self, by: EntityId, at: i64, saying: Saying) -> message::ByHand {
        let (placement, said, made, routing) = message::by_hand(self.graph.project(), by, at, "Is the retry capped?");
        let to = saying.answers.map(Ref::new);
        let context = if saying.asks { json!({"asks": "project"}) } else { json!({}) };
        let routing = MessageRouting { task: saying.on_task.map(Ref::new), context: Json::new(context), ..routing };
        (placement, Message { reply_to: to, thread: saying.answers.map(Ref::new), ..said }, made, routing)
    }

    pub(crate) async fn says(&self, by: EntityId, at: i64, saying: Saying) -> Result<EntityId> {
        self.make(self.message(by, at, saying)).await
    }

    /// A relation of `kind` between `ends` that `by` made at `at`.
    pub(crate) fn relation(&self, kind: RelationKind, ends: (EntityId, EntityId), by: EntityId, at: i64) -> Relation {
        Relation {
            project: self.graph.project(),
            kind,
            from_id: ends.0,
            to_id: ends.1,
            status: RelationStatus::Accepted,
            created_by: Ref::new(by),
            created: at,
            via: Json::new(json!({})),
            note: None,
            position: None,
            closed_by: None,
            closed: None,
            closed_reason: None,
            last_used: None,
        }
    }

    pub(crate) async fn relates(
        &self,
        kind: RelationKind,
        ends: (EntityId, EntityId),
        by: EntityId,
        at: i64,
    ) -> Result<EntityId> {
        self.make(self.relation(kind, ends, by, at)).await
    }

    /// A message by `by` at `at` whose text names `named`.
    pub(crate) async fn names(&self, by: EntityId, at: i64, named: &[EntityId]) -> Result<EntityId> {
        let naming = self.says(by, at, Saying::default()).await?;
        for to in named {
            self.relates(RelationKind::Mention, (naming, *to), by, at).await?;
        }
        Ok(naming)
    }

    /// A comment by `by` at `at` on the intention `intention`.
    pub(crate) async fn responds(&self, by: EntityId, at: i64, intention: EntityId) -> Result<EntityId> {
        let comment = self.says(by, at, Saying::default()).await?;
        self.relates(RelationKind::Concerns, (comment, intention), by, at).await?;
        Ok(comment)
    }

    /// A task assigned to `to` that last changed at `at`.
    pub(crate) async fn task(&self, to: EntityId, status: TaskStatus, at: i64) -> Result<EntityId> {
        let task = Task {
            project: self.graph.project(),
            status,
            assignee: Some(Ref::new(to)),
            needs_review: false,
            not_before: None,
            context: Json::new(json!({})),
            created_by: Ref::new(self.person),
            created: at - 30 * DAY,
            updated: at,
            closed: None,
            closed_reason: None,
        };
        let (description, reason) = (Description { description: String::new() }, Reason { reason: String::new() });
        let (done_when, labels) =
            (AcceptanceCriteria { criteria: String::new() }, Labels { labels: Json::new(json!([])) });
        let parts = (titled("Cap the backoff"), description, reason, done_when, Priority { priority: None }, labels);
        let (title, description, reason, done_when, priority, labels) = parts;
        self.make((task, title, description, reason, done_when, priority, labels)).await
    }

    /// An intention that the person stated long before `at`, when it was assigned to `to`.
    pub(crate) async fn intention(&self, to: EntityId, at: i64) -> Result<EntityId> {
        let placed = (Placement { project: self.graph.project() }, Intention {});
        let said = (titled("Readers keep their place"), Description { description: "The list stays.".into() });
        let intention = self.make((placed.0, placed.1, said.0, said.1, made(self.person, at - 30 * DAY))).await?;
        self.relates(RelationKind::AssignedTo, (intention, to), to, at).await?;
        Ok(intention)
    }

    /// A memory that somebody wrote down long before `at`, when it was attached to each of `to`.
    pub(crate) async fn memory(&self, to: &[EntityId], at: i64) -> Result<EntityId> {
        let why = Reason { reason: "A write was made twice.".into() };
        let description = Description { description: String::new() };
        let of = (Placement { project: self.graph.project() }, Memory {});
        let written = made(self.other, at - 30 * DAY);
        let memory = self.make((of.0, of.1, titled("Reads alone are retried"), why, description, written)).await?;
        for to in to {
            self.relates(RelationKind::AttachedTo, (memory, *to), *to, at).await?;
        }
        Ok(memory)
    }

    /// Each hour of `hours`, of Friday and the days after it, worked in `session`.
    pub(crate) async fn works(&self, session: &Session, hours: impl IntoIterator<Item = i64>) -> Result<()> {
        for hour in hours {
            runs_a_command(&self.graph, session, MAIN, at(FRIDAY, hour, 20)).await?;
        }
        Ok(())
    }

    /// What `session` holds, as it is given.
    pub(crate) async fn given(&self, session: &Session) -> Result<Vec<HeldThing>> {
        last_uses::read(&self.graph, &Known::read(&self.graph).await?, session).await
    }

    /// What `session` holds, by id.
    pub(crate) async fn held(&self, session: &Session) -> Result<BTreeMap<EntityId, HeldThing>> {
        Ok(self.given(session).await?.into_iter().map(|thing| (thing.id, thing)).collect())
    }

    /// When `s1` last used `id`, which it holds.
    pub(crate) async fn uses(&self, id: EntityId) -> Result<LastUses> {
        self.held(&self.s1).await?.remove(&id).and_then(|thing| thing.uses).context("held, and its uses read")
    }

    /// When `s1` last worked on `id`, which it holds.
    pub(crate) async fn worked_on(&self, id: EntityId) -> Result<i64> {
        Ok(self.uses(id).await?.work)
    }

    /// How old the thing `id` is to `session`, by which use, and how far it has faded there.
    pub(crate) async fn aged(&self, session: &Session, id: EntityId) -> Result<(usize, UseKind, Fading)> {
        let thing = self.held(session).await?.remove(&id).context("held")?;
        let Age { active_hours, given_by } = thing.age.context("aged")?;
        Ok((active_hours, given_by, thing.fading()))
    }
}

pub(crate) fn titled(title: &str) -> Title {
    Title { title: title.into() }
}

/// The mark of what a migration made, which names as its maker whom it guessed.
pub(crate) fn migrated() -> Migrated {
    Migrated { migration: "ankurah-0.10/hold-reason".into() }
}

/// That `by` made a record at `at`.
pub(crate) fn made(by: EntityId, at: i64) -> Created {
    Created { created: Timestamp::from_unix_millis(at), by: Ref::new(by) }
}
