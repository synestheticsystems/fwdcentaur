use super::*;
use crate::records::*;
use ankurah_commons::cognition::Intention;
use ankurah_commons::text::Quotation;
use fwd_core::active_hours::past::{self, Counts, LeftOut, NotAllRecorded, Recorded, HOURS_PER_TRANSACTION};
use fwd_core::model::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

async fn person(graph: &ProjectGraph) -> Result<EntityId> {
    ops::ensure_principal(graph, "ada", "Ada", PrincipalKind::Human, None).await
}

/// A project of one agent, its own thread's, of the session `s1`.
async fn with_an_agent() -> Result<(ProjectGraph, EntityId)> {
    let [alpha, _] = two_over(SqliteStorageEngine::open_in_memory().await?).await?;
    let sam = agent(&alpha, "impl-sam", &ISSUER.session("s1"), "main").await?;
    Ok((alpha, sam))
}

/// The session, the hour after [`TEN`] and the migration of each record of an hour, in order, one for each
/// record.
async fn marked(graph: &ProjectGraph) -> Result<Vec<(String, i64, Option<String>)>> {
    let mut hours = Vec::new();
    for view in graph.all::<ActiveHourView>().await? {
        let mark = graph.component_of::<MigratedView>(&view).await?;
        let mark = mark.map(|mark| mark.migration()).transpose()?;
        assert_eq!((view.hour()? - TEN) % HOUR, 0, "an hour by its first millisecond");
        hours.push((view.session()?, (view.hour()? - TEN) / HOUR, mark));
    }
    hours.sort();
    Ok(hours)
}

/// The records that the past's are of `hours` of the session `id`, each marked with the word that the store
/// keeps.
fn of_the_past(id: &str, hours: impl IntoIterator<Item = i64>) -> Vec<(String, i64, Option<String>)> {
    hours.into_iter().map(|hour| (id.to_string(), hour, Some("past-hours".to_string()))).collect()
}

fn recorded_of(sessions: &[(&Session, usize, usize)], left_out: LeftOut) -> Recorded {
    let counts = |&(session, written, held): &(&Session, usize, usize)| (session.clone(), Counts { written, held });
    Recorded { sessions: sessions.iter().map(counts).collect(), left_out }
}

/// One hour for each thing an agent does that leaves who and when, which that alone shows: a person made what
/// the agent only edited or ended, and no other time that a record holds is in an hour of these. What shows no hour is beside them: what a migration made under the agent's
/// name, an edit that names no editor, a resolving taken back, a ruling that names the agent as its decider,
/// what a person and an agent of no session wrote, and what the agent of another project did there. A second
/// run writes nothing.
#[tokio::test]
async fn the_hours_of_the_past_are_written_once_from_who_wrote_what_and_when() -> Result<()> {
    let [alpha, beta] = two_over(SqliteStorageEngine::open_in_memory().await?).await?;
    let session = ISSUER.session("s1");
    let sam = agent(&alpha, "impl-sam", &session, "main").await?;
    let ada = person(&alpha).await?;
    let no_session =
        ops::add_principal(&alpha, "impl-tide", Some(AgentRole::Implementer), None, None, None, None).await?;
    let placed = || Placement { project: alpha.project() };

    commented(&alpha, sam, 0, None, None).await?;
    commented(&alpha, ada, 50, Some(edited(Some(sam), 1)), None).await?;
    commented(&alpha, ada, 50, None, Some(closed(sam, 2))).await?;
    make(&alpha, task(&alpha, sam, 3)).await?;
    make(&alpha, scope(&alpha, sam, 4)).await?;
    make(&alpha, anchor(&alpha, sam, 5)).await?;
    let quoted = Quotation { text: "No lost writes".into(), said: None, source: None };
    make(&alpha, (placed(), quoted, created(sam, 6))).await?;
    make(&alpha, relation(&alpha, RelationKind::TouchedBy, sam, 7, None)).await?;
    make(&alpha, relation(&alpha, RelationKind::AttachedTo, ada, 50, Some((sam, 8)))).await?;
    make(&alpha, decision(&alpha, sam, 9, None, None)).await?;
    make(&alpha, decision(&alpha, ada, 50, None, Some((sam, 10)))).await?;
    make(&alpha, (placed(), Intention {}, created(sam, 11))).await?;
    let intended = make(&alpha, (placed(), Intention {}, created(ada, 50))).await?;
    change(&alpha, intended, Some(edited(Some(sam), 12)), Some(closed(sam, 13))).await?;
    make(&alpha, (placed(), Memory {}, created(sam, 14))).await?;
    let remembered = make(&alpha, (placed(), Memory {}, created(ada, 50))).await?;
    change(&alpha, remembered, Some(edited(Some(sam), 15)), Some(closed(sam, 16))).await?;

    let mark = || Migrated { migration: "ankurah-0.10/hold-reason".into() };
    let (said, routing) = comment();
    make(&alpha, (placed(), said, created(sam, 20), routing, mark())).await?;
    make(&alpha, (task(&alpha, sam, 21), mark())).await?;
    commented(&alpha, sam, 17, Some(edited(None, 22)), None).await?;
    let open_again = commented(&alpha, ada, 50, None, Some(closed(sam, 23))).await?;
    ops::unresolve_message(&alpha, ada, open_again).await?;
    make(&alpha, decision(&alpha, ada, 50, Some((sam, 24)), None)).await?;
    commented(&alpha, no_session, 25, None, None).await?;
    let theirs = agent(&beta, "impl-sam", &session, "main").await?;
    commented(&beta, theirs, 26, None, None).await?;

    let first = past::record(&alpha).await?;
    assert_eq!(marked(&alpha).await?, of_the_past("kite7:s1", 0..=17));
    assert_eq!(first, recorded_of(&[(&session, 18, 18)], LeftOut::default()));
    assert!(beta.all::<ActiveHourView>().await?.is_empty(), "another project's are written there, by a run there");

    let again = past::record(&alpha).await?;
    assert_eq!(marked(&alpha).await?, of_the_past("kite7:s1", 0..=17));
    assert_eq!(again, recorded_of(&[(&session, 0, 18)], LeftOut::default()));
    assert_eq!(active_hours::of_session(&beta, &session, TEN).await?.len(), 18, "a reader finds them");
    Ok(())
}

/// An hour is written for the session by the key it has when the past is, whichever of its agents worked in it
/// and under whichever id of the session its principal is bound: that of a conversation recorded for the
/// session since. One that a command opened is written again under none of them, and counts as no hour of the
/// past, whichever of them it and a record of the past stand under.
#[tokio::test]
async fn an_hour_of_the_past_is_its_sessions_by_the_key_it_has_now() -> Result<()> {
    let [alpha, beta] = two_over(SqliteStorageEngine::open_in_memory().await?).await?;
    let (session, conversation) = (ISSUER.session("app-1"), ISSUER.session("c1"));
    active_hours::open(&alpha, &conversation, at(3)).await?;
    record_conversation(&beta, "c1", &session).await?;
    active_hours::open(&alpha, &session, at(4)).await?;
    let lead = agent(&alpha, "lead-ines", &conversation, "main").await?;
    let helper = agent(&alpha, "impl-sam", &session, "a1").await?;
    let other = agent(&alpha, "impl-tide", &ISSUER.session("s2"), "main").await?;
    for (by, hours) in [(lead, [0, 1, 3]), (helper, [1, 2, 4]), (other, [1, 3, 4])] {
        for hour in hours {
            make(&alpha, task(&alpha, by, hour)).await?;
        }
    }

    let recorded = past::record(&alpha).await?;
    let other = ISSUER.session("s2");
    assert_eq!(recorded, recorded_of(&[(&session, 3, 3), (&other, 3, 3)], LeftOut::default()));
    let opened = [("kite7:app-1", 4), ("kite7:c1", 3)].map(|(id, hour)| (id.to_string(), hour, None));
    let past = [of_the_past("kite7:app-1", 0..=2), of_the_past("kite7:s2", [1, 3, 4])];
    let mut all = [opened.to_vec(), past.concat()].concat();
    all.sort();
    assert_eq!(marked(&alpha).await?, all);

    // A command that ran beside a run may have opened an hour that the run wrote, under either id: a record of
    // each kind is an hour that a command opened.
    let hour_of = |named: &Session, hour: i64| ActiveHour {
        project: alpha.project(),
        session: named.to_string(),
        hour: TEN + hour * HOUR,
    };
    let mark = Migrated { migration: "past-hours".into() };
    make(&alpha, (hour_of(&conversation, 6), mark)).await?;
    all.extend(of_the_past("kite7:c1", [6]));
    for (named, hour) in [(&session, 1), (&conversation, 2), (&session, 6)] {
        make(&alpha, hour_of(named, hour)).await?;
        all.push((named.to_string(), hour, None));
    }
    all.sort();
    let again = past::record(&alpha).await?;
    assert_eq!(again, recorded_of(&[(&session, 0, 1), (&other, 0, 3)], LeftOut::default()));
    assert_eq!(marked(&alpha).await?, all, "a run writes no hour again");
    Ok(())
}

/// What a run says is of every session that the project holds an hour of the past of, by what it holds: also of
/// one whose only act was taken back since, as a resolving is, and of one that lost an act among others, as an
/// edit that another's replaced; and of none whose hours commands opened. An hour recorded under a conversation's own id is its session's once the
/// conversation is recorded for one, and stands under that id alone where it is recorded for two.
#[tokio::test]
async fn a_run_says_what_the_project_holds_of_a_session_whose_acts_were_taken_back() -> Result<()> {
    let (alpha, sam) = with_an_agent().await?;
    let ada = person(&alpha).await?;
    let tide = agent(&alpha, "impl-tide", &ISSUER.session("s2"), "main").await?;
    let ines = agent(&alpha, "lead-ines", &ISSUER.session("c1"), "main").await?;
    let resolved = commented(&alpha, ada, 50, None, Some(closed(sam, 0))).await?;
    let reworded = commented(&alpha, ada, 50, Some(edited(Some(tide), 1)), None).await?;
    make(&alpha, task(&alpha, tide, 2)).await?;
    make(&alpha, task(&alpha, ines, 3)).await?;
    active_hours::open(&alpha, &ISSUER.session("s3"), at(0)).await?;
    let (s1, s2, c1, app) = (ISSUER.session("s1"), ISSUER.session("s2"), ISSUER.session("c1"), ISSUER.session("app-1"));
    let first = past::record(&alpha).await?;
    assert_eq!(first, recorded_of(&[(&s1, 1, 1), (&s2, 2, 2), (&c1, 1, 1)], LeftOut::default()));
    let all = marked(&alpha).await?;

    ops::unresolve_message(&alpha, ada, resolved).await?;
    ops::edit_message(&alpha, ada, reworded, "At two minutes?").await?;
    record_conversation(&alpha, "c1", &app).await?;
    let again = past::record(&alpha).await?;
    assert_eq!(again, recorded_of(&[(&s1, 0, 1), (&s2, 0, 2), (&app, 0, 1)], LeftOut::default()));

    let (project, conversation) = (alpha.project(), "c1".to_string());
    let record = SessionConversation { project, conversation, session: "app-2".into(), first_carried: None };
    make(&alpha, record).await?;
    let again = past::record(&alpha).await?;
    assert_eq!(again, recorded_of(&[(&s1, 0, 1), (&s2, 0, 2), (&c1, 0, 1)], LeftOut::default()));
    assert_eq!(marked(&alpha).await?, all, "no run changes what is recorded");
    Ok(())
}

/// A principal bound under a conversation that is recorded for two sessions has its hours written for neither,
/// and is counted with them, each principal and each of its hours for itself where two are so bound and worked in
/// one hour; every other principal's are written.
#[tokio::test]
async fn the_hours_of_a_principal_whose_conversation_is_two_sessions_are_left_out_and_counted() -> Result<()> {
    let (alpha, sam) = with_an_agent().await?;
    let disputed = agent(&alpha, "impl-tide", &ISSUER.session("c1"), "main").await?;
    let disputed_too = agent(&alpha, "impl-wren", &ISSUER.session("c1"), "a1").await?;
    agent(&alpha, "impl-reed", &ISSUER.session("c1"), "a2").await?;
    for session in ["app-1", "app-2"] {
        let (project, conversation) = (alpha.project(), "c1".to_string());
        let record = SessionConversation { project, conversation, session: session.into(), first_carried: None };
        make(&alpha, record).await?;
    }
    for (by, hour) in [(disputed, 0), (disputed, 1), (disputed_too, 1), (sam, 1), (sam, 2)] {
        make(&alpha, task(&alpha, by, hour)).await?;
    }

    let recorded = past::record(&alpha).await?;
    let left_out = LeftOut { principals: 2, hours: 3 };
    assert_eq!(recorded, recorded_of(&[(&ISSUER.session("s1"), 2, 2)], left_out));
    assert_eq!(marked(&alpha).await?, of_the_past("kite7:s1", [1, 2]));
    Ok(())
}

/// A run that the store refuses half way keeps the transactions before, says how many hours are missing and
/// why, and the next run writes those alone.
#[tokio::test]
async fn a_run_that_ended_half_way_is_completed_by_the_next() -> Result<()> {
    let store = SqliteStorageEngine::open_in_memory().await?;
    let pool = store.pool().clone();
    let [alpha, beta] = two_over(store).await?;
    let sam = agent(&alpha, "impl-sam", &ISSUER.session("s1"), "main").await?;
    let hours = HOURS_PER_TRANSACTION as i64 + 50;
    let trx = alpha.begin();
    for hour in 0..hours {
        trx.create(&relation(&alpha, RelationKind::RelatesTo, sam, hour, None)).await?;
    }
    trx.commit().await?;
    // The table of the hours comes with the first of them, which a command opens in another project.
    active_hours::open(&beta, &ISSUER.session("s1"), TEN).await?;
    let on_the_store = |sql: String| {
        let pool = pool.clone();
        async move { anyhow::Ok(pool.get().await?.with_connection(move |c| Ok(c.execute_batch(&sql)?)).await?) }
    };
    on_the_store(format!(
        r#"CREATE TRIGGER "refuse" BEFORE INSERT ON "activehour"
           WHEN (SELECT count(*) FROM "activehour") > {HOURS_PER_TRANSACTION}
           BEGIN SELECT RAISE(ABORT, 'no more'); END"#
    ))
    .await?;

    let refused = past::record(&alpha).await.expect_err("the store takes no more");
    let NotAllRecorded { missing, shown, refused } = refused.downcast_ref().expect("says what is missing");
    assert_eq!((*missing, *shown), (50, hours as usize));
    assert!(format!("{refused:?}").contains("no more"), "{refused:?}");
    assert_eq!(marked(&alpha).await?, of_the_past("kite7:s1", 0..HOURS_PER_TRANSACTION as i64));

    on_the_store(r#"DROP TRIGGER "refuse""#.into()).await?;
    let completed = past::record(&alpha).await?;
    assert_eq!(completed, recorded_of(&[(&ISSUER.session("s1"), 50, hours as usize)], LeftOut::default()));
    assert_eq!(marked(&alpha).await?, of_the_past("kite7:s1", 0..hours));
    Ok(())
}

/// A transaction that the store kept and whose commit was answered with an error is no failure: what is said
/// of it is read from the store, and the run goes on to the next. That one is refused here, since the graph
/// writes nothing after such an answer, and the run ends with its error and not with the first one's.
#[tokio::test]
async fn hours_the_store_kept_are_written_whatever_their_commit_answered() -> Result<()> {
    let (alpha, sam) = with_an_agent().await?;
    let session = ISSUER.session("s1");
    make(&alpha, task(&alpha, sam, 0)).await?;
    let answers = Arc::new(AtomicU64::new(0));
    let recorded = past::record(&answering_with_an_error(&alpha, &answers)).await?;
    assert_eq!(answers.load(Ordering::Relaxed), 1, "the commit was answered with an error");
    assert_eq!(recorded, recorded_of(&[(&session, 1, 1)], LeftOut::default()));
    assert_eq!(marked(&alpha).await?, of_the_past("kite7:s1", [0]));

    let in_one = HOURS_PER_TRANSACTION as i64;
    let trx = alpha.begin();
    for hour in 1..=in_one + 50 {
        trx.create(&relation(&alpha, RelationKind::RelatesTo, sam, hour, None)).await?;
    }
    trx.commit().await?;
    let refused = past::record(&answering_with_an_error(&alpha, &answers)).await.expect_err("the second is refused");
    assert_eq!(answers.load(Ordering::Relaxed), 2, "the first was answered with an error");
    let NotAllRecorded { missing, refused, .. } = refused.downcast_ref().expect("says what is missing");
    assert_eq!(*missing, 50);
    assert!(matches!(refused, Some(ProjectGraphError::WritesStopped)), "{refused:?}");
    assert_eq!(marked(&alpha).await?, of_the_past("kite7:s1", 0..=in_one));
    Ok(())
}

/// `graph`, whose next commit that the store keeps is answered with an error, which `answers` counts: another
/// connection is up each time its gate asks. It writes nothing after that.
fn answering_with_an_error(graph: &ProjectGraph, answers: &Arc<AtomicU64>) -> ProjectGraph {
    let (connections, answers) = (AtomicU64::new(0), answers.clone());
    let another = move || Some(connections.fetch_add(1, Ordering::Relaxed));
    graph.clone().with_write_gate(another, move || {
        answers.fetch_add(1, Ordering::Relaxed);
    })
}
