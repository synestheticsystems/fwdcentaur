//! The inbox's card: everything the acting principal was notified of about one conversation, one
//! task or one decision, as one card, so one event (a question answered and a task filed from it)
//! reads as one thing rather than as two cards rendering the same thread (Daniel, 2026-09-26).
//! The card is headed by one line per notification, newest first, each saying in words why it is
//! in this inbox and naming what it is about (`fwd_core::reason`). Beneath them the card mounts,
//! once, the row of what its notifications point into (`thread.rs`): the first message of the
//! conversation, with the replies beneath it and the task filed from one of them as a lozenge on
//! that reply's row; else the task or the decision. A card about a task shows, when a review or a
//! proposal is among its notifications, the task's done-when and evidence, or its why and what,
//! beneath the task's row. Mark read and Dismiss act on every notification of the card. The card
//! is selected and worked from the keyboard as `cards.rs` describes. On another principal's inbox,
//! shown to read (`whose.rs`), the lines say why each notification is in their inbox as they would
//! read it, "you" being them, and Mark read and Dismiss are disabled, saying why on hover.
//!
//! A notification that collects what one author did on one task (D95; `fwd_core::routing::Batch`)
//! belongs on the task's card, whose row opens the task, and lists its items beneath its line,
//! newest last: each step as the lozenge of what it is, with the first line of each comment on its
//! highlight beside it, and each other comment by its first line, in the order `fwd inbox` lists
//! them too (`fwd_core::reason::batch_entries`). Reading the card reads the notification, which
//! ends the batch: what the author does next starts another.

use crate::cards::{id_at, Item, Page};
use crate::lozenges::{self, Target};
use crate::referents::{Mode, Models};
use crate::thread::{self, Model};
use crate::{fmt, message_row, modes, references, store, task_row, whose};
use ankurah::EntityId;
use fwd_core::model::{MessagePriority, NotificationStatus, NotificationType, NotificationView};
use fwd_core::ops;
use fwd_core::reason::{self, BatchEntry, DecisionFacts, Held, MessageFacts, Named, Names, Part, RelationFacts};
use fwd_core::routing::Batch;
use leptos::prelude::*;
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::hash::Hash;

/// Where a notification belongs on the page: the card it shares with every notification that
/// points into the same place (`key`), and the row that card mounts (the entity and its model),
/// when there is one the page draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub key: EntityId,
    pub root: Option<(EntityId, Model)>,
}

/// The batch a notification holds when its card lists it (`reason::listed`): several items, or a
/// step alone. A single comment's card is its conversation's, as before batches existed.
fn listed(n: &NotificationView) -> Option<Batch> {
    let originator: Value = n.originator().map(Into::into).unwrap_or(Value::Null);
    reason::listed(&originator)
}

/// The entity a notification is about, as its card shows it: the task a batch it lists is about;
/// the decision a proposal, a repeal or a supersession is about (its reason shows among its
/// comments); else the message behind the notification (a comment on a decision among them); else
/// the task or the decision it names.
fn about(n: &NotificationView) -> Option<(EntityId, Model)> {
    if let Some(batch) = listed(n) {
        return Some((batch.task, Model::Task));
    }
    let notification_type = n.notification_type().ok();
    let target: Value = n.target().map(Into::into).unwrap_or(Value::Null);
    let originator: Value = n.originator().map(Into::into).unwrap_or(Value::Null);
    let target_id = id_at(&target["id"]);
    match (target["type"].as_str(), target_id) {
        (Some("Decision"), Some(decision)) if notification_type != Some(NotificationType::DecisionCommented) => {
            Some((decision, Model::Decision))
        }
        _ => id_at(&originator["message_id"]).map(|m| (m, Model::Message)).or(
            match (target["type"].as_str(), target_id) {
                (Some("Task"), Some(task)) => Some((task, Model::Task)),
                (Some("Decision"), Some(decision)) => Some((decision, Model::Decision)),
                _ => None,
            },
        ),
    }
}

/// Where a notification belongs. A message is followed to its thread's first message, so the
/// notifications pointing into one conversation (a question, the replies to it, the task filed
/// from it, which names the message it came from) share a card; a notification about a task or a
/// decision alone, or a batch of what one author did on a task, shares the card of that task or
/// decision; one about nothing the page draws (a proposed relation) has a card of its own.
pub fn place(n: &NotificationView) -> Place {
    match about(n) {
        Some((message, Model::Message)) => {
            let first =
                store::message(message).and_then(|(_, (said, ..))| message_row::thread_root(&said)).unwrap_or(message);
            Place { key: first, root: Some((first, Model::Message)) }
        }
        Some((id, model)) => Place { key: id, root: Some((id, model)) },
        None => {
            let target: Value = n.target().map(Into::into).unwrap_or(Value::Null);
            Place { key: id_at(&target["id"]).unwrap_or(n.id()), root: None }
        }
    }
}

/// One notification, as the page groups them into cards.
#[derive(Clone, Copy, Debug)]
pub struct Entry<K> {
    pub id: K,
    /// The card it belongs on.
    pub key: K,
    /// When it last changed: when it was made, or when the last item joined its batch
    /// (`ops::notification_time`), so a batch that grew lists as new.
    pub at: i64,
}

/// The cards `entries` make, each with its notifications newest first, the cards newest first by
/// their newest notification (then by key, so every client lists them alike).
pub fn group<K: Copy + Ord + Hash>(entries: &[Entry<K>]) -> Vec<(K, Vec<K>)> {
    let mut by_key: HashMap<K, Vec<(i64, K)>> = HashMap::new();
    for e in entries {
        by_key.entry(e.key).or_default().push((e.at, e.id));
    }
    let mut cards: Vec<(i64, K, Vec<K>)> = by_key
        .into_iter()
        .map(|(key, mut members)| {
            members.sort_by_key(|(at, id)| (Reverse(*at), *id));
            (members[0].0, key, members.into_iter().map(|(_, id)| id).collect())
        })
        .collect();
    cards.sort_by_key(|(newest, key, _)| (Reverse(*newest), *key));
    cards.into_iter().map(|(_, key, members)| (key, members)).collect()
}

/// One card of the inbox: its key, the row it mounts, and its notifications, newest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub key: EntityId,
    pub root: Option<(EntityId, Model)>,
    pub members: Vec<EntityId>,
}

/// The cards the notifications `keep` accepts make.
pub fn cards(notifications: &[NotificationView], keep: impl Fn(&NotificationView) -> bool) -> Vec<Card> {
    let mut roots = HashMap::new();
    let entries: Vec<Entry<EntityId>> = notifications
        .iter()
        .filter(|n| keep(n))
        .map(|n| {
            let place = place(n);
            roots.insert(place.key, place.root);
            Entry { id: n.id(), key: place.key, at: ops::notification_time(n) }
        })
        .collect();
    group(&entries)
        .into_iter()
        .map(|(key, members)| Card { key, root: roots.get(&key).copied().flatten(), members })
        .collect()
}

/// The names a sentence mentions, from the page's store, each record of another project with that
/// project's name after it, as `fwd inbox` names it (`fwd_core::reason::fetch`): read inside a
/// closure, the sentence redraws as the names arrive or change.
struct StoreNames;

impl Names for StoreNames {
    fn handle(&self, principal: EntityId) -> Option<String> {
        store::principal(principal).map(|p| store::named(p.handle().unwrap_or_default(), &p))
    }
    fn task_title(&self, id: EntityId) -> Option<String> {
        store::task(id).map(|(t, (title, ..))| store::named(title.title().unwrap_or_default(), &t))
    }
    fn decision(&self, id: EntityId) -> Option<DecisionFacts> {
        store::decision(id).map(|(d, title)| DecisionFacts {
            number: d.number().unwrap_or(0),
            title: title.title().unwrap_or_default(),
            elsewhere: store::elsewhere(&d).map(|project| project.name),
        })
    }
    fn scope_name(&self, id: EntityId) -> Option<String> {
        store::scope(id).map(|(s, title)| store::named(title.title().unwrap_or_default(), &s))
    }
    fn anchor(&self, id: EntityId) -> Option<(String, Option<(i64, i64)>)> {
        let a = store::anchor(id)?;
        Some((a.path().ok()?, fwd_core::ops::lines_of(&a).ok()?))
    }
    fn message(&self, id: EntityId) -> Option<MessageFacts> {
        store::message(id).map(|m| MessageFacts::of(&m))
    }
    fn relation(&self, id: EntityId) -> Option<RelationFacts> {
        let r = store::relation(id)?;
        Some(RelationFacts { kind: r.stored_kind().ok()?, from: r.from_id().ok()?, to: r.to_id().ok()? })
    }
}

/// The names `names` finds, each asked for by the id its record has now, which `current` gives. A
/// sentence quotes the first words of a thread, whose text may name a record by an id it had
/// before it was renumbered, and `fwd inbox` names that record too (`fwd_core::reason::fetch`).
/// An intention's title is not among them: the page holds no intention, so the daemon would be
/// asked which one an id names now for nothing, and the sentence says "an intention".
struct ByPresentId<N> {
    names: N,
    current: fn(EntityId) -> EntityId,
}

/// Where the page's sentences find their names.
const NAMES: ByPresentId<StoreNames> = ByPresentId { names: StoreNames, current: store::current };

impl<N: Names> Names for ByPresentId<N> {
    fn handle(&self, principal: EntityId) -> Option<String> {
        self.names.handle((self.current)(principal))
    }
    fn task_title(&self, id: EntityId) -> Option<String> {
        self.names.task_title((self.current)(id))
    }
    fn decision(&self, id: EntityId) -> Option<DecisionFacts> {
        self.names.decision((self.current)(id))
    }
    fn scope_name(&self, id: EntityId) -> Option<String> {
        self.names.scope_name((self.current)(id))
    }
    fn anchor(&self, id: EntityId) -> Option<(String, Option<(i64, i64)>)> {
        self.names.anchor((self.current)(id))
    }
    fn message(&self, id: EntityId) -> Option<MessageFacts> {
        self.names.message((self.current)(id))
    }
    fn relation(&self, id: EntityId) -> Option<RelationFacts> {
        self.names.relation((self.current)(id))
    }
}

/// What a notification says of why it was made, which its sentence is told from.
struct NotificationFacts {
    notification_type: NotificationType,
    target: Value,
    originator: Value,
}

impl NotificationFacts {
    /// What `n` says; none while its type cannot be read.
    fn of(n: &NotificationView) -> Option<NotificationFacts> {
        Some(NotificationFacts {
            notification_type: n.notification_type().ok()?,
            target: n.target().map(Into::into).unwrap_or(Value::Null),
            originator: n.originator().map(Into::into).unwrap_or(Value::Null),
        })
    }

    /// Why the notification is in `me`'s inbox, naming `reply` as the one to answer by, where there
    /// is one (`reason::sentence`). It takes names asked for by present ids alone, so that no
    /// sentence of the page misses a record named by an id it had before.
    fn sentence<N: Names>(&self, names: &ByPresentId<N>, me: EntityId, reply: Option<EntityId>) -> Vec<Part> {
        reason::sentence(names, me, reply, self.notification_type, &self.target, &self.originator)
    }
}

/// Why the notification `n` is in `me`'s inbox, as plain words (for reading aloud), without the
/// line's `fwd reply` and the notification's id, which help no listener.
pub fn sentence(me: EntityId, n: &NotificationView) -> String {
    NotificationFacts::of(n).map(|facts| reason::plain(&facts.sentence(&NAMES, me, None))).unwrap_or_default()
}

/// A sentence drawn for the page: the tasks and decisions it names lead to them, and what a
/// quoted message names in its text reads as words.
fn parts_view(parts: Vec<Part>) -> Vec<AnyView> {
    parts
        .into_iter()
        .map(|part| match part {
            Part::Text(text) => references::plain(&text).into_any(),
            Part::Name { kind: Named::Task, id, text } => {
                view! { <a class="name" href=move || lozenges::href(Target::Task(id))>{text}</a> }.into_any()
            }
            Part::Name { kind: Named::Decision, id, text } => {
                view! { <a class="name" href=move || lozenges::href(Target::Decision(id))>{text}</a> }.into_any()
            }
            Part::Name { kind: Named::Anchor, text, .. } => view! { <span class="name mono">{text}</span> }.into_any(),
            Part::Name { text, .. } => view! { <span class="name">{text}</span> }.into_any(),
        })
        .collect()
}

/// A batch's items beneath its line, in the order `fwd inbox` lists them too
/// (`reason::batch_entries`): a step as the lozenge of what it is, with each comment on its
/// highlight beside it as the comment's list item; any other comment as its list item, after the
/// lozenge of the highlight it is on.
fn batch_view(batch: Batch) -> AnyView {
    let held: Vec<Held<EntityId>> = batch.items.iter().map(Held::from).collect();
    let on = |message: EntityId| {
        let (_, (_, _, routing)) = store::message(message)?;
        routing.anchor().ok().flatten()?.id().ok()
    };
    let entries = Memo::new(move |_| reason::batch_entries(&held, on));
    let comment =
        |message: EntityId| modes::draw(Mode::Embedded, Mode::ListItem, message, &Models::one(Model::Message));
    let drawn = move || {
        entries
            .get()
            .into_iter()
            .map(|entry| match entry {
                BatchEntry::Step { step, comments } => view! {
                    <li>
                        {move || modes::draw(Mode::Embedded, Mode::Lozenge, step, &modes::models_of(step))}
                        {comments.into_iter().map(comment).collect::<Vec<_>>()}
                    </li>
                }
                .into_any(),
                BatchEntry::Comment { message, on } => view! {
                    <li>
                        {on.map(|highlight| modes::draw(Mode::Embedded, Mode::Lozenge, highlight, &Models::one(Model::Anchor)))}
                        {comment(message)}
                    </li>
                }
                .into_any(),
            })
            .collect::<Vec<_>>()
    };
    view! { <li class="why-batch"><ul class="batch-items">{drawn}</ul></li> }.into_any()
}

/// Whether a notification is about a question, or about a reply in the thread of one, which decides whether
/// its line says a priority, and in which words.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Concerns {
    /// A message that asks someone.
    Question,
    /// Another message of a thread whose first message asks someone.
    ReplyToQuestion,
    /// A message of any other thread, or no message.
    Other,
}

impl Concerns {
    /// What a notification concerns: `message` is the message it is about, if it is about one, and `first`
    /// the first message of that one's thread, none where it is the first itself. `asks` says of a message
    /// whether it asks someone.
    fn of(message: Option<EntityId>, first: Option<EntityId>, asks: impl Fn(EntityId) -> bool) -> Concerns {
        if message.is_some_and(&asks) {
            Concerns::Question
        } else if first.is_some_and(asks) {
            Concerns::ReplyToQuestion
        } else {
            Concerns::Other
        }
    }
}

/// When a notification of `priority` was made, `ago`, and how urgent it is. One about a question holds a copy
/// of the question's own priority (`fwd_core::routing::bring_priority_to_notifications`), so its line says it
/// in the word that the question's row says it in, beneath it on the card. One about a reply holds a number
/// that nothing keeps equal to the question's, so its line leaves the priority to the question's row.
fn when_and_how_urgent(ago: &str, priority: Option<MessagePriority>, concerns: Concerns) -> String {
    let urgency = priority.and_then(|priority| match concerns {
        Concerns::Question => Some(fmt::question_priority_label(priority).to_string()),
        Concerns::ReplyToQuestion => None,
        Concerns::Other => Some(priority.to_string()),
    });
    urgency.map_or_else(|| ago.to_string(), |urgency| format!("{ago} · {urgency}"))
}

/// One notification's line at the head of its card: why it is in `me`'s inbox, and for a message
/// that its recipient answers inside the message's thread how to answer it there, `fwd reply` and
/// the notification's id (`reason::sentence`), when `reader`, the principal the page acts as, is
/// that recipient (`reason::reply_id`), then when and how urgent; and beneath it, for a batch, the
/// items it holds.
fn reason_line(me: EntityId, reader: EntityId, n: &NotificationView) -> AnyView {
    let reply = n.recipient().ok().and_then(|recipient| reason::reply_id(n.id(), recipient.id().ok()?, Some(reader)));
    let facts = NotificationFacts::of(n);
    let unread = n.status().ok() == Some(NotificationStatus::Unread);
    let (ago, priority) = (fmt::ago(ops::notification_time(n)), n.priority().ok());
    let message = about(n).filter(|(_, model)| *model == Model::Message).map(|(id, _)| id);
    let concerns = Memo::new(move |_| {
        let first = message.and_then(store::message).and_then(|(_, (said, ..))| message_row::thread_root(&said));
        Concerns::of(message, first, message_row::is_question)
    });
    let meta = move || when_and_how_urgent(&ago, priority, concerns.get());
    let kind = facts.as_ref().map(|f| f.notification_type.to_string().replace('_', " ")).unwrap_or_default();
    // Worked out again as what it names arrives or changes, and drawn again only when its words do.
    let parts = Memo::new(move |_| facts.as_ref().map(|facts| facts.sentence(&NAMES, me, reply)));
    let words = move || parts.get().map(parts_view);
    view! {
        <li class="why-line" class:unread=unread title=kind>
            <span class="sentence">{words}</span>
            <span class="meta">{meta}</span>
        </li>
        {listed(n).map(batch_view)}
    }
    .into_any()
}

#[component]
pub fn NotificationCard(
    key: EntityId,
    root: Option<(EntityId, Model)>,
    cards: Memo<Vec<Card>>,
    page: Page,
) -> impl IntoView {
    let item = Item::Thread(key);
    // Whose inbox the card is in: its lines say why each notification is there as its owner reads
    // it, "you" being them.
    let owner = page.whose;
    let members = Memo::new(move |_| {
        cards.with(|all| all.iter().find(|c| c.key == key).map(|c| c.members.clone()).unwrap_or_default())
    });
    // The card's notifications, newest first, each looked up by its id: a memo, so that a change
    // to a notification on another card redraws nothing here, while the closures below read the
    // fields of these, so that a change to one of them redraws this card alone (task GEQEKfUd).
    let shown = Memo::new(move |_| {
        members.with(|ids| ids.iter().filter_map(|id| page.notifications.get(*id)).collect::<Vec<_>>())
    });
    let unread = move || shown.with(|ns| ns.iter().any(|n| n.status().ok() == Some(NotificationStatus::Unread)));
    let selected = Memo::new(move |_| page.selected.get() == Some(item));
    let lines = move || shown.with(|ns| ns.iter().map(|n| reason_line(owner, page.thread.me, n)).collect::<Vec<_>>());
    // What a reviewer or an approver needs, beneath the task's row.
    let fields = Memo::new(move |_| {
        shown.with(|ns| task_row::Field::for_notifications(ns.iter().filter_map(|n| n.notification_type().ok())))
    });
    let mut hooks = page.hooks(item, None);
    hooks.task_fields = Some(fields.into());
    let status_all = move |status: NotificationStatus| {
        let ids = page
            .on_card(key)
            .into_iter()
            .filter(|n| match status {
                NotificationStatus::Read => n.status().ok() == Some(NotificationStatus::Unread),
                _ => n.status().ok() != Some(status),
            })
            .map(|n| n.id())
            .collect();
        page.mark(ids, status, false);
    };
    // On another principal's inbox, shown to read, Mark read and Dismiss stay disabled and say why.
    let acts = page.acts();
    let reading =
        move || (!acts).then(|| whose::reading_inbox(&store::handle_of(owner), &store::handle_of(page.thread.me)));

    view! {
        <article class="notif" id=item.element_id() tabindex="-1"
            class:unread=unread class:selected=move || selected.get()>
            <ul class="why-lines">{lines}</ul>
            {root.map(|(entity, model)| thread::card_row(page.thread, key, entity, Models::one(model), hooks))}
            <div class="actions">
                {move || {
                    unread().then(|| {
                        view! {
                            <button class="btn" disabled=!acts title=reading
                                on:click=move |_| status_all(NotificationStatus::Read)>"Mark read"</button>
                        }
                    })
                }}
                <button class="btn subtle" disabled=!acts title=reading
                    on:click=move |_| status_all(NotificationStatus::Dismissed)>"Dismiss"</button>
            </div>
        </article>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fwd_core::model::{RelationKind, StoredRelationKind};
    use serde_json::json;

    fn e(id: u32, key: u32, at: i64) -> Entry<u32> {
        Entry { id, key, at }
    }

    #[test]
    fn one_card_per_place_newest_first() {
        // A question (key 1) answered at 30 and a task filed from it at 40; a review of a task
        // (key 2) at 35; a reply in another thread (key 3) at 10.
        let cards = group(&[e(10, 1, 20), e(11, 1, 30), e(12, 2, 35), e(13, 1, 40), e(14, 3, 10)]);
        assert_eq!(cards, vec![(1, vec![13, 11, 10]), (2, vec![12]), (3, vec![14])]);
    }

    #[test]
    fn cards_made_at_the_same_time_list_alike_everywhere() {
        let cards = group(&[e(21, 5, 7), e(20, 4, 7), e(22, 4, 7)]);
        assert_eq!(cards, vec![(4, vec![20, 22]), (5, vec![21])]);
    }

    /// Message 1 asks someone, message 3 answers it, and message 9 is message 3 forwarded in the same thread
    /// to someone who is to answer it. Message 5 answers message 4, a comment on a task. Each is told of at
    /// the priority a Blocker has.
    #[test]
    fn a_line_about_a_question_says_its_word_one_about_a_reply_to_it_none_and_any_other_its_own() {
        let asks = |message| [id(1), id(9)].contains(&message);
        for (what, message, first, says) in [
            ("the question", Some(1), None, "1h ago · Blocker"),
            ("a question asked in its thread", Some(9), Some(1), "1h ago · Blocker"),
            ("a reply to it", Some(3), Some(1), "1h ago"),
            ("a reply to a comment", Some(5), Some(4), "1h ago · now"),
            ("a comment", Some(4), None, "1h ago · now"),
            ("a task", None, None, "1h ago · now"),
        ] {
            let concerns = Concerns::of(message.map(id), first.map(id), asks);
            assert_eq!(when_and_how_urgent("1h ago", Some(MessagePriority::Now), concerns), says, "{what}");
        }
    }

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    fn named(n: u8) -> String {
        format!("[[{}]]", id(n).to_base64())
    }

    /// The records renumbered, in miniature: each of [`SmallStore`]'s had the id ten above its own
    /// before; every other id is its record's own.
    fn current(named: EntityId) -> EntityId {
        match named.to_bytes()[0] {
            n @ 11..=17 => id(n - 10),
            _ => named,
        }
    }

    /// The page's store in miniature, one record of each kind, found by its present id alone: the
    /// person 1, the task 2, the decision 3, the anchor 4, the scope 5, the message 6, which opens
    /// a thread, and the relation 7.
    struct SmallStore {
        opening: String,
    }

    impl Names for SmallStore {
        fn handle(&self, principal: EntityId) -> Option<String> {
            (principal == id(1)).then(|| "lead-sam".into())
        }
        fn task_title(&self, task: EntityId) -> Option<String> {
            (task == id(2)).then(|| "Retry".into())
        }
        fn decision(&self, decision: EntityId) -> Option<DecisionFacts> {
            let facts = || DecisionFacts { number: 12, title: "Use SQLite".into(), elsewhere: None };
            (decision == id(3)).then(facts)
        }
        fn anchor(&self, anchor: EntityId) -> Option<(String, Option<(i64, i64)>)> {
            (anchor == id(4)).then(|| ("docs/cli.md".into(), None))
        }
        fn scope_name(&self, scope: EntityId) -> Option<String> {
            (scope == id(5)).then(|| "sync".into())
        }
        fn message(&self, message: EntityId) -> Option<MessageFacts> {
            (message == id(6)).then(|| MessageFacts { content: self.opening.clone(), ..Default::default() })
        }
        fn relation(&self, relation: EntityId) -> Option<RelationFacts> {
            let kind = StoredRelationKind::Known(RelationKind::DependsOn);
            let facts = || RelationFacts { kind, from: id(2), to: id(2) };
            (relation == id(7)).then(facts)
        }
    }

    #[test]
    fn a_sentence_names_what_the_thread_it_quotes_names_by_ids_from_before_the_renumbering() {
        let says = |opening: String| {
            let names = ByPresentId { names: SmallStore { opening }, current };
            let facts = NotificationFacts {
                notification_type: NotificationType::Replied,
                target: json!({"type": "Message", "id": id(6).to_base64()}),
                originator: json!({"actor_id": id(1).to_base64(), "why": "thread"}),
            };
            reason::plain(&facts.sentence(&names, id(20), None))
        };
        let file = |n: u8| format!("[[{}@worktree]]", id(n).to_base64());
        // The same words, naming each record by its present id and by the id it had before.
        let now = says(format!("{}: {} by {}, {}?", named(1), named(2), named(3), file(4)));
        let before = says(format!("{}: {} by {}, {}?", named(11), named(12), named(13), file(14)));
        assert!(now.contains("“@lead-sam: Retry by D12, docs/cli.md on disk?”"), "{now}");
        assert_eq!(before, now);
    }

    #[test]
    fn a_name_of_each_other_kind_is_found_by_an_id_its_record_had_before() {
        let names = ByPresentId { names: SmallStore { opening: "it drops".into() }, current };
        assert_eq!(names.scope_name(id(15)).as_deref(), Some("sync"));
        assert_eq!(names.message(id(16)).map(|m| m.content).as_deref(), Some("it drops"));
        let kind = StoredRelationKind::Known(RelationKind::DependsOn);
        assert_eq!(names.relation(id(17)).map(|r| r.kind), Some(kind));
    }

    #[test]
    fn a_comment_on_an_intention_is_told_without_asking_which_intention_its_id_names() {
        let current = |named| {
            assert_ne!(named, id(8), "the page holds no intention's title to find by the answer");
            named
        };
        let names = ByPresentId { names: SmallStore { opening: String::new() }, current };
        let facts = NotificationFacts {
            notification_type: NotificationType::IntentionCommented,
            target: json!({"type": "Intention", "id": id(8).to_base64()}),
            originator: json!({"actor_id": id(1).to_base64()}),
        };
        let said = reason::plain(&facts.sentence(&names, id(20), None));
        assert_eq!(said, "lead-sam commented on an intention");
    }
}
