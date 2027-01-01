//! The form on the Tasks page that writes a task with every field `fwd task create` takes but its
//! not-before date, which only the command sets (Daniel,
//! 2026-09-26: "can we have a task request function? or maybe a direct create task function?
//! Ideally I'd be able to give the jist and have the triager actually write the task details, or
//! specify every field myself."). Giving the gist is the Ask box's: a question asked of no one in
//! particular, as it asks by default, reaches the triage agent of the scope it asks, else the one
//! that serves the whole project, which writes the task. This
//! form is for specifying every field: the title (verb first, as the project writes them), why,
//! what and done-when, the priority and the labels (its box suggests `bug` and `feature` first:
//! `labels.rs`), whether it is open or only proposed and whether its work needs review; and, each
//! optional, the task it is part of, the tasks it waits on, and the task or message it came from or
//! that motivates it. A picker takes each of those from its list, or from the start of an id (six
//! characters or more) typed in its box, by the rule a command line runs (`ops::name_to_id`).
//!
//! An id an entity had before it was renumbered counts as its id. The page holds no collection of
//! those, so before a typed name is read, the daemon is asked for the project's former ids that
//! start with it, unless something the page holds answers the name ([`known`]). The start of an id may
//! start another's too, one the page has not loaded yet, and a whole id that no record the page holds
//! has may be such a one's: either is refused until the lists it is read against have loaded
//! ([`resolve`]).
//!
//! "Create task" (or Ctrl+Enter in any field) writes the task through `ops::create_task`, as
//! `fwd task create` does, as whoever the page acts as and worked in the scope the header's
//! selector chose, where the command's task is worked in the scope the command works in; the panel
//! then shows the task made, and the list, which reads the page's standing query, shows it as soon
//! as its filters keep it. The form keeps what was written while the panel shows a task and back,
//! until the task is made or Clear empties it. What the form sends and what it refuses (no title; a
//! name that stands for no entity its picker takes; a scope the page cannot tell yet or could not
//! read) are worked out without the browser and tested natively.

use crate::referents::Mode;
use crate::route::{self, Route};
use crate::scope_filter::{PageScope, ScopeChoice};
use crate::session::{self, graph};
use crate::{fmt, keys, labels, message_row, modes, panel, references, store};
use ankurah::EntityId;
use fwd_core::messages;
use fwd_core::ops::{self, CreateTask, Kind};
use leptos::prelude::*;
use std::cmp::Reverse;
use typed_names::{known, picked, resolve, Known, Picked, Slot, CAME_FROM, MOTIVATED_BY, PART_OF, WAITS_ON};
use wasm_bindgen_futures::spawn_local;

mod typed_names;

/// The form's fields as they stand when "Create task" is pressed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filled {
    pub title: String,
    pub why: String,
    pub what: String,
    pub done_when: String,
    pub priority: Option<i64>,
    /// As typed, commas between them.
    pub labels: String,
    pub propose: bool,
    pub needs_review: bool,
    pub part_of: Picked,
    pub waits_on: Picked,
    pub came_from: Picked,
    pub motivated_by: Picked,
}

impl Filled {
    /// The names typed into the pickers' boxes and not chosen yet.
    fn typed(&self) -> [&str; 4] {
        [&self.part_of, &self.waits_on, &self.came_from, &self.motivated_by].map(|picked| picked.typed.as_str())
    }
}

/// The task the form describes, or why it cannot be made: it needs a title, and each name typed
/// into a picker must stand for an entity the picker takes; nothing is written until both hold.
/// The prose goes as typed, and the title without the spaces around it. The task is worked in the
/// scope the header's selector chose, `scope`, as `fwd task create` makes a task worked in the
/// scope the command works in, and in none while it chooses all scopes or no scope.
pub fn spec(filled: &Filled, known: &Known, scope: ScopeChoice) -> Result<CreateTask, String> {
    let title = filled.title.trim();
    if title.is_empty() {
        return Err("a task needs a title: what to do, verb first".into());
    }
    let one = |p: &Picked, slot: Slot| picked(p, slot, known).map(|ids| ids.last().copied());
    Ok(CreateTask {
        title: title.to_string(),
        what: filled.what.clone(),
        why: filled.why.clone(),
        done_when: filled.done_when.clone(),
        propose: filled.propose,
        needs_review: filled.needs_review,
        priority: filled.priority,
        not_before: None,
        labels: labels::typed(&filled.labels),
        after: picked(&filled.waits_on, WAITS_ON, known)?,
        under: one(&filled.part_of, PART_OF)?,
        from: one(&filled.came_from, CAME_FROM)?,
        motivated_by: one(&filled.motivated_by, MOTIVATED_BY)?,
        scope: scope.scope(),
    })
}

/// The page's scope choice as a task made now takes it ([`made_under`]).
#[derive(Debug, PartialEq, Eq)]
struct MadeUnder {
    /// The choice the task is made under ([`spec`]).
    worked_in: ScopeChoice,
    /// The choice the route to the task made carries.
    carried: Option<ScopeChoice>,
}

/// What a task made now takes of the page's scope choice, or why none can be made. The task is made under
/// the choice the page lists by, which the header's selector shows, and the route to it carries what the
/// page's links do, since the page would keep a choice it lists by only for now. The page lists by none
/// until it can tell which scope its address names, and a task made meanwhile would be in no scope,
/// without a word. Where that scope could not be read, the page lists by another for now, and the task
/// would be in that one, though the address says where the person means it to be: so none is made until
/// the scope is read or one is chosen in the header, which puts it in the address. The header's select shows
/// the one listed by for now, and choosing what a select shows already sends no event: the refusal says how
/// to choose that one all the same.
fn made_under(scope: PageScope) -> Result<MadeUnder, String> {
    let carried = scope.linked.get_untracked();
    match scope.listed.get_untracked() {
        Some(worked_in) if carried.is_none_or(|named| named == worked_in) => Ok(MadeUnder { worked_in, carried }),
        Some(_) => Err("the scope the address names could not be read, and the task would be in another: choose its \
                        scope in the header (if the header shows that scope already, choose another first, then \
                        that one), or try again once the daemon answers"
            .into()),
        None => Err("the page cannot tell yet which scope the task would be in: try again in a moment".into()),
    }
}

/// How many messages a picker's list offers, the newest; the start of any message's id names it.
const MESSAGES_OFFERED: usize = 200;

/// Where the message `id`, written at `written`, comes among those a picker offers: the newest first, and
/// those of one millisecond by their ids, since the page's query gives them in no order.
fn by_newest(written: i64, id: EntityId) -> (Reverse<i64>, EntityId) {
    (Reverse(written), id)
}

/// The groups of a picker's list, each a heading and its entities' ids and names: tasks by title,
/// those still to do first; the newest messages.
fn offered(slot: Slot) -> Vec<(&'static str, Vec<(EntityId, String)>)> {
    let mut groups: Vec<(&'static str, Vec<(EntityId, String)>)> = Vec::new();
    if slot.kinds.contains(&Kind::Task) {
        let mut tasks: Vec<(bool, String, EntityId)> = store::tasks()
            .iter()
            .map(|(t, (title, ..))| {
                let title = title.title().unwrap_or_default();
                (t.status().is_ok_and(fmt::is_closed), title, t.id())
            })
            .collect();
        tasks.sort_by_cached_key(|(closed, title, id)| (*closed, title.to_lowercase(), *id));
        let name = |(_, title, id): &(bool, String, EntityId)| (*id, format!("{} {title}", fmt::short(*id)));
        let (closed, open): (Vec<_>, Vec<_>) = tasks.iter().partition(|t| t.0);
        groups.push(("tasks to do", open.iter().map(|t| name(t)).collect()));
        groups.push(("closed tasks", closed.iter().map(|t| name(t)).collect()));
    }
    if slot.kinds.contains(&Kind::Message) {
        let mut messages = store::messages();
        messages.sort_by_cached_key(|(placement, (_, written, _))| {
            by_newest(messages::written_at(written).unwrap_or(0), placement.id())
        });
        let named = messages
            .iter()
            .take(MESSAGES_OFFERED)
            .map(|m| {
                let author = message_row::author(m);
                let (placement, (said, ..)) = m;
                let text = references::plain(&ops::text(said.content()).unwrap_or_default());
                (placement.id(), format!("{author} “{}”", fmt::truncate(&text, 60)))
            })
            .collect();
        groups.push(("messages, newest first", named));
    }
    groups.retain(|(_, members)| !members.is_empty());
    groups
}

/// One picker's state: what is chosen, what is typed in its box, and why the last name typed there
/// was refused.
#[derive(Clone, Copy)]
struct Pick {
    chosen: RwSignal<Vec<EntityId>>,
    typed: RwSignal<String>,
    refused: RwSignal<Option<String>>,
}

impl Pick {
    fn empty() -> Pick {
        Pick { chosen: RwSignal::new(Vec::new()), typed: RwSignal::new(String::new()), refused: RwSignal::new(None) }
    }

    fn read(self) -> Picked {
        Picked { chosen: self.chosen.get_untracked(), typed: self.typed.get_untracked() }
    }

    fn clear(self) {
        self.chosen.try_set(Vec::new());
        self.typed.try_set(String::new());
        self.refused.try_set(None);
    }

    /// Takes `id` as chosen; in a picker of one, in place of what was.
    fn choose(self, slot: Slot, id: EntityId) {
        self.chosen.update(|chosen| {
            if !slot.several {
                chosen.clear();
            }
            if !chosen.contains(&id) {
                chosen.push(id);
            }
        });
        self.refused.set(None);
    }

    /// Takes `id` as chosen from the picker's list. In a picker of one the choice takes the place
    /// of what the box holds too, as it does of what was chosen before: the box is emptied, so that
    /// a name typed there earlier neither comes back as the choice when the daemon answers for it
    /// ([`Pick::take_typed`]) nor takes the choice's place when the task is made ([`picked`]). A
    /// picker of several keeps the name beside the choice, since it takes both.
    fn choose_listed(self, slot: Slot, id: EntityId) {
        self.choose(slot, id);
        if !slot.several {
            self.typed.set(String::new());
        }
    }

    /// Whether the box holds `typed` still; not once the draft is gone.
    fn holds(self, typed: &str) -> bool {
        self.typed.try_get_untracked().as_deref() == Some(typed)
    }

    /// Chooses what the name typed in the box stands for and empties the box, or says why it
    /// stands for nothing and leaves it there to mend, once the daemon has answered for the name
    /// ([`known`]).
    fn take_typed(self, slot: Slot) {
        let typed = self.typed.get_untracked();
        if typed.trim().is_empty() {
            return;
        }
        spawn_local(async move {
            let known = known(&[typed.as_str()]).await;
            self.answered(&typed, slot, known);
        });
    }

    /// The daemon has answered for `typed`, the name the box held when it was asked: with `known`,
    /// what the picker can name now, or why it could not be looked up. The answer is for that name:
    /// another typed meanwhile, a choice from the list of a picker of one, or the form cleared,
    /// leaves it behind.
    fn answered(self, typed: &str, slot: Slot, known: Result<Known, String>) {
        if !self.holds(typed) {
            return;
        }
        match known.and_then(|known| resolve(typed, slot, &known)) {
            Ok(id) => {
                self.choose(slot, id);
                self.typed.set(String::new());
            }
            Err(why) => self.refused.set(Some(why)),
        }
    }
}

/// What was written for a new task: `Copy` handles, which the Tasks page keeps while its panel
/// shows a task, and which the form's closures share.
#[derive(Clone, Copy)]
pub struct Draft {
    title: RwSignal<String>,
    why: RwSignal<String>,
    what: RwSignal<String>,
    done_when: RwSignal<String>,
    priority: RwSignal<Option<i64>>,
    labels: RwSignal<String>,
    propose: RwSignal<bool>,
    needs_review: RwSignal<bool>,
    part_of: Pick,
    waits_on: Pick,
    came_from: Pick,
    motivated_by: Pick,
}

impl Draft {
    /// Nothing written yet: an open task, needing no review.
    pub fn empty() -> Draft {
        Draft {
            title: RwSignal::new(String::new()),
            why: RwSignal::new(String::new()),
            what: RwSignal::new(String::new()),
            done_when: RwSignal::new(String::new()),
            priority: RwSignal::new(None),
            labels: RwSignal::new(String::new()),
            propose: RwSignal::new(false),
            needs_review: RwSignal::new(false),
            part_of: Pick::empty(),
            waits_on: Pick::empty(),
            came_from: Pick::empty(),
            motivated_by: Pick::empty(),
        }
    }

    fn read(self) -> Filled {
        Filled {
            title: self.title.get_untracked(),
            why: self.why.get_untracked(),
            what: self.what.get_untracked(),
            done_when: self.done_when.get_untracked(),
            priority: self.priority.get_untracked(),
            labels: self.labels.get_untracked(),
            propose: self.propose.get_untracked(),
            needs_review: self.needs_review.get_untracked(),
            part_of: self.part_of.read(),
            waits_on: self.waits_on.read(),
            came_from: self.came_from.read(),
            motivated_by: self.motivated_by.read(),
        }
    }

    fn clear(self) {
        for text in [self.title, self.why, self.what, self.done_when, self.labels] {
            text.try_set(String::new());
        }
        self.priority.try_set(None);
        self.propose.try_set(false);
        self.needs_review.try_set(false);
        for pick in [self.part_of, self.waits_on, self.came_from, self.motivated_by] {
            pick.clear();
        }
    }
}

/// The panel's form. `scope` is the scope the Tasks page's list keeps, the header's selector's
/// choice, which the task made is worked in when it is one scope ([`spec`]) and which the page keeps
/// once the task is made, unless it lists by it only for now; until the page has it, and while it is
/// another than the address names, no task is made ([`made_under`]).
#[component]
pub fn NewTask(draft: Draft, scope: PageScope) -> impl IntoView {
    let error = RwSignal::new(None::<String>);
    let busy = RwSignal::new(false);
    let create = move || {
        let Some(me) = session::me() else { return };
        if busy.get_untracked() {
            return;
        }
        let MadeUnder { worked_in, carried } = match made_under(scope) {
            Ok(made_under) => made_under,
            Err(why) => {
                error.set(Some(why));
                return;
            }
        };
        let filled = draft.read();
        busy.set(true);
        spawn_local(async move {
            // The names typed into the pickers are read once the daemon has answered for them.
            let spec = match known(&filled.typed()).await {
                Ok(known) => spec(&filled, &known, worked_in),
                Err(why) => Err(why),
            };
            let made = match spec {
                Ok(spec) => session::write(ops::create_task(&graph(), me, spec)).await.map_err(|e| e.to_string()),
                Err(why) => Err(why),
            };
            busy.try_set(false);
            match made {
                Ok(id) => {
                    session::wrote(me);
                    error.try_set(None);
                    draft.clear();
                    route::go(Route::tasks(Some(id), carried));
                }
                Err(why) => {
                    error.try_set(Some(why));
                }
            }
        });
    };
    // Ctrl+Enter (⌘+Enter on a Mac) creates the task from any field, since Enter alone starts a
    // new line in the prose and chooses the typed name in a picker.
    let on_key = move |ev: web_sys::KeyboardEvent| {
        if ev.key() == "Enter" && (ev.ctrl_key() || ev.meta_key()) {
            ev.prevent_default();
            create();
        }
    };
    let text = move |signal: RwSignal<String>| {
        (move || signal.get(), move |ev: leptos::ev::Event| signal.set(event_target_value(&ev)))
    };
    let (title, on_title) = text(draft.title);
    let (why, on_why) = text(draft.why);
    let (what, on_what) = text(draft.what);
    let (done_when, on_done_when) = text(draft.done_when);
    let (typed_labels, on_labels) = text(draft.labels);
    // What the Labels field suggests: bug and feature first, then the other labels in use, each
    // after the labels typed before it.
    let suggested = move || labels::suggestions(&draft.labels.get(), &labels::in_use(), &[]);
    // The priority select shows the draft's, set once its options are drawn, since an option's
    // `selected` attribute stops moving a select once a person has chosen in it.
    let priority = NodeRef::<leptos::html::Select>::new();
    Effect::new(move |_| {
        let value = draft.priority.get().map(|p| p.to_string()).unwrap_or_default();
        if let Some(select) = priority.get() {
            select.set_value(&value);
        }
    });
    let who = move || session::acting().get().and_then(|p| p.handle().ok()).unwrap_or_default();
    let pane = NodeRef::<leptos::html::Div>::new();
    panel::show_beneath_list(pane);
    view! {
        <div class="detail new-task" node_ref=pane on:keydown=on_key>
            <button class="btn subtle panel-close" title="Close the form; what is written stays until it is cleared"
                on:click=move |_| route::go(Route::tasks(None, scope.linked.get_untracked()))>"Close"</button>
            <header class="detail-head">
                <h3>"New task"</h3>
                <div class="muted">{move || format!("created by {}, who the page acts as", who())}</div>
            </header>
            <div class="form">
                <label class="form-field">
                    <span class="field-name">"Title"</span>
                    <input type="text" placeholder="verb first: what to do, as in Cap the retry delay"
                        prop:value=title on:input=on_title/>
                </label>
                <label class="form-field">
                    <span class="field-name">"Why"</span>
                    <textarea placeholder="why it should exist" prop:value=why on:input=on_why></textarea>
                </label>
                <label class="form-field">
                    <span class="field-name">"What"</span>
                    <textarea placeholder="what to do, in full" prop:value=what on:input=on_what></textarea>
                </label>
                <label class="form-field">
                    <span class="field-name">"Done when"</span>
                    <textarea placeholder="how anyone will know it is done" prop:value=done_when
                        on:input=on_done_when></textarea>
                </label>
                <div class="form-row">
                    <label class="form-field">
                        <span class="field-name">"Priority"</span>
                        <select node_ref=priority
                            on:change=move |ev| draft.priority.set(event_target_value(&ev).parse().ok())>
                            <option value="">"none"</option>
                            <option value="0">"P0, urgent"</option>
                            <option value="1">"P1"</option>
                            <option value="2">"P2"</option>
                            <option value="3">"P3"</option>
                            <option value="4">"P4"</option>
                        </select>
                    </label>
                    <fieldset class="form-field choice">
                        <legend class="field-name">"Status"</legend>
                        <label title="sanctioned: anyone may start it">
                            <input type="radio" name="new-task-status" prop:checked=move || !draft.propose.get()
                                on:change=move |_| draft.propose.set(false)/>
                            " open"
                        </label>
                        <label title="I think this should exist; tell me if not">
                            <input type="radio" name="new-task-status" prop:checked=move || draft.propose.get()
                                on:change=move |_| draft.propose.set(true)/>
                            " proposed"
                        </label>
                    </fieldset>
                    <fieldset class="form-field choice">
                        <legend class="field-name">"Review"</legend>
                        <label title="it is done only once someone other than whoever submits it accepts it">
                            <input type="checkbox" prop:checked=move || draft.needs_review.get()
                                on:change=move |ev| draft.needs_review.set(event_target_checked(&ev))/>
                            " needs review"
                        </label>
                    </fieldset>
                </div>
                <label class="form-field">
                    <span class="field-name">"Labels"</span>
                    <input type="text" list="new-task-labels" placeholder="bug, feature: commas between them"
                        prop:value=typed_labels on:input=on_labels/>
                    {labels::datalist("new-task-labels".into(), suggested)}
                </label>
                <Picker of=PART_OF pick=draft.part_of hint="the task this is a part of" choose="choose a task…"/>
                <Picker of=WAITS_ON pick=draft.waits_on hint="tasks that must be done before this can start"
                    choose="add a task…"/>
                <Picker of=CAME_FROM pick=draft.came_from hint="the task or message whose work surfaced it"
                    choose="choose one…"/>
                <Picker of=MOTIVATED_BY pick=draft.motivated_by hint="the task or message it exists for"
                    choose="choose one…"/>
                <div class="form-actions">
                    <button class="btn primary" disabled=move || busy.get() on:click=move |_| create()>"Create task"</button>
                    <button class="btn subtle" on:click=move |_| {
                        draft.clear();
                        error.set(None);
                    }>"Clear"</button>
                    <span class="muted">"or Ctrl+Enter"</span>
                    {move || error.get().map(|e| view! { <span class="error">{e}</span> })}
                </div>
            </div>
        </div>
    }
}

/// A picker: what is chosen, each as its lozenge with a button that takes it out, then a list to
/// choose from and a box for the start of an id, which Enter, or leaving the box, chooses.
#[component]
fn Picker(of: Slot, pick: Pick, hint: &'static str, choose: &'static str) -> impl IntoView {
    // Named `of` where it is given, since `view!` keeps `slot` for Leptos's slots.
    let slot = of;
    let list = NodeRef::<leptos::html::Select>::new();
    let on_list = move |ev: leptos::ev::Event| {
        if let Ok(id) = event_target_value(&ev).parse::<EntityId>() {
            pick.choose_listed(slot, id);
        }
        // Back to its first line, ready for another choice.
        if let Some(list) = list.get_untracked() {
            list.set_value("");
        }
    };
    let chosen = move || {
        pick.chosen
            .get()
            .into_iter()
            .map(|id| {
                let models = modes::models_of(id);
                let name = crate::thread::name(id, &models);
                view! {
                    <span class="picked">
                        {modes::draw(Mode::Full, Mode::Lozenge, id, &models)}
                        <button class="btn subtle tiny" title="Take it out" aria-label=format!("take {name} out")
                            on:click=move |_| pick.chosen.update(|c| c.retain(|x| *x != id))>"×"</button>
                    </span>
                }
            })
            .collect::<Vec<_>>()
    };
    let options = Memo::new(move |_| offered(slot));
    let groups = move || {
        options
            .get()
            .into_iter()
            .map(|(heading, members)| {
                let lines = members
                    .into_iter()
                    .map(|(id, name)| view! { <option value=id.to_base64()>{name}</option> })
                    .collect::<Vec<_>>();
                view! { <optgroup label=heading>{lines}</optgroup> }
            })
            .collect::<Vec<_>>()
    };
    let on_key = move |ev: web_sys::KeyboardEvent| {
        if keys::is_send(&ev) && !ev.ctrl_key() && !ev.meta_key() {
            ev.prevent_default();
            pick.take_typed(slot);
        }
    };
    let typed_label = format!("{}: the start of its id", slot.name);
    view! {
        <div class="form-field picker">
            <span class="field-name">{slot.name}</span>
            <span class="hint">{hint}</span>
            <div class="picked-list">{chosen}</div>
            <div class="pick-row">
                <select node_ref=list on:change=on_list aria-label=format!("{}: choose from the list", slot.name)>
                    <option value="">{choose}</option>
                    {groups}
                </select>
                <input type="text" class="mono" aria-label=typed_label placeholder="or its id's start"
                    prop:value=move || pick.typed.get()
                    on:input=move |ev| {
                        pick.typed.set(event_target_value(&ev));
                        pick.refused.set(None);
                    }
                    on:keydown=on_key
                    on:change=move |_| pick.take_typed(slot)/>
            </div>
            {move || pick.refused.get().map(|why| view! { <span class="error">{why}</span> })}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::typed_names::tests::{id, known, start};
    use super::*;

    #[test]
    fn the_messages_offered_are_the_newest_first_and_by_their_ids_where_two_are_of_one_millisecond() {
        let mut offered = [(1, id(1)), (2, id(3)), (3, id(4)), (2, id(2))];
        offered.sort_by_key(|(written, id)| by_newest(*written, *id));
        assert_eq!(offered, [(3, id(4)), (2, id(2)), (2, id(3)), (1, id(1))]);
    }

    #[test]
    fn a_task_needs_a_title_and_takes_it_without_the_spaces_around_it() {
        let (known, _) = known();
        for title in ["", "   \n"] {
            let filled = Filled { title: title.into(), why: "a reason".into(), ..Filled::default() };
            assert_eq!(
                spec(&filled, &known, ScopeChoice::All),
                Err("a task needs a title: what to do, verb first".into()),
                "{title:?}"
            );
        }
        let made =
            spec(&Filled { title: "  Cap the retry delay ".into(), ..Filled::default() }, &known, ScopeChoice::All)
                .unwrap();
        assert_eq!(made, CreateTask { title: "Cap the retry delay".into(), ..CreateTask::default() });
    }

    #[test]
    fn every_field_goes_to_the_task_as_fwd_task_create_takes_it() {
        let (known, [a, b, c, message, _]) = known();
        let filled = Filled {
            title: "Cap the retry delay".into(),
            why: "A reconnect should wait longer each time.".into(),
            what: "Double the wait, up to 30 seconds.\n".into(),
            done_when: "The tests show the cap.".into(),
            priority: Some(1),
            labels: "web, retry".into(),
            propose: true,
            needs_review: true,
            part_of: Picked { chosen: vec![c], typed: String::new() },
            waits_on: Picked { chosen: vec![a, a], typed: start(c) },
            came_from: Picked { chosen: vec![], typed: start(message) },
            motivated_by: Picked { chosen: vec![b], typed: String::new() },
        };
        assert_eq!(
            spec(&filled, &known, ScopeChoice::All),
            Ok(CreateTask {
                title: "Cap the retry delay".into(),
                what: "Double the wait, up to 30 seconds.\n".into(),
                why: "A reconnect should wait longer each time.".into(),
                done_when: "The tests show the cap.".into(),
                propose: true,
                needs_review: true,
                priority: Some(1),
                not_before: None,
                labels: vec!["web".into(), "retry".into()],
                after: vec![a, c],
                under: Some(c),
                from: Some(message),
                motivated_by: Some(b),
                scope: None,
            })
        );
    }

    /// The task is worked in the scope the header's selector chose, as `fwd task create` makes its
    /// task worked in the scope the command works in (task cToJvD22), and in none while the
    /// selector chooses all scopes or no scope.
    #[test]
    fn the_task_is_worked_in_the_scope_the_header_chose_and_in_none_under_all_or_no_scope() {
        let (known, _) = known();
        let filled = Filled { title: "Cap the retry delay".into(), ..Filled::default() };
        let worked_in = |choice: ScopeChoice| spec(&filled, &known, choice).map(|t| t.scope);
        let scope = id(6);
        assert_eq!(worked_in(ScopeChoice::Scope(scope)), Ok(Some(scope)));
        for choice in [ScopeChoice::All, ScopeChoice::NoScope] {
            assert_eq!(worked_in(choice), Ok(None), "{choice:?}");
        }
    }

    /// The scope choice of a page that lists by `listed` and whose links carry `linked`.
    fn page_scope(listed: Option<ScopeChoice>, linked: Option<ScopeChoice>) -> PageScope {
        PageScope { listed: Memo::new(move |_| listed), linked: Memo::new(move |_| linked) }
    }

    /// The address may name its scope by an id from before a renumbering, which the page asks the
    /// daemon about: "Create task" pressed meanwhile is refused, and any choice made is taken as it is.
    #[test]
    fn no_task_is_made_before_the_page_can_tell_which_scope_its_address_names() {
        let owner = Owner::new();
        owner.set();
        for linked in [None, Some(ScopeChoice::Scope(id(7)))] {
            let refused = made_under(page_scope(None, linked)).expect_err("no choice yet");
            assert!(refused.starts_with("the page cannot tell yet which scope"), "{refused}");
        }
        for choice in [ScopeChoice::All, ScopeChoice::NoScope, ScopeChoice::Scope(id(6))] {
            let made = MadeUnder { worked_in: choice, carried: Some(choice) };
            assert_eq!(made_under(page_scope(Some(choice), Some(choice))), Ok(made));
        }
    }

    /// Where the read of the scope the address names failed, the page lists by another choice for now, and
    /// a task made under that one would be in a scope the person did not ask for. The header already shows
    /// that choice, and a select tells the page nothing when what it shows is chosen, so a person who wants
    /// the task there is told to choose another first.
    #[test]
    fn no_task_is_made_in_another_scope_than_the_address_names_where_that_one_could_not_be_read() {
        let owner = Owner::new();
        owner.set();
        let named = Some(ScopeChoice::Scope(id(7)));
        for for_now in [ScopeChoice::All, ScopeChoice::NoScope, ScopeChoice::Scope(id(6))] {
            let refused = made_under(page_scope(Some(for_now), named)).expect_err("another scope");
            assert!(refused.starts_with("the scope the address names could not be read"), "{for_now:?}: {refused}");
            assert!(refused.contains("choose another first, then that one"), "{for_now:?}: {refused}");
        }
    }

    /// Where the address names no scope and the page lists by a choice only for now, since a read failed,
    /// the task is made under that one, which the header shows, and the route to it carries none.
    #[test]
    fn a_task_made_under_a_choice_the_page_lists_by_only_for_now_is_shown_by_a_route_that_names_none() {
        let owner = Owner::new();
        owner.set();
        let for_now = ScopeChoice::Scope(id(6));
        let made = MadeUnder { worked_in: for_now, carried: None };
        assert_eq!(made_under(page_scope(Some(for_now), None)), Ok(made));
    }

    #[test]
    fn a_bad_id_refuses_the_whole_form_and_says_which_picker_and_why() {
        let (known, [a, _, c, message, _]) = known();
        let with = |waits_on: &str| Filled {
            title: "Cap the retry delay".into(),
            waits_on: Picked { chosen: vec![a], typed: waits_on.into() },
            ..Filled::default()
        };
        let refused = |typed: &str| spec(&with(typed), &known, ScopeChoice::All).unwrap_err();
        assert!(refused("abc").starts_with("waits on: `abc` is not an entity id"), "{}", refused("abc"));
        assert!(refused("zzzzzzz").contains("no task has an id starting with `zzzzzzz`"), "{}", refused("zzzzzzz"));
        let shared: String = a.to_base64().chars().take(6).collect();
        assert!(refused(&shared).contains("starts the ids of 2 entities"), "{}", refused(&shared));
        assert!(refused("D7").contains("names a decision, and this takes a task"), "{}", refused("D7"));
        assert!(refused("D8").contains("names a decision"), "a decision number names a decision first");
        // The whole id of a message is no task, though the command line would take it as it is.
        let whole = message.to_base64();
        assert!(refused(&whole).contains("is not the id of a task this page holds"), "{}", refused(&whole));
        // A name that fits the picker goes through, the chosen ones first.
        assert_eq!(spec(&with(&start(c)), &known, ScopeChoice::All).map(|t| t.after), Ok(vec![a, c]));
    }

    /// A person types a name into a picker of one and, before the daemon has answered for it,
    /// chooses another entity from the picker's list: the later choice stands. The box is emptied,
    /// so the task is made with the choice, and the answer for the typed name, once it comes,
    /// changes nothing, whether the daemon found the name or could not be asked. In a picker of
    /// several both are wanted, so the box keeps its name, and the answer chooses what it names.
    #[test]
    fn a_choice_from_the_list_of_a_picker_of_one_takes_the_place_of_what_its_box_holds() {
        let owner = Owner::new();
        owner.set();
        let (known, [a, _, c, ..]) = known();
        let typed = start(c);
        let one = Pick::empty();
        one.typed.set(typed.clone());
        one.refused.set(Some("no task has an id starting with it".into()));
        one.choose_listed(PART_OF, a);
        assert_eq!(one.read(), Picked { chosen: vec![a], typed: String::new() });
        assert_eq!(one.refused.get_untracked(), None, "nor does the refusal of the name stay");
        assert_eq!(picked(&one.read(), PART_OF, &known), Ok(vec![a]), "the task is made with the choice");
        for answer in [Ok(known.clone()), Err("what was typed could not be looked up".into())] {
            one.answered(&typed, PART_OF, answer);
            assert_eq!(one.read(), Picked { chosen: vec![a], typed: String::new() }, "the choice stands");
            assert_eq!(one.refused.get_untracked(), None, "and nothing is said of the name");
        }

        let several = Pick::empty();
        several.typed.set(typed.clone());
        several.choose_listed(WAITS_ON, a);
        assert_eq!(several.read(), Picked { chosen: vec![a], typed: typed.clone() });
        assert_eq!(picked(&several.read(), WAITS_ON, &known), Ok(vec![a, c]));
        several.answered(&typed, WAITS_ON, Err("what was typed could not be looked up".into()));
        assert_eq!(several.read(), Picked { chosen: vec![a], typed: typed.clone() }, "the name stays, to be mended");
        assert_eq!(several.refused.get_untracked().as_deref(), Some("what was typed could not be looked up"));
        several.answered(&typed, WAITS_ON, Ok(known));
        assert_eq!(several.read(), Picked { chosen: vec![a, c], typed: String::new() });
        assert_eq!(several.refused.get_untracked(), None);
    }
}
