//! The Codex Adapter (CA1 to CA4, A9254b): the vendor's own TUI run as a black-box PTY (P4). Its
//! `UserPromptSubmit` hook carries the first prompt for naming only, so its Kind still comes from
//! its Terminal's program status (PS9.2), folded as every such Adapter's is. Outside this module an
//! id, a variable, a payload key and a config key are opaque (P8).

mod hook;
mod launch;
mod limit;
mod models;

pub(crate) use crate::program_fold::starting_stop_idle as starting;
pub(crate) use hook::{cut, launch_ack, owns, read_stop, see, writes};
pub(crate) use launch::{Request, discard, launch};
pub(crate) use limit::read_limits;
pub(crate) use models::{efforts, engine, models, quota_headroom};

pub(crate) const BIN: crate::launch_files::Bin = crate::launch_files::Bin {
    variable: "ROUNDUP_CODEX_BIN",
    name: "codex",
    product: "Codex",
};

#[cfg(test)]
mod stop_tests;
#[cfg(test)]
mod tests;
