//! `fwd session fading`: what the agents of a session hold, each thing with how old it is to the session and
//! whether it stands there, fades or is forgotten, for whoever judges the ages at which that changes
//! (docs/design/cli.md, "What a session holds, by its age"). It prints what the core reads
//! (`fwd_core::last_uses`) and answers (`fwd_core::fading`), and adds the age by the clock alone. No other
//! command, no view and no page shows or goes by an answer, and this one writes none down.

use crate::{App, Format};
use anyhow::{bail, Context as _, Result};
use fwd_core::fading::{Age, Fading, HeldKind, LastUses, UseKind};
use fwd_core::last_uses::{self, HeldThing};
use fwd_core::model::PrincipalView;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::reason::ago_at;
use fwd_core::rules::short_id;
use fwd_core::session_view::{one_line, several_have};
use fwd_core::subject::{Agent, Session, SessionFound, SessionName};
use fwd_core::working_set::{Holder, Known};
use serde_json::{json, Map, Value};
use std::cmp::Reverse;

const HOUR_MS: i64 = 3_600_000;

/// The kinds of thing a session holds, in the order they are printed in, each with the heading it has in text.
const KINDS: [(HeldKind, &str); 5] = [
    (HeldKind::Question, "Questions"),
    (HeldKind::ActiveTask, "Active tasks"),
    (HeldKind::WaitingTask, "Waiting tasks"),
    (HeldKind::Intention, "Intentions"),
    (HeldKind::Memory, "Memories"),
];

const ANSWERS: [Fading; 4] = [Fading::Stands, Fading::Fades, Fading::Forgotten, Fading::NotKnown];

/// Prints what the session `typed` names holds, or, where none is typed, the session of whoever `app` runs
/// the command for.
pub(crate) async fn print(app: &App, typed: Option<&str>) -> Result<()> {
    let (name, is_callers_own) = match typed {
        Some(typed) => (SessionName::parse(typed)?, false),
        None => (callers_session(app).await?, true),
    };
    let held = HeldBySession::read(app.graph(), &name, is_callers_own).await?;
    // Read once for the whole answer, so that two things last used at one moment are as old by the clock.
    let now = fwd_core::now_ms();
    match app.format {
        Format::Text => {
            println!("{}", held.as_text(now));
            Ok(())
        }
        _ => app.print(held.as_json(now)),
    }
}

/// The session of the agent that the command carries, or else that the principal it acts as is bound to, by
/// its full id; refused where there is none, as for a person.
async fn callers_session(app: &App) -> Result<SessionName> {
    let subject = match app.holder() {
        Holder::Agent(agent) => Some(agent.to_string()),
        Holder::Principal(id) => app.graph().get::<PrincipalView>(id).await?.subject()?,
    };
    let Some(agent) = subject.as_deref().and_then(Agent::read) else {
        bail!("refused: no session is known for whoever runs this command, so there is none to say the ages of; `fwd session fading <session>` names one");
    };
    SessionName::parse(&agent.session().to_string())
}

/// What the agents of one session hold.
struct HeldBySession {
    /// By its key as it is now.
    session: Session,
    /// By kind, and in each the oldest to the session first, those whose age is not known last.
    things: Vec<HeldThing>,
}

impl HeldBySession {
    /// What the session that `name` names holds. Refused where it names no one session, or one no principal
    /// was ever bound to an agent of, so that a name mistyped is not answered as a session that holds nothing.
    /// The caller's own (`is_callers_own`) nobody typed, so it is read whether or not anyone was bound to it.
    async fn read(graph: &ProjectGraph, name: &SessionName, is_callers_own: bool) -> Result<HeldBySession> {
        let known = Known::read(graph).await?;
        let named = name.find(graph, &known).await?;
        let ever_bound = |session: &Session| known.projects.iter().any(|(_, all)| !session.principals(all).is_empty());
        let session = match named.found {
            SessionFound::One(session) if is_callers_own || ever_bound(&session) => session,
            SessionFound::One(_) | SessionFound::NoOne => {
                bail!("no fwd principal was ever bound to an agent of the session {}", named.name)
            }
            SessionFound::Several(sessions) => {
                bail!("{} Name one by its full id.", several_have(&named.name, &sessions))
            }
        };
        let things = last_uses::read(graph, &known, &session)
            .await
            .with_context(|| format!("reading what the session {session} holds and when it last used it"))?;
        Ok(HeldBySession::new(session, things))
    }

    fn new(session: Session, mut things: Vec<HeldThing>) -> HeldBySession {
        things.sort_by_key(|t| (t.kind, Reverse(t.age.map(|age| age.active_hours)), counted_from(t), t.id));
        HeldBySession { session, things }
    }

    /// The answer as JSON, its ages by the clock as they are at `now`.
    fn as_json(&self, now: i64) -> Value {
        let counted = last_uses::counts(&self.things);
        let counts: Map<String, Value> = KINDS
            .iter()
            .map(|(kind, _)| {
                let of_kind: Map<String, Value> = ANSWERS
                    .iter()
                    .map(|answer| {
                        (answer_word(*answer).into(), json!(counted.get(&(*kind, *answer)).copied().unwrap_or(0)))
                    })
                    .collect();
                (kind_word(*kind).into(), Value::Object(of_kind))
            })
            .collect();
        json!({
            "session": self.session.to_string(),
            "counts": counts,
            "things": self.things.iter().map(|thing| thing_json(thing, now)).collect::<Vec<_>>(),
        })
    }

    /// The answer as text, its ages by the clock as they are at `now`.
    fn as_text(&self, now: i64) -> String {
        let counted = last_uses::counts(&self.things);
        let mut lines = vec![format!(
            "What the session {} holds, each thing by its age in the session's active hours",
            self.session
        )];
        for (kind, heading) in KINDS {
            let of_kind = || self.things.iter().filter(move |thing| thing.kind == kind);
            let answers: Vec<String> = ANSWERS
                .iter()
                .filter_map(|answer| {
                    Some(format!("{} {}", answer_word(*answer).replace('_', " "), counted.get(&(kind, *answer))?))
                })
                .collect();
            let by_answer = if answers.is_empty() { String::new() } else { format!(" ({})", answers.join(", ")) };
            lines.push(format!("{heading}: {}{by_answer}", of_kind().count()));
            lines.extend(of_kind().map(|thing| thing_text(thing, now)));
        }
        lines.join("\n")
    }
}

/// The moment of the use that the age of `thing` is counted from; none where its age is not known.
fn counted_from(thing: &HeldThing) -> Option<i64> {
    let (uses, Age { given_by, .. }) = (thing.uses?, thing.age?);
    match given_by {
        UseKind::Work => Some(uses.work),
        UseKind::Touch => uses.touch,
        UseKind::Mention => uses.mention,
    }
}

/// The whole hours of the clock from `at` to `now`.
fn clock_hours(at: i64, now: i64) -> i64 {
    now.saturating_sub(at).max(0) / HOUR_MS
}

fn thing_json(thing: &HeldThing, now: i64) -> Value {
    json!({
        "id": thing.id.to_base64(),
        "kind": kind_word(thing.kind),
        "title": thing.title,
        "fading": answer_word(thing.fading()),
        "age": thing.age.map(|Age { active_hours, given_by }| json!({
            "active_hours": active_hours,
            "clock_hours": counted_from(thing).map(|at| clock_hours(at, now)),
            "given_by": use_word(given_by),
        })),
        "last_uses": thing.uses.map(|LastUses { work, touch, mention }| json!({
            "work": work,
            "touch": touch,
            "mention": mention,
        })),
    })
}

fn thing_text(thing: &HeldThing, now: i64) -> String {
    let mut line = format!("  {} {}", short_id(&thing.id), answer_word(thing.fading()).replace('_', " "));
    if let (Some(Age { active_hours, given_by }), Some(at)) = (thing.age, counted_from(thing)) {
        let (by_the_clock, by) = (clock_hours(at, now), use_word(given_by));
        let active = if active_hours == 1 { "active hour" } else { "active hours" };
        let of_the_clock = if by_the_clock == 1 { "hour" } else { "hours" };
        line.push_str(&format!(", {active_hours} {active} old by {by} ({by_the_clock} {of_the_clock} by the clock)"));
    }
    if let Some(LastUses { work, touch, mention }) = thing.uses {
        line.push_str(&format!("; last worked on {}", ago_at(now, work)));
        for (used, at) in [("touched", touch), ("mentioned", mention)] {
            line.extend(at.map(|at| format!(", {used} {}", ago_at(now, at))));
        }
    }
    let title = thing.title.as_deref().map_or("(its title could not be read)".into(), one_line);
    format!("{line}: {title}")
}

fn kind_word(kind: HeldKind) -> &'static str {
    match kind {
        HeldKind::Question => "question",
        HeldKind::ActiveTask => "active_task",
        HeldKind::WaitingTask => "waiting_task",
        HeldKind::Intention => "intention",
        HeldKind::Memory => "memory",
    }
}

fn answer_word(fading: Fading) -> &'static str {
    match fading {
        Fading::Stands => "stands",
        Fading::Fades => "fades",
        Fading::Forgotten => "forgotten",
        Fading::NotKnown => "not_known",
    }
}

fn use_word(kind: UseKind) -> &'static str {
    match kind {
        UseKind::Work => "work",
        UseKind::Touch => "touch",
        UseKind::Mention => "mention",
    }
}

#[cfg(test)]
mod tests;
