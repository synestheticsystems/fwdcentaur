use super::*;
use crate::search_records::made_up::two::two;
use crate::search_records::made_up::{
    as_it_stands, comment_by_hand, retitle, set_status, task, untitled_scope, untitled_task, ScratchIndex, WRITTEN_ON,
};
use crate::search_records::to_index::record::StoredRecord;
use fwd_core::model::{MessagePriority, MessageStatus};
use fwd_core::ops::{self, CreateDecision, CreateScope, CreateTask, MessageContext};
use fwd_core::rules::short_id;
use fwd_core::search_contract::health::words_state::{WordsLevel, WordsState};
use fwd_core::search_contract::likeness::LikenessOff;
use fwd_search::keeping::search_index::handed_in::record::VersionedRecord;
use fwd_search::search::lines;
use fwd_search::search::searcher::Searcher;
use fwd_search::search::{KeptWords, SearchOptions};
use fwd_search::{Keeper, SearchIndex};

/// The first line of an answer about lanterns, up to how many lines there are of how many.
const ASKED: &str = "in every project, asked from alpha, for a searcher that is not known, in no scope; \
                     words only: likeness is off, since fwd was built without an embedding model";

fn keeper() -> Keeper {
    Keeper { instance_id: "the-daemon-of-this-test".into() }
}

/// A search index filled whole from `graphs`, with [`keeper`] as the daemon that keeps it.
async fn kept_index(graphs: &[&ProjectGraph]) -> Result<ScratchIndex> {
    let mut scratch = ScratchIndex::filled_from(graphs).await?;
    scratch.index.name_keeper(&keeper())?;
    Ok(scratch)
}

/// The answer to a search of `index` for lanterns, asked from the project `project` in every one, by words
/// alone, as its lines.
fn searched_and_printed(index: &SearchIndex, project: &str, reader: &GraphReader) -> Result<String> {
    let state = WordsState { level: WordsLevel::Current, reason: None, last_level_ms: Some(0), unreadable: 0 };
    let kept = KeptWords { keeper: &keeper(), state: &state };
    let searcher = Searcher { project, scopes: &[], session: None };
    let options = SearchOptions { every_project: true, ..Default::default() };
    let answer = index.search("lanterns", &[], &kept, &searcher, &options, |_| Err(LikenessOff::NoEmbedder))?;
    Ok(lines::printed(&answer, reader, false)?)
}

/// Searches `index` for lanterns from `graph`'s project and prints the answer, both in the work a reader is
/// made for, into which the open search index is moved.
async fn lanterns(graph: &ProjectGraph, index: SearchIndex) -> Result<String> {
    let project = graph.record().to_base64();
    with_reader(graph, move |reader| searched_and_printed(&index, &project, reader)).await?
}

/// The daemon answers an MCP call on a worker of its runtime, which the body of a test is not on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_search_is_answered_and_printed_from_a_worker_of_a_running_runtime() -> Result<()> {
    let w = two().await?;
    let quay = CreateScope { title: "The quay".into(), ..Default::default() };
    let quay = ops::create_scope(&w.alpha, w.ines, quay).await?;
    let spec = CreateTask { title: "Count the lanterns".into(), scope: Some(quay), ..Default::default() };
    let counted = ops::create_task(&w.alpha, w.ines, spec).await?;
    let about = MessageContext { task_id: Some(counted), ..Default::default() };
    let text = "@ines met seven lanterns on the way";
    let comment = ops::post_message(&w.alpha, w.ines, text, MessagePriority::Next, about).await?;
    let spec =
        CreateDecision { title: "Lanterns are lit at dusk, the pier before the mole".into(), ..Default::default() };
    let decision = ops::create_decision(&w.beta, w.omar, spec).await?;
    let scratch = kept_index(&[&w.alpha, &w.beta]).await?;
    let index = scratch.opened_to_search()?;

    let graph = w.alpha.clone();
    let printed = tokio::spawn(async move { lanterns(&graph, index).await }).await??;
    let [counted, comment, decision] = [counted, comment, decision].map(|id| short_id(&id).to_string());
    let of_alpha = format!(
        "{counted} task open · scope The quay, not yours; your project: Count the lanterns · comment {comment}: @ines met \
         seven lanterns on the way"
    );
    let of_beta = format!(
        "{decision} decision accepted · project beta, not yours; governs the whole project: Lanterns are lit at \
         dusk, the pier before the mole"
    );
    assert_eq!(printed, format!("2 of 2 {ASKED}\n{of_alpha}\n{of_beta}\n"));
    Ok(())
}

#[tokio::test]
async fn a_record_deleted_since_the_search_index_was_filled_has_no_line_and_the_last_line_counts_it() -> Result<()> {
    let w = two().await?;
    let counted = task(&w, "Count the lanterns").await?;
    let deleted = comment_by_hand(&w, "Seven lanterns so far", None, None).await?;
    let scratch = kept_index(&[&w.alpha]).await?;
    set_status(&w.alpha, deleted, MessageStatus::Deleted).await?;

    let line = format!("{} task open · in no scope: Count the lanterns", short_id(&counted));
    let last = "fwd: 1 record brought forward is no longer there";
    assert_eq!(lanterns(&w.alpha, scratch.opened_to_search()?).await?, format!("1 of 2 {ASKED}\n{line}\n{last}\n"));
    Ok(())
}

#[tokio::test]
async fn a_record_whose_value_does_not_read_costs_its_own_line_and_not_the_answer() -> Result<()> {
    let w = two().await?;
    let counted = task(&w, "Count the lanterns").await?;
    let mut scratch = kept_index(&[&w.alpha]).await?;
    let scope = untitled_scope(&w).await?;
    let comment = comment_by_hand(&w, "Seven lanterns so far", None, Some(scope)).await?;
    let stored = StoredRecord::message(as_it_stands(&w.alpha, comment).await?)?;
    scratch.index.hand_in(&stored.versioned())?;
    // The search index keeps the words that a record had before its title stopped reading.
    let unread = untitled_task(&w).await?;
    let stored = StoredRecord::task(&w.alpha, as_it_stands(&w.alpha, counted).await?).await?;
    scratch.index.hand_in(&VersionedRecord { id: &unread.to_base64(), ..stored.versioned() })?;

    let printed = lanterns(&w.alpha, scratch.opened_to_search()?).await?;
    let [counted, comment, scope, unread] = [counted, comment, scope, unread].map(|id| short_id(&id));
    let mut lines: Vec<&str> = printed.lines().skip(1).collect();
    assert_eq!(lines.pop(), Some(&*format!("fwd: {unread} was brought forward and could not be read")), "{printed}");
    lines.sort_by_key(|line| !line.starts_with(&counted));
    assert_eq!(
        lines,
        [
            format!("{counted} task open · in no scope: Count the lanterns"),
            format!("{comment} comment {WRITTEN_ON} · scope {scope}, not yours: Seven lanterns so far"),
        ]
    );
    Ok(())
}

#[test]
fn a_read_that_failed_is_an_error_with_the_records_id_and_not_a_record_that_does_not_read() {
    let record = EntityId::random();
    let error = told(Err(NotRead::failed(record, "the title", "the store is gone"))).expect_err("it failed");
    assert!(error.to_string().starts_with(&record.to_base64()), "{error}");
    let fault = "it has no value";
    let read = told(Err(NotRead::Value { record, part: "the title", fault }));
    assert!(matches!(read, Ok(RecordRead::DoesNotRead)), "{read:?}");
}

/// The title `reader` gives of `record`, and none for one it has not.
fn title_by(reader: &GraphReader, record: EntityId) -> Result<Option<String>> {
    Ok(match reader.record(&record.to_base64()).map_err(anyhow::Error::from_boxed)? {
        RecordRead::There(record) => Some(record.title),
        RecordRead::NotThere | RecordRead::DoesNotRead => None,
    })
}

#[tokio::test]
async fn what_changes_while_one_answer_is_printed_stands_as_first_read_and_the_next_answer_has_it_new() -> Result<()> {
    let w = two().await?;
    let counted = task(&w, "Count the lanterns").await?;
    let deleted = comment_by_hand(&w, "Seven so far", None, None).await?;
    set_status(&w.alpha, deleted, MessageStatus::Deleted).await?;
    let (alpha, beta) = (w.alpha.clone(), w.beta.clone());

    // What a reader gives of the task, of the comment and of beta.
    let given = move |reader: &GraphReader| -> Result<_> {
        let beta = reader.project_title(&beta.record().to_base64()).map_err(anyhow::Error::from_boxed)?;
        Ok((title_by(reader, counted)?, title_by(reader, deleted)?, beta))
    };
    let first = given.clone();
    let renamed = w.beta.clone();
    let (before, after) = with_reader(&w.alpha, move |reader| -> Result<_> {
        let before = first(reader)?;
        Handle::current().block_on(async {
            retitle(&alpha, counted, "Count the lamps").await?;
            set_status(&alpha, deleted, MessageStatus::Active).await?;
            anyhow::Ok(renamed.rename("gamma").await?)
        })?;
        Ok((before, first(reader)?))
    })
    .await??;
    assert_eq!(before, (Some("Count the lanterns".into()), None, Some("beta".into())));
    assert_eq!(after, before);

    let next = with_reader(&w.alpha, given).await??;
    assert_eq!(next, (Some("Count the lamps".into()), Some(String::new()), Some("gamma".into())));
    Ok(())
}

#[tokio::test]
async fn a_record_that_did_not_read_stands_so_through_one_answer_and_the_next_has_it() -> Result<()> {
    let w = two().await?;
    let unread = untitled_task(&w).await?;
    let given = move |reader: &GraphReader| reader.record(&unread.to_base64()).map_err(anyhow::Error::from_boxed);
    let alpha = w.alpha.clone();
    let both = with_reader(&w.alpha, move |reader| -> Result<_> {
        let before = given(reader)?;
        Handle::current().block_on(retitle(&alpha, unread, "Count the lamps"))?;
        Ok([before, given(reader)?])
    })
    .await??;
    assert_eq!(both, [RecordRead::DoesNotRead, RecordRead::DoesNotRead]);
    let next = with_reader(&w.alpha, move |reader| title_by(reader, unread)).await??;
    assert_eq!(next.as_deref(), Some("Count the lamps"));
    Ok(())
}

#[tokio::test]
async fn an_id_that_does_not_parse_is_an_error_and_not_a_record_that_is_not_there() -> Result<()> {
    let w = two().await?;
    let (record, project) =
        with_reader(&w.alpha, |reader| (reader.record("no id").is_err(), reader.project_title("no id").is_err()))
            .await?;
    assert!(record && project);
    Ok(())
}

#[tokio::test]
async fn a_panic_in_the_work_is_an_error_that_says_what_it_said() -> Result<()> {
    let w = two().await?;
    let ended: Result<()> = with_reader(&w.alpha, |_| panic!("the lamp went out")).await;
    let said = format!("{:#}", ended.expect_err("the work panicked"));
    assert!(said.contains("the lamp went out"), "{said}");
    Ok(())
}
