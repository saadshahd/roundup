import unittest

from support import load

probe = load('macos_window_probe')

ROWS = [
    {'kCGWindowNumber': 9, 'kCGWindowOwnerName': 'Chrome', 'kCGWindowLayer': 0, 'kCGWindowBounds': {'X': 100, 'Y': 100, 'Width': 300, 'Height': 300}},
    {'kCGWindowNumber': 5, 'kCGWindowOwnerName': 'roundup', 'kCGWindowName': 'roundup', 'kCGWindowLayer': 0, 'kCGWindowBounds': {'X': 0, 'Y': 0, 'Width': 800, 'Height': 600}},
    {'kCGWindowNumber': 6, 'kCGWindowOwnerName': 'Notes', 'kCGWindowLayer': 0, 'kCGWindowBounds': {'X': 900, 'Y': 0, 'Width': 50, 'Height': 50}},
]


class Probe(unittest.TestCase):
    def test_gt3_window_list_names_the_window_covering_the_app(self):
        windows = probe.parse_windows(ROWS)
        target = probe.pick(windows, 'ROUNDUP')
        self.assertEqual(target['id'], 5)
        self.assertEqual([w['owner'] for w in probe.covered_by(windows, target)], ['Chrome'])

    def test_gt3_window_behind_the_app_does_not_cover_it(self):
        windows = probe.parse_windows(ROWS[1:])
        self.assertEqual(probe.covered_by(windows, probe.pick(windows, 'roundup')), [])

    def test_gt3_missing_window_is_a_lookup_error(self):
        with self.assertRaises(LookupError):
            probe.pick(probe.parse_windows(ROWS), 'absent')

    def test_gt3_metal_backing_matching_pane_times_dpr_passes(self):
        result = probe.check_bounds([240, 80, 960, 640], [480, 160, 1920, 1280], 2.0, True, 1)
        self.assertTrue(result['ok'])
        self.assertEqual(result['expected_backing_px'], [480, 160, 1920, 1280])

    def test_gt3_backing_size_not_scaled_by_dpr_fails_with_the_axis(self):
        result = probe.check_bounds([240, 80, 960, 640], [240, 80, 960, 640], 2.0, True, 1)
        self.assertFalse(result['ok'])
        self.assertTrue(any(p.startswith('width') for p in result['problems']))

    def test_gt3_metal_rect_in_points_is_scaled_before_comparing(self):
        self.assertTrue(probe.check_bounds([10, 10, 100, 50], [10, 10, 100, 50], 2.0, False, 0)['ok'])

    def test_gt3_check_bounds_cli_exit_code_and_recipe_text(self):
        self.assertEqual(probe.main(['check-bounds', '--pane', '0,0,10,10', '--metal', '0,0,20,20', '--dpr', '2', '--metal-backing-px']), 0)
        self.assertEqual(probe.main(['check-bounds', '--pane', '0,0,10,10', '--metal', '0,0,10,10', '--dpr', '2', '--metal-backing-px']), 1)
        steps = probe.recipe('roundup', '/tmp/x')
        self.assertTrue(any(step.startswith('cua-driver') for step in steps))
        self.assertTrue(any('occlusion' in step for step in steps))


if __name__ == '__main__':
    unittest.main()
