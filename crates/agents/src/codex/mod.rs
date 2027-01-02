mod hook;
pub(crate) mod launch;
mod limit;
mod models;
mod sessions;
mod sign_in;

pub(crate) use crate::program_fold::starting_stop_idle as starting;
pub(crate) use hook::{cut, launch_ack, owns, read_stop, see, writes};
pub(crate) use launch::{BIN, Request, discard, launch};
pub(crate) use limit::read_limits;
pub(crate) use models::{efforts, engine, models, quota_headroom};
pub(crate) use sessions::has_session;
pub(crate) use sign_in::{INSTALL_URL, SIGN_IN, signed_in};

#[cfg(test)]
mod stop_tests;
#[cfg(test)]
mod tests;
