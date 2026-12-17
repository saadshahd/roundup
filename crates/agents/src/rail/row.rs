//! The one typed mapping of a `nodes` row: `NodeRow` reads it, `NewAgent` writes an Agent.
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

/// A column holding one serde word of `T`; a stored text `T` does not name fails the read.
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

/// A column holding one JSON document; a document `T` does not read fails the read.
struct Json<T>(T);

impl<T: DeserializeOwned> FromSql for Json<T> {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        serde_json::from_slice(value.as_bytes()?)
            .map(Json)
            .map_err(|error| FromSqlError::Other(Box::new(error)))
    }
}

/// The stored spelling of a unit enum: its serde word.
fn word(value: &impl serde::Serialize) -> Result<String, StoreError> {
    match serde_json::to_value(value)? {
        serde_json::Value::String(word) => Ok(word),
        other => Err(StoreError::internal(format!("{other} is not a word"))),
    }
}

/// The columns `load_with` selects, in `NodeRow::read`'s order. The `opening_prompt` column holds a
/// Mode's `mode_prompt`: Project migrations only add (MG1), so the column keeps its first name.
pub(super) const COLUMNS: &str = "SELECT id, kind, name, parent, ord, attempt, terminal_id,
                worktree_path, worktree_branch, worktree_base, work, model, effort, engine,
                conversation_id, conversation_cwd, auto, finished, opening_prompt, alert_level, start_attribution, visibility, machine, worktree_adopted, ci, card_asks, route_reason, snoozed_until, later FROM nodes";

/// One stored node, before live Agent facts are applied.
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
    card_asks: Option<Vec<contracts::agent::CardAsk>>,
    route_reason: Option<String>,
    snoozed_until: Option<i64>,
    later: bool,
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
            // An unreadable stored Order reads as none, as before.
            work: row
                .get_ref(10)?
                .as_str_or_null()?
                .and_then(|json| serde_json::from_str(json).ok()),
            model: row.get(11)?,
            effort: row.get(12)?,
            engine: row.get(13)?,
            // R3696c: SQL null predicates cost 280 extra VM steps per forty nodes.
            // Borrow the fields without copying conversation text; presentation gates
            // availability on the live Attempt (R16).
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
            // An unreadable stored link reads as none, as an Order does.
            ci: row
                .get_ref(24)?
                .as_str_or_null()?
                .and_then(|json| serde_json::from_str(json).ok()),
            card_asks: row
                .get_ref(25)?
                .as_str_or_null()?
                .and_then(|json| serde_json::from_str(json).ok()),
            route_reason: row.get(26)?,
            snoozed_until: row.get(27)?,
            later: row.get(28)?,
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
        };
        let attempt = Ordinal::new(self.attempt).or_else(|| self.ci.is_some().then(Ordinal::first));
        let door = |work| DoorFacts {
            status: None,
            attempt,
            status_revision: None,
            final_text: None,
            terminal_id: self.terminal_id,
            worktree: self.worktree,
            can_resume: self.can_resume,
            has_conversation: self.can_resume,
            yolo: false,
            feedback_draft: false,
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
            ended_by: None,
        };
        let role = match self.kind {
            // An Extension's node is built by the Daemon, never stored.
            NodeKind::Group | NodeKind::Extension => Role::Group,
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
                card_asks: self.card_asks,
                snoozed_until: self.snoozed_until,
                pr_need: None,
                pr_number: None,
                door: door(self.work),
            }),
        };
        RailNode { base, role }
    }
}

/// HU14: what a CI Agent's node keeps of the report that made it: the agent key of its reports,
/// the hold and Todo they name, and where it runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CiLink {
    pub agent: String,
    pub hold: String,
    pub todo: u32,
    pub place: contracts::agent::Place,
    /// HU41, HU33: the Extension folder whose Mode the node sits under.
    #[serde(default)]
    pub dir: Option<String>,
    /// HU41: the last Status a report set, which a restart reads back.
    #[serde(default)]
    pub status: Option<contracts::Status>,
}

/// A new Agent, every column it starts with.
pub struct NewAgent<'a> {
    pub name: &'a str,
    pub parent: Option<&'a str>,
    pub work: Option<&'a Order>,
    pub start_attribution: Option<&'a StartAttribution>,
    pub visibility: RailVisibility,
    pub spawn_prompt: Option<&'a str>,
    /// O13: the Agent that started it.
    pub spawner: Option<&'a str>,
    pub role: Option<SpawnRole>,
    /// U3802: the Engine the Agent starts; `None` keeps the current Adapter.
    pub engine: Option<&'a str>,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub route_reason: Option<&'a str>,
    pub mode_prompt: Option<&'a str>,
    /// A8645e: the pin its parent wrote, kept as given.
    pub pin: Option<&'a contracts::agent::Pin>,
    /// MC13: the Machine it runs on; `None` is this Mac.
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

    /// Append an Agent with all its columns in one statement and one transaction; a failed write
    /// leaves no node.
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
    /// HU14: the node of CI Agent `link.agent` of `link.hold`, made once; a node that is there is
    /// returned as it stands. A CI Agent is a root Agent with no Terminal.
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

    /// HU41: rewrites the link of CI Agent `id`'s node through `change`; a node with no link stays.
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

    /// HU14: the link of a CI Agent's node; `None` for any other node.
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
