mod answer;
mod deletion;
mod error;
pub use deletion::{restore, retain};
pub use error::Error;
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

use std::sync::Mutex;

use async_trait::async_trait;
use contracts::pad::PadName;
use contracts::{Actor, EventData};
use rpc::{Ctx, Module, RpcError};
use serde_json::Value;

use operations::{found, get, wrote};
use store::Store;
pub use store::{PadDeletion, PadSource, PadSourceState, set_text_in, source, source_state};

pub struct Pads {
    store: Mutex<Store>,
    roster: std::sync::OnceLock<Box<dyn Fn() -> Vec<String> + Send + Sync>>,
    clock: Box<dyn Fn() -> i64 + Send + Sync>,
}

impl Pads {
    #[cfg(feature = "test-support")]
    pub fn hold(&self) -> impl Sized + '_ {
        self.store.lock()
    }

    pub fn get(&self, name: &str) -> Result<Option<contracts::pad::Pad>, RpcError> {
        Ok(self.store()?.get(name).map_err(Error::internal)?)
    }

    pub fn waiting_in(&self, text: &str) -> Result<Option<String>, RpcError> {
        let store = self.store()?;
        let mut names: Vec<String> = Vec::new();
        let mut open = 0;
        for url in text.split("roundup://pad/").skip(1).map(|rest| {
            rest.split(|c: char| c.is_whitespace() || ")]>\"'".contains(c))
                .next()
        }) {
            let link = format!("roundup://pad/{}", url.unwrap_or_default());
            let Ok(link) = reference::parse(&link) else {
                continue;
            };
            if names.contains(&link.name) {
                continue;
            }
            let Some(pad) = store.get(&link.name).map_err(Error::internal)? else {
                continue;
            };
            let kept = pick::keep(store.picks(&pad.name).map_err(Error::internal)?, &pad.text);
            open += pick::blocks(&pad.text).len().saturating_sub(kept.len());
            names.push(link.name);
        }
        Ok((open > 0).then(|| pick::waiting(open)))
    }

    pub fn was_deleted(&self, name: &str) -> Result<bool, RpcError> {
        let found = self
            .store()?
            .db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pad_deletions WHERE json_extract(record,'$.pad.name')=?1)",
                [name],
                |r| r.get(0),
            )
            .map_err(Error::internal)?;
        Ok(found)
    }

    pub fn list_all(&self) -> Result<Vec<contracts::pad::Pad>, RpcError> {
        Ok(self.store()?.list().map_err(Error::internal)?)
    }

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
