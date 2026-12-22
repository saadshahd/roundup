# Why perf, the Todos store and the herdr-core client guard as they do

Status: Accepted

## Decision

Each line is a choice that the code cannot explain by itself.

### perf: the programs and the observer

- One writer owns the frame run's stdout, since a background `cat` could splice a stream burst into a large JSON line.
- The frame run's program is Python 3, which the native workload drivers already require.
- Each perf run resets inherited data and control variables, since they can run arbitrary fixture programs.
- A measurement starts after the Terminal prints `ready`, since `stty` has then made the tty raw; earlier input is line-edited.
- Keystroke replies drain at once, since sleeping on each 16 KiB piece falls behind the stream.
- A budget file may tighten the keystroke limit but never relax it.
- Each run's result is saved before the next, so a later launch failure keeps the earlier evidence.
- Each memory sample starts from empty storage, so no earlier run supplies plugin files.
- A herdr-core run keeps its scratch `HOME` in `/tmp`, since macOS's long `TMPDIR` puts its socket past the 104-byte limit.
- On macOS `herdr-core serve` hands the core to launchd and exits, so the core is known by the pid it reports.
- A NaN metric fails, since an unmeasured metric is not a pass.

### perf: the idle window

- `footprint` suffixes are binary, so native runs pass `-f bytes` to avoid rounding.
- `top`'s first block holds since-launch counters, so it is never read as an interval.
- `performance.now()` starts after process launch, so it is only a lower bound.
- WebKit may keep a hidden document visible, so the hidden state is recorded as observed.
- A shared responsible ancestor cannot prove that this App owns an XPC helper.
- A last replay of the journal closes the race between the last `top` header and a queued Status change.

### Todos

- A repeated deletion is matched to its source before current targets are read, so an unknown reply stays reconcilable.
- The creation Change tells a restored Todo from a new one with the same id, content and time.
- A restore inserts plainly, so a collision rolls every insertion back.
- A lease whose holder is disconnected renews when a report of its hold waits.
- A list reads relations in three queries, not three per Todo.

### herdr-core client

- A poisoned lock is used as is, since the waiting calls hold no invariant a panic could break.
- A core that exits during `hello` breaks the pipe or ends the reply, so both paths read the exit status.
- `connect_ssh` starts from `env -i`, since the core gives its environment to every Terminal.
- Typed input, resizes and calls go ahead of the credit that a flood's frames return.
- The App's xterm holds the cell size, so a zero `cell` makes a program fall back to cell mouse reports.
- Frames for a channel nobody has opened yet are kept, since the first paint can beat the attach reply, `CLOSE` included.
- A file is read and written through herdr-core's file methods, never by `cat` or `tee`, except a binary picture.
