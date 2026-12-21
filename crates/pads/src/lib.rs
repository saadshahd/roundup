//! Pads: markdown notes, app-stored or as files. Owner: pads Builder.

mod answer;
mod deletion;
mod error;
pub use error::Error;
mod files;
pub use deletion::{restore, retain};
mod moving;
mod name;
mod operations;
pub mod pick;
pub mod reference;
mod rename;
mod settle;
pub use settle::Settled;
pub mod section;
mod store;

use std::path::PathBuf;
use std::sync::Mutex;

use async_trait::async_trait;
use contracts::pad::PadName;
use contracts::{Actor, EventData};
use rpc::{Ctx, Module, RpcError};
use serde_json::Value;

use operations::{found, get, wrote};
use store::Store;
pub use store::{
    PadDeletion, PadSource, PadSourceState, files_on, set_text_in, source, source_state,
};

pub struct Pads {
    store: Mutex<Store>,
    files_dir: PathBuf,
    roster: std::sync::OnceLock<Box<dyn Fn() -> Vec<String> + Send + Sync>>,
    clock: Box<dyn Fn() -> i64 + Send + Sync>,
}

impl Pads {
    /// One Pad by name, as `pad.read` finds it, logging no Touch.
    pub fn get(&self, name: &str) -> Result<Option<contracts::pad::Pad>, RpcError> {
        Ok(self.store()?.get(name).map_err(Error::internal)?)
    }

    pub fn was_deleted(&self, name: &str) -> Result<bool, RpcError> {
        let held = self
            .store()?
            .db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pad_deletions WHERE json_extract(record,'$.pad.name')=?1)",
                [name],
                |r| r.get(0),
            )
            .map_err(Error::internal)?;
        Ok(held)
    }

    /// A Pad of this name left a deletion receipt, so a `NOT_FOUND` for it is an answer, not a fault.
    /// Every Pad, as `pad.list` replies. It logs no Touch.
    pub fn list_all(&self) -> Result<Vec<contracts::pad::Pad>, RpcError> {
        Ok(self.store()?.list().map_err(Error::internal)?)
    }

    /// `pad.move`: the Daemon has checked `home` against the Rail (P12).
    pub async fn set_home(
        &self,
        ctx: &Ctx,
        name: &str,
        home: Option<String>,
    ) -> Result<contracts::pad::Pad, RpcError> {
        let name = name.to_owned();
        Ok(self
            .move_to(ctx, contracts::pad::MoveParams { name, home })
            .await?)
    }
}

#[async_trait]
impl Module for Pads {
    fn namespaces(&self) -> &'static [&'static str] {
        &["pad"]
    }

    fn revision(&self) -> Option<u64> {
        storage::revision(&self.store().ok()?.db).ok()
    }

    async fn call(&self, ctx: &Ctx, method: &str, value: Value) -> Result<Value, RpcError> {
        contracts::pads_methods!(rpc::dispatch_methods, Pads, self, ctx, method, value)
    }
}

/// Files temporarily renamed beside their originals, so rollback does not reconstruct text
/// from SQLite or lose external edits, permissions or symlinks.
#[derive(Default)]
pub struct RemovalFiles {
    files: Vec<(PathBuf, tempfile::TempPath)>,
    committed: bool,
}
