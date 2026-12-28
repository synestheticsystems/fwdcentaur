//! Why a line is there: which of the phrases stand in it, and in what order.
//!
//! What must be said comes first: by which address the record was asked for, who of the session holds it or
//! that the session waits on the person for it, that it stands in place of a decision it replaced or that
//! its replacements go round, and what became of a decision that a message is on. Then where it holds, for
//! every record but an intention, which holds in no scope. Then what it shares, the rarest first, and what of
//! the session it is near. Two of these are given at the most, and that it holds in the searcher's scope
//! counts as one. Last stands what is left to say of a record that shares nothing or that no word found.

use super::phrases::{self, Whose};
use super::{on_one_line, project_called, LinesError, PrintedRecord, Printing};
use crate::search::answer::{AnswerLine, WhoseScope};
use crate::search::order::lift::{Share, Standing};
use crate::search::order::placing::replaced::Replaced;
use crate::search::searcher::HeldBy;
use crate::SearchedKind;

/// How many reasons a line gives at the most of what its record shares and is near.
const REASONS: usize = 2;

/// What stands between the kind of `line` and its title. `record` is what the reader has of it.
pub(super) fn of(
    printing: &Printing<'_>,
    line: &AnswerLine,
    record: &PrintedRecord,
) -> Result<Vec<String>, LinesError> {
    let asked = &printing.answer.asked;
    let mut reasons = must_be_said(printing, line)?;

    let is_of_another_project = record.project != asked.project;
    if is_of_another_project {
        reasons.push(phrases::of_another_project(&project_called(printing.reader, &record.project)?));
    }
    // The scope nearest to the searcher is the one that is named.
    let mut scopes: Vec<_> =
        record.scopes.iter().map(|scope| (asked.whose_scope(&scope.id), on_one_line(&scope.title))).collect();
    scopes.sort_by_key(|(whose, _)| *whose);
    let whose = match record.kind {
        SearchedKind::Scope => asked.whose_scope(&line.record),
        _ => scopes.first().map_or(WhoseScope::Others, |(whose, _)| *whose),
    };
    let titles: Vec<String> = scopes.into_iter().map(|(_, title)| title).collect();
    reasons.extend(phrases::where_it_holds(record.kind, whose, &titles));
    let is_yours = whose == WhoseScope::Searchers;

    let mut why = Vec::new();
    let room = if is_yours { REASONS - 1 } else { REASONS };
    for share in &line.shares {
        if why.len() == room {
            break;
        }
        // Where it holds has said that one, or that it is so no more.
        let is_said = match share.standing {
            Standing::Scope => is_yours,
            Standing::Project => is_of_another_project,
            _ => false,
        };
        if is_said {
            continue;
        }
        why.extend(shared(printing, line, share)?);
    }
    if let Some(near) = &line.near {
        if why.len() < room {
            why.extend(active_thing(printing, near)?.map(|(thing, _)| phrases::near(&thing)));
        }
    }
    let has_work = asked.searcher.is_some() || !asked.scopes.is_empty();
    if why.is_empty() && has_work && shares_nothing(line) {
        why.push(phrases::SHARES_NOTHING.to_owned());
    }
    reasons.append(&mut why);
    if !line.holds_a_word && line.asked_for.is_none() && line.replaces.is_empty() {
        reasons.push(phrases::LIKENESS_ONLY.to_owned());
    }
    Ok(reasons)
}

/// Whether nothing ties the session to the record of `line`, so far as is known: the decision in force may
/// have none of the ties of those it replaced, and a line that a comment on its record placed is there for the
/// comment's.
fn shares_nothing(line: &AnswerLine) -> bool {
    let is_none_of_your_work = line.held_by.is_none() && !line.waits_on_the_person;
    let placed_by_a_share = line.placing.as_ref().is_some_and(|by| !by.shares.is_empty());
    line.shares.is_empty() && is_none_of_your_work && line.replaces.is_empty() && !placed_by_a_share
}

fn must_be_said(printing: &Printing<'_>, line: &AnswerLine) -> Result<Vec<String>, LinesError> {
    let mut said = Vec::new();
    said.extend(line.asked_for.map(phrases::asked_for));
    said.extend(line.held_by.as_ref().and_then(phrases::held_by));
    if line.waits_on_the_person {
        said.push(phrases::WAITS_ON_THE_PERSON.to_owned());
    }
    let mut replaced = Vec::new();
    for old in &line.replaces {
        replaced.extend(called(printing, old)?);
    }
    if !replaced.is_empty() {
        said.push(phrases::in_place_of(&replaced));
    }
    if line.replacements_go_round {
        said.push(phrases::REPLACEMENTS_GO_ROUND.to_owned());
    }
    if let (Some(on), Some(became)) = (&line.on_record, &line.what_became_of_its_decision) {
        if let Some(old) = called(printing, on)? {
            said.extend(match became {
                Replaced::By(in_force) => {
                    called(printing, in_force)?.map(|in_force| phrases::what_it_is_on_was_replaced(&old, &in_force))
                }
                Replaced::GoesRound => Some(phrases::replacements_of_what_it_is_on_go_round(&old)),
            });
        }
    }
    Ok(said)
}

/// The reason `share` gives, and none when something it names is not there for the reader.
fn shared(printing: &Printing<'_>, line: &AnswerLine, share: &Share) -> Result<Option<String>, LinesError> {
    // What a comment has from the task it is on is said of that task.
    let carried_from = match &line.on_record {
        Some(on) if share.is_carried => match printing.record(on)? {
            Some(on) => Some(on.kind),
            None => return Ok(None),
        },
        _ => None,
    };
    Ok(match (&share.standing, share.tie) {
        (Standing::Project, _) => Some(phrases::YOUR_PROJECT.to_owned()),
        (Standing::Scope, Some(tie)) => Some(phrases::tied_to(tie, carried_from, phrases::YOUR_SCOPE)),
        (Standing::Active | Standing::WaitsOnThePerson, Some(tie)) => {
            active_thing(printing, &share.thing)?.map(|(thing, _)| phrases::tied_to(tie, carried_from, &thing))
        }
        (Standing::OneLinkOut { from, by } | Standing::Tied { from, by }, tie) => {
            let Some((from, kind)) = active_thing(printing, from)? else { return Ok(None) };
            match tie {
                None => Some(phrases::pointed_at_by(&from, kind, *by)),
                Some(tie) => called(printing, &share.thing)?
                    .map(|shared| phrases::shares_with(tie, carried_from, &shared, &from, kind, *by)),
            }
        }
        // A record is itself the thing only when an active thing is tied to it.
        (Standing::Scope | Standing::Active | Standing::WaitsOnThePerson, None) => None,
    })
}

/// How a line calls the record `id` that it names: a decision by its reference alone, a scope by its
/// title, and any other by its kind and its reference.
pub(super) fn called(printing: &Printing<'_>, id: &str) -> Result<Option<String>, LinesError> {
    Ok(printing.record(id)?.map(|record| match record.kind {
        SearchedKind::Decision => printing.reference(id, &record),
        SearchedKind::Scope => phrases::kind_and_name(SearchedKind::Scope, &on_one_line(&record.title)),
        kind => phrases::kind_and_name(kind, &printing.reference(id, &record)),
    }))
}

/// How a line calls the active thing or the scope `id` of the session, with its kind.
fn active_thing(printing: &Printing<'_>, id: &str) -> Result<Option<(String, SearchedKind)>, LinesError> {
    if printing.answer.asked.scopes.iter().any(|scope| scope == id) {
        return Ok(Some((phrases::YOUR_SCOPE.to_owned(), SearchedKind::Scope)));
    }
    let Some(record) = printing.record(id)? else { return Ok(None) };
    let whose = match printing.answer.asked.held_by(id) {
        Some(HeldBy::Searcher | HeldBy::Session) => Whose::Yours,
        Some(HeldBy::Agent(_)) => Whose::YourSessions,
        None => Whose::ThePersons,
    };
    let called = match record.kind {
        SearchedKind::Intention => phrases::quoted(&on_one_line(&record.title)),
        _ => printing.reference(id, &record),
    };
    Ok(Some((phrases::active_thing(whose, record.kind, &called), record.kind)))
}
