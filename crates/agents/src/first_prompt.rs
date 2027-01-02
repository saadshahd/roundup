use super::*;
use crate::core::here;
use contracts::extension::StallCause;
use std::ops::ControlFlow;

const BOUND_READ: Duration = Duration::from_secs(1);

pub type StallObserver = Arc<dyn Fn(&str, StallCause) + Send + Sync>;

fn waited(now: i64, write: &NoteWrite) -> Duration {
    Duration::from_millis(now.saturating_sub(write.at).max(0) as u64)
}

#[derive(Clone, Copy)]
pub(crate) struct NoteRepeat {
    pub(crate) after: Duration,
    pub(crate) by: Duration,
}

pub(crate) const NOTE_REPEAT: NoteRepeat = NoteRepeat {
    after: Duration::from_secs(20),
    by: crate::NOTE_REPEAT_BY,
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
    pub async fn holds_behind_first_note(&self, id: &str) -> bool {
        let key = id.to_owned();
        self.shared
            .on_state(here!(), move |state| {
                matches!(state.runs().slot(&key), Some(Slot::Running(run)) if run.first().note.holds_others())
            })
            .await
    }

    pub fn observe_stall(&self, observer: StallObserver) {
        let _ = self.shared.events.stall.set(observer);
    }

    pub fn observe_prompts(&self, observer: crate::PromptObserver) {
        let _ = self.shared.events.inbox.prompted.set(observer);
    }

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

#[derive(Default)]
pub(crate) enum FirstNote {
    #[default]
    Off,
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

    pub(crate) fn on_its_way(&self) -> bool {
        self.wants() || self.holds_others()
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
                if !shared.asking_before_start(&id, &attempt).await {
                    break;
                }
                shared.tell_stall(&id, StallCause::AskingAtStartup);
                while shared.asking_before_start(&id, &attempt).await {
                    let _ =
                        tokio::time::timeout(BOUND_READ, shared.events.observed.notified()).await;
                }
                started = (shared.clock)();
            }
            if shared.stopped_by_door(&id, &attempt).await {
                return;
            }
            let cause = format!(
                "no receipt within {} s of the spawn",
                shared.first_prompt_bound.as_secs_f64()
            );
            let expired = loop {
                let (key, mark, reason) = (id.clone(), attempt.clone(), cause.clone());
                let expired = shared
                    .on_state(here!(), move |state| {
                        crate::rail::agent_id(&key).and_then(|agent| {
                            state.rail().expire_first_instruction(agent, &mark, &reason)
                        })
                    })
                    .await;
                match expired {
                    Ok(expired) => break expired,
                    Err(err) => log::warn!("agents: delivery bound of {id}: {err}"),
                }
                shared.pause_between_tries().await;
            };
            if expired {
                log::warn!("agents: prompt not delivered to {id}: {cause}");
                shared.lapse_unstarted(&id, &attempt).await;
            }
        });
    }

    async fn stopped_by_door(self: &Arc<Self>, id: &str, attempt: &str) -> bool {
        let (id, attempt) = (id.to_owned(), attempt.to_owned());
        self.on_state(here!(), move |state| {
            matches!(state.runs().slot(&id), Some(Slot::Running(run))
                if run.attempt() == attempt
                    && run.view().status.as_ref().is_some_and(|s| matches!(s.kind, Kind::Idle | Kind::Done) && s.label == contracts::agent::STOPPED_LABEL))
        })
        .await
    }

    async fn asking_before_start(self: &Arc<Self>, id: &str, attempt: &str) -> bool {
        let (id, attempt) = (id.to_owned(), attempt.to_owned());
        self.on_state(here!(), move |state| match state.runs().slot(&id) {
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
        })
        .await
    }

    fn tell_stall(&self, id: &str, cause: StallCause) {
        if let Some(observer) = self.events.stall.get() {
            observer(id, cause);
        }
    }

    async fn lapse_unstarted(self: &Arc<Self>, id: &str, attempt: &str) {
        let (key, mark) = (id.to_owned(), attempt.to_owned());
        let silent = self
            .on_state(here!(), move |state| match state.runs().slot_mut(&key) {
                Some(Slot::Running(run)) if run.attempt() == mark => {
                    let noted = run.first().note.written_out();
                    run.first_mut().note = FirstNote::Off;
                    let unheard = run.signals() == 0;
                    if unheard {
                        run.first_mut().lapse();
                    }
                    unheard || noted
                }
                _ => false,
            })
            .await;
        if !silent {
            return;
        }
        self.tell_stall(id, StallCause::NeverStarted);
        if let Err(err) = self
            .observe_on_core(Actor::daemon(), id, attempt, Observation::Silent)
            .await
        {
            log::warn!("agents: {id} kept its starting Status past the bound: {err}");
        }
        self.events.observed.notify_waiters();
    }

    pub(super) async fn rearm_first_prompt_bounds(self: &Arc<Self>) {
        let prepared = match self
            .on_state(here!(), |state| state.rail().prepared_first_instructions())
            .await
        {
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

    pub(super) async fn settle_first_prompt(self: &Arc<Self>, id: &str, attempt: &str) {
        let (key, mark) = (id.to_owned(), attempt.to_owned());
        self.on_state(here!(), move |state| {
            if let Some(Slot::Running(run)) = state.runs().slot_mut(&key)
                && run.attempt() == mark
            {
                run.first_mut().settle();
            }
        })
        .await;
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

    pub(super) fn note_started_turn(&self, rail: &mut crate::rail::Rail, run: &mut Run, id: &str) {
        let submitted = crate::rail::agent_id(id)
            .and_then(|agent| rail.submit_first_note(agent, run.attempt()));
        match submitted {
            Ok(true) => {
                run.first_mut().note = FirstNote::Off;
                self.bus
                    .emit(Actor::daemon(), contracts::EventData::RailChanged);
            }
            Ok(false) => {}
            Err(err) => log::warn!("agents: first delivery of {id} not submitted: {err}"),
        }
    }

    fn first_note_taken(&self, id: &str, ids: &[u32]) {
        if let Some(Slot::Running(run)) = self.runs().slot_mut(id) {
            run.first_mut().note.took(ids);
        }
    }

    pub(super) async fn set_first_note(
        self: &Arc<Self>,
        id: &str,
        attempt: &str,
        set: impl FnOnce(&mut FirstNote) + Send + 'static,
    ) {
        let (key, mark) = (id.to_owned(), attempt.to_owned());
        self.on_state(here!(), move |state| {
            if let Some(Slot::Running(run)) = state.runs().slot_mut(&key)
                && run.attempt() == mark
            {
                set(&mut run.first_mut().note);
            }
        })
        .await;
    }

    pub(super) async fn repeat_unstarted_note(
        self: &Arc<Self>,
        id: &str,
        attempt: &str,
        delivery: &str,
    ) {
        let read = BOUND_READ.min(self.note_repeat.after / 4);
        let mut tick = tokio::time::interval(read);
        loop {
            tick.tick().await;
            let key = delivery.to_owned();
            let unstarted = self
                .on_state(here!(), move |state| {
                    state.rail().instruction_prepared(&key)
                })
                .await
                .unwrap_or_else(|err| {
                    log::warn!("agents: delivery state of {id} not read: {err}");
                    false
                });
            if self
                .write_note_again(id, attempt, unstarted)
                .await
                .is_break()
            {
                return;
            }
        }
    }

    async fn write_note_again(
        self: &Arc<Self>,
        id: &str,
        attempt: &str,
        unstarted: bool,
    ) -> ControlFlow<()> {
        let read_to = self.events.inbox.read_to(id);
        let (key, mark) = (id.to_owned(), attempt.to_owned());
        let repeat = self.note_repeat;
        let due = self
            .on_state(here!(), move |state| {
                let mut runs = state.runs();
                let Some(Slot::Running(run)) = runs.slot_mut(&key) else {
                    return Err(ControlFlow::Break(()));
                };
                if run.attempt() != mark || run.ended() {
                    return Err(ControlFlow::Break(()));
                }
                let now = (state.shared().clock)();
                let note = &mut run.first_mut().note;
                match note {
                    FirstNote::Unwritten(_) if unstarted => {
                        return Err(ControlFlow::Continue(()));
                    }
                    FirstNote::Unstarted(write)
                        if unstarted && waited(now, write) < repeat.after =>
                    {
                        return Err(ControlFlow::Continue(()));
                    }
                    FirstNote::Unstarted(_) => {}
                    _ => return Err(ControlFlow::Break(())),
                }
                let FirstNote::Unstarted(write) = std::mem::replace(note, FirstNote::Spent) else {
                    return Err(ControlFlow::Break(()));
                };
                if !unstarted {
                    return Err(ControlFlow::Break(()));
                }
                Ok((waited(now, &write) <= repeat.by).then_some(write))
            })
            .await;
        let write = match due {
            Ok(write) => write,
            Err(flow) => return flow,
        };
        if let Some(write) = write
            && let Err(state) = write.launcher.inbox_rewrite(id, &write.line)
        {
            log::warn!("agents: the note of {id} was not written again: {state:?}");
        }
        if let Err(err) = self
            .observe_on_core(Actor::daemon(), id, attempt, Observation::Delivered)
            .await
        {
            log::warn!("agents: {id} kept its Status behind its first note: {err}");
        }
        self.events.inbox.rescan(id, read_to);
        ControlFlow::Break(())
    }
}
