#!/usr/bin/env python3
import argparse
import base64
import re
import sys
from pathlib import Path

ESC = '\x1b'
ST = ESC + '\\'
FLOOD_BYTES = 2 * 1024 * 1024
NAMES = ('ligatures_and_styles', 'unicode_bidi_emoji', 'osc_protocol', 'flood_and_tui')


def sgr(*codes):
    return f'{ESC}[{";".join(str(code) for code in codes)}m'


def ligatures_and_styles():
    reset = sgr(0)
    lines = ['-> => == != <= >= <> |> <| :: ++ -- && || /* */ // ... www ===  !== fi fl ffi']
    for name, code in (('bold', 1), ('faint', 2), ('italic', 3), ('underline', 4), ('blink', 5), ('inverse', 7), ('strike', 9)):
        lines.append(f'{sgr(code)}{name}{reset} plain')
    lines.append(f'{ESC}[4:3mcurly{reset} {ESC}[4:2mdouble{reset} {ESC}[58;2;255;0;0m{ESC}[4mred underline{reset}')
    lines.append(''.join(f'{sgr(30 + i)}{i}{reset}' for i in range(8)) + ''.join(f'{sgr(90 + i)}{i}{reset}' for i in range(8)))
    lines.append(''.join(f'{sgr(48, 5, 16 + i * 6)} {reset}' for i in range(36)))
    lines.append(''.join(f'{sgr(48, 2, i * 8, 255 - i * 8, 128)} {reset}' for i in range(32)))
    lines.append('┌──┬──┐ ┏━━┳━━┓ ╔══╦══╗ ╭──╮')
    lines.append('│  │  │ ┃  ┃  ┃ ║  ║  ║ │  │')
    lines.append('├──┼──┤ ┣━━╋━━┫ ╠══╬══╣ ╰──╯')
    lines.append('└──┴──┘ ┗━━┻━━┛ ╚══╩══╝ ▀▄█▌▐░▒▓')
    return '\r\n'.join(lines) + '\r\n'


def unicode_bidi_emoji():
    lines = [
        'Arabic: مرحبا بالعالم 123 abc',
        'Hebrew: שלום עולם abc',
        'Mixed: abc مرحبا def שלום ghi',
        f'Isolates: a ⁧مرحبا⁩ b ⁦abc⁩ c',
        'CJK: 日本語のテキスト 中文字符 한국어 テスト',
        'Wide cells: 全角ＡＢＣ半角ABC',
        'Emoji: 😀 🎉 🚀 👍🏽 🇯🇵 🇺🇸 ❤️ ⭐',
        'ZWJ: 👨‍👩‍👧‍👦 👩🏽‍💻 🏳️‍🌈',
        'Combining: é ä ñ ก็ ำ',
    ]
    return '\r\n'.join(lines) + '\r\n'


def kitty_image():
    pixels = bytes([255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255])
    payload = base64.b64encode(pixels).decode()
    return f'{ESC}_Ga=T,f=24,s=2,v=2,c=4,r=2,i=7,q=2;{payload}{ST}'


def osc_protocol():
    b64 = lambda text: base64.b64encode(text.encode()).decode()
    parts = [
        f'{ESC}]0;fixture window title{ST}',
        f'{ESC}]2;fixture title two{ST}',
        f'{ESC}]7;file://localhost/tmp/roundup-fixture{ST}',
        f'{ESC}]133;A{ST}$ echo hi\r\n{ESC}]133;C{ST}hi\r\n{ESC}]133;D;0{ST}',
        f'{ESC}]133;A{ST}$ false\r\n{ESC}]133;C{ST}{ESC}]133;D;1{ST}',
        f'{ESC}]7501;state=working:app=fixture{ST}',
        f'{ESC}]7501;state=blocked:kind=auth:app=fixture:msg={b64("Sign in required")}{ST}',
        f'{ESC}]7503;picture;path={b64("/tmp/roundup-fixture/shot.png")}{ST}',
        f'{ESC}]52;c;{b64("clipboard write")}{ST}',
        f'{ESC}]52;c;?{ST}',
        f'{ESC}]10;?{ST}{ESC}]11;?{ST}{ESC}[c{ESC}[>q{ESC}[>c{ESC}[6n{ESC}[?996n',
        '\r\n',
        kitty_image(),
        '\r\nafter image\r\n',
    ]
    return ''.join(parts)


def flood_and_tui():
    out = []
    size = 0
    index = 0
    while size < FLOOD_BYTES - 4096:
        line = f'{sgr(31 + index % 6)}line {index:07d}{sgr(0)} ' + ('0123456789abcdef' * 4) + '\r\n'
        out.append(line)
        size += len(line)
        index += 1
    out.append(f'{ESC}[?1049h{ESC}[2J{ESC}[H')
    cols, rows = 120, 40
    out.append('┌' + '─' * (cols - 2) + '┐')
    for row in range(2, rows):
        out.append(f'{ESC}[{row};1H│{ESC}[{row};{cols}H│')
    out.append(f'{ESC}[{rows};1H└' + '─' * (cols - 2) + '┘')
    out.append(f'{ESC}[2;3H{sgr(7)} roundup tui {sgr(0)}{ESC}[20;40H{ESC}[?25l')
    text = ''.join(out)
    pad = FLOOD_BYTES - len(text.encode())
    return text + ESC + '[3;3H' + 'x' * (pad - 6)


GENERATORS = {
    'ligatures_and_styles': ligatures_and_styles,
    'unicode_bidi_emoji': unicode_bidi_emoji,
    'osc_protocol': osc_protocol,
    'flood_and_tui': flood_and_tui,
}

OSC = re.compile(rb'\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)')
APC = re.compile(rb'\x1b_[^\x1b]*\x1b\\')
CSI = re.compile(rb'\x1b\[[0-9:;<=>?]*[ -/]*[@-~]')

REQUIRED = {
    'ligatures_and_styles': ('┌──┬──┐', '=>', '\x1b[4:3m'),
    'unicode_bidi_emoji': ('مرحبا', '日本語', '👨‍👩‍👧‍👦'),
    'osc_protocol': ('\x1b]133;D;0', '\x1b]7501;', '\x1b]7503;', '\x1b]52;', '\x1b_Ga=T'),
    'flood_and_tui': ('\x1b[?1049h', '┌', 'roundup tui'),
}


def validate(name, data):
    errors = []
    try:
        text = data.decode('utf-8')
    except UnicodeDecodeError as error:
        return [f'{name}: not valid UTF-8: {error}']
    stripped = APC.sub(b'', OSC.sub(b'', CSI.sub(b'', data)))
    leftover = stripped.find(b'\x1b')
    if leftover >= 0:
        errors.append(f'{name}: unterminated or malformed escape near byte {leftover}: {stripped[leftover:leftover + 8]!r}')
    for token in REQUIRED[name]:
        if token not in text:
            errors.append(f'{name}: missing {token!r}')
    if name == 'flood_and_tui' and len(data) != FLOOD_BYTES:
        errors.append(f'{name}: {len(data)} bytes, want {FLOOD_BYTES}')
    return errors


def render(name):
    return GENERATORS[name]().encode('utf-8')


def main(argv=None):
    parser = argparse.ArgumentParser(description='Canonical VT fixtures for the native GPU Terminal')
    parser.add_argument('--out-dir', type=Path)
    parser.add_argument('--stdout', choices=NAMES)
    parser.add_argument('--validate', action='store_true')
    args = parser.parse_args(argv)
    if not (args.out_dir or args.stdout or args.validate):
        parser.error('one of --out-dir, --stdout or --validate is required')
    if args.stdout:
        sys.stdout.buffer.write(render(args.stdout))
    if args.out_dir:
        args.out_dir.mkdir(parents=True, exist_ok=True)
        for name in NAMES:
            (args.out_dir / f'{name}.vt').write_bytes(render(name))
            print(args.out_dir / f'{name}.vt', file=sys.stderr)
    if args.validate:
        errors = [error for name in NAMES for error in validate(name, render(name))]
        for error in errors:
            print(error, file=sys.stderr)
        return 1 if errors else 0
    return 0


if __name__ == '__main__':
    sys.exit(main())
