# sim

Runs real programs in a simulated world: a clock that moves only when every process is blocked, and faults at any chosen effect. x86_64 Linux only, as root.

Test: `cargo build -p sim-shim -p rupd && cargo nextest run -p sim`. `SIM_RUPD` and `SIM_SHIM` name another Daemon or shim.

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
