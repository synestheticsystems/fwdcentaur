//! Back on a panel whose record an address names by an id it had before it was renumbered: the page
//! comes to the panel by that id, and by the present one once the daemon has said which that is.
//! [`Visit`] goes from address to address as the page does, so that what the trail is told of each
//! arrival is what the page's own listener makes of the addresses (`route::previous_after`).

use super::*;
use std::collections::HashMap;

/// The page as its address changes, without a browser: what the `hashchange` listener, the shell's
/// putting of present ids in the route (`app.rs`) and the pages ([`follow_page`]) do at each
/// change. Whether a panel fills the page is not followed.
struct Visit {
    trail: Trail,
    route: Route,
    previous: Option<Route>,
    shown: Shows,
    /// The present ids the daemon has answered with, by the former ones.
    answered: HashMap<EntityId, EntityId>,
    /// Whether the shell looks at a new route before the page's panel does: neither may count on an
    /// order between their effects.
    shell_first: bool,
}

impl Visit {
    /// Goes through `steps` from a page that opens at `address`, once for either order in which
    /// the shell and the page's panel look at a new route.
    fn in_either_order(address: Route, steps: impl Fn(Visit)) {
        for shell_first in [false, true] {
            let mut visit = Visit {
                trail: Trail::default(),
                route: address.clone(),
                previous: None,
                shown: Shows::Elsewhere,
                answered: HashMap::new(),
                shell_first,
            };
            visit.show();
            steps(visit);
        }
    }

    /// The address changes to that of `to`. A browser says nothing of an address the page has.
    fn go(&mut self, to: Route) {
        if to == self.route {
            return;
        }
        let was = std::mem::replace(&mut self.route, to);
        self.previous = route::previous_after(self.previous.take(), was, &self.route);
        self.show();
    }

    /// The daemon answers that the record of the id `former` has the id `present` now.
    fn answer(&mut self, former: u8, present: u8) {
        self.answered.insert(id(former), id(present));
        self.show();
    }

    /// The page keeps no answer for an id its route has not named for a while.
    fn forget_answers(&mut self) {
        self.answered.clear();
    }

    /// The person presses Back on the panel shown; answers the route the page is on then.
    fn back(&mut self) -> Route {
        let shown = self.shown.panel().expect("Back is on a panel");
        let list = if matches!(shown, Panel::Task(_)) { list() } else { decisions() };
        let to = self.trail.back(shown, list);
        self.go(to);
        self.route.clone()
    }

    fn show(&mut self) {
        let now = self.route.with_ids(|id| self.answered.get(&id).copied().unwrap_or(id));
        if !self.shell_first {
            self.tell_the_trail();
        }
        if now != self.route {
            self.trail.remember_renumbered(&self.route, &now);
        }
        if self.shell_first {
            self.tell_the_trail();
        }
        self.go(now);
    }

    /// Tells the trail of what the page shows, where that is not what it showed.
    fn tell_the_trail(&mut self) {
        let shows = match (Panel::of(&self.route), self.route.section()) {
            (Some(panel), _) => Shows::Panel(panel),
            (None, "tasks" | "decisions") => Shows::List,
            _ => Shows::Elsewhere,
        };
        if std::mem::replace(&mut self.shown, shows) == shows {
            return;
        }
        match shows {
            Shows::Panel(panel) => {
                self.trail.arrive(panel, self.previous.clone(), false);
            }
            Shows::List => self.trail.clear(),
            Shows::Elsewhere => {}
        }
    }
}

#[test]
fn a_panel_the_page_opens_at_by_a_former_id_has_the_list_behind_it() {
    // VS Code shows the page at task 1 by the id 11 it had before.
    Visit::in_either_order(at(task(11)), |mut visit| {
        visit.answer(11, 1);
        assert_eq!(visit.route, at(task(1)));
        assert_eq!(visit.trail.opened.len(), 1, "one task, one panel");
        assert_eq!(visit.back(), list(), "and not the task again");
    });
}

#[test]
fn a_panel_opened_by_a_former_id_from_another_leads_back_there_and_that_one_where_it_did() {
    // A from the list; then a task, and then a decision, by an id it had before, from A: with the
    // daemon's answer to come, and with it there already.
    let a = at(task(1));
    for (was, now, former, present) in [(task(12), task(2), 12, 2), (decision(14), decision(4), 14, 4)] {
        for answered_before in [false, true] {
            Visit::in_either_order(list(), |mut visit| {
                visit.go(a.clone());
                if answered_before {
                    visit.answer(former, present);
                }
                visit.go(at(was));
                visit.answer(former, present);
                assert_eq!(visit.route, at(now));
                assert_eq!(visit.back(), a, "{now:?}");
                assert_eq!(visit.back(), list(), "A's way back is kept");
            });
        }
    }
}

#[test]
fn a_panel_an_address_names_again_by_a_former_id_stays_one_with_its_own_way_back() {
    // Task 1 from the list, and decision 4 from task 1; an address then names the one shown by an
    // id it had before, with the daemon's answer to come, and with it there already.
    for answered_before in [false, true] {
        Visit::in_either_order(list(), |mut visit| {
            for (now, was, former, present) in [(task(1), task(11), 11, 1), (decision(4), decision(14), 14, 4)] {
                visit.go(at(now));
                if answered_before {
                    visit.answer(former, present);
                }
                visit.go(at(was));
                visit.answer(former, present);
                assert_eq!(visit.route, at(now));
            }
            assert_eq!(visit.back(), at(task(1)), "Back on the decision leaves it");
            assert_eq!(visit.back(), list(), "and Back on the task leaves the task");
            assert!(visit.trail.opened.is_empty());
        });
    }
}

#[test]
fn a_panel_stays_one_whichever_of_its_own_id_and_its_scopes_is_answered_for_first() {
    // The address names task 1 and scope 7 by the ids they had before, 11 and 17.
    let in_scope = |panel, scope| at(panel).with_scope(ScopeChoice::Scope(id(scope)));
    for answers in [[(11, 1), (17, 7)], [(17, 7), (11, 1)]] {
        Visit::in_either_order(Route::inbox(), |mut visit| {
            visit.go(in_scope(task(11), 17));
            for (former, present) in answers {
                visit.answer(former, present);
            }
            assert_eq!(visit.route, in_scope(task(1), 7));
            assert_eq!(visit.trail.opened.len(), 1, "one task, one panel");
            assert_eq!(visit.back(), Route::inbox());
        });
    }
}

#[test]
fn a_panel_opened_from_another_page_after_its_former_id_was_left_unanswered_goes_back_to_that_page() {
    Visit::in_either_order(at(task(11)), |mut visit| {
        visit.answer(11, 1);
        visit.go(list());
        // Task 1 comes by its former id again, and the person goes to the Inbox before the daemon
        // answers, and opens the task from a card there.
        visit.forget_answers();
        visit.go(at(task(11)));
        visit.go(Route::inbox());
        visit.go(at(task(1)));
        assert_eq!(visit.back(), Route::inbox());
    });
}

#[test]
fn a_task_opened_from_another_has_its_own_panel_though_one_of_them_came_by_a_former_id_before() {
    // The panel beneath the one Back leaves, as the trail holds it: opened from the Inbox, not from
    // the list that Back falls back to, with the list given its place back since.
    let beneath = |panel| [Opened { panel, from: Some(Route::inbox()), full: false, chosen: true }];
    Visit::in_either_order(at(task(11)), |mut visit| {
        visit.answer(11, 1);
        // Task 1 opened from task 2 later, by its present id.
        visit.go(Route::inbox());
        visit.go(at(task(2)));
        visit.trail.fill(task(2), false);
        visit.go(at(task(1)));
        assert_eq!(visit.back(), at(task(2)));
        assert_eq!(visit.trail.opened, beneath(task(2)));
        assert_eq!(visit.back(), Route::inbox());
        // Task 2 opened from task 1, which came by its former id again.
        visit.forget_answers();
        visit.go(at(task(11)));
        visit.trail.fill(task(11), false);
        visit.go(at(task(2)));
        assert_eq!(visit.back(), at(task(11)));
        assert_eq!(visit.trail.opened, beneath(task(11)));
        assert_eq!(visit.back(), Route::inbox());
    });
}

#[test]
fn a_decision_without_back_has_none_under_its_former_id_or_its_present_one() {
    // The Decisions page's own list opens it.
    Visit::in_either_order(decisions(), |mut visit| {
        visit.go(at(decision(14)));
        assert!(!visit.trail.holds(decision(14)));
        visit.answer(14, 4);
        assert_eq!(visit.route, at(decision(4)));
        assert!(!visit.trail.holds(decision(4)));
    });
}

#[test]
fn a_panel_fills_the_page_under_its_present_id_as_the_person_left_it_under_the_former_one() {
    // The person gives the list its place back before the daemon answers which task that is.
    let (was, now) = (task(11), task(1));
    let mut trail = Trail::default();
    assert!(trail.arrive(was, None, false));
    trail.fill(was, false);
    trail.remember_renumbered(&at(was), &at(now));
    assert!(!trail.arrive(now, Some(at(was)), true), "whatever the page's size");
    // An address names the task by its former id again, which opens it filling the page until the
    // daemon answers: it is the panel that was there, which the list was beside.
    assert!(trail.arrive(was, Some(at(now)), false));
    assert!(!trail.arrive(now, Some(at(was)), true), "the panel that was there comes back as it was");
}

/// An address names the panel shown by its former id, and before the daemon answers which record that
/// is, the person gives the list its place back, or has the panel fill the page after all: the panel
/// that was there stays, and is as they made it.
#[test]
fn a_panel_named_again_by_its_former_id_is_left_as_the_person_makes_it_before_the_answer() {
    // Whether the panel filled the page before, what the person made it do under its former id, and
    // whether it fills the page from then on.
    let cases: [(bool, &[bool], bool); 5] = [
        (true, &[], true),
        (false, &[], false),
        (true, &[false], false),
        (true, &[false, true], true),
        (false, &[false, true], true),
    ];
    for (was, now) in [(task(11), task(1)), (decision(14), decision(4))] {
        for (before, made, left) in cases {
            let mut trail = Trail::default();
            trail.arrive(now, Some(Route::inbox()), false);
            trail.fill(now, before);
            let opened = trail.arrive(was, Some(at(now)), before);
            for full in [&[opened], made].concat() {
                trail.fill(was, full);
            }
            trail.remember_renumbered(&at(was), &at(now));
            let case = format!("{now:?}, filling the page: {before}, then {made:?}");
            assert_eq!(trail.arrive(now, Some(at(was)), opened), left, "{case}");
            assert_eq!(trail.opened.len(), 1, "{case}: one record, one panel");
        }
    }
}

#[test]
fn a_scope_brought_to_its_present_id_leaves_the_panels_two_ids_remembered() {
    // The route is replaced for the scope alone before the panel has arrived by its present id.
    let (was, now) = (task(11), task(1));
    let in_scope = |panel, scope| at(panel).with_scope(ScopeChoice::Scope(id(scope)));
    let mut trail = Trail::default();
    trail.arrive(was, None, false);
    trail.remember_renumbered(&in_scope(was, 17), &in_scope(now, 17));
    trail.remember_renumbered(&in_scope(now, 17), &in_scope(now, 7));
    trail.arrive(now, Some(in_scope(was, 17)), true);
    assert_eq!(trail.opened.len(), 1, "one task, one panel");
}
