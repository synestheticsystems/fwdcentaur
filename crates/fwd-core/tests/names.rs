//! What a typed name names: a principal's name is a convenience label that several principals of a
//! project may share, and one rule reads every name typed for a principal, within the project,
//! refusing a name several share with each of them listed by id, what it is and the scopes its work
//! is in, never guessing (docs/design/agents-and-inbox.md, "A principal's name"; docs/DECISIONS.md,
//! D107 and D110).

use ankurah::{policy::DEFAULT_CONTEXT, EntityId};
use ankurah_commons::messaging::MessageView;
use ankurah_commons::records::CreatedView;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::former_ids::FormerIds;
use fwd_core::messages::MessageParts;
use fwd_core::model::*;
use fwd_core::naming::{self, Named, Refused};
use fwd_core::ops::{self, CreateScope, CreateTask, MessageContext};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::routing;

/// The graph of a project alone in a store in memory.
async fn project() -> Result<ProjectGraph> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    Ok(ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "test").await?)
}

/// A principal named `handle` made beside any other of that name, as two clients naming themselves
/// at once can leave, or a person's `fwd init` after an agent took the person's name: nothing
/// forbids a second principal a name, and `fwd principal add` names the one it finds.
async fn made(graph: &ProjectGraph, handle: &str, kind: PrincipalKind, role: Option<AgentRole>) -> Result<EntityId> {
    let trx = graph.begin();
    let id = trx
        .create(&Principal {
            project: graph.project(),
            kind,
            handle: handle.into(),
            display_name: handle.into(),
            auth_subject: None,
            agent_role: role,
            active: true,
            member: Some(true),
            subject: None,
            succeeded_by: None,
            serves: None,
            // Stamped as `fwd principal add` stamps the agent it names.
            last_active: Some(fwd_core::now_ms()),
        })
        .await?
        .id();
    trx.commit().await?;
    Ok(id)
}

/// The first eight characters of an id, as a refusal lists a principal.
fn short(id: EntityId) -> String {
    id.to_base64().chars().take(8).collect()
}

/// The refusal a name met, as its sentence.
fn refused(result: Result<Option<PrincipalView>>) -> String {
    let e = result.expect_err("a name several principals share is refused");
    e.downcast_ref::<Refused>().map(|r| r.0.clone()).unwrap_or_else(|| panic!("not a refusal of a shared name: {e:#}"))
}

/// Two candidates as a refusal lists them, in the order of their ids.
fn two(a: (EntityId, &str), b: (EntityId, &str)) -> String {
    let (first, second) = if a.0.to_base64() < b.0.to_base64() { (a, b) } else { (b, a) };
    format!("{}: {}; {}: {}", short(first.0), first.1, short(second.0), second.1)
}

async fn named(graph: &ProjectGraph, name: &str) -> Result<Option<EntityId>> {
    Ok(naming::principal_named(graph, name, None).await?.map(|p| p.id()))
}

#[tokio::test]
async fn a_name_one_principal_has_names_it_as_its_id_does() -> Result<()> {
    let graph = project().await?;
    let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
    let alice = ops::add_principal(&graph, "impl-alice", Some(AgentRole::Implementer), None, None, None, None).await?;
    assert_eq!(named(&graph, "impl-alice").await?, Some(alice));
    assert_eq!(named(&graph, "@impl-alice").await?, Some(alice), "the at-sign is optional");
    assert_eq!(named(&graph, " impl-alice ").await?, Some(alice), "and so are the spaces around it");
    assert_eq!(named(&graph, &alice.to_base64()).await?, Some(alice), "its whole id names it");
    assert_eq!(named(&graph, &short(alice)).await?, Some(alice), "and so do its first eight characters");
    assert_eq!(named(&graph, "Impl-Alice").await?, None, "a name is matched as it is written");
    // Every command that takes a name reads it so: the principal commands take the id as well.
    assert_eq!(ops::set_role(&graph, &short(alice), AgentRole::Reviewer, None).await?, alice);
    assert_eq!(
        ops::add_principal(&graph, &alice.to_base64(), Some(AgentRole::Implementer), None, None, Some(alice), None)
            .await?,
        alice
    );
    let principals = ops::principals(&graph).await?;
    assert!(!naming::shows_scopes(&principals, "impl-alice"), "a name no other principal has shows bare in a picker");

    // The name is impl-alice's alone: whoever else adds it, a person or an agent naming itself
    // (acting as no principal yet), is told whose it is and to choose another, and no second
    // principal is made, so a second agent never becomes the first one's user (D110, D112).
    let taken = format!(
        "the name `impl-alice` is taken: {} (implementer, in no scope) has it in this project, and only that principal, acting as itself (`--as` or FWD_AS naming it), adds itself again, to come back or to change its role; choose a name no other principal of this project has, as every agent does (a role and a qualifier reads well: `implementer-replication`; docs/DECISIONS.md, D110)",
        short(alice)
    );
    for acting in [Some(daniel), None] {
        let added =
            ops::add_principal(&graph, "@impl-alice", Some(AgentRole::Reviewer), None, None, acting, None).await;
        assert_eq!(added.unwrap_err().to_string(), taken, "acting as {acting:?}");
    }
    let added = ops::add_principal(&graph, &short(alice), None, None, None, Some(daniel), None).await;
    assert_eq!(added.unwrap_err().to_string(), taken, "named by its id, it is still hers");
    assert_eq!(naming::by_name(&ops::principals(&graph).await?, "impl-alice", None).len(), 1, "no second");
    assert_eq!(ops::role_of(&graph.get::<PrincipalView>(alice).await?), Some(AgentRole::Implementer), "nor a new role");
    Ok(())
}

#[tokio::test]
async fn a_name_no_principal_has_names_no_one_and_each_command_says_how_one_is_made() -> Result<()> {
    let graph = project().await?;
    ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
    assert_eq!(named(&graph, "nobody").await?, None);
    assert_eq!(named(&graph, "abc").await?, None, "too short to start an id");
    let principals = ops::principals(&graph).await?;
    assert!(matches!(naming::resolve(&principals, "nobody", None, &FormerIds::default()), Named::NoOne));
    assert_eq!(
        ops::set_role(&graph, "nobody", AgentRole::Implementer, None).await.unwrap_err().to_string(),
        "no principal of this project is named `nobody`: an agent names itself and selects its role at once, `fwd principal add nobody --role implementer`"
    );
    assert_eq!(
        ops::retire_principal(&graph, "nobody").await.unwrap_err().to_string(),
        "no one in this project has the handle `@nobody`"
    );
    assert_eq!(
        ops::person_by_handle(&graph, "nobody").await.unwrap_err().to_string(),
        "no one in this project has the handle `@nobody`"
    );
    Ok(())
}

#[tokio::test]
async fn a_name_two_principals_share_is_refused_listing_each_by_id_role_and_the_scopes_of_its_work() -> Result<()> {
    let graph = project().await?;
    let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
    let one = ops::add_principal(&graph, "implementer", Some(AgentRole::Implementer), None, None, None, None).await?;
    let other = made(&graph, "implementer", PrincipalKind::Agent, Some(AgentRole::Reviewer)).await?;

    // Each one's scopes come from its work, the latest first: `one` made Replication and works a task
    // there; `other` made no scope and is assigned no task, and only comments, on that task and on the
    // scope Anchoring, last where the id is the greater, so that the ids alone would give the reverse.
    let a_moment = || tokio::time::sleep(std::time::Duration::from_millis(5));
    let replication =
        ops::create_scope(&graph, one, CreateScope { title: "Replication".into(), ..Default::default() }).await?;
    let anchoring =
        ops::create_scope(&graph, daniel, CreateScope { title: "Anchoring".into(), ..Default::default() }).await?;
    a_moment().await;
    let task = ops::create_task(&graph, daniel, CreateTask { title: "Replicate".into(), ..Default::default() }).await?;
    ops::claim(&graph, one, task, replication).await?;
    let on_scope = MessageContext { scope_id: Some(anchoring), ..Default::default() };
    let on_task = MessageContext { task_id: Some(task), ..Default::default() };
    let mut commented = [(replication, "Replication", on_task), (anchoring, "Anchoring", on_scope)];
    commented.sort_by_key(|(scope, ..)| *scope);
    for (_, _, on) in commented.clone() {
        ops::post_message(&graph, other, "the anchors drift", MessagePriority::Later, on).await?;
        a_moment().await;
    }
    let [(earlier, earlier_named, _), (later, later_named, _)] = commented;
    let loaded = naming::Loaded::of(&graph, &[one, other]).await?;
    assert_eq!(naming::scopes_of(one, &loaded.work()), vec![replication]);
    assert_eq!(naming::scopes_of(other, &loaded.work()), vec![later, earlier]);
    let daniels = vec![replication, anchoring];
    assert_eq!(naming::scopes_of(daniel, &loaded.work()), daniels, "the task he made is worked in the first");

    let expected = format!(
        "2 principals of this project are named `implementer` ({}); give one's id, or its first eight characters, in place of the name",
        two((one, "implementer, in Replication"), (other, &format!("reviewer, in {later_named} and {earlier_named}")))
    );
    assert_eq!(refused(naming::principal_named(&graph, "@implementer", None).await), expected);
    let principals = ops::principals(&graph).await?;
    assert!(
        matches!(naming::resolve(&principals, "implementer", None, &FormerIds::default()), Named::Shared(ref s) if s.len() == 2)
    );
    assert!(naming::shows_scopes(&principals, "implementer"), "a picker shows the scopes beside a repeated name");
    assert!(!naming::shows_scopes(&principals, "dnorman"));

    // The id names one of them, whole or by its first eight characters, wherever a name is taken.
    assert_eq!(named(&graph, &other.to_base64()).await?, Some(other));
    assert_eq!(named(&graph, &short(one)).await?, Some(one));
    // Every command refuses the name, and `principal add` makes no third principal of it.
    for refusal in [
        ops::set_role(&graph, "implementer", AgentRole::Implementer, None).await.unwrap_err(),
        ops::retire_principal(&graph, "implementer").await.unwrap_err(),
        ops::add_principal(&graph, "implementer", Some(AgentRole::Implementer), None, None, None, None)
            .await
            .unwrap_err(),
    ] {
        assert_eq!(refusal.to_string(), expected);
    }
    assert_eq!(naming::by_name(&ops::principals(&graph).await?, "implementer", None).len(), 2);

    // A mention by the shared name refuses the post, listing them; the id's start names one.
    let posted =
        ops::post_message(&graph, daniel, "ping @implementer", MessagePriority::Later, MessageContext::default()).await;
    assert_eq!(posted.unwrap_err().to_string(), format!("refused: {expected}"));
    let written = format!("ping @{}", short(other));
    let m = ops::post_message(&graph, daniel, &written, MessagePriority::Later, MessageContext::default()).await?;
    let (_, message): (PlacementView, MessageView) = graph.get(m).await?;
    assert_eq!(message.content()?, format!("ping [[{}]]", other.to_base64()), "stored by id");

    // A question whose `to` holds the shared handle, as an older build wrote one, asks neither.
    let to_handle = MessageContext { to: Some("implementer".into()), ..Default::default() };
    let asked = ops::post_message(&graph, daniel, "which of you?", MessagePriority::Later, to_handle).await?;
    let plan = routing::plan_for_message(&graph, &graph.get::<(PlacementView, MessageParts)>(asked).await?).await?;
    assert!(
        plan.iter().all(|p| p.notification_type != NotificationType::QuestionAsked),
        "a handle two principals share addresses neither: {:?}",
        plan.iter().map(|p| (p.recipient, p.notification_type)).collect::<Vec<_>>()
    );

    // The mention search offers the principals that belong whose name starts with what is typed,
    // and writes a shared name's mention by the start of the id, which posting reads back.
    let offered: Vec<EntityId> =
        naming::mentionable(&principals, "IMPL", 8, fwd_core::now_ms()).iter().map(|p| p.id()).collect();
    let mut both = vec![one, other];
    both.sort();
    assert_eq!(offered, both, "without regard to case, by name, then by id");
    let view = |id: EntityId| principals.iter().find(|p| p.id() == id).expect("a principal of the project");
    assert_eq!(naming::mention_of(&principals, view(other)), format!("@{}", short(other)));
    assert_eq!(naming::mention_of(&principals, view(daniel)), "@dnorman");

    // A principal in many scopes is listed with three of them and a count of the rest.
    let several = naming::by_name(&principals, "implementer", None);
    let scopes = |_| ["A", "B", "C", "D", "E"].map(String::from).to_vec();
    assert!(naming::refusal("implementer", &several, false, scopes).contains(": implementer, in A, B, C and 2 more"));
    Ok(())
}

/// A comment a migration made names as its author whom the record it was made from leads to, who may
/// never have written it, so it says nothing of where that principal works: neither that its task's
/// scope is the latest, nor that its scope is one of the principal's at all.
#[tokio::test]
async fn a_comment_a_migration_made_is_no_work_of_the_author_it_names() -> Result<()> {
    let graph = project().await?;
    let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
    let one = ops::add_principal(&graph, "implementer", Some(AgentRole::Implementer), None, None, None, None).await?;
    let scope = async |title: &str| {
        ops::create_scope(&graph, daniel, CreateScope { title: title.into(), ..Default::default() }).await
    };
    let (anchoring, replication, search) =
        (scope("Anchoring").await?, scope("Replication").await?, scope("Search").await?);
    let made = CreateTask { title: "Anchor".into(), scope: Some(anchoring), ..Default::default() };
    let task = ops::create_task(&graph, one, made).await?;
    let on = |on: MessageContext| ops::post_message(&graph, one, "the anchors drift", MessagePriority::Later, on);
    // Each a moment after the one before, so that the order is that of the times and not of the ids.
    let a_moment = || tokio::time::sleep(std::time::Duration::from_millis(5));
    a_moment().await;
    on(MessageContext { scope_id: Some(replication), ..Default::default() }).await?;
    a_moment().await;
    let on_task = on(MessageContext { task_id: Some(task), ..Default::default() }).await?;
    a_moment().await;
    let on_scope = on(MessageContext { scope_id: Some(search), ..Default::default() }).await?;
    let scopes = async || -> Result<Vec<EntityId>> {
        Ok(naming::scopes_of(one, &naming::Loaded::of(&graph, &[one]).await?.work()))
    };
    assert_eq!(scopes().await?, vec![search, anchoring, replication], "as its own comments they count");

    let trx = graph.begin();
    for comment in [on_task, on_scope] {
        let comment: PlacementView = graph.get(comment).await?;
        trx.edit(&comment)?.add_components(Migrated { migration: "ankurah-0.10/hold-reason".into() }).await?;
    }
    trx.commit().await?;
    assert_eq!(scopes().await?, vec![replication, anchoring], "the task it made still counts, by when it was made");

    // Only the marked comments are left out, and not what else is written about the same things.
    a_moment().await;
    on(MessageContext { task_id: Some(task), ..Default::default() }).await?;
    assert_eq!(scopes().await?, vec![anchoring, replication], "its own comment on the task of a marked one counts");
    a_moment().await;
    on(MessageContext { scope_id: Some(search), ..Default::default() }).await?;
    assert_eq!(scopes().await?, vec![search, anchoring, replication], "and its own on the scope of the other");
    Ok(())
}

#[tokio::test]
async fn a_retired_principal_is_named_still_and_counts_among_those_sharing_its_name() -> Result<()> {
    let graph = project().await?;
    ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
    let old = ops::add_principal(&graph, "builder", Some(AgentRole::Implementer), None, None, None, None).await?;
    ops::retire_principal(&graph, "builder").await?;
    assert_eq!(named(&graph, "builder").await?, Some(old), "retired, it is still named");
    // Its name stays its own: another caller cannot bring it back, nor take the name.
    let taken = ops::add_principal(&graph, "builder", Some(AgentRole::Implementer), None, None, None, None).await;
    let taken = taken.unwrap_err().to_string();
    let whose = format!("the name `builder` is taken: {} (implementer, retired, in no scope) has it", short(old));
    assert!(taken.starts_with(&whose), "{taken}");
    assert_eq!(
        ops::add_principal(&graph, "builder", None, None, None, Some(old), None).await?,
        old,
        "principal add, acting as it, brings it back"
    );
    ops::retire_principal(&graph, "builder").await?;

    let new = made(&graph, "builder", PrincipalKind::Agent, Some(AgentRole::Implementer)).await?;
    let principals = ops::principals(&graph).await?;
    let offered: Vec<EntityId> =
        naming::mentionable(&principals, "build", 8, fwd_core::now_ms()).iter().map(|p| p.id()).collect();
    assert_eq!(offered, vec![new], "the mention search offers only principals that belong");
    assert_eq!(
        refused(naming::principal_named(&graph, "builder", None).await),
        format!(
            "2 principals of this project are named `builder` ({}); give one's id, or its first eight characters, in place of the name",
            two((old, "implementer, retired, in no scope"), (new, "implementer, in no scope"))
        ),
        "never the active one in its place"
    );
    Ok(())
}

#[tokio::test]
async fn a_person_and_an_agent_sharing_a_name_are_told_apart_only_where_a_command_takes_a_person() -> Result<()> {
    let graph = project().await?;
    let person = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
    ops::join(&graph, person).await?; // as `fwd init` makes its person belong
    let agent = made(&graph, "dnorman", PrincipalKind::Agent, Some(AgentRole::Implementer)).await?;
    assert_eq!(
        refused(naming::principal_named(&graph, "dnorman", None).await),
        format!(
            "2 principals of this project are named `dnorman` ({}); give one's id, or its first eight characters, in place of the name",
            two((person, "person, in no scope"), (agent, "implementer, in no scope"))
        ),
        "--as, --to, --for and task assign take either, so they refuse it"
    );
    // A ruling is a person's, and the CLI's own person is found among people.
    assert_eq!(ops::person_by_handle(&graph, "@dnorman").await?, person);
    assert_eq!(
        naming::principal_named(&graph, "dnorman", Some(PrincipalKind::Human)).await?.map(|p| p.id()),
        Some(person)
    );
    assert_eq!(ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?, person);
    // Naming the agent by its id still works where either is taken.
    assert_eq!(ops::set_role(&graph, &short(agent), AgentRole::Reviewer, None).await?, agent);
    // An agent whose name only an agent has is refused as a decider, as before.
    ops::add_principal(&graph, "triage-bot", Some(AgentRole::Triage), Some(ops::Serves::ProjectWide), None, None, None)
        .await?;
    let err = ops::person_by_handle(&graph, "triage-bot").await.unwrap_err().to_string();
    assert!(err.contains("`@triage-bot` is an agent, not a person"), "{err}");
    Ok(())
}

/// An agent whose name turned out to be shared renames itself (`fwd principal rename`) and is
/// named by a name again: it keeps its id, so its role, the agent bound to it, what it made and
/// said and its inbox stay its own, and what names it by its id shows the new name; the name it
/// left names the other principal alone. A name another principal has, or one that names another
/// by its id, is refused with that principal listed, and a person is not renamed here (task
/// u-nZCXww; docs/design/agents-and-inbox.md, "A principal's name").
#[tokio::test]
async fn an_agent_renames_itself_and_keeps_its_id_and_everything_that_refers_to_it() -> Result<()> {
    let graph = project().await?;
    let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
    let subject = "claude-code:s1/a1";
    let one = ops::add_principal(&graph, "implementer", Some(AgentRole::Implementer), None, None, None, Some(subject))
        .await?;
    let other = made(&graph, "implementer", PrincipalKind::Agent, Some(AgentRole::Reviewer)).await?;
    let alice =
        ops::add_principal(&graph, "impl-alice", Some(AgentRole::Implementer), None, Some("Alice"), None, None).await?;

    // Under the shared name `one` made a task and commented on it, Daniel named it by its id, and a
    // question waits unread in its inbox.
    let task = ops::create_task(&graph, one, CreateTask { title: "Replicate".into(), ..Default::default() }).await?;
    let on_task = MessageContext { task_id: Some(task), ..Default::default() };
    let said = ops::post_message(&graph, one, "started", MessagePriority::Later, on_task).await?;
    let naming_it = format!("over to @{}", short(one));
    let mention =
        ops::post_message(&graph, daniel, &naming_it, MessagePriority::Later, MessageContext::default()).await?;
    let waiting = ops::create_notification(
        &graph,
        one,
        NotificationType::QuestionAsked,
        MessagePriority::Now,
        serde_json::json!({"type": "Message", "id": mention.to_base64()}),
        serde_json::json!({"actor_id": daniel.to_base64(), "why": "addressee"}),
    )
    .await?;
    refused(naming::principal_named(&graph, "implementer", None).await);

    assert_eq!(ops::rename_principal(&graph, one, "@implementer-replication").await?, one);
    assert_eq!(named(&graph, "implementer-replication").await?, Some(one), "the new name names it");
    assert_eq!(named(&graph, "implementer").await?, Some(other), "and the old one names the other alone");
    let renamed: PrincipalView = graph.get(one).await?;
    assert_eq!(renamed.handle()?, "implementer-replication");
    assert_eq!(renamed.display_name()?, "implementer-replication", "the display name, which was the name, follows");
    assert_eq!(ops::role_of(&renamed), Some(AgentRole::Implementer), "its role stays");
    assert_eq!(renamed.subject()?.as_deref(), Some(subject), "and so does the agent bound to it");
    assert_eq!(graph.get::<TaskView>(task).await?.created_by()?.id()?, one);
    assert_eq!(graph.get::<(PlacementView, CreatedView)>(said).await?.1.by()?.id()?, one);
    let unread: Vec<EntityId> = ops::inbox(&graph, one, true).await?.iter().map(|n| n.id()).collect();
    assert_eq!(unread, vec![waiting], "its inbox is its own still");
    let content = graph.get::<(PlacementView, MessageView)>(mention).await?.1.content()?;
    assert_eq!(ops::render_references(&graph, &content).await?, "over to @implementer-replication");
    let principals = ops::principals(&graph).await?;
    assert!(!naming::shows_scopes(&principals, "implementer-replication"), "a picker shows it bare");
    assert_eq!(ops::rename_principal(&graph, one, "implementer-replication").await?, one, "its own name again");

    // A display name given apart from the name stays.
    ops::rename_principal(&graph, alice, "impl-alice-2").await?;
    assert_eq!(graph.get::<PrincipalView>(alice).await?.display_name()?, "Alice");

    // A name another principal has is refused, listing it, and so is one that names another by
    // its id; the name stays as it was.
    let refusal = |result: Result<EntityId>| result.expect_err("refused").to_string();
    let choose = "choose a name no other principal of this project has, as every agent does (a role and a qualifier reads well: `implementer-replication`; docs/DECISIONS.md, D110)";
    assert_eq!(
        refusal(ops::rename_principal(&graph, alice, "implementer").await),
        format!(
            "the name `implementer` is taken: {} (reviewer, in no scope) has it in this project; {choose}",
            short(other)
        )
    );
    let third = made(&graph, "implementer", PrincipalKind::Agent, Some(AgentRole::Reviewer)).await?;
    let (first, second) = if other.to_base64() < third.to_base64() { (other, third) } else { (third, other) };
    assert_eq!(
        refusal(ops::rename_principal(&graph, alice, "implementer").await),
        format!(
            "the name `implementer` is taken: {} (reviewer, in no scope) and {} (reviewer, in no scope) have it in this project; {choose}",
            short(first),
            short(second)
        )
    );
    assert_eq!(
        refusal(ops::rename_principal(&graph, alice, &short(one)).await),
        format!(
            "`{0}` names {0} (implementer, in no scope) by its id, wherever a name is typed; choose a name that starts no principal's id and that no other principal of this project has (a role and a qualifier reads well: `implementer-replication`)",
            short(one)
        )
    );
    assert_eq!(
        refusal(ops::rename_principal(&graph, daniel, "daniel").await),
        "`@dnorman` is a person, whose name is the handle `fwd init` recorded on this machine, by which every command finds them: `fwd principal rename` renames the agent the command acts as"
    );
    assert_eq!(refusal(ops::rename_principal(&graph, alice, " @ ").await), "a name cannot be blank");
    assert_eq!(graph.get::<PrincipalView>(alice).await?.handle()?, "impl-alice-2");
    Ok(())
}

/// What a name names by the steps of the rule that no former id changes (`naming::settled`), and
/// the names that are left for the former ids to decide. Of the first the rule answers alike with
/// no former ids and with former ids that would give the name to another principal; of the second
/// its answer is theirs to change. The page, which holds no former ids, gives the first at once
/// and waits for the daemon's reading of the second.
#[tokio::test]
async fn what_the_principals_settle_of_a_name_is_the_rules_answer_whatever_the_former_ids_hold() -> Result<()> {
    let graph = project().await?;
    let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
    let carol = made(&graph, "carol", PrincipalKind::Human, None).await?;
    let alice = ops::add_principal(&graph, "impl-alice", Some(AgentRole::Implementer), None, None, None, None).await?;
    let one = ops::add_principal(&graph, "implementer", Some(AgentRole::Implementer), None, None, None, None).await?;
    let other = made(&graph, "implementer", PrincipalKind::Agent, Some(AgentRole::Reviewer)).await?;
    let principals = ops::principals(&graph).await?;
    // A reading as what it says and whom it names, in the order of their ids.
    fn said(named: Named) -> (&'static str, Vec<EntityId>) {
        let (says, mut whom): (_, Vec<EntityId>) = match named {
            Named::One(p) => ("one", vec![p.id()]),
            Named::NoOne => ("no one", vec![]),
            Named::Shared(several) => ("shared", several.iter().map(|p| p.id()).collect()),
            Named::Started(several) => ("started", several.iter().map(|p| p.id()).collect()),
        };
        whom.sort();
        (says, whom)
    }
    // Former ids of Carol's, whom none of the names below names: one that is the name itself, and
    // one that starts with it.
    let whole_for = |name: &str| -> FormerIds { [(naming::bare(name).to_string(), carol)].into_iter().collect() };
    let starting_with = |name: &str| -> FormerIds {
        let more = &EntityId::random().to_base64()[..8];
        [(format!("{}{more}", naming::bare(name)), carol)].into_iter().collect()
    };
    let resolved = |name: &str, kind, former: &FormerIds| said(naming::resolve(&principals, name, kind, former));

    // Settled: a principal's name, its at-sign and the spaces around it optional; its whole id; a
    // name two share; and, where a person is asked for, a person's name.
    let whole = alice.to_base64();
    let (mut shared, people) = (vec![one, other], Some(PrincipalKind::Human));
    shared.sort();
    for (name, kind, settled) in [
        ("impl-alice", None, ("one", vec![alice])),
        (" @impl-alice ", None, ("one", vec![alice])),
        (whole.as_str(), None, ("one", vec![alice])),
        ("implementer", None, ("shared", shared)),
        ("dnorman", people, ("one", vec![daniel])),
    ] {
        assert_eq!(
            naming::settled(&principals, name, kind).map(|settled| said(settled.into())),
            Some(settled.clone()),
            "{name}"
        );
        for former in [FormerIds::default(), whole_for(name), starting_with(name)] {
            assert_eq!(resolved(name, kind, &former), settled, "{name}, whatever the former ids: {former:?}");
        }
    }

    // Left for the former ids: a name no principal has, an id no principal has, the start of a
    // principal's id, and, where a person is asked for, an agent's name and its whole id.
    let (start, stranger) = (&whole[..8], EntityId::random().to_base64());
    for (name, kind) in
        [("nobody", None), (stranger.as_str(), None), (start, None), ("impl-alice", people), (&whole, people)]
    {
        assert!(naming::settled(&principals, name, kind).is_none(), "{name}");
    }
    // And they decide. A name no principal has names no one, or the principal that had it as its
    // id; the start of one principal's id names that principal, or neither of two once another
    // had an id that starts so.
    for name in ["nobody", stranger.as_str()] {
        assert_eq!(resolved(name, None, &FormerIds::default()), ("no one", vec![]), "{name}");
        assert_eq!(resolved(name, None, &whole_for(name)), ("one", vec![carol]), "{name}");
    }
    assert_eq!(resolved(start, None, &FormerIds::default()), ("one", vec![alice]));
    let mut both = vec![alice, carol];
    both.sort();
    assert_eq!(resolved(start, None, &starting_with(start)), ("started", both));
    for name in ["impl-alice", &whole] {
        assert_eq!(resolved(name, people, &FormerIds::default()), ("no one", vec![]), "{name}");
        assert_eq!(resolved(name, people, &whole_for(name)), ("one", vec![carol]), "{name}");
    }
    // So the former ids are read for an agent's name where a person is asked for, and not where
    // anyone is, whom it names already.
    assert_eq!(naming::former_id_start(&principals, "@impl-alice", people), Some("impl-alice"));
    assert_eq!(naming::former_id_start(&principals, "@impl-alice", None), None);
    Ok(())
}
