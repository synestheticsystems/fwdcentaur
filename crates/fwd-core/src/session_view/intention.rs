//! The session's active intentions as the view shows them: each intention assigned to the
//! principals of the session's own thread, once, with every one of them that holds it, as a row
//! that says what it holds and whose words they are, and offers what the person can do with it, so
//! that they can answer an intention, correct it or cross it out where they read it.

use super::text::{plain, unpaged_block, LINE_LIMIT, TITLE_LIMIT};
use super::{action::pane_action, Act, Action, Byline, Input, Person, Row, RowKind, Tag, Tone, NOT_FOUND};
use crate::decision_log::date;
use crate::intentions::{self, Assigned, IntentionParts};
use crate::model::{PlacementView, PrincipalKind, PrincipalView};
use crate::ops::{and_list, text};
use crate::project_graph::{Followed, ProjectGraph, ProjectRecord, Whose};
use crate::working_set::Holding;
use ankurah::EntityId;
use ankurah_commons::records::{ClosedView, EditedView};
use anyhow::Result;
use std::collections::HashMap;

/// An intention assigned to principals of the session's own thread, with every one of them that
/// holds it, whom its row's "Not for this session" takes it off: read, as the first of them to hold
/// it reads it, in `there`, the graph of that one's project, `read_in`.
pub(crate) struct HeldIntention {
    /// The id `intentions::assigned_to` gives for it: the one its assignment holds, or, for an
    /// assignment that cannot be read, the assignment's own.
    id: EntityId,
    there: ProjectGraph,
    read_in: ProjectRecord,
    pub(crate) followed: Followed<(PlacementView, IntentionParts)>,
    holding: Vec<EntityId>,
    /// When it came to the session, in milliseconds since the epoch: its assignment to a principal
    /// of the session's own thread, the latest where several hold it.
    pub(crate) assigned: Option<i64>,
}

/// The intentions assigned to the principals of the session's own thread among `holdings`, of any
/// project, each once, the first principal's first and each principal's in the order they were
/// assigned (`intentions::assigned_to`), read through `graph`, any project's graph of the node.
pub(crate) async fn held_by_own_thread(graph: &ProjectGraph, holdings: &[Holding]) -> Result<Vec<HeldIntention>> {
    let mut held: Vec<HeldIntention> = Vec::new();
    for h in holdings.iter().filter(|h| h.is_own_thread()) {
        let there = graph.graph_of_project(&h.project);
        for Assigned { id, at, intention: followed } in intentions::assigned_to(&there, h.principal).await? {
            match held.iter_mut().find(|i| i.id == id) {
                Some(i) => {
                    i.holding.push(h.principal);
                    i.assigned = i.assigned.max(at);
                }
                None => held.push(HeldIntention {
                    id,
                    there: there.clone(),
                    read_in: h.project.clone(),
                    followed,
                    holding: vec![h.principal],
                    assigned: at,
                }),
            }
        }
    }
    Ok(held)
}

/// An intention's row, made as the intention is read, with the project it is placed in, and with when it was
/// last touched, in milliseconds since the epoch, which its age is counted from once the session's hours are
/// read.
#[derive(Debug, Clone)]
pub(super) struct IntentionRow {
    pub(super) row: Row,
    pub(super) project: ProjectRecord,
    pub(super) touched: Option<i64>,
}

impl HeldIntention {
    /// The id of the record it followed, by which the view listens to it: another than the one its
    /// assignment holds where that is an id the intention had before it was renumbered. For one that
    /// cannot be followed, the only id there is of it, [`HeldIntention::id`].
    pub(crate) fn record(&self) -> EntityId {
        match &self.followed {
            Followed::Held { record, .. } => *record,
            Followed::NotHeld => self.id,
        }
    }

    /// The intention's row, for `person`: titled by its title; its description its line, attributed
    /// to the speaker its latest quotation names, by name, and the day those words were written down
    /// (`intentions::whose_words_among`); for one since fulfilled or withdrawn, a line after them
    /// saying so, when and why, and a tag saying how it ended, of the tone that marks it ended
    /// ([`Tone::Ended`]), and a line saying it stays on the session until the principals that hold
    /// it, by their `names`, take it off; its project's name as a tag when that is not its
    /// principal's, and for one
    /// in an agent's words a tag saying whose, so that the list shows which intentions no person
    /// stated; last of its tags, when it was last touched, the later of its own last change (its
    /// making, its last rewording, its end) and its coming to the session; no path, since the page
    /// has none for an intention yet; and what the person can do
    /// with it, with the line saying why they can do no more where that is so
    /// ([`intention_actions`]). The records joined to it go to `quoted` as soon as they are read,
    /// so that the view follows its quotations even when the row cannot be made. None when the
    /// intention cannot be followed or read, which its section says by count.
    pub(super) async fn row(
        &self,
        person: &Person,
        names: &HashMap<EntityId, String>,
        quoted: &mut Vec<EntityId>,
    ) -> Option<IntentionRow> {
        match &self.followed {
            Followed::Held { project, found, .. } => self.read_row(project, found, person, names, quoted).await.ok(),
            Followed::NotHeld => None,
        }
    }

    /// [`HeldIntention::row`] of the intention it followed, `record`, where `project` says whose it
    /// is.
    async fn read_row(
        &self,
        project: &Whose,
        record: &(PlacementView, IntentionParts),
        person: &Person,
        names: &HashMap<EntityId, String>,
        quoted: &mut Vec<EntityId>,
    ) -> Result<IntentionRow> {
        let (there, (placement, (_, title, description, made))) = (&self.there, record);
        let placed_in = match project {
            Whose::This => &self.read_in,
            Whose::Other(p) => p,
        };
        let joined = intentions::joined_to(there, placement.id()).await?;
        quoted.extend(&joined);
        let mut tags = Vec::new();
        if let Whose::Other(p) = project {
            tags.push(Tag::plain(&p.name));
        }
        let (mut attribution, mut speaker) = (None, None);
        if let Some((Some(said_by), recorded)) = intentions::whose_words_among(there, &joined).await? {
            let (name, kind) = match there.follow::<PrincipalView>(said_by).await? {
                Followed::Held { found, .. } => (found.display_name()?, Some(found.kind()?)),
                Followed::NotHeld => (NOT_FOUND.into(), None),
            };
            let name = plain(&name, TITLE_LIMIT);
            if kind == Some(PrincipalKind::Agent) {
                tags.push(Tag::plain(&format!("in {name}'s words")));
            }
            attribution = Some(Byline { by: name, at: date(recorded.created()?.unix_millis()) });
            speaker = Some(said_by);
        }
        let holders = holders_named(&self.holding, names);
        let mut lines: Vec<String> = unpaged_block(&text(description.description())?).into_iter().collect();
        let closed = there.component_of::<ClosedView>(placement).await?;
        let ended = intentions::outcome(closed.as_ref())?;
        if let (Some(ended), Some(closed)) = (ended, &closed) {
            let on = closed.closed()?.map(|at| format!(" on {}", date(at.unix_millis()))).unwrap_or_default();
            let why = closed.reason()?.filter(|why| !why.trim().is_empty()).map(|why| format!(": {why}"));
            lines.extend(unpaged_block(&format!("{ended}{on}{}", why.unwrap_or_default())));
            lines.push(still_held(&holders));
            tags.push(Tag { tone: Some(Tone::Ended), ..Tag::plain(&ended.to_string()) });
        }
        let edited = there.component_of::<EditedView>(placement).await?;
        let changes = [
            Some(made.created()?),
            edited.map(|edited| edited.edited()).transpose()?,
            closed.as_ref().map(|closed| closed.closed()).transpose()?.flatten(),
        ];
        let touched = changes.into_iter().flatten().map(|at| at.unix_millis()).chain(self.assigned).max();
        tags.extend(touched.map(Tag::touched));
        let speaking = speaker.zip(attribution.as_ref().map(|a| a.by.as_str()));
        let (actions, why_not) =
            intention_actions(person, placement.id(), placed_in, ended.is_none(), speaking, &self.holding);
        lines.extend(why_not);
        let row = Row {
            id: placement.id(),
            kind: RowKind::Intention,
            title: plain(&title.title()?, TITLE_LIMIT),
            title_is_cut: false,
            priority: None,
            about: None,
            agent: None,
            hold_reason: None,
            tags,
            age: None,
            lines,
            attribution,
            holders: Some(holders),
            path: None,
            actions,
        };
        Ok(IntentionRow { row, project: placed_in.clone(), touched })
    }
}

/// The principals `holding`, which hold an intention, by their `names`: in their order, each name once
/// and as plain text on one line; one `names` does not have is left out.
pub(super) fn holders_named(holding: &[EntityId], names: &HashMap<EntityId, String>) -> Vec<String> {
    let mut named: Vec<String> = Vec::new();
    for name in holding.iter().filter_map(|p| names.get(p)) {
        let name = plain(name, TITLE_LIMIT);
        if !named.contains(&name) {
            named.push(name);
        }
    }
    named
}

/// What the row of an intention that has ended says of it, since it stays among the session's
/// active intentions until whoever holds it takes it off: that it stays until those who hold it,
/// `named`, take it off; until its agent does where none of them is named.
fn still_held(named: &[String]) -> String {
    let said = match named {
        [] => "It stays on this session until its agent takes it off.".to_string(),
        [one] => format!("It stays on this session until {one} takes it off."),
        several => format!("It stays on this session until {} take it off.", and_list(several)),
    };
    plain(&said, LINE_LIMIT)
}

/// The reason a withdrawal records when the person gives none: the choice they made, in plain
/// words, since an intention is withdrawn with a reason.
const NOT_MY_INTENTION: &str = "not my intention";

/// What the person can do from the row of the intention `intention`, placed in `placed_in`, and
/// the line that says why they can do no more, where that is so. Where they have a principal of
/// their own in its project, acting as that one: respond to it, and take it off `holding`, the
/// principals of the session's own thread that hold it; and while it is `open` and its `speaker`
/// is that very principal, retitle it and withdraw it, since only an intention's speaker changes
/// it (`intentions::reword`), so that a line says whose words it is in where they are another's,
/// or no one's. Where they have none, nothing, and a line saying why.
pub(super) fn intention_actions(
    person: &Person,
    intention: EntityId,
    placed_in: &ProjectRecord,
    open: bool,
    speaker: Option<(EntityId, &str)>,
    holding: &[EntityId],
) -> (Vec<Action>, Option<String>) {
    let Some(me) = person.principal_in(placed_in.record) else {
        return (Vec::new(), person.cannot_act_on(placed_in));
    };
    let id = intention.to_base64();
    // `fwd intention <verb> <the intention> <rest>`, as `me` in its project.
    let action = |act, label: &str, verb: &str, rest: &[&str], input| {
        let command: Vec<String> = ["intention", verb, &id].iter().chain(rest).map(|w| w.to_string()).collect();
        pane_action(act, label, placed_in, me, &command, input)
    };
    let typed = |prompt: &str, multiline: bool| Input { prompt: prompt.into(), multiline, default: None };
    // Each label names the act wherever it is drawn, a pane's button or a page's choice, and each
    // prompt labels the box the person types its text in.
    let mut actions = vec![action(Act::Respond, "Respond", "respond", &["-"], typed("Your response", true))];
    let mut line = None;
    match speaker {
        Some((said_by, _)) if open && said_by == me => {
            actions.push(action(Act::Retitle, "Edit title", "reword", &["--title", "-"], typed("Title", false)));
            let why = Input {
                default: Some(NOT_MY_INTENTION.into()),
                ..typed("Why it is not your intention (optional)", true)
            };
            actions.push(action(Act::Withdraw, "This is not my intention", "withdraw", &["--reason", "-"], why));
        }
        Some((_, name)) if open => {
            line = Some(format!("In the words of {name}, who alone can retitle or withdraw it."))
        }
        None if open => {
            line = Some("No quotation says whose words it is in, so no one can retitle or withdraw it.".into())
        }
        _ => {}
    }
    let principals: Vec<String> = holding.iter().map(EntityId::to_base64).collect();
    let mut rest: Vec<&str> = principals.iter().flat_map(|p| ["--to", p.as_str()]).collect();
    rest.extend(["--note", "-"]);
    let note = typed("Why it is not for this session (optional)", true);
    actions.push(action(Act::Unassign { from: holding.to_vec() }, "Not for this session", "unassign", &rest, note));
    (actions, line.map(|line| plain(&line, LINE_LIMIT)))
}
