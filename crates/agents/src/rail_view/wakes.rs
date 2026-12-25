//! RPA3: the Agents that have just started to work, ask or fail, kept until the next publish
//! brings their settled rows back.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use contracts::Kind;
use contracts::agent::StatusEvent;

#[derive(Default)]
pub(crate) struct Wakes {
    last_kinds: Mutex<HashMap<String, Kind>>,
    woke: Mutex<Vec<String>>,
}

impl Wakes {
    /// `published` is the Agent's kind in the last tree, read only before its first Status here.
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
