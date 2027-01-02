//! What the two tools that read what a thread's session holds in every project, `context` and `session_fading`,
//! answer a thread in a project that no principal bound to it is in: each makes its principal there first, and answers
//! it as that one. The same commands in a thread's shell are in codex_shell/elsewhere.rs.

use super::*;
use std::collections::BTreeSet;

/// Makes the project `other`, which the scratch daemon hosts beside `mcp`.
fn makes_another_project(s: &Scratch) -> Result<()> {
    let root = s.dir.path().join("other");
    std::fs::create_dir(&root)?;
    git(&root, &["init", "-q", "-b", "main"])?;
    git(&root, &["remote", "add", "origin", "git@example.com:t/other.git"])?;
    s.output_in(&root, &["init", "--name", "other", "--handle", "tester"], &[])?.map_err(|why| anyhow!("{why}"))?;
    Ok(())
}

/// The name of the one principal of `mcp` that is bound to `t`.
fn named(s: &Scratch, t: &Thread) -> Result<Value> {
    match &s.bound_to(&t.subject())?[..] {
        [one] => Ok(one["handle"].clone()),
        bound => Err(anyhow!("not one: {bound:?}")),
    }
}

/// The project and the name of each principal that `context` gives the holdings of.
fn holders(context: &Value) -> Vec<(&Value, &Value)> {
    let principals = context["principals"].as_array().unwrap_or_else(|| panic!("no principals: {context}"));
    principals.iter().map(|one| (&one["project"]["name"], &one["name"])).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_bound_in_another_project_alone_is_named_by_its_first_read_and_given_what_it_holds_there() -> Result<()>
{
    let s = Scratch::new()?;
    makes_another_project(&s)?;
    let ready = s.json(&["task", "create", "Name the page"])?["record"]["id"].clone();
    let client = s.client().await?;
    for (tool, id) in [
        ("context", "019f2d3a-0000-7000-8000-0000000000e1"),
        ("session_fading", "019f2d3a-0000-7000-8000-0000000000e2"),
    ] {
        let t = Thread::top(id);
        let in_other = json!({"project": "other", "title": format!("Retry for {tool}")});
        let task = made(&ok(&client, &t, "task_create", in_other).await?);
        ok(&client, &t, "task_start", json!({"project": "other", "id": task})).await?;
        let learned =
            json!({"project": "other", "title": format!("It serves {tool}"), "why": "a write was made twice"});
        let memory = made(&ok(&client, &t, "memory_create", learned).await?);
        assert!(s.bound_to(&t.subject())?.is_empty(), "it has called nothing in this project");

        let answer = ok(&client, &t, tool, json!({})).await?;
        let name = named(&s, &t)?;
        if tool == "context" {
            assert_eq!(answer["state"], "bound", "{answer}");
            assert_eq!(holders(&answer), [(&json!("mcp"), &name), (&json!("other"), &name)], "{answer}");
            for held in [&json!(task), &json!(memory), &ready] {
                assert!(answer.to_string().contains(&held.to_string()), "{held} is not in {answer}");
            }
        } else {
            assert_eq!(answer["session"], json!(format!("codex:{}", t.session)));
            let things: BTreeSet<_> =
                answer["things"].as_array().into_iter().flatten().filter_map(|thing| thing["id"].as_str()).collect();
            assert_eq!(things, BTreeSet::from([task.as_str(), memory.as_str()]), "{answer}");
        }
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_bound_in_no_project_is_named_by_its_first_read_and_holds_nothing() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let (one, other) =
        (Thread::top("019f2d3a-0000-7000-8000-0000000000e3"), Thread::top("019f2d3a-0000-7000-8000-0000000000e4"));
    let context = ok(&client, &one, "context", json!({})).await?;
    assert_eq!(context["state"], "bound", "{context}");
    assert_eq!(holders(&context), [(&json!("mcp"), &named(&s, &one)?)], "{context}");
    let records = context["principals"][0]["sections"].as_array().into_iter().flatten();
    assert!(records.clone().count() > 0, "{context}");
    assert!(records.into_iter().all(|section| section["records"] == json!([])), "{context}");

    let ages = ok(&client, &other, "session_fading", json!({})).await?;
    assert_eq!((&ages["session"], &ages["things"]), (&json!(format!("codex:{}", other.session)), &json!([])));
    named(&s, &other)?;
    Ok(())
}
