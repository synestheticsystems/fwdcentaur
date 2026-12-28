"""The two directions of a run, each with what it gives the switch that both have."""

import os
import shlex
from contextlib import contextmanager

from cutover_run.hops import SCRIPT
from cutover_run.steps import tool
from cutover_run.steps.checks import check_new_daemon, check_previous_daemon
from cutover_run.steps.switch import switch
from cutover_run.system import folders, programs, signals
from cutover_run.system.folders import sha256
from cutover_run.system.programs import NoAnswer
from cutover_run.words import Failure, say

BACKUP_LIMIT = 1800  # seconds `fwd admin backup` has to copy the stores and check the copies


def forward(machine, hop, staged, converter, backups, judge, report):
    converted, old_rest = machine.resting(machine.data, hop.new), machine.resting(machine.data, hop.old)
    old_binary, incoming = machine.resting(machine.installed, hop.old), machine.resting(machine.installed, "incoming")
    refuse_taken(hop, (converted, old_rest, old_binary, incoming))
    if report is not None:
        # The hop's tool refuses such a folder too, and by then the daemon is stopped.
        if os.path.lexists(report):
            raise SystemExit(f"{report} exists already; name a folder for the report that does not")
        if not report.parent.is_dir():
            raise SystemExit(f"{report.parent} is no folder, so the report cannot be made in it; name another for the report")
        if machine.moves(report, hop):
            raise SystemExit(f"{report} lies in a folder that this run reads or moves; name another for the report")
    given = [binary for binary in (staged, converter, judge) if binary is not None]
    for binary in given:
        if not programs.runs(binary):
            raise SystemExit(f"{binary} does not run")
    printed = say_checksums((machine.installed, *given))

    def install(progress):
        with names_made(progress) as made:
            with signals.uninterrupted():
                folders.copy_to_a_free_name(staged, incoming)
                made.append(incoming)
            refuse_another_program(staged, incoming, printed)
            folders.sync(incoming)
            with signals.uninterrupted():
                os.link(machine.installed, old_binary)
                made.append(old_binary)
            refuse_another_program(machine.installed, old_binary, printed)
            with signals.uninterrupted():
                os.replace(incoming, machine.installed)
                progress.installed = True

    switch(
        machine,
        hop,
        count=machine.counts,
        back_up=lambda: back_up(machine, backups),
        make_incoming=lambda: tool.convert(machine, hop, converter, converted, judge, report),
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
    its_paths = ["--data-dir", machine.data, "--runtime-dir", machine.runtime, "--installed", machine.installed]
    return shlex.join(map(str, ["python3", SCRIPT, "back", "--hop", hop.name, *its_paths]))


def back(machine, hop):
    old_rest, converted = machine.resting(machine.data, hop.old), machine.resting(machine.data, hop.new)
    old_binary, new_binary = machine.resting(machine.installed, hop.old), machine.resting(machine.installed, hop.new)
    for path in (old_rest, old_binary):
        if not path.exists():
            raise SystemExit(hop.looking_first(f"{path} is missing, so there is nothing to go back to by that name"))
    refuse_taken(hop, (converted, new_binary))
    printed = say_checksums((machine.installed, old_binary))

    def install(progress):
        with names_made(progress) as made:
            with signals.uninterrupted():
                os.link(machine.installed, new_binary)
                made.append(new_binary)
            refuse_another_program(machine.installed, new_binary, printed)
            refuse_another_program(old_binary, old_binary, printed)
            with signals.uninterrupted():
                os.replace(old_binary, machine.installed)
                progress.installed = True

    def uninstall():
        os.link(machine.installed, old_binary)
        os.replace(new_binary, machine.installed)

    switch(
        machine,
        hop,
        count=lambda projects: counts_of_those_read(machine, projects),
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


def counts_of_those_read(machine, projects):
    """For `back`, which would else end at the very fault for which a person goes back: a project that the new
    build does not open. Such a one is told of and left out, so that nothing is held to it later."""
    counts = {}
    for project in sorted(projects):
        try:
            counts |= machine.counts({project})
        except NoAnswer as error:
            say(
                f"to read: {project} is not counted, since the daemon that is to be stopped gives no answer for it, so what the "
                f"next one reads of it is compared with nothing: {error}"
            )
    return counts


def refuse_taken(hop, names):
    """For the names that a run gives to what it makes or moves. A link that leads nowhere has its name too."""
    for path in names:
        if os.path.lexists(path):
            raise SystemExit(hop.looking_first(f"{path} exists already"))


def say_checksums(binaries):
    """What tells the builds apart, whatever they are named afterwards, for a person and for the run itself."""
    checksums = {binary: sha256(binary) for binary in binaries}
    for binary, checksum in checksums.items():
        say(f"SHA-256 {checksum}  {binary}")
    return checksums


def refuse_another_program(binary, taken_from_it, printed):
    """For a copy of `binary`, a link to it or `binary` itself, `taken_from_it`. The stop of the daemon and the
    conversion stand between the look at `binary` and its use, and a `cargo install` can replace it meanwhile, which
    no lock of this script holds off."""
    checksum = sha256(taken_from_it)
    if checksum != printed[binary]:
        raise Failure(f"{binary} is not the program whose SHA-256 this run printed: another took its place meanwhile, with the SHA-256 {checksum}")


@contextmanager
def names_made(progress):
    """For the installing of a binary: the list to which each name is added as this run makes it. Where the
    installing breaks off, those names are cleared again and no other: another can have taken a name since the
    look for it, and what stands there is not this run's to remove."""
    made = []
    try:
        yield made
    except BaseException:
        if not progress.installed:
            for name in made:
                name.unlink(missing_ok=True)
        raise


def back_up(machine, backups):
    say(f"backing up {machine.data} into {backups}")
    machine.fwd("admin", "backup", "--to", str(backups), "--keep", "100000", limit=BACKUP_LIMIT)
