"""A TUI that starts reading late: input written before bracketed paste is on is lost, as in the real OpenCode and agy.

Environment: FAKE_SLOW_TUI_PROMPT_LOG a file path: after FAKE_SLOW_TUI_DELAY_MS (default 0) drops what was typed,
turns bracketed paste on, replays
the recorded reports and appends what it reads to the file.
"""

import os
import sys
import termios
import time
import tty

from osc_replay import replay


def read_late(reports):
    path = os.environ.get("FAKE_SLOW_TUI_PROMPT_LOG")
    if not path:
        return
    time.sleep(int(os.environ.get("FAKE_SLOW_TUI_DELAY_MS", "0")) / 1000)
    tty.setraw(0, termios.TCSAFLUSH)
    sys.stdout.write("\x1b[?2004h")
    sys.stdout.flush()
    if reports:
        replay(reports)
    with open(path, "ab", buffering=0) as log:
        while chunk := os.read(0, 4096):
            log.write(chunk)
