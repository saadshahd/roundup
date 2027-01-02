mod hook;
mod inbox;
pub(crate) mod launch;
mod limit;
mod models;
mod sign_in;
mod store;
mod user_moo;

pub(crate) use hook::{cut, launch_ack, owns, see, writes};
pub(crate) use inbox::{REPLY_WITHIN, Reply, hand};
pub(crate) use launch::{BIN, Request, discard, inbox_socket, launch};
pub(crate) use limit::{marked, spent};
pub(crate) use models::{
    GO_PREFIX, engine, is_free, models, quota_headroom, unlisted_provider, why_short,
};
pub(crate) use sign_in::{INSTALL_URL, SIGN_IN};

pub(crate) use store::{has_session, queue_waits, session_of, stored};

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
    crate::program_fold::starting_reading_screen(clock, lost_server, hook::last_words)
}

#[cfg(test)]
mod store_tests;
#[cfg(test)]
mod tests;
