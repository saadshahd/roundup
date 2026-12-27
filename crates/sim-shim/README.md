# sim-shim

A library that `LD_PRELOAD` puts into every process of a simulated world. It answers the libc calls through which a program learns the time, waits, draws random bytes or has an effect outside itself. The world drives it through one shared page (`crates/sim-page`), whose path is in `SIM_SHM`. Linux on x86_64 only.

Test: `cargo build -p sim-shim -p rupd && cargo nextest run -p sim`.

- **Rules of the code.** The shim makes only raw system calls (`sim_page::sys!`), allocates nothing and takes no lock, since a replaced call may run in a signal handler or between `fork` and `exec`.
- **Waits** (`wait.rs`). A timed wait writes its deadline into a slot of the page, then blocks in the kernel without a limit. The world moves the clock, marks the slot as fired and sends signal 62, which ends the wait. Condition variables (`cond.rs`) are replaced as a family, because glibc waits on them inside libc.
- **Clocks.** Every read of a clock moves time by `read_cost`, so a loop that waits by reading the clock ends. Only the monotonic clock stands still while the machine sleeps.
- **Effects** (`effect.rs`). The effects of the program named in `target` are numbered, and a fault can stand before, half way through (writes and sends) or after any of them. Files outside the world's root are not on its disk, so what happens to them is no effect.
- **Power loss** (`journal.rs`). Before an effect on a file, the shim writes down what the effect takes away, so that the world can take back what no `fsync` made durable. A deleted or replaced file stays as a hard link.
- **Files** (`files.rs`) are stamped with the world's time after each effect.
- **Sockets** (`sockets.rs`). The kernel keeps a time limit across `dup`, `fork` and `exec`, so the limit stays there, put far later than the program asked, and is read back by subtracting.
- **System calls without libc** (`direct.rs`). Syscall user dispatch turns each such call from the program's own code into `SIGSYS`; the handler gives it the shim's meaning. The kernel's clock page is hidden for the same reason.
- **What the shim does not model** sets `unmodelled` in the page, and the world must stop there. A shared writable mapping of a file is one case.
- **Descriptors.** At its start the shim makes the table of descriptors as large as the limit. A table that grows later waits for the whole kernel, which changes the order of threads.
