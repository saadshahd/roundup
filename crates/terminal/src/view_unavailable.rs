use contracts::terminal::{TextPlace, Turn};

use super::*;

pub enum ViewStream {}

impl ViewStream {
    pub fn place(&self) -> ViewPlace {
        match *self {}
    }

    pub async fn next(&mut self) -> Option<Output> {
        match *self {}
    }
}

impl Terminals {
    pub fn subscribe_view(&self, _: &str, _: Option<u64>) -> Result<ViewStream, RpcError> {
        Err(unavailable())
    }

    pub fn text(&self, _: &str, _: TextPlace, _: TextPlace) -> Result<String, RpcError> {
        Err(unavailable())
    }

    pub fn turns(&self, _: &str) -> Result<Vec<Turn>, RpcError> {
        Err(unavailable())
    }
}

fn unavailable() -> RpcError {
    Error::conflict("this Daemon is built without libghostty-vt, so it has no Terminal views")
        .into()
}
