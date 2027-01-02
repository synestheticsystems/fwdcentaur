//! `fwd memory`: memories, through `fwd_core::memories` (docs/design/cli.md, "Memories"). An agent
//! writes one down, reads its own back, finds another's with where it stands said first, attaches
//! it, says that one bore on its work, and lets it go.

mod as_json;
mod as_text;
#[cfg(test)]
mod no_principal_yet;
mod print;

use crate::{after_the_flags, given_text, given_texts, principal_anywhere, App};
use anyhow::{anyhow, bail, Error, Result};
use clap::Subcommand;
use fwd_core::memories::{self, Actor, Attachees, NewMemory, Occasion, PlacedMemory};
use fwd_core::model::{MemoryView, PlacementView};
use fwd_core::ops::{self, Kind, NamesNothing};
use fwd_core::project_graph::Followed;
use fwd_core::rules::short_id;
use print::{Names, Printer, Titles};

const MEMORY: &[Kind] = &[Kind::Memory];
const TOUCH: &str = "fwd memory touch --for '<what it bore on>' <id>...";
const DETACH: &str = "fwd memory detach --reason '<why>' [--from <principal>]... <id>...";

#[derive(Subcommand, Debug)]
pub(crate) enum MemoryCommand {
    /// Write down something you learned that a later reader should know or act on, in this project,
    /// attached to your session.
    ///
    /// What a person ruled is a decision, what is wanted is an intention, what concerns one task is a
    /// comment on it, and where work stands is its tasks. A memory is what is left. Where one of this
    /// project says the same sentence already, whoever wrote it down, that one is named, for you to
    /// attach where it is not attached to you already, and none is made.
    ///
    /// Example:
    ///   fwd memory create 'On version 0.24 of its library the websocket client retries reads alone'
    ///     --why 'the next agent sends a write again and makes two records, as the reconnect test did'
    Create {
        /// One sentence that stands alone, of at most 200 characters, since every list shows it
        /// alone. What limits the lesson belongs in it (`On version 0.24 of its library ...`).
        ///
        /// `-` reads it from standard input.
        #[arg(allow_hyphen_values = true)]
        title: String,
        /// What the next reader would do wrong without this, and how you know.
        ///
        /// `-` reads it from standard input.
        #[arg(long, allow_hyphen_values = true)]
        why: String,
        /// What the sentence cannot carry, where there is anything.
        ///
        /// `-` reads it from standard input.
        #[arg(long, default_value = "", hide_default_value = true, allow_hyphen_values = true)]
        description: String,
    },
    /// The memories attached to you, of any project, the last that came to you first; with
    /// --session, those attached to your session; with --all, this project's. One that is not
    /// attached to you says to whom it is attached, or was, before anything else.
    List {
        /// Those attached to your whole session: its own thread and its subagents, finished ones
        /// among them.
        #[arg(long, conflicts_with = "all")]
        session: bool,
        /// Every memory of this project, attached to someone or not, the last written down first.
        #[arg(long)]
        all: bool,
    },
    /// Show a memory of any project: first whether it is attached to you, and to whom it is or was if
    /// it is not; then its sentence, why it was written down, by whom, what it bore on last, and who
    /// let it go and why.
    Show {
        #[arg(allow_hyphen_values = true)]
        id: String,
    },
    /// Attach one or more memories, of any project, to yourself, so that your session keeps them at
    /// hand. Check first that each fits your work: it holds where it was learned. One attached to you
    /// already stays as it is. All of them are attached or none, within one project.
    Attach {
        /// The memories, by id or its first characters.
        ///
        /// An id may start with `-`, so every word after the first id is read as another id.
        #[arg(allow_hyphen_values = true, required = true)]
        ids: Vec<String>,
    },
    /// Say that one or more memories bore on your work just now, attached to you or not. Touch what
    /// was relevant to what you did, and not everything that is attached to you: a touch says that a
    /// memory was of use. One is kept for each memory, agent and hour of the clock, and another where it
    /// names work that no touch of that hour does.
    ///
    /// The memories come last, after --for.
    #[command(override_usage = TOUCH)]
    Touch {
        /// What they bore on, in a few words. Name the task, the question or the intention in double
        /// brackets where there is one (`[[<id>]]`), so that the memory can be found from it.
        ///
        /// `-` reads it from standard input.
        #[arg(long = "for", value_name = "WHAT", allow_hyphen_values = true)]
        occasion: String,
        /// The memories, by id or its first characters.
        ///
        /// They come last: an id may start with `-`, so every word after the first id is read as another
        /// id.
        #[arg(allow_hyphen_values = true, required = true, value_parser = memory_to_touch)]
        ids: Vec<String>,
    },
    /// Take one or more memories off your session, saying why. The session's own thread takes them
    /// off the whole session, a subagent off itself. A memory stays after it is detached, and says who
    /// let it go and why.
    ///
    /// All of them are detached or none, within one project. A person names whom to take them off with
    /// --from. The memories come last, after the flags.
    #[command(override_usage = DETACH)]
    Detach {
        /// Why they are let go, which whoever finds them later reads.
        ///
        /// `-` reads it from standard input.
        #[arg(long, allow_hyphen_values = true)]
        reason: String,
        /// For a person: whom to take them off, by a name of this project or an id of any; once for
        /// each.
        #[arg(long, allow_hyphen_values = true)]
        from: Vec<String>,
        /// The memories, by id or its first characters.
        ///
        /// They come last: an id may start with `-`, so every word after the first id is read as another
        /// id.
        #[arg(allow_hyphen_values = true, required = true, value_parser = memory_to_detach)]
        ids: Vec<String>,
    },
}

/// A memory `fwd memory touch` takes, which comes after its flags ([`after_the_flags`]).
fn memory_to_touch(typed: &str) -> std::result::Result<String, String> {
    after_the_flags(typed, ("memory", "memories"), &["--for"], TOUCH)
}

/// A memory `fwd memory detach` takes, which comes after its flags ([`after_the_flags`]).
fn memory_to_detach(typed: &str) -> std::result::Result<String, String> {
    after_the_flags(typed, ("memory", "memories"), &["--reason", "--from"], DETACH)
}

/// Runs `command`. `list` and `show` go by whose the memories are, and not by whom the command acts as,
/// since a caller that has no principal yet reads too, and holds none. Every other command writes, as the
/// [`Actor`] it is run by.
pub(crate) async fn memory(app: &App, command: MemoryCommand) -> Result<()> {
    let graph = app.graph();
    match command {
        MemoryCommand::Create { mut title, mut why, mut description } => {
            let actor = actor(app).await?;
            given_texts(app, [Some(&mut title), Some(&mut why), Some(&mut description)])?;
            let new = NewMemory { title: &title, why: &why, description: &description };
            Printer { app, whose: actor.whose() }.made(&memories::create(graph, &actor, new).await?).await
        }
        MemoryCommand::List { session, all } => {
            let whose = Attachees::read(graph, app.holder()).await?;
            let printer = Printer { app, whose: &whose };
            if all {
                return printer.project(memories::of_project(graph).await?).await;
            }
            let (principals, whom) = match (session, whose.session()) {
                (false, _) => (whose.principals(), "you"),
                (true, Some(principals)) => (principals, "your session"),
                (true, None) => bail!("refused: no session is known for whoever runs this command, so there is none to list the memories of; `fwd memory list` lists those attached to you, and `--all` every one of this project"),
            };
            printer.attached(memories::attached_to_any(graph, principals).await?, whom).await
        }
        MemoryCommand::Show { id } => {
            let whose = Attachees::read(graph, app.holder()).await?;
            Printer { app, whose: &whose }.shown(&followed(app, &id).await?).await
        }
        MemoryCommand::Attach { ids } => {
            let actor = actor(app).await?;
            let memories = all_followed(app, &ids).await?;
            // What an act answers with is read before the act writes, so that no read that fails afterwards
            // has an act that was done answer that it was not.
            let titles = Titles::read(&memories)?;
            let attached = memories::attach(graph, &actor, &memories).await?;
            Printer { app, whose: actor.whose() }.attached_now(&titles, &attached)
        }
        MemoryCommand::Touch { occasion, ids } => {
            let actor = actor(app).await?;
            let occasion = given_text(app, occasion)?;
            let memories = all_followed(app, &ids).await?;
            let occasion = Occasion { words: &occasion, scope: app.scope, at: fwd_core::now_ms() };
            let (titles, names) = (Titles::read(&memories)?, Names::of_actor(graph, &actor).await?);
            let touches = memories::touch(graph, &actor, &memories, occasion).await?;
            Printer { app, whose: actor.whose() }.touched(&titles, &names, &touches)
        }
        MemoryCommand::Detach { reason, from, ids } => {
            let actor = actor(app).await?;
            let reason = given_text(app, reason)?;
            let mut whom = Vec::with_capacity(from.len());
            for named in &from {
                whom.push(principal_anywhere(app, named).await?);
            }
            let memories = all_followed(app, &ids).await?;
            let (titles, names) = (Titles::read(&memories)?, Names::of_attached(graph, &memories).await?);
            let detached = memories::detach(graph, &actor, &memories, &whom, &reason).await?;
            Printer { app, whose: actor.whose() }.detached(&titles, &names, &detached)
        }
    }
}

/// Whoever runs `app`'s command, which writes.
async fn actor(app: &App) -> Result<Actor> {
    Actor::read(app.graph(), app.me, app.holder()).await
}

/// The memory `typed` names, wherever it is: one is attached, touched and detached from whichever
/// project the command runs in, by an agent of that project. One that lacks a part, whose id a list gives
/// among those that could not be read, is refused as one that cannot be, and not as one there is none of.
async fn followed(app: &App, typed: &str) -> Result<PlacedMemory> {
    let (graph, id) = (app.graph(), app.id(typed, MEMORY).await?);
    if let Followed::Held { found, .. } = graph.follow::<PlacedMemory>(id).await? {
        return Ok(found);
    }
    // By the two components that say that it is a memory, since any other may be the one it lacks.
    match graph.follow::<(PlacementView, MemoryView)>(id).await? {
        Followed::Held { .. } => {
            bail!("the memory {} cannot be read: it lacks a part that every memory has", short_id(&id))
        }
        Followed::NotHeld => bail!("{} names no memory the node holds", short_id(&id)),
    }
}

/// The memory each of `typed` names, in order, every one found before any is acted on.
async fn all_followed(app: &App, typed: &[String]) -> Result<Vec<PlacedMemory>> {
    let mut found = Vec::with_capacity(typed.len());
    for one in typed {
        found.push(followed(app, one).await.map_err(|refused| with_where_flags_stand(one, refused))?);
    }
    Ok(found)
}

/// `refused`, the refusal of `typed`, one word of a list of ids. Where the word begins as a flag does and
/// is no id, nor the start of one, it says where flags stand too: the list takes in every word after its
/// first, so a flag that every command has, such as `--format`, is read as an id there. A start several
/// ids share, and a read that failed, are refused as they are.
fn with_where_flags_stand(typed: &str, refused: Error) -> Error {
    let names_none =
        !ops::may_start_an_id(typed) || matches!(refused.downcast_ref(), Some(NamesNothing::StartOfAnId { .. }));
    if !typed.starts_with("--") || !names_none {
        return refused;
    }
    anyhow!("{refused}. Flags stand before the ids, since every word after the first id is read as an id")
}

#[cfg(test)]
mod tests {
    use super::{DETACH, TOUCH};
    use crate::Cli;
    use clap::{CommandFactory, Parser};
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    /// What a command line that a text names starts with.
    const COMMAND: &str = "fwd memory ";

    /// Every file under `folder` whose name ends with `extension`.
    fn files(folder: &Path, extension: &str, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).expect("a folder of the repository") {
            let path = entry.expect("its entry").path();
            if path.is_dir() {
                files(&path, extension, found);
            } else if path.extension().is_some_and(|e| e == extension) {
                found.push(path);
            }
        }
    }

    /// The command lines of `fwd memory` that `text` names, each as it is written: between backticks or
    /// quotation marks, or as a line of an example, up to its comment.
    fn lines_named(text: &str) -> Vec<&str> {
        let named = |(at, _): (usize, &str)| {
            let rest = &text[at..];
            let end = match text[..at].chars().next_back() {
                Some(mark @ ('`' | '"')) => rest.find(mark),
                Some('\n') => rest.find(['\n', '#']),
                _ => return None,
            };
            Some(rest[..end.unwrap_or(rest.len())].trim())
        };
        text.match_indices(COMMAND).filter_map(named).filter(|line| *line != COMMAND.trim()).collect()
    }

    /// `line` in each way its brackets may be read: without what they hold, and with each of what they
    /// offer.
    fn readings(line: &str) -> Vec<String> {
        let Some((before, rest)) = line.split_once('[') else { return vec![line.to_string()] };
        let (offered, after) = rest.split_once(']').expect("a bracket that closes");
        let each = std::iter::once("").chain(offered.split(" | "));
        each.flat_map(|one| readings(&format!("{before}{one}{after}"))).collect()
    }

    /// The words of `line` as a shell gives them, with one word for each thing its writer leaves to be
    /// filled in: `<why>`, `'<one sentence>'`, or a value of a format string.
    fn words(line: &str) -> Vec<String> {
        let (mut words, mut word, mut quoted, mut left_open) = (Vec::new(), String::new(), false, false);
        for c in line.replace("...", "").chars() {
            match c {
                '\'' => quoted = !quoted,
                '<' => left_open = true,
                '>' => left_open = false,
                ' ' if !quoted && !left_open => words.push(std::mem::take(&mut word)),
                c => word.push(c),
            }
        }
        words.push(word);
        words.into_iter().filter(|word| !word.is_empty()).collect()
    }

    /// Every command line that a refusal, the help or a document names is one the command takes, so that a
    /// flag renamed, or an argument moved, fails here where a text still gives the old one. A line that
    /// names a command alone (`fwd memory touch`) names one there is.
    #[test]
    fn every_command_line_a_text_names_is_one_the_command_takes() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut sources = Vec::new();
        for crate_ in ["fwd", "fwd-core", "fwd-web"] {
            files(&repository.join("crates").join(crate_).join("src"), "rs", &mut sources);
        }
        files(&repository.join("docs/design"), "md", &mut sources);
        let mut texts: Vec<String> =
            sources.iter().map(|path| std::fs::read_to_string(path).expect("a text of the repository")).collect();
        // An example of the help is written over several lines, and is one command line.
        let mut cli = Cli::command();
        let memory = cli.find_subcommand_mut("memory").expect("the command");
        for command in memory.get_subcommands_mut() {
            let help = command.render_long_help().to_string();
            if let Some((_, example)) = help.split_once("Example:") {
                let example = example.split("\n\n").next().unwrap_or_default();
                texts.push(format!("\n{}", example.split_whitespace().collect::<Vec<_>>().join(" ")));
            }
        }

        let mut named = BTreeSet::new();
        for line in texts.iter().flat_map(|text| lines_named(text)).chain([TOUCH, DETACH]) {
            for reading in readings(line) {
                let given = words(&reading);
                let command = given[2].clone();
                if given.len() == 3 {
                    assert!(memory.find_subcommand(&command).is_some(), "`{line}` names no command");
                }
                match Cli::try_parse_from(&given) {
                    Err(e) if given.len() > 3 => panic!("`{line}`, read as {given:?}, is refused: {e}"),
                    _ => named.insert(command),
                };
            }
        }
        let every: BTreeSet<String> = memory.get_subcommands().map(|c| c.get_name().to_string()).collect();
        assert_eq!(named, every, "each command is named by a text");
    }
}
