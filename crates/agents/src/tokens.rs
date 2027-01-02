use std::collections::{BTreeMap, HashMap};

use contracts::engines::EngineLimit;
use contracts::tokens::{AgentsTokens, EngineTokens, LimitShare, WorkstreamTokens};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub at: i64,
    pub tokens: u64,
}

#[derive(Clone, Debug)]
pub struct Spent {
    pub workstream: String,
    pub door: bool,
    pub engine: String,
    pub replies: Option<Vec<Reply>>,
}

#[derive(Clone, Debug)]
pub struct EngineFacts {
    pub engine: String,
    pub label: String,
    pub free: bool,
    pub failed: bool,
    pub limits: Vec<EngineLimit>,
}

fn field(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}

pub fn reply_tokens(usage: &Value) -> u64 {
    field(usage, "input_tokens")
        .saturating_add(field(usage, "output_tokens"))
        .saturating_add(field(usage, "cache_creation_input_tokens"))
}

pub fn read_replies(transcript: &[u8]) -> Vec<Reply> {
    let mut order: Vec<String> = Vec::new();
    let mut by_message: HashMap<String, Reply> = HashMap::new();
    let mut anonymous = Vec::new();
    for line in transcript.split(|byte| *byte == b'\n') {
        let Ok(record) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        if record.get("type").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let Some(message) = record.get("message") else {
            continue;
        };
        let Some(usage) = message.get("usage") else {
            continue;
        };
        let at = record
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(|stamp| stamp.parse::<jiff::Timestamp>().ok())
            .map_or(0, |stamp| stamp.as_second());
        let reply = Reply {
            at,
            tokens: reply_tokens(usage),
        };
        match message.get("id").and_then(Value::as_str) {
            Some(id) => {
                if by_message.insert(id.to_owned(), reply).is_none() {
                    order.push(id.to_owned());
                }
            }
            None => anonymous.push(reply),
        }
    }
    order
        .into_iter()
        .filter_map(|id| by_message.remove(&id))
        .chain(anonymous)
        .collect()
}

pub fn window_secs(label: &str) -> Option<i64> {
    let label = label.to_ascii_lowercase();
    if let Some(hours) = label
        .split_once(" hours")
        .and_then(|(head, _)| head.rsplit(' ').next())
        .and_then(|n| n.parse::<i64>().ok())
    {
        return Some(hours * 3600);
    }
    if label.contains("week") {
        return Some(7 * 86_400);
    }
    label.contains("month").then_some(30 * 86_400)
}

fn sum(spent: &[&Spent]) -> (u64, bool) {
    spent
        .iter()
        .fold((0, false), |(total, missing), one| match &one.replies {
            Some(replies) => (
                total.saturating_add(replies.iter().map(|r| r.tokens).sum::<u64>()),
                missing,
            ),
            None => (total, true),
        })
}

fn in_window(spent: &[&Spent], start: i64, end: i64) -> u64 {
    spent
        .iter()
        .flat_map(|one| one.replies.iter().flatten())
        .filter(|reply| reply.at >= start && reply.at < end)
        .fold(0u64, |total, reply| total.saturating_add(reply.tokens))
}

fn share(
    facts: &EngineFacts,
    limit: &EngineLimit,
    everyone: &[&Spent],
    mine: &[&Spent],
) -> Option<u8> {
    if facts.free || facts.failed || !limit.known || limit.out {
        return None;
    }
    let span = window_secs(&limit.label)?;
    let end = limit.resets_at;
    let start = end - span;
    let used = 100u64.saturating_sub(u64::from(limit.remaining_pct));
    let engine = in_window(everyone, start, end);
    let own = in_window(mine, start, end);
    if used == 0 || engine == 0 || own == 0 {
        return None;
    }
    let percent = (own as f64 * used as f64 / engine as f64)
        .round()
        .min(100.0);
    Some(percent as u8)
}

pub fn fold(workstream: &str, spent: &[Spent], engines: &[EngineFacts]) -> WorkstreamTokens {
    let mine: Vec<&Spent> = spent
        .iter()
        .filter(|s| s.workstream == workstream)
        .collect();
    let door: Vec<&Spent> = mine.iter().copied().filter(|s| s.door).collect();
    let agents: Vec<&Spent> = mine.iter().copied().filter(|s| !s.door).collect();
    let (door_tokens, door_missing) = sum(&door);
    let (agent_tokens, agents_missing) = sum(&agents);
    let all_agents_missing = !agents.is_empty() && agents.iter().all(|s| s.replies.is_none());

    let mut per_engine: BTreeMap<&str, Vec<&Spent>> = BTreeMap::new();
    for one in &mine {
        per_engine.entry(one.engine.as_str()).or_default().push(one);
    }
    let known: Vec<&str> = engines.iter().map(|e| e.engine.as_str()).collect();
    let mut order: Vec<&str> = known
        .iter()
        .copied()
        .filter(|e| per_engine.contains_key(e))
        .collect();
    order.extend(per_engine.keys().copied().filter(|e| !known.contains(e)));

    let engines_out = order
        .into_iter()
        .filter_map(|engine| {
            let own = per_engine.get(engine)?;
            let facts = engines.iter().find(|facts| facts.engine == engine);
            let everyone: Vec<&Spent> = spent.iter().filter(|s| s.engine == engine).collect();
            let (tokens, _) = sum(own);
            let all_missing = own.iter().all(|s| s.replies.is_none());
            Some(EngineTokens {
                engine: engine.to_owned(),
                label: facts.map_or_else(|| engine.to_owned(), |f| f.label.clone()),
                tokens: (!all_missing).then_some(tokens),
                limits: facts
                    .map(|facts| {
                        facts
                            .limits
                            .iter()
                            .map(|limit| LimitShare {
                                label: limit.label.clone(),
                                share: share(facts, limit, &everyone, own),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            })
        })
        .collect();

    WorkstreamTokens {
        total: door_tokens.saturating_add(agent_tokens),
        at_least: door_missing || agents_missing,
        door: (!door_missing).then_some(door_tokens),
        agents: AgentsTokens {
            count: u32::try_from(agents.len()).unwrap_or(u32::MAX),
            tokens: (!all_agents_missing).then_some(agent_tokens),
        },
        engines: engines_out,
    }
}
