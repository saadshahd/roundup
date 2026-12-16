//! The OpenCode Adapter (OA1 to OA4, A9254c): the vendor's own TUI run as a black-box PTY (P4).
//! Its Kind comes from its Terminal's program status (PS9.2); its `chat.message` plugin Signal
//! carries the first prompt for naming only, and its tool hooks the files the Agent wrote (SCW1).
//! Outside this module an id, a variable and a config key are opaque (P8).

mod hook;
mod launch;
mod models;
mod user_moo;

pub(crate) use hook::{cut, launch_ack, owns, see, writes};
pub(crate) use launch::{Request, discard, launch};
pub(crate) use models::{engine, models, quota_headroom, why_short};

pub(crate) use crate::program_fold::starting;

#[cfg(test)]
mod tests;
