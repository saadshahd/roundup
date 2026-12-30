use std::collections::{BTreeSet, HashMap};

use contracts::agent::{RailNode, Wait, WaitEnded};
use contracts::message::{Message, MessageKind};
use contracts::{Actor, ActorKind};
use rpc::{RpcError, code};

use crate::Daemon;

pub(crate) fn wake_waits(
    nodes: &[RailNode],
    wakes: &[messages::wake::Wake],
) -> HashMap<String, Vec<Wait>> {
    let mut by_waiter: HashMap<String, Vec<Wait>> = HashMap::new();
    for wake in wakes {
        let open: Vec<&String> = wake
            .ids
            .iter()
            .filter(|id| !wake.finished.contains(id))
            .collect();
        let Some(first) = open.first().copied().or(wake.ids.first()) else {
            continue;
        };
        let name = nodes
            .iter()
            .find(|node| node.id == *first)
            .map_or_else(|| (*first).clone(), |node| node.name.clone());
        let more = open.len().saturating_sub(1);
        by_waiter
            .entry(wake.waiter.clone())
            .or_default()
            .push(agents::waits::wake(wake.id, &name, more, wake.created_at));
    }
    by_waiter
}

pub(crate) fn ask_waits(
    nodes: &[RailNode],
    open: &[Message],
    ended: &BTreeSet<u32>,
) -> HashMap<String, Vec<Wait>> {
    let mut by_asker: HashMap<String, Vec<Wait>> = HashMap::new();
    for message in open
        .iter()
        .filter(|m| m.kind == MessageKind::Question && !ended.contains(&m.id))
    {
        let Some(from) = nodes
            .iter()
            .find(|node| node.id == message.from.id || node.name == message.from.id)
        else {
            continue;
        };
        let Some(to) = nodes
            .iter()
            .find(|node| (node.id == message.to || node.name == message.to) && node.is_agent())
        else {
            continue;
        };
        by_asker
            .entry(from.id.clone())
            .or_default()
            .push(agents::waits::ask(message.id, &to.name, message.at));
    }
    by_asker
}

fn refuse(wait: &str) -> Option<RpcError> {
    let holder = if wait.starts_with("shell:") {
        "the Agent's own shell, which ends when its command does"
    } else if wait == "background_agents" {
        "the Agent that started them"
    } else if wait.starts_with("todo:") {
        "the Todo's blocker list, so close or unblock that Todo"
    } else {
        return None;
    };
    Some(RpcError::new(
        code::INVALID_PARAMS,
        format!("this wait cannot be ended here; {holder} owns it"),
    ))
}

impl Daemon {
    pub(crate) async fn end_wait(
        &self,
        actor: &Actor,
        params: contracts::agent::WaitEndParams,
    ) -> Result<WaitEnded, RpcError> {
        let messages = self
            .sender
            .get()
            .cloned()
            .ok_or_else(|| RpcError::internal("messages are not open"))?;
        let nodes = self.reader().rail().await?;
        let node = nodes
            .iter()
            .find(|node| (node.id == params.id || node.name == params.id) && node.is_agent())
            .ok_or_else(|| RpcError::not_found("an Agent that is gone"))?;
        if actor.kind == ActorKind::Agent && actor.id != node.id {
            return Err(RpcError::forbidden("an Agent may end only its own wait"));
        }
        let mut wait = params.wait;
        if wait.bytes().all(|b| b.is_ascii_digit()) {
            let suffix = format!(":{wait}");
            let mut matching = node
                .door()
                .into_iter()
                .flat_map(|door| door.waits.iter())
                .filter(|w| w.id.ends_with(&suffix));
            if let (Some(only), None) = (matching.next(), matching.next()) {
                wait = only.id.clone();
            }
        }
        if let Some(err) = refuse(&wait) {
            return Err(err);
        }
        let (kind, number) = wait
            .split_once(':')
            .and_then(|(kind, n)| Some((kind, n.parse::<u32>().ok()?)))
            .ok_or_else(|| RpcError::not_found("that wait"))?;
        let listed = node
            .door()
            .and_then(|door| door.waits.iter().find(|w| w.id == wait).cloned());
        let note = |name: &str| {
            (actor.kind == ActorKind::User)
                .then(|| format!("You stopped the wait on {name}. Go on without it."))
        };
        let ended = match (kind, listed) {
            ("wake" | "ask", None) => false,
            ("wake", Some(w)) => messages
                .end_wake(number, &node.id, note(&w.name))
                .await
                .map_err(|err| RpcError::internal(err.to_string()))?,
            ("ask", Some(w)) => messages
                .end_ask(number, &node.id, note(&w.name))
                .await
                .map_err(|err| RpcError::internal(err.to_string()))?,
            _ => return Err(RpcError::not_found("that wait")),
        };
        if ended {
            self.waits_dirty.notify_one();
        }
        Ok(WaitEnded {
            wait,
            already_ended: !ended,
        })
    }
}
