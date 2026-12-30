//! How soon a question wants its answer, as the person it asks reads it: `now` is a blocker, which
//! holds up the asker's work, `next` is wanted soon, and `later` is fine to answer someday
//! (docs/DECISIONS.md, D312, "A question to a person says whether it is a blocker, wanted soon or
//! fine to answer someday, and the Current Session page shows a blocker at a glance"). Whoever
//! asks it says so, and once it is asked whoever answers for it (`answering`) and the person it asks
//! may say otherwise ([`set`]).

use crate::answering::{Answerer, AnswererNotKnown, Answering};
use crate::messages::{self, MessageParts};
use crate::model::{MessagePriority, PlacementView, PrincipalKind, PrincipalView};
use crate::naming;
use crate::ops::{self, MessageContext};
use crate::project_graph::{Followed, ProjectGraph};
use crate::routing::{self, Asked};
use crate::rules::{self, short_id, RuleError};
use crate::working_set::Known;
use ankurah::EntityId;
use anyhow::{anyhow, bail, Context as _, Result};
use std::collections::HashMap;

/// Why a priority was not set.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("message {} asks no one anything, and only a question's priority is set once it is sent", short_id(.message))]
    NotAQuestion { message: EntityId },
    /// Whoever set it neither answers for the question nor is the person it asks
    /// (`rules::can_set_question_priority`).
    #[error("{who_may}")]
    NotTheirsToSet {
        answerer: Answerer,
        /// The sentence that says who may set it, each named as a reader of the question's project is
        /// shown them.
        who_may: String,
    },
    /// Who answers for the question is not known, and whoever set it is not the person it asks.
    #[error("{0}; until that is known, no agent sets its priority")]
    AnswererNotKnown(AnswererNotKnown),
}

/// The priority of a question whose asker gives none: to the person `asked`, `next`, since a
/// blocker is what its asker says is one, and to an agent, or to no one in particular (`asked` none),
/// `now`.
pub async fn default_for(graph: &ProjectGraph, asked: Option<EntityId>) -> Result<MessagePriority> {
    Ok(match asked {
        Some(principal) if ops::is_a_person(graph, principal).await? => MessagePriority::Next,
        _ => MessagePriority::Now,
    })
}

/// The principals the person `asked`, whom a question of `graph`'s project asks, acts as on it: the
/// one the question names, and, once the question has moved here with its task from the project it
/// was asked in, the person of that name here too, whom the Current Session page shows it to
/// (`session_view::person`). The name says they are one person where it is theirs alone in both
/// projects (`naming::one_person_named`), so that sharing it lets no stranger in. None when `asked`
/// is an agent. `principals` are those of `graph`'s project.
async fn person_asked(graph: &ProjectGraph, principals: &[PrincipalView], asked: EntityId) -> Result<Vec<EntityId>> {
    let Followed::Held { record, found, .. } = graph.follow::<PrincipalView>(asked).await? else {
        return Ok(Vec::new());
    };
    if found.kind()? != PrincipalKind::Human {
        return Ok(Vec::new());
    }
    if graph.owns(&found) {
        return Ok(vec![record]);
    }
    let name = found.handle()?;
    let alone = |all: &[PrincipalView]| naming::one_person_named(all, &name).map(|person| person.id());
    let where_asked = ops::principals(&graph.graph_of(&found)?).await?;
    let here = alone(principals).filter(|_| alone(&where_asked) == Some(record));
    Ok(std::iter::once(record).chain(here).collect())
}

/// Sets how soon the question `message` wants its answer, as `by`: whoever answers for it, among
/// the principals of every project (`answering::Answering`), or the person it asks
/// (`rules::can_set_question_priority`); anyone else is refused, and so is a message that asks no
/// one ([`Refused`]). The question is set by the rules of its own project, wherever it now is: a
/// question moves with its task, while the notification of it, by whose id a command may name it,
/// stays in its recipient's project. It is no edit of the question's text, so the question gains no
/// `Edited`. Each notification of the question keeps its place in its inbox by a copy of the
/// priority, which is brought to the question's once that is set
/// (`routing::bring_priority_to_notifications`). Setting the priority the question has already
/// writes nothing on the question, and brings to it a copy that was left behind.
pub async fn set(graph: &ProjectGraph, by: EntityId, message: EntityId, priority: MessagePriority) -> Result<()> {
    let Followed::Held { record: message, found, .. } = graph.follow::<(PlacementView, MessageParts)>(message).await?
    else {
        bail!("the node holds no message {}", message.to_base64());
    };
    let (placement, (_, written, routing)) = &found;
    let graph = &graph.graph_of(placement)?;
    let context = MessageContext::from_view(&found)?;
    if !context.asks_someone() {
        return Err(Refused::NotAQuestion { message }.into());
    }
    let known = Known::read(graph).await?;
    let (_, principals) = known
        .projects
        .iter()
        .find(|(project, _)| project.record == graph.record())
        .ok_or_else(|| anyhow!("the node holds no record of the question's project"))?;
    let persons_principals = match routing::asked_of(graph, principals, &context).await? {
        Some(Asked::Principal(id)) => person_asked(graph, principals, id).await?,
        Some(Asked::FrontLine(_)) | None => Vec::new(),
    };
    let asker = written.by()?.id()?;
    let answerer = Answering::among(known.projects.iter().flat_map(|(_, principals)| principals)).answers_for(asker);
    match rules::can_set_question_priority(asker, answerer, &persons_principals, by) {
        Err(RuleError::PriorityNotTheirsToSet { asker, answerer, person }) => {
            let mut handles = HashMap::new();
            for id in [Some(asker), answerer.principal(), person].into_iter().flatten() {
                handles.insert(id, ops::at_handle(graph, id).await?);
            }
            let who_may = rules::priority_not_theirs_to_set(asker, answerer, person, |id| handles[&id].clone());
            return Err(Refused::NotTheirsToSet { answerer, who_may }.into());
        }
        Err(RuleError::AnswererNotKnown(why)) => return Err(Refused::AnswererNotKnown(why).into()),
        other => other?,
    }
    if routing.priority()? != priority {
        let trx = graph.begin();
        messages::set_priority(&trx, placement, priority).await?;
        trx.commit().await?;
    }
    routing::bring_priority_to_notifications(graph, message)
        .await
        .context("the question has the priority, but not every notification that told someone of it: set it again")
}
