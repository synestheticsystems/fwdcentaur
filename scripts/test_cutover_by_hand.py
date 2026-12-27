"""The commands of cutover-ankurah-0.10-by-hand.md where no run was killed, and the limits that it names."""

import cutover
from cutover_testing.case import CutoverTest
from cutover_testing.states import CONVERTED, FORWARD_COPIED, FORWARD_EXCHANGED, FORWARD_LINKED, FORWARD_RENAMED, NEW_PAIR
from cutover_testing.steps_by_hand import BY_HAND, StepsByHand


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
