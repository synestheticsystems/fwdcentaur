//! A memory for people: as one line of a list, and whole, with where it stands said first.

use super::print::{Printer, GUIDANCE, TOUCHES_SHOWN};
use ankurah::EntityId;
use ankurah_commons::records::ClosedView;
use anyhow::Result;
use fwd_core::decision_log::date;
use fwd_core::memories::{Outcome, PlacedMemory, Standing};
use fwd_core::model::{PrincipalView, RelationView};
use fwd_core::naming;
use fwd_core::ops;
use fwd_core::project_graph::{Followed, Whose};
use fwd_core::references;
use fwd_core::rules::short_id;
use fwd_core::session_view::one_line;

/// That the memory `memory` was not touched, since the touch `standing` of the same hour stands for one:
/// when that was made and what for. It asks the daemon for nothing, since other memories of the command
/// may have been touched: what the words name is given by the start of its id.
pub(super) fn not_touched_again(memory: EntityId, standing: &RelationView) -> Result<String> {
    let minutes = (fwd_core::now_ms() - standing.created()?) / 60_000;
    let named = |named: &references::Named| Some(format!("[{}]", short_id(&named.id)));
    let words = references::render_named(&standing.note()?.unwrap_or_default(), named);
    Ok(format!(
        "{} not touched again: you touched it {minutes} minutes ago for {}, and one touch is kept for each hour of the clock but for work it does not name yet, so this one was not written",
        short_id(&memory),
        in_quotes(&words)
    ))
}

/// `text` in quotation marks, on one line.
fn in_quotes(text: &str) -> String {
    format!("\"{}\"", one_line(text))
}

impl Printer<'_> {
    /// A memory as one line of a list: its short id; where it stands, unless it is attached to the
    /// actor; its sentence, and its project where that is another.
    pub(super) async fn row_text(
        &self,
        (placement, (_, title, ..)): &PlacedMemory,
        project: &Whose,
        standing: &Standing,
    ) -> Result<String> {
        let title = ops::in_project(title.title()?, project);
        let id = short_id(&placement.id());
        if standing.ended.is_none() && self.attached_to_actor(&standing.attached)? {
            return Ok(format!("{id} {title}"));
        }
        Ok(format!("{id} {}: {title}", self.stands(standing).await?))
    }

    /// A memory whole: on the first line where it stands, with the guidance where it is not attached to
    /// the actor; then its sentence, why it was written down, what the sentence could not carry, who
    /// wrote it down, its last touches, and who let it go and why.
    pub(super) async fn memory_text(
        &self,
        (placement, (_, title, why, description, created)): &PlacedMemory,
        standing: &Standing,
        touches: &[RelationView],
    ) -> Result<String> {
        let graph = self.app.graph();
        let guidance = match self.attached_to_actor(&standing.attached)? {
            true => String::new(),
            false => format!("; {GUIDANCE}"),
        };
        let why = ops::render_references(graph, &ops::text(why.reason())?).await?;
        let mut lines = vec![
            format!("{} {}{guidance}", short_id(&placement.id()), self.stands(standing).await?),
            format!("  {}", title.title()?),
            format!("  why: {}", why.replace('\n', "\n    ")),
        ];
        let description = ops::render_references(graph, &ops::text(description.description())?).await?;
        lines.extend(description.lines().map(|line| format!("  {line}")));
        let writer = self.handle(created.by()?.id()?).await?;
        lines.push(format!("  written down by @{writer}, {}", date(created.created()?.unix_millis())));
        for (place, touch) in touches.iter().take(TOUCHES_SHOWN).enumerate() {
            let which = match (place, touches.len()) {
                (0, 1) => "  touched once, by".to_string(),
                (0, 2) => "  touched twice, last touch by".to_string(),
                (0, n) => format!("  touched {n} times, last touch by"),
                _ => "    before that by".to_string(),
            };
            let (by, on) = (self.handle(touch.to_id()?).await?, date(touch.created()?));
            lines.push(format!("{which} @{by} on {on}: {}", self.quoted(touch.note()?).await?));
        }
        for r in standing.detached.iter().rev() {
            lines.push(self.detachment_text(r).await?);
        }
        Ok(lines.join("\n"))
    }

    /// An attachment that ended: from whom and by whom, where that was another, when, since when it had
    /// stood, and why.
    async fn detachment_text(&self, r: &RelationView) -> Result<String> {
        let (from, by) = (r.to_id()?, r.closed_by()?.map(|by| by.id()).transpose()?);
        let mut line = String::from("  detached");
        if by != Some(from) {
            line.push_str(&format!(" from @{}", self.handle(from).await?));
        }
        if let Some(by) = by {
            line.push_str(&format!(" by @{}", self.handle(by).await?));
        }
        if let Some(on) = r.closed()? {
            line.push_str(&format!(" on {}", date(on)));
        }
        Ok(format!("{line}, attached since {}: {}", date(r.created()?), self.quoted(r.closed_reason()?).await?))
    }

    /// Where a memory stands, as the words after its id: how it ended, where it did; then that it is
    /// attached to the actor, and since when, or that it is not; then to whom else it is attached, or
    /// from whom it was detached last and why, where it is attached to no one.
    async fn stands(&self, standing: &Standing) -> Result<String> {
        let mut words = String::new();
        if let Some((outcome, closed)) = &standing.ended {
            words.push_str(&self.ended(*outcome, closed).await?);
            words.push_str("; ");
        }
        let (mut own, mut others) = (None, Vec::new());
        let mut named = Vec::new();
        for r in &standing.attached {
            let (principal, since) = (r.to_id()?, date(r.created()?));
            if self.is_actor(principal) {
                own.get_or_insert(since);
            } else if !named.contains(&principal) {
                named.push(principal);
                others.push(format!("{} since {since}", self.who(principal).await?));
            }
        }
        words.push_str(&match (own, others.is_empty(), standing.detached.last()) {
            (Some(since), true, _) => format!("attached to you since {since}"),
            (Some(since), false, _) => {
                format!("attached to you since {since}, and to {}", ops::and_list(&others))
            }
            (None, false, _) => format!("not attached to you: attached to {}", ops::and_list(&others)),
            (None, true, Some(last)) => {
                let on = last.closed()?.map(|at| format!(" on {}", date(at))).unwrap_or_default();
                let (from, why) = (self.who(last.to_id()?).await?, self.quoted(last.closed_reason()?).await?);
                format!("not attached to you: attached to no one, last detached from {from}{on}: {why}")
            }
            (None, true, None) => "not attached to you: attached to no one".to_string(),
        });
        Ok(words)
    }

    /// How a memory ended: `withdrawn on 2026-12-01 by @lead-ines: "why"`.
    async fn ended(&self, outcome: Outcome, closed: &ClosedView) -> Result<String> {
        let mut words = outcome.to_string();
        if let Some(at) = closed.closed()? {
            words.push_str(&format!(" on {}", date(at.unix_millis())));
        }
        if let Some(by) = closed.by()? {
            words.push_str(&format!(" by @{}", self.handle(by.id()?).await?));
        }
        if let Some(why) = closed.reason()? {
            words.push_str(&format!(": {}", self.quoted(Some(why)).await?));
        }
        Ok(words)
    }

    /// A principal as a reader who may not know it is told of it: its name, what it is and its
    /// project, `@lead-ines (lead, widgets)`.
    async fn who(&self, principal: EntityId) -> Result<String> {
        Ok(match self.app.graph().follow::<PrincipalView>(principal).await? {
            Followed::Held { project, found, .. } => {
                let project = match &project {
                    Whose::This => &self.app.project.name,
                    Whose::Other(p) => &p.name,
                };
                format!("@{} ({}, {project})", found.handle()?, naming::what(&found))
            }
            Followed::NotHeld => ops::not_followed(&principal.to_base64()),
        })
    }

    /// `text` in quotation marks on one line, what it names by its name.
    async fn quoted(&self, text: Option<String>) -> Result<String> {
        Ok(in_quotes(&ops::render_references(self.app.graph(), &text.unwrap_or_default()).await?))
    }
}
