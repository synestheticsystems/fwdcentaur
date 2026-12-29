"""What a run has switched so far, and its undo: by the run that fails, or by hand after one that was killed."""

import os
import subprocess
import sys
from pathlib import Path

from cutover_run.hops import HOPS
from cutover_run.machine import START_WAIT, STOP_WAIT, Machine, default_runtime_dir
from cutover_run.system import folders, locks, signals
from cutover_run.words import Failure, in_words, say


class Progress:
    """What this run has switched so far, each flag set in the same uninterrupted step as the change
    it records (see `uninterrupted`), so that the undo does exactly what is needed."""

    def __init__(self):
        self.exchanged = False  # the data folder's path names the incoming folder
        self.rested = False  # the displaced folder has its resting name
        self.installed = False  # the installed path names the binary for the incoming folder
        self.daemon = None  # the daemon this run started
        self.answered = False  # that daemon has answered, so clients may have written to it


def undo(machine, lifetime, progress, uninstall, resting_folder, incoming_folder):
    """Undoes what `progress` records, ending the daemon this run started first."""
    if progress.daemon is not None and progress.daemon.poll() is None:
        pid = progress.daemon.pid
        say(f"asked the daemon it started (pid {pid}) to end; its process has {machine.stop_wait} s, and is killed after that")
        # The daemon stops in order on this only once it listens. Before that the signal ends it at once, as the kill
        # below does: what it had not folded into the store yet then stays in a write-ahead log beside it.
        progress.daemon.terminate()
        try:
            progress.daemon.wait(machine.stop_wait)
            say(f"ended the daemon it started (pid {pid})")
        except subprocess.TimeoutExpired:
            progress.daemon.kill()
            progress.daemon.wait()
            say(f"killed the daemon it started (pid {pid}), which had not ended after {machine.stop_wait} s")
    if not progress.exchanged:
        return
    lifetime.take(30)
    # A daemon of another runtime folder does not stop the undo: that would leave in place what the run could not
    # finish, for commands to write to. It keeps its store open by whatever name, and finds its other files by the
    # one that the folder had when it began. One that began on the folder at rest has the very store that the next
    # daemon of the data folder opens, and its command line names no folder that a later run looks for.
    on_the_folder_at_rest = (
        f"it serves the folder that is put back at {machine.data}, so any command of fwd would start a second daemon on "
        "that store: end it first"
    )
    told = machine.tell_of_other_daemons({
        machine.data: f"where it began after this run had exchanged the folders it goes on serving {incoming_folder} once they are "
        f"put back, and writes each project's checkouts.json into {machine.data}; where it began before, it serves {machine.data}: "
        "end it before anything is run again",
        resting_folder: on_the_folder_at_rest,
    })
    if progress.installed:
        uninstall()
        progress.installed = False
    if progress.rested:
        os.rename(resting_folder, incoming_folder)
        progress.rested = False
    folders.swap(machine.data, incoming_folder)
    progress.exchanged = False
    say(f"undone: what this run changed at {machine.data} and {machine.installed} is put back; the incoming folder is at {incoming_folder}")
    # With no daemon too: a command registers a project by a write to the index alone.
    say(f"{incoming_folder} was in place for a time, so a command can have written to it: move it aside if its name is needed, and never remove it")
    if progress.daemon is not None:
        for log in sorted(incoming_folder.rglob("*.sqlite-wal")):
            say(f"{log} belongs with its database: the last of what the daemon wrote can be in this file alone, so the two stay together")
        say_where_its_log_is(incoming_folder)
    # Another can have begun since that look, on either folder.
    machine.tell_of_other_daemons({
        machine.data: f"where it began before the folders were put back it serves {incoming_folder}, and writes each project's "
        f"checkouts.json into {machine.data}: end it before anything is run again",
        resting_folder: on_the_folder_at_rest,
    }, besides=told)


def undo_forward_by_hand(hop, data, installed):
    """Undoes a `forward` that was killed, whose own undo failed, or that is done where `back` cannot go, for the
    steps by hand, which call it where the converted folder is seen at `data`. The commands of other sessions
    go on starting daemons there meanwhile, so this holds both locks as a run does. The first keeps the next
    daemon from starting. The second comes free once the one at work has stopped, or, of the old build, has
    given up on that folder; one of the new build that hangs keeps it until a person kills it. It goes by the
    names that stand, so where it is killed or fails it can be run again."""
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
        bootstrap.take(locks.LOCK_WAIT)
        answering = machine.answering()
        if answering is not None:
            machine.refuse_a_daemon_of_another_folder(answering)
            machine.stop_daemon(answering)
        lifetime.take(locks.LOCK_WAIT)
        machine.refuse_other_daemons((machine.data, old_rest, converted))  # the original can rest under either name
    except Exception as error:
        say(f"nothing changed: {in_words(error)}")
        sys.exit(1)
    signals.hold_signals_back()
    try:
        undo(machine, lifetime, progress, uninstall, old_rest, converted)
        machine.incoming_binary().unlink(missing_ok=True)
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


def paths_now(machine, hop):
    """Which of the names this hop's switch moves things to are taken now, a link that leads nowhere among them, since
    the next run is refused for that too, and which build is installed."""
    names = [machine.resting(path, layout) for path in (machine.data, machine.installed) for layout in (hop.old, hop.new)]
    names.append(machine.incoming_binary())
    present = [str(name) for name in names if os.path.lexists(name)]
    try:
        installed = machine.fwd("--version").strip()
    except (Failure, OSError) as error:
        installed = f"a build that does not run ({error})"
    return f"present now: {', '.join(present) or 'none of the resting names'}; {machine.installed} is {installed}"
