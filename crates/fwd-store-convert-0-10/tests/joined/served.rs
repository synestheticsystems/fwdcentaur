//! A converted folder, served by fwd's daemon.

use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use fwd_core::daemon::{self, Running};
use fwd_core::model::*;
use fwd_core::project::{NamedProject, Paths};
use fwd_core::store_signpost::FolderState;
use tempfile::TempDir;

use super::*;

/// How long a daemon can take until it answers, on a machine with much else to do.
const ANSWER_LIMIT: Duration = Duration::from_secs(120);

/// The daemon on a copy of the fixture's folder `converted`. It ends with this, whatever became of the test.
struct Served {
    daemon: Child,
    paths: Paths,
    scratch: TempDir,
}

impl Served {
    /// Starts it with nothing of the caller's environment.
    fn start() -> Self {
        let scratch = TempDir::new().unwrap();
        let paths = Paths { runtime_dir: scratch.path().join("runtime"), data_dir: scratch.path().join("data") };
        for (file, bytes) in listing(&fixture("converted")) {
            let file = paths.data_dir.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, bytes).unwrap();
        }
        assert_eq!(FolderState::read(&paths).unwrap(), FolderState::Signposted);
        let mut daemon = Command::new(program("fwd"));
        daemon
            .args(["daemon", "serve", "--runtime-dir"])
            .arg(&paths.runtime_dir)
            .arg("--data-dir")
            .arg(&paths.data_dir);
        daemon.env_clear().env("PATH", "/usr/bin:/bin").env("HOME", scratch.path()).env("TMPDIR", scratch.path());
        let said = fs::File::create(scratch.path().join("said")).unwrap();
        let daemon = daemon.stdin(Stdio::null()).stdout(Stdio::null()).stderr(said).spawn().unwrap();
        Self { daemon, paths, scratch }
    }

    /// The daemon once it answers.
    async fn running(&mut self) -> Running {
        let until = Instant::now() + ANSWER_LIMIT;
        while self.daemon.try_wait().unwrap().is_none() && Instant::now() < until {
            if let Some(running) = daemon::status(&self.paths).await.unwrap() {
                return running;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the daemon does not answer: {}", fs::read_to_string(self.scratch.path().join("said")).unwrap());
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

#[tokio::test]
async fn the_daemon_hosts_each_project_of_a_converted_folder_with_its_records() {
    let mut served = Served::start();
    let running = served.running().await;
    let mut hosted = BTreeMap::new();
    for project in running.projects {
        assert_eq!(project.error, None, "{}", project.name);
        let named = NamedProject { id: project.id, name: project.name.clone() };
        let client = daemon::connect(&served.paths, &running.pf, &named, ANSWER_LIMIT).await.unwrap();
        let tasks = client.graph.all::<TaskView>().await.unwrap().len();
        let messages = client.graph.all::<(PlacementView, MessageRoutingView)>().await.unwrap().len();
        hosted.insert(project.name, (tasks, messages));
    }
    assert_eq!(hosted, [("harbor".to_owned(), (21, 35)), ("orchard".to_owned(), (1, 6))].into());
}
