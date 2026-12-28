//! fwd's guard between its store and the store of a build in the other format: what a data folder
//! holds, decided by reading the folder, and the signpost that stands at the store's former name.
//!
//! The store's file is `Paths::store_path`, in the format that began with Ankurah 0.10. A build from
//! before that format keeps its store in the same folder at `Paths::former_store_path`. Nothing in
//! Ankurah tells a person which of the two a file is: both formats record the same protocol version,
//! and this build's engine opens a store of the former format too. So the file's name says which
//! build reads it, and a [`StoreSignpost`] stands at the former name: a text file, over which a
//! build from before cannot open its engine. With no file there, or an empty one, that build would
//! make a store of its own, show every project of the index empty, and take writes.
//!
//! The daemon reads a folder's [`FolderState`] under its lifetime lock and before it opens an engine,
//! since opening one is itself a write: where the file is missing or empty it makes a database, and
//! on a text it tries for half a minute. A backup and a restore (`backup.rs`) say what they find by
//! the same state. No command of this build opens the file at the former name as a store.

use crate::project::{fsync_dir, Index, NamedProject, Paths, STORE_FILE};
use anyhow::{Context as _, Result};
use serde::{Serialize, Serializer};
use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

/// What a data folder holds of the daemon's store, which decides what the daemon does there.
#[derive(Debug, PartialEq, Eq)]
pub enum FolderState {
    /// No store, nothing that shows that one was here, and nothing in the way of one: the daemon makes
    /// its store, and then the signpost. An empty file at the store's name counts as none, with the
    /// rollback journal of an empty database beside it or without, since a start cut short may have left
    /// them.
    Fresh,
    /// The store, with nothing at the former name: the daemon writes the signpost and hosts. A daemon
    /// that ended between making its store and writing the signpost leaves this.
    WithoutSignpost,
    /// The store and its signpost: the daemon hosts.
    Signposted,
    /// The daemon opens nothing here.
    Refused(RefusedFolder),
}

impl FolderState {
    /// Reads the data folder of `paths`, with its index where no store is there, and writes nothing.
    pub fn read(paths: &Paths) -> Result<FolderState> {
        let (former, store) = (paths.former_store_path(), paths.store_path());
        let (at_former, at_store) = (Found::at(&former)?, Found::at(&store)?);
        if at_former == Found::Database {
            return Ok(FolderState::Refused(match at_store {
                Found::Database => RefusedFolder::TwoStores { former, store },
                Found::Nothing => RefusedFolder::FormerStore { former, beside: None },
                found => RefusedFolder::FormerStore { former, beside: Some(Stray::Foreign { path: store, found }) },
            }));
        }
        let mut strays = Vec::new();
        for path in files_beside(&former) {
            if Found::at(&path)? != Found::Nothing {
                strays.push(Stray::BesideNoDatabase { path, database: former.clone() });
            }
        }
        if !matches!(at_former, Found::Nothing | Found::Signpost) {
            strays.insert(0, Stray::Foreign { path: former.clone(), found: at_former.clone() });
        }
        if !strays.is_empty() {
            return Ok(FolderState::Refused(RefusedFolder::Strays(strays)));
        }
        if at_store == Found::Database {
            return Ok(match at_former {
                Found::Signpost => FolderState::Signposted,
                _ => FolderState::WithoutSignpost,
            });
        }
        let beside = LeftBeside::read(&store)?;
        if at_former == Found::Signpost {
            let missing = RefusedFolder::StoreMissing { signpost: former, store, found: at_store, beside };
            return Ok(FolderState::Refused(missing));
        }
        let projects: Vec<NamedProject> = Index::load(paths)?.projects.iter().map(NamedProject::from).collect();
        if let Some(project_folder) = folder_of_a_hosted_project(paths, &projects)? {
            let missing = RefusedFolder::StoreAndSignpostMissing {
                project_folder,
                signpost: former,
                store,
                found: at_store,
                beside,
            };
            return Ok(FolderState::Refused(missing));
        }
        // SQLite deletes a write-ahead log it finds beside an empty database, so one that holds
        // something is refused beside an empty file as beside none, and so is a log's index. It deletes
        // a rollback journal there too, and one is passed over: the journal a start leaves that ends
        // while SQLite writes the first page of a new store. With no file there no start left it.
        let journal = beside.journal_of_an_empty_database.filter(|_| at_store != Found::Empty);
        let refused = beside.of_the_store.into_iter().chain(journal);
        strays.extend(refused.map(|path| Stray::BesideNoDatabase { path, database: store.clone() }));
        if !matches!(at_store, Found::Nothing | Found::Empty) {
            strays.insert(0, Stray::Foreign { path: store, found: at_store });
        }
        if !strays.is_empty() {
            return Ok(FolderState::Refused(RefusedFolder::Strays(strays)));
        }
        Ok(match stores_not_moved(paths, &projects) {
            Some(stores) => FolderState::Refused(RefusedFolder::NotMoved { stores }),
            None => FolderState::Fresh,
        })
    }

    /// Why the daemon would refuse the folder, when it would.
    pub fn refusal(self) -> Option<RefusedFolder> {
        match self {
            FolderState::Refused(refusal) => Some(refusal),
            FolderState::Fresh | FolderState::WithoutSignpost | FolderState::Signposted => None,
        }
    }
}

/// Each project's own store, where every project of the folder's index still has its records in one: a
/// store of the daemon's made there could host none of them. Where some project has none, the daemon
/// makes its store and refuses the others one by one.
fn stores_not_moved(paths: &Paths, projects: &[NamedProject]) -> Option<Vec<PathBuf>> {
    let stores: Vec<PathBuf> = projects.iter().filter_map(|project| paths.unmoved_store(project)).collect();
    (!projects.is_empty() && stores.len() == projects.len()).then_some(stores)
}

/// The folder of a project of the index that the daemon hosted here, if there is one. The daemon makes
/// it only once its store is open, so it stands without one only where the store was lost. A project
/// with a store of its own has such a folder from an earlier build. Where it cannot be told whether a
/// folder is there, that is the error, since a store made beside one would be empty.
fn folder_of_a_hosted_project(paths: &Paths, projects: &[NamedProject]) -> Result<Option<PathBuf>> {
    for project in projects.iter().filter(|project| paths.unmoved_store(project).is_none()) {
        let folder = paths.storage_dir(project);
        if Found::at(&folder)? == Found::Folder {
            return Ok(Some(folder));
        }
    }
    Ok(None)
}

/// Where the tool that brings a project's own store into the daemon's one store is found, for the
/// refusals of such a store to name: at an earlier commit of fwd's source, since this build holds none.
pub const MOVE_THEM: &str = "the tool that moves every project's store into the daemon's one store is not in this build: fwd's source holds it, with its README, at commit bf9443ec. The store it makes is of the format before Ankurah 0.10, and fwd-store-convert-0-10 converts it after";

/// Why the daemon makes no store where one is missing, and what the person does next.
const PUT_IT_BACK: &str = "fwd makes no store in its place, since every project would look empty over records that are somewhere else. Put that store back at its name, or restore a backup into a new folder (`fwd admin restore <backup> --into <folder>`)";

/// Why this build does not host a data folder: what it found there, and what the person does next.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RefusedFolder {
    /// A store of the former format alone, with what else stands at the store's name, if anything.
    #[error("{} is a store of the format before Ankurah 0.10, which this build of fwd does not open{}; the folder is as a build from before that format left it, and such a build still serves it: fwd's source at commit bf9443ec makes one. To bring the folder to this build, convert it with fwd-store-convert-0-10: fwd's source holds that tool, with its README, at crates/fwd-store-convert-0-10", .former.display(), and_beside(.beside))]
    FormerStore { former: PathBuf, beside: Option<Stray> },
    /// A store of each format.
    #[error("the folder holds two stores, {} of the format before Ankurah 0.10 and {} of the format that began with it, and this build of fwd chooses neither; move the one that is not this folder's store out of the folder, with every -wal, -shm and -journal file of its name, and delete nothing. The daemon then hosts {}, or says how a folder with {} alone is brought to this build", .former.display(), .store.display(), .store.display(), .former.display())]
    TwoStores { former: PathBuf, store: PathBuf },
    /// The signpost to a store that is not there, with the files SQLite left `beside` it that hold
    /// something: SQLite plays them into whatever database is put at the store's name.
    #[error("{} says that this folder's store is {}, and at that name there is {found}; {PUT_IT_BACK}{beside}", .signpost.display(), .store.display())]
    StoreMissing { signpost: PathBuf, store: PathBuf, found: Found, beside: LeftBeside },
    /// Neither the store nor its signpost, in a folder where a daemon hosted a project, as the
    /// project's own folder shows; with the files SQLite left `beside` the store.
    #[error("a daemon that had its store open here made {}, and neither the store {} nor the signpost to it, {}, is there: at the store's name there is {found}; {PUT_IT_BACK}{beside}", .project_folder.display(), .store.display(), .signpost.display())]
    StoreAndSignpostMissing {
        project_folder: PathBuf,
        signpost: PathBuf,
        store: PathBuf,
        found: Found,
        beside: LeftBeside,
    },
    /// No store of the daemon's, and every project's records in a store of its own, as the builds
    /// before the one store left them. The folder stays so, for such a build or for the tool that
    /// moves its stores.
    #[error("every project's records are still in a store of its own ({}), and this build of fwd does not read those; {MOVE_THEM}", listed_paths(.stores.iter().map(PathBuf::as_path), ", "))]
    NotMoved { stores: Vec<PathBuf> },
    /// Files that are neither the store nor its signpost, in their places or beside them.
    #[error("{}; move {} out of the folder, and delete nothing, since it may hold records", listed(.0, "; "), listed_paths(.0.iter().map(Stray::path), " and "))]
    Strays(Vec<Stray>),
}

impl RefusedFolder {
    /// Whether the daemon's one store of the format before Ankurah 0.10 is there, at its former name, alone
    /// or beside this build's. The stores that projects have of their own are of that format too, and are
    /// not asked for.
    pub(crate) fn holds_the_former_store(&self) -> bool {
        matches!(self, RefusedFolder::FormerStore { .. } | RefusedFolder::TwoStores { .. })
    }
}

impl Serialize for RefusedFolder {
    /// As its sentence, which a backup and a restore print in their JSON.
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// A file in the way of the store or of its signpost.
#[derive(Debug, PartialEq, Eq)]
pub enum Stray {
    /// Something else at the store's name or at the signpost's.
    Foreign { path: PathBuf, found: Found },
    /// One of the files SQLite keeps beside `database`, where there is no database at that name.
    BesideNoDatabase { path: PathBuf, database: PathBuf },
}

impl Stray {
    fn path(&self) -> &Path {
        match self {
            Stray::Foreign { path, .. } | Stray::BesideNoDatabase { path, .. } => path,
        }
    }
}

impl std::fmt::Display for Stray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Stray::Foreign { path, found } => {
                write!(f, "{} is {found}, and neither fwd's store nor the signpost to it", path.display())
            }
            Stray::BesideNoDatabase { path, database } => {
                write!(
                    f,
                    "{} is a file SQLite keeps beside a database, and {} is none",
                    path.display(),
                    database.display()
                )
            }
        }
    }
}

fn and_beside(beside: &Option<Stray>) -> String {
    beside.as_ref().map(|stray| format!(" (and {stray})")).unwrap_or_default()
}

/// What SQLite left beside a store that is not there, of what holds something. As text, what becomes of
/// each file by which database is put at the store's name.
#[derive(Debug, PartialEq, Eq)]
pub struct LeftBeside {
    /// The files that hold writes of the store that stood there, or pages it had before them.
    of_the_store: Vec<PathBuf>,
    /// The rollback journal of the first statement on an empty database: SQLite brings the database it finds
    /// beside one back to no page at all.
    journal_of_an_empty_database: Option<PathBuf>,
}

impl LeftBeside {
    fn read(store: &Path) -> Result<LeftBeside> {
        let journal = file_beside(store, JOURNAL_SUFFIX);
        let journal_of_an_empty_database = is_journal_of_an_empty_database(&journal)?.then_some(journal);
        let mut of_the_store = Vec::new();
        for path in files_beside(store) {
            let holds_something = !matches!(Found::at(&path)?, Found::Nothing | Found::Empty);
            if holds_something && journal_of_an_empty_database.as_ref() != Some(&path) {
                of_the_store.push(path);
            }
        }
        Ok(LeftBeside { of_the_store, journal_of_an_empty_database })
    }
}

impl std::fmt::Display for LeftBeside {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if !self.of_the_store.is_empty() {
            let files = listed_paths(self.of_the_store.iter().map(PathBuf::as_path), " and ");
            write!(f, ". What SQLite kept beside it, {files}, belongs to the store that stood there: leave it where it is if you put that very file back, and move it out of the folder, deleting nothing, before you put any other copy there")?;
        }
        if let Some(journal) = &self.journal_of_an_empty_database {
            write!(f, ". SQLite may empty any database it finds beside {}, which is the journal of a store that was only begun: move {} out of the folder, deleting nothing, before you put any store there", journal.display(), journal.display())?;
        }
        Ok(())
    }
}

fn listed(items: &[impl ToString], between: &str) -> String {
    items.iter().map(ToString::to_string).collect::<Vec<_>>().join(between)
}

fn listed_paths<'a>(paths: impl Iterator<Item = &'a Path>, between: &str) -> String {
    listed(&paths.map(Path::display).collect::<Vec<_>>(), between)
}

/// What stands at a name in the data folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Nothing,
    Empty,
    Database,
    Signpost,
    /// A file that is none of these, with the start of its first line.
    Other {
        first_line: String,
    },
    Folder,
    /// A pipe, a socket, or a link that leads nowhere.
    Special,
}

impl Found {
    /// Reads the start of the file at `path`, and nothing where no file is.
    fn at(path: &Path) -> Result<Found> {
        match std::fs::symlink_metadata(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Found::Nothing),
            Err(e) => return Err(e).with_context(|| format!("looking at {}", path.display())),
            Ok(_) => {}
        }
        match std::fs::metadata(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Found::Special),
            Err(e) => return Err(e).with_context(|| format!("looking at {}", path.display())),
            Ok(metadata) if metadata.is_dir() => return Ok(Found::Folder),
            Ok(metadata) if !metadata.is_file() => return Ok(Found::Special),
            Ok(_) => {}
        }
        let start = start_of(path, 256)?;
        Ok(if start.is_empty() {
            Found::Empty
        } else if start.starts_with(DATABASE_HEADER) {
            Found::Database
        } else if StoreSignpost::begins(&start) {
            Found::Signpost
        } else {
            let line = String::from_utf8_lossy(&start).lines().next().unwrap_or_default().to_string();
            Found::Other { first_line: line }
        })
    }
}

impl std::fmt::Display for Found {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Found::Nothing => f.write_str("nothing"),
            Found::Empty => f.write_str("an empty file"),
            Found::Database => f.write_str("a database"),
            Found::Signpost => f.write_str("a copy of the signpost"),
            Found::Other { first_line } => write!(f, "a file that is no database and begins {first_line:?}"),
            Found::Folder => f.write_str("a folder"),
            Found::Special => f.write_str("neither a file nor a folder"),
        }
    }
}

/// What every SQLite database begins with.
const DATABASE_HEADER: &[u8] = b"SQLite format 3\0";

/// What SQLite adds to a database's name for the files it keeps beside it: the write-ahead log, the
/// log's index and the rollback journal.
pub(crate) const SQLITE_FILE_SUFFIXES: [&str; 3] = ["-wal", "-shm", JOURNAL_SUFFIX];
const JOURNAL_SUFFIX: &str = "-journal";

/// The names of the files SQLite keeps beside `database`.
fn files_beside(database: &Path) -> [PathBuf; 3] {
    SQLITE_FILE_SUFFIXES.map(|suffix| file_beside(database, suffix))
}

/// Whether the file at `path` is a rollback journal that keeps no page: one whose header gives the
/// database's size before the statement, in pages, as 0, or that ends before it says so.
fn is_journal_of_an_empty_database(path: &Path) -> Result<bool> {
    if !matches!(Found::at(path)?, Found::Other { .. }) {
        return Ok(false);
    }
    let header = start_of(path, 20)?;
    Ok(header.get(16..20).is_none_or(|pages_before| pages_before == [0; 4]))
}

fn file_beside(database: &Path, suffix: &str) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// True when the file begins with the header every SQLite database begins with.
pub(crate) fn is_database(path: &Path) -> Result<bool> {
    Ok(start_of(path, DATABASE_HEADER.len() as u64)? == DATABASE_HEADER)
}

/// The file's first bytes, at most `length` of them.
fn start_of(path: &Path, length: u64) -> Result<Vec<u8>> {
    let mut start = Vec::new();
    File::open(path)
        .and_then(|file| file.take(length).read_to_end(&mut start))
        .with_context(|| format!("reading {}", path.display()))?;
    Ok(start)
}

/// The text file at `Paths::former_store_path` that says where the folder's store is. Its first line
/// alone makes a file the signpost; what follows is for a person who opens it, and is never compared,
/// so that a later build may reword it.
pub struct StoreSignpost;

impl StoreSignpost {
    fn first_line() -> String {
        format!("fwd store: {STORE_FILE}\n")
    }

    /// Whether a file that starts with `start` is the signpost.
    fn begins(start: &[u8]) -> bool {
        start.starts_with(Self::first_line().as_bytes())
    }

    fn text() -> String {
        format!(
            "{}\
             This file is no store. This folder's store, with every project's records, is {STORE_FILE} beside\n\
             it, in the format that began with Ankurah 0.10. A build of fwd from before that format cannot read\n\
             it, and fails to start on this file.\n",
            Self::first_line()
        )
    }

    /// Writes the signpost, whole or not at all, and never over a file: its text goes into a draft
    /// beside it, which is then given the signpost's name by a call that fails when something has
    /// that name. Runs under the daemon's lifetime lock, so that no draft found there is still being
    /// written.
    pub fn write(paths: &Paths) -> std::result::Result<(), SignpostNotWritten> {
        let path = paths.former_store_path();
        let draft = Self::draft_path(paths);
        let written = Self::write_draft(&draft).and_then(|()| {
            let named = std::fs::hard_link(&draft, &path);
            std::fs::remove_file(&draft)?;
            named?;
            fsync_dir(&paths.data_dir).map_err(io::Error::other)
        });
        written.map_err(|source| SignpostNotWritten { path, source })
    }

    /// The draft's name, which a backup leaves out by its ending.
    fn draft_path(paths: &Paths) -> PathBuf {
        paths.former_store_path().with_extension("sqlite.tmp")
    }

    /// Writes the signpost's text into a new file at `draft`, in place of what a killed start left,
    /// which is as much of the text as it had written. Anything else there is someone's, and stays.
    fn write_draft(draft: &Path) -> io::Result<()> {
        match std::fs::symlink_metadata(draft) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
            Ok(there) if there.is_file() && Self::is_begun(draft)? => std::fs::remove_file(draft)?,
            Ok(_) => {
                return Err(io::Error::new(
                    ErrorKind::AlreadyExists,
                    format!("{} has the name of the signpost's draft and is none; move it out of the folder, and delete nothing, since it may hold records", draft.display()),
                ))
            }
        }
        let mut file = File::create_new(draft)?;
        file.write_all(Self::text().as_bytes())?;
        file.sync_all()
    }

    /// Whether the file at `draft` holds the signpost's first line, or as much of it as was written.
    fn is_begun(draft: &Path) -> io::Result<bool> {
        let line = Self::first_line();
        let start = start_of(draft, line.len() as u64).map_err(io::Error::other)?;
        Ok(line.as_bytes().starts_with(&start))
    }
}

/// The signpost could not be written, so the daemon hosts nothing: without one, a build from before
/// the store's format would make a store of its own in the folder.
#[derive(Debug, thiserror::Error)]
#[error("the signpost to the daemon's store could not be written at {}, and the daemon hosts no store without one; the next start reads the folder again", .path.display())]
pub struct SignpostNotWritten {
    path: PathBuf,
    source: io::Error,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> (tempfile::TempDir, Paths) {
        let root = tempfile::tempdir().expect("a scratch folder");
        let paths = Paths { runtime_dir: root.path().join("run"), data_dir: root.path().join("data") };
        paths.ensure().expect("the two folders");
        (root, paths)
    }

    fn names(paths: &Paths) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&paths.data_dir)
            .expect("the data folder")
            .map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn the_signpost_written_is_a_text_that_reads_as_the_signpost() {
        let (_root, paths) = folder();
        StoreSignpost::write(&paths).expect("the signpost is written");
        let text = std::fs::read_to_string(paths.former_store_path()).expect("a text");
        assert_eq!(text.lines().next(), Some("fwd store: store-0.10.sqlite"));
        assert!(text.lines().count() > 1, "it says something to a person too: {text}");
        assert!(!is_database(&paths.former_store_path()).expect("read"));
        assert_eq!(Found::at(&paths.former_store_path()).expect("read"), Found::Signpost);
        assert_eq!(names(&paths), ["store.sqlite"], "no draft is left");
    }

    #[test]
    fn the_first_line_alone_makes_a_file_the_signpost() {
        let (_root, paths) = folder();
        let path = paths.former_store_path();
        let read = |text: &str| {
            std::fs::write(&path, text).expect("a file");
            Found::at(&path).expect("read")
        };
        assert_eq!(read("fwd store: store-0.10.sqlite\nIn other words.\n"), Found::Signpost);
        assert_eq!(read("fwd store: store-0.10.sqlite\n"), Found::Signpost);
        for line in ["fwd store: store-0.11.sqlite", "fwd store: store-0.10.sqlite ", "Fwd store: store-0.10.sqlite"] {
            assert_eq!(read(&format!("{line}\nmore\n")), Found::Other { first_line: line.into() });
        }
        assert_eq!(
            read("fwd store: store-0.10.sqlite"),
            Found::Other { first_line: "fwd store: store-0.10.sqlite".into() },
            "without its line feed the line may go on"
        );
    }

    #[test]
    fn a_file_at_the_signposts_name_stays_as_it_was_and_the_writing_fails_naming_it() {
        let database = [DATABASE_HEADER, b"and pages".as_slice()].concat();
        for there in [database.as_slice(), b"a text of someone's".as_slice(), b"".as_slice()] {
            let (_root, paths) = folder();
            let path = paths.former_store_path();
            std::fs::write(&path, there).expect("a file");
            let failed = StoreSignpost::write(&paths).expect_err("the name is taken");
            assert!(failed.to_string().contains(&path.display().to_string()), "{failed}");
            assert_eq!(failed.source.kind(), ErrorKind::AlreadyExists);
            assert_eq!(std::fs::read(&path).expect("the file"), there);
            assert_eq!(names(&paths), ["store.sqlite"], "no draft is left");
        }
    }

    #[test]
    fn a_writing_stopped_before_the_signpost_has_its_name_leaves_no_file_there_and_the_next_one_writes_it() {
        let (_root, paths) = folder();
        StoreSignpost::write_draft(&StoreSignpost::draft_path(&paths)).expect("the draft is written");
        assert_eq!(names(&paths), ["store.sqlite.tmp"]);
        assert_eq!(FolderState::read(&paths).expect("read"), FolderState::Fresh, "a draft changes no state");
        StoreSignpost::write(&paths).expect("the next start writes it");
        assert_eq!(names(&paths), ["store.sqlite"]);
        assert_eq!(Found::at(&paths.former_store_path()).expect("read"), Found::Signpost);
    }

    #[test]
    fn a_draft_cut_short_at_any_length_is_written_anew() {
        let text = StoreSignpost::text();
        let line = StoreSignpost::first_line().len();
        for length in [0, 1, line - 1, line, line + 1, text.len()] {
            let (_root, paths) = folder();
            std::fs::write(StoreSignpost::draft_path(&paths), &text[..length]).expect("a draft");
            StoreSignpost::write(&paths).expect("the signpost is written");
            assert_eq!(std::fs::read_to_string(paths.former_store_path()).expect("the signpost"), text);
            assert_eq!(names(&paths), ["store.sqlite"]);
        }
    }

    #[test]
    fn a_file_at_the_drafts_name_that_no_start_wrote_stays_as_it_was_and_the_writing_fails_naming_it() {
        let database = [DATABASE_HEADER, b"and pages".as_slice()].concat();
        for there in [database.as_slice(), b"a text of someone's", b"fwd store: elsewhere\n"] {
            let (_root, paths) = folder();
            let draft = StoreSignpost::draft_path(&paths);
            std::fs::write(&draft, there).expect("a file");
            let failed = StoreSignpost::write(&paths).expect_err("the draft's name is taken");
            assert!(failed.source.to_string().contains(&draft.display().to_string()), "{}", failed.source);
            assert_eq!(std::fs::read(&draft).expect("the file"), there);
            assert_eq!(names(&paths), ["store.sqlite.tmp"], "no signpost is written");
        }
    }

    #[test]
    fn a_project_the_daemon_hosted_keeps_a_folder_from_being_fresh_beside_one_that_has_a_store_of_its_own() {
        let (_root, paths) = folder();
        let [unmoved, hosted] =
            ["unmoved", "hosted"].map(|name| NamedProject { id: uuid::Uuid::new_v4(), name: name.into() });
        for project in [&unmoved, &hosted] {
            Index::update(&paths, |index| index.register(project, None)).expect("the index");
        }
        std::fs::create_dir_all(paths.storage_dir(&unmoved)).expect("its folder");
        std::fs::write(paths.storage_dir(&unmoved).join("project.sqlite"), "its records").expect("its store");
        assert_eq!(FolderState::read(&paths).expect("read"), FolderState::Fresh, "the other was never hosted");
        std::fs::create_dir_all(paths.storage_dir(&hosted)).expect("its folder");
        let refusal = FolderState::read(&paths).expect("read").refusal().expect("refused").to_string();
        assert!(refusal.contains(&paths.storage_dir(&hosted).display().to_string()), "{refusal}");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_that_leads_nowhere_is_something_at_its_name() {
        let (root, paths) = folder();
        std::os::unix::fs::symlink(root.path().join("gone"), paths.former_store_path()).expect("a link");
        let refusal = FolderState::read(&paths).expect("read").refusal().expect("refused");
        assert!(refusal.to_string().contains("neither a file nor a folder"), "{refusal}");
    }
}
