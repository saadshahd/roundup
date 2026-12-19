# A young process with an empty environment is read again

Status: Accepted

## Decision

`Live::read_environments` (`crates/agents/src/guard.rs`) reads a process again, up to 4 rounds 5 ms apart, when it has run 2 s or less and its environment reads empty. Only Linux waits; macOS has 0 rounds.

## Why

A process in `execve` reads an empty environment on Linux. `Marks` caches an empty reading as hidden for good, so a child sampled during its `execve` was never marked by its environment (AMG1 on the `rust 5` lane). macOS hides the environment of some processes for good, so waiting there finds nothing.
