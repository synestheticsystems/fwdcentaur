"""cutover-ankurah-0.10-by-hand.md, followed on a scratch machine: each command is read from the file,
below its heading, and run in the shell a person has on macOS."""

import re
import subprocess

from cutover_testing.machine import PROJECT, SCRIPT
from cutover_testing.states import DIRECTIONS

BY_HAND = SCRIPT.with_name("cutover-ankurah-0.10-by-hand.md")


def below(heading):
    """The text of the file's section `heading`, up to the next heading."""
    return re.search(rf"^##+ {re.escape(heading)}\n(.*?)(?=^##+ |\Z)", BY_HAND.read_text(), re.MULTILINE | re.DOTALL)[1]


def rows_of_the_runs_undone():
    """The table by which a person finds what to do after a run that undid itself: of each row what the run
    says, which run can say it (`forward`, or `either`), and what is done."""
    _, _, *rows = [line for line in below("When a run undid itself").splitlines() if line.startswith("| ")]
    return [tuple(row.strip("| ").split(" | ")) for row in rows]


class StepsByHand:
    """The file's steps on one scratch machine, for the test `case`."""

    def __init__(self, case, machine):
        self.case, self.machine = case, machine
        self.text = BY_HAND.read_text()
        self.stand_ins = machine.home / "stand-ins-by-hand"
        self.stand_ins.mkdir(exist_ok=True)

    def stand_in(self, program, script):
        """Has the steps find a shell script under the name of a program that they call; its path, which gives
        them the program back once it is removed."""
        path = self.stand_ins / program
        path.write_text(f"#!/bin/sh\n{script}\n")
        path.chmod(0o755)
        return path

    def run(self, heading, does="something", complains=False, **names):
        """Runs the first commands below `heading`, after those that name the paths, on a machine with its faults,
        in a shell that stands where no call of fwd can be made; what they print. On the error stream they say
        something where one of them `complains`, and only there."""
        shell = self.commands("1. Name the paths") + self.commands(heading)
        names |= {"new fwd": self.machine.staged, "backups": self.machine.backups, "scripts": SCRIPT.parent}
        for name, value in names.items():
            shell = shell.replace(f"<{name}>", str(value))
        self.case.assertNotRegex(shell, "<[a-z ]+>")
        env = self.machine.env(STAND_IN_FAULTS=",".join(self.machine.faults))
        env["PATH"] = f"{self.stand_ins}:{env['PATH']}"
        done = subprocess.run(
            ["zsh", "-f", "-c", shell], cwd=self.machine.broken_worktree(), env=env, capture_output=True, text=True, timeout=120,
        )
        self.case.assertEqual(done.stderr != "", complains, f"{heading}: {done.stderr}")
        self.case.assertEqual("nothing changed" in done.stdout, does == "nothing", done.stdout)
        return done.stdout

    def commands(self, heading):
        return re.search(rf"^##+ {re.escape(heading)}\n.*?^```sh\n(.*?)^```$", self.text, re.MULTILINE | re.DOTALL)[1]

    def pids_still_running(self):
        """What the file has a person end: all it lists but the installed build's daemon."""
        listed = [line for line in self.run("2. End what still runs").splitlines() if str(self.machine.home) in line]
        return [int(line.split()[0]) for line in listed if not line.endswith(f"--data-dir {self.machine.data}")]

    def finish(self, direction):
        """Does what the file says for what the look shows after a kill or a failed undo, to the end
        that the person wanted: the pair of `direction` in place, the original still there."""
        machine = self.machine
        machine.faults = []
        looked = self.run("3. Look into each folder").splitlines()
        in_place = next(line for line in looked if line.startswith(f"{machine.data}: ")).removeprefix(f"{machine.data}: ")
        kept = {}
        if in_place == {"forward": "SQLite format 3", "back": "fwd store: stor"}[direction]:
            if "data.new" in machine.standing():
                self.run("Move a converted folder aside")
                kept = {"data.aside": "converted"}
            for stopped in machine.backups.glob("*.partial"):
                self.run("Clear a stopped backup", name=stopped.stem)
            self.case.assertEqual(list(machine.backups.glob("*.partial")), [])
            machine.start_daemon()
            ended = machine.cutover(direction, report=machine.home / "another-report")
            self.case.assertEqual(ended.status, 0, ended.said)
        elif machine.standing() != DIRECTIONS[direction][1][-1][2]:
            self.run(f"Finish `{direction}`")
        self.case.assertEqual(machine.standing(), DIRECTIONS[direction][1][-1][2] | kept)
        self.check(DIRECTIONS[direction][3])

    def check(self, build):
        checked = self.run("Check what the daemon hosts")
        self.case.assertIn(f"{PROJECT} no error\nid = \"{PROJECT}\"\n{PROJECT}: tasks 4, relations 2\n{PROJECT}: decisions 1\n", checked)
        self.case.assertEqual(self.machine.serving_build(), build)
