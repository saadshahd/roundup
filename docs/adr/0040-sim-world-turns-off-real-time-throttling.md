# 0040. The sim world turns off real-time throttling

Programs in a sim world run as `SCHED_FIFO` on one CPU, so their order is fixed by the seed. The kernel's real-time throttle (`/proc/sys/kernel/sched_rt_runtime_us`, 950000 of every 1000000 µs) takes the CPU from real-time threads for up to 50 ms once a world has used 95% of a second, and lets ordinary threads run there. Where that cut falls depends on other load on the machine, so two threads of `rupd` met the clock a few reads earlier or later, and the hash of a run moved (SIM12). With the throttle off, 250 runs under 8 busy loops all matched; with it on, 2 of about 150 did not.

`isolate::set_machine` writes `-1` to that file before it starts a world. The setting is the machine's, not the world's, and is left as it was set. Programs stay bounded by `RLIMIT_RTTIME` (`crates/sim/src/proc.rs`).
