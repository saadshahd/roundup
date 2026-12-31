use contracts::{Kind, Status};

use crate::ASLEEP;
use crate::ask_holder::{Hold, shown};

/// A33: an `idle` Status of an Agent that waits on blocker `wait` reads `blocked`; every other
/// Kind keeps its own.
fn waiting_on(status: &Status, wait: Option<u32>) -> Status {
    match (status.kind, wait) {
        (Kind::Idle, Some(blocker)) => Status {
            kind: Kind::Blocked,
            label: format!("waits on #{blocker}"),
            since: status.since,
            finished: status.finished.clone(),
            waiting: None,
        },
        _ => status.clone(),
    }
}

pub(super) fn shown_status(status: &Status, wait: Option<u32>, ask: Option<&Hold>) -> Status {
    let mut seen = shown(&waiting_on(status, wait), ask);
    if status.label == ASLEEP && matches!(seen.kind, Kind::Idle | Kind::Blocked) {
        seen.label = ASLEEP.into();
    }
    seen
}

pub(super) fn asleep_since(since: i64) -> Status {
    Status {
        kind: Kind::Idle,
        label: ASLEEP.into(),
        since,
        finished: String::new(),
        waiting: None,
    }
}
