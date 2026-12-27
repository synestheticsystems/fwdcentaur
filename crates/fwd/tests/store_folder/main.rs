//! fwd's guard over a data folder, on the real binary: what the daemon does by what the folder holds
//! of the store and of its signpost (`daemon`), and what a backup and a restore say of a folder the
//! daemon refuses (`backup`). A refusal changes no file: each test compares every file of the folder
//! before and after, by its name, size and SHA-256.

#[path = "../common/command.rs"]
mod command;
#[path = "../common/mod.rs"]
mod common;

mod backup;
mod daemon;

use anyhow::Result;
use common::Scratch;
use fwd_core::project::{self, NamedProject, Paths};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// The files SQLite keeps beside a database, by what it adds to the database's name.
const SQLITE_FILE_SUFFIXES: [&str; 3] = ["-wal", "-shm", "-journal"];

/// The signpost's first line, by value, as every build and the store's converter write it.
const SIGNPOST_LINE: &str = "fwd store: store-0.10.sqlite\n";

/// A data folder with one project in its index and no store yet.
struct Folder {
    root: Scratch,
    paths: Paths,
    project: NamedProject,
}

impl Folder {
    fn new() -> Result<Folder> {
        let root = Scratch::new()?;
        let paths = root.paths("run", "data");
        let checkout = root.path().join("widgets");
        std::fs::create_dir_all(&checkout)?;
        let options = project::InitOptions { name: Some("widgets"), ..Default::default() };
        let project = project::init(&paths, &checkout, options)?.0.project;
        Ok(Folder { root, paths, project })
    }

    /// The file `name` of the data folder.
    fn at(&self, name: &str) -> PathBuf {
        self.paths.data_dir.join(name)
    }

    /// Puts a small database at `name`, with one row in it.
    fn put_database(&self, name: &str) -> Result<()> {
        let database = rusqlite::Connection::open(self.at(name))?;
        Ok(database.execute_batch("CREATE TABLE kept (text TEXT); INSERT INTO kept VALUES ('a record')")?)
    }

    /// Puts a small database where a build from before the one store kept the project's records, and
    /// gives its name in the data folder.
    fn put_the_projects_own_store(&self) -> Result<String> {
        let name = format!("projects/{}/project.sqlite", self.project.id);
        std::fs::create_dir_all(self.paths.storage_dir(&self.project))?;
        self.put_database(&name)?;
        Ok(name)
    }

    fn put(&self, name: &str, text: &str) -> Result<()> {
        Ok(std::fs::write(self.at(name), text)?)
    }

    fn put_signpost(&self) -> Result<()> {
        self.put("store.sqlite", &format!("{SIGNPOST_LINE}for a person\n"))
    }

    /// Puts at `name` each thing that is no database, and takes it away again after `then`, which is
    /// given how a refusal names it.
    fn with_each_foreign_thing(&self, name: &str, mut then: impl FnMut(&str) -> Result<()>) -> Result<()> {
        self.put(name, "")?;
        then("an empty file")?;
        self.put(name, "a note of someone's\nand more\n")?;
        then("\"a note of someone's\"")?;
        std::fs::remove_file(self.at(name))?;
        std::fs::create_dir(self.at(name))?;
        then("a folder")?;
        Ok(std::fs::remove_dir(self.at(name))?)
    }
}

/// `fwd daemon serve` on the folders of `paths`.
fn daemon_serve(paths: &Paths) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fwd"));
    command.args(["daemon", "serve", "--runtime-dir"]).arg(&paths.runtime_dir).arg("--data-dir").arg(&paths.data_dir);
    command
}

/// What `fwd daemon serve` says on its standard error as it refuses the data folder of `paths`. One that
/// hosts the folder instead is stopped, and the test fails, where waiting for its end would last.
fn refusal_of_the_daemon(paths: &Paths) -> Result<String> {
    let mut daemon = daemon_serve(paths).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
    while daemon.try_wait()?.is_none() {
        if paths.port_file().exists() {
            daemon.kill()?;
            daemon.wait()?;
            panic!("the daemon hosts a folder it is to refuse: {:#?}", listing(&paths.data_dir)?);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = daemon.wait_with_output()?;
    assert!(!out.status.success(), "a refusal is a failure of the command: {}", out.status);
    Ok(String::from_utf8_lossy(&out.stderr).into_owned())
}

/// Every file under `folder`, by its path there, with its size and SHA-256, and every folder.
fn listing(folder: &Path) -> Result<BTreeMap<String, String>> {
    fn walk(root: &Path, folder: &Path, into: &mut BTreeMap<String, String>) -> Result<()> {
        for entry in std::fs::read_dir(folder)? {
            let path = entry?.path();
            let name = path.strip_prefix(root)?.to_string_lossy().into_owned();
            if path.is_dir() {
                into.insert(name, "a folder".into());
                walk(root, &path, into)?;
            } else {
                let bytes = std::fs::read(&path)?;
                into.insert(name, format!("{} bytes, {:x}", bytes.len(), Sha256::digest(&bytes)));
            }
        }
        Ok(())
    }
    let mut found = BTreeMap::new();
    walk(folder, folder, &mut found)?;
    Ok(found)
}
