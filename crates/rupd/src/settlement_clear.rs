use std::collections::HashSet;

use agents::ClearFacts;
use contracts::agent::{NodeKind, RailNode, RemoveSelectionParams};
use contracts::workstream::{
    ClearFinished, ClearFinishedParams, ClearItem, ClearKind, ClearRefusal,
};
use contracts::{Actor, ActorKind};
use rpc::RpcError;
use serde_json::json;

use crate::{Conn, Daemon};

fn item(kind: ClearKind, id: impl ToString, name: &str, reason: Option<ClearRefusal>) -> ClearItem {
    ClearItem {
        kind,
        id: id.to_string(),
        name: name.to_owned(),
        reason,
    }
}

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

pub(crate) fn belongs(nodes: &[RailNode], node: &RailNode, door: &str) -> bool {
    node.ancestors(nodes)
        .find(|above| above.id == door || above.kind() == NodeKind::Workstream)
        .is_some_and(|above| above.id == door)
}

impl Daemon {
    pub(crate) async fn workstream_clear_finished(
        &self,
        conn: &mut Conn,
        p: ClearFinishedParams,
    ) -> Result<ClearFinished, RpcError> {
        let ClearFinishedParams {
            id,
            agents,
            todos,
            preview,
        } = p;
        let reader = self.reader();
        let nodes = reader.rail().await?;
        let door = nodes
            .iter()
            .find(|n| n.id == id && n.kind() == NodeKind::Workstream)
            .ok_or_else(|| RpcError::not_found(&id))?;
        let by_user = conn.actor.kind == ActorKind::User;
        if !by_user && (conn.actor.kind != ActorKind::Agent || conn.actor.id != door.id) {
            return Err(RpcError::forbidden(
                "only the user or the Door of a Workstream clears its finished work",
            ));
        }
        let all_todos: Vec<contracts::todo::TodoRow> = reader
            .call(
                "todo",
                "todo.list",
                serde_json::Value::Null,
                Actor::daemon(),
            )
            .await?;
        let waits = self
            .sender
            .get()
            .ok_or_else(|| RpcError::internal("Messages are not open"))?
            .open_waits()?;
        let open_jobs: HashSet<String> = {
            let messages = self
                .sender
                .get()
                .map(std::sync::Arc::clone)
                .ok_or_else(|| RpcError::internal("Messages are not open"))?;
            self.agents
                .open_jobs_on_core(move |agent| {
                    Ok(messages
                        .result_reports(agent)?
                        .into_iter()
                        .map(|report| report.attempt)
                        .collect())
                })
                .await?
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
            let Some(node) = nodes
                .iter()
                .find(|n| n.id == *wanted)
                .or_else(|| nodes.iter().find(|n| n.name == *wanted))
            else {
                refused.push(item(
                    ClearKind::Agent,
                    wanted,
                    wanted,
                    Some(ClearRefusal::NotInWorkstream),
                ));
                continue;
            };
            let named = |reason| item(ClearKind::Agent, &node.id, &node.name, reason);
            if node.kind() != NodeKind::Agent || !belongs(&nodes, node, &door.id) {
                refused.push(named(Some(ClearRefusal::NotInWorkstream)));
                continue;
            }
            let adopted = adopted_by_another(&nodes, node);
            let waiting = waits.iter().any(|(waiter, asked)| {
                *waiter == node.id
                    && asked.as_ref().is_none_or(|to| {
                        nodes.iter().any(|n| {
                            n.id == *to
                                && matches!(n.kind(), NodeKind::Agent | NodeKind::Workstream)
                        })
                    })
            });
            let owns_open_todo = by_user
                && all_todos.iter().any(|t| {
                    !t.done
                        && t.owner
                            .as_ref()
                            .is_some_and(|o| o.kind == ActorKind::Agent && o.id == node.id)
                });
            let facts = ClearFacts {
                adopted,
                waiting,
                owns_open_todo,
            };
            let unreported = open_jobs
                .contains(&node.id)
                .then_some(ClearRefusal::Unreported);
            let (reason, stays) = if by_user {
                match agents::Agents::clear_hold(node, facts) {
                    Some(hold) => (Some(hold), true),
                    None if unreported.is_some() || !preview => (unreported, false),
                    None => {
                        let note = self.agents.kept_unmerged(node, facts).await?;
                        let stays = matches!(note, Some(ClearRefusal::WorktreeUnchecked));
                        (note, stays)
                    }
                }
            } else {
                let reason = match unreported.or_else(|| agents::Agents::clear_hold(node, facts)) {
                    Some(reason) => Some(reason),
                    None => self.agents.unmerged(node, facts).await?,
                };
                let stays = reason.is_some();
                (reason, stays)
            };
            if stays {
                refused.push(named(reason));
            } else {
                clear_agents.push(node.id.clone());
                cleared.push(named(reason));
            }
        }

        let open = |t: &&contracts::todo::TodoRow| !t.done;
        let mut clear_todos = Vec::new();
        let mut seen_todos = HashSet::new();
        for wanted in todos.iter().filter(|w| !by_user && seen_todos.insert(**w)) {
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
        if preview {
            let restore = contracts::link::object_link("restore", &key, &self.project_key);
            return Ok(ClearFinished {
                summary: summary(&cleared, &restore),
                cleared,
                refused,
                operation: key,
            });
        }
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
            let retention = format!("{key}-agents");
            if by_user {
                self.remove_selection(
                    &Actor::user(),
                    RemoveSelectionParams {
                        ids: clear_agents,
                        operation: Some(retention.try_into().map_err(RpcError::internal)?),
                    },
                )
                .await?;
            } else {
                let caller = Actor::user();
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
