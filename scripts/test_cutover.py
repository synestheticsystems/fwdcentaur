"""What cutover.py leaves when a run ends well, fails, or is stopped by a signal or a kill at each
change of state, in both directions and in the undo, for every hop, and when a call of fwd or a
daemon does not end; and that the commands of cutover-ankurah-0.10-by-hand.md finish or undo what a
kill leaves of that hop. The programs it calls are stand-ins (cutover_stand_ins); the exchange of the
two folders is the real one."""

import json
import os
import re
import shutil
import signal
import subprocess
import sys
import time
import unittest
from pathlib import Path

import cutover
from cutover_stand_ins.machine import Ended, PROJECT, ScratchMachine, is_running, sha256, wait_until
from cutover_stand_ins.states import (
    BEFORE_FORWARD, CONVERTED, DIRECTIONS, FORWARD_COPIED, FORWARD_EXCHANGED, FORWARD_LINKED, FORWARD_RENAMED, NEW_PAIR, OLD_PAIR,
)
from cutover_stand_ins.steps_by_hand import BY_HAND, StepsByHand

IN_THE_UNDO = 2  # an undo comes a second time to each change that the run has made


def at(change, side, by, call=1):
    return {"change": change, "side": side, "call": call, "by": by}


def undone(direction, change="start", side="after"):
    """What the undo leaves of a run that was stopped there: all as it was, and the converted folder
    beside it where the conversion had ended."""
    if direction == "back":
        return NEW_PAIR
    unconverted = change == "backup" or (change, side) == ("conversion", "before")
    return BEFORE_FORWARD if unconverted else CONVERTED


@unittest.skipUnless(sys.platform == "darwin", "cutover.py exchanges two folders with renamex_np, which macOS alone has")
class CutoverTest(unittest.TestCase):
    def machine(self, hop, standing=BEFORE_FORWARD):
        """A scratch machine on which the folders and binaries stand as `standing` says. A test has one
        at a time: the one before goes with its daemon."""
        self.doCleanups()
        its = cutover.HOPS[hop]
        machine = ScratchMachine(self, hop, its.old, its.new, its.judged)
        if standing != BEFORE_FORWARD:
            machine.arrange(standing)
            machine.report = machine.report.with_name("next-report")
        self.assertEqual(machine.standing(), standing)
        return machine

    def switchable(self, hop, direction):
        machine = self.machine(hop, DIRECTIONS[direction][0])
        machine.start_daemon()
        return machine

    def assert_rests(self, machine, standing, serving=None):
        """Nothing of a run is at work any more: the folders and binaries stand as said, the daemon
        of the build `serving` answers, or none does, and no lock is held but that daemon's."""
        self.assertEqual(machine.standing(), standing)
        self.assertEqual(machine.serving_build(), serving)
        self.assertFalse(machine.lock_is_held("daemon.bootstrap.lock"))
        self.assertEqual(machine.lock_is_held("daemon.lock"), serving is not None)

    def assert_undone(self, machine, ended, standing):
        self.assertEqual(ended.status, 1, ended.said)
        self.assertIn("nothing is switched over", ended.said)
        self.assert_rests(machine, standing)

    def assert_said_as_the_steps_by_hand_have_it(self, words, said):
        """What a person looks up in the table of the runs that undid themselves is what the run said."""
        self.assertIn(words, said)
        self.assertIn(f"`{words}`", BY_HAND.read_text())

    def assert_names_its_steps(self, machine, said):
        """What a run says sends a person to the steps of its own hop, by that hop's own names."""
        place = str(BY_HAND) if machine.hop == "ankurah-0.10" else "bf9443ec, crates/fwd-store-convert/README.md"
        self.assertIn(place, said)
        self.assertIn(f"rest under the name {machine.old}, the new ones under {machine.new}", said)
        for other in cutover.HOPS.values():
            if other.old != machine.old:
                self.assertNotIn(other.old, said)


class RunsThatEndWell(CutoverTest):
    def test_forward_and_back_twice_leave_each_pair_in_place_and_every_write_kept(self):
        for hop in cutover.HOPS:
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

    def test_what_tells_the_builds_and_the_projects_apart_is_said_before_the_daemon_is_stopped(self):
        machine = self.switchable("ankurah-0.10", "forward")
        ended = machine.cutover("forward")
        before = ended.said[:ended.said.index("holding the bootstrap lock")]
        for binary, build in ((machine.fwd, "old"), (machine.staged, "new")):
            checksum = next(checksum for checksum, its in machine.builds.items() if its == build)
            self.assertIn(f"SHA-256 {checksum}  {binary}", before)
        for program in (machine.converter, machine.judge):
            self.assertIn(f"SHA-256 {sha256(program)}  {program}", before)
        self.assertIn(f"{PROJECT}: tasks, relations, decisions (4, 2, 1)", before)

    def test_the_tool_is_called_with_what_its_hop_gives_it_while_both_locks_are_held(self):
        for hop, its in cutover.HOPS.items():
            with self.subTest(hop=hop):
                machine = self.switchable(hop, "forward")
                ended = machine.cutover("forward")
                self.assertEqual(ended.status, 0, ended.said)
                expected = ["--from", machine.data, "--to", machine.path("data.new")]
                if hop == "ankurah-0.10":
                    expected += ["--old-fwd", machine.fwd, "--judge", machine.judge, "--report", machine.report]
                self.assertEqual(machine.called(), {"arguments": [str(part) for part in expected], "locks held": True})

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
            self.assertEqual(set(cutover.files_beside_stores(folder)), {Path("projects.toml")})


class RunsRefused(CutoverTest):
    def assert_refused_with_the_daemon_at_work(self, machine, ended, status, reason):
        self.assertEqual(ended.status, status, ended.said)
        self.assertIn(reason, ended.said)
        self.assertNotIn("stopping the daemon", ended.said)
        self.assertEqual(machine.daemon(), self.daemon)

    def test_forward_refuses_a_program_that_does_not_run_before_the_daemon_is_stopped(self):
        machine = self.switchable("ankurah-0.10", "forward")
        self.daemon = machine.daemon()
        for program in (machine.staged, machine.converter, machine.judge):
            whole = program.read_bytes()
            for broken in ("missing", "ends with an error"):
                with self.subTest(program=program.name, broken=broken):
                    program.write_text("#!/bin/sh\nexit 3\n")
                    if broken == "missing":
                        program.unlink()
                    self.assert_refused_with_the_daemon_at_work(machine, machine.cutover("forward"), 1, f"{program} does not run")
                    program.write_bytes(whole)
                    program.chmod(0o755)

    def test_forward_refuses_a_name_that_is_taken_before_the_daemon_is_stopped(self):
        machine = self.switchable("ankurah-0.10", "forward")
        self.daemon = machine.daemon()
        for taken in (machine.report, *map(machine.path, ("data.old", "data.new", "fwd.old"))):
            with self.subTest(taken=taken.name):
                taken.mkdir()
                self.assert_refused_with_the_daemon_at_work(machine, machine.cutover("forward"), 1, f"{taken} exists already")
                taken.rmdir()
        (machine.home / "way-in").symlink_to(machine.data)
        for report, reason in (
            (machine.home / "nowhere/report", f"{machine.home / 'nowhere'} is no folder"),
            (machine.data / "report", "lies in a folder that this run reads or moves"),
            (machine.home / "way-in/report", "lies in a folder that this run reads or moves"),
            (machine.path("data.new"), "lies in a folder that this run reads or moves"),
        ):
            with self.subTest(report=report):
                self.assert_refused_with_the_daemon_at_work(machine, machine.cutover("forward", report=report), 1, reason)
                self.assertFalse(report.exists())

    def test_a_run_with_no_daemon_or_with_that_of_another_folder_is_refused(self):
        for direction in DIRECTIONS:
            with self.subTest(direction=direction, answers="no daemon"):
                machine = self.machine("ankurah-0.10", DIRECTIONS[direction][0])
                self.daemon = None
                ended = machine.cutover(direction)
                self.assert_refused_with_the_daemon_at_work(machine, ended, 1, f"no daemon answers through {machine.runtime}")
            with self.subTest(direction=direction, answers="the daemon of another folder"):
                machine = self.machine("ankurah-0.10", DIRECTIONS[direction][0])
                another = machine.home / "another-folder"
                shutil.copytree(machine.data, another)
                machine.start_daemon(FWD_DATA_DIR=str(another))
                self.daemon = machine.daemon()
                ended = machine.cutover(direction)
                self.assert_refused_with_the_daemon_at_work(machine, ended, 1, f"does not name --data-dir {machine.data}: ")
                self.assertEqual(machine.standing(), DIRECTIONS[direction][0])

    def test_a_run_that_meets_no_installed_fwd_or_an_answer_it_cannot_read_says_so_and_changes_nothing(self):
        for direction, build in (("forward", "old"), ("back", "new")):
            with self.subTest(direction=direction, met="no installed fwd"):
                machine = self.switchable("ankurah-0.10", direction)
                self.daemon = machine.daemon()
                machine.fwd.unlink()
                ended = machine.cutover(direction)
                self.assert_refused_with_the_daemon_at_work(machine, ended, 1, f"'{machine.fwd}'; nothing was changed")
                self.assertNotIn("Traceback", ended.said)
            for fault, reason in (("unreadable", "KeyError: 'tasks'"), ("no-json", "JSONDecodeError: ")):
                with self.subTest(direction=direction, met=fault):
                    machine = self.switchable("ankurah-0.10", direction)
                    self.daemon = machine.daemon()
                    machine.faults = [f"{getattr(machine, build)}:{fault}"]
                    ended = machine.cutover(direction)
                    self.assert_refused_with_the_daemon_at_work(machine, ended, 1, reason)
                    self.assertIn("nothing was changed, and the daemon was not stopped", ended.said)
                    self.assertNotIn("Traceback", ended.said)

    def test_the_judge_and_the_report_are_asked_for_by_the_hop_that_takes_them_and_by_no_other(self):
        for hop, reason in (("ankurah-0.10", "needs --judge and --report"), ("one-store", "takes neither --judge nor --report")):
            with self.subTest(hop=hop):
                machine = self.switchable(hop, "forward")
                self.daemon = machine.daemon()
                machine.judged = not machine.judged
                self.assert_refused_with_the_daemon_at_work(machine, machine.cutover("forward"), 2, reason)


class RunsStopped(CutoverTest):
    """Each run is stopped at one change of state. A kill after a change leaves what a kill before
    the next one does, so the kills are before each change and after the last; a signal does not, since
    the script holds it back while it makes a change and notes it."""

    def test_a_kill_during_the_backup_leaves_a_partial_one_that_is_cleared_by_hand(self):
        machine = self.switchable("ankurah-0.10", "forward")
        machine.faults = [f"{machine.old}:backup-killed-with-its-caller"]
        ended = machine.cutover("forward")
        self.assertEqual(ended.status, -signal.SIGKILL, ended.said)
        self.assertEqual(len(list(machine.backups.glob("*.partial"))), 1)
        self.assert_rests(machine, BEFORE_FORWARD)
        StepsByHand(self, machine).finish("forward")

    def test_a_failure_before_any_change_is_undone(self):
        for hop, direction, change, _, _ in self.changes():
            with self.subTest(hop=hop, direction=direction, change=change):
                machine = self.switchable(hop, direction)
                ended = machine.cutover(direction, at(change, "before", "failure"))
                self.assertIn(f"FAILED: made to fail before the {change}", ended.said)
                self.assert_undone(machine, ended, undone(direction, change, "before"))

    def test_a_signal_on_either_side_of_any_change_is_undone_until_the_daemon_has_answered(self):
        for hop, direction, change, _, after in self.changes():
            for side in ("before", "after"):
                with self.subTest(hop=hop, direction=direction, change=change, side=side):
                    machine = self.switchable(hop, direction)
                    ended = machine.cutover(direction, at(change, side, "SIGTERM"))
                    if (change, side) == ("answer", "after"):
                        self.assertEqual(ended.status, 1, ended.said)
                        self.assertIn("FAILED AFTER THE SWITCH: received SIGTERM", ended.said)
                        self.assert_rests(machine, after, serving=DIRECTIONS[direction][3])
                    else:
                        self.assertIn("FAILED: received SIGTERM", ended.said)
                        self.assert_undone(machine, ended, undone(direction, change, side))

    def test_a_kill_between_any_two_changes_leaves_what_the_steps_by_hand_finish(self):
        for hop, direction, change, before, after in self.changes():
            for side, standing in self.kills(change, before, after, last="answer"):
                with self.subTest(hop=hop, direction=direction, change=change, side=side):
                    machine = self.switchable(hop, direction)
                    ended = machine.cutover(direction, at(change, side, "SIGKILL"))
                    self.assertEqual(ended.status, -signal.SIGKILL, ended.said)
                    started = change == "answer"
                    if started:
                        wait_until(machine.daemon, "the daemon that the killed run started")
                    self.assert_rests(machine, standing, serving=DIRECTIONS[direction][3] if started else None)
                    if hop == "ankurah-0.10":
                        StepsByHand(self, machine).finish(direction)

    def test_two_signals_that_come_together_are_undone_as_one(self):
        machine = self.switchable("ankurah-0.10", "forward")
        ended = machine.cutover("forward", at("exchange", "before", "SIGTERM"), at("exchange", "before", "SIGHUP"))
        self.assert_undone(machine, ended, CONVERTED)

    def test_an_undo_that_fails_leaves_what_the_steps_by_hand_finish_and_says_where_they_are(self):
        for hop, direction, change, before, _ in self.changes_of_the_undo():
            with self.subTest(hop=hop, direction=direction, change=change):
                machine = self.switchable(hop, direction)
                self.make_the_next_daemon_refuse(machine, direction)
                ended = machine.cutover(direction, at(change, "before", "failure", call=IN_THE_UNDO))
                self.assertEqual(ended.status, 2, ended.said)
                self.assertIn(f"THE UNDO FAILED: made to fail before the {change}", ended.said)
                self.assert_names_its_steps(machine, ended.said)
                self.assert_rests(machine, before)
                if hop == "ankurah-0.10":
                    StepsByHand(self, machine).finish(direction)

    def test_a_kill_between_any_two_changes_of_the_undo_leaves_what_the_steps_by_hand_finish(self):
        for hop, direction, change, before, after in self.changes_of_the_undo():
            for side, standing in self.kills(change, before, after, last="exchange"):
                with self.subTest(hop=hop, direction=direction, change=change, side=side):
                    machine = self.switchable(hop, direction)
                    self.make_the_next_daemon_refuse(machine, direction)
                    ended = machine.cutover(direction, at(change, side, "SIGKILL", call=IN_THE_UNDO))
                    self.assertEqual(ended.status, -signal.SIGKILL, ended.said)
                    self.assert_rests(machine, standing)
                    if hop == "ankurah-0.10":
                        StepsByHand(self, machine).finish(direction)

    def test_a_signal_during_the_undo_does_not_cut_it_short(self):
        for hop, direction, change, _, _ in self.changes_of_the_undo():
            with self.subTest(hop=hop, direction=direction, change=change):
                machine = self.switchable(hop, direction)
                self.make_the_next_daemon_refuse(machine, direction)
                ended = machine.cutover(direction, at(change, "before", "SIGTERM", call=IN_THE_UNDO))
                self.assert_undone(machine, ended, undone(direction))

    def kills(self, change, before, after, last):
        return [("before", before), ("after", after)] if change == last else [("before", before)]

    def changes(self):
        for hop in cutover.HOPS:
            for direction, (_, changes, _, _) in DIRECTIONS.items():
                for change, before, after in changes:
                    yield hop, direction, change, before, after

    def changes_of_the_undo(self):
        for hop in cutover.HOPS:
            for direction, (_, _, changes, _) in DIRECTIONS.items():
                for change, before, after in changes:
                    yield hop, direction, change, before, after

    def make_the_next_daemon_refuse(self, machine, direction):
        machine.faults = [f"{machine.new if direction == 'forward' else machine.old}:refuses"]


class RunsStoppedWhileTheToolWorks(CutoverTest):
    """The stand-in for the tool has a copy of the old folder with a daemon on it, a folder it is
    making and the judge at work, and clears them away only some time after it is told to end."""

    def start_and_wait_for_the_tool(self, hop, does):
        machine = self.switchable(hop, "forward")
        machine.converter_does = does
        script = machine.start_cutover("forward")
        self.addCleanup(script.stdout.close)
        wait_until((machine.record / "at-work.json").exists, "the tool to be at work")
        return machine, script, json.loads((machine.record / "at-work.json").read_text())

    def test_a_signal_leaves_nothing_of_the_tool(self):
        for received in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
            with self.subTest(signal=received.name):
                machine, script, tool = self.start_and_wait_for_the_tool("ankurah-0.10", "works")
                self.assertEqual(len(machine.leftovers()), 2)
                script.send_signal(received)
                said, _ = script.communicate(timeout=60)
                self.assertIn(f"received {received.name}: asked the hop's tool (pid {tool['pid']}) to end", said)
                self.assertEqual(machine.leftovers(), [])
                self.assertEqual([pid for pid in (tool["pid"], *tool["children"]) if is_running(pid)], [])
                self.assert_undone(machine, Ended(script.returncode, said), BEFORE_FORWARD)

    def test_a_signal_ends_a_tool_that_has_no_way_out_of_its_own(self):
        for hop in ("ankurah-main", "one-store"):
            with self.subTest(hop=hop):
                machine, script, tool = self.start_and_wait_for_the_tool(hop, "works")
                script.send_signal(signal.SIGTERM)
                said, _ = script.communicate(timeout=60)
                self.assertFalse(is_running(tool["pid"]))
                self.assert_undone(machine, Ended(script.returncode, said), BEFORE_FORWARD)

    def test_a_second_signal_kills_the_tool_and_says_where_what_it_left_is_cleared(self):
        machine, script, tool = self.start_and_wait_for_the_tool("ankurah-0.10", "never-ends")
        script.send_signal(signal.SIGTERM)
        said = ""
        while "asked the hop's tool" not in said:
            said += script.stdout.readline()
        script.send_signal(signal.SIGINT)
        said += script.communicate(timeout=60)[0]
        self.assertIn("received SIGTERM and then SIGINT, which killed the hop's tool", said)
        self.assertIn("at work a daemon on that copy and the judge", said)
        self.assert_names_its_steps(machine, said)
        self.assert_undone(machine, Ended(script.returncode, said), BEFORE_FORWARD)
        self.clear_and_go_forward(machine, tool)

    def test_what_is_left_when_the_script_and_its_tool_are_killed_is_cleared_by_hand(self):
        machine, script, tool = self.start_and_wait_for_the_tool("ankurah-0.10", "works")
        script.kill()
        script.wait()
        os.kill(tool["pid"], signal.SIGKILL)
        self.assert_rests(machine, BEFORE_FORWARD)
        self.clear_and_go_forward(machine, tool)

    def clear_and_go_forward(self, machine, tool):
        self.assertEqual(len(machine.leftovers()), 2)
        steps = StepsByHand(self, machine)
        self.assertEqual(sorted(steps.pids_still_running()), sorted(tool["children"]), "the daemon and the judge")
        for pid in steps.pids_still_running():
            os.kill(pid, signal.SIGKILL)
        wait_until(lambda: not any(map(is_running, tool["children"])), "the tool's children to end")
        steps.run("Clear what the converter left", pid=tool["pid"])
        self.assertEqual(machine.leftovers(), [])
        machine.converter_does = ""
        steps.finish("forward")

    def test_the_tool_goes_on_undisturbed_when_the_script_alone_is_killed(self):
        machine, script, tool = self.start_and_wait_for_the_tool("ankurah-0.10", "works")
        script.kill()
        script.wait()
        self.assert_rests(machine, BEFORE_FORWARD)
        steps = StepsByHand(self, machine)
        self.assertIn(tool["pid"], steps.pids_still_running())
        (machine.record / "finish").touch()
        wait_until(lambda: not is_running(tool["pid"]), "the tool to end")
        self.assertEqual(steps.pids_still_running(), [])
        self.assert_rests(machine, CONVERTED)
        machine.converter_does = ""
        steps.finish("forward")


class LocksThatAnotherHolds(CutoverTest):
    """A command that starts a daemon holds the one lock, and a daemon that serves the other. Whoever has
    either is not driven over."""

    def another_waits_for(self, machine, name):
        """A process that takes the lock `name` as soon as it is free, and keeps it."""
        takes = "import fcntl, sys, time; file = open(sys.argv[1], 'a'); print('waits', flush=True); fcntl.flock(file, fcntl.LOCK_EX); time.sleep(600)"
        another = subprocess.Popen([sys.executable, "-c", takes, machine.runtime / name], stdout=subprocess.PIPE, text=True)
        self.addCleanup(another.stdout.close)
        self.addCleanup(another.wait)
        self.addCleanup(another.kill)
        self.assertEqual(another.stdout.readline(), "waits\n")
        return another

    def test_a_run_ends_with_the_daemon_at_work_while_a_command_holds_the_bootstrap_lock(self):
        for direction, (before, _, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                daemon, another = machine.daemon(), self.another_waits_for(machine, "daemon.bootstrap.lock")
                wait_until(lambda: machine.lock_is_held("daemon.bootstrap.lock"), "the other process to have the lock")
                machine.limits = {"LOCK_WAIT": 1}
                ended = machine.cutover(direction)
                self.assertEqual(ended.status, 1, ended.said)
                self.assertRegex(ended.said, "the bootstrap lock at .* is held by another process")
                self.assertIn("nothing is switched over", ended.said)
                self.assertNotIn("stopping the daemon", ended.said)
                another.kill()
                another.wait()
                self.assert_rests(machine, before, serving="old" if incoming == "new" else "new")
                self.assertEqual(machine.daemon(), daemon)

    def test_a_run_switches_nothing_where_another_gets_the_lifetime_lock_as_the_daemon_ends(self):
        for direction, (before, _, _, _) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                another = self.another_waits_for(machine, "daemon.lock")
                ended = machine.cutover(direction)
                self.assertRegex(ended.said, "the lifetime lock at .* is held by another process")
                self.assertNotIn("backing up", ended.said)
                another.kill()
                another.wait()
                self.assert_undone(machine, ended, before)


class RunsThatFail(CutoverTest):
    def test_a_program_that_fails_leaves_nothing_switched(self):
        for hop in cutover.HOPS:
            for faults, converter_does, reason, standing in (
                ([("old", "backup-fails")], "", "this backup is made to fail", BEFORE_FORWARD),
                ([], "fails", "the conversion failed: this conversion is made to fail,\nfor a reason that has a line of its own", BEFORE_FORWARD),
                ([], "edits-the-index", "these files changed during the conversion, so nothing is switched; run it again: projects.toml", CONVERTED),
                ([("new", "refuses")], "", "the daemon it started exited with status 1", CONVERTED),
                ([("new", "silent")], "", "the daemon it started did not answer within 1 s", CONVERTED),
            ):
                with self.subTest(hop=hop, reason=reason):
                    machine = self.switchable(hop, "forward")
                    machine.faults, machine.converter_does = [f"{getattr(machine, build)}:{fault}" for build, fault in faults], converter_does
                    machine.limits = {"START_WAIT": 1} if ("new", "silent") in faults else {}
                    ended = machine.cutover("forward")
                    self.assertIn(reason, ended.said)
                    if converter_does == "edits-the-index":
                        self.assert_said_as_the_steps_by_hand_have_it("these files changed during the conversion", ended.said)
                    self.assert_undone(machine, ended, standing)

    def test_a_new_daemon_that_does_not_host_what_the_old_one_did_is_reported_and_stays(self):
        for direction, (_, changes, _, build) in DIRECTIONS.items():
            for fault, reason in (
                ("project-error", "could not open 1 project(s): this project is made not to open"),
                ("hosts-none", f"missing ['{PROJECT}']"),
                ("shrunk", f"counts shrank in {PROJECT}"),
                ("unreadable", "FAILED AFTER THE SWITCH"),
            ):
                with self.subTest(direction=direction, fault=fault):
                    machine = self.switchable("ankurah-0.10", direction)
                    machine.faults = [f"{machine.new if build == 'new' else machine.old}:{fault}"]
                    ended = machine.cutover(direction)
                    self.assertEqual(ended.status, 1, ended.said)
                    self.assertIn("FAILED AFTER THE SWITCH", ended.said)
                    self.assertIn(reason, ended.said)
                    self.assert_rests(machine, changes[-1][2], serving=build)

    def test_a_write_made_before_the_script_saw_the_daemon_answer_is_kept_by_the_undo(self):
        for hop in cutover.HOPS:
            for direction, incoming, written in (("forward", "data.new", "new"), ("back", "data.old", "old")):
                with self.subTest(hop=hop, direction=direction):
                    machine = self.switchable(hop, direction)
                    machine.faults = [f"{machine.new if written == 'new' else machine.old}:unseen"]
                    script = machine.start_cutover(direction)
                    wait_until(lambda: machine.serving_build() == written, "the daemon to answer")
                    machine.run_fwd("note", "written by a client")
                    script.send_signal(signal.SIGTERM)
                    said, _ = script.communicate(timeout=60)
                    self.assert_undone(machine, Ended(script.returncode, said), undone(direction))
                    layout = machine.new if direction == "forward" else machine.old
                    self.assertEqual(machine.store_in(machine.path(incoming), layout)["notes"], ["written by a client"])
                    self.assertIn(f"a daemon was started on {machine.path(incoming)}", said)
                    self.assertIn("never remove it", said)


class CallsWithoutAnAnswer(CutoverTest):
    """A call of fwd can hang as it ends, after it has printed, or fail as it starts. The run would
    then hold the locks for good, or end for a fault that a second call does not meet."""

    def test_a_call_that_only_reads_is_made_again(self):
        reads = {"old": ("status", "graph", "decisions"), "new": ("version-of-the-staged", "version", "status", "graph", "decisions")}
        # A status that fails says that no daemon answers, and a program that ends with an error does not run.
        no_second_call = ("status", "version-of-the-staged")
        for hop, fault in [(hop, "fails") for hop in cutover.HOPS] + [("ankurah-0.10", "hangs")]:
            with self.subTest(hop=hop, fault=fault):
                machine = self.switchable(hop, "forward")
                machine.limits = {"READ_LIMIT": 3, "START_WAIT": 9}
                machine.faults = [
                    f"{getattr(machine, build)}:{fault}-once-at-{call}"
                    for build, calls in reads.items() for call in calls if fault == "hangs" or call not in no_second_call
                ]
                ended = machine.cutover("forward")
                self.assertEqual(ended.status, 0, ended.said)
                self.assert_rests(machine, NEW_PAIR, serving="new")
                self.assertGreaterEqual(ended.said.count("(try 1 of 3)"), {"fails": 5, "hangs": 7}[fault])

    def test_a_call_that_never_ends_ends_the_run_by_the_way_out_of_its_step(self):
        for direction, (before, changes, _, incoming) in DIRECTIONS.items():
            outgoing = "old" if incoming == "new" else "new"
            for build, call, tries in [
                *((outgoing, call, 3) for call in ("status", "graph", "decisions")),
                *([("new", "version-of-the-staged", 3), ("old", "backup", 1)] if direction == "forward" else []),
                *((incoming, call, 3) for call in ("version", "status", "graph", "decisions")),
            ]:
                with self.subTest(direction=direction, build=build, call=call):
                    machine = self.switchable("ankurah-0.10", direction)
                    daemon = machine.daemon()
                    machine.limits = {"READ_LIMIT": 2, "BACKUP_LIMIT": 2, "START_WAIT": 6}
                    machine.faults = [f"{getattr(machine, build)}:hangs-at-{call}"]
                    ended = machine.cutover(direction)
                    self.assertEqual(ended.status, 1, ended.said)
                    self.assert_said_as_the_steps_by_hand_have_it("had not ended after", ended.said)
                    if (build, call) != (incoming, "status"):  # which is asked for as long as the daemon has to answer
                        self.assertEqual(ended.said.count(f"(try {tries} of 3)"), 1 if tries > 1 else 0, ended.said)
                    if build == outgoing and call != "backup" or call == "version-of-the-staged":
                        self.assertIn("does not run" if build == incoming else "nothing was changed, and the daemon was not stopped", ended.said)
                        self.assertNotIn("stopping the daemon", ended.said)
                        self.assertEqual(machine.daemon(), daemon)
                    elif call in ("graph", "decisions"):
                        self.assertIn("FAILED AFTER THE SWITCH", ended.said)
                        self.assert_rests(machine, changes[-1][2], serving=incoming)
                    else:
                        self.assert_undone(machine, ended, before if call == "backup" else undone(direction))

    def test_a_status_that_hangs_leaves_the_new_daemon_time_to_be_asked_again(self):
        machine = self.switchable("ankurah-0.10", "forward")
        machine.limits = {"START_WAIT": 15}
        machine.faults = [f"{machine.new}:hangs-once-at-status"]
        ended = machine.cutover("forward")
        self.assertEqual(ended.status, 0, ended.said)
        self.assertIn("had not ended after 5 s", ended.said)

    def test_a_failed_undo_says_what_stands_when_the_installed_build_does_not_answer(self):
        machine = self.switchable("ankurah-0.10", "forward")
        machine.limits = {"READ_LIMIT": 2}
        machine.faults = [f"{machine.new}:hangs-at-version"]
        ended = machine.cutover("forward", at("install", "before", "failure", call=IN_THE_UNDO))
        self.assertEqual(ended.status, 2, ended.said)
        self.assertIn(f"{machine.fwd} is a build that does not run", ended.said)
        self.assert_names_its_steps(machine, ended.said)
        self.assert_rests(machine, NEW_PAIR)

    def test_a_signal_while_a_call_hangs_is_no_missing_answer(self):
        machine = self.switchable("ankurah-0.10", "forward")
        machine.faults = [f"{machine.new}:hangs-at-version"]
        script = machine.start_cutover("forward")
        self.addCleanup(script.stdout.close)
        wait_until((machine.record / "hangs-at-version").exists, "the new build to hang")
        script.send_signal(signal.SIGTERM)
        said, _ = script.communicate(timeout=60)
        self.assertNotIn("(try", said)
        self.assert_undone(machine, Ended(script.returncode, said), CONVERTED)


class DaemonsThatAreSlowToEnd(CutoverTest):
    def daemon_with(self, fault, direction):
        machine = self.machine("ankurah-0.10", DIRECTIONS[direction][0])
        machine.faults = [f"{machine.old if direction == 'forward' else machine.new}:{fault}"]
        machine.start_daemon()
        return machine

    def test_a_daemon_that_ends_after_the_stop_command_gave_up_is_stopped(self):
        for direction, (_, changes, _, incoming) in DIRECTIONS.items():
            for fault, said in (("slow-to-end", "`fwd daemon stop` ended with status 1"), ("hangs-at-stop", "`fwd daemon stop` did not end")):
                with self.subTest(direction=direction, fault=fault):
                    machine = self.daemon_with(fault, direction)
                    ended = machine.cutover(direction)
                    self.assertEqual(ended.status, 0, ended.said)
                    self.assertIn(said, ended.said)
                    self.assert_rests(machine, changes[-1][2], serving=incoming)

    def test_a_daemon_that_never_ends_is_left_alone_and_nothing_is_switched(self):
        for direction, (before, _, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.daemon_with("never-ends", direction)
                daemon = machine.daemon()
                ended = machine.cutover(direction, stop_wait=2)
                self.assertEqual(ended.status, 1, ended.said)
                self.assert_said_as_the_steps_by_hand_have_it("was asked to stop, and its process is still there", ended.said)
                self.assertIn("is still there after 2 s", ended.said)
                self.assertIn("nothing is switched over", ended.said)
                self.assert_rests(machine, before, serving="old" if incoming == "new" else "new")
                self.assertEqual(machine.daemon(), daemon)
                self.assertNotIn("backing up", ended.said)
                if direction == "forward":
                    self.end_it_by_hand_and_go_forward(machine, daemon["pid"])

    def undone_with_a_daemon_that(self, fault, direction, stop_wait):
        """A run that starts a daemon which never answers and, once the undo asks it to end, has `fault`."""
        machine = self.switchable("ankurah-0.10", direction)
        incoming = machine.new if direction == "forward" else machine.old
        machine.limits = {"START_WAIT": 1}
        machine.faults = [f"{incoming}:silent", f"{incoming}:{fault}"]
        ended = machine.cutover(direction, stop_wait=stop_wait)
        self.assert_undone(machine, ended, undone(direction))
        self.assertIn(f"its process has {stop_wait} s, and is killed after that", ended.said)
        self.assertNotIn(True, [is_running(int(pid)) for pid in re.findall(r"it started \(pid (\d+)\)", ended.said)])
        return machine, ended

    def test_an_undo_kills_a_daemon_it_started_once_that_has_had_its_time_to_end(self):
        for direction in DIRECTIONS:
            with self.subTest(direction=direction):
                _, ended = self.undone_with_a_daemon_that("never-ends", direction, stop_wait=2)
                self.assertRegex(ended.said, r"killed the daemon it started \(pid \d+\), which had not ended after 2 s")

    def test_an_undo_waits_for_a_daemon_that_is_late_to_end_and_leaves_no_log_beside_the_original(self):
        machine, ended = self.undone_with_a_daemon_that("late-to-end", "back", stop_wait=60)
        self.assertNotIn("killed", ended.said.replace("is killed after that", ""))
        self.assertEqual(list(machine.path("data.old").glob("store.sqlite-*")), [])

    def end_it_by_hand_and_go_forward(self, machine, pid):
        log = machine.data / "store.sqlite-wal"
        os.kill(pid, signal.SIGKILL)
        wait_until(lambda: not is_running(pid), "the daemon that was killed")
        self.assertTrue(log.exists())
        machine.faults = []
        steps = StepsByHand(self, machine)
        self.assertEqual(steps.run("Fold in a write-ahead log").splitlines()[-1], "store.sqlite")
        self.assertFalse(log.exists())
        steps.finish("forward")


class StepsByHandWithoutAKill(CutoverTest):
    def test_the_limits_are_those_of_the_script(self):
        text = " ".join(BY_HAND.read_text().split())
        for words in (
            f"gives it more than {cutover.STOP_WAIT} seconds",
            f"gives one that only reads {cutover.READ_LIMIT} seconds and makes it {['once', 'twice', 'three times'][cutover.READ_TRIES - 1]}",
            f"the backup {cutover.BACKUP_LIMIT} seconds",
        ):
            self.assertIn(words, text)

    def test_the_undo_of_a_forward_puts_the_old_pair_back_from_each_state_of_the_switch(self):
        for standing in (FORWARD_EXCHANGED, FORWARD_RENAMED, FORWARD_COPIED, FORWARD_LINKED, NEW_PAIR):
            with self.subTest(standing=standing):
                machine = self.machine("ankurah-0.10", standing)
                steps = StepsByHand(self, machine)
                steps.run("Undo `forward`")
                self.assert_rests(machine, {"data": "original", "fwd": "old", "data.aside": "converted"})
                steps.check("old")

    def test_no_command_changes_a_folder_that_is_not_the_one_it_is_for(self):
        for heading, standing in (
            ("Finish `forward`", CONVERTED),
            ("Undo `forward`", CONVERTED),
            ("Finish `back`", NEW_PAIR),
            ("Move a converted folder aside", FORWARD_EXCHANGED),
        ):
            with self.subTest(heading=heading):
                machine = self.machine("ankurah-0.10", standing)
                self.assertIn("nothing changed", StepsByHand(self, machine).run(heading, does="nothing"))
                self.assertEqual(machine.standing(), standing)


if __name__ == "__main__":
    unittest.main()
