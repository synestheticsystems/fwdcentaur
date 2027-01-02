//! The session's active intentions: those assigned to its own thread, as whom the person acts on
//! one, what the view's live reads follow of each and of whose words it holds, when each was last
//! touched, and an assignment that cannot be followed.

use super::*;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::{Attribution, Closed, ClosedView, EditedView, Title};
use fwd_core::decision_log::date;

/// The session's active intentions are those assigned to the principals of its own thread, of any
/// project, each once, however many of them hold it, one its principal of beta alone holds among
/// them: each titled by its title, its description alone its line, one with no description with no
/// line, and attributed apart from it to the speaker its quotation names, by name, on the day the
/// words were written down; another project's name a tag; one since fulfilled or withdrawn saying
/// so, when and why its closing says, in a line after its description, and in the next that it stays
/// until the session's principals that hold it take it off, each name once, and a tag; no path.
/// What is assigned to its subagent is not among them. What the person can do with each is tested beside the document
/// (`a_row_acts_as_the_persons_principal_where_the_intention_is_placed`, below).
#[tokio::test]
async fn the_active_intentions_are_those_assigned_to_the_sessions_own_thread() -> Result<()> {
    let t = two().await?;
    // An attribution names her in plain text: her name's whitespace made single spaces, and
    // nothing escaped as a line's Markdown would escape it.
    let ines = ops::ensure_principal(&t.alpha, "ines", "Ines\tMoreau (design)", PrincipalKind::Human, None).await?;
    let words = "The list stays where I left it.".to_string();
    let ours = intentions::create(&t.alpha, t.lead, "Readers keep their place", words, Some(ines)).await?;
    let theirs = intentions::create(&t.beta, t.their_tester, "Builds stay under a minute", String::new(), None).await?;
    let done = intentions::create(&t.alpha, ines, "Name the page", "A short name.".into(), None).await?;
    let subagents = intentions::create(&t.alpha, ines, "Draw the panel", String::new(), None).await?;
    let betas = intentions::create(&t.beta, t.their_tester, "Logs name their run", String::new(), None).await?;
    let dropped = intentions::create(&t.alpha, ines, "Keep a reading list", String::new(), None).await?;
    for it in [&ours, &theirs, &done, &dropped] {
        intentions::assign(&t.alpha, t.lead, it, t.lead).await?;
    }
    for it in [&ours, &dropped] {
        intentions::assign(&t.beta, t.their_lead, it, t.their_lead).await?;
    }
    intentions::assign(&t.beta, t.their_lead, &betas, t.their_lead).await?;
    intentions::assign(&t.alpha, t.subagent, &subagents, t.subagent).await?;
    intentions::fulfil(&t.alpha, ines, &done, None, None, None).await?;
    intentions::withdraw(&t.alpha, ines, &dropped, "the search team owns it", None, None).await?;

    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let section = &json["sections"][0];
    assert_eq!((&section["section"], &section["of"]), (&json!("active_intentions"), &json!(5)), "{json}");
    let row = |record: &(PlacementView, intentions::IntentionParts)| -> Value {
        let id = json!(record.0.id().to_base64());
        section["records"].as_array().into_iter().flatten().find(|r| r["id"] == id).cloned().unwrap_or(Value::Null)
    };
    let day = date(ours.1 .3.created()?.unix_millis());
    let mut shown = row(&ours);
    shown["actions"] = json!([]);
    assert_eq!(shown["age"], json!({"active_hours": 0, "last_use": shown["tags"][0]["at"]}));
    shown["age"] = Value::Null;
    shown["tags"] = tags_but_touched(&shown);
    assert_eq!(
        shown,
        json!({
            "id": ours.0.id().to_base64(), "kind": "intention", "title": "Readers keep their place",
            "title_is_cut": false, "about": null, "agent": null, "hold_reason": null, "tags": [], "age": null,
            "lines": ["The list stays where I left it.", "In the words of Ines Moreau (design), who alone can retitle or withdraw it."],
            "attribution": {"by": "Ines Moreau (design)", "at": day}, "holders": ["lead-sam"], "path": null,
            "actions": [],
        })
    );
    assert_eq!(
        (tags_but_touched(&row(&theirs)), &row(&theirs)["lines"]),
        (json!([{"text": "beta", "tone": null, "at": null}]), &json!([]))
    );
    assert_eq!((&row(&betas)["title"], tags_but_touched(&row(&betas))), (&json!("Logs name their run"), json!([])));
    let closure = t.alpha.component_of::<ClosedView>(&done.0).await?.expect("closed");
    let closed = date(closure.closed()?.expect("when it closed").unix_millis());
    let still = "It stays on this session until lead-sam takes it off.";
    assert_eq!(row(&done)["lines"], json!(["A short name.", format!("fulfilled on {closed}"), still]));
    assert_eq!(tags_but_touched(&row(&done)), json!([{"text": "fulfilled", "tone": "ended", "at": null}]));
    let closure = t.alpha.component_of::<ClosedView>(&dropped.0).await?.expect("closed");
    let closed = date(closure.closed()?.expect("when it closed").unix_millis());
    let why = format!("withdrawn on {closed}: the search team owns it");
    assert_eq!(row(&dropped)["lines"], json!([why, still]), "lead-sam of alpha and of beta, named once");
    assert_eq!(row(&subagents), Value::Null, "the subagent's is not the session's");
    Ok(())
}

/// Each action on an intention acts as the person's principal in the project the intention is
/// placed in, whichever principal of the session holds it: beta's intention as their principal of
/// beta, and alpha's as their principal of alpha. Its "Not for this session" takes it off every
/// principal of the session's own thread that holds it, of any project, and not the subagent's, and
/// the row names those principals, by each name they go by. One in the person's own words, open, can
/// be retitled and withdrawn; one in an agent's words says so in a tag, so that the list shows which
/// intentions the person never stated.
#[tokio::test]
async fn a_row_acts_as_the_persons_principal_where_the_intention_is_placed() -> Result<()> {
    let t = two().await?;
    let theirs = intentions::create(&t.beta, t.their_tester, "Builds stay under a minute", String::new(), None).await?;
    let inferred = intentions::create(&t.alpha, t.lead, "Logs name their run", String::new(), None).await?;
    for it in [&theirs, &inferred] {
        intentions::assign(&t.alpha, t.lead, it, t.lead).await?;
        intentions::assign(&t.beta, t.their_lead, it, t.their_lead).await?;
    }
    intentions::assign(&t.alpha, t.subagent, &inferred, t.subagent).await?;
    ops::rename_principal(&t.alpha, t.lead, "lead-ines").await?;

    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let row = |record: &(PlacementView, intentions::IntentionParts)| -> Value {
        let id = json!(record.0.id().to_base64());
        let rows = json["sections"][0]["records"].as_array().into_iter().flatten();
        rows.clone().find(|r| r["id"] == id).cloned().unwrap_or(Value::Null)
    };
    let labels = |row: &Value| -> Vec<String> {
        row["actions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a["label"].as_str().map(str::to_string))
            .collect()
    };
    let by = |row: &Value| -> Vec<Value> {
        row["actions"].as_array().into_iter().flatten().map(|a| a["by"].clone()).collect()
    };
    let off_both = json!({"unassign": {"from": [t.lead.to_base64(), t.their_lead.to_base64()]}});

    let in_beta = row(&theirs);
    let all = ["Respond", "Edit title", "This is not my intention", "Not for this session"];
    assert_eq!(labels(&in_beta), all, "{in_beta}");
    assert!(by(&in_beta).iter().all(|p| *p == json!(t.their_tester.to_base64())), "{in_beta}");
    assert_eq!((&in_beta["actions"][3]["act"], &in_beta["holders"]), (&off_both, &json!(["lead-ines", "lead-sam"])));

    let in_alpha = row(&inferred);
    assert_eq!(labels(&in_alpha), ["Respond", "Not for this session"], "{in_alpha}");
    assert!(by(&in_alpha).iter().all(|p| *p == json!(t.tester.to_base64())), "{in_alpha}");
    assert_eq!(in_alpha["actions"][1]["act"], off_both, "the subagent's assignment stays");
    assert_eq!(in_alpha["holders"], in_beta["holders"], "and the subagent is none of the holders named");
    assert_eq!(tags_but_touched(&in_alpha), json!([{"text": "in lead-ines's words", "tone": null, "at": null}]));
    assert_eq!(in_alpha["lines"], json!(["In the words of lead-ines, who alone can retitle or withdraw it."]));
    Ok(())
}

/// The attribution of the view's first active intention.
async fn byline(graph: &ProjectGraph) -> Result<Value> {
    Ok(view(graph, Reader::Identity("tester")).await?["sections"][0]["records"][0]["attribution"].clone())
}

/// Whose words an active intention holds is followed where it is now recorded, beside the
/// intention: its quotation's speaker corrected, as another of the Commons' readers may correct it,
/// changes the quotation alone, and its relation retracted changes the relation alone, and each
/// wakes the view, whose next read says what changed.
#[tokio::test]
async fn a_change_to_an_active_intentions_quotation_or_its_relation_alone_wakes_the_view() -> Result<()> {
    let t = two().await?;
    let ines = ops::ensure_principal(&t.alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
    let omar = ops::ensure_principal(&t.alpha, "omar", "Omar", PrincipalKind::Human, None).await?;
    let words = "The list stays where I left it.".to_string();
    let it = intentions::create(&t.alpha, t.lead, "Readers keep their place", words, Some(ines)).await?;
    intentions::assign(&t.alpha, t.lead, &it, t.lead).await?;
    let [joining] = &t.alpha.relations_to(it.0.id(), Some(RelationKind::RelatesTo)).await?[..] else {
        panic!("one quotation")
    };
    let quotation: PlacementView = t.alpha.get(joining.from_id()?).await?;
    let (quoted, joined) = (LiveRead::Quotation(quotation.id()), LiveRead::QuotationsOf(it.0.id()));
    let reads = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.live_reads();
    assert!(reads.contains(&quoted) && reads.contains(&joined), "{reads:?}");
    let mut following = Following::open(&t.alpha, reads)?;
    following.until(&quoted, 1).await;
    following.until(&joined, 1).await;
    assert_eq!(byline(&t.alpha).await?["by"], "Ines");

    let trx = t.alpha.begin();
    trx.edit_part::<Attribution>(&quotation).await?.speaker()?.set(&Some(Ref::new(omar)))?;
    trx.commit().await?;
    following.until(&quoted, 2).await;
    assert_eq!(byline(&t.alpha).await?["by"], "Omar");

    let trx = t.alpha.begin();
    trx.edit(joining)?.status()?.set(&RelationStatus::Retracted)?;
    trx.commit().await?;
    following.until(&joined, 2).await;
    assert_eq!(byline(&t.alpha).await?, Value::Null, "no quotation supports it");
    Ok(())
}

/// An active intention is listened to where it is recorded, by a read of its own: its title set and
/// its closing given to it, each in a transaction that writes nothing else, as another of the
/// Commons' writers may, call that read. fwd's own acts write a comment as well, which no read of
/// the view hears.
#[tokio::test]
async fn a_change_to_an_active_intention_alone_calls_the_views_read_of_it() -> Result<()> {
    let t = two().await?;
    let it = intentions::create(&t.alpha, t.tester, "Readers keep their place", String::new(), None).await?;
    intentions::assign(&t.alpha, t.lead, &it, t.lead).await?;
    let assigned = LiveRead::AssignedIntention(it.0.id());
    let reads = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.live_reads();
    assert!(reads.contains(&assigned), "{reads:?}");
    let mut following = Following::open(&t.alpha, BTreeSet::from([assigned.clone()]))?;
    following.until(&assigned, 1).await;

    let trx = t.alpha.begin();
    trx.edit_part::<Title>(&it.0).await?.title()?.set(&"Readers keep their places".to_string())?;
    trx.commit().await?;
    following.until(&assigned, 2).await;

    let trx = t.alpha.begin();
    let closed = Closed {
        closed: Some(Timestamp::from_unix_millis(1_700_000_000_000)),
        by: None,
        outcome: Some(intentions::Outcome::Fulfilled.to_string()),
        reason: None,
    };
    trx.edit(&it.0)?.add_components(closed).await?;
    trx.commit().await?;
    following.until(&assigned, 3).await;
    Ok(())
}

/// An intention assigned by an id it had before it was renumbered is listened to by the id it has
/// now, which its record has and the relations of its quotations name: its title set anew and its
/// quotation's relation retracted, each alone, call the view's reads of it.
#[tokio::test]
async fn an_intention_assigned_by_a_former_id_is_listened_to_by_the_id_it_has_now() -> Result<()> {
    let t = two().await?;
    let words = "The list stays where I left it.".to_string();
    let it = intentions::create(&t.alpha, t.lead, "Readers keep their place", words, Some(t.tester)).await?;
    let former = EntityId::from_bytes([7; 32]);
    let trx = t.alpha.begin();
    trx.create(&FormerId { project: t.alpha.project(), former: former.to_base64(), record: it.0.id() }).await?;
    trx.commit().await?;
    assigned_at(&t, former, t.lead, 1_000).await?;
    assert_eq!(byline(&t.alpha).await?["by"], "tester", "the view shows it, with whose words it holds");

    let (assigned, joined) = (LiveRead::AssignedIntention(it.0.id()), LiveRead::QuotationsOf(it.0.id()));
    let reads = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.live_reads();
    assert!(reads.contains(&assigned) && reads.contains(&joined), "{reads:?}");
    let mut following = Following::open(&t.alpha, BTreeSet::from([assigned.clone(), joined.clone()]))?;
    following.until(&assigned, 1).await;
    following.until(&joined, 1).await;

    let trx = t.alpha.begin();
    trx.edit_part::<Title>(&it.0).await?.title()?.set(&"Readers keep their places".to_string())?;
    trx.commit().await?;
    following.until(&assigned, 2).await;

    let [joining] = &t.alpha.relations_to(it.0.id(), Some(RelationKind::RelatesTo)).await?[..] else {
        panic!("one quotation")
    };
    let trx = t.alpha.begin();
    trx.edit(joining)?.status()?.set(&RelationStatus::Retracted)?;
    trx.commit().await?;
    following.until(&joined, 2).await;
    Ok(())
}

/// A relation as a writer that left a field out stores one: by a component of the name fwd's relation
/// is read by, with fewer properties.
mod sparse {
    use ankurah::property::{Json, Ref};
    use ankurah::{Component, EntityId};
    use fwd_core::model::{Principal, Project, RelationKind, RelationStatus};
    use serde::{Deserialize, Serialize};

    /// A relation with no creation time.
    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(no_ffi)]
    pub struct Relation {
        pub project: Ref<Project>,
        #[active_type(LWW)]
        pub kind: RelationKind,
        pub from_id: EntityId,
        pub to_id: EntityId,
        #[active_type(LWW)]
        pub status: RelationStatus,
        pub created_by: Ref<Principal>,
        pub via: Json,
    }
}

/// An accepted `assigned_to` from `intention` to `principal`, made at `created`, written as a write
/// from another node leaves one, so that when it was made does not rest on this machine's clock.
async fn assigned_at(t: &Two, intention: EntityId, principal: EntityId, created: i64) -> Result<()> {
    let trx = t.alpha.begin();
    trx.create(&Relation {
        project: t.alpha.project(),
        kind: RelationKind::AssignedTo,
        from_id: intention,
        to_id: principal,
        status: RelationStatus::Accepted,
        created_by: Ref::new(principal),
        created,
        via: Json::new(json!({})),
        note: None,
        position: None,
        closed_by: None,
        closed: None,
        closed_reason: None,
        last_used: None,
    })
    .await?;
    trx.commit().await?;
    Ok(())
}

/// An intention's row says when it was last touched: the later of its own last change, which is
/// its making, then its last rewording, then its end, and the moment it came to the session, its
/// assignment to a principal of the session's own thread, the latest where several hold it.
#[tokio::test]
async fn an_intention_is_dated_by_the_later_of_its_last_change_and_its_coming_to_the_session() -> Result<()> {
    let t = two().await?;
    let it = intentions::create(&t.alpha, t.tester, "Readers keep their place", "As I left it.".into(), None).await?;
    // Assigned long before it was made, as far as the relation says: its making is the later.
    assigned_at(&t, it.0.id(), t.lead, 1_000).await?;
    let touched = || async {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        let row = &json["sections"][0]["records"][0];
        let last = row["tags"].as_array().and_then(|tags| tags.last()).cloned().unwrap_or(Value::Null);
        assert_eq!(last["text"], session_view::TOUCHED, "{json}");
        anyhow::Ok(last["at"].as_str().unwrap_or_default().to_string())
    };
    let made = touched().await?;
    assert!(made.as_str() > "2026" && made.as_str() < "2100", "when it was made, not when it was assigned: {made}");

    // A second later, so that the change shows in a time that counts whole seconds.
    let a_second = Duration::from_millis(1_100);
    tokio::time::sleep(a_second).await;
    assert!(intentions::reword(&t.alpha, t.tester, &it, Some("Readers keep their places"), None, None, None).await?);
    let reworded = touched().await?;
    assert!(reworded > made, "its last rewording: {reworded} after {made}");
    assert!(t.alpha.component_of::<EditedView>(&it.0).await?.is_some());

    tokio::time::sleep(a_second).await;
    intentions::fulfil(&t.alpha, t.tester, &it, None, None, None).await?;
    let ended = touched().await?;
    assert!(ended > reworded, "its end: {ended} after {reworded}");

    // Its principal of beta, of the same thread, is assigned it in 2100: the latest assignment, and
    // later than any change.
    assigned_at(&t, it.0.id(), t.their_lead, 4_102_444_800_000).await?;
    assert_eq!(touched().await?, "2100-01-01T00:00:00Z");
    Ok(())
}

/// An assignment that cannot be followed fails nothing: one of an id that names nothing, and one
/// whose relation has no creation time, as a writer that left the field out stores one, are
/// counted in the section's line, beside the intention that can be read.
#[tokio::test]
async fn an_assignment_that_cannot_be_followed_is_counted_beside_the_rest() -> Result<()> {
    let t = two().await?;
    let ours = intentions::create(&t.alpha, t.lead, "Readers keep their place", String::new(), None).await?;
    intentions::assign(&t.alpha, t.lead, &ours, t.lead).await?;
    let trx = t.alpha.begin();
    trx.create(&Relation {
        project: t.alpha.project(),
        kind: RelationKind::AssignedTo,
        from_id: EntityId::from_bytes([0; 32]),
        to_id: t.lead,
        status: RelationStatus::Accepted,
        created_by: Ref::new(t.lead),
        created: 1,
        via: Json::new(json!({})),
        note: None,
        position: None,
        closed_by: None,
        closed: None,
        closed_reason: None,
        last_used: None,
    })
    .await?;
    trx.commit().await?;
    let trx = t.node.begin();
    trx.create(&sparse::Relation {
        project: t.alpha.project(),
        kind: RelationKind::AssignedTo,
        from_id: ours.0.id(),
        to_id: t.lead,
        status: RelationStatus::Accepted,
        created_by: Ref::new(t.lead),
        via: Json::new(json!({})),
    })
    .await?;
    trx.commit().await?;

    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let section = &json["sections"][0];
    let titles: Vec<&Value> = section["records"].as_array().into_iter().flatten().map(|r| &r["title"]).collect();
    assert_eq!(titles, [&json!("Readers keep their place")], "{json}");
    assert_eq!(section["lines"], json!(["fwd could not read 2 of the intentions assigned to this session."]));
    Ok(())
}
