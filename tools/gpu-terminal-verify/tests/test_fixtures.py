import unittest

from support import load

fixtures = load('fixtures')


class Fixtures(unittest.TestCase):
    def test_gt2_four_canonical_fixtures_validate(self):
        self.assertEqual(fixtures.NAMES, tuple(fixtures.GENERATORS))
        for name in fixtures.NAMES:
            self.assertEqual(fixtures.validate(name, fixtures.render(name)), [], name)

    def test_gt2_flood_fixture_is_exactly_two_mib_and_deterministic(self):
        first = fixtures.render('flood_and_tui')
        self.assertEqual(len(first), 2 * 1024 * 1024)
        self.assertEqual(first, fixtures.render('flood_and_tui'))

    def test_gt2_validate_rejects_truncated_osc_and_missing_content(self):
        data = fixtures.render('osc_protocol').replace(b'\x1b]0;fixture window title\x1b\\', b'\x1b]0;fixture window title')
        errors = fixtures.validate('osc_protocol', data)
        self.assertTrue(any('escape' in error for error in errors), errors)
        self.assertTrue(any('missing' in error for error in fixtures.validate('unicode_bidi_emoji', b'plain')))

    def test_gt2_validate_rejects_invalid_utf8(self):
        self.assertIn('UTF-8', fixtures.validate('ligatures_and_styles', b'\xff\xfe')[0])

    def test_gt2_cli_writes_each_fixture_and_validates(self):
        import pathlib
        import tempfile
        with tempfile.TemporaryDirectory() as out:
            self.assertEqual(fixtures.main(['--out-dir', out, '--validate']), 0)
            self.assertEqual(sorted(p.stem for p in pathlib.Path(out).glob('*.vt')), sorted(fixtures.NAMES))


if __name__ == '__main__':
    unittest.main()
