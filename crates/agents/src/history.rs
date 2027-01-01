use crate::core::{State, here};
use std::path::{Path, PathBuf};

use contracts::agent::NodeKind;
use contracts::history::{HistoryAsk, HistoryEngineCount, HistoryMark, HistoryRead, HistoryTodo};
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

pub struct AskMessage {
    pub text: String,
    pub marks: Vec<HistoryMark>,
}

pub trait HistorySource: Send + Sync {
    fn engine(&self) -> &'static str;
    fn first_message(&self, records: &HistoryRecords, id: &str) -> Option<AskMessage>;
    fn read(&self, records: &HistoryRecords, query: &HistoryQuery) -> Result<EngineRead, RpcError>;
}

const MAX_ASKS: usize = 200;

pub struct AgentSessions {
    pub roots: Vec<PathBuf>,
    pub agents: Vec<AgentRecord>,
}

impl crate::Agents {
    pub async fn history_sessions(&self, project: &Path) -> Result<AgentSessions, RpcError> {
        let mut roots = vec![
            project.to_path_buf(),
            project.join(".roundup").join("worktrees"),
        ];
        roots.extend(self.shared.git.worktree_parent(project));
        self.shared
            .on_state(here!(), move |state| Self::owned_sessions(state, roots))
            .await
    }

    fn owned_sessions(
        state: &State<'_>,
        mut roots: Vec<PathBuf>,
    ) -> Result<AgentSessions, RpcError> {
        let tree = state.shared().tree()?;
        let mut agents = Vec::new();
        let rail = state.rail();
        for node in &tree {
            if let Some(worktree) = node.worktree() {
                roots.push(PathBuf::from(worktree.path));
            }
            if node.kind() != NodeKind::Agent {
                continue;
            }
            let step = node
                .ancestors(&tree)
                .next()
                .is_some_and(|parent| parent.kind() == NodeKind::Extension);
            let sessions = rail
                .conversation(crate::rail::agent_id(&node.id)?)?
                .map(|(session, _)| session)
                .into_iter()
                .collect();
            let todo = step
                .then(|| node.name.strip_prefix('#'))
                .flatten()
                .and_then(|rest| rest.split(' ').next())
                .and_then(|number| number.parse().ok())
                .map(|id| HistoryTodo {
                    id,
                    pr: None,
                    done: false,
                });
            agents.push(AgentRecord {
                agent: node.id.clone(),
                sessions,
                step,
                todo,
            });
        }
        roots.sort();
        roots.dedup();
        Ok(AgentSessions { roots, agents })
    }

    pub fn history_agy(&self) -> Option<crate::AgyHistory> {
        std::env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .map(|home| crate::AgyHistory::new(Path::new(&home)))
    }

    pub fn history_claude(&self) -> crate::claude_code::history::ClaudeHistory {
        self.launcher.history()
    }
}

pub fn read_history(
    sources: &[&dyn HistorySource],
    records: &HistoryRecords,
    query: &HistoryQuery,
) -> Result<HistoryRead, RpcError> {
    let mut asks = Vec::new();
    let mut engines = Vec::new();
    for source in sources {
        let read = source.read(records, query)?;
        asks.extend(read.asks);
        engines.push(HistoryEngineCount {
            engine: source.engine().to_owned(),
            sessions: read.sessions,
            unreadable: read.unreadable,
        });
    }
    asks.sort_by(|a, b| b.start.cmp(&a.start).then_with(|| a.id.cmp(&b.id)));
    asks.truncate(query.limit.min(MAX_ASKS));
    Ok(HistoryRead { asks, engines })
}
