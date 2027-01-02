use super::*;
use crate::{common, Cli};
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::EntityId;
use clap::CommandFactory;
use fwd_core::active_hours;
use fwd_core::memories::{self, Actor, NewMemory};
use fwd_core::model::{AgentRole, MessagePriority, PrincipalKind, SessionConversation};
use fwd_core::ops::{self, CreateTask, MessageContext};
use fwd_core::{durable, now_ms};
use uuid::Uuid;

/// The subject of the own thread of the session `s1`, whose issuer no source holds.
const LEAD: &str = "kite7:s1/main";

/// The moment an answer is printed as of, earlier than any reading of the clock.
const NOW: i64 = 1_794_606_769_000;

fn s1() -> Session {
    Agent::read(LEAD).expect("an agent's subject").session().clone()
}

/// A thing used at each of `uses` (work, a touch and a mention), or whose uses could not be read, and as old
/// as `age` says.
fn thing(
    kind: HeldKind,
    title: Option<&str>,
    uses: Option<(i64, Option<i64>, Option<i64>)>,
    age: Option<(usize, UseKind)>,
) -> HeldThing {
    HeldThing {
        id: EntityId::random(),
        kind,
        title: title.map(str::to_string),
        uses: uses.map(|(work, touch, mention)| LastUses { work, touch, mention }),
        age: age.map(|(active_hours, given_by)| Age { active_hours, given_by }),
    }
}

/// Each thing is printed with its last uses, its answer and its age, in the session's active hours and by the
/// clock since the one use that gives the age, also where a later one does not; by kind, the oldest to the
/// session first, and after them what is not known, which is counted so and has no age, and is given with its
/// last uses where those are known. How many of each kind there are of each answer is said
/// of every kind in JSON, and in text of the answers there are.
#[test]
fn each_thing_is_printed_by_its_age_and_what_is_not_known_has_none() {
    let ago = |hours: i64| NOW - hours * HOUR_MS;
    let (old, older) = (ago(50), ago(99));
    let touched = thing(HeldKind::Memory, Some("Touched"), Some((older, Some(old), None)), Some((3, UseKind::Touch)));
    let named = thing(HeldKind::Memory, Some("Named"), Some((older, None, Some(ago(2)))), Some((10, UseKind::Mention)));
    let forgotten = thing(HeldKind::Memory, Some("Let go"), Some((older, None, None)), Some((25, UseKind::Work)));
    let untitled = thing(HeldKind::Memory, None, None, None);
    let asked =
        thing(HeldKind::Question, Some("Is it\ncapped?"), Some((old, None, Some(ago(2)))), Some((9, UseKind::Work)));
    let without_hours = thing(HeldKind::ActiveTask, Some("Cap it"), Some((old, None, None)), None);
    let waiting = thing(HeldKind::WaitingTask, Some("Log it"), Some((older, None, None)), Some((40, UseKind::Work)));
    let given = [&untitled, &touched, &waiting, &forgotten, &without_hours, &named, &asked].map(Clone::clone);
    let held = HeldBySession::new(s1(), given.to_vec());

    let json = held.as_json(NOW);
    let printed = |thing: &HeldThing| {
        let things = json["things"].as_array().expect("a list");
        things.iter().find(|printed| printed["id"] == thing.id.to_base64()).expect("is printed").clone()
    };
    assert_eq!(
        printed(&named),
        json!({
            "id": named.id.to_base64(), "kind": "memory", "title": "Named", "fading": "fades",
            "age": {"active_hours": 10, "clock_hours": 2, "given_by": "mention"},
            "last_uses": {"work": older, "touch": null, "mention": named.uses.expect("its uses").mention},
        })
    );
    assert_eq!(printed(&touched)["age"], json!({"active_hours": 3, "clock_hours": 50, "given_by": "touch"}));
    assert_eq!(printed(&asked)["age"], json!({"active_hours": 9, "clock_hours": 50, "given_by": "work"}));
    assert_eq!(printed(&without_hours)["age"], Value::Null);
    assert_eq!(printed(&without_hours)["last_uses"], json!({"work": old, "touch": null, "mention": null}));
    assert_eq!(printed(&forgotten)["age"], json!({"active_hours": 25, "clock_hours": 99, "given_by": "work"}));
    assert_eq!(
        printed(&untitled),
        json!({
            "id": untitled.id.to_base64(), "kind": "memory", "title": null, "fading": "not_known",
            "age": null, "last_uses": null,
        })
    );
    let of = |stands: usize, fades: usize, forgotten: usize, not_known: usize| json!({"stands": stands, "fades": fades, "forgotten": forgotten, "not_known": not_known});
    assert_eq!(
        json["counts"],
        json!({
            "question": of(0, 1, 0, 0), "active_task": of(0, 0, 0, 1), "waiting_task": of(1, 0, 0, 0),
            "intention": of(0, 0, 0, 0), "memory": of(1, 1, 1, 1),
        })
    );
    assert_eq!(json["session"], "kite7:s1");

    let id = |thing: &HeldThing| short_id(&thing.id);
    let lines = [
        "What the session kite7:s1 holds, each thing by its age in the session's active hours".to_string(),
        "Questions: 1 (fades 1)".to_string(),
        format!("  {} fades, 9 active hours old by work (50 hours by the clock); last worked on 2d ago, mentioned 2h ago: Is it capped?", id(&asked)),
        "Active tasks: 1 (not known 1)".to_string(),
        format!("  {} not known; last worked on 2d ago: Cap it", id(&without_hours)),
        "Waiting tasks: 1 (stands 1)".to_string(),
        format!("  {} stands, 40 active hours old by work (99 hours by the clock); last worked on 4d ago: Log it", id(&waiting)),
        "Intentions: 0".to_string(),
        "Memories: 4 (stands 1, fades 1, forgotten 1, not known 1)".to_string(),
        format!("  {} forgotten, 25 active hours old by work (99 hours by the clock); last worked on 4d ago: Let go", id(&forgotten)),
        format!("  {} fades, 10 active hours old by mention (2 hours by the clock); last worked on 4d ago, mentioned 2h ago: Named", id(&named)),
        format!("  {} stands, 3 active hours old by touch (50 hours by the clock); last worked on 4d ago, touched 2d ago: Touched", id(&touched)),
        format!("  {} not known: (its title could not be read)", id(&untitled)),
    ];
    assert_eq!(held.as_text(NOW), lines.join("\n"));
    let in_json: Vec<_> = json["things"].as_array().expect("a list").iter().map(|t| t["id"].clone()).collect();
    let in_text = [&asked, &without_hours, &waiting, &forgotten, &named, &touched, &untitled];
    assert_eq!(in_json, in_text.map(|thing| thing.id.to_base64()));
}

/// A thing that is one hour old, by the session's hours and by the clock, is said to be `1 active hour old`.
#[test]
fn one_hour_is_said_in_the_singular() {
    let asked =
        thing(HeldKind::Question, Some("Is it capped?"), Some((NOW - HOUR_MS, None, None)), Some((1, UseKind::Work)));
    assert_eq!(
        thing_text(&asked, NOW),
        format!(
            "  {} stands, 1 active hour old by work (1 hour by the clock); last worked on 1h ago: Is it capped?",
            short_id(&asked.id)
        )
    );
}

/// A thing whose record keeps a time as far back as a time can be is printed with the hours that can be told,
/// and one whose record keeps a time still to come is 0 hours old by the clock.
#[test]
fn a_time_that_no_clock_gave_is_printed_all_the_same() {
    for (work, hours, ago) in
        [(i64::MIN, i64::MAX / HOUR_MS, format!("{}d ago", i64::MAX / HOUR_MS / 24)), (i64::MAX, 0, "just now".into())]
    {
        let asked =
            thing(HeldKind::Question, Some("Is it capped?"), Some((work, None, None)), Some((3, UseKind::Work)));
        assert_eq!(thing_json(&asked, NOW)["age"]["clock_hours"], hours);
        let text = thing_text(&asked, NOW);
        assert!(text.contains(&format!("({hours} hours by the clock); last worked on {ago}: ")), "{text}");
    }
}

#[test]
fn the_help_of_session_does_not_name_the_command() {
    let mut cli = Cli::command();
    let help = cli.find_subcommand_mut("session").expect("the command").render_long_help().to_string();
    assert!(help.contains("stop-check") && !help.contains("fading"), "{help}");
}

/// On a store that holds more records than SQLite takes values in one statement (`common`), what a session
/// holds is read by any name of the session, while the store holds no memory, no mention, no active hour and
/// no record of a conversation, and once it holds each.
#[tokio::test]
async fn what_a_session_holds_is_read_on_a_store_too_large_to_read_whole() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let node = durable::open(store).await?;
    let graph = ProjectGraph::ensure(node.context_async(DEFAULT_CONTEXT).await?, Uuid::new_v4(), "widgets").await?;
    let omar = ops::ensure_principal(&graph, "omar", "Omar", PrincipalKind::Human, None).await?;
    let lead = ops::add_principal(&graph, "lead-ines", Some(AgentRole::Lead), None, None, None, Some(LEAD)).await?;
    // What a store in use holds: a question with a reply, a task with a comment, and a relation.
    let next = MessagePriority::Next;
    let asking = MessageContext { asks_project: true, ..Default::default() };
    let question = ops::post_message(&graph, lead, "Is it capped?", next, asking).await?;
    let reply = MessageContext { reply_to: Some(question), ..Default::default() };
    ops::post_message(&graph, omar, "At thirty seconds.", next, reply).await?;
    let task = ops::create_task(&graph, omar, CreateTask { title: "Cap it".into(), ..Default::default() }).await?;
    ops::start(&graph, lead, task, None).await?;
    let on_task = || MessageContext { task_id: Some(task), ..Default::default() };
    ops::post_message(&graph, omar, "By Friday.", next, on_task()).await?;
    let said = ops::post_message(&graph, omar, "Is it written down?", next, on_task()).await?;
    ops::add_step(&graph, omar, task, said).await?;
    cap.lower().await?;

    let read = async |name: &str| HeldBySession::read(&graph, &SessionName::parse(name)?, false).await;
    let answers = |held: &HeldBySession| held.things.iter().map(|t| (t.kind, t.fading())).collect::<Vec<_>>();
    let stand = [(HeldKind::Question, Fading::Stands), (HeldKind::ActiveTask, Fading::Stands)];
    assert_eq!(answers(&read("s1").await?), stand);
    assert_eq!(answers(&read("kite7:s1").await?), stand);

    let learned = NewMemory { title: "Reads alone are retried", why: "a write was made twice", description: "" };
    memories::create(&graph, &Actor::read(&graph, lead, Holder::Agent(LEAD)).await?, learned).await?;
    for hour in 1..=25 {
        active_hours::open(&graph, &s1(), now_ms() + hour * HOUR_MS).await?;
    }
    ops::post_message(&graph, lead, &format!("As [[{}]] asks.", question.to_base64()), next, on_task()).await?;
    let (project, conversation) = (graph.project(), "c1".to_string());
    let trx = graph.begin();
    trx.create(&SessionConversation { project, conversation, session: "s1".into(), first_carried: None }).await?;
    trx.commit().await?;
    let held = read("c1").await?;
    assert_eq!(held.session, s1(), "a conversation's id names the session it is recorded for");
    let fade = [(HeldKind::Question, Fading::Fades), (HeldKind::ActiveTask, Fading::Fades)];
    assert_eq!(answers(&held), [fade[0], fade[1], (HeldKind::Memory, Fading::Forgotten)]);
    Ok(())
}
