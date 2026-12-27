//! `fwd intention`: intentions, through `fwd_core::intentions` (docs/design/cli.md, "Intentions").
//! Each answer is built from the intention's views, as JSON or as text for people.

use crate::{given_text, made_json, message_json, principal_for, to_text, App, Format};
use ankurah::EntityId;
use ankurah_commons::records::{ClosedView, EditedView};
use anyhow::{bail, Result};
use clap::Subcommand;
use fwd_core::decision_log::date;
use fwd_core::intentions::{self, Assigned, IntentionParts};
use fwd_core::messages::MessageParts;
use fwd_core::model::{PlacementView, RelationView};
use fwd_core::ops::{self, Kind};
use fwd_core::project_graph::{Followed, InProjectView, ProjectGraph, Whose};
use fwd_core::rules::short_id;
use fwd_core::working_set::{self, Extent};
use serde_json::{json, Value};
use std::collections::HashSet;

const INTENTION: &[Kind] = &[Kind::Intention];

#[derive(Subcommand, Debug)]
pub(crate) enum IntentionCommand {
    /// Record an intention in this project, in the words of whoever wants it.
    Create {
        #[arg(allow_hyphen_values = true)]
        title: String,
        /// The words, as their speaker gave them; `-` reads them from standard input.
        #[arg(long, allow_hyphen_values = true)]
        words: String,
        /// The person whose words they are, when you write them down for them: a name in this
        /// project, or an id of any project.
        #[arg(long)]
        said_by: Option<String>,
    },
    /// This project's intentions; with --active, yours.
    List {
        /// Your active intentions, of any project: those assigned to you that have not ended.
        #[arg(long)]
        active: bool,
    },
    /// Show an intention, of any project.
    Show {
        #[arg(allow_hyphen_values = true)]
        id: String,
    },
    /// Respond to an intention of any project: a comment on it, made where it is placed, which
    /// reaches whoever it is assigned to and whoever's words it is in.
    Respond {
        #[arg(allow_hyphen_values = true)]
        id: String,
        /// `-` reads it from standard input.
        #[arg(allow_hyphen_values = true)]
        text: String,
    },
    /// Give an intention a new title, new words, or both, as its speaker, or writing down what the
    /// speaker says (--said-by). A comment on it says what changed, which reaches whoever it is
    /// assigned to and whoever's words it is in.
    Reword {
        #[arg(allow_hyphen_values = true)]
        id: String,
        /// `-` reads it from standard input.
        #[arg(long, allow_hyphen_values = true)]
        title: Option<String>,
        /// `-` reads them from standard input.
        #[arg(long, allow_hyphen_values = true)]
        words: Option<String>,
        #[arg(long)]
        said_by: Option<String>,
        /// Words of yours the comment carries after what changed; `-` reads them from standard
        /// input.
        #[arg(long, allow_hyphen_values = true)]
        note: Option<String>,
    },
    /// Mark an intention fulfilled; --reason may say how. A comment on it says so, which reaches
    /// whoever it is assigned to and whoever's words it is in.
    Fulfil {
        #[arg(allow_hyphen_values = true)]
        id: String,
        /// `-` reads it from standard input.
        #[arg(long, allow_hyphen_values = true)]
        reason: Option<String>,
        #[arg(long)]
        said_by: Option<String>,
        /// Words of yours the comment carries after how it ended; `-` reads them from standard
        /// input.
        #[arg(long, allow_hyphen_values = true)]
        note: Option<String>,
    },
    /// Withdraw an intention, saying why. A comment on it says so, which reaches whoever it is
    /// assigned to and whoever's words it is in.
    Withdraw {
        #[arg(allow_hyphen_values = true)]
        id: String,
        /// `-` reads it from standard input.
        #[arg(long, allow_hyphen_values = true)]
        reason: String,
        #[arg(long)]
        said_by: Option<String>,
        /// Words of yours the comment carries after why it was withdrawn; `-` reads them from
        /// standard input.
        #[arg(long, allow_hyphen_values = true)]
        note: Option<String>,
    },
    /// Assign an intention of any project to yourself: it is one of your active intentions until
    /// it ends or is unassigned.
    Assign {
        #[arg(allow_hyphen_values = true)]
        id: String,
        /// Whom to assign it to: yourself, the one principal it is assigned to for now.
        #[arg(long)]
        to: Option<String>,
    },
    /// Take an intention off yourself, or, as a person, off the principals --to names. A comment on
    /// it says whom it was taken off, which reaches them, whoever it is still assigned to and
    /// whoever's words it is in.
    Unassign {
        #[arg(allow_hyphen_values = true)]
        id: String,
        /// Whom to take it off: yourself, or, for a person, anyone; once for each.
        #[arg(long, allow_hyphen_values = true)]
        to: Vec<String>,
        /// Words of yours the comment carries after whom it was taken off; `-` reads them from
        /// standard input.
        #[arg(long, allow_hyphen_values = true)]
        note: Option<String>,
    },
}

pub(crate) async fn intention(app: &App, command: IntentionCommand) -> Result<()> {
    let graph = app.graph();
    match command {
        IntentionCommand::Create { title, words, said_by } => {
            let said_by = speaker_named(app, said_by).await?;
            let made = intentions::create(graph, app.me, &title, given_text(app, words)?, said_by).await?;
            print_made(app, &made).await
        }
        IntentionCommand::List { active: false } => {
            let mut listed = graph.all::<(PlacementView, IntentionParts)>().await?;
            listed.sort_by_key(|(placement, _)| placement.id());
            print_intentions(app, &listed).await
        }
        IntentionCommand::List { active: true } => {
            // The principals `fwd context` reads for the caller, in every project, without their
            // sections.
            let principals = Extent { sections: Vec::new(), ready_in: None, ready: 0, unread: 0, hold_reasons: false };
            let (mut listed, mut active, mut unreadable) = (HashSet::new(), Vec::new(), Vec::new());
            for h in working_set::read(graph, app.holder(), &principals).await? {
                for Assigned { id, intention: assigned, .. } in intentions::assigned_to(graph, h.principal).await? {
                    if !listed.insert(id) {
                        continue;
                    }
                    // Ankurah's typed fetch selects only entities that carry every component it
                    // names, never those that lack one, so the ended ones, which carry `Closed`, are
                    // dropped from what was read.
                    match assigned {
                        Followed::Held { found, .. } => {
                            match intentions::outcome(graph.component_of::<ClosedView>(&found.0).await?.as_ref()) {
                                Ok(Some(_)) => {}
                                Ok(None) => active.push(found),
                                Err(_) => unreadable.push(id),
                            }
                        }
                        Followed::NotHeld => unreadable.push(id),
                    }
                }
            }
            if let Some(first) = unreadable.iter().min() {
                let n = unreadable.len();
                app.note(format!(
                    "fwd: {n} intentions assigned to you could not be read, the first {}",
                    short_id(first)
                ));
            }
            print_intentions(app, &active).await
        }
        IntentionCommand::Show { id } => {
            let id = app.id(&id, INTENTION).await?;
            print_intention(app, &graph.get::<(PlacementView, IntentionParts)>(id).await?).await
        }
        IntentionCommand::Respond { id, text } => {
            let record = followed_intention(app, &id).await?;
            let made = intentions::respond(graph, app.me, &record, &given_text(app, text)?).await?;
            if app.format == Format::Pane {
                return Ok(());
            }
            let m: (PlacementView, MessageParts) = graph.graph_of(&record.0)?.get(made).await?;
            app.print_made(made_json(message_json(graph, &m).await?), to_text)
        }
        IntentionCommand::Reword { id, mut title, mut words, said_by, mut note } => {
            given_texts(app, [title.as_mut(), words.as_mut(), note.as_mut()])?;
            let record = graph.get::<(PlacementView, IntentionParts)>(app.id(&id, INTENTION).await?).await?;
            let said_by = speaker_named(app, said_by).await?;
            let (title, words, note) = (title.as_deref(), words.as_deref(), note.as_deref());
            intentions::reword(graph, app.me, &record, title, words, said_by, note).await?;
            print_intention(app, &record).await
        }
        IntentionCommand::Fulfil { id, mut reason, said_by, mut note } => {
            given_texts(app, [reason.as_mut(), note.as_mut()])?;
            let record = graph.get::<(PlacementView, IntentionParts)>(app.id(&id, INTENTION).await?).await?;
            let said_by = speaker_named(app, said_by).await?;
            intentions::fulfil(graph, app.me, &record, reason.as_deref(), said_by, note.as_deref()).await?;
            print_intention(app, &record).await
        }
        IntentionCommand::Withdraw { id, mut reason, said_by, mut note } => {
            given_texts(app, [Some(&mut reason), note.as_mut()])?;
            let record = graph.get::<(PlacementView, IntentionParts)>(app.id(&id, INTENTION).await?).await?;
            let said_by = speaker_named(app, said_by).await?;
            intentions::withdraw(graph, app.me, &record, &reason, said_by, note.as_deref()).await?;
            print_intention(app, &record).await
        }
        IntentionCommand::Assign { id, to } => {
            let record = followed_intention(app, &id).await?;
            let to = principal_for(app, to.as_deref().map(|t| t.trim_start_matches('@'))).await?;
            let assignment = intentions::assign(graph, app.me, &record, to).await?;
            print_assignment(app, &record, &assignment).await
        }
        IntentionCommand::Unassign { id, to, mut note } => {
            given_texts(app, [note.as_mut()])?;
            let record = followed_intention(app, &id).await?;
            // No --to names the caller.
            let mut from = Vec::with_capacity(to.len().max(1));
            for named in &to {
                from.push(principal_anywhere(app, named).await?);
            }
            if to.is_empty() {
                from.push(principal_for(app, None).await?);
            }
            let off = intentions::unassign_from(graph, app.me, &record, &from, note.as_deref()).await?;
            match app.format {
                Format::Pane => Ok(()),
                Format::Text => {
                    // Those it was taken off, else those it was asked to take it off, none of which
                    // held it.
                    let (still, named) = if off.is_empty() { ("not", &from) } else { ("no longer", &off) };
                    let mut whom = Vec::with_capacity(named.len());
                    for principal in named {
                        whom.push(format!("@{}", ops::handle_of(graph, *principal).await?));
                    }
                    println!("{}: {still} assigned to {}", heading(graph, &record).await?, whom.join(", "));
                    Ok(())
                }
                _ => app.print(json!({"retracted": off.len()})),
            }
        }
    }
}

/// The intention `typed` names, of any project, wherever it is: one is assigned, answered and
/// taken off from whichever project the command runs in, by a principal of that project.
async fn followed_intention(app: &App, typed: &str) -> Result<(PlacementView, IntentionParts)> {
    let id = app.id(typed, INTENTION).await?;
    match app.graph().follow::<(PlacementView, IntentionParts)>(id).await? {
        Followed::Held { found, .. } => Ok(found),
        Followed::NotHeld => bail!("{} names no intention the node holds", short_id(&id)),
    }
}

/// What `assign` answers: the relation that assigns the intention `record`, as JSON `made`, or for
/// people the intention's heading and to whom it is assigned.
async fn print_assignment(
    app: &App,
    record: &(PlacementView, IntentionParts),
    assignment: &RelationView,
) -> Result<()> {
    let graph = app.graph();
    match app.format {
        Format::Text => {
            let whom = ops::handle_of(graph, assignment.to_id()?).await?;
            println!("{}: assigned to @{whom}", heading(graph, record).await?);
            Ok(())
        }
        _ => app.print(made_json(ops::json_of_relation(assignment)?)),
    }
}

/// An intention's first line for people: its short id, its title, and its project when that is
/// not `graph`'s.
async fn heading(
    graph: &ProjectGraph,
    (placement, (_, title, ..)): &(PlacementView, IntentionParts),
) -> Result<String> {
    Ok(format!("{} {}{}", short_id(&placement.id()), title.title()?, elsewhere(graph, placement).await?))
}

/// The person `--said-by` names, by [`principal_anywhere`]'s rule.
async fn speaker_named(app: &App, said_by: Option<String>) -> Result<Option<EntityId>> {
    let Some(named) = said_by else { return Ok(None) };
    Ok(Some(principal_anywhere(app, &named).await?))
}

/// The principal `named` names, as `--said-by` and `unassign --to` take one: by name, one of this
/// project's principals; by id, whole or its start, one of any project's, since an intention is
/// in the words of, and assigned to, principals of any project.
async fn principal_anywhere(app: &App, named: &str) -> Result<EntityId> {
    let named = named.trim_start_matches('@');
    match principal_for(app, Some(named)).await {
        Ok(here) => Ok(here),
        Err(_) if ops::may_start_an_id(named) => app.id(named, &[Kind::Principal]).await,
        Err(none) => Err(none),
    }
}

/// Reads standard input whole into the one of the texts a command was given as `-` ([`given_text`]),
/// leaving each other as typed. Standard input is read once, so two given as `-` are refused rather
/// than the second read as nothing.
fn given_texts<const N: usize>(app: &App, texts: [Option<&mut String>; N]) -> Result<()> {
    let mut texts: Vec<&mut String> = texts.into_iter().flatten().collect();
    if texts.iter().filter(|t| t.as_str() == "-").count() > 1 {
        bail!("standard input is read once, so give `-` to one of the texts alone");
    }
    for text in &mut texts {
        **text = given_text(app, std::mem::take(*text))?;
    }
    Ok(())
}

/// What a change to the intention `record` answers: the intention as it stands, as JSON or as text
/// for people; nothing when a pane pressed it, whose view shows the change, so that nothing read
/// after the change can fail it.
async fn print_intention(app: &App, record: &(PlacementView, IntentionParts)) -> Result<()> {
    match app.format {
        Format::Pane => Ok(()),
        Format::Text => {
            println!("{}", intention_text(app.graph(), record).await?);
            Ok(())
        }
        _ => app.print(intention_json(app.graph(), record).await?),
    }
}

async fn print_intentions(app: &App, records: &[(PlacementView, IntentionParts)]) -> Result<()> {
    let graph = app.graph();
    match app.format {
        Format::Text => {
            let mut blocks = Vec::with_capacity(records.len());
            for record in records {
                blocks.push(intention_text(graph, record).await?);
            }
            println!("{}", blocks.join("\n"));
            Ok(())
        }
        _ => {
            let mut listed = Vec::with_capacity(records.len());
            for record in records {
                listed.push(intention_json(graph, record).await?);
            }
            app.print(Value::Array(listed))
        }
    }
}

/// What `create` answers: the intention it made, or, when that cannot be read back, its id alone
/// and a note saying so, since it was made all the same and running the command again would make
/// it twice.
async fn print_made(app: &App, record: &(PlacementView, IntentionParts)) -> Result<()> {
    let graph = app.graph();
    let id = record.0.id();
    let unread = |why: anyhow::Error| {
        app.note(format!(
            "NOTE: the intention {} was made, but it could not be read back ({why:#}); `fwd intention list` lists it, and running this command again would make the intention twice",
            short_id(&id)
        ))
    };
    match app.format {
        Format::Text => {
            match intention_text(graph, record).await {
                Ok(text) => println!("{text}"),
                Err(why) => {
                    unread(why);
                    println!("{}", id.to_base64());
                }
            }
            Ok(())
        }
        _ => match intention_json(graph, record).await {
            Ok(v) => app.print(made_json(v)),
            Err(why) => {
                unread(why);
                app.print(made_json(json!({"id": id.to_base64()})))
            }
        },
    }
}

/// The name of the project whose record is `project`, when it is not `graph`'s.
async fn other_project(graph: &ProjectGraph, project: EntityId) -> Result<Option<String>> {
    Ok(graph.projects_named(&[project]).await?.into_iter().find_map(|(_, whose)| match whose {
        Whose::Other(p) => Some(p.name),
        Whose::This => None,
    }))
}

/// An intention as JSON: the fields of its components, its description as `words` and where it
/// stands as `status`, each principal by its id with its name beside it, whose words its latest
/// quotation says the description holds (`speaker`), and its project when that is not `graph`'s.
pub(crate) async fn intention_json(graph: &ProjectGraph, record: &(PlacementView, IntentionParts)) -> Result<Value> {
    let (placement, (_, title, description, created)) = record;
    let edited = graph.component_of::<EditedView>(placement).await?;
    let closed = graph.component_of::<ClosedView>(placement).await?;
    let created_by = created.by()?.id()?;
    let speaker = intentions::whose_words(graph, placement.id()).await?.and_then(|(speaker, _)| speaker);
    let edited_by = match &edited {
        Some(e) => e.by()?.map(|by| by.id()).transpose()?,
        None => None,
    };
    let closed_by = match &closed {
        Some(c) => c.by()?.map(|by| by.id()).transpose()?,
        None => None,
    };
    let mut v = json!({
        "id": placement.id().to_base64(),
        "kind": "intention",
        "title": title.title()?,
        "words": ops::text(description.description())?,
        "status": intentions::status(intentions::outcome(closed.as_ref())?),
        "created_by": created_by.to_base64(),
        "created_by_handle": ops::handle_of(graph, created_by).await?,
        "created": created.created()?.unix_millis(),
        "speaker": speaker.map(|s| s.to_base64()),
        "speaker_handle": optional_handle(graph, speaker).await?,
        "edited_by": edited_by.map(|by| by.to_base64()),
        "edited_by_handle": optional_handle(graph, edited_by).await?,
        "edited": edited.as_ref().map(EditedView::edited).transpose()?.map(|at| at.unix_millis()),
        "closed_by": closed_by.map(|by| by.to_base64()),
        "closed_by_handle": optional_handle(graph, closed_by).await?,
        "closed": closed.as_ref().map(ClosedView::closed).transpose()?.flatten().map(|at| at.unix_millis()),
        "closed_reason": closed.as_ref().map(ClosedView::reason).transpose()?.flatten(),
    });
    if let Some(project) = other_project(graph, placement.project_id()?).await? {
        v["project"] = json!(project);
    }
    Ok(v)
}

/// The name of the principal `id` names, as [`ops::handle_of`] gives it, when there is an `id`.
async fn optional_handle(graph: &ProjectGraph, id: Option<EntityId>) -> Result<Option<String>> {
    Ok(match id {
        Some(id) => Some(ops::handle_of(graph, id).await?),
        None => None,
    })
}

/// An intention for people: its short id, its title, where it stands and its project when that is
/// not `graph`'s; under it, when a quotation names its speaker, whose words the description holds,
/// when they were written down, and by whom when that was someone else; then the description, and
/// why it ended when its `Closed` says.
async fn intention_text(graph: &ProjectGraph, record: &(PlacementView, IntentionParts)) -> Result<String> {
    let (placement, (_, title, description, _)) = record;
    let closed = graph.component_of::<ClosedView>(placement).await?;
    let status = intentions::status(intentions::outcome(closed.as_ref())?);
    let mut text =
        format!("{} {} [{status}]{}", short_id(&placement.id()), title.title()?, elsewhere(graph, placement).await?);
    if let Some((speaker, day, writer)) = spoken(graph, record).await? {
        text.push_str(&format!("\n  @{speaker}, {day}"));
        if let Some(writer) = writer {
            text.push_str(&format!(", written down by @{writer}"));
        }
    }
    text.push_str(&words_after(&ops::text(description.description())?));
    if let Some(reason) = closed.as_ref().map(ClosedView::reason).transpose()?.flatten() {
        text.push_str(&format!("\n  {status}: {reason}"));
    }
    Ok(text)
}

/// ` in <project>` for an intention of another project than `graph`'s, else nothing.
async fn elsewhere(graph: &ProjectGraph, placement: &PlacementView) -> Result<String> {
    Ok(other_project(graph, placement.project_id()?).await?.map(|p| format!(" in {p}")).unwrap_or_default())
}

/// Whose words an intention's description holds, by name, as its latest quotation says; the day
/// they were written down; and the name of whoever wrote them down, when that was not their
/// speaker. None when no quotation names a speaker for it.
pub(crate) async fn spoken(
    graph: &ProjectGraph,
    (placement, _): &(PlacementView, IntentionParts),
) -> Result<Option<(String, String, Option<String>)>> {
    let Some((Some(speaker), recorded)) = intentions::whose_words(graph, placement.id()).await? else {
        return Ok(None);
    };
    let writer = optional_handle(graph, Some(recorded.by()?.id()?).filter(|by| *by != speaker)).await?;
    Ok(Some((ops::handle_of(graph, speaker).await?, date(recorded.created()?.unix_millis()), writer)))
}

/// `words` after the line that says whose they are: a colon, then each of their lines indented;
/// nothing for no words.
pub(crate) fn words_after(words: &str) -> String {
    if words.is_empty() {
        return String::new();
    }
    let lines: String =
        words.lines().map(|l| if l.is_empty() { "\n".to_string() } else { format!("\n    {l}") }).collect();
    format!(":{lines}")
}
