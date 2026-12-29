"""A scratch machine: a data folder, a runtime folder and an installed fwd of its own, laid out where
a person's are, with a stand-in for every program cutover.py is given."""

import fcntl
import hashlib
import json
import os
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE.parent / "cutover.py"
PROJECT, ANOTHER_PROJECT = "1b4e28ba-2fa1-41d2-883f-0016d3cca427", "6fa459ea-ee8a-4ca4-894e-db77e160355e"
DATABASE = b"SQLite format 3\0"
PER_PROJECT = f"projects/{PROJECT}/project.sqlite"
# Where each layout, by the name its folder rests under, keeps the store.
STORES = {
    "f8e85d2": PER_PROJECT, "5d8a000b": PER_PROJECT,
    "per-project": PER_PROJECT, "one-store": "store.sqlite",
    "c8df01cc": "store.sqlite", "ankurah-0.10": "store-0.10.sqlite",
}
# Seconds after which a test gives up on what it waits for. That comes within a few where all is well, so this costs
# nothing then. It is so long because macOS looks a program file over as it first starts, which took over two minutes for
# one file on a busy machine, and because one wait can hold several such starts.
GIVES_UP_AFTER = 600


class ScratchMachine:
    """`old` and `new` are the names of the hop's two layouts. The machine starts with the original
    folder in place and the old build installed; no daemon runs until `start_daemon`."""

    def __init__(self, case, hop, old, new, judged):
        directory = tempfile.TemporaryDirectory(prefix="cutover-", ignore_cleanup_errors=True)
        case.addCleanup(directory.cleanup)
        self.hop, self.old, self.new, self.judged = hop, old, new, judged
        self.home = Path(directory.name).resolve()
        self.data = self.home / "Library/Application Support/fwd"
        self.fwd = self.home / ".cargo/bin/fwd"
        self.runtime, self.another_runtime, self.record = (self.home / name for name in ("run", "another-run", "record"))
        self.staged, self.converter, self.judge = (self.home / "staged" / name for name in ("fwd", "converter", "judge"))
        self.backups, self.report, self.first_on_the_path = (self.home / name for name in ("backups", "report", "programs"))
        self.limits = {}
        self.faults, self.converter_does, self.ps_fails_at = (), "", ()
        for folder in (
            self.data, self.fwd.parent, self.runtime, self.another_runtime, self.record, self.staged.parent, self.backups,
            self.first_on_the_path, self.home / "tmp",
        ):
            folder.mkdir(parents=True)
        self.write_program("fwd", self.fwd, BUILD=old, STORE=STORES[old])
        self.write_program("fwd", self.staged, BUILD=new, STORE=STORES[new])
        self.write_program("converter", self.converter, OLD_STORE=STORES[old], NEW_BUILD=new, NEW_STORE=STORES[new])
        self.write_program("judge", self.judge)
        self.write_program("ps", self.first_on_the_path / "ps")
        self.builds = {sha256(self.fwd): "old", sha256(self.staged): "new"}
        (self.data / "projects.toml").write_text(f'[[project]]\nid = "{PROJECT}"\nname = "made up"\n')
        self.write_store(self.data, old)
        case.addCleanup(self.end_daemons)

    def write_program(self, stand_in, path, **constants):
        """A copy of a stand-in with its constants written in, so that two builds differ by their bytes."""
        source = (HERE / "stand_ins" / f"{stand_in}.py").read_text()
        if constants:
            unnamed = f"{', '.join(constants)} = {', '.join(['"unnamed"'] * len(constants))}"
            assert unnamed in source, unnamed
            source = source.replace(unnamed, f"{', '.join(constants)} = {', '.join(map(repr, constants.values()))}")
        path.write_text(f"#!{sys.executable} -IS\n{source}")
        path.chmod(0o755)

    def write_store(self, folder, build):
        store = folder / STORES[build]
        store.parent.mkdir(parents=True, exist_ok=True)
        content = {"build": build, "tasks": [1, 2, 3], "closed tasks": [4], "relations": [1, 2], "decisions": [1], "notes": []}
        store.write_bytes(DATABASE + json.dumps(content).encode())

    def arrange(self, stands):
        """Lays the folders and binaries out as `standing` names them, two names of one build as two
        links to one file, as cutover.py leaves them."""
        programs = {"old": self.fwd.read_bytes(), "new": self.staged.read_bytes()}
        incoming = self.data.with_name("arranged")
        os.rename(self.data, self.home / "original")
        subprocess.run(
            [self.converter, "--from", self.home / "original", "--to", incoming, *self.judging_options()],
            env=self.env(), check=True, capture_output=True,
        )
        laid = {}
        for name, stands_there in stands.items():
            path = self.path(name)
            if name.startswith("data"):
                os.rename(self.home / "original" if stands_there == "original" else incoming, path)
            elif stands_there in laid:
                os.link(laid[stands_there], path)
            else:
                path.write_bytes(programs[stands_there])
                path.chmod(0o755)
                laid[stands_there] = path

    def judging_options(self):
        return ["--old-fwd", self.fwd, "--judge", self.judge, "--report", self.report] if self.judged else []

    def path(self, name):
        """`data` or `fwd`, `.old`, `.new` or `.incoming` after it: where that rests."""
        thing, _, resting = name.partition(".")
        path = {"data": self.data, "fwd": self.fwd}[thing]
        suffix = {"": "", "old": f".{self.old}", "new": f".{self.new}"}.get(resting, f".{resting}")
        return path.with_name(path.name + suffix)

    def standing(self):
        """What stands under each name a switch can move something to: of a folder, whether it is the
        original or the converted one, by the store in it; of a binary, its build, by its SHA-256."""
        folders = {name: self.folder_at(self.path(name)) for name in ("data", "data.old", "data.new") if self.path(name).exists()}
        folders |= {"data.aside": self.folder_at(aside) for aside in self.data.parent.glob("fwd.aside-*")}
        binaries = {
            name: self.builds.get(sha256(self.path(name)), "neither build")
            for name in ("fwd", "fwd.old", "fwd.new", "fwd.incoming") if self.path(name).exists()
        }
        return folders | binaries

    def folder_at(self, path):
        for build, name in ((self.old, "original"), (self.new, "converted")):
            store = path / STORES[build]
            if store.exists() and store.read_bytes().startswith(DATABASE) and self.store_in(path, build)["build"] == build:
                return name
        return "neither folder"

    def store_in(self, path, build):
        return json.loads((path / STORES[build]).read_bytes()[len(DATABASE):])

    def called(self):
        """What the hop's tool wrote of the call it got."""
        return json.loads((self.record / "called.json").read_text())

    def leftovers(self):
        """What a hop's tool made beside the data folder and did not clear away."""
        return sorted(path.name for path in self.data.parent.iterdir() if ".check-" in path.name or ".partial-" in path.name)

    def env(self, **more):
        """No variable of the caller's, so that nothing here reaches this machine's own fwd."""
        return {
            "PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "HOME": str(self.home), "TMPDIR": str(self.home / "tmp"),
            "FWD_DATA_DIR": str(self.data), "FWD_RUNTIME_DIR": str(self.runtime), "PYTHONDONTWRITEBYTECODE": "1",
            "STAND_IN_RECORD": str(self.record), "STAND_IN_RUNTIME": str(self.runtime),
            "STAND_IN_ANOTHER_RUNTIME": str(self.another_runtime), **more,
        }

    def broken_worktree(self):
        """A folder in which every call of fwd fails, to start in what is to leave it before it calls one."""
        folder = self.home / "worktree"
        folder.mkdir(exist_ok=True)
        (folder / "broken-worktree").touch()
        return folder

    def run_fwd(self, *args):
        """The installed fwd as a client runs it; its output."""
        done = subprocess.run([self.fwd, *args], env=self.env(), capture_output=True, text=True, timeout=GIVES_UP_AFTER)
        assert done.returncode == 0, f"fwd {' '.join(args)}: {done.stderr}"
        return done.stdout

    def start_daemon(self, program=None, **more):
        """Starts a daemon of the build that `program` is, or else of the installed one, with the faults that the
        machine has by then, and with the variables `more` instead of the machine's own."""
        env = self.env(STAND_IN_FAULTS=",".join(self.faults), **more)
        subprocess.run([program or self.fwd, "daemon", "start"], env=env, check=True, timeout=GIVES_UP_AFTER)

    def daemon(self, runtime=None):
        """The pid and build of the daemon that answers through the runtime folder, or None."""
        try:
            answer = json.loads(((runtime or self.runtime) / "daemon.ws").read_text())
        except FileNotFoundError:
            return None
        return answer if is_running(answer["pid"]) else None

    def serving_build(self):
        daemon = self.daemon()
        return daemon and {self.old: "old", self.new: "new"}[daemon["build"]]

    def end_daemons(self):
        for runtime in (self.runtime, self.another_runtime):
            daemon = self.daemon(runtime)
            if daemon:
                os.kill(daemon["pid"], signal.SIGTERM)

    def lock_is_held(self, name):
        with open(self.runtime / name, "a") as file:
            try:
                fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)
                return False
            except BlockingIOError:
                return True

    def cutover(self, direction, *stops, **options):
        """Runs cutover.py to its end; `stops` are what stopped_at.py takes."""
        script = self.start_cutover(direction, *stops, **options)
        output, _ = script.communicate(timeout=GIVES_UP_AFTER)
        return Ended(script.returncode, output)

    def cutover_while(self, direction, change, meanwhile, call=1, *stops, **options):
        """Runs cutover.py to its end, and has `meanwhile` done while it stands still before `change`, or before
        the one that is its `call`th of that sort. `stops` are what else stopped_at.py takes."""
        script = self.start_cutover(direction, {"change": change, "side": "before", "call": call, "by": "SIGSTOP"}, *stops, **options)
        _, status = os.waitpid(script.pid, os.WUNTRACED)
        assert os.WIFSTOPPED(status), f"cutover.py did not come to the {change}: {script.communicate()[0]}"
        try:
            meanwhile()
        finally:
            script.send_signal(signal.SIGCONT)
        output, _ = script.communicate(timeout=GIVES_UP_AFTER)
        return Ended(script.returncode, output)

    def start_cutover(self, direction, *stops, judge=None, report=None, stop_wait=None, start_wait=None, cwd=None):
        """The script at work, started in the folder `cwd` where that is given, and with `-I`, by which it finds
        its own modules only where it looks for them itself. It runs through stopped_at.py only when something
        is to stop it or one of its limits is another."""
        command = [sys.executable, "-IB", SCRIPT]
        if stops or self.limits:
            command = [sys.executable, "-B", HERE / "stopped_at.py", SCRIPT, json.dumps({"stops": stops, "limits": self.limits})]
        command += [direction, "--hop", self.hop, "--data-dir", self.data, "--runtime-dir", self.runtime, "--installed", self.fwd]
        for wait, seconds in (("--stop-wait", stop_wait), ("--start-wait", start_wait)):
            if seconds is not None:
                command += [wait, str(seconds)]
        if direction == "forward":
            command += ["--staged", self.staged, "--converter", self.converter, "--backups", self.backups]
            if self.judged:
                command += ["--judge", judge or self.judge, "--report", report or self.report]
        env = self.env(STAND_IN_FAULTS=",".join(self.faults), STAND_IN_CONVERTER=self.converter_does)
        if self.ps_fails_at:
            env |= {"PATH": f"{self.first_on_the_path}:{env['PATH']}", "STAND_IN_PS_FAILS_AT": ",".join(map(str, self.ps_fails_at))}
        return subprocess.Popen(command, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)


class Ended:
    """How a run of cutover.py ended: its exit status, negative for a signal that killed it, and what it said."""

    def __init__(self, status, said):
        self.status, self.said = status, said


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def is_running(pid):
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False


def wait_until(holds, what):
    deadline = time.monotonic() + GIVES_UP_AFTER
    while not holds():
        assert time.monotonic() < deadline, f"waited {GIVES_UP_AFTER} s for {what}"
        time.sleep(0.02)
