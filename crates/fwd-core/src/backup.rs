//! Backups of this machine's data folder, taken while the daemon runs, and restores of them.
//!
//! The data folder holds the only copy of every project's graph on this machine, in the daemon's
//! one store (`Paths` in `project.rs`). `take` copies it into a new dated folder: each SQLite
//! database through SQLite's online backup (`copy_database` says why never as a file), every other
//! file as it is, leaving out what fwd's search keeps (`Paths::search_dir`), logs, locks and files
//! still being written. It checks each copied database with SQLite's integrity check, writes a
//! manifest naming every file with its size and SHA-256 last, and then removes the oldest backups of
//! the same data folder, in this build's format, beyond the number to keep (`prune` says which it
//! never removes). `restore` checks a backup against its manifest and copies it into a data folder
//! that is empty or does not exist yet, so it never overwrites a graph, and never into the data
//! folder while this environment's daemon serves it. Both say when the daemon would refuse the folder
//! they read or wrote (`store_signpost`). See docs/design/daemon.md, "Backups".

mod files;
mod prune;

use crate::daemon::{read_port_file, try_lock};
use crate::project::{fsync_dir, Index, NamedProject, Paths, STORE_FILE};
use crate::store_signpost::{is_database, FolderState, RefusedFolder};
use anyhow::{anyhow, bail, Context as _, Result};
use files::{files_under, FilesUnder};
use prune::{prune, Pruned};
use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

/// The manifest in each backup folder, written last: a folder without one is not a finished
/// backup, so neither pruning nor a restore takes it for one.
pub const MANIFEST: &str = "backup.json";

/// What a backup is made of, its manifest's layout and the store it holds; a restore refuses a backup
/// whose format is later than this build's.
///
/// Format 1: the store is in the format before Ankurah 0.10, or each project has one of its own.
///
/// Format 2: the store is in the format that began with Ankurah 0.10, which a build that writes
/// format 1 cannot read; or the folder is one the daemon refuses, since every project still has a
/// store of its own, in the format before Ankurah 0.10. That folder is copied as it is, and only a
/// build that writes format 2 restores it.
const FORMAT: u32 = 2;

/// What a backup holds, as its manifest records it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    /// When the backup was taken, in milliseconds since the Unix epoch.
    pub taken: i64,
    /// The machine that took it, by host name, and the data folder it copied: pruning removes
    /// only the backups of this data folder taken on this machine, so machines that back up into
    /// one synced folder never remove each other's. A machine whose host name changes leaves the
    /// backups it took under the old name for the person to remove.
    pub host: String,
    pub data_dir: PathBuf,
    /// The projects the data folder's index listed.
    pub projects: Vec<NamedProject>,
    pub files: Vec<Entry>,
}

/// One file of a backup.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    /// Where the file lies, in the backup and in the data folder alike: relative, with `/`
    /// between its parts.
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    /// A SQLite database: copied through SQLite, and checked with its integrity check.
    pub database: bool,
}

/// What `take` did.
#[derive(Debug, Serialize)]
pub struct Taken {
    /// The dated folder it wrote.
    pub backup: PathBuf,
    #[serde(flatten)]
    pub manifest: Manifest,
    /// How many backups of this data folder the backups folder is to keep.
    pub keep: usize,
    /// The backups of this data folder taken on this machine that remain, newest first, the new one
    /// among them. They are more than `keep` where the new one does not hold the store, since it
    /// removes none that does, and where other runs have taken as many since.
    pub kept: Vec<PathBuf>,
    /// The older ones removed as more than `keep`.
    pub removed: Vec<PathBuf>,
    /// How many backups of this data folder taken on this machine are in another format than this
    /// build's: they are neither counted nor removed, since this build could not take one again.
    #[serde(skip_serializing_if = "is_zero")]
    pub other_format_left: usize,
    /// The files in the data folder that the backup leaves out because they stand beside a store that is
    /// a link, though they may hold what nothing else does (`files_under` says why).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub beside_the_linked_store: Vec<PathBuf>,
    /// Why the daemon would refuse the data folder, when it would: the backup holds what is there
    /// all the same.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_refused: Option<RefusedFolder>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// What `restore` did.
#[derive(Debug, Serialize)]
pub struct Restored {
    /// The data folder it wrote.
    pub into: PathBuf,
    /// The backup it copied.
    pub backup: PathBuf,
    #[serde(flatten)]
    pub manifest: Manifest,
    /// Why the daemon would refuse the folder written, when it would.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_refused: Option<RefusedFolder>,
}

/// Where backups go unless the person names another folder: beside the data folder, named after
/// it (`~/Library/Application Support/fwd-backups` beside `.../fwd`). Outside the data folder, so
/// the backups outlive the folder's deletion and the next backup does not copy them.
pub fn default_dir(paths: &Paths) -> PathBuf {
    let name = paths.data_dir.file_name().unwrap_or_default().to_string_lossy();
    paths.data_dir.with_file_name(format!("{name}-backups"))
}

/// Backs up the data folder into a new dated folder in `to`, then removes the oldest backups of
/// this data folder taken on this machine there, so that `keep` remain, the new one among them; a
/// backup that does not hold the store removes none that does. The backup is built in a partial
/// folder and named only once every database in it has passed the integrity check and its manifest
/// is written; on any failure the partial folder goes and no older backup is removed, so a run that
/// fails never costs a good backup.
///
/// A folder whose store is of the format before Ankurah 0.10 is refused, since this build opens no
/// such store and a backup copies a database through SQLite. So is one that got such a store while it
/// was copied. Any other folder the daemon would refuse is copied, so that nothing in it is lost, and
/// the answer says why it would: one whose every project still has a store of its own among them, though
/// those stores are of that former format too and are copied through SQLite as any database is.
pub fn take(paths: &Paths, to: &Path, keep: usize) -> Result<Taken> {
    let data_dir = resolved(&paths.data_dir)?;
    let to = resolved(to)?;
    // A data folder without an index holds no project. Backing it up anyway would let a
    // scheduled run with the wrong FWD_DATA_DIR replace the good backups with empty ones.
    if !data_dir.join("projects.toml").is_file() {
        bail!(
            "there is nothing to back up in {}: it has no projects.toml (does FWD_DATA_DIR name the data folder you meant?)",
            data_dir.display()
        );
    }
    if to.starts_with(&data_dir) {
        bail!(
            "{} is inside the data folder {}: a backup there is lost with the folder, and the next backup would copy it; name a folder outside it with --to",
            to.display(),
            data_dir.display()
        );
    }
    let folder_refused = match refusal_of(paths, &data_dir)? {
        Some(refusal) if refusal.holds_the_former_store() => return Err(refusal.into()),
        refused => refused,
    };
    create_private_dir(&to)?;
    let taken = crate::now_ms();
    let name = LocalTime::at(taken).folder_name();
    let partial = to.join(format!("{name}.{}.partial", std::process::id()));
    create_new_private_dir(&partial)?;
    let finished = files_under(&data_dir).and_then(|FilesUnder { copied, beside_the_linked_store }| {
        let manifest = copy_out(&data_dir, &partial, copied, taken)?;
        // The files are opened one after another by their paths, and the folder may have been exchanged
        // for another since it was looked at.
        if refusal_of(paths, &partial)?.is_some_and(|refusal| refusal.holds_the_former_store()) {
            bail!(
                "{} was changed while it was copied: a store of the format before Ankurah 0.10 is among the files copied, and the folder held none before; take the backup again once nothing else moves files there",
                data_dir.display()
            );
        }
        let backup = settle(&to, &partial, &name)?;
        let left_out = beside_the_linked_store.iter().map(|file| data_dir.join(file)).collect();
        Ok((manifest, backup, left_out))
    });
    let (manifest, backup, beside_the_linked_store) = match finished {
        Ok(done) => done,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&partial);
            return Err(e.context(format!("nothing was backed up into {}, and no backup was removed", to.display())));
        }
    };
    let Pruned { kept, removed, other_format_left } = prune(&to, &backup, &manifest, keep)
        .with_context(|| format!("the backup {} is written, but removing the older ones failed", backup.display()))?;
    Ok(Taken { backup, manifest, keep, kept, removed, other_format_left, beside_the_linked_store, folder_refused })
}

/// Why the daemon would refuse `data_dir` as the data folder of `paths`, when it would.
fn refusal_of(paths: &Paths, data_dir: &Path) -> Result<Option<RefusedFolder>> {
    let there = Paths { data_dir: data_dir.to_path_buf(), ..paths.clone() };
    Ok(FolderState::read(&there)?.refusal())
}

/// Copies the files `copied` of the data folder into `partial`, checks each database among them, and
/// writes the manifest last.
fn copy_out(data_dir: &Path, partial: &Path, copied: Vec<PathBuf>, taken: i64) -> Result<Manifest> {
    let mut files = Vec::new();
    for relative in copied {
        let (from, to) = (data_dir.join(&relative), partial.join(&relative));
        if let Some(folder) = to.parent() {
            std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
        }
        let database = is_database(&from)?;
        if database {
            copy_database(&from, &to).with_context(|| format!("copying the database {}", from.display()))?;
            check_integrity(&to).with_context(|| format!("checking the copy of {}", from.display()))?;
        } else {
            std::fs::copy(&from, &to).with_context(|| format!("copying {}", from.display()))?;
        }
        File::open(&to)?.sync_all()?;
        let bytes = std::fs::metadata(&to)?.len();
        files.push(Entry { path: slashed(&relative), bytes, sha256: sha256(&to)?, database });
    }
    let index_path = partial.join("projects.toml");
    let index: Index = toml::from_str(&std::fs::read_to_string(&index_path)?)
        .with_context(|| format!("projects.toml in {} does not parse", data_dir.display()))?;
    let manifest = Manifest {
        format: FORMAT,
        taken,
        host: host_name(),
        data_dir: data_dir.to_path_buf(),
        projects: index.projects.iter().map(NamedProject::from).collect(),
        files,
    };
    let manifest_path = partial.join(MANIFEST);
    std::fs::write(&manifest_path, serde_json::to_vec_pretty(&manifest)?)
        .with_context(|| format!("writing {}", manifest_path.display()))?;
    File::open(&manifest_path)?.sync_all()?;
    sync_folders(partial)?;
    Ok(manifest)
}

/// Gives the finished backup its dated name, or, when another backup took that name in the same
/// second, the name followed by `-2`, `-3` and so on.
fn settle(to: &Path, partial: &Path, name: &str) -> Result<PathBuf> {
    let mut n = 1;
    loop {
        let candidate = to.join(if n == 1 { name.to_string() } else { format!("{name}-{n}") });
        n += 1;
        if candidate.exists() {
            continue;
        }
        match std::fs::rename(partial, &candidate) {
            Ok(()) => {
                fsync_dir(to)?;
                return Ok(candidate);
            }
            // Another backup took the name between the look and the rename.
            Err(_) if candidate.exists() => continue,
            Err(e) => return Err(e).with_context(|| format!("naming the backup {}", candidate.display())),
        }
    }
}

/// Copies the backup in `from` into the data folder `into`, which must be empty or not exist, so
/// a restore never overwrites a graph. It checks every file against the manifest before it writes
/// anything, copies the files into a folder beside `into`, checks each database there with SQLite's
/// integrity check, and only then renames that folder to `into`, so `into` holds the whole backup
/// or nothing. When `into` is the data folder of this environment, the restore holds that folder's
/// daemon lifetime lock while it writes: a daemon holds the lock for its whole life, so taking it
/// proves that no daemon serves the folder and keeps one from starting there meanwhile.
pub fn restore(paths: &Paths, from: &Path, into: &Path) -> Result<Restored> {
    let from = resolved(from)?;
    let into = resolved(into)?;
    let manifest = read_backup(&from)?;
    let files = manifest.files.iter().map(|entry| Ok((inside(&entry.path)?, entry))).collect::<Result<Vec<_>>>()?;
    if into.starts_with(&from) {
        bail!("{} is inside the backup {}; restore into a folder outside it", into.display(), from.display());
    }
    let _lifetime = if into == resolved(&paths.data_dir)? { Some(hold_lifetime_lock(paths, &into)?) } else { None };
    if into.exists() {
        if !into.is_dir() {
            bail!("{} is a file, not a data folder; name a folder that is empty or does not exist yet", into.display());
        }
        if std::fs::read_dir(&into)?.next().is_some() {
            bail!(
                "{} is not empty: a restore writes only into an empty or new folder, so it never overwrites a graph. To replace the one there, stop its daemon (`fwd daemon stop`), move the folder aside (mv '{}' '{}.before-restore') and restore again; or restore into a new folder with --into",
                into.display(),
                into.display(),
                into.display()
            );
        }
    }
    verify(&from, &files)?;
    let parent = into.parent().ok_or_else(|| anyhow!("{} has no folder to restore it in", into.display()))?;
    std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    let staging = parent.join(format!(
        ".{}.{}.restoring",
        into.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    ));
    create_new_private_dir(&staging)?;
    let written = (|| -> Result<()> {
        for (relative, entry) in &files {
            let to = staging.join(relative);
            if let Some(folder) = to.parent() {
                std::fs::create_dir_all(folder)?;
            }
            std::fs::copy(from.join(relative), &to).with_context(|| format!("copying {}", entry.path))?;
            File::open(&to)?.sync_all()?;
            if entry.database {
                check_integrity(&to).with_context(|| format!("checking the restored {}", entry.path))?;
            }
        }
        sync_folders(&staging)?;
        if into.exists() {
            std::fs::remove_dir(&into)
                .with_context(|| format!("{} is no longer empty: something wrote into it meanwhile", into.display()))?;
        }
        std::fs::rename(&staging, &into)
            .with_context(|| format!("renaming {} to {}", staging.display(), into.display()))?;
        fsync_dir(parent)
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e.context(format!("nothing was restored into {}", into.display())));
    }
    let folder_refused = refusal_of(paths, &into)
        .with_context(|| format!("{} is restored, but reading it again failed", into.display()))?;
    Ok(Restored { into, backup: from, manifest, folder_refused })
}

/// This environment's daemon lifetime lock, held for as long as a restore writes into the data
/// folder that daemon serves. When a daemon holds it, the restore stops and says how to stop it.
fn hold_lifetime_lock(paths: &Paths, into: &Path) -> Result<File> {
    create_private_dir(&paths.runtime_dir)?;
    if let Some(lock) = try_lock(&paths.lifetime_lock())? {
        return Ok(lock);
    }
    let pid = match read_port_file(&paths.port_file()) {
        Ok(Some(port_file)) => format!(" (pid {})", port_file.pid),
        _ => String::new(),
    };
    bail!(
        "a daemon{pid} is serving the data folder {}: stop it with `fwd daemon stop` and restore again; stop the agent sessions that use fwd first, since their next command starts it again",
        into.display()
    )
}

/// The manifest of the backup in `folder`, or a sentence a person can act on when the folder is
/// not a backup; a folder of backups names the newest one in it.
fn read_backup(folder: &Path) -> Result<Manifest> {
    if !folder.is_dir() {
        bail!("{} is not a folder; name one of the dated folders `fwd admin backup` wrote", folder.display());
    }
    if !folder.join(MANIFEST).is_file() {
        let newest = std::fs::read_dir(folder)?
            .flatten()
            .filter_map(|entry| Some((read_manifest(&entry.path()).ok()?.taken, entry.path())))
            .max();
        bail!(match newest {
            Some((_, newest)) => format!(
                "{} holds backups rather than being one; name one of them, such as the newest, {}",
                folder.display(),
                newest.display()
            ),
            None => format!(
                "{} is not a backup: it has no {MANIFEST}, which `fwd admin backup` writes into each backup it finishes",
                folder.display()
            ),
        });
    }
    let manifest = read_manifest(folder)?;
    if manifest.format > FORMAT {
        bail!(
            "the backup {} was made by a later fwd (format {}; this build reads format {FORMAT}); restore it with that build",
            folder.display(),
            manifest.format
        );
    }
    Ok(manifest)
}

fn read_manifest(folder: &Path) -> Result<Manifest> {
    let path = folder.join(MANIFEST);
    let text = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_slice(&text).with_context(|| format!("parsing {}", path.display()))
}

/// Checks each file of the backup against its entry in the manifest before a restore writes
/// anything: present, of its recorded size, with its recorded SHA-256. A backup can sit for weeks
/// in a synced folder; the files that changed since are named, and nothing is restored.
fn verify(from: &Path, files: &[(PathBuf, &Entry)]) -> Result<()> {
    let mut problems = Vec::new();
    for (relative, entry) in files {
        let path = from.join(relative);
        let Ok(metadata) = std::fs::metadata(&path) else {
            problems.push(format!("{} is missing", entry.path));
            continue;
        };
        if metadata.len() != entry.bytes {
            problems.push(format!(
                "{} has {} bytes where the manifest says {}",
                entry.path,
                metadata.len(),
                entry.bytes
            ));
        } else if sha256(&path)? != entry.sha256 {
            problems.push(format!("{} changed since the backup (its SHA-256 differs)", entry.path));
        }
    }
    if !problems.is_empty() {
        bail!("the backup {} is damaged, so nothing was restored: {}", from.display(), problems.join("; "));
    }
    Ok(())
}

/// Copies the SQLite database at `from` into a new file at `to` through SQLite's online backup,
/// never as a file. The daemon keeps the database open and may write to it at any moment, in WAL
/// mode: a committed write stays in `-wal` beside the main file until a checkpoint moves it in,
/// so a file copy can take the two files at different moments, or a page halfway through being
/// written, and yield a copy that lacks writes or does not open. The backup reads inside one read
/// transaction, which sees one committed state of both files and does not hold up the daemon's
/// writes, and it copies every page in one step, since a write by another process between steps
/// would start it over. It copies page by page, so the copy holds every row as the daemon had it,
/// down to the row ids; `VACUUM INTO` would rebuild the database instead, and SQLite documents
/// that a vacuum may renumber the rows of a table without an integer primary key, as Ankurah's
/// tables are (their keys are text). Last, the copy switches to a rollback journal, so it is one
/// file with nothing beside it that must travel with it into a synced folder; the daemon switches
/// it back to WAL when it opens it.
fn copy_database(from: &Path, to: &Path) -> Result<()> {
    // Opened as the daemon opens it (to read and write, never created), so that closing it leaves
    // the files as SQLite leaves them; the backup only reads through it.
    let source = open_database(from, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    let mut copy = open_database(to, OpenFlags::default())?;
    {
        let backup = Backup::new(&source, &mut copy)?;
        let mut waits = 0;
        loop {
            match backup.step(-1)? {
                StepResult::Done => break,
                // The source was locked for a moment (another connection recovering its log, say).
                _ if waits < 50 => {
                    waits += 1;
                    std::thread::sleep(Duration::from_millis(100));
                }
                _ => bail!("{} stayed locked for five seconds", from.display()),
            }
        }
    }
    let mode: String = copy.pragma_update_and_check(None, "journal_mode", "DELETE", |row| row.get(0))?;
    if mode != "delete" {
        bail!("the copy of {} stayed in journal mode {mode}", from.display());
    }
    Ok(())
}

/// Opens the database at `path` to read only and runs SQLite's integrity check, which reads every
/// page and index; anything but its one answer `ok` is an error that says what it found.
fn check_integrity(path: &Path) -> Result<()> {
    let conn = open_database(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .with_context(|| format!("opening {}", path.display()))?;
    let found = conn
        .prepare("PRAGMA integrity_check")?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    if found != ["ok"] {
        bail!("{} does not pass SQLite's integrity check: {}", path.display(), found.join("; "));
    }
    Ok(())
}

/// Opens the database at `path` with Ankurah's id decoder registered, as every connection here is
/// opened. The store indexes its entities on `ankurah_id_bytes("id")`, which Ankurah's engine
/// registers only on the connections it opens itself, and the integrity check evaluates every
/// index, so on a connection without the decoder it fails with "unknown function".
fn open_database(path: &Path, flags: OpenFlags) -> rusqlite::Result<Connection> {
    let conn = Connection::open_with_flags(path, flags)?;
    ankurah_storage_sqlite::register_id_bytes(&conn)?;
    Ok(conn)
}

/// `relative` with `/` between its parts, as the manifest records paths.
fn slashed(relative: &Path) -> String {
    relative.components().map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// A path from the manifest as a relative path that stays inside the folder it is joined to: a
/// damaged or crafted manifest must not make a restore write anywhere else.
fn inside(path: &str) -> Result<PathBuf> {
    let relative = Path::new(path);
    if path.is_empty() || !relative.components().all(|part| matches!(part, Component::Normal(_))) {
        bail!("the backup's manifest names {path:?}, which is not a path inside the backup");
    }
    Ok(relative.to_path_buf())
}

/// `path` made absolute, with the part of it that exists resolved to its real path (symbolic links
/// followed), so that two spellings of one folder compare equal whether or not it exists yet.
fn resolved(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path).with_context(|| format!("making {} absolute", path.display()))?;
    let mut existing = absolute.as_path();
    let mut missing = Vec::new();
    loop {
        if let Ok(real) = existing.canonicalize() {
            return Ok(missing.iter().rev().fold(real, |path, part| path.join(part)));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name.to_os_string());
                existing = parent;
            }
            _ => return Ok(absolute),
        }
    }
}

/// Creates `folder` and the folders above it when missing; one this creates is owner-only, as the
/// data folder is.
fn create_private_dir(folder: &Path) -> Result<()> {
    if folder.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    restrict(folder)
}

/// Creates `folder`, which must not exist yet, owner-only.
fn create_new_private_dir(folder: &Path) -> Result<()> {
    std::fs::create_dir(folder).with_context(|| format!("creating {}", folder.display()))?;
    restrict(folder)
}

fn restrict(folder: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))
            .with_context(|| format!("restricting {} to its owner", folder.display()))?;
    }
    Ok(())
}

/// Makes the entries of `root` and of every folder under it durable.
fn sync_folders(root: &Path) -> Result<()> {
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            sync_folders(&entry.path())?;
        }
    }
    fsync_dir(root)
}

fn sha256(path: &Path) -> Result<String> {
    let mut file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).with_context(|| format!("reading {}", path.display()))?;
    Ok(format!("{:x}", hasher.finalize()))
}

/// This machine's host name, which the manifest records.
fn host_name() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: the buffer is valid for writes of its whole length, and gethostname writes at most
    // that many bytes.
    if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } != 0 {
        return String::new();
    }
    let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

impl Manifest {
    /// Whether the daemon's store is among the files, and not only something else at its name.
    fn holds_the_store(&self) -> bool {
        self.files.iter().any(|file| file.database && file.path == STORE_FILE)
    }

    /// What the backup holds, for people: a line per project naming its local files with their
    /// sizes, then a line for the files beside the projects, the store that holds every project's
    /// records among them.
    pub fn contents(&self) -> Vec<String> {
        let mut rest: Vec<&Entry> = self.files.iter().collect();
        let mut lines = Vec::new();
        for project in &self.projects {
            let folder = format!("projects/{}/", project.id);
            let (its, others): (Vec<&Entry>, Vec<&Entry>) =
                rest.into_iter().partition(|entry| entry.path.starts_with(&folder));
            rest = others;
            lines.push(format!("{} ({}): {}", project.name, project.id, listed(&its, &folder)));
        }
        if !rest.is_empty() {
            lines.push(format!("beside them: {}", listed(&rest, "")));
        }
        lines
    }

    /// When the backup was taken, in this machine's time zone: `2026-09-28 20:40:12 -0700`.
    pub fn taken_at(&self) -> String {
        LocalTime::at(self.taken).readable()
    }
}

fn listed(entries: &[&Entry], folder: &str) -> String {
    if entries.is_empty() {
        return "no files yet".into();
    }
    let named = entries
        .iter()
        .map(|entry| format!("{} {}", entry.path.strip_prefix(folder).unwrap_or(&entry.path), size(entry.bytes)));
    named.collect::<Vec<_>>().join(", ")
}

fn size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..1_048_576 => format!("{:.1} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

/// A moment in this machine's time zone, for the names of backup folders and for people.
struct LocalTime {
    tm: libc::tm,
}

impl LocalTime {
    fn at(ms: i64) -> LocalTime {
        let seconds = ms.div_euclid(1000) as libc::time_t;
        // SAFETY: `tm` holds integers and a pointer to a zone name, for which zero is a valid
        // value; localtime_r and gmtime_r read `seconds` and write `tm`, both valid for the call.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if unsafe { libc::localtime_r(&seconds, &mut tm) }.is_null() {
            unsafe { libc::gmtime_r(&seconds, &mut tm) };
        }
        LocalTime { tm }
    }

    /// `2026-09-28T204012-0700`: in time order within one zone, and naming the zone, so the
    /// backups of machines in two zones never read as one sequence.
    fn folder_name(&self) -> String {
        let t = &self.tm;
        format!(
            "{:04}-{:02}-{:02}T{:02}{:02}{:02}{}",
            t.tm_year + 1900,
            t.tm_mon + 1,
            t.tm_mday,
            t.tm_hour,
            t.tm_min,
            t.tm_sec,
            self.offset()
        )
    }

    /// `2026-09-28 20:40:12 -0700`.
    fn readable(&self) -> String {
        let t = &self.tm;
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {}",
            t.tm_year + 1900,
            t.tm_mon + 1,
            t.tm_mday,
            t.tm_hour,
            t.tm_min,
            t.tm_sec,
            self.offset()
        )
    }

    /// The zone's distance from UTC, `-0700`.
    fn offset(&self) -> String {
        let minutes = self.tm.tm_gmtoff / 60;
        let sign = if minutes < 0 { '-' } else { '+' };
        format!("{sign}{:02}{:02}", minutes.abs() / 60, minutes.abs() % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A data folder with one project, and a store with committed rows still in its write-ahead
    /// log, held open the way the daemon holds it, beside the files a backup leaves out.
    fn data_folder(root: &Path) -> Result<(Paths, Connection)> {
        let paths = Paths { runtime_dir: root.join("run"), data_dir: root.join("data") };
        let project = NamedProject { id: uuid::Uuid::new_v4(), name: "widgets".into() };
        Index::update(&paths, |index| index.register(&project, Some("github.com/acme/widgets")))?;
        std::fs::create_dir_all(paths.storage_dir(&project))?;
        let daemon = Connection::open(paths.store_path())?;
        daemon.pragma_update(None, "journal_mode", "WAL")?;
        // Nothing moves the log into the main file while this connection stays open.
        daemon.pragma_update(None, "wal_autocheckpoint", 0)?;
        daemon.execute_batch("CREATE TABLE task (id TEXT PRIMARY KEY, title TEXT)")?;
        for n in 0..100 {
            daemon.execute("INSERT INTO task VALUES (?1, ?2)", (format!("t{n}"), format!("task {n}")))?;
        }
        std::fs::write(paths.log_path(), "a log\n")?;
        std::fs::write(paths.checkouts_path(&project), "[]")?;
        std::fs::write(paths.storage_dir(&project).join("checkouts.json.tmp"), "half")?;
        Ok((paths, daemon))
    }

    #[test]
    fn a_backup_holds_the_writes_still_in_the_log_and_leaves_out_logs_and_temporary_files() -> Result<()> {
        let root = tempfile::tempdir()?;
        let (paths, _daemon) = data_folder(root.path())?;
        assert!(paths.data_dir.join("store-0.10.sqlite-wal").metadata()?.len() > 0, "the rows are in the log");

        let taken = take(&paths, &root.path().join("backups"), 7)?;
        let names: Vec<&str> = taken.manifest.files.iter().map(|entry| entry.path.as_str()).collect();
        let id = &taken.manifest.projects[0].id;
        assert_eq!(
            names,
            [format!("projects/{id}/checkouts.json"), "projects.toml".into(), "store-0.10.sqlite".into()]
        );
        let copy = Connection::open(taken.backup.join("store-0.10.sqlite"))?;
        let rows: i64 = copy.query_row("SELECT count(*) FROM task", [], |row| row.get(0))?;
        assert_eq!(rows, 100, "the copy holds what the log held");
        let files: Vec<String> = std::fs::read_dir(&taken.backup)?
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect::<Result<_>>()?;
        assert!(!files.iter().any(|f| f.ends_with("-wal") || f.ends_with("-shm")), "the copy is one file: {files:?}");
        Ok(())
    }

    /// The folder's store becomes one of the former format after the backup has looked at the folder and
    /// before it copies the store, as where another folder is put in this one's place. The anchors' cache
    /// is copied before the store, and holds the copying up for as long as it is locked here.
    #[test]
    fn a_backup_that_copies_a_former_store_put_there_meanwhile_fails_and_removes_no_older_one() -> Result<()> {
        let root = tempfile::tempdir()?;
        let (paths, _daemon) = data_folder(root.path())?;
        std::fs::write(paths.former_store_path(), "fwd store: store-0.10.sqlite\n")?;
        let project = NamedProject::from(&Index::load(&paths)?.projects[0]);
        let anchors = Connection::open(paths.storage_dir(&project).join("anchors.sqlite"))?;
        anchors.execute_batch("CREATE TABLE anchor (id TEXT)")?;
        let backups = root.path().canonicalize()?.join("backups");
        let older = take(&paths, &backups, 1)?.backup;
        let backups_there =
            || -> Result<Vec<PathBuf>> { std::fs::read_dir(&backups)?.map(|entry| Ok(entry?.path())).collect() };

        anchors.execute_batch("BEGIN EXCLUSIVE")?;
        let failed = std::thread::scope(|scope| {
            let backup = scope.spawn(|| take(&paths, &backups, 1));
            while !backup.is_finished()
                && !backups_there()?.iter().any(|folder| *folder != older && folder.join("projects").is_dir())
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::fs::remove_file(paths.former_store_path())?;
            Connection::open(paths.former_store_path())?.execute_batch("CREATE TABLE kept (text TEXT)")?;
            anchors.execute_batch("COMMIT")?;
            anyhow::Ok(backup.join().expect("the backup's thread").expect_err("the copy holds a former store"))
        })?;
        assert!(format!("{failed:#}").contains("was changed while it was copied"), "{failed:#}");
        assert_eq!(backups_there()?, [older], "no part of the copy is left, and the older backup is there");
        Ok(())
    }

    #[test]
    fn a_damaged_backup_is_refused_before_anything_is_written() -> Result<()> {
        let root = tempfile::tempdir()?;
        let (paths, _daemon) = data_folder(root.path())?;
        let taken = take(&paths, &root.path().join("backups"), 7)?;
        std::fs::write(taken.backup.join("projects.toml"), "# edited\n")?;
        let into = root.path().join("restored");
        let refused = restore(&paths, &taken.backup, &into).expect_err("a damaged backup is refused");
        assert!(format!("{refused:#}").contains("projects.toml has"), "{refused:#}");
        assert!(!into.exists(), "nothing was written");
        Ok(())
    }

    /// Search's folder at the top of the data folder is filled with what a search may keep: a database
    /// held open with its writes still in the log, a log whose database is gone, and folders of files.
    /// None of it is copied. A project's own folder has a folder of the same name, which is no such
    /// thing and is copied.
    #[test]
    fn a_backup_passes_over_what_search_keeps_and_no_other_folder_of_that_name() -> Result<()> {
        let root = tempfile::tempdir()?;
        let (paths, _daemon) = data_folder(root.path())?;
        let search = paths.search_dir();
        std::fs::create_dir_all(search.join("index/segments"))?;
        let words = Connection::open(search.join("words.sqlite"))?;
        words.pragma_update(None, "journal_mode", "WAL")?;
        words.pragma_update(None, "wal_autocheckpoint", 0)?;
        words.execute_batch("CREATE TABLE word (word TEXT); INSERT INTO word VALUES ('retry')")?;
        for beside in ["words.sqlite-wal", "words.sqlite-shm"] {
            assert!(search.join(beside).metadata()?.len() > 0, "SQLite keeps {beside} beside the database");
        }
        for file in ["gone.sqlite-wal", "index/config.json", "index/segments/1.bin"] {
            std::fs::write(search.join(file), "search keeps this")?;
        }
        let project = NamedProject::from(&Index::load(&paths)?.projects[0]);
        let of_the_project = paths.storage_dir(&project).join("search");
        std::fs::create_dir(&of_the_project)?;
        std::fs::write(of_the_project.join("notes.json"), "[]")?;

        let taken = take(&paths, &root.path().join("backups"), 7)?;
        let names: Vec<&str> = taken.manifest.files.iter().map(|entry| entry.path.as_str()).collect();
        let id = &project.id;
        assert_eq!(
            names,
            [
                format!("projects/{id}/checkouts.json"),
                format!("projects/{id}/search/notes.json"),
                "projects.toml".into(),
                "store-0.10.sqlite".into()
            ]
        );
        assert!(!taken.backup.join("search").exists(), "the folder itself is not in the backup");
        assert!(taken.backup.join(format!("projects/{id}/search/notes.json")).is_file());
        Ok(())
    }

    #[test]
    fn a_manifest_path_that_leaves_the_backup_is_refused() {
        for path in ["../elsewhere", "/etc/passwd", "projects/../../x", ""] {
            assert!(inside(path).is_err(), "{path:?} is refused");
        }
        assert_eq!(inside("projects/a/anchors.sqlite").ok(), Some(PathBuf::from("projects/a/anchors.sqlite")));
    }
}
