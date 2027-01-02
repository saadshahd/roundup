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

const LOST: &str = "Connection lost";

fn lost_server(lines: &[String]) -> Option<&'static str> {
    lines
        .iter()
        .any(|line| line.contains(LOST))
        .then_some("Lost the OpenCode server")
}

pub(crate) fn starting(
    clock: impl Fn() -> i64 + Send + 'static,
) -> (Box<dyn crate::AgentAdapter + Send>, crate::View) {
    let reader = crate::program_turn::TurnReader {
        read: hook::moved,
        running: None,
        dialog: None,
        broken: Some(lost_server),
        stop_is_idle: false,
        retitled: None,
    };
    crate::program_fold::starting_reading_turns(clock, reader, hook::last_words)
}

#[cfg(test)]
mod store_tests;
#[cfg(test)]
mod tests;
