//! What a page says while it has nothing to show (no card, no line, no drawing, nothing for the id
//! its route names), so that it never says it has nothing while the daemon's answer is still on
//! its way (task tcUrcN1T, "Say loading rather than nothing while the daemon's answer is on its
//! way, on every page, from the one signal that says it has answered"). Each standing query first
//! answers from this load's own browser storage, which starts empty on every load, and the daemon's
//! answer arrives after it, some 70 ms after a fresh load and longer over a LAN, so a page that
//! judged by the first answer said "Nothing waiting." while its cards were on their way. A page
//! says "loading…" until the daemon has answered the standing queries (`store::standing_loaded`),
//! and only then its words for having none. The panel of one record says it until the daemon has
//! answered for the id its route names, which may be another project's record's, or one a record had
//! before it was renumbered. A row, a line in a list or a lozenge's preview naming
//! an entity the page does not hold says the same in the entity's place, "loading…" until the daemon
//! has answered for its id, wherever in the node its record might be, and then that no such entity
//! can be followed here, as the command line says of an id a record holds that the node does not
//! ("no task that can be followed here"), where it went on saying "a task not loaded yet" after the
//! daemon had answered (task 7dq1vEd_). Every page's words are here, so that they read alike and
//! are tested together.

use crate::followed::Answer;
use crate::scope_filter::ScopeChoice;
use crate::store;
use crate::thread::Model;
use ankurah::EntityId;
use leptos::prelude::*;

/// What a page, or a thread's level beneath a row, says while what it shows is on its way.
pub const LOADING: &str = "loading…";

/// What a page has none of to show.
#[derive(Clone, Debug, PartialEq)]
pub enum Nothing {
    /// Nothing the page can name yet, whatever the standing queries say: it still waits for
    /// something of its own, as the Inbox waits for the daemon's answer to its own query of
    /// notifications, and the Questions, Tasks, Decisions and Graph pages for the scope they open
    /// on, which the page picks once the daemon has answered.
    Yet,
    /// The Inbox's Waiting on you: no row, nothing waiting on `reader` ("you", or the handle of
    /// the principal whose inbox shows).
    Requests { reader: String },
    /// The Inbox's conversations: no card, or with `unread_only`, no unread one.
    Conversations { unread_only: bool },
    /// The Questions page: no question asked of the principal with `handle`, or no open one with
    /// `open_only`; with `filtered_out`, none about the scope the page lists by, though some about
    /// other work.
    Questions { handle: String, open_only: bool, filtered_out: bool },
    /// The Tasks page's list: no task, or with `filtered_out`, none of the project's tasks kept by
    /// the filters.
    Tasks { filtered_out: bool },
    /// The Decisions page's list: no ruling, or with `filtered_out`, none of the project's rulings
    /// kept by the filters.
    Decisions { filtered_out: bool },
    /// The Graph page: no task the scope filter's `choice` keeps, or without `show_closed`, no open
    /// one.
    ToDraw { choice: ScopeChoice, show_closed: bool },
    /// The Graph page: every open task the scope filter keeps is not yet due, so that "no open
    /// tasks" would not be true while the page's toggle would draw them.
    AllNotYetDue,
    /// The Scopes page: no scope.
    Scopes,
    /// A task's panel, for an id the page holds no task by: one that is still on its way, that
    /// could not be read, or that there is none of, by what the daemon answered ([`says`]). So it
    /// is with the three after it.
    Task(EntityId),
    /// A decision's panel, for an id the page holds no decision by.
    Decision(EntityId),
    /// A scope's panel on the Scopes page, for an id the page holds no scope by.
    Scope(EntityId),
    /// A highlight's page, for an id the page holds no highlight by.
    Highlight(EntityId),
}

impl Nothing {
    /// The record the page does not hold, for the panel of one: the id its route names and its
    /// kind. The daemon answers for that id by itself, beside the standing queries.
    fn record(&self) -> Option<(EntityId, Model)> {
        match self {
            Nothing::Task(id) => Some((*id, Model::Task)),
            Nothing::Decision(id) => Some((*id, Model::Decision)),
            Nothing::Scope(id) => Some((*id, Model::Scope)),
            Nothing::Highlight(id) => Some((*id, Model::Anchor)),
            _ => None,
        }
    }

    /// What the page says once the daemon has answered.
    fn words(&self) -> String {
        match self {
            Nothing::Yet => LOADING.into(),
            Nothing::Requests { reader } => format!("Nothing waits on {reader}."),
            Nothing::Conversations { unread_only: true } => "No unread conversations.".into(),
            Nothing::Conversations { unread_only: false } => "No conversations.".into(),
            Nothing::Questions { handle, open_only: true, filtered_out: false } => {
                format!("No open questions to {handle}.")
            }
            Nothing::Questions { handle, open_only: false, filtered_out: false } => {
                format!("No questions to {handle}.")
            }
            Nothing::Questions { handle, open_only: true, filtered_out: true } => {
                format!("No open question to {handle} matches the scope.")
            }
            Nothing::Questions { handle, open_only: false, filtered_out: true } => {
                format!("No question to {handle} matches the scope.")
            }
            Nothing::Tasks { filtered_out: false } => "No tasks.".into(),
            Nothing::Tasks { filtered_out: true } => "No task matches the filters.".into(),
            Nothing::Decisions { filtered_out: false } => "No decisions.".into(),
            Nothing::Decisions { filtered_out: true } => "No decision matches the filters.".into(),
            Nothing::ToDraw { choice, show_closed } => match (choice, show_closed) {
                (ScopeChoice::Scope(_), false) => "No open tasks in this scope.",
                (ScopeChoice::Scope(_), true) => "No tasks in this scope.",
                (ScopeChoice::NoScope, false) => "No open tasks without a scope.",
                (ScopeChoice::NoScope, true) => "No tasks without a scope.",
                (ScopeChoice::All, false) => "No open tasks.",
                (ScopeChoice::All, true) => "No tasks.",
            }
            .into(),
            Nothing::AllNotYetDue => "Every open task here is not yet due.".into(),
            Nothing::Scopes => "No scopes.".into(),
            Nothing::Task(_) => "No such task.".into(),
            Nothing::Decision(_) => "No such decision.".into(),
            Nothing::Scope(_) => "No such scope.".into(),
            Nothing::Highlight(_) => "No such highlight.".into(),
        }
    }
}

/// What a page with `nothing` to show says in its place: "loading…" until the daemon has
/// `answered` the standing queries, then its words for `nothing`; for the record of a panel, by
/// what the page can say of its id ([`answer_for_panel`]).
pub fn says(nothing: &Nothing, answered: bool) -> String {
    says_given(nothing, answered, answer_for_panel)
}

/// As [`says`], `of_record` giving what the page can say of a panel's record, by its id and its
/// kind: that there is no such record is said only once the daemon has answered so, and not while
/// the id may still be one a record had before it was renumbered, nor where a read of it failed.
fn says_given(nothing: &Nothing, answered: bool, of_record: impl FnOnce(EntityId, Model) -> Answer) -> String {
    match nothing.record() {
        Some((id, model)) => says_of_id(&of_record(id, model), || nothing.words()),
        None if answered => nothing.words(),
        None => LOADING.into(),
    }
}

/// What the page can say of the record of the kind `model` names that a panel is open on by `id`
/// (`store::answer`). The panel asks which record the id names, as the router does
/// (`store::current`), so that it hears the daemon's answer whichever of the two runs first. One
/// that names another record now is loading: the router is putting the route that names that
/// record in place of this one.
fn answer_for_panel(id: EntityId, model: Model) -> Answer {
    if store::current(id) != id {
        return Answer::Waiting;
    }
    store::answer(id, Some(model))
}

/// The sentence a page shows in place of what it has none of ([`says`]), following the daemon's
/// answers.
#[component]
pub fn Empty(#[prop(into)] nothing: Signal<Nothing>) -> impl IntoView {
    view! { <p class="empty">{move || says(&nothing.get(), store::standing_loaded())}</p> }
}

/// What the page says of an id it holds no record by: "loading…" until the daemon has answered for
/// it, why the page cannot tell when the read failed, and `not_held` once the daemon has answered
/// that the node holds no such record.
fn says_of_id(answer: &Answer, not_held: impl FnOnce() -> String) -> String {
    match answer {
        Answer::Waiting => LOADING.into(),
        Answer::Failed(reason) => format!("could not be read: {reason}"),
        Answer::NotHeld => not_held(),
    }
}

/// What a row, a line in a list or a lozenge's preview says in place of `id`, an entity the page
/// does not hold, of the kind `model` names, or of a kind the page cannot tell (`None`), having
/// nothing under the id to tell it by: [`says_absent`], following the daemon's answer for the id
/// (`store::answer`). Asked inside a closure, it makes the closure a dependent of the answer, so the
/// closure asks again once the daemon has answered.
pub fn absent(id: EntityId, model: Option<Model>) -> String {
    says_absent(model, &store::answer(id, model))
}

/// "loading…" until the daemon has answered for the id, wherever in the node its record might be,
/// then that no entity of the kind `model` names, or of any kind for none, can be followed here, as
/// the command line says of a record the node does not hold; or why the page cannot tell, when the
/// read failed.
pub fn says_absent(model: Option<Model>, answer: &Answer) -> String {
    says_of_id(answer, || {
        let kind = match model {
            Some(Model::Task) => "task",
            Some(Model::Decision) => "decision",
            Some(Model::Message) => "message",
            Some(Model::Scope) => "scope",
            Some(Model::Anchor) => "highlight",
            Some(Model::Principal) => "principal",
            None => return "nothing that can be followed here".into(),
        };
        format!("no {kind} that can be followed here")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every page's words for having nothing, as it says them once the daemon has answered.
    fn every_page() -> Vec<(Nothing, &'static str)> {
        let id = EntityId::from_bytes([1; 32]);
        let scope = ScopeChoice::Scope(id);
        let questions =
            |open_only, filtered_out| Nothing::Questions { handle: "dnorman".into(), open_only, filtered_out };
        let drawing = |choice, show_closed| Nothing::ToDraw { choice, show_closed };
        vec![
            (Nothing::Requests { reader: "you".into() }, "Nothing waits on you."),
            (Nothing::Requests { reader: "lead-fwd".into() }, "Nothing waits on lead-fwd."),
            (Nothing::Conversations { unread_only: true }, "No unread conversations."),
            (Nothing::Conversations { unread_only: false }, "No conversations."),
            (questions(true, false), "No open questions to dnorman."),
            (questions(false, false), "No questions to dnorman."),
            (questions(true, true), "No open question to dnorman matches the scope."),
            (questions(false, true), "No question to dnorman matches the scope."),
            (Nothing::Tasks { filtered_out: false }, "No tasks."),
            (Nothing::Tasks { filtered_out: true }, "No task matches the filters."),
            (Nothing::Decisions { filtered_out: false }, "No decisions."),
            (Nothing::Decisions { filtered_out: true }, "No decision matches the filters."),
            (drawing(scope, false), "No open tasks in this scope."),
            (drawing(scope, true), "No tasks in this scope."),
            (drawing(ScopeChoice::NoScope, false), "No open tasks without a scope."),
            (drawing(ScopeChoice::NoScope, true), "No tasks without a scope."),
            (drawing(ScopeChoice::All, false), "No open tasks."),
            (drawing(ScopeChoice::All, true), "No tasks."),
            (Nothing::AllNotYetDue, "Every open task here is not yet due."),
            (Nothing::Scopes, "No scopes."),
            (Nothing::Task(id), "No such task."),
            (Nothing::Decision(id), "No such decision."),
            (Nothing::Scope(id), "No such scope."),
            (Nothing::Highlight(id), "No such highlight."),
        ]
    }

    #[test]
    fn every_page_says_loading_until_the_daemon_has_answered_and_its_own_words_after() {
        for (nothing, words) in every_page() {
            let before = says_given(&nothing, false, |_, _| Answer::Waiting);
            assert_eq!(before, LOADING, "{nothing:?}, before the daemon has answered");
            assert_eq!(says_given(&nothing, true, |_, _| Answer::NotHeld), words, "{nothing:?}, once it has");
        }
    }

    /// The panel of a record its route names, once the daemon has answered the standing queries: an
    /// id they list no record by may be one the record had before it was renumbered, which the page
    /// asks the daemon about.
    #[test]
    fn a_panel_says_there_is_no_such_record_only_once_the_daemon_has_answered_so_for_the_id_its_route_names() {
        let id = EntityId::from_bytes([2; 32]);
        for (nothing, model, words) in [
            (Nothing::Task(id), Model::Task, "No such task."),
            (Nothing::Decision(id), Model::Decision, "No such decision."),
            (Nothing::Scope(id), Model::Scope, "No such scope."),
            (Nothing::Highlight(id), Model::Anchor, "No such highlight."),
        ] {
            let told = |answer: Answer| {
                says_given(&nothing, true, |asked, kind| {
                    assert_eq!((asked, kind), (id, model), "{nothing:?}: what the page asks about");
                    answer
                })
            };
            assert_eq!(told(Answer::Waiting), LOADING, "{nothing:?}, while a read of the id is under way");
            let failed = Answer::Failed("the daemon is away".into());
            assert_eq!(told(failed), "could not be read: the daemon is away", "{nothing:?}, after it failed");
            assert_eq!(told(Answer::NotHeld), words, "{nothing:?}, once the daemon has answered");
        }
    }

    #[test]
    fn a_page_still_waiting_for_something_of_its_own_says_loading_once_the_daemon_has_answered_too() {
        let no_record = |_, _| panic!("it names no record");
        assert_eq!(says_given(&Nothing::Yet, false, no_record), LOADING);
        assert_eq!(says_given(&Nothing::Yet, true, no_record), LOADING);
    }

    #[test]
    fn an_entity_the_page_does_not_hold_is_loading_until_the_daemon_has_answered_and_then_cannot_be_followed() {
        let every_kind = [
            (Some(Model::Task), "no task that can be followed here"),
            (Some(Model::Decision), "no decision that can be followed here"),
            (Some(Model::Message), "no message that can be followed here"),
            (Some(Model::Scope), "no scope that can be followed here"),
            (Some(Model::Anchor), "no highlight that can be followed here"),
            (Some(Model::Principal), "no principal that can be followed here"),
            (None, "nothing that can be followed here"),
        ];
        for (model, words) in every_kind {
            assert_eq!(says_absent(model, &Answer::Waiting), LOADING, "{model:?}, before the daemon has answered");
            assert_eq!(says_absent(model, &Answer::NotHeld), words, "{model:?}, once it has");
        }
        let failed = Answer::Failed("the daemon refused the query".into());
        assert_eq!(says_absent(Some(Model::Task), &failed), "could not be read: the daemon refused the query");
    }
}
