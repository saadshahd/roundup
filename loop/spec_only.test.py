#!/usr/bin/env python3
import importlib.util
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location('spec_only', ROOT / 'loop/spec_only.py')
spec_only = importlib.util.module_from_spec(spec)
spec.loader.exec_module(spec_only)


class SpecOnlyPr(unittest.TestCase):
    """L125: a PR that changes only scenarios/ closes no Issue."""

    # PR #8124 (2026-11-28): its one file and the line of its body that closed #8081 with no UI built.
    PR_8124_FILES = ['scenarios/pad-walk.md']
    PR_8124_BODY = 'U8081: Pad walk arrows.\n\nScenarios: U8081, U8081b\nCloses #8081\n'

    def test_l125_a_scenarios_only_pr_that_closes_an_issue_fails(self):
        message = spec_only.violation(self.PR_8124_FILES, self.PR_8124_BODY)
        self.assertIn('#8081', message)

    def test_l125_every_closing_keyword_form_fails(self):
        for line in ('Fixes #7', 'resolved: #7', 'CLOSED saadshahd/roundup#7',
                     'closes https://github.com/saadshahd/roundup/issues/7'):
            with self.subTest(line=line):
                self.assertTrue(spec_only.violation(['scenarios/a.md', 'scenarios/b.md'], line))

    def test_l125_a_scenarios_only_pr_that_refs_passes(self):
        self.assertIsNone(spec_only.violation(self.PR_8124_FILES, 'Scenarios: U8081\nRefs #8081\n'))

    def test_l125_a_pr_that_changes_code_may_close(self):
        self.assertIsNone(spec_only.violation(self.PR_8124_FILES + ['apps/desktop/src/a.tsx'], self.PR_8124_BODY))

    def test_l125_an_empty_diff_may_close(self):
        self.assertIsNone(spec_only.violation([], 'Closes #8081'))

    def test_l125_a_path_that_only_contains_scenarios_is_code(self):
        self.assertIsNone(spec_only.violation(['apps/scenarios/a.md'], 'Closes #1'))

    def test_l125_a_scenarios_only_pr_closing_mode_specify_passes_and_mixed_names_non_specify(self):
        def check(_repo, number):
            return number == '10475'

        self.assertIsNone(spec_only.violation(self.PR_8124_FILES, 'Scenarios: SB14\nCloses #10475\n', check))
        message = spec_only.violation(self.PR_8124_FILES, 'Closes #10475\nFixes #8081\n', check)
        self.assertIn('#8081', message)
        self.assertNotIn('#10475', message)


if __name__ == '__main__':
    unittest.main()
