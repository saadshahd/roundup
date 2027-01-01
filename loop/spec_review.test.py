import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import builder
import spec_review

HEAD = 'a' * 40


class SpecReview(unittest.TestCase):
    def task(self, *files):
        def gh(*args):
            if args[1].endswith('/issues/1'):
                return dict(title='Order', body='Mode: implement', user=dict(login='saadshahd'))
            return [list(files)]

        view = dict(number=9, state='OPEN', headRefOid=HEAD, isDraft=False, isCrossRepository=False, author=dict(login='app/claude'), body='Refs #1\nScenarios: U1\n')
        with (tempfile.TemporaryDirectory() as root, patch.object(builder, 'ROOT', Path(root)),
              patch.object(builder, 'view', lambda pr: view), patch.object(builder, 'carried', lambda *_: False),
              patch.object(builder.orders, 'gh', gh), patch.object(builder.orders, 'marked', lambda *_: [])):
            (Path(root) / 'scenarios').mkdir()
            (Path(root) / 'scenarios/a.md').write_text('**U1 one.** Given a Door.\n')
            return builder.review_task(9, HEAD)

    def test_l24_a_scenarios_only_pr_is_reviewed_as_a_specification(self):
        said, _ = self.task(dict(filename='scenarios/a.md')).split('The work order:')
        self.assertIn(spec_review.SPECIFICATION, said)

    def test_l24_a_pr_with_a_file_outside_scenarios_or_no_file_gets_the_unchanged_task(self):
        unchanged = (f'Review PR #9, head {HEAD}.\nScenarios: U1\n\nThe work order:\n\nOrder\n\nMode: implement\n'
                     '\nThe scenarios, as `main` holds them:\n\nFrom `scenarios/a.md`:\n\n**U1 one.** Given a Door.')
        for files in ([dict(filename='scenarios/a.md'), dict(filename='loop/a.py')],
                      [dict(filename='scenarios/a.md', previous_filename='loop/a.py')], [dict(filename='loop/a.py')], []):
            with self.subTest(files=files):
                self.assertEqual(self.task(*files), unchanged)


if __name__ == '__main__':
    unittest.main()
