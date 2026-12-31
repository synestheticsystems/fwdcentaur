"""What cutover.py does with a call of fwd that does not end or that fails once, and with a daemon that is
slow to end or never does."""

import os
import re
import signal
from datetime import datetime, timedelta

from cutover_run.hops import HOPS
from cutover_testing.case import CutoverTest, IN_THE_UNDO, at, undone
from cutover_testing.machine import GIVES_UP_AFTER, PROJECT, Ended, is_running, wait_until
from cutover_testing.states import CONVERTED, DIRECTIONS, NEW_PAIR, OLD_PAIR
from cutover_testing.steps_by_hand import StepsByHand


class CallsWithoutAnAnswer(CutoverTest):
    """A call of fwd can hang as it ends, after it has printed, or fail as it starts. The run would
    then hold the locks for good, or end for a fault that a second call does not meet."""

    def test_a_call_that_only_reads_is_made_again(self):
        reads = {"old": ("status", "graph", "decisions"), "new": ("version-of-the-staged", "version", "status", "graph", "decisions")}
        # A status that fails says that no daemon answers, and a program that ends with an error does not run.
        no_second_call = ("status", "version-of-the-staged")
        for hop, fault in [(hop, "fails") for hop in HOPS] + [("ankurah-0.10", "hangs")]:
            with self.subTest(hop=hop, fault=fault):
                machine = self.switchable(hop, "forward")
                machine.limits = {"READ_LIMIT": 3}
                machine.faults = [
                    f"{getattr(machine, build)}:{fault}-once-at-{call}"
                    for build, calls in reads.items() for call in calls if fault == "hangs" or call not in no_second_call
                ]
                ended = machine.cutover("forward", start_wait=9)
                self.assertEqual(ended.status, 0, ended.said)
                self.assert_rests(machine, NEW_PAIR, serving="new")
                self.assertGreaterEqual(ended.said.count("(try 1 of 3)"), {"fails": 5, "hangs": 7}[fault])

    def test_a_call_that_never_ends_ends_the_run_by_the_way_out_of_its_step(self):
        # The seconds each call has. The one that hangs uses them up at every try. The others have no more either, and
        # where a busy machine makes one of them take longer, the run ends at that one or tells of its tries too.
        limit = 5
        for direction, (before, changes, _, incoming) in DIRECTIONS.items():
            outgoing = "old" if incoming == "new" else "new"
            of_a_forward = (("old", "graph", 3), ("old", "decisions", 3), ("new", "version-of-the-staged", 3), ("old", "backup", 1))
            for build, call, tries in [
                (outgoing, "status", 3),
                *(of_a_forward if direction == "forward" else ()),
                *((incoming, call, 3) for call in ("version", "status", "graph", "decisions")),
            ]:
                with self.subTest(direction=direction, build=build, call=call):
                    machine = self.switchable("ankurah-0.10", direction)
                    daemon = machine.daemon()
                    machine.limits = {"READ_LIMIT": limit, "BACKUP_LIMIT": limit}
                    machine.faults = [f"{getattr(machine, build)}:hangs-at-{call}"]
                    ended = machine.cutover(direction, start_wait=3 * limit)  # a third of which each status of its daemon has
                    self.assertEqual(ended.status, 1, ended.said)
                    self.assert_has_a_row_by_hand(direction, "had not ended after", ended.said)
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

    def test_a_back_goes_past_a_count_that_never_ends(self):
        for call in ("graph", "decisions"):
            with self.subTest(call=call):
                machine = self.switchable("ankurah-0.10", "back")
                machine.limits = {"READ_LIMIT": 2}
                machine.faults = [f"{machine.new}:hangs-at-{call}"]
                ended = machine.cutover("back")
                self.assertEqual(ended.status, 0, ended.said)
                self.assertRegex(ended.said, rf"\] to read: {PROJECT} is not counted, .* had not ended after 2 s, and was killed\n")
                self.assert_said_as_the_steps_by_hand_have_it("had not ended after", ended.said, "Check what the daemon hosts")
                self.assert_rests(machine, OLD_PAIR, serving="old")

    def test_a_status_that_hangs_leaves_the_new_daemon_time_to_be_asked_again(self):
        machine = self.switchable("ankurah-0.10", "forward")
        machine.faults = [f"{machine.new}:hangs-once-at-status"]
        ended = machine.cutover("forward", start_wait=15)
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
        said, _ = script.communicate(timeout=GIVES_UP_AFTER)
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

    def test_a_stop_that_asked_the_daemon_nothing_is_asked_for_again(self):
        for direction, (_, changes, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.daemon_with("fails-once-at-stop", direction)
                ended = machine.cutover(direction, stop_wait=20)
                self.assertEqual(ended.status, 0, ended.said)
                self.assertEqual(re.findall(r"\] `fwd daemon stop` (.*)", ended.said), ["ended with status 0: stopped"])
                self.assert_rests(machine, changes[-1][2], serving=incoming)

    def test_a_daemon_that_no_stop_reached_is_not_said_to_have_been_asked(self):
        for direction, (before, _, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.daemon_with("fails-at-stop", direction)
                daemon = machine.daemon()
                ended = machine.cutover(direction, stop_wait=2)
                self.assertEqual(ended.status, 1, ended.said)
                self.assertNotIn("was asked to stop", ended.said)
                self.assertRegex(ended.said, r"FAILED: no `fwd daemon stop` .* this call is made to fail")
                self.assert_has_a_row_by_hand(direction, "is known to have reached the daemon", ended.said)
                self.assert_rests(machine, before, serving="old" if incoming == "new" else "new")
                self.assertEqual(machine.daemon(), daemon)

    def test_a_daemon_that_never_ends_is_left_alone_and_nothing_is_switched(self):
        for direction, (before, _, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.daemon_with("never-ends", direction)
                daemon = machine.daemon()
                machine.limits = {"ASK_AGAIN": 1}  # so that the last of its stops says that it reached no daemon
                ended = machine.cutover(direction, stop_wait=4)
                self.assertEqual(ended.status, 1, ended.said)
                self.assertIn("`fwd daemon stop` stopped nothing", ended.said)
                self.assert_has_a_row_by_hand(direction, "was asked to stop, and its process is still there", ended.said)
                self.assertIn("is still there after 4 s", ended.said)
                self.assertIn("nothing is switched over", ended.said)
                self.assert_rests(machine, before, serving="old" if incoming == "new" else "new")
                self.assertEqual(machine.daemon(), daemon)
                self.assertNotIn("backing up", ended.said)
                if direction == "forward":
                    self.end_it_by_hand_and_go_forward(machine, daemon["pid"])

    def undone_with_a_daemon_that(self, fault, direction, stop_wait):
        """A run that starts a daemon which listens, though no answer of it comes, and which has `fault` once the undo
        asks it to end. The run stands still until that daemon listens, since a signal before then ends any at once."""
        machine = self.switchable("ankurah-0.10", direction)
        incoming = machine.new if direction == "forward" else machine.old
        machine.faults = [f"{incoming}:unseen", f"{incoming}:{fault}"]
        ended = machine.cutover_while(
            direction, "answer", lambda: wait_until(machine.daemon, "the daemon it started to listen"), stop_wait=stop_wait, start_wait=1,
        )
        self.assert_undone(machine, ended, undone(direction))
        self.assert_has_a_row_by_hand(direction, "the daemon it started did not answer within", ended.said)
        self.assertIn(f"its process has {stop_wait} s, and is killed after that", ended.said)
        self.assertNotIn(True, [is_running(int(pid)) for pid in re.findall(r"it started \(pid (\d+)\)", ended.said)])
        return machine, ended

    def test_an_undo_kills_a_daemon_it_started_once_that_has_had_its_time_to_end(self):
        for direction in DIRECTIONS:
            with self.subTest(direction=direction):
                machine, ended = self.undone_with_a_daemon_that("never-ends", direction, stop_wait=2)
                self.assertRegex(ended.said, r"killed the daemon it started \(pid \d+\), which had not ended after 2 s")
                log = machine.path("data.new") / "store-0.10.sqlite-wal" if direction == "forward" else machine.path("data.old") / "store.sqlite-wal"
                self.assertIn(f"{log} belongs with its database", ended.said)

    def test_an_undo_waits_for_a_daemon_that_is_late_to_end_and_leaves_no_log_beside_the_original(self):
        machine, ended = self.undone_with_a_daemon_that("late-to-end", "back", stop_wait=60)
        # Before its undo the run kills each `fwd daemon status` that does not end in a third of its start wait, and says so.
        of_the_undo = ended.said.partition("asked the daemon it started")[2]
        self.assertRegex(of_the_undo, r"\] ended the daemon it started \(pid \d+\)\n")
        # That the daemon was late shows only between these two lines: a busy machine makes the whole run long as well.
        # The stand-in takes 12 s to end, and a second is left to a clock that is being set. The lines give no date.
        asked, gone = (
            datetime.strptime(time, "%H:%M:%S.%f")
            for time in re.findall(r"\[([\d:.]+)\] (?:asked|ended) the daemon it started", ended.said)
        )
        self.assertGreater((gone - asked) % timedelta(days=1), timedelta(seconds=11), ended.said)
        self.assertNotIn("killed", of_the_undo.replace("is killed after that", ""))
        self.assertEqual(list(machine.path("data.old").glob("store.sqlite-*")), [])
        self.assertNotIn("belongs with its database", ended.said)

    def end_it_by_hand_and_go_forward(self, machine, pid):
        log = machine.data / "store.sqlite-wal"
        os.kill(pid, signal.SIGKILL)
        wait_until(lambda: not is_running(pid), "the daemon that was killed")
        self.assertTrue(log.exists())
        machine.faults = []
        steps = StepsByHand(self, machine)
        self.assertEqual(steps.run("Fold in a write-ahead log").splitlines()[-1], "store.sqlite")
        self.assertFalse(log.exists())
        steps.run_again("forward")
