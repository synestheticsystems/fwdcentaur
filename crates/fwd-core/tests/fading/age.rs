use super::*;

/// The hour of the use counts 0 and each active hour that begins after it one more, whatever lies between
/// them: the rest of an hour, a weekend, or an hour worked without a command.
#[tokio::test]
async fn a_things_age_is_the_active_hours_begun_since_the_hour_it_was_last_used() -> Result<()> {
    let graph = project().await?;
    // When the thing was used, then the session's commands after that, each with the thing's age once it ran.
    let cases = [
        ("the next hour", at(FRIDAY, 10, 50), vec![(at(FRIDAY, 10, 59), 0), (at(FRIDAY, 11, 10), 1)]),
        ("a weekend", at(FRIDAY, 17, 30), vec![(at(MONDAY, 9, 5), 1), (at(MONDAY, 9, 59), 1), (at(MONDAY, 10, 0), 2)]),
        ("an hour worked without a command", at(FRIDAY, 10, 50), vec![(at(FRIDAY, 12, 10), 1)]),
        ("the last moment of an hour", at(FRIDAY, 11, 0) - 1, vec![(at(FRIDAY, 11, 0), 1)]),
    ];
    for (n, (case, used, commands)) in cases.into_iter().enumerate() {
        let session = ISSUER.session(&format!("s{n}"));
        runs_a_command(&graph, &session, MAIN, used).await?;
        assert_eq!(age_in(&graph, &session, used).await?, 0, "{case}: as it is used");
        for (command, age) in commands {
            runs_a_command(&graph, &session, MAIN, command).await?;
            assert_eq!(age_in(&graph, &session, used).await?, age, "{case}: after the command at {command}");
        }
    }
    Ok(())
}

/// One read of the hours, from the oldest use on, gives each of several things its own age: that of a use
/// the person made in an hour in which no agent ran a command, and of one later than every active hour,
/// among them.
#[tokio::test]
async fn things_used_at_different_times_are_aged_by_the_same_hours() -> Result<()> {
    let graph = project().await?;
    let session = ISSUER.session("s1");
    for hour in [9, 10, 11, 14] {
        runs_a_command(&graph, &session, MAIN, at(FRIDAY, hour, 5)).await?;
    }
    let hours = active_hours::of_session(&graph, &session, at(FRIDAY, 9, 30)).await?;
    for (used, age) in [((9, 30), 3), ((10, 0), 2), ((12, 20), 1), ((14, 0), 0), ((16, 40), 0)] {
        assert_eq!(fading::age(at(FRIDAY, used.0, used.1), &hours), age, "used at {used:?}");
    }
    Ok(())
}

/// Two records of one hour, as two first commands at once make them, age a thing by one hour, and the row that
/// the person's view of the session shows of it.
#[tokio::test]
async fn an_hour_recorded_twice_counts_once() -> Result<()> {
    let graph = project().await?;
    let session = ISSUER.session("s1");
    let trx = graph.begin();
    for _ in 0..2 {
        let hour = at(FRIDAY, 11, 0);
        trx.create(&ActiveHour { project: graph.project(), session: session.to_string(), hour }).await?;
    }
    trx.commit().await?;
    assert_eq!(age_in(&graph, &session, at(FRIDAY, 10, 50)).await?, 1);

    let subject = Some(format!("{session}/{MAIN}"));
    let lead =
        ops::add_principal(&graph, "lead-sam", Some(AgentRole::Lead), None, None, None, subject.as_deref()).await?;
    asked_at(&graph, lead, at(FRIDAY, 10, 50)).await?;
    let document = session_view::read(&graph, "s1", Reader::Identity("tester")).await?.document("");
    let ages: Vec<_> = document.sections.iter().flat_map(List::rows).map(|row| row.age.clone()).collect();
    assert_eq!(ages, [Some(RowAge { active_hours: 1, last_use: "2026-11-13T10:50:00Z".into() })]);
    Ok(())
}

/// A thing that two sessions hold, used in both in one hour, ages in the one that goes on working and not in
/// the other, however many days pass.
#[tokio::test]
async fn a_session_whose_agents_run_no_command_ages_nothing() -> Result<()> {
    let graph = project().await?;
    let (idle, working) = (ISSUER.session("idle"), ISSUER.session("working"));
    let used = at(FRIDAY, 10, 50);
    for session in [&idle, &working] {
        runs_a_command(&graph, session, MAIN, used).await?;
    }
    for day in [FRIDAY + DAY, MONDAY] {
        for hour in 9..17 {
            runs_a_command(&graph, &working, MAIN, at(day, hour, 15)).await?;
        }
    }
    assert_eq!(age_in(&graph, &working, used).await?, 16);
    assert_eq!(age_in(&graph, &idle, used).await?, 0);
    Ok(())
}

/// An hour in which a subagent alone ran a command ages what its session holds, and one in which three
/// subagents and the session's own thread ran some is one hour.
#[tokio::test]
async fn an_hour_a_subagent_worked_ages_what_the_whole_session_holds() -> Result<()> {
    let graph = project().await?;
    let session = ISSUER.session("s1");
    let used = at(FRIDAY, 10, 50);
    runs_a_command(&graph, &session, MAIN, used).await?;
    runs_a_command(&graph, &session, "a1", at(FRIDAY, 11, 20)).await?;
    assert_eq!(age_in(&graph, &session, used).await?, 1);
    for (minute, agent) in [(5, "a1"), (10, "a2"), (15, "a3"), (20, MAIN)] {
        runs_a_command(&graph, &session, agent, at(FRIDAY, 12, minute)).await?;
    }
    assert_eq!(age_in(&graph, &session, used).await?, 2);
    Ok(())
}
