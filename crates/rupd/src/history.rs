use std::collections::HashMap;

use agents::history::{HistoryQuery, HistoryRecords, HistorySource, read_history};
use contracts::ActorKind;
use contracts::history::{HistoryRead, HistoryReadParams, HistoryTodo, MAX_HISTORY_LIMIT};
use rpc::{RpcError, code};

use crate::{Conn, Daemon, data};

type Owners = Vec<(u32, String)>;

impl Daemon {
    pub(crate) async fn history_read(
        &self,
        _conn: &mut Conn,
        p: HistoryReadParams,
    ) -> Result<HistoryRead, RpcError> {
        if p.limit == 0 {
            return Err(RpcError::new(code::INVALID_PARAMS, "limit is at least 1"));
        }
        let records = self.history_records().await?;
        let query = HistoryQuery {
            since: p.since,
            before: p.before,
            limit: p.limit.min(MAX_HISTORY_LIMIT) as usize,
            todo: p.todo,
        };
        let claude = self.agents.history_claude();
        let agy = self.agents.history_agy();
        agents::lane::unlaned()
            .joined(move || {
                let mut sources: Vec<&dyn HistorySource> = vec![&claude];
                sources.extend(agy.as_ref().map(|agy| agy as &dyn HistorySource));
                read_history(&sources, &records, &query)
            })
            .await
            .map_err(RpcError::internal)?
    }

    pub(crate) async fn history_records(&self) -> Result<HistoryRecords, RpcError> {
        let (todos, owners, sent) = data::blocking(self.data_dir.join("project.db"), |db| {
            let todos = todos::Todos::list_through(db).map_err(to_sql)?;
            let owners = owners(db)?;
            let sent = sent(db)?;
            Ok((todos, owners, sent))
        })
        .await
        .map_err(RpcError::internal)?;
        let owned = self.agents.history_sessions(&self.project).await?;
        let mut agents = owned.agents;
        let todo_of = |id: u32| {
            todos
                .iter()
                .find(|todo| todo.id == id)
                .map(|todo| HistoryTodo {
                    id,
                    pr: todo.pr,
                    done: todo.done,
                })
        };
        let mut served: HashMap<&str, u32> = HashMap::new();
        for todo in &todos {
            if let Some(owner) = todo.owner.as_ref().filter(|o| o.kind == ActorKind::Agent) {
                served.insert(owner.id.as_str(), todo.id);
            }
        }
        for (todo, agent) in &owners {
            served.entry(agent.as_str()).or_insert(*todo);
        }
        for record in &mut agents {
            let id = record
                .todo
                .as_ref()
                .map(|todo| todo.id)
                .or_else(|| served.get(record.agent.as_str()).copied());
            record.todo = id.and_then(todo_of);
        }
        Ok(HistoryRecords {
            roots: owned.roots,
            agents,
            sent,
        })
    }
}

fn to_sql(err: RpcError) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(err))
}

fn owners(db: &rusqlite::Connection) -> rusqlite::Result<Owners> {
    let mut stmt = db.prepare(
        "SELECT DISTINCT todo, json_extract(after_values, '$.owner.id') FROM changes
         WHERE json_extract(after_values, '$.owner.kind') = 'agent'",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, u32>(0)?, row.get::<_, String>(1)?))
    })?;
    rows.collect()
}

fn sent(db: &rusqlite::Connection) -> rusqlite::Result<Vec<(String, String)>> {
    let mut stmt = db.prepare("SELECT body, from_actor FROM messages WHERE body != ''")?;
    let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    rows.collect()
}
