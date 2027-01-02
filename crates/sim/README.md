# sim

Runs real programs in a simulated world: a clock that moves only when every process is blocked, and faults at any chosen effect. x86_64 Linux only, as root.

Test: `cargo build -p sim-shim -p rupd -p rup && cargo nextest run -p sim`. `SIM_RUPD` and `SIM_SHIM` name another Daemon or shim.

Play a story: `sim run --scenario send_restart --seed 1 --at 1500 --fault kill-before`. It harms the Daemon at that effect, rules on every order, and prints each broken one with the line that plays it again. `--trace <file>` keeps what the user saw, `--logs <folder>` what the programs printed, and `--bin <folder>` takes `rupd` and `rup` from another build.

Search: `sim search --scenario mixed --habits --faults kill-before,quit --seeds 1..100 --out <folder>` plays one day for each seed with a harm that the seed chooses (`--count 3` for three), and `sim sweep --scenario wakes --seed 1 --every 30 --out <folder>` one for every thirtieth moment of a day. Each broken day is kept in the folder with its replay line.

```rust
sim::isolate::enter();
let mut world = sim::World::new(&sim::Config::default());
world.spawn("sleep", &["3600"], &[]).unwrap();
world.run_until(None);
assert!(world.clock().now() >= std::time::Duration::from_hours(1));
```

- **Order of threads** is the kernel's `SCHED_FIFO` order on one CPU: a thread runs until it blocks, and the world, at a lower priority, runs only when no other thread can. So one seed gives one run, and `World::hash` is the same for two runs that went the same way. `shuffle` makes a thread let the others go first now and then, as the seed says.
- **A place of its own** (`isolate.rs`). The process runs itself again inside new process, mount, network and IPC namespaces. There it is process 1, so when it ends, however it ends, the kernel kills everything it started, and its files are in a `tmpfs` that goes too. Two worlds on one machine take different CPUs, by file locks. The place is mounted at normal priority: when the kernel takes a mount away it waits for work on every CPU, and a thread of real-time priority would keep that from running.
- **Moving the clock** (`quiet.rs`). The world finds the earliest deadline in the page, sets the clock to it and wakes that thread. A thread that waits for the kernel's own work (a page from the disk, the end of a grace period) looks blocked too, and nothing reports its end; the world gives up its priority and lets the kernel run until no such thread is left, for at most 20 s.
- **Faults** (`faults.rs`) stand at the first effect of the target program that has the given number or a later one, one of the given kinds and the given text in its path: a kill, a power loss, an error such as a full disk, a delay, or a stop until `World::resume`.
- **Power loss** (`power.rs`). `fsync` makes a file's bytes durable, and every earlier change of names. What is older than 30 s is durable. Of later changes of names, a first part survives. Later bytes survive page by page, so a file that was written and renamed without a sync may come back empty or in part. Not modelled, and so durable at once: writes of C's `stdio`, of the world itself, and SQLite's `-shm` file.
- **Programs stay in memory** (`resident.rs`): a thread that reads its program from the disk would let another go first. `World::disk_reads` counts what was still read; zero means that the order of threads was the simulator's alone.
- **What the shim does not model**, or a program without it, ends the run with a panic. It would live in real time.
- **Stories** (`stage.rs`). A story is async code in the world's own process, on one thread. It waits with `Stage::after` and `Stage::within`, which end at a virtual time, and `Stage::run` moves the world whenever no part of the story can go on. `Stage::blows` says which program stands at a stopped effect or was killed.
- **Pretend Agent programs** (`stand_in.rs`, `program.rs`). The program that the Daemon starts for an Agent is `sim-stand-in`. It has no behaviour of its own: it opens a socket to the story and does what the story tells it, so what the Agent "thinks" is code of the story, and still each program that it runs is a real child with the shim.
- **The ledger and the judge** (`ledger.rs`, `judge.rs`). A story notes each order when it gives it, each answer of roundup, and each time an Agent reads the text; the text tells orders apart. At the end the judge rules on each order from the ledger and from what the App shows. An order that roundup neither took nor refused is undecided, not lost.
- **The pretend App and terminal core** (`app.rs`, `core.rs`). The App starts `rupd` as the real one does, with its lifeline, its secret and its waits before another start, and keeps a trace of what the user sees. The core speaks herdr-core's framed protocol: a Terminal is a real process, and its screen is the text that the story prints to it.
- **The pretend Claude Code** (`claude.rs`, `model.rs`, `composer.rs`, `town.rs`). It takes text from its Terminal and notes from its inbox, runs the hooks of its `--settings` as real programs, writes its transcript with a lag, and repeats a turn's work from the plan that the story gave with the order. `CALIBRATION.md` says for each thing it does what backs it. Before you believe a failure, look its rows up there.
- **A run** (`run.rs`). One seed plays one story (`flow/`) with the pretend user (`user.rs`), then waits 5 minutes for roundup to settle and asks it what it shows. Two runs of one seed have the same effects in the same order, so `--at` names the same moment in both; their times can differ by some microseconds, and then so does the log's hash. The harms are in `fate.rs`; after a stop the App opens roundup again, and after a power loss or a quit the user does.
- **Teams** (`engine.rs`, `codex.rs`, `opencode.rs`, `agy.rs`): `--team codex,claude` puts the first Agent of a Story on Codex and all others on Claude Code; also `opencode` and `agy`. With `--habits` and no `--team` the seed chooses the two; without either, all run Claude Code. The pretend OpenCode does what roundup's plugin says, and stops the run when a line that it stands for has changed.
- **Habits** (`Habits` in `town.rs`): with `--habits` a pretend Agent program now and then does what a busy or failing real one does: it starts slowly, holds back a hook, crashes in a turn, ends a turn with an API error, compacts, or refuses to resume.
- **A new story**: write `pub async fn my_story(town: Rc<Town>)` in a file of `src/flow/`, act through `User`, and add it to `Scenario`, `STORIES` and `play` in `src/flow.rs`; `mixed` then plays it beside others. An Agent does the `Act`s listed in `then` of the order it receives. Take each order's sentence from `Town::deck`, so that no two are the same.
- **Stories in CI** (`stories.sh`): the `sim` job plays 8 days of each story that `main` passes, and `sim-nightly` 60, with other seeds each night. Main still breaks these, so they are not in the list yet; add each one when its fix lands:
  - `deep_tree --seed 2 --at 10777 --fault quit`: a part's report never reaches its lead, as the part's next answer takes its place
  - `new_order --seed 3 --at 6839 --fault quit`: a prompt stays held by a restart that is over
  - `next_day --seed 3 --at 8494 --fault quit`: the first order of a Workstream that goes on from yesterday's is lost
  - `mixed --seed 1 --at 18795 --fault kill-before` and `mixed --seed 5 --at 5495 --fault quit`: a report and a wake are lost
  - `send_restart --seed 1 --at 8603 --fault kill-before`: a note stays pending
  - `ask_bar --seed 30 --at 5847 --fault quit`: a first order is given twice
  - `todos --seed 21 --at 7530 --fault quit`: a first order is lost
  - `two_projects --seed 3 --at 17841 --fault quit`: the day does not end
- **A new Agent program**: add it to `Engine` in `src/engine.rs`; the compiler asks for its program and its `live` function. `model.rs` thinks and acts, `program.rs` is its process, `composer.rs` its prompt line. Each thing that it does gets a row in `CALIBRATION.md`.
- **A new harm**: add it to `Harm` in `src/fate.rs`. If the world has to act too, park the Daemon and act there, as `Quit` does.
