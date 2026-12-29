//! The copy of a data folder that the old build of fwd runs on.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use super::OldBuildError;
use crate::files::folder::{DataFolder, FolderError, TemporaryFolder};
use crate::files::FileError;
use crate::programs::{Program, ProgramError, Running, Waiting};
use crate::stop::Stop;

type Places = [(&'static str, &'static str); 5];
/// The variables by which fwd finds every folder that it works in, each with the name of that folder in the copy.
/// One of them left out would lead it to the folders of whoever runs this, the data folder among them.
const PLACES: Places = [
    ("FWD_DATA_DIR", "data"),
    ("FWD_RUNTIME_DIR", "run"),
    ("FWD_DEV_RUNNER_DIR", "dev-runner"),
    ("HOME", "home"),
    ("TMPDIR", "tmp"),
];
const DATA: &str = PLACES[0].1;
const RUN: &str = PLACES[1].1;
/// The daemon's file that says where it listens.
const PORT_FILE: &str = "daemon.ws";

/// A folder with the copy of a data folder in it and the other folders that fwd works in. It is removed at the
/// latest when this is dropped, so what runs in it is to end before.
pub(super) struct ServedCopy {
    folder: TemporaryFolder,
    environment: Vec<(&'static str, PathBuf)>,
}

impl ServedCopy {
    /// Copies `folder` beside `destination`. Nothing serves the copy yet.
    pub fn of(folder: &DataFolder, destination: &Path) -> Result<Self, OldBuildError> {
        let copy = TemporaryFolder::beside(destination, "check")?;
        folder.copy_to_be_served(&copy.path().join(DATA))?;
        for (_, name) in PLACES.into_iter().filter(|(_, name)| *name != DATA) {
            let path = copy.path().join(name);
            fs::create_dir(&path).map_err(FileError::at(&path))?;
        }
        Ok(Self { environment: environment(copy.path(), PLACES)?, folder: copy })
    }

    /// Starts `program` with `arguments` and with no variable of this process's. What it prints goes into the
    /// files `<name>.out` and `<name>.err` of the copy. It is not started where the run is asked to end by then.
    pub fn start(
        &self,
        program: &Program,
        arguments: impl IntoIterator<Item: AsRef<OsStr>>,
        name: &str,
        stop: Stop,
    ) -> Result<Running, OldBuildError> {
        let file = |kind| {
            let path = self.printed_at(name, kind);
            File::create(&path).map_err(FileError::at(&path))
        };
        let mut command = program.command();
        command.args(arguments).env_clear().env("PATH", "/usr/bin:/bin").envs(self.environment.iter().cloned());
        command.current_dir(self.folder.path()).stdout(file("out")?).stderr(file("err")?);
        // There is no look while the folder is copied, which can take a while, nor where a call has ended.
        stop.look().map_err(Waiting::from)?;
        Ok(Running::start(command).map_err(FileError::at(&program.path)).map_err(ProgramError::from)?)
    }

    pub fn serve(&self, program: &Program, stop: Stop) -> Result<Running, OldBuildError> {
        let [run, data] = [RUN, DATA].map(|name| self.folder.path().join(name));
        // The command by which fwd starts a daemon itself: `ps` shows by it on which folder one works.
        let [serve, runtime_dir, data_dir] = ["serve", "--runtime-dir", "--data-dir"].map(OsStr::new);
        let arguments = [OsStr::new("daemon"), serve, runtime_dir, run.as_os_str(), data_dir, data.as_os_str()];
        self.start(program, arguments, "daemon", stop)
    }

    /// Whether the daemon `daemon` answers here. It writes the file that says so once it listens; this folder is
    /// new, so no other wrote it.
    pub fn is_served_by(&self, daemon: &Running) -> bool {
        let named = fs::read(self.folder.path().join(RUN).join(PORT_FILE)).ok();
        let named = named.and_then(|named| serde_json::from_slice::<serde_json::Value>(&named).ok());
        named.is_some_and(|named| named["pid"] == daemon.id())
    }

    /// What the program that was started under `name` printed, and what it said on the error stream.
    pub fn printed(&self, name: &str) -> Result<[Vec<u8>; 2], FileError> {
        let [out, err] = ["out", "err"].map(|kind| {
            let path = self.printed_at(name, kind);
            fs::read(&path).map_err(FileError::at(&path))
        });
        Ok([out?, err?])
    }

    /// Removes the folder, or fails where something of it stays.
    pub fn remove(self) -> Result<(), FolderError> {
        self.folder.remove()
    }

    fn printed_at(&self, name: &str, kind: &str) -> PathBuf {
        self.folder.path().join(format!("{name}.{kind}"))
    }
}

/// The variables of `places` with their folders in `copy`. Nothing is started where one of them is elsewhere.
fn environment(copy: &Path, places: Places) -> Result<Vec<(&'static str, PathBuf)>, OldBuildError> {
    let place = |(variable, name)| {
        let path = copy.join(name);
        let stands = fs::canonicalize(&path).map_err(FileError::at(&path))?;
        match stands.parent() == Some(&fs::canonicalize(copy).map_err(FileError::at(copy))?) {
            true => Ok((variable, stands)),
            false => Err(OldBuildError::Elsewhere { variable, path: stands }),
        }
    };
    places.into_iter().map(place).collect()
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn a_folder_of_fwds_that_is_not_in_the_copy_is_refused() {
        let scratch = TempDir::new().unwrap();
        let copy = scratch.path().join("copy");
        for folder in ["copy", "copy/data", "copy/run", "copy/dev-runner", "copy/home", "copy/tmp", "elsewhere"] {
            fs::create_dir(scratch.path().join(folder)).unwrap();
        }
        symlink("../elsewhere", copy.join("link")).unwrap();
        let inside = environment(&copy, PLACES).unwrap();
        assert_eq!(inside.iter().map(|(variable, _)| *variable).collect::<Vec<_>>(), PLACES.map(|(name, _)| name));
        for elsewhere in ["link", "../elsewhere", ".", ".."] {
            for nth in 0..PLACES.len() {
                let mut places = PLACES;
                places[nth].1 = elsewhere;
                let refused = environment(&copy, places);
                assert!(
                    matches!(&refused, Err(OldBuildError::Elsewhere { variable, .. }) if *variable == PLACES[nth].0),
                    "{refused:?}"
                );
            }
        }
    }
}
