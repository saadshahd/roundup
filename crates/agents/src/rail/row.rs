use super::*;
use contracts::agent::{
    AgentNode, DoorFacts, NodeBase, Ordinal, RailVisibility, Role, SpawnRole, WorkstreamNode,
};
use rusqlite::{
    Row,
    types::{FromSql, FromSqlError, FromSqlResult, ValueRef},
};
use serde::de::{DeserializeOwned, IntoDeserializer, value::StrDeserializer};
use serde::{Deserialize, Serialize};

pub(super) struct Word<T>(pub T);

impl<T: DeserializeOwned> FromSql for Word<T> {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let text: StrDeserializer<'_, serde::de::value::Error> =
            value.as_str()?.into_deserializer();
        T::deserialize(text)
            .map(Word)
            .map_err(|error| FromSqlError::Other(Box::new(error)))
    }
}

struct Json<T>(T);

impl<T: DeserializeOwned> FromSql for Json<T> {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        serde_json::from_slice(value.as_bytes()?)
            .map(Json)
            .map_err(|error| FromSqlError::Other(Box::new(error)))
    }
}

fn word(value: &impl serde::Serialize) -> Result<String, StoreError> {
    match serde_json::to_value(value)? {
        serde_json::Value::String(word) => Ok(word),
        other => Err(StoreError::internal(format!("{other} is not a word"))),
    }
}

pub(super) const COLUMNS: &str = "SELECT id, kind, name, parent, ord, attempt, terminal_id,
                worktree_path, worktree_branch, worktree_base, work, model, effort, engine,
                conversation_id, conversation_cwd, auto, finished, opening_prompt, alert_level, start_attribution, visibility, machine, worktree_adopted, ci, route_reason, later, later_until, returned_at, settled, run_end FROM nodes";

pub(super) struct NodeRow {
    id: i64,
    kind: NodeKind,
    name: String,
    parent: Option<i64>,
    order: u32,
    attempt: i64,
    terminal_id: Option<String>,
    worktree: Option<Worktree>,
    work: Option<Order>,
    model: Option<String>,
    effort: Option<String>,
    engine: Option<String>,
    can_resume: bool,
    auto: bool,
    pub finished: u64,
    mode_prompt: Option<String>,
    alert_level: contracts::agent::AlertLevel,
    start_attribution: Option<StartAttribution>,
    visibility: RailVisibility,
    machine: Option<String>,
    ci: Option<CiLink>,
    route_reason: Option<String>,
    later: bool,
    later_until: Option<i64>,
    returned_at: Option<i64>,
    settled: bool,
    conversation: Option<String>,
    end: Option<KeptEnd>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KeptEnd {
    pub attempt: String,
    pub end: contracts::agent::RunEnd,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<contracts::Status>,
}

impl NodeRow {
    pub(super) fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        let worktree = match (
            row.get::<_, Option<String>>(7)?,
            row.get::<_, Option<String>>(8)?,
            row.get::<_, Option<String>>(9)?,
        ) {
            (Some(path), Some(branch), Some(base)) => Some(Worktree {
                path,
                branch,
                base,
                adopted: row.get(23)?,
            }),
            _ => None,
        };
        Ok(Self {
            id: row.get(0)?,
            kind: row.get::<_, Word<NodeKind>>(1)?.0,
            name: row.get(2)?,
            parent: row.get(3)?,
            order: row.get(4)?,
            attempt: row.get(5)?,
            terminal_id: row.get(6)?,
            worktree,
            work: row
                .get_ref(10)?
                .as_str_or_null()?
                .and_then(|json| serde_json::from_str(json).ok()),
            model: row.get(11)?,
            effort: row.get(12)?,
            engine: row.get(13)?,
            can_resume: !matches!(row.get_ref(14)?, ValueRef::Null)
                && !matches!(row.get_ref(15)?, ValueRef::Null),
            auto: row.get(16)?,
            finished: row.get::<_, i64>(17)?.cast_unsigned(),
            mode_prompt: row.get(18)?,
            alert_level: row.get::<_, Json<_>>(19)?.0,
            start_attribution: row
                .get_ref(20)?
                .as_str_or_null()?
                .map(|_| row.get::<_, Json<_>>(20).map(|json| json.0))
                .transpose()?,
            visibility: row.get::<_, Word<RailVisibility>>(21)?.0,
            machine: row.get(22)?,
            ci: row
                .get_ref(24)?
                .as_str_or_null()?
                .and_then(|json| serde_json::from_str(json).ok()),
            route_reason: row.get(25)?,
            later: row.get(26)?,
            later_until: row.get(27)?,
            returned_at: row.get(28)?,
            settled: row.get(29)?,
            conversation: row.get(14)?,
            end: row
                .get_ref(30)?
                .as_str_or_null()?
                .and_then(|json| serde_json::from_str(json).ok()),
        })
    }

    pub(super) fn into_node(self) -> RailNode {
        let base = NodeBase {
            id: self.id.to_string(),
            name: self.name,
            parent: self.parent.map(|id| id.to_string()),
            order: self.order,
            visibility: self.visibility,
            alert_level: self.alert_level,
            later: self.later,
            later_until: self.later_until,
            returned_at: self.returned_at,
            settled: self.settled,
        };
        let attempt = Ordinal::new(self.attempt).or_else(|| self.ci.is_some().then(Ordinal::first));
        let end = self.end.filter(|kept| {
            self.can_resume
                && attempt
                    .as_ref()
                    .is_some_and(|now| *now == kept.attempt.as_str())
        });
        let door = |work| DoorFacts {
            ended_by: end.as_ref().map(|kept| kept.end.ended_by),
            status: end.and_then(|kept| kept.status),
            attempt,
            status_revision: None,
            final_text: None,
            terminal_id: self.terminal_id,
            worktree: self.worktree,
            can_resume: self.can_resume,
            has_conversation: self.can_resume,
            conversation: self.conversation,
            yolo: false,
            feedback_drafts: 0,
            channel: None,
            work,
            undelivered: None,
            stray: Vec::new(),
            engine: self.engine,
            model: self.model,
            effort: self.effort,
            route_reason: self.route_reason,
            inbox: None,
            tool_call: None,
            unreachable: None,
            resume: None,
            overview: None,
            start_attribution: self.start_attribution,
            kept_terminal: None,
            waits: Vec::new(),
        };
        let role = match self.kind {
            NodeKind::Group | NodeKind::Extension => Role::Group(Default::default()),
            NodeKind::Workstream => Role::Workstream(WorkstreamNode {
                door: door(Some(self.work.unwrap_or_else(workstream_order))),
                workstream_state: None,
                auto: self.auto,
                waiting: None,
            }),
            NodeKind::Agent => Role::Agent(AgentNode {
                mode_prompt: self.mode_prompt,
                machine: self.machine,
                place: self.ci.map(|ci| ci.place),
                takes_notes: None,
                can_make_workstream: false,
                can_save_as_mode: false,
                can_continue_here: false,
                can_call_it_a_day: false,
                can_switch_permissions: false,
                can_pick_up: false,
                pr_need: None,
                pr_number: None,
                door: door(self.work),
            }),
        };
        RailNode { base, role }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CiLink {
    pub agent: String,
    pub hold: String,
    pub todo: u32,
    pub place: contracts::agent::Place,
    #[serde(default)]
    pub dir: Option<String>,
    #[serde(default)]
    pub status: Option<contracts::Status>,
}

#[derive(Default)]
pub struct NewAgent<'a> {
    pub name: &'a str,
    pub parent: Option<&'a str>,
    pub work: Option<&'a Order>,
    pub start_attribution: Option<&'a StartAttribution>,
    pub visibility: RailVisibility,
    pub spawn_prompt: Option<&'a str>,
    pub spawner: Option<&'a str>,
    pub role: Option<SpawnRole>,
    pub engine: Option<&'a str>,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub route_reason: Option<&'a str>,
    pub mode_prompt: Option<&'a str>,
    pub pin: Option<&'a contracts::agent::Pin>,
    pub machine: Option<&'a str>,
}

impl Rail {
    pub fn spawner(&self, id: AgentId) -> Result<Option<String>, StoreError> {
        self.node(id)?;
        Ok(self.db.query_row(
            "SELECT spawner FROM nodes WHERE id = ?",
            params![id.get()],
            |row| row.get(0),
        )?)
    }

    pub fn insert_agent(&mut self, new: NewAgent<'_>) -> Result<RailNode, StoreError> {
        let work = new.work.map(serde_json::to_string).transpose()?;
        let start_attribution = new
            .start_attribution
            .map(serde_json::to_string)
            .transpose()?;
        let role = new.role.map(|role| role.as_str());
        let visibility = word(&new.visibility)?;
        let pin = new.pin.map(serde_json::to_string).transpose()?;
        let tx = self.db.transaction()?;
        let nodes = load(&tx)?;
        check_parent(&nodes, NodeKind::Agent, new.parent)?;
        let order = siblings(&nodes, new.parent).len() as i64;
        tx.execute(
            "INSERT INTO nodes (kind, name, parent, ord, work, start_attribution, visibility,
                    spawn_prompt, spawner, role, engine, model, effort, route_reason, opening_prompt, machine, pin)
                VALUES ('agent', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                new.name,
                new.parent,
                order,
                work,
                start_attribution,
                visibility,
                new.spawn_prompt,
                new.spawner,
                role,
                new.engine,
                new.model,
                new.effort,
                new.route_reason,
                new.mode_prompt,
                new.machine,
                pin,
            ],
        )?;
        let id = tx.last_insert_rowid().to_string();
        tx.commit()?;
        self.node(agent_id(&id)?)
    }
}

impl Rail {
    pub fn ensure_ci_agent(
        &mut self,
        name: &str,
        link: &CiLink,
    ) -> Result<(RailNode, bool), StoreError> {
        let tx = self.db.transaction()?;
        let found: Option<i64> = tx
            .query_row(
                "SELECT id FROM nodes WHERE ci IS NOT NULL
                    AND json_extract(ci, '$.hold') = ?1 AND json_extract(ci, '$.agent') = ?2",
                params![link.hold, link.agent],
                |row| row.get(0),
            )
            .optional()?;
        let (id, made) = match found {
            Some(id) => (id, false),
            None => {
                let nodes = load(&tx)?;
                let order = siblings(&nodes, None).len() as i64;
                tx.execute(
                    "INSERT INTO nodes (kind, name, parent, ord, visibility, ci)
                        VALUES ('agent', ?, NULL, ?, ?, ?)",
                    params![
                        name,
                        order,
                        word(&RailVisibility::default())?,
                        serde_json::to_string(link)?,
                    ],
                )?;
                (tx.last_insert_rowid(), true)
            }
        };
        tx.commit()?;
        Ok((self.node(agent_id(&id.to_string())?)?, made))
    }

    pub fn update_ci_link(
        &mut self,
        id: AgentId,
        change: impl FnOnce(&mut CiLink),
    ) -> Result<(), StoreError> {
        if let Some(mut link) = self.ci_link(id)? {
            change(&mut link);
            self.db.execute(
                "UPDATE nodes SET ci = ? WHERE id = ?",
                params![serde_json::to_string(&link)?, id.get()],
            )?;
        }
        Ok(())
    }

    pub fn ci_link(&self, id: AgentId) -> Result<Option<CiLink>, StoreError> {
        Ok(self
            .db
            .query_row(
                "SELECT ci FROM nodes WHERE id = ?",
                params![id.get()],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok()))
    }
}

impl Rail {
    pub fn keep_facts(&mut self, id: AgentId, facts: &str) -> Result<(), StoreError> {
        self.db.execute(
            "UPDATE nodes SET facts = ? WHERE id = ?",
            params![facts, id.get()],
        )?;
        Ok(())
    }

    pub fn kept_facts(&self) -> Result<Vec<(AgentId, String)>, StoreError> {
        let mut kept = self
            .db
            .prepare("SELECT CAST(id AS TEXT), facts FROM nodes WHERE facts IS NOT NULL")?;
        let rows = kept
            .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(id, facts)| Some((AgentId::parse(&id)?, facts)))
            .collect())
    }
}
