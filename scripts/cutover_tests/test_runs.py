"""What cutover.py leaves when a run ends well, for every hop and in both directions, and how it calls
the programs that it is given."""

import os
import time
from pathlib import Path

from cutover_run.hops import HOPS
from cutover_run.machine import files_beside_stores
from cutover_testing.case import CutoverTest, at
from cutover_testing.machine import PROJECT, sha256
from cutover_testing.states import DIRECTIONS, NEW_PAIR, OLD_PAIR


class RunsThatEndWell(CutoverTest):
    def test_forward_and_back_twice_leave_each_pair_in_place_and_every_write_kept(self):
        for hop in HOPS:
            with self.subTest(hop=hop):
                machine = self.switchable(hop, "forward")
                for turn in ("first", "second"):
                    machine.report = machine.home / f"{turn}-report"
                    ended = machine.cutover("forward")
                    self.assertEqual(ended.status, 0, ended.said)
                    self.assert_rests(machine, NEW_PAIR, serving="new")
                    machine.run_fwd("note", f"written after the {turn} cutover")

                    ended = machine.cutover("back")
                    self.assertEqual(ended.status, 0, ended.said)
                    self.assert_rests(machine, OLD_PAIR, serving="old")
                    notes = machine.store_in(machine.path("data.new"), machine.new)["notes"]
                    self.assertEqual(notes, [f"written after the {turn} cutover"])
                    self.assertEqual(machine.store_in(machine.data, machine.old)["notes"], [])

                    # The names a next forward and back need free.
                    os.rename(machine.path("data.new"), machine.home / f"kept-after-the-{turn}")
                    machine.path("fwd.new").unlink()

    def test_the_first_line_names_what_the_steps_by_hand_begin_with(self):
        for direction in DIRECTIONS:
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                ended = machine.cutover(direction, at("rename", "before", "SIGKILL"))
                self.assertRegex(ended.said, r"^\[[0-9:.]+\] the data folder is ")
                named = {"the data folder is": machine.data, "the runtime folder": machine.runtime, "the installed fwd": machine.fwd}
                for words, path in named.items():
                    self.assertIn(f"{words} {path}", ended.said.splitlines()[0])
                    self.assert_said_as_the_steps_by_hand_have_it(words, ended.said, "1. Name the paths")

    def test_what_tells_the_builds_and_the_projects_apart_is_said_before_the_daemon_is_stopped(self):
        for direction in DIRECTIONS:
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                binaries, programs = {
                    "forward": (((machine.fwd, "old"), (machine.staged, "new")), (machine.converter, machine.judge)),
                    "back": (((machine.fwd, "new"), (machine.path("fwd.old"), "old")), ()),
                }[direction]
                ended = machine.cutover(direction)
                before = ended.said[:ended.said.index("holding the bootstrap lock")]
                for binary, build in binaries:
                    checksum = next(checksum for checksum, its in machine.builds.items() if its == build)
                    self.assertIn(f"SHA-256 {checksum}  {binary}\n", before)
                for program in programs:
                    self.assertIn(f"SHA-256 {sha256(program)}  {program}\n", before)
                self.assertIn(f"{PROJECT}: tasks, relations, decisions (4, 2, 1)", before)

    def test_the_tool_is_called_with_what_its_hop_gives_it_while_both_locks_are_held(self):
        for hop, its in HOPS.items():
            with self.subTest(hop=hop):
                machine = self.switchable(hop, "forward")
                ended = machine.cutover("forward")
                self.assertEqual(ended.status, 0, ended.said)
                expected = ["--from", machine.data, "--to", machine.path("data.new")]
                if hop == "ankurah-0.10":
                    expected += ["--old-fwd", machine.fwd, "--judge", machine.judge, "--report", machine.report]
                self.assertEqual(machine.called(), {"arguments": [str(part) for part in expected], "locks held": True})

    def test_the_folder_the_script_is_started_in_does_not_matter_to_any_call_of_fwd(self):
        for direction, (_, changes, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                ended = machine.cutover(direction, cwd=machine.broken_worktree())
                self.assertEqual(ended.status, 0, ended.said)
                self.assert_rests(machine, changes[-1][2], serving=incoming)

    def test_the_backup_takes_no_earlier_one_away(self):
        machine = self.switchable("ankurah-0.10", "forward")
        earlier = [machine.backups / f"backup-of-{day}" for day in ("monday", "tuesday")]
        for age, backup in enumerate(reversed(earlier), start=1):
            backup.mkdir()
            os.utime(backup, times=(time.time() - age * 86400,) * 2)
        ended = machine.cutover("forward")
        self.assertEqual(ended.status, 0, ended.said)
        there = set(machine.backups.iterdir())
        self.assertLess(set(earlier), there)
        self.assertEqual(len(there), 3, "with that of this run")

    def test_what_the_tool_says_on_its_error_stream_is_told_though_it_ended_well(self):
        machine = self.switchable("ankurah-0.10", "forward")
        machine.converter_does = "warns"
        ended = machine.cutover("forward")
        self.assertEqual(ended.status, 0, ended.said)
        self.assertIn("the hop's tool said on its error stream: a copy of the store is left behind", ended.said)

    def test_the_one_store_is_no_file_beside_the_stores_by_either_name(self):
        machine = self.machine("ankurah-0.10", NEW_PAIR)
        for folder in (machine.data, machine.path("data.old")):
            self.assertEqual(set(files_beside_stores(folder)), {Path("projects.toml")})
