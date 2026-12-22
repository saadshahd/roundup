//! The agy Adapter (AY1 to AY4): the vendor's own `agy` TUI (the Antigravity CLI) run as a
//! PTY (P4). Its hooks push Signals that move its Kind; a launch carries them, and the rup MCP
//! server, in a folder of roundup's own, so nothing of the user's agy setup is written (P8).
//! Outside this module an id, a variable and a payload key are opaque.

mod approval;
pub(crate) mod hook;
mod launch;
mod limit;
mod models;

pub use approval::{Authority, Rules, Settlement, decision, deny};
pub(crate) use hook::{cut, launch_ack, owns, read_stop, see, writes};
pub(crate) use launch::{BIN, Request, discard, launch};
pub(crate) use limit::{group_of, read_limits};
pub(crate) use models::{engine, is_family_level, is_tier, models, quota_headroom};

use crate::program_fold;
use crate::{AgentAdapter, View};

/// The spawn seam: agy's fold, idle until its first turn, and its first view.
pub(crate) fn starting(
    clock: impl Fn() -> i64 + Send + 'static,
) -> (Box<dyn AgentAdapter + Send>, View) {
    program_fold::hooked(clock, hook::moved, hook::program_moved)
}

/// AY10: agy's fold when spawned with a prompt, working from its launch until its first `Stop`.
pub(crate) fn starting_prompted(
    clock: impl Fn() -> i64 + Send + 'static,
) -> (Box<dyn AgentAdapter + Send>, View) {
    program_fold::hooked_working(clock, hook::moved, hook::program_moved)
}

#[cfg(test)]
mod approval_tests;
#[cfg(test)]
mod ax11230e_tests;
#[cfg(test)]
mod blocked_tests;
#[cfg(test)]
mod channel_tests;
#[cfg(test)]
mod interrupt_tests;
#[cfg(test)]
mod model_ids_tests;
#[cfg(test)]
mod receipt_tests;
#[cfg(test)]
mod sandbox_tests;
#[cfg(test)]
mod stop_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tool_hooks_tests;
