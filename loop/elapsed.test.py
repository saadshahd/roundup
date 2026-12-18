import io
import json
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import elapsed  # noqa: E402


class Elapsed(unittest.TestCase):
    def hook(self, home, now):
        out = io.StringIO()
        with redirect_stdout(out):
            self.assertEqual(elapsed.main(['1500'], home, now), 0)
        return out.getvalue()

    def test_l23_the_clock_speaks_into_additional_context_at_most_once_per_interval(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            (home / 'clock').write_text('1000')
            self.assertEqual(self.hook(home, 1100), '')
            said = self.hook(home, 1300)
            self.assertEqual(json.loads(said), dict(hookSpecificOutput=dict(hookEventName='PostToolUse', additionalContext='elapsed 300s of 1500s')))
            self.assertEqual(self.hook(home, 1400), '')
            self.assertEqual(self.hook(home, 1599), '')
            self.assertIn('elapsed 600s of 1500s', self.hook(home, 1600))

    def test_l23_a_clock_that_cannot_be_read_prints_nothing_and_never_fails_the_hook(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(self.hook(Path(tmp), 5000), '')
            Path(tmp, 'clock').write_text('not a number')
            self.assertEqual(self.hook(Path(tmp), 5000), '')


if __name__ == '__main__':
    unittest.main()
