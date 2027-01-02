//! Whose search a command is that is typed in the shell of a Codex thread with neither `--as` nor FWD_AS: the thread's,
//! whoever is bound to it, and never the person's. That one is refused while two principals at work are bound to the
//! thread is held with the thread's other commands (`codex_shell`).

use crate::hosted::Hosted;
use crate::{found, ines, search, task, Ran};
use anyhow::Result;
use fwd_core::model::{ActiveHourView, AgentRole};
use fwd_core::ops;
use fwd_core::project_graph::ProjectGraph;

const IN_ITS_SHELL: [(&str, &str); 2] = [("CODEX_SESSION_ID", "t-quay"), ("CODEX_THREAD_ID", "t-quay")];

/// What a search for lanterns answers in `format` with `env` set.
fn asked(hosted: &Hosted, format: &str, env: [(&str, &str); 2]) -> Result<Ran> {
    let ran = Ran::of(search(hosted, format, &["lanterns"]).envs(env).output()?)?;
    assert_eq!(ran.code, Some(0), "{}", ran.said);
    Ok(ran)
}

/// Files a task that the person has in progress, and waits until the person's own search leans on it.
async fn the_person_counts_lanterns(hosted: &Hosted, graph: &ProjectGraph) -> Result<()> {
    let count = task(graph, "Count the lanterns").await?;
    ops::start(graph, ines(graph).await?, count, None).await?;
    found(hosted, &["lanterns"], "held by you").await?;
    Ok(())
}

/// Each is answered as one of whom nothing is known, which makes no principal and opens the hour of its own session
/// alone.
#[tokio::test]
async fn a_thread_nobody_is_bound_to_searches_as_an_unnamed_claude_code_agent_does() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let graph = &client.graph;
    the_person_counts_lanterns(&hosted, graph).await?;
    let known = ops::principals(graph).await?.len();

    let stamp = [("FWD_CLAUDE_SESSION", "s1"), ("FWD_CLAUDE_AGENT", "main")];
    for format in ["text", "json"] {
        let (thread, claudes) = (asked(&hosted, format, IN_ITS_SHELL)?, asked(&hosted, format, stamp)?);
        assert_eq!((&thread.printed, &thread.said), (&claudes.printed, &claudes.said));
        assert!(thread.printed.contains("Count the lanterns"), "{}", thread.printed);
        assert!(!thread.printed.contains("held by you"), "{}", thread.printed);
        assert!(thread.printed.contains(", for a searcher that is not known, in no scope"), "{}", thread.printed);
    }

    assert_eq!(ops::principals(graph).await?.len(), known);
    let hours = graph.all::<ActiveHourView>().await?;
    let mut at_work = hours.iter().map(|hour| hour.session()).collect::<Result<Vec<_>, _>>()?;
    at_work.sort();
    at_work.dedup();
    assert_eq!(at_work, ["claude-code:s1", "codex:t-quay"]);
    drop(client);
    hosted.stop().await
}

#[tokio::test]
async fn a_thread_whose_principal_has_retired_searches_as_that_one() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let graph = &client.graph;
    the_person_counts_lanterns(&hosted, graph).await?;
    let (role, thread) = (Some(AgentRole::Implementer), Some("codex:t-quay/t-quay"));
    ops::add_principal(graph, "pier-hand", role, None, None, None, thread).await?;
    ops::retire_principal(graph, "pier-hand").await?;

    let printed = asked(&hosted, "text", IN_ITS_SHELL)?.printed;
    let as_that_one = ", for pier-hand in no scope, with nothing active in your session";
    assert!(printed.contains(as_that_one) && printed.contains("Count the lanterns"), "{printed}");
    assert!(!printed.contains("held by you"), "{printed}");
    drop(client);
    hosted.stop().await
}
