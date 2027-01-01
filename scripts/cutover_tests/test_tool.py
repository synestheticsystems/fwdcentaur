"""What is left when cutover.py or the hop's tool is stopped while the tool works."""

import json
import os
import re
import signal

from cutover_testing.case import CutoverTest
from cutover_testing.machine import GIVES_UP_AFTER, Ended, is_running, wait_until
from cutover_testing.states import BEFORE_FORWARD, CONVERTED
from cutover_testing.steps_by_hand import StepsByHand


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

    def test_the_look_whether_the_conversion_goes_on_lists_the_tool_and_its_judge_with_their_processor_time(self):
        machine, script, tool = self.start_and_wait_for_the_tool("ankurah-0.10", "works")
        looked = StepsByHand(self, machine).run("When the conversion does not end")
        _, judge = tool["children"]
        self.assertEqual(sorted(map(int, re.findall(r"^ *(\d+) +[\d:.]+ ", looked, re.MULTILINE))), sorted([tool["pid"], judge]), looked)
        script.terminate()
        script.communicate(timeout=GIVES_UP_AFTER)

    def test_a_signal_leaves_nothing_of_the_tool(self):
        for received in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
            with self.subTest(signal=received.name):
                machine, script, tool = self.start_and_wait_for_the_tool("ankurah-0.10", "works")
                self.assertEqual(len(machine.leftovers()), 2)
                script.send_signal(received)
                said, _ = script.communicate(timeout=GIVES_UP_AFTER)
                self.assertIn(f"received {received.name}: asked the hop's tool (pid {tool['pid']}) to end", said)
                self.assert_has_a_row_by_hand("forward", f"received {received.name}", said)
                self.assertEqual(machine.leftovers(), [])
                self.assertEqual([pid for pid in (tool["pid"], *tool["children"]) if is_running(pid)], [])
                self.assert_undone(machine, Ended(script.returncode, said), BEFORE_FORWARD)

    def test_a_signal_ends_a_tool_that_has_no_way_out_of_its_own(self):
        for hop in ("ankurah-main", "one-store"):
            with self.subTest(hop=hop):
                machine, script, tool = self.start_and_wait_for_the_tool(hop, "works")
                script.send_signal(signal.SIGTERM)
                said, _ = script.communicate(timeout=GIVES_UP_AFTER)
                self.assertFalse(is_running(tool["pid"]))
                self.assertNotIn("which killed the hop's tool", said)
                self.assert_undone(machine, Ended(script.returncode, said), BEFORE_FORWARD)

    def test_a_second_signal_kills_the_tool_and_says_where_what_it_left_is_cleared(self):
        machine, script, tool = self.start_and_wait_for_the_tool("ankurah-0.10", "never-ends")
        script.send_signal(signal.SIGTERM)
        said = ""
        while "asked the hop's tool" not in said:
            said += script.stdout.readline()
        script.send_signal(signal.SIGINT)
        said += script.communicate(timeout=GIVES_UP_AFTER)[0]
        self.assertIn("received SIGTERM and then SIGINT, which killed the hop's tool", said)
        self.assert_has_a_row_by_hand("forward", "which killed the hop's tool", said)
        self.assertIn("at work a daemon on that copy and the judge", said)
        self.assert_names_its_steps(machine, said)
        self.assert_undone(machine, Ended(script.returncode, said), BEFORE_FORWARD)
        self.clear_and_go_forward(machine, tool)

    def test_a_tool_that_another_kills_while_it_cleans_up_after_a_signal_leaves_what_is_said_and_cleared(self):
        machine, script, tool = self.start_and_wait_for_the_tool("ankurah-0.10", "never-ends")
        script.send_signal(signal.SIGTERM)
        said = ""
        while "asked the hop's tool" not in said:
            said += script.stdout.readline()
        os.kill(tool["pid"], signal.SIGKILL)
        said += script.communicate(timeout=GIVES_UP_AFTER)[0]
        self.assertIn("FAILED: received SIGTERM and another sent the tool a SIGKILL, which killed the hop's tool", said)
        self.assert_has_a_row_by_hand("forward", "which killed the hop's tool", said)
        self.assert_undone(machine, Ended(script.returncode, said), BEFORE_FORWARD)
        self.clear_and_go_forward(machine, tool)

    def test_a_tool_that_another_asks_to_end_clears_up_and_the_run_is_only_made_again(self):
        machine, script, tool = self.start_and_wait_for_the_tool("ankurah-0.10", "works")
        os.kill(tool["pid"], signal.SIGTERM)
        said, _ = script.communicate(timeout=GIVES_UP_AFTER)
        self.assertEqual(machine.leftovers(), [])
        self.assert_has_a_row_by_hand("forward", "the run was asked to end before it was done", said)
        self.assert_undone(machine, Ended(script.returncode, said), BEFORE_FORWARD)
        machine.converter_does = ""
        StepsByHand(self, machine).run_again("forward")

    def test_a_tool_that_another_kills_is_no_refusal_and_what_it_left_is_cleared(self):
        machine, script, tool = self.start_and_wait_for_the_tool("ankurah-0.10", "works")
        os.kill(tool["pid"], signal.SIGKILL)
        said, _ = script.communicate(timeout=GIVES_UP_AFTER)
        self.assertIn("SIGKILL, which killed the hop's tool", said)
        self.assertNotIn("a store was refused", said)
        self.assertIn("the hop's tool said on its error stream: this conversion takes its time\n", said)
        self.assert_has_a_row_by_hand("forward", "which killed the hop's tool", said)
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
        machine.converter_does = ""
        steps.finish("forward", "conversion")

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
        steps.finish("forward", "conversion")
