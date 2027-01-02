//! Whose what an assistant makes is: an agent with a principal of its own, which a server lets act in a
//! person's project by that person's sign-in.

use super::*;
use crate::memories::{self, Actor, NewMemory, Occasion};
use crate::subject::Issuer;
use crate::working_set::Holder;
use crate::{active_hours, now_ms};

/// What an agent makes in a person's project by the person's sign-in belongs to the person, though the agent
/// is a principal of its own there: the principal, its session's active hour, a memory, and each relation
/// that attaching, touching and detaching the memory writes. The person lists each by another sign-in of
/// theirs and reads it by its id; another person lists none of them and is refused each.
#[tokio::test]
async fn what_an_agent_makes_in_a_persons_project_is_the_persons() -> Result<()> {
    let shared = SharedNode::in_memory(&policy()).await?;
    let checkout = Checkout::make()?;
    let (ada, ines) = (shared.with_a_project("ada", &checkout).await?, shared.with_a_project("ines", &checkout).await?);
    let before = shared.records_of(ada.id).await?;

    let person = ada.id.to_base64();
    let agent = Issuer::new("zed9").agent(&person, &person)?;
    let subject = agent.to_string();
    active_hours::open(&ada.graph, agent.session(), now_ms()).await?;
    let role = Some(AgentRole::Implementer);
    let principal = ops::add_principal(&ada.graph, "zed9-ada", role, None, None, None, Some(&subject)).await?;
    let actor = Actor::read(&ada.graph, principal, Holder::Agent(&subject)).await?;
    let new = NewMemory { title: "A retry is capped", why: "A trial showed it.", description: "" };
    let memory = [memories::create(&ada.graph, &actor, new).await?.memory];
    let words = format!("[[{}]]", ada.task.to_base64());
    let occasion = Occasion { words: &words, scope: None, at: now_ms() };
    memories::touch(&ada.graph, &actor, &memory, occasion).await?;
    memories::detach(&ada.graph, &actor, &memory, &[], "It no longer bears on the work.").await?;
    memories::attach(&ada.graph, &actor, &memory).await?;

    let made: BTreeSet<_> = shared.records_of(ada.id).await?.difference(&before).copied().collect();
    let elsewhere = shared.signed_in(ada.id, Role::Person).await?;
    let hers = OfAnAgent::among(&made, &elsewhere).await?;
    assert_eq!(hers.principals, BTreeSet::from([principal]));
    assert_eq!(hers.memories, BTreeSet::from([memory[0].0.id()]));
    assert_eq!(hers.active_hours.len(), 1);
    // The memory's two attachments, its touch, and the touch's mention of the task.
    assert_eq!(hers.relations.len(), 4);
    assert_eq!(hers.all(), made, "every record the agent made, and no more");

    assert_eq!(OfAnAgent::among(&made, &ines.ctx).await?, OfAnAgent::default());
    for record in made {
        elsewhere.get::<Ownership>(record).await?;
        refused(ines.ctx.get::<Ownership>(record).await.map_err(Into::into), "a record of the agent's by its id");
    }
    Ok(())
}

/// The records of each kind that an agent's work with a memory makes.
#[derive(Debug, Default, PartialEq)]
struct OfAnAgent {
    principals: BTreeSet<EntityId>,
    active_hours: BTreeSet<EntityId>,
    memories: BTreeSet<EntityId>,
    relations: BTreeSet<EntityId>,
}

impl OfAnAgent {
    /// Those of `made` that `ctx` lists.
    async fn among(made: &BTreeSet<EntityId>, ctx: &Context) -> Result<OfAnAgent> {
        Ok(OfAnAgent {
            principals: &listed_as::<Principal>(ctx).await? & made,
            active_hours: &listed_as::<ActiveHour>(ctx).await? & made,
            memories: &listed_as::<Memory>(ctx).await? & made,
            relations: &listed_as::<Relation>(ctx).await? & made,
        })
    }

    fn all(&self) -> BTreeSet<EntityId> {
        &(&self.principals | &self.active_hours) | &(&self.memories | &self.relations)
    }
}
