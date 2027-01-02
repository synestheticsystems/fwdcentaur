//! That one person never reads or writes another's records on a node that a server shares among people:
//! one durable node under an access policy, its root context, and people signed in to that same node, each
//! with a project of their own.
//!
//! Every test here runs on one thread, as `#[tokio::test]` does by default: on several, the policy agent
//! of ankurah-jwt-auth 0.10.2 now and then never finishes its start on a new store, where two threads
//! take the same two locks in opposite orders (its `agent_state::start_policy_sync`).

mod assistants;
mod creating;
mod principals;
mod two_people;
mod write_rules;

use super::*;
use ankurah::component::Component;
use ankurah::policy::AccessDenied;
use ankurah::proto::Clock;
use ankurah::Node;
use ankurah_jwt_auth::{Duration, JwtAgent, JwtClaims, JwtContext, JwtKeys, PolicyConfig, SigningKeys};
use std::collections::BTreeMap;

/// What a person's sign-in lets them do with what is theirs.
#[derive(Clone, Copy)]
enum Role {
    /// Read and write it.
    Person,
    /// Read it alone, as a display that shows it does.
    Reader,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Role::Person => "person",
            Role::Reader => "reader",
        }
    }
}

/// The label by which a policy names the component `C`.
fn label<C: Component>() -> String {
    C::descriptor().label.to_string()
}

/// The policy these tests hold the node to: whoever `Ownership` on a record names reads and writes the
/// record, and no one else does. To see that the tests rest on it, give the scope below
/// `"applies_to": "write"`, by which everyone reads every record that belongs to someone: each test that
/// says what a person does not read then fails.
fn policy() -> PolicyConfig {
    let owned = json!({ "read": "read", "write": "write", "scope": [{ "filter": "owner = $jwt.sub" }] });
    let policy = json!({
        "roles": { Role::Person.name(): ["read", "write"], Role::Reader.name(): ["read"] },
        "collections": { label::<Ownership>(): owned },
    });
    serde_json::from_value(policy).expect("a policy")
}

/// [`policy`] with one more rule, `rule`, for the records in the component `C`, whoever they belong to.
fn policy_with<C: Component>(mut policy: PolicyConfig, rule: serde_json::Value) -> PolicyConfig {
    policy.collections.insert(label::<C>(), serde_json::from_value(rule).expect("a rule"));
    policy
}

/// The key that signs every sign-in of a run: a store keeps its public half, so a node that opens the store
/// again signs with the same one.
fn signing_keys() -> Result<SigningKeys> {
    // Made once for the run, since an RSA key takes a moment to make.
    static KEY: OnceLock<String> = OnceLock::new();
    let made = || SigningKeys::generate().and_then(|keys| keys.private_key_pem()).expect("a key");
    Ok(SigningKeys::from_pem(KEY.get_or_init(made))?)
}

/// A durable node that a server shares among people, made as a server makes it: its policy stored first,
/// then every component a client uses bound as root.
struct SharedNode {
    node: Node<SqliteStorageEngine, JwtAgent>,
    agent: JwtAgent,
    /// What no policy limits: it reads what the node holds.
    root: Context,
}

impl SharedNode {
    async fn open(storage: SqliteStorageEngine, policy: &PolicyConfig) -> Result<SharedNode> {
        let agent = JwtAgent::new_ephemeral();
        agent.set_keys(JwtKeys::Signing(signing_keys()?));
        let node = Node::new_durable(Arc::new(storage), agent.clone());
        agent.set_policy(&node, policy).await?;
        let root = node.context_async(JwtContext::system()).await?;
        durable::bind_all(&root).await?;
        Ok(SharedNode { node, agent, root })
    }

    /// One over a new store in memory.
    async fn in_memory(policy: &PolicyConfig) -> Result<SharedNode> {
        SharedNode::open(SqliteStorageEngine::open_in_memory().await?, policy).await
    }

    /// The record of a new person, which a server makes as root at their first sign-in, and which belongs to
    /// itself. It names its own id, so its `Ownership` follows in a second event.
    async fn new_person(&self, handle: &str) -> Result<EntityId> {
        let (kind, handle) = (identity::PrincipalKind::Human, handle.to_string());
        let trx = self.root.begin();
        let person = trx.create(&identity::Principal { kind, display_name: handle.clone(), handle }).await?;
        let id = person.id();
        person.add_components(Ownership { owner: Ref::new(id) }).await?;
        trx.commit().await?;
        Ok(id)
    }

    /// The context of the person whose record is `person`, signed in as `role`.
    async fn signed_in(&self, person: EntityId, role: Role) -> Result<Context> {
        let claims = JwtClaims {
            sub: person.to_base64(),
            roles: vec![role.name().into()],
            email: "person@example.test".into(),
            name: None,
            custom: serde_json::Map::new(),
        };
        let token = signing_keys()?.sign(&claims, Duration::from_hours(1))?;
        Ok(self.node.context_async(JwtContext::from_claims(claims, token)).await?)
    }

    /// A new person, signed in, with a project they made and its work, which they did in it themselves.
    async fn with_a_project(&self, handle: &str, checkout: &Checkout) -> Result<Person> {
        let id = self.new_person(handle).await?;
        let ctx = self.signed_in(id, Role::Person).await?;
        let uuid = Uuid::new_v4();
        let graph = ProjectGraph::create_owned(ctx.clone(), uuid, handle, id, handle, handle).await?;
        let task = work_in(&graph, checkout).await?;
        Ok(Person { id, ctx, uuid, graph, task })
    }

    /// Each record that belongs to `person`, as the root reads it.
    async fn records_of(&self, person: EntityId) -> Result<BTreeSet<EntityId>> {
        let every = self.root.fetch::<Ownership>(selecting(Predicate::True)).await?;
        let mut theirs = BTreeSet::new();
        for record in every {
            if record.owner()?.id()? == person {
                theirs.insert(record.id());
            }
        }
        Ok(theirs)
    }

    /// Each record that belongs to someone, and each project, principal, task and placed record, whether it
    /// does or not, as the root reads it, with the events it now ends in: a write to one of them, or one
    /// more, makes this another value.
    async fn holds(&self) -> Result<BTreeMap<EntityId, Clock>> {
        let mut held = BTreeMap::new();
        self.heads_of::<Ownership>(&mut held).await?;
        self.heads_of::<Project>(&mut held).await?;
        self.heads_of::<Principal>(&mut held).await?;
        self.heads_of::<Task>(&mut held).await?;
        self.heads_of::<Placement>(&mut held).await?;
        Ok(held)
    }

    async fn heads_of<C: Component>(&self, held: &mut BTreeMap<EntityId, Clock>) -> Result<()> {
        let records = self.root.fetch::<C>(selecting(Predicate::True)).await?;
        held.extend(records.iter().map(|record| (record.id(), record.entity().head())));
        Ok(())
    }
}

/// A person signed in to the shared node, and their project.
struct Person {
    /// Their own record, whose id their sign-in and their `Ownership` name.
    id: EntityId,
    ctx: Context,
    uuid: Uuid,
    graph: ProjectGraph,
    /// A task of their project.
    task: EntityId,
}

impl Person {
    /// The graph of `other`'s project on this person's context, got by the id of its record, which asks
    /// nothing of the node yet.
    fn reaching_into(&self, other: &Person) -> ProjectGraph {
        self.graph.graph_of_project(&listed(&other.graph))
    }
}

/// The ids of the records that `ctx` lists as `C`, of whichever project.
async fn listed_as<C: Component>(ctx: &Context) -> Result<BTreeSet<EntityId>> {
    Ok(ctx.fetch::<C>(selecting(Predicate::True)).await?.iter().map(View::id).collect())
}

/// Fails unless the policy refused what `result` is of: where it was done, and where anything else stopped it.
/// The policy looks at each component of a record in turn and gives the last one's refusal, so whether it is
/// of the record or of one of its components says nothing.
#[track_caller]
fn refused<T>(result: Result<T, ProjectGraphError>, what: &str) {
    let error = result.map(|_| ()).expect_err(what);
    let denied = match &error {
        ProjectGraphError::Retrieval(e) => match &**e {
            RetrievalError::AccessDenied(denied) => Some(denied),
            _ => None,
        },
        ProjectGraphError::Mutation(e) => match &**e {
            MutationError::AccessDenied(denied) => Some(denied),
            _ => None,
        },
        _ => None,
    };
    let by_policy = matches!(denied, Some(AccessDenied::ByPolicy(_) | AccessDenied::ModelDenied(_)));
    assert!(by_policy, "{what}: not refused by the policy: {error:?}");
}
