//! The OpenCode Adapter (OA1 to OA4, A9254c): the vendor's own TUI run as a black-box PTY (P4).
//! Its Kind comes from its Terminal's program status (PS9.2); its `chat.message` plugin Signal
//! carries the first prompt for naming only, and its tool hooks the files the Agent wrote (SCW1).
//! Outside this module an id, a variable and a config key are opaque (P8).

mod hook;
mod inbox;
mod launch;
mod limit;
mod models;
mod store;
mod user_moo;

pub(crate) use hook::{cut, launch_ack, owns, see, writes};
pub(crate) use inbox::{REPLY_WITHIN, Reply, hand};
pub(crate) use launch::{BIN, Request, discard, inbox_socket, launch};
pub(crate) use limit::{marked, spent};
pub(crate) use models::{GO_PREFIX, engine, is_free, models, quota_headroom, why_short};

pub(crate) use store::session_of;

use contracts::Kind;

const LOST: &str = "Connection lost";

fn lost_server(lines: &[String]) -> Option<(Kind, String)> {
    lines
        .iter()
        .any(|line| line.contains(LOST))
        .then(|| (Kind::Error, "Lost the OpenCode server".to_owned()))
}

pub(crate) fn starting(
    clock: impl Fn() -> i64 + Send + 'static,
) -> (Box<dyn crate::AgentAdapter + Send>, crate::View) {
    crate::program_fold::starting_reading_screen(clock, lost_server)
}

#[cfg(test)]
mod store_tests;
#[cfg(test)]
mod tests;
