#!/usr/bin/env python3
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent


def load(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / f'loop/{name}.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


retired = load('retired')


def issue(body, reason='not_planned'):
    return dict(title='A test case', body=body, state_reason=reason)


class Settled(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        (Path(self.dir.name) / 'scenarios').mkdir()
        (Path(self.dir.name) / 'scenarios/ui.md').write_text('**U83 Still here.** Then it holds.\n')

    def settled(self, *args):
        return retired.settled(issue(*args), self.dir.name)

    def test_l23_an_issue_closed_as_not_planned_whose_scenarios_main_retired_is_settled(self):
        self.assertTrue(self.settled('Scenarios: U9634a'))

    def test_l23_one_scenario_still_on_main_or_none_named_or_another_close_reason_is_not_settled(self):
        self.assertFalse(self.settled('Scenarios: U9634a, U83'))
        self.assertFalse(self.settled('No ids here.'))
        self.assertFalse(self.settled('Scenarios: U9634a', 'completed'))
        self.assertFalse(self.settled(None))


class Built(unittest.TestCase):
    def test_l23_a_bot_close_as_not_planned_of_a_retired_scenario_is_neither_reopened_nor_struck(self):
        builder = load('builder')
        current = dict(issue('Scenarios: U9634a'), state='closed', closed_by=dict(type='Bot'))
        with patch.object(builder.orders, 'gh', side_effect=lambda *args: [] if args[:2] == ('pr', 'list') else current), \
                patch.object(builder, 'call') as call:
            builder.built(1, 'U1', True, json.dumps({}), 'https://run/1')
        call.assert_not_called()


if __name__ == '__main__':
    unittest.main()
