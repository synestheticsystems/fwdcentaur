//! A task's assignee on its panel, as one control, so that the panel names the assignee once
//! (Daniel, 2026-10-03, of the assignee's lozenge and the picker after it, which named the
//! assignee again: "this part of the task UI seems a bit weird: ASSIGNEE ( dnorman ) assign [
//! dnorman v ] surely we can do better"; task iJBOfKqF): the assignee's lozenge with a button after
//! it that unassigns the task, or, while nobody is assigned, "+ assign", which opens a box offering
//! the project's people and agents as a name is typed. The box offers them as the page's pickers
//! list them (`store::principal_groups`: those that belong to the project, by heading and then by
//! name, a name that several share with the scopes each one's work is in: docs/DECISIONS.md, D106
//! and D107), in the browser's list for a text box, as a task's labels box offers labels
//! (`labels.rs`); Enter, or leaving the box, assigns the one chosen or the one whose name or start
//! of an id is typed ([`assign_to`]), and Escape closes it. Unassigning tells no one, as `fwd task
//! unassign` does. Assigning tells the new assignee unless they made the move
//! (docs/design/agents-and-inbox.md, rule 7), as `fwd task assign` does; but where that command sets
//! them over whoever has the task, the box is refused when someone has it whom the page had not
//! shown yet ([`AssigneeChange::AssignIfUnassigned`]). Until 2026-10-03 the panel showed the label
//! "assignee", the assignee's lozenge or "unassigned", and a select of every principal headed
//! "assign", with "no one" first, which showed the assignee again.
//!
//! An id a principal had before it was renumbered counts as its id. The page holds no collection
//! of those, so before the box reads a name that no principal has and that may be an id, it asks
//! the daemon for the project's former ids that start with it
//! (`store::former_ids_for_principal_named`). What becomes of the answer when the box, or whom the
//! page acts as, has changed meanwhile is `name_box.rs`'s, and so is what becomes of the name when
//! the write that assigns the task fails; what becomes of the answer when someone is assigned
//! meanwhile is [`Assigning`]'s.
//!
//! What the control shows and whom the box assigns are worked out as data and tested natively, and
//! so is that a write which leaves the assignee as it is draws nothing again ([`drawn`]).

use crate::fmt::FieldGroup;
use crate::name_box::{NameBox, NamedMove, SharedByTask, Taken, TaskChanges};
use crate::referents::{Mode, Models};
use crate::session::{self, graph};
use crate::thread::Model;
use crate::{fmt, keys, labels, modes, store};
use ankurah::EntityId;
use fwd_core::naming;
use fwd_core::ops::{self, AssigneeChange};
use leptos::prelude::*;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use wasm_bindgen_futures::spawn_local;

/// What the control shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shows {
    /// The assignee's lozenge, and the button after it that unassigns the task.
    Assignee(EntityId),
    /// "+ assign", which opens the box.
    Assign,
    /// The box that assigns the task.
    Box,
    /// The assignee of a task of another project, the lozenge and no more, if it has one: the core
    /// refuses to change it from this page.
    Alone(Option<EntityId>),
}

/// What the control shows for a task assigned to `assignee`, which the page may change
/// (`may_change`) or not, the box being `open` or not: the assignee whenever there is one, since a new
/// assignee closes the box.
fn shows(may_change: bool, assignee: Option<EntityId>, open: bool) -> Shows {
    if !may_change {
        return Shows::Alone(assignee);
    }
    match (assignee, open) {
        (Some(assignee), _) => Shows::Assignee(assignee),
        (None, false) => Shows::Assign,
        (None, true) => Shows::Box,
    }
}

/// The principal the text in the box assigns the task to when Enter is pressed or the box is left:
/// the one whose option reads exactly so (`offered`, each principal the box offers with what its
/// option says, which choosing it writes in the box), else the one the text names as a typed name
/// does (`named`, by `fwd_core::naming::resolve`: a name with or without its `@`, a whole id, or
/// the start of one); none while the box is blank, which closes it. A name that names no one is
/// refused as the command line refuses it, and `named` refuses a name several principals share,
/// listing them.
fn assign_to(
    text: &str,
    offered: &[(EntityId, String)],
    named: impl Fn(&str) -> Result<Option<EntityId>, String>,
) -> Result<Option<EntityId>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if let Some((id, _)) = offered.iter().find(|(_, option)| option == text) {
        return Ok(Some(*id));
    }
    match named(text)? {
        Some(id) => Ok(Some(id)),
        None => Err(format!("no principal of this project is named `{}`", naming::bare(text))),
    }
}

/// What the control shows, as a memo of whether the page may change the task, of the task's assignee
/// and of whether the box is open, so that the control is drawn again only when what it shows changes
/// ([`drawn`]).
fn showing(may_change: Signal<bool>, assignee: Memo<Option<EntityId>>, name_box: NameBox) -> Memo<Shows> {
    Memo::new(move |_| shows(may_change.get(), assignee.get(), name_box.is_open()))
}

/// What the control's elements read and do, besides what it shows.
#[derive(Clone, Copy)]
struct Moves {
    /// The box, open in place of "+ assign", and why its name or the last move was refused.
    name_box: NameBox,
    /// The box's element, which takes the focus as it opens.
    field: NodeRef<leptos::html::Input>,
    /// Assigns the task to no one.
    unassign: Callback<()>,
    /// Assigns the task to whom the box names, or closes it when it is blank ([`assign_to`]).
    take: Callback<()>,
}

/// The control as `showing` says, `list` being the element id of the list the box offers. Drawing
/// it reads nothing but `showing`: the lozenge reads the assignee's name inside itself, and the
/// unassign button's label inside its attribute, each updating in place. So a write that leaves the
/// task's assignee as it is, such as the stamp every write puts on its writer's principal
/// (`fwd_core::dormancy::wrote`), draws nothing again, and the keyboard's focus stays on the
/// button and an open preview of the lozenge stays open.
fn drawn(showing: Memo<Shows>, moves: Moves, list: String) -> impl Fn() -> AnyView + Send + Sync + 'static {
    let Moves { name_box, field, unassign, take } = moves;
    let lozenge = |person| modes::draw(Mode::Full, Mode::Lozenge, person, &Models::one(Model::Principal));
    move || match showing.get() {
        Shows::Alone(assignee) => assignee.map(lozenge).into_any(),
        Shows::Assignee(person) => view! {
            <span class="picked">
                {lozenge(person)}
                <button class="btn subtle tiny" title="Unassign the task"
                    aria-label=move || format!("unassign {}", store::handle_of(person))
                    on:click=move |_| unassign.run(())>"×"</button>
            </span>
        }
        .into_any(),
        Shows::Assign => view! {
            <button class="btn subtle tiny" title="Assign the task to someone" on:click=move |_| name_box.open()>
                "+ assign"
            </button>
        }
        .into_any(),
        Shows::Box => view! {
            <input type="text" node_ref=field list=list.clone() aria-label="assign the task to"
                placeholder="a name, or the start of an id"
                prop:value=move || name_box.typed()
                on:input=move |ev| name_box.type_in(event_target_value(&ev))
                on:keydown=move |ev| {
                    if keys::is_send(&ev) {
                        ev.prevent_default();
                        take.run(());
                    } else if ev.key() == "Escape" {
                        // Used here, so the panel leaves the key alone (`keys.rs`).
                        ev.prevent_default();
                        name_box.dismiss();
                    }
                }
                on:change=move |_| take.run(())
                on:blur=move |_| {
                    if name_box.is_blank() {
                        name_box.dismiss();
                    }
                }/>
        }
        .into_any(),
    }
}

/// The changes of each task's assignee that its boxes know of, across the panels the task is shown on:
/// a name taken in one of them, an assignee set elsewhere whom one of them shows as it opens or later,
/// or an assignee taken away.
static CHANGES: TaskChanges = TaskChanges::new();

/// The assignee of `task`, as the page holds the task.
fn assignee_of(task: EntityId) -> Option<EntityId> {
    store::task(task).and_then(|(t, _)| ops::assignee_of(&t).ok().flatten())
}

/// The assignments that this page makes, of each task, across the panels the task is shown on.
static OWN_ASSIGNMENTS: SharedByTask<OwnAssignments> = SharedByTask::new();

/// The assignments of one task that this page makes, those that the daemon may have made among them. By
/// them its panels tell one of these, which shows only once it is written and may show after the person
/// has named someone else, from one made elsewhere.
#[derive(Default)]
struct OwnAssignments(Mutex<Vec<OwnAssignment>>);

struct OwnAssignment {
    assignee: EntityId,
    /// Whether the task shows it by now unless something was set over it: a panel was shown it, or its
    /// write was made, of which a panel may be told only after that. One whose write is under way or
    /// unconfirmed may still come to show.
    settled: bool,
}

impl OwnAssignments {
    fn begins(&self, assignee: EntityId) {
        self.held().push(OwnAssignment { assignee, settled: false });
    }

    /// The write of `assignee` ended as `written` says: they are assigned, or it failed and they are not.
    /// One that the connection's drop left unconfirmed is neither: the daemon may have assigned them, and
    /// the page be told so only once it is connected again, so the assignment stays the page's own.
    fn ends(&self, assignee: EntityId, written: &anyhow::Result<()>) {
        let mut own = self.held();
        let Some(at) = own.iter().position(|own| own.assignee == assignee && !own.settled) else { return };
        match written {
            Ok(()) => own[at].settled = true,
            Err(why) if session::left_unconfirmed(why) => {}
            Err(_) => {
                own.remove(at);
            }
        }
    }

    /// Whom this page assigned the task to, or may have, the earliest first.
    fn assignees(&self) -> Vec<EntityId> {
        self.held().iter().map(|own| own.assignee).collect()
    }

    /// Whether this page assigned the task to `assignee`, or may have.
    fn has(&self, assignee: EntityId) -> bool {
        self.held().iter().any(|own| own.assignee == assignee)
    }

    /// The task shows `assignee`, so whatever else it showed or was written is over: the same person
    /// assigned again later is assigned elsewhere.
    fn shown(&self, assignee: Option<EntityId>) {
        self.held().retain_mut(|own| {
            let shows = Some(own.assignee) == assignee;
            own.settled |= shows;
            shows || !own.settled
        });
    }

    fn held(&self) -> MutexGuard<'_, Vec<OwnAssignment>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whom the box assigns the task to, and the name typed in it that names them.
struct Chosen {
    assignee: EntityId,
    name: String,
}

/// The control's box, and what the task's assignee and the control's own moves do to it.
#[derive(Clone)]
struct Assigning {
    name_box: NameBox,
    own: Arc<OwnAssignments>,
}

impl Assigning {
    /// On a panel of `task`, which shares with the task's other panels its changes, in `changes`, and
    /// the assignments of it that this page makes, in `own`.
    fn of_task(task: EntityId, changes: &TaskChanges, own: &SharedByTask<OwnAssignments>) -> Assigning {
        Assigning { name_box: NameBox::of_task(task, changes), own: own.of(task) }
    }

    /// Tells the control of the `assignee` the panel opens on, and of each one it shows after
    /// ([`Assigning::saw`]).
    fn watches(&self, assignee: Memo<Option<EntityId>>) {
        let assigning = self.clone();
        Effect::watch(move || assignee.get(), move |now, before, _| assigning.saw(*now, before.copied()), true);
    }

    /// The panel shows `assignee`, after what it showed `before`, or as it opens where that is none. A
    /// change made elsewhere closes the box, and so does such an assignee the panel opens on: they were
    /// assigned since any name still waiting for its answer was taken, and that name is not to be set
    /// over them, nor once they are taken away. An assignee this page set closes the box too, but was
    /// named before any such name, which still stands. A panel that opens on nobody leaves such a name
    /// to be answered.
    fn saw(&self, assignee: Option<EntityId>, before: Option<Option<EntityId>>) {
        self.own.shown(assignee);
        if assignee.is_some_and(|assignee| self.own.has(assignee)) {
            self.name_box.close_for_own_move();
        } else if assignee.is_some() || before.is_some() {
            self.name_box.close();
        }
    }

    /// Makes the control's move, which assigns the task to whom `chosen`, taken from the box, names, or to
    /// no one, by `write`, which is given what to write. Whomever this page assigned itself was named
    /// before `chosen`, who takes their place. A person who takes the assignee away leaves behind every
    /// name taken before that, and at once, since the panel may be gone before the task shows it.
    fn moves<W: Future<Output = anyhow::Result<()>> + 'static>(
        &self,
        chosen: Option<Chosen>,
        write: impl FnOnce(AssigneeChange) -> W,
    ) -> impl Future<Output = ()> + 'static {
        let write = write(match &chosen {
            Some(Chosen { assignee, .. }) => {
                let or_assigned_to = self.own.assignees();
                self.own.begins(*assignee);
                AssigneeChange::AssignIfUnassigned { assignee: *assignee, or_assigned_to }
            }
            None => {
                self.name_box.close();
                AssigneeChange::Unassign
            }
        });
        let Assigning { name_box, own } = self.clone();
        async move {
            let written = write.await;
            let name = chosen.map(|Chosen { assignee, name }| {
                own.ends(assignee, &written);
                name
            });
            name_box.moved(name, written.map_err(|e| e.to_string()));
        }
    }

    /// The assignment that the daemon's answer for the name `taken` from the box comes to
    /// ([`NameBox::answered`]): none where the task has an `assignee` by now whom this page did not set.
    /// The box assigns a task that nobody is assigned, so they were assigned since, by a person or an
    /// agent anywhere, and the panel whose box a new assignee closes may be gone. One this page set was
    /// named before, and the later name is set over them.
    #[must_use = "the move is the caller's to make"]
    fn assignment(
        &self,
        taken: Taken,
        named: Result<Option<EntityId>, String>,
        assignee: Option<EntityId>,
    ) -> Option<NamedMove> {
        match assignee {
            Some(assignee) if !self.own.has(assignee) => None,
            _ => self.name_box.answered(taken, named),
        }
    }
}

/// The assignee control on `task`'s panel, beside the words "assignee", and after it why a name was
/// refused or a move failed, and each name whose move failed. Where the page may not change the task
/// (`may_change`), its assignee alone, and nothing for a task that has none.
#[component]
pub fn TaskAssignee(task: EntityId, #[prop(into)] may_change: Signal<bool>) -> impl IntoView {
    let assignee = Memo::new(move |_| assignee_of(task));
    let assigning = Assigning::of_task(task, &CHANGES, &OWN_ASSIGNMENTS);
    assigning.watches(assignee);
    let name_box = assigning.name_box;
    // Assigns the task to the principal given, or to no one, as `me`.
    let assign_as = move |assigning: &Assigning, me: EntityId, chosen: Option<Chosen>| {
        spawn_local(assigning.moves(chosen, move |change| async move {
            session::while_writing(ops::change_assignee(&graph(), me, task, change)).await?;
            session::wrote(me);
            Ok(())
        }));
    };
    let unassigning = assigning.clone();
    let unassign = Callback::new(move |()| {
        if let Some(me) = session::me() {
            assign_as(&unassigning, me, None);
        }
    });
    // The principals the box offers, each with what its option says, in the pickers' order: drawn
    // again only when they change, and not at every write that stamps its writer's principal
    // (`fwd_core::dormancy::wrote`).
    let offered =
        Memo::new(move |_| store::principal_groups(None).into_iter().flat_map(|g| g.members).collect::<Vec<_>>());
    let take = Callback::new(move |()| {
        // Whoever the page acts as now makes the move, and the box is taken as it stands now,
        // whatever happens to either while the daemon is asked.
        let Some(me) = session::me() else { return };
        let (taken, offered, assigning) = (name_box.take(me), offered.get_untracked(), assigning.clone());
        spawn_local(async move {
            let named = match store::former_ids_for_principal_named(taken.text()).await {
                Ok(former) => {
                    let named = |name: &str| store::principal_named(name, &former).map(|p| p.map(|p| p.id()));
                    assign_to(taken.text(), &offered, named)
                }
                Err(e) => Err(format!("`{}` could not be looked up: {e}", naming::bare(taken.text()))),
            };
            let named_move = assigning.assignment(taken, named, untrack(|| assignee_of(task)));
            if let Some(NamedMove { by, record, name }) = named_move {
                assign_as(&assigning, by, Some(Chosen { assignee: record, name }));
            }
        });
    });
    // The box takes the focus as it opens.
    let field = NodeRef::<leptos::html::Input>::new();
    Effect::new(move |_| {
        if let Some(field) = field.get() {
            let _ = field.focus();
        }
    });
    let list = format!("assignees-for-{}", fmt::short(task));
    let moves = Moves { name_box, field, unassign, take };
    let showing = showing(may_change, assignee, name_box);
    let left_out = Signal::derive(move || showing.get() == Shows::Alone(None));
    let shown = drawn(showing, moves, list.clone());
    view! {
        <FieldGroup label="assignee" left_out=left_out>
            {shown}
            {labels::datalist(list, move || offered.get().into_iter().map(|(_, option)| option).collect())}
            {move || name_box.failures().into_iter().map(|why| view! { <span class="error">{why}</span> }).collect_view()}
            {name_box.unsent_names()}
        </FieldGroup>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use any_spawner::Executor;
    use anyhow::anyhow;
    use futures::channel::oneshot;
    use futures::executor::block_on;
    use fwd_core::project_graph::ProjectGraphError;
    use std::future::pending;

    /// Whom the page acts as when a name is taken.
    const ME: u8 = 1;

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// Whom a name taken from the box assigns the task to.
    fn chosen(assignee: EntityId) -> Option<Chosen> {
        Some(Chosen { assignee, name: "docs".into() })
    }

    /// The move that the name [`takes`] types comes to where it names `record`.
    fn named_move(record: EntityId) -> Option<NamedMove> {
        Some(NamedMove { by: id(ME), record, name: "docs".into() })
    }

    #[test]
    fn the_assignee_shows_once_as_a_lozenge_that_unassigns_else_assign_opens_the_box() {
        let person = id(1);
        // Assigned: the lozenge and the button that unassigns, whatever the box was.
        assert_eq!(shows(true, Some(person), false), Shows::Assignee(person));
        assert_eq!(shows(true, Some(person), true), Shows::Assignee(person));
        // Nobody assigned: "+ assign", which opens the box.
        assert_eq!(shows(true, None, false), Shows::Assign);
        assert_eq!(shows(true, None, true), Shows::Box);
    }

    /// A person types the start of an id and leaves the panel, and before the daemon has answered
    /// someone else assigns the task: nothing on the page saw it, and their choice, the later one,
    /// stands.
    #[test]
    fn a_name_answered_once_someone_is_assigned_is_not_set_over_them() {
        for (assignee, moves) in [(Some(id(2)), None), (None, named_move(id(3)))] {
            let panel = Owner::new();
            let (assigning, taken) = panel.with(|| {
                let assigning = Assigning { name_box: NameBox::new(), own: Arc::default() };
                let taken = takes(&assigning);
                (assigning, taken)
            });
            panel.cleanup();
            assert_eq!(assigning.assignment(taken, Ok(Some(id(3))), assignee), moves, "assigned by now: {assignee:?}");
        }
    }

    /// What the panels of the page's tasks share.
    struct Shared {
        changes: TaskChanges,
        own: SharedByTask<OwnAssignments>,
    }

    impl Shared {
        fn new() -> Shared {
            Shared { changes: TaskChanges::new(), own: SharedByTask::new() }
        }

        /// What `does` gives on a panel of the task, which is gone once it has run.
        fn on_a_panel<R>(&self, does: impl FnOnce(&Assigning) -> R) -> (Assigning, R) {
            let panel = Owner::new();
            let done = panel.with(|| {
                let assigning = Assigning::of_task(id(5), &self.changes, &self.own);
                let done = does(&assigning);
                (assigning, done)
            });
            panel.cleanup();
            done
        }
    }

    /// The panel opens on `assignee` and is drawn, by when the control's watcher has run.
    fn opens_on(assigning: &Assigning, assignee: Option<EntityId>) {
        drawn_with(assigning, Memo::new(move |_| assignee));
    }

    /// The panel is drawn with `assignee`, which it watches from then on: once that changes,
    /// `Executor::poll_local` runs the control's watcher again.
    fn drawn_with(assigning: &Assigning, assignee: Memo<Option<EntityId>>) {
        // One executor serves all the tests of the process, so another may have set it already.
        let _ = Executor::init_futures_executor();
        assigning.watches(assignee);
        Executor::poll_local();
    }

    /// Types a name in the box and takes it, as [`ME`].
    fn takes(assigning: &Assigning) -> Taken {
        assigning.name_box.open();
        assigning.name_box.type_in("docs".into());
        assigning.name_box.take(id(ME))
    }

    /// A person types the start of an id and leaves the panel, someone else is assigned, and by the time
    /// the daemon answers nobody is any more. The name does not come back over a later assignment that a
    /// panel saw, nor over the person's own unassignment. Coming back while nobody is assigned changes
    /// nothing, and the name still assigns the task.
    #[test]
    fn a_name_answered_once_the_assignee_after_it_was_taken_away_assigns_nobody() {
        type Does = fn(&Assigning);
        let there: [(&str, Does, bool); 3] = [
            ("comes back to someone assigned, and leaves", |a| opens_on(a, Some(id(2))), false),
            ("unassigns the task, and leaves before that shows", |a| drop(a.moves(None, |_| pending())), false),
            ("comes back to nobody assigned", |a| opens_on(a, None), true),
        ];
        for (what, does, still_moves) in there {
            let shared = Shared::new();
            let (left, taken) = shared.on_a_panel(takes);
            shared.on_a_panel(does);
            let moves = still_moves.then(|| named_move(id(3))).flatten();
            assert_eq!(left.assignment(taken, Ok(Some(id(3))), None), moves, "the person {what}");
        }
    }

    /// The person names Alice, whose write is under way and does not show yet, and then the start of
    /// Bob's id, which the daemon is asked about. Alice shows, before her write ends or once it has, in
    /// a panel that is there or in none. She was named first, so Bob is assigned.
    #[test]
    fn a_name_taken_while_the_pages_own_earlier_assignment_is_written_is_set_over_it() {
        let (alice, bob) = (id(2), id(3));
        for (written_first, panel_there) in [(false, true), (true, true), (false, false), (true, false)] {
            let panel = Owner::new();
            let assigning = panel.with(|| Assigning { name_box: NameBox::new(), own: Arc::default() });
            let (ends, ended) = oneshot::channel();
            let write = assigning.moves(chosen(alice), |_| async { ended.await.unwrap() });
            let taken = takes(&assigning);
            if written_first {
                ends.send(Ok(())).unwrap();
                block_on(write);
            }
            if panel_there {
                assigning.saw(Some(alice), Some(None));
                assert!(!assigning.name_box.is_open(), "her lozenge takes the box's place");
            } else {
                panel.cleanup();
            }
            assert_eq!(
                assigning.assignment(taken, Ok(Some(bob)), Some(alice)),
                named_move(bob),
                "her write had ended as she showed: {written_first}, the panel was there: {panel_there}"
            );
        }
    }

    /// The box assigns a task that nobody is assigned, so its write says so, and is refused where someone
    /// was assigned whom the page has not shown yet. An assignee this page set, whose write is under way
    /// or done, is no such one: named before, they give way. One whose write was refused, or who was taken
    /// off since, is not the page's any more.
    #[test]
    fn the_box_writes_an_assignment_of_an_unassigned_task_or_of_one_the_page_assigned() {
        let (alice, bob) = (id(2), id(3));
        type Does = fn(&Assigning, EntityId);
        let before: [(&str, Does, Vec<EntityId>); 5] = [
            ("nothing", |_, _| (), vec![]),
            (
                "assigns Alice, which is not written yet",
                |a, alice| drop(a.moves(chosen(alice), |_| pending())),
                vec![alice],
            ),
            ("assigns Alice", |a, alice| block_on(a.moves(chosen(alice), |_| async { Ok(()) })), vec![alice]),
            (
                "assigns Alice, which is refused",
                |a, alice| block_on(a.moves(chosen(alice), |_| async { Err(anyhow!("the daemon is away")) })),
                vec![],
            ),
            (
                "assigns Alice, who is taken off again",
                |a, alice| {
                    block_on(a.moves(chosen(alice), |_| async { Ok(()) }));
                    a.saw(Some(alice), Some(None));
                    a.saw(None, Some(Some(alice)));
                },
                vec![],
            ),
        ];
        for (what, does, or_assigned_to) in before {
            let owner = Owner::new();
            owner.set();
            let assigning = Assigning { name_box: NameBox::new(), own: Arc::default() };
            does(&assigning, alice);
            let mut written = None;
            drop(assigning.moves(chosen(bob), |write| {
                written = Some(write);
                pending()
            }));
            assert_eq!(
                written,
                Some(AssigneeChange::AssignIfUnassigned { assignee: bob, or_assigned_to }),
                "the page before: {what}"
            );
            drop(assigning.moves(None, |write| {
                written = Some(write);
                pending()
            }));
            assert_eq!(written, Some(AssigneeChange::Unassign), "the page before: {what}");
        }
    }

    /// The person names Alice, whose write is under way, and leaves the panel. Opened again, it shows
    /// nobody yet, and then Alice: this page set her, whichever of its panels it was, so the start of
    /// Bob's id is a later choice, taken in the first panel before it was left or in the second.
    #[test]
    fn the_pages_own_assignment_is_known_as_such_on_a_later_panel_of_the_task() {
        let (alice, bob) = (id(2), id(3));
        for taken_in_the_first in [true, false] {
            let shared = Shared::new();
            let (first, (write, mut taken)) = shared.on_a_panel(|panel| {
                let write = panel.moves(chosen(alice), |_| async { Ok(()) });
                (write, taken_in_the_first.then(|| takes(panel)))
            });
            let (second, ()) = shared.on_a_panel(|panel| {
                panel.saw(None, None);
                if !taken_in_the_first {
                    taken = Some(takes(panel));
                }
                block_on(write);
                panel.saw(Some(alice), Some(None));
            });
            let taker = if taken_in_the_first { first } else { second };
            assert_eq!(
                taker.assignment(taken.unwrap(), Ok(Some(bob)), Some(alice)),
                named_move(bob),
                "his name was taken in the first panel: {taken_in_the_first}"
            );
        }
    }

    /// The person names Bob while the page's own assignment of Alice is written, and then something
    /// later than that name happens to the task: the name is not set over it.
    #[test]
    fn a_name_taken_while_the_page_assigns_someone_gives_way_to_a_later_change() {
        let (alice, bob, carol) = (id(2), id(3), id(4));
        let made = || Ok(());
        let refused = || Err(anyhow!("the daemon is away"));
        type Sees = fn(&Assigning, EntityId);
        // What happens, how the write of Alice ended, what the panel is told and does once it has, and
        // whom the task shows by the answer.
        let later: [(&str, anyhow::Result<()>, Sees, Option<EntityId>); 4] = [
            ("another is assigned elsewhere", made(), |_, _| (), Some(carol)),
            ("she is assigned elsewhere", refused(), |_, _| (), Some(alice)),
            (
                "the person unassigns her",
                made(),
                |a, alice| {
                    a.saw(Some(alice), Some(None));
                    drop(a.moves(None, |_| pending()));
                },
                None,
            ),
            (
                "she is unassigned elsewhere",
                made(),
                |a, alice| {
                    a.saw(Some(alice), Some(None));
                    a.saw(None, Some(Some(alice)));
                },
                None,
            ),
        ];
        for (what, written, sees, shown) in later {
            let owner = Owner::new();
            owner.set();
            let assigning = Assigning { name_box: NameBox::new(), own: Arc::default() };
            let write = assigning.moves(chosen(alice), |_| async { written });
            let taken = takes(&assigning);
            block_on(write);
            sees(&assigning, alice);
            assert_eq!(assigning.assignment(taken, Ok(Some(bob)), shown), None, "{what}");
        }
    }

    /// The connection drops while Alice's assignment is written, so the daemon may have made it. Her name
    /// stands apart with why, to be looked at before it is sent again. Until she shows she counts as
    /// assigned by this page: the panel opened meanwhile on nobody says nothing of her, and a name taken
    /// since is set over her. A refused write assigned nobody, so she who shows then was assigned
    /// elsewhere, over the name taken before that.
    #[test]
    fn an_assignment_left_unconfirmed_counts_as_the_pages_own_and_a_refused_one_does_not() {
        let (alice, bob) = (id(2), id(3));
        let of_the_graph = |why: ProjectGraphError| anyhow::Error::from(why);
        for (why, may_be_made) in [
            (of_the_graph(ProjectGraphError::MayNotHaveReached(None)), true),
            (of_the_graph(ProjectGraphError::NotConnected), false),
            (of_the_graph(ProjectGraphError::WritesStopped), false),
            (anyhow!("no"), false),
        ] {
            let said = why.to_string();
            let owner = Owner::new();
            owner.set();
            let assigning = Assigning { name_box: NameBox::new(), own: Arc::default() };
            block_on(assigning.moves(chosen(alice), |_| async { Err(why) }));
            let apart = view! { <div>{assigning.name_box.unsent_names()}</div> }.to_html();
            assert!(apart.contains(">docs<") && apart.contains(&said), "{apart}");
            let taken = takes(&assigning);
            assigning.saw(None, None);
            assigning.saw(Some(alice), Some(None));
            let moves = may_be_made.then(|| named_move(bob)).flatten();
            assert_eq!(assigning.assignment(taken, Ok(Some(bob)), Some(alice)), moves, "{said}");
            // Shown and taken off since, she is as any other whom the page assigned.
            assigning.saw(None, Some(Some(alice)));
            assert_eq!(assigning.own.assignees(), [], "{said}");
        }
    }

    /// The person names Alice again, as an unconfirmed write asks them to look at first, and that write is
    /// made. Shown and taken off again, nothing of either is the page's own any more.
    #[test]
    fn an_assignment_sent_again_after_an_unconfirmed_one_leaves_nothing_behind_once_it_was_shown() {
        let alice = id(2);
        let owner = Owner::new();
        owner.set();
        let assigning = Assigning { name_box: NameBox::new(), own: Arc::default() };
        block_on(assigning.moves(chosen(alice), |_| async { Err(ProjectGraphError::MayNotHaveReached(None).into()) }));
        block_on(assigning.moves(chosen(alice), |_| async { Ok(()) }));
        assigning.saw(Some(alice), Some(None));
        assert!(assigning.own.has(alice));
        assigning.saw(None, Some(Some(alice)));
        assert!(!assigning.own.has(alice));
    }

    /// The page assigned Alice once and she was taken off since. Assigned again elsewhere, while the
    /// person's name for another is asked about, she is a later choice than that name.
    #[test]
    fn someone_the_page_assigned_before_is_not_its_own_assignment_once_the_task_showed_another() {
        let (alice, bob) = (id(2), id(3));
        let owner = Owner::new();
        owner.set();
        let assigning = Assigning { name_box: NameBox::new(), own: Arc::default() };
        block_on(assigning.moves(chosen(alice), |_| async { Ok(()) }));
        assigning.saw(Some(alice), Some(None));
        assigning.saw(None, Some(Some(alice)));
        let taken = takes(&assigning);
        assert_eq!(assigning.assignment(taken, Ok(Some(bob)), Some(alice)), None);
    }

    /// The person names Alice and then the start of Bob's id, and Alice shows on the panel and is taken
    /// off again elsewhere before the daemon has answered. The panel's watcher hands on what
    /// the panel showed before, which tells that from a panel that opens on nobody: it is a later change
    /// than Bob's name, which assigns nobody.
    #[test]
    fn a_panel_that_watches_an_assignee_taken_away_leaves_a_name_taken_before_that_behind() {
        let (alice, bob) = (id(2), id(3));
        let owner = Owner::new();
        owner.set();
        let assigning = Assigning { name_box: NameBox::new(), own: Arc::default() };
        let assignee = RwSignal::new(None);
        drawn_with(&assigning, Memo::new(move |_| assignee.get()));
        block_on(assigning.moves(chosen(alice), |_| async { Ok(()) }));
        let taken = takes(&assigning);
        for shown in [Some(alice), None] {
            assignee.set(shown);
            Executor::poll_local();
        }
        assert_eq!(assigning.assignment(taken, Ok(Some(bob)), None), None);
    }

    /// The person names Alice again before she shows, and the second write is refused, which says nothing
    /// of the first. She shows by the first and is taken off since, so that nothing of the page's own is
    /// left: assigned again elsewhere, she is a later choice than the name asked about.
    #[test]
    fn a_refused_second_assignment_of_someone_is_let_go_and_not_the_first_that_was_written() {
        let (alice, bob) = (id(2), id(3));
        let owner = Owner::new();
        owner.set();
        let assigning = Assigning { name_box: NameBox::new(), own: Arc::default() };
        block_on(assigning.moves(chosen(alice), |_| async { Ok(()) }));
        block_on(assigning.moves(chosen(alice), |_| async { Err(anyhow!("the daemon is away")) }));
        assert!(assigning.own.has(alice), "the first shows her by now, or soon");
        assigning.saw(Some(alice), Some(None));
        assigning.saw(None, Some(Some(alice)));
        let taken = takes(&assigning);
        assert_eq!(assigning.assignment(taken, Ok(Some(bob)), Some(alice)), None);
    }

    /// A task that nobody is assigned, of the page's project and of another: only the one offers to
    /// assign it. An assignee of the other stands alone, whatever its box was.
    #[test]
    fn a_task_of_another_project_shows_the_assignee_it_has_and_no_way_to_change_it() {
        let owner = Owner::new();
        owner.set();
        let name_box = NameBox::new();
        let moves =
            Moves { name_box, field: NodeRef::new(), unassign: Callback::new(|()| {}), take: Callback::new(|()| {}) };
        for may_change in [true, false] {
            let showing = showing(Signal::stored(may_change), Memo::new(|_| None), name_box);
            let html = view! { <div>{drawn(showing, moves, "assignees".into())}</div> }.to_html();
            assert_eq!(html.contains("+ assign"), may_change, "{html}");
        }
        for open in [true, false] {
            assert_eq!(shows(false, Some(id(1)), open), Shows::Alone(Some(id(1))));
        }
    }

    #[test]
    fn a_write_that_leaves_the_assignee_as_it_is_draws_the_control_not_again() {
        let owner = Owner::new();
        owner.set();
        // The task's assignee as the standing query of tasks answers it, which it does again at
        // every write to a task, and whether the box is open.
        let answered = RwSignal::new(Some(id(1)));
        let assignee = Memo::new(move |_| answered.get());
        let name_box = NameBox::new();
        let moves =
            Moves { name_box, field: NodeRef::new(), unassign: Callback::new(|()| {}), take: Callback::new(|()| {}) };
        let draw = drawn(showing(Signal::stored(true), assignee, name_box), moves, "assignees".into());
        // How many times the control has been drawn, counted as the page draws it: again whenever
        // something that drawing it read has changed. No standing query is open here, so a drawing
        // that read one, which the page would draw again at every write, such as the stamp each
        // write puts on its writer's principal, fails this test.
        let draws = Memo::new(move |before: Option<&usize>| {
            let _ = draw();
            before.map_or(1, |n| n + 1)
        });
        assert_eq!(draws.get(), 1);
        // A write that leaves the assignee as it is, and the box closed again, as the effect that
        // closes it on a new assignee leaves it: nothing is drawn again, so the keyboard's focus
        // stays on the button that unassigns and an open preview of the lozenge stays open.
        answered.set(Some(id(1)));
        name_box.close();
        assert_eq!(draws.get(), 1);
        // A new assignee is drawn, and so are unassigning and opening the box.
        answered.set(Some(id(2)));
        assert_eq!(draws.get(), 2);
        answered.set(None);
        assert_eq!(draws.get(), 3);
        name_box.open();
        assert_eq!(draws.get(), 4);
    }

    /// dnorman, and two implementers sharing a name, whose options carry their scopes.
    fn offered() -> Vec<(EntityId, String)> {
        vec![
            (id(1), "dnorman".into()),
            (id(2), "implementer [Replication]".into()),
            (id(3), "implementer [Anchoring]".into()),
        ]
    }

    /// The rule a typed name follows, as the page holds these principals: a name with or without
    /// its `@`, or the start of an id; a name two share is refused, listing them.
    fn named(name: &str) -> Result<Option<EntityId>, String> {
        match naming::bare(name) {
            "dnorman" => Ok(Some(id(1))),
            "implementer" => Err("`implementer` names 2 principals".into()),
            start if start.len() >= 6 && id(3).to_base64().starts_with(start) => Ok(Some(id(3))),
            _ => Ok(None),
        }
    }

    #[test]
    fn the_box_assigns_the_principal_chosen_from_its_list_or_named_by_what_is_typed() {
        // Chosen from the list: the option's text, a shared name's scopes and all.
        assert_eq!(assign_to("implementer [Anchoring]", &offered(), named), Ok(Some(id(3))));
        assert_eq!(assign_to("dnorman", &offered(), named), Ok(Some(id(1))));
        // Typed: a name, its at-sign optional, or the start of an id, the spaces around it left out.
        assert_eq!(assign_to(" @dnorman ", &offered(), named), Ok(Some(id(1))));
        let start: String = id(3).to_base64().chars().take(8).collect();
        assert_eq!(assign_to(&start, &offered(), named), Ok(Some(id(3))));
    }

    #[test]
    fn a_blank_box_closes_and_a_name_that_names_no_one_or_several_is_refused() {
        assert_eq!(assign_to("  ", &offered(), named), Ok(None));
        assert_eq!(
            assign_to("@dnormn", &offered(), named),
            Err("no principal of this project is named `dnormn`".into())
        );
        assert_eq!(assign_to("implementer", &offered(), named), Err("`implementer` names 2 principals".into()));
    }
}
