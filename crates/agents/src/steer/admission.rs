use std::ops::ControlFlow;

use super::*;

pub(super) struct Admission {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) text: String,
    pub(super) first: Option<String>,
    pub(super) verbatim: bool,
    pub(super) message: bool,
    pub(super) record_attempt: Option<String>,
    pub(super) has_record: bool,
    pub(super) retry_enter: bool,
    pub(super) now: tokio::time::Instant,
}

pub(super) type AdmittedWrite = (
    String,
    contracts::agent::Ordinal,
    oneshot::Receiver<()>,
    Option<Arc<Mutex<bool>>>,
);

const READS_PASTE_BOUND: std::time::Duration = std::time::Duration::from_secs(5);

impl Shared {
    fn reads_paste(&self, state: &crate::core::State<'_>, id: &str, terminal: &str) -> bool {
        let engine = crate::rail::agent_id(id)
            .and_then(|agent| state.rail().node(agent))
            .ok()
            .and_then(|node| node.engine());
        models::adapter(engine.as_deref()) == Ok(models::Adapter::ClaudeCode)
            || self.terminals.takes_paste(terminal)
    }

    pub(super) async fn wait_to_read_paste(self: &Arc<Self>, id: &str) {
        let target = id.to_owned();
        let output = self
            .on_state(here!(), move |state| {
                let terminal = match state.runs().slot(&target) {
                    Some(Slot::Running(run)) if !run.ended() => run.terminal_id().to_owned(),
                    _ => return None,
                };
                let output = state.shared().terminals.subscribe_output(&terminal).ok()?;
                (!state.shared().reads_paste(state, &target, &terminal))
                    .then_some((terminal, output))
            })
            .await;
        let Some((terminal, mut output)) = output else {
            return;
        };
        let reads = async {
            while output.next().await.is_some() && !self.terminals.takes_paste(&terminal) {}
        };
        let _ = tokio::time::timeout(READS_PASTE_BOUND, reads).await;
    }

    pub(super) fn admit(
        state: &crate::core::State<'_>,
        want: &Admission,
    ) -> Result<
        ControlFlow<AdmittedWrite, tokio::sync::watch::Receiver<Option<FirstSteerCompletion>>>,
        SteerError,
    > {
        let not_found = |name: &str| PromptError::NotFound {
            id: want.id.clone(),
            name: name.to_owned(),
        };
        let shared = state.shared();
        let mut runs = state.runs();
        let Some(Slot::Running(run)) = runs.slot_mut(&want.id) else {
            return Err(SteerError::Refused(match runs.slot(&want.id) {
                Some(Slot::Starting { .. } | Slot::Resuming { .. }) => PromptError::Busy {
                    id: want.id.clone(),
                    name: want.name.clone(),
                    kind: Kind::Working,
                },
                _ => not_found(&want.name),
            }));
        };
        let cold = run.resumed_cold() && !want.verbatim && !want.message;
        if (run.relaunching() || cold) && want.first.is_none() && !want.has_record {
            return Err(SteerError::Refused(PromptError::Busy {
                id: want.id.clone(),
                name: want.name.clone(),
                kind: Kind::Working,
            }));
        }
        if want
            .first
            .as_deref()
            .is_some_and(|attempt| attempt != run.attempt())
            || run.ended()
            || run.closing()
            || run.view().ended
        {
            return Err(SteerError::Refused(not_found(&want.name)));
        }
        let kind = run
            .view()
            .status
            .as_ref()
            .map_or(Kind::Working, |status| status.kind);
        if let Some(attempt) = want.record_attempt.as_deref() {
            if run.attempt() != attempt {
                return Err(SteerError::Refused(not_found(&want.name)));
            }
            let started = run.session_started();
            if started.is_some_and(|started| want.now >= started + START_DOOR_ACK_BOUND) {
                return Err(SteerError::Refused(shared.not_accepted(
                    &want.id,
                    want.name.clone(),
                    run.terminal_id(),
                    false,
                )));
            }
            if started.is_none() || !run.starred() || kind != Kind::Idle {
                return Err(SteerError::Refused(PromptError::Busy {
                    id: want.id.clone(),
                    name: want.name.clone(),
                    kind,
                }));
            }
        }
        if want.first.is_none() && !shared.reads_paste(state, &want.id, run.terminal_id()) {
            return Err(SteerError::Refused(PromptError::Busy {
                id: want.id.clone(),
                name: want.name.clone(),
                kind: Kind::Working,
            }));
        }
        if !want.verbatim
            && want.first.is_none()
            && !want.has_record
            && matches!(kind, Kind::Idle)
            && shared
                .terminals
                .read_screen(run.terminal_id(), None)
                .is_ok_and(|screen| crate::jobs::prompt_holds_text(&screen.lines))
        {
            return Err(SteerError::Refused(PromptError::Busy {
                id: want.id.clone(),
                name: want.name.clone(),
                kind,
            }));
        }
        let first = run.first();
        let ahead = (first.pending() && first.awaiting_first_turn() || first.launch_prompt_due())
            && want.first.is_none();
        if ahead
            && matches!(kind, Kind::Idle | Kind::Error | Kind::Done)
            && run.first().acknowledged()
            && let Some(completion) = run.first().subscribe()
        {
            Ok(ControlFlow::Continue(completion))
        } else {
            if ahead || run.refuses_a_steer() {
                return Err(SteerError::Refused(PromptError::Busy {
                    id: want.id.clone(),
                    name: want.name.clone(),
                    kind,
                }));
            }
            let (steer, submitted) = oneshot::channel();
            let slash_written = (want.verbatim
                && (want.first.is_none() || want.retry_enter)
                && want.text.starts_with('/'))
            .then(|| Arc::new(Mutex::new(false)));
            run.wait_for_steer(SteerWait {
                signals: run.signals(),
                submitted: steer,
                slash_written: slash_written.clone(),
            });
            if want.first.is_some() {
                run.first_mut().begin_write();
            }
            Ok(ControlFlow::Break((
                run.terminal_id().to_owned(),
                run.ordinal().clone(),
                submitted,
                slash_written,
            )))
        }
    }
}
