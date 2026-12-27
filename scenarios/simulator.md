# Simulator

Module: `crates/sim-page`, `crates/sim-shim`, `crates/sim`. Ids: every `SIM` heading in the file. Tests: `crates/sim/tests/world.rs`, and `crates/sim/tests/daemon.rs` for SIM12 and SIM13, `crates/sim/src/isolate.rs` for SIM29.

roundup's real programs run in a simulated world: its clock moves only when every program waits, and a fault can stand at any effect a program has on the machine. A shared library, loaded into every program of the world, answers for the clock, the timed waits and the random bytes, and counts the effects. `crates/sim` makes the world, drives its clock and sets its faults up. x86_64 Linux only; on any other system the crates are empty.

**SIM1 time passes at once.** Given a program that waits 1 hour by `nanosleep` (through libc and without it), a futex, `poll`, `epoll`, `select`, a condition variable, a socket's time limit, or in a child process, it reads 1 hour later on both clocks, and all nine runs together take less than 20 s.

**SIM2 a kill at any effect.** Given a program that writes five files, a kill at any one of its effects ends it there by `SIGKILL`; before, half way through and after a write leave none, half and all of its bytes; the files before are whole and those after do not exist.

**SIM3 a full disk for a while.** Given the same program and a full disk for one path, or after some writes, only those writes are refused, until the disk has room again.

**SIM4 one seed, one run.** Given the same seed, two runs draw the same random bytes and have the same `World::hash`; another seed gives another.

**SIM5 deadlines keep their order.** Given threads that wait for different times, they wake in the order of their deadlines.

**SIM6 a sleeping Mac.** Given a program in a timed wait, when the machine sleeps, the wall clock moves on and the monotonic clock and its waits do not.

**SIM7 a stopped effect waits.** Given a fault that stops the program at an effect, the clock can run on for hours, and the program goes on only when the world says so.

**SIM8 a power loss keeps what was synced.** Given a file replaced by write, `fsync` and rename, a power loss leaves the old or the new text and never a part. Without the `fsync` a part can be left. After 30 s everything is on the disk.

**SIM9 files carry virtual time.** A new file's time is the world's time, and so is a folder's when a name in it comes, changes or goes.

**SIM10 the world talks to its programs.** Given a program that asks over a Unix socket, the world is told that it can be read, may answer an hour later, and the program reads that an hour has passed.

**SIM11 no program lives in real time.** Given a program that starts without the shim, the run ends and names it.

**SIM12 an idle Daemon does the same twice.** Given the real `rupd` on an empty Project, two runs of 1 hour with one seed have the same hash and the same number of effects. A run that had to read from the machine's disk does not count and is made again, at most four times.

**SIM13 a Daemon starts again after a fault in its start.** Given a kill before or half way through an effect, a power loss after one, or a full disk from one on, at places spread over the start of the real `rupd`, the next start answers a call within 2 minutes.

**SIM29 a world takes a CPU that is free and serves it.** Given a machine whose CPUs are all taken by other worlds, `sim` waits for all of them and takes whichever comes free first, however long another one stays taken.
