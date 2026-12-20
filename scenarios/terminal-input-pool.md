# Terminal input has its own pool

Module: `crates/terminal` (`src/stream.rs`). Ids: TIP1. Terms: Daemon, Terminal, Worktree (`GLOSSARY.md`). Neighbours: TT9051a (`scenarios/terminal-threads.md`) keeps Terminals off per-Terminal threads; TI11066a–b (`scenarios/terminal-input-backlog.md`) bound the input queue.

Found on 2026-12-19 in roundup Dev 0.1.0-dev.34310: Worktree folds filled tokio's shared blocking pool (512 threads). `type_queued` wrote each Terminal input on that same pool, so every Terminal's 16-write queue filled and writes failed with `terminal <id> is not reading its input` while the programs were alive. No contract, App seam command or Token changes.

**TIP1 a full blocking pool leaves Terminal input flowing.** Given a Daemon runtime whose blocking pool is full of tasks that never finish, when a Terminal's queued input is typed, then the bytes reach the Terminal's writer within 5 s. Terminal input runs its blocking writes on a pool that only Terminal input uses; its threads start per write in flight, so idle Terminals still own no thread (TT9051a), and they ask for user-initiated QoS (ES8859b). Test: `tip1_a_full_blocking_pool_leaves_terminal_input_flowing` (`crates/terminal/src/stream.rs`, a runtime with one blocking thread held busy, `type_queued` on it).
