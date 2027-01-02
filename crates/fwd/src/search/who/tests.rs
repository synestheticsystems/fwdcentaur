use super::*;
use crate::search::made_up::{
    acting_as, agent, by_the_person_who_stands_in, command, in_the_session, in_the_shell_of, notes, stamped, HAND,
    LEAD, NAMELESS,
};
use crate::search_records::made_up::relation_of_a_word::make_relation;
use crate::search_records::made_up::two::{two, Two};
use ankurah::EntityId;
use fwd_core::intentions;
use fwd_core::model::{MessagePriority, RelationKind, RelationStatus, ScopeStatus};
use fwd_core::ops::{self, CreateDecision, CreateScope, CreateTask, MessageContext};
use fwd_core::project_graph::ProjectGraph;
use serde_json::json;

/// A task titled `title` in progress, which `by` files and starts, in `scope` where one is given.
async fn started(graph: &ProjectGraph, by: EntityId, title: &str, scope: Option<EntityId>) -> Result<EntityId> {
    let task = ops::create_task(graph, by, CreateTask { title: title.into(), scope, ..Default::default() }).await?;
    ops::start(graph, by, task, None).await?;
    Ok(task)
}

async fn scope(w: &Two, title: &str) -> Result<EntityId> {
    ops::create_scope(&w.alpha, w.ines, CreateScope { title: title.into(), ..Default::default() }).await
}

/// The active things of `who` as the crate is given them, each as its id, its kind and how it comes by it.
fn given(who: &WhoSearches) -> Option<Vec<String>> {
    who.with_searcher(|searcher| {
        let thing = |thing: &ActiveThing<'_>| format!("{} {} {:?}", thing.record, thing.kind.word(), thing.comes_by);
        searcher.session.map(|session| session.active.iter().map(thing).collect())
    })
}

/// By which name `who` is given to the crate, and none where it has no session or no name.
fn name(who: &WhoSearches) -> Option<String> {
    who.with_searcher(|searcher| searcher.session.and_then(|session| session.searcher.map(str::to_owned)))
}

/// Whether `who` is given to the crate as one outside every session, and none where nothing is known of it.
fn is_alone(who: &WhoSearches) -> Option<bool> {
    who.with_searcher(|searcher| searcher.session.map(|session| session.alone))
}

fn task(id: EntityId, comes_by: ComesBy<'_>) -> String {
    format!("{} task {comes_by:?}", id.to_base64())
}

/// Ines, a person, with a task in progress, and two agents of a session of Ines's with one each.
struct Quay {
    w: Two,
    ines_task: EntityId,
    lead_task: EntityId,
    hand: EntityId,
    hand_task: EntityId,
}

async fn quay() -> Result<Quay> {
    let w = two().await?;
    let (lead, hand) = (agent(&w.alpha, "quay-lead", LEAD).await?, agent(&w.alpha, "quay-hand", HAND).await?);
    let ines_task = started(&w.alpha, w.ines, "Paint the pier", None).await?;
    let lead_task = started(&w.alpha, lead, "Count the lanterns", None).await?;
    let hand_task = started(&w.alpha, hand, "Trim the wicks", None).await?;
    Ok(Quay { w, ines_task, lead_task, hand, hand_task })
}

/// A command that a person, or any of the agents, runs in a session whose agents are bound carries no stamp and acts
/// as no one. It stands on the session, and what the person has in hand does not bias it.
#[tokio::test]
async fn a_command_without_a_stamp_in_a_session_leans_on_the_session_and_not_on_the_persons_own_tasks() -> Result<()> {
    let q = quay().await?;
    let app = in_the_session(command(&q.w.alpha, q.w.ines).await?);
    let who = who_searches(&app).await?;
    let (lead, hand) = (ComesBy::Agent("quay-lead"), ComesBy::Agent("quay-hand"));
    assert_eq!(given(&who), Some(vec![task(q.lead_task, lead), task(q.hand_task, hand)]));
    assert_eq!(name(&who), None, "which of the agents ran it is not known");
    Ok(())
}

#[tokio::test]
async fn an_agent_stands_on_its_whole_session_by_its_name_and_one_that_has_none_yet_without_a_name() -> Result<()> {
    let q = quay().await?;
    let (alpha, ines) = (&q.w.alpha, q.w.ines);
    let hand_first = vec![task(q.hand_task, ComesBy::Searcher), task(q.lead_task, ComesBy::Agent("quay-lead"))];
    let by_stamp = who_searches(&stamped(alpha, ines, HAND, Some(q.hand)).await?).await?;
    assert_eq!((given(&by_stamp), name(&by_stamp).as_deref()), (Some(hand_first.clone()), Some("quay-hand")));
    // `--as` in a session, or out of any: the agent it names stands on its own.
    let by_name = who_searches(&in_the_session(acting_as(command(alpha, ines).await?, q.hand).await?)).await?;
    assert_eq!(by_name, by_stamp);

    let nameless = who_searches(&stamped(alpha, ines, NAMELESS, None).await?).await?;
    let others = vec![task(q.lead_task, ComesBy::Agent("quay-lead")), task(q.hand_task, ComesBy::Agent("quay-hand"))];
    assert_eq!((given(&nameless), name(&nameless)), (Some(others), None));
    Ok(())
}

#[tokio::test]
async fn a_person_outside_every_session_stands_on_their_own_work() -> Result<()> {
    let q = quay().await?;
    let who = who_searches(&by_the_person_who_stands_in(&q.w.alpha, q.w.ines).await?).await?;
    assert_eq!(given(&who), Some(vec![task(q.ines_task, ComesBy::Searcher)]));
    assert_eq!((name(&who).as_deref(), is_alone(&who)), (Some("ines"), Some(true)));
    let agents = who_searches(&acting_as(command(&q.w.alpha, q.w.ines).await?, q.hand).await?).await?;
    assert_eq!(is_alone(&agents), Some(false), "an agent is of its session, wherever its command runs");
    Ok(())
}

/// Where no agent of the session is bound in the project, every command that nothing names acts as the person, an
/// agent's among them.
#[tokio::test]
async fn a_command_that_nothing_names_stands_on_its_session_and_not_on_the_person_who_stands_in() -> Result<()> {
    let w = two().await?;
    let ines_task = started(&w.alpha, w.ines, "Paint the pier", None).await?;
    let nothing_names = in_the_session(by_the_person_who_stands_in(&w.alpha, w.ines).await?);
    let who = who_searches(&nothing_names).await?;
    assert_eq!((given(&who), name(&who)), (Some(vec![]), None), "no agent of the session is bound anywhere");

    let lead = agent(&w.beta, "quay-lead", LEAD).await?;
    let lead_task = started(&w.beta, lead, "Count the lanterns", None).await?;
    let who = who_searches(&nothing_names).await?;
    let in_beta = vec![task(lead_task, ComesBy::Agent("quay-lead"))];
    assert_eq!((given(&who), name(&who)), (Some(in_beta), None), "one is bound in the other project");

    let by_name = in_the_session(acting_as(command(&w.alpha, w.ines).await?, w.ines).await?);
    let who = who_searches(&by_name).await?;
    assert_eq!(given(&who), Some(vec![task(ines_task, ComesBy::Searcher)]), "`--as` names the person");
    Ok(())
}

/// A thread's command given no name is the thread's, never the person's, while no principal at work is bound to it in
/// the project too.
#[tokio::test]
async fn a_thread_that_no_principal_at_work_is_bound_to_searches_from_its_shell_as_it_does_by_the_tool() -> Result<()> {
    let w = two().await?;
    let (alpha, ines) = (&w.alpha, w.ines);
    started(alpha, ines, "Paint the pier", None).await?;
    let (quay, hand) = ("codex:t-quay/t-quay", "codex:t-quay/t-hand");
    let in_its_shell = |thread, bound| async move {
        let carries_it = stamped(alpha, ines, &format!("codex:t-quay/{thread}"), bound).await?;
        who_searches(&in_the_shell_of(carries_it, thread)?).await
    };
    // Where the CLI puts the person in the place of a caller that acts as no one, the daemon puts an id that no
    // principal has.
    let by_the_tool = |subject| async move {
        let acts_as_no_one = stamped(alpha, ines, subject, None).await?;
        who_searches(&App { me: EntityId::random(), me_handle: String::new(), ..acts_as_no_one }).await
    };

    let who = in_its_shell("t-quay", None).await?;
    assert_eq!((given(&who), name(&who)), (None, None), "no agent of its session is bound anywhere");
    assert_eq!(who, by_the_tool(quay).await?);

    let lead = agent(&w.beta, "quay-lead", quay).await?;
    let lead_task = started(&w.beta, lead, "Count the lanterns", None).await?;
    let who = in_its_shell("t-quay", None).await?;
    let its_own = vec![task(lead_task, ComesBy::Searcher)];
    assert_eq!((given(&who), name(&who)), (Some(its_own), None), "it is bound in the other project");
    assert_eq!(who, by_the_tool(quay).await?);
    let who = in_its_shell("t-hand", None).await?;
    let of_the_lead = vec![task(lead_task, ComesBy::Agent("quay-lead"))];
    assert_eq!((given(&who), name(&who)), (Some(of_the_lead), None), "another of its session is");
    assert_eq!(who, by_the_tool(hand).await?);

    ops::retire_principal(&w.beta, "quay-lead").await?;
    let who = in_its_shell("t-quay", None).await?;
    assert_eq!((given(&who), name(&who)), (Some(vec![]), None), "its principal there has retired");

    let pier = agent(alpha, "pier-lead", quay).await?;
    ops::retire_principal(alpha, "pier-lead").await?;
    let who = in_its_shell("t-quay", Some(pier)).await?;
    assert_eq!((given(&who), name(&who).as_deref()), (Some(vec![]), Some("pier-lead")), "one here has retired too");
    assert_eq!(who, who_searches(&stamped(alpha, ines, quay, Some(pier)).await?).await?);
    Ok(())
}

#[tokio::test]
async fn a_name_to_act_as_goes_before_the_thread_whose_shell_it_is_given_in() -> Result<()> {
    let q = quay().await?;
    let (alpha, ines) = (&q.w.alpha, q.w.ines);
    let thread = agent(alpha, "pier-lead", "codex:t-quay/t-quay").await?;
    started(alpha, thread, "Sweep the pier", None).await?;
    for named in [ines, q.hand] {
        let elsewhere = acting_as(command(alpha, ines).await?, named).await?;
        let in_its_shell = in_the_shell_of(acting_as(command(alpha, ines).await?, named).await?, "t-quay")?;
        assert_eq!(who_searches(&in_its_shell).await?, who_searches(&elsewhere).await?);
    }
    Ok(())
}

/// The daemon puts an id that no principal has in the place of a caller that acts as no one, and the CLI the person:
/// neither is asked for what is active.
#[tokio::test]
async fn one_of_whom_no_principal_is_known_has_no_session_and_one_that_holds_nothing_has_an_empty_one() -> Result<()> {
    let q = quay().await?;
    let (alpha, ines) = (&q.w.alpha, q.w.ines);
    for unknown in [
        command(alpha, ines).await?,
        App { me: EntityId::random(), me_handle: String::new(), ..command(alpha, ines).await? },
        stamped(alpha, ines, "codex:t9/main", None).await?,
    ] {
        let who = who_searches(&unknown).await?;
        assert_eq!((given(&who), &who.scopes), (None, &vec![]), "{:?}", unknown.subject);
        assert_eq!(who.with_searcher(|searcher| searcher.project.to_owned()), alpha.record().to_base64());
    }
    let idle = agent(alpha, "quay-idle", "codex:t1/main").await?;
    let who = who_searches(&stamped(alpha, ines, "codex:t1/main", Some(idle)).await?).await?;
    assert_eq!((given(&who), name(&who).as_deref()), (Some(vec![]), Some("quay-idle")));
    Ok(())
}

#[tokio::test]
async fn each_kind_of_active_thing_is_given_as_that_kind_with_how_the_session_comes_to_it() -> Result<()> {
    let w = two().await?;
    let (lead, hand) = (agent(&w.alpha, "quay-lead", LEAD).await?, agent(&w.alpha, "quay-hand", HAND).await?);
    let count = started(&w.alpha, hand, "Count the lanterns", None).await?;
    let asks = MessageContext { to: Some(w.ines.to_base64()), ..Default::default() };
    let question = ops::post_message(&w.alpha, hand, "How many are lit?", MessagePriority::Next, asks).await?;
    let intention = intentions::create(&w.alpha, lead, "Boats find the quay", String::new(), None).await?;
    intentions::assign(&w.alpha, lead, &intention, lead).await?;
    let lit = CreateDecision { title: "Lit at dusk".into(), propose: true, ..Default::default() };
    let decision = ops::create_decision(&w.alpha, hand, lit).await?;
    ops::link(&w.alpha, hand, RelationKind::Cites, count, decision, None, false, json!({})).await?;

    let who = who_searches(&stamped(&w.alpha, w.ines, HAND, Some(hand)).await?).await?;
    let expected = [
        task(count, ComesBy::Searcher),
        format!("{} question {:?}", question.to_base64(), ComesBy::Searcher),
        format!("{} intention {:?}", intention.0.id().to_base64(), ComesBy::Agent("quay-lead")),
        format!("{} decision {:?}", decision.to_base64(), ComesBy::WaitsOnThePerson),
    ];
    assert_eq!(given(&who).as_deref(), Some(&expected[..]));
    Ok(())
}

#[tokio::test]
async fn it_stands_in_the_scope_of_its_command_and_without_one_in_those_of_its_sessions_active_tasks() -> Result<()> {
    let w = two().await?;
    let (pier, mole, ended) =
        (scope(&w, "The pier").await?, scope(&w, "The mole").await?, scope(&w, "The quay").await?);
    let (lead, hand) = (agent(&w.alpha, "quay-lead", LEAD).await?, agent(&w.alpha, "quay-hand", HAND).await?);
    started(&w.alpha, lead, "Count the lanterns", Some(ended)).await?;
    started(&w.alpha, hand, "Trim the wicks", Some(mole)).await?;
    ops::set_scope_status(&w.alpha, ended, ScopeStatus::Done).await?;
    let ids = |scopes: &[EntityId]| scopes.iter().map(|scope| scope.to_base64()).collect::<Vec<_>>();

    let in_none = stamped(&w.alpha, w.ines, LEAD, Some(lead)).await?;
    assert_eq!(who_searches(&in_none).await?.scopes, ids(&[ended, mole]), "one that has ended stands in too");
    // A checkout that several scopes match gives the command none of them.
    let in_several = App { several: Some((None, vec![pier, mole])), ..in_none };
    assert_eq!(who_searches(&in_several).await?.scopes, ids(&[ended, mole]));
    let in_one = App { scope: Some(pier), several: None, ..in_several };
    assert_eq!(who_searches(&in_one).await?.scopes, ids(&[pier]), "its own stands alone");
    let unknown = App { scope: Some(pier), ..command(&w.alpha, w.ines).await? };
    let who = who_searches(&unknown).await?;
    assert_eq!((given(&who), who.scopes), (None, ids(&[pier])));
    Ok(())
}

#[tokio::test]
async fn what_may_be_active_and_could_not_be_read_is_counted_beside_the_answer_with_no_id() -> Result<()> {
    let w = two().await?;
    let lead = agent(&w.alpha, "quay-lead", LEAD).await?;
    let count = started(&w.alpha, lead, "Count the lanterns", None).await?;
    let app = stamped(&w.alpha, w.ines, LEAD, Some(lead)).await?;
    assert_eq!(who_searches(&app).await?.scopes, [] as [String; 0]);
    assert_eq!(notes(&app), [] as [String; 0], "all of it reads");

    for kind in ["depends_on", "worked_in"] {
        let to_nothing = (count, EntityId::random());
        make_relation(&w.alpha, lead, Some(kind), to_nothing, RelationStatus::Accepted).await?;
    }
    let rest = "that may be active for you could not be read, so this search may lean on less than you hold";
    let who = who_searches(&app).await?;
    assert_eq!(given(&who), Some(vec![task(count, ComesBy::Searcher)]), "the rest stands");
    assert_eq!(notes(&app), [format!("NOTE: 2 things {rest}")]);

    // With a scope of its own those of the tasks are not read.
    let in_one =
        App { scope: Some(scope(&w, "The pier").await?), ..stamped(&w.alpha, w.ines, LEAD, Some(lead)).await? };
    who_searches(&in_one).await?;
    assert_eq!(notes(&in_one), [format!("NOTE: 1 thing {rest}")]);
    Ok(())
}
