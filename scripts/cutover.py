#!/usr/bin/env python3
"""Moves a machine's fwd across one hop (`forward`), or back (`back`), so that no daemon of either
build serves the data folder between the old daemon's stop and the new one's start. Each hop has
two names its folders and binaries rest under, and a tool that makes the incoming data folder from
the old one, which `forward` is given (`--converter`):

  ankurah-main  f8e85d2 -> 5d8a000b       Ankurah f8e85d2's stored format into that of Ankurah
                                          main at 5d8a000b
  one-store     per-project -> one-store  every project's store into the daemon's one store
                                          (docs/DECISIONS.md, D174)
  ankurah-0.10  c8df01cc -> ankurah-0.10  Ankurah c8df01cc's stored format into that of the
                                          published Ankurah 0.10.2

The tool of ankurah-0.10 is given three things more, which `forward` takes for it: the installed
fwd, by which it checks that the old build has nothing left to migrate; the program that judges the
folder it made (`--judge`); and the folder its report goes into, which does not exist yet
(`--report`).

Other sessions keep running fwd commands throughout, and a command that finds no daemon starts
one. A command starts a daemon only while it holds the bootstrap lock in the runtime folder, and a
daemon serves only while it holds the lifetime lock there (both are flock locks on files fwd keeps
there). So this script takes the bootstrap lock before it stops the daemon and keeps it until the
next daemon answers: meanwhile every command waits 10 s for that lock and fails, starting nothing.
It takes the lifetime lock as soon as the old daemon has exited and keeps it until it starts the
next daemon itself: meanwhile no daemon of either build that uses this runtime folder can serve the
data folder. The folders are exchanged and the binary installed by renames, while both locks are held.
The locks hold off nothing that uses another runtime folder, as a command with a TMPDIR or an
FWD_RUNTIME_DIR of its own does, and neither build takes a lock in the data folder. So the script also
looks among the processes of the machine for another daemon of the data folder: before it stops the
daemon, once it has the lifetime lock and right before it exchanges the folders, and it goes no further
where it finds one. After the new daemon answers it only says that it found one.

forward:
   0. check that every program runs and that every name this run needs is free, and print each
      binary's SHA-256, which tells the two builds apart whatever they are named afterwards; then
      confirm that the daemon answering through the runtime folder serves the data folder (its
      command line names it) and that no other daemon does, and print the projects it hosts and each
      one's counts. Keep what is printed here: a switch that has to be finished or undone by hand goes
      by it
   1. take the bootstrap lock (no command can start a daemon from here on)
   2. ask the daemon to stop, and wait until its process is gone, whatever `fwd daemon stop` says of
      it, and asking again where that ended with an error: for --stop-wait seconds at most, after
      which nothing is switched. This script never signals a daemon that it did not start
   3. take the lifetime lock (no daemon of this runtime folder can serve the data folder from here
      on), and look again for one of another
   4. back up the data folder with the installed fwd (`fwd admin backup`), the safety copy
   5. make the incoming folder <data>.<new> from the folder as it is on disk now, with the hop's
      tool, then check that no file other than the stores changed meanwhile (a command can write
      the project index or the anchors' cache without a daemon); if one did, stop with nothing
      switched
   6. look once more for a daemon of another runtime folder, and exchange the folders in one rename;
      the old one then rests as <data>.<old>
   7. install the staged fwd by a rename; the old binary rests as <installed>.<old>
   8. release the lifetime lock and start the new daemon; commands reach it once it answers, for which
      it has --start-wait seconds
   9. check that it hosts every project the old one did, none with an error, and that it reads no
      fewer tasks and decisions in any of them. Sessions could still write between the first count and
      the stop, and they end relations and register projects as they work: fewer relations and a
      project more are said, in a line that begins `to read`, and fail nothing. That checks the daemon
      and not the store: whether every record was carried is for the hop's tool to say
  10. release the bootstrap lock

back: the same steps with the resting folder and binary, without the backup and the tool; the
incoming folder then rests as <data>.<new>. What was written after the cutover is only there, so in
step 9 a project that is missing and a lower count of any kind are lines to read too.

A failure, SIGINT, SIGTERM or SIGHUP up to step 8 undoes whatever was switched and ends the daemon
this script started, so the next command starts the previous build's daemon on the previous folder.
That daemon has --stop-wait seconds to end too, and is killed after that. A command can have reached
that daemon before this script did, so the folder it served can hold a write that is nowhere else:
it is moved aside when its name is needed, and never removed. A signal while the hop's tool works is
passed on to the tool, and this script waits until the tool has cleaned up and ended, however long
that takes; another signal kills the tool.
Every call of fwd has a limit, since a command that hangs would else hold the locks for good. One that
only reads is made again when it gives no answer, three times in all; one that can write is not.
Once the new daemon has answered, clients may have written to it, so a failure in step 9 is
reported and the new pair is left in place; going back is the person's decision, and the command for
it is printed.
Run one hop at a time, and go back across the later hop before the earlier one.
A SIGKILL runs no undo: what it leaves at the step it cut off is finished or undone by hand. What
that is at each step of `forward` and of `back`, and the commands that finish or undo it, are read
for ankurah-0.10 in cutover-ankurah-0.10-by-hand.md beside this file, and for the two hops before it
in fwd's source at commit bf9443ec: crates/fwd-store-convert/README.md, "Switching a machine over".
"""

import argparse
import ctypes
import fcntl
import hashlib
import json
import os
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class Hop:
    """What one hop has of its own, so that no step asks which hop it is."""

    name: str  # what --hop calls it
    old: str  # the name the old layout's folder and binary rest under
    new: str  # the name the new layout's folder and binary rest under
    by_hand: str  # where a person reads how to finish or undo a switch that this script could not
    judged: bool = False  # its tool has the folder it made judged: it takes --old-fwd, --judge and --report too

    def finishing_by_hand(self):
        return f"{self.by_hand}; in this hop the old folder and binary rest under the name {self.old}, the new ones under {self.new}"

    def looking_first(self, met):
        """A name that is taken or missing before a run is most often what an earlier run left, and until
        a person has looked no name tells which folder is the original."""
        return (
            f"{met}. A run that was cut off, or that ended after the switch, can have left the names so, and any of these folders "
            f"can be the original data: move nothing before you have looked into each; {self.finishing_by_hand()}"
        )


# The steps of the two hops of November 2026 are in no later tree. Their first row removes by a glob
# that also matches the original folder, in the state a kill between two renames leaves.
NOVEMBERS_STEPS = (
    "read how in fwd's source at commit bf9443ec, crates/fwd-store-convert/README.md, \"Switching a machine over\", and "
    "before any `rm` there see which folder holds the original, whatever its name"
)
SCRIPT = Path(__file__).resolve()
HOPS = {
    hop.name: hop
    for hop in (
        Hop("ankurah-main", "f8e85d2", "5d8a000b", NOVEMBERS_STEPS),
        Hop("one-store", "per-project", "one-store", NOVEMBERS_STEPS),
        Hop(
            "ankurah-0.10", "c8df01cc", "ankurah-0.10", f"read how in {SCRIPT.with_name('cutover-ankurah-0.10-by-hand.md')}",
            judged=True,
        ),
    )
}
RENAME_SWAP = 0x2  # renamex_np(2): exchange the two paths in one step
LOCK_WAIT = 60  # seconds to wait for a launcher to let go of the bootstrap lock
STOP_WAIT = 300  # seconds the daemon it stops has until its process is gone, unless --stop-wait says otherwise
ASK_AGAIN = 5  # seconds between two of its `fwd daemon stop`, where the first ended with an error
LAST_WORDS = 5  # seconds `fwd daemon stop` has to end after the daemon, before it is killed
START_WAIT = 120  # seconds the daemon it starts has to open every project and answer, unless --start-wait says otherwise
READ_LIMIT = 300  # seconds a call that only reads has to answer, which `fwd graph --all` can need on a large project
READ_TRIES = 3
BACKUP_LIMIT = 1800  # seconds `fwd admin backup` has to copy the stores and check the copies
ROOT = "/"  # where every call of fwd runs, which looks up the project of its folder and fails where it cannot
STOPPING = {signal.SIGINT, signal.SIGTERM, signal.SIGHUP}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("direction", choices=["forward", "back"])
    parser.add_argument("--hop", choices=sorted(HOPS), required=True)
    parser.add_argument("--data-dir", type=Path, default=default_data_dir())
    parser.add_argument("--runtime-dir", type=Path, default=default_runtime_dir())
    parser.add_argument("--installed", type=Path, default=Path.home() / ".cargo/bin/fwd", help="the fwd other sessions run")
    parser.add_argument(
        "--stop-wait", type=int, default=STOP_WAIT, metavar="SECONDS",
        help="how long a daemon has to end once it is asked to stop (default: %(default)s)",
    )
    parser.add_argument(
        "--start-wait", type=int, default=START_WAIT, metavar="SECONDS",
        help="how long the daemon it starts has to open every project and answer (default: %(default)s)",
    )
    parser.add_argument("--staged", type=Path, help="forward: the fwd built for the new layout, to install")
    parser.add_argument("--converter", type=Path, help="forward: the hop's tool, run as `<tool> --from <data folder> --to <incoming folder>`")
    parser.add_argument("--judge", type=Path, help="forward: the program by which the hop's tool has the folder it made judged")
    parser.add_argument("--report", type=Path, help="forward: the folder the hop's tool makes for its report")
    parser.add_argument("--backups", type=Path, help="forward: the folder `fwd admin backup` writes into")
    args = parser.parse_args()
    hop = HOPS[args.hop]
    machine = Machine(args.data_dir.absolute(), args.runtime_dir.absolute(), args.installed.absolute(), args.stop_wait, args.start_wait)
    if args.direction == "forward":
        if not (args.staged and args.converter and args.backups):
            parser.error("forward needs --staged, --converter and --backups")
        if any((given is not None) != hop.judged for given in (args.judge, args.report)):
            parser.error(f"the tool of {args.hop} {'needs' if hop.judged else 'takes neither'} --judge {'and' if hop.judged else 'nor'} --report")
    try:
        if args.direction == "forward":
            forward(
                machine, hop, args.staged.absolute(), args.converter.absolute(), args.backups.absolute(),
                judge=args.judge and args.judge.absolute(), report=args.report and args.report.absolute(),
            )
        else:
            back(machine, hop)
    except Exception as error:  # of step 0: `switch` ends those of every later step itself
        raise SystemExit(f"{in_words(error)}; nothing was changed, and the daemon was not stopped") from None


def default_data_dir():
    return Path(os.environ.get("FWD_DATA_DIR") or Path.home() / "Library/Application Support/fwd")


def default_runtime_dir():
    return Path(os.environ.get("FWD_RUNTIME_DIR") or Path(tempfile.gettempdir()) / f"fwd-{os.getuid()}")


class Failure(Exception):
    pass


class NoAnswer(Failure):
    """A program did not end well in the time it had. What it printed is no answer then: a command of
    fwd can hang as it ends, after it printed, with its work half done."""


class NoDaemon(Failure):
    """`fwd daemon status` gave no daemon's status. The words are its own: that none answers, or what else
    it met."""


class Machine:
    """The data folder, the runtime folder and the installed binary this run switches over."""

    def __init__(self, data, runtime, installed, stop_wait, start_wait):
        self.data, self.runtime, self.installed = data, runtime, installed
        self.stop_wait, self.start_wait = stop_wait, start_wait
        self.env = {k: v for k, v in os.environ.items() if k not in ("FWD_PROJECT", "FWD_AS", "FWD_SCOPE")}
        self.env.update(FWD_DATA_DIR=str(data), FWD_RUNTIME_DIR=str(runtime))

    def resting(self, path, pin):
        return path.with_name(f"{path.name}.{pin}")

    def locks(self):
        """The one that a launcher holds and the one that a daemon does, neither taken yet."""
        return Lock(self.runtime / "daemon.bootstrap.lock", "bootstrap"), Lock(self.runtime / "daemon.lock", "lifetime")

    def fwd(self, *args, limit=None):
        """What the installed fwd prints. It has READ_LIMIT seconds where `limit` gives no other."""
        done = run([str(self.installed), *args], limit or READ_LIMIT, env=self.env)
        if done.returncode != 0:
            raise NoAnswer(f"`fwd {' '.join(args)}` failed: {first_line(done.stderr)}")
        return done.stdout

    def status(self, limit=None):
        """The answering daemon's status (pid and hosted projects); starts nothing."""
        done = run([str(self.installed), "daemon", "status"], limit or READ_LIMIT, env=self.env)
        if done.returncode != 0 or not done.stdout.startswith("{"):
            raise NoDaemon(first_line(done.stderr) or first_line(done.stdout) or f"`fwd daemon status` ended with status {done.returncode}")
        return json.loads(done.stdout)

    def is_served_by(self, command):
        """Whether a process with this command line is a daemon of the data folder, whatever its runtime
        folder. Its line ends with the folder: that of another folder can begin with the same path, such
        as the copy on which a hop's tool runs a daemon."""
        return " daemon serve " in command and command.endswith(f" --data-dir {self.data}")

    def other_daemons(self, own=None):
        """What there is to say of the daemons of the data folder beside `own`, the one of this runtime
        folder; None where there is no other."""
        others = sorted(pid for pid, command in processes().items() if pid != own and self.is_served_by(command))
        if not others:
            return None
        return (
            f"{self.data} is served through another runtime folder than {self.runtime} (pid {', '.join(map(str, others))}), "
            "by a daemon that the locks of this one do not hold off"
        )

    def refuse_other_daemons(self, own=None):
        others = self.other_daemons(own)
        if others:
            raise Failure(f"{others}: end it, wait until `ps` lists it no more, and run this again")

    def counts(self, projects):
        """Per project: tasks, closed ones among them, relations and decisions, as the answering
        daemon reads them."""
        counts = {}
        for project in sorted(projects):
            graph = json.loads(answer_to(lambda: self.fwd("--project", project, "graph", "--all")))
            decisions = json.loads(answer_to(lambda: self.fwd("--project", project, "decision", "list")))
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
            if came_true(lambda: not exists(pid), min(ASK_AGAIN, deadline - time.monotonic())) or time.monotonic() >= deadline:
                break
            say(f"asking the daemon to stop again, since the last `fwd daemon stop` ended with status {status}: {words}")
        ended = came_true(lambda: not exists(pid), deadline - time.monotonic())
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
                [str(self.installed), "daemon", "stop"], cwd=ROOT, env=self.env, stdin=subprocess.DEVNULL, stdout=printed,
                stderr=subprocess.STDOUT, preexec_fn=unblock_stopping_signals,
            )
            try:
                came_true(lambda: asking.poll() is not None or not exists(pid), deadline - time.monotonic())
                came_true(lambda: asking.poll() is not None, LAST_WORDS)
                status = asking.poll()
            finally:
                if asking.poll() is None:
                    asking.kill()
                    asking.wait()
            printed.seek(0)
            return status, first_line(printed.read().decode(errors="replace")) or "it said nothing"

    def start_daemon(self):
        """Starts `fwd daemon serve` as a launcher does (crates/fwd-core/src/daemon.rs,
        spawn_daemon): its own session, its output appended to the folder's daemon.log."""
        with open(self.data / "daemon.log", "ab") as log:
            return subprocess.Popen(
                [str(self.installed), "daemon", "serve", "--runtime-dir", str(self.runtime), "--data-dir", str(self.data)],
                cwd=ROOT, env=self.env, stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True, close_fds=True,
                preexec_fn=unblock_stopping_signals,
            )

    def await_answer(self, progress):
        """The status of the daemon `progress` records once it answers, recorded as answered in the
        same uninterrupted step that recognises the answer; a failure when it exits or does not
        answer in time."""
        daemon = progress.daemon
        limit = self.start_wait / READ_TRIES  # so that a call that hangs does not take all the time there is
        deadline = time.monotonic() + self.start_wait
        while time.monotonic() < deadline:
            if daemon.poll() is not None:
                raise Failure(f"the daemon it started exited with status {daemon.returncode}")
            try:
                with uninterrupted():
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


class Lock:
    """An flock lock on one of the files fwd's daemon and launchers lock (crates/fwd-core,
    `Paths::bootstrap_lock` and `Paths::lifetime_lock`). The descriptor is not inherited, so no
    process this script starts holds it. Taking a lock this object holds already does nothing: a
    second descriptor's flock would conflict with the first, even in this process."""

    def __init__(self, path, name):
        self.path, self.name = path, name
        self.fd = None

    def take(self, wait):
        if self.fd is not None:
            return
        fd = os.open(self.path, os.O_RDWR | os.O_CREAT, 0o644)
        deadline = time.monotonic() + wait
        while True:
            try:
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                self.fd = fd
                say(f"holding the {self.name} lock")
                return
            except BlockingIOError:
                if time.monotonic() >= deadline:
                    os.close(fd)
                    raise Failure(f"the {self.name} lock at {self.path} is held by another process")
                time.sleep(0.1)

    def release(self):
        if self.fd is not None:
            fcntl.flock(self.fd, fcntl.LOCK_UN)
            os.close(self.fd)
            self.fd = None
            say(f"released the {self.name} lock")


class Progress:
    """What this run has switched so far, each flag set in the same uninterrupted step as the change
    it records (see `uninterrupted`), so that the undo does exactly what is needed."""

    def __init__(self):
        self.exchanged = False  # the data folder's path names the incoming folder
        self.rested = False  # the displaced folder has its resting name
        self.installed = False  # the installed path names the binary for the incoming folder
        self.daemon = None  # the daemon this run started
        self.answered = False  # that daemon has answered, so clients may have written to it


@contextmanager
def uninterrupted():
    """Holds SIGINT, SIGTERM and SIGHUP back while one change and the flag that records it are
    made; they are delivered, and raise, right after."""
    signal.pthread_sigmask(signal.SIG_BLOCK, STOPPING)
    try:
        yield
    finally:
        signal.pthread_sigmask(signal.SIG_UNBLOCK, STOPPING)


def hold_signals_back():
    """From here to the end of the run, so that a signal neither cuts short what is left to do nor has a
    run that is done end as one that changed nothing."""
    signal.pthread_sigmask(signal.SIG_BLOCK, STOPPING)


def stop_by_signal(signum, _frame):
    """Ends the run at the first signal. The next ones do nothing, one that came together with the
    first among them: raised in turn, it would cut short the undo that the first set off."""
    for stopping in STOPPING:
        signal.signal(stopping, signal.SIG_IGN)
    raise Failure(f"received {signal.Signals(signum).name}")


def take_received_signals():
    """The names of the stopping signals that came while they are held back, or None, taken so that
    they are not delivered later. Those that came together count as one request to stop: a terminal
    that closes can send several."""
    received = [signal.Signals(signal.sigwait({pending})).name for pending in signal.sigpending() & STOPPING]
    return " and ".join(sorted(received)) or None


def forward(machine, hop, staged, converter, backups, judge, report):
    converted, old_rest = machine.resting(machine.data, hop.new), machine.resting(machine.data, hop.old)
    old_binary = machine.resting(machine.installed, hop.old)
    for path in (converted, old_rest, old_binary):
        if path.exists():
            raise SystemExit(hop.looking_first(f"{path} exists already"))
    if report is not None:
        # The hop's tool refuses such a folder too, and by then the daemon is stopped.
        if os.path.lexists(report):
            raise SystemExit(f"{report} exists already; name a folder for the report that does not")
        if not report.parent.is_dir():
            raise SystemExit(f"{report.parent} is no folder, so the report cannot be made in it; name another for the report")
        if any(report.resolve().is_relative_to(folder.resolve()) for folder in (machine.data, converted, old_rest)):
            raise SystemExit(f"{report} lies in a folder that this run reads or moves; name another for the report")
    given = [binary for binary in (staged, converter, judge) if binary is not None]
    for binary in given:
        if not runs(binary):
            raise SystemExit(f"{binary} does not run")
    for binary in (machine.installed, *given):
        say(f"SHA-256 {sha256(binary)}  {binary}")

    def install(progress):
        incoming = machine.installed.with_name(f"{machine.installed.name}.incoming")
        try:
            shutil.copy2(staged, incoming)
            os.link(machine.installed, old_binary)
            with uninterrupted():
                os.replace(incoming, machine.installed)
                progress.installed = True
        except BaseException:
            for leftover in (incoming, old_binary):
                if leftover.exists() and not progress.installed:
                    leftover.unlink()
            raise

    switch(
        machine,
        hop,
        back_up=lambda: back_up(machine, backups),
        make_incoming=lambda: convert(machine, hop, converter, converted, judge, report),
        install=install,
        uninstall=lambda: os.replace(old_binary, machine.installed),
        resting_folder=old_rest,
        incoming_folder=converted,
        check=lambda status, projects, before: check_new_daemon(machine, status, projects, before, report),
        in_place="the new pair",
        what_next=f"going back is your decision: {the_way_back(machine, hop)}",
    )


def the_way_back(machine, hop):
    """The command that goes back over this run's switch, whole, for a person to paste."""
    folders = ["--data-dir", machine.data, "--runtime-dir", machine.runtime, "--installed", machine.installed]
    return shlex.join(map(str, ["python3", SCRIPT, "back", "--hop", hop.name, *folders]))


def back(machine, hop):
    old_rest, converted = machine.resting(machine.data, hop.old), machine.resting(machine.data, hop.new)
    old_binary, new_binary = machine.resting(machine.installed, hop.old), machine.resting(machine.installed, hop.new)
    for path in (old_rest, old_binary):
        if not path.exists():
            raise SystemExit(hop.looking_first(f"{path} is missing, so there is nothing to go back to by that name"))
    for path in (converted, new_binary):
        if path.exists():
            raise SystemExit(hop.looking_first(f"{path} exists already"))

    def install(progress):
        try:
            os.link(machine.installed, new_binary)
            with uninterrupted():
                os.replace(old_binary, machine.installed)
                progress.installed = True
        except BaseException:
            if not progress.installed:
                new_binary.unlink(missing_ok=True)
            raise

    def uninstall():
        os.link(machine.installed, old_binary)
        os.replace(new_binary, machine.installed)

    switch(
        machine,
        hop,
        back_up=lambda: None,
        make_incoming=lambda: None,
        install=install,
        uninstall=uninstall,
        resting_folder=converted,
        incoming_folder=old_rest,
        check=lambda status, projects, before: check_previous_daemon(machine, status, projects, before, converted),
        in_place="the previous pair",
        what_next=f"to go forward again, {hop.by_hand}",
    )


def back_up(machine, backups):
    say(f"backing up {machine.data} into {backups}")
    machine.fwd("admin", "backup", "--to", str(backups), "--keep", "100000", limit=BACKUP_LIMIT)


def convert(machine, hop, converter, converted, judge, report):
    say(f"converting {machine.data} into {converted}")
    command = [str(converter), "--from", str(machine.data), "--to", str(converted)]
    if hop.judged:
        command += ["--old-fwd", str(machine.installed), "--judge", str(judge), "--report", str(report)]
    status, errors = run_tool(command, hop)
    if status != 0:
        raise Failure(f"the conversion failed: {errors.strip() or 'a store was refused'}")
    for line in errors.splitlines():
        say(f"the hop's tool said on its error stream: {line}")


def run_tool(command, hop):
    """Runs the hop's tool to its end, prints its output, and gives back its status and its errors.

    A signal must not kill the tool outright, as it does the other programs this script runs: the
    tool can have a copy of the database, with a daemon on it, that nothing else removes. So the tool
    runs in a session of its own, where a Ctrl-C or a closed terminal reaches this script alone, and
    this script asks it to end and waits. It prints to files and not to pipes, so that it goes on
    undisturbed when this script is killed, and so that a program it leaves running cannot keep this
    script waiting."""
    with uninterrupted(), tempfile.TemporaryFile() as output, tempfile.TemporaryFile() as errors:
        tool = subprocess.Popen(
            command, stdin=subprocess.DEVNULL, stdout=output, stderr=errors, start_new_session=True,
            preexec_fn=unblock_stopping_signals,
        )
        stopped = None
        while tool.poll() is None:
            received = take_received_signals()
            if received and stopped is None:
                stopped = f"received {received}"
                tool.terminate()
                say(f"{stopped}: asked the hop's tool (pid {tool.pid}) to end, and waiting until it has cleaned up; another signal kills it")
            elif received:
                os.killpg(tool.pid, signal.SIGKILL)
                tool.wait()
                stopped += (
                    f" and then {received}, which killed the hop's tool: beside the data folder it can have left what it was "
                    f"making and a copy of the data folder, and at work a daemon on that copy and the judge; to end and "
                    f"remove them, {hop.finishing_by_hand()}"
                )
            time.sleep(0.1)
        output.seek(0)
        for line in output.read().decode(errors="replace").splitlines():
            say(line)
        if stopped is not None:
            raise Failure(stopped)
        errors.seek(0)
        return tool.returncode, errors.read().decode(errors="replace")


def switch(machine, hop, back_up, make_incoming, install, uninstall, resting_folder, incoming_folder, check, in_place, what_next):
    """Steps 0 to 10 for either direction: `make_incoming` makes `incoming_folder` from the data
    folder, which then rests as `resting_folder` while `incoming_folder` takes its place, and
    `install` puts the binary for it in place. `check` holds the daemon that serves it then to what the
    one before it hosted and read; where it fails, `in_place` says which pair stays, and `what_next` what
    a person can do."""
    try:
        status = answer_to(machine.status)
    except NoDaemon as error:
        raise SystemExit(
            f"no daemon answers through {machine.runtime} ({error}): run any fwd command to start it, so that this script can "
            "confirm which folders it serves (or pass --runtime-dir)"
        ) from None
    serving = processes().get(status["pid"], "no process has that id")
    if not machine.is_served_by(serving):
        raise SystemExit(f"the daemon (pid {status['pid']}) that answers through {machine.runtime} does not name --data-dir {machine.data}: {serving}")
    machine.refuse_other_daemons(own=status["pid"])
    projects = {project["id"] for project in status.get("projects", [])}
    before = machine.counts(projects)
    for project, counts in before.items():
        say(f"  {project}: tasks, relations, decisions {counts}")

    bootstrap, lifetime = machine.locks()
    progress = Progress()
    for stopping in STOPPING:
        signal.signal(stopping, stop_by_signal)
    try:
        bootstrap.take(LOCK_WAIT)
        machine.stop_daemon(status["pid"])
        lifetime.take(0)
        machine.refuse_other_daemons()
        back_up()
        snapshot = files_beside_stores(machine.data)
        make_incoming()
        now = files_beside_stores(machine.data)
        changed = sorted(str(path) for path in set(snapshot) | set(now) if snapshot.get(path) != now.get(path))
        if changed:
            raise Failure(f"these files changed during the conversion, so nothing is switched; run it again: {', '.join(changed)}")
        machine.refuse_other_daemons()
        with uninterrupted():
            swap(machine.data, incoming_folder)
            progress.exchanged = True
        with uninterrupted():
            os.rename(incoming_folder, resting_folder)
            progress.rested = True
        say(f"{machine.data} is now the incoming folder; the previous one rests as {resting_folder}")
        install(progress)
        version = answer_to(lambda: machine.fwd("--version")).strip()
        say(f"installed {machine.installed} ({version})")
        lifetime.release()
        with uninterrupted():
            progress.daemon = machine.start_daemon()
        status = machine.await_answer(progress)
        say(f"the daemon it started (pid {status['pid']}) answers")
        others = machine.other_daemons(own=status["pid"])
        if others:
            say(f"to read: {others}; end it, so that every command reaches one daemon")
        check(status, projects, before)
        hold_signals_back()
    except Exception as error:  # an answer of the new build that this script cannot read among them
        # A signal must not cut short what follows, whatever this error came of. One that comes in
        # between raises here, and the next ones do nothing (`stop_by_signal`).
        try:
            hold_signals_back()
        except Failure:
            hold_signals_back()
        if progress.answered:
            # Clients may have written to the new daemon since it answered: undoing now would
            # strand those writes in the resting folder. So the failure is reported, not undone.
            say(f"FAILED AFTER THE SWITCH: {in_words(error)}")
            say(f"{in_place} is in place and serving: {machine.data} with {machine.installed}; clients may already have written to it")
            say(what_next)
            bootstrap.release()
            sys.exit(1)
        say(f"FAILED: {in_words(error)}")
        try:
            undo(machine, lifetime, progress, uninstall, resting_folder, incoming_folder)
        except Exception as undo_error:
            say(f"THE UNDO FAILED: {in_words(undo_error)}")
            if progress.daemon is not None and progress.exchanged:
                say_where_its_log_is(machine.data)
            say(f"{paths_now(machine, hop)}; finish or undo the switch by hand: {hop.finishing_by_hand()}")
            lifetime.release()
            bootstrap.release()
            sys.exit(2)
        lifetime.release()
        bootstrap.release()
        say("nothing is switched over; a fwd command that finds no daemon starts that of the installed build on the data folder")
        sys.exit(1)
    bootstrap.release()
    say("done")


def check_new_daemon(machine, status, projects, before, report):
    """Holds the daemon of the new folder to the `projects` that the old one hosted and to what it read of
    them, `before`. Sessions could write between that count and the stop, so what they do every day is a line
    to read here, and what they hardly ever do is a failure."""
    hosted = hosted_projects(status)
    if projects - hosted:
        raise Failure(
            f"the daemon it started hosts {len(hosted)} projects, the previous one {len(projects)}: missing {sorted(projects - hosted)}. "
            f"Sessions could still write when the first were counted: {machine.data / 'projects.toml'} is what it goes by"
        )
    say(f"it hosts the {len(projects)} projects of the previous one, none with an error")
    for project in sorted(hosted - projects):
        to_read(f"it hosts one project more, {project}, which entered projects.toml meanwhile")
    judged = "; the judge passed every relation before the folders were exchanged" if report else ""
    at_the_stop = f". {report / 'counts.tsv'} has both numbers as the old daemon left them, and a number below those is a fault" if report else ""
    shrank = []
    for project, then, now in count_again(machine, hosted, before):
        (tasks, relations, decisions), (had_tasks, had_relations, had_decisions) = now, then
        if relations < had_relations:
            to_read(
                f"fewer relations than before the stop in {project}, {relations} against {had_relations}. A session that checks a "
                f"step, unlinks or edits a comment meanwhile does that{judged}"
            )
        if tasks < had_tasks or decisions < had_decisions:
            shrank.append(project)
    if shrank:
        raise Failure(
            f"counts shrank in {', '.join(shrank)}: fewer tasks or decisions than before the stop. Sessions could still write when the "
            "first were counted, but only `fwd task move` makes a project's tasks fewer, and no command its decisions: look for the "
            f"task in another project's line{at_the_stop}"
        )


def check_previous_daemon(machine, status, projects, before, left):
    """Has the daemon of the folder that rested since the cutover answer for each project. That it hosts fewer
    projects and reads fewer records than the one before it is what going back means: the rest is in `left`,
    the folder that it left."""
    hosted = hosted_projects(status)
    say(f"it hosts {len(hosted)} projects, none with an error")
    fewer = [project for project, then, now in count_again(machine, hosted, before) if any(n < t for n, t in zip(now, then))]
    if projects - hosted:
        to_read(f"it does not host {', '.join(sorted(projects - hosted))}, which the daemon before it did")
    if fewer:
        to_read(f"fewer records than the daemon before it read, in {', '.join(fewer)}")
    say(f"what was written since the cutover is only in {left}")


def hosted_projects(status):
    """The projects that the daemon it started hosts, each of which it could open."""
    failed = [project["error"] for project in status.get("projects", []) if project.get("error")]
    if failed:
        raise Failure(f"the daemon it started could not open {len(failed)} project(s): {'; '.join(failed)}")
    return {project["id"] for project in status.get("projects", [])}


def count_again(machine, hosted, before):
    """Counts what the daemon it started reads, and says it; for each project that was counted `before`, both
    counts."""
    after = machine.counts(hosted)
    for project, now in after.items():
        then = before.get(project)
        said_before = f" (before the stop: {then})" if then not in (now, None) else ""
        say(f"  {project}: tasks, relations, decisions {now}{said_before}")
    return [(project, before[project], now) for project, now in after.items() if project in before]


def to_read(what):
    """Says what a person looks at after a run that ended well."""
    say(f"to read, and no fault by itself: {what}")


def undo(machine, lifetime, progress, uninstall, resting_folder, incoming_folder):
    """Undoes what `progress` records, ending the daemon this run started first."""
    if progress.daemon is not None and progress.daemon.poll() is None:
        pid = progress.daemon.pid
        say(f"asked the daemon it started (pid {pid}) to end; its process has {machine.stop_wait} s, and is killed after that")
        progress.daemon.terminate()
        try:
            progress.daemon.wait(machine.stop_wait)
            say(f"ended the daemon it started (pid {pid})")
        except subprocess.TimeoutExpired:
            # What it had not folded into the store yet stays in a write-ahead log beside it.
            progress.daemon.kill()
            progress.daemon.wait()
            say(f"killed the daemon it started (pid {pid}), which had not ended after {machine.stop_wait} s")
    if not progress.exchanged:
        return
    lifetime.take(30)
    if progress.installed:
        uninstall()
        progress.installed = False
    if progress.rested:
        os.rename(resting_folder, incoming_folder)
        progress.rested = False
    swap(machine.data, incoming_folder)
    progress.exchanged = False
    say(f"undone: {machine.data} and {machine.installed} are as they were; the folder that was to replace it is at {incoming_folder}")
    if progress.daemon is not None:
        say(f"a daemon was started on {incoming_folder}, so a command can have written to it: move it aside if its name is needed, and never remove it")
        say_where_its_log_is(incoming_folder)


def undo_forward_by_hand(hop, data, installed):
    """Undoes a `forward` that was killed, or whose own undo failed, for the steps by hand, which call it
    where the converted folder is seen at `data`. The commands of other sessions go on starting daemons
    there meanwhile, and one of the old build tries for some time to open that folder. So this holds both
    locks as a run does: the first keeps the next daemon from starting, and the second comes free once the
    one at work has stopped or given up. It goes by the names that stand, so where it is killed or fails
    it can be run again."""
    hop = HOPS[hop]
    machine = Machine(Path(data), default_runtime_dir(), Path(installed), STOP_WAIT, START_WAIT)
    old_rest, converted = machine.resting(machine.data, hop.old), machine.resting(machine.data, hop.new)
    old_binary = machine.resting(machine.installed, hop.old)
    progress = Progress()
    progress.exchanged, progress.rested, progress.installed = True, old_rest.exists(), old_binary.exists()

    def uninstall():
        os.replace(old_binary, machine.installed)
        old_binary.unlink(missing_ok=True)  # which is still there where both names were links to one file

    bootstrap, lifetime = machine.locks()
    try:
        bootstrap.take(LOCK_WAIT)
        try:
            answering = answer_to(machine.status)["pid"]
        except NoDaemon:
            answering = None
        if answering is not None:
            machine.stop_daemon(answering)
        lifetime.take(LOCK_WAIT)
        machine.refuse_other_daemons()
    except Exception as error:
        say(f"nothing changed: {in_words(error)}")
        sys.exit(1)
    hold_signals_back()
    try:
        undo(machine, lifetime, progress, uninstall, old_rest, converted)
        machine.installed.with_name(f"{machine.installed.name}.incoming").unlink(missing_ok=True)
    except Exception as error:
        say(f"THE UNDO FAILED: {in_words(error)}")
        say(f"{paths_now(machine, hop)}; what it has done it does not do twice, so it can be run again")
        sys.exit(2)
    lifetime.release()
    bootstrap.release()


def say_where_its_log_is(folder):
    """The folder that a daemon served has its log. The undo moves it, and the folder that takes its place
    can have a `daemon.log` of an earlier daemon."""
    say(f"what the daemon it started printed is at the end of {folder / 'daemon.log'}")


def swap(a, b):
    """Exchanges two folders in one step, so the data folder's path never names nothing (a command
    would create an empty data folder there)."""
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.renamex_np(os.fsencode(a), os.fsencode(b), RENAME_SWAP) != 0:
        errno = ctypes.get_errno()
        raise OSError(errno, f"exchanging {a} and {b}: {os.strerror(errno)}")


def files_beside_stores(folder):
    """Every file in the data folder but the stores, which only a daemon writes, by its SHA-256:
    each project's own store in the per-project layout, else the one store, by the name each format
    gives it."""

    def store(path):
        relative = path.relative_to(folder)
        one_store = relative in (Path("store.sqlite"), Path("store-0.10.sqlite"))
        return one_store or (path.name == "project.sqlite" and path.parent.parent == folder / "projects")

    return {
        path.relative_to(folder): sha256(path)
        for path in sorted(folder.rglob("*"))
        if path.is_file() and not store(path)
    }


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def paths_now(machine, hop):
    """Which of the names this hop's switch moves things to exist now, and which build is installed."""
    names = [machine.resting(path, layout) for path in (machine.data, machine.installed) for layout in (hop.old, hop.new)]
    names.append(machine.installed.with_name(f"{machine.installed.name}.incoming"))
    present = [str(name) for name in names if name.exists()]
    try:
        installed = machine.fwd("--version").strip()
    except (Failure, OSError) as error:
        installed = f"a build that does not run ({error})"
    return f"present now: {', '.join(present) or 'none of the resting names'}; {machine.installed} is {installed}"


def in_words(error):
    """What an error says to a person. One that Python raises where an answer is not what this script
    reads, such as a key that is missing, is told with its sort: its own words can be that key alone."""
    return str(error) if isinstance(error, (Failure, OSError)) else f"{type(error).__name__}: {error}"


def runs(binary):
    try:
        return answer_to(lambda: run([str(binary), "--version"], READ_LIMIT)).returncode == 0
    except (NoAnswer, OSError):
        return False


def answer_to(read):
    """What `read` gives, a call that changes nothing and so is made again where it gave no answer,
    READ_TRIES times in all."""
    for made in range(1, READ_TRIES + 1):
        try:
            return read()
        except NoAnswer as error:
            say(f"{error} (try {made} of {READ_TRIES})")
            failure = error
    raise failure


def run(args, limit, **kwargs):
    """Runs a program to its end, which it has `limit` seconds to come to."""
    try:
        return subprocess.run(args, cwd=ROOT, capture_output=True, text=True, timeout=limit, preexec_fn=unblock_stopping_signals, **kwargs)
    except subprocess.TimeoutExpired:
        raise NoAnswer(f"`{' '.join(args)}` had not ended after {limit:g} s, and was killed") from None


def processes():
    """The command line of every process on this machine, by its process id. `ps` writes a line break
    inside one as an escape, so each has one line."""
    listing = ["ps", "-axww", "-o", "pid=,command="]
    listed = answer_to(lambda: run(listing, READ_LIMIT, errors="replace"))
    if listed.returncode != 0:
        raise Failure(f"`{' '.join(listing)}` failed: {first_line(listed.stderr)}")
    return {int(pid): command for pid, command in re.findall(r"^ *(\d+) (.*)$", listed.stdout, re.MULTILINE)}


def came_true(holds, seconds):
    """Waits until `holds` does, for `seconds` at most; whether it did."""
    deadline = time.monotonic() + seconds
    while not holds():
        if time.monotonic() >= deadline:
            return False
        time.sleep(0.1)
    return True


def exists(pid):
    """Whether a process of this person's has the id: one of another's took it over from one that ended."""
    try:
        os.kill(pid, 0)
        return True
    except (ProcessLookupError, PermissionError):
        return False


def unblock_stopping_signals():
    """Runs in each child before it executes. A child inherits the signals this script holds back
    at that moment, and keeps them held back for its whole life: the daemon it starts would then
    ignore a plain `kill`, and its own shutdown on SIGTERM would never run."""
    signal.pthread_sigmask(signal.SIG_UNBLOCK, STOPPING)


def first_line(text):
    return next((line for line in text.splitlines() if line.strip()), "")


def say(line):
    """Prints a line of progress, and never raises: an output that closed or filled must not stop
    the undo."""
    now = time.time()
    try:
        print(f"[{time.strftime('%H:%M:%S', time.localtime(now))}.{int(now % 1 * 1000):03d}] {line}", flush=True)
    except (OSError, ValueError):
        pass


if __name__ == "__main__":
    main()
