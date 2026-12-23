//! Whose Inbox or Questions page shows. The page opens on the principal it acts as (the header's
//! `as`), and its own selector shows one other principal's instead, to read without acting as them:
//! Daniel reads his own questions and notifications, and another principal's only to check on an
//! agent or to see how it works, one principal at a time and never everyone's at once (task
//! jPQy9aQC, "Open the Questions and Inbox pages on your own, with a selector to look at another
//! principal's"; Daniel, 2026-09-28: "Most of the time I'm going to want to see my own inbox", and
//! "I don't really ever wanna see all inboxes for all principles at the same time").
//!
//! The route carries the choice (`#/inbox?for=<handle>`, `#/questions?for=<handle>`, or the
//! principal's id for a handle that two or more principals of the project share), so a reload
//! reopens on it and a link can carry it. A route naming no one shows the principal the page acts
//! as, so the nav's links lead to one's own and the page follows the header's `as` when it
//! changes. Looking changes nothing of theirs: the page still acts as its own principal, and on
//! another's cards nothing marks their notifications read or dismisses them, and no card has a
//! reply box (`cards.rs`, `Page::acts`).

use crate::empty::LOADING;
use crate::fmt;
use crate::session::{self, graph};
use crate::store::{self, Group};
use ankurah::EntityId;
use fwd_core::former_ids::FormerIds;
use fwd_core::naming;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// Whose page the route names, as far as the page knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// Not known yet: the page has yet to learn whom it acts as, or to find the principal the
    /// route names.
    Waiting,
    /// The route names no one the page can show: no principal has the name, two or more share it
    /// (the sentence lists them), or it could not be looked up; the sentence says which.
    Refused(String),
    /// The principal whose page it is.
    Principal(EntityId),
}

/// Whose page it is for the route's `named` name: the principal the page acts as when the route
/// names none, else the principal that name or id names, read as every typed name is
/// (`fwd_core::naming`), so a name two or more principals share is refused, listing them. The
/// daemon is asked about the name too (`fwd_core::naming::principal_named`), and answers for one
/// the page's own principals do not ([`found_for`]): with the principal it names by an id that
/// principal had before it was renumbered, or by the start of an id, for both of which the daemon
/// reads the project's former ids, or that no principal has it, so a route naming no one who
/// exists says so instead of waiting for ever.
pub fn found(named: Memo<Option<String>>) -> Memo<Found> {
    // What the daemon last answered, for the name it was asked about.
    let answered = RwSignal::new(None::<Answered>);
    Effect::new(move |_| {
        let Some(handle) = named.get() else { return };
        spawn_local(async move {
            let answer = match naming::principal_named(&graph(), &handle, None).await {
                Ok(Some(principal)) => Ok(principal.id()),
                Ok(None) => Err(format!("No principal has the handle `{handle}`.")),
                Err(e) if e.downcast_ref::<naming::Refused>().is_some() => Err(format!("{e}.")),
                Err(e) => Err(format!("The principal `{handle}` could not be looked up: {e}")),
            };
            let _ = answered.try_set(Some((handle, answer)));
        });
    });
    Memo::new(move |_| {
        let Some(handle) = named.get() else {
            return session::acting().get().map_or(Found::Waiting, |p| Found::Principal(p.id()));
        };
        // Among the page's own principals by their names and their whole ids of now. An id from
        // before the renumbering is the daemon's to read, and so is the start of an id: an id
        // another principal had before may start so too, and then the name names neither.
        let held = store::principal_named(&handle, &FormerIds::default())
            .map(|p| p.filter(|p| names_whole(&handle, p.handle().ok().as_deref(), p.id())).map(|p| p.id()));
        answered.with(|answered| found_for(&handle, held, answered.as_ref()))
    })
}

/// Whether `name` names the principal with the name `handle` and the id `id` whole: by its name,
/// its at-sign optional, or by its whole id, and not by the start of its id alone.
fn names_whole(name: &str, handle: Option<&str>, id: EntityId) -> bool {
    let name = naming::bare(name);
    handle == Some(name) || name.parse::<EntityId>().ok() == Some(id)
}

/// What the daemon answered for a name a route gave: the name, and the principal it names or why
/// it names none.
type Answered = (String, Result<EntityId, String>);

/// Whose page a route naming `handle` shows. The page's own principals answer first, at once and
/// as they change (`held`: the principal that has the name or the whole id, or why they refuse
/// it). For a name they give no one for, it is what the daemon answered for that name
/// (`answered`), and not known until the daemon has.
fn found_for(handle: &str, held: Result<Option<EntityId>, String>, answered: Option<&Answered>) -> Found {
    match held {
        Ok(Some(principal)) => Found::Principal(principal),
        Err(why) => Found::Refused(format!("{why}.")),
        Ok(None) => match answered {
            Some((asked, Ok(principal))) if asked == handle => Found::Principal(*principal),
            Some((asked, Err(why))) if asked == handle => Found::Refused(why.clone()),
            _ => Found::Waiting,
        },
    }
}

/// Whether the cards on a page showing `whose`'s inbox or questions act, on a page acting as `me`:
/// on the page's own principal's cards they reply, mark read and dismiss; on another's, shown to
/// read, they do none of it, since the page would do it as `me` to someone else's inbox.
pub fn acts(me: EntityId, whose: EntityId) -> bool {
    me == whose
}

/// The name the route names once the selector has chosen `chosen`, which `name` names (its handle
/// while no other principal of the project has it, else its id: [`route_name`]), on a page acting
/// as `me`: none for `me`, so the route is the bare one, which follows the header's `as`; else
/// `name`.
pub fn named(chosen: EntityId, name: String, me: EntityId) -> Option<String> {
    (chosen != me).then_some(name)
}

/// What a route names principal `id` by: its handle while no other principal of the project has
/// it, else its id, which names it however many share the handle.
pub fn route_name(id: EntityId) -> String {
    store::unique_handle(id).unwrap_or_else(|| id.to_base64())
}

/// What the Inbox says while it shows `whose`'s notifications to a page acting as `me`: beneath
/// its heading, and on hover over the controls it leaves disabled.
pub fn reading_inbox(whose: &str, me: &str) -> String {
    format!(
        "Reading {whose}'s inbox as {me}: nothing here marks it read or dismisses it, and a reply or a move made from a card's rows is {me}'s."
    )
}

/// What the Questions page says beneath its heading while it shows the questions asked of `whose`
/// to a page acting as `me`.
pub fn reading_questions(whose: &str, me: &str) -> String {
    format!(
        "Reading the questions asked of {whose} as {me}: the cards have no reply box here, and a reply or a resolve made from a card's rows is {me}'s."
    )
}

/// The page's selector of whose page it shows: every principal that belongs to the project,
/// grouped as the header's `as` picker groups them, with `shown` chosen (listed even when it does
/// not belong); none is chosen while the page has no one to show. `hint` says on hover what the
/// choice does. Choosing takes the page
/// to its route naming the principal chosen, or naming no one for `me`, the principal the page acts
/// as: `choose` receives the handle the route is to name ([`named`]).
#[component]
pub fn WhosePicker(
    me: EntityId,
    shown: Option<EntityId>,
    hint: &'static str,
    choose: Callback<Option<String>>,
) -> impl IntoView {
    // Each heading and its principals; a change to anything else about a principal does not draw
    // the options again.
    let listed = Memo::new(move |_| {
        store::principal_groups(shown).into_iter().map(|g| (g.label, g.members)).collect::<Vec<_>>()
    });
    let options = move || {
        let groups = listed.get().into_iter().map(|(label, members)| Group { label, members }).collect();
        fmt::principal_options(groups, shown)
    };
    let on_change = move |ev: leptos::ev::Event| {
        let Ok(id) = event_target_value(&ev).parse::<EntityId>() else { return };
        if store::principal(id).is_some() {
            choose.run(named(id, route_name(id), me));
        }
    };
    // The select shows `shown`, set once its options are drawn, as the scope filter's is
    // (`scope_filter.rs`): an option's `selected` attribute stops moving a select once a person has
    // chosen in it. A value no option has shows none chosen.
    let select = NodeRef::<leptos::html::Select>::new();
    Effect::new(move |_| {
        listed.track();
        if let Some(select) = select.get() {
            select.set_value(&shown.map(|id| id.to_base64()).unwrap_or_default());
        }
    });
    view! {
        <label class="field whose" title=hint>
            "for "
            <select node_ref=select on:change=on_change>{options}</select>
        </label>
    }
}

/// What a page shows in place of its cards while it has no one to show them for: a line saying it
/// is loading until it knows whose page it is; when the name its route names is no principal's, or
/// is shared by two or more, why, under its heading and the selector, to choose someone.
pub fn no_one_to_show(
    found: Found,
    title: &'static str,
    me: EntityId,
    hint: &'static str,
    choose: Callback<Option<String>>,
) -> AnyView {
    match found {
        Found::Refused(why) => view! {
            <section class="page">
                <header class="page-head">
                    <h2>{title}</h2>
                    <WhosePicker me=me shown=None hint=hint choose=choose/>
                </header>
                <p class="error">{why}</p>
            </section>
        }
        .into_any(),
        _ => view! { <section class="page"><p class="muted">{LOADING}</p></section> }.into_any(),
    }
}

#[cfg(test)]
mod tests {
    use super::{acts, found_for, named, names_whole, Found};
    use ankurah::EntityId;

    /// The page's own principals answer for a principal's name and for its whole id. The start of
    /// its id is left to the daemon, which reads the ids principals had before they were
    /// renumbered: one of another principal may start so too.
    #[test]
    fn a_name_names_a_principal_whole_by_its_name_or_its_whole_id_and_not_by_the_start_of_its_id() {
        let alice = EntityId::from_bytes([1; 32]);
        let id = alice.to_base64();
        assert!(names_whole("impl-alice", Some("impl-alice"), alice));
        assert!(names_whole(" @impl-alice", Some("impl-alice"), alice), "as a name is typed");
        assert!(names_whole(&id, Some("impl-alice"), alice), "its whole id");
        assert!(!names_whole(&id[..8], Some("impl-alice"), alice), "the start of its id");
        assert!(!names_whole("impl-alice", Some("impl-bob"), alice), "another's name");
        // A name that reads as the start of an id is still the name of the principal that has it.
        assert!(names_whole(&id[..8], Some(&id[..8]), EntityId::from_bytes([2; 32])));
    }

    #[test]
    fn whose_page_is_the_pages_own_principals_answer_else_the_daemons_for_that_name() {
        let (alice, bob) = (EntityId::from_bytes([1; 32]), EntityId::from_bytes([2; 32]));
        // The page's own principals answer, whatever the daemon has or has not answered.
        assert_eq!(found_for("impl-alice", Ok(Some(alice)), None), Found::Principal(alice));
        let shared = || "2 principals of this project are named `impl`".to_string();
        assert_eq!(found_for("impl", Err(shared()), None), Found::Refused(format!("{}.", shared())));
        // A name they give no one for, as an id from before the renumbering: whose page it is is
        // not known until the daemon has answered for that name, and then it is the principal the
        // daemon found.
        let cited = "Zz9Zz9Zz";
        assert_eq!(found_for(cited, Ok(None), None), Found::Waiting);
        let for_cited = (cited.to_string(), Ok(bob));
        assert_eq!(found_for(cited, Ok(None), Some(&for_cited)), Found::Principal(bob));
        assert_eq!(found_for("another", Ok(None), Some(&for_cited)), Found::Waiting, "not this name's answer");
        // A name no principal has says so.
        let no_one = ("nobody".to_string(), Err("No principal has the handle `nobody`.".to_string()));
        assert_eq!(
            found_for("nobody", Ok(None), Some(&no_one)),
            Found::Refused("No principal has the handle `nobody`.".into())
        );
    }

    #[test]
    fn only_the_acting_principals_own_cards_act() {
        let (me, claude) = (EntityId::from_bytes([1; 32]), EntityId::from_bytes([2; 32]));
        assert!(acts(me, me), "one's own inbox and questions reply, mark read and dismiss");
        assert!(!acts(me, claude), "another's, shown to read, do none of it");
    }

    #[test]
    fn choosing_oneself_names_no_one_in_the_route_and_choosing_another_names_them_by_handle() {
        let (me, claude) = (EntityId::from_bytes([1; 32]), EntityId::from_bytes([2; 32]));
        // One's own page is the bare route, which follows the header's `as` when it changes.
        assert_eq!(named(me, "dnorman".into(), me), None);
        assert_eq!(named(claude, "claude".into(), me), Some("claude".into()));
    }
}
