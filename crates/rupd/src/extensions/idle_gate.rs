use std::time::Duration;

use contracts::Kind;
use contracts::agent::RailNode;

pub(super) const SETTLE: Duration = Duration::from_secs(10);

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
