mod conn;
mod error;
mod exec;
mod file;
mod install;
#[cfg(feature = "test-support")]
mod schema;
mod stream;
mod types;
mod update;
mod wire;

pub use conn::{Conn, GENERATION, MIN_CORE, display};
pub use error::{Error, Result, RpcError};
pub use exec::Exec;
pub use file::Edit;
pub use install::install_core;
pub use stream::{Sender, Stream};
pub use types::{Ev, Event, Hello, Machine};
pub use update::{older, update_machine};

#[cfg(test)]
mod tests;
