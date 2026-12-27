pub mod busy;
mod client;
mod error;
pub mod helper;
mod module;
pub mod output_frame;
pub mod spool;

use std::io;
use std::path::PathBuf;

pub use client::{BinaryFrame, Client, OutputFrame};
pub use error::{RpcError, code};
pub use module::{
    Bus, Ctx, CtxOnly, Declared, EVENT_WINDOW, EventLog, Handler, Live, Module, Published, Reply,
    Subscription, WithParams, json, params, reply,
};

pub const CALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

pub type OpenError = Box<dyn std::error::Error + Send + Sync>;

pub fn socket_path() -> io::Result<PathBuf> {
    if let Some(path) = std::env::var_os("RUPD_SOCKET") {
        return Ok(path.into());
    }
    let home = std::env::var_os("HOME")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
    Ok(PathBuf::from(home).join(".roundup/rupd.sock"))
}
