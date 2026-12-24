use super::*;
use std::ops::ControlFlow;

const BOUND_READ: Duration = Duration::from_secs(1);

fn waited(now: i64, write: &NoteWrite) -> Duration {
    Duration::from_millis(now.saturating_sub(write.at).max(0) as u64)
}

/// U9571e: when the note of a first prompt that started no turn is written again, and past
/// which time it no longer is, since Claude Code would take it as new.
#[derive(Clone, Copy)]
pub(crate) struct NoteRepeat {
    pub(crate) after: Duration,
    pub(crate) by: Duration,
}

pub(crate) const NOTE_REPEAT: NoteRepeat = NoteRepeat {
    after: Duration::from_secs(20),
    by: Duration::from_secs(25),
};

impl NoteRepeat {
    pub(crate) fn from_env() -> Self {
        Self {
            after: events::bound_from_env("ROUNDUP_NOTE_REPEAT_MS", NOTE_REPEAT.after),
            by: events::bound_from_env("ROUNDUP_NOTE_REPEAT_BY_MS", NOTE_REPEAT.by),
        }
    }
}

impl Agents {
    /// U9571e: a different note between a first prompt's note and its repeat would let the
    /// repeat start a second turn.
    pub fn holds_behind_first_note(&self, id: &str) -> bool {
        matches!(self.shared.runs().slot(id), Some(Slot::Running(run)) if run.first().note.holds_others())
    }

    /// B50(c): tell `observer` the Message ids an Agent's transcript records as another
    /// session's message, as its Signals arrive. Set once, after the Daemon opens Messages.
    /// A first note's receipt also ends its repeat and hold.
    pub fn observe_inbox(&self, observer: crate::InboxObserver) {
        let shared = Arc::downgrade(&self.shared);
        let _ = self
            .shared
            .events
            .inbox
            .observer
            .set(Arc::new(move |id, ids| {
                if let Some(shared) = shared.upgrade() {
                    shared.first_note_taken(id, ids);
                }
                observer(id, ids);
            }));
    }
}

/// U9571e: the note carrying a first prompt, while it may still need writing again.
#[derive(Default)]
pub(crate) enum FirstNote {
    #[default]
    Off,
    /// Its Message id is not known yet, so every note written may be it.
    Sending(Vec<NoteWrite>),
    Unwritten(u32),
    Unstarted(Box<NoteWrite>),
    Spent,
}

pub(crate) struct NoteWrite {
    pub(crate) id: u32,
    pub(crate) line: Vec<u8>,
    pub(crate) at: i64,
    pub(crate) launcher: claude_code::Launcher,
}

impl FirstNote {
    pub(crate) fn wants(&self) -> bool {
        matches!(self, Self::Sending(_) | Self::Unwritten(_))
    }

    pub(crate) fn holds_others(&self) -> bool {
        matches!(self, Self::Unstarted(_))
    }

    fn written_out(&self) -> bool {
        matches!(self, Self::Unstarted(_) | Self::Spent)
    }

    pub(crate) fn wrote(&mut self, writes: impl Iterator<Item = NoteWrite>) {
        match self {
            Self::Sending(sent) => sent.extend(writes),
            Self::Unwritten(id) => {
                let id = *id;
                if let Some(write) = writes.into_iter().find(|write| write.id == id) {
                    *self = Self::Unstarted(Box::new(write));
                }
            }
            _ => {}
        }
    }

    pub(super) fn sent(&mut self, id: u32) {
        if let Self::Sending(written) = self {
            let found = written.drain(..).find(|write| write.id == id);
            *self = match found {
                Some(write) => Self::Unstarted(Box::new(write)),
                None => Self::Unwritten(id),
            };
        }
    }

    fn took(&mut self, ids: &[u32]) {
        match self {
            Self::Sending(written) => written.retain(|write| !ids.contains(&write.id)),
            Self::Unwritten(id) if ids.contains(id) => *self = Self::Off,
            Self::Unstarted(write) if ids.contains(&write.id) => *self = Self::Off,
            _ => {}
        }
    }
}

impl Shared {
    pub(super) fn bound_first_prompt(&self, id: &str, attempt: &str, started: i64) {
        let Some(shared) = self.me.upgrade() else {
            return;
        };
        let (id, attempt) = (id.to_owned(), attempt.to_owned());
        tokio::spawn(async move {
            let mut started = started;
            loop {
                let left = || {
                    let spent = Duration::from_millis(
                        (shared.clock)().saturating_sub(started).max(0) as u64,
                    );
                    shared.first_prompt_bound.saturating_sub(spent)
                };
                let mut read = tokio::time::interval(BOUND_READ);
                let clock_passed = async {
                    while !left().is_zero() {
                        read.tick().await;
                    }
                };
                let _ = tokio::time::timeout_at(Instant::now() + left(), clock_passed).await;
                if !shared.asking_before_start(&id, &attempt) {
                    break;
                }
                while shared.asking_before_start(&id, &attempt) {
                    let _ =
                        tokio::time::timeout(BOUND_READ, shared.events.observed.notified()).await;
                }
                started = (shared.clock)();
            }
            if shared.stopped_by_door(&id, &attempt) {
                return;
            }
            let cause = format!(
                "no receipt within {} s of the spawn",
                shared.first_prompt_bound.as_secs_f64()
            );
            match crate::rail::agent_id(&id).and_then(|agent| {
                shared
                    .rail()
                    .expire_first_instruction(agent, &attempt, &cause)
            }) {
                Ok(true) => {
                    log::warn!("agents: prompt not delivered to {id}: {cause}");
                    shared.lapse_unstarted(&id, &attempt);
                }
                Ok(false) => {}
                Err(err) => log::warn!("agents: delivery bound of {id}: {err}"),
            }
        });
    }

    fn stopped_by_door(&self, id: &str, attempt: &str) -> bool {
        matches!(self.runs().slot(id), Some(Slot::Running(run))
            if run.attempt() == attempt
                && run.view().status.as_ref().is_some_and(|s| s.kind == Kind::Done && s.label == "stopped"))
    }

    fn asking_before_start(&self, id: &str, attempt: &str) -> bool {
        match self.runs().slot(id) {
            Some(Slot::Running(run)) => {
                run.attempt() == attempt
                    && !run.ended()
                    && run.signals() == 0
                    && run
                        .view()
                        .status
                        .as_ref()
                        .is_some_and(|s| s.kind == Kind::NeedsYou)
            }
            _ => false,
        }
    }

    fn lapse_unstarted(&self, id: &str, attempt: &str) {
        let silent = match self.runs().slot_mut(id) {
            Some(Slot::Running(run)) if run.attempt() == attempt => {
                let noted = run.first().note.written_out();
                run.first_mut().note = FirstNote::Off;
                let unheard = run.signals() == 0;
                if unheard {
                    run.first_mut().lapse();
                }
                unheard || noted
            }
            _ => false,
        };
        if !silent {
            return;
        }
        if let Err(err) = self.observe(Actor::daemon(), id, attempt, Observation::Silent) {
            log::warn!("agents: {id} kept its starting Status past the bound: {err}");
        }
        self.events.observed.notify_waiters();
    }

    pub(super) fn rearm_first_prompt_bounds(&self) {
        let prepared = match self.rail().prepared_first_instructions() {
            Ok(prepared) => prepared,
            Err(err) => {
                log::warn!("agents: delivery bounds not re-armed: {err}");
                return;
            }
        };
        for (agent, attempt, started) in prepared {
            self.bound_first_prompt(&agent, &attempt, started);
        }
    }

    pub(super) fn settle_first_prompt(&self, id: &str, attempt: &str) {
        if let Some(Slot::Running(run)) = self.runs().slot_mut(id)
            && run.attempt() == attempt
        {
            run.first_mut().settle();
        }
        self.events.observed.notify_waiters();
    }

    pub(super) fn record_first_note(
        &self,
        slot: Option<&mut Slot>,
        written: Vec<(u32, Vec<u8>)>,
        launcher: &claude_code::Launcher,
    ) {
        if let Some(Slot::Running(run)) = slot
            && run.first().note.wants()
        {
            let at = (self.clock)();
            let writes = written.into_iter().map(|(id, line)| NoteWrite {
                id,
                line,
                at,
                launcher: launcher.clone(),
            });
            run.first_mut().note.wrote(writes);
        }
    }

    fn first_note_taken(&self, id: &str, ids: &[u32]) {
        if let Some(Slot::Running(run)) = self.runs().slot_mut(id) {
            run.first_mut().note.took(ids);
        }
    }

    pub(super) fn set_first_note(&self, id: &str, attempt: &str, set: impl FnOnce(&mut FirstNote)) {
        if let Some(Slot::Running(run)) = self.runs().slot_mut(id)
            && run.attempt() == attempt
        {
            set(&mut run.first_mut().note);
        }
    }

    pub(super) async fn repeat_unstarted_note(&self, id: &str, attempt: &str, delivery: &str) {
        let read = BOUND_READ.min(self.note_repeat.after / 4);
        loop {
            tokio::time::sleep(read).await;
            let unstarted = self
                .rail()
                .instruction_prepared(delivery)
                .unwrap_or_else(|err| {
                    log::warn!("agents: delivery state of {id} not read: {err}");
                    false
                });
            if self.write_note_again(id, attempt, unstarted).is_break() {
                return;
            }
        }
    }

    fn write_note_again(&self, id: &str, attempt: &str, unstarted: bool) -> ControlFlow<()> {
        let read_to = self.events.inbox.read_to(id);
        let mut runs = self.runs();
        let Some(Slot::Running(run)) = runs.slot_mut(id) else {
            return ControlFlow::Break(());
        };
        if run.attempt() != attempt || run.ended() {
            return ControlFlow::Break(());
        }
        let now = (self.clock)();
        let repeat = self.note_repeat;
        let note = &mut run.first_mut().note;
        match note {
            FirstNote::Unwritten(_) if unstarted => return ControlFlow::Continue(()),
            FirstNote::Unstarted(write) if unstarted && waited(now, write) < repeat.after => {
                return ControlFlow::Continue(());
            }
            FirstNote::Unstarted(_) => {}
            _ => return ControlFlow::Break(()),
        }
        let FirstNote::Unstarted(write) = std::mem::replace(note, FirstNote::Spent) else {
            return ControlFlow::Break(());
        };
        if !unstarted {
            return ControlFlow::Break(());
        }
        if waited(now, &write) <= repeat.by
            && let Err(state) = write.launcher.inbox_rewrite(id, &write.line)
        {
            log::warn!("agents: the note of {id} was not written again: {state:?}");
        }
        drop(runs);
        // The note still waits in the inbox: working until its turn or the bound.
        if let Err(err) = self.observe(Actor::daemon(), id, attempt, Observation::Delivered) {
            log::warn!("agents: {id} kept its Status behind its first note: {err}");
        }
        self.events.inbox.rescan(id, read_to);
        ControlFlow::Break(())
    }
}
