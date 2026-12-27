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
pub mod gpu_terminal;
#[cfg(any(test, feature = "idle-perf"))]
mod idle;
mod launch;
mod menu;
mod menu_bar;
mod navigation;
mod open;
mod output_window;
mod page_stream;
mod paste;
mod project_task;
mod projects;
mod reopen;
mod store;
mod symbols;
mod updater;
mod updates;
mod window;

mod builder;
mod commands;
mod run;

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
pub use config::{CALL_BOUND, CLOSE_BOUND, Config, PING_BOUND, READY_BOUND, RESTART_MODE_BOUND};
pub use error::Error;
pub use page_stream::{PageSender, WAITING_MESSAGES};
pub use projects::{AppState, Listed, Project};
pub use run::{context, handle_menu_event, handle_run_event, run};
