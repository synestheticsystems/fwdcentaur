"""cutover-ankurah-0.10-by-hand.md, followed on a scratch machine: each command is read from the file,
below its heading, and run in the shell a person has on macOS."""

import re
import subprocess

from cutover_testing.by_hand_file import commands, headings, places_linked, told_after_a_kill, told_after_a_run_undone
from cutover_testing.machine import GIVES_UP_AFTER, PROJECT, SCRIPT
from cutover_testing.states import DIRECTIONS

# These end with the status of the last thing they looked for, which need not be there.
LOOKS = ("2. End what still runs", "3. Look into each folder", "Look for a project that a command registered", "Look after the checkouts")
CHECK = "Check what the daemon hosts"


class StepsByHand:
    """The file's steps on one scratch machine, for the test `case`."""

    def __init__(self, case, machine):
        self.case, self.machine = case, machine
        self.stand_ins = machine.home / "stand-ins-by-hand"
        self.stand_ins.mkdir(exist_ok=True)

    def stand_in(self, program, script):
        """Has the steps find a shell script under the name of a program that they call; its path, which gives
        them the program back once it is removed."""
        path = self.stand_ins / program
        path.write_text(f"#!/bin/sh\n{script}\n")
        path.chmod(0o755)
        return path

    def run(self, heading, does="something", complains=False, fails=False, **names):
        """Runs the first commands below `heading`, after those that name the paths, on a machine with its faults,
        in a shell that stands where no call of fwd can be made; what they print. On the error stream they say
        something where one of them `complains`, and only there; and only where the last that is run `fails` they end
        with an error, which need not say anything."""
        shell = commands("1. Name the paths") + commands(heading)
        names |= {"new fwd": self.machine.staged, "backups": self.machine.backups, "scripts": SCRIPT.parent}
        for name, value in names.items():
            shell = shell.replace(f"<{name}>", str(value))
        self.case.assertNotRegex(shell, "<[a-z ]+>")
        env = self.machine.env(STAND_IN_FAULTS=",".join(self.machine.faults))
        env["PATH"] = f"{self.stand_ins}:{env['PATH']}"
        done = subprocess.run(
            ["zsh", "-f", "-c", shell], cwd=self.machine.broken_worktree(), env=env, capture_output=True, text=True, timeout=GIVES_UP_AFTER,
        )
        self.case.assertEqual(done.stderr != "", complains, f"{heading}: {done.stderr}")
        self.case.assertEqual("nothing changed" in done.stdout, does == "nothing", done.stdout)
        if heading not in LOOKS:
            self.case.assertEqual(done.returncode != 0, fails, f"{heading}: ended with {done.returncode}: {done.stdout}")
        return done.stdout

    def pids_still_running(self):
        """What the file has a person end: all it lists but the installed build's daemon."""
        return [pid for pid, is_its_daemon in self.listed_as_running() if not is_its_daemon]

    def pids_of_the_installed_build(self):
        return [pid for pid, is_its_daemon in self.listed_as_running() if is_its_daemon]

    def listed_as_running(self):
        """The process id of each line, and whether that is a daemon on the data folder itself."""
        listed = [line for line in self.run("2. End what still runs").splitlines() if str(self.machine.home) in line]
        return [(int(line.split()[0]), line.endswith(f"--data-dir {self.machine.data}")) for line in listed]

    def finish(self, direction, change, in_the_undo=False):
        """Does what the file says of a run, or of its undo, that was cut off there, as `told_after_a_kill` has it. It
        leads to the pair that the run was to put in place, or to the one from before where the undo of a `forward` had
        come to its end."""
        before, changes, _, incoming = DIRECTIONS[direction]
        told = told_after_a_kill(direction, change, in_the_undo)
        if (direction, change, in_the_undo) == ("forward", "end", True):
            self.follow(told, direction, before, "old")
        else:
            self.follow(told, direction, changes[-1][2], incoming)

    def run_again(self, direction):
        """Does what the file says of a run that undid itself, once what its row names is mended."""
        _, changes, _, incoming = DIRECTIONS[direction]
        self.follow(told_after_a_run_undone(), direction, changes[-1][2], incoming)

    def follow(self, told, direction, wanted, build):
        """Does the steps that the file's words `told` link, in their order and no other, starts the daemon where they say
        that a command does, and makes the run in `direction` again where they say so. The pair `wanted` is in place then,
        and the daemon of `build` hosts all."""
        machine = self.machine
        machine.faults = []
        heading_at, kept = headings(), {}
        steps = [heading_at[place] for place in places_linked(told)]
        looked, standing = self.run("3. Look into each folder").splitlines(), machine.standing()
        for name in {"data", "data.old", "data.new"} & set(standing):
            begins = {"original": "SQLite format 3", "converted": "fwd store: stor"}[standing[name]]
            self.case.assertIn(f"{machine.path(name)}: {begins}", looked)
        # To undo is a way out of a `forward` whose folder is in place, and of nothing else.
        self.case.assertEqual("Undo `forward`" in steps, direction == "forward" and standing["data"] == "converted", told)
        for step in steps:
            if step == "Clear a stopped backup":
                for stopped in machine.backups.glob("*.partial"):
                    self.run(step, name=stopped.stem)
            elif step == "Clear what the converter left":
                for pid in {name.rpartition("-")[2] for name in machine.leftovers()}:
                    self.run(step, pid=pid)
            elif step == "Move a converted folder aside":
                if f"{machine.path('data.new')}: fwd store: stor" in looked:
                    self.run(step)
                    kept = {"data.aside": "converted"}
            elif step not in ("Undo `forward`", CHECK):  # to undo is the other way out, and the check is made at the end
                self.run(step)
        self.case.assertEqual(list(machine.backups.glob("*.partial")) + machine.leftovers(), [])
        if re.search("`fwd` command starts", told):
            machine.start_daemon()
        if f"run `{direction}` again" in told or "run the same command again" in told:
            ended = machine.cutover(direction, report=machine.home / "another-report")
            self.case.assertEqual(ended.status, 0, ended.said)
        elif wanted != DIRECTIONS[direction][0]:
            self.case.assertIn(CHECK, steps)
        self.case.assertEqual(machine.standing(), wanted | kept)
        self.check(build)

    def check(self, build):
        checked = self.run(CHECK)
        self.case.assertIn(f"{PROJECT} no error\nid = \"{PROJECT}\"\n{PROJECT}: tasks 4, relations 2\n{PROJECT}: decisions 1\n", checked)
        self.case.assertEqual(self.machine.serving_build(), build)
