//! DCL2: a Workstream's state, derived from its Door and every Agent below it, apart from the
//! Door's own Kind.

use parking_lot::Mutex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use contracts::agent::{NodeKind, RailNode, WorkstreamState};
use contracts::{Actor, EventData, Kind};

use tokio::sync::broadcast::error::RecvError;

/// What one node's Status adds. A done node adds no active urgency, and `settled` is DCL6's.
fn contribution(kind: Kind) -> Option<WorkstreamState> {
    match kind {
        Kind::NeedsYou => Some(WorkstreamState::NeedsYou),
        Kind::Error => Some(WorkstreamState::Error),
        Kind::Working => Some(WorkstreamState::Working),
        Kind::Blocked => Some(WorkstreamState::Waiting),
        Kind::Idle => Some(WorkstreamState::Idle),
        Kind::Done => None,
    }
}

/// Set `workstream_state` on each Workstream of `nodes`.
pub(crate) fn derive(nodes: &mut [RailNode], stalled: &HashSet<String>) {
    let at: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, node)| (node.id.as_str(), i))
        .collect();
    let parents: Vec<Option<usize>> = nodes
        .iter()
        .map(|node| node.parent.as_deref().and_then(|id| at.get(id).copied()))
        .collect();
    let mut states: Vec<Option<WorkstreamState>> = nodes
        .iter()
        .map(|node| {
            let add = node.status().and_then(|s| contribution(s.kind))?;
            // DCL5: a working Agent with no activity is stalled, which outranks working.
            let stall = add == WorkstreamState::Working && stalled.contains(&node.id);
            Some(if stall { WorkstreamState::Stalled } else { add })
        })
        .collect();
    for (i, parent) in parents.iter().enumerate().rev() {
        let Some(state) = states.get(i).copied().flatten() else {
            continue;
        };
        if let Some(above) = parent.filter(|p| *p < i).and_then(|p| states.get_mut(p)) {
            *above = Some(above.map_or(state, |above| above.min(state)));
        }
    }
    for (node, state) in nodes.iter_mut().zip(states) {
        if let Some(workstream) = node.workstream_mut() {
            workstream.workstream_state = Some(state.unwrap_or(WorkstreamState::Idle));
        }
    }
}

/// DCL1, DCL2, DCL10, DCL5: the derived values of every row, set in the one place that computes them:
/// each row's delivery failure, each Workstream's waiting count and stalled label, then its state.
pub(crate) fn present(
    nodes: &mut [RailNode],
    counts: &HashMap<String, u32>,
    stalled: &HashSet<String>,
    messages: Option<&Arc<messages::Messages>>,
    knocks: &BTreeMap<String, String>,
) {
    for node in nodes.iter_mut() {
        // DCL1, DCL1c: the cause rides the Agent's row and, through its Door, the Workstream's.
        let cause = messages.and_then(|messages| messages.failure_to_show(&node.id));
        let ended = messages::ended(node);
        let waiting = counts
            .get(&node.base.id)
            .copied()
            .filter(|n| *n > 0 && ended);
        let stall = stalled.contains(&node.base.id);
        let knock = knocks.get(&node.base.id);
        if let Some(door) = node.door_mut() {
            door.unreachable = cause.map(str::to_owned);
        }
        if let Some(workstream) = node.workstream_mut() {
            workstream.waiting = waiting;
            if stall && let Some(status) = workstream.door.status.as_mut() {
                status.label = agents::STALLED.into();
            }
            // SH22: the waiting Knock's login is the reason; no other alert is raised.
            if let Some(login) = knock
                && let Some(status) = workstream.door.status.as_mut()
            {
                status.kind = Kind::NeedsYou;
                status.label = format!("@{login} knocks");
            }
        }
    }
    derive(nodes, stalled);
}

/// U6243a: what the App was last told of each row's derived values.
pub(crate) type Told = BTreeMap<
    String,
    (
        Option<WorkstreamState>,
        Option<u32>,
        Option<String>,
        bool,
        bool,
    ),
>;

/// U6243a: the derived values of a presented Rail.
pub(crate) fn told_of(nodes: &[RailNode]) -> Told {
    nodes
        .iter()
        .map(|n| {
            let stalled = n.kind() == NodeKind::Workstream
                && n.status().is_some_and(|s| s.label == agents::STALLED);
            (
                n.id.clone(),
                (
                    n.workstream().and_then(|w| w.workstream_state),
                    n.workstream().and_then(|w| w.waiting),
                    n.door().and_then(|d| d.unreachable.clone()),
                    stalled,
                    n.status().is_some_and(|s| s.label.ends_with(" knocks")),
                ),
            )
        })
        .collect()
}

/// U6243a: the last told values, the login of each Workstream's waiting Knock (SH22), and a recheck for the one change that sends no event: a hook that
/// leaves a status as it was but clears a stall.
#[derive(Default)]
pub(crate) struct Tell {
    pub(crate) told: Mutex<Told>,
    pub(crate) knocks: Mutex<BTreeMap<String, String>>,
    pub(crate) recheck: tokio::sync::Notify,
}

/// U6243a: how often a pass compares the derived values with what was told, event or none, so a
/// stall bound that passes in silence still reaches the App (DCL4's period).
pub(crate) const TELL_PERIOD: Duration = Duration::from_secs(30);

/// U6243a: whether `data` can move a derived value (an Agent's status, background work, the queue,
/// the backlog, the Rail's shape).
fn moves_a_derived_value(data: &EventData) -> bool {
    matches!(
        data,
        EventData::AgentStatus(_)
            | EventData::RailChanged
            | EventData::WorkstreamQueueChanged
            | EventData::MessageSent(_)
            | EventData::MessageDelivered(_)
            | EventData::MessageDropped(_)
            | EventData::RouteChanged(_)
    )
}

/// OC8734b: what the derived values were read from. Equal inputs derive the same values.
#[derive(PartialEq)]
pub(crate) struct Inputs {
    revisions: [u64; 2],
    stalled: HashSet<String>,
    failures: HashMap<String, &'static str>,
    knocks: BTreeMap<String, String>,
}

fn inputs(
    reader: &crate::digest::Reader,
    messages: &OnceLock<Arc<messages::Messages>>,
    agents: &agents::Agents,
    knocks: &Mutex<BTreeMap<String, String>>,
) -> Option<Inputs> {
    Some(Inputs {
        revisions: reader.revisions()?,
        stalled: agents.stalled(crate::facts::STALL_MS),
        failures: messages.get()?.delivery_failures(),
        knocks: knocks.lock().clone(),
    })
}

/// U6243a: the Rail as `rail.tree` presents it.
async fn presented_now(
    reader: &crate::digest::Reader,
    messages: &OnceLock<Arc<messages::Messages>>,
    agents: &agents::Agents,
    knocks: &BTreeMap<String, String>,
) -> Option<Vec<RailNode>> {
    let mut nodes = reader.rail().await.ok()?;
    let counts = match messages.get() {
        Some(messages) => messages.waiting_counts().await.ok()?,
        None => Default::default(),
    };
    present(
        &mut nodes,
        &counts,
        &agents.stalled(crate::facts::STALL_MS),
        messages.get(),
        knocks,
    );
    Some(nodes)
}

async fn derived_now(
    reader: &crate::digest::Reader,
    messages: &OnceLock<Arc<messages::Messages>>,
    agents: &agents::Agents,
    knocks: &BTreeMap<String, String>,
) -> Option<Told> {
    presented_now(reader, messages, agents, knocks)
        .await
        .map(|nodes| told_of(&nodes))
}

/// U6243a: emit `rail.nodesChanged`, the rows that moved, when, and only when, a derived value differs from the last told one
/// (kept in `tell`). A pass also runs each `TELL_PERIOD`, since a stall bound or a delivery
/// failure can pass with no event. Runs until the Bus closes.
pub(crate) async fn tell_changes(
    reader: crate::digest::Reader,
    messages: Arc<OnceLock<Arc<messages::Messages>>>,
    agents: Arc<agents::Agents>,
    bus: rpc::Bus,
    tell: Arc<Tell>,
    mut events: rpc::Live,
) {
    let mut last = inputs(&reader, &messages, &agents, &tell.knocks);
    let knocks = tell.knocks.lock().clone();
    if let Some(now) = derived_now(&reader, &messages, &agents, &knocks).await {
        *tell.told.lock() = now;
    }
    let mut timer =
        tokio::time::interval_at(tokio::time::Instant::now() + TELL_PERIOD, TELL_PERIOD);
    loop {
        tokio::select! {
            _ = timer.tick() => {}
            () = tell.recheck.notified() => {}
            received = events.recv() => match received {
                Ok(event) if moves_a_derived_value(&event.data) => {
                    // A burst is judged once.
                    while events.try_recv().is_ok() {}
                }
                Ok(_) => continue,
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            },
        }
        tell_once(&reader, &messages, &agents, &bus, &tell, &mut last).await;
    }
}

/// One pass of `tell_changes`. OC8734b: with the inputs of `last` unchanged it reads nothing.
pub(crate) async fn tell_once(
    reader: &crate::digest::Reader,
    messages: &OnceLock<Arc<messages::Messages>>,
    agents: &agents::Agents,
    bus: &rpc::Bus,
    tell: &Tell,
    last: &mut Option<Inputs>,
) {
    let _busy = rpc::busy::pass("tell_changes");
    let read = inputs(reader, messages, agents, &tell.knocks);
    if read.is_some() && read == *last {
        return;
    }
    *last = read;
    let knocks = tell.knocks.lock().clone();
    let Some(nodes) = presented_now(reader, messages, agents, &knocks).await else {
        *last = None;
        return;
    };
    let now = told_of(&nodes);
    let changed: Vec<RailNode> = {
        let mut told = tell.told.lock();
        // A row that came or went is the Rail's shape, which `rail.changed` already told.
        let changed = nodes
            .iter()
            .filter(|node| {
                told.get(&node.id)
                    .is_some_and(|v| Some(v) != now.get(&node.id))
            })
            .cloned()
            .collect();
        *told = now;
        changed
    };
    if !changed.is_empty() {
        bus.emit(Actor::daemon(), EventData::RailNodesChanged(changed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, kind: &str, parent: Option<&str>, status: &str) -> RailNode {
        serde_json::from_value(serde_json::json!({
            "id": id, "kind": kind, "name": id, "parent": parent, "order": 0,
            "status": {"kind": status, "label": "", "since": 1, "finished": "0"},
            "can_resume": false, "can_make_workstream": false, "can_save_as_mode": false,
            "yolo": false, "stray": [],
        }))
        .unwrap()
    }

    #[test]
    fn dcl2_stalled_child_outranks_working_and_yields_to_error() {
        let stalled = HashSet::from(["3".to_owned()]);
        let mut nodes = vec![
            node("1", "workstream", None, "idle"),
            node("2", "agent", Some("1"), "working"),
            node("3", "agent", Some("2"), "working"),
        ];
        derive(&mut nodes, &stalled);
        assert_eq!(
            nodes[0].workstream().unwrap().workstream_state,
            Some(WorkstreamState::Stalled)
        );
        nodes[2].door_mut().unwrap().status.as_mut().unwrap().kind = Kind::Error;
        derive(&mut nodes, &stalled);
        assert_eq!(
            nodes[0].workstream().unwrap().workstream_state,
            Some(WorkstreamState::Error)
        );
    }

    #[test]
    fn dcl2_every_workstream_takes_the_least_calm_state_of_all_below_it() {
        let kinds = ["idle", "working", "blocked", "error", "needs-you", "done"];
        let mut nodes: Vec<RailNode> = (0..300)
            .map(|i: usize| {
                let kind = if i.is_multiple_of(5) {
                    "workstream"
                } else {
                    "agent"
                };
                let parent = (i > 0).then(|| ((i - 1) / 3).to_string());
                node(&i.to_string(), kind, parent.as_deref(), kinds[i * 7 % 6])
            })
            .collect();
        let stalled: HashSet<String> = (0..300).step_by(11).map(|i| i.to_string()).collect();
        let expected: Vec<Option<WorkstreamState>> = nodes
            .iter()
            .map(|door| {
                let below = nodes.iter().filter(|n| {
                    n.id == door.id
                        || n.ancestors_by(|id| nodes.iter().find(|m| m.id == id))
                            .any(|a| a.id == door.id)
                });
                below
                    .filter_map(|n| {
                        let add = n.status().and_then(|s| contribution(s.kind))?;
                        let stall = add == WorkstreamState::Working && stalled.contains(&n.id);
                        Some(if stall { WorkstreamState::Stalled } else { add })
                    })
                    .min()
                    .or(Some(WorkstreamState::Idle))
            })
            .collect();
        derive(&mut nodes, &stalled);
        for (node, expected) in nodes.iter().zip(expected) {
            if let Some(workstream) = node.workstream() {
                assert_eq!(workstream.workstream_state, expected, "{}", node.id);
            }
        }
    }
}
