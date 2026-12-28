use std::path::PathBuf;

use contracts::history::{HistoryAsk, HistoryTodo};
use rpc::RpcError;

pub struct HistoryQuery {
    pub since: Option<i64>,
    pub before: Option<i64>,
    pub limit: usize,
    pub todo: Option<u32>,
}

pub struct AgentRecord {
    pub agent: String,
    pub sessions: Vec<String>,
    pub step: bool,
    pub todo: Option<HistoryTodo>,
}

pub struct HistoryRecords {
    pub roots: Vec<PathBuf>,
    pub agents: Vec<AgentRecord>,
    pub sent: Vec<(String, String)>,
}

#[derive(Default)]
pub struct EngineRead {
    pub asks: Vec<HistoryAsk>,
    pub sessions: u32,
    pub unreadable: u32,
}

pub trait HistorySource: Send + Sync {
    fn engine(&self) -> &'static str;
    fn read(&self, records: &HistoryRecords, query: &HistoryQuery) -> Result<EngineRead, RpcError>;
}
