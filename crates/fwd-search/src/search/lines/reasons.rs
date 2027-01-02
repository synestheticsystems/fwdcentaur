//! Why a line is there: which of the phrases stand in it, and in what order.
//!
//! What must be said comes first: by which address the record was asked for, who of the session holds it or
//! that the session waits on the person for it, that it stands in place of a decision it replaced or that
//! its replacements go round, and what became of a decision that a message is on. Then where it holds, for
//! every record but an intention, which holds in no scope. Then what it shares, the rarest first, and what of
//! the session it is near. Behind these stands the tie to a scope of which the line has said that the session
//! has a task there, since it says that over again and adds which task. Two of all these are given at the most,
//! and that it holds in the searcher's scope counts as one. Last stands what is left to say of a record that
//! shares nothing or that no word found.
//!
//! Where a record holds is read from the store, and what it shares from the search index, which may be behind it.
//! What the store says stands: of a scope that the record has left the line says nothing, and it does not say that
//! one which has just entered the scope of the session's work shares nothing with that work.

use super::phrases::{self, Whose};
use super::{
    on_one_line, project_called, short, LinesError, PrintedRecord, PrintedScope, Printing, ReadScope, RecordRead,
};
use crate::keeping::search_index::ties::TieKind;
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
        record.scopes.iter().flatten().map(|scope| (asked.whose_scope(&scope.id), scope)).collect();
    scopes.sort_by_key(|(whose, _)| *whose);
    let (whose, named) = match record.kind {
        SearchedKind::Scope => (asked.whose_scope(&line.record), Some(line.record.as_str())),
        _ => scopes.first().map_or((WhoseScope::Others, None), |(whose, scope)| (*whose, Some(scope.id.as_str()))),
    };
    let stands_in_several = asked.scopes.len() > 1;
    let called = scopes.iter().map(|(whose, scope)| match whose {
        WhoseScope::Searchers => phrases::your_scope(stands_in_several.then(|| own_scope_called(scope)).as_deref()),
        WhoseScope::Attached => {
            phrases::active_thing(whose_active(printing, &scope.id), Some(SearchedKind::Scope), short(&scope.id))
        }
        WhoseScope::OfATask | WhoseScope::Others => match &scope.read {
            Some(ReadScope { project, title }) => printing.scope_called(&scope.id, project, title),
            None => short(&scope.id).to_owned(),
        },
    });
    reasons.extend(match &record.scopes {
        Some(_) => phrases::where_it_holds(&asked.by, record.kind, whose, &called.collect::<Vec<_>>()),
        None => Some(phrases::WHERE_IT_HOLDS_DOES_NOT_READ.to_owned()),
    });
    let is_yours = matches!(whose, WhoseScope::Searchers | WhoseScope::Attached);
    // That a task of the session is worked in the scope that was just named as one where it has a task.
    let repeats_the_place = |share: &Share| {
        let is_worked_in = matches!(share.standing, Standing::Tied { by: TieKind::WorkedIn, .. });
        whose == WhoseScope::OfATask && is_worked_in && named == Some(share.thing.as_str())
    };

    let holds_there_no_more = |share: &Share| {
        let is_where_it_held = matches!(share.tie, Some(TieKind::WorkedIn | TieKind::Scope));
        let holds_in_it = |scopes: &Vec<PrintedScope>| scopes.iter().any(|scope| scope.id == share.thing);
        is_where_it_held && record.scopes.as_ref().is_some_and(|scopes| !holds_in_it(scopes))
    };

    let (mut why, mut said_over_again) = (Vec::new(), None);
    let room = if is_yours { REASONS - 1 } else { REASONS };
    for share in &line.shares {
        if why.len() == room {
            break;
        }
        // Where it holds has said that one.
        let is_said = match share.standing {
            Standing::Scope => named == Some(share.thing.as_str()),
            Standing::Project => is_of_another_project,
            _ => false,
        };
        if is_said || holds_there_no_more(share) {
            continue;
        }
        if repeats_the_place(share) {
            said_over_again = Some(share);
            continue;
        }
        why.extend(shared(printing, line, share)?);
    }
    if let Some(near) = &line.near {
        if why.len() < room {
            why.extend(active_thing(printing, near)?.map(|(thing, _)| phrases::near(&thing)));
        }
    }
    if let Some(share) = said_over_again {
        if why.len() < room {
            why.extend(shared(printing, line, share)?);
        }
    }
    let has_work = asked.by.what_is_active_is_known() || !asked.scopes.is_empty();
    if why.is_empty() && has_work && whose == WhoseScope::Others && shares_nothing(line) {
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
        said.push(phrases::waits_on_the_person(&printing.answer.asked.by).to_owned());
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
            RecordRead::There(on) => Some(on.kind),
            // Without its kind there is no word for what the comment is on.
            RecordRead::NotThere | RecordRead::DoesNotRead => return Ok(None),
        },
        _ => None,
    };
    Ok(match (&share.standing, share.tie) {
        (Standing::Project, _) => Some(phrases::YOUR_PROJECT.to_owned()),
        (Standing::Scope | Standing::Active | Standing::WaitsOnThePerson, Some(tie)) => {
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
/// title, unless its project is out of reach, and any other by its kind and its reference. One that does not read is
/// called by its reference alone, and one that is not there for the reader is not named.
pub(super) fn called(printing: &Printing<'_>, id: &str) -> Result<Option<String>, LinesError> {
    let record = match printing.record(id)? {
        RecordRead::There(record) => record,
        RecordRead::NotThere => return Ok(None),
        RecordRead::DoesNotRead => return Ok(Some(short(id).to_owned())),
    };
    Ok(Some(match record.kind {
        SearchedKind::Decision => printing.reference(id, &record),
        SearchedKind::Scope => {
            phrases::kind_and_name(SearchedKind::Scope, &printing.scope_called(id, &record.project, &record.title))
        }
        kind => phrases::kind_and_name(kind, &printing.reference(id, &record)),
    }))
}

/// Whose the active thing `id` is.
fn whose_active(printing: &Printing<'_>, id: &str) -> Whose {
    match printing.answer.asked.held_by(id) {
        Some(HeldBy::Searcher | HeldBy::Session) => Whose::Yours,
        Some(HeldBy::Agent(_)) => Whose::YourSessions,
        None => Whose::WaitsOnThePerson,
    }
}

/// What a scope that the searcher stands in is called: its title, whichever project it is of, since the first line
/// names it too, or its reference where it does not read.
fn own_scope_called(scope: &PrintedScope) -> String {
    scope.read.as_ref().map_or_else(|| short(&scope.id).to_owned(), |read| on_one_line(&read.title))
}

/// How a line calls the active thing or the scope `id` of the session, with its kind, which is none for one that
/// does not read. A scope that the searcher stands in is called so and no more where it is the only one, and by its
/// title too where it is one of several. One that is attached to the session has its reference with it, since a session
/// can have several.
fn active_thing(printing: &Printing<'_>, id: &str) -> Result<Option<(String, Option<SearchedKind>)>, LinesError> {
    let scopes = &printing.answer.asked.scopes;
    if scopes.iter().any(|scope| scope == id) {
        let which = if scopes.len() > 1 { Some(printing.scope_of_the_searcher(id)?) } else { None };
        return Ok(Some((phrases::your_scope(which.as_deref()), Some(SearchedKind::Scope))));
    }
    let (kind, called) = match printing.record(id)? {
        RecordRead::There(record) => match record.kind {
            SearchedKind::Intention => (Some(record.kind), phrases::quoted(&on_one_line(&record.title))),
            kind => (Some(kind), printing.reference(id, &record)),
        },
        RecordRead::NotThere => return Ok(None),
        RecordRead::DoesNotRead => (None, short(id).to_owned()),
    };
    Ok(Some((phrases::active_thing(whose_active(printing, id), kind, &called), kind)))
}
