//! The programs that stand in for the old build of fwd and for the judge, `tests/stand-ins`.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::programs::Program;

/// One of them in a folder of its own.
pub struct StandIn {
    folder: TempDir,
}

impl StandIn {
    pub fn for_the_old_build() -> Self {
        Self::of("old-build.sh")
    }

    pub fn for_the_judge() -> Self {
        Self::of("judge.sh")
    }

    fn of(script: &str) -> Self {
        let stand_in = Self { folder: TempDir::new().unwrap() };
        let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stand-ins");
        symlink(scripts.join(script), stand_in.path()).unwrap();
        stand_in
    }

    /// Has it run `script` first where it is called as `call` says.
    pub fn on(self, call: &str, script: &str) -> Self {
        fs::write(self.folder.path().join(format!("on-{call}")), script).unwrap();
        self
    }

    pub fn path(&self) -> PathBuf {
        self.folder.path().join("program")
    }

    pub fn program(&self) -> Program {
        Program::at(&self.path()).unwrap()
    }

    /// What it was called with, a line for each call.
    pub fn calls(&self) -> Vec<String> {
        let calls = fs::read_to_string(self.folder.path().join("calls")).unwrap_or_default();
        calls.lines().map(str::to_owned).collect()
    }

    /// Whether the daemon that it was runs still.
    pub fn daemon_runs(&self) -> bool {
        let id = fs::read_to_string(self.folder.path().join("daemon.pid")).expect("a daemon that was started");
        // SAFETY: signal 0 is not sent: `kill` says whether it could be.
        unsafe { libc::kill(id.trim().parse().unwrap(), 0) == 0 }
    }
}
