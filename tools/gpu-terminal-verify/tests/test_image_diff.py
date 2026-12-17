import os
import tempfile
import unittest

from support import load, painted, solid

image_diff = load('image_diff')
BLUE = (0, 0, 80, 255)
WHITE = (255, 255, 255, 255)


class Diff(unittest.TestCase):
    def test_gt2_png_round_trip_keeps_pixels(self):
        image = painted(image_diff, solid(image_diff, 5, 4, BLUE), (1, 1, 2, 2), WHITE)
        back = image_diff.decode_png(image_diff.encode_png(image))
        self.assertEqual((back.width, back.height, back.rgba), (5, 4, image.rgba))

    def test_gt2_decode_applies_row_filters(self):
        import struct
        import zlib
        raw = b'\x01' + bytes([10, 0, 0, 5, 0, 0]) + b'\x02' + bytes([1, 1, 1, 1, 1, 1])
        body = struct.pack('>IIBBBBB', 2, 2, 8, 2, 0, 0, 0)
        png = image_diff.SIGNATURE + image_diff.chunk(b'IHDR', body) + image_diff.chunk(b'IDAT', zlib.compress(raw)) + image_diff.chunk(b'IEND', b'')
        image = image_diff.decode_png(png)
        self.assertEqual(image.pixel(0, 0), (10, 0, 0, 255))
        self.assertEqual(image.pixel(1, 0), (15, 0, 0, 255))
        self.assertEqual(image.pixel(1, 1), (16, 1, 1, 255))

    def test_gt2_diff_passes_identical_and_fails_a_changed_region_with_bbox(self):
        golden = solid(image_diff, 20, 10, BLUE)
        same, _ = image_diff.compare(golden, golden, 0)
        self.assertEqual(same, [])
        actual = painted(image_diff, golden, (4, 2, 3, 2), WHITE)
        changed, total = image_diff.compare(golden, actual, 2)
        self.assertEqual((len(changed), total), (6, 200))
        self.assertEqual(image_diff.bounding_box(changed), [4, 2, 3, 2])

    def test_gt2_diff_tolerates_small_channel_noise(self):
        golden = solid(image_diff, 4, 4, BLUE)
        noisy = solid(image_diff, 4, 4, (1, 0, 81, 255))
        self.assertEqual(image_diff.compare(golden, noisy, 2)[0], [])

    def test_gt2_diff_cli_exit_codes_and_diff_png(self):
        with tempfile.TemporaryDirectory() as tmp:
            paths = {name: os.path.join(tmp, f'{name}.png') for name in ('golden', 'good', 'bad', 'small', 'out')}
            golden = solid(image_diff, 20, 10, BLUE)
            for name, image in (('golden', golden), ('good', golden), ('bad', painted(image_diff, golden, (0, 0, 10, 10), WHITE)), ('small', solid(image_diff, 5, 5, BLUE))):
                open(paths[name], 'wb').write(image_diff.encode_png(image))
            self.assertEqual(image_diff.main(['diff', paths['golden'], paths['good']]), 0)
            self.assertEqual(image_diff.main(['diff', paths['golden'], paths['bad'], '--diff-out', paths['out']]), 1)
            self.assertEqual(image_diff.main(['diff', paths['golden'], paths['small']]), 1)
            self.assertEqual(image_diff.main(['diff', paths['golden'], os.path.join(tmp, 'missing.png')]), 2)
            marked = image_diff.load(paths['out'])
            self.assertEqual(marked.pixel(0, 0), (255, 0, 0, 255))

    def test_gt2_inspect_reports_ink_and_pixel(self):
        image = painted(image_diff, solid(image_diff, 30, 10, BLUE), (10, 3, 4, 2), WHITE)
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, 'i.png')
            open(path, 'wb').write(image_diff.encode_png(image))
            result = image_diff.run_inspect(image_diff.build_parser().parse_args(['inspect', path, '--at', '10,3']))
        self.assertEqual((result['ink_pixels'], result['ink_bbox'], result['at']), (8, [10, 3, 4, 2], [255, 255, 255, 255]))


class Occlusion(unittest.TestCase):
    def args(self, rect, **extra):
        argv = ['occlusion', 'b', 's', '--name', 'Find', '--rect', rect]
        for key, value in extra.items():
            argv += [f'--{key.replace("_", "-")}', str(value)]
        return image_diff.build_parser().parse_args(argv)

    def run_with(self, base, state, args):
        with tempfile.TemporaryDirectory() as tmp:
            args.base, args.state = os.path.join(tmp, 'b.png'), os.path.join(tmp, 's.png')
            open(args.base, 'wb').write(image_diff.encode_png(base))
            open(args.state, 'wb').write(image_diff.encode_png(state))
            return image_diff.run_occlusion(args)

    def test_gt3_html_surface_painted_over_the_metal_frame_passes(self):
        base = solid(image_diff, 100, 60, BLUE)
        state = painted(image_diff, base, (20, 5, 40, 10), WHITE)
        result = self.run_with(base, state, self.args('20,5,40,10'))
        self.assertTrue(result['ok'], result)
        self.assertEqual(result['painted'], 1.0)

    def test_gt3_surface_that_never_painted_fails_as_showing_through(self):
        base = solid(image_diff, 100, 60, BLUE)
        result = self.run_with(base, base, self.args('20,5,40,10'))
        self.assertFalse(result['ok'])
        self.assertIn('shows through', result['reasons'][0])

    def test_gt3_change_outside_the_named_rect_fails(self):
        base = solid(image_diff, 100, 60, BLUE)
        state = painted(image_diff, painted(image_diff, base, (20, 5, 40, 10), WHITE), (80, 40, 10, 10), WHITE)
        result = self.run_with(base, state, self.args('20,5,40,10'))
        self.assertFalse(result['ok'])
        self.assertIn('outside the rect', result['reasons'][0])

    def test_gt3_rect_outside_the_capture_is_rejected(self):
        base = solid(image_diff, 50, 50, BLUE)
        self.assertFalse(self.run_with(base, base, self.args('40,40,20,20'))['ok'])

    def test_gt3_malformed_rect_is_an_argument_error(self):
        with self.assertRaises(SystemExit):
            self.args('1,2,3')


if __name__ == '__main__':
    unittest.main()
