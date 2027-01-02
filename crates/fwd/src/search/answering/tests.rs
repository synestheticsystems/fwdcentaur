use super::*;
use crate::search::ended::Ended;
use crate::search::made_up::daemon::{words, Folders, MadeUpDaemon, JOINED};
use crate::search::made_up::{acting_as, agent, command, notes, once_called, stamped, LEAD, NAMELESS};
use crate::search_records::made_up::two::{two, Two};
use crate::search_records::made_up::{fill, retitle, set_status, task};
use anyhow::Context;
use fwd_core::model::{MessagePriority, MessageStatus};
use fwd_core::ops::{self, MessageContext};
use fwd_core::search_contract::health::search_health::SearchSaid;
use fwd_core::search_contract::health::words_state::{WhyNotLevel, WordsLevel, WordsState};
use fwd_search::{Keeper, SearchIndex};
use std::io::{Seek, SeekFrom, Write};

/// Two projects, and the folders of the daemon that keeps the search index of both.
struct Quay {
    w: Two,
    folders: Folders,
}

impl Quay {
    async fn new() -> Result<Quay> {
        Ok(Quay { w: two().await?, folders: Folders::new()? })
    }

    /// Fills the search index from what the two projects hold now.
    async fn is_filled(&self) -> Result<()> {
        let mut index = SearchIndex::open(&self.folders.file())?;
        fill(&mut index, &[&self.w.alpha, &self.w.beta]).await?;
        Ok(index.name_keeper(&Keeper { instance_id: JOINED.into() })?)
    }

    /// A command in alpha of which nothing is known, which goes by these folders.
    async fn command(&self) -> Result<App> {
        self.by(command(&self.w.alpha, self.w.ines).await?)
    }

    fn by(&self, app: App) -> Result<App> {
        Ok(App { paths: self.folders.paths.clone(), ..app })
    }
}

fn asks(query: &str) -> SearchArgs {
    let limit = SearchOptions::default().limit;
    SearchArgs { query: query.to_owned(), limit, kinds: Vec::new(), all_projects: false, explain: false }
}

fn current() -> MadeUpDaemon {
    MadeUpDaemon::whose_words_are(words(WordsLevel::Current, None))
}

/// The lines of the answer to `asked`, where the words are current.
async fn answered(app: &App, asked: SearchArgs) -> Result<Vec<String>> {
    Ok(answer(app, &current(), &asked).await?.lines().map(str::to_owned).collect())
}

/// Each value of the words, and each reason that stands beside it, in an answer's first line or nowhere. What
/// ends a search at the same values is held beside `Ended`.
#[tokio::test]
async fn an_answer_says_first_how_the_words_stand_and_why() -> Result<()> {
    use WhyNotLevel::*;
    let quay = Quay::new().await?;
    task(&quay.w, "Count the lanterns").await?;
    quay.is_filled().await?;
    let app = quay.command().await?;
    let compared = "; the search index is being compared with the store since the daemon started, so the newest changes may be missing";
    let level = "was last level with it at 2000-02-29T12:00:00Z";
    let rows = [
        (WordsLevel::NotOpenYet, None, compared.to_owned()),
        (WordsLevel::NotOpenYet, Some(FolderHeld), compared.to_owned()),
        (WordsLevel::CatchingUp, None, compared.to_owned()),
        (WordsLevel::Current, None, String::new()),
        (WordsLevel::Behind, Some(NoRoom), format!("; the search index is behind the store, since there is too little room on the disk to write it, and {level}")),
        (WordsLevel::Behind, Some(LiveQueryNotOpen), format!("; the search index is behind the store, since the daemon does not hear of every change yet, and {level}")),
        (WordsLevel::Behind, Some(Failed), format!("; the search index is behind the store, since reading or writing it failed, and {level}")),
        (WordsLevel::Behind, Some(ViewInDoubt), format!("; the search index is behind the store, and {level}: the daemon cannot be sure that it sees every record, and brings the index level when it is next started")),
        (WordsLevel::Failed, Some(Failed), "; the search index is no longer kept, since reading or writing it failed, and was last level with the store at 2000-02-29T12:00:00Z".to_owned()),
    ];
    for (at, reason, said) in rows {
        let daemon = MadeUpDaemon::whose_words_are(words(at, reason));
        let answer = answer(&app, &daemon, &asks("lanterns")).await?;
        let first = answer.lines().next().context("no first line")?;
        let whole = format!("1 of 1 in alpha, for a searcher that is not known, in no scope{said}; words only: likeness is off, since fwd was built without an embedding model");
        assert_eq!(first, whole, "{at:?}, {reason:?}");
        assert!(answer.contains("Count the lanterns"), "{answer}");
        assert_eq!(daemon.asked(), 0, "{at:?}, {reason:?}");
    }
    let unreadable = WordsState { unreadable: 2, ..words(WordsLevel::Current, None) };
    let answer = answer(&app, &MadeUpDaemon::whose_words_are(unreadable), &asks("lanterns")).await?;
    assert!(answer.contains("; 2 records or ties of the store could not be read for search; words only"), "{answer}");
    Ok(())
}

/// Nothing at the opening or in the keeper's row tells of the damage: the search meets it as it looks for words.
#[tokio::test]
async fn damage_that_a_search_meets_in_the_middle_of_its_read_ends_it_with_no_line() -> Result<()> {
    let quay = Quay::new().await?;
    task(&quay.w, "Count the lanterns").await?;
    quay.is_filled().await?;
    let by_hand = quay.folders.by_hand()?;
    let page: u64 =
        by_hand.query_row("SELECT rootpage FROM sqlite_schema WHERE name = 'record'", [], |row| row.get(0))?;
    let size: u64 = by_hand.pragma_query_value(None, "page_size", |row| row.get(0))?;
    by_hand.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    drop(by_hand);
    let mut file = std::fs::OpenOptions::new().write(true).open(quay.folders.file())?;
    file.seek(SeekFrom::Start((page - 1) * size))?;
    file.write_all(&vec![0xff; size as usize])?;
    drop(file);

    let daemon = current();
    let error = answer(&quay.command().await?, &daemon, &asks("lanterns")).await.err().context("it was answered")?;
    assert!(matches!(error.downcast_ref(), Some(Ended::OfNoUse { .. })), "{error:#}");
    let (said, file) = (error.to_string(), quay.folders.file().display().to_string());
    assert!(said.starts_with(&format!("the search index {file} is damaged")), "{said}");
    assert!(said.ends_with(&quay.folders.paths.data_dir.display().to_string()), "{said}");
    assert_eq!(daemon.asked(), 0);
    Ok(())
}

/// No file is there, and the daemon that the command joined would keep none that it can read. Either would be told of a
/// query that can be searched for.
#[tokio::test]
async fn what_is_wrong_with_a_query_is_told_at_once_and_not_how_the_file_or_the_daemon_stands() -> Result<()> {
    let quay = Quay::new().await?;
    let app = quay.command().await?;
    let still_makes_it = MadeUpDaemon::whose_words_are(words(WordsLevel::NotOpenYet, None));
    let keeps_none = MadeUpDaemon::says(SearchSaid::NoField, || Ok(Some(SearchSaid::NoField)));
    for (query, wrong) in [("-- ??", "holds no word"), (&"rope ".repeat(401), "has 2005 characters")] {
        for daemon in [&still_makes_it, &keeps_none] {
            let error = answer(&app, daemon, &asks(query)).await.err().context("it was answered")?;
            assert!(error.is::<SearchError>(), "{error:#}");
            assert!(error.to_string().contains(wrong), "{error}");
            assert_eq!(daemon.asked(), 0, "it waited for the file");
        }
    }
    Ok(())
}

#[tokio::test]
async fn a_record_is_printed_as_it_stands_and_one_that_is_gone_is_counted() -> Result<()> {
    let quay = Quay::new().await?;
    let w = &quay.w;
    let counted = task(w, "Count the lanterns").await?;
    let about = MessageContext { task_id: Some(task(w, "Mend the nets").await?), ..Default::default() };
    let gone = ops::post_message(&w.alpha, w.ines, "Seven lanterns", MessagePriority::Next, about).await?;
    quay.is_filled().await?;
    retitle(&w.alpha, counted, "Count the lamps").await?;
    set_status(&w.alpha, gone, MessageStatus::Deleted).await?;
    let lines = answered(&quay.command().await?, asks("lanterns")).await?;
    assert!(lines.len() == 3 && lines[0].starts_with("1 of 2 in alpha"), "{lines:#?}");
    assert!(lines[1].contains("Count the lamps"), "{lines:#?}");
    assert_eq!(lines[2], "fwd: 1 record brought forward is no longer there");
    Ok(())
}

#[tokio::test]
async fn each_choice_narrows_or_widens_or_explains_and_none_is_as_the_crate_has_it() -> Result<()> {
    let quay = Quay::new().await?;
    let w = &quay.w;
    for at in 1..=7 {
        task(w, &format!("Count the lanterns of pier {at}")).await?;
    }
    let theirs =
        ops::create_task(&w.beta, w.omar, ops::CreateTask { title: "Hang lanterns".into(), ..Default::default() });
    theirs.await?;
    let about = MessageContext { task_id: Some(task(w, "Mend the nets").await?), ..Default::default() };
    ops::post_message(&w.alpha, w.ines, "Seven lanterns", MessagePriority::Next, about).await?;
    quay.is_filled().await?;
    let app = quay.command().await?;
    let first = |lines: &[String]| lines.first().cloned().unwrap_or_default();

    let usual = answered(&app, asks("lanterns")).await?;
    assert!(first(&usual).starts_with("6 of 8 in alpha"), "{usual:#?}");
    assert!(!usual.iter().any(|line| line.contains("Hang lanterns")), "{usual:#?}");

    let two = answered(&app, SearchArgs { limit: 2, ..asks("lanterns") }).await?;
    assert!(first(&two).starts_with("2 of 8 in alpha"), "{two:#?}");

    let comments = answered(&app, SearchArgs { kinds: vec![SearchedKind::Comment], ..asks("lanterns") }).await?;
    assert!(first(&comments).starts_with("1 of 1 in alpha, narrowed to comments, for "), "{comments:#?}");
    assert!(comments.len() == 2 && comments[1].contains("Seven lanterns"), "{comments:#?}");

    let all = answered(&app, SearchArgs { all_projects: true, limit: 20, ..asks("lanterns") }).await?;
    assert!(first(&all).starts_with("9 of 9 in every project, asked from alpha"), "{all:#?}");
    assert!(all.iter().any(|line| line.contains("Hang lanterns") && line.contains("beta")), "{all:#?}");

    let explained = answered(&app, SearchArgs { explain: true, ..asks("lanterns") }).await?;
    assert!(explained.len() > usual.len() + 5, "{explained:#?}");
    Ok(())
}

/// Nine of twelve records hold the one word, and three the other.
#[tokio::test]
async fn words_that_most_records_hold_are_looked_for_only_where_the_others_find_nothing() -> Result<()> {
    let quay = Quay::new().await?;
    for at in 1..=9 {
        task(&quay.w, &format!("Count the lanterns of boat {at}")).await?;
    }
    for what in ["Sweep", "Paint", "Measure"] {
        task(&quay.w, &format!("{what} the quay")).await?;
    }
    quay.is_filled().await?;
    let app = quay.command().await?;

    let both = answered(&app, asks("lanterns quay")).await?;
    assert!(both[0].starts_with("3 of 3 in alpha"), "{both:#?}");
    assert!(both[1..].iter().all(|line| line.ends_with(" the quay")), "{both:#?}");
    for (query, holding) in
        [("lanterns zebra", 9), ("lanterns \"at the quay\"", 9), ("lanterns", 9), ("the lanterns", 12)]
    {
        let found = answered(&app, asks(query)).await?;
        assert!(found[0].starts_with(&format!("6 of {holding} in alpha")), "{query}: {found:#?}");
        assert!(found.iter().any(|line| line.contains("Count the lanterns")), "{query}: {found:#?}");
    }
    Ok(())
}

#[tokio::test]
async fn a_query_finds_a_record_by_an_id_that_it_had_before() -> Result<()> {
    let quay = Quay::new().await?;
    let sails = task(&quay.w, "Mend the sails").await?;
    once_called(&quay.w.alpha, sails, "aZ-9_bQ7").await?;
    quay.is_filled().await?;
    let lines = answered(&quay.command().await?, asks("what became of aZ-9_bQ7?")).await?;
    assert!(lines.iter().any(|line| line.contains("Mend the sails")), "{lines:#?}");
    Ok(())
}

/// An agent is answered from where it stands. One of whom no principal is known is answered too, and nobody is made
/// for it.
#[tokio::test]
async fn whoever_asks_is_answered_from_where_they_stand_and_nothing_is_written_for_it() -> Result<()> {
    let quay = Quay::new().await?;
    let w = &quay.w;
    let lead = agent(&w.alpha, "quay-lead", LEAD).await?;
    let held =
        ops::create_task(&w.alpha, lead, ops::CreateTask { title: "Hang the lanterns".into(), ..Default::default() })
            .await?;
    ops::start(&w.alpha, lead, held, None).await?;
    quay.is_filled().await?;
    let principals = ops::principals(&w.alpha).await?.len();

    let as_the_lead = quay.by(stamped(&w.alpha, w.ines, LEAD, Some(lead)).await?)?;
    let lines = answered(&as_the_lead, asks("lanterns")).await?;
    assert!(lines[0].contains(", for quay-lead in no scope, with 1 task active"), "{lines:#?}");
    assert!(lines[1].contains("held by you"), "{lines:#?}");

    let nobody = quay.command().await?;
    let lines = answered(&nobody, asks("lanterns")).await?;
    assert!(lines[0].contains(", for a searcher that is not known, in no scope"), "{lines:#?}");

    let nameless = quay.by(stamped(&w.alpha, w.ines, NAMELESS, None).await?)?;
    let lines = answered(&nameless, asks("lanterns")).await?;
    assert!(lines[0].contains(", for an agent of your session that is not known by name,"), "{lines:#?}");
    assert!(lines[1].contains("held in your session by quay-lead"), "{lines:#?}");

    let person = quay.by(acting_as(command(&w.alpha, w.ines).await?, w.ines).await?)?;
    let lines = answered(&person, asks("lanterns")).await?;
    assert!(!lines[1].contains("held"), "{lines:#?}");

    for app in [&as_the_lead, &nobody, &nameless, &person] {
        assert_eq!(notes(app), [] as [String; 0]);
    }
    assert_eq!(ops::principals(&w.alpha).await?.len(), principals);
    Ok(())
}
