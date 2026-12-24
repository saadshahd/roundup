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
            if args[:2] == ('issue', 'view'):
                return dict(title='Order', body='Mode: implement')
            return [list(files)]

        view = dict(number=9, state='OPEN', headRefOid=HEAD, isDraft=False, isCrossRepository=False, body='Refs #1\n')
        with (tempfile.TemporaryDirectory() as root, patch.object(builder, 'ROOT', Path(root)),
              patch.object(builder, 'view', lambda pr: view), patch.object(builder, 'carried', lambda *_: False),
              patch.object(builder.orders, 'gh', gh), patch.object(builder.orders, 'marked', lambda *_: [])):
            return builder.review_task(9, HEAD)

    def test_l24_a_scenarios_only_pr_is_reviewed_as_a_specification(self):
        said, _ = self.task(dict(filename='scenarios/a.md')).split('The work order:')
        self.assertIn(spec_review.SPECIFICATION, said)

    def test_l24_a_pr_that_also_changes_code_is_reviewed_as_code(self):
        for files in ([dict(filename='scenarios/a.md'), dict(filename='loop/a.py')],
                      [dict(filename='scenarios/a.md', previous_filename='loop/a.py')], []):
            with self.subTest(files=files):
                self.assertNotIn(spec_review.SPECIFICATION, self.task(*files))


if __name__ == '__main__':
    unittest.main()
