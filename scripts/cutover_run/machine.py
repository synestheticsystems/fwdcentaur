"""The machine that a run switches over: its folders, its installed fwd, and the daemon that this fwd runs."""

import json
import os
import subprocess
import tempfile
import time
from pathlib import Path

from cutover_run.system import programs, signals
from cutover_run.system.folders import leads_into, sha256
from cutover_run.system.locks import Lock
from cutover_run.system.programs import NoAnswer
from cutover_run.words import Failure, say

STOP_WAIT = 300  # seconds the daemon it stops has until its process is gone, unless --stop-wait says otherwise
ASK_AGAIN = 5  # seconds between two of its `fwd daemon stop`, where the first ended with an error
LAST_WORDS = 5  # seconds `fwd daemon stop` has to end after the daemon, before it is killed
START_WAIT = 120  # seconds the daemon it starts has to open every project and answer, unless --start-wait says otherwise


def default_data_dir():
    return Path(os.environ.get("FWD_DATA_DIR") or Path.home() / "Library/Application Support/fwd")


def default_runtime_dir():
    return Path(os.environ.get("FWD_RUNTIME_DIR") or Path(tempfile.gettempdir()) / f"fwd-{os.getuid()}")


class NoDaemon(Failure):
    """`fwd daemon status` gave no daemon's status. The words are its own: that none answers, or what else
    it met."""


def files_beside_stores(folder):
    """Every file in a data folder but the stores, which only a daemon writes, by its SHA-256: each
    project's own store in the per-project layout, else the one store, by the name each format gives it."""

    def store(path):
        relative = path.relative_to(folder)
        one_store = relative in (Path("store.sqlite"), Path("store-0.10.sqlite"))
        return one_store or (path.name == "project.sqlite" and path.parent.parent == folder / "projects")

    return {path.relative_to(folder): sha256(path) for path in sorted(folder.rglob("*")) if path.is_file() and not store(path)}


def is_a_daemon_of(command, folder):
    """Whether a process with this command line is a daemon of the folder, whatever its runtime folder. Its
    line ends with the folder: that of another folder can begin with the same path, such as the copy on which
    a hop's tool runs a daemon."""
    return " daemon serve " in command and command.endswith(f" --data-dir {folder}")


class Machine:
    """The data folder, the runtime folder and the installed binary this run switches over."""

    def __init__(self, data, runtime, installed, stop_wait, start_wait):
        self.data, self.runtime, self.installed = data, runtime, installed
        self.stop_wait, self.start_wait = stop_wait, start_wait
        self.env = {k: v for k, v in os.environ.items() if k not in ("FWD_PROJECT", "FWD_AS", "FWD_SCOPE")}
        self.env.update(FWD_DATA_DIR=str(data), FWD_RUNTIME_DIR=str(runtime))

    def resting(self, path, pin):
        return path.with_name(f"{path.name}.{pin}")

    def incoming_binary(self):
        """Where the copy of the staged fwd stands until it is installed."""
        return self.installed.with_name(f"{self.installed.name}.incoming")

    def moves(self, path, hop):
        """Whether a path leads into the data folder or into one of the two that rest beside it in this hop, and so
        leads elsewhere, or nowhere, once these are exchanged and renamed."""
        folders = (self.data, self.resting(self.data, hop.old), self.resting(self.data, hop.new))
        return any(leads_into(path, folder) for folder in folders)

    def locks(self):
        """The one that a launcher holds and the one that a daemon does, neither taken yet."""
        return Lock(self.runtime / "daemon.bootstrap.lock", "bootstrap"), Lock(self.runtime / "daemon.lock", "lifetime")

    def fwd(self, *args, limit=None):
        """What the installed fwd prints. It has READ_LIMIT seconds where `limit` gives no other."""
        done = programs.run([str(self.installed), *args], limit or programs.READ_LIMIT, env=self.env)
        if done.returncode != 0:
            raise NoAnswer(f"`fwd {' '.join(args)}` failed: {programs.on_one_line(done.stderr)}")
        return done.stdout

    def status(self, limit=None):
        """The answering daemon's status (pid and hosted projects); starts nothing."""
        done = programs.run([str(self.installed), "daemon", "status"], limit or programs.READ_LIMIT, env=self.env)
        if done.returncode != 0 or not done.stdout.startswith("{"):
            raise NoDaemon(programs.on_one_line(done.stderr) or programs.on_one_line(done.stdout) or f"`fwd daemon status` ended with status {done.returncode}")
        return json.loads(done.stdout)

    def answering(self):
        """The process id of the daemon that answers, or None where none does."""
        try:
            return programs.answer_to(self.status)["pid"]
        except NoDaemon:
            return None

    def refuse_another_than(self, pid):
        """For a run that no command can start a daemon under any more. Until then the daemon `pid`, which it
        looked at, could end and a command start the next one: `fwd daemon stop` would stop that one, whatever
        folder it serves. Where none answers there is none to refuse, and the lifetime lock tells the rest."""
        answering = self.answering()
        if answering not in (None, pid):
            raise Failure(f"another daemon (pid {answering}) took the place of the one that was looked at (pid {pid}): run this again")

    def refuse_a_daemon_of_another_folder(self, pid):
        """For the daemon that answers through the runtime folder, before it is asked to stop: the runtime
        folder alone does not tell which data folder it serves."""
        command = programs.processes().get(pid, "no process has that id")
        if not is_a_daemon_of(command, self.data):
            raise Failure(f"the daemon (pid {pid}) that answers through {self.runtime} does not name --data-dir {self.data}: {command}")

    def other_daemons(self, folders, besides=()):
        """The process ids of each of these folders' daemons but those in `besides`, such as the one of this
        runtime folder, by the folder; one that has none is left out."""
        commands = programs.processes()
        found = {
            folder: sorted(pid for pid, command in commands.items() if pid not in besides and is_a_daemon_of(command, folder))
            for folder in folders
        }
        return {folder: others for folder, others in found.items() if others}

    def refuse_other_daemons(self, folders, besides=()):
        """`folders` are the data folder and each that is to take its place: a daemon that serves that one goes
        on with it there, beside the one that is started then."""
        others = self.other_daemons(folders, besides)
        if others:
            raise Failure(f"{self.served_by_others(others)}: end it, wait until `ps` lists it no more, and run this again")

    def tell_of_other_daemons(self, what_next, besides=()):
        """Says which other daemons there are of each folder that `what_next` has, and what it has a person do about
        them, where a run goes on whatever the look finds, and where it cannot be made. The process ids it told of."""
        try:
            others = self.other_daemons(what_next, besides)
        except (NoAnswer, OSError) as error:
            of_these = " or ".join(map(str, what_next))
            say(f"to read: whether another daemon serves {of_these} is not known, since the look for one gave no answer: {error}")
            return []
        for folder, pids in others.items():
            say(f"to read: {self.served_by_others({folder: pids})}; {what_next[folder]}")
        return [pid for pids in others.values() for pid in pids]

    def served_by_others(self, others):
        """What a person is told of `others`, as `other_daemons` gives them."""
        return ", and ".join(
            f"{folder} is served through another runtime folder than {self.runtime} (pid {', '.join(map(str, pids))}), "
            "by a daemon that the locks of this one do not hold off"
            for folder, pids in others.items()
        )

    def counts(self, projects):
        """Per project: tasks, closed ones among them, relations and decisions, as the answering
        daemon reads them."""
        counts = {}
        for project in sorted(projects):
            graph = json.loads(programs.answer_to(lambda: self.fwd("--project", project, "graph", "--all")))
            decisions = json.loads(programs.answer_to(lambda: self.fwd("--project", project, "decision", "list")))
            counts[project] = (len(graph["tasks"]), len(graph["relations"]), len(decisions))
        return counts

    def stop_daemon(self, pid):
        """Has the daemon stop, and goes by its process alone: `fwd daemon stop` ends with an error on
        a daemon that needs longer than the command waits, though it ends a moment later. It ends with
        one too where the daemon was slow to say who it is, and then it has asked it for nothing. So it
        is run again for as long as it ends with an error and the process is there."""
        say(f"stopping the daemon (pid {pid}); its process has {self.stop_wait} s to end")
        deadline = time.monotonic() + self.stop_wait
        was_asked = False
        while True:
            status, words = self.ask_to_stop(pid, deadline)
            was_asked = was_asked or "acknowledged the stop" in words  # what fwd says of a daemon that took it
            if not status:  # it ended well, or not at all
                break
            if programs.came_true(lambda: not programs.exists(pid), min(ASK_AGAIN, deadline - time.monotonic())) or time.monotonic() >= deadline:
                break
            say(f"asking the daemon to stop again, since the last `fwd daemon stop` ended with status {status}: {words}")
        ended = programs.came_true(lambda: not programs.exists(pid), deadline - time.monotonic())
        how = "did not end, and was killed" if status is None else f"ended with status {status}"
        say(f"`fwd daemon stop` {how}: {words}")
        if ended:
            return
        if was_asked:
            raise Failure(
                f"the daemon (pid {pid}) was asked to stop, and its process is still there after {self.stop_wait} s; this script "
                f"does not end it: wait until `ps -p {pid}` lists it no more, or end it yourself, and run this again"
            )
        raise Failure(
            f"no `fwd daemon stop` of the last {self.stop_wait} s is known to have reached the daemon (pid {pid}), which is still "
            f"there; the last one {how}: {words}. The daemon can be sound and slow to answer, so it is not to be killed for this: run this again"
        )

    def ask_to_stop(self, pid, deadline):
        """One `fwd daemon stop`: its exit status and what it said. It is let run until the deadline,
        and once the daemon is gone for LAST_WORDS seconds more, since it can hang as it ends; where it
        has to be killed, its status is None."""
        with tempfile.TemporaryFile() as printed:
            asking = subprocess.Popen(
                [str(self.installed), "daemon", "stop"], cwd=programs.ROOT, env=self.env, stdin=subprocess.DEVNULL, stdout=printed,
                stderr=subprocess.STDOUT, preexec_fn=signals.unblock_stopping_signals,
            )
            try:
                programs.came_true(lambda: asking.poll() is not None or not programs.exists(pid), deadline - time.monotonic())
                programs.came_true(lambda: asking.poll() is not None, LAST_WORDS)
                status = asking.poll()
            finally:
                if asking.poll() is None:
                    asking.kill()
                    asking.wait()
            printed.seek(0)
            return status, programs.on_one_line(printed.read().decode(errors="replace")) or "it said nothing"

    def start_daemon(self):
        """Starts `fwd daemon serve` as a launcher does (crates/fwd-core/src/daemon.rs,
        spawn_daemon): its own session, its output appended to the folder's daemon.log."""
        with open(self.data / "daemon.log", "ab") as log:
            return subprocess.Popen(
                [str(self.installed), "daemon", "serve", "--runtime-dir", str(self.runtime), "--data-dir", str(self.data)],
                cwd=programs.ROOT, env=self.env, stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True, close_fds=True,
                preexec_fn=signals.unblock_stopping_signals,
            )

    def await_answer(self, progress):
        """The status of the daemon `progress` records once it answers, recorded as answered in the
        same uninterrupted step that recognises the answer; a failure when it exits or does not
        answer in time."""
        daemon = progress.daemon
        limit = self.start_wait / programs.READ_TRIES  # so that a call that hangs does not take all the time there is
        deadline = time.monotonic() + self.start_wait
        while time.monotonic() < deadline:
            if daemon.poll() is not None:
                raise Failure(f"the daemon it started exited with status {daemon.returncode}")
            try:
                with signals.uninterrupted():
                    status = self.status(limit)
                    if status.get("pid") == daemon.pid:
                        progress.answered = True
                        return status
            except NoDaemon:
                pass  # it is still opening its projects
            except NoAnswer as error:
                say(str(error))
            time.sleep(0.2)
        raise Failure(f"the daemon it started did not answer within {self.start_wait} s")
