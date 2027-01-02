//! A daemon over scratch folders, and what a test asks of it and of the files that search keeps.

// Not every suite asks all of it.
#![allow(dead_code)]

use crate::common::Scratch;
use ankurah::EntityId;
use anyhow::{bail, ensure, Result};
use fwd_core::daemon::{self, Autostart, Client, Found, Running};
use fwd_core::project::{self, NamedProject, Paths};
use fwd_core::search_contract::health::search_health::{SearchHealth, SearchSaid};
use fwd_core::search_contract::health::words_state::{WhyNotLevel, WordsLevel};
use fwd_core::search_contract::modules::embedded_text::EmbeddedText;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector::Vector;
use fwd_core::search_contract::modules::vector_index::{FillVectorIndex, RecordVector, VectorFacts};
use fwd_search::likeness::vector_table::{ModelInOrder, OpenedBy, VectorTable};
use fwd_search::SearchedKind;
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long a test waits for what must come: it only detects what never does.
pub(crate) const MINUTE: Duration = Duration::from_secs(60);

/// The folders of a daemon that hosts two projects, alpha and beta.
pub(crate) struct Hosted {
    pub(crate) scratch: Rc<Scratch>,
    pub(crate) paths: Paths,
    pub(crate) alpha: NamedProject,
    pub(crate) beta: NamedProject,
}

impl Hosted {
    pub(crate) fn new() -> Result<Hosted> {
        let scratch = Scratch::new()?;
        let free = fs4::available_space(scratch.path())?;
        let disk = scratch.path().display();
        ensure!(
            free >= 1 << 30,
            "the daemon fills search only with 1 GiB free on the disk of {disk}: {free} bytes are"
        );
        let paths = scratch.paths("run", "data");
        let named = |name| -> Result<NamedProject> {
            let root = scratch.path().join(name);
            std::fs::create_dir(&root)?;
            let options = project::InitOptions { name: Some(name), ..Default::default() };
            Ok(project::init(&paths, &root, options)?.0.project)
        };
        let (alpha, beta) = (named("alpha")?, named("beta")?);
        Ok(Hosted { scratch: Rc::new(scratch), paths, alpha, beta })
    }

    /// The same projects by another daemon, with the runtime folder `run` and the data folder `data`.
    pub(crate) fn by_another(&self, run: &str, data: &str) -> Hosted {
        let (scratch, paths) = (Rc::clone(&self.scratch), self.scratch.paths(run, data));
        Hosted { scratch, paths, alpha: self.alpha.clone(), beta: self.beta.clone() }
    }

    /// A client in `project` of the daemon, which this starts where none runs.
    pub(crate) async fn client(&self, project: &NamedProject) -> Result<Client> {
        let spawn = Autostart::Spawn { daemon_bin: PathBuf::from(env!("CARGO_BIN_EXE_fwd")) };
        daemon::ensure_daemon(&self.paths, project, spawn).await
    }

    /// Stops the daemon, which has its store open until then and closes it whatever search was at.
    pub(crate) async fn stop(&self) -> Result<()> {
        assert!(!self.beside_the_store()?.is_empty(), "the store is open");
        assert!(daemon::stop(&self.paths).await?);
        assert_eq!(self.beside_the_store()?, [] as [String; 0], "the store stands alone");
        Ok(())
    }

    /// Ends the daemon with no chance to do anything more.
    pub(crate) async fn kill(&self) -> Result<()> {
        self.signal("-9").await
    }

    /// Sends `signal` to the daemon, and waits until its process has ended.
    pub(crate) async fn signal(&self, signal: &str) -> Result<()> {
        let pid = self.running().await?.pf.pid.to_string();
        assert!(Command::new("kill").args([signal, &pid]).stdin(Stdio::null()).status()?.success());
        // The process holds its lifetime lock until it is gone.
        until(&format!("the daemon ends by {signal}"), || Ok(!daemon::daemon_alive(&self.paths)?)).await
    }

    /// The names of what stands beside the store. SQLite keeps the last writes there for as long as a store is open.
    pub(crate) fn beside_the_store(&self) -> Result<Vec<String>> {
        let mut beside = Vec::new();
        for file in std::fs::read_dir(&self.paths.data_dir)? {
            let name = file?.file_name().to_string_lossy().into_owned();
            if name.starts_with("store") && !name.ends_with(".sqlite") {
                beside.push(name);
            }
        }
        Ok(beside)
    }

    pub(crate) async fn running(&self) -> Result<Running> {
        match daemon::find(&self.paths).await? {
            Found::Answering(running) => Ok(running),
            other => bail!("the daemon answers: {other:?}"),
        }
    }

    /// What `/health` says of search, as a command reads it.
    pub(crate) async fn search(&self) -> Result<SearchHealth> {
        match self.running().await?.search {
            SearchSaid::Stands(search) => Ok(search),
            other => bail!("the daemon tells of search: {other:?}"),
        }
    }

    /// Waits until the words are current, and gives what is said of search then.
    pub(crate) async fn is_current(&self) -> Result<SearchHealth> {
        self.stands(WordsLevel::Current, None).await
    }

    /// Waits until the words are at `level` for the reason `why`, and gives what is said of search then.
    pub(crate) async fn stands(&self, level: WordsLevel, why: Option<WhyNotLevel>) -> Result<SearchHealth> {
        let deadline = Instant::now() + MINUTE;
        loop {
            let search = self.search().await?;
            if (search.words.level, search.words.reason) == (level, why) {
                return Ok(search);
            }
            assert!(Instant::now() < deadline, "the words are {level:?}, {why:?}: {search:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// What `select` gives of the file of words, each row by its first column, in order.
    pub(crate) fn select(&self, select: &str) -> Result<Vec<String>> {
        select_from(&self.paths.search_words_path(), select)
    }

    /// Waits until `select` gives `wanted` of the file of words.
    pub(crate) async fn comes_to_hold(&self, what: &str, select: &str, wanted: &[String]) -> Result<()> {
        let deadline = Instant::now() + MINUTE;
        loop {
            let found = self.select(select)?;
            if found == wanted {
                return Ok(());
            }
            assert!(Instant::now() < deadline, "{what}: {found:?}, and not {wanted:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// The file of words, for a test that writes it as another process.
    pub(crate) fn words(&self) -> Result<Connection> {
        Ok(Connection::open(self.paths.search_words_path())?)
    }

    /// Deletes the database `file` of search's folder, with what SQLite keeps beside it, as a person does.
    pub(crate) fn loses(&self, file: &Path) -> Result<()> {
        std::fs::remove_file(file)?;
        for beside in ["-wal", "-shm"] {
            let beside = format!("{}{beside}", file.display());
            if Path::new(&beside).exists() {
                std::fs::remove_file(beside)?;
            }
        }
        Ok(())
    }

    /// Waits until `records` of the store could not be taken into the words, which hold all else.
    pub(crate) async fn cannot_take_in(&self, records: usize) -> Result<()> {
        let deadline = Instant::now() + MINUTE;
        loop {
            let words = self.search().await?.words;
            if (words.level, words.unreadable) == (WordsLevel::Current, records) {
                return Ok(());
            }
            assert!(Instant::now() < deadline, "{records} cannot be taken in: {words:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Puts a vector for each of `records`, which are `project`'s and say `text`, into the table of vectors, as a build
    /// with a model left it. No daemon runs meanwhile.
    pub(crate) fn holds_vectors(
        &self,
        project: EntityId,
        records: &[(EntityId, SearchedKind, EmbeddedText)],
    ) -> Result<()> {
        let model = ModelInOrder { fingerprint: Fingerprint::of_model("a made-up model", "1", 8), ordinal: 1 };
        let mut table = VectorTable::open(&self.paths.search_vectors_path(), &model, OpenedBy::ABuildWithTheModel);
        ensure!(table.opening().is_ok(), "{:?}", table.opening());
        let mut made = Vec::new();
        for (record, kind, text) in records {
            let (record, project) = (record.to_base64(), project.to_base64());
            let facts = VectorFacts { record, text_hash: text.hash(), project, kind: *kind };
            made.push(RecordVector { facts, vector: Vector::of(vec![1.0; 8])? });
        }
        Ok(table.put(&made)?)
    }

    /// The record and the project of each row of the table of vectors, in order.
    pub(crate) fn vectors(&self) -> Result<Vec<String>> {
        select_from(&self.paths.search_vectors_path(), "SELECT record || ' of ' || project FROM vector")
    }

    /// How often the log has it that a sweep went over the whole store.
    pub(crate) fn sweeps(&self) -> Result<usize> {
        self.logged("search went over the whole store")
    }

    /// How often `line` stands in the log, which every daemon over the data folder writes.
    pub(crate) fn logged(&self, line: &str) -> Result<usize> {
        Ok(std::fs::read_to_string(self.paths.log_path())?.matches(line).count())
    }
}

fn select_from(file: &Path, select: &str) -> Result<Vec<String>> {
    let file = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    file.busy_timeout(Duration::from_secs(5))?;
    let mut select = file.prepare(select)?;
    let mut rows = select.query_map([], |row| row.get(0))?.collect::<Result<Vec<String>, _>>()?;
    rows.sort();
    Ok(rows)
}

/// Waits until `is_so`, and fails with `what` when it is not within a minute.
pub(crate) async fn until(what: &str, mut is_so: impl FnMut() -> Result<bool>) -> Result<()> {
    let deadline = Instant::now() + MINUTE;
    while !is_so()? {
        assert!(Instant::now() < deadline, "{what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(())
}

/// Has the first `write` of a record go on for minutes that comes once `holds`, by a trigger in the file of words. It is
/// not ended by then, so nobody sees it, and the file is the daemon's to write meanwhile.
pub(crate) fn has_a_write_go_on(words: &Connection, write: &str, holds: &str) -> Result<()> {
    Ok(words.execute_batch(&format!(
        "CREATE TRIGGER goes_on AFTER {write} ON record WHEN {holds}
         BEGIN
             SELECT count(*) FROM
                 (SELECT n FROM record LIMIT 100), (SELECT n FROM record LIMIT 100), (SELECT n FROM record LIMIT 100),
                 (SELECT n FROM record LIMIT 100), (SELECT n FROM record LIMIT 100);
         END"
    ))?)
}
