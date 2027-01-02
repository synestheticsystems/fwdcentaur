//! Every phrase a search prints, in one place, but for the few words beside the numbers
//! (`lines/explained.rs`). What is said of the words of the search index is in a module of its own
//! (`how_the_words_stand`).

mod how_the_words_stand;

use crate::keeping::search_index::ties::TieKind;
use crate::likeness::scope_vote::ScopeVote;
use crate::search::answer::{Answer, AskedBy, WhoseScope};
use crate::search::candidates::NamedBy;
use crate::search::searcher::HeldBy;
use crate::SearchedKind;
use fwd_core::search_contract::likeness::LikenessOff;
use how_the_words_stand::how_the_words_stand;
pub(super) use how_the_words_stand::there_may_be_something;
pub use how_the_words_stand::why_not_level;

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

/// How many of `all` lines are `shown`. Where more records match than were brought forward there may be more
/// lines, and the number says so itself, so that no reader takes it for the whole.
pub(super) fn how_many(shown: usize, all: usize, more_match: bool) -> String {
    let at_least = if more_match { "at least " } else { "" };
    format!("{shown} of {at_least}{all}")
}

pub(super) fn where_it_looked(project: &str, every_project: bool) -> String {
    match every_project {
        true => format!(" in every project, asked from {project}"),
        false => format!(" in {project}"),
    }
}

/// The kinds the search was narrowed to, so that nothing of these is not read as nothing of any kind. What the query
/// names by its address is looked up whatever its kind, so the count is not said to be of them.
pub(super) fn for_which_kinds(narrowed_to: &[SearchedKind]) -> String {
    match narrowed_to {
        [] => String::new(),
        kinds => format!(
            ", narrowed to {}",
            listed(&kinds.iter().map(|kind| format!("{}s", kind.word())).collect::<Vec<_>>())
        ),
    }
}

pub(super) fn for_whom(by: &AskedBy, scopes: &[String]) -> String {
    let whom = match by {
        AskedBy::Agent(name) | AskedBy::Alone(name) => name,
        AskedBy::SomeAgentOfASession => "an agent of your session that is not known by name,",
        AskedBy::NotKnown => "a searcher that is not known,",
    };
    match scopes {
        [] => format!(", for {whom} in no scope"),
        [scope] => format!(", for {whom} in scope {scope}"),
        scopes => format!(", for {whom} in scopes {}", listed(scopes)),
    }
}

/// Whether the searcher is outside every session, so that what is said of its work is said of itself.
fn is_alone(by: &AskedBy) -> bool {
    matches!(by, AskedBy::Alone(_))
}

pub(super) fn with_what(by: &AskedBy, active: &[(SearchedKind, usize)], waits: &[(SearchedKind, usize)]) -> String {
    let things = |of: &[(SearchedKind, usize)]| {
        listed(&of.iter().map(|(kind, count)| counted(*count, kind.word())).collect::<Vec<_>>())
    };
    let active = if active.is_empty() { "nothing".to_owned() } else { things(active) };
    let (for_whom, waiting) = match is_alone(by) {
        true => ("for you", "and you wait"),
        false => ("in your session", "which waits"),
    };
    let mut with = format!(", with {active} active {for_whom}");
    if !waits.is_empty() {
        with += &format!(", {waiting} on the person for {}", things(waits));
    }
    with
}

/// What makes the answer less than it could be, and nothing when nothing does. How the search index stands comes
/// first, since it says whether the answer is to be trusted, and then that more records match than were brought
/// forward, which its reader can mend: what is said of likeness stands in every answer of a build without an embedding
/// model, and a reader learns to pass over what is always there.
pub(super) fn degraded(answer: &Answer) -> String {
    let mut degraded = how_the_words_stand(&answer.words_state, answer.filled_whole);
    if answer.more_match {
        degraded +=
            "; more records match than a search brings forward, so give rarer words or fewer kinds to find the others";
    }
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
    degraded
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

/// What is said after the results, when there is something to say: how to see the rest, and why some of the `shown`
/// have no line. How many are no longer there for the reader is counted, and each of `do_not_read`, which are there
/// and have a value that does not read, is named, so that it is not taken for one that was deleted.
pub(super) fn what_has_no_line(
    shown: usize,
    beyond: usize,
    not_there: usize,
    do_not_read: &[String],
) -> Option<String> {
    let mut said = Vec::new();
    if beyond > 0 {
        said.push(format!("{beyond} more with --limit {}", shown + beyond));
    }
    said.extend(no_longer_there(not_there, "record", "brought forward"));
    match do_not_read {
        [] => {}
        [one] => said.push(format!("{one} was brought forward and could not be read")),
        several => said.push(format!("{} were brought forward and could not be read", listed(several))),
    }
    (!said.is_empty()).then(|| format!("fwd: {}", said.join("; ")))
}

/// That `count` of a thing, which came to the answer as `came` says, are not there for the reader.
fn no_longer_there(count: usize, word: &str, came: &str) -> Option<String> {
    let is = if count == 1 { "is" } else { "are" };
    (count > 0).then(|| format!("{} {came} {is} no longer there", counted(count, word)))
}

// A vote for a scope.

pub(super) const NO_VOTE: &str = "none of the nearest records is a task that is worked in a scope";

pub(super) fn voted_for(scope: &str, project: &str, vote: &ScopeVote) -> String {
    let votes = in_a_hundred(vote.of_the_vote);
    format!("scope {scope} in {project} · {votes} of the vote of the nearest tasks that are worked in a scope")
}

/// Why scopes that got a vote have no line, when some have none: as with records ([`what_has_no_line`]).
pub(super) fn scopes_without_a_line(not_there: usize, do_not_read: &[String]) -> Option<String> {
    let mut said: Vec<_> = no_longer_there(not_there, "scope", "that got a vote").into_iter().collect();
    if !do_not_read.is_empty() {
        said.push(format!("{} got a vote and could not be read", listed(do_not_read)));
    }
    (!said.is_empty()).then(|| format!("fwd: {}", said.join("; ")))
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

/// A comment, by what it is on. That one's `kind` is none where it could not be read and where it is out of reach.
pub(super) fn comment_on(kind: Option<SearchedKind>, reference: &str, day: &str) -> String {
    let on = kind.map_or_else(|| reference.to_owned(), |kind| kind_and_name(kind, reference));
    format!("comment on {on} {day}")
}

pub(super) fn comment(day: &str) -> String {
    format!("comment {day}")
}

pub(super) fn folded_comment(reference: &str, words: &str) -> String {
    format!(" · comment {reference}: {words}")
}

pub(super) fn folded_comment_that_does_not_read(reference: &str) -> String {
    format!(" · comment {reference}, which could not be read")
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

pub(super) fn waits_on_the_person(by: &AskedBy) -> &'static str {
    match is_alone(by) {
        true => "you wait on the person for it",
        false => "your session waits on the person for it",
    }
}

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

pub(super) const WHERE_IT_HOLDS_DOES_NOT_READ: &str = "where it holds could not be read";

pub(super) fn of_another_project(project: &str) -> String {
    format!("project {project}, not yours")
}

/// A scope of a project that was not searched, by its reference.
pub(super) fn of_a_project_out_of_reach(reference: &str) -> String {
    format!("{reference} of another project")
}

/// Where a record holds: in `scopes`, the first of which is `whose`. One of the searcher's is called there by
/// [`your_scope`], one that is attached to the session as an active thing is ([`active_thing`]), and any other by its
/// title, or as one [`of_a_project_out_of_reach`]. Of a scope itself it is said whose that one is. `by` says whose the
/// task is that is worked in one.
pub(super) fn where_it_holds(by: &AskedBy, kind: SearchedKind, whose: WhoseScope, scopes: &[String]) -> Option<String> {
    let has_a_task = if is_alone(by) { "you have a task" } else { "your session has a task" };
    let scope = match (whose, scopes) {
        (_, []) => None,
        (WhoseScope::Searchers | WhoseScope::Attached, [called, ..]) => Some(called.clone()),
        (WhoseScope::OfATask, [one]) => Some(format!("scope {one}, where {has_a_task}")),
        (WhoseScope::OfATask, [first, more @ ..]) => {
            Some(format!("scope {first}, where {has_a_task}, and {} more", more.len()))
        }
        (WhoseScope::Others, [one]) => Some(format!("scope {one}, not yours")),
        (WhoseScope::Others, [first, more @ ..]) => Some(format!("scope {first} and {} more, not yours", more.len())),
    };
    match (kind, scope) {
        // An intention is assigned to a session and holds in no scope at all.
        (SearchedKind::Intention, _) => None,
        (SearchedKind::Scope, _) => Some(match whose {
            WhoseScope::Searchers | WhoseScope::Attached => YOUR_SCOPE.to_owned(),
            WhoseScope::OfATask => format!("{has_a_task} in it"),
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
    /// The session waits on the person for it, and does not hold it.
    WaitsOnThePerson,
}

/// An active thing, by whose it is, its kind and how it is called: `your task aZ-9_bQ7`. All that is said of
/// it stands before its kind, since most phrases go on after it: `as your task aZ-9_bQ7 is`. One that could not be
/// read has no kind, and is called a record.
///
/// What the session waits on the person for is theirs to do where it is a task. A decision is not the person's: it is
/// proposed, by fwd's word, and waits for them to rule on it. Of one that could not be read it is not known which of
/// the two it is.
pub(super) fn active_thing(whose: Whose, kind: Option<SearchedKind>, called: &str) -> String {
    let whose = match (whose, kind) {
        (Whose::Yours, _) => "your",
        (Whose::YourSessions, _) => "your session's",
        (Whose::WaitsOnThePerson, Some(SearchedKind::Decision)) => "the proposed",
        (Whose::WaitsOnThePerson, Some(_)) => "the person's",
        (Whose::WaitsOnThePerson, None) => "the",
    };
    format!("{whose} {} {called}", kind.map_or("record", SearchedKind::word))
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

const YOUR_SCOPE: &str = "your scope";

/// A scope the searcher stands in, by its title where it stands in several and no reader could tell which one it is.
pub(super) fn your_scope(which_of_several: Option<&str>) -> String {
    match which_of_several {
        None => YOUR_SCOPE.to_owned(),
        Some(title) => format!("{YOUR_SCOPE} {title}"),
    }
}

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

/// Whether a tie of the kind `by` says what the question `from` is about. Of an active thing that could not be read,
/// whose kind is none, it is not said.
fn is_about(from_kind: Option<SearchedKind>, by: TieKind) -> bool {
    let says_so =
        matches!(by, TieKind::Task | TieKind::Decision | TieKind::Scope | TieKind::Thread | TieKind::Concerns);
    from_kind == Some(SearchedKind::Question) && says_so
}

/// A record that the active thing `from` is tied to by a tie of the kind `by`.
pub(super) fn pointed_at_by(from: &str, from_kind: Option<SearchedKind>, by: TieKind) -> String {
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
    from_kind: Option<SearchedKind>,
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
            assert_eq!(pointed_at_by("your task", Some(SearchedKind::Task), tie), from_the_other_end);
        }
    }

    #[test]
    fn a_phrase_goes_on_after_an_active_thing_whose_ever_it_is() {
        let (task, scope) = (SearchedKind::Task, "scope Sails");
        for (whose, called) in [
            (Whose::Yours, "your task aZ-9_bQ7"),
            (Whose::YourSessions, "your session's task aZ-9_bQ7"),
            (Whose::WaitsOnThePerson, "the person's task aZ-9_bQ7"),
        ] {
            let it = active_thing(whose, Some(task), "aZ-9_bQ7");
            let shares = |tie, by| shares_with(tie, None, scope, &it, Some(task), by);
            for (said, phrase) in [
                (near(&it), format!("near {called}")),
                (tied_to(TieKind::DependsOn, None, &it), format!("depends on {called}")),
                (tied_to(TieKind::Cites, Some(task), &it), format!("its task cites {called}")),
                (pointed_at_by(&it, Some(task), TieKind::Cites), format!("cited by {called}")),
                (pointed_at_by(&it, Some(task), TieKind::WorkedIn), format!("{called} is worked in it")),
                (pointed_at_by(&it, Some(SearchedKind::Question), TieKind::Scope), format!("{called} is about it")),
                (shares(TieKind::WorkedIn, TieKind::WorkedIn), format!("worked in scope Sails, as {called} is")),
                (shares(TieKind::Cites, TieKind::Cites), format!("cites scope Sails, as {called} does")),
                (
                    shares(TieKind::DiscoveredFrom, TieKind::DiscoveredFrom),
                    format!("discovered from scope Sails, as {called} was"),
                ),
                (shares(TieKind::Scope, TieKind::WorkedIn), format!("about scope Sails, which {called} is worked in")),
                (shares(TieKind::SubtaskOf, TieKind::SubtaskOf), format!("part of the same task as {called}")),
                (
                    shares_with(TieKind::WorkedIn, None, scope, &it, Some(SearchedKind::Question), TieKind::Scope),
                    format!("worked in scope Sails, which {called} is about"),
                ),
            ] {
                assert_eq!(said, phrase);
            }
        }
    }

    #[test]
    fn what_waits_on_the_person_is_theirs_where_it_is_a_task_and_proposed_where_it_is_a_decision() {
        let called = |kind, called| active_thing(Whose::WaitsOnThePerson, kind, called);
        assert_eq!(called(Some(SearchedKind::Task), "aZ-9_bQ7"), "the person's task aZ-9_bQ7");
        assert_eq!(called(Some(SearchedKind::Decision), "D9"), "the proposed decision D9");
        assert_eq!(called(None, "aZ-9_bQ7"), "the record aZ-9_bQ7", "one that does not read may be either");
    }

    #[test]
    fn where_a_record_holds_is_said_for_each_kind_by_whose_the_scope_is_and_in_none() {
        let called = |whose| match whose {
            WhoseScope::Searchers | WhoseScope::Attached => [your_scope(None)],
            WhoseScope::OfATask | WhoseScope::Others => ["Sails".to_owned()],
        };
        let an_agent = AskedBy::Agent("quay-lead".to_owned());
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
                .map(|whose| where_it_holds(&an_agent, kind, whose, &called(whose)));
            let in_none = where_it_holds(&an_agent, kind, WhoseScope::Others, &[]);
            assert_eq!(in_sails.iter().chain([&in_none]).map(Option::as_deref).collect::<Vec<_>>(), said, "{kind:?}");
        }
        for (whose, said) in [
            (WhoseScope::Searchers, "your scope"),
            (WhoseScope::Attached, "your scope"),
            (WhoseScope::OfATask, "your session has a task in it"),
            (WhoseScope::Others, "not your scope"),
        ] {
            assert_eq!(where_it_holds(&an_agent, SearchedKind::Scope, whose, &[]).as_deref(), Some(said));
        }
    }
}
