//! What fwd reads of a record whose parts have moved to components of their own. A read of several components passes
//! over a record that lacks one of them and says nothing of it, so each record of the former store is looked for in
//! each way that fwd reads a whole one.

use ankurah::signals::Peek;
use ankurah::View;
use ankurah_commons::records::{ClosedView, EditedView, TitleView};
use fwd_core::messages::{last_edit, written_at, MessageParts};
use fwd_core::model::*;
use fwd_core::project_graph::{text, Followed, RecordViews, Whose};

use super::*;
use crate::testing::converted::through_fwd;
use crate::testing::fixture::ToldHold;

type WholeMessage = (PlacementView, MessageParts);

/// Has fwd read each of `former` as an `R` in the list of its project, in the live query of it, by its id, and
/// followed from that id and from the one that it had. What `said` tells of it is each time what the former store has
/// under `properties`. Gives what the lists have beside those, each with its project.
pub(super) fn read_whole<R: RecordViews, const N: usize>(
    former: &[Former],
    properties: [&str; N],
    said: fn(&R) -> [Json; N],
) -> Vec<(EntityId, [Json; N])> {
    let of = |records: &[R]| -> BTreeMap<EntityId, [Json; N]> {
        records.iter().map(|record| (record.own().id(), said(record))).collect()
    };
    through_fwd(&FIXTURE.store(), |projects| async move {
        let mut listed = BTreeMap::new();
        for project in &projects {
            let of_the_project = of(&project.all().await.unwrap());
            let live = project.query_all::<R>().unwrap();
            live.wait_initialized().await.unwrap();
            assert_eq!(of(&live.peek()), of_the_project, "the live query beside the list");
            listed.extend(of_the_project.into_iter().map(|(id, said)| (id, (project.record(), said))));
        }
        for old in former {
            let (id, had, project) = (old.id(), old.record.id, project_of(&FIXTURE, &old.record.id, &projects));
            let expected = properties.map(|name| old.said(name));
            assert_eq!(listed.remove(&id), Some((project.record(), expected.clone())), "{had} in the list");
            assert_eq!(said(&project.get(id).await.unwrap()), expected, "{had} by its id");
            for followed in [id, had.to_base64().parse().unwrap()] {
                let Followed::Held { record, project: Whose::This, found } = project.follow(followed).await.unwrap()
                else {
                    panic!("{followed} leads to no such record of the project")
                };
                assert_eq!((record, said(&found)), (id, expected.clone()), "{had} followed from {followed}");
            }
        }
        listed.into_values().collect()
    })
}

#[test]
fn fwd_reads_each_scope_with_its_title() {
    let names = MadeStore::new();
    let scopes = former(&names, "scope");
    assert_eq!(scopes.len(), 3);
    let said = |(_, title): &(ScopeView, TitleView)| [json!(title.title().unwrap())];
    assert_eq!(read_whole(&scopes, ["title"], said), []);
}

#[test]
fn fwd_reads_each_decision_with_its_title() {
    let names = MadeStore::new();
    let decisions = former(&names, "decision");
    assert_eq!(decisions.len(), 4);
    let said = |(_, title): &(DecisionView, TitleView)| [json!(title.title().unwrap())];
    assert_eq!(read_whole(&decisions, ["title"], said), []);
}

#[test]
fn fwd_reads_each_task_with_all_that_it_says_in_components_of_the_commons() {
    let names = MadeStore::new();
    let tasks = former(&names, "task");
    assert_eq!(tasks.len(), 22);
    let said = |(_, (title, what, why, done_when, priority, labels)): &(TaskView, TaskParts)| {
        [
            json!(title.title().unwrap()),
            json!(text(what.description()).unwrap()),
            json!(text(why.reason()).unwrap()),
            json!(text(done_when.criteria()).unwrap()),
            json!(priority.priority().unwrap()),
            labels.labels().unwrap().into(),
        ]
    };
    assert_eq!(read_whole(&tasks, ["title", "what", "why", "done_when", "priority", "labels"], said), []);
}

#[test]
fn fwd_reads_each_message_with_its_text_its_author_and_its_time_and_beside_those_the_comments_of_holds_alone() {
    let names = MadeStore::new();
    let messages = former(&names, "message");
    assert_eq!(messages.len(), 27);
    let said = |(_, (message, written, _)): &WholeMessage| {
        [
            json!(text(message.content()).unwrap()),
            json!(written.by().unwrap().id().unwrap().to_base64()),
            json!(written_at(written).unwrap()),
        ]
    };
    let mut beside = read_whole(&messages, ["content", "author", "created"], said);
    let comment = |hold: ToldHold| {
        let project = FIXTURE.conversion.kinds.project_record_of(&hold.task).unwrap();
        let author = FIXTURE.new_id(&hold.author).to_base64();
        (FIXTURE.new_id(&project), [json!(hold.reason), json!(author), json!(hold.time)])
    };
    let mut told: Vec<_> = fixture::holds_told_of("migrated").into_iter().map(comment).collect();
    let by_time = |(_, [.., time]): &(EntityId, [Json; 3])| time.as_u64();
    beside.sort_by_key(by_time);
    told.sort_by_key(by_time);
    assert_eq!(beside, told);
}

#[test]
fn fwd_finds_the_messages_of_a_thread_by_the_message_that_it_began_with() {
    let names = MadeStore::new();
    let messages = former(&names, "message");
    let mut threads: BTreeMap<EntityId, BTreeSet<EntityId>> = BTreeMap::new();
    for message in &messages {
        if let Json::String(thread) = message.said("thread") {
            threads.entry(thread.parse().unwrap()).or_default().insert(message.id());
        }
    }
    assert_eq!(threads.values().map(BTreeSet::len).sum::<usize>(), 3);
    through_fwd(&FIXTURE.store(), |projects| async move {
        // Any project gives the messages of a thread, whichever wrote them.
        let project = &projects[0];
        for (first, messages) in threads {
            let found: Vec<WholeMessage> = project.messages_about("thread", first).await.unwrap();
            let found: BTreeSet<EntityId> = found.iter().map(|(placement, _)| placement.id()).collect();
            assert_eq!(found, messages, "{first}");
        }
    });
}

#[test]
fn fwd_reads_when_and_by_whom_a_message_was_edited_or_resolved_and_neither_of_any_other() {
    let names = MadeStore::new();
    let messages = former(&names, "message");
    let (mut edited, mut resolved) = (0, 0);
    through_fwd(&FIXTURE.store(), |projects| async move {
        for message in &messages {
            let project = project_of(&FIXTURE, &message.record.id, &projects);
            let (placement, _): WholeMessage = project.get(message.id()).await.unwrap();
            let edit = project.component_of::<EditedView>(&placement).await.unwrap();
            let (at, by) = edit.map(|edit| last_edit(&edit).unwrap()).unzip();
            let by = by.flatten().map(|by| by.to_base64());
            assert_eq!([json!(at), json!(by)], ["edited", "edited_by"].map(|name| message.said(name)));
            edited += usize::from(at.is_some());

            let closed = project.component_of::<ClosedView>(&placement).await.unwrap();
            let at = closed.as_ref().map(|closed| closed.closed().unwrap().unwrap().unix_millis());
            let by = closed.map(|closed| closed.by().unwrap().unwrap().id().unwrap().to_base64());
            assert_eq!([json!(at), json!(by)], ["resolved", "resolved_by"].map(|name| message.said(name)));
            resolved += usize::from(at.is_some());
        }
        assert_eq!((edited, resolved), (2, 1));
    });
}
