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
//! name that stands for no entity its picker takes; a scope the page cannot tell yet) are worked out
//! without the browser and tested natively.

use crate::followed::Answer;
use crate::referents::Mode;
use crate::route::{self, Route};
use crate::scope_filter::{PageScope, ScopeChoice};
use crate::session::{self, graph};
use crate::{fmt, keys, labels, message_row, modes, panel, references, store};
use ankurah::error::RetrievalError;
use ankurah::EntityId;
use fwd_core::former_ids::FormerIds;
use fwd_core::messages;
use fwd_core::ops::{self, CreateTask, Kind};
use fwd_core::rules;
use leptos::prelude::*;
use std::cmp::Reverse;
use wasm_bindgen_futures::spawn_local;

/// One of the form's pickers: what it is called, the kinds of entity it takes, and whether it
/// takes several.
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub name: &'static str,
    pub kinds: &'static [Kind],
    pub several: bool,
}

/// What a task can come from or be motivated by, as `fwd task create` takes them: a task or a
/// message, what `discovered_from` and `motivated_by` join a task to (`ops::joins`). The command
/// refuses any other kind there, a decision too, before it writes anything, so neither the
/// came-from nor the motivated-by picker offers one (task 5bJv0xvq).
const SOURCES: &[Kind] = &[Kind::Task, Kind::Message];

/// The task it is part of: `--under`, a `subtask_of` relation.
pub const PART_OF: Slot = Slot { name: "part of", kinds: &[Kind::Task], several: false };
/// The tasks it cannot start before: `--after`, `depends_on` relations.
pub const WAITS_ON: Slot = Slot { name: "waits on", kinds: &[Kind::Task], several: true };
/// The work it surfaced from: `--from`, a `discovered_from` relation.
pub const CAME_FROM: Slot = Slot { name: "came from", kinds: SOURCES, several: false };
/// Why it exists, in graph form: `--motivated-by`, a `motivated_by` relation.
pub const MOTIVATED_BY: Slot = Slot { name: "motivated by", kinds: SOURCES, several: false };

/// What a picker holds: the entities chosen, and whatever is typed in its box and not chosen yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picked {
    pub chosen: Vec<EntityId>,
    pub typed: String,
}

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

/// What the pickers can name: from the page's standing queries, each entity with its kind and each
/// decision's number; and, of the ids entities had before they were renumbered, those the daemon
/// answered for the names typed ([`known`]).
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub entities: Vec<(EntityId, Kind)>,
    pub numbers: Vec<(EntityId, i64)>,
    pub former_ids: FormerIds,
    /// Of each kind in `entities`, what the page can say of a record of it that is not there.
    pub answers: Vec<(Kind, Answer)>,
}

impl Known {
    /// Takes in the page's list of the records of `kind`: their ids, and what the page can say of a
    /// record of that kind that is not among them.
    fn list(&mut self, kind: Kind, ids: impl Iterator<Item = EntityId>, answer: Answer) {
        self.entities.extend(ids.map(|id| (id, kind)));
        self.answers.push((kind, answer));
    }

    /// The decisions that have the number `text` gives, when it reads as one (`D12`).
    fn numbered(&self, text: &str) -> Vec<EntityId> {
        match rules::decision_number(text) {
            Some(n) => self.numbers.iter().filter(|(_, number)| *number == n).map(|(id, _)| *id).collect(),
            None => Vec::new(),
        }
    }

    /// The names among `typed` into the pickers that nothing the page holds answers: what is
    /// handed to the read of the project's former ids (`store::own_former_ids_starting`), which
    /// asks the daemon about each that may be an id. Not a blank; and not a name that gives the
    /// number of a decision the page holds, or that is the whole id, its own or a former one, of an
    /// entity it holds, since that decision or that entity answers the name. The start of an id is
    /// handed on even where an entity's id starts so, since a former id of another may start so too,
    /// which refuses the name.
    fn unanswered<'a>(&self, typed: &[&'a str]) -> Vec<&'a str> {
        let holds_whole = |text: &str| {
            let whole = self.former_ids.named(text).or_else(|| text.parse().ok());
            whole.is_some_and(|id| self.entities.iter().any(|(e, _)| *e == id))
        };
        typed
            .iter()
            .map(|text| text.trim())
            .filter(|text| !text.is_empty() && self.numbered(text).is_empty() && !holds_whole(text))
            .collect()
    }

    /// Why `text`, typed into the picker `slot`, cannot be read yet, where it may be an id and nothing
    /// the page holds answers it ([`Known::unanswered`]): a list that may hold what it names, of a kind
    /// the picker takes, or of the decisions where it may be the number of one, is still loading or did
    /// not load.
    fn why_not_yet(&self, text: &str, slot: Slot) -> Option<String> {
        if !ops::may_start_an_id(text) || self.unanswered(&[text]).is_empty() {
            return None;
        }
        let may_name = |kind: Kind| {
            slot.kinds.contains(&kind) || (kind == Kind::Decision && rules::decision_number(text).is_some())
        };
        self.answers.iter().filter(|(kind, _)| may_name(*kind)).find_map(|(kind, answer)| match answer {
            Answer::NotHeld => None,
            Answer::Waiting => {
                Some(format!("`{text}` cannot be looked up yet: the project's {}s are still loading", kind.name()))
            }
            Answer::Failed(why) => {
                Some(format!("`{text}` cannot be looked up: the project's {}s did not load: {why}", kind.name()))
            }
        })
    }
}

/// The entity a name typed into a picker stands for, by the rule a command line runs
/// (`ops::name_to_id`: the whole id, the start of one, six characters or more, or `D<n>` for a
/// decision), among what the page holds of the picker's kinds, once it holds all there is of them
/// ([`Known::why_not_yet`]). The command line takes any whole id as it is; the picker takes only one
/// of the kinds it offers.
pub fn resolve(text: &str, slot: Slot, known: &Known) -> Result<EntityId, String> {
    let text = text.trim();
    if let Some(why) = known.why_not_yet(text, slot) {
        return Err(why);
    }
    let numbered = known.numbered(text);
    let id = ops::name_to_id(text, slot.kinds, &numbered, &known.entities, &known.former_ids, &|_| None)
        .map_err(|e| e.to_string())?;
    if known.entities.iter().any(|(held, kind)| *held == id && slot.kinds.contains(kind)) {
        Ok(id)
    } else {
        let kinds = slot.kinds.iter().map(|k| k.name()).collect::<Vec<_>>().join(" or ");
        Err(format!("`{text}` is not the id of a {kinds} this page holds"))
    }
}

/// What a picker names, each once: what was chosen from its list, then what its typed name stands
/// for, which in a picker of one takes the place of the choice. A refusal names the picker.
pub fn picked(p: &Picked, slot: Slot, known: &Known) -> Result<Vec<EntityId>, String> {
    let mut ids = p.chosen.clone();
    if !p.typed.trim().is_empty() {
        let id = resolve(&p.typed, slot, known).map_err(|why| format!("{}: {why}", slot.name))?;
        if !slot.several {
            ids.clear();
        }
        ids.push(id);
    }
    let mut once: Vec<EntityId> = Vec::new();
    for id in ids {
        if !once.contains(&id) {
            once.push(id);
        }
    }
    Ok(once)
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

/// The choice of the header's selector that a task is made under, or why none can be made yet. The page
/// has no choice until it can tell which scope its address names, and a task made meanwhile would be
/// in no scope, without a word.
fn chosen_scope(choice: Option<ScopeChoice>) -> Result<ScopeChoice, String> {
    choice.ok_or_else(|| "the page cannot tell yet which scope the task would be in: try again in a moment".into())
}

/// What the page's standing queries hold that a picker can name, each kind's records with what the page
/// can say of one of that kind that is not among them.
fn held() -> Known {
    let decisions = store::decisions();
    let mut held = Known {
        numbers: decisions.iter().filter_map(|(d, _)| Some((d.id(), d.number().ok()?))).collect(),
        ..Known::default()
    };
    held.list(Kind::Task, store::tasks().iter().map(|(t, _)| t.id()), store::tasks_answer());
    held.list(Kind::Message, store::messages().iter().map(|(placement, _)| placement.id()), store::messages_answer());
    held.list(Kind::Decision, decisions.iter().map(|(d, _)| d.id()), store::decisions_answer());
    held
}

/// What a picker can name once the daemon has answered for the names `typed` into the pickers:
/// what the page holds by then ([`held`]), and the project's former ids that start with each name that
/// nothing of it answers ([`Known::unanswered`]), one read for each such name that may be an id,
/// however many pickers hold it. For the task an event's callback starts, where the page can wait
/// for the daemon.
async fn known(typed: &[&str]) -> Result<Known, String> {
    known_by(typed, || untrack(held), async |names: &[&str]| store::own_former_ids_starting(names).await).await
}

/// What [`known`] answers for `typed`, given what the page holds each time `held` is asked and the
/// former ids that `ask` has of the daemon.
async fn known_by(
    typed: &[&str],
    held: impl Fn() -> Known,
    ask: impl AsyncFnOnce(&[&str]) -> Result<FormerIds, RetrievalError>,
) -> Result<Known, String> {
    let former_ids =
        ask(&held().unanswered(typed)).await.map_err(|e| format!("what was typed could not be looked up: {e}"))?;
    Ok(Known { former_ids, ..held() })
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
/// once the task is made, unless it lists by it only for now; until the page has it, no task is made
/// ([`chosen_scope`]).
#[component]
pub fn NewTask(draft: Draft, scope: PageScope) -> impl IntoView {
    let error = RwSignal::new(None::<String>);
    let busy = RwSignal::new(false);
    let create = move || {
        let Some(me) = session::me() else { return };
        if busy.get_untracked() {
            return;
        }
        let worked_in = match chosen_scope(scope.listed.get_untracked()) {
            Ok(choice) => choice,
            Err(why) => {
                error.set(Some(why));
                return;
            }
        };
        let linked = scope.linked.get_untracked();
        let filled = draft.read();
        busy.set(true);
        spawn_local(async move {
            // The names typed into the pickers are read once the daemon has answered for them.
            let spec = match known(&filled.typed()).await {
                Ok(known) => spec(&filled, &known, worked_in),
                Err(why) => Err(why),
            };
            let made = match spec {
                Ok(spec) => ops::create_task(&graph(), me, spec).await.map_err(|e| e.to_string()),
                Err(why) => Err(why),
            };
            busy.try_set(false);
            match made {
                Ok(id) => {
                    session::wrote(me);
                    error.try_set(None);
                    draft.clear();
                    route::go(Route::tasks(Some(id), linked));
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
    use super::*;
    use futures::executor::block_on;
    use std::cell::RefCell;

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    #[test]
    fn the_messages_offered_are_the_newest_first_and_by_their_ids_where_two_are_of_one_millisecond() {
        let mut offered = [(1, id(1)), (2, id(3)), (3, id(4)), (2, id(2))];
        offered.sort_by_key(|(written, id)| by_newest(*written, *id));
        assert_eq!(offered, [(3, id(4)), (2, id(2)), (2, id(3)), (1, id(1))]);
    }

    /// The page's lists of tasks, messages and decisions as the daemon has answered for them, but for
    /// those of `but`.
    fn answers(but: &[(Kind, Answer)]) -> Vec<(Kind, Answer)> {
        let answer =
            |kind| but.iter().find(|(of, _)| *of == kind).map_or(Answer::NotHeld, |(_, answer)| answer.clone());
        [Kind::Task, Kind::Message, Kind::Decision].map(|kind| (kind, answer(kind))).into()
    }

    /// Three tasks, a message and a decision, D7; the first two tasks' ids start alike.
    fn known() -> (Known, [EntityId; 5]) {
        let mut a = [7u8; 32];
        a[31] = 1;
        let mut b = [7u8; 32];
        b[31] = 2;
        let (a, b) = (EntityId::from_bytes(a), EntityId::from_bytes(b));
        let (c, message, decision) = (id(3), id(4), id(5));
        let known = Known {
            entities: vec![
                (a, Kind::Task),
                (b, Kind::Task),
                (c, Kind::Task),
                (message, Kind::Message),
                (decision, Kind::Decision),
            ],
            numbers: vec![(decision, 7)],
            former_ids: FormerIds::default(),
            answers: answers(&[]),
        };
        (known, [a, b, c, message, decision])
    }

    fn start(id: EntityId) -> String {
        id.to_base64().chars().take(8).collect()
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

    /// The address may name its scope by an id from before a renumbering, which the page asks the
    /// daemon about: "Create task" pressed meanwhile is refused, and any choice made is taken as it is.
    #[test]
    fn no_task_is_made_before_the_page_can_tell_which_scope_its_address_names() {
        let refused = chosen_scope(None).expect_err("no choice yet");
        assert!(refused.starts_with("the page cannot tell yet which scope"), "{refused}");
        for choice in [ScopeChoice::All, ScopeChoice::NoScope, ScopeChoice::Scope(id(6))] {
            assert_eq!(chosen_scope(Some(choice)), Ok(choice));
        }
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

    /// An id a task had before it was renumbered names the task, whole and by its first six
    /// characters, given the former ids that one read of those that start with what was typed
    /// answers; what it names must still be an entity the picker takes.
    #[test]
    fn a_former_id_typed_whole_or_by_its_first_six_characters_names_the_record() {
        let (held, [a, _, c, message, _]) = known();
        let cited = id(40).to_base64();
        let read =
            |record: EntityId| Known { former_ids: [(cited.clone(), record)].into_iter().collect(), ..held.clone() };
        assert_eq!(resolve(&cited, PART_OF, &read(c)), Ok(c), "whole");
        assert_eq!(resolve(&cited[..6], PART_OF, &read(c)), Ok(c), "its first six characters");
        let waits_on = Picked { chosen: vec![a], typed: cited[..8].into() };
        assert_eq!(picked(&waits_on, WAITS_ON, &read(c)), Ok(vec![a, c]), "beside what was chosen");
        // Before the daemon is asked, the id names nothing the page holds.
        assert!(resolve(&cited, PART_OF, &held).unwrap_err().contains("is not the id of a task this page holds"));
        assert!(resolve(&cited[..6], PART_OF, &held).unwrap_err().contains("no task has an id starting with"));
        // A former id of a message is no task's, in a picker that takes only tasks.
        let refused = resolve(&cited, PART_OF, &read(message)).unwrap_err();
        assert!(refused.contains("is not the id of a task this page holds"), "{refused}");
        assert_eq!(resolve(&cited[..6], CAME_FROM, &read(message)), Ok(message), "where a message is taken");
    }

    /// An id is read only against lists that have loaded, since one still loading, or that failed, may
    /// lack a record whose id starts so too, or the record of a whole id: of the kinds the picker takes
    /// and, for a name that may be a decision's number, of the decisions. A name the page has the one
    /// answer to is not held up, nor a form in which none is typed.
    #[test]
    fn an_id_is_refused_while_a_list_that_may_have_another_answer_to_it_has_not_loaded() {
        let (held, [_, _, c, ..]) = known();
        let cited = id(40).to_base64();
        let known = |but: &[(Kind, Answer)]| Known {
            former_ids: [(cited.clone(), c)].into_iter().collect(),
            answers: answers(but),
            ..held.clone()
        };
        let failed = Answer::Failed("the daemon refused the query".into());
        let unloaded = [(Answer::Waiting, "are still loading"), (failed, "the daemon refused the query")];
        for typed in [&start(c), &cited[..8]] {
            for (answer, why) in &unloaded {
                let messages = known(&[(Kind::Message, answer.clone())]);
                let refused = resolve(typed, CAME_FROM, &messages).expect_err("a message's id may start so too");
                assert!(refused.contains("the project's messages") && refused.contains(why), "{typed}: {refused}");
                assert_eq!(resolve(typed, PART_OF, &messages), Ok(c), "{typed}, where no message is taken");
                let tasks = known(&[(Kind::Task, answer.clone())]);
                let refused = resolve(typed, PART_OF, &tasks).expect_err("another task's id may start so too");
                assert!(refused.contains("the project's tasks") && refused.contains(why), "{typed}: {refused}");
            }
            assert_eq!(resolve(typed, CAME_FROM, &known(&[])), Ok(c), "{typed}, once they have loaded");
        }

        let none_loaded = known(&[Kind::Task, Kind::Message, Kind::Decision].map(|kind| (kind, Answer::Waiting)));
        for whole in [&c.to_base64(), &cited] {
            assert_eq!(resolve(whole, CAME_FROM, &none_loaded), Ok(c), "{whole} is an id of one record alone");
        }
        let unheld = id(60).to_base64();
        let refused = resolve(&unheld, PART_OF, &known(&[(Kind::Task, Answer::Waiting)])).unwrap_err();
        assert!(refused.contains("the project's tasks are still loading"), "it may be a task on its way: {refused}");
        let refused = resolve(&unheld, PART_OF, &known(&[])).unwrap_err();
        assert!(refused.contains("is not the id of a task this page holds"), "{refused}");
        let filled = Filled { title: "Cap the retry delay".into(), ..Filled::default() };
        assert!(spec(&filled, &none_loaded, ScopeChoice::All).is_ok(), "no name is typed");

        let numbered: EntityId = format!("D12345{}", "A".repeat(37)).parse().unwrap();
        let with_numbered = |but: &[(Kind, Answer)]| Known { entities: vec![(numbered, Kind::Task)], ..known(but) };
        assert_eq!(resolve("D12345", PART_OF, &with_numbered(&[])), Ok(numbered), "no decision has the number");
        let refused = resolve("D12345", PART_OF, &with_numbered(&[(Kind::Decision, Answer::Waiting)]));
        assert!(refused.clone().is_err_and(|why| why.contains("the project's decisions are still")), "{refused:?}");
    }

    /// The page's lists may change while the daemon is asked about a name: the name is read against
    /// what they hold once it has answered.
    #[test]
    fn a_typed_name_is_read_against_what_the_page_holds_once_the_daemon_has_answered() {
        let (after, [a, ..]) = known();
        let before = Known { entities: vec![(a, Kind::Task)], ..after.clone() };
        let shared: String = a.to_base64().chars().take(6).collect();
        assert_eq!(resolve(&shared, PART_OF, &before), Ok(a), "the start of one task's id alone");
        let holds = RefCell::new(before);
        let read = block_on(known_by(
            &[&shared],
            || holds.borrow().clone(),
            async |asked: &[&str]| {
                assert_eq!(asked, [&shared]);
                holds.replace(after);
                Ok(FormerIds::default())
            },
        ))
        .unwrap();
        let refused = resolve(&shared, PART_OF, &read).expect_err("two tasks' ids start so");
        assert!(refused.contains("starts the ids of 2 entities"), "{refused}");
    }

    /// A picker takes the project's records alone, and refuses one of another project in the same
    /// words by the id it has now and by one it had before it was renumbered, typed whole or by its
    /// start. The daemon is asked for this project's former ids, among which that one is not; were
    /// it told of, the record it names would still be none the page holds.
    #[test]
    fn a_record_of_another_project_is_refused_alike_by_its_id_and_by_one_it_had_before() {
        let (held, _) = known();
        let theirs = id(50);
        let (now, cited) = (theirs.to_base64(), id(40).to_base64());
        let told = Known { former_ids: [(cited.clone(), theirs)].into_iter().collect(), ..held.clone() };
        for slot in [PART_OF, WAITS_ON, CAME_FROM, MOTIVATED_BY] {
            for (chars, why) in
                [(now.len(), "is not the id of a"), (8, "has an id starting with"), (6, "starting with")]
            {
                let refused = |typed: &str, known: &Known| {
                    let typed = &typed[..chars];
                    resolve(typed, slot, known).expect_err("another project's").replace(typed, "<typed>")
                };
                let by_its_id = refused(&now, &held);
                assert!(by_its_id.contains(why), "{}: {by_its_id}", slot.name);
                assert_eq!(refused(&cited, &held), by_its_id, "{}", slot.name);
                assert_eq!(refused(&cited, &told), by_its_id, "{}, told of the former id", slot.name);
            }
        }
    }

    /// A typed name is handed to the read of the project's former ids only when nothing the page
    /// holds answers it: not a blank, nor the number of a decision the page holds, nor the whole id
    /// of an entity it holds; the start of an id is handed on even where an entity's id starts so.
    /// What is handed on is not yet what the daemon is asked: that read asks only about a name
    /// that may be an id, so not about `D8`, the number of a decision the page does not hold.
    #[test]
    fn a_typed_name_is_handed_to_the_read_of_former_ids_only_when_nothing_the_page_holds_answers_it() {
        let (held, [a, .., decision]) = known();
        let (whole, cited) = (a.to_base64(), id(40).to_base64());
        let typed = ["D7", " D7 ", &whole, &start(decision), "D8", &start(a), &cited, &cited[..6], " "];
        assert_eq!(held.unanswered(&typed), vec![&start(decision), "D8", &start(a), &cited, &cited[..6]]);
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

    #[test]
    fn in_a_picker_of_one_the_typed_name_takes_the_place_of_the_choice() {
        let (known, [a, _, c, message, _]) = known();
        let one = Picked { chosen: vec![a], typed: start(c) };
        assert_eq!(picked(&one, PART_OF, &known), Ok(vec![c]));
        assert_eq!(picked(&Picked { chosen: vec![c], typed: " ".into() }, PART_OF, &known), Ok(vec![c]));
        assert_eq!(picked(&Picked { chosen: vec![a], typed: start(message) }, CAME_FROM, &known), Ok(vec![message]));
        assert_eq!(picked(&Picked::default(), CAME_FROM, &known), Ok(vec![]));
    }

    /// A picker takes exactly the kinds of target `fwd task create` accepts for the picker's
    /// relation from the new task (the kinds `ops::ends_refused` lets through), so that nothing it
    /// offers ends in the command's refusal. Neither the came-from nor the motivated-by picker
    /// takes a decision, then (task 5bJv0xvq): a decision's number, the start of its id or its
    /// whole id typed into either is refused, and the refusal names the picker.
    #[test]
    fn a_picker_takes_what_its_relation_joins_a_task_to_so_none_takes_a_decision() {
        use fwd_core::model::RelationKind;
        let every = [
            Kind::Task,
            Kind::Message,
            Kind::Decision,
            Kind::Scope,
            Kind::Anchor,
            Kind::Relation,
            Kind::Notification,
            Kind::Principal,
        ];
        let (new, target) = (id(1), id(2));
        for (slot, relation) in [
            (PART_OF, RelationKind::SubtaskOf),
            (WAITS_ON, RelationKind::DependsOn),
            (CAME_FROM, RelationKind::DiscoveredFrom),
            (MOTIVATED_BY, RelationKind::MotivatedBy),
        ] {
            let accepted: Vec<Kind> = every
                .into_iter()
                .filter(|kind| ops::ends_refused(relation, (new, Some(Kind::Task)), (target, Some(*kind))).is_none())
                .collect();
            assert_eq!(slot.kinds, accepted, "{}", slot.name);
            assert!(!slot.kinds.contains(&Kind::Decision), "{}", slot.name);
        }
        let (known, [.., decision]) = known();
        for slot in [CAME_FROM, MOTIVATED_BY] {
            for (typed, why) in [
                ("D7".to_string(), "names a decision"),
                (start(decision), "no task, message has an id starting with"),
                (decision.to_base64(), "is not the id of a task or message this page holds"),
            ] {
                let refused = picked(&Picked { chosen: vec![], typed: typed.clone() }, slot, &known).unwrap_err();
                assert!(
                    refused.starts_with(&format!("{}: ", slot.name)) && refused.contains(why),
                    "{typed}: {refused}"
                );
            }
        }
    }
}
