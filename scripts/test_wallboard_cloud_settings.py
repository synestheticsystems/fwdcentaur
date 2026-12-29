"""The presentation settings the hosted wallboard's bundle carries (deploy/wallboard-cloud/wallboard-config.json)
are settings of the contract the page reads them by (deploy/wallboard/wallboard-contract.json)."""
import json
from pathlib import Path
import sys
import unittest

REPO = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(REPO / 'deploy/wallboard'))
import settings  # noqa: E402

HOSTED = json.loads((REPO / 'deploy/wallboard-cloud/wallboard-config.json').read_text())


class HostedSettings(unittest.TestCase):
    def test_the_contract_accepts_each_setting_as_it_is_written(self):
        def carried(written, read):
            for name, value in written.items():
                # The contract passes over a name it does not define, so a misspelt setting would be
                # left unused without a word.
                self.assertIn(name, read, 'the contract defines it')
                if isinstance(value, dict):
                    carried(value, read[name])
                else:
                    self.assertEqual(value, read[name], name)

        carried(HOSTED, settings.validate_settings(HOSTED))

    def test_a_task_in_any_status_the_wallboard_can_show_is_shown(self):
        # No one chooses statuses on a hosted display, so one the contract gains must be chosen here.
        self.assertEqual(HOSTED['statuses'], settings.CONTRACT['properties']['statuses']['enum'])


if __name__ == '__main__':
    unittest.main()
