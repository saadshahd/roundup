mod hook;
pub(crate) mod launch;
mod limit;
mod models;
mod sessions;
mod sign_in;

pub(crate) use hook::{cut, launch_ack, owns, read_stop, see, writes};
pub(crate) use launch::{BIN, Request, discard, launch};
pub(crate) use limit::read_limits;
pub(crate) use models::{efforts, engine, models, quota_headroom};
pub(crate) use sessions::{has_session, session_file};
pub(crate) use sign_in::{INSTALL_URL, SIGN_IN, signed_in};

pub(crate) fn starting(
    clock: impl Fn() -> i64 + Send + 'static,
) -> (Box<dyn crate::AgentAdapter + Send>, crate::View) {
    crate::program_fold::starting_stop_idle(clock, hook::last_words)
}

#[cfg(test)]
mod stop_tests;
#[cfg(test)]
mod tests;
