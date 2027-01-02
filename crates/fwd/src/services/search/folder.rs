//! The folder that search keeps on this machine, held by one daemon at a time, and its two files, open to be filled.

pub(super) mod room;

use super::failures::cut_short::CutShort;
use super::stop::Stop;
use crate::search_modules::{embedding_model, TABLE_OPENED_BY};
use anyhow::Context as _;
use fwd_core::daemon::try_lock;
use fwd_core::project::Paths;
use fwd_search::keeping::filling::{Filling, FillingError};
use fwd_search::likeness::vector_table::{Opening, VectorTable, VectorTableError};
use fwd_search::{Keeper, SearchIndex, SearchIndexError};
use std::fs::File;
use std::sync::Arc;
use tracing::{info, warn};

/// The lock of search's folder as the daemon has it from before its standing queries open, and none where it did not
/// get it then.
///
/// A query never hears of what another daemon writes into the same store. What such a daemon puts into the folder once
/// the queries have read the store may so be of records that they lack. Nobody else can while this is held.
#[derive(Default)]
pub(crate) struct EarlyLock(Option<File>);

impl EarlyLock {
    /// Tries the lock of the folder that `paths` names, once. It does not fail: without the lock search takes nothing
    /// for gone, and the daemon runs as ever.
    pub(crate) fn tried(paths: &Paths) -> EarlyLock {
        let why = match locked(paths) {
            Ok(lock) => return EarlyLock(Some(lock)),
            Err(CutShort::FolderHeld(_)) => "it was held".to_owned(),
            Err(failed) => failed.to_string(),
        };
        warn!("search did not get the lock of its folder before the standing queries opened: {why}");
        EarlyLock(None)
    }
}

/// The folder of search. The fields stand in the order in which they are let go: the lock last, once both files are
/// closed, whatever ends the worker.
pub(super) struct Folder {
    files: Files,
    lock: Option<File>,
    paths: Paths,
    keeper: Keeper,
    stop: Arc<Stop>,
}

/// Which of the two files are open.
enum Files {
    Neither,
    /// The words alone. They name their keeper, and nothing is handed in before the table stands beside them.
    Words(SearchIndex),
    /// Both, where the table may be a closed one.
    Both(Box<Filling<VectorTable>>),
}

/// What the folder waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Awaits {
    /// To be taken over, by which the words are opened ([`Folder::take_over`]).
    TakingOver,
    /// That the table is opened beside the words for the first time ([`Folder::open_table`]).
    TheTable,
    /// Records, which can be handed in ([`Folder::filling`]).
    Records,
}

impl Folder {
    /// The folder that `paths` names, for the daemon `keeper`, which has `early` of it. Nothing is opened yet.
    pub(super) fn of(paths: &Paths, keeper: Keeper, stop: Arc<Stop>, early: EarlyLock) -> Folder {
        Folder { files: Files::Neither, lock: early.0, paths: paths.clone(), keeper, stop }
    }

    /// Whether this daemon has the folder's lock.
    pub(super) fn is_locked(&self) -> bool {
        self.lock.is_some()
    }

    pub(super) fn awaits(&self) -> Awaits {
        match self.files {
            Files::Neither => Awaits::TakingOver,
            Files::Words(_) => Awaits::TheTable,
            Files::Both(_) => Awaits::Records,
        }
    }

    /// Closes both files, and keeps the folder's lock.
    pub(super) fn close_files(&mut self) {
        self.files = Files::Neither;
    }

    /// Takes the folder's lock where it is not had yet, opens the words, and has them say which daemon keeps them from
    /// now on.
    pub(super) fn take_over(&mut self) -> Result<(), CutShort> {
        self.stop.goes_on()?;
        if self.lock.is_none() {
            self.lock = Some(locked(&self.paths)?);
        }
        self.stop.goes_on()?;
        let opened = SearchIndex::open(&self.paths.search_words_path());
        if let Err(SearchIndexError::BeingFilled { .. }) = opened {
            // Another process fills them without this lock, which is no use then.
            self.lock = None;
        }
        let mut words = opened.map_err(FillingError::from)?;
        self.stop.goes_on()?;
        words.name_keeper(&self.keeper).map_err(FillingError::from)?;
        self.files = Files::Words(words);
        Ok(())
    }

    /// Opens the table of vectors beside the words, or tries it again where it is closed. One that does not open is a
    /// closed one, and the words go on without it ([`Self::table`]).
    pub(super) fn open_table(&mut self) -> Result<(), CutShort> {
        self.stop.goes_on()?;
        self.files = match std::mem::replace(&mut self.files, Files::Neither) {
            Files::Neither => Files::Neither,
            Files::Words(words) => {
                let table = VectorTable::open(&self.paths.search_vectors_path(), &embedding_model(), TABLE_OPENED_BY);
                say_what_was_lost(&table);
                Files::Both(Box::new(Filling::of(words, table)))
            }
            Files::Both(mut filling) => {
                let table = filling.vector_index_mut();
                if table.open_again().is_ok() {
                    say_what_was_lost(table);
                }
                Files::Both(filling)
            }
        };
        Ok(())
    }

    pub(super) fn has_an_open_table(&mut self) -> bool {
        matches!(self.table(), Some(Ok(_)))
    }

    /// What the opening of the table did, or why the table is closed, and none before it was tried.
    pub(super) fn table(&mut self) -> Option<Result<&Opening, &VectorTableError>> {
        self.filling().map(|filling| filling.vector_index_mut().opening())
    }

    /// The two files, where records can be handed in.
    pub(super) fn filling(&mut self) -> Option<&mut Filling<VectorTable>> {
        match &mut self.files {
            Files::Both(filling) => Some(filling),
            Files::Neither | Files::Words(_) => None,
        }
    }
}

/// The lock of the folder that `paths` names, which is made where there is none yet.
fn locked(paths: &Paths) -> Result<File, CutShort> {
    let (folder, lock) = (paths.search_dir(), paths.search_lock());
    let made = std::fs::create_dir_all(&folder).with_context(|| format!("creating {}", folder.display()));
    let locked = made.and_then(|()| try_lock(&lock).with_context(|| format!("locking {}", lock.display())));
    locked.map_err(CutShort::NotLocked)?.ok_or(CutShort::FolderHeld(folder))
}

/// Has the log say which vectors the opening of `table` threw away.
fn say_what_was_lost(table: &VectorTable) {
    let Ok(Opening { emptied_of, rows_dropped }) = table.opening() else { return };
    if let Some(model) = emptied_of {
        info!("the table of vectors was emptied of those of {model}, an earlier model");
    }
    if *rows_dropped > 0 {
        warn!("{rows_dropped} rows of the table of vectors were damaged and are gone");
    }
}
