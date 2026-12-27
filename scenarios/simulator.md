# Simulator

Module: `crates/sim-page`, `crates/sim-shim`. Ids: every `SIM` heading in the file.

roundup's real programs run in a simulated world: its clock moves only when every program waits, and a fault can stand at any effect a program has on the machine. A shared library, loaded into every program of the world, answers for the clock, the timed waits and the random bytes, and counts the effects. x86_64 Linux only; on any other system the crates are empty.

**SIM1 time passes at once.** Given a world whose wall clock reads T, when a program prints the time, sleeps 1 hour and prints the time again, it prints T and T + 3,600 s, and the run takes less than 1 minute.

**SIM2 a kill at a chosen write.** Given a program that writes `first`, `second` and `third`, and a kill at the write to `second`, when the kill stands before, half way through or after that write, the program ends by `SIGKILL`; `first` is whole; `second` is empty, half written or whole; `third` does not exist.

**SIM3 a full disk at a chosen write.** Given the same program and a full disk for the write to `second` alone, the program reports the failed write; `first` and `third` are whole and `second` is empty.

**SIM4 one seed, one run.** Given two worlds with the same seed, a program that draws random names gets the same names in both; with another seed it gets others.
