use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use contracts::agent::StatusEvent;
use contracts::{EventData, Kind};

use super::State;

#[derive(Default)]
pub(crate) struct Wakes {
    last_kinds: Mutex<HashMap<String, Kind>>,
    woke: Mutex<Vec<String>>,
}

impl Wakes {
    pub(super) fn note(&self, status: &StatusEvent, published: impl FnOnce() -> Option<Kind>) {
        let kind = status.status.kind;
        let announced = self
            .last_kinds
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(status.id.clone(), kind);
        if matches!(kind, Kind::Working | Kind::NeedsYou | Kind::Error)
            && announced
                .or_else(published)
                .is_some_and(|before| before != kind)
        {
            self.woke
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(status.id.clone());
        }
    }

    pub(super) fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.woke.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl State {
    pub(super) fn note_wake(&self, event: &EventData) {
        let EventData::AgentStatus(status) = event else {
            return;
        };
        self.wakes.note(status, || {
            let view = self.view.load();
            let tree = view.as_ref()?.tree.as_ref().ok()?;
            let node = tree.iter().find(|node| node.id == status.id)?;
            Some(node.status()?.kind)
        });
    }
}
