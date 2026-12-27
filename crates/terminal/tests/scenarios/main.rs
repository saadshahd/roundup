#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod catch_up;
mod common;
mod control;
mod fidelity;
mod in_process;
mod owned;
mod pictures;
mod plain_text;
mod program_status;
mod read;
mod scheme;
mod shell_marks;
mod snapshot;
mod spawn;
mod stream;
mod stuck;
mod title;
#[cfg(feature = "ghostty-vt")]
mod view;
