//! SCL8673: a settled Workstream's Door names the children it thinks are finished in one call; the
//! Daemon checks each against the rule and removes the ones that meet it as the user's own
//! restorable removal, so `rail.restore` and `todo.restore` bring them back.

use std::collections::HashSet;

use contracts::agent::NodeKind;
use contracts::workstream::{
    ClearFinished, ClearFinishedParams, ClearItem, ClearKind, ClearRefusal,
};
use contracts::{Actor, ActorKind};
use rpc::{RpcError, code};
use serde_json::json;

use crate::rewind::belongs;
use crate::{Conn, Daemon};

fn item(kind: ClearKind, id: impl ToString, name: &str, reason: Option<ClearRefusal>) -> ClearItem {
    ClearItem {
        kind,
        id: id.to_string(),
        name: name.to_owned(),
        reason,
    }
}

/// The count line of the Door's summary: a kind with none is left out.
fn summary(cleared: &[ClearItem], restore: &str) -> String {
    let counts: Vec<String> = [(ClearKind::Agent, "Agent"), (ClearKind::Todo, "Todo")]
        .into_iter()
        .filter_map(|(kind, word)| {
            let n = cleared.iter().filter(|c| c.kind == kind).count();
            (n > 0).then(|| format!("{n} {word}{}", if n == 1 { "" } else { "s" }))
        })
        .collect();
    if counts.is_empty() {
        "Cleared nothing.".to_owned()
    } else {
        format!("Cleared {}. Restore: {restore}", counts.join(", "))
    }
}

fn adopted_by_another(
    nodes: &[contracts::agent::RailNode],
    node: &contracts::agent::RailNode,
) -> bool {
    node.worktree().is_some_and(|mine| {
        nodes.iter().any(|other| {
            other.id != node.id
                && other.kind() == NodeKind::Agent
                && other.worktree().is_some_and(|w| w.path == mine.path)
        })
    })
}

impl Daemon {
    pub(crate) async fn workstream_clear_finished(
        &self,
        conn: &mut Conn,
        p: ClearFinishedParams,
    ) -> Result<ClearFinished, RpcError> {
        let ClearFinishedParams { id, agents, todos } = p;
        let reader = self.reader();
        let nodes = reader.rail().await?;
        let door = nodes
            .iter()
            .find(|n| n.id == id && n.kind() == NodeKind::Workstream)
            .ok_or_else(|| RpcError::not_found(&id))?;
        if conn.actor.kind != ActorKind::Agent || conn.actor.id != door.id {
            return Err(RpcError::forbidden(
                "only the Door of a Workstream clears its finished work",
            ));
        }
        if agents.is_empty() && todos.is_empty() {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "name at least one child to clear",
            ));
        }
        let open_jobs: HashSet<String> = {
            let messages = self
                .sender
                .get()
                .ok_or_else(|| RpcError::internal("Messages are not open"))?;
            self.agents
                .open_jobs(|agent| {
                    Ok(messages
                        .result_reports(agent)?
                        .into_iter()
                        .map(|report| report.attempt)
                        .collect())
                })?
                .into_iter()
                .map(|job| job.id)
                .collect()
        };
        let mut user = conn.clone();
        user.actor = Actor::user();

        let mut cleared = Vec::new();
        let mut refused = Vec::new();
        let mut seen = HashSet::new();

        let mut clear_agents = Vec::new();
        for wanted in agents.iter().filter(|w| seen.insert(w.to_string())) {
            let node = nodes
                .iter()
                .find(|n| n.id == *wanted)
                .or_else(|| nodes.iter().find(|n| n.name == *wanted))
                .ok_or_else(|| RpcError::not_found(wanted))?;
            let named = |reason| item(ClearKind::Agent, &node.id, &node.name, reason);
            if node.kind() != NodeKind::Agent || !belongs(&nodes, node, &door.id) {
                refused.push(named(Some(ClearRefusal::NotInWorkstream)));
                continue;
            }
            let stopped = node.door().and_then(|door| door.ended_by)
                == Some(contracts::agent::EndedBy::UserStop);
            let adopted = adopted_by_another(&nodes, node);
            let reason = if open_jobs.contains(&node.id) && !stopped {
                Some(ClearRefusal::NotFinished)
            } else {
                self.agents.clear_refusal(node, adopted).await?
            };
            match reason {
                Some(reason) => refused.push(named(Some(reason))),
                None => {
                    clear_agents.push(node.id.clone());
                    cleared.push(named(None));
                }
            }
        }

        let all_todos: Vec<contracts::todo::TodoRow> = reader
            .call(
                "todo",
                "todo.list",
                serde_json::Value::Null,
                Actor::daemon(),
            )
            .await?;
        let open = |t: &&contracts::todo::TodoRow| !t.done;
        let mut clear_todos = Vec::new();
        let mut seen_todos = HashSet::new();
        for wanted in todos.iter().filter(|w| seen_todos.insert(**w)) {
            let todo = all_todos
                .iter()
                .find(|t| t.id == *wanted)
                .ok_or_else(|| RpcError::not_found(format!("todo {wanted}")))?;
            let named = |reason| item(ClearKind::Todo, todo.id, &todo.title, reason);
            let reason = if todo.home.as_deref() != Some(&door.id) {
                Some(ClearRefusal::NotInWorkstream)
            } else if !todo.done {
                Some(ClearRefusal::OpenTodo)
            } else if all_todos
                .iter()
                .filter(open)
                .any(|t| t.blockers.contains(&todo.id))
            {
                Some(ClearRefusal::BlockerOfOpenTodo)
            } else {
                None
            };
            match reason {
                Some(reason) => refused.push(named(Some(reason))),
                None => {
                    clear_todos.push(todo.id);
                    cleared.push(named(None));
                }
            }
        }

        let key = format!("clear-{}-{}", door.id, provenance::now_ms());
        if !clear_todos.is_empty() {
            Box::pin(self.route(
                &mut user,
                "todo.delete",
                json!({"operation": format!("{key}-todos"), "ids": clear_todos}),
            ))
            .await?;
        }
        let mut owners = Vec::new();
        if !clear_agents.is_empty() {
            let caller = Actor::user();
            let retention = format!("{key}-agents");
            let selected = clear_agents.clone();
            let (_, moved) = self
                .agents
                .clear_reversible(
                    Actor::user(),
                    clear_agents,
                    &retention.clone(),
                    move |db, removal| {
                        todos::Todos::retain_workstream_in(db, &caller, &retention, &[])?;
                        let moved = todos::Todos::remove_owners_in(
                            db,
                            &Actor::daemon(),
                            &retention,
                            &selected,
                        )?;
                        let first = selected
                            .first()
                            .ok_or_else(|| RpcError::internal("clear without an Agent"))?;
                        crate::removal::removal_touch(
                            db,
                            &caller,
                            first,
                            Some(&retention),
                            removal,
                        )?;
                        Ok(moved)
                    },
                )
                .await?;
            owners = moved;
        }
        self.publish_removal(Vec::new(), owners)?;
        let restore = contracts::link::object_link("restore", &key, &self.project_key);
        Ok(ClearFinished {
            summary: summary(&cleared, &restore),
            cleared,
            refused,
            operation: key,
        })
    }
}

#[cfg(test)]
mod tests {
    use contracts::agent::{AgentNode, DoorFacts, NodeBase, RailNode, Role, Worktree};

    use super::*;

    fn agent(id: &str, path: Option<&str>) -> RailNode {
        RailNode {
            base: NodeBase {
                id: id.into(),
                ..Default::default()
            },
            role: Role::Agent(AgentNode {
                door: DoorFacts {
                    worktree: path.map(|path| Worktree {
                        path: path.into(),
                        branch: "b".into(),
                        base: "main".into(),
                        adopted: false,
                    }),
                    ..Default::default()
                },
                ..Default::default()
            }),
        }
    }

    #[test]
    fn scl10306b_a_stopped_child_whose_worktree_another_agent_adopted_is_cleared_and_the_worktree_stays()
     {
        let stopped = agent("1", Some("/w/a"));
        let nodes = [
            stopped.clone(),
            agent("2", Some("/w/a")),
            agent("3", Some("/w/b")),
        ];
        assert!(adopted_by_another(&nodes, &stopped));
        assert!(!adopted_by_another(&nodes, &nodes[2]));
        assert!(!adopted_by_another(&nodes[..1], &stopped));
    }
}
