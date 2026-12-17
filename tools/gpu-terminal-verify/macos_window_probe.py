#!/usr/bin/env python3
import argparse
import json
import platform
import subprocess
import sys

JXA = (
    "ObjC.import('CoreGraphics');"
    "var l=ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly,0)));"
    "JSON.stringify(l)"
)


def parse_windows(raw):
    windows = []
    for index, row in enumerate(raw):
        bounds = row.get('kCGWindowBounds') or {}
        windows.append({
            'id': row.get('kCGWindowNumber'),
            'owner': row.get('kCGWindowOwnerName', ''),
            'name': row.get('kCGWindowName', ''),
            'layer': row.get('kCGWindowLayer', 0),
            'order': index,
            'rect': [bounds.get('X', 0), bounds.get('Y', 0), bounds.get('Width', 0), bounds.get('Height', 0)],
        })
    return windows


def overlap(a, b):
    w = min(a[0] + a[2], b[0] + b[2]) - max(a[0], b[0])
    h = min(a[1] + a[3], b[1] + b[3]) - max(a[1], b[1])
    return max(w, 0) * max(h, 0)


def covered_by(windows, target):
    return [w for w in windows if w['order'] < target['order'] and w['id'] != target['id'] and overlap(w['rect'], target['rect']) > 0]


def matching(windows, owner):
    return [w for w in windows if owner.lower() in w['owner'].lower() and w['layer'] == 0 and w['rect'][2] > 0]


def check_bounds(pane, metal, dpr, metal_in_pixels, tolerance):
    expected = [round(v * dpr) for v in pane]
    actual = [round(v) for v in metal] if metal_in_pixels else [round(v * dpr) for v in metal]
    deltas = [a - e for a, e in zip(actual, expected)]
    problems = []
    for label, delta in zip(('x', 'y', 'width', 'height'), deltas):
        if abs(delta) > tolerance:
            problems.append(f'{label} is {delta:+d} px from the pane (tolerance {tolerance})')
    return {'ok': not problems, 'expected_backing_px': expected, 'metal_backing_px': actual, 'deltas': deltas, 'problems': problems}


def recipe(app, out_dir):
    return [
        'cua-driver --version',
        f'cua-driver list_windows --app {app}',
        f'cua-driver screenshot --app {app} --out {out_dir}/base.png',
        f'cua-driver click --app {app} --on terminal-pane',
        f'python3 tools/gpu-terminal-verify/macos_window_probe.py list --owner {app}',
        f'cua-driver resize --app {app} --size 1100x700',
        f'python3 tools/gpu-terminal-verify/macos_window_probe.py check-bounds --pane X,Y,W,H --metal X,Y,W,H --dpr 2 --metal-backing-px',
        f'cua-driver key --app {app} cmd+f',
        f'cua-driver screenshot --app {app} --out {out_dir}/find.png',
        f'python3 tools/gpu-terminal-verify/image_diff.py occlusion {out_dir}/base.png {out_dir}/find.png --name Find --rect X,Y,W,H',
        f'cua-driver key --app {app} escape',
    ]


def read_windows():
    if platform.system() != 'Darwin':
        raise OSError('macos_window_probe reads CGWindowList and runs only on macOS')
    done = subprocess.run(['osascript', '-l', 'JavaScript', '-e', JXA], capture_output=True, text=True, timeout=30)
    if done.returncode != 0:
        raise OSError(f'osascript failed: {done.stderr.strip()}')
    return parse_windows(json.loads(done.stdout))


def pick(windows, owner):
    found = matching(windows, owner)
    if not found:
        raise LookupError(f'no on-screen window owned by {owner!r}')
    return found[0]


def parse_floats(text):
    values = [float(part) for part in text.split(',')]
    if len(values) != 4:
        raise argparse.ArgumentTypeError(f'expected x,y,w,h, got {text!r}')
    return values


def main(argv=None):
    parser = argparse.ArgumentParser(description='Read-only macOS window probe for the native GPU Terminal')
    commands = parser.add_subparsers(dest='command', required=True)
    listing = commands.add_parser('list')
    listing.add_argument('--owner', required=True)
    capture = commands.add_parser('capture')
    capture.add_argument('--owner', required=True)
    capture.add_argument('--out', required=True)
    bounds = commands.add_parser('check-bounds')
    bounds.add_argument('--pane', type=parse_floats, required=True)
    bounds.add_argument('--metal', type=parse_floats, required=True)
    bounds.add_argument('--dpr', type=float, default=1.0)
    bounds.add_argument('--metal-backing-px', action='store_true')
    bounds.add_argument('--tolerance', type=int, default=1)
    steps = commands.add_parser('recipe')
    steps.add_argument('--app', required=True)
    steps.add_argument('--out-dir', required=True)
    args = parser.parse_args(argv)
    try:
        if args.command == 'check-bounds':
            result = check_bounds(args.pane, args.metal, args.dpr, args.metal_backing_px, args.tolerance)
            print(json.dumps(result))
            return 0 if result['ok'] else 1
        if args.command == 'recipe':
            print('\n'.join(recipe(args.app, args.out_dir)))
            return 0
        windows = read_windows()
        target = pick(windows, args.owner)
        covers = covered_by(windows, target)
        if args.command == 'list':
            print(json.dumps({'window': target, 'covered_by': [{'owner': w['owner'], 'rect': w['rect']} for w in covers], 'valid': not covers}))
            return 0 if not covers else 2
        subprocess.run(['screencapture', '-x', '-o', '-l', str(target['id']), args.out], check=True, timeout=30)
        print(json.dumps({'window': target, 'out': args.out, 'valid': not covers}))
        return 0 if not covers else 2
    except (OSError, LookupError, subprocess.SubprocessError, ValueError) as error:
        print(json.dumps({'error': str(error)}))
        return 2


if __name__ == '__main__':
    sys.exit(main())
