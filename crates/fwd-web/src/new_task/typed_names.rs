//! What the names stand for that a person types into the pickers of the new-task form: which kinds of
//! record each picker takes, what the page holds that a name may stand for, what the daemon is asked of
//! a name nothing of that answers, and when a name is refused, and why.

use crate::followed::Answer;
use crate::store;
use ankurah::error::RetrievalError;
use ankurah::EntityId;
use fwd_core::former_ids::FormerIds;
use fwd_core::ops::{self, Kind};
use fwd_core::rules;
use leptos::prelude::*;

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
pub(super) async fn known(typed: &[&str]) -> Result<Known, String> {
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

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::new_task::{spec, Filled};
    use crate::scope_filter::ScopeChoice;
    use futures::executor::block_on;
    use std::cell::RefCell;

    pub(in crate::new_task) fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// The page's lists of tasks, messages and decisions as the daemon has answered for them, but for
    /// those of `but`.
    fn answers(but: &[(Kind, Answer)]) -> Vec<(Kind, Answer)> {
        let answer =
            |kind| but.iter().find(|(of, _)| *of == kind).map_or(Answer::NotHeld, |(_, answer)| answer.clone());
        [Kind::Task, Kind::Message, Kind::Decision].map(|kind| (kind, answer(kind))).into()
    }

    /// Three tasks, a message and a decision, D7; the first two tasks' ids start alike.
    pub(in crate::new_task) fn known() -> (Known, [EntityId; 5]) {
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

    pub(in crate::new_task) fn start(id: EntityId) -> String {
        id.to_base64().chars().take(8).collect()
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
