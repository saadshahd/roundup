#!/usr/bin/env python3
import argparse
import json
import struct
import sys
import zlib

SIGNATURE = b'\x89PNG\r\n\x1a\n'
CHANNELS = {0: 1, 2: 3, 4: 2, 6: 4}


class Image:
    def __init__(self, width, height, rgba):
        self.width = width
        self.height = height
        self.rgba = rgba

    def pixel(self, x, y):
        offset = (y * self.width + x) * 4
        return tuple(self.rgba[offset:offset + 4])


def predictor(a, b, c):
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    return b if pb <= pc else c


def unfilter(raw, width, height, bpp):
    stride = width * bpp
    rows = []
    previous = bytearray(stride)
    position = 0
    for _ in range(height):
        kind = raw[position]
        line = bytearray(raw[position + 1:position + 1 + stride])
        if len(line) != stride:
            raise ValueError('truncated PNG image data')
        position += 1 + stride
        for i in range(stride):
            left = line[i - bpp] if i >= bpp else 0
            up = previous[i]
            corner = previous[i - bpp] if i >= bpp else 0
            if kind == 1:
                line[i] = (line[i] + left) & 255
            elif kind == 2:
                line[i] = (line[i] + up) & 255
            elif kind == 3:
                line[i] = (line[i] + (left + up) // 2) & 255
            elif kind == 4:
                line[i] = (line[i] + predictor(left, up, corner)) & 255
            elif kind != 0:
                raise ValueError(f'unknown PNG filter {kind}')
        rows.append(line)
        previous = line
    return rows


def decode_png(data):
    if not data.startswith(SIGNATURE):
        raise ValueError('not a PNG file')
    position = len(SIGNATURE)
    header = None
    palette = None
    idat = bytearray()
    while position + 8 <= len(data):
        length, kind = struct.unpack('>I4s', data[position:position + 8])
        body = data[position + 8:position + 8 + length]
        position += 12 + length
        if kind == b'IHDR':
            header = struct.unpack('>IIBBBBB', body)
        elif kind == b'PLTE':
            palette = body
        elif kind == b'IDAT':
            idat += body
        elif kind == b'IEND':
            break
    if header is None or not idat:
        raise ValueError('PNG has no header or image data')
    width, height, depth, color, _, _, interlace = header
    if depth != 8 or interlace != 0 or (color not in CHANNELS and color != 3):
        raise ValueError(f'unsupported PNG (depth {depth}, colour type {color}, interlace {interlace}): need 8-bit, non-interlaced')
    bpp = 1 if color == 3 else CHANNELS[color]
    rows = unfilter(zlib.decompress(bytes(idat)), width, height, bpp)
    rgba = bytearray()
    for line in rows:
        for x in range(width):
            px = line[x * bpp:(x + 1) * bpp]
            if color == 6:
                rgba += px
            elif color == 2:
                rgba += px + b'\xff'
            elif color == 0:
                rgba += px * 3 + b'\xff'
            elif color == 4:
                rgba += px[:1] * 3 + px[1:]
            else:
                if palette is None:
                    raise ValueError('palette PNG without PLTE')
                rgba += palette[px[0] * 3:px[0] * 3 + 3] + b'\xff'
    return Image(width, height, bytes(rgba))


def chunk(kind, body):
    return struct.pack('>I', len(body)) + kind + body + struct.pack('>I', zlib.crc32(kind + body))


def encode_png(image):
    stride = image.width * 4
    raw = b''.join(b'\x00' + image.rgba[y * stride:(y + 1) * stride] for y in range(image.height))
    return SIGNATURE + chunk(b'IHDR', struct.pack('>IIBBBBB', image.width, image.height, 8, 6, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b'')


def load(path):
    with open(path, 'rb') as handle:
        return decode_png(handle.read())


def parse_rect(text):
    try:
        x, y, w, h = (int(part) for part in text.split(','))
    except ValueError:
        raise argparse.ArgumentTypeError(f'rect must be x,y,w,h integers, got {text!r}')
    if w <= 0 or h <= 0 or x < 0 or y < 0:
        raise argparse.ArgumentTypeError(f'rect must be positive and inside the image, got {text!r}')
    return x, y, w, h


def within(rect, x, y):
    return rect is not None and rect[0] <= x < rect[0] + rect[2] and rect[1] <= y < rect[1] + rect[3]


def differs(a, b, tolerance):
    return max(abs(p - q) for p, q in zip(a, b)) > tolerance


def compare(first, second, tolerance, rect=None):
    changed = []
    inside = 0
    for y in range(first.height):
        for x in range(first.width):
            if rect is not None and not within(rect, x, y):
                continue
            inside += 1
            if differs(first.pixel(x, y), second.pixel(x, y), tolerance):
                changed.append((x, y))
    return changed, inside


def bounding_box(points):
    if not points:
        return None
    xs = [p[0] for p in points]
    ys = [p[1] for p in points]
    return [min(xs), min(ys), max(xs) - min(xs) + 1, max(ys) - min(ys) + 1]


def write_diff(path, first, second, changed):
    marks = set(changed)
    out = bytearray()
    for y in range(first.height):
        for x in range(first.width):
            if (x, y) in marks:
                out += b'\xff\x00\x00\xff'
            else:
                r, g, b, _ = first.pixel(x, y)
                gray = (r + g + b) // 3 // 3 + 170
                out += bytes((gray, gray, gray, 255))
    with open(path, 'wb') as handle:
        handle.write(encode_png(Image(first.width, first.height, bytes(out))))


def same_size(first, second):
    return (first.width, first.height) == (second.width, second.height)


def run_diff(args):
    first, second = load(args.golden), load(args.actual)
    if not same_size(first, second):
        result = {'ok': False, 'reason': f'size {second.width}x{second.height} differs from golden {first.width}x{first.height}'}
    else:
        changed, total = compare(first, second, args.tolerance)
        ratio = len(changed) / total
        result = {'ok': ratio <= args.max_ratio, 'changed': len(changed), 'total': total, 'ratio': ratio, 'max_ratio': args.max_ratio, 'bbox': bounding_box(changed)}
        if args.diff_out:
            write_diff(args.diff_out, first, second, changed)
    return result


def run_occlusion(args):
    base, state = load(args.base), load(args.state)
    if not same_size(base, state):
        return {'ok': False, 'name': args.name, 'reason': 'base and state capture sizes differ'}
    x, y, w, h = args.rect
    if x + w > base.width or y + h > base.height:
        return {'ok': False, 'name': args.name, 'reason': f'rect {x},{y},{w},{h} lies outside the {base.width}x{base.height} capture'}
    changed, _ = compare(base, state, args.tolerance)
    in_rect = [p for p in changed if within(args.rect, *p)]
    outside = [p for p in changed if not within(args.rect, *p)]
    painted = len(in_rect) / (w * h)
    outside_ratio = len(outside) / (base.width * base.height - w * h) if base.width * base.height > w * h else 0.0
    reasons = []
    if painted < args.min_painted:
        reasons.append(f'{args.name} painted {painted:.3f} of its rect, need at least {args.min_painted}: the Metal frame shows through')
    if outside_ratio > args.max_outside:
        reasons.append(f'{outside_ratio:.4f} of the pixels outside the rect changed, at most {args.max_outside}')
    if args.diff_out:
        write_diff(args.diff_out, base, state, changed)
    return {'ok': not reasons, 'name': args.name, 'painted': painted, 'outside_changed': outside_ratio, 'reasons': reasons}


def run_inspect(args):
    image = load(args.image)
    rect = args.rect or (0, 0, image.width, image.height)
    x, y, w, h = rect
    if x + w > image.width or y + h > image.height:
        return {'ok': False, 'reason': f'rect {x},{y},{w},{h} lies outside the {image.width}x{image.height} image'}
    colors = {}
    for py in range(y, y + h):
        for px in range(x, x + w):
            colors[image.pixel(px, py)] = colors.get(image.pixel(px, py), 0) + 1
    background = max(colors, key=colors.get)
    ink = [(px, py) for py in range(y, y + h) for px in range(x, x + w) if differs(image.pixel(px, py), background, args.tolerance)]
    result = {'ok': True, 'width': image.width, 'height': image.height, 'rect': list(rect), 'distinct_colors': len(colors), 'background': list(background), 'ink_pixels': len(ink), 'ink_bbox': bounding_box(ink)}
    if args.at:
        ax, ay = args.at
        result['at'] = list(image.pixel(ax, ay)) if ax < image.width and ay < image.height else None
    return result


def parse_point(text):
    x, y = (int(part) for part in text.split(','))
    return x, y


def build_parser():
    parser = argparse.ArgumentParser(description='PNG diff, occlusion and inspection for GPU Terminal captures')
    commands = parser.add_subparsers(dest='command', required=True)
    diff = commands.add_parser('diff')
    diff.add_argument('golden')
    diff.add_argument('actual')
    diff.add_argument('--tolerance', type=int, default=2)
    diff.add_argument('--max-ratio', type=float, default=0.001)
    diff.add_argument('--diff-out')
    diff.set_defaults(run=run_diff)
    occlusion = commands.add_parser('occlusion')
    occlusion.add_argument('base')
    occlusion.add_argument('state')
    occlusion.add_argument('--name', required=True)
    occlusion.add_argument('--rect', type=parse_rect, required=True)
    occlusion.add_argument('--tolerance', type=int, default=2)
    occlusion.add_argument('--min-painted', type=float, default=0.02)
    occlusion.add_argument('--max-outside', type=float, default=0.0)
    occlusion.add_argument('--diff-out')
    occlusion.set_defaults(run=run_occlusion)
    inspect = commands.add_parser('inspect')
    inspect.add_argument('image')
    inspect.add_argument('--rect', type=parse_rect)
    inspect.add_argument('--at', type=parse_point)
    inspect.add_argument('--tolerance', type=int, default=2)
    inspect.set_defaults(run=run_inspect)
    return parser


def main(argv=None):
    args = build_parser().parse_args(argv)
    try:
        result = args.run(args)
    except (OSError, ValueError, zlib.error) as error:
        print(json.dumps({'ok': False, 'error': str(error)}))
        return 2
    print(json.dumps(result))
    return 0 if result['ok'] else 1


if __name__ == '__main__':
    sys.exit(main())
