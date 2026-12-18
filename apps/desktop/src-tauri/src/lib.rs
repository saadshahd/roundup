//! The App: starts a Daemon for each open Project and passes calls and events to the webview (`scenarios/app.md`).

pub mod alert;
mod channel;
mod config;
mod core_update;
mod daemon;
mod diagnostics;
mod earlier;
mod error;
mod facts;
mod feedback;
mod fork;
mod fork_app;
#[cfg(feature = "gpu-terminal")]
mod gpu_terminal;
#[cfg(all(feature = "gpu-terminal", test))]
mod gpu_terminal_commands;
#[cfg(feature = "gpu-terminal")]
mod gpu_terminal_events;
#[cfg(feature = "gpu-terminal")]
mod gpu_terminal_mouse;
#[cfg(feature = "gpu-terminal")]
mod gpu_terminal_surface;
#[cfg(any(test, feature = "idle-perf"))]
mod idle;
mod launch;
mod menu;
mod menu_bar;
mod navigation;
mod open;
mod output_window;
mod paste;
mod project_task;
mod projects;
mod reopen;
mod store;
mod updater;
mod updates;
mod window;

mod builder;
mod commands;
mod run;

/// A lock result's guard; a lock a panicking holder poisoned is used as it was left.
pub(crate) trait Unpoisoned {
    type Guard;
    fn unpoisoned(self) -> Self::Guard;
}

impl<G> Unpoisoned for std::sync::LockResult<G> {
    type Guard = G;
    fn unpoisoned(self) -> G {
        self.unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

pub use builder::build;
pub(crate) use builder::build_with_feedback;
pub use channel::Channel;
pub use config::{CALL_BOUND, Config, READY_BOUND, RESTART_MODE_BOUND};
pub use error::Error;
pub use projects::{AppState, Listed, Project};
pub use run::{context, handle_menu_event, handle_run_event, run};
