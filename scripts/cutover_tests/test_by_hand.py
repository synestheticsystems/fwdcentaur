"""The commands of cutover-ankurah-0.10-by-hand.md where no run was killed, and the limits that it names."""

import os
import re
import signal
import subprocess
import threading

from cutover_run.machine import START_WAIT, STOP_WAIT
from cutover_run.steps.directions import BACKUP_LIMIT
from cutover_run.system.locks import LOCK_WAIT
from cutover_run.system.programs import READ_LIMIT, READ_TRIES
from cutover_testing.case import CutoverTest
from cutover_testing.machine import is_running, wait_until
from cutover_testing.states import (
    BACK_EXCHANGED, BACK_RENAMED, BEFORE_FORWARD, CONVERTED, DIRECTIONS, FORWARD_COPIED, FORWARD_EXCHANGED, FORWARD_LINKED,
    FORWARD_RENAMED, NEW_PAIR,
)
from cutover_testing.steps_by_hand import BY_HAND, StepsByHand


class StepsByHandWithoutAKill(CutoverTest):
    def test_the_limits_are_those_of_the_script(self):
        text = " ".join(BY_HAND.read_text().split())
        for words in (
            f"`--stop-wait` gives it more than {STOP_WAIT} seconds",
            f"`--start-wait` gives it more than {START_WAIT} seconds",
            f"gives one that only reads {READ_LIMIT} seconds and makes it {['once', 'twice', 'three times'][READ_TRIES - 1]}",
            f"the backup {BACKUP_LIMIT} seconds",
            f"for each lock {LOCK_WAIT} seconds at most",
        ):
            self.assertIn(words, text)

    def test_whatever_sends_a_person_on_names_a_heading_of_the_file(self):
        text = BY_HAND.read_text()
        headings = re.findall(r"^##+ (.*)$", text, re.MULTILINE)
        places = {re.sub(r"[^a-z0-9 -]", "", heading.lower()).replace(" ", "-") for heading in headings}
        self.assertLessEqual(set(re.findall(r"\]\(#(.*?)\)", text)), places)

    def test_the_undo_of_a_forward_puts_the_old_pair_back_from_each_state_of_the_switch(self):
        for standing in (FORWARD_EXCHANGED, FORWARD_RENAMED, FORWARD_COPIED, FORWARD_LINKED, NEW_PAIR):
            with self.subTest(standing=standing):
                machine = self.machine("ankurah-0.10", standing)
                steps = StepsByHand(self, machine)
                steps.run("Undo `forward`")
                self.assert_rests(machine, {"data": "original", "fwd": "old", "data.aside": "converted"})
                steps.check("old")

    def test_the_undo_of_a_forward_stops_a_daemon_that_answers_and_goes_no_further_under_another(self):
        machine = self.machine("ankurah-0.10", NEW_PAIR)
        for runtime in (machine.runtime, machine.another_runtime):
            machine.start_daemon(FWD_RUNTIME_DIR=str(runtime))
        steps = StepsByHand(self, machine)
        self.assertIn("another runtime folder", steps.run("Undo `forward`", does="nothing"))
        self.assert_rests(machine, NEW_PAIR)
        os.kill(machine.daemon(machine.another_runtime)["pid"], signal.SIGTERM)
        wait_until(lambda: not machine.daemon(machine.another_runtime), "the other daemon to end")
        machine.start_daemon()
        steps.run("Undo `forward`")
        self.assert_rests(machine, {"data": "original", "fwd": "old", "data.aside": "converted"})

    def test_the_undo_of_a_forward_gets_through_while_sessions_go_on_starting_the_old_build(self):
        machine = self.machine("ankurah-0.10", FORWARD_RENAMED)
        # The command gives up, and lets go of the one lock, long before the daemon that it started, which has the other.
        env, undone = machine.env(STAND_IN_FAULTS=f"{machine.old}:tries-for-long,{machine.old}:start-gives-up"), threading.Event()

        def call_fwd_again_and_again():
            while not undone.is_set():
                subprocess.run([machine.fwd, "graph", "--all"], env=env, capture_output=True, timeout=60)

        session = threading.Thread(target=call_fwd_again_and_again)
        session.start()
        self.addCleanup(session.join)
        self.addCleanup(undone.set)
        wait_until(lambda: machine.lock_is_held("daemon.lock"), "a daemon of the old build to try the converted folder")
        said = StepsByHand(self, machine).run("Undo `forward`")
        self.assertEqual(machine.standing(), {"data": "original", "fwd": "old", "data.aside": "converted"})
        self.assertLess(said.index("holding the bootstrap lock"), said.index("holding the lifetime lock"))

    def test_the_log_of_a_daemon_that_was_killed_is_folded_in_though_a_start_gives_up_before_the_daemon_answers(self):
        machine = self.switchable("ankurah-0.10", "forward")
        killed, log = machine.daemon()["pid"], machine.data / "store.sqlite-wal"
        os.kill(killed, signal.SIGKILL)
        wait_until(lambda: not is_running(killed), "the daemon that was killed")
        self.assertTrue(log.exists())
        machine.faults = [f"{machine.old}:tries-for-long", f"{machine.old}:start-gives-up"]
        said = StepsByHand(self, machine).run("Fold in a write-ahead log", complains=True)
        self.assertEqual(said.splitlines()[-1], "store.sqlite")
        self.assert_rests(machine, BEFORE_FORWARD)

    def test_a_new_store_in_the_original_folder_is_moved_aside_whole_once_nothing_has_it_open(self):
        machine = self.machine("ankurah-0.10")
        stray = {name: f"what is in {name}" for name in ("store-0.10.sqlite", "store-0.10.sqlite-wal", "store-0.10.sqlite-shm")}
        for name, text in stray.items():
            (machine.data / name).write_text(text)
        steps = StepsByHand(self, machine)
        with open(machine.data / "store-0.10.sqlite-wal"):
            self.assertIn(f" {os.getpid()} ", steps.run("Move a stray new store aside", does="nothing"))
        steps.run("Move a stray new store aside")
        self.assertEqual(sorted(path.name for path in machine.data.iterdir()), ["projects.toml", "store.sqlite"])
        (aside,) = machine.data.parent.glob("fwd.stray-*")
        self.assertEqual({path.name: path.read_text() for path in aside.iterdir()}, stray)
        self.assertEqual(machine.standing(), {"data": "original", "fwd": "old"})

    def test_a_finish_stops_at_the_first_command_that_fails_and_goes_on_from_there_once_that_is_mended(self):
        for direction, standing, taken in (
            ("forward", FORWARD_EXCHANGED, "data.old"),
            ("forward", FORWARD_RENAMED, "fwd.old"),
            ("back", BACK_EXCHANGED, "data.new"),
            ("back", BACK_RENAMED, "fwd.new"),
        ):
            with self.subTest(direction=direction, taken=taken):
                machine = self.machine("ankurah-0.10", standing)
                steps = StepsByHand(self, machine)
                # A link that leads nowhere: the block finds nothing under the name, and cannot give the name either.
                machine.path(taken).symlink_to(machine.home / "nowhere")
                steps.run(f"Finish `{direction}`", complains=True)
                self.assertEqual(machine.standing(), standing)
                machine.path(taken).unlink()
                steps.finish(direction)

    def test_no_command_changes_a_folder_that_is_not_the_one_it_is_for(self):
        for heading, standing in (
            ("Finish `forward`", CONVERTED),
            ("Undo `forward`", CONVERTED),
            ("Finish `back`", NEW_PAIR),
            ("Move a converted folder aside", FORWARD_EXCHANGED),
            ("Move a stray new store aside", NEW_PAIR),
        ):
            with self.subTest(heading=heading):
                machine = self.machine("ankurah-0.10", standing)
                self.assertIn("nothing changed", StepsByHand(self, machine).run(heading, does="nothing"))
                self.assertEqual(machine.standing(), standing)
