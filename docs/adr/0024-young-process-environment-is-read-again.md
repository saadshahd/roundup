# A young process with an empty environment is read once more

Status: Accepted

## Decision

`Live::read_environments` (`crates/agents/src/guard.rs`) waits 20 ms once and reads again every process that has run 2 s or less and read an empty environment. Only Linux waits. The wait is one call, not a loop, so the `sleep-poll` lint stays quiet: no event says an `execve` ended.

## Why

A process in `execve` reads an empty environment on Linux. `Marks` caches an empty reading as hidden for good, so a child sampled during its `execve` was never marked by its environment (AMG1 on the `rust 5` lane). macOS hides some environments for good, so waiting there finds nothing.
