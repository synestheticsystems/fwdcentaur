//! `prime`, the name `fwd context` had until D296 ("fwd prime is renamed fwd context", 2026-12-22),
//! which hooks, skills and scripts kept outside this repository still call. The grammar takes it as
//! another name of the command, one the help does not list (`crate::Command::Context`), and a
//! command line that gives it runs as `fwd context` does and prints the same on standard output,
//! saying on standard error that the command is `fwd context` now ([`SENTENCE`]). It is kept for
//! those callers alone: once they have moved, this module goes, with the grammar's mention of it and
//! the two calls `crate::run_cli` makes here.

use super::say;
use crate::{Cli, Command};
use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::CommandFactory;
use std::ffi::OsString;

/// The old name, as the grammar takes it.
pub(crate) const NAME: &str = "prime";

/// What a command line that names the command by [`NAME`] says on standard error.
const SENTENCE: &str = "fwd: took `fwd prime` as `fwd context`, the command's name now: the old name is read only until the hooks, skills and scripts that call it have moved, so call `fwd context`";

/// Says [`SENTENCE`] where the command line, which the grammar read as `command`, names
/// `fwd context` by [`NAME`]: before the command runs, so that an answer or an error it gives comes
/// after it. A command line the grammar refuses, `--help` and the refusal of `--format pane` end
/// before this and say nothing of it, as does a run that `--timeout` ends before it comes this far.
pub(crate) fn say_if_typed(command: &Command) {
    if matches!(command, Command::Context { .. }) && typed(Cli::command, std::env::args_os()) {
        say(SENTENCE);
    }
}

/// `error`, the grammar's refusal of a command line, with every offer of [`NAME`] taken out. clap
/// takes the names the help does not list for commands like any other, and so would tell its caller
/// to run the old name in three places: the commands near a mistyped one, the commands there are
/// where the command line names none, and the advice to take away the `--` before one. The refusal
/// stays clap's own in all else: its kind, the word it refuses and whatever else it offers. So
/// `fwd -- prime` is refused as an unexpected argument, as `fwd -- context` is, where a grammar that
/// never had the old name would call the word an unrecognized subcommand.
pub(crate) fn never_offered(mut error: clap::Error) -> clap::Error {
    for kind in [ContextKind::SuggestedSubcommand, ContextKind::ValidSubcommand] {
        let Some(ContextValue::Strings(names)) = error.get(kind) else { continue };
        let others: Vec<String> = names.iter().filter(|name| *name != NAME).cloned().collect();
        // The kind goes with its last name, since clap prints a tip for an empty list too.
        if others.is_empty() {
            error.remove(kind);
        } else {
            error.insert(kind, ContextValue::Strings(others));
        }
    }
    // The advice on a `--` is a finished text, and the only one clap gives where the argument it
    // refuses is the old name: it goes whole. An empty list of advice goes too, since clap prints a
    // blank line for it.
    let refuses_name_as_argument = error.kind() == ErrorKind::UnknownArgument
        && matches!(error.get(ContextKind::InvalidArg), Some(ContextValue::String(word)) if word == NAME);
    let no_advice =
        matches!(error.get(ContextKind::Suggested), Some(ContextValue::StyledStrs(advice)) if advice.is_empty());
    if refuses_name_as_argument || no_advice {
        error.remove(ContextKind::Suggested);
    }
    error
}

/// Whether the command line `args`, which `grammar` reads as `fwd context`, names the command by
/// [`NAME`]. clap reads either name as the command and keeps no record of which was typed, so a
/// command line that holds the old name at all is read once more, by a grammar that does not take
/// it, which refuses the command line for that alone.
fn typed(grammar: fn() -> clap::Command, args: impl IntoIterator<Item = impl Into<OsString>>) -> bool {
    let args: Vec<OsString> = args.into_iter().map(Into::into).collect();
    args.iter().any(|word| word == NAME) && without_it(grammar()).try_get_matches_from(args).is_err()
}

/// `grammar`, its commands in their order, but for [`NAME`], which it does not take.
fn without_it(grammar: clap::Command) -> clap::Command {
    grammar.mut_subcommands(|command| match command.get_name() {
        "context" => command.alias(None::<&str>),
        _ => command,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::FromArgMatches;

    /// The grammar as it is, but that `--project`, `--as` and `--scope` are never read from the
    /// environment: whatever is set where the tests run, a row holds what its command line says.
    fn of_the_command_line_alone() -> clap::Command {
        Cli::command().mut_args(|arg| arg.env(None::<&'static str>))
    }

    /// A command line names the command by its old name only where the old name is the word that
    /// names the command, whatever options stand before it and after it; where the old name is only
    /// the value of an option, as a principal, a project or a session named so gives it, the command
    /// line names `context`. The sentence the old name is answered with names it and the command.
    #[test]
    fn the_old_name_is_the_word_that_names_the_command_and_never_an_options_value() {
        for by_old_name in [
            &["fwd", "prime"][..],
            &["fwd", "--format", "json", "prime", "--timeout", "3"],
            &["fwd", "--as", "prime", "prime", "--session", "prime"],
        ] {
            // A command line that no grammar takes would count as one by the old name too.
            let read = of_the_command_line_alone()
                .try_get_matches_from(by_old_name)
                .and_then(|matches| Cli::from_arg_matches(&matches))
                .map(|cli| cli.command);
            assert!(matches!(read, Ok(Command::Context { .. })), "{by_old_name:?}: {:?}", read.err());
            assert!(typed(of_the_command_line_alone, by_old_name.iter().copied()), "{by_old_name:?}");
        }
        for by_its_name in [
            &["fwd", "context"][..],
            &["fwd", "--as", "prime", "context"],
            &["fwd", "--project", "prime", "--format", "json", "context", "--timeout", "3"],
            &["fwd", "context", "--session", "prime"],
        ] {
            assert!(!typed(of_the_command_line_alone, by_its_name.iter().copied()), "{by_its_name:?}");
        }
        assert!(SENTENCE.starts_with(&format!("fwd: took `fwd {NAME}` as `fwd context`, the command's name now")));
        assert!(SENTENCE.ends_with("so call `fwd context`"));
    }

    /// A refused command line is answered, to the blank line, as a grammar that never had the old
    /// name answers it, but where the word refused is the old name after a `--`, which the next test
    /// has: a word near the old name alone, near other commands too, after a `--` or near none; a
    /// command line that names no command; the old name as an argument of the command; and advice
    /// that is not about the old name, which stays. Each is the kind of refusal its row is for.
    #[test]
    fn a_refusal_reads_as_it_would_without_the_old_name_unless_it_refuses_that_name_after_dashes() {
        for (refused, kind) in [
            (&["fwd", "prim"][..], ErrorKind::InvalidSubcommand),
            (&["fwd", "time"], ErrorKind::InvalidSubcommand),
            (&["fwd", "--", "prim"], ErrorKind::InvalidSubcommand),
            (&["fwd", "princ"], ErrorKind::InvalidSubcommand),
            (&["fwd", "price"], ErrorKind::InvalidSubcommand),
            (&["fwd", "nonsenseword"], ErrorKind::InvalidSubcommand),
            (&["fwd", "--format", "json"], ErrorKind::MissingSubcommand),
            (&["fwd"], ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand),
            (&["fwd", "context", "prime"], ErrorKind::UnknownArgument),
            (&["fwd", "--", "context"], ErrorKind::UnknownArgument),
        ] {
            let answer = |grammar: clap::Command| match grammar.try_get_matches_from(refused) {
                Ok(_) => panic!("{refused:?} is not refused"),
                Err(error) => error,
            };
            let ours = never_offered(answer(of_the_command_line_alone()));
            let without = answer(without_it(of_the_command_line_alone()));
            assert_eq!((ours.kind(), without.kind()), (kind, kind), "{refused:?}");
            assert_eq!(ours.render().to_string(), without.render().to_string(), "{refused:?}");
        }
    }

    /// The old name after a `--` is refused as the unexpected argument it is, quoted as it was
    /// typed, and the advice to take away the `--` and run it is left out with no gap in its place.
    #[test]
    fn the_old_name_after_dashes_is_refused_as_an_unexpected_argument_and_without_advice() {
        let read = of_the_command_line_alone().try_get_matches_from(["fwd", "--", "prime"]);
        let refused = read.map(drop).map_err(never_offered).map_err(|error| (error.kind(), error.render().to_string()));
        let said = "error: unexpected argument 'prime' found\n\nUsage: fwd [OPTIONS] <COMMAND>\n\nFor more information, try '--help'.\n";
        assert_eq!(refused, Err((ErrorKind::UnknownArgument, said.to_string())));
    }
}
