//! The memories in what `fwd context` prints: those attached to the agent, one line each, once
//! however many of its principals they are attached to, with how many could not be read, and, for a
//! session's own thread, how many others its subagents have. They stand after what each principal
//! holds, being the agent's and no one principal's. Where the read of them fails, one line says so in
//! their place ([`MemoriesNotRead`]), and what else the agent holds is printed all the same. To print a
//! memory is not to say that it was of use, so this only reads.

use super::unreadable_json;
use crate::nudges::Nudge;
use crate::snippet;
use ankurah::EntityId;
use anyhow::Result;
use fwd_core::memories::{at_a_start, AtAStart, Attached, Attachees};
use fwd_core::project_graph::{InProjectView, ProjectGraph, ProjectRecord};
use fwd_core::rules::short_id;
use fwd_core::session_view::one_line;
use fwd_core::working_set::{Holder, Known};
use serde_json::{json, Value};

/// The memories `fwd context` gives an agent, as it prints them.
pub(super) struct Memories {
    /// Those attached to the agent, in the order `fwd memory list` gives them, the last that came to
    /// it first.
    pub(super) listed: Vec<Memory>,
    /// The ids of those attached to it that could not be read (`fwd_core::memories::Unreadable`).
    pub(super) unreadable: Vec<EntityId>,
    /// How many others its session's subagents have; none for a reader that is no own thread.
    pub(super) of_subagents: Option<usize>,
    /// How many its whole session has; none where the reader's session is not known, or where the
    /// reader is a subagent that has none of its own, and so none that it can let go.
    of_session: Option<usize>,
    /// Whether the reader is its session's own thread, which can let go of any of the session's.
    own_thread: bool,
}

/// That the memories could not be read at all, which `fwd context` says where they would stand. One that
/// could not be read among others that could is counted instead ([`Memories::unreadable`]).
pub(super) struct MemoriesNotRead {
    /// The start of the error, on one line.
    why: String,
}

/// A memory as its line and its JSON give it.
pub(super) struct Memory {
    pub(super) id: EntityId,
    /// Its title, on one line.
    pub(super) title: String,
    /// Its project, where that is another than that of the principal it is attached to, the first
    /// it came to where they are several.
    pub(super) elsewhere: Option<ProjectRecord>,
}

impl Memories {
    pub(super) async fn read(graph: &ProjectGraph, holder: Holder<'_>) -> Result<Memories> {
        let known = Known::read(graph).await?;
        let whose = Attachees::of(&known, holder)?;
        let AtAStart { own, of_subagents, of_session } = at_a_start(graph, &whose).await?;
        let listed = own.listed.iter().map(|attached| Memory::of(&known, attached)).collect::<Result<_>>()?;
        let of_session = whose.session().map(|_| of_session).filter(|n| *n > 0);
        Ok(Memories {
            listed,
            unreadable: own.unreadable.into_keys().collect(),
            of_subagents,
            of_session,
            own_thread: whose.is_own_thread(),
        })
    }

    /// What asks the agent to go through the memories it can let go, where its session's are many.
    pub(super) fn nudge(&self) -> Option<Nudge> {
        self.of_session.and_then(|held| Nudge::of_memories(held, self.own_thread))
    }

    /// The lines of the text: a heading that counts every one there is, and the first `shown` of
    /// them; how many could not be read; and how many the session's subagents have. None of these for
    /// an agent that has none.
    pub(super) fn lines(&self, shown: usize) -> Vec<String> {
        let mut lines = Vec::new();
        if shown > 0 {
            lines.push(format!("Memories ({}), each whole with `fwd memory show <id>`:", self.listed.len()));
            lines.extend(self.listed[..shown].iter().map(Memory::line));
        }
        if let Some(first) = self.unreadable.iter().min() {
            let n = self.unreadable.len();
            lines.push(format!("{n} memories attached to you could not be read, the first {}", short_id(first)));
        }
        if let Some(n) = self.of_subagents.filter(|n| *n > 0) {
            lines.push(format!("Attached to this session's subagents: {n} (`fwd memory list --session`)"));
        }
        lines
    }

    /// The section of the JSON, in the form of the others, with the first `shown` of the memories;
    /// `rest` is the command that prints them all.
    pub(super) fn json(&self, shown: usize, rest: &str) -> Value {
        let records: Vec<Value> = self.listed[..shown].iter().map(Memory::json).collect();
        json!({
            "section": "memories",
            "shown": shown,
            "of": self.listed.len(),
            "rest": (shown < self.listed.len()).then_some(rest),
            "unreadable": unreadable_json(&self.unreadable),
            "of_subagents": self.of_subagents,
            "records": records,
        })
    }
}

impl MemoriesNotRead {
    /// How many characters of the error are said: the store's can hold a whole statement, which is longer
    /// than all that an agent is given as its context starts over.
    const WHY_LIMIT: usize = 200;

    pub(super) fn new(why: &anyhow::Error) -> MemoriesNotRead {
        MemoriesNotRead { why: snippet(&format!("{why:#}"), Self::WHY_LIMIT) }
    }

    pub(super) fn line(&self) -> String {
        format!("Your memories could not be read ({}); `fwd memory list` may say more.", self.why)
    }

    /// The section of the JSON, with why it holds no records in their place.
    pub(super) fn json(&self) -> Value {
        json!({"section": "memories", "state": "unavailable", "reason": self.why})
    }
}

impl Memory {
    fn of(known: &Known, attached: &Attached) -> Result<Memory> {
        let Attached { memory: (placement, (_, title, ..)), to, .. } = attached;
        let its = placement.project_id()?;
        let first = to.first().map(|r| r.to_id()).transpose()?;
        let is_the_firsts = known
            .projects
            .iter()
            .any(|(project, principals)| project.record == its && principals.iter().any(|p| Some(p.id()) == first));
        let project = known.projects.iter().map(|(project, _)| project).find(|project| project.record == its);
        Ok(Memory {
            id: placement.id(),
            title: one_line(&title.title()?),
            elsewhere: project.filter(|_| !is_the_firsts).cloned(),
        })
    }

    fn line(&self) -> String {
        let elsewhere = self.elsewhere.as_ref().map(|p| format!(" in {}", p.name)).unwrap_or_default();
        format!("{} {}{elsewhere}", short_id(&self.id), self.title)
    }

    fn json(&self) -> Value {
        json!({
            "id": self.id.to_base64(),
            "kind": "memory",
            "title": self.title,
            // The page has no route of its own for a memory.
            "path": null,
            "project": self.elsewhere.as_ref().map(|p| json!({"id": p.uuid.to_string(), "name": p.name})),
        })
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::tests::{contents, holding, project};
    use super::super::{Answer, Contents, Format};
    use super::{Memories, MemoriesNotRead, Memory};
    use ankurah::EntityId;
    use anyhow::anyhow;
    use fwd_core::memories::ATTACHED_TO_SESSION_THRESHOLD;
    use fwd_core::rules::short_id;
    use fwd_core::working_set::SectionKind::*;
    use serde_json::json;

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// The first `n` memories of an own thread, by their number, each titled by it, all that reads, with no
    /// count of its subagents' or of its session's.
    pub(in super::super) fn memories(n: u8) -> Memories {
        let memory = |n: u8| Memory { id: id(n), title: format!("memory {n}"), elsewhere: None };
        Memories {
            listed: (0..n).map(memory).collect(),
            unreadable: Vec::new(),
            of_subagents: None,
            of_session: None,
            own_thread: true,
        }
    }

    /// [`memories`], of an agent whose session has `of_session`.
    pub(in super::super) fn of_a_session_with(n: u8, of_session: usize) -> Memories {
        Memories { of_session: Some(of_session), ..memories(n) }
    }

    /// What the text gives between the last principal's lists and the line on keeping the lists true.
    fn between(p: &Contents, shown: usize) -> Vec<String> {
        let mut all = p.fit(None, |_| 0);
        all.memories = shown;
        let text = p.text(&all, 0, &[], None, None);
        let lines = text.lines().skip_while(|line| !line.ends_with("assigned 0 [in_progress] in beta")).skip(1);
        lines.take_while(|line| !line.starts_with("Keep these lists true")).map(String::from).collect()
    }

    /// What the agent of `memories` reads, which has an active task in each of its two projects, the
    /// second's of beta.
    fn holding_two(memories: Memories) -> Contents {
        let mut last = holding(0, &[(Assigned, 1, 1)]);
        last.sections[0].records[0].project = project(1);
        Contents { memories: Some(Ok(memories)), ..contents(vec![holding(0, &[(Assigned, 1, 1)]), last]) }
    }

    /// The memories stand once, after the lists of the agent's last principal, each on one line with its
    /// project where that is another, under a heading that counts every one there is and names the
    /// command that prints one whole; the own thread is told after them how many its subagents have.
    #[test]
    fn the_memories_stand_after_what_the_agent_holds_one_line_each_with_the_way_to_read_one_whole() {
        let mut held = memories(3);
        held.listed[2].elsewhere = Some(project(1));
        held.of_subagents = Some(7);
        let p = holding_two(held);
        let heading = "Memories (3), each whole with `fwd memory show <id>`:";
        let of_subagents = "Attached to this session's subagents: 7 (`fwd memory list --session`)";
        let line = |n: u8| format!("{} memory {n}", short_id(&id(n)));
        assert_eq!(between(&p, 3), [heading, &line(0), &line(1), &format!("{} in beta", line(2)), of_subagents]);
        assert_eq!(between(&p, 1), [heading, &line(0), of_subagents], "a budget left two out");
    }

    /// The memories that could not be read are said by how many they are and the least of their ids, in
    /// the text also where none is listed, before the count of the subagents'.
    #[test]
    fn memories_that_could_not_be_read_are_said_where_none_is_listed() {
        let unread = format!("2 memories attached to you could not be read, the first {}", short_id(&id(8)));
        let held = Memories { unreadable: vec![id(9), id(8)], of_subagents: Some(1), ..memories(0) };
        let of_subagents = "Attached to this session's subagents: 1 (`fwd memory list --session`)";
        assert_eq!(between(&holding_two(held), 0), [unread.as_str(), of_subagents]);
        let held = Memories { unreadable: vec![id(9), id(8)], ..memories(1) };
        assert_eq!(between(&holding_two(held), 1).last(), Some(&unread));
    }

    /// The JSON gives the memories at its root, being no one principal's, after the active intentions:
    /// how many it shows of how many, the command that prints them all where some are left out, how many
    /// could not be read and how many the subagents have; and no such section where they are not included.
    #[test]
    fn the_json_gives_the_memories_at_the_root_with_how_many_of_how_many_and_what_could_not_be_read() {
        let mut held = Memories { unreadable: vec![id(9), id(8)], of_subagents: Some(7), ..memories(3) };
        held.listed[1].elsewhere = Some(project(1));
        let p = Contents { format: Format::Json, ..holding_two(held) };
        let mut shown = p.fit(None, |_| 0);
        shown.memories = 2;
        let json = p.json(&shown, 0);
        let sections: Vec<_> = json["sections"].as_array().into_iter().flatten().map(|s| &s["section"]).collect();
        assert_eq!(sections, ["active_intentions", "memories"]);
        let beta = json!({"id": project(1).uuid.to_string(), "name": "beta"});
        let expected = json!({
            "section": "memories",
            "shown": 2,
            "of": 3,
            "rest": "fwd context --format text",
            "unreadable": {"count": 2, "first": id(8).to_base64()},
            "of_subagents": 7,
            "records": [
                {"id": id(0).to_base64(), "kind": "memory", "title": "memory 0", "path": null, "project": null},
                {"id": id(1).to_base64(), "kind": "memory", "title": "memory 1", "path": null, "project": beta},
            ],
        });
        assert_eq!(json["sections"][1], expected);

        let p = Contents { format: Format::Json, ..holding_two(memories(1)) };
        let whole = &p.json(&p.fit(None, |_| 0), 0)["sections"][1];
        assert_eq!(
            (&whole["rest"], &whole["unreadable"], &whole["of_subagents"]),
            (&json!(null), &json!(null), &json!(null))
        );

        let p = Contents { memories: None, ..p };
        assert_eq!(p.json(&p.fit(None, |_| 0), 0)["sections"].as_array().map(Vec::len), Some(1));
    }

    /// An error is said by its first 200 characters on one line with the cut marked, and a short one whole,
    /// with what it happened in. No budget leaves the line out, though it leaves out every record, and
    /// the last line names no memory among what it left out.
    #[test]
    fn memories_that_were_not_read_are_said_by_the_start_of_the_error_under_any_budget() {
        let long = MemoriesNotRead::new(&anyhow!("too many SQL variables in\nSELECT {}", "?, ".repeat(40_000)));
        let start =
            format!("too many SQL variables in SELECT {}", "?, ".repeat(60)).chars().take(200).collect::<String>();
        assert_eq!(long.line(), format!("Your memories could not be read ({start}…); `fwd memory list` may say more."));
        let short = MemoriesNotRead::new(&anyhow!("the store is closed").context("reading the attachments"));
        let line = "Your memories could not be read (reading the attachments: the store is closed); `fwd memory list` may say more.";
        assert_eq!(short.line(), line);

        let p = Contents { memories: Some(Err(short)), ..holding_two(memories(0)) };
        assert_eq!(between(&p, 0), [line]);
        let Answer::Text(text) = p.answer(Some(1), &[]) else { panic!("text") };
        assert!(text.lines().any(|said| said == line) && !text.contains("assigned 0"), "{text}");
        assert!(!text.lines().last().is_some_and(|last| last.contains("memor")), "{text}");
    }

    /// Where the session has more memories than the threshold, one sentence after the memories asks the
    /// agent to go through them, and the JSON gives it at its root; at the threshold nothing is asked.
    #[test]
    fn a_session_past_the_threshold_is_asked_after_the_memories_and_at_the_root_of_the_json() {
        let p = holding_two(of_a_session_with(1, ATTACHED_TO_SESSION_THRESHOLD));
        assert_eq!(between(&p, 1).len(), 2, "the heading and the memory alone");
        let p = Contents { format: Format::Json, ..p };
        assert_eq!(p.json(&p.fit(None, |_| 0), 0)["nudges"], json!([]));

        let held = ATTACHED_TO_SESSION_THRESHOLD + 1;
        let says = format!("This session has {held} memories attached: ask of each whether it is still valid and bears on the work, and let go of one that does not with `fwd memory detach --reason '<why>' <id>` (`fwd memory list --session` lists them all).");
        let p = holding_two(of_a_session_with(1, held));
        assert_eq!(between(&p, 1)[2..], [says.as_str()]);
        let p = Contents { format: Format::Json, ..p };
        let expected = json!([
            {"about": "memories", "held": held, "threshold": ATTACHED_TO_SESSION_THRESHOLD, "says": says},
        ]);
        assert_eq!(p.json(&p.fit(None, |_| 0), 0)["nudges"], expected);
    }
}
