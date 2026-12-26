use std::time::Duration;

use contracts::Kind;
use contracts::agent::RailNode;

/// HU140: how long an Agent that was waiting must stay idle, and not waiting, before its `idle`
/// frame goes.
pub(super) const SETTLE: Duration = Duration::from_secs(10);

/// HU140: whether `agent` still has open work: a wake or an open question (`waits`, as
/// `Messages::open_waits` reads them), a wait its node lists (shell, background Agent, Todo
/// blocker), or a child Agent that is neither idle nor ended.
pub(super) fn open_work(
    agent: &str,
    nodes: &[RailNode],
    waits: &[(String, Option<String>)],
) -> bool {
    waits.iter().any(|(waiter, _)| waiter == agent)
        || nodes
            .iter()
            .find(|node| node.id == agent)
            .and_then(RailNode::door)
            .is_some_and(|door| !door.waits.is_empty())
        || nodes.iter().any(|node| {
            node.parent.as_deref() == Some(agent)
                && node.is_agent()
                && node
                    .status()
                    .is_some_and(|s| !matches!(s.kind, Kind::Idle | Kind::Done | Kind::Error))
        })
}
