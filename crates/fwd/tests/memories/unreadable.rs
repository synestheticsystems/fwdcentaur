use super::*;
use ankurah::property::Ref;
use ankurah_commons::records::{Created, Description, Reason, Title};
use fwd_core::model::{Memory, Placement, RelationStatus};
use fwd_core::rules::short_id;
use relation_of_a_word::make_relation;

/// The end of a memory by a word that this build does not know, as a later one may store it.
fn ended_unknown() -> Closed {
    Closed { closed: Some(Timestamp::from_unix_millis(1)), by: None, outcome: Some("paused".into()), reason: None }
}

/// A memory a later build ended with a word this build does not know is on no list, and each says so; and
/// so does writing down another that says the same, which it does not stop, by an agent of another session
/// too.
#[tokio::test]
async fn memories_that_could_not_be_read_are_said_where_none_is_listed() -> Result<()> {
    let s = Scratch::new()?;
    let leads = s.memory(LEAD, RETRY)?;
    s.end(&leads, ended_unknown()).await?;

    for (flag, which) in
        [(None, "attached to you"), (Some("--session"), "attached to your session"), (Some("--all"), "of this project")]
    {
        for (format, answer) in [("json", "[]\n".to_string()), ("text", format!("no memory {which} can be read\n"))] {
            let args: Vec<&str> = ["--format", format, "memory", "list"].into_iter().chain(flag).collect();
            let out = s.run(&s.widgets, LEAD, &args)?;
            assert_eq!(String::from_utf8_lossy(&out.stdout), answer);
            let said = String::from_utf8_lossy(&out.stderr);
            let counted = format!("fwd: 1 memory {which} could not be read, {}\n", short(&leads));
            assert!(said.contains(&counted), "{said}");
        }
    }

    let create = ["--format", "json", "memory", "create", RETRY, "--why", WHY];
    let out = s.run(&s.widgets, TIDE, &create)?;
    let said = String::from_utf8_lossy(&out.stderr);
    let not_compared = format!(
        "fwd: 1 memory of this project could not be read, {}, and was not compared with this one\n",
        short(&leads)
    );
    assert!(out.status.success() && said.contains(&not_compared), "{said}");
    assert_eq!(serde_json::from_slice::<Value>(&out.stdout)?["record"]["title"], RETRY);
    Ok(())
}

/// A memory without its why and one without its title, as another writer may leave them, attached to the
/// lead: the list counts them, and each command that is given the id of one says that it cannot be read,
/// where one that is given an id of nothing says that there is no such memory.
#[tokio::test]
async fn a_memory_that_lacks_a_part_is_refused_as_one_that_cannot_be_read() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let shown = s.json(&s.widgets, LEAD, &["whoami"])?;
    let lead = entity(shown["principal"]["id"].as_str().ok_or_else(|| anyhow!("no principal in {shown}"))?)?;
    let placement = || Placement { project: client.graph.project() };
    let description = || Description { description: "thirty seconds".into() };
    let created = || Created { created: Timestamp::from_unix_millis(1), by: Ref::new(lead) };
    let (title, why) = (Title { title: BACKOFF.into() }, Reason { reason: WHY.into() });
    let trx = client.graph.begin();
    let without_why = trx.create(&(placement(), Memory {}, title, description(), created())).await?.0.id();
    let without_title = trx.create(&(placement(), Memory {}, why, description(), created())).await?.0.id();
    trx.commit().await?;
    for id in [without_why, without_title] {
        make_relation(&client.graph, lead, Some("attached_to"), (id, lead), RelationStatus::Accepted).await?;
    }

    let out = s.run(&s.widgets, LEAD, &["memory", "list"])?;
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("fwd: 2 memories attached to you could not be read"), "{said}");
    let lacks =
        |id: EntityId| format!("the memory {} cannot be read: it lacks a part that every memory has", short_id(&id));
    let nothing = EntityId::random();
    let none = format!("{} names no memory the node holds", short_id(&nothing));
    for (id, why) in [(without_why, lacks(without_why)), (without_title, lacks(without_title)), (nothing, none)] {
        for command in [&["show"][..], &["attach"], &["touch", "--for", "the cap"], &["detach", "--reason", "merged"]] {
            let refused = s.refused(LEAD, &[&["memory"], command, &[&id.to_base64()]].concat())?;
            assert!(refused.contains(&why), "`fwd memory {}`: {refused}", command[0]);
        }
    }
    Ok(())
}

/// Two memories of the lead's: one ended with a word this build does not know, which every list of the
/// session says could not be read, and one with an attachment to another session that lacks its status.
/// Both are let go together, and the session is told of neither again.
#[tokio::test]
async fn a_memory_that_cannot_be_read_for_its_end_or_for_another_sessions_attachment_is_let_go() -> Result<()> {
    let s = Scratch::new()?;
    let (ended, attached) = (s.memory(LEAD, RETRY)?, s.memory(LEAD, BACKOFF)?);
    s.end(&ended, ended_unknown()).await?;
    let ids = s.json(&s.widgets, None, &["principal", "list"])?;
    let id_of = |name: &str| ids.as_array().into_iter().flatten().find(|p| p["handle"] == name).map(|p| &p["id"]);
    let tide = id_of("impl-tide").and_then(Value::as_str).ok_or_else(|| anyhow!("no impl-tide in {ids}"))?;
    let (it, tide) = (entity(&attached)?, entity(tide)?);
    make_relation(&s.client().await?.graph, tide, Some("attached_to"), (it, tide), None).await?;

    let detached = s.json(&s.widgets, LEAD, &["memory", "detach", "--reason", "merged", &ended, &attached])?;
    for (place, id) in [&ended, &attached].into_iter().enumerate() {
        assert_eq!(detached[place]["id"], json!(id));
        assert_eq!(detached[place]["detached_from"][0]["handle"], "lead-ines");
    }
    for list in [&["--format", "text", "memory", "list"][..], &["--format", "text", "memory", "list", "--session"]] {
        let out = s.run(&s.widgets, LEAD, list)?;
        let said = (String::from_utf8(out.stdout)?, String::from_utf8(out.stderr)?);
        assert!(said.0.starts_with("no memory attached to you") && !said.1.contains("could not be read"), "{said:?}");
    }
    Ok(())
}
