"""The switch itself: the steps that both directions have, in their order, and its end where one fails."""

import os
import signal
import sys

from cutover_run.machine import NoDaemon, files_beside_stores, is_a_daemon_of
from cutover_run.steps.undo import Progress, paths_now, say_where_its_log_is, undo
from cutover_run.system import folders, locks, programs, signals
from cutover_run.words import Failure, in_words, say


def switch(machine, hop, back_up, make_incoming, install, uninstall, resting_folder, incoming_folder, check, in_place, what_next):
    """Steps 0 to 10 for either direction: `make_incoming` makes `incoming_folder` from the data
    folder, which then rests as `resting_folder` while `incoming_folder` takes its place, and
    `install` puts the binary for it in place. `check` holds the daemon that serves it then to what the
    one before it hosted and read; where it fails, `in_place` says which pair stays, and `what_next` what
    a person can do."""
    try:
        status = programs.answer_to(machine.status)
    except NoDaemon as error:
        raise SystemExit(
            f"no daemon answers through {machine.runtime} ({error}): run any fwd command to start it, so that this script can "
            "confirm which folders it serves (or pass --runtime-dir)"
        ) from None
    serving = programs.processes().get(status["pid"], "no process has that id")
    if not is_a_daemon_of(serving, machine.data):
        raise SystemExit(f"the daemon (pid {status['pid']}) that answers through {machine.runtime} does not name --data-dir {machine.data}: {serving}")
    in_place_by_turns = (machine.data, incoming_folder)
    machine.refuse_other_daemons(in_place_by_turns, own=status["pid"])
    projects = {project["id"] for project in status.get("projects", [])}
    before = machine.counts(projects)
    for project, counts in before.items():
        say(f"  {project}: tasks, relations, decisions {counts}")

    bootstrap, lifetime = machine.locks()
    progress = Progress()
    for stopping in signals.STOPPING:
        signal.signal(stopping, signals.stop_by_signal)
    try:
        bootstrap.take(locks.LOCK_WAIT)
        machine.refuse_another_than(status["pid"])
        machine.stop_daemon(status["pid"])
        lifetime.take(0)
        machine.refuse_other_daemons(in_place_by_turns)
        back_up()
        snapshot = files_beside_stores(machine.data)
        make_incoming()
        folders.sync(incoming_folder)  # before the last look below: it takes time, in which a command can write
        now = files_beside_stores(machine.data)
        changed = what_changed(snapshot, now)
        if changed:
            raise Failure(f"these files changed during the conversion, so nothing is switched; run it again: {changed}")
        machine.refuse_other_daemons(in_place_by_turns)
        with signals.uninterrupted():
            folders.swap(machine.data, incoming_folder)
            progress.exchanged = True
        with signals.uninterrupted():
            os.rename(incoming_folder, resting_folder)
            progress.rested = True
        # No lock holds off a command that writes such a file, and between the look above and the exchange
        # one can: what it wrote rests with the previous folder then, and the one in place lacks it.
        changed = what_changed(now, files_beside_stores(resting_folder))
        if changed:
            raise Failure(f"these files changed right before the folders were exchanged, so the switch is undone; run it again: {changed}")
        say(f"{machine.data} is now the incoming folder; the previous one rests as {resting_folder}")
        install(progress)
        version = programs.answer_to(lambda: machine.fwd("--version")).strip()
        say(f"installed {machine.installed} ({version})")
        with signals.uninterrupted():
            lifetime.release()
        with signals.uninterrupted():
            progress.daemon = machine.start_daemon()
        status = machine.await_answer(progress)
        say(f"the daemon it started (pid {status['pid']}) answers")
        machine.tell_of_other_daemons(in_place_by_turns, "end it, so that every command reaches one daemon", own=status["pid"])
        check(status, projects, before)
        signals.hold_signals_back()
    except Exception as error:  # an answer of the new build that this script cannot read among them
        # A signal must not cut short what follows, whatever this error came of. One that comes in
        # between raises here, and the next ones do nothing (`stop_by_signal`).
        try:
            signals.hold_signals_back()
        except Failure:
            signals.hold_signals_back()
        if progress.answered:
            # Clients may have written to the new daemon since it answered: undoing now would
            # strand those writes in the resting folder. So the failure is reported, not undone.
            say(f"FAILED AFTER THE SWITCH: {in_words(error)}")
            ended = progress.daemon.poll()
            if ended is None:
                say(f"{in_place} is in place and serving: {machine.data} with {machine.installed}; clients may already have written to it")
            else:
                say(f"{in_place} is in place, but its daemon has ended: {machine.data} with {machine.installed}; clients may already have written to it")
                say(f"the daemon it started exited with status {ended} after it had answered; any fwd command starts it again")
                say_where_its_log_is(machine.data)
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


def what_changed(before, after):
    """The names of the files that two looks beside the stores do not both have alike."""
    return ", ".join(sorted(str(path) for path in set(before) | set(after) if before.get(path) != after.get(path)))
