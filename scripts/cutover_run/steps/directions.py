"""The two directions of a run, each with what it gives the switch that both have."""

import os
import shlex
import shutil

from cutover_run.hops import SCRIPT
from cutover_run.steps import tool
from cutover_run.steps.checks import check_new_daemon, check_previous_daemon
from cutover_run.steps.switch import switch
from cutover_run.system import programs, signals
from cutover_run.system.folders import sha256
from cutover_run.words import say

BACKUP_LIMIT = 1800  # seconds `fwd admin backup` has to copy the stores and check the copies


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
        if not programs.runs(binary):
            raise SystemExit(f"{binary} does not run")
    for binary in (machine.installed, *given):
        say(f"SHA-256 {sha256(binary)}  {binary}")

    def install(progress):
        incoming = machine.installed.with_name(f"{machine.installed.name}.incoming")
        try:
            shutil.copy2(staged, incoming)
            os.link(machine.installed, old_binary)
            with signals.uninterrupted():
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
            with signals.uninterrupted():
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
