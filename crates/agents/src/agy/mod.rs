mod approval;
pub(crate) mod choose;
pub mod history;

mod conversations;
pub(crate) mod hook;
pub(crate) mod launch;
pub(crate) mod limit;
pub(crate) mod models;
mod sign_in;
mod transcript;

pub use approval::{Authority, Rules, Settlement, decision, deny};
pub(crate) use conversations::{has_conversation, transcript};
pub(crate) use hook::{
    closing_message, cut, launch_ack, owns, permission_request, read_stop, see, writes,
};
pub use hook::{permission_payload, quota_exhausted};
pub(crate) use launch::{BIN, Request, discard, launch};
pub(crate) use limit::{group_of, read_limits};
pub(crate) use models::{
    engine, is_tier, models, quota_headroom, refusal_exempt, refuse, refused_id,
};
pub(crate) use sign_in::{INSTALL_URL, SIGN_IN, signed_in};

use contracts::Kind;

use crate::program_fold::starting_beside_hooks;
use crate::program_turn::{Shown, TurnReader};
use crate::{AgentAdapter, View};

const READER: TurnReader = TurnReader {
    read: hook::moved,
    running: None,
    dialog: None,
    broken: None,
    stop_is_idle: false,
    retitled: None,
};

pub(crate) fn starting(
    clock: impl Fn() -> i64 + Send + 'static,
) -> (Box<dyn AgentAdapter + Send>, View) {
    let idle = Shown::plain(Kind::Idle, "idle");
    starting_beside_hooks(clock, READER, hook::program_moved, idle)
}

pub(crate) fn starting_prompted(
    clock: impl Fn() -> i64 + Send + 'static,
) -> (Box<dyn AgentAdapter + Send>, View) {
    let working = Shown::plain(Kind::Working, "working");
    starting_beside_hooks(clock, READER, hook::program_moved, working)
}

#[cfg(test)]
mod approval_tests;
#[cfg(test)]
mod ax11230e_tests;
#[cfg(test)]
mod ay34_tests;
#[cfg(test)]
mod blocked_tests;
#[cfg(test)]
mod channel_tests;
#[cfg(test)]
mod choose_tests;
#[cfg(test)]
mod error_tests;
#[cfg(test)]
mod interrupt_tests;
#[cfg(test)]
mod model_ids_tests;
#[cfg(test)]
mod model_refusal_tests;
#[cfg(test)]
mod quiet_tests;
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
#[cfg(test)]
mod turn_tests;
