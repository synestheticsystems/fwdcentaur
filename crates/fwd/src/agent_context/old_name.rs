//! `prime`, the name `fwd context` had until D296 ("fwd prime is renamed fwd context", 2026-12-22),
//! which hooks, skills and scripts kept outside this repository still call. The grammar takes it as
//! another name of the command, one the help does not list (`crate::Command::Context`), and a
//! command line that gives it runs as `fwd context` does and prints the same on standard output,
//! saying on standard error that the command is `fwd context` now ([`SENTENCE`]). It is kept for
//! those callers alone: once they have moved, this module goes, with the grammar's mention of it and
//! the two calls `crate::run_cli` makes here.

use super::say;
use crate::{Cli, Command};
use clap::error::{ContextKind, ContextValue};
use clap::CommandFactory;
use std::ffi::OsString;

/// The old name, as the grammar takes it.
pub(crate) const NAME: &str = "prime";

/// What a command line that names the command by [`NAME`] says on standard error.
const SENTENCE: &str = "fwd: took `fwd prime` as `fwd context`, the command's name now: the old name is read only until the hooks, skills and scripts that call it have moved, so call `fwd context`";

/// Says [`SENTENCE`] where the command line, which the grammar read as `command`, names
/// `fwd context` by [`NAME`]: before the command runs, so that it is said whatever becomes of the
/// command.
pub(crate) fn say_if_typed(command: &Command) {
    if matches!(command, Command::Context { .. }) && typed(std::env::args_os()) {
        say(SENTENCE);
    }
}

/// `error`, the grammar's refusal of a command line, with [`NAME`] taken out of the commands it
/// suggests: clap answers a word that names no command with every name near it, those the help does
/// not list among them, and so would offer the old name to whoever mistypes a command. The kind goes
/// with its last name, since clap prints a tip for an empty list too.
pub(crate) fn never_suggested(mut error: clap::Error) -> clap::Error {
    let Some(ContextValue::Strings(names)) = error.get(ContextKind::SuggestedSubcommand) else { return error };
    let others: Vec<String> = names.iter().filter(|name| *name != NAME).cloned().collect();
    if others.is_empty() {
        error.remove(ContextKind::SuggestedSubcommand);
    } else {
        error.insert(ContextKind::SuggestedSubcommand, ContextValue::Strings(others));
    }
    error
}

/// Whether the command line `args`, which the grammar reads as `fwd context`, names the command by
/// [`NAME`]. clap reads either name as the command and keeps no record of which was typed, so a
/// command line that holds the old name at all is read once more, by a grammar that does not take
/// it, which refuses the command line for that alone.
fn typed(args: impl IntoIterator<Item = impl Into<OsString>>) -> bool {
    let args: Vec<OsString> = args.into_iter().map(Into::into).collect();
    let without_old_name = || Cli::command().mut_subcommand("context", |context| context.alias(None::<&str>));
    args.iter().any(|word| word == NAME) && without_old_name().try_get_matches_from(args).is_err()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A command line names the command by its old name only where the old name is the word that
    /// names the command, whatever options stand before it and after it; where the old name is the
    /// value of an option, as a principal, a project or a session named so gives it, the command
    /// line names `context`. The sentence the old name is answered with names it and the command.
    #[test]
    fn the_old_name_is_the_word_that_names_the_command_and_never_an_options_value() {
        for by_old_name in [
            &["fwd", "prime"][..],
            &["fwd", "--format", "json", "prime", "--timeout", "3"],
            &["fwd", "--as", "prime", "prime", "--session", "prime"],
        ] {
            assert!(typed(by_old_name.iter().copied()), "{by_old_name:?}");
        }
        for by_its_name in [
            &["fwd", "context"][..],
            &["fwd", "--as", "prime", "context"],
            &["fwd", "--project", "prime", "--format", "json", "context", "--timeout", "3"],
            &["fwd", "context", "--session", "prime"],
        ] {
            assert!(!typed(by_its_name.iter().copied()), "{by_its_name:?}");
        }
        assert!(SENTENCE.starts_with(&format!("fwd: took `fwd {NAME}` as `fwd context`, the command's name now")));
        assert!(SENTENCE.ends_with("so call `fwd context`"));
    }
}
