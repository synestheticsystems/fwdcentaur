//! The lookup of the name a route gives for whose page to show: when the daemon is asked about it,
//! and which of its answers the page keeps. What the page makes of an answer beside its own list of
//! principals is the parent's (`whose::found_for`).

use crate::session::graph;
use ankurah::signals::{Subscribe, SubscriptionGuard};
use ankurah::EntityId;
use fwd_core::naming;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// What the page has of the daemon on a name a route gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PrincipalAnswer {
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
pub(super) type Answered = (String, PrincipalAnswer);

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
pub(super) struct Lookup {
    /// The name the route gives now.
    named: Memo<Option<String>>,
    /// How many principals the page's list holds now.
    principals: Memo<usize>,
    latest: StoredValue<Asking>,
    /// What the daemon last answered for a name the route gave at that moment ([`Lookup::keep`]).
    pub(super) answered: RwSignal<Option<Answered>>,
}

impl Lookup {
    pub(super) fn of(named: Memo<Option<String>>, principals: Memo<usize>) -> Lookup {
        Lookup { named, principals, latest: StoredValue::new(Asking::default()), answered: RwSignal::new(None) }
    }

    /// Asks the daemon about `handle`, and keeps what it answers.
    pub(super) fn ask(self, handle: String) {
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

    /// Hands `ask` the name to ask the daemon about now, where there is one ([`Lookup::due`]), and
    /// gives the name the route gives: what an effect does at each run, `before` being what its last
    /// run gave, and none at its first.
    pub(super) fn ask_when_due(self, before: Option<Option<String>>, ask: impl FnOnce(String)) -> Option<String> {
        if let Some(handle) = self.due(before.flatten().as_deref()) {
            ask(handle);
        }
        self.named.get()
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
        let refused_before_the_list_changed = refused && !latest.under_way && latest.principals != principals;
        (before != Some(handle.as_str()) || refused_before_the_list_changed).then_some(handle)
    }

    /// Asks again about a name whose lookup failed each time the connection to the daemon comes
    /// back ([`Lookup::came_back`]), for as long as the guard is kept. `connected` says whether the
    /// connection is up (`store::connected`).
    pub(super) fn ask_again_on_return(self, connected: &impl Subscribe<bool>) -> SubscriptionGuard {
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

#[cfg(test)]
mod tests {
    use super::{told, Lookup, PrincipalAnswer};
    use crate::whose::{found_for, Found};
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

    /// What the page does with the name the route gives, as it does it: each run is told what the last
    /// one gave, and one runs where the route's name or the list of principals changes, or the daemon
    /// answers.
    #[test]
    fn the_daemon_is_asked_about_each_name_the_route_comes_to_give_and_not_at_every_run() {
        let owner = Owner::new();
        owner.set();
        let (route, principals) = (RwSignal::new(None::<String>), RwSignal::new(2));
        let lookup = Lookup::of(Memo::new(move |_| route.get()), Memo::new(move |_| principals.get()));
        let asked = StoredValue::new(Vec::<String>::new());
        // A memo stands in for the page's effect, which only a browser runs.
        let runs = Memo::new(move |before: Option<&Option<String>>| {
            lookup.ask_when_due(before.cloned(), |handle| asked.update_value(|asked| asked.push(handle)))
        });
        let asked_now = || {
            runs.get();
            asked.try_update_value(std::mem::take).unwrap()
        };
        let nothing = Vec::<String>::new();
        assert_eq!(asked_now(), nothing, "the route gives no name");
        route.set(Some("Aa1Aa1Aa".into()));
        assert_eq!(asked_now(), ["Aa1Aa1Aa"]);
        principals.set(3);
        assert_eq!(asked_now(), nothing, "it runs again, and the route gives the name it gave");
        route.set(Some("Bb2Bb2Bb".into()));
        assert_eq!(asked_now(), ["Bb2Bb2Bb"]);
        // The daemon refuses the name, and is asked about it again once the principals have changed.
        answers(lookup, "Bb2Bb2Bb", PrincipalAnswer::Refused("No principal has it.".into()));
        assert_eq!(asked_now(), nothing);
        principals.set(4);
        assert_eq!(asked_now(), ["Bb2Bb2Bb"]);
        // This time it answers with a principal. The route then gives no name, and gives that one again,
        // which is asked about as any the route comes to give: no refusal is left to have it asked about.
        answers(lookup, "Bb2Bb2Bb", PrincipalAnswer::Principal(EntityId::from_bytes([1; 32])));
        assert_eq!(asked_now(), nothing);
        route.set(None);
        assert_eq!(asked_now(), nothing);
        route.set(Some("Bb2Bb2Bb".into()));
        assert_eq!(asked_now(), ["Bb2Bb2Bb"]);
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
}
