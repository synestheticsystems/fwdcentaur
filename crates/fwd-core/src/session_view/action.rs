//! What the person can do from a row: each act with the command that makes it, the principal it is
//! made as and the text it asks them for. Which acts a row offers is said where the row is made: the
//! Answer of a question that waits on the person in `sections`, those of an intention in
//! `intention`.

use crate::project_graph::ProjectRecord;
use ankurah::EntityId;
use serde::Serialize;

/// What the person can do from a row: run the program `fwd` with `args`, no shell, from any
/// directory, with no session in its environment. The arguments name the project and the person's
/// principal there by its id, so the command acts as the principal the view checked; text the
/// person types goes to its standard input. `act` names the act the arguments make and `by` the
/// principal they make it as, so that a reader that makes the act itself need not read them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Action {
    pub label: String,
    pub args: Vec<String>,
    pub input: Option<Input>,
    pub act: Act,
    /// The person's principal in the record's project, written as its base64, which `args` name
    /// after `--as`.
    pub by: EntityId,
}

/// Which act an action makes, of the record its row shows, with what `args` give it beyond the
/// person's text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    /// A reply to the question, in its thread (`fwd reply`).
    Answer,
    /// A comment on the intention (`intentions::respond`).
    Respond,
    /// A new title for the intention, the text the title (`intentions::reword`, given a title alone).
    Retitle,
    /// The intention withdrawn, the text why (`intentions::withdraw`).
    Withdraw,
    /// The intention taken off `from`, the principals of the session's own thread that hold it,
    /// written as their base64, the text a note (`intentions::unassign_from`).
    Unassign { from: Vec<EntityId> },
}

/// The text an action asks the person for, which goes to the command's standard input whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Input {
    pub prompt: String,
    pub multiline: bool,
    /// What goes to standard input in place of the person's text when they type none, where the
    /// act needs some: none where the command takes no text as it is.
    pub default: Option<String>,
}

/// The action `act`, labelled `label`, that runs `command` in `project` as `by`, the person's
/// principal there, saying nothing when it succeeds and one line on standard error when it fails
/// (`--format pane`), with the text `input` asks for on standard input.
pub(super) fn pane_action(
    act: Act,
    label: &str,
    project: &ProjectRecord,
    by: EntityId,
    command: &[String],
    input: Input,
) -> Action {
    let mut args: Vec<String> = ["--project", &project.uuid.to_string(), "--as", &by.to_base64(), "--format", "pane"]
        .into_iter()
        .map(str::to_string)
        .collect();
    args.extend(command.iter().cloned());
    Action { label: label.into(), args, input: Some(input), act, by }
}
