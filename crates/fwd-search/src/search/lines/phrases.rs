//! Every phrase a search prints, in one place, but for the few words beside the numbers
//! (`lines/explained.rs`).

use crate::scope_vote::ScopeVote;
use crate::search::answer::{Answer, WhoseScope};
use crate::search::candidates::NamedBy;
use crate::search::searcher::HeldBy;
use crate::search_index::ties::TieKind;
use crate::SearchedKind;
use fwd_core::search_contract::likeness::LikenessOff;
use fwd_core::search_contract::words_state::{WordsLevel, WordsState};

/// `text` with each run of spaces and line breaks turned to one space.
pub(super) fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `count` of a thing, with the plural of its word.
fn counted(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

/// The words of a list, the last joined by "and".
pub(super) fn listed(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

// The first line.

pub(super) fn how_many(shown: usize, all: usize, project: &str, every_project: bool) -> String {
    if every_project {
        format!("{shown} of {all} in every project, asked from {project}")
    } else {
        format!("{shown} of {all} in {project}")
    }
}

pub(super) fn for_whom(searcher: Option<&str>, scopes: &[String]) -> String {
    let whom = searcher.unwrap_or("a searcher whose session is not known");
    match scopes {
        [] => format!(", for {whom} in no scope"),
        [scope] => format!(", for {whom} in scope {scope}"),
        scopes => format!(", for {whom} in scopes {}", listed(scopes)),
    }
}

pub(super) fn with_what(active: &[(SearchedKind, usize)], waits: &[(SearchedKind, usize)]) -> String {
    let things = |of: &[(SearchedKind, usize)]| {
        listed(&of.iter().map(|(kind, count)| counted(*count, kind.word())).collect::<Vec<_>>())
    };
    let active = if active.is_empty() { "nothing".to_owned() } else { things(active) };
    let mut with = format!(", with {active} active in your session");
    if !waits.is_empty() {
        with += &format!(", which waits on the person for {}", things(waits));
    }
    with
}

/// What makes the answer less than it could be, and nothing when nothing does.
pub(super) fn degraded(answer: &Answer) -> String {
    let mut degraded = String::new();
    if let Some(off) = answer.likeness_off {
        degraded += &format!("; words only: likeness is off, since {}", why_likeness_is_off(off));
    } else {
        match answer.waiting {
            Some(0) => {}
            Some(waiting) => degraded += &format!("; likeness behind by {}", counted(waiting, "record")),
            None => degraded += "; how many records likeness cannot find yet is not known",
        }
    }
    // Of both lists together: a record that is missing from the one may be missing from the other too.
    let short_by = answer.plain_short_by as usize + answer.leaning_short_by as usize;
    if short_by > 0 {
        let places = counted(short_by, "place");
        degraded += &format!("; likeness brought fewer records than were in reach, by {places} in its lists");
    }
    degraded + &how_the_words_stand(&answer.words_state, answer.filled_whole)
}

/// What there is to say of the words of the search index, and nothing when they are level with the store. Of
/// words that were never filled whole it is not said as well that they are being compared with the store: the
/// first filling is that comparison, and says more. Of words that are no longer kept it is not said that they are
/// being filled, since nothing fills them any more.
fn how_the_words_stand(state: &WordsState, filled_whole: bool) -> String {
    let mut said = String::new();
    if !filled_whole && state.level != WordsLevel::Failed {
        said += "; the search index is still being filled for the first time, so records may be missing";
    }
    match state.level {
        WordsLevel::Current => {}
        WordsLevel::NotOpenYet | WordsLevel::CatchingUp if !filled_whole => {}
        WordsLevel::NotOpenYet | WordsLevel::CatchingUp => {
            said += "; the search index is being compared with the store since the daemon started, so the newest changes may be missing";
        }
        WordsLevel::Behind => {
            said += &format!("; the search index is behind the store, and {}", last_level_with("it", state));
        }
        WordsLevel::Failed => {
            said += &format!("; the search index is no longer kept, and {}", last_level_with("the store", state));
        }
    }
    if state.unreadable > 0 {
        let records = counted(state.unreadable, "record");
        said += &format!("; {records} of the store could not be read for search");
    }
    said
}

/// When the words were last level with the store, which the phrase calls `store`.
fn last_level_with(store: &str, state: &WordsState) -> String {
    match state.last_level_utc() {
        Some(when) => format!("was last level with {store} at {when}"),
        None => format!("has not been level with {store} since the daemon started"),
    }
}

fn why_likeness_is_off(off: LikenessOff) -> &'static str {
    match off {
        LikenessOff::NoEmbedder => "fwd was built without an embedding model",
        LikenessOff::NoVectorIndex => "fwd was built without a vector index",
        LikenessOff::NoModelFiles => "the embedding model's files are not in fwd's data folder",
        LikenessOff::EmbedderNotReady => "the embedding model is still being loaded",
        LikenessOff::VectorIndexNotReady => "the vector index is being brought level with the table",
        LikenessOff::AnotherModelsVectors => "the vector index still holds the vectors of another embedding model",
        LikenessOff::NoVectorForTheQuery => "the embedding model made nothing of the query",
        LikenessOff::EmbedderBusy => "the embedding model was busy with other work",
        LikenessOff::EmbedderFailed => "the embedding model failed; the daemon's log says how",
        LikenessOff::VectorIndexFailed => "the vector index failed; the daemon's log says how",
        LikenessOff::DaemonGone => "the daemon stopped, or was started again, while this search ran",
        LikenessOff::NoSuchRoute => {
            "the running daemon is of an older build; stop it with `fwd daemon stop`, and the next command starts this one"
        }
        LikenessOff::NoAnswerInTime => "the daemon did not answer in time",
        LikenessOff::Refused => "the daemon refused this process; its log says why",
        LikenessOff::NotUnderstood => {
            "the daemon's answer could not be read; it may be of another build, so stop it with `fwd daemon stop`"
        }
    }
}

// The last line.

/// The last line, when there is something to say: how to see the rest, and how many of the `shown`
/// were not there for the reader.
pub(super) fn last_line(shown: usize, beyond: usize, not_there: usize) -> Option<String> {
    let mut said = Vec::new();
    if beyond > 0 {
        said.push(format!("{beyond} more with --limit {}", shown + beyond));
    }
    if not_there > 0 {
        said.push(format!("{} brought forward could not be read here", counted(not_there, "record")));
    }
    (!said.is_empty()).then(|| format!("fwd: {}", said.join("; ")))
}

// A vote for a scope.

pub(super) const NO_VOTE: &str = "none of the nearest records is a task that is worked in a scope";

pub(super) fn voted_for(scope: &str, project: &str, vote: &ScopeVote) -> String {
    let votes = in_a_hundred(vote.of_the_vote);
    format!("scope {scope} in {project} · {votes} of the vote of the nearest tasks that are worked in a scope")
}

pub(super) fn scopes_not_there(count: usize) -> String {
    format!("fwd: {} that got a vote could not be read here", counted(count, "scope"))
}

fn in_a_hundred(share: f64) -> String {
    match (share * 100.0).round() {
        0.0 => "under 1%".to_owned(),
        share => format!("{share}%"),
    }
}

// What a line says a record is.

pub(super) fn kind_and_state(kind: SearchedKind, state: &str) -> String {
    format!("{} {state}", kind.word())
}

pub(super) fn comment_on(kind: SearchedKind, reference: &str, day: &str) -> String {
    format!("comment on {} {reference} {day}", kind.word())
}

pub(super) fn comment(day: &str) -> String {
    format!("comment {day}")
}

pub(super) fn folded_comment(reference: &str, words: &str) -> String {
    format!(" · comment {reference}: {words}")
}

// What must be said.

pub(super) const LIKENESS_ONLY: &str = "likeness only";
pub(super) const SHARES_NOTHING: &str = "shares nothing with your work";

pub(super) fn asked_for(named_by: NamedBy) -> String {
    match named_by {
        NamedBy::Number => "asked for by its number".to_owned(),
        NamedBy::Id => "asked for by its id".to_owned(),
    }
}

pub(super) fn held_by(by: &HeldBy) -> Option<String> {
    match by {
        HeldBy::Searcher => Some("held by you".to_owned()),
        HeldBy::Agent(name) => Some(format!("held in your session by {name}")),
        // That it is a scope of the searcher's is said of where it holds.
        HeldBy::Session => None,
    }
}

pub(super) const WAITS_ON_THE_PERSON: &str = "your session waits on the person for it";

pub(super) fn in_place_of(replaced: &[String]) -> String {
    format!("in place of {}, which it replaced", listed(replaced))
}

pub(super) fn what_it_is_on_was_replaced(old: &str, in_force: &str) -> String {
    format!("{old} was replaced by {in_force}")
}

pub(super) const REPLACEMENTS_GO_ROUND: &str = "its replacements go round, so no decision stands in its place";

pub(super) fn replacements_of_what_it_is_on_go_round(old: &str) -> String {
    format!("the replacements of {old} go round, so no decision stands in its place")
}

// Where a record holds.

pub(super) fn of_another_project(project: &str) -> String {
    format!("project {project}, not yours")
}

/// Where a record holds: in the scopes of the titles `scopes`, the first of which is `whose`. One that is
/// attached to the session is called there as an active thing is ([`active_thing`]). Of a scope itself it is
/// said whose that one is.
pub(super) fn where_it_holds(kind: SearchedKind, whose: WhoseScope, scopes: &[String]) -> Option<String> {
    let scope = match (whose, scopes) {
        (WhoseScope::Searchers, _) => Some(YOUR_SCOPE.to_owned()),
        (_, []) => None,
        (WhoseScope::Attached, [called, ..]) => Some(called.clone()),
        (WhoseScope::OfATask, [one]) => Some(format!("scope {one}, where your session has a task")),
        (WhoseScope::OfATask, [first, more @ ..]) => {
            Some(format!("scope {first}, where your session has a task, and {} more", more.len()))
        }
        (WhoseScope::Others, [one]) => Some(format!("scope {one}, not yours")),
        (WhoseScope::Others, [first, more @ ..]) => Some(format!("scope {first} and {} more, not yours", more.len())),
    };
    match (kind, scope) {
        // An intention is assigned to a session and holds in no scope at all.
        (SearchedKind::Intention, _) => None,
        (SearchedKind::Scope, _) => Some(match whose {
            WhoseScope::Searchers | WhoseScope::Attached => YOUR_SCOPE.to_owned(),
            WhoseScope::OfATask => "your session has a task in it".to_owned(),
            WhoseScope::Others => format!("not {YOUR_SCOPE}"),
        }),
        (SearchedKind::Decision, None) => Some("governs the whole project".to_owned()),
        (SearchedKind::Decision, Some(scope)) => Some(format!("governs {scope}")),
        (_, None) => Some("in no scope".to_owned()),
        (_, scope) => scope,
    }
}

// Why it is here.

pub(super) const YOUR_PROJECT: &str = "your project";

/// Whose an active thing is, before its kind and its reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Whose {
    Yours,
    /// Another agent of the session holds it.
    YourSessions,
    /// The session waits on the person for it.
    ThePersons,
}

/// An active thing, by whose it is, its kind and how it is called: `your task aZ-9_bQ7`. All that is said of
/// it stands before its kind, since most phrases go on after it: `as your task aZ-9_bQ7 is`.
pub(super) fn active_thing(whose: Whose, kind: SearchedKind, called: &str) -> String {
    match whose {
        Whose::Yours => format!("your {} {called}", kind.word()),
        Whose::YourSessions => format!("your session's {} {called}", kind.word()),
        Whose::ThePersons => format!("the person's pending {} {called}", kind.word()),
    }
}

/// A record that is no active thing, by its kind and how it is called: `task aZ-9_bQ7`, `scope Lanterns`.
pub(super) fn kind_and_name(kind: SearchedKind, called: &str) -> String {
    format!("{} {called}", kind.word())
}

/// An intention is called by its title, since its id says nothing to anyone.
pub(super) fn quoted(title: &str) -> String {
    format!("\"{title}\"")
}

pub(super) fn near(thing: &str) -> String {
    format!("near {thing}")
}

pub(super) const YOUR_SCOPE: &str = "your scope";

/// How a record is tied to a thing: the verb, where it is not in the words, and the words before the
/// thing's name.
fn verb_and_words(tie: TieKind) -> (Option<&'static str>, &'static str) {
    match tie {
        TieKind::Cites => (None, "cites"),
        TieKind::DependsOn => (None, "depends on"),
        TieKind::Concerns => (None, "concerns"),
        TieKind::Mention => (None, "mentions"),
        TieKind::SubtaskOf => (Some("is"), "part of"),
        TieKind::StepOf => (Some("is"), "a step of"),
        TieKind::RelatesTo => (Some("is"), "related to"),
        TieKind::MotivatedBy => (Some("is"), "motivated by"),
        TieKind::DiscoveredFrom => (Some("was"), "discovered from"),
        TieKind::Task | TieKind::Decision => (Some("is"), "on"),
        TieKind::Thread => (Some("is"), "in the thread of"),
        TieKind::Scope => (Some("is"), "about"),
        TieKind::WorkedIn => (Some("is"), "worked in"),
        TieKind::Project => (Some("is"), "of"),
    }
}

/// How a record is tied to a thing, before the thing's name. After "it" or "its task" the verb stands
/// with it.
fn tied(tie: TieKind, after_a_subject: bool) -> String {
    match verb_and_words(tie) {
        (Some(verb), words) if after_a_subject => format!("{verb} {words}"),
        (_, words) => words.to_owned(),
    }
}

/// How a record comes to a tie: `None` for one of its own, and the kind of record it is on for one that
/// it has from that.
fn whose_tie(tie: TieKind, carried_from: Option<SearchedKind>) -> String {
    match carried_from {
        None => tied(tie, false),
        Some(on) => format!("its {} {}", on.word(), tied(tie, true)),
    }
}

/// A record tied to one of the session's own things.
pub(super) fn tied_to(tie: TieKind, carried_from: Option<SearchedKind>, thing: &str) -> String {
    format!("{} {thing}", whose_tie(tie, carried_from))
}

/// Whether a tie of the kind `by` says what the question `from` is about.
fn is_about(from_kind: SearchedKind, by: TieKind) -> bool {
    let says_so =
        matches!(by, TieKind::Task | TieKind::Decision | TieKind::Scope | TieKind::Thread | TieKind::Concerns);
    from_kind == SearchedKind::Question && says_so
}

/// A record that the active thing `from` is tied to by a tie of the kind `by`.
pub(super) fn pointed_at_by(from: &str, from_kind: SearchedKind, by: TieKind) -> String {
    match by {
        by if is_about(from_kind, by) => format!("{from} is about it"),
        TieKind::Cites => format!("cited by {from}"),
        _ => format!("{from} {} it", tied(by, true)),
    }
}

/// A record tied to something, `shared`, that the active thing `from` is tied to by a tie of the kind
/// `by`.
pub(super) fn shares_with(
    tie: TieKind,
    carried_from: Option<SearchedKind>,
    shared: &str,
    from: &str,
    from_kind: SearchedKind,
    by: TieKind,
) -> String {
    let tied_to_it = whose_tie(tie, carried_from);
    match (tie, by) {
        (TieKind::SubtaskOf, TieKind::SubtaskOf) => match carried_from {
            None => format!("part of the same task as {from}"),
            Some(on) => format!("its {} is part of the same task as {from}", on.word()),
        },
        _ if is_about(from_kind, by) => format!("{tied_to_it} {shared}, which {from} is about"),
        (tie, by) if tie == by => {
            format!("{tied_to_it} {shared}, as {from} {}", verb_and_words(by).0.unwrap_or("does"))
        }
        _ => format!("{tied_to_it} {shared}, which {from} {}", tied(by, true)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_tie_has_its_words_from_either_end_and_for_what_a_comment_is_on() {
        for (tie, of_its_own, of_its_task, from_the_other_end) in [
            (TieKind::Cites, "cites it", "its task cites it", "cited by your task"),
            (TieKind::DependsOn, "depends on it", "its task depends on it", "your task depends on it"),
            (TieKind::Concerns, "concerns it", "its task concerns it", "your task concerns it"),
            (TieKind::Mention, "mentions it", "its task mentions it", "your task mentions it"),
            (TieKind::SubtaskOf, "part of it", "its task is part of it", "your task is part of it"),
            (TieKind::StepOf, "a step of it", "its task is a step of it", "your task is a step of it"),
            (TieKind::RelatesTo, "related to it", "its task is related to it", "your task is related to it"),
            (TieKind::MotivatedBy, "motivated by it", "its task is motivated by it", "your task is motivated by it"),
            (
                TieKind::DiscoveredFrom,
                "discovered from it",
                "its task was discovered from it",
                "your task was discovered from it",
            ),
            (TieKind::Task, "on it", "its task is on it", "your task is on it"),
            (TieKind::Decision, "on it", "its task is on it", "your task is on it"),
            (
                TieKind::Thread,
                "in the thread of it",
                "its task is in the thread of it",
                "your task is in the thread of it",
            ),
            (TieKind::Scope, "about it", "its task is about it", "your task is about it"),
            (TieKind::WorkedIn, "worked in it", "its task is worked in it", "your task is worked in it"),
            (TieKind::Project, "of it", "its task is of it", "your task is of it"),
        ] {
            assert_eq!(tied_to(tie, None, "it"), of_its_own);
            assert_eq!(tied_to(tie, Some(SearchedKind::Task), "it"), of_its_task);
            assert_eq!(pointed_at_by("your task", SearchedKind::Task, tie), from_the_other_end);
        }
    }

    #[test]
    fn a_phrase_goes_on_after_an_active_thing_whose_ever_it_is() {
        let (task, scope) = (SearchedKind::Task, "scope Sails");
        for (whose, called) in [
            (Whose::Yours, "your task aZ-9_bQ7"),
            (Whose::YourSessions, "your session's task aZ-9_bQ7"),
            (Whose::ThePersons, "the person's pending task aZ-9_bQ7"),
        ] {
            let it = active_thing(whose, task, "aZ-9_bQ7");
            let shares = |tie, by| shares_with(tie, None, scope, &it, task, by);
            for (said, phrase) in [
                (near(&it), format!("near {called}")),
                (tied_to(TieKind::DependsOn, None, &it), format!("depends on {called}")),
                (tied_to(TieKind::Cites, Some(task), &it), format!("its task cites {called}")),
                (pointed_at_by(&it, task, TieKind::Cites), format!("cited by {called}")),
                (pointed_at_by(&it, task, TieKind::WorkedIn), format!("{called} is worked in it")),
                (pointed_at_by(&it, SearchedKind::Question, TieKind::Scope), format!("{called} is about it")),
                (shares(TieKind::WorkedIn, TieKind::WorkedIn), format!("worked in scope Sails, as {called} is")),
                (shares(TieKind::Cites, TieKind::Cites), format!("cites scope Sails, as {called} does")),
                (
                    shares(TieKind::DiscoveredFrom, TieKind::DiscoveredFrom),
                    format!("discovered from scope Sails, as {called} was"),
                ),
                (shares(TieKind::Scope, TieKind::WorkedIn), format!("about scope Sails, which {called} is worked in")),
                (shares(TieKind::SubtaskOf, TieKind::SubtaskOf), format!("part of the same task as {called}")),
                (
                    shares_with(TieKind::WorkedIn, None, scope, &it, SearchedKind::Question, TieKind::Scope),
                    format!("worked in scope Sails, which {called} is about"),
                ),
            ] {
                assert_eq!(said, phrase);
            }
        }
    }

    #[test]
    fn where_a_record_holds_is_said_for_each_kind_by_whose_the_scope_is_and_in_none() {
        let sails = ["Sails".to_owned()];
        let (task, another) = ("scope Sails, where your session has a task", "scope Sails, not yours");
        let of_most = [Some("your scope"), Some(task), Some(another), Some("in no scope")];
        for (kind, said) in [
            (SearchedKind::Task, of_most),
            (SearchedKind::Question, of_most),
            (SearchedKind::Comment, of_most),
            (
                SearchedKind::Decision,
                [
                    Some("governs your scope"),
                    Some("governs scope Sails, where your session has a task"),
                    Some("governs scope Sails, not yours"),
                    Some("governs the whole project"),
                ],
            ),
            (SearchedKind::Intention, [None; 4]),
        ] {
            let in_sails = [WhoseScope::Searchers, WhoseScope::OfATask, WhoseScope::Others]
                .map(|whose| where_it_holds(kind, whose, &sails));
            let in_none = where_it_holds(kind, WhoseScope::Others, &[]);
            assert_eq!(in_sails.iter().chain([&in_none]).map(Option::as_deref).collect::<Vec<_>>(), said, "{kind:?}");
        }
        for (whose, said) in [
            (WhoseScope::Searchers, "your scope"),
            (WhoseScope::Attached, "your scope"),
            (WhoseScope::OfATask, "your session has a task in it"),
            (WhoseScope::Others, "not your scope"),
        ] {
            assert_eq!(where_it_holds(SearchedKind::Scope, whose, &[]).as_deref(), Some(said));
        }
    }
}
