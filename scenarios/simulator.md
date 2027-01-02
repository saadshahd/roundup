# Simulator

Module: `crates/sim-page`, `crates/sim-shim`, `crates/sim`. Ids: every `SIM` heading in the file. Tests: `crates/sim/tests/world.rs`, `crates/sim/tests/daemon.rs` for SIM12 and SIM13, `crates/sim/src/program/tests.rs` for SIM14 and SIM15, `crates/sim/src/judge.rs` for SIM16 to SIM20, `crates/sim/tests/app.rs` for SIM21, `crates/sim/tests/claude.rs` for SIM22 and SIM23, `crates/sim/tests/run.rs` for SIM24 to SIM26, `crates/sim/src/sweep.rs` for SIM26, `crates/sim/tests/engine.rs` for SIM27 and SIM28, and `crates/sim/src/isolate.rs` for SIM29.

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

An order is a text that the user or an Agent gives and that roundup takes. The ledger notes what was given, what roundup answered and which Agent read it; the judge reads the ledger at the end of a run, and what the App shows then.

**SIM14 a pretend program does as the story says.** Given a pretend Agent program that the world starts, when the story tells it to, it runs another program and returns what that prints, ends its wait for one that takes too long, listens on a socket, and ends with the given status.

**SIM15 a story sees a stopped effect and has a limit.** Given a fault that stops a program at an effect, the story hears of it while the program stands there, and the program then goes on. Given a story that waits longer than its limit, the run ends at the limit and says so.

**SIM16 an order that roundup took arrives once or is told.** Given such an order, the judge finds fault when it reaches its Agent twice, reaches the wrong one, or reaches none while the App shows nothing of it. A first order may also be told by the row of its Agent, or by the stop of an Agent that had not begun; a Message also by the words `typed once, never confirmed` on it or on its Agent's row (EO1a, EO1c). What an Agent read and lost when it died must come again. The user must see each order for them once.

**SIM17 equal texts are told apart.** Given equal texts for two Agents, each is an order of its own. Given the same prompt while the first waits, both are one order. Given an equal order that roundup never took, the arrival counts for the one it took.

**SIM18 what was taken back must not come.** Given an order that roundup confirmed as taken back, an arrival is a fault; when no answer came to that request, one arrival or none is right.

**SIM19 a wake comes once and in time.** Given a request to be woken, one wake at or after its time is right, counted from the request; the same request made again is one wake, and one made after the first came is another. A wake that roundup closed as a repeat (B5763b) came only when an equal one was read after both requests. A wait whose time is not over at the end is open, not lost.

**SIM20 a report reaches its parent.** Given a report that roundup took, no reading by the parent is a loss, and two are allowed. Given one that it refused, the parent must hear that the child ended without a report.

**SIM21 the App opens roundup again.** Given a pretend App that opened a Project with the real `rupd`, and a pretend terminal core, `rupd` can start, read and end a Terminal there. When `rupd` is killed, the App starts it again, and the program in the Terminal lives on. When the user quits, `rupd` ends by itself and is not started again. The App gives up on a call after the same time as the real one.

**SIM22 a pretend Claude Code takes a turn as the real one did.** Given a pretend Claude Code with hooks, when a prompt is typed, or Escape is pressed in a tool, its hooks and titles come in the order recorded from the real program. When Ctrl+C is pressed three times while it is idle, has a draft or is in a turn, it ends with status 0 in less than 2.2 s, after `SessionEnd`. When it resumes a session it knows, it keeps the session's id; when it knows no such session, it ends with status 1.

**SIM23 a pretend Claude Code takes a note as the real one did.** Given the notes of the recordings in `crates/agents/tests/fixtures/inbox/`, sent at the recorded times, it takes up the same ones and drops the same repeats. A note to an idle one is a turn, and a note during a turn is an attachment, in transcript lines of the recorded shape.

**SIM24 a day of orders with one harm.** Given a pretend user, Agents on pretend Claude Codes, the real `rupd` and the real `rup`, a Story in which orders go to a Lead and its children plays to its end, and every order arrives once or roundup says that it did not. The same holds when `rupd` is killed, or the user quits the App, at a chosen effect of `rupd`. The same seed gives the same number of effects and the same finding on each order. A broken order ends the program with status 1 and the command that plays it again.

**SIM25 each way of giving an order has its Story.** Given the Stories of `Scenario`, together they give a first order from the App, from an Agent, from a Todo, from an Ask, by a new order and by a hand-over; a prompt, a Message, an urgent one, a question and its answer, a report, and a wake on one Agent, on any or on all; and they take back a prompt and a wait. `mixed` plays three of them at once in two Projects. With habits, the pretend Agent programs are also slow, late, crash, fail a turn, compact, refuse to resume or take a while to end, as the seed says. A signal that the caller of `sim` ignores is not ignored in the world.

**SIM26 a search finds the broken days.** Given a range of seeds, or every nth moment of one day, and the harms to try, `sim` plays one day for each, prints and keeps each broken one with its replay command, counts the findings, and ends with status 1 if any day was broken.

**SIM27 a pretend Codex, OpenCode or agy acts as its recordings and its source show.** Given a prompt, a second one during the turn, or a `Stop` hook that keeps the turn going, each runs its hooks and tells its state in the recorded order, with the recorded fields. A second text joins Codex's turn, and waits for the end of OpenCode's; the same prompt given twice to OpenCode is worked on once. After it ends, its sockets refuse a caller. When roundup's OpenCode plugin no longer says what the pretend OpenCode stands for, the run stops.

**SIM28 a lost and a repeated order are found with every Agent program.** Given an order that nobody delivers to a pretend Claude Code, Codex, OpenCode or agy, the finding is lost; delivered once, it is in order; delivered again, it is repeated.

**SIM29 a world takes a CPU that is free and serves it.** Given a machine whose CPUs are all taken by other worlds, `sim` waits for all of them and takes whichever comes free first, however long another one stays taken. Given a CPU on which another program of higher priority never rests, `sim` finds that a real-time thread of its own gets no turn there within 1 s, says so in one line and takes another CPU. Once that program ends, the CPU serves again.

**SIM30 a CPU held by a real-time thread does not hang the check that it is free.** Given a machine with real-time throttling off and one CPU held by a higher-priority real-time thread, when `sim` checks that a CPU it took can run a thread pinned to it (the check SIM29 calls serving), then the check answers "it does not serve" within its timeout and returns, and `sim` goes on to the next CPU; the probe is never left pinned to the held CPU with no way to run, so no join on it blocks. Test: `sim30_a_held_cpu_fails_the_probe_and_returns` in `crates/sim/src/isolate.rs`, holding a CPU with a real-time thread where the test may, else skipped by name.

**SIM31 other threads write between two steps of a save.** Given `--shuffle`, a thread of a world lets the others run first at about a third of its waits and effects, as the seed says, so what one part of roundup reads another can change before the first writes. Without it a thread keeps the one CPU until it waits, and such an overlap never happens. A day without a freeze whose Daemon logged that its store `is locked` is broken, whatever the orders show: no other harm explains that line, and what the Daemon wanted to save is gone. The command that replays the day holds `--shuffle`. Test: `sim31_another_thread_writes_between_the_read_and_the_write_of_a_transaction` in `crates/sim/tests/world.rs`.

**SIM32 what is typed in a Terminal arrives before the clock moves.** Given a program that types in a Terminal, its reader has the text before any later deadline passes, however busy the machine is. The kernel hands the text over in a worker of its own, which no state of the two programs shows, so whoever types asks the other end of that Terminal whether it can read: the kernel hands the text over before it answers. Nothing in the simulator opens a Terminal (MC12).
