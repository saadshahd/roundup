mod hook;
pub(crate) mod launch;
mod limit;
mod models;
mod rollout;
mod screen;
mod sessions;
mod sign_in;
mod title;

pub(crate) use hook::{
    agent_event, agent_over, command_over, cut, launch_ack, owns, read_stop, see, writes,
};
pub(crate) use launch::{BIN, Request, discard, launch};
pub(crate) use limit::read_limits;
pub(crate) use models::{efforts, engine, models, quota_headroom};
pub(crate) use sessions::{has_session, session_file};
pub(crate) use sign_in::{INSTALL_URL, SIGN_IN, signed_in};

pub(crate) fn starting(
    clock: impl Fn() -> i64 + Send + 'static,
) -> (Box<dyn crate::AgentAdapter + Send>, crate::View) {
    let reader = crate::program_turn::TurnReader {
        read: hook::moved,
        running: Some(hook::running),
        retitled: Some(title::retitled),
        dialog: Some(screen::PLAN),
        broken: None,
        stop_is_idle: true,
    };
    crate::program_fold::starting_reading_turns(clock, reader, hook::last_words)
}

#[cfg(test)]
mod stop_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod turn_tests;
