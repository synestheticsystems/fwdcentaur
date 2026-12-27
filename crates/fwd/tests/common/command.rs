//! How a suite runs `fwd` on a data folder of its own (backup.rs, store_folder). Apart from `mod.rs`,
//! since suites that do not call it take that file, and the compiler would warn there of a function
//! never used.

use fwd_core::project::Paths;
use std::process::Command;

/// `fwd` with `args` and its output in `format`, run against `paths` the way a person's shell with
/// `FWD_DATA_DIR` and `FWD_RUNTIME_DIR` set would run it, and with nothing of the environment of
/// whoever runs the tests that names a project, a principal, a scope or another build's daemon.
pub fn fwd_in(format: &str, paths: &Paths, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fwd"));
    command
        .args(args)
        .args(["--format", format])
        .env("FWD_RUNTIME_DIR", &paths.runtime_dir)
        .env("FWD_DATA_DIR", &paths.data_dir)
        .env_remove("FWD_PROJECT")
        .env_remove("FWD_AS")
        .env_remove("FWD_SCOPE")
        .env_remove("FWD_DAEMON_BIN");
    command
}
