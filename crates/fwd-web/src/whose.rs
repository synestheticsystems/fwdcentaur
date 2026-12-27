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
use ankurah::signals::{Subscribe, SubscriptionGuard};
use ankurah::EntityId;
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
/// the page's own principals do not settle ([`found_for`]): with the principal it names by an id
/// that principal had before it was renumbered, or by the start of an id, for both of which the
/// daemon reads the project's former ids; with whom it names, or that several share it, while the
/// page's list of principals has not loaded; or that no principal has it, so a route naming no one
/// who exists says so instead of waiting for ever. A name it refused is asked about again when the
/// project's principals change, since the start of an id may then start a new principal's. A lookup
/// that failed, as one made while the daemon is away does, is made again once each time the
/// connection comes back, and so is one under way then that fails after.
pub fn found(named: Memo<Option<String>>) -> Memo<Found> {
    let lookup = Lookup::of(named, Memo::new(|_| store::principals().len()));
    Effect::new(move |before: Option<Option<String>>| {
        if let Some(handle) = lookup.due(before.flatten().as_deref()) {
            lookup.ask(handle);
        }
        named.get()
    });
    let again = lookup.ask_again_on_return(&store::connected());
    on_cleanup(move || drop(again));
    Memo::new(move |_| {
        let Some(handle) = named.get() else {
            return session::acting().get().map_or(Found::Waiting, |p| Found::Principal(p.id()));
        };
        let held = store::principal_settled(&handle);
        lookup.answered.with(|answered| found_for(&handle, held, answered.as_ref()))
    })
}

/// What the page has of the daemon on a name a route gave.
#[derive(Clone, Debug, PartialEq, Eq)]
enum PrincipalAnswer {
    /// The principal the name names.
    Principal(EntityId),
    /// The daemon answered, and the name names no one the page can show: no principal has it, or
    /// two or more share it; the sentence says which.
    Refused(String),
    /// The lookup failed, so the page cannot tell, and the sentence says why. The name is looked
    /// up again when the connection comes back ([`Lookup::came_back`]).
    Failed(String),
}

/// What the page has on a name a route gave: the name, and the daemon's answer.
type Answered = (String, PrincipalAnswer);

/// The latest asking of the daemon about a name the route gave.
#[derive(Clone, Copy, Default)]
struct Asking {
    /// Which asking it is, counted from the page's first.
    number: u64,
    /// Whether the daemon has yet to answer it.
    under_way: bool,
    /// Whether the connection to the daemon has come back since it was made.
    connection_returned: bool,
    /// How many principals the page's list held as it was made.
    principals: usize,
}

/// The lookup of the name a route gives.
#[derive(Clone, Copy)]
struct Lookup {
    /// The name the route gives now.
    named: Memo<Option<String>>,
    /// How many principals the page's list holds now.
    principals: Memo<usize>,
    latest: StoredValue<Asking>,
    /// What the daemon last answered for a name the route gave at that moment ([`Lookup::keep`]).
    answered: RwSignal<Option<Answered>>,
}

impl Lookup {
    fn of(named: Memo<Option<String>>, principals: Memo<usize>) -> Lookup {
        Lookup { named, principals, latest: StoredValue::new(Asking::default()), answered: RwSignal::new(None) }
    }

    /// Asks the daemon about `handle`, and keeps what it answers.
    fn ask(self, handle: String) {
        let asking = self.begin();
        spawn_local(async move {
            let named = naming::principal_named(&graph(), &handle, None).await;
            let answer = told(&handle, named.map(|principal| principal.map(|p| p.id())));
            if let Some(handle) = self.keep(asking, (handle, answer)) {
                self.ask(handle);
            }
        });
    }

    /// An asking begins, which is the latest from now on. Gives its number.
    fn begin(self) -> u64 {
        let number = self.latest.get_value().number + 1;
        let principals = self.principals.get_untracked();
        self.latest.set_value(Asking { number, under_way: true, connection_returned: false, principals });
        number
    }

    /// Keeps `answer`, which the daemon gave just now to the asking `asking`, when that is the
    /// latest and the route still gives the name it is for. The daemon may answer an earlier asking
    /// after a later one, of another name or of the same, and in the later one's place the late
    /// answer would leave the page waiting for good, or showing what no longer holds. Nothing is
    /// kept once the page is gone.
    ///
    /// Nor is a failure kept of an asking during which the connection came back: the daemon can be
    /// asked now, and the return left that asking to end ([`Lookup::came_back`]). Gives the name to
    /// ask about again then, and none otherwise.
    #[must_use = "the page waits for the answer about the name it gives"]
    fn keep(self, asking: u64, answer: Answered) -> Option<String> {
        let latest = self.latest.try_get_value().filter(|latest| latest.number == asking)?;
        self.latest.update_value(|latest| latest.under_way = false);
        if self.named.try_get_untracked().flatten().as_ref() != Some(&answer.0) {
            return None;
        }
        if latest.connection_returned && matches!(answer.1, PrincipalAnswer::Failed(_)) {
            return Some(answer.0);
        }
        let _ = self.answered.try_set(Some(answer));
        None
    }

    /// The name to ask the daemon about now, the route having given `before` when this was last read:
    /// the one the route gives, where it is another than that; or where the daemon refused it when the
    /// page's list held another number of principals than it does now, since the page's list settles a
    /// new principal's name and whole id by itself, and not the start of its id. The refusal stands
    /// until that asking has ended. A name is not asked about again while an asking is under way: when
    /// that one ends in a refusal, the list is compared with what it held as that asking was made, so a
    /// list that changes many times as it loads has the daemon asked one thing at a time. Read inside a
    /// closure, which then runs again as the route's name and the list change and as the daemon answers.
    fn due(self, before: Option<&str>) -> Option<String> {
        let (handle, principals) = (self.named.get()?, self.principals.get());
        let refused = |(asked, answer): &Answered| *asked == handle && matches!(answer, PrincipalAnswer::Refused(_));
        let refused = self.answered.with(|answered| answered.as_ref().is_some_and(refused));
        let latest = self.latest.get_value();
        let refused_among_others = refused && !latest.under_way && latest.principals != principals;
        (before != Some(handle.as_str()) || refused_among_others).then_some(handle)
    }

    /// Asks again about a name whose lookup failed each time the connection to the daemon comes
    /// back ([`Lookup::came_back`]), for as long as the guard is kept. `connected` says whether the
    /// connection is up (`store::connected`).
    fn ask_again_on_return(self, connected: &impl Subscribe<bool>) -> SubscriptionGuard {
        connected.subscribe(move |up: bool| {
            if up {
                if let Some(handle) = self.came_back() {
                    self.ask(handle);
                }
            }
        })
    }

    /// The connection to the daemon came back: the name to ask about again, once, which is the one
    /// the route gives when its lookup failed. The page waits for its answer again, as it did
    /// before the failure. None for a name the daemon has answered for, whichever way, and for one
    /// whose lookup is still under way, which is asked about again if that lookup fails
    /// ([`Lookup::keep`]).
    #[must_use = "the page waits for the answer about the name it gives"]
    fn came_back(self) -> Option<String> {
        let handle = self.named.try_get_untracked().flatten()?;
        self.latest.update_value(|latest| latest.connection_returned = true);
        let failed = |(asked, answer): &Answered| *asked == handle && matches!(answer, PrincipalAnswer::Failed(_));
        if !self.answered.try_with_untracked(|answered| answered.as_ref().is_some_and(failed))? {
            return None;
        }
        self.answered.set(None);
        Some(handle)
    }
}

/// What the page has on `handle` once its lookup has ended with `named`: the principal it names;
/// that the daemon refuses it, as one no principal has or one that several share; or, of a lookup
/// that failed, that the page cannot tell, and why, which is neither.
fn told(handle: &str, named: anyhow::Result<Option<EntityId>>) -> PrincipalAnswer {
    match named {
        Ok(Some(principal)) => PrincipalAnswer::Principal(principal),
        Ok(None) => PrincipalAnswer::Refused(format!("No principal has the handle `{handle}`.")),
        Err(e) if e.downcast_ref::<naming::Refused>().is_some() => PrincipalAnswer::Refused(format!("{e}.")),
        Err(e) => PrincipalAnswer::Failed(format!("The principal `{handle}` could not be looked up: {e}")),
    }
}

/// Whose page a route naming `handle` shows. What the page's own principals settle of the name
/// comes first, at once and as they change (`held`, `store::principal_settled`: the principal
/// that has the name or the whole id, once their list has loaded, or why a name several of them
/// share is refused). Any other name is the daemon's to read, with the principals that have yet to
/// arrive and the ids principals had before, which the page does not hold: an id from before the
/// renumbering, and the start of an id, which an id another principal had before may start too. For
/// such a name it is what the daemon answered for that name (`answered`), and not known until the
/// daemon has.
fn found_for(handle: &str, held: Option<Result<EntityId, String>>, answered: Option<&Answered>) -> Found {
    match held {
        Some(Ok(principal)) => Found::Principal(principal),
        Some(Err(why)) => Found::Refused(format!("{why}.")),
        None => match answered {
            Some((asked, answer)) if asked == handle => match answer {
                PrincipalAnswer::Principal(principal) => Found::Principal(*principal),
                PrincipalAnswer::Refused(why) | PrincipalAnswer::Failed(why) => Found::Refused(why.clone()),
            },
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
    use super::{acts, found_for, named, told, Found, Lookup, PrincipalAnswer};
    use ankurah::signals::Mut;
    use ankurah::EntityId;
    use anyhow::anyhow;
    use fwd_core::naming::Refused;
    use leptos::prelude::*;

    /// The lookup of the name `route` gives, on a page whose list of principals does not change.
    fn lookup_of(route: RwSignal<Option<String>>) -> Lookup {
        Lookup::of(Memo::new(move |_| route.get()), Memo::new(|_| 2))
    }

    /// The daemon is asked about `name`, and answers.
    fn answers(lookup: Lookup, name: &str, answer: PrincipalAnswer) {
        assert_eq!(lookup.keep(lookup.begin(), (name.into(), answer)), None);
    }

    #[test]
    fn whose_page_is_the_pages_own_principals_answer_else_the_daemons_for_that_name() {
        let (alice, bob) = (EntityId::from_bytes([1; 32]), EntityId::from_bytes([2; 32]));
        // What the page's own principals settle of a name: the principal that has it, or the
        // refusal of a name several share. It stands whatever the daemon has or has not answered
        // for the same name: its refusal against their principal, and its principal against their
        // refusal.
        assert_eq!(found_for("impl-alice", Some(Ok(alice)), None), Found::Principal(alice));
        let refused = (
            "impl-alice".to_string(),
            PrincipalAnswer::Refused("No principal has the handle `impl-alice`.".to_string()),
        );
        assert_eq!(found_for("impl-alice", Some(Ok(alice)), Some(&refused)), Found::Principal(alice));
        let shared = || "2 principals of this project are named `impl`".to_string();
        assert_eq!(found_for("impl", Some(Err(shared())), None), Found::Refused(format!("{}.", shared())));
        let theirs = ("impl".to_string(), PrincipalAnswer::Principal(bob));
        assert_eq!(found_for("impl", Some(Err(shared())), Some(&theirs)), Found::Refused(format!("{}.", shared())));
        // While their list has not loaded they settle no name one of them has, since another that
        // shares it may be missing: the daemon's refusal is what shows.
        let refused = ("impl".to_string(), PrincipalAnswer::Refused(format!("{}.", shared())));
        assert_eq!(found_for("impl", None, Some(&refused)), Found::Refused(format!("{}.", shared())));
        // Nor do they ever settle a name that the ids principals had before have a say in
        // (`fwd_core::naming::settled`): an id from before the renumbering, and the start of an
        // id, of one of the page's own principals too. Whose page it is is not known until the
        // daemon has answered for that name, and then it is the principal the daemon found.
        let start = &alice.to_base64()[..8];
        for cited in ["Zz9Zz9Zz", start] {
            assert_eq!(found_for(cited, None, None), Found::Waiting, "{cited}");
            let for_cited = (cited.to_string(), PrincipalAnswer::Principal(bob));
            assert_eq!(found_for(cited, None, Some(&for_cited)), Found::Principal(bob), "{cited}");
            assert_eq!(found_for("another", None, Some(&for_cited)), Found::Waiting, "not this name's answer");
        }
        // Or it is the daemon's refusal: of a start that the id of one principal and an id another
        // had before both begin with, and of a name no principal has.
        let two = format!("`{start}` starts the ids of 2 principals of this project.");
        let neither = (start.to_string(), PrincipalAnswer::Refused(two.clone()));
        assert_eq!(found_for(start, None, Some(&neither)), Found::Refused(two));
        let no_one =
            ("nobody".to_string(), PrincipalAnswer::Refused("No principal has the handle `nobody`.".to_string()));
        assert_eq!(
            found_for("nobody", None, Some(&no_one)),
            Found::Refused("No principal has the handle `nobody`.".into())
        );
        assert_eq!(found_for("another", None, Some(&no_one)), Found::Waiting, "not this name's refusal");
    }

    #[test]
    fn the_answer_to_an_earlier_asking_never_takes_the_place_of_the_latest_ones() {
        let owner = Owner::new();
        owner.set();
        let (alice, bob) = (EntityId::from_bytes([1; 32]), EntityId::from_bytes([2; 32]));
        let route = RwSignal::new(Some("Aa1Aa1Aa".to_string()));
        let lookup = lookup_of(route);
        let shown = |name: &str| lookup.answered.with_untracked(|answered| found_for(name, None, answered.as_ref()));
        // The route's name changes while the daemon is asked about the first, and the daemon
        // answers for the second before it answers for the first.
        let first = lookup.begin();
        route.set(Some("Bb2Bb2Bb".into()));
        let second = lookup.begin();
        assert_eq!(lookup.keep(second, ("Bb2Bb2Bb".into(), PrincipalAnswer::Principal(bob))), None);
        assert_eq!(shown("Bb2Bb2Bb"), Found::Principal(bob));
        assert_eq!(lookup.keep(first, ("Aa1Aa1Aa".into(), PrincipalAnswer::Principal(alice))), None);
        assert_eq!(shown("Bb2Bb2Bb"), Found::Principal(bob), "the late answer for the first is dropped");
        // Or it answers for the first before the page has asked about the second.
        lookup.answered.set(None);
        let second = lookup.begin();
        route.set(Some("Cc3Cc3Cc".into()));
        assert_eq!(lookup.keep(second, ("Bb2Bb2Bb".into(), PrincipalAnswer::Principal(bob))), None);
        assert_eq!(lookup.answered.get_untracked(), None, "nothing is kept of a name the route has left");
        answers(lookup, "Cc3Cc3Cc", PrincipalAnswer::Principal(alice));
        assert_eq!(shown("Cc3Cc3Cc"), Found::Principal(alice));
        // Or the same name is asked about twice, and the first asking is answered last.
        let (first, second) = (lookup.begin(), lookup.begin());
        assert_eq!(lookup.keep(second, ("Cc3Cc3Cc".into(), PrincipalAnswer::Principal(bob))), None);
        assert_eq!(
            lookup.keep(first, ("Cc3Cc3Cc".into(), PrincipalAnswer::Refused("No principal has it.".into()))),
            None
        );
        assert_eq!(shown("Cc3Cc3Cc"), Found::Principal(bob));
    }

    /// The start of an id in the address that names no one yet names a principal once one is made
    /// whose id it starts, which the page's own principals do not settle.
    #[test]
    fn a_name_is_asked_about_when_the_route_gives_it_and_a_refused_one_again_when_the_principals_change() {
        let owner = Owner::new();
        owner.set();
        let (route, principals) = (RwSignal::new(Some("Aa1Aa1Aa".to_string())), RwSignal::new(2));
        let lookup = Lookup::of(Memo::new(move |_| route.get()), Memo::new(move |_| principals.get()));
        let refused = || ("Aa1Aa1Aa".to_string(), PrincipalAnswer::Refused("No principal has it.".into()));
        let again = || Some("Aa1Aa1Aa".to_string());
        assert_eq!(lookup.due(None), again(), "the route has just given it");
        assert_eq!(lookup.keep(lookup.begin(), refused()), None);
        assert_eq!(lookup.due(Some("Aa1Aa1Aa")), None, "refused among the principals there are");
        principals.set(3);
        assert_eq!(lookup.due(Some("Aa1Aa1Aa")), again());
        // It is asked about again. The refusal stands meanwhile, and a second change asks nothing
        // beside the asking under way, which may have been answered before that change was made: so
        // its refusal has the name asked about once more.
        let asking = lookup.begin();
        principals.set(4);
        assert_eq!(lookup.due(Some("Aa1Aa1Aa")), None, "one is under way");
        assert_eq!(lookup.answered.get_untracked(), Some(refused()));
        assert_eq!(lookup.keep(asking, refused()), None);
        assert_eq!(lookup.due(Some("Aa1Aa1Aa")), again());
        assert_eq!(lookup.keep(lookup.begin(), refused()), None);
        assert_eq!(lookup.due(Some("Aa1Aa1Aa")), None);
        // Where the asking again fails, that shows in the refusal's place, and the name is asked about
        // at the return of the connection as any whose lookup failed.
        principals.set(5);
        let failed = ("Aa1Aa1Aa".to_string(), PrincipalAnswer::Failed("the daemon is away".into()));
        assert_eq!(lookup.keep(lookup.begin(), failed.clone()), None);
        assert_eq!(lookup.answered.get_untracked(), Some(failed));
        assert_eq!(lookup.came_back(), again());
        assert_eq!(lookup.keep(lookup.begin(), refused()), None);
        // The route goes on to a name the daemon has yet to answer for.
        principals.set(6);
        route.set(Some("Bb2Bb2Bb".into()));
        assert_eq!(lookup.due(Some("Aa1Aa1Aa")), Some("Bb2Bb2Bb".into()));
        assert_eq!(lookup.due(Some("Bb2Bb2Bb")), None, "the refusal is of the name the route has left");
        // No other answer is asked about again for a change of the principals: a failed lookup is
        // made again when the connection comes back.
        for answer in [
            PrincipalAnswer::Principal(EntityId::from_bytes([1; 32])),
            PrincipalAnswer::Failed("the daemon is away".into()),
        ] {
            answers(lookup, "Bb2Bb2Bb", answer.clone());
            principals.update(|principals| *principals += 1);
            assert_eq!(lookup.due(Some("Bb2Bb2Bb")), None, "{answer:?}");
        }
    }

    #[test]
    fn a_failed_lookup_is_not_the_daemons_refusal_of_the_name() {
        let alice = EntityId::from_bytes([1; 32]);
        assert_eq!(told("impl-alice", Ok(Some(alice))), PrincipalAnswer::Principal(alice));
        assert_eq!(told("nobody", Ok(None)), PrincipalAnswer::Refused("No principal has the handle `nobody`.".into()));
        let shared = Refused("2 principals of this project are named `impl`".into());
        assert_eq!(
            told("impl", Err(shared.into())),
            PrincipalAnswer::Refused("2 principals of this project are named `impl`.".into())
        );
        assert_eq!(
            told("impl-alice", Err(anyhow!("the daemon is away"))),
            PrincipalAnswer::Failed("The principal `impl-alice` could not be looked up: the daemon is away".into())
        );
    }

    /// A name whose lookup failed, as of a link followed while the daemon is away, says why until
    /// the connection comes back, and is then asked about again, once at each return. A name the
    /// daemon has answered for, a refused one too, is not, and neither is one the route has left.
    #[test]
    fn a_name_whose_lookup_failed_is_asked_about_again_once_at_each_return_of_the_connection() {
        let owner = Owner::new();
        owner.set();
        let route = RwSignal::new(Some("Aa1Aa1Aa".to_string()));
        let lookup = lookup_of(route);
        let shown = |name: &str| lookup.answered.with_untracked(|answered| found_for(name, None, answered.as_ref()));
        let fails =
            |name: &str| answers(lookup, name, PrincipalAnswer::Failed(format!("`{name}`: the daemon is away")));
        let why = |name: &str| Found::Refused(format!("`{name}`: the daemon is away"));
        assert_eq!(lookup.came_back(), None, "its first lookup is under way");
        for _ in 0..2 {
            fails("Aa1Aa1Aa");
            assert_eq!(shown("Aa1Aa1Aa"), why("Aa1Aa1Aa"));
            assert_eq!(lookup.came_back(), Some("Aa1Aa1Aa".into()));
            assert_eq!(shown("Aa1Aa1Aa"), Found::Waiting, "the page waits for the answer again");
            assert_eq!(lookup.came_back(), None, "it is under way: asked about once");
        }
        for answer in [
            PrincipalAnswer::Principal(EntityId::from_bytes([1; 32])),
            PrincipalAnswer::Refused("No principal has it.".into()),
        ] {
            answers(lookup, "Aa1Aa1Aa", answer.clone());
            assert_eq!(lookup.came_back(), None, "{answer:?}");
            assert_eq!(lookup.answered.get_untracked(), Some(("Aa1Aa1Aa".into(), answer)), "and it stays");
        }
        // The route gives another name, which has its own lookup, still under way.
        fails("Aa1Aa1Aa");
        route.set(Some("Bb2Bb2Bb".into()));
        assert_eq!(lookup.came_back(), None);
        route.set(None);
        assert_eq!(lookup.came_back(), None, "a route naming no one asks nothing");
        route.set(Some("Aa1Aa1Aa".into()));
        owner.cleanup();
        assert_eq!(lookup.came_back(), None, "the page is gone");
    }

    /// A lookup may be under way still as the daemon goes and comes back, and fail only then. That
    /// return found no failure, and the next may be long in coming, so the name is asked about again
    /// now, once.
    #[test]
    fn a_name_whose_lookup_was_under_way_as_the_connection_came_back_is_asked_about_again_when_it_fails() {
        let owner = Owner::new();
        owner.set();
        let route = RwSignal::new(Some("Aa1Aa1Aa".to_string()));
        let lookup = lookup_of(route);
        let failed = || ("Aa1Aa1Aa".to_string(), PrincipalAnswer::Failed("the daemon went away".into()));
        let before = lookup.begin();
        assert_eq!(lookup.came_back(), None, "it is under way");
        assert_eq!(lookup.keep(before, failed()), Some("Aa1Aa1Aa".into()));
        assert_eq!(lookup.answered.get_untracked(), None, "the page waits on");
        assert_eq!(lookup.keep(lookup.begin(), failed()), None, "an asking begun since the return");
        assert_eq!(lookup.answered.get_untracked(), Some(failed()));
        // What the daemon answers to one under way at a return is kept, and such a refusal stands
        // while the name is asked about again.
        let asking = lookup.begin();
        let refused = ("Aa1Aa1Aa".to_string(), PrincipalAnswer::Refused("No principal has it.".into()));
        assert_eq!(lookup.came_back(), Some("Aa1Aa1Aa".into()), "the failure before it");
        assert_eq!(lookup.keep(asking, refused.clone()), None);
        let asking = lookup.begin();
        assert_eq!(lookup.came_back(), None);
        assert_eq!(lookup.keep(asking, failed()), Some("Aa1Aa1Aa".into()));
        assert_eq!(lookup.answered.get_untracked(), Some(refused));
        // Nothing is asked of a name the route has left.
        let asking = lookup.begin();
        assert_eq!(lookup.came_back(), None);
        route.set(Some("Bb2Bb2Bb".into()));
        assert_eq!(lookup.keep(asking, failed()), None);
    }

    /// A lookup made while the connection is lost fails at once, so the failure stands until it is
    /// back.
    #[test]
    fn the_loss_of_the_connection_asks_nothing_again() {
        let owner = Owner::new();
        owner.set();
        let connection = Mut::new(true);
        let lookup = lookup_of(RwSignal::new(Some("Aa1Aa1Aa".into())));
        let _again = lookup.ask_again_on_return(&connection.read());
        let failed = PrincipalAnswer::Failed("the daemon is away".into());
        answers(lookup, "Aa1Aa1Aa", failed.clone());
        connection.set(false);
        assert_eq!(lookup.answered.get_untracked(), Some(("Aa1Aa1Aa".into(), failed)));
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
